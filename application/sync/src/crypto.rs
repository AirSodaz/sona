use std::io::{Read, Write};

use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use hkdf::Hkdf;
use rand::TryRng;
use rand::rngs::SysRng;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use sona_core::sync::{
    SYNC_LEGACY_PROTOCOL_VERSION_V3, SYNC_PROTOCOL_VERSION, SyncDevicePlatform, SyncError,
    SyncPresetV1, SyncedCredentialPayload,
};
use zeroize::{Zeroize, Zeroizing};

use crate::MAX_SINGLE_OPERATION_BYTES;

const VAULT_KEY_BYTES: usize = 32;
const SALT_BYTES: usize = 16;
const NONCE_BYTES: usize = 24;
const ARGON2_MEMORY_KIB: u32 = 64 * 1024;
const ARGON2_TIME_COST: u32 = 3;
const ARGON2_PARALLELISM: u32 = 1;
const ENVELOPE_MAGIC: &[u8] = b"SONASYNC1";

fn generate_random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0_u8; N];
    SysRng
        .try_fill_bytes(&mut bytes)
        .expect("unexpected failure from SysRng");
    bytes
}

fn generate_random_secret(len: usize) -> Zeroizing<Vec<u8>> {
    let mut bytes = Zeroizing::new(vec![0_u8; len]);
    SysRng
        .try_fill_bytes(&mut bytes)
        .expect("unexpected failure from SysRng");
    bytes
}
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PasswordKeySlotV1 {
    pub memory_kib: u32,
    pub time_cost: u32,
    pub parallelism: u32,
    pub salt: String,
    pub nonce: String,
    pub wrapped_vault_key: String,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryKeySlotV1 {
    pub nonce: String,
    pub wrapped_vault_key: String,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VaultHeaderV1 {
    pub protocol_version: u64,
    pub vault_id: String,
    pub preset: SyncPresetV1,
    pub password_slot: PasswordKeySlotV1,
    pub recovery_slot: Option<RecoveryKeySlotV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_mac: Option<String>,
}

#[derive(Debug)]
pub struct CreatedVault {
    pub header: VaultHeaderV1,
    pub vault_key: Zeroizing<Vec<u8>>,
    pub recovery_key: Option<String>,
}

pub fn create_vault(
    vault_id: &str,
    preset: SyncPresetV1,
    master_password: &str,
    create_recovery_key: bool,
) -> Result<CreatedVault, SyncError> {
    require_master_password(master_password)?;
    require_identifier(vault_id, "vault ID")?;

    let vault_key = generate_random_secret(VAULT_KEY_BYTES);
    let password_slot = wrap_with_master_password(vault_id, &vault_key, master_password)?;
    let (recovery_slot, recovery_key) = if create_recovery_key {
        let recovery_secret = generate_random_secret(VAULT_KEY_BYTES);
        let slot = wrap_with_recovery_secret(vault_id, &vault_key, &recovery_secret)?;
        let encoded = URL_SAFE_NO_PAD.encode(&*recovery_secret);
        (Some(slot), Some(encoded))
    } else {
        (None, None)
    };

    let mut header = VaultHeaderV1 {
        protocol_version: SYNC_PROTOCOL_VERSION,
        vault_id: vault_id.to_string(),
        preset,
        password_slot,
        recovery_slot,
        header_mac: None,
    };
    header.header_mac = Some(compute_vault_header_mac(&vault_key, &header)?);

    Ok(CreatedVault {
        header,
        vault_key,
        recovery_key,
    })
}

pub fn unlock_with_master_password(
    header: &VaultHeaderV1,
    master_password: &str,
) -> Result<Zeroizing<Vec<u8>>, SyncError> {
    validate_header(header)?;
    let slot = &header.password_slot;
    validate_argon2_parameters(slot)?;
    let salt = decode_exact(&slot.salt, SALT_BYTES, "password salt")?;
    let nonce = decode_exact(&slot.nonce, NONCE_BYTES, "password nonce")?;
    let ciphertext = decode(&slot.wrapped_vault_key, "wrapped vault key")?;
    let mut key = derive_master_key(master_password, &salt, slot)?;
    let plaintext = decrypt_key(&key, &nonce, &ciphertext, vault_key_aad(&header.vault_id))?;
    key.zeroize();
    let vault_key = validate_vault_key(plaintext)?;
    verify_vault_header_mac(&vault_key, header)?;
    Ok(vault_key)
}

pub fn unlock_with_recovery_key(
    header: &VaultHeaderV1,
    recovery_key: &str,
) -> Result<Zeroizing<Vec<u8>>, SyncError> {
    validate_header(header)?;
    let slot = header
        .recovery_slot
        .as_ref()
        .ok_or_else(|| crypto_error("Vault does not have a recovery key slot."))?;
    let recovery_secret = Zeroizing::new(
        URL_SAFE_NO_PAD
            .decode(recovery_key.trim())
            .map_err(|_| crypto_error("Recovery key is invalid."))?,
    );
    if recovery_secret.len() != VAULT_KEY_BYTES {
        return Err(crypto_error("Recovery key is invalid."));
    }
    let key = derive_recovery_key(&header.vault_id, &recovery_secret)?;
    let nonce = decode_exact(&slot.nonce, NONCE_BYTES, "recovery nonce")?;
    let ciphertext = decode(&slot.wrapped_vault_key, "wrapped recovery vault key")?;
    let plaintext = decrypt_key(&key, &nonce, &ciphertext, vault_key_aad(&header.vault_id))?;
    let vault_key = validate_vault_key(plaintext)?;
    verify_vault_header_mac(&vault_key, header)?;
    Ok(vault_key)
}

pub fn change_master_password(
    header: &VaultHeaderV1,
    current_master_password: &str,
    next_master_password: &str,
) -> Result<VaultHeaderV1, SyncError> {
    require_master_password(next_master_password)?;
    let vault_key = match unlock_with_master_password(header, current_master_password) {
        Ok(key) => key,
        Err(err) => match unlock_with_recovery_key(header, current_master_password) {
            Ok(key) => key,
            Err(_) => return Err(err),
        },
    };
    let mut changed = header.clone();
    changed.password_slot =
        wrap_with_master_password(&header.vault_id, &vault_key, next_master_password)?;
    Ok(changed)
}

pub fn seal_compressed_blob(
    vault_key: &[u8],
    aad: &[u8],
    plaintext: &[u8],
    max_plaintext_bytes: usize,
) -> Result<Vec<u8>, SyncError> {
    require_vault_key(vault_key)?;
    if plaintext.len() > max_plaintext_bytes {
        return Err(crypto_error(
            "Sync blob plaintext exceeds the supported limit.",
        ));
    }
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(plaintext)
        .map_err(|error| crypto_error(format!("Sync blob compression failed: {error}")))?;
    finish_envelope(vault_key, aad, encoder)
}

pub fn open_compressed_blob(
    vault_key: &[u8],
    aad: &[u8],
    envelope: &[u8],
    max_plaintext_bytes: usize,
) -> Result<Vec<u8>, SyncError> {
    open_plaintext(vault_key, aad, envelope, max_plaintext_bytes)
}

pub fn seal_json<T: Serialize>(
    vault_key: &[u8],
    aad: &[u8],
    value: &T,
) -> Result<Vec<u8>, SyncError> {
    seal_json_with_limit(vault_key, aad, value, MAX_SINGLE_OPERATION_BYTES)
}

pub fn seal_json_with_limit<T: Serialize>(
    vault_key: &[u8],
    aad: &[u8],
    value: &T,
    max_plaintext_bytes: usize,
) -> Result<Vec<u8>, SyncError> {
    require_vault_key(vault_key)?;
    let json = serde_json::to_vec(value)
        .map_err(|error| crypto_error(format!("Sync JSON serialization failed: {error}")))?;
    if json.len() > max_plaintext_bytes {
        return Err(crypto_error("Sync plaintext exceeds the supported limit."));
    }
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(&json)
        .map_err(|error| crypto_error(format!("Sync compression failed: {error}")))?;
    finish_envelope(vault_key, aad, encoder)
}

/// Large objects must not allocate the entire plaintext before checking its
/// length. Buffer Serde's tiny writes but charge every byte before compression.
pub(crate) fn seal_streaming_json(
    vault_key: &[u8],
    aad: &[u8],
    value: &impl Serialize,
    limit: usize,
) -> Result<Vec<u8>, SyncError> {
    require_vault_key(vault_key)?;
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    let mut writer = std::io::BufWriter::with_capacity(
        64 * 1024,
        LimitedEncoder {
            encoder: &mut encoder,
            remaining: limit,
        },
    );
    serde_json::to_writer(&mut writer, value)
        .map_err(|error| crypto_error(format!("Sync JSON serialization failed: {error}")))?;
    writer
        .into_inner()
        .map_err(|error| crypto_error(format!("Sync compression failed: {error}")))?;
    finish_envelope(vault_key, aad, encoder)
}

struct LimitedEncoder<'a> {
    encoder: &'a mut GzEncoder<Vec<u8>>,
    remaining: usize,
}

impl Write for LimitedEncoder<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.remaining {
            return Err(std::io::Error::other(
                "Sync plaintext exceeds the supported limit.",
            ));
        }
        let written = self.encoder.write(bytes)?;
        self.remaining -= written;
        if self.encoder.get_ref().len() > MAX_SINGLE_OPERATION_BYTES {
            return Err(std::io::Error::other(
                "Sync compressed payload exceeds the supported limit.",
            ));
        }
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.encoder.flush()
    }
}

