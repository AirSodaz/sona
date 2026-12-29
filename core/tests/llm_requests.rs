use serde_json::json;
use sona_core::domain::{BuiltinLlmProvider, LlmProvider};
use sona_core::llm::requests::{
    HistorySummaryPayload, LlmConfig, LlmRequestValidationError, PolishSegmentsRequest,
    SummarizeTranscriptRequest, TranscriptLlmJobRequest, TranscriptSummaryRecordPayload,
    TranslateSegmentsRequest, validate_llm_config, validate_llm_generate_request,
    validate_polish_segments_request, validate_summarize_transcript_request, validate_task_request,
    validate_translate_segments_request,
};
use sona_core::llm::tasks::{
    LlmProviderStrategy, LlmSegmentInput, LlmTaskType, SummaryTemplateConfig,
};
use sona_core::transcription::transcript::TranscriptSegment;

fn sample_config() -> LlmConfig {
    LlmConfig {
        provider: LlmProvider::Builtin(BuiltinLlmProvider::OpenAi),
        strategy: LlmProviderStrategy::OpenAiCompatible,
        base_url: "https://api.example.com/v1".to_string(),
        api_key: "test-key".to_string(),
        model: "test-model".to_string(),
        api_path: None,
        api_version: None,
        app_id: None,
        api_region: None,
        temperature: Some(0.2),
        reasoning_enabled: None,
        reasoning_level: None,
        timeout_seconds: Some(30),
    }
}

fn sample_transcript_segment() -> TranscriptSegment {
    TranscriptSegment {
        id: "segment-1".to_string(),
        text: "Hello world".to_string(),
        start: 0.0,
        end: 1.5,
        is_final: true,
        timing: None,
        tokens: None,
        timestamps: None,
        durations: None,
        translation: None,
        draft_translation: None,
        speaker: None,
        speaker_attribution: None,
    }
}

#[test]
fn llm_config_infers_strategy_from_legacy_provider_only_payload() {
    let config: LlmConfig = serde_json::from_value(json!({
        "provider": "gemini",
        "baseUrl": "https://generativelanguage.googleapis.com",
        "apiKey": "gemini-key",
        "model": "gemini-2.5-flash"
    }))
    .expect("legacy provider-only config should deserialize");

    assert_eq!(
        config.provider,
        LlmProvider::Builtin(BuiltinLlmProvider::Gemini)
    );
    assert_eq!(config.strategy, LlmProviderStrategy::Gemini);
}

#[test]
fn llm_config_accepts_custom_provider_with_explicit_strategy() {
    let config: LlmConfig = serde_json::from_value(json!({
        "provider": "custom-private-gateway",
        "strategy": "openai_responses",
        "baseUrl": "https://gateway.example.com",
        "apiKey": "gateway-key",
        "model": "gpt-4o",
        "apiPath": "/v1/responses"
    }))
    .expect("custom provider config should deserialize");

    assert_eq!(
        config.provider,
        LlmProvider::Custom("custom-private-gateway".to_string())
    );
    assert_eq!(config.strategy, LlmProviderStrategy::OpenAiResponses);
    assert_eq!(config.api_path.as_deref(), Some("/v1/responses"));
}
#[test]
fn llm_config_volcengine_strategy_resolution() {
    let config_default: LlmConfig = serde_json::from_value(json!({
        "provider": "volcengine",
        "baseUrl": "https://ark.cn-beijing.volces.com/api/v3",
        "apiKey": "test-key",
        "model": "doubao-pro"
    }))
    .expect("volcengine default config should deserialize");
    assert_eq!(
        config_default.provider,
        LlmProvider::Builtin(BuiltinLlmProvider::Volcengine)
    );
    assert_eq!(config_default.strategy, LlmProviderStrategy::Volcengine);

    let config_custom_path: LlmConfig = serde_json::from_value(json!({
        "provider": "volcengine",
        "strategy": "open_ai_compatible_custom_path",
        "baseUrl": "https://ark.cn-beijing.volces.com/api/v3",
        "apiKey": "test-key",
        "model": "doubao-pro"
    }))
    .expect("volcengine with explicit open_ai_compatible_custom_path should deserialize");
    assert_eq!(
        config_custom_path.strategy,
        LlmProviderStrategy::OpenAiCompatibleCustomPath
    );

    let config_custom_path_alias: LlmConfig = serde_json::from_value(json!({
        "provider": "volcengine",
        "strategy": "openai_compatible_custom_path",
        "baseUrl": "https://ark.cn-beijing.volces.com/api/v3",
        "apiKey": "test-key",
        "model": "doubao-pro"
    }))
    .expect("volcengine with explicit openai_compatible_custom_path should deserialize");
    assert_eq!(
        config_custom_path_alias.strategy,
        LlmProviderStrategy::OpenAiCompatibleCustomPath
    );
}

