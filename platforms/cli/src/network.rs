use sona_core::network::{
    DEFAULT_PROXY_BYPASS, GitHubMirrorStrategy, HuggingFaceMirrorStrategy, MeteredDownloadDecision,
    MeteredDownloadPolicy, MirrorPreferences, NetworkProxyConfig, NetworkProxyMode,
    normalize_custom_github_mirror_prefix, normalize_custom_huggingface_mirror_origin,
};

use crate::{CliError, CliIo, CliResult};

/// Parses CLI `--proxy` and `--proxy-bypass` options into a unified `NetworkProxyConfig`.
pub(crate) fn resolve_cli_proxy_config(
    proxy: Option<&str>,
    bypass: Option<&str>,
) -> CliResult<NetworkProxyConfig> {
    let bypass_str = bypass
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_PROXY_BYPASS)
        .to_string();

    let Some(raw_proxy) = proxy.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(NetworkProxyConfig {
            bypass: bypass_str,
            ..NetworkProxyConfig::default()
        });
    };

    match raw_proxy.to_ascii_lowercase().as_str() {
        "system" => Ok(NetworkProxyConfig {
            mode: NetworkProxyMode::System,
            bypass: bypass_str,
            ..NetworkProxyConfig::default()
        }),
        "direct" | "none" => Ok(NetworkProxyConfig {
            mode: NetworkProxyMode::Direct,
            bypass: bypass_str,
            ..NetworkProxyConfig::default()
        }),
        _ => NetworkProxyConfig {
            mode: NetworkProxyMode::Custom,
            url: raw_proxy.to_string(),
            username: None,
            password: None,
            bypass: bypass_str,
        }
        .normalized_for_storage()
        .map_err(|error| CliError::Validation(error.to_string())),
    }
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
pub(crate) async fn enforce_cli_metered_policy(
    policy: Option<&str>,
    allow_metered: bool,
    yes: bool,
    io: &mut (dyn CliIo + Send),
) -> CliResult<()> {
    let parsed_policy = policy
        .map(MeteredDownloadPolicy::parse)
        .unwrap_or(MeteredDownloadPolicy::Ask);
    let decision =
        sona_model_downloads::enforce_metered_download_policy(parsed_policy, allow_metered || yes)
            .await
            .map_err(|err| CliError::Validation(err.to_string()))?;

    if decision == MeteredDownloadDecision::Confirm {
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
            return Err(CliError::Cancelled(
                "Download cancelled on metered network".to_string(),
            ));
        }
    }

    Ok(())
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
    fn resolve_cli_proxy_config_supports_system_direct_and_custom_urls() {
        let default_cfg = resolve_cli_proxy_config(None, None).unwrap();
        assert_eq!(default_cfg.mode, NetworkProxyMode::System);

        let direct_cfg = resolve_cli_proxy_config(Some("direct"), None).unwrap();
        assert_eq!(direct_cfg.mode, NetworkProxyMode::Direct);

        let custom_cfg = resolve_cli_proxy_config(
            Some("socks5://alice:s3cr3t@127.0.0.1:1080"),
            Some("example.com"),
        )
        .unwrap();
        assert_eq!(custom_cfg.mode, NetworkProxyMode::Custom);
        assert_eq!(custom_cfg.url, "socks5://127.0.0.1:1080");
        assert_eq!(custom_cfg.username.as_deref(), Some("alice"));
        assert_eq!(custom_cfg.password.as_deref(), Some("s3cr3t"));
        assert_eq!(custom_cfg.bypass, "example.com");

        let invalid = resolve_cli_proxy_config(Some("ftp://127.0.0.1:21"), None);
        assert!(invalid.is_err());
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
}
