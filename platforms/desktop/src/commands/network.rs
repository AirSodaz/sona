use serde::Serialize;
use std::sync::{Arc, Mutex};
use tauri::State;
use tauri_plugin_updater::UpdaterExt;

use sona_core::network::{
    GitHubMirrorStrategy, MirrorPreferences, NetworkProxyConfig, ResolvedProxyPlan,
    detect_download_source, env_proxy_url_for_reqwest, global_network_proxy_config,
    resolve_download_candidates, sanitize_proxy_error_text, should_bypass_url,
};
use sona_core::runtime::app_update::{
    DEFAULT_UPDATER_PUBKEY, UpdateChannel, updater_endpoint_for_channel,
};
use sona_model_downloads::{
    DownloadClient, download_bytes_from_candidates, reorder_candidates_for_preferences,
    verify_update_signature,
};

use crate::platform::network::{
    NetworkStatusSnapshot, ProxyTestResult, detect_metered_network,
    extract_network_settings_from_config, test_network_proxy as run_proxy_test,
};
use crate::services::DesktopServices;

#[derive(Default)]
pub struct PendingAppUpdateState {
    pending: Mutex<Option<tauri_plugin_updater::Update>>,
}

impl PendingAppUpdateState {
    fn set(&self, update: Option<tauri_plugin_updater::Update>) {
        if let Ok(mut guard) = self.pending.lock() {
            *guard = update;
        }
    }