#[test]
fn llm_config_custom_openai_compatible_and_aliases() {
    for provider_name in [
        "custom-openai-compatible",
        "openai_compatible",
        "open_ai_compatible",
    ] {
        let config: LlmConfig = serde_json::from_value(json!({
            "provider": provider_name,
            "baseUrl": "https://custom.example.com/v1",
            "apiKey": "test-key",
            "model": "my-model"
        }))
        .unwrap_or_else(|e| panic!("provider {provider_name} should deserialize: {e}"));
        assert_eq!(
            config.provider,
            LlmProvider::Builtin(BuiltinLlmProvider::CustomOpenAiCompatible)
        );
        assert_eq!(config.strategy, LlmProviderStrategy::OpenAiCompatible);
    }

    for strategy_name in ["open_ai_compatible", "openai_compatible"] {
        let config: LlmConfig = serde_json::from_value(json!({
            "provider": "open_ai",
            "strategy": strategy_name,
            "baseUrl": "https://api.openai.com/v1",
            "apiKey": "test-key",
            "model": "gpt-4o"
        }))
        .unwrap_or_else(|e| panic!("strategy {strategy_name} should deserialize: {e}"));
        assert_eq!(config.strategy, LlmProviderStrategy::OpenAiCompatible);
    }
}

#[test]
fn llm_config_local_provider_and_aliases() {
    for provider_name in ["local", "llama_cpp", "local_model"] {
        let config: LlmConfig = serde_json::from_value(json!({
            "provider": provider_name,
            "baseUrl": "http://127.0.0.1:8080",
            "apiKey": "",
            "model": "qwen2.5"
        }))
        .unwrap_or_else(|e| panic!("provider {provider_name} should deserialize: {e}"));
        assert_eq!(
            config.provider,
            LlmProvider::Builtin(BuiltinLlmProvider::Local)
        );
        assert_eq!(config.strategy, LlmProviderStrategy::Local);
    }

    for strategy_name in ["local", "llama_cpp", "local_model"] {
        let config: LlmConfig = serde_json::from_value(json!({
            "provider": "open_ai",
            "strategy": strategy_name,
            "baseUrl": "http://127.0.0.1:8080",
            "apiKey": "",
            "model": "qwen2.5"
        }))
        .unwrap_or_else(|e| panic!("strategy {strategy_name} should deserialize: {e}"));
        assert_eq!(config.strategy, LlmProviderStrategy::Local);
    }
}

#[test]
fn llm_config_validation_rejects_empty_model_names() {
    let mut config = sample_config();
    config.model = "  ".to_string();

    let error = validate_llm_config(&config).unwrap_err();

    assert_eq!(
        error,
        LlmRequestValidationError {
            field: "model".to_string(),
            reason: "Model name cannot be empty".to_string(),
        }
    );
}

#[test]
fn llm_config_validation_leaves_api_host_policy_to_online_adapter() {
    for base_url in [
        "https://api.example.com/v1",
        "http://api.example.com/v1",
        "http://localhost:1234/v1",
        "http://127.0.0.1:11434",
        "http://[::1]:11434",
        "not a url",
    ] {
        let mut config = sample_config();
        config.base_url = base_url.to_string();

        validate_llm_config(&config).unwrap_or_else(|error| {
            panic!("{base_url} should be accepted but failed with {error}")
        });
    }
}

#[test]
fn task_request_validation_requires_a_task_id() {
    let error = validate_task_request("  ", &sample_config()).unwrap_err();

    assert_eq!(error.field, "task_id");
    assert_eq!(error.reason, "Task ID cannot be empty");
}

