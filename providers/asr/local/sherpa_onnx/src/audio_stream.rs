use sona_core::audio::wav::BackgroundWavWriter;
use sona_core::ports::asr::{
    AsrPortError, AsrPortErrorKind, pcm_s16le_bytes_to_f32_into, resolve_ffmpeg_path,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tokio::io::AsyncReadExt;

pub struct AudioStreamSourceConfig<'a> {
    pub url: &'a str,
    pub target_sample_rate: u32,
    pub ffmpeg_enabled: bool,
    pub custom_ffmpeg_path: Option<&'a Path>,
    pub save_to_path: Option<PathBuf>,
    pub audio_stream_index: Option<u32>,
    pub user_agent: Option<&'a str>,
    pub start_offset_seconds: Option<f64>,
}

const MAX_IN_MEMORY_STREAM_BYTES: usize = 100 * 1024 * 1024;

/// FFmpeg and HTTP errors may echo authenticated input URLs. Redact before truncating.
pub(crate) fn sanitize_stream_diagnostic(message: &str) -> String {
    sona_core::runtime::logging::sanitize_log_text(message)
        .chars()
        .take(1024)
        .collect()
}

pub enum AudioStreamReader {
    Ffmpeg {
        child: Box<tokio::process::Child>,
        stdout: tokio::io::BufReader<tokio::process::ChildStdout>,
        stderr_task: Option<tokio::task::JoinHandle<String>>,
        cached_stderr: Option<String>,
        sample_rate: u32,
        wav_writer: Option<BackgroundWavWriter>,
        wav_skip_samples: usize,
        carryover_byte: Option<u8>,
        audio_mapping: String,
        detected_duration_ms: Arc<AtomicU64>,
        fatal_transport_error_count: Arc<AtomicU64>,
        last_seen_transport_error_count: u64,
        cleared_transport_error_count: u64,
        clean_samples_since_transport_error: usize,
        expired_link_error: Arc<AtomicBool>,
    },
    InMemory {
        samples: Vec<f32>,
        position: usize,
        sample_rate: u32,
        wav_writer: Option<BackgroundWavWriter>,
        wav_skip_samples: usize,
    },
}

/// Returns true if an FFmpeg stderr line indicates a mid-stream network/TLS/IO disconnect
/// that can cause FFmpeg to exit prematurely with status 0 after exhausting reconnects.
pub(crate) fn is_ffmpeg_fatal_transport_error(line: &str) -> bool {
    let lower = line.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    lower.contains("error in the pull function")
        || lower.contains("io error:")
        || lower.contains("error number -138")
        || lower.contains("session has been invalidated")
        || lower.contains("will reconnect at")
        || lower.contains("connection reset")
        || lower.contains("connection timed out")
        || lower.contains("operation timed out")
        || lower.contains("broken pipe")
        || lower.contains("server returned 4")
        || lower.contains("server returned 5")
        || lower.contains("http error 4")
        || lower.contains("http error 5")
        || (lower.contains("[tls @") && lower.contains("error"))
        || (lower.contains("[https @") && (lower.contains("error") || lower.contains("failed")))
        || (lower.contains("[http @") && (lower.contains("error") || lower.contains("failed")))
}

/// Returns true if FFmpeg stderr indicates an expired or rejected signed URL (HTTP 401/403/410
/// or invalidated TLS session on a signed CDN link) where re-resolving a fresh URL is preferable
/// to retrying the same URL.
pub(crate) fn is_ffmpeg_expired_link_error(line: &str) -> bool {
    let lower = line.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    lower.contains("server returned 403")
        || lower.contains("server returned 401")
        || lower.contains("server returned 410")
        || lower.contains("http error 403")
        || lower.contains("http error 401")
        || lower.contains("http error 410")
        || lower.contains("403 forbidden")
        || lower.contains("401 unauthorized")
        || lower.contains("410 gone")
}

/// Returns true if FFmpeg stderr indicates a permanent startup/configuration error
/// (missing resource, invalid audio map, or corrupt/unsupported container) that should not
/// be retried on the same URL.
pub(crate) fn is_ffmpeg_permanent_startup_error(detail: &str) -> bool {
    let lower = detail.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    lower.contains("server returned 404")
        || lower.contains("http error 404")
        || lower.contains("404 not found")
        || lower.contains("matches no streams")
        || lower.contains("does not contain any stream")
        || lower.contains("invalid data found when processing input")
        || lower.contains("moov atom not found")
        || lower.contains("no such file or directory")
        || lower.contains("protocol not found")
}

/// Parses FFmpeg `Duration: HH:MM:SS.xx` metadata lines into seconds.
/// Returns `None` for `Duration: N/A` or lines without a valid positive duration.
pub(crate) fn parse_ffmpeg_duration_seconds(line: &str) -> Option<f64> {
    let idx = line.find("Duration:")?;
    let after = line[idx + "Duration:".len()..].trim_start();
    let token = after.split(',').next()?.trim();
    if token.is_empty() || token.eq_ignore_ascii_case("N/A") {
        return None;
    }
    let mut parts = token.split(':');
    let hours: f64 = parts.next()?.trim().parse().ok()?;
    let minutes: f64 = parts.next()?.trim().parse().ok()?;
    let seconds: f64 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some()
        || !hours.is_finite()
        || !minutes.is_finite()
        || !seconds.is_finite()
        || hours < 0.0
        || minutes < 0.0
        || seconds < 0.0
    {
        return None;
    }
    let total = hours * 3600.0 + minutes * 60.0 + seconds;
    (total > 0.0 && total.is_finite()).then_some(total)
}

