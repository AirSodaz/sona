//! Pure Rust desktop domain services container.
//!
//! This module and its children strictly prohibit any dependency on `tauri::*`.

use std::path::PathBuf;
use std::sync::Arc;

pub use sona_core::ports::event::EventEmitterPort;

use crate::integrations::asr::AsrState;
use crate::integrations::audio::AudioState;
use crate::platform::app_config::AppConfigService;
use crate::platform::database::DesktopSqliteState;
use crate::platform::history_repository::{
    HistoryRepositoryState, HistoryService, PreparedBackupImportState,
};
use crate::platform::model_downloads::DownloadState;
use crate::platform::project_repository::ProjectService;
use crate::platform::sync::DesktopSyncManager;
use crate::platform::sync_credential_store::DesktopCredentialStore;
#[cfg(not(test))]
use crate::platform::sync_credential_store::DesktopMasterKeyProvider;
use crate::platform::task_ledger_repository::TaskLedgerService;
use sona_core::ports::time::ClockPort;
use sona_runtime_fs::SystemClock;
use sona_sqlite::MasterKeyProvider;

pub mod db_runner;

pub use db_runner::*;

#[derive(Clone, Default)]
pub struct DesktopRecordingSessionTracker {
    inner: Arc<tokio::sync::Mutex<Option<crate::platform::agent_control::ActiveRecordingSession>>>,
    completed_wav_paths: Arc<tokio::sync::Mutex<std::collections::HashMap<String, String>>>,
    session_cleared_notify: Arc<tokio::sync::Notify>,
    operation_lock: Arc<tokio::sync::Mutex<()>>,
}

impl DesktopRecordingSessionTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn handle(
        &self,
    ) -> Arc<tokio::sync::Mutex<Option<crate::platform::agent_control::ActiveRecordingSession>>>
    {
        self.inner.clone()
    }

    pub async fn lock(
        &self,
    ) -> tokio::sync::MutexGuard<'_, Option<crate::platform::agent_control::ActiveRecordingSession>>
    {
        self.inner.lock().await
    }

    pub async fn has_active_session(&self) -> bool {
        self.inner.lock().await.is_some()
    }

    pub fn operation_lock_handle(&self) -> Arc<tokio::sync::Mutex<()>> {
        self.operation_lock.clone()
    }

    pub async fn lock_operation(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.operation_lock.lock().await
    }

    pub async fn cache_saved_wav_path(&self, consumer_id: String, path: String) {
        let mut map = self.completed_wav_paths.lock().await;
        map.insert(consumer_id, path);
    }

    pub async fn take_cached_saved_wav_path(&self, consumer_id: &str) -> Option<String> {
        let mut map = self.completed_wav_paths.lock().await;
        map.remove(consumer_id)
    }

    pub async fn clear_cached_saved_wav_paths(&self) {
        let mut map = self.completed_wav_paths.lock().await;
        map.clear();
    }

    pub async fn get_cached_saved_wav_path(&self, consumer_id: &str) -> Option<String> {
        let map = self.completed_wav_paths.lock().await;
        map.get(consumer_id).cloned()
    }

    pub fn notify_cleared(&self) {
        self.session_cleared_notify.notify_waiters();
    }

    pub fn notified_cleared(&self) -> tokio::sync::futures::Notified<'_> {
        self.session_cleared_notify.notified()
    }

    pub async fn wait_cleared(&self) {
        self.session_cleared_notify.notified().await;
    }
}

