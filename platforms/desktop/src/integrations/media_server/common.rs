use futures_util::StreamExt;
use serde_json::Value;
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

use super::types::{
    MediaServerError, MediaServerItemListResult, MediaServerLibrary, MediaServerLoginResult,
    MediaServerMediaItem, MediaServerStreamInfo, MediaSortOrder,
};

pub const MEDIA_SERVER_USER_AGENT: &str = "Sona-Desktop/1.0";
pub const MEDIA_ITEM_LIST_FIELDS: &str = "MediaStreams,RunTimeTicks,DateCreated,SeriesName,SeasonName,IndexNumber,ParentIndexNumber,MediaSources,Container,PartCount";
pub const ADDITIONAL_PART_FIELDS: &str =
    "MediaStreams,RunTimeTicks,DateCreated,MediaSources,Container,PartCount";
const MAX_SAME_ORIGIN_REDIRECTS: usize = 5;

/// Computes the 0-based ordinal index among embedded (non-external) audio streams
/// for FFmpeg `-map 0:a:<ordinal>`.
pub fn resolve_audio_stream_ordinal(
    streams: &[MediaServerStreamInfo],
    target_stream_index: Option<i32>,
) -> Option<u32> {
    let target = target_stream_index?;
    let mut embedded_audio: Vec<&MediaServerStreamInfo> = streams
        .iter()
        .filter(|stream| stream.stream_type.eq_ignore_ascii_case("Audio") && !stream.is_external)
        .collect();
    embedded_audio.sort_by_key(|stream| stream.index);
    embedded_audio
        .iter()
        .position(|stream| stream.index == target)
        .and_then(|pos| u32::try_from(pos).ok())
}

/// Builds the static video direct-stream URL matching Emby/Jellyfin conventions
/// and frontend `buildEmbyStreamUrl`.
pub fn build_video_stream_url(
    base_url: &str,
    api_key: &str,
    item_id: &str,
    media_source_id: Option<&str>,
    container: Option<&str>,
    audio_stream_index: Option<i32>,
) -> Result<String, MediaServerError> {
    let clean_id = validate_item_id(item_id)?;
    let clean_base = normalize_server_url(base_url);
    if clean_base.is_empty() {
        return Err(MediaServerError::InvalidConfig(
            "Server URL cannot be empty".to_string(),
        ));
    }
    let clean_container = match container
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .and_then(|c| c.split(',').next())
        .map(str::trim)
        .map(|c| c.trim_start_matches('.'))
        .filter(|c| !c.is_empty())
    {
        Some(raw) => {
            if !raw
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
            {
                return Err(MediaServerError::InvalidConfig(format!(
                    "Invalid stream container: {raw}"
                )));
            }
            raw
        }
        None => "mkv",
    };
    let source_id = media_source_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("mediasource_{clean_id}"));

    let mut url = reqwest::Url::parse(&format!(
        "{clean_base}/Videos/{clean_id}/stream.{clean_container}"
    ))
    .map_err(|e| MediaServerError::InvalidConfig(format!("Invalid stream URL: {e}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(MediaServerError::InvalidConfig(format!(
            "Unsupported stream URL scheme: {}",
            url.scheme()
        )));
    }

    {
        let mut pairs = url.query_pairs_mut();
        if !api_key.trim().is_empty() {
            pairs.append_pair("api_key", api_key.trim());
        }
        pairs.append_pair("Static", "true");
        pairs.append_pair("MediaSourceId", &source_id);
        if let Some(idx) = audio_stream_index {
            pairs.append_pair("AudioStreamIndex", &idx.to_string());
        }
    }

    Ok(url.to_string())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectStreamProbeResult {
    Redirected {
        final_url: String,
        user_agent: String,
    },
    DirectSameOrigin {
        final_url: String,
    },
    /// Transient transport/network/5xx failure after retries — Auto mode should NOT blindly
    /// fall back to downloading the full media file.
    TransientFailure {
        reason: String,
    },
    /// Probe was cancelled before completing.
    Cancelled,
    /// A missing video endpoint can still have a working transcoded audio endpoint.
    NotFound,
    /// Hard policy/security rejection (HTTPS downgrade, unsafe redirect scheme) or permanent
    /// auth failure — DirectStream mode must NOT bypass this by handing the original
    /// direct URL to FFmpeg.
    Rejected {
        reason: String,
    },
    Unavailable {
        reason: String,
    },
}

fn is_same_host_https_downgrade(origin: &reqwest::Url, candidate: &reqwest::Url) -> bool {
    let same_host = origin
        .host_str()
        .zip(candidate.host_str())
        .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
    same_host
        && origin.scheme().eq_ignore_ascii_case("https")
        && candidate.scheme().eq_ignore_ascii_case("http")
}

fn is_redirect_status(status: reqwest::StatusCode) -> bool {
    matches!(
        status,
        reqwest::StatusCode::MOVED_PERMANENTLY
            | reqwest::StatusCode::FOUND
            | reqwest::StatusCode::SEE_OTHER
            | reqwest::StatusCode::TEMPORARY_REDIRECT
            | reqwest::StatusCode::PERMANENT_REDIRECT
    )
}

fn is_same_origin_or_https_upgrade(origin: &reqwest::Url, candidate: &reqwest::Url) -> bool {
    let same_host = origin
        .host_str()
        .zip(candidate.host_str())
        .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
    if !same_host {
        return false;
    }
    if origin.scheme().eq_ignore_ascii_case(candidate.scheme()) {
        return origin.port_or_known_default() == candidate.port_or_known_default();
    }
    origin.scheme().eq_ignore_ascii_case("http")
        && candidate.scheme().eq_ignore_ascii_case("https")
        && origin.port().is_none()
        && candidate.port().is_none()
}

fn build_no_redirect_probe_client(
    allow_invalid_certs: bool,
) -> Result<reqwest::Client, MediaServerError> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    static PROBE_CLIENTS: OnceLock<Mutex<HashMap<(bool, u64), reqwest::Client>>> = OnceLock::new();
    let cache = PROBE_CLIENTS.get_or_init(|| Mutex::new(HashMap::new()));
    let generation = sona_core::network::network_proxy_generation();
    let key = (allow_invalid_certs, generation);

    if let Ok(guard) = cache.lock()
        && let Some(client) = guard.get(&key)
    {
        return Ok(client.clone());
    }

    let builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .user_agent(MEDIA_SERVER_USER_AGENT)
        .danger_accept_invalid_certs(allow_invalid_certs);
    let proxy_cfg = sona_core::network::global_network_proxy_config();
    let builder =
        sona_core::apply_network_proxy_to_reqwest_builder!(builder, &proxy_cfg).map_err(|err| {
            MediaServerError::Network(sona_core::network::sanitize_proxy_error_text(
                &err, &proxy_cfg,
            ))
        })?;
    let client = builder.build().map_err(|err| {
        MediaServerError::Network(sona_core::network::sanitize_proxy_error_text(
            &err.to_string(),
            &proxy_cfg,
        ))
    })?;

    if sona_core::network::network_proxy_generation() == generation
        && let Ok(mut guard) = cache.lock()
    {
        guard.retain(|(_, cached_gen), _| *cached_gen == generation);
        guard.insert(key, client.clone());
    }
    Ok(client)
}

async fn wait_for_cancel_signal(cancel_rx: &mut Option<tokio::sync::watch::Receiver<bool>>) {
    match cancel_rx {
        Some(rx) => {
            if *rx.borrow() {
                return;
            }
            while rx.changed().await.is_ok() {
                if *rx.borrow() {
                    return;
                }
            }
            std::future::pending::<()>().await;
        }
        None => std::future::pending::<()>().await,
    }
}

/// Probes a video stream URL with `GET` + `Range: bytes=0-0` and `redirect::Policy::none()`.
/// Follows up to 5 same-origin redirects (including http->https upgrades) while keeping
/// `X-Emby-Token` scoped to the origin host. Returns `Redirected` on the first cross-origin 3xx
/// without reading any response body.
pub async fn probe_direct_stream_redirect(
    allow_invalid_certs: bool,
    initial_url: &str,
    api_key: &str,
) -> DirectStreamProbeResult {
    probe_direct_stream_redirect_cancellable(allow_invalid_certs, initial_url, api_key, None).await
}

pub async fn probe_direct_stream_redirect_cancellable(
    allow_invalid_certs: bool,
    initial_url: &str,
    api_key: &str,
    cancel_rx: Option<tokio::sync::watch::Receiver<bool>>,
) -> DirectStreamProbeResult {
    if cancel_rx.as_ref().is_some_and(|rx| *rx.borrow()) {
        return DirectStreamProbeResult::Cancelled;
    }
    let client = match build_no_redirect_probe_client(allow_invalid_certs) {
        Ok(c) => c,
        Err(e) => {
            return DirectStreamProbeResult::Unavailable {
                reason: e.to_string(),
            };
        }
    };
    let policy = sona_core::network::BackoffPolicy::new(
        Duration::from_secs(1),
        Duration::from_secs(8),
        4,
        sona_core::network::JitterMode::Equal,
    );
    probe_direct_stream_redirect_with_policy_cancellable(
        &client,
        initial_url,
        api_key,
        policy,
        cancel_rx,
    )
    .await
}

pub async fn probe_direct_stream_redirect_with_client(
    client: &reqwest::Client,
    initial_url: &str,
    api_key: &str,
) -> DirectStreamProbeResult {
    let policy = sona_core::network::BackoffPolicy::new(
        Duration::from_secs(1),
        Duration::from_secs(8),
        4,
        sona_core::network::JitterMode::Equal,
    );
    probe_direct_stream_redirect_with_policy(client, initial_url, api_key, policy).await
}

pub async fn probe_direct_stream_redirect_with_policy(
    client: &reqwest::Client,
    initial_url: &str,
    api_key: &str,
    retry_policy: sona_core::network::BackoffPolicy,
) -> DirectStreamProbeResult {
    probe_direct_stream_redirect_with_policy_cancellable(
        client,
        initial_url,
        api_key,
        retry_policy,
        None,
    )
    .await
}

fn parse_retry_after_header(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(Duration::from_secs)
}

