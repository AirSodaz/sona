pub mod metered;
pub mod mirror;
pub mod proxy;
pub mod retry;

pub use metered::{MeteredDownloadDecision, MeteredDownloadPolicy};
pub use mirror::{
    DownloadSource, GHNET_PREFIX, GHPROXY_PREFIX, GitHubMirrorStrategy, HF_MIRROR_ORIGIN,
    HUGGINGFACE_ORIGIN, HuggingFaceMirrorStrategy, MirrorPreferences, detect_download_source,
    normalize_custom_github_mirror_prefix, normalize_custom_huggingface_mirror_origin,
    resolve_download_candidates, rewrite_huggingface_url,
};
pub use proxy::{
    INTERNAL_LOOPBACK_AND_LAN_BYPASS, NetworkProxyConfig, NetworkProxyMode, ParsedProxyUrl,
    ProxyValidationError, ResolvedProxyPlan, env_proxy_url_for_reqwest,
    env_proxy_url_for_reqwest_with, env_system_proxy_url_for_target,
    env_system_proxy_url_for_target_with, global_network_proxy_config, network_proxy_generation,
    parse_macos_scutil_proxy_for_target, parse_windows_proxy_server_for_target,
    sanitize_global_proxy_error_text, sanitize_proxy_error_text, set_global_network_proxy_config,
    should_bypass_host, should_bypass_url, validate_proxy_url,
    validate_proxy_url_allowing_default_port,
};
pub use retry::{
    BackoffPolicy, JitterMode, ProgressRetryBudget, SharedCooldownGate, is_retryable_http_status,
};

#[cfg(test)]
mod tests {
    use super::*;

    const GITHUB_URL: &str =
        "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx";
    const HUGGINGFACE_URL: &str =
        "https://huggingface.co/ggml-org/Qwen3-ASR-0.6B-GGUF/resolve/abc/model.gguf?download=true";
    const MODELSCOPE_URL: &str =
        "https://www.modelscope.cn/models/org/name/resolve/master/file.onnx";

    #[test]
    fn resolves_github_candidates_with_explicit_mirror_first() {
        let auto_prefs = MirrorPreferences::default();
        assert_eq!(
            resolve_download_candidates(GITHUB_URL, &auto_prefs, Some(MODELSCOPE_URL)),
            vec![
                GITHUB_URL.to_string(),
                format!("{GHPROXY_PREFIX}{GITHUB_URL}"),
                format!("{GHNET_PREFIX}{GITHUB_URL}"),
                MODELSCOPE_URL.to_string(),
            ]
        );

        let ghproxy_prefs = MirrorPreferences {
            github_mirror: GitHubMirrorStrategy::Ghproxy,
            ..Default::default()
        };
        assert_eq!(
            resolve_download_candidates(GITHUB_URL, &ghproxy_prefs, None),
            vec![
                format!("{GHPROXY_PREFIX}{GITHUB_URL}"),
                GITHUB_URL.to_string(),
                format!("{GHNET_PREFIX}{GITHUB_URL}"),
            ]
        );

        let custom_prefs = MirrorPreferences {
            github_mirror: GitHubMirrorStrategy::Custom,
            github_custom_mirror_url: Some("https://gh.example.com".to_string()),
            ..Default::default()
        };
        assert_eq!(
            resolve_download_candidates(GITHUB_URL, &custom_prefs, None),
            vec![
                format!("https://gh.example.com/{GITHUB_URL}"),
                GITHUB_URL.to_string(),
                format!("{GHPROXY_PREFIX}{GITHUB_URL}"),
                format!("{GHNET_PREFIX}{GITHUB_URL}"),
            ]
        );
    }

