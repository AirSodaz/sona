use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use crate::error::DesktopRuntimeError;

pub const DATABASE_FILE_NAMES: [&str; 6] = [
    "sona.db",
    "sona.db-wal",
    "sona.db-shm",
    "sona-analytics.db",
    "sona-analytics.db-wal",
    "sona-analytics.db-shm",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyDatabaseAction {
    BackupAndReset,
    Exit,
}

pub fn backup_and_reset_database(
    app_local_data_dir: &Path,
    found_version: i64,
) -> Result<PathBuf, std::io::Error> {
    let backups_root = app_local_data_dir.join("backups");
    std::fs::create_dir_all(&backups_root)?;

    let timestamp = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
    let base_name = format!("db_v{found_version}_{timestamp}");
    let mut backup_dir = backups_root.join(&base_name);
    let mut counter = 1;
    while backup_dir.exists() {
        backup_dir = backups_root.join(format!("{base_name}_{counter}"));
        counter += 1;
    }
    std::fs::create_dir_all(&backup_dir)?;

    for file_name in DATABASE_FILE_NAMES {
        let src = app_local_data_dir.join(file_name);
        if src.is_file() {
            let dst = backup_dir.join(file_name);
            std::fs::copy(&src, &dst)?;
        }
    }

    let metadata = serde_json::json!({
        "schemaVersion": found_version,
        "backedUpAt": chrono::Utc::now().to_rfc3339(),
        "reason": "unsupported_legacy_schema_version",
    });
    let metadata_path = backup_dir.join("backup_info.json");
    let _ = std::fs::write(
        metadata_path,
        serde_json::to_string_pretty(&metadata).unwrap_or_default(),
    );

    for file_name in DATABASE_FILE_NAMES {
        let src = app_local_data_dir.join(file_name);
        if src.exists() {
            std::fs::remove_file(&src)?;
        }
    }

    let lock_file = app_local_data_dir.join(".history.lock");
    if lock_file.exists() {
        let _ = std::fs::remove_file(&lock_file);
    }

    Ok(backup_dir)
}

pub fn open_and_migrate_sqlite_for_path_with_prompt<P>(
    app_local_data_dir: &Path,
    mut prompt: P,
) -> Result<Arc<sona_sqlite::Database>, DesktopRuntimeError>
where
    P: FnMut(i64, i64) -> LegacyDatabaseAction,
{
    match sona_sqlite::Database::open(app_local_data_dir) {
        Ok(db) => Ok(Arc::new(db)),
        Err(sona_sqlite::DatabaseError::UnsupportedLegacySchemaVersion { found, minimum }) => {
            log::warn!(
                "Database schema version {found} is below minimum supported version {minimum}"
            );
            match prompt(found, minimum) {
                LegacyDatabaseAction::BackupAndReset => {
                    let backup_dir = backup_and_reset_database(app_local_data_dir, found)?;
                    log::info!(
                        "Database backed up to {} and reset. Reopening fresh database...",
                        backup_dir.display()
                    );
                    let db = sona_sqlite::Database::open(app_local_data_dir)?;
                    Ok(Arc::new(db))
                }
                LegacyDatabaseAction::Exit => {
                    log::info!("User chose to exit on legacy schema version {found} < {minimum}");
                    Err(DesktopRuntimeError::LegacyDatabaseCancelled { found, minimum })
                }
            }
        }
        Err(err) => Err(DesktopRuntimeError::Database(err)),
    }
}

#[derive(Clone)]
pub struct DesktopSqliteState {
    context: Arc<RwLock<Arc<sona_sqlite::SqliteApplicationContext>>>,
}

impl DesktopSqliteState {
    pub fn new(context: Arc<sona_sqlite::SqliteApplicationContext>) -> Self {
        Self {
            context: Arc::new(RwLock::new(context)),
        }
    }

    pub fn current_context(
        &self,
    ) -> Result<Arc<sona_sqlite::SqliteApplicationContext>, DesktopRuntimeError> {
        let guard = self
            .context
            .read()
            .map_err(|e| DesktopRuntimeError::LockPoisoned(e.to_string()))?;
        Ok(Arc::clone(&*guard))
    }

    pub fn current_database(&self) -> Result<Arc<sona_sqlite::Database>, DesktopRuntimeError> {
        self.current_context().map(|ctx| ctx.database())
    }

    pub fn reload(
        &self,
        new_context: Arc<sona_sqlite::SqliteApplicationContext>,
    ) -> Result<(), DesktopRuntimeError> {
        let mut guard = self
            .context
            .write()
            .map_err(|e| DesktopRuntimeError::LockPoisoned(e.to_string()))?;
        *guard = new_context;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn create_legacy_v6_database(dir: &Path) {
        let db_path = dir.join("sona.db");
        let conn = Connection::open(db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_version (version INTEGER PRIMARY KEY);
             INSERT INTO schema_version (version) VALUES (6);
             CREATE TABLE legacy_test_table (id INTEGER PRIMARY KEY, content TEXT);
             INSERT INTO legacy_test_table (id, content) VALUES (1, 'legacy_data');",
        )
        .unwrap();
    }

    #[test]
    fn opens_fresh_database_at_current_schema() {
        let temp = tempfile::tempdir().unwrap();
        let db = open_and_migrate_sqlite_for_path_with_prompt(temp.path(), |_, _| {
            panic!("Prompt should not be called for a fresh database");
        })
        .unwrap();
        let version: i64 = db
            .with_connection(|conn| {
                conn.query_row(
                    "SELECT COALESCE(MAX(version), 0) FROM schema_version",
                    [],
                    |row| row.get(0),
                )
                .map_err(sona_sqlite::DatabaseError::QueryError)
            })
            .unwrap();
        assert_eq!(version, sona_sqlite::CURRENT_SCHEMA_VERSION);
    }

    #[test]
    fn legacy_schema_can_cancel_without_modifying_database() {
        let temp = tempfile::tempdir().unwrap();
        create_legacy_v6_database(temp.path());
        let err = open_and_migrate_sqlite_for_path_with_prompt(temp.path(), |found, minimum| {
            assert_eq!(found, 6);
            assert!(minimum >= 11);
            LegacyDatabaseAction::Exit
        })
        .unwrap_err();
        assert!(matches!(
            err,
            DesktopRuntimeError::LegacyDatabaseCancelled { found: 6, .. }
        ));
        assert!(temp.path().join("sona.db").exists());
    }
}
