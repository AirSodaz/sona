use std::collections::HashMap;
use std::io::Read;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
use llama_cpp_2::mtmd::{
    MtmdBitmap, MtmdContext, MtmdContextParams, MtmdInputText, mtmd_default_marker,
};
use llama_cpp_2::sampling::LlamaSampler;
use sona_core::models::config::ModelFileConfig;
use sona_core::ports::asr::{
    AsrPortError, AsrPortErrorKind, BatchSegmentationMode, BatchTranscriberPort,
    BatchTranscriptionObserver, LocalAsrEngine, NoopBatchTranscriptionObserver,
    local_asr_engine_mismatch, resolve_ffmpeg_path,
};
use sona_core::ports::punctuation::{
    PunctuationEngineSet, apply_optional_punctuation, load_configured_punctuation,
};
use sona_core::ports::vad::{VadDetectionOptions, VadEngineSet};
use sona_core::runtime::gpu::EngineGpuBackends;
use sona_core::runtime::logging::diagnostic_label;
use sona_core::runtime::model_memory::{
    EvictedModelSummary, LeaseCounter, LoadedModelGuard, ModelFamily, ModelMemoryEstimationHint,
    ModelMemoryRegistry, RegisteredModelSpec, llama_execution_provider_for_backend,
    llama_gpu_offload_ratio, path_size_mb,
};
use sona_core::transcription::runtime::BatchTranscribePlan;
use sona_core::transcription::segmentation::{
    AudioSegmentRange, BATCH_SEGMENTATION_SAMPLE_RATE, plan_batch_audio,
};
use sona_core::transcription::transcript::{
    TranscriptSegment, TranscriptUpdate, ensure_transcript_segment_timing,
    normalize_recognizer_text,
};

pub(crate) const MODEL_TYPE_QWEN3_ASR: &str = "qwen3-asr";
pub(crate) const MODEL_TYPE_CONFUCIUS4_R2T2: &str = "confucius4-r2t2";
pub(crate) const N_BATCH: i32 = 512;
pub(crate) const MAX_GENERATED_TOKENS: usize = 4096;
/// Qwen3-ASR GGUFs ship a 65536-token context, so a generous hotword budget
/// stays negligible against audio and generation tokens.
pub(crate) const QWEN3_ASR_HOTWORDS_MAX_CHARS: usize = 2048;

#[derive(Clone)]
pub(crate) struct TouchOnDrop(Arc<Mutex<Instant>>);

impl Drop for TouchOnDrop {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }
}

struct GuardedLlamaModel {
    // Field order matters: drop `model` before `_memory_guard` unregisters.
    model: Arc<LlamaModel>,
    model_entry_id: String,
    last_used_at: Arc<Mutex<Instant>>,
    _memory_guard: LoadedModelGuard,
}

static BACKEND: OnceLock<Result<LlamaBackend, String>> = OnceLock::new();
static CUDA_BACKEND_LIFECYCLE: std::sync::LazyLock<(
    Mutex<CudaBackendLifecycle>,
    std::sync::Condvar,
)> = std::sync::LazyLock::new(|| {
    (
        Mutex::new(CudaBackendLifecycle::default()),
        std::sync::Condvar::new(),
    )
});

#[derive(Default)]
struct CudaBackendLifecycle {
    active_loads: usize,
    mutation_in_progress: bool,
}

/// Keeps addon mutation from racing a CUDA model load.
pub struct CudaBackendMutationGuard;

impl Drop for CudaBackendMutationGuard {
    fn drop(&mut self) {
        let (state, changed) = &*CUDA_BACKEND_LIFECYCLE;
        let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
        state.mutation_in_progress = false;
        changed.notify_all();
    }
}

pub struct CudaModelLoadGuard;

impl Drop for CudaModelLoadGuard {
    fn drop(&mut self) {
        let (state, changed) = &*CUDA_BACKEND_LIFECYCLE;
        let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
        state.active_loads = state.active_loads.saturating_sub(1);
        changed.notify_all();
    }
}

/// Waits for CUDA model loads to finish and prevents new loads until the guard drops.
pub fn begin_cuda_backend_mutation() -> CudaBackendMutationGuard {
    let (state, changed) = &*CUDA_BACKEND_LIFECYCLE;
    let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
    while state.mutation_in_progress {
        state = changed
            .wait(state)
            .unwrap_or_else(|error| error.into_inner());
    }
    state.mutation_in_progress = true;
    while state.active_loads > 0 {
        state = changed
            .wait(state)
            .unwrap_or_else(|error| error.into_inner());
    }
    CudaBackendMutationGuard
}

/// Marks a CUDA model load so addon mutation waits until the model is registered.
pub fn begin_cuda_model_load() -> CudaModelLoadGuard {
    let (state, changed) = &*CUDA_BACKEND_LIFECYCLE;
    let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
    while state.mutation_in_progress {
        state = changed
            .wait(state)
            .unwrap_or_else(|error| error.into_inner());
    }
    state.active_loads += 1;
    CudaModelLoadGuard
}
/// Tracks every live `LlamaModel` allocated with the CUDA backend—even after a
/// cache clear—so `unload_cuda_backend` never unloads `ggml-cuda` underneath an
/// in-flight ASR/LLM call.
static ACTIVE_CUDA_MODEL_REFS: Mutex<Vec<std::sync::Weak<LlamaModel>>> = Mutex::new(Vec::new());
/// Cache key: canonical model path, resolved ggml backend, and requested GPU layer count.
type ModelCacheKey = (PathBuf, LlamaGpuBackend, u32);
static MODEL_CACHE: OnceLock<Mutex<HashMap<ModelCacheKey, GuardedLlamaModel>>> = OnceLock::new();

/// Records a `LlamaModel` loaded on CUDA so backend unloading waits until all
/// strong references have dropped.
pub fn register_active_cuda_model(model: &Arc<LlamaModel>) {
    if let Ok(mut refs) = ACTIVE_CUDA_MODEL_REFS.lock() {
        refs.retain(|weak| weak.strong_count() > 0);
        refs.push(Arc::downgrade(model));
    }
}

pub(crate) fn any_live_cuda_llama_models() -> bool {
    ACTIVE_CUDA_MODEL_REFS.lock().is_ok_and(|mut refs| {
        refs.retain(|weak| weak.strong_count() > 0);
        !refs.is_empty()
    })
}

#[derive(Clone, Default)]
pub struct LlamaBatchAsrAdapter {
    vad_engines: VadEngineSet,
    punct_engines: PunctuationEngineSet,
}

impl LlamaBatchAsrAdapter {
    pub fn new(vad_engines: VadEngineSet, punct_engines: PunctuationEngineSet) -> Self {
        Self {
            vad_engines,
            punct_engines,
        }
    }
}

#[async_trait]
impl BatchTranscriberPort for LlamaBatchAsrAdapter {
    async fn transcribe(
        &self,
        plan: BatchTranscribePlan,
    ) -> Result<Vec<TranscriptSegment>, AsrPortError> {
        let job =
            LlamaBatchTranscriptionJob::from_plan(plan, &self.vad_engines, &self.punct_engines)?;
        tokio::task::spawn_blocking(move || {
            job.transcribe(Arc::new(NoopBatchTranscriptionObserver))
        })
        .await
        .map_err(|error| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("llama.cpp transcription task failed: {error}"),
            )
        })?
    }

    async fn transcribe_with_observer(
        &self,
        plan: BatchTranscribePlan,
        observer: Arc<dyn BatchTranscriptionObserver>,
    ) -> Result<Vec<TranscriptSegment>, AsrPortError> {
        let job =
            LlamaBatchTranscriptionJob::from_plan(plan, &self.vad_engines, &self.punct_engines)?;
        tokio::task::spawn_blocking(move || job.transcribe(observer))
            .await
            .map_err(|error| {
                AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("llama.cpp transcription task failed: {error}"),
                )
            })?
    }
}

#[derive(Debug, Clone)]
struct LlamaBatchTranscriptionJob {
    input_path: PathBuf,
    save_to_path: Option<PathBuf>,
    model_path: PathBuf,
    mmproj_path: PathBuf,
    num_threads: i32,
    /// Normalized hotword terms ready for the model-specific rendering.
    hotwords: Vec<String>,
    /// Trained Qwen3-ASR prefill name (`Some("Chinese")`, ...); `None`
    /// lets the model auto-detect.
    language_prefill: Option<&'static str>,
    /// Resolved GPU offload intent for this run.
    gpu_offload: GpuOffload,
    vad_model: Option<PathBuf>,
    vad_buffer: f32,
    batch_segmentation_mode: BatchSegmentationMode,
    punctuation_model: Option<PathBuf>,
    vad_engines: VadEngineSet,
    punct_engines: PunctuationEngineSet,
    ffmpeg_enabled: bool,
    ffmpeg_path: Option<PathBuf>,
    stream_input_options: Option<sona_core::ports::asr::StreamInputOptions>,
}

