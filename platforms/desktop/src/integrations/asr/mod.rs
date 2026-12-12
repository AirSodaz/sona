use sona_application::local_asr::LocalAsrRegistry;
use sona_core::ports::asr::LOCAL_LLAMA_CPP_PROVIDER_ID;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use tauri::{AppHandle, Manager};

mod adapter;
mod factory;
mod metrics;
mod observer;
mod online;
mod state;
mod traits;
mod transcript;
mod types;

const BATCH_PROGRESS_EVENT: &str = "batch-progress";

pub(crate) fn recognizer_output_event(instance_id: &str) -> String {
    format!("recognizer-output-{instance_id}")
}

/// Session-scoped channel for a recording's live ASR and stop-time translation drain.
/// Keep in sync with the TS listeners (`buildRecordingTranslationEvent`) and with
/// `recordingPostProcessing.ts`.
pub(crate) fn recording_translation_event(session_id: &str) -> String {
    format!("recording-translation-{session_id}")
}

pub use adapter::DesktopLocalProviderAdapter;
pub use factory::{DesktopStreamingAsrFactory, create_desktop_streaming_asr_factory};
pub(crate) use observer::TauriAsrRuntimeObserver;
pub use sona_core::models::config::ModelFileConfig;
pub use sona_core::ports::asr::AsrPortError;
pub use sona_core::ports::asr::AsrStreamingSession;
pub use sona_core::transcription::asr_metrics::{
    AsrInferenceMetric, AsrModelLoadMetric, AsrRuntimeMetricsSnapshot,
};
pub use sona_core::transcription::postprocess::TranscriptPostprocessor;
pub use sona_sherpa_onnx::punctuation::{Punctuation, load_punctuation};
pub use sona_sherpa_onnx::recognizer::Recognizer;
pub use sona_sherpa_onnx::runtime::RecognizerPool;
pub use state::AsrState;
pub use state::ExternalLiveSource;
pub use traits::{AsrBatchProcessor, AsrProviderAdapter};
pub use types::{
    AsrEngine, AsrEngineConfig, AsrMode, AsrTranscriptionRequest, BatchSegmentationMode,
    BatchTranscriptionRequest, OnlineAsrProviderRequest, TranscriptNormalizationOptions,
    TranscriptPostprocessOptions, TranscriptSegment, TranscriptTextReplacementRule,
    TranscriptTextReplacementRuleSet, TranscriptTiming, TranscriptTimingLevel,
    TranscriptTimingSource, TranscriptTimingUnit, TranscriptUpdate, VolcengineDoubaoAsrConfig,
};

fn asr_adapters() -> &'static HashMap<&'static str, Arc<dyn AsrProviderAdapter>> {
    static ADAPTERS: OnceLock<HashMap<&'static str, Arc<dyn AsrProviderAdapter>>> = OnceLock::new();
    ADAPTERS.get_or_init(|| {
        let mut map: HashMap<&'static str, Arc<dyn AsrProviderAdapter>> = HashMap::new();
        let local = DesktopLocalProviderAdapter;
        map.insert(local.provider_id(), Arc::new(local));
        // The local provider adapter dispatches by inner engine, so register
        // it under every derived local engine id.
        map.insert(
            LOCAL_LLAMA_CPP_PROVIDER_ID,
            Arc::new(DesktopLocalProviderAdapter),
        );
        for capability in sona_online_asr::ONLINE_ASR_PROVIDER_CAPABILITIES {
            let adapter = online::DesktopOnlineAsrAdapter::new(capability.provider_id);
            map.insert(adapter.provider_id(), Arc::new(adapter));
        }
        map
    })
}

pub(crate) fn get_provider_id(request: &AsrTranscriptionRequest) -> Result<&str, AsrPortError> {
    Ok(request.provider_id())
}

pub(crate) fn ensure_adapter(
    request: &AsrTranscriptionRequest,
) -> Result<Arc<dyn AsrProviderAdapter>, AsrPortError> {
    let provider_id = match request.engine() {
        AsrEngine::Local => request.provider_id(),
        AsrEngine::Online => sona_online_asr::resolve_online_asr_provider_id(request)?,
    };
    asr_adapters().get(provider_id).cloned().ok_or_else(|| {
        AsrPortError::new(
            sona_core::ports::asr::AsrPortErrorKind::Unsupported,
            format!("不支持的 ASR provider：{provider_id}"),
        )
        .with_code("UNSUPPORTED_ONLINE_PROVIDER")
    })
}
pub async fn process_batch_file(
    emitter: Arc<dyn crate::platform::event::EventEmitterPort>,
    state: &AsrState,
    file_path: std::path::PathBuf,
    save_to_path: Option<std::path::PathBuf>,
    asr_request: AsrTranscriptionRequest,
    speaker_processing: Option<sona_core::transcription::speaker::SpeakerProcessingConfig>,
    instance_id: Option<String>,
) -> Result<Vec<TranscriptSegment>, AsrPortError> {
    let adapter = ensure_adapter(&asr_request)?;
    let processor = adapter
        .create_batch_processor(&asr_request)?
        .ok_or_else(|| {
            AsrPortError::runtime(format!(
                "Batch mode not supported for provider {}",
                get_provider_id(&asr_request).unwrap_or("unknown")
            ))
        })?;
    processor
        .process_file(
            emitter,
            state,
            file_path,
            save_to_path,
            asr_request,
            speaker_processing,
            instance_id,
        )
        .await
}