pub async fn probe_direct_stream_redirect_with_policy_cancellable(
    client: &reqwest::Client,
    initial_url: &str,
    api_key: &str,
    retry_policy: sona_core::network::BackoffPolicy,
    mut cancel_rx: Option<tokio::sync::watch::Receiver<bool>>,
) -> DirectStreamProbeResult {
    let origin = match reqwest::Url::parse(initial_url) {
        Ok(u) if matches!(u.scheme(), "http" | "https") => u,
        Ok(u) => {
            return DirectStreamProbeResult::Rejected {
                reason: format!("Unsupported stream URL scheme: {}", u.scheme()),
            };
        }
        Err(e) => {
            return DirectStreamProbeResult::Rejected {
                reason: format!("Invalid stream URL: {e}"),
            };
        }
    };
    let origin_has_api_key = origin
        .query_pairs()
        .any(|(k, v)| k.eq_ignore_ascii_case("api_key") && !v.is_empty());
    let mut current = origin.clone();

    for hop in 0..=MAX_SAME_ORIGIN_REDIRECTS {
        let mut failed_attempts = 0usize;
        let resp = loop {
            if cancel_rx.as_ref().is_some_and(|rx| *rx.borrow()) {
                return DirectStreamProbeResult::Cancelled;
            }
            let mut req = client
                .get(current.clone())
                .header(reqwest::header::RANGE, "bytes=0-0");
            if is_same_origin_or_https_upgrade(&origin, &current) && !api_key.trim().is_empty() {
                req = req.header("X-Emby-Token", api_key.trim());
            }

            let send_result = tokio::select! {
                res = req.send() => res,
                _ = wait_for_cancel_signal(&mut cancel_rx) => {
                    return DirectStreamProbeResult::Cancelled;
                }
            };

            match send_result {
                Ok(r) => {
                    let status = r.status();
                    if sona_core::network::is_retryable_http_status(status.as_u16()) {
                        let retry_after = parse_retry_after_header(r.headers());
                        failed_attempts += 1;
                        if let Some(delay) = retry_policy.delay_with_retry_after(
                            failed_attempts,
                            retry_after,
                            Duration::from_secs(10),
                        ) {
                            log::warn!(
                                "[MediaAudio] probe_transient_http hop={hop} status={status} attempt={failed_attempts} retry_delay_ms={}",
                                delay.as_millis()
                            );
                            drop(r);
                            tokio::select! {
                                _ = tokio::time::sleep(delay) => {},
                                _ = wait_for_cancel_signal(&mut cancel_rx) => {
                                    return DirectStreamProbeResult::Cancelled;
                                }
                            }
                            continue;
                        }
                        return DirectStreamProbeResult::TransientFailure {
                            reason: format!(
                                "Probe returned transient HTTP {status} after {failed_attempts} attempts"
                            ),
                        };
                    }
                    break r;
                }
                Err(e) => {
                    let is_builder = e.is_builder();
                    let reason = sona_core::network::sanitize_global_proxy_error_text(
                        &e.without_url().to_string(),
                    );
                    if is_builder {
                        return DirectStreamProbeResult::Rejected { reason };
                    }
                    failed_attempts += 1;
                    if let Some(delay) = retry_policy.delay_for_attempt(failed_attempts) {
                        log::warn!(
                            "[MediaAudio] probe_transient_error hop={hop} attempt={failed_attempts} retry_delay_ms={} detail={reason}",
                            delay.as_millis()
                        );
                        tokio::select! {
                            _ = tokio::time::sleep(delay) => {},
                            _ = wait_for_cancel_signal(&mut cancel_rx) => {
                                return DirectStreamProbeResult::Cancelled;
                            }
                        }
                        continue;
                    }
                    return DirectStreamProbeResult::TransientFailure { reason };
                }
            }
        };

        let status = resp.status();
        if is_redirect_status(status) {
            let Some(location_raw) = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return DirectStreamProbeResult::Unavailable {
                    reason: format!("Redirect HTTP {status} missing Location header"),
                };
            };

            let target = match current.join(location_raw) {
                Ok(u) => u,
                Err(_) => {
                    return DirectStreamProbeResult::Unavailable {
                        reason: format!("Redirect HTTP {status} had invalid Location header"),
                    };
                }
            };
            drop(resp);

            if is_same_host_https_downgrade(&origin, &target)
                || is_same_host_https_downgrade(&current, &target)
            {
                return DirectStreamProbeResult::Rejected {
                    reason: format!("Refusing same-host HTTPS to HTTP downgrade (HTTP {status})"),
                };
            }

            if !is_same_origin_or_https_upgrade(&origin, &target) {
                if !matches!(target.scheme(), "http" | "https") {
                    return DirectStreamProbeResult::Rejected {
                        reason: format!("Unsupported redirect scheme: {}", target.scheme()),
                    };
                }
                log::info!(
                    "[MediaAudio] probe_302_hit hop={hop} status={status} target={}",
                    sona_core::runtime::logging::redacted_endpoint(target.as_str())
                );
                return DirectStreamProbeResult::Redirected {
                    final_url: target.to_string(),
                    user_agent: MEDIA_SERVER_USER_AGENT.to_string(),
                };
            }

            if hop == MAX_SAME_ORIGIN_REDIRECTS {
                return DirectStreamProbeResult::Unavailable {
                    reason: "Exceeded maximum same-origin redirects".to_string(),
                };
            }
            current = target;
            continue;
        }

        // Drop response immediately without downloading body bytes.
        drop(resp);

        if status.is_success() || status == reqwest::StatusCode::PARTIAL_CONTENT {
            // Preserve `api_key` on same-origin redirects when the redirect target dropped it,
            // because FFmpeg won't send `X-Emby-Token` when opening the final URL.
            if origin_has_api_key
                && !api_key.trim().is_empty()
                && is_same_origin_or_https_upgrade(&origin, &current)
                && !current
                    .query_pairs()
                    .any(|(k, v)| k.eq_ignore_ascii_case("api_key") && !v.is_empty())
            {
                current
                    .query_pairs_mut()
                    .append_pair("api_key", api_key.trim());
            }
            return DirectStreamProbeResult::DirectSameOrigin {
                final_url: current.to_string(),
            };
        }

        if status == reqwest::StatusCode::NOT_FOUND {
            return DirectStreamProbeResult::NotFound;
        }
        if matches!(
            status,
            reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN
        ) {
            return DirectStreamProbeResult::Rejected {
                reason: format!("Probe returned HTTP {status}"),
            };
        }

        return DirectStreamProbeResult::Unavailable {
            reason: format!("Probe returned HTTP {status}"),
        };
    }

    DirectStreamProbeResult::Unavailable {
        reason: "Exceeded maximum same-origin redirects".to_string(),
    }
}

/// Extracts a single audio track from a direct video/302 URL into a compact 16kHz mono 32kbps MP3
/// file (~14 MB/hour) suitable for Online ASR uploads.
pub async fn extract_audio_from_direct_url(
    ffmpeg_path: &Path,
    url: &str,
    user_agent: &str,
    audio_stream_ordinal: Option<u32>,
    destination_path: &Path,
) -> Result<u64, MediaServerError> {
    extract_audio_from_direct_url_cancellable(
        ffmpeg_path,
        url,
        user_agent,
        audio_stream_ordinal,
        destination_path,
        None,
        None,
    )
    .await
}

/// Drain the pipe continuously but retain only the last progress report or diagnostic.
async fn read_extraction_tail(
    mut pipe: impl tokio::io::AsyncRead + Unpin,
) -> std::io::Result<Vec<u8>> {
    use tokio::io::AsyncReadExt;
    const LIMIT: usize = 8192;
    let mut tail = Vec::with_capacity(LIMIT);
    let mut chunk = [0; 4096];
    loop {
        let n = pipe.read(&mut chunk).await?;
        if n == 0 {
            return Ok(tail);
        }
        let excess = (tail.len() + n).saturating_sub(LIMIT);
        tail.drain(..excess);
        tail.extend_from_slice(&chunk[..n]);
    }
}

fn validate_extracted_audio(
    progress: &[u8],
    stderr: &str,
    expected: Option<f64>,
) -> Result<(), MediaServerError> {
    let report = String::from_utf8_lossy(progress);
    let seconds = report
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix("out_time_us="))
        .and_then(|us| us.parse::<u64>().ok())
        .unwrap_or_default() as f64
        / 1_000_000.0;
    if seconds <= 0.0 || !report.lines().any(|line| line == "progress=end") {
        return Err(MediaServerError::ServerError(
            "FFmpeg produced no complete audio frames.".into(),
        ));
    }
    let expected = expected.filter(|v| v.is_finite() && *v > 0.0);
    let lower = stderr.to_ascii_lowercase();
    let interrupted = [
        "ended prematurely",
        "unexpected eof",
        "i/o error",
        "connection reset",
        "timed out",
        "error during demuxing",
        "tls fatal alert",
        "server returned 4",
        "server returned 5",
        "stream ends prematurely",
        "error in the pull function",
        "connection closed",
        "end of file",
    ]
    .iter()
    .any(|marker| lower.contains(marker));
    let short =
        expected.is_some_and(|duration| duration - seconds > (duration * 0.05).clamp(1.0, 15.0));
    if short || (interrupted && expected.is_none_or(|duration| duration - seconds > 1.0)) {
        return Err(MediaServerError::ServerError(format!(
            "Incomplete direct audio extraction ({seconds:.2}s). Retry the media task."
        )));
    }
    Ok(())
}

