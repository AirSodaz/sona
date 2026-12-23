use serde::{Deserialize, Serialize};
#[cfg(feature = "specta")]
use specta::Type;

pub const GHPROXY_PREFIX: &str = "https://gh-proxy.org/";
pub const GHNET_PREFIX: &str = "https://ghproxy.net/";
pub const HF_MIRROR_ORIGIN: &str = "https://hf-mirror.com";
pub const HUGGINGFACE_ORIGIN: &str = "https://huggingface.co";

/// Host family a download URL belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DownloadSource {
    GitHub,
    HuggingFace,
    ModelScope,
    Other,
}

/// Strategy for downloading GitHub-hosted artifacts and client updates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "kebab-case")]
pub enum GitHubMirrorStrategy {
    #[default]
    Auto,
    Direct,
    Ghnet,
    Ghproxy,
    Custom,
}

impl GitHubMirrorStrategy {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Direct => "direct",
            Self::Ghnet => "ghnet",
            Self::Ghproxy => "ghproxy",
            Self::Custom => "custom",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "direct" => Self::Direct,
            "ghnet" => Self::Ghnet,
            "ghproxy" => Self::Ghproxy,
            "custom" => Self::Custom,
            _ => Self::Auto,
        }
    }
}

/// Strategy for downloading Hugging Face-hosted model artifacts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "kebab-case")]
pub enum HuggingFaceMirrorStrategy {
    #[default]
    Auto,
    Direct,
    HfMirror,
    Custom,
}

impl HuggingFaceMirrorStrategy {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Direct => "direct",
            Self::HfMirror => "hf-mirror",
            Self::Custom => "custom",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "direct" => Self::Direct,
            "hf-mirror" => Self::HfMirror,
            "custom" => Self::Custom,
            _ => Self::Auto,
        }
    }
}

/// Unified mirror preferences for GitHub and Hugging Face downloads.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct MirrorPreferences {
    #[serde(default)]
    pub github_mirror: GitHubMirrorStrategy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github_custom_mirror_url: Option<String>,
    #[serde(default)]
    pub huggingface_mirror: HuggingFaceMirrorStrategy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub huggingface_custom_mirror_url: Option<String>,
}

impl MirrorPreferences {
    /// Converts a legacy single `modelDownloadMirror` key into separate GitHub
    /// and Hugging Face preferences.
    #[must_use]
    pub fn from_legacy_mirror(key: &str) -> Self {
        match key.trim().to_ascii_lowercase().as_str() {
            "direct" => Self {
                github_mirror: GitHubMirrorStrategy::Direct,
                github_custom_mirror_url: None,
                huggingface_mirror: HuggingFaceMirrorStrategy::Direct,
                huggingface_custom_mirror_url: None,
            },
            "ghproxy" => Self {
                github_mirror: GitHubMirrorStrategy::Ghproxy,
                github_custom_mirror_url: None,
                huggingface_mirror: HuggingFaceMirrorStrategy::Auto,
                huggingface_custom_mirror_url: None,
            },
            "ghnet" => Self {
                github_mirror: GitHubMirrorStrategy::Ghnet,
                github_custom_mirror_url: None,
                huggingface_mirror: HuggingFaceMirrorStrategy::Auto,
                huggingface_custom_mirror_url: None,
            },
            "hf-mirror" => Self {
                github_mirror: GitHubMirrorStrategy::Auto,
                github_custom_mirror_url: None,
                huggingface_mirror: HuggingFaceMirrorStrategy::HfMirror,
                huggingface_custom_mirror_url: None,
            },
            _ => Self::default(),
        }
    }
}

fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if host_port.starts_with('[') {
        return host_port
            .split(']')
            .next()
            .unwrap_or_default()
            .trim_start_matches('[')
            .trim_end_matches('.');
    }
    host_port
        .split(':')
        .next()
        .unwrap_or_default()
        .trim_end_matches('.')
}

fn is_host_or_subdomain(host: &str, domain: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

/// Classifies a download URL by its host family.
#[must_use]
pub fn detect_download_source(url: &str) -> DownloadSource {
    let host = host_of(url);
    if is_host_or_subdomain(host, "github.com")
        || is_host_or_subdomain(host, "githubusercontent.com")
    {
        DownloadSource::GitHub
    } else if is_host_or_subdomain(host, "huggingface.co") {
        DownloadSource::HuggingFace
    } else if is_host_or_subdomain(host, "modelscope.cn") {
        DownloadSource::ModelScope
    } else {
        DownloadSource::Other
    }
}

fn has_valid_http_scheme_and_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let (scheme, rest) = trimmed.split_once("://")?;
    let lower_scheme = scheme.to_ascii_lowercase();
    if lower_scheme != "http" && lower_scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    if host_port.is_empty() || host_port.starts_with(':') {
        return None;
    }
    Some(format!("{lower_scheme}://{rest}"))
}

/// Normalizes a custom GitHub proxy prefix URL (e.g. `https://gh-proxy.org` -> `https://gh-proxy.org/`).
#[must_use]
pub fn normalize_custom_github_mirror_prefix(raw: &str) -> Option<String> {
    let trimmed = has_valid_http_scheme_and_host(raw)?;
    if trimmed.ends_with('/') || trimmed.ends_with('=') || trimmed.ends_with('?') {
        Some(trimmed)
    } else {
        Some(format!("{trimmed}/"))
    }
}

