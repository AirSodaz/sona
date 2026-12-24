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
    DEFAULT_UPDATER_PUBKEY, UpdateChannel, compare_versions, updater_endpoint_for_channel,
};
use sona_model_downloads::{
    DownloadClient, DownloadError, PendingUpdateMetadata, cleanup_pending_updates_dir,
    download_update_package_with_callbacks, read_pending_update_metadata,
    record_pending_update_error, reorder_candidates_for_preferences, sanitize_version_for_filename,
    verify_update_package_file, write_pending_update_metadata,
};

use crate::platform::network::{
    NetworkStatusSnapshot, ProxyTestResult, detect_metered_network,
    extract_network_settings_from_config, test_network_proxy as run_proxy_test,
};
use crate::services::DesktopServices;

#[derive(Clone)]
struct StagedAppUpdate {
    update: tauri_plugin_updater::Update,
    staging_dir: PathBuf,
    package_path: PathBuf,
    version: String,
    date: Option<String>,
    body: Option<String>,
    last_apply_error: Option<String>,
}

#[derive(Default)]
pub struct PendingAppUpdateState {
    pending: Mutex<Option<tauri_plugin_updater::Update>>,
    staged: Mutex<Option<StagedAppUpdate>>,
    active_download_cancel: Mutex<Option<Arc<tokio::sync::Notify>>>,
    applying: AtomicBool,
}

struct ActiveDownloadCancelGuard<'a> {
    state: &'a PendingAppUpdateState,
    token: Arc<tokio::sync::Notify>,
}

impl Drop for ActiveDownloadCancelGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.active_download_cancel.lock()
            && guard
                .as_ref()
                .is_some_and(|existing| Arc::ptr_eq(existing, &self.token))
        {
            *guard = None;
        }
    }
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

    fn register_cancel_token(&self) -> (Arc<tokio::sync::Notify>, ActiveDownloadCancelGuard<'_>) {
        let token = Arc::new(tokio::sync::Notify::new());
        if let Ok(mut guard) = self.active_download_cancel.lock() {
            *guard = Some(token.clone());
        }
        let guard = ActiveDownloadCancelGuard {
            state: self,
            token: token.clone(),
        };
        (token, guard)
    }

    fn cancel_active_download(&self) -> bool {
        let token = self
            .active_download_cancel
            .lock()
            .ok()
            .and_then(|guard| guard.clone());
        if let Some(notify) = token {
            notify.notify_waiters();
            true
        } else {
            false
        }
    }

    fn staged_version(&self) -> Option<String> {
        self.staged
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|s| s.version.clone()))
    }

    fn set_staged(&self, next: Option<StagedAppUpdate>) {
        let old_dir = self.staged.lock().ok().and_then(|mut guard| {
            let previous = std::mem::replace(&mut *guard, next);
            previous.map(|s| s.staging_dir)
        });
        let has_current = self.staged.lock().ok().is_some_and(|guard| guard.is_some());
        if !has_current && let Some(dir) = old_dir {
            cleanup_pending_updates_dir(&dir);
        }
        self.applying.store(false, Ordering::SeqCst);
    }

    fn clear_staged(&self, fallback_dir: Option<&Path>) {
        self.set_staged(None);
        if let Some(dir) = fallback_dir {
            cleanup_pending_updates_dir(dir);
        }
    }

    fn staged_snapshot(&self) -> Option<StagedAppUpdate> {
        self.staged.lock().ok().and_then(|guard| guard.clone())
    }

    fn record_apply_error(&self, error: &str) {
        if let Ok(mut guard) = self.staged.lock()
            && let Some(staged) = guard.as_mut()
        {
            staged.last_apply_error = Some(error.to_string());
        }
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
#[serde(rename_all = "camelCase")]
pub struct PendingAppUpdateDto {
    pub version: String,
    pub current_version: String,
    pub date: Option<String>,
    pub body: Option<String>,
    pub install_deferred: bool,
    pub last_apply_error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateDownloadResult {
    pub install_deferred: bool,
    pub cancelled: bool,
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
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
    },
    Verifying,
    Finished,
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

pub fn should_apply_on_exit() -> bool {
    cfg!(target_os = "windows")
}

fn pending_updates_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_cache_dir()
        .map(|dir| dir.join(PENDING_UPDATE_DIR_NAME))
        .map_err(|e| e.to_string())
}

fn safe_package_path(dir: &Path, package_file: &str) -> Option<PathBuf> {
    let candidate = Path::new(package_file);
    if candidate.is_absolute()
        || candidate.components().count() != 1
        || candidate.file_name().and_then(|n| n.to_str()) != Some(package_file)
    {
        return None;
    }
    Some(dir.join(candidate))
}

fn apply_staged_update_inner(
    pending: &PendingAppUpdateState,
    restart_after_install: bool,
) -> Result<bool, String> {
    let Some(staged) = pending.staged_snapshot() else {
        return Ok(false);
    };

    if pending
        .applying
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Ok(false);
    }

    let bytes = match std::fs::read(&staged.package_path) {
        Ok(data) => data,
        Err(err) => {
            let msg = format!(
                "Failed to read staged update package {}: {err}",
                staged.package_path.display()
            );
            record_pending_update_error(&staged.staging_dir, msg.clone());
            pending.record_apply_error(&msg);
            pending.applying.store(false, Ordering::SeqCst);
            return Err(msg);
        }
    };

    if let Err(err) = staged
        .update
        .restart_after_install(restart_after_install)
        .install(&bytes)
    {
        let msg = err.to_string();
        record_pending_update_error(&staged.staging_dir, msg.clone());
        pending.record_apply_error(&msg);
        pending.applying.store(false, Ordering::SeqCst);
        return Err(msg);
    }

    // Reached on platforms where install() returns without exiting (e.g. Linux deb/rpm).
    pending.clear_staged(Some(&staged.staging_dir));
    Ok(true)
}

