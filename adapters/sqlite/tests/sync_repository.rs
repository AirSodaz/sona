use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::json;
use sona_core::automation::repository::{
    AutomationRuleRecord, AutomationRuleRecordExportConfig, AutomationRuleRecordStageConfig,
    AutomationStore,
};
use sona_core::backup::LegacyBackupProjectRecord;
use sona_core::history::HistoryIdGenerator;
use sona_core::history::mutation_repository::{
    HistoryMutationRepository, HistoryUpdateTranscriptRequest,
};
use sona_core::ports::time::ClockPort;
use sona_core::project::ProjectCreateInput;
use sona_core::project::ports::{ProjectIdGenerator, ProjectRepository};
use sona_core::sync::{
    HybridLogicalClock, SyncCausalContext, SyncConflictResolution, SyncCredentialScopes,
    SyncEntityKey, SyncEntityKind, SyncLocalRepository, SyncOperation, SyncOperationKind,
    SyncPresetV1, SyncPublishedSegment, SyncRemoteSegment, SyncRepositoryFactory, SyncScopeConfig,
    SyncVersion,
};
use sona_sqlite::{
    Database, DatabaseError, SqliteAppConfigAdapter, SqliteAutomationRepository,
    SqliteHistoryStore, SqliteProjectAdapter, SqliteSyncRepository as RealSqliteSyncRepository,
    SqliteSyncRepositoryFactory, record_sync_operation_in_transaction,
};

struct FixedClock;

impl ClockPort for FixedClock {
    fn now_ms(&self) -> Result<u64, sona_core::ports::time::ClockError> {
        Ok(5_000)
    }
}

struct FixedProjectId(String);

impl ProjectIdGenerator for FixedProjectId {
    fn generate_id(&self) -> String {
        self.0.clone()
    }
}

fn seed_project(
    database: Arc<Database>,
    project: &LegacyBackupProjectRecord,
) -> SqliteProjectAdapter {
    let adapter = SqliteProjectAdapter::new(
        database,
        Arc::new(FixedProjectId(project.id.clone())),
        Arc::new(FixedClock),
    );
    adapter
        .create_project(ProjectCreateInput {
            name: project.name.clone(),
            description: Some(project.description.clone()),
            icon: Some(project.icon.clone()),
            color: Some(project.color.clone()),
            pipeline: None,
        })
        .unwrap();
    adapter
}

struct SqliteSyncRepository;

impl SqliteSyncRepository {
    fn initialize(
        database: Arc<Database>,
        vault_id: &str,
        device_id: &str,
        preset: SyncPresetV1,
    ) -> Result<RealSqliteSyncRepository, sona_core::sync::SyncError> {
        RealSqliteSyncRepository::initialize(
            database,
            Arc::new(FixedClock),
            vault_id,
            device_id,
            preset,
        )
    }

    fn preview_join(
        database: Arc<Database>,
        vault_id: &str,
        preview_device_id: &str,
        preset: SyncPresetV1,
        remote_segments: &[SyncRemoteSegment],
    ) -> Result<sona_core::sync::SyncJoinPreview, sona_core::sync::SyncError> {
        RealSqliteSyncRepository::preview_join(
            database,
            Arc::new(FixedClock),
            vault_id,
            preview_device_id,
            preset,
            remote_segments,
        )
    }
}

fn operation(id: &str, device_id: &str, value: &str) -> SyncOperation {
    SyncOperation {
        operation_id: id.to_string(),
        source_device_id: device_id.to_string(),
        source_sequence: 0,
        causal_context: SyncCausalContext {
            observed_sequences: BTreeMap::new(),
        },
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 100,
                logical: 0,
            },
            device_id: device_id.to_string(),
            operation_id: id.to_string(),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::Project,
            id: "project-1".to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: "name".to_string(),
            value: json!(value),
        },
    }
}

fn field_operation(
    id: &str,
    device_id: &str,
    sequence: u64,
    kind: SyncEntityKind,
    entity_id: &str,
    field: &str,
    value: serde_json::Value,
) -> SyncOperation {
    SyncOperation {
        operation_id: id.to_string(),
        source_device_id: device_id.to_string(),
        source_sequence: sequence,
        causal_context: SyncCausalContext::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 200,
                logical: 0,
            },
            device_id: device_id.to_string(),
            operation_id: id.to_string(),
        },
        entity: SyncEntityKey {
            kind,
            id: entity_id.to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: field.to_string(),
            value,
        },
    }
}

fn delete_operation(
    id: &str,
    device_id: &str,
    sequence: u64,
    kind: SyncEntityKind,
    entity_id: &str,
) -> SyncOperation {
    SyncOperation {
        operation_id: id.to_string(),
        source_device_id: device_id.to_string(),
        source_sequence: sequence,
        causal_context: SyncCausalContext::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 300,
                logical: 0,
            },
            device_id: device_id.to_string(),
            operation_id: id.to_string(),
        },
        entity: SyncEntityKey {
            kind,
            id: entity_id.to_string(),
        },
        kind: SyncOperationKind::DeleteEntity,
    }
}

fn general_settings_with_asr_credentials_scope() -> SyncScopeConfig {
    SyncScopeConfig {
        ai_and_asr_configs: false,
        credentials: SyncCredentialScopes {
            llm_providers: false,
            asr_providers: true,
            media_servers: false,
            http_api_server: false,
        },
        ..SyncScopeConfig::from_preset(SyncPresetV1::Full)
    }
}

#[test]
fn schema_v3_creates_all_sync_tables() {
    let db = Database::open_in_memory().unwrap();

    let tables = db
        .with_connection(|connection| {
            let mut statement = connection.prepare(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE 'sync_%' ORDER BY name",
            )?;
            statement
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(DatabaseError::QueryError)
        })
        .unwrap();

    assert_eq!(
        tables,
        vec![
            "sync_conflicts",
            "sync_delete_snapshots",
            "sync_device_cursors",
            "sync_entity_versions",
            "sync_outbox",
            "sync_speaker_blobs",
            "sync_speaker_file_deletions",
            "sync_state",
        ]
    );
}

#[test]
fn local_operation_and_outbox_publish_are_atomic() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let repository = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    let mut pending = operation("op-a", "device-a", "local");
    pending.entity.kind = SyncEntityKind::Project;

    repository.record_local_operation(&pending).unwrap();
    assert_eq!(
        repository
            .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
            .unwrap(),
        vec![pending.clone()]
    );

    repository
        .mark_segment_published(&SyncPublishedSegment {
            sequence: 1,
            cipher_hash: "hash-a".to_string(),
            operations: vec![SyncOperation {
                source_sequence: 1,
                ..pending.clone()
            }],
            encrypted_bytes: 512,
        })
        .unwrap();

    assert!(
        repository
            .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
            .unwrap()
            .is_empty()
    );
    let state = repository.load_runtime_state().unwrap();
    assert_eq!(state.next_sequence, 2);
    assert_eq!(state.previous_cipher_hash.as_deref(), Some("hash-a"));
    assert_eq!(state.operations_since_checkpoint, 1);
    assert_eq!(state.bytes_since_checkpoint, 512);
}

#[test]
fn publication_keeps_a_replacement_pending_and_only_decodes_the_requested_page() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let repo = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault",
        "device",
        SyncPresetV1::Standard,
    )
    .unwrap();
    let sent = operation("first", "device", "sent");
    repo.record_local_operation(&sent).unwrap();
    let newer = operation("second", "device", "edited during upload");
    repo.record_local_operation(&newer).unwrap();
    repo.mark_segment_published(&SyncPublishedSegment {
        sequence: 1,
        cipher_hash: "hash".into(),
        operations: vec![SyncOperation {
            source_sequence: 1,
            ..sent
        }],
        encrypted_bytes: 64,
    })
    .unwrap();
    assert!(repo.load_checkpoint_operations().unwrap().is_empty());
    db.with_rw_transaction(|tx| {
        tx.execute("INSERT INTO sync_outbox(operation_id,entity_kind,entity_id,field_name,operation_json,created_at)
            VALUES('later','project','another','name','{',500)", [])?;
        Ok(())
    }).unwrap();
    let load = |limit| repo.load_pending_operations(SyncPresetV1::Standard, limit, usize::MAX);
    assert!(load(0).unwrap().is_empty());
    assert_eq!(load(1).unwrap(), [newer]);
    assert!(load(2).is_err());
}

#[test]
fn rolled_back_business_transaction_leaves_no_outbox_operation() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let repository = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    let rolled_back = operation("op-rollback", "device-a", "discarded");

    let result: Result<(), DatabaseError> = db.with_rw_transaction(|transaction| {
        record_sync_operation_in_transaction(transaction, &rolled_back)?;
        Err(DatabaseError::Internal("force rollback".to_string()))
    });

    assert!(result.is_err());
    assert!(
        repository
            .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn remote_segment_updates_cursor_once_and_persists_concurrent_conflict() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let repository = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    repository
        .record_local_operation(&operation("op-local", "device-a", "local"))
        .unwrap();
    let mut remote = operation("op-remote", "device-b", "remote");
    remote.source_sequence = 1;
    remote.version.device_id = "device-b".to_string();
    let segment = SyncRemoteSegment {
        device_id: "device-b".to_string(),
        sequence: 1,
        cipher_hash: "hash-b".to_string(),
        operations: vec![remote],
    };

    let applied = repository.apply_remote_segment(&segment).unwrap();
    let duplicate = repository.apply_remote_segment(&segment).unwrap();

    assert_eq!(applied.applied_operation_count, 1);
    assert_eq!(applied.conflict_count, 1);
    assert_eq!(duplicate.applied_operation_count, 0);
    assert_eq!(repository.list_unresolved_conflicts().unwrap().len(), 1);
    assert_eq!(
        repository.load_runtime_state().unwrap().remote_cursors["device-b"].sequence,
        1
    );
}

#[test]
fn remote_project_winner_is_projected_without_creating_an_outbox_echo() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let repository = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    db.with_rw_transaction(|transaction| {
        transaction.execute(
            "INSERT INTO projects (id, name, created_at, updated_at)
             VALUES ('project-1', 'Local', 1, 1)",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    repository
        .record_local_operation(&operation("op-local", "device-a", "Local"))
        .unwrap();
    let remote = field_operation(
        "op-remote",
        "device-b",
        1,
        SyncEntityKind::Project,
        "project-1",
        "name",
        json!("Remote"),
    );

    repository
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "hash-b".to_string(),
            operations: vec![remote],
        })
        .unwrap();

    let (name, outbox_count) = db
        .with_connection(|connection| {
            Ok((
                connection.query_row(
                    "SELECT name FROM projects WHERE id = 'project-1'",
                    [],
                    |row| row.get::<_, String>(0),
                )?,
                connection.query_row("SELECT COUNT(*) FROM sync_outbox", [], |row| {
                    row.get::<_, i64>(0)
                })?,
            ))
        })
        .unwrap();
    assert_eq!(name, "Remote");
    assert_eq!(outbox_count, 0);
}

#[test]
fn remote_document_is_projected_as_a_whole_document() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let repository = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    db.with_rw_transaction(|transaction| {
        transaction.execute(
            "INSERT INTO history_items (id, timestamp) VALUES ('history-1', 1)",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    let document = json!([{"text": "private transcript", "start": 0, "end": 1}]);

    repository
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "hash-b".to_string(),
            operations: vec![field_operation(
                "op-transcript",
                "device-b",
                1,
                SyncEntityKind::HistoryTranscript,
                "history-1",
                "document",
                document.clone(),
            )],
        })
        .unwrap();

    let stored = db
        .with_connection(|connection| {
            connection
                .query_row(
                    "SELECT segments FROM history_transcripts WHERE history_id = 'history-1'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .map_err(DatabaseError::QueryError)
        })
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&stored).unwrap(),
        document
    );
}

#[test]
fn excluded_remote_field_rolls_back_the_entire_batch_and_cursor() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let repository = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    db.with_rw_transaction(|transaction| {
        transaction.execute(
            "INSERT INTO projects (id, name, created_at, updated_at)
             VALUES ('project-1', 'Before', 1, 1)",
            [],
        )?;
        transaction.execute(
            "INSERT INTO history_items (id, timestamp, audio_path)
             VALUES ('history-1', 1, 'local.wav')",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    let segment = SyncRemoteSegment {
        device_id: "device-b".to_string(),
        sequence: 1,
        cipher_hash: "hash-b".to_string(),
        operations: vec![
            field_operation(
                "op-valid",
                "device-b",
                1,
                SyncEntityKind::Project,
                "project-1",
                "name",
                json!("After"),
            ),
            field_operation(
                "op-path",
                "device-b",
                1,
                SyncEntityKind::HistoryItem,
                "history-1",
                "audioPath",
                json!("remote.wav"),
            ),
        ],
    };

    assert!(repository.apply_remote_segment(&segment).is_err());

    let (name, audio_path, cursor_count) = db
        .with_connection(|connection| {
            Ok((
                connection.query_row(
                    "SELECT name FROM projects WHERE id = 'project-1'",
                    [],
                    |row| row.get::<_, String>(0),
                )?,
                connection.query_row(
                    "SELECT audio_path FROM history_items WHERE id = 'history-1'",
                    [],
                    |row| row.get::<_, String>(0),
                )?,
                connection.query_row("SELECT COUNT(*) FROM sync_device_cursors", [], |row| {
                    row.get::<_, i64>(0)
                })?,
            ))
        })
        .unwrap();
    assert_eq!(name, "Before");
    assert_eq!(audio_path, "local.wav");
    assert_eq!(cursor_count, 0);
}

#[test]
fn pending_operations_are_filtered_by_preset_and_portable_field_whitelist() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let repository = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    for pending in [
        operation("project", "device-a", "project"),
        field_operation(
            "setting",
            "device-a",
            0,
            SyncEntityKind::Setting,
            "app-config::polishKeywords",
            "value",
            json!("sona,rust"),
        ),
        field_operation(
            "retired-setting",
            "device-a",
            0,
            SyncEntityKind::Setting,
            "app-config::translationLanguage",
            "value",
            json!("ja"),
        ),
        field_operation(
            "automation",
            "device-a",
            0,
            SyncEntityKind::AutomationRule,
            "rule-1",
            "name",
            json!("Rule"),
        ),
        field_operation(
            "excluded-path",
            "device-a",
            0,
            SyncEntityKind::HistoryItem,
            "history-1",
            "audioPath",
            json!("private.wav"),
        ),
    ] {
        repository.record_local_operation(&pending).unwrap();
    }

    let ids = |preset| {
        repository
            .load_pending_operations(preset, 256, usize::MAX)
            .unwrap()
            .into_iter()
            .map(|operation| operation.operation_id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(SyncPresetV1::Content), vec!["project"]);
    assert_eq!(ids(SyncPresetV1::Standard), vec!["project", "setting"]);
    assert_eq!(
        ids(SyncPresetV1::Full),
        vec!["project", "automation", "setting"]
    );
}

#[test]
fn project_repository_writes_business_row_and_outbox_in_one_transaction() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    let tag = LegacyBackupProjectRecord {
        id: "project-captured".to_string(),
        name: "Captured".to_string(),
        description: "Portable".to_string(),
        icon: "folder".to_string(),
        color: String::new(),
        sort_order: 0,
        created_at: 1_000,
        updated_at: 1_000,
    };

    let _projects = seed_project(Arc::clone(&db), &tag);

    let pending = sync
        .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
        .unwrap();
    assert!(pending.iter().any(|operation| {
        operation.entity.id == tag.id
            && matches!(
                &operation.kind,
                SyncOperationKind::SetField { field, value }
                    if field == "name" && value == "Captured"
            )
    }));
    assert!(pending.iter().all(|operation| {
        operation.entity.kind == SyncEntityKind::Project && operation.entity.id == tag.id
    }));
}

#[test]
fn join_preview_projects_conflicts_and_rolls_back_every_write() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let tag = LegacyBackupProjectRecord {
        id: "preview-project".to_string(),
        name: "Local name".to_string(),
        description: "Local description".to_string(),
        icon: "folder".to_string(),
        color: String::new(),
        sort_order: 0,
        created_at: 1_000,
        updated_at: 1_000,
    };
    let projects = seed_project(Arc::clone(&db), &tag);
    let remote = SyncRemoteSegment {
        device_id: "remote-device".to_string(),
        sequence: 1,
        cipher_hash: "remote-hash".to_string(),
        operations: vec![field_operation(
            "remote-name",
            "remote-device",
            1,
            SyncEntityKind::Project,
            &tag.id,
            "name",
            json!("Remote name"),
        )],
    };

    let preview = SqliteSyncRepository::preview_join(
        Arc::clone(&db),
        "preview-vault",
        "preview-device",
        SyncPresetV1::Standard,
        &[remote],
    )
    .unwrap();

    assert!(preview.local_operation_count > 0);
    assert_eq!(preview.remote_operation_count, 1);
    assert_eq!(preview.projected_conflict_count, 1);
    let stored = projects.list_projects().unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].id, tag.id);
    assert_eq!(stored[0].name, tag.name);
    db.with_connection(|connection| {
        for table in [
            "sync_state",
            "sync_outbox",
            "sync_entity_versions",
            "sync_conflicts",
        ] {
            let count =
                connection.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get::<_, i64>(0)
                })?;
            assert_eq!(count, 0, "preview left rows in {table}");
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn config_repository_captures_only_portable_redacted_settings() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    let config = SqliteAppConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));

    config
        .save_config(&json!({
            "configVersion": 7,
            "theme": "dark",
            "microphoneId": "private-microphone",
            "polishKeywords": "sona,sync",
            "translationLanguage": "ja",
            "llmSettings": {
                "activeProvider": "openai",
                "providers": {
                    "openai": {
                        "apiHost": "https://api.example.com",
                        "apiKey": "llm-secret"
                    }
                },
                "models": {},
                "modelOrder": [],
                "selections": {}
            },
            "asr": {
                "selections": {
                    "batch": {
                        "engine": "local-sherpa",
                        "mode": "batch",
                        "modelPath": "C:\\private\\model"
                    }
                },
                "providers": {
                    "online": {
                        "vendor": { "apiKey": "asr-secret", "language": "ja" }
                    }
                }
            }
        }))
        .unwrap();

    let pending = sync
        .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
        .unwrap();
    let fields = pending
        .iter()
        .filter(|operation| operation.entity.kind == SyncEntityKind::Setting)
        .map(|operation| operation.entity.id.as_str())
        .collect::<Vec<_>>();
    assert!(fields.contains(&"app-config::polishKeywords"));
    assert!(!fields.contains(&"app-config::translationLanguage"));
    assert!(fields.contains(&"app-config::llm.providers"));
    assert!(fields.contains(&"app-config::asr.providers"));
    assert!(!fields.contains(&"app-config::llm.activeSelection"));
    assert!(!fields.contains(&"app-config::asr.selections"));
    assert!(!fields.contains(&"app-config::llmSettings"));
    assert!(!fields.contains(&"app-config::asr"));
    assert!(!fields.contains(&"app-config::theme"));
    assert!(!fields.contains(&"app-config::microphoneId"));
    let serialized = serde_json::to_string(&pending).unwrap();
    assert!(!serialized.contains("llm-secret"));
    assert!(!serialized.contains("asr-secret"));
    assert!(!serialized.contains("private\\\\model"));
    assert!(!serialized.contains("apiKey"));
    assert!(!serialized.contains("modelPath"));
}

#[test]
fn automation_capture_excludes_paths_enabled_state_and_execution_history() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
    )
    .unwrap();
    let automation = SqliteAutomationRepository::new(Arc::clone(&db));
    let rule = AutomationRuleRecord {
        id: "rule-1".to_string(),
        name: "Portable rule".to_string(),
        save_history: true,
        project_id: "project-1".to_string(),
        watch_directory: "C:\\private\\watch".to_string(),
        recursive: true,
        enabled: true,
        stage_config: AutomationRuleRecordStageConfig {
            auto_polish: true,
            polish_preset_id: "general".to_string(),
            auto_translate: true,
            translation_language: "ja".to_string(),
        },
        export_config: AutomationRuleRecordExportConfig {
            directory: "C:\\private\\export".to_string(),
            format: "srt".to_string(),
            mode: "polished".to_string(),
            prefix: "done-".to_string(),
        },
        created_at: 1_000,
        updated_at: 2_000,
    };

    AutomationStore::replace_rules(&automation, &[rule]).unwrap();

    let pending = sync
        .load_pending_operations(SyncPresetV1::Full, 256, usize::MAX)
        .unwrap();
    let fields = pending
        .iter()
        .filter_map(|operation| operation.kind.field())
        .collect::<Vec<_>>();
    assert!(fields.contains(&"name"));
    assert!(fields.contains(&"saveHistory"));
    assert!(fields.contains(&"projectId"));
    assert!(fields.contains(&"stageAutoTranslate"));
    assert!(fields.contains(&"exportFormat"));
    assert!(!fields.contains(&"watchDirectory"));
    assert!(!fields.contains(&"exportDirectory"));
    assert!(!fields.contains(&"enabled"));
    let serialized = serde_json::to_string(&pending).unwrap();
    assert!(!serialized.contains("private\\\\watch"));
    assert!(!serialized.contains("private\\\\export"));
}

#[test]
fn typed_rule_fields_round_trip_and_tolerate_legacy_remote_operations() {
    let source_db = Arc::new(Database::open_in_memory().unwrap());
    let source_sync = SqliteSyncRepository::initialize(
        Arc::clone(&source_db),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
    )
    .unwrap();
    let source_automation = SqliteAutomationRepository::new(Arc::clone(&source_db));

    let mut rule = AutomationRuleRecord {
        id: "rule-1".to_string(),
        name: "Meeting import".to_string(),
        save_history: true,
        project_id: "proj-1".to_string(),
        watch_directory: String::new(),
        recursive: true,
        enabled: true,
        stage_config: AutomationRuleRecordStageConfig {
            auto_polish: true,
            polish_preset_id: "concise".to_string(),
            auto_translate: true,
            translation_language: "ja".to_string(),
        },
        export_config: AutomationRuleRecordExportConfig {
            directory: String::new(),
            format: "srt".to_string(),
            mode: "bilingual".to_string(),
            prefix: "done-".to_string(),
        },
        created_at: 1_000,
        updated_at: 2_000,
    };
    AutomationStore::replace_rules(&source_automation, std::slice::from_ref(&rule)).unwrap();

    let operations = source_sync
        .load_pending_operations(SyncPresetV1::Full, 256, usize::MAX)
        .unwrap();
    assert!(operations.iter().any(|operation| {
        operation.entity.kind == SyncEntityKind::AutomationRule
            && operation.kind.field() == Some("projectId")
    }));

    let target_db = Arc::new(Database::open_in_memory().unwrap());
    let target_sync = SqliteSyncRepository::initialize(
        Arc::clone(&target_db),
        "vault-a",
        "device-b",
        SyncPresetV1::Full,
    )
    .unwrap();
    target_sync
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-a".to_string(),
            sequence: 1,
            cipher_hash: "hash-1".to_string(),
            operations,
        })
        .unwrap();
    let target_automation = SqliteAutomationRepository::new(Arc::clone(&target_db));
    let state = AutomationStore::load_state(&target_automation).unwrap();
    rule.enabled = false;
    assert_eq!(state.rules, vec![rule]);

    // Mixed-version receive tolerance for supported legacy entity and setting fields.
    let legacy_ops = vec![
        SyncOperation {
            operation_id: "legacy-op-1".to_string(),
            source_device_id: "device-old".to_string(),
            source_sequence: 1,
            causal_context: SyncCausalContext::default(),
            version: SyncVersion {
                clock: HybridLogicalClock {
                    physical_ms: 3_000,
                    logical: 0,
                },
                device_id: "device-old".to_string(),
                operation_id: "legacy-op-1".to_string(),
            },
            entity: SyncEntityKey {
                kind: SyncEntityKind::Setting,
                id: "app-config::autoPolish".to_string(),
            },
            kind: SyncOperationKind::SetField {
                field: "value".to_string(),
                value: json!(true),
            },
        },
        SyncOperation {
            operation_id: "legacy-op-2".to_string(),
            source_device_id: "device-old".to_string(),
            source_sequence: 1,
            causal_context: SyncCausalContext::default(),
            version: SyncVersion {
                clock: HybridLogicalClock {
                    physical_ms: 3_001,
                    logical: 0,
                },
                device_id: "device-old".to_string(),
                operation_id: "legacy-op-2".to_string(),
            },
            entity: SyncEntityKey {
                kind: SyncEntityKind::AutomationProfile,
                id: "profile-legacy".to_string(),
            },
            kind: SyncOperationKind::SetField {
                field: "name".to_string(),
                value: json!("Legacy Profile"),
            },
        },
        SyncOperation {
            operation_id: "legacy-op-4".to_string(),
            source_device_id: "device-old".to_string(),
            source_sequence: 1,
            causal_context: SyncCausalContext::default(),
            version: SyncVersion {
                clock: HybridLogicalClock {
                    physical_ms: 3_003,
                    logical: 0,
                },
                device_id: "device-old".to_string(),
                operation_id: "legacy-op-4".to_string(),
            },
            entity: SyncEntityKey {
                kind: SyncEntityKind::AutomationRule,
                id: "rule-legacy".to_string(),
            },
            kind: SyncOperationKind::SetField {
                field: "actionAutoSummary".to_string(),
                value: json!(true),
            },
        },
        SyncOperation {
            operation_id: "legacy-op-5".to_string(),
            source_device_id: "device-old".to_string(),
            source_sequence: 1,
            causal_context: SyncCausalContext::default(),
            version: SyncVersion {
                clock: HybridLogicalClock {
                    physical_ms: 3_004,
                    logical: 0,
                },
                device_id: "device-old".to_string(),
                operation_id: "legacy-op-5".to_string(),
            },
            entity: SyncEntityKey {
                kind: SyncEntityKind::AutomationRule,
                id: "rule-legacy".to_string(),
            },
            kind: SyncOperationKind::SetField {
                field: "name".to_string(),
                value: json!("Legacy Rule"),
            },
        },
    ];
    target_sync
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-old".to_string(),
            sequence: 1,
            cipher_hash: "hash-legacy".to_string(),
            operations: legacy_ops,
        })
        .unwrap();
    let state_after = AutomationStore::load_state(&target_automation).unwrap();
    let legacy_rule = state_after
        .rules
        .iter()
        .find(|r| r.id == "rule-legacy")
        .expect("legacy rule should be applied");
    assert!(legacy_rule.project_id.is_empty());
    assert!(legacy_rule.save_history);
}