    #[test]
    fn resolves_huggingface_candidates_independently_from_github() {
        let auto_prefs = MirrorPreferences::default();
        assert_eq!(
            resolve_download_candidates(HUGGINGFACE_URL, &auto_prefs, Some(MODELSCOPE_URL)),
            vec![
                HUGGINGFACE_URL.to_string(),
                MODELSCOPE_URL.to_string(),
                "https://hf-mirror.com/ggml-org/Qwen3-ASR-0.6B-GGUF/resolve/abc/model.gguf?download=true".to_string(),
            ]
        );

        let prefs = MirrorPreferences {
            github_mirror: GitHubMirrorStrategy::Direct,
            huggingface_mirror: HuggingFaceMirrorStrategy::Custom,
            huggingface_custom_mirror_url: Some("https://hf.internal.example/".to_string()),
            ..Default::default()
        };
        assert_eq!(
            resolve_download_candidates(HUGGINGFACE_URL, &prefs, Some(MODELSCOPE_URL)),
            vec![
                "https://hf.internal.example/ggml-org/Qwen3-ASR-0.6B-GGUF/resolve/abc/model.gguf?download=true".to_string(),
                HUGGINGFACE_URL.to_string(),
                "https://hf-mirror.com/ggml-org/Qwen3-ASR-0.6B-GGUF/resolve/abc/model.gguf?download=true".to_string(),
                MODELSCOPE_URL.to_string(),
            ]
        );
        assert_eq!(
            resolve_download_candidates(GITHUB_URL, &prefs, None),
            vec![GITHUB_URL.to_string()]
        );
    }

    #[test]
    fn validates_proxy_urls_and_loopback_bypass() {
        let parsed = validate_proxy_url("socks5://127.0.0.1:1080").unwrap();
        assert_eq!(parsed.scheme, "socks5");
        assert_eq!(parsed.host, "127.0.0.1");
        assert_eq!(parsed.port, 1080);

        let parsed_http = validate_proxy_url("127.0.0.1:7890").unwrap();
        assert_eq!(parsed_http.normalized_url, "http://127.0.0.1:7890");

        assert!(validate_proxy_url("").is_err());
        assert!(validate_proxy_url("http://[]:8080").is_err());
        assert!(validate_proxy_url("http://[not-ipv6]:8080").is_err());
        let ftp_err = validate_proxy_url("ftp://127.0.0.1:21")
            .unwrap_err()
            .to_string();
        assert!(ftp_err.contains("socks4"));

        let ipv6 = validate_proxy_url("socks5://[::1]:1080").unwrap();
        assert_eq!(ipv6.host, "::1");
        assert_eq!(ipv6.port, 1080);

        let with_auth = NetworkProxyConfig {
            mode: NetworkProxyMode::Custom,
            url: "http://alice:s3cr3t@127.0.0.1:7890".to_string(),
            username: None,
            password: None,
        };
        assert_eq!(
            with_auth.resolve_plan().unwrap(),
            ResolvedProxyPlan::Custom {
                proxy_url: "http://127.0.0.1:7890".to_string(),
                username: Some("alice".to_string()),
                password: Some("s3cr3t".to_string()),
                no_proxy: INTERNAL_LOOPBACK_AND_LAN_BYPASS,
            }
        );

        assert_eq!(
            normalize_custom_github_mirror_prefix("HTTPS://gh.example.com"),
            Some("https://gh.example.com/".to_string())
        );
        assert_eq!(
            normalize_custom_huggingface_mirror_origin("HTTP://hf.example.com/"),
            Some("http://hf.example.com".to_string())
        );

        assert!(should_bypass_host("localhost"));
        assert!(should_bypass_host("127.0.0.1"));
        assert!(should_bypass_host("::1"));
        assert!(should_bypass_host("192.168.1.42"));
        assert!(should_bypass_host("10.0.0.5"));
        assert!(should_bypass_host("172.16.4.2"));
        assert!(should_bypass_host("169.254.1.9"));
        assert!(should_bypass_host("nas.local"));
        assert!(!should_bypass_host("github.com"));
        // reqwest::NoProxy treats `*.` literally, so built-in no_proxy rules must use `.local`
        assert!(
            INTERNAL_LOOPBACK_AND_LAN_BYPASS
                .split(',')
                .any(|entry| entry == ".local")
        );
        assert!(!INTERNAL_LOOPBACK_AND_LAN_BYPASS.contains("*."));
    }

