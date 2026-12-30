mod checkpoint;
mod replay;
mod transcript_batch;

use replay::apply_remote_segments_in_transaction;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use transcript_batch::TranscriptBatch;

use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::Value;
use sona_core::history::transcript_payload::normalize_history_transcript_segments;
use sona_core::ports::time::ClockPort;
use sona_core::sync::{
    HybridLogicalClock, LocalSpeakerSampleRecord, MAX_SYNC_SPEAKER_SAMPLE_BYTES,
    PendingSpeakerFileDeletion, SpeakerSampleBlobRef, SpeakerSampleSyncMetaUpdate,
    StoredCredentialEnvelope, SyncApplicationRepository, SyncCausalContext, SyncConflict,
    SyncConflictDetail, SyncConflictResolution, SyncConflictSummary, SyncDeviceCursor,
    SyncEntityKey, SyncEntityKind, SyncError, SyncJoinPreview, SyncLocalRepository,
    SyncLocalRuntimeState, SyncOperation, SyncOperationKind, SyncPresetV1, SyncPublishedCheckpoint,
    SyncPublishedSegment, SyncRemoteApplyResult, SyncRemoteSegment, SyncRepositoryFactory,
    SyncScopeConfig, SyncVersion, SyncedSpeakerSamplePayload, entity_dependency_rank,
    is_safe_speaker_id, is_valid_sha256_hex, merge_operations, parse_speaker_sample_field,
    setting_dependency_rank, speaker_sample_field,
};
use sona_core::transcription::transcript::TranscriptSegment;

use crate::{Database, DatabaseError, legacy_change_time};

const DELETE_FIELD: &str = "__entity__";

#[derive(Clone)]
pub struct SqliteSyncRepository {
    db: Arc<Database>,
    clock: Arc<dyn ClockPort>,
}

#[derive(Clone)]
pub struct SqliteSyncRepositoryFactory {
    db: Arc<Database>,
    clock: Arc<dyn ClockPort>,
}

impl SqliteSyncRepositoryFactory {
    pub fn new(db: Arc<Database>, clock: Arc<dyn ClockPort>) -> Self {
        Self { db, clock }
    }
}

impl SyncRepositoryFactory for SqliteSyncRepositoryFactory {
    fn open(&self) -> Result<Option<Arc<dyn SyncApplicationRepository>>, SyncError> {
        SqliteSyncRepository::open_existing(Arc::clone(&self.db), Arc::clone(&self.clock)).map(
            |repository| {
                repository
                    .map(|repository| Arc::new(repository) as Arc<dyn SyncApplicationRepository>)
            },
        )
    }

    fn initialize(
        &self,
        vault_id: &str,
        device_id: &str,
        preset: SyncPresetV1,
    ) -> Result<Arc<dyn SyncApplicationRepository>, SyncError> {
        let scope = SyncScopeConfig::from_preset(preset);
        SqliteSyncRepository::initialize_with_scope(
            Arc::clone(&self.db),
            Arc::clone(&self.clock),
            vault_id,
            device_id,
            preset,
            &scope,
        )
        .map(|repository| Arc::new(repository) as Arc<dyn SyncApplicationRepository>)
    }

    fn initialize_with_scope(
        &self,
        vault_id: &str,
        device_id: &str,
        scope: &SyncScopeConfig,
    ) -> Result<Arc<dyn SyncApplicationRepository>, SyncError> {
        let preset = scope.matched_preset().unwrap_or(SyncPresetV1::Full);
        SqliteSyncRepository::initialize_with_scope(
            Arc::clone(&self.db),
            Arc::clone(&self.clock),
            vault_id,
            device_id,
            preset,
            scope,
        )
        .map(|repository| Arc::new(repository) as Arc<dyn SyncApplicationRepository>)
    }

    fn initialize_for_join_with_scope(
        &self,
        vault_id: &str,
        device_id: &str,
        scope: &SyncScopeConfig,
    ) -> Result<Arc<dyn SyncApplicationRepository>, SyncError> {
        let preset = scope.matched_preset().unwrap_or(SyncPresetV1::Full);
        SqliteSyncRepository::initialize_for_join_with_scope(
            Arc::clone(&self.db),
            Arc::clone(&self.clock),
            vault_id,
            device_id,
            preset,
            scope,
        )
        .map(|repository| Arc::new(repository) as Arc<dyn SyncApplicationRepository>)
    }

    fn preview(
        &self,
        vault_id: &str,
        preview_device_id: &str,
        preset: SyncPresetV1,
        remote_segments: &[SyncRemoteSegment],
    ) -> Result<SyncJoinPreview, SyncError> {
        let scope = SyncScopeConfig::from_preset(preset);
        SqliteSyncRepository::preview_join_with_scope(
            Arc::clone(&self.db),
            Arc::clone(&self.clock),
            vault_id,
            preview_device_id,
            preset,
            &scope,
            remote_segments,
        )
    }

    fn preview_with_scope(
        &self,
        vault_id: &str,
        preview_device_id: &str,
        scope: &SyncScopeConfig,
        remote_segments: &[SyncRemoteSegment],
    ) -> Result<SyncJoinPreview, SyncError> {
        let preset = scope.matched_preset().unwrap_or(SyncPresetV1::Full);
        SqliteSyncRepository::preview_join_with_scope(
            Arc::clone(&self.db),
            Arc::clone(&self.clock),
            vault_id,
            preview_device_id,
            preset,
            scope,
            remote_segments,
        )
    }
}

