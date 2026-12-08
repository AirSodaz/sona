use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use serde_json::json;
use sona_core::domain::{BuiltinLlmProvider, LlmProvider};
use sona_core::llm::requests::LlmConfig;
use sona_core::llm::runtime::{
    LlmCompletionOptions, LlmCompletionRequest, LlmResponseFormat, LlmStreamDelta,
};
use sona_core::llm::tasks::LlmProviderStrategy;
use sona_core::ports::llm::{LlmCompletionPort, LlmPortErrorKind, LlmStreamingPort};
use sona_online_llm::{LlmApiUrl, OnlineLlmAdapter, post_json_request};

fn request() -> LlmCompletionRequest {
    LlmCompletionRequest {
        config: LlmConfig {
            provider: LlmProvider::Builtin(BuiltinLlmProvider::OpenAi),
            strategy: LlmProviderStrategy::OpenAi,
            base_url: "https://api.example.com".into(),
            api_key: "test-key".into(),
            model: "gpt-test".into(),
            api_path: None,
            api_version: None,
            app_id: None,
            api_region: None,
            temperature: None,
            reasoning_enabled: None,
            reasoning_level: None,
            timeout_seconds: None,
        },
        system_prompt: Some("Return a compact object.".into()),
        input: "hello".into(),
        options: LlmCompletionOptions {
            temperature: Some(0.2),
            max_output_tokens: Some(256),
            response_format: LlmResponseFormat::JsonSchema {
                name: "answer".into(),
                schema: json!({"type": "object"}),
            },
            ..LlmCompletionOptions::default()
        },
        source: None,
    }
}

#[test]
fn online_adapter_implements_completion_port() {
    fn assert_port<T: LlmCompletionPort>() {}
    assert_port::<OnlineLlmAdapter>();
}

#[test]
fn aimux_call_options_maps_reasoning_and_formats() {
    let mut request = request();
    request.options.reasoning_enabled = Some(true);
    request.options.reasoning_level = Some("high".into());

    let options = sona_online_llm::aimux_adapter::build_aimux_call_options(&request).unwrap();
    assert_eq!(options.temperature, Some(f64::from(0.2f32)));
    assert_eq!(options.max_output_tokens, Some(256));
    assert_eq!(
        options.reasoning,
        Some(aimux_provider::types::ReasoningEffort::High)
    );
    assert!(matches!(
        options.response_format,
        Some(aimux_provider::options::ResponseFormat::Json { .. })
    ));
}

#[test]
fn aimux_call_options_supports_json_object_mode() {
    let mut request = request();
    request.options.response_format = LlmResponseFormat::JsonObject;
    let options = sona_online_llm::aimux_adapter::build_aimux_call_options(&request).unwrap();
    assert!(matches!(
        options.response_format,
        Some(aimux_provider::options::ResponseFormat::Json { schema: None, .. })
    ));
}
#[test]
fn request_reasoning_option_overrides_legacy_config() {
    let mut disabled = request();
    disabled.config.reasoning_enabled = Some(true);
    disabled.options.reasoning_enabled = Some(false);
    assert!(!disabled.effective_reasoning_enabled());

    let mut enabled = request();
    enabled.config.reasoning_enabled = Some(false);
    enabled.options.reasoning_enabled = Some(true);
    assert!(enabled.effective_reasoning_enabled());
}

#[test]
fn native_provider_from_request_supports_azure_openai() {
    let mut azure_request = request();
    azure_request.config.strategy = LlmProviderStrategy::AzureOpenAi;
    azure_request.config.base_url = "https://example.openai.azure.com/".into();
    azure_request.config.api_key = "azure-key".into();
    azure_request.config.model = "gpt-4o".into();
    azure_request.config.api_version = Some("2024-10-21".into());

    let res = sona_online_llm::aimux_adapter::create_aimux_model(&azure_request.config);
    assert!(res.is_ok());
}

