use sona_core::models::config::ModelFileConfig;
use sona_core::network::{BackoffPolicy, JitterMode, ProgressRetryBudget};
use sona_core::ports::aligner::AlignerEngineSet;
use sona_core::ports::asr::{
    AsrPortError, AsrPortErrorKind, BatchSegmentationMode, BatchTranscriptionObserver,
};
use sona_core::ports::punctuation::{PunctuationEngineSet, PunctuationModel};
use sona_core::ports::vad::{StreamingVadPort, VadDetectionOptions, VadEngineSet, VadStreamEvent};
use sona_core::runtime::logging::diagnostic_label;
use sona_core::transcription::runtime::BatchTranscribePlan;
use sona_core::transcription::transcript::{
    TranscriptSegment, TranscriptUpdate, ensure_transcript_segment_timing,
    normalize_recognizer_text, synthesize_durations,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

const STREAM_PROGRESS_OPENED: f32 = 3.0;
const STREAM_PROGRESS_ACTIVE_SPAN: f32 = 94.0; // 3%..97%
const STREAM_PROGRESS_MAX_ACTIVE: f32 = 97.0;
const UNKNOWN_DURATION_HALF_LIFE_SECONDS: f64 = 1800.0; // 30 min -> 50% of active range

const STREAM_INNER_MAX_CONSECUTIVE_RETRIES: usize = 5;
const STREAM_INNER_MAX_TOTAL_RECOVERIES: usize = 20;
const STREAM_PROGRESS_RESET_SECONDS: f64 = 30.0;
const STREAM_RESUME_OVERLAP_SECONDS: f64 = 0.5;
const STREAM_TRUNCATION_MIN_SHORTFALL_SECONDS: f64 = 30.0;
const STREAM_TRUNCATION_MIN_EXPECTED_SECONDS: f64 = 60.0;
const STREAM_TRUNCATION_RATIO_THRESHOLD: f64 = 0.03;
const STREAM_TRANSPORT_ERR_SHORTFALL_SECONDS: f64 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StreamEndClassification {
    /// Stream finished cleanly within expected bounds.
    CleanComplete,
    /// Clean exit/stderr, but actual received audio is far shorter than expected duration;
    /// verify with a single `-ss` probe before accepting EOF.
    VerifySilentShortfall,
    /// Stream was interrupted by read error, non-zero exit, or FFmpeg fatal TLS/IO transport error.
    Interrupted { expired_link: bool },
}

pub(crate) fn evaluate_stream_end(
    received_seconds: f64,
    expected_duration_seconds: Option<f64>,
    has_read_error: bool,
    has_fatal_transport_error: bool,
    has_expired_link_error: bool,
) -> StreamEndClassification {
    let shortfall = expected_duration_seconds.map(|e| (e - received_seconds).max(0.0));
    if has_read_error {
        return StreamEndClassification::Interrupted {
            expired_link: has_expired_link_error,
        };
    }
    if has_fatal_transport_error || has_expired_link_error {
        let near_end = expected_duration_seconds.is_some_and(|_| {
            shortfall.is_some_and(|gap| gap <= STREAM_TRANSPORT_ERR_SHORTFALL_SECONDS)
        });
        if !near_end {
            return StreamEndClassification::Interrupted {
                expired_link: has_expired_link_error,
            };
        }
    }
    if let (Some(expected), Some(gap)) = (expected_duration_seconds, shortfall)
        && expected > STREAM_TRUNCATION_MIN_EXPECTED_SECONDS
        && gap
            > (expected * STREAM_TRUNCATION_RATIO_THRESHOLD)
                .max(STREAM_TRUNCATION_MIN_SHORTFALL_SECONDS)
    {
        return StreamEndClassification::VerifySilentShortfall;
    }
    StreamEndClassification::CleanComplete
}

pub(crate) fn stream_truncated_error(resume_at_seconds: f64, detail: &str) -> AsrPortError {
    let safe_resume = resume_at_seconds.max(0.0);
    AsrPortError::runtime(format!(
        "Stream truncated at {safe_resume:.3}s ({detail}) [resume_at_s={safe_resume:.3}]"
    ))
    .with_code("STREAM_TRUNCATED")
}

fn is_seekable_stream_url(url: &str, expected_duration_seconds: Option<f64>) -> bool {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("rtsp://") || lower.starts_with("rtmp://") {
        return false;
    }
    let path = lower
        .split('?')
        .next()
        .unwrap_or(&lower)
        .split('#')
        .next()
        .unwrap_or(&lower);
    !(path.ends_with(".m3u8") && expected_duration_seconds.is_none())
}

// Match at word boundaries (or between CJK characters). Keep the original byte
// offsets so punctuation, case and spacing in the unconsumed text survive.
fn resumed_prefix_cut(previous: &str, next: &str) -> Option<usize> {
    use sona_core::text::cjk::is_cjk_char;
    const LIMIT: usize = 64;
    let letters = |&(_, c): &(usize, char)| c.is_alphanumeric();
    let tail: Vec<_> = previous
        .char_indices()
        .rev()
        .filter(letters)
        .take(LIMIT)
        .collect();
    let head: Vec<_> = next
        .char_indices()
        .filter(letters)
        .take(LIMIT + 1)
        .collect();
    for n in (2..=tail.len().min(head.len().saturating_sub(1))).rev() {
        let (start, first) = tail[n - 1];
        let (cut, after) = head[n];
        if !is_cjk_char(first)
            && previous[..start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() && !is_cjk_char(c))
        {
            continue;
        }
        if !is_cjk_char(after)
            && next[..cut]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() && !is_cjk_char(c))
        {
            continue;
        }
        if tail[..n]
            .iter()
            .rev()
            .zip(&head)
            .all(|((_, a), (_, b))| a.to_lowercase().eq(b.to_lowercase()))
        {
            return Some(cut);
        }
    }
    None
}

fn trim_resumed_prefix(segment: TranscriptSegment, cut: usize, start: f64) -> TranscriptSegment {
    let left = segment.text[..cut].to_owned();
    let right = segment.text[cut..].to_owned();
    let id = segment.id.clone();
    let mut trimmed = sona_core::transcription::splitting::split_transcript_segment(
        segment, left, right, id, None, None,
    )
    .segment_right;
    trimmed.start = start;
    if trimmed
        .timestamps
        .as_ref()
        .and_then(|t| t.first())
        .is_some_and(|&t| (t as f64) < start)
    {
        trimmed.tokens = None;
        trimmed.timestamps = None;
        trimmed.durations = None;
    }
    if trimmed.timing.as_ref().is_some_and(|t| {
        t.level == sona_core::transcription::transcript::TranscriptTimingLevel::Segment
    }) {
        trimmed.timing = None;
    }
    ensure_transcript_segment_timing(&mut trimmed);
    trimmed
}

