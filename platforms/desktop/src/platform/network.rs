pub use sona_desktop_runtime::network::{
    NetworkStatusSnapshot, ProxyTestResult, detect_metered_network,
    extract_network_settings_from_config, sync_global_network_proxy_from_config,
    sync_global_network_proxy_value, test_network_proxy,
};

/// Tauri host compatibility wrapper preserving `Result<_, String>` for legacy
/// Emby client callers while delegating to `sona_desktop_runtime`.
#[derive(Clone, Debug)]
pub struct ProxyAwareHttpClient(sona_desktop_runtime::network::ProxyAwareHttpClient);

impl ProxyAwareHttpClient {
    pub fn build(
        allow_invalid_certs: bool,
        user_agent: &'static str,
        connect_timeout: std::time::Duration,
        timeout: std::time::Duration,
    ) -> Result<Self, String> {
        sona_desktop_runtime::network::ProxyAwareHttpClient::build(
            allow_invalid_certs,
            user_agent,
            connect_timeout,
            timeout,
        )
        .map(Self)
        .map_err(|err| err.to_string())
    }

    pub fn get(&self) -> Result<reqwest::Client, String> {
        self.0.get().map_err(|err| err.to_string())
    }
}