impl SqliteSyncRepository {
    pub fn open_existing(
        db: Arc<Database>,
        clock: Arc<dyn ClockPort>,
    ) -> Result<Option<Self>, SyncError> {
        let exists = db
            .with_connection(|connection| {
                connection
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM sync_state WHERE id = 1)",
                        [],
                        |row| row.get::<_, bool>(0),
                    )
                    .map_err(DatabaseError::QueryError)
            })
            .map_err(sync_database_error)?;
        Ok(exists.then_some(Self { db, clock }))
    }

    pub fn initialize(
        db: Arc<Database>,
        clock: Arc<dyn ClockPort>,
        vault_id: &str,
        device_id: &str,
        preset: SyncPresetV1,
    ) -> Result<Self, SyncError> {
        let scope = SyncScopeConfig::from_preset(preset);
        Self::initialize_with_scope(db, clock, vault_id, device_id, preset, &scope)
    }

    pub fn initialize_with_scope(
        db: Arc<Database>,
        clock: Arc<dyn ClockPort>,
        vault_id: &str,
        device_id: &str,
        preset: SyncPresetV1,
        scope: &SyncScopeConfig,
    ) -> Result<Self, SyncError> {
        Self::initialize_with_scope_internal(db, clock, vault_id, device_id, preset, scope, true)
    }

    pub fn initialize_for_join_with_scope(
        db: Arc<Database>,
        clock: Arc<dyn ClockPort>,
        vault_id: &str,
        device_id: &str,
        preset: SyncPresetV1,
        scope: &SyncScopeConfig,
    ) -> Result<Self, SyncError> {
        Self::initialize_with_scope_internal(db, clock, vault_id, device_id, preset, scope, false)
    }

    fn initialize_with_scope_internal(
        db: Arc<Database>,
        clock: Arc<dyn ClockPort>,
        vault_id: &str,
        device_id: &str,
        preset: SyncPresetV1,
        scope: &SyncScopeConfig,
        seed_all_baseline: bool,
    ) -> Result<Self, SyncError> {
        validate_identifier(vault_id, "vault ID")?;
        validate_identifier(device_id, "device ID")?;
        let now_ms = clock.now_ms()?;
        let preset_json = serde_json::to_string(&preset).map_err(sync_serialization_error)?;
        let scope_json = serde_json::to_string(scope).map_err(sync_serialization_error)?;
        db.with_rw_transaction(|transaction| {
            let inserted = transaction.execute(
                "INSERT OR IGNORE INTO sync_state (
                    id, vault_id, device_id, preset, scope_json
                 ) VALUES (1, ?1, ?2, ?3, ?4)",
                params![vault_id, device_id, preset_json, scope_json],
            )?;
            let existing = transaction.query_row(
                "SELECT vault_id, device_id FROM sync_state WHERE id = 1",
                [],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )?;
            if existing.0 != vault_id || existing.1 != device_id {
                return Err(DatabaseError::Internal(
                    "SQLite sync repository is already connected to another vault or device."
                        .to_string(),
                ));
            }
            if inserted == 1 {
                if seed_all_baseline {
                    seed_sync_baseline_for_scope_in_transaction(transaction, scope, now_ms)?;
                } else {
                    // Pull-First Join: seed only pre-existing local user content (projects/history/rules)
                    // before pulling remote segments; settings and library defaults are diff-seeded after pull.
                    seed_user_content_baseline_for_scope_in_transaction(
                        transaction,
                        scope,
                        now_ms,
                    )?;
                }
            }
            Ok(())
        })
        .map_err(sync_database_error)?;
        Ok(Self { db, clock })
    }

    pub fn preview_join(
        db: Arc<Database>,
        clock: Arc<dyn ClockPort>,
        vault_id: &str,
        preview_device_id: &str,
        preset: SyncPresetV1,
        remote_segments: &[SyncRemoteSegment],
    ) -> Result<SyncJoinPreview, SyncError> {
        let scope = SyncScopeConfig::from_preset(preset);
        Self::preview_join_with_scope(
            db,
            clock,
            vault_id,
            preview_device_id,
            preset,
            &scope,
            remote_segments,
        )
    }

    pub fn preview_join_with_scope(
        db: Arc<Database>,
        clock: Arc<dyn ClockPort>,
        vault_id: &str,
        preview_device_id: &str,
        preset: SyncPresetV1,
        scope: &SyncScopeConfig,
        remote_segments: &[SyncRemoteSegment],
    ) -> Result<SyncJoinPreview, SyncError> {
        validate_identifier(vault_id, "vault ID")?;
        validate_identifier(preview_device_id, "preview device ID")?;
        let now_ms = clock.now_ms()?;
        let preset_json = serde_json::to_string(&preset).map_err(sync_serialization_error)?;
        let scope_json = serde_json::to_string(scope).map_err(sync_serialization_error)?;
        db.with_write_connection(|connection| {
            let transaction = connection
                .unchecked_transaction()
                .map_err(DatabaseError::QueryError)?;
            let preview = (|| {
                transaction.execute(
                    "INSERT INTO sync_state (id, vault_id, device_id, preset, scope_json)
                     VALUES (1, ?1, ?2, ?3, ?4)",
                    params![vault_id, preview_device_id, preset_json, scope_json],
                )?;
                seed_user_content_baseline_for_scope_in_transaction(&transaction, scope, now_ms)?;
                let remote_operation_count =
                    remote_segments.iter().fold(0_u64, |count, segment| {
                        count.saturating_add(
                            u64::try_from(segment.operations.len()).unwrap_or(u64::MAX),
                        )
                    });
                let projected_conflict_count = apply_remote_segments_in_transaction(
                    &transaction,
                    Some(scope),
                    remote_segments,
                    now_ms,
                )?
                .conflict_count;
                seed_local_diff_after_join_in_transaction(&transaction, scope)?;
                let local_operation_count =
                    transaction.query_row("SELECT COUNT(*) FROM sync_outbox", [], |row| {
                        row.get::<_, i64>(0)
                    })?;
                Ok(SyncJoinPreview {
                    local_operation_count: u64::try_from(local_operation_count).unwrap_or(0),
                    remote_operation_count,
                    projected_conflict_count,
                })
            })();
            let rollback = transaction.rollback().map_err(DatabaseError::QueryError);
            match (preview, rollback) {
                (Err(error), _) => Err(error),
                (Ok(_), Err(error)) => Err(error),
                (Ok(preview), Ok(())) => Ok(preview),
            }
        })
        .map_err(sync_database_error)
    }

    pub fn record_local_operation(&self, operation: &SyncOperation) -> Result<(), SyncError> {
        self.db
            .with_rw_transaction(|transaction| {
                record_sync_operation_in_transaction(transaction, operation)
            })
            .map_err(sync_database_error)
    }

    pub fn list_unresolved_conflicts(&self) -> Result<Vec<SyncConflict>, SyncError> {
        self.db
            .with_connection(|connection| {
                let mut statement = connection.prepare(
                    "SELECT conflict_json
                     FROM sync_conflicts
                     WHERE resolved_at IS NULL
                     ORDER BY created_at, conflict_id",
                )?;
                statement
                    .query_map([], |row| row.get::<_, String>(0))?
                    .map(|row| {
                        let json = row?;
                        serde_json::from_str(&json).map_err(DatabaseError::SerializationError)
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(sync_database_error)
    }

    pub fn list_conflict_summaries(&self) -> Result<Vec<SyncConflictSummary>, SyncError> {
        self.db
            .with_connection(|connection| {
                let mut statement = connection.prepare(
                    "SELECT conflict_id, field_name, conflict_json, created_at
                     FROM sync_conflicts
                     WHERE resolved_at IS NULL
                     ORDER BY created_at, conflict_id",
                )?;
                let rows = statement.query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                })?;
                rows.map(|row| {
                    let (conflict_id, field_name, json, created_at) = row?;
                    let conflict: SyncConflict = serde_json::from_str(&json)?;
                    conflict_summary(connection, conflict_id, field_name, created_at, &conflict)
                })
                .collect::<Result<Vec<_>, _>>()
            })
            .map_err(sync_database_error)
    }

    pub fn get_conflict_detail(
        &self,
        conflict_id: &str,
    ) -> Result<Option<SyncConflictDetail>, SyncError> {
        self.db
            .with_connection(|connection| {
                let row = connection
                    .query_row(
                        "SELECT field_name, conflict_json, created_at
                         FROM sync_conflicts
                         WHERE conflict_id = ?1 AND resolved_at IS NULL",
                        [conflict_id],
                        |row| {
                            Ok((
                                row.get::<_, String>(0)?,
                                row.get::<_, String>(1)?,
                                row.get::<_, i64>(2)?,
                            ))
                        },
                    )
                    .optional()?;
                let Some((field_name, json, created_at)) = row else {
                    return Ok(None);
                };
                let conflict: SyncConflict = serde_json::from_str(&json)?;
                let summary = conflict_summary(
                    connection,
                    conflict_id.to_string(),
                    field_name,
                    created_at,
                    &conflict,
                )?;
                Ok(Some(SyncConflictDetail {
                    summary,
                    current: conflict.winner,
                    conflicting: conflict.loser,
                    current_device_name: None,
                    conflicting_device_name: None,
                }))
            })
            .map_err(sync_database_error)
    }

    pub fn resolve_conflict(
        &self,
        conflict_id: &str,
        resolution: SyncConflictResolution,
        resolved_at_ms: u64,
    ) -> Result<(), SyncError> {
        self.db
            .with_rw_transaction(|transaction| {
                let json = transaction
                    .query_row(
                        "SELECT conflict_json FROM sync_conflicts
                         WHERE conflict_id = ?1 AND resolved_at IS NULL",
                        [conflict_id],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?
                    .ok_or_else(|| {
                        DatabaseError::NotFoundError(format!(
                            "Sync conflict not found: {conflict_id}"
                        ))
                    })?;
                let conflict: SyncConflict = serde_json::from_str(&json)?;
                match resolution {
                    SyncConflictResolution::KeepCurrent => {}
                    SyncConflictResolution::UseConflicting => {
                        let mut tracker = DictionaryReconcileTracker::default();
                        if !conflict.entity_snapshot.is_empty() {
                            let mut ops = conflict.entity_snapshot.clone();
                            let loser_key = (
                                conflict.loser.entity.kind,
                                conflict.loser.entity.id.clone(),
                                operation_field(&conflict.loser.kind).to_string(),
                            );
                            if matches!(conflict.loser.kind, SyncOperationKind::SetField { .. }) {
                                ops.retain(|op| {
                                    (
                                        op.entity.kind,
                                        op.entity.id.clone(),
                                        operation_field(&op.kind).to_string(),
                                    ) != loser_key
                                });
                                ops.push(conflict.loser.clone());
                            } else if !ops.iter().any(|op| {
                                (
                                    op.entity.kind,
                                    op.entity.id.clone(),
                                    operation_field(&op.kind).to_string(),
                                ) == loser_key
                            }) {
                                ops.push(conflict.loser.clone());
                            }
                            ops.sort_by_key(|op| entity_dependency_rank(op.entity.kind));
                            for op in ops {
                                let field_name = operation_field(&op.kind).to_string();
                                let op_key = (op.entity.kind, op.entity.id.clone(), field_name.clone());
                                if op_key != loser_key {
                                    let kind_json = entity_kind_json(op.entity.kind)?;
                                    let has_tombstone = load_entity_version(
                                        transaction,
                                        &kind_json,
                                        &op.entity.id,
                                        DELETE_FIELD,
                                    )?
                                    .is_some();
                                    if !has_tombstone
                                        && let Some(existing) = load_entity_version(
                                            transaction,
                                            &kind_json,
                                            &op.entity.id,
                                            &field_name,
                                        )?
                                        && matches!(existing.kind, SyncOperationKind::SetField { .. })
                                    {
                                        continue;
                                    }
                                }
                                record_local_change_in_transaction(
                                    transaction,
                                    op.entity.kind,
                                    &op.entity.id,
                                    op.kind.clone(),
                                    resolved_at_ms,
                                    None,
                                )?;
                                let applied = apply_domain_operation(transaction, &op)?;
                                if applied {
                                    tracker.record(&op);
                                }
                                if !applied || op.entity.kind == SyncEntityKind::CredentialProfile {
                                    let kind_json = entity_kind_json(op.entity.kind)?;
                                    transaction.execute(
                                        "UPDATE sync_entity_versions
                                         SET applied_to_domain = 0
                                         WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name = ?3",
                                        params![kind_json, op.entity.id, field_name],
                                    )?;
                                }
                            }
                        } else {
                            record_local_change_in_transaction(
                                transaction,
                                conflict.loser.entity.kind,
                                &conflict.loser.entity.id,
                                conflict.loser.kind.clone(),
                                resolved_at_ms,
                                None,
                            )?;
                            let applied = apply_domain_operation(transaction, &conflict.loser)?;
                            if applied {
                                tracker.record(&conflict.loser);
                            }
                            if !applied
                                || conflict.loser.entity.kind == SyncEntityKind::CredentialProfile
                            {
                                let kind_json = entity_kind_json(conflict.loser.entity.kind)?;
                                let field_name = operation_field(&conflict.loser.kind);
                                transaction.execute(
                                    "UPDATE sync_entity_versions
                                     SET applied_to_domain = 0
                                     WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name = ?3",
                                    params![kind_json, conflict.loser.entity.id, field_name],
                                )?;
                            }
                        }
                        reconcile_dictionary_after_remote_apply(
                            transaction,
                            &tracker,
                            resolved_at_ms,
                            true,
                        )?;
                    }
                    SyncConflictResolution::KeepBoth => {
                        preserve_conflicting_transcript_snapshot(
                            transaction,
                            &conflict,
                            resolved_at_ms,
                        )?;
                    }
                }
                transaction.execute(
                    "UPDATE sync_conflicts SET resolved_at = ?1 WHERE conflict_id = ?2",
                    params![
                        u64_to_i64(resolved_at_ms, "conflict resolution time")?,
                        conflict_id,
                    ],
                )?;
                Ok(())
            })
            .map_err(sync_database_error)
    }

    pub fn change_preset(
        &self,
        next: SyncPresetV1,
        confirm_shrink: bool,
    ) -> Result<u64, SyncError> {
        let (current_raw, current_scope_json): (String, Option<String>) = self
            .db
            .with_connection(|connection| {
                Ok(connection.query_row(
                    "SELECT preset, scope_json FROM sync_state WHERE id = 1",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?)
            })
            .map_err(sync_database_error)?;
        let current = parse_preset(current_raw.clone())
            .map_err(|err| sync_database_error(DatabaseError::QueryError(err)))?;
        let prev_scope_initial =
            parse_scope_or_preset(current_raw, current_scope_json).map_err(sync_database_error)?;
        let next_scope = SyncScopeConfig::from_preset(next);
        if current == next && prev_scope_initial == next_scope {
            return Ok(0);
        }
        validate_scope_transition(&prev_scope_initial, &next_scope, confirm_shrink)
            .map_err(sync_database_error)?;
        let now_ms = self.clock.now_ms()?;

        self.db
            .with_rw_transaction(|transaction| {
                let (device_id, persisted_current_raw, persisted_scope_json): (
                    String,
                    String,
                    Option<String>,
                ) = transaction.query_row(
                    "SELECT device_id, preset, scope_json FROM sync_state WHERE id = 1",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?;
                let persisted_current = parse_preset(persisted_current_raw.clone())?;
                let prev_scope =
                    parse_scope_or_preset(persisted_current_raw, persisted_scope_json)?;
                if persisted_current != current || prev_scope != prev_scope_initial {
                    return Err(DatabaseError::Internal(
                        "SQLite sync preset changed concurrently; retry the operation.".to_string(),
                    ));
                }

                let shrinking = scope_is_shrinking(&prev_scope, &next_scope);
                let mut tombstone_count = 0_u64;
                if shrinking {
                    let entities = sync_entities_excluded_by_preset(transaction, next)?;
                    for (kind, entity_id) in entities {
                        record_local_forced_delete_in_transaction(
                            transaction,
                            kind,
                            &entity_id,
                            now_ms,
                        )?;
                        tombstone_count += 1;
                    }
                }

                transaction.execute(
                    "UPDATE sync_state
                     SET preset = ?1, scope_json = ?2, checkpoint_required = 1
                     WHERE id = 1",
                    params![
                        serde_json::to_string(&next)?,
                        serde_json::to_string(&next_scope)?
                    ],
                )?;

                materialize_newly_enabled_remote_versions(
                    transaction,
                    &device_id,
                    &prev_scope,
                    &next_scope,
                )?;
                prune_outbox_outside_scope_in_transaction(transaction, &next_scope)?;
                seed_missing_baseline_for_newly_enabled_scope(
                    transaction,
                    &prev_scope,
                    &next_scope,
                    now_ms,
                )?;
                Ok(tombstone_count)
            })
            .map_err(sync_database_error)
    }

    pub fn update_scope_non_destructive(
        &self,
        next_scope: &SyncScopeConfig,
    ) -> Result<(), SyncError> {
        let now_ms = self.clock.now_ms()?;
        let next_preset = next_scope.matched_preset().unwrap_or(SyncPresetV1::Full);
        let next_preset_json =
            serde_json::to_string(&next_preset).map_err(sync_serialization_error)?;
        let next_scope_json =
            serde_json::to_string(next_scope).map_err(sync_serialization_error)?;
        self.db
            .with_rw_transaction(|transaction| {
                let (device_id, current_preset, current_scope_json): (
                    String,
                    String,
                    Option<String>,
                ) = transaction.query_row(
                    "SELECT device_id, preset, scope_json FROM sync_state WHERE id = 1",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?;
                let prev_scope = parse_scope_or_preset(current_preset, current_scope_json)?;

                transaction.execute(
                    "UPDATE sync_state
                     SET preset = ?1, scope_json = ?2, checkpoint_required = 1
                     WHERE id = 1",
                    params![next_preset_json, next_scope_json],
                )?;

                materialize_newly_enabled_remote_versions(
                    transaction,
                    &device_id,
                    &prev_scope,
                    next_scope,
                )?;
                prune_outbox_outside_scope_in_transaction(transaction, next_scope)?;
                seed_missing_baseline_for_newly_enabled_scope(
                    transaction,
                    &prev_scope,
                    next_scope,
                    now_ms,
                )?;
                Ok(())
            })
            .map_err(sync_database_error)
    }

    pub fn seed_local_diff_after_join(&self, scope: &SyncScopeConfig) -> Result<u64, SyncError> {
        self.db
            .with_rw_transaction(|transaction| {
                seed_local_diff_after_join_in_transaction(transaction, scope)
            })
            .map_err(sync_database_error)
    }

    pub fn prune_expired_tombstones(
        &self,
        cutoff_ms: u64,
        min_observed_by_source: &BTreeMap<String, u64>,
    ) -> Result<u64, SyncError> {
        self.db
            .with_rw_transaction(|transaction| {
                prune_expired_tombstones_in_transaction(
                    transaction,
                    cutoff_ms,
                    min_observed_by_source,
                )
            })
            .map_err(sync_database_error)
    }

    pub fn load_credential_envelopes(&self) -> Result<Vec<StoredCredentialEnvelope>, SyncError> {
        self.db
            .with_connection(|connection| {
                let entity_kind = entity_kind_json(SyncEntityKind::CredentialProfile)?;
                let mut statement = connection.prepare_cached(
                    "SELECT entity_id, field_name, operation_json, applied_to_domain
                     FROM sync_entity_versions
                     WHERE entity_kind = ?1
                     ORDER BY entity_id, field_name",
                )?;
                let rows = statement.query_map([entity_kind], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)? != 0,
                    ))
                })?;
                let mut grouped = BTreeMap::<String, StoredCredentialEnvelope>::new();
                for row in rows {
                    let (entity_id, field_name, op_json, applied_to_domain) = row?;
                    let op: SyncOperation = serde_json::from_str(&op_json)?;
                    let entry = grouped.entry(entity_id.clone()).or_insert_with(|| {
                        StoredCredentialEnvelope {
                            entity_id,
                            envelope: None,
                            deleted: false,
                            applied_to_domain,
                            updated_at_ms: op.version.clock.physical_ms,
                        }
                    });
                    match &op.kind {
                        SyncOperationKind::DeleteEntity => {
                            entry.deleted = true;
                            entry.envelope = None;
                            entry.applied_to_domain = applied_to_domain;
                            entry.updated_at_ms = op.version.clock.physical_ms;
                        }
                        SyncOperationKind::SetField { field, value }
                            if field == "envelope" && field_name == "envelope" =>
                        {
                            entry.envelope = value.as_str().map(str::to_string);
                            entry.deleted = false;
                            entry.applied_to_domain = applied_to_domain;
                            entry.updated_at_ms = op.version.clock.physical_ms;
                        }
                        _ => {}
                    }
                }
                Ok(grouped.into_values().collect())
            })
            .map_err(sync_database_error)
    }

    pub fn mark_credential_envelopes_applied(
        &self,
        entity_ids: &[String],
    ) -> Result<(), SyncError> {
        self.set_credential_envelopes_applied(entity_ids, true)
    }

    pub fn mark_credential_envelopes_unapplied(
        &self,
        entity_ids: &[String],
    ) -> Result<(), SyncError> {
        self.set_credential_envelopes_applied(entity_ids, false)
    }

    fn set_credential_envelopes_applied(
        &self,
        entity_ids: &[String],
        applied: bool,
    ) -> Result<(), SyncError> {
        if entity_ids.is_empty() {
            return Ok(());
        }
        self.db
            .with_rw_transaction(|transaction| {
                let entity_kind = entity_kind_json(SyncEntityKind::CredentialProfile)?;
                let mut statement = transaction.prepare_cached(
                    "UPDATE sync_entity_versions
                     SET applied_to_domain = ?1
                     WHERE entity_kind = ?2 AND entity_id = ?3",
                )?;
                let flag = i64::from(applied);
                for entity_id in entity_ids {
                    statement.execute(params![flag, entity_kind, entity_id])?;
                }
                Ok(())
            })
            .map_err(sync_database_error)
    }

    pub fn record_credential_envelope_changes(
        &self,
        upserts: &[(String, String)],
        deletes: &[String],
        now_ms: u64,
    ) -> Result<(), SyncError> {
        let timestamped_upserts: Vec<(String, String, u64)> = upserts
            .iter()
            .map(|(entity_id, envelope)| (entity_id.clone(), envelope.clone(), now_ms))
            .collect();
        self.record_credential_envelope_changes_with_timestamps(
            &timestamped_upserts,
            deletes,
            now_ms,
        )
    }

    pub fn record_credential_envelope_changes_with_timestamps(
        &self,
        upserts: &[(String, String, u64)],
        deletes: &[String],
        now_ms: u64,
    ) -> Result<(), SyncError> {
        if upserts.is_empty() && deletes.is_empty() {
            return Ok(());
        }
        self.db
            .with_rw_transaction(|transaction| {
                for (entity_id, envelope, updated_at_ms) in upserts {
                    let op_ts = if *updated_at_ms > 0 {
                        (*updated_at_ms).min(now_ms)
                    } else {
                        now_ms
                    };
                    record_local_field_change_in_transaction(
                        transaction,
                        SyncEntityKind::CredentialProfile,
                        entity_id,
                        "envelope",
                        Value::String(envelope.clone()),
                        op_ts,
                    )?;
                }
                for entity_id in deletes {
                    record_local_delete_in_transaction(
                        transaction,
                        SyncEntityKind::CredentialProfile,
                        entity_id,
                        now_ms,
                    )?;
                }
                Ok(())
            })
            .map_err(sync_database_error)
    }

    pub fn validate_preset_change(
        &self,
        next: SyncPresetV1,
        confirm_shrink: bool,
    ) -> Result<(), SyncError> {
        self.db
            .with_connection(|connection| {
                let (current_raw, current_scope_json): (String, Option<String>) = connection
                    .query_row(
                        "SELECT preset, scope_json FROM sync_state WHERE id = 1",
                        [],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )?;
                let prev_scope = parse_scope_or_preset(current_raw, current_scope_json)?;
                let next_scope = SyncScopeConfig::from_preset(next);
                validate_scope_transition(&prev_scope, &next_scope, confirm_shrink)
            })
            .map_err(sync_database_error)
    }

    pub fn pending_operation_count(&self) -> Result<u64, SyncError> {
        let state = self.load_runtime_state()?;
        self.db
            .with_connection(|connection| {
                let mut statement = connection.prepare_cached(
                    "SELECT entity_kind, entity_id, field_name, force_publish FROM sync_outbox",
                )?;
                let mut rows = statement.query([])?;
                let mut count = 0_u64;
                while let Some(row) = rows.next()? {
                    if stored_field_allowed(row, &state.scope)? || row.get::<_, i64>(3)? != 0 {
                        count = count.saturating_add(1);
                    }
                }
                Ok(count)
            })
            .map_err(sync_database_error)
    }

    pub fn unresolved_conflict_count(&self) -> Result<u64, SyncError> {
        self.db
            .with_connection(|connection| {
                connection
                    .query_row(
                        "SELECT COUNT(*) FROM sync_conflicts WHERE resolved_at IS NULL",
                        [],
                        |row| row.get::<_, i64>(0),
                    )
                    .map_err(DatabaseError::QueryError)
            })
            .map_err(sync_database_error)
            .and_then(|count| {
                u64::try_from(count).map_err(|error| SyncError::LocalRepository(error.to_string()))
            })
    }

    pub fn disconnect(&self) -> Result<(), SyncError> {
        self.db
            .with_rw_transaction(|transaction| {
                transaction.execute("DELETE FROM sync_conflicts", [])?;
                transaction.execute("DELETE FROM sync_entity_versions", [])?;
                transaction.execute("DELETE FROM sync_delete_snapshots", [])?;
                transaction.execute("DELETE FROM sync_outbox", [])?;
                transaction.execute("DELETE FROM sync_device_cursors", [])?;
                transaction.execute("DELETE FROM sync_speaker_blobs", [])?;
                transaction.execute(
                    "UPDATE speaker_profile_samples SET content_hash = '', byte_size = 0",
                    [],
                )?;
                transaction.execute("DELETE FROM sync_state", [])?;
                Ok(())
            })
            .map_err(sync_database_error)
    }

    pub fn is_paused(&self) -> Result<bool, SyncError> {
        self.db
            .with_connection(|connection| {
                connection
                    .query_row("SELECT paused FROM sync_state WHERE id = 1", [], |row| {
                        Ok(row.get::<_, i64>(0)? != 0)
                    })
                    .map_err(DatabaseError::QueryError)
            })
            .map_err(sync_database_error)
    }

    pub fn set_paused(&self, paused: bool) -> Result<(), SyncError> {
        self.db
            .with_rw_transaction(|transaction| {
                transaction.execute(
                    "UPDATE sync_state SET paused = ?1 WHERE id = 1",
                    [i64::from(paused)],
                )?;
                Ok(())
            })
            .map_err(sync_database_error)
    }
}

fn scope_is_shrinking(prev: &SyncScopeConfig, next: &SyncScopeConfig) -> bool {
    (prev.projects_and_history && !next.projects_and_history)
        || (prev.vocabularies && !next.vocabularies)
        || (prev.templates_and_prompts && !next.templates_and_prompts)
        || (prev.speaker_profiles && !next.speaker_profiles)
        || (prev.general_settings && !next.general_settings)
        || (prev.ai_and_asr_configs && !next.ai_and_asr_configs)
        || (prev.sync_active_engine_selections && !next.sync_active_engine_selections)
        || (prev.automation_rules && !next.automation_rules)
        || (prev.media_servers && !next.media_servers)
        || (prev.credentials.llm_providers && !next.credentials.llm_providers)
        || (prev.credentials.asr_providers && !next.credentials.asr_providers)
        || (prev.credentials.media_servers && !next.credentials.media_servers)
        || (prev.credentials.http_api_server && !next.credentials.http_api_server)
}

fn validate_scope_transition(
    prev: &SyncScopeConfig,
    next: &SyncScopeConfig,
    confirm_shrink: bool,
) -> Result<(), DatabaseError> {
    if scope_is_shrinking(prev, next) && !confirm_shrink {
        Err(DatabaseError::Internal(
            "Shrinking the sync preset requires explicit confirmation.".to_string(),
        ))
    } else {
        Ok(())
    }
}

fn sync_entities_excluded_by_preset(
    transaction: &Transaction<'_>,
    next: SyncPresetV1,
) -> Result<BTreeSet<(SyncEntityKind, String)>, DatabaseError> {
    let next_scope = SyncScopeConfig::from_preset(next);
    let mut statement = transaction.prepare_cached(
        "SELECT DISTINCT entity_kind, entity_id
         FROM sync_entity_versions
         ORDER BY entity_kind, entity_id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut entities = BTreeSet::new();
    for row in rows {
        let (kind_json, entity_id) = row?;
        let kind: SyncEntityKind = serde_json::from_str(&kind_json)?;
        if kind == SyncEntityKind::Setting
            && sona_core::config::is_retired_setting_entity_id(&entity_id)
        {
            continue;
        }
        if !entity_field_allowed_for_scope(&next_scope, kind, &entity_id, DELETE_FIELD) {
            entities.insert((kind, entity_id));
        }
    }
    Ok(entities)
}

fn seed_sync_baseline_for_scope_in_transaction(
    transaction: &Transaction<'_>,
    scope: &SyncScopeConfig,
    now_ms: u64,
) -> Result<(), DatabaseError> {
    seed_user_content_baseline_for_scope_in_transaction(transaction, scope, now_ms)?;
    if scope.vocabularies
        || scope.templates_and_prompts
        || scope.speaker_profiles
        || scope.ai_and_asr_configs
        || scope.media_servers
    {
        crate::config_store::seed_sync_config_baseline_in_transaction(transaction)?;
    }
    Ok(())
}

fn seed_user_content_baseline_for_scope_in_transaction(
    transaction: &Transaction<'_>,
    scope: &SyncScopeConfig,
    now_ms: u64,
) -> Result<(), DatabaseError> {
    if scope.projects_and_history {
        for project in crate::project::load_projects_in_transaction(transaction)? {
            let sort_order = project.sort_order;
            crate::project::record_project_sync_fields(transaction, &project, Some(sort_order))?;
        }
        seed_history_baseline_in_transaction(transaction, now_ms)?;
    }
    if scope.automation_rules {
        crate::automation::seed_sync_automation_baseline_in_transaction(transaction)?;
    }
    Ok(())
}

fn seed_local_diff_after_join_in_transaction(
    transaction: &Transaction<'_>,
    scope: &SyncScopeConfig,
) -> Result<u64, DatabaseError> {
    let before = transaction.query_row("SELECT COUNT(*) FROM sync_outbox", [], |row| {
        row.get::<_, i64>(0)
    })?;
    if scope.vocabularies
        || scope.templates_and_prompts
        || scope.speaker_profiles
        || scope.ai_and_asr_configs
        || scope.media_servers
    {
        let empty_prev = SyncScopeConfig::from_preset(SyncPresetV1::Content);
        crate::config_store::seed_missing_sync_config_baseline_in_transaction(
            transaction,
            &empty_prev,
        )?;
    }
    let after = transaction.query_row("SELECT COUNT(*) FROM sync_outbox", [], |row| {
        row.get::<_, i64>(0)
    })?;
    Ok(u64::try_from((after - before).max(0)).unwrap_or(0))
}

fn prune_outbox_outside_scope_in_transaction(
    transaction: &Transaction<'_>,
    next_scope: &SyncScopeConfig,
) -> Result<(), DatabaseError> {
    // Decide from the same indexed key used for pending counts. Finish the
    // scan before deleting; never collect the library's JSON payloads here.
    let mut excluded = Vec::new();
    {
        let mut statement = transaction.prepare_cached(
            "SELECT entity_kind, entity_id, field_name, operation_id
             FROM sync_outbox WHERE force_publish = 0",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            if !stored_field_allowed(row, next_scope)? {
                excluded.push((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ));
            }
        }
    }
    let mut remove =
        transaction.prepare_cached("DELETE FROM sync_outbox WHERE operation_id = ?1")?;
    let mut current = transaction.prepare_cached(
        "SELECT operation_json FROM sync_entity_versions
         WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name = ?3 AND published = 0",
    )?;
    let mut discard = transaction.prepare_cached(
        "DELETE FROM sync_entity_versions
         WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name = ?3 AND published = 0",
    )?;
    for (kind, id, field, operation_id) in excluded {
        remove.execute([&operation_id])?;
        let key = params![kind, id, field];
        let matches = current
            .query_row(key, |row| {
                Ok(serde_json::from_str::<SyncOperation>(row_text(row, 0)?)
                    .is_ok_and(|op| op.operation_id == operation_id))
            })
            .optional()?;
        if matches == Some(true) {
            discard.execute(key)?;
        }
    }
    Ok(())
}

fn prune_expired_tombstones_in_transaction(
    transaction: &Transaction<'_>,
    cutoff_ms: u64,
    min_observed_by_source: &BTreeMap<String, u64>,
) -> Result<u64, DatabaseError> {
    let last_checkpoint_seq = transaction
        .query_row(
            "SELECT last_checkpoint_sequence FROM sync_state WHERE id = 1",
            [],
            |row| row.get::<_, Option<i64>>(0),
        )?
        .map(|v| i64_to_u64(v, "last checkpoint sequence"))
        .transpose()?;
    let local_device_id: String =
        transaction.query_row("SELECT device_id FROM sync_state WHERE id = 1", [], |row| {
            row.get(0)
        })?;
    let rows = {
        let mut statement = transaction.prepare_cached(
            "SELECT entity_kind, entity_id, operation_json
             FROM sync_entity_versions
             WHERE field_name = ?1 AND published = 1",
        )?;
        statement
            .query_map([DELETE_FIELD], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
    };
    let mut pruned = 0_u64;
    for (entity_kind, entity_id, op_json) in rows {
        let op: SyncOperation = serde_json::from_str(&op_json)?;
        if op.version.clock.physical_ms > cutoff_ms {
            continue;
        }
        let locally_covered = if op.source_device_id == local_device_id {
            last_checkpoint_seq.is_some_and(|seq| op.source_sequence <= seq)
        } else {
            true
        };
        if !locally_covered {
            continue;
        }
        let peers_covered = if min_observed_by_source.is_empty() {
            true
        } else {
            min_observed_by_source
                .get(&op.source_device_id)
                .is_some_and(|min_seq| *min_seq >= op.source_sequence)
        };
        if !peers_covered {
            continue;
        }
        transaction.execute(
            "DELETE FROM sync_entity_versions
             WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name = ?3",
            params![entity_kind, entity_id, DELETE_FIELD],
        )?;
        transaction.execute(
            "DELETE FROM sync_delete_snapshots
             WHERE entity_kind = ?1 AND entity_id = ?2",
            params![entity_kind, entity_id],
        )?;
        pruned = pruned.saturating_add(1);
    }
    Ok(pruned)
}

fn materialize_newly_enabled_remote_versions(
    transaction: &Transaction<'_>,
    local_device_id: &str,
    prev_scope: &SyncScopeConfig,
    next_scope: &SyncScopeConfig,
) -> Result<(), DatabaseError> {
    let ops_to_apply = scoped_versions(
        &mut transaction.prepare_cached(
            "SELECT entity_kind, entity_id, field_name, operation_json
             FROM sync_entity_versions WHERE applied_to_domain = 0",
        )?,
        next_scope,
        |op| {
            op.source_device_id != local_device_id
                && op.entity.kind != SyncEntityKind::CredentialProfile
                && !operation_allowed_for_scope(prev_scope, op)
        },
    )?;
    let mut tracker = DictionaryReconcileTracker::default();
    let mut transcripts = TranscriptBatch::default();
    for op in ops_to_apply {
        if transcripts.apply_owned(transaction, &op)? {
            tracker.record(&op);
            let kind_json = entity_kind_json(op.entity.kind)?;
            let field_name = operation_field(&op.kind);
            transaction.execute(
                "UPDATE sync_entity_versions
                 SET applied_to_domain = 1
                 WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name = ?3",
                params![kind_json, op.entity.id, field_name],
            )?;
        }
    }
    transcripts.flush(transaction)?;
    reconcile_dictionary_after_remote_apply(
        transaction,
        &tracker,
        self_clock_fallback_ms(transaction),
        false,
    )?;
    Ok(())
}

fn seed_missing_baseline_for_newly_enabled_scope(
    transaction: &Transaction<'_>,
    prev_scope: &SyncScopeConfig,
    next_scope: &SyncScopeConfig,
    now_ms: u64,
) -> Result<(), DatabaseError> {
    let projects_newly_enabled =
        !prev_scope.projects_and_history && next_scope.projects_and_history;
    let config_newly_enabled = (!prev_scope.vocabularies && next_scope.vocabularies)
        || (!prev_scope.templates_and_prompts && next_scope.templates_and_prompts)
        || (!prev_scope.speaker_profiles && next_scope.speaker_profiles)
        || (!prev_scope.ai_and_asr_configs && next_scope.ai_and_asr_configs)
        || (!prev_scope.media_servers && next_scope.media_servers);
    let automation_newly_enabled = !prev_scope.automation_rules && next_scope.automation_rules;

    if !projects_newly_enabled && !config_newly_enabled && !automation_newly_enabled {
        return Ok(());
    }

    if projects_newly_enabled {
        for project in crate::project::load_projects_in_transaction(transaction)? {
            if !has_any_entity_version(transaction, SyncEntityKind::Project, &project.id)? {
                let sort_order = project.sort_order;
                crate::project::record_project_sync_fields(
                    transaction,
                    &project,
                    Some(sort_order),
                )?;
            }
        }
        seed_history_baseline_with_filter(transaction, now_ms, Some(prev_scope))?;
    }
    if config_newly_enabled {
        crate::config_store::seed_missing_sync_config_baseline_in_transaction(
            transaction,
            prev_scope,
        )?;
    }
    if automation_newly_enabled {
        let state = crate::automation::load_automation_in_transaction(transaction)?;
        let mut missing_rules = Vec::new();
        for rule in state.rules {
            if !has_any_entity_version(transaction, SyncEntityKind::AutomationRule, &rule.id)? {
                missing_rules.push(rule);
            }
        }
        if !missing_rules.is_empty() {
            crate::automation::record_automation_rules_sync(transaction, &[], &missing_rules)?;
        }
    }
    Ok(())
}

fn has_any_entity_version(
    transaction: &Transaction<'_>,
    kind: SyncEntityKind,
    entity_id: &str,
) -> Result<bool, DatabaseError> {
    let kind_json = entity_kind_json(kind)?;
    let exists: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM sync_entity_versions WHERE entity_kind = ?1 AND entity_id = ?2)",
        params![kind_json, entity_id],
        |row| row.get(0),
    )?;
    Ok(exists)
}

fn seed_history_baseline_in_transaction(
    transaction: &Transaction<'_>,
    fallback_now_ms: u64,
) -> Result<(), DatabaseError> {
    seed_history_baseline_with_filter(transaction, fallback_now_ms, None)
}

fn seed_history_baseline_with_filter(
    transaction: &Transaction<'_>,
    fallback_now_ms: u64,
    prev_scope: Option<&SyncScopeConfig>,
) -> Result<(), DatabaseError> {
    // Each cursor reads domain tables only; recording the baseline writes
    // exclusively to sync tables. Keep at most one decoded document live.
    let mut items = transaction.prepare_cached(
        "SELECT h.id, h.timestamp, h.duration, h.title, h.preview_text, h.icon, h.kind,
                h.project_id, h.deleted_at
         FROM history_items AS h WHERE status = 'complete' ORDER BY id",
    )?;
    let mut rows = items.query([])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let timestamp: i64 = row.get(1)?;
        let duration: f64 = row.get(2)?;
        let title: String = row.get(3)?;
        let preview_text: String = row.get(4)?;
        let icon: Option<String> = row.get(5)?;
        let kind: String = row.get(6)?;
        let project_id: Option<String> = row.get(7)?;
        let deleted_at: Option<i64> = row.get(8)?;
        let now_ms = u64::try_from(timestamp).unwrap_or(0).min(fallback_now_ms);
        for (field, value) in [
            ("timestamp", serde_json::json!(timestamp)),
            ("duration", serde_json::json!(duration)),
            ("title", serde_json::json!(title)),
            ("previewText", serde_json::json!(preview_text)),
            ("icon", serde_json::json!(icon)),
            ("kind", serde_json::json!(kind)),
            ("projectId", serde_json::json!(project_id)),
            ("deletedAt", serde_json::json!(deleted_at)),
        ] {
            record_history_baseline_field(
                transaction,
                SyncEntityKind::HistoryItem,
                &id,
                field,
                value,
                now_ms,
                prev_scope,
            )?;
        }
    }

    let mut transcripts = transaction.prepare_cached(
        "SELECT t.history_id, t.segments FROM history_transcripts t
         JOIN history_items h ON h.id = t.history_id
         WHERE h.status = 'complete' ORDER BY t.history_id",
    )?;
    let mut rows = transcripts.query([])?;
    while let Some(row) = rows.next()? {
        let history_id: String = row.get(0)?;
        let json: String = row.get(1)?;
        // As before, invalid JSON fails the transaction, while a valid JSON
        // document with unrecoverable segment fields seeds an empty order.
        let normalized = match crate::history_store::decode_stored_segments(&json) {
            Ok(segments) => segments,
            Err(DatabaseError::Internal(_)) => Vec::new(),
            Err(error) => return Err(error),
        };
        // Preserve the second pass for legacy timing with trailing empty units.
        let canonical =
            sona_core::transcription::transcript::normalize_transcript_segments(normalized);
        record_transcript_segments_sync_in_transaction(
            transaction,
            &history_id,
            &canonical,
            fallback_now_ms,
            prev_scope,
        )?;
    }
    let mut summaries = transaction.prepare_cached(
        "SELECT s.history_id, s.payload FROM history_summaries s
         JOIN history_items h ON h.id = s.history_id
         WHERE h.status = 'complete' ORDER BY s.history_id",
    )?;
    let mut rows = summaries.query([])?;
    while let Some(row) = rows.next()? {
        let history_id: String = row.get(0)?;
        let document = serde_json::from_str(&row.get::<_, String>(1)?)?;
        record_history_baseline_field(
            transaction,
            SyncEntityKind::HistorySummary,
            &history_id,
            "document",
            document,
            fallback_now_ms,
            prev_scope,
        )?;
    }

    let mut snapshots = transaction.prepare_cached(
        "SELECT s.history_id, s.id, s.reason, s.created_at, s.segment_count, s.segments, s.label, s.pinned
         FROM transcript_snapshots s JOIN history_items h ON h.id = s.history_id
         WHERE h.status = 'complete' ORDER BY s.history_id, s.id",
    )?;
    let mut rows = snapshots.query([])?;
    while let Some(row) = rows.next()? {
        let history_id: String = row.get(0)?;
        let snapshot_id: String = row.get(1)?;
        let reason: String = row.get(2)?;
        let created_at: i64 = row.get(3)?;
        let segment_count: i64 = row.get(4)?;
        let segments: String = row.get(5)?;
        let label: Option<String> = row.get(6)?;
        let pinned: i64 = row.get(7)?;
        let entity_id = format!("{history_id}::{snapshot_id}");
        let now_ms = u64::try_from(created_at).unwrap_or(0);
        for (field, value) in [
            ("document", serde_json::from_str(&segments)?),
            ("reason", serde_json::json!(reason)),
            ("createdAt", serde_json::json!(created_at)),
            ("segmentCount", serde_json::json!(segment_count)),
        ] {
            record_history_baseline_field(
                transaction,
                SyncEntityKind::TranscriptSnapshot,
                &entity_id,
                field,
                value,
                now_ms,
                prev_scope,
            )?;
        }
        if let Some(label) = label {
            record_history_baseline_field(
                transaction,
                SyncEntityKind::TranscriptSnapshot,
                &entity_id,
                "label",
                serde_json::json!(label),
                now_ms,
                prev_scope,
            )?;
        }
        if pinned != 0 {
            record_history_baseline_field(
                transaction,
                SyncEntityKind::TranscriptSnapshot,
                &entity_id,
                "pinned",
                serde_json::json!(true),
                now_ms,
                prev_scope,
            )?;
        }
    }
    Ok(())
}

