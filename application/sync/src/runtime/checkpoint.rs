//! Feed a checkpoint directly from the local snapshot into Serde's sequence
//! encoder. The wire struct and causal validation are shared with the reader.
use crate::{MAX_CHECKPOINT_PLAINTEXT_BYTES, SyncCheckpointV1, crypto::seal_streaming_json};
use serde::{Serialize, Serializer, ser::SerializeSeq};
use sona_core::sync::{SyncError, SyncLocalRepository};
use std::cell::Cell;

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