/// Resolve overlaps before notifying the observer so live translation, partial
/// results after an error, and the final transcript all use the same text.
fn push_stream_segment(
    out: &mut Vec<TranscriptSegment>,
    previous_len: usize,
    mut seg: TranscriptSegment,
) -> Option<TranscriptUpdate> {
    let normalize = |text: &str| -> String {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let mut replace = None;
    for (idx, prev) in out[..previous_len].iter().enumerate().rev().take(10) {
        if seg.start >= prev.end - 0.15 || seg.end <= prev.start {
            continue;
        }
        if seg.end <= prev.end + 0.5 {
            let current = normalize(&seg.text);
            let prior = normalize(&prev.text);
            if !current.is_empty() && !prior.is_empty() {
                if prior.ends_with(&current) {
                    return None;
                }
                if current.ends_with(&prior) {
                    replace = Some(idx);
                    break;
                }
            }
        }
        if seg.end > prev.end
            && seg.start >= prev.start - 0.15
            && let Some(cut) = resumed_prefix_cut(&prev.text, &seg.text)
        {
            seg = trim_resumed_prefix(seg, cut, prev.end);
            break;
        }
    }
    let mut update = TranscriptUpdate {
        remove_ids: vec![],
        upsert_segments: vec![seg.clone()],
    };
    if let Some(idx) = replace {
        update
            .remove_ids
            .push(std::mem::replace(&mut out[idx], seg).id);
    } else {
        out.push(seg);
    }
    Some(update)
}

/// Coordinates monotonic stream transcription progress across the FFmpeg reader task
/// and the asynchronous ASR worker task.
///
/// Progress is anchored to actual ASR-completed audio position rather than buffered read-ahead,
/// advancing smoothly across non-speech silence gaps when no slices are queued.
pub(crate) struct StreamProgressTracker {
    expected_duration_ms: AtomicU64,
    enqueued_slices: AtomicUsize,
    completed_slices: AtomicUsize,
    worker_audio_end_ms: AtomicU64,
    reader_audio_ms: AtomicU64,
    last_reported_bits: AtomicU32,
}

impl StreamProgressTracker {
    pub(crate) fn new(expected_duration_seconds: Option<f64>) -> Self {
        let initial_ms = expected_duration_seconds
            .filter(|s| s.is_finite() && *s > 0.0)
            .map(|s| (s * 1000.0).round().max(1.0) as u64)
            .unwrap_or(0);
        Self {
            expected_duration_ms: AtomicU64::new(initial_ms),
            enqueued_slices: AtomicUsize::new(0),
            completed_slices: AtomicUsize::new(0),
            worker_audio_end_ms: AtomicU64::new(0),
            reader_audio_ms: AtomicU64::new(0),
            last_reported_bits: AtomicU32::new(STREAM_PROGRESS_OPENED.to_bits()),
        }
    }

    pub(crate) fn update_detected_duration(&self, detected_seconds: Option<f64>) {
        if self.expected_duration_ms.load(Ordering::Relaxed) > 0 {
            return;
        }
        if let Some(secs) = detected_seconds.filter(|s| s.is_finite() && *s > 0.0) {
            let ms = (secs * 1000.0).round().max(1.0) as u64;
            let _ = self.expected_duration_ms.compare_exchange(
                0,
                ms,
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
        }
    }

    pub(crate) fn on_slice_enqueued(&self) {
        self.enqueued_slices.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn on_reader_audio(&self, reader_seconds: f64) -> Option<f32> {
        let ms = (reader_seconds.max(0.0) * 1000.0).round() as u64;
        self.reader_audio_ms.fetch_max(ms, Ordering::Relaxed);
        self.maybe_advance_progress()
    }

    pub(crate) fn set_initial_audio_offset(&self, offset_seconds: f64) {
        let ms = (offset_seconds.max(0.0) * 1000.0).round() as u64;
        self.reader_audio_ms.fetch_max(ms, Ordering::Relaxed);
        self.worker_audio_end_ms.fetch_max(ms, Ordering::Relaxed);
        let _ = self.maybe_advance_progress();
    }

    pub(crate) fn on_slice_completed(&self, slice_end_seconds: f64) -> Option<f32> {
        let ms = (slice_end_seconds.max(0.0) * 1000.0).round() as u64;
        self.worker_audio_end_ms.fetch_max(ms, Ordering::Relaxed);
        self.completed_slices.fetch_add(1, Ordering::Relaxed);
        self.maybe_advance_progress()
    }

    pub(crate) fn effective_audio_seconds(&self) -> f64 {
        let reader_ms = self.reader_audio_ms.load(Ordering::Relaxed);
        let worker_ms = self.worker_audio_end_ms.load(Ordering::Relaxed);
        let enqueued = self.enqueued_slices.load(Ordering::Relaxed);
        let completed = self.completed_slices.load(Ordering::Relaxed);

        if enqueued <= completed {
            // Queue is caught up; silence/non-speech audio scanned by VAD counts as processed.
            reader_ms.max(worker_ms) as f64 / 1000.0
        } else {
            // Slices are queued ahead of ASR inference: anchor strictly to worker completion,
            // with only a tiny 5% read-ahead smoothing capped well behind the reader.
            let ahead_ms = reader_ms.saturating_sub(worker_ms);
            let effective_ms = worker_ms.saturating_add(ahead_ms / 20);
            effective_ms as f64 / 1000.0
        }
    }

    pub(crate) fn compute_raw_progress(&self) -> f32 {
        let effective_s = self.effective_audio_seconds();
        let total_ms = self.expected_duration_ms.load(Ordering::Relaxed);
        if total_ms > 0 {
            let total_s = total_ms as f64 / 1000.0;
            let ratio = (effective_s / total_s).clamp(0.0, 1.0) as f32;
            (STREAM_PROGRESS_OPENED + ratio * STREAM_PROGRESS_ACTIVE_SPAN)
                .clamp(STREAM_PROGRESS_OPENED, STREAM_PROGRESS_MAX_ACTIVE)
        } else {
            // Unknown total duration (live stream): gentle hyperbolic curve anchored to
            // ASR-completed audio time that stays responsive even across multi-hour streams.
            let curve = (effective_s / (effective_s + UNKNOWN_DURATION_HALF_LIFE_SECONDS))
                .clamp(0.0, 1.0) as f32;
            (STREAM_PROGRESS_OPENED + curve * 92.0).clamp(STREAM_PROGRESS_OPENED, 95.0)
        }
    }

    fn maybe_advance_progress(&self) -> Option<f32> {
        let candidate = self.compute_raw_progress();
        loop {
            let prev_bits = self.last_reported_bits.load(Ordering::Relaxed);
            let prev = f32::from_bits(prev_bits);
            if candidate < prev + 0.5 {
                return None;
            }
            if self
                .last_reported_bits
                .compare_exchange_weak(
                    prev_bits,
                    candidate.to_bits(),
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                )
                .is_ok()
            {
                return Some(candidate);
            }
        }
    }
}

use crate::audio_stream::{AudioStreamReader, AudioStreamSourceConfig, sanitize_stream_diagnostic};
use crate::batch::{
    OfflineRecognizerCacheKey, OfflineRecognizerUse, acquire_offline_recognizer_for_gpu_plan,
    finalize_transcript_text, get_or_create_punctuation,
};
use crate::recognizer::{SafeOfflineRecognizer, decode_offline_samples};

pub struct StreamTranscriptionJob {
    pub url: String,
    pub save_to_path: Option<PathBuf>,
    pub model_path: PathBuf,
    pub num_threads: i32,
    pub enable_itn: bool,
    pub language: String,
    pub punctuation_model: Option<PathBuf>,
    pub alignment_model: Option<PathBuf>,
    pub vad_model: Option<PathBuf>,
    pub vad_buffer: f32,
    pub batch_segmentation_mode: BatchSegmentationMode,
    pub model_type: String,
    pub file_config: Option<ModelFileConfig>,
    pub hotwords: Option<String>,
    pub speaker_processing: Option<sona_core::transcription::speaker::SpeakerProcessingConfig>,
    pub gpu_acceleration: Option<String>,
    pub quiet: bool,
    pub vad_engines: VadEngineSet,
    pub punct_engines: PunctuationEngineSet,
    pub aligner_engines: AlignerEngineSet,
    pub ffmpeg_enabled: bool,
    pub ffmpeg_path: Option<PathBuf>,
    pub stream_input_options: Option<sona_core::ports::asr::StreamInputOptions>,
}

async fn process_speech_slice(
    samples: Vec<f32>,
    start_time: f64,
    duration: f64,
    recognizer: Arc<SafeOfflineRecognizer>,
    punctuation: Option<Arc<dyn PunctuationModel>>,
    observer: Arc<dyn BatchTranscriptionObserver>,
) -> Option<TranscriptSegment> {
    let diagnostic_id = diagnostic_label(observer.diagnostic_id());
    log::debug!(
        "[BatchStream] slice_start instance_id={} start_s={:.3} duration_s={:.3} samples={}",
        diagnostic_id,
        start_time,
        duration,
        samples.len(),
    );
    let started_at = std::time::Instant::now();
    let worker_id = diagnostic_id.clone();
    let decoded = tokio::task::spawn_blocking(move || {
        let Some(dec) = decode_offline_samples(&recognizer, &samples) else {
            log::warn!("[BatchStream] slice_skipped instance_id={worker_id} start_s={start_time:.3} duration_s={duration:.3} reason=no_result");
            return None;
        };
        let cleaned = normalize_recognizer_text(&dec.text);
        if cleaned.is_empty() {
            log::debug!("[BatchStream] slice_skipped instance_id={worker_id} start_s={start_time:.3} duration_s={duration:.3} reason=empty_recognition");
            return None;
        }
        let text = finalize_transcript_text(&cleaned, punctuation.as_deref());
        if text.is_empty() {
            log::debug!("[BatchStream] slice_skipped instance_id={worker_id} start_s={start_time:.3} duration_s={duration:.3} reason=empty_after_punctuation");
            return None;
        }
        Some((dec, text))
    })
    .await;
    let decoded = match decoded {
        Ok(result) => result?,
        Err(error) => {
            log::warn!(
                "[BatchStream] slice_skipped instance_id={diagnostic_id} start_s={start_time:.3} duration_s={duration:.3} reason=worker_failure panic={} cancelled={}",
                error.is_panic(),
                error.is_cancelled()
            );
            return None;
        }
    };

    let (decoded, text) = decoded;
    if observer.is_cancelled() {
        return None;
    }
    log::debug!(
        "[BatchStream] slice_complete instance_id={} start_s={:.3} duration_s={:.3} text_chars={} elapsed_ms={}",
        diagnostic_id,
        start_time,
        duration,
        text.chars().count(),
        started_at.elapsed().as_millis(),
    );
    let timestamps_abs = decoded.timestamps.as_ref().map(|ts| {
        ts.iter()
            .map(|t| *t + start_time as f32)
            .collect::<Vec<_>>()
    });
    let durations = decoded
        .durations
        .filter(|d| !d.is_empty() && d.len() == decoded.tokens.len())
        .or_else(|| {
            timestamps_abs
                .as_ref()
                .and_then(|ts| synthesize_durations(ts, (start_time + duration) as f32))
        });

    let mut transcript_segment = TranscriptSegment {
        id: uuid::Uuid::new_v4().to_string(),
        text,
        start: start_time,
        end: start_time + duration,
        is_final: true,
        timing: None,
        tokens: Some(decoded.tokens),
        timestamps: timestamps_abs,
        durations,
        translation: None,
        draft_translation: None,
        speaker: None,
        speaker_attribution: None,
    };
    ensure_transcript_segment_timing(&mut transcript_segment);
    Some(transcript_segment)
}

struct AbortOnDrop<T>(Option<tokio::task::JoinHandle<T>>);

impl<T> AbortOnDrop<T> {
    fn new(handle: tokio::task::JoinHandle<T>) -> Self {
        Self(Some(handle))
    }

    fn abort(&mut self) {
        if let Some(handle) = self.0.take() {
            handle.abort();
        }
    }

    async fn join(mut self) -> Result<T, tokio::task::JoinError> {
        let handle = self.0.as_mut().expect("worker handle already taken");
        let result = handle.await;
        self.0 = None;
        result
    }
}

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.abort();
    }
}

impl StreamTranscriptionJob {
    pub fn from_plan(
        plan: BatchTranscribePlan,
        vad_engines: &VadEngineSet,
        punct_engines: &PunctuationEngineSet,
        aligner_engines: &AlignerEngineSet,
    ) -> Result<Self, AsrPortError> {
        let batch_job = crate::batch::BatchTranscriptionJob::from_plan(
            plan,
            vad_engines,
            punct_engines,
            aligner_engines,
        )?;
        Ok(batch_job.into())
    }

    pub async fn transcribe(
        self,
        observer: Arc<dyn BatchTranscriptionObserver>,
    ) -> Result<Vec<TranscriptSegment>, AsrPortError> {
        let base_key = OfflineRecognizerCacheKey {
            model_path: self.model_path.clone(),
            model_type: self.model_type.clone(),
            file_config: self.file_config.clone(),
            enable_itn: self.enable_itn,
            language: self.language.clone(),
            hotwords: self.hotwords.clone(),
            num_threads: self.num_threads,
            provider: None,
            cuda_addon_epoch: 0,
        };
        let recognizer = acquire_offline_recognizer_for_gpu_plan(
            base_key,
            self.gpu_acceleration.as_deref(),
            "stream recognizer",
            || observer.is_cancelled(),
            OfflineRecognizerUse::Batch,
        )
        .await?;

        self.transcribe_with_recognizer(Arc::clone(&recognizer.recognizer), observer)
            .await
    }

    async fn transcribe_with_recognizer(
        &self,
        recognizer: Arc<SafeOfflineRecognizer>,
        observer: Arc<dyn BatchTranscriptionObserver>,
    ) -> Result<Vec<TranscriptSegment>, AsrPortError> {
        let (punctuation, punct_touch) = match get_or_create_punctuation(
            &self.punct_engines,
            self.punctuation_model.as_deref(),
        )? {
            Some((model, touch)) => (Some(model), Some(touch)),
            None => (None, None),
        };
        let is_funasr_nano = recognizer.model_type() == "funasr-nano";
        let effective_punctuation = if is_funasr_nano { None } else { punctuation };
        // Declare after `effective_punctuation` so `last_used_at` refreshes before the Arc drops.
        let _punct_touch = punct_touch;
        let initial_start_offset_s = self
            .stream_input_options
            .as_ref()
            .and_then(|opts| opts.start_offset_seconds)
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(0.0);
        let audio_stream_index = self
            .stream_input_options
            .as_ref()
            .and_then(|opts| opts.audio_stream_index);
        let user_agent = self
            .stream_input_options
            .as_ref()
            .and_then(|opts| opts.user_agent.as_deref());
        let build_stream_config =
            |offset_s: f64, save_path: Option<PathBuf>| AudioStreamSourceConfig {
                url: &self.url,
                target_sample_rate: 16000,
                ffmpeg_enabled: self.ffmpeg_enabled,
                custom_ffmpeg_path: self.ffmpeg_path.as_deref(),
                save_to_path: save_path,
                audio_stream_index,
                user_agent,
                start_offset_seconds: (offset_s > 0.0).then_some(offset_s),
            };
        let mut reader = tokio::select! {
            result = AudioStreamReader::open(build_stream_config(initial_start_offset_s, self.save_to_path.clone())) => result?,
            _ = wait_for_cancellation(observer.as_ref()) => {
                return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
            }
        };
        let diagnostic_id = diagnostic_label(observer.diagnostic_id());
        let started_at = std::time::Instant::now();
        let mut expected_duration_seconds = self
            .stream_input_options
            .as_ref()
            .and_then(|opts| opts.expected_duration_seconds)
            .filter(|v| v.is_finite() && *v > 0.0)
            .or_else(|| reader.detected_duration_seconds());
        let progress_tracker = Arc::new(StreamProgressTracker::new(expected_duration_seconds));
        if initial_start_offset_s > 0.0 {
            progress_tracker.set_initial_audio_offset(initial_start_offset_s);
        }
        log::info!(
            "[BatchStream] opened instance_id={} model_type={} segmentation={:?} ffmpeg={} sample_rate=16000 vad_configured={} expected_duration_s={:?} start_offset_s={:.3}",
            diagnostic_id,
            self.model_type,
            self.batch_segmentation_mode,
            self.ffmpeg_enabled,
            self.vad_model.is_some(),
            expected_duration_seconds,
            initial_start_offset_s,
        );
        observer.on_progress(
            progress_tracker
                .compute_raw_progress()
                .max(STREAM_PROGRESS_OPENED),
        );

        if self.alignment_model.is_some() {
            log::warn!(
                "Forced alignment is not supported for live audio stream transcription; skipping alignment."
            );
        }
        if self.speaker_processing.is_some() {
            log::warn!(
                "Speaker diarization is not supported for live audio stream transcription; skipping speaker processing."
            );
        }

        let mut vad_detector: Option<Box<dyn StreamingVadPort>> = if self.batch_segmentation_mode
            == BatchSegmentationMode::Vad
        {
            if let Some(vad_path) = self.vad_model.as_deref() {
                let mut vad_batch = VadDetectionOptions::batch_defaults(vad_path);
                if self.vad_buffer > 0.0 {
                    vad_batch.buffer_seconds = self.vad_buffer;
                }
                log::info!(
                    "[BatchStream] vad_options instance_id={diagnostic_id} threshold={} min_silence_s={} min_speech_s={} max_speech_s={} escalation_s={} buffer_s={}",
                    vad_batch.threshold,
                    vad_batch.min_silence_duration,
                    vad_batch.min_speech_duration,
                    vad_batch.max_speech_duration,
                    vad_batch.threshold_escalation_duration,
                    vad_batch.buffer_seconds,
                );
                match self.vad_engines.create_stream_detector(&vad_batch) {
                    Ok(detector) => Some(detector),
                    Err(err) => {
                        log::warn!(
                            "Failed to create stream VAD detector: {err}; falling back to fixed chunks"
                        );
                        None
                    }
                }
            } else {
                None
            }
        } else {
            None
        };

        let mut vad_ring = StreamVadBuffer::new(16_000 * 2);

        let mut leg = 0usize;
        struct SpeechSliceTask {
            leg: usize,
            samples: Vec<f32>,
            start_time: f64,
            duration: f64,
        }

        let (slice_tx, mut slice_rx) = tokio::sync::mpsc::channel::<SpeechSliceTask>(128);
        let worker_recognizer = Arc::clone(&recognizer);
        let worker_punctuation = effective_punctuation.clone();
        let worker_observer = Arc::clone(&observer);
        let output_segment_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let worker_count = Arc::clone(&output_segment_count);
        let worker_progress = Arc::clone(&progress_tracker);
        let mut worker_handle = AbortOnDrop::new(tokio::spawn(async move {
            let mut segments = Vec::new();
            let mut worker_leg = 0;
            let mut previous_len = 0;
            let mut slice_time = std::time::Duration::ZERO;
            while let Some(task) = slice_rx.recv().await {
                if worker_observer.is_cancelled() {
                    break;
                }
                // The reader can reconnect while slices are still queued. Use
                // the leg carried by each slice, not the reader's current state.
                if task.leg != worker_leg {
                    previous_len = segments.len();
                    worker_leg = task.leg;
                }
                let slice_end = task.start_time + task.duration;
                let slice_start = std::time::Instant::now();
                let segment = process_speech_slice(
                    task.samples,
                    task.start_time,
                    task.duration,
                    Arc::clone(&worker_recognizer),
                    worker_punctuation.clone(),
                    Arc::clone(&worker_observer),
                )
                .await;
                slice_time += slice_start.elapsed();
                if let Some(segment) = segment
                    && let Some(update) = push_stream_segment(&mut segments, previous_len, segment)
                {
                    worker_count.store(segments.len(), Ordering::Relaxed);
                    worker_observer.on_transcript_update(&update);
                }
                if let Some(progress) = worker_progress.on_slice_completed(slice_end) {
                    worker_observer.on_progress(progress);
                }
            }
            (segments, slice_time)
        }));

        log::info!(
            "[BatchStream] segmentation instance_id={} effective={} fixed_chunk_s=15",
            diagnostic_id,
            if vad_detector.is_some() {
                "vad"
            } else {
                "fixed"
            },
        );
        let mut segment_base_sample: usize = (initial_start_offset_s * 16000.0).round() as usize;
        let mut high_water_sample: usize = segment_base_sample;
        let initial_sample = segment_base_sample;
        let mut pcm_bytes = Vec::new();
        let mut frame = Vec::new();
        let mut read_time = std::time::Duration::ZERO;
        let mut vad_time = std::time::Duration::ZERO;
        let mut queue_time = std::time::Duration::ZERO;
        let mut enqueue = async |task: SpeechSliceTask| {
            progress_tracker.on_slice_enqueued();
            let started = std::time::Instant::now();
            let result = slice_tx.send(task).await;
            queue_time += started.elapsed();
            result
        };
        let mut attempt_samples_read: usize = 0;
        let mut total_new_samples_read: usize = 0;
        let mut chunk_buffer = Vec::new();
        let fixed_chunk_size = 16000 * 15; // 15 seconds
        let mut terminal_stream_error: Option<AsrPortError> = None;
        let mut slice_count = 0_usize;
        let mut next_audio_report = segment_base_sample + 16_000 * 60;
        let mut retry_budget = ProgressRetryBudget::new(
            BackoffPolicy::new(
                std::time::Duration::from_secs(2),
                std::time::Duration::from_secs(30),
                STREAM_INNER_MAX_CONSECUTIVE_RETRIES,
                JitterMode::Full,
            ),
            STREAM_INNER_MAX_TOTAL_RECOVERIES,
            STREAM_PROGRESS_RESET_SECONDS,
            initial_start_offset_s,
        );
        let mut verified_silent_shortfall = false;
        let mut consecutive_shortfall_probes: usize = 0;
        let mut total_shortfall_probes: usize = 0;
        let mut last_shortfall_probe_s: f64 = initial_start_offset_s;

        'stream_sessions: loop {
            if observer.is_cancelled() {
                break;
            }
            let mut session_read_error: Option<AsrPortError> = None;
            let mut session_samples_read: usize = 0;
            let mut channel_closed = false;

            tokio::select! {
                _ = wait_for_cancellation(observer.as_ref()) => {},
                _ = async {
                    loop {
                        if observer.is_cancelled() {
                            break;
                        }

                        let read_start = std::time::Instant::now();
                        let read = reader.next_samples_into(512, &mut pcm_bytes, &mut frame).await;
                        read_time += read_start.elapsed();
                        match read {
                            Ok(true) => {}
                            Ok(false) => break, // EOF reached
                            Err(err) => {
                                log::warn!(
                                    "[BatchStream] read_interrupted instance_id={diagnostic_id} pos_s={:.3} detail={}",
                                    (segment_base_sample + attempt_samples_read) as f64 / 16000.0,
                                    sanitize_stream_diagnostic(&err.to_string())
                                );
                                session_read_error = Some(err);
                                break;
                            }
                        };

                        if let Some(detected) = reader.detected_duration_seconds() {
                            if expected_duration_seconds.is_none() {
                                expected_duration_seconds = Some(detected);
                            }
                            progress_tracker.update_detected_duration(Some(detected));
                        }
                        attempt_samples_read += frame.len();
                        session_samples_read += frame.len();
                        total_new_samples_read += frame.len();
                        let abs_samples = segment_base_sample + attempt_samples_read;
                        high_water_sample = high_water_sample.max(abs_samples);
                        let reader_seconds = abs_samples as f64 / 16000.0;
                        let high_water_s = high_water_sample as f64 / 16000.0;
                        retry_budget.record_progress(high_water_s);
                        if session_samples_read > 0 {
                            verified_silent_shortfall = false;
                            if high_water_s - last_shortfall_probe_s
                                >= STREAM_PROGRESS_RESET_SECONDS
                            {
                                consecutive_shortfall_probes = 0;
                            }
                        }
                        if abs_samples >= next_audio_report {
                            log::info!(
                                "[BatchStream] audio_progress instance_id={} received_s={:.3} slices={} output_segments={} progress_pct={:.1} elapsed_ms={}",
                                diagnostic_id,
                                reader_seconds,
                                slice_count,
                                output_segment_count.load(std::sync::atomic::Ordering::Relaxed),
                                progress_tracker.compute_raw_progress(),
                                started_at.elapsed().as_millis(),
                            );
                            next_audio_report = abs_samples + 16_000 * 60;
                        }
                        if let Some(progress) = progress_tracker.on_reader_audio(reader_seconds) {
                            observer.on_progress(progress);
                        }

                        if let Some(detector) = vad_detector.as_mut() {
                            let vad_start = std::time::Instant::now();
                            let events = vad_ring.push_and_detect(detector.as_mut(), &frame);
                            vad_time += vad_start.elapsed();
                            for (rel_start_sample, seg_samples) in events {
                                let start_time =
                                    (segment_base_sample + rel_start_sample) as f64 / 16000.0;
                                let duration = seg_samples.len() as f64 / 16000.0;
                                slice_count += 1;
                                if enqueue(SpeechSliceTask {
                                        leg,
                                        samples: seg_samples,
                                        start_time,
                                        duration,
                                    })
                                    .await
                                    .is_err()
                                {
                                    channel_closed = true;
                                    break;
                                }
                            }
                            if channel_closed {
                                break;
                            }
                        } else {
                            chunk_buffer.extend_from_slice(&frame);
                            if chunk_buffer.len() >= fixed_chunk_size {
                                let chunk_duration = chunk_buffer.len() as f64 / 16000.0;
                                let chunk_start =
                                    abs_samples.saturating_sub(chunk_buffer.len()) as f64 / 16000.0;
                                slice_count += 1;
                                if enqueue(SpeechSliceTask {
                                        leg,
                                        samples: std::mem::take(&mut chunk_buffer),
                                        start_time: chunk_start,
                                        duration: chunk_duration,
                                    })
                                    .await
                                    .is_err()
                                {
                                    channel_closed = true;
                                    break;
                                }
                            }
                        }
                    }
                } => {},
            }

            let current_pos_s = (segment_base_sample + attempt_samples_read) as f64 / 16000.0;
            let high_water_s = high_water_sample as f64 / 16000.0;
            log::info!(
                "[BatchStream] read_end instance_id={} received_s={:.3} high_water_s={:.3} slices={} output_segments={} cancelled={} read_error={} elapsed_ms={}",
                diagnostic_id,
                current_pos_s,
                high_water_s,
                slice_count,
                output_segment_count.load(std::sync::atomic::Ordering::Relaxed),
                observer.is_cancelled(),
                session_read_error.is_some(),
                started_at.elapsed().as_millis(),
            );
            // Always drain stderr (up to its timeout) before inspecting transport/expired-link
            // flags, even when 0 samples were read on an outer resume leg.
            if !observer.is_cancelled() {
                reader.log_end_state(&diagnostic_id).await;
            }

            if observer.is_cancelled() || channel_closed {
                break;
            }

            let fatal_transport = reader.has_fatal_transport_error();
            let expired_link = reader.has_expired_link_error();
            let end_kind = evaluate_stream_end(
                high_water_s,
                expected_duration_seconds,
                session_read_error.is_some(),
                fatal_transport,
                expired_link,
            );

            // If we just ran a silent-shortfall EOF verification probe and it returned 0 samples
            // cleanly with no transport error, confirm genuine early audio-track EOF!
            if verified_silent_shortfall
                && session_samples_read == 0
                && session_read_error.is_none()
                && !fatal_transport
            {
                log::info!(
                    "[BatchStream] silent_shortfall_verified_eof instance_id={} received_s={:.3} expected_s={:?}",
                    diagnostic_id,
                    high_water_s,
                    expected_duration_seconds,
                );
                break 'stream_sessions;
            }

            match end_kind {
                StreamEndClassification::CleanComplete => {
                    break 'stream_sessions;
                }
                StreamEndClassification::VerifySilentShortfall => {
                    if !self.ffmpeg_enabled {
                        break 'stream_sessions;
                    }
                    if total_new_samples_read == 0 {
                        if initial_start_offset_s > 0.0 {
                            log::warn!(
                                "[BatchStream] resumed_leg_empty_before_expected_end instance_id={} high_water_s={:.3} expected_s={:?}",
                                diagnostic_id,
                                high_water_s,
                                expected_duration_seconds,
                            );
                            terminal_stream_error = Some(stream_truncated_error(
                                high_water_s,
                                "resumed stream exited with 0 samples before expected duration",
                            ));
                        }
                        break 'stream_sessions;
                    }

                    // Gate silent-shortfall probes through retry_budget + monotonic total probe cap
                    // so a server silently closing every >=30s cannot trigger an unbounded loop.
                    const MAX_CONSECUTIVE_SHORTFALL_PROBES: usize = 3;
                    consecutive_shortfall_probes += 1;
                    total_shortfall_probes += 1;
                    last_shortfall_probe_s = high_water_s;
                    let backoff = if total_shortfall_probes > STREAM_INNER_MAX_TOTAL_RECOVERIES {
                        None
                    } else if consecutive_shortfall_probes == 1 && total_shortfall_probes == 1 {
                        // First-ever shortfall probe verifies genuine early EOF immediately.
                        Some(std::time::Duration::ZERO)
                    } else if consecutive_shortfall_probes <= MAX_CONSECUTIVE_SHORTFALL_PROBES {
                        retry_budget.record_failure()
                    } else {
                        None
                    };

                    let Some(probe_delay) = backoff else {
                        log::warn!(
                            "[BatchStream] silent_shortfall_budget_exhausted instance_id={} high_water_s={:.3} probes={} total_recoveries={}",
                            diagnostic_id,
                            high_water_s,
                            consecutive_shortfall_probes,
                            retry_budget.total_recoveries(),
                        );
                        terminal_stream_error = Some(stream_truncated_error(
                            high_water_s,
                            "repeated silent stream truncation before expected duration",
                        ));
                        break 'stream_sessions;
                    };

                    verified_silent_shortfall = true;
                    log::warn!(
                        "[BatchStream] silent_shortfall_probe instance_id={} received_s={:.3} expected_s={:?} probe={} delay_ms={}",
                        diagnostic_id,
                        high_water_s,
                        expected_duration_seconds,
                        consecutive_shortfall_probes,
                        probe_delay.as_millis(),
                    );
                    if let Some(detector) = vad_detector.as_mut() {
                        if let Some((rel_start, seg_samples)) = vad_ring.flush(detector.as_mut()) {
                            let start_time = (segment_base_sample + rel_start) as f64 / 16000.0;
                            let duration = seg_samples.len() as f64 / 16000.0;
                            slice_count += 1;
                            let _ = enqueue(SpeechSliceTask {
                                leg,
                                samples: seg_samples,
                                start_time,
                                duration,
                            })
                            .await;
                        }
                        detector.reset();
                        vad_ring.reset();
                    } else if !chunk_buffer.is_empty() {
                        let chunk_duration = chunk_buffer.len() as f64 / 16000.0;
                        let chunk_start = (segment_base_sample + attempt_samples_read)
                            .saturating_sub(chunk_buffer.len())
                            as f64
                            / 16000.0;
                        slice_count += 1;
                        let _ = enqueue(SpeechSliceTask {
                            leg,
                            samples: std::mem::take(&mut chunk_buffer),
                            start_time: chunk_start,
                            duration: chunk_duration,
                        })
                        .await;
                    }

                    let preserved_wav = reader.take_wav_writer();
                    reader.finish().await;

                    if !probe_delay.is_zero() {
                        tokio::select! {
                            _ = tokio::time::sleep(probe_delay) => {},
                            _ = wait_for_cancellation(observer.as_ref()) => {
                                if let Some(writer) = preserved_wav {
                                    let _ = writer.finish_async().await;
                                }
                                break 'stream_sessions;
                            }
                        }
                        if observer.is_cancelled() {
                            if let Some(writer) = preserved_wav {
                                let _ = writer.finish_async().await;
                            }
                            break 'stream_sessions;
                        }
                    }

                    leg += 1;
                    segment_base_sample = high_water_sample;
                    attempt_samples_read = 0;

                    match tokio::select! {
                        res = AudioStreamReader::open(build_stream_config(high_water_s, None)) => res,
                        _ = wait_for_cancellation(observer.as_ref()) => {
                            if let Some(writer) = preserved_wav {
                                let _ = writer.finish_async().await;
                            }
                            break 'stream_sessions;
                        }
                    } {
                        Ok(mut next_reader) => {
                            if let Some(writer) = preserved_wav {
                                next_reader.attach_wav_writer(writer, 0);
                            }
                            reader = next_reader;
                            continue 'stream_sessions;
                        }
                        Err(open_err) => {
                            if let Some(writer) = preserved_wav {
                                let _ = writer.finish_async().await;
                            }
                            terminal_stream_error = Some(stream_truncated_error(
                                high_water_s,
                                &sanitize_stream_diagnostic(&open_err.to_string()),
                            ));
                            break 'stream_sessions;
                        }
                    }
                }
                StreamEndClassification::Interrupted { expired_link } => {
                    // Clear any pending silent-shortfall verification state so an Interrupted
                    // resume that subsequently returns 0 samples cannot be misread as verified EOF.
                    verified_silent_shortfall = false;
                    // Flush any buffered speech captured before the break, and ALWAYS reset VAD.
                    if let Some(detector) = vad_detector.as_mut() {
                        if let Some((rel_start, seg_samples)) = vad_ring.flush(detector.as_mut()) {
                            let start_time = (segment_base_sample + rel_start) as f64 / 16000.0;
                            let duration = seg_samples.len() as f64 / 16000.0;
                            slice_count += 1;
                            let _ = enqueue(SpeechSliceTask {
                                leg,
                                samples: seg_samples,
                                start_time,
                                duration,
                            })
                            .await;
                        }
                        detector.reset();
                        vad_ring.reset();
                    } else if !chunk_buffer.is_empty() {
                        let chunk_duration = chunk_buffer.len() as f64 / 16000.0;
                        let chunk_start = (segment_base_sample + attempt_samples_read)
                            .saturating_sub(chunk_buffer.len())
                            as f64
                            / 16000.0;
                        slice_count += 1;
                        let _ = enqueue(SpeechSliceTask {
                            leg,
                            samples: std::mem::take(&mut chunk_buffer),
                            start_time: chunk_start,
                            duration: chunk_duration,
                        })
                        .await;
                    }

                    let reason_detail = session_read_error
                        .as_ref()
                        .map(|e| sanitize_stream_diagnostic(&e.to_string()))
                        .unwrap_or_else(|| {
                            if expired_link {
                                "signed URL expired or rejected (HTTP 401/403/410)".to_string()
                            } else {
                                "FFmpeg stream transport/TLS interrupted".to_string()
                            }
                        });

                    let has_received_audio =
                        total_new_samples_read > 0 || initial_start_offset_s > 0.0;
                    let permanent_startup_failure = !has_received_audio
                        && crate::audio_stream::is_ffmpeg_permanent_startup_error(&reason_detail);

                    // Permanent startup errors (404, invalid stream map, corrupt container) must
                    // fail fast without retrying or pretending the stream truncated mid-way.
                    if permanent_startup_failure {
                        log::warn!(
                            "[BatchStream] permanent_startup_failure instance_id={} detail={}",
                            diagnostic_id,
                            reason_detail,
                        );
                        terminal_stream_error = Some(session_read_error.unwrap_or_else(|| {
                            AsrPortError::new(
                                AsrPortErrorKind::InvalidRequest,
                                format!("Stream failed: {reason_detail}"),
                            )
                        }));
                        break 'stream_sessions;
                    }

                    // Expired signed links (401/403/410) or non-FFmpeg streams cannot recover
                    // on the same URL — bail out immediately so outer 302 refresh can re-probe
                    // (when audio was already received) or Auto fallback can kick in (at 0s).
                    if expired_link || !self.ffmpeg_enabled {
                        log::warn!(
                            "[BatchStream] bailout_for_url_refresh instance_id={} resume_at_s={:.3} expired_link={} has_received_audio={} detail={}",
                            diagnostic_id,
                            high_water_s,
                            expired_link,
                            has_received_audio,
                            reason_detail,
                        );
                        terminal_stream_error = Some(if has_received_audio {
                            stream_truncated_error(high_water_s, &reason_detail)
                        } else {
                            session_read_error.unwrap_or_else(|| {
                                AsrPortError::runtime(format!("Stream failed: {reason_detail}"))
                            })
                        });
                        break 'stream_sessions;
                    }

                    let Some(backoff) = retry_budget.record_failure() else {
                        log::warn!(
                            "[BatchStream] resume_budget_exhausted instance_id={} resume_at_s={:.3} consecutive={} total={} has_received_audio={} detail={}",
                            diagnostic_id,
                            high_water_s,
                            retry_budget.consecutive_failures(),
                            retry_budget.total_recoveries(),
                            has_received_audio,
                            reason_detail,
                        );
                        terminal_stream_error = Some(if has_received_audio {
                            stream_truncated_error(high_water_s, &reason_detail)
                        } else {
                            session_read_error.unwrap_or_else(|| {
                                AsrPortError::runtime(format!(
                                    "Stream failed to start: {reason_detail}"
                                ))
                            })
                        });
                        break 'stream_sessions;
                    };

                    // Only seek with `-ss` on seekable VOD/file streams; live protocols (RTSP/RTMP/live HLS)
                    // should reconnect from live head while advancing `segment_base_sample` monotonically.
                    let seekable = is_seekable_stream_url(&self.url, expected_duration_seconds);
                    let resume_s = if seekable {
                        (high_water_s - STREAM_RESUME_OVERLAP_SECONDS)
                            .max(initial_start_offset_s)
                            .max(0.0)
                    } else {
                        0.0
                    };
                    log::warn!(
                        "[BatchStream] seek_resume_scheduled instance_id={} seekable={} resume_s={:.3} high_water_s={:.3} consecutive_attempt={} total_recoveries={} backoff_ms={} detail={}",
                        diagnostic_id,
                        seekable,
                        resume_s,
                        high_water_s,
                        retry_budget.consecutive_failures(),
                        retry_budget.total_recoveries(),
                        backoff.as_millis(),
                        reason_detail,
                    );

                    let preserved_wav = reader.take_wav_writer();
                    reader.finish().await;

                    tokio::select! {
                        _ = tokio::time::sleep(backoff) => {},
                        _ = wait_for_cancellation(observer.as_ref()) => {
                            if let Some(writer) = preserved_wav {
                                let _ = tokio::task::spawn_blocking(move || drop(writer)).await;
                            }
                            break 'stream_sessions;
                        }
                    }

                    if observer.is_cancelled() {
                        if let Some(writer) = preserved_wav {
                            let _ = tokio::task::spawn_blocking(move || drop(writer)).await;
                        }
                        break 'stream_sessions;
                    }

                    let (next_base_sample, wav_skip_samples) = if seekable {
                        let base = (resume_s * 16000.0).round() as usize;
                        (base, high_water_sample.saturating_sub(base))
                    } else {
                        (high_water_sample, 0)
                    };
                    leg += 1;
                    segment_base_sample = next_base_sample;
                    attempt_samples_read = 0;

                    match tokio::select! {
                        res = AudioStreamReader::open(build_stream_config(resume_s, None)) => res,
                        _ = wait_for_cancellation(observer.as_ref()) => {
                            if let Some(writer) = preserved_wav {
                                let _ = tokio::task::spawn_blocking(move || drop(writer)).await;
                            }
                            break 'stream_sessions;
                        }
                    } {
                        Ok(mut next_reader) => {
                            if let Some(writer) = preserved_wav {
                                next_reader.attach_wav_writer(writer, wav_skip_samples);
                            }
                            reader = next_reader;
                            continue 'stream_sessions;
                        }
                        Err(open_err) => {
                            if let Some(writer) = preserved_wav {
                                let _ = writer.finish_async().await;
                            }
                            log::warn!(
                                "[BatchStream] seek_resume_open_failed instance_id={} resume_s={:.3} detail={}",
                                diagnostic_id,
                                resume_s,
                                sanitize_stream_diagnostic(&open_err.to_string()),
                            );
                            terminal_stream_error = Some(if has_received_audio {
                                stream_truncated_error(
                                    high_water_s,
                                    &sanitize_stream_diagnostic(&open_err.to_string()),
                                )
                            } else {
                                open_err
                            });
                            break 'stream_sessions;
                        }
                    }
                }
            }
        }

        if observer.is_cancelled() {
            worker_handle.abort();
            reader.cancel().await;
            return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
        }

        let final_pos_s = high_water_sample as f64 / 16000.0;
        let received_ms = high_water_sample.saturating_sub(initial_sample) as f64 / 16.0;
        observer.on_audio_duration_ms(received_ms);
        if total_new_samples_read == 0 && initial_start_offset_s == 0.0 {
            if let Some(err) = terminal_stream_error {
                worker_handle.abort();
                reader.cancel().await;
                return Err(err);
            }
            worker_handle.abort();
            let err_msg = reader.take_stderr_output().await;
            reader.cancel().await;
            let msg = err_msg
                .map(|msg| sanitize_stream_diagnostic(&msg))
                .unwrap_or_else(|| "No audio data received from stream".to_string());
            return Err(AsrPortError::new(
                AsrPortErrorKind::InvalidRequest,
                format!("Stream failed: {msg}"),
            ));
        }

        if let Some(err) = terminal_stream_error.as_ref() {
            log::warn!(
                "[StreamTranscriber] Stream interrupted after receiving audio, flushing remaining buffer: {}",
                sanitize_stream_diagnostic(&err.to_string())
            );
        }

        // Flush remaining audio in detector or chunk buffer
        if let Some(detector) = vad_detector.as_mut() {
            if let Some((rel_start_sample, seg_samples)) = vad_ring.flush(detector.as_mut()) {
                if observer.is_cancelled() {
                    worker_handle.abort();
                    reader.finish().await;
                    return Err(
                        AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED")
                    );
                }
                let start_time = (segment_base_sample + rel_start_sample) as f64 / 16000.0;
                let duration = seg_samples.len() as f64 / 16000.0;
                slice_count += 1;
                let _ = enqueue(SpeechSliceTask {
                    leg,
                    samples: seg_samples,
                    start_time,
                    duration,
                })
                .await;
            }
        } else if !chunk_buffer.is_empty() {
            if observer.is_cancelled() {
                worker_handle.abort();
                reader.finish().await;
                return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
            }
            let chunk_duration = chunk_buffer.len() as f64 / 16000.0;
            let chunk_start = (segment_base_sample + attempt_samples_read)
                .saturating_sub(chunk_buffer.len()) as f64
                / 16000.0;
            slice_count += 1;
            let _ = enqueue(SpeechSliceTask {
                leg,
                samples: std::mem::take(&mut chunk_buffer),
                start_time: chunk_start,
                duration: chunk_duration,
            })
            .await;
        }

        drop(slice_tx);

        let results = match worker_handle.join().await {
            Ok((mut results, slice_time)) => {
                // Slice work overlaps reading. These durations are not additive.
                log::info!(
                    "[BatchStream] input_timing instance_id={diagnostic_id} received_audio_ms={received_ms:.2} reader_ms={} vad_ms={} enqueue_ms={} slice_processing_ms={}",
                    read_time.as_millis(),
                    vad_time.as_millis(),
                    queue_time.as_millis(),
                    slice_time.as_millis(),
                );
                results.sort_by(|a, b| {
                    a.start
                        .total_cmp(&b.start)
                        .then_with(|| a.end.total_cmp(&b.end))
                });
                results
            }
            Err(e) => {
                reader.finish().await;
                return Err(AsrPortError::runtime(format!(
                    "Transcription worker encountered an unexpected error: {e}"
                )));
            }
        };

        if observer.is_cancelled() {
            reader.finish().await;
            return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
        }

        let output_segments = results.len();
        let results = match finalize_stream_result(results, terminal_stream_error) {
            Ok(results) => results,
            Err(err) => {
                log::warn!(
                    "[BatchStream] failed_after_flush instance_id={} received_s={:.3} slices={} output_segments={} elapsed_ms={} detail={}",
                    diagnostic_id,
                    final_pos_s,
                    slice_count,
                    output_segments,
                    started_at.elapsed().as_millis(),
                    sanitize_stream_diagnostic(&err.to_string()),
                );
                reader.finish().await;
                return Err(err);
            }
        };

        log::info!(
            "[BatchStream] complete instance_id={} received_s={:.3} slices={} output_segments={} skipped_slices={} recoveries={} last_end_s={:.3} elapsed_ms={}",
            diagnostic_id,
            final_pos_s,
            slice_count,
            results.len(),
            slice_count.saturating_sub(results.len()),
            retry_budget.total_recoveries(),
            results
                .iter()
                .map(|segment| segment.end)
                .fold(0.0_f64, f64::max),
            started_at.elapsed().as_millis(),
        );
        tokio::select! {
            _ = reader.finish() => {},
            _ = wait_for_cancellation(observer.as_ref()) => {
                return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
            }
        }
        observer.on_progress(100.0);
        Ok(results)
    }
}

