use sona_model_downloads::{DownloadCancellation, DownloadClient};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Notify, Semaphore};

const DOWNLOAD_PROGRESS_EVENT: &str = "download-progress";
const DOWNLOAD_STATUS_EVENT: &str = "download-status";
const PROGRESS_EMIT_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);
pub const MAX_CONCURRENT_MODEL_DOWNLOADS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveDownloadSnapshot {
    pub download_id: String,
    pub model_id: Option<String>,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub status: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadStatusEventPayload {
    pub download_id: String,
    pub model_id: String,
    pub status: &'static str,
    pub path: Option<String>,
    pub error: Option<String>,
}

struct ProgressEmitThrottle {
    last_emit: Option<std::time::Instant>,
    last_downloaded: u64,
}

impl ProgressEmitThrottle {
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
        let interval_elapsed = self
            .last_emit
            .is_some_and(|prev| now.saturating_duration_since(prev) >= PROGRESS_EMIT_INTERVAL);
        if is_first || is_complete || restarted || interval_elapsed {
            self.last_emit = Some(now);
            self.last_downloaded = downloaded;
            true
        } else {
            false
        }
    }
}

struct ActiveDownloadRecord {
    model_id: Option<String>,
    notify: Arc<Notify>,
    cancel: DownloadCancellation,
    downloaded_bytes: u64,
    total_bytes: u64,
    status: &'static str,
    is_alias: bool,
}

struct InFlightModelDownload {
    download_id: String,
    notify: Arc<Notify>,
    cancel: DownloadCancellation,
    completion_rx: tokio::sync::watch::Receiver<Option<Result<String, String>>>,
}

#[derive(Default)]
struct DownloadRegistry {
    downloads: HashMap<String, ActiveDownloadRecord>,
    in_flight_models: HashMap<String, InFlightModelDownload>,
}

pub struct DownloadRegistrationGuard {
    registry: Arc<std::sync::Mutex<DownloadRegistry>>,
    id: Option<String>,
    notify: Arc<Notify>,
}

impl DownloadRegistrationGuard {
    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }
}

impl Drop for DownloadRegistrationGuard {
    fn drop(&mut self) {
        if let Some(id) = self.id.take()
            && let Ok(mut registry) = self.registry.lock()
            && registry
                .downloads
                .get(&id)
                .is_some_and(|current| Arc::ptr_eq(&current.notify, &self.notify))
        {
            registry.downloads.remove(&id);
        }
    }
}

pub struct ModelDownloadOwnerGuard {
    registry: Arc<std::sync::Mutex<DownloadRegistry>>,
    download_id: Option<String>,
    model_id: Option<String>,
    notify: Arc<Notify>,
    completion_tx: Option<tokio::sync::watch::Sender<Option<Result<String, String>>>>,
}

impl ModelDownloadOwnerGuard {
    pub fn download_id(&self) -> Option<&str> {
        self.download_id.as_deref()
    }

    pub fn finish(mut self, result: Result<String, String>) {
        self.cleanup_registry();
        if let Some(tx) = self.completion_tx.take() {
            let _ = tx.send(Some(result));
        }
    }

    fn cleanup_registry(&mut self) {
        let download_id = self.download_id.take();
        let model_id = self.model_id.take();
        if let Ok(mut registry) = self.registry.lock() {
            if let Some(id) = download_id
                && registry
                    .downloads
                    .get(&id)
                    .is_some_and(|current| Arc::ptr_eq(&current.notify, &self.notify))
            {
                registry.downloads.remove(&id);
            }
            if let Some(mid) = model_id
                && registry
                    .in_flight_models
                    .get(&mid)
                    .is_some_and(|current| Arc::ptr_eq(&current.notify, &self.notify))
            {
                registry.in_flight_models.remove(&mid);
            }
        }
    }
}

impl Drop for ModelDownloadOwnerGuard {
    fn drop(&mut self) {
        self.cleanup_registry();
        if let Some(tx) = self.completion_tx.take() {
            let _ = tx.send(Some(Err("Download cancelled".to_string())));
        }
    }
}

pub enum ModelDownloadSlot {
    Owner {
        download_id: String,
        cancel: DownloadCancellation,
        guard: ModelDownloadOwnerGuard,
    },
    Joined {
        canonical_download_id: String,
        completion_rx: tokio::sync::watch::Receiver<Option<Result<String, String>>>,
        _alias_guard: Option<DownloadRegistrationGuard>,
    },
}

#[derive(Clone)]
pub struct DownloadState {
    registry: Arc<std::sync::Mutex<DownloadRegistry>>,
    client: Arc<std::sync::RwLock<Option<(u64, DownloadClient)>>>,
    concurrency_limiter: Arc<Semaphore>,
}

impl Default for DownloadState {
    fn default() -> Self {
        Self::new()
    }
}

impl DownloadState {
    pub fn new() -> Self {
        Self::with_max_concurrent(MAX_CONCURRENT_MODEL_DOWNLOADS)
    }

    pub fn with_max_concurrent(max_concurrent: usize) -> Self {
        Self {
            registry: Arc::new(std::sync::Mutex::new(DownloadRegistry::default())),
            client: Arc::new(std::sync::RwLock::new(None)),
            concurrency_limiter: Arc::new(Semaphore::new(max_concurrent.max(1))),
        }
    }

    pub(crate) fn client(&self) -> Result<DownloadClient, String> {
        let generation = sona_core::network::network_proxy_generation();
        if let Ok(guard) = self.client.read()
            && let Some((cached_gen, cached_client)) = guard.as_ref()
            && *cached_gen == generation
        {
            return Ok(cached_client.clone());
        }
        let rebuilt = DownloadClient::try_new().map_err(|error| error.to_string())?;
        if let Ok(mut guard) = self.client.write() {
            *guard = Some((generation, rebuilt.clone()));
        }
        Ok(rebuilt)
    }

