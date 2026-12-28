use super::commands::{complete_llm_with_port, list_llm_models_command};
use super::network::LlmApiUrl;
use super::*;
use async_trait::async_trait;
use reqwest::{StatusCode, header::RETRY_AFTER};
use serde_json::json;
use sona_core::llm::jobs::{
    compute_summary_source_fingerprint, merge_polished_items_into_segments,
    merge_translated_items_into_segments,
};
use sona_core::llm::provider_protocol::StandardLlmResponse;
use sona_core::llm::runtime::{LlmCompletionOptions, LlmCompletionRequest, LlmResponseFormat};
use sona_core::llm::usage::TokenUsage;
use sona_core::ports::llm::{
    LlmCompletionPort, LlmModelDiscoveryPort, LlmModelMetadataPort, LlmPortError, LlmPortErrorKind,
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

fn sample_segments() -> Vec<LlmSegmentInput> {
    vec![
        LlmSegmentInput {
            id: "1".to_string(),
            text: "hello".to_string(),
        },
        LlmSegmentInput {
            id: "2".to_string(),
            text: "world".to_string(),
        },
        LlmSegmentInput {
            id: "3".to_string(),
            text: "again".to_string(),
        },
    ]
}

fn sample_summary_segments() -> Vec<SummarySegmentInput> {
    vec![
        SummarySegmentInput {
            id: "1".to_string(),
            text: "Opening discussion about the roadmap.".to_string(),
            start: 0.0,
            end: 12.0,
            is_final: true,
        },
        SummarySegmentInput {
            id: "2".to_string(),
            text: "The team agreed to ship the beta next month.".to_string(),
            start: 12.0,
            end: 26.0,
            is_final: true,
        },
        SummarySegmentInput {
            id: "3".to_string(),
            text: "Alice will prepare the onboarding checklist.".to_string(),
            start: 26.0,
            end: 39.0,
            is_final: true,
        },
    ]
}

fn sample_summary_template(id: &str, name: &str, instructions: &str) -> SummaryTemplateConfig {
    SummaryTemplateConfig {
        id: id.to_string(),
        name: name.to_string(),
        instructions: instructions.to_string(),
    }
}

fn sample_transcript_segment(id: &str, text: &str) -> crate::integrations::asr::TranscriptSegment {
    crate::integrations::asr::TranscriptSegment {
        id: id.to_string(),
        text: text.to_string(),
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
    }
}

fn sample_llm_config(base_url: &str) -> LlmConfig {
    LlmConfig {
        timeout_seconds: None,
        provider: sona_core::domain::LlmProvider::Builtin(
            sona_core::domain::BuiltinLlmProvider::OpenAi,
        ),
        strategy: LlmProviderStrategy::OpenAiCompatible,
        base_url: base_url.to_string(),
        api_key: "test-key".to_string(),
        model: "test-model".to_string(),
        api_path: None,
        api_version: None,
        app_id: None,
        api_region: None,
        temperature: None,
        reasoning_enabled: None,
        reasoning_level: None,
    }
}

#[derive(Clone)]
struct FakeRuntimePort;

#[async_trait]
impl LlmCompletionPort for FakeRuntimePort {
    async fn complete(
        &self,
        _request: LlmCompletionRequest,
    ) -> Result<StandardLlmResponse, LlmPortError> {
        Ok(StandardLlmResponse {
            text: r#"{"answer":42}"#.to_string(),
            thought: None,
            usage: Some(TokenUsage {
                prompt_tokens: 8,
                completion_tokens: 2,
                total_tokens: 10,
                cached_input_tokens: 4,
                ..TokenUsage::default()
            }),
        })
    }
}

#[async_trait]
impl LlmModelMetadataPort for FakeRuntimePort {
    async fn describe_model(
        &self,
        config: &LlmConfig,
    ) -> Result<Option<LlmModelSummary>, LlmPortError> {
        Ok(Some(LlmModelSummary {
            model: config.model.clone(),
            supports_structured_output: Some(true),
            ..LlmModelSummary::default()
        }))
    }
}

#[tokio::test]
async fn typed_completion_keeps_json_usage_and_execution_metadata() {
    let response = complete_llm_with_port(
        LlmCompletionRequest {
            config: sample_llm_config("https://api.example.com"),
            system_prompt: None,
            input: "answer".to_string(),
            options: LlmCompletionOptions {
                response_format: LlmResponseFormat::JsonObject,
                ..LlmCompletionOptions::default()
            },
            source: Some(LlmGenerateSource::Generic),
        },
        FakeRuntimePort,
    )
    .await
    .unwrap();

    assert_eq!(response.json, Some(json!({"answer": 42})));
    assert_eq!(response.usage.unwrap().cached_input_tokens, 4);
    assert_eq!(response.execution.attempts, 1);
}

#[tokio::test]
async fn list_llm_models_rejects_remote_http_before_requesting_models() {
    let error = list_llm_models_command(LlmModelsRequest {
        provider: sona_core::domain::LlmProvider::Builtin(
            sona_core::domain::BuiltinLlmProvider::OpenAi,
        ),
        strategy: Some(LlmProviderStrategy::OpenAiCompatible),
        base_url: "http://api.example.com/v1".to_string(),
        api_key: "test-key".to_string(),
    })
    .await
    .unwrap_err();

    assert_eq!(
        error,
        "LLM API host must use https:// unless it points to a local or LAN address."
    );
}

#[test]
fn transcript_job_translation_merge_preserves_existing_segment_fields() {
    let mut first = sample_transcript_segment("1", "hello");
    first.speaker = Some(sona_core::transcription::transcript::SpeakerTag {
        id: "speaker-a".to_string(),
        label: "Alice".to_string(),
        kind: "identified".to_string(),
        score: Some(0.91),
    });
    let second = sample_transcript_segment("2", "world");

    let merged = merge_translated_items_into_segments(
        vec![first.clone(), second.clone()],
        &[TranslatedSegment {
            id: "1".to_string(),
            translation: "你好".to_string(),
        }],
    );

    assert_eq!(merged[0].text, "hello");
    assert_eq!(merged[0].translation.as_deref(), Some("你好"));
    assert_eq!(merged[0].speaker, first.speaker);
    assert_eq!(merged[1], second);
}

#[test]
fn transcript_job_polish_merge_only_rewrites_text() {
    let mut segment = sample_transcript_segment("1", "hello");
    segment.translation = Some("你好".to_string());

    let merged = merge_polished_items_into_segments(
        vec![segment.clone()],
        &[PolishedSegment {
            id: "1".to_string(),
            text: "Hello.".to_string(),
        }],
    );

    assert_eq!(merged[0].text, "Hello.");
    assert_eq!(merged[0].translation, segment.translation);
    assert_eq!(merged[0].start, segment.start);
    assert_eq!(merged[0].end, segment.end);
}

#[test]
fn transcript_job_summary_fingerprint_matches_frontend_contract() {
    let mut segment = sample_transcript_segment("1", "Hello");
    segment.speaker = Some(sona_core::transcription::transcript::SpeakerTag {
        id: "speaker-a".to_string(),
        label: "Alice".to_string(),
        kind: "identified".to_string(),
        score: Some(0.91),
    });
    segment.translation = Some("Bonjour".to_string());

    assert_eq!(
        compute_summary_source_fingerprint(&[segment]),
        "1:Hello:0:1:true:speaker-a:Alice:identified"
    );
}

#[test]
fn strategy_model_listing_support() {
    assert!(strategy_supports_model_listing(
        LlmProviderStrategy::Anthropic
    ));
    assert!(!strategy_supports_model_listing(
        LlmProviderStrategy::AzureOpenAi
    ));
    assert!(!strategy_supports_model_listing(
        LlmProviderStrategy::OpenAiCompatibleCustomPath
    ));
    assert!(strategy_supports_model_listing(
        LlmProviderStrategy::OpenAiCompatible
    ));
}

#[test]
fn llm_config_accepts_custom_provider_with_strategy() {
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
}

#[test]
fn provider_strategy_uses_legacy_provider_when_strategy_is_missing() {
    let config: LlmConfig = serde_json::from_value(json!({
        "provider": "gemini",
        "baseUrl": "https://generativelanguage.googleapis.com",
        "apiKey": "gemini-key",
        "model": "gemini-2.5-flash"
    }))
    .expect("legacy provider-only config should deserialize");

    assert_eq!(
        config.provider,
        LlmProvider::Builtin(sona_core::domain::BuiltinLlmProvider::Gemini)
    );
    assert_eq!(config.strategy, LlmProviderStrategy::Gemini);
}

#[test]
fn join_url_trims_duplicate_slashes() {
    assert_eq!(
        join_url("https://api.openai.com/", "/v1/responses"),
        "https://api.openai.com/v1/responses"
    );
    assert_eq!(
        join_url(
            "https://ark.cn-beijing.volces.com",
            "api/v3/chat/completions"
        ),
        "https://ark.cn-beijing.volces.com/api/v3/chat/completions"
    );
}

#[test]
fn clean_json_response_removes_markdown_fences() {
    assert_eq!(
        clean_json_response("```json\n[{\"id\":\"1\",\"text\":\"Hello\"}]\n```"),
        "[{\"id\":\"1\",\"text\":\"Hello\"}]"
    );
}

#[test]
fn parse_polish_chunk_rejects_length_mismatch() {
    let err = parse_polish_chunk(r#"[{"id":"1","text":"Hello"}]"#, &sample_segments()[..2], 1)
        .expect_err("length mismatch should fail");

    assert!(err.to_string().contains("polish chunk 1 failed"));
    assert!(
        err.to_string()
            .contains("expected 2 objects but received 1")
    );
}

#[test]
fn parse_translate_chunk_rejects_id_order_mismatch() {
    let err = parse_translate_chunk(
        r#"[{"id":"2","translation":"B"},{"id":"1","translation":"A"}]"#,
        &sample_segments()[..2],
        2,
    )
    .expect_err("id order mismatch should fail");

    assert!(err.to_string().contains("translate chunk 2 failed"));
    assert!(err.to_string().contains("expected id '1'"));
}

#[test]
fn build_polish_prompt_contains_context_and_keywords() {
    let prompt = build_polish_prompt(
        &sample_segments()[..2],
        Some("combined context"),
        Some("keyword-a, keyword-b"),
    );

    assert!(prompt.contains("[User Context]"));
    assert!(prompt.contains("combined context"));
    assert!(prompt.contains("[User Keywords]"));
    assert!(prompt.contains("keyword-a, keyword-b"));
}

#[test]
fn build_translate_prompt_contains_language_name() {
    let prompt =
        build_translate_prompt(&sample_segments()[..2], "zh", Some("Chinese (Simplified)"));

    assert!(prompt.contains("Chinese (Simplified)"));
    assert!(prompt.contains("replace 'text' with 'translation'"));
}

#[test]
fn build_summary_chunk_prompt_requires_same_language_and_structure() {
    let template = sample_summary_template(
        "meeting",
        "Meeting",
        "1. Meeting overview.\n2. Decisions made.\n3. Action items with owners when the transcript names them.",
    );
    let prompt = build_summary_chunk_prompt(&template, &sample_summary_segments()[..2], 1, 2);

    assert!(prompt.contains("Use the same language as the transcript."));
    assert!(prompt.contains("Meeting overview."));
    assert!(prompt.contains("Action items with owners"));
}

#[test]
fn build_summary_finalize_prompt_requires_same_language_and_structure() {
    let template = sample_summary_template(
        "lecture",
        "Lecture",
        "1. Lecture overview.\n2. Core concepts or arguments.\n3. Important examples, evidence, or explanations.",
    );
    let prompt = build_summary_finalize_prompt(
        &template,
        &["Chunk 1 summary".to_string(), "Chunk 2 summary".to_string()],
    );

    assert!(prompt.contains("Use the same language as the transcript."));
    assert!(prompt.contains("Core concepts or arguments."));
    assert!(prompt.contains("[Chunk 1]"));
}

#[test]
fn split_summary_segments_uses_char_budget() {
    let chunks = split_summary_segments(&sample_summary_segments(), 70);

    assert_eq!(chunks.len(), 3);
    assert_eq!(chunks[0][0].id, "1");
    assert_eq!(chunks[1][0].id, "2");
    assert_eq!(chunks[2][0].id, "3");
}

#[test]
fn parse_google_translate_free_retry_after_clamps_seconds() {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(RETRY_AFTER, reqwest::header::HeaderValue::from_static("9"));

    assert_eq!(
        parse_google_translate_free_retry_after(&headers),
        Some(Duration::from_secs(9))
    );

    headers.insert(RETRY_AFTER, reqwest::header::HeaderValue::from_static("30"));
    assert_eq!(
        parse_google_translate_free_retry_after(&headers),
        Some(Duration::from_secs(15))
    );
}

#[test]
fn plan_segment_task_chunks_uses_dynamic_prompt_budget() {
    let segments = vec![
        LlmSegmentInput {
            id: "1".to_string(),
            text: "AAAAAA".to_string(),
        },
        LlmSegmentInput {
            id: "2".to_string(),
            text: "BBBBBB".to_string(),
        },
        LlmSegmentInput {
            id: "3".to_string(),
            text: "CCCCCC".to_string(),
        },
    ];
    let mut build_prompt = |chunk: &[LlmSegmentInput]| {
        chunk
            .iter()
            .map(|segment| segment.text.as_str())
            .collect::<Vec<_>>()
            .join("|")
    };

    let planned = plan_segment_task_chunks(
        "task-dynamic-1",
        LlmTaskType::Polish,
        &segments,
        None,
        19,
        &mut build_prompt,
    );

    assert_eq!(
        planned
            .iter()
            .map(|chunk| (chunk.start, chunk.end))
            .collect::<Vec<_>>(),
        vec![(0, 2), (2, 3)]
    );
    assert_eq!(planned[0].prompt, "AAAAAA|BBBBBB");
    assert_eq!(planned[1].prompt, "CCCCCC");
}

#[test]
fn plan_segment_task_chunks_context_and_keywords_reduce_capacity() {
    let segments = sample_segments();
    let context = "Project roadmap context. ".repeat(3);
    let keywords = "Sona, roadmap, launch. ".repeat(3);
    let without_context_two = prompt_char_count(&build_polish_prompt(&segments[..2], None, None));
    let with_context_one = prompt_char_count(&build_polish_prompt(
        &segments[..1],
        Some(&context),
        Some(&keywords),
    ));
    let with_context_two = prompt_char_count(&build_polish_prompt(
        &segments[..2],
        Some(&context),
        Some(&keywords),
    ));
    let budget = with_context_one.max(without_context_two);

    assert!(budget < with_context_two);

    let without_context = plan_segment_task_chunks(
        "task-dynamic-2",
        LlmTaskType::Polish,
        &segments,
        None,
        budget,
        &mut |chunk| build_polish_prompt(chunk, None, None),
    );
    let with_context = plan_segment_task_chunks(
        "task-dynamic-3",
        LlmTaskType::Polish,
        &segments,
        None,
        budget,
        &mut |chunk| build_polish_prompt(chunk, Some(&context), Some(&keywords)),
    );

    assert!(without_context[0].end - without_context[0].start >= 2);
    assert_eq!(with_context[0].end - with_context[0].start, 1);
}

#[test]
fn summary_provider_rejects_google_translate() {
    let err = validate_summary_strategy(LlmProviderStrategy::GoogleTranslate)
        .expect_err("google translate should be rejected");

    assert!(
        err.to_string()
            .contains("does not support transcript summaries")
    );
}

#[test]
fn chunk_payload_serializes_with_camel_case() {
    let payload = LlmTaskChunkPayload {
        task_id: "task-1".to_string(),
        task_type: LlmTaskType::Polish,
        chunk_index: 1,
        total_chunks: 2,
        items: vec![PolishedSegment {
            id: "1".to_string(),
            text: "Hello".to_string(),
        }],
    };

    let json = serde_json::to_value(payload).expect("payload should serialize");

    assert_eq!(json["taskId"], "task-1");
    assert_eq!(json["taskType"], "polish");
    assert_eq!(json["chunkIndex"], 1);
    assert_eq!(json["totalChunks"], 2);
    assert_eq!(json["items"][0]["id"], "1");
    assert_eq!(json["items"][0]["text"], "Hello");
}

#[test]
fn text_payload_serializes_with_camel_case() {
    let payload = LlmTaskTextPayload {
        task_id: "summary-task-1".to_string(),
        task_type: LlmTaskType::Summary,
        text: "Hello world".to_string(),
        delta: "world".to_string(),
        reset: false,
        is_thought: false,
    };

    let json = serde_json::to_value(payload).expect("payload should serialize");

    assert_eq!(json["taskId"], "summary-task-1");
    assert_eq!(json["taskType"], "summary");
    assert_eq!(json["text"], "Hello world");
    assert_eq!(json["delta"], "world");
    assert_eq!(json["reset"], false);
    assert_eq!(json["isThought"], false);
}

#[test]
fn parse_polish_chunk_accepts_ndjson() {
    let segments = sample_segments();
    let response = concat!(
        "{\"id\":\"1\",\"text\":\"Hello\"}\n",
        "{\"id\":\"2\",\"text\":\"World\"}\n"
    );

    let parsed = parse_polish_chunk(response, &segments[..2], 1).expect("ndjson should parse");

    assert_eq!(
        parsed,
        vec![
            PolishedSegment {
                id: "1".to_string(),
                text: "Hello".to_string(),
            },
            PolishedSegment {
                id: "2".to_string(),
                text: "World".to_string(),
            },
        ]
    );
}

#[tokio::test]
async fn run_google_translate_free_requests_in_order_limits_concurrency() {
    let active = Arc::new(AtomicUsize::new(0));
    let max_seen = Arc::new(AtomicUsize::new(0));

    let translations = run_google_translate_free_requests_in_order(
        vec![
            "one".to_string(),
            "two".to_string(),
            "three".to_string(),
            "four".to_string(),
        ],
        2,
        {
            let active = active.clone();
            let max_seen = max_seen.clone();
            move |index, text| {
                let active = active.clone();
                let max_seen = max_seen.clone();
                async move {
                    let current = active.fetch_add(1, Ordering::SeqCst) + 1;
                    max_seen.fetch_max(current, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(25)).await;
                    active.fetch_sub(1, Ordering::SeqCst);
                    Ok((index, text.to_uppercase()))
                }
            }
        },
    )
    .await
    .expect("concurrency-limited run should succeed");

    assert_eq!(
        translations,
        vec![
            "ONE".to_string(),
            "TWO".to_string(),
            "THREE".to_string(),
            "FOUR".to_string(),
        ]
    );
    assert!(max_seen.load(Ordering::SeqCst) <= 2);
}

#[tokio::test]
async fn execute_google_translate_free_request_retries_429_then_succeeds() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let delays = Arc::new(Mutex::new(Vec::new()));

    let result = execute_google_translate_free_request(
        7,
        "hello".to_string(),
        "ja".to_string(),
        {
            let attempts = attempts.clone();
            move |_text, _target| {
                let attempts = attempts.clone();
                async move {
                    let attempt = attempts.fetch_add(1, Ordering::SeqCst) + 1;
                    if attempt <= 2 {
                        Err(GoogleTranslateFreeAttemptError::HttpStatus {
                            status: StatusCode::TOO_MANY_REQUESTS,
                            retry_after: None,
                        })
                    } else {
                        Ok("\u{3053}\u{3093}\u{306b}\u{3061}\u{306f}".to_string())
                    }
                }
            }
        },
        {
            let delays = delays.clone();
            move |delay| {
                let delays = delays.clone();
                async move {
                    delays.lock().unwrap().push(delay);
                }
            }
        },
    )
    .await
    .expect("request should succeed after retries");

    assert_eq!(
        result,
        (7, "\u{3053}\u{3093}\u{306b}\u{3061}\u{306f}".to_string())
    );
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
    let recorded = delays.lock().unwrap();
    assert_eq!(recorded.len(), 2);
    assert!(recorded[0] <= Duration::from_millis(800));
    assert!(recorded[1] <= Duration::from_millis(1600));
}

#[tokio::test]
async fn execute_google_translate_free_request_prefers_retry_after_and_clamps() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let delays = Arc::new(Mutex::new(Vec::new()));

    let result = execute_google_translate_free_request(
        1,
        "hello".to_string(),
        "fr".to_string(),
        {
            let attempts = attempts.clone();
            move |_text, _target| {
                let attempts = attempts.clone();
                async move {
                    let attempt = attempts.fetch_add(1, Ordering::SeqCst) + 1;
                    if attempt == 1 {
                        Err(GoogleTranslateFreeAttemptError::HttpStatus {
                            status: StatusCode::TOO_MANY_REQUESTS,
                            retry_after: Some(Duration::from_secs(30)),
                        })
                    } else {
                        Ok("bonjour".to_string())
                    }
                }
            }
        },
        {
            let delays = delays.clone();
            move |delay| {
                let delays = delays.clone();
                async move {
                    delays.lock().unwrap().push(delay);
                }
            }
        },
    )
    .await
    .expect("request should succeed after honoring retry-after");

    assert_eq!(result, (1, "bonjour".to_string()));
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    let recorded = delays.lock().unwrap();
    assert_eq!(recorded.len(), 1);
    assert!(
        recorded[0] >= Duration::from_secs(15) && recorded[0] <= Duration::from_millis(15_250),
        "expected Retry-After clamped to 15s + <=250ms stagger, got {:?}",
        recorded[0]
    );
}

