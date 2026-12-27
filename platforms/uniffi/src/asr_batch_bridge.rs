use crate::json_bridge::parse_core_json;
use crate::mapper::{
    history_transcript_segments_from_ffi, history_transcript_segments_to_ffi,
    transcript_segment_to_ffi,
};
use crate::{FfiTranscriptSegment, SonaCoreBindingError, SonaCoreBindingResult};
use serde_json::Value;
use sona_core::export::ExportFormat;
use sona_core::models::config::ModelFileConfig;
use sona_core::ports::asr::{
    AsrEngineConfig, AsrMode, AsrTranscriptionRequest, GROQ_WHISPER_PROVIDER_ID,
    MISTRAL_VOXTRAL_PROVIDER_ID, OnlineAsrProviderRequest, OnlineBatchTranscriptionOutput,
    OnlineBatchTranscriptionRequest, VOLCENGINE_DOUBAO_PROVIDER_ID, find_online_asr_provider,
};
use sona_core::transcription::postprocess::{
    TranscriptNormalizationOptions, TranscriptPostprocessOptions, TranscriptPostprocessor,
    TranscriptTextReplacementRuleSet,
};
use sona_core::transcription::runtime::{BatchTranscribePlan, OutputTarget};
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiOnlineAsrBatchProvider {
    VolcengineDoubao,
    GroqWhisper,
    MistralVoxtral,
}

impl FfiOnlineAsrBatchProvider {
    fn provider_id(self) -> &'static str {
        match self {
            Self::VolcengineDoubao => VOLCENGINE_DOUBAO_PROVIDER_ID,
            Self::GroqWhisper => GROQ_WHISPER_PROVIDER_ID,
            Self::MistralVoxtral => MISTRAL_VOXTRAL_PROVIDER_ID,
        }
    }
}

#[derive(uniffi::Object)]
pub struct FfiOnlineAsrApiKey {
    value: String,
}

/// Value equality so records embedding the key keep deriving `PartialEq`.
/// Not constant-time; must not be used to verify a credential.
impl PartialEq for FfiOnlineAsrApiKey {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl Eq for FfiOnlineAsrApiKey {}

impl fmt::Debug for FfiOnlineAsrApiKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FfiOnlineAsrApiKey")
            .field("value", &"<redacted>")
            .finish()
    }
}

#[uniffi::export]
impl FfiOnlineAsrApiKey {
    #[uniffi::constructor]
    pub fn new(value: String) -> Arc<Self> {
        Arc::new(Self { value })
    }
}