fn record_history_baseline_field(
    transaction: &Transaction<'_>,
    entity_kind: SyncEntityKind,
    entity_id: &str,
    field: &str,
    value: Value,
    now_ms: u64,
    prev_scope: Option<&SyncScopeConfig>,
) -> Result<(), DatabaseError> {
    if let Some(prev_scope) = prev_scope {
        record_local_field_change_if_absent_for_scope_expand(
            transaction,
            entity_kind,
            entity_id,
            field,
            value,
            now_ms,
            prev_scope,
        )
        .map(|_| ())
    } else {
        record_local_field_change_in_transaction(
            transaction,
            entity_kind,
            entity_id,
            field,
            value,
            now_ms,
        )
    }
}

fn conflict_summary(
    connection: &rusqlite::Connection,
    conflict_id: String,
    field_name: String,
    created_at: i64,
    conflict: &SyncConflict,
) -> Result<SyncConflictSummary, DatabaseError> {
    let entity = conflict.winner.entity.clone();
    let entity_title = resolve_conflict_entity_title(connection, &entity, conflict);
    Ok(SyncConflictSummary {
        conflict_id,
        kind: conflict.kind,
        entity,
        field: (field_name != DELETE_FIELD).then_some(field_name),
        entity_title,
        created_at_ms: i64_to_u64(created_at, "conflict creation time")?,
    })
}

fn resolve_conflict_entity_title(
    connection: &rusqlite::Connection,
    entity: &SyncEntityKey,
    conflict: &SyncConflict,
) -> Option<String> {
    let query_opt = |sql: &str, id: &str| -> Option<String> {
        connection
            .query_row(sql, [id], |row| row.get::<_, Option<String>>(0))
            .optional()
            .ok()
            .flatten()
            .flatten()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };

    let from_db = match entity.kind {
        SyncEntityKind::HistoryItem
        | SyncEntityKind::HistoryTranscript
        | SyncEntityKind::HistorySummary => query_opt(
            "SELECT COALESCE(NULLIF(trim(title), ''), NULLIF(trim(substr(preview_text, 1, 60)), ''))
             FROM history_items WHERE id = ?1",
            &entity.id,
        ),
        SyncEntityKind::TranscriptSnapshot => {
            split_entity_id(&entity.id, "transcript snapshot")
                .ok()
                .and_then(|(history_id, _)| {
                    query_opt(
                        "SELECT COALESCE(NULLIF(trim(title), ''), NULLIF(trim(substr(preview_text, 1, 60)), ''))
                         FROM history_items WHERE id = ?1",
                        history_id,
                    )
                })
        }
        SyncEntityKind::TranscriptSegment => {
            split_entity_id(&entity.id, "transcript segment")
                .ok()
                .and_then(|(history_id, _)| {
                    query_opt(
                        "SELECT COALESCE(NULLIF(trim(title), ''), NULLIF(trim(substr(preview_text, 1, 60)), ''))
                         FROM history_items WHERE id = ?1",
                        history_id,
                    )
                })
        }
        SyncEntityKind::Project => {
            query_opt("SELECT NULLIF(trim(name), '') FROM projects WHERE id = ?1", &entity.id)
        }
        SyncEntityKind::SummaryTemplate => query_opt(
            "SELECT NULLIF(trim(name), '') FROM summary_templates WHERE id = ?1",
            &entity.id,
        ),
        SyncEntityKind::PolishPreset => query_opt(
            "SELECT NULLIF(trim(name), '') FROM polish_presets WHERE id = ?1",
            &entity.id,
        ),
        SyncEntityKind::SpeakerProfile => query_opt(
            "SELECT NULLIF(trim(name), '') FROM speaker_profiles WHERE id = ?1",
            &entity.id,
        ),
        SyncEntityKind::VocabularySet => split_entity_id(&entity.id, "vocabulary set")
            .ok()
            .and_then(|(set_kind, set_id)| {
                connection
                    .query_row(
                        "SELECT NULLIF(trim(name), '') FROM vocabulary_sets WHERE kind = ?1 AND id = ?2",
                        params![set_kind, set_id],
                        |row| row.get::<_, Option<String>>(0),
                    )
                    .optional()
                    .ok()
                    .flatten()
                    .flatten()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            }),
        SyncEntityKind::VocabularyRule => split_entity_id(&entity.id, "vocabulary rule")
            .ok()
            .and_then(|(set_kind, rest)| {
                split_entity_id(rest, "vocabulary rule")
                    .ok()
                    .and_then(|(set_id, rule_id)| {
                        connection
                            .query_row(
                                "SELECT COALESCE(NULLIF(trim(from_text), ''), NULLIF(trim(text), ''))
                                 FROM vocabulary_rules WHERE set_kind = ?1 AND set_id = ?2 AND id = ?3",
                                params![set_kind, set_id, rule_id],
                                |row| row.get::<_, Option<String>>(0),
                            )
                            .optional()
                            .ok()
                            .flatten()
                            .flatten()
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                    })
            }),
        SyncEntityKind::AutomationRule => query_opt(
            "SELECT NULLIF(trim(name), '') FROM automation_rules WHERE id = ?1",
            &entity.id,
        ),
        SyncEntityKind::Setting | SyncEntityKind::CredentialProfile => Some(entity.id.clone()),
        SyncEntityKind::AutomationProfile => None,
    };

    from_db.or_else(|| {
        for op in [&conflict.winner, &conflict.loser] {
            if let SyncOperationKind::SetField { field, value } = &op.kind
                && matches!(field.as_str(), "title" | "name" | "from" | "text")
                && let Some(text) = value.as_str().map(str::trim).filter(|s| !s.is_empty())
            {
                return Some(text.chars().take(60).collect());
            }
        }
        None
    })
}

fn insert_and_record_conflict_snapshot(
    transaction: &Transaction<'_>,
    history_id: &str,
    segments_value: &Value,
    created_at_ms: u64,
) -> Result<(), DatabaseError> {
    if !parent_history_item_exists(transaction, history_id)? {
        return Err(DatabaseError::NotFoundError(format!(
            "Parent history item not found: {history_id}"
        )));
    }
    let snapshot_id = format!("sync-conflict-{}", uuid::Uuid::new_v4());
    let segments = serde_json::to_string(segments_value)?;
    let segment_count = segments_value.as_array().map_or(0, Vec::len);
    transaction.execute(
        "INSERT INTO transcript_snapshots
         (id, history_id, reason, created_at, segment_count, segments)
         VALUES (?1, ?2, 'sync_conflict', ?3, ?4, ?5)",
        params![
            snapshot_id,
            history_id,
            u64_to_i64(created_at_ms, "conflict snapshot creation time")?,
            usize_to_i64(segment_count, "conflict snapshot segment count")?,
            segments,
        ],
    )?;
    let entity_id = format!("{history_id}::{snapshot_id}");
    for (field, value) in [
        ("document", segments_value.clone()),
        ("reason", Value::String("sync_conflict".to_string())),
        ("createdAt", serde_json::json!(created_at_ms)),
        ("segmentCount", serde_json::json!(segment_count)),
    ] {
        record_local_field_change_in_transaction(
            transaction,
            SyncEntityKind::TranscriptSnapshot,
            &entity_id,
            field,
            value,
            created_at_ms,
        )?;
    }
    Ok(())
}

fn preserve_conflicting_transcript_snapshot(
    transaction: &Transaction<'_>,
    conflict: &SyncConflict,
    created_at_ms: u64,
) -> Result<(), DatabaseError> {
    if conflict.loser.entity.kind == SyncEntityKind::TranscriptSegment {
        let (history_id, segment_id) =
            split_entity_id(&conflict.loser.entity.id, "transcript segment")?;
        let SyncOperationKind::SetField { field, value } = &conflict.loser.kind else {
            return Err(DatabaseError::Internal(
                "Keep-both segment resolution requires a field version.".to_string(),
            ));
        };
        let raw_segments: String = transaction
            .query_row(
                "SELECT segments FROM history_transcripts WHERE history_id = ?1",
                [history_id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or_else(|| "[]".to_string());
        let mut segments: Vec<Value> = serde_json::from_str(&raw_segments).unwrap_or_default();
        if let Some(target) = segments
            .iter_mut()
            .find(|seg| seg.get("id").and_then(Value::as_str) == Some(segment_id))
        {
            apply_segment_field_to_json(target, field, value);
        } else {
            let mut seg = serde_json::json!({
                "id": segment_id,
                "text": "",
                "start": 0.0,
                "end": 0.0,
                "isFinal": true,
            });
            apply_segment_field_to_json(&mut seg, field, value);
            segments.push(seg);
        }
        return insert_and_record_conflict_snapshot(
            transaction,
            history_id,
            &Value::Array(segments),
            created_at_ms,
        );
    }
    if conflict.loser.entity.kind != SyncEntityKind::HistoryTranscript {
        return Err(DatabaseError::Internal(
            "Keep-both conflict resolution is only supported for transcript documents.".to_string(),
        ));
    }
    let SyncOperationKind::SetField { field, value } = &conflict.loser.kind else {
        return Err(DatabaseError::Internal(
            "Keep-both transcript resolution requires a document version.".to_string(),
        ));
    };
    if field == "segmentOrder" {
        let Some(order_ids) = value.as_array().map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<Vec<_>>()
        }) else {
            return Err(DatabaseError::Internal(
                "Keep-both segmentOrder resolution requires an array of segment IDs.".to_string(),
            ));
        };
        let raw_segments: String = transaction
            .query_row(
                "SELECT segments FROM history_transcripts WHERE history_id = ?1",
                [&conflict.loser.entity.id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or_else(|| "[]".to_string());
        let segments: Vec<Value> = serde_json::from_str(&raw_segments).unwrap_or_default();
        let reordered = reorder_transcript_json_segments(segments, &order_ids);
        return insert_and_record_conflict_snapshot(
            transaction,
            &conflict.loser.entity.id,
            &Value::Array(reordered),
            created_at_ms,
        );
    }
    if field != "document" {
        return Err(DatabaseError::Internal(
            "Keep-both transcript resolution requires a document field.".to_string(),
        ));
    }
    insert_and_record_conflict_snapshot(
        transaction,
        &conflict.loser.entity.id,
        value,
        created_at_ms,
    )
}

pub fn record_sync_operation_in_transaction(
    transaction: &Transaction<'_>,
    operation: &SyncOperation,
) -> Result<(), DatabaseError> {
    let configured_device = transaction
        .prepare_cached("SELECT device_id FROM sync_state WHERE id = 1")?
        .query_row([], |row| row.get::<_, String>(0))
        .optional()?;
    let Some(configured_device) = configured_device else {
        return Ok(());
    };
    record_sync_operation_with_force_publish_in_transaction(
        transaction,
        operation,
        false,
        &configured_device,
    )
}

fn record_sync_operation_with_force_publish_in_transaction(
    transaction: &Transaction<'_>,
    operation: &SyncOperation,
    force_publish: bool,
    configured_device: &str,
) -> Result<(), DatabaseError> {
    if operation.source_device_id != configured_device
        || operation.version.device_id != configured_device
    {
        return Err(DatabaseError::Internal(
            "Local sync operation device does not match sync_state.".to_string(),
        ));
    }
    validate_operation(operation).map_err(|error| DatabaseError::Internal(error.to_string()))?;
    let entity_kind = entity_kind_json(operation.entity.kind)?;
    let field_name = operation_field(&operation.kind);
    let operation_json = serde_json::to_string(operation)?;
    match &operation.kind {
        SyncOperationKind::DeleteEntity => {
            save_delete_snapshot_from_entity_versions(
                transaction,
                &entity_kind,
                &operation.entity.id,
                operation.version.clock.physical_ms,
            )?;
            transaction
                .prepare_cached(
                    "DELETE FROM sync_outbox
                     WHERE entity_kind = ?1 AND entity_id = ?2",
                )?
                .execute(params![entity_kind, operation.entity.id])?;
            transaction
                .prepare_cached(
                    "DELETE FROM sync_entity_versions
                     WHERE entity_kind = ?1 AND entity_id = ?2",
                )?
                .execute(params![entity_kind, operation.entity.id])?;
        }
        SyncOperationKind::SetField { .. } => {
            transaction
                .prepare_cached(
                    "DELETE FROM sync_outbox
                     WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name IN (?3, ?4)",
                )?
                .execute(params![
                    entity_kind,
                    operation.entity.id,
                    field_name,
                    DELETE_FIELD
                ])?;
            transaction
                .prepare_cached(
                    "DELETE FROM sync_entity_versions
                     WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name = ?3",
                )?
                .execute(params![entity_kind, operation.entity.id, DELETE_FIELD])?;
            transaction
                .prepare_cached(
                    "DELETE FROM sync_delete_snapshots
                     WHERE entity_kind = ?1 AND entity_id = ?2",
                )?
                .execute(params![entity_kind, operation.entity.id])?;
        }
    }
    transaction
        .prepare_cached(
            "INSERT INTO sync_outbox (
                operation_id, entity_kind, entity_id, field_name, operation_json, created_at, force_publish
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(operation_id) DO UPDATE SET
                operation_json = excluded.operation_json,
                force_publish = MAX(sync_outbox.force_publish, excluded.force_publish)",
        )?
        .execute(params![
            operation.operation_id,
            entity_kind,
            operation.entity.id,
            field_name,
            operation_json,
            u64_to_i64(operation.version.clock.physical_ms, "operation clock")?,
            i64::from(force_publish),
        ])?;
    transaction
        .prepare_cached(
            "INSERT INTO sync_entity_versions (
                entity_kind, entity_id, field_name, operation_json, applied_to_domain, published
             ) VALUES (?1, ?2, ?3, ?4, 1, 0)
             ON CONFLICT(entity_kind, entity_id, field_name) DO UPDATE SET
                operation_json = excluded.operation_json,
                applied_to_domain = 1,
                published = 0",
        )?
        .execute(params![
            entity_kind,
            operation.entity.id,
            field_name,
            operation_json,
        ])?;
    transaction
        .prepare_cached(
            "UPDATE sync_state
             SET hlc_physical = ?1, hlc_logical = ?2
             WHERE id = 1",
        )?
        .execute(params![
            u64_to_i64(operation.version.clock.physical_ms, "operation clock")?,
            i64::from(operation.version.clock.logical),
        ])?;
    Ok(())
}

pub(crate) fn record_local_field_change_in_transaction(
    transaction: &Transaction<'_>,
    entity_kind: SyncEntityKind,
    entity_id: &str,
    field: &str,
    value: Value,
    now_ms: u64,
) -> Result<(), DatabaseError> {
    record_local_change_in_transaction(
        transaction,
        entity_kind,
        entity_id,
        SyncOperationKind::SetField {
            field: field.to_string(),
            value,
        },
        now_ms,
        None,
    )
}

pub(crate) fn record_local_field_change_if_changed_in_transaction(
    transaction: &Transaction<'_>,
    entity_kind: SyncEntityKind,
    entity_id: &str,
    field: &str,
    value: Value,
    now_ms: u64,
) -> Result<bool, DatabaseError> {
    let kind_json = entity_kind_json(entity_kind)?;
    let has_tombstone =
        load_entity_version(transaction, &kind_json, entity_id, DELETE_FIELD)?.is_some();
    if !has_tombstone
        && let Some(existing) = load_entity_version(transaction, &kind_json, entity_id, field)?
        && let SyncOperationKind::SetField {
            field: existing_field,
            value: existing_value,
        } = &existing.kind
        && existing_field == field
        && *existing_value == value
    {
        return Ok(false);
    }
    record_local_field_change_in_transaction(
        transaction,
        entity_kind,
        entity_id,
        field,
        value,
        now_ms,
    )?;
    Ok(true)
}

pub(crate) fn record_local_field_change_if_absent_for_scope_expand(
    transaction: &Transaction<'_>,
    entity_kind: SyncEntityKind,
    entity_id: &str,
    field: &str,
    value: Value,
    now_ms: u64,
    prev_scope: &SyncScopeConfig,
) -> Result<bool, DatabaseError> {
    let kind_json = entity_kind_json(entity_kind)?;
    if load_entity_version(transaction, &kind_json, entity_id, DELETE_FIELD)?.is_some() {
        return Ok(false);
    }
    if let Some((existing_op, applied_to_domain, _)) =
        load_entity_version_with_state(transaction, &kind_json, entity_id, field)?
    {
        if !applied_to_domain {
            return Ok(false);
        }
        if let SyncOperationKind::SetField {
            field: existing_field,
            value: existing_value,
        } = &existing_op.kind
            && existing_field == field
            && *existing_value == value
        {
            return Ok(false);
        }
    }
    record_local_change_with_options_in_transaction(
        transaction,
        entity_kind,
        entity_id,
        SyncOperationKind::SetField {
            field: field.to_string(),
            value,
        },
        now_ms,
        Some(prev_scope),
        false,
    )
}

pub(crate) fn record_local_delete_in_transaction(
    transaction: &Transaction<'_>,
    entity_kind: SyncEntityKind,
    entity_id: &str,
    now_ms: u64,
) -> Result<(), DatabaseError> {
    record_local_change_in_transaction(
        transaction,
        entity_kind,
        entity_id,
        SyncOperationKind::DeleteEntity,
        now_ms,
        None,
    )
}

fn record_local_forced_delete_in_transaction(
    transaction: &Transaction<'_>,
    entity_kind: SyncEntityKind,
    entity_id: &str,
    now_ms: u64,
) -> Result<(), DatabaseError> {
    record_local_change_with_options_in_transaction(
        transaction,
        entity_kind,
        entity_id,
        SyncOperationKind::DeleteEntity,
        now_ms,
        None,
        true,
    )
    .map(|_| ())
}

fn record_local_change_in_transaction(
    transaction: &Transaction<'_>,
    entity_kind: SyncEntityKind,
    entity_id: &str,
    kind: SyncOperationKind,
    now_ms: u64,
    newly_enabled_from: Option<&SyncScopeConfig>,
) -> Result<(), DatabaseError> {
    record_local_change_with_options_in_transaction(
        transaction,
        entity_kind,
        entity_id,
        kind,
        now_ms,
        newly_enabled_from,
        false,
    )
    .map(|_| ())
}

fn record_local_change_with_options_in_transaction(
    transaction: &Transaction<'_>,
    entity_kind: SyncEntityKind,
    entity_id: &str,
    kind: SyncOperationKind,
    now_ms: u64,
    newly_enabled_from: Option<&SyncScopeConfig>,
    force_publish: bool,
) -> Result<bool, DatabaseError> {
    let Some(mut changes) = LocalChanges::load(transaction)? else {
        return Ok(false);
    };
    changes.record(
        SyncEntityKey {
            kind: entity_kind,
            id: entity_id.to_owned(),
        },
        kind,
        now_ms,
        newly_enabled_from,
        force_publish,
    )
}

// Only reuse across consecutive local writes. Remote application, publication,
// or a scope change would invalidate the captured cursors or source sequence.
struct LocalChanges<'a, 'conn> {
    transaction: &'a Transaction<'conn>,
    device_id: String,
    source_sequence: u64,
    scope: SyncScopeConfig,
    causal_context: SyncCausalContext,
    clock: HybridLogicalClock,
}

impl<'a, 'conn> LocalChanges<'a, 'conn> {
    fn load(transaction: &'a Transaction<'conn>) -> Result<Option<Self>, DatabaseError> {
        let state = transaction
            .prepare_cached(
                "SELECT device_id, preset, scope_json, next_sequence, hlc_physical, hlc_logical
                 FROM sync_state WHERE id = 1",
            )?
            .query_row([], |row| {
                let preset_str = row.get::<_, String>(1)?;
                let scope_json = row.get::<_, Option<String>>(2)?;
                Ok((
                    row.get::<_, String>(0)?,
                    preset_str,
                    scope_json,
                    i64_to_u64(row.get(3)?, "next sequence")?,
                    i64_to_u64(row.get(4)?, "HLC physical time")?,
                    u32::try_from(row.get::<_, i64>(5)?).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            5,
                            rusqlite::types::Type::Integer,
                            Box::new(error),
                        )
                    })?,
                ))
            })
            .optional()?;
        let Some((device_id, preset_str, scope_json, source_sequence, physical_ms, logical)) =
            state
        else {
            return Ok(None);
        };
        let scope = parse_scope_or_preset(preset_str, scope_json)?;
        Ok(Some(Self {
            transaction,
            device_id,
            source_sequence,
            scope,
            causal_context: load_causal_context(transaction)?,
            clock: HybridLogicalClock {
                physical_ms,
                logical,
            },
        }))
    }

    fn record(
        &mut self,
        entity: SyncEntityKey,
        kind: SyncOperationKind,
        now_ms: u64,
        newly_enabled_from: Option<&SyncScopeConfig>,
        force_publish: bool,
    ) -> Result<bool, DatabaseError> {
        // The outbox is read in (created_at, operation_id) order. A baseline can
        // share one physical clock tick across thousands of edits. Ordered IDs
        // keep those reads and publication updates close to insertion order.
        let operation_id = uuid::Uuid::now_v7().to_string();
        let operation = SyncOperation {
            operation_id: operation_id.clone(),
            source_device_id: self.device_id.clone(),
            source_sequence: self.source_sequence,
            causal_context: self.causal_context.clone(),
            version: SyncVersion {
                clock: self.clock.tick(now_ms),
                device_id: self.device_id.clone(),
                operation_id,
            },
            entity,
            kind,
        };
        if !force_publish && !operation_allowed_for_scope(&self.scope, &operation) {
            return Ok(false);
        }
        if let Some(prev_scope) = newly_enabled_from
            && operation_allowed_for_scope(prev_scope, &operation)
        {
            return Ok(false);
        }
        record_sync_operation_with_force_publish_in_transaction(
            self.transaction,
            &operation,
            force_publish,
            &self.device_id,
        )?;
        self.clock = operation.version.clock;
        Ok(true)
    }
}

fn load_causal_context(transaction: &Transaction<'_>) -> Result<SyncCausalContext, DatabaseError> {
    let mut statement = transaction
        .prepare_cached("SELECT device_id, sequence FROM sync_device_cursors ORDER BY device_id")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;
    let mut observed_sequences = BTreeMap::new();
    for row in rows {
        let (device_id, sequence) = row?;
        observed_sequences.insert(device_id, i64_to_u64(sequence, "remote cursor sequence")?);
    }
    Ok(SyncCausalContext { observed_sequences })
}