#[test]
fn transcript_update_captures_a_whole_document_without_audio_fields() {
    let temp = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(temp.path()).unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Content,
    )
    .unwrap();
    db.with_rw_transaction(|transaction| {
        transaction.execute(
            "INSERT INTO history_items (id, timestamp, audio_path, title)
             VALUES ('history-1', 1, 'private.wav', 'Before')",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    let history = SqliteHistoryStore::with_environment(
        temp.path().to_path_buf(),
        Arc::clone(&db),
        Arc::new(FixedClock),
        Arc::new(FixedHistoryIds),
    );
    let document: Vec<sona_core::transcription::transcript::TranscriptSegment> =
        serde_json::from_value(json!([{
            "id": "segment-1",
            "text": "synced transcript",
            "start": 0.0,
            "end": 1.0,
            "isFinal": true
        }]))
        .unwrap();

    HistoryMutationRepository::update_transcript(
        &history,
        HistoryUpdateTranscriptRequest {
            history_id: "history-1".to_string(),
            segments: document.clone(),
        },
    )
    .unwrap();

    let pending: Vec<SyncOperation> = sync
        .load_pending_operations(SyncPresetV1::Content, 256, usize::MAX)
        .unwrap()
        .into_iter()
        .map(|mut op| {
            op.source_sequence = 1;
            op
        })
        .collect();
    assert!(pending.iter().any(|operation| {
        operation.entity.kind == SyncEntityKind::TranscriptSegment
            && operation.entity.id.starts_with("history-1::")
            && matches!(
                &operation.kind,
                SyncOperationKind::SetField { field, value }
                    if field == "text" && value == &json!("synced transcript")
            )
    }));
    assert!(pending.iter().any(|operation| {
        operation.entity.kind == SyncEntityKind::HistoryTranscript
            && operation.entity.id == "history-1"
            && operation.kind.field() == Some("segmentOrder")
    }));
    assert!(pending.iter().any(|operation| {
        operation.entity.kind == SyncEntityKind::HistoryItem
            && operation.kind.field() == Some("previewText")
    }));
    let serialized = serde_json::to_string(&pending).unwrap();
    assert!(!serialized.contains("private.wav"));
    assert!(!serialized.contains("audioPath"));
}

#[test]
fn entity_tombstone_wins_concurrent_fields_but_allows_a_causally_later_restore() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let repository = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    db.with_rw_transaction(|transaction| {
        transaction.execute(
            "INSERT INTO projects (id, name, created_at, updated_at)
             VALUES ('project-1', 'Local', 1, 1)",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    let mut local = operation("op-local", "device-a", "Local edit");
    local.source_sequence = 1;
    repository.record_local_operation(&local).unwrap();

    let deleted = repository
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "delete-hash".to_string(),
            operations: vec![delete_operation(
                "op-delete",
                "device-b",
                1,
                SyncEntityKind::Project,
                "project-1",
            )],
        })
        .unwrap();
    assert_eq!(deleted.conflict_count, 1);

    let stale = field_operation(
        "op-stale",
        "device-c",
        1,
        SyncEntityKind::Project,
        "project-1",
        "name",
        json!("Stale resurrection"),
    );
    repository
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-c".to_string(),
            sequence: 1,
            cipher_hash: "stale-hash".to_string(),
            operations: vec![stale],
        })
        .unwrap();
    let exists_after_stale = db
        .with_connection(|connection| {
            connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM projects WHERE id = 'project-1')",
                    [],
                    |row| row.get::<_, bool>(0),
                )
                .map_err(DatabaseError::QueryError)
        })
        .unwrap();
    assert!(!exists_after_stale);

    let mut restored = field_operation(
        "op-restore",
        "device-c",
        2,
        SyncEntityKind::Project,
        "project-1",
        "name",
        json!("Restored"),
    );
    restored
        .causal_context
        .observed_sequences
        .insert("device-b".to_string(), 1);
    repository
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-c".to_string(),
            sequence: 2,
            cipher_hash: "restore-hash".to_string(),
            operations: vec![restored],
        })
        .unwrap();
    let restored_name = db
        .with_connection(|connection| {
            connection
                .query_row(
                    "SELECT name FROM projects WHERE id = 'project-1'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .map_err(DatabaseError::QueryError)
        })
        .unwrap();
    assert_eq!(restored_name, "Restored");
}

#[test]
fn conflict_can_be_listed_viewed_and_resolved_with_the_conflicting_value() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let repository = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    db.with_rw_transaction(|transaction| {
        transaction.execute(
            "INSERT INTO projects (id, name, created_at, updated_at)
             VALUES ('project-1', 'Local', 1, 1)",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    repository
        .record_local_operation(&operation("op-local", "device-a", "Local"))
        .unwrap();
    repository
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "hash-b".to_string(),
            operations: vec![field_operation(
                "op-remote",
                "device-b",
                1,
                SyncEntityKind::Project,
                "project-1",
                "name",
                json!("Remote"),
            )],
        })
        .unwrap();

    let summaries = repository.list_conflict_summaries().unwrap();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].field.as_deref(), Some("name"));
    let detail = repository
        .get_conflict_detail(&summaries[0].conflict_id)
        .unwrap()
        .unwrap();
    assert_eq!(detail.current.operation_id, "op-remote");
    assert_eq!(detail.conflicting.operation_id, "op-local");

    repository
        .resolve_conflict(
            &summaries[0].conflict_id,
            SyncConflictResolution::UseConflicting,
            500,
        )
        .unwrap();

    let name = db
        .with_connection(|connection| {
            connection
                .query_row(
                    "SELECT name FROM projects WHERE id = 'project-1'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .map_err(DatabaseError::QueryError)
        })
        .unwrap();
    assert_eq!(name, "Local");
    assert!(repository.list_conflict_summaries().unwrap().is_empty());
    let pending = repository
        .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
        .unwrap();
    assert_eq!(pending.len(), 1);
    assert_ne!(pending[0].operation_id, "op-local");
    assert!(pending[0].version.clock > detail.current.version.clock);
}

#[test]
fn initializing_sync_seeds_existing_domain_state_and_requires_an_initial_checkpoint() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    db.with_rw_transaction(|transaction| {
        transaction.execute(
            "INSERT INTO projects (id, name, icon, color, created_at, updated_at)
             VALUES ('existing-project', 'Existing', '', '', 10, 20)",
            [],
        )?;
        Ok(())
    })
    .unwrap();

    let repository = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();

    let pending = repository
        .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
        .unwrap();
    assert!(pending.iter().any(|operation| {
        operation.entity.id == "existing-project"
            && matches!(
                &operation.kind,
                SyncOperationKind::SetField { field, value }
                    if field == "name" && value == "Existing"
            )
    }));
    assert!(repository.load_runtime_state().unwrap().checkpoint_required);
}

#[test]
fn shrinking_preset_requires_confirmation_and_publishes_removed_domain_tombstones() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    db.with_rw_transaction(|transaction| {
        transaction.execute(
            "INSERT INTO automation_rules (id, name) VALUES ('rule-1', 'Local rule')",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    let repository = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
    )
    .unwrap();

    assert!(
        repository
            .change_preset(SyncPresetV1::Standard, false)
            .is_err()
    );
    assert_eq!(
        repository.load_runtime_state().unwrap().preset,
        SyncPresetV1::Full
    );

    let tombstone_count = repository
        .change_preset(SyncPresetV1::Standard, true)
        .unwrap();
    assert_eq!(tombstone_count, 1);
    let pending = repository
        .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
        .unwrap();
    assert!(pending.iter().any(|operation| {
        operation.entity.kind == SyncEntityKind::AutomationRule
            && operation.entity.id == "rule-1"
            && matches!(operation.kind, SyncOperationKind::DeleteEntity)
            && operation.version.clock.physical_ms == 5_000
    }));
    let rule_exists = db
        .with_connection(|connection| {
            connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM automation_rules WHERE id = 'rule-1')",
                    [],
                    |row| row.get::<_, bool>(0),
                )
                .map_err(DatabaseError::QueryError)
        })
        .unwrap();
    let state = repository.load_runtime_state().unwrap();
    assert!(rule_exists);
    assert_eq!(state.preset, SyncPresetV1::Standard);
    assert!(state.checkpoint_required);
}

struct FixedHistoryIds;

impl HistoryIdGenerator for FixedHistoryIds {
    fn generate_id(&self) -> String {
        "sync-history-id".to_string()
    }
}

#[test]
fn sync_repository_factory_opens_initializes_previews_and_exposes_application_state() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let factory = SqliteSyncRepositoryFactory::new(Arc::clone(&db), Arc::new(FixedClock));

    assert!(factory.open().unwrap().is_none());
    let preview = factory
        .preview(
            "preview-vault",
            "preview-device",
            SyncPresetV1::Standard,
            &[],
        )
        .unwrap();
    assert_eq!(preview.remote_operation_count, 0);

    let repository = factory
        .initialize("vault-a", "device-a", SyncPresetV1::Standard)
        .unwrap();
    assert_eq!(
        repository
            .runtime_repository()
            .load_runtime_state()
            .unwrap()
            .vault_id,
        "vault-a"
    );
    assert!(!repository.is_paused().unwrap());
    assert_eq!(repository.pending_operation_count().unwrap(), 0);
    assert_eq!(repository.unresolved_conflict_count().unwrap(), 0);
    assert!(repository.list_conflict_summaries().unwrap().is_empty());
    assert!(
        repository
            .get_conflict_detail("missing-conflict")
            .unwrap()
            .is_none()
    );

    repository.set_paused(true).unwrap();
    assert!(repository.is_paused().unwrap());

    let reopened = factory.open().unwrap().expect("initialized repository");
    assert!(reopened.is_paused().unwrap());

    reopened.disconnect().unwrap();
    assert!(factory.open().unwrap().is_none());
}

fn rule_field_operation(
    operation_id: &str,
    physical_ms: u64,
    entity_id: &str,
    field: &str,
    value: serde_json::Value,
) -> SyncOperation {
    SyncOperation {
        operation_id: operation_id.to_string(),
        source_device_id: "device-old".to_string(),
        source_sequence: 1,
        causal_context: SyncCausalContext::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms,
                logical: 0,
            },
            device_id: "device-old".to_string(),
            operation_id: operation_id.to_string(),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::AutomationRule,
            id: entity_id.to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: field.to_string(),
            value,
        },
    }
}

#[test]
fn retired_rule_fields_do_not_create_rule_rows() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
    )
    .unwrap();
    let automation = SqliteAutomationRepository::new(Arc::clone(&db));

    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-old".to_string(),
        sequence: 1,
        cipher_hash: "hash-phantom".to_string(),
        operations: vec![rule_field_operation(
            "phantom-op-1",
            3_000,
            "rule-phantom",
            "profileId",
            json!("profile-legacy"),
        )],
    })
    .unwrap();

    let state = AutomationStore::load_state(&automation).unwrap();
    assert!(state.rules.iter().all(|rule| rule.id != "rule-phantom"));
}

#[test]
fn sync_changelog_emits_none_sentinel_for_export_only_rules() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
    )
    .unwrap();
    let automation = SqliteAutomationRepository::new(Arc::clone(&db));
    AutomationStore::replace_rules(
        &automation,
        &[AutomationRuleRecord {
            id: "rule-1".to_string(),
            name: "Export only".to_string(),
            save_history: false,
            project_id: "proj-x".to_string(),
            watch_directory: String::new(),
            recursive: false,
            enabled: true,
            stage_config: AutomationRuleRecordStageConfig {
                auto_polish: false,
                polish_preset_id: "general".to_string(),
                auto_translate: false,
                translation_language: "en".to_string(),
            },
            export_config: AutomationRuleRecordExportConfig {
                directory: String::new(),
                format: "srt".to_string(),
                mode: "original".to_string(),
                prefix: String::new(),
            },
            created_at: 1_000,
            updated_at: 2_000,
        }],
    )
    .unwrap();

    let pending = sync
        .load_pending_operations(SyncPresetV1::Full, 256, usize::MAX)
        .unwrap();
    let project_id_operation = pending
        .iter()
        .find(|operation| {
            operation.entity.kind == SyncEntityKind::AutomationRule
                && operation.kind.field() == Some("projectId")
        })
        .expect("projectId should be captured");
    assert_eq!(
        project_id_operation.kind,
        SyncOperationKind::SetField {
            field: "projectId".to_string(),
            value: json!("none"),
        }
    );
}

fn save_history_rule_record() -> AutomationRuleRecord {
    AutomationRuleRecord {
        id: "rule-1".to_string(),
        name: "Export only".to_string(),
        save_history: true,
        project_id: "proj-1".to_string(),
        watch_directory: String::new(),
        recursive: false,
        enabled: true,
        stage_config: AutomationRuleRecordStageConfig {
            auto_polish: false,
            polish_preset_id: "general".to_string(),
            auto_translate: false,
            translation_language: "en".to_string(),
        },
        export_config: AutomationRuleRecordExportConfig {
            directory: String::new(),
            format: "srt".to_string(),
            mode: "original".to_string(),
            prefix: String::new(),
        },
        created_at: 1_000,
        updated_at: 2_000,
    }
}

fn seed_save_history_rule(db: &Arc<Database>) -> SqliteAutomationRepository {
    let automation = SqliteAutomationRepository::new(Arc::clone(db));
    AutomationStore::replace_rules(&automation, &[save_history_rule_record()]).unwrap();
    automation
}

#[test]
fn remote_rule_field_outside_allowlist_rolls_back() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
    )
    .unwrap();
    let _automation = seed_save_history_rule(&db);

    let result = sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-old".to_string(),
        sequence: 1,
        cipher_hash: "hash-unsupported-rule-field".to_string(),
        operations: vec![rule_field_operation(
            "op-x",
            4_000,
            "rule-1",
            "watchDirectory",
            json!("C:\\x"),
        )],
    });

    assert!(result.is_err());
    let cursor_count: i64 = db
        .with_connection(|connection| {
            connection
                .query_row("SELECT COUNT(*) FROM sync_device_cursors", [], |row| {
                    row.get::<_, i64>(0)
                })
                .map_err(DatabaseError::QueryError)
        })
        .unwrap();
    assert_eq!(cursor_count, 0);
}

#[test]
fn granular_scope_filters_excluded_setting_and_credential_deletes_on_inbound() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let config = SqliteAppConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));
    config
        .save_config(&json!({
            "language": "en",
            "activeMediaServerId": "srv-1",
            "llmSettings": { "activeProvider": "openai" }
        }))
        .unwrap();
    let scope = general_settings_with_asr_credentials_scope();
    let sync = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
        &scope,
    )
    .unwrap();

    let result = sync
        .apply_remote_segment_with_scope(
            &scope,
            &SyncRemoteSegment {
                device_id: "device-b".to_string(),
                sequence: 1,
                cipher_hash: "hash-granular-deletes-inbound".to_string(),
                operations: vec![
                    delete_operation(
                        "op-delete-llm-setting",
                        "device-b",
                        1,
                        SyncEntityKind::Setting,
                        "app-config::llmSettings",
                    ),
                    delete_operation(
                        "op-delete-llm-credential",
                        "device-b",
                        2,
                        SyncEntityKind::CredentialProfile,
                        "llm_provider::remote-llm",
                    ),
                    delete_operation(
                        "op-delete-media-server-selection",
                        "device-b",
                        3,
                        SyncEntityKind::Setting,
                        "app-config::activeMediaServerId",
                    ),
                    delete_operation(
                        "op-delete-asr-credential",
                        "device-b",
                        4,
                        SyncEntityKind::CredentialProfile,
                        "asr_online::remote-asr",
                    ),
                ],
            },
        )
        .unwrap();

    assert_eq!(result.applied_operation_count, 2);
    let stored_config = config.load_config().unwrap().unwrap();
    assert_eq!(stored_config["llmSettings"]["activeProvider"], "openai");
    assert!(stored_config.get("activeMediaServerId").is_none());
    assert_eq!(stored_config["language"], "en");
}

#[test]
fn granular_scope_filters_excluded_delete_operations_from_outbox_and_checkpoint() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let full_scope = SyncScopeConfig::from_preset(SyncPresetV1::Full);
    let sync = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
        &full_scope,
    )
    .unwrap();
    let deletes = vec![
        delete_operation(
            "op-delete-media-server-selection",
            "device-a",
            1,
            SyncEntityKind::Setting,
            "app-config::activeMediaServerId",
        ),
        delete_operation(
            "op-delete-llm-setting",
            "device-a",
            2,
            SyncEntityKind::Setting,
            "app-config::llmSettings",
        ),
        delete_operation(
            "op-delete-llm-credential",
            "device-a",
            3,
            SyncEntityKind::CredentialProfile,
            "llm_provider::local-llm",
        ),
        delete_operation(
            "op-delete-asr-credential",
            "device-a",
            4,
            SyncEntityKind::CredentialProfile,
            "asr_online::local-asr",
        ),
    ];
    db.with_rw_transaction(|transaction| {
        for operation in &deletes {
            record_sync_operation_in_transaction(transaction, operation)?;
        }
        Ok(())
    })
    .unwrap();

    let scope = general_settings_with_asr_credentials_scope();
    sync.update_scope_non_destructive(&scope).unwrap();

    let pending = sync
        .load_pending_operations_for_scope(&scope, 256, usize::MAX)
        .unwrap();
    let pending_ids = pending
        .iter()
        .map(|operation| operation.entity.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(pending.len(), 2);
    assert!(pending_ids.contains(&"app-config::activeMediaServerId"));
    assert!(pending_ids.contains(&"asr_online::local-asr"));
    assert!(!pending_ids.contains(&"app-config::llmSettings"));
    assert!(!pending_ids.contains(&"llm_provider::local-llm"));

    let state = sync.load_runtime_state().unwrap();
    sync.mark_segment_published(&SyncPublishedSegment {
        sequence: state.next_sequence,
        cipher_hash: "hash-scope-filter".to_string(),
        operations: pending,
        encrypted_bytes: 64,
    })
    .unwrap();

    let checkpoint = sync.load_checkpoint_operations().unwrap();
    let checkpoint_ids = checkpoint
        .iter()
        .map(|operation| operation.entity.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(checkpoint.len(), 2);
    assert!(checkpoint_ids.contains(&"app-config::activeMediaServerId"));
    assert!(checkpoint_ids.contains(&"asr_online::local-asr"));
    assert!(!checkpoint_ids.contains(&"app-config::llmSettings"));
    assert!(!checkpoint_ids.contains(&"llm_provider::local-llm"));
}

#[test]
fn granular_scope_skips_excluded_remote_ops_and_toggles_without_tombstones() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let content_only = sona_core::sync::SyncScopeConfig::from_preset(SyncPresetV1::Content);
    let sync = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Content,
        &content_only,
    )
    .unwrap();

    // Remote device sends an AutomationRule and a Setting while this device only enables Content.
    let result = sync
        .apply_remote_segment_with_scope(
            &content_only,
            &SyncRemoteSegment {
                device_id: "device-b".to_string(),
                sequence: 1,
                cipher_hash: "hash-scope-1".to_string(),
                operations: vec![
                    rule_field_operation("op-rule", 2_000, "rule-remote", "name", json!("Watch")),
                    field_operation(
                        "op-setting",
                        "device-b",
                        1,
                        SyncEntityKind::Setting,
                        "app-config::language",
                        "value",
                        json!("zh"),
                    ),
                ],
            },
        )
        .unwrap();
    assert_eq!(result.applied_operation_count, 0);
    assert_eq!(
        sync.load_runtime_state().unwrap().remote_cursors["device-b"].sequence,
        1
    );

    // Enable automation_rules & general_settings: materializes without emitting tombstones.
    let expanded = sona_core::sync::SyncScopeConfig {
        automation_rules: true,
        general_settings: true,
        ..content_only
    };
    sync.update_scope_non_destructive(&expanded).unwrap();

    // Turning automation_rules back OFF must NOT emit any DeleteEntity tombstones.
    sync.update_scope_non_destructive(&content_only).unwrap();
    let pending = sync
        .load_pending_operations_for_scope(&content_only, 256, usize::MAX)
        .unwrap();
    assert!(
        !pending
            .iter()
            .any(|op| matches!(op.kind, SyncOperationKind::DeleteEntity))
    );
}