/// Cancellable variant of [`extract_audio_from_direct_url`] that explicitly kills and reaps
/// FFmpeg before dropping [`PartFileGuard`], preventing Windows file-handle sharing violations.
pub async fn extract_audio_from_direct_url_cancellable(
    ffmpeg_path: &Path,
    url: &str,
    user_agent: &str,
    audio_stream_ordinal: Option<u32>,
    destination_path: &Path,
    expected_duration_seconds: Option<f64>,
    mut cancel_rx: Option<tokio::sync::watch::Receiver<bool>>,
) -> Result<u64, MediaServerError> {
    if cancel_rx.as_ref().is_some_and(|rx| *rx.borrow()) {
        return Err(MediaServerError::ServerError("Task cancelled.".to_string()));
    }
    let trimmed_url = url.trim();
    if trimmed_url.is_empty() {
        return Err(MediaServerError::InvalidConfig(
            "Direct stream URL cannot be empty".to_string(),
        ));
    }

    if let Some(parent) = destination_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
    {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| MediaServerError::Io(e.to_string()))?;
    }

    let part_path = destination_path.with_extension(format!("part_{}.mp3", uuid::Uuid::new_v4()));
    let mut part_guard = PartFileGuard::new(&part_path);
    let started_at = std::time::Instant::now();

    let mut command = tokio::process::Command::new(ffmpeg_path);
    command.kill_on_drop(true);
    #[cfg(target_os = "windows")]
    {
        command.creation_flags(0x0800_0000);
    }

    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .args(["-progress", "pipe:1", "-nostats"])
        .arg("-nostdin")
        .arg("-loglevel")
        .arg("error");

    let is_http = trimmed_url
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
        || trimmed_url
            .get(..8)
            .is_some_and(|s| s.eq_ignore_ascii_case("https://"));
    if is_http {
        let ua = user_agent.trim();
        if !ua.is_empty() {
            command.arg("-user_agent").arg(ua);
        }
        command
            .arg("-reconnect")
            .arg("1")
            .arg("-reconnect_streamed")
            .arg("1")
            .arg("-reconnect_on_network_error")
            .arg("1")
            .arg("-reconnect_on_http_error")
            .arg("429,500,502,503,504")
            .arg("-reconnect_delay_max")
            .arg("10")
            .arg("-rw_timeout")
            .arg("15000000");
    }
    command.arg("-i").arg(trimmed_url).arg("-vn");

    if let Some(ordinal) = audio_stream_ordinal {
        command.arg("-map").arg(format!("0:a:{ordinal}"));
    }

    command
        .arg("-ar")
        .arg("16000")
        .arg("-ac")
        .arg("1")
        .arg("-c:a")
        .arg("libmp3lame")
        .arg("-b:a")
        .arg("32k")
        .arg("-f")
        .arg("mp3")
        .arg("-y")
        .arg(&part_path);

    let mut child = command
        .spawn()
        .map_err(|e| MediaServerError::Io(format!("Failed to run FFmpeg audio extraction: {e}")))?;
    let stdout = child.stdout.take().expect("piped FFmpeg progress");
    let stderr = child.stderr.take().expect("piped FFmpeg errors");
    let (status, progress, stderr_bytes) = tokio::select! {
        res = async {
            tokio::try_join!(child.wait(), read_extraction_tail(stdout), read_extraction_tail(stderr))
        } => res.map_err(|e| MediaServerError::Io(format!("Failed to collect FFmpeg audio extraction: {e}")))?,
        _ = wait_for_cancel_signal(&mut cancel_rx) => {
            let _ = child.kill().await;
            let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
            return Err(MediaServerError::ServerError("Task cancelled.".to_string()));
        }
    };
    let stderr = String::from_utf8_lossy(&stderr_bytes);
    if !status.success() {
        let sanitized: String = sona_core::runtime::logging::sanitize_log_text(&stderr)
            .chars()
            .take(512)
            .collect();
        return Err(MediaServerError::ServerError(format!(
            "FFmpeg audio extraction failed (exit {}): {}",
            status,
            sanitized.trim()
        )));
    }

    validate_extracted_audio(&progress, &stderr, expected_duration_seconds)?;
    let meta = tokio::fs::metadata(&part_path)
        .await
        .map_err(|e| MediaServerError::Io(e.to_string()))?;
    if meta.len() == 0 {
        return Err(MediaServerError::ServerError(
            "Extracted audio file is empty (0 bytes)".to_string(),
        ));
    }

    tokio::fs::rename(&part_path, destination_path)
        .await
        .map_err(|e| MediaServerError::Io(e.to_string()))?;
    part_guard.disarm();

    log::info!(
        "[MediaAudio] extract_complete bytes={} ordinal={audio_stream_ordinal:?} elapsed_ms={} target={}",
        meta.len(),
        started_at.elapsed().as_millis(),
        sona_core::runtime::logging::redacted_endpoint(trimmed_url)
    );
    Ok(meta.len())
}

/// Normalizes server URL by trimming whitespace, matching http/https case-insensitively,
/// rejecting scheme-only/hostless values, and removing trailing slashes.
pub fn normalize_server_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let lower = trimmed.to_ascii_lowercase();
    if matches!(lower.as_str(), "http:" | "https:" | "http://" | "https://") {
        return String::new();
    }

    let with_scheme = if lower.starts_with("http://") || lower.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };

    let without_trailing = with_scheme.trim_end_matches('/');
    let Ok(parsed) = reqwest::Url::parse(without_trailing) else {
        return String::new();
    };
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none_or(|h| h.is_empty())
    {
        return String::new();
    }

    let scheme = parsed.scheme();
    let host = parsed.host_str().unwrap_or("");
    let port_part = match parsed.port() {
        Some(p) => format!(":{p}"),
        None => String::new(),
    };
    let path = parsed.path().trim_end_matches('/');
    format!("{scheme}://{host}{port_part}{path}")
}

pub struct PartFileGuard<'a> {
    path: &'a Path,
    disarmed: bool,
}

impl<'a> PartFileGuard<'a> {
    pub fn new(path: &'a Path) -> Self {
        Self {
            path,
            disarmed: false,
        }
    }

    pub fn disarm(&mut self) {
        self.disarmed = true;
    }
}

impl<'a> Drop for PartFileGuard<'a> {
    fn drop(&mut self) {
        if !self.disarmed {
            let _ = std::fs::remove_file(self.path);
        }
    }
}

pub fn validate_item_id(item_id: &str) -> Result<&str, MediaServerError> {
    let trimmed = item_id.trim();
    if trimmed.is_empty()
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(MediaServerError::InvalidConfig(format!(
            "Invalid item ID: '{item_id}'"
        )));
    }
    Ok(trimmed)
}

fn extract_base_lang(code: &str) -> &str {
    code.split(['-', '_']).next().unwrap_or(code)
}

pub fn is_chinese_code(clean: &str) -> bool {
    let base = extract_base_lang(clean);
    matches!(
        base,
        "zh" | "chi"
            | "zho"
            | "chs"
            | "cht"
            | "zhs"
            | "zht"
            | "chinese"
            | "mandarin"
            | "cmn"
            | "cantonese"
            | "yue"
            | "wuu"
            | "hakka"
            | "hak"
            | "min"
            | "nan"
    )
}

fn language_family(clean: &str) -> &str {
    match clean {
        "en" | "eng" | "english" => "en",
        "ja" | "jpn" | "japanese" => "ja",
        "ko" | "kor" | "korean" => "ko",
        "es" | "spa" | "spanish" => "es",
        "fr" | "fra" | "fre" | "french" => "fr",
        "de" | "deu" | "ger" | "german" => "de",
        "ru" | "rus" | "russian" => "ru",
        "it" | "ita" | "italian" => "it",
        "pt" | "por" | "portuguese" => "pt",
        "nl" | "nld" | "dut" | "dutch" => "nl",
        "pl" | "pol" | "polish" => "pl",
        "yue" | "cantonese" => "yue",
        _ => clean,
    }
}

fn is_explicit_non_chinese_code(clean: &str) -> bool {
    let base = extract_base_lang(clean);
    let fam = language_family(base);
    matches!(
        fam,
        "en" | "ja" | "ko" | "es" | "fr" | "de" | "ru" | "it" | "pt" | "nl" | "pl"
    )
}

pub fn is_chinese_language(lang: Option<&str>, display_title: Option<&str>) -> bool {
    if let Some(l) = lang {
        let clean = l.trim().to_ascii_lowercase();
        if is_chinese_code(&clean) {
            return true;
        }
        if is_explicit_non_chinese_code(&clean) {
            return false;
        }
    }

    if let Some(title) = display_title {
        let title_lower = title.to_ascii_lowercase();
        let cjk_chinese_keywords = [
            "中文字幕",
            "中文",
            "中字",
            "简中",
            "簡中",
            "繁中",
            "简体",
            "簡體",
            "繁体",
            "繁體",
            "普通话",
            "普通話",
            "国语",
            "國語",
            "粤语",
            "粵語",
            "汉语",
            "漢語",
            "简",
            "繁",
            "双语",
            "汉",
        ];

        if cjk_chinese_keywords
            .iter()
            .any(|kw| title_lower.contains(kw))
        {
            return true;
        }

        if title_lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|token| {
                matches!(
                    token,
                    "chinese" | "mandarin" | "cantonese" | "chs" | "cht" | "zhs" | "zht"
                )
            })
        {
            return true;
        }
    }

    false
}

pub fn language_matches(stream_lang: Option<&str>, preferred: &str) -> bool {
    let s_lang = match stream_lang {
        Some(l) if !l.trim().is_empty() => l.trim().to_ascii_lowercase(),
        _ => return false,
    };
    let pref = preferred.trim().to_ascii_lowercase();

    if s_lang == pref {
        return true;
    }

    let s_base = extract_base_lang(&s_lang);
    let pref_base = extract_base_lang(&pref);
    if s_base == pref_base {
        return true;
    }

    if is_chinese_code(&s_lang) && is_chinese_code(&pref) {
        return true;
    }

    language_family(s_base) == language_family(pref_base)
}

pub struct SubtitleTrackCandidate<'a> {
    pub index: i32,
    pub stream_type: &'a str,
    pub language: Option<&'a str>,
    pub display_title: Option<&'a str>,
    pub is_external: bool,
    pub is_forced: bool,
}

pub fn unique_duplicate_subtitle_index<'a>(
    streams: impl IntoIterator<Item = SubtitleTrackCandidate<'a>>,
    language: &str,
    is_forced: bool,
) -> Option<i32> {
    let is_target_zh = is_chinese_language(Some(language), None);
    let mut matches = streams.into_iter().filter(|stream| {
        if !stream.stream_type.eq_ignore_ascii_case("Subtitle")
            || !stream.is_external
            || stream.is_forced != is_forced
        {
            return false;
        }
        if is_target_zh {
            is_chinese_language(stream.language, stream.display_title)
        } else {
            language_matches(stream.language, language)
        }
    });

    let candidate = matches.next()?;
    matches.next().is_none().then_some(candidate.index)
}

pub fn select_best_audio_stream<'a>(
    streams: &'a [MediaServerStreamInfo],
    preferred_language: Option<&str>,
) -> Option<&'a MediaServerStreamInfo> {
    let audio_streams: Vec<&'a MediaServerStreamInfo> = streams
        .iter()
        .filter(|s| s.stream_type.eq_ignore_ascii_case("Audio"))
        .collect();

    if audio_streams.is_empty() {
        return None;
    }

    if let Some(pref) = preferred_language {
        if let Some(s) = audio_streams
            .iter()
            .find(|s| language_matches(s.language.as_deref(), pref) && s.is_default)
        {
            return Some(*s);
        }

        if let Some(s) = audio_streams
            .iter()
            .find(|s| language_matches(s.language.as_deref(), pref))
        {
            return Some(*s);
        }
    }

    if let Some(s) = audio_streams.iter().find(|s| s.is_default) {
        return Some(*s);
    }

    audio_streams.first().copied()
}