/// Pure Rust container aggregating all desktop domain services.
///
/// Strictly prohibits any dependency on `tauri::*`.
#[derive(Clone)]
pub struct DesktopServices {
    pub app_local_data_dir: PathBuf,
    pub app_log_dir: PathBuf,
    pub sqlite: DesktopSqliteState,
    pub projects: Arc<ProjectService>,
    pub history: Arc<HistoryService>,
    pub config: Arc<AppConfigService>,
    pub credentials: Arc<DesktopCredentialStore>,
    pub sync: Arc<DesktopSyncManager>,
    pub task_ledger: Arc<TaskLedgerService>,
    pub audio: Arc<AudioState>,
    pub asr: Arc<AsrState>,
    pub downloads: Arc<DownloadState>,
    pub emitter: Arc<dyn EventEmitterPort>,
    pub recording_session: DesktopRecordingSessionTracker,
    pub local_model_pool: Arc<crate::integrations::models::LocalModelPool>,
    /// Legacy translation model pool.
    ///
    /// Deprecated: superseded by unified [`LocalModelPool`](crate::integrations::models::LocalModelPool).
    /// Retained for backwards compatibility.
    pub translation_pool: Arc<crate::integrations::translation::TranslationModelPool>,
    pub local_nmt_semaphore: Arc<tokio::sync::Semaphore>,
    pub local_llm_semaphore: Arc<tokio::sync::Semaphore>,
}

#[derive(Default)]
pub struct DesktopServicesBuilder {
    app_local_data_dir: Option<PathBuf>,
    app_log_dir: Option<PathBuf>,
    sqlite: Option<DesktopSqliteState>,
    sync_config_path: Option<PathBuf>,
    emitter: Option<Arc<dyn EventEmitterPort>>,
    history_state: Option<HistoryRepositoryState>,
    backup_state: Option<PreparedBackupImportState>,
    credential_key_dir: Option<PathBuf>,
    credential_master_key_provider: Option<Arc<dyn MasterKeyProvider>>,
    audio: Option<Arc<AudioState>>,
    asr: Option<Arc<AsrState>>,
    downloads: Option<Arc<DownloadState>>,
    local_model_pool: Option<Arc<crate::integrations::models::LocalModelPool>>,
    translation_pool: Option<Arc<crate::integrations::translation::TranslationModelPool>>,
}

