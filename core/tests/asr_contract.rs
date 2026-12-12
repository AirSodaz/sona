use sona_core::ports::asr::{
    AsrEngine, AsrEngineConfig, AsrMode, AsrTranscriptionRequest, BatchSegmentationMode,
    GROQ_WHISPER_PROVIDER_ID, LOCAL_SHERPA_ONNX_PROVIDER_ID, LocalAsrEngine,
    MISTRAL_VOXTRAL_PROVIDER_ID, OnlineAsrProviderRequest, VOLCENGINE_DOUBAO_PROVIDER_ID,
    find_online_asr_provider, online_asr_providers,
};

#[test]
fn local_asr_engine_wire_names_are_stable() {
    assert_eq!(
        serde_json::to_string(&LocalAsrEngine::SherpaOnnx).unwrap(),
        "\"sherpa-onnx\""
    );
    assert_eq!(
        serde_json::to_string(&LocalAsrEngine::LlamaCpp).unwrap(),
        "\"llama-cpp\""
    );
    assert_eq!(LocalAsrEngine::default(), LocalAsrEngine::SherpaOnnx);
}

#[test]
fn local_engine_defaults_to_sherpa_for_legacy_requests() {
    let request: AsrTranscriptionRequest = serde_json::from_value(serde_json::json!({
        "mode": "batch",
        "language": "auto",
        "enableItn": false,
        "normalizationOptions": { "enableTimeline": false },
        "postprocessOptions": { "textReplacementSets": [], "dropFinalDotSegments": false },
        "hotwords": null,
        "speakerProcessing": null,
        "engine": "local-sherpa",
        "modelPath": "models/legacy",
        "numThreads": 4,
        "vadBuffer": 5.0,
        "modelType": "sensevoice"
    }))
    .unwrap();

    assert!(matches!(
        request.engine_config,
        AsrEngineConfig::Local {
            local_engine: LocalAsrEngine::SherpaOnnx,
            ..
        }
    ));
}
#[test]
fn local_engine_serializes_neutral_tag_and_accepts_legacy_alias() {
    let request = AsrTranscriptionRequest::local_sherpa(
        AsrMode::Batch,
        "models/legacy".to_string(),
        4,
        false,
        "auto".to_string(),
        None,
        None,
        5.0,
        "sensevoice".to_string(),
        None,
        None,
        TranscriptNormalizationOptions {
            enable_timeline: false,
        },
        TranscriptPostprocessOptions::default(),
        None,
        None,
    );

    let json = serde_json::to_value(&request).unwrap();
    assert_eq!(json["engine"], "local");
    let decoded: AsrTranscriptionRequest = serde_json::from_value(json).unwrap();
    assert_eq!(decoded.engine(), AsrEngine::Local);

    // The legacy wire tag keeps deserializing until the alias is retired.
    let mut legacy = serde_json::to_value(&request).unwrap();
    legacy["engine"] = serde_json::json!("local-sherpa");
    let decoded_legacy: AsrTranscriptionRequest = serde_json::from_value(legacy).unwrap();
    assert_eq!(decoded_legacy.engine(), AsrEngine::Local);
}

use sona_core::transcription::postprocess::{
    TranscriptNormalizationOptions, TranscriptPostprocessOptions,
};

