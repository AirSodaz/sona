use serde_json::json;
use sona_core::sync::{
    HybridLogicalClock, SyncCausalContext, SyncConflictDetail, SyncConflictKind,
    SyncConflictResolution, SyncConflictSummary, SyncCredentialScopes, SyncEntityKey,
    SyncEntityKind, SyncJoinPreview, SyncLifecycleState, SyncOperation, SyncOperationKind,
    SyncPresetV1, SyncProviderDescriptor, SyncRunResult, SyncScopeConfig, SyncStatusSnapshot,
    SyncVersion,
};

#[test]
fn status_contract_uses_stable_camel_case_json() {
    let scope = SyncScopeConfig::from_preset(SyncPresetV1::Standard);
    let status = SyncStatusSnapshot {
        state: SyncLifecycleState::Idle,
        provider_id: Some("webdav".to_string()),
        vault_id: Some("vault-1".to_string()),
        preset: Some(SyncPresetV1::Standard),
        scope: Some(scope),
        last_success_at_ms: Some(123),
        pending_operation_count: 4,
        conflict_count: 2,
        next_retry_at_ms: None,
        last_error: None,
        protocol_version: None,
        upgrade_available: false,
        recommended_poll_interval_ms: None,
    };

    assert_eq!(
        serde_json::to_value(status).unwrap(),
        json!({
            "state": "idle",
            "providerId": "webdav",
            "vaultId": "vault-1",
            "preset": "standard",
            "scope": {
                "projectsAndHistory": true,
                "vocabularies": true,
                "templatesAndPrompts": true,
                "speakerProfiles": true,
                "generalSettings": false,
                "aiAndAsrConfigs": true,
                "syncActiveEngineSelections": false,
                "automationRules": false,
                "mediaServers": false,
                "credentials": {
                    "llmProviders": true,
                    "asrProviders": true,
                    "mediaServers": false,
                    "httpApiServer": false
                }
            },
            "lastSuccessAtMs": 123,
            "pendingOperationCount": 4,
            "conflictCount": 2,
            "nextRetryAtMs": null,
            "lastError": null
        })
    );
}

#[test]
fn scope_preset_roundtrip_and_custom_detection() {
    for preset in [
        SyncPresetV1::Content,
        SyncPresetV1::Standard,
        SyncPresetV1::Full,
    ] {
        let scope = SyncScopeConfig::from_preset(preset);
        assert_eq!(scope.matched_preset(), Some(preset));
    }

    let custom = SyncScopeConfig {
        projects_and_history: false,
        vocabularies: true,
        credentials: SyncCredentialScopes::none(),
        ..SyncScopeConfig::from_preset(SyncPresetV1::Standard)
    };
    assert_eq!(custom.matched_preset(), None);
}

#[test]
fn run_and_join_contracts_report_domain_counts_without_payloads() {
    let run = SyncRunResult {
        pulled_segment_count: 2,
        pulled_checkpoint_count: 1,
        pushed_segment_count: 1,
        applied_operation_count: 7,
        published_operation_count: 3,
        conflict_count: 1,
        checkpoint_published: false,
    };
    let preview = SyncJoinPreview {
        local_operation_count: 3,
        remote_operation_count: 7,
        projected_conflict_count: 1,
    };

    assert_eq!(serde_json::to_value(run).unwrap()["conflictCount"], 1);
    assert_eq!(
        serde_json::to_value(preview).unwrap()["projectedConflictCount"],
        1
    );
}

#[test]
fn conflict_detail_contract_preserves_both_versions() {
    let operation = |id: &str, value: &str| SyncOperation {
        operation_id: id.to_string(),
        source_device_id: "device-a".to_string(),
        source_sequence: 1,
        causal_context: SyncCausalContext::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 123,
                logical: 0,
            },
            device_id: "device-a".to_string(),
            operation_id: id.to_string(),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::Project,
            id: "project-1".to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: "name".to_string(),
            value: json!(value),
        },
    };
    let detail = SyncConflictDetail {
        summary: SyncConflictSummary {
            conflict_id: "conflict-1".to_string(),
            kind: SyncConflictKind::ConcurrentWrite,
            entity: SyncEntityKey {
                kind: SyncEntityKind::Project,
                id: "project-1".to_string(),
            },
            field: Some("name".to_string()),
            entity_title: Some("Project One".to_string()),
            created_at_ms: 123,
        },
        current: operation("winner", "current"),
        conflicting: operation("loser", "conflicting"),
        current_device_name: None,
        conflicting_device_name: None,
    };

    let json = serde_json::to_value(detail).unwrap();
    assert_eq!(json["summary"]["conflictId"], "conflict-1");
    assert_eq!(json["current"]["kind"]["value"], "current");
    assert_eq!(json["conflicting"]["kind"]["value"], "conflicting");
}

