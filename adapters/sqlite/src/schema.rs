use super::{Database, DatabaseError};
use rusqlite::OptionalExtension;

pub const CURRENT_SCHEMA_VERSION: i64 = 21;
const MIN_SUPPORTED_SCHEMA_VERSION: i64 = 11;

/// Initializes a new database at the current schema baseline or upgrades supported legacy databases.
pub fn run_migrations(db: &Database) -> Result<(), DatabaseError> {
    db.with_rw_transaction(|tx| {
        bootstrap_schema_version(tx)?;
        let applied_version = current_applied_schema_version(tx)?;

        if applied_version > CURRENT_SCHEMA_VERSION {
            return Err(DatabaseError::UnsupportedSchemaVersion {
                found: applied_version,
                current: CURRENT_SCHEMA_VERSION,
            });
        }

        if applied_version > 0 && applied_version < MIN_SUPPORTED_SCHEMA_VERSION {
            return Err(DatabaseError::UnsupportedLegacySchemaVersion {
                found: applied_version,
                minimum: MIN_SUPPORTED_SCHEMA_VERSION,
            });
        }

        if applied_version == 0 {
            initialize_current_schema(tx)?;
            tx.execute(
                "INSERT INTO schema_version (version) VALUES (?1)",
                [CURRENT_SCHEMA_VERSION],
            )?;
        } else if applied_version < CURRENT_SCHEMA_VERSION {
            if applied_version < 12 {
                migrate_v12(tx)?;
                tx.execute("INSERT INTO schema_version (version) VALUES (?1)", [12])?;
            }
            if applied_version < 13 {
                migrate_v13(tx)?;
                tx.execute("INSERT INTO schema_version (version) VALUES (?1)", [13])?;
            }
            if applied_version < 14 {
                migrate_v14(tx)?;
                tx.execute("INSERT INTO schema_version (version) VALUES (?1)", [14])?;
            }
            if applied_version < 15 {
                migrate_v15(tx)?;
                tx.execute("INSERT INTO schema_version (version) VALUES (?1)", [15])?;
            }
            if applied_version < 16 {
                migrate_v16(tx)?;
                tx.execute("INSERT INTO schema_version (version) VALUES (?1)", [16])?;
            }
            if applied_version < 17 {
                migrate_v17(tx)?;
                tx.execute("INSERT INTO schema_version (version) VALUES (?1)", [17])?;
            }
            if applied_version < 18 {
                migrate_v18(tx)?;
                tx.execute("INSERT INTO schema_version (version) VALUES (?1)", [18])?;
            }
            if applied_version < 19 {
                migrate_v19(tx)?;
                tx.execute("INSERT INTO schema_version (version) VALUES (?1)", [19])?;
            }
            if applied_version < 20 {
                migrate_v20(tx)?;
                tx.execute("INSERT INTO schema_version (version) VALUES (?1)", [20])?;
            }
            if applied_version < 21 {
                migrate_v21(tx)?;
                tx.execute("INSERT INTO schema_version (version) VALUES (?1)", [21])?;
            }
        }
        // This optional access path does not change the storage contract. Add it
        // to existing databases on writable open without requiring an upgrade
        // for read-only clients. Older partial schemas may lack the sync tables.
        if has_table(tx, "sync_outbox")? {
            tx.execute_batch(
                "CREATE INDEX IF NOT EXISTS idx_sync_outbox_entity_field
                 ON sync_outbox(entity_kind, entity_id, field_name)",
            )?;
        }
        // Most versions are already applied. Keep the dependency replay index
        // sparse and preserve the primary key order for dependency replay.
        if has_column(tx, "sync_entity_versions", "applied_to_domain")? {
            tx.execute_batch(
                "CREATE INDEX IF NOT EXISTS idx_sync_pending_versions
                 ON sync_entity_versions(entity_kind, entity_id, field_name)
                 WHERE applied_to_domain = 0",
            )?;
        }
        Ok(())
    })
}

pub(crate) fn validate_current_schema(
    connection: &rusqlite::Connection,
) -> Result<(), DatabaseError> {
    let applied_version = connection
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_version",
            [],
            |row| row.get(0),
        )
        .map_err(DatabaseError::QueryError)?;
    if applied_version > CURRENT_SCHEMA_VERSION {
        return Err(DatabaseError::UnsupportedSchemaVersion {
            found: applied_version,
            current: CURRENT_SCHEMA_VERSION,
        });
    }
    if applied_version > 0 && applied_version < MIN_SUPPORTED_SCHEMA_VERSION {
        return Err(DatabaseError::UnsupportedLegacySchemaVersion {
            found: applied_version,
            minimum: MIN_SUPPORTED_SCHEMA_VERSION,
        });
    }
    if applied_version < CURRENT_SCHEMA_VERSION {
        return Err(DatabaseError::SchemaMigrationRequired {
            found: applied_version,
            current: CURRENT_SCHEMA_VERSION,
        });
    }
    Ok(())
}

fn initialize_current_schema(tx: &rusqlite::Transaction) -> Result<(), rusqlite::Error> {
    // Keep the schema-building phases together so the fresh baseline stays easy to audit.
    migrate_v1(tx)?;
    migrate_v2(tx)?;
    migrate_v3(tx)?;
    migrate_v4(tx)?;
    migrate_v5(tx)?;
    migrate_v6(tx)?;
    migrate_v7(tx)?;
    migrate_v8(tx)?;
    migrate_v9(tx)?;
    migrate_v10(tx)?;
    migrate_v11(tx)?;
    migrate_v12(tx)?;
    migrate_v13(tx)?;
    migrate_v14(tx)?;
    migrate_v15(tx)?;
    migrate_v16(tx)?;
    migrate_v17(tx)?;
    migrate_v18(tx)?;
    migrate_v19(tx)?;
    migrate_v20(tx)?;
    migrate_v21(tx)
}

fn migrate_v21(tx: &rusqlite::Transaction<'_>) -> Result<(), rusqlite::Error> {
    let mut has_llm_usage_table = false;
    let mut has_project_id = false;
    {
        let mut stmt = tx.prepare("PRAGMA analytics.table_info(llm_usage)")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            has_llm_usage_table = true;
            let name: String = row.get(1)?;
            if name == "project_id" {
                has_project_id = true;
                break;
            }
        }
    }
    if !has_llm_usage_table {
        return Ok(());
    }
    if !has_project_id {
        tx.execute(
            "ALTER TABLE analytics.llm_usage ADD COLUMN project_id TEXT",
            [],
        )?;
    }
    tx.execute(
        "UPDATE analytics.llm_usage
         SET project_id = NULLIF(TRIM(project_id, char(9, 10, 13, 32)), '')
         WHERE project_id IS NOT NULL
           AND (project_id = '' OR project_id != TRIM(project_id, char(9, 10, 13, 32)))",
        [],
    )?;
    // Rebuild the index in place so early dev databases from this branch replace the plain column index.
    tx.execute(
        "DROP INDEX IF EXISTS analytics.idx_llm_usage_project_id",
        [],
    )?;
    tx.execute(
        "CREATE INDEX analytics.idx_llm_usage_project_id
         ON llm_usage(NULLIF(TRIM(project_id, char(9, 10, 13, 32)), ''))",
        [],
    )?;
    Ok(())
}

fn migrate_v20(tx: &rusqlite::Transaction<'_>) -> Result<(), rusqlite::Error> {
    if has_table(tx, "speaker_profile_samples")? {
        if !has_column(tx, "speaker_profile_samples", "content_hash")? {
            tx.execute(
                "ALTER TABLE speaker_profile_samples ADD COLUMN content_hash TEXT NOT NULL DEFAULT ''",
                [],
            )?;
        }
        if !has_column(tx, "speaker_profile_samples", "byte_size")? {
            tx.execute(
                "ALTER TABLE speaker_profile_samples ADD COLUMN byte_size INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
    }
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS sync_speaker_blobs (
            content_hash TEXT PRIMARY KEY,
            byte_size INTEGER NOT NULL DEFAULT 0,
            uploaded_at_ms INTEGER,
            unreferenced_at_ms INTEGER
        );
        CREATE TABLE IF NOT EXISTS sync_speaker_file_deletions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            profile_id TEXT NOT NULL,
            sample_id TEXT,
            file_path TEXT NOT NULL DEFAULT ''
        );",
    )?;
    Ok(())
}

fn migrate_v19(tx: &rusqlite::Transaction<'_>) -> Result<(), rusqlite::Error> {
    if has_table(tx, "transcript_snapshots")? {
        if !has_column(tx, "transcript_snapshots", "label")? {
            tx.execute("ALTER TABLE transcript_snapshots ADD COLUMN label TEXT", [])?;
        }
        if !has_column(tx, "transcript_snapshots", "pinned")? {
            tx.execute(
                "ALTER TABLE transcript_snapshots ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
    }
    Ok(())
}

fn migrate_v18(tx: &rusqlite::Transaction<'_>) -> Result<(), rusqlite::Error> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS config_portable (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            payload_json TEXT NOT NULL DEFAULT '{}',
            schema_version INTEGER NOT NULL DEFAULT 11,
            updated_at INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS config_device (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            payload_json TEXT NOT NULL DEFAULT '{}',
            schema_version INTEGER NOT NULL DEFAULT 11,
            updated_at INTEGER NOT NULL DEFAULT 0,
            http_server_enabled INTEGER NOT NULL DEFAULT 0,
            http_server_host TEXT NOT NULL DEFAULT '127.0.0.1',
            http_server_port INTEGER NOT NULL DEFAULT 14200,
            http_server_max_concurrent INTEGER NOT NULL DEFAULT 2,
            http_server_max_queue_size INTEGER NOT NULL DEFAULT 100,
            http_server_max_upload_size_mb INTEGER NOT NULL DEFAULT 50,
            http_server_job_ttl_minutes INTEGER NOT NULL DEFAULT 60,
            http_server_max_streaming INTEGER NOT NULL DEFAULT 2,
            http_server_ip_whitelist TEXT NOT NULL DEFAULT 'localhost',
            gpu_acceleration TEXT NOT NULL DEFAULT 'auto'
        );

        CREATE TABLE IF NOT EXISTS local_credentials (
            entity_id TEXT PRIMARY KEY,
            category TEXT NOT NULL,
            target_id TEXT NOT NULL,
            nonce BLOB NOT NULL,
            ciphertext BLOB NOT NULL,
            updated_at INTEGER NOT NULL
        );",
    )?;

    if has_table(tx, "app_config")? {
        let portable_count: i64 =
            tx.query_row("SELECT COUNT(*) FROM config_portable", [], |row| row.get(0))?;
        let device_count: i64 =
            tx.query_row("SELECT COUNT(*) FROM config_device", [], |row| row.get(0))?;
        if portable_count == 0
            && device_count == 0
            && let Some((raw_json, updated_at)) = tx
                .query_row(
                    "SELECT config, updated_at FROM app_config WHERE id = 1",
                    [],
                    |row| {
                        Ok((
                            row.get::<_, rusqlite::types::Value>(0)?,
                            row.get::<_, i64>(1)?,
                        ))
                    },
                )
                .optional()?
        {
            let raw_value = match raw_json {
                rusqlite::types::Value::Text(text) => {
                    match serde_json::from_str::<serde_json::Value>(&text) {
                        Ok(value) => value,
                        Err(_) => {
                            log::warn!(
                                "[Schema] Skipping v18 layered backfill: app_config.config is not usable JSON"
                            );
                            return finish_v18_sync_cleanup(tx);
                        }
                    }
                }
                _ => {
                    log::warn!(
                        "[Schema] Skipping v18 layered backfill: app_config.config is not usable JSON"
                    );
                    return finish_v18_sync_cleanup(tx);
                }
            };
            let unwrapped = sona_core::config::unwrap_app_config_payload(&raw_value);
            let needs_legacy_migration = unwrapped
                .get("configVersion")
                .and_then(serde_json::Value::as_i64)
                .is_some_and(|v| v < sona_core::config::CURRENT_CONFIG_VERSION)
                || unwrapped.get("hotwords").is_some()
                || unwrapped.get("textReplacements").is_some()
                || unwrapped.get("recognitionModelPath").is_some()
                || unwrapped.get("offlineModelPath").is_some()
                || unwrapped.get("vadModelPath").is_some()
                || unwrapped.get("punctuationModelPath").is_some();
            let (mut portable, device, migrated_for_library) = if needs_legacy_migration {
                let migrated = sona_core::config::migrate_app_config(
                    Some(unwrapped.clone()),
                    "Migrated Rules".to_string(),
                );
                let pair =
                    sona_core::config::split_flat_app_config(&migrated.config).map_err(|err| {
                        rusqlite::Error::FromSqlConversionFailure(
                            0,
                            rusqlite::types::Type::Text,
                            Box::new(std::io::Error::new(
                                std::io::ErrorKind::InvalidData,
                                format!(
                                    "Failed to split legacy app_config during v18 migration: {err}"
                                ),
                            )),
                        )
                    })?;
                (pair.0, pair.1, Some(migrated.config))
            } else {
                match sona_core::config::split_flat_app_config(unwrapped) {
                    Ok((p, d)) => (p, d, None),
                    Err(_) => {
                        let migrated = sona_core::config::migrate_app_config(
                            Some(unwrapped.clone()),
                            "Migrated Rules".to_string(),
                        );
                        let pair = sona_core::config::split_flat_app_config(&migrated.config)
                            .map_err(|err| {
                                rusqlite::Error::FromSqlConversionFailure(
                                    0,
                                    rusqlite::types::Type::Text,
                                    Box::new(std::io::Error::new(
                                        std::io::ErrorKind::InvalidData,
                                        format!(
                                            "Failed to split legacy app_config during v18 migration: {err}"
                                        ),
                                    )),
                                )
                            })?;
                        (pair.0, pair.1, Some(migrated.config))
                    }
                }
            };
            if let Some(migrated_config) = migrated_for_library
                && has_table(tx, "vocabulary_sets")?
                && has_table(tx, "vocabulary_rules")?
                && let Ok(state) = sona_application::config::app_config_stored_state_from_value(
                    &migrated_config,
                    updated_at,
                )
            {
                let existing_vocab_count: i64 = tx.query_row(
                    "SELECT COUNT(*) FROM vocabulary_sets WHERE kind IN ('hotword', 'text_replacement')",
                    [],
                    |row| row.get(0),
                )?;
                if existing_vocab_count == 0
                    && (!state.library.hotword_sets.is_empty()
                        || !state.library.text_replacement_sets.is_empty())
                {
                    if let Some(reconciled_dict) =
                        sona_core::vocabulary::reconcile_dictionary_from_library(
                            &portable.dictionary_content,
                            &state.library,
                        )
                    {
                        portable.dictionary_content = reconciled_dict;
                        let _ = portable.normalize_and_validate();
                    }
                    crate::config_store::library::replace_hotword_and_replacement_sets(
                        tx,
                        &state.library.hotword_sets,
                        &state.library.text_replacement_sets,
                        updated_at,
                    )
                    .map_err(|err| {
                        rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::other(
                            err.to_string(),
                        )))
                    })?;
                }
            }
            let portable_json = serde_json::to_string(&portable)
                .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
            let device_json = serde_json::to_string(&device)
                .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
            let projection = device.startup_projection();
            tx.execute(
                "INSERT INTO config_portable (id, payload_json, schema_version, updated_at)
                 VALUES (1, ?1, ?2, ?3)
                 ON CONFLICT(id) DO NOTHING",
                rusqlite::params![
                    portable_json,
                    sona_core::config::CURRENT_LAYERED_CONFIG_VERSION,
                    updated_at,
                ],
            )?;
            tx.execute(
                "INSERT INTO config_device (
                    id, payload_json, schema_version, updated_at, http_server_enabled,
                    http_server_host, http_server_port, http_server_max_concurrent,
                    http_server_max_queue_size, http_server_max_upload_size_mb,
                    http_server_job_ttl_minutes, http_server_max_streaming,
                    http_server_ip_whitelist, gpu_acceleration
                 )
                 VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT(id) DO NOTHING",
                rusqlite::params![
                    device_json,
                    sona_core::config::CURRENT_LAYERED_CONFIG_VERSION,
                    updated_at,
                    projection.http_server_enabled as i64,
                    projection.host,
                    projection.port,
                    projection.max_concurrent,
                    projection.max_queue_size,
                    projection.max_upload_size_mb,
                    projection.job_ttl_minutes,
                    projection.max_streaming,
                    projection.ip_whitelist,
                    projection.gpu_acceleration,
                ],
            )?;
        }
    }

    finish_v18_sync_cleanup(tx)
}

