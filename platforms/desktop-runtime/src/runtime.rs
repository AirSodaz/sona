use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use sona_audio_capture::AudioDevice;
use sona_core::export::{ExportTranscriptFileRequest, ExportTranscriptFileResult};
use sona_core::history::mutation_repository::{
    HistoryCreateTranscriptSnapshotRequest, HistoryItemMetaPatch, HistoryMutationRepository,
    HistoryPurgeItemsRequest, HistoryRestoreItemsRequest, HistoryTrashItemsRequest,
    HistoryUpdateItemMetaRequest, HistoryUpdateProjectAssignmentsRequest,
    HistoryUpdateTranscriptRequest,
};
use sona_core::history::query_repository::HistoryQueryRepository;
use sona_core::history::{
    HistoryIdGenerator, HistoryItemRecord, HistorySaveImportedFileRequest,
    HistorySaveRecordingRequest, HistoryWorkspaceQueryRequest, HistoryWorkspaceQueryResult,
    TranscriptSnapshotMetadata, TranscriptSnapshotReason,
};
use sona_core::llm::providers::{LlmProvider, llm_providers};
use sona_core::models::catalog::{ModelSummary, list_models_with_installed_ids};
use sona_core::models::preset_models::preset_models;
use sona_core::ports::event::{EventEmitterPort, EventError};
use sona_core::ports::time::ClockPort;
use sona_core::project::{
    ProjectCascadeAction, ProjectCreateInput, ProjectRecord, ProjectUpdateInput,
};
use sona_core::transcription::transcript::TranscriptSegment;
use sona_media_server::MediaServerRegistry;
use sona_runtime_fs::SystemClock;
use sona_sqlite::SqliteApplicationContext;
use walkdir::WalkDir;

use crate::batch::BatchQueueManager;
use crate::capture::LiveCaptureManager;
use crate::database::{
    DATABASE_FILE_NAMES, DesktopSqliteState, LegacyDatabaseAction,
    open_and_migrate_sqlite_for_path_with_prompt,
};
use crate::error::DesktopRuntimeError;
use crate::network::{sync_global_network_proxy_from_config, sync_global_network_proxy_value};
use crate::paths::DesktopPaths;
use crate::playback::NativeAudioPlayer;

/// Lightweight summary of disk consumption across Sona's active directories.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StorageDiskBreakdown {
    pub total_bytes: u64,
    pub database_bytes: u64,
    pub audio_bytes: u64,
    pub models_bytes: u64,
    pub temp_bytes: u64,
    pub other_bytes: u64,
}

/// Snapshot of available microphone and system loopback audio devices.
#[derive(Debug, Clone, Default)]
pub struct AudioDevicesSnapshot {
    pub microphones: Vec<AudioDevice>,
    pub system_outputs: Vec<AudioDevice>,
}

/// No-op event emitter useful for tests and non-interactive bootstrap.
#[derive(Debug, Default)]
pub struct NoopEventEmitter;

impl EventEmitterPort for NoopEventEmitter {
    fn emit(&self, _event: &str, _payload: Value) -> Result<(), EventError> {
        Ok(())
    }
}

struct UuidHistoryIdGenerator;
impl HistoryIdGenerator for UuidHistoryIdGenerator {
    fn generate_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
}

struct UuidProjectIdGenerator;
impl sona_core::project::ports::ProjectIdGenerator for UuidProjectIdGenerator {
    fn generate_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
}

/// Shared UI-agnostic desktop runtime composition root.
#[derive(Clone)]
pub struct DesktopRuntime {
    paths: DesktopPaths,
    sqlite: DesktopSqliteState,
    emitter: Arc<dyn EventEmitterPort>,
    media_servers: MediaServerRegistry,
    clock: Arc<dyn ClockPort>,
    player: NativeAudioPlayer,
    capture: LiveCaptureManager,
    batch: BatchQueueManager,
}

#[derive(Default)]
pub struct DesktopRuntimeBuilder {
    paths: Option<DesktopPaths>,
    emitter: Option<Arc<dyn EventEmitterPort>>,
    media_servers: Option<MediaServerRegistry>,
}