pub(crate) struct StreamVadBuffer {
    samples: std::collections::VecDeque<f32>,
    origin_sample: usize,
    active_speech_start: Option<usize>,
    idle_preroll_samples: usize,
}

impl StreamVadBuffer {
    pub(crate) fn new(idle_preroll_samples: usize) -> Self {
        Self {
            samples: std::collections::VecDeque::new(),
            origin_sample: 0,
            active_speech_start: None,
            idle_preroll_samples,
        }
    }

    pub(crate) fn push_and_detect(
        &mut self,
        detector: &mut dyn StreamingVadPort,
        frame: &[f32],
    ) -> Vec<(usize, Vec<f32>)> {
        self.samples.extend(frame);
        let events = detector.accept_samples(frame);
        let mut completed = Vec::new();
        for event in events {
            match event {
                VadStreamEvent::SpeechStart { start_sample } => {
                    self.active_speech_start = Some(start_sample);
                }
                VadStreamEvent::SpeechEnd {
                    start_sample,
                    end_sample,
                } => {
                    let slice = self.take_slice(start_sample, end_sample);
                    self.active_speech_start = None;
                    if !slice.is_empty() {
                        completed.push((start_sample, slice));
                    }
                    self.trim_up_to(end_sample);
                }
            }
        }
        if self.active_speech_start.is_none() && !detector.is_speech_detected() {
            let total = self.origin_sample + self.samples.len();
            if let Some(keep_from) = total.checked_sub(self.idle_preroll_samples) {
                self.trim_up_to(keep_from);
            }
        }
        completed
    }

