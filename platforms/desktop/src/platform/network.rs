use serde::{Deserialize, Serialize};
use serde_json::Value;

use sona_core::network::{
    GitHubMirrorStrategy, HuggingFaceMirrorStrategy, MeteredDownloadPolicy, MirrorPreferences,
    NetworkProxyConfig, set_global_network_proxy_config,
};
use sona_model_downloads::probe_proxy_connection;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkStatusSnapshot {
    pub is_metered: bool,
    pub source: String,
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
    set_global_network_proxy_config(proxy);
}

/// Updates only the proxy setting when a single `set_app_setting("networkProxy", ...)` fires.
pub fn sync_global_network_proxy_value(value: &Value) {
    if let Ok(proxy) = serde_json::from_value::<NetworkProxyConfig>(value.clone()) {
        set_global_network_proxy_config(proxy);
    }
}

/// Detects whether the current active OS network connection is metered.
#[must_use]
pub fn detect_metered_network() -> NetworkStatusSnapshot {
    #[cfg(target_os = "windows")]
    {
        detect_windows_metered_network()
    }
    #[cfg(target_os = "linux")]
    {
        detect_linux_metered_network()
    }
    #[cfg(target_os = "macos")]
    {
        NetworkStatusSnapshot {
            is_metered: false,
            source: "macos".to_string(),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        NetworkStatusSnapshot {
            is_metered: false,
            source: "unknown".to_string(),
        }
    }
}

#[cfg(target_os = "windows")]
fn detect_windows_metered_network() -> NetworkStatusSnapshot {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};

    let metered =
        (|| -> windows::core::Result<bool> {
            let profile = NetworkInformation::GetInternetConnectionProfile()?;
            let cost = profile.GetConnectionCost()?;
            let cost_type = cost.NetworkCostType()?;
            let roaming = cost.Roaming().unwrap_or(false);
            Ok(roaming
                || cost_type == NetworkCostType::Fixed
                || cost_type == NetworkCostType::Variable)
        })()
        .unwrap_or(false);

    NetworkStatusSnapshot {
        is_metered: metered,
        source: "windows".to_string(),
    }
}

#[cfg(target_os = "linux")]
fn detect_linux_metered_network() -> NetworkStatusSnapshot {
    let output = std::process::Command::new("busctl")
        .args([
            "get-property",
            "org.freedesktop.NetworkManager",
            "/org/freedesktop/NetworkManager",
            "org.freedesktop.NetworkManager",
            "Metered",
        ])
        .output();

    if let Ok(out) = output
        && out.status.success()
    {
        let stdout = String::from_utf8_lossy(&out.stdout);
        // NetworkManager NM_METERED: 1 = YES, 3 = GUESS_YES
        let metered = stdout
            .split_whitespace()
            .last()
            .is_some_and(|val| val == "1" || val == "3");
        return NetworkStatusSnapshot {
            is_metered: metered,
            source: "linux".to_string(),
        };
    }

    NetworkStatusSnapshot {
        is_metered: false,
        source: "unknown".to_string(),
    }
}

/// Tests connectivity through the provided [`NetworkProxyConfig`] against a target URL.
pub async fn test_network_proxy(
    proxy: NetworkProxyConfig,
    target_url: Option<String>,
) -> ProxyTestResult {
    let result = probe_proxy_connection(&proxy, target_url.as_deref()).await;
    ProxyTestResult {
        ok: result.ok,
        latency_ms: result.latency_ms,
        tested_url: result.tested_url,
        error: result.error,
    }
}