fn finish_envelope(
    vault_key: &[u8],
    aad: &[u8],
    encoder: GzEncoder<Vec<u8>>,
) -> Result<Vec<u8>, SyncError> {
    let compressed = encoder
        .finish()
        .map_err(|error| crypto_error(format!("Sync compression failed: {error}")))?;
    if compressed.len() > MAX_SINGLE_OPERATION_BYTES {
        return Err(crypto_error(
            "Sync compressed payload exceeds the supported limit.",
        ));
    }
    let nonce = generate_random_bytes::<NONCE_BYTES>();
    let cipher = XChaCha20Poly1305::new_from_slice(vault_key)
        .map_err(|_| crypto_error("Vault key has an invalid size."))?;
    let ciphertext = cipher
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: &compressed,
                aad,
            },
        )
        .map_err(|_| crypto_error("Sync encryption failed."))?;
    let mut envelope = Vec::with_capacity(ENVELOPE_MAGIC.len() + NONCE_BYTES + ciphertext.len());
    envelope.extend_from_slice(ENVELOPE_MAGIC);
    envelope.extend_from_slice(&nonce);
    envelope.extend_from_slice(&ciphertext);
    Ok(envelope)
}

pub fn open_json<T: DeserializeOwned>(
    vault_key: &[u8],
    aad: &[u8],
    envelope: &[u8],
) -> Result<T, SyncError> {
    open_json_with_limit(vault_key, aad, envelope, MAX_SINGLE_OPERATION_BYTES)
}

