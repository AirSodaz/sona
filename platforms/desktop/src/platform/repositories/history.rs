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
        let prepared_subkey = if include_credentials && let Some(credentials) = &self.credentials {
            credentials
                .prepare_snapshot_subkey(&[])
                .map_err(|err| BackupError::State(err.to_string()))?
        } else {
            None
        };
        let has_credentials = self.credentials.is_some();
        self.inner.snapshot_with_tx_hook(|tx, dataset| {
            if include_credentials && has_credentials {
                let (local_creds, failures) =
                    DesktopCredentialStore::list_records_with_failures_in_tx(
                        tx,
                        prepared_subkey.as_deref(),
                    )
                    .map_err(|err| sona_sqlite::DatabaseError::Internal(err.to_string()))?;
                if !failures.is_empty() {
                    return Err(sona_sqlite::DatabaseError::Internal(format!(
                        "Refusing to export credentials: {} row(s) could not be decrypted: {}",
                        failures.len(),
                        failures.join(", ")
                    )));
                }
                dataset.credentials = local_creds;
            }
            Ok(())
        })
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
            let credentials = self.credentials.as_ref().ok_or_else(|| {
                BackupError::State(
                    "Credential store is unavailable; cannot restore backup credentials."
                        .to_string(),
                )
            })?;
            Some(
                credentials
                    .seal_records_sync(&restored_credentials)
                    .map_err(|err| BackupError::State(err.to_string()))?,
            )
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
                // Orphan purge must run even when credentials are not restored.
                DesktopCredentialStore::apply_restore_credentials_in_tx(
                    tx,
                    prepared_sealed.as_deref().unwrap_or(&[]),
                    restore_credentials,
                )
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

        // `restore_credentials = false` still purges credentials orphaned by the restored portable config.
        repo.replace_all(preserve_dataset).unwrap();
        assert_eq!(
            credentials
                .get_fields_sync(
                    sona_core::sync::CredentialCategory::MediaServer,
                    "srv-restored"
                )
                .unwrap(),
            None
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
                .unwrap(),
            None
        );
    }

    fn restore_dataset(
        import_id: &str,
        base_config_json: serde_json::Value,
        credentials: Vec<sona_core::sync::LocalCredentialRecord>,
        restore_credentials: bool,
        http_server_enabled: bool,
    ) -> BackupRestoreDataset {
        BackupRestoreDataset {
            import_id: import_id.to_string(),
            manifest: BackupManifest {
                schema_version: sona_core::backup::BACKUP_SCHEMA_VERSION,
                created_at: "2026-01-01T00:00:00.000Z".to_string(),
                app_version: "0.10.8".to_string(),
                history_mode: sona_core::backup::BACKUP_HISTORY_MODE.to_string(),
                encrypted: true,
                has_credentials: !credentials.is_empty(),
                scopes: sona_core::backup::BackupManifestScopes {
                    config: true,
                    workspace: true,
                    history: true,
                    automation: true,
                    analytics: true,
                    credentials: !credentials.is_empty(),
                },
                counts: sona_core::backup::BackupManifestCounts {
                    tags: 0,
                    history_items: 0,
                    transcript_files: 0,
                    summary_files: 0,
                    automation_rules: 0,
                    automation_processed_entries: 0,
                    analytics_files: 1,
                    credentials: credentials.len() as u64,
                },
            },
            config_state: sona_core::config::AppConfigStoredState {
                base_config_json: base_config_json.to_string(),
                library: sona_core::config::AppConfigLibrary::default(),
                config_version: sona_core::config::CURRENT_CONFIG_VERSION,
                updated_at: 200,
                startup_projection: sona_core::config::AppConfigStartupProjection {
                    http_server_enabled,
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
            credentials,
            restore_credentials,
        }
    }

    fn credential_record(
        category: sona_core::sync::CredentialCategory,
        target_id: &str,
        secret: &str,
    ) -> sona_core::sync::LocalCredentialRecord {
        sona_core::sync::LocalCredentialRecord {
            entity_id: category.entity_id(target_id),
            payload: sona_core::sync::SyncedCredentialPayload {
                category,
                target_id: target_id.to_string(),
                fields: std::collections::BTreeMap::from([(
                    "apiKey".to_string(),
                    secret.to_string(),
                )]),
                updated_at_ms: 500,
            },
        }
    }

    #[test]
    fn desktop_backup_restore_keeps_non_portable_and_referenced_credentials() {
        use sona_core::sync::CredentialCategory;

        let temp = tempfile::tempdir().unwrap();
        let ctx = Arc::new(sona_sqlite::SqliteApplicationContext::open(temp.path()).unwrap());
        let sqlite = DesktopSqliteState::new(Arc::clone(&ctx));
        let credentials = Arc::new(DesktopCredentialStore::with_key_provider(
            sqlite.clone(),
            Arc::new(sona_sqlite::StaticMasterKeyProvider([0x77_u8; 32])),
        ));

        let secret_of = |category: CredentialCategory, target_id: &str| {
            credentials
                .get_fields_sync(category, target_id)
                .unwrap()
                .and_then(|fields| fields.get("apiKey").cloned())
        };

        for (category, target_id, secret) in [
            (
                CredentialCategory::HttpApiServer,
                "default",
                "http-local-key",
            ),
            (CredentialCategory::AsrOnline, "deepgram", "dg-local"),
            (CredentialCategory::MediaServer, "srv-local", "emby-local"),
            (CredentialCategory::LlmProvider, "gone", "sk-gone"),
        ] {
            credentials
                .set_fields_sync(
                    category,
                    target_id,
                    std::collections::BTreeMap::from([("apiKey".to_string(), secret.to_string())]),
                    100,
                )
                .unwrap();
        }

        let repo = DesktopBackupStateRepository::new(
            ctx.backup_state_repository(),
            Some(Arc::clone(&credentials)),
        );

        repo.replace_all(restore_dataset(
            "imp-keep",
            serde_json::json!({
                "httpServerEnabled": true,
                "llmSettings": {
                    "providers": { "openai": { "apiHost": "https://api.openai.com/v1" } }
                },
                "asr": { "providers": { "online": { "deepgram": { "model": "nova-2" } } } },
                "mediaServers": [{
                    "id": "srv-local",
                    "name": "Local Emby",
                    "serverType": "emby",
                    "serverUrl": "https://emby.local"
                }]
            }),
            vec![
                credential_record(CredentialCategory::LlmProvider, "openai", "sk-archive"),
                credential_record(CredentialCategory::LlmProvider, "absent", "sk-absent"),
            ],
            true,
            true,
        ))
        .unwrap();

        // Archive credential for a provider present in the restored portable config is restored.
        assert_eq!(
            secret_of(CredentialCategory::LlmProvider, "openai").as_deref(),
            Some("sk-archive")
        );
        // Archive credential for a provider absent from the restored portable config is not inserted.
        assert_eq!(secret_of(CredentialCategory::LlmProvider, "absent"), None);
        // Provider dropped by the restored portable config is purged.
        assert_eq!(secret_of(CredentialCategory::LlmProvider, "gone"), None);
        // Local rows the archive does not carry survive while the restored config still references them.
        assert_eq!(
            secret_of(CredentialCategory::AsrOnline, "deepgram").as_deref(),
            Some("dg-local")
        );
        assert_eq!(
            secret_of(CredentialCategory::MediaServer, "srv-local").as_deref(),
            Some("emby-local")
        );
        // The HTTP API server key survives an archive that only carries an LLM credential.
        assert_eq!(
            secret_of(CredentialCategory::HttpApiServer, "default").as_deref(),
            Some("http-local-key")
        );
        let http_fields = credentials
            .get_fields_sync(CredentialCategory::HttpApiServer, "default")
            .unwrap()
            .unwrap();
        let enabled_settings = sona_core::runtime::serve::ServeStartupSettings {
            enabled: true,
            ..Default::default()
        };
        let started = crate::platform::repositories::api_server_config::apply_http_api_server_credential_lookup(
            enabled_settings,
            Ok(Some(http_fields)),
        )
        .unwrap();
        assert_eq!(started.config.api_key.as_deref(), Some("http-local-key"));
    }
}
