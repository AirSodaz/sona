use serde::{Deserialize, Serialize};
use serde_json::Value;

use sona_core::network::{
    GitHubMirrorStrategy, HuggingFaceMirrorStrategy, MeteredDownloadPolicy, MirrorPreferences,
    NetworkProxyConfig, set_global_network_proxy_config,
};
use sona_model_downloads::probe_proxy_connection_with_options;
pub use sona_model_downloads::{NetworkStatusSnapshot, detect_metered_network};

#[derive(Clone, Debug)]
pub struct ProxyAwareHttpClient {
    allow_invalid_certs: bool,
    user_agent: &'static str,
    connect_timeout: std::time::Duration,
    timeout: std::time::Duration,
    cached: std::sync::Arc<std::sync::RwLock<(u64, reqwest::Client)>>,
}

impl ProxyAwareHttpClient {
    pub fn build(
        allow_invalid_certs: bool,
        user_agent: &'static str,
        connect_timeout: std::time::Duration,
        timeout: std::time::Duration,
    ) -> Result<Self, String> {
        let generation = sona_core::network::network_proxy_generation();
        let initial =
            Self::build_client(allow_invalid_certs, user_agent, connect_timeout, timeout)?;
        Ok(Self {
            allow_invalid_certs,
            user_agent,
            connect_timeout,
            timeout,
            cached: std::sync::Arc::new(std::sync::RwLock::new((generation, initial))),
        })
    }

    fn build_client(
        allow_invalid_certs: bool,
        user_agent: &'static str,
        connect_timeout: std::time::Duration,
        timeout: std::time::Duration,
    ) -> Result<reqwest::Client, String> {
        let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                return attempt.error("too many redirects");
            }
            let Some(origin) = attempt.previous().first() else {
                return attempt.follow();
            };
            let prev = attempt.previous().last().unwrap_or(origin);
            let next = attempt.url();
            let same_host = origin
                .host_str()
                .zip(next.host_str())
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
            if !same_host {
                // Stop cross-origin redirects so custom auth headers (X-Emby-Token,
                // X-MediaBrowser-Token, X-Emby-Authorization) are never sent to third-party hosts.
                return attempt.stop();
            }
            let is_downgrade = (origin.scheme().eq_ignore_ascii_case("https")
                || prev.scheme().eq_ignore_ascii_case("https"))
                && next.scheme().eq_ignore_ascii_case("http");
            if is_downgrade {
                return attempt.stop();
            }
            let same_origin_or_upgrade = (origin.scheme().eq_ignore_ascii_case(next.scheme())
                && origin.port_or_known_default() == next.port_or_known_default())
                || (origin.scheme().eq_ignore_ascii_case("http")
                    && next.scheme().eq_ignore_ascii_case("https")
                    && origin.port().is_none()
                    && next.port().is_none());
            if same_origin_or_upgrade {
                attempt.follow()
            } else {
                attempt.stop()
            }
        });
        let builder = reqwest::Client::builder()
            .redirect(redirect_policy)
            .connect_timeout(connect_timeout)
            .timeout(timeout)
            .user_agent(user_agent)
            .danger_accept_invalid_certs(allow_invalid_certs);
        let proxy_cfg = sona_core::network::global_network_proxy_config();
        let builder = sona_core::apply_network_proxy_to_reqwest_builder!(builder, &proxy_cfg)
            .map_err(|err| sona_core::network::sanitize_proxy_error_text(&err, &proxy_cfg))?;
        builder.build().map_err(|err| {
            sona_core::network::sanitize_proxy_error_text(&err.to_string(), &proxy_cfg)
        })
    }

    pub fn get(&self) -> Result<reqwest::Client, String> {
        let generation = sona_core::network::network_proxy_generation();
        if let Ok(guard) = self.cached.read()
            && guard.0 == generation
        {
            return Ok(guard.1.clone());
        }
        let rebuilt = Self::build_client(
            self.allow_invalid_certs,
            self.user_agent,
            self.connect_timeout,
            self.timeout,
        )?;
        if let Ok(mut guard) = self.cached.write() {
            *guard = (generation, rebuilt.clone());
        }
        Ok(rebuilt)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyTestResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub tested_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Extracts unified network settings (`NetworkProxyConfig`, `MirrorPreferences`,
/// `MeteredDownloadPolicy`) from a persisted config JSON object, with legacy
/// `modelDownloadMirror` fallback.
pub fn extract_network_settings_from_config(
    config: Option<&Value>,
) -> (NetworkProxyConfig, MirrorPreferences, MeteredDownloadPolicy) {
    let Some(obj) = config.and_then(Value::as_object) else {
        return (
            NetworkProxyConfig::default(),
            MirrorPreferences::default(),
            MeteredDownloadPolicy::default(),
        );
    };

    let proxy = obj
        .get("networkProxy")
        .and_then(|value| serde_json::from_value::<NetworkProxyConfig>(value.clone()).ok())
        .unwrap_or_default();

    let legacy = obj
        .get("modelDownloadMirror")
        .and_then(Value::as_str)
        .map(MirrorPreferences::from_legacy_mirror);

    let github_mirror = obj
        .get("githubMirror")
        .and_then(Value::as_str)
        .map(GitHubMirrorStrategy::parse)
        .unwrap_or_else(|| {
            legacy
                .as_ref()
                .map_or(GitHubMirrorStrategy::Auto, |p| p.github_mirror)
        });

    let github_custom_mirror_url = obj
        .get("githubCustomMirrorUrl")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let huggingface_mirror = obj
        .get("huggingfaceMirror")
        .and_then(Value::as_str)
        .map(HuggingFaceMirrorStrategy::parse)
        .unwrap_or_else(|| {
            legacy
                .as_ref()
                .map_or(HuggingFaceMirrorStrategy::Auto, |p| p.huggingface_mirror)
        });

    let huggingface_custom_mirror_url = obj
        .get("huggingfaceCustomMirrorUrl")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let metered_policy = obj
        .get("meteredDownloadPolicy")
        .and_then(Value::as_str)
        .map(MeteredDownloadPolicy::parse)
        .unwrap_or_default();

    (
        proxy,
        MirrorPreferences {
            github_mirror,
            github_custom_mirror_url,
            huggingface_mirror,
            huggingface_custom_mirror_url,
        },
        metered_policy,
    )
}

/// Synchronizes the process-wide Rust HTTP proxy state from an app config JSON value.
pub fn sync_global_network_proxy_from_config(config: Option<&Value>) {
    let (proxy, _, _) = extract_network_settings_from_config(config);
    let effective = proxy.normalized_for_storage().unwrap_or(proxy);
    set_global_network_proxy_config(effective);
}

/// Updates only the proxy setting when a single `set_app_setting("networkProxy", ...)` fires.
pub fn sync_global_network_proxy_value(value: &Value) {
    if let Ok(proxy) = serde_json::from_value::<NetworkProxyConfig>(value.clone()) {
        let effective = proxy.normalized_for_storage().unwrap_or(proxy);
        set_global_network_proxy_config(effective);
    }
}

/// Tests connectivity through the provided [`NetworkProxyConfig`] against a target URL.
/// Rejects local/LAN target URLs at the IPC boundary.
pub async fn test_network_proxy(
    proxy: NetworkProxyConfig,
    target_url: Option<String>,
) -> ProxyTestResult {
    let result = probe_proxy_connection_with_options(&proxy, target_url.as_deref(), true).await;
    ProxyTestResult {
        ok: result.ok,
        latency_ms: result.latency_ms,
        tested_url: result.tested_url,
        error: result.error,
    }
}
