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
    UpdateChannel, compare_versions, updater_endpoint_for_channel,
};
use sona_model_downloads::{
    DownloadCancellation, DownloadClient, DownloadError, MAX_UPDATE_PACKAGE_BYTES,
    PendingUpdateMetadata, cleanup_pending_updates_dir, clear_pending_update_error,
    download_update_package_with_verifier_and_cancellation, read_pending_update_metadata,
    record_pending_update_error, reorder_candidates_for_preferences, sanitize_version_for_filename,
    write_pending_update_metadata,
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

struct ActiveDownloadState {
    cancel: DownloadCancellation,
    cancellable: Arc<AtomicBool>,
}

const UPDATE_PROGRESS_EMIT_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);

struct UpdateProgressThrottle {
    last_emit: Option<std::time::Instant>,
    last_downloaded: u64,
}

impl UpdateProgressThrottle {
    fn new() -> Self {
        Self {
            last_emit: None,
            last_downloaded: 0,
        }
    }

    fn should_emit(&mut self, downloaded: u64, total: u64, now: std::time::Instant) -> bool {
        let is_first = self.last_emit.is_none();
        let is_complete = total > 0 && downloaded >= total && downloaded != self.last_downloaded;
        let restarted = downloaded < self.last_downloaded;
        let interval_elapsed = self.last_emit.is_some_and(|prev| {
            now.saturating_duration_since(prev) >= UPDATE_PROGRESS_EMIT_INTERVAL
        });
        if is_first || is_complete || restarted || interval_elapsed {
            self.last_emit = Some(now);
            self.last_downloaded = downloaded;
            true
        } else {
            false
        }
    }
}

struct StartupRecoveryGate {
    done: Mutex<bool>,
    condvar: std::sync::Condvar,
    notify: tokio::sync::Notify,
}

impl Default for StartupRecoveryGate {
    fn default() -> Self {
        Self {
            done: Mutex::new(true),
            condvar: std::sync::Condvar::new(),
            notify: tokio::sync::Notify::new(),
        }
    }
}

impl StartupRecoveryGate {
    fn begin(&self) {
        if let Ok(mut done) = self.done.lock() {
            *done = false;
        }
    }

    fn complete(&self) {
        if let Ok(mut done) = self.done.lock() {
            *done = true;
        }
        self.condvar.notify_all();
        self.notify.notify_waiters();
    }

    async fn wait_async(&self) {
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.done.lock().map(|guard| *guard).unwrap_or(true) {
                return;
            }
            notified.await;
        }
    }

    fn wait_blocking(&self) {
        let Ok(mut done) = self.done.lock() else {
            return;
        };
        while !*done {
            match self.condvar.wait(done) {
                Ok(next) => done = next,
                Err(_) => return,
            }
        }
    }
}

struct StartupRecoveryGuard {
    app: tauri::AppHandle,
}

impl Drop for StartupRecoveryGuard {
    fn drop(&mut self) {
        if let Some(pending) = self.app.try_state::<PendingAppUpdateState>() {
            pending.finish_startup_recovery();
        }
    }
}

#[derive(Default)]
pub struct PendingAppUpdateState {
    pending: Mutex<Option<tauri_plugin_updater::Update>>,
    staged: Mutex<Option<StagedAppUpdate>>,
    active_download: Mutex<Option<ActiveDownloadState>>,
    lifecycle_lock: Mutex<()>,
    startup_recovery: StartupRecoveryGate,
    downloading: AtomicBool,
    applying: AtomicBool,
    restart_requested: AtomicBool,
}

struct ActiveDownloadGuard<'a> {
    state: &'a PendingAppUpdateState,
    cancel: DownloadCancellation,
}

