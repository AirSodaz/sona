pub(crate) mod llm_helpers;
mod state;
use serde::Serialize;
use sona_application::history::HistoryMutationService;
use sona_application::history::HistoryQueryService;
use sona_archive::FsBackupAdapter;
use sona_core::backup::{
    BackupApplyPreparedImportRequest, BackupApplyResult, BackupDataset, BackupError,
    BackupExportRequest, BackupPrepareImportRequest, BackupRestoreDataset, BackupStateRepository,
};
use sona_core::config::strip_config_credentials;
use sona_core::history::mutation_repository::HistoryMutationError;
use sona_core::history_store::{HistoryStore, HistoryStoreError};
use sona_runtime_fs::{SystemClock, UuidGenerator};
pub use sona_sqlite::history_store as sqlite_store;
use sona_sqlite::{SqliteApplicationContext, SqliteBackupStateRepository};
pub use sqlite_store::SqliteHistoryStore;
use std::sync::Arc;

use crate::platform::database::DesktopSqliteState;
use crate::platform::sync_credential_store::DesktopCredentialStore;
use crate::services::db_runner::{
    map_err_string, run_sqlite_task_locked_transport, run_sqlite_task_transport, spawn_blocking_map,
};

// Re-exports from history platform adapter modules
pub use sona_core::history::transcript_diff::{
    build_transcript_diff, restore_transcript_diff_rows,
};
pub use sona_core::history::{
    BackupManifest, BackupManifestCounts, BackupManifestScopes, ExportBackupArchiveRequest,
    HistoryAudioCleanupReport, HistoryAudioCleanupRequest, HistoryAudioStatus,
    HistoryBackupSnapshot, HistoryCreateLiveDraftRequest, HistoryDraftSource, HistoryItemKind,
    HistoryItemRecord, HistoryItemStatus, HistoryListOptions, HistorySaveImportedFileRequest,
    HistorySaveRecordingRequest, HistoryWorkspaceDateFilter, HistoryWorkspaceFilterType,
    HistoryWorkspaceItemCounts, HistoryWorkspaceItemSearchMatch, HistoryWorkspaceQueryRequest,
    HistoryWorkspaceQueryResult, HistoryWorkspaceScope, HistoryWorkspaceSearchRange,
    HistoryWorkspaceSearchSnippet, HistoryWorkspaceSortOrder, HistoryWorkspaceSummary,
    LiveRecordingDraftResult, PreparedBackupImport, TranscriptDiffResult, TranscriptDiffRow,
    TranscriptDiffStatus, TranscriptSnapshotMetadata, TranscriptSnapshotReason,
    TranscriptSnapshotRecord,
};
pub use sona_core::history::{item_factory, transcript_payload, workspace_query};
pub use state::{HistoryRepositoryState, PreparedBackupImportState};

pub(crate) const HISTORY_DIR_NAME: &str = "history";

pub(crate) fn history_store(context: &SqliteApplicationContext) -> SqliteHistoryStore {
    context.history_store(Arc::new(SystemClock), Arc::new(UuidGenerator))
}

pub struct DesktopBackupStateRepository {
    inner: SqliteBackupStateRepository,
    credentials: Option<Arc<DesktopCredentialStore>>,
}

impl DesktopBackupStateRepository {
    pub fn new(
        inner: SqliteBackupStateRepository,
        credentials: Option<Arc<DesktopCredentialStore>>,
    ) -> Self {
        Self { inner, credentials }
    }
}

impl BackupStateRepository for DesktopBackupStateRepository {
    fn snapshot(&self) -> Result<BackupDataset, BackupError> {
        self.snapshot_for_export(true)
    }

    fn snapshot_for_export(&self, include_credentials: bool) -> Result<BackupDataset, BackupError> {
        let mut dataset = self.inner.snapshot()?;
        if include_credentials && let Some(credentials) = &self.credentials {
            let local_creds = credentials
                .list_records_sync()
                .map_err(|err| BackupError::State(err.to_string()))?;
            dataset.credentials = local_creds;
        }
        Ok(dataset)
    }