    #[cfg(test)]
    pub(crate) fn register_download(
        &self,
        id: String,
        notify: Arc<Notify>,
    ) -> DownloadRegistrationGuard {
        self.register_download_with_cancel(id, notify, DownloadCancellation::new())
    }

    pub(crate) fn register_download_with_cancel(
        &self,
        id: String,
        notify: Arc<Notify>,
        cancel: DownloadCancellation,
    ) -> DownloadRegistrationGuard {
        self.register_download_record(id, None, notify, cancel, false)
    }

    fn register_download_record(
        &self,
        id: String,
        model_id: Option<String>,
        notify: Arc<Notify>,
        cancel: DownloadCancellation,
        is_alias: bool,
    ) -> DownloadRegistrationGuard {
        if let Ok(mut registry) = self.registry.lock() {
            registry.downloads.insert(
                id.clone(),
                ActiveDownloadRecord {
                    model_id,
                    notify: notify.clone(),
                    cancel,
                    downloaded_bytes: 0,
                    total_bytes: 0,
                    status: "downloading",
                    is_alias,
                },
            );
        }
        DownloadRegistrationGuard {
            registry: Arc::clone(&self.registry),
            id: Some(id),
            notify,
        }
    }

    pub(crate) fn acquire_or_join_model_download(
        &self,
        model_id: String,
        download_id: String,
    ) -> ModelDownloadSlot {
        if let Ok(mut registry) = self.registry.lock() {
            if let Some(existing) = registry.in_flight_models.get(&model_id) {
                let canonical_download_id = existing.download_id.clone();
                let completion_rx = existing.completion_rx.clone();
                let notify = Arc::clone(&existing.notify);
                let cancel = existing.cancel.clone();
                let alias_guard = if download_id != canonical_download_id {
                    registry.downloads.insert(
                        download_id.clone(),
                        ActiveDownloadRecord {
                            model_id: Some(model_id),
                            notify: Arc::clone(&notify),
                            cancel,
                            downloaded_bytes: 0,
                            total_bytes: 0,
                            status: "downloading",
                            is_alias: true,
                        },
                    );
                    Some(DownloadRegistrationGuard {
                        registry: Arc::clone(&self.registry),
                        id: Some(download_id),
                        notify,
                    })
                } else {
                    None
                };
                return ModelDownloadSlot::Joined {
                    canonical_download_id,
                    completion_rx,
                    _alias_guard: alias_guard,
                };
            }

            let (notify, cancel) = registry
                .downloads
                .get(&download_id)
                .map(|record| (Arc::clone(&record.notify), record.cancel.clone()))
                .unwrap_or_else(|| (Arc::new(Notify::new()), DownloadCancellation::new()));
            let (completion_tx, completion_rx) = tokio::sync::watch::channel(None);

            registry.downloads.insert(
                download_id.clone(),
                ActiveDownloadRecord {
                    model_id: Some(model_id.clone()),
                    notify: Arc::clone(&notify),
                    cancel: cancel.clone(),
                    downloaded_bytes: 0,
                    total_bytes: 0,
                    status: "downloading",
                    is_alias: false,
                },
            );
            registry.in_flight_models.insert(
                model_id.clone(),
                InFlightModelDownload {
                    download_id: download_id.clone(),
                    notify: Arc::clone(&notify),
                    cancel: cancel.clone(),
                    completion_rx,
                },
            );

            return ModelDownloadSlot::Owner {
                download_id: download_id.clone(),
                cancel,
                guard: ModelDownloadOwnerGuard {
                    registry: Arc::clone(&self.registry),
                    download_id: Some(download_id),
                    model_id: Some(model_id),
                    notify,
                    completion_tx: Some(completion_tx),
                },
            };
        }

        // Poisoned mutex fallback: create an unshared owner slot so the download can proceed.
        let notify = Arc::new(Notify::new());
        let cancel = DownloadCancellation::new();
        let (completion_tx, _) = tokio::sync::watch::channel(None);
        ModelDownloadSlot::Owner {
            download_id: download_id.clone(),
            cancel,
            guard: ModelDownloadOwnerGuard {
                registry: Arc::clone(&self.registry),
                download_id: Some(download_id),
                model_id: Some(model_id),
                notify,
                completion_tx: Some(completion_tx),
            },
        }
    }

    pub(crate) fn update_progress(
        &self,
        download_id: &str,
        downloaded_bytes: u64,
        total_bytes: u64,
    ) {
        if let Ok(mut registry) = self.registry.lock()
            && let Some(record) = registry.downloads.get_mut(download_id)
        {
            record.downloaded_bytes = downloaded_bytes;
            record.total_bytes = total_bytes;
        }
    }

    pub(crate) fn update_status(&self, download_id: &str, status: &'static str) {
        if let Ok(mut registry) = self.registry.lock()
            && let Some(record) = registry.downloads.get_mut(download_id)
        {
            record.status = status;
        }
    }

    pub(crate) async fn list_active_downloads(&self) -> Vec<ActiveDownloadSnapshot> {
        let Ok(registry) = self.registry.lock() else {
            return Vec::new();
        };
        let mut snapshots: Vec<ActiveDownloadSnapshot> = registry
            .downloads
            .iter()
            .filter(|(_, record)| !record.is_alias)
            .map(|(download_id, record)| ActiveDownloadSnapshot {
                download_id: download_id.clone(),
                model_id: record.model_id.clone(),
                downloaded_bytes: record.downloaded_bytes,
                total_bytes: record.total_bytes,
                status: record.status,
            })
            .collect();
        snapshots.sort_by(|left, right| left.download_id.cmp(&right.download_id));
        snapshots
    }

    #[cfg(test)]
    pub(crate) async fn insert_download(&self, id: String, notify: Arc<Notify>) {
        if let Ok(mut registry) = self.registry.lock() {
            registry.downloads.insert(
                id,
                ActiveDownloadRecord {
                    model_id: None,
                    notify,
                    cancel: DownloadCancellation::new(),
                    downloaded_bytes: 0,
                    total_bytes: 0,
                    status: "downloading",
                    is_alias: false,
                },
            );
        }
    }