impl DesktopRuntimeBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_paths(mut self, paths: DesktopPaths) -> Self {
        self.paths = Some(paths);
        self
    }

    pub fn with_emitter(mut self, emitter: Arc<dyn EventEmitterPort>) -> Self {
        self.emitter = Some(emitter);
        self
    }

    pub fn with_media_servers(mut self, media_servers: MediaServerRegistry) -> Self {
        self.media_servers = Some(media_servers);
        self
    }

    pub fn build_with_legacy_prompt<P>(
        self,
        legacy_prompt: P,
    ) -> Result<DesktopRuntime, DesktopRuntimeError>
    where
        P: FnMut(i64, i64) -> LegacyDatabaseAction,
    {
        let paths = match self.paths {
            Some(paths) => paths,
            None => DesktopPaths::resolve_default()?,
        };
        let active_data_dir = paths.active_data_dir();
        std::fs::create_dir_all(&active_data_dir)?;

        let database =
            open_and_migrate_sqlite_for_path_with_prompt(&active_data_dir, legacy_prompt)?;
        let sqlite_context = Arc::new(SqliteApplicationContext::from_database(
            &active_data_dir,
            database,
        )?);

        let clock: Arc<dyn ClockPort> = Arc::new(SystemClock);
        let initial_config = sqlite_context
            .app_config_adapter(Arc::clone(&clock))
            .load_config()
            .ok()
            .flatten();
        sync_global_network_proxy_from_config(initial_config.as_ref());

        let sqlite = DesktopSqliteState::new(sqlite_context);
        let emitter = self.emitter.unwrap_or_else(|| Arc::new(NoopEventEmitter));
        let media_servers = self.media_servers.unwrap_or_default();
        let player = NativeAudioPlayer::new();
        let capture =
            LiveCaptureManager::new(active_data_dir.join("recordings"), Arc::clone(&emitter));
        let batch = BatchQueueManager::new();

        Ok(DesktopRuntime {
            paths,
            sqlite,
            emitter,
            media_servers,
            clock,
            player,
            capture,
            batch,
        })
    }

    pub fn build(self) -> Result<DesktopRuntime, DesktopRuntimeError> {
        self.build_with_legacy_prompt(|_, _| LegacyDatabaseAction::Exit)
    }
}

impl DesktopRuntime {
    pub fn builder() -> DesktopRuntimeBuilder {
        DesktopRuntimeBuilder::new()
    }

    pub fn paths(&self) -> &DesktopPaths {
        &self.paths
    }

    pub fn sqlite(&self) -> &DesktopSqliteState {
        &self.sqlite
    }

    pub fn emitter(&self) -> &Arc<dyn EventEmitterPort> {
        &self.emitter
    }

    pub fn media_servers(&self) -> &MediaServerRegistry {
        &self.media_servers
    }

    pub fn clock(&self) -> Arc<dyn ClockPort> {
        Arc::clone(&self.clock)
    }

    pub fn player(&self) -> &NativeAudioPlayer {
        &self.player
    }

    pub fn capture(&self) -> &LiveCaptureManager {
        &self.capture
    }

    pub fn batch(&self) -> &BatchQueueManager {
        &self.batch
    }