impl LlamaBatchTranscriptionJob {
    fn from_plan(
        plan: BatchTranscribePlan,
        vad_engines: &VadEngineSet,
        punct_engines: &PunctuationEngineSet,
    ) -> Result<Self, AsrPortError> {
        if plan.engine != LocalAsrEngine::LlamaCpp {
            return Err(local_asr_engine_mismatch(
                LocalAsrEngine::LlamaCpp,
                plan.engine,
            ));
        }
        if plan.model_type != MODEL_TYPE_QWEN3_ASR && plan.model_type != MODEL_TYPE_CONFUCIUS4_R2T2
        {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Unsupported,
                format!(
                    "llama.cpp batch ASR supports model types '{MODEL_TYPE_QWEN3_ASR}' and '{MODEL_TYPE_CONFUCIUS4_R2T2}', got '{}'.",
                    plan.model_type
                ),
            ));
        }
        let is_stream = sona_core::history::is_network_url(&plan.input_path.to_string_lossy());
        if !is_stream && !plan.input_path.is_file() {
            return Err(AsrPortError::new(
                AsrPortErrorKind::InvalidRequest,
                format!(
                    "Input file must be an existing file: {}",
                    plan.input_path.display()
                ),
            ));
        }
        if plan.num_threads <= 0 {
            return Err(AsrPortError::invalid_request(
                "llama.cpp thread count must be greater than zero.",
            ));
        }
        let options = validate_supported_options(&plan)?;

        let file_config = plan.file_config.as_ref().ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                "llama.cpp batch ASR models require model and mmproj file configuration.",
            )
        })?;
        let model_root = Path::new(&plan.model_path);
        let model_path = resolve_required_model_file(model_root, file_config, false)?;
        let mmproj_path = resolve_required_model_file(model_root, file_config, true)?;

        Ok(Self {
            input_path: plan.input_path,
            save_to_path: plan.save_to_path,
            model_path,
            mmproj_path,
            num_threads: plan.num_threads,
            hotwords: options.hotwords,
            language_prefill: options.language_prefill,
            gpu_offload: options.gpu_offload,
            vad_model: plan.vad_model.map(PathBuf::from),
            vad_buffer: plan.vad_buffer,
            batch_segmentation_mode: plan.batch_segmentation_mode,
            punctuation_model: plan.punctuation_model.map(PathBuf::from),
            vad_engines: vad_engines.clone(),
            punct_engines: punct_engines.clone(),
            ffmpeg_enabled: plan.ffmpeg_enabled,
            ffmpeg_path: plan.ffmpeg_path.map(PathBuf::from),
            stream_input_options: plan.stream_input_options,
        })
    }

    fn transcribe(
        self,
        observer: Arc<dyn BatchTranscriptionObserver>,
    ) -> Result<Vec<TranscriptSegment>, AsrPortError> {
        if observer.is_cancelled() {
            return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
        }
        let gpu_backend = resolve_asr_gpu_offload(self.gpu_offload);
        let backend = backend()?;
        let (mut model, mut mtmd, mut used_gpu, initial_touch) = init_inference_with_fallback(
            backend,
            &self.model_path,
            &self.mmproj_path,
            self.num_threads,
            gpu_backend,
        )?;
        let mut touch_on_drop = Some(initial_touch);
        if !mtmd.support_audio() {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Multimodal projector does not support audio: {}",
                    self.mmproj_path.display()
                ),
            ));
        }

        let sample_rate = mtmd.get_audio_sample_rate().unwrap_or(16_000).max(1);
        let samples = decode_audio_input(
            &self.input_path,
            sample_rate,
            self.ffmpeg_enabled,
            self.ffmpeg_path.as_deref(),
            self.stream_input_options.as_ref(),
            Some(observer.as_ref()),
        )?;
        let samples = Arc::new(samples);
        let audio_writer = self.save_to_path.as_ref().and_then(|path| {
            sona_core::audio::wav::BackgroundWavWriter::from_samples(
                path.clone(),
                sample_rate,
                samples.clone(),
            )
            .inspect_err(|error| log::error!("Failed to start retained audio writer: {error}"))
            .ok()
        });
        observer.on_audio_duration_ms(samples.len() as f64 * 1000.0 / sample_rate as f64);
        observer.on_progress(10.0);
        let diagnostic_id = diagnostic_label(observer.diagnostic_id());
        log::info!(
            "[BatchASR] audio_decoded instance_id={diagnostic_id} engine=llama-cpp samples={} sample_rate={sample_rate} duration_s={:.3}",
            samples.len(),
            samples.len() as f64 / sample_rate as f64
        );

        let audio_segments = self.plan_audio_segments(&samples, sample_rate, observer.as_ref())?;
        let punctuation =
            load_configured_punctuation(&self.punct_engines, self.punctuation_model.as_deref())?;
        let mut prompt = qwen3_asr_prompt(&model, &self.hotwords, self.language_prefill)?;
        let add_special = true;
        let language_forced = self.language_prefill.is_some();
        let segment_total = audio_segments.len();
        let segment_spans = build_weighted_segment_spans(&audio_segments);
        log::info!(
            "[BatchASR] segmentation instance_id={diagnostic_id} engine=llama-cpp mode={:?} slices={segment_total}",
            self.batch_segmentation_mode
        );

        let initial_start_offset_s = self
            .stream_input_options
            .as_ref()
            .and_then(|opts| opts.start_offset_seconds)
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(0.0) as f32;
        struct MonotonicObserver {
            inner: Arc<dyn BatchTranscriptionObserver>,
            max_progress_bits: std::sync::atomic::AtomicU32,
        }
        impl BatchTranscriptionObserver for MonotonicObserver {
            fn diagnostic_id(&self) -> Option<&str> {
                self.inner.diagnostic_id()
            }
            fn on_progress(&self, progress: f32) {
                let clamped = if progress.is_finite() {
                    progress.clamp(0.0, 100.0)
                } else {
                    return;
                };
                let mut current_bits = self
                    .max_progress_bits
                    .load(std::sync::atomic::Ordering::Relaxed);
                loop {
                    let current = f32::from_bits(current_bits);
                    if clamped < current {
                        return;
                    }
                    match self.max_progress_bits.compare_exchange_weak(
                        current_bits,
                        clamped.to_bits(),
                        std::sync::atomic::Ordering::Relaxed,
                        std::sync::atomic::Ordering::Relaxed,
                    ) {
                        Ok(_) => {
                            self.inner.on_progress(clamped);
                            return;
                        }
                        Err(actual) => current_bits = actual,
                    }
                }
            }
            fn on_transcript_update(&self, update: &TranscriptUpdate) {
                self.inner.on_transcript_update(update);
            }
            fn is_cancelled(&self) -> bool {
                self.inner.is_cancelled()
            }
        }
        let progress_observer = MonotonicObserver {
            inner: Arc::clone(&observer),
            max_progress_bits: std::sync::atomic::AtomicU32::new(10.0_f32.to_bits()),
        };
        let mut results = Vec::new();
        for (segment_index, mut segment) in audio_segments.into_iter().enumerate() {
            let progress_span = segment_spans[segment_index];
            if observer.is_cancelled() {
                return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
            }
            let (start_sample, end_sample) = segment_bounds(&segment, sample_rate, samples.len());
            segment.start_time += initial_start_offset_s;
            if end_sample <= start_sample {
                progress_observer.on_progress(progress_span.completed());
                continue;
            }
            let segment_samples = &samples[start_sample..end_sample];
            let segment_outcome = match transcribe_segment(
                backend,
                &model,
                &mut mtmd,
                &prompt,
                add_special,
                language_forced,
                self.num_threads,
                segment_samples,
                &segment,
                segment_index,
                progress_span,
                &progress_observer,
            ) {
                Ok(result) => result,
                Err(error)
                    if used_gpu
                        && !observer.is_cancelled()
                        && error.kind != AsrPortErrorKind::InvalidRequest
                        && error.code() != "TASK_CANCELLED"
                        && !error.message.contains("Task cancelled") =>
                {
                    log::warn!(
                        "llama.cpp GPU inference failed on segment {segment_index}; reloading on CPU: {error}"
                    );
                    drop(touch_on_drop.take());
                    drop(mtmd);
                    drop(model);
                    let _ = prune_idle_llama_models_with_policy(None);
                    let (cpu_model, cpu_mtmd, cpu_touch) = init_inference(
                        backend,
                        &self.model_path,
                        &self.mmproj_path,
                        self.num_threads,
                        LlamaGpuBackend::Cpu,
                    )?;
                    model = cpu_model;
                    mtmd = cpu_mtmd;
                    touch_on_drop = Some(cpu_touch);
                    used_gpu = false;
                    prompt = qwen3_asr_prompt(&model, &self.hotwords, self.language_prefill)?;
                    transcribe_segment(
                        backend,
                        &model,
                        &mut mtmd,
                        &prompt,
                        add_special,
                        language_forced,
                        self.num_threads,
                        segment_samples,
                        &segment,
                        segment_index,
                        progress_span,
                        &progress_observer,
                    )?
                }
                Err(error) => return Err(error),
            };
            if let Some(mut segment_result) = segment_outcome {
                segment_result.text =
                    apply_optional_punctuation(punctuation.as_deref(), &segment_result.text);
                if !segment_result.text.is_empty() {
                    observer.on_transcript_update(&TranscriptUpdate {
                        remove_ids: Vec::new(),
                        upsert_segments: vec![segment_result.clone()],
                    });
                    results.push(segment_result);
                }
            }
            progress_observer.on_progress(progress_span.completed());
        }

        if let Some(writer) = audio_writer {
            while !writer.is_finished() {
                if observer.is_cancelled() {
                    return Err(
                        AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED")
                    );
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            if let Err(error) = writer.finish() {
                log::error!("Failed to save processed audio: {error}");
            }
        }
        observer.on_progress(100.0);
        Ok(results)
    }

    /// Splits the decoded audio into inference segments.
    ///
    /// Detection always runs on the 16 kHz timeline VAD engines expect; when
    /// the model requests a different rate the segments are expressed as
    /// seconds and mapped back onto the model-rate samples by the caller.
    fn plan_audio_segments(
        &self,
        samples: &[f32],
        sample_rate: u32,
        observer: &dyn BatchTranscriptionObserver,
    ) -> Result<Vec<AudioSegmentRange>, AsrPortError> {
        if self.batch_segmentation_mode == BatchSegmentationMode::Whole {
            return Ok(vec![AudioSegmentRange::new(0..samples.len(), sample_rate)]);
        }

        let vad_engine = self.vad_engines.resolve(self.vad_model.as_deref());
        let Some(engine) = vad_engine else {
            return Ok(plan_batch_audio(
                samples,
                sample_rate,
                BatchSegmentationMode::Vad,
                None,
                &self.vad_options(),
            ));
        };

        if sample_rate == BATCH_SEGMENTATION_SAMPLE_RATE {
            return Ok(plan_batch_audio(
                samples,
                sample_rate,
                BatchSegmentationMode::Vad,
                Some(engine.as_ref()),
                &self.vad_options(),
            ));
        }

        if observer.is_cancelled() {
            return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
        }
        let detection_samples = sona_core::audio::resample_mono_to_target(
            samples,
            sample_rate,
            BATCH_SEGMENTATION_SAMPLE_RATE,
        )
        .map_err(|error| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("Failed to resample audio for VAD segmentation: {error}"),
            )
        })?;
        Ok(plan_batch_audio(
            &detection_samples,
            BATCH_SEGMENTATION_SAMPLE_RATE,
            BatchSegmentationMode::Vad,
            Some(engine.as_ref()),
            &self.vad_options(),
        ))
    }

    fn vad_options(&self) -> VadDetectionOptions {
        let mut options =
            VadDetectionOptions::batch_defaults(self.vad_model.as_deref().unwrap_or(Path::new("")));
        options.buffer_seconds = self.vad_buffer;
        options
    }
}

/// Maps a second-based [`AudioSegmentRange`] back onto model-rate sample indices.
fn segment_bounds(
    segment: &AudioSegmentRange,
    sample_rate: u32,
    total_samples: usize,
) -> (usize, usize) {
    let rate = sample_rate.max(1) as f32;
    let start = ((segment.start_time * rate).round() as usize).min(total_samples);
    let end = ((segment.end_time() * rate).round() as usize).clamp(start, total_samples);
    (start, end)
}

#[allow(clippy::too_many_arguments)]
fn transcribe_segment(
    backend: &'static LlamaBackend,
    model: &Arc<LlamaModel>,
    mtmd: &mut MtmdContext,
    prompt: &str,
    add_special: bool,
    language_forced: bool,
    num_threads: i32,
    samples: &[f32],
    segment: &AudioSegmentRange,
    segment_index: usize,
    progress_span: WeightedSegmentSpan,
    observer: &dyn BatchTranscriptionObserver,
) -> Result<Option<TranscriptSegment>, AsrPortError> {
    let diagnostic_id = diagnostic_label(observer.diagnostic_id());
    log::debug!(
        "[BatchASR] slice_start instance_id={diagnostic_id} engine=llama-cpp index={segment_index} start_s={:.3} duration_s={:.3}",
        segment.start_time,
        segment.duration
    );
    let audio = MtmdBitmap::from_audio_data(samples).map_err(|error| {
        AsrPortError::new(
            AsrPortErrorKind::InvalidRequest,
            format!("Failed to create llama.cpp audio input: {error}"),
        )
    })?;
    if !audio.is_audio() {
        return Err(AsrPortError::invalid_request(
            "Input is not a supported audio file.",
        ));
    }

    let context_size = NonZeroU32::new(model.n_ctx_train().max(32_768));
    let context_params = LlamaContextParams::default()
        .with_n_ctx(context_size)
        .with_n_batch(N_BATCH as u32)
        .with_n_threads(num_threads)
        .with_n_threads_batch(num_threads);
    let registry = crate::runtime::registry_read();
    let mut context = model
        .new_context(backend, context_params)
        .map_err(|error| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("Failed to create llama.cpp inference context: {error}"),
            )
        })?;
    drop(registry);

    let chunks = mtmd
        .tokenize(
            MtmdInputText {
                text: prompt.to_string(),
                add_special,
                parse_special: true,
            },
            &[&audio],
        )
        .map_err(|error| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!("Failed to tokenize llama.cpp ASR audio prompt: {error}"),
            )
        })?;
    let n_past = chunks
        .eval_chunks(mtmd, &mut context, 0, 0, N_BATCH, true)
        .map_err(|error| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("Failed to evaluate llama.cpp ASR audio: {error}"),
            )
        })?;
    observer.on_progress(progress_span.ingest());

    let mut sampler = LlamaSampler::greedy();
    let mut decoder = encoding_rs::UTF_8.new_decoder();
    let mut piece_bytes = Vec::new();
    let mut piece = String::new();
    let mut generated = String::new();
    let segment_id = uuid::Uuid::new_v4().to_string();
    let mut emitted_partial = false;
    let mut generated_tokens = 0usize;
    let available = context.n_ctx().saturating_sub(n_past.max(0) as u32) as usize;
    let generation_limit = MAX_GENERATED_TOKENS.min(available);
    let generation_end = n_past.saturating_add(i32::try_from(generation_limit).unwrap_or(i32::MAX));
    for token_position in n_past..generation_end {
        if observer.is_cancelled() {
            return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
        }
        let token = sampler.sample(&context, -1);
        if model.vocab().is_eog(token) {
            break;
        }
        sampler.accept(token);
        piece_bytes.clear();
        model
            .vocab()
            .token_to_piece_into(token, &mut piece_bytes, false, None);
        crate::decode_piece_into(&mut decoder, &piece_bytes, &mut piece);
        generated.push_str(&piece);
        generated_tokens = generated_tokens.saturating_add(1);
        if generated_tokens.is_multiple_of(8) {
            observer.on_progress(progress_span.generation(generated_tokens));
            emit_partial_transcript(observer, language_forced, &segment_id, segment, &generated);
            emitted_partial = true;
        }

        let mut batch = LlamaBatch::new(1, 1);
        if let Err(error) = batch.add(token, token_position, &[0], true) {
            if emitted_partial {
                observer.on_transcript_update(&TranscriptUpdate {
                    remove_ids: vec![segment_id],
                    upsert_segments: Vec::new(),
                });
            }
            return Err(AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("Failed to prepare llama.cpp decode batch: {error}"),
            ));
        }
        if let Err(error) = context.decode(&mut batch) {
            if emitted_partial {
                observer.on_transcript_update(&TranscriptUpdate {
                    remove_ids: vec![segment_id],
                    upsert_segments: Vec::new(),
                });
            }
            return Err(AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("llama.cpp token generation failed: {error}"),
            ));
        }
    }

    if generated_tokens >= generation_limit {
        log::warn!(
            "[BatchASR] generation_limit instance_id={diagnostic_id} index={segment_index} start_s={:.3} duration_s={:.3} generated_tokens={generated_tokens} limit={generation_limit}",
            segment.start_time,
            segment.duration
        );
    }
    let text = parse_qwen3_asr_output(&generated);
    if text.is_empty() {
        if emitted_partial {
            observer.on_transcript_update(&TranscriptUpdate {
                remove_ids: vec![segment_id],
                upsert_segments: Vec::new(),
            });
        }
        log::debug!(
            "[BatchASR] slice_skipped instance_id={diagnostic_id} engine=llama-cpp start_s={:.3} duration_s={:.3} reason=empty_recognition",
            segment.start_time,
            segment.duration
        );
        return Ok(None);
    }
    let mut segment_result = TranscriptSegment {
        id: segment_id,
        text,
        start: f64::from(segment.start_time),
        end: f64::from(segment.end_time()),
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
    ensure_transcript_segment_timing(&mut segment_result);
    Ok(Some(segment_result))
}

fn emit_partial_transcript(
    observer: &dyn BatchTranscriptionObserver,
    language_forced: bool,
    segment_id: &str,
    segment: &AudioSegmentRange,
    generated: &str,
) {
    let text = parse_qwen3_asr_partial_output(generated, language_forced);
    if text.is_empty() {
        return;
    }

    let mut partial = TranscriptSegment {
        id: segment_id.to_string(),
        text,
        start: f64::from(segment.start_time),
        end: f64::from(segment.end_time()),
        is_final: false,
        timing: None,
        tokens: None,
        timestamps: None,
        durations: None,
        translation: None,
        draft_translation: None,
        speaker: None,
        speaker_attribution: None,
    };
    ensure_transcript_segment_timing(&mut partial);
    observer.on_transcript_update(&TranscriptUpdate {
        remove_ids: Vec::new(),
        upsert_segments: vec![partial],
    });
}

const BATCH_PROGRESS_START: f32 = 10.0;
const BATCH_PROGRESS_SPAN: f32 = 85.0;
const INGEST_FRACTION: f32 = 0.25;
const TOKEN_SCALE: f32 = 160.0;

#[derive(Clone, Copy, Debug)]
struct WeightedSegmentSpan {
    start: f32,
    end: f32,
}

impl WeightedSegmentSpan {
    fn ingest(self) -> f32 {
        self.start + (self.end - self.start) * INGEST_FRACTION
    }

    fn generation(self, generated_tokens: usize) -> f32 {
        let curve = (1.0 - (-(generated_tokens as f32) / TOKEN_SCALE).exp()).clamp(0.0, 1.0);
        let frac = INGEST_FRACTION + (1.0 - INGEST_FRACTION) * curve;
        (self.start + (self.end - self.start) * frac).min(self.end)
    }

    fn completed(self) -> f32 {
        self.end
    }
}