pub(crate) fn local_asr_registry(recognizer_pool: RecognizerPool) -> LocalAsrRegistry {
    let vad_engines = sona_vad::built_in_engines();
    let punct_engines = sona_punct::built_in_engines();
    LocalAsrRegistry::empty()
        .register(Arc::new(sona_sherpa_onnx::SherpaOnnxAdapter::new(
            recognizer_pool,
            vad_engines.clone(),
            punct_engines.clone(),
        )))
        .register(Arc::new(sona_llama_cpp::LlamaCppAdapter::new(
            vad_engines,
            punct_engines,
        )))
}

pub(crate) fn local_asr_registry_default() -> LocalAsrRegistry {
    local_asr_registry(RecognizerPool::default())
}

pub(crate) fn recognizer_pool_for_app(app: Option<&AppHandle>) -> RecognizerPool {
    app.and_then(|app| {
        app.try_state::<crate::services::DesktopServices>()
            .map(|services| services.asr.recognizer_pool())
            .or_else(|| app.try_state::<AsrState>().map(|s| s.recognizer_pool()))
    })
    .unwrap_or_else(RecognizerPool::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_core::ports::asr::{
        AsrEngineConfig, AsrMode, GROQ_WHISPER_PROVIDER_ID, LOCAL_SHERPA_ONNX_PROVIDER_ID,
        OnlineAsrProviderRequest, VOLCENGINE_DOUBAO_PROVIDER_ID,
    };

    fn online_request(provider_id: &str, mode: AsrMode) -> AsrTranscriptionRequest {
        AsrTranscriptionRequest {
            mode,
            language: "auto".into(),
            enable_itn: false,
            normalization_options: Default::default(),
            postprocess_options: Default::default(),
            hotwords: None,
            speaker_processing: None,
            engine_config: AsrEngineConfig::Online {
                ffmpeg_enabled: None,
                ffmpeg_path: None,
                provider: OnlineAsrProviderRequest {
                    provider_id: provider_id.into(),
                    profile_id: "test".into(),
                    config: serde_json::Value::Null,
                },
            },
        }
    }

    fn local_request() -> AsrTranscriptionRequest {
        AsrTranscriptionRequest::local_sherpa(
            AsrMode::Streaming,
            "model".into(),
            1,
            false,
            "auto".into(),
            None,
            None,
            5.0,
            "zipformer".into(),
            None,
            None,
            Default::default(),
            Default::default(),
            None,
            None,
        )
    }

    #[test]
    fn desktop_registry_selects_volcengine_streaming() {
        let adapter = ensure_adapter(&online_request(
            VOLCENGINE_DOUBAO_PROVIDER_ID,
            AsrMode::Streaming,
        ))
        .unwrap();
        assert_eq!(adapter.provider_id(), VOLCENGINE_DOUBAO_PROVIDER_ID);
    }

    #[test]
    fn desktop_registry_selects_groq_batch() {
        let adapter =
            ensure_adapter(&online_request(GROQ_WHISPER_PROVIDER_ID, AsrMode::Batch)).unwrap();
        assert_eq!(adapter.provider_id(), GROQ_WHISPER_PROVIDER_ID);
    }

    #[test]
    fn desktop_registry_selects_local_streaming() {
        let adapter = ensure_adapter(&local_request()).unwrap();
        assert_eq!(adapter.provider_id(), LOCAL_SHERPA_ONNX_PROVIDER_ID);
    }

    #[test]
    fn desktop_registry_rejects_batch_only_streaming() {
        let error = ensure_adapter(&online_request(
            GROQ_WHISPER_PROVIDER_ID,
            AsrMode::Streaming,
        ))
        .err()
        .expect("batch-only provider must not receive a streaming session");
        assert_eq!(error.code(), "STREAMING_NOT_SUPPORTED");
    }
}