impl SyncLocalRepository for SqliteSyncRepository {
    fn load_runtime_state(&self) -> Result<SyncLocalRuntimeState, SyncError> {
        self.db
            .with_connection(|connection| {
                let mut state = connection.query_row(
                    "SELECT vault_id, device_id, preset, scope_json, next_sequence,
                            previous_cipher_hash, operations_since_checkpoint,
                            bytes_since_checkpoint, checkpoint_required,
                            last_checkpoint_sequence
                     FROM sync_state WHERE id = 1",
                    [],
                    |row| {
                        let preset_str = row.get::<_, String>(2)?;
                        let preset = parse_preset(preset_str.clone())?;
                        let scope_json = row.get::<_, Option<String>>(3)?;
                        let scope = parse_scope_or_preset_sql(preset, scope_json)?;
                        let last_checkpoint_sequence = row
                            .get::<_, Option<i64>>(9)?
                            .map(|value| i64_to_u64(value, "last checkpoint sequence"))
                            .transpose()?;
                        Ok(SyncLocalRuntimeState {
                            vault_id: row.get(0)?,
                            device_id: row.get(1)?,
                            preset,
                            scope,
                            next_sequence: i64_to_u64(row.get(4)?, "next sequence")?,
                            previous_cipher_hash: row.get(5)?,
                            remote_cursors: BTreeMap::new(),
                            operations_since_checkpoint: i64_to_u64(
                                row.get(6)?,
                                "checkpoint operation count",
                            )?,
                            bytes_since_checkpoint: i64_to_u64(
                                row.get(7)?,
                                "checkpoint byte count",
                            )?,
                            checkpoint_required: row.get::<_, i64>(8)? != 0,
                            last_checkpoint_sequence,
                        })
                    },
                )?;
                let mut statement = connection.prepare(
                    "SELECT device_id, sequence, cipher_hash
                     FROM sync_device_cursors ORDER BY device_id",
                )?;
                let cursors = statement.query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        SyncDeviceCursor {
                            sequence: i64_to_u64(row.get(1)?, "remote cursor sequence")?,
                            cipher_hash: row.get(2)?,
                        },
                    ))
                })?;
                for cursor in cursors {
                    let (device_id, cursor) = cursor?;
                    state.remote_cursors.insert(device_id, cursor);
                }
                Ok(state)
            })
            .map_err(sync_database_error)
    }

    fn load_pending_operations(
        &self,
        preset: SyncPresetV1,
        maximum_operations: usize,
        maximum_bytes: usize,
    ) -> Result<Vec<SyncOperation>, SyncError> {
        self.load_pending_operations_filtered(
            // Keep confirmed preset-shrink tombstones publishable through this legacy API.
            // The scope-based API below uses the granular entity-level predicate.
            |operation, force_publish| {
                force_publish
                    || operation_allowed(preset, operation)
                    || matches!(operation.kind, SyncOperationKind::DeleteEntity)
            },
            maximum_operations,
            maximum_bytes,
        )
    }

    fn load_pending_operations_for_scope(
        &self,
        scope: &SyncScopeConfig,
        maximum_operations: usize,
        maximum_bytes: usize,
    ) -> Result<Vec<SyncOperation>, SyncError> {
        self.load_pending_operations_filtered(
            |operation, force_publish| {
                force_publish || operation_allowed_for_scope(scope, operation)
            },
            maximum_operations,
            maximum_bytes,
        )
    }

    fn mark_segment_published(&self, published: &SyncPublishedSegment) -> Result<(), SyncError> {
        self.db
            .with_rw_transaction(|transaction| {
                let next_sequence = transaction.query_row(
                    "SELECT next_sequence FROM sync_state WHERE id = 1",
                    [],
                    |row| row.get::<_, i64>(0),
                )?;
                if i64_to_u64(next_sequence, "next sequence")? != published.sequence {
                    return Err(DatabaseError::Internal(
                        "Published sync segment sequence does not match sync_state.".to_string(),
                    ));
                }
                let mut remove = transaction
                    .prepare_cached("DELETE FROM sync_outbox WHERE operation_id = ?1")?;
                let mut publish = transaction.prepare_cached(
                    "UPDATE sync_entity_versions
                     SET operation_json = ?1, published = 1
                     WHERE entity_kind = ?2 AND entity_id = ?3 AND field_name = ?4",
                )?;
                for operation in &published.operations {
                    remove.execute([&operation.operation_id])?;
                    let entity_kind = entity_kind_json(operation.entity.kind)?;
                    let field_name = operation_field(&operation.kind);
                    // A newer edit can replace this field while the upload is in flight.
                    let current = load_entity_version(
                        transaction,
                        &entity_kind,
                        &operation.entity.id,
                        field_name,
                    )?;
                    if current.is_some_and(|op| op.operation_id == operation.operation_id) {
                        publish.execute(params![
                            serde_json::to_string(operation)?,
                            entity_kind,
                            operation.entity.id,
                            field_name,
                        ])?;
                    }
                }
                transaction.execute(
                    "UPDATE sync_state
                     SET next_sequence = ?1,
                         previous_cipher_hash = ?2,
                         operations_since_checkpoint = operations_since_checkpoint + ?3,
                         bytes_since_checkpoint = bytes_since_checkpoint + ?4
                     WHERE id = 1",
                    params![
                        u64_to_i64(published.sequence.saturating_add(1), "next sequence")?,
                        published.cipher_hash,
                        usize_to_i64(published.operations.len(), "published operation count")?,
                        u64_to_i64(published.encrypted_bytes, "published encrypted bytes")?,
                    ],
                )?;
                Ok(())
            })
            .map_err(sync_database_error)
    }

    fn load_checkpoint_operations(&self) -> Result<Vec<SyncOperation>, SyncError> {
        let mut operations = Vec::new();
        self.visit_checkpoint_operations(&mut |op| {
            operations.push(op);
            Ok(())
        })?;
        Ok(operations)
    }

    fn visit_checkpoint_operations(
        &self,
        visit: &mut dyn FnMut(SyncOperation) -> Result<(), SyncError>,
    ) -> Result<(), SyncError> {
        self.db
            .with_read_connection(|connection| {
                let tx = connection.unchecked_transaction()?;
                let result = checkpoint::visit_published(&tx, visit)?;
                tx.commit()?;
                Ok(result)
            })
            .map_err(sync_database_error)?
    }

    fn mark_checkpoint_published(
        &self,
        checkpoint: &SyncPublishedCheckpoint,
    ) -> Result<(), SyncError> {
        self.db
            .with_rw_transaction(|transaction| {
                transaction.execute(
                    "UPDATE sync_state
                     SET operations_since_checkpoint = 0,
                         bytes_since_checkpoint = 0,
                         checkpoint_required = 0,
                         last_checkpoint_sequence = ?1,
                         last_checkpoint_hash = ?2,
                         last_checkpoint_created_at = ?3
                     WHERE id = 1",
                    params![
                        u64_to_i64(checkpoint.sequence, "checkpoint sequence")?,
                        checkpoint.cipher_hash,
                        u64_to_i64(checkpoint.created_at_ms, "checkpoint creation time")?,
                    ],
                )?;
                Ok(())
            })
            .map_err(sync_database_error)
    }

    fn apply_remote_segment(
        &self,
        segment: &SyncRemoteSegment,
    ) -> Result<SyncRemoteApplyResult, SyncError> {
        let now_ms = self.clock.now_ms()?;
        self.db
            .with_rw_transaction(|transaction| {
                apply_remote_segments_in_transaction(
                    transaction,
                    None,
                    std::slice::from_ref(segment),
                    now_ms,
                )
            })
            .map_err(sync_database_error)
    }

    fn apply_remote_segment_with_scope(
        &self,
        scope: &SyncScopeConfig,
        segment: &SyncRemoteSegment,
    ) -> Result<SyncRemoteApplyResult, SyncError> {
        self.apply_remote_segments_batch(scope, std::slice::from_ref(segment))
    }

    fn apply_remote_checkpoint(
        &self,
        scope: &SyncScopeConfig,
        device_id: &str,
        cursor: &SyncDeviceCursor,
        pages: &mut dyn Iterator<Item = Result<Vec<SyncOperation>, SyncError>>,
    ) -> Result<SyncRemoteApplyResult, SyncError> {
        let now_ms = self.clock.now_ms()?;
        replay::apply_checkpoint(&self.db, scope, device_id, cursor, pages, now_ms)
    }

    fn apply_remote_segments_batch(
        &self,
        scope: &SyncScopeConfig,
        segments: &[SyncRemoteSegment],
    ) -> Result<SyncRemoteApplyResult, SyncError> {
        if segments.is_empty() {
            return Ok(SyncRemoteApplyResult::default());
        }
        let now_ms = self.clock.now_ms()?;
        self.db
            .with_rw_transaction(|transaction| {
                apply_remote_segments_in_transaction(transaction, Some(scope), segments, now_ms)
            })
            .map_err(sync_database_error)
    }

    fn seed_local_diff_after_join(&self, scope: &SyncScopeConfig) -> Result<u64, SyncError> {
        SqliteSyncRepository::seed_local_diff_after_join(self, scope)
    }

    fn prune_expired_tombstones(
        &self,
        cutoff_ms: u64,
        active_device_cursors: &BTreeMap<String, u64>,
    ) -> Result<u64, SyncError> {
        SqliteSyncRepository::prune_expired_tombstones(self, cutoff_ms, active_device_cursors)
    }

    fn validate_preset_change(
        &self,
        preset: SyncPresetV1,
        confirm_shrink: bool,
    ) -> Result<(), SyncError> {
        SqliteSyncRepository::validate_preset_change(self, preset, confirm_shrink)
    }

    fn change_preset(&self, preset: SyncPresetV1, confirm_shrink: bool) -> Result<(), SyncError> {
        SqliteSyncRepository::change_preset(self, preset, confirm_shrink).map(|_| ())
    }

    fn update_scope(&self, scope: &SyncScopeConfig) -> Result<(), SyncError> {
        SqliteSyncRepository::update_scope_non_destructive(self, scope)
    }

    fn load_credential_envelopes(&self) -> Result<Vec<StoredCredentialEnvelope>, SyncError> {
        SqliteSyncRepository::load_credential_envelopes(self)
    }

    fn record_credential_envelope_changes(
        &self,
        upserts: &[(String, String)],
        deletes: &[String],
        now_ms: u64,
    ) -> Result<(), SyncError> {
        SqliteSyncRepository::record_credential_envelope_changes(self, upserts, deletes, now_ms)
    }

    fn record_credential_envelope_changes_with_timestamps(
        &self,
        upserts: &[(String, String, u64)],
        deletes: &[String],
        now_ms: u64,
    ) -> Result<(), SyncError> {
        SqliteSyncRepository::record_credential_envelope_changes_with_timestamps(
            self, upserts, deletes, now_ms,
        )
    }

    fn mark_credential_envelopes_applied(&self, entity_ids: &[String]) -> Result<(), SyncError> {
        SqliteSyncRepository::mark_credential_envelopes_applied(self, entity_ids)
    }

    fn mark_credential_envelopes_unapplied(&self, entity_ids: &[String]) -> Result<(), SyncError> {
        SqliteSyncRepository::mark_credential_envelopes_unapplied(self, entity_ids)
    }

    fn list_speaker_samples(&self) -> Result<Vec<LocalSpeakerSampleRecord>, SyncError> {
        self.db
            .with_connection(|connection| {
                let mut statement = connection.prepare_cached(
                    "SELECT profile_id, id, file_path, source_name, duration_seconds,
                            sort_order, content_hash, byte_size
                     FROM speaker_profile_samples
                     ORDER BY profile_id, sort_order, id",
                )?;
                let rows = statement.query_map([], |row| {
                    Ok(LocalSpeakerSampleRecord {
                        profile_id: row.get(0)?,
                        sample_id: row.get(1)?,
                        file_path: row.get(2)?,
                        source_name: row.get(3)?,
                        duration_seconds: row.get(4)?,
                        sort_order: row.get::<_, i64>(5)?.max(0) as u32,
                        content_hash: row.get(6)?,
                        byte_size: row.get::<_, i64>(7)?.max(0) as u64,
                    })
                })?;
                rows.collect::<Result<Vec<_>, _>>()
                    .map_err(DatabaseError::QueryError)
            })
            .map_err(sync_database_error)
    }

    fn update_speaker_sample_sync_meta(
        &self,
        update: SpeakerSampleSyncMetaUpdate<'_>,
    ) -> Result<bool, SyncError> {
        let SpeakerSampleSyncMetaUpdate {
            profile_id,
            sample_id,
            file_path,
            content_hash,
            byte_size,
            now_ms,
            record_outbox,
            expected_file_path,
            expected_content_hash,
        } = update;
        self.db
            .with_rw_transaction(|transaction| {
                let byte_size_i64 = i64::try_from(byte_size).unwrap_or(i64::MAX);
                let mut conditions = vec!["profile_id = ?1", "id = ?2"];
                let mut values: Vec<rusqlite::types::Value> = Vec::with_capacity(7);
                let set_clause = if let Some(new_path) = file_path {
                    values.push(profile_id.to_string().into());
                    values.push(sample_id.to_string().into());
                    values.push(new_path.to_string().into());
                    values.push(content_hash.to_string().into());
                    values.push(byte_size_i64.into());
                    "file_path = ?3, content_hash = ?4, byte_size = ?5"
                } else {
                    values.push(profile_id.to_string().into());
                    values.push(sample_id.to_string().into());
                    values.push(content_hash.to_string().into());
                    values.push(byte_size_i64.into());
                    "content_hash = ?3, byte_size = ?4"
                };
                if let Some(expected_path) = expected_file_path {
                    values.push(expected_path.to_string().into());
                    conditions.push(match values.len() {
                        5 => "file_path = ?5",
                        6 => "file_path = ?6",
                        _ => unreachable!(),
                    });
                }
                if let Some(expected_hash) = expected_content_hash {
                    values.push(expected_hash.to_string().into());
                    conditions.push(match values.len() {
                        5 => "content_hash = ?5",
                        6 => "content_hash = ?6",
                        7 => "content_hash = ?7",
                        _ => unreachable!(),
                    });
                }
                let sql = format!(
                    "UPDATE speaker_profile_samples SET {set_clause} WHERE {}",
                    conditions.join(" AND ")
                );
                let changed = transaction.execute(&sql, rusqlite::params_from_iter(values))?;
                if changed == 0 {
                    return Ok(false);
                }
                if let Some(new_path) = file_path
                    && !new_path.trim().is_empty()
                {
                    transaction.execute(
                        "DELETE FROM sync_speaker_file_deletions
                         WHERE profile_id = ?1
                           AND (sample_id IS NULL
                                OR (sample_id = ?2 AND (file_path = ?3 OR file_path = '')))",
                        params![profile_id, sample_id, new_path],
                    )?;
                }
                if record_outbox && is_safe_speaker_id(profile_id) && is_safe_speaker_id(sample_id)
                {
                    let row: Option<(String, f64, i64)> = transaction
                        .query_row(
                            "SELECT source_name, duration_seconds, sort_order
                             FROM speaker_profile_samples
                             WHERE profile_id = ?1 AND id = ?2",
                            params![profile_id, sample_id],
                            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                        )
                        .optional()?;
                    if let Some((source_name, duration_seconds, sort_order)) = row {
                        let payload = SyncedSpeakerSamplePayload {
                            source_name,
                            duration_seconds,
                            sort_order: sort_order.max(0) as u32,
                            content_hash: content_hash.to_string(),
                            byte_size,
                        };
                        let value = serde_json::to_value(payload)?;
                        let field = speaker_sample_field(sample_id);
                        record_local_field_change_if_changed_in_transaction(
                            transaction,
                            SyncEntityKind::SpeakerProfile,
                            profile_id,
                            &field,
                            value,
                            now_ms,
                        )?;
                    }
                }
                Ok(true)
            })
            .map_err(sync_database_error)
    }

    fn speaker_sample_matches(
        &self,
        profile_id: &str,
        sample_id: &str,
        expected_file_path: &str,
        expected_content_hash: &str,
    ) -> Result<bool, SyncError> {
        self.db
            .with_connection(|connection| {
                connection
                    .query_row(
                        "SELECT EXISTS(
                            SELECT 1 FROM speaker_profile_samples
                            WHERE profile_id = ?1 AND id = ?2
                              AND file_path = ?3 AND content_hash = ?4
                        )",
                        params![
                            profile_id,
                            sample_id,
                            expected_file_path,
                            expected_content_hash
                        ],
                        |row| row.get(0),
                    )
                    .map_err(DatabaseError::QueryError)
            })
            .map_err(sync_database_error)
    }

    fn list_pending_speaker_file_deletions(
        &self,
    ) -> Result<Vec<PendingSpeakerFileDeletion>, SyncError> {
        self.db
            .with_connection(|connection| {
                let mut statement = connection.prepare_cached(
                    "SELECT id, profile_id, sample_id, file_path
                     FROM sync_speaker_file_deletions
                     ORDER BY id",
                )?;
                let rows = statement.query_map([], |row| {
                    Ok(PendingSpeakerFileDeletion {
                        id: row.get(0)?,
                        profile_id: row.get(1)?,
                        sample_id: row.get(2)?,
                        file_path: row.get(3)?,
                    })
                })?;
                rows.collect::<Result<Vec<_>, _>>()
                    .map_err(DatabaseError::QueryError)
            })
            .map_err(sync_database_error)
    }

    fn ack_pending_speaker_file_deletions(&self, ids: &[i64]) -> Result<(), SyncError> {
        if ids.is_empty() {
            return Ok(());
        }
        self.db
            .with_rw_transaction(|transaction| {
                let mut statement = transaction
                    .prepare_cached("DELETE FROM sync_speaker_file_deletions WHERE id = ?1")?;
                for id in ids {
                    statement.execute([id])?;
                }
                Ok(())
            })
            .map_err(sync_database_error)
    }

    fn is_speaker_blob_uploaded(&self, content_hash: &str) -> Result<bool, SyncError> {
        self.db
            .with_connection(|connection| {
                connection
                    .query_row(
                        "SELECT EXISTS(
                            SELECT 1 FROM sync_speaker_blobs
                            WHERE content_hash = ?1 AND uploaded_at_ms IS NOT NULL
                        )",
                        [content_hash],
                        |row| row.get(0),
                    )
                    .map_err(DatabaseError::QueryError)
            })
            .map_err(sync_database_error)
    }

    fn mark_speaker_blob_uploaded(
        &self,
        content_hash: &str,
        byte_size: u64,
        now_ms: u64,
    ) -> Result<(), SyncError> {
        self.db
            .with_rw_transaction(|transaction| {
                let byte_size_i64 = i64::try_from(byte_size).unwrap_or(i64::MAX);
                let now_i64 = now_ms.min(i64::MAX as u64) as i64;
                transaction.execute(
                    "INSERT INTO sync_speaker_blobs (content_hash, byte_size, uploaded_at_ms, unreferenced_at_ms)
                     VALUES (?1, ?2, ?3, NULL)
                     ON CONFLICT(content_hash) DO UPDATE SET
                         byte_size = CASE WHEN excluded.byte_size > 0 THEN excluded.byte_size ELSE sync_speaker_blobs.byte_size END,
                         uploaded_at_ms = COALESCE(sync_speaker_blobs.uploaded_at_ms, excluded.uploaded_at_ms),
                         unreferenced_at_ms = NULL",
                    params![content_hash, byte_size_i64, now_i64],
                )?;
                Ok(())
            })
            .map_err(sync_database_error)
    }

    fn reconcile_speaker_blob_refs(
        &self,
        known_remote_hashes: &[String],
        now_ms: u64,
    ) -> Result<Vec<SpeakerSampleBlobRef>, SyncError> {
        self.db
            .with_rw_transaction(|transaction| {
                let now_i64 = now_ms.min(i64::MAX as u64) as i64;
                let mut live_hashes: BTreeSet<String> = {
                    let mut statement = transaction.prepare_cached(
                        "SELECT DISTINCT content_hash
                         FROM speaker_profile_samples
                         WHERE content_hash != ''",
                    )?;
                    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
                    rows.collect::<Result<BTreeSet<_>, _>>()
                        .map_err(DatabaseError::QueryError)?
                };
                let speaker_kind = entity_kind_json(SyncEntityKind::SpeakerProfile)?;
                {
                    let mut statement = transaction.prepare_cached(
                        "SELECT operation_json
                         FROM sync_entity_versions
                         WHERE entity_kind = ?1 AND field_name LIKE 'sample::%'",
                    )?;
                    let rows = statement.query_map([&speaker_kind], |row| row.get::<_, String>(0))?;
                    for row in rows {
                        let op_json = row.map_err(DatabaseError::QueryError)?;
                        if let Ok(op) = serde_json::from_str::<SyncOperation>(&op_json)
                            && let SyncOperationKind::SetField { value, .. } = op.kind
                            && !value.is_null()
                            && let Ok(payload) =
                                serde_json::from_value::<SyncedSpeakerSamplePayload>(value)
                            && is_valid_sha256_hex(&payload.content_hash)
                        {
                            live_hashes.insert(payload.content_hash);
                        }
                    }
                }
                let has_speaker_conflicts: bool = transaction
                    .query_row(
                        "SELECT EXISTS(
                            SELECT 1 FROM sync_conflicts
                            WHERE entity_kind = ?1 AND resolved_at IS NULL
                        )",
                        [&speaker_kind],
                        |row| row.get(0),
                    )
                    .map_err(DatabaseError::QueryError)?;
                let mut remote_hashes = BTreeSet::new();
                for hash in known_remote_hashes {
                    if !is_valid_sha256_hex(hash) {
                        continue;
                    }
                    remote_hashes.insert(hash.as_str());
                    transaction.execute(
                        "INSERT OR IGNORE INTO sync_speaker_blobs
                         (content_hash, byte_size, uploaded_at_ms, unreferenced_at_ms)
                         VALUES (?1, 0, NULL, NULL)",
                        params![hash],
                    )?;
                }
                let tracked: Vec<(String, i64, Option<i64>, Option<i64>)> = {
                    let mut statement = transaction.prepare_cached(
                        "SELECT content_hash, byte_size, uploaded_at_ms, unreferenced_at_ms
                         FROM sync_speaker_blobs",
                    )?;
                    let rows = statement.query_map([], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                    })?;
                    rows.collect::<Result<Vec<_>, _>>()
                        .map_err(DatabaseError::QueryError)?
                };
                let mut unreferenced = Vec::new();
                for (hash, byte_size, uploaded_at_ms, prev_unreferenced) in tracked {
                    if live_hashes.contains(&hash) {
                        if uploaded_at_ms.is_some() && !remote_hashes.contains(hash.as_str()) {
                            // Blob is still live locally but disappeared remotely (e.g. GC'd by
                            // another device). Clear uploaded_at_ms so the next pre-sync re-uploads.
                            transaction.execute(
                                "UPDATE sync_speaker_blobs
                                 SET uploaded_at_ms = NULL, unreferenced_at_ms = NULL
                                 WHERE content_hash = ?1",
                                [hash],
                            )?;
                        } else if prev_unreferenced.is_some() {
                            transaction.execute(
                                "UPDATE sync_speaker_blobs SET unreferenced_at_ms = NULL WHERE content_hash = ?1",
                                [hash],
                            )?;
                        }
                    } else if !remote_hashes.contains(hash.as_str()) {
                        // Drop rows for blobs neither referenced locally nor present remotely
                        // (e.g. GC'd by another device) so stale markers never emit dangling
                        // references or linger for a redundant 30-day GC cycle.
                        transaction.execute(
                            "DELETE FROM sync_speaker_blobs WHERE content_hash = ?1",
                            [hash],
                        )?;
                    } else {
                        let effective_ts = prev_unreferenced.unwrap_or(now_i64);
                        if prev_unreferenced.is_none() {
                            transaction.execute(
                                "UPDATE sync_speaker_blobs SET unreferenced_at_ms = ?1 WHERE content_hash = ?2",
                                params![effective_ts, hash],
                            )?;
                        }
                        if !has_speaker_conflicts {
                            unreferenced.push(SpeakerSampleBlobRef {
                                content_hash: hash,
                                byte_size: byte_size.max(0) as u64,
                                unreferenced_at_ms: Some(effective_ts.max(0) as u64),
                            });
                        }
                    }
                }
                Ok(unreferenced)
            })
            .map_err(sync_database_error)
    }

    fn remove_speaker_blob_ref(&self, content_hash: &str) -> Result<(), SyncError> {
        self.db
            .with_rw_transaction(|transaction| {
                transaction.execute(
                    "DELETE FROM sync_speaker_blobs WHERE content_hash = ?1",
                    [content_hash],
                )?;
                Ok(())
            })
            .map_err(sync_database_error)
    }
}

