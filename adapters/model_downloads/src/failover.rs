//! Unified multi-mirror failover engine:
//! - Staggered Hedged Start (when backup mirrors exist and strategy is not `Direct`)
//! - Sliding-window idle-stall and low-speed detection (non-final candidates only)
//! - Bounded mid-stream disconnect recovery
//! - Per-candidate integrity verification (SHA-256 / Minisign)
//! - Process-wide, proxy-aware TTL health memory (`Auto` mode only)

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use reqwest::header::RANGE;
use sona_core::network::{
    DownloadSource, GitHubMirrorStrategy, HuggingFaceMirrorStrategy, MirrorPreferences,
    global_network_proxy_config, network_proxy_generation, sanitize_proxy_error_text,
};
use sona_core::runtime::logging::{redacted_endpoint, sanitize_log_text};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio::sync::Notify;

use crate::downloads::{
    DownloadCancellation, DownloadClient, DownloadError, bridge_notify_to_cancellation,
    open_and_lock_download_file, remove_download_file,
};

#[derive(Clone, Copy, Debug)]
pub struct FailoverPolicy {
    pub hedge_delay: Duration,
    pub max_inflight_hedges: usize,
    pub header_timeout_with_fallback: Duration,
    pub header_timeout_final: Duration,
    pub stall_timeout_with_fallback: Duration,
    pub low_speed_grace: Duration,
    pub low_speed_window: Duration,
    pub low_speed_min_bytes_per_sec: u64,
    pub low_speed_min_remaining_secs: u64,
    pub max_stream_recoveries_with_fallback: usize,
    pub max_zero_progress_retries_final: usize,
    pub max_total_stream_resumes_final: usize,
    pub max_final_header_retries: usize,
    pub max_final_byte_stream_retries: usize,
    pub final_retry_base_backoff: Duration,
    pub health_ttl: Duration,
    pub monitor_tick: Duration,
    pub stream_recovery_backoff_with_fallback: Duration,
    pub max_bytes: Option<u64>,
}