#[test]
fn provider_and_conflict_contracts_are_provider_neutral() {
    let provider = SyncProviderDescriptor {
        id: "webdav".to_string(),
        display_name: "WebDAV".to_string(),
    };

    assert_eq!(serde_json::to_value(provider).unwrap()["id"], "webdav");
    assert_eq!(
        serde_json::to_value(SyncConflictResolution::UseConflicting).unwrap(),
        "use_conflicting"
    );
}

#[test]
fn sync_scope_matched_preset_ignores_retired_flags_and_blocks_retired_keys() {
    use sona_core::config::RETIRED_SETTING_KEYS;

    for preset in [
        SyncPresetV1::Content,
        SyncPresetV1::Standard,
        SyncPresetV1::Full,
    ] {
        let mut legacy_flagged = SyncScopeConfig::from_preset(preset);
        legacy_flagged.general_settings = true;
        legacy_flagged.sync_active_engine_selections = true;
        assert_eq!(legacy_flagged.matched_preset(), Some(preset));
    }

    let full = SyncScopeConfig::from_preset(SyncPresetV1::Full);
    for retired in RETIRED_SETTING_KEYS {
        assert!(
            !full.allows_setting_key(retired),
            "retired setting key {retired} must not be allowed"
        );
    }

    let vocab_only = SyncScopeConfig {
        vocabularies: true,
        ..SyncScopeConfig::from_preset(SyncPresetV1::Content)
    };
    assert!(vocab_only.allows_setting_key("dictionaryContent"));
    assert!(
        !SyncScopeConfig::from_preset(SyncPresetV1::Content)
            .allows_setting_key("dictionaryContent")
    );
}

#[test]
fn speaker_sample_helpers_validate_ids_fields_hashes_and_payload() {
    use sona_core::sync::{
        MAX_SYNC_SPEAKER_SAMPLE_BYTES, SyncedSpeakerSamplePayload, is_safe_speaker_id,
        is_valid_sha256_hex, parse_speaker_sample_field, speaker_sample_field,
    };

    assert_eq!(MAX_SYNC_SPEAKER_SAMPLE_BYTES, 16 * 1024 * 1024);

    let field = speaker_sample_field("sample_1-a");
    assert_eq!(field, "sample::sample_1-a");
    assert_eq!(parse_speaker_sample_field(&field), Some("sample_1-a"));
    assert_eq!(parse_speaker_sample_field("sample::"), None);
    assert_eq!(parse_speaker_sample_field("name"), None);

    assert!(is_safe_speaker_id("prof_1-abc"));
    for bad in ["", "../x", "a/b", "a\\b", "has space", "bad.dot"] {
        assert!(!is_safe_speaker_id(bad), "expected unsafe id for {bad:?}");
    }
    assert!(!is_safe_speaker_id(&"a".repeat(129)));
    assert!(is_safe_speaker_id(&"a".repeat(128)));

    let valid_hash = "0123456789abcdef".repeat(4);
    assert!(is_valid_sha256_hex(&valid_hash));
    assert!(!is_valid_sha256_hex(&valid_hash.to_uppercase()));
    assert!(!is_valid_sha256_hex("short"));
    assert!(!is_valid_sha256_hex(&format!("{}z", "0".repeat(63))));

    let payload = SyncedSpeakerSamplePayload {
        source_name: "clip.wav".to_string(),
        duration_seconds: 6.5,
        sort_order: 2,
        content_hash: valid_hash.clone(),
        byte_size: 208_044,
    };
    let encoded = serde_json::to_value(&payload).unwrap();
    assert_eq!(
        encoded,
        json!({
            "sourceName": "clip.wav",
            "durationSeconds": 6.5,
            "sortOrder": 2,
            "contentHash": valid_hash,
            "byteSize": 208_044
        })
    );
    let decoded: SyncedSpeakerSamplePayload = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded, payload);
}