fn read_http_request(stream: &mut std::net::TcpStream) -> String {
    let mut data = Vec::new();
    let mut buf = [0u8; 1024];
    loop {
        let n = stream.read(&mut buf).unwrap();
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let header_str = String::from_utf8_lossy(&data[..pos]);
            let content_length = header_str
                .lines()
                .find(|line| line.to_ascii_lowercase().starts_with("content-length:"))
                .and_then(|line| line.split(':').nth(1))
                .and_then(|val| val.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if data.len() >= pos + 4 + content_length {
                break;
            }
        }
    }
    String::from_utf8_lossy(&data).to_string()
}
#[tokio::test]
async fn transport_preserves_retryable_error_metadata() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = read_http_request(&mut stream);
        stream
            .write_all(
                b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 9\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
            )
            .unwrap();
    });
    let error = post_json_request(
        &LlmApiUrl::parse(&format!("http://{address}")).unwrap(),
        Vec::new(),
        json!({}),
        // See the streaming twin below: a long budget keeps the assertion about
        // status mapping rather than about timing.
        Some(60),
    )
    .await
    .unwrap_err();
    server.join().unwrap();
    assert_eq!(
        (error.kind, error.retry_after_ms),
        (LlmPortErrorKind::RateLimited, Some(9_000))
    );
}

#[tokio::test]
async fn streaming_transport_preserves_retryable_status_metadata() {
    for (status, retry_after, expected_kind, expected_retry_after) in [
        (
            "429 Too Many Requests",
            Some("9"),
            LlmPortErrorKind::RateLimited,
            Some(9_000),
        ),
        (
            "529 Site Overloaded",
            None,
            LlmPortErrorKind::Unavailable,
            None,
        ),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let status = status.to_string();
        let retry_after = retry_after.map(str::to_string);
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = read_http_request(&mut stream);
            let retry_header = retry_after
                .map(|value| format!("Retry-After: {value}\r\n"))
                .unwrap_or_default();
            let response = format!(
                "HTTP/1.1 {status}\r\n{retry_header}Content-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        let mut stream_request = request();
        stream_request.config.base_url = format!("http://{address}");
        // Generous on purpose. The subject here is the status-to-error-kind
        // mapping, not the timeout: the local server answers immediately, so a
        // long budget costs nothing on the passing path. A tight one made this
        // test flaky, because under a loaded parallel run the client could time
        // out first and report `Unavailable` instead of the mapped kind.
        stream_request.config.timeout_seconds = Some(60);
        let mut emit = |_delta: LlmStreamDelta| Ok(());
        let error = OnlineLlmAdapter
            .stream_completion(stream_request, &mut emit)
            .await
            .unwrap_err();
        server.join().unwrap();
        assert_eq!(
            (error.kind, error.retry_after_ms),
            (expected_kind, expected_retry_after)
        );
    }
}

#[tokio::test]
async fn openai_adapter_posts_to_responses_with_input() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request_str = read_http_request(&mut stream);
        assert!(
            request_str.starts_with("POST /v1/responses HTTP/1.1"),
            "expected POST /v1/responses but got request line: {}",
            request_str.lines().next().unwrap_or_default()
        );
        let body = request_str.split("\r\n\r\n").nth(1).unwrap_or_default();
        let parsed: serde_json::Value = serde_json::from_str(body).unwrap();
        assert!(
            parsed.get("input").is_some(),
            "expected 'input' field in Responses payload, got: {body}"
        );
        assert!(
            parsed.get("messages").is_none(),
            "did not expect 'messages' field in Responses payload"
        );
        assert_eq!(
            parsed.get("max_output_tokens").and_then(|v| v.as_u64()),
            Some(256),
            "expected 'max_output_tokens' to be 256 in Responses payload"
        );
        let response = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{\"id\":\"resp-test\",\"object\":\"response\",\"status\":\"completed\",\"output\":[{\"type\":\"message\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"test answer\"}]}],\"usage\":{\"input_tokens\":5,\"output_tokens\":2}}";
        stream.write_all(response.as_bytes()).unwrap();
    });

    let mut completion_request = request();
    completion_request.config.base_url = format!("http://{address}");
    completion_request.options.reasoning_enabled = Some(false);
    completion_request.options.response_format = LlmResponseFormat::Text;

    let response = OnlineLlmAdapter.complete(completion_request).await.unwrap();
    server.join().unwrap();
    assert_eq!(response.text, "test answer");
    let usage = response.usage.expect("expected usage in response");
    assert_eq!(usage.prompt_tokens, 5);
    assert_eq!(usage.completion_tokens, 2);
    assert_eq!(usage.total_tokens, 7);
}