pub fn open_json_with_limit<T: DeserializeOwned>(
    vault_key: &[u8],
    aad: &[u8],
    envelope: &[u8],
    max_plaintext_bytes: usize,
) -> Result<T, SyncError> {
    let json = open_plaintext(vault_key, aad, envelope, max_plaintext_bytes)?;
    serde_json::from_slice(&json)
        .map_err(|error| crypto_error(format!("Sync JSON decoding failed: {error}")))
}

pub(crate) fn open_plaintext(
    vault_key: &[u8],
    aad: &[u8],
    envelope: &[u8],
    max_plaintext_bytes: usize,
) -> Result<Vec<u8>, SyncError> {
    require_vault_key(vault_key)?;
    let header_len = ENVELOPE_MAGIC.len() + NONCE_BYTES;
    if envelope.len() <= header_len || &envelope[..ENVELOPE_MAGIC.len()] != ENVELOPE_MAGIC {
        return Err(crypto_error("Sync envelope is invalid."));
    }
    let nonce = &envelope[ENVELOPE_MAGIC.len()..header_len];
    let ciphertext = &envelope[header_len..];
    let cipher = XChaCha20Poly1305::new_from_slice(vault_key)
        .map_err(|_| crypto_error("Vault key has an invalid size."))?;
    let compressed = cipher
        .decrypt(
            <&XNonce>::try_from(nonce)
                .map_err(|_| crypto_error("Sync envelope has an invalid nonce length."))?,
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| crypto_error("Sync envelope authentication failed."))?;
    let mut decoder = GzDecoder::new(compressed.as_slice());
    let mut json = Vec::new();
    decoder
        .by_ref()
        .take(max_plaintext_bytes.saturating_add(1) as u64)
        .read_to_end(&mut json)
        .map_err(|error| crypto_error(format!("Sync decompression failed: {error}")))?;
    if json.len() > max_plaintext_bytes {
        return Err(crypto_error(
            "Sync decompressed plaintext exceeds the supported limit.",
        ));
    }
    Ok(json)
}

fn wrap_with_master_password(
    vault_id: &str,
    vault_key: &[u8],
    master_password: &str,
) -> Result<PasswordKeySlotV1, SyncError> {
    require_master_password(master_password)?;
    let salt = generate_random_bytes::<SALT_BYTES>();
    let nonce = generate_random_bytes::<NONCE_BYTES>();
    let template = PasswordKeySlotV1 {
        memory_kib: ARGON2_MEMORY_KIB,
        time_cost: ARGON2_TIME_COST,
        parallelism: ARGON2_PARALLELISM,
        salt: URL_SAFE_NO_PAD.encode(salt),
        nonce: URL_SAFE_NO_PAD.encode(nonce),
        wrapped_vault_key: String::new(),
    };
    let mut key = derive_master_key(master_password, &salt, &template)?;
    let ciphertext = encrypt_key(&key, &nonce, vault_key, vault_key_aad(vault_id))?;
    key.zeroize();
    Ok(PasswordKeySlotV1 {
        wrapped_vault_key: URL_SAFE_NO_PAD.encode(ciphertext),
        ..template
    })
}

pub(crate) fn wrap_with_recovery_secret(
    vault_id: &str,
    vault_key: &[u8],
    recovery_secret: &[u8],
) -> Result<RecoveryKeySlotV1, SyncError> {
    let key = derive_recovery_key(vault_id, recovery_secret)?;
    let nonce = generate_random_bytes::<NONCE_BYTES>();
    let ciphertext = encrypt_key(&key, &nonce, vault_key, vault_key_aad(vault_id))?;
    Ok(RecoveryKeySlotV1 {
        nonce: URL_SAFE_NO_PAD.encode(nonce),
        wrapped_vault_key: URL_SAFE_NO_PAD.encode(ciphertext),
    })
}

