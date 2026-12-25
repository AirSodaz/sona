use serde_json::json;
use sona_core::sync::{
    HybridLogicalClock, SyncCausalContext, SyncEntityKey, SyncEntityKind, SyncOperation,
    SyncOperationKind, SyncVersion,
};
use sona_sync::{MAX_SEGMENT_OPERATIONS, SyncSegmentV1, checkpoint_object_key, segment_object_key};

fn operation(index: u64) -> SyncOperation {
    SyncOperation {
        operation_id: format!("op-{index}"),
        source_device_id: "device-a".to_string(),
        source_sequence: index,
        causal_context: SyncCausalContext::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: index,
                logical: 0,
            },
            device_id: "device-a".to_string(),
            operation_id: format!("op-{index}"),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::Project,
            id: "project-1".to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: "name".to_string(),
            value: json!(format!("Project {index}")),
        },
    }
}

#[test]
fn object_layout_is_stable_and_validated_by_core() {
    let segment = segment_object_key("vault-a", "device-a", 42, "deadbeef").unwrap();
    let checkpoint = checkpoint_object_key("vault-a", "device-a", 42, "cafebabe").unwrap();

    assert_eq!(
        segment.as_str(),
        "sona-sync/v2/vault-a/devices/device-a/segments/00000000000000000042-deadbeef.sync"
    );
    assert_eq!(
        checkpoint.as_str(),
        "sona-sync/v2/vault-a/devices/device-a/checkpoints/00000000000000000042-cafebabe.sync"
    );
    assert!(segment_object_key("../vault", "device-a", 1, "hash").is_err());
}

#[test]
fn segment_validation_rejects_wrong_version_and_oversized_batches() {
    let valid = SyncSegmentV1 {
        protocol_version: sona_core::sync::SYNC_PROTOCOL_VERSION,
        vault_id: "vault-a".to_string(),
        device_id: "device-a".to_string(),
        sequence: 1,
        previous_cipher_hash: None,
        created_at_ms: 123,
        operations: vec![operation(1)],
    };
    valid.validate().unwrap();

    let mut v3 = valid.clone();
    v3.protocol_version = sona_core::sync::SYNC_LEGACY_PROTOCOL_VERSION_V3;
    v3.validate().unwrap();

    for unsupported_version in [1, 2, sona_core::sync::SYNC_PROTOCOL_VERSION + 1] {
        let mut unsupported = valid.clone();
        unsupported.protocol_version = unsupported_version;
        assert!(
            unsupported
                .validate()
                .unwrap_err()
                .to_string()
                .contains("version"),
            "protocol version {unsupported_version} should be rejected"
        );
    }

    let mut oversized = valid;
    oversized.operations = (0..=MAX_SEGMENT_OPERATIONS as u64).map(operation).collect();
    assert!(
        oversized
            .validate()
            .unwrap_err()
            .to_string()
            .contains("operation limit")
    );
}

#[test]
fn speaker_sample_blob_keys_are_content_addressed_and_validated() {
    use sona_sync::{
        parse_speaker_sample_blob_key, speaker_sample_blob_aad_key, speaker_sample_blob_object_key,
        speaker_sample_blobs_prefix,
    };

    let hash = "abcdef0123456789".repeat(4);
    let prefix = speaker_sample_blobs_prefix("vault-a").unwrap();
    assert_eq!(
        prefix.as_str(),
        "sona-sync/v2/vault-a/blobs/speaker-samples"
    );

    let key = speaker_sample_blob_object_key("vault-a", &hash).unwrap();
    assert_eq!(
        key.as_str(),
        format!("sona-sync/v2/vault-a/blobs/speaker-samples/{hash}.sync")
    );
    assert_eq!(
        parse_speaker_sample_blob_key(&key, "vault-a").unwrap(),
        Some(hash.clone())
    );
    assert_eq!(
        parse_speaker_sample_blob_key(&key, "vault-b").unwrap(),
        None
    );

    let aad = speaker_sample_blob_aad_key("vault-a", &hash).unwrap();
    assert_eq!(
        aad.as_str(),
        format!("sona-sync/v2/vault-a/blobs/speaker-samples/{hash}")
    );

    assert!(speaker_sample_blob_object_key("vault-a", "not-a-hash").is_err());
    assert!(speaker_sample_blob_object_key("../bad", &hash).is_err());
    assert!(speaker_sample_blob_object_key("vault-a", &hash.to_uppercase()).is_err());
}