fn build_weighted_segment_spans(segments: &[AudioSegmentRange]) -> Vec<WeightedSegmentSpan> {
    if segments.is_empty() {
        return Vec::new();
    }
    let total_duration: f32 = segments.iter().map(|seg| seg.duration.max(0.0)).sum();
    let use_uniform = total_duration <= 0.0;
    let count = segments.len() as f32;
    let mut spans = Vec::with_capacity(segments.len());
    let mut cursor = BATCH_PROGRESS_START;
    for (idx, seg) in segments.iter().enumerate() {
        let weight = if use_uniform {
            1.0 / count
        } else {
            seg.duration.max(0.0) / total_duration
        };
        let end = if idx + 1 == segments.len() {
            BATCH_PROGRESS_START + BATCH_PROGRESS_SPAN
        } else {
            (cursor + weight * BATCH_PROGRESS_SPAN).min(BATCH_PROGRESS_START + BATCH_PROGRESS_SPAN)
        };
        spans.push(WeightedSegmentSpan { start: cursor, end });
        cursor = end;
    }
    spans
}

/// Progress after audio ingestion for a segment completes (uniform fallback helper).
#[cfg(test)]
fn audio_ingest_progress(segment_index: usize, segment_total: usize) -> f32 {
    let total = segment_total.max(1) as f32;
    let index = segment_index.min(segment_total.max(1) - 1) as f32;
    let seg_span = BATCH_PROGRESS_SPAN / total;
    let seg_start = BATCH_PROGRESS_START + index * seg_span;
    WeightedSegmentSpan {
        start: seg_start,
        end: seg_start + seg_span,
    }
    .ingest()
}

/// Progress during autoregressive token generation for a segment (uniform fallback helper).
#[cfg(test)]
fn llama_generation_progress(
    generated_tokens: usize,
    segment_index: usize,
    segment_total: usize,
) -> f32 {
    let total = segment_total.max(1) as f32;
    let index = segment_index.min(segment_total.max(1) - 1) as f32;
    let seg_span = BATCH_PROGRESS_SPAN / total;
    let seg_start = BATCH_PROGRESS_START + index * seg_span;
    WeightedSegmentSpan {
        start: seg_start,
        end: seg_start + seg_span,
    }
    .generation(generated_tokens)
}

/// Progress when a segment has completely finished (uniform fallback helper).
#[cfg(test)]
fn segment_completed_progress(segment_index: usize, segment_total: usize) -> f32 {
    let total = segment_total.max(1) as f32;
    let index = segment_index.min(segment_total.max(1) - 1) as f32;
    let seg_span = BATCH_PROGRESS_SPAN / total;
    BATCH_PROGRESS_START + (index + 1.0) * seg_span
}

const MAX_LLAMA_NETWORK_STREAM_SECONDS: usize = 6 * 3600;
const MAX_FFMPEG_STDERR_BYTES: usize = 64 * 1024;

fn format_decode_target(path: &Path, is_url: bool) -> String {
    if is_url {
        sona_core::runtime::logging::redacted_endpoint(path.to_string_lossy().trim())
    } else {
        path.display().to_string()
    }
}

fn sanitize_ffmpeg_stderr(stderr: &str) -> String {
    sona_core::runtime::logging::sanitize_log_text(stderr)
        .chars()
        .take(1024)
        .collect()
}

fn configure_ffmpeg_decode_command(
    command: &mut Command,
    path: &Path,
    sample_rate: u32,
    is_url: bool,
    stream_input_options: Option<&sona_core::ports::asr::StreamInputOptions>,
) {
    command.arg("-loglevel").arg("error");
    if is_url {
        let path_str = path.to_string_lossy();
        let trimmed = path_str.trim();
        let lower = trimmed.to_ascii_lowercase();
        command.arg("-nostdin");
        if lower.starts_with("http://") || lower.starts_with("https://") {
            if let Some(ua) = stream_input_options
                .and_then(|opts| opts.user_agent.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                command.arg("-user_agent").arg(ua);
            }
            command
                .arg("-reconnect")
                .arg("1")
                .arg("-reconnect_streamed")
                .arg("1")
                .arg("-reconnect_on_network_error")
                .arg("1")
                .arg("-reconnect_delay_max")
                .arg("5")
                .arg("-rw_timeout")
                .arg("15000000");
        } else if lower.starts_with("rtsp://") {
            command
                .arg("-rtsp_transport")
                .arg("tcp")
                .arg("-timeout")
                .arg("15000000")
                .arg("-rw_timeout")
                .arg("15000000");
        } else if lower.starts_with("rtmp://") {
            command.arg("-rw_timeout").arg("15000000");
        }
        if let Some(offset_s) = stream_input_options
            .and_then(|opts| opts.start_offset_seconds)
            .filter(|v| v.is_finite() && *v > 0.0)
        {
            command.arg("-ss").arg(format!("{offset_s:.3}"));
        }
        command.arg("-i").arg(trimmed).arg("-vn");
        if let Some(idx) = stream_input_options.and_then(|opts| opts.audio_stream_index) {
            command.arg("-map").arg(format!("0:a:{idx}"));
        }
    } else {
        command.arg("-i").arg(path);
    }

    command
        .arg("-f")
        .arg("s16le")
        .arg("-acodec")
        .arg("pcm_s16le")
        .arg("-ar")
        .arg(sample_rate.to_string())
        .arg("-ac")
        .arg("1")
        .arg("-");
}

fn append_pcm_s16le_chunk(chunk: &[u8], carryover: &mut Option<u8>, samples: &mut Vec<f32>) {
    let mut slice = chunk;
    if let Some(prev) = carryover.take() {
        if let Some((&first, rest)) = slice.split_first() {
            samples.push(i16::from_le_bytes([prev, first]) as f32 / 32768.0);
            slice = rest;
        } else {
            *carryover = Some(prev);
            return;
        }
    }
    let (pairs, rem) = slice.as_chunks::<2>();
    samples.extend(
        pairs
            .iter()
            .map(|pair| i16::from_le_bytes(*pair) as f32 / 32768.0),
    );
    if let Some(&last) = rem.first() {
        *carryover = Some(last);
    }
}

fn terminate_ffmpeg_child(
    child: &mut std::process::Child,
    chunk_rx: std::sync::mpsc::Receiver<Result<Vec<u8>, std::io::Error>>,
    stdout_handle: std::thread::JoinHandle<()>,
    stderr_handle: Option<std::thread::JoinHandle<String>>,
) {
    let _ = child.kill();
    let _ = child.wait();
    drop(chunk_rx);
    let _ = stdout_handle.join();
    if let Some(handle) = stderr_handle {
        let _ = handle.join();
    }
}

fn read_ffmpeg_pcm_stream(
    mut child: std::process::Child,
    ffmpeg_path: &Path,
    target_label: &str,
    max_pcm_bytes: Option<usize>,
    observer: Option<&dyn BatchTranscriptionObserver>,
) -> Result<(Vec<f32>, String), AsrPortError> {
    let stdout = child.stdout.take().ok_or_else(|| {
        let _ = child.kill();
        let _ = child.wait();
        AsrPortError::runtime("Failed to open FFmpeg stdout pipe.")
    })?;
    let stderr = child.stderr.take();

    let stderr_handle = stderr.map(|mut err_pipe| {
        std::thread::spawn(move || {
            let mut collected = Vec::new();
            let mut buf = [0u8; 4096];
            while let Ok(n) = err_pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if collected.len() + n > MAX_FFMPEG_STDERR_BYTES {
                    let excess = (collected.len() + n) - MAX_FFMPEG_STDERR_BYTES;
                    if excess < collected.len() {
                        collected.drain(0..excess);
                    } else {
                        collected.clear();
                    }
                }
                collected.extend_from_slice(&buf[..n]);
            }
            String::from_utf8_lossy(&collected).trim().to_string()
        })
    });

    let (chunk_tx, chunk_rx) = std::sync::mpsc::sync_channel::<Result<Vec<u8>, std::io::Error>>(64);
    let stdout_handle = std::thread::spawn(move || {
        let mut reader = stdout;
        let mut buf = [0u8; 32 * 1024];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if chunk_tx.send(Ok(buf[..n].to_vec())).is_err() {
                        break;
                    }
                }
                Err(err) => {
                    let _ = chunk_tx.send(Err(err));
                    break;
                }
            }
        }
    });

    let mut samples = Vec::new();
    let mut carryover: Option<u8> = None;
    let mut total_pcm_bytes: usize = 0;

    loop {
        if observer.is_some_and(|obs| obs.is_cancelled()) {
            terminate_ffmpeg_child(&mut child, chunk_rx, stdout_handle, stderr_handle);
            return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
        }

        match chunk_rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(chunk)) => {
                if let Some(limit) = max_pcm_bytes
                    && total_pcm_bytes.saturating_add(chunk.len()) > limit
                {
                    terminate_ffmpeg_child(&mut child, chunk_rx, stdout_handle, stderr_handle);
                    return Err(AsrPortError::invalid_request(format!(
                        "Network stream {target_label} exceeded the maximum supported batch duration ({} hours). Use streaming transcription for unbounded live streams.",
                        MAX_LLAMA_NETWORK_STREAM_SECONDS / 3600
                    )));
                }
                total_pcm_bytes = total_pcm_bytes.saturating_add(chunk.len());
                append_pcm_s16le_chunk(&chunk, &mut carryover, &mut samples);
            }
            Ok(Err(err)) => {
                terminate_ffmpeg_child(&mut child, chunk_rx, stdout_handle, stderr_handle);
                return Err(AsrPortError::new(
                    AsrPortErrorKind::InvalidRequest,
                    format!("Failed to read decoded audio from {target_label}: {err}"),
                ));
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let _ = stdout_handle.join();
    let status = child.wait().map_err(|error| {
        AsrPortError::new(
            AsrPortErrorKind::FileSystem,
            format!(
                "Failed to wait for FFmpeg audio decoder {}: {error}",
                ffmpeg_path.display()
            ),
        )
    })?;
    let stderr_text = stderr_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let sanitized_stderr = sanitize_ffmpeg_stderr(&stderr_text);

    if !status.success() {
        return Err(AsrPortError::new(
            AsrPortErrorKind::InvalidRequest,
            format!("Failed to decode audio input {target_label}: {sanitized_stderr}"),
        ));
    }

    Ok((samples, sanitized_stderr))
}

fn is_ffmpeg_fatal_network_stderr(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("tls fatal alert")
        || lower.contains("connection reset by peer")
        || lower.contains("unexpected eof")
        || lower.contains("ended prematurely")
        || lower.contains("end of file")
        || lower.contains("http error 401")
        || lower.contains("http error 403")
        || lower.contains("http error 410")
        || lower.contains("server returned 401")
        || lower.contains("server returned 403")
        || lower.contains("server returned 410")
        || lower.contains("i/o error")
        || lower.contains("timed out")
}

fn validate_stream_decode(
    decoded_s: f64,
    sanitized_stderr: String,
    stream_input_options: Option<&sona_core::ports::asr::StreamInputOptions>,
) -> Result<(), AsrPortError> {
    let offset_s = stream_input_options
        .and_then(|opts| opts.start_offset_seconds)
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(0.0);
    let reached_s = offset_s + decoded_s;
    let expected_s = stream_input_options
        .and_then(|opts| opts.expected_duration_seconds)
        .filter(|v| v.is_finite() && *v > 0.0);
    let shortfall = expected_s.map(|exp| (exp - reached_s).max(0.0));
    let has_fatal_stderr = is_ffmpeg_fatal_network_stderr(&sanitized_stderr);
    let near_end = shortfall.is_some_and(|gap| gap <= 5.0);
    let severe_shortfall = expected_s
        .zip(shortfall)
        .is_some_and(|(exp, gap)| exp > 30.0 && gap > (exp * 0.05).max(15.0));
    if (has_fatal_stderr && !near_end) || severe_shortfall {
        let detail = if !sanitized_stderr.is_empty() {
            sanitized_stderr
        } else {
            format!(
                "decoded {:.1}s of expected {:.1}s",
                reached_s,
                expected_s.unwrap_or(0.0)
            )
        };
        // Decoding precedes inference. This entire PCM buffer is discarded on
        // error, so the only safe retry cursor is the start of this attempt.
        return Err(AsrPortError::runtime(format!(
            "Stream truncated at {reached_s:.3}s ({detail}) [resume_at_s={offset_s:.3}]"
        ))
        .with_code("STREAM_TRUNCATED"));
    }
    Ok(())
}

fn decode_audio_input(
    path: &Path,
    sample_rate: u32,
    ffmpeg_enabled: bool,
    custom_ffmpeg_path: Option<&Path>,
    stream_input_options: Option<&sona_core::ports::asr::StreamInputOptions>,
    observer: Option<&dyn BatchTranscriptionObserver>,
) -> Result<Vec<f32>, AsrPortError> {
    if observer.is_some_and(|obs| obs.is_cancelled()) {
        return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
    }
    let path_str = path.to_string_lossy();
    let is_url = sona_core::history::is_network_url(&path_str);
    let target_label = format_decode_target(path, is_url);
    if is_url && !ffmpeg_enabled {
        return Err(AsrPortError::invalid_request(format!(
            "Failed to decode network stream {target_label}: Network stream transcription with llama.cpp requires FFmpeg to be enabled in settings."
        )));
    }
    if ffmpeg_enabled {
        let ffmpeg_path = match resolve_ffmpeg_path(custom_ffmpeg_path) {
            Ok(p) if p.is_file() => p,
            Ok(p) => {
                let detail = if custom_ffmpeg_path.is_some_and(|p| !p.as_os_str().is_empty()) {
                    format!("custom FFmpeg path does not exist ({})", p.display())
                } else {
                    "system FFmpeg was not found".to_string()
                };
                return Err(AsrPortError::new(
                    AsrPortErrorKind::InvalidRequest,
                    format!(
                        "Failed to decode audio file {target_label}: FFmpeg decoder is enabled but {detail}. Please install FFmpeg or specify a valid executable path in settings, or disable FFmpeg to use the built-in decoder."
                    ),
                ));
            }
            Err(err) => {
                let detail = if custom_ffmpeg_path.is_some_and(|p| !p.as_os_str().is_empty()) {
                    format!("custom FFmpeg path is invalid: {err}")
                } else {
                    "system FFmpeg was not found".to_string()
                };
                return Err(AsrPortError::new(
                    AsrPortErrorKind::InvalidRequest,
                    format!(
                        "Failed to decode audio file {target_label}: FFmpeg decoder is enabled but {detail}. Please install FFmpeg or specify a valid executable path in settings, or disable FFmpeg to use the built-in decoder."
                    ),
                ));
            }
        };

        let mut command = Command::new(&ffmpeg_path);

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }

        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        configure_ffmpeg_decode_command(
            &mut command,
            path,
            sample_rate,
            is_url,
            stream_input_options,
        );

        let child = command.spawn().map_err(|error| {
            AsrPortError::new(
                AsrPortErrorKind::FileSystem,
                format!(
                    "Failed to run FFmpeg audio decoder {}: {error}",
                    ffmpeg_path.display()
                ),
            )
        })?;

        let max_pcm_bytes = if is_url {
            Some(
                MAX_LLAMA_NETWORK_STREAM_SECONDS
                    .saturating_mul(sample_rate as usize)
                    .saturating_mul(2),
            )
        } else {
            None
        };
        let (samples, sanitized_stderr) =
            read_ffmpeg_pcm_stream(child, &ffmpeg_path, &target_label, max_pcm_bytes, observer)?;

        if is_url {
            validate_stream_decode(
                samples.len() as f64 / sample_rate.max(1) as f64,
                sanitized_stderr,
                stream_input_options,
            )?;
        }

        if samples.is_empty() {
            return Err(AsrPortError::invalid_request(format!(
                "Decoded audio input contains no samples: {target_label}"
            )));
        }
        Ok(samples)
    } else {
        match sona_core::audio::decode_audio_file(path, sample_rate) {
            Ok(samples) if !samples.is_empty() => Ok(samples),
            Ok(_) => Err(AsrPortError::invalid_request(format!(
                "Decoded audio input contains no samples: {target_label}"
            ))),
            Err(sona_core::audio::AudioDecodeError::Io(io_err)) => Err(AsrPortError::new(
                AsrPortErrorKind::FileSystem,
                format!("Failed to read audio file {target_label}: {io_err}"),
            )),
            Err(builtin_err) => Err(AsrPortError::new(
                AsrPortErrorKind::InvalidRequest,
                format!(
                    "Failed to decode audio file {target_label}: built-in decoder cannot process this file ({builtin_err}). Enable FFmpeg in settings to support extended formats or use a supported format (MP3, WAV, M4A, AAC, FLAC, OGG)."
                ),
            )),
        }
    }
}