fn derive_master_key(
    master_password: &str,
    salt: &[u8],
    slot: &PasswordKeySlotV1,
) -> Result<Zeroizing<Vec<u8>>, SyncError> {
    let params = Params::new(
        slot.memory_kib,
        slot.time_cost,
        slot.parallelism,
        Some(VAULT_KEY_BYTES),
    )
    .map_err(|error| crypto_error(format!("Argon2 parameters are invalid: {error}")))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut output = Zeroizing::new(vec![0_u8; VAULT_KEY_BYTES]);
    argon2
        .hash_password_into(master_password.as_bytes(), salt, &mut output)
        .map_err(|error| crypto_error(format!("Master password derivation failed: {error}")))?;
    Ok(output)
}

fn derive_recovery_key(
    vault_id: &str,
    recovery_secret: &[u8],
) -> Result<Zeroizing<Vec<u8>>, SyncError> {
    let hkdf = Hkdf::<Sha256>::new(Some(b"sona-sync-recovery-v1"), recovery_secret);
    let mut output = Zeroizing::new(vec![0_u8; VAULT_KEY_BYTES]);
    hkdf.expand(vault_id.as_bytes(), &mut output)
        .map_err(|_| crypto_error("Recovery key derivation failed."))?;
    Ok(output)
}

fn encrypt_key(
    key: &[u8],
    nonce: &[u8],
    plaintext: &[u8],
    aad: Vec<u8>,
) -> Result<Vec<u8>, SyncError> {
    let cipher = XChaCha20Poly1305::new_from_slice(key)
        .map_err(|_| crypto_error("Wrapping key has an invalid size."))?;
    cipher
        .encrypt(
            <&XNonce>::try_from(nonce)
                .map_err(|_| crypto_error("Wrapping key nonce has an invalid size."))?,
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| crypto_error("Vault key wrapping failed."))
}

fn decrypt_key(
    key: &[u8],
    nonce: &[u8],
    ciphertext: &[u8],
    aad: Vec<u8>,
) -> Result<Vec<u8>, SyncError> {
    let cipher = XChaCha20Poly1305::new_from_slice(key)
        .map_err(|_| crypto_error("Wrapping key has an invalid size."))?;
    cipher
        .decrypt(
            <&XNonce>::try_from(nonce)
                .map_err(|_| crypto_error("Wrapping key nonce has an invalid size."))?,
            Payload {
                msg: ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| crypto_error("Vault key could not be unlocked."))
}

const PAIRING_ENVELOPE_MAGIC: &str = "sonasync://v3?data=";
const CREDENTIAL_ENVELOPE_PREFIX: &str = "sc1:";

pub fn derive_credential_subkey(
    vault_key: &[u8],
    vault_id: &str,
) -> Result<Zeroizing<[u8; VAULT_KEY_BYTES]>, SyncError> {
    require_vault_key(vault_key)?;
    require_identifier(vault_id, "vault ID")?;
    let hkdf = Hkdf::<Sha256>::new(Some(b"sona-sync-credentials-v1"), vault_key);
    let mut output = Zeroizing::new([0_u8; VAULT_KEY_BYTES]);
    hkdf.expand(vault_id.as_bytes(), &mut *output)
        .map_err(|_| crypto_error("Credential subkey derivation failed."))?;
    Ok(output)
}

pub fn seal_credential_envelope(
    credential_subkey: &[u8; VAULT_KEY_BYTES],
    entity_id: &str,
    payload: &SyncedCredentialPayload,
) -> Result<String, SyncError> {
    if entity_id.trim().is_empty() {
        return Err(crypto_error("Credential entity ID must not be empty."));
    }
    let json = Zeroizing::new(
        serde_json::to_vec(payload)
            .map_err(|error| crypto_error(format!("Credential JSON encoding failed: {error}")))?,
    );
    let nonce = generate_random_bytes::<NONCE_BYTES>();
    let cipher = XChaCha20Poly1305::new_from_slice(credential_subkey)
        .map_err(|_| crypto_error("Credential subkey has an invalid size."))?;
    let aad = credential_envelope_aad(entity_id);
    let ciphertext = cipher
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: json.as_slice(),
                aad: &aad,
            },
        )
        .map_err(|_| crypto_error("Credential encryption failed."))?;
    let mut packed = Vec::with_capacity(NONCE_BYTES + ciphertext.len());
    packed.extend_from_slice(&nonce);
    packed.extend_from_slice(&ciphertext);
    Ok(format!(
        "{CREDENTIAL_ENVELOPE_PREFIX}{}",
        URL_SAFE_NO_PAD.encode(packed)
    ))
}