#[test]
fn enabling_additional_config_subscopes_later_seeds_missing_baselines_without_clobbering_remote() {
    use sona_core::config::{
        AppConfigLibrary, AppConfigStartupProjection, AppConfigStore, AppConfigStoredState,
        PolishPresetRecord, SpeakerProfileRecord, SummaryTemplateRecord,
    };
    use sona_sqlite::SqliteConfigStore;

    let db = Arc::new(Database::open_in_memory().unwrap());
    let config_repo = SqliteConfigStore::new(Arc::clone(&db));
    AppConfigStore::replace_state(
        &config_repo,
        AppConfigStoredState {
            base_config_json: serde_json::to_string(&json!({
                "language": "en",
                "dictionaryContent": "local:\n  - Local",
                "activeMediaServerId": "srv-1",
                "mediaServers": [
                    {
                        "id": "srv-1",
                        "name": "Home",
                        "serverType": "emby",
                        "serverUrl": "https://emby.local",
                        "apiKey": "secret-should-be-redacted"
                    }
                ]
            }))
            .unwrap(),
            library: AppConfigLibrary {
                summary_templates: vec![SummaryTemplateRecord {
                    id: "tmpl-1".to_string(),
                    name: "Meeting".to_string(),
                    instructions: "Summarize".to_string(),
                }],
                polish_presets: vec![PolishPresetRecord {
                    id: "polish-1".to_string(),
                    name: "Clean".to_string(),
                    context: "Formal".to_string(),
                }],
                speaker_profiles: vec![SpeakerProfileRecord {
                    id: "spk-1".to_string(),
                    name: "Alice".to_string(),
                    enabled: true,
                    scope: "global".to_string(),
                    project_ids: vec![],
                    samples: vec![],
                }],
                ..AppConfigLibrary::default()
            },
            config_version: 10,
            updated_at: 1_000,
            startup_projection: AppConfigStartupProjection {
                http_server_enabled: false,
                host: "127.0.0.1".into(),
                port: 18080,
                api_key: String::new(),
                max_concurrent: 2,
                max_queue_size: 16,
                max_upload_size_mb: 64,
                job_ttl_minutes: 10,
                max_streaming: 4,
                ip_whitelist: String::new(),
                gpu_acceleration: "auto".into(),
            },
        },
    )
    .unwrap();

    let vocab_only = sona_core::sync::SyncScopeConfig {
        vocabularies: true,
        ..sona_core::sync::SyncScopeConfig::from_preset(SyncPresetV1::Content)
    };
    let sync = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Content,
        &vocab_only,
    )
    .unwrap();

    // Receive a remote dictionaryContent update while media_servers / templates / speakers are disabled.
    let mut remote_op = field_operation(
        "op-dict",
        "device-b",
        1,
        SyncEntityKind::Setting,
        "app-config::dictionaryContent",
        "value",
        json!("remote:\n  - Remote"),
    );
    remote_op.version.clock.physical_ms = 9_000;
    sync.apply_remote_segment_with_scope(
        &vocab_only,
        &SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "hash-dict-1".to_string(),
            operations: vec![remote_op],
        },
    )
    .unwrap();

    let expanded = sona_core::sync::SyncScopeConfig {
        media_servers: true,
        templates_and_prompts: true,
        speaker_profiles: true,
        ..vocab_only
    };
    sync.update_scope_non_destructive(&expanded).unwrap();

    let pending = sync
        .load_pending_operations_for_scope(&expanded, 256, usize::MAX)
        .unwrap();
    let pending_keys = pending
        .iter()
        .map(|op| (op.entity.kind, op.entity.id.as_str()))
        .collect::<Vec<_>>();
    assert!(pending_keys.contains(&(SyncEntityKind::Setting, "app-config::mediaServers")));
    assert!(pending_keys.contains(&(SyncEntityKind::Setting, "app-config::activeMediaServerId")));
    assert!(pending_keys.contains(&(SyncEntityKind::SummaryTemplate, "tmpl-1")));
    assert!(pending_keys.contains(&(SyncEntityKind::PolishPreset, "polish-1")));
    assert!(pending_keys.contains(&(SyncEntityKind::SpeakerProfile, "spk-1")));

    // Remote portable setting value must NOT have been overwritten by local baseline.
    let saved = AppConfigStore::load_state(&config_repo).unwrap().unwrap();
    let saved_json: serde_json::Value = serde_json::from_str(&saved.base_config_json).unwrap();
    assert_eq!(saved_json["dictionaryContent"], "remote:\n  - Remote");
}

#[test]
fn scope_expansion_does_not_seed_updated_at_alone_when_entity_fields_already_exist() {
    use sona_core::config::AppConfigStore;
    use sona_sqlite::SqliteConfigStore;

    let db = Arc::new(Database::open_in_memory().unwrap());
    let config_repo = SqliteConfigStore::new(Arc::clone(&db));
    AppConfigStore::replace_state(
        &config_repo,
        sona_core::config::AppConfigStoredState {
            base_config_json: r#"{"language":"en"}"#.to_string(),
            library: sona_core::config::AppConfigLibrary::default(),
            config_version: 10,
            updated_at: 1_000,
            startup_projection: sona_core::config::AppConfigStartupProjection {
                http_server_enabled: false,
                host: "127.0.0.1".into(),
                port: 18080,
                api_key: String::new(),
                max_concurrent: 2,
                max_queue_size: 16,
                max_upload_size_mb: 64,
                job_ttl_minutes: 10,
                max_streaming: 4,
                ip_whitelist: String::new(),
                gpu_acceleration: "auto".into(),
            },
        },
    )
    .unwrap();
    let content_only = sona_core::sync::SyncScopeConfig::from_preset(SyncPresetV1::Content);
    let sync = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Content,
        &content_only,
    )
    .unwrap();

    let expanded = sona_core::sync::SyncScopeConfig {
        templates_and_prompts: true,
        ..content_only
    };
    let ops = vec![
        field_operation(
            "op-name",
            "device-b",
            1,
            SyncEntityKind::SummaryTemplate,
            "tmpl-remote",
            "name",
            json!("Remote"),
        ),
        field_operation(
            "op-inst",
            "device-b",
            2,
            SyncEntityKind::SummaryTemplate,
            "tmpl-remote",
            "instructions",
            json!("Summarize"),
        ),
        field_operation(
            "op-order",
            "device-b",
            3,
            SyncEntityKind::SummaryTemplate,
            "tmpl-remote",
            "sortOrder",
            json!(0),
        ),
    ];
    sync.apply_remote_segment_with_scope(
        &expanded,
        &SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "hash-tmpl-1".to_string(),
            operations: ops,
        },
    )
    .unwrap();

    // Ensure scope is still narrow (`content_only`) before expanding to `templates_and_prompts`.
    sync.update_scope_non_destructive(&content_only).unwrap();
    assert!(AppConfigStore::load_state(&config_repo).unwrap().is_some());

    sync.update_scope_non_destructive(&expanded).unwrap();
    let pending = sync
        .load_pending_operations_for_scope(&expanded, 256, usize::MAX)
        .unwrap();
    assert!(
        !pending.iter().any(|op| {
            op.entity.kind == SyncEntityKind::SummaryTemplate
                && op.entity.id == "tmpl-remote"
                && matches!(
                    &op.kind,
                    SyncOperationKind::SetField { field, .. } if field == "updatedAt"
                )
        }),
        "scope expansion should not emit an updatedAt-only operation: {pending:?}"
    );
}

#[test]
fn checkpoint_and_remote_apply_respect_foreign_key_parent_child_ordering() {
    let db_a = Arc::new(Database::open_in_memory().unwrap());
    let config_a = sona_sqlite::SqliteConfigStore::new(Arc::clone(&db_a));
    use sona_core::config::{
        AppConfigLibrary, AppConfigStartupProjection, AppConfigStore, AppConfigStoredState,
        HotwordRuleRecord, HotwordSetRecord,
    };
    let project_a = seed_project(
        Arc::clone(&db_a),
        &LegacyBackupProjectRecord {
            id: "proj-fk".to_string(),
            name: "Project FK".to_string(),
            description: String::new(),
            icon: "folder".to_string(),
            color: "#111".to_string(),
            sort_order: 0,
            created_at: 1_000,
            updated_at: 1_000,
        },
    );
    let _ = project_a;
    AppConfigStore::replace_state(
        &config_a,
        AppConfigStoredState {
            base_config_json: "{}".to_string(),
            library: AppConfigLibrary {
                hotword_sets: vec![HotwordSetRecord {
                    id: "hw-set-1".to_string(),
                    name: "Domain".to_string(),
                    enabled: true,
                    rules: vec![HotwordRuleRecord {
                        id: "hw-rule-1".to_string(),
                        text: "Sona".to_string(),
                    }],
                }],
                ..AppConfigLibrary::default()
            },
            config_version: 10,
            updated_at: 1_000,
            startup_projection: AppConfigStartupProjection {
                http_server_enabled: false,
                host: "127.0.0.1".into(),
                port: 18080,
                api_key: String::new(),
                max_concurrent: 2,
                max_queue_size: 16,
                max_upload_size_mb: 64,
                job_ttl_minutes: 10,
                max_streaming: 4,
                ip_whitelist: String::new(),
                gpu_acceleration: "auto".into(),
            },
        },
    )
    .unwrap();

    db_a.with_rw_transaction(|tx| {
        tx.execute(
            "INSERT INTO history_items (id, timestamp, title, preview_text, project_id, status)
             VALUES ('hist-fk', 100, 'Title', 'Preview', 'proj-fk', 'complete')",
            [],
        )?;
        tx.execute(
            "INSERT INTO history_transcripts (history_id, segments)
             VALUES ('hist-fk', '[{\"text\":\"Hello FTS world\",\"start\":0,\"end\":1}]')",
            [],
        )?;
        Ok(())
    })
    .unwrap();

    let sync_a = SqliteSyncRepository::initialize(
        Arc::clone(&db_a),
        "vault-fk",
        "device-a",
        SyncPresetV1::Full,
    )
    .unwrap();
    let pending_a = sync_a
        .load_pending_operations(SyncPresetV1::Full, 256, usize::MAX)
        .unwrap();
    let state_a = sync_a.load_runtime_state().unwrap();
    sync_a
        .mark_segment_published(&SyncPublishedSegment {
            sequence: state_a.next_sequence,
            cipher_hash: "hash-fk-seed".to_string(),
            operations: pending_a,
            encrypted_bytes: 128,
        })
        .unwrap();
    let checkpoint_ops = sync_a.load_checkpoint_operations().unwrap();
    // Ensure parents precede children in checkpoint output even though alphabetically
    // "history_item" < "project" and "vocabulary_rule" < "vocabulary_set".
    let pos_proj = checkpoint_ops
        .iter()
        .position(|op| op.entity.kind == SyncEntityKind::Project)
        .unwrap();
    let pos_hist = checkpoint_ops
        .iter()
        .position(|op| op.entity.kind == SyncEntityKind::HistoryItem)
        .unwrap();
    let pos_vset = checkpoint_ops
        .iter()
        .position(|op| op.entity.kind == SyncEntityKind::VocabularySet)
        .unwrap();
    let pos_vrule = checkpoint_ops
        .iter()
        .position(|op| op.entity.kind == SyncEntityKind::VocabularyRule)
        .unwrap();
    assert!(pos_proj < pos_hist);
    assert!(pos_vset < pos_vrule);

    // Apply reversed checkpoint order on device B (with foreign_keys=ON) and verify FTS + FK succeed.
    let db_b = Arc::new(Database::open_in_memory().unwrap());
    let sync_b = SqliteSyncRepository::initialize(
        Arc::clone(&db_b),
        "vault-fk",
        "device-b",
        SyncPresetV1::Full,
    )
    .unwrap();
    let mut reversed_ops = checkpoint_ops;
    reversed_ops.reverse();
    for op in &mut reversed_ops {
        op.source_sequence = 1;
    }
    sync_b
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-a".to_string(),
            sequence: 1,
            cipher_hash: "hash-fk-1".to_string(),
            operations: reversed_ops,
        })
        .unwrap();

    let (project_id, search_content, rule_text): (Option<String>, String, String) = db_b
        .with_connection(|conn| {
            let (project_id, search_content) = conn.query_row(
                "SELECT project_id, search_content FROM history_items WHERE id = 'hist-fk'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let rule_text = conn.query_row(
                "SELECT text FROM vocabulary_rules WHERE id = 'hw-rule-1'",
                [],
                |row| row.get(0),
            )?;
            Ok((project_id, search_content, rule_text))
        })
        .unwrap();
    assert_eq!(project_id.as_deref(), Some("proj-fk"));
    assert_eq!(search_content, "Hello FTS world");
    assert_eq!(rule_text, "Sona");
}

#[test]
fn unchanged_config_save_does_not_requeue_unchanged_fields() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let config_repo = SqliteAppConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));
    config_repo
        .save_config(&json!({
            "polishKeywords": "alpha",
            "summaryEnabled": false,
            "language": "en"
        }))
        .unwrap();
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    let initial_pending = sync
        .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
        .unwrap();
    let seq = 1;
    let cipher_hash = "h1".to_string();
    let published_ops: Vec<SyncOperation> = initial_pending
        .into_iter()
        .map(|mut op| {
            op.source_sequence = seq;
            op
        })
        .collect();
    sync.mark_segment_published(&SyncPublishedSegment {
        sequence: seq,
        cipher_hash,
        operations: published_ops,
        encrypted_bytes: 128,
    })
    .unwrap();
    assert_eq!(sync.pending_operation_count().unwrap(), 0);

    // Saving config with only polishKeywords changed must ONLY enqueue app-config::polishKeywords.
    config_repo
        .save_config(&json!({
            "polishKeywords": "beta",
            "summaryEnabled": false,
            "language": "en"
        }))
        .unwrap();
    let after_keywords = sync
        .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
        .unwrap();
    assert_eq!(after_keywords.len(), 1);
    assert_eq!(after_keywords[0].entity.id, "app-config::polishKeywords");
    assert_eq!(sync.pending_operation_count().unwrap(), 1);

    // Saving with only device-local `language` changed must emit zero new sync operations.
    config_repo
        .save_config(&json!({
            "polishKeywords": "beta",
            "summaryEnabled": false,
            "language": "zh"
        }))
        .unwrap();
    assert_eq!(sync.pending_operation_count().unwrap(), 1);
}

#[test]
fn local_delete_cleans_up_dead_fields_from_checkpoints_and_set_clears_tombstone() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    let adapter = SqliteProjectAdapter::new(
        Arc::clone(&db),
        Arc::new(FixedProjectId("proj-del".to_string())),
        Arc::new(FixedClock),
    );
    adapter
        .create_project(ProjectCreateInput {
            name: "ToDelete".to_string(),
            description: Some("desc".to_string()),
            icon: None,
            color: None,
            pipeline: None,
        })
        .unwrap();
    adapter.delete_project("proj-del").unwrap();

    let pending_del = sync
        .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
        .unwrap();
    let state = sync.load_runtime_state().unwrap();
    sync.mark_segment_published(&SyncPublishedSegment {
        sequence: state.next_sequence,
        cipher_hash: "hash-del".to_string(),
        operations: pending_del,
        encrypted_bytes: 64,
    })
    .unwrap();

    let checkpoint_ops = sync.load_checkpoint_operations().unwrap();
    let proj_ops: Vec<_> = checkpoint_ops
        .iter()
        .filter(|op| op.entity.kind == SyncEntityKind::Project && op.entity.id == "proj-del")
        .collect();
    assert_eq!(proj_ops.len(), 1);
    assert!(matches!(proj_ops[0].kind, SyncOperationKind::DeleteEntity));

    // Resurrecting the same entity ID removes the __entity__ tombstone.
    sync.record_local_operation(&field_operation(
        "op-resurrect",
        "device-a",
        0,
        SyncEntityKind::Project,
        "proj-del",
        "name",
        json!("Reborn"),
    ))
    .unwrap();
    let pending_resurrect = sync
        .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
        .unwrap();
    let state = sync.load_runtime_state().unwrap();
    sync.mark_segment_published(&SyncPublishedSegment {
        sequence: state.next_sequence,
        cipher_hash: "hash-resurrect".to_string(),
        operations: pending_resurrect,
        encrypted_bytes: 64,
    })
    .unwrap();
    let checkpoint_after_resurrect = sync.load_checkpoint_operations().unwrap();
    let proj_ops_after: Vec<_> = checkpoint_after_resurrect
        .iter()
        .filter(|op| op.entity.kind == SyncEntityKind::Project && op.entity.id == "proj-del")
        .collect();
    assert_eq!(proj_ops_after.len(), 1);
    assert!(matches!(
        &proj_ops_after[0].kind,
        SyncOperationKind::SetField { field, value } if field == "name" && value == &json!("Reborn")
    ));
}

#[test]
fn shrinking_preset_tombstones_are_loaded_by_scope_outbox_query() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    db.with_rw_transaction(|transaction| {
        transaction.execute(
            "INSERT INTO automation_rules (id, name) VALUES ('rule-1', 'Local rule')",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
    )
    .unwrap();
    sync.change_preset(SyncPresetV1::Standard, true).unwrap();

    let standard_scope = SyncScopeConfig::from_preset(SyncPresetV1::Standard);
    let pending = sync
        .load_pending_operations_for_scope(&standard_scope, 256, usize::MAX)
        .unwrap();
    assert!(pending.iter().any(|op| {
        op.entity.kind == SyncEntityKind::AutomationRule
            && op.entity.id == "rule-1"
            && matches!(op.kind, SyncOperationKind::DeleteEntity)
    }));
}

#[test]
fn enabling_scope_materializes_parent_sets_before_child_rules_and_project_links() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let mut initial_scope = SyncScopeConfig::from_preset(SyncPresetV1::Content);
    initial_scope.projects_and_history = false;
    let sync = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Content,
        &initial_scope,
    )
    .unwrap();

    // Receive Project + HistoryItem.projectId + VocabularySet + VocabularyRule while disabled.
    sync.apply_remote_segment_with_scope(
        &initial_scope,
        &SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "hash-deferred".to_string(),
            operations: vec![
                field_operation(
                    "op-proj-name",
                    "device-b",
                    1,
                    SyncEntityKind::Project,
                    "proj-1",
                    "name",
                    json!("Work"),
                ),
                field_operation(
                    "op-hist-title",
                    "device-b",
                    1,
                    SyncEntityKind::HistoryItem,
                    "hist-1",
                    "title",
                    json!("Meeting"),
                ),
                field_operation(
                    "op-hist-proj",
                    "device-b",
                    1,
                    SyncEntityKind::HistoryItem,
                    "hist-1",
                    "projectId",
                    json!("proj-1"),
                ),
                field_operation(
                    "op-set-name",
                    "device-b",
                    1,
                    SyncEntityKind::VocabularySet,
                    "hotword::set-1",
                    "name",
                    json!("Terms"),
                ),
                field_operation(
                    "op-rule-text",
                    "device-b",
                    1,
                    SyncEntityKind::VocabularyRule,
                    "hotword::set-1::rule-1",
                    "text",
                    json!("Sona"),
                ),
            ],
        },
    )
    .unwrap();

    let mut next_scope = initial_scope;
    next_scope.projects_and_history = true;
    next_scope.vocabularies = true;
    sync.update_scope_non_destructive(&next_scope).unwrap();

    let (project_id, rule_text): (Option<String>, String) = db
        .with_connection(|conn| {
            let pid = conn.query_row(
                "SELECT project_id FROM history_items WHERE id = 'hist-1'",
                [],
                |row| row.get(0),
            )?;
            let text = conn.query_row(
                "SELECT text FROM vocabulary_rules WHERE id = 'rule-1'",
                [],
                |row| row.get(0),
            )?;
            Ok((pid, text))
        })
        .unwrap();
    assert_eq!(project_id.as_deref(), Some("proj-1"));
    assert_eq!(rule_text, "Sona");
}

#[test]
fn concurrent_delete_against_multi_field_entity_creates_single_representative_conflict() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    let adapter = SqliteProjectAdapter::new(
        Arc::clone(&db),
        Arc::new(FixedProjectId("proj-multi".to_string())),
        Arc::new(FixedClock),
    );
    adapter
        .create_project(ProjectCreateInput {
            name: "MultiField".to_string(),
            description: Some("desc".to_string()),
            icon: Some("star".to_string()),
            color: Some("#fff".to_string()),
            pipeline: None,
        })
        .unwrap();

    let applied = sync
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "hash-del-multi".to_string(),
            operations: vec![delete_operation(
                "op-del-multi",
                "device-b",
                1,
                SyncEntityKind::Project,
                "proj-multi",
            )],
        })
        .unwrap();

    assert_eq!(applied.conflict_count, 1);
    assert_eq!(sync.unresolved_conflict_count().unwrap(), 1);
}

#[test]
fn credential_profile_use_conflicting_resets_applied_to_domain() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
    )
    .unwrap();

    // Seed an already-applied local credential envelope for openai.
    sync.record_credential_envelope_changes(
        &[("llm_provider::openai".to_string(), "env-local".to_string())],
        &[],
        1_000,
    )
    .unwrap();
    sync.mark_credential_envelopes_applied(&["llm_provider::openai".to_string()])
        .unwrap();

    // Concurrent remote change to the same field with earlier timestamp (local wins,
    // remote is preserved as conflicting).
    let remote_op = SyncOperation {
        operation_id: "op-cred-remote".to_string(),
        source_device_id: "device-b".to_string(),
        source_sequence: 1,
        causal_context: SyncCausalContext::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 900,
                logical: 0,
            },
            device_id: "device-b".to_string(),
            operation_id: "op-cred-remote".to_string(),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::CredentialProfile,
            id: "llm_provider::openai".to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: "envelope".to_string(),
            value: json!("env-remote"),
        },
    };
    let applied = sync
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "hash-cred-conflict".to_string(),
            operations: vec![remote_op],
        })
        .unwrap();
    assert_eq!(applied.conflict_count, 1);

    let conflicts = sync.list_conflict_summaries().unwrap();
    assert_eq!(conflicts.len(), 1);
    sync.resolve_conflict(
        &conflicts[0].conflict_id,
        SyncConflictResolution::UseConflicting,
        2_000,
    )
    .unwrap();

    let envelopes = sync.load_credential_envelopes().unwrap();
    let openai = envelopes
        .into_iter()
        .find(|e| e.entity_id == "llm_provider::openai")
        .unwrap();
    assert_eq!(openai.envelope.as_deref(), Some("env-remote"));
    assert!(
        !openai.applied_to_domain,
        "resolving CredentialProfile conflict to UseConflicting must mark applied_to_domain = false"
    );
}

#[test]
fn delete_vs_write_conflict_restores_full_entity_snapshot_on_use_conflicting() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    let adapter = SqliteProjectAdapter::new(
        Arc::clone(&db),
        Arc::new(FixedProjectId("proj-restore".to_string())),
        Arc::new(FixedClock),
    );
    adapter
        .create_project(ProjectCreateInput {
            name: "Restored Name".to_string(),
            description: Some("Restored Desc".to_string()),
            icon: Some("bookmark".to_string()),
            color: Some("#123456".to_string()),
            pipeline: None,
        })
        .unwrap();

    // Remote DeleteEntity arrives with newer clock (physical_ms = 9_000 > FixedClock 5_000) so
    // DeleteEntity wins and soft-deletes the project while saving the full entity snapshot.
    let remote_delete = SyncOperation {
        operation_id: "op-del-wins".to_string(),
        source_device_id: "device-b".to_string(),
        source_sequence: 1,
        causal_context: SyncCausalContext::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 9_000,
                logical: 0,
            },
            device_id: "device-b".to_string(),
            operation_id: "op-del-wins".to_string(),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::Project,
            id: "proj-restore".to_string(),
        },
        kind: SyncOperationKind::DeleteEntity,
    };
    let applied = sync
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "hash-del-wins".to_string(),
            operations: vec![remote_delete],
        })
        .unwrap();
    assert_eq!(applied.conflict_count, 1);
    assert!(adapter.list_projects().unwrap().is_empty());

    let conflicts = sync.list_conflict_summaries().unwrap();
    sync.resolve_conflict(
        &conflicts[0].conflict_id,
        SyncConflictResolution::UseConflicting,
        10_000,
    )
    .unwrap();

    let projects = adapter.list_projects().unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].name, "Restored Name");
    assert_eq!(projects[0].description, "Restored Desc");
    assert_eq!(projects[0].icon.as_deref(), Some("bookmark"));
    assert_eq!(projects[0].color.as_deref(), Some("#123456"));
}

#[test]
fn pull_first_join_skips_defaults_until_seed_diff_and_matches_preview() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let adapter = SqliteProjectAdapter::new(
        Arc::clone(&db),
        Arc::new(FixedProjectId("proj-local-only".to_string())),
        Arc::new(FixedClock),
    );
    adapter
        .create_project(ProjectCreateInput {
            name: "Local Only".to_string(),
            description: None,
            icon: None,
            color: None,
            pipeline: None,
        })
        .unwrap();
    let config = SqliteAppConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));
    config
        .save_config(&json!({
            "polishKeywords": "local-kw",
            "summaryEnabled": false,
            "language": "zh-CN"
        }))
        .unwrap();

    let factory = SqliteSyncRepositoryFactory::new(Arc::clone(&db), Arc::new(FixedClock));
    let scope = SyncScopeConfig::from_preset(SyncPresetV1::Standard);
    let repo = factory
        .initialize_for_join_with_scope("vault-join", "device-new", &scope)
        .unwrap();

    // Before pull & seed_local_diff_after_join, settings/defaults must NOT be queued yet,
    // while pre-existing user projects are kept ready.
    let before_pull = repo
        .runtime_repository()
        .load_pending_operations_for_scope(&scope, 256, usize::MAX)
        .unwrap();
    assert!(
        before_pull.iter().any(
            |op| op.entity.kind == SyncEntityKind::Project && op.entity.id == "proj-local-only"
        )
    );
    assert!(
        !before_pull
            .iter()
            .any(|op| op.entity.kind == SyncEntityKind::Setting),
        "Pull-first join must defer settings/defaults until after remote pull"
    );

    // Apply a remote setting for `polishKeywords` during pull phase.
    repo.runtime_repository()
        .apply_remote_segment_with_scope(
            &scope,
            &SyncRemoteSegment {
                device_id: "device-a".to_string(),
                sequence: 1,
                cipher_hash: "hash-remote-setting".to_string(),
                operations: vec![SyncOperation {
                    operation_id: "op-remote-kw".to_string(),
                    source_device_id: "device-a".to_string(),
                    source_sequence: 1,
                    causal_context: SyncCausalContext::default(),
                    version: SyncVersion {
                        clock: HybridLogicalClock {
                            physical_ms: 8_000,
                            logical: 0,
                        },
                        device_id: "device-a".to_string(),
                        operation_id: "op-remote-kw".to_string(),
                    },
                    entity: SyncEntityKey {
                        kind: SyncEntityKind::Setting,
                        id: "app-config::polishKeywords".to_string(),
                    },
                    kind: SyncOperationKind::SetField {
                        field: "value".to_string(),
                        value: json!("remote-kw"),
                    },
                }],
            },
        )
        .unwrap();
    let payload_after_pull = config.load_app_config_payload().unwrap().unwrap();
    assert_eq!(
        payload_after_pull.get("polishKeywords"),
        Some(&json!("remote-kw"))
    );
    assert_eq!(payload_after_pull.get("language"), Some(&json!("zh-CN")));

    let seeded = repo
        .runtime_repository()
        .seed_local_diff_after_join(&scope)
        .unwrap();
    assert!(seeded >= 1);
    let after_seed = repo
        .runtime_repository()
        .load_pending_operations_for_scope(&scope, 256, usize::MAX)
        .unwrap();
    assert!(
        after_seed
            .iter()
            .any(|op| op.entity.kind == SyncEntityKind::Setting
                && op.entity.id == "app-config::summaryEnabled")
    );
    assert!(
        !after_seed
            .iter()
            .any(|op| op.entity.kind == SyncEntityKind::Setting
                && matches!(
                    op.entity.id.as_str(),
                    "app-config::polishKeywords" | "app-config::language"
                )),
        "Remote portable setting and local device setting must not be seeded as local diff"
    );
}

