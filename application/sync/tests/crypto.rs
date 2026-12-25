use std::collections::BTreeMap;

use serde_json::json;
use sona_core::sync::{CredentialCategory, SyncPresetV1, SyncedCredentialPayload};
use sona_sync::{
    CreatedVault, PairingPayloadV3, change_master_password, create_vault,
    decode_encrypted_pairing_token, derive_credential_subkey, encode_encrypted_pairing_token,
    generate_pairing_pin, open_credential_envelope, open_json, seal_credential_envelope, seal_json,
    unlock_with_master_password, unlock_with_recovery_key,
};

const MASTER_PASSWORD: &str = "correct horse battery staple";

#[test]
fn master_password_and_optional_recovery_key_unlock_the_same_vault_key() {
    let CreatedVault {
        header,
        vault_key,
        recovery_key,
    } = create_vault("vault-a", SyncPresetV1::Standard, MASTER_PASSWORD, true).unwrap();

    let password_key = unlock_with_master_password(&header, MASTER_PASSWORD).unwrap();
    let recovery_key = recovery_key.expect("recovery key should be created");
    let recovered_key = unlock_with_recovery_key(&header, &recovery_key).unwrap();

    assert_eq!(password_key.as_slice(), vault_key.as_slice());
    assert_eq!(recovered_key.as_slice(), vault_key.as_slice());
    assert!(unlock_with_master_password(&header, "wrong password").is_err());
}

#[test]
fn changing_master_password_rewraps_without_changing_the_vault_key() {
    let created = create_vault("vault-a", SyncPresetV1::Content, MASTER_PASSWORD, false).unwrap();

    let changed = change_master_password(
        &created.header,
        MASTER_PASSWORD,
        "a different strong master password",
    )
    .unwrap();

    assert!(unlock_with_master_password(&changed, MASTER_PASSWORD).is_err());
    assert_eq!(
        unlock_with_master_password(&changed, "a different strong master password")
            .unwrap()
            .as_slice(),
        created.vault_key.as_slice()
    );
}
#[test]
fn resetting_master_password_with_recovery_key_works_when_password_forgotten() {
    let created = create_vault("vault-a", SyncPresetV1::Content, MASTER_PASSWORD, true).unwrap();
    let recovery_key = created.recovery_key.expect("recovery key exists");

    let changed = change_master_password(
        &created.header,
        &recovery_key,
        "a brand new recovered password",
    )
    .unwrap();

    assert!(unlock_with_master_password(&changed, MASTER_PASSWORD).is_err());
    let unlocked = unlock_with_master_password(&changed, "a brand new recovered password").unwrap();
    assert_eq!(unlocked.as_slice(), created.vault_key.as_slice());
}

#[test]
fn master_passwords_only_need_to_be_non_empty() {
    let created = create_vault("vault-a", SyncPresetV1::Standard, "x", false).unwrap();
    assert_eq!(
        unlock_with_master_password(&created.header, "x")
            .unwrap()
            .as_slice(),
        created.vault_key.as_slice()
    );

    let changed = change_master_password(&created.header, "x", "y").unwrap();
    assert!(unlock_with_master_password(&changed, "x").is_err());
    assert_eq!(
        unlock_with_master_password(&changed, "y")
            .unwrap()
            .as_slice(),
        created.vault_key.as_slice()
    );
    assert!(create_vault("vault-a", SyncPresetV1::Standard, "", false).is_err());
}

#[test]
fn encrypted_json_round_trips_and_rejects_tampering() {
    let created = create_vault("vault-a", SyncPresetV1::Standard, MASTER_PASSWORD, false).unwrap();
    let plaintext = json!({"transcript": "private words", "count": 2});

    let sealed = seal_json(&created.vault_key, b"segment-key", &plaintext).unwrap();

    assert!(!String::from_utf8_lossy(&sealed).contains("private words"));
    assert_eq!(
        open_json::<serde_json::Value>(&created.vault_key, b"segment-key", &sealed).unwrap(),
        plaintext
    );

    let mut tampered = sealed;
    let last = tampered.last_mut().unwrap();
    *last ^= 0x01;
    assert!(open_json::<serde_json::Value>(&created.vault_key, b"segment-key", &tampered).is_err());
}