    pub(crate) fn reset(&mut self) {
        self.samples.clear();
        self.origin_sample = 0;
        self.active_speech_start = None;
    }

    pub(crate) fn flush(
        &mut self,
        detector: &mut dyn StreamingVadPort,
    ) -> Option<(usize, Vec<f32>)> {
        let end_sample = self.origin_sample + self.samples.len();
        // Always reset the streaming VAD state machine, even when flushing during silence
        // (`active_speech_start == None`), so a subsequent seek-resume starts cleanly at sample 0.
        detector.reset();
        let Some(start_sample) = self.active_speech_start.take() else {
            self.samples.clear();
            self.origin_sample = 0;
            return None;
        };
        let slice = self.take_slice(start_sample, end_sample);
        self.samples.clear();
        self.origin_sample = end_sample;
        (!slice.is_empty()).then_some((start_sample, slice))
    }

    fn take_slice(&self, start_sample: usize, end_sample: usize) -> Vec<f32> {
        let start_idx = start_sample
            .saturating_sub(self.origin_sample)
            .min(self.samples.len());
        let end_idx = end_sample
            .saturating_sub(self.origin_sample)
            .clamp(start_idx, self.samples.len());
        self.samples.range(start_idx..end_idx).copied().collect()
    }

    fn trim_up_to(&mut self, sample_pos: usize) {
        let drop_count = sample_pos
            .saturating_sub(self.origin_sample)
            .min(self.samples.len());
        if drop_count > 0 {
            self.samples.drain(0..drop_count);
            self.origin_sample += drop_count;
        }
    }
}

