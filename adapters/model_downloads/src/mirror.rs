//! Download-mirror resolution for model artifacts and client updates.
//!
//! Mirrors are source-host aware: GitHub proxies only rewrite GitHub URLs and
//! Hugging Face mirrors only rewrite `huggingface.co` URLs.

pub use sona_core::network::{
    DownloadSource, GHNET_PREFIX, GHPROXY_PREFIX, GitHubMirrorStrategy, HF_MIRROR_ORIGIN,
    HUGGINGFACE_ORIGIN, HuggingFaceMirrorStrategy, MirrorPreferences, detect_download_source,
    resolve_download_candidates,
};

/// Legacy single download-mirror strategy (`auto` | `direct` | `ghproxy` | `ghnet` | `hf-mirror`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadMirror {
    Auto,
    Direct,
    GhProxy,
    GhNet,
    HfMirror,
}

impl DownloadMirror {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Direct => "direct",
            Self::GhProxy => "ghproxy",
            Self::GhNet => "ghnet",
            Self::HfMirror => "hf-mirror",
        }
    }

    #[must_use]
    pub fn to_preferences(self) -> MirrorPreferences {
        MirrorPreferences::from_legacy_mirror(self.as_str())
    }
}

/// Parses a persisted mirror key; unknown or empty values fall back to `Auto`.
pub fn parse_download_mirror(key: &str) -> DownloadMirror {
    match key.trim().to_ascii_lowercase().as_str() {
        "direct" => DownloadMirror::Direct,
        "ghproxy" => DownloadMirror::GhProxy,
        "ghnet" => DownloadMirror::GhNet,
        "hf-mirror" => DownloadMirror::HfMirror,
        _ => DownloadMirror::Auto,
    }
}

/// Rewrites `url` for the given legacy mirror, or `None` when the mirror does
/// not serve the URL's source host.
pub fn apply_download_mirror(url: &str, mirror: DownloadMirror) -> Option<String> {
    match (mirror, detect_download_source(url)) {
        (DownloadMirror::GhProxy, DownloadSource::GitHub) => Some(format!("{GHPROXY_PREFIX}{url}")),
        (DownloadMirror::GhNet, DownloadSource::GitHub) => Some(format!("{GHNET_PREFIX}{url}")),
        (DownloadMirror::HfMirror, DownloadSource::HuggingFace) => {
            sona_core::network::rewrite_huggingface_url(url, HF_MIRROR_ORIGIN)
        }
        _ => None,
    }
}

/// Ordered download URLs to attempt using the legacy single-mirror enum.
pub fn download_candidates(
    url: &str,
    mirror: DownloadMirror,
    alternate_url: Option<&str>,
) -> Vec<String> {
    resolve_download_candidates(url, &mirror.to_preferences(), alternate_url)
}

