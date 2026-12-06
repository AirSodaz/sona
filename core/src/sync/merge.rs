use std::cmp::Ordering;

use super::{
    SyncConflict, SyncConflictKind, SyncError, SyncMergeOutcome, SyncOperation, SyncOperationKind,
};

pub fn merge_operations(
    left: &SyncOperation,
    right: &SyncOperation,
) -> Result<SyncMergeOutcome, SyncError> {
    validate_merge_target(left, right)?;

    if left.observes(right) {
        return Ok(outcome(left.clone(), None));
    }
    if right.observes(left) {
        return Ok(outcome(right.clone(), None));
    }

    if left.kind.has_same_value(&right.kind) {
        return Ok(outcome(deterministic_winner(left, right).clone(), None));
    }

    let conflict_kind = match (&left.kind, &right.kind) {
        (SyncOperationKind::DeleteEntity, SyncOperationKind::SetField { .. })
        | (SyncOperationKind::SetField { .. }, SyncOperationKind::DeleteEntity) => {
            SyncConflictKind::DeleteVsWrite
        }
        _ => SyncConflictKind::ConcurrentWrite,
    };
    let winner = match (&left.kind, &right.kind) {
        (SyncOperationKind::DeleteEntity, SyncOperationKind::SetField { .. }) => left,
        (SyncOperationKind::SetField { .. }, SyncOperationKind::DeleteEntity) => right,
        _ => deterministic_winner(left, right),
    };
    let loser = if std::ptr::eq(winner, left) {
        right
    } else {
        left
    };
    let winner = winner.clone();
    Ok(outcome(
        winner.clone(),
        Some(SyncConflict {
            kind: conflict_kind,
            winner,
            loser: loser.clone(),
            entity_snapshot: Vec::new(),
        }),
    ))
}

fn validate_merge_target(left: &SyncOperation, right: &SyncOperation) -> Result<(), SyncError> {
    if left.entity != right.entity {
        return Err(SyncError::InvalidOperation(
            "Merge candidates must target the same entity.".to_string(),
        ));
    }

    if let (
        SyncOperationKind::SetField {
            field: left_field, ..
        },
        SyncOperationKind::SetField {
            field: right_field, ..
        },
    ) = (&left.kind, &right.kind)
        && left_field != right_field
    {
        return Err(SyncError::InvalidOperation(
            "Merge candidates must target the same entity field.".to_string(),
        ));
    }

    Ok(())
}

fn deterministic_winner<'a>(
    left: &'a SyncOperation,
    right: &'a SyncOperation,
) -> &'a SyncOperation {
    match left.version.cmp(&right.version) {
        Ordering::Less => right,
        Ordering::Equal | Ordering::Greater => left,
    }
}

fn outcome(winner: SyncOperation, conflict: Option<SyncConflict>) -> SyncMergeOutcome {
    SyncMergeOutcome { winner, conflict }
}

pub fn merge_transcript_segment_arrays(
    base: &[serde_json::Value],
    local: &[serde_json::Value],
    remote: &[serde_json::Value],
) -> Option<Vec<serde_json::Value>> {
    use std::collections::{BTreeMap, BTreeSet};

    if local == remote {
        return Some(local.to_vec());
    }

    fn index_by_id(
        segments: &[serde_json::Value],
    ) -> Option<(Vec<String>, BTreeMap<String, &serde_json::Value>)> {
        let mut order = Vec::with_capacity(segments.len());
        let mut map = BTreeMap::new();
        for segment in segments {
            let id = segment.get("id")?.as_str()?.to_string();
            order.push(id.clone());
            map.insert(id, segment);
        }
        Some((order, map))
    }

    let (base_order, base_map) = index_by_id(base)?;
    let (local_order, local_map) = index_by_id(local)?;
    let (remote_order, remote_map) = index_by_id(remote)?;

    let local_order_changed = local_order != base_order;
    let remote_order_changed = remote_order != base_order;
    if local_order_changed && remote_order_changed && local_order != remote_order {
        return None;
    }

    let target_order = if remote_order_changed {
        &remote_order
    } else {
        &local_order
    };

    let mut merged = Vec::with_capacity(target_order.len());
    for id in target_order {
        let b = base_map.get(id).copied();
        let l = local_map.get(id).copied();
        let r = remote_map.get(id).copied();

        if l == r {
            if let Some(seg) = l {
                merged.push(seg.clone());
            }
            continue;
        }
        if l == b {
            if let Some(seg) = r {
                merged.push(seg.clone());
            }
            continue;
        }
        if r == b {
            if let Some(seg) = l {
                merged.push(seg.clone());
            }
            continue;
        }

        // Both local and remote modified this segment relative to base: merge orthogonal fields.
        let (Some(l_obj), Some(r_obj)) =
            (l.and_then(|v| v.as_object()), r.and_then(|v| v.as_object()))
        else {
            return None;
        };
        let b_obj = b.and_then(|v| v.as_object());
        let mut keys = BTreeSet::new();
        if let Some(bo) = b_obj {
            keys.extend(bo.keys().cloned());
        }
        keys.extend(l_obj.keys().cloned());
        keys.extend(r_obj.keys().cloned());

        let is_timing_key = |k: &str| {
            matches!(
                k,
                "start" | "end" | "isFinal" | "timing" | "tokens" | "timestamps" | "durations"
            )
        };
        let timing_changed = |side: &serde_json::Map<String, serde_json::Value>| -> bool {
            let timing_keys = [
                "start",
                "end",
                "isFinal",
                "timing",
                "tokens",
                "timestamps",
                "durations",
            ];
            timing_keys
                .iter()
                .any(|k| side.get(*k) != b_obj.and_then(|bo| bo.get(*k)))
        };
        let timing_equal_sides = [
            "start",
            "end",
            "isFinal",
            "timing",
            "tokens",
            "timestamps",
            "durations",
        ]
        .iter()
        .all(|k| l_obj.get(*k) == r_obj.get(*k));

        if timing_changed(l_obj) && timing_changed(r_obj) && !timing_equal_sides {
            return None;
        }

        let mut merged_obj = b_obj.cloned().unwrap_or_default();
        let timing_source = if timing_changed(r_obj) { r_obj } else { l_obj };
        for key in keys {
            let b_val = b_obj.and_then(|bo| bo.get(&key));
            let l_val = l_obj.get(&key);
            let r_val = r_obj.get(&key);
            let chosen = if is_timing_key(&key) {
                timing_source.get(&key)
            } else if l_val == r_val || r_val == b_val {
                l_val
            } else if l_val == b_val {
                r_val
            } else {
                return None;
            };
            match chosen {
                Some(val) => {
                    merged_obj.insert(key, val.clone());
                }
                None => {
                    merged_obj.remove(&key);
                }
            }
        }
        merged.push(serde_json::Value::Object(merged_obj));
    }

    Some(merged)
}