    /// Loads the persisted raw app configuration JSON from SQLite, if present.
    pub fn load_app_config(&self) -> Result<Option<Value>, DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let adapter = ctx.app_config_adapter(self.clock());
        adapter.load_config().map_err(DesktopRuntimeError::Config)
    }

    /// Saves a complete application config JSON into SQLite and synchronizes
    /// runtime proxy configuration.
    pub fn save_app_config(&self, config: &Value) -> Result<(), DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let adapter = ctx.app_config_adapter(self.clock());
        adapter
            .save_config(config)
            .map_err(DesktopRuntimeError::Config)?;
        sync_global_network_proxy_from_config(Some(config));
        let _ = self.emitter.emit("app-setting-updated", json!({}));
        Ok(())
    }

    /// Reads a single setting key, checking both the KV `settings` table and
    /// the persisted `app_config` payload.
    pub fn get_app_setting(&self, key: &str) -> Result<Option<Value>, DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let adapter = ctx.app_config_adapter(self.clock());
        adapter
            .get_setting(key)
            .map_err(DesktopRuntimeError::Config)
    }

    /// Updates a single top-level app setting key in both the KV `settings`
    /// table and the persisted `app_config` document so Tauri and GPUI stay
    /// completely synchronized, and emits `app-setting-updated`.
    pub fn set_app_setting(&self, key: &str, value: &Value) -> Result<(), DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let adapter = ctx.app_config_adapter(self.clock());
        adapter
            .set_setting(key, value)
            .map_err(DesktopRuntimeError::Config)?;
        let mut merged = adapter
            .load_config()
            .map_err(DesktopRuntimeError::Config)?
            .unwrap_or_else(|| json!({}));
        if let Some(obj) = merged.as_object_mut() {
            obj.insert(key.to_string(), value.clone());
            adapter
                .save_config(&merged)
                .map_err(DesktopRuntimeError::Config)?;
        }
        if key == "networkProxy" {
            sync_global_network_proxy_value(value);
        }
        let _ = self
            .emitter
            .emit("app-setting-updated", json!({ "key": key }));
        Ok(())
    }

    /// Lists all projects currently persisted in SQLite.
    pub fn list_projects(&self) -> Result<Vec<ProjectRecord>, DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let adapter = ctx.project_adapter(Arc::new(UuidProjectIdGenerator), self.clock());
        sona_core::project::ProjectRepository::list_projects(&adapter)
            .map_err(DesktopRuntimeError::Project)
    }

    /// Creates a new project in SQLite.
    pub fn create_project(
        &self,
        input: ProjectCreateInput,
    ) -> Result<ProjectRecord, DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let adapter = ctx.project_adapter(Arc::new(UuidProjectIdGenerator), self.clock());
        let created = sona_core::project::ProjectRepository::create_project(&adapter, input)
            .map_err(DesktopRuntimeError::Project)?;
        let _ = self
            .emitter
            .emit("project-updated", json!({ "id": created.id }));
        Ok(created)
    }

    /// Updates an existing project in SQLite.
    pub fn update_project(
        &self,
        project_id: &str,
        updates: ProjectUpdateInput,
    ) -> Result<Option<ProjectRecord>, DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let adapter = ctx.project_adapter(Arc::new(UuidProjectIdGenerator), self.clock());
        let updated =
            sona_core::project::ProjectRepository::update_project(&adapter, project_id, updates)
                .map_err(DesktopRuntimeError::Project)?;
        let _ = self
            .emitter
            .emit("project-updated", json!({ "id": project_id }));
        Ok(updated)
    }

    /// Deletes a project with the specified cascade strategy for assigned items.
    pub fn delete_project(
        &self,
        project_id: &str,
        cascade_action: ProjectCascadeAction,
    ) -> Result<(), DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let adapter = ctx.project_adapter(Arc::new(UuidProjectIdGenerator), self.clock());
        sona_core::project::ProjectRepository::delete_project_with_cascade(
            &adapter,
            project_id,
            cascade_action,
        )
        .map_err(DesktopRuntimeError::Project)?;
        let _ = self
            .emitter
            .emit("project-updated", json!({ "id": project_id }));
        Ok(())
    }

    /// Reorders projects to match the given ordered project ID list.
    pub fn reorder_projects(
        &self,
        project_ids: Vec<String>,
    ) -> Result<Vec<ProjectRecord>, DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let adapter = ctx.project_adapter(Arc::new(UuidProjectIdGenerator), self.clock());
        let reordered =
            sona_core::project::ProjectRepository::reorder_projects(&adapter, project_ids)
                .map_err(DesktopRuntimeError::Project)?;
        let _ = self.emitter.emit("project-updated", json!({}));
        Ok(reordered)
    }

    /// Queries paginated history items with search highlights, scope counts,
    /// and workspace summary directly from SQLite.
    pub fn query_workspace(
        &self,
        request: HistoryWorkspaceQueryRequest,
    ) -> Result<HistoryWorkspaceQueryResult, DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let store = ctx.history_store(self.clock(), Arc::new(UuidHistoryIdGenerator));
        store
            .query_workspace(request)
            .map_err(DesktopRuntimeError::HistoryQuery)
    }

    /// Saves a completed live recording into SQLite history and emits
    /// `history-item-updated`.
    pub fn save_recording_history(
        &self,
        request: HistorySaveRecordingRequest,
    ) -> Result<HistoryItemRecord, DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let store = ctx.history_store(self.clock(), Arc::new(UuidHistoryIdGenerator));
        let item = store
            .save_recording(request)
            .map_err(DesktopRuntimeError::HistoryMutation)?;
        let _ = self
            .emitter
            .emit("history-item-updated", json!({ "id": item.id }));
        Ok(item)
    }

    /// Saves a completed batch/imported media file into SQLite history.
    pub fn save_imported_history(
        &self,
        request: HistorySaveImportedFileRequest,
    ) -> Result<HistoryItemRecord, DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let store = ctx.history_store(self.clock(), Arc::new(UuidHistoryIdGenerator));
        let item = store
            .save_imported_file(request)
            .map_err(DesktopRuntimeError::HistoryMutation)?;
        let _ = self
            .emitter
            .emit("history-item-updated", json!({ "id": item.id }));
        Ok(item)
    }

    /// Moves the specified history items to Trash.
    pub fn trash_history_items(&self, ids: Vec<String>) -> Result<(), DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let store = ctx.history_store(self.clock(), Arc::new(UuidHistoryIdGenerator));
        store
            .trash_items(HistoryTrashItemsRequest {
                ids: ids.clone(),
                deleted_at: crate::time::unix_timestamp_millis(),
            })
            .map_err(DesktopRuntimeError::HistoryMutation)?;
        let _ = self
            .emitter
            .emit("history-item-deleted", json!({ "ids": ids }));
        Ok(())
    }

    /// Restores trashed history items back to their project/inbox.
    pub fn restore_history_items(&self, ids: Vec<String>) -> Result<(), DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let store = ctx.history_store(self.clock(), Arc::new(UuidHistoryIdGenerator));
        store
            .restore_items(HistoryRestoreItemsRequest { ids: ids.clone() })
            .map_err(DesktopRuntimeError::HistoryMutation)?;
        let _ = self
            .emitter
            .emit("history-item-restored", json!({ "ids": ids }));
        Ok(())
    }

    /// Permanently purges history items from SQLite and disk.
    pub fn purge_history_items(&self, ids: Vec<String>) -> Result<(), DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let store = ctx.history_store(self.clock(), Arc::new(UuidHistoryIdGenerator));
        store
            .purge_items(HistoryPurgeItemsRequest { ids: ids.clone() })
            .map_err(DesktopRuntimeError::HistoryMutation)?;
        let _ = self.emitter.emit(
            "history-item-deleted",
            json!({ "ids": ids, "purged": true }),
        );
        Ok(())
    }

    /// Reassigns multiple history items to a target project (or Inbox when `None`).
    pub fn move_history_items_to_project(
        &self,
        ids: Vec<String>,
        project_id: Option<String>,
    ) -> Result<(), DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let store = ctx.history_store(self.clock(), Arc::new(UuidHistoryIdGenerator));
        store
            .update_project_assignments(HistoryUpdateProjectAssignmentsRequest {
                ids: ids.clone(),
                project_id,
            })
            .map_err(DesktopRuntimeError::HistoryMutation)?;
        let _ = self
            .emitter
            .emit("history-item-updated", json!({ "ids": ids }));
        Ok(())
    }

    /// Renames a history item's title in SQLite.
    pub fn rename_history_item(
        &self,
        history_id: impl Into<String>,
        title: impl Into<String>,
    ) -> Result<(), DesktopRuntimeError> {
        let history_id = history_id.into();
        let ctx = self.sqlite.current_context()?;
        let store = ctx.history_store(self.clock(), Arc::new(UuidHistoryIdGenerator));
        store
            .update_item_meta(HistoryUpdateItemMetaRequest {
                history_id: history_id.clone(),
                updates: HistoryItemMetaPatch {
                    title: Some(title.into()),
                    ..HistoryItemMetaPatch::default()
                },
            })
            .map_err(DesktopRuntimeError::HistoryMutation)?;
        let _ = self
            .emitter
            .emit("history-item-updated", json!({ "id": history_id }));
        Ok(())
    }

    /// Creates a manual named transcript snapshot for version history.
    pub fn create_transcript_snapshot(
        &self,
        history_id: impl Into<String>,
        label: Option<String>,
        segments: Vec<TranscriptSegment>,
    ) -> Result<TranscriptSnapshotMetadata, DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let store = ctx.history_store(self.clock(), Arc::new(UuidHistoryIdGenerator));
        store
            .create_transcript_snapshot(HistoryCreateTranscriptSnapshotRequest {
                history_id: history_id.into(),
                reason: TranscriptSnapshotReason::ManualCheckpoint,
                segments,
                label,
                pinned: false,
                allow_duplicate: true,
            })
            .map_err(DesktopRuntimeError::HistoryMutation)
    }

    /// Exports transcript segments to disk in SRT, VTT, TXT, Markdown, or JSON.
    pub fn export_transcript(
        &self,
        request: ExportTranscriptFileRequest,
    ) -> Result<ExportTranscriptFileResult, DesktopRuntimeError> {
        sona_export::export_transcript_file(request).map_err(DesktopRuntimeError::Export)
    }

    /// Loads analytics dashboard statistics (Overview, LLM Usage, Speakers)
    /// directly from SQLite via `SqliteDashboardService`.
    pub async fn load_dashboard_snapshot(
        &self,
        deep: bool,
    ) -> Result<sona_core::dashboard::models::DashboardSnapshotDomainModel, DesktopRuntimeError>
    {
        let ctx = self.sqlite.current_context()?;
        let service = ctx.dashboard_service();
        let now_local = chrono::Local::now();
        let snapshot_time = sona_application::dashboard::DashboardSnapshotTime {
            generated_at: crate::time::utc_now_rfc3339(),
            today: now_local.date_naive(),
            local_utc_offset_seconds: now_local.offset().local_minus_utc(),
        };
        service
            .build_snapshot_at(deep, snapshot_time)
            .await
            .map_err(DesktopRuntimeError::Dashboard)
    }

    /// Loads persisted folder-watch automation rules from SQLite.
    pub fn list_automation_rules(
        &self,
    ) -> Result<Vec<sona_core::automation::repository::AutomationRuleRecord>, DesktopRuntimeError>
    {
        use sona_core::automation::repository::AutomationStore as _;
        let ctx = self.sqlite.current_context()?;
        let repo = ctx.automation_repository();
        Ok(repo.load_state()?.rules)
    }

    /// Replaces persisted folder-watch automation rules in SQLite.
    pub fn replace_automation_rules(
        &self,
        rules: &[sona_core::automation::repository::AutomationRuleRecord],
    ) -> Result<(), DesktopRuntimeError> {
        use sona_core::automation::repository::AutomationStore as _;
        let ctx = self.sqlite.current_context()?;
        let repo = ctx.automation_repository();
        repo.replace_rules(rules)?;
        let _ = self.emitter.emit("automation-rules-updated", json!({}));
        Ok(())
    }

    /// Creates and appends a new folder-watch automation rule in SQLite.
    pub fn add_automation_rule(
        &self,
        name: impl Into<String>,
        watch_directory: impl Into<String>,
        project_id: impl Into<String>,
        auto_polish: bool,
        auto_translate: bool,
    ) -> Result<sona_core::automation::repository::AutomationRuleRecord, DesktopRuntimeError> {
        use sona_core::automation::repository::{
            AutomationRuleRecord, AutomationRuleRecordExportConfig, AutomationRuleRecordStageConfig,
        };
        let mut rules = self.list_automation_rules()?;
        let now = crate::time::unix_timestamp_millis() as i64;
        let record = AutomationRuleRecord {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            save_history: true,
            project_id: project_id.into(),
            watch_directory: watch_directory.into(),
            recursive: false,
            enabled: true,
            stage_config: AutomationRuleRecordStageConfig {
                auto_polish,
                polish_preset_id: "general".to_string(),
                auto_translate,
                translation_language: "zh".to_string(),
            },
            export_config: AutomationRuleRecordExportConfig {
                directory: String::new(),
                format: "txt".to_string(),
                mode: "original".to_string(),
                prefix: String::new(),
            },
            created_at: now,
            updated_at: now,
        };
        rules.push(record.clone());
        self.replace_automation_rules(&rules)?;
        Ok(record)
    }

    /// Toggles an automation rule's enabled flag in SQLite.
    pub fn toggle_automation_rule(
        &self,
        rule_id: &str,
        enabled: bool,
    ) -> Result<(), DesktopRuntimeError> {
        let mut rules = self.list_automation_rules()?;
        let now = crate::time::unix_timestamp_millis() as i64;
        for rule in &mut rules {
            if rule.id == rule_id {
                rule.enabled = enabled;
                rule.updated_at = now;
            }
        }
        self.replace_automation_rules(&rules)
    }

    /// Deletes a folder-watch automation rule by ID from SQLite.
    pub fn delete_automation_rule(&self, rule_id: &str) -> Result<(), DesktopRuntimeError> {
        let mut rules = self.list_automation_rules()?;
        rules.retain(|r| r.id != rule_id);
        self.replace_automation_rules(&rules)
    }

    /// Lists all history items from SQLite (newest first).
    pub fn list_history_items(&self) -> Result<Vec<HistoryItemRecord>, DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let store = ctx.history_store(self.clock(), Arc::new(UuidHistoryIdGenerator));
        store
            .list_items()
            .map_err(DesktopRuntimeError::HistoryQuery)
    }

    /// Loads transcript segments for a history item from SQLite.
    pub fn load_history_transcript(
        &self,
        history_id: &str,
    ) -> Result<Option<Vec<TranscriptSegment>>, DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let store = ctx.history_store(self.clock(), Arc::new(UuidHistoryIdGenerator));
        store
            .load_transcript(history_id)
            .map_err(DesktopRuntimeError::HistoryQuery)
    }

    /// Persists updated transcript segments for a history item and notifies
    /// observers (`transcript-updated` + `sync:local-change`).
    pub fn update_history_transcript(
        &self,
        history_id: impl Into<String>,
        segments: Vec<TranscriptSegment>,
    ) -> Result<HistoryItemRecord, DesktopRuntimeError> {
        let history_id = history_id.into();
        let ctx = self.sqlite.current_context()?;
        let store = ctx.history_store(self.clock(), Arc::new(UuidHistoryIdGenerator));
        let updated = store
            .update_transcript(HistoryUpdateTranscriptRequest {
                history_id: history_id.clone(),
                segments,
            })
            .map_err(DesktopRuntimeError::HistoryMutation)?;
        let _ = self
            .emitter
            .emit("transcript-updated", json!({ "id": history_id }));
        Ok(updated)
    }

    /// Lists saved transcript snapshot metadata for a history item.
    pub fn list_transcript_snapshots(
        &self,
        history_id: &str,
    ) -> Result<Vec<TranscriptSnapshotMetadata>, DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let store = ctx.history_store(self.clock(), Arc::new(UuidHistoryIdGenerator));
        store
            .list_transcript_snapshots(history_id)
            .map_err(DesktopRuntimeError::HistoryQuery)
    }

    /// Resolves the retained audio file path for a history item if present on disk.
    pub fn resolve_history_audio_path(
        &self,
        history_id: &str,
    ) -> Result<Option<std::path::PathBuf>, DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let store = ctx.history_store(self.clock(), Arc::new(UuidHistoryIdGenerator));
        let Some(item) = store
            .get_item(history_id)
            .map_err(DesktopRuntimeError::HistoryQuery)?
        else {
            return Ok(None);
        };
        let rel = item.audio_path.trim();
        if rel.is_empty() {
            return Ok(None);
        }
        let candidate = Path::new(rel);
        let full = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            self.paths.active_data_dir().join(candidate)
        };
        Ok(full.is_file().then_some(full))
    }

    /// Lists all preset ASR/VAD/Punctuation/Translation models with live
    /// on-disk installation status.
    pub fn list_preset_models(&self) -> Vec<ModelSummary> {
        let models_dir = self.paths.active_models_dir();
        let mut installed_ids = HashSet::new();
        for model in preset_models() {
            let install_path = model.resolve_install_path(&models_dir);
            let meta = std::fs::metadata(&install_path).ok();
            let exists = meta.is_some();
            let is_file = meta.as_ref().is_some_and(|m| m.is_file());
            let len = meta.as_ref().map_or(0, |m| m.len());
            if model.install_path_is_complete(exists, is_file, len) {
                installed_ids.insert(model.id.clone());
            }
        }
        list_models_with_installed_ids(&models_dir, &installed_ids)
    }

    /// Returns the canonical built-in LLM provider catalog from `sona-core`.
    pub fn list_llm_providers(&self) -> &'static [LlmProvider] {
        llm_providers()
    }

    /// Runs desktop environment health diagnostics (SQLite, directories,
    /// models, audio devices, network/proxy).
    pub fn collect_diagnostics(&self) -> crate::diagnostics::DesktopDiagnosticsReport {
        crate::diagnostics::DesktopDiagnosticsReport::collect(self)
    }

    /// Enumerates microphone input devices and system output devices for
    /// loopback recording.
    pub fn list_audio_devices(&self) -> AudioDevicesSnapshot {
        AudioDevicesSnapshot {
            microphones: sona_audio_capture::enumerate_input_devices().unwrap_or_default(),
            system_outputs: sona_audio_capture::enumerate_output_devices().unwrap_or_default(),
        }
    }

    /// Measures disk usage across database, retained audio, models, temporary
    /// files, and other files inside Sona's active data/models directories.
    pub fn collect_storage_breakdown(&self) -> StorageDiskBreakdown {
        let data_dir = self.paths.active_data_dir();
        let models_dir = self.paths.active_models_dir();

        let mut database_bytes = 0u64;
        for name in DATABASE_FILE_NAMES {
            if let Ok(meta) = std::fs::metadata(data_dir.join(name)) {
                database_bytes = database_bytes.saturating_add(meta.len());
            }
        }

        let audio_bytes = dir_size(&data_dir.join("history"))
            .saturating_add(dir_size(&data_dir.join("speaker-profiles")));
        let models_bytes = dir_size(&models_dir);
        let temp_bytes = dir_size(&data_dir.join("cache"))
            .saturating_add(dir_size(&data_dir.join("api_temp")))
            .saturating_add(dir_size(&data_dir.join("recovery")));

        let data_total = dir_size(&data_dir);
        let known_in_data = if models_dir.starts_with(&data_dir) {
            database_bytes
                .saturating_add(audio_bytes)
                .saturating_add(models_bytes)
                .saturating_add(temp_bytes)
        } else {
            database_bytes
                .saturating_add(audio_bytes)
                .saturating_add(temp_bytes)
        };
        let other_bytes = data_total.saturating_sub(known_in_data);
        let total_bytes = database_bytes
            .saturating_add(audio_bytes)
            .saturating_add(models_bytes)
            .saturating_add(temp_bytes)
            .saturating_add(other_bytes);

        StorageDiskBreakdown {
            total_bytes,
            database_bytes,
            audio_bytes,
            models_bytes,
            temp_bytes,
            other_bytes,
        }
    }
}

