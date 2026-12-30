use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::mtmd::{MtmdBitmap, MtmdContext, MtmdInputText};
use llama_cpp_2::sampling::LlamaSampler;
use sona_core::ports::asr::{
    AsrEngineConfig, AsrMode, AsrPortError, AsrPortErrorKind, AsrRuntimeObserver,
    AsrStreamingSession, AsrTranscriptionRequest, LocalAsrEngine, StreamingAsrFactoryPort,
    StreamingInferenceSpec, TranscriptNormalizationOptions, TranscriptPostprocessOptions,
    local_asr_engine_mismatch, validate_local_asr_mode,
};
use sona_core::ports::punctuation::{PunctuationEngineSet, load_configured_punctuation};
use sona_core::ports::vad::{VadDetectionOptions, VadEngineSet, VadSessionLease};
use sona_core::transcription::pseudo_streaming::{
    DecodeStage, PseudoStreamDecodeResult, PseudoStreamDecoder, PseudoStreamingSession,
    PseudoStreamingSessionConfig,
};

use crate::batch::{
    GpuOffload, LlamaGpuBackend, MAX_GENERATED_TOKENS, MODEL_TYPE_CONFUCIUS4_R2T2,
    MODEL_TYPE_QWEN3_ASR, N_BATCH, QWEN3_ASR_HOTWORDS_MAX_CHARS, TouchOnDrop, backend,
    init_inference, init_inference_with_fallback, normalize_hotwords, parse_qwen3_asr_output,
    parse_qwen3_asr_partial_output, prune_idle_llama_model_if_unleased, qwen3_asr_language,
    qwen3_asr_prompt, resolve_asr_gpu_offload, resolve_gpu_offload, resolve_required_model_file,
};

const MAX_PARTIAL_GENERATED_TOKENS: usize = 256;

/// Engine-ready configuration parsed from a streaming request.
#[derive(Debug)]
pub(crate) struct ValidatedStreamingRequest {
    pub(crate) model_file: PathBuf,
    pub(crate) mmproj_file: PathBuf,
    pub(crate) num_threads: i32,
    pub(crate) language_prefill: Option<&'static str>,
    pub(crate) hotwords: Vec<String>,
    pub(crate) gpu_offload: GpuOffload,
    pub(crate) vad_model: Option<String>,
    pub(crate) vad_buffer: f32,
    pub(crate) punctuation_model: Option<String>,
    pub(crate) normalization_options: TranscriptNormalizationOptions,
    pub(crate) postprocess_options: TranscriptPostprocessOptions,
    pub(crate) initial_refresh_rate_ms: Option<u32>,
    pub(crate) enable_partial_decoding: Option<bool>,
}