#[test]
fn unpublished_outbox_never_leaks_to_checkpoint_and_scope_shrink_prunes_outbox() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let full_scope = SyncScopeConfig::from_preset(SyncPresetV1::Full);
    let repo = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
        &full_scope,
    )
    .unwrap();

    let adapter = SqliteProjectAdapter::new(
        Arc::clone(&db),
        Arc::new(FixedProjectId("proj-unpublished".to_string())),
        Arc::new(FixedClock),
    );
    adapter
        .create_project(ProjectCreateInput {
            name: "Unpublished Project".to_string(),
            description: None,
            icon: None,
            color: None,
            pipeline: None,
        })
        .unwrap();

    // Unpublished local writes must NOT leak into checkpoint snapshot before their segment is pushed.
    let checkpoint_before = repo.load_checkpoint_operations().unwrap();
    assert!(
        checkpoint_before.is_empty(),
        "unpublished outbox rows must stay out of checkpoint snapshots"
    );

    // Disable projects_and_history before publishing -> pending outbox row for Project is pruned.
    let mut reduced_scope = full_scope;
    reduced_scope.projects_and_history = false;
    repo.update_scope(&reduced_scope).unwrap();

    let pending_after_shrink = repo
        .load_pending_operations_for_scope(
            &SyncScopeConfig::from_preset(SyncPresetV1::Full),
            256,
            usize::MAX,
        )
        .unwrap();
    assert!(
        !pending_after_shrink
            .iter()
            .any(|op| op.entity.kind == SyncEntityKind::Project
                && op.entity.id == "proj-unpublished"),
        "outbox rows excluded by update_scope must be pruned cleanly"
    );
}

#[test]
fn checkpoint_stream_uses_one_snapshot_and_stops_on_the_original_visitor_error() {
    use sona_core::sync::SyncError;
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(root.path()).unwrap());
    let sync =
        SqliteSyncRepository::initialize(Arc::clone(&db), "vault", "local", SyncPresetV1::Content)
            .unwrap();
    let keys = [
        (SyncEntityKind::HistoryItem, "h", "title"),
        (SyncEntityKind::TranscriptSegment, "h::b", "text"),
        (SyncEntityKind::TranscriptSegment, "h::a", "timing"),
        (SyncEntityKind::TranscriptSegment, "h::a", "text"),
        (SyncEntityKind::Project, "p", "name"),
    ];
    db.with_rw_transaction(|tx| {
        for (i, (kind, id, field)) in keys.into_iter().enumerate() {
            let op = field_operation(&i.to_string(), "local", 1, kind, id, field, json!(i));
            tx.execute("INSERT INTO sync_entity_versions(entity_kind,entity_id,field_name,operation_json,published) VALUES(?1,?2,?3,?4,1)",
                rusqlite::params![serde_json::to_string(&kind)?,id,field,serde_json::to_string(&op)?])?;
        }
        Ok(())
    }).unwrap();
    let mut seen = Vec::new();
    sync.visit_checkpoint_operations(&mut |op| {
        if seen.is_empty() {
            // A concurrent writer can commit without changing this snapshot.
            db.with_rw_transaction(|tx| {
                tx.execute(
                    "DELETE FROM sync_entity_versions WHERE entity_id='h::b'",
                    [],
                )?;
                Ok(())
            })
            .unwrap();
        }
        seen.push(op.operation_id);
        Ok(())
    })
    .unwrap();
    assert_eq!(seen, ["4", "0", "3", "2", "1"]);
    assert_eq!(sync.load_checkpoint_operations().unwrap().len(), 4);
    let error = SyncError::Protocol("abort".into());
    let mut calls = 0;
    assert_eq!(
        sync.visit_checkpoint_operations(&mut |_| {
            calls += 1;
            Err(error.clone())
        }),
        Err(error)
    );
    assert_eq!(calls, 1);
    db.with_rw_transaction(|tx| {
        tx.execute(
            "UPDATE sync_entity_versions SET entity_id = 'unexpected' WHERE entity_id='p'",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    assert!(
        matches!(sync.load_checkpoint_operations(), Err(SyncError::LocalRepository(message)) if message.contains("version key"))
    );
}

#[test]
fn checkpoint_checks_payload_scope_even_when_the_stored_key_is_allowed() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync =
        SqliteSyncRepository::initialize(Arc::clone(&db), "vault", "local", SyncPresetV1::Content)
            .unwrap();
    let excluded = rule_field_operation("op-rule", 100, "r", "name", json!("Watch"));
    db.with_rw_transaction(|tx| {
        tx.execute("INSERT INTO sync_entity_versions(entity_kind,entity_id,field_name,operation_json,published)
            VALUES(?1,'p','name',?2,1)", rusqlite::params![serde_json::to_string(&SyncEntityKind::Project)?,serde_json::to_string(&excluded)?])?;
        Ok(())
    }).unwrap();
    assert!(sync.load_checkpoint_operations().unwrap().is_empty());
    db.with_rw_transaction(|tx| {
        tx.execute(
            "UPDATE sync_entity_versions SET operation_json='{' WHERE entity_id='p'",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    assert!(sync.load_checkpoint_operations().is_err());
    let scope = SyncScopeConfig {
        projects_and_history: false,
        ..SyncScopeConfig::from_preset(SyncPresetV1::Content)
    };
    sync.update_scope_non_destructive(&scope).unwrap();
    assert!(sync.load_checkpoint_operations().unwrap().is_empty());
}

#[test]
fn prune_expired_tombstones_respects_cutoff_and_active_peer_cursors() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    let op = delete_operation(
        "op-old-del",
        "device-b",
        5,
        SyncEntityKind::Project,
        "proj-old",
    );
    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-b".to_string(),
        sequence: 5,
        cipher_hash: "hash-old-del".to_string(),
        operations: vec![op],
    })
    .unwrap();

    // Too recent (physical_ms = 300 > cutoff 200): must not prune.
    let pruned_recent = sync
        .prune_expired_tombstones(200, &BTreeMap::from([("device-b".to_string(), 5)]))
        .unwrap();
    assert_eq!(pruned_recent, 0);

    // Old enough (cutoff 400 >= 300), but active peer has only observed sequence 4 < 5: must not prune.
    let pruned_uncovered = sync
        .prune_expired_tombstones(400, &BTreeMap::from([("device-b".to_string(), 4)]))
        .unwrap();
    assert_eq!(pruned_uncovered, 0);

    // Old enough AND active peer cursor covers sequence 5: must prune!
    let pruned_covered = sync
        .prune_expired_tombstones(400, &BTreeMap::from([("device-b".to_string(), 5)]))
        .unwrap();
    assert_eq!(pruned_covered, 1);
    assert!(sync.load_checkpoint_operations().unwrap().is_empty());
}

#[test]
fn local_unpublished_winner_keeps_published_zero_and_returns_zero_applied_count() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    let adapter = SqliteProjectAdapter::new(
        Arc::clone(&db),
        Arc::new(FixedProjectId("proj-unpub-win".to_string())),
        Arc::new(FixedClock),
    );
    adapter
        .create_project(ProjectCreateInput {
            name: "Local Winner".to_string(),
            description: None,
            icon: None,
            color: None,
            pipeline: None,
        })
        .unwrap();

    // Remote operation has an older clock (200 < 5_000) so local unpublished SetField wins.
    let older_remote = field_operation(
        "op-old-remote",
        "device-b",
        1,
        SyncEntityKind::Project,
        "proj-unpub-win",
        "name",
        json!("Stale Remote"),
    );
    let applied = sync
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "hash-old-remote".to_string(),
            operations: vec![older_remote],
        })
        .unwrap();

    assert_eq!(applied.applied_operation_count, 0);
    assert!(
        sync.load_checkpoint_operations().unwrap().is_empty(),
        "winning local unpublished operation must keep published = 0 out of checkpoints"
    );
    assert_eq!(adapter.list_projects().unwrap()[0].name, "Local Winner");
}

#[test]
fn load_credential_envelopes_ignores_legacy_fields_after_envelope() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let scope = SyncScopeConfig::from_preset(SyncPresetV1::Full);
    let sync = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
        &scope,
    )
    .unwrap();

    let remote_env = field_operation(
        "op-cred-env",
        "device-b",
        1,
        SyncEntityKind::CredentialProfile,
        "llm_provider::openai",
        "envelope",
        json!("cipher-v3"),
    );
    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-b".to_string(),
        sequence: 1,
        cipher_hash: "hash-cred-env".to_string(),
        operations: vec![remote_env],
    })
    .unwrap();

    // Inject a legacy field sorting lexicographically after "envelope" with applied_to_domain = 1.
    let legacy_op = serde_json::to_string(&field_operation(
        "op-legacy-provider",
        "device-b",
        1,
        SyncEntityKind::CredentialProfile,
        "llm_provider::openai",
        "providerId",
        json!("openai"),
    ))
    .unwrap();
    db.with_rw_transaction(|transaction| {
        transaction.execute(
            "INSERT INTO sync_entity_versions (
                entity_kind, entity_id, field_name, operation_json, applied_to_domain, published
            ) VALUES (
                'credential_profile', 'llm_provider::openai', 'providerId', ?1, 1, 1
            )",
            [legacy_op],
        )?;
        Ok(())
    })
    .unwrap();

    let envelopes = sync.load_credential_envelopes().unwrap();
    assert_eq!(envelopes.len(), 1);
    assert_eq!(envelopes[0].entity_id, "llm_provider::openai");
    assert_eq!(envelopes[0].envelope.as_deref(), Some("cipher-v3"));
    assert!(
        !envelopes[0].applied_to_domain,
        "legacy fields sorted after 'envelope' must not overwrite applied_to_domain"
    );
}

#[test]
fn delete_vs_write_on_transcript_restores_deleted_parent_history_item_on_use_conflicting() {
    let temp = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(temp.path()).unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Content,
    )
    .unwrap();

    db.with_rw_transaction(|transaction| {
        transaction.execute(
            "INSERT INTO history_items (id, timestamp, audio_path, title)
             VALUES ('history-del', 1, 'private.wav', 'Initial Title')",
            [],
        )?;
        let ts_op = field_operation(
            "op-hist-ts",
            "device-a",
            1,
            SyncEntityKind::HistoryItem,
            "history-del",
            "timestamp",
            json!(1),
        );
        let title_op = field_operation(
            "op-hist-title",
            "device-a",
            1,
            SyncEntityKind::HistoryItem,
            "history-del",
            "title",
            json!("Initial Title"),
        );
        record_sync_operation_in_transaction(transaction, &ts_op)?;
        record_sync_operation_in_transaction(transaction, &title_op)?;
        Ok(())
    })
    .unwrap();

    let history = SqliteHistoryStore::with_environment(
        temp.path().to_path_buf(),
        Arc::clone(&db),
        Arc::new(FixedClock),
        Arc::new(FixedHistoryIds),
    );
    let initial_doc: Vec<sona_core::transcription::transcript::TranscriptSegment> =
        serde_json::from_value(json!([{
            "id": "seg-1",
            "text": "initial transcript",
            "start": 0.0,
            "end": 1.0,
            "isFinal": true
        }]))
        .unwrap();
    HistoryMutationRepository::update_transcript(
        &history,
        HistoryUpdateTranscriptRequest {
            history_id: "history-del".to_string(),
            segments: initial_doc,
        },
    )
    .unwrap();

    // Locally delete both HistoryTranscript and parent HistoryItem at clock 8_000.
    db.with_rw_transaction(|transaction| {
        let mut del_transcript = delete_operation(
            "op-del-transcript",
            "device-a",
            2,
            SyncEntityKind::HistoryTranscript,
            "history-del",
        );
        del_transcript.version.clock.physical_ms = 8_000;
        let mut del_item = delete_operation(
            "op-del-item",
            "device-a",
            2,
            SyncEntityKind::HistoryItem,
            "history-del",
        );
        del_item.version.clock.physical_ms = 8_000;
        record_sync_operation_in_transaction(transaction, &del_transcript)?;
        record_sync_operation_in_transaction(transaction, &del_item)?;
        transaction.execute(
            "DELETE FROM history_transcripts WHERE history_id = 'history-del'",
            [],
        )?;
        transaction.execute("DELETE FROM history_items WHERE id = 'history-del'", [])?;
        Ok(())
    })
    .unwrap();

    // Concurrent remote transcript edit at clock 7_000 loses to local tombstone (8_000), recording DeleteVsWrite.
    let remote_doc = json!([{
        "id": "seg-1",
        "text": "remote edited transcript",
        "start": 0.0,
        "end": 1.5,
        "isFinal": true
    }]);
    let mut remote_write = field_operation(
        "op-remote-transcript",
        "device-b",
        1,
        SyncEntityKind::HistoryTranscript,
        "history-del",
        "document",
        remote_doc,
    );
    remote_write.version.clock.physical_ms = 7_000;

    let applied = sync
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "hash-remote-transcript".to_string(),
            operations: vec![remote_write],
        })
        .unwrap();
    assert_eq!(applied.conflict_count, 1);

    let conflicts = sync.list_conflict_summaries().unwrap();
    sync.resolve_conflict(
        &conflicts[0].conflict_id,
        SyncConflictResolution::UseConflicting,
        10_000,
    )
    .unwrap();

    let (restored_title, restored_segments) = db
        .with_connection(|connection| {
            let title: String = connection
                .query_row(
                    "SELECT title FROM history_items WHERE id = 'history-del'",
                    [],
                    |row| row.get(0),
                )
                .map_err(DatabaseError::QueryError)?;
            let segments: String = connection
                .query_row(
                    "SELECT segments FROM history_transcripts WHERE history_id = 'history-del'",
                    [],
                    |row| row.get(0),
                )
                .map_err(DatabaseError::QueryError)?;
            Ok((title, segments))
        })
        .unwrap();
    assert_eq!(restored_title, "Initial Title");
    assert!(restored_segments.contains("remote edited transcript"));
}

#[test]
fn local_set_field_after_unpublished_delete_prunes_stale_outbox_delete() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();

    db.with_rw_transaction(|transaction| {
        let mut del_op = delete_operation(
            "op-del-unpublished",
            "device-a",
            1,
            SyncEntityKind::Project,
            "proj-recreate",
        );
        del_op.version.clock.physical_ms = 1_000;
        record_sync_operation_in_transaction(transaction, &del_op)?;

        let mut set_op = field_operation(
            "op-set-recreate",
            "device-a",
            1,
            SyncEntityKind::Project,
            "proj-recreate",
            "name",
            json!("Recreated Project"),
        );
        set_op.version.clock.physical_ms = 2_000;
        record_sync_operation_in_transaction(transaction, &set_op)?;
        Ok(())
    })
    .unwrap();

    let pending = sync
        .load_pending_operations(SyncPresetV1::Standard, 100, usize::MAX)
        .unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].operation_id, "op-set-recreate");
    assert!(matches!(
        pending[0].kind,
        SyncOperationKind::SetField { .. }
    ));
}

#[test]
fn losing_remote_op_preserves_unapplied_domain_state_for_orphan_child() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();

    // Newer orphan child arrives before parent HistoryItem -> applied_to_domain = 0.
    let mut newer_child = field_operation(
        "op-child-newer",
        "device-b",
        1,
        SyncEntityKind::HistoryTranscript,
        "hist-orphan",
        "document",
        json!([{"id": "s1", "text": "newer remote transcript", "start": 0.0, "end": 1.0, "isFinal": true}]),
    );
    newer_child.version.clock.physical_ms = 5_000;
    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-b".to_string(),
        sequence: 1,
        cipher_hash: "hash-b1".to_string(),
        operations: vec![newer_child],
    })
    .unwrap();

    // Older orphan child arrives from device-c and loses to device-b's op -> must preserve applied_to_domain = 0.
    let mut older_child = field_operation(
        "op-child-older",
        "device-c",
        1,
        SyncEntityKind::HistoryTranscript,
        "hist-orphan",
        "document",
        json!([{"id": "s1", "text": "older remote transcript", "start": 0.0, "end": 1.0, "isFinal": true}]),
    );
    older_child.version.clock.physical_ms = 4_000;
    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-c".to_string(),
        sequence: 1,
        cipher_hash: "hash-c1".to_string(),
        operations: vec![older_child],
    })
    .unwrap();

    // Now parent HistoryItem arrives -> orphan child must materialize into history_transcripts.
    let mut parent = field_operation(
        "op-parent",
        "device-b",
        2,
        SyncEntityKind::HistoryItem,
        "hist-orphan",
        "title",
        json!("Orphan Parent"),
    );
    parent.version.clock.physical_ms = 6_000;
    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-b".to_string(),
        sequence: 2,
        cipher_hash: "hash-b2".to_string(),
        operations: vec![parent],
    })
    .unwrap();

    let segments: String = db
        .with_connection(|conn| {
            conn.query_row(
                "SELECT segments FROM history_transcripts WHERE history_id = 'hist-orphan'",
                [],
                |row| row.get(0),
            )
            .map_err(DatabaseError::QueryError)
        })
        .expect("orphan child transcript should materialize once parent arrives");
    assert!(segments.contains("newer remote transcript"));
}

#[test]
fn heterogeneous_config_isolates_engine_selections_and_localhost_custom_providers() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let mut scope = SyncScopeConfig::from_preset(SyncPresetV1::Full);
    scope.sync_active_engine_selections = false;
    let sync = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
        &scope,
    )
    .unwrap();
    let config = SqliteAppConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));

    config
        .save_config(&json!({
            "language": "zh",
            "maxConcurrent": 2,
            "vadBufferSize": 512,
            "llmSettings": {
                "activeProvider": "ollama",
                "providers": {
                    "openai": { "apiKey": "local-secret", "apiHost": "https://api.openai.com" },
                    "ollama": { "apiHost": "http://localhost:11434" },
                    "custom-local": { "apiHost": "http://127.0.0.1:8000/v1" }
                },
                "customProviders": {
                    "custom-local": { "id": "custom-local", "name": "Local vLLM" },
                    "shared-vllm": { "id": "shared-vllm", "name": "Shared vLLM" }
                },
                "models": {},
                "modelOrder": [],
                "selections": { "summary": { "provider": "ollama" } }
            },
            "asr": {
                "selections": { "realtime": { "engine": "sherpa-local" } },
                "providers": {
                    "online": {
                        "deepgram": { "apiKey": "dg-local", "model": "nova-2" },
                        "local-whisper": { "endpoint": "http://127.0.0.1:8080/asr" }
                    }
                }
            }
        }))
        .unwrap();

    let pending = sync
        .load_pending_operations_for_scope(&scope, 256, usize::MAX)
        .unwrap();
    let pending_ids: Vec<&str> = pending.iter().map(|op| op.entity.id.as_str()).collect();
    assert!(pending_ids.contains(&"app-config::asr.providers"));
    assert!(pending_ids.contains(&"app-config::llm.providers"));
    assert!(!pending_ids.contains(&"app-config::asr.selections"));
    assert!(!pending_ids.contains(&"app-config::llm.activeSelection"));
    assert!(!pending_ids.contains(&"app-config::maxConcurrent"));
    assert!(!pending_ids.contains(&"app-config::vadBufferSize"));

    let serialized = serde_json::to_string(&pending).unwrap();
    assert!(!serialized.contains("127.0.0.1:11434"));
    assert!(!serialized.contains("127.0.0.1:8000"));
    assert!(!serialized.contains("localhost:11434"));
    assert!(!serialized.contains("127.0.0.1:8080"));

    // Inbound remote llm.providers and asr.providers should preserve local activeProvider,
    // local secret, and local localhost providers in both Object and Array shapes.
    let mut rem_llm_prov = field_operation(
        "op-rem-llm-prov",
        "device-b",
        1,
        SyncEntityKind::Setting,
        "app-config::llm.providers",
        "value",
        json!({
            "providers": { "openai": { "apiHost": "https://api.openai.com", "model": "gpt-4o" } },
            "customProviders": {
                "shared-vllm": { "id": "shared-vllm", "name": "Shared vLLM v2" }
            },
            "models": { "openai": ["gpt-4o"] },
            "modelOrder": ["gpt-4o"]
        }),
    );
    rem_llm_prov.version.clock.physical_ms = 20_000;
    let mut rem_asr_prov = field_operation(
        "op-rem-asr-prov",
        "device-b",
        2,
        SyncEntityKind::Setting,
        "app-config::asr.providers",
        "value",
        json!({
            "online": {
                "deepgram": { "model": "nova-3" }
            }
        }),
    );
    rem_asr_prov.version.clock.physical_ms = 20_000;
    let mut rem_llm_sel = field_operation(
        "op-rem-llm-sel",
        "device-b",
        3,
        SyncEntityKind::Setting,
        "app-config::llm.activeSelection",
        "value",
        json!({ "activeProvider": "openai" }),
    );
    rem_llm_sel.version.clock.physical_ms = 20_000;
    sync.apply_remote_segment_with_scope(
        &scope,
        &SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "hash-het".to_string(),
            operations: vec![rem_llm_prov, rem_asr_prov, rem_llm_sel],
        },
    )
    .unwrap();

    let stored = config.load_config().unwrap().unwrap();
    assert_eq!(stored["llmSettings"]["activeProvider"], "ollama");
    assert_eq!(
        stored["llmSettings"]["providers"]["openai"]["apiKey"],
        "local-secret"
    );
    assert_eq!(
        stored["llmSettings"]["providers"]["openai"]["model"],
        "gpt-4o"
    );
    assert_eq!(
        stored["llmSettings"]["providers"]["ollama"]["apiHost"],
        "http://localhost:11434"
    );
    assert_eq!(
        stored["llmSettings"]["providers"]["custom-local"]["apiHost"],
        "http://127.0.0.1:8000/v1"
    );
    assert_eq!(
        stored["llmSettings"]["customProviders"]["custom-local"]["name"],
        "Local vLLM"
    );
    assert_eq!(
        stored["llmSettings"]["customProviders"]["shared-vllm"]["name"],
        "Shared vLLM v2"
    );
    assert_eq!(
        stored["asr"]["providers"]["online"]["deepgram"]["apiKey"],
        "dg-local"
    );
    assert_eq!(
        stored["asr"]["providers"]["online"]["deepgram"]["model"],
        "nova-3"
    );
    assert_eq!(
        stored["asr"]["providers"]["online"]["local-whisper"]["endpoint"],
        "http://127.0.0.1:8080/asr"
    );
}