    #[cfg(test)]
    pub(crate) async fn remove_download(&self, id: &str) -> Option<Arc<Notify>> {
        self.registry
            .lock()
            .ok()?
            .downloads
            .remove(id)
            .map(|record| record.notify)
    }

    pub(crate) async fn notify_download(&self, id: &str) -> bool {
        if let Some((notify, cancel)) = self.handles_for_download(id).await {
            cancel.cancel();
            notify.notify_one();
            true
        } else {
            false
        }
    }

    pub(crate) async fn has_active_downloads(&self) -> bool {
        self.registry
            .lock()
            .map(|registry| !registry.downloads.is_empty())
            .unwrap_or(false)
    }

    async fn handles_for_download(&self, id: &str) -> Option<(Arc<Notify>, DownloadCancellation)> {
        let registry = self.registry.lock().ok()?;
        if let Some(record) = registry.downloads.get(id) {
            return Some((Arc::clone(&record.notify), record.cancel.clone()));
        }
        if let Some(in_flight) = registry.in_flight_models.get(id) {
            return Some((Arc::clone(&in_flight.notify), in_flight.cancel.clone()));
        }
        registry
            .downloads
            .values()
            .find(|record| record.model_id.as_deref() == Some(id))
            .map(|record| (Arc::clone(&record.notify), record.cancel.clone()))
    }

    #[cfg(test)]
    async fn notify_for_download(&self, id: &str) -> Option<Arc<Notify>> {
        self.handles_for_download(id)
            .await
            .map(|(notify, _)| notify)
    }

    #[cfg(test)]
    pub(crate) async fn cancellation_for_download(&self, id: &str) -> Option<DownloadCancellation> {
        self.handles_for_download(id)
            .await
            .map(|(_, cancel)| cancel)
    }
}

pub async fn download_file(
    emitter: Arc<dyn crate::platform::event::EventEmitterPort>,
    state: &DownloadState,
    url: String,
    output_path: String,
    id: String,
    expected_sha256: Option<String>,
) -> Result<(), String> {
    use sona_model_downloads::{complete_download_file, temporary_download_path};

    let final_path = std::path::PathBuf::from(&output_path);
    let temp_path = temporary_download_path(&final_path);

    let notify = Arc::new(Notify::new());
    let cancel = DownloadCancellation::new();
    let _download_guard =
        state.register_download_with_cancel(id.clone(), notify.clone(), cancel.clone());

    let id_clone = id.clone();
    let state_for_progress = state.clone();
    let cancel_for_progress = cancel.clone();
    let mut throttle = ProgressEmitThrottle::new();
    let progress_cb = Box::new(move |downloaded: u64, total: u64| {
        if cancel_for_progress.is_cancelled() {
            return;
        }
        if throttle.should_emit(downloaded, total, std::time::Instant::now()) {
            state_for_progress.update_progress(&id_clone, downloaded, total);
            let _ = emitter.emit(
                DOWNLOAD_PROGRESS_EVENT,
                serde_json::json!([downloaded, total, &id_clone]),
            );
        }
    });

    let result = state
        .client()?
        .download_file(&url, &temp_path, notify, Some(progress_cb))
        .await;

    drop(_download_guard);

    let proxy_cfg = sona_core::network::global_network_proxy_config();
    match result {
        Ok(()) => complete_download_file(&temp_path, &final_path, expected_sha256.as_deref())
            .await
            .map_err(|error| {
                sona_core::network::sanitize_proxy_error_text(&error.to_string(), &proxy_cfg)
            }),
        Err(error) => Err(sona_core::network::sanitize_proxy_error_text(
            &error.to_string(),
            &proxy_cfg,
        )),
    }
}

pub async fn download_preset_model(
    emitter: Arc<dyn crate::platform::event::EventEmitterPort>,
    models_dir: &std::path::Path,
    state: &DownloadState,
    model_id: String,
    download_id: String,
    mirror: Option<String>,
) -> Result<String, String> {
    use sona_model_downloads::parse_download_mirror;
    let prefs = parse_download_mirror(mirror.as_deref().unwrap_or("auto")).to_preferences();
    download_preset_model_with_preferences(emitter, models_dir, state, model_id, download_id, prefs)
        .await
}

