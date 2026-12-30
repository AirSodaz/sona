use crate::models::config::ModelFileConfig;
use crate::models::preset_models::LanguageMode;
use crate::transcription::asr_metrics::{AsrInferenceMetric, AsrModelLoadMetric};
use crate::transcription::postprocess::TranscriptPostprocessor;
pub use crate::transcription::postprocess::{
    TranscriptNormalizationOptions, TranscriptPostprocessOptions, TranscriptTextReplacementRule,
    TranscriptTextReplacementRuleSet,
};
use crate::transcription::runtime::BatchTranscribePlan;
use crate::transcription::transcript::{TranscriptSegment, TranscriptUpdate};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "specta")]
use specta::Type;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

const ONLINE_ASR_PROVIDERS_JSON: &str = include_str!("online-asr-providers.json");

pub const LOCAL_SHERPA_ONNX_PROVIDER_ID: &str = "local_sherpa_onnx";
pub const LOCAL_LLAMA_CPP_PROVIDER_ID: &str = "local_llama_cpp";
pub const VOLCENGINE_DOUBAO_PROVIDER_ID: &str = "volcengine-doubao";
pub const VOLCENGINE_DOUBAO_LEGACY_PROVIDER_KEY: &str = "volcengineDoubao";
pub const GROQ_WHISPER_PROVIDER_ID: &str = "groq-whisper";
pub const MISTRAL_VOXTRAL_PROVIDER_ID: &str = "mistral-voxtral";
pub const OPENAI_WHISPER_PROVIDER_ID: &str = "openai-whisper";
pub const DEEPGRAM_PROVIDER_ID: &str = "deepgram";
pub const ASSEMBLYAI_PROVIDER_ID: &str = "assemblyai";
pub const ELEVENLABS_PROVIDER_ID: &str = "elevenlabs";
pub const AZURE_SPEECH_PROVIDER_ID: &str = "azure-speech";
pub const GOOGLE_GEMINI_ASR_PROVIDER_ID: &str = "google-gemini";
pub const XAI_ASR_PROVIDER_ID: &str = "xai";
pub const GLADIA_PROVIDER_ID: &str = "gladia";
pub const REVAI_PROVIDER_ID: &str = "revai";
pub const FAL_WHISPER_PROVIDER_ID: &str = "fal-whisper";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "kebab-case")]
pub enum LocalAsrEngine {
    #[default]
    SherpaOnnx,
    LlamaCpp,
}

impl LocalAsrEngine {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SherpaOnnx => "sherpa-onnx",
            Self::LlamaCpp => "llama-cpp",
        }
    }

    pub const fn provider_id(self) -> &'static str {
        match self {
            Self::SherpaOnnx => LOCAL_SHERPA_ONNX_PROVIDER_ID,
            Self::LlamaCpp => LOCAL_LLAMA_CPP_PROVIDER_ID,
        }
    }

    pub fn from_name(value: &str) -> Option<Self> {
        match value {
            "sherpa-onnx" => Some(Self::SherpaOnnx),
            "llama-cpp" => Some(Self::LlamaCpp),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "kebab-case")]
pub enum AsrEngine {
    /// Local offline transcription.
    #[serde(rename = "local", alias = "local-sherpa")]
    Local,
    Online,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum AsrMode {
    Streaming,
    #[serde(alias = "offline")]
    Batch,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum BatchSegmentationMode {
    #[default]
    Vad,
    Whole,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AsrPortErrorKind {
    InvalidRequest,
    FileSystem,
    Model,
    Authentication,
    RateLimited,
    Timeout,
    Network,
    Protocol,
    Unsupported,
    Unavailable,
    Runtime,
}

impl AsrPortErrorKind {
    /// Returns a stable SCREAMING_SNAKE_CASE code for this kind.
    pub fn as_code(self) -> &'static str {
        match self {
            Self::InvalidRequest => "INVALID_REQUEST",
            Self::FileSystem => "FILE_SYSTEM",
            Self::Model => "MODEL_ERROR",
            Self::Authentication => "AUTHENTICATION",
            Self::RateLimited => "RATE_LIMITED",
            Self::Timeout => "TIMEOUT",
            Self::Network => "NETWORK",
            Self::Protocol => "PROTOCOL",
            Self::Unsupported => "UNSUPPORTED",
            Self::Unavailable => "UNAVAILABLE",
            Self::Runtime => "RUNTIME",
        }
    }
}

/// A typed error returned by Core ASR ports.
///
/// `stable_code` is an optional override used to preserve backward-compatible
/// public codes (e.g. FFI or HTTP) when an adapter-specific error is mapped to
/// this type. Callers should use [`AsrPortError::code`] rather than reading
/// `kind` directly when they need the wire-level code string.
#[derive(Clone, Debug, thiserror::Error)]
#[error("{message}")]
pub struct AsrPortError {
    pub kind: AsrPortErrorKind,
    pub message: String,
    stable_code: Option<String>,
}

impl PartialEq for AsrPortError {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind && self.message == other.message
    }
}

impl Eq for AsrPortError {}

impl AsrPortError {
    pub fn new(kind: AsrPortErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            stable_code: None,
        }
    }

    /// Attach a stable public code that overrides the kind-derived code.
    pub fn with_code(mut self, code: impl Into<String>) -> Self {
        self.stable_code = Some(code.into());
        self
    }

    /// Returns the stable code for use in public-facing contracts.
    /// Returns the override if one was set, otherwise falls back to
    /// `kind.as_code()`.
    pub fn code(&self) -> &str {
        self.stable_code
            .as_deref()
            .unwrap_or_else(|| self.kind.as_code())
    }

    pub fn invalid_request(message: impl Into<String>) -> Self {
        Self::new(AsrPortErrorKind::InvalidRequest, message)
    }

    pub fn runtime(message: impl Into<String>) -> Self {
        Self::new(AsrPortErrorKind::Runtime, message)
    }
}

impl Serialize for AsrPortError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut s = serializer.serialize_struct("AsrPortError", 2)?;
        s.serialize_field("code", self.code())?;
        s.serialize_field("message", &self.message)?;
        s.end()
    }
}