#[test]
fn transcript_segment_orthogonal_and_disjoint_edits_merge_without_conflict() {
    let temp = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(temp.path()).unwrap());
    let sync = RealSqliteSyncRepository::initialize(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Content,
    )
    .unwrap();
    let history = SqliteHistoryStore::with_environment(
        temp.path().to_path_buf(),
        Arc::clone(&db),
        Arc::new(FixedClock),
        Arc::new(FixedHistoryIds),
    );
    let history_id = "history-seg-merge";
    db.with_rw_transaction(|tx| {
        tx.execute(
            "INSERT INTO history_items (id, timestamp, title) VALUES (?1, 1, 'Meeting')",
            [history_id],
        )?;
        Ok(())
    })
    .unwrap();
    let initial_segments: Vec<sona_core::transcription::transcript::TranscriptSegment> =
        serde_json::from_value(json!([
            { "id": "seg-1", "text": "hello", "start": 0.0, "end": 1.0, "isFinal": true },
            { "id": "seg-2", "text": "world", "start": 1.0, "end": 2.0, "isFinal": true }
        ]))
        .unwrap();
    HistoryMutationRepository::update_transcript(
        &history,
        HistoryUpdateTranscriptRequest {
            history_id: history_id.to_string(),
            segments: initial_segments.clone(),
        },
    )
    .unwrap();

    // Mark baseline as published on device-a so pending ops only reflect our local edit.
    // Also verify initial baseline skipped null optional fields (2 segs * 2 fields + 1 segmentOrder + history item fields).
    let pending: Vec<SyncOperation> = sync
        .load_pending_operations(SyncPresetV1::Content, 256, usize::MAX)
        .unwrap()
        .into_iter()
        .map(|mut op| {
            op.source_sequence = 1;
            op
        })
        .collect();
    assert!(
        !pending.iter().any(|op| {
            op.entity.kind == SyncEntityKind::TranscriptSegment
                && matches!(
                    &op.kind,
                    SyncOperationKind::SetField { field, value }
                        if matches!(field.as_str(), "translation" | "speaker" | "speakerAttribution")
                            && value.is_null()
                )
        }),
        "initial transcript sync should not emit null ops for unset optional segment fields"
    );
    sync.mark_segment_published(&SyncPublishedSegment {
        sequence: 1,
        cipher_hash: "h-init".to_string(),
        operations: pending,
        encrypted_bytes: 128,
    })
    .unwrap();

    // Local edits seg-1.text ONLY.
    let mut edited = initial_segments;
    edited[0].text = "hello edited locally".to_string();
    HistoryMutationRepository::update_transcript(
        &history,
        HistoryUpdateTranscriptRequest {
            history_id: history_id.to_string(),
            segments: edited,
        },
    )
    .unwrap();

    // Concurrent remote edits seg-1.translation AND seg-2.text -> ZERO conflicts!
    let mut rem_seg1_trans = field_operation(
        "op-rem-seg1-trans",
        "device-b",
        1,
        SyncEntityKind::TranscriptSegment,
        &format!("{history_id}::seg-1"),
        "translation",
        json!("你好"),
    );
    rem_seg1_trans
        .causal_context
        .observed_sequences
        .insert("device-a".to_string(), 1);
    rem_seg1_trans.version.clock.physical_ms = 20_000;

    let mut rem_seg2_text = field_operation(
        "op-rem-seg2-text",
        "device-b",
        2,
        SyncEntityKind::TranscriptSegment,
        &format!("{history_id}::seg-2"),
        "text",
        json!("world edited remotely"),
    );
    rem_seg2_text
        .causal_context
        .observed_sequences
        .insert("device-a".to_string(), 1);
    rem_seg2_text.version.clock.physical_ms = 20_000;

    let result = sync
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "h-rem".to_string(),
            operations: vec![rem_seg1_trans, rem_seg2_text],
        })
        .unwrap();
    assert_eq!(result.conflict_count, 0);

    let stored_json: String = db
        .with_connection(|c| {
            c.query_row(
                "SELECT segments FROM history_transcripts WHERE history_id = ?1",
                [history_id],
                |r| r.get(0),
            )
            .map_err(DatabaseError::QueryError)
        })
        .unwrap();
    let merged: Vec<sona_core::transcription::transcript::TranscriptSegment> =
        serde_json::from_str(&stored_json).unwrap();
    assert_eq!(merged[0].text, "hello edited locally");
    assert_eq!(merged[0].translation.as_deref(), Some("你好"));
    assert_eq!(merged[1].text, "world edited remotely");

    // Concurrent edit to SAME seg-1.text creates a single segment conflict, and KeepBoth snapshots it.
    let mut conflicting_remote = field_operation(
        "op-rem-seg1-text-conflict",
        "device-b",
        3,
        SyncEntityKind::TranscriptSegment,
        &format!("{history_id}::seg-1"),
        "text",
        json!("hello remote conflict"),
    );
    conflicting_remote.version.clock.physical_ms = 50_000;
    let conflict_res = sync
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 2,
            cipher_hash: "h-rem-2".to_string(),
            operations: vec![conflicting_remote],
        })
        .unwrap();
    assert_eq!(conflict_res.conflict_count, 1);

    let conflicts = sync.list_conflict_summaries().unwrap();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].entity.kind, SyncEntityKind::TranscriptSegment);
    sync.resolve_conflict(
        &conflicts[0].conflict_id,
        SyncConflictResolution::KeepBoth,
        60_000,
    )
    .unwrap();
    assert_eq!(sync.list_conflict_summaries().unwrap().len(), 0);

    let after_keep_both = sync
        .load_pending_operations(SyncPresetV1::Content, 256, usize::MAX)
        .unwrap();
    assert!(
        after_keep_both.iter().any(|op| {
            op.entity.kind == SyncEntityKind::TranscriptSnapshot
                && op
                    .entity
                    .id
                    .starts_with(&format!("{history_id}::sync-conflict-"))
        }),
        "KeepBoth on TranscriptSegment must enqueue TranscriptSnapshot operations for remote sync"
    );
}

#[test]
fn unified_config_adapter_syncs_portable_and_never_syncs_device() {
    use sona_core::config::{AppTheme, DeviceConfig, PortableConfig};
    use sona_sqlite::SqliteUnifiedConfigAdapter;

    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
    )
    .unwrap();
    let adapter = SqliteUnifiedConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));

    let mut device = DeviceConfig::default();
    device.general.theme = AppTheme::Dark;
    device.transcription.language = "ja".to_string();
    device.transcription.translation_language = "en".to_string();
    adapter.save_device(device).unwrap();

    let pending_after_device = sync
        .load_pending_operations(SyncPresetV1::Full, 256, usize::MAX)
        .unwrap();
    assert!(
        !pending_after_device
            .iter()
            .any(|op| op.entity.kind == SyncEntityKind::Setting),
        "save_device must never enqueue sync Setting operations: {pending_after_device:?}"
    );

    let mut portable = PortableConfig::default();
    portable.text_processing.polish_keywords = "rust,sona".to_string();
    portable.dictionary_content = "terms:\n  - Sona".to_string();
    adapter.save_portable(portable).unwrap();

    let pending_after_portable = sync
        .load_pending_operations(SyncPresetV1::Full, 256, usize::MAX)
        .unwrap();
    let setting_ids = pending_after_portable
        .iter()
        .filter(|op| op.entity.kind == SyncEntityKind::Setting)
        .map(|op| op.entity.id.as_str())
        .collect::<Vec<_>>();
    assert!(setting_ids.contains(&"app-config::polishKeywords"));
    assert!(setting_ids.contains(&"app-config::dictionaryContent"));
}

#[test]
fn remote_retired_keys_are_silently_ignored_and_legacy_envelopes_preserve_device_selections() {
    use sona_core::config::{AppAsrModelSelection, DeviceConfig, PortableConfig};
    use sona_core::ports::asr::{AsrEngine, AsrMode};
    use sona_sqlite::SqliteUnifiedConfigAdapter;

    let db = Arc::new(Database::open_in_memory().unwrap());
    let adapter = SqliteUnifiedConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));

    let mut initial_device = DeviceConfig::default();
    initial_device.transcription.language = "zh-CN".to_string();
    initial_device.transcription.translation_language = "en".to_string();
    initial_device.engine_selections.llm_active_provider = Some("local-ollama".to_string());
    initial_device.engine_selections.asr.batch = AppAsrModelSelection {
        engine: AsrEngine::Local,
        mode: AsrMode::Batch,
        model_id: None,
        model_path: "C:\\models\\sherpa".to_string(),
        provider_id: None,
        profile_id: None,
    };
    adapter.save_device(initial_device).unwrap();

    let mut initial_portable = PortableConfig::default();
    initial_portable.llm_catalog.custom_providers = json!({
        "local-gw": {
            "id": "local-gw",
            "name": "Local Gateway",
            "apiHost": "http://127.0.0.1:11434/v1"
        }
    });
    adapter.save_portable(initial_portable).unwrap();

    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
    )
    .unwrap();

    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-b".to_string(),
        sequence: 1,
        cipher_hash: "hash-legacy-and-retired".to_string(),
        operations: vec![
            field_operation(
                "op-retired-lang",
                "device-b",
                1,
                SyncEntityKind::Setting,
                "app-config::language",
                "value",
                json!("fr"),
            ),
            field_operation(
                "op-retired-asr-sel",
                "device-b",
                2,
                SyncEntityKind::Setting,
                "app-config::asr.selections",
                "value",
                json!({ "batch": { "engine": "online", "provider": "deepgram" } }),
            ),
            field_operation(
                "op-retired-llm-sel",
                "device-b",
                3,
                SyncEntityKind::Setting,
                "app-config::llm.activeSelection",
                "value",
                json!({ "activeProvider": "openai" }),
            ),
            field_operation(
                "op-legacy-asr-env",
                "device-b",
                4,
                SyncEntityKind::Setting,
                "app-config::asr",
                "value",
                json!({
                    "selections": { "batch": { "engine": "online", "mode": "batch", "providerId": "deepgram" } },
                    "providers": {
                        "online": {
                            "deepgram": { "model": "nova-2", "apiKey": "remote-secret-ignored" }
                        }
                    }
                }),
            ),
            field_operation(
                "op-legacy-llm-env",
                "device-b",
                5,
                SyncEntityKind::Setting,
                "app-config::llmSettings",
                "value",
                json!({
                    "activeProvider": "openai",
                    "providers": {
                        "openai": { "apiHost": "https://api.openai.com/v1", "apiKey": "remote-llm-secret" }
                    },
                    "customProviders": {
                        "remote-cloud": {
                            "id": "remote-cloud",
                            "name": "Remote Cloud",
                            "apiHost": "https://llm.example.com/v1"
                        }
                    }
                }),
            ),
        ],
    })
    .unwrap();

    let loaded_device = adapter.load_device().unwrap();
    assert_eq!(loaded_device.transcription.language, "zh-CN");
    assert_eq!(loaded_device.transcription.translation_language, "en");
    assert_eq!(
        loaded_device
            .engine_selections
            .llm_active_provider
            .as_deref(),
        Some("local-ollama")
    );
    assert_eq!(
        loaded_device.engine_selections.asr.batch.engine,
        AsrEngine::Local
    );
    assert_eq!(
        loaded_device.engine_selections.asr.batch.model_path,
        "C:\\models\\sherpa"
    );

    let loaded_portable = adapter.load_portable().unwrap();
    assert_eq!(
        loaded_portable
            .asr_providers
            .online
            .get("deepgram")
            .and_then(|p| p.model.as_deref()),
        Some("nova-2")
    );
    assert!(loaded_portable.llm_catalog.providers.contains_key("openai"));
    assert!(
        loaded_portable
            .llm_catalog
            .custom_providers
            .get("local-gw")
            .is_some()
    );
    assert!(
        loaded_portable
            .llm_catalog
            .custom_providers
            .get("remote-cloud")
            .is_some()
    );
}

#[test]
fn local_dictionary_content_edit_reconciles_unified_sets_in_single_tx_and_preserves_custom_sets() {
    use sona_core::config::PortableConfig;
    use sona_core::vocabulary::{UNIFIED_HOTWORDS_SET_ID, UNIFIED_REPLACEMENTS_SET_ID};
    use sona_sqlite::SqliteUnifiedConfigAdapter;

    let db = Arc::new(Database::open_in_memory().unwrap());
    let app_adapter = SqliteAppConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));
    app_adapter
        .save_config(&json!({
            "hotwordSets": [
                {
                    "id": "custom-hw",
                    "name": "Custom Hotwords",
                    "enabled": true,
                    "rules": [{ "id": "chw-1", "text": "ExtraWord" }]
                }
            ],
            "textReplacementSets": [
                {
                    "id": "custom-rep",
                    "name": "Custom Replacements",
                    "enabled": true,
                    "ignoreCase": true,
                    "rules": [{ "id": "crep-1", "from": "sona", "to": "Sona" }]
                }
            ]
        }))
        .unwrap();

    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-dict-local",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    // Clear initial seed baseline outbox so we inspect only the incremental dictionary edit
    db.with_rw_transaction(|tx| {
        tx.execute("DELETE FROM sync_outbox", [])?;
        Ok(())
    })
    .unwrap();

    let unified = SqliteUnifiedConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));
    let portable = PortableConfig {
        dictionary_content: "# Header\n- DeepSeek :2.0\n- k8s -> Kubernetes\n\nprojects:\n  Voice Typing (id:voice-typing):\n    - DictationOnly\n"
            .to_string(),
        ..Default::default()
    };
    unified.save_portable(portable).unwrap();

    let state = app_adapter.load_config().unwrap().unwrap();
    let hw_sets = state["hotwordSets"].as_array().unwrap();
    assert_eq!(hw_sets.len(), 2);
    assert_eq!(hw_sets[0]["id"], UNIFIED_HOTWORDS_SET_ID);
    assert_eq!(hw_sets[0]["rules"][0]["text"], "DeepSeek :2.0");
    assert_eq!(hw_sets[1]["id"], "custom-hw");

    let rep_sets = state["textReplacementSets"].as_array().unwrap();
    assert_eq!(rep_sets.len(), 2);
    assert_eq!(rep_sets[0]["id"], UNIFIED_REPLACEMENTS_SET_ID);
    assert_eq!(rep_sets[0]["rules"][0]["from"], "k8s");
    assert_eq!(rep_sets[0]["rules"][0]["to"], "Kubernetes");
    assert_eq!(rep_sets[1]["id"], "custom-rep");

    let pending = sync
        .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
        .unwrap();
    assert!(
        pending
            .iter()
            .any(|op| op.entity.kind == SyncEntityKind::Setting
                && op.entity.id == "app-config::dictionaryContent")
    );
    assert!(
        pending
            .iter()
            .any(|op| op.entity.kind == SyncEntityKind::VocabularySet
                && op.entity.id == "hotword::unified-hotwords")
    );
    assert!(pending.iter().any(|op| {
        op.entity.kind == SyncEntityKind::VocabularyRule
            && op
                .entity
                .id
                .starts_with("text_replacement::unified-replacements::")
    }));
}

#[test]
fn remote_dictionary_content_batch_rebuilds_unified_sets_without_writing_outbox() {
    use sona_sqlite::SqliteUnifiedConfigAdapter;

    let db = Arc::new(Database::open_in_memory().unwrap());
    let app_adapter = SqliteAppConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));
    app_adapter
        .save_config(&json!({
            "dictionaryContent": "- StaleGlobal",
            "hotwordSets": [
                {
                    "id": "custom-hw",
                    "name": "Custom",
                    "enabled": true,
                    "rules": [{ "id": "c1", "text": "KeepCustom" }]
                }
            ]
        }))
        .unwrap();

    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-dict-remote",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    db.with_rw_transaction(|tx| {
        tx.execute("DELETE FROM sync_outbox", [])?;
        Ok(())
    })
    .unwrap();

    let mut op_dict = field_operation(
        "op-dict-1",
        "device-b",
        1,
        SyncEntityKind::Setting,
        "app-config::dictionaryContent",
        "value",
        json!("- RemoteWord :1.5\n- foo -> bar\n\nprojects:\n  Client (id:p1):\n    - ProjectOnly"),
    );
    op_dict.version.clock.physical_ms = 10_000;
    let mut op_hw_set = field_operation(
        "op-hw-set",
        "device-b",
        2,
        SyncEntityKind::VocabularySet,
        "hotword::unified-hotwords",
        "name",
        json!("Unified Hotwords"),
    );
    op_hw_set.version.clock.physical_ms = 10_000;
    let mut op_hw_rule = field_operation(
        "op-hw-rule",
        "device-b",
        3,
        SyncEntityKind::VocabularyRule,
        "hotword::unified-hotwords::hw_0",
        "text",
        json!("ShouldBeOverriddenByDict"),
    );
    op_hw_rule.version.clock.physical_ms = 10_000;

    sync.apply_remote_segments_batch(
        &SyncScopeConfig::from_preset(SyncPresetV1::Standard),
        &[SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "hash-dict-authoritative".to_string(),
            operations: vec![op_dict, op_hw_set, op_hw_rule],
        }],
    )
    .unwrap();

    let unified = SqliteUnifiedConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));
    let portable = unified.load_portable().unwrap();
    assert!(portable.dictionary_content.contains("- RemoteWord :1.5"));

    let state = app_adapter.load_config().unwrap().unwrap();
    let hw_sets = state["hotwordSets"].as_array().unwrap();
    let unified_hw = hw_sets
        .iter()
        .find(|s| s["id"] == "unified-hotwords")
        .unwrap();
    assert_eq!(unified_hw["rules"].as_array().unwrap().len(), 1);
    assert_eq!(unified_hw["rules"][0]["text"], "RemoteWord :1.5");
    assert!(hw_sets.iter().any(|s| s["id"] == "custom-hw"));

    let rep_sets = state["textReplacementSets"].as_array().unwrap();
    let unified_rep = rep_sets
        .iter()
        .find(|s| s["id"] == "unified-replacements")
        .unwrap();
    assert_eq!(unified_rep["rules"][0]["from"], "foo");
    assert_eq!(unified_rep["rules"][0]["to"], "bar");

    let pending = sync
        .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
        .unwrap();
    assert!(
        pending.is_empty(),
        "remote dictionary reconciliation must not re-enqueue sync_outbox: {pending:?}"
    );
}

#[test]
fn remote_legacy_vocabulary_batch_merges_into_dictionary_preserving_comments_and_projects() {
    use sona_sqlite::SqliteUnifiedConfigAdapter;

    let db = Arc::new(Database::open_in_memory().unwrap());
    let unified = SqliteUnifiedConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));
    let initial_portable = sona_core::config::PortableConfig {
        dictionary_content: "\
# My Personal Header
- OldLocalWord

# Project Specific Terms & Replacements
projects:
  Voice Typing (id:voice-typing):
    - DictationTerm
  Mobile (id:p1):
    # Project note
    - Compose"
            .to_string(),
        ..Default::default()
    };
    unified.save_portable(initial_portable).unwrap();

    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-dict-legacy",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    db.with_rw_transaction(|tx| {
        tx.execute("DELETE FROM sync_outbox", [])?;
        Ok(())
    })
    .unwrap();

    let mut op_vset = field_operation(
        "op-vset-hw",
        "legacy-device",
        1,
        SyncEntityKind::VocabularySet,
        "hotword::unified-hotwords",
        "enabled",
        json!(true),
    );
    op_vset.version.clock.physical_ms = 10_000;
    let mut op_vrule = field_operation(
        "op-vrule-hw",
        "legacy-device",
        2,
        SyncEntityKind::VocabularyRule,
        "hotword::unified-hotwords::hw_0",
        "text",
        json!("LegacySyncedWord"),
    );
    op_vrule.version.clock.physical_ms = 10_000;

    sync.apply_remote_segments_batch(
        &SyncScopeConfig::from_preset(SyncPresetV1::Standard),
        &[SyncRemoteSegment {
            device_id: "legacy-device".to_string(),
            sequence: 1,
            cipher_hash: "hash-legacy-vocab".to_string(),
            operations: vec![op_vset, op_vrule],
        }],
    )
    .unwrap();

    let updated = unified.load_portable().unwrap();
    assert!(updated.dictionary_content.contains("# My Personal Header"));
    assert!(updated.dictionary_content.contains("- LegacySyncedWord"));
    assert!(!updated.dictionary_content.contains("- OldLocalWord"));
    assert!(
        updated
            .dictionary_content
            .contains("Voice Typing (id:voice-typing):")
    );
    assert!(updated.dictionary_content.contains("    - DictationTerm"));
    assert!(
        updated
            .dictionary_content
            .contains("  Mobile (id:p1):\n    # Project note\n    - Compose")
    );

    let pending = sync
        .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
        .unwrap();
    assert!(
        pending.is_empty(),
        "legacy remote vocabulary reconciliation must not enqueue sync_outbox: {pending:?}"
    );
}

#[test]
fn clearing_optional_portable_fields_records_and_applies_sync_clears_without_seeding_empty_defaults()
 {
    use sona_core::config::PortableConfig;
    use sona_sqlite::SqliteUnifiedConfigAdapter;

    let db_a = Arc::new(Database::open_in_memory().unwrap());
    let db_b = Arc::new(Database::open_in_memory().unwrap());
    let unified_a = SqliteUnifiedConfigAdapter::new(Arc::clone(&db_a), Arc::new(FixedClock));
    let unified_b = SqliteUnifiedConfigAdapter::new(Arc::clone(&db_b), Arc::new(FixedClock));

    // Seed vault A with an empty default config: optional unset fields must not emit null ops.
    let scope = SyncScopeConfig::from_preset(SyncPresetV1::Full);
    let sync_a = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db_a),
        Arc::new(FixedClock),
        "vault-clear",
        "device-a",
        SyncPresetV1::Full,
        &scope,
    )
    .unwrap();
    let initial_ops = sync_a
        .load_pending_operations(SyncPresetV1::Full, 256, usize::MAX)
        .unwrap();
    for entity_id in [
        "app-config::polishContext",
        "app-config::polishScenario",
        "app-config::activeMediaServerId",
        "app-config::dictionaryContent",
    ] {
        assert!(
            !initial_ops.iter().any(|op| op.entity.id == entity_id),
            "unset default should not seed sync op for {entity_id}"
        );
    }
    db_a.with_rw_transaction(|tx| {
        tx.execute("DELETE FROM sync_outbox", [])?;
        Ok(())
    })
    .unwrap();

    // Populate optional portable fields on A and apply to B.
    let mut populated = PortableConfig::default();
    populated.text_processing.polish_context = Some("sprint".to_string());
    populated.text_processing.polish_scenario = Some("meeting".to_string());
    populated
        .media_servers
        .servers
        .push(sona_core::config::MediaServerMetadata {
            id: "srv-1".to_string(),
            name: "Home".to_string(),
            server_type: sona_core::config::MediaServerType::Emby,
            server_url: "https://emby.local".to_string(),
            username: None,
            admin_user_id: None,
            allow_invalid_certs: false,
            stream_mode: Default::default(),
            created_at: 0,
            updated_at: 0,
        });
    populated.media_servers.active_media_server_id = Some("srv-1".to_string());
    populated.dictionary_content = "- Sona\n- k8s -> Kubernetes".to_string();
    unified_a.save_portable(populated.clone()).unwrap();

    let ops_populate = sync_a
        .load_pending_operations(SyncPresetV1::Full, 256, usize::MAX)
        .unwrap();
    let sync_b = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db_b),
        Arc::new(FixedClock),
        "vault-clear",
        "device-b",
        SyncPresetV1::Full,
        &scope,
    )
    .unwrap();
    db_b.with_rw_transaction(|tx| {
        tx.execute("DELETE FROM sync_outbox", [])?;
        Ok(())
    })
    .unwrap();
    sync_b
        .apply_remote_segments_batch(
            &scope,
            &[SyncRemoteSegment {
                device_id: "device-a".to_string(),
                sequence: 1,
                cipher_hash: "hash-pop".to_string(),
                operations: ops_populate,
            }],
        )
        .unwrap();
    let loaded_b = unified_b.load_portable().unwrap();
    assert_eq!(
        loaded_b.text_processing.polish_context.as_deref(),
        Some("sprint")
    );
    assert_eq!(
        loaded_b.media_servers.active_media_server_id.as_deref(),
        Some("srv-1")
    );
    assert!(loaded_b.dictionary_content.contains("- Sona"));

    db_a.with_rw_transaction(|tx| {
        tx.execute("DELETE FROM sync_outbox", [])?;
        Ok(())
    })
    .unwrap();

    // Clear all optional portable fields on A and ensure clears sync to B cleanly.
    let mut cleared = populated;
    cleared.text_processing.polish_context = None;
    cleared.text_processing.polish_scenario = None;
    cleared.media_servers.active_media_server_id = None;
    cleared.dictionary_content.clear();
    unified_a.save_portable(cleared).unwrap();

    let ops_clear = sync_a
        .load_pending_operations(SyncPresetV1::Full, 256, usize::MAX)
        .unwrap();
    for entity_id in [
        "app-config::polishContext",
        "app-config::polishScenario",
        "app-config::activeMediaServerId",
        "app-config::dictionaryContent",
    ] {
        assert!(
            ops_clear.iter().any(|op| op.entity.id == entity_id),
            "expected clear sync op for {entity_id}, got: {ops_clear:?}"
        );
    }

    sync_b
        .apply_remote_segments_batch(
            &scope,
            &[SyncRemoteSegment {
                device_id: "device-a".to_string(),
                sequence: 2,
                cipher_hash: "hash-clear".to_string(),
                operations: ops_clear,
            }],
        )
        .unwrap();
    let after_b = unified_b.load_portable().unwrap();
    assert_eq!(after_b.text_processing.polish_context, None);
    assert_eq!(after_b.text_processing.polish_scenario, None);
    assert_eq!(after_b.media_servers.active_media_server_id, None);
    assert_eq!(after_b.dictionary_content, "");
}

