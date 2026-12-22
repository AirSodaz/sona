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
    network_proxy_generation, sanitize_proxy_error_text,
};
use sona_core::runtime::logging::{redacted_endpoint, sanitize_log_text};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio::sync::Notify;

use crate::downloads::{
    DownloadClient, DownloadError, open_and_lock_download_file, remove_download_file,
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
    pub health_ttl: Duration,
    pub monitor_tick: Duration,
    pub stream_recovery_backoff_with_fallback: Duration,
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
            health_ttl: Duration::from_secs(10 * 60),
            monitor_tick: Duration::from_secs(1),
            stream_recovery_backoff_with_fallback: Duration::from_millis(500),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct HealthBucketKey {
    source: DownloadSource,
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
            let bucket = HealthBucketKey { source };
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
        let key = (HealthBucketKey { source }, candidate_origin_key(failed_url));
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
        let winner_host = candidate_origin_key(winner_url);
        for loser in slower_losers {
            let loser_host = candidate_origin_key(loser);
            if loser_host == winner_host {
                continue;
            }
            let key = (HealthBucketKey { source }, loser_host);
            let entry = guard.hosts.entry(key).or_insert(HostHealthEntry {
                last_success: None,
                demoted_until: None,
            });
            entry.last_success = None;
            entry.demoted_until = Some(now + ttl);
        }
        let key = (HealthBucketKey { source }, winner_host);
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

/// Records an external candidate success/failure into the process-wide health cache.
pub fn record_candidate_outcome(
    source: DownloadSource,
    prefs: &MirrorPreferences,
    winner_url: Option<&str>,
    failed_or_slower_urls: &[String],
) {
    if !should_apply_health_memory(source, prefs) {
        return;
    }
    let now = Instant::now();
    let proxy_gen = network_proxy_generation();
    let ttl = FailoverPolicy::default().health_ttl;
    if let Some(winner) = winner_url {
        global_mirror_health().record_success(
            source,
            winner,
            failed_or_slower_urls,
            now,
            proxy_gen,
            ttl,
        );
    } else {
        for failed in failed_or_slower_urls {
            global_mirror_health().record_failure(source, failed, now, proxy_gen, ttl);
        }
    }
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
            self.samples.push_back((now, bytes));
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
    ) -> Option<StreamAbortReason> {
        if now.saturating_duration_since(self.last_byte_at) >= policy.stall_timeout_with_fallback {
            return Some(StreamAbortReason::Stalled);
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

struct HeaderWinner {
    url: String,
    response: reqwest::Response,
    hedged_losers: Vec<String>,
    failed_before_win: Vec<String>,
}

enum HeaderAttemptOutcome {
    Ready {
        url: String,
        response: reqwest::Response,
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
                    && use_range.is_some_and(|s| s > 0)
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
                };
            }
            Ok(Err(err)) => {
                return HeaderAttemptOutcome::Failed {
                    url,
                    error: DownloadError::from_reqwest_with_proxy(err, client.proxy_config()),
                };
            }
            Err(_) => {
                return HeaderAttemptOutcome::Failed {
                    url,
                    error: sanitize_network_error(
                        &client,
                        &format!(
                            "Timed out waiting for response headers after {}s",
                            header_timeout.as_secs()
                        ),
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
/// mid-stream or fails integrity verification.
#[allow(clippy::too_many_arguments)]
async fn acquire_next_response(
    client: &DownloadClient,
    remaining: &mut VecDeque<String>,
    resume_source: Option<&str>,
    existing_size: u64,
    allow_hedging: bool,
    policy: &FailoverPolicy,
    cancel: &Notify,
    accept_header: Option<&str>,
    overall_deadline: Option<Instant>,
) -> Result<HeaderWinner, (DownloadError, Vec<String>)> {
    let mut in_flight: FuturesUnordered<
        Pin<Box<dyn Future<Output = HeaderAttemptOutcome> + Send>>,
    > = FuturesUnordered::new();
    let mut in_flight_urls: Vec<String> = Vec::new();
    let mut failed_urls: Vec<String> = Vec::new();
    let mut last_error: Option<DownloadError> = None;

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
                      in_flight_urls: &mut Vec<String>| {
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
        in_flight_urls.push(url.clone());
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
        let has_more = !remaining.is_empty();
        launch_one(first_url, has_more, &mut in_flight, &mut in_flight_urls);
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
                _ = cancel.notified() => {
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
                        let has_more = !remaining.is_empty() || !in_flight.is_empty();
                        launch_one(next_url, has_more, &mut in_flight, &mut in_flight_urls);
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
                _ = cancel.notified() => {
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
            HeaderAttemptOutcome::Ready { url, response } => {
                let hedged_losers: Vec<String> = in_flight_urls
                    .into_iter()
                    .filter(|candidate| candidate != &url)
                    .collect();
                // Dropping `in_flight` cancels all losing requests immediately.
                drop(in_flight);
                return Ok(HeaderWinner {
                    url,
                    response,
                    hedged_losers,
                    failed_before_win: failed_urls,
                });
            }
            HeaderAttemptOutcome::Failed { url, error } => {
                log::warn!(
                    "[ModelDownload] Candidate {} header failed: {}",
                    redacted_endpoint(&url),
                    sanitize_log_text(&error.to_string())
                );
                in_flight_urls.retain(|candidate| candidate != &url);
                failed_urls.push(url);
                last_error = Some(error);

                // Immediately fill slot with the next untried candidate without waiting for hedge timer.
                if in_flight.len() < max_concurrent
                    && let Some(next_url) = remaining.pop_front()
                {
                    let has_more = !remaining.is_empty() || !in_flight.is_empty();
                    launch_one(next_url, has_more, &mut in_flight, &mut in_flight_urls);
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
    file: &mut tokio::fs::File,
    existing_size: u64,
    has_fallback: bool,
    policy: &FailoverPolicy,
    cancel: &Notify,
    progress_cb: &ProgressCallback,
) -> StreamOutcome {
    let is_partial = response.status() == reqwest::StatusCode::PARTIAL_CONTENT;
    let content_length = response.content_length().unwrap_or(0);
    let total_size = if is_partial {
        existing_size.saturating_add(content_length)
    } else {
        content_length
    };

    if is_partial {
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
    let mut writer = tokio::io::BufWriter::new(&mut *file);
    let mut stream = response.bytes_stream();
    let mut monitor = StreamMonitor::new(Instant::now());

    let mut tick_interval = tokio::time::interval(policy.monitor_tick);
    tick_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // Consume the immediate first tick.
    tick_interval.tick().await;

    let mut outcome = StreamOutcome::Completed;
    loop {
        if has_fallback {
            tokio::select! {
                biased;
                _ = cancel.notified() => {
                    outcome = StreamOutcome::Cancelled;
                    break;
                }
                _ = tick_interval.tick() => {
                    if let Some(reason) = monitor.check(Instant::now(), downloaded, total_size, policy) {
                        let msg = match reason {
                            StreamAbortReason::Stalled => format!(
                                "Stream stalled (no data for {}s)",
                                policy.stall_timeout_with_fallback.as_secs()
                            ),
                            StreamAbortReason::LowSpeed { bytes_per_sec } => format!(
                                "Stream too slow ({} KB/s < {} KB/s)",
                                bytes_per_sec / 1024,
                                policy.low_speed_min_bytes_per_sec / 1024
                            ),
                        };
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
                            if let Err(err) = writer.write_all(&chunk).await {
                                outcome = StreamOutcome::Fatal(DownloadError::Io(err));
                                break;
                            }
                            let len = chunk.len() as u64;
                            downloaded = downloaded.saturating_add(len);
                            let now = Instant::now();
                            monitor.record_bytes(now, len, policy.low_speed_window);
                            if let Ok(mut cb) = progress_cb.lock() {
                                cb(downloaded, total_size);
                            }
                            if let Some(reason) = monitor.check(now, downloaded, total_size, policy) {
                                let msg = match reason {
                                    StreamAbortReason::Stalled => format!(
                                        "Stream stalled (no data for {}s)",
                                        policy.stall_timeout_with_fallback.as_secs()
                                    ),
                                    StreamAbortReason::LowSpeed { bytes_per_sec } => format!(
                                        "Stream too slow ({} KB/s < {} KB/s)",
                                        bytes_per_sec / 1024,
                                        policy.low_speed_min_bytes_per_sec / 1024
                                    ),
                                };
                                log::warn!(
                                    "[ModelDownload] Aborting {} to fail over: {}",
                                    redacted_endpoint(url),
                                    msg
                                );
                                outcome = StreamOutcome::SwitchCandidate(sanitize_network_error(client, &msg));
                                break;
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
                _ = cancel.notified() => {
                    outcome = StreamOutcome::Cancelled;
                    break;
                }
                maybe_item = stream.next() => {
                    match maybe_item {
                        Some(Ok(chunk)) => {
                            if let Err(err) = writer.write_all(&chunk).await {
                                outcome = StreamOutcome::Fatal(DownloadError::Io(err));
                                break;
                            }
                            downloaded = downloaded.saturating_add(chunk.len() as u64);
                            if let Ok(mut cb) = progress_cb.lock() {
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

    if let Err(err) = writer.flush().await {
        return StreamOutcome::Fatal(DownloadError::Io(err));
    }
    drop(writer);
    if let Err(err) = file.sync_all().await {
        return StreamOutcome::Fatal(DownloadError::Io(err));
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
    download_file_from_candidates_with_policy(
        client,
        source,
        prefs,
        candidates,
        temp_path,
        cancel,
        FailoverPolicy::default(),
        global_mirror_health(),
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
        _ = cancel.notified() => return Err(DownloadError::Cancelled),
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
    let mut exhausted: HashSet<String> = HashSet::new();
    let progress_cb: ProgressCallback = Arc::new(Mutex::new(Box::new(on_bytes)));
    let mut last_error: Option<DownloadError> = None;

    while !remaining.is_empty() {
        let existing_size = match locked_file.as_ref() {
            Some(file) => file.metadata().await.map(|m| m.len()).unwrap_or(0),
            None => {
                let file = tokio::select! {
                    biased;
                    _ = cancel.notified() => return Err(DownloadError::Cancelled),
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
            allow_hedging,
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
                if apply_health {
                    let now = Instant::now();
                    for url in &failed {
                        health.record_failure(source, url, now, proxy_gen, policy.health_ttl);
                    }
                }
                last_error = Some(err);
                break;
            }
        };

        if apply_health {
            let now = Instant::now();
            for url in &winner.failed_before_win {
                health.record_failure(source, url, now, proxy_gen, policy.health_ttl);
            }
        }

        let winner_url = winner.url.clone();
        exhausted.insert(winner_url.clone());

        // Re-queue any hedged candidates that were cancelled in-flight so they remain
        // available as fallbacks if `winner_url` fails mid-stream or fails verification.
        let mut fallback_candidates_after_winner = Vec::new();
        for loser in &winner.hedged_losers {
            if !exhausted.contains(loser) && !remaining.iter().any(|u| u == loser) {
                fallback_candidates_after_winner.push(loser.clone());
            }
        }
        let has_fallback = !remaining.is_empty() || !fallback_candidates_after_winner.is_empty();

        if let Some(parent) = sidecar_path.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
        let _ = tokio::fs::write(&sidecar_path, &winner_url).await;
        resume_source = Some(winner_url.clone());

        log::info!(
            "[ModelDownload] Streaming from {} (has_fallback={})",
            redacted_endpoint(&winner_url),
            has_fallback
        );

        let mut current_response = Some(winner.response);
        let mut zero_progress_retries = 0usize;
        let mut total_resumes = 0usize;
        let mut candidate_succeeded = false;

        loop {
            let file = locked_file.as_mut().expect("locked file present");
            let current_size = file.metadata().await.map(|m| m.len()).unwrap_or(0);
            let response = match current_response.take() {
                Some(resp) => resp,
                None => {
                    let timeout = if has_fallback {
                        policy.header_timeout_with_fallback
                    } else {
                        policy.header_timeout_final
                    };
                    let outcome = tokio::select! {
                        biased;
                        _ = cancel.notified() => return Err(DownloadError::Cancelled),
                        res = send_header_request(
                            client.clone(),
                            winner_url.clone(),
                            Some(current_size),
                            timeout,
                            None,
                        ) => res,
                    };
                    match outcome {
                        HeaderAttemptOutcome::Ready { response, .. } => response,
                        HeaderAttemptOutcome::Failed { error, .. } => {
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
                file,
                current_size,
                has_fallback,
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
                StreamOutcome::SwitchCandidate(err) => {
                    last_error = Some(err);
                    break;
                }
                StreamOutcome::RetrySameCandidate {
                    error,
                    made_progress,
                } => {
                    let can_retry = if has_fallback {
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
                        last_error = Some(error);
                        break;
                    }

                    zero_progress_retries += 1;
                    total_resumes += 1;
                    let backoff = if has_fallback {
                        policy.stream_recovery_backoff_with_fallback
                    } else {
                        Duration::from_secs(1 << (zero_progress_retries.saturating_sub(1).min(2)))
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
                        _ = cancel.notified() => return Err(DownloadError::Cancelled),
                        _ = tokio::time::sleep(backoff) => {}
                    }
                }
            }
        }

        if candidate_succeeded {
            // Release file handle before verification/publishing on Windows.
            drop(locked_file.take());
            on_verifying();
            match verify(temp_path).await {
                Ok(()) => {
                    let _ = tokio::fs::remove_file(&sidecar_path).await;
                    if apply_health {
                        let mut losers = winner.failed_before_win;
                        losers.extend(winner.hedged_losers);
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

        // Candidate failed or mismatched integrity; demote it and continue with fallbacks.
        if apply_health {
            health.record_failure(
                source,
                &winner_url,
                Instant::now(),
                proxy_gen,
                policy.health_ttl,
            );
        }
        for loser in fallback_candidates_after_winner {
            if !exhausted.contains(&loser) && !remaining.iter().any(|u| u == &loser) {
                remaining.push_back(loser);
            }
        }
        if !remaining.is_empty() {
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
    download_bytes_from_candidates_with_policy(
        client,
        source,
        prefs,
        candidates,
        max_bytes,
        prealloc_cap,
        cancel,
        FailoverPolicy::default(),
        global_mirror_health(),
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
    let mut last_error: Option<DownloadError> = None;

    while !remaining.is_empty() {
        let winner = match acquire_next_response(
            client,
            &mut remaining,
            None,
            0,
            allow_hedging,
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
                if apply_health {
                    let now = Instant::now();
                    for url in &failed {
                        health.record_failure(source, url, now, proxy_gen, policy.health_ttl);
                    }
                }
                last_error = Some(err);
                break;
            }
        };

        if apply_health {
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
        let has_fallback = !remaining.is_empty() || !fallback_candidates_after_winner.is_empty();

        let response = winner.response;
        let content_length = response.content_length();
        if let Some(len) = content_length
            && len > max_bytes as u64
        {
            last_error = Some(DownloadError::Validation(format!(
                "Package from {} exceeds maximum size ({len} bytes)",
                redacted_endpoint(&winner_url)
            )));
            if apply_health {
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
            continue;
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
            if has_fallback {
                tokio::select! {
                    biased;
                    _ = cancel.notified() => return Err(DownloadError::Cancelled),
                    _ = tick_interval.tick() => {
                        if let Some(reason) = monitor.check(Instant::now(), buffer.len() as u64, total_size, &policy) {
                            let msg = match reason {
                                StreamAbortReason::Stalled => format!(
                                    "Stream stalled (no data for {}s)",
                                    policy.stall_timeout_with_fallback.as_secs()
                                ),
                                StreamAbortReason::LowSpeed { bytes_per_sec } => format!(
                                    "Stream too slow ({} KB/s < {} KB/s)",
                                    bytes_per_sec / 1024,
                                    policy.low_speed_min_bytes_per_sec / 1024
                                ),
                            };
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
                                let now = Instant::now();
                                monitor.record_bytes(now, len as u64, policy.low_speed_window);
                                if let Some(reason) = monitor.check(now, buffer.len() as u64, total_size, &policy) {
                                    let msg = match reason {
                                        StreamAbortReason::Stalled => format!(
                                            "Stream stalled (no data for {}s)",
                                            policy.stall_timeout_with_fallback.as_secs()
                                        ),
                                        StreamAbortReason::LowSpeed { bytes_per_sec } => format!(
                                            "Stream too slow ({} KB/s < {} KB/s)",
                                            bytes_per_sec / 1024,
                                            policy.low_speed_min_bytes_per_sec / 1024
                                        ),
                                    };
                                    stream_err = Some(sanitize_network_error(client, &msg));
                                    break;
                                }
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
                    _ = cancel.notified() => return Err(DownloadError::Cancelled),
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

        if let Some(err) = stream_err {
            log::warn!(
                "[ModelDownload] Byte download failed from {}: {}",
                redacted_endpoint(&winner_url),
                sanitize_log_text(&err.to_string())
            );
            last_error = Some(err);
            if apply_health {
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
            continue;
        }

        match verify(&buffer) {
            Ok(()) => {
                if apply_health {
                    let mut losers = winner.failed_before_win;
                    losers.extend(winner.hedged_losers);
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
                if apply_health {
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
    fetch_parsed_from_candidates_with_policy(
        client,
        source,
        prefs,
        candidates,
        accept_header,
        overall_deadline,
        FailoverPolicy::default(),
        global_mirror_health(),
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
    let cancel = Notify::new();
    let mut last_error: Option<DownloadError> = None;

    while !remaining.is_empty() {
        let winner = match acquire_next_response(
            client,
            &mut remaining,
            None,
            0,
            allow_hedging,
            &policy,
            &cancel,
            accept_header,
            overall_deadline,
        )
        .await
        {
            Ok(winner) => winner,
            Err((err, failed)) => {
                if apply_health {
                    let now = Instant::now();
                    for url in &failed {
                        health.record_failure(source, url, now, proxy_gen, policy.health_ttl);
                    }
                }
                last_error = Some(err);
                break;
            }
        };

        if apply_health {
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
        let body_timeout = overall_deadline.map_or(policy.header_timeout_with_fallback, |d| {
            d.saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1))
        });

        match tokio::time::timeout(body_timeout, winner.response.text()).await {
            Ok(Ok(body)) => match parse(&winner_url, &body) {
                Ok(parsed) => {
                    if apply_health {
                        let mut losers = winner.failed_before_win;
                        losers.extend(winner.hedged_losers);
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
                last_error = Some(DownloadError::from_reqwest_with_proxy(
                    err,
                    client.proxy_config(),
                ));
            }
            Err(_) => {
                last_error = Some(sanitize_network_error(
                    client,
                    "Timed out reading response body",
                ));
            }
        }

        if apply_health {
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
            health_ttl: Duration::from_secs(60),
            monitor_tick: Duration::from_millis(30),
            stream_recovery_backoff_with_fallback: Duration::from_millis(20),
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
}
