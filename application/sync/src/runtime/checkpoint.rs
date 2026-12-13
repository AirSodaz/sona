//! Stream local snapshots into Serde and replay authenticated checkpoints in
//! dependency order. Both directions share the wire struct and causal checks.
use crate::{MAX_CHECKPOINT_PLAINTEXT_BYTES, SyncCheckpointV1, crypto::seal_streaming_json};
use serde::{Serialize, Serializer, ser::SerializeSeq};
use serde_json::value::RawValue;
use sona_core::sync::{
    SyncEntityKey, SyncEntityKind, SyncError, SyncLocalRepository, SyncOperation,
};
use std::cell::Cell;
use std::collections::HashMap;

struct PublishedOperations<'a> {
    header: &'a SyncCheckpointV1<()>,
    local: &'a dyn SyncLocalRepository,
    failure: Cell<Option<SyncError>>,
}

impl Serialize for PublishedOperations<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(None)?;
        let result = self.local.visit_checkpoint_operations(&mut |op| {
            self.header.validate_operation(&op)?;
            seq.serialize_element(&op)
                .map_err(|err| SyncError::Crypto(format!("Sync JSON serialization failed: {err}")))
        });
        if let Err(error) = result {
            // Serde only returns S::Error; keep repository/protocol errors typed
            // so the runtime's retry policy still sees the original cause.
            self.failure.set(Some(error));
            return Err(serde::ser::Error::custom("Checkpoint stream aborted"));
        }
        seq.end()
    }
}

pub(super) fn seal(
    key: &[u8],
    aad: &[u8],
    header: SyncCheckpointV1<()>,
    local: &dyn SyncLocalRepository,
) -> Result<Vec<u8>, SyncError> {
    let checkpoint = SyncCheckpointV1 {
        operations: PublishedOperations {
            header: &header,
            local,
            failure: Cell::new(None),
        },
        protocol_version: header.protocol_version,
        vault_id: header.vault_id.clone(),
        device_id: header.device_id.clone(),
        sequence: header.sequence,
        covered_segment_cipher_hash: header.covered_segment_cipher_hash.clone(),
        created_at_ms: header.created_at_ms,
        causal_context: header.causal_context.clone(),
    };
    seal_streaming_json(key, aad, &checkpoint, MAX_CHECKPOINT_PLAINTEXT_BYTES)
        .map_err(|err| checkpoint.operations.failure.take().unwrap_or(err))
}

// Keep the authenticated plaintext and a compact index, not all transcript
// trees. Only replay needs this index; a normal segment is already bounded.
#[derive(serde::Deserialize)]
struct OperationKey {
    entity: SyncEntityKey,
}

fn decoding(error: serde_json::Error) -> SyncError {
    SyncError::Crypto(format!("Sync JSON decoding failed: {error}"))
}

struct Entry<'a> {
    rank: (u8, u8),
    history: Option<String>,
    group_end: usize,
    raw: &'a RawValue,
}

// Decode each key while scanning the array, so an invalid array of tiny
// scalars cannot allocate a full vector of raw slices before the first error.
impl<'de> serde::Deserialize<'de> for Entry<'de> {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let raw = <&RawValue>::deserialize(de)?;
        let OperationKey { mut entity } =
            serde_json::from_str(raw.get()).map_err(serde::de::Error::custom)?;
        let rank = entity.replay_rank();
        let history = if entity.kind == SyncEntityKind::TranscriptSegment {
            if let Some(pos) = entity.id.find("::") {
                entity.id.truncate(pos);
            }
            Some(entity.id)
        } else {
            None
        };
        Ok(Self {
            rank,
            history,
            raw,
            group_end: 0,
        })
    }
}

pub(super) struct Pages<'a> {
    entries: std::vec::IntoIter<Entry<'a>>,
    position: usize,
}

pub(super) fn index(json: &[u8]) -> Result<SyncCheckpointV1<Pages<'_>>, SyncError> {
    let mut checkpoint: SyncCheckpointV1<Vec<Entry<'_>>> =
        serde_json::from_slice(json).map_err(decoding)?;
    checkpoint.validate_header()?;
    // Older publishers need not send parent operations first. Preserve wire
    // order on ties, including repeated writes to the same field.
    checkpoint.operations.sort_by_key(|entry| entry.rank);
    // A legacy checkpoint may interleave A, B, A. Splitting it could change
    // the result of deferred transcript edits. Mark the final edit per history
    // so the iterator can keep overlapping ranges together without reordering.
    let mut ends = HashMap::new();
    for (i, entry) in checkpoint.operations.iter_mut().enumerate().rev() {
        if let Some(history) = entry.history.as_deref() {
            entry.group_end = *ends.entry(history).or_insert(i + 1);
        }
    }
    Ok(SyncCheckpointV1 {
        operations: Pages {
            entries: checkpoint.operations.into_iter(),
            position: 0,
        },
        protocol_version: checkpoint.protocol_version,
        vault_id: checkpoint.vault_id,
        device_id: checkpoint.device_id,
        sequence: checkpoint.sequence,
        covered_segment_cipher_hash: checkpoint.covered_segment_cipher_hash,
        created_at_ms: checkpoint.created_at_ms,
        causal_context: checkpoint.causal_context,
    })
}

impl Iterator for SyncCheckpointV1<Pages<'_>> {
    type Item = Result<Vec<SyncOperation>, SyncError>;

    fn next(&mut self) -> Option<Self::Item> {
        const PAGE_BYTES: usize = 512 * 1024;
        const PAGE_OPS: usize = 256;
        let entries = self.operations.entries.as_slice();
        entries.first()?;
        let mut len = 0;
        let mut bytes = 0;
        let mut group_end = 0;
        // Pages target a small byte budget except for a single large operation
        // or an indivisible transcript group. No page crosses a domain barrier.
        for entry in entries {
            if len > 0
                && self.operations.position + len >= group_end
                && (entry.history.is_some()
                    || len >= PAGE_OPS
                    || bytes + entry.raw.get().len() > PAGE_BYTES)
            {
                break;
            }
            len += 1;
            bytes += entry.raw.get().len();
            group_end = group_end.max(entry.group_end);
        }
        Some(self.decode_page(len))
    }
}

impl SyncCheckpointV1<Pages<'_>> {
    fn decode_page(&mut self, len: usize) -> Result<Vec<SyncOperation>, SyncError> {
        self.operations.position += len;
        let mut operations = Vec::with_capacity(len);
        for entry in self.operations.entries.by_ref().take(len) {
            operations.push(serde_json::from_str(entry.raw.get()).map_err(decoding)?);
        }
        for operation in &operations {
            self.validate_operation(operation)?;
        }
        Ok(operations)
    }
}