#[tokio::test]
async fn openai_compatible_adapter_posts_to_chat_completions_with_messages() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request_str = read_http_request(&mut stream);
        assert!(
            request_str.starts_with("POST /v1/chat/completions HTTP/1.1"),
            "expected POST /v1/chat/completions but got request line: {}",
            request_str.lines().next().unwrap_or_default()
        );
        let body = request_str.split("\r\n\r\n").nth(1).unwrap_or_default();
        let parsed: serde_json::Value = serde_json::from_str(body).unwrap();
        assert!(
            parsed.get("messages").is_some(),
            "expected 'messages' field in chat payload, got: {body}"
        );
        assert!(
            parsed.get("input").is_none(),
            "did not expect 'input' field in chat payload"
        );
        let response = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{\"id\":\"chatcmpl-test\",\"object\":\"chat.completion\",\"created\":12345,\"model\":\"test-model\",\"choices\":[{\"index\":0,\"message\":{\"role\":\"assistant\",\"content\":\"compat answer\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":2,\"total_tokens\":6}}";
        stream.write_all(response.as_bytes()).unwrap();
    });

    let mut completion_request = request();
    completion_request.config.strategy = LlmProviderStrategy::OpenAiCompatible;
    completion_request.config.base_url = format!("http://{address}");
    completion_request.options.reasoning_enabled = Some(false);
    completion_request.options.response_format = LlmResponseFormat::Text;

    let response = OnlineLlmAdapter.complete(completion_request).await.unwrap();
    server.join().unwrap();
    assert_eq!(response.text, "compat answer");
    let usage = response.usage.expect("expected usage in response");
    assert_eq!(usage.prompt_tokens, 4);
    assert_eq!(usage.completion_tokens, 2);
    assert_eq!(usage.total_tokens, 6);
}
#[tokio::test]
async fn azure_openai_adapter_posts_to_responses_endpoint_with_api_key_header() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request_str = read_http_request(&mut stream);
        assert!(
            request_str.starts_with("POST /openai/responses"),
            "expected Azure responses path, got: '{}'",
            request_str.lines().next().unwrap_or_default()
        );
        assert!(
            request_str
                .to_ascii_lowercase()
                .contains("api-key: test-azure-key"),
            "expected api-key header in Azure request, got:\n{}",
            request_str
        );
        let mock_response = r#"{"id":"az-1","object":"response","status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"azure ok"}]}],"usage":{"input_tokens":1,"output_tokens":1}}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            mock_response.len(),
            mock_response
        );
        stream.write_all(response.as_bytes()).unwrap();
    });

    let mut req = request();
    req.config.strategy = LlmProviderStrategy::AzureOpenAi;
    req.config.base_url = format!("http://{address}/openai");
    req.config.api_key = "test-azure-key".into();
    req.config.model = "gpt-4o".into();
    req.config.api_version = Some("2024-10-21".into());
    req.options.reasoning_enabled = Some(false);
    req.options.response_format = LlmResponseFormat::Text;

    let res = OnlineLlmAdapter.complete(req).await;
    server.join().unwrap();
    assert!(
        res.is_ok(),
        "Azure OpenAI completion failed: {:?}",
        res.err()
    );
    assert_eq!(res.unwrap().text, "azure ok");
}