/// Returns true if an FFmpeg `-loglevel info -nostats` stderr line represents a real
/// warning or error rather than normal startup banner or stream metadata.
pub(crate) fn is_ffmpeg_diagnostic_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    // Skip standard startup banner, build configuration, and stream metadata summaries.
    if lower.starts_with("ffmpeg version ")
        || lower.starts_with("built with ")
        || lower.starts_with("configuration:")
        || lower.starts_with("libav")
        || lower.starts_with("libsw")
        || lower.starts_with("libpostproc")
        || lower.starts_with("input #")
        || lower.starts_with("output #")
        || lower.starts_with("metadata:")
        || lower.starts_with("duration:")
        || lower.starts_with("stream #")
        || lower.starts_with("stream mapping:")
        || lower.starts_with("press [q]")
        || lower.starts_with("chapter #")
        || lower.starts_with("program ")
        || lower.starts_with("size=")
        || lower.starts_with("[out#")
        || lower.starts_with("[in#")
        || lower.starts_with("video:")
    {
        return false;
    }
    // Keep explicit error/warning lines or unrecognized diagnostic lines.
    lower.contains("error")
        || lower.contains("failed")
        || lower.contains("invalid")
        || lower.contains("denied")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("warning")
        || lower.contains("refused")
        || lower.contains("not found")
        || lower.contains("403")
        || lower.contains("404")
        || lower.contains("401")
        || lower.contains("500")
        || lower.contains("502")
        || lower.contains("503")
        || lower.contains("eof")
        || lower.contains("reconnect")
        || lower.contains("corrupt")
}

impl Drop for AudioStreamReader {
    fn drop(&mut self) {
        match self {
            AudioStreamReader::Ffmpeg {
                child,
                wav_writer,
                stderr_task,
                ..
            } => {
                let _ = child.start_kill();
                if let Some(writer) = wav_writer.take() {
                    drop(writer);
                }
                if let Some(task) = stderr_task.take() {
                    task.abort();
                }
            }
            AudioStreamReader::InMemory { wav_writer, .. } => {
                if let Some(writer) = wav_writer.take() {
                    drop(writer);
                }
            }
        }
    }
}

pub(crate) fn configure_ffmpeg_input_args_with_options(
    command: &mut tokio::process::Command,
    url: &str,
    user_agent: Option<&str>,
) {
    let trimmed_url = url.trim();
    let is_http = trimmed_url
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
        || trimmed_url
            .get(..8)
            .is_some_and(|s| s.eq_ignore_ascii_case("https://"));
    if is_http {
        if let Some(ua) = user_agent.map(str::trim).filter(|s| !s.is_empty()) {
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
            .arg("10");
    }
    let is_rtsp = trimmed_url
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("rtsp://"));
    if is_rtsp {
        command
            .arg("-rtsp_transport")
            .arg("tcp")
            .arg("-timeout")
            .arg("15000000");
    }
    if is_http
        || trimmed_url
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("rtmp://"))
        || is_rtsp
    {
        command.arg("-rw_timeout").arg("15000000");
    }
}

#[cfg(test)]
pub(crate) fn configure_ffmpeg_input_args(command: &mut tokio::process::Command, url: &str) {
    configure_ffmpeg_input_args_with_options(command, url, None);
}

pub(crate) fn configure_ffmpeg_audio_map_args(
    command: &mut tokio::process::Command,
    audio_stream_index: Option<u32>,
) -> String {
    if let Some(idx) = audio_stream_index {
        let map = format!("0:a:{idx}");
        command.arg("-map").arg(&map);
        map
    } else {
        "default".to_string()
    }
}

pub fn is_video_or_playlist_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let path = lower
        .split('?')
        .next()
        .unwrap_or(&lower)
        .split('#')
        .next()
        .unwrap_or(&lower);
    path.ends_with(".m3u8")
        || path.ends_with(".mp4")
        || path.ends_with(".mkv")
        || path.ends_with(".avi")
        || path.ends_with(".mov")
        || path.ends_with(".flv")
        || path.ends_with(".webm")
        || path.ends_with(".ts")
}

fn create_wav_writer(path: &Path, sample_rate: u32) -> Result<BackgroundWavWriter, AsrPortError> {
    BackgroundWavWriter::streaming(path.to_path_buf(), sample_rate)
        .map_err(|error| AsrPortError::new(AsrPortErrorKind::FileSystem, error.to_string()))
}

impl AudioStreamReader {
    /// Returns the total media duration in seconds if known from FFmpeg header metadata
    /// or from an in-memory decoded audio buffer.
    pub fn detected_duration_seconds(&self) -> Option<f64> {
        match self {
            Self::Ffmpeg {
                detected_duration_ms,
                ..
            } => {
                let ms = detected_duration_ms.load(Ordering::Relaxed);
                (ms > 0).then_some(ms as f64 / 1000.0)
            }
            Self::InMemory {
                samples,
                sample_rate,
                ..
            } => {
                if *sample_rate == 0 || samples.is_empty() {
                    None
                } else {
                    Some(samples.len() as f64 / *sample_rate as f64)
                }
            }
        }
    }