    fn get(&self) -> Option<tauri_plugin_updater::Update> {
        self.pending.lock().ok().and_then(|guard| guard.clone())
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateCheckDto {
    pub available: bool,
    pub current_version: String,
    pub version: Option<String>,
    pub date: Option<String>,
    pub body: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "event", content = "data")]
pub enum AppUpdateDownloadEvent {
    #[serde(rename_all = "camelCase")]
    Started {
        content_length: Option<u64>,
    },
    #[serde(rename_all = "camelCase")]
    Progress {
        chunk_length: usize,
    },
    Finished,
}

const MAX_UPDATE_PACKAGE_BYTES: usize = 512 * 1024 * 1024;
const MAX_UPDATE_PREALLOC_BYTES: usize = 64 * 1024 * 1024;

fn current_update_channel() -> Result<UpdateChannel, String> {
    let channel = option_env!("SONA_BUILD_CHANNEL")
        .unwrap_or("dev")
        .trim()
        .to_ascii_lowercase();
    match channel.as_str() {
        "nightly" => Ok(UpdateChannel::Nightly),
        "stable" => Ok(UpdateChannel::Stable),
        other => Err(format!(
            "Auto-update is disabled for {other} builds. Please download an official release from https://github.com/AirSodaz/sona/releases"
        )),
    }
}

fn resolve_updater_network_options(
    services: &DesktopServices,
    github_mirror_override: Option<String>,
    github_custom_url_override: Option<String>,
    proxy_override: Option<NetworkProxyConfig>,
) -> (MirrorPreferences, NetworkProxyConfig) {
    let loaded = services.config.load().ok().flatten();
    let (cfg_proxy, mut cfg_mirrors, _) = extract_network_settings_from_config(loaded.as_ref());

    if let Some(mirror) = github_mirror_override {
        cfg_mirrors.github_mirror = GitHubMirrorStrategy::parse(&mirror);
    }
    if let Some(custom_url) = github_custom_url_override {
        let trimmed = custom_url.trim();
        cfg_mirrors.github_custom_mirror_url = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }

    let proxy = proxy_override.unwrap_or(cfg_proxy);
    (cfg_mirrors, proxy)
}

#[tauri::command]
pub async fn get_network_status() -> NetworkStatusSnapshot {
    detect_metered_network().await
}

#[tauri::command]
pub async fn test_network_proxy(
    proxy: NetworkProxyConfig,
    target_url: Option<String>,
) -> ProxyTestResult {
    run_proxy_test(proxy, target_url).await
}

#[tauri::command]
pub async fn check_app_update_with_network(
    app: tauri::AppHandle,
    services: State<'_, DesktopServices>,
    pending: State<'_, PendingAppUpdateState>,
    github_mirror: Option<String>,
    github_custom_mirror_url: Option<String>,
    proxy: Option<NetworkProxyConfig>,
) -> Result<AppUpdateCheckDto, String> {
    let (mirror_prefs, proxy_cfg) =
        resolve_updater_network_options(&services, github_mirror, github_custom_mirror_url, proxy);

    let channel = current_update_channel()?;
    let base_endpoint = updater_endpoint_for_channel(channel);
    let raw_candidates = resolve_download_candidates(base_endpoint, &mirror_prefs, None);
    let ordered_candidates = if proxy_cfg == global_network_proxy_config() {
        reorder_candidates_for_preferences(
            detect_download_source(base_endpoint),
            &mirror_prefs,
            &raw_candidates,
        )
    } else {
        raw_candidates
    };
    let candidate_urls: Vec<reqwest::Url> = ordered_candidates
        .into_iter()
        .filter_map(|raw| reqwest::Url::parse(&raw).ok())
        .collect();

    let mut builder = app
        .updater_builder()
        .timeout(std::time::Duration::from_secs(12));
    if !candidate_urls.is_empty() {
        builder = builder
            .endpoints(candidate_urls.clone())
            .map_err(|e| sanitize_proxy_error_text(&e.to_string(), &proxy_cfg))?;
    }

    match proxy_cfg
        .resolve_plan()
        .map_err(|e| sanitize_proxy_error_text(&e.to_string(), &proxy_cfg))?
    {
        ResolvedProxyPlan::System => {}
        ResolvedProxyPlan::Env => {
            // `UpdaterBuilder` only accepts a single proxy URL rather than per-request `Proxy::custom`.
            let env_proxy = candidate_urls
                .iter()
                .find_map(|url| env_proxy_url_for_reqwest(url.as_str()));
            if let Some(raw_proxy) = env_proxy {
                let url = reqwest::Url::parse(&raw_proxy)
                    .map_err(|e| sanitize_proxy_error_text(&e.to_string(), &proxy_cfg))?;
                builder = builder.proxy(url);
            } else {
                builder = builder.no_proxy();
            }
        }
        ResolvedProxyPlan::Direct => {
            builder = builder.no_proxy();
        }
        ResolvedProxyPlan::Custom {
            proxy_url,
            username,
            password,
            ..
        } => {
            if !candidate_urls.is_empty()
                && candidate_urls.iter().all(|u| should_bypass_url(u.as_str()))
            {
                builder = builder.no_proxy();
            } else {
                let mut url = reqwest::Url::parse(&proxy_url)
                    .map_err(|e| sanitize_proxy_error_text(&e.to_string(), &proxy_cfg))?;
                if let Some(user) = username.as_deref() {
                    let _ = url.set_username(user);
                    let _ = url.set_password(password.as_deref());
                }
                builder = builder.proxy(url);
            }
        }
    }

    let updater = builder
        .build()
        .map_err(|e| sanitize_proxy_error_text(&e.to_string(), &proxy_cfg))?;
    let update = updater
        .check()
        .await
        .map_err(|e| sanitize_proxy_error_text(&e.to_string(), &proxy_cfg))?;
    let current_version = app.package_info().version.to_string();

    if let Some(found) = update {
        let dto = AppUpdateCheckDto {
            available: true,
            current_version: found.current_version.clone(),
            version: Some(found.version.clone()),
            date: found.date.map(|d| d.to_string()),
            body: found.body.clone(),
        };
        pending.set(Some(found));
        Ok(dto)
    } else {
        pending.set(None);
        Ok(AppUpdateCheckDto {
            available: false,
            current_version,
            version: None,
            date: None,
            body: None,
        })
    }
}

#[tauri::command]
pub async fn download_and_install_app_update(
    services: State<'_, DesktopServices>,
    pending: State<'_, PendingAppUpdateState>,
    on_event: tauri::ipc::Channel<AppUpdateDownloadEvent>,
    github_mirror: Option<String>,
    github_custom_mirror_url: Option<String>,
    proxy: Option<NetworkProxyConfig>,
) -> Result<(), String> {
    let update = pending.get().ok_or_else(|| {
        "No pending update available. Please check for updates first.".to_string()
    })?;

    let (mirror_prefs, proxy_cfg) =
        resolve_updater_network_options(&services, github_mirror, github_custom_mirror_url, proxy);

    let candidates = resolve_download_candidates(update.download_url.as_str(), &mirror_prefs, None);
    let source = detect_download_source(update.download_url.as_str());
    let client = DownloadClient::from_proxy_config(&proxy_cfg)
        .map_err(|e| sanitize_proxy_error_text(&e.to_string(), &proxy_cfg))?;

    let bytes = download_bytes_from_candidates(
        &client,
        source,
        &mirror_prefs,
        &candidates,
        MAX_UPDATE_PACKAGE_BYTES,
        MAX_UPDATE_PREALLOC_BYTES,
        Arc::new(tokio::sync::Notify::new()),
        |content_length| {
            let _ = on_event.send(AppUpdateDownloadEvent::Started { content_length });
        },
        |chunk_length| {
            let _ = on_event.send(AppUpdateDownloadEvent::Progress { chunk_length });
        },
        |buffer| verify_update_signature(buffer, &update.signature, DEFAULT_UPDATER_PUBKEY),
    )
    .await
    .map_err(|e| sanitize_proxy_error_text(&e.to_string(), &proxy_cfg))?;

    let _ = on_event.send(AppUpdateDownloadEvent::Finished);
    update.install(&bytes).map_err(|e| e.to_string())
}