pub(crate) fn validate_streaming_request(
    request: &AsrTranscriptionRequest,
) -> Result<ValidatedStreamingRequest, AsrPortError> {
    validate_local_asr_mode(request, AsrMode::Streaming)?;

    let (
        local_engine,
        model_id,
        model_path,
        num_threads,
        punctuation_model,
        vad_model,
        vad_buffer,
        model_type,
        file_config,
        gpu_acceleration,
        initial_refresh_rate_ms,
        enable_partial_decoding,
    ) = match &request.engine_config {
        AsrEngineConfig::Local {
            local_engine,
            model_id,
            model_path,
            num_threads,
            punctuation_model,
            vad_model,
            vad_buffer,
            model_type,
            file_config,
            gpu_acceleration,
            initial_refresh_rate_ms,
            enable_partial_decoding,
            ..
        } => (
            *local_engine,
            model_id.clone(),
            model_path.clone(),
            *num_threads,
            punctuation_model.clone(),
            vad_model.clone(),
            *vad_buffer,
            model_type.clone(),
            file_config.clone(),
            gpu_acceleration.clone(),
            *initial_refresh_rate_ms,
            *enable_partial_decoding,
        ),
        _ => {
            return Err(AsrPortError::invalid_request(
                "Expected Local engine config for llama.cpp streaming transcription",
            ));
        }
    };

    if local_engine != LocalAsrEngine::LlamaCpp {
        return Err(local_asr_engine_mismatch(
            LocalAsrEngine::LlamaCpp,
            local_engine,
        ));
    }

    if model_type != MODEL_TYPE_QWEN3_ASR && model_type != MODEL_TYPE_CONFUCIUS4_R2T2 {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Unsupported,
            format!(
                "llama.cpp streaming ASR supports model types '{MODEL_TYPE_QWEN3_ASR}' and '{MODEL_TYPE_CONFUCIUS4_R2T2}', got '{model_type}'."
            ),
        ));
    }

    let language_prefill = qwen3_asr_language(&request.language)?;
    let hotwords = normalize_hotwords(
        request.hotwords.as_deref().unwrap_or_default(),
        QWEN3_ASR_HOTWORDS_MAX_CHARS,
    );

    let gpu_offload = resolve_gpu_offload(gpu_acceleration.as_deref())?;

    let model_dir = Path::new(&model_path);
    let config = file_config.as_ref().as_ref().cloned().unwrap_or_default();
    let model_file = resolve_required_model_file(model_dir, &config, false)?;
    let mmproj_file = resolve_required_model_file(model_dir, &config, true)?;

    let initial_refresh_rate_ms = initial_refresh_rate_ms.or_else(|| {
        model_id
            .as_deref()
            .and_then(sona_core::models::preset_models::find_preset_model)
            .and_then(|m| m.resolved_rules().initial_refresh_rate_ms)
    });

    Ok(ValidatedStreamingRequest {
        model_file,
        mmproj_file,
        num_threads,
        language_prefill,
        hotwords,
        gpu_offload,
        vad_model,
        vad_buffer,
        punctuation_model,
        normalization_options: request.normalization_options,
        postprocess_options: request.postprocess_options.clone(),
        initial_refresh_rate_ms,
        enable_partial_decoding,
    })
}

struct Qwen3DecoderState {
    // Field order matters: refresh `last_used_at`, then free `mtmd` while `model` is still
    // alive so `mtmd_free` never runs after `LlamaModel` is freed.
    _touch_on_drop: Option<TouchOnDrop>,
    mtmd: MtmdContext,
    model: Arc<LlamaModel>,
    using_gpu: bool,
}

/// Decoder implementation adapting llama.cpp Qwen3-ASR to [`PseudoStreamDecoder`].
pub struct Qwen3PseudoStreamDecoder {
    backend: &'static LlamaBackend,
    state: Mutex<Qwen3DecoderState>,
    model_file: Option<PathBuf>,
    mmproj_file: Option<PathBuf>,
    prompt: String,
    language_forced: bool,
    num_threads: i32,
}

impl Qwen3PseudoStreamDecoder {
    pub fn new(
        backend: &'static LlamaBackend,
        model: Arc<LlamaModel>,
        mtmd: MtmdContext,
        prompt: String,
        language_forced: bool,
        num_threads: i32,
    ) -> Self {
        Self {
            backend,
            state: Mutex::new(Qwen3DecoderState {
                _touch_on_drop: None,
                model,
                mtmd,
                using_gpu: false,
            }),
            model_file: None,
            mmproj_file: None,
            prompt,
            language_forced,
            num_threads,
        }
    }

    pub fn with_cpu_fallback(
        mut self,
        model_file: PathBuf,
        mmproj_file: PathBuf,
        using_gpu: bool,
    ) -> Self {
        self.model_file = Some(model_file);
        self.mmproj_file = Some(mmproj_file);
        if let Ok(mut state) = self.state.lock() {
            state.using_gpu = using_gpu;
        }
        self
    }

    pub(crate) fn with_touch_on_drop(self, touch: TouchOnDrop) -> Self {
        if let Ok(mut state) = self.state.lock() {
            state._touch_on_drop = Some(touch);
        }
        self
    }