#[tokio::test]
async fn execute_google_translate_free_request_retries_5xx_and_network_but_not_403() {
    let server_attempts = Arc::new(AtomicUsize::new(0));
    let server_res = execute_google_translate_free_request(
        2,
        "hello".to_string(),
        "de".to_string(),
        {
            let attempts = server_attempts.clone();
            move |_text, _target| {
                let attempts = attempts.clone();
                async move {
                    let attempt = attempts.fetch_add(1, Ordering::SeqCst) + 1;
                    if attempt == 1 {
                        Err(GoogleTranslateFreeAttemptError::HttpStatus {
                            status: StatusCode::INTERNAL_SERVER_ERROR,
                            retry_after: None,
                        })
                    } else if attempt == 2 {
                        Err(GoogleTranslateFreeAttemptError::Port(LlmPortError::new(
                            LlmPortErrorKind::Network,
                            "error sending request",
                        )))
                    } else {
                        Ok("hallo".to_string())
                    }
                }
            }
        },
        |_delay| async {},
    )
    .await
    .expect("5xx and transient network error should retry and succeed");
    assert_eq!(server_res, (2, "hallo".to_string()));
    assert_eq!(server_attempts.load(Ordering::SeqCst), 3);

    let forbidden_attempts = Arc::new(AtomicUsize::new(0));
    let slept = Arc::new(AtomicUsize::new(0));
    let err = execute_google_translate_free_request(
        3,
        "hello".to_string(),
        "de".to_string(),
        {
            let attempts = forbidden_attempts.clone();
            move |_text, _target| {
                let attempts = attempts.clone();
                async move {
                    attempts.fetch_add(1, Ordering::SeqCst);
                    Err(GoogleTranslateFreeAttemptError::HttpStatus {
                        status: StatusCode::FORBIDDEN,
                        retry_after: None,
                    })
                }
            }
        },
        {
            let slept = slept.clone();
            move |_delay| {
                let slept = slept.clone();
                async move {
                    slept.fetch_add(1, Ordering::SeqCst);
                }
            }
        },
    )
    .await
    .expect_err("403 should fail immediately without retry");

    assert_eq!(forbidden_attempts.load(Ordering::SeqCst), 1);
    assert_eq!(slept.load(Ordering::SeqCst), 0);
    assert_eq!(err.kind, LlmPortErrorKind::Permission);
    assert!(err.message.contains("403 Forbidden"));
    assert!(err.message.contains("after 1 attempt"));
}

