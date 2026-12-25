use serde::{Deserialize, Serialize};
use sona_core::sync::{
    SYNC_LEGACY_PROTOCOL_VERSION_V3, SYNC_PROTOCOL_VERSION, SyncCausalContext, SyncError,
    SyncObjectKey, SyncOperation,
};

pub const MAX_SEGMENT_OPERATIONS: usize = 256;
pub const MAX_SEGMENT_ENCODED_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_SINGLE_OPERATION_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_CHECKPOINT_PLAINTEXT_BYTES: usize = 256 * 1024 * 1024;
pub const CHECKPOINT_OPERATION_THRESHOLD: u64 = 1_000;
pub const CHECKPOINT_BYTE_THRESHOLD: u64 = 32 * 1024 * 1024;
pub const SPEAKER_SAMPLE_BLOB_RETENTION_MS: u64 = 30 * 24 * 60 * 60 * 1_000;

pub fn should_publish_checkpoint(operations: u64, bytes: u64) -> bool {
    operations >= CHECKPOINT_OPERATION_THRESHOLD || bytes >= CHECKPOINT_BYTE_THRESHOLD
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncSegmentV1 {
    pub protocol_version: u64,
    pub vault_id: String,
    pub device_id: String,
    pub sequence: u64,
    pub previous_cipher_hash: Option<String>,
    pub created_at_ms: u64,
    pub operations: Vec<SyncOperation>,
}

impl SyncSegmentV1 {
    pub fn validate(&self) -> Result<(), SyncError> {
        validate_protocol_version(self.protocol_version)?;
        validate_component(&self.vault_id, "vault ID")?;
        validate_component(&self.device_id, "device ID")?;
        if self.sequence == 0 {
            return Err(protocol_error(
                "Segment sequence must be greater than zero.",
            ));
        }
        if self.operations.is_empty() {
            return Err(protocol_error(
                "Segment must contain at least one operation.",
            ));
        }
        if self.operations.len() > MAX_SEGMENT_OPERATIONS {
            return Err(protocol_error(format!(
                "Segment operation limit exceeded: {} > {MAX_SEGMENT_OPERATIONS}.",
                self.operations.len()
            )));
        }
        for operation in &self.operations {
            if operation.source_device_id != self.device_id {
                return Err(protocol_error(
                    "Segment operation source device does not match the segment device.",
                ));
            }
        }
        let encoded = serde_json::to_vec(self)
            .map_err(|error| protocol_error(format!("Segment serialization failed: {error}")))?;
        if encoded.len() > MAX_SEGMENT_ENCODED_BYTES && self.operations.len() > 1 {
            return Err(protocol_error(format!(
                "Segment encoded byte limit exceeded: {} > {MAX_SEGMENT_ENCODED_BYTES}.",
                encoded.len()
            )));
        }
        if encoded.len() > MAX_SINGLE_OPERATION_BYTES {
            return Err(protocol_error(format!(
                "Segment single-operation byte limit exceeded: {} > {MAX_SINGLE_OPERATION_BYTES}.",
                encoded.len()
            )));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncCheckpointV1<Operations = Vec<SyncOperation>> {
    pub protocol_version: u64,
    pub vault_id: String,
    pub device_id: String,
    pub sequence: u64,
    pub covered_segment_cipher_hash: String,
    pub created_at_ms: u64,
    pub causal_context: SyncCausalContext,
    pub operations: Operations,
}

impl SyncCheckpointV1 {
    pub fn validate(&self) -> Result<(), SyncError> {
        self.validate_header()?;
        self.operations
            .iter()
            .try_for_each(|op| self.validate_operation(op))
    }
}

impl<Operations> SyncCheckpointV1<Operations> {
    pub(crate) fn validate_header(&self) -> Result<(), SyncError> {
        validate_protocol_version(self.protocol_version)?;
        validate_component(&self.vault_id, "vault ID")?;
        validate_component(&self.device_id, "device ID")?;
        if self.sequence == 0 {
            return Err(protocol_error(
                "Checkpoint sequence must be greater than zero.",
            ));
        }
        validate_component(
            &self.covered_segment_cipher_hash,
            "covered segment cipher hash",
        )?;
        Ok(())
    }

    pub(crate) fn validate_operation(&self, operation: &SyncOperation) -> Result<(), SyncError> {
        let observed = if operation.source_device_id == self.device_id {
            operation.source_sequence <= self.sequence
        } else {
            self.causal_context
                .observes(&operation.source_device_id, operation.source_sequence)
        };
        if !observed {
            return Err(protocol_error(
                "Checkpoint contains an operation outside its causal context.",
            ));
        }
        Ok(())
    }
}

pub fn segment_object_key(
    vault_id: &str,
    device_id: &str,
    sequence: u64,
    cipher_hash: &str,
) -> Result<SyncObjectKey, SyncError> {
    object_key(vault_id, device_id, "segments", sequence, cipher_hash)
}

pub fn checkpoint_object_key(
    vault_id: &str,
    device_id: &str,
    sequence: u64,
    cipher_hash: &str,
) -> Result<SyncObjectKey, SyncError> {
    object_key(vault_id, device_id, "checkpoints", sequence, cipher_hash)
}

pub fn device_profile_object_key(
    vault_id: &str,
    device_id: &str,
) -> Result<SyncObjectKey, SyncError> {
    validate_component(vault_id, "vault ID")?;
    validate_component(device_id, "device ID")?;
    SyncObjectKey::parse(format!(
        "sona-sync/v2/{vault_id}/devices/{device_id}/profile.sync"
    ))
}

pub fn device_head_object_key(vault_id: &str, device_id: &str) -> Result<SyncObjectKey, SyncError> {
    validate_component(vault_id, "vault ID")?;
    validate_component(device_id, "device ID")?;
    SyncObjectKey::parse(format!(
        "sona-sync/v2/{vault_id}/devices/{device_id}/head.sync"
    ))
}

pub fn vault_manifest_object_key(vault_id: &str) -> Result<SyncObjectKey, SyncError> {
    validate_component(vault_id, "vault ID")?;
    SyncObjectKey::parse(format!("sona-sync/v2/{vault_id}/manifest.sync"))
}

pub fn speaker_sample_blobs_prefix(
    vault_id: &str,
) -> Result<sona_core::sync::SyncObjectPrefix, SyncError> {
    validate_component(vault_id, "vault ID")?;
    sona_core::sync::SyncObjectPrefix::parse(format!(
        "sona-sync/v2/{vault_id}/blobs/speaker-samples"
    ))
}

pub fn speaker_sample_blob_object_key(
    vault_id: &str,
    content_hash: &str,
) -> Result<SyncObjectKey, SyncError> {
    validate_component(vault_id, "vault ID")?;
    if !sona_core::sync::is_valid_sha256_hex(content_hash) {
        return Err(protocol_error("Invalid speaker sample blob hash."));
    }
    SyncObjectKey::parse(format!(
        "sona-sync/v2/{vault_id}/blobs/speaker-samples/{content_hash}.sync"
    ))
}

pub fn speaker_sample_blob_aad_key(
    vault_id: &str,
    content_hash: &str,
) -> Result<SyncObjectKey, SyncError> {
    validate_component(vault_id, "vault ID")?;
    if !sona_core::sync::is_valid_sha256_hex(content_hash) {
        return Err(protocol_error("Invalid speaker sample blob hash."));
    }
    SyncObjectKey::parse(format!(
        "sona-sync/v2/{vault_id}/blobs/speaker-samples/{content_hash}"
    ))
}

pub fn parse_speaker_sample_blob_key(
    key: &SyncObjectKey,
    vault_id: &str,
) -> Result<Option<String>, SyncError> {
    let parts: Vec<&str> = key.as_str().split('/').collect();
    if parts.len() != 6
        || parts[0] != "sona-sync"
        || parts[1] != "v2"
        || parts[2] != vault_id
        || parts[3] != "blobs"
        || parts[4] != "speaker-samples"
    {
        return Ok(None);
    }
    let Some(hash) = parts[5].strip_suffix(".sync") else {
        return Ok(None);
    };
    if !sona_core::sync::is_valid_sha256_hex(hash) {
        return Err(protocol_error(format!(
            "Remote speaker sample blob hash is invalid: {key}."
        )));
    }
    Ok(Some(hash.to_string()))
}

fn object_key(
    vault_id: &str,
    device_id: &str,
    collection: &str,
    sequence: u64,
    cipher_hash: &str,
) -> Result<SyncObjectKey, SyncError> {
    validate_component(vault_id, "vault ID")?;
    validate_component(device_id, "device ID")?;
    validate_component(cipher_hash, "cipher hash")?;
    if sequence == 0 {
        return Err(protocol_error("Object sequence must be greater than zero."));
    }
    SyncObjectKey::parse(format!(
        "sona-sync/v2/{vault_id}/devices/{device_id}/{collection}/{sequence:020}-{cipher_hash}.sync"
    ))
}

fn validate_protocol_version(version: u64) -> Result<(), SyncError> {
    if version == SYNC_PROTOCOL_VERSION || version == SYNC_LEGACY_PROTOCOL_VERSION_V3 {
        Ok(())
    } else {
        Err(protocol_error(format!(
            "Sync protocol version {version} is incompatible with this client (version {SYNC_PROTOCOL_VERSION}). Upgrade every connected client before resuming sync."
        )))
    }
}

fn validate_component(value: &str, label: &str) -> Result<(), SyncError> {
    if value.is_empty()
        || value == "."
        || value == ".."
        || value.contains('/')
        || value.contains('\\')
        || value.contains(':')
    {
        return Err(protocol_error(format!("Invalid {label}.")));
    }
    Ok(())
}

fn protocol_error(message: impl Into<String>) -> SyncError {
    SyncError::Protocol(message.into())
}