    #[allow(clippy::too_many_arguments)]
    fn decode_with_state(
        backend: &'static LlamaBackend,
        model: &LlamaModel,
        mtmd: &mut MtmdContext,
        prompt: &str,
        language_forced: bool,
        num_threads: i32,
        audio: &MtmdBitmap,
        stage: DecodeStage,
    ) -> Result<Option<PseudoStreamDecodeResult>, (AsrPortError, bool)> {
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
                (
                    AsrPortError::new(
                        AsrPortErrorKind::Runtime,
                        format!("Failed to create llama.cpp inference context: {error}"),
                    ),
                    true,
                )
            })?;
        drop(registry);

        let chunks = mtmd
            .tokenize(
                MtmdInputText {
                    text: prompt.to_string(),
                    add_special: true,
                    parse_special: true,
                },
                &[audio],
            )
            .map_err(|error| {
                (
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        format!("Failed to tokenize llama.cpp ASR audio prompt: {error}"),
                    ),
                    true,
                )
            })?;
        let n_past = chunks
            .eval_chunks(mtmd, &mut context, 0, 0, N_BATCH, true)
            .map_err(|error| {
                (
                    AsrPortError::new(
                        AsrPortErrorKind::Runtime,
                        format!("Failed to evaluate llama.cpp ASR audio: {error}"),
                    ),
                    true,
                )
            })?;

        let mut sampler = LlamaSampler::greedy();
        let mut decoder = encoding_rs::UTF_8.new_decoder();
        let mut piece_bytes = Vec::new();
        let mut piece = String::new();
        let mut generated = String::new();
        let available = context.n_ctx().saturating_sub(n_past.max(0) as u32) as usize;
        let max_tokens = match stage {
            DecodeStage::Partial => MAX_PARTIAL_GENERATED_TOKENS,
            DecodeStage::Final => MAX_GENERATED_TOKENS,
        };
        let generation_limit = max_tokens.min(available);
        let generation_end =
            n_past.saturating_add(i32::try_from(generation_limit).unwrap_or(i32::MAX));

        for token_position in n_past..generation_end {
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

            let mut batch = LlamaBatch::new(1, 1);
            batch
                .add(token, token_position, &[0], true)
                .map_err(|error| {
                    (
                        AsrPortError::new(
                            AsrPortErrorKind::Runtime,
                            format!("Failed to prepare llama.cpp decode batch: {error}"),
                        ),
                        true,
                    )
                })?;
            context.decode(&mut batch).map_err(|error| {
                (
                    AsrPortError::new(
                        AsrPortErrorKind::Runtime,
                        format!("llama.cpp token generation failed: {error}"),
                    ),
                    true,
                )
            })?;
        }

        let text = match stage {
            DecodeStage::Partial => parse_qwen3_asr_partial_output(&generated, language_forced),
            DecodeStage::Final => parse_qwen3_asr_output(&generated),
        };

        if text.is_empty() {
            Ok(None)
        } else {
            Ok(Some(PseudoStreamDecodeResult {
                text,
                tokens: None,
                timestamps: None,
                durations: None,
            }))
        }
    }
}

