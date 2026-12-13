//! Shared transaction semantics for small wire segments and large paged checkpoints.
//! A decoding page owns its operations; all pages share one rollback boundary.
use super::{
    Database, DatabaseError, DictionaryReconcileTracker, TranscriptBatch,
    apply_merged_remote_operation, entity_kind_json, i64_to_u64, operation_allowed_for_scope,
    operation_allowed_incoming, operation_field, parse_preset, parse_scope_or_preset,
    preset_allows, reconcile_dictionary_after_remote_apply, sync_database_error, u64_to_i64,
    validate_operation,
};
use rusqlite::{OptionalExtension, Transaction, params};
use sona_core::sync::{
    HybridLogicalClock, MAX_HLC_FUTURE_DRIFT_MS, SyncDeviceCursor, SyncEntityKind, SyncError,
    SyncOperation, SyncOperationKind, SyncPresetV1, SyncRemoteApplyResult, SyncRemoteSegment,
    SyncScopeConfig,
};

pub(super) fn apply_checkpoint(
    db: &Database,
    scope: &SyncScopeConfig,
    device_id: &str,
    cursor: &SyncDeviceCursor,
    pages: &mut dyn Iterator<Item = Result<Vec<SyncOperation>, SyncError>>,
    now_ms: u64,
) -> Result<SyncRemoteApplyResult, SyncError> {
    let mut page_error = None;
    db.with_rw_transaction(|tx| {
        let Some(mut replay) = RemoteReplay::begin(tx, Some(scope), device_id, cursor.sequence)?
        else {
            return Ok(SyncRemoteApplyResult::default());
        };
        let mut tracker = DictionaryReconcileTracker::default();
        for page in pages {
            let operations = page.map_err(|err| {
                // Roll back the transaction without losing the runtime error category.
                page_error = Some(err);
                DatabaseError::Internal("Checkpoint decoding failed".into())
            })?;
            let mut transcripts = TranscriptBatch::default();
            replay.apply(tx, &operations, &mut tracker, &mut transcripts)?;
            transcripts.flush(tx)?;
        }
        let result = replay.finish(tx, now_ms, device_id, cursor.sequence, &cursor.cipher_hash)?;
        reconcile_dictionary_after_remote_apply(tx, &tracker, now_ms, false)?;
        Ok(result)
    })
    .map_err(|err| page_error.unwrap_or_else(|| sync_database_error(err)))
}

pub(super) fn apply_remote_segments_in_transaction(
    transaction: &Transaction<'_>,
    explicit_scope: Option<&SyncScopeConfig>,
    segments: &[SyncRemoteSegment],
    now_ms: u64,
) -> Result<SyncRemoteApplyResult, DatabaseError> {
    // Cursors and clocks advance per segment, but document writes only need to
    // precede dependent operations or the end of this atomic transaction.
    let mut tracker = DictionaryReconcileTracker::default();
    let mut transcripts = TranscriptBatch::default();
    let mut total = SyncRemoteApplyResult::default();
    for segment in segments {
        let applied = apply_remote_segment_in_transaction(
            transaction,
            explicit_scope,
            segment,
            now_ms,
            &mut tracker,
            &mut transcripts,
        )?;
        total.applied_operation_count += applied.applied_operation_count;
        total.conflict_count += applied.conflict_count;
    }
    transcripts.flush(transaction)?;
    reconcile_dictionary_after_remote_apply(transaction, &tracker, now_ms, false)?;
    Ok(total)
}

fn apply_remote_segment_in_transaction<'a>(
    transaction: &Transaction<'_>,
    explicit_scope: Option<&SyncScopeConfig>,
    segment: &'a SyncRemoteSegment,
    local_now_ms: u64,
    tracker: &mut DictionaryReconcileTracker,
    transcripts: &mut TranscriptBatch<'a>,
) -> Result<SyncRemoteApplyResult, DatabaseError> {
    let Some(mut replay) = RemoteReplay::begin(
        transaction,
        explicit_scope,
        &segment.device_id,
        segment.sequence,
    )?
    else {
        return Ok(SyncRemoteApplyResult::default());
    };
    let mut operations = segment.operations.iter().collect::<Vec<_>>();
    operations.sort_by_key(|op| op.entity.replay_rank());
    replay.apply(transaction, operations, tracker, transcripts)?;
    replay.finish(
        transaction,
        local_now_ms,
        &segment.device_id,
        segment.sequence,
        &segment.cipher_hash,
    )
}

/// The unit of causality is the remote sequence, never the decoding page.
struct RemoteReplay {
    preset: SyncPresetV1,
    scope: SyncScopeConfig,
    explicit_scope: bool,
    latest: Option<HybridLogicalClock>,
    result: SyncRemoteApplyResult,
}