/// Engine-ready forms derived from a [`BatchTranscribePlan`] after option
/// validation.
#[derive(Debug)]
struct ValidatedOptions {
    hotwords: Vec<String>,
    /// Trained Qwen3-ASR prefill name; `None` lets the model auto-detect.
    language_prefill: Option<&'static str>,
    /// Resolved GPU offload intent for this run.
    gpu_offload: GpuOffload,
}

/// Error returned by public `llama.cpp` runtime & CUDA backend operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlamaRuntimeError(String);

impl LlamaRuntimeError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for LlamaRuntimeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LlamaRuntimeError {}

/// Concrete ggml execution backend selected for llama.cpp model loading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LlamaGpuBackend {
    Cpu,
    Cuda,
    Metal,
    Vulkan,
}

impl LlamaGpuBackend {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Cuda => "cuda",
            Self::Metal => "metal",
            Self::Vulkan => "vulkan",
        }
    }

    pub const fn is_gpu(&self) -> bool {
        !matches!(self, Self::Cpu)
    }

    fn matches_ggml_backend_name(&self, backend_name: &str) -> bool {
        let lower = backend_name.trim().to_ascii_lowercase();
        match self {
            Self::Cpu => lower == "cpu",
            Self::Cuda => lower.starts_with("cuda"),
            Self::Metal => lower == "metal",
            Self::Vulkan => lower == "vulkan",
        }
    }
}

/// GPU offload request resolved from the engine-neutral `gpu_acceleration`
/// value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GpuOffload {
    Disabled,
    Enabled(LlamaGpuBackend),
    /// Decide at model-load time from the devices the linked runtime exposes.
    Auto,
}

pub(crate) fn select_preferred_gpu_device_indices(
    devices: &[llama_cpp_2::LlamaBackendDevice],
    backend_kind: LlamaGpuBackend,
) -> Vec<usize> {
    if !backend_kind.is_gpu() {
        return Vec::new();
    }
    let discrete: Vec<usize> = devices
        .iter()
        .filter(|device| {
            device.device_type == llama_cpp_2::LlamaBackendDeviceType::Gpu
                && backend_kind.matches_ggml_backend_name(&device.backend)
        })
        .map(|device| device.index)
        .collect();
    if !discrete.is_empty() {
        return discrete;
    }
    devices
        .iter()
        .filter(|device| {
            device.device_type == llama_cpp_2::LlamaBackendDeviceType::IntegratedGpu
                && backend_kind.matches_ggml_backend_name(&device.backend)
        })
        .map(|device| device.index)
        .collect()
}

pub(crate) fn cuda_ggml_backend_library_name() -> Option<&'static str> {
    match std::env::consts::OS {
        "windows" => Some("ggml-cuda.dll"),
        "linux" => Some("libggml-cuda.so"),
        _ => None,
    }
}

/// Refresh addon availability without registering CUDA until a model needs it.
pub fn reload_cuda_backend() -> Result<bool, LlamaRuntimeError> {
    Ok(crate::runtime::refresh_cuda())
}

/// Unloads a dynamically loaded `ggml-cuda` backend registration when no cached
/// models still hold active references to CUDA buffers.
/// Returns `Ok(true)` if unloaded or nothing was loaded, and `Ok(false)` if active
/// models still retain leases (caller should advise restarting).
pub fn unload_cuda_backend() -> Result<bool, LlamaRuntimeError> {
    prune_idle_llama_models();
    crate::llm::prune_idle_llm_models();

    let has_active_asr = MODEL_CACHE
        .get()
        .and_then(|m| m.lock().ok())
        .is_some_and(|cache| {
            cache
                .keys()
                .any(|(_, backend_kind, _)| *backend_kind == LlamaGpuBackend::Cuda)
        });
    if has_active_asr || crate::llm::has_active_cuda_models() || any_live_cuda_llama_models() {
        return Ok(false);
    }

    crate::runtime::unload_cuda();
    Ok(true)
}

/// Returns the cached results of crash-isolated capability checks.
pub fn gpu_backend_capabilities() -> EngineGpuBackends {
    crate::runtime::capabilities()
}

/// Whether at least one GPU backend passed its capability check.
pub fn gpu_backend_available() -> bool {
    [
        LlamaGpuBackend::Cuda,
        LlamaGpuBackend::Metal,
        LlamaGpuBackend::Vulkan,
    ]
    .into_iter()
    .any(crate::runtime::available)
}

/// Full-offload layer count; every supported model fits comfortably in the
/// VRAM implied by any present accelerator.
pub(crate) const GPU_OFFLOAD_ALL_LAYERS: u32 = u32::MAX;

/// Parses a `gpu_acceleration` config string with caller-supplied behavior when
/// `None` or empty, delegating normalization and legacy aliases (`directml` -> `auto`,
/// `coreml` -> `metal`) to `sona_core::runtime::gpu::resolve_gpu_acceleration`.
pub(crate) fn parse_gpu_offload(
    value: Option<&str>,
    default_when_unset: GpuOffload,
) -> Result<GpuOffload, String> {
    let trimmed = value.map(str::trim).filter(|v| !v.is_empty());
    let Some(raw) = trimmed else {
        return Ok(default_when_unset);
    };
    let resolved = sona_core::runtime::gpu::resolve_gpu_acceleration(Some(raw.to_string()))
        .map_err(|err| err.message)?;
    match resolved.as_deref() {
        Some("cpu") => Ok(GpuOffload::Disabled),
        Some("auto") | None => Ok(GpuOffload::Auto),
        Some("cuda") => Ok(GpuOffload::Enabled(LlamaGpuBackend::Cuda)),
        Some("metal") => Ok(GpuOffload::Enabled(LlamaGpuBackend::Metal)),
        Some("vulkan") => Ok(GpuOffload::Enabled(LlamaGpuBackend::Vulkan)),
        Some(other) => Err(format!(
            "Unsupported gpu_acceleration '{other}'; expected 'auto', 'cpu', 'cuda', 'metal', or 'vulkan'."
        )),
    }
}

fn select_auto_gpu_backend(caps: &EngineGpuBackends) -> LlamaGpuBackend {
    if caps.cuda {
        LlamaGpuBackend::Cuda
    } else if caps.metal {
        LlamaGpuBackend::Metal
    } else if caps.vulkan {
        LlamaGpuBackend::Vulkan
    } else {
        LlamaGpuBackend::Cpu
    }
}

/// Resolves effective `(backend, n_gpu_layers, gpu_active)` from [`GpuOffload`].
/// Explicit requests never silently cross over to another GPU backend; if the
/// requested backend is unavailable, they fall back to CPU (`n_gpu_layers = 0`).
pub(crate) fn resolve_effective_gpu_target(offload: GpuOffload) -> (LlamaGpuBackend, u32, bool) {
    resolve_target(offload, crate::runtime::available)
}

fn resolve_target(
    offload: GpuOffload,
    mut available: impl FnMut(LlamaGpuBackend) -> bool,
) -> (LlamaGpuBackend, u32, bool) {
    use LlamaGpuBackend::*;
    let selected = match offload {
        GpuOffload::Disabled => Cpu,
        GpuOffload::Enabled(kind) if kind.is_gpu() && available(kind) => kind,
        GpuOffload::Enabled(_) => Cpu,
        GpuOffload::Auto => [Cuda, Metal, Vulkan]
            .into_iter()
            .find(|kind| available(*kind))
            .unwrap_or(Cpu),
    };
    if selected.is_gpu() {
        (selected, GPU_OFFLOAD_ALL_LAYERS, true)
    } else {
        (Cpu, 0, false)
    }
}

/// Builds `LlamaModelParams` restricted via `with_devices` to the requested
/// `gpu_backend`. If `gpu_backend` is `Cpu` or has no matching ggml devices,
/// clamps cleanly to CPU (`n_gpu_layers = 0`).
pub fn model_params_for_backend(
    n_gpu_layers: u32,
    gpu_backend: LlamaGpuBackend,
) -> Result<(LlamaModelParams, LlamaGpuBackend, u32), LlamaRuntimeError> {
    if n_gpu_layers > 0 && gpu_backend.is_gpu() {
        let params = crate::runtime::bind_devices(gpu_backend, |indices| {
            // Reserve the final slot for the required null terminator.
            let limit = llama_cpp_2::max_devices()
                .min(llama_cpp_2::model::params::LLAMA_CPP_MAX_DEVICES - 1);
            let indices = &indices[..indices.len().min(limit)];
            LlamaModelParams::default()
                .with_n_gpu_layers(n_gpu_layers)
                .with_devices(indices)
                .map_err(|error| {
                    LlamaRuntimeError::new(format!(
                        "Failed to bind {} devices {indices:?}: {error}",
                        gpu_backend.as_str()
                    ))
                })
        })?;
        if let Some(params) = params {
            return Ok((params, gpu_backend, n_gpu_layers));
        }
        log::warn!(
            "[llama-cpp] {} unavailable at model load, using CPU",
            gpu_backend.as_str()
        );
    }
    // In the pinned wrapper an empty slice supplies a non-null, null-terminated
    // list. A null devices pointer would ask llama.cpp to enumerate all GPUs.
    let params = LlamaModelParams::default()
        .with_n_gpu_layers(0)
        .with_devices(&[])
        .map_err(|error| LlamaRuntimeError::new(error.to_string()))?;
    Ok((params, LlamaGpuBackend::Cpu, 0))
}

/// Load exactly the backend in the cache key. A failed GPU activation must
/// return to the caller's CPU retry path, so the cache and inference agree.
/// Hold a CUDA load lease before taking a model cache lock and through this call.
pub fn load_llama_model(
    backend: &LlamaBackend,
    path: &Path,
    kind: LlamaGpuBackend,
    layers: u32,
) -> Result<Arc<LlamaModel>, LlamaRuntimeError> {
    let (params, actual, actual_layers) = model_params_for_backend(layers, kind)?;
    if (actual, actual_layers) != (kind, layers) {
        return Err(LlamaRuntimeError::new(format!(
            "{} unavailable at model load",
            kind.as_str()
        )));
    }
    let _registry = crate::runtime::registry_read();
    let model = Arc::new(
        LlamaModel::load_from_file(backend, path, &params).map_err(|e| {
            LlamaRuntimeError::new(format!(
                "Failed to load llama.cpp model {}: {e}",
                path.display()
            ))
        })?,
    );
    if kind == LlamaGpuBackend::Cuda {
        register_active_cuda_model(&model);
    }
    Ok(model)
}

/// Resolves which concrete backend ASR should use, logging a fallback warning
/// when an explicit GPU acceleration backend was requested without availability.
pub(crate) fn resolve_asr_gpu_offload(offload: GpuOffload) -> LlamaGpuBackend {
    let (backend, _n_gpu_layers, gpu_active) = resolve_effective_gpu_target(offload);
    if let GpuOffload::Enabled(requested) = offload
        && !gpu_active
    {
        log::warn!(
            "[llama-cpp] GPU backend '{}' requested for ASR, but it is unavailable; llama.cpp will fall back to CPU",
            requested.as_str()
        );
    }
    backend
}

/// Resolves a `gpu_acceleration` config value into `(backend, n_gpu_layers, gpu_active)`
/// for llama.cpp model loading.
pub(crate) fn resolve_gpu_offload_target_with_probe(
    gpu_acceleration: Option<&str>,
    default_auto: bool,
) -> Result<(LlamaGpuBackend, u32, bool), String> {
    let default_offload = if default_auto {
        GpuOffload::Auto
    } else {
        GpuOffload::Disabled
    };
    let parsed = parse_gpu_offload(gpu_acceleration, default_offload)?;
    let (backend, n_gpu_layers, gpu_active) = resolve_effective_gpu_target(parsed);
    if let GpuOffload::Enabled(requested) = parsed
        && !gpu_active
    {
        log::warn!(
            "[llama-cpp] gpu_acceleration={:?} requested '{}' backend, but it is unavailable; llama.cpp will fall back to CPU",
            gpu_acceleration,
            requested.as_str()
        );
    }
    Ok((backend, n_gpu_layers, gpu_active))
}

/// Returns the active execution provider label (`"cuda"`, `"vulkan"`, `"metal"`, or `"cpu"`)
/// for a specific resolved [`LlamaGpuBackend`].
pub fn effective_llama_execution_provider_for_backend(
    n_gpu_layers: u32,
    gpu_backend: LlamaGpuBackend,
) -> &'static str {
    if n_gpu_layers > 0 && gpu_backend.is_gpu() {
        llama_execution_provider_for_backend(n_gpu_layers, Some(gpu_backend.as_str()))
    } else {
        "cpu"
    }
}