impl PseudoStreamDecoder for Qwen3PseudoStreamDecoder {
    fn decode(
        &self,
        audio_samples: &[f32],
        stage: DecodeStage,
    ) -> Result<Option<PseudoStreamDecodeResult>, AsrPortError> {
        crate::ensure_windows_runtime_dlls();
        if audio_samples.len() < 800 {
            return Ok(None);
        }

        let audio = match MtmdBitmap::from_audio_data(audio_samples) {
            Ok(audio) => audio,
            Err(error) => {
                if stage == DecodeStage::Partial {
                    log::debug!("Skipping partial decode due to audio conversion error: {error}");
                    return Ok(None);
                }
                return Err(AsrPortError::new(
                    AsrPortErrorKind::InvalidRequest,
                    format!("Failed to create llama.cpp audio input: {error}"),
                ));
            }
        };

        if !audio.is_audio() {
            if stage == DecodeStage::Partial {
                return Ok(None);
            }
            return Err(AsrPortError::invalid_request(
                "Input is not a supported audio file.",
            ));
        }

        let mut state = self.state.lock().map_err(|_| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                "llama.cpp streaming decoder lock was poisoned.",
            )
        })?;
        let state_ref = &mut *state;

        match Self::decode_with_state(
            self.backend,
            &state_ref.model,
            &mut state_ref.mtmd,
            &self.prompt,
            self.language_forced,
            self.num_threads,
            &audio,
            stage,
        ) {
            Ok(result) => Ok(result),
            Err((error, true))
                if state_ref.using_gpu
                    && self.model_file.is_some()
                    && self.mmproj_file.is_some() =>
            {
                let model_file = self.model_file.as_ref().expect("checked");
                let mmproj_file = self.mmproj_file.as_ref().expect("checked");
                log::warn!("llama.cpp streaming GPU inference failed; reloading on CPU: {error}");
                let (cpu_model, cpu_mtmd, cpu_touch) = init_inference(
                    self.backend,
                    model_file,
                    mmproj_file,
                    self.num_threads,
                    LlamaGpuBackend::Cpu,
                )?;
                state_ref._touch_on_drop = Some(cpu_touch);
                // Replace `mtmd` BEFORE `model` so the old GPU `MtmdContext` is freed while
                // its owning `LlamaModel` is still alive.
                state_ref.mtmd = cpu_mtmd;
                state_ref.model = cpu_model;
                state_ref.using_gpu = false;
                Self::decode_with_state(
                    self.backend,
                    &state_ref.model,
                    &mut state_ref.mtmd,
                    &self.prompt,
                    self.language_forced,
                    self.num_threads,
                    &audio,
                    stage,
                )
                .map_err(|(err, _)| err)
            }
            Err((error, _)) => Err(error),
        }
    }
}

/// Holds live-prepared llama.cpp ASR + VAD leases so prepared live models remain
/// resident under the unified lease-based eviction rule without special pin flags.
#[derive(Default)]
pub(crate) struct PreparedLlamaLiveLeases {
    // Field order matters: refresh `last_used_at` before releasing `_model` Arc.
    pub _touch: Option<TouchOnDrop>,
    pub _model: Option<Arc<LlamaModel>>,
    pub _vad: Option<VadSessionLease>,
    pub vad_path: Option<PathBuf>,
}

/// Atomically checks `keep_live_resident` under the `prepared_live` lock to close the
/// TOCTOU race if residency is disabled while a model load is in flight.
fn replace_prepared_live_if_resident_and_prune(
    prepared_live: &Mutex<PreparedLlamaLiveLeases>,
    keep_live_resident: &std::sync::atomic::AtomicBool,
    vad_engines: &VadEngineSet,
    next: PreparedLlamaLiveLeases,
) {
    let (stored, old, rejected) = {
        let mut guard = prepared_live.lock().unwrap_or_else(|e| e.into_inner());
        if keep_live_resident.load(std::sync::atomic::Ordering::Acquire) {
            let old = std::mem::replace(&mut *guard, next);
            (true, old, None)
        } else {
            let old = std::mem::take(&mut *guard);
            (false, old, Some(next))
        }
    };
    if !stored {
        drop(old);
        drop(rejected);
        return;
    }
    let old_model_weak = old._model.as_ref().map(Arc::downgrade);
    let old_vad_path = old.vad_path.clone();
    drop(old);
    if let Some(weak_model) = old_model_weak {
        prune_idle_llama_model_if_unleased(&weak_model);
    }
    if let Some(vad_path) = old_vad_path {
        vad_engines.prune_idle_path(&vad_path);
    }
}

/// Replaces `prepared_live` and evicts only the previously prepared live model/VAD
/// if they now have zero active leases, leaving unrelated idle batch models intact.
pub(crate) fn replace_prepared_live_and_prune(
    prepared_live: &Mutex<PreparedLlamaLiveLeases>,
    vad_engines: &VadEngineSet,
    next: PreparedLlamaLiveLeases,
) {
    let old = {
        let mut guard = prepared_live.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::replace(&mut *guard, next)
    };
    let old_model_weak = old._model.as_ref().map(Arc::downgrade);
    let old_vad_path = old.vad_path.clone();
    drop(old);
    if let Some(weak_model) = old_model_weak {
        prune_idle_llama_model_if_unleased(&weak_model);
    }
    if let Some(vad_path) = old_vad_path {
        vad_engines.prune_idle_path(&vad_path);
    }
}