impl Default for FailoverPolicy {
    fn default() -> Self {
        Self {
            hedge_delay: Duration::from_millis(2_500),
            max_inflight_hedges: 2,
            header_timeout_with_fallback: Duration::from_secs(10),
            header_timeout_final: Duration::from_secs(30),
            stall_timeout_with_fallback: Duration::from_secs(10),
            low_speed_grace: Duration::from_secs(5),
            low_speed_window: Duration::from_secs(10),
            low_speed_min_bytes_per_sec: 64 * 1024,
            low_speed_min_remaining_secs: 60,
            max_stream_recoveries_with_fallback: 1,
            max_zero_progress_retries_final: 3,
            max_total_stream_resumes_final: 20,
            max_final_header_retries: 2,
            max_final_byte_stream_retries: 2,
            final_retry_base_backoff: Duration::from_secs(1),
            health_ttl: Duration::from_secs(10 * 60),
            monitor_tick: Duration::from_secs(1),
            stream_recovery_backoff_with_fallback: Duration::from_millis(500),
            max_bytes: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct HealthBucketKey {
    source: DownloadSource,
    github_api: bool,
}

fn is_github_api_candidate(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    if parsed.host_str().is_some_and(|host| {
        host.trim_end_matches('.')
            .eq_ignore_ascii_case("api.github.com")
    }) {
        return true;
    }
    let trimmed_path = parsed.path().trim_start_matches('/');
    if (trimmed_path.starts_with("https://") || trimmed_path.starts_with("http://"))
        && let Ok(inner) = reqwest::Url::parse(trimmed_path)
        && inner.host_str().is_some_and(|host| {
            host.trim_end_matches('.')
                .eq_ignore_ascii_case("api.github.com")
        })
    {
        return true;
    }
    false
}

fn health_bucket_for_url(source: DownloadSource, url: &str) -> HealthBucketKey {
    HealthBucketKey {
        source,
        github_api: source == DownloadSource::GitHub && is_github_api_candidate(url),
    }
}

fn health_bucket_for_candidates(source: DownloadSource, candidates: &[String]) -> HealthBucketKey {
    HealthBucketKey {
        source,
        github_api: source == DownloadSource::GitHub
            && candidates.iter().any(|url| is_github_api_candidate(url)),
    }
}

#[derive(Clone, Debug)]
struct HostHealthEntry {
    last_success: Option<Instant>,
    demoted_until: Option<Instant>,
}

#[derive(Default)]
struct HealthCacheInner {
    proxy_generation: u64,
    hosts: HashMap<(HealthBucketKey, String), HostHealthEntry>,
}

pub struct MirrorHealthCache {
    inner: RwLock<HealthCacheInner>,
}

impl MirrorHealthCache {
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(HealthCacheInner::default()),
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.inner.write() {
            guard.hosts.clear();
            guard.proxy_generation = network_proxy_generation();
        }
    }

    fn reset_if_stale(guard: &mut HealthCacheInner, proxy_gen: u64, now: Instant, ttl: Duration) {
        if guard.proxy_generation != proxy_gen {
            guard.hosts.clear();
            guard.proxy_generation = proxy_gen;
            return;
        }
        guard.hosts.retain(|_, entry| {
            let success_fresh = entry
                .last_success
                .is_some_and(|t| now.saturating_duration_since(t) < ttl);
            let demotion_active = entry.demoted_until.is_some_and(|until| until > now);
            success_fresh || demotion_active
        });
    }

    pub fn reorder_candidates(
        &self,
        source: DownloadSource,
        candidates: &[String],
        now: Instant,
        proxy_gen: u64,
        ttl: Duration,
    ) -> Vec<String> {
        if candidates.len() <= 1
            || !matches!(source, DownloadSource::GitHub | DownloadSource::HuggingFace)
        {
            return candidates.to_vec();
        }

        let snapshot: HashMap<String, HostHealthEntry> = {
            let Ok(mut guard) = self.inner.write() else {
                return candidates.to_vec();
            };
            Self::reset_if_stale(&mut guard, proxy_gen, now, ttl);
            let bucket = health_bucket_for_candidates(source, candidates);
            guard
                .hosts
                .iter()
                .filter(|((b, _), _)| *b == bucket)
                .map(|((_, host), entry)| (host.clone(), entry.clone()))
                .collect()
        };

        if snapshot.is_empty() {
            return candidates.to_vec();
        }

        let mut indexed: Vec<(usize, u8, Option<Instant>, String)> = candidates
            .iter()
            .enumerate()
            .map(|(idx, url)| {
                let host = candidate_origin_key(url);
                let (tier, recent_success) = match snapshot.get(&host) {
                    Some(entry) if entry.demoted_until.is_some_and(|until| until > now) => {
                        (2_u8, None)
                    }
                    Some(entry)
                        if entry
                            .last_success
                            .is_some_and(|t| now.saturating_duration_since(t) < ttl) =>
                    {
                        (0_u8, entry.last_success)
                    }
                    _ => (1_u8, None),
                };
                (idx, tier, recent_success, url.clone())
            })
            .collect();

        indexed.sort_by(|a, b| {
            a.1.cmp(&b.1)
                .then_with(|| match (a.2, b.2) {
                    (Some(ta), Some(tb)) => tb.cmp(&ta),
                    _ => std::cmp::Ordering::Equal,
                })
                .then_with(|| a.0.cmp(&b.0))
        });

        indexed.into_iter().map(|(_, _, _, url)| url).collect()
    }

    pub fn record_failure(
        &self,
        source: DownloadSource,
        failed_url: &str,
        now: Instant,
        proxy_gen: u64,
        ttl: Duration,
    ) {
        if !matches!(source, DownloadSource::GitHub | DownloadSource::HuggingFace) {
            return;
        }
        let Ok(mut guard) = self.inner.write() else {
            return;
        };
        Self::reset_if_stale(&mut guard, proxy_gen, now, ttl);
        let key = (
            health_bucket_for_url(source, failed_url),
            candidate_origin_key(failed_url),
        );
        let entry = guard.hosts.entry(key).or_insert(HostHealthEntry {
            last_success: None,
            demoted_until: None,
        });
        entry.last_success = None;
        entry.demoted_until = Some(now + ttl);
    }

    pub fn record_success(
        &self,
        source: DownloadSource,
        winner_url: &str,
        slower_losers: &[String],
        now: Instant,
        proxy_gen: u64,
        ttl: Duration,
    ) {
        if !matches!(source, DownloadSource::GitHub | DownloadSource::HuggingFace) {
            return;
        }
        let Ok(mut guard) = self.inner.write() else {
            return;
        };
        Self::reset_if_stale(&mut guard, proxy_gen, now, ttl);
        let bucket = health_bucket_for_url(source, winner_url);
        let winner_host = candidate_origin_key(winner_url);
        for loser in slower_losers {
            let loser_host = candidate_origin_key(loser);
            if loser_host == winner_host {
                continue;
            }
            let key = (bucket, loser_host);
            let entry = guard.hosts.entry(key).or_insert(HostHealthEntry {
                last_success: None,
                demoted_until: None,
            });
            entry.last_success = None;
            entry.demoted_until = Some(now + ttl);
        }
        let key = (bucket, winner_host);
        guard.hosts.insert(
            key,
            HostHealthEntry {
                last_success: Some(now),
                demoted_until: None,
            },
        );
    }
}

impl Default for MirrorHealthCache {
    fn default() -> Self {
        Self::new()
    }
}

static GLOBAL_MIRROR_HEALTH: OnceLock<MirrorHealthCache> = OnceLock::new();

pub fn global_mirror_health() -> &'static MirrorHealthCache {
    GLOBAL_MIRROR_HEALTH.get_or_init(MirrorHealthCache::new)
}

pub(crate) fn candidate_origin_key(url: &str) -> String {
    if let Ok(parsed) = reqwest::Url::parse(url)
        && let Some(host) = parsed.host_str()
    {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if let Some(port) = parsed.port() {
            return format!("{host}:{port}");
        }
        return host;
    }
    url.to_ascii_lowercase()
}

pub fn should_apply_health_memory(source: DownloadSource, prefs: &MirrorPreferences) -> bool {
    match source {
        DownloadSource::GitHub => prefs.github_mirror == GitHubMirrorStrategy::Auto,
        DownloadSource::HuggingFace => prefs.huggingface_mirror == HuggingFaceMirrorStrategy::Auto,
        DownloadSource::ModelScope | DownloadSource::Other => false,
    }
}

pub fn should_hedge(
    source: DownloadSource,
    prefs: &MirrorPreferences,
    candidate_count: usize,
) -> bool {
    if candidate_count <= 1 {
        return false;
    }
    match source {
        DownloadSource::GitHub => prefs.github_mirror != GitHubMirrorStrategy::Direct,
        DownloadSource::HuggingFace => {
            prefs.huggingface_mirror != HuggingFaceMirrorStrategy::Direct
        }
        DownloadSource::ModelScope | DownloadSource::Other => true,
    }
}

/// Applies process-wide health memory ordering when `Auto` mode is active for `source`.
#[must_use]
pub fn reorder_candidates_for_preferences(
    source: DownloadSource,
    prefs: &MirrorPreferences,
    candidates: &[String],
) -> Vec<String> {
    if !should_apply_health_memory(source, prefs) {
        return candidates.to_vec();
    }
    global_mirror_health().reorder_candidates(
        source,
        candidates,
        Instant::now(),
        network_proxy_generation(),
        FailoverPolicy::default().health_ttl,
    )
}

pub(crate) fn download_source_sidecar_path(temp_path: &Path) -> PathBuf {
    let mut s = temp_path.as_os_str().to_os_string();
    s.push(".source");
    PathBuf::from(s)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StreamAbortReason {
    Stalled,
    LowSpeed { bytes_per_sec: u64 },
}

struct StreamMonitor {
    started_at: Instant,
    last_byte_at: Instant,
    samples: VecDeque<(Instant, u64)>,
    window_bytes: u64,
}

impl StreamMonitor {
    fn new(now: Instant) -> Self {
        Self {
            started_at: now,
            last_byte_at: now,
            samples: VecDeque::new(),
            window_bytes: 0,
        }
    }

    fn record_bytes(&mut self, now: Instant, bytes: u64, window: Duration) {
        if bytes > 0 {
            self.last_byte_at = now;
            let bucket_width =
                (window / 16).clamp(Duration::from_millis(10), Duration::from_millis(250));
            if let Some((last_ts, last_bytes)) = self.samples.back_mut()
                && now.saturating_duration_since(*last_ts) < bucket_width
            {
                *last_bytes = last_bytes.saturating_add(bytes);
            } else {
                self.samples.push_back((now, bytes));
            }
            self.window_bytes = self.window_bytes.saturating_add(bytes);
        }
        self.prune(now, window);
    }

    fn prune(&mut self, now: Instant, window: Duration) {
        while let Some(&(ts, bytes)) = self.samples.front() {
            if now.saturating_duration_since(ts) > window {
                self.samples.pop_front();
                self.window_bytes = self.window_bytes.saturating_sub(bytes);
            } else {
                break;
            }
        }
    }

    fn check(
        &mut self,
        now: Instant,
        downloaded: u64,
        total_size: u64,
        policy: &FailoverPolicy,
        enable_low_speed_check: bool,
    ) -> Option<StreamAbortReason> {
        if now.saturating_duration_since(self.last_byte_at) >= policy.stall_timeout_with_fallback {
            return Some(StreamAbortReason::Stalled);
        }

        if !enable_low_speed_check {
            return None;
        }

        self.prune(now, policy.low_speed_window);
        let elapsed = now.saturating_duration_since(self.started_at);
        if elapsed < policy.low_speed_grace + policy.low_speed_window {
            return None;
        }

        let window_secs = policy.low_speed_window.as_secs_f64().max(0.001);
        let bytes_per_sec = (self.window_bytes as f64 / window_secs) as u64;
        if bytes_per_sec >= policy.low_speed_min_bytes_per_sec {
            return None;
        }

        if total_size > 0 {
            let remaining = total_size.saturating_sub(downloaded);
            if remaining == 0 {
                return None;
            }
            let threshold_bytes = bytes_per_sec
                .max(1)
                .saturating_mul(policy.low_speed_min_remaining_secs);
            if remaining <= threshold_bytes {
                return None;
            }
        }

        Some(StreamAbortReason::LowSpeed { bytes_per_sec })
    }
}

fn format_stream_abort_reason(reason: StreamAbortReason, policy: &FailoverPolicy) -> String {
    match reason {
        StreamAbortReason::Stalled => format!(
            "Stream stalled (no data for {}s)",
            policy.stall_timeout_with_fallback.as_secs()
        ),
        StreamAbortReason::LowSpeed { bytes_per_sec } => format!(
            "Stream too slow ({} KB/s < {} KB/s)",
            bytes_per_sec / 1024,
            policy.low_speed_min_bytes_per_sec / 1024
        ),
    }
}

fn is_retryable_header_error(error: &DownloadError) -> bool {
    match error {
        DownloadError::Network(_) => true,
        DownloadError::HttpStatus(status) => {
            status.is_server_error() || *status == reqwest::StatusCode::TOO_MANY_REQUESTS
        }
        _ => false,
    }
}

fn final_retry_backoff(policy: &FailoverPolicy, attempt_index: usize) -> Duration {
    let shift = attempt_index.saturating_sub(1).min(2) as u32;
    policy
        .final_retry_base_backoff
        .saturating_mul(1_u32 << shift)
}

struct HeaderWinner {
    url: String,
    response: reqwest::Response,
    sent_range: bool,
    hedged_losers: Vec<String>,
    slower_hedged_losers: Vec<String>,
    failed_before_win: Vec<String>,
}

enum HeaderAttemptOutcome {
    Ready {
        url: String,
        response: reqwest::Response,
        sent_range: bool,
    },
    Failed {
        url: String,
        error: DownloadError,
    },
}

fn sanitize_network_error(client: &DownloadClient, raw: &str) -> DownloadError {
    DownloadError::Network(sanitize_proxy_error_text(raw, client.proxy_config()))
}

async fn send_header_request(
    client: DownloadClient,
    url: String,
    range_start: Option<u64>,
    header_timeout: Duration,
    accept_header: Option<String>,
) -> HeaderAttemptOutcome {
    let mut use_range = range_start;
    for attempt in 0..2 {
        let mut req = client.http_client().get(&url);
        let sent_range = use_range.is_some_and(|s| s > 0);
        if let Some(start) = use_range
            && start > 0
        {
            req = req.header(RANGE, format!("bytes={start}-"));
        }
        if let Some(accept) = accept_header.as_deref() {
            req = req.header(reqwest::header::ACCEPT, accept);
        }

        match tokio::time::timeout(header_timeout, req.send()).await {
            Ok(Ok(resp)) => {
                if resp.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE
                    && sent_range
                    && attempt == 0
                {
                    use_range = None;
                    continue;
                }
                if !resp.status().is_success() {
                    return HeaderAttemptOutcome::Failed {
                        url,
                        error: DownloadError::HttpStatus(resp.status()),
                    };
                }
                return HeaderAttemptOutcome::Ready {
                    url,
                    response: resp,
                    sent_range,
                };
            }
            Ok(Err(err)) => {
                return HeaderAttemptOutcome::Failed {
                    url,
                    error: DownloadError::from_reqwest_with_proxy(err, client.proxy_config()),
                };
            }
            Err(_) => {
                let timeout_label = if header_timeout < Duration::from_secs(1) {
                    format!("{}ms", header_timeout.as_millis())
                } else {
                    format!("{}s", header_timeout.as_secs())
                };
                return HeaderAttemptOutcome::Failed {
                    url,
                    error: sanitize_network_error(
                        &client,
                        &format!("Timed out waiting for response headers after {timeout_label}"),
                    ),
                };
            }
        }
    }
    HeaderAttemptOutcome::Failed {
        url,
        error: DownloadError::RangeNotSatisfiable,
    }
}

/// Runs Staggered Hedged Start across `remaining` candidates until one returns a 2xx response
/// or all remaining candidates fail.
///
/// Any candidate still in-flight when another candidate wins is NOT marked failed; it is returned
/// in `HeaderWinner::hedged_losers` so the caller can re-queue it if the winner later fails
/// mid-stream or fails integrity verification. Only candidates launched *earlier* than the winner
/// are placed in `HeaderWinner::slower_hedged_losers` for health-cache demotion.
#[allow(clippy::too_many_arguments)]
async fn acquire_next_response(
    client: &DownloadClient,
    remaining: &mut VecDeque<String>,
    resume_source: Option<&str>,
    existing_size: u64,
    allow_hedging: bool,
    has_soft_fallbacks: bool,
    allow_final_header_retries: bool,
    policy: &FailoverPolicy,
    cancel: &DownloadCancellation,
    accept_header: Option<&str>,
    overall_deadline: Option<Instant>,
) -> Result<HeaderWinner, (DownloadError, Vec<String>)> {
    let mut in_flight: FuturesUnordered<
        Pin<Box<dyn Future<Output = HeaderAttemptOutcome> + Send>>,
    > = FuturesUnordered::new();
    let mut in_flight_meta: Vec<(usize, String)> = Vec::new();
    let mut next_launch_seq: usize = 0;
    let mut failed_urls: Vec<String> = Vec::new();
    let mut retryable_http: VecDeque<String> = VecDeque::new();
    let mut retryable_network: VecDeque<String> = VecDeque::new();
    let mut header_retries_per_url: HashMap<String, usize> = HashMap::new();
    let mut last_error: Option<DownloadError> = None;
    let mut final_retry_count: usize = 0;

    if cancel.is_cancelled() {
        return Err((DownloadError::Cancelled, failed_urls));
    }

    let push_unique_vec = |list: &mut Vec<String>, candidate: String| {
        if !list.iter().any(|u| u == &candidate) {
            list.push(candidate);
        }
    };
    let push_unique_deque = |list: &mut VecDeque<String>, candidate: String| {
        if !list.iter().any(|u| u == &candidate) {
            list.push_back(candidate);
        }
    };

    if let Some(deadline) = overall_deadline
        && Instant::now() >= deadline
    {
        return Err((
            sanitize_network_error(client, "Download lookup timed out"),
            failed_urls,
        ));
    }

    let max_concurrent = if allow_hedging {
        policy.max_inflight_hedges.max(1)
    } else {
        1
    };

    let launch_one = |url: String,
                      has_more_after: bool,
                      in_flight: &mut FuturesUnordered<
        Pin<Box<dyn Future<Output = HeaderAttemptOutcome> + Send>>,
    >,
                      in_flight_meta: &mut Vec<(usize, String)>,
                      next_launch_seq: &mut usize| {
        let range_start = if existing_size > 0 && resume_source == Some(url.as_str()) {
            Some(existing_size)
        } else {
            None
        };
        let base_timeout = if has_more_after {
            policy.header_timeout_with_fallback
        } else {
            policy.header_timeout_final
        };
        let header_timeout = overall_deadline.map_or(base_timeout, |deadline| {
            let left = deadline.saturating_duration_since(Instant::now());
            base_timeout.min(left.max(Duration::from_millis(1)))
        });
        log::info!(
            "[ModelDownload] Probing candidate {} (timeout={}ms, range={:?})",
            redacted_endpoint(&url),
            header_timeout.as_millis(),
            range_start
        );
        let seq = *next_launch_seq;
        *next_launch_seq += 1;
        in_flight_meta.push((seq, url.clone()));
        let accept = accept_header.map(ToString::to_string);
        in_flight.push(Box::pin(send_header_request(
            client.clone(),
            url,
            range_start,
            header_timeout,
            accept,
        )));
    };

    if let Some(first_url) = remaining.pop_front() {
        let has_more = !remaining.is_empty() || has_soft_fallbacks;
        launch_one(
            first_url,
            has_more,
            &mut in_flight,
            &mut in_flight_meta,
            &mut next_launch_seq,
        );
    }

    let mut next_hedge_at =
        if allow_hedging && !remaining.is_empty() && in_flight.len() < max_concurrent {
            Some(tokio::time::Instant::now() + policy.hedge_delay)
        } else {
            None
        };

    while !in_flight.is_empty() {
        if let Some(deadline) = overall_deadline
            && Instant::now() >= deadline
        {
            return Err((
                sanitize_network_error(client, "Download lookup timed out"),
                failed_urls,
            ));
        }

        let outcome = if let Some(hedge_deadline) = next_hedge_at {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    return Err((DownloadError::Cancelled, failed_urls));
                }
                () = tokio::time::sleep_until(hedge_deadline) => {
                    if in_flight.len() < max_concurrent
                        && let Some(next_url) = remaining.pop_front()
                    {
                        log::info!(
                            "[ModelDownload] Primary response delayed >{}ms; hedging with {}",
                            policy.hedge_delay.as_millis(),
                            redacted_endpoint(&next_url)
                        );
                        let has_more = !remaining.is_empty() || has_soft_fallbacks;
                        launch_one(
                            next_url,
                            has_more,
                            &mut in_flight,
                            &mut in_flight_meta,
                            &mut next_launch_seq,
                        );
                    }
                    next_hedge_at = if allow_hedging
                        && !remaining.is_empty()
                        && in_flight.len() < max_concurrent
                    {
                        Some(tokio::time::Instant::now() + policy.hedge_delay)
                    } else {
                        None
                    };
                    continue;
                }
                maybe_outcome = in_flight.next() => {
                    match maybe_outcome {
                        Some(outcome) => outcome,
                        None => break,
                    }
                }
            }
        } else {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    return Err((DownloadError::Cancelled, failed_urls));
                }
                maybe_outcome = in_flight.next() => {
                    match maybe_outcome {
                        Some(outcome) => outcome,
                        None => break,
                    }
                }
            }
        };

        match outcome {
            HeaderAttemptOutcome::Ready {
                url,
                response,
                sent_range,
            } => {
                let winner_seq = in_flight_meta
                    .iter()
                    .find(|(_, candidate)| candidate == &url)
                    .map_or(usize::MAX, |(seq, _)| *seq);
                let mut hedged_losers = Vec::new();
                let mut slower_hedged_losers = Vec::new();
                for (seq, candidate) in in_flight_meta {
                    if candidate == url {
                        continue;
                    }
                    if seq < winner_seq {
                        slower_hedged_losers.push(candidate.clone());
                    }
                    hedged_losers.push(candidate);
                }
                // Dropping `in_flight` cancels all losing requests immediately.
                drop(in_flight);
                for failed in retryable_http.into_iter().chain(retryable_network) {
                    if failed != url {
                        push_unique_vec(&mut failed_urls, failed);
                    }
                }
                return Ok(HeaderWinner {
                    url,
                    response,
                    sent_range,
                    hedged_losers,
                    slower_hedged_losers,
                    failed_before_win: failed_urls,
                });
            }
            HeaderAttemptOutcome::Failed { url, error } => {
                log::warn!(
                    "[ModelDownload] Candidate {} header failed: {}",
                    redacted_endpoint(&url),
                    sanitize_log_text(&error.to_string())
                );
                in_flight_meta.retain(|(_, candidate)| candidate != &url);

                let is_retryable_http = matches!(
                    &error,
                    DownloadError::HttpStatus(status)
                        if status.is_server_error()
                            || *status == reqwest::StatusCode::TOO_MANY_REQUESTS
                );
                let is_retryable_net = matches!(&error, DownloadError::Network(_));
                if allow_final_header_retries
                    && !has_soft_fallbacks
                    && (is_retryable_http || is_retryable_net)
                {
                    if is_retryable_http {
                        retryable_network.retain(|u| u != &url);
                        push_unique_deque(&mut retryable_http, url);
                    } else if !retryable_http.iter().any(|u| u == &url) {
                        push_unique_deque(&mut retryable_network, url);
                    }
                } else {
                    push_unique_vec(&mut failed_urls, url);
                }
                last_error = Some(error);

                // Immediately fill slot with the next untried candidate without waiting for hedge timer.
                if in_flight.len() < max_concurrent
                    && let Some(next_url) = remaining.pop_front()
                {
                    let has_more = !remaining.is_empty() || has_soft_fallbacks;
                    launch_one(
                        next_url,
                        has_more,
                        &mut in_flight,
                        &mut in_flight_meta,
                        &mut next_launch_seq,
                    );
                }

                // If every untried candidate has failed and nothing is in flight, retry the best
                // transient failure (prioritizing fast HTTP 5xx/429 over timeouts/network errors).
                let all_untried_exhausted =
                    remaining.is_empty() && in_flight.is_empty() && !has_soft_fallbacks;
                let deadline_ok = overall_deadline.is_none_or(|d| Instant::now() < d);
                if all_untried_exhausted
                    && allow_final_header_retries
                    && deadline_ok
                    && final_retry_count < policy.max_final_header_retries
                {
                    let pick_next_retry = |http: &mut VecDeque<String>,
                                           net: &mut VecDeque<String>,
                                           counts: &HashMap<String, usize>|
                     -> Option<String> {
                        let best_http = http
                            .iter()
                            .enumerate()
                            .min_by_key(|(idx, u)| (counts.get(*u).copied().unwrap_or(0), *idx))
                            .map(|(idx, u)| (idx, counts.get(u).copied().unwrap_or(0)));
                        let best_net = net
                            .iter()
                            .enumerate()
                            .min_by_key(|(idx, u)| (counts.get(*u).copied().unwrap_or(0), *idx))
                            .map(|(idx, u)| (idx, counts.get(u).copied().unwrap_or(0)));
                        match (best_http, best_net) {
                            (Some((h_idx, h_cnt)), Some((n_idx, n_cnt))) => {
                                if h_cnt <= n_cnt {
                                    http.remove(h_idx)
                                } else {
                                    net.remove(n_idx)
                                }
                            }
                            (Some((h_idx, _)), None) => http.remove(h_idx),
                            (None, Some((n_idx, _))) => net.remove(n_idx),
                            (None, None) => None,
                        }
                    };
                    if let Some(retry_url) = pick_next_retry(
                        &mut retryable_http,
                        &mut retryable_network,
                        &header_retries_per_url,
                    ) {
                        *header_retries_per_url.entry(retry_url.clone()).or_insert(0) += 1;
                        final_retry_count += 1;
                        let mut backoff = final_retry_backoff(policy, final_retry_count);
                        if let Some(deadline) = overall_deadline {
                            let left = deadline.saturating_duration_since(Instant::now());
                            if left.is_zero() {
                                push_unique_vec(&mut failed_urls, retry_url);
                                break;
                            }
                            backoff = backoff.min(left);
                        }
                        log::warn!(
                            "[ModelDownload] Retrying final candidate {} header (attempt #{}, backoff={}ms)",
                            redacted_endpoint(&retry_url),
                            final_retry_count + 1,
                            backoff.as_millis()
                        );
                        tokio::select! {
                            biased;
                            _ = cancel.cancelled() => {
                                return Err((DownloadError::Cancelled, failed_urls));
                            }
                            () = tokio::time::sleep(backoff) => {}
                        }
                        if overall_deadline.is_some_and(|d| Instant::now() >= d) {
                            push_unique_vec(&mut failed_urls, retry_url);
                            break;
                        }
                        let has_more_retries =
                            !retryable_http.is_empty() || !retryable_network.is_empty();
                        launch_one(
                            retry_url,
                            has_more_retries,
                            &mut in_flight,
                            &mut in_flight_meta,
                            &mut next_launch_seq,
                        );
                        next_hedge_at = None;
                        continue;
                    }
                }

                next_hedge_at =
                    if allow_hedging && !remaining.is_empty() && in_flight.len() < max_concurrent {
                        Some(tokio::time::Instant::now() + policy.hedge_delay)
                    } else {
                        None
                    };
            }
        }
    }

    for failed in retryable_http.into_iter().chain(retryable_network) {
        push_unique_vec(&mut failed_urls, failed);
    }

    Err((
        last_error
            .unwrap_or_else(|| sanitize_network_error(client, "No download candidates succeeded")),
        failed_urls,
    ))
}