fn finish_v18_sync_cleanup(tx: &rusqlite::Transaction<'_>) -> Result<(), rusqlite::Error> {
    if has_table(tx, "sync_outbox")? {
        let mut stmt = tx.prepare_cached(
            "DELETE FROM sync_outbox
             WHERE entity_kind IN ('\"setting\"', '\"Setting\"', 'Setting', 'setting')
               AND entity_id = ?1",
        )?;
        for entity_id in sona_core::config::RETIRED_SETTING_ENTITY_IDS {
            stmt.execute([*entity_id])?;
        }
    }

    if has_table(tx, "sync_conflicts")? {
        let mut stmt = tx.prepare_cached(
            "UPDATE sync_conflicts
             SET resolved_at = 0
             WHERE entity_kind IN ('\"setting\"', '\"Setting\"', 'Setting', 'setting')
               AND entity_id = ?1
               AND resolved_at IS NULL",
        )?;
        for entity_id in sona_core::config::RETIRED_SETTING_ENTITY_IDS {
            stmt.execute([*entity_id])?;
        }
    }

    if has_table(tx, "sync_entity_versions")? {
        let mut stmt = tx.prepare_cached(
            "DELETE FROM sync_entity_versions
             WHERE entity_kind IN ('\"setting\"', '\"Setting\"', 'Setting', 'setting')
               AND entity_id = ?1",
        )?;
        for entity_id in sona_core::config::RETIRED_SETTING_ENTITY_IDS {
            stmt.execute([*entity_id])?;
        }
    }

    if has_table(tx, "sync_delete_snapshots")? {
        let mut stmt = tx.prepare_cached(
            "DELETE FROM sync_delete_snapshots
             WHERE entity_kind IN ('\"setting\"', '\"Setting\"', 'Setting', 'setting')
               AND entity_id = ?1",
        )?;
        for entity_id in sona_core::config::RETIRED_SETTING_ENTITY_IDS {
            stmt.execute([*entity_id])?;
        }
    }

    Ok(())
}

fn migrate_v17(tx: &rusqlite::Transaction<'_>) -> Result<(), rusqlite::Error> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS sync_delete_snapshots (
            entity_kind TEXT NOT NULL,
            entity_id TEXT NOT NULL,
            snapshot_json TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            PRIMARY KEY (entity_kind, entity_id)
        );",
    )
}

fn migrate_v16(tx: &rusqlite::Transaction<'_>) -> Result<(), rusqlite::Error> {
    if has_table(tx, "sync_entity_versions")?
        && !has_column(tx, "sync_entity_versions", "published")?
    {
        tx.execute(
            "ALTER TABLE sync_entity_versions ADD COLUMN published INTEGER NOT NULL DEFAULT 1",
            [],
        )?;
        if has_table(tx, "sync_outbox")? {
            tx.execute(
                "UPDATE sync_entity_versions
                 SET published = 0
                 WHERE EXISTS (
                     SELECT 1 FROM sync_outbox o
                     WHERE o.entity_kind = sync_entity_versions.entity_kind
                       AND o.entity_id = sync_entity_versions.entity_id
                       AND o.field_name = sync_entity_versions.field_name
                 )",
                [],
            )?;
        }
    }
    Ok(())
}

fn migrate_v15(tx: &rusqlite::Transaction<'_>) -> Result<(), rusqlite::Error> {
    if has_table(tx, "sync_outbox")? && !has_column(tx, "sync_outbox", "force_publish")? {
        tx.execute(
            "ALTER TABLE sync_outbox ADD COLUMN force_publish INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    Ok(())
}

fn migrate_v14(tx: &rusqlite::Transaction<'_>) -> Result<(), rusqlite::Error> {
    if has_table(tx, "sync_entity_versions")?
        && !has_column(tx, "sync_entity_versions", "applied_to_domain")?
    {
        tx.execute(
            "ALTER TABLE sync_entity_versions ADD COLUMN applied_to_domain INTEGER NOT NULL DEFAULT 1",
            [],
        )?;
    }
    Ok(())
}

fn migrate_v13(tx: &rusqlite::Transaction<'_>) -> Result<(), rusqlite::Error> {
    if has_table(tx, "sync_state")? && !has_column(tx, "sync_state", "scope_json")? {
        tx.execute("ALTER TABLE sync_state ADD COLUMN scope_json TEXT", [])?;
    }
    Ok(())
}

fn migrate_v12(tx: &rusqlite::Transaction<'_>) -> Result<(), rusqlite::Error> {
    tx.execute_batch(
        "ALTER TABLE task_ledger ADD COLUMN project_id TEXT;
         UPDATE task_ledger
            SET project_id = CASE
                WHEN json_valid(tag_ids) THEN NULLIF(trim(json_extract(tag_ids, '$[0]')), '')
                ELSE NULL
            END;
         ALTER TABLE task_ledger DROP COLUMN tag_ids;",
    )?;
    tx.execute(
        "UPDATE task_ledger SET version = ?1",
        [sona_core::task_ledger::types::TASK_LEDGER_VERSION as i64],
    )?;
    migrate_v12_sync_tables(tx)?;
    Ok(())
}

fn normalize_legacy_sync_operation(op: &mut serde_json::Value) -> Option<(String, String)> {
    let entity = op.get_mut("entity")?.as_object_mut()?;
    if entity.get("kind").and_then(serde_json::Value::as_str) == Some("tag") {
        entity.insert(
            "kind".to_string(),
            serde_json::Value::String("project".to_string()),
        );
    }
    let entity_kind_str = entity.get("kind")?.as_str()?.to_string();

    let kind_obj = op.get_mut("kind")?.as_object_mut()?;
    let op_type = kind_obj.get("kind").and_then(serde_json::Value::as_str)?;
    let field_name = if op_type == "set_field" {
        let current_field = kind_obj.get("field").and_then(serde_json::Value::as_str)?;
        if current_field == "tagIds" {
            let value_arr = kind_obj.get("value").and_then(serde_json::Value::as_array);
            if entity_kind_str == "history_item" {
                let first_id = value_arr.and_then(|arr| {
                    arr.iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(str::trim)
                        .find(|s| !s.is_empty())
                        .map(str::to_string)
                });
                kind_obj.insert(
                    "field".to_string(),
                    serde_json::Value::String("projectId".to_string()),
                );
                kind_obj.insert(
                    "value".to_string(),
                    first_id
                        .map(serde_json::Value::String)
                        .unwrap_or(serde_json::Value::Null),
                );
                "projectId".to_string()
            } else if entity_kind_str == "automation_rule" {
                let values = value_arr?;
                let project_id = values
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::trim)
                    .find(|s| !matches!(*s, "" | "inbox" | "none"))
                    .unwrap_or_default()
                    .to_string();
                kind_obj.insert(
                    "field".to_string(),
                    serde_json::Value::String("projectId".to_string()),
                );
                kind_obj.insert("value".to_string(), serde_json::Value::String(project_id));
                "projectId".to_string()
            } else {
                return None;
            }
        } else {
            current_field.to_string()
        }
    } else {
        "__entity__".to_string()
    };

    let entity_kind_json = serde_json::to_string(&entity_kind_str).ok()?;
    Some((entity_kind_json, field_name))
}

fn migrate_v12_sync_tables(tx: &rusqlite::Transaction<'_>) -> Result<(), rusqlite::Error> {
    if has_table(tx, "sync_entity_versions")? {
        let rows: Vec<(String, String, String, String)> = {
            let mut stmt = tx.prepare(
                "SELECT entity_kind, entity_id, field_name, operation_json
                 FROM sync_entity_versions
                 WHERE entity_kind = '\"tag\"' OR field_name = 'tagIds'",
            )?;
            let mapped = stmt.query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };
        for (old_kind, entity_id, old_field, op_json) in rows {
            tx.execute(
                "DELETE FROM sync_entity_versions WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name = ?3",
                rusqlite::params![old_kind, entity_id, old_field],
            )?;
            if let Ok(mut op) = serde_json::from_str::<serde_json::Value>(&op_json)
                && let Some((new_kind, new_field)) = normalize_legacy_sync_operation(&mut op)
                && let Ok(updated_json) = serde_json::to_string(&op)
            {
                tx.execute(
                    "INSERT OR IGNORE INTO sync_entity_versions (entity_kind, entity_id, field_name, operation_json)
                     VALUES (?1, ?2, ?3, ?4)",
                    rusqlite::params![new_kind, entity_id, new_field, updated_json],
                )?;
            }
        }
    }

    if has_table(tx, "sync_outbox")? {
        let rows: Vec<(String, String)> = {
            let mut stmt = tx.prepare(
                "SELECT operation_id, operation_json
                 FROM sync_outbox
                 WHERE entity_kind = '\"tag\"' OR field_name = 'tagIds'",
            )?;
            let mapped = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };
        for (operation_id, op_json) in rows {
            let migrated = serde_json::from_str::<serde_json::Value>(&op_json)
                .ok()
                .and_then(|mut op| {
                    let (new_kind, new_field) = normalize_legacy_sync_operation(&mut op)?;
                    let updated_json = serde_json::to_string(&op).ok()?;
                    Some((new_kind, new_field, updated_json))
                });
            if let Some((new_kind, new_field, updated_json)) = migrated {
                tx.execute(
                    "UPDATE sync_outbox SET entity_kind = ?1, field_name = ?2, operation_json = ?3 WHERE operation_id = ?4",
                    rusqlite::params![new_kind, new_field, updated_json, operation_id],
                )?;
            } else {
                tx.execute(
                    "DELETE FROM sync_outbox WHERE operation_id = ?1",
                    [&operation_id],
                )?;
            }
        }
    }

    if has_table(tx, "sync_conflicts")? {
        let rows: Vec<(String, String)> = {
            let mut stmt = tx.prepare(
                "SELECT conflict_id, conflict_json
                 FROM sync_conflicts
                 WHERE entity_kind = '\"tag\"' OR field_name = 'tagIds'",
            )?;
            let mapped = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };
        for (conflict_id, conflict_json) in rows {
            let migrated = serde_json::from_str::<serde_json::Value>(&conflict_json)
                .ok()
                .and_then(|mut conflict| {
                    let (new_kind, new_field) =
                        normalize_legacy_sync_operation(conflict.get_mut("winner")?)?;
                    normalize_legacy_sync_operation(conflict.get_mut("loser")?)?;
                    let updated_json = serde_json::to_string(&conflict).ok()?;
                    Some((new_kind, new_field, updated_json))
                });
            if let Some((new_kind, new_field, updated_json)) = migrated {
                tx.execute(
                    "UPDATE sync_conflicts SET entity_kind = ?1, field_name = ?2, conflict_json = ?3 WHERE conflict_id = ?4",
                    rusqlite::params![new_kind, new_field, updated_json, conflict_id],
                )?;
            } else {
                tx.execute(
                    "DELETE FROM sync_conflicts WHERE conflict_id = ?1",
                    [&conflict_id],
                )?;
            }
        }
    }

    Ok(())
}
fn bootstrap_schema_version(tx: &rusqlite::Transaction) -> Result<(), rusqlite::Error> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_version (
            version INTEGER PRIMARY KEY,
            applied_at TEXT NOT NULL DEFAULT (datetime('now'))
        );",
    )
}

fn current_applied_schema_version(tx: &rusqlite::Transaction) -> Result<i64, rusqlite::Error> {
    tx.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_version",
        [],
        |row| row.get(0),
    )
}