#[tokio::test]
async fn native_providers_post_to_expected_endpoint_paths() {
    let test_cases = [
        (
            LlmProviderStrategy::Cohere,
            "POST /v2/chat HTTP/1.1",
            r#"{"id":"cohere-1","finish_reason":"COMPLETE","message":{"role":"assistant","content":[{"type":"text","text":"ok"}]},"usage":{"billed_units":{"input_tokens":1,"output_tokens":1},"tokens":{"input_tokens":1,"output_tokens":1}}}"#,
        ),
        (
            LlmProviderStrategy::Together,
            "POST /v1/chat/completions HTTP/1.1",
            r#"{"id":"tgt-1","object":"chat.completion","created":123,"model":"m","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}"#,
        ),
        (
            LlmProviderStrategy::Hyperbolic,
            "POST /v1/chat/completions HTTP/1.1",
            r#"{"id":"hyp-1","object":"chat.completion","created":123,"model":"m","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}"#,
        ),
        (
            LlmProviderStrategy::Llamafile,
            "POST /v1/chat/completions HTTP/1.1",
            r#"{"id":"lf-1","object":"chat.completion","created":123,"model":"m","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}"#,
        ),
        (
            LlmProviderStrategy::MistralAi,
            "POST /v1/chat/completions HTTP/1.1",
            r#"{"id":"mis-1","object":"chat.completion","created":123,"model":"m","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}"#,
        ),
        (
            LlmProviderStrategy::Groq,
            "POST /chat/completions HTTP/1.1",
            r#"{"id":"grq-1","object":"chat.completion","created":123,"model":"m","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}"#,
        ),
        (
            LlmProviderStrategy::MoonshotAi,
            "POST /v1/chat/completions HTTP/1.1",
            r#"{"id":"ms-1","object":"chat.completion","created":123,"model":"m","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}"#,
        ),
        (
            LlmProviderStrategy::DeepSeek,
            "POST /chat/completions HTTP/1.1",
            r#"{"id":"ds-1","object":"chat.completion","created":123,"model":"m","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2,"prompt_cache_hit_tokens":0,"prompt_cache_miss_tokens":1}}"#,
        ),
        (
            LlmProviderStrategy::XAi,
            "POST /v1/responses HTTP/1.1",
            r#"{"id":"xai-1","object":"response","status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"ok"}]}],"usage":{"input_tokens":1,"output_tokens":1}}"#,
        ),
        (
            LlmProviderStrategy::OpenAiResponses,
            "POST /v1/responses HTTP/1.1",
            r#"{"id":"resp-1","object":"response","status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"ok"}]}],"usage":{"input_tokens":1,"output_tokens":1}}"#,
        ),
        (
            LlmProviderStrategy::OpenRouter,
            "POST /v1/chat/completions HTTP/1.1",
            r#"{"id":"or-1","object":"chat.completion","created":123,"model":"m","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}"#,
        ),
    ];

    for (strategy, expected_prefix, mock_response) in test_cases {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let expected_prefix = expected_prefix.to_string();
        let mock_response = mock_response.to_string();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let request_str = read_http_request(&mut stream);
            assert!(
                request_str.starts_with(&expected_prefix),
                "strategy {:?} expected start with '{}', got: '{}'",
                strategy,
                expected_prefix,
                request_str.lines().next().unwrap_or_default()
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                mock_response.len(),
                mock_response
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        let mut req = request();
        req.config.strategy = strategy;
        req.config.base_url = format!("http://{address}");
        req.options.reasoning_enabled = Some(false);
        req.options.response_format = LlmResponseFormat::Text;

        let res = OnlineLlmAdapter.complete(req).await;
        server.join().unwrap();
        assert!(
            res.is_ok(),
            "strategy {:?} failed: {:?}",
            strategy,
            res.err()
        );
        assert_eq!(res.unwrap().text, "ok");
    }
}

#[test]
fn native_providers_build_successfully_from_default_configurations() {
    use sona_online_llm::aimux_adapter::create_aimux_model;

    let strategies = [
        LlmProviderStrategy::OpenAi,
        LlmProviderStrategy::OpenAiResponses,
        LlmProviderStrategy::Anthropic,
        LlmProviderStrategy::Gemini,
        LlmProviderStrategy::Ollama,
        LlmProviderStrategy::Cohere,
        LlmProviderStrategy::DeepSeek,
        LlmProviderStrategy::Groq,
        LlmProviderStrategy::MistralAi,
        LlmProviderStrategy::MoonshotAi,
        LlmProviderStrategy::MoonshotCn,
        LlmProviderStrategy::Kimi,
        LlmProviderStrategy::OpenRouter,
        LlmProviderStrategy::Perplexity,
        LlmProviderStrategy::Together,
        LlmProviderStrategy::XAi,
        LlmProviderStrategy::Volcengine,
        LlmProviderStrategy::Baidu,
        LlmProviderStrategy::Tencent,
        LlmProviderStrategy::Stepfun,
        LlmProviderStrategy::Lingyiwanwu,
        LlmProviderStrategy::Cerebras,
    ];

    for strategy in strategies {
        let mut req = request();
        req.config.strategy = strategy;
        req.config.base_url = String::new();
        let res = create_aimux_model(&req.config);
        assert!(
            res.is_ok(),
            "create_aimux_model failed for strategy {:?}: {:?}",
            strategy,
            res.err()
        );
    }
}

#[tokio::test]
async fn native_stream_separates_thought_and_content_from_sse() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _request_str = read_http_request(&mut stream);
        let sse_body = concat!(
            "data: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"reasoning\",\"id\":\"rs_1\"}}\n\n",
            "data: {\"type\":\"response.reasoning_summary_text.delta\",\"item_id\":\"rs_1\",\"output_index\":0,\"summary_index\":0,\"delta\":\"Thinking step 1... \"}\n\n",
            "data: {\"type\":\"response.reasoning_summary_text.delta\",\"item_id\":\"rs_1\",\"output_index\":0,\"summary_index\":0,\"delta\":\"Thinking step 2...\\n\"}\n\n",
            "data: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"reasoning\",\"id\":\"rs_1\"}}\n\n",
            "data: {\"type\":\"response.output_item.added\",\"output_index\":1,\"item\":{\"type\":\"message\",\"id\":\"msg_1\"}}\n\n",
            "data: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":1,\"delta\":\"Final result\"}\n\n",
            "data: {\"type\":\"response.output_item.done\",\"output_index\":1,\"item\":{\"type\":\"message\",\"id\":\"msg_1\"}}\n\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n"
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{sse_body}"
        );
        stream.write_all(response.as_bytes()).unwrap();
    });

    let mut deltas = Vec::new();
    let mut emit = |delta: LlmStreamDelta| {
        deltas.push(delta);
        Ok(())
    };

    let mut req = request();
    req.config.base_url = format!("http://{address}");
    let res = OnlineLlmAdapter
        .stream_completion(req, &mut emit)
        .await
        .unwrap();
    server.join().unwrap();

    assert_eq!(res.text, "Final result");
    assert_eq!(
        res.thought.as_deref(),
        Some("Thinking step 1... Thinking step 2...\n")
    );
    let usage = res.usage.expect("expected usage in stream response");
    assert_eq!(usage.prompt_tokens, 1);
    assert_eq!(usage.completion_tokens, 1);
    assert_eq!(usage.total_tokens, 2);
    assert_eq!(deltas.len(), 3);
    assert!(deltas[0].is_thought());
    assert_eq!(deltas[0].delta, "Thinking step 1... ");
    assert!(deltas[1].is_thought());
    assert_eq!(deltas[1].delta, "Thinking step 2...\n");
    assert!(!deltas[2].is_thought());
    assert_eq!(deltas[2].delta, "Final result");
}

