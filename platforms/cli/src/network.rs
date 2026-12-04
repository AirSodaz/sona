use sona_core::network::{
    GitHubMirrorStrategy, HuggingFaceMirrorStrategy, MeteredDownloadDecision,
    MeteredDownloadPolicy, MirrorPreferences, NetworkProxyConfig, NetworkProxyMode,
    normalize_custom_github_mirror_prefix, normalize_custom_huggingface_mirror_origin,
};

use crate::{CliError, CliIo, CliResult};

/// Parses CLI proxy setting across CLI flag, `SONA_PROXY`, and `sona-cli.toml`.
/// Precedence: `--proxy` > `SONA_PROXY` > `sona-cli.toml` `proxy` > default `env` mode.
pub(crate) fn resolve_cli_proxy_config(
    cli_proxy: Option<&str>,
    config_proxy: Option<&str>,
) -> CliResult<NetworkProxyConfig> {
    let sona_proxy = std::env::var("SONA_PROXY").ok();
    resolve_cli_proxy_config_with_sources(cli_proxy, sona_proxy.as_deref(), config_proxy)
}

pub(crate) fn resolve_cli_proxy_config_with_sources(
    cli_proxy: Option<&str>,
    env_sona_proxy: Option<&str>,
    config_proxy: Option<&str>,
) -> CliResult<NetworkProxyConfig> {
    let selected = cli_proxy
        .and_then(normalize_non_empty)
        .or_else(|| env_sona_proxy.and_then(normalize_non_empty))
        .or_else(|| config_proxy.and_then(normalize_non_empty));

    let Some(raw_proxy) = selected else {
        return Ok(NetworkProxyConfig {
            mode: NetworkProxyMode::Env,
            ..NetworkProxyConfig::default()
        });
    };

    parse_proxy_setting(raw_proxy)
}

pub(crate) fn parse_proxy_setting(raw: &str) -> CliResult<NetworkProxyConfig> {
    let raw_proxy = raw.trim();
    if raw_proxy.is_empty() {
        return Ok(NetworkProxyConfig {
            mode: NetworkProxyMode::Env,
            ..NetworkProxyConfig::default()
        });
    }

    match raw_proxy.to_ascii_lowercase().as_str() {
        "env" => Ok(NetworkProxyConfig {
            mode: NetworkProxyMode::Env,
            ..NetworkProxyConfig::default()
        }),
        "system" => Ok(NetworkProxyConfig {
            mode: NetworkProxyMode::System,
            ..NetworkProxyConfig::default()
        }),
        "direct" | "none" => Ok(NetworkProxyConfig {
            mode: NetworkProxyMode::Direct,
            ..NetworkProxyConfig::default()
        }),
        _ => NetworkProxyConfig {
            mode: NetworkProxyMode::Custom,
            url: raw_proxy.to_string(),
            username: None,
            password: None,
        }
        .normalized_for_storage()
        .map_err(|error| CliError::Validation(error.to_string())),
    }
}

pub(crate) fn load_shared_proxy_from_default_config() -> CliResult<Option<String>> {
    let Some(path) = crate::init_config::resolve_config_path(None) else {
        return Ok(None);
    };
    let unified = sona_runtime_fs::load_unified_config_file(&path)
        .map_err(|error| CliError::Validation(error.to_string()))?;
    Ok(unified.shared.proxy)
}

pub(crate) fn apply_cli_proxy(
    cli_proxy: Option<&str>,
    config_proxy: Option<&str>,
) -> CliResult<NetworkProxyConfig> {
    let proxy_config = resolve_cli_proxy_config(cli_proxy, config_proxy)?;
    sona_core::network::set_global_network_proxy_config(proxy_config.clone());
    Ok(proxy_config)
}

pub(crate) fn validate_proxy_setting_str(raw: &str) -> CliResult<()> {
    parse_proxy_setting(raw).map(|_| ())
}