    #[test]
    fn handles_utf8_userinfo_backslash_and_sanitization() {
        let prefs = MirrorPreferences {
            huggingface_mirror: HuggingFaceMirrorStrategy::HfMirror,
            ..Default::default()
        };
        let utf8_hf = "https://用户🦀@huggingface.co/ggml-org/model.gguf?download=true";
        assert_eq!(detect_download_source(utf8_hf), DownloadSource::HuggingFace);
        assert_eq!(
            resolve_download_candidates(utf8_hf, &prefs, None),
            vec![
                "https://hf-mirror.com/ggml-org/model.gguf?download=true".to_string(),
                utf8_hf.to_string(),
            ]
        );

        assert_eq!(
            detect_download_source("https://github.com\\evil.example/file"),
            DownloadSource::GitHub
        );
        assert!(should_bypass_url("http://192.168.1.10\\path"));
        assert!(should_bypass_url("http://nas.local:8096/System/Info"));
        assert_eq!(
            normalize_custom_github_mirror_prefix("https://gh.example.com/\n"),
            Some("https://gh.example.com/".to_string())
        );
        assert_eq!(
            normalize_custom_github_mirror_prefix("https://gh.example.com/bad path"),
            None
        );

        let dirty_proxy = NetworkProxyConfig {
            mode: NetworkProxyMode::Custom,
            url: "http://alice:s3cr3t@127.0.0.1:7890".to_string(),
            username: None,
            password: None,
        };
        let stored = dirty_proxy.normalized_for_storage().unwrap();
        assert_eq!(stored.url, "http://127.0.0.1:7890");
        assert_eq!(stored.username.as_deref(), Some("alice"));
        assert_eq!(stored.password.as_deref(), Some("s3cr3t"));

        let sanitized = sanitize_proxy_error_text(
            "proxy http://alice:s3cr3t@127.0.0.1:7890 failed with token=abc",
            &dirty_proxy,
        );
        assert!(!sanitized.contains("s3cr3t"));

        let malformed_proxy = NetworkProxyConfig {
            mode: NetworkProxyMode::Custom,
            url: "http://alice:m4lf0rm3d@127.0.0.1:notaport".to_string(),
            username: None,
            password: None,
        };
        let sanitized_malformed = sanitize_proxy_error_text(
            "failed connecting http://alice:m4lf0rm3d@127.0.0.1:notaport",
            &malformed_proxy,
        );
        assert!(!sanitized_malformed.contains("m4lf0rm3d"));

        assert_eq!(
            MeteredDownloadPolicy::Ask.evaluate(true, false),
            MeteredDownloadDecision::Confirm
        );
        assert_eq!(
            MeteredDownloadPolicy::Ask.evaluate(true, true),
            MeteredDownloadDecision::Allow
        );
        assert_eq!(
            MeteredDownloadPolicy::Block.evaluate(true, true),
            MeteredDownloadDecision::Block
        );
    }

    #[test]
    fn env_proxy_mode_resolves_and_normalizes_env_vars_with_no_proxy() {
        assert_eq!(NetworkProxyMode::parse("env"), NetworkProxyMode::Env);
        assert_eq!(NetworkProxyMode::Env.as_str(), "env");
        assert_eq!(
            NetworkProxyConfig {
                mode: NetworkProxyMode::Env,
                ..Default::default()
            }
            .resolve_plan()
            .unwrap(),
            ResolvedProxyPlan::Env
        );

        let env_url = env_proxy_url_for_reqwest_with("https://github.com/file", |key| match key {
            "HTTPS_PROXY" => Some("127.0.0.1:7890".to_string()),
            _ => None,
        });
        assert_eq!(env_url.as_deref(), Some("http://127.0.0.1:7890"));

        let bypassed =
            env_proxy_url_for_reqwest_with("https://internal.example.com/a", |key| match key {
                "HTTPS_PROXY" => Some("http://127.0.0.1:7890".to_string()),
                "NO_PROXY" => Some(".example.com".to_string()),
                _ => None,
            });
        assert_eq!(bypassed, None);

        let invalid = env_proxy_url_for_reqwest_with("https://github.com/file", |key| match key {
            "HTTPS_PROXY" => Some("ftp://127.0.0.1:21".to_string()),
            _ => None,
        });
        assert_eq!(invalid, None);

        let portless = env_proxy_url_for_reqwest_with("https://github.com/file", |key| match key {
            "HTTPS_PROXY" => Some("http://proxy.corp.local".to_string()),
            _ => None,
        });
        assert_eq!(portless.as_deref(), Some("http://proxy.corp.local"));

        let env_secret = sanitize_proxy_error_text(
            "connect error via http://alice:s3cr3t@proxy.corp.local:7890",
            &NetworkProxyConfig {
                mode: NetworkProxyMode::Env,
                ..Default::default()
            },
        );
        assert!(!env_secret.contains("s3cr3t"));
        assert!(env_secret.contains("http://[REDACTED]@proxy.corp.local:7890"));
    }