#[test]
fn generate_request_validation_requires_input_text() {
    let error = validate_llm_generate_request(&sona_core::llm::requests::LlmGenerateRequest {
        config: sample_config(),
        input: "  ".to_string(),
        source: None,
        project_id: None,
    })
    .unwrap_err();

    assert_eq!(error.field, "input");
    assert_eq!(error.reason, "Input cannot be empty");
}

#[test]
fn polish_request_validation_rejects_google_translate_strategy() {
    let mut config = sample_config();
    config.strategy = LlmProviderStrategy::GoogleTranslateFree;
    let request = PolishSegmentsRequest {
        task_id: "task-polish".to_string(),
        config,
        segments: vec![],
        chunk_size: None,
        context: None,
        keywords: None,
        mode: None,
    };

    let error = validate_polish_segments_request(&request).unwrap_err();

    assert_eq!(error.field, "strategy");
    assert_eq!(
        error.reason,
        "Google Translate does not support transcript polishing"
    );
}

#[test]
fn translate_request_validation_requires_target_language() {
    let request = TranslateSegmentsRequest {
        task_id: "task-translate".to_string(),
        config: sample_config(),
        segments: vec![],
        chunk_size: None,
        target_language: "  ".to_string(),
        target_language_name: None,
        source_language: None,
        context: None,
        keywords: None,
        post_process_replacements: None,
    };

    let error = validate_translate_segments_request(&request).unwrap_err();

    assert_eq!(error.field, "target_language");
    assert_eq!(error.reason, "Target language cannot be empty");
}

#[test]
fn summary_request_validation_rejects_google_translate_strategy() {
    let mut config = sample_config();
    config.strategy = LlmProviderStrategy::GoogleTranslate;
    let request = SummarizeTranscriptRequest {
        task_id: "task-summary".to_string(),
        config,
        template: SummaryTemplateConfig {
            id: "meeting".to_string(),
            name: "Meeting".to_string(),
            instructions: "Summarize decisions.".to_string(),
        },
        segments: vec![],
        chunk_char_budget: None,
    };

    let error = validate_summarize_transcript_request(&request).unwrap_err();

    assert_eq!(error.field, "strategy");
    assert_eq!(
        error.reason,
        "Google Translate does not support transcript summaries"
    );
}

#[test]
fn segment_request_contracts_keep_camel_case_transport_shape() {
    let polish = PolishSegmentsRequest {
        task_id: "task-polish".to_string(),
        config: sample_config(),
        segments: vec![LlmSegmentInput {
            id: "segment-1".to_string(),
            text: "hello".to_string(),
        }],
        chunk_size: Some(12),
        context: Some("meeting notes".to_string()),
        keywords: None,
        mode: Some(sona_core::llm::requests::PolishMode::Clean),
    };

    let value = serde_json::to_value(polish).expect("polish request should serialize");

    assert_eq!(value["taskId"], "task-polish");
    assert_eq!(value["chunkSize"], 12);
    assert_eq!(value["config"]["baseUrl"], "https://api.example.com/v1");
    assert!(value.get("task_id").is_none());
    assert!(value.get("chunk_size").is_none());

    let translate: TranslateSegmentsRequest = serde_json::from_value(json!({
        "taskId": "task-translate",
        "config": sample_config(),
        "segments": [{ "id": "segment-1", "text": "hello" }],
        "targetLanguage": "ja",
        "targetLanguageName": "Japanese"
    }))
    .expect("translate request should deserialize");

    assert_eq!(translate.task_id, "task-translate");
    assert_eq!(translate.target_language, "ja");
    assert_eq!(translate.target_language_name.as_deref(), Some("Japanese"));
}

#[test]
fn summary_request_contract_uses_core_summary_inputs() {
    let request: SummarizeTranscriptRequest = serde_json::from_value(json!({
        "taskId": "summary-task",
        "config": sample_config(),
        "template": {
            "id": "meeting",
            "name": "Meeting",
            "instructions": "Summarize decisions."
        },
        "segments": [{
            "id": "segment-1",
            "text": "The team approved the plan.",
            "start": 0.0,
            "end": 12.0,
            "isFinal": true
        }],
        "chunkCharBudget": 2400
    }))
    .expect("summary request should deserialize");

    assert_eq!(request.task_id, "summary-task");
    assert_eq!(request.template.id, "meeting");
    assert_eq!(request.segments[0].id, "segment-1");
    assert_eq!(request.chunk_char_budget, Some(2400));
}