pub(crate) async fn wait_for_cancellation(observer: &dyn BatchTranscriptionObserver) {
    while !observer.is_cancelled() {
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

fn finalize_stream_result(
    results: Vec<TranscriptSegment>,
    stream_error: Option<AsrPortError>,
) -> Result<Vec<TranscriptSegment>, AsrPortError> {
    if let Some(err) = stream_error {
        return Err(err);
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancellation_interrupts_pending_stream_work() {
        struct Observer(std::sync::atomic::AtomicBool);
        impl BatchTranscriptionObserver for Observer {
            fn on_progress(&self, _: f32) {}
            fn on_transcript_update(&self, _: &TranscriptUpdate) {}
            fn is_cancelled(&self) -> bool {
                self.0.load(std::sync::atomic::Ordering::Relaxed)
            }
        }
        let observer = Arc::new(Observer(std::sync::atomic::AtomicBool::new(false)));
        let signal = observer.clone();
        let cancel = tokio::spawn(async move {
            tokio::task::yield_now().await;
            signal.0.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            tokio::select! {
                _ = wait_for_cancellation(observer.as_ref()) => {},
                _ = std::future::pending::<()>() => unreachable!(),
            }
        })
        .await
        .unwrap();
        cancel.await.unwrap();
    }

    #[tokio::test]
    async fn abort_on_drop_cancels_spawned_task_when_dropped() {
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let (done_tx, mut done_rx) = tokio::sync::oneshot::channel::<()>();
        let handle = tokio::spawn(async move {
            let _tx = tx;
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            let _ = done_tx.send(());
        });

        let guard = AbortOnDrop::new(handle);
        drop(guard);

        assert!(
            rx.await.is_err(),
            "spawned task should drop captured sender on abort"
        );
        assert!(done_rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn abort_on_drop_cancels_spawned_task_when_join_future_is_dropped() {
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
        let handle = tokio::spawn(async move {
            let _tx = tx;
            let _ = started_tx.send(());
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        });

        let guard = AbortOnDrop::new(handle);
        let _ = started_rx.await;

        tokio::select! {
            biased;
            _ = tokio::task::yield_now() => {}
            _ = guard.join() => panic!("worker should not finish before yield_now"),
        }

        assert!(
            rx.await.is_err(),
            "dropping join future should abort the spawned worker task"
        );
    }

    #[test]
    fn stream_error_is_propagated_even_when_partial_segments_exist() {
        let partial = vec![TranscriptSegment {
            id: "seg-1".to_string(),
            text: "partial".to_string(),
            start: 0.0,
            end: 1.0,
            is_final: true,
            timing: None,
            tokens: None,
            timestamps: None,
            durations: None,
            translation: None,
            draft_translation: None,
            speaker: None,
            speaker_attribution: None,
        }];
        let err = finalize_stream_result(partial, Some(AsrPortError::runtime("stream dropped")))
            .expect_err("mid-stream error must not succeed with partial segments");
        assert!(err.to_string().contains("stream dropped"));
    }

    #[test]
    fn stream_vad_buffer_slices_events_and_flushes_active_speech() {
        struct FakeVad(Vec<Vec<VadStreamEvent>>, bool);
        impl StreamingVadPort for FakeVad {
            fn accept_samples(&mut self, _: &[f32]) -> Vec<VadStreamEvent> {
                let events = self.0.remove(0);
                for e in &events {
                    match e {
                        VadStreamEvent::SpeechStart { .. } => self.1 = true,
                        VadStreamEvent::SpeechEnd { .. } => self.1 = false,
                    }
                }
                events
            }
            fn is_speech_detected(&self) -> bool {
                self.1
            }
            fn reset(&mut self) {
                self.1 = false;
            }
        }

        let mut vad = FakeVad(
            vec![
                vec![VadStreamEvent::SpeechStart { start_sample: 2 }],
                vec![VadStreamEvent::SpeechEnd {
                    start_sample: 2,
                    end_sample: 7,
                }],
                vec![VadStreamEvent::SpeechStart { start_sample: 10 }],
            ],
            false,
        );
        let mut buf = StreamVadBuffer::new(4);
        assert!(
            buf.push_and_detect(&mut vad, &[0.0, 1.0, 2.0, 3.0])
                .is_empty()
        );
        let done = buf.push_and_detect(&mut vad, &[4.0, 5.0, 6.0, 7.0]);
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].0, 2);
        assert_eq!(done[0].1, vec![2.0, 3.0, 4.0, 5.0, 6.0]);
        assert!(
            buf.push_and_detect(&mut vad, &[8.0, 9.0, 10.0, 11.0])
                .is_empty()
        );
        let flushed = buf.flush(&mut vad).unwrap();
        assert_eq!(flushed.0, 10);
        assert_eq!(flushed.1, vec![10.0, 11.0]);
    }

    #[test]
    fn wrapped_preroll_retains_absolute_sample_positions() {
        let mut ring = StreamVadBuffer::new(4);
        ring.samples.reserve(8);
        let capacity = ring.samples.capacity();
        ring.samples.extend((0..capacity).map(|i| i as f32));
        ring.trim_up_to(capacity - 2);
        ring.samples.extend([100.0, 101.0]);
        assert_eq!(
            ring.take_slice(capacity - 1, capacity + 2),
            vec![(capacity - 1) as f32, 100.0, 101.0]
        );
        ring.reset();
        assert!(ring.take_slice(0, capacity).is_empty());
    }

    #[test]
    fn stream_progress_tracker_reflects_real_duration_for_long_media() {
        // Mirrors appsona.log: 4.85h (17450s) media stream.
        let tracker = StreamProgressTracker::new(Some(17_450.0));
        // After 1500s (8.6% of media) processed by ASR, progress should be ~11%, NOT 89%!
        tracker.on_slice_enqueued();
        let _ = tracker.on_reader_audio(1500.0);
        let pct_1500 = tracker.on_slice_completed(1500.0).unwrap();
        assert!(
            (pct_1500 - 11.08).abs() < 0.5,
            "expected ~11% at 1500/17450s, got {pct_1500}"
        );

        // Halfway through (8725s) should be ~50%.
        tracker.on_slice_enqueued();
        let _ = tracker.on_reader_audio(8725.0);
        let pct_half = tracker.on_slice_completed(8725.0).unwrap();
        assert!(
            (pct_half - 50.0).abs() < 0.5,
            "expected ~50% at halfway, got {pct_half}"
        );
    }

    #[test]
    fn stream_progress_tracker_waits_for_worker_when_reader_races_ahead() {
        let tracker = StreamProgressTracker::new(Some(1000.0));
        // Reader buffers 500s ahead with 10 slices queued, worker has only finished 50s.
        for _ in 0..10 {
            tracker.on_slice_enqueued();
        }
        let _ = tracker.on_reader_audio(500.0);
        let pct_while_queued = tracker.compute_raw_progress();
        assert!(
            pct_while_queued < 12.0,
            "reader racing ahead should not inflate progress while worker is at 0s, got {pct_while_queued}"
        );

        let _ = tracker.on_slice_completed(400.0);
        let pct_after_worker = tracker.compute_raw_progress();
        assert!(pct_after_worker > 38.0);
    }

    #[test]
    fn stream_progress_tracker_upgrades_to_late_ffmpeg_duration_monotonically() {
        let tracker = StreamProgressTracker::new(None);
        let _ = tracker.on_reader_audio(120.0);
        let first = tracker.compute_raw_progress();
        // FFmpeg reports exact 2000s duration after opening stream.
        tracker.update_detected_duration(Some(2000.0));
        // Even if raw ratio is slightly lower, reported progress must stay monotonic.
        assert!(tracker.on_reader_audio(130.0).is_none_or(|p| p >= first));
        let halfway = tracker.on_reader_audio(1000.0).unwrap();
        assert!((halfway - 50.0).abs() < 0.5);
    }

    #[test]
    fn stream_progress_tracker_unknown_duration_stays_responsive_across_hours() {
        let tracker = StreamProgressTracker::new(None);
        let p_10m = tracker.on_reader_audio(600.0).unwrap();
        let p_30m = tracker.on_reader_audio(1800.0).unwrap();
        let p_2h = tracker.on_reader_audio(7200.0).unwrap();
        let p_4h = tracker.on_reader_audio(14400.0).unwrap();
        assert!(p_10m > 15.0 && p_10m < 35.0);
        assert!(p_30m > p_10m && p_30m < 55.0);
        assert!(p_2h > p_30m && p_2h < 82.0);
        assert!(p_4h > p_2h && p_4h < 90.0);
    }

    #[test]
    fn evaluate_stream_end_detects_truncation_and_avoids_false_positives() {
        // Exact scenario from appsona.log: 3022s / 12541s with TLS drop and exit code 0!
        assert_eq!(
            evaluate_stream_end(3022.165, Some(12541.932), false, true, false),
            StreamEndClassification::Interrupted {
                expired_link: false
            }
        );
        // Expired signed 403/410 link triggers immediate bailout for 302 refresh.
        assert_eq!(
            evaluate_stream_end(3022.165, Some(12541.932), false, true, true),
            StreamEndClassification::Interrupted { expired_link: true }
        );
        // Silent shortfall > max(30s, 3%) without stderr error triggers EOF verification probe.
        assert_eq!(
            evaluate_stream_end(3022.165, Some(12541.932), false, false, false),
            StreamEndClassification::VerifySilentShortfall
        );
        // Within normal 3% container tolerance -> clean completion.
        assert_eq!(
            evaluate_stream_end(12500.0, Some(12541.932), false, false, false),
            StreamEndClassification::CleanComplete
        );
        // Transport error right at the very end (<10s left) -> clean completion.
        assert_eq!(
            evaluate_stream_end(12535.0, Some(12541.932), false, true, false),
            StreamEndClassification::CleanComplete
        );
    }

    #[test]
    fn deduplicate_resumed_segments_removes_stitch_overlap_only() {
        let make_seg = |id: &str, text: &str, start: f64, end: f64| TranscriptSegment {
            id: id.into(),
            text: text.into(),
            start,
            end,
            is_final: true,
            timing: None,
            tokens: None,
            timestamps: None,
            durations: None,
            translation: None,
            draft_translation: None,
            speaker: None,
            speaker_attribution: None,
        };
        let merge = |mut out: Vec<TranscriptSegment>, resumed: Vec<TranscriptSegment>| {
            let previous_len = out.len();
            for seg in resumed {
                push_stream_segment(&mut out, previous_len, seg);
            }
            out
        };
        let mut out = vec![make_seg("a", "今天我们开会。", 0.0, 10.0)];
        let mut next = make_seg("b", "开会，讨论下季度预算", 9.0, 15.0);
        next.tokens = Some(vec!["开会".into(), "讨论下季度预算".into()]);
        next.timestamps = Some(vec![9.0, 10.0]);
        next.durations = Some(vec![1.0, 5.0]);
        let update = push_stream_segment(&mut out, 1, next).unwrap();
        assert_eq!(update.upsert_segments[0].text, "讨论下季度预算");
        assert_eq!(out[1].text, "讨论下季度预算");
        assert_eq!(out[1].start, 10.0);
        assert_eq!(out[1].tokens.as_ref().unwrap(), &["讨论下季度预算"]);
        let same_leg = make_seg("c", "预算还有变化", 14.0, 17.0);
        let update = push_stream_segment(&mut out, 1, same_leg).unwrap();
        assert_eq!(update.upsert_segments[0].text, "预算还有变化");
        assert_eq!(
            resumed_prefix_cut("Before disconnect.", "Disconnect, and after"),
            Some(12)
        );
        assert_eq!(resumed_prefix_cut("start", "artistic direction"), None);
        assert_eq!(resumed_prefix_cut("the art", "artistic direction"), None);
        let deduped = merge(
            vec![make_seg("1", "hello world", 10.0, 12.0)],
            vec![
                make_seg("2", "hello world", 11.6, 12.1),
                make_seg("3", "next sentence", 12.2, 14.0),
            ],
        );
        assert_eq!(deduped.len(), 2);
        assert_eq!(deduped[0].id, "1");
        assert_eq!(deduped[1].id, "3");

        // Multi-segment overlap window (e.g. 2 short utterances inside overlap) must dedup both
        // and preserve chronological order.
        let multi = merge(
            vec![
                make_seg("a", "Yes", 10.0, 10.4),
                make_seg("b", "Okay", 10.5, 11.0),
            ],
            vec![
                make_seg("a2", "Yes", 10.0, 10.4),
                make_seg("b2", "Okay", 10.5, 11.0),
                make_seg("c", "Continue", 11.2, 12.0),
            ],
        );
        assert_eq!(
            multi.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );
    }

    #[test]
    fn vad_buffer_flush_resets_detector_during_silence_so_seek_resume_keeps_audio() {
        struct CursorVad {
            cursor: usize,
            resets: usize,
        }
        impl StreamingVadPort for CursorVad {
            fn accept_samples(&mut self, samples: &[f32]) -> Vec<VadStreamEvent> {
                let start = self.cursor;
                self.cursor += samples.len();
                let end = self.cursor;
                if samples.iter().any(|s| *s > 0.5) {
                    vec![
                        VadStreamEvent::SpeechStart {
                            start_sample: start,
                        },
                        VadStreamEvent::SpeechEnd {
                            start_sample: start,
                            end_sample: end,
                        },
                    ]
                } else {
                    Vec::new()
                }
            }
            fn is_speech_detected(&self) -> bool {
                false
            }
            fn reset(&mut self) {
                self.cursor = 0;
                self.resets += 1;
            }
        }

        let mut vad = CursorVad {
            cursor: 0,
            resets: 0,
        };
        let mut ring = StreamVadBuffer::new(4);
        // Feed 100 samples of silence so cursor advances far past buffer length while active_speech_start == None.
        assert!(ring.push_and_detect(&mut vad, &[0.0; 100]).is_empty());
        assert_eq!(vad.cursor, 100);

        // Flush during silence (simulating disconnect during pause) MUST still reset the VAD cursor.
        assert!(ring.flush(&mut vad).is_none());
        assert_eq!(vad.resets, 1);
        assert_eq!(vad.cursor, 0);

        ring.reset();
        // Resumed audio with speech must be sliced intact rather than clamped to empty!
        let resumed = ring.push_and_detect(&mut vad, &[1.0, 1.0, 1.0, 1.0]);
        assert_eq!(resumed.len(), 1);
        assert_eq!(resumed[0].0, 0);
        assert_eq!(resumed[0].1, vec![1.0, 1.0, 1.0, 1.0]);
    }
}