#[tokio::test]
async fn native_stream_demuxes_inline_think_tags_from_sse() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _request_str = read_http_request(&mut stream);
        let sse_body = concat!(
            "data: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\"}}\n\n",
            "data: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"delta\":\"<think>Local reasoning</think>Hello world\"}\n\n",
            "data: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\"}}\n\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n"
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{sse_body}"
        );
        stream.write_all(response.as_bytes()).unwrap();
    });

    let mut deltas = Vec::new();
    let mut emit = |delta: LlmStreamDelta| {
        deltas.push(delta);
        Ok(())
    };

    let mut req = request();
    req.config.base_url = format!("http://{address}");
    let res = OnlineLlmAdapter
        .stream_completion(req, &mut emit)
        .await
        .unwrap();
    server.join().unwrap();

    assert_eq!(res.text, "Hello world");
    assert_eq!(deltas.len(), 2);
    assert!(deltas[0].is_thought());
    assert_eq!(deltas[0].delta, "Local reasoning");
    assert!(!deltas[1].is_thought());
    assert_eq!(deltas[1].delta, "Hello world");
}

#[tokio::test]
async fn native_stream_handles_multibyte_utf8_split_across_chunks() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _request_str = read_http_request(&mut stream);
        let headers =
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
        stream.write_all(headers.as_bytes()).unwrap();

        // Chinese character "好" is 3 bytes: 0xE5 0xA5 0xBD
        let part1 = "data: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\"}}\n\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"delta\":\"\u{4f60}";
        stream.write_all(part1.as_bytes()).unwrap();
        stream.flush().unwrap();

        // Write first 2 bytes of "好"
        let hao_bytes = "好".as_bytes();
        stream.write_all(&hao_bytes[..2]).unwrap();
        stream.flush().unwrap();

        // Write remainder of "好" + closing json
        let mut part2 = Vec::new();
        part2.extend_from_slice(&hao_bytes[2..]);
        part2.extend_from_slice(b"\"}\n\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\"}}\n\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n");
        stream.write_all(&part2).unwrap();
        stream.flush().unwrap();
    });

    let mut deltas = Vec::new();
    let mut emit = |delta: LlmStreamDelta| {
        deltas.push(delta);
        Ok(())
    };

    let mut req = request();
    req.config.base_url = format!("http://{address}");
    let res = OnlineLlmAdapter
        .stream_completion(req, &mut emit)
        .await
        .unwrap();
    server.join().unwrap();

    assert_eq!(res.text, "你好");
    assert_eq!(deltas.len(), 1);
    assert_eq!(deltas[0].delta, "你好");
    assert!(!deltas[0].is_thought());
}