    #[test]
    fn parses_windows_and_macos_system_proxy_settings() {
        assert_eq!(
            parse_windows_proxy_server_for_target(
                "wss://openspeech.bytedance.com/api/v3/sauc/bigmodel",
                "http=127.0.0.1:7890;https=127.0.0.1:7891;socks=127.0.0.1:1080",
                Some("localhost;127.*;<local>"),
            )
            .as_deref(),
            Some("http://127.0.0.1:7891")
        );
        assert_eq!(
            parse_windows_proxy_server_for_target(
                "wss://intranet/ws",
                "127.0.0.1:7890",
                Some("<local>"),
            ),
            None
        );

        let scutil = r#"
<dictionary> {
  ExceptionsList : <array> {
    0 : *.local
    1 : 169.254/16
  }
  HTTPEnable : 1
  HTTPPort : 7890
  HTTPProxy : 127.0.0.1
  HTTPSEnable : 1
  HTTPSPort : 7890
  HTTPSProxy : 127.0.0.1
  SOCKSEnable : 1
  SOCKSPort : 1080
  SOCKSProxy : 127.0.0.1
}
"#;
        assert_eq!(
            parse_macos_scutil_proxy_for_target("wss://api.deepgram.com/v1/listen", scutil)
                .as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            parse_macos_scutil_proxy_for_target("ws://nas.local/ws", scutil),
            None
        );

        let scutil_socks_only = r#"
<dictionary> {
  ExceptionsList : <array> {
    0 : 10.1/16
  }
  SOCKSEnable : 1
  SOCKSPort : 1080
  SOCKSProxy : 127.0.0.1
}
"#;
        assert_eq!(
            parse_macos_scutil_proxy_for_target(
                "wss://api.deepgram.com/v1/listen",
                scutil_socks_only
            )
            .as_deref(),
            Some("socks5h://127.0.0.1:1080")
        );
        assert_eq!(
            parse_macos_scutil_proxy_for_target("ws://10.1.5.4/ws", scutil_socks_only),
            None
        );
    }

    #[test]
    fn handles_extended_lan_bypass_percent_decoding_and_empty_no_proxy() {
        assert!(should_bypass_host("100.64.0.1"));
        assert!(should_bypass_host("fd12:3456::1"));
        assert!(should_bypass_host("fe80::1%eth0"));
        assert!(should_bypass_host("::ffff:192.168.1.5"));
        assert!(should_bypass_host("server.lan"));
        assert!(!should_bypass_host("intranet"));

        let parsed = validate_proxy_url("http://alice:p%40ss%25word@127.0.0.1:7890").unwrap();
        assert_eq!(parsed.username.as_deref(), Some("alice"));
        assert_eq!(parsed.password.as_deref(), Some("p@ss%word"));

        let pass_only = NetworkProxyConfig {
            mode: NetworkProxyMode::Custom,
            url: "http://127.0.0.1:7890".to_string(),
            username: None,
            password: Some("tok3n".to_string()),
        };
        assert_eq!(
            pass_only.resolve_plan().unwrap(),
            ResolvedProxyPlan::Custom {
                proxy_url: "http://127.0.0.1:7890".to_string(),
                username: None,
                password: Some("tok3n".to_string()),
                no_proxy: INTERNAL_LOOPBACK_AND_LAN_BYPASS,
            }
        );

        let bypassed =
            env_proxy_url_for_reqwest_with("https://internal.example.com/a", |key| match key {
                "HTTPS_PROXY" => Some("http://127.0.0.1:7890".to_string()),
                "NO_PROXY" => Some("   ".to_string()),
                "no_proxy" => Some(".example.com".to_string()),
                _ => None,
            });
        assert_eq!(bypassed, None);

        assert_eq!(
            parse_windows_proxy_server_for_target(
                "wss://api.deepgram.com/v1/listen",
                "socks=127.0.0.1:1080",
                None,
            )
            .as_deref(),
            Some("socks5h://127.0.0.1:1080")
        );
    }
}
