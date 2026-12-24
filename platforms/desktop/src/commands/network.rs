use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Manager, State};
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

struct StagedAppUpdate {
    update: tauri_plugin_updater::Update,
    package_path: PathBuf,
    version: String,
}

#[derive(Default)]
pub struct PendingAppUpdateState {
    pending: Mutex<Option<tauri_plugin_updater::Update>>,
    staged: Mutex<Option<StagedAppUpdate>>,
    applying: AtomicBool,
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

    fn staged_version(&self) -> Option<String> {
        self.staged
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|s| s.version.clone()))
    }

    fn set_staged(&self, next: Option<StagedAppUpdate>) {
        let old_path = self.staged.lock().ok().and_then(|mut guard| {
            let previous = std::mem::replace(&mut *guard, next);
            previous.map(|s| s.package_path)
        });
        let current_path = self
            .staged
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|s| s.package_path.clone()));
        if let Some(path) = old_path
            && current_path.as_deref() != Some(path.as_path())
        {
            let _ = std::fs::remove_file(path);
        }
        self.applying.store(false, Ordering::SeqCst);
    }

    fn clear_staged(&self) {
        self.set_staged(None);
    }

    fn staged_snapshot(&self) -> Option<(tauri_plugin_updater::Update, PathBuf)> {
        self.staged.lock().ok().and_then(|guard| {
            guard
                .as_ref()
                .map(|s| (s.update.clone(), s.package_path.clone()))
        })
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateDownloadResult {
    pub install_deferred: bool,
}

const PENDING_UPDATE_DIR_NAME: &str = "pending-update";

pub fn should_defer_update_install() -> bool {
    #[cfg(target_os = "windows")]
    {
        true
    }
    #[cfg(target_os = "linux")]
    {
        matches!(
            tauri::utils::platform::bundle_type(),
            Some(tauri::utils::platform::BundleType::Deb | tauri::utils::platform::BundleType::Rpm)
        )
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        false
    }
}

fn sanitize_version_for_filename(version: &str) -> String {
    let sanitized: String = version
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.is_empty() {
        "update".to_string()
    } else {
        sanitized
    }
}

fn cleanup_stale_pending_updates_in(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let res = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        if let Err(err) = res {
            log::warn!(
                "[Updater] Failed to remove stale staged file {}: {err}",
                path.display()
            );
        }
    }
}

pub fn cleanup_stale_pending_updates(app: &tauri::AppHandle) {
    match app.path().app_cache_dir() {
        Ok(cache_dir) => {
            cleanup_stale_pending_updates_in(&cache_dir.join(PENDING_UPDATE_DIR_NAME));
        }
        Err(err) => {
            log::warn!("[Updater] Failed to resolve cache dir for cleanup: {err}");
        }
    }
}

fn write_staged_package(dir: &Path, version: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Failed to create staging dir: {e}"))?;
    cleanup_stale_pending_updates_in(dir);

    let file_name = format!("{}.pkg", sanitize_version_for_filename(version));
    let target_path = dir.join(&file_name);
    let tmp_path = dir.join(format!("{file_name}.tmp"));

    if let Err(err) = std::fs::write(&tmp_path, bytes) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("Failed to write staged update package: {err}"));
    }
    if let Err(err) = std::fs::rename(&tmp_path, &target_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("Failed to finalize staged update package: {err}"));
    }
    Ok(target_path)
}

fn apply_staged_update_inner(
    pending: &PendingAppUpdateState,
    restart_after_install: bool,
) -> Result<bool, String> {
    let Some((update, package_path)) = pending.staged_snapshot() else {
        return Ok(false);
    };

    if pending
        .applying
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Ok(false);
    }

    let bytes = match std::fs::read(&package_path) {
        Ok(data) => data,
        Err(err) => {
            pending.applying.store(false, Ordering::SeqCst);
            return Err(format!(
                "Failed to read staged update package {}: {err}",
                package_path.display()
            ));
        }
    };

    if let Err(err) = update
        .restart_after_install(restart_after_install)
        .install(&bytes)
    {
        pending.applying.store(false, Ordering::SeqCst);
        return Err(err.to_string());
    }

    // Reached on platforms where install() returns without exiting (e.g. Linux deb/rpm).
    let _ = std::fs::remove_file(&package_path);
    pending.clear_staged();
    Ok(true)
}