#[test]
fn transcript_job_request_uses_core_transcript_segments() {
    let request = TranscriptLlmJobRequest {
        task_id: "job-1".to_string(),
        task_type: LlmTaskType::Translate,
        job_history_id: Some("history-1".to_string()),
        config: sample_config(),
        segments: vec![sample_transcript_segment()],
        target_language: Some("fr".to_string()),
        target_language_name: Some("French".to_string()),
        source_language: None,
        context: None,
        keywords: None,
        mode: None,
        template: Some(SummaryTemplateConfig {
            id: "meeting".to_string(),
            name: "Meeting".to_string(),
            instructions: "Summarize decisions.".to_string(),
        }),
        chunk_size: Some(8),
        chunk_char_budget: Some(2400),
        post_process_replacements: None,
        snapshot_label: None,
        project_id: None,
    };

    let value = serde_json::to_value(&request).expect("job request should serialize");
    let decoded: TranscriptLlmJobRequest =
        serde_json::from_value(value).expect("job request should deserialize");

    assert_eq!(decoded.task_id, "job-1");
    assert_eq!(decoded.task_type, LlmTaskType::Translate);
    assert_eq!(decoded.segments[0], sample_transcript_segment());
    assert_eq!(decoded.target_language_name.as_deref(), Some("French"));
}

#[test]
fn history_summary_payload_omits_absent_record() {
    let empty_payload = HistorySummaryPayload {
        active_template_id: "meeting".to_string(),
        record: None,
    };

    let value = serde_json::to_value(empty_payload).expect("summary payload should serialize");

    assert_eq!(value["activeTemplateId"], "meeting");
    assert!(value.get("record").is_none());

    let payload_with_record = HistorySummaryPayload {
        active_template_id: "meeting".to_string(),
        record: Some(TranscriptSummaryRecordPayload {
            template_id: "meeting".to_string(),
            content: "Final summary".to_string(),
            thought: None,
            generated_at: "2026-07-08T00:00:00Z".to_string(),
            source_fingerprint: "fingerprint".to_string(),
        }),
    };

    let value =
        serde_json::to_value(payload_with_record).expect("summary record payload should serialize");

    assert_eq!(value["record"]["templateId"], "meeting");
    assert_eq!(value["record"]["sourceFingerprint"], "fingerprint");
}