#[tokio::test]
async fn native_stream_propagates_upstream_error_event() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _request_str = read_http_request(&mut stream);
        let sse_body = "data: {\"type\":\"error\",\"error\":{\"message\":\"Upstream context window exceeded\"}}\n\n";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{sse_body}"
        );
        stream.write_all(response.as_bytes()).unwrap();
    });

    let mut emit = |_delta: LlmStreamDelta| Ok(());

    let mut req = request();
    req.config.base_url = format!("http://{address}");
    let err = OnlineLlmAdapter
        .stream_completion(req, &mut emit)
        .await
        .unwrap_err();
    server.join().unwrap();

    assert!(
        err.message.contains("Upstream context window exceeded"),
        "expected error message to contain upstream error, got: {}",
        err.message
    );
}

#[test]
fn creates_aimux_provider_for_new_strategies() {
    use sona_online_llm::aimux_adapter::create_aimux_provider;

    let strategies = [
        LlmProviderStrategy::AmazonBedrock,
        LlmProviderStrategy::CloudflareWorkersAi,
        LlmProviderStrategy::HuggingFace,
        LlmProviderStrategy::NvidiaNim,
        LlmProviderStrategy::Fireworks,
        LlmProviderStrategy::DeepInfra,
        LlmProviderStrategy::Novita,
        LlmProviderStrategy::Anyscale,
        LlmProviderStrategy::Baseten,
        LlmProviderStrategy::Databricks,
        LlmProviderStrategy::FriendliAi,
        LlmProviderStrategy::Vllm,
        LlmProviderStrategy::Laya,
    ];

    for strategy in strategies {
        let provider =
            create_aimux_provider(strategy, "test-api-key", "https://api.example.com", None);
        assert!(
            provider.is_ok(),
            "Failed to create provider for {:?}",
            strategy
        );
    }
}