#[tokio::test]
async fn run_google_translate_free_requests_in_order_fails_chunk_when_retries_exhaust() {
    let err = run_google_translate_free_requests_in_order(
        vec!["first".to_string(), "second".to_string()],
        2,
        move |index, text| async move {
            if index == 0 {
                execute_google_translate_free_request(
                    index,
                    text,
                    "es".to_string(),
                    |_text, _target| async {
                        Err(GoogleTranslateFreeAttemptError::HttpStatus {
                            status: StatusCode::TOO_MANY_REQUESTS,
                            retry_after: None,
                        })
                    },
                    |_delay| async {},
                )
                .await
            } else {
                Ok((index, text))
            }
        },
    )
    .await
    .expect_err("chunk should fail when a request exhausts retries");

    assert_eq!(err.kind, LlmPortErrorKind::RateLimited);
    assert!(err.message.contains("429 Too Many Requests"));
    assert!(err.message.contains("after 5 attempts"));
}

#[test]
fn llm_api_url_client_builds_for_https_and_local_or_lan_with_various_timeouts() {
    let cases = [
        ("https://api.example.com/v1", None),
        ("https://api.example.com/v1", Some(30)),
        ("http://localhost:1234/v1", Some(60)),
        ("http://127.0.0.1:11434", None),
        ("http://192.168.1.100:11434", None),
        ("http://ollama.local:11434", Some(30)),
    ];

    for (base_url, timeout_seconds) in cases {
        let url = LlmApiUrl::parse(base_url).unwrap_or_else(|_| panic!("{base_url} should parse"));

        // Two calls share a cache key; the second hits the cached clone. Both
        // must succeed for the construction + cache path to hold.
        assert!(url.client(timeout_seconds).is_ok());
        assert!(url.client(timeout_seconds).is_ok());
    }
}