impl RemoteReplay {
    fn begin(
        transaction: &Transaction<'_>,
        explicit_scope: Option<&SyncScopeConfig>,
        device_id: &str,
        sequence: u64,
    ) -> Result<Option<Self>, DatabaseError> {
        let (preset_str, scope_json): (String, Option<String>) = transaction.query_row(
            "SELECT preset, scope_json FROM sync_state WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let configured_preset = parse_preset(preset_str.clone())?;
        let configured_scope = match explicit_scope {
            Some(scope) => *scope,
            None => parse_scope_or_preset(preset_str, scope_json)?,
        };
        let existing_cursor = transaction
            .query_row(
                "SELECT sequence FROM sync_device_cursors WHERE device_id = ?1",
                [device_id],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        if existing_cursor
            .map(|sequence| i64_to_u64(sequence, "remote cursor sequence"))
            .transpose()?
            .is_some_and(|previous| previous >= sequence)
        {
            return Ok(None);
        }

        Ok(Some(Self {
            preset: configured_preset,
            scope: configured_scope,
            explicit_scope: explicit_scope.is_some(),
            latest: None,
            result: SyncRemoteApplyResult::default(),
        }))
    }

    fn apply<'a>(
        &mut self,
        transaction: &Transaction<'_>,
        operations: impl IntoIterator<Item = &'a SyncOperation>,
        tracker: &mut DictionaryReconcileTracker,
        transcripts: &mut TranscriptBatch<'a>,
    ) -> Result<(), DatabaseError> {
        for operation in operations {
            // Include skipped/unknown fields, and observe the maximum exactly once
            // per remote sequence, regardless of local page boundaries.
            self.latest = self.latest.max(Some(operation.version.clock));
            if operation.entity.kind != SyncEntityKind::TranscriptSegment {
                // Even an excluded order change can mutate the stored order version.
                transcripts.flush(transaction)?;
            }
            if operation.source_sequence == 0 {
                return Err(DatabaseError::Internal(
                    "Invalid sync operation: remote source sequence must be positive.".to_string(),
                ));
            }
            validate_operation(operation)
                .map_err(|error| DatabaseError::Internal(error.to_string()))?;

            let is_banned_local_field = matches!(
                (operation.entity.kind, operation.kind.field()),
                (SyncEntityKind::HistoryItem, Some("audioPath"))
                    | (SyncEntityKind::AutomationRule, Some("watchDirectory"))
            );
            if is_banned_local_field {
                return Err(DatabaseError::Internal(format!(
                    "Sync operation targets a forbidden local-only field: {:?} {}.",
                    operation.entity.kind,
                    operation_field(&operation.kind),
                )));
            }

            if !self.explicit_scope
                && !operation_allowed_incoming(self.preset, operation)
                && !(operation.entity.kind == SyncEntityKind::CredentialProfile
                    && operation.kind.field() == Some("envelope"))
                && !matches!(operation.kind, SyncOperationKind::DeleteEntity)
            {
                return Err(DatabaseError::Internal(format!(
                    "Sync operation targets an excluded or unsupported field: {:?} {}.",
                    operation.entity.kind,
                    operation_field(&operation.kind),
                )));
            }

            let supported_known_field = operation_allowed_incoming(SyncPresetV1::Full, operation)
                || (operation.entity.kind == SyncEntityKind::CredentialProfile
                    && operation.kind.field() == Some("envelope"));
            if !supported_known_field && !matches!(operation.kind, SyncOperationKind::DeleteEntity)
            {
                // Protocol v3 forward compatibility: skip unknown fields without blocking cursor.
                log::debug!(
                    "[Sync] Skipping unknown remote sync field {:?} {}",
                    operation.entity.kind,
                    operation_field(&operation.kind)
                );
                continue;
            }

            let apply_to_domain = if self.explicit_scope {
                operation_allowed_for_scope(&self.scope, operation)
            } else {
                operation_allowed_incoming(self.preset, operation)
                    || (matches!(operation.kind, SyncOperationKind::DeleteEntity)
                        && preset_allows(self.preset, operation.entity.kind))
            };

            let entity_kind = entity_kind_json(operation.entity.kind)?;
            let domain_changed = apply_merged_remote_operation(
                transaction,
                operation,
                &entity_kind,
                apply_to_domain,
                &mut self.result,
                transcripts,
            )?;
            if domain_changed {
                self.result.applied_operation_count += 1;
                tracker.record(operation);
            }
        }
        Ok(())
    }

    fn finish(
        self,
        transaction: &Transaction<'_>,
        local_now_ms: u64,
        device_id: &str,
        sequence: u64,
        cipher_hash: &str,
    ) -> Result<SyncRemoteApplyResult, DatabaseError> {
        if let Some(latest) = self.latest {
            observe_remote_clock(transaction, latest, local_now_ms)?;
        }
        transaction.execute(
            "INSERT INTO sync_device_cursors (device_id, sequence, cipher_hash)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(device_id) DO UPDATE SET
                sequence = excluded.sequence,
                cipher_hash = excluded.cipher_hash",
            params![
                device_id,
                u64_to_i64(sequence, "remote segment sequence")?,
                cipher_hash,
            ],
        )?;
        Ok(self.result)
    }
}

fn observe_remote_clock(
    transaction: &Transaction<'_>,
    remote_clock: HybridLogicalClock,
    local_now_ms: u64,
) -> Result<(), DatabaseError> {
    let (physical_ms, logical) = transaction.query_row(
        "SELECT hlc_physical, hlc_logical FROM sync_state WHERE id = 1",
        [],
        |row| {
            Ok((
                i64_to_u64(row.get(0)?, "HLC physical time")?,
                u32::try_from(row.get::<_, i64>(1)?).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        1,
                        rusqlite::types::Type::Integer,
                        Box::new(error),
                    )
                })?,
            ))
        },
    )?;
    let (observed, clamped) = HybridLogicalClock {
        physical_ms,
        logical,
    }
    .observe_bounded(remote_clock, local_now_ms, MAX_HLC_FUTURE_DRIFT_MS);
    if clamped {
        log::warn!(
            "[Sync] Clamped remote HLC future drift (remote_ms={}, local_now_ms={}, clamped_ms={})",
            remote_clock.physical_ms,
            local_now_ms,
            observed.physical_ms
        );
    }
    transaction.execute(
        "UPDATE sync_state SET hlc_physical = ?1, hlc_logical = ?2 WHERE id = 1",
        params![
            u64_to_i64(observed.physical_ms, "HLC physical time")?,
            i64::from(observed.logical),
        ],
    )?;
    Ok(())
}