pub async fn download_preset_model_with_preferences(
    emitter: Arc<dyn crate::platform::event::EventEmitterPort>,
    models_dir: &std::path::Path,
    state: &DownloadState,
    model_id: String,
    download_id: String,
    mirror_prefs: sona_core::network::MirrorPreferences,
) -> Result<String, String> {
    match state.acquire_or_join_model_download(model_id.clone(), download_id) {
        ModelDownloadSlot::Owner {
            download_id,
            cancel,
            guard,
        } => {
            run_owned_preset_model_download(
                emitter,
                models_dir,
                state,
                model_id,
                download_id,
                cancel,
                guard,
                mirror_prefs,
            )
            .await
        }
        ModelDownloadSlot::Joined {
            canonical_download_id: _,
            mut completion_rx,
            _alias_guard,
        } => {
            let result = completion_rx
                .wait_for(|value| value.is_some())
                .await
                .map_err(|_| "Download cancelled".to_string())?
                .clone()
                .unwrap_or_else(|| Err("Download cancelled".to_string()));
            drop(_alias_guard);
            result
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_owned_preset_model_download(
    emitter: Arc<dyn crate::platform::event::EventEmitterPort>,
    models_dir: &std::path::Path,
    state: &DownloadState,
    model_id: String,
    download_id: String,
    cancel: DownloadCancellation,
    guard: ModelDownloadOwnerGuard,
    mirror_prefs: sona_core::network::MirrorPreferences,
) -> Result<String, String> {
    use sona_core::models::downloads::resolve_model_download;
    use sona_core::network::global_network_proxy_config;
    use sona_model_downloads::{
        DownloadError, download_model_with_options_and_cancellation, installed_model_is_valid,
    };

    let proxy_cfg = global_network_proxy_config();
    let outcome: Result<String, (bool, String)> = async {
        if cancel.is_cancelled() {
            return Err((true, "Download cancelled".to_string()));
        }
        let resolved = resolve_model_download(&model_id, models_dir)
            .map_err(|error| (false, error.to_string()))?;
        if installed_model_is_valid(&resolved)
            .await
            .map_err(|error| (false, error.to_string()))?
        {
            return Ok(resolved.install_path.to_string_lossy().into_owned());
        }
        if cancel.is_cancelled() {
            return Err((true, "Download cancelled".to_string()));
        }

        let _permit = match state.concurrency_limiter.clone().try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => {
                state.update_status(&download_id, "queued");
                if let Ok(payload) = serde_json::to_value(DownloadStatusEventPayload {
                    download_id: download_id.clone(),
                    model_id: model_id.clone(),
                    status: "queued",
                    path: None,
                    error: None,
                }) {
                    let _ = emitter.emit(DOWNLOAD_STATUS_EVENT, payload);
                }

                let permit = tokio::select! {
                    biased;
                    _ = cancel.cancelled() => {
                        return Err((true, "Download cancelled".to_string()));
                    }
                    acquired = state.concurrency_limiter.clone().acquire_owned() => {
                        acquired.map_err(|_| (true, "Download cancelled".to_string()))?
                    }
                };
                if cancel.is_cancelled() {
                    return Err((true, "Download cancelled".to_string()));
                }
                state.update_status(&download_id, "downloading");
                if let Ok(payload) = serde_json::to_value(DownloadStatusEventPayload {
                    download_id: download_id.clone(),
                    model_id: model_id.clone(),
                    status: "downloading",
                    path: None,
                    error: None,
                }) {
                    let _ = emitter.emit(DOWNLOAD_STATUS_EVENT, payload);
                }
                permit
            }
        };

        let emitter_clone = Arc::clone(&emitter);
        let event_download_id = download_id.clone();
        let event_model_id = model_id.clone();
        let state_for_progress = state.clone();
        let cancel_for_progress = cancel.clone();
        let mut throttle = ProgressEmitThrottle::new();

        download_model_with_options_and_cancellation(
            &resolved,
            cancel,
            &mirror_prefs,
            &proxy_cfg,
            move |progress| {
                if progress.stage == sona_model_downloads::ModelDownloadStage::Downloading {
                    if cancel_for_progress.is_cancelled() {
                        return;
                    }
                    if throttle.should_emit(
                        progress.downloaded_bytes,
                        progress.total_bytes,
                        std::time::Instant::now(),
                    ) {
                        state_for_progress.update_progress(
                            &event_download_id,
                            progress.downloaded_bytes,
                            progress.total_bytes,
                        );
                        let _ = emitter_clone.emit(
                            DOWNLOAD_PROGRESS_EVENT,
                            serde_json::json!([
                                progress.downloaded_bytes,
                                progress.total_bytes,
                                &event_download_id,
                                &event_model_id,
                            ]),
                        );
                    }
                }
            },
        )
        .await
        .map(|path| path.to_string_lossy().into_owned())
        .map_err(|error| {
            let is_cancelled = matches!(error, DownloadError::Cancelled);
            let sanitized =
                sona_core::network::sanitize_proxy_error_text(&error.to_string(), &proxy_cfg);
            (is_cancelled, sanitized)
        })
    }
    .await;

    let (result, status_payload) = match outcome {
        Ok(path) => (
            Ok(path.clone()),
            DownloadStatusEventPayload {
                download_id,
                model_id,
                status: "completed",
                path: Some(path),
                error: None,
            },
        ),
        Err((is_cancelled, error_msg)) => (
            Err(error_msg.clone()),
            DownloadStatusEventPayload {
                download_id,
                model_id,
                status: if is_cancelled { "cancelled" } else { "failed" },
                path: None,
                error: Some(error_msg),
            },
        ),
    };

    guard.finish(result.clone());
    if let Ok(payload) = serde_json::to_value(&status_payload) {
        let _ = emitter.emit(DOWNLOAD_STATUS_EVENT, payload);
    }

    result
}

pub async fn download_preset_model_for_app<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: &DownloadState,
    model_id: String,
    download_id: String,
    mirror: Option<String>,
) -> Result<String, String> {
    let models_dir = crate::platform::storage_location::resolve_active_models_dir_for_app(&app)?;
    let emitter = Arc::new(crate::platform::event::TauriEventEmitter(app))
        as Arc<dyn crate::platform::event::EventEmitterPort>;
    download_preset_model(emitter, &models_dir, state, model_id, download_id, mirror).await
}

pub async fn delete_preset_model(
    models_dir: &std::path::Path,
    model_id: &str,
) -> Result<(), String> {
    let models_dir = models_dir.to_path_buf();
    let model_id = model_id.to_string();
    tokio::task::spawn_blocking(move || {
        // Prune idle models from LLM and ASR llama.cpp caches so memory-mapped file handles are released
        sona_llama_cpp::prune_idle_llm_models();
        sona_llama_cpp::prune_idle_llama_models();

        sona_model_downloads::delete_installed_model(&models_dir, &model_id)
            .map_err(|error| error.to_string())?;
        Ok(())
    })
    .await
    .map_err(|error| error.to_string())?
}

pub async fn delete_preset_model_for_app<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    model_id: &str,
) -> Result<(), String> {
    let models_dir = crate::platform::storage_location::resolve_active_models_dir_for_app(app)?;
    delete_preset_model(&models_dir, model_id).await
}

pub async fn get_cuda_addon_status(
    active_data_dir: &std::path::Path,
    client: &DownloadClient,
    mirror: Option<String>,
) -> Result<sona_core::runtime::cuda_addon::CudaAddonInspection, String> {
    use sona_model_downloads::parse_download_mirror;
    let prefs = parse_download_mirror(mirror.as_deref().unwrap_or("auto")).to_preferences();
    get_cuda_addon_status_with_preferences(active_data_dir, client, &prefs).await
}