#[test]
fn save_config_reconciles_dictionary_content_into_library_when_unified_sets_are_unchanged() {
    use sona_core::config::{AppConfigStore, PortableConfig};
    use sona_sqlite::{SqliteConfigStore, SqliteUnifiedConfigAdapter};

    let db = Arc::new(Database::open_in_memory().unwrap());
    let unified = SqliteUnifiedConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));
    let app_cfg = sona_sqlite::SqliteAppConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));

    let initial_portable = PortableConfig {
        dictionary_content: "- InitialWord\n- old -> new".to_string(),
        ..Default::default()
    };
    unified.save_portable(initial_portable).unwrap();

    let mut snapshot = app_cfg.load_config().unwrap().unwrap();
    // Simulate caller saving full config with updated dictionaryContent while carrying older unified sets
    snapshot["dictionaryContent"] = json!("- UpdatedWord\n- a -> b");
    app_cfg.save_config(&snapshot).unwrap();

    let reloaded_state = SqliteConfigStore::new(Arc::clone(&db))
        .load_state()
        .unwrap()
        .unwrap();
    let unified_hw = reloaded_state
        .library
        .hotword_sets
        .iter()
        .find(|s| s.id == sona_core::vocabulary::UNIFIED_HOTWORDS_SET_ID)
        .unwrap();
    assert_eq!(unified_hw.rules.len(), 1);
    assert_eq!(unified_hw.rules[0].text, "UpdatedWord");
    let unified_rep = reloaded_state
        .library
        .text_replacement_sets
        .iter()
        .find(|s| s.id == sona_core::vocabulary::UNIFIED_REPLACEMENTS_SET_ID)
        .unwrap();
    assert_eq!(unified_rep.rules.len(), 1);
    assert_eq!(unified_rep.rules[0].from, "a");
    assert_eq!(unified_rep.rules[0].to, "b");
}

#[test]
fn scope_expansion_preserves_active_media_server_and_batch_reconcile_respects_hlc_order() {
    use sona_core::sync::{HybridLogicalClock, SyncApplicationRepository, SyncVersion};
    use sona_sqlite::SqliteUnifiedConfigAdapter;

    let make_op = |op_id: &str,
                   dev_id: &str,
                   seq: u64,
                   physical_ms: u64,
                   logical: u32,
                   kind: SyncEntityKind,
                   entity_id: &str,
                   field: &str,
                   value: serde_json::Value| SyncOperation {
        operation_id: op_id.to_string(),
        source_device_id: dev_id.to_string(),
        source_sequence: seq,
        causal_context: SyncCausalContext::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms,
                logical,
            },
            device_id: dev_id.to_string(),
            operation_id: op_id.to_string(),
        },
        entity: SyncEntityKey {
            kind,
            id: entity_id.to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: field.to_string(),
            value,
        },
    };

    let db = Arc::new(Database::open_in_memory().unwrap());
    let content_only_scope = SyncScopeConfig::from_preset(SyncPresetV1::Content);
    let full_scope = SyncScopeConfig::from_preset(SyncPresetV1::Full);
    let repo = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "vault-a",
        "device-local",
        SyncPresetV1::Content,
        &content_only_scope,
    )
    .unwrap();

    // Pull activeMediaServerId and mediaServers while media_servers scope is disabled,
    // then expand scope to Full and verify activeMediaServerId survives.
    repo.runtime_repository()
        .apply_remote_segments_batch(
            &content_only_scope,
            &[
                SyncRemoteSegment {
                    device_id: "device-b".to_string(),
                    sequence: 1,
                    cipher_hash: "h1".to_string(),
                    operations: vec![make_op(
                        "op-active",
                        "device-b",
                        1,
                        100,
                        0,
                        SyncEntityKind::Setting,
                        "app-config::activeMediaServerId",
                        "value",
                        json!("srv-1"),
                    )],
                },
                SyncRemoteSegment {
                    device_id: "device-b".to_string(),
                    sequence: 2,
                    cipher_hash: "h2".to_string(),
                    operations: vec![make_op(
                        "op-servers",
                        "device-b",
                        1,
                        101,
                        0,
                        SyncEntityKind::Setting,
                        "app-config::mediaServers",
                        "value",
                        json!([{
                            "id": "srv-1",
                            "name": "Emby",
                            "serverType": "emby",
                            "serverUrl": "https://emby.example.com"
                        }]),
                    )],
                },
            ],
        )
        .unwrap();

    repo.update_scope_non_destructive(&full_scope).unwrap();
    let unified = SqliteUnifiedConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));
    let portable_after_expand = unified.load_portable().unwrap();
    assert_eq!(
        portable_after_expand
            .media_servers
            .active_media_server_id
            .as_deref(),
        Some("srv-1")
    );

    // Multi-segment batch where legacy VocabularyRule has newer HLC than dictionaryContent:
    // the newer Library change must win and update dictionaryContent rather than reverting.
    repo.runtime_repository()
        .apply_remote_segments_batch(
            &full_scope,
            &[
                SyncRemoteSegment {
                    device_id: "device-b".to_string(),
                    sequence: 3,
                    cipher_hash: "h3".to_string(),
                    operations: vec![make_op(
                        "op-dict",
                        "device-b",
                        1,
                        200,
                        0,
                        SyncEntityKind::Setting,
                        "app-config::dictionaryContent",
                        "value",
                        json!("- OlderTerm"),
                    )],
                },
                SyncRemoteSegment {
                    device_id: "device-c".to_string(),
                    sequence: 1,
                    cipher_hash: "h4".to_string(),
                    operations: vec![
                        make_op(
                            "op-hw-set",
                            "device-c",
                            1,
                            300,
                            0,
                            SyncEntityKind::VocabularySet,
                            "hotword::unified-hotwords",
                            "name",
                            json!("Unified Hotwords"),
                        ),
                        make_op(
                            "op-hw-rule",
                            "device-c",
                            2,
                            300,
                            1,
                            SyncEntityKind::VocabularyRule,
                            "hotword::unified-hotwords::hw_0",
                            "text",
                            json!("NewerLegacyWord"),
                        ),
                    ],
                },
            ],
        )
        .unwrap();

    let portable_after_batch = unified.load_portable().unwrap();
    assert!(
        portable_after_batch
            .dictionary_content
            .contains("NewerLegacyWord")
    );
    assert!(
        !portable_after_batch
            .dictionary_content
            .contains("OlderTerm")
    );
}

#[test]
fn saving_device_on_fresh_db_preserves_seeded_online_asr_providers() {
    use sona_sqlite::SqliteUnifiedConfigAdapter;

    let db = Arc::new(Database::open_in_memory().unwrap());
    let unified = SqliteUnifiedConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));

    let mut device = unified.load_device().unwrap();
    device.general.theme = sona_core::config::AppTheme::Dark;
    unified.save_device(device).unwrap();

    let portable = unified.load_portable().unwrap();
    assert!(
        !portable.asr_providers.online.is_empty(),
        "saving device config on fresh DB must preserve seeded online ASR providers"
    );
}

#[test]
fn invalid_remote_setting_payload_does_not_deadlock_sync_cursor() {
    use sona_core::sync::SyncApplicationRepository;

    let make_op = |op_id: &str,
                   dev_id: &str,
                   seq: u64,
                   physical_ms: u64,
                   logical: u32,
                   kind: SyncEntityKind,
                   entity_id: &str,
                   field: &str,
                   value: serde_json::Value| SyncOperation {
        operation_id: op_id.to_string(),
        source_device_id: dev_id.to_string(),
        source_sequence: seq,
        causal_context: SyncCausalContext::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms,
                logical,
            },
            device_id: dev_id.to_string(),
            operation_id: op_id.to_string(),
        },
        entity: SyncEntityKey {
            kind,
            id: entity_id.to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: field.to_string(),
            value,
        },
    };

    let db = Arc::new(Database::open_in_memory().unwrap());
    let full_scope = SyncScopeConfig::from_preset(SyncPresetV1::Full);
    let repo = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
        &full_scope,
    )
    .unwrap();

    repo.runtime_repository()
        .apply_remote_segments_batch(
            &full_scope,
            &[SyncRemoteSegment {
                device_id: "device-b".to_string(),
                sequence: 1,
                cipher_hash: "h-bad".to_string(),
                operations: vec![make_op(
                    "op-bad-setting",
                    "device-b",
                    1,
                    500,
                    0,
                    SyncEntityKind::Setting,
                    "app-config::summaryEnabled",
                    "value",
                    json!("not-a-boolean"),
                )],
            }],
        )
        .unwrap();

    let cursor: i64 = db
        .with_connection(|connection| {
            connection
                .query_row(
                    "SELECT sequence FROM sync_device_cursors WHERE device_id = 'device-b'",
                    [],
                    |row| row.get(0),
                )
                .map_err(DatabaseError::from)
        })
        .unwrap();
    assert_eq!(cursor, 1);
}

#[test]
fn change_preset_between_standard_and_full_seeds_and_excludes_media_servers() {
    use sona_sqlite::SqliteUnifiedConfigAdapter;

    let db = Arc::new(Database::open_in_memory().unwrap());
    let unified = SqliteUnifiedConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));
    let mut portable = unified.load_portable().unwrap();
    portable
        .media_servers
        .servers
        .push(sona_core::config::MediaServerMetadata {
            id: "srv-1".to_string(),
            name: "Emby".to_string(),
            server_type: sona_core::config::MediaServerType::Emby,
            server_url: "https://emby.local".to_string(),
            username: None,
            admin_user_id: None,
            allow_invalid_certs: false,
            stream_mode: Default::default(),
            created_at: 0,
            updated_at: 0,
        });
    unified.save_portable(portable).unwrap();

    let repo = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    repo.change_preset(SyncPresetV1::Full, false).unwrap();

    let full_pending = repo
        .load_pending_operations(SyncPresetV1::Full, 256, usize::MAX)
        .unwrap();
    assert!(
        full_pending
            .iter()
            .any(|op| op.entity.id == "app-config::mediaServers"),
        "upgrading Standard -> Full must seed mediaServers"
    );

    let tombstones = repo.change_preset(SyncPresetV1::Standard, true).unwrap();
    assert!(tombstones >= 1);
    let standard_pending = repo
        .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
        .unwrap();
    assert!(standard_pending.iter().any(|op| {
        op.entity.id == "app-config::mediaServers"
            && matches!(op.kind, SyncOperationKind::DeleteEntity)
    }));
}

#[test]
fn same_device_same_ms_dictionary_and_unified_vocab_prefers_dictionary_content() {
    use sona_core::config::AppConfigStore;
    use sona_core::sync::SyncApplicationRepository;
    use sona_sqlite::{SqliteConfigStore, SqliteUnifiedConfigAdapter};

    let make_op = |op_id: &str,
                   dev_id: &str,
                   seq: u64,
                   physical_ms: u64,
                   logical: u32,
                   kind: SyncEntityKind,
                   entity_id: &str,
                   field: &str,
                   value: serde_json::Value| SyncOperation {
        operation_id: op_id.to_string(),
        source_device_id: dev_id.to_string(),
        source_sequence: seq,
        causal_context: SyncCausalContext::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms,
                logical,
            },
            device_id: dev_id.to_string(),
            operation_id: op_id.to_string(),
        },
        entity: SyncEntityKey {
            kind,
            id: entity_id.to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: field.to_string(),
            value,
        },
    };

    let db = Arc::new(Database::open_in_memory().unwrap());
    let full_scope = SyncScopeConfig::from_preset(SyncPresetV1::Full);
    let repo = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
        &full_scope,
    )
    .unwrap();

    // Simulate a single save batch from device-b where `dictionaryContent` has logical 0
    // and derived `unified-hotwords` has logical 1 at the exact same physical_ms.
    // Even if `unified-hotwords` has a stale empty state, `dictionaryContent` must win.
    repo.runtime_repository()
        .apply_remote_segments_batch(
            &full_scope,
            &[SyncRemoteSegment {
                device_id: "device-b".to_string(),
                sequence: 1,
                cipher_hash: "h-same-ms".to_string(),
                operations: vec![
                    make_op(
                        "op-dict",
                        "device-b",
                        1,
                        700,
                        0,
                        SyncEntityKind::Setting,
                        "app-config::dictionaryContent",
                        "value",
                        json!(
                            "- AuthoritativeTerm\n\nprojects:\n  Mobile (id:p1):\n    - ScopedTerm"
                        ),
                    ),
                    make_op(
                        "op-hw-set",
                        "device-b",
                        2,
                        700,
                        1,
                        SyncEntityKind::VocabularySet,
                        "hotword::unified-hotwords",
                        "name",
                        json!("Unified Hotwords"),
                    ),
                ],
            }],
        )
        .unwrap();

    let unified = SqliteUnifiedConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));
    let portable = unified.load_portable().unwrap();
    assert!(portable.dictionary_content.contains("AuthoritativeTerm"));
    let store = SqliteConfigStore::new(Arc::clone(&db));
    let state = store.load_state().unwrap().unwrap();
    assert_eq!(
        state.library.hotword_sets[0].rules[0].text,
        "AuthoritativeTerm"
    );
}

#[test]
fn record_credential_envelope_changes_with_timestamps_uses_record_time_clamped_to_now() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let repo = RealSqliteSyncRepository::initialize(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "device-a",
        "vault-a",
        SyncPresetV1::Full,
    )
    .unwrap();

    repo.record_credential_envelope_changes_with_timestamps(
        &[
            (
                "llm_provider::openai".to_string(),
                "env-older".to_string(),
                1_234,
            ),
            (
                "llm_provider::anthropic".to_string(),
                "env-future".to_string(),
                9_999,
            ),
        ],
        &[],
        5_000,
    )
    .unwrap();

    let pending = repo
        .load_pending_operations(SyncPresetV1::Full, 32, usize::MAX)
        .unwrap();
    let openai_op = pending
        .iter()
        .find(|op| op.entity.id == "llm_provider::openai")
        .unwrap();
    let anthropic_op = pending
        .iter()
        .find(|op| op.entity.id == "llm_provider::anthropic")
        .unwrap();
    assert_eq!(openai_op.version.clock.physical_ms, 1_234);
    assert_eq!(anthropic_op.version.clock.physical_ms, 5_000);
}

#[test]
fn change_preset_content_to_full_materializes_cached_remote_config_versions() {
    use sona_sqlite::SqliteUnifiedConfigAdapter;

    let db = Arc::new(Database::open_in_memory().unwrap());
    let content_scope = SyncScopeConfig::from_preset(SyncPresetV1::Content);
    let repo = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "device-a",
        "vault-a",
        SyncPresetV1::Content,
        &content_scope,
    )
    .unwrap();

    let remote_op = SyncOperation {
        operation_id: "op-remote-preset".to_string(),
        source_device_id: "device-b".to_string(),
        source_sequence: 1,
        causal_context: SyncCausalContext::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 800,
                logical: 0,
            },
            device_id: "device-b".to_string(),
            operation_id: "op-remote-preset".to_string(),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::Setting,
            id: "app-config::polishPresetId".to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: "value".to_string(),
            value: json!("meeting"),
        },
    };
    repo.apply_remote_segment_with_scope(
        &content_scope,
        &SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "h-preset".to_string(),
            operations: vec![remote_op],
        },
    )
    .unwrap();

    // Expanding Content -> Full must materialize previously cached remote setting instead
    // of overwriting it with the local default.
    repo.change_preset(SyncPresetV1::Full, false).unwrap();

    let unified = SqliteUnifiedConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));
    let portable = unified.load_portable().unwrap();
    assert_eq!(portable.text_processing.polish_preset_id, "meeting");
}

#[test]
fn change_preset_from_custom_scope_checks_shrink() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let mut custom_scope = SyncScopeConfig::from_preset(SyncPresetV1::Standard);
    custom_scope.media_servers = true;
    let repo = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
        &custom_scope,
    )
    .unwrap();

    repo.validate_preset_change(SyncPresetV1::Standard, false)
        .unwrap_err();
    repo.validate_preset_change(SyncPresetV1::Standard, true)
        .unwrap();
    assert!(repo.change_preset(SyncPresetV1::Standard, false).is_err());
    repo.change_preset(SyncPresetV1::Standard, true).unwrap();
}

#[test]
fn scope_disable_edit_then_re_enable_pushes_local_edit_and_skips_applied_remote() {
    use sona_core::sync::SyncApplicationRepository;
    use sona_sqlite::SqliteUnifiedConfigAdapter;

    let db = Arc::new(Database::open_in_memory().unwrap());
    let full_scope = SyncScopeConfig::from_preset(SyncPresetV1::Full);
    let repo = RealSqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(FixedClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Full,
        &full_scope,
    )
    .unwrap();

    let remote_op = SyncOperation {
        operation_id: "op-remote-kw".to_string(),
        source_device_id: "device-b".to_string(),
        source_sequence: 1,
        causal_context: SyncCausalContext::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 1_000,
                logical: 0,
            },
            device_id: "device-b".to_string(),
            operation_id: "op-remote-kw".to_string(),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::Setting,
            id: "app-config::polishKeywords".to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: "value".to_string(),
            value: json!("remote-v1"),
        },
    };
    repo.apply_remote_segment_with_scope(
        &full_scope,
        &SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "h-kw".to_string(),
            operations: vec![remote_op],
        },
    )
    .unwrap();

    let mut shrunk = full_scope;
    shrunk.templates_and_prompts = false;
    repo.update_scope(&shrunk).unwrap();

    let unified = SqliteUnifiedConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock));
    let mut portable = unified.load_portable().unwrap();
    portable.text_processing.polish_keywords = "local-edited".to_string();
    unified.save_portable(portable).unwrap();

    repo.update_scope(&full_scope).unwrap();

    let portable_after = unified.load_portable().unwrap();
    assert_eq!(
        portable_after.text_processing.polish_keywords,
        "local-edited"
    );

    let pending = repo
        .runtime_repository()
        .load_pending_operations(SyncPresetV1::Full, 256, usize::MAX)
        .unwrap();
    assert!(pending.iter().any(|op| {
        op.entity.id == "app-config::polishKeywords"
            && matches!(
                &op.kind,
                SyncOperationKind::SetField { value, .. } if value == &json!("local-edited")
            )
    }));
}

#[test]
fn partial_delete_entity_converges_and_use_conflicting_preserves_live_sibling_field() {
    use sona_core::project::ProjectUpdateInput;

    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    let adapter = SqliteProjectAdapter::new(
        Arc::clone(&db),
        Arc::new(FixedProjectId("proj-partial".to_string())),
        Arc::new(FixedClock),
    );
    adapter
        .create_project(ProjectCreateInput {
            name: "Initial Name".to_string(),
            description: Some("Beaten Desc".to_string()),
            icon: None,
            color: Some("#112233".to_string()),
            pipeline: None,
        })
        .unwrap();

    // Advance only `name` beyond the incoming remote DeleteEntity timestamp (8_000).
    let clock = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(9_500));
    struct AtomicClock(std::sync::Arc<std::sync::atomic::AtomicU64>);
    impl ClockPort for AtomicClock {
        fn now_ms(&self) -> Result<u64, sona_core::ports::time::ClockError> {
            Ok(self.0.load(std::sync::atomic::Ordering::SeqCst))
        }
    }
    let later_adapter = SqliteProjectAdapter::new(
        Arc::clone(&db),
        Arc::new(FixedProjectId("proj-partial".to_string())),
        Arc::new(AtomicClock(clock)),
    );
    later_adapter
        .update_project(
            "proj-partial",
            ProjectUpdateInput {
                name: Some("Live New Name".to_string()),
                ..Default::default()
            },
        )
        .unwrap();

    // Mark only `name` as having causally observed device-b seq 1 so `name` beats remote
    // DeleteEntity while beaten sibling fields (`description`, `color`) get cleared.
    db.with_rw_transaction(|tx| {
        let op_json: String = tx.query_row(
            "SELECT operation_json FROM sync_entity_versions
             WHERE entity_kind = '\"project\"' AND entity_id = 'proj-partial' AND field_name = 'name'",
            [],
            |row| row.get(0),
        )?;
        let mut op: SyncOperation = serde_json::from_str(&op_json).unwrap();
        op.causal_context.observed_sequences.insert("device-b".to_string(), 1);
        let updated_json = serde_json::to_string(&op).unwrap();
        tx.execute(
            "UPDATE sync_entity_versions SET operation_json = ?1
             WHERE entity_kind = '\"project\"' AND entity_id = 'proj-partial' AND field_name = 'name'",
            [updated_json],
        )?;
        Ok(())
    })
    .unwrap();

    let mut remote_delete = delete_operation(
        "op-del-partial",
        "device-b",
        1,
        SyncEntityKind::Project,
        "proj-partial",
    );
    remote_delete.version.clock.physical_ms = 8_000;
    let applied = sync
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "h-del-partial".to_string(),
            operations: vec![remote_delete],
        })
        .unwrap();
    assert_eq!(applied.conflict_count, 0);
    assert_eq!(applied.applied_operation_count, 1);

    // Partial convergence keeps the winning live field while clearing beaten description/color.
    let surviving = adapter.list_projects().unwrap();
    assert_eq!(surviving.len(), 1);
    assert_eq!(surviving[0].name, "Live New Name");
    assert_eq!(surviving[0].description, "");
    assert_eq!(surviving[0].color, None);

    // A second DeleteVsWrite entity where sibling description is edited live after conflict capture:
    // resolving `name` to UseConflicting must not clobber the live sibling `description`.
    let db2 = Arc::new(Database::open_in_memory().unwrap());
    let sync2 = SqliteSyncRepository::initialize(
        Arc::clone(&db2),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    let adapter2 = SqliteProjectAdapter::new(
        Arc::clone(&db2),
        Arc::new(FixedProjectId("proj-restore-guard".to_string())),
        Arc::new(FixedClock),
    );
    adapter2
        .create_project(ProjectCreateInput {
            name: "Snap Name".to_string(),
            description: Some("Old Snap Desc".to_string()),
            icon: None,
            color: None,
            pipeline: None,
        })
        .unwrap();

    let mut del_full = delete_operation(
        "op-del-full",
        "device-b",
        1,
        SyncEntityKind::Project,
        "proj-restore-guard",
    );
    del_full.version.clock.physical_ms = 9_000;
    sync2
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "h-del-full".to_string(),
            operations: vec![del_full],
        })
        .unwrap();

    adapter2
        .create_project(ProjectCreateInput {
            name: "Recreated".to_string(),
            description: Some("Fresh Live Desc".to_string()),
            icon: None,
            color: None,
            pipeline: None,
        })
        .unwrap();

    let conflicts2 = sync2.list_conflict_summaries().unwrap();
    sync2
        .resolve_conflict(
            &conflicts2[0].conflict_id,
            SyncConflictResolution::UseConflicting,
            12_000,
        )
        .unwrap();
    let projects2 = adapter2.list_projects().unwrap();
    assert_eq!(projects2.len(), 1);
    assert_eq!(projects2[0].name, "Snap Name");
    assert_eq!(projects2[0].description, "Fresh Live Desc");
}

