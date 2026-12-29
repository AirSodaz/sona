//! Provider-neutral encrypted synchronization for Sona.

mod application;
mod backoff;
mod crypto;
mod legacy_backup;
mod protocol;
mod runtime;
mod speaker_samples;
mod vault;

pub use application::{
    DiscoveredVaultSummary, JsonFileSyncConfigStore, PairingBundle, PairingSecretMode,
    SyncApplication, SyncApplicationConfig, SyncApplicationEnvironment, SyncApplicationError,
    SyncConfigStore, SyncCreateResult, SyncPairingInfo, SyncPresetChangeError, SyncProvider,
    SyncProviderFactory, SyncProviderInput, SyncProviderRegistry, SyncRetryState,
    SyncStatusContext, SystemSyncApplicationEnvironment, apply_sync_run_result, build_sync_status,
    build_sync_status_with_scope, change_sync_preset, disabled_sync_status,
    is_retryable_sync_error, run_sync_cycle, sync_application_error_code, sync_error_code,
};
pub use backoff::SyncBackoffPolicy;
pub use crypto::{
    CreatedVault, DeviceHeadV1, PairingPayloadV3, PasswordKeySlotV1, RecoveryKeySlotV1,
    VaultHeaderV1, VaultManifestEntryV1, VaultManifestV1, change_master_password, create_vault,
    decode_encrypted_pairing_token, derive_credential_subkey, derive_device_registry_subkey,
    encode_encrypted_pairing_token, generate_pairing_pin, open_compressed_blob,
    open_credential_envelope, open_device_head, open_json, open_json_with_limit,
    open_vault_manifest, seal_compressed_blob, seal_credential_envelope, seal_device_head,
    seal_json, seal_json_with_limit, seal_vault_manifest, unlock_with_master_password,
    unlock_with_recovery_key,
};
pub use legacy_backup::{
    LegacyRemoteBackupEntry, LegacyRemoteBackupService, legacy_provider_credential_key,
};
pub use protocol::{
    CHECKPOINT_BYTE_THRESHOLD, CHECKPOINT_OPERATION_THRESHOLD, MAX_CHECKPOINT_PLAINTEXT_BYTES,
    MAX_SEGMENT_ENCODED_BYTES, MAX_SEGMENT_OPERATIONS, MAX_SINGLE_OPERATION_BYTES,
    SPEAKER_SAMPLE_BLOB_RETENTION_MS, SyncCheckpointV1, SyncSegmentV1, checkpoint_object_key,
    device_head_object_key, parse_speaker_sample_blob_key, segment_object_key,
    should_publish_checkpoint, speaker_sample_blob_aad_key, speaker_sample_blob_object_key,
    speaker_sample_blobs_prefix, vault_manifest_object_key,
};
pub use runtime::{
    CachedVaultManifest, SyncRuntime, load_remote_state_for_join, update_manifest_device_revocation,
};
pub use speaker_samples::{LocalFsSpeakerSampleStore, SpeakerSampleReconcileSummary};
pub use vault::{
    CreatedRemoteVault, OpenedRemoteVault, change_remote_master_password, create_remote_vault,
    load_remote_header_raw, open_remote_vault_with_password,
    open_remote_vault_with_password_or_recovery_key, open_remote_vault_with_recovery_key,
    open_remote_vault_with_vault_key, regenerate_remote_recovery_key, update_remote_vault_preset,
    upgrade_remote_vault_to_v4, vault_header_object_key,
};