impl SyncApplicationRepository for SqliteSyncRepository {
    fn runtime_repository(&self) -> &dyn SyncLocalRepository {
        self
    }

    fn is_paused(&self) -> Result<bool, SyncError> {
        SqliteSyncRepository::is_paused(self)
    }

    fn set_paused(&self, paused: bool) -> Result<(), SyncError> {
        SqliteSyncRepository::set_paused(self, paused)
    }

    fn pending_operation_count(&self) -> Result<u64, SyncError> {
        SqliteSyncRepository::pending_operation_count(self)
    }

    fn unresolved_conflict_count(&self) -> Result<u64, SyncError> {
        SqliteSyncRepository::unresolved_conflict_count(self)
    }

    fn disconnect(&self) -> Result<(), SyncError> {
        SqliteSyncRepository::disconnect(self)
    }

    fn list_conflict_summaries(&self) -> Result<Vec<SyncConflictSummary>, SyncError> {
        SqliteSyncRepository::list_conflict_summaries(self)
    }

    fn get_conflict_detail(
        &self,
        conflict_id: &str,
    ) -> Result<Option<SyncConflictDetail>, SyncError> {
        SqliteSyncRepository::get_conflict_detail(self, conflict_id)
    }

    fn resolve_conflict(
        &self,
        conflict_id: &str,
        resolution: SyncConflictResolution,
        resolved_at_ms: u64,
    ) -> Result<(), SyncError> {
        SqliteSyncRepository::resolve_conflict(self, conflict_id, resolution, resolved_at_ms)
    }
}

impl SqliteSyncRepository {
    fn load_pending_operations_filtered<F>(
        &self,
        allow: F,
        maximum_operations: usize,
        maximum_bytes: usize,
    ) -> Result<Vec<SyncOperation>, SyncError>
    where
        F: Fn(&SyncOperation, bool) -> bool,
    {
        const SEGMENT_ENVELOPE_RESERVE_BYTES: usize = 4_096;
        let effective_max_bytes = if maximum_bytes > SEGMENT_ENVELOPE_RESERVE_BYTES {
            maximum_bytes - SEGMENT_ENVELOPE_RESERVE_BYTES
        } else {
            maximum_bytes
        };
        self.db
            .with_connection(|connection| {
                let mut statement = connection.prepare(
                    "SELECT operation_json, force_publish
                     FROM sync_outbox
                     ORDER BY created_at, operation_id",
                )?;
                let mut rows = statement.query([])?;
                let mut operations = Vec::new();
                let mut encoded_bytes = 0_usize;
                while operations.len() < maximum_operations {
                    let Some(row) = rows.next()? else { break };
                    let json = row_text(row, 0)?;
                    let force_publish = row.get::<_, i64>(1)? != 0;
                    let operation = serde_json::from_str(json)?;
                    if !allow(&operation, force_publish) {
                        continue;
                    }
                    let op_bytes = json.len().saturating_add(2);
                    if !operations.is_empty()
                        && encoded_bytes.saturating_add(op_bytes) > effective_max_bytes
                    {
                        break;
                    }
                    encoded_bytes = encoded_bytes.saturating_add(op_bytes);
                    operations.push(operation);
                }
                Ok(operations)
            })
            .map_err(sync_database_error)
    }
}

#[derive(Default)]
struct DictionaryReconcileTracker {
    dictionary_content_changed: bool,
    dictionary_content_version: Option<SyncVersion>,
    unified_vocabulary_changed: bool,
    unified_vocabulary_version: Option<SyncVersion>,
    unified_hotwords_deleted: bool,
    unified_replacements_deleted: bool,
}

fn update_max_version(slot: &mut Option<SyncVersion>, candidate: &SyncVersion) {
    if slot.as_ref().is_none_or(|current| candidate > current) {
        *slot = Some(candidate.clone());
    }
}

impl DictionaryReconcileTracker {
    fn record(&mut self, operation: &SyncOperation) {
        match operation.entity.kind {
            SyncEntityKind::Setting if operation.entity.id == "app-config::dictionaryContent" => {
                self.dictionary_content_changed = true;
                update_max_version(&mut self.dictionary_content_version, &operation.version);
            }
            SyncEntityKind::VocabularySet => {
                if operation.entity.id == "hotword::unified-hotwords" {
                    self.unified_vocabulary_changed = true;
                    update_max_version(&mut self.unified_vocabulary_version, &operation.version);
                    if matches!(operation.kind, SyncOperationKind::DeleteEntity) {
                        self.unified_hotwords_deleted = true;
                    }
                } else if operation.entity.id == "text_replacement::unified-replacements" {
                    self.unified_vocabulary_changed = true;
                    update_max_version(&mut self.unified_vocabulary_version, &operation.version);
                    if matches!(operation.kind, SyncOperationKind::DeleteEntity) {
                        self.unified_replacements_deleted = true;
                    }
                }
            }
            SyncEntityKind::VocabularyRule
                if operation
                    .entity
                    .id
                    .starts_with("hotword::unified-hotwords::")
                    || operation
                        .entity
                        .id
                        .starts_with("text_replacement::unified-replacements::") =>
            {
                self.unified_vocabulary_changed = true;
                update_max_version(&mut self.unified_vocabulary_version, &operation.version);
            }
            _ => {}
        }
    }
}

fn self_clock_fallback_ms(transaction: &Transaction<'_>) -> u64 {
    transaction
        .query_row(
            "SELECT hlc_physical FROM sync_state WHERE id = 1",
            [],
            |row| row.get::<_, i64>(0),
        )
        .ok()
        .and_then(|v| u64::try_from(v).ok())
        .unwrap_or(0)
}

fn reconcile_dictionary_after_remote_apply(
    transaction: &Transaction<'_>,
    tracker: &DictionaryReconcileTracker,
    now_ms: u64,
    record_derived_to_outbox: bool,
) -> Result<(), DatabaseError> {
    if !tracker.dictionary_content_changed && !tracker.unified_vocabulary_changed {
        return Ok(());
    }

    let updated_at = if record_derived_to_outbox {
        i64::try_from(now_ms).unwrap_or(i64::MAX)
    } else {
        transaction
            .query_row(
                "SELECT updated_at FROM config_portable WHERE id = 1",
                [],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .or_else(|| {
                transaction
                    .query_row(
                        "SELECT updated_at FROM app_config WHERE id = 1",
                        [],
                        |row| row.get::<_, i64>(0),
                    )
                    .ok()
            })
            .unwrap_or_else(|| i64::try_from(now_ms).unwrap_or(0))
    };

    let same_device_same_ms_as_dict = match (
        tracker.dictionary_content_version.as_ref(),
        tracker.unified_vocabulary_version.as_ref(),
    ) {
        (Some(dict_ver), Some(vocab_ver)) => {
            dict_ver.device_id == vocab_ver.device_id
                && dict_ver.clock.physical_ms == vocab_ver.clock.physical_ms
        }
        _ => false,
    };
    let prefer_library_over_dictionary = tracker.unified_vocabulary_changed
        && (!tracker.dictionary_content_changed
            || (!same_device_same_ms_as_dict
                && tracker.unified_vocabulary_version.as_ref()
                    > tracker.dictionary_content_version.as_ref()));

    if !prefer_library_over_dictionary {
        let portable = crate::config_store::layered::load_portable_or_default_in_tx(transaction)?;
        let previous_library = crate::config_store::library::load(transaction)?;
        let mut library = previous_library.clone();
        if sona_core::vocabulary::reconcile_library_from_dictionary(
            &mut library,
            &portable.dictionary_content,
        ) {
            crate::config_store::library::replace_hotword_and_replacement_sets(
                transaction,
                &library.hotword_sets,
                &library.text_replacement_sets,
                updated_at,
            )?;
            let device = crate::config_store::layered::load_device_or_default_in_tx(transaction)?;
            crate::config_store::layered::sync_shadow_from_layered_in_tx(
                transaction,
                &portable,
                &device,
                updated_at,
                None,
            )?;
            if record_derived_to_outbox {
                crate::config_store::record_library_sync(
                    transaction,
                    &previous_library,
                    &library,
                    updated_at,
                    None,
                )?;
            }
        }
        return Ok(());
    }

    let previous_portable = crate::config_store::layered::load_portable_in_tx(transaction)?;
    let mut portable = previous_portable
        .clone()
        .unwrap_or_else(sona_core::config::PortableConfig::default_seeded);
    let library = crate::config_store::library::load(transaction)?;
    if let Some(next_content) =
        sona_core::vocabulary::reconcile_dictionary_from_library_with_deletes(
            &portable.dictionary_content,
            &library,
            tracker.unified_hotwords_deleted,
            tracker.unified_replacements_deleted,
        )
    {
        portable.dictionary_content = next_content;
        portable
            .normalize_and_validate()
            .map_err(|err| DatabaseError::Internal(err.to_string()))?;
        crate::config_store::layered::save_portable_in_tx(transaction, &portable, updated_at)?;
        let device = crate::config_store::layered::load_device_or_default_in_tx(transaction)?;
        crate::config_store::layered::sync_shadow_from_layered_in_tx(
            transaction,
            &portable,
            &device,
            updated_at,
            None,
        )?;
        if record_derived_to_outbox {
            crate::config_store::record_portable_config_sync_from_model(
                transaction,
                previous_portable.as_ref(),
                &portable,
                updated_at,
                None,
            )?;
        }
    }

    Ok(())
}

fn apply_merged_remote_operation<'a>(
    transaction: &Transaction<'_>,
    operation: &'a SyncOperation,
    entity_kind: &str,
    apply_to_domain: bool,
    result: &mut SyncRemoteApplyResult,
    transcripts: &mut TranscriptBatch<'a>,
) -> Result<bool, DatabaseError> {
    match &operation.kind {
        SyncOperationKind::SetField { field, .. } => {
            let mut resurrecting = false;
            if let Some(tombstone) =
                load_entity_version(transaction, entity_kind, &operation.entity.id, DELETE_FIELD)?
            {
                let mut outcome = merge_operations(&tombstone, operation)
                    .map_err(|error| DatabaseError::Internal(error.to_string()))?;
                if outcome.winner != *operation {
                    if apply_to_domain {
                        if let Some(conflict) = outcome.conflict.as_mut() {
                            conflict.entity_snapshot = load_delete_snapshot_with_parent(
                                transaction,
                                operation.entity.kind,
                                &operation.entity.id,
                            )?;
                        }
                        persist_merge_conflict(transaction, outcome.conflict.as_ref(), result)?;
                    }
                    return Ok(false);
                }
                if apply_to_domain {
                    persist_merge_conflict(transaction, outcome.conflict.as_ref(), result)?;
                }
                transaction.execute(
                    "DELETE FROM sync_entity_versions
                     WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name = ?3",
                    params![entity_kind, operation.entity.id, DELETE_FIELD],
                )?;
                transaction.execute(
                    "DELETE FROM sync_delete_snapshots
                     WHERE entity_kind = ?1 AND entity_id = ?2",
                    params![entity_kind, operation.entity.id],
                )?;
                transaction.execute(
                    "DELETE FROM sync_outbox
                     WHERE operation_id = ?1",
                    [&tombstone.operation_id],
                )?;
                resurrecting = true;
            }

            let current = load_entity_version_with_state(
                transaction,
                entity_kind,
                &operation.entity.id,
                field,
            )?;
            let mut retained = None;
            let mut current_applied_to_domain = None;
            let mut winner_published = true;
            if let Some((current_op, current_applied, current_published)) = current {
                let outcome = merge_operations(&current_op, operation)
                    .map_err(|error| DatabaseError::Internal(error.to_string()))?;
                if apply_to_domain {
                    persist_merge_conflict(transaction, outcome.conflict.as_ref(), result)?;
                }
                current_applied_to_domain = Some(current_applied);
                if outcome.winner != *operation {
                    retained = Some(outcome.winner);
                    winner_published = current_published;
                } else if current_op.operation_id != operation.operation_id {
                    transaction
                        .prepare_cached("DELETE FROM sync_outbox WHERE operation_id = ?1")?
                        .execute([current_op.operation_id])?;
                }
            }
            let winner = retained.as_ref().unwrap_or(operation);
            let winner_is_incoming = resurrecting || retained.is_none();
            let applied_domain = if apply_to_domain && retained.is_none() {
                transcripts.apply(transaction, operation)?
            } else if apply_to_domain && resurrecting {
                transcripts.apply_owned(transaction, winner)?
            } else if !winner_is_incoming {
                current_applied_to_domain.unwrap_or(apply_to_domain)
            } else {
                apply_to_domain
            };
            let row_applied_to_domain =
                applied_domain && operation.entity.kind != SyncEntityKind::CredentialProfile;
            upsert_entity_version(
                transaction,
                entity_kind,
                field,
                winner,
                row_applied_to_domain,
                winner_published,
            )?;
            Ok(apply_to_domain && winner_is_incoming && applied_domain)
        }
        SyncOperationKind::DeleteEntity => {
            let mut statement = transaction.prepare_cached(
                "SELECT operation_json
                 FROM sync_entity_versions
                 WHERE entity_kind = ?1 AND entity_id = ?2
                 ORDER BY field_name",
            )?;
            let current_versions = statement
                .query_map(params![entity_kind, operation.entity.id], |row| {
                    row.get::<_, String>(0)
                })?
                .collect::<Result<Vec<_>, _>>()?;
            drop(statement);

            let mut delete_wins = true;
            let mut representative_conflict: Option<SyncConflict> = None;
            let mut snapshot_ops: Vec<SyncOperation> = Vec::new();
            let mut beaten_fields: Vec<(String, String)> = Vec::new();
            for current_json in current_versions {
                let current: SyncOperation = serde_json::from_str(&current_json)?;
                if matches!(current.kind, SyncOperationKind::SetField { .. }) {
                    snapshot_ops.push(current.clone());
                }
                let outcome = merge_operations(&current, operation)
                    .map_err(|error| DatabaseError::Internal(error.to_string()))?;
                if let Some(conflict) = outcome.conflict {
                    let is_preferred = matches!(
                        conflict.loser.kind.field(),
                        Some("title" | "name" | "document")
                    );
                    if representative_conflict.is_none() || is_preferred {
                        representative_conflict = Some(conflict);
                    }
                }
                if outcome.winner == *operation {
                    if matches!(current.kind, SyncOperationKind::SetField { .. }) {
                        beaten_fields.push((
                            operation_field(&current.kind).to_string(),
                            current.operation_id.clone(),
                        ));
                    }
                } else if !matches!(outcome.winner.kind, SyncOperationKind::DeleteEntity) {
                    delete_wins = false;
                }
            }
            if !delete_wins {
                let had_beaten = !beaten_fields.is_empty();
                for (field_name, beaten_op_id) in beaten_fields {
                    transaction.execute(
                        "DELETE FROM sync_entity_versions
                         WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name = ?3",
                        params![entity_kind, operation.entity.id, field_name],
                    )?;
                    transaction.execute(
                        "DELETE FROM sync_outbox WHERE operation_id = ?1",
                        [beaten_op_id],
                    )?;
                    if apply_to_domain {
                        transcripts.flush(transaction)?;
                        clear_beaten_domain_field(
                            transaction,
                            operation.entity.kind,
                            &operation.entity.id,
                            &field_name,
                        )?;
                    }
                }
                return Ok(apply_to_domain && had_beaten);
            }
            if !snapshot_ops.is_empty() {
                save_delete_snapshot_ops(
                    transaction,
                    entity_kind,
                    &operation.entity.id,
                    &snapshot_ops,
                    operation.version.clock.physical_ms,
                )?;
            }
            if let Some(conflict) = representative_conflict.as_mut() {
                conflict.entity_snapshot = snapshot_ops;
            }
            if apply_to_domain {
                persist_merge_conflict(transaction, representative_conflict.as_ref(), result)?;
            }

            if apply_to_domain {
                let _ = transcripts.apply(transaction, operation)?;
            }
            transaction.execute(
                "DELETE FROM sync_entity_versions
                 WHERE entity_kind = ?1 AND entity_id = ?2",
                params![entity_kind, operation.entity.id],
            )?;
            transaction.execute(
                "DELETE FROM sync_outbox
                 WHERE entity_kind = ?1 AND entity_id = ?2",
                params![entity_kind, operation.entity.id],
            )?;
            let row_applied_to_domain =
                apply_to_domain && operation.entity.kind != SyncEntityKind::CredentialProfile;
            upsert_entity_version(
                transaction,
                entity_kind,
                DELETE_FIELD,
                operation,
                row_applied_to_domain,
                true,
            )?;
            Ok(apply_to_domain)
        }
    }
}

fn row_text<'a>(row: &'a rusqlite::Row<'_>, index: usize) -> rusqlite::Result<&'a str> {
    let value = row.get_ref(index)?;
    value.as_str().map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(index, value.data_type(), Box::new(err))
    })
}

fn load_entity_version(
    transaction: &Transaction<'_>,
    entity_kind: &str,
    entity_id: &str,
    field_name: &str,
) -> Result<Option<SyncOperation>, DatabaseError> {
    Ok(
        load_entity_version_with_state(transaction, entity_kind, entity_id, field_name)?
            .map(|(op, _, _)| op),
    )
}

pub(crate) fn has_active_setting_value_in_tx(
    transaction: &Transaction<'_>,
    entity_id: &str,
) -> Result<bool, DatabaseError> {
    let kind_json = entity_kind_json(SyncEntityKind::Setting)?;
    if load_entity_version(transaction, &kind_json, entity_id, DELETE_FIELD)?.is_some() {
        return Ok(false);
    }
    Ok(load_entity_version(transaction, &kind_json, entity_id, "value")?.is_some())
}

fn load_entity_version_with_state(
    transaction: &Transaction<'_>,
    entity_kind: &str,
    entity_id: &str,
    field_name: &str,
) -> Result<Option<(SyncOperation, bool, bool)>, DatabaseError> {
    let mut statement = transaction.prepare_cached(
        "SELECT operation_json, applied_to_domain, published
         FROM sync_entity_versions
         WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name = ?3",
    )?;
    let mut rows = statement.query(params![entity_kind, entity_id, field_name])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    Ok(Some((
        serde_json::from_str(row_text(row, 0)?)?,
        row.get::<_, i64>(1)? != 0,
        row.get::<_, i64>(2)? != 0,
    )))
}

