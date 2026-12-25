use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use rusqlite::OptionalExtension;
use serde_json::Value;
use sona_core::automation::repository::AutomationRepositoryState;
use sona_core::backup::{
    BackupApplyResult, BackupDataset, BackupError, BackupRestoreDataset, BackupStateRepository,
    LegacyBackupProjectRecord,
};
use sona_core::config::{
    AppConfigStoredState, compose_portable_backup_config, split_flat_app_config,
};

use crate::automation::{
    delete_automation_in_transaction, insert_automation_in_transaction,
    load_automation_in_transaction,
};
use crate::config_store::{
    clear_setting_in_transaction, load_state_in_transaction,
    replace_portable_and_library_for_backup_in_transaction,
};
use crate::history_store::{
    PreparedHistoryRestore, acquire_history_file_lock, delete_history_in_transaction,
    insert_history_in_transaction, load_history_backup_in_transaction, prepare_history_restore,
};
use crate::llm_usage::{
    PreparedLlmUsageRows, parse_raw, read_raw_in_transaction, replace_raw_in_transaction,
};
use crate::ports::Database as DatabasePort;
use crate::project::merge_rule_export_into_pipeline;
use crate::project::{
    delete_projects_in_transaction, insert_projects_in_transaction, load_projects_in_transaction,
};
use crate::{Database, DatabaseError};

const LEGACY_ACTIVE_TAG_SETTINGS_KEY: &str = "sona-active-tag-id";

#[derive(Clone)]
pub struct SqliteBackupStateRepository<D = Database>
where
    D: DatabasePort,
{
    app_local_data_dir: PathBuf,
    db: Arc<D>,
}