/// Factory producing streaming ASR sessions backed by llama.cpp and [`PseudoStreamingSession`].
#[derive(Clone)]
pub struct LlamaCppStreamingFactory {
    vad_engines: VadEngineSet,
    punct_engines: PunctuationEngineSet,
    prepared_live: Arc<Mutex<PreparedLlamaLiveLeases>>,
    keep_live_resident: Arc<std::sync::atomic::AtomicBool>,
}

impl LlamaCppStreamingFactory {
    pub fn new(vad_engines: VadEngineSet, punct_engines: PunctuationEngineSet) -> Self {
        Self {
            vad_engines,
            punct_engines,
            prepared_live: Arc::new(Mutex::new(PreparedLlamaLiveLeases::default())),
            keep_live_resident: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        }
    }

    pub(crate) fn with_prepared_live(
        vad_engines: VadEngineSet,
        punct_engines: PunctuationEngineSet,
        prepared_live: Arc<Mutex<PreparedLlamaLiveLeases>>,
        keep_live_resident: Arc<std::sync::atomic::AtomicBool>,
    ) -> Self {
        Self {
            vad_engines,
            punct_engines,
            prepared_live,
            keep_live_resident,
        }
    }
}

#[async_trait]
impl StreamingAsrFactoryPort for LlamaCppStreamingFactory {
    async fn prepare(&self, spec: &StreamingInferenceSpec) -> Result<(), AsrPortError> {
        let request = spec.engine_request();
        let validated = validate_streaming_request(&request)?;
        let vad_engines = self.vad_engines.clone();
        let prepared_live = Arc::clone(&self.prepared_live);
        let keep_live_resident = Arc::clone(&self.keep_live_resident);

        tokio::task::spawn_blocking(move || {
            let gpu_backend = resolve_asr_gpu_offload(validated.gpu_offload);
            let backend = backend()?;
            let (model, mtmd, _used_gpu, touch) = init_inference_with_fallback(
                backend,
                &validated.model_file,
                &validated.mmproj_file,
                validated.num_threads,
                gpu_backend,
            )?;
            // Explicitly drop `mtmd` while `model` is still alive so `mtmd_free` never runs
            // after `LlamaModel` is freed.
            drop(mtmd);
            let vad_path = validated
                .vad_model
                .as_deref()
                .filter(|p| !p.trim().is_empty())
                .map(PathBuf::from);
            let prepared_vad = vad_path
                .as_deref()
                .and_then(|vad_path| vad_engines.acquire_session_lease(vad_path).ok());
            replace_prepared_live_if_resident_and_prune(
                &prepared_live,
                &keep_live_resident,
                &vad_engines,
                PreparedLlamaLiveLeases {
                    _touch: Some(touch),
                    _model: Some(model),
                    _vad: prepared_vad,
                    vad_path,
                },
            );
            Ok(())
        })
        .await
        .map_err(|error| {
            AsrPortError::runtime(format!(
                "Failed to prepare llama.cpp streaming resources: {error}"
            ))
        })?
    }