fn remote_edit_fixture(count: usize) -> (Arc<Database>, RealSqliteSyncRepository) {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sync =
        SqliteSyncRepository::initialize(Arc::clone(&db), "vault", "local", SyncPresetV1::Content)
            .unwrap();
    let segments = (0..count)
        .map(|i| {
            json!({
                "id":format!("s{i}"), "text":format!("word {i}"), "isFinal":true,
                "start":i, "end":i+1, "tokens":["a","b"], "timestamps":[i,i+1]
            })
        })
        .collect::<Vec<_>>();
    db.with_rw_transaction(|tx| {
        tx.execute(
            "INSERT INTO history_items (id, timestamp) VALUES ('h', 1)",
            [],
        )?;
        tx.execute(
            "INSERT INTO history_transcripts (history_id, segments) VALUES ('h', ?1)",
            [serde_json::to_string(&segments)?],
        )?;
        Ok(())
    })
    .unwrap();
    let order = field_operation(
        "order",
        "remote",
        1,
        SyncEntityKind::HistoryTranscript,
        "h",
        "segmentOrder",
        json!(
            (0..count)
                .rev()
                .map(|i| format!("s{i}"))
                .collect::<Vec<_>>()
        ),
    );
    sync.apply_remote_segment(&remote_edits(1, vec![order]))
        .unwrap();
    (db, sync)
}

fn remote_edits(sequence: u64, operations: Vec<SyncOperation>) -> SyncRemoteSegment {
    SyncRemoteSegment {
        device_id: "remote".into(),
        sequence,
        cipher_hash: format!("hash-{sequence}"),
        operations,
    }
}

fn remote_edit_pages(pages: u64, per_page: usize) -> Vec<SyncRemoteSegment> {
    (2..2 + pages)
        .map(|sequence| {
            let offset = (sequence as usize - 2) * per_page;
            remote_edits(
                sequence,
                (offset..offset + per_page)
                    .map(|i| {
                        field_operation(
                            &format!("edit-{i}"),
                            "remote",
                            sequence,
                            SyncEntityKind::TranscriptSegment,
                            &format!("h::s{i}"),
                            "text",
                            json!(format!("changed {i}")),
                        )
                    })
                    .collect(),
            )
        })
        .collect()
}

#[test]
#[ignore = "manual multi-page remote transcript edit measurement"]
fn measure_remote_transcript_edits_across_pages() {
    let scope = SyncScopeConfig::from_preset(SyncPresetV1::Content);
    for (pages, per_page) in [(64, 1), (16, 256)] {
        let (db, sync) = remote_edit_fixture(4096);
        let edits = remote_edit_pages(pages, per_page);
        let start = std::time::Instant::now();
        let result = sync.apply_remote_segments_batch(&scope, &edits).unwrap();
        println!(
            "segments=4096 pages={pages} per_page={per_page} elapsed={:?}",
            start.elapsed()
        );
        assert_eq!(result.applied_operation_count, pages * per_page as u64);
        assert!(remote_document(&db).1.ends_with("changed 1 changed 0"));
    }
}

#[test]
#[ignore = "manual remote transcript edit measurement"]
fn measure_remote_transcript_edits() {
    for count in [256, 2000] {
        let (db, sync) = remote_edit_fixture(count);
        let edits = remote_edit_pages(1, 256).pop().unwrap();
        let start = std::time::Instant::now();
        let result = sync.apply_remote_segment(&edits).unwrap();
        println!("segments={count} edits=256 elapsed={:?}", start.elapsed());
        assert_eq!(result.applied_operation_count, 256);
        let search = db
            .with_connection(|conn| {
                Ok(conn.query_row(
                    "SELECT search_content FROM history_items WHERE id='h'",
                    [],
                    |r| r.get::<_, String>(0),
                )?)
            })
            .unwrap();
        assert!(search.ends_with("changed 1 changed 0"));
    }
}

fn remote_document(db: &Database) -> (String, String) {
    db.with_connection(|conn| Ok(conn.query_row(
        "SELECT t.segments, h.search_content FROM history_items h JOIN history_transcripts t ON t.history_id=h.id WHERE h.id='h'",
        [], |row| Ok((row.get(0)?,row.get(1)?)),
    )?)).unwrap()
}

#[test]
fn checkpoint_pages_share_a_cursor_clock_and_rollback_boundary() {
    use sona_core::sync::{SyncDeviceCursor, SyncError};
    let scope = SyncScopeConfig::from_preset(SyncPresetV1::Content);
    let (db, repo) = remote_edit_fixture(4);
    let (reference, single) = remote_edit_fixture(4);
    let clock = |db: &Database| {
        db.with_connection(|conn| {
            Ok(conn.query_row(
                "SELECT hlc_physical, hlc_logical FROM sync_state",
                [],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )?)
        })
        .unwrap()
    };
    let cursor = SyncDeviceCursor {
        sequence: 2,
        cipher_hash: "hash-2".into(),
    };
    let edits = remote_edit_pages(1, 4).remove(0).operations;
    let mut unknown = field_operation(
        "future",
        "remote",
        2,
        SyncEntityKind::HistoryItem,
        "h",
        "unknownField",
        json!(1),
    );
    unknown.version.clock.physical_ms = 6_000;
    let failure = SyncError::Protocol("late causal error".into());
    let mut invalid = [Ok(edits.clone()), Err(failure.clone())].into_iter();
    assert_eq!(
        repo.apply_remote_checkpoint(&scope, "remote", &cursor, &mut invalid),
        Err(failure)
    );
    assert_eq!(remote_document(&db), remote_document(&reference));
    assert_eq!(
        repo.load_checkpoint_operations().unwrap(),
        single.load_checkpoint_operations().unwrap()
    );
    assert_eq!(
        repo.load_runtime_state().unwrap().remote_cursors["remote"].sequence,
        1
    );
    assert_eq!(clock(&db), clock(&reference));

    let mut valid = [Ok(vec![unknown.clone()]), Ok(edits.clone())].into_iter();
    let applied = repo
        .apply_remote_checkpoint(&scope, "remote", &cursor, &mut valid)
        .unwrap();
    let expected = single
        .apply_remote_segment_with_scope(
            &scope,
            &remote_edits(2, std::iter::once(unknown).chain(edits).collect()),
        )
        .unwrap();
    assert_eq!(applied, expected);
    assert_eq!(remote_document(&db), remote_document(&reference));
    assert_eq!(clock(&db), clock(&reference));
    assert_eq!(clock(&db).0, 6_000);
    assert_eq!(
        repo.load_runtime_state().unwrap().remote_cursors["remote"],
        cursor
    );
    let mut duplicate = std::iter::from_fn(|| panic!("already committed checkpoint was decoded"));
    assert_eq!(
        repo.apply_remote_checkpoint(&scope, "remote", &cursor, &mut duplicate)
            .unwrap()
            .applied_operation_count,
        0
    );
}

#[test]
fn remote_edits_batch_matches_sequential_delete_resurrection_order_and_legacy_fallback() {
    use SyncEntityKind::TranscriptSegment as Segment;
    let field = |seq, id, name, value| {
        field_operation(
            &format!("edit-{seq}"),
            "remote",
            seq,
            Segment,
            id,
            name,
            value,
        )
    };
    for (legacy, invalid) in [(false, false), (true, false), (false, true)] {
        let (db, sync) = remote_edit_fixture(5);
        let (reference, single) = remote_edit_fixture(5);
        if legacy {
            for conn in [&db, &reference] {
                conn.with_rw_transaction(|tx| {
                    tx.execute(
                        "UPDATE history_transcripts SET segments=?1",
                        [
                            json!([{"id":"s0","text":"first"},{"id":"s0","text":"last"}])
                                .to_string(),
                        ],
                    )?;
                    Ok(())
                })
                .unwrap();
            }
        }
        let mut edits = vec![
            field(2, "h::s0", "text", json!("<i>edited</i>")),
            field(3, "h::s2", "translation", json!("hello")),
            delete_operation("delete", "remote", 4, Segment, "h::s2"),
            field(5, "h::s2", "text", json!("back")),
            field(6, "h::z", "text", json!("z")),
            field(7, "h::a", "text", json!("a")),
            delete_operation("remove", "remote", 8, Segment, "h::s1"),
        ];
        if invalid {
            edits.push(field(9, "h::a", "timing", json!({"timestamps":"wrong"})));
        }
        for op in &edits {
            single
                .apply_remote_segment(&remote_edits(op.source_sequence, vec![op.clone()]))
                .unwrap();
        }
        let batch = remote_edits(2, edits);
        let applied = sync.apply_remote_segment(&batch).unwrap();
        assert_eq!(
            applied.applied_operation_count as usize,
            batch.operations.len()
        );
        assert_eq!(applied.conflict_count, 0);
        assert_eq!(remote_document(&db), remote_document(&reference));
        assert_eq!(
            sync.load_checkpoint_operations().unwrap(),
            single.load_checkpoint_operations().unwrap()
        );
        assert_eq!(
            sync.apply_remote_segment(&batch)
                .unwrap()
                .applied_operation_count,
            0
        );
    }
}

#[test]
fn remote_edits_write_once_and_rollback_versions_and_cursor_on_flush_error() {
    let (db, sync) = remote_edit_fixture(4);
    let before = remote_document(&db);
    let versions = sync.load_checkpoint_operations().unwrap();
    let batch = remote_edit_pages(4, 1);
    let scope = SyncScopeConfig::from_preset(SyncPresetV1::Content);
    let apply = || sync.apply_remote_segments_batch(&scope, &batch);
    let cursor = || sync.load_runtime_state().unwrap().remote_cursors["remote"].sequence;
    db.with_rw_transaction(|tx| {
        tx.execute_batch("CREATE TABLE writes(n INTEGER); INSERT INTO writes VALUES(0);
          CREATE TRIGGER count_writes AFTER UPDATE ON history_transcripts BEGIN UPDATE writes SET n=n+1; END;
          CREATE TRIGGER reject_search BEFORE UPDATE OF search_content ON history_items BEGIN SELECT RAISE(ABORT, 'fail'); END;")?;
        Ok(())
    }).unwrap();
    assert!(apply().is_err());
    assert_eq!(cursor(), 1);
    assert_eq!(remote_document(&db), before);
    assert_eq!(sync.load_checkpoint_operations().unwrap(), versions);
    db.with_rw_transaction(|tx| {
        tx.execute_batch("DROP TRIGGER reject_search")?;
        Ok(())
    })
    .unwrap();
    assert_eq!(apply().unwrap().applied_operation_count, 4);
    assert_eq!(cursor(), 5);
    assert_eq!(apply().unwrap().applied_operation_count, 0);
    db.with_connection(|conn| {
        assert_eq!(
            conn.query_row("SELECT n FROM writes", [], |row| row.get::<_, i64>(0))?,
            1
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn multi_page_edits_respect_document_replacement_and_order_barriers() {
    let (db, sync) = remote_edit_fixture(4);
    let (reference, single) = remote_edit_fixture(4);
    let scope = SyncScopeConfig::from_preset(SyncPresetV1::Content);
    let mut pages = remote_edit_pages(6, 1);
    pages[2].operations = vec![field_operation(
        "replace",
        "remote",
        4,
        SyncEntityKind::HistoryTranscript,
        "h",
        "document",
        json!([{"id":"s2","text":"replacement"}]),
    )];
    pages[4].operations = vec![field_operation(
        "reorder",
        "remote",
        6,
        SyncEntityKind::HistoryTranscript,
        "h",
        "segmentOrder",
        json!(["s5", "s3", "s2"]),
    )];
    pages.insert(1, pages[0].clone());
    for page in &pages {
        single
            .apply_remote_segment_with_scope(&scope, page)
            .unwrap();
    }
    let applied = sync.apply_remote_segments_batch(&scope, &pages).unwrap();
    assert_eq!(applied.applied_operation_count, 6);
    assert_eq!(remote_document(&db), remote_document(&reference));
    assert_eq!(remote_document(&db).1, "changed 5 changed 3 replacement");
    assert_eq!(
        sync.load_checkpoint_operations().unwrap(),
        single.load_checkpoint_operations().unwrap()
    );
    assert_eq!(
        sync.load_runtime_state().unwrap(),
        single.load_runtime_state().unwrap()
    );
}

#[test]
fn remote_missing_parent_defers_segment_fields_and_replays_them_together() {
    let (db, sync) = remote_edit_fixture(1);
    let edits = remote_edits(
        2,
        (0..3)
            .map(|i| {
                field_operation(
                    &format!("late-{i}"),
                    "remote",
                    2,
                    SyncEntityKind::TranscriptSegment,
                    &format!("late::s{i}"),
                    "text",
                    json!(format!("word{i}")),
                )
            })
            .collect(),
    );
    assert_eq!(
        sync.apply_remote_segment(&edits)
            .unwrap()
            .applied_operation_count,
        0
    );
    let parent = field_operation(
        "parent",
        "remote",
        3,
        SyncEntityKind::HistoryItem,
        "late",
        "title",
        json!("Late"),
    );
    sync.apply_remote_segment(&remote_edits(3, vec![parent]))
        .unwrap();
    db.with_connection(|conn| {
        let text: String = conn.query_row(
            "SELECT search_content FROM history_items WHERE id='late'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(text, "word0 word1 word2");
        Ok(())
    })
    .unwrap();
}

#[test]
fn late_history_replays_only_its_own_documents_and_composite_keys() {
    use SyncEntityKind::{
        HistoryItem, HistorySummary, HistoryTranscript, TranscriptSegment, TranscriptSnapshot,
    };
    let (db, sync) = remote_edit_fixture(1);
    let mut ops = Vec::new();
    for parent in ["a%_", "A%_", "abc", "a%_2"] {
        for (kind, id, field, value) in [
            (
                HistoryTranscript,
                parent.to_owned(),
                "segmentOrder",
                json!(["s"]),
            ),
            (
                HistorySummary,
                parent.to_owned(),
                "document",
                json!({"summary":parent}),
            ),
            (
                TranscriptSegment,
                format!("{parent}::s"),
                "text",
                json!(parent),
            ),
            (
                TranscriptSnapshot,
                format!("{parent}::v"),
                "reason",
                json!("polish"),
            ),
        ] {
            ops.push(field_operation(
                &format!("op-{}", ops.len()),
                "remote",
                2,
                kind,
                &id,
                field,
                value,
            ));
        }
    }
    sync.apply_remote_segment(&remote_edits(2, ops)).unwrap();
    let parent = field_operation(
        "late-parent",
        "remote",
        3,
        HistoryItem,
        "a%_",
        "title",
        json!("Late"),
    );
    sync.apply_remote_segment(&remote_edits(3, vec![parent]))
        .unwrap();
    db.with_connection(|conn| {
        let remaining: i64 = conn.query_row("SELECT COUNT(*) FROM sync_entity_versions WHERE applied_to_domain=0",[],|r|r.get(0))?;
        assert_eq!(remaining,12);
        let text: String = conn.query_row("SELECT h.search_content FROM history_items h
            JOIN history_summaries s ON s.history_id=h.id JOIN transcript_snapshots v ON v.history_id=h.id
            WHERE h.id='a%_' AND v.id='v'",[],|r|r.get(0))?;
        assert_eq!(text,"a%_");
        Ok(())
    }).unwrap();
}

#[test]
#[ignore = "manual replay cost when transcript fields arrive before their parents"]
fn measure_remote_late_histories() {
    let (db, sync) = remote_edit_fixture(1);
    let scope = SyncScopeConfig::from_preset(SyncPresetV1::Content);
    let pages = (0..64)
        .map(|n| {
            let seq = n + 2;
            remote_edits(
                seq,
                (0..128)
                    .map(|i| {
                        let id = format!("late{n}::s{i}");
                        field_operation(
                            &id,
                            "remote",
                            seq,
                            SyncEntityKind::TranscriptSegment,
                            &id,
                            "text",
                            json!(format!("word{i}")),
                        )
                    })
                    .collect(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        sync.apply_remote_segments_batch(&scope, &pages)
            .unwrap()
            .applied_operation_count,
        0
    );
    let parents = remote_edits(
        66,
        (0..64)
            .map(|n| {
                let id = format!("late{n}");
                field_operation(
                    &id,
                    "remote",
                    66,
                    SyncEntityKind::HistoryItem,
                    &id,
                    "title",
                    json!(&id),
                )
            })
            .collect(),
    );
    let start = std::time::Instant::now();
    let result = sync
        .apply_remote_segment_with_scope(&scope, &parents)
        .unwrap();
    println!("64 late parents x 128 fields elapsed={:?}", start.elapsed());
    assert_eq!(result.applied_operation_count, 64);
    db.with_connection(|conn| {
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM history_items WHERE search_content LIKE '%word127%'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(count, 64);
        Ok(())
    })
    .unwrap();
}

#[test]
#[ignore = "manual replay cost for project links among already-applied history fields"]
fn measure_remote_late_projects() {
    for pending in [0, 128] {
        let (db, sync) = remote_edit_fixture(1);
        db.with_rw_transaction(|tx| {
            tx.execute(
                "WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<20000)
                 INSERT INTO sync_entity_versions(entity_kind,entity_id,field_name,operation_json,applied_to_domain)
                 SELECT ?1, 'applied-'||i, 'title', '{}', 1 FROM seq",
                [serde_json::to_string(&SyncEntityKind::HistoryItem)?],
            )?;
            Ok(())
        }).unwrap();
        let mut seq = 2;
        if pending != 0 {
            let links = (0..pending)
                .map(|i| {
                    let id = format!("history-{i}");
                    field_operation(
                        &id,
                        "remote",
                        seq,
                        SyncEntityKind::HistoryItem,
                        &id,
                        "projectId",
                        json!(format!("project-{}", i % 64)),
                    )
                })
                .collect();
            sync.apply_remote_segment(&remote_edits(seq, links))
                .unwrap();
            seq += 1;
        }
        let projects = remote_edits(
            seq,
            (0..64)
                .map(|i| {
                    let id = format!("project-{i}");
                    field_operation(
                        &id,
                        "remote",
                        seq,
                        SyncEntityKind::Project,
                        &id,
                        "name",
                        json!(&id),
                    )
                })
                .collect(),
        );
        let start = std::time::Instant::now();
        let result = sync.apply_remote_segment(&projects).unwrap();
        println!(
            "64 projects with {pending} pending links elapsed={:?}",
            start.elapsed()
        );
        assert_eq!(result.applied_operation_count, 64);
        db.with_connection(|conn| {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM history_items WHERE project_id IS NOT NULL",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(count, pending);
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn late_project_retries_do_not_rewrite_unrelated_inbox_rows() {
    let (db, sync) = remote_edit_fixture(1);
    db.with_rw_transaction(|tx| {
        tx.execute_batch(
            "INSERT INTO projects (id, name, created_at, updated_at) VALUES ('old','old',0,0);
            UPDATE history_items SET project_id = 'old' WHERE id = 'h';
            CREATE TABLE project_writes (n INTEGER);
            INSERT INTO project_writes VALUES (0);
            CREATE TRIGGER count_project_writes AFTER UPDATE OF project_id ON history_items
            BEGIN UPDATE project_writes SET n=n+1; END;",
        )?;
        Ok(())
    })
    .unwrap();
    let link = field_operation(
        "link",
        "remote",
        2,
        SyncEntityKind::HistoryItem,
        "h",
        "projectId",
        json!("late"),
    );
    sync.apply_remote_segment(&remote_edits(2, vec![link]))
        .unwrap();
    let check = |name: Option<&str>, writes: i64, applied: i64| {
        db.with_connection(|conn| {
            let state: (Option<String>,i64,i64) = conn.query_row(
                "SELECT h.project_id, w.n, v.applied_to_domain FROM history_items h, project_writes w, sync_entity_versions v
                 WHERE h.id='h' AND v.entity_id='h' AND v.field_name='projectId'", [],
                |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?)))?;
            assert_eq!(state, (name.map(str::to_owned), writes, applied));
            Ok(())
        }).unwrap();
    };
    check(None, 1, 0);
    for (seq, id) in [(3, "unrelated"), (4, "late")] {
        let project = field_operation(
            id,
            "remote",
            seq,
            SyncEntityKind::Project,
            id,
            "name",
            json!(id),
        );
        sync.apply_remote_segment(&remote_edits(seq, vec![project]))
            .unwrap();
        if seq == 3 {
            check(None, 1, 0);
        }
    }
    check(Some("late"), 2, 1);
}

#[test]
fn speaker_profile_sample_fields_merge_update_tombstone_and_track_blobs() {
    use sona_core::config::{SpeakerProfileRecord, SpeakerProfileSampleRecord};
    use sona_core::sync::{SyncEntityKind, SyncedSpeakerSamplePayload, speaker_sample_field};

    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(dir.path()).unwrap());
    let factory = SqliteSyncRepositoryFactory::new(Arc::clone(&db), Arc::new(FixedClock));
    let sync_app = factory
        .initialize("vault-1", "device-a", SyncPresetV1::Standard)
        .unwrap();
    let sync = sync_app.runtime_repository();
    let config_store = sona_sqlite::SqliteConfigStore::new(Arc::clone(&db));

    let hash_a = "a".repeat(64);
    let hash_b = "b".repeat(64);
    let hash_c = "c".repeat(64);

    // 1. Seed two remote samples concurrently under the same SpeakerProfile.
    let profile_name = field_operation(
        "p-name",
        "device-b",
        1,
        SyncEntityKind::SpeakerProfile,
        "prof-1",
        "name",
        json!("Alice"),
    );
    let sample_a = field_operation(
        "s-a",
        "device-b",
        2,
        SyncEntityKind::SpeakerProfile,
        "prof-1",
        &speaker_sample_field("samp-a"),
        serde_json::to_value(SyncedSpeakerSamplePayload {
            source_name: "a.wav".to_string(),
            duration_seconds: 5.5,
            sort_order: 0,
            content_hash: hash_a.clone(),
            byte_size: 1_024,
        })
        .unwrap(),
    );
    let sample_b = field_operation(
        "s-b",
        "device-c",
        1,
        SyncEntityKind::SpeakerProfile,
        "prof-1",
        &speaker_sample_field("samp-b"),
        serde_json::to_value(SyncedSpeakerSamplePayload {
            source_name: "b.wav".to_string(),
            duration_seconds: 7.0,
            sort_order: 1,
            content_hash: hash_b.clone(),
            byte_size: 2_048,
        })
        .unwrap(),
    );
    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-b".to_string(),
        sequence: 2,
        cipher_hash: "h-b".to_string(),
        operations: vec![profile_name, sample_a],
    })
    .unwrap();
    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-c".to_string(),
        sequence: 1,
        cipher_hash: "h-c".to_string(),
        operations: vec![sample_b],
    })
    .unwrap();

    let profiles = config_store.load_speaker_profiles().unwrap();
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].name, "Alice");
    assert_eq!(profiles[0].samples.len(), 2);

    // 2. Simulate downloaded local file_path on samp-a; replacing profiles preserves content_hash.
    assert!(
        sync.update_speaker_sample_sync_meta(sona_core::sync::SpeakerSampleSyncMetaUpdate {
            profile_id: "prof-1",
            sample_id: "samp-a",
            file_path: Some("/tmp/speaker-profiles/prof-1/samp-a.wav"),
            content_hash: &hash_a,
            byte_size: 1_024,
            now_ms: 10_100,
            record_outbox: false,
            expected_file_path: Some(""),
            expected_content_hash: Some(&hash_a),
        })
        .unwrap()
    );
    // CAS mismatch does not overwrite sample metadata.
    assert!(
        !sync
            .update_speaker_sample_sync_meta(sona_core::sync::SpeakerSampleSyncMetaUpdate {
                profile_id: "prof-1",
                sample_id: "samp-a",
                file_path: Some("/tmp/wrong.wav"),
                content_hash: &hash_c,
                byte_size: 9_999,
                now_ms: 10_150,
                record_outbox: false,
                expected_file_path: Some(""),
                expected_content_hash: Some(&hash_a),
            })
            .unwrap()
    );
    // Full config save (Desktop path: library::replace_preserving_sample_meta) must preserve
    // content_hash and byte_size for both downloaded and remote-only (empty file_path) samples.
    sona_sqlite::SqliteAppConfigAdapter::new(Arc::clone(&db), Arc::new(FixedClock))
        .save_config(&json!({
            "speakerProfiles": [
                {
                    "id": "prof-1",
                    "name": "Alice",
                    "enabled": true,
                    "scope": "global",
                    "projectIds": [],
                    "samples": [
                        {
                            "id": "samp-a",
                            "filePath": "/tmp/speaker-profiles/prof-1/samp-a.wav",
                            "sourceName": "a.wav",
                            "durationSeconds": 5.5
                        },
                        {
                            "id": "samp-b",
                            "filePath": "",
                            "sourceName": "b.wav",
                            "durationSeconds": 7.0
                        }
                    ]
                }
            ]
        }))
        .unwrap();
    let after_full_save = sync.list_speaker_samples().unwrap();
    assert_eq!(
        after_full_save
            .iter()
            .find(|s| s.sample_id == "samp-a")
            .unwrap()
            .content_hash,
        hash_a
    );
    assert_eq!(
        after_full_save
            .iter()
            .find(|s| s.sample_id == "samp-b")
            .unwrap()
            .content_hash,
        hash_b
    );
    config_store
        .replace_speaker_profiles(
            &[SpeakerProfileRecord {
                id: "prof-1".to_string(),
                name: "Alice Renamed".to_string(),
                enabled: true,
                scope: "global".to_string(),
                project_ids: vec![],
                samples: vec![
                    SpeakerProfileSampleRecord {
                        id: "samp-a".to_string(),
                        file_path: "/tmp/speaker-profiles/prof-1/samp-a.wav".to_string(),
                        source_name: "a-renamed.wav".to_string(),
                        duration_seconds: 5.5,
                    },
                    SpeakerProfileSampleRecord {
                        id: "samp-b".to_string(),
                        file_path: String::new(),
                        source_name: "b.wav".to_string(),
                        duration_seconds: 7.0,
                    },
                ],
            }],
            10_200,
        )
        .unwrap();
    let samples = sync.list_speaker_samples().unwrap();
    let samp_a = samples.iter().find(|s| s.sample_id == "samp-a").unwrap();
    assert_eq!(samp_a.content_hash, hash_a);
    assert_eq!(samp_a.byte_size, 1_024);

    // 3. Updating samp-a with the same content_hash keeps file_path; changing hash clears it and queues deletion.
    let same_hash_update = field_operation(
        "s-a-same",
        "device-b",
        3,
        SyncEntityKind::SpeakerProfile,
        "prof-1",
        &speaker_sample_field("samp-a"),
        serde_json::to_value(SyncedSpeakerSamplePayload {
            source_name: "a-same.wav".to_string(),
            duration_seconds: 5.5,
            sort_order: 0,
            content_hash: hash_a.clone(),
            byte_size: 1_024,
        })
        .unwrap(),
    );
    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-b".to_string(),
        sequence: 3,
        cipher_hash: "h-b-3".to_string(),
        operations: vec![same_hash_update],
    })
    .unwrap();
    assert_eq!(
        sync.list_speaker_samples()
            .unwrap()
            .iter()
            .find(|s| s.sample_id == "samp-a")
            .unwrap()
            .file_path,
        "/tmp/speaker-profiles/prof-1/samp-a.wav"
    );

    let new_hash_update = field_operation(
        "s-a-new",
        "device-b",
        4,
        SyncEntityKind::SpeakerProfile,
        "prof-1",
        &speaker_sample_field("samp-a"),
        serde_json::to_value(SyncedSpeakerSamplePayload {
            source_name: "a-new.wav".to_string(),
            duration_seconds: 8.0,
            sort_order: 0,
            content_hash: hash_c.clone(),
            byte_size: 4_096,
        })
        .unwrap(),
    );
    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-b".to_string(),
        sequence: 4,
        cipher_hash: "h-b-4".to_string(),
        operations: vec![new_hash_update],
    })
    .unwrap();
    assert_eq!(
        sync.list_speaker_samples()
            .unwrap()
            .iter()
            .find(|s| s.sample_id == "samp-a")
            .unwrap()
            .file_path,
        ""
    );
    let deletions = sync.list_pending_speaker_file_deletions().unwrap();
    assert_eq!(deletions.len(), 1);
    assert_eq!(deletions[0].sample_id.as_deref(), Some("samp-a"));
    // Unacknowledged deletions stay queued for retry.
    assert_eq!(sync.list_pending_speaker_file_deletions().unwrap().len(), 1);
    sync.ack_pending_speaker_file_deletions(&[deletions[0].id])
        .unwrap();
    assert!(
        sync.list_pending_speaker_file_deletions()
            .unwrap()
            .is_empty()
    );

    // 4. Null tombstone deletes samp-b and queues its file deletion; blob GC tracks unreferenced hashes.
    let delete_b = field_operation(
        "s-b-del",
        "device-c",
        2,
        SyncEntityKind::SpeakerProfile,
        "prof-1",
        &speaker_sample_field("samp-b"),
        json!(null),
    );
    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-c".to_string(),
        sequence: 2,
        cipher_hash: "h-c-2".to_string(),
        operations: vec![delete_b],
    })
    .unwrap();
    assert_eq!(sync.list_speaker_samples().unwrap().len(), 1);
    let deletions = sync.list_pending_speaker_file_deletions().unwrap();
    assert_eq!(deletions.len(), 1);
    assert_eq!(deletions[0].sample_id.as_deref(), Some("samp-b"));
    sync.ack_pending_speaker_file_deletions(&[deletions[0].id])
        .unwrap();

    let unreferenced = sync
        .reconcile_speaker_blob_refs(&[hash_a.clone(), hash_b.clone(), hash_c.clone()], 50_000)
        .unwrap();
    let unref_hashes: Vec<&str> = unreferenced
        .iter()
        .map(|b| b.content_hash.as_str())
        .collect();
    assert!(unref_hashes.contains(&hash_a.as_str()));
    assert!(unref_hashes.contains(&hash_b.as_str()));
    assert!(!unref_hashes.contains(&hash_c.as_str()));

    // When a previously uploaded blob disappears from remote and is not referenced locally,
    // reconcile_speaker_blob_refs clears its stale upload marker so future re-imports re-upload.
    let stale_hash = "d".repeat(64);
    sync.mark_speaker_blob_uploaded(&stale_hash, 512, 51_000)
        .unwrap();
    assert!(sync.is_speaker_blob_uploaded(&stale_hash).unwrap());
    let unreferenced = sync
        .reconcile_speaker_blob_refs(std::slice::from_ref(&hash_c), 52_000)
        .unwrap();
    assert!(
        unreferenced
            .iter()
            .all(|blob| blob.content_hash != stale_hash)
    );
    assert!(!sync.is_speaker_blob_uploaded(&stale_hash).unwrap());
}