// ---------------------------------------------------------------------------
// v1: Current schema — all SQLite-backed data domains
// ---------------------------------------------------------------------------
fn migrate_v1(tx: &rusqlite::Transaction) -> Result<(), rusqlite::Error> {
    tx.execute_batch(
        "
        -- Projects (replaces projects/index.json)
        CREATE TABLE projects (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL DEFAULT '',
            description TEXT NOT NULL DEFAULT '',
            icon TEXT,
            color TEXT,
            sort_order INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            summary_template_id TEXT DEFAULT 'general',
            translation_language TEXT DEFAULT 'zh',
            polish_preset_id TEXT DEFAULT 'general',
            polish_scenario TEXT,
            polish_context TEXT,
            export_file_name_prefix TEXT NOT NULL DEFAULT ''
        );

        CREATE TABLE project_pipelines (
            project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
            pipeline_json TEXT NOT NULL DEFAULT '{}',
            updated_at INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE project_default_links (
            project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            kind TEXT NOT NULL,
            target_id TEXT NOT NULL,
            sort_order INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (project_id, kind, target_id)
        );

        CREATE INDEX idx_project_default_links_kind_target
            ON project_default_links(kind, target_id);

        -- History Items (replaces history/index.json)
        CREATE TABLE history_items (
            id TEXT PRIMARY KEY,
            timestamp INTEGER NOT NULL,
            duration REAL NOT NULL DEFAULT 0.0,
            audio_path TEXT NOT NULL DEFAULT '',
            audio_status TEXT NOT NULL DEFAULT 'available',
            transcript_path TEXT NOT NULL DEFAULT '',
            title TEXT NOT NULL DEFAULT '',
            preview_text TEXT NOT NULL DEFAULT '',
            icon TEXT,
            kind TEXT NOT NULL DEFAULT 'recording',
            search_content TEXT NOT NULL DEFAULT '',
            project_id TEXT REFERENCES projects(id) ON DELETE SET NULL,
            status TEXT NOT NULL DEFAULT 'complete',
            draft_source TEXT,
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        );

        CREATE INDEX idx_history_items_timestamp ON history_items(timestamp);
        CREATE INDEX idx_history_items_project_id ON history_items(project_id);
        CREATE INDEX idx_history_items_project_timestamp ON history_items(project_id, timestamp DESC);
        CREATE INDEX idx_history_items_kind ON history_items(kind);
        CREATE INDEX idx_history_items_status ON history_items(status);

        -- Transcripts (replaces history/{id}.json files)
        CREATE TABLE history_transcripts (
            history_id TEXT PRIMARY KEY REFERENCES history_items(id) ON DELETE CASCADE,
            segments TEXT NOT NULL DEFAULT '[]'
        );

        -- Summaries (replaces history/{id}.summary.json files)
        CREATE TABLE history_summaries (
            history_id TEXT PRIMARY KEY REFERENCES history_items(id) ON DELETE CASCADE,
            payload TEXT NOT NULL DEFAULT '{}'
        );

        -- Transcript Snapshots (replaces history/versions/{id}/*.json)
        CREATE TABLE transcript_snapshots (
            id TEXT NOT NULL,
            history_id TEXT NOT NULL REFERENCES history_items(id) ON DELETE CASCADE,
            reason TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            segment_count INTEGER NOT NULL DEFAULT 0,
            segments TEXT NOT NULL DEFAULT '[]',
            label TEXT,
            pinned INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (history_id, id)
        );

        CREATE INDEX idx_snapshots_history_id ON transcript_snapshots(history_id);

        -- App Settings (SQLite key/value settings)
        CREATE TABLE app_settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        -- App Config (SQLite application configuration)
        CREATE TABLE app_config (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            config TEXT NOT NULL DEFAULT '{}',
            config_version INTEGER NOT NULL DEFAULT 7,
            updated_at INTEGER NOT NULL DEFAULT 0,
            http_server_enabled INTEGER NOT NULL DEFAULT 0,
            http_server_host TEXT NOT NULL DEFAULT '127.0.0.1',
            http_server_port INTEGER NOT NULL DEFAULT 14200,
            http_server_api_key TEXT NOT NULL DEFAULT '',
            http_server_max_concurrent INTEGER NOT NULL DEFAULT 2,
            http_server_max_queue_size INTEGER NOT NULL DEFAULT 100,
            http_server_max_upload_size_mb INTEGER NOT NULL DEFAULT 50,
            http_server_job_ttl_minutes INTEGER NOT NULL DEFAULT 60,
            http_server_max_streaming INTEGER NOT NULL DEFAULT 2,
            http_server_ip_whitelist TEXT NOT NULL DEFAULT 'localhost',
            gpu_acceleration TEXT NOT NULL DEFAULT 'auto'
        );

        CREATE TABLE summary_templates (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL DEFAULT '',
            instructions TEXT NOT NULL DEFAULT '',
            sort_order INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL DEFAULT 0,
            updated_at INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE polish_presets (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL DEFAULT '',
            context TEXT NOT NULL DEFAULT '',
            sort_order INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL DEFAULT 0,
            updated_at INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE vocabulary_sets (
            id TEXT NOT NULL,
            kind TEXT NOT NULL CHECK(kind IN ('text_replacement', 'hotword', 'polish_keyword')),
            name TEXT NOT NULL DEFAULT '',
            enabled INTEGER NOT NULL DEFAULT 1,
            ignore_case INTEGER NOT NULL DEFAULT 0,
            keywords TEXT NOT NULL DEFAULT '',
            sort_order INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL DEFAULT 0,
            updated_at INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (kind, id)
        );

        CREATE TABLE vocabulary_rules (
            id TEXT NOT NULL,
            set_kind TEXT NOT NULL,
            set_id TEXT NOT NULL,
            from_text TEXT NOT NULL DEFAULT '',
            to_text TEXT NOT NULL DEFAULT '',
            text TEXT NOT NULL DEFAULT '',
            sort_order INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (set_kind, set_id, id),
            FOREIGN KEY (set_kind, set_id)
                REFERENCES vocabulary_sets(kind, id)
                ON DELETE CASCADE
        );

        CREATE TABLE speaker_profiles (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL DEFAULT '',
            enabled INTEGER NOT NULL DEFAULT 1,
            sort_order INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL DEFAULT 0,
            updated_at INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE speaker_profile_samples (
            id TEXT NOT NULL,
            profile_id TEXT NOT NULL REFERENCES speaker_profiles(id) ON DELETE CASCADE,
            file_path TEXT NOT NULL DEFAULT '',
            source_name TEXT NOT NULL DEFAULT '',
            duration_seconds REAL NOT NULL DEFAULT 0.0,
            sort_order INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (profile_id, id)
        );

        -- Automation Rules (replaces automation/rules.json)
        CREATE TABLE automation_rules (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL DEFAULT '',
            project_id TEXT NOT NULL DEFAULT '',
            preset_id TEXT NOT NULL DEFAULT 'custom',
            watch_directory TEXT NOT NULL DEFAULT '',
            recursive INTEGER NOT NULL DEFAULT 0,
            enabled INTEGER NOT NULL DEFAULT 0,
            stage_auto_polish INTEGER NOT NULL DEFAULT 0,
            stage_polish_preset_id TEXT NOT NULL DEFAULT 'general',
            stage_auto_translate INTEGER NOT NULL DEFAULT 0,
            stage_translation_language TEXT NOT NULL DEFAULT 'en',
            stage_export_enabled INTEGER NOT NULL DEFAULT 0,
            export_directory TEXT NOT NULL DEFAULT '',
            export_format TEXT NOT NULL DEFAULT 'txt',
            export_mode TEXT NOT NULL DEFAULT 'original',
            export_prefix TEXT NOT NULL DEFAULT '',
            created_at INTEGER NOT NULL DEFAULT 0,
            updated_at INTEGER NOT NULL DEFAULT 0
        );

        -- Automation Processed Entries (replaces automation/processed.json)
        CREATE TABLE automation_processed (
            id TEXT PRIMARY KEY,
            rule_id TEXT NOT NULL DEFAULT '',
            file_path TEXT NOT NULL DEFAULT '',
            source_fingerprint TEXT NOT NULL DEFAULT '',
            size INTEGER NOT NULL DEFAULT 0,
            mtime_ms INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL DEFAULT 'complete',
            processed_at INTEGER NOT NULL DEFAULT 0,
            history_id TEXT,
            export_path TEXT,
            error_message TEXT
        );
        CREATE INDEX idx_automation_processed_rule_id ON automation_processed(rule_id);
        CREATE INDEX idx_automation_processed_file_path ON automation_processed(file_path);

        -- Task Ledger (replaces task-ledger/ledger.json)
        CREATE TABLE task_ledger (
            id TEXT PRIMARY KEY,
            kind TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL DEFAULT '',
            title TEXT NOT NULL DEFAULT '',
            progress REAL NOT NULL DEFAULT 0.0,
            created_at INTEGER NOT NULL DEFAULT 0,
            updated_at INTEGER NOT NULL DEFAULT 0,
            retryable INTEGER NOT NULL DEFAULT 0,
            cancelable INTEGER NOT NULL DEFAULT 0,
            recoverable INTEGER NOT NULL DEFAULT 0,
            stage TEXT,
            history_id TEXT,
            project_id TEXT,
            file_path TEXT,
            automation_rule_id TEXT,
            source_fingerprint TEXT,
            error_message TEXT,
            template_id TEXT,
            target_language TEXT,
            version INTEGER NOT NULL DEFAULT 1
        );
        CREATE INDEX idx_task_ledger_status ON task_ledger(status);
        CREATE INDEX idx_task_ledger_updated_at ON task_ledger(updated_at);

        CREATE TABLE analytics.llm_usage (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            occurred_at TEXT NOT NULL,
            provider TEXT NOT NULL DEFAULT '',
            category TEXT NOT NULL DEFAULT '',
            prompt_tokens INTEGER NOT NULL DEFAULT 0,
            completion_tokens INTEGER NOT NULL DEFAULT 0,
            total_tokens INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX analytics.idx_llm_usage_occurred_at ON llm_usage(occurred_at);

        CREATE VIRTUAL TABLE history_items_fts USING fts5(
            title,
            preview_text,
            search_content,
            content='history_items',
            content_rowid='rowid',
            tokenize='trigram'
        );

        CREATE TRIGGER tbl_history_items_ai AFTER INSERT ON history_items BEGIN
          INSERT INTO history_items_fts(rowid, title, preview_text, search_content)
          VALUES (new.rowid, new.title, new.preview_text, new.search_content);
        END;

        CREATE TRIGGER tbl_history_items_ad AFTER DELETE ON history_items BEGIN
          INSERT INTO history_items_fts(history_items_fts, rowid, title, preview_text, search_content)
          VALUES ('delete', old.rowid, old.title, old.preview_text, old.search_content);
        END;

        CREATE TRIGGER tbl_history_items_au AFTER UPDATE OF title, preview_text, search_content ON history_items BEGIN
          INSERT INTO history_items_fts(history_items_fts, rowid, title, preview_text, search_content)
          VALUES ('delete', old.rowid, old.title, old.preview_text, old.search_content);
          INSERT INTO history_items_fts(rowid, title, preview_text, search_content)
          VALUES (new.rowid, new.title, new.preview_text, new.search_content);
        END;"
    )?;
    Ok(())
}

fn migrate_v2(tx: &rusqlite::Transaction) -> Result<(), rusqlite::Error> {
    tx.execute_batch(
        "ALTER TABLE analytics.llm_usage
             ADD COLUMN cached_input_tokens INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE analytics.llm_usage
             ADD COLUMN cache_creation_input_tokens INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE analytics.llm_usage
             ADD COLUMN reasoning_tokens INTEGER NOT NULL DEFAULT 0;",
    )
}

fn migrate_v3(tx: &rusqlite::Transaction) -> Result<(), rusqlite::Error> {
    tx.execute_batch(
        "CREATE TABLE sync_state (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            vault_id TEXT NOT NULL,
            device_id TEXT NOT NULL,
            preset TEXT NOT NULL,
            next_sequence INTEGER NOT NULL DEFAULT 1,
            previous_cipher_hash TEXT,
            operations_since_checkpoint INTEGER NOT NULL DEFAULT 0,
            bytes_since_checkpoint INTEGER NOT NULL DEFAULT 0,
            checkpoint_required INTEGER NOT NULL DEFAULT 1,
            paused INTEGER NOT NULL DEFAULT 0,
            last_checkpoint_sequence INTEGER,
            last_checkpoint_hash TEXT,
            last_checkpoint_created_at INTEGER,
            hlc_physical INTEGER NOT NULL DEFAULT 0,
            hlc_logical INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE sync_device_cursors (
            device_id TEXT PRIMARY KEY,
            sequence INTEGER NOT NULL,
            cipher_hash TEXT NOT NULL
        );

        CREATE TABLE sync_outbox (
            operation_id TEXT PRIMARY KEY,
            entity_kind TEXT NOT NULL,
            entity_id TEXT NOT NULL,
            field_name TEXT NOT NULL,
            operation_json TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX idx_sync_outbox_created_at
            ON sync_outbox(created_at, operation_id);

        CREATE TABLE sync_entity_versions (
            entity_kind TEXT NOT NULL,
            entity_id TEXT NOT NULL,
            field_name TEXT NOT NULL,
            operation_json TEXT NOT NULL,
            applied_to_domain INTEGER NOT NULL DEFAULT 1,
            PRIMARY KEY (entity_kind, entity_id, field_name)
        );

        CREATE TABLE sync_conflicts (
            conflict_id TEXT PRIMARY KEY,
            entity_kind TEXT NOT NULL,
            entity_id TEXT NOT NULL,
            field_name TEXT NOT NULL,
            conflict_json TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            resolved_at INTEGER
        );
        CREATE INDEX idx_sync_conflicts_unresolved
            ON sync_conflicts(resolved_at, created_at);
        ",
    )
}

fn migrate_v4(tx: &rusqlite::Transaction) -> Result<(), rusqlite::Error> {
    tx.execute_batch(
        "DROP INDEX IF EXISTS idx_history_items_project_id;
         DROP INDEX IF EXISTS idx_history_items_project_timestamp;

         ALTER TABLE projects RENAME TO tags;
         ALTER TABLE project_default_links RENAME TO tag_default_links;
         ALTER TABLE tag_default_links RENAME COLUMN project_id TO tag_id;

         CREATE TABLE history_item_tags (
             history_id TEXT NOT NULL REFERENCES history_items(id) ON DELETE CASCADE,
             tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
             PRIMARY KEY (history_id, tag_id)
         );
         CREATE INDEX idx_history_item_tags_tag_history
             ON history_item_tags(tag_id, history_id);
         INSERT INTO history_item_tags (history_id, tag_id)
             SELECT id, project_id FROM history_items WHERE project_id IS NOT NULL;

         ALTER TABLE history_items ADD COLUMN deleted_at INTEGER;
         ALTER TABLE history_items DROP COLUMN project_id;
         CREATE INDEX idx_history_items_deleted_timestamp
             ON history_items(deleted_at, timestamp DESC);

         ALTER TABLE automation_rules ADD COLUMN save_history INTEGER NOT NULL DEFAULT 1;
         UPDATE automation_rules SET save_history = 0 WHERE project_id = 'none';
         CREATE TABLE automation_rule_tags (
             rule_id TEXT NOT NULL REFERENCES automation_rules(id) ON DELETE CASCADE,
             tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
             PRIMARY KEY (rule_id, tag_id)
         );
         INSERT INTO automation_rule_tags (rule_id, tag_id)
             SELECT rule.id, rule.project_id
             FROM automation_rules rule
             JOIN tags tag ON tag.id = rule.project_id
             WHERE rule.project_id NOT IN ('', 'inbox', 'none');
         ALTER TABLE automation_rules DROP COLUMN project_id;

         ALTER TABLE task_ledger ADD COLUMN tag_ids TEXT NOT NULL DEFAULT '[]';
         UPDATE task_ledger
            SET tag_ids = CASE
                WHEN project_id IS NULL OR project_id = '' THEN '[]'
                ELSE json_array(project_id)
            END;
         ALTER TABLE task_ledger DROP COLUMN project_id;

         UPDATE app_settings
            SET key = 'sona-active-tag-id'
          WHERE key = 'sona-active-project-id';",
    )
}

fn migrate_v5(tx: &rusqlite::Transaction) -> Result<(), rusqlite::Error> {
    tx.execute_batch(
        "CREATE TABLE automation_profiles (
             id TEXT PRIMARY KEY,
             name TEXT NOT NULL DEFAULT '',
             translation_language TEXT NOT NULL DEFAULT 'zh',
             polish_preset_id TEXT NOT NULL DEFAULT 'general',
             summary_template_id TEXT NOT NULL DEFAULT 'general',
             created_at INTEGER NOT NULL DEFAULT 0,
             updated_at INTEGER NOT NULL DEFAULT 0
         );
         CREATE TABLE automation_profile_links (
             profile_id TEXT NOT NULL REFERENCES automation_profiles(id) ON DELETE CASCADE,
             kind TEXT NOT NULL,
             target_id TEXT NOT NULL,
             sort_order INTEGER NOT NULL DEFAULT 0,
             PRIMARY KEY (profile_id, kind, target_id)
         );
         CREATE INDEX idx_automation_profile_links_kind_target
             ON automation_profile_links(kind, target_id);

         ALTER TABLE automation_rules ADD COLUMN kind TEXT NOT NULL DEFAULT 'file';
         ALTER TABLE automation_rules ADD COLUMN priority INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE automation_rules ADD COLUMN profile_id TEXT;
         ALTER TABLE automation_rules ADD COLUMN profile_source TEXT NOT NULL DEFAULT 'tag_match';
         ALTER TABLE automation_rules ADD COLUMN action_auto_summary INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE automation_rules ADD COLUMN migration_notice TEXT;

         INSERT INTO automation_profiles (
             id, name, translation_language, polish_preset_id, summary_template_id,
             created_at, updated_at
         )
         SELECT 'migrated-tag-profile:' || id, name, translation_language,
                polish_preset_id, summary_template_id, created_at, updated_at
         FROM tags;

         INSERT INTO automation_profile_links (profile_id, kind, target_id, sort_order)
         SELECT 'migrated-tag-profile:' || tag_id, kind, target_id, sort_order
         FROM tag_default_links;

         INSERT INTO automation_rules (
             id, name, save_history, preset_id, watch_directory, recursive, enabled,
             stage_auto_polish, stage_polish_preset_id, stage_auto_translate,
             stage_translation_language, stage_export_enabled,
             export_directory, export_format, export_mode, export_prefix,
             created_at, updated_at, kind, priority, profile_id, profile_source,
             action_auto_summary
         )
         SELECT 'migrated-tag-rule:' || id, name, 1, 'custom', '', 0, 1,
                0, polish_preset_id, 0, translation_language, 0,
                '', 'txt', 'original', '', created_at, updated_at,
                'tag', sort_order, 'migrated-tag-profile:' || id, 'explicit', 0
         FROM tags;

         INSERT INTO automation_rule_tags (rule_id, tag_id)
         SELECT 'migrated-tag-rule:' || id, id FROM tags;

         UPDATE automation_rules
            SET migration_notice = CASE
                WHEN stage_auto_polish <> 0 OR stage_auto_translate <> 0
                THEN 'Legacy automatic polish/translation was disabled during migration. Configure a Tag automation to enable it.'
                ELSE NULL
            END,
                stage_auto_polish = 0,
                stage_auto_translate = 0
          WHERE kind = 'file';

         INSERT INTO app_settings (key, value)
         VALUES ('automation-migration-v5-report',
                 json_object('legacyTagRules', (SELECT COUNT(*) FROM tags),
                             'legacyFileRulesWithPostProcessing',
                             (SELECT COUNT(*) FROM automation_rules
                              WHERE kind = 'file' AND migration_notice IS NOT NULL),
                             'legacyExportPrefixesDropped',
                             (SELECT COUNT(*) FROM tags
                              WHERE TRIM(export_file_name_prefix) <> '')))
         ON CONFLICT(key) DO NOTHING;

         DROP TABLE tag_default_links;
         ALTER TABLE tags DROP COLUMN summary_template_id;
         ALTER TABLE tags DROP COLUMN translation_language;
         ALTER TABLE tags DROP COLUMN polish_preset_id;
         ALTER TABLE tags DROP COLUMN polish_scenario;
         ALTER TABLE tags DROP COLUMN polish_context;
         ALTER TABLE tags DROP COLUMN export_file_name_prefix;",
    )
}

fn migrate_v6(tx: &rusqlite::Transaction) -> Result<(), rusqlite::Error> {
    tx.execute_batch(
        "ALTER TABLE task_ledger ADD COLUMN tag_automation_rule_id TEXT;
         ALTER TABLE task_ledger ADD COLUMN automation_profile_id TEXT;
         ALTER TABLE task_ledger ADD COLUMN automation_profile_source TEXT;",
    )
}

fn migrate_v7(tx: &rusqlite::Transaction) -> Result<(), rusqlite::Error> {
    tx.execute_batch(
        "ALTER TABLE automation_processed ADD COLUMN kind TEXT NOT NULL DEFAULT 'file';
         ALTER TABLE automation_processed ADD COLUMN input_version TEXT NOT NULL DEFAULT '';
         ALTER TABLE automation_processed ADD COLUMN attempt INTEGER NOT NULL DEFAULT 1;

         UPDATE automation_processed
            SET input_version = source_fingerprint
          WHERE input_version = '' AND source_fingerprint <> '';

         CREATE UNIQUE INDEX idx_automation_processed_tag_run
             ON automation_processed(rule_id, history_id, input_version)
          WHERE kind = 'tag' AND history_id IS NOT NULL AND input_version <> '';",
    )
}

fn has_column(
    tx: &rusqlite::Transaction,
    table: &str,
    column: &str,
) -> Result<bool, rusqlite::Error> {
    let mut stmt = tx.prepare(&format!("PRAGMA table_info({table})"))?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn has_table(tx: &rusqlite::Transaction, table: &str) -> Result<bool, rusqlite::Error> {
    let count: i64 = tx.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name = ?1",
        [table],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}
fn migrate_v8(tx: &rusqlite::Transaction) -> Result<(), rusqlite::Error> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS project_pipelines (
            project_id TEXT PRIMARY KEY REFERENCES tags(id) ON DELETE CASCADE,
            pipeline_json TEXT NOT NULL DEFAULT '{}',
            updated_at INTEGER NOT NULL DEFAULT 0
        );",
    )?;

    if !has_column(tx, "history_items", "project_id")? {
        tx.execute(
            "ALTER TABLE history_items ADD COLUMN project_id TEXT REFERENCES tags(id) ON DELETE SET NULL;",
            [],
        )?;
    }

    tx.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_history_items_project_id ON history_items(project_id);
         CREATE INDEX IF NOT EXISTS idx_history_items_project_timestamp ON history_items(project_id, timestamp DESC);
         UPDATE history_items
            SET project_id = (
              SELECT hit.tag_id FROM history_item_tags hit
              JOIN tags t ON t.id = hit.tag_id
              WHERE hit.history_id = history_items.id
              ORDER BY t.sort_order, t.id LIMIT 1
            )
          WHERE project_id IS NULL AND EXISTS (SELECT 1 FROM history_item_tags hit WHERE hit.history_id = history_items.id);
         -- Legacy relationship table is retained for compatibility reads",
    )
}

fn migrate_v9(tx: &rusqlite::Transaction) -> Result<(), rusqlite::Error> {
    if !has_table(tx, "speaker_profiles")? {
        return Ok(());
    }
    if !has_column(tx, "speaker_profiles", "scope")? {
        tx.execute(
            "ALTER TABLE speaker_profiles ADD COLUMN scope TEXT NOT NULL DEFAULT 'global';",
            [],
        )?;
    }
    if !has_column(tx, "speaker_profiles", "project_ids")? {
        tx.execute(
            "ALTER TABLE speaker_profiles ADD COLUMN project_ids TEXT NOT NULL DEFAULT '[]';",
            [],
        )?;
    }
    Ok(())
}

fn migrate_v10(tx: &rusqlite::Transaction) -> Result<(), rusqlite::Error> {
    if has_table(tx, "tags")? && !has_table(tx, "projects")? {
        tx.execute("ALTER TABLE tags RENAME TO projects;", [])?;
    }
    if has_table(tx, "automation_rule_tags")? && !has_table(tx, "automation_rule_projects")? {
        tx.execute(
            "ALTER TABLE automation_rule_tags RENAME TO automation_rule_projects;",
            [],
        )?;
        if has_column(tx, "automation_rule_projects", "tag_id")?
            && !has_column(tx, "automation_rule_projects", "project_id")?
        {
            tx.execute(
                "ALTER TABLE automation_rule_projects RENAME COLUMN tag_id TO project_id;",
                [],
            )?;
        }
    }
    tx.execute_batch(
        "DROP TABLE IF EXISTS history_item_tags;
         DROP TABLE IF EXISTS tag_default_links;
         DROP INDEX IF EXISTS idx_history_item_tags_tag_history;",
    )?;
    if has_table(tx, "app_settings")? {
        tx.execute_batch(
            "UPDATE app_settings
                SET key = 'sona-active-project-id'
              WHERE key = 'sona-active-tag-id'
                AND NOT EXISTS (SELECT 1 FROM app_settings WHERE key = 'sona-active-project-id');
             DELETE FROM app_settings WHERE key = 'sona-active-tag-id';",
        )?;
    }
    tx.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_projects_sort_order ON projects(sort_order, id);
         CREATE INDEX IF NOT EXISTS idx_history_items_project_id ON history_items(project_id);
         CREATE INDEX IF NOT EXISTS idx_history_items_project_timestamp ON history_items(project_id, timestamp DESC);",
    )?;
    Ok(())
}

/// Moves legacy per-rule export settings into the owning project's pipeline.
///
/// Before v11, a save-history rule owned its export directory. Post-v11 exports
/// are resolved from `project_pipelines`, so upgrading without this backfill
/// silently stops exporting. Must run before `automation_rules` is rebuilt and
/// `stage_export_enabled` disappears.
fn backfill_automation_export_pipelines(
    tx: &rusqlite::Transaction<'_>,
) -> Result<(i64, i64), rusqlite::Error> {
    if !has_table(tx, "project_pipelines")?
        || !has_table(tx, "automation_rules")?
        || !has_table(tx, "projects")?
        || !has_column(tx, "automation_rules", "stage_export_enabled")?
        || !has_column(tx, "automation_rules", "export_directory")?
        || !has_column(tx, "automation_rules", "export_format")?
        || !has_column(tx, "automation_rules", "export_prefix")?
    {
        return Ok((0, 0));
    }

    // v9 dropped automation_rules.project_id, so legacy rules keep their
    // destination only in automation_rule_projects. Resolve the same way the
    // migrate_v11 rebuild does.
    let rule_project_expr = if has_column(tx, "automation_rules", "project_id")? {
        "COALESCE(r.project_id, '')"
    } else {
        "''"
    };
    let project_id_expr = if has_table(tx, "automation_rule_projects")? {
        format!(
            "COALESCE((SELECT arp.project_id FROM automation_rule_projects arp WHERE arp.rule_id = r.id ORDER BY arp.rowid LIMIT 1), {rule_project_expr})"
        )
    } else {
        rule_project_expr.to_string()
    };
    let save_history_expr = if has_column(tx, "automation_rules", "save_history")? {
        "r.save_history <> 0"
    } else if has_column(tx, "automation_rules", "project_id")? {
        "r.project_id <> 'none'"
    } else {
        "1"
    };
    // Tag-kind rules are deleted by this migration; they never own an export target.
    let exclude_tag_rules = if has_column(tx, "automation_rules", "kind")? {
        "AND r.kind <> 'tag'"
    } else {
        ""
    };

    let candidates: Vec<(String, String, String, String, String)> = {
        let mut stmt = tx.prepare(&format!(
            "SELECT c.id, c.project_id, c.directory, c.export_format, c.export_prefix
             FROM (
                 SELECT r.id AS id,
                        {project_id_expr} AS project_id,
                        TRIM(r.export_directory) AS directory,
                        r.export_format AS export_format,
                        r.export_prefix AS export_prefix
                 FROM automation_rules AS r
                 WHERE {save_history_expr}
                   AND r.stage_export_enabled <> 0
                   AND TRIM(r.export_directory) <> ''
                   {exclude_tag_rules}
             ) AS c
             ORDER BY c.id"
        ))?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };

    if candidates.is_empty() {
        return Ok((0, 0));
    }

    let mut backfilled = 0;
    let mut skipped = 0;
    for (rule_id, project_id, directory, format, prefix) in candidates {
        // Inbox has no `projects` row, so its export target cannot live in a pipeline.
        // Leave the rule directory in place (inert) and report it instead.
        if matches!(project_id.as_str(), "" | "inbox" | "none") {
            skipped += 1;
            continue;
        }
        let project_exists: bool = tx
            .query_row(
                "SELECT 1 FROM projects WHERE id = ?1",
                [&project_id],
                |_| Ok(true),
            )
            .optional()?
            .unwrap_or(false);
        if !project_exists {
            skipped += 1;
            continue;
        }

        if !crate::project::merge_rule_export_into_pipeline(
            tx,
            &project_id,
            &directory,
            &format,
            &prefix,
        )? {
            continue;
        }

        tx.execute(
            "UPDATE automation_rules SET export_directory = '', export_prefix = '' WHERE id = ?1",
            rusqlite::params![rule_id],
        )?;
        backfilled += 1;
    }

    Ok((backfilled, skipped))
}

fn migrate_v11(tx: &rusqlite::Transaction) -> Result<(), rusqlite::Error> {
    let (export_backfilled, export_skipped) = backfill_automation_export_pipelines(tx)?;
    let legacy_tag_rules: i64 = if has_column(tx, "automation_rules", "kind")? {
        tx.query_row(
            "SELECT COUNT(*) FROM automation_rules WHERE kind = 'tag'",
            [],
            |row| row.get(0),
        )?
    } else {
        0
    };
    let legacy_profiles: i64 = if has_table(tx, "automation_profiles")? {
        tx.query_row("SELECT COUNT(*) FROM automation_profiles", [], |row| {
            row.get(0)
        })?
    } else {
        0
    };

    tx.execute_batch(
        "DROP TABLE IF EXISTS automation_profile_links;
         DROP TABLE IF EXISTS automation_profiles;",
    )?;

    if has_table(tx, "automation_rules")? {
        if has_column(tx, "automation_rules", "kind")? {
            tx.execute("DELETE FROM automation_rules WHERE kind = 'tag'", [])?;
        }
        tx.execute_batch(
            "CREATE TABLE automation_rules_v11 (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL DEFAULT '',
                project_id TEXT NOT NULL DEFAULT '',
                save_history INTEGER NOT NULL DEFAULT 1,
                watch_directory TEXT NOT NULL DEFAULT '',
                recursive INTEGER NOT NULL DEFAULT 0,
                enabled INTEGER NOT NULL DEFAULT 0,
                stage_auto_polish INTEGER NOT NULL DEFAULT 0,
                stage_polish_preset_id TEXT NOT NULL DEFAULT 'general',
                stage_auto_translate INTEGER NOT NULL DEFAULT 0,
                stage_translation_language TEXT NOT NULL DEFAULT 'en',
                export_directory TEXT NOT NULL DEFAULT '',
                export_format TEXT NOT NULL DEFAULT 'txt',
                export_mode TEXT NOT NULL DEFAULT 'original',
                export_prefix TEXT NOT NULL DEFAULT '',
                created_at INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL DEFAULT 0
            );",
        )?;

        let save_history_expr = if has_column(tx, "automation_rules", "save_history")? {
            "r.save_history"
        } else {
            "1"
        };
        let has_rule_projects = has_table(tx, "automation_rule_projects")?;
        let has_rule_project_col = has_column(tx, "automation_rules", "project_id")?;
        let project_id_expr = if has_rule_projects && has_rule_project_col {
            format!(
                "CASE WHEN ({save_history_expr}) = 0 THEN '' ELSE COALESCE((SELECT arp.project_id FROM automation_rule_projects arp WHERE arp.rule_id = r.id ORDER BY arp.rowid LIMIT 1), COALESCE(r.project_id, '')) END"
            )
        } else if has_rule_projects {
            format!(
                "CASE WHEN ({save_history_expr}) = 0 THEN '' ELSE COALESCE((SELECT arp.project_id FROM automation_rule_projects arp WHERE arp.rule_id = r.id ORDER BY arp.rowid LIMIT 1), '') END"
            )
        } else if has_rule_project_col {
            format!(
                "CASE WHEN ({save_history_expr}) = 0 THEN '' ELSE COALESCE(r.project_id, '') END"
            )
        } else {
            "''".to_string()
        };

        let insert_sql = format!(
            "INSERT INTO automation_rules_v11 (
                id, name, project_id, save_history, watch_directory, recursive, enabled,
                stage_auto_polish, stage_polish_preset_id, stage_auto_translate,
                stage_translation_language, export_directory, export_format, export_mode,
                export_prefix, created_at, updated_at
            )
            SELECT
                r.id, r.name, {project_id_expr}, {save_history_expr}, r.watch_directory, r.recursive, r.enabled,
                r.stage_auto_polish, r.stage_polish_preset_id, r.stage_auto_translate,
                r.stage_translation_language, r.export_directory, r.export_format, r.export_mode,
                r.export_prefix, r.created_at, r.updated_at
            FROM automation_rules AS r;"
        );
        tx.execute_batch(&insert_sql)?;
        tx.execute_batch(
            "DROP TABLE automation_rules;
             ALTER TABLE automation_rules_v11 RENAME TO automation_rules;
             CREATE INDEX IF NOT EXISTS idx_automation_rules_project_id
                 ON automation_rules(project_id);",
        )?;
    }

    tx.execute("DROP TABLE IF EXISTS automation_rule_projects", [])?;

    if has_table(tx, "automation_processed")? {
        if has_column(tx, "automation_processed", "kind")? {
            tx.execute("DELETE FROM automation_processed WHERE kind = 'tag'", [])?;
        }
        tx.execute("DROP INDEX IF EXISTS idx_automation_processed_tag_run", [])?;
        if has_column(tx, "automation_processed", "kind")? {
            tx.execute("ALTER TABLE automation_processed DROP COLUMN kind", [])?;
        }
        if has_column(tx, "automation_processed", "input_version")? {
            tx.execute(
                "ALTER TABLE automation_processed DROP COLUMN input_version",
                [],
            )?;
        }
    }

    if has_table(tx, "task_ledger")? {
        for col in [
            "tag_automation_rule_id",
            "automation_profile_id",
            "automation_profile_source",
        ] {
            if has_column(tx, "task_ledger", col)? {
                tx.execute(&format!("ALTER TABLE task_ledger DROP COLUMN {col}"), [])?;
            }
        }
    }

    if has_table(tx, "app_settings")? {
        tx.execute(
            "INSERT INTO app_settings (key, value)
             VALUES ('automation-migration-v11-report',
                     json_object('legacyTagRules', ?1,
                                 'legacyProfiles', ?2,
                                 'exportBackfilled', ?3,
                                 'exportSkipped', ?4))
             ON CONFLICT(key) DO NOTHING",
            rusqlite::params![
                legacy_tag_rules,
                legacy_profiles,
                export_backfilled,
                export_skipped
            ],
        )?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;
    use serde_json::{Value, json};

    fn schema_versions(db: &Database) -> Vec<i64> {
        db.with_connection(|conn| {
            let mut stmt = conn.prepare("SELECT version FROM schema_version ORDER BY version")?;
            stmt.query_map([], |row| row.get::<_, i64>(0))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(DatabaseError::QueryError)
        })
        .unwrap()
    }

    fn table_columns(conn: &rusqlite::Connection, table: &str) -> Vec<String> {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .unwrap();
        let rows = stmt.query_map([], |row| row.get::<_, String>(1)).unwrap();
        rows.collect::<Result<Vec<_>, _>>().unwrap()
    }

    fn has_composite_primary_key(
        conn: &rusqlite::Connection,
        table: &str,
        columns: &[&str],
    ) -> bool {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .unwrap();
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(1)?, row.get::<_, i64>(5)?))
            })
            .unwrap();
        let mut keyed_columns = rows
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
            .into_iter()
            .filter(|(_, pk_order)| *pk_order > 0)
            .collect::<Vec<_>>();
        keyed_columns.sort_by_key(|(_, pk_order)| *pk_order);
        keyed_columns
            .into_iter()
            .map(|(column, _)| column)
            .collect::<Vec<_>>()
            == columns
    }

    fn foreign_key_cascades_to(
        conn: &rusqlite::Connection,
        table: &str,
        referenced_table: &str,
    ) -> bool {
        let mut stmt = conn
            .prepare(&format!("PRAGMA foreign_key_list({table})"))
            .unwrap();
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(2)?, row.get::<_, String>(6)?))
            })
            .unwrap();
        rows.collect::<Result<Vec<_>, _>>()
            .unwrap()
            .into_iter()
            .any(|(table, on_delete)| table == referenced_table && on_delete == "CASCADE")
    }

    #[test]
    fn test_migrations_are_idempotent() {
        let db = Database::open_in_memory().unwrap();
        // Migrations already ran during open_in_memory. Running again should be a no-op.
        run_migrations(&db).unwrap();

        assert_eq!(schema_versions(&db), vec![CURRENT_SCHEMA_VERSION]);
    }

    #[test]
    fn schema_v10_replaces_tags_with_projects_and_cleans_legacy_tables() {
        let db = Database::open_in_memory().unwrap();

        db.with_connection(|conn| {
            assert_eq!(
                table_columns(conn, "projects"),
                vec![
                    "id",
                    "name",
                    "description",
                    "icon",
                    "color",
                    "sort_order",
                    "created_at",
                    "updated_at",
                ]
            );
            assert!(table_columns(conn, "history_items").contains(&"deleted_at".to_string()));
            assert!(table_columns(conn, "history_items").contains(&"project_id".to_string()));

            for table in [
                "tags",
                "history_item_tags",
                "automation_rule_tags",
                "automation_rule_projects",
                "automation_profiles",
                "automation_profile_links",
            ] {
                let exists: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [table],
                    |row| row.get(0),
                )?;
                assert_eq!(exists, 0, "Table {table} should not exist in v11");
            }
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn schema_v4_migrates_v3_project_data_to_tags_and_tag_relationships() {
        let mut connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch("ATTACH DATABASE ':memory:' AS analytics; PRAGMA foreign_keys = ON;")
            .unwrap();
        let tx = connection.transaction().unwrap();
        migrate_v1(&tx).unwrap();
        migrate_v2(&tx).unwrap();
        migrate_v3(&tx).unwrap();
        tx.execute(
            "INSERT INTO projects (id, name, description, icon, color, sort_order, created_at, updated_at)
             VALUES ('project-a', 'Alpha', 'Migrated', 'folder', '#2563EB', 0, 10, 20)",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO project_default_links (project_id, kind, target_id, sort_order)
             VALUES ('project-a', 'hotword', 'hotword-a', 0)",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO history_items (id, timestamp, project_id)
             VALUES ('history-a', 10, 'project-a')",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO automation_rules (id, project_id) VALUES ('rule-a', 'project-a'), ('rule-none', 'none')",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO task_ledger (id, project_id) VALUES ('task-a', 'project-a')",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO app_settings (key, value) VALUES ('sona-active-project-id', '\"project-a\"')",
            [],
        )
        .unwrap();

        migrate_v4(&tx).unwrap();

        let tag: (String, String, String) = tx
            .query_row(
                "SELECT name, color, description FROM tags WHERE id = 'project-a'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            tag,
            (
                "Alpha".to_string(),
                "#2563EB".to_string(),
                "Migrated".to_string()
            )
        );
        assert_eq!(
            tx.query_row(
                "SELECT tag_id FROM tag_default_links WHERE target_id = 'hotword-a'",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
            "project-a"
        );
        assert_eq!(
            tx.query_row(
                "SELECT tag_id FROM history_item_tags WHERE history_id = 'history-a'",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
            "project-a"
        );
        assert!(
            tx.query_row(
                "SELECT deleted_at IS NULL FROM history_items WHERE id = 'history-a'",
                [],
                |row| row.get::<_, bool>(0),
            )
            .unwrap()
        );
        assert!(
            tx.query_row(
                "SELECT save_history FROM automation_rules WHERE id = 'rule-a'",
                [],
                |row| row.get::<_, bool>(0),
            )
            .unwrap()
        );
        assert!(
            !tx.query_row(
                "SELECT save_history FROM automation_rules WHERE id = 'rule-none'",
                [],
                |row| row.get::<_, bool>(0),
            )
            .unwrap()
        );
        assert_eq!(
            tx.query_row(
                "SELECT tag_id FROM automation_rule_tags WHERE rule_id = 'rule-a'",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
            "project-a"
        );
        assert_eq!(
            tx.query_row(
                "SELECT tag_ids FROM task_ledger WHERE id = 'task-a'",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
            "[\"project-a\"]"
        );
        assert_eq!(
            tx.query_row(
                "SELECT value FROM app_settings WHERE key = 'sona-active-tag-id'",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
            "\"project-a\""
        );
        tx.commit().unwrap();
    }

    #[test]
    fn test_future_schema_version_is_rejected() {
        let db = Database::open_in_memory().unwrap();
        let future_version = CURRENT_SCHEMA_VERSION + 1;
        db.with_connection(|conn| {
            conn.execute(
                "INSERT INTO schema_version (version) VALUES (?1)",
                [future_version],
            )?;
            Ok(())
        })
        .unwrap();

        let err = run_migrations(&db).unwrap_err();
        assert!(matches!(
            err,
            DatabaseError::UnsupportedSchemaVersion {
                found,
                current
            } if found == future_version && current == CURRENT_SCHEMA_VERSION
        ));
        assert_eq!(
            schema_versions(&db),
            vec![CURRENT_SCHEMA_VERSION, future_version]
        );
    }

    #[test]
    fn test_pre_v0_8_schema_is_rejected() {
        let db = Database::open_in_memory().unwrap();
        db.with_connection(|conn| {
            conn.execute("DELETE FROM schema_version", [])?;
            conn.execute("INSERT INTO schema_version (version) VALUES (6)", [])?;
            Ok(())
        })
        .unwrap();

        let err = run_migrations(&db).unwrap_err();
        assert!(matches!(
            err,
            DatabaseError::UnsupportedLegacySchemaVersion {
                found: 6,
                minimum: 11
            }
        ));
    }

    #[test]
    fn test_v7_and_v8_schemas_are_rejected_as_legacy() {
        let mut connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch("ATTACH DATABASE ':memory:' AS analytics; PRAGMA foreign_keys = ON;")
            .unwrap();
        let tx = connection.transaction().unwrap();
        migrate_v1(&tx).unwrap();
        migrate_v2(&tx).unwrap();
        migrate_v3(&tx).unwrap();
        migrate_v4(&tx).unwrap();
        migrate_v5(&tx).unwrap();
        migrate_v6(&tx).unwrap();
        migrate_v7(&tx).unwrap();

        tx.execute(
            "CREATE TABLE schema_version (version INTEGER PRIMARY KEY)",
            [],
        )
        .unwrap();
        tx.execute("INSERT INTO schema_version (version) VALUES (7)", [])
            .unwrap();
        tx.commit().unwrap();

        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("sona.db");
        let mut disk_conn = rusqlite::Connection::open(&db_path).unwrap();
        let backup = rusqlite::backup::Backup::new(&connection, &mut disk_conn).unwrap();
        backup
            .run_to_completion(5, std::time::Duration::from_millis(10), None)
            .unwrap();
        drop(backup);
        drop(disk_conn);

        // v7 database must be rejected because legacy upgrades are unsupported.
        let err = Database::open(temp.path()).unwrap_err();
        assert!(matches!(
            err,
            DatabaseError::UnsupportedLegacySchemaVersion {
                found: 7,
                minimum: 11
            }
        ));

        // v8 database must be auto-migrated to v10
        let tx = connection.transaction().unwrap();
        migrate_v8(&tx).unwrap();
        tx.execute("INSERT INTO schema_version (version) VALUES (8)", [])
            .unwrap();
        tx.commit().unwrap();

        let temp_v8 = tempfile::tempdir().unwrap();
        let db_path_v8 = temp_v8.path().join("sona.db");
        let mut disk_conn_v8 = rusqlite::Connection::open(&db_path_v8).unwrap();
        let backup_v8 = rusqlite::backup::Backup::new(&connection, &mut disk_conn_v8).unwrap();
        backup_v8
            .run_to_completion(5, std::time::Duration::from_millis(10), None)
            .unwrap();
        drop(backup_v8);
        drop(disk_conn_v8);

        let err = Database::open(temp_v8.path()).unwrap_err();
        assert!(matches!(
            err,
            DatabaseError::UnsupportedLegacySchemaVersion {
                found: 8,
                minimum: 11
            }
        ));
    }

    #[test]
    fn test_schema_v9_migrates_to_v10_and_renames_tags_to_projects() {
        let mut connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch("ATTACH DATABASE ':memory:' AS analytics; PRAGMA foreign_keys = ON;")
            .unwrap();
        let tx = connection.transaction().unwrap();
        migrate_v1(&tx).unwrap();
        migrate_v2(&tx).unwrap();
        migrate_v3(&tx).unwrap();
        migrate_v4(&tx).unwrap();
        migrate_v5(&tx).unwrap();
        migrate_v6(&tx).unwrap();
        migrate_v7(&tx).unwrap();
        migrate_v8(&tx).unwrap();
        migrate_v9(&tx).unwrap();

        tx.execute(
            "INSERT INTO tags (id, name, description, icon, color, sort_order, created_at, updated_at)
             VALUES ('tag-1', 'Tag One', 'desc', 'icon', '#2563EB', 10, 100, 200)",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO automation_rules (id, name) VALUES ('rule-1', 'Rule One')",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO automation_rule_tags (rule_id, tag_id) VALUES ('rule-1', 'tag-1')",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO history_items (id, timestamp, project_id) VALUES ('hist-1', 1000, 'tag-1')",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO history_item_tags (history_id, tag_id) VALUES ('hist-1', 'tag-1')",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO project_pipelines (project_id, pipeline_json, updated_at) VALUES ('tag-1', '{\"stages\":[]}', 500)",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO app_settings (key, value) VALUES ('sona-active-tag-id', '\"tag-1\"')",
            [],
        )
        .unwrap();

        migrate_v10(&tx).unwrap();

        assert!(has_table(&tx, "projects").unwrap());
        assert!(!has_table(&tx, "tags").unwrap());
        assert!(has_table(&tx, "automation_rule_projects").unwrap());
        assert!(!has_table(&tx, "automation_rule_tags").unwrap());
        assert!(!has_table(&tx, "history_item_tags").unwrap());

        let (name, sort_order): (String, i64) = tx
            .query_row(
                "SELECT name, sort_order FROM projects WHERE id = 'tag-1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(name, "Tag One");
        assert_eq!(sort_order, 10);

        let (rule_id, project_id): (String, String) = tx
            .query_row(
                "SELECT rule_id, project_id FROM automation_rule_projects WHERE rule_id = 'rule-1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(rule_id, "rule-1");
        assert_eq!(project_id, "tag-1");

        let active_project: String = tx
            .query_row(
                "SELECT value FROM app_settings WHERE key = 'sona-active-project-id'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(active_project, "\"tag-1\"");

        let legacy_key_count: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM app_settings WHERE key = 'sona-active-tag-id'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(legacy_key_count, 0);

        let pipeline_project: String = tx
            .query_row(
                "SELECT project_id FROM project_pipelines WHERE project_id = 'tag-1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(pipeline_project, "tag-1");

        let index_exists: bool = tx
            .query_row(
                "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'index' AND name = 'idx_projects_sort_order'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(index_exists);

        tx.commit().unwrap();
    }

    #[test]
    fn test_all_tables_created() {
        let db = Database::open_in_memory().unwrap();
        let expected_tables = [
            "schema_version",
            "history_items",
            "history_transcripts",
            "history_summaries",
            "transcript_snapshots",
            "projects",
            "app_settings",
            "app_config",
            "summary_templates",
            "polish_presets",
            "vocabulary_sets",
            "vocabulary_rules",
            "speaker_profiles",
            "speaker_profile_samples",
            "sync_speaker_blobs",
            "sync_speaker_file_deletions",
            "automation_processed",
            "task_ledger",
            "history_items_fts",
        ];

        db.with_connection(|conn| {
            for table in &expected_tables {
                let count: i64 =
                    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                        row.get(0)
                    })?;
                assert!(count >= 0, "Table {table} should exist");
            }
            for dead_table in [
                "tags",
                "history_item_tags",
                "automation_rule_tags",
                "automation_profiles",
                "automation_profile_links",
                "automation_rule_projects",
            ] {
                let exists: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [dead_table],
                    |row| row.get(0),
                )?;
                assert_eq!(exists, 0, "Table {dead_table} should not exist in v11");
            }
            // Verify analytics.llm_usage table exists in attached database
            let count: i64 =
                conn.query_row("SELECT COUNT(*) FROM analytics.llm_usage", [], |row| {
                    row.get(0)
                })?;
            assert_eq!(count, 0);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn test_structured_tables_do_not_keep_file_era_json_blobs() {
        let db = Database::open_in_memory().unwrap();
        db.with_connection(|conn| {
            assert_eq!(
                table_columns(conn, "projects"),
                vec![
                    "id",
                    "name",
                    "description",
                    "icon",
                    "color",
                    "sort_order",
                    "created_at",
                    "updated_at",
                ]
            );
            assert_eq!(
                table_columns(conn, "automation_rules"),
                vec![
                    "id",
                    "name",
                    "project_id",
                    "save_history",
                    "watch_directory",
                    "recursive",
                    "enabled",
                    "stage_auto_polish",
                    "stage_polish_preset_id",
                    "stage_auto_translate",
                    "stage_translation_language",
                    "export_directory",
                    "export_format",
                    "export_mode",
                    "export_prefix",
                    "created_at",
                    "updated_at",
                ]
            );
            assert_eq!(
                table_columns(conn, "automation_processed"),
                vec![
                    "id",
                    "rule_id",
                    "file_path",
                    "source_fingerprint",
                    "size",
                    "mtime_ms",
                    "status",
                    "processed_at",
                    "history_id",
                    "export_path",
                    "error_message",
                    "attempt",
                ]
            );
            assert_eq!(
                table_columns(conn, "task_ledger"),
                vec![
                    "id",
                    "kind",
                    "status",
                    "title",
                    "progress",
                    "created_at",
                    "updated_at",
                    "retryable",
                    "cancelable",
                    "recoverable",
                    "stage",
                    "history_id",
                    "file_path",
                    "automation_rule_id",
                    "source_fingerprint",
                    "error_message",
                    "template_id",
                    "target_language",
                    "version",
                    "project_id",
                ]
            );

            for (table, removed_column) in [
                ("projects", "settings"),
                ("automation_rules", "data"),
                ("automation_processed", "data"),
                ("task_ledger", "data"),
            ] {
                assert!(
                    !table_columns(conn, table)
                        .iter()
                        .any(|column| column == removed_column),
                    "{table}.{removed_column} should not remain in the baseline"
                );
            }

            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn schema_v12_keeps_only_the_first_legacy_task_project_id() {
        let db = Database::open_in_memory().unwrap();
        db.with_rw_transaction(|tx| {
            tx.execute("ALTER TABLE task_ledger DROP COLUMN project_id", [])?;
            tx.execute(
                "ALTER TABLE task_ledger ADD COLUMN tag_ids TEXT NOT NULL DEFAULT '[]'",
                [],
            )?;
            tx.execute(
                "INSERT INTO task_ledger (id, kind, status, title, tag_ids)
                 VALUES ('legacy-task', 'batchImport', 'pending', 'Legacy task', '[\"project-a\", \"project-b\"]')",
                [],
            )?;
            tx.execute("DELETE FROM schema_version", [])?;
            tx.execute("INSERT INTO schema_version (version) VALUES (11)", [])?;
            Ok(())
        })
        .unwrap();

        run_migrations(&db).unwrap();

        db.with_connection(|conn| {
            let project_id: Option<String> = conn.query_row(
                "SELECT project_id FROM task_ledger WHERE id = 'legacy-task'",
                [],
                |row| row.get(0),
            )?;
            let version: i64 = conn.query_row(
                "SELECT version FROM task_ledger WHERE id = 'legacy-task'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(project_id.as_deref(), Some("project-a"));
            assert_eq!(
                version,
                sona_core::task_ledger::types::TASK_LEDGER_VERSION as i64
            );
            assert!(
                !table_columns(conn, "task_ledger")
                    .iter()
                    .any(|column| column == "tag_ids")
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn schema_v12_migrates_legacy_tag_sync_rows() {
        let db = Database::open_in_memory().unwrap();
        db.with_rw_transaction(|tx| {
            tx.execute("ALTER TABLE task_ledger DROP COLUMN project_id", [])?;
            tx.execute(
                "ALTER TABLE task_ledger ADD COLUMN tag_ids TEXT NOT NULL DEFAULT '[]'",
                [],
            )?;
            let tag_op = serde_json::json!({
                "operationId": "op-tag",
                "sourceDeviceId": "dev-1",
                "sourceSequence": 1,
                "causalContext": { "deviceFrontiers": {} },
                "version": { "clock": { "physical_ms": 100, "logical": 0 }, "deviceId": "dev-1" },
                "entity": { "kind": "tag", "id": "proj-1" },
                "kind": { "kind": "set_field", "field": "name", "value": "Work" }
            })
            .to_string();
            let history_tag_ids_op = serde_json::json!({
                "operationId": "op-hist",
                "sourceDeviceId": "dev-1",
                "sourceSequence": 2,
                "causalContext": { "deviceFrontiers": {} },
                "version": { "clock": { "physical_ms": 101, "logical": 0 }, "deviceId": "dev-1" },
                "entity": { "kind": "history_item", "id": "hist-1" },
                "kind": { "kind": "set_field", "field": "tagIds", "value": ["proj-1"] }
            })
            .to_string();
            let rule_empty_op = serde_json::json!({
                "operationId": "op-rule-empty",
                "sourceDeviceId": "dev-1",
                "sourceSequence": 3,
                "causalContext": { "deviceFrontiers": {} },
                "version": { "clock": { "physical_ms": 102, "logical": 0 }, "deviceId": "dev-1" },
                "entity": { "kind": "automation_rule", "id": "rule-1" },
                "kind": { "kind": "set_field", "field": "tagIds", "value": ["inbox"] }
            })
            .to_string();
            tx.execute(
                "INSERT INTO sync_entity_versions (entity_kind, entity_id, field_name, operation_json)
                 VALUES ('\"tag\"', 'proj-1', 'name', ?1), ('\"history_item\"', 'hist-1', 'tagIds', ?2), ('\"automation_rule\"', 'rule-1', 'tagIds', ?3)",
                rusqlite::params![tag_op, history_tag_ids_op, rule_empty_op],
            )?;
            tx.execute(
                "INSERT INTO sync_outbox (operation_id, entity_kind, entity_id, field_name, operation_json, created_at)
                 VALUES ('op-tag', '\"tag\"', 'proj-1', 'name', ?1, 100),
                        ('op-hist', '\"history_item\"', 'hist-1', 'tagIds', ?2, 101),
                        ('op-rule-empty', '\"automation_rule\"', 'rule-1', 'tagIds', ?3, 102)",
                rusqlite::params![tag_op, history_tag_ids_op, rule_empty_op],
            )?;
            tx.execute("DELETE FROM schema_version", [])?;
            tx.execute("INSERT INTO schema_version (version) VALUES (11)", [])?;
            Ok(())
        })
        .unwrap();

        run_migrations(&db).unwrap();

        db.with_connection(|conn| {
            let (kind, op_json): (String, String) = conn.query_row(
                "SELECT entity_kind, operation_json FROM sync_entity_versions WHERE entity_id = 'proj-1' AND field_name = 'name'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            assert_eq!(kind, "\"project\"");
            let parsed: serde_json::Value = serde_json::from_str(&op_json).unwrap();
            assert_eq!(parsed["entity"]["kind"], "project");

            let hist_json: String = conn.query_row(
                "SELECT operation_json FROM sync_outbox WHERE operation_id = 'op-hist'",
                [],
                |row| row.get(0),
            )?;
            let hist_parsed: serde_json::Value = serde_json::from_str(&hist_json).unwrap();
            assert_eq!(hist_parsed["kind"]["field"], "projectId");
            assert_eq!(hist_parsed["kind"]["value"], "proj-1");

            let (rule_kind, rule_field, rule_json): (String, String, String) = conn.query_row(
                "SELECT entity_kind, field_name, operation_json FROM sync_outbox WHERE operation_id = 'op-rule-empty'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            assert_eq!(rule_kind, "\"automation_rule\"");
            assert_eq!(rule_field, "projectId");
            let rule_parsed: serde_json::Value = serde_json::from_str(&rule_json).unwrap();
            assert_eq!(rule_parsed["kind"]["field"], "projectId");
            assert_eq!(rule_parsed["kind"]["value"], "");

            let (rule_version_kind, rule_version_field): (String, String) = conn.query_row(
                "SELECT entity_kind, field_name FROM sync_entity_versions WHERE entity_id = 'rule-1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            assert_eq!(rule_version_kind, "\"automation_rule\"");
            assert_eq!(rule_version_field, "projectId");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn schema_v11_migrates_v10_automation_rules_and_drops_legacy_tables_and_columns() {
        let mut connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch("ATTACH DATABASE ':memory:' AS analytics; PRAGMA foreign_keys = ON;")
            .unwrap();
        let tx = connection.transaction().unwrap();
        migrate_v1(&tx).unwrap();
        migrate_v2(&tx).unwrap();
        migrate_v3(&tx).unwrap();
        migrate_v4(&tx).unwrap();
        migrate_v5(&tx).unwrap();
        migrate_v6(&tx).unwrap();
        migrate_v7(&tx).unwrap();
        migrate_v8(&tx).unwrap();
        migrate_v9(&tx).unwrap();
        migrate_v10(&tx).unwrap();

        tx.execute(
            "INSERT INTO projects (id, name, created_at, updated_at) VALUES ('proj-1', 'Project One', 1, 1)",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO automation_rules (
                id, name, kind, save_history, watch_directory,
                stage_export_enabled, export_directory, export_format, export_prefix
             )
             VALUES
                ('file-proj', 'File Project', 'file', 1, 'C:\\watch', 1, 'C:\\out', 'txt', ''),
                ('file-export', 'File Export', 'file', 0, 'C:\\raw', 1, 'C:\\raw', 'txt', ''),
                ('file-inbox', 'File Inbox', 'file', 1, 'C:\\inbox-watch', 1, 'C:\\inbox-out', 'txt', ''),
                ('tag-rule', 'Tag Rule', 'tag', 1, '', 0, '', 'txt', '')",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO automation_rule_projects (rule_id, project_id)
             VALUES ('file-proj', 'proj-1'), ('file-export', 'proj-1'), ('tag-rule', 'proj-1')",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO automation_processed (id, rule_id, kind, input_version, file_path)
             VALUES
                ('proc-file', 'file-proj', 'file', 'v1', 'C:\\watch\\a.wav'),
                ('proc-tag', 'tag-rule', 'tag', 'v1', '')",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO task_ledger (id, tag_automation_rule_id, automation_profile_id, automation_profile_source)
             VALUES ('task-1', 'tag-rule', 'prof-1', 'explicit')",
            [],
        )
        .unwrap();

        migrate_v11(&tx).unwrap();
        // Idempotent re-run on already migrated schema
        migrate_v11(&tx).unwrap();

        assert!(!has_table(&tx, "automation_profiles").unwrap());
        assert!(!has_table(&tx, "automation_profile_links").unwrap());
        assert!(!has_table(&tx, "automation_rule_projects").unwrap());

        let rules_count: i64 = tx
            .query_row("SELECT COUNT(*) FROM automation_rules", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rules_count, 3);

        let file_proj_pid: String = tx
            .query_row(
                "SELECT project_id FROM automation_rules WHERE id = 'file-proj'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(file_proj_pid, "proj-1");

        let file_export_pid: String = tx
            .query_row(
                "SELECT project_id FROM automation_rules WHERE id = 'file-export'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(file_export_pid, "");

        let proc_count: i64 = tx
            .query_row("SELECT COUNT(*) FROM automation_processed", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(proc_count, 1);
        assert!(!has_column(&tx, "automation_processed", "kind").unwrap());
        assert!(!has_column(&tx, "automation_processed", "input_version").unwrap());
        assert!(!has_column(&tx, "task_ledger", "tag_automation_rule_id").unwrap());
        assert!(!has_column(&tx, "task_ledger", "automation_profile_id").unwrap());
        assert!(!has_column(&tx, "task_ledger", "automation_profile_source").unwrap());

        // Legacy export settings moved into the owning project's pipeline.
        let pipeline_json: String = tx
            .query_row(
                "SELECT pipeline_json FROM project_pipelines WHERE project_id = 'proj-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let pipeline: Value = serde_json::from_str(&pipeline_json).unwrap();
        assert_eq!(pipeline["autoExport"], json!(true));
        assert_eq!(pipeline["exportDirectory"], json!("C:\\out"));
        assert_eq!(pipeline["enabled"], json!(true));

        let rule_export_directory: String = tx
            .query_row(
                "SELECT export_directory FROM automation_rules WHERE id = 'file-proj'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rule_export_directory, "");

        let report: String = tx
            .query_row(
                "SELECT value FROM app_settings WHERE key = 'automation-migration-v11-report'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let report: Value = serde_json::from_str(&report).unwrap();
        assert_eq!(report["legacyTagRules"], json!(1));
        assert_eq!(report["exportBackfilled"], json!(1));
        // `file-inbox` resolves to no project, so its destination cannot be carried
        // into a pipeline; it is reported instead of being silently dropped.
        assert_eq!(report["exportSkipped"], json!(1));

        let preserved: (
            String,
            String,
            i64,
            i64,
            i64,
            String,
            i64,
            String,
            String,
            String,
            String,
        ) = tx
            .query_row(
                "SELECT name, watch_directory, recursive, enabled, stage_auto_polish,
                        stage_polish_preset_id, stage_auto_translate, stage_translation_language,
                        export_format, export_mode, export_prefix
                   FROM automation_rules WHERE id = 'file-proj'",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                        row.get(8)?,
                        row.get(9)?,
                        row.get(10)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(
            preserved,
            (
                "File Project".to_string(),
                "C:\\watch".to_string(),
                0,
                0,
                0,
                "general".to_string(),
                0,
                "en".to_string(),
                "txt".to_string(),
                "original".to_string(),
                "".to_string(),
            )
        );

        // Column shape must match a freshly created database.
        let fresh = Database::open_in_memory().unwrap();
        let fresh_columns = fresh
            .with_connection(|conn| Ok(table_columns(conn, "automation_rules")))
            .unwrap();
        assert_eq!(table_columns(&tx, "automation_rules"), fresh_columns);

        tx.commit().unwrap();
    }

    #[test]
    fn schema_v11_export_backfill_never_reenables_a_disabled_pipeline() {
        let mut connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch("ATTACH DATABASE ':memory:' AS analytics; PRAGMA foreign_keys = ON;")
            .unwrap();
        let tx = connection.transaction().unwrap();
        migrate_v1(&tx).unwrap();
        migrate_v2(&tx).unwrap();
        migrate_v3(&tx).unwrap();
        migrate_v4(&tx).unwrap();
        migrate_v5(&tx).unwrap();
        migrate_v6(&tx).unwrap();
        migrate_v7(&tx).unwrap();
        migrate_v8(&tx).unwrap();
        migrate_v9(&tx).unwrap();
        migrate_v10(&tx).unwrap();

        tx.execute(
            "INSERT INTO projects (id, name, created_at, updated_at) VALUES ('proj-2', 'Project Two', 1, 1)",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO project_pipelines (project_id, pipeline_json, updated_at)
             VALUES ('proj-2', '{\"enabled\":false,\"autoPolish\":true}', 1)",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO automation_rules (
                id, name, kind, save_history, watch_directory,
                stage_export_enabled, export_directory, export_format, export_prefix
             )
             VALUES ('file-disabled', 'File Disabled', 'file', 1, 'C:\\watch', 1, 'C:\\out2', 'srt', 'call')",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO automation_rule_projects (rule_id, project_id)
             VALUES ('file-disabled', 'proj-2')",
            [],
        )
        .unwrap();

        migrate_v11(&tx).unwrap();

        let pipeline_json: String = tx
            .query_row(
                "SELECT pipeline_json FROM project_pipelines WHERE project_id = 'proj-2'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let pipeline: Value = serde_json::from_str(&pipeline_json).unwrap();
        assert_eq!(pipeline["enabled"], json!(false));
        assert_eq!(pipeline["autoPolish"], json!(true));
        assert_eq!(pipeline["autoExport"], json!(true));
        assert_eq!(pipeline["exportDirectory"], json!("C:\\out2"));
        assert_eq!(pipeline["exportFormat"], json!("srt"));
        assert_eq!(pipeline["exportFileNamePrefix"], json!("call"));

        let rule_export_directory: String = tx
            .query_row(
                "SELECT export_directory FROM automation_rules WHERE id = 'file-disabled'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rule_export_directory, "");

        tx.commit().unwrap();
    }

    #[test]
    fn schema_v7_backfills_file_run_input_versions() {
        let mut connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch("ATTACH DATABASE ':memory:' AS analytics; PRAGMA foreign_keys = ON;")
            .unwrap();
        let tx = connection.transaction().unwrap();
        migrate_v1(&tx).unwrap();
        migrate_v2(&tx).unwrap();
        migrate_v3(&tx).unwrap();
        migrate_v4(&tx).unwrap();
        migrate_v5(&tx).unwrap();
        migrate_v6(&tx).unwrap();
        tx.execute(
            "INSERT INTO automation_processed (id, rule_id, source_fingerprint)
             VALUES ('legacy-run', 'file-rule', 'source-v1')",
            [],
        )
        .unwrap();

        migrate_v7(&tx).unwrap();

        let migrated = tx
            .query_row(
                "SELECT kind, input_version, attempt
                   FROM automation_processed WHERE id = 'legacy-run'",
                [],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(migrated, ("file".to_string(), "source-v1".to_string(), 1));
        tx.commit().unwrap();
    }

    #[test]
    fn test_app_config_projects_startup_fields_as_columns() {
        let db = Database::open_in_memory().unwrap();
        db.with_connection(|conn| {
            assert_eq!(
                table_columns(conn, "app_config"),
                vec![
                    "id",
                    "config",
                    "config_version",
                    "updated_at",
                    "http_server_enabled",
                    "http_server_host",
                    "http_server_port",
                    "http_server_api_key",
                    "http_server_max_concurrent",
                    "http_server_max_queue_size",
                    "http_server_max_upload_size_mb",
                    "http_server_job_ttl_minutes",
                    "http_server_max_streaming",
                    "http_server_ip_whitelist",
                    "gpu_acceleration",
                ]
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn test_app_config_library_tables_have_structured_shape() {
        let db = Database::open_in_memory().unwrap();
        db.with_connection(|conn| {
            assert_eq!(
                table_columns(conn, "summary_templates"),
                vec![
                    "id",
                    "name",
                    "instructions",
                    "sort_order",
                    "created_at",
                    "updated_at",
                ]
            );
            assert_eq!(
                table_columns(conn, "polish_presets"),
                vec![
                    "id",
                    "name",
                    "context",
                    "sort_order",
                    "created_at",
                    "updated_at",
                ]
            );
            assert_eq!(
                table_columns(conn, "vocabulary_sets"),
                vec![
                    "id",
                    "kind",
                    "name",
                    "enabled",
                    "ignore_case",
                    "keywords",
                    "sort_order",
                    "created_at",
                    "updated_at",
                ]
            );
            assert_eq!(
                table_columns(conn, "vocabulary_rules"),
                vec![
                    "id",
                    "set_kind",
                    "set_id",
                    "from_text",
                    "to_text",
                    "text",
                    "sort_order",
                ]
            );
            assert_eq!(
                table_columns(conn, "speaker_profiles"),
                vec![
                    "id",
                    "name",
                    "enabled",
                    "sort_order",
                    "created_at",
                    "updated_at",
                    "scope",
                    "project_ids",
                ]
            );
            assert_eq!(
                table_columns(conn, "speaker_profile_samples"),
                vec![
                    "id",
                    "profile_id",
                    "file_path",
                    "source_name",
                    "duration_seconds",
                    "sort_order",
                    "content_hash",
                    "byte_size",
                ]
            );

            assert!(has_composite_primary_key(
                conn,
                "vocabulary_sets",
                &["kind", "id"]
            ));
            assert!(has_composite_primary_key(
                conn,
                "vocabulary_rules",
                &["set_kind", "set_id", "id"]
            ));
            assert!(has_composite_primary_key(
                conn,
                "speaker_profile_samples",
                &["profile_id", "id"]
            ));

            assert!(foreign_key_cascades_to(
                conn,
                "vocabulary_rules",
                "vocabulary_sets"
            ));
            assert!(foreign_key_cascades_to(
                conn,
                "speaker_profile_samples",
                "speaker_profiles"
            ));

            let invalid_kind = conn.execute(
                "INSERT INTO vocabulary_sets (kind, id) VALUES ('invalid', 'bad')",
                [],
            );
            assert!(invalid_kind.is_err());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn test_trigram_support() {
        let db = Database::open_in_memory().unwrap();
        db.with_connection(|conn| {
            conn.execute_batch(
                "CREATE VIRTUAL TABLE test_fts USING fts5(content, tokenize='trigram');
                 INSERT INTO test_fts(content) VALUES ('中华人民共和国');
                 INSERT INTO test_fts(content) VALUES ('Hello World');",
            )?;
            let mut stmt =
                conn.prepare_cached("SELECT content FROM test_fts WHERE test_fts MATCH ?1")?;
            {
                let mut rows = stmt.query(["华人民"])?;
                assert!(rows.next()?.is_some());
            }
            {
                let mut rows2 = stmt.query(["hello"])?;
                assert!(rows2.next()?.is_some());
            }
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn test_fts5_triggers_sync_with_history_items() {
        let db = Database::open_in_memory().unwrap();
        db.with_connection(|conn| {
            // Verify trigger definition to prevent write amplification
            let trigger_sql: String = conn.query_row(
                "SELECT sql FROM sqlite_master WHERE type='trigger' AND name='tbl_history_items_au'",
                [],
                |row| row.get(0),
            )?;
            assert!(
                trigger_sql.contains("AFTER UPDATE OF title, preview_text, search_content ON history_items"),
                "Trigger tbl_history_items_au must restrict updates to title, preview_text, and search_content to prevent write amplification"
            );

            // 1. Test INSERT sync trigger
            conn.execute(
                "INSERT INTO history_items (id, timestamp, title, preview_text, search_content)
                 VALUES ('test-1', 12345, 'Testing Title One', 'Testing Preview One', 'Testing Search Content One')",
                [],
            )?;

            let count_fts: i64 = conn.query_row(
                "SELECT COUNT(*) FROM history_items_fts WHERE title MATCH 'Title'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(count_fts, 1);

            // 2. Test UPDATE sync trigger with non-FTS field (duration)
            conn.execute(
                "UPDATE history_items SET duration = 45.0 WHERE id = 'test-1'",
                [],
            )?;

            // Verify search still works and content is intact
            let count_fts_after_duration: i64 = conn.query_row(
                "SELECT COUNT(*) FROM history_items_fts WHERE title MATCH 'Title'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(count_fts_after_duration, 1);

            // 3. Test UPDATE sync trigger with FTS field (title)
            conn.execute(
                "UPDATE history_items SET title = 'Updated Title One' WHERE id = 'test-1'",
                [],
            )?;

            let count_fts_updated: i64 = conn.query_row(
                "SELECT COUNT(*) FROM history_items_fts WHERE title MATCH 'Updated'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(count_fts_updated, 1);

            // 4. Test DELETE sync trigger
            conn.execute(
                "DELETE FROM history_items WHERE id = 'test-1'",
                [],
            )?;

            let count_fts_deleted: i64 = conn.query_row(
                "SELECT COUNT(*) FROM history_items_fts",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(count_fts_deleted, 0);

            Ok(())
        }).unwrap();
    }

    #[test]
    fn pending_replay_uses_sparse_index_on_fresh_and_existing_databases() {
        let db = Database::open_in_memory().unwrap();
        let check = || {
            db.with_connection(|conn| {
                let plan: String = conn.query_row(
                    "EXPLAIN QUERY PLAN SELECT entity_id, field_name, operation_json
                 FROM sync_entity_versions WHERE entity_kind = ?1 AND applied_to_domain = 0",
                    ["kind"],
                    |row| row.get(3),
                )?;
                assert!(plan.contains("idx_sync_pending_versions"), "{plan}");
                Ok(())
            })
            .unwrap()
        };
        check();
        db.with_rw_transaction(|tx| {
            tx.execute_batch("DROP INDEX idx_sync_pending_versions;
                INSERT INTO sync_entity_versions (entity_kind,entity_id,field_name,operation_json,applied_to_domain)
                VALUES ('kind','one','text','{}',1), ('kind','two','text','{}',0);")?;
            Ok(())
        }).unwrap();
        run_migrations(&db).unwrap();
        check();
        db.with_connection(|conn| {
            let pending: String = conn.query_row(
                "SELECT entity_id FROM sync_entity_versions WHERE entity_kind = ?1 AND applied_to_domain = 0",
                ["kind"], |row| row.get(0))?;
            assert_eq!(pending, "two");
            Ok(())
        }).unwrap();
    }

    #[test]
    fn outbox_compaction_uses_entity_index_on_fresh_and_existing_databases() {
        let db = Database::open_in_memory().unwrap();
        let plan = || {
            db.with_connection(|conn| {
                Ok(conn.query_row(
                    "EXPLAIN QUERY PLAN DELETE FROM sync_outbox
                     WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name IN (?3, ?4)",
                    ["kind", "id", "text", "__entity__"],
                    |row| row.get::<_, String>(3),
                )?)
            })
            .unwrap()
        };
        assert!(plan().contains("idx_sync_outbox_entity_field"));
        db.with_rw_transaction(|tx| {
            tx.execute_batch("DROP INDEX idx_sync_outbox_entity_field;
                INSERT INTO sync_outbox (operation_id,entity_kind,entity_id,field_name,operation_json,created_at)
                VALUES ('one','kind','id','text','{}',1), ('two','kind','id','text','{}',2);")?;
            Ok(())
        }).unwrap();
        let before = plan();
        assert!(before.contains("SCAN sync_outbox"), "{before}");
        run_migrations(&db).unwrap();
        run_migrations(&db).unwrap();
        let after = plan();
        println!("outbox compaction: {before} -> {after}");
        assert!(after.contains("idx_sync_outbox_entity_field"), "{after}");
        assert_eq!(schema_versions(&db), [CURRENT_SCHEMA_VERSION]);
        db.with_connection(|conn| {
            let count: i64 =
                conn.query_row("SELECT count(*) FROM sync_outbox", [], |row| row.get(0))?;
            assert_eq!(count, 2);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn test_project_indexes_exist() {
        let db = Database::open_in_memory().unwrap();
        db.with_connection(|conn| {
            for index_name in [
                "idx_projects_sort_order",
                "idx_history_items_project_id",
                "idx_history_items_project_timestamp",
            ] {
                let exists: bool = conn.query_row(
                    "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'index' AND name = ?1",
                    [index_name],
                    |row| row.get(0),
                )?;
                assert!(exists, "Index {index_name} must exist");
            }

            let legacy_exists: bool = conn.query_row(
                "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'index' AND name = 'idx_history_item_tags_tag_history'",
                [],
                |row| row.get(0),
            )?;
            assert!(!legacy_exists, "idx_history_item_tags_tag_history should be dropped");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn test_history_items_audio_status_column_defaults_available() {
        let db = Database::open_in_memory().unwrap();
        db.with_connection(|conn| {
            let mut stmt = conn.prepare("PRAGMA table_info(history_items)")?;
            let columns = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, Option<String>>(4)?,
                ))
            })?;

            let mut found = None;
            for column in columns {
                let column = column?;
                if column.0 == "audio_status" {
                    found = Some(column);
                    break;
                }
            }

            assert_eq!(
                found,
                Some((
                    "audio_status".to_string(),
                    "TEXT".to_string(),
                    1,
                    Some("'available'".to_string()),
                ))
            );

            conn.execute(
                "INSERT INTO history_items (id, timestamp) VALUES ('audio-status-default', 1)",
                [],
            )?;
            let status: String = conn.query_row(
                "SELECT audio_status FROM history_items WHERE id = 'audio-status-default'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(status, "available");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn schema_v18_splits_app_config_strips_secrets_and_cleans_retired_sync_rows() {
        let mut connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch("ATTACH DATABASE ':memory:' AS analytics; PRAGMA foreign_keys = ON;")
            .unwrap();
        let tx = connection.transaction().unwrap();
        migrate_v1(&tx).unwrap();
        migrate_v2(&tx).unwrap();
        migrate_v3(&tx).unwrap();
        migrate_v4(&tx).unwrap();
        migrate_v5(&tx).unwrap();
        migrate_v6(&tx).unwrap();
        migrate_v7(&tx).unwrap();
        migrate_v8(&tx).unwrap();
        migrate_v9(&tx).unwrap();
        migrate_v10(&tx).unwrap();
        migrate_v11(&tx).unwrap();
        migrate_v12(&tx).unwrap();
        migrate_v13(&tx).unwrap();
        migrate_v14(&tx).unwrap();
        migrate_v15(&tx).unwrap();
        migrate_v16(&tx).unwrap();
        migrate_v17(&tx).unwrap();

        let legacy_app_config = json!({
            "configVersion": 10,
            "theme": "dark",
            "language": "en",
            "translationLanguage": "ja",
            "polishKeywords": "audio,meeting",
            "httpServerEnabled": true,
            "httpServerApiKey": "sk-http-secret",
            "llmSettings": {
                "activeProvider": "openai",
                "providers": {
                    "openai": {
                        "apiHost": "https://api.openai.com/v1",
                        "apiKey": "sk-openai-secret"
                    }
                },
                "selections": {
                    "summary": { "provider": "openai" }
                }
            },
            "asr": {
                "selections": {
                    "batch": { "engine": "local", "mode": "batch", "modelPath": "C:\\models\\sherpa" }
                },
                "providers": {
                    "online": {
                        "deepgram": { "apiKey": "sk-asr-secret", "model": "nova-2" }
                    }
                }
            },
            "mediaServers": [
                {
                    "id": "srv-1",
                    "name": "Home",
                    "serverType": "emby",
                    "serverUrl": "https://emby.local",
                    "apiKey": "sk-emby-secret"
                }
            ]
        });

        tx.execute(
            "INSERT INTO app_config (id, config, config_version, updated_at, http_server_enabled, http_server_api_key)
             VALUES (1, ?1, 10, 4242, 1, 'sk-http-secret')",
            [legacy_app_config.to_string()],
        )
        .unwrap();

        tx.execute(
            "INSERT INTO sync_outbox (operation_id, entity_kind, entity_id, field_name, operation_json, created_at)
             VALUES
                ('op-retired', '\"setting\"', 'app-config::language', 'value', '{}', 100),
                ('op-active', '\"setting\"', 'app-config::polishKeywords', 'value', '{}', 101)",
            [],
        )
        .unwrap();

        tx.execute(
            "INSERT INTO sync_conflicts (conflict_id, entity_kind, entity_id, field_name, conflict_json, created_at, resolved_at)
             VALUES ('c-retired', '\"setting\"', 'app-config::asr.selections', 'value', '{}', 100, NULL)",
            [],
        )
        .unwrap();

        tx.execute(
            "INSERT INTO sync_entity_versions (entity_kind, entity_id, field_name, operation_json, applied_to_domain, published)
             VALUES
                ('\"setting\"', 'app-config::language', 'value', '{}', 1, 0),
                ('\"setting\"', 'app-config::polishKeywords', 'value', '{}', 1, 1)",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO sync_delete_snapshots (entity_kind, entity_id, snapshot_json, created_at)
             VALUES ('\"setting\"', 'app-config::language', '{}', 100)",
            [],
        )
        .unwrap();

        migrate_v18(&tx).unwrap();
        // Verify idempotency when run a second time on already-migrated DB.
        migrate_v18(&tx).unwrap();

        let (portable_json, portable_updated): (String, i64) = tx
            .query_row(
                "SELECT payload_json, updated_at FROM config_portable WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(portable_updated, 4242);
        for secret in [
            "sk-http-secret",
            "sk-openai-secret",
            "sk-asr-secret",
            "sk-emby-secret",
            "apiKey",
        ] {
            assert!(
                !portable_json.contains(secret),
                "config_portable leaked {secret}"
            );
        }
        let portable: sona_core::config::PortableConfig =
            serde_json::from_str(&portable_json).unwrap();
        assert_eq!(portable.text_processing.polish_keywords, "audio,meeting");
        assert_eq!(portable.media_servers.servers.len(), 1);

        let (device_json, http_enabled): (String, i64) = tx
            .query_row(
                "SELECT payload_json, http_server_enabled FROM config_device WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(http_enabled, 1);
        assert!(!device_json.contains("sk-"));
        let device: sona_core::config::DeviceConfig = serde_json::from_str(&device_json).unwrap();
        assert_eq!(device.general.theme, sona_core::config::AppTheme::Dark);
        assert_eq!(device.transcription.language, "en");
        assert_eq!(device.transcription.translation_language, "ja");
        assert_eq!(
            device.engine_selections.llm_active_provider.as_deref(),
            Some("openai")
        );
        assert_eq!(
            device.engine_selections.asr.batch.model_path,
            "C:\\models\\sherpa"
        );

        let remaining_outbox: Vec<String> = {
            let mut stmt = tx
                .prepare("SELECT operation_id FROM sync_outbox ORDER BY operation_id")
                .unwrap();
            stmt.query_map([], |row| row.get(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        assert_eq!(remaining_outbox, vec!["op-active"]);

        let conflict_resolved_at: Option<i64> = tx
            .query_row(
                "SELECT resolved_at FROM sync_conflicts WHERE conflict_id = 'c-retired'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(conflict_resolved_at, Some(0));

        let retired_versions_left: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM sync_entity_versions WHERE entity_id = 'app-config::language'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(retired_versions_left, 0);

        let retired_snapshots_left: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM sync_delete_snapshots WHERE entity_id = 'app-config::language'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(retired_snapshots_left, 0);

        let active_versions_left: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM sync_entity_versions WHERE entity_id = 'app-config::polishKeywords'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(active_versions_left, 1);

        tx.commit().unwrap();
    }

    #[test]
    fn schema_v18_tolerates_unparsable_legacy_app_config() {
        let mut connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch("ATTACH DATABASE ':memory:' AS analytics; PRAGMA foreign_keys = ON;")
            .unwrap();
        let tx = connection.transaction().unwrap();
        migrate_v1(&tx).unwrap();
        migrate_v2(&tx).unwrap();
        migrate_v3(&tx).unwrap();
        migrate_v4(&tx).unwrap();
        migrate_v5(&tx).unwrap();
        migrate_v6(&tx).unwrap();
        migrate_v7(&tx).unwrap();
        migrate_v8(&tx).unwrap();
        migrate_v9(&tx).unwrap();
        migrate_v10(&tx).unwrap();
        migrate_v11(&tx).unwrap();
        migrate_v12(&tx).unwrap();
        migrate_v13(&tx).unwrap();
        migrate_v14(&tx).unwrap();
        migrate_v15(&tx).unwrap();
        migrate_v16(&tx).unwrap();
        migrate_v17(&tx).unwrap();
        bootstrap_schema_version(&tx).unwrap();
        tx.execute("INSERT INTO schema_version (version) VALUES (17)", [])
            .unwrap();

        tx.execute(
            "INSERT INTO app_config (id, config, config_version, updated_at, http_server_enabled, http_server_api_key)
             VALUES (1, '{', 10, 4242, 0, '')",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO sync_outbox (operation_id, entity_kind, entity_id, field_name, operation_json, created_at)
             VALUES ('op-retired', '\"setting\"', 'app-config::language', 'value', '{}', 100)",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO sync_entity_versions (entity_kind, entity_id, field_name, operation_json, applied_to_domain, published)
             VALUES ('\"setting\"', 'app-config::language', 'value', '{}', 1, 0)",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO sync_delete_snapshots (entity_kind, entity_id, snapshot_json, created_at)
             VALUES ('\"setting\"', 'app-config::language', '{}', 100)",
            [],
        )
        .unwrap();
        tx.commit().unwrap();

        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("sona.db");
        let mut disk_conn = rusqlite::Connection::open(&db_path).unwrap();
        let backup = rusqlite::backup::Backup::new(&connection, &mut disk_conn).unwrap();
        backup
            .run_to_completion(5, std::time::Duration::from_millis(10), None)
            .unwrap();
        drop(backup);
        drop(disk_conn);

        let db = Database::open(temp.path())
            .expect("v18 migration must tolerate an unparsable legacy app_config row");
        db.with_connection(|conn| {
            let portable_rows: i64 = conn
                .query_row("SELECT COUNT(*) FROM config_portable", [], |row| row.get(0))
                .map_err(DatabaseError::QueryError)?;
            let device_rows: i64 = conn
                .query_row("SELECT COUNT(*) FROM config_device", [], |row| row.get(0))
                .map_err(DatabaseError::QueryError)?;
            let retired_outbox: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sync_outbox WHERE entity_id = 'app-config::language'",
                    [],
                    |row| row.get(0),
                )
                .map_err(DatabaseError::QueryError)?;
            let retired_versions: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sync_entity_versions WHERE entity_id = 'app-config::language'",
                    [],
                    |row| row.get(0),
                )
                .map_err(DatabaseError::QueryError)?;
            let retired_snapshots: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sync_delete_snapshots WHERE entity_id = 'app-config::language'",
                    [],
                    |row| row.get(0),
                )
                .map_err(DatabaseError::QueryError)?;
            assert_eq!(portable_rows, 0);
            assert_eq!(device_rows, 0);
            assert_eq!(retired_outbox, 0);
            assert_eq!(retired_versions, 0);
            assert_eq!(retired_snapshots, 0);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn schema_v18_unwraps_wrapped_legacy_config_and_backfills_vocabulary_sets() {
        let mut connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch("ATTACH DATABASE ':memory:' AS analytics; PRAGMA foreign_keys = ON;")
            .unwrap();
        let tx = connection.transaction().unwrap();
        migrate_v1(&tx).unwrap();
        migrate_v2(&tx).unwrap();
        migrate_v3(&tx).unwrap();
        migrate_v4(&tx).unwrap();
        migrate_v5(&tx).unwrap();
        migrate_v6(&tx).unwrap();
        migrate_v7(&tx).unwrap();
        migrate_v8(&tx).unwrap();
        migrate_v9(&tx).unwrap();
        migrate_v10(&tx).unwrap();
        migrate_v11(&tx).unwrap();
        migrate_v12(&tx).unwrap();
        migrate_v13(&tx).unwrap();
        migrate_v14(&tx).unwrap();
        migrate_v15(&tx).unwrap();
        migrate_v16(&tx).unwrap();
        migrate_v17(&tx).unwrap();
        bootstrap_schema_version(&tx).unwrap();
        tx.execute("INSERT INTO schema_version (version) VALUES (17)", [])
            .unwrap();

        let wrapped_legacy = json!({
            "configVersion": 1,
            "config": {
                "configVersion": 1,
                "hotwords": ["TermAlpha"],
                "summaryEnabled": false,
                "textReplacements": [{ "from": "teh", "to": "the", "enabled": true }]
            }
        });
        tx.execute(
            "INSERT INTO app_config (id, config, config_version, updated_at, http_server_enabled, http_server_api_key)
             VALUES (1, ?1, 1, 5000, 0, '')",
            [wrapped_legacy.to_string()],
        )
        .unwrap();
        tx.commit().unwrap();

        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("sona.db");
        let mut disk_conn = rusqlite::Connection::open(&db_path).unwrap();
        let backup = rusqlite::backup::Backup::new(&connection, &mut disk_conn).unwrap();
        backup
            .run_to_completion(5, std::time::Duration::from_millis(10), None)
            .unwrap();
        drop(backup);
        drop(disk_conn);

        let db = Database::open(temp.path()).unwrap();
        db.with_connection(|conn| {
            let portable_json: String = conn
                .query_row(
                    "SELECT payload_json FROM config_portable WHERE id = 1",
                    [],
                    |r| r.get(0),
                )
                .map_err(DatabaseError::QueryError)?;
            let portable: serde_json::Value = serde_json::from_str(&portable_json).unwrap();
            assert_eq!(portable["textProcessing"]["summaryEnabled"], false);
            let set_count: i64 = conn
                .query_row("SELECT COUNT(*) FROM vocabulary_sets", [], |r| r.get(0))
                .map_err(DatabaseError::QueryError)?;
            assert!(set_count >= 1);
            let rule_count: i64 = conn
                .query_row("SELECT COUNT(*) FROM vocabulary_rules", [], |r| r.get(0))
                .map_err(DatabaseError::QueryError)?;
            assert!(rule_count >= 2);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn schema_v21_upgrades_from_v20_adds_project_id_and_is_idempotent() {
        let mut connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch("ATTACH DATABASE ':memory:' AS analytics; PRAGMA foreign_keys = ON;")
            .unwrap();
        let tx = connection.transaction().unwrap();
        migrate_v1(&tx).unwrap();
        migrate_v2(&tx).unwrap();
        migrate_v3(&tx).unwrap();
        migrate_v4(&tx).unwrap();
        migrate_v5(&tx).unwrap();
        migrate_v6(&tx).unwrap();
        migrate_v7(&tx).unwrap();
        migrate_v8(&tx).unwrap();
        migrate_v9(&tx).unwrap();
        migrate_v10(&tx).unwrap();
        migrate_v11(&tx).unwrap();
        migrate_v12(&tx).unwrap();
        migrate_v13(&tx).unwrap();
        migrate_v14(&tx).unwrap();
        migrate_v15(&tx).unwrap();
        migrate_v16(&tx).unwrap();
        migrate_v17(&tx).unwrap();
        migrate_v18(&tx).unwrap();
        migrate_v19(&tx).unwrap();
        migrate_v20(&tx).unwrap();
        bootstrap_schema_version(&tx).unwrap();
        tx.execute("INSERT INTO schema_version (version) VALUES (20)", [])
            .unwrap();
        tx.execute(
            "INSERT INTO analytics.llm_usage (occurred_at, provider, category, prompt_tokens, completion_tokens, total_tokens)
             VALUES ('2026-07-01T10:00:00Z', 'open_ai', 'summary', 10, 5, 15)",
            [],
        )
        .unwrap();

        migrate_v21(&tx).unwrap();
        // Seed non-canonical rows (including tabs/newlines) after column creation and re-running must normalize them and stay idempotent.
        tx.execute(
            "INSERT INTO analytics.llm_usage (occurred_at, provider, category, prompt_tokens, completion_tokens, total_tokens, project_id)
             VALUES
               ('2026-07-02T10:00:00Z', 'open_ai', 'summary', 1, 1, 2, ''),
               ('2026-07-03T10:00:00Z', 'open_ai', 'summary', 1, 1, 2, '   '),
               ('2026-07-04T10:00:00Z', 'open_ai', 'summary', 1, 1, 2, char(9) || 'proj-a' || char(10))",
            [],
        )
        .unwrap();
        migrate_v21(&tx).unwrap();

        let normalized_ids: Vec<Option<String>> = {
            let mut stmt = tx
                .prepare("SELECT project_id FROM analytics.llm_usage ORDER BY occurred_at")
                .unwrap();
            stmt.query_map([], |row| row.get(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        assert_eq!(
            normalized_ids,
            vec![None, None, None, Some("proj-a".to_string())]
        );

        let has_index: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM analytics.sqlite_master WHERE type = 'index' AND name = 'idx_llm_usage_project_id'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(has_index, 1);
        tx.commit().unwrap();

        // Missing analytics.llm_usage table must succeed as a no-op.
        let mut empty_analytics = rusqlite::Connection::open_in_memory().unwrap();
        empty_analytics
            .execute_batch("ATTACH DATABASE ':memory:' AS analytics;")
            .unwrap();
        let tx = empty_analytics.transaction().unwrap();
        migrate_v21(&tx).unwrap();
        tx.commit().unwrap();
    }
}