    async fn create(
        &self,
        pipeline_id: &str,
        spec: &StreamingInferenceSpec,
        observer: Arc<dyn AsrRuntimeObserver>,
    ) -> Result<Arc<dyn AsrStreamingSession>, AsrPortError> {
        let request = spec.engine_request();
        let validated = validate_streaming_request(&request)?;
        let vad_engines = self.vad_engines.clone();
        let punct_engines = self.punct_engines.clone();
        let prepared_live = Arc::clone(&self.prepared_live);
        let keep_live_resident = Arc::clone(&self.keep_live_resident);
        let pipeline_id = pipeline_id.to_string();

        tokio::task::spawn_blocking(move || {
            let gpu_backend = resolve_asr_gpu_offload(validated.gpu_offload);
            let backend = backend()?;
            let (model, mtmd, using_gpu, touch) = init_inference_with_fallback(
                backend,
                &validated.model_file,
                &validated.mmproj_file,
                validated.num_threads,
                gpu_backend,
            )?;

            let prompt = qwen3_asr_prompt(&model, &validated.hotwords, validated.language_prefill)?;
            let language_forced = validated.language_prefill.is_some();

            let vad_path = validated
                .vad_model
                .as_deref()
                .filter(|p| !p.trim().is_empty())
                .map(PathBuf::from)
                .ok_or_else(|| {
                    AsrPortError::new(
                        AsrPortErrorKind::InvalidRequest,
                        "VAD model path is required for llama.cpp streaming transcription",
                    )
                })?;

            let mut vad_options = VadDetectionOptions::streaming_defaults(vad_path.clone());
            if validated.vad_buffer > 0.0 {
                vad_options.buffer_seconds = validated.vad_buffer;
            }
            let vad = vad_engines.create_stream_detector(&vad_options)?;
            if keep_live_resident.load(std::sync::atomic::Ordering::Acquire) {
                let prepared_vad = vad_engines.acquire_session_lease(&vad_path).ok();
                replace_prepared_live_if_resident_and_prune(
                    &prepared_live,
                    &keep_live_resident,
                    &vad_engines,
                    PreparedLlamaLiveLeases {
                        _touch: Some(touch.clone()),
                        _model: Some(Arc::clone(&model)),
                        _vad: prepared_vad,
                        vad_path: Some(vad_path),
                    },
                );
            } else {
                let old = {
                    let mut guard = prepared_live.lock().unwrap_or_else(|e| e.into_inner());
                    std::mem::take(&mut *guard)
                };
                drop(old);
            }

            let punctuation = load_configured_punctuation(
                &punct_engines,
                validated.punctuation_model.as_deref().map(Path::new),
            )?;

            let decoder = Arc::new(
                Qwen3PseudoStreamDecoder::new(
                    backend,
                    model,
                    mtmd,
                    prompt,
                    language_forced,
                    validated.num_threads,
                )
                .with_cpu_fallback(validated.model_file, validated.mmproj_file, using_gpu)
                .with_touch_on_drop(touch),
            );

            let session = PseudoStreamingSession::new(PseudoStreamingSessionConfig {
                instance_id: pipeline_id,
                decoder,
                vad,
                punctuation,
                observer,
                normalization_options: validated.normalization_options,
                postprocess_options: validated.postprocess_options,
                initial_refresh_rate_ms: validated.initial_refresh_rate_ms,
                enable_partial_decoding: validated.enable_partial_decoding,
                vad_min_silence_duration_ms: Some(
                    (vad_options.min_silence_duration * 1000.0).round() as u32,
                ),
                vad_max_speech_duration_ms: Some(
                    (vad_options.max_speech_duration * 1000.0).round() as u32,
                ),
            })?;

            Ok(Arc::new(session) as Arc<dyn AsrStreamingSession>)
        })
        .await
        .map_err(|error| {
            AsrPortError::runtime(format!(
                "Failed to create llama.cpp streaming session: {error}"
            ))
        })?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_core::models::config::ModelFileConfig;
    use sona_core::ports::asr::BatchSegmentationMode;

    fn create_test_model_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sona-llama-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("model.gguf"), b"dummy").unwrap();
        std::fs::write(dir.join("mmproj.gguf"), b"dummy").unwrap();
        dir
    }

    fn sample_streaming_request(model_dir: &Path) -> AsrTranscriptionRequest {
        AsrTranscriptionRequest {
            mode: AsrMode::Streaming,
            language: "zh".to_string(),
            enable_itn: false,
            normalization_options: TranscriptNormalizationOptions::default(),
            postprocess_options: TranscriptPostprocessOptions::default(),
            hotwords: Some("Sona, AI".to_string()),
            speaker_processing: None,
            engine_config: AsrEngineConfig::Local {
                local_engine: LocalAsrEngine::LlamaCpp,
                model_id: Some("qwen3-asr-0.6b-q8-gguf".to_string()),
                model_path: model_dir.to_string_lossy().to_string(),
                num_threads: 4,
                punctuation_model: None,
                alignment_model: None,
                vad_model: Some("silero_vad.onnx".to_string()),
                vad_buffer: 0.5,
                batch_segmentation_mode: BatchSegmentationMode::Vad,
                model_type: MODEL_TYPE_QWEN3_ASR.to_string(),
                file_config: Box::new(Some(ModelFileConfig {
                    model: Some("model.gguf".to_string()),
                    mmproj: Some("mmproj.gguf".to_string()),
                    ..ModelFileConfig::default()
                })),
                gpu_acceleration: Some("auto".to_string()),
                initial_refresh_rate_ms: None,
                enable_partial_decoding: None,
                ffmpeg_enabled: None,
                ffmpeg_path: None,
                stream_input_options: None,
            },
        }
    }

    #[test]
    fn validate_streaming_request_extracts_expected_fields() {
        let dir = create_test_model_dir();
        let request = sample_streaming_request(&dir);
        let validated = validate_streaming_request(&request).expect("validation should succeed");

        assert_eq!(validated.num_threads, 4);
        assert_eq!(validated.language_prefill, Some("Chinese"));
        assert_eq!(validated.hotwords, vec!["Sona", "AI"]);
        assert_eq!(validated.vad_model.as_deref(), Some("silero_vad.onnx"));
        assert_eq!(validated.vad_buffer, 0.5);
        assert_eq!(validated.model_file, dir.join("model.gguf"));
        assert_eq!(validated.mmproj_file, dir.join("mmproj.gguf"));
        assert_eq!(validated.gpu_offload, GpuOffload::Auto);
        assert_eq!(validated.enable_partial_decoding, None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn validate_streaming_request_respects_enable_partial_decoding() {
        let dir = create_test_model_dir();
        let request = sample_streaming_request(&dir).with_enable_partial_decoding(Some(false));
        let validated = validate_streaming_request(&request).expect("validation should succeed");
        assert_eq!(validated.enable_partial_decoding, Some(false));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn validate_streaming_request_rejects_batch_mode() {
        let dir = create_test_model_dir();
        let mut request = sample_streaming_request(&dir);
        request.mode = AsrMode::Batch;

        let error = validate_streaming_request(&request).expect_err("should reject batch mode");
        assert_eq!(error.kind, AsrPortErrorKind::InvalidRequest);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn validate_streaming_request_rejects_wrong_engine() {
        let dir = create_test_model_dir();
        let mut request = sample_streaming_request(&dir);
        if let AsrEngineConfig::Local {
            ref mut local_engine,
            ..
        } = request.engine_config
        {
            *local_engine = LocalAsrEngine::SherpaOnnx;
        }

        let error = validate_streaming_request(&request).expect_err("should reject wrong engine");
        assert_eq!(error.kind, AsrPortErrorKind::Unsupported);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn validate_streaming_request_rejects_wrong_model_type() {
        let dir = create_test_model_dir();
        let mut request = sample_streaming_request(&dir);
        if let AsrEngineConfig::Local {
            ref mut model_type, ..
        } = request.engine_config
        {
            *model_type = "whisper".to_string();
        }

        let error =
            validate_streaming_request(&request).expect_err("should reject wrong model type");
        assert_eq!(error.kind, AsrPortErrorKind::Unsupported);
        assert!(error.message.contains(MODEL_TYPE_QWEN3_ASR));
        assert!(error.message.contains(MODEL_TYPE_CONFUCIUS4_R2T2));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn validate_streaming_request_accepts_confucius4_r2t2() {
        let dir = create_test_model_dir();
        let mut request = sample_streaming_request(&dir);
        if let AsrEngineConfig::Local {
            ref mut model_type, ..
        } = request.engine_config
        {
            *model_type = MODEL_TYPE_CONFUCIUS4_R2T2.to_string();
        }

        let validated =
            validate_streaming_request(&request).expect("confucius4-r2t2 should succeed");
        assert_eq!(validated.model_file, dir.join("model.gguf"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn validate_streaming_request_rejects_unsupported_language() {
        let dir = create_test_model_dir();
        let mut request = sample_streaming_request(&dir);
        request.language = "klingon".to_string();

        let error =
            validate_streaming_request(&request).expect_err("should reject unsupported language");
        assert_eq!(error.kind, AsrPortErrorKind::Unsupported);
        let _ = std::fs::remove_dir_all(dir);
    }
}