pub fn apply_staged_update_on_exit(app: &tauri::AppHandle) {
    let Some(pending) = app.try_state::<PendingAppUpdateState>() else {
        return;
    };
    if let Err(err) = apply_staged_update_inner(&pending, false) {
        log::error!("[Updater] Failed to apply staged update on exit: {err}");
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
        if pending.staged_version().as_deref() != Some(found.version.as_str()) {
            pending.clear_staged();
        }
        pending.set(Some(found));
        Ok(dto)
    } else {
        pending.set(None);
        pending.clear_staged();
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
    app: tauri::AppHandle,
    services: State<'_, DesktopServices>,
    pending: State<'_, PendingAppUpdateState>,
    on_event: tauri::ipc::Channel<AppUpdateDownloadEvent>,
    github_mirror: Option<String>,
    github_custom_mirror_url: Option<String>,
    proxy: Option<NetworkProxyConfig>,
) -> Result<AppUpdateDownloadResult, String> {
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

    if should_defer_update_install() {
        update.verify(&bytes).map_err(|e| e.to_string())?;
        let staging_dir = app
            .path()
            .app_cache_dir()
            .map_err(|e| e.to_string())?
            .join(PENDING_UPDATE_DIR_NAME);
        let version = update.version.clone();
        let package_path = tokio::task::spawn_blocking(move || {
            write_staged_package(&staging_dir, &version, &bytes)
        })
        .await
        .map_err(|e| format!("Failed to join staging task: {e}"))??;

        let version = update.version.clone();
        pending.set_staged(Some(StagedAppUpdate {
            update,
            package_path,
            version,
        }));
        let _ = on_event.send(AppUpdateDownloadEvent::Finished);
        return Ok(AppUpdateDownloadResult {
            install_deferred: true,
        });
    }

    let _ = on_event.send(AppUpdateDownloadEvent::Finished);
    tokio::task::spawn_blocking(move || update.install(&bytes).map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("Failed to join update install task: {e}"))??;
    Ok(AppUpdateDownloadResult {
        install_deferred: false,
    })
}

#[tauri::command]
pub async fn apply_pending_app_update(
    app: tauri::AppHandle,
    restart_after_install: bool,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let Some(pending) = app.try_state::<PendingAppUpdateState>() else {
            return Ok(());
        };
        apply_staged_update_inner(&pending, restart_after_install).map(|_| ())
    })
    .await
    .map_err(|e| format!("Failed to join staged update install task: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_version_replaces_unsafe_characters() {
        assert_eq!(sanitize_version_for_filename("0.10.14"), "0.10.14");
        assert_eq!(
            sanitize_version_for_filename("1.2.3/..\\beta:1"),
            "1.2.3_.._beta_1"
        );
        assert_eq!(sanitize_version_for_filename(""), "update");
    }

    #[test]
    fn write_and_cleanup_staged_package_replaces_previous_files() {
        let dir = tempfile::tempdir().unwrap();
        let stale = dir.path().join("0.9.0.pkg");
        std::fs::write(&stale, b"old").unwrap();

        let written = write_staged_package(dir.path(), "1.0.0", b"new-payload").unwrap();
        assert!(!stale.exists());
        assert!(written.exists());
        assert_eq!(std::fs::read(&written).unwrap(), b"new-payload");

        cleanup_stale_pending_updates_in(dir.path());
        assert!(!written.exists());
    }

    #[test]
    fn applying_flag_prevents_concurrent_staged_apply() {
        let state = PendingAppUpdateState::default();
        assert!(
            state
                .applying
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
        );
        assert!(
            state
                .applying
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
        );
        state.clear_staged();
        assert!(!state.applying.load(Ordering::SeqCst));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn defers_update_install_on_windows() {
        assert!(should_defer_update_install());
    }
}