    /// Returns true if FFmpeg stderr observed a fatal network/TLS/IO transport interruption
    /// that has not been superseded by >=15s of clean recovered audio.
    pub fn has_fatal_transport_error(&self) -> bool {
        match self {
            Self::Ffmpeg {
                fatal_transport_error_count,
                cleared_transport_error_count,
                ..
            } => {
                fatal_transport_error_count.load(Ordering::Acquire) > *cleared_transport_error_count
            }
            Self::InMemory { .. } => false,
        }
    }

    /// Returns true if FFmpeg stderr observed an expired/rejected URL error (HTTP 401/403/410).
    pub fn has_expired_link_error(&self) -> bool {
        match self {
            Self::Ffmpeg {
                expired_link_error, ..
            } => expired_link_error.load(Ordering::Acquire),
            Self::InMemory { .. } => false,
        }
    }

    /// Detaches the retained WAV writer so a resumed reader can keep appending to the same file.
    pub fn take_wav_writer(&mut self) -> Option<BackgroundWavWriter> {
        match self {
            Self::Ffmpeg { wav_writer, .. } | Self::InMemory { wav_writer, .. } => {
                wav_writer.take()
            }
        }
    }

    /// Attaches an existing retained WAV writer onto a resumed stream reader, skipping
    /// `skip_samples` leading overlap samples so resumed reads do not duplicate WAV audio.
    pub fn attach_wav_writer(&mut self, writer: BackgroundWavWriter, skip_samples: usize) {
        match self {
            Self::Ffmpeg {
                wav_writer,
                wav_skip_samples,
                ..
            }
            | Self::InMemory {
                wav_writer,
                wav_skip_samples,
                ..
            } => {
                *wav_writer = Some(writer);
                *wav_skip_samples = skip_samples;
            }
        }
    }

    /// Reports EOF/process diagnostics before `finish` discards stderr, preserving the
    /// collected diagnostic text for `take_stderr_output`.
    pub async fn log_end_state(&mut self, diagnostic_id: &str) {
        match self {
            Self::Ffmpeg {
                child,
                stderr_task,
                cached_stderr,
                audio_mapping,
                ..
            } => {
                let status = match child.try_wait() {
                    Ok(Some(status)) => status.to_string(),
                    Ok(None) => "still_running".to_string(),
                    Err(_) => "wait_failed".to_string(),
                };
                log::info!(
                    "[BatchStream] decoder_end instance_id={diagnostic_id} decoder=ffmpeg status={status} audio_mapping={audio_mapping}"
                );
                if let Some(mut task) = stderr_task.take() {
                    match tokio::time::timeout(std::time::Duration::from_millis(500), &mut task)
                        .await
                    {
                        Ok(Ok(stderr)) if !stderr.trim().is_empty() => {
                            let trimmed = stderr.trim().to_string();
                            log::warn!(
                                "[BatchStream] decoder_stderr instance_id={diagnostic_id} detail={}",
                                sanitize_stream_diagnostic(&trimmed)
                            );
                            *cached_stderr = Some(trimmed);
                        }
                        Err(_) => {
                            task.abort();
                            log::warn!(
                                "[BatchStream] decoder_stderr instance_id={diagnostic_id} status=collection_timeout"
                            );
                        }
                        Ok(Err(_)) => {
                            log::warn!(
                                "[BatchStream] decoder_stderr instance_id={diagnostic_id} status=collection_failed"
                            );
                        }
                        _ => {}
                    }
                }
            }
            Self::InMemory {
                samples, position, ..
            } => {
                log::info!(
                    "[BatchStream] decoder_end instance_id={diagnostic_id} decoder=builtin samples={} consumed_samples={position}",
                    samples.len()
                );
            }
        }
    }