pub async fn get_cuda_addon_status_with_preferences(
    active_data_dir: &std::path::Path,
    client: &DownloadClient,
    mirror_prefs: &sona_core::network::MirrorPreferences,
) -> Result<sona_core::runtime::cuda_addon::CudaAddonInspection, String> {
    use sona_core::runtime::cuda_addon::{CUDA_ADDON_SUBPATH, inspect_cuda_addon_directory};

    let cuda_dir = active_data_dir.join(CUDA_ADDON_SUBPATH);
    let mut inspection = inspect_cuda_addon_directory(&cuda_dir);
    if !matches!(std::env::consts::OS, "windows" | "linux") {
        return Ok(inspection);
    }
    match sona_model_downloads::find_compatible_cuda_addon_release_with_preferences(
        client,
        std::env::consts::OS,
        std::env::consts::ARCH,
        mirror_prefs,
    )
    .await
    {
        Ok(release) => {
            inspection.required_version = Some(release.version.clone());
            inspection.required_cuda_version = Some(release.cuda_version);
            inspection.download_url = Some(release.download_url);
            inspection.expected_sha256 = Some(release.sha256);
            inspection.update_available = inspection.version.as_deref() != Some(&release.version)
                || !inspection.is_compatible;
        }
        Err(error) => {
            inspection.update_check_error = Some(
                sona_core::network::sanitize_global_proxy_error_text(&error.to_string()),
            )
        }
    }
    Ok(inspection)
}

pub async fn get_cuda_addon_status_for_app<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    client: &DownloadClient,
    mirror: Option<String>,
) -> Result<sona_core::runtime::cuda_addon::CudaAddonInspection, String> {
    let active_data_dir = crate::platform::storage_location::resolve_active_data_dir_for_app(app)?;
    get_cuda_addon_status(&active_data_dir, client, mirror).await
}

pub fn try_auto_activate_cuda_addon(active_data_dir: &std::path::Path) {
    use sona_core::runtime::cuda_addon::{
        CUDA_ADDON_SUBPATH, activate_cuda_addon_directory, inspect_cuda_addon_directory,
    };

    let cuda_dir = active_data_dir.join(CUDA_ADDON_SUBPATH);
    let inspection = inspect_cuda_addon_directory(&cuda_dir);
    if inspection.is_compatible {
        let _ = activate_cuda_addon_directory(&cuda_dir);
    }
}

pub fn try_auto_activate_cuda_addon_for_app<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if let Ok(active_data_dir) =
        crate::platform::storage_location::resolve_active_data_dir_for_app(app)
    {
        try_auto_activate_cuda_addon(&active_data_dir);
    }
}

async fn probe_llama_cuda_backend() -> Result<bool, String> {
    match tokio::task::spawn_blocking(sona_llama_cpp::reload_cuda_backend).await {
        Ok(Ok(available)) => {
            log::info!("[cuda-addon] llama.cpp CUDA probe available={available}");
            Ok(available)
        }
        Ok(Err(error)) => {
            log::warn!("[cuda-addon] failed to probe llama.cpp CUDA backend: {error}");
            Err(format!("Failed to probe llama.cpp CUDA backend: {error}"))
        }
        Err(error) => {
            log::warn!("[cuda-addon] join error while probing llama.cpp CUDA backend: {error}");
            Err(format!(
                "Failed to probe llama.cpp CUDA backend task: {error}"
            ))
        }
    }
}

static CUDA_ADDON_LIFECYCLE_LOCK: std::sync::LazyLock<tokio::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));

pub async fn activate_cuda_addon(
    active_data_dir: &std::path::Path,
) -> Result<sona_core::runtime::cuda_addon::CudaAddonInspection, String> {
    use sona_core::runtime::cuda_addon::{CUDA_ADDON_SUBPATH, activate_cuda_addon_directory};

    let _lifecycle_guard = CUDA_ADDON_LIFECYCLE_LOCK.try_lock().map_err(|_| {
        "Another CUDA runtime addon operation is currently in progress.".to_string()
    })?;
    let _backend_mutation_guard =
        tokio::task::spawn_blocking(sona_llama_cpp::begin_cuda_backend_mutation)
            .await
            .map_err(|error| error.to_string())?;
    let cuda_dir = active_data_dir.join(CUDA_ADDON_SUBPATH);
    let inspection = activate_cuda_addon_directory(&cuda_dir).map_err(|error| error.to_string())?;
    if !probe_llama_cuda_backend().await? {
        log::warn!(
            "[cuda-addon] CUDA addon activated at {}, but llama.cpp did not detect a CUDA device.",
            cuda_dir.display()
        );
    }
    Ok(inspection)
}

pub async fn uninstall_cuda_addon(
    active_data_dir: &std::path::Path,
    has_active_pool_cuda: bool,
) -> Result<sona_core::runtime::cuda_addon::CudaAddonUninstallResult, String> {
    use sona_core::runtime::cuda_addon::{CUDA_ADDON_SUBPATH, uninstall_cuda_addon_directory};

    let _lifecycle_guard = CUDA_ADDON_LIFECYCLE_LOCK.try_lock().map_err(|_| {
        "Another CUDA runtime addon operation is currently in progress.".to_string()
    })?;
    let _backend_mutation_guard =
        tokio::task::spawn_blocking(sona_llama_cpp::begin_cuda_backend_mutation)
            .await
            .map_err(|error| error.to_string())?;
    if has_active_pool_cuda {
        return Err(
            "Cannot uninstall the CUDA runtime addon while a CUDA model is actively running."
                .to_string(),
        );
    }
    let unloaded_llama = tokio::task::spawn_blocking(sona_llama_cpp::unload_cuda_backend)
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    if !unloaded_llama {
        return Err(
            "Cannot uninstall the CUDA runtime addon while a CUDA model is actively running."
                .to_string(),
        );
    }
    let cuda_dir = active_data_dir.join(CUDA_ADDON_SUBPATH);
    match uninstall_cuda_addon_directory(&cuda_dir) {
        Ok(result) => Ok(result),
        Err(error) => {
            if sona_core::runtime::cuda_addon::inspect_cuda_addon_directory(&cuda_dir).is_compatible
            {
                let _ = sona_core::runtime::cuda_addon::activate_cuda_addon_directory(&cuda_dir);
                let _ = probe_llama_cuda_backend().await;
            }
            Err(error.to_string())
        }
    }
}

