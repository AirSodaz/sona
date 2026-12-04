use futures_util::StreamExt;
use serde::Serialize;
use std::sync::Mutex;
use tauri::State;
use tauri_plugin_updater::UpdaterExt;

use sona_core::network::{
    GitHubMirrorStrategy, MirrorPreferences, NetworkProxyConfig, ResolvedProxyPlan,
    env_proxy_url_for_reqwest, resolve_download_candidates, sanitize_proxy_error_text,
    should_bypass_url,
};
use sona_core::runtime::app_update::{
    DEFAULT_UPDATER_PUBKEY, UpdateChannel, updater_endpoint_for_channel,
};
use sona_core::runtime::logging::redacted_endpoint;
use sona_model_downloads::{DownloadClient, verify_update_signature};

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
    let candidate_urls: Vec<reqwest::Url> =
        resolve_download_candidates(base_endpoint, &mirror_prefs, None)
            .into_iter()
            .filter_map(|raw| reqwest::Url::parse(&raw).ok())
            .collect();

    let mut builder = app
        .updater_builder()
        .timeout(std::time::Duration::from_secs(30));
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
    let client = DownloadClient::from_proxy_config(&proxy_cfg)
        .map_err(|e| sanitize_proxy_error_text(&e.to_string(), &proxy_cfg))?;

    let mut last_error: Option<String> = None;
    let mut verified_bytes: Option<Vec<u8>> = None;
    const MAX_ATTEMPTS_PER_CANDIDATE: usize = 3;

    'candidates: for candidate in &candidates {
        let safe_candidate = redacted_endpoint(candidate);
        for attempt in 1..=MAX_ATTEMPTS_PER_CANDIDATE {
            let response = match client.http_client().get(candidate).send().await {
                Ok(resp) => resp,
                Err(err) => {
                    last_error = Some(sanitize_proxy_error_text(
                        &err.without_url().to_string(),
                        &proxy_cfg,
                    ));
                    if attempt < MAX_ATTEMPTS_PER_CANDIDATE {
                        tokio::time::sleep(std::time::Duration::from_millis(500 * attempt as u64))
                            .await;
                    }
                    continue;
                }
            };

            if !response.status().is_success() {
                last_error = Some(format!("HTTP {} from {safe_candidate}", response.status()));
                if (response.status().is_server_error()
                    || response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS)
                    && attempt < MAX_ATTEMPTS_PER_CANDIDATE
                {
                    tokio::time::sleep(std::time::Duration::from_millis(500 * attempt as u64))
                        .await;
                    continue;
                }
                continue 'candidates;
            }

            let content_length = response.content_length();
            if let Some(len) = content_length
                && len > MAX_UPDATE_PACKAGE_BYTES as u64
            {
                last_error = Some(format!(
                    "Update package from {safe_candidate} exceeds maximum size ({len} bytes)"
                ));
                continue 'candidates;
            }
            let _ = on_event.send(AppUpdateDownloadEvent::Started { content_length });

            let prealloc = content_length
                .and_then(|len| usize::try_from(len).ok())
                .map_or(0, |len| len.min(MAX_UPDATE_PREALLOC_BYTES));
            let mut buffer = Vec::with_capacity(prealloc);
            let mut stream = response.bytes_stream();
            let mut stream_err = None;
            while let Some(chunk) = stream.next().await {
                match chunk {
                    Ok(bytes) => {
                        let len = bytes.len();
                        if buffer.len().saturating_add(len) > MAX_UPDATE_PACKAGE_BYTES {
                            stream_err = Some(format!(
                                "Update package from {safe_candidate} exceeded maximum allowed size"
                            ));
                            break;
                        }
                        buffer.extend_from_slice(&bytes);
                        let _ =
                            on_event.send(AppUpdateDownloadEvent::Progress { chunk_length: len });
                    }
                    Err(err) => {
                        stream_err = Some(sanitize_proxy_error_text(
                            &err.without_url().to_string(),
                            &proxy_cfg,
                        ));
                        break;
                    }
                }
            }
            if let Some(err) = stream_err {
                last_error = Some(err);
                if attempt < MAX_ATTEMPTS_PER_CANDIDATE {
                    tokio::time::sleep(std::time::Duration::from_millis(500 * attempt as u64))
                        .await;
                }
                continue;
            }

            if let Err(err) =
                verify_update_signature(&buffer, &update.signature, DEFAULT_UPDATER_PUBKEY)
            {
                last_error = Some(sanitize_proxy_error_text(&err.to_string(), &proxy_cfg));
                continue 'candidates;
            }

            verified_bytes = Some(buffer);
            break 'candidates;
        }
    }

    let bytes = verified_bytes.ok_or_else(|| {
        last_error.unwrap_or_else(|| "Failed to download update package".to_string())
    })?;

    let _ = on_event.send(AppUpdateDownloadEvent::Finished);
    update.install(&bytes).map_err(|e| e.to_string())
}