fn normalize_non_empty(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// Resolves split GitHub and Hugging Face CLI mirror flags with legacy `--mirror` fallback.
pub(crate) fn resolve_cli_mirror_preferences(
    legacy_mirror: Option<&str>,
    github_mirror: Option<&str>,
    github_custom_mirror_url: Option<&str>,
    hf_mirror: Option<&str>,
    hf_custom_mirror_url: Option<&str>,
) -> CliResult<MirrorPreferences> {
    let mut prefs = legacy_mirror
        .map(MirrorPreferences::from_legacy_mirror)
        .unwrap_or_default();

    let github_custom = normalize_optional_url(github_custom_mirror_url);
    let hf_custom = normalize_optional_url(hf_custom_mirror_url);

    if let Some(strategy) = github_mirror {
        prefs.github_mirror = GitHubMirrorStrategy::parse(strategy);
    } else if github_custom.is_some() {
        prefs.github_mirror = GitHubMirrorStrategy::Custom;
    }
    prefs.github_custom_mirror_url = github_custom;

    if let Some(strategy) = hf_mirror {
        prefs.huggingface_mirror = HuggingFaceMirrorStrategy::parse(strategy);
    } else if hf_custom.is_some() {
        prefs.huggingface_mirror = HuggingFaceMirrorStrategy::Custom;
    }
    prefs.huggingface_custom_mirror_url = hf_custom;

    if prefs.github_mirror == GitHubMirrorStrategy::Custom {
        let Some(raw) = prefs.github_custom_mirror_url.as_deref() else {
            return Err(CliError::Validation(
                "--github-custom-mirror-url is required when --github-mirror=custom".to_string(),
            ));
        };
        let normalized = normalize_custom_github_mirror_prefix(raw).ok_or_else(|| {
            CliError::Validation(
                "--github-custom-mirror-url must be a valid http:// or https:// URL".to_string(),
            )
        })?;
        prefs.github_custom_mirror_url = Some(normalized);
    }
    if prefs.huggingface_mirror == HuggingFaceMirrorStrategy::Custom {
        let Some(raw) = prefs.huggingface_custom_mirror_url.as_deref() else {
            return Err(CliError::Validation(
                "--hf-custom-mirror-url is required when --hf-mirror=custom".to_string(),
            ));
        };
        let normalized = normalize_custom_huggingface_mirror_origin(raw).ok_or_else(|| {
            CliError::Validation(
                "--hf-custom-mirror-url must be a valid http:// or https:// URL".to_string(),
            )
        })?;
        prefs.huggingface_custom_mirror_url = Some(normalized);
    }

    Ok(prefs)
}

/// Evaluates CLI metered download policy and prompts interactively when required.
/// Returns `Ok(true)` to proceed, or `Ok(false)` when the user interactively declines.
pub(crate) async fn enforce_cli_metered_policy(
    policy: Option<&str>,
    allow_metered: bool,
    yes: bool,
    io: &mut (dyn CliIo + Send),
) -> CliResult<bool> {
    let parsed_policy = policy
        .map(MeteredDownloadPolicy::parse)
        .unwrap_or(MeteredDownloadPolicy::Ask);
    let decision =
        sona_model_downloads::enforce_metered_download_policy(parsed_policy, allow_metered || yes)
            .await
            .map_err(|err| CliError::Validation(err.to_string()))?;

    confirm_cli_metered_decision(decision, io)
}

pub(crate) fn confirm_cli_metered_decision(
    decision: MeteredDownloadDecision,
    io: &mut (dyn CliIo + Send),
) -> CliResult<bool> {
    if decision == MeteredDownloadDecision::Confirm {
        if !io.stdin_is_terminal() {
            return Err(CliError::Validation(
                "Active network is metered. Re-run with --allow-metered or -y to proceed."
                    .to_string(),
            ));
        }

        write!(
            io.stderr(),
            "Active network connection is metered. Continue download? [y/N]: "
        )
        .map_err(|e| CliError::Io(e.to_string()))?;
        let _ = io.stderr().flush();

        let mut answer = String::new();
        let bytes_read = io
            .read_line_stdin(&mut answer)
            .map_err(|e| CliError::Io(format!("Failed to read metered confirmation: {e}")))?;
        if bytes_read == 0 {
            return Err(CliError::Validation(
                "Active network is metered. Re-run with --allow-metered or -y to proceed."
                    .to_string(),
            ));
        }
        if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            return Ok(false);
        }
    }

    Ok(true)
}

