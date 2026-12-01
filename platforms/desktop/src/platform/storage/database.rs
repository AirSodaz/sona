use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::platform::paths::{PathKind, PathPort, TauriPathProvider};
use crate::platform::startup_dialog::LegacyDatabaseAction;
use tauri::{AppHandle, Manager, Runtime};

pub const DATABASE_FILE_NAMES: [&str; 6] = [
    "sona.db",
    "sona.db-wal",
    "sona.db-shm",
    "sona-analytics.db",
    "sona-analytics.db-wal",
    "sona-analytics.db-shm",
];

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
) -> Result<Arc<sona_sqlite::Database>, Box<dyn std::error::Error>>
where
    P: FnMut(i64, i64) -> LegacyDatabaseAction,
{
    match sona_sqlite::Database::open(app_local_data_dir) {
        Ok(db) => Ok(Arc::new(db)),
        Err(sona_sqlite::DatabaseError::UnsupportedLegacySchemaVersion { found, minimum }) => {
            log::warn!(
                "Database schema version {found} is below minimum supported version {minimum}"
            );
            let action = prompt(found, minimum);
            match action {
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
                    Err(Box::new(
                        sona_sqlite::DatabaseError::UnsupportedLegacySchemaVersion {
                            found,
                            minimum,
                        },
                    ))
                }
            }
        }
        Err(err) => Err(Box::new(err)),
    }
}

pub fn open_and_migrate_sqlite_for_app<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<(Arc<sona_sqlite::Database>, PathBuf), Box<dyn std::error::Error>> {
    let path_provider = TauriPathProvider::from_app(app);
    let app_local_data_dir = path_provider
        .resolve_path(PathKind::AppLocalData)
        .map_err(std::io::Error::other)?;

    let db = open_and_migrate_sqlite_for_path_with_prompt(
        &app_local_data_dir,
        crate::platform::startup_dialog::prompt_legacy_database_migration,
    )?;
    Ok((db, app_local_data_dir))
}

#[derive(Clone)]
pub struct DesktopSqliteState {
    context: Arc<std::sync::RwLock<Arc<sona_sqlite::SqliteApplicationContext>>>,
}

impl DesktopSqliteState {
    pub fn new(context: Arc<sona_sqlite::SqliteApplicationContext>) -> Self {
        Self {
            context: Arc::new(std::sync::RwLock::new(context)),
        }
    }

    pub fn current_context(&self) -> Result<Arc<sona_sqlite::SqliteApplicationContext>, String> {
        let guard = self.context.read().map_err(|e| e.to_string())?;
        Ok(Arc::clone(&*guard))
    }

    pub fn current_database(&self) -> Result<Arc<sona_sqlite::Database>, String> {
        self.current_context().map(|ctx| ctx.database())
    }

    pub fn reload(
        &self,
        new_context: Arc<sona_sqlite::SqliteApplicationContext>,
    ) -> Result<(), String> {
        let mut guard = self.context.write().map_err(|e| e.to_string())?;
        *guard = new_context;
        Ok(())
    }
}

pub fn try_sqlite_application_context<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Arc<sona_sqlite::SqliteApplicationContext>, String> {
    let state = app
        .try_state::<DesktopSqliteState>()
        .ok_or_else(|| "Database application context has not been initialized".to_string())?;
    state.current_context()
}

pub fn reload_sqlite_application_context<R: Runtime>(
    app: &AppHandle<R>,
    new_context: Arc<sona_sqlite::SqliteApplicationContext>,
) -> Result<(), String> {
    let state = app
        .try_state::<DesktopSqliteState>()
        .ok_or_else(|| "DesktopSqliteState has not been initialized".to_string())?;
    state.reload(new_context)?;
    Ok(())
}

pub fn try_sqlite_database<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Arc<sona_sqlite::Database>, String> {
    let state = app
        .try_state::<DesktopSqliteState>()
        .ok_or_else(|| "Database application context has not been initialized".to_string())?;
    state.current_database()
}

pub fn sqlite_application_context<R: Runtime>(
    app: &AppHandle<R>,
) -> Arc<sona_sqlite::SqliteApplicationContext> {
    try_sqlite_application_context(app)
        .expect("Database application context is requested before being managed")
}