#[tokio::test]
async fn desktop_llm_adapter_recognizes_local_config_and_lists_models() {
    let empty_adapter = DesktopLlmAdapter::new(None, None);

    let local_config = LlmConfig {
        provider: sona_core::domain::LlmProvider::Builtin(
            sona_core::domain::BuiltinLlmProvider::Local,
        ),
        strategy: sona_core::llm::tasks::LlmProviderStrategy::Local,
        base_url: "".to_string(),
        api_key: "".to_string(),
        model: "Qwen/Qwen3.5-4B".to_string(),
        api_path: None,
        api_version: None,
        app_id: None,
        api_region: None,
        temperature: Some(0.7),
        reasoning_enabled: None,
        reasoning_level: None,
        timeout_seconds: None,
    };

    assert!(DesktopLlmAdapter::is_local_config(&local_config));

    // When no models are downloaded, local models list must be empty
    let empty_models = empty_adapter
        .list_models(LlmModelsRequest {
            provider: sona_core::domain::LlmProvider::Builtin(
                sona_core::domain::BuiltinLlmProvider::Local,
            ),
            strategy: Some(sona_core::llm::tasks::LlmProviderStrategy::Local),
            base_url: "".to_string(),
            api_key: "".to_string(),
        })
        .await
        .expect("listing local models should succeed");

    assert!(
        empty_models.is_empty(),
        "local models list should not include un-downloaded models"
    );

    // When a model is installed in models_dir, it should be listed, while ASR models must be excluded
    let temp_dir =
        std::env::temp_dir().join(format!("sona_desktop_llm_test_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    std::fs::write(temp_dir.join("Qwen3.5-4B-Q4_K_M.gguf"), b"dummy-llm").unwrap();
    std::fs::write(temp_dir.join("Qwen3-ASR-0.6B-Q8_0.gguf"), b"dummy-asr").unwrap();

    let installed_adapter = DesktopLlmAdapter::new(Some(temp_dir.clone()), None);
    let models = installed_adapter
        .list_models(LlmModelsRequest {
            provider: sona_core::domain::LlmProvider::Builtin(
                sona_core::domain::BuiltinLlmProvider::Local,
            ),
            strategy: Some(sona_core::llm::tasks::LlmProviderStrategy::Local),
            base_url: "".to_string(),
            api_key: "".to_string(),
        })
        .await
        .expect("listing local models should succeed");

    assert!(
        models.iter().any(|m| m.model == "Qwen/Qwen3.5-4B"),
        "local models list should include downloaded Qwen/Qwen3.5-4B"
    );
    assert!(
        !models
            .iter()
            .any(|m| m.model.contains("ASR") || m.model.contains("asr")),
        "local models list must not include ASR models"
    );

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[tokio::test]
async fn desktop_llm_adapter_fails_informative_error_when_model_missing() {
    let adapter = DesktopLlmAdapter::new(None, None);

    let err = adapter
        .complete(LlmCompletionRequest {
            config: LlmConfig {
                provider: sona_core::domain::LlmProvider::Builtin(
                    sona_core::domain::BuiltinLlmProvider::Local,
                ),
                strategy: sona_core::llm::tasks::LlmProviderStrategy::Local,
                base_url: "".to_string(),
                api_key: "".to_string(),
                model: "non_existent_qwen_model.gguf".to_string(),
                api_path: None,
                api_version: None,
                app_id: None,
                api_region: None,
                temperature: Some(0.7),
                reasoning_enabled: None,
                reasoning_level: None,
                timeout_seconds: None,
            },
            system_prompt: None,
            input: "hello".to_string(),
            options: LlmCompletionOptions::default(),
            source: None,
        })
        .await
        .expect_err("should fail when local model does not exist");

    assert!(err.message.contains("Local model"));
    assert!(err.message.contains("Qwen3.5-4B-Q4_K_M.gguf"));
}

#[tokio::test]
async fn test_desktop_llm_adapter_translate_batch_empty_texts() {
    use sona_core::ports::llm::{LlmTranslationPort, LlmTranslationRequest};

    let adapter = DesktopLlmAdapter::new(None, None);
    let result = adapter
        .translate_batch(LlmTranslationRequest {
            config: LlmConfig {
                provider: sona_core::domain::LlmProvider::Builtin(
                    sona_core::domain::BuiltinLlmProvider::Local,
                ),
                strategy: sona_core::llm::tasks::LlmProviderStrategy::LocalNmt,
                base_url: "".to_string(),
                api_key: "".to_string(),
                model: "opus-mt-zh-en".to_string(),
                api_path: None,
                api_version: None,
                app_id: None,
                api_region: None,
                temperature: None,
                reasoning_enabled: None,
                reasoning_level: None,
                timeout_seconds: None,
            },
            texts: vec![],
            source_language: Some("zh".to_string()),
            target_language: "en".to_string(),
        })
        .await
        .expect("empty texts should return Ok immediately");

    assert!(result.is_empty());
}

#[tokio::test]
async fn test_desktop_llm_adapter_translate_batch_same_language_identity() {
    use sona_core::ports::llm::{LlmTranslationPort, LlmTranslationRequest};

    let adapter = DesktopLlmAdapter::new(None, None);
    let texts = vec!["Hello world".to_string(), "Testing".to_string()];
    let result = adapter
        .translate_batch(LlmTranslationRequest {
            config: LlmConfig {
                provider: sona_core::domain::LlmProvider::Builtin(
                    sona_core::domain::BuiltinLlmProvider::Local,
                ),
                strategy: sona_core::llm::tasks::LlmProviderStrategy::LocalNmt,
                base_url: "".to_string(),
                api_key: "".to_string(),
                model: "auto".to_string(),
                api_path: None,
                api_version: None,
                app_id: None,
                api_region: None,
                temperature: None,
                reasoning_enabled: None,
                reasoning_level: None,
                timeout_seconds: None,
            },
            texts: texts.clone(),
            source_language: Some("en-US".to_string()),
            target_language: "EN".to_string(),
        })
        .await
        .expect("same language pair should return Ok immediately without loading model");

    assert_eq!(result, texts);
}

#[tokio::test]
async fn test_desktop_llm_adapter_translate_batch_extracts_model_languages() {
    use sona_core::ports::llm::{LlmTranslationPort, LlmTranslationRequest};

    let adapter = DesktopLlmAdapter::new(None, None);
    let texts = vec!["Hello world".to_string()];
    let result = adapter
        .translate_batch(LlmTranslationRequest {
            config: LlmConfig {
                provider: sona_core::domain::LlmProvider::Builtin(
                    sona_core::domain::BuiltinLlmProvider::Local,
                ),
                strategy: sona_core::llm::tasks::LlmProviderStrategy::LocalNmt,
                base_url: "".to_string(),
                api_key: "".to_string(),
                model: "opus-mt-en-en".to_string(),
                api_path: None,
                api_version: None,
                app_id: None,
                api_region: None,
                temperature: None,
                reasoning_enabled: None,
                reasoning_level: None,
                timeout_seconds: None,
            },
            texts: texts.clone(),
            source_language: None,
            target_language: "".to_string(),
        })
        .await
        .expect("opus-mt-en-en should extract en->en and succeed via identity");

    assert_eq!(result, texts);
}

#[tokio::test]
async fn test_desktop_llm_adapter_translate_batch_local_llm_same_language_identity() {
    use sona_core::ports::llm::{LlmTranslationPort, LlmTranslationRequest};

    let adapter = DesktopLlmAdapter::new(None, None);
    let texts = vec!["Hello world".to_string()];
    let result = adapter
        .translate_batch(LlmTranslationRequest {
            config: LlmConfig {
                provider: sona_core::domain::LlmProvider::Builtin(
                    sona_core::domain::BuiltinLlmProvider::Local,
                ),
                strategy: sona_core::llm::tasks::LlmProviderStrategy::Local,
                base_url: "".to_string(),
                api_key: "".to_string(),
                model: "index-translate-2b".to_string(),
                api_path: None,
                api_version: None,
                app_id: None,
                api_region: None,
                temperature: None,
                reasoning_enabled: None,
                reasoning_level: None,
                timeout_seconds: None,
            },
            texts: texts.clone(),
            source_language: Some("en-US".to_string()),
            target_language: "EN".to_string(),
        })
        .await
        .expect("equivalent dialect language pair for local llm should succeed via identity");

    assert_eq!(result, texts);
}

#[tokio::test]
async fn test_desktop_llm_adapter_translate_batch_local_llm_routes_to_adapter() {
    use sona_core::ports::llm::{LlmTranslationPort, LlmTranslationRequest};

    let adapter = DesktopLlmAdapter::new(None, None);
    let texts = vec!["Hello world".to_string()];
    let err = adapter
        .translate_batch(LlmTranslationRequest {
            config: LlmConfig {
                provider: sona_core::domain::LlmProvider::Builtin(
                    sona_core::domain::BuiltinLlmProvider::Local,
                ),
                strategy: sona_core::llm::tasks::LlmProviderStrategy::Local,
                base_url: "".to_string(),
                api_key: "".to_string(),
                model: "index-translate-2b".to_string(),
                api_path: None,
                api_version: None,
                app_id: None,
                api_region: None,
                temperature: None,
                reasoning_enabled: None,
                reasoning_level: None,
                timeout_seconds: None,
            },
            texts,
            source_language: Some("en".to_string()),
            target_language: "zh".to_string(),
        })
        .await
        .unwrap_err();

    // Confirms routing reached LlamaCppTranslationAdapter rather than "prompt-based translation" unsupported error
    assert_ne!(
        err.message, "Local LLM models use prompt-based translation",
        "Should route to LlamaCppTranslationAdapter"
    );
    assert_eq!(err.kind, LlmPortErrorKind::Unavailable);
}

#[test]
fn gpu_acceleration_provider_reads_app_config_setting() {
    let temp = tempfile::tempdir().unwrap();
    let ctx = Arc::new(sona_sqlite::SqliteApplicationContext::open(temp.path()).unwrap());
    let state = crate::platform::storage::database::DesktopSqliteState::new(ctx);
    let config = Arc::new(crate::platform::app_config::AppConfigService::new(state));
    let provider = super::providers::gpu_acceleration_provider(Arc::clone(&config));

    assert_eq!(provider(), None);

    config
        .set_setting("gpuAcceleration", &serde_json::json!("cpu"))
        .unwrap();
    assert_eq!(provider().as_deref(), Some("cpu"));

    config
        .set_setting("gpuAcceleration", &serde_json::json!("vulkan"))
        .unwrap();
    assert_eq!(provider().as_deref(), Some("vulkan"));
}