    fn replace_all(&self, dataset: BackupRestoreDataset) -> Result<BackupApplyResult, BackupError> {
        let restore_credentials = dataset.restore_credentials && !dataset.credentials.is_empty();
        let restored_credentials = dataset.credentials;
        let mut clean_state = dataset.config_state;
        if let Ok(mut raw) =
            serde_json::from_str::<serde_json::Value>(&clean_state.base_config_json)
        {
            strip_config_credentials(&mut raw);
            if let Ok(cleaned_json) = serde_json::to_string(&raw) {
                clean_state.base_config_json = cleaned_json;
            }
        }
        let prepared_sealed = if restore_credentials {
            if let Some(credentials) = &self.credentials {
                Some(
                    credentials
                        .seal_records_sync(&restored_credentials)
                        .map_err(|err| BackupError::State(err.to_string()))?,
                )
            } else {
                None
            }
        } else {
            None
        };
        let sanitized_dataset = BackupRestoreDataset {
            import_id: dataset.import_id,
            manifest: dataset.manifest,
            config_state: clean_state,
            tags: dataset.tags,
            history: dataset.history,
            automation: dataset.automation,
            analytics_content: dataset.analytics_content,
            credentials: Vec::new(),
            restore_credentials,
        };
        self.inner
            .replace_all_with_tx_hook(sanitized_dataset, |tx| {
                if restore_credentials && let Some(sealed) = prepared_sealed.as_deref() {
                    DesktopCredentialStore::replace_records_in_tx(tx, sealed)?;
                }
                Ok(())
            })
    }
}

/// Pure Rust History domain service without any Tauri dependency.
#[derive(Clone)]
pub struct HistoryService {
    sqlite: DesktopSqliteState,
    state: HistoryRepositoryState,
    backup_state: PreparedBackupImportState,
    credentials: Option<Arc<DesktopCredentialStore>>,
}

impl HistoryService {
    pub fn new(
        sqlite: DesktopSqliteState,
        state: HistoryRepositoryState,
        backup_state: PreparedBackupImportState,
    ) -> Self {
        Self {
            sqlite,
            state,
            backup_state,
            credentials: None,
        }
    }

    pub fn with_credentials(
        sqlite: DesktopSqliteState,
        state: HistoryRepositoryState,
        backup_state: PreparedBackupImportState,
        credentials: Arc<DesktopCredentialStore>,
    ) -> Self {
        Self {
            sqlite,
            state,
            backup_state,
            credentials: Some(credentials),
        }
    }

    pub fn sqlite(&self) -> &DesktopSqliteState {
        &self.sqlite
    }

    pub fn state(&self) -> &HistoryRepositoryState {
        &self.state
    }

    pub fn backup_state(&self) -> &PreparedBackupImportState {
        &self.backup_state
    }

    pub fn is_file_task_active(&self) -> bool {
        self.state.is_file_task_active()
    }

    pub async fn query_db<T, F>(&self, task: F) -> Result<T, String>
    where
        T: Send + Serialize + 'static,
        F: FnOnce(HistoryQueryService) -> Result<T, HistoryStoreError> + Send + 'static,
    {
        run_history_query_db_task(&self.sqlite, task).await
    }

    pub async fn mutation_db<T, F>(&self, task: F) -> Result<T, String>
    where
        T: Send + Serialize + 'static,
        F: FnOnce(HistoryMutationService) -> Result<T, HistoryMutationError> + Send + 'static,
    {
        run_history_mutation_db_task(&self.sqlite, task).await
    }

    pub async fn mutation_file<T, F>(&self, task: F) -> Result<T, String>
    where
        T: Send + Serialize + 'static,
        F: FnOnce(HistoryMutationService) -> Result<T, HistoryMutationError> + Send + 'static,
    {
        run_history_mutation_file_task(&self.sqlite, &self.state, task).await
    }

    pub async fn file_task<T, F>(&self, task: F) -> Result<T, String>
    where
        T: Send + Serialize + 'static,
        F: FnOnce(SqliteHistoryStore) -> Result<T, HistoryStoreError> + Send + 'static,
    {
        run_history_file_task(&self.sqlite, &self.state, task).await
    }

    pub async fn db_task<T, F>(&self, task: F) -> Result<T, String>
    where
        T: Send + Serialize + 'static,
        F: FnOnce(SqliteHistoryStore) -> Result<T, HistoryStoreError> + Send + 'static,
    {
        run_history_db_task(&self.sqlite, task).await
    }

    pub async fn export_backup_archive(
        &self,
        request: ExportBackupArchiveRequest,
    ) -> Result<BackupManifest, String> {
        export_backup_archive(
            &self.sqlite,
            &self.backup_state,
            self.credentials.clone(),
            request,
        )
        .await
    }