impl<D> SqliteBackupStateRepository<D>
where
    D: DatabasePort,
{
    pub fn new(app_local_data_dir: PathBuf, db: Arc<D>) -> Self {
        Self {
            app_local_data_dir,
            db,
        }
    }

    pub fn snapshot_with_tx_hook<F>(&self, tx_hook: F) -> Result<BackupDataset, BackupError>
    where
        F: FnOnce(&rusqlite::Transaction<'_>, &mut BackupDataset) -> Result<(), DatabaseError>,
    {
        let _history_lock =
            acquire_history_file_lock(&self.app_local_data_dir).map_err(backup_state_error)?;
        self.db
            .with_rw_transaction(|tx| {
                let mut dataset = snapshot_in_tx(tx)?;
                tx_hook(tx, &mut dataset)?;
                Ok(dataset)
            })
            .map_err(backup_state_error)
    }

    pub fn replace_all_with_tx_hook<F>(
        &self,
        dataset: BackupRestoreDataset,
        tx_hook: F,
    ) -> Result<BackupApplyResult, BackupError>
    where
        F: FnOnce(&rusqlite::Transaction<'_>) -> Result<(), DatabaseError>,
    {
        let plan = SqliteRestorePlan::preflight(dataset)?;
        self.apply_plan_with_tx_hook(plan, tx_hook)
    }

    /// Consume a target-independent plan. Device settings and orphan pruning
    /// are deliberately resolved against the live database inside the commit.
    pub fn apply_restore_plan(
        &self,
        plan: SqliteRestorePlan,
    ) -> Result<BackupApplyResult, BackupError> {
        self.apply_plan_with_tx_hook(plan, |tx| {
            crate::local_credentials::SqliteLocalCredentialStore::<crate::Database>::apply_restore_credentials_in_tx(
                tx,
                &[],
                false,
            )
        })
    }

    fn apply_plan_with_tx_hook<F>(
        &self,
        plan: SqliteRestorePlan,
        tx_hook: F,
    ) -> Result<BackupApplyResult, BackupError>
    where
        F: FnOnce(&rusqlite::Transaction<'_>) -> Result<(), DatabaseError>,
    {
        let _history_lock =
            acquire_history_file_lock(&self.app_local_data_dir).map_err(backup_state_error)?;
        self.db
            .with_rw_transaction(|tx| {
                apply_backup_restore(
                    tx,
                    &plan.config_state,
                    &plan.tags,
                    &plan.automation,
                    &plan.rows,
                )?;
                tx_hook(tx)
            })
            .map_err(backup_state_error)?;
        Ok(plan.result)
    }
}

fn snapshot_in_tx(tx: &rusqlite::Transaction<'_>) -> Result<BackupDataset, DatabaseError> {
    let config_state = load_state_in_transaction(tx)?.ok_or_else(|| {
        DatabaseError::NotFoundError("Application config is missing.".to_string())
    })?;
    let portable = crate::config_store::layered::load_portable_or_default_in_tx(tx)?;
    let mut config = compose_portable_backup_config(&portable);
    if let Some(config_map) = config.as_object_mut() {
        if !config_state.library.summary_templates.is_empty() {
            config_map.insert(
                "summaryCustomTemplates".to_string(),
                serde_json::to_value(&config_state.library.summary_templates)?,
            );
        }
        if !config_state.library.polish_presets.is_empty() {
            config_map.insert(
                "polishCustomPresets".to_string(),
                serde_json::to_value(&config_state.library.polish_presets)?,
            );
        }
        if !config_state.library.text_replacement_sets.is_empty() {
            config_map.insert(
                "textReplacementSets".to_string(),
                serde_json::to_value(&config_state.library.text_replacement_sets)?,
            );
        }
        if !config_state.library.hotword_sets.is_empty() {
            config_map.insert(
                "hotwordSets".to_string(),
                serde_json::to_value(&config_state.library.hotword_sets)?,
            );
        }
        if !config_state.library.polish_keyword_sets.is_empty() {
            config_map.insert(
                "polishKeywordSets".to_string(),
                serde_json::to_value(&config_state.library.polish_keyword_sets)?,
            );
        }
        if !config_state.library.speaker_profiles.is_empty() {
            config_map.insert(
                "speakerProfiles".to_string(),
                serde_json::to_value(&config_state.library.speaker_profiles)?,
            );
        }
    }
    let tags = load_projects_in_transaction(tx)?;
    let history = load_history_backup_in_transaction(tx)?;
    let automation = load_automation_in_transaction(tx)?;
    let analytics_content = read_raw_in_transaction(tx)?;
    Ok(BackupDataset {
        config,
        tags,
        history,
        automation,
        analytics_content,
        credentials: Vec::new(),
    })
}

impl<D> BackupStateRepository for SqliteBackupStateRepository<D>
where
    D: DatabasePort,
{
    fn snapshot(&self) -> Result<BackupDataset, BackupError> {
        self.snapshot_with_tx_hook(|_, _| Ok(()))
    }

    fn replace_all(&self, dataset: BackupRestoreDataset) -> Result<BackupApplyResult, BackupError> {
        self.apply_restore_plan(SqliteRestorePlan::preflight(dataset)?)
    }
}

/// One-shot, target-independent restore. The checked rows and metadata cannot
/// be swapped after validation. No source archive, handle or transaction is kept.
pub struct SqliteRestorePlan {
    result: BackupApplyResult,
    config_state: AppConfigStoredState,
    tags: Vec<LegacyBackupProjectRecord>,
    automation: AutomationRepositoryState,
    rows: PreparedBackupRestore,
}

impl SqliteRestorePlan {
    pub fn preflight(dataset: BackupRestoreDataset) -> Result<Self, BackupError> {
        if dataset.restore_credentials && !dataset.credentials.is_empty() {
            return Err(BackupError::State(
                "Refusing to restore backup credentials without a credential store.".to_string(),
            ));
        }
        let rows = preflight_backup_restore_dataset(&dataset)?;
        Ok(Self {
            result: BackupApplyResult {
                import_id: dataset.import_id,
                manifest: dataset.manifest,
            },
            config_state: dataset.config_state,
            tags: dataset.tags,
            automation: dataset.automation,
            rows,
        })
    }
}

struct PreparedBackupRestore {
    history: PreparedHistoryRestore,
    analytics: PreparedLlmUsageRows,
}

/// Validates a complete restore against the production SQLite schema without
/// opening the target database or touching its application-data directory.
pub fn validate_backup_restore_dataset(dataset: &BackupRestoreDataset) -> Result<(), BackupError> {
    preflight_backup_restore_dataset(dataset).map(drop)
}

fn preflight_backup_restore_dataset(
    dataset: &BackupRestoreDataset,
) -> Result<PreparedBackupRestore, BackupError> {
    let prepared = prepare_backup_restore_dataset(dataset)?;
    let database = Database::open_in_memory().map_err(|error| {
        BackupError::State(format!("Backup restore preflight database: {error}"))
    })?;
    database
        .with_rw_transaction(|tx| {
            apply_backup_restore(
                tx,
                &dataset.config_state,
                &dataset.tags,
                &dataset.automation,
                &prepared,
            )
        })
        .map_err(|error| {
            BackupError::InvalidBackup(format!("Backup restore cannot be persisted: {error}"))
        })?;
    Ok(prepared)
}

fn prepare_backup_restore_dataset(
    dataset: &BackupRestoreDataset,
) -> Result<PreparedBackupRestore, BackupError> {
    validate_restore_relationships(dataset)?;
    let history = prepare_history_restore(&dataset.history).map_err(BackupError::InvalidBackup)?;
    let analytics = parse_raw(&dataset.analytics_content)
        .map_err(|error| BackupError::InvalidBackup(error.to_string()))?;
    Ok(PreparedBackupRestore { history, analytics })
}

fn apply_backup_restore(
    tx: &rusqlite::Transaction<'_>,
    config_state: &AppConfigStoredState,
    tags: &[LegacyBackupProjectRecord],
    automation: &AutomationRepositoryState,
    prepared: &PreparedBackupRestore,
) -> Result<(), DatabaseError> {
    tx.execute("DELETE FROM sync_state", [])?;
    tx.execute("DELETE FROM sync_outbox", [])?;
    tx.execute("DELETE FROM sync_entity_versions", [])?;
    tx.execute("DELETE FROM sync_delete_snapshots", [])?;
    tx.execute("DELETE FROM sync_conflicts", [])?;
    tx.execute("DELETE FROM sync_device_cursors", [])?;
    tx.execute("DELETE FROM sync_speaker_blobs", [])?;
    tx.execute("DELETE FROM sync_speaker_file_deletions", [])?;
    delete_automation_in_transaction(tx)?;
    delete_history_in_transaction(tx)?;
    delete_projects_in_transaction(tx)?;

    let preserved_device = crate::config_store::layered::load_device_or_default_in_tx(tx)?;
    let raw_val: Value = serde_json::from_str(&config_state.base_config_json)?;
    let (mut restored_portable, _) = split_flat_app_config(&raw_val)
        .map_err(|error| DatabaseError::Internal(error.to_string()))?;
    restored_portable
        .normalize_and_validate()
        .map_err(|error| DatabaseError::Internal(error.to_string()))?;
    replace_portable_and_library_for_backup_in_transaction(
        tx,
        &restored_portable,
        &preserved_device,
        &config_state.library,
        config_state.updated_at,
    )?;
    clear_setting_in_transaction(tx, LEGACY_ACTIVE_TAG_SETTINGS_KEY)?;
    clear_setting_in_transaction(tx, crate::project::ACTIVE_PROJECT_SETTINGS_KEY)?;
    insert_projects_in_transaction(tx, tags)?;
    // Projects exist again, so legacy rule export targets can be carried into
    // their pipelines before the rules are written back.
    let automation = carry_rule_export_dirs_into_pipelines(tx, automation)?;
    insert_history_in_transaction(tx, &prepared.history)?;
    insert_automation_in_transaction(tx, &automation)?;
    replace_raw_in_transaction(tx, &prepared.analytics)
}

/// Backups carry no `project_pipelines` rows, so a restored legacy rule would
/// keep an export directory nothing reads any more. Move each destination into
/// the owning project's pipeline and clear it from the rule.
fn carry_rule_export_dirs_into_pipelines(
    tx: &rusqlite::Transaction<'_>,
    automation: &AutomationRepositoryState,
) -> Result<AutomationRepositoryState, DatabaseError> {
    let mut restored = automation.clone();
    for rule in &mut restored.rules {
        if !rule.save_history
            || rule.export_config.directory.trim().is_empty()
            || matches!(rule.project_id.as_str(), "" | "inbox" | "none")
        {
            continue;
        }
        let project_exists = tx
            .query_row(
                "SELECT 1 FROM projects WHERE id = ?1",
                [&rule.project_id],
                |_| Ok(true),
            )
            .optional()?
            .unwrap_or(false);
        if !project_exists {
            continue;
        }
        if !merge_rule_export_into_pipeline(
            tx,
            &rule.project_id,
            &rule.export_config.directory,
            &rule.export_config.format,
            &rule.export_config.prefix,
        )? {
            continue;
        }
        rule.export_config.directory.clear();
        rule.export_config.prefix.clear();
    }
    Ok(restored)
}

fn validate_restore_relationships(dataset: &BackupRestoreDataset) -> Result<(), BackupError> {
    let project_ids = dataset
        .tags
        .iter()
        .map(|project| {
            i64::try_from(project.created_at).map_err(|_| {
                BackupError::InvalidBackup(format!(
                    "Project created timestamp exceeds SQLite range: {}",
                    project.id
                ))
            })?;
            i64::try_from(project.updated_at).map_err(|_| {
                BackupError::InvalidBackup(format!(
                    "Project updated timestamp exceeds SQLite range: {}",
                    project.id
                ))
            })?;
            Ok(project.id.as_str())
        })
        .collect::<Result<HashSet<_>, BackupError>>()?;
    if project_ids.len() != dataset.tags.len() {
        return Err(BackupError::InvalidBackup(
            "Backup contains duplicate project IDs.".to_string(),
        ));
    }
    for item in &dataset.history.items {
        if let Some(project_id) = item.project_id.as_deref()
            && !project_ids.contains(project_id)
        {
            return Err(BackupError::InvalidBackup(format!(
                "History item references an unknown project: {}",
                item.id
            )));
        }
    }
    Ok(())
}

fn backup_state_error(error: DatabaseError) -> BackupError {
    BackupError::State(error.to_string())
}
