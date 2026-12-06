use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use rusqlite::OptionalExtension;
use sona_application::config::app_config_value_from_stored_state;
use sona_core::automation::repository::AutomationRepositoryState;
use sona_core::backup::{
    BackupApplyResult, BackupDataset, BackupError, BackupRestoreDataset, BackupStateRepository,
};

use crate::automation::{
    delete_automation_in_transaction, insert_automation_in_transaction,
    load_automation_in_transaction,
};
use crate::config_store::{
    clear_setting_in_transaction, load_state_in_transaction, replace_state_in_transaction,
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
}

impl<D> BackupStateRepository for SqliteBackupStateRepository<D>
where
    D: DatabasePort,
{
    fn snapshot(&self) -> Result<BackupDataset, BackupError> {
        let _history_lock =
            acquire_history_file_lock(&self.app_local_data_dir).map_err(backup_state_error)?;
        self.db
            .with_rw_transaction(|tx| {
                let config_state = load_state_in_transaction(tx)?.ok_or_else(|| {
                    DatabaseError::NotFoundError("Application config is missing.".to_string())
                })?;
                let config = app_config_value_from_stored_state(config_state)
                    .map_err(|error| DatabaseError::Internal(error.to_string()))?;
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
            })
            .map_err(backup_state_error)
    }

    fn replace_all(&self, dataset: BackupRestoreDataset) -> Result<BackupApplyResult, BackupError> {
        let prepared = preflight_backup_restore_dataset(&dataset)?;

        let _history_lock =
            acquire_history_file_lock(&self.app_local_data_dir).map_err(backup_state_error)?;
        self.db
            .with_rw_transaction(|tx| apply_backup_restore(tx, &dataset, &prepared))
            .map_err(backup_state_error)?;

        Ok(BackupApplyResult {
            import_id: dataset.import_id,
            manifest: dataset.manifest,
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
        .with_rw_transaction(|tx| apply_backup_restore(tx, dataset, &prepared))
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
    dataset: &BackupRestoreDataset,
    prepared: &PreparedBackupRestore,
) -> Result<(), DatabaseError> {
    tx.execute("DELETE FROM sync_outbox", [])?;
    tx.execute("DELETE FROM sync_entity_versions", [])?;
    tx.execute("DELETE FROM sync_delete_snapshots", [])?;
    tx.execute("DELETE FROM sync_conflicts", [])?;
    tx.execute("DELETE FROM sync_device_cursors", [])?;
    delete_automation_in_transaction(tx)?;
    delete_history_in_transaction(tx)?;
    delete_projects_in_transaction(tx)?;

    replace_state_in_transaction(tx, &dataset.config_state)?;
    clear_setting_in_transaction(tx, LEGACY_ACTIVE_TAG_SETTINGS_KEY)?;
    clear_setting_in_transaction(tx, crate::project::ACTIVE_PROJECT_SETTINGS_KEY)?;
    insert_projects_in_transaction(tx, &dataset.tags)?;
    // Projects exist again, so legacy rule export targets can be carried into
    // their pipelines before the rules are written back.
    let automation = carry_rule_export_dirs_into_pipelines(tx, &dataset.automation)?;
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