/// Returns the active execution provider label when layers are requested for offload
/// and ggml has a non-CPU GPU/iGPU backend registered; otherwise returns `"cpu"`.
pub fn effective_llama_execution_provider(n_gpu_layers: u32) -> &'static str {
    if n_gpu_layers == 0 {
        return "cpu";
    }
    let selected = select_auto_gpu_backend(&crate::runtime::registered_capabilities());
    effective_llama_execution_provider_for_backend(n_gpu_layers, selected)
}

/// Returns the effective GPU offload ratio, reporting `0.0` when ggml has no
/// registered non-CPU GPU/iGPU backend.
pub fn effective_llama_gpu_offload_ratio(n_gpu_layers: u32, model_n_layer: u32) -> f64 {
    if n_gpu_layers == 0 {
        return 0.0;
    }
    let caps = crate::runtime::registered_capabilities();
    if caps.cuda || caps.vulkan || caps.metal {
        llama_gpu_offload_ratio(n_gpu_layers, model_n_layer)
    } else {
        0.0
    }
}

pub(crate) fn resolve_gpu_offload(value: Option<&str>) -> Result<GpuOffload, AsrPortError> {
    parse_gpu_offload(value, GpuOffload::Auto).map_err(|_| {
        let other = value.map(str::trim).unwrap_or_default();
        AsrPortError::new(
            AsrPortErrorKind::Unsupported,
            format!(
                "llama.cpp batch transcription supports gpu_acceleration 'auto', 'cpu', 'cuda', 'metal', or 'vulkan'; got '{other}'."
            ),
        )
    })
}

fn validate_supported_options(
    plan: &BatchTranscribePlan,
) -> Result<ValidatedOptions, AsrPortError> {
    let mut unsupported = Vec::new();
    if plan.enable_itn {
        unsupported.push("enable_itn");
    }
    if plan.speaker_processing.is_some() {
        unsupported.push("speaker processing");
    }
    if !unsupported.is_empty() {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Unsupported,
            format!(
                "llama.cpp batch transcription does not yet support: {}.",
                unsupported.join(", ")
            ),
        ));
    }

    let gpu_requested = resolve_gpu_offload(plan.gpu_acceleration.as_deref())?;

    let language_prefill = match plan.model_type.as_str() {
        MODEL_TYPE_QWEN3_ASR | MODEL_TYPE_CONFUCIUS4_R2T2 => qwen3_asr_language(&plan.language)?,
        other => {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Unsupported,
                format!("Unknown llama.cpp batch ASR model type '{other}'."),
            ));
        }
    };

    let hotwords = normalize_hotwords(
        plan.hotwords.as_deref().unwrap_or_default(),
        QWEN3_ASR_HOTWORDS_MAX_CHARS,
    );

    Ok(ValidatedOptions {
        hotwords,
        language_prefill,
        gpu_offload: gpu_requested,
    })
}

pub(crate) fn get_llama_backend() -> Result<&'static LlamaBackend, String> {
    crate::ensure_windows_runtime_dlls();
    let result = BACKEND.get_or_init(|| {
        llama_cpp_2::send_logs_to_tracing(llama_cpp_2::LogOptions::default());
        // With `dynamic-backends`, register the best CPU variant *before*
        // `LlamaBackend::init()` so `llama_backend_init()` does not invoke
        // `ggml_backend_load_all()` and bypass isolated GPU discovery.
        crate::backend_loader::load_dynamic_cpu_backend_if_needed()
            .map_err(|e| format!("CPU backend initialization failed: {e}"))?;
        LlamaBackend::init().map_err(|error| error.to_string())
    });
    result.as_ref().map_err(|error| error.clone())
}

pub(crate) fn backend() -> Result<&'static LlamaBackend, AsrPortError> {
    get_llama_backend().map_err(|error| {
        AsrPortError::new(
            AsrPortErrorKind::Unavailable,
            format!("Failed to initialize llama.cpp backend: {error}"),
        )
    })
}

/// Loads the model and multimodal projector. `n_gpu_layers` and device selection
/// are explicit so CPU and backend-isolated runs stay strictly on the resolved backend.
pub(crate) fn init_inference(
    backend: &'static LlamaBackend,
    model_path: &Path,
    mmproj_path: &Path,
    num_threads: i32,
    gpu_backend: LlamaGpuBackend,
) -> Result<(Arc<LlamaModel>, MtmdContext, TouchOnDrop), AsrPortError> {
    let (model, mtmd, _, touch) =
        init_inference_with_backend(backend, model_path, mmproj_path, num_threads, gpu_backend)?;
    Ok((model, mtmd, touch))
}

fn init_inference_with_backend(
    backend: &'static LlamaBackend,
    model_path: &Path,
    mmproj_path: &Path,
    num_threads: i32,
    gpu_backend: LlamaGpuBackend,
) -> Result<(Arc<LlamaModel>, MtmdContext, LlamaGpuBackend, TouchOnDrop), AsrPortError> {
    crate::ensure_windows_runtime_dlls();
    let requested_layers = if gpu_backend.is_gpu() {
        GPU_OFFLOAD_ALL_LAYERS
    } else {
        0
    };
    let _cuda_load_guard = (gpu_backend == LlamaGpuBackend::Cuda).then(begin_cuda_model_load);
    let (model, effective_backend, touch) =
        load_model(backend, model_path, gpu_backend, requested_layers)?;
    let use_gpu = effective_backend.is_gpu();
    let mtmd_params = MtmdContextParams {
        use_gpu,
        n_threads: num_threads,
        ..MtmdContextParams::default()
    };
    let mmproj = path_to_str(mmproj_path, "mmproj")?;
    let _registry = crate::runtime::registry_read();
    let mtmd = MtmdContext::init_from_file(mmproj, &model, &mtmd_params).map_err(|error| {
        AsrPortError::new(
            AsrPortErrorKind::Model,
            format!(
                "Failed to initialize llama.cpp ASR mmproj {}: {error}",
                mmproj_path.display()
            ),
        )
    })?;
    Ok((model, mtmd, effective_backend, touch))
}

pub(crate) fn init_inference_with_fallback(
    backend: &'static LlamaBackend,
    model_path: &Path,
    mmproj_path: &Path,
    num_threads: i32,
    gpu_backend: LlamaGpuBackend,
) -> Result<(Arc<LlamaModel>, MtmdContext, bool, TouchOnDrop), AsrPortError> {
    let enable_gpu = gpu_backend.is_gpu();
    match init_inference_with_backend(backend, model_path, mmproj_path, num_threads, gpu_backend) {
        Ok((model, mtmd, effective_backend, touch)) => {
            Ok((model, mtmd, effective_backend.is_gpu(), touch))
        }
        Err(error) if enable_gpu => {
            log::warn!(
                "llama.cpp {} GPU offload failed; retrying on CPU: {error}",
                gpu_backend.as_str()
            );
            let (model, mtmd, effective_backend, touch) = init_inference_with_backend(
                backend,
                model_path,
                mmproj_path,
                num_threads,
                LlamaGpuBackend::Cpu,
            )?;
            Ok((model, mtmd, effective_backend.is_gpu(), touch))
        }
        Err(error) => Err(error),
    }
}

fn load_model(
    backend: &LlamaBackend,
    model_path: &Path,
    gpu_backend: LlamaGpuBackend,
    n_gpu_layers: u32,
) -> Result<(Arc<LlamaModel>, LlamaGpuBackend, TouchOnDrop), AsrPortError> {
    let canonical_path = model_path.canonicalize().map_err(|error| {
        AsrPortError::new(
            AsrPortErrorKind::FileSystem,
            format!(
                "Failed to resolve llama.cpp model path {}: {error}",
                model_path.display()
            ),
        )
    })?;
    let cache_key = (canonical_path, gpu_backend, n_gpu_layers);
    let model_entry_id = format!(
        "llama_asr:{}:{}:{}",
        cache_key.0.display(),
        cache_key.1.as_str(),
        cache_key.2
    );
    let cache = MODEL_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut cache = cache.lock().map_err(|_| {
        AsrPortError::new(
            AsrPortErrorKind::Runtime,
            "llama.cpp model cache lock was poisoned.",
        )
    })?;
    if let Some(entry) = cache.get(&cache_key) {
        *entry.last_used_at.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        ModelMemoryRegistry::global().touch_model(&model_entry_id);
        return Ok((
            Arc::clone(&entry.model),
            gpu_backend,
            TouchOnDrop(Arc::clone(&entry.last_used_at)),
        ));
    }

    // Intentionally evict unleased idle models before loading a different model to avoid
    // peak-VRAM OOM across large GGUF weights, independent of the idle TTL policy.
    cache.retain(|k, entry| k == &cache_key || Arc::strong_count(&entry.model) > 1);

    let registry = ModelMemoryRegistry::global();
    let window = registry.begin_load_window();
    let model = load_llama_model(backend, &cache_key.0, gpu_backend, n_gpu_layers)
        .map_err(|error| AsrPortError::new(AsrPortErrorKind::Model, error.to_string()))?;
    let file_size_mb = path_size_mb(&cache_key.0);
    let gpu_offload_ratio = llama_gpu_offload_ratio(n_gpu_layers, model.n_layer());
    let exec_provider = effective_llama_execution_provider_for_backend(n_gpu_layers, gpu_backend);
    log::info!(
        "[llama-cpp] loaded ASR model path={} requested_n_gpu_layers={} effective_provider={} gpu_offload_ratio={:.2}",
        cache_key.0.display(),
        n_gpu_layers,
        exec_provider,
        gpu_offload_ratio
    );
    let measured = registry.finish_load_window(
        window,
        &ModelMemoryEstimationHint {
            execution_provider: exec_provider.to_string(),
            uses_mmap: true,
            file_size_mb,
            kv_cache_estimate_mb: Some(128.0),
            gpu_offload_ratio: Some(gpu_offload_ratio),
        },
    );
    let guard = registry.register_model(RegisteredModelSpec {
        id: model_entry_id.clone(),
        family: ModelFamily::AsrBatch,
        display_name: cache_key
            .0
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Llama ASR")
            .to_string(),
        model_path: cache_key.0.to_string_lossy().into_owned(),
        execution_provider: exec_provider.to_string(),
        uses_mmap: true,
        file_size_mb,
        ram_delta_mb: measured.ram_delta_mb,
        vram_delta_mb: measured.vram_delta_mb,
        estimated_ram_mb: measured.estimated_ram_mb,
        estimated_vram_mb: measured.estimated_vram_mb,
        attribution_confidence: measured.attribution_confidence,
        active_leases: None,
        lease_counter: Some(LeaseCounter::from_arc_refs(&model)),
        default_leases: 0,
    });
    let last_used_at = Arc::new(Mutex::new(Instant::now()));
    cache.insert(
        cache_key,
        GuardedLlamaModel {
            model: Arc::clone(&model),
            model_entry_id,
            last_used_at: Arc::clone(&last_used_at),
            _memory_guard: guard,
        },
    );
    Ok((model, gpu_backend, TouchOnDrop(last_used_at)))
}

fn should_retain_llama_model(
    strong_count: usize,
    idle_elapsed: Duration,
    max_idle: Option<Duration>,
) -> bool {
    if strong_count > 1 {
        return true;
    }
    if let Some(ttl) = max_idle
        && idle_elapsed < ttl
    {
        return true;
    }
    false
}

/// Prunes unleased idle llama.cpp ASR models according to `max_idle`.
///
/// Drops evicted models outside the cache mutex and returns their memory summaries.
pub fn prune_idle_llama_models_with_policy(max_idle: Option<Duration>) -> Vec<EvictedModelSummary> {
    let evicted = {
        let Some(cache) = MODEL_CACHE.get() else {
            return Vec::new();
        };
        let Ok(mut cache) = cache.lock() else {
            return Vec::new();
        };
        let keys_to_remove: Vec<ModelCacheKey> = cache
            .iter()
            .filter_map(|(key, entry)| {
                let idle_elapsed = entry
                    .last_used_at
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .elapsed();
                let retain = should_retain_llama_model(
                    Arc::strong_count(&entry.model),
                    idle_elapsed,
                    max_idle,
                );
                (!retain).then(|| key.clone())
            })
            .collect();
        let mut dropped = Vec::with_capacity(keys_to_remove.len());
        for key in keys_to_remove {
            if let Some(entry) = cache.remove(&key) {
                dropped.push(entry);
            }
        }
        dropped
    };

    let registry = ModelMemoryRegistry::global();
    let summaries: Vec<EvictedModelSummary> = evicted
        .iter()
        .map(|entry| {
            registry
                .entry_summary_for_id(&entry.model_entry_id)
                .unwrap_or(EvictedModelSummary {
                    id: entry.model_entry_id.clone(),
                    family: ModelFamily::AsrBatch,
                    display_name: entry.model_entry_id.clone(),
                    estimated_ram_mb: None,
                    estimated_vram_mb: None,
                })
        })
        .collect();
    drop(evicted);
    summaries
}

/// Prunes a specific llama.cpp ASR model from the cache only if it currently has no
/// active or live-prepared leases (`strong_count <= 1`), leaving unrelated idle batch models intact.
pub(crate) fn prune_idle_llama_model_if_unleased(target: &std::sync::Weak<LlamaModel>) {
    let evicted = {
        let Some(cache) = MODEL_CACHE.get() else {
            return;
        };
        let Ok(mut cache) = cache.lock() else {
            return;
        };
        let target_ptr = target.as_ptr();
        let keys_to_remove: Vec<ModelCacheKey> = cache
            .iter()
            .filter(|(_, entry)| {
                std::ptr::eq(Arc::as_ptr(&entry.model), target_ptr)
                    && Arc::strong_count(&entry.model) <= 1
            })
            .map(|(key, _)| key.clone())
            .collect();
        let mut dropped = Vec::with_capacity(keys_to_remove.len());
        for key in keys_to_remove {
            if let Some(entry) = cache.remove(&key) {
                dropped.push(entry);
            }
        }
        dropped
    };
    drop(evicted);
}

/// Prunes all unleased idle models from the ASR model cache whose strong reference count is 1.
pub fn prune_idle_llama_models() {
    let _ = prune_idle_llama_models_with_policy(None);
}

