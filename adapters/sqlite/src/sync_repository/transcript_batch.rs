//! Buffer only winning segment edits, not whole documents. Version comparison,
//! tombstones and conflict capture still happen in wire order. A checkpoint can
//! touch many histories; materialize only one document at a time.
use super::{
    DatabaseError, SyncEntityKind, SyncOperation, SyncOperationKind, apply_domain_delete,
    apply_domain_operation, apply_segment_field_to_json, apply_transcript_segment_field,
    normalize_history_transcript_segments, order_by_stored_version, parent_history_item_exists,
    split_entity_id, write_search_content, write_transcript,
};
use rusqlite::{OptionalExtension, Transaction};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

type Edit<'a> = (String, Cow<'a, SyncOperationKind>);

#[derive(Default)]
pub(super) struct TranscriptBatch<'a> {
    edits: BTreeMap<String, Vec<Edit<'a>>>,
}

impl<'a> TranscriptBatch<'a> {
    pub(super) fn apply(
        &mut self,
        tx: &Transaction<'_>,
        op: &'a SyncOperation,
    ) -> Result<bool, DatabaseError> {
        self.queue(tx, op, || Cow::Borrowed(&op.kind))
    }

    // Rows materialized from SQLite don't live for the entire batch.
    pub(super) fn apply_owned(
        &mut self,
        tx: &Transaction<'_>,
        op: &SyncOperation,
    ) -> Result<bool, DatabaseError> {
        self.queue(tx, op, || Cow::Owned(op.kind.clone()))
    }

    fn queue(
        &mut self,
        tx: &Transaction<'_>,
        op: &SyncOperation,
        kind: impl FnOnce() -> Cow<'a, SyncOperationKind>,
    ) -> Result<bool, DatabaseError> {
        if op.entity.kind != SyncEntityKind::TranscriptSegment {
            // Parent changes, whole documents and order changes are barriers.
            self.flush(tx)?;
            return apply_domain_operation(tx, op);
        }
        let (history, segment) = split_entity_id(&op.entity.id, "transcript segment")?;
        if !self.edits.contains_key(history) && !parent_history_item_exists(tx, history)? {
            // Sets stay pending until the parent arrives. Deletes were always
            // acknowledged even when there was no document to remove them from.
            return Ok(matches!(op.kind, SyncOperationKind::DeleteEntity));
        }
        self.edits
            .entry(history.to_owned())
            .or_default()
            .push((segment.to_owned(), kind()));
        Ok(true)
    }

    pub(super) fn flush(&mut self, tx: &Transaction<'_>) -> Result<(), DatabaseError> {
        for (history, edits) in std::mem::take(&mut self.edits) {
            if edits.len() > 1 && try_apply_document(tx, &history, &edits)? {
                continue;
            }
            // Legacy duplicate/missing IDs and invalid fields have observable
            // per-edit behavior (including the last valid search text).
            for (segment, kind) in edits {
                let id = format!("{history}::{segment}");
                match kind.as_ref() {
                    SyncOperationKind::DeleteEntity => {
                        apply_domain_delete(tx, SyncEntityKind::TranscriptSegment, &id)?
                    }
                    SyncOperationKind::SetField { field, value } => {
                        apply_transcript_segment_field(tx, &id, field, value)?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn try_apply_document(
    tx: &Transaction<'_>,
    history: &str,
    edits: &[Edit<'_>],
) -> Result<bool, DatabaseError> {
    let raw = tx
        .query_row(
            "SELECT segments FROM history_transcripts WHERE history_id = ?1",
            [history],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    let mut segments: Vec<Value> =
        serde_json::from_str(raw.as_deref().unwrap_or("[]")).unwrap_or_default();
    let mut indices = HashMap::with_capacity(segments.len());
    for (index, segment) in segments.iter().enumerate() {
        let Some(id) = segment.get("id").and_then(Value::as_str) else {
            return Ok(false);
        };
        if indices.insert(id.to_owned(), index).is_some() {
            return Ok(false);
        }
    }
    let mut updated = false;
    let mut removed = false;
    for (id, kind) in edits {
        match kind.as_ref() {
            SyncOperationKind::DeleteEntity => {
                if let Some(index) = indices.remove(id) {
                    // Keep indices stable. A subsequent resurrection appends a fresh row.
                    segments[index] = Value::Null;
                    removed = true;
                }
            }
            SyncOperationKind::SetField { field, value } => {
                let index = *indices.entry(id.clone()).or_insert_with(|| {
                    segments.push(serde_json::json!({"id": id, "text":"", "start":0.0, "end":0.0, "isFinal":true}));
                    segments.len()-1
                });
                apply_segment_field_to_json(&mut segments[index], field, value);
                updated = true;
            }
        }
    }
    if !updated && !removed {
        return Ok(true);
    }
    if removed {
        segments.retain(|segment| !segment.is_null());
    }
    if updated {
        segments = order_by_stored_version(tx, history, segments)?;
    }
    let encoded = serde_json::to_string(&segments)?;
    let Ok(normalized) = normalize_history_transcript_segments(Value::Array(segments)) else {
        return Ok(false);
    };
    write_transcript(tx, history, &encoded)?;
    write_search_content(tx, history, &normalized.search_content)?;
    Ok(true)
}