    pub async fn open(config: AudioStreamSourceConfig<'_>) -> Result<Self, AsrPortError> {
        let sample_rate = config.target_sample_rate;
        let wav_writer = if let Some(save_path) = &config.save_to_path {
            create_wav_writer(save_path, sample_rate)
                .inspect_err(|error| log::error!("Failed to start retained stream writer: {error}"))
                .ok()
        } else {
            None
        };

        if config.ffmpeg_enabled {
            let ffmpeg_path = resolve_ffmpeg_path(config.custom_ffmpeg_path).map_err(|e| {
                AsrPortError::new(
                    AsrPortErrorKind::InvalidRequest,
                    format!("FFmpeg is required for streaming but could not be resolved: {e}"),
                )
            })?;

            let mut command = tokio::process::Command::new(&ffmpeg_path);
            command.kill_on_drop(true);
            #[cfg(target_os = "windows")]
            {
                #[allow(unused_imports)]
                use std::os::windows::process::CommandExt;
                command.creation_flags(0x0800_0000);
            }

            command.stdin(std::process::Stdio::null());
            command.arg("-nostdin");
            command.arg("-loglevel").arg("info").arg("-nostats");
            let trimmed_url = config.url.trim();
            configure_ffmpeg_input_args_with_options(&mut command, trimmed_url, config.user_agent);
            if let Some(offset_s) = config
                .start_offset_seconds
                .filter(|v| v.is_finite() && *v > 0.0)
            {
                command.arg("-ss").arg(format!("{offset_s:.3}"));
            }
            command.arg("-i").arg(trimmed_url).arg("-vn");
            let audio_mapping =
                configure_ffmpeg_audio_map_args(&mut command, config.audio_stream_index);
            command
                .arg("-f")
                .arg("s16le")
                .arg("-acodec")
                .arg("pcm_s16le")
                .arg("-ar")
                .arg(sample_rate.to_string())
                .arg("-ac")
                .arg("1")
                .arg("-")
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());

            let mut child = command.spawn().map_err(|e| {
                AsrPortError::new(
                    AsrPortErrorKind::FileSystem,
                    format!("Failed to spawn ffmpeg stream process: {e}"),
                )
            })?;

            let stdout = child.stdout.take().ok_or_else(|| {
                AsrPortError::runtime("Failed to open child process stdout for ffmpeg stream")
            })?;

            let detected_duration_ms = Arc::new(AtomicU64::new(0));
            let duration_sink = Arc::clone(&detected_duration_ms);
            let fatal_transport_error_count = Arc::new(AtomicU64::new(0));
            let transport_err_count_sink = Arc::clone(&fatal_transport_error_count);
            let expired_link_error = Arc::new(AtomicBool::new(false));
            let expired_err_sink = Arc::clone(&expired_link_error);
            let stderr_task = child.stderr.take().map(|mut stderr| {
                tokio::spawn(async move {
                    use tokio::io::AsyncReadExt;
                    let mut buffer = [0u8; 4096];
                    let mut line_pending = String::new();
                    let mut diagnostic_collected = String::new();
                    const MAX_STDERR_BYTES: usize = 64 * 1024;
                    const MAX_PENDING_LINE_BYTES: usize = 16 * 1024;
                    let mut process_line = |line: &str| {
                        if duration_sink.load(Ordering::Relaxed) == 0
                            && let Some(secs) = parse_ffmpeg_duration_seconds(line)
                        {
                            let ms = (secs * 1000.0).round().max(1.0) as u64;
                            duration_sink.store(ms, Ordering::Relaxed);
                        }
                        if is_ffmpeg_fatal_transport_error(line) {
                            transport_err_count_sink.fetch_add(1, Ordering::Release);
                        }
                        if is_ffmpeg_expired_link_error(line) {
                            expired_err_sink.store(true, Ordering::Release);
                        }
                        if is_ffmpeg_diagnostic_line(line) {
                            if !diagnostic_collected.is_empty() {
                                diagnostic_collected.push('\n');
                            }
                            diagnostic_collected.push_str(line.trim());
                            if diagnostic_collected.len() > MAX_STDERR_BYTES {
                                let excess = diagnostic_collected.len() - MAX_STDERR_BYTES;
                                let mut cut = excess;
                                while cut < diagnostic_collected.len()
                                    && !diagnostic_collected.is_char_boundary(cut)
                                {
                                    cut += 1;
                                }
                                diagnostic_collected.drain(0..cut);
                            }
                        }
                    };
                    while let Ok(n) = stderr.read(&mut buffer).await {
                        if n == 0 {
                            break;
                        }
                        line_pending.push_str(&String::from_utf8_lossy(&buffer[..n]));
                        while let Some(pos) = line_pending.find(['\n', '\r']) {
                            let line = line_pending[..pos].to_string();
                            line_pending.drain(0..=pos);
                            process_line(&line);
                        }
                        if line_pending.len() > MAX_PENDING_LINE_BYTES {
                            let line = std::mem::take(&mut line_pending);
                            process_line(&line);
                        }
                    }
                    if !line_pending.trim().is_empty() {
                        process_line(&line_pending);
                    }
                    diagnostic_collected
                })
            });

            Ok(AudioStreamReader::Ffmpeg {
                child: Box::new(child),
                stdout: tokio::io::BufReader::new(stdout),
                stderr_task,
                cached_stderr: None,
                sample_rate: sample_rate.max(1),
                wav_writer,
                wav_skip_samples: 0,
                carryover_byte: None,
                audio_mapping,
                detected_duration_ms,
                fatal_transport_error_count,
                last_seen_transport_error_count: 0,
                cleared_transport_error_count: 0,
                clean_samples_since_transport_error: 0,
                expired_link_error,
            })
        } else {
            let trimmed_url = config.url.trim();
            let is_http = trimmed_url
                .get(..7)
                .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
                || trimmed_url
                    .get(..8)
                    .is_some_and(|s| s.eq_ignore_ascii_case("https://"));
            if !is_http {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::InvalidRequest,
                    format!(
                        "RTSP and RTMP streams require FFmpeg. Please enable FFmpeg in settings: {}",
                        sona_core::runtime::logging::redacted_endpoint(trimmed_url)
                    ),
                ));
            }
            if is_video_or_playlist_url(trimmed_url) {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::InvalidRequest,
                    "Video stream or HLS playlist requires FFmpeg. Please enable FFmpeg in settings.",
                ));
            }

            let client = cached_stream_http_client()?;

            let mut request = client.get(trimmed_url);
            if let Some(ua) = config.user_agent.map(str::trim).filter(|s| !s.is_empty()) {
                request = request.header(reqwest::header::USER_AGENT, ua);
            }
            let mut response = request.send().await.map_err(|e| {
                AsrPortError::new(
                    AsrPortErrorKind::InvalidRequest,
                    format!(
                        "Failed to fetch stream URL {}: {}",
                        sona_core::runtime::logging::redacted_endpoint(trimmed_url),
                        sanitize_stream_diagnostic(
                            &sona_core::network::sanitize_global_proxy_error_text(
                                &e.without_url().to_string()
                            )
                        )
                    ),
                )
            })?;
            if !response.status().is_success() {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::InvalidRequest,
                    format!(
                        "Stream URL returned non-success status {}: {}",
                        response.status(),
                        sona_core::runtime::logging::redacted_endpoint(config.url)
                    ),
                ));
            }

            if let Some(content_length) = response.content_length()
                && content_length > MAX_IN_MEMORY_STREAM_BYTES as u64
            {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::InvalidRequest,
                    format!(
                        "Stream content length ({content_length} bytes) exceeds maximum allowed in-memory limit ({MAX_IN_MEMORY_STREAM_BYTES} bytes)"
                    ),
                ));
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|e| AsrPortError::runtime(format!("Failed to read stream chunk: {e}")))?
            {
                if bytes.len() + chunk.len() > MAX_IN_MEMORY_STREAM_BYTES {
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::InvalidRequest,
                        format!(
                            "Stream size exceeds maximum allowed in-memory limit ({MAX_IN_MEMORY_STREAM_BYTES} bytes)"
                        ),
                    ));
                }
                bytes.extend_from_slice(&chunk);
            }

            let hint_ext = config
                .url
                .split('?')
                .next()
                .and_then(|p| p.split('#').next())
                .and_then(|p| p.rsplit('/').next())
                .and_then(|filename| filename.rsplit_once('.'))
                .map(|(_, ext)| ext.to_string());
            let decoded_samples = tokio::task::spawn_blocking(move || {
                sona_core::audio::decode_audio_bytes(bytes, hint_ext.as_deref(), sample_rate)
            })
            .await
            .map_err(|e| AsrPortError::runtime(format!("Audio decode task join error: {e}")))?
            .map_err(|e| {
                AsrPortError::new(
                    AsrPortErrorKind::InvalidRequest,
                    format!("Failed to decode audio stream: {e}"),
                )
            })?;

            let start_sample_offset = config
                .start_offset_seconds
                .filter(|v| v.is_finite() && *v > 0.0)
                .map(|s| ((s * sample_rate as f64).round() as usize).min(decoded_samples.len()))
                .unwrap_or(0);

            Ok(AudioStreamReader::InMemory {
                samples: decoded_samples,
                position: start_sample_offset,
                sample_rate,
                wav_writer,
                wav_skip_samples: 0,
            })
        }
    }

    pub async fn next_samples(
        &mut self,
        chunk_size: usize,
    ) -> Result<Option<Vec<f32>>, AsrPortError> {
        let mut samples = Vec::new();
        let present = self
            .next_samples_into(chunk_size, &mut Vec::new(), &mut samples)
            .await?;
        Ok(present.then_some(samples))
    }

    pub(crate) async fn next_samples_into(
        &mut self,
        chunk_size: usize,
        buf: &mut Vec<u8>,
        output: &mut Vec<f32>,
    ) -> Result<bool, AsrPortError> {
        output.clear();
        match self {
            AudioStreamReader::Ffmpeg {
                child,
                stdout,
                stderr_task,
                sample_rate,
                wav_writer,
                wav_skip_samples,
                carryover_byte,
                fatal_transport_error_count,
                last_seen_transport_error_count,
                cleared_transport_error_count,
                clean_samples_since_transport_error,
                ..
            } => {
                if chunk_size == 0 {
                    return Ok(true);
                }
                buf.resize(chunk_size * 2, 0);
                let mut offset = 0;
                if let Some(byte) = carryover_byte.take() {
                    buf[0] = byte;
                    offset = 1;
                }

                while offset < buf.len() {
                    let n = stdout.read(&mut buf[offset..]).await.map_err(|e| {
                        AsrPortError::runtime(format!("Error reading from ffmpeg stream: {e}"))
                    })?;
                    if n == 0 {
                        break;
                    }
                    offset += n;
                }

                if offset < 2 {
                    let wait_result =
                        tokio::time::timeout(std::time::Duration::from_secs(2), child.wait()).await;
                    match wait_result {
                        Ok(Ok(status)) => {
                            if !status.success() {
                                let stderr_output = if let Some(mut task) = stderr_task.take() {
                                    match tokio::time::timeout(
                                        std::time::Duration::from_millis(500),
                                        &mut task,
                                    )
                                    .await
                                    {
                                        Ok(Ok(stderr)) => stderr,
                                        Ok(Err(_)) => String::new(),
                                        Err(_) => {
                                            task.abort();
                                            String::new()
                                        }
                                    }
                                } else {
                                    String::new()
                                };
                                let stderr_trimmed =
                                    sanitize_stream_diagnostic(stderr_output.trim());
                                return Err(AsrPortError::new(
                                    AsrPortErrorKind::Runtime,
                                    if stderr_trimmed.is_empty() {
                                        format!("FFmpeg stream process exited with status {status}")
                                    } else {
                                        format!("FFmpeg stream error ({status}): {stderr_trimmed}")
                                    },
                                ));
                            }
                        }
                        Err(_) => {
                            log::warn!(
                                "[BatchStream] ffmpeg_wait_timeout process_id={:?}",
                                child.id()
                            );
                            let _ = child.start_kill();
                            return Err(AsrPortError::runtime(
                                "Timed out waiting for FFmpeg stream process to exit",
                            ));
                        }
                        Ok(Err(e)) => {
                            log::warn!(
                                "[BatchStream] ffmpeg_wait_failed process_id={:?} error={e}",
                                child.id()
                            );
                            return Err(AsrPortError::runtime(format!(
                                "Failed to wait for FFmpeg stream process: {e}"
                            )));
                        }
                    }
                    return Ok(false);
                }
                let total_bytes = offset;
                let usable_bytes = total_bytes - (total_bytes % 2);
                if total_bytes % 2 != 0 {
                    *carryover_byte = Some(buf[total_bytes - 1]);
                }

                pcm_s16le_bytes_to_f32_into(&buf[..usable_bytes], output);
                let samples = output;
                // Clear a previously latched transport-error generation if FFmpeg's built-in
                // reconnect recovered and streamed >=15s of clean uninterrupted audio afterwards.
                // Using a monotonic counter avoids any TOCTOU race with concurrent stderr updates.
                let err_count = fatal_transport_error_count.load(Ordering::Acquire);
                if err_count != *last_seen_transport_error_count {
                    *last_seen_transport_error_count = err_count;
                    *clean_samples_since_transport_error = 0;
                } else if err_count > *cleared_transport_error_count {
                    *clean_samples_since_transport_error =
                        clean_samples_since_transport_error.saturating_add(samples.len());
                    let recovery_threshold = (*sample_rate as usize).saturating_mul(15);
                    if *clean_samples_since_transport_error >= recovery_threshold {
                        *cleared_transport_error_count = err_count;
                    }
                }
                if let Some(writer) = wav_writer.as_ref() {
                    if *wav_skip_samples >= samples.len() {
                        *wav_skip_samples -= samples.len();
                    } else {
                        let slice = &samples[*wav_skip_samples..];
                        *wav_skip_samples = 0;
                        if !slice.is_empty() {
                            writer.push(slice).await;
                        }
                    }
                }
                Ok(true)
            }
            AudioStreamReader::InMemory {
                samples,
                position,
                wav_writer,
                wav_skip_samples,
                ..
            } => {
                if *position >= samples.len() {
                    return Ok(false);
                }

                let end = (*position + chunk_size).min(samples.len());
                let slice = &samples[*position..end];
                output.extend_from_slice(slice);
                *position = end;

                if let Some(writer) = wav_writer.as_ref() {
                    if *wav_skip_samples >= slice.len() {
                        *wav_skip_samples -= slice.len();
                    } else {
                        let to_write = &slice[*wav_skip_samples..];
                        *wav_skip_samples = 0;
                        if !to_write.is_empty() {
                            writer.push(to_write).await;
                        }
                    }
                }

                Ok(true)
            }
        }
    }

    pub async fn take_stderr_output(&mut self) -> Option<String> {
        match self {
            AudioStreamReader::Ffmpeg {
                stderr_task,
                cached_stderr,
                child,
                ..
            } => {
                if let Some(cached) = cached_stderr.take()
                    && !cached.is_empty()
                {
                    return Some(cached);
                }
                let _ = child.start_kill();
                if let Some(task) = stderr_task.take() {
                    let _ =
                        tokio::time::timeout(std::time::Duration::from_millis(500), child.wait())
                            .await;
                    tokio::time::timeout(std::time::Duration::from_millis(500), task)
                        .await
                        .ok()
                        .and_then(|res| res.ok())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                } else {
                    None
                }
            }
            AudioStreamReader::InMemory { .. } => None,
        }
    }

    /// Terminates the reader without finalizing the retained WAV file (cancelling and removing
    /// any partial WAV on a blocking thread so async worker threads are never blocked).
    pub async fn cancel(&mut self) {
        match self {
            AudioStreamReader::Ffmpeg {
                child,
                wav_writer,
                stderr_task,
                ..
            } => {
                let _ = child.start_kill();
                let _ = tokio::time::timeout(std::time::Duration::from_secs(2), child.wait()).await;
                if let Some(writer) = wav_writer.take() {
                    let _ = tokio::task::spawn_blocking(move || drop(writer)).await;
                }
                if let Some(task) = stderr_task.take() {
                    task.abort();
                }
            }
            AudioStreamReader::InMemory { wav_writer, .. } => {
                if let Some(writer) = wav_writer.take() {
                    let _ = tokio::task::spawn_blocking(move || drop(writer)).await;
                }
            }
        }
    }

    pub async fn finish(&mut self) {
        match self {
            AudioStreamReader::Ffmpeg {
                child,
                wav_writer,
                stderr_task,
                ..
            } => {
                let _ = child.start_kill();
                let _ = tokio::time::timeout(std::time::Duration::from_secs(2), child.wait()).await;
                if let Some(writer) = wav_writer.take()
                    && let Err(error) = writer.finish_async().await
                {
                    log::error!("Failed to finalize retained stream audio: {error}");
                }
                if let Some(task) = stderr_task.take() {
                    task.abort();
                }
            }
            AudioStreamReader::InMemory { wav_writer, .. } => {
                if let Some(writer) = wav_writer.take()
                    && let Err(error) = writer.finish_async().await
                {
                    log::error!("Failed to finalize retained stream audio: {error}");
                }
            }
        }
    }
}