pub fn sqlite_database<R: Runtime>(app: &AppHandle<R>) -> Arc<sona_sqlite::Database> {
    try_sqlite_database(app).expect("Database is requested before being managed")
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
    fn test_open_fresh_database_succeeds() {
        let temp = tempfile::tempdir().unwrap();
        let db = open_and_migrate_sqlite_for_path_with_prompt(temp.path(), |_found, _min| {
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
    fn test_legacy_schema_version_exit_action() {
        let temp = tempfile::tempdir().unwrap();
        create_legacy_v6_database(temp.path());

        let mut prompt_called = false;
        let err = open_and_migrate_sqlite_for_path_with_prompt(temp.path(), |found, minimum| {
            prompt_called = true;
            assert_eq!(found, 6);
            assert_eq!(minimum, 11);
            LegacyDatabaseAction::Exit
        })
        .unwrap_err();

        assert!(prompt_called);
        let db_err = err.downcast_ref::<sona_sqlite::DatabaseError>().unwrap();
        assert!(matches!(
            db_err,
            sona_sqlite::DatabaseError::UnsupportedLegacySchemaVersion {
                found: 6,
                minimum: 11,
            }
        ));

        // Verify original legacy db file is preserved
        assert!(temp.path().join("sona.db").exists());
        let conn = Connection::open(temp.path().join("sona.db")).unwrap();
        let content: String = conn
            .query_row(
                "SELECT content FROM legacy_test_table WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(content, "legacy_data");
    }

    #[test]
    fn test_legacy_schema_version_backup_and_reset_action() {
        let temp = tempfile::tempdir().unwrap();
        create_legacy_v6_database(temp.path());

        // Also create a dummy lock file and real analytics sqlite file
        std::fs::write(temp.path().join(".history.lock"), b"lock").unwrap();
        drop(Connection::open(temp.path().join("sona-analytics.db")).unwrap());
        let mut prompt_called = false;
        let db = open_and_migrate_sqlite_for_path_with_prompt(temp.path(), |found, minimum| {
            prompt_called = true;
            assert_eq!(found, 6);
            assert_eq!(minimum, 11);
            LegacyDatabaseAction::BackupAndReset
        })
        .unwrap();

        assert!(prompt_called);

        // The new database should be at schema version 8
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

        // The legacy table should not exist in the new database
        let table_exists: bool = db
            .with_connection(|conn| {
                let count: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='legacy_test_table'",
                    [],
                    |row| row.get(0),
                )?;
                Ok(count > 0)
            })
            .unwrap();
        assert!(!table_exists);

        // Check backups directory
        let backups_root = temp.path().join("backups");
        assert!(backups_root.is_dir());
        let mut entries = std::fs::read_dir(&backups_root)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect::<Vec<_>>();
        assert_eq!(entries.len(), 1);

        let backup_dir = entries.pop().unwrap();
        let dir_name = backup_dir.file_name().unwrap().to_string_lossy();
        assert!(dir_name.starts_with("db_v6_"));

        // Verify backed up files
        assert!(backup_dir.join("sona.db").exists());
        assert!(backup_dir.join("sona-analytics.db").exists());
        assert!(backup_dir.join("backup_info.json").exists());

        let info_str = std::fs::read_to_string(backup_dir.join("backup_info.json")).unwrap();
        let info: serde_json::Value = serde_json::from_str(&info_str).unwrap();
        assert_eq!(info["schemaVersion"], 6);
        assert_eq!(info["reason"], "unsupported_legacy_schema_version");

        // Verify backed up database still has original legacy data
        let conn = Connection::open(backup_dir.join("sona.db")).unwrap();
        let content: String = conn
            .query_row(
                "SELECT content FROM legacy_test_table WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(content, "legacy_data");
    }

    #[test]
    fn test_v10_legacy_database_triggers_prompt_and_v11_is_auto_migrated_to_v12() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("sona.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_version (version INTEGER PRIMARY KEY);
             INSERT INTO schema_version (version) VALUES (10);",
        )
        .unwrap();
        drop(conn);

        let mut prompted = false;
        let _ = open_and_migrate_sqlite_for_path_with_prompt(temp.path(), |found, min| {
            assert_eq!(found, 10);
            assert_eq!(min, 11);
            prompted = true;
            LegacyDatabaseAction::Exit
        });
        assert!(
            prompted,
            "v10 legacy database must trigger migration prompt"
        );

        // Now test v11 database auto-migrating to v12
        let temp_v11 = tempfile::tempdir().unwrap();
        let db_path_v11 = temp_v11.path().join("sona.db");
        let conn_v11 = Connection::open(&db_path_v11).unwrap();
        conn_v11
            .execute_batch(
                "CREATE TABLE schema_version (version INTEGER PRIMARY KEY);
                 INSERT INTO schema_version (version) VALUES (11);
                 CREATE TABLE task_ledger (
                     id TEXT PRIMARY KEY,
                     kind TEXT NOT NULL,
                     status TEXT NOT NULL,
                     title TEXT NOT NULL,
                     tag_ids TEXT NOT NULL DEFAULT '[]',
                     version INTEGER NOT NULL DEFAULT 3
                 );",
            )
            .unwrap();
        drop(conn_v11);

        let db = open_and_migrate_sqlite_for_path_with_prompt(temp_v11.path(), |_found, _min| {
            panic!("Prompt must NOT be called for a v11 database since it can be migrated!");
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
    fn test_backup_and_reset_database_copies_and_removes_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();

        std::fs::write(root.join("sona.db"), b"main_db").unwrap();
        std::fs::write(root.join("sona.db-wal"), b"main_wal").unwrap();
        std::fs::write(root.join("sona.db-shm"), b"main_shm").unwrap();
        std::fs::write(root.join("sona-analytics.db"), b"analytics_db").unwrap();
        std::fs::write(root.join("sona-analytics.db-wal"), b"analytics_wal").unwrap();
        std::fs::write(root.join("sona-analytics.db-shm"), b"analytics_shm").unwrap();
        std::fs::write(root.join(".history.lock"), b"lock").unwrap();
        std::fs::write(root.join("sync.json"), b"keep_this").unwrap();

        let backup_dir = backup_and_reset_database(root, 7).unwrap();

        // In backup dir
        assert_eq!(
            std::fs::read(backup_dir.join("sona.db")).unwrap(),
            b"main_db"
        );
        assert_eq!(
            std::fs::read(backup_dir.join("sona.db-wal")).unwrap(),
            b"main_wal"
        );
        assert_eq!(
            std::fs::read(backup_dir.join("sona.db-shm")).unwrap(),
            b"main_shm"
        );
        assert_eq!(
            std::fs::read(backup_dir.join("sona-analytics.db")).unwrap(),
            b"analytics_db"
        );
        assert_eq!(
            std::fs::read(backup_dir.join("sona-analytics.db-wal")).unwrap(),
            b"analytics_wal"
        );
        assert_eq!(
            std::fs::read(backup_dir.join("sona-analytics.db-shm")).unwrap(),
            b"analytics_shm"
        );

        // Original database files and lock should be removed from root
        assert!(!root.join("sona.db").exists());
        assert!(!root.join("sona.db-wal").exists());
        assert!(!root.join("sona.db-shm").exists());
        assert!(!root.join("sona-analytics.db").exists());
        assert!(!root.join("sona-analytics.db-wal").exists());
        assert!(!root.join("sona-analytics.db-shm").exists());
        assert!(!root.join(".history.lock").exists());

        // Non-database file sync.json must be preserved!
        assert!(root.join("sync.json").exists());
        assert_eq!(std::fs::read(root.join("sync.json")).unwrap(), b"keep_this");
    }

    #[test]
    fn test_desktop_sqlite_state_hot_reload() {
        let temp1 = tempfile::tempdir().unwrap();
        let temp2 = tempfile::tempdir().unwrap();

        let db1 = open_and_migrate_sqlite_for_path_with_prompt(temp1.path(), |_found, _min| {
            panic!("Unexpected prompt");
        })
        .unwrap();
        let context1 = Arc::new(
            sona_sqlite::SqliteApplicationContext::from_database(temp1.path(), db1.clone())
                .unwrap(),
        );

        let state = DesktopSqliteState::new(context1);
        let initial_dir = state
            .current_context()
            .unwrap()
            .app_data_dir()
            .to_path_buf();
        assert_eq!(
            initial_dir,
            sona_sqlite::SqliteApplicationContext::normalize_existing_app_data_dir(temp1.path())
                .unwrap()
        );

        let db2 = open_and_migrate_sqlite_for_path_with_prompt(temp2.path(), |_found, _min| {
            panic!("Unexpected prompt");
        })
        .unwrap();
        let context2 = Arc::new(
            sona_sqlite::SqliteApplicationContext::from_database(temp2.path(), db2.clone())
                .unwrap(),
        );

        state.reload(context2).unwrap();
        let reloaded_dir = state
            .current_context()
            .unwrap()
            .app_data_dir()
            .to_path_buf();
        assert_eq!(
            reloaded_dir,
            sona_sqlite::SqliteApplicationContext::normalize_existing_app_data_dir(temp2.path())
                .unwrap()
        );
        assert_ne!(initial_dir, reloaded_dir);
    }
}
