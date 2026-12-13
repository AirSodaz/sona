use rusqlite::OptionalExtension;
use serde_json::Value;
use sona_core::history::{
    BackupDocument, HistoryBackupSnapshot, HistoryItemStatus, TranscriptSnapshotMetadata,
    TranscriptSnapshotReason, TranscriptSnapshotRecord,
};

use crate::DatabaseError;
use crate::history_fs_utils::ensure_json_array_value;

use super::row_map::{decode_stored_segments, map_row_to_item};
use super::sql::history_select_columns;

pub(crate) fn load_history_backup_in_transaction(
    tx: &rusqlite::Transaction<'_>,
) -> Result<HistoryBackupSnapshot, DatabaseError> {
    let columns = history_select_columns(None, &[]);
    let mut stmt = tx.prepare_cached(&format!(
        "SELECT {columns}
         FROM history_items
         WHERE status != 'draft'
         ORDER BY timestamp DESC, id"
    ))?;
    let rows = stmt.query_map([], map_row_to_item)?;
    let mut items = Vec::new();
    for row in rows {
        let mut item = row?;
        item.status = HistoryItemStatus::Complete;
        item.draft_source = None;
        items.push(item);
    }
    drop(stmt);
    // Keep the sort over history metadata small. Look up the large payloads
    // by primary key in item order, without a library-sized SQL IN list or
    // buffering all the intermediate JSON trees and decoded snapshots.
    let mut documents = tx.prepare_cached(
        "SELECT t.segments, s.payload FROM history_transcripts t
         LEFT JOIN history_summaries s ON s.history_id = t.history_id
         WHERE t.history_id = ?1",
    )?;
    let mut snapshots = tx.prepare_cached(
        "SELECT id, reason, created_at, segment_count, segments FROM transcript_snapshots
         WHERE history_id = ?1 ORDER BY created_at DESC, id DESC",
    )?;
    let mut transcript_files = Vec::with_capacity(items.len());
    let mut summary_files = Vec::new();
    let mut snapshot_files = Vec::new();
    for item in &items {
        let (json, summary): (String, Option<String>) = documents
            .query_row([&item.id], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?
            .ok_or_else(|| {
                DatabaseError::NotFoundError(format!(
                    "History item \"{}\" is missing its transcript file.",
                    item.title
                ))
            })?;
        // Keep the item-specific validation error without parsing good rows twice.
        if !json.trim_start().starts_with('[') {
            ensure_json_array_value(
                serde_json::from_str(&json)?,
                &format!("Transcript for history item {}", item.id),
            )
            .map_err(|error| DatabaseError::Internal(error.to_string()))?;
        }
        transcript_files.push((
            format!("{}.json", item.id),
            BackupDocument::encode(&decode_stored_segments(&json)?)?,
        ));
        if let Some(summary) = summary {
            summary_files.push((
                item.id.clone(),
                BackupDocument::encode(&serde_json::from_str::<Value>(&summary)?)?,
            ));
        }
        let mut rows = snapshots.query([&item.id])?;
        let mut metadata = Vec::new();
        let mut files = Vec::new();
        while let Some(row) = rows.next()? {
            let record = snapshot_record(row, &item.id)?;
            files.push((
                format!("versions/{}/{}.json", item.id, record.metadata.id),
                BackupDocument::encode(&record)?,
            ));
            metadata.push(record.metadata);
        }
        if !metadata.is_empty() {
            snapshot_files.push((
                format!("versions/{}/index.json", item.id),
                BackupDocument::encode(&metadata)?,
            ));
            snapshot_files.extend(files);
        }
    }

    Ok(HistoryBackupSnapshot {
        items,
        transcript_files,
        summary_files,
        snapshot_files,
    })
}

fn snapshot_record(
    row: &rusqlite::Row<'_>,
    history_id: &str,
) -> Result<TranscriptSnapshotRecord, DatabaseError> {
    let snapshot_id: String = row.get(0)?;
    let reason: String = row.get(1)?;
    let created_at: i64 = row.get(2)?;
    let segment_count: i64 = row.get(3)?;
    let segments: String = row.get(4)?;
    let reason = match reason.as_str() {
        "polish" => TranscriptSnapshotReason::Polish,
        "translate" => TranscriptSnapshotReason::Translate,
        "retranscribe" => TranscriptSnapshotReason::Retranscribe,
        "restore" => TranscriptSnapshotReason::Restore,
        "manual_edit" => TranscriptSnapshotReason::ManualEdit,
        value => {
            return Err(DatabaseError::Internal(format!(
                "Unknown transcript snapshot reason: {value}"
            )));
        }
    };
    let segments = decode_stored_segments(&segments)?;
    let metadata = TranscriptSnapshotMetadata {
        id: snapshot_id,
        history_id: history_id.to_owned(),
        reason,
        created_at: u64::try_from(created_at).map_err(|_| {
            DatabaseError::Internal("Transcript snapshot timestamp is negative.".to_string())
        })?,
        segment_count: u64::try_from(segment_count).map_err(|_| {
            DatabaseError::Internal("Transcript snapshot segment count is negative.".to_string())
        })?,
    };
    Ok(TranscriptSnapshotRecord { metadata, segments })
}