pub fn parse_media_streams(streams_val: &Value) -> (Vec<MediaServerStreamInfo>, bool, bool) {
    let mut media_streams = Vec::new();
    let mut has_chinese_subtitles = false;
    let mut has_embedded_chinese = false;

    if let Some(streams) = streams_val.as_array() {
        for s in streams {
            let stream_type = s
                .get("Type")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let index = s.get("Index").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let language = s
                .get("Language")
                .and_then(|v| v.as_str())
                .map(|v| v.to_string());
            let display_title = s
                .get("DisplayTitle")
                .and_then(|v| v.as_str())
                .map(|v| v.to_string());
            let codec = s
                .get("Codec")
                .and_then(|v| v.as_str())
                .map(|v| v.to_string());
            let is_external = s
                .get("IsExternal")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let is_forced = s.get("IsForced").and_then(|v| v.as_bool()).unwrap_or(false);
            let is_default = s
                .get("IsDefault")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            if stream_type.eq_ignore_ascii_case("Subtitle") {
                let is_zh = is_chinese_language(language.as_deref(), display_title.as_deref());
                if is_zh {
                    has_chinese_subtitles = true;
                    if !is_external {
                        has_embedded_chinese = true;
                    }
                }
            }

            media_streams.push(MediaServerStreamInfo {
                index,
                stream_type,
                language,
                display_title,
                codec,
                is_external,
                is_forced,
                is_default,
            });
        }
    }

    (media_streams, has_chinese_subtitles, has_embedded_chinese)
}

pub fn parse_media_items(raw_items: &[Value]) -> Vec<MediaServerMediaItem> {
    let mut items = Vec::new();
    for raw in raw_items {
        let id = raw
            .get("Id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        if id.is_empty() {
            continue;
        }
        let name = raw
            .get("Name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let series_name = raw
            .get("SeriesName")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let season_name = raw
            .get("SeasonName")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let season_index = raw
            .get("ParentIndexNumber")
            .and_then(|v| v.as_i64())
            .map(|i| i as i32);
        let episode_index = raw
            .get("IndexNumber")
            .and_then(|v| v.as_i64())
            .map(|i| i as i32);
        let runtime_ticks = raw.get("RunTimeTicks").and_then(|v| v.as_i64());
        let item_type = raw
            .get("Type")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let media_source_id = raw
            .get("MediaSources")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|s| s.get("Id").and_then(|v| v.as_str()))
            .map(|s| s.to_string())
            .or_else(|| {
                if !id.is_empty() {
                    Some(format!("mediasource_{id}"))
                } else {
                    None
                }
            });
        let container = raw
            .get("MediaSources")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|s| s.get("Container").and_then(|v| v.as_str()))
            .or_else(|| raw.get("Container").and_then(|v| v.as_str()))
            .map(|s| s.to_string());
        let part_count = raw
            .get("PartCount")
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok())
            .filter(|&v| v > 0);

        let (media_streams, has_chinese_subtitles, has_embedded_chinese) =
            if let Some(streams_val) = raw.get("MediaStreams") {
                parse_media_streams(streams_val)
            } else {
                (Vec::new(), false, false)
            };

        items.push(MediaServerMediaItem {
            id,
            name,
            series_id: raw
                .get("SeriesId")
                .and_then(Value::as_str)
                .map(str::to_owned),
            season_id: raw
                .get("SeasonId")
                .and_then(Value::as_str)
                .map(str::to_owned),
            series_name,
            season_name,
            season_index,
            episode_index,
            runtime_ticks,
            date_created: raw
                .get("DateCreated")
                .and_then(Value::as_str)
                .map(str::to_owned),
            media_streams,
            has_chinese_subtitles,
            has_embedded_chinese,
            item_type,
            media_source_id,
            container,
            part_count,
        });
    }
    items
}

pub fn parse_admin_user_id(users_json: &Value) -> Option<String> {
    let users = users_json
        .as_array()
        .or_else(|| users_json.get("Items").and_then(|v| v.as_array()))?;
    for user in users {
        let policy = user.get("Policy").or_else(|| user.get("policy"));
        let is_admin = policy
            .and_then(|p| {
                p.get("IsAdministrator")
                    .or_else(|| p.get("isAdministrator"))
            })
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let is_disabled = policy
            .and_then(|p| p.get("IsDisabled").or_else(|| p.get("isDisabled")))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if is_admin && !is_disabled {
            let id_val = user.get("Id").or_else(|| user.get("id"));
            if let Some(id) = id_val.and_then(|v| v.as_str()) {
                let trimmed = id.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}

pub fn parse_login_response(
    json: &Value,
    fallback_user: &str,
) -> Result<MediaServerLoginResult, MediaServerError> {
    let access_token = json
        .get("AccessToken")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            MediaServerError::ServerError("Missing AccessToken in login response".into())
        })?
        .to_string();

    let user_obj = json.get("User").and_then(|v| v.as_object());
    let user_id = user_obj
        .and_then(|u| u.get("Id").or_else(|| u.get("id")))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    let user_name = user_obj
        .and_then(|u| u.get("Name").or_else(|| u.get("name")))
        .and_then(|v| v.as_str())
        .unwrap_or(fallback_user)
        .to_string();

    let is_admin = user_obj
        .and_then(|u| u.get("Policy").or_else(|| u.get("policy")))
        .and_then(|p| {
            p.get("IsAdministrator")
                .or_else(|| p.get("isAdministrator"))
        })
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    Ok(MediaServerLoginResult {
        access_token,
        user_id,
        user_name,
        is_admin,
    })
}
pub fn check_plugin_response_body_helper(body_text: &str) -> Result<(), MediaServerError> {
    if let Ok(json) = serde_json::from_str::<Value>(body_text) {
        let is_success = json
            .get("Success")
            .or_else(|| json.get("success"))
            .and_then(|v| v.as_bool());
        if is_success == Some(false) {
            let msg = json
                .get("Message")
                .or_else(|| json.get("message"))
                .and_then(|v| v.as_str())
                .unwrap_or("Operation failed");
            let lower = msg.to_ascii_lowercase();
            if lower.contains("duplicate")
                || lower.contains("already exist")
                || msg.contains("已存在")
                || msg.contains("重复")
                || msg.contains("既に存在")
                || msg.contains("重複")
                || msg.contains("이미 있습니다")
                || msg.contains("중복")
            {
                return Err(MediaServerError::DuplicateSubtitle);
            } else {
                return Err(MediaServerError::ServerError(msg.to_string()));
            }
        }
    }
    Ok(())
}

pub fn parse_libraries_response(json: &Value) -> Vec<MediaServerLibrary> {
    let raw_items = json
        .get("Items")
        .and_then(Value::as_array)
        .or_else(|| json.as_array());
    let mut libraries = Vec::new();
    if let Some(items) = raw_items {
        for item in items {
            let id = item.get("Id").and_then(|v| v.as_str()).unwrap_or_default();
            let name = item
                .get("Name")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let collection_type = item
                .get("CollectionType")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());

            if !id.is_empty() && !name.is_empty() {
                libraries.push(MediaServerLibrary {
                    id: id.to_string(),
                    name: name.to_string(),
                    collection_type,
                });
            }
        }
    }
    libraries
}

fn apply_common_auth(
    req: reqwest::RequestBuilder,
    api_key: &str,
    auth_header: Option<&str>,
) -> reqwest::RequestBuilder {
    let mut req = req.header("X-Emby-Token", api_key);
    if let Some(header) = auth_header {
        req = req
            .header("X-MediaBrowser-Token", api_key)
            .header("Authorization", header);
    }
    req
}

/// Fetches libraries in the user's server-configured display order via `/Users/{userId}/Views`
/// (which respects `OrderedViews`). Only falls back to `/Library/MediaFolders` when no user ID is
/// available or `/Users/{userId}/Views` is unsupported/unreachable (404/405/network error).
/// Returns `Ok(vec![])` when `/Users/{uid}/Views` validly returns an empty list so restricted users
/// never receive server-wide folders.
pub async fn fetch_libraries_common(
    client: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    user_id: Option<&str>,
    auth_header: Option<&str>,
) -> Result<Vec<MediaServerLibrary>, MediaServerError> {
    let clean_base = base_url.trim_end_matches('/');

    if let Some(uid) = user_id.map(str::trim).filter(|s| !s.is_empty()) {
        match validate_item_id(uid) {
            Ok(clean_uid) => {
                let views_url = format!("{clean_base}/Users/{clean_uid}/Views");
                let req = apply_common_auth(
                    client.get(&views_url).query(&[("api_key", api_key)]),
                    api_key,
                    auth_header,
                );
                match req.send().await {
                    Ok(resp) => {
                        let status = resp.status();
                        if status == reqwest::StatusCode::UNAUTHORIZED
                            || status == reqwest::StatusCode::FORBIDDEN
                        {
                            return Err(MediaServerError::Unauthorized);
                        }
                        if status.is_success() {
                            let json: Value = resp.json().await.map_err(|e| {
                                MediaServerError::ServerError(format!(
                                    "Invalid libraries response: {e}"
                                ))
                            })?;
                            return Ok(parse_libraries_response(&json));
                        }
                        if matches!(
                            status,
                            reqwest::StatusCode::NOT_FOUND
                                | reqwest::StatusCode::METHOD_NOT_ALLOWED
                        ) {
                            log::warn!(
                                "[MediaServer] /Users/{{id}}/Views returned HTTP {status}; falling back to /Library/MediaFolders"
                            );
                        } else {
                            return Err(MediaServerError::ServerError(format!(
                                "Failed to fetch libraries: HTTP {status}"
                            )));
                        }
                    }
                    Err(e) => {
                        log::warn!(
                            "[MediaServer] /Users/{{id}}/Views request failed ({}); falling back to /Library/MediaFolders",
                            sona_core::network::sanitize_global_proxy_error_text(
                                &e.without_url().to_string()
                            )
                        );
                    }
                }
            }
            Err(err) => {
                log::warn!(
                    "[MediaServer] Ignoring invalid cached user_id in fetch_libraries_common: {err}"
                );
            }
        }
    }

    let url = format!("{clean_base}/Library/MediaFolders");
    let req = apply_common_auth(
        client.get(&url).query(&[("api_key", api_key)]),
        api_key,
        auth_header,
    );
    let resp = req.send().await.map_err(|e| {
        MediaServerError::Network(sona_core::network::sanitize_global_proxy_error_text(
            &e.without_url().to_string(),
        ))
    })?;

    if resp.status() == reqwest::StatusCode::UNAUTHORIZED
        || resp.status() == reqwest::StatusCode::FORBIDDEN
    {
        return Err(MediaServerError::Unauthorized);
    }

    if !resp.status().is_success() {
        return Err(MediaServerError::ServerError(format!(
            "Failed to fetch libraries: HTTP {}",
            resp.status()
        )));
    }

    let json: Value = resp
        .json()
        .await
        .map_err(|e| MediaServerError::ServerError(format!("Invalid libraries response: {e}")))?;
    Ok(parse_libraries_response(&json))
}