#[test]
fn local_sherpa_request_builder_preserves_shared_contract_fields() {
    let request = AsrTranscriptionRequest::local_sherpa(
        AsrMode::Batch,
        "/models/sherpa".to_string(),
        8,
        true,
        "ja".to_string(),
        Some("punct".to_string()),
        Some("vad".to_string()),
        3.5,
        "whisper".to_string(),
        Some(sona_core::models::config::ModelFileConfig::default()),
        Some("hotwords".to_string()),
        TranscriptNormalizationOptions {
            enable_timeline: true,
        },
        TranscriptPostprocessOptions::default(),
        None,
        Some("cuda".to_string()),
    );

    assert_eq!(request.engine(), AsrEngine::Local);
    assert_eq!(request.mode, AsrMode::Batch);
    assert_eq!(request.language, "ja");
    assert!(request.enable_itn);
    assert_eq!(request.hotwords.as_deref(), Some("hotwords"));
    assert!(matches!(
        request.engine_config,
        AsrEngineConfig::Local {
            ref model_path,
            num_threads,
            ref punctuation_model,
            ref vad_model,
            vad_buffer,
            batch_segmentation_mode,
            ref model_type,
            ref file_config,
            ref gpu_acceleration,
            ..
        } if model_path == "/models/sherpa"
            && num_threads == 8
            && punctuation_model.as_deref() == Some("punct")
            && vad_model.as_deref() == Some("vad")
            && (vad_buffer - 3.5).abs() < f32::EPSILON
            && batch_segmentation_mode == BatchSegmentationMode::Vad
            && model_type == "whisper"
            && file_config.as_ref().is_some()
            && gpu_acceleration.as_deref() == Some("cuda")
    ));
}

#[test]
fn online_asr_request_roundtrips_through_json() {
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
                config: serde_json::json!({"apiKey": "secret"}),
            },
        },
    };

    let json = serde_json::to_value(&request).unwrap();
    assert_eq!(json["engine"], "online");
    assert_eq!(json["mode"], "streaming");
    assert_eq!(json["onlineProvider"]["providerId"], "volcengine");

    let decoded: AsrTranscriptionRequest = serde_json::from_value(json).unwrap();
    assert_eq!(decoded.engine(), AsrEngine::Online);
    assert_eq!(decoded.language, "auto");
}

#[test]
fn online_asr_provider_manifest_is_owned_by_core_contract() {
    let providers = online_asr_providers();

    assert!(
        providers
            .iter()
            .any(|provider| provider.id == VOLCENGINE_DOUBAO_PROVIDER_ID)
    );
    assert!(
        providers
            .iter()
            .any(|provider| provider.id == GROQ_WHISPER_PROVIDER_ID)
    );
    assert!(
        providers
            .iter()
            .any(|provider| provider.id == MISTRAL_VOXTRAL_PROVIDER_ID)
    );

    let volcengine = find_online_asr_provider(VOLCENGINE_DOUBAO_PROVIDER_ID).unwrap();
    assert_eq!(volcengine.profile_id, "volcengine-doubao-default");
    assert_eq!(
        volcengine
            .defaults
            .get("batchEndpoint")
            .and_then(serde_json::Value::as_str),
        Some("https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash")
    );
    assert!(volcengine.batch.local_file_mode.supported);
    assert_eq!(
        volcengine.default_api_key_env(),
        Some("SONA_VOLCENGINE_ASR_API_KEY")
    );

    for provider in providers {
        assert!(
            provider.default_api_key_env().is_some(),
            "every provider in manifest should have default apiKeyEnv"
        );
    }

    let ids: Vec<_> = sona_core::ports::asr::online_asr_provider_ids().collect();
    assert!(ids.contains(&VOLCENGINE_DOUBAO_PROVIDER_ID));
    assert!(ids.contains(&GROQ_WHISPER_PROVIDER_ID));
    assert!(ids.contains(&MISTRAL_VOXTRAL_PROVIDER_ID));
}

#[test]
fn asr_request_provider_id_is_derived_from_core_engine_config() {
    let local = AsrTranscriptionRequest::local_sherpa(
        AsrMode::Batch,
        "/models/sherpa".to_string(),
        4,
        false,
        "auto".to_string(),
        None,
        None,
        5.0,
        "whisper".to_string(),
        None,
        None,
        TranscriptNormalizationOptions::default(),
        TranscriptPostprocessOptions::default(),
        None,
        None,
    );
    let online = AsrTranscriptionRequest {
        mode: AsrMode::Batch,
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
                provider_id: GROQ_WHISPER_PROVIDER_ID.to_string(),
                profile_id: "groq-whisper-default".to_string(),
                config: serde_json::json!({}),
            },
        },
    };

    assert_eq!(local.provider_id(), LOCAL_SHERPA_ONNX_PROVIDER_ID);
    assert_eq!(online.provider_id(), GROQ_WHISPER_PROVIDER_ID);
}