#[test]
fn credential_envelope_uses_hkdf_subkey_and_binds_entity_id() {
    let created = create_vault("vault-a", SyncPresetV1::Standard, MASTER_PASSWORD, false).unwrap();
    let subkey = derive_credential_subkey(&created.vault_key, "vault-a").unwrap();
    let payload = SyncedCredentialPayload {
        category: CredentialCategory::LlmProvider,
        target_id: "openai".to_string(),
        fields: BTreeMap::from([("apiKey".to_string(), "sk-secret-abc".to_string())]),
        updated_at_ms: 42_000,
    };

    let envelope = seal_credential_envelope(&subkey, "llm_provider::openai", &payload).unwrap();
    assert!(!envelope.contains("sk-secret-abc"));

    let decoded = open_credential_envelope(&subkey, "llm_provider::openai", &envelope).unwrap();
    assert_eq!(decoded, payload);

    // AAD prevents moving ciphertext across entity IDs
    assert!(open_credential_envelope(&subkey, "llm_provider::anthropic", &envelope).is_err());
}

#[test]
fn pairing_v3_token_round_trips_and_rejects_wrong_pin() {
    let pin = generate_pairing_pin();
    assert_eq!(pin.len(), 6);
    let payload = PairingPayloadV3 {
        provider_id: "s3".to_string(),
        provider_configuration: json!({
            "endpoint": "https://r2.example.com",
            "bucket": "sona",
            "region": "auto",
            "accessKeyId": "AKIA_TEST",
        }),
        provider_credential_b64: Some("c2VjcmV0".to_string()),
        vault_id: "vault-xyz".to_string(),
        vault_key_b64: Some("dmF1bHQta2V5".to_string()),
    };

    let token = encode_encrypted_pairing_token(&payload, &pin).unwrap();
    assert!(token.starts_with("sonasync://v3?data="));
    assert!(!token.contains("AKIA_TEST"));

    let decoded = decode_encrypted_pairing_token(&token, &pin).unwrap();
    assert_eq!(decoded, payload);
    assert!(decode_encrypted_pairing_token(&token, "000000").is_err());
}

#[test]
fn credential_envelope_rejects_inner_entity_mismatch_even_with_valid_aad() {
    let created = create_vault("vault-a", SyncPresetV1::Standard, MASTER_PASSWORD, false).unwrap();
    let subkey = derive_credential_subkey(&created.vault_key, "vault-a").unwrap();
    let mismatched_payload = SyncedCredentialPayload {
        category: CredentialCategory::AsrOnline,
        target_id: "deepgram".to_string(),
        fields: BTreeMap::from([("apiKey".to_string(), "sk-secret".to_string())]),
        updated_at_ms: 42_000,
    };

    let forged =
        seal_credential_envelope(&subkey, "llm_provider::openai", &mismatched_payload).unwrap();
    let err = open_credential_envelope(&subkey, "llm_provider::openai", &forged).unwrap_err();
    assert!(
        err.to_string().contains("mismatch") || err.to_string().contains("entity"),
        "unexpected error: {err}"
    );
}

#[test]
fn compressed_blob_round_trips_and_enforces_aad_and_limit() {
    use sona_sync::{open_compressed_blob, seal_compressed_blob};

    let created = create_vault("vault-a", SyncPresetV1::Standard, MASTER_PASSWORD, false).unwrap();
    let payload: Vec<u8> = (0..10_000).map(|i| (i % 251) as u8).collect();
    let aad = b"sona-sync/v2/vault-a/blobs/speaker-samples/hash-1";

    let sealed = seal_compressed_blob(&created.vault_key, aad, &payload, 1024 * 1024).unwrap();
    assert_ne!(sealed, payload);

    let opened = open_compressed_blob(&created.vault_key, aad, &sealed, 1024 * 1024).unwrap();
    assert_eq!(opened, payload);

    // Wrong AAD fails decryption
    assert!(
        open_compressed_blob(
            &created.vault_key,
            b"sona-sync/v2/vault-a/blobs/speaker-samples/hash-2",
            &sealed,
            1024 * 1024
        )
        .is_err()
    );

    // Plaintext exceeding max limit is rejected on both seal and open
    assert!(seal_compressed_blob(&created.vault_key, aad, &payload, 100).is_err());
    assert!(open_compressed_blob(&created.vault_key, aad, &sealed, 100).is_err());

    // usize::MAX must not overflow or silently truncate to empty plaintext
    assert_eq!(
        open_compressed_blob(&created.vault_key, aad, &sealed, usize::MAX).unwrap(),
        payload
    );
}