#[test]
fn aimux_call_options_maps_budget_thinking_for_anthropic_and_gemini() {
    let mut anthropic_req = request();
    anthropic_req.config.strategy = LlmProviderStrategy::Anthropic;
    anthropic_req.config.model = "claude-sonnet-4-5".into();
    anthropic_req.options.reasoning_enabled = Some(true);
    anthropic_req.options.reasoning_level = Some("4096".into());

    let anthropic_options =
        sona_online_llm::aimux_adapter::build_aimux_call_options(&anthropic_req).unwrap();
    let anthropic_provider_options = anthropic_options.provider_options.unwrap();
    let anthropic_thinking = &anthropic_provider_options["anthropic"]["thinking"];
    assert_eq!(anthropic_thinking["type"], "enabled");
    assert_eq!(anthropic_thinking["budgetTokens"], 4096);
    assert!(anthropic_thinking.get("budget_tokens").is_none());
    assert!(anthropic_provider_options.get("google").is_none());

    let mut gemini_req = request();
    gemini_req.config.strategy = LlmProviderStrategy::Gemini;
    gemini_req.config.model = "gemini-2.5-flash".into();
    gemini_req.options.reasoning_enabled = Some(true);
    gemini_req.options.reasoning_level = Some("2048".into());

    let gemini_options =
        sona_online_llm::aimux_adapter::build_aimux_call_options(&gemini_req).unwrap();
    let gemini_provider_options = gemini_options.provider_options.unwrap();
    assert_eq!(
        gemini_provider_options["google"]["thinkingConfig"]["thinkingBudget"],
        2048
    );
    assert!(gemini_provider_options.get("anthropic").is_none());
}

fn spawn_single_json_mock(
    response_body: String,
) -> (
    std::net::SocketAddr,
    std::thread::JoinHandle<serde_json::Value>,
) {
    use std::io::Write;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let raw = read_http_request(&mut stream);
        let (_, body) = raw.split_once("\r\n\r\n").unwrap();
        let body_json: serde_json::Value = serde_json::from_str(body).unwrap();

        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response_body.len(),
            response_body
        );
        stream.write_all(response.as_bytes()).unwrap();
        body_json
    });
    (address, server)
}

#[tokio::test]
async fn anthropic_and_gemini_budget_thinking_preserve_budget_on_wire() {
    let anthropic_payload = serde_json::json!({
        "id": "msg_test_1",
        "model": "claude-sonnet-4-5",
        "content": [{ "type": "text", "text": "ok" }],
        "stop_reason": "end_turn",
        "usage": { "input_tokens": 3, "output_tokens": 2 }
    })
    .to_string();
    let (anthropic_addr, anthropic_server) = spawn_single_json_mock(anthropic_payload);

    let mut anthropic_req = request();
    anthropic_req.config.strategy = LlmProviderStrategy::Anthropic;
    anthropic_req.config.base_url = format!("http://{anthropic_addr}");
    anthropic_req.config.model = "claude-sonnet-4-5".into();
    anthropic_req.options.reasoning_enabled = Some(true);
    anthropic_req.options.reasoning_level = Some("4096".into());
    anthropic_req.options.response_format = LlmResponseFormat::Text;

    let anthropic_res =
        LlmCompletionPort::complete(&sona_online_llm::OnlineLlmAdapter, anthropic_req)
            .await
            .unwrap();
    assert_eq!(anthropic_res.text, "ok");

    let anthropic_sent = anthropic_server.join().unwrap();
    assert_eq!(anthropic_sent["thinking"]["type"], "enabled");
    assert_eq!(anthropic_sent["thinking"]["budget_tokens"], 4096);

    let gemini_payload = serde_json::json!({
        "candidates": [{
            "content": { "parts": [{ "text": "ok" }] },
            "finishReason": "STOP"
        }]
    })
    .to_string();
    let (gemini_addr, gemini_server) = spawn_single_json_mock(gemini_payload);

    let mut gemini_req = request();
    gemini_req.config.strategy = LlmProviderStrategy::Gemini;
    gemini_req.config.base_url = format!("http://{gemini_addr}");
    gemini_req.config.model = "gemini-2.5-flash".into();
    gemini_req.options.reasoning_enabled = Some(true);
    gemini_req.options.reasoning_level = Some("2048".into());
    gemini_req.options.response_format = LlmResponseFormat::Text;

    let gemini_res = LlmCompletionPort::complete(&sona_online_llm::OnlineLlmAdapter, gemini_req)
        .await
        .unwrap();
    assert_eq!(gemini_res.text, "ok");

    let gemini_sent = gemini_server.join().unwrap();
    assert_eq!(
        gemini_sent["generationConfig"]["thinkingConfig"]["thinkingBudget"],
        2048
    );
}