pub fn open_credential_envelope(
    credential_subkey: &[u8; VAULT_KEY_BYTES],
    entity_id: &str,
    envelope: &str,
) -> Result<SyncedCredentialPayload, SyncError> {
    let encoded = envelope
        .strip_prefix(CREDENTIAL_ENVELOPE_PREFIX)
        .ok_or_else(|| crypto_error("Credential envelope prefix is invalid."))?;
    let packed = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|_| crypto_error("Credential envelope encoding is invalid."))?;
    if packed.len() <= NONCE_BYTES {
        return Err(crypto_error("Credential envelope is truncated."));
    }
    let (nonce, ciphertext) = packed.split_at(NONCE_BYTES);
    let cipher = XChaCha20Poly1305::new_from_slice(credential_subkey)
        .map_err(|_| crypto_error("Credential subkey has an invalid size."))?;
    let aad = credential_envelope_aad(entity_id);
    let plaintext = Zeroizing::new(
        cipher
            .decrypt(
                <&XNonce>::try_from(nonce)
                    .map_err(|_| crypto_error("Credential nonce has an invalid size."))?,
                Payload {
                    msg: ciphertext,
                    aad: &aad,
                },
            )
            .map_err(|_| crypto_error("Credential envelope authentication failed."))?,
    );
    let payload: SyncedCredentialPayload = serde_json::from_slice(&plaintext)
        .map_err(|error| crypto_error(format!("Credential JSON decoding failed: {error}")))?;
    let expected_entity_id = payload.category.entity_id(payload.target_id.trim());
    if expected_entity_id != entity_id {
        return Err(crypto_error(format!(
            "Credential envelope identity mismatch for '{entity_id}'."
        )));
    }
    Ok(payload)
}