pub fn apply_staged_update_on_exit(app: &tauri::AppHandle) {
    if !should_apply_on_exit() {
        return;
    }
    let Some(pending) = app.try_state::<PendingAppUpdateState>() else {
        return;
    };
    if let Err(err) = apply_staged_update_inner(&pending, false) {
        log::error!("[Updater] Failed to apply staged update on exit: {err}");
    }
}

pub fn restore_or_cleanup_pending_update(app: &tauri::AppHandle) {
    let Ok(dir) = pending_updates_dir(app) else {
        return;
    };
    let Some(metadata) = read_pending_update_metadata(&dir) else {
        cleanup_pending_updates_dir(&dir);
        return;
    };

    let Ok(channel) = current_update_channel() else {
        cleanup_pending_updates_dir(&dir);
        return;
    };
    let current_version = app.package_info().version.to_string();
    if !compare_versions(&current_version, &metadata.version, channel).is_upgrade() {
        cleanup_pending_updates_dir(&dir);
        return;
    }

    let Some(package_path) = safe_package_path(&dir, &metadata.package_file) else {
        cleanup_pending_updates_dir(&dir);
        return;
    };
    if !package_path.is_file() {
        cleanup_pending_updates_dir(&dir);
        return;
    }

    if let Err(err) = verify_update_package_file(&package_path, &metadata.signature, None) {
        log::warn!("[Updater] Removing invalid staged update package: {err}");
        cleanup_pending_updates_dir(&dir);
        return;
    }

    let updater = match app.updater_builder().build() {
        Ok(updater) => updater,
        Err(err) => {
            log::warn!("[Updater] Failed to build updater for staged recovery: {err}");
            return;
        }
    };

    let restored = match updater.restore_update(metadata.raw_json.clone()) {
        Ok(Some(update)) => update,
        Ok(None) => {
            cleanup_pending_updates_dir(&dir);
            return;
        }
        Err(err) => {
            log::warn!("[Updater] Failed to restore staged update metadata: {err}");
            cleanup_pending_updates_dir(&dir);
            return;
        }
    };

    if let Some(pending) = app.try_state::<PendingAppUpdateState>() {
        pending.set_staged(Some(StagedAppUpdate {
            update: restored,
            staging_dir: dir,
            package_path,
            version: metadata.version,
            date: metadata.pub_date,
            body: metadata.body,
            last_apply_error: metadata.last_apply_error,
        }));
    }
}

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
pub fn get_pending_app_update(
    app: tauri::AppHandle,
    pending: State<'_, PendingAppUpdateState>,
) -> Option<PendingAppUpdateDto> {
    let staged = pending.staged_snapshot()?;
    Some(PendingAppUpdateDto {
        version: staged.version,
        current_version: app.package_info().version.to_string(),
        date: staged.date,
        body: staged.body,
        install_deferred: true,
        last_apply_error: staged.last_apply_error,
    })
}