impl DesktopServicesBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn app_local_data_dir(mut self, path: PathBuf) -> Self {
        self.app_local_data_dir = Some(path);
        self
    }

    pub fn app_log_dir(mut self, path: PathBuf) -> Self {
        self.app_log_dir = Some(path);
        self
    }

    pub fn sqlite(mut self, sqlite: DesktopSqliteState) -> Self {
        self.sqlite = Some(sqlite);
        self
    }

    pub fn sync_config_path(mut self, path: PathBuf) -> Self {
        self.sync_config_path = Some(path);
        self
    }

    pub fn event_emitter(mut self, emitter: Arc<dyn EventEmitterPort>) -> Self {
        self.emitter = Some(emitter);
        self
    }

    pub fn history_state(mut self, state: HistoryRepositoryState) -> Self {
        self.history_state = Some(state);
        self
    }

    pub fn backup_state(mut self, state: PreparedBackupImportState) -> Self {
        self.backup_state = Some(state);
        self
    }

    pub fn credential_master_key_provider(mut self, provider: Arc<dyn MasterKeyProvider>) -> Self {
        self.credential_master_key_provider = Some(provider);
        self
    }

    pub fn credential_key_dir(mut self, path: PathBuf) -> Self {
        self.credential_key_dir = Some(path);
        self
    }

    pub fn audio(mut self, audio: Arc<AudioState>) -> Self {
        self.audio = Some(audio);
        self
    }

    pub fn asr(mut self, asr: Arc<AsrState>) -> Self {
        self.asr = Some(asr);
        self
    }

    pub fn downloads(mut self, downloads: Arc<DownloadState>) -> Self {
        self.downloads = Some(downloads);
        self
    }

    pub fn local_model_pool(
        mut self,
        local_model_pool: Arc<crate::integrations::models::LocalModelPool>,
    ) -> Self {
        self.local_model_pool = Some(local_model_pool);
        self
    }

    pub fn translation_pool(
        mut self,
        translation_pool: Arc<crate::integrations::translation::TranslationModelPool>,
    ) -> Self {
        self.translation_pool = Some(translation_pool);
        self
    }
    pub fn build(self) -> Result<DesktopServices, String> {
        let sqlite = self
            .sqlite
            .ok_or_else(|| "DesktopSqliteState is required to build DesktopServices".to_string())?;
        let emitter = self
            .emitter
            .ok_or_else(|| "EventEmitterPort is required to build DesktopServices".to_string())?;

        let app_local_data_dir = self.app_local_data_dir.unwrap_or_else(|| {
            sqlite
                .current_context()
                .map(|ctx| ctx.app_data_dir().to_path_buf())
                .unwrap_or_else(|_| PathBuf::from("."))
        });

        let app_log_dir = self
            .app_log_dir
            .unwrap_or_else(|| app_local_data_dir.join("logs"));

        let sync_config_path = self
            .sync_config_path
            .unwrap_or_else(|| app_local_data_dir.join(crate::platform::sync::SYNC_CONFIG_FILE));

        let history_state = self.history_state.unwrap_or_default();
        let backup_state = self.backup_state.unwrap_or_default();
        let credential_key_dir = self
            .credential_key_dir
            .unwrap_or_else(|| app_local_data_dir.clone());
        let key_provider: Arc<dyn MasterKeyProvider> =
            self.credential_master_key_provider.unwrap_or_else(|| {
                #[cfg(test)]
                {
                    let _ = &credential_key_dir;
                    Arc::new(sona_sqlite::StaticMasterKeyProvider([0x42_u8; 32]))
                }
                #[cfg(not(test))]
                {
                    Arc::new(DesktopMasterKeyProvider::with_sqlite(
                        credential_key_dir,
                        sqlite.clone(),
                    ))
                }
            });

        let projects = Arc::new(ProjectService::new(sqlite.clone()));
        let credentials = Arc::new(DesktopCredentialStore::with_key_provider(
            sqlite.clone(),
            key_provider,
        ));
        let now_ms = SystemClock.now_ms().unwrap_or(0);
        if let Err(err) = credentials.migrate_legacy_app_config_credentials_sync(now_ms) {
            log::warn!("[Credentials] Legacy credential migration deferred or failed: {err}");
        }
        let history = Arc::new(HistoryService::with_credentials(
            sqlite.clone(),
            history_state,
            backup_state,
            Arc::clone(&credentials),
        ));
        let config = Arc::new(AppConfigService::new(sqlite.clone()));
        let sync = Arc::new(DesktopSyncManager::new(
            sync_config_path,
            sqlite.clone(),
            Arc::clone(&credentials),
        ));
        let task_ledger = Arc::new(TaskLedgerService::new(sqlite.clone(), Arc::clone(&emitter)));

        let audio = self.audio.unwrap_or_else(|| Arc::new(AudioState::new()));
        let asr = self.asr.unwrap_or_else(|| Arc::new(AsrState::new()));
        sona_core::runtime::model_memory::ModelMemoryRegistry::global().install_probe(Arc::new(
            crate::platform::models::memory_probe::DesktopMemoryProbe::new(),
        ));
        let downloads = self
            .downloads
            .unwrap_or_else(|| Arc::new(DownloadState::new()));
        let recording_session = DesktopRecordingSessionTracker::new();
        let local_model_pool = match self.local_model_pool {
            Some(pool) => pool,
            None => crate::integrations::models::LocalModelPool::new(),
        };
        if let Ok(Some(mode_val)) = config.get_setting("localModelReleaseMode")
            && let Some(mode_str) = mode_val.as_str()
        {
            local_model_pool.set_release_mode(mode_str.into());
        }
        let keep_live_asr_resident = config
            .get_setting("keepLiveAsrResident")
            .ok()
            .flatten()
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        asr.set_live_asr_resident(keep_live_asr_resident);
        let game_enabled = config
            .get_setting("gameModeEnabled")
            .ok()
            .flatten()
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let game_procs = config
            .get_setting("gameModeProcessList")
            .ok()
            .flatten()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default();
        local_model_pool.set_game_mode(game_enabled, &game_procs);
        local_model_pool.set_gpu_acceleration_provider(Some(
            crate::integrations::llm::gpu_acceleration_provider(Arc::clone(&config)),
        ));
        {
            let asr_for_pruner = Arc::clone(&asr);
            local_model_pool.set_external_idle_pruner(Some(Arc::new(move |max_idle| {
                let asr = Arc::clone(&asr_for_pruner);
                Box::pin(async move { asr.prune_idle_batch_models_with_policy(max_idle).await })
            })));
            let asr_for_busy = Arc::clone(&asr);
            let recording_session_for_busy = recording_session.clone();
            local_model_pool.set_asr_busy_checker(Some(Arc::new(move || {
                let asr = Arc::clone(&asr_for_busy);
                let recording_session = recording_session_for_busy.clone();
                Box::pin(async move {
                    asr.is_busy().await || recording_session.has_active_session().await
                })
            })));
        }
        let translation_pool = self.translation_pool.unwrap_or_else(|| {
            let pool = crate::integrations::translation::TranslationModelPool::new();
            pool.set_gpu_acceleration_provider(Some(
                crate::integrations::llm::gpu_acceleration_provider(Arc::clone(&config)),
            ));
            Arc::new(pool)
        });
        let local_nmt_semaphore = Arc::new(tokio::sync::Semaphore::new(1));
        let local_llm_semaphore = Arc::new(tokio::sync::Semaphore::new(1));

        Ok(DesktopServices {
            app_local_data_dir,
            app_log_dir,
            sqlite,
            projects,
            history,
            config,
            credentials,
            sync,
            task_ledger,
            audio,
            asr,
            downloads,
            emitter,
            recording_session,
            local_model_pool,
            translation_pool,
            local_nmt_semaphore,
            local_llm_semaphore,
        })
    }
}