/// Clears all models from the batch model cache.
pub fn clear_all_llama_models() {
    let evicted: Vec<GuardedLlamaModel> = if let Some(cache) = MODEL_CACHE.get()
        && let Ok(mut cache) = cache.lock()
    {
        cache.drain().map(|(_, v)| v).collect()
    } else {
        Vec::new()
    };
    drop(evicted);
}
/// Qwen3-ASR consumes hotwords as background knowledge inside the ChatML
/// system message — the channel the model was trained on for context
/// biasing — and forces a language by prefilling
/// `language <Name><asr_text>` after the generation prompt.
pub(crate) fn qwen3_asr_prompt(
    model: &LlamaModel,
    hotwords: &[String],
    language_prefill: Option<&str>,
) -> Result<String, AsrPortError> {
    crate::ensure_windows_runtime_dlls();
    let message = |role: &str, content: String| {
        LlamaChatMessage::new(role.to_string(), content).map_err(|error| {
            AsrPortError::new(
                AsrPortErrorKind::Protocol,
                format!("Failed to construct Qwen3-ASR chat message: {error}"),
            )
        })
    };

    let mut messages = Vec::with_capacity(2);
    if !hotwords.is_empty() {
        messages.push(message("system", hotwords.join(" "))?);
    }
    messages.push(message("user", mtmd_default_marker().to_string())?);

    let template = model.chat_template(None).map_err(|error| {
        AsrPortError::new(
            AsrPortErrorKind::Model,
            format!("Qwen3-ASR GGUF does not provide a usable chat template: {error}"),
        )
    })?;
    let mut prompt = model
        .apply_chat_template(&template, &messages, true)
        .map_err(|error| {
            AsrPortError::new(
                AsrPortErrorKind::Protocol,
                format!("Failed to apply Qwen3-ASR chat template: {error}"),
            )
        })?;
    if let Some(language) = language_prefill {
        prompt.push_str("language ");
        prompt.push_str(language);
        prompt.push_str("<asr_text>");
    }
    Ok(prompt)
}

pub(crate) fn resolve_required_model_file(
    model_root: &Path,
    config: &ModelFileConfig,
    mmproj: bool,
) -> Result<PathBuf, AsrPortError> {
    let (label, configured) = if mmproj {
        ("mmproj", config.mmproj.as_deref())
    } else {
        ("model", config.model.as_deref())
    };
    let configured = configured.ok_or_else(|| {
        AsrPortError::new(
            AsrPortErrorKind::Model,
            format!("llama.cpp batch ASR file configuration is missing '{label}'."),
        )
    })?;
    let configured_path = Path::new(configured);
    let path = if configured_path.is_absolute() {
        configured_path.to_path_buf()
    } else {
        model_root.join(configured_path)
    };
    if !path.is_file() {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            format!(
                "llama.cpp batch ASR {label} file was not found: {}",
                path.display()
            ),
        ));
    }
    Ok(path)
}

fn path_to_str<'a>(path: &'a Path, label: &str) -> Result<&'a str, AsrPortError> {
    path.to_str().ok_or_else(|| {
        AsrPortError::new(
            AsrPortErrorKind::FileSystem,
            format!("{label} path is not valid UTF-8: {}", path.display()),
        )
    })
}

pub(crate) fn parse_qwen3_asr_output(output: &str) -> String {
    let transcript = match output.split_once("<asr_text>") {
        Some((_, transcript)) => transcript,
        // Upstream llama.cpp (#26749): some builds leak the trained
        // `language Xxx` prefix without the <asr_text> tag.
        None => strip_leaked_language_prefix(output),
    };
    normalize_recognizer_text(transcript.trim())
}

pub(crate) fn parse_qwen3_asr_partial_output(output: &str, language_forced: bool) -> String {
    if let Some((_, transcript)) = output.split_once("<asr_text>") {
        return normalize_recognizer_text(transcript.trim());
    }
    // With a forced-language prefill the tag lives in the prompt rather than
    // the generated stream, so partials are plain text. Otherwise the
    // transcript starts only once the model emits the tag itself.
    if language_forced {
        return normalize_recognizer_text(output.trim());
    }
    String::new()
}

/// Strips a leading `language <CanonicalName>` prefix when the emitted name
/// matches a trained Qwen3-ASR language, keeping transcripts that begin with
/// an unrecognized word after "language".
fn strip_leaked_language_prefix(output: &str) -> &str {
    let Some(rest) = output.strip_prefix("language ") else {
        return output;
    };
    match rest.split_once(' ') {
        Some((name, tail)) if is_qwen3_asr_language_name(name) => tail,
        Some(_) => output,
        // A bare prefix decodes to silence, mirroring the trained
        // `language None<asr_text>` empty case.
        None => "",
    }
}

/// Splits the shared hotword string on ASCII commas and newlines, trims each
/// entry, drops sherpa-style ` :weight` suffixes (no llama.cpp model has a
/// weight concept), and truncates to the model's character budget.
pub(crate) fn normalize_hotwords(raw: &str, max_chars: usize) -> Vec<String> {
    let terms: Vec<String> = raw
        .split([',', '\n'])
        .map(str::trim)
        .filter(|term| !term.is_empty())
        .map(strip_hotword_weight)
        .collect();
    truncate_hotwords(terms, max_chars)
}

/// Sherpa transducer syntax appends weights as `term :2.0`; a trailing
/// space-separated `:<number>` segment is stripped instead of leaking
/// literally into the prompt. Terms like `host:8080` survive untouched.
fn strip_hotword_weight(term: &str) -> String {
    match term.rsplit_once(' ') {
        Some((head, suffix)) if suffix.starts_with(':') && suffix[1..].parse::<f32>().is_ok() => {
            head.trim_end().to_string()
        }
        _ => term.to_string(),
    }
}

/// Greedily keeps whole terms while their separator-joined length fits the
/// budget; oversized lists lose their tail instead of degrading every term.
fn truncate_hotwords(mut terms: Vec<String>, max_chars: usize) -> Vec<String> {
    terms.retain(|term| !term.is_empty());
    let mut kept = Vec::new();
    let mut used = 0usize;
    for term in terms {
        let cost = term.chars().count() + usize::from(!kept.is_empty());
        if used + cost > max_chars {
            log::warn!(
                "Hotword list truncated to {max_chars} characters to protect the llama.cpp context budget."
            );
            break;
        }
        used += cost;
        kept.push(term);
    }
    kept
}
/// Trained Qwen3-ASR language names paired with the ISO codes Sona's
/// selectors emit; the prefill expects the canonical names verbatim.
const QWEN3_ASR_LANGUAGES: &[(&str, &str)] = &[
    ("zh", "Chinese"),
    ("en", "English"),
    ("yue", "Cantonese"),
    ("ar", "Arabic"),
    ("de", "German"),
    ("fr", "French"),
    ("es", "Spanish"),
    ("pt", "Portuguese"),
    ("id", "Indonesian"),
    ("it", "Italian"),
    ("ko", "Korean"),
    ("ru", "Russian"),
    ("th", "Thai"),
    ("vi", "Vietnamese"),
    ("ja", "Japanese"),
    ("tr", "Turkish"),
    ("hi", "Hindi"),
    ("ms", "Malay"),
    ("nl", "Dutch"),
    ("sv", "Swedish"),
    ("da", "Danish"),
    ("fi", "Finnish"),
    ("pl", "Polish"),
    ("cs", "Czech"),
    ("fil", "Filipino"),
    ("fa", "Persian"),
    ("el", "Greek"),
    ("hu", "Hungarian"),
    ("mk", "Macedonian"),
    ("ro", "Romanian"),
];

/// Maps Sona's language value onto the trained prefill name. `None` means
/// auto-detect; unmapped values fail with typed feedback instead of being
/// silently ignored.
pub(crate) fn qwen3_asr_language(language: &str) -> Result<Option<&'static str>, AsrPortError> {
    let trimmed = language.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    let lowered = trimmed.to_ascii_lowercase();
    QWEN3_ASR_LANGUAGES
        .iter()
        .copied()
        .find(|(code, name)| *code == lowered || name.eq_ignore_ascii_case(trimmed))
        .map(|(_, name)| Some(name))
        .ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Unsupported,
                format!(
                    "Qwen3-ASR llama.cpp transcription supports language 'auto' or one of: {}; got '{trimmed}'.",
                    QWEN3_ASR_LANGUAGES
                        .iter()
                        .map(|(code, _)| *code)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
        })
}

fn is_qwen3_asr_language_name(candidate: &str) -> bool {
    QWEN3_ASR_LANGUAGES
        .iter()
        .any(|(_, name)| name.eq_ignore_ascii_case(candidate))
}

#[cfg(test)]
mod tests {
    use super::{
        EngineGpuBackends, GpuOffload, LlamaBatchTranscriptionJob, LlamaGpuBackend,
        MODEL_TYPE_CONFUCIUS4_R2T2, MODEL_TYPE_QWEN3_ASR, audio_ingest_progress,
        build_weighted_segment_spans, llama_generation_progress, normalize_hotwords,
        parse_qwen3_asr_output, parse_qwen3_asr_partial_output, qwen3_asr_language,
        resolve_gpu_offload, segment_bounds, segment_completed_progress, truncate_hotwords,
        validate_supported_options,
    };
    use sona_core::export::ExportFormat;
    use sona_core::ports::asr::{
        AsrPortError, AsrPortErrorKind, BatchTranscriptionObserver, LocalAsrEngine,
        NoopBatchTranscriptionObserver,
    };
    use sona_core::ports::punctuation::PunctuationEngineSet;
    use sona_core::ports::vad::VadEngineSet;
    use sona_core::transcription::runtime::{BatchTranscribePlan, OutputTarget};
    use sona_core::transcription::segmentation::AudioSegmentRange;
    use sona_core::transcription::transcript::TranscriptUpdate;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    fn empty_vad_engines() -> VadEngineSet {
        VadEngineSet::empty()
    }

    fn empty_punct_engines() -> PunctuationEngineSet {
        PunctuationEngineSet::empty()
    }

    fn plan() -> BatchTranscribePlan {
        BatchTranscribePlan {
            input_path: PathBuf::from("audio.wav"),
            save_to_path: None,
            engine: LocalAsrEngine::LlamaCpp,
            model_path: "models/qwen3-asr".to_string(),
            num_threads: 4,
            enable_itn: false,
            language: "auto".to_string(),
            punctuation_model: None,
            alignment_model: None,
            vad_model: None,
            vad_buffer: 5.0,
            batch_segmentation_mode: sona_core::ports::asr::BatchSegmentationMode::Whole,
            model_type: MODEL_TYPE_QWEN3_ASR.to_string(),
            file_config: None,
            hotwords: None,
            speaker_processing: None,
            gpu_acceleration: Some("auto".to_string()),
            export_format: ExportFormat::Json,
            output_target: OutputTarget::Stdout,
            ffmpeg_enabled: false,
            ffmpeg_path: None,
            stream_input_options: None,
            quiet: true,
        }
    }

    #[test]
    fn extracts_qwen3_asr_text_payload() {
        assert_eq!(
            parse_qwen3_asr_output("language Chinese<asr_text> 你好，世界 "),
            "你好，世界"
        );
    }

    #[test]
    fn accepts_plain_transcript_output() {
        assert_eq!(parse_qwen3_asr_output(" hello world "), "hello world");
    }

    #[test]
    fn partial_output_waits_for_asr_text_marker() {
        assert_eq!(
            parse_qwen3_asr_partial_output("language Chinese", false),
            ""
        );
        assert_eq!(
            parse_qwen3_asr_partial_output("language Chinese<asr_text>你好", false),
            "你好"
        );
    }

    #[test]
    fn forced_language_partials_are_plain_text() {
        assert_eq!(parse_qwen3_asr_partial_output("你好世界", true), "你好世界");
        assert_eq!(parse_qwen3_asr_partial_output("", true), "");
    }