impl ActiveDownloadGuard<'_> {
    /// Atomically cuts off cancellation and returns `true` only if the download
    /// was not already cancelled.
    fn try_mark_uncancellable(&self) -> bool {
        let Ok(guard) = self.state.active_download.lock() else {
            return false;
        };
        let Some(active) = guard.as_ref() else {
            return false;
        };
        if !active.cancel.ptr_eq(&self.cancel) {
            return false;
        }
        active.cancellable.store(false, Ordering::SeqCst);
        !active.cancel.is_cancelled()
    }
}

impl Drop for ActiveDownloadGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.active_download.lock()
            && guard
                .as_ref()
                .is_some_and(|existing| existing.cancel.ptr_eq(&self.cancel))
        {
            *guard = None;
        }
        self.state.downloading.store(false, Ordering::SeqCst);
    }
}

struct ApplyingGuard<'a> {
    state: &'a PendingAppUpdateState,
}

impl Drop for ApplyingGuard<'_> {
    fn drop(&mut self) {
        self.state.applying.store(false, Ordering::SeqCst);
    }
}

enum BeginApply<'a> {
    Acquired(ApplyingGuard<'a>),
    NotStaged,
    AlreadyApplying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ApplyOutcome {
    Applied,
    NotStaged,
    AlreadyApplying,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CheckApplyOutcome {
    already_staged: bool,
    last_apply_error: Option<String>,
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

    fn is_busy(&self) -> bool {
        self.downloading.load(Ordering::SeqCst) || self.applying.load(Ordering::SeqCst)
    }

    fn try_begin_download(&self) -> Result<(ActiveDownloadState, ActiveDownloadGuard<'_>), String> {
        let _lifecycle = self
            .lifecycle_lock
            .lock()
            .map_err(|_| "Updater state lock poisoned.".to_string())?;
        if self.downloading.load(Ordering::SeqCst) {
            return Err("An update download is already in progress.".to_string());
        }
        if self.applying.load(Ordering::SeqCst) {
            return Err("An update installation is already in progress.".to_string());
        }
        self.downloading.store(true, Ordering::SeqCst);
        let state = ActiveDownloadState {
            cancel: DownloadCancellation::new(),
            cancellable: Arc::new(AtomicBool::new(true)),
        };
        if let Ok(mut guard) = self.active_download.lock() {
            *guard = Some(ActiveDownloadState {
                cancel: state.cancel.clone(),
                cancellable: state.cancellable.clone(),
            });
        }
        let guard = ActiveDownloadGuard {
            state: self,
            cancel: state.cancel.clone(),
        };
        Ok((state, guard))
    }

    fn try_begin_apply(&self) -> BeginApply<'_> {
        let Ok(_lifecycle) = self.lifecycle_lock.lock() else {
            return BeginApply::AlreadyApplying;
        };
        if self.applying.load(Ordering::SeqCst) {
            return BeginApply::AlreadyApplying;
        }
        if self.downloading.load(Ordering::SeqCst) {
            return BeginApply::NotStaged;
        }
        self.applying.store(true, Ordering::SeqCst);
        BeginApply::Acquired(ApplyingGuard { state: self })
    }

    fn apply_check_result_if_idle(
        &self,
        found: Option<tauri_plugin_updater::Update>,
        staging_dir: Option<&Path>,
    ) -> Option<CheckApplyOutcome> {
        let Ok(_lifecycle) = self.lifecycle_lock.lock() else {
            return None;
        };
        if self.is_busy() {
            return None;
        }
        match found {
            Some(update) => {
                let outcome = match self.staged_snapshot() {
                    Some(staged) if staged.version == update.version => CheckApplyOutcome {
                        already_staged: true,
                        last_apply_error: staged.last_apply_error,
                    },
                    _ => {
                        self.clear_staged(staging_dir);
                        CheckApplyOutcome {
                            already_staged: false,
                            last_apply_error: None,
                        }
                    }
                };
                self.set(Some(update));
                Some(outcome)
            }
            None => {
                self.set(None);
                self.clear_staged(staging_dir);
                Some(CheckApplyOutcome {
                    already_staged: false,
                    last_apply_error: None,
                })
            }
        }
    }

    fn cancel_active_download(&self) -> bool {
        let Ok(guard) = self.active_download.lock() else {
            return false;
        };
        let Some(active) = guard.as_ref() else {
            return false;
        };
        if !active.cancellable.swap(false, Ordering::SeqCst) {
            return false;
        }
        // Cancel while holding the lock so cancellation and try_mark_uncancellable()
        // are strictly ordered without a TOCTOU window.
        active.cancel.cancel();
        true
    }

    fn set_staged(&self, next: Option<StagedAppUpdate>) {
        let has_current = next.is_some();
        let old_dir = self.staged.lock().ok().and_then(|mut guard| {
            let previous = std::mem::replace(&mut *guard, next);
            previous.map(|s| s.staging_dir)
        });
        if !has_current && let Some(dir) = old_dir {
            cleanup_pending_updates_dir(&dir);
        }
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

    fn clear_apply_error(&self) {
        if let Ok(mut guard) = self.staged.lock()
            && let Some(staged) = guard.as_mut()
        {
            staged.last_apply_error = None;
        }
    }

    fn begin_startup_recovery(&self) {
        self.startup_recovery.begin();
    }

    fn finish_startup_recovery(&self) {
        self.startup_recovery.complete();
    }

    async fn wait_for_startup_recovery(&self) {
        self.startup_recovery.wait_async().await;
    }

    fn wait_for_startup_recovery_blocking(&self) {
        self.startup_recovery.wait_blocking();
    }

    fn install_recovered_staged(&self, staged: StagedAppUpdate) {
        let Ok(_lifecycle) = self.lifecycle_lock.lock() else {
            return;
        };
        if self.is_busy() {
            return;
        }
        self.set(Some(staged.update.clone()));
        self.set_staged(Some(staged));
    }

    pub fn set_restart_requested(&self, requested: bool) {
        self.restart_requested.store(requested, Ordering::SeqCst);
    }

    fn is_restart_requested(&self) -> bool {
        self.restart_requested.load(Ordering::SeqCst)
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
    pub already_staged: bool,
    pub last_apply_error: Option<String>,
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
    true
}

fn should_apply_on_exit_for_bundle(_bundle_type: Option<tauri::utils::config::BundleType>) -> bool {
    #[cfg(target_os = "linux")]
    {
        !matches!(
            _bundle_type,
            Some(tauri::utils::config::BundleType::Deb | tauri::utils::config::BundleType::Rpm)
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

pub fn should_apply_on_exit() -> bool {
    should_apply_on_exit_for_bundle(tauri::utils::platform::bundle_type())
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

fn read_bounded_update_package(path: &Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let meta = std::fs::metadata(path).map_err(|err| {
        format!(
            "Failed to read staged update package {}: {err}",
            path.display()
        )
    })?;
    if meta.len() > max_bytes {
        return Err(format!(
            "Staged update package {} exceeds maximum allowed size of {max_bytes} bytes",
            path.display()
        ));
    }
    std::fs::read(path).map_err(|err| {
        format!(
            "Failed to read staged update package {}: {err}",
            path.display()
        )
    })
}

fn apply_staged_update_inner(
    pending: &PendingAppUpdateState,
    restart_after_install: bool,
) -> Result<ApplyOutcome, String> {
    let _apply_guard = match pending.try_begin_apply() {
        BeginApply::Acquired(guard) => guard,
        BeginApply::NotStaged => return Ok(ApplyOutcome::NotStaged),
        BeginApply::AlreadyApplying => return Ok(ApplyOutcome::AlreadyApplying),
    };

    let Some(staged) = pending.staged_snapshot() else {
        return Ok(ApplyOutcome::NotStaged);
    };

    let bytes = match read_bounded_update_package(&staged.package_path, MAX_UPDATE_PACKAGE_BYTES) {
        Ok(data) => data,
        Err(msg) => {
            record_pending_update_error(&staged.staging_dir, msg.clone());
            pending.record_apply_error(&msg);
            return Err(msg);
        }
    };

    // Clear any stale error from a prior attempt before invoking the installer. On Windows
    // install() exits the process immediately after launching NSIS/MSI, so leaving an old
    // error in metadata.json would resurrect it if the user later cancels the installer UI.
    if staged.last_apply_error.is_some() {
        clear_pending_update_error(&staged.staging_dir);
        pending.clear_apply_error();
    }

    if let Err(err) = staged
        .update
        .restart_after_install(restart_after_install)
        .install(&bytes)
    {
        let msg = err.to_string();
        record_pending_update_error(&staged.staging_dir, msg.clone());
        pending.record_apply_error(&msg);
        return Err(msg);
    }

    // Reached on platforms where install() returns without exiting (e.g. macOS, Linux).
    pending.clear_staged(Some(&staged.staging_dir));
    Ok(ApplyOutcome::Applied)
}

pub fn apply_staged_update_on_exit(app: &tauri::AppHandle) {
    if !should_apply_on_exit() {
        return;
    }
    let Some(pending) = app.try_state::<PendingAppUpdateState>() else {
        return;
    };
    pending.wait_for_startup_recovery_blocking();
    let restart_after_install = pending.is_restart_requested();
    if let Err(err) = apply_staged_update_inner(&pending, restart_after_install) {
        log::error!("[Updater] Failed to apply staged update on exit: {err}");
    }
}

pub fn restore_or_cleanup_pending_update(app: &tauri::AppHandle) {
    if let Some(pending) = app.try_state::<PendingAppUpdateState>() {
        pending.begin_startup_recovery();
    }
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = StartupRecoveryGuard {
            app: app_handle.clone(),
        };
        restore_or_cleanup_pending_update_blocking(&app_handle);
    });
}

fn restore_or_cleanup_pending_update_blocking(app: &tauri::AppHandle) {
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
    let Some(package_path) = safe_package_path(&dir, &metadata.package_file) else {
        cleanup_pending_updates_dir(&dir);
        return;
    };
    if !package_path.is_file() {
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

    let current_version = app.package_info().version.to_string();
    if !compare_versions(&current_version, &restored.version, channel).is_upgrade() {
        cleanup_pending_updates_dir(&dir);
        return;
    }

    let bytes = match read_bounded_update_package(&package_path, MAX_UPDATE_PACKAGE_BYTES) {
        Ok(data) => data,
        Err(err) => {
            log::warn!("[Updater] Removing unreadable or oversized staged update package: {err}");
            cleanup_pending_updates_dir(&dir);
            return;
        }
    };

    // Single verification pass matching restore_update()'s require_signed_version semantics.
    if let Err(err) = restored.verify(&bytes) {
        log::warn!("[Updater] Removing invalid staged update package: {err}");
        cleanup_pending_updates_dir(&dir);
        return;
    }

    let verified_version = restored.version.clone();
    let verified_date = restored.date.map(|d| d.to_string());
    let verified_body = restored.body.clone();
    if let Some(pending) = app.try_state::<PendingAppUpdateState>() {
        pending.install_recovered_staged(StagedAppUpdate {
            update: restored,
            staging_dir: dir,
            package_path,
            version: verified_version,
            date: verified_date,
            body: verified_body,
            last_apply_error: metadata.last_apply_error,
        });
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
pub async fn get_pending_app_update(
    app: tauri::AppHandle,
    pending: State<'_, PendingAppUpdateState>,
) -> Result<Option<PendingAppUpdateDto>, String> {
    pending.wait_for_startup_recovery().await;
    let Some(staged) = pending.staged_snapshot() else {
        return Ok(None);
    };
    Ok(Some(PendingAppUpdateDto {
        version: staged.version,
        current_version: app.package_info().version.to_string(),
        date: staged.date,
        body: staged.body,
        install_deferred: true,
        last_apply_error: staged.last_apply_error,
    }))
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
    pending.wait_for_startup_recovery().await;
    if pending.is_busy() {
        return Err("An update download or installation is already in progress.".to_string());
    }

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
    let dto_base = update.as_ref().map(|found| {
        (
            found.current_version.clone(),
            found.version.clone(),
            found.date.map(|d| d.to_string()),
            found.body.clone(),
        )
    });
    let Some(outcome) = pending.apply_check_result_if_idle(update, staging_dir.as_deref()) else {
        return Err("An update download or installation is already in progress.".to_string());
    };
    Ok(match dto_base {
        Some((found_current_version, version, date, body)) => AppUpdateCheckDto {
            available: true,
            current_version: found_current_version,
            version: Some(version),
            date,
            body,
            already_staged: outcome.already_staged,
            last_apply_error: outcome.last_apply_error,
        },
        None => AppUpdateCheckDto {
            available: false,
            current_version,
            version: None,
            date: None,
            body: None,
            already_staged: false,
            last_apply_error: None,
        },
    })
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
    pending.wait_for_startup_recovery().await;
    let (active_download, download_guard) = pending.try_begin_download()?;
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

    let started = Arc::new(AtomicBool::new(false));
    let mut progress_throttle = UpdateProgressThrottle::new();
    let progress_channel = on_event.clone();
    let verifying_channel = on_event.clone();
    let cancel_for_verify = active_download.cancel.clone();
    let update_for_verify = update.clone();

    let download_result = download_update_package_with_verifier_and_cancellation(
        &client,
        update.download_url.as_str(),
        &target_file,
        &mirror_prefs,
        active_download.cancel,
        Some(Box::new(move |downloaded_bytes, total_bytes| {
            let total = (total_bytes > 0).then_some(total_bytes);
            if !started.swap(true, Ordering::SeqCst) {
                let _ = progress_channel.send(AppUpdateDownloadEvent::Started {
                    content_length: total,
                });
            }
            if progress_throttle.should_emit(
                downloaded_bytes,
                total_bytes,
                std::time::Instant::now(),
            ) {
                let _ = progress_channel.send(AppUpdateDownloadEvent::Progress {
                    downloaded_bytes,
                    total_bytes: total,
                });
            }
        })),
        Some(Box::new(move || {
            // Do not cut off cancellation here: failover invokes this callback before
            // every candidate verification, and a mirror mismatch retries the download.
            // Only `download_guard.try_mark_uncancellable()` disables cancel post-success.
            if cancel_for_verify.is_cancelled() {
                return;
            }
            let _ = verifying_channel.send(AppUpdateDownloadEvent::Verifying);
        })),
        move |path| {
            let path = path.to_path_buf();
            let verifier = update_for_verify.clone();
            async move {
                tokio::task::spawn_blocking(move || -> Result<(), DownloadError> {
                    let bytes = std::fs::read(&path).map_err(DownloadError::Io)?;
                    verifier
                        .verify(&bytes)
                        .map_err(|e| DownloadError::Validation(e.to_string()))
                })
                .await
                .map_err(|e| {
                    DownloadError::Validation(format!("Failed to join verification task: {e}"))
                })?
            }
        },
    )
    .await;

    match download_result {
        Ok(()) => {
            // Atomically cut off cancellation and verify no cancel raced ahead of staging.
            if !download_guard.try_mark_uncancellable() {
                cleanup_pending_updates_dir(&staging_dir);
                return Ok(AppUpdateDownloadResult {
                    install_deferred: false,
                    cancelled: true,
                });
            }
        }
        Err(DownloadError::Cancelled) => {
            cleanup_pending_updates_dir(&staging_dir);
            return Ok(AppUpdateDownloadResult {
                install_deferred: false,
                cancelled: true,
            });
        }
        Err(_) if download_guard.cancel.is_cancelled() => {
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
    let write_result = tokio::task::spawn_blocking(move || -> Result<(), String> {
        write_pending_update_metadata(&dir_for_meta, &metadata_for_write)
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Failed to join staging metadata task: {e}"))
    .and_then(|res| res);
    if let Err(err) = write_result {
        cleanup_pending_updates_dir(&staging_dir);
        return Err(err);
    }

    pending.set_staged(Some(StagedAppUpdate {
        update,
        staging_dir,
        package_path: target_file,
        version: metadata.version,
        date: metadata.pub_date,
        body: metadata.body,
        last_apply_error: None,
    }));
    drop(download_guard);
    let _ = on_event.send(AppUpdateDownloadEvent::Finished);
    Ok(AppUpdateDownloadResult {
        install_deferred: true,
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
        pending.wait_for_startup_recovery_blocking();
        match apply_staged_update_inner(&pending, restart_after_install)? {
            ApplyOutcome::Applied => Ok(()),
            ApplyOutcome::NotStaged => Err("No staged update is available to install.".to_string()),
            ApplyOutcome::AlreadyApplying => {
                Err("An update installation is already in progress.".to_string())
            }
        }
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
    fn cancel_active_download_respects_uncancellable_cutoff_and_blocks_concurrency() {
        let state = PendingAppUpdateState::default();
        assert!(!state.cancel_active_download());

        {
            let (active, guard) = state.try_begin_download().expect("first download succeeds");
            assert!(state.try_begin_download().is_err());

            assert!(guard.try_mark_uncancellable());
            assert!(!state.cancel_active_download());
            assert!(!active.cancel.is_cancelled());
        }

        // Dropping the guard releases both the download slot and token.
        let (active, guard) = state
            .try_begin_download()
            .expect("download can start again after drop");
        assert!(state.cancel_active_download());
        assert!(active.cancel.is_cancelled());
        assert!(!guard.try_mark_uncancellable());
        // Already cancelled once.
        assert!(!state.cancel_active_download());
    }

    #[test]
    fn download_and_apply_are_mutually_exclusive() {
        let state = PendingAppUpdateState::default();
        state.applying.store(true, Ordering::SeqCst);
        assert!(state.is_busy());
        assert!(state.try_begin_download().is_err());
        state.set_staged(None);
        assert!(state.applying.load(Ordering::SeqCst));

        state.applying.store(false, Ordering::SeqCst);
        let (_active, _guard) = state.try_begin_download().expect("download succeeds");
        assert!(state.is_busy());
        assert_eq!(
            apply_staged_update_inner(&state, false).unwrap(),
            ApplyOutcome::NotStaged
        );
        assert!(!state.applying.load(Ordering::SeqCst));
    }

    #[test]
    fn defers_update_install_on_all_platforms() {
        assert!(should_defer_update_install());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn applies_on_exit_on_windows() {
        assert!(should_apply_on_exit());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn applies_on_exit_on_macos() {
        assert!(should_apply_on_exit());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn does_not_apply_deb_or_rpm_on_exit() {
        use tauri::utils::config::BundleType;
        assert!(!should_apply_on_exit_for_bundle(Some(BundleType::Deb)));
        assert!(!should_apply_on_exit_for_bundle(Some(BundleType::Rpm)));
        assert!(should_apply_on_exit_for_bundle(Some(BundleType::AppImage)));
        assert!(should_apply_on_exit_for_bundle(None));
    }

    #[test]
    fn read_bounded_update_package_rejects_oversized_files() {
        let dir = tempfile::tempdir().unwrap();
        let pkg = dir.path().join("1.0.0.pkg");
        std::fs::write(&pkg, b"0123456789").unwrap();
        assert_eq!(
            read_bounded_update_package(&pkg, 10).unwrap(),
            b"0123456789"
        );
        assert!(read_bounded_update_package(&pkg, 9).is_err());
    }

    #[test]
    fn apply_check_result_if_idle_refuses_to_clear_staged_while_busy() {
        let state = PendingAppUpdateState::default();
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("1.0.0.pkg");
        std::fs::write(&marker, b"verified-bytes").unwrap();

        state.applying.store(true, Ordering::SeqCst);
        assert!(
            state
                .apply_check_result_if_idle(None, Some(dir.path()))
                .is_none()
        );
        assert!(marker.exists());

        state.applying.store(false, Ordering::SeqCst);
        assert_eq!(
            state.apply_check_result_if_idle(None, Some(dir.path())),
            Some(CheckApplyOutcome {
                already_staged: false,
                last_apply_error: None,
            })
        );
        assert!(!marker.exists());
    }

    #[test]
    fn try_begin_apply_is_rejected_while_downloading_or_applying_and_guard_resets_flag() {
        let state = PendingAppUpdateState::default();
        let (_active, _guard) = state.try_begin_download().expect("download starts");
        assert!(matches!(state.try_begin_apply(), BeginApply::NotStaged));
        assert!(!state.applying.load(Ordering::SeqCst));
        drop(_guard);

        let apply_guard = match state.try_begin_apply() {
            BeginApply::Acquired(guard) => guard,
            _ => panic!("expected apply guard"),
        };
        assert!(state.applying.load(Ordering::SeqCst));
        assert!(matches!(
            state.try_begin_apply(),
            BeginApply::AlreadyApplying
        ));
        assert!(state.try_begin_download().is_err());

        drop(apply_guard);
        assert!(!state.applying.load(Ordering::SeqCst));
        assert!(matches!(state.try_begin_apply(), BeginApply::Acquired(_)));
        // Temporary guard dropped at end of expression resets applying back to false.
        assert!(!state.applying.load(Ordering::SeqCst));
    }

    #[test]
    fn restart_requested_resets_when_subsequent_exit_is_normal() {
        let state = PendingAppUpdateState::default();
        assert!(!state.is_restart_requested());

        state.set_restart_requested(true);
        assert!(state.is_restart_requested());

        state.set_restart_requested(false);
        assert!(!state.is_restart_requested());
    }

    #[test]
    fn update_progress_throttle_limits_bursts_but_emits_first_complete_and_restart() {
        let mut throttle = UpdateProgressThrottle::new();
        let t0 = std::time::Instant::now();

        assert!(throttle.should_emit(1024, 10_000, t0));
        assert!(!throttle.should_emit(2048, 10_000, t0 + std::time::Duration::from_millis(20)));
        assert!(throttle.should_emit(4096, 10_000, t0 + UPDATE_PROGRESS_EMIT_INTERVAL));
        // Completion emits immediately even within the throttle window.
        assert!(throttle.should_emit(
            10_000,
            10_000,
            t0 + UPDATE_PROGRESS_EMIT_INTERVAL + std::time::Duration::from_millis(10)
        ));
        // Mirror failover restart (bytes reset) emits immediately.
        assert!(throttle.should_emit(
            512,
            10_000,
            t0 + UPDATE_PROGRESS_EMIT_INTERVAL + std::time::Duration::from_millis(20)
        ));
    }

    #[tokio::test]
    async fn startup_recovery_gate_unblocks_async_and_blocking_waiters() {
        let gate = Arc::new(StartupRecoveryGate::default());
        gate.begin();

        let gate_for_async = gate.clone();
        let async_waiter = tokio::spawn(async move {
            gate_for_async.wait_async().await;
        });

        let gate_for_blocking = gate.clone();
        let blocking_waiter = tokio::task::spawn_blocking(move || {
            gate_for_blocking.wait_blocking();
        });

        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        assert!(!async_waiter.is_finished());
        assert!(!blocking_waiter.is_finished());

        gate.complete();
        async_waiter.await.expect("async waiter completes");
        blocking_waiter.await.expect("blocking waiter completes");
    }
}