#[derive(Debug)]
enum StreamOutcome {
    Completed,
    Cancelled,
    SwitchCandidate(DownloadError),
    RejectCandidate(DownloadError),
    RetrySameCandidate {
        error: DownloadError,
        made_progress: bool,
    },
    Fatal(DownloadError),
}

type ProgressCallback = Arc<Mutex<Box<dyn FnMut(u64, u64) + Send>>>;

#[allow(clippy::too_many_arguments)]
async fn stream_response_to_file(
    client: &DownloadClient,
    url: &str,
    response: reqwest::Response,
    sent_range: bool,
    file: &mut tokio::fs::File,
    existing_size: u64,
    enable_stall_check: bool,
    enable_low_speed_check: bool,
    policy: &FailoverPolicy,
    cancel: &DownloadCancellation,
    progress_cb: &ProgressCallback,
) -> StreamOutcome {
    if cancel.is_cancelled() {
        return StreamOutcome::Cancelled;
    }

    let is_partial = sent_range && response.status() == reqwest::StatusCode::PARTIAL_CONTENT;
    let total_size = response.content_length().map_or(0, |len| {
        if is_partial {
            existing_size.saturating_add(len)
        } else {
            len
        }
    });

    if let Some(max_bytes) = policy.max_bytes
        && total_size > max_bytes
    {
        return StreamOutcome::RejectCandidate(DownloadError::Validation(format!(
            "Download exceeds maximum allowed size of {max_bytes} bytes"
        )));
    }

    if is_partial {
        if let Some(max_bytes) = policy.max_bytes
            && existing_size > max_bytes
        {
            return StreamOutcome::RejectCandidate(DownloadError::Validation(format!(
                "Download exceeds maximum allowed size of {max_bytes} bytes"
            )));
        }
        if let Err(err) = file.seek(SeekFrom::End(0)).await {
            return StreamOutcome::Fatal(DownloadError::Io(err));
        }
    } else {
        if let Err(err) = file.set_len(0).await {
            return StreamOutcome::Fatal(DownloadError::Io(err));
        }
        if let Err(err) = file.seek(SeekFrom::Start(0)).await {
            return StreamOutcome::Fatal(DownloadError::Io(err));
        }
    }

    let starting_bytes: u64 = if is_partial { existing_size } else { 0 };
    let mut downloaded = starting_bytes;
    let mut writer = tokio::io::BufWriter::with_capacity(256 * 1024, &mut *file);
    let mut stream = response.bytes_stream();
    let mut monitor = StreamMonitor::new(Instant::now());

    let mut tick_interval = tokio::time::interval(policy.monitor_tick);
    tick_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // Consume the immediate first tick.
    tick_interval.tick().await;

    let mut outcome = StreamOutcome::Completed;
    loop {
        if cancel.is_cancelled() {
            outcome = StreamOutcome::Cancelled;
            break;
        }
        if enable_stall_check {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    outcome = StreamOutcome::Cancelled;
                    break;
                }
                _ = tick_interval.tick() => {
                    if let Some(reason) = monitor.check(
                        Instant::now(),
                        downloaded,
                        total_size,
                        policy,
                        enable_low_speed_check,
                    ) {
                        let msg = format_stream_abort_reason(reason, policy);
                        log::warn!(
                            "[ModelDownload] Aborting {} to fail over: {}",
                            redacted_endpoint(url),
                            msg
                        );
                        outcome = StreamOutcome::SwitchCandidate(sanitize_network_error(client, &msg));
                        break;
                    }
                }
                maybe_item = stream.next() => {
                    match maybe_item {
                        Some(Ok(chunk)) => {
                            let len = chunk.len() as u64;
                            let next_downloaded = downloaded.saturating_add(len);
                            if let Some(max_bytes) = policy.max_bytes
                                && next_downloaded > max_bytes
                            {
                                outcome = StreamOutcome::RejectCandidate(DownloadError::Validation(
                                    format!(
                                        "Download exceeds maximum allowed size of {max_bytes} bytes"
                                    ),
                                ));
                                break;
                            }
                            if let Err(err) = writer.write_all(&chunk).await {
                                outcome = StreamOutcome::Fatal(DownloadError::Io(err));
                                break;
                            }
                            downloaded = next_downloaded;
                            monitor.record_bytes(Instant::now(), len, policy.low_speed_window);
                            if !cancel.is_cancelled()
                                && let Ok(mut cb) = progress_cb.lock()
                            {
                                cb(downloaded, total_size);
                            }
                        }
                        Some(Err(err)) => {
                            outcome = StreamOutcome::RetrySameCandidate {
                                error: DownloadError::from_reqwest_with_proxy(err, client.proxy_config()),
                                made_progress: downloaded > starting_bytes,
                            };
                            break;
                        }
                        None => break,
                    }
                }
            }
        } else {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    outcome = StreamOutcome::Cancelled;
                    break;
                }
                maybe_item = stream.next() => {
                    match maybe_item {
                        Some(Ok(chunk)) => {
                            let next_downloaded = downloaded.saturating_add(chunk.len() as u64);
                            if let Some(max_bytes) = policy.max_bytes
                                && next_downloaded > max_bytes
                            {
                                outcome = StreamOutcome::RejectCandidate(DownloadError::Validation(
                                    format!(
                                        "Download exceeds maximum allowed size of {max_bytes} bytes"
                                    ),
                                ));
                                break;
                            }
                            if let Err(err) = writer.write_all(&chunk).await {
                                outcome = StreamOutcome::Fatal(DownloadError::Io(err));
                                break;
                            }
                            downloaded = next_downloaded;
                            if !cancel.is_cancelled()
                                && let Ok(mut cb) = progress_cb.lock()
                            {
                                cb(downloaded, total_size);
                            }
                        }
                        Some(Err(err)) => {
                            outcome = StreamOutcome::RetrySameCandidate {
                                error: DownloadError::from_reqwest_with_proxy(err, client.proxy_config()),
                                made_progress: downloaded > starting_bytes,
                            };
                            break;
                        }
                        None => break,
                    }
                }
            }
        }
    }

    if matches!(outcome, StreamOutcome::Completed) && total_size > 0 && downloaded < total_size {
        outcome = StreamOutcome::RetrySameCandidate {
            error: sanitize_network_error(
                client,
                &format!("Stream ended early ({downloaded}/{total_size} bytes)"),
            ),
            made_progress: downloaded > starting_bytes,
        };
    }

    if !matches!(
        outcome,
        StreamOutcome::Cancelled | StreamOutcome::RejectCandidate(_)
    ) {
        if let Err(err) = writer.flush().await {
            return StreamOutcome::Fatal(DownloadError::Io(err));
        }
        drop(writer);
        if let Err(err) = file.sync_all().await {
            return StreamOutcome::Fatal(DownloadError::Io(err));
        }
    } else {
        drop(writer);
    }

    outcome
}

/// Downloads a file into `temp_path` across ordered `candidates`, with Hedged Start,
/// stall/low-speed fallback, bounded disconnect recovery, per-candidate integrity verification,
/// and optional `Auto` health memory.
#[allow(clippy::too_many_arguments)]
pub async fn download_file_from_candidates<V, VFut>(
    client: &DownloadClient,
    source: DownloadSource,
    prefs: &MirrorPreferences,
    candidates: &[String],
    temp_path: &Path,
    cancel: Arc<Notify>,
    on_bytes: impl FnMut(u64, u64) + Send + 'static,
    on_verifying: impl FnMut() + Send,
    verify: V,
) -> Result<String, DownloadError>
where
    V: FnMut(&Path) -> VFut,
    VFut: Future<Output = Result<(), DownloadError>>,
{
    let (cancellation, _bridge_guard) = bridge_notify_to_cancellation(cancel);
    download_file_from_candidates_with_cancellation(
        client,
        source,
        prefs,
        candidates,
        temp_path,
        cancellation,
        on_bytes,
        on_verifying,
        verify,
    )
    .await
}

/// Variant of [`download_file_from_candidates`] accepting a sticky [`DownloadCancellation`].
#[allow(clippy::too_many_arguments)]
pub async fn download_file_from_candidates_with_cancellation<V, VFut>(
    client: &DownloadClient,
    source: DownloadSource,
    prefs: &MirrorPreferences,
    candidates: &[String],
    temp_path: &Path,
    cancel: DownloadCancellation,
    on_bytes: impl FnMut(u64, u64) + Send + 'static,
    on_verifying: impl FnMut() + Send,
    verify: V,
) -> Result<String, DownloadError>
where
    V: FnMut(&Path) -> VFut,
    VFut: Future<Output = Result<(), DownloadError>>,
{
    download_file_from_candidates_with_max_bytes_and_cancellation(
        client,
        source,
        prefs,
        candidates,
        temp_path,
        cancel,
        None,
        on_bytes,
        on_verifying,
        verify,
    )
    .await
}