    pub async fn prepare_backup_import(
        &self,
        archive_path: String,
        password: Option<String>,
    ) -> Result<PreparedBackupImport, String> {
        prepare_backup_import(
            &self.sqlite,
            &self.backup_state,
            self.credentials.clone(),
            archive_path,
            password,
        )
        .await
    }

    pub async fn apply_prepared_history_import(
        &self,
        import_id: String,
        restore_credentials: bool,
    ) -> Result<(), String> {
        apply_prepared_history_import(
            &self.sqlite,
            &self.backup_state,
            self.credentials.clone(),
            import_id,
            restore_credentials,
        )
        .await
    }

    pub async fn dispose_prepared_backup_import(&self, import_id: String) -> Result<(), String> {
        dispose_prepared_backup_import(
            &self.sqlite,
            &self.backup_state,
            self.credentials.clone(),
            import_id,
        )
        .await
    }

    pub fn ensure_history_folder(&self) -> Result<std::path::PathBuf, String> {
        ensure_history_folder(&self.sqlite, &self.state)
    }
}

pub async fn run_history_db_task<T, F>(sqlite: &DesktopSqliteState, task: F) -> Result<T, String>
where
    T: Send + Serialize + 'static,
    F: FnOnce(SqliteHistoryStore) -> Result<T, HistoryStoreError> + Send + 'static,
{
    run_sqlite_task_transport(sqlite, move |context| task(history_store(&context))).await
}

pub async fn run_history_file_task<T, F>(
    sqlite: &DesktopSqliteState,
    state: &HistoryRepositoryState,
    task: F,
) -> Result<T, String>
where
    T: Send + Serialize + 'static,
    F: FnOnce(SqliteHistoryStore) -> Result<T, HistoryStoreError> + Send + 'static,
{
    run_sqlite_task_locked_transport(sqlite, state.file_lock.clone(), move |context| {
        task(history_store(&context))
    })
    .await
}

pub async fn run_history_query_db_task<T, F>(
    sqlite: &DesktopSqliteState,
    task: F,
) -> Result<T, String>
where
    T: Send + Serialize + 'static,
    F: FnOnce(HistoryQueryService) -> Result<T, HistoryStoreError> + Send + 'static,
{
    run_sqlite_task_transport(sqlite, move |context| {
        let repository = Arc::new(history_store(&context));
        task(HistoryQueryService::new(repository))
    })
    .await
}

pub async fn run_history_mutation_file_task<T, F>(
    sqlite: &DesktopSqliteState,
    state: &HistoryRepositoryState,
    task: F,
) -> Result<T, String>
where
    T: Send + Serialize + 'static,
    F: FnOnce(HistoryMutationService) -> Result<T, HistoryMutationError> + Send + 'static,
{
    run_sqlite_task_locked_transport(sqlite, state.file_lock.clone(), move |context| {
        let repository = Arc::new(history_store(&context));
        task(HistoryMutationService::new(repository))
    })
    .await
}

pub async fn run_history_mutation_db_task<T, F>(
    sqlite: &DesktopSqliteState,
    task: F,
) -> Result<T, String>
where
    T: Send + Serialize + 'static,
    F: FnOnce(HistoryMutationService) -> Result<T, HistoryMutationError> + Send + 'static,
{
    run_sqlite_task_transport(sqlite, move |context| {
        let repository = Arc::new(history_store(&context));
        task(HistoryMutationService::new(repository))
    })
    .await
}

