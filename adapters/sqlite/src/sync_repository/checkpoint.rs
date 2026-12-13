//! Sort compact version keys, not decoded history documents. Row IDs are only
//! valid within this read snapshot; never persist them or return them to callers.
use super::{
    DatabaseError, SyncError, SyncOperation, Transaction, entity_dependency_rank,
    entity_field_allowed_for_scope, operation_allowed_for_scope, operation_field,
    parse_scope_or_preset, row_text, setting_dependency_rank,
};

pub(super) fn visit_published(
    tx: &Transaction<'_>,
    visit: &mut dyn FnMut(SyncOperation) -> Result<(), SyncError>,
) -> Result<Result<(), SyncError>, DatabaseError> {
    let (preset, scope) = tx.query_row(
        "SELECT preset, scope_json FROM sync_state WHERE id = 1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let scope = parse_scope_or_preset(preset, scope)?;
    let mut keys = Vec::new();
    {
        let mut stmt = tx.prepare_cached(
            "SELECT entity_kind, entity_id, field_name, rowid
             FROM sync_entity_versions WHERE published = 1",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let kind = serde_json::from_str(row_text(row, 0)?)?;
            let id = row_text(row, 1)?;
            let field = row_text(row, 2)?;
            if entity_field_allowed_for_scope(&scope, kind, id, field) {
                keys.push((
                    entity_dependency_rank(kind),
                    setting_dependency_rank(kind, id),
                    kind,
                    id.to_owned(),
                    field.to_owned(),
                    row.get::<_, i64>(3)?,
                ));
            }
        }
    }
    keys.sort_unstable();
    let mut fetch =
        tx.prepare_cached("SELECT operation_json FROM sync_entity_versions WHERE rowid = ?1")?;
    for (_, _, kind, id, field, row_id) in keys {
        let mut rows = fetch.query([row_id])?;
        let row = rows.next()?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        let op: SyncOperation = serde_json::from_str(row_text(row, 0)?)?;
        if !operation_allowed_for_scope(&scope, &op) {
            continue;
        }
        // A mismatched key would invalidate the dependency order above.
        if op.entity.kind != kind || op.entity.id != id || operation_field(&op.kind) != field {
            return Err(DatabaseError::Internal(
                "Checkpoint operation does not match its version key.".into(),
            ));
        }
        if let Err(error) = visit(op) {
            // Preserve protocol/encoding errors across the database callback.
            return Ok(Err(error));
        }
    }
    Ok(Ok(()))
}