/// Fetches paged media items preferring user-scoped `/Users/{userId}/Items` (respecting user
/// permissions and server sort order) and falling back to `/Items` if unavailable.
#[allow(clippy::too_many_arguments)]
pub async fn fetch_items_common(
    client: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    user_id: Option<&str>,
    auth_header: Option<&str>,
    parent_id: Option<&str>,
    search_term: Option<&str>,
    limit: u32,
    start_index: u32,
    sort_order: MediaSortOrder,
) -> Result<MediaServerItemListResult, MediaServerError> {
    let clean_base = base_url.trim_end_matches('/');
    let start_str = start_index.to_string();
    let limit_str = limit.to_string();

    let mut query: Vec<(&str, &str)> = vec![
        ("IncludeItemTypes", "Movie,Episode"),
        ("Fields", MEDIA_ITEM_LIST_FIELDS),
        ("StartIndex", &start_str),
        ("Limit", &limit_str),
        ("Recursive", "true"),
        ("api_key", api_key),
    ];
    query.extend(sort_order.query());
    if let Some(pid) = parent_id.map(str::trim).filter(|s| !s.is_empty()) {
        query.push(("ParentId", pid));
    }
    if let Some(st) = search_term.map(str::trim).filter(|s| !s.is_empty()) {
        query.push(("SearchTerm", st));
    }

    let mut urls: Vec<String> = Vec::with_capacity(2);
    if let Some(uid) = user_id.map(str::trim).filter(|s| !s.is_empty()) {
        match validate_item_id(uid) {
            Ok(clean_uid) => urls.push(format!("{clean_base}/Users/{clean_uid}/Items")),
            Err(err) => {
                log::warn!("[MediaServer] Ignoring invalid user_id in fetch_items_common: {err}");
            }
        }
    }
    urls.push(format!("{clean_base}/Items"));

    let mut last_err: Option<MediaServerError> = None;
    for (idx, url) in urls.iter().enumerate() {
        let is_fallback = idx + 1 == urls.len();
        let req = apply_common_auth(client.get(url).query(&query), api_key, auth_header);
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                let err = MediaServerError::Network(
                    sona_core::network::sanitize_global_proxy_error_text(
                        &e.without_url().to_string(),
                    ),
                );
                if is_fallback {
                    return Err(err);
                }
                log::warn!(
                    "[MediaServer] /Users/{{id}}/Items request failed ({err}); falling back to /Items"
                );
                last_err = Some(err);
                continue;
            }
        };

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return Err(MediaServerError::Unauthorized);
        }
        if !status.is_success() {
            let err =
                MediaServerError::ServerError(format!("Failed to fetch items: HTTP {status}"));
            let can_fallback = matches!(
                status,
                reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::METHOD_NOT_ALLOWED
            );
            if is_fallback || !can_fallback {
                return Err(err);
            }
            log::warn!(
                "[MediaServer] /Users/{{id}}/Items returned HTTP {status}; falling back to /Items"
            );
            last_err = Some(err);
            continue;
        }

        let json: Value = resp
            .json()
            .await
            .map_err(|e| MediaServerError::ServerError(format!("Invalid items response: {e}")))?;
        let total_record_count = json
            .get("TotalRecordCount")
            .and_then(|v| v.as_u64())
            .map(|v| u32::try_from(v).unwrap_or(u32::MAX))
            .unwrap_or(0);
        let items = json
            .get("Items")
            .and_then(|v| v.as_array())
            .map(|raw_items| parse_media_items(raw_items))
            .unwrap_or_default();
        return Ok(MediaServerItemListResult {
            items,
            total_record_count,
        });
    }

    Err(last_err
        .unwrap_or_else(|| MediaServerError::ServerError("Failed to fetch items".to_string())))
}

/// Fetches additional parts (e.g. `.part2`, `.part3`) for a stacked multi-part video item.
pub async fn fetch_additional_parts_common(
    client: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    user_id: Option<&str>,
    auth_header: Option<&str>,
    item_id: &str,
) -> Result<Vec<MediaServerMediaItem>, MediaServerError> {
    let clean_id = validate_item_id(item_id)?;
    let clean_base = base_url.trim_end_matches('/');
    let url = format!("{clean_base}/Videos/{clean_id}/AdditionalParts");

    let mut query: Vec<(&str, &str)> =
        vec![("Fields", ADDITIONAL_PART_FIELDS), ("api_key", api_key)];
    if let Some(uid) = user_id.map(str::trim).filter(|s| !s.is_empty()) {
        match validate_item_id(uid) {
            Ok(clean_uid) => query.push(("UserId", clean_uid)),
            Err(err) => {
                log::warn!(
                    "[MediaServer] Ignoring invalid user_id in fetch_additional_parts_common: {err}"
                );
            }
        }
    }

    let req = apply_common_auth(client.get(&url).query(&query), api_key, auth_header);
    let resp = req.send().await.map_err(|e| {
        MediaServerError::Network(sona_core::network::sanitize_global_proxy_error_text(
            &e.without_url().to_string(),
        ))
    })?;

    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(MediaServerError::Unauthorized);
    }
    if !status.is_success() {
        return Err(MediaServerError::ServerError(format!(
            "Failed to fetch additional parts: HTTP {status}"
        )));
    }

    let json: Value = resp.json().await.map_err(|e| {
        MediaServerError::ServerError(format!("Invalid additional parts response: {e}"))
    })?;

    let raw_items = json
        .get("Items")
        .and_then(Value::as_array)
        .or_else(|| json.as_array());
    Ok(raw_items
        .map(|items| parse_media_items(items))
        .unwrap_or_default())
}

pub fn parse_item_streams_response(raw: &Value) -> Vec<MediaServerStreamInfo> {
    let streams_val = raw.get("MediaStreams").or_else(|| {
        raw.get("Items")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|item| item.get("MediaStreams"))
    });
    if let Some(val) = streams_val {
        let (streams, _, _) = parse_media_streams(val);
        streams
    } else {
        Vec::new()
    }
}

/// Fetches `MediaStreams` for a single item across Emby and Jellyfin servers.
/// Emby does not expose `GET /Items/{id}` directly (returns 404), so we query
/// `/Items?Ids={id}` first, then fall back to `/Users/{userId}/Items/{id}` and `/Items/{id}`.
pub async fn fetch_item_streams_common(
    client: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    item_id: &str,
    user_id: Option<&str>,
    auth_header: Option<&str>,
) -> Result<Vec<MediaServerStreamInfo>, MediaServerError> {
    let clean_id = validate_item_id(item_id)?;
    let clean_base = base_url.trim_end_matches('/');

    let mut candidates: Vec<(String, Vec<(&str, &str)>)> = vec![(
        format!("{clean_base}/Items"),
        vec![
            ("Ids", clean_id),
            ("Fields", "MediaStreams"),
            ("api_key", api_key),
        ],
    )];
    if let Some(uid) = user_id.map(str::trim).filter(|s| !s.is_empty())
        && let Ok(clean_uid) = validate_item_id(uid)
    {
        candidates.push((
            format!("{clean_base}/Users/{clean_uid}/Items/{clean_id}"),
            vec![("Fields", "MediaStreams"), ("api_key", api_key)],
        ));
    }
    candidates.push((
        format!("{clean_base}/Items/{clean_id}"),
        vec![("Fields", "MediaStreams"), ("api_key", api_key)],
    ));

    let mut last_status = None;
    let mut saw_empty_ok = false;
    for (url, query) in candidates {
        let mut req = client
            .get(&url)
            .header("X-Emby-Token", api_key)
            .query(&query);
        if let Some(header) = auth_header {
            req = req
                .header("X-MediaBrowser-Token", api_key)
                .header("Authorization", header);
        }

        let resp = req.send().await.map_err(|e| {
            MediaServerError::Network(sona_core::network::sanitize_global_proxy_error_text(
                &e.without_url().to_string(),
            ))
        })?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return Err(MediaServerError::Unauthorized);
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            last_status = Some(status);
            continue;
        }
        if !status.is_success() {
            return Err(MediaServerError::ServerError(format!(
                "Failed to get item details: HTTP {status}"
            )));
        }

        let raw: Value = resp
            .json()
            .await
            .map_err(|e| MediaServerError::ServerError(format!("Invalid item JSON: {e}")))?;
        let streams = parse_item_streams_response(&raw);
        if !streams.is_empty() {
            return Ok(streams);
        }
        // Emby/Jellyfin `/Items?Ids={id}` without user scope can return HTTP 200 with
        // `{"Items": []}`; continue trying scoped `/Users/{uid}/Items/{id}` fallback.
        saw_empty_ok = true;
    }

    if saw_empty_ok {
        return Ok(Vec::new());
    }

    Err(MediaServerError::ServerError(format!(
        "Failed to get item details: HTTP {}",
        last_status.unwrap_or(reqwest::StatusCode::NOT_FOUND)
    )))
}

