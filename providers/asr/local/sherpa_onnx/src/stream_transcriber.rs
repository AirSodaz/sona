use sona_core::models::config::ModelFileConfig;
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
    observer.on_transcript_update(&TranscriptUpdate {
        remove_ids: Vec::new(),
        upsert_segments: vec![transcript_segment.clone()],
    });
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

        self.transcribe_with_recognizer(recognizer.recognizer, observer)
            .await
    }

    async fn transcribe_with_recognizer(
        &self,
        recognizer: Arc<SafeOfflineRecognizer>,
        observer: Arc<dyn BatchTranscriptionObserver>,
    ) -> Result<Vec<TranscriptSegment>, AsrPortError> {
        let punctuation =
            get_or_create_punctuation(&self.punct_engines, self.punctuation_model.as_deref())?;
        let is_funasr_nano = recognizer.model_type() == "funasr-nano";
        let effective_punctuation = if is_funasr_nano { None } else { punctuation };
        let stream_config = AudioStreamSourceConfig {
            url: &self.url,
            target_sample_rate: 16000,
            ffmpeg_enabled: self.ffmpeg_enabled,
            custom_ffmpeg_path: self.ffmpeg_path.as_deref(),
            save_to_path: self.save_to_path.clone(),
            audio_stream_index: self
                .stream_input_options
                .as_ref()
                .and_then(|opts| opts.audio_stream_index),
            user_agent: self
                .stream_input_options
                .as_ref()
                .and_then(|opts| opts.user_agent.as_deref()),
        };
        let mut reader = tokio::select! {
            result = AudioStreamReader::open(stream_config) => result?,
            _ = wait_for_cancellation(observer.as_ref()) => {
                return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
            }
        };
        let diagnostic_id = diagnostic_label(observer.diagnostic_id());
        let started_at = std::time::Instant::now();
        let expected_duration_seconds = self
            .stream_input_options
            .as_ref()
            .and_then(|opts| opts.expected_duration_seconds)
            .or_else(|| reader.detected_duration_seconds());
        let progress_tracker = Arc::new(StreamProgressTracker::new(expected_duration_seconds));
        log::info!(
            "[BatchStream] opened instance_id={} model_type={} segmentation={:?} ffmpeg={} sample_rate=16000 vad_configured={} expected_duration_s={:?}",
            diagnostic_id,
            self.model_type,
            self.batch_segmentation_mode,
            self.ffmpeg_enabled,
            self.vad_model.is_some(),
            expected_duration_seconds,
        );
        observer.on_progress(STREAM_PROGRESS_OPENED);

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

        struct SpeechSliceTask {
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
            while let Some(task) = slice_rx.recv().await {
                if worker_observer.is_cancelled() {
                    break;
                }
                let slice_end = task.start_time + task.duration;
                if let Some(segment) = process_speech_slice(
                    task.samples,
                    task.start_time,
                    task.duration,
                    Arc::clone(&worker_recognizer),
                    worker_punctuation.clone(),
                    Arc::clone(&worker_observer),
                )
                .await
                {
                    worker_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    segments.push(segment);
                }
                if let Some(progress) = worker_progress.on_slice_completed(slice_end) {
                    worker_observer.on_progress(progress);
                }
            }
            segments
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
        let mut total_samples_streamed: usize = 0;
        let mut chunk_buffer = Vec::new();
        let fixed_chunk_size = 16000 * 15; // 15 seconds
        let mut stream_error = None;
        let mut slice_count = 0_usize;
        let mut next_audio_report = 16_000 * 60;
        tokio::select! {
            _ = wait_for_cancellation(observer.as_ref()) => {},
            _ = async {
                loop {
                    if observer.is_cancelled() {
                        break;
                    }

                    let frame = match reader.next_samples(512).await {
                        Ok(Some(samples)) => samples,
                        Ok(None) => break, // EOF reached
                        Err(err) => {
                            log::warn!(
                                "[BatchStream] read_interrupted instance_id={diagnostic_id} detail={}",
                                sanitize_stream_diagnostic(&err.to_string())
                            );
                            stream_error = Some(err);
                            break;
                        }
                    };

                    progress_tracker.update_detected_duration(reader.detected_duration_seconds());
                    total_samples_streamed += frame.len();
                    let reader_seconds = total_samples_streamed as f64 / 16000.0;
                    if total_samples_streamed >= next_audio_report {
                        log::info!(
                            "[BatchStream] audio_progress instance_id={} received_s={:.3} slices={} output_segments={} progress_pct={:.1} elapsed_ms={}",
                            diagnostic_id,
                            reader_seconds,
                            slice_count,
                            output_segment_count.load(std::sync::atomic::Ordering::Relaxed),
                            progress_tracker.compute_raw_progress(),
                            started_at.elapsed().as_millis(),
                        );
                        next_audio_report = total_samples_streamed + 16_000 * 60;
                    }
                    if let Some(progress) = progress_tracker.on_reader_audio(reader_seconds) {
                        observer.on_progress(progress);
                    }

                    if let Some(detector) = vad_detector.as_mut() {
                        let events = vad_ring.push_and_detect(detector.as_mut(), &frame);
                        let mut channel_closed = false;
                        for (start_sample, seg_samples) in events {
                            let start_time = start_sample as f64 / 16000.0;
                            let duration = seg_samples.len() as f64 / 16000.0;
                            slice_count += 1;
                            progress_tracker.on_slice_enqueued();
                            if slice_tx
                                .send(SpeechSliceTask {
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
                                (total_samples_streamed - chunk_buffer.len()) as f64 / 16000.0;
                            slice_count += 1;
                            progress_tracker.on_slice_enqueued();
                            if slice_tx
                                .send(SpeechSliceTask {
                                    samples: std::mem::take(&mut chunk_buffer),
                                    start_time: chunk_start,
                                    duration: chunk_duration,
                                })
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
                }
            } => {},
        }

        log::info!(
            "[BatchStream] read_end instance_id={} received_s={:.3} slices={} output_segments={} cancelled={} read_error={} elapsed_ms={}",
            diagnostic_id,
            total_samples_streamed as f64 / 16000.0,
            slice_count,
            output_segment_count.load(std::sync::atomic::Ordering::Relaxed),
            observer.is_cancelled(),
            stream_error.is_some(),
            started_at.elapsed().as_millis(),
        );
        if (total_samples_streamed > 0 || stream_error.is_some()) && !observer.is_cancelled() {
            reader.log_end_state(&diagnostic_id).await;
        }

        if observer.is_cancelled() {
            worker_handle.abort();
            reader.finish().await;
            return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
        }

        if total_samples_streamed == 0 {
            if let Some(err) = stream_error {
                worker_handle.abort();
                reader.finish().await;
                return Err(err);
            }
            worker_handle.abort();
            let err_msg = reader.take_stderr_output().await;
            reader.finish().await;
            let msg = err_msg
                .map(|msg| sanitize_stream_diagnostic(&msg))
                .unwrap_or_else(|| "No audio data received from stream".to_string());
            return Err(AsrPortError::new(
                AsrPortErrorKind::InvalidRequest,
                format!("Stream failed: {msg}"),
            ));
        }

        if let Some(err) = stream_error.as_ref() {
            log::warn!(
                "[StreamTranscriber] Stream interrupted after receiving audio, flushing remaining buffer: {}",
                sanitize_stream_diagnostic(&err.to_string())
            );
        }

        // Flush remaining audio in detector or chunk buffer
        if let Some(detector) = vad_detector.as_mut() {
            if let Some((start_sample, seg_samples)) = vad_ring.flush(detector.as_mut()) {
                if observer.is_cancelled() {
                    worker_handle.abort();
                    reader.finish().await;
                    return Err(
                        AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED")
                    );
                }
                let start_time = start_sample as f64 / 16000.0;
                let duration = seg_samples.len() as f64 / 16000.0;
                slice_count += 1;
                progress_tracker.on_slice_enqueued();
                let _ = slice_tx
                    .send(SpeechSliceTask {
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
            let chunk_start =
                total_samples_streamed.saturating_sub(chunk_buffer.len()) as f64 / 16000.0;
            slice_count += 1;
            progress_tracker.on_slice_enqueued();
            let _ = slice_tx
                .send(SpeechSliceTask {
                    samples: std::mem::take(&mut chunk_buffer),
                    start_time: chunk_start,
                    duration: chunk_duration,
                })
                .await;
        }

        drop(slice_tx);

        let results = match worker_handle.join().await {
            Ok(results) => results,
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
        let results = match finalize_stream_result(results, stream_error) {
            Ok(results) => results,
            Err(err) => {
                log::warn!(
                    "[BatchStream] failed_after_flush instance_id={} received_s={:.3} slices={} output_segments={} elapsed_ms={} detail={}",
                    diagnostic_id,
                    total_samples_streamed as f64 / 16000.0,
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
            "[BatchStream] complete instance_id={} received_s={:.3} slices={} output_segments={} skipped_slices={} last_end_s={:.3} elapsed_ms={}",
            diagnostic_id,
            total_samples_streamed as f64 / 16000.0,
            slice_count,
            results.len(),
            slice_count.saturating_sub(results.len()),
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
    samples: Vec<f32>,
    origin_sample: usize,
    active_speech_start: Option<usize>,
    idle_preroll_samples: usize,
}

impl StreamVadBuffer {
    pub(crate) fn new(idle_preroll_samples: usize) -> Self {
        Self {
            samples: Vec::new(),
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
        self.samples.extend_from_slice(frame);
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

    pub(crate) fn flush(
        &mut self,
        detector: &mut dyn StreamingVadPort,
    ) -> Option<(usize, Vec<f32>)> {
        let start_sample = self.active_speech_start.take()?;
        let end_sample = self.origin_sample + self.samples.len();
        detector.reset();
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
        self.samples[start_idx..end_idx].to_vec()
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
}