fn dir_size(root: &Path) -> u64 {
    if !root.exists() {
        return 0;
    }
    WalkDir::new(root)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| entry.metadata().ok())
        .fold(0u64, |acc, meta| acc.saturating_add(meta.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_runtime_and_persists_settings_and_catalog() {
        let temp = tempfile::tempdir().unwrap();
        let runtime = DesktopRuntime::builder()
            .with_paths(DesktopPaths::from_root(temp.path().to_path_buf()))
            .build()
            .unwrap();

        assert_eq!(runtime.paths().active_data_dir(), temp.path());
        assert_eq!(runtime.load_app_config().unwrap(), None);

        runtime.set_app_setting("theme", &json!("dark")).unwrap();
        runtime.set_app_setting("language", &json!("zh")).unwrap();
        let loaded = runtime.load_app_config().unwrap().unwrap();
        assert_eq!(loaded["theme"], "dark");
        assert_eq!(loaded["language"], "zh");

        assert!(runtime.list_projects().unwrap().is_empty());
        assert!(runtime.list_history_items().unwrap().is_empty());
        assert!(!runtime.list_preset_models().is_empty());
        assert!(!runtime.list_llm_providers().is_empty());

        let storage = runtime.collect_storage_breakdown();
        assert!(storage.database_bytes > 0);
        assert!(storage.total_bytes >= storage.database_bytes);
    }
}