#[test]
fn transcript_job_request_sanitize_for_task() {
    let make_request = |task_type| TranscriptLlmJobRequest {
        task_id: "job-sanitize".to_string(),
        task_type,
        job_history_id: Some("hist-1".to_string()),
        config: sample_config(),
        segments: vec![sample_transcript_segment()],
        target_language: Some("es".to_string()),
        target_language_name: Some("Spanish".to_string()),
        source_language: Some("en".to_string()),
        context: Some("Meeting notes".to_string()),
        keywords: Some("AI, Rust".to_string()),
        mode: Some(sona_core::llm::tasks::PolishMode::Clean),
        template: Some(SummaryTemplateConfig {
            id: "meeting".to_string(),
            name: "Meeting".to_string(),
            instructions: "Summarize".to_string(),
        }),
        chunk_size: Some(10),
        chunk_char_budget: Some(2000),
        post_process_replacements: Some(vec![
            sona_core::transcription::postprocess::TranscriptTextReplacementRuleSet {
                enabled: true,
                ignore_case: false,
                rules: vec![
                    sona_core::transcription::postprocess::TranscriptTextReplacementRule {
                        from: "AI".to_string(),
                        to: "人工智能".to_string(),
                    },
                ],
            },
        ]),
        snapshot_label: Some("Clean Spoken".to_string()),
        project_id: None,
    };

    // Translate sanitization
    let mut translate_req = make_request(LlmTaskType::Translate);
    translate_req.sanitize_for_task();
    assert_eq!(translate_req.target_language.as_deref(), Some("es"));
    assert_eq!(
        translate_req.target_language_name.as_deref(),
        Some("Spanish")
    );
    assert_eq!(translate_req.source_language.as_deref(), Some("en"));
    assert!(translate_req.context.is_none());
    assert_eq!(translate_req.keywords.as_deref(), Some("AI, Rust"));
    assert!(translate_req.mode.is_none());
    assert!(translate_req.template.is_none());
    assert!(translate_req.chunk_size.is_none());
    assert!(translate_req.chunk_char_budget.is_none());
    assert!(translate_req.post_process_replacements.is_some());
    assert_eq!(
        translate_req.snapshot_label.as_deref(),
        Some("Clean Spoken")
    );

    // Polish sanitization
    let mut polish_req = make_request(LlmTaskType::Polish);
    polish_req.sanitize_for_task();
    assert!(polish_req.target_language.is_none());
    assert!(polish_req.target_language_name.is_none());
    assert_eq!(polish_req.source_language, None);
    assert_eq!(polish_req.context.as_deref(), Some("Meeting notes"));
    assert_eq!(polish_req.keywords.as_deref(), Some("AI, Rust"));
    assert_eq!(
        polish_req.mode,
        Some(sona_core::llm::tasks::PolishMode::Clean)
    );
    assert!(polish_req.template.is_none());
    assert!(polish_req.chunk_size.is_none());
    assert!(polish_req.chunk_char_budget.is_none());
    assert!(polish_req.post_process_replacements.is_none());
    assert_eq!(polish_req.snapshot_label.as_deref(), Some("Clean Spoken"));

    // Summary sanitization
    let mut summary_req = make_request(LlmTaskType::Summary);
    summary_req.sanitize_for_task();
    assert!(summary_req.target_language.is_none());
    assert!(summary_req.target_language_name.is_none());
    assert_eq!(summary_req.source_language, None);
    assert!(summary_req.context.is_none());
    assert!(summary_req.keywords.is_none());
    assert!(summary_req.mode.is_none());
    assert!(summary_req.post_process_replacements.is_none());
    assert!(summary_req.snapshot_label.is_none());
    assert_eq!(
        summary_req.template.as_ref().map(|t| t.id.as_str()),
        Some("meeting")
    );
    assert_eq!(summary_req.chunk_size, Some(10));
    assert_eq!(summary_req.chunk_char_budget, Some(2000));
}

#[test]
fn new_translation_only_strategies_reject_polish_and_summary() {
    for (provider, strategy) in [
        (BuiltinLlmProvider::Deepl, LlmProviderStrategy::Deepl),
        (
            BuiltinLlmProvider::MicrosoftTranslator,
            LlmProviderStrategy::MicrosoftTranslator,
        ),
        (
            BuiltinLlmProvider::LibreTranslate,
            LlmProviderStrategy::LibreTranslate,
        ),
        (BuiltinLlmProvider::Deeplx, LlmProviderStrategy::Deeplx),
        (
            BuiltinLlmProvider::BaiduTranslate,
            LlmProviderStrategy::BaiduTranslate,
        ),
        (
            BuiltinLlmProvider::YoudaoTranslate,
            LlmProviderStrategy::YoudaoTranslate,
        ),
    ] {
        assert!(strategy.is_translation_only());
        assert!(strategy.is_online_translation_api());
        let mut config = sample_config();
        config.provider = LlmProvider::Builtin(provider);
        config.strategy = strategy;

        let polish_err = validate_polish_segments_request(&PolishSegmentsRequest {
            task_id: "p-1".to_string(),
            config: config.clone(),
            segments: vec![LlmSegmentInput {
                id: "1".to_string(),
                text: "hello".to_string(),
            }],
            chunk_size: None,
            context: None,
            keywords: None,
            mode: None,
        })
        .unwrap_err();
        assert_eq!(polish_err.field, "strategy");
        assert!(
            polish_err
                .reason
                .contains("does not support transcript polishing")
        );

        let summary_err = validate_summarize_transcript_request(&SummarizeTranscriptRequest {
            task_id: "s-1".to_string(),
            config,
            template: SummaryTemplateConfig {
                id: "meeting".to_string(),
                name: "Meeting".to_string(),
                instructions: "Summarize".to_string(),
            },
            segments: Vec::new(),
            chunk_char_budget: None,
        })
        .unwrap_err();
        assert_eq!(summary_err.field, "strategy");
        assert!(
            summary_err
                .reason
                .contains("does not support transcript summaries")
        );
    }
}