pub async fn download_audio_stream_common(
    client: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    item_id: &str,
    stream_index: Option<i32>,
    destination_path: &Path,
) -> Result<u64, MediaServerError> {
    let clean_id = validate_item_id(item_id)?;
    let clean_base = base_url.trim_end_matches('/');
    let url = format!("{clean_base}/Audio/{clean_id}/stream.mp3");
    let started_at = std::time::Instant::now();
    let download_file = destination_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    log::info!(
        "[MediaAudio] download_start item_id={clean_id} stream_index={stream_index:?} download_file={download_file}"
    );

    if let Some(parent) = destination_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
    {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| MediaServerError::Io(e.to_string()))?;
    }

    let retry_policy = sona_core::network::BackoffPolicy::new(
        Duration::from_millis(600),
        Duration::from_secs(6),
        2,
        sona_core::network::JitterMode::Equal,
    );
    let mut last_err = None;
    for attempt in 0..3 {
        log::info!(
            "[MediaAudio] download_attempt item_id={clean_id} download_file={download_file} attempt={}",
            attempt + 1
        );
        let part_path = destination_path.with_extension(format!("part_{}", uuid::Uuid::new_v4()));
        let mut part_guard = PartFileGuard::new(&part_path);
        let mut req = client
            .get(&url)
            .timeout(Duration::from_secs(600))
            .header("X-Emby-Token", api_key)
            .query(&[("api_key", api_key)]);

        let idx_str;
        if let Some(idx) = stream_index {
            idx_str = idx.to_string();
            req = req.query(&[("AudioStreamIndex", &idx_str)]);
        }

        let send_res = req.send().await;
        // If ProxyAwareHttpClient stopped a cross-origin 3xx redirect to prevent leaking
        // X-Emby-Token, follow the clean CDN URL once without custom media-server auth headers.
        let send_res = match send_res {
            Ok(resp) if is_redirect_status(resp.status()) => {
                let origin_url = reqwest::Url::parse(&url).ok();
                let target_url = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .and_then(|loc| {
                        origin_url
                            .as_ref()
                            .and_then(|o| o.join(loc).ok())
                            .or_else(|| reqwest::Url::parse(loc).ok())
                    });
                let Some(target) = target_url else {
                    return Err(MediaServerError::ServerError(format!(
                        "Audio download redirect HTTP {} missing valid Location header",
                        resp.status()
                    )));
                };
                if !matches!(target.scheme(), "http" | "https") {
                    return Err(MediaServerError::ServerError(format!(
                        "Unsupported redirect scheme during audio download: {}",
                        target.scheme()
                    )));
                }
                if let Some(origin) = origin_url.as_ref()
                    && is_same_host_https_downgrade(origin, &target)
                {
                    return Err(MediaServerError::ServerError(
                        "Refusing HTTPS to HTTP downgrade during audio download".to_string(),
                    ));
                }
                drop(resp);
                client
                    .get(target)
                    .timeout(Duration::from_secs(600))
                    .send()
                    .await
            }
            other => other,
        };

        match send_res {
            Ok(resp) => {
                let expected_bytes = resp.content_length();
                log::info!(
                    "[MediaAudio] download_response item_id={clean_id} download_file={download_file} status={} expected_bytes={expected_bytes:?}",
                    resp.status()
                );
                if resp.status() == reqwest::StatusCode::UNAUTHORIZED
                    || resp.status() == reqwest::StatusCode::FORBIDDEN
                {
                    return Err(MediaServerError::Unauthorized);
                }
                if resp.status().is_server_error()
                    || sona_core::network::is_retryable_http_status(resp.status().as_u16())
                {
                    let retry_after = parse_retry_after_header(resp.headers());
                    last_err = Some(MediaServerError::ServerError(format!(
                        "Audio download failed with server error: HTTP {}",
                        resp.status()
                    )));
                    if let Some(delay) = retry_policy.delay_with_retry_after(
                        attempt + 1,
                        retry_after,
                        Duration::from_secs(10),
                    ) {
                        tokio::time::sleep(delay).await;
                    }
                    continue;
                }
                if !resp.status().is_success() {
                    return Err(MediaServerError::ServerError(format!(
                        "Audio download failed: HTTP {}",
                        resp.status()
                    )));
                }
                if let Some(content_type) = resp
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.trim().to_ascii_lowercase())
                    && content_type.starts_with("video/")
                {
                    log::warn!(
                        "[MediaAudio] download_aborted_video_response item_id={clean_id} content_type={content_type} expected_bytes={expected_bytes:?}"
                    );
                    return Err(MediaServerError::ServerError(format!(
                        "Server returned a video stream ({content_type}) instead of audio. Enable FFmpeg in settings and use direct stream mode."
                    )));
                }

                let file = match tokio::fs::File::create(&part_path).await {
                    Ok(f) => f,
                    Err(e) => {
                        return Err(MediaServerError::Io(e.to_string()));
                    }
                };
                let mut file_opt = Some(file);

                let mut stream = resp.bytes_stream();
                let mut bytes_written: u64 = 0;

                while let Some(chunk_res) = stream.next().await {
                    match chunk_res {
                        Ok(chunk) => {
                            let write_res = if let Some(f) = file_opt.as_mut() {
                                f.write_all(&chunk).await
                            } else {
                                Ok(())
                            };
                            if let Err(e) = write_res {
                                drop(file_opt.take());
                                return Err(MediaServerError::Io(e.to_string()));
                            }
                            bytes_written += chunk.len() as u64;
                        }
                        Err(e) => {
                            log::warn!(
                                "[MediaAudio] download_interrupted item_id={clean_id} download_file={download_file} attempt={} bytes_received={bytes_written}",
                                attempt + 1
                            );
                            drop(file_opt.take());
                            last_err = Some(MediaServerError::Network(format!(
                                "Stream interrupted on attempt {attempt}: {}",
                                sona_core::network::sanitize_global_proxy_error_text(
                                    &e.without_url().to_string()
                                )
                            )));
                            break;
                        }
                    }
                }

                if let Some(mut file) = file_opt {
                    if let Err(e) = file.flush().await {
                        drop(file);
                        return Err(MediaServerError::Io(e.to_string()));
                    }
                    drop(file);

                    if bytes_written == 0 {
                        last_err = Some(MediaServerError::ServerError(
                            "Downloaded audio stream is empty (0 bytes)".into(),
                        ));
                    } else if let Err(e) = tokio::fs::rename(&part_path, destination_path).await {
                        return Err(MediaServerError::Io(e.to_string()));
                    } else {
                        part_guard.disarm();
                        log::info!(
                            "[MediaAudio] download_complete item_id={clean_id} download_file={download_file} bytes_received={bytes_written} expected_bytes={expected_bytes:?} elapsed_ms={}",
                            started_at.elapsed().as_millis()
                        );
                        return Ok(bytes_written);
                    }
                }
            }
            Err(e) => {
                log::warn!(
                    "[MediaAudio] download_request_failed item_id={clean_id} download_file={download_file} attempt={} timeout={} connect={}",
                    attempt + 1,
                    e.is_timeout(),
                    e.is_connect()
                );
                last_err = Some(MediaServerError::Network(format!(
                    "Download request failed on attempt {attempt}: {}",
                    sona_core::network::sanitize_global_proxy_error_text(
                        &e.without_url().to_string()
                    )
                )));
            }
        }

        if let Some(delay) = retry_policy.delay_for_attempt(attempt + 1) {
            tokio::time::sleep(delay).await;
        }
    }

    Err(last_err
        .unwrap_or_else(|| MediaServerError::Network("Download audio stream failed".into())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_server_sort_orders_map_to_item_queries() {
        use super::super::MediaSortOrder;
        assert_eq!(MediaSortOrder::default(), MediaSortOrder::AddedDesc);
        for (value, field, direction) in [
            ("added-desc", "DateCreated", "Descending"),
            ("added-asc", "DateCreated", "Ascending"),
            ("title-desc", "SortName", "Descending"),
            ("title-asc", "SortName", "Ascending"),
        ] {
            let order: MediaSortOrder = serde_json::from_value(serde_json::json!(value)).unwrap();
            assert_eq!(order.query(), [("SortBy", field), ("SortOrder", direction)]);
        }
    }

    #[test]
    fn media_items_preserve_optional_sort_and_group_fields() {
        let date = "2026-01-12T07:30:12.1234567Z";
        let items = parse_media_items(&[
            serde_json::json!({"Id": "1", "DateCreated": date, "SeriesId":"series", "SeasonId":"season", "PartCount": 3}),
            serde_json::json!({"Id": "2", "PartCount": 0}),
        ]);
        let result = serde_json::to_value(items).unwrap();
        assert_eq!(result[0]["dateCreated"], date);
        assert_eq!(result[0]["seriesId"], "series");
        assert_eq!(result[0]["seasonId"], "season");
        assert_eq!(result[0]["partCount"], 3);
        assert!(result[1].get("seriesId").is_none());
        assert!(result[1].get("seasonId").is_none());
        assert!(result[1].get("dateCreated").is_none());
        assert!(result[1].get("partCount").is_none());
    }

    #[tokio::test]
    async fn fetch_libraries_prefers_user_views_and_falls_back_to_media_folders() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://127.0.0.1:{}", addr.port());

        let server = tokio::spawn(async move {
            let mut reqs = Vec::new();
            for idx in 0..3 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 2048];
                let n = socket.read(&mut buf).await.unwrap();
                reqs.push(String::from_utf8_lossy(&buf[..n]).to_string());
                let resp = match idx {
                    0 => {
                        let body = r#"{"Items":[{"Id":"tv","Name":"TV","CollectionType":"tvshows"},{"Id":"mv","Name":"Movies","CollectionType":"movies"}]}"#;
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                            body.len()
                        )
                    }
                    1 => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string(),
                    _ => {
                        let body = r#"{"Items":[{"Id":"fb","Name":"Fallback"}]}"#;
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                            body.len()
                        )
                    }
                };
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
            reqs
        });

        let client = reqwest::Client::new();
        let libs = fetch_libraries_common(&client, &base_url, "tok", Some("admin1"), None)
            .await
            .unwrap();
        assert_eq!(libs.len(), 2);
        assert_eq!(libs[0].id, "tv");
        assert_eq!(libs[1].id, "mv");

        let fallback = fetch_libraries_common(&client, &base_url, "tok", Some("admin1"), None)
            .await
            .unwrap();
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].id, "fb");

        let reqs = server.await.unwrap();
        assert!(reqs[0].starts_with("GET /Users/admin1/Views?"));
        assert!(reqs[1].starts_with("GET /Users/admin1/Views?"));
        assert!(reqs[2].starts_with("GET /Library/MediaFolders?"));
    }

    #[tokio::test]
    async fn fetch_libraries_returns_empty_views_without_leaking_media_folders() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://127.0.0.1:{}", addr.port());

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 2048];
            let n = socket.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let body = r#"{"Items":[]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.shutdown().await;
            req
        });

        let client = reqwest::Client::new();
        let libs = fetch_libraries_common(&client, &base_url, "tok", Some("restricted"), None)
            .await
            .unwrap();
        assert!(libs.is_empty());
        let req = server.await.unwrap();
        assert!(req.starts_with("GET /Users/restricted/Views?"));
    }

    #[tokio::test]
    async fn fetch_items_uses_default_added_desc_and_includes_part_count() {
        use super::super::MediaSortOrder;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://127.0.0.1:{}", addr.port());

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 4096];
            let n = socket.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let body = r#"{"TotalRecordCount":1,"Items":[{"Id":"m1","Name":"Split Movie","Type":"Movie","PartCount":3}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.shutdown().await;
            req
        });

        let client = reqwest::Client::new();
        let res = fetch_items_common(
            &client,
            &base_url,
            "tok",
            Some("u1"),
            None,
            Some("lib1"),
            None,
            50,
            0,
            MediaSortOrder::default(),
        )
        .await
        .unwrap();
        let req = server.await.unwrap();
        assert!(req.starts_with("GET /Users/u1/Items?"));
        assert!(req.contains("PartCount"));
        assert!(req.contains("SortBy=DateCreated"));
        assert!(req.contains("SortOrder=Descending"));
        assert_eq!(res.items[0].part_count, Some(3));
    }

    #[tokio::test]
    async fn fetch_additional_parts_supports_items_object_and_array() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://127.0.0.1:{}", addr.port());

        let server = tokio::spawn(async move {
            let mut reqs = Vec::new();
            for idx in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 2048];
                let n = socket.read(&mut buf).await.unwrap();
                reqs.push(String::from_utf8_lossy(&buf[..n]).to_string());
                let body = if idx == 0 {
                    r#"{"Items":[{"Id":"p2","Name":"Movie Part 2","RunTimeTicks":100000000}]}"#
                } else {
                    r#"[{"Id":"p3","Name":"Movie Part 3"}]"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
            reqs
        });

        let client = reqwest::Client::new();
        let first =
            fetch_additional_parts_common(&client, &base_url, "tok", Some("u1"), None, "m1")
                .await
                .unwrap();
        let second = fetch_additional_parts_common(&client, &base_url, "tok", None, None, "m1")
            .await
            .unwrap();
        let reqs = server.await.unwrap();
        assert!(reqs[0].starts_with("GET /Videos/m1/AdditionalParts?"));
        assert!(reqs[0].contains("UserId=u1"));
        assert_eq!(first[0].id, "p2");
        assert_eq!(first[0].runtime_ticks, Some(100_000_000));
        assert_eq!(second[0].id, "p3");
    }

    #[test]
    fn test_normalize_server_url() {
        assert_eq!(
            normalize_server_url("http://localhost:8096/"),
            "http://localhost:8096"
        );
        assert_eq!(
            normalize_server_url("HTTP://localhost:8096/"),
            "http://localhost:8096"
        );
        assert_eq!(
            normalize_server_url("localhost:8096"),
            "http://localhost:8096"
        );
        assert_eq!(
            normalize_server_url("https://emby.example.com/emby/"),
            "https://emby.example.com/emby"
        );
        assert_eq!(normalize_server_url("http:"), "");
        assert_eq!(normalize_server_url("https:"), "");
        assert_eq!(normalize_server_url("http://"), "");
        assert_eq!(normalize_server_url("https://"), "");
    }

    #[test]
    fn test_is_chinese_language() {
        assert!(is_chinese_language(Some("zh"), None));
        assert!(is_chinese_language(Some("chi"), None));
        assert!(is_chinese_language(Some("zho"), None));
        assert!(is_chinese_language(Some("chs"), None));
        assert!(is_chinese_language(Some("cht"), None));
        assert!(is_chinese_language(Some("zhs"), None));
        assert!(is_chinese_language(Some("zht"), None));
        assert!(is_chinese_language(Some("chs-CN"), None));
        assert!(is_chinese_language(Some("zh-CN"), None));
        assert!(is_chinese_language(None, Some("Movie.chs.srt")));
        assert!(is_chinese_language(None, Some("[CHT] Sub")));
        assert!(is_chinese_language(None, Some("中文字幕")));
        assert!(is_chinese_language(Some("cmn-Hans"), None));
        assert!(is_chinese_language(Some("yue-HK"), None));
        assert!(language_matches(Some("cmn-Hans"), "zh-CN"));
        assert!(language_matches(Some("yue-HK"), "zh-CN"));
        assert!(!is_chinese_language(Some("en"), Some("English")));
        assert!(!is_chinese_language(Some("de"), Some("Deutsch (Matches)")));
        assert!(!is_chinese_language(Some("en"), Some("Yachts")));
        assert!(!is_chinese_language(None, Some("Yachts")));
        assert!(!is_chinese_language(None, Some("Architects")));
    }

    #[test]
    fn test_unique_duplicate_subtitle_index_ignores_non_chinese_substrings() {
        let streams = [
            SubtitleTrackCandidate {
                index: 1,
                stream_type: "Subtitle",
                language: Some("de"),
                display_title: Some("Deutsch (Matches)"),
                is_external: true,
                is_forced: false,
            },
            SubtitleTrackCandidate {
                index: 2,
                stream_type: "Subtitle",
                language: Some("en"),
                display_title: Some("Yachts"),
                is_external: true,
                is_forced: false,
            },
        ];

        assert_eq!(
            unique_duplicate_subtitle_index(streams, "zh-CN", false),
            None
        );
    }

    #[test]
    fn test_resolve_audio_stream_ordinal_skips_external_and_non_audio() {
        let mk = |index, stream_type: &str, is_external| MediaServerStreamInfo {
            index,
            stream_type: stream_type.to_string(),
            language: None,
            display_title: None,
            codec: None,
            is_external,
            is_forced: false,
            is_default: false,
        };
        let streams = vec![
            mk(0, "Video", false),
            mk(1, "Subtitle", true),
            mk(2, "Audio", false),
            mk(3, "Audio", true),
            mk(4, "Audio", false),
        ];
        assert_eq!(resolve_audio_stream_ordinal(&streams, Some(2)), Some(0));
        assert_eq!(resolve_audio_stream_ordinal(&streams, Some(4)), Some(1));
        assert_eq!(resolve_audio_stream_ordinal(&streams, Some(3)), None);
        assert_eq!(resolve_audio_stream_ordinal(&streams, None), None);
    }

    #[test]
    fn test_build_video_stream_url_matches_convention() {
        let url = build_video_stream_url(
            "http://192.168.1.10:8096/",
            "tok123",
            "item-42",
            None,
            Some(".mkv"),
            Some(2),
        )
        .unwrap();
        let parsed = reqwest::Url::parse(&url).unwrap();
        assert_eq!(parsed.path(), "/Videos/item-42/stream.mkv");
        let query: std::collections::HashMap<_, _> = parsed.query_pairs().collect();
        assert_eq!(query.get("api_key").map(|v| v.as_ref()), Some("tok123"));
        assert_eq!(query.get("Static").map(|v| v.as_ref()), Some("true"));
        assert_eq!(
            query.get("MediaSourceId").map(|v| v.as_ref()),
            Some("mediasource_item-42")
        );
        assert_eq!(query.get("AudioStreamIndex").map(|v| v.as_ref()), Some("2"));
    }

    #[tokio::test]
    #[ignore = "requires FFmpeg with lavfi and libmp3lame"]
    async fn ffmpeg_does_not_publish_truncated_audio() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.mkv");
        let dest = dir.path().join("output.mp3");
        let status = tokio::process::Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=450:duration=120:sample_rate=16000",
                "-c:a",
                "pcm_s16le",
            ])
            .arg(&source)
            .status()
            .await
            .unwrap();
        assert!(status.success());
        let extract = || {
            extract_audio_from_direct_url_cancellable(
                Path::new("ffmpeg"),
                source.to_str().unwrap(),
                "",
                Some(0),
                &dest,
                Some(120.0),
                None,
            )
        };
        assert!(extract().await.unwrap() > 0);
        std::fs::remove_file(&dest).unwrap();
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&source)
            .unwrap();
        file.set_len(file.metadata().unwrap().len() / 4).unwrap();
        drop(file);
        assert!(extract().await.is_err());
        assert!(!dest.exists());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn extraction_requires_audio_frames_and_rejects_silent_truncation() {
        let short = b"out_time_us=29985063\nprogress=end\n";
        assert!(validate_extracted_audio(short, "", Some(120.0)).is_err());
        assert!(validate_extracted_audio(short, "File ended prematurely", None).is_err());
        assert!(validate_extracted_audio(b"out_time_us=0\nprogress=end\n", "", None).is_err());
        assert!(validate_extracted_audio(short, "Stream ends prematurely at 1234", None).is_err());
        assert!(
            validate_extracted_audio(b"out_time_us=29985063\nprogress=continue\n", "", None)
                .is_err()
        );
        assert!(validate_extracted_audio(short, "", Some(30.0)).is_ok());
        assert!(validate_extracted_audio(short, "", None).is_ok());
    }

    #[tokio::test]
    async fn test_probe_direct_stream_redirect_cross_origin_and_same_origin() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        async fn spawn_one_shot_server(
            response: String,
        ) -> (String, tokio::task::JoinHandle<String>) {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let handle = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 2048];
                let n = socket.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.shutdown().await;
                req
            });
            (format!("http://127.0.0.1:{}", addr.port()), handle)
        }

        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(MEDIA_SERVER_USER_AGENT)
            .build()
            .unwrap();

        // 1. Cross-origin 302 (different port) -> Redirected with final_url
        let (cdn_base, _cdn_task) =
            spawn_one_shot_server("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_string()).await;
        let cdn_url = format!("{cdn_base}/file.mkv?sign=secret");
        let (origin_base, origin_task) = spawn_one_shot_server(format!(
            "HTTP/1.1 302 Found\r\nLocation: {cdn_url}\r\nContent-Length: 0\r\n\r\n"
        ))
        .await;
        let result = probe_direct_stream_redirect_with_client(
            &client,
            &format!("{origin_base}/Videos/1/stream.mkv?Static=true"),
            "my-secret-token",
        )
        .await;
        let req_text = origin_task.await.unwrap();
        assert!(req_text.to_ascii_lowercase().contains("range: bytes=0-0"));
        assert!(
            req_text
                .to_ascii_lowercase()
                .contains("x-emby-token: my-secret-token")
        );
        assert_eq!(
            result,
            DirectStreamProbeResult::Redirected {
                final_url: cdn_url,
                user_agent: MEDIA_SERVER_USER_AGENT.to_string(),
            }
        );

        // 2. Same-origin 206 -> DirectSameOrigin
        let (same_base, _same_task) = spawn_one_shot_server(
            "HTTP/1.1 206 Partial Content\r\nContent-Length: 1\r\n\r\nx".to_string(),
        )
        .await;
        let same_url = format!("{same_base}/Videos/1/stream.mkv?Static=true");
        let same_result = probe_direct_stream_redirect_with_client(&client, &same_url, "tok").await;
        assert_eq!(
            same_result,
            DirectStreamProbeResult::DirectSameOrigin {
                final_url: same_url
            }
        );

        // 3. 304 Not Modified -> Unavailable (not treated as missing-Location redirect)
        let (nm_base, _nm_task) = spawn_one_shot_server(
            "HTTP/1.1 304 Not Modified\r\nContent-Length: 0\r\n\r\n".to_string(),
        )
        .await;
        let nm_res = probe_direct_stream_redirect_with_client(
            &client,
            &format!("{nm_base}/Videos/1/stream.mkv?Static=true"),
            "tok",
        )
        .await;
        assert!(matches!(
            nm_res,
            DirectStreamProbeResult::Unavailable { reason } if reason.contains("304")
        ));

        for (status, expected_missing) in [("404 Not Found", true), ("403 Forbidden", false)] {
            let (base, _) =
                spawn_one_shot_server(format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n"))
                    .await;
            let result = probe_direct_stream_redirect_with_client(
                &client,
                &format!("{base}/Videos/1/stream.mkv"),
                "tok",
            )
            .await;
            if expected_missing {
                assert_eq!(result, DirectStreamProbeResult::NotFound);
            } else {
                assert!(matches!(result, DirectStreamProbeResult::Rejected { .. }));
            }
        }

        // 4. Relative same-origin redirect -> cross-origin 302
        let (cdn2_base, _cdn2_task) =
            spawn_one_shot_server("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_string()).await;
        let cdn2_url = format!("{cdn2_base}/final.mkv");
        let hop_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let hop_addr = hop_listener.local_addr().unwrap();
        let hop_base = format!("http://127.0.0.1:{}", hop_addr.port());
        let cdn2_clone = cdn2_url.clone();
        let _hop_task = tokio::spawn(async move {
            for idx in 0..2 {
                let (mut socket, _) = hop_listener.accept().await.unwrap();
                let mut buf = vec![0u8; 2048];
                let _ = socket.read(&mut buf).await;
                let resp = if idx == 0 {
                    "HTTP/1.1 302 Found\r\nLocation: /emby/Videos/1/stream.mkv\r\nContent-Length: 0\r\n\r\n".to_string()
                } else {
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: {cdn2_clone}\r\nContent-Length: 0\r\n\r\n"
                    )
                };
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });
        let hop_res = probe_direct_stream_redirect_with_client(
            &client,
            &format!("{hop_base}/Videos/1/stream.mkv"),
            "tok",
        )
        .await;
        assert_eq!(
            hop_res,
            DirectStreamProbeResult::Redirected {
                final_url: cdn2_url,
                user_agent: MEDIA_SERVER_USER_AGENT.to_string(),
            }
        );

        // 5. Same-host HTTPS -> HTTP downgrade helper
        let origin_https = reqwest::Url::parse("https://emby.example.com/Videos/1").unwrap();
        let target_http = reqwest::Url::parse("http://emby.example.com/Videos/1").unwrap();
        assert!(is_same_host_https_downgrade(&origin_https, &target_http));
    }

    #[tokio::test]
    async fn test_fetch_item_streams_common_uses_items_ids_query_and_handles_emby_404() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://127.0.0.1:{}", addr.port());

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 2048];
            let n = socket.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let body = r#"{"Items":[{"Id":"131121","MediaStreams":[{"Index":0,"Type":"Video"},{"Index":1,"Type":"Audio","Language":"eng"}]}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.shutdown().await;
            req
        });

        let client = reqwest::Client::new();
        let streams =
            fetch_item_streams_common(&client, &base_url, "tok", "131121", Some("user1"), None)
                .await
                .unwrap();
        let req_text = server.await.unwrap();
        assert!(req_text.starts_with("GET /Items?Ids=131121&Fields=MediaStreams"));
        assert_eq!(streams.len(), 2);
        assert_eq!(resolve_audio_stream_ordinal(&streams, Some(1)), Some(0));
    }

    #[tokio::test]
    async fn test_probe_retries_transient_503_and_returns_transient_failure_when_exhausted() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let fast_policy = sona_core::network::BackoffPolicy::new(
            Duration::from_millis(5),
            Duration::from_millis(20),
            2,
            sona_core::network::JitterMode::None,
        );
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();

        // 1. Transient 503 followed by 302 cross-origin redirect -> recovers cleanly!
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://127.0.0.1:{}", addr.port());
        let cdn_url = "https://cdn.example.com/recovered.mkv".to_string();
        let cdn_clone = cdn_url.clone();
        let _server = tokio::spawn(async move {
            for attempt in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 2048];
                let _ = socket.read(&mut buf).await;
                let resp = if attempt == 0 {
                    "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n".to_string()
                } else {
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: {cdn_clone}\r\nContent-Length: 0\r\n\r\n"
                    )
                };
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        let recovered = probe_direct_stream_redirect_with_policy(
            &client,
            &format!("{base}/Videos/1/stream.mkv?Static=true"),
            "tok",
            fast_policy,
        )
        .await;
        assert_eq!(
            recovered,
            DirectStreamProbeResult::Redirected {
                final_url: cdn_url,
                user_agent: MEDIA_SERVER_USER_AGENT.to_string(),
            }
        );

        // 2. Persistent 503 -> TransientFailure (NOT Unavailable, so Auto mode won't download 9GB!)
        let fail_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let fail_addr = fail_listener.local_addr().unwrap();
        let fail_base = format!("http://127.0.0.1:{}", fail_addr.port());
        let _fail_server = tokio::spawn(async move {
            for _ in 0..3 {
                let (mut socket, _) = fail_listener.accept().await.unwrap();
                let mut buf = vec![0u8; 2048];
                let _ = socket.read(&mut buf).await;
                let _ = socket
                    .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n")
                    .await;
                let _ = socket.shutdown().await;
            }
        });

        let exhausted = probe_direct_stream_redirect_with_policy(
            &client,
            &format!("{fail_base}/Videos/1/stream.mkv?Static=true"),
            "tok",
            fast_policy,
        )
        .await;
        assert!(matches!(
            exhausted,
            DirectStreamProbeResult::TransientFailure { reason } if reason.contains("503")
        ));
    }

    #[tokio::test]
    async fn test_probe_cancels_immediately_during_backoff_sleep() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://127.0.0.1:{}", addr.port());
        let _server = tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = vec![0u8; 2048];
                let _ = socket.read(&mut buf).await;
                let _ = socket
                    .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n")
                    .await;
                let _ = socket.shutdown().await;
            }
        });

        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let long_backoff = sona_core::network::BackoffPolicy::new(
            Duration::from_secs(30),
            Duration::from_secs(30),
            3,
            sona_core::network::JitterMode::None,
        );
        let (tx, rx) = tokio::sync::watch::channel(false);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            let _ = tx.send(true);
        });

        let started = std::time::Instant::now();
        let result = probe_direct_stream_redirect_with_policy_cancellable(
            &client,
            &format!("{base}/Videos/1/stream.mkv?Static=true"),
            "tok",
            long_backoff,
            Some(rx),
        )
        .await;
        assert_eq!(result, DirectStreamProbeResult::Cancelled);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "cancel should interrupt 30s backoff immediately, took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn test_build_video_stream_url_sanitizes_container_and_normalizes_base() {
        let ok = build_video_stream_url(
            "emby.local:8096",
            "tok",
            "123",
            None,
            Some("mov,mp4,m4a"),
            Some(1),
        )
        .expect("should normalize scheme-less base and take first container");
        assert!(ok.starts_with("http://emby.local:8096/Videos/123/stream.mov?"));

        let err = build_video_stream_url(
            "https://emby.local",
            "tok",
            "123",
            None,
            Some("mkv/../../System/Info"),
            None,
        );
        assert!(err.is_err(), "path traversal in container must be rejected");
    }

    #[tokio::test]
    async fn test_fetch_item_streams_common_falls_back_on_empty_200_items() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://127.0.0.1:{}", addr.port());

        let server = tokio::spawn(async move {
            let mut reqs = Vec::new();
            for idx in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 2048];
                let n = socket.read(&mut buf).await.unwrap();
                reqs.push(String::from_utf8_lossy(&buf[..n]).to_string());
                let body = if idx == 0 {
                    r#"{"Items":[]}"#
                } else {
                    r#"{"Id":"131121","MediaStreams":[{"Index":2,"Type":"Audio"},{"Index":1,"Type":"Audio"}]}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
            reqs
        });

        let client = reqwest::Client::new();
        let streams =
            fetch_item_streams_common(&client, &base_url, "tok", "131121", Some("user1"), None)
                .await
                .unwrap();
        let reqs = server.await.unwrap();
        assert!(reqs[0].starts_with("GET /Items?Ids=131121"));
        assert!(reqs[1].starts_with("GET /Users/user1/Items/131121"));
        assert_eq!(resolve_audio_stream_ordinal(&streams, Some(1)), Some(0));
        assert_eq!(resolve_audio_stream_ordinal(&streams, Some(2)), Some(1));
    }

    #[tokio::test]
    async fn test_fetch_libraries_invalid_json_returns_server_error() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://127.0.0.1:{}", addr.port());

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 2048];
            let _ = socket.read(&mut buf).await;
            let body = "{not-valid-json";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.shutdown().await;
        });

        let client = reqwest::Client::new();
        let err = fetch_libraries_common(&client, &base_url, "tok", Some("user1"), None)
            .await
            .unwrap_err();
        assert!(matches!(err, MediaServerError::ServerError(_)));
        let _ = server.await;
    }

    #[test]
    fn test_validate_item_id_rejects_traversal_and_special_chars() {
        assert_eq!(validate_item_id(" abc_123-XYZ ").unwrap(), "abc_123-XYZ");
        assert!(validate_item_id("").is_err());
        assert!(validate_item_id("../System/Info").is_err());
        assert!(validate_item_id("123?api_key=x").is_err());
        assert!(validate_item_id("123/AdditionalParts").is_err());
    }

    #[tokio::test]
    async fn test_fetch_items_common_does_not_fallback_on_500() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://127.0.0.1:{}", addr.port());
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = Arc::clone(&hits);

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 2048];
            let _ = socket.read(&mut buf).await;
            hits_clone.fetch_add(1, Ordering::SeqCst);
            let resp = "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n";
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.shutdown().await;
        });

        let client = reqwest::Client::new();
        let err = fetch_items_common(
            &client,
            &base_url,
            "tok",
            Some("user1"),
            None,
            None,
            None,
            50,
            0,
            MediaSortOrder::AddedDesc,
        )
        .await
        .unwrap_err();
        assert!(matches!(err, MediaServerError::ServerError(msg) if msg.contains("500")));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        let _ = server.await;
    }
}