pub async fn activate_cuda_addon_for_app<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<sona_core::runtime::cuda_addon::CudaAddonInspection, String> {
    let active_data_dir = crate::platform::storage_location::resolve_active_data_dir_for_app(&app)?;
    activate_cuda_addon(&active_data_dir).await
}

#[allow(clippy::too_many_arguments)]
pub async fn download_and_install_cuda_addon(
    emitter: Arc<dyn crate::platform::event::EventEmitterPort>,
    active_data_dir: &std::path::Path,
    state: &DownloadState,
    download_id: String,
    mirror: Option<String>,
    version: Option<String>,
    custom_url: Option<String>,
    expected_sha256: Option<String>,
) -> Result<sona_core::runtime::cuda_addon::CudaAddonInspection, String> {
    download_and_install_cuda_addon_with_prepare(
        emitter,
        active_data_dir,
        state,
        download_id,
        mirror,
        version,
        custom_url,
        expected_sha256,
        || async { Ok(()) },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn download_and_install_cuda_addon_with_prepare<P, Fut>(
    emitter: Arc<dyn crate::platform::event::EventEmitterPort>,
    active_data_dir: &std::path::Path,
    state: &DownloadState,
    download_id: String,
    mirror: Option<String>,
    version: Option<String>,
    custom_url: Option<String>,
    expected_sha256: Option<String>,
    prepare_before_install: P,
) -> Result<sona_core::runtime::cuda_addon::CudaAddonInspection, String>
where
    P: FnMut() -> Fut + Send,
    Fut: std::future::Future<Output = Result<(), String>> + Send,
{
    use sona_model_downloads::parse_download_mirror;
    let prefs = parse_download_mirror(mirror.as_deref().unwrap_or("auto")).to_preferences();
    download_and_install_cuda_addon_with_prepare_and_preferences(
        emitter,
        active_data_dir,
        state,
        download_id,
        prefs,
        version,
        custom_url,
        expected_sha256,
        prepare_before_install,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn download_and_install_cuda_addon_with_prepare_and_preferences<P, Fut>(
    emitter: Arc<dyn crate::platform::event::EventEmitterPort>,
    active_data_dir: &std::path::Path,
    state: &DownloadState,
    download_id: String,
    mirror_prefs: sona_core::network::MirrorPreferences,
    version: Option<String>,
    custom_url: Option<String>,
    expected_sha256: Option<String>,
    prepare_before_install: P,
) -> Result<sona_core::runtime::cuda_addon::CudaAddonInspection, String>
where
    P: FnMut() -> Fut + Send,
    Fut: std::future::Future<Output = Result<(), String>> + Send,
{
    use sona_core::runtime::cuda_addon::CUDA_ADDON_SUBPATH;
    use sona_model_downloads::{
        default_cuda_addon_download_url,
        download_and_install_cuda_addon_with_prepare_and_preferences as download_addon,
    };

    let _lifecycle_guard = CUDA_ADDON_LIFECYCLE_LOCK.try_lock().map_err(|_| {
        "Another CUDA runtime addon operation is currently in progress.".to_string()
    })?;
    let cuda_dir = active_data_dir.join(CUDA_ADDON_SUBPATH);

    let download_url = match custom_url {
        Some(url) if !url.trim().is_empty() => url,
        _ => default_cuda_addon_download_url(version.as_deref(), None, std::env::consts::OS)
            .ok_or_else(|| {
                format!(
                    "CUDA addon is not available for platform: {}",
                    std::env::consts::OS
                )
            })?,
    };

    let (notify, cancel) = state
        .handles_for_download(&download_id)
        .await
        .unwrap_or_else(|| (Arc::new(Notify::new()), DownloadCancellation::new()));
    let _download_guard =
        state.register_download_with_cancel(download_id.clone(), notify.clone(), cancel.clone());
    let emitter_clone = Arc::clone(&emitter);
    let event_download_id = download_id.clone();
    let mutation_guard_holder = Arc::new(std::sync::Mutex::new(
        None::<sona_llama_cpp::batch::CudaBackendMutationGuard>,
    ));
    let callback_guard_holder = Arc::clone(&mutation_guard_holder);
    let prepare_callback = Arc::new(std::sync::Mutex::new(Some(prepare_before_install)));
    let callback_prepare = Arc::clone(&prepare_callback);
    let guarded_prepare = move || {
        let guard_holder = Arc::clone(&callback_guard_holder);
        let prepare = Arc::clone(&callback_prepare);
        async move {
            let mutation_guard =
                tokio::task::spawn_blocking(sona_llama_cpp::begin_cuda_backend_mutation)
                    .await
                    .map_err(|error| error.to_string())?;
            *guard_holder.lock().map_err(|error| error.to_string())? = Some(mutation_guard);
            let mut prepare = prepare
                .lock()
                .map_err(|error| error.to_string())?
                .take()
                .ok_or_else(|| "CUDA addon preparation callback already used.".to_string())?;
            prepare().await
        }
    };

    let client = state.client()?;
    let state_for_progress = state.clone();
    let cancel_for_progress = cancel.clone();
    let mut throttle = ProgressEmitThrottle::new();
    let result = download_addon(
        &client,
        &cuda_dir,
        &download_url,
        expected_sha256.as_deref(),
        &mirror_prefs,
        notify,
        move |progress| {
            if progress.stage == sona_model_downloads::ModelDownloadStage::Downloading {
                if cancel_for_progress.is_cancelled() {
                    return;
                }
                if throttle.should_emit(
                    progress.downloaded_bytes,
                    progress.total_bytes,
                    std::time::Instant::now(),
                ) {
                    state_for_progress.update_progress(
                        &event_download_id,
                        progress.downloaded_bytes,
                        progress.total_bytes,
                    );
                    let _ = emitter_clone.emit(
                        DOWNLOAD_PROGRESS_EVENT,
                        serde_json::json!([
                            progress.downloaded_bytes,
                            progress.total_bytes,
                            &event_download_id,
                        ]),
                    );
                }
            }
        },
        guarded_prepare,
    )
    .await;

    drop(_download_guard);
    let inspection = match result {
        Ok(inspection) => inspection,
        Err(error) => {
            if sona_core::runtime::cuda_addon::is_cuda_addon_active() {
                let _ = probe_llama_cuda_backend().await;
            }
            return Err(sona_core::network::sanitize_global_proxy_error_text(
                &error.to_string(),
            ));
        }
    };
    probe_llama_cuda_backend().await?;
    Ok(inspection)
}

pub async fn download_and_install_cuda_addon_for_app<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: &DownloadState,
    download_id: String,
    mirror: Option<String>,
    version: Option<String>,
    custom_url: Option<String>,
    expected_sha256: Option<String>,
) -> Result<sona_core::runtime::cuda_addon::CudaAddonInspection, String> {
    let active_data_dir = crate::platform::storage_location::resolve_active_data_dir_for_app(&app)?;
    let emitter = Arc::new(crate::platform::event::TauriEventEmitter(app))
        as Arc<dyn crate::platform::event::EventEmitterPort>;
    download_and_install_cuda_addon(
        emitter,
        &active_data_dir,
        state,
        download_id,
        mirror,
        version,
        custom_url,
        expected_sha256,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn download_state_tracks_active_downloads_by_id() {
        let state = DownloadState::new();
        let notify = Arc::new(Notify::new());

        assert!(!state.has_active_downloads().await);

        state
            .insert_download("model-a".to_string(), notify.clone())
            .await;

        assert!(state.has_active_downloads().await);
        let stored = state
            .notify_for_download("model-a")
            .await
            .expect("download exists");
        assert!(Arc::ptr_eq(&notify, &stored));

        let removed = state.remove_download("model-a").await;
        assert!(removed.is_some());
        assert!(!state.has_active_downloads().await);
    }

    #[tokio::test]
    async fn download_registration_guard_removes_download_on_drop() {
        let state = DownloadState::new();
        let notify = Arc::new(Notify::new());

        assert!(!state.has_active_downloads().await);
        {
            let guard = state.register_download("model-drop".to_string(), notify.clone());
            assert!(state.has_active_downloads().await);
            assert_eq!(guard.id(), Some("model-drop"));
        }
        // After guard drops, the download should be automatically removed
        assert!(!state.has_active_downloads().await);
        assert!(state.notify_for_download("model-drop").await.is_none());
    }

    #[tokio::test]
    async fn dropping_superseded_download_guard_preserves_new_registration() {
        let state = DownloadState::new();
        let old = state.register_download("same-id".to_string(), Arc::new(Notify::new()));
        let new_notify = Arc::new(Notify::new());
        let new = state.register_download("same-id".to_string(), new_notify.clone());

        drop(old);
        assert!(state.has_active_downloads().await);
        let stored = state.notify_for_download("same-id").await.unwrap();
        assert!(Arc::ptr_eq(&stored, &new_notify));

        drop(new);
        assert!(!state.has_active_downloads().await);
    }

    #[test]
    fn download_state_returns_error_without_panicking_on_invalid_custom_proxy() {
        let previous = sona_core::network::global_network_proxy_config();
        sona_core::network::set_global_network_proxy_config(
            sona_core::network::NetworkProxyConfig {
                mode: sona_core::network::NetworkProxyMode::Custom,
                url: String::new(),
                ..Default::default()
            },
        );
        let state = DownloadState::new();
        let res = state.client();
        sona_core::network::set_global_network_proxy_config(previous);
        assert!(res.is_err());
    }

    #[tokio::test]
    async fn duplicate_in_process_model_download_joins_owner_and_shares_result() {
        let state = DownloadState::new();

        let owner = state
            .acquire_or_join_model_download("sensevoice".to_string(), "dl-firstguide".to_string());
        let (owner_guard, owner_cancel) = match owner {
            ModelDownloadSlot::Owner {
                download_id,
                cancel,
                guard,
            } => {
                assert_eq!(download_id, "dl-firstguide");
                assert_eq!(guard.download_id(), Some("dl-firstguide"));
                (guard, cancel)
            }
            ModelDownloadSlot::Joined { .. } => panic!("expected owner slot"),
        };

        state.update_progress("dl-firstguide", 50, 100);

        let joined = state
            .acquire_or_join_model_download("sensevoice".to_string(), "dl-settings".to_string());
        let (canonical_id, mut rx, alias_guard) = match joined {
            ModelDownloadSlot::Joined {
                canonical_download_id,
                completion_rx,
                _alias_guard,
            } => (canonical_download_id, completion_rx, _alias_guard),
            ModelDownloadSlot::Owner { .. } => panic!("expected joined slot"),
        };
        assert_eq!(canonical_id, "dl-firstguide");

        // list_active_downloads exposes only the canonical entry (not the alias)
        let active = state.list_active_downloads().await;
        assert_eq!(
            active,
            vec![ActiveDownloadSnapshot {
                download_id: "dl-firstguide".to_string(),
                model_id: Some("sensevoice".to_string()),
                downloaded_bytes: 50,
                total_bytes: 100,
                status: "downloading",
            }]
        );

        // Cancelling by alias id, canonical id, or model_id all resolve to owner_cancel
        let by_alias = state
            .cancellation_for_download("dl-settings")
            .await
            .unwrap();
        let by_model = state.cancellation_for_download("sensevoice").await.unwrap();
        assert!(by_alias.ptr_eq(&owner_cancel));
        assert!(by_model.ptr_eq(&owner_cancel));

        let waiter =
            tokio::spawn(
                async move { rx.wait_for(|v| v.is_some()).await.unwrap().clone().unwrap() },
            );

        owner_guard.finish(Ok("/models/sensevoice".to_string()));
        drop(alias_guard);

        assert_eq!(waiter.await.unwrap(), Ok("/models/sensevoice".to_string()));
        assert!(!state.has_active_downloads().await);
        assert!(state.list_active_downloads().await.is_empty());
    }

    #[tokio::test]
    async fn dropping_owner_guard_unblocks_joiner_and_cleans_registry() {
        let state = DownloadState::new();
        let owner = state.acquire_or_join_model_download("vad".to_string(), "dl-1".to_string());
        let owner_guard = match owner {
            ModelDownloadSlot::Owner { guard, .. } => guard,
            ModelDownloadSlot::Joined { .. } => panic!("expected owner"),
        };
        let joined = state.acquire_or_join_model_download("vad".to_string(), "dl-2".to_string());
        let (mut rx, alias_guard) = match joined {
            ModelDownloadSlot::Joined {
                completion_rx,
                _alias_guard,
                ..
            } => (completion_rx, _alias_guard),
            ModelDownloadSlot::Owner { .. } => panic!("expected joined"),
        };

        drop(owner_guard);
        let outcome = rx.wait_for(|v| v.is_some()).await.unwrap().clone().unwrap();
        assert_eq!(outcome, Err("Download cancelled".to_string()));

        drop(alias_guard);
        assert!(!state.has_active_downloads().await);
    }

    #[test]
    fn progress_emit_throttle_limits_high_frequency_updates_and_keeps_endpoints() {
        let mut throttle = ProgressEmitThrottle::new();
        let t0 = std::time::Instant::now();

        // First progress always emits immediately.
        assert!(throttle.should_emit(1024, 10_000, t0));
        // Rapid chunks within 100ms are suppressed.
        assert!(!throttle.should_emit(2048, 10_000, t0 + std::time::Duration::from_millis(10)));
        assert!(!throttle.should_emit(4096, 10_000, t0 + std::time::Duration::from_millis(50)));
        // After 100ms, emits again.
        assert!(throttle.should_emit(6144, 10_000, t0 + std::time::Duration::from_millis(105)));
        // Failover restart (downloaded decreased) emits immediately.
        assert!(throttle.should_emit(512, 10_000, t0 + std::time::Duration::from_millis(120)));
        // Final 100% always emits immediately even within 100ms.
        assert!(throttle.should_emit(10_000, 10_000, t0 + std::time::Duration::from_millis(130)));
        // Duplicate final 100% within 100ms is suppressed.
        assert!(!throttle.should_emit(10_000, 10_000, t0 + std::time::Duration::from_millis(140)));
    }

    #[tokio::test]
    async fn notify_download_sets_sticky_cancellation_flag() {
        let state = DownloadState::new();
        let owner =
            state.acquire_or_join_model_download("vad".to_string(), "dl-sticky".to_string());
        let (cancel, _guard) = match owner {
            ModelDownloadSlot::Owner { cancel, guard, .. } => (cancel, guard),
            ModelDownloadSlot::Joined { .. } => panic!("expected owner"),
        };

        assert!(!cancel.is_cancelled());
        assert!(state.notify_download("dl-sticky").await);
        assert!(cancel.is_cancelled());

        // Subsequent await resolves immediately without needing another notify.
        tokio::time::timeout(std::time::Duration::from_millis(50), cancel.cancelled())
            .await
            .expect("sticky cancellation should resolve immediately");
    }

    #[tokio::test]
    async fn concurrency_queue_queues_excess_downloads_and_supports_cancel_while_queued() {
        let state = DownloadState::with_max_concurrent(1);
        let emitter = Arc::new(crate::platform::event::MockEventEmitter::new());
        let temp = tempfile::tempdir().unwrap();
        let models_dir = temp.path().to_path_buf();

        // Hold the sole concurrency slot to simulate an active download.
        let held_permit = state
            .concurrency_limiter
            .clone()
            .try_acquire_owned()
            .expect("slot 1 available");

        let state_for_task = state.clone();
        let emitter_for_task: Arc<dyn crate::platform::event::EventEmitterPort> = emitter.clone();
        let models_dir_for_task = models_dir.clone();
        let queued_task = tokio::spawn(async move {
            download_preset_model_with_preferences(
                emitter_for_task,
                &models_dir_for_task,
                &state_for_task,
                "silero-v5-vad".to_string(),
                "dl-queued-1".to_string(),
                sona_core::network::MirrorPreferences::default(),
            )
            .await
        });

        // Wait until the queued task enters the queue and emits status="queued".
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let snapshots = state.list_active_downloads().await;
                if snapshots
                    .iter()
                    .any(|s| s.download_id == "dl-queued-1" && s.status == "queued")
                {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("task should enter queued state");

        // Cancelling while queued resolves immediately without releasing held_permit.
        assert!(state.notify_download("dl-queued-1").await);
        let outcome = tokio::time::timeout(std::time::Duration::from_secs(2), queued_task)
            .await
            .expect("queued cancel should not block on held permit")
            .unwrap();
        assert_eq!(outcome, Err("Download cancelled".to_string()));
        assert!(!state.has_active_downloads().await);

        let emitted_statuses: Vec<String> = emitter
            .emitted
            .lock()
            .unwrap()
            .iter()
            .filter(|(ev, _)| ev == DOWNLOAD_STATUS_EVENT)
            .filter_map(|(_, payload)| {
                payload
                    .get("status")
                    .and_then(|v| v.as_str())
                    .map(String::from)
            })
            .collect();
        assert_eq!(emitted_statuses, vec!["queued", "cancelled"]);

        drop(held_permit);
    }
}