#[test]
fn speaker_profile_delete_queues_profile_directory_deletion_and_local_sample_delete_emits_tombstone()
 {
    use sona_core::config::{SpeakerProfileRecord, SpeakerProfileSampleRecord};
    use sona_core::sync::{SyncEntityKind, SyncOperationKind, speaker_sample_field};

    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(dir.path()).unwrap());
    let factory = SqliteSyncRepositoryFactory::new(Arc::clone(&db), Arc::new(FixedClock));
    let sync_app = factory
        .initialize("vault-1", "device-a", SyncPresetV1::Standard)
        .unwrap();
    let sync = sync_app.runtime_repository();
    let config_store = sona_sqlite::SqliteConfigStore::new(Arc::clone(&db));

    config_store
        .replace_speaker_profiles(
            &[SpeakerProfileRecord {
                id: "prof-del".to_string(),
                name: "Bob".to_string(),
                enabled: true,
                scope: "global".to_string(),
                project_ids: vec![],
                samples: vec![SpeakerProfileSampleRecord {
                    id: "samp-1".to_string(),
                    file_path: "/tmp/bob.wav".to_string(),
                    source_name: "bob.wav".to_string(),
                    duration_seconds: 6.0,
                }],
            }],
            1_000,
        )
        .unwrap();

    // Deleting the sample locally emits a null tombstone on sample::samp-1.
    config_store
        .replace_speaker_profiles(
            &[SpeakerProfileRecord {
                id: "prof-del".to_string(),
                name: "Bob".to_string(),
                enabled: true,
                scope: "global".to_string(),
                project_ids: vec![],
                samples: vec![],
            }],
            2_000,
        )
        .unwrap();
    let pending = sync
        .load_pending_operations_for_scope(
            &SyncScopeConfig::from_preset(SyncPresetV1::Standard),
            64,
            1024 * 1024,
        )
        .unwrap();
    assert!(pending.iter().any(|op| {
        op.entity.kind == SyncEntityKind::SpeakerProfile
            && op.entity.id == "prof-del"
            && matches!(
                &op.kind,
                SyncOperationKind::SetField { field, value }
                    if field == &speaker_sample_field("samp-1") && value.is_null()
            )
    }));

    // Remote delete of the whole profile queues directory deletion (sample_id = None).
    let delete_profile = SyncOperation {
        operation_id: "del-prof".to_string(),
        source_device_id: "device-b".to_string(),
        source_sequence: 1,
        causal_context: Default::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 3_000,
                logical: 0,
            },
            device_id: "device-b".to_string(),
            operation_id: "del-prof".to_string(),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::SpeakerProfile,
            id: "prof-del".to_string(),
        },
        kind: SyncOperationKind::DeleteEntity,
    };
    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-b".to_string(),
        sequence: 1,
        cipher_hash: "h-del".to_string(),
        operations: vec![delete_profile],
    })
    .unwrap();
    let deletions = sync.list_pending_speaker_file_deletions().unwrap();
    assert!(
        deletions
            .iter()
            .any(|d| d.profile_id == "prof-del" && d.sample_id.is_none())
    );
}

#[test]
fn invalid_remote_speaker_sample_payload_does_not_deadlock_sync_cursor_or_queue_ghost_deletions() {
    use sona_core::sync::{SyncEntityKind, SyncOperationKind, speaker_sample_field};

    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(dir.path()).unwrap());
    let factory = SqliteSyncRepositoryFactory::new(Arc::clone(&db), Arc::new(FixedClock));
    let sync_app = factory
        .initialize("vault-1", "device-a", SyncPresetV1::Standard)
        .unwrap();
    let sync = sync_app.runtime_repository();

    let bad_ops = vec![
        SyncOperation {
            operation_id: "bad-hash".to_string(),
            source_device_id: "device-b".to_string(),
            source_sequence: 1,
            causal_context: Default::default(),
            version: SyncVersion {
                clock: HybridLogicalClock {
                    physical_ms: 1_000,
                    logical: 0,
                },
                device_id: "device-b".to_string(),
                operation_id: "bad-hash".to_string(),
            },
            entity: SyncEntityKey {
                kind: SyncEntityKind::SpeakerProfile,
                id: "prof-1".to_string(),
            },
            kind: SyncOperationKind::SetField {
                field: speaker_sample_field("samp-1"),
                value: serde_json::json!({
                    "sourceName": "a.wav",
                    "durationSeconds": 5.0,
                    "sortOrder": 0,
                    "contentHash": "not-a-sha256",
                    "byteSize": 100
                }),
            },
        },
        SyncOperation {
            operation_id: "bad-size".to_string(),
            source_device_id: "device-b".to_string(),
            source_sequence: 1,
            causal_context: Default::default(),
            version: SyncVersion {
                clock: HybridLogicalClock {
                    physical_ms: 1_001,
                    logical: 0,
                },
                device_id: "device-b".to_string(),
                operation_id: "bad-size".to_string(),
            },
            entity: SyncEntityKey {
                kind: SyncEntityKind::SpeakerProfile,
                id: "prof-1".to_string(),
            },
            kind: SyncOperationKind::SetField {
                field: speaker_sample_field("samp-2"),
                value: serde_json::json!({
                    "sourceName": "b.wav",
                    "durationSeconds": 5.0,
                    "sortOrder": 1,
                    "contentHash": "a".repeat(64),
                    "byteSize": 0
                }),
            },
        },
        SyncOperation {
            operation_id: "ghost-del".to_string(),
            source_device_id: "device-b".to_string(),
            source_sequence: 1,
            causal_context: Default::default(),
            version: SyncVersion {
                clock: HybridLogicalClock {
                    physical_ms: 1_002,
                    logical: 0,
                },
                device_id: "device-b".to_string(),
                operation_id: "ghost-del".to_string(),
            },
            entity: SyncEntityKey {
                kind: SyncEntityKind::SpeakerProfile,
                id: "prof-1".to_string(),
            },
            kind: SyncOperationKind::SetField {
                field: speaker_sample_field("never-existed"),
                value: serde_json::Value::Null,
            },
        },
    ];

    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-b".to_string(),
        sequence: 1,
        cipher_hash: "h-bad".to_string(),
        operations: bad_ops,
    })
    .unwrap();

    // Cursor MUST advance even though all sample payloads were invalid.
    let cursors = sync.load_runtime_state().unwrap().remote_cursors;
    assert_eq!(cursors.get("device-b").map(|c| c.sequence), Some(1));
    assert!(sync.list_speaker_samples().unwrap().is_empty());
    // Tombstone for a nonexistent row MUST NOT queue a blank-path deletion.
    assert!(
        sync.list_pending_speaker_file_deletions()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn partial_speaker_profile_delete_clears_beaten_sample_and_blob_reconcile_guards() {
    use sona_core::config::{SpeakerProfileRecord, SpeakerProfileSampleRecord};
    use sona_core::sync::{
        SpeakerSampleSyncMetaUpdate, SyncEntityKind, SyncOperationKind, speaker_sample_field,
    };

    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(dir.path()).unwrap());
    let factory = SqliteSyncRepositoryFactory::new(Arc::clone(&db), Arc::new(FixedClock));
    let sync_app = factory
        .initialize("vault-1", "device-a", SyncPresetV1::Standard)
        .unwrap();
    let sync = sync_app.runtime_repository();
    let config_store = sona_sqlite::SqliteConfigStore::new(Arc::clone(&db));
    let hash_a = "1".repeat(64);
    let hash_remote = "2".repeat(64);

    // Seed local profile + sample and verify record_outbox: true + speaker_sample_matches.
    config_store
        .replace_speaker_profiles(
            &[SpeakerProfileRecord {
                id: "prof-merge".to_string(),
                name: "Alice".to_string(),
                enabled: true,
                scope: "global".to_string(),
                project_ids: vec![],
                samples: vec![SpeakerProfileSampleRecord {
                    id: "samp-old".to_string(),
                    file_path: "/tmp/old.wav".to_string(),
                    source_name: "old.wav".to_string(),
                    duration_seconds: 6.0,
                }],
            }],
            1_000,
        )
        .unwrap();
    let updated = sync
        .update_speaker_sample_sync_meta(SpeakerSampleSyncMetaUpdate {
            profile_id: "prof-merge",
            sample_id: "samp-old",
            file_path: None,
            content_hash: &hash_a,
            byte_size: 256,
            now_ms: 1_500,
            record_outbox: true,
            expected_file_path: Some("/tmp/old.wav"),
            expected_content_hash: Some(""),
        })
        .unwrap();
    assert!(updated);
    assert!(
        sync.speaker_sample_matches("prof-merge", "samp-old", "/tmp/old.wav", &hash_a)
            .unwrap()
    );
    assert!(
        !sync
            .speaker_sample_matches("prof-merge", "samp-old", "/tmp/other.wav", &hash_a)
            .unwrap()
    );
    sync.mark_speaker_blob_uploaded(&hash_a, 256, 1_500)
        .unwrap();

    // Remote-observed blob MUST NOT stamp uploaded_at_ms; live local blob absent remotely MUST clear it.
    let _ = sync
        .reconcile_speaker_blob_refs(std::slice::from_ref(&hash_remote), 2_000)
        .unwrap();
    assert!(!sync.is_speaker_blob_uploaded(&hash_remote).unwrap());
    assert!(!sync.is_speaker_blob_uploaded(&hash_a).unwrap());

    // Partial remote DeleteEntity (older than a newer field update, newer than samp-old)
    // must delete beaten samp-old and queue its file deletion.
    let remote_delete = SyncOperation {
        operation_id: "del-partial".to_string(),
        source_device_id: "device-b".to_string(),
        source_sequence: 1,
        causal_context: Default::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 2_000,
                logical: 0,
            },
            device_id: "device-b".to_string(),
            operation_id: "del-partial".to_string(),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::SpeakerProfile,
            id: "prof-merge".to_string(),
        },
        kind: SyncOperationKind::DeleteEntity,
    };
    let newer_name = SyncOperation {
        operation_id: "name-new".to_string(),
        source_device_id: "device-b".to_string(),
        source_sequence: 1,
        causal_context: Default::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 3_000,
                logical: 0,
            },
            device_id: "device-b".to_string(),
            operation_id: "name-new".to_string(),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::SpeakerProfile,
            id: "prof-merge".to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: "name".to_string(),
            value: serde_json::json!("Alice Updated"),
        },
    };
    let keep_sample_op = SyncOperation {
        operation_id: "samp-keep-op".to_string(),
        source_device_id: "device-b".to_string(),
        source_sequence: 1,
        causal_context: Default::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 3_000,
                logical: 1,
            },
            device_id: "device-b".to_string(),
            operation_id: "samp-keep-op".to_string(),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::SpeakerProfile,
            id: "prof-merge".to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: speaker_sample_field("samp-keep"),
            value: serde_json::json!({
                "sourceName": "keep.wav",
                "durationSeconds": 6.0,
                "sortOrder": 1,
                "contentHash": hash_remote,
                "byteSize": 512
            }),
        },
    };
    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-b".to_string(),
        sequence: 1,
        cipher_hash: "h-partial".to_string(),
        operations: vec![newer_name, keep_sample_op, remote_delete],
    })
    .unwrap();

    let samples = sync.list_speaker_samples().unwrap();
    assert_eq!(samples.len(), 1);
    assert_eq!(samples[0].sample_id, "samp-keep");
    let deletions = sync.list_pending_speaker_file_deletions().unwrap();
    assert!(
        deletions
            .iter()
            .any(|d| d.profile_id == "prof-merge" && d.sample_id.as_deref() == Some("samp-old"))
    );

    // disconnect() must preserve unacked sync_speaker_file_deletions while clearing
    // sync_speaker_blobs and resetting sample content hashes for clean re-sync to a new vault.
    sync_app.disconnect().unwrap();
    let deletions_after = sync.list_pending_speaker_file_deletions().unwrap();
    assert!(!deletions_after.is_empty());
    assert!(!sync.is_speaker_blob_uploaded(&hash_a).unwrap());
    let samples_after = sync.list_speaker_samples().unwrap();
    assert_eq!(samples_after.len(), 1);
    assert!(samples_after[0].content_hash.is_empty());
    assert_eq!(samples_after[0].byte_size, 0);
}

#[test]
fn speaker_file_deletions_cancel_on_resurrection_and_resolved_conflicts_do_not_block_gc() {
    use sona_core::config::{SpeakerProfileRecord, SpeakerProfileSampleRecord};
    use sona_core::sync::{
        HybridLogicalClock, SyncConflictResolution, SyncEntityKey, SyncEntityKind,
        SyncLocalRepository, SyncOperation, SyncOperationKind, SyncPresetV1, SyncRemoteSegment,
        SyncVersion, speaker_sample_field,
    };
    use sona_sqlite::SqliteConfigStore;

    let temp_dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(temp_dir.path()).unwrap());
    let config_store = SqliteConfigStore::new(Arc::clone(&db));
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        "vault-resurrect-gc",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();

    let hash_live = "a".repeat(64);
    let hash_orphan_remote = "b".repeat(64);
    let hash_orphan_gone = "c".repeat(64);

    // Create a local profile and simulate a concurrent remote update to trigger a SpeakerProfile conflict.
    config_store
        .replace_speaker_profiles(
            &[SpeakerProfileRecord {
                id: "prof-gc".to_string(),
                name: "Local Name".to_string(),
                enabled: true,
                scope: "global".to_string(),
                project_ids: vec![],
                samples: vec![SpeakerProfileSampleRecord {
                    id: "samp-1".to_string(),
                    file_path: "/tmp/prof-gc/samp-1.wav".to_string(),
                    source_name: "clip.wav".to_string(),
                    duration_seconds: 5.0,
                }],
            }],
            1_000,
        )
        .unwrap();

    // Concurrent remote name edit (different causal context) creates an unresolved SpeakerProfile conflict.
    let conflict_op = SyncOperation {
        operation_id: "remote-name-conflict".to_string(),
        source_device_id: "device-b".to_string(),
        source_sequence: 1,
        causal_context: Default::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 1_500,
                logical: 0,
            },
            device_id: "device-b".to_string(),
            operation_id: "remote-name-conflict".to_string(),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::SpeakerProfile,
            id: "prof-gc".to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: "name".to_string(),
            value: serde_json::json!("Remote Name"),
        },
    };
    let apply_res = sync
        .apply_remote_segment(&SyncRemoteSegment {
            device_id: "device-b".to_string(),
            sequence: 1,
            cipher_hash: "h-conflict".to_string(),
            operations: vec![conflict_op],
        })
        .unwrap();
    assert_eq!(apply_res.conflict_count, 1);

    // Seed two unreferenced remote blobs (one still remote, one already removed remotely with uploaded_at_ms NULL).
    let blocked = sync
        .reconcile_speaker_blob_refs(
            &[hash_orphan_remote.clone(), hash_orphan_gone.clone()],
            2_000,
        )
        .unwrap();
    // Unresolved SpeakerProfile conflict must hold back GC candidates.
    assert!(blocked.is_empty());

    // Resolve the conflict -> GC must resume and return unreferenced remote blobs.
    let conflicts = sync.list_conflict_summaries().unwrap();
    assert_eq!(conflicts.len(), 1);
    sync.resolve_conflict(
        &conflicts[0].conflict_id,
        SyncConflictResolution::KeepCurrent,
        2_500,
    )
    .unwrap();

    // Now hash_orphan_gone is absent from remote (with uploaded_at_ms NULL) -> dropped immediately;
    // hash_orphan_remote is returned as an unreferenced GC candidate.
    let candidates = sync
        .reconcile_speaker_blob_refs(std::slice::from_ref(&hash_orphan_remote), 3_000)
        .unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].content_hash, hash_orphan_remote);
    assert_eq!(candidates[0].unreferenced_at_ms, Some(2_000));
    let gone_count: i64 = db
        .with_connection(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM sync_speaker_blobs WHERE content_hash = ?1",
                [&hash_orphan_gone],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(gone_count, 0);

    // Delete profile remotely (queues profile dir deletion), then resurrect it with a newer SetField
    // -> queued profile dir deletion MUST be cancelled so post-sync cannot wipe the live directory.
    let delete_op = SyncOperation {
        operation_id: "del-prof-gc".to_string(),
        source_device_id: "device-b".to_string(),
        source_sequence: 2,
        causal_context: Default::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 4_000,
                logical: 0,
            },
            device_id: "device-b".to_string(),
            operation_id: "del-prof-gc".to_string(),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::SpeakerProfile,
            id: "prof-gc".to_string(),
        },
        kind: SyncOperationKind::DeleteEntity,
    };
    let resurrect_op = SyncOperation {
        operation_id: "resurrect-prof-gc".to_string(),
        source_device_id: "device-b".to_string(),
        source_sequence: 3,
        causal_context: Default::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 5_000,
                logical: 0,
            },
            device_id: "device-b".to_string(),
            operation_id: "resurrect-prof-gc".to_string(),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::SpeakerProfile,
            id: "prof-gc".to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: speaker_sample_field("samp-2"),
            value: serde_json::json!({
                "sourceName": "resurrected.wav",
                "durationSeconds": 6.0,
                "sortOrder": 0,
                "contentHash": hash_live,
                "byteSize": 512
            }),
        },
    };
    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-b".to_string(),
        sequence: 2,
        cipher_hash: "h-del".to_string(),
        operations: vec![delete_op],
    })
    .unwrap();
    assert!(
        sync.list_pending_speaker_file_deletions()
            .unwrap()
            .iter()
            .any(|d| d.profile_id == "prof-gc" && d.sample_id.is_none())
    );

    sync.apply_remote_segment(&SyncRemoteSegment {
        device_id: "device-b".to_string(),
        sequence: 3,
        cipher_hash: "h-resurrect".to_string(),
        operations: vec![resurrect_op],
    })
    .unwrap();
    assert!(
        !sync
            .list_pending_speaker_file_deletions()
            .unwrap()
            .iter()
            .any(|d| d.profile_id == "prof-gc" && d.sample_id.is_none()),
        "resurrecting a deleted profile must cancel its pending directory deletion"
    );
}