fn load_entity_set_field_operations(
    transaction: &Transaction<'_>,
    entity_kind: &str,
    entity_id: &str,
) -> Result<Vec<SyncOperation>, DatabaseError> {
    let mut statement = transaction.prepare_cached(
        "SELECT operation_json
         FROM sync_entity_versions
         WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name != ?3
         ORDER BY field_name",
    )?;
    let rows = statement
        .query_map(params![entity_kind, entity_id, DELETE_FIELD], |row| {
            row.get::<_, String>(0)
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|json| serde_json::from_str(&json).map_err(DatabaseError::SerializationError))
        .collect()
}

fn save_delete_snapshot_from_entity_versions(
    transaction: &Transaction<'_>,
    entity_kind: &str,
    entity_id: &str,
    created_at_ms: u64,
) -> Result<(), DatabaseError> {
    let ops = load_entity_set_field_operations(transaction, entity_kind, entity_id)?;
    if ops.is_empty() {
        return Ok(());
    }
    save_delete_snapshot_ops(transaction, entity_kind, entity_id, &ops, created_at_ms)
}

fn save_delete_snapshot_ops(
    transaction: &Transaction<'_>,
    entity_kind: &str,
    entity_id: &str,
    ops: &[SyncOperation],
    created_at_ms: u64,
) -> Result<(), DatabaseError> {
    let snapshot_json = serde_json::to_string(ops)?;
    transaction.execute(
        "INSERT INTO sync_delete_snapshots (entity_kind, entity_id, snapshot_json, created_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(entity_kind, entity_id) DO UPDATE SET
            snapshot_json = excluded.snapshot_json,
            created_at = excluded.created_at",
        params![
            entity_kind,
            entity_id,
            snapshot_json,
            u64_to_i64(created_at_ms, "delete snapshot time")?,
        ],
    )?;
    Ok(())
}

fn load_delete_snapshot_ops(
    transaction: &Transaction<'_>,
    kind: SyncEntityKind,
    entity_id: &str,
) -> Result<Vec<SyncOperation>, DatabaseError> {
    let entity_kind = entity_kind_json(kind)?;
    let raw = transaction
        .query_row(
            "SELECT snapshot_json
             FROM sync_delete_snapshots
             WHERE entity_kind = ?1 AND entity_id = ?2",
            params![entity_kind, entity_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    match raw {
        Some(json) => serde_json::from_str(&json).map_err(DatabaseError::SerializationError),
        None => Ok(Vec::new()),
    }
}

fn load_delete_snapshot_with_parent(
    transaction: &Transaction<'_>,
    kind: SyncEntityKind,
    entity_id: &str,
) -> Result<Vec<SyncOperation>, DatabaseError> {
    let mut ops = load_delete_snapshot_ops(transaction, kind, entity_id)?;
    match kind {
        SyncEntityKind::HistoryTranscript | SyncEntityKind::HistorySummary => {
            if !parent_history_item_exists(transaction, entity_id)? {
                ops.extend(load_delete_snapshot_ops(
                    transaction,
                    SyncEntityKind::HistoryItem,
                    entity_id,
                )?);
            }
        }
        SyncEntityKind::TranscriptSnapshot => {
            if let Ok((history_id, _)) = split_entity_id(entity_id, "transcript snapshot")
                && !parent_history_item_exists(transaction, history_id)?
            {
                ops.extend(load_delete_snapshot_ops(
                    transaction,
                    SyncEntityKind::HistoryItem,
                    history_id,
                )?);
            }
        }
        SyncEntityKind::TranscriptSegment => {
            if let Ok((history_id, _)) = split_entity_id(entity_id, "transcript segment")
                && !parent_history_item_exists(transaction, history_id)?
            {
                ops.extend(load_delete_snapshot_ops(
                    transaction,
                    SyncEntityKind::HistoryItem,
                    history_id,
                )?);
            }
        }
        SyncEntityKind::VocabularyRule => {
            if let Ok((set_kind, rest)) = split_entity_id(entity_id, "vocabulary rule")
                && let Ok((set_id, _)) = split_entity_id(rest, "vocabulary rule")
            {
                let set_exists: bool = transaction.query_row(
                    "SELECT EXISTS(SELECT 1 FROM vocabulary_sets WHERE kind = ?1 AND id = ?2)",
                    params![set_kind, set_id],
                    |row| row.get(0),
                )?;
                if !set_exists {
                    ops.extend(load_delete_snapshot_ops(
                        transaction,
                        SyncEntityKind::VocabularySet,
                        &format!("{set_kind}::{set_id}"),
                    )?);
                }
            }
        }
        _ => {}
    }
    Ok(ops)
}

fn upsert_entity_version(
    transaction: &Transaction<'_>,
    entity_kind: &str,
    field_name: &str,
    operation: &SyncOperation,
    applied_to_domain: bool,
    published: bool,
) -> Result<(), DatabaseError> {
    transaction
        .prepare_cached(
            "INSERT INTO sync_entity_versions (
            entity_kind, entity_id, field_name, operation_json, applied_to_domain, published
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(entity_kind, entity_id, field_name) DO UPDATE SET
            operation_json = excluded.operation_json,
            applied_to_domain = excluded.applied_to_domain,
            published = excluded.published",
        )?
        .execute(params![
            entity_kind,
            operation.entity.id,
            field_name,
            serde_json::to_string(operation)?,
            i64::from(applied_to_domain),
            i64::from(published),
        ])?;
    Ok(())
}

fn persist_merge_conflict(
    transaction: &Transaction<'_>,
    conflict: Option<&SyncConflict>,
    result: &mut SyncRemoteApplyResult,
) -> Result<(), DatabaseError> {
    if let Some(conflict) = conflict {
        insert_conflict(transaction, conflict)?;
        result.conflict_count += 1;
    }
    Ok(())
}

fn insert_conflict(
    transaction: &Transaction<'_>,
    conflict: &SyncConflict,
) -> Result<(), DatabaseError> {
    let entity_kind = entity_kind_json(conflict.winner.entity.kind)?;
    let field_name = operation_field(&conflict.winner.kind);
    transaction.execute(
        "INSERT INTO sync_conflicts (
            conflict_id, entity_kind, entity_id, field_name,
            conflict_json, created_at, resolved_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
        params![
            uuid::Uuid::new_v4().to_string(),
            entity_kind,
            conflict.winner.entity.id,
            field_name,
            serde_json::to_string(conflict)?,
            u64_to_i64(
                conflict
                    .winner
                    .version
                    .clock
                    .physical_ms
                    .max(conflict.loser.version.clock.physical_ms,),
                "conflict creation time",
            )?,
        ],
    )?;
    Ok(())
}

fn validate_identifier(value: &str, label: &str) -> Result<(), SyncError> {
    if value.trim().is_empty() {
        Err(SyncError::LocalRepository(format!(
            "Sync {label} must not be empty."
        )))
    } else {
        Ok(())
    }
}

fn validate_operation(operation: &SyncOperation) -> Result<(), SyncError> {
    if operation.operation_id.trim().is_empty()
        || operation.source_device_id.trim().is_empty()
        || operation.entity.id.trim().is_empty()
        || operation.version.device_id != operation.source_device_id
        || operation.version.operation_id != operation.operation_id
        || operation
            .causal_context
            .observed_sequences
            .get(&operation.source_device_id)
            .is_some_and(|sequence| *sequence >= operation.source_sequence)
        || operation
            .causal_context
            .observed_sequences
            .iter()
            .any(|(device_id, _)| device_id.trim().is_empty())
    {
        Err(SyncError::InvalidOperation(
            "Sync operation identity, sequence, version, or causal context is invalid.".to_string(),
        ))
    } else {
        Ok(())
    }
}

fn operation_field(kind: &SyncOperationKind) -> &str {
    kind.field().unwrap_or(DELETE_FIELD)
}

fn operation_allowed_incoming(preset: SyncPresetV1, operation: &SyncOperation) -> bool {
    if operation_allowed(preset, operation) {
        return true;
    }
    if !preset_allows(preset, operation.entity.kind) {
        return false;
    }
    let Some(field) = operation.kind.field() else {
        return true;
    };
    match operation.entity.kind {
        SyncEntityKind::Setting => {
            field == "value" && retired_setting_entity_key(&operation.entity.id).is_some()
        }
        SyncEntityKind::AutomationProfile => matches!(
            field,
            "name"
                | "translationLanguage"
                | "polishPresetId"
                | "summaryTemplateId"
                | "enabledTextReplacementSetIds"
                | "enabledHotwordSetIds"
                | "enabledPolishKeywordSetIds"
                | "enabledSpeakerProfileIds"
                | "createdAt"
                | "updatedAt"
        ),
        SyncEntityKind::AutomationRule => matches!(
            field,
            "kind"
                | "priority"
                | "profileId"
                | "profileSource"
                | "presetId"
                | "stageExportEnabled"
                | "actionAutoSummary"
                | "migrationNotice"
        ),
        _ => false,
    }
}

fn operation_allowed(preset: SyncPresetV1, operation: &SyncOperation) -> bool {
    if !preset_allows(preset, operation.entity.kind) {
        return false;
    }
    let Some(field) = operation.kind.field() else {
        return true;
    };
    match operation.entity.kind {
        SyncEntityKind::Project => matches!(
            field,
            "name"
                | "description"
                | "icon"
                | "color"
                | "sortOrder"
                | "createdAt"
                | "updatedAt"
                | "pipeline"
        ),
        SyncEntityKind::HistoryItem => matches!(
            field,
            "timestamp"
                | "duration"
                | "title"
                | "previewText"
                | "icon"
                | "kind"
                | "deletedAt"
                | "projectId"
        ),
        SyncEntityKind::HistoryTranscript => matches!(field, "document" | "segmentOrder"),
        SyncEntityKind::HistorySummary => field == "document",
        SyncEntityKind::TranscriptSegment => matches!(
            field,
            "text" | "translation" | "speaker" | "speakerAttribution" | "timing"
        ),
        SyncEntityKind::TranscriptSnapshot => {
            matches!(
                field,
                "document" | "reason" | "createdAt" | "segmentCount" | "label" | "pinned"
            )
        }
        SyncEntityKind::Setting => {
            field == "value" && portable_setting_entity_key(&operation.entity.id).is_some()
        }
        SyncEntityKind::SummaryTemplate => matches!(
            field,
            "name" | "instructions" | "sortOrder" | "createdAt" | "updatedAt"
        ),
        SyncEntityKind::PolishPreset => matches!(
            field,
            "name" | "context" | "sortOrder" | "createdAt" | "updatedAt"
        ),
        SyncEntityKind::VocabularySet => matches!(
            field,
            "name"
                | "enabled"
                | "ignoreCase"
                | "keywords"
                | "sortOrder"
                | "createdAt"
                | "updatedAt"
        ),
        SyncEntityKind::VocabularyRule => {
            matches!(field, "from" | "to" | "text" | "sortOrder")
        }
        SyncEntityKind::SpeakerProfile => is_allowed_speaker_profile_field(field),
        SyncEntityKind::AutomationProfile => false,
        SyncEntityKind::AutomationRule => matches!(
            field,
            "name"
                | "projectId"
                | "saveHistory"
                | "recursive"
                | "stageAutoPolish"
                | "stagePolishPresetId"
                | "stageAutoTranslate"
                | "stageTranslationLanguage"
                | "exportFormat"
                | "exportMode"
                | "exportPrefix"
                | "createdAt"
                | "updatedAt"
        ),
        SyncEntityKind::CredentialProfile => {
            matches!(
                field,
                "envelope" | "providerId" | "authorizedDeviceId" | "authorizedAtMs"
            )
        }
    }
}

// Queries using this predicate select the three version key columns first.
fn stored_field_allowed(
    row: &rusqlite::Row<'_>,
    scope: &SyncScopeConfig,
) -> Result<bool, DatabaseError> {
    let kind = serde_json::from_str(row_text(row, 0)?)?;
    Ok(entity_field_allowed_for_scope(
        scope,
        kind,
        row_text(row, 1)?,
        row_text(row, 2)?,
    ))
}

fn scoped_versions(
    statement: &mut rusqlite::CachedStatement<'_>,
    scope: &SyncScopeConfig,
    include: impl Fn(&SyncOperation) -> bool,
) -> Result<Vec<SyncOperation>, DatabaseError> {
    // Scan in table order: we sort by domain dependency below anyway. Skip
    // excluded payloads, but check the decoded operation too before using it.
    let mut rows = statement.query([])?;
    let mut operations = Vec::new();
    while let Some(row) = rows.next()? {
        if stored_field_allowed(row, scope)? {
            let operation = serde_json::from_str(row_text(row, 3)?)?;
            if operation_allowed_for_scope(scope, &operation) && include(&operation) {
                operations.push(operation);
            }
        }
    }
    fn key(op: &SyncOperation) -> (u8, u8, SyncEntityKind, &str, &str) {
        (
            entity_dependency_rank(op.entity.kind),
            setting_dependency_rank(op.entity.kind, &op.entity.id),
            op.entity.kind,
            &op.entity.id,
            operation_field(&op.kind),
        )
    }
    operations.sort_by(|left, right| key(left).cmp(&key(right)));
    Ok(operations)
}

fn operation_allowed_for_scope(scope: &SyncScopeConfig, operation: &SyncOperation) -> bool {
    let field = operation_field(&operation.kind);
    entity_field_allowed_for_scope(scope, operation.entity.kind, &operation.entity.id, field)
}

fn entity_field_allowed_for_scope(
    scope: &SyncScopeConfig,
    kind: SyncEntityKind,
    entity_id: &str,
    field: &str,
) -> bool {
    if !scope.allows_entity_kind(kind) {
        return false;
    }
    if field == DELETE_FIELD {
        return match kind {
            SyncEntityKind::Setting => portable_setting_entity_key(entity_id)
                .is_some_and(|key| scope.allows_setting_key(key)),
            SyncEntityKind::CredentialProfile => scope.credentials.allows_entity_id(entity_id),
            _ => true,
        };
    }
    match kind {
        SyncEntityKind::Setting => {
            field == "value"
                && portable_setting_entity_key(entity_id)
                    .is_some_and(|key| scope.allows_setting_key(key))
        }
        SyncEntityKind::CredentialProfile => {
            field == "envelope" && scope.credentials.allows_entity_id(entity_id)
        }
        _ => match kind {
            SyncEntityKind::Project => matches!(
                field,
                "name"
                    | "description"
                    | "icon"
                    | "color"
                    | "sortOrder"
                    | "createdAt"
                    | "updatedAt"
                    | "pipeline"
            ),
            SyncEntityKind::HistoryItem => matches!(
                field,
                "timestamp"
                    | "duration"
                    | "title"
                    | "previewText"
                    | "icon"
                    | "kind"
                    | "deletedAt"
                    | "projectId"
            ),
            SyncEntityKind::HistoryTranscript => matches!(field, "document" | "segmentOrder"),
            SyncEntityKind::HistorySummary => field == "document",
            SyncEntityKind::TranscriptSegment => matches!(
                field,
                "text" | "translation" | "speaker" | "speakerAttribution" | "timing"
            ),
            SyncEntityKind::TranscriptSnapshot => {
                matches!(
                    field,
                    "document" | "reason" | "createdAt" | "segmentCount" | "label" | "pinned"
                )
            }
            SyncEntityKind::SummaryTemplate => matches!(
                field,
                "name" | "instructions" | "sortOrder" | "createdAt" | "updatedAt"
            ),
            SyncEntityKind::PolishPreset => matches!(
                field,
                "name" | "context" | "sortOrder" | "createdAt" | "updatedAt"
            ),
            SyncEntityKind::VocabularySet => matches!(
                field,
                "name"
                    | "enabled"
                    | "ignoreCase"
                    | "keywords"
                    | "sortOrder"
                    | "createdAt"
                    | "updatedAt"
            ),
            SyncEntityKind::VocabularyRule => {
                matches!(field, "from" | "to" | "text" | "sortOrder")
            }
            SyncEntityKind::SpeakerProfile => is_allowed_speaker_profile_field(field),
            SyncEntityKind::AutomationProfile => false,
            SyncEntityKind::AutomationRule => matches!(
                field,
                "name"
                    | "projectId"
                    | "saveHistory"
                    | "recursive"
                    | "stageAutoPolish"
                    | "stagePolishPresetId"
                    | "stageAutoTranslate"
                    | "stageTranslationLanguage"
                    | "exportFormat"
                    | "exportMode"
                    | "exportPrefix"
                    | "createdAt"
                    | "updatedAt"
            ),
            SyncEntityKind::Setting | SyncEntityKind::CredentialProfile => unreachable!(),
        },
    }
}

fn clear_beaten_domain_field(
    transaction: &Transaction<'_>,
    kind: SyncEntityKind,
    entity_id: &str,
    field: &str,
) -> Result<(), DatabaseError> {
    match (kind, field) {
        (SyncEntityKind::Project, "description") => {
            transaction.execute(
                "UPDATE projects SET description = '' WHERE id = ?1",
                [entity_id],
            )?;
        }
        (SyncEntityKind::Project, "icon") => {
            transaction.execute("UPDATE projects SET icon = NULL WHERE id = ?1", [entity_id])?;
        }
        (SyncEntityKind::Project, "color") => {
            transaction.execute(
                "UPDATE projects SET color = NULL WHERE id = ?1",
                [entity_id],
            )?;
        }
        (SyncEntityKind::Project, "pipeline") => {
            transaction.execute(
                "DELETE FROM project_pipelines WHERE project_id = ?1",
                [entity_id],
            )?;
        }
        (SyncEntityKind::HistoryItem, "previewText") => {
            transaction.execute(
                "UPDATE history_items SET preview_text = '' WHERE id = ?1",
                [entity_id],
            )?;
        }
        (SyncEntityKind::HistoryItem, "icon") => {
            transaction.execute(
                "UPDATE history_items SET icon = NULL WHERE id = ?1",
                [entity_id],
            )?;
        }
        (SyncEntityKind::HistoryItem, "projectId") => {
            transaction.execute(
                "UPDATE history_items SET project_id = NULL WHERE id = ?1",
                [entity_id],
            )?;
        }
        (SyncEntityKind::HistoryItem, "deletedAt") => {
            transaction.execute(
                "UPDATE history_items SET deleted_at = NULL WHERE id = ?1",
                [entity_id],
            )?;
        }
        (SyncEntityKind::TranscriptSegment, "translation" | "speaker" | "speakerAttribution") => {
            let _ = apply_domain_field(transaction, kind, entity_id, field, &Value::Null)?;
        }
        (SyncEntityKind::AutomationRule, "stagePolishPresetId") => {
            transaction.execute(
                "UPDATE automation_rules SET stage_polish_preset_id = 'general' WHERE id = ?1",
                [entity_id],
            )?;
        }
        (SyncEntityKind::AutomationRule, "stageTranslationLanguage") => {
            transaction.execute(
                "UPDATE automation_rules SET stage_translation_language = 'en' WHERE id = ?1",
                [entity_id],
            )?;
        }
        (SyncEntityKind::AutomationRule, "exportPrefix") => {
            transaction.execute(
                "UPDATE automation_rules SET export_prefix = '' WHERE id = ?1",
                [entity_id],
            )?;
        }
        (SyncEntityKind::SpeakerProfile, field) => {
            if is_safe_speaker_id(entity_id)
                && let Some(sample_id) = parse_speaker_sample_field(field)
                && is_safe_speaker_id(sample_id)
            {
                let _ = apply_speaker_profile_sample_field(
                    transaction,
                    entity_id,
                    sample_id,
                    &Value::Null,
                )?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn apply_domain_operation(
    transaction: &Transaction<'_>,
    operation: &SyncOperation,
) -> Result<bool, DatabaseError> {
    match &operation.kind {
        SyncOperationKind::DeleteEntity => {
            apply_domain_delete(transaction, operation.entity.kind, &operation.entity.id)?;
            Ok(true)
        }
        SyncOperationKind::SetField { field, value } => apply_domain_field(
            transaction,
            operation.entity.kind,
            &operation.entity.id,
            field,
            value,
        ),
    }
}

fn apply_domain_delete(
    transaction: &Transaction<'_>,
    kind: SyncEntityKind,
    entity_id: &str,
) -> Result<(), DatabaseError> {
    match kind {
        SyncEntityKind::Project => {
            transaction.execute(
                "UPDATE automation_rules SET project_id = '', enabled = 0 WHERE project_id = ?1",
                [entity_id],
            )?;
            transaction.execute(
                "DELETE FROM project_pipelines WHERE project_id = ?1",
                [entity_id],
            )?;
            execute_delete(transaction, "projects", "id", entity_id)?;
            crate::llm_usage::clear_llm_usage_project_id_in_transaction(transaction, entity_id)
        }
        SyncEntityKind::HistoryItem => {
            execute_delete(transaction, "history_items", "id", entity_id)
        }
        SyncEntityKind::HistoryTranscript => {
            execute_delete(transaction, "history_transcripts", "history_id", entity_id)
        }
        SyncEntityKind::TranscriptSegment => {
            let (history_id, segment_id) = split_entity_id(entity_id, "transcript segment")?;
            let Some(raw_segments) = transaction
                .query_row(
                    "SELECT segments FROM history_transcripts WHERE history_id = ?1",
                    [history_id],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
            else {
                return Ok(());
            };
            let mut segments: Vec<Value> = serde_json::from_str(&raw_segments).unwrap_or_default();
            let prev_len = segments.len();
            segments.retain(|seg| seg.get("id").and_then(Value::as_str) != Some(segment_id));
            if segments.len() != prev_len {
                let encoded = serde_json::to_string(&segments)?;
                transaction.execute(
                    "UPDATE history_transcripts SET segments = ?1 WHERE history_id = ?2",
                    params![encoded, history_id],
                )?;
                if let Ok(normalized) =
                    normalize_history_transcript_segments(Value::Array(segments))
                {
                    transaction.execute(
                        "UPDATE history_items SET search_content = ?1 WHERE id = ?2",
                        params![normalized.search_content, history_id],
                    )?;
                }
            }
            Ok(())
        }
        SyncEntityKind::HistorySummary => {
            execute_delete(transaction, "history_summaries", "history_id", entity_id)
        }
        SyncEntityKind::TranscriptSnapshot => {
            let (history_id, snapshot_id) = split_entity_id(entity_id, "transcript snapshot")?;
            transaction.execute(
                "DELETE FROM transcript_snapshots WHERE history_id = ?1 AND id = ?2",
                params![history_id, snapshot_id],
            )?;
            Ok(())
        }
        SyncEntityKind::Setting => remove_app_config_field(transaction, entity_id),
        SyncEntityKind::SummaryTemplate => {
            execute_delete(transaction, "summary_templates", "id", entity_id)
        }
        SyncEntityKind::PolishPreset => {
            execute_delete(transaction, "polish_presets", "id", entity_id)
        }
        SyncEntityKind::VocabularySet => {
            let (set_kind, set_id) = split_entity_id(entity_id, "vocabulary set")?;
            transaction.execute(
                "DELETE FROM vocabulary_sets WHERE kind = ?1 AND id = ?2",
                params![set_kind, set_id],
            )?;
            Ok(())
        }
        SyncEntityKind::VocabularyRule => {
            let (set_kind, rest) = split_entity_id(entity_id, "vocabulary rule")?;
            let (set_id, rule_id) = split_entity_id(rest, "vocabulary rule")?;
            transaction.execute(
                "DELETE FROM vocabulary_rules
                 WHERE set_kind = ?1 AND set_id = ?2 AND id = ?3",
                params![set_kind, set_id, rule_id],
            )?;
            Ok(())
        }
        SyncEntityKind::SpeakerProfile => {
            if is_safe_speaker_id(entity_id) {
                transaction.execute(
                    "INSERT INTO sync_speaker_file_deletions (profile_id, sample_id, file_path)
                     VALUES (?1, NULL, '')",
                    [entity_id],
                )?;
            }
            execute_delete(transaction, "speaker_profiles", "id", entity_id)
        }
        SyncEntityKind::AutomationProfile => Ok(()),
        SyncEntityKind::AutomationRule => {
            execute_delete(transaction, "automation_rules", "id", entity_id)
        }
        SyncEntityKind::CredentialProfile => Ok(()),
    }
}

fn apply_domain_field(
    transaction: &Transaction<'_>,
    kind: SyncEntityKind,
    entity_id: &str,
    field: &str,
    value: &Value,
) -> Result<bool, DatabaseError> {
    match kind {
        SyncEntityKind::Project => {
            apply_project_field(transaction, entity_id, field, value, kind)?;
            Ok(true)
        }
        SyncEntityKind::HistoryItem => {
            apply_history_item_field(transaction, entity_id, field, value)
        }
        SyncEntityKind::HistoryTranscript => {
            if !parent_history_item_exists(transaction, entity_id)? {
                return Ok(false);
            }
            match field {
                "document" => {
                    let document = serde_json::to_string(value)?;
                    transaction.execute(
                        "INSERT INTO history_transcripts (history_id, segments) VALUES (?1, ?2)
                         ON CONFLICT(history_id) DO UPDATE SET segments = excluded.segments",
                        params![entity_id, document],
                    )?;
                    if let Ok(normalized) = normalize_history_transcript_segments(value.clone()) {
                        transaction.execute(
                            "UPDATE history_items SET search_content = ?1 WHERE id = ?2",
                            params![normalized.search_content, entity_id],
                        )?;
                    }
                    Ok(true)
                }
                "segmentOrder" => {
                    let Some(order_ids) = value.as_array().map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect::<Vec<_>>()
                    }) else {
                        return Err(DatabaseError::Internal(
                            "Sync HistoryTranscript segmentOrder must be an array of IDs."
                                .to_string(),
                        ));
                    };
                    let Some(raw_segments) = transaction
                        .query_row(
                            "SELECT segments FROM history_transcripts WHERE history_id = ?1",
                            [entity_id],
                            |row| row.get::<_, String>(0),
                        )
                        .optional()?
                    else {
                        return Ok(true);
                    };
                    let segments: Vec<Value> =
                        serde_json::from_str(&raw_segments).unwrap_or_default();
                    let reordered = reorder_transcript_json_segments(segments, &order_ids);
                    let encoded = serde_json::to_string(&reordered)?;
                    transaction.execute(
                        "UPDATE history_transcripts SET segments = ?1 WHERE history_id = ?2",
                        params![encoded, entity_id],
                    )?;
                    if let Ok(normalized) =
                        normalize_history_transcript_segments(Value::Array(reordered))
                    {
                        transaction.execute(
                            "UPDATE history_items SET search_content = ?1 WHERE id = ?2",
                            params![normalized.search_content, entity_id],
                        )?;
                    }
                    Ok(true)
                }
                _ => unsupported_field(SyncEntityKind::HistoryTranscript, field),
            }
        }
        SyncEntityKind::TranscriptSegment => {
            apply_transcript_segment_field(transaction, entity_id, field, value)
        }
        SyncEntityKind::HistorySummary => {
            require_field(field, "document")?;
            if !parent_history_item_exists(transaction, entity_id)? {
                return Ok(false);
            }
            let document = serde_json::to_string(value)?;
            transaction.execute(
                "INSERT INTO history_summaries (history_id, payload) VALUES (?1, ?2)
                 ON CONFLICT(history_id) DO UPDATE SET payload = excluded.payload",
                params![entity_id, document],
            )?;
            Ok(true)
        }
        SyncEntityKind::TranscriptSnapshot => {
            apply_transcript_snapshot_field(transaction, entity_id, field, value)
        }
        SyncEntityKind::Setting => apply_app_config_field(transaction, entity_id, field, value),
        SyncEntityKind::SummaryTemplate => {
            apply_simple_record_field(
                transaction,
                "summary_templates",
                entity_id,
                field,
                value,
                &[
                    ("name", "name"),
                    ("instructions", "instructions"),
                    ("sortOrder", "sort_order"),
                    ("createdAt", "created_at"),
                    ("updatedAt", "updated_at"),
                ],
            )?;
            Ok(true)
        }
        SyncEntityKind::PolishPreset => {
            apply_simple_record_field(
                transaction,
                "polish_presets",
                entity_id,
                field,
                value,
                &[
                    ("name", "name"),
                    ("context", "context"),
                    ("sortOrder", "sort_order"),
                    ("createdAt", "created_at"),
                    ("updatedAt", "updated_at"),
                ],
            )?;
            Ok(true)
        }
        SyncEntityKind::VocabularySet => {
            apply_vocabulary_set_field(transaction, entity_id, field, value)?;
            Ok(true)
        }
        SyncEntityKind::VocabularyRule => {
            apply_vocabulary_rule_field(transaction, entity_id, field, value)
        }
        SyncEntityKind::SpeakerProfile => {
            if !is_safe_speaker_id(entity_id) {
                log::warn!(
                    "[Sync] Skipping remote speaker profile with invalid id '{entity_id}' to avoid cursor deadlock."
                );
                return Ok(false);
            }
            if let Some(sample_id) = parse_speaker_sample_field(field) {
                return apply_speaker_profile_sample_field(
                    transaction,
                    entity_id,
                    sample_id,
                    value,
                );
            }
            apply_simple_record_field(
                transaction,
                "speaker_profiles",
                entity_id,
                field,
                value,
                &[
                    ("name", "name"),
                    ("enabled", "enabled"),
                    ("scope", "scope"),
                    ("projectIds", "project_ids"),
                    ("sortOrder", "sort_order"),
                    ("createdAt", "created_at"),
                    ("updatedAt", "updated_at"),
                ],
            )?;
            transaction.execute(
                "DELETE FROM sync_speaker_file_deletions
                 WHERE profile_id = ?1 AND sample_id IS NULL",
                [entity_id],
            )?;
            Ok(true)
        }
        SyncEntityKind::AutomationProfile => Ok(true),
        SyncEntityKind::AutomationRule => {
            apply_automation_rule_field(transaction, entity_id, field, value)?;
            Ok(true)
        }
        SyncEntityKind::CredentialProfile => Ok(true),
    }
}

fn parent_history_item_exists(
    transaction: &Transaction<'_>,
    history_id: &str,
) -> Result<bool, DatabaseError> {
    let exists: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM history_items WHERE id = ?1)",
        [history_id],
        |row| row.get(0),
    )?;
    Ok(exists)
}

fn materialize_pending_children(
    transaction: &Transaction<'_>,
    kind: SyncEntityKind,
    parent_id: &str,
) -> Result<(), DatabaseError> {
    let kind_json = entity_kind_json(kind)?;
    // History documents are keyed by the parent itself. Segment, snapshot
    // and vocabulary rule keys contain the parent as a literal prefix. Only
    // project links live in a field value rather than the child key.
    let mut pending = Vec::new();
    {
        let mut statement;
        let mut rows = match kind {
            SyncEntityKind::HistoryItem => {
                statement = transaction.prepare_cached(
                    "SELECT entity_id, field_name, operation_json FROM sync_entity_versions
                     WHERE entity_kind = ?1 AND applied_to_domain = 0",
                )?;
                statement.query([&kind_json])?
            }
            SyncEntityKind::HistoryTranscript | SyncEntityKind::HistorySummary => {
                statement = transaction.prepare_cached(
                    "SELECT entity_id, field_name, operation_json FROM sync_entity_versions
                     WHERE entity_kind = ?1 AND entity_id = ?2 AND applied_to_domain = 0",
                )?;
                statement.query(params![kind_json, parent_id])?
            }
            _ => {
                let (start, end) = child_key_bounds(parent_id);
                statement = transaction.prepare_cached(
                    "SELECT entity_id, field_name, operation_json FROM sync_entity_versions
                     WHERE entity_kind = ?1 AND entity_id >= ?2 AND entity_id < ?3 AND applied_to_domain = 0",
                )?;
                statement.query(params![kind_json, start, end])?
            }
        };
        while let Some(row) = rows.next()? {
            pending.push((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                serde_json::from_str::<SyncOperation>(row_text(row, 2)?)?,
            ));
        }
    }
    if pending.is_empty() {
        return Ok(());
    }
    let mut mark = transaction.prepare_cached(
        "UPDATE sync_entity_versions SET applied_to_domain = 1
         WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name = ?3",
    )?;
    let mut transcripts = TranscriptBatch::default();
    for (entity_id, field_name, op) in &pending {
        if transcripts.apply(transaction, op)? {
            mark.execute(params![kind_json, entity_id, field_name])?;
        }
    }
    transcripts.flush(transaction)
}

fn apply_project_field(
    transaction: &Transaction<'_>,
    entity_id: &str,
    field: &str,
    value: &Value,
    kind: SyncEntityKind,
) -> Result<(), DatabaseError> {
    let inserted = transaction.execute(
        "INSERT OR IGNORE INTO projects (id, created_at, updated_at) VALUES (?1, 0, 0)",
        [entity_id],
    )?;
    if field == "pipeline" {
        let payload = serde_json::to_string(value)?;
        transaction.execute(
            "INSERT INTO project_pipelines (project_id, pipeline_json, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(project_id) DO UPDATE SET pipeline_json = excluded.pipeline_json, updated_at = excluded.updated_at",
            params![entity_id, payload, legacy_change_time::now_ms() as i64],
        )?;
        return Ok(());
    }
    let column = match field {
        "name" => "name",
        "description" => "description",
        "icon" => "icon",
        "color" => "color",
        "sortOrder" => "sort_order",
        "createdAt" => "created_at",
        "updatedAt" => "updated_at",
        _ => return unsupported_field(kind, field),
    };
    update_json_column(transaction, "projects", "id", entity_id, column, value)?;
    if inserted > 0 {
        materialize_pending_children(transaction, SyncEntityKind::HistoryItem, entity_id)?;
    }
    Ok(())
}

fn apply_history_item_field(
    transaction: &Transaction<'_>,
    entity_id: &str,
    field: &str,
    value: &Value,
) -> Result<bool, DatabaseError> {
    let inserted = transaction
        .prepare_cached("INSERT OR IGNORE INTO history_items (id, timestamp) VALUES (?1, 0)")?
        .execute([entity_id])?;
    if inserted > 0 {
        for kind in [
            SyncEntityKind::HistoryTranscript,
            SyncEntityKind::TranscriptSegment,
            SyncEntityKind::HistorySummary,
            SyncEntityKind::TranscriptSnapshot,
        ] {
            materialize_pending_children(transaction, kind, entity_id)?;
        }
    }
    if field == "projectId" {
        let project_id = value.as_str().filter(|pid| !pid.is_empty());
        if let Some(pid) = project_id {
            // A late project retries all pending links. Keep tombstone handling
            // for other missing projects, but do not rewrite existing inbox rows.
            let project_exists: bool = transaction
                .prepare_cached("SELECT EXISTS(SELECT 1 FROM projects WHERE id = ?1)")?
                .query_row([pid], |row| row.get(0))?;
            if !project_exists {
                transaction.prepare_cached(
                    "UPDATE history_items SET project_id = NULL WHERE id = ?1 AND project_id IS NOT NULL",
                )?.execute([entity_id])?;
                let project_kind = entity_kind_json(SyncEntityKind::Project)?;
                let project_deleted: bool = transaction
                    .prepare_cached(
                        "SELECT EXISTS(
                        SELECT 1 FROM sync_entity_versions
                        WHERE entity_kind = ?1 AND entity_id = ?2 AND field_name = ?3
                    )",
                    )?
                    .query_row(params![project_kind, pid, DELETE_FIELD], |row| row.get(0))?;
                return Ok(project_deleted);
            }
        }
        transaction
            .prepare_cached("UPDATE history_items SET project_id = ?1 WHERE id = ?2")?
            .execute(params![project_id, entity_id])?;
        return Ok(true);
    }
    let column = match field {
        "timestamp" => "timestamp",
        "duration" => "duration",
        "title" => "title",
        "previewText" => "preview_text",
        "icon" => "icon",
        "kind" => "kind",
        "deletedAt" => "deleted_at",
        _ => return unsupported_field(SyncEntityKind::HistoryItem, field),
    };
    update_json_column(transaction, "history_items", "id", entity_id, column, value)?;
    Ok(true)
}

fn apply_transcript_snapshot_field(
    transaction: &Transaction<'_>,
    entity_id: &str,
    field: &str,
    value: &Value,
) -> Result<bool, DatabaseError> {
    let (history_id, snapshot_id) = split_entity_id(entity_id, "transcript snapshot")?;
    if !parent_history_item_exists(transaction, history_id)? {
        return Ok(false);
    }
    transaction.execute(
        "INSERT OR IGNORE INTO transcript_snapshots
         (id, history_id, reason, created_at, segment_count, segments)
         VALUES (?1, ?2, 'manual_checkpoint', 0, 0, '[]')",
        params![snapshot_id, history_id],
    )?;
    let (column, encoded) = match field {
        "document" => ("segments", Value::String(serde_json::to_string(value)?)),
        "reason" => ("reason", value.clone()),
        "createdAt" => ("created_at", value.clone()),
        "segmentCount" => ("segment_count", value.clone()),
        "label" => ("label", value.clone()),
        "pinned" => (
            "pinned",
            Value::from(if value.as_bool().unwrap_or(false) {
                1
            } else {
                0
            }),
        ),
        _ => return unsupported_field(SyncEntityKind::TranscriptSnapshot, field),
    };
    update_json_composite_column(
        transaction,
        "transcript_snapshots",
        history_id,
        snapshot_id,
        column,
        &encoded,
    )?;
    Ok(true)
}

fn apply_app_config_field(
    transaction: &Transaction<'_>,
    entity_id: &str,
    field: &str,
    value: &Value,
) -> Result<bool, DatabaseError> {
    if sona_core::config::is_retired_setting_entity_id(entity_id) {
        require_field(field, "value")?;
        return Ok(true);
    }
    let Some(setting_key) = portable_setting_entity_key(entity_id) else {
        return unsupported_field(SyncEntityKind::Setting, field).map(|()| false);
    };
    require_field(field, "value")?;

    let mut portable = crate::config_store::layered::load_portable_or_default_in_tx(transaction)?;
    if let Some(entry) = sona_core::config::find_portable_entry_by_entity_id(entity_id) {
        if let Err(err) = (entry.apply)(&mut portable, value) {
            log::warn!(
                "[Sync] Skipping invalid remote setting '{entity_id}' to avoid cursor deadlock: {err}"
            );
            return Ok(false);
        }
        if entity_id == "app-config::mediaServers"
            && portable.media_servers.active_media_server_id.is_none()
            && let Some(op_json) = transaction
                .query_row(
                    "SELECT operation_json FROM sync_entity_versions
                     WHERE entity_kind = ?1 AND entity_id = 'app-config::activeMediaServerId' AND field_name = 'value'",
                    [entity_kind_json(SyncEntityKind::Setting)?],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
            && let Ok(op) = serde_json::from_str::<SyncOperation>(&op_json)
            && let SyncOperationKind::SetField {
                value: Value::String(saved_id),
                ..
            } = op.kind
        {
            let trimmed = saved_id.trim();
            if !trimmed.is_empty()
                && portable
                    .media_servers
                    .servers
                    .iter()
                    .any(|server| server.id == trimmed)
            {
                portable.media_servers.active_media_server_id = Some(trimmed.to_string());
            }
        }
    } else if sona_core::config::is_legacy_envelope_setting_key(setting_key) {
        if let Err(err) =
            sona_core::config::apply_legacy_envelope_setting(&mut portable, setting_key, value)
        {
            log::warn!(
                "[Sync] Skipping invalid legacy setting '{entity_id}' to avoid cursor deadlock: {err}"
            );
            return Ok(false);
        }
    } else {
        return unsupported_field(SyncEntityKind::Setting, field).map(|()| false);
    }

    if let Err(err) = portable.normalize_and_validate() {
        log::warn!(
            "[Sync] Skipping setting '{entity_id}' failing PortableConfig normalization: {err}"
        );
        return Ok(false);
    }

    let updated_at = transaction
        .query_row(
            "SELECT updated_at FROM config_portable WHERE id = 1",
            [],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
        .or_else(|| {
            transaction
                .query_row(
                    "SELECT updated_at FROM app_config WHERE id = 1",
                    [],
                    |row| row.get::<_, i64>(0),
                )
                .ok()
        })
        .unwrap_or(0);

    crate::config_store::layered::save_portable_in_tx(transaction, &portable, updated_at)?;
    let device = crate::config_store::layered::load_device_or_default_in_tx(transaction)?;
    crate::config_store::layered::sync_shadow_from_layered_in_tx(
        transaction,
        &portable,
        &device,
        updated_at,
        None,
    )?;
    Ok(true)
}

fn remove_app_config_field(
    transaction: &Transaction<'_>,
    entity_id: &str,
) -> Result<(), DatabaseError> {
    if sona_core::config::is_retired_setting_entity_id(entity_id) {
        return Ok(());
    }
    let Some(entry) = sona_core::config::find_portable_entry_by_entity_id(entity_id) else {
        if portable_setting_entity_key(entity_id).is_some() {
            return Ok(());
        }
        if entity_id.starts_with("app-config::") {
            log::debug!(
                "[Sync] Skipping DeleteEntity for unknown future setting key '{entity_id}'"
            );
            return Ok(());
        }
        return Err(DatabaseError::Internal(
            "Sync setting entity ID is invalid.".to_string(),
        ));
    };

    let Some(mut portable) = crate::config_store::layered::load_portable_in_tx(transaction)? else {
        return Ok(());
    };
    (entry.remove)(&mut portable);
    portable
        .normalize_and_validate()
        .map_err(|err| DatabaseError::Internal(err.to_string()))?;

    let updated_at = transaction
        .query_row(
            "SELECT updated_at FROM config_portable WHERE id = 1",
            [],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
        .unwrap_or(0);
    crate::config_store::layered::save_portable_in_tx(transaction, &portable, updated_at)?;
    let device = crate::config_store::layered::load_device_or_default_in_tx(transaction)?;
    crate::config_store::layered::sync_shadow_from_layered_in_tx(
        transaction,
        &portable,
        &device,
        updated_at,
        None,
    )?;
    Ok(())
}

fn retired_setting_key(field: &str) -> bool {
    sona_core::config::is_retired_setting_key(field)
}

fn portable_setting_entity_key(entity_id: &str) -> Option<&str> {
    let setting_key = entity_id.strip_prefix("app-config::")?;
    (sona_core::config::find_portable_entry_by_key(setting_key).is_some()
        || sona_core::config::is_legacy_envelope_setting_key(setting_key))
    .then_some(setting_key)
}

fn retired_setting_entity_key(entity_id: &str) -> Option<&str> {
    let setting_key = entity_id.strip_prefix("app-config::")?;
    retired_setting_key(setting_key).then_some(setting_key)
}

fn is_allowed_speaker_profile_field(field: &str) -> bool {
    matches!(
        field,
        "name" | "enabled" | "scope" | "projectIds" | "sortOrder" | "createdAt" | "updatedAt"
    ) || parse_speaker_sample_field(field).is_some_and(is_safe_speaker_id)
}

fn apply_speaker_profile_sample_field(
    transaction: &Transaction<'_>,
    profile_id: &str,
    sample_id: &str,
    value: &Value,
) -> Result<bool, DatabaseError> {
    if !is_safe_speaker_id(sample_id) {
        log::warn!(
            "[Sync] Skipping remote speaker sample with invalid id '{profile_id}/{sample_id}' to avoid cursor deadlock."
        );
        return Ok(false);
    }
    if value.is_null() {
        let existing_path: Option<String> = transaction
            .query_row(
                "SELECT file_path FROM speaker_profile_samples WHERE profile_id = ?1 AND id = ?2",
                params![profile_id, sample_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(prev_path) = existing_path {
            transaction.execute(
                "INSERT INTO sync_speaker_file_deletions (profile_id, sample_id, file_path)
                 VALUES (?1, ?2, ?3)",
                params![profile_id, sample_id, prev_path],
            )?;
            transaction.execute(
                "DELETE FROM speaker_profile_samples WHERE profile_id = ?1 AND id = ?2",
                params![profile_id, sample_id],
            )?;
        }
        return Ok(true);
    }
    let payload: SyncedSpeakerSamplePayload = match serde_json::from_value(value.clone()) {
        Ok(payload) => payload,
        Err(error) => {
            log::warn!(
                "[Sync] Skipping invalid remote speaker sample payload '{profile_id}/{sample_id}' to avoid cursor deadlock: {error}"
            );
            return Ok(false);
        }
    };
    if !is_valid_sha256_hex(&payload.content_hash) {
        log::warn!(
            "[Sync] Skipping remote speaker sample '{profile_id}/{sample_id}' with invalid contentHash to avoid cursor deadlock."
        );
        return Ok(false);
    }
    if payload.byte_size == 0 || payload.byte_size > MAX_SYNC_SPEAKER_SAMPLE_BYTES as u64 {
        log::warn!(
            "[Sync] Skipping remote speaker sample '{profile_id}/{sample_id}' with out-of-range byteSize ({}) to avoid cursor deadlock.",
            payload.byte_size
        );
        return Ok(false);
    }
    if !payload.duration_seconds.is_finite() || payload.duration_seconds < 0.0 {
        log::warn!(
            "[Sync] Skipping remote speaker sample '{profile_id}/{sample_id}' with invalid durationSeconds ({}) to avoid cursor deadlock.",
            payload.duration_seconds
        );
        return Ok(false);
    }
    // Ensure parent profile row exists if sample fields arrive before profile metadata.
    transaction.execute(
        "INSERT OR IGNORE INTO speaker_profiles (id) VALUES (?1)",
        [profile_id],
    )?;
    // Profile is live again; cancel any pending whole-profile directory deletion.
    transaction.execute(
        "DELETE FROM sync_speaker_file_deletions
         WHERE profile_id = ?1 AND sample_id IS NULL",
        [profile_id],
    )?;
    let existing: Option<(String, String)> = transaction
        .query_row(
            "SELECT file_path, content_hash FROM speaker_profile_samples
             WHERE profile_id = ?1 AND id = ?2",
            params![profile_id, sample_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let next_file_path = match existing {
        Some((prev_path, prev_hash)) if prev_hash == payload.content_hash => {
            if !prev_path.is_empty() {
                transaction.execute(
                    "DELETE FROM sync_speaker_file_deletions
                     WHERE profile_id = ?1 AND sample_id = ?2
                       AND (file_path = ?3 OR file_path = '')",
                    params![profile_id, sample_id, prev_path],
                )?;
            }
            prev_path
        }
        Some((prev_path, _)) => {
            if !prev_path.is_empty() {
                transaction.execute(
                    "INSERT INTO sync_speaker_file_deletions (profile_id, sample_id, file_path)
                     VALUES (?1, ?2, ?3)",
                    params![profile_id, sample_id, prev_path],
                )?;
            }
            String::new()
        }
        None => String::new(),
    };
    let byte_size_i64 = i64::try_from(payload.byte_size).unwrap_or(i64::MAX);
    transaction.execute(
        "INSERT INTO speaker_profile_samples (
            id, profile_id, file_path, source_name, duration_seconds, sort_order,
            content_hash, byte_size
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(profile_id, id) DO UPDATE SET
            file_path = excluded.file_path,
            source_name = excluded.source_name,
            duration_seconds = excluded.duration_seconds,
            sort_order = excluded.sort_order,
            content_hash = excluded.content_hash,
            byte_size = excluded.byte_size",
        params![
            sample_id,
            profile_id,
            next_file_path,
            payload.source_name,
            payload.duration_seconds,
            i64::from(payload.sort_order),
            payload.content_hash,
            byte_size_i64,
        ],
    )?;
    transaction.execute(
        "INSERT INTO sync_speaker_blobs (content_hash, byte_size, uploaded_at_ms, unreferenced_at_ms)
         VALUES (?1, ?2, NULL, NULL)
         ON CONFLICT(content_hash) DO UPDATE SET
            byte_size = CASE WHEN excluded.byte_size > 0 THEN excluded.byte_size ELSE sync_speaker_blobs.byte_size END,
            unreferenced_at_ms = NULL",
        params![payload.content_hash, byte_size_i64],
    )?;
    Ok(true)
}

fn apply_simple_record_field(
    transaction: &Transaction<'_>,
    table: &str,
    entity_id: &str,
    field: &str,
    value: &Value,
    fields: &[(&str, &str)],
) -> Result<(), DatabaseError> {
    let insert_sql = format!("INSERT OR IGNORE INTO {table} (id) VALUES (?1)");
    transaction.execute(&insert_sql, [entity_id])?;
    let Some((_, column)) = fields.iter().find(|(candidate, _)| *candidate == field) else {
        return Err(DatabaseError::Internal(format!(
            "Unsupported sync field {field} for {table}."
        )));
    };
    update_json_column(transaction, table, "id", entity_id, column, value)
}

fn apply_vocabulary_set_field(
    transaction: &Transaction<'_>,
    entity_id: &str,
    field: &str,
    value: &Value,
) -> Result<(), DatabaseError> {
    let (set_kind, set_id) = split_entity_id(entity_id, "vocabulary set")?;
    if !matches!(set_kind, "text_replacement" | "hotword" | "polish_keyword") {
        return Err(DatabaseError::Internal(
            "Sync vocabulary set kind is invalid.".to_string(),
        ));
    }
    let inserted = transaction.execute(
        "INSERT OR IGNORE INTO vocabulary_sets (id, kind) VALUES (?1, ?2)",
        params![set_id, set_kind],
    )?;
    let column = match field {
        "name" => "name",
        "enabled" => "enabled",
        "ignoreCase" => "ignore_case",
        "keywords" => "keywords",
        "sortOrder" => "sort_order",
        "createdAt" => "created_at",
        "updatedAt" => "updated_at",
        _ => return unsupported_field(SyncEntityKind::VocabularySet, field),
    };
    let sql = format!("UPDATE vocabulary_sets SET {column} = ?1 WHERE kind = ?2 AND id = ?3");
    transaction.execute(&sql, params![json_to_sql_value(value)?, set_kind, set_id])?;
    if inserted > 0 {
        materialize_pending_children(transaction, SyncEntityKind::VocabularyRule, entity_id)?;
    }
    Ok(())
}

fn apply_vocabulary_rule_field(
    transaction: &Transaction<'_>,
    entity_id: &str,
    field: &str,
    value: &Value,
) -> Result<bool, DatabaseError> {
    let (set_kind, rest) = split_entity_id(entity_id, "vocabulary rule")?;
    let (set_id, rule_id) = split_entity_id(rest, "vocabulary rule")?;
    let set_exists: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM vocabulary_sets WHERE kind = ?1 AND id = ?2)",
        params![set_kind, set_id],
        |row| row.get(0),
    )?;
    if !set_exists {
        return Ok(false);
    }
    transaction.execute(
        "INSERT OR IGNORE INTO vocabulary_rules (id, set_kind, set_id)
         VALUES (?1, ?2, ?3)",
        params![rule_id, set_kind, set_id],
    )?;
    let column = match field {
        "from" => "from_text",
        "to" => "to_text",
        "text" => "text",
        "sortOrder" => "sort_order",
        _ => return unsupported_field(SyncEntityKind::VocabularyRule, field),
    };
    let sql = format!(
        "UPDATE vocabulary_rules SET {column} = ?1
         WHERE set_kind = ?2 AND set_id = ?3 AND id = ?4"
    );
    transaction.execute(
        &sql,
        params![json_to_sql_value(value)?, set_kind, set_id, rule_id],
    )?;
    Ok(true)
}

fn apply_automation_rule_field(
    transaction: &Transaction<'_>,
    entity_id: &str,
    field: &str,
    value: &Value,
) -> Result<(), DatabaseError> {
    if matches!(
        field,
        "kind"
            | "priority"
            | "profileId"
            | "profileSource"
            | "presetId"
            | "stageExportEnabled"
            | "actionAutoSummary"
            | "migrationNotice"
    ) {
        return Ok(());
    }
    transaction.execute(
        "INSERT OR IGNORE INTO automation_rules (id) VALUES (?1)",
        [entity_id],
    )?;
    if field == "projectId" {
        let project_id = value.as_str().unwrap_or_default().trim();
        if project_id == "none" {
            transaction.execute(
                "UPDATE automation_rules SET project_id = '', save_history = 0 WHERE id = ?1",
                [entity_id],
            )?;
        } else {
            transaction.execute(
                "UPDATE automation_rules SET project_id = ?1 WHERE id = ?2",
                params![project_id, entity_id],
            )?;
        }
        return Ok(());
    }
    let column = match field {
        "name" => "name",
        "saveHistory" => "save_history",
        "recursive" => "recursive",
        "stageAutoPolish" => "stage_auto_polish",
        "stagePolishPresetId" => "stage_polish_preset_id",
        "stageAutoTranslate" => "stage_auto_translate",
        "stageTranslationLanguage" => "stage_translation_language",
        "exportFormat" => "export_format",
        "exportMode" => "export_mode",
        "exportPrefix" => "export_prefix",
        "createdAt" => "created_at",
        "updatedAt" => "updated_at",
        _ => return unsupported_field(SyncEntityKind::AutomationRule, field),
    };
    update_json_column(
        transaction,
        "automation_rules",
        "id",
        entity_id,
        column,
        value,
    )
}

fn update_json_column(
    transaction: &Transaction<'_>,
    table: &str,
    id_column: &str,
    entity_id: &str,
    column: &str,
    value: &Value,
) -> Result<(), DatabaseError> {
    let sql = format!("UPDATE {table} SET {column} = ?1 WHERE {id_column} = ?2");
    transaction.execute(&sql, params![json_to_sql_value(value)?, entity_id])?;
    Ok(())
}

fn update_json_composite_column(
    transaction: &Transaction<'_>,
    table: &str,
    history_id: &str,
    entity_id: &str,
    column: &str,
    value: &Value,
) -> Result<(), DatabaseError> {
    let sql = format!("UPDATE {table} SET {column} = ?1 WHERE history_id = ?2 AND id = ?3");
    transaction.execute(
        &sql,
        params![json_to_sql_value(value)?, history_id, entity_id],
    )?;
    Ok(())
}

fn json_to_sql_value(value: &Value) -> Result<rusqlite::types::Value, DatabaseError> {
    Ok(match value {
        Value::Null => rusqlite::types::Value::Null,
        Value::Bool(value) => rusqlite::types::Value::Integer(i64::from(*value)),
        Value::Number(value) => {
            if let Some(value) = value.as_i64() {
                rusqlite::types::Value::Integer(value)
            } else if let Some(value) = value.as_u64() {
                rusqlite::types::Value::Integer(i64::try_from(value).map_err(|error| {
                    DatabaseError::Internal(format!("Sync integer value is out of range: {error}"))
                })?)
            } else {
                rusqlite::types::Value::Real(value.as_f64().ok_or_else(|| {
                    DatabaseError::Internal("Sync numeric value is invalid.".to_string())
                })?)
            }
        }
        Value::String(value) => rusqlite::types::Value::Text(value.clone()),
        Value::Array(_) | Value::Object(_) => {
            rusqlite::types::Value::Text(serde_json::to_string(value)?)
        }
    })
}

fn execute_delete(
    transaction: &Transaction<'_>,
    table: &str,
    id_column: &str,
    entity_id: &str,
) -> Result<(), DatabaseError> {
    let sql = format!("DELETE FROM {table} WHERE {id_column} = ?1");
    transaction.execute(&sql, [entity_id])?;
    Ok(())
}

fn require_field(field: &str, expected: &str) -> Result<(), DatabaseError> {
    if field == expected {
        Ok(())
    } else {
        Err(DatabaseError::Internal(format!(
            "Expected sync field {expected}, found {field}."
        )))
    }
}

fn split_entity_id<'a>(
    entity_id: &'a str,
    label: &str,
) -> Result<(&'a str, &'a str), DatabaseError> {
    entity_id
        .split_once("::")
        .ok_or_else(|| DatabaseError::Internal(format!("Sync {label} ID is malformed.")))
}

fn unsupported_field<T>(kind: SyncEntityKind, field: &str) -> Result<T, DatabaseError> {
    Err(DatabaseError::Internal(format!(
        "Unsupported sync field {field} for {kind:?}."
    )))
}

fn entity_kind_json(kind: SyncEntityKind) -> Result<String, DatabaseError> {
    serde_json::to_string(&kind).map_err(DatabaseError::SerializationError)
}

fn parse_preset(value: String) -> Result<SyncPresetV1, rusqlite::Error> {
    serde_json::from_str(&value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}

fn parse_scope_or_preset(
    preset_json: String,
    scope_json: Option<String>,
) -> Result<SyncScopeConfig, DatabaseError> {
    let preset: SyncPresetV1 = serde_json::from_str(&preset_json)?;
    if let Some(raw) = scope_json {
        Ok(serde_json::from_str(&raw)?)
    } else {
        Ok(SyncScopeConfig::from_preset(preset))
    }
}

fn parse_scope_or_preset_sql(
    preset: SyncPresetV1,
    scope_json: Option<String>,
) -> Result<SyncScopeConfig, rusqlite::Error> {
    if let Some(raw) = scope_json {
        serde_json::from_str(&raw).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })
    } else {
        Ok(SyncScopeConfig::from_preset(preset))
    }
}

fn preset_allows(preset: SyncPresetV1, kind: SyncEntityKind) -> bool {
    match kind {
        SyncEntityKind::Project
        | SyncEntityKind::HistoryItem
        | SyncEntityKind::HistoryTranscript
        | SyncEntityKind::TranscriptSegment
        | SyncEntityKind::HistorySummary
        | SyncEntityKind::TranscriptSnapshot => true,
        SyncEntityKind::Setting
        | SyncEntityKind::SummaryTemplate
        | SyncEntityKind::PolishPreset
        | SyncEntityKind::VocabularySet
        | SyncEntityKind::VocabularyRule
        | SyncEntityKind::SpeakerProfile => preset != SyncPresetV1::Content,
        SyncEntityKind::AutomationProfile
        | SyncEntityKind::AutomationRule
        | SyncEntityKind::CredentialProfile => preset == SyncPresetV1::Full,
    }
}

fn i64_to_u64(value: i64, label: &str) -> Result<u64, rusqlite::Error> {
    u64::try_from(value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Integer,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Invalid {label}: {error}"),
            )),
        )
    })
}

fn u64_to_i64(value: u64, label: &str) -> Result<i64, DatabaseError> {
    i64::try_from(value)
        .map_err(|error| DatabaseError::Internal(format!("Invalid {label}: {error}")))
}

fn usize_to_i64(value: usize, label: &str) -> Result<i64, DatabaseError> {
    i64::try_from(value)
        .map_err(|error| DatabaseError::Internal(format!("Invalid {label}: {error}")))
}

fn sync_database_error(error: DatabaseError) -> SyncError {
    SyncError::LocalRepository(error.to_string())
}

fn sync_serialization_error(error: serde_json::Error) -> SyncError {
    SyncError::LocalRepository(error.to_string())
}

fn reorder_transcript_json_segments(mut segments: Vec<Value>, order_ids: &[String]) -> Vec<Value> {
    let mut by_id: BTreeMap<String, Value> = segments
        .drain(..)
        .filter_map(|seg| {
            let id = seg.get("id").and_then(Value::as_str)?.to_string();
            Some((id, seg))
        })
        .collect();
    let mut ordered = Vec::with_capacity(order_ids.len().max(by_id.len()));
    for id in order_ids {
        if let Some(seg) = by_id.remove(id) {
            ordered.push(seg);
        }
    }
    ordered.extend(by_id.into_values());
    ordered
}

fn apply_segment_field_to_json(seg: &mut Value, field: &str, value: &Value) {
    let Some(map) = seg.as_object_mut() else {
        return;
    };
    match field {
        "text" => {
            map.insert("text".to_string(), value.clone());
        }
        "translation" => {
            if value.is_null() {
                map.remove("translation");
            } else {
                map.insert("translation".to_string(), value.clone());
            }
        }
        "speaker" => {
            if value.is_null() {
                map.remove("speaker");
            } else {
                map.insert("speaker".to_string(), value.clone());
            }
        }
        "speakerAttribution" => {
            if value.is_null() {
                map.remove("speakerAttribution");
            } else {
                map.insert("speakerAttribution".to_string(), value.clone());
            }
        }
        "timing" => {
            if let Some(timing_obj) = value.as_object() {
                for key in [
                    "start",
                    "end",
                    "isFinal",
                    "timing",
                    "tokens",
                    "timestamps",
                    "durations",
                ] {
                    if let Some(val) = timing_obj.get(key) {
                        map.insert(key.to_string(), val.clone());
                    } else {
                        map.remove(key);
                    }
                }
            }
        }
        _ => {}
    }
}

fn apply_transcript_segment_field(
    transaction: &Transaction<'_>,
    entity_id: &str,
    field: &str,
    value: &Value,
) -> Result<bool, DatabaseError> {
    let (history_id, segment_id) = split_entity_id(entity_id, "transcript segment")?;
    if !parent_history_item_exists(transaction, history_id)? {
        return Ok(false);
    }
    let raw_segments: String = transaction
        .query_row(
            "SELECT segments FROM history_transcripts WHERE history_id = ?1",
            [history_id],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or_else(|| "[]".to_string());
    let mut segments: Vec<Value> = serde_json::from_str(&raw_segments).unwrap_or_default();
    if let Some(existing) = segments
        .iter_mut()
        .find(|seg| seg.get("id").and_then(Value::as_str) == Some(segment_id))
    {
        apply_segment_field_to_json(existing, field, value);
    } else {
        let mut created = serde_json::json!({
            "id": segment_id,
            "text": "",
            "start": 0.0,
            "end": 0.0,
            "isFinal": true,
        });
        apply_segment_field_to_json(&mut created, field, value);
        segments.push(created);
    }

    segments = order_by_stored_version(transaction, history_id, segments)?;
    write_transcript(transaction, history_id, &serde_json::to_string(&segments)?)?;
    if let Ok(normalized) = normalize_history_transcript_segments(Value::Array(segments)) {
        write_search_content(transaction, history_id, &normalized.search_content)?;
    }
    Ok(true)
}

fn order_by_stored_version(
    transaction: &Transaction<'_>,
    history_id: &str,
    mut segments: Vec<Value>,
) -> Result<Vec<Value>, DatabaseError> {
    if let Some(order_op) = load_entity_version(
        transaction,
        &entity_kind_json(SyncEntityKind::HistoryTranscript)?,
        history_id,
        "segmentOrder",
    )? && let SyncOperationKind::SetField {
        value: order_val, ..
    } = order_op.kind
        && let Some(order_arr) = order_val.as_array()
    {
        let order_ids: Vec<String> = order_arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        segments = reorder_transcript_json_segments(segments, &order_ids);
    }

    Ok(segments)
}

fn write_transcript(
    transaction: &Transaction<'_>,
    history_id: &str,
    encoded: &str,
) -> Result<(), DatabaseError> {
    transaction.execute(
        "INSERT INTO history_transcripts (history_id, segments) VALUES (?1, ?2)
         ON CONFLICT(history_id) DO UPDATE SET segments = excluded.segments",
        params![history_id, encoded],
    )?;
    Ok(())
}

fn write_search_content(
    transaction: &Transaction<'_>,
    history_id: &str,
    text: &str,
) -> Result<(), DatabaseError> {
    transaction.execute(
        "UPDATE history_items SET search_content = ?1 WHERE id = ?2 AND search_content != ?1",
        params![text, history_id],
    )?;
    Ok(())
}

fn segment_timing_sync_value(segment: &TranscriptSegment) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("start".to_string(), serde_json::json!(segment.start));
    map.insert("end".to_string(), serde_json::json!(segment.end));
    map.insert("isFinal".to_string(), serde_json::json!(segment.is_final));
    if let Some(timing) = &segment.timing
        && let Ok(val) = serde_json::to_value(timing)
    {
        map.insert("timing".to_string(), val);
    }
    if let Some(tokens) = &segment.tokens {
        map.insert("tokens".to_string(), serde_json::json!(tokens));
    }
    if let Some(timestamps) = &segment.timestamps {
        map.insert("timestamps".to_string(), serde_json::json!(timestamps));
    }
    if let Some(durations) = &segment.durations {
        map.insert("durations".to_string(), serde_json::json!(durations));
    }
    Value::Object(map)
}

/// Check inside the write transaction, before constructing any per-segment
/// values. Pausing transport does not disable local change capture.
pub(crate) fn history_sync_enabled(tx: &Transaction<'_>) -> Result<bool, DatabaseError> {
    let state = tx
        .prepare_cached("SELECT preset, scope_json FROM sync_state WHERE id = 1")?
        .query_row([], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    let Some((preset, scope)) = state else {
        return Ok(false);
    };
    Ok(parse_scope_or_preset(preset, scope)?.projects_and_history)
}

pub(crate) fn record_transcript_segments_sync_in_transaction(
    transaction: &Transaction<'_>,
    history_id: &str,
    segments: &[TranscriptSegment],
    now_ms: u64,
    prev_scope: Option<&SyncScopeConfig>,
) -> Result<(), DatabaseError> {
    if !history_sync_enabled(transaction)? {
        return Ok(());
    }
    let order_ids: Vec<_> = segments.iter().map(|seg| seg.id.as_str()).collect();
    if let Some(prev) = prev_scope {
        record_local_field_change_if_absent_for_scope_expand(
            transaction,
            SyncEntityKind::HistoryTranscript,
            history_id,
            "segmentOrder",
            serde_json::json!(order_ids),
            now_ms,
            prev,
        )?;
    } else {
        record_local_field_change_if_changed_in_transaction(
            transaction,
            SyncEntityKind::HistoryTranscript,
            history_id,
            "segmentOrder",
            serde_json::json!(order_ids),
            now_ms,
        )?;
    }

    if prev_scope.is_none() {
        let active_ids: BTreeSet<&str> = segments.iter().map(|seg| seg.id.as_str()).collect();
        for existing_id in live_segment_entity_ids(transaction, history_id)? {
            let segment_id = &existing_id[history_id.len() + "::".len()..];
            if !active_ids.contains(segment_id) {
                record_local_delete_in_transaction(
                    transaction,
                    SyncEntityKind::TranscriptSegment,
                    &existing_id,
                    now_ms,
                )?;
            }
        }
    }

    // Read the five fields and tombstone with one primary-key lookup per
    // segment. Finish the cursor before changing the same table, and read each
    // segment afresh so repeated IDs see the preceding edit in this transaction.
    let kind = SyncEntityKind::TranscriptSegment;
    let kind_json = entity_kind_json(kind)?;
    let mut lookup = transaction.prepare_cached(
        "SELECT field_name, operation_json, applied_to_domain FROM sync_entity_versions
         WHERE entity_kind = ?1 AND entity_id = ?2",
    )?;
    // Load lazily: most edits only change one segment, or none at all.
    let mut changes = None;
    for segment in segments {
        let entity_id = format!("{history_id}::{}", segment.id);
        let fields = [
            ("text", serde_json::json!(segment.text)),
            ("translation", serde_json::to_value(&segment.translation)?),
            ("speaker", serde_json::to_value(&segment.speaker)?),
            (
                "speakerAttribution",
                serde_json::to_value(&segment.speaker_attribution)?,
            ),
            ("timing", segment_timing_sync_value(segment)),
        ];
        // Missing nullable fields are not changes. Previously populated ones
        // must still publish explicit nulls when the user clears them.
        let mut changed = fields.each_ref().map(|(_, value)| !value.is_null());
        let mut deleted = false;
        {
            let mut rows = lookup.query(params![kind_json, entity_id])?;
            while let Some(row) = rows.next()? {
                let field = row.get::<_, String>(0)?;
                if field == DELETE_FIELD {
                    let _: SyncOperation = serde_json::from_str(&row.get::<_, String>(1)?)?;
                    deleted = true;
                    continue;
                }
                let Some(index) = fields.iter().position(|(name, _)| *name == field) else {
                    continue;
                };
                let existing: SyncOperation = serde_json::from_str(&row.get::<_, String>(1)?)?;
                let pending = prev_scope.is_some() && row.get::<_, i64>(2)? == 0;
                let same = matches!(existing.kind,
                    SyncOperationKind::SetField { field: name, value }
                    if name == field && value == fields[index].1);
                changed[index] = !pending && !same;
            }
        }
        // Scope expansion must not resurrect a remotely deleted segment. On
        // an ordinary edit, writing text first clears the tombstone.
        if deleted {
            if prev_scope.is_some() {
                continue;
            }
            changed[0] = true;
        }
        for ((field, value), publish) in fields.into_iter().zip(changed) {
            if !publish {
                continue;
            }
            let writer = match &mut changes {
                Some(writer) => writer,
                None => {
                    let Some(writer) = LocalChanges::load(transaction)? else {
                        return Ok(());
                    };
                    changes.insert(writer)
                }
            };
            writer.record(
                SyncEntityKey {
                    kind,
                    id: entity_id.clone(),
                },
                SyncOperationKind::SetField {
                    field: field.to_owned(),
                    value,
                },
                now_ms,
                prev_scope,
                false,
            )?;
        }
    }
    Ok(())
}

pub(crate) fn record_transcript_segments_delete_in_transaction(
    transaction: &Transaction<'_>,
    history_id: &str,
    now_ms: u64,
) -> Result<(), DatabaseError> {
    if !history_sync_enabled(transaction)? {
        return Ok(());
    }
    for entity_id in live_segment_entity_ids(transaction, history_id)? {
        record_local_delete_in_transaction(
            transaction,
            SyncEntityKind::TranscriptSegment,
            &entity_id,
            now_ms,
        )?;
    }
    Ok(())
}

// The composite primary key is BINARY. The byte after ':' is ';', so this
// half-open range matches the exact "parent_id::" prefix, including literal
// '%' and '_' and case. LIKE both scans other histories and folds ASCII case.
fn child_key_bounds(parent_id: &str) -> (String, String) {
    (format!("{parent_id}::"), format!("{parent_id}:;"))
}

const LIVE_SEGMENT_IDS: &str = "SELECT DISTINCT entity_id FROM sync_entity_versions
    WHERE entity_kind = ?1 AND entity_id >= ?2 AND entity_id < ?3 AND field_name != ?4";

fn live_segment_entity_ids(
    transaction: &Transaction<'_>,
    history_id: &str,
) -> Result<Vec<String>, DatabaseError> {
    let (start, end) = child_key_bounds(history_id);
    let mut stmt = transaction.prepare_cached(LIVE_SEGMENT_IDS)?;
    let rows = stmt.query_map(
        params![
            entity_kind_json(SyncEntityKind::TranscriptSegment)?,
            start,
            end,
            DELETE_FIELD
        ],
        |row| row.get(0),
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_tick_local_edits_follow_insertion_order_in_the_outbox() {
        let db = Database::open_in_memory().unwrap();
        db.with_rw_transaction(|tx| {
            tx.execute(
                "INSERT INTO sync_state (id, vault_id, device_id, preset) VALUES (1, 'v', 'd', ?1)",
                [serde_json::to_string(&SyncPresetV1::Content)?],
            )?;
            let ids = ["z", "a", "f", "b", "c"];
            for id in ids {
                record_local_field_change_in_transaction(
                    tx,
                    SyncEntityKind::HistoryItem,
                    id,
                    "title",
                    Value::from(id),
                    42,
                )?;
            }
            let mut statement =
                tx.prepare("SELECT entity_id FROM sync_outbox ORDER BY created_at, operation_id")?;
            let queued = statement
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            assert_eq!(queued, ids);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn local_segment_batch_observes_cursors_and_advances_only_persisted_clocks() {
        let db = Database::open_in_memory().unwrap();
        db.with_rw_transaction(|tx| {
            tx.execute("INSERT INTO sync_state (id, vault_id, device_id, preset, next_sequence, hlc_physical, hlc_logical) VALUES (1, 'v', 'd', ?1, 7, 40, 5)",
                [serde_json::to_string(&SyncPresetV1::Content)?])?;
            tx.execute("INSERT INTO sync_device_cursors (device_id, sequence, cipher_hash) VALUES ('peer', 3, 'hash')", [])?;
            let segments: Vec<TranscriptSegment> = serde_json::from_value(serde_json::json!([
                {"id":"a", "text":"one", "start":0, "end":1, "isFinal":true},
                {"id":"b", "text":"two", "start":1, "end":2, "isFinal":true}
            ]))?;
            record_transcript_segments_sync_in_transaction(tx, "h", &segments, 30, None)?;
            record_transcript_segments_sync_in_transaction(tx, "h", &segments, 30, None)?;
            let mut stmt = tx.prepare("SELECT operation_json FROM sync_outbox ORDER BY created_at, operation_id")?;
            let mut rows = stmt.query([])?;
            for logical in 6..=10 {
                let op: SyncOperation = serde_json::from_str(row_text(rows.next()?.unwrap(), 0)?)?;
                assert_eq!(op.source_sequence, 7);
                assert_eq!(op.causal_context.observed_sequences["peer"], 3);
                assert_eq!(op.version.clock, HybridLogicalClock { physical_ms: 40, logical });
            }
            assert!(rows.next()?.is_none());
            let logical: i64 = tx.query_row("SELECT hlc_logical FROM sync_state", [], |row| row.get(0))?;
            assert_eq!(logical, 10);
            Ok(())
        }).unwrap();
    }

    #[test]
    fn segment_diff_preserves_clears_tombstones_and_pending_scope_fields() {
        let db = Database::open_in_memory().unwrap();
        db.with_rw_transaction(|tx| {
            tx.execute("INSERT INTO sync_state (id, vault_id, device_id, preset) VALUES (1, 'v', 'd', ?1)",
                [serde_json::to_string(&SyncPresetV1::Content)?])?;
            let mut segment: TranscriptSegment = serde_json::from_value(serde_json::json!({
                "id":"s", "text":"first", "start":0, "end":1, "isFinal":true, "translation":"old"
            }))?;
            let kind = entity_kind_json(SyncEntityKind::TranscriptSegment)?;
            let write = |segment: &TranscriptSegment, prev: Option<&SyncScopeConfig>| {
                record_transcript_segments_sync_in_transaction(tx, "h", std::slice::from_ref(segment), 10, prev)
            };
            let get = |field| load_entity_version(tx, &kind, "h::s", field);
            write(&segment, None)?;
            let text = get("text")?.unwrap();
            let timing = get("timing")?.unwrap();
            segment.translation = None;
            write(&segment, None)?;
            assert_eq!(get("text")?.unwrap(), text);
            assert_eq!(get("timing")?.unwrap(), timing);
            assert!(matches!(get("translation")?.unwrap().kind, SyncOperationKind::SetField { value:Value::Null, .. }));
            assert!(get("speaker")?.is_none());
            tx.execute("UPDATE sync_entity_versions SET applied_to_domain=0 WHERE entity_id='h::s' AND field_name='text'", [])?;
            let prev = SyncScopeConfig { projects_and_history:false, ..Default::default() };
            segment.text = "local".into();
            write(&segment, Some(&prev))?;
            assert_eq!(get("text")?.unwrap(), text);
            record_transcript_segments_delete_in_transaction(tx, "h", 20)?;
            write(&segment, Some(&prev))?;
            assert!(get(DELETE_FIELD)?.is_some());
            assert!(get("text")?.is_none());
            write(&segment, None)?;
            assert!(get(DELETE_FIELD)?.is_none());
            assert!(get("translation")?.is_none());
            assert!(matches!(get("text")?.unwrap().kind, SyncOperationKind::SetField {value,..} if value=="local"));
            Ok(())
        }).unwrap();
    }

    #[test]
    fn segment_version_lookup_is_literal_and_uses_both_index_bounds() {
        let db = Database::open_in_memory().unwrap();
        db.with_rw_transaction(|tx| {
            let kind = entity_kind_json(SyncEntityKind::TranscriptSegment)?;
            let insert = "INSERT INTO sync_entity_versions
                (entity_kind,entity_id,field_name,operation_json) VALUES (?1,?2,?3,'{}')";
            for id in [
                "Doc_%::a",
                "Doc_%::b::c",
                "doc_%::a",
                "DocXY::a",
                "Doc_%x::a",
                "Doc_%:;a",
                "Doc_%::語",
            ] {
                for field in ["text", "timing"] {
                    tx.execute(insert, params![kind, id, field])?;
                }
            }
            tx.execute(insert, params![kind, "Doc_%::deleted", DELETE_FIELD])?;
            let mut ids = live_segment_entity_ids(tx, "Doc_%")?;
            ids.sort();
            assert_eq!(ids, ["Doc_%::a", "Doc_%::b::c", "Doc_%::語"]);
            let plan = tx.query_row(
                &format!("EXPLAIN QUERY PLAN {LIVE_SEGMENT_IDS}"),
                params![kind, "Doc_%::", "Doc_%:;", DELETE_FIELD],
                |row| row.get::<_, String>(3),
            )?;
            assert!(
                plan.contains("entity_id>?") && plan.contains("entity_id<?"),
                "{plan}"
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn apply_domain_delete_project_clears_matching_llm_usage_project_id() {
        let db = Database::open_in_memory().unwrap();
        db.with_rw_transaction(|tx| {
            tx.execute(
                "INSERT INTO projects (id, name, created_at, updated_at) VALUES ('proj-rm', 'Remove', 0, 0), ('proj-keep', 'Keep', 0, 0)",
                [],
            )?;
            tx.execute(
                "INSERT INTO analytics.llm_usage (occurred_at, provider, category, prompt_tokens, completion_tokens, total_tokens, project_id)
                 VALUES
                   ('2026-07-01T00:00:00Z', 'open_ai', 'summary', 10, 5, 15, 'proj-rm'),
                   ('2026-07-02T00:00:00Z', 'open_ai', 'summary', 10, 5, 15, 'proj-keep')",
                [],
            )?;
            apply_domain_delete(tx, SyncEntityKind::Project, "proj-rm")?;
            let ids: Vec<Option<String>> = {
                let mut stmt = tx.prepare(
                    "SELECT project_id FROM analytics.llm_usage ORDER BY occurred_at",
                )?;
                let rows = stmt.query_map([], |row| row.get(0))?;
                rows.collect::<Result<Vec<_>, _>>()?
            };
            assert_eq!(ids, vec![None, Some("proj-keep".to_string())]);
            Ok(())
        })
        .unwrap();
    }
}