impl FfiOnlineAsrApiKey {
    /// Reads the secret. Deliberately not exported: the value must never become
    /// a readable property on the generated Kotlin handle.
    pub(crate) fn expose(&self) -> &str {
        &self.value
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiOnlineAsrBatchRequest {
    pub audio_path: String,
    pub provider: FfiOnlineAsrBatchProvider,
    pub api_key: Arc<FfiOnlineAsrApiKey>,
    pub language: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct FfiSpeakerProcessingConfig {
    #[uniffi(default = None)]
    pub speaker_segmentation_model_path: Option<String>,
    #[uniffi(default = None)]
    pub speaker_embedding_model_path: Option<String>,
    #[uniffi(default = None)]
    pub sensitivity: Option<String>,
    #[uniffi(default = None)]
    pub app_data_dir: Option<String>,
    #[uniffi(default = None)]
    pub project_id: Option<String>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiOnlineAsrDynamicBatchRequest {
    pub audio_path: String,
    pub provider_id: String,
    pub config_json: String,
    pub api_key: Arc<FfiOnlineAsrApiKey>,
    pub language: String,
    pub enable_itn: bool,
    pub hotwords: Option<String>,
    #[uniffi(default = None)]
    pub speaker_processing: Option<FfiSpeakerProcessingConfig>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct FfiOnlineAsrBatchResult {
    pub segments: Vec<FfiTranscriptSegment>,
    pub audio_duration_ms: f64,
    pub buffered_samples: u64,
    pub stage: String,
    #[uniffi(default = None)]
    pub speaker_warning: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct FfiLocalAsrModelFiles {
    pub encoder: Option<String>,
    pub decoder: Option<String>,
    pub model: Option<String>,
    pub joiner: Option<String>,
    pub tokens: Option<String>,
    pub conv_frontend: Option<String>,
    pub encoder_adaptor: Option<String>,
    pub llm: Option<String>,
    pub embedding: Option<String>,
    pub tokenizer: Option<String>,
    pub mmproj: Option<String>,
    pub preprocessor: Option<String>,
    pub uncached_decoder: Option<String>,
    pub cached_decoder: Option<String>,
    pub merged_decoder: Option<String>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiLocalAsrBatchRequest {
    pub audio_path: String,
    pub model_path: String,
    pub num_threads: i32,
    pub model_type: String,
    pub punctuation_model: Option<String>,
    pub vad_model: Option<String>,
    pub vad_buffer: f32,
    pub files: Option<FfiLocalAsrModelFiles>,
    pub language: String,
    pub enable_itn: bool,
    pub hotwords: Option<String>,
    pub gpu_acceleration: Option<String>,
    #[uniffi(default = None)]
    pub speaker_processing: Option<FfiSpeakerProcessingConfig>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct FfiLocalAsrBatchResult {
    pub segments: Vec<FfiTranscriptSegment>,
    #[uniffi(default = None)]
    pub speaker_warning: Option<String>,
}

impl From<FfiLocalAsrModelFiles> for ModelFileConfig {
    fn from(value: FfiLocalAsrModelFiles) -> Self {
        Self {
            encoder: value.encoder,
            decoder: value.decoder,
            model: value.model,
            joiner: value.joiner,
            tokens: value.tokens,
            conv_frontend: value.conv_frontend,
            encoder_adaptor: value.encoder_adaptor,
            llm: value.llm,
            embedding: value.embedding,
            tokenizer: value.tokenizer,
            mmproj: value.mmproj,
            preprocessor: value.preprocessor,
            uncached_decoder: value.uncached_decoder,
            cached_decoder: value.cached_decoder,
            merged_decoder: value.merged_decoder,
            source_spm: None,
            target_spm: None,
            vocab: None,
        }
    }
}

pub(crate) fn build_local_batch_plan(
    request: FfiLocalAsrBatchRequest,
) -> SonaCoreBindingResult<BatchTranscribePlan> {
    if request.audio_path.trim().is_empty()
        || request.model_path.trim().is_empty()
        || request.model_type.trim().is_empty()
        || request.language.trim().is_empty()
        || request.num_threads <= 0
    {
        return Err(invalid_input("Local ASR batch request is incomplete."));
    }
    Ok(BatchTranscribePlan {
        input_path: PathBuf::from(request.audio_path.trim()),
        save_to_path: None,
        engine: sona_core::ports::asr::LocalAsrEngine::SherpaOnnx,
        model_path: request.model_path.trim().to_string(),
        num_threads: request.num_threads,
        enable_itn: request.enable_itn,
        language: request.language.trim().to_string(),
        punctuation_model: request
            .punctuation_model
            .filter(|value| !value.trim().is_empty()),
        alignment_model: None,
        vad_model: request.vad_model.filter(|value| !value.trim().is_empty()),
        vad_buffer: request.vad_buffer,
        batch_segmentation_mode: sona_core::ports::asr::BatchSegmentationMode::Vad,
        model_type: request.model_type.trim().to_string(),
        file_config: request.files.map(Into::into),
        hotwords: request.hotwords.filter(|value| !value.trim().is_empty()),
        speaker_processing: None,
        gpu_acceleration: request
            .gpu_acceleration
            .filter(|value| !value.trim().is_empty()),
        export_format: ExportFormat::Json,
        output_target: OutputTarget::Stdout,
        quiet: true,
        ffmpeg_enabled: false,
        ffmpeg_path: None,
        stream_input_options: None,
    })
}

pub(crate) async fn transcribe_local_asr_batch(
    request: FfiLocalAsrBatchRequest,
) -> SonaCoreBindingResult<FfiLocalAsrBatchResult> {
    let speaker_config = match request.speaker_processing.clone() {
        Some(sp) => match tokio::task::spawn_blocking(move || {
            let cfg = crate::speaker_bridge::load_speaker_processing_config(
                sp.speaker_segmentation_model_path,
                sp.speaker_embedding_model_path,
                sp.sensitivity,
                sp.app_data_dir,
                sp.project_id,
            )?;
            let has_seg = cfg
                .speaker_segmentation_model_path
                .as_deref()
                .is_some_and(|p| !p.trim().is_empty());
            let has_emb = cfg
                .speaker_embedding_model_path
                .as_deref()
                .is_some_and(|p| !p.trim().is_empty());
            (has_seg && has_emb).then_some(cfg)
        })
        .await
        {
            Ok(config) => config,
            Err(error) => {
                log::warn!("[LocalBatchASR] failed to load speaker processing config: {error}");
                None
            }
        },
        None => None,
    };
    let mut plan = build_local_batch_plan(request)?;
    plan.speaker_processing = speaker_config;
    let (segments, speaker_warning) = sona_sherpa_onnx::batch::LocalBatchAsrAdapter::new(
        sona_vad::built_in_engines(),
        sona_punct::built_in_engines(),
    )
    .transcribe_with_speaker_warning(plan)
    .await?;

    Ok(FfiLocalAsrBatchResult {
        segments: segments.iter().map(transcript_segment_to_ffi).collect(),
        speaker_warning,
    })
}

pub(crate) fn merge_online_provider_config(
    provider_id: &str,
    config_json: &str,
    api_key: &FfiOnlineAsrApiKey,
) -> SonaCoreBindingResult<(String, Value)> {
    let provider_id = provider_id.trim();
    if provider_id.is_empty() {
        return Err(invalid_input("Online ASR provider id must not be empty."));
    }
    if api_key.expose().trim().is_empty() {
        return Err(invalid_input("Online ASR API Key must not be empty."));
    }
    let manifest = find_online_asr_provider(provider_id).ok_or_else(|| {
        invalid_input(format!(
            "Online ASR provider manifest is missing {provider_id}."
        ))
    })?;
    let mut config = manifest.defaults.clone();
    let config_object = config.as_object_mut().ok_or_else(|| {
        invalid_input(format!(
            "Online ASR provider defaults for {provider_id} must be an object."
        ))
    })?;
    if !config_json.trim().is_empty() {
        let overrides: Value = parse_core_json(config_json, "Online ASR provider config")?;
        let override_object = overrides.as_object().ok_or_else(|| {
            invalid_input("Online ASR provider config overrides must be a JSON object.")
        })?;
        for (key, value) in override_object {
            if key == "apiKey" {
                continue;
            }
            if let Some(text) = value.as_str() {
                if !text.trim().is_empty() {
                    config_object.insert(key.clone(), Value::String(text.trim().to_string()));
                }
            } else if !value.is_null() {
                config_object.insert(key.clone(), value.clone());
            }
        }
    }
    config_object.insert(
        "apiKey".to_string(),
        Value::String(api_key.expose().trim().to_string()),
    );
    Ok((manifest.profile_id.clone(), config))
}

pub(crate) fn validate_request(request: &FfiOnlineAsrBatchRequest) -> SonaCoreBindingResult<()> {
    if request.audio_path.trim().is_empty() {
        return Err(invalid_input("Online ASR audio path must not be empty."));
    }
    if request.language.trim().is_empty() {
        return Err(invalid_input("Online ASR language must not be empty."));
    }
    if request.api_key.expose().trim().is_empty() {
        return Err(invalid_input("Online ASR API Key must not be empty."));
    }
    Ok(())
}

pub(crate) fn build_core_request(
    request: &FfiOnlineAsrBatchRequest,
) -> SonaCoreBindingResult<OnlineBatchTranscriptionRequest> {
    validate_request(request)?;
    build_dynamic_core_request(&FfiOnlineAsrDynamicBatchRequest {
        audio_path: request.audio_path.clone(),
        provider_id: request.provider.provider_id().to_string(),
        config_json: String::new(),
        api_key: request.api_key.clone(),
        language: request.language.clone(),
        enable_itn: false,
        hotwords: None,
        speaker_processing: None,
    })
}

pub(crate) fn build_dynamic_core_request(
    request: &FfiOnlineAsrDynamicBatchRequest,
) -> SonaCoreBindingResult<OnlineBatchTranscriptionRequest> {
    if request.audio_path.trim().is_empty() {
        return Err(invalid_input("Online ASR audio path must not be empty."));
    }
    if request.language.trim().is_empty() {
        return Err(invalid_input("Online ASR language must not be empty."));
    }
    let provider_id = request.provider_id.trim();
    let (profile_id, config) =
        merge_online_provider_config(provider_id, &request.config_json, &request.api_key)?;

    Ok(OnlineBatchTranscriptionRequest {
        save_to_path: None,
        file_path: PathBuf::from(request.audio_path.trim()),
        request: AsrTranscriptionRequest {
            mode: AsrMode::Batch,
            language: request.language.trim().to_string(),
            enable_itn: request.enable_itn,
            normalization_options: TranscriptNormalizationOptions::default(),
            postprocess_options: TranscriptPostprocessOptions::default(),
            hotwords: request
                .hotwords
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
            speaker_processing: None,
            engine_config: AsrEngineConfig::Online {
                ffmpeg_enabled: None,
                ffmpeg_path: None,
                provider: OnlineAsrProviderRequest {
                    provider_id: provider_id.to_string(),
                    profile_id,
                    config,
                },
            },
        },
    })
}

pub(crate) fn output_to_ffi(output: OnlineBatchTranscriptionOutput) -> FfiOnlineAsrBatchResult {
    FfiOnlineAsrBatchResult {
        segments: output
            .segments
            .iter()
            .map(transcript_segment_to_ffi)
            .collect(),
        audio_duration_ms: output.audio_duration_ms,
        buffered_samples: u64::try_from(output.buffered_samples)
            .expect("usize fits u64 on supported UniFFI targets"),
        stage: output.stage,
        speaker_warning: None,
    }
}

pub(crate) async fn transcribe_online_asr_batch(
    request: FfiOnlineAsrBatchRequest,
) -> SonaCoreBindingResult<FfiOnlineAsrBatchResult> {
    let request = build_core_request(&request)?;
    sona_online_asr::OnlineAsrAdapter
        .transcribe_batch(request)
        .await
        .map(output_to_ffi)
        .map_err(Into::into)
}

pub(crate) async fn transcribe_online_asr_batch_with_config(
    request: FfiOnlineAsrDynamicBatchRequest,
) -> SonaCoreBindingResult<FfiOnlineAsrBatchResult> {
    let audio_path = request.audio_path.trim().to_string();
    let speaker_config = match request.speaker_processing.clone() {
        Some(sp) => match tokio::task::spawn_blocking(move || {
            crate::speaker_bridge::load_speaker_processing_config(
                sp.speaker_segmentation_model_path,
                sp.speaker_embedding_model_path,
                sp.sensitivity,
                sp.app_data_dir,
                sp.project_id,
            )
        })
        .await
        {
            Ok(config) => config,
            Err(error) => {
                log::warn!("[OnlineBatchASR] failed to load speaker processing config: {error}");
                None
            }
        },
        None => None,
    };
    let core_request = build_dynamic_core_request(&request)?;
    let mut output = sona_online_asr::OnlineAsrAdapter
        .transcribe_batch(core_request)
        .await?;
    let mut speaker_warning = None;
    if let Some(sp_config) = speaker_config.as_ref()
        && sp_config
            .speaker_embedding_model_path
            .as_deref()
            .is_some_and(|p| !p.trim().is_empty())
        && output.segments.iter().any(|seg| seg.speaker.is_some())
        && !sona_core::history::is_network_url(&audio_path)
    {
        match sona_sherpa_onnx::speaker_processing::match_cloud_speaker_segments_from_file(
            std::path::Path::new(&audio_path),
            output.segments.clone(),
            Some(sp_config),
        )
        .await
        {
            Ok(matched) => {
                output.segments = matched;
            }
            Err(error) => {
                let message = sona_core::runtime::logging::sanitize_log_text(&error.to_string());
                log::warn!(
                    "[OnlineBatchASR] cloud speaker voiceprint match degraded gracefully: {message}"
                );
                speaker_warning = Some(message);
            }
        }
    }
    let mut mapped = output_to_ffi(output);
    mapped.speaker_warning = speaker_warning;
    Ok(mapped)
}

fn compile_text_replacement_postprocessor(
    rule_sets_json: &str,
    drop_final_dot_segments: bool,
) -> SonaCoreBindingResult<TranscriptPostprocessor> {
    let rule_sets: Vec<TranscriptTextReplacementRuleSet> = if rule_sets_json.trim().is_empty() {
        Vec::new()
    } else {
        parse_core_json(rule_sets_json, "text replacement rule sets")?
    };
    TranscriptPostprocessor::compile(TranscriptPostprocessOptions {
        text_replacement_sets: rule_sets,
        drop_final_dot_segments,
    })
    .map_err(|error| invalid_input(error.to_string()))
}

pub(crate) fn apply_text_replacements_v1(
    text: String,
    rule_sets_json: String,
) -> SonaCoreBindingResult<String> {
    let postprocessor = compile_text_replacement_postprocessor(&rule_sets_json, false)?;
    Ok(postprocessor.apply_text_replacements(&text))
}

pub(crate) fn apply_text_replacements_to_segments_v1(
    segments: Vec<FfiTranscriptSegment>,
    rule_sets_json: String,
) -> SonaCoreBindingResult<Vec<FfiTranscriptSegment>> {
    let postprocessor = compile_text_replacement_postprocessor(&rule_sets_json, true)?;
    let core_segments = history_transcript_segments_from_ffi(segments)
        .map_err(|error| invalid_input(error.to_string()))?;
    let processed = postprocessor.process_segments(core_segments);
    Ok(history_transcript_segments_to_ffi(processed))
}

fn invalid_input(reason: impl Into<String>) -> SonaCoreBindingError {
    SonaCoreBindingError::InvalidInput {
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_core::ports::asr::{
        AsrEngineConfig, AsrMode, GROQ_WHISPER_PROVIDER_ID, MISTRAL_VOXTRAL_PROVIDER_ID,
        OnlineBatchTranscriptionOutput, VOLCENGINE_DOUBAO_PROVIDER_ID,
    };
    use sona_core::transcription::transcript::TranscriptSegment;

    fn request(provider: FfiOnlineAsrBatchProvider) -> FfiOnlineAsrBatchRequest {
        FfiOnlineAsrBatchRequest {
            audio_path: "recording.wav".to_string(),
            provider,
            api_key: FfiOnlineAsrApiKey::new("  temporary-secret  ".to_string()),
            language: "  auto  ".to_string(),
        }
    }

    #[test]
    fn builds_all_three_provider_requests_from_manifest_defaults() {
        let cases = [
            (
                FfiOnlineAsrBatchProvider::VolcengineDoubao,
                VOLCENGINE_DOUBAO_PROVIDER_ID,
                "volcengine-doubao-default",
                "batchResourceId",
                "volc.bigasr.auc_turbo",
            ),
            (
                FfiOnlineAsrBatchProvider::GroqWhisper,
                GROQ_WHISPER_PROVIDER_ID,
                "groq-whisper-default",
                "model",
                "whisper-large-v3-turbo",
            ),
            (
                FfiOnlineAsrBatchProvider::MistralVoxtral,
                MISTRAL_VOXTRAL_PROVIDER_ID,
                "mistral-voxtral-default",
                "model",
                "mistral-small-latest",
            ),
        ];

        for (provider, provider_id, profile_id, default_key, default_value) in cases {
            let core = build_core_request(&request(provider)).expect("core batch request");

            assert_eq!(core.file_path.to_string_lossy(), "recording.wav");
            assert_eq!(core.request.mode, AsrMode::Batch);
            assert_eq!(core.request.language, "auto");
            assert!(!core.request.enable_itn);
            let AsrEngineConfig::Online { provider, .. } = core.request.engine_config else {
                panic!("batch request should use the online engine");
            };
            assert_eq!(provider.provider_id, provider_id);
            assert_eq!(provider.profile_id, profile_id);
            assert_eq!(provider.config["apiKey"], "temporary-secret");
            assert_eq!(provider.config[default_key], default_value);
        }
    }

    #[test]
    fn api_key_debug_output_is_redacted() {
        let key = FfiOnlineAsrApiKey::new("private-value".to_string());
        let debug = format!("{key:?}");

        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("private-value"));
    }

    #[test]
    fn validation_rejects_invalid_inputs_before_dispatch() {
        let mut input = request(FfiOnlineAsrBatchProvider::GroqWhisper);
        input.audio_path.clear();
        let error = validate_request(&input).expect_err("empty paths must fail");
        assert!(error.to_string().contains("audio path"));
        assert!(!error.to_string().contains("temporary-secret"));

        input.audio_path = "recording.wav".to_string();
        input.language = "   ".to_string();
        let error = validate_request(&input).expect_err("empty language must fail");
        assert!(error.to_string().contains("language"));

        input.language = "auto".to_string();
        input.api_key = FfiOnlineAsrApiKey::new("   ".to_string());
        let error = validate_request(&input).expect_err("empty API keys must fail");
        assert!(error.to_string().contains("API Key"));
    }

    #[test]
    fn batch_output_mapping_preserves_segments_and_metrics() {
        let output = OnlineBatchTranscriptionOutput {
            segments: vec![TranscriptSegment {
                id: "segment-1".to_string(),
                text: "hello".to_string(),
                start: 0.25,
                end: 1.5,
                is_final: true,
                timing: None,
                tokens: Some(vec!["hello".to_string()]),
                timestamps: Some(vec![0.25]),
                durations: Some(vec![1.25]),
                translation: Some("hola".to_string()),
                draft_translation: None,
                speaker: None,
                speaker_attribution: None,
            }],
            audio_duration_ms: 1_500.0,
            buffered_samples: 24_000,
            stage: "groq_batch_complete".to_string(),
        };

        let mapped = output_to_ffi(output);

        assert_eq!(mapped.segments[0].id, "segment-1");
        assert_eq!(mapped.segments[0].translation.as_deref(), Some("hola"));
        assert_eq!(mapped.audio_duration_ms, 1_500.0);
        assert_eq!(mapped.buffered_samples, 24_000);
        assert_eq!(mapped.stage, "groq_batch_complete");
    }

    #[test]
    fn dynamic_batch_request_merges_config_overrides_and_keeps_opaque_api_key() {
        let req = FfiOnlineAsrDynamicBatchRequest {
            audio_path: "sample.wav".to_string(),
            provider_id: "deepgram".to_string(),
            config_json: r#"{"model":"nova-3","apiKey":"spoofed","batchEndpoint":""}"#.to_string(),
            api_key: FfiOnlineAsrApiKey::new("real-secret".to_string()),
            language: "en".to_string(),
            enable_itn: true,
            hotwords: Some("Sona\nDeepSeek".to_string()),
            speaker_processing: None,
        };
        let core = build_dynamic_core_request(&req).expect("dynamic batch request");
        assert!(core.request.enable_itn);
        assert_eq!(core.request.hotwords.as_deref(), Some("Sona\nDeepSeek"));
        let AsrEngineConfig::Online { provider, .. } = core.request.engine_config else {
            panic!("expected online engine");
        };
        assert_eq!(provider.provider_id, "deepgram");
        assert_eq!(provider.profile_id, "deepgram-default");
        assert_eq!(provider.config["model"], "nova-3");
        assert_eq!(provider.config["apiKey"], "real-secret");
    }

    #[test]
    fn provider_catalog_exposes_all_manifest_providers_with_models_and_spec() {
        let providers = crate::online_asr_providers();
        assert_eq!(providers.len(), 13);
        let deepgram = providers
            .iter()
            .find(|p| p.id == "deepgram")
            .expect("deepgram provider");
        assert_eq!(deepgram.streaming.supported, Some(true));
        assert!(
            deepgram
                .spec
                .as_ref()
                .and_then(|s| s.console_url.as_deref())
                .is_some()
        );
        assert!(
            deepgram
                .models
                .iter()
                .any(|m| m.id == "nova-3" && m.is_default)
        );
        assert!(deepgram.fields.iter().any(|f| f.name == "model"));
    }

    #[test]
    fn local_batch_request_preserves_complete_model_configuration() {
        let plan = build_local_batch_plan(FfiLocalAsrBatchRequest {
            audio_path: " input.wav ".to_string(),
            model_path: " models/qwen ".to_string(),
            num_threads: 4,
            model_type: " qwen3-asr ".to_string(),
            punctuation_model: Some("punct.onnx".to_string()),
            vad_model: Some("vad.onnx".to_string()),
            vad_buffer: 7.0,
            files: Some(FfiLocalAsrModelFiles {
                encoder: Some("encoder.int8.onnx".to_string()),
                decoder: Some("decoder.int8.onnx".to_string()),
                conv_frontend: Some("conv_frontend.onnx".to_string()),
                tokenizer: Some("tokenizer".to_string()),
                ..Default::default()
            }),
            language: " auto ".to_string(),
            enable_itn: true,
            hotwords: Some("Sona".to_string()),
            gpu_acceleration: Some("cpu".to_string()),
            speaker_processing: None,
        })
        .expect("local batch plan");

        assert_eq!(plan.input_path, PathBuf::from("input.wav"));
        assert_eq!(plan.model_path, "models/qwen");
        assert_eq!(plan.model_type, "qwen3-asr");
        assert_eq!(
            plan.file_config.unwrap().conv_frontend.as_deref(),
            Some("conv_frontend.onnx")
        );
        assert!(plan.enable_itn);
    }

    #[test]
    fn local_batch_request_rejects_incomplete_inputs() {
        let error = build_local_batch_plan(FfiLocalAsrBatchRequest {
            audio_path: String::new(),
            model_path: "model".to_string(),
            num_threads: 2,
            model_type: "sensevoice".to_string(),
            punctuation_model: None,
            vad_model: None,
            vad_buffer: 5.0,
            files: None,
            language: "auto".to_string(),
            enable_itn: true,
            hotwords: None,
            gpu_acceleration: None,
            speaker_processing: None,
        })
        .expect_err("blank audio path must fail");

        assert!(error.to_string().contains("incomplete"));
    }

    #[test]
    fn text_replacement_helpers_apply_compiled_rules_to_text_and_segments() {
        let rules_json = r#"[
            {
                "enabled": true,
                "ignoreCase": true,
                "rules": [
                    { "from": "sona", "to": "Sona" },
                    { "from": "gpui", "to": "GPUI" }
                ]
            },
            {
                "enabled": false,
                "ignoreCase": false,
                "rules": [
                    { "from": "Sona", "to": "Disabled" }
                ]
            }
        ]"#
        .to_string();

        let replaced_text =
            apply_text_replacements_v1("SONA uses gpui".to_string(), rules_json.clone())
                .expect("text replacement");
        assert_eq!(replaced_text, "Sona uses GPUI");

        let segments = vec![
            FfiTranscriptSegment {
                id: "seg-1".to_string(),
                text: "hello sona".to_string(),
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
            },
            FfiTranscriptSegment {
                id: "seg-2".to_string(),
                text: ".".to_string(),
                start: 1.0,
                end: 1.2,
                is_final: true,
                timing: None,
                tokens: None,
                timestamps: None,
                durations: None,
                translation: None,
                draft_translation: None,
                speaker: None,
                speaker_attribution: None,
            },
        ];
        let replaced_segments = apply_text_replacements_to_segments_v1(segments, rules_json)
            .expect("segment replacement");
        assert_eq!(replaced_segments.len(), 1);
        assert_eq!(replaced_segments[0].text, "hello Sona");
    }
}