    #[test]
    fn vad_configuration_is_accepted_for_segmented_batch_runs() {
        let mut plan = plan();
        let input = std::env::temp_dir().join(format!(
            "sona-llama-vad-accept-{}.wav",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&input, b"not-a-real-wav").unwrap();
        plan.input_path = input.clone();
        plan.vad_model = Some("/models/silero-vad".to_string());
        plan.batch_segmentation_mode = sona_core::ports::asr::BatchSegmentationMode::Vad;

        // VAD options pass validation; the job then fails on the missing
        // model/mmproj file configuration instead.
        let error = LlamaBatchTranscriptionJob::from_plan(
            plan,
            &empty_vad_engines(),
            &empty_punct_engines(),
        )
        .unwrap_err();

        assert_eq!(error.kind, AsrPortErrorKind::Model);
        assert!(error.message.contains("file configuration"));
        std::fs::remove_file(input).unwrap();
    }

    #[test]
    fn punctuation_configuration_is_accepted_for_batch_runs() {
        let mut plan = plan();
        let input = std::env::temp_dir().join(format!(
            "sona-llama-punct-accept-{}.wav",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&input, b"not-a-real-wav").unwrap();
        plan.input_path = input.clone();
        plan.punctuation_model = Some("/models/punct".to_string());

        // Punctuation options pass validation; the job then fails on the
        // missing model/mmproj file configuration instead.
        let error = LlamaBatchTranscriptionJob::from_plan(
            plan,
            &empty_vad_engines(),
            &empty_punct_engines(),
        )
        .unwrap_err();

        assert_eq!(error.kind, AsrPortErrorKind::Model);
        assert!(error.message.contains("file configuration"));
        std::fs::remove_file(input).unwrap();
    }

    #[test]
    fn unknown_model_types_name_the_supported_set() {
        let mut plan = plan();
        plan.model_type = "whisper-large".to_string();

        let error = LlamaBatchTranscriptionJob::from_plan(
            plan,
            &empty_vad_engines(),
            &empty_punct_engines(),
        )
        .unwrap_err();

        assert_eq!(error.kind, AsrPortErrorKind::Unsupported);
        assert!(error.message.contains(MODEL_TYPE_QWEN3_ASR));
        assert!(error.message.contains(MODEL_TYPE_CONFUCIUS4_R2T2));
    }

    #[test]
    fn confucius4_r2t2_model_type_is_accepted_for_batch_runs() {
        let mut plan = plan();
        let input = std::env::temp_dir().join(format!(
            "sona-llama-r2t2-accept-{}.wav",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&input, b"not-a-real-wav").unwrap();
        plan.input_path = input.clone();
        plan.model_type = MODEL_TYPE_CONFUCIUS4_R2T2.to_string();

        let error = LlamaBatchTranscriptionJob::from_plan(
            plan,
            &empty_vad_engines(),
            &empty_punct_engines(),
        )
        .unwrap_err();

        assert_eq!(error.kind, AsrPortErrorKind::Model);
        assert!(error.message.contains("file configuration"));
        std::fs::remove_file(input).unwrap();
    }

    #[test]
    fn output_parsing_handles_qwen3_asr_markers() {
        assert_eq!(parse_qwen3_asr_output("<asr_text>你好"), "你好");
        assert_eq!(parse_qwen3_asr_partial_output("no marker yet", false), "");
        assert_eq!(
            parse_qwen3_asr_partial_output("<asr_text>你好", false),
            "你好"
        );
    }
    #[test]
    fn token_generation_progress_is_monotonic_and_capped() {
        let ingest = audio_ingest_progress(0, 1);
        let first = llama_generation_progress(8, 0, 1);
        let later = llama_generation_progress(160, 0, 1);
        let much_later = llama_generation_progress(10_000, 0, 1);

        assert!(first > ingest);
        assert!(later > first);
        assert_eq!(much_later, 95.0);
    }

    #[test]
    fn generation_and_ingest_progress_span_across_segments() {
        let curve = 1.0 - (-(8f32) / 160.0).exp();
        let single = llama_generation_progress(8, 0, 1);
        let first_of_two = llama_generation_progress(8, 0, 2);
        let second_of_two = llama_generation_progress(8, 1, 2);

        assert_eq!(single, 10.0 + 85.0 * (0.25 + 0.75 * curve));
        assert_eq!(first_of_two, 10.0 + 42.5 * (0.25 + 0.75 * curve));
        assert_eq!(second_of_two, 52.5 + 42.5 * (0.25 + 0.75 * curve));

        let ingest_first = audio_ingest_progress(0, 2);
        let ingest_last = audio_ingest_progress(1, 2);
        assert_eq!(ingest_first, 10.0 + 42.5 * 0.25);
        assert_eq!(ingest_last, 52.5 + 42.5 * 0.25);
        assert_eq!(segment_completed_progress(0, 2), 52.5);
        assert_eq!(segment_completed_progress(1, 2), 95.0);
    }

    #[test]
    fn multi_segment_progress_is_strictly_monotonic_without_regressions() {
        for total in [1, 2, 4, 7, 10, 50] {
            let mut last_progress = 10.0_f32; // decode progress

            for segment_index in 0..total {
                let ingest = audio_ingest_progress(segment_index, total);
                assert!(
                    ingest > last_progress,
                    "Ingest progress {ingest} did not advance past last progress {last_progress} (segment {segment_index}/{total})"
                );
                last_progress = ingest;

                for tokens in [8, 16, 32, 64, 128, 256] {
                    let generation_val = llama_generation_progress(tokens, segment_index, total);
                    assert!(
                        generation_val > last_progress,
                        "Generation progress {generation_val} did not advance past {last_progress} at tokens {tokens} (segment {segment_index}/{total})"
                    );
                    last_progress = generation_val;
                }

                let completed = segment_completed_progress(segment_index, total);
                assert!(
                    completed >= last_progress,
                    "Segment completed progress {completed} went below {last_progress} (segment {segment_index}/{total})"
                );
                last_progress = completed;
            }

            assert_eq!(segment_completed_progress(total - 1, total), 95.0);
            assert!(100.0 > last_progress);
        }
    }

    #[test]
    fn weighted_segment_spans_scale_proportionally_to_audio_duration() {
        let short = AudioSegmentRange::new(0..32_000, 16_000); // 2s
        let long = AudioSegmentRange::new(32_000..512_000, 16_000); // 30s
        let spans = build_weighted_segment_spans(&[short, long]);
        assert_eq!(spans.len(), 2);
        assert!((spans[0].start - 10.0).abs() < 1e-4);
        // 2 / 32 * 85 = 5.3125 -> 15.3125%
        assert!((spans[0].end - 15.3125).abs() < 1e-3);
        assert!((spans[1].start - spans[0].end).abs() < 1e-4);
        assert!((spans[1].end - 95.0).abs() < 1e-4);
        assert!(spans[0].ingest() > spans[0].start);
        assert!(spans[0].generation(16) > spans[0].ingest());
        assert!(spans[0].completed() >= spans[0].generation(16));
    }

    #[test]
    fn segment_bounds_map_seconds_onto_model_rate_samples() {
        let segment = AudioSegmentRange::new(16_000..48_000, 16_000);

        assert_eq!(segment_bounds(&segment, 16_000, 100_000), (16_000, 48_000));
        // A 44.1 kHz source maps through the same seconds.
        assert_eq!(segment_bounds(&segment, 44_100, 200_000), (44_100, 132_300));
        // Bounds clamp to the available sample range.
        assert_eq!(segment_bounds(&segment, 16_000, 20_000), (16_000, 20_000));
    }

    #[test]
    fn rejects_options_not_implemented_by_the_cpu_batch_adapter() {
        let mut plan = plan();
        plan.save_to_path = Some(PathBuf::from("copy.wav"));
        plan.enable_itn = true;

        let error = validate_supported_options(&plan).unwrap_err();

        assert_eq!(error.kind, AsrPortErrorKind::Unsupported);
        assert!(error.message.contains("enable_itn"));
    }

    #[test]
    fn adapter_mismatch_uses_shared_error_contract() {
        let mut plan = plan();
        plan.engine = LocalAsrEngine::SherpaOnnx;

        let error = LlamaBatchTranscriptionJob::from_plan(
            plan,
            &empty_vad_engines(),
            &empty_punct_engines(),
        )
        .unwrap_err();
        assert_eq!(error.kind, AsrPortErrorKind::Unsupported);
        assert_eq!(
            error.message,
            "Local ASR adapter 'llama-cpp' cannot execute engine 'sherpa-onnx'."
        );
    }

    #[test]
    fn qwen3_accepts_mapped_languages_and_derives_prefills() {
        let mut plan = plan();
        plan.language = "zh".to_string();
        let options = validate_supported_options(&plan).unwrap();
        assert_eq!(options.language_prefill, Some("Chinese"));

        plan.language = "auto".to_string();
        let options = validate_supported_options(&plan).unwrap();
        assert_eq!(options.language_prefill, None);
    }

    #[test]
    fn qwen3_rejects_unmapped_languages() {
        let mut plan = plan();
        plan.language = "tlh".to_string();

        let error = validate_supported_options(&plan).unwrap_err();

        assert_eq!(error.kind, AsrPortErrorKind::Unsupported);
        assert!(error.message.contains("'tlh'"));
    }

    #[test]
    fn qwen3_language_mapping_covers_selector_codes() {
        assert_eq!(qwen3_asr_language("auto").unwrap(), None);
        assert_eq!(qwen3_asr_language("").unwrap(), None);
        assert_eq!(qwen3_asr_language(" yue ").unwrap(), Some("Cantonese"));
        assert_eq!(qwen3_asr_language("Japanese").unwrap(), Some("Japanese"));
    }

    #[test]
    fn hotwords_normalize_and_drop_weights() {
        assert_eq!(
            normalize_hotwords("Sona, offline ASR\n\nWhisper :2.0,,", 2048),
            vec![
                "Sona".to_string(),
                "offline ASR".to_string(),
                "Whisper".to_string()
            ]
        );
        assert!(normalize_hotwords(" , ,, ", 2048).is_empty());
        // Weights only strip when separated by a space, keeping
        // host:port-like terms intact.
        assert_eq!(
            normalize_hotwords("TCP:8080", 2048),
            vec!["TCP:8080".to_string()]
        );
    }

    #[test]
    fn hotwords_truncate_to_the_model_budget() {
        let terms = vec!["alpha".to_string(), "beta".to_string(), "gamma".to_string()];
        // "alpha beta" fits 10 chars; gamma would exceed.
        assert_eq!(
            truncate_hotwords(terms.clone(), 10),
            vec!["alpha".to_string(), "beta".to_string()]
        );
        // A budget smaller than the first term yields no usable keywords.
        assert!(truncate_hotwords(terms, 4).is_empty());
    }

    #[test]
    fn qwen3_final_output_strips_leaked_language_prefix_without_tag() {
        assert_eq!(
            parse_qwen3_asr_output("language English hello world"),
            "hello world"
        );
        assert_eq!(parse_qwen3_asr_output("language German"), "");
        assert_eq!(
            parse_qwen3_asr_output("language barriers exist everywhere"),
            "language barriers exist everywhere"
        );
    }

    #[test]
    fn gpu_offload_mapping_covers_supported_values() {
        assert_eq!(resolve_gpu_offload(None).unwrap(), GpuOffload::Auto);
        assert_eq!(
            resolve_gpu_offload(Some("cpu")).unwrap(),
            GpuOffload::Disabled
        );
        assert_eq!(resolve_gpu_offload(Some("auto")).unwrap(), GpuOffload::Auto);
        assert_eq!(
            resolve_gpu_offload(Some("cuda")).unwrap(),
            GpuOffload::Enabled(LlamaGpuBackend::Cuda)
        );
        assert_eq!(
            resolve_gpu_offload(Some("metal")).unwrap(),
            GpuOffload::Enabled(LlamaGpuBackend::Metal)
        );
        assert_eq!(
            resolve_gpu_offload(Some("coreml")).unwrap(),
            GpuOffload::Enabled(LlamaGpuBackend::Metal)
        );
        assert_eq!(
            resolve_gpu_offload(Some(" vulkan ")).unwrap(),
            GpuOffload::Enabled(LlamaGpuBackend::Vulkan)
        );
        assert_eq!(resolve_gpu_offload(Some("")).unwrap(), GpuOffload::Auto);
        assert_eq!(
            resolve_gpu_offload(Some("directml")).unwrap(),
            GpuOffload::Auto
        );

        let error = resolve_gpu_offload(Some("invalid_backend")).unwrap_err();
        assert_eq!(error.kind, AsrPortErrorKind::Unsupported);
        assert!(error.message.contains("'invalid_backend'"));
    }

    #[test]
    fn auto_gpu_offload_prioritizes_cuda_over_metal_and_vulkan() {
        let mut caps = EngineGpuBackends {
            cuda: true,
            vulkan: true,
            metal: true,
        };
        assert_eq!(super::select_auto_gpu_backend(&caps), LlamaGpuBackend::Cuda);
        caps.cuda = false;
        assert_eq!(
            super::select_auto_gpu_backend(&caps),
            LlamaGpuBackend::Metal
        );
        caps.metal = false;
        assert_eq!(
            super::select_auto_gpu_backend(&caps),
            LlamaGpuBackend::Vulkan
        );
        caps.vulkan = false;
        assert_eq!(super::select_auto_gpu_backend(&caps), LlamaGpuBackend::Cpu);
    }

    #[test]
    fn validated_options_carry_the_gpu_intent() {
        let mut plan = plan();
        plan.gpu_acceleration = Some("vulkan".to_string());
        let options = validate_supported_options(&plan).unwrap();
        assert_eq!(
            options.gpu_offload,
            GpuOffload::Enabled(LlamaGpuBackend::Vulkan)
        );
    }

    fn write_minimal_test_wav(path: &std::path::Path, sample_rate: u32, num_samples: usize) {
        let mut bytes = Vec::with_capacity(44 + num_samples * 2);
        let data_size = (num_samples * 2) as u32;
        let file_size = 36 + data_size;
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&file_size.to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_size.to_le_bytes());
        for i in 0..num_samples {
            let sample = ((i as f32 / sample_rate as f32 * 440.0 * std::f32::consts::TAU).sin()
                * 16384.0) as i16;
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn test_decode_audio_input_switch_mode_ffmpeg_missing_fails_directly() {
        use super::decode_audio_input;
        let wav_path =
            std::env::temp_dir().join(format!("llama-test-switch-{}.wav", uuid::Uuid::new_v4()));
        write_minimal_test_wav(&wav_path, 16000, 1600);

        let missing_path = std::path::Path::new("C:/nonexistent/ffmpeg.exe");
        let result = decode_audio_input(&wav_path, 16000, true, Some(missing_path), None, None);
        let error = result.unwrap_err();
        assert_eq!(error.kind, AsrPortErrorKind::InvalidRequest);
        assert!(
            error.message.contains("FFmpeg decoder is enabled but"),
            "Expected 'FFmpeg decoder is enabled but', got: {}",
            error.message
        );

        let _ = std::fs::remove_file(wav_path);
    }

    #[test]
    fn test_decode_audio_input_switch_mode_builtin_unsupported_suggests_ffmpeg() {
        use super::decode_audio_input;
        let invalid_path =
            std::env::temp_dir().join(format!("llama-test-invalid-{}.xyz", uuid::Uuid::new_v4()));
        std::fs::write(&invalid_path, b"not a valid audio file").unwrap();

        let result = decode_audio_input(&invalid_path, 16000, false, None, None, None);
        let error = result.unwrap_err();
        assert_eq!(error.kind, AsrPortErrorKind::InvalidRequest);
        assert!(
            error.message.contains("Enable FFmpeg in settings"),
            "Expected 'Enable FFmpeg in settings', got: {}",
            error.message
        );

        let _ = std::fs::remove_file(invalid_path);
    }

    #[test]
    fn test_decode_audio_input_switch_mode_builtin_decodes_wav() {
        use super::decode_audio_input;
        let wav_path =
            std::env::temp_dir().join(format!("llama-test-builtin-{}.wav", uuid::Uuid::new_v4()));
        write_minimal_test_wav(&wav_path, 16000, 1600);

        let result = decode_audio_input(&wav_path, 16000, false, None, None, None);
        assert!(result.is_ok());
        let samples = result.unwrap();
        assert_eq!(samples.len(), 1600);

        let _ = std::fs::remove_file(wav_path);
    }

    #[test]
    fn test_decode_audio_input_network_stream_requires_ffmpeg() {
        use super::decode_audio_input;
        let stream_url =
            std::path::Path::new("https://user:secret@example.com/audio/stream.mp3?api_key=abc");
        let error = decode_audio_input(stream_url, 16000, false, None, None, None).unwrap_err();
        assert_eq!(error.kind, AsrPortErrorKind::InvalidRequest);
        assert!(
            error.message.contains("requires FFmpeg"),
            "Expected 'requires FFmpeg', got: {}",
            error.message
        );
        assert!(!error.message.contains("secret"));
        assert!(!error.message.contains("api_key=abc"));
    }

    #[test]
    fn truncated_decode_retries_from_the_start_of_discarded_pcm() {
        let opts = sona_core::ports::asr::StreamInputOptions {
            start_offset_seconds: Some(42.0),
            expected_duration_seconds: Some(3600.0),
            ..Default::default()
        };
        let err = super::validate_stream_decode(300.0, String::new(), Some(&opts)).unwrap_err();
        assert!(err.to_string().contains("[resume_at_s=42.000]"));
        let err = super::validate_stream_decode(300.0, "File ended prematurely".into(), None)
            .unwrap_err();
        assert!(err.to_string().contains("[resume_at_s=0.000]"));
        assert!(super::validate_stream_decode(3558.0, String::new(), Some(&opts)).is_ok());
    }

    #[test]
    fn test_configure_ffmpeg_decode_command_rtsp_and_http_flags() {
        use super::configure_ffmpeg_decode_command;

        let mut rtsp_cmd = std::process::Command::new("ffmpeg");
        configure_ffmpeg_decode_command(
            &mut rtsp_cmd,
            Path::new("  rtsp://127.0.0.1:554/live  "),
            16000,
            true,
            None,
        );
        let rtsp_args: Vec<String> = rtsp_cmd
            .get_args()
            .map(|s| s.to_string_lossy().to_string())
            .collect();
        assert!(
            rtsp_args
                .windows(2)
                .any(|w| w[0] == "-rtsp_transport" && w[1] == "tcp")
        );
        assert!(
            rtsp_args
                .windows(2)
                .any(|w| w[0] == "-timeout" && w[1] == "15000000")
        );
        assert!(
            rtsp_args
                .windows(2)
                .any(|w| w[0] == "-rw_timeout" && w[1] == "15000000")
        );
        assert!(!rtsp_args.iter().any(|a| a == "-stimeout"));
        let i_pos = rtsp_args.iter().position(|a| a == "-i").unwrap();
        let vn_pos = rtsp_args.iter().position(|a| a == "-vn").unwrap();
        assert_eq!(rtsp_args[i_pos + 1], "rtsp://127.0.0.1:554/live");
        assert!(vn_pos > i_pos);

        let mut http_cmd = std::process::Command::new("ffmpeg");
        let stream_opts = sona_core::ports::asr::StreamInputOptions {
            audio_stream_index: Some(1),
            user_agent: Some("Sona-Desktop/1.0".to_string()),
            expected_duration_seconds: None,
            start_offset_seconds: None,
        };
        configure_ffmpeg_decode_command(
            &mut http_cmd,
            Path::new("https://cdn.example.com/media?sig=1"),
            16000,
            true,
            Some(&stream_opts),
        );
        let http_args: Vec<String> = http_cmd
            .get_args()
            .map(|s| s.to_string_lossy().to_string())
            .collect();
        let ua_pos = http_args.iter().position(|a| a == "-user_agent").unwrap();
        let http_i_pos = http_args.iter().position(|a| a == "-i").unwrap();
        let http_vn_pos = http_args.iter().position(|a| a == "-vn").unwrap();
        let map_pos = http_args.iter().position(|a| a == "-map").unwrap();
        assert_eq!(http_args[ua_pos + 1], "Sona-Desktop/1.0");
        assert!(ua_pos < http_i_pos);
        assert!(map_pos > http_vn_pos);
        assert_eq!(http_args[map_pos + 1], "0:a:1");
    }

    #[test]
    fn test_decode_audio_input_respects_cancellation() {
        use super::decode_audio_input;

        struct CancelledObserver;
        impl BatchTranscriptionObserver for CancelledObserver {
            fn on_progress(&self, _: f32) {}
            fn on_transcript_update(&self, _: &TranscriptUpdate) {}
            fn is_cancelled(&self) -> bool {
                true
            }
        }

        let observer = CancelledObserver;
        let stream_url = std::path::Path::new("https://example.com/audio/stream.mp3");
        let error =
            decode_audio_input(stream_url, 16000, true, None, None, Some(&observer)).unwrap_err();
        assert_eq!(error.kind, AsrPortErrorKind::Runtime);
        assert!(error.message.contains("Task cancelled"));
    }

    #[test]
    fn test_from_plan_accepts_network_stream_url() {
        let mut p = plan();
        p.input_path = PathBuf::from("https://example.com/live/stream.m3u8");
        p.file_config = None; // bypass disk model existence check after input path check
        let error = LlamaBatchTranscriptionJob::from_plan(
            p,
            &VadEngineSet::default(),
            &PunctuationEngineSet::default(),
        )
        .expect_err("should reach model file_config check rather than failing input_path check");
        assert_eq!(error.kind, AsrPortErrorKind::Model);
    }

    #[test]
    fn test_append_pcm_s16le_chunk_handles_odd_chunk_boundaries() {
        use sona_core::ports::asr::pcm_s16le_bytes_to_f32;

        let raw: Vec<u8> = [0_i16, 16384, -16384, 32767, -32768]
            .into_iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let expected = pcm_s16le_bytes_to_f32(&raw);

        let mut samples = Vec::new();
        let mut carryover = None;
        for chunk in [&raw[0..1], &raw[1..4], &raw[4..5], &raw[5..7], &raw[7..10]] {
            super::append_pcm_s16le_chunk(chunk, &mut carryover, &mut samples);
        }
        assert!(carryover.is_none());
        assert_eq!(samples, expected);
    }

    #[test]
    fn test_plan_audio_segments_resamples_without_redecoding_input() {
        use sona_core::ports::vad::{
            SpeechSpan, VadDetectionOptions, VadEngineKind, VadEnginePort,
        };
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct RecordingVadEngine {
            observed_rate: Arc<AtomicUsize>,
        }

        impl VadEnginePort for RecordingVadEngine {
            fn engine_kind(&self) -> VadEngineKind {
                VadEngineKind::SileroOnnx
            }

            fn can_handle(&self, _model_path: &Path) -> bool {
                true
            }

            fn detect(
                &self,
                samples: &[f32],
                sample_rate: u32,
                _options: &VadDetectionOptions,
            ) -> Result<Vec<SpeechSpan>, AsrPortError> {
                self.observed_rate
                    .store(sample_rate as usize, Ordering::SeqCst);
                Ok(vec![SpeechSpan {
                    start_sample: 0,
                    end_sample: samples.len(),
                    sample_rate,
                }])
            }
        }

        let observed_rate = Arc::new(AtomicUsize::new(0));
        let vad_engines = VadEngineSet::empty().register(Arc::new(RecordingVadEngine {
            observed_rate: Arc::clone(&observed_rate),
        }));

        let vad_path =
            std::env::temp_dir().join(format!("llama-mock-vad-{}.onnx", uuid::Uuid::new_v4()));
        std::fs::write(&vad_path, b"mock-vad").unwrap();

        let job = LlamaBatchTranscriptionJob {
            save_to_path: None,
            input_path: PathBuf::from("https://example.com/one-time-signed-stream.m3u8"),
            model_path: PathBuf::from("model.gguf"),
            mmproj_path: PathBuf::from("mmproj.gguf"),
            num_threads: 4,
            hotwords: Vec::new(),
            language_prefill: None,
            gpu_offload: GpuOffload::Disabled,
            vad_model: Some(vad_path.clone()),
            vad_buffer: 5.0,
            batch_segmentation_mode: sona_core::ports::asr::BatchSegmentationMode::Vad,
            punctuation_model: None,
            vad_engines,
            punct_engines: empty_punct_engines(),
            ffmpeg_enabled: false,
            ffmpeg_path: None,
            stream_input_options: None,
        };

        let samples = vec![0.1_f32; 24_000];
        let segments = job
            .plan_audio_segments(&samples, 24_000, &NoopBatchTranscriptionObserver)
            .expect("should resample in memory without re-decoding stream URL");
        let _ = std::fs::remove_file(vad_path);
        assert_eq!(observed_rate.load(Ordering::SeqCst), 16_000);
        assert_eq!(segments.len(), 1);
    }

    #[test]
    fn test_sanitize_ffmpeg_stderr_redacts_rtsp_userinfo_and_signed_urls() {
        let stderr = "rtsp://admin:SuperSecret@192.168.1.50:554/live: Connection refused\n\
                      https://cdn.example.com/signed/secret-path/playlist.m3u8?sig=abcd1234: 403 Forbidden";
        let sanitized = super::sanitize_ffmpeg_stderr(stderr);
        assert!(sanitized.contains("Connection refused"));
        assert!(sanitized.contains("403 Forbidden"));
        assert!(!sanitized.contains("SuperSecret"));
        assert!(!sanitized.contains("admin:"));
        assert!(!sanitized.contains("secret-path"));
        assert!(!sanitized.contains("abcd1234"));
    }

    #[test]
    fn offload_short_circuits_without_probing_unrequested_backends() {
        use super::GpuOffload::*;
        use super::LlamaGpuBackend::*;
        for (request, supported, expected, calls) in [
            (Disabled, Vulkan, Cpu, vec![]),
            (Enabled(Vulkan), Cuda, Cpu, vec![Vulkan]),
            (Enabled(Cuda), Cuda, Cuda, vec![Cuda]),
            (Auto, Cuda, Cuda, vec![Cuda]),
            (Auto, Metal, Metal, vec![Cuda, Metal]),
            (Auto, Vulkan, Vulkan, vec![Cuda, Metal, Vulkan]),
            (Auto, Cpu, Cpu, vec![Cuda, Metal, Vulkan]),
        ] {
            let mut actual = vec![];
            let (kind, layers, enabled) = super::resolve_target(request, |k| {
                actual.push(k);
                k == supported
            });
            assert_eq!(actual, calls);
            assert_eq!(kind, expected);
            assert_eq!(enabled, expected.is_gpu());
            assert_eq!(layers > 0, enabled);
        }
    }

    #[test]
    fn gpu_offload_effective_helpers_match_backend_probe() {
        assert_eq!(
            super::parse_gpu_offload(None, GpuOffload::Auto).unwrap(),
            GpuOffload::Auto
        );
        assert_eq!(
            super::parse_gpu_offload(Some("  "), GpuOffload::Auto).unwrap(),
            GpuOffload::Auto
        );
        assert_eq!(
            super::parse_gpu_offload(Some("cpu"), GpuOffload::Auto).unwrap(),
            GpuOffload::Disabled
        );
        assert_eq!(
            super::parse_gpu_offload(Some("vulkan"), GpuOffload::Auto).unwrap(),
            GpuOffload::Enabled(LlamaGpuBackend::Vulkan)
        );
        assert_eq!(
            super::parse_gpu_offload(Some("AUTO"), GpuOffload::Disabled).unwrap(),
            GpuOffload::Auto
        );
        assert_eq!(
            super::parse_gpu_offload(Some(" Vulkan "), GpuOffload::Disabled).unwrap(),
            GpuOffload::Enabled(LlamaGpuBackend::Vulkan)
        );
        assert_eq!(
            super::parse_gpu_offload(Some(" Cpu "), GpuOffload::Auto).unwrap(),
            GpuOffload::Disabled
        );
        assert_eq!(
            super::resolve_effective_gpu_target(GpuOffload::Disabled),
            (LlamaGpuBackend::Cpu, 0, false)
        );

        let caps = super::gpu_backend_capabilities();
        let present = super::gpu_backend_available();
        let expected_vulkan = if caps.vulkan {
            (LlamaGpuBackend::Vulkan, super::GPU_OFFLOAD_ALL_LAYERS, true)
        } else {
            (LlamaGpuBackend::Cpu, 0, false)
        };
        assert_eq!(
            super::resolve_effective_gpu_target(GpuOffload::Enabled(LlamaGpuBackend::Vulkan)),
            expected_vulkan
        );
        let expected_auto_backend = super::select_auto_gpu_backend(&caps);
        let expected_auto = if present {
            (expected_auto_backend, super::GPU_OFFLOAD_ALL_LAYERS, true)
        } else {
            (LlamaGpuBackend::Cpu, 0, false)
        };
        assert_eq!(
            super::resolve_effective_gpu_target(GpuOffload::Auto),
            expected_auto
        );
        assert_eq!(super::effective_llama_execution_provider(0), "cpu");
        assert_eq!(super::effective_llama_gpu_offload_ratio(0, 32), 0.0);
        assert_eq!(
            super::effective_llama_execution_provider(super::GPU_OFFLOAD_ALL_LAYERS),
            if present {
                expected_auto_backend.as_str()
            } else {
                "cpu"
            }
        );
        assert_eq!(
            super::effective_llama_gpu_offload_ratio(super::GPU_OFFLOAD_ALL_LAYERS, 32),
            if present { 1.0 } else { 0.0 }
        );
    }

    #[test]
    fn select_preferred_gpu_device_indices_prefers_discrete_gpu_over_integrated() {
        let make_device =
            |index: usize, backend: &str, device_type: llama_cpp_2::LlamaBackendDeviceType| {
                llama_cpp_2::LlamaBackendDevice {
                    index,
                    name: format!("{backend}{index}"),
                    description: String::new(),
                    backend: backend.to_string(),
                    memory_total: 1024,
                    memory_free: 1024,
                    device_type,
                }
            };

        let mixed = vec![
            make_device(
                0,
                "Vulkan",
                llama_cpp_2::LlamaBackendDeviceType::IntegratedGpu,
            ),
            make_device(1, "Vulkan", llama_cpp_2::LlamaBackendDeviceType::Gpu),
            make_device(2, "CUDA", llama_cpp_2::LlamaBackendDeviceType::Gpu),
        ];
        assert_eq!(
            super::select_preferred_gpu_device_indices(&mixed, super::LlamaGpuBackend::Vulkan),
            vec![1]
        );
        assert_eq!(
            super::select_preferred_gpu_device_indices(&mixed, super::LlamaGpuBackend::Cuda),
            vec![2]
        );

        let igpu_only = vec![make_device(
            0,
            "Vulkan",
            llama_cpp_2::LlamaBackendDeviceType::IntegratedGpu,
        )];
        assert_eq!(
            super::select_preferred_gpu_device_indices(&igpu_only, super::LlamaGpuBackend::Vulkan),
            vec![0]
        );
    }

    #[test]
    fn llama_model_retention_policy_respects_leases_and_ttl() {
        use std::time::Duration;
        let ttl = Duration::from_secs(300);

        assert!(super::should_retain_llama_model(
            2,
            Duration::from_secs(600),
            None
        ));
        assert!(super::should_retain_llama_model(
            2,
            Duration::from_secs(600),
            Some(ttl)
        ));
        assert!(super::should_retain_llama_model(
            1,
            Duration::from_secs(120),
            Some(ttl)
        ));
        assert!(!super::should_retain_llama_model(
            1,
            Duration::from_secs(300),
            Some(ttl)
        ));
        assert!(!super::should_retain_llama_model(
            1,
            Duration::from_secs(0),
            None
        ));
    }
}