/// Variant of [`download_file_from_candidates_with_cancellation`] enforcing an optional byte cap.
#[allow(clippy::too_many_arguments)]
pub async fn download_file_from_candidates_with_max_bytes_and_cancellation<V, VFut>(
    client: &DownloadClient,
    source: DownloadSource,
    prefs: &MirrorPreferences,
    candidates: &[String],
    temp_path: &Path,
    cancel: DownloadCancellation,
    max_bytes: Option<u64>,
    on_bytes: impl FnMut(u64, u64) + Send + 'static,
    on_verifying: impl FnMut() + Send,
    verify: V,
) -> Result<String, DownloadError>
where
    V: FnMut(&Path) -> VFut,
    VFut: Future<Output = Result<(), DownloadError>>,
{
    let ephemeral_health;
    let health = if *client.proxy_config() == global_network_proxy_config() {
        global_mirror_health()
    } else {
        ephemeral_health = MirrorHealthCache::new();
        &ephemeral_health
    };
    let policy = FailoverPolicy {
        max_bytes,
        ..FailoverPolicy::default()
    };
    download_file_from_candidates_with_policy_and_cancellation(
        client,
        source,
        prefs,
        candidates,
        temp_path,
        cancel,
        policy,
        health,
        network_proxy_generation(),
        on_bytes,
        on_verifying,
        verify,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn download_file_from_candidates_with_policy<V, VFut>(
    client: &DownloadClient,
    source: DownloadSource,
    prefs: &MirrorPreferences,
    candidates: &[String],
    temp_path: &Path,
    cancel: Arc<Notify>,
    policy: FailoverPolicy,
    health: &MirrorHealthCache,
    proxy_gen: u64,
    on_bytes: impl FnMut(u64, u64) + Send + 'static,
    on_verifying: impl FnMut() + Send,
    verify: V,
) -> Result<String, DownloadError>
where
    V: FnMut(&Path) -> VFut,
    VFut: Future<Output = Result<(), DownloadError>>,
{
    let (cancellation, _bridge_guard) = bridge_notify_to_cancellation(cancel);
    download_file_from_candidates_with_policy_and_cancellation(
        client,
        source,
        prefs,
        candidates,
        temp_path,
        cancellation,
        policy,
        health,
        proxy_gen,
        on_bytes,
        on_verifying,
        verify,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn download_file_from_candidates_with_policy_and_cancellation<V, VFut>(
    client: &DownloadClient,
    source: DownloadSource,
    prefs: &MirrorPreferences,
    candidates: &[String],
    temp_path: &Path,
    cancel: DownloadCancellation,
    policy: FailoverPolicy,
    health: &MirrorHealthCache,
    proxy_gen: u64,
    on_bytes: impl FnMut(u64, u64) + Send + 'static,
    mut on_verifying: impl FnMut() + Send,
    mut verify: V,
) -> Result<String, DownloadError>
where
    V: FnMut(&Path) -> VFut,
    VFut: Future<Output = Result<(), DownloadError>>,
{
    if candidates.is_empty() {
        return Err(DownloadError::Validation(
            "No download candidates available".to_string(),
        ));
    }
    if cancel.is_cancelled() {
        return Err(DownloadError::Cancelled);
    }

    let apply_health = should_apply_health_memory(source, prefs);
    let ordered = if apply_health {
        health.reorder_candidates(
            source,
            candidates,
            Instant::now(),
            proxy_gen,
            policy.health_ttl,
        )
    } else {
        candidates.to_vec()
    };

    // Acquire exclusive lock BEFORE establishing any network connection.
    let mut locked_file = Some(tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(DownloadError::Cancelled),
        res = open_and_lock_download_file(temp_path) => res?,
    });

    let sidecar_path = download_source_sidecar_path(temp_path);
    let mut resume_source = tokio::fs::read_to_string(&sidecar_path)
        .await
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let allow_hedging = should_hedge(source, prefs, ordered.len());
    let mut remaining: VecDeque<String> = ordered.into_iter().collect();
    let mut soft_fallbacks: VecDeque<String> = VecDeque::new();
    let mut soft_aborted_for_health: Vec<String> = Vec::new();
    let mut hard_exhausted: HashSet<String> = HashSet::new();
    let progress_cb: ProgressCallback = Arc::new(Mutex::new(Box::new(on_bytes)));
    let mut last_error: Option<DownloadError> = None;

    while !remaining.is_empty() || !soft_fallbacks.is_empty() {
        if cancel.is_cancelled() {
            return Err(DownloadError::Cancelled);
        }
        let mut patient_mode = false;
        if remaining.is_empty() {
            while let Some(soft_url) = soft_fallbacks.pop_front() {
                if !hard_exhausted.contains(&soft_url) {
                    remaining.push_back(soft_url);
                    patient_mode = true;
                    break;
                }
            }
            if remaining.is_empty() {
                break;
            }
        }

        let existing_size = match locked_file.as_ref() {
            Some(file) => file.metadata().await.map(|m| m.len()).unwrap_or(0),
            None => {
                let file = tokio::select! {
                    biased;
                    _ = cancel.cancelled() => return Err(DownloadError::Cancelled),
                    res = open_and_lock_download_file(temp_path) => res?,
                };
                let size = file.metadata().await.map(|m| m.len()).unwrap_or(0);
                locked_file = Some(file);
                size
            }
        };

        let winner = match acquire_next_response(
            client,
            &mut remaining,
            resume_source.as_deref(),
            existing_size,
            allow_hedging && !patient_mode,
            !soft_fallbacks.is_empty(),
            true,
            &policy,
            &cancel,
            None,
            None,
        )
        .await
        {
            Ok(winner) => winner,
            Err((DownloadError::Cancelled, _)) => return Err(DownloadError::Cancelled),
            Err((err, failed)) => {
                let now = Instant::now();
                for url in &failed {
                    hard_exhausted.insert(url.clone());
                    if apply_health {
                        health.record_failure(source, url, now, proxy_gen, policy.health_ttl);
                    }
                }
                last_error = Some(err);
                continue;
            }
        };

        if !winner.failed_before_win.is_empty() {
            let now = Instant::now();
            for url in &winner.failed_before_win {
                hard_exhausted.insert(url.clone());
                if apply_health {
                    health.record_failure(source, url, now, proxy_gen, policy.health_ttl);
                }
            }
        }

        let winner_url = winner.url.clone();

        // Re-queue any hedged candidates that were cancelled in-flight so they remain
        // available as fallbacks if `winner_url` fails mid-stream or fails verification.
        let mut fallback_candidates_after_winner = Vec::new();
        for loser in &winner.hedged_losers {
            if !hard_exhausted.contains(loser) && !remaining.iter().any(|u| u == loser) {
                fallback_candidates_after_winner.push(loser.clone());
            }
        }
        let has_untried_fallback = !patient_mode
            && (!remaining.is_empty() || !fallback_candidates_after_winner.is_empty());
        let has_any_fallback =
            !patient_mode && (has_untried_fallback || !soft_fallbacks.is_empty());

        if let Some(parent) = sidecar_path.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
        let _ = tokio::fs::write(&sidecar_path, &winner_url).await;
        resume_source = Some(winner_url.clone());

        log::info!(
            "[ModelDownload] Streaming from {} (has_fallback={}, patient_mode={})",
            redacted_endpoint(&winner_url),
            has_any_fallback,
            patient_mode
        );

        let mut current_response = Some((winner.response, winner.sent_range));
        let mut zero_progress_retries = 0usize;
        let mut total_resumes = 0usize;
        let mut candidate_succeeded = false;
        let mut soft_aborted = false;

        loop {
            let file = locked_file.as_mut().expect("locked file present");
            let current_size = file.metadata().await.map(|m| m.len()).unwrap_or(0);
            let (response, sent_range) = match current_response.take() {
                Some(resp) => resp,
                None => {
                    let timeout = if has_any_fallback {
                        policy.header_timeout_with_fallback
                    } else {
                        policy.header_timeout_final
                    };
                    let outcome = tokio::select! {
                        biased;
                        _ = cancel.cancelled() => return Err(DownloadError::Cancelled),
                        res = send_header_request(
                            client.clone(),
                            winner_url.clone(),
                            Some(current_size),
                            timeout,
                            None,
                        ) => res,
                    };
                    match outcome {
                        HeaderAttemptOutcome::Ready {
                            response,
                            sent_range,
                            ..
                        } => (response, sent_range),
                        HeaderAttemptOutcome::Failed { error, .. } => {
                            let can_retry_resume_header = !has_any_fallback
                                && is_retryable_header_error(&error)
                                && zero_progress_retries < policy.max_zero_progress_retries_final
                                && total_resumes < policy.max_total_stream_resumes_final;
                            if can_retry_resume_header {
                                zero_progress_retries += 1;
                                total_resumes += 1;
                                let backoff = final_retry_backoff(&policy, zero_progress_retries);
                                log::warn!(
                                    "[ModelDownload] Resume header error from {} (resume #{}, backoff={}ms): {}",
                                    redacted_endpoint(&winner_url),
                                    total_resumes,
                                    backoff.as_millis(),
                                    sanitize_log_text(&error.to_string())
                                );
                                tokio::select! {
                                    biased;
                                    _ = cancel.cancelled() => return Err(DownloadError::Cancelled),
                                    _ = tokio::time::sleep(backoff) => {}
                                }
                                continue;
                            }
                            if has_any_fallback && is_retryable_header_error(&error) {
                                soft_aborted = true;
                            }
                            last_error = Some(error);
                            break;
                        }
                    }
                }
            };

            match stream_response_to_file(
                client,
                &winner_url,
                response,
                sent_range,
                file,
                current_size,
                has_any_fallback,
                has_untried_fallback,
                &policy,
                &cancel,
                &progress_cb,
            )
            .await
            {
                StreamOutcome::Completed => {
                    candidate_succeeded = true;
                    break;
                }
                StreamOutcome::Cancelled => return Err(DownloadError::Cancelled),
                StreamOutcome::Fatal(err) => return Err(err),
                StreamOutcome::RejectCandidate(err) => {
                    log::warn!(
                        "[ModelDownload] Rejecting {} due to validation failure: {}",
                        redacted_endpoint(&winner_url),
                        sanitize_log_text(&err.to_string())
                    );
                    drop(locked_file.take());
                    remove_download_file(temp_path).await;
                    resume_source = None;
                    last_error = Some(err);
                    break;
                }
                StreamOutcome::SwitchCandidate(err) => {
                    soft_aborted = true;
                    last_error = Some(err);
                    break;
                }
                StreamOutcome::RetrySameCandidate {
                    error,
                    made_progress,
                } => {
                    let can_retry = if has_any_fallback {
                        total_resumes < policy.max_stream_recoveries_with_fallback
                    } else {
                        if made_progress {
                            zero_progress_retries = 0;
                        }
                        zero_progress_retries < policy.max_zero_progress_retries_final
                            && total_resumes < policy.max_total_stream_resumes_final
                    };

                    if !can_retry {
                        log::warn!(
                            "[ModelDownload] Stream recovery budget exhausted for {} (resumes={}): {}",
                            redacted_endpoint(&winner_url),
                            total_resumes,
                            sanitize_log_text(&error.to_string())
                        );
                        if has_any_fallback {
                            soft_aborted = true;
                        }
                        last_error = Some(error);
                        break;
                    }

                    zero_progress_retries += 1;
                    total_resumes += 1;
                    let backoff = if has_any_fallback {
                        policy.stream_recovery_backoff_with_fallback
                    } else {
                        final_retry_backoff(&policy, zero_progress_retries)
                    };
                    log::warn!(
                        "[ModelDownload] Stream error from {} (resume #{}, backoff={}ms): {}",
                        redacted_endpoint(&winner_url),
                        total_resumes,
                        backoff.as_millis(),
                        sanitize_log_text(&error.to_string())
                    );
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => return Err(DownloadError::Cancelled),
                        _ = tokio::time::sleep(backoff) => {}
                    }
                }
            }
        }

        if candidate_succeeded {
            // Release file handle before verification/publishing on Windows.
            drop(locked_file.take());
            if cancel.is_cancelled() {
                return Err(DownloadError::Cancelled);
            }
            on_verifying();
            let verify_result = tokio::select! {
                biased;
                _ = cancel.cancelled() => Err(DownloadError::Cancelled),
                res = verify(temp_path) => res,
            };
            match verify_result {
                Ok(()) => {
                    if cancel.is_cancelled() {
                        return Err(DownloadError::Cancelled);
                    }
                    let _ = tokio::fs::remove_file(&sidecar_path).await;
                    if apply_health {
                        let mut losers = winner.failed_before_win;
                        losers.extend(winner.slower_hedged_losers);
                        losers.extend(soft_aborted_for_health);
                        health.record_success(
                            source,
                            &winner_url,
                            &losers,
                            Instant::now(),
                            proxy_gen,
                            policy.health_ttl,
                        );
                    }
                    log::info!(
                        "[ModelDownload] Completed verified download from {}",
                        redacted_endpoint(&winner_url)
                    );
                    return Ok(winner_url);
                }
                Err(DownloadError::Cancelled) => {
                    // Preserve downloaded file for future resume when cancelled during verification.
                    return Err(DownloadError::Cancelled);
                }
                Err(
                    error @ (DownloadError::HashMismatch { .. } | DownloadError::Validation(_)),
                ) => {
                    log::warn!(
                        "[ModelDownload] Integrity verification failed for {}: {}",
                        redacted_endpoint(&winner_url),
                        sanitize_log_text(&error.to_string())
                    );
                    remove_download_file(temp_path).await;
                    resume_source = None;
                    last_error = Some(error);
                }
                Err(error) => {
                    remove_download_file(temp_path).await;
                    return Err(error);
                }
            }
        }

        if soft_aborted && !patient_mode {
            // Keep reachable soft-aborted mirrors as last-resort patient fallbacks if all
            // untried candidates fail to connect or fail verification.
            if !hard_exhausted.contains(&winner_url)
                && !soft_fallbacks.iter().any(|u| u == &winner_url)
            {
                soft_fallbacks.push_back(winner_url.clone());
            }
            if !soft_aborted_for_health.iter().any(|u| u == &winner_url) {
                soft_aborted_for_health.push(winner_url.clone());
            }
        } else {
            // Hard failure (or failed even in patient mode): exhaust and demote candidate.
            hard_exhausted.insert(winner_url.clone());
            if apply_health {
                health.record_failure(
                    source,
                    &winner_url,
                    Instant::now(),
                    proxy_gen,
                    policy.health_ttl,
                );
            }
        }

        for loser in fallback_candidates_after_winner {
            if !hard_exhausted.contains(&loser) && !remaining.iter().any(|u| u == &loser) {
                remaining.push_back(loser);
            }
        }
        if !remaining.is_empty() || !soft_fallbacks.is_empty() {
            // Drop and clear partial bytes before switching to a different candidate source.
            drop(locked_file.take());
            remove_download_file(temp_path).await;
            resume_source = None;
        }
    }

    Err(last_error
        .unwrap_or_else(|| sanitize_network_error(client, "All download candidates failed")))
}

/// Downloads bytes into memory across `candidates` with Hedged Start, stall/low-speed
/// fallback, size cap, and per-candidate verification (used by Desktop app updates).
#[allow(clippy::too_many_arguments)]
pub async fn download_bytes_from_candidates<V>(
    client: &DownloadClient,
    source: DownloadSource,
    prefs: &MirrorPreferences,
    candidates: &[String],
    max_bytes: usize,
    prealloc_cap: usize,
    cancel: Arc<Notify>,
    on_started: impl FnMut(Option<u64>) + Send,
    on_chunk: impl FnMut(usize) + Send,
    verify: V,
) -> Result<Vec<u8>, DownloadError>
where
    V: FnMut(&[u8]) -> Result<(), DownloadError>,
{
    let ephemeral_health;
    let health = if *client.proxy_config() == global_network_proxy_config() {
        global_mirror_health()
    } else {
        ephemeral_health = MirrorHealthCache::new();
        &ephemeral_health
    };
    download_bytes_from_candidates_with_policy(
        client,
        source,
        prefs,
        candidates,
        max_bytes,
        prealloc_cap,
        cancel,
        FailoverPolicy::default(),
        health,
        network_proxy_generation(),
        on_started,
        on_chunk,
        verify,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn download_bytes_from_candidates_with_policy<V>(
    client: &DownloadClient,
    source: DownloadSource,
    prefs: &MirrorPreferences,
    candidates: &[String],
    max_bytes: usize,
    prealloc_cap: usize,
    cancel: Arc<Notify>,
    policy: FailoverPolicy,
    health: &MirrorHealthCache,
    proxy_gen: u64,
    mut on_started: impl FnMut(Option<u64>) + Send,
    mut on_chunk: impl FnMut(usize) + Send,
    mut verify: V,
) -> Result<Vec<u8>, DownloadError>
where
    V: FnMut(&[u8]) -> Result<(), DownloadError>,
{
    let max_bytes = policy.max_bytes.map_or(max_bytes, |limit| {
        max_bytes.min(usize::try_from(limit).unwrap_or(usize::MAX))
    });

    if candidates.is_empty() {
        return Err(DownloadError::Validation(
            "No download candidates available".to_string(),
        ));
    }

    let (cancel, _bridge_guard) = bridge_notify_to_cancellation(cancel);
    if cancel.is_cancelled() {
        return Err(DownloadError::Cancelled);
    }

    let apply_health = should_apply_health_memory(source, prefs);
    let ordered = if apply_health {
        health.reorder_candidates(
            source,
            candidates,
            Instant::now(),
            proxy_gen,
            policy.health_ttl,
        )
    } else {
        candidates.to_vec()
    };

    let allow_hedging = should_hedge(source, prefs, ordered.len());
    let mut remaining: VecDeque<String> = ordered.into_iter().collect();
    let mut soft_fallbacks: VecDeque<String> = VecDeque::new();
    let mut soft_aborted_for_health: Vec<String> = Vec::new();
    let mut hard_exhausted: HashSet<String> = HashSet::new();
    let mut last_error: Option<DownloadError> = None;

    while !remaining.is_empty() || !soft_fallbacks.is_empty() {
        if cancel.is_cancelled() {
            return Err(DownloadError::Cancelled);
        }
        let mut patient_mode = false;
        if remaining.is_empty() {
            while let Some(soft_url) = soft_fallbacks.pop_front() {
                if !hard_exhausted.contains(&soft_url) {
                    remaining.push_back(soft_url);
                    patient_mode = true;
                    break;
                }
            }
            if remaining.is_empty() {
                break;
            }
        }

        let winner = match acquire_next_response(
            client,
            &mut remaining,
            None,
            0,
            allow_hedging && !patient_mode,
            !soft_fallbacks.is_empty(),
            true,
            &policy,
            &cancel,
            None,
            None,
        )
        .await
        {
            Ok(winner) => winner,
            Err((DownloadError::Cancelled, _)) => return Err(DownloadError::Cancelled),
            Err((err, failed)) => {
                let now = Instant::now();
                for url in &failed {
                    hard_exhausted.insert(url.clone());
                    if apply_health {
                        health.record_failure(source, url, now, proxy_gen, policy.health_ttl);
                    }
                }
                last_error = Some(err);
                continue;
            }
        };

        if !winner.failed_before_win.is_empty() {
            let now = Instant::now();
            for url in &winner.failed_before_win {
                hard_exhausted.insert(url.clone());
                if apply_health {
                    health.record_failure(source, url, now, proxy_gen, policy.health_ttl);
                }
            }
        }

        let winner_url = winner.url.clone();

        let mut fallback_candidates_after_winner = Vec::new();
        for loser in &winner.hedged_losers {
            if !hard_exhausted.contains(loser) && !remaining.iter().any(|u| u == loser) {
                fallback_candidates_after_winner.push(loser.clone());
            }
        }
        let has_untried_fallback = !patient_mode
            && (!remaining.is_empty() || !fallback_candidates_after_winner.is_empty());
        let has_any_fallback =
            !patient_mode && (has_untried_fallback || !soft_fallbacks.is_empty());

        let mut current_response = Some(winner.response);
        let mut byte_retries = 0usize;
        let mut soft_aborted = false;
        let mut downloaded_buffer: Option<Vec<u8>> = None;

        loop {
            let response = match current_response.take() {
                Some(resp) => resp,
                None => {
                    let retry_header_timeout = if has_any_fallback {
                        policy.header_timeout_with_fallback
                    } else {
                        policy.header_timeout_final
                    };
                    let outcome = tokio::select! {
                        biased;
                        _ = cancel.cancelled() => return Err(DownloadError::Cancelled),
                        res = send_header_request(
                            client.clone(),
                            winner_url.clone(),
                            None,
                            retry_header_timeout,
                            None,
                        ) => res,
                    };
                    match outcome {
                        HeaderAttemptOutcome::Ready { response, .. } => response,
                        HeaderAttemptOutcome::Failed { error, .. } => {
                            if !has_any_fallback
                                && is_retryable_header_error(&error)
                                && byte_retries < policy.max_final_byte_stream_retries
                            {
                                byte_retries += 1;
                                let backoff = final_retry_backoff(&policy, byte_retries);
                                tokio::select! {
                                    biased;
                                    _ = cancel.cancelled() => return Err(DownloadError::Cancelled),
                                    _ = tokio::time::sleep(backoff) => {}
                                }
                                continue;
                            }
                            if has_any_fallback && is_retryable_header_error(&error) {
                                soft_aborted = true;
                            }
                            last_error = Some(error);
                            break;
                        }
                    }
                }
            };

            let content_length = response.content_length();
            if let Some(len) = content_length
                && len > max_bytes as u64
            {
                last_error = Some(DownloadError::Validation(format!(
                    "Package from {} exceeds maximum size ({len} bytes)",
                    redacted_endpoint(&winner_url)
                )));
                break;
            }

            on_started(content_length);
            let prealloc = content_length
                .and_then(|len| usize::try_from(len).ok())
                .map_or(0, |len| len.min(prealloc_cap));
            let mut buffer = Vec::with_capacity(prealloc);
            let total_size = content_length.unwrap_or(0);
            let mut stream = response.bytes_stream();
            let mut monitor = StreamMonitor::new(Instant::now());
            let mut tick_interval = tokio::time::interval(policy.monitor_tick);
            tick_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            tick_interval.tick().await;

            let mut stream_err: Option<DownloadError> = None;
            loop {
                if has_any_fallback {
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => return Err(DownloadError::Cancelled),
                        _ = tick_interval.tick() => {
                            if let Some(reason) = monitor.check(
                                Instant::now(),
                                buffer.len() as u64,
                                total_size,
                                &policy,
                                has_untried_fallback,
                            ) {
                                let msg = format_stream_abort_reason(reason, &policy);
                                soft_aborted = true;
                                stream_err = Some(sanitize_network_error(client, &msg));
                                break;
                            }
                        }
                        maybe_item = stream.next() => {
                            match maybe_item {
                                Some(Ok(bytes)) => {
                                    let len = bytes.len();
                                    if buffer.len().saturating_add(len) > max_bytes {
                                        stream_err = Some(DownloadError::Validation(format!(
                                            "Package from {} exceeded maximum allowed size",
                                            redacted_endpoint(&winner_url)
                                        )));
                                        break;
                                    }
                                    buffer.extend_from_slice(&bytes);
                                    on_chunk(len);
                                    monitor.record_bytes(Instant::now(), len as u64, policy.low_speed_window);
                                }
                                Some(Err(err)) => {
                                    stream_err = Some(DownloadError::from_reqwest_with_proxy(
                                        err,
                                        client.proxy_config(),
                                    ));
                                    break;
                                }
                                None => break,
                            }
                        }
                    }
                } else {
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => return Err(DownloadError::Cancelled),
                        maybe_item = stream.next() => {
                            match maybe_item {
                                Some(Ok(bytes)) => {
                                    let len = bytes.len();
                                    if buffer.len().saturating_add(len) > max_bytes {
                                        stream_err = Some(DownloadError::Validation(format!(
                                            "Package from {} exceeded maximum allowed size",
                                            redacted_endpoint(&winner_url)
                                        )));
                                        break;
                                    }
                                    buffer.extend_from_slice(&bytes);
                                    on_chunk(len);
                                }
                                Some(Err(err)) => {
                                    stream_err = Some(DownloadError::from_reqwest_with_proxy(
                                        err,
                                        client.proxy_config(),
                                    ));
                                    break;
                                }
                                None => break,
                            }
                        }
                    }
                }
            }

            if stream_err.is_none() && total_size > 0 && (buffer.len() as u64) < total_size {
                stream_err = Some(sanitize_network_error(
                    client,
                    &format!("Stream ended early ({}/{total_size} bytes)", buffer.len()),
                ));
            }

            if let Some(err) = stream_err {
                log::warn!(
                    "[ModelDownload] Byte download failed from {}: {}",
                    redacted_endpoint(&winner_url),
                    sanitize_log_text(&err.to_string())
                );
                let is_network_err = matches!(err, DownloadError::Network(_));
                if !soft_aborted && is_network_err {
                    let retry_budget = if has_any_fallback {
                        policy.max_stream_recoveries_with_fallback
                    } else {
                        policy.max_final_byte_stream_retries
                    };
                    if byte_retries < retry_budget {
                        byte_retries += 1;
                        let backoff = if has_any_fallback {
                            policy.stream_recovery_backoff_with_fallback
                        } else {
                            final_retry_backoff(&policy, byte_retries)
                        };
                        log::warn!(
                            "[ModelDownload] Retrying byte download from {} (attempt #{}, backoff={}ms)",
                            redacted_endpoint(&winner_url),
                            byte_retries + 1,
                            backoff.as_millis()
                        );
                        tokio::select! {
                            biased;
                            _ = cancel.cancelled() => return Err(DownloadError::Cancelled),
                            _ = tokio::time::sleep(backoff) => {}
                        }
                        continue;
                    }
                    if has_any_fallback {
                        soft_aborted = true;
                    }
                }
                last_error = Some(err);
                break;
            }

            downloaded_buffer = Some(buffer);
            break;
        }

        if let Some(buffer) = downloaded_buffer {
            match verify(&buffer) {
                Ok(()) => {
                    if apply_health {
                        let mut losers = winner.failed_before_win;
                        losers.extend(winner.slower_hedged_losers);
                        losers.extend(soft_aborted_for_health);
                        health.record_success(
                            source,
                            &winner_url,
                            &losers,
                            Instant::now(),
                            proxy_gen,
                            policy.health_ttl,
                        );
                    }
                    return Ok(buffer);
                }
                Err(err) => {
                    log::warn!(
                        "[ModelDownload] Verification failed for {}: {}",
                        redacted_endpoint(&winner_url),
                        sanitize_log_text(&err.to_string())
                    );
                    last_error = Some(err);
                }
            }
        }

        if soft_aborted && !patient_mode {
            if !hard_exhausted.contains(&winner_url)
                && !soft_fallbacks.iter().any(|u| u == &winner_url)
            {
                soft_fallbacks.push_back(winner_url.clone());
            }
            if !soft_aborted_for_health.iter().any(|u| u == &winner_url) {
                soft_aborted_for_health.push(winner_url.clone());
            }
        } else {
            hard_exhausted.insert(winner_url.clone());
            if apply_health {
                health.record_failure(
                    source,
                    &winner_url,
                    Instant::now(),
                    proxy_gen,
                    policy.health_ttl,
                );
            }
        }

        for loser in fallback_candidates_after_winner {
            if !hard_exhausted.contains(&loser) && !remaining.iter().any(|u| u == &loser) {
                remaining.push_back(loser);
            }
        }
    }

    Err(last_error.unwrap_or_else(|| {
        sanitize_network_error(client, "Failed to download bytes from all candidates")
    }))
}

/// Fetches and parses a small text/JSON resource (e.g. release or updater manifest)
/// across `candidates` using Hedged Start and health memory.
#[allow(clippy::too_many_arguments)]
pub async fn fetch_parsed_from_candidates<T, P>(
    client: &DownloadClient,
    source: DownloadSource,
    prefs: &MirrorPreferences,
    candidates: &[String],
    accept_header: Option<&str>,
    overall_deadline: Option<Instant>,
    parse: P,
) -> Result<T, DownloadError>
where
    P: FnMut(&str, &str) -> Result<T, DownloadError>,
{
    let ephemeral_health;
    let health = if *client.proxy_config() == global_network_proxy_config() {
        global_mirror_health()
    } else {
        ephemeral_health = MirrorHealthCache::new();
        &ephemeral_health
    };
    fetch_parsed_from_candidates_with_policy(
        client,
        source,
        prefs,
        candidates,
        accept_header,
        overall_deadline,
        FailoverPolicy::default(),
        health,
        network_proxy_generation(),
        parse,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn fetch_parsed_from_candidates_with_policy<T, P>(
    client: &DownloadClient,
    source: DownloadSource,
    prefs: &MirrorPreferences,
    candidates: &[String],
    accept_header: Option<&str>,
    overall_deadline: Option<Instant>,
    policy: FailoverPolicy,
    health: &MirrorHealthCache,
    proxy_gen: u64,
    mut parse: P,
) -> Result<T, DownloadError>
where
    P: FnMut(&str, &str) -> Result<T, DownloadError>,
{
    if candidates.is_empty() {
        return Err(DownloadError::Validation(
            "No download candidates available".to_string(),
        ));
    }

    let apply_health = should_apply_health_memory(source, prefs);
    let ordered = if apply_health {
        health.reorder_candidates(
            source,
            candidates,
            Instant::now(),
            proxy_gen,
            policy.health_ttl,
        )
    } else {
        candidates.to_vec()
    };

    let allow_hedging = should_hedge(source, prefs, ordered.len());
    let mut remaining: VecDeque<String> = ordered.into_iter().collect();
    let mut exhausted: HashSet<String> = HashSet::new();
    let cancel = DownloadCancellation::new();
    let mut last_error: Option<DownloadError> = None;

    while !remaining.is_empty() {
        let winner = match acquire_next_response(
            client,
            &mut remaining,
            None,
            0,
            allow_hedging,
            false,
            false,
            &policy,
            &cancel,
            accept_header,
            overall_deadline,
        )
        .await
        {
            Ok(winner) => winner,
            Err((err, failed)) => {
                let deadline_expired = overall_deadline.is_some_and(|d| Instant::now() >= d);
                if apply_health && !deadline_expired {
                    let now = Instant::now();
                    for url in &failed {
                        health.record_failure(source, url, now, proxy_gen, policy.health_ttl);
                    }
                }
                last_error = Some(err);
                break;
            }
        };

        let deadline_expired = overall_deadline.is_some_and(|d| Instant::now() >= d);
        if apply_health && !deadline_expired {
            let now = Instant::now();
            for url in &winner.failed_before_win {
                health.record_failure(source, url, now, proxy_gen, policy.health_ttl);
            }
        }

        let winner_url = winner.url.clone();
        exhausted.insert(winner_url.clone());

        let mut fallback_candidates_after_winner = Vec::new();
        for loser in &winner.hedged_losers {
            if !exhausted.contains(loser) && !remaining.iter().any(|u| u == loser) {
                fallback_candidates_after_winner.push(loser.clone());
            }
        }
        let has_more_candidates =
            !remaining.is_empty() || !fallback_candidates_after_winner.is_empty();
        let default_body_timeout = if has_more_candidates {
            policy.header_timeout_with_fallback
        } else {
            policy.header_timeout_final
        };
        let body_timeout = overall_deadline.map_or(default_body_timeout, |d| {
            d.saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1))
        });

        let body_result =
            match policy.max_bytes {
                Some(limit) => tokio::time::timeout(body_timeout, async {
                    if let Some(len) = winner.response.content_length()
                        && len > limit
                    {
                        return Err(DownloadError::Validation(format!(
                            "Response from {} exceeds maximum size ({len} bytes)",
                            redacted_endpoint(&winner_url)
                        )));
                    }
                    let max_len = usize::try_from(limit).unwrap_or(usize::MAX);
                    let mut buf = Vec::new();
                    let mut stream = winner.response.bytes_stream();
                    while let Some(chunk) = stream.next().await {
                        let chunk = chunk.map_err(|err| {
                            DownloadError::from_reqwest_with_proxy(err, client.proxy_config())
                        })?;
                        if buf
                            .len()
                            .checked_add(chunk.len())
                            .is_none_or(|next| next > max_len)
                        {
                            return Err(DownloadError::Validation(format!(
                                "Response from {} exceeded maximum allowed size of {limit} bytes",
                                redacted_endpoint(&winner_url)
                            )));
                        }
                        buf.extend_from_slice(&chunk);
                    }
                    String::from_utf8(buf).map_err(|err| {
                        DownloadError::Validation(format!(
                            "Response from {} is not valid UTF-8: {err}",
                            redacted_endpoint(&winner_url)
                        ))
                    })
                })
                .await,
                None => {
                    tokio::time::timeout(body_timeout, async {
                        winner.response.text().await.map_err(|err| {
                            DownloadError::from_reqwest_with_proxy(err, client.proxy_config())
                        })
                    })
                    .await
                }
            };

        match body_result {
            Ok(Ok(body)) => match parse(&winner_url, &body) {
                Ok(parsed) => {
                    if apply_health {
                        let mut losers = winner.failed_before_win;
                        losers.extend(winner.slower_hedged_losers);
                        health.record_success(
                            source,
                            &winner_url,
                            &losers,
                            Instant::now(),
                            proxy_gen,
                            policy.health_ttl,
                        );
                    }
                    return Ok(parsed);
                }
                Err(err) => {
                    last_error = Some(err);
                }
            },
            Ok(Err(err)) => {
                last_error = Some(err);
            }
            Err(_) => {
                last_error = Some(sanitize_network_error(
                    client,
                    "Timed out reading response body",
                ));
            }
        }

        let deadline_expired = overall_deadline.is_some_and(|d| Instant::now() >= d);
        if apply_health && !deadline_expired {
            health.record_failure(
                source,
                &winner_url,
                Instant::now(),
                proxy_gen,
                policy.health_ttl,
            );
        }
        for loser in fallback_candidates_after_winner {
            remaining.push_back(loser);
        }
    }

    Err(last_error
        .unwrap_or_else(|| sanitize_network_error(client, "All manifest candidates failed")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downloads::verify_download_file;
    use axum::Router;
    use axum::body::Body;
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::IntoResponse;
    use axum::routing::get;
    use sha2::{Digest, Sha256};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn fast_policy() -> FailoverPolicy {
        FailoverPolicy {
            hedge_delay: Duration::from_millis(80),
            max_inflight_hedges: 2,
            header_timeout_with_fallback: Duration::from_millis(400),
            header_timeout_final: Duration::from_millis(800),
            stall_timeout_with_fallback: Duration::from_millis(180),
            low_speed_grace: Duration::from_millis(40),
            low_speed_window: Duration::from_millis(120),
            low_speed_min_bytes_per_sec: 100_000,
            low_speed_min_remaining_secs: 2,
            max_stream_recoveries_with_fallback: 1,
            max_zero_progress_retries_final: 2,
            max_total_stream_resumes_final: 6,
            max_final_header_retries: 2,
            max_final_byte_stream_retries: 2,
            final_retry_base_backoff: Duration::from_millis(20),
            health_ttl: Duration::from_secs(60),
            monitor_tick: Duration::from_millis(30),
            stream_recovery_backoff_with_fallback: Duration::from_millis(20),
            max_bytes: None,
        }
    }

    async fn spawn_server(app: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        format!("http://{addr}")
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    #[tokio::test]
    async fn hedged_start_skips_mirror_when_primary_is_fast() {
        let primary_hits = Arc::new(AtomicUsize::new(0));
        let mirror_hits = Arc::new(AtomicUsize::new(0));
        let payload = b"fast-primary-model".to_vec();
        let expected_sha = sha256_hex(&payload);

        let p_hits = Arc::clone(&primary_hits);
        let p_body = payload.clone();
        let primary = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let hits = Arc::clone(&p_hits);
                let body = p_body.clone();
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    body
                }
            }),
        ))
        .await;

        let m_hits = Arc::clone(&mirror_hits);
        let m_body = payload.clone();
        let mirror = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let hits = Arc::clone(&m_hits);
                let body = m_body.clone();
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    body
                }
            }),
        ))
        .await;

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let client = DownloadClient::try_new().unwrap();
        let health = MirrorHealthCache::new();
        let candidates = vec![format!("{primary}/file"), format!("{mirror}/file")];

        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::HuggingFace,
            &MirrorPreferences::default(),
            &candidates,
            &temp_path,
            Arc::new(Notify::new()),
            fast_policy(),
            &health,
            1,
            |_, _| {},
            || {},
            |path| {
                let path = path.to_path_buf();
                let sha = expected_sha.clone();
                async move { verify_download_file(&path, Some(&sha)).await }
            },
        )
        .await
        .unwrap();

        assert_eq!(winner, candidates[0]);
        assert_eq!(primary_hits.load(Ordering::SeqCst), 1);
        assert_eq!(mirror_hits.load(Ordering::SeqCst), 0);
        assert_eq!(std::fs::read(&temp_path).unwrap(), payload);
    }

    #[tokio::test]
    async fn hedged_start_switches_to_mirror_quickly_when_primary_hangs() {
        let payload = b"mirror-rescued-model".to_vec();
        let expected_sha = sha256_hex(&payload);

        let primary = spawn_server(Router::new().route(
            "/file",
            get(|| async {
                tokio::time::sleep(Duration::from_secs(5)).await;
                "too-late"
            }),
        ))
        .await;

        let m_body = payload.clone();
        let mirror = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let body = m_body.clone();
                async move { body }
            }),
        ))
        .await;

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let client = DownloadClient::try_new().unwrap();
        let health = MirrorHealthCache::new();
        let candidates = vec![format!("{primary}/file"), format!("{mirror}/file")];

        let started = Instant::now();
        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::HuggingFace,
            &MirrorPreferences::default(),
            &candidates,
            &temp_path,
            Arc::new(Notify::new()),
            fast_policy(),
            &health,
            1,
            |_, _| {},
            || {},
            |path| {
                let path = path.to_path_buf();
                let sha = expected_sha.clone();
                async move { verify_download_file(&path, Some(&sha)).await }
            },
        )
        .await
        .unwrap();

        let elapsed = started.elapsed();
        assert_eq!(winner, candidates[1]);
        // Should finish near hedge_delay (80ms), well before header_timeout_with_fallback (400ms)
        assert!(
            elapsed < Duration::from_millis(350),
            "hedged fallback took too long: {elapsed:?}"
        );
        assert_eq!(std::fs::read(&temp_path).unwrap(), payload);

        // Health memory should now put mirror first for the next Auto download.
        let reordered = health.reorder_candidates(
            DownloadSource::HuggingFace,
            &candidates,
            Instant::now(),
            1,
            Duration::from_secs(60),
        );
        assert_eq!(reordered[0], candidates[1]);
        assert_eq!(reordered[1], candidates[0]);
    }

    #[tokio::test]
    async fn direct_strategy_does_not_speculatively_hedge() {
        let mirror_hits = Arc::new(AtomicUsize::new(0));
        let payload = b"direct-delayed-ok".to_vec();
        let expected_sha = sha256_hex(&payload);

        let p_body = payload.clone();
        let primary = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let body = p_body.clone();
                async move {
                    // Slower than hedge_delay (80ms) but faster than header_timeout_with_fallback (400ms)
                    tokio::time::sleep(Duration::from_millis(160)).await;
                    body
                }
            }),
        ))
        .await;

        let m_hits = Arc::clone(&mirror_hits);
        let mirror = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let hits = Arc::clone(&m_hits);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    "mirror-body"
                }
            }),
        ))
        .await;

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let client = DownloadClient::try_new().unwrap();
        let health = MirrorHealthCache::new();
        let prefs = MirrorPreferences {
            huggingface_mirror: HuggingFaceMirrorStrategy::Direct,
            ..Default::default()
        };
        let candidates = vec![format!("{primary}/file"), format!("{mirror}/file")];

        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::HuggingFace,
            &prefs,
            &candidates,
            &temp_path,
            Arc::new(Notify::new()),
            fast_policy(),
            &health,
            1,
            |_, _| {},
            || {},
            |path| {
                let path = path.to_path_buf();
                let sha = expected_sha.clone();
                async move { verify_download_file(&path, Some(&sha)).await }
            },
        )
        .await
        .unwrap();

        assert_eq!(winner, candidates[0]);
        assert_eq!(mirror_hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn stall_mid_stream_fails_over_to_next_candidate() {
        let payload = b"clean-second-candidate".to_vec();
        let expected_sha = sha256_hex(&payload);

        let stalled = spawn_server(Router::new().route(
            "/file",
            get(|| async {
                let stream = async_stream_stall();
                (
                    [(axum::http::header::CONTENT_LENGTH, "100000")],
                    Body::from_stream(stream),
                )
            }),
        ))
        .await;

        let good_body = payload.clone();
        let good = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let body = good_body.clone();
                async move { body }
            }),
        ))
        .await;

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let client = DownloadClient::try_new().unwrap();
        let health = MirrorHealthCache::new();
        let candidates = vec![format!("{stalled}/file"), format!("{good}/file")];

        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::GitHub,
            &MirrorPreferences::default(),
            &candidates,
            &temp_path,
            Arc::new(Notify::new()),
            fast_policy(),
            &health,
            1,
            |_, _| {},
            || {},
            |path| {
                let path = path.to_path_buf();
                let sha = expected_sha.clone();
                async move { verify_download_file(&path, Some(&sha)).await }
            },
        )
        .await
        .unwrap();

        assert_eq!(winner, candidates[1]);
        assert_eq!(std::fs::read(&temp_path).unwrap(), payload);
    }

    fn async_stream_stall()
    -> impl futures_util::Stream<Item = Result<axum::body::Bytes, std::io::Error>> {
        futures_util::stream::unfold(0u8, |state| async move {
            if state == 0 {
                Some((Ok(axum::body::Bytes::from_static(b"partial")), 1))
            } else {
                tokio::time::sleep(Duration::from_secs(5)).await;
                None
            }
        })
    }

    #[tokio::test]
    async fn low_speed_large_stream_fails_over_while_final_slow_candidate_completes() {
        let payload = b"fast-mirror-after-slow-primary".to_vec();
        let expected_sha = sha256_hex(&payload);

        // Sends 100 bytes every 40ms (~2.5 KB/s << 100 KB/s threshold), advertising 1 MB total
        let slow_primary = spawn_server(Router::new().route(
            "/file",
            get(|| async {
                let stream = futures_util::stream::unfold(0usize, |step| async move {
                    if step >= 50 {
                        return None;
                    }
                    tokio::time::sleep(Duration::from_millis(40)).await;
                    Some((
                        Ok::<_, std::io::Error>(axum::body::Bytes::from(vec![b'a'; 100])),
                        step + 1,
                    ))
                });
                (
                    [(axum::http::header::CONTENT_LENGTH, "1048576")],
                    Body::from_stream(stream),
                )
            }),
        ))
        .await;

        let good_body = payload.clone();
        let fast_mirror = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let body = good_body.clone();
                async move { body }
            }),
        ))
        .await;

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let client = DownloadClient::try_new().unwrap();
        let health = MirrorHealthCache::new();
        let candidates = vec![
            format!("{slow_primary}/file"),
            format!("{fast_mirror}/file"),
        ];

        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::HuggingFace,
            &MirrorPreferences::default(),
            &candidates,
            &temp_path,
            Arc::new(Notify::new()),
            fast_policy(),
            &health,
            1,
            |_, _| {},
            || {},
            |path| {
                let path = path.to_path_buf();
                let sha = expected_sha.clone();
                async move { verify_download_file(&path, Some(&sha)).await }
            },
        )
        .await
        .unwrap();

        assert_eq!(winner, candidates[1]);
        assert_eq!(std::fs::read(&temp_path).unwrap(), payload);

        // Now verify a slow FINAL candidate (no backup) is NOT aborted by low-speed check.
        let slow_final_payload = vec![b'z'; 500];
        let slow_final_sha = sha256_hex(&slow_final_payload);
        let slow_final = spawn_server(Router::new().route(
            "/file",
            get(|| async {
                let stream = futures_util::stream::unfold(0usize, |step| async move {
                    if step >= 5 {
                        return None;
                    }
                    tokio::time::sleep(Duration::from_millis(45)).await;
                    Some((
                        Ok::<_, std::io::Error>(axum::body::Bytes::from(vec![b'z'; 100])),
                        step + 1,
                    ))
                });
                (
                    [(axum::http::header::CONTENT_LENGTH, "500")],
                    Body::from_stream(stream),
                )
            }),
        ))
        .await;

        let final_path = temp.path().join("final.onnx.download");
        let single_candidate = vec![format!("{slow_final}/file")];
        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::HuggingFace,
            &MirrorPreferences::default(),
            &single_candidate,
            &final_path,
            Arc::new(Notify::new()),
            fast_policy(),
            &MirrorHealthCache::new(),
            1,
            |_, _| {},
            || {},
            |path| {
                let path = path.to_path_buf();
                let sha = slow_final_sha.clone();
                async move { verify_download_file(&path, Some(&sha)).await }
            },
        )
        .await
        .unwrap();

        assert_eq!(winner, single_candidate[0]);
        assert_eq!(std::fs::read(&final_path).unwrap(), slow_final_payload);
    }

    #[tokio::test]
    async fn flaky_stream_disconnects_do_not_loop_infinitely_and_fail_over() {
        let flaky_hits = Arc::new(AtomicUsize::new(0));
        let payload = b"stable-mirror-bytes".to_vec();
        let expected_sha = sha256_hex(&payload);

        let hits_clone = Arc::clone(&flaky_hits);
        let flaky = spawn_server(Router::new().route(
            "/file",
            get(move |headers: HeaderMap| {
                let hits = Arc::clone(&hits_clone);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    let is_range = headers.contains_key(RANGE);
                    let status = if is_range {
                        StatusCode::PARTIAL_CONTENT
                    } else {
                        StatusCode::OK
                    };
                    let stream = futures_util::stream::unfold(0u8, |step| async move {
                        if step == 0 {
                            Some((Ok(axum::body::Bytes::from_static(b"tiny-chunk")), 1))
                        } else if step == 1 {
                            tokio::time::sleep(Duration::from_millis(20)).await;
                            Some((
                                Err(std::io::Error::new(
                                    std::io::ErrorKind::ConnectionReset,
                                    "simulated reset",
                                )),
                                2,
                            ))
                        } else {
                            None
                        }
                    });
                    (
                        status,
                        [(axum::http::header::CONTENT_LENGTH, "100000")],
                        Body::from_stream(stream),
                    )
                        .into_response()
                }
            }),
        ))
        .await;

        let good_body = payload.clone();
        let stable = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let body = good_body.clone();
                async move { body }
            }),
        ))
        .await;

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let client = DownloadClient::try_new().unwrap();
        let health = MirrorHealthCache::new();
        let candidates = vec![format!("{flaky}/file"), format!("{stable}/file")];

        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::GitHub,
            &MirrorPreferences::default(),
            &candidates,
            &temp_path,
            Arc::new(Notify::new()),
            fast_policy(),
            &health,
            1,
            |_, _| {},
            || {},
            |path| {
                let path = path.to_path_buf();
                let sha = expected_sha.clone();
                async move { verify_download_file(&path, Some(&sha)).await }
            },
        )
        .await
        .unwrap();

        assert_eq!(winner, candidates[1]);
        // Initial request + 1 bounded recovery attempt = 2 hits max, then fail over.
        assert_eq!(flaky_hits.load(Ordering::SeqCst), 2);
        assert_eq!(std::fs::read(&temp_path).unwrap(), payload);
    }

    #[test]
    fn health_cache_reorders_demotes_and_invalidates_on_proxy_change_or_ttl() {
        let cache = MirrorHealthCache::new();
        let base = Instant::now();
        let ttl = Duration::from_secs(600);
        let candidates = vec![
            "https://huggingface.co/org/repo/resolve/main/a.onnx".to_string(),
            "https://www.modelscope.cn/models/org/repo/resolve/master/a.onnx".to_string(),
            "https://hf-mirror.com/org/repo/resolve/main/a.onnx".to_string(),
        ];

        cache.record_failure(DownloadSource::HuggingFace, &candidates[0], base, 1, ttl);
        cache.record_success(
            DownloadSource::HuggingFace,
            &candidates[1],
            &[],
            base + Duration::from_secs(1),
            1,
            ttl,
        );

        let reordered = cache.reorder_candidates(
            DownloadSource::HuggingFace,
            &candidates,
            base + Duration::from_secs(5),
            1,
            ttl,
        );
        assert_eq!(
            reordered,
            vec![
                candidates[1].clone(),
                candidates[2].clone(),
                candidates[0].clone()
            ]
        );

        // Changing proxy generation immediately resets cache.
        let after_proxy_change = cache.reorder_candidates(
            DownloadSource::HuggingFace,
            &candidates,
            base + Duration::from_secs(6),
            2,
            ttl,
        );
        assert_eq!(after_proxy_change, candidates);

        // Re-record and verify TTL expiry resets cache.
        cache.record_failure(DownloadSource::HuggingFace, &candidates[0], base, 2, ttl);
        let after_ttl = cache.reorder_candidates(
            DownloadSource::HuggingFace,
            &candidates,
            base + ttl + Duration::from_secs(1),
            2,
            ttl,
        );
        assert_eq!(after_ttl, candidates);
    }

    #[tokio::test]
    async fn partial_resume_only_sends_range_for_matching_sidecar_source() {
        let range_headers = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
        let full_payload = b"0123456789abcdefghij".to_vec();
        let expected_sha = sha256_hex(&full_payload);

        let mirror_ranges = Arc::clone(&range_headers);
        let mirror_body = full_payload.clone();
        let mirror = spawn_server(Router::new().route(
            "/file",
            get(move |headers: HeaderMap| {
                let ranges = Arc::clone(&mirror_ranges);
                let body = mirror_body.clone();
                async move {
                    let hdr = headers
                        .get(RANGE)
                        .and_then(|v| v.to_str().ok())
                        .map(ToString::to_string);
                    ranges.lock().unwrap().push(hdr);
                    body
                }
            }),
        ))
        .await;

        let failing_primary = spawn_server(
            Router::new().route("/file", get(|| async { StatusCode::SERVICE_UNAVAILABLE })),
        )
        .await;

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let sidecar = download_source_sidecar_path(&temp_path);
        std::fs::write(&temp_path, &full_payload[..10]).unwrap();
        std::fs::write(&sidecar, format!("{failing_primary}/file")).unwrap();

        let client = DownloadClient::try_new().unwrap();
        let candidates = vec![format!("{failing_primary}/file"), format!("{mirror}/file")];

        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::HuggingFace,
            &MirrorPreferences::default(),
            &candidates,
            &temp_path,
            Arc::new(Notify::new()),
            fast_policy(),
            &MirrorHealthCache::new(),
            1,
            |_, _| {},
            || {},
            |path| {
                let path = path.to_path_buf();
                let sha = expected_sha.clone();
                async move { verify_download_file(&path, Some(&sha)).await }
            },
        )
        .await
        .unwrap();

        assert_eq!(winner, candidates[1]);
        assert_eq!(range_headers.lock().unwrap().as_slice(), &[None]);
        assert_eq!(std::fs::read(&temp_path).unwrap(), full_payload);
    }

    #[tokio::test]
    async fn slow_only_working_mirror_completes_in_patient_mode_when_primary_is_blocked() {
        let payload = vec![b'm'; 500];
        let expected_sha = sha256_hex(&payload);
        let mirror_hits = Arc::new(AtomicUsize::new(0));

        let blocked_primary = spawn_server(Router::new().route(
            "/file",
            get(|| async {
                tokio::time::sleep(Duration::from_secs(5)).await;
                "unreachable"
            }),
        ))
        .await;

        let m_hits = Arc::clone(&mirror_hits);
        let slow_mirror = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let hits = Arc::clone(&m_hits);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    let stream = futures_util::stream::unfold(0usize, |step| async move {
                        if step >= 10 {
                            return None;
                        }
                        tokio::time::sleep(Duration::from_millis(35)).await;
                        Some((
                            Ok::<_, std::io::Error>(axum::body::Bytes::from(vec![b'm'; 50])),
                            step + 1,
                        ))
                    });
                    (
                        [(axum::http::header::CONTENT_LENGTH, "500")],
                        Body::from_stream(stream),
                    )
                }
            }),
        ))
        .await;

        let mut policy = fast_policy();
        policy.header_timeout_final = Duration::from_millis(220);
        policy.low_speed_min_remaining_secs = 0;

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let client = DownloadClient::try_new().unwrap();
        let health = MirrorHealthCache::new();
        let candidates = vec![
            format!("{blocked_primary}/file"),
            format!("{slow_mirror}/file"),
        ];

        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::HuggingFace,
            &MirrorPreferences::default(),
            &candidates,
            &temp_path,
            Arc::new(Notify::new()),
            policy,
            &health,
            1,
            |_, _| {},
            || {},
            |path| {
                let path = path.to_path_buf();
                let sha = expected_sha.clone();
                async move { verify_download_file(&path, Some(&sha)).await }
            },
        )
        .await
        .unwrap();

        assert_eq!(winner, candidates[1]);
        assert!(
            mirror_hits.load(Ordering::SeqCst) >= 2,
            "expected soft-aborted mirror to be rescued in patient mode"
        );
        assert_eq!(std::fs::read(&temp_path).unwrap(), payload);
    }

    #[tokio::test]
    async fn primary_winning_after_hedge_launch_does_not_demote_speculative_mirror() {
        let payload = b"primary-slightly-past-hedge-delay".to_vec();
        let expected_sha = sha256_hex(&payload);
        let mirror_hits = Arc::new(AtomicUsize::new(0));

        let p_body = payload.clone();
        let primary = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let body = p_body.clone();
                async move {
                    tokio::time::sleep(Duration::from_millis(120)).await;
                    body
                }
            }),
        ))
        .await;

        let m_hits = Arc::clone(&mirror_hits);
        let m_body = payload.clone();
        let mirror = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let hits = Arc::clone(&m_hits);
                let body = m_body.clone();
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    body
                }
            }),
        ))
        .await;

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let client = DownloadClient::try_new().unwrap();
        let health = MirrorHealthCache::new();
        let candidates = vec![format!("{primary}/file"), format!("{mirror}/file")];

        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::HuggingFace,
            &MirrorPreferences::default(),
            &candidates,
            &temp_path,
            Arc::new(Notify::new()),
            fast_policy(),
            &health,
            1,
            |_, _| {},
            || {},
            |path| {
                let path = path.to_path_buf();
                let sha = expected_sha.clone();
                async move { verify_download_file(&path, Some(&sha)).await }
            },
        )
        .await
        .unwrap();

        assert_eq!(winner, candidates[0]);
        assert_eq!(mirror_hits.load(Ordering::SeqCst), 1);

        let untried = "http://127.0.0.1:9/untried".to_string();
        let reordered = health.reorder_candidates(
            DownloadSource::HuggingFace,
            &[
                candidates[0].clone(),
                candidates[1].clone(),
                untried.clone(),
            ],
            Instant::now(),
            1,
            Duration::from_secs(60),
        );
        // Speculative mirror was launched AFTER primary, so it must remain tier-1 (ahead of untried).
        assert_eq!(
            reordered,
            vec![candidates[0].clone(), candidates[1].clone(), untried]
        );
    }

    #[tokio::test]
    async fn final_candidate_hedged_while_primary_hangs_gets_final_header_timeout() {
        let payload = b"high-latency-final-mirror".to_vec();
        let expected_sha = sha256_hex(&payload);

        let primary = spawn_server(Router::new().route(
            "/file",
            get(|| async {
                tokio::time::sleep(Duration::from_secs(5)).await;
                "hung"
            }),
        ))
        .await;

        let m_body = payload.clone();
        let mirror = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let body = m_body.clone();
                async move {
                    // Slower than header_timeout_with_fallback (180ms), faster than header_timeout_final (650ms).
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    body
                }
            }),
        ))
        .await;

        let mut policy = fast_policy();
        policy.hedge_delay = Duration::from_millis(60);
        policy.header_timeout_with_fallback = Duration::from_millis(180);
        policy.header_timeout_final = Duration::from_millis(650);

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let client = DownloadClient::try_new().unwrap();
        let candidates = vec![format!("{primary}/file"), format!("{mirror}/file")];

        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::GitHub,
            &MirrorPreferences::default(),
            &candidates,
            &temp_path,
            Arc::new(Notify::new()),
            policy,
            &MirrorHealthCache::new(),
            1,
            |_, _| {},
            || {},
            |path| {
                let path = path.to_path_buf();
                let sha = expected_sha.clone();
                async move { verify_download_file(&path, Some(&sha)).await }
            },
        )
        .await
        .unwrap();

        assert_eq!(winner, candidates[1]);
        assert_eq!(std::fs::read(&temp_path).unwrap(), payload);
    }

    #[tokio::test]
    async fn final_candidate_retries_transient_header_and_resume_errors() {
        let full_payload = b"0123456789abcdefghij".to_vec();
        let expected_sha = sha256_hex(&full_payload);
        let hits = Arc::new(AtomicUsize::new(0));

        let hits_clone = Arc::clone(&hits);
        let server = spawn_server(Router::new().route(
            "/file",
            get(move |headers: HeaderMap| {
                let hits = Arc::clone(&hits_clone);
                async move {
                    let call = hits.fetch_add(1, Ordering::SeqCst) + 1;
                    match call {
                        1 => StatusCode::SERVICE_UNAVAILABLE.into_response(),
                        2 => {
                            let stream = futures_util::stream::unfold(0u8, |step| async move {
                                if step == 0 {
                                    Some((Ok(axum::body::Bytes::from_static(b"0123456789")), 1))
                                } else if step == 1 {
                                    tokio::time::sleep(Duration::from_millis(20)).await;
                                    Some((
                                        Err(std::io::Error::new(
                                            std::io::ErrorKind::ConnectionReset,
                                            "simulated mid-stream reset",
                                        )),
                                        2,
                                    ))
                                } else {
                                    None
                                }
                            });
                            (
                                StatusCode::OK,
                                [(axum::http::header::CONTENT_LENGTH, "20")],
                                Body::from_stream(stream),
                            )
                                .into_response()
                        }
                        3 => {
                            assert_eq!(
                                headers.get(RANGE).and_then(|v| v.to_str().ok()),
                                Some("bytes=10-")
                            );
                            StatusCode::SERVICE_UNAVAILABLE.into_response()
                        }
                        _ => {
                            assert_eq!(
                                headers.get(RANGE).and_then(|v| v.to_str().ok()),
                                Some("bytes=10-")
                            );
                            (
                                StatusCode::PARTIAL_CONTENT,
                                [(axum::http::header::CONTENT_LENGTH, "10")],
                                axum::body::Bytes::from_static(b"abcdefghij"),
                            )
                                .into_response()
                        }
                    }
                }
            }),
        ))
        .await;

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let client = DownloadClient::try_new().unwrap();
        let candidates = vec![format!("{server}/file")];

        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::GitHub,
            &MirrorPreferences::default(),
            &candidates,
            &temp_path,
            Arc::new(Notify::new()),
            fast_policy(),
            &MirrorHealthCache::new(),
            1,
            |_, _| {},
            || {},
            |path| {
                let path = path.to_path_buf();
                let sha = expected_sha.clone();
                async move { verify_download_file(&path, Some(&sha)).await }
            },
        )
        .await
        .unwrap();

        assert_eq!(winner, candidates[0]);
        assert_eq!(hits.load(Ordering::SeqCst), 4);
        assert_eq!(std::fs::read(&temp_path).unwrap(), full_payload);
    }

    #[tokio::test]
    async fn download_bytes_detects_truncation_and_retries_final_candidate() {
        let full_payload = b"complete-update-pkg!".to_vec();
        let hits = Arc::new(AtomicUsize::new(0));
        let started_calls = Arc::new(AtomicUsize::new(0));

        let hits_clone = Arc::clone(&hits);
        let full_clone = full_payload.clone();
        let server = spawn_server(Router::new().route(
            "/update",
            get(move || {
                let hits = Arc::clone(&hits_clone);
                let body = full_clone.clone();
                async move {
                    let call = hits.fetch_add(1, Ordering::SeqCst) + 1;
                    if call == 1 {
                        // Advertise 20 bytes, flush 8 bytes, then close stream early.
                        let stream = futures_util::stream::unfold(0u8, |step| async move {
                            if step == 0 {
                                Some((
                                    Ok::<_, std::io::Error>(axum::body::Bytes::from_static(
                                        b"truncate",
                                    )),
                                    1,
                                ))
                            } else if step == 1 {
                                tokio::time::sleep(Duration::from_millis(20)).await;
                                None
                            } else {
                                None
                            }
                        });
                        (
                            StatusCode::OK,
                            [(axum::http::header::CONTENT_LENGTH, "20")],
                            Body::from_stream(stream),
                        )
                            .into_response()
                    } else {
                        (
                            StatusCode::OK,
                            [(axum::http::header::CONTENT_LENGTH, "20")],
                            body,
                        )
                            .into_response()
                    }
                }
            }),
        ))
        .await;

        let client = DownloadClient::try_new().unwrap();
        let candidates = vec![format!("{server}/update")];
        let started_cb = Arc::clone(&started_calls);
        let expected_for_verify = full_payload.clone();

        let bytes = download_bytes_from_candidates_with_policy(
            &client,
            DownloadSource::GitHub,
            &MirrorPreferences::default(),
            &candidates,
            1024,
            1024,
            Arc::new(Notify::new()),
            fast_policy(),
            &MirrorHealthCache::new(),
            1,
            move |_| {
                started_cb.fetch_add(1, Ordering::SeqCst);
            },
            |_| {},
            move |buf| {
                if buf == expected_for_verify.as_slice() {
                    Ok(())
                } else {
                    Err(DownloadError::Validation("payload mismatch".to_string()))
                }
            },
        )
        .await
        .unwrap();

        assert_eq!(bytes, full_payload);
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        assert_eq!(started_calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn fetch_parsed_does_not_demote_mirror_when_overall_deadline_expires() {
        let slow_server = spawn_server(Router::new().route(
            "/manifest.json",
            get(|| async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                r#"{"ok":true}"#
            }),
        ))
        .await;

        let client = DownloadClient::try_new().unwrap();
        let health = MirrorHealthCache::new();
        let url = format!("{slow_server}/manifest.json");
        let other = "http://127.0.0.1:9/other.json".to_string();
        let deadline = Instant::now() + Duration::from_millis(70);

        let err = fetch_parsed_from_candidates_with_policy(
            &client,
            DownloadSource::GitHub,
            &MirrorPreferences::default(),
            std::slice::from_ref(&url),
            None,
            Some(deadline),
            fast_policy(),
            &health,
            1,
            |_, body| Ok::<String, DownloadError>(body.to_string()),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, DownloadError::Network(_)));

        let reordered = health.reorder_candidates(
            DownloadSource::GitHub,
            &[url.clone(), other.clone()],
            Instant::now(),
            1,
            Duration::from_secs(60),
        );
        assert_eq!(reordered, vec![url, other]);
    }

    #[test]
    fn stream_monitor_buckets_high_frequency_chunks() {
        let base = Instant::now();
        let window = Duration::from_secs(10);
        let mut monitor = StreamMonitor::new(base);
        for i in 0..5_000_u64 {
            let ts = base + Duration::from_micros(i * 100);
            monitor.record_bytes(ts, 1024, window);
        }
        assert_eq!(monitor.window_bytes, 5_000 * 1024);
        assert!(
            monitor.samples.len() <= 10,
            "expected bucketed samples, got {}",
            monitor.samples.len()
        );
    }

    #[test]
    fn github_api_health_bucket_is_isolated_from_release_downloads() {
        let cache = MirrorHealthCache::new();
        let now = Instant::now();
        let ttl = Duration::from_secs(600);

        let api_candidates = vec![
            "https://api.github.com/repos/AirSodaz/sona/releases?per_page=100".to_string(),
            "https://gh-proxy.org/https://api.github.com/repos/AirSodaz/sona/releases?per_page=100"
                .to_string(),
            "https://ghproxy.net/https://api.github.com/repos/AirSodaz/sona/releases?per_page=100"
                .to_string(),
        ];
        let release_candidates = vec![
            "https://github.com/AirSodaz/sona/releases/download/v1.0.0/app.zip".to_string(),
            "https://gh-proxy.org/https://github.com/AirSodaz/sona/releases/download/v1.0.0/app.zip"
                .to_string(),
            "https://ghproxy.net/https://github.com/AirSodaz/sona/releases/download/v1.0.0/app.zip"
                .to_string(),
        ];

        // A proxy rejecting api.github.com must not demote it for github.com release downloads.
        cache.record_failure(DownloadSource::GitHub, &api_candidates[1], now, 1, ttl);

        let reordered_release = cache.reorder_candidates(
            DownloadSource::GitHub,
            &release_candidates,
            now + Duration::from_secs(1),
            1,
            ttl,
        );
        assert_eq!(reordered_release, release_candidates);

        let reordered_api = cache.reorder_candidates(
            DownloadSource::GitHub,
            &api_candidates,
            now + Duration::from_secs(1),
            1,
            ttl,
        );
        assert_eq!(
            reordered_api,
            vec![
                api_candidates[0].clone(),
                api_candidates[2].clone(),
                api_candidates[1].clone(),
            ]
        );
    }

    #[tokio::test]
    async fn hedged_transient_503_mirror_is_retried_ahead_of_hung_primary() {
        let payload = b"mirror-recovered-after-503".to_vec();
        let expected_sha = sha256_hex(&payload);
        let primary_hits = Arc::new(AtomicUsize::new(0));
        let mirror_hits = Arc::new(AtomicUsize::new(0));

        let p_hits = Arc::clone(&primary_hits);
        let hung_primary = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let hits = Arc::clone(&p_hits);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    "hung"
                }
            }),
        ))
        .await;

        let m_hits = Arc::clone(&mirror_hits);
        let m_body = payload.clone();
        let transient_mirror = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let hits = Arc::clone(&m_hits);
                let body = m_body.clone();
                async move {
                    let call = hits.fetch_add(1, Ordering::SeqCst) + 1;
                    if call == 1 {
                        StatusCode::SERVICE_UNAVAILABLE.into_response()
                    } else {
                        (StatusCode::OK, body).into_response()
                    }
                }
            }),
        ))
        .await;

        let mut policy = fast_policy();
        policy.hedge_delay = Duration::from_millis(60);
        policy.header_timeout_with_fallback = Duration::from_millis(220);
        policy.header_timeout_final = Duration::from_millis(600);

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let client = DownloadClient::try_new().unwrap();
        let health = MirrorHealthCache::new();
        let candidates = vec![
            format!("{hung_primary}/file"),
            format!("{transient_mirror}/file"),
        ];

        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::GitHub,
            &MirrorPreferences::default(),
            &candidates,
            &temp_path,
            Arc::new(Notify::new()),
            policy,
            &health,
            1,
            |_, _| {},
            || {},
            |path| {
                let path = path.to_path_buf();
                let sha = expected_sha.clone();
                async move { verify_download_file(&path, Some(&sha)).await }
            },
        )
        .await
        .unwrap();

        assert_eq!(winner, candidates[1]);
        assert_eq!(primary_hits.load(Ordering::SeqCst), 1);
        assert_eq!(mirror_hits.load(Ordering::SeqCst), 2);
        assert_eq!(std::fs::read(&temp_path).unwrap(), payload);
    }

    #[tokio::test]
    async fn download_bytes_preserves_flaky_mirror_for_patient_fallback() {
        let full_payload = b"recovered-desktop-update!".to_vec();
        let flaky_hits = Arc::new(AtomicUsize::new(0));

        let blocked_primary = spawn_server(Router::new().route(
            "/update",
            get(|| async {
                tokio::time::sleep(Duration::from_secs(5)).await;
                "hung"
            }),
        ))
        .await;

        let f_hits = Arc::clone(&flaky_hits);
        let full_clone = full_payload.clone();
        let flaky_mirror = spawn_server(Router::new().route(
            "/update",
            get(move || {
                let hits = Arc::clone(&f_hits);
                let body = full_clone.clone();
                async move {
                    let call = hits.fetch_add(1, Ordering::SeqCst) + 1;
                    if call <= 2 {
                        // First hit + 1 non-final recovery attempt both flush headers then truncate early.
                        let stream = futures_util::stream::unfold(0u8, |step| async move {
                            if step == 0 {
                                Some((
                                    Ok::<_, std::io::Error>(axum::body::Bytes::from_static(
                                        b"part",
                                    )),
                                    1,
                                ))
                            } else if step == 1 {
                                tokio::time::sleep(Duration::from_millis(20)).await;
                                None
                            } else {
                                None
                            }
                        });
                        (
                            StatusCode::OK,
                            [(axum::http::header::CONTENT_LENGTH, "25")],
                            Body::from_stream(stream),
                        )
                            .into_response()
                    } else {
                        (
                            StatusCode::OK,
                            [(axum::http::header::CONTENT_LENGTH, "25")],
                            body,
                        )
                            .into_response()
                    }
                }
            }),
        ))
        .await;

        let dead_mirror = spawn_server(
            Router::new().route("/update", get(|| async { StatusCode::SERVICE_UNAVAILABLE })),
        )
        .await;

        let mut policy = fast_policy();
        policy.hedge_delay = Duration::from_millis(60);
        policy.header_timeout_with_fallback = Duration::from_millis(200);
        policy.header_timeout_final = Duration::from_millis(300);

        let client = DownloadClient::try_new().unwrap();
        let candidates = vec![
            format!("{blocked_primary}/update"),
            format!("{flaky_mirror}/update"),
            format!("{dead_mirror}/update"),
        ];
        let expected_for_verify = full_payload.clone();

        let bytes = download_bytes_from_candidates_with_policy(
            &client,
            DownloadSource::GitHub,
            &MirrorPreferences::default(),
            &candidates,
            1024,
            1024,
            Arc::new(Notify::new()),
            policy,
            &MirrorHealthCache::new(),
            1,
            |_| {},
            |_| {},
            move |buf| {
                if buf == expected_for_verify.as_slice() {
                    Ok(())
                } else {
                    Err(DownloadError::Validation("payload mismatch".to_string()))
                }
            },
        )
        .await
        .unwrap();

        assert_eq!(bytes, full_payload);
        assert_eq!(flaky_hits.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn stalled_final_untried_candidate_fails_over_to_soft_fallback() {
        let payload = vec![b's'; 500];
        let expected_sha = sha256_hex(&payload);
        let slow_hits = Arc::new(AtomicUsize::new(0));

        let s_hits = Arc::clone(&slow_hits);
        let slow_mirror = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let hits = Arc::clone(&s_hits);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    let stream = futures_util::stream::unfold(0usize, |step| async move {
                        if step >= 10 {
                            return None;
                        }
                        tokio::time::sleep(Duration::from_millis(35)).await;
                        Some((
                            Ok::<_, std::io::Error>(axum::body::Bytes::from(vec![b's'; 50])),
                            step + 1,
                        ))
                    });
                    (
                        [(axum::http::header::CONTENT_LENGTH, "500")],
                        Body::from_stream(stream),
                    )
                }
            }),
        ))
        .await;

        let stalled_last = spawn_server(Router::new().route(
            "/file",
            get(|| async {
                let stream = async_stream_stall();
                (
                    [(axum::http::header::CONTENT_LENGTH, "100000")],
                    Body::from_stream(stream),
                )
            }),
        ))
        .await;

        let mut policy = fast_policy();
        policy.low_speed_min_remaining_secs = 0;

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let client = DownloadClient::try_new().unwrap();
        let candidates = vec![
            format!("{slow_mirror}/file"),
            format!("{stalled_last}/file"),
        ];

        let started = Instant::now();
        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::HuggingFace,
            &MirrorPreferences::default(),
            &candidates,
            &temp_path,
            Arc::new(Notify::new()),
            policy,
            &MirrorHealthCache::new(),
            1,
            |_, _| {},
            || {},
            |path| {
                let path = path.to_path_buf();
                let sha = expected_sha.clone();
                async move { verify_download_file(&path, Some(&sha)).await }
            },
        )
        .await
        .unwrap();

        assert_eq!(winner, candidates[0]);
        assert!(
            slow_hits.load(Ordering::SeqCst) >= 2,
            "expected slow mirror to complete in patient mode after stalled candidate aborted"
        );
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "stalled last untried candidate should fail over quickly, took {:?}",
            started.elapsed()
        );
        assert_eq!(std::fs::read(&temp_path).unwrap(), payload);
    }

    #[tokio::test]
    async fn enforces_max_bytes_on_content_length_and_streaming_body() {
        let oversized_header = spawn_server(Router::new().route(
            "/file",
            get(|| async {
                (
                    [(axum::http::header::CONTENT_LENGTH, "1024")],
                    Body::from(vec![b'a'; 1024]),
                )
            }),
        ))
        .await;

        let oversized_chunked = spawn_server(Router::new().route(
            "/file",
            get(|| async {
                let stream = futures_util::stream::iter(vec![
                    Ok::<_, std::io::Error>(axum::body::Bytes::from(vec![b'b'; 300])),
                    Ok::<_, std::io::Error>(axum::body::Bytes::from(vec![b'b'; 300])),
                ]);
                Body::from_stream(stream)
            }),
        ))
        .await;

        let temp = tempfile::tempdir().unwrap();
        let client = DownloadClient::try_new().unwrap();
        let mut policy = fast_policy();
        policy.max_bytes = Some(512);

        let header_path = temp.path().join("header.download");
        let err = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::GitHub,
            &MirrorPreferences::default(),
            &[format!("{oversized_header}/file")],
            &header_path,
            Arc::new(Notify::new()),
            policy,
            &MirrorHealthCache::new(),
            1,
            |_, _| {},
            || {},
            |_| async { Ok(()) },
        )
        .await
        .unwrap_err();
        assert!(matches!(err, DownloadError::Validation(_)), "got {err:?}");
        assert!(err.to_string().contains("512"));

        let chunked_path = temp.path().join("chunked.download");
        let err = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::GitHub,
            &MirrorPreferences::default(),
            &[format!("{oversized_chunked}/file")],
            &chunked_path,
            Arc::new(Notify::new()),
            policy,
            &MirrorHealthCache::new(),
            1,
            |_, _| {},
            || {},
            |_| async { Ok(()) },
        )
        .await
        .unwrap_err();
        assert!(matches!(err, DownloadError::Validation(_)), "got {err:?}");
        assert!(err.to_string().contains("512"));
        assert!(!chunked_path.exists());

        // An oversized mirror must fail over to a healthy backup candidate instead of aborting.
        let good_payload = vec![b'g'; 256];
        let good_clone = good_payload.clone();
        let good_server = spawn_server(Router::new().route(
            "/file",
            get(move || {
                let payload = good_clone.clone();
                async move { Body::from(payload) }
            }),
        ))
        .await;

        let failover_header_path = temp.path().join("failover_header.download");
        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::GitHub,
            &MirrorPreferences::default(),
            &[
                format!("{oversized_header}/file"),
                format!("{good_server}/file"),
            ],
            &failover_header_path,
            Arc::new(Notify::new()),
            policy,
            &MirrorHealthCache::new(),
            1,
            |_, _| {},
            || {},
            |_| async { Ok(()) },
        )
        .await
        .expect("should fail over past oversized header mirror");
        assert_eq!(winner, format!("{good_server}/file"));
        assert_eq!(std::fs::read(&failover_header_path).unwrap(), good_payload);

        let failover_chunked_path = temp.path().join("failover_chunked.download");
        let winner = download_file_from_candidates_with_policy(
            &client,
            DownloadSource::GitHub,
            &MirrorPreferences::default(),
            &[
                format!("{oversized_chunked}/file"),
                format!("{good_server}/file"),
            ],
            &failover_chunked_path,
            Arc::new(Notify::new()),
            policy,
            &MirrorHealthCache::new(),
            1,
            |_, _| {},
            || {},
            |_| async { Ok(()) },
        )
        .await
        .expect("should fail over past oversized streaming mirror");
        assert_eq!(winner, format!("{good_server}/file"));
        assert_eq!(std::fs::read(&failover_chunked_path).unwrap(), good_payload);
    }
}