impl From<String> for AsrPortError {
    fn from(message: String) -> Self {
        Self::runtime(message)
    }
}

impl From<&str> for AsrPortError {
    fn from(message: &str) -> Self {
        Self::runtime(message)
    }
}

#[async_trait]
pub trait BatchTranscriberPort: Send + Sync {
    async fn transcribe(
        &self,
        plan: BatchTranscribePlan,
    ) -> Result<Vec<TranscriptSegment>, AsrPortError>;

    async fn transcribe_with_observer(
        &self,
        plan: BatchTranscribePlan,
        observer: Arc<dyn BatchTranscriptionObserver>,
    ) -> Result<Vec<TranscriptSegment>, AsrPortError> {
        let segments = self.transcribe(plan).await?;
        observer.on_transcript_update(&TranscriptUpdate {
            remove_ids: Vec::new(),
            upsert_segments: segments.clone(),
        });
        observer.on_progress(100.0);
        Ok(segments)
    }
}

pub trait BatchTranscriptionObserver: Send + Sync {
    /// Correlates diagnostic events without exposing input URLs or transcript text.
    fn diagnostic_id(&self) -> Option<&str> {
        None
    }
    /// Decoded input duration excluding any seek offset and replayed overlap.
    fn on_audio_duration_ms(&self, _duration_ms: f64) {}
    fn on_progress(&self, progress: f32);
    fn on_transcript_update(&self, update: &TranscriptUpdate);
    fn is_cancelled(&self) -> bool {
        false
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoopBatchTranscriptionObserver;

impl BatchTranscriptionObserver for NoopBatchTranscriptionObserver {
    fn on_progress(&self, _progress: f32) {}

    fn on_transcript_update(&self, _update: &TranscriptUpdate) {}
}

#[derive(Clone, Debug, PartialEq)]
pub struct AsrTranscriptUpdateEvent {
    pub instance_id: String,
    pub stage: String,
    pub update: TranscriptUpdate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AsrStreamingErrorEvent {
    pub instance_id: String,
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AsrStreamBoundaryEvent {
    pub instance_id: String,
    pub sequence: u64,
    pub end_sample: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AsrAudioFrame {
    pub sequence: u64,
    pub start_sample: u64,
    pub samples: Arc<[f32]>,
}

/// Assigns a monotonic sequence and sample cursor to frames produced by a
/// single input source. Hosts use this small pure helper when their capture
/// API only exposes raw PCM chunks.
#[derive(Debug, Default, Clone, Copy)]
pub struct StreamingAudioFrameCursor {
    next_sequence: u64,
    next_sample: u64,
}

impl StreamingAudioFrameCursor {
    pub fn next_samples(&mut self, samples: impl Into<Arc<[f32]>>) -> AsrAudioFrame {
        let samples = samples.into();
        let frame = AsrAudioFrame::new(self.next_sequence, self.next_sample, samples);
        self.next_sequence = self.next_sequence.saturating_add(1);
        self.next_sample = frame.end_sample();
        frame
    }

    pub fn next_pcm_s16le(&mut self, bytes: &[u8]) -> Result<AsrAudioFrame, AsrPortError> {
        let frame = AsrAudioFrame::from_pcm_s16le(self.next_sequence, self.next_sample, bytes)?;
        self.observe(&frame);
        Ok(frame)
    }

    pub fn observe(&mut self, frame: &AsrAudioFrame) {
        self.next_sequence = self.next_sequence.max(frame.sequence.saturating_add(1));
        self.next_sample = self.next_sample.max(frame.end_sample());
    }
}

impl AsrAudioFrame {
    pub fn new(sequence: u64, start_sample: u64, samples: impl Into<Arc<[f32]>>) -> Self {
        Self {
            sequence,
            start_sample,
            samples: samples.into(),
        }
    }

    pub fn end_sample(&self) -> u64 {
        self.start_sample.saturating_add(self.samples.len() as u64)
    }

    pub fn from_pcm_s16le(
        sequence: u64,
        start_sample: u64,
        bytes: &[u8],
    ) -> Result<Self, AsrPortError> {
        if !bytes.len().is_multiple_of(2) {
            return Err(AsrPortError::invalid_request(
                "PCM16 payload must contain complete samples",
            ));
        }
        let samples = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|sample| i16::from_le_bytes(*sample) as f32 / 32768.0)
            .collect::<Vec<_>>();
        Ok(Self::new(sequence, start_sample, samples))
    }
}

pub trait AsrRuntimeObserver: Send + Sync {
    fn on_transcript_update(&self, event: &AsrTranscriptUpdateEvent);
    fn on_model_load(&self, metric: &AsrModelLoadMetric);
    fn on_live_inference(&self, metric: &AsrInferenceMetric);

    fn on_streaming_error(&self, _event: &AsrStreamingErrorEvent) {}

    fn on_stream_boundary(&self, _event: &AsrStreamBoundaryEvent) {}

    /// Announces the bounded work remaining after a consumer stops receiving live audio.
    fn on_translation_drain_started(&self, _instance_id: &str, _budget: std::time::Duration) {}
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoopAsrRuntimeObserver;

impl AsrRuntimeObserver for NoopAsrRuntimeObserver {
    fn on_transcript_update(&self, _event: &AsrTranscriptUpdateEvent) {}

    fn on_model_load(&self, _metric: &AsrModelLoadMetric) {}

    fn on_live_inference(&self, _metric: &AsrInferenceMetric) {}
}

#[async_trait]
pub trait AsrStreamingSession: Send + Sync {
    async fn start(&self) -> Result<(), AsrPortError>;
    async fn stop(&self) -> Result<(), AsrPortError>;
    async fn flush(&self) -> Result<(), AsrPortError>;
    async fn feed_audio_frame(&self, frame: AsrAudioFrame) -> Result<(), AsrPortError>;
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(Type))]
pub struct StreamInputOptions {
    /// 0-based ordinal index among embedded (non-external) audio streams for FFmpeg `-map 0:a:<index>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_stream_index: Option<u32>,
    /// Explicit HTTP User-Agent to forward to FFmpeg (e.g., to match a 302 redirect probe).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    /// Known media duration in seconds (e.g. from Emby/Jellyfin runtimeTicks) for real progress reporting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub expected_duration_seconds: Option<f64>,
    /// Seek offset in seconds for breakpoint resume (`ffmpeg -ss <offset>` before `-i`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub start_offset_seconds: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct BatchTranscriptionRequest {
    pub instance_id: Option<String>,
    pub file_path: PathBuf,
    pub save_to_path: Option<PathBuf>,
    pub model_path: String,
    pub num_threads: i32,
    pub enable_itn: bool,
    pub language: String,
    pub punctuation_model: Option<String>,
    pub alignment_model: Option<String>,
    pub vad_model: Option<String>,
    pub vad_buffer: f32,
    pub batch_segmentation_mode: BatchSegmentationMode,
    pub model_type: String,
    pub file_config: Option<ModelFileConfig>,
    pub hotwords: Option<String>,
    pub speaker_processing: Option<crate::transcription::speaker::SpeakerProcessingConfig>,
    pub normalization_options: TranscriptNormalizationOptions,
    pub postprocessor: TranscriptPostprocessor,
    pub gpu_acceleration: Option<String>,
    pub engine: LocalAsrEngine,
    pub ffmpeg_enabled: bool,
    pub ffmpeg_path: Option<String>,
    pub stream_input_options: Option<StreamInputOptions>,
}

impl BatchTranscriptionRequest {
    pub fn from_local_asr_request(
        file_path: PathBuf,
        save_to_path: Option<PathBuf>,
        request: AsrTranscriptionRequest,
        speaker_processing: Option<crate::transcription::speaker::SpeakerProcessingConfig>,
        instance_id: Option<String>,
    ) -> Result<Self, AsrPortError> {
        let AsrTranscriptionRequest {
            language,
            enable_itn,
            normalization_options,
            postprocess_options,
            hotwords,
            engine_config,
            ..
        } = request;

        match engine_config {
            AsrEngineConfig::Local {
                local_engine,
                model_path,
                num_threads,
                punctuation_model,
                alignment_model,
                vad_model,
                vad_buffer,
                batch_segmentation_mode,
                model_type,
                file_config,
                gpu_acceleration,
                ffmpeg_enabled,
                ffmpeg_path,
                stream_input_options,
                ..
            } => Ok(Self {
                instance_id,
                file_path,
                save_to_path,
                model_path,
                num_threads,
                enable_itn,
                language,
                punctuation_model,
                alignment_model,
                vad_model,
                vad_buffer,
                batch_segmentation_mode,
                model_type,
                file_config: *file_config,
                hotwords,
                speaker_processing,
                normalization_options,
                postprocessor: TranscriptPostprocessor::compile(postprocess_options)
                    .map_err(|error| AsrPortError::invalid_request(error.to_string()))?,
                gpu_acceleration,
                engine: local_engine,
                ffmpeg_enabled: ffmpeg_enabled
                    .unwrap_or_else(|| ffmpeg_path.as_ref().is_some_and(|p| !p.trim().is_empty())),
                ffmpeg_path,
                stream_input_options,
            }),
            _ => Err(AsrPortError::invalid_request(
                "Expected local ASR engine config",
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocalSherpaStreamingRequest {
    pub instance_id: String,
    pub model_path: String,
    pub num_threads: i32,
    pub enable_itn: bool,
    pub language: String,
    pub punctuation_model: Option<String>,
    pub alignment_model: Option<String>,
    pub vad_model: Option<String>,
    pub vad_buffer: f32,
    pub model_type: String,
    pub file_config: Option<ModelFileConfig>,
    pub hotwords: Option<String>,
    pub speaker_processing: Option<crate::transcription::speaker::SpeakerProcessingConfig>,
    pub normalization_options: TranscriptNormalizationOptions,
    pub postprocess_options: TranscriptPostprocessOptions,
    pub gpu_acceleration: Option<String>,
    pub initial_refresh_rate_ms: Option<u32>,
    pub enable_partial_decoding: Option<bool>,
}

impl LocalSherpaStreamingRequest {
    pub fn from_local_sherpa_request(
        instance_id: String,
        request: AsrTranscriptionRequest,
    ) -> Result<Self, AsrPortError> {
        validate_local_asr_mode(&request, AsrMode::Streaming)?;

        let AsrTranscriptionRequest {
            language,
            enable_itn,
            normalization_options,
            postprocess_options,
            hotwords,
            speaker_processing,
            engine_config,
            ..
        } = request;

        match engine_config {
            AsrEngineConfig::Local {
                local_engine,
                model_id,
                model_path,
                num_threads,
                punctuation_model,
                alignment_model,
                vad_model,
                vad_buffer,
                model_type,
                file_config,
                gpu_acceleration,
                initial_refresh_rate_ms,
                enable_partial_decoding,
                ..
            } => {
                if local_engine != LocalAsrEngine::SherpaOnnx {
                    return Err(local_asr_engine_mismatch(
                        LocalAsrEngine::SherpaOnnx,
                        local_engine,
                    ));
                }
                Ok(Self {
                    instance_id,
                    model_path,
                    num_threads,
                    enable_itn,
                    language,
                    punctuation_model,
                    alignment_model,
                    vad_model,
                    vad_buffer,
                    model_type,
                    file_config: *file_config,
                    hotwords,
                    speaker_processing,
                    normalization_options,
                    postprocess_options,
                    gpu_acceleration,
                    initial_refresh_rate_ms: initial_refresh_rate_ms.or_else(|| {
                        model_id
                            .as_deref()
                            .and_then(crate::models::preset_models::find_preset_model)
                            .and_then(|m| m.resolved_rules().initial_refresh_rate_ms)
                    }),
                    enable_partial_decoding,
                })
            }
            _ => Err(AsrPortError::invalid_request(
                "Expected LocalSherpa engine config",
            )),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OnlineBatchTranscriptionRequest {
    pub file_path: PathBuf,
    pub save_to_path: Option<PathBuf>,
    pub request: AsrTranscriptionRequest,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OnlineBatchTranscriptionOutput {
    pub segments: Vec<TranscriptSegment>,
    pub audio_duration_ms: f64,
    pub buffered_samples: usize,
    pub stage: String,
}

#[async_trait]
pub trait OnlineBatchTranscriberPort: Send + Sync {
    async fn transcribe(
        &self,
        request: OnlineBatchTranscriptionRequest,
    ) -> Result<OnlineBatchTranscriptionOutput, AsrPortError>;
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct AsrTranscriptionRequest {
    pub mode: AsrMode,
    pub language: String,
    pub enable_itn: bool,
    pub normalization_options: TranscriptNormalizationOptions,
    pub postprocess_options: TranscriptPostprocessOptions,
    pub hotwords: Option<String>,
    pub speaker_processing: Option<crate::transcription::speaker::SpeakerProcessingConfig>,

    #[serde(flatten)]
    pub engine_config: AsrEngineConfig,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(tag = "engine")]
pub enum AsrEngineConfig {
    /// Local offline transcription through a provider-crate engine.
    ///
    /// The `local-sherpa` alias keeps configs persisted by older versions
    /// deserializable; every write path emits the neutral `local` tag.
    #[serde(rename = "local", alias = "local-sherpa", rename_all = "camelCase")]
    Local {
        #[serde(default)]
        local_engine: LocalAsrEngine,
        #[serde(default)]
        model_id: Option<String>,
        model_path: String,
        num_threads: i32,
        #[serde(default)]
        punctuation_model: Option<String>,
        #[serde(default)]
        alignment_model: Option<String>,
        #[serde(default)]
        vad_model: Option<String>,
        #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
        vad_buffer: f32,
        #[serde(default)]
        batch_segmentation_mode: BatchSegmentationMode,
        model_type: String,
        #[serde(default)]
        file_config: Box<Option<ModelFileConfig>>,
        #[serde(default)]
        gpu_acceleration: Option<String>,
        #[serde(default)]
        initial_refresh_rate_ms: Option<u32>,
        #[serde(default)]
        enable_partial_decoding: Option<bool>,
        #[serde(default)]
        ffmpeg_enabled: Option<bool>,
        #[serde(default)]
        ffmpeg_path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stream_input_options: Option<StreamInputOptions>,
    },
    #[serde(rename = "online", rename_all = "camelCase")]
    Online {
        #[serde(rename = "onlineProvider")]
        provider: OnlineAsrProviderRequest,
        #[serde(default)]
        ffmpeg_enabled: Option<bool>,
        #[serde(default)]
        ffmpeg_path: Option<String>,
    },
}

impl AsrEngineConfig {
    /// The selected local engine, or `None` for online configs.
    pub fn local_engine(&self) -> Option<LocalAsrEngine> {
        match self {
            AsrEngineConfig::Local { local_engine, .. } => Some(*local_engine),
            AsrEngineConfig::Online { .. } => None,
        }
    }
}

impl AsrTranscriptionRequest {
    #[allow(clippy::too_many_arguments)]
    pub fn local_sherpa(
        mode: AsrMode,
        model_path: String,
        num_threads: i32,
        enable_itn: bool,
        language: String,
        punctuation_model: Option<String>,
        vad_model: Option<String>,
        vad_buffer: f32,
        model_type: String,
        file_config: Option<ModelFileConfig>,
        hotwords: Option<String>,
        normalization_options: TranscriptNormalizationOptions,
        postprocess_options: TranscriptPostprocessOptions,
        speaker_processing: Option<crate::transcription::speaker::SpeakerProcessingConfig>,
        gpu_acceleration: Option<String>,
    ) -> Self {
        Self {
            mode,
            language,
            enable_itn,
            normalization_options,
            postprocess_options,
            hotwords,
            speaker_processing,
            engine_config: AsrEngineConfig::Local {
                local_engine: LocalAsrEngine::SherpaOnnx,
                model_id: None,
                model_path,
                num_threads,
                punctuation_model,
                alignment_model: None,
                vad_model,
                vad_buffer,
                batch_segmentation_mode: BatchSegmentationMode::Vad,
                model_type,
                file_config: Box::new(file_config),
                gpu_acceleration,
                initial_refresh_rate_ms: None,
                enable_partial_decoding: None,
                ffmpeg_enabled: None,
                ffmpeg_path: None,
                stream_input_options: None,
            },
        }
    }

    pub fn with_alignment_model(mut self, alignment_model: Option<String>) -> Self {
        if let AsrEngineConfig::Local {
            alignment_model: ref mut model,
            ..
        } = self.engine_config
        {
            *model = alignment_model;
        }
        self
    }
    pub fn with_enable_partial_decoding(mut self, enable_partial_decoding: Option<bool>) -> Self {
        if let AsrEngineConfig::Local {
            enable_partial_decoding: ref mut enabled,
            ..
        } = self.engine_config
        {
            *enabled = enable_partial_decoding;
        }
        self
    }

    pub fn engine(&self) -> AsrEngine {
        match &self.engine_config {
            AsrEngineConfig::Local { .. } => AsrEngine::Local,
            AsrEngineConfig::Online { .. } => AsrEngine::Online,
        }
    }

    pub fn provider_id(&self) -> &str {
        match &self.engine_config {
            AsrEngineConfig::Local { local_engine, .. } => local_engine.provider_id(),
            AsrEngineConfig::Online { provider, .. } => provider.provider_id.as_str(),
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct StreamingInferenceSpec {
    request: AsrTranscriptionRequest,
}

impl StreamingInferenceSpec {
    pub fn from_request(request: &AsrTranscriptionRequest) -> Result<Self, AsrPortError> {
        if request.mode != AsrMode::Streaming {
            return Err(AsrPortError::invalid_request(
                "Streaming inference requires ASR mode streaming",
            ));
        }

        let mut request = request.clone();
        request.normalization_options = TranscriptNormalizationOptions::default();
        request.postprocess_options = TranscriptPostprocessOptions::default();
        Ok(Self { request })
    }

    pub fn engine_request(&self) -> AsrTranscriptionRequest {
        self.request.clone()
    }

    pub fn engine(&self) -> AsrEngine {
        self.request.engine()
    }

    pub fn provider_id(&self) -> &str {
        self.request.provider_id()
    }
}

impl fmt::Debug for StreamingInferenceSpec {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StreamingInferenceSpec")
            .field("engine", &self.engine())
            .field("provider_id", &self.provider_id())
            .field("mode", &self.request.mode)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug)]
pub struct StreamingOutputPolicy {
    normalization_options: TranscriptNormalizationOptions,
    postprocessor: TranscriptPostprocessor,
    next_timeline_id: Arc<AtomicU64>,
}

impl StreamingOutputPolicy {
    pub fn from_request(request: &AsrTranscriptionRequest) -> Result<Self, AsrPortError> {
        let postprocessor = TranscriptPostprocessor::compile(request.postprocess_options.clone())
            .map_err(|error| AsrPortError::invalid_request(error.to_string()))?;
        Ok(Self {
            normalization_options: request.normalization_options,
            postprocessor,
            next_timeline_id: Arc::new(AtomicU64::new(0)),
        })
    }

    pub fn process_update(&self, update: TranscriptUpdate) -> TranscriptUpdate {
        if !self.normalization_options.enable_timeline {
            return self.postprocessor.process_update(update);
        }

        let mut normalized = TranscriptUpdate {
            remove_ids: update.remove_ids,
            upsert_segments: Vec::new(),
        };
        for segment in update.upsert_segments {
            let segment_update =
                crate::transcription::transcript::build_transcript_update_with_id_generator(
                    segment,
                    self.normalization_options,
                    || {
                        let next = self.next_timeline_id.fetch_add(1, Ordering::Relaxed);
                        format!("timeline-{next}")
                    },
                );
            for remove_id in segment_update.remove_ids {
                if !normalized.remove_ids.contains(&remove_id) {
                    normalized.remove_ids.push(remove_id);
                }
            }
            normalized
                .upsert_segments
                .extend(segment_update.upsert_segments);
        }
        self.postprocessor.process_update(normalized)
    }
}

#[async_trait]
pub trait StreamingAsrFactoryPort: Send + Sync {
    async fn prepare(&self, spec: &StreamingInferenceSpec) -> Result<(), AsrPortError>;

    async fn create(
        &self,
        pipeline_id: &str,
        spec: &StreamingInferenceSpec,
        observer: Arc<dyn AsrRuntimeObserver>,
    ) -> Result<Arc<dyn AsrStreamingSession>, AsrPortError>;
}

pub fn validate_local_asr_mode(
    request: &AsrTranscriptionRequest,
    expected: AsrMode,
) -> Result<(), AsrPortError> {
    if request.engine() != AsrEngine::Local {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Unsupported,
            "Unsupported ASR engine for local ASR adapter",
        ));
    }
    if request.mode != expected {
        return Err(AsrPortError::invalid_request(format!(
            "ASR request mode mismatch: expected {:?}, got {:?}",
            expected, request.mode
        )));
    }
    Ok(())
}

pub fn local_asr_engine_mismatch(
    adapter: LocalAsrEngine,
    requested: LocalAsrEngine,
) -> AsrPortError {
    AsrPortError::new(
        AsrPortErrorKind::Unsupported,
        format!(
            "Local ASR adapter '{}' cannot execute engine '{}'.",
            adapter.as_str(),
            requested.as_str()
        ),
    )
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct OnlineAsrProviderRequest {
    pub provider_id: String,
    pub profile_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Unknown))]
    pub config: Value,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct VolcengineDoubaoAsrConfig {
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub streaming_endpoint: String,
    #[serde(default)]
    pub streaming_resource_id: String,
    #[serde(default)]
    pub batch_endpoint: String,
    #[serde(default)]
    pub batch_resource_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
struct OnlineAsrProviderManifest {
    schema_version: u32,
    providers: Vec<OnlineAsrProvider>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct OnlineAsrSupportedModel {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub modes: Vec<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub description_key: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub is_default: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct OnlineAsrProviderSpec {
    pub model_name: String,
    #[serde(default)]
    pub console_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct OnlineAsrUiField {
    pub name: String,
    #[serde(rename = "type")]
    pub field_type: String,
    #[serde(default)]
    pub label_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct OnlineAsrProviderUi {
    #[serde(default)]
    pub fields: Vec<OnlineAsrUiField>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct OnlineAsrProvider {
    pub id: String,
    /// Languages the hosted model can recognize, sorted ascending ISO 639
    /// codes (`yue` covers Cantonese).
    pub languages: Vec<String>,
    pub language_mode: LanguageMode,
    pub profile_id: String,
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Unknown))]
    pub defaults: Value,
    pub streaming: OnlineAsrCapability,
    pub batch: OnlineAsrBatchCapability,
    #[serde(default)]
    pub spec: Option<OnlineAsrProviderSpec>,
    #[serde(default)]
    pub models: Vec<OnlineAsrSupportedModel>,
    #[serde(default)]
    pub ui: Option<OnlineAsrProviderUi>,
}

impl OnlineAsrProvider {
    pub fn default_api_key_env(&self) -> Option<&str> {
        self.api_key_env
            .as_deref()
            .map(str::trim)
            .filter(|env| !env.is_empty())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct OnlineAsrCapability {
    pub supported: Option<bool>,
    pub requires_api_key: bool,
    pub required_config_fields: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct OnlineAsrBatchCapability {
    pub requires_api_key: bool,
    pub required_config_fields: Vec<String>,
    pub local_file_mode: OnlineAsrLocalFileBatchMode,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct OnlineAsrLocalFileBatchMode {
    pub supported: bool,
    pub endpoint: String,
    pub resource_id: String,
    pub unsupported_message: String,
}

static ONLINE_ASR_PROVIDER_MANIFEST: OnceLock<OnlineAsrProviderManifest> = OnceLock::new();

fn online_asr_provider_manifest() -> &'static OnlineAsrProviderManifest {
    ONLINE_ASR_PROVIDER_MANIFEST.get_or_init(|| {
        let manifest: OnlineAsrProviderManifest = serde_json::from_str(ONLINE_ASR_PROVIDERS_JSON)
            .expect("shared online ASR providers JSON should be valid");
        assert_eq!(
            manifest.schema_version, 2,
            "shared online ASR providers schema version should be supported"
        );
        assert!(
            manifest
                .providers
                .iter()
                .any(|provider| provider.id == VOLCENGINE_DOUBAO_PROVIDER_ID),
            "shared online ASR providers JSON should include Volcengine Doubao"
        );
        for provider in &manifest.providers {
            assert!(
                !provider.profile_id.trim().is_empty(),
                "online ASR provider profile id should not be empty"
            );
            validate_capability_config_fields(
                &provider.id,
                "streaming",
                &provider.streaming.required_config_fields,
            );
            validate_capability_config_fields(
                &provider.id,
                "batch",
                &provider.batch.required_config_fields,
            );
            if provider.streaming.requires_api_key || provider.batch.requires_api_key {
                assert!(
                    provider.defaults.get("apiKey").is_some()
                        || provider
                            .streaming
                            .required_config_fields
                            .iter()
                            .chain(provider.batch.required_config_fields.iter())
                            .any(|field| field == "apiKey"),
                    "online ASR provider requiring an API key should declare apiKey"
                );
                assert!(
                    provider.default_api_key_env().is_some(),
                    "online ASR provider {} requiring an API key should declare non-empty apiKeyEnv",
                    provider.id
                );
            }
            if provider.batch.local_file_mode.supported {
                assert!(
                    !provider.batch.local_file_mode.endpoint.trim().is_empty(),
                    "online ASR local file mode endpoint should not be empty"
                );
            } else {
                assert!(
                    !provider
                        .batch
                        .local_file_mode
                        .unsupported_message
                        .trim()
                        .is_empty(),
                    "online ASR local file mode unsupported message should not be empty"
                );
            }
        }
        manifest
    })
}

fn validate_capability_config_fields(provider_id: &str, label: &str, fields: &[String]) {
    for field in fields {
        assert!(
            !field.trim().is_empty(),
            "online ASR provider {provider_id} {label} config field should not be empty"
        );
    }
}

pub fn online_asr_providers() -> &'static [OnlineAsrProvider] {
    online_asr_provider_manifest().providers.as_slice()
}

pub fn find_online_asr_provider(provider_id: &str) -> Option<&'static OnlineAsrProvider> {
    online_asr_providers()
        .iter()
        .find(|provider| provider.id == provider_id)
}

pub fn online_asr_provider_ids() -> impl Iterator<Item = &'static str> {
    online_asr_providers()
        .iter()
        .map(|provider| provider.id.as_str())
}

bitflags::bitflags! {
    /// Declares which engine-neutral Core ports a local ASR engine can back.
    ///
    /// Capability bits are the single source of truth for feature gating:
    /// hosts derive UI availability and run-time routing decisions from this
    /// set instead of special-casing individual engines.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct EngineCapabilities: u16 {
        /// Can transcribe complete audio files through [`BatchTranscriberPort`].
        const BATCH = 1 << 0;
        /// Can create live sessions through [`StreamingAsrFactoryPort`].
        const STREAMING = 1 << 1;
        /// Can attribute transcript segments to speakers.
        const SPEAKER = 1 << 2;
        /// Can restore punctuation on transcripts.
        const PUNCTUATION = 1 << 3;
        /// Can bias recognition with user-provided hotwords.
        const HOTWORDS = 1 << 4;
        /// Can offload inference to a GPU when one is available.
        const GPU = 1 << 5;
    }
}

/// Engine-owned facade exposing one local ASR engine behind the
/// engine-neutral Core ports.
///
/// Implementations live in provider crates. Application and platform code
/// must depend only on this trait; hosts compose concrete adapters into an
/// application-level registry so adding an engine never requires touching
/// Core or shared wiring.
pub trait LocalAsrAdapter: Send + Sync {
    /// The local engine implemented by this adapter.
    fn engine(&self) -> LocalAsrEngine;

    /// The ports this adapter can back. Must agree with the accessors below:
    /// `BATCH` implies [`Self::batch_transcriber`] always succeeds, and the
    /// `STREAMING` bit implies [`Self::streaming_factory`] returns `Some`.
    fn capabilities(&self) -> EngineCapabilities;

    /// Batch transcription for this engine. Only meaningful when
    /// `capabilities()` contains `BATCH`.
    fn batch_transcriber(&self) -> Arc<dyn BatchTranscriberPort>;

    /// Streaming session factory for this engine, or `None` when the engine
    /// does not support live transcription.
    fn streaming_factory(&self) -> Option<Arc<dyn StreamingAsrFactoryPort>>;

    /// Prunes idle engine resources (such as idle model weights or execution
    /// contexts) to reclaim memory when shutting down or mutating runtime addons.
    ///
    /// Default implementation is a no-op.
    fn prune_idle_resources<'a>(
        &'a self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        Box::pin(std::future::ready(()))
    }

    /// Releases live-prepared leases held by this adapter when another engine becomes
    /// the active live streaming engine, evicting only the replaced live entries if
    /// unleased without force-evicting unrelated idle batch models.
    ///
    /// Default implementation is a no-op.
    fn release_prepared_live_resources<'a>(
        &'a self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        Box::pin(std::future::ready(()))
    }

    /// Configures whether live streaming models prepared or used by this adapter
    /// should retain resident `prepared_live` leases between sessions.
    ///
    /// Default implementation is a no-op.
    fn set_live_residency(&self, _keep_resident: bool) {}

    /// Drops any live-prepared residency leases held by this adapter without
    /// force-evicting cached models, allowing them to follow the active idle
    /// release policy (Immediate / Standard TTL / Never / manual Purge Now).
    ///
    /// Default implementation is a no-op.
    fn clear_prepared_live_leases<'a>(
        &'a self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        Box::pin(std::future::ready(()))
    }
}

pub fn pcm_i16_to_f32(samples: &[i16]) -> Vec<f32> {
    samples
        .iter()
        .map(|&sample| sample as f32 / 32768.0)
        .collect()
}

pub fn pcm_s16le_bytes_to_f32(bytes: &[u8]) -> Vec<f32> {
    let mut samples = Vec::new();
    pcm_s16le_bytes_to_f32_into(bytes, &mut samples);
    samples
}

pub fn pcm_s16le_bytes_to_f32_into(bytes: &[u8], samples: &mut Vec<f32>) {
    samples.clear();
    samples.extend(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|chunk| i16::from_le_bytes(*chunk) as f32 / 32768.0),
    );
}

pub fn pcm_i16_le_to_f32_samples(bytes: &[u8]) -> Result<Vec<f32>, AsrPortError> {
    if !bytes.len().is_multiple_of(2) {
        return Err(AsrPortError::invalid_request(
            "External PCM payload must contain complete i16 samples",
        ));
    }
    Ok(bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|sample| i16::from_le_bytes(*sample) as f32 / 32768.0)
        .collect())
}

pub fn find_ffmpeg_in_path() -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    #[cfg(windows)]
    let candidate_names = ["ffmpeg.exe", "ffmpeg.cmd", "ffmpeg.bat"];
    #[cfg(not(windows))]
    let candidate_names = ["ffmpeg"];

    for dir in std::env::split_paths(&path_var) {
        for name in &candidate_names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn resolve_ffmpeg_sidecar_path_from_exe(exe_path: &Path) -> Result<PathBuf, AsrPortError> {
    let exe_dir = exe_path.parent().ok_or_else(|| {
        AsrPortError::new(
            AsrPortErrorKind::FileSystem,
            "Could not determine directory of current executable",
        )
    })?;

    #[cfg(windows)]
    let sidecar_name = "ffmpeg.exe";
    #[cfg(not(windows))]
    let sidecar_name = "ffmpeg";

    Ok(exe_dir.join(sidecar_name))
}

pub fn resolve_ffmpeg_path_from_exe(
    custom_path: Option<&Path>,
    exe_path: &Path,
) -> Result<PathBuf, AsrPortError> {
    if let Some(path) = custom_path {
        let trimmed = path.to_string_lossy().trim().to_string();
        if !trimmed.is_empty() {
            let candidate = PathBuf::from(trimmed);
            if candidate.is_file() {
                return Ok(candidate);
            }
            return Err(AsrPortError::new(
                AsrPortErrorKind::FileSystem,
                format!("Custom FFmpeg path does not exist: {}", path.display()),
            ));
        }
    }

    // 1. Check sidecar next to exe
    let sidecar = resolve_ffmpeg_sidecar_path_from_exe(exe_path)?;
    if sidecar.is_file() {
        return Ok(sidecar);
    }

    // 2. Check resources/ directory next to exe (common in packaged apps)
    if let Some(exe_dir) = exe_path.parent() {
        #[cfg(windows)]
        let sidecar_name = "ffmpeg.exe";
        #[cfg(not(windows))]
        let sidecar_name = "ffmpeg";

        let res_path = exe_dir.join("resources").join(sidecar_name);
        if res_path.is_file() {
            return Ok(res_path);
        }
        let res_bin = exe_dir.join("resources").join("bin").join(sidecar_name);
        if res_bin.is_file() {
            return Ok(res_bin);
        }
        let tools_path = exe_dir.join("tools").join("bin").join(sidecar_name);
        if tools_path.is_file() {
            return Ok(tools_path);
        }
    }

    // 3. Check system PATH
    if let Some(path) = find_ffmpeg_in_path() {
        return Ok(path);
    }

    // 4. Default to sidecar path so existing error messages or tests expecting a path remain informative
    Ok(sidecar)
}

pub fn find_available_ffmpeg_from_exe(
    custom_path: Option<&Path>,
    exe_path: &Path,
) -> Option<PathBuf> {
    if let Some(path) = custom_path {
        let trimmed = path.to_string_lossy().trim().to_string();
        if !trimmed.is_empty() {
            let candidate = PathBuf::from(trimmed);
            return if candidate.is_file() {
                Some(candidate)
            } else {
                None
            };
        }
    }

    // 1. Check sidecar next to exe
    if let Some(sidecar) = resolve_ffmpeg_sidecar_path_from_exe(exe_path)
        .ok()
        .filter(|p| p.is_file())
    {
        return Some(sidecar);
    }

    // 2. Check resources/ directory next to exe
    if let Some(exe_dir) = exe_path.parent() {
        #[cfg(windows)]
        let sidecar_name = "ffmpeg.exe";
        #[cfg(not(windows))]
        let sidecar_name = "ffmpeg";

        let res_path = exe_dir.join("resources").join(sidecar_name);
        if res_path.is_file() {
            return Some(res_path);
        }
        let res_bin = exe_dir.join("resources").join("bin").join(sidecar_name);
        if res_bin.is_file() {
            return Some(res_bin);
        }
        let tools_path = exe_dir.join("tools").join("bin").join(sidecar_name);
        if tools_path.is_file() {
            return Some(tools_path);
        }
    }

    // 3. Check system PATH
    if let Some(path) = find_ffmpeg_in_path() {
        return Some(path);
    }

    None
}

pub fn find_available_ffmpeg(custom_path: Option<&Path>) -> Option<PathBuf> {
    let exe_path = std::env::current_exe().ok()?;
    find_available_ffmpeg_from_exe(custom_path, &exe_path)
}

pub fn resolve_ffmpeg_path(custom_path: Option<&Path>) -> Result<PathBuf, AsrPortError> {
    let exe_path = std::env::current_exe().map_err(|error| {
        AsrPortError::new(
            AsrPortErrorKind::FileSystem,
            format!("Could not determine path to current executable: {error}"),
        )
    })?;
    resolve_ffmpeg_path_from_exe(custom_path, &exe_path)
}

pub fn resolve_ffmpeg_sidecar_path() -> Result<PathBuf, AsrPortError> {
    let exe_path = std::env::current_exe().map_err(|error| {
        AsrPortError::new(
            AsrPortErrorKind::FileSystem,
            format!("Could not determine path to current executable: {error}"),
        )
    })?;
    resolve_ffmpeg_sidecar_path_from_exe(&exe_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn online_request_serializes_in_camel_case() {
        let request = AsrTranscriptionRequest {
            mode: AsrMode::Streaming,
            language: "auto".to_string(),
            enable_itn: false,
            normalization_options: TranscriptNormalizationOptions::default(),
            postprocess_options: TranscriptPostprocessOptions::default(),
            hotwords: None,
            speaker_processing: None,
            engine_config: AsrEngineConfig::Online {
                ffmpeg_enabled: None,
                ffmpeg_path: None,
                provider: OnlineAsrProviderRequest {
                    provider_id: "volcengine".to_string(),
                    profile_id: "default".to_string(),
                    config: serde_json::json!({"apiKey":"secret"}),
                },
            },
        };

        let json = serde_json::to_value(request).unwrap();
        assert_eq!(json["engine"], "online");
        assert_eq!(json["mode"], "streaming");
        assert_eq!(json["onlineProvider"]["providerId"], "volcengine");
    }

    #[test]
    fn converts_pcm_i16_to_f32_samples() {
        let samples = pcm_i16_to_f32(&[0, 16384, -32768]);
        assert_eq!(samples[0], 0.0);
        assert!((samples[1] - 0.5).abs() < 0.01);
        assert_eq!(samples[2], -1.0);
    }

    #[test]
    fn converts_pcm_s16le_bytes_to_f32_samples() {
        let samples = pcm_s16le_bytes_to_f32(&[0x00, 0x00, 0x00, 0x40, 0x00, 0x80, 0xff]);
        assert_eq!(samples, [0.0, 0.5, -1.0]);
    }

    #[test]
    fn pcm_conversion_reuses_output_and_clears_stale_samples() {
        let mut buffer = vec![0.0; 3];
        let allocation = buffer.as_ptr();
        pcm_s16le_bytes_to_f32_into(&[0x00, 0x20, 0xff], &mut buffer);
        assert_eq!(buffer, [0.25]);
        assert_eq!(buffer.as_ptr(), allocation);
        pcm_s16le_bytes_to_f32_into(&[], &mut buffer);
        assert!(buffer.is_empty());
    }

    #[test]
    fn resolves_ffmpeg_sidecar_path_from_exe_path() {
        let exe = Path::new("/tmp/sona-cli");
        let ffmpeg = resolve_ffmpeg_sidecar_path_from_exe(exe).unwrap();
        #[cfg(windows)]
        assert!(ffmpeg.ends_with("ffmpeg.exe"));
        #[cfg(not(windows))]
        assert!(ffmpeg.ends_with("ffmpeg"));
    }

    #[test]
    fn resolves_custom_ffmpeg_path_when_present_and_exists() {
        let current_exe = std::env::current_exe().unwrap();
        let resolved = resolve_ffmpeg_path(Some(&current_exe)).unwrap();
        assert_eq!(resolved, current_exe);
    }

    #[test]
    fn rejects_nonexistent_custom_ffmpeg_path() {
        let invalid_path = Path::new("/path/that/definitely/does/not/exist/ffmpeg");
        let error = resolve_ffmpeg_path(Some(invalid_path)).unwrap_err();
        assert_eq!(error.kind, AsrPortErrorKind::FileSystem);
        assert!(error.message.contains("Custom FFmpeg path does not exist"));
    }

    #[test]
    fn falls_back_to_sidecar_when_custom_path_is_empty() {
        let empty_path = Path::new("   ");
        let exe = Path::new("/tmp/sona-cli");
        let resolved = resolve_ffmpeg_path_from_exe(Some(empty_path), exe).unwrap();
        #[cfg(windows)]
        assert!(resolved.ends_with("ffmpeg.exe"));
        #[cfg(not(windows))]
        assert!(resolved.ends_with("ffmpeg"));
    }
    #[test]
    fn find_available_ffmpeg_returns_none_for_invalid_custom_path() {
        let invalid_path = Path::new("/path/that/definitely/does/not/exist/ffmpeg");
        let exe = Path::new("/tmp/sona-cli");
        let found = find_available_ffmpeg_from_exe(Some(invalid_path), exe);
        assert!(found.is_none());
    }

    #[test]
    fn find_available_ffmpeg_returns_custom_path_when_file_exists() {
        let current_exe = std::env::current_exe().unwrap();
        let exe = Path::new("/tmp/sona-cli");
        let found = find_available_ffmpeg_from_exe(Some(&current_exe), exe);
        assert_eq!(found.as_deref(), Some(current_exe.as_path()));
    }

    #[test]
    fn test_pcm_i16_le_to_f32_samples() {
        // Odd number of bytes
        let err = pcm_i16_le_to_f32_samples(&[0x00, 0x01, 0x02]).unwrap_err();
        assert_eq!(err.kind, AsrPortErrorKind::InvalidRequest);
        assert_eq!(
            err.message,
            "External PCM payload must contain complete i16 samples"
        );

        // Empty
        let empty = pcm_i16_le_to_f32_samples(&[]).unwrap();
        assert!(empty.is_empty());

        // Valid samples: 0, -32768, 32767
        let bytes = vec![
            0x00, 0x00, // 0
            0x00, 0x80, // -32768
            0xff, 0x7f, // 32767
        ];
        let samples = pcm_i16_le_to_f32_samples(&bytes).unwrap();
        assert_eq!(samples.len(), 3);
        assert_eq!(samples[0], 0.0);
        assert_eq!(samples[1], -1.0);
        assert!((samples[2] - (32767.0 / 32768.0)).abs() < 1e-6);
    }
}