impl DesktopServices {
    pub fn builder() -> DesktopServicesBuilder {
        DesktopServicesBuilder::new()
    }

    pub fn app_local_data_dir(&self) -> &std::path::Path {
        &self.app_local_data_dir
    }

    pub fn app_log_dir(&self) -> &std::path::Path {
        &self.app_log_dir
    }

    pub fn active_data_dir(&self) -> PathBuf {
        crate::platform::storage_location::resolve_active_data_dir(&self.app_local_data_dir)
    }

    pub fn active_models_dir(&self) -> PathBuf {
        let active_data_dir = self.active_data_dir();
        crate::platform::storage_location::resolve_active_models_dir(
            &self.app_local_data_dir,
            &active_data_dir,
        )
    }

    pub fn storage_directories_info(
        &self,
    ) -> crate::platform::storage_location::StorageDirectoriesInfo {
        crate::platform::storage_location::get_storage_directories_info_for_path(
            &self.app_local_data_dir,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::event::MockEventEmitter;

    #[tokio::test]
    async fn test_desktop_services_composition_without_tauri() {
        let temp = tempfile::tempdir().unwrap();
        let ctx = Arc::new(sona_sqlite::SqliteApplicationContext::open(temp.path()).unwrap());
        let sqlite = DesktopSqliteState::new(ctx);
        let emitter = Arc::new(MockEventEmitter::new());

        let services = DesktopServices::builder()
            .app_local_data_dir(temp.path().to_path_buf())
            .sqlite(sqlite)
            .event_emitter(emitter)
            .sync_config_path(temp.path().join("sync.json"))
            .build()
            .unwrap();

        // Verify individual service calls through DesktopServices facade
        let projects = services.projects.list().await.unwrap();
        assert_eq!(projects.len(), 0);

        let config = services.config.load().unwrap();
        assert_eq!(config, None);

        let sync_status = services.sync.get_status().await.unwrap();
        assert_eq!(
            sync_status.state,
            sona_core::sync::SyncLifecycleState::Disabled
        );

        let ledger_snapshot = services.task_ledger.load_snapshot().await.unwrap();
        assert_eq!(ledger_snapshot.tasks.len(), 0);

        let history_items = services
            .history
            .query_db(|s| s.list_items(Default::default()))
            .await
            .unwrap();
        assert_eq!(history_items.len(), 0);

        // Verify decoupled storage path resolution
        assert_eq!(services.app_local_data_dir(), temp.path());
        assert_eq!(services.app_log_dir(), temp.path().join("logs"));
        assert_eq!(services.active_data_dir(), temp.path());
        assert_eq!(services.active_models_dir(), temp.path().join("models"));
        let dirs_info = services.storage_directories_info();
        assert_eq!(
            std::path::Path::new(&dirs_info.data_dir),
            services.active_data_dir()
        );
        assert_eq!(
            std::path::Path::new(&dirs_info.models_dir),
            services.active_models_dir()
        );
    }

    #[tokio::test]
    async fn test_desktop_services_hot_reload() {
        use sona_core::project::ProjectCreateInput;

        let temp1 = tempfile::tempdir().unwrap();
        let temp2 = tempfile::tempdir().unwrap();

        let ctx1 = Arc::new(sona_sqlite::SqliteApplicationContext::open(temp1.path()).unwrap());
        let sqlite = DesktopSqliteState::new(ctx1);
        let emitter = Arc::new(MockEventEmitter::new());

        let services = DesktopServices::builder()
            .sqlite(sqlite)
            .event_emitter(emitter)
            .sync_config_path(temp1.path().join("sync.json"))
            .build()
            .unwrap();

        // 1. Create a project in context 1
        services
            .projects
            .create(ProjectCreateInput {
                name: "Project in Context 1".to_string(),
                description: None,
                icon: None,
                color: None,
                pipeline: None,
            })
            .await
            .unwrap();
        assert_eq!(services.projects.list().await.unwrap().len(), 1);

        // 2. Hot-reload sqlite context to context 2
        let ctx2 = Arc::new(sona_sqlite::SqliteApplicationContext::open(temp2.path()).unwrap());
        services.sqlite.reload(ctx2).unwrap();

        // 3. Verify services dynamically sees context 2 without stale connection or crash
        assert_eq!(services.projects.list().await.unwrap().len(), 0);

        // 4. Create a project in context 2
        services
            .projects
            .create(ProjectCreateInput {
                name: "Project in Context 2".to_string(),
                description: None,
                icon: None,
                color: None,
                pipeline: None,
            })
            .await
            .unwrap();
        assert_eq!(services.projects.list().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn test_desktop_recording_session_tracker_notify_and_wait() {
        let tracker = DesktopRecordingSessionTracker::new();
        let tracker_clone = tracker.clone();

        let handle = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            tracker_clone.notify_cleared();
        });

        let wait_res = tokio::time::timeout(
            std::time::Duration::from_millis(500),
            tracker.wait_cleared(),
        )
        .await;

        assert!(
            wait_res.is_ok(),
            "wait_cleared should be notified promptly without timing out"
        );
        handle.await.unwrap();
    }

    #[tokio::test]
    async fn test_desktop_recording_session_tracker_operation_lock() {
        let tracker = DesktopRecordingSessionTracker::new();
        let tracker_clone = tracker.clone();

        let guard = tracker.lock_operation().await;
        let op_handle = tracker_clone.operation_lock_handle();
        assert!(
            op_handle.try_lock().is_err(),
            "operation lock should be held by tracker"
        );
        drop(guard);

        assert!(
            op_handle.try_lock().is_ok(),
            "operation lock should be free after drop"
        );
    }
}