#[tauri::command]
pub fn cancel_app_update_download(pending: State<'_, PendingAppUpdateState>) -> bool {
    pending.cancel_active_download()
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

    let staging_dir = pending_updates_dir(&app).ok();
    if let Some(found) = update {
        let dto = AppUpdateCheckDto {
            available: true,
            current_version: found.current_version.clone(),
            version: Some(found.version.clone()),
            date: found.date.map(|d| d.to_string()),
            body: found.body.clone(),
        };
        if pending.staged_version().as_deref() != Some(found.version.as_str()) {
            pending.clear_staged(staging_dir.as_deref());
        }
        pending.set(Some(found));
        Ok(dto)
    } else {
        pending.set(None);
        pending.clear_staged(staging_dir.as_deref());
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
    let client = DownloadClient::from_proxy_config(&proxy_cfg)
        .map_err(|e| sanitize_proxy_error_text(&e.to_string(), &proxy_cfg))?;

    let staging_dir = pending_updates_dir(&app)?;
    pending.clear_staged(Some(&staging_dir));
    let package_file = format!("{}.pkg", sanitize_version_for_filename(&update.version));
    let target_file = staging_dir.join(&package_file);

    let (cancel_notify, _cancel_guard) = pending.register_cancel_token();
    let started = Arc::new(AtomicBool::new(false));
    let progress_channel = on_event.clone();
    let verifying_channel = on_event.clone();

    let download_result = download_update_package_with_callbacks(
        &client,
        update.download_url.as_str(),
        &target_file,
        &update.signature,
        Some(DEFAULT_UPDATER_PUBKEY),
        &mirror_prefs,
        cancel_notify,
        Some(Box::new(move |downloaded_bytes, total_bytes| {
            let total = (total_bytes > 0).then_some(total_bytes);
            if !started.swap(true, Ordering::SeqCst) {
                let _ = progress_channel.send(AppUpdateDownloadEvent::Started {
                    content_length: total,
                });
            }
            let _ = progress_channel.send(AppUpdateDownloadEvent::Progress {
                downloaded_bytes,
                total_bytes: total,
            });
        })),
        Some(Box::new(move || {
            let _ = verifying_channel.send(AppUpdateDownloadEvent::Verifying);
        })),
    )
    .await;

    match download_result {
        Ok(()) => {}
        Err(DownloadError::Cancelled) => {
            cleanup_pending_updates_dir(&staging_dir);
            return Ok(AppUpdateDownloadResult {
                install_deferred: false,
                cancelled: true,
            });
        }
        Err(err) => {
            cleanup_pending_updates_dir(&staging_dir);
            return Err(sanitize_proxy_error_text(&err.to_string(), &proxy_cfg));
        }
    }

    if should_defer_update_install() {
        let pkg_for_verify = target_file.clone();
        let update_for_verify = update.clone();
        let metadata = PendingUpdateMetadata {
            version: update.version.clone(),
            package_file,
            signature: update.signature.clone(),
            pub_date: update.date.map(|d| d.to_string()),
            body: update.body.clone(),
            last_apply_error: None,
            raw_json: update.raw_json.clone(),
        };
        let dir_for_meta = staging_dir.clone();
        let metadata_for_write = metadata.clone();

        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let bytes = std::fs::read(&pkg_for_verify).map_err(|e| e.to_string())?;
            update_for_verify
                .verify(&bytes)
                .map_err(|e| e.to_string())?;
            write_pending_update_metadata(&dir_for_meta, &metadata_for_write)
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| format!("Failed to join staging verification task: {e}"))??;

        pending.set_staged(Some(StagedAppUpdate {
            update,
            staging_dir,
            package_path: target_file,
            version: metadata.version,
            date: metadata.pub_date,
            body: metadata.body,
            last_apply_error: None,
        }));
        let _ = on_event.send(AppUpdateDownloadEvent::Finished);
        return Ok(AppUpdateDownloadResult {
            install_deferred: true,
            cancelled: false,
        });
    }

    let _ = on_event.send(AppUpdateDownloadEvent::Finished);
    let pkg_for_install = target_file;
    let dir_for_cleanup = staging_dir;
    tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(&pkg_for_install).map_err(|e| e.to_string())?;
        let res = update.install(&bytes).map_err(|e| e.to_string());
        cleanup_pending_updates_dir(&dir_for_cleanup);
        res
    })
    .await
    .map_err(|e| format!("Failed to join update install task: {e}"))??;

    Ok(AppUpdateDownloadResult {
        install_deferred: false,
        cancelled: false,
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
    fn safe_package_path_rejects_traversal_and_absolute_paths() {
        let dir = tempfile::tempdir().unwrap();
        assert!(safe_package_path(dir.path(), "1.0.0.pkg").is_some());
        assert!(safe_package_path(dir.path(), "../evil.pkg").is_none());
        assert!(safe_package_path(dir.path(), "sub/1.0.0.pkg").is_none());
        assert!(safe_package_path(dir.path(), "").is_none());
    }

    #[test]
    fn cancel_active_download_notifies_waiter_and_clears_on_drop() {
        let state = PendingAppUpdateState::default();
        assert!(!state.cancel_active_download());

        {
            let (_token, _guard) = state.register_cancel_token();
            assert!(state.cancel_active_download());
        }

        assert!(!state.cancel_active_download());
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
        state.clear_staged(None);
        assert!(!state.applying.load(Ordering::SeqCst));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn defers_update_install_and_applies_on_exit_on_windows() {
        assert!(should_defer_update_install());
        assert!(should_apply_on_exit());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn does_not_apply_deb_or_rpm_on_exit() {
        assert!(!should_apply_on_exit());
    }
}