fn cached_stream_http_client() -> Result<reqwest::Client, AsrPortError> {
    use std::sync::{Mutex, OnceLock};

    static CLIENT_CACHE: OnceLock<Mutex<Option<(u64, reqwest::Client)>>> = OnceLock::new();
    let cache = CLIENT_CACHE.get_or_init(|| Mutex::new(None));
    let generation = sona_core::network::network_proxy_generation();

    {
        let guard = cache.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((cached_gen, client)) = guard.as_ref()
            && *cached_gen == generation
        {
            return Ok(client.clone());
        }
    }

    let proxy_cfg = sona_core::network::global_network_proxy_config();
    let builder = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(300));
    let builder =
        sona_core::apply_network_proxy_to_reqwest_builder!(builder, &proxy_cfg).map_err(|e| {
            AsrPortError::runtime(format!(
                "Failed to configure proxy: {}",
                sona_core::network::sanitize_proxy_error_text(&e, &proxy_cfg)
            ))
        })?;
    let client = builder.build().map_err(|e| {
        AsrPortError::runtime(format!(
            "Failed to build HTTP client: {}",
            sona_core::network::sanitize_proxy_error_text(&e.to_string(), &proxy_cfg)
        ))
    })?;

    if sona_core::network::network_proxy_generation() == generation {
        let mut guard = cache.lock().unwrap_or_else(|p| p.into_inner());
        *guard = Some((generation, client.clone()));
    }
    Ok(client)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_diagnostics_redact_authenticated_urls_before_truncation() {
        let message = "HTTP error for 'https://user:password@host/stream.mkv?api_key=secret': Invalid data api_key=other token=private";
        let sanitized = sanitize_stream_diagnostic(message);
        assert!(sanitized.contains("Invalid data"));
        for secret in ["password", "secret", "other", "private", "host"] {
            assert!(!sanitized.contains(secret));
        }
        assert_eq!(
            sanitize_stream_diagnostic(&"文".repeat(2000))
                .chars()
                .count(),
            1024
        );
    }

    #[test]
    fn test_is_video_or_playlist_url() {
        assert!(is_video_or_playlist_url(
            "https://example.com/live/playlist.m3u8?token=xyz"
        ));
        assert!(is_video_or_playlist_url("http://example.com/video.mp4"));
        assert!(is_video_or_playlist_url(
            "http://example.com/video.mkv#t=10"
        ));
        assert!(!is_video_or_playlist_url("https://example.com/audio.mp3"));
        assert!(!is_video_or_playlist_url("https://example.com/stream.wav"));
        assert!(!is_video_or_playlist_url(
            "https://example.com/podcast.flac?auth=1"
        ));
    }

    #[tokio::test]
    async fn test_in_memory_stream_chunking_and_tee() {
        let sample_rate = 16000;
        let samples = vec![0.1f32, 0.2, -0.3, 0.4, 0.5, -0.6, 0.7];
        let temp_dir = tempfile::tempdir().unwrap();
        let save_path = temp_dir.path().join("tee.wav");

        let mut reader = AudioStreamReader::InMemory {
            samples: samples.clone(),
            position: 0,
            sample_rate,
            wav_writer: Some(create_wav_writer(&save_path, sample_rate).unwrap()),
            wav_skip_samples: 0,
        };
        assert!((reader.detected_duration_seconds().unwrap() - (7.0 / 16000.0)).abs() < 1e-9);

        let chunk1 = reader.next_samples(4).await.unwrap().unwrap();
        assert_eq!(chunk1, vec![0.1f32, 0.2, -0.3, 0.4]);

        // Simulate seek-resume attaching the preserved WAV writer with 2 overlap samples skipped.
        let preserved = reader.take_wav_writer().unwrap();
        let mut resumed_reader = AudioStreamReader::InMemory {
            samples: vec![-0.3, 0.4, 0.5, -0.6, 0.7],
            position: 0,
            sample_rate,
            wav_writer: None,
            wav_skip_samples: 0,
        };
        resumed_reader.attach_wav_writer(preserved, 2);

        let chunk2 = resumed_reader.next_samples(4).await.unwrap().unwrap();
        assert_eq!(chunk2, vec![-0.3f32, 0.4, 0.5, -0.6]);
        let chunk3 = resumed_reader.next_samples(4).await.unwrap().unwrap();
        assert_eq!(chunk3, vec![0.7f32]);
        assert!(resumed_reader.next_samples(4).await.unwrap().is_none());

        resumed_reader.finish().await;
        assert!(save_path.exists());
        let mut wav_reader = hound::WavReader::open(&save_path).unwrap();
        let read_samples: Vec<i16> = wav_reader.samples::<i16>().map(|s| s.unwrap()).collect();
        // Total WAV samples must equal 7 (no duplicate overlap samples!).
        assert_eq!(read_samples.len(), samples.len());
    }

    #[test]
    fn test_ffmpeg_rtsp_input_arguments() {
        let mut command = tokio::process::Command::new("ffmpeg");
        configure_ffmpeg_input_args(&mut command, "rtsp://192.168.1.50:554/live");
        let args: Vec<String> = command
            .as_std()
            .get_args()
            .map(|s| s.to_string_lossy().to_string())
            .collect();
        assert!(
            args.windows(2)
                .any(|w| w[0] == "-rtsp_transport" && w[1] == "tcp")
        );
        assert!(
            args.windows(2)
                .any(|w| w[0] == "-timeout" && w[1] == "15000000")
        );
        assert!(!args.iter().any(|a| a == "-stimeout"));
        assert!(
            args.windows(2)
                .any(|w| w[0] == "-rw_timeout" && w[1] == "15000000")
        );
        assert!(!args.iter().any(|a| a == "-reconnect"));
    }

    #[test]
    fn test_ffmpeg_http_input_arguments() {
        let mut command = tokio::process::Command::new("ffmpeg");
        configure_ffmpeg_input_args(&mut command, "https://example.com/live.m3u8");
        let args: Vec<String> = command
            .as_std()
            .get_args()
            .map(|s| s.to_string_lossy().to_string())
            .collect();
        assert!(args.windows(2).any(|w| w[0] == "-reconnect" && w[1] == "1"));
        assert!(
            args.windows(2)
                .any(|w| w[0] == "-reconnect_delay_max" && w[1] == "10")
        );
        assert!(
            args.windows(2)
                .any(|w| w[0] == "-reconnect_on_http_error" && w[1] == "429,500,502,503,504")
        );
        assert!(
            args.windows(2)
                .any(|w| w[0] == "-rw_timeout" && w[1] == "15000000")
        );
        assert!(!args.iter().any(|a| a == "-rtsp_transport"));
    }

    #[test]
    fn test_ffmpeg_http_user_agent_and_audio_map_arguments() {
        let mut command = tokio::process::Command::new("ffmpeg");
        configure_ffmpeg_input_args_with_options(
            &mut command,
            "https://cdn.example.com/signed-media?token=abc",
            Some("Sona-Desktop/1.0"),
        );
        command
            .arg("-i")
            .arg("https://cdn.example.com/signed-media?token=abc")
            .arg("-vn");
        let mapping = configure_ffmpeg_audio_map_args(&mut command, Some(2));
        assert_eq!(mapping, "0:a:2");
        let args: Vec<String> = command
            .as_std()
            .get_args()
            .map(|s| s.to_string_lossy().to_string())
            .collect();
        let ua_pos = args.iter().position(|a| a == "-user_agent").unwrap();
        let i_pos = args.iter().position(|a| a == "-i").unwrap();
        let vn_pos = args.iter().position(|a| a == "-vn").unwrap();
        let map_pos = args.iter().position(|a| a == "-map").unwrap();
        assert_eq!(args[ua_pos + 1], "Sona-Desktop/1.0");
        assert!(ua_pos < i_pos);
        assert!(map_pos > vn_pos);
        assert_eq!(args[map_pos + 1], "0:a:2");
    }

    #[test]
    fn parses_ffmpeg_duration_header_lines() {
        assert!(
            (parse_ffmpeg_duration_seconds(
                "  Duration: 04:50:50.43, start: 0.000000, bitrate: 1280 kb/s"
            )
            .unwrap()
                - 17450.43)
                .abs()
                < 1e-6
        );
        assert!(
            (parse_ffmpeg_duration_seconds("  Duration: 00:03:11.92, start: 0.000000").unwrap()
                - 191.92)
                .abs()
                < 1e-6
        );
        assert_eq!(
            parse_ffmpeg_duration_seconds("  Duration: N/A, start: 0.000000, bitrate: N/A"),
            None
        );
        assert_eq!(
            parse_ffmpeg_duration_seconds("Stream #0:0: Audio: aac"),
            None
        );
    }

    #[test]
    fn filters_ffmpeg_banner_lines_while_preserving_errors() {
        assert!(!is_ffmpeg_diagnostic_line(
            "ffmpeg version 7.1 Copyright (c) 2000-2024 the FFmpeg developers"
        ));
        assert!(!is_ffmpeg_diagnostic_line(
            "  Duration: 04:50:50.43, start: 0.000000, bitrate: 1280 kb/s"
        ));
        assert!(!is_ffmpeg_diagnostic_line(
            "  Stream #0:0(eng): Audio: aac (LC), 48000 Hz, stereo"
        ));
        assert!(is_ffmpeg_diagnostic_line(
            "[https @ 0x123] HTTP error 403 Forbidden"
        ));
        assert!(is_ffmpeg_diagnostic_line(
            "Connection timed out while reading stream"
        ));
    }

    #[test]
    fn detects_fatal_transport_and_expired_link_ffmpeg_errors() {
        assert!(is_ffmpeg_fatal_transport_error(
            "[tls @ 000001ff2c38cb00] Error in the pull function."
        ));
        assert!(is_ffmpeg_fatal_transport_error(
            "[tls @ 000001ff2c38cb00] IO error: Error number -138 occurred"
        ));
        assert!(is_ffmpeg_fatal_transport_error(
            "[https @ 000001ff2c38a640] Will reconnect at 2289315122 in 3 second(s)."
        ));
        assert!(is_ffmpeg_fatal_transport_error(
            "[tls @ 000001ff2c38cb00] The specified session has been invalidated for some reason."
        ));
        assert!(!is_ffmpeg_fatal_transport_error(
            "  Duration: 04:50:50.43, start: 0.000000, bitrate: 1280 kb/s"
        ));

        assert!(is_ffmpeg_expired_link_error(
            "[https @ 0x123] HTTP error 403 Forbidden"
        ));
        assert!(is_ffmpeg_expired_link_error("Server returned 410 Gone"));
        assert!(!is_ffmpeg_expired_link_error(
            "[tls @ 0x123] IO error: Error number -138 occurred"
        ));
    }
}