async fn run_backup_adapter_task<T, F>(
    sqlite: &DesktopSqliteState,
    state: &PreparedBackupImportState,
    credentials: Option<Arc<DesktopCredentialStore>>,
    task: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(
            &FsBackupAdapter<DesktopBackupStateRepository, SystemClock>,
        ) -> Result<T, BackupError>
        + Send
        + 'static,
{
    let context = sqlite.current_context()?;
    let archive = state.archive();
    spawn_blocking_map(move || {
        let repository =
            DesktopBackupStateRepository::new(context.backup_state_repository(), credentials);
        let adapter = FsBackupAdapter::with_archive(archive, repository, SystemClock);
        task(&adapter)
    })
    .await
}

pub async fn export_backup_archive(
    sqlite: &DesktopSqliteState,
    state: &PreparedBackupImportState,
    credentials: Option<Arc<DesktopCredentialStore>>,
    request: ExportBackupArchiveRequest,
) -> Result<BackupManifest, String> {
    run_backup_adapter_task(sqlite, state, credentials, move |adapter| {
        adapter.export_archive(BackupExportRequest {
            archive_path: request.archive_path,
            app_version: request.app_version,
            include_credentials: request.include_credentials,
            encryption_password: request.encryption_password,
            credential_scopes: request.credential_scopes,
        })
    })
    .await
}

pub async fn prepare_backup_import(
    sqlite: &DesktopSqliteState,
    state: &PreparedBackupImportState,
    credentials: Option<Arc<DesktopCredentialStore>>,
    archive_path: String,
    password: Option<String>,
) -> Result<PreparedBackupImport, String> {
    run_backup_adapter_task(sqlite, state, credentials, move |adapter| {
        adapter.prepare_import(BackupPrepareImportRequest {
            archive_path,
            password,
        })
    })
    .await
}

pub async fn apply_prepared_history_import(
    sqlite: &DesktopSqliteState,
    state: &PreparedBackupImportState,
    credentials: Option<Arc<DesktopCredentialStore>>,
    import_id: String,
    restore_credentials: bool,
) -> Result<(), String> {
    run_backup_adapter_task(sqlite, state, credentials, move |adapter| {
        adapter
            .apply_prepared_import(BackupApplyPreparedImportRequest {
                import_id,
                default_rule_set_name: "Default Rules".to_string(),
                restore_credentials,
            })
            .map(|_| ())
    })
    .await
}

pub async fn dispose_prepared_backup_import(
    sqlite: &DesktopSqliteState,
    state: &PreparedBackupImportState,
    credentials: Option<Arc<DesktopCredentialStore>>,
    import_id: String,
) -> Result<(), String> {
    run_backup_adapter_task(sqlite, state, credentials, move |adapter| {
        adapter.dispose_prepared_import(&import_id)
    })
    .await
}

/// Prepares and returns the history directory path without invoking OS opener.
pub fn ensure_history_folder(
    sqlite: &DesktopSqliteState,
    state: &HistoryRepositoryState,
) -> Result<std::path::PathBuf, String> {
    let context = sqlite.current_context()?;
    let app_local_data_dir = context.app_data_dir().to_path_buf();
    {
        let _guard = state.file_lock.lock().map_err(map_err_string)?;
        history_store(&context)
            .ensure_ready()
            .map_err(map_err_string)?;
    }
    Ok(app_local_data_dir.join(HISTORY_DIR_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_history_service_without_tauri() {
        let temp = tempfile::tempdir().unwrap();
        let ctx = Arc::new(sona_sqlite::SqliteApplicationContext::open(temp.path()).unwrap());
        let sqlite = DesktopSqliteState::new(ctx);
        let repo_state = HistoryRepositoryState::default();
        let backup_state = PreparedBackupImportState::default();
        let history_service = HistoryService::new(sqlite, repo_state, backup_state);

        let items = history_service
            .query_db(|service| service.list_items(HistoryListOptions::default()))
            .await
            .unwrap();
        assert_eq!(items.len(), 0);

        let folder = history_service.ensure_history_folder().unwrap();
        assert!(folder.ends_with(HISTORY_DIR_NAME));
    }

    #[test]
    fn desktop_backup_restore_atomically_replaces_and_purges_stale_credentials() {
        let temp = tempfile::tempdir().unwrap();
        let ctx = Arc::new(sona_sqlite::SqliteApplicationContext::open(temp.path()).unwrap());
        let sqlite = DesktopSqliteState::new(Arc::clone(&ctx));
        let credentials = Arc::new(DesktopCredentialStore::with_key_provider(
            sqlite.clone(),
            Arc::new(sona_sqlite::StaticMasterKeyProvider([0x55_u8; 32])),
        ));
        credentials
            .set_fields_sync(
                sona_core::sync::CredentialCategory::LlmProvider,
                "old-openai",
                std::collections::BTreeMap::from([(
                    "apiKey".to_string(),
                    "sk-old-stale".to_string(),
                )]),
                100,
            )
            .unwrap();

        let repo = DesktopBackupStateRepository::new(
            ctx.backup_state_repository(),
            Some(Arc::clone(&credentials)),
        );

        let restore_dataset = BackupRestoreDataset {
            import_id: "imp-1".to_string(),
            manifest: BackupManifest {
                schema_version: sona_core::backup::BACKUP_SCHEMA_VERSION,
                created_at: "2026-01-01T00:00:00.000Z".to_string(),
                app_version: "0.10.8".to_string(),
                history_mode: sona_core::backup::BACKUP_HISTORY_MODE.to_string(),
                encrypted: true,
                has_credentials: true,
                scopes: sona_core::backup::BackupManifestScopes {
                    config: true,
                    workspace: true,
                    history: true,
                    automation: true,
                    analytics: true,
                    credentials: true,
                },
                counts: sona_core::backup::BackupManifestCounts {
                    tags: 0,
                    history_items: 0,
                    transcript_files: 0,
                    summary_files: 0,
                    automation_rules: 0,
                    automation_processed_entries: 0,
                    analytics_files: 1,
                    credentials: 1,
                },
            },
            config_state: sona_core::config::AppConfigStoredState {
                base_config_json: serde_json::json!({
                    "mediaServers": [{
                        "id": "srv-restored",
                        "name": "Restored Emby",
                        "serverType": "emby",
                        "serverUrl": "http://127.0.0.1:8096"
                    }]
                })
                .to_string(),
                library: sona_core::config::AppConfigLibrary::default(),
                config_version: sona_core::config::CURRENT_CONFIG_VERSION,
                updated_at: 200,
                startup_projection: sona_core::config::AppConfigStartupProjection {
                    http_server_enabled: false,
                    host: "127.0.0.1".to_string(),
                    port: 14200,
                    api_key: String::new(),
                    max_concurrent: 2,
                    max_queue_size: 100,
                    max_upload_size_mb: 50,
                    job_ttl_minutes: 60,
                    max_streaming: 4,
                    ip_whitelist: "localhost".to_string(),
                    gpu_acceleration: "auto".to_string(),
                },
            },
            tags: Vec::new(),
            history: HistoryBackupSnapshot {
                items: Vec::new(),
                transcript_files: Vec::new(),
                summary_files: Vec::new(),
                snapshot_files: Vec::new(),
            },
            automation: sona_core::automation::repository::AutomationRepositoryState::default(),
            analytics_content: "[]".to_string(),
            credentials: vec![sona_core::sync::LocalCredentialRecord {
                entity_id: "media_server::srv-restored".to_string(),
                payload: sona_core::sync::SyncedCredentialPayload {
                    category: sona_core::sync::CredentialCategory::MediaServer,
                    target_id: "srv-restored".to_string(),
                    fields: std::collections::BTreeMap::from([(
                        "apiKey".to_string(),
                        "emby-restored".to_string(),
                    )]),
                    updated_at_ms: 200,
                },
            }],
            restore_credentials: true,
        };

        repo.replace_all(restore_dataset).unwrap();

        assert_eq!(
            credentials
                .get_fields_sync(
                    sona_core::sync::CredentialCategory::LlmProvider,
                    "old-openai"
                )
                .unwrap(),
            None
        );
        assert_eq!(
            credentials
                .get_fields_sync(
                    sona_core::sync::CredentialCategory::MediaServer,
                    "srv-restored"
                )
                .unwrap()
                .and_then(|f| f.get("apiKey").cloned())
                .as_deref(),
            Some("emby-restored")
        );
        let app_cfg = ctx
            .app_config_adapter(Arc::new(SystemClock))
            .load_config()
            .unwrap()
            .unwrap();
        assert!(
            !serde_json::to_string(&app_cfg)
                .unwrap()
                .contains("emby-restored")
        );

        // Restoring with restore_credentials=false preserves existing local credentials
        let preserve_dataset = BackupRestoreDataset {
            import_id: "restore-preserve-creds".to_string(),
            manifest: sona_core::backup::BackupManifest {
                schema_version: sona_core::backup::BACKUP_SCHEMA_VERSION,
                created_at: "2026-12-09T00:00:00.000Z".to_string(),
                app_version: "0.10.8".to_string(),
                history_mode: sona_core::backup::BACKUP_HISTORY_MODE.to_string(),
                encrypted: false,
                has_credentials: false,
                scopes: sona_core::backup::BackupManifestScopes {
                    config: true,
                    workspace: true,
                    history: true,
                    automation: true,
                    analytics: true,
                    credentials: false,
                },
                counts: sona_core::backup::BackupManifestCounts {
                    tags: 0,
                    history_items: 0,
                    transcript_files: 0,
                    summary_files: 0,
                    automation_rules: 0,
                    automation_processed_entries: 0,
                    analytics_files: 1,
                    credentials: 0,
                },
            },
            config_state: sona_core::config::AppConfigStoredState {
                base_config_json: serde_json::json!({}).to_string(),
                library: sona_core::config::AppConfigLibrary::default(),
                config_version: sona_core::config::CURRENT_CONFIG_VERSION,
                updated_at: 300,
                startup_projection: sona_core::config::AppConfigStartupProjection {
                    http_server_enabled: false,
                    host: "127.0.0.1".to_string(),
                    port: 14200,
                    api_key: String::new(),
                    max_concurrent: 2,
                    max_queue_size: 100,
                    max_upload_size_mb: 50,
                    job_ttl_minutes: 60,
                    max_streaming: 4,
                    ip_whitelist: "localhost".to_string(),
                    gpu_acceleration: "auto".to_string(),
                },
            },
            tags: Vec::new(),
            history: HistoryBackupSnapshot {
                items: Vec::new(),
                transcript_files: Vec::new(),
                summary_files: Vec::new(),
                snapshot_files: Vec::new(),
            },
            automation: sona_core::automation::repository::AutomationRepositoryState::default(),
            analytics_content: "[]".to_string(),
            credentials: Vec::new(),
            restore_credentials: false,
        };
        let snap_without_creds = repo.snapshot_for_export(false).unwrap();
        assert!(snap_without_creds.credentials.is_empty());

        repo.replace_all(preserve_dataset).unwrap();
        assert_eq!(
            credentials
                .get_fields_sync(
                    sona_core::sync::CredentialCategory::MediaServer,
                    "srv-restored"
                )
                .unwrap()
                .and_then(|f| f.get("apiKey").cloned())
                .as_deref(),
            Some("emby-restored")
        );

        let empty_creds_dataset = BackupRestoreDataset {
            import_id: "restore-empty-creds-guard".to_string(),
            restore_credentials: true,
            credentials: Vec::new(),
            manifest: sona_core::backup::BackupManifest {
                schema_version: sona_core::backup::BACKUP_SCHEMA_VERSION,
                created_at: "2026-12-09T00:00:00.000Z".to_string(),
                app_version: "0.10.8".to_string(),
                history_mode: sona_core::backup::BACKUP_HISTORY_MODE.to_string(),
                encrypted: false,
                has_credentials: false,
                scopes: sona_core::backup::BackupManifestScopes {
                    config: true,
                    workspace: true,
                    history: true,
                    automation: true,
                    analytics: true,
                    credentials: false,
                },
                counts: sona_core::backup::BackupManifestCounts {
                    tags: 0,
                    history_items: 0,
                    transcript_files: 0,
                    summary_files: 0,
                    automation_rules: 0,
                    automation_processed_entries: 0,
                    analytics_files: 1,
                    credentials: 0,
                },
            },
            config_state: sona_core::config::AppConfigStoredState {
                base_config_json: serde_json::json!({}).to_string(),
                library: sona_core::config::AppConfigLibrary::default(),
                config_version: sona_core::config::CURRENT_CONFIG_VERSION,
                updated_at: 300,
                startup_projection: sona_core::config::AppConfigStartupProjection {
                    http_server_enabled: false,
                    host: "127.0.0.1".to_string(),
                    port: 14200,
                    api_key: String::new(),
                    max_concurrent: 2,
                    max_queue_size: 100,
                    max_upload_size_mb: 50,
                    job_ttl_minutes: 60,
                    max_streaming: 4,
                    ip_whitelist: "localhost".to_string(),
                    gpu_acceleration: "auto".to_string(),
                },
            },
            tags: Vec::new(),
            history: HistoryBackupSnapshot {
                items: Vec::new(),
                transcript_files: Vec::new(),
                summary_files: Vec::new(),
                snapshot_files: Vec::new(),
            },
            automation: sona_core::automation::repository::AutomationRepositoryState::default(),
            analytics_content: "[]".to_string(),
        };
        repo.replace_all(empty_creds_dataset).unwrap();
        assert_eq!(
            credentials
                .get_fields_sync(
                    sona_core::sync::CredentialCategory::MediaServer,
                    "srv-restored"
                )
                .unwrap()
                .and_then(|f| f.get("apiKey").cloned())
                .as_deref(),
            Some("emby-restored")
        );
    }
}