fn normalize_optional_url(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_cli_proxy_config_supports_env_system_direct_and_custom_urls() {
        let default_cfg = resolve_cli_proxy_config_with_sources(None, None, None).unwrap();
        assert_eq!(default_cfg.mode, NetworkProxyMode::Env);

        let system_cfg = resolve_cli_proxy_config_with_sources(Some("system"), None, None).unwrap();
        assert_eq!(system_cfg.mode, NetworkProxyMode::System);

        let direct_cfg = resolve_cli_proxy_config_with_sources(Some("direct"), None, None).unwrap();
        assert_eq!(direct_cfg.mode, NetworkProxyMode::Direct);

        let none_cfg = resolve_cli_proxy_config_with_sources(Some("none"), None, None).unwrap();
        assert_eq!(none_cfg.mode, NetworkProxyMode::Direct);

        let custom_cfg = resolve_cli_proxy_config_with_sources(
            Some("socks5://alice:s3cr3t@127.0.0.1:1080"),
            None,
            None,
        )
        .unwrap();
        assert_eq!(custom_cfg.mode, NetworkProxyMode::Custom);
        assert_eq!(custom_cfg.url, "socks5://127.0.0.1:1080");
        assert_eq!(custom_cfg.username.as_deref(), Some("alice"));
        assert_eq!(custom_cfg.password.as_deref(), Some("s3cr3t"));

        let invalid = resolve_cli_proxy_config_with_sources(Some("ftp://127.0.0.1:21"), None, None);
        assert!(invalid.is_err());
    }

    #[test]
    fn resolve_cli_proxy_config_enforces_precedence_and_ignores_blank_values() {
        // CLI flag wins over SONA_PROXY and config
        let cli_wins = resolve_cli_proxy_config_with_sources(
            Some("direct"),
            Some("http://127.0.0.1:8888"),
            Some("http://127.0.0.1:7890"),
        )
        .unwrap();
        assert_eq!(cli_wins.mode, NetworkProxyMode::Direct);

        // SONA_PROXY wins over config when CLI flag is absent or blank
        let env_wins = resolve_cli_proxy_config_with_sources(
            Some("   "),
            Some("http://127.0.0.1:8888"),
            Some("http://127.0.0.1:7890"),
        )
        .unwrap();
        assert_eq!(env_wins.mode, NetworkProxyMode::Custom);
        assert_eq!(env_wins.url, "http://127.0.0.1:8888");

        // Config wins when CLI flag and SONA_PROXY are absent or blank
        let config_wins =
            resolve_cli_proxy_config_with_sources(None, Some(""), Some("socks5://127.0.0.1:1080"))
                .unwrap();
        assert_eq!(config_wins.mode, NetworkProxyMode::Custom);
        assert_eq!(config_wins.url, "socks5://127.0.0.1:1080");
    }

    #[test]
    fn resolve_cli_mirror_preferences_combines_legacy_and_split_flags() {
        let legacy = resolve_cli_mirror_preferences(Some("ghproxy"), None, None, None, None)
            .expect("legacy should parse");
        assert_eq!(legacy.github_mirror, GitHubMirrorStrategy::Ghproxy);
        assert_eq!(legacy.huggingface_mirror, HuggingFaceMirrorStrategy::Auto);

        let overridden = resolve_cli_mirror_preferences(
            Some("direct"),
            Some("ghnet"),
            None,
            None,
            Some("https://mirror.example.com/"),
        )
        .expect("split overrides should parse");
        assert_eq!(overridden.github_mirror, GitHubMirrorStrategy::Ghnet);
        assert_eq!(
            overridden.huggingface_mirror,
            HuggingFaceMirrorStrategy::Custom
        );
        assert_eq!(
            overridden.huggingface_custom_mirror_url.as_deref(),
            Some("https://mirror.example.com")
        );

        let missing_custom = resolve_cli_mirror_preferences(None, Some("custom"), None, None, None);
        assert!(missing_custom.is_err());

        let invalid_custom =
            resolve_cli_mirror_preferences(None, Some("custom"), Some("not-a-url"), None, None);
        assert!(invalid_custom.is_err());
    }

    struct MockMeteredIo {
        stdout: Vec<u8>,
        stderr: Vec<u8>,
        stdin_is_tty: bool,
        stdin_line: String,
    }

    impl CliIo for MockMeteredIo {
        fn stdout(&mut self) -> &mut (dyn std::io::Write + Send) {
            &mut self.stdout
        }
        fn stderr(&mut self) -> &mut (dyn std::io::Write + Send) {
            &mut self.stderr
        }
        fn stdout_is_terminal(&self) -> bool {
            false
        }
        fn stdin_is_terminal(&self) -> bool {
            self.stdin_is_tty
        }
        fn read_line_stdin(&mut self, buf: &mut String) -> std::io::Result<usize> {
            buf.push_str(&self.stdin_line);
            Ok(self.stdin_line.len())
        }
        fn copy_bounded_stdin_to_writer(
            &mut self,
            _writer: &mut (dyn std::io::Write + Send),
            _limit: usize,
        ) -> std::io::Result<u64> {
            Ok(0)
        }
    }

    #[test]
    fn confirm_cli_metered_decision_checks_tty_and_returns_false_on_decline() {
        let mut non_tty = MockMeteredIo {
            stdout: Vec::new(),
            stderr: Vec::new(),
            stdin_is_tty: false,
            stdin_line: "y\n".to_string(),
        };
        let err = confirm_cli_metered_decision(MeteredDownloadDecision::Confirm, &mut non_tty)
            .unwrap_err();
        assert!(matches!(err, CliError::Validation(_)));

        let mut decline_tty = MockMeteredIo {
            stdout: Vec::new(),
            stderr: Vec::new(),
            stdin_is_tty: true,
            stdin_line: "n\n".to_string(),
        };
        assert!(
            !confirm_cli_metered_decision(MeteredDownloadDecision::Confirm, &mut decline_tty)
                .unwrap()
        );

        let mut accept_tty = MockMeteredIo {
            stdout: Vec::new(),
            stderr: Vec::new(),
            stdin_is_tty: true,
            stdin_line: "y\n".to_string(),
        };
        assert!(
            confirm_cli_metered_decision(MeteredDownloadDecision::Confirm, &mut accept_tty)
                .unwrap()
        );
    }
}