/// Ordered download URLs to attempt using unified GitHub + Hugging Face mirror preferences.
pub fn download_candidates_for_preferences(
    url: &str,
    prefs: &MirrorPreferences,
    alternate_url: Option<&str>,
) -> Vec<String> {
    resolve_download_candidates(url, prefs, alternate_url)
}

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
    fn parse_handles_all_keys_and_defaults_to_auto() {
        assert_eq!(parse_download_mirror("auto"), DownloadMirror::Auto);
        assert_eq!(parse_download_mirror("direct"), DownloadMirror::Direct);
        assert_eq!(parse_download_mirror("ghproxy"), DownloadMirror::GhProxy);
        assert_eq!(parse_download_mirror("ghnet"), DownloadMirror::GhNet);
        assert_eq!(parse_download_mirror("hf-mirror"), DownloadMirror::HfMirror);
        assert_eq!(parse_download_mirror(""), DownloadMirror::Auto);
        assert_eq!(parse_download_mirror("nope"), DownloadMirror::Auto);
    }

    #[test]
    fn detect_classifies_source_hosts() {
        assert_eq!(detect_download_source(GITHUB_URL), DownloadSource::GitHub);
        assert_eq!(
            detect_download_source("https://raw.githubusercontent.com/org/repo/main/file"),
            DownloadSource::GitHub
        );
        assert_eq!(
            detect_download_source(HUGGINGFACE_URL),
            DownloadSource::HuggingFace
        );
        assert_eq!(
            detect_download_source(MODELSCOPE_URL),
            DownloadSource::ModelScope
        );
        assert_eq!(
            detect_download_source("https://example.com/model.tar.bz2"),
            DownloadSource::Other
        );
    }

    #[test]
    fn detect_rejects_spoofed_domains() {
        assert_eq!(
            detect_download_source("https://evilgithubusercontent.com/file"),
            DownloadSource::Other
        );
        assert_eq!(
            detect_download_source("https://evilgithub.com/file"),
            DownloadSource::Other
        );
        assert_eq!(
            detect_download_source("https://huggingface.co.evil.com/file"),
            DownloadSource::Other
        );
        assert_eq!(
            detect_download_source("https://modelscope.cn.evil.com/file"),
            DownloadSource::Other
        );
    }

    #[test]
    fn apply_rewrites_only_supported_hosts() {
        assert_eq!(
            apply_download_mirror(GITHUB_URL, DownloadMirror::GhProxy).as_deref(),
            Some(
                "https://gh-proxy.org/https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx"
            ),
        );
        assert_eq!(
            apply_download_mirror(HUGGINGFACE_URL, DownloadMirror::HfMirror).as_deref(),
            Some(
                "https://hf-mirror.com/ggml-org/Qwen3-ASR-0.6B-GGUF/resolve/abc/model.gguf?download=true"
            ),
        );
        assert_eq!(
            apply_download_mirror(HUGGINGFACE_URL, DownloadMirror::GhProxy),
            None
        );
        assert_eq!(
            apply_download_mirror(GITHUB_URL, DownloadMirror::HfMirror),
            None
        );
        assert_eq!(
            apply_download_mirror(MODELSCOPE_URL, DownloadMirror::Auto),
            None
        );
    }

    #[test]
    fn candidates_auto_chains_direct_mirrors_and_alternate() {
        assert_eq!(
            download_candidates(
                GITHUB_URL,
                DownloadMirror::Auto,
                Some("https://modelscope.cn/m")
            ),
            vec![
                GITHUB_URL.to_string(),
                format!("{GHPROXY_PREFIX}{GITHUB_URL}"),
                format!("{GHNET_PREFIX}{GITHUB_URL}"),
                "https://modelscope.cn/m".to_string(),
            ],
        );
        assert_eq!(
            download_candidates(
                HUGGINGFACE_URL,
                DownloadMirror::Auto,
                Some("https://www.modelscope.cn/models/org/repo/resolve/master/model.gguf"),
            ),
            vec![
                HUGGINGFACE_URL.to_string(),
                "https://www.modelscope.cn/models/org/repo/resolve/master/model.gguf".to_string(),
                "https://hf-mirror.com/ggml-org/Qwen3-ASR-0.6B-GGUF/resolve/abc/model.gguf?download=true".to_string(),
            ],
        );
        assert_eq!(
            download_candidates(HUGGINGFACE_URL, DownloadMirror::Auto, None),
            vec![
                HUGGINGFACE_URL.to_string(),
                "https://hf-mirror.com/ggml-org/Qwen3-ASR-0.6B-GGUF/resolve/abc/model.gguf?download=true".to_string(),
            ],
        );
    }

    #[test]
    fn candidates_explicit_mirror_prioritizes_selected_mirror() {
        assert_eq!(
            download_candidates(GITHUB_URL, DownloadMirror::GhProxy, None),
            vec![
                format!("{GHPROXY_PREFIX}{GITHUB_URL}"),
                GITHUB_URL.to_string(),
                format!("{GHNET_PREFIX}{GITHUB_URL}"),
            ],
        );
        assert_eq!(
            download_candidates(HUGGINGFACE_URL, DownloadMirror::HfMirror, None),
            vec![
                "https://hf-mirror.com/ggml-org/Qwen3-ASR-0.6B-GGUF/resolve/abc/model.gguf?download=true".to_string(),
                HUGGINGFACE_URL.to_string(),
            ],
        );
    }

    #[test]
    fn candidates_direct_keeps_only_alternate() {
        assert_eq!(
            download_candidates(
                GITHUB_URL,
                DownloadMirror::Direct,
                Some("https://modelscope.cn/m")
            ),
            vec![
                GITHUB_URL.to_string(),
                "https://modelscope.cn/m".to_string()
            ],
        );
    }

    #[test]
    fn candidates_skip_alternate_for_modelscope_and_dedupe() {
        assert_eq!(
            download_candidates(MODELSCOPE_URL, DownloadMirror::Auto, Some(MODELSCOPE_URL)),
            vec![MODELSCOPE_URL.to_string()],
        );
        assert_eq!(
            download_candidates(GITHUB_URL, DownloadMirror::Auto, Some(GITHUB_URL)),
            vec![
                GITHUB_URL.to_string(),
                format!("{GHPROXY_PREFIX}{GITHUB_URL}"),
                format!("{GHNET_PREFIX}{GITHUB_URL}"),
            ],
        );
    }
}