const DEVICE_PROFILE_MAGIC: &[u8] = b"SONADEV1";
const DEVICE_HEAD_MAGIC: &[u8] = b"SONAHDV1";
const VAULT_MANIFEST_MAGIC: &[u8] = b"SONAMFV1";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceProfilePayloadV1 {
    pub device_id: String,
    pub display_name: String,
    pub platform: SyncDevicePlatform,
    pub last_synced_at_ms: Option<u64>,
    #[serde(default)]
    pub app_version: Option<String>,
    #[serde(default)]
    pub revoked_at_ms: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceHeadV1 {
    pub device_id: String,
    #[serde(default)]
    pub latest_segment_sequence: Option<u64>,
    #[serde(default)]
    pub latest_checkpoint_sequence: Option<u64>,
    pub updated_at_ms: u64,
    #[serde(default)]
    pub revoked_at_ms: Option<u64>,
    #[serde(default)]
    pub observed_sequences: std::collections::BTreeMap<String, u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VaultManifestEntryV1 {
    #[serde(default)]
    pub latest_segment_sequence: Option<u64>,
    #[serde(default)]
    pub latest_checkpoint_sequence: Option<u64>,
    pub updated_at_ms: u64,
    #[serde(default)]
    pub revoked_at_ms: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VaultManifestV1 {
    pub vault_id: String,
    pub updated_at_ms: u64,
    #[serde(default)]
    pub devices: std::collections::BTreeMap<String, VaultManifestEntryV1>,
}

pub fn derive_device_registry_subkey(
    vault_key: &[u8],
    vault_id: &str,
) -> Result<Zeroizing<[u8; VAULT_KEY_BYTES]>, SyncError> {
    require_vault_key(vault_key)?;
    require_identifier(vault_id, "vault ID")?;
    let hkdf = Hkdf::<Sha256>::new(Some(b"sona-sync-device-registry-v1"), vault_key);
    let mut output = Zeroizing::new([0_u8; VAULT_KEY_BYTES]);
    hkdf.expand(vault_id.as_bytes(), &mut *output)
        .map_err(|_| crypto_error("Device registry subkey derivation failed."))?;
    Ok(output)
}

fn device_profile_aad(vault_id: &str, device_id: &str) -> Vec<u8> {
    format!("device-profile:{vault_id}:{device_id}").into_bytes()
}

fn device_head_aad(vault_id: &str, device_id: &str) -> Vec<u8> {
    format!("device-head:{vault_id}:{device_id}").into_bytes()
}

fn seal_registry_envelope<T: Serialize>(
    subkey: &[u8; VAULT_KEY_BYTES],
    magic: &[u8],
    aad: &[u8],
    payload: &T,
    label: &str,
) -> Result<Vec<u8>, SyncError> {
    let json = serde_json::to_vec(payload)
        .map_err(|error| crypto_error(format!("{label} JSON encoding failed: {error}")))?;
    let nonce = generate_random_bytes::<NONCE_BYTES>();
    let cipher = XChaCha20Poly1305::new_from_slice(subkey)
        .map_err(|_| crypto_error("Device registry subkey has an invalid size."))?;
    let ciphertext = cipher
        .encrypt(&XNonce::from(nonce), Payload { msg: &json, aad })
        .map_err(|_| crypto_error(format!("{label} encryption failed.")))?;
    let mut packed = Vec::with_capacity(magic.len() + NONCE_BYTES + ciphertext.len());
    packed.extend_from_slice(magic);
    packed.extend_from_slice(&nonce);
    packed.extend_from_slice(&ciphertext);
    Ok(packed)
}

fn open_registry_envelope<T: serde::de::DeserializeOwned>(
    subkey: &[u8; VAULT_KEY_BYTES],
    magic: &[u8],
    aad: &[u8],
    bytes: &[u8],
    label: &str,
) -> Result<T, SyncError> {
    let payload_bytes = bytes
        .strip_prefix(magic)
        .ok_or_else(|| crypto_error(format!("{label} magic header is invalid.")))?;
    if payload_bytes.len() <= NONCE_BYTES {
        return Err(crypto_error(format!("{label} envelope is truncated.")));
    }
    let (nonce, ciphertext) = payload_bytes.split_at(NONCE_BYTES);
    let cipher = XChaCha20Poly1305::new_from_slice(subkey)
        .map_err(|_| crypto_error("Device registry subkey has an invalid size."))?;
    let plaintext = cipher
        .decrypt(
            <&XNonce>::try_from(nonce)
                .map_err(|_| crypto_error(format!("{label} nonce has an invalid size.")))?,
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| crypto_error(format!("{label} authentication failed.")))?;
    serde_json::from_slice(&plaintext)
        .map_err(|error| crypto_error(format!("{label} JSON decoding failed: {error}")))
}

pub fn seal_device_profile(
    subkey: &[u8; VAULT_KEY_BYTES],
    vault_id: &str,
    payload: &DeviceProfilePayloadV1,
) -> Result<Vec<u8>, SyncError> {
    require_identifier(vault_id, "vault ID")?;
    require_identifier(&payload.device_id, "device ID")?;
    let aad = device_profile_aad(vault_id, &payload.device_id);
    seal_registry_envelope(
        subkey,
        DEVICE_PROFILE_MAGIC,
        &aad,
        payload,
        "Device profile",
    )
}

pub fn open_device_profile(
    subkey: &[u8; VAULT_KEY_BYTES],
    vault_id: &str,
    device_id: &str,
    bytes: &[u8],
) -> Result<DeviceProfilePayloadV1, SyncError> {
    let aad = device_profile_aad(vault_id, device_id);
    open_registry_envelope(subkey, DEVICE_PROFILE_MAGIC, &aad, bytes, "Device profile")
}

fn vault_manifest_aad(vault_id: &str) -> Vec<u8> {
    format!("vault-manifest:{vault_id}").into_bytes()
}

pub fn seal_vault_manifest(
    subkey: &[u8; VAULT_KEY_BYTES],
    vault_id: &str,
    payload: &VaultManifestV1,
) -> Result<Vec<u8>, SyncError> {
    require_identifier(vault_id, "vault ID")?;
    let aad = vault_manifest_aad(vault_id);
    seal_registry_envelope(
        subkey,
        VAULT_MANIFEST_MAGIC,
        &aad,
        payload,
        "Vault manifest",
    )
}

pub fn open_vault_manifest(
    subkey: &[u8; VAULT_KEY_BYTES],
    vault_id: &str,
    bytes: &[u8],
) -> Result<VaultManifestV1, SyncError> {
    require_identifier(vault_id, "vault ID")?;
    let aad = vault_manifest_aad(vault_id);
    open_registry_envelope(subkey, VAULT_MANIFEST_MAGIC, &aad, bytes, "Vault manifest")
}

pub fn seal_device_head(
    subkey: &[u8; VAULT_KEY_BYTES],
    vault_id: &str,
    payload: &DeviceHeadV1,
) -> Result<Vec<u8>, SyncError> {
    require_identifier(vault_id, "vault ID")?;
    require_identifier(&payload.device_id, "device ID")?;
    let aad = device_head_aad(vault_id, &payload.device_id);
    seal_registry_envelope(subkey, DEVICE_HEAD_MAGIC, &aad, payload, "Device head")
}

pub fn open_device_head(
    subkey: &[u8; VAULT_KEY_BYTES],
    vault_id: &str,
    device_id: &str,
    bytes: &[u8],
) -> Result<DeviceHeadV1, SyncError> {
    let aad = device_head_aad(vault_id, device_id);
    open_registry_envelope(subkey, DEVICE_HEAD_MAGIC, &aad, bytes, "Device head")
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PairingPayloadV3 {
    pub provider_id: String,
    pub provider_configuration: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_credential_b64: Option<String>,
    pub vault_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_key_b64: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct PairingEnvelopeV3 {
    v: u64,
    memory_kib: u32,
    time_cost: u32,
    parallelism: u32,
    salt: String,
    nonce: String,
    ciphertext: String,
}

pub fn generate_pairing_pin() -> String {
    let bytes = generate_random_bytes::<4>();
    let number = u32::from_le_bytes(bytes) % 1_000_000;
    format!("{number:06}")
}

fn normalize_pairing_secret(secret: &str) -> &str {
    let trimmed = secret.trim();
    if trimmed.len() == 6 && trimmed.chars().all(|ch| ch.is_ascii_digit()) {
        trimmed
    } else {
        secret
    }
}

pub fn encode_encrypted_pairing_token(
    payload: &PairingPayloadV3,
    secret: &str,
) -> Result<String, SyncError> {
    if secret.trim().is_empty() {
        return Err(crypto_error("Pairing PIN or password must not be empty."));
    }
    let effective_secret = normalize_pairing_secret(secret);
    let json = Zeroizing::new(
        serde_json::to_vec(payload)
            .map_err(|error| crypto_error(format!("Pairing payload encoding failed: {error}")))?,
    );
    let salt = generate_random_bytes::<SALT_BYTES>();
    let nonce = generate_random_bytes::<NONCE_BYTES>();
    let slot = PasswordKeySlotV1 {
        memory_kib: ARGON2_MEMORY_KIB,
        time_cost: ARGON2_TIME_COST,
        parallelism: ARGON2_PARALLELISM,
        salt: URL_SAFE_NO_PAD.encode(salt),
        nonce: URL_SAFE_NO_PAD.encode(nonce),
        wrapped_vault_key: String::new(),
    };
    let mut key = derive_master_key(effective_secret, &salt, &slot)?;
    let ciphertext = encrypt_key(&key, &nonce, &json, b"sona-sync/pairing/v3".to_vec())?;
    key.zeroize();
    let envelope = PairingEnvelopeV3 {
        v: 3,
        memory_kib: slot.memory_kib,
        time_cost: slot.time_cost,
        parallelism: slot.parallelism,
        salt: slot.salt,
        nonce: slot.nonce,
        ciphertext: URL_SAFE_NO_PAD.encode(ciphertext),
    };
    let encoded_envelope = serde_json::to_vec(&envelope)
        .map_err(|error| crypto_error(format!("Pairing envelope encoding failed: {error}")))?;
    Ok(format!(
        "{PAIRING_ENVELOPE_MAGIC}{}",
        URL_SAFE_NO_PAD.encode(encoded_envelope)
    ))
}

pub fn decode_encrypted_pairing_token(
    token: &str,
    secret: &str,
) -> Result<PairingPayloadV3, SyncError> {
    if secret.trim().is_empty() {
        return Err(crypto_error("Pairing PIN or password must not be empty."));
    }
    let trimmed = token.trim();
    let b64 = trimmed
        .strip_prefix(PAIRING_ENVELOPE_MAGIC)
        .ok_or_else(|| crypto_error("Pairing token is not a v3 encrypted token."))?;
    let envelope_bytes = URL_SAFE_NO_PAD
        .decode(b64)
        .map_err(|_| crypto_error("Pairing token encoding is invalid."))?;
    let envelope: PairingEnvelopeV3 = serde_json::from_slice(&envelope_bytes)
        .map_err(|error| crypto_error(format!("Pairing token metadata is invalid: {error}")))?;
    if envelope.v != 3 {
        return Err(crypto_error(format!(
            "Unsupported pairing token version: {}.",
            envelope.v
        )));
    }
    let slot = PasswordKeySlotV1 {
        memory_kib: envelope.memory_kib,
        time_cost: envelope.time_cost,
        parallelism: envelope.parallelism,
        salt: envelope.salt.clone(),
        nonce: envelope.nonce.clone(),
        wrapped_vault_key: String::new(),
    };
    validate_argon2_parameters(&slot)?;
    let salt = decode_exact(&envelope.salt, SALT_BYTES, "pairing salt")?;
    let nonce = decode_exact(&envelope.nonce, NONCE_BYTES, "pairing nonce")?;
    let ciphertext = decode(&envelope.ciphertext, "pairing ciphertext")?;
    let effective_secret = normalize_pairing_secret(secret);
    let mut key = derive_master_key(effective_secret, &salt, &slot)?;
    let plaintext = Zeroizing::new(decrypt_key(
        &key,
        &nonce,
        &ciphertext,
        b"sona-sync/pairing/v3".to_vec(),
    )?);
    key.zeroize();
    serde_json::from_slice(&plaintext)
        .map_err(|error| crypto_error(format!("Pairing payload decoding failed: {error}")))
}

fn credential_envelope_aad(entity_id: &str) -> Vec<u8> {
    format!("sona-sync/credential-envelope/v1/{entity_id}").into_bytes()
}

fn validate_header(header: &VaultHeaderV1) -> Result<(), SyncError> {
    if header.protocol_version != SYNC_PROTOCOL_VERSION
        && header.protocol_version != SYNC_LEGACY_PROTOCOL_VERSION_V3
    {
        return Err(SyncError::Protocol(format!(
            "Unsupported sync protocol version: {}.",
            header.protocol_version
        )));
    }
    require_identifier(&header.vault_id, "vault ID")
}

fn validate_argon2_parameters(slot: &PasswordKeySlotV1) -> Result<(), SyncError> {
    if slot.memory_kib != ARGON2_MEMORY_KIB
        || slot.time_cost != ARGON2_TIME_COST
        || slot.parallelism != ARGON2_PARALLELISM
    {
        return Err(crypto_error("Vault Argon2 parameters are unsupported."));
    }
    Ok(())
}

fn require_master_password(password: &str) -> Result<(), SyncError> {
    if password.is_empty() {
        return Err(crypto_error("Master password must not be empty."));
    }
    Ok(())
}

fn require_identifier(value: &str, label: &str) -> Result<(), SyncError> {
    if value.is_empty()
        || value == "."
        || value == ".."
        || value.contains('/')
        || value.contains('\\')
        || value.contains(':')
    {
        return Err(crypto_error(format!("Invalid {label}.")));
    }
    Ok(())
}

fn require_vault_key(vault_key: &[u8]) -> Result<(), SyncError> {
    if vault_key.len() == VAULT_KEY_BYTES {
        Ok(())
    } else {
        Err(crypto_error("Vault key has an invalid size."))
    }
}

fn validate_vault_key(key: Vec<u8>) -> Result<Zeroizing<Vec<u8>>, SyncError> {
    require_vault_key(&key)?;
    Ok(Zeroizing::new(key))
}

fn decode(value: &str, label: &str) -> Result<Vec<u8>, SyncError> {
    URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| crypto_error(format!("Vault {label} is invalid.")))
}

fn decode_exact(value: &str, length: usize, label: &str) -> Result<Vec<u8>, SyncError> {
    let decoded = decode(value, label)?;
    if decoded.len() != length {
        return Err(crypto_error(format!("Vault {label} has an invalid size.")));
    }
    Ok(decoded)
}

pub fn compute_vault_header_mac(
    vault_key: &[u8],
    header: &VaultHeaderV1,
) -> Result<String, SyncError> {
    require_vault_key(vault_key)?;
    let preset_json = serde_json::to_string(&header.preset)
        .map_err(|error| crypto_error(format!("Vault header preset encoding failed: {error}")))?;
    let info = format!(
        "{}:{}:{}",
        header.vault_id, header.protocol_version, preset_json
    );
    let hkdf = Hkdf::<Sha256>::new(Some(b"sona-sync-header-auth-v1"), vault_key);
    let mut mac = [0_u8; VAULT_KEY_BYTES];
    hkdf.expand(info.as_bytes(), &mut mac)
        .map_err(|_| crypto_error("Vault header MAC derivation failed."))?;
    Ok(URL_SAFE_NO_PAD.encode(mac))
}

pub fn verify_vault_header_mac(vault_key: &[u8], header: &VaultHeaderV1) -> Result<(), SyncError> {
    let Some(expected_b64) = header.header_mac.as_deref() else {
        return Ok(());
    };
    let expected = decode_exact(expected_b64, VAULT_KEY_BYTES, "header MAC")?;
    let computed_b64 = compute_vault_header_mac(vault_key, header)?;
    let computed = decode_exact(&computed_b64, VAULT_KEY_BYTES, "header MAC")?;
    let mut diff = 0_u8;
    for (a, b) in expected.iter().zip(computed.iter()) {
        diff |= a ^ b;
    }
    if diff != 0 {
        return Err(crypto_error("Vault header authentication failed."));
    }
    Ok(())
}

fn vault_key_aad(vault_id: &str) -> Vec<u8> {
    format!("sona-sync/vault-key/v1/{vault_id}").into_bytes()
}

fn crypto_error(message: impl Into<String>) -> SyncError {
    SyncError::Crypto(message.into())
}

#[cfg(test)]
mod streaming_tests {
    use super::*;

    #[test]
    fn streaming_json_charges_exact_plaintext_including_the_last_partial_buffer() {
        for n in [0, 65534, 65535, 131073] {
            let text = "x".repeat(n);
            let limit = n + 2; // quotes
            let key = [5; 32];
            let envelope = seal_streaming_json(&key, b"checkpoint", &text, limit).unwrap();
            let decoded: String =
                open_json_with_limit(&key, b"checkpoint", &envelope, limit).unwrap();
            assert_eq!(decoded, text);
            let err = seal_streaming_json(&key, b"checkpoint", &text, limit - 1).unwrap_err();
            assert!(matches!(err, SyncError::Crypto(msg) if msg.contains("plaintext exceeds")));
        }
    }
}