/// Normalizes a custom Hugging Face mirror base URL (e.g. `https://hf-mirror.com/` -> `https://hf-mirror.com`).
#[must_use]
pub fn normalize_custom_huggingface_mirror_origin(raw: &str) -> Option<String> {
    let trimmed = has_valid_http_scheme_and_host(raw)?;
    Some(trimmed.trim_end_matches('/').to_string())
}

pub fn rewrite_huggingface_url(url: &str, mirror_base: &str) -> Option<String> {
    let (scheme, rest_after_scheme) = url.split_once("://")?;
    let lower_scheme = scheme.to_ascii_lowercase();
    if lower_scheme != "http" && lower_scheme != "https" {
        return None;
    }
    let authority = rest_after_scheme
        .split(['/', '\\', '?', '#'])
        .next()
        .unwrap_or_default();
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = if host_port.starts_with('[') {
        return None;
    } else {
        host_port
            .split(':')
            .next()
            .unwrap_or_default()
            .trim_end_matches('.')
    };
    if !host.eq_ignore_ascii_case("huggingface.co")
        && !host.eq_ignore_ascii_case("www.huggingface.co")
    {
        return None;
    }
    let rest = &rest_after_scheme[authority.len()..];
    let normalized_base = mirror_base.trim_end_matches('/');
    Some(format!("{normalized_base}{rest}"))
}

fn push_unique(candidates: &mut Vec<String>, candidate: String) {
    if !candidates.iter().any(|existing| existing == &candidate) {
        candidates.push(candidate);
    }
}

/// Builds the ordered download URL candidates for a given source URL, unified
/// mirror preferences, and optional curated ModelScope alternate URL.
///
/// Ordering policy:
/// - `Direct`: official URL only (plus optional alternate URL).
/// - `Auto`:
///   - GitHub: official URL first, then `gh-proxy.org`, then `ghproxy.net`, then alternate URL.
///   - Hugging Face: official URL first, then curated ModelScope alternate URL (if any), then `hf-mirror.com`.
/// - Explicit preset/custom mirror: configured mirror first, then official URL
///   and secondary backup mirrors, then alternate URL.
#[must_use]
pub fn resolve_download_candidates(
    url: &str,
    prefs: &MirrorPreferences,
    alternate_url: Option<&str>,
) -> Vec<String> {
    let mut candidates = Vec::new();
    let source = detect_download_source(url);

    match source {
        DownloadSource::GitHub => {
            let gh_net = format!("{GHNET_PREFIX}{url}");
            let gh_proxy = format!("{GHPROXY_PREFIX}{url}");
            match prefs.github_mirror {
                GitHubMirrorStrategy::Direct => {
                    push_unique(&mut candidates, url.to_string());
                }
                GitHubMirrorStrategy::Auto => {
                    push_unique(&mut candidates, url.to_string());
                    push_unique(&mut candidates, gh_proxy);
                    push_unique(&mut candidates, gh_net);
                }
                GitHubMirrorStrategy::Ghnet => {
                    push_unique(&mut candidates, gh_net);
                    push_unique(&mut candidates, url.to_string());
                    push_unique(&mut candidates, gh_proxy);
                }
                GitHubMirrorStrategy::Ghproxy => {
                    push_unique(&mut candidates, gh_proxy);
                    push_unique(&mut candidates, url.to_string());
                    push_unique(&mut candidates, gh_net);
                }
                GitHubMirrorStrategy::Custom => {
                    if let Some(prefix) = prefs
                        .github_custom_mirror_url
                        .as_deref()
                        .and_then(normalize_custom_github_mirror_prefix)
                    {
                        push_unique(&mut candidates, format!("{prefix}{url}"));
                    }
                    push_unique(&mut candidates, url.to_string());
                    push_unique(&mut candidates, gh_proxy);
                    push_unique(&mut candidates, gh_net);
                }
            }
        }
        DownloadSource::HuggingFace => {
            let hf_mirror = rewrite_huggingface_url(url, HF_MIRROR_ORIGIN);
            match prefs.huggingface_mirror {
                HuggingFaceMirrorStrategy::Direct => {
                    push_unique(&mut candidates, url.to_string());
                }
                HuggingFaceMirrorStrategy::Auto => {
                    push_unique(&mut candidates, url.to_string());
                    if let Some(alternate) = alternate_url {
                        push_unique(&mut candidates, alternate.to_string());
                    }
                    if let Some(mirrored) = hf_mirror {
                        push_unique(&mut candidates, mirrored);
                    }
                }
                HuggingFaceMirrorStrategy::HfMirror => {
                    if let Some(mirrored) = hf_mirror {
                        push_unique(&mut candidates, mirrored);
                    }
                    push_unique(&mut candidates, url.to_string());
                }
                HuggingFaceMirrorStrategy::Custom => {
                    if let Some(custom_base) = prefs
                        .huggingface_custom_mirror_url
                        .as_deref()
                        .and_then(normalize_custom_huggingface_mirror_origin)
                        && let Some(mirrored) = rewrite_huggingface_url(url, &custom_base)
                    {
                        push_unique(&mut candidates, mirrored);
                    }
                    push_unique(&mut candidates, url.to_string());
                    if let Some(mirrored) = hf_mirror {
                        push_unique(&mut candidates, mirrored);
                    }
                }
            }
        }
        DownloadSource::ModelScope | DownloadSource::Other => {
            push_unique(&mut candidates, url.to_string());
        }
    }

    if let Some(alternate) = alternate_url
        && source != DownloadSource::ModelScope
    {
        push_unique(&mut candidates, alternate.to_string());
    }

    candidates
}
