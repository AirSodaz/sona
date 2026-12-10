use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD as BASE64_STANDARD, URL_SAFE_NO_PAD};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use rand::TryRng;
use rand::rngs::SysRng;
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sona_core::config::{
    CredentialStatus, LocalCredentialStorePort, extract_config_credentials, migrate_app_config,
    split_flat_app_config, unwrap_app_config_payload,
};
use sona_core::sync::{
    CredentialCategory, LocalCredentialRecord, SyncCredentialStorePort, SyncError,
    SyncedCredentialPayload,
};
use zeroize::Zeroizing;

use crate::ports::Database as DatabasePort;

pub const ENV_CREDENTIAL_MASTER_KEY: &str = "SONA_CREDENTIAL_MASTER_KEY";
pub const ENV_CREDENTIAL_KEY_HEX: &str = "SONA_CREDENTIAL_KEY_HEX";
const MASTER_KEY_BYTES: usize = 32;
const NONCE_BYTES: usize = 24;
const CREDENTIAL_SUBKEY_INFO: &[u8] = b"sona-local-credentials-v1";
const CREDENTIAL_MIGRATION_DONE_KEY: &str = "sona-credentials-migrated-v1";

/// `(entity_id, nonce, ciphertext)` row as stored in `local_credentials`.
type SealedRow = (String, Vec<u8>, Vec<u8>);

pub trait MasterKeyProvider: Send + Sync {
    fn load_or_create_master_key(&self) -> Result<[u8; 32], SyncError>;
    fn invalidate_cache(&self) {}
    fn delete_stored_master_key(&self) -> Result<(), SyncError> {
        Ok(())
    }
}

#[derive(Clone)]
pub struct StaticMasterKeyProvider(pub [u8; 32]);

impl Drop for StaticMasterKeyProvider {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.0.zeroize();
    }
}

impl std::fmt::Debug for StaticMasterKeyProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StaticMasterKeyProvider([REDACTED])")
    }
}

impl MasterKeyProvider for StaticMasterKeyProvider {
    fn load_or_create_master_key(&self) -> Result<[u8; 32], SyncError> {
        Ok(self.0)
    }
}

pub fn parse_master_key_str(raw: &str) -> Result<[u8; 32], SyncError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(SyncError::SecretStore(
            "Credential master key must not be empty.".to_string(),
        ));
    }

    let decoded = Zeroizing::new(
        if trimmed.len() == MASTER_KEY_BYTES * 2 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
            hex::decode(trimmed).map_err(|err| {
                SyncError::SecretStore(format!("Invalid hex credential master key: {err}"))
            })?
        } else if let Ok(bytes) = URL_SAFE_NO_PAD.decode(trimmed) {
            bytes
        } else if let Ok(bytes) = BASE64_STANDARD.decode(trimmed) {
            bytes
        } else {
            return Err(SyncError::SecretStore(
                "Credential master key must be 64 hex chars or base64 encoding of 32 bytes."
                    .to_string(),
            ));
        },
    );

    if decoded.len() != MASTER_KEY_BYTES {
        return Err(SyncError::SecretStore(format!(
            "Credential master key has invalid length {}; expected {MASTER_KEY_BYTES} bytes.",
            decoded.len()
        )));
    }
    let mut key = [0_u8; MASTER_KEY_BYTES];
    key.copy_from_slice(&decoded);
    Ok(key)
}

pub fn encode_master_key_hex(key: &[u8; 32]) -> String {
    hex::encode(key)
}

pub fn generate_random_master_key() -> Result<[u8; 32], SyncError> {
    let mut key = [0_u8; MASTER_KEY_BYTES];
    SysRng
        .try_fill_bytes(&mut key)
        .map_err(|err| SyncError::Crypto(format!("OS entropy generation failed: {err}")))?;
    Ok(key)
}

pub fn derive_keyring_account_id(app_data_dir: &Path) -> String {
    let resolved = canonicalize_best_effort(app_data_dir);
    let raw = resolved.to_string_lossy();
    #[cfg(windows)]
    let normalized = {
        let stripped = if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{unc}")
        } else if let Some(path) = raw.strip_prefix(r"\\?\") {
            path.to_string()
        } else {
            raw.into_owned()
        };
        stripped.to_ascii_lowercase()
    };
    #[cfg(not(windows))]
    let normalized = raw;
    let hash = hex::encode(Sha256::digest(normalized.as_bytes()));
    format!("master-key-{}", &hash[..16])
}

fn canonicalize_best_effort(path: &Path) -> std::path::PathBuf {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon;
    }
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut suffix = Vec::new();
    let mut cursor: Option<&Path> = Some(abs.as_path());
    while let Some(current) = cursor {
        if let Ok(canon) = std::fs::canonicalize(current) {
            let mut out = canon;
            for part in suffix.into_iter().rev() {
                out.push(part);
            }
            return out;
        }
        if let Some(name) = current.file_name() {
            suffix.push(name.to_os_string());
            cursor = current.parent();
        } else {
            break;
        }
    }
    abs
}

pub fn load_or_create_file_master_key(path: &Path) -> Result<[u8; 32], SyncError> {
    if path.exists() {
        let content = Zeroizing::new(fs::read_to_string(path).map_err(|err| {
            SyncError::SecretStore(format!(
                "Failed to read fallback credential master key '{}': {err}",
                path.display()
            ))
        })?);
        return parse_master_key_str(&content);
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            SyncError::SecretStore(format!(
                "Failed to create credential key directory '{}': {err}",
                parent.display()
            ))
        })?;
    }

    let key = Zeroizing::new(generate_random_master_key()?);
    let encoded = Zeroizing::new(encode_master_key_hex(&key));
    let tmp_path = path.with_extension(format!("key.tmp.{}", uuid::Uuid::new_v4()));
    write_restricted_key_file(&tmp_path, encoded.as_bytes())?;
    let publish_res = fs::hard_link(&tmp_path, path);
    match publish_res {
        Ok(()) => {
            let _ = fs::remove_file(&tmp_path);
            #[cfg(unix)]
            if let Some(parent) = path.parent()
                && let Ok(dir) = fs::File::open(parent)
            {
                let _ = dir.sync_all();
            }
            Ok(*key)
        }
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists || path.exists() => {
            let _ = fs::remove_file(&tmp_path);
            let existing = Zeroizing::new(fs::read_to_string(path).map_err(|read_err| {
                SyncError::SecretStore(format!(
                    "Failed to read concurrent fallback credential master key '{}': {read_err}",
                    path.display()
                ))
            })?);
            parse_master_key_str(&existing)
        }
        Err(err) if err.kind() == std::io::ErrorKind::Unsupported => {
            match fs::rename(&tmp_path, path) {
                Ok(()) => Ok(*key),
                Err(_) if path.exists() => {
                    let _ = fs::remove_file(&tmp_path);
                    let existing = Zeroizing::new(fs::read_to_string(path).map_err(|read_err| {
                        SyncError::SecretStore(format!(
                            "Failed to read concurrent fallback credential master key '{}': {read_err}",
                            path.display()
                        ))
                    })?);
                    parse_master_key_str(&existing)
                }
                Err(rename_err) => {
                    let _ = fs::remove_file(&tmp_path);
                    Err(SyncError::SecretStore(format!(
                        "Failed to finalize fallback credential master key '{}': {rename_err}",
                        path.display()
                    )))
                }
            }
        }
        Err(err) => {
            let _ = fs::remove_file(&tmp_path);
            Err(SyncError::SecretStore(format!(
                "Failed to finalize fallback credential master key '{}': {err}",
                path.display()
            )))
        }
    }
}

fn write_restricted_key_file(path: &Path, bytes: &[u8]) -> Result<(), SyncError> {
    use std::io::Write;
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;

        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(path)
            .map_err(|err| {
                SyncError::SecretStore(format!(
                    "Failed to create temporary credential key file '{}': {err}",
                    path.display()
                ))
            })?;
        if let Err(err) = file.write_all(bytes).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(SyncError::SecretStore(format!(
                "Failed to write temporary credential key file '{}': {err}",
                path.display()
            )));
        }
    }
    #[cfg(not(unix))]
    {
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)
            .map_err(|err| {
                SyncError::SecretStore(format!(
                    "Failed to create temporary credential key file '{}': {err}",
                    path.display()
                ))
            })?;
        if let Err(err) = file.write_all(bytes).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(SyncError::SecretStore(format!(
                "Failed to write temporary credential key file '{}': {err}",
                path.display()
            )));
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct SealedCredentialRow {
    pub entity_id: String,
    pub category: String,
    pub target_id: String,
    pub nonce: Vec<u8>,
    pub ciphertext: Vec<u8>,
    pub updated_at: i64,
}

pub struct SqliteLocalCredentialStore<D = crate::Database>
where
    D: DatabasePort,
{
    db: Arc<D>,
    key_provider: Arc<dyn MasterKeyProvider>,
}

impl<D> Clone for SqliteLocalCredentialStore<D>
where
    D: DatabasePort,
{
    fn clone(&self) -> Self {
        Self {
            db: Arc::clone(&self.db),
            key_provider: Arc::clone(&self.key_provider),
        }
    }
}

impl<D> SqliteLocalCredentialStore<D>
where
    D: DatabasePort,
{
    pub fn new(db: Arc<D>, key_provider: Arc<dyn MasterKeyProvider>) -> Self {
        Self { db, key_provider }
    }

    fn derive_subkey(&self) -> Result<Zeroizing<[u8; MASTER_KEY_BYTES]>, SyncError> {
        let master = Zeroizing::new(self.key_provider.load_or_create_master_key()?);
        let hkdf = Hkdf::<Sha256>::new(None, &*master);
        let mut subkey = Zeroizing::new([0_u8; MASTER_KEY_BYTES]);
        hkdf.expand(CREDENTIAL_SUBKEY_INFO, &mut *subkey)
            .map_err(|_| SyncError::Crypto("Local credential subkey derivation failed.".into()))?;
        Ok(subkey)
    }

    fn seal_payload_with_subkey(
        subkey: &[u8; MASTER_KEY_BYTES],
        entity_id: &str,
        payload: &SyncedCredentialPayload,
    ) -> Result<([u8; NONCE_BYTES], Vec<u8>), SyncError> {
        let cipher = XChaCha20Poly1305::new_from_slice(subkey)
            .map_err(|_| SyncError::Crypto("Invalid local credential cipher key length.".into()))?;
        let mut nonce = [0_u8; NONCE_BYTES];
        SysRng.try_fill_bytes(&mut nonce).map_err(|err| {
            SyncError::Crypto(format!("Failed to generate credential nonce: {err}"))
        })?;
        let plaintext =
            Zeroizing::new(serde_json::to_vec(payload).map_err(|err| {
                SyncError::Crypto(format!("Credential JSON encode failed: {err}"))
            })?);
        let aad = credential_aad(entity_id);
        let ciphertext = cipher
            .encrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: plaintext.as_slice(),
                    aad: &aad,
                },
            )
            .map_err(|_| SyncError::Crypto("Failed to encrypt local credential.".into()))?;
        Ok((nonce, ciphertext))
    }

    pub fn prepare_subkey_for_snapshot(
        &self,
        extracted: &[LocalCredentialRecord],
    ) -> Result<Option<Zeroizing<[u8; MASTER_KEY_BYTES]>>, SyncError> {
        if extracted.is_empty() && !self.has_any_sealed_credentials_sync()? {
            return Ok(None);
        }
        Ok(Some(self.derive_subkey()?))
    }

    pub fn open_payload_with_subkey(
        subkey: &[u8; MASTER_KEY_BYTES],
        entity_id: &str,
        nonce: &[u8],
        ciphertext: &[u8],
    ) -> Result<SyncedCredentialPayload, SyncError> {
        let cipher = XChaCha20Poly1305::new_from_slice(subkey)
            .map_err(|_| SyncError::Crypto("Invalid local credential cipher key length.".into()))?;
        let xnonce = <&XNonce>::try_from(nonce)
            .map_err(|_| SyncError::Crypto("Invalid local credential nonce length.".into()))?;
        let aad = credential_aad(entity_id);
        let plaintext = Zeroizing::new(
            cipher
                .decrypt(
                    xnonce,
                    Payload {
                        msg: ciphertext,
                        aad: &aad,
                    },
                )
                .map_err(|_| {
                    SyncError::Crypto(format!("Failed to decrypt local credential '{entity_id}'."))
                })?,
        );
        let payload: SyncedCredentialPayload =
            serde_json::from_slice(&plaintext).map_err(|err| {
                SyncError::Crypto(format!(
                    "Failed to decode local credential '{entity_id}': {err}"
                ))
            })?;
        let expected_entity_id = payload.category.entity_id(payload.target_id.trim());
        if expected_entity_id != entity_id {
            return Err(SyncError::Crypto(format!(
                "Credential payload identity mismatch for '{entity_id}'."
            )));
        }
        Ok(payload)
    }

    fn load_sealed_rows(&self) -> Result<Vec<SealedRow>, SyncError> {
        self.db
            .with_connection(|conn| {
                let mut stmt = conn.prepare(
                    "SELECT entity_id, nonce, ciphertext
                     FROM local_credentials
                     ORDER BY entity_id ASC",
                )?;
                let mut rows = Vec::new();
                let mut iter = stmt.query([])?;
                while let Some(row) = iter.next()? {
                    rows.push((row.get(0)?, row.get(1)?, row.get(2)?));
                }
                Ok(rows)
            })
            .map_err(|err| SyncError::LocalRepository(err.to_string()))
    }

    pub fn list_records_sync(&self) -> Result<Vec<LocalCredentialRecord>, SyncError> {
        let rows = self.load_sealed_rows()?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }

        let subkey = self.derive_subkey()?;
        let mut records = Vec::with_capacity(rows.len());
        for (entity_id, nonce, ciphertext) in rows {
            let payload = Self::open_payload_with_subkey(&subkey, &entity_id, &nonce, &ciphertext)?;
            records.push(LocalCredentialRecord { entity_id, payload });
        }
        Ok(records)
    }

    /// Lenient listing inside an existing SQLite transaction using a pre-derived subkey.
    pub fn list_records_with_failures_in_tx(
        tx: &rusqlite::Transaction<'_>,
        subkey: Option<&[u8; MASTER_KEY_BYTES]>,
    ) -> Result<(Vec<LocalCredentialRecord>, Vec<String>), SyncError> {
        let mut stmt = tx
            .prepare(
                "SELECT entity_id, nonce, ciphertext
                 FROM local_credentials
                 ORDER BY entity_id",
            )
            .map_err(|err| SyncError::LocalRepository(err.to_string()))?;
        let mut rows = Vec::new();
        let mut iter = stmt
            .query([])
            .map_err(|err| SyncError::LocalRepository(err.to_string()))?;
        while let Some(row) = iter
            .next()
            .map_err(|err| SyncError::LocalRepository(err.to_string()))?
        {
            rows.push((
                row.get::<_, String>(0)
                    .map_err(|err| SyncError::LocalRepository(err.to_string()))?,
                row.get::<_, Vec<u8>>(1)
                    .map_err(|err| SyncError::LocalRepository(err.to_string()))?,
                row.get::<_, Vec<u8>>(2)
                    .map_err(|err| SyncError::LocalRepository(err.to_string()))?,
            ));
        }
        if rows.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let Some(subkey) = subkey else {
            return Err(SyncError::SecretStore(
                "Credential subkey is required to decrypt local credentials.".to_string(),
            ));
        };
        let mut records = Vec::with_capacity(rows.len());
        let mut failures = Vec::new();
        for (entity_id, nonce, ciphertext) in rows {
            match Self::open_payload_with_subkey(subkey, &entity_id, &nonce, &ciphertext) {
                Ok(payload) => records.push(LocalCredentialRecord { entity_id, payload }),
                Err(err) => {
                    log::error!(
                        "[Credentials] Skipping undecryptable credential row '{entity_id}': {err}"
                    );
                    failures.push(entity_id);
                }
            }
        }
        Ok((records, failures))
    }

    /// Lenient listing for UI-facing callers: rows that cannot be decrypted are reported as
    /// failures instead of aborting the whole listing. Master-key failures still return `Err`.
    pub fn list_records_with_failures_sync(
        &self,
    ) -> Result<(Vec<LocalCredentialRecord>, Vec<String>), SyncError> {
        let rows = self.load_sealed_rows()?;
        if rows.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }

        let subkey = self.derive_subkey()?;
        let mut records = Vec::with_capacity(rows.len());
        let mut failures = Vec::new();
        for (entity_id, nonce, ciphertext) in rows {
            match Self::open_payload_with_subkey(&subkey, &entity_id, &nonce, &ciphertext) {
                Ok(payload) => records.push(LocalCredentialRecord { entity_id, payload }),
                Err(err) => {
                    log::error!(
                        "[Credentials] Skipping undecryptable credential row '{entity_id}': {err}"
                    );
                    failures.push(entity_id);
                }
            }
        }
        Ok((records, failures))
    }

    pub fn list_statuses_sync(&self) -> Result<Vec<CredentialStatus>, SyncError> {
        let records = self.list_records_sync()?;
        Ok(records.into_iter().map(status_from_record).collect())
    }

    pub fn list_statuses_with_failures_sync(
        &self,
    ) -> Result<(Vec<CredentialStatus>, Vec<String>), SyncError> {
        let (records, failures) = self.list_records_with_failures_sync()?;
        Ok((
            records.into_iter().map(status_from_record).collect(),
            failures,
        ))
    }

    /// Atomically applies an extracted credential snapshot inside the caller's transaction:
    /// upserts/deletes every extracted record, then deletes rows the predicate selects.
    /// Rows that cannot be decrypted are never deleted.
    pub fn apply_extracted_snapshot_in_tx(
        &self,
        tx: &rusqlite::Transaction<'_>,
        extracted: &[LocalCredentialRecord],
        should_delete: &dyn Fn(&CredentialStatus) -> bool,
    ) -> Result<(), SyncError> {
        let has_rows: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM local_credentials LIMIT 1)",
                [],
                |row| row.get(0),
            )
            .map_err(|err| SyncError::LocalRepository(err.to_string()))?;
        if extracted.is_empty() && !has_rows {
            return Ok(());
        }
        let subkey = self.derive_subkey()?;
        Self::apply_extracted_snapshot_in_tx_with_subkey(
            tx,
            Some(&*subkey),
            extracted,
            should_delete,
        )
    }

    pub fn apply_extracted_snapshot_in_tx_with_subkey(
        tx: &rusqlite::Transaction<'_>,
        subkey: Option<&[u8; MASTER_KEY_BYTES]>,
        extracted: &[LocalCredentialRecord],
        should_delete: &dyn Fn(&CredentialStatus) -> bool,
    ) -> Result<(), SyncError> {
        let has_rows: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM local_credentials LIMIT 1)",
                [],
                |row| row.get(0),
            )
            .map_err(|err| SyncError::LocalRepository(err.to_string()))?;
        if extracted.is_empty() && !has_rows {
            return Ok(());
        }
        let Some(subkey) = subkey else {
            return Err(SyncError::SecretStore(
                "Credential subkey is required to apply credential snapshot.".to_string(),
            ));
        };
        Self::apply_extracted_snapshot_in_tx_with_subkey_inner(tx, subkey, extracted, should_delete)
    }

    fn apply_extracted_snapshot_in_tx_with_subkey_inner(
        tx: &rusqlite::Transaction<'_>,
        subkey: &[u8; MASTER_KEY_BYTES],
        extracted: &[LocalCredentialRecord],
        should_delete: &dyn Fn(&CredentialStatus) -> bool,
    ) -> Result<(), SyncError> {
        let mut handled: BTreeSet<String> = BTreeSet::new();
        for record in extracted {
            match Self::seal_record_with_subkey(subkey, record)? {
                Some(row) => {
                    upsert_sealed_row_in_tx(tx, &row)
                        .map_err(|err| SyncError::LocalRepository(err.to_string()))?;
                    handled.insert(row.entity_id);
                }
                None => {
                    let target_id = record.payload.target_id.trim();
                    if !target_id.is_empty() {
                        let entity_id = record.payload.category.entity_id(target_id);
                        tx.execute(
                            "DELETE FROM local_credentials WHERE entity_id = ?1",
                            [&entity_id],
                        )
                        .map_err(|err| SyncError::LocalRepository(err.to_string()))?;
                        handled.insert(entity_id);
                    }
                    if !record.entity_id.trim().is_empty() {
                        handled.insert(record.entity_id.clone());
                    }
                }
            }
        }

        let rows: Vec<(String, Vec<u8>, Vec<u8>)> = {
            let mut stmt = tx
                .prepare(
                    "SELECT entity_id, nonce, ciphertext
                     FROM local_credentials
                     ORDER BY entity_id ASC",
                )
                .map_err(|err| SyncError::LocalRepository(err.to_string()))?;
            let mut rows = Vec::new();
            let mut iter = stmt
                .query([])
                .map_err(|err| SyncError::LocalRepository(err.to_string()))?;
            while let Some(row) = iter
                .next()
                .map_err(|err| SyncError::LocalRepository(err.to_string()))?
            {
                rows.push(
                    row.get(0)
                        .and_then(|a| row.get(1).map(|b| (a, b)))
                        .and_then(|(a, b)| row.get(2).map(|c| (a, b, c)))
                        .map_err(|err| SyncError::LocalRepository(err.to_string()))?,
                );
            }
            rows
        };

        for (entity_id, nonce, ciphertext) in rows {
            if handled.contains(&entity_id) {
                continue;
            }
            let payload = Self::open_payload_with_subkey(subkey, &entity_id, &nonce, &ciphertext);
            let payload = match payload {
                Ok(payload) => payload,
                Err(err) => {
                    log::error!(
                        "[Credentials] Skipping undecryptable credential row '{entity_id}' during prune: {err}"
                    );
                    continue;
                }
            };
            let status = status_from_record(LocalCredentialRecord {
                entity_id: entity_id.clone(),
                payload,
            });
            if should_delete(&status) {
                tx.execute(
                    "DELETE FROM local_credentials WHERE entity_id = ?1",
                    [&entity_id],
                )
                .map_err(|err| SyncError::LocalRepository(err.to_string()))?;
            }
        }
        Ok(())
    }

    pub fn get_fields_sync(
        &self,
        category: CredentialCategory,
        target_id: &str,
    ) -> Result<Option<BTreeMap<String, String>>, SyncError> {
        let trimmed = target_id.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let entity_id = category.entity_id(trimmed);
        let row: Option<(Vec<u8>, Vec<u8>)> = self
            .db
            .with_connection(|conn| {
                conn.query_row(
                    "SELECT nonce, ciphertext FROM local_credentials WHERE entity_id = ?1",
                    [&entity_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(crate::DatabaseError::QueryError)
            })
            .map_err(|err| SyncError::LocalRepository(err.to_string()))?;

        let Some((nonce, ciphertext)) = row else {
            return Ok(None);
        };
        let subkey = self.derive_subkey()?;
        let payload = Self::open_payload_with_subkey(&subkey, &entity_id, &nonce, &ciphertext)?;
        Ok(Some(payload.fields))
    }

    pub fn set_fields_sync(
        &self,
        category: CredentialCategory,
        target_id: &str,
        fields: BTreeMap<String, String>,
        updated_at_ms: u64,
    ) -> Result<CredentialStatus, SyncError> {
        let trimmed = target_id.trim();
        if trimmed.is_empty() {
            return Err(SyncError::LocalRepository(
                "Credential targetId must not be empty.".to_string(),
            ));
        }
        let cleaned = clean_fields(fields);
        let entity_id = category.entity_id(trimmed);
        if cleaned.is_empty() {
            self.delete_sync(&entity_id)?;
            return Ok(CredentialStatus {
                entity_id,
                category,
                target_id: trimmed.to_string(),
                configured: false,
                field_keys: Vec::new(),
                updated_at_ms,
            });
        }

        let record = LocalCredentialRecord {
            entity_id: entity_id.clone(),
            payload: SyncedCredentialPayload {
                category,
                target_id: trimmed.to_string(),
                fields: cleaned.clone(),
                updated_at_ms,
            },
        };
        self.upsert_record_sync(&record)?;
        Ok(CredentialStatus {
            entity_id,
            category,
            target_id: trimmed.to_string(),
            configured: true,
            field_keys: cleaned.keys().cloned().collect(),
            updated_at_ms,
        })
    }

    pub fn seal_record_with_subkey(
        subkey: &[u8; MASTER_KEY_BYTES],
        record: &LocalCredentialRecord,
    ) -> Result<Option<SealedCredentialRow>, SyncError> {
        let target_id = record.payload.target_id.trim();
        if target_id.is_empty() {
            return Ok(None);
        }
        let cleaned = clean_fields(record.payload.fields.clone());
        let expected_entity_id = record.payload.category.entity_id(target_id);
        if !record.entity_id.trim().is_empty() && record.entity_id.trim() != expected_entity_id {
            return Err(SyncError::LocalRepository(format!(
                "Credential entityId '{}' does not match canonical '{expected_entity_id}'.",
                record.entity_id
            )));
        }
        let entity_id = expected_entity_id;
        if cleaned.is_empty() {
            return Ok(None);
        }

        let normalized_payload = SyncedCredentialPayload {
            category: record.payload.category,
            target_id: target_id.to_string(),
            fields: cleaned,
            updated_at_ms: record.payload.updated_at_ms,
        };
        let category_str = serialize_category(normalized_payload.category).to_string();
        let (nonce, ciphertext) =
            Self::seal_payload_with_subkey(subkey, &entity_id, &normalized_payload)?;
        let updated_at_i64 = i64::try_from(normalized_payload.updated_at_ms).unwrap_or(i64::MAX);

        Ok(Some(SealedCredentialRow {
            entity_id,
            category: category_str,
            target_id: normalized_payload.target_id,
            nonce: nonce.to_vec(),
            ciphertext,
            updated_at: updated_at_i64,
        }))
    }

    pub fn seal_record(
        &self,
        record: &LocalCredentialRecord,
    ) -> Result<Option<SealedCredentialRow>, SyncError> {
        let subkey = self.derive_subkey()?;
        Self::seal_record_with_subkey(&subkey, record)
    }

    pub fn seal_records(
        &self,
        records: &[LocalCredentialRecord],
    ) -> Result<Vec<SealedCredentialRow>, SyncError> {
        let mut by_entity = BTreeMap::new();
        for record in records {
            if let Some(row) = self.seal_record(record)? {
                by_entity.insert(row.entity_id.clone(), row);
            }
        }
        Ok(by_entity.into_values().collect())
    }

    /// Applies backup-restore credential semantics inside the caller's transaction.
    ///
    /// Portable categories (`llm_provider`, `llm_model`, `asr_online`, `media_server`) whose
    /// entity id is no longer referenced by the restored portable config are purged as orphans,
    /// whether or not `restore` is set. When `restore` is true, sealed rows are upserted, but a
    /// portable row is skipped unless the restored portable config still carries its entity id.
    /// Non-portable categories (`asr_batch`, `asr_streaming`, `http_api_server`) are always kept
    /// and always restored.
    pub fn apply_restore_credentials_in_tx(
        tx: &rusqlite::Transaction<'_>,
        sealed: &[SealedCredentialRow],
        restore: bool,
    ) -> Result<(), crate::DatabaseError> {
        let portable = crate::config_store::layered::load_portable_or_default_in_tx(tx)?;
        let keep = sona_core::config::portable_credential_entity_ids(&portable);

        let existing: Vec<(String, String)> = {
            let mut stmt =
                tx.prepare("SELECT entity_id, category FROM local_credentials ORDER BY entity_id")?;
            let mut rows = Vec::new();
            let mut iter = stmt.query([])?;
            while let Some(row) = iter.next()? {
                rows.push((row.get(0)?, row.get(1)?));
            }
            rows
        };
        for (entity_id, category) in existing {
            if is_portable_credential_category(&category) && !keep.contains(&entity_id) {
                tx.execute(
                    "DELETE FROM local_credentials WHERE entity_id = ?1",
                    [&entity_id],
                )?;
            }
        }

        if !restore {
            return Ok(());
        }

        for row in sealed {
            if is_portable_credential_category(&row.category) && !keep.contains(&row.entity_id) {
                log::warn!(
                    "[Credentials] Skipping restored credential '{}': the restored portable config has no matching entity.",
                    row.entity_id
                );
                continue;
            }
            upsert_sealed_row_in_tx(tx, row)?;
        }
        Ok(())
    }

    pub fn upsert_record_sync(&self, record: &LocalCredentialRecord) -> Result<bool, SyncError> {
        let Some(row) = self.seal_record(record)? else {
            let target_id = record.payload.target_id.trim();
            if !target_id.is_empty() {
                let entity_id = record.payload.category.entity_id(target_id);
                self.delete_sync(&entity_id)?;
            }
            return Ok(false);
        };

        self.db
            .with_rw_transaction(|tx| upsert_sealed_row_in_tx(tx, &row))
            .map_err(|err| SyncError::LocalRepository(err.to_string()))?;

        Ok(true)
    }

    pub fn delete_sync(&self, entity_id: &str) -> Result<(), SyncError> {
        self.db
            .with_rw_transaction(|tx| {
                tx.execute(
                    "DELETE FROM local_credentials WHERE entity_id = ?1",
                    [entity_id],
                )?;
                Ok(())
            })
            .map_err(|err| SyncError::LocalRepository(err.to_string()))?;
        Ok(())
    }

    pub fn has_any_sealed_credentials_sync(&self) -> Result<bool, SyncError> {
        has_any_local_credentials_in_db(self.db.as_ref())
            .map_err(|err| SyncError::LocalRepository(err.to_string()))
    }

    /// Crash-safe one-time atomic migration of legacy plaintext credentials from `app_config`
    /// into encrypted `local_credentials`:
    /// 1. Executes inside a single `BEGIN IMMEDIATE` write transaction.
    /// 2. Persists, merges missing multi-fields into any pre-existing row, and verifies readback
    ///    of every record in `local_credentials` BEFORE clearing secrets from `app_config`.
    /// 3. Rewrites `app_config` shadow cleanly without secrets and records completion in `app_settings`.
    pub fn migrate_legacy_app_config_credentials_sync(
        &self,
        updated_at_ms: u64,
    ) -> Result<usize, SyncError> {
        let updated_at_i64 = i64::try_from(updated_at_ms).unwrap_or(i64::MAX);
        let preflight = self
            .db
            .with_connection(|conn| {
                if is_migration_done_conn(conn)? {
                    return Ok(None);
                }
                let legacy_row = conn
                    .query_row(
                        "SELECT config, http_server_api_key FROM app_config WHERE id = 1",
                        [],
                        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                    )
                    .optional()?;
                Ok(Some(legacy_row))
            })
            .map_err(|err| SyncError::LocalRepository(err.to_string()))?;

        let Some(legacy_row) = preflight else {
            return Ok(0);
        };

        let extracted_records = if let Some((ref raw_json, ref col_http_api_key)) = legacy_row {
            let val = serde_json::from_str::<Value>(raw_json)
                .map_err(|err| SyncError::LocalRepository(err.to_string()))?;
            let mut records = extract_config_credentials(&val, updated_at_ms);
            let trimmed_col_key = col_http_api_key.trim();
            if !trimmed_col_key.is_empty()
                && !records
                    .iter()
                    .any(|r| r.entity_id == "http_api_server::default")
            {
                records.push(LocalCredentialRecord {
                    entity_id: "http_api_server::default".to_string(),
                    payload: SyncedCredentialPayload {
                        category: CredentialCategory::HttpApiServer,
                        target_id: "default".to_string(),
                        fields: BTreeMap::from([(
                            "apiKey".to_string(),
                            trimmed_col_key.to_string(),
                        )]),
                        updated_at_ms,
                    },
                });
            }
            records
        } else {
            Vec::new()
        };

        // Pre-derive the master/subkey OUTSIDE the write transaction so keyring IPC and
        // `existing_credentials_check` never run while holding `BEGIN IMMEDIATE`.
        let subkey = if !extracted_records.is_empty() {
            Some(self.derive_subkey()?)
        } else {
            None
        };

        self.db
            .with_rw_transaction(|tx| {
                if is_migration_done_conn(tx)? {
                    return Ok(0);
                }

                let legacy_row = tx
                    .query_row(
                        "SELECT config, http_server_api_key FROM app_config WHERE id = 1",
                        [],
                        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                    )
                    .optional()?;

                let mut migrated_count = 0usize;
                if let Some((raw_json, col_http_api_key)) = legacy_row {
                    let val = serde_json::from_str::<Value>(&raw_json)?;
                    let mut records = extract_config_credentials(&val, updated_at_ms);
                    let trimmed_col_key = col_http_api_key.trim();
                    if !trimmed_col_key.is_empty()
                        && !records
                            .iter()
                            .any(|r| r.entity_id == "http_api_server::default")
                    {
                        records.push(LocalCredentialRecord {
                            entity_id: "http_api_server::default".to_string(),
                            payload: SyncedCredentialPayload {
                                category: CredentialCategory::HttpApiServer,
                                target_id: "default".to_string(),
                                fields: BTreeMap::from([(
                                    "apiKey".to_string(),
                                    trimmed_col_key.to_string(),
                                )]),
                                updated_at_ms,
                            },
                        });
                    }

                    if !records.is_empty() {
                        let subkey = subkey.as_ref().ok_or_else(|| {
                            crate::DatabaseError::Internal(
                                "Credential subkey missing during legacy credential migration."
                                    .to_string(),
                            )
                        })?;
                        for mut record in records {
                            let existing_row: Option<(Vec<u8>, Vec<u8>)> = tx
                                .query_row(
                                    "SELECT nonce, ciphertext FROM local_credentials WHERE entity_id = ?1",
                                    [&record.entity_id],
                                    |row| Ok((row.get(0)?, row.get(1)?)),
                                )
                                .optional()?;
                            if let Some((nonce, ciphertext)) = existing_row {
                                let existing_payload = Self::open_payload_with_subkey(
                                    subkey,
                                    &record.entity_id,
                                    &nonce,
                                    &ciphertext,
                                )
                                .map_err(|err| crate::DatabaseError::Internal(err.to_string()))?;
                                let mut merged_fields = existing_payload.fields.clone();
                                for (k, v) in record.payload.fields {
                                    merged_fields.entry(k).or_insert(v);
                                }
                                if merged_fields == existing_payload.fields {
                                    continue;
                                }
                                record.payload.fields = merged_fields;
                            }

                            let Some(sealed) = Self::seal_record_with_subkey(subkey, &record)
                                .map_err(|err| crate::DatabaseError::Internal(err.to_string()))?
                            else {
                                continue;
                            };
                            upsert_sealed_row_in_tx(tx, &sealed)?;
                            let (stored_nonce, stored_cipher): (Vec<u8>, Vec<u8>) = tx.query_row(
                                "SELECT nonce, ciphertext FROM local_credentials WHERE entity_id = ?1",
                                [&sealed.entity_id],
                                |row| Ok((row.get(0)?, row.get(1)?)),
                            )?;
                            let verified = Self::open_payload_with_subkey(
                                subkey,
                                &sealed.entity_id,
                                &stored_nonce,
                                &stored_cipher,
                            )
                            .map_err(|err| crate::DatabaseError::Internal(err.to_string()))?;
                            if verified.fields != record.payload.fields {
                                return Err(crate::DatabaseError::Internal(format!(
                                    "Credential verification failed after migrating '{}'.",
                                    record.entity_id
                                )));
                            }
                            migrated_count += 1;
                        }
                    }

                    let existing_portable = crate::config_store::layered::load_portable_in_tx(tx)?;
                    let existing_device = crate::config_store::layered::load_device_in_tx(tx)?;
                    let (portable, device) = match (existing_portable, existing_device) {
                        (Some(p), Some(d)) => (p, d),
                        (maybe_p, maybe_d) => {
                            let unwrapped = unwrap_app_config_payload(&val);
                            let (split_p, split_d) = match split_flat_app_config(unwrapped) {
                                Ok(pair) => pair,
                                Err(_) => {
                                    let migrated = migrate_app_config(
                                        Some(unwrapped.clone()),
                                        "Migrated Rules".to_string(),
                                    );
                                    split_flat_app_config(&migrated.config).map_err(|err| {
                                        crate::DatabaseError::Internal(format!(
                                            "Failed to split legacy app_config during credential migration: {err}"
                                        ))
                                    })?
                                }
                            };
                            (maybe_p.unwrap_or(split_p), maybe_d.unwrap_or(split_d))
                        }
                    };
                    crate::config_store::layered::save_portable_in_tx(
                        tx,
                        &portable,
                        updated_at_i64,
                    )?;
                    crate::config_store::layered::save_device_in_tx(tx, &device, updated_at_i64)?;
                    crate::config_store::layered::sync_shadow_from_layered_in_tx(
                        tx,
                        &portable,
                        &device,
                        updated_at_i64,
                        Some(&[]),
                    )?;
                }

                mark_migration_done_conn(tx)?;
                Ok(migrated_count)
            })
            .map_err(|err| SyncError::LocalRepository(err.to_string()))
    }
}

#[async_trait]
impl<D> LocalCredentialStorePort for SqliteLocalCredentialStore<D>
where
    D: DatabasePort + 'static,
{
    async fn list_statuses(&self) -> Result<Vec<CredentialStatus>, SyncError> {
        self.list_statuses_sync()
    }

    async fn list_records(&self) -> Result<Vec<LocalCredentialRecord>, SyncError> {
        self.list_records_sync()
    }

    async fn get_fields(
        &self,
        category: CredentialCategory,
        target_id: &str,
    ) -> Result<Option<BTreeMap<String, String>>, SyncError> {
        self.get_fields_sync(category, target_id)
    }

    async fn set_fields(
        &self,
        category: CredentialCategory,
        target_id: &str,
        fields: BTreeMap<String, String>,
        updated_at_ms: u64,
    ) -> Result<(), SyncError> {
        self.set_fields_sync(category, target_id, fields, updated_at_ms)
            .map(|_| ())
    }

    async fn upsert_record(&self, record: &LocalCredentialRecord) -> Result<bool, SyncError> {
        self.upsert_record_sync(record)
    }

    async fn delete(&self, entity_id: &str) -> Result<(), SyncError> {
        self.delete_sync(entity_id)
    }
}

#[async_trait]
impl<D> SyncCredentialStorePort for SqliteLocalCredentialStore<D>
where
    D: DatabasePort + 'static,
{
    async fn list_local_credentials(&self) -> Result<Vec<LocalCredentialRecord>, SyncError> {
        self.list_records_sync()
    }

    async fn list_local_credentials_lenient(
        &self,
    ) -> Result<(Vec<LocalCredentialRecord>, Vec<String>), SyncError> {
        self.list_records_with_failures_sync()
    }

    async fn upsert_local_credential(
        &self,
        record: &LocalCredentialRecord,
    ) -> Result<bool, SyncError> {
        self.upsert_record_sync(record)
    }

    async fn delete_local_credential(&self, entity_id: &str) -> Result<(), SyncError> {
        self.delete_sync(entity_id)
    }
}

pub fn has_any_local_credentials_in_db<D: DatabasePort>(
    db: &D,
) -> Result<bool, crate::DatabaseError> {
    db.with_connection(|conn| {
        let has_rows: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM local_credentials LIMIT 1)",
            [],
            |row| row.get(0),
        )?;
        Ok(has_rows)
    })
}

/// Deletes every sealed credential row without needing the master key,
/// and marks synced credential envelopes as unapplied so the next sync cycle
/// does not interpret the local wipe as user deletions across all devices.
pub fn delete_all_local_credentials_in_db<D: DatabasePort>(
    db: &D,
) -> Result<usize, crate::DatabaseError> {
    db.with_rw_transaction(|tx| {
        let deleted = tx.execute("DELETE FROM local_credentials", [])?;
        tx.execute(
            "UPDATE sync_entity_versions
             SET applied_to_domain = 0
             WHERE entity_kind = '\"credential_profile\"'",
            [],
        )?;
        Ok(deleted)
    })
}

pub(crate) fn mark_migration_done_conn(conn: &Connection) -> Result<(), crate::DatabaseError> {
    conn.execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, 'true')
         ON CONFLICT(key) DO UPDATE SET value = 'true'",
        [CREDENTIAL_MIGRATION_DONE_KEY],
    )?;
    Ok(())
}

/// Records that the legacy plaintext credential migration already ran, so later
/// `app_config` shadow rewrites stop re-importing plaintext secrets.
pub fn mark_credential_migration_done<D: DatabasePort>(db: &D) -> Result<(), crate::DatabaseError> {
    db.with_rw_transaction(|tx| mark_migration_done_conn(tx))
}

fn is_portable_credential_category(category: &str) -> bool {
    matches!(
        category,
        "llm_provider" | "llm_model" | "asr_online" | "media_server"
    )
}

pub(crate) fn is_migration_done_conn(conn: &Connection) -> Result<bool, crate::DatabaseError> {
    let val: Option<String> = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            [CREDENTIAL_MIGRATION_DONE_KEY],
            |row| row.get(0),
        )
        .optional()?;
    Ok(matches!(val.as_deref(), Some("true" | "\"true\"")))
}

fn status_from_record(record: LocalCredentialRecord) -> CredentialStatus {
    let field_keys = record.payload.fields.keys().cloned().collect::<Vec<_>>();
    CredentialStatus {
        entity_id: record.entity_id,
        category: record.payload.category,
        target_id: record.payload.target_id,
        configured: !field_keys.is_empty(),
        field_keys,
        updated_at_ms: record.payload.updated_at_ms,
    }
}

fn clean_fields(fields: BTreeMap<String, String>) -> BTreeMap<String, String> {
    fields
        .into_iter()
        .filter(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
        .collect()
}

fn credential_aad(entity_id: &str) -> Vec<u8> {
    format!("sona-local-credential/v1/{entity_id}").into_bytes()
}

fn serialize_category(category: CredentialCategory) -> &'static str {
    match category {
        CredentialCategory::LlmProvider => "llm_provider",
        CredentialCategory::LlmModel => "llm_model",
        CredentialCategory::AsrOnline => "asr_online",
        CredentialCategory::AsrBatch => "asr_batch",
        CredentialCategory::AsrStreaming => "asr_streaming",
        CredentialCategory::MediaServer => "media_server",
        CredentialCategory::HttpApiServer => "http_api_server",
    }
}

fn upsert_sealed_row_in_tx(
    tx: &rusqlite::Transaction<'_>,
    row: &SealedCredentialRow,
) -> Result<(), crate::DatabaseError> {
    tx.execute(
        "INSERT INTO local_credentials (
            entity_id, category, target_id, nonce, ciphertext, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(entity_id) DO UPDATE SET
            category = excluded.category,
            target_id = excluded.target_id,
            nonce = excluded.nonce,
            ciphertext = excluded.ciphertext,
            updated_at = excluded.updated_at",
        rusqlite::params![
            row.entity_id,
            row.category,
            row.target_id,
            row.nonce.as_slice(),
            row.ciphertext,
            row.updated_at,
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sona_core::ports::time::{ClockError, ClockPort};

    struct FixedClock(u64);
    impl ClockPort for FixedClock {
        fn now_ms(&self) -> Result<u64, ClockError> {
            Ok(self.0)
        }
    }

    fn test_store(key: [u8; 32]) -> (Arc<crate::Database>, SqliteLocalCredentialStore) {
        let db = Arc::new(crate::Database::open_in_memory().unwrap());
        let store = SqliteLocalCredentialStore::new(
            Arc::clone(&db),
            Arc::new(StaticMasterKeyProvider(key)),
        );
        (db, store)
    }

    #[test]
    fn roundtrips_all_seven_credential_categories_encrypted_with_aad() {
        let (db, store) = test_store([7_u8; 32]);
        let categories = [
            (CredentialCategory::LlmProvider, "openai", "sk-openai"),
            (CredentialCategory::LlmModel, "custom-1", "sk-model"),
            (CredentialCategory::AsrOnline, "deepgram", "dg-secret"),
            (CredentialCategory::AsrBatch, "aliyun", "ali-secret"),
            (CredentialCategory::AsrStreaming, "volc", "volc-secret"),
            (CredentialCategory::MediaServer, "emby-1", "emby-token"),
            (CredentialCategory::HttpApiServer, "default", "http-token"),
        ];

        for (idx, (category, target_id, secret)) in categories.into_iter().enumerate() {
            let mut fields = BTreeMap::new();
            fields.insert("apiKey".to_string(), secret.to_string());
            fields.insert("accessToken".to_string(), format!("tok-{idx}"));
            let status = store
                .set_fields_sync(category, target_id, fields.clone(), 1_000 + idx as u64)
                .unwrap();
            assert!(status.configured);
            assert_eq!(
                store.get_fields_sync(category, target_id).unwrap(),
                Some(fields)
            );
        }

        let statuses = store.list_statuses_sync().unwrap();
        assert_eq!(statuses.len(), 7);

        // Plaintext secret must not exist anywhere in raw SQLite bytes / ciphertext column.
        let raw_cipher: Vec<u8> = db
            .with_connection(|conn| {
                conn.query_row(
                    "SELECT ciphertext FROM local_credentials WHERE entity_id = 'llm_provider::openai'",
                    [],
                    |row| row.get(0),
                )
                .map_err(crate::DatabaseError::QueryError)
            })
            .unwrap();
        assert!(!String::from_utf8_lossy(&raw_cipher).contains("sk-openai"));

        // Different master key must fail decryption.
        let wrong_key_store = SqliteLocalCredentialStore::new(
            Arc::clone(&db),
            Arc::new(StaticMasterKeyProvider([9_u8; 32])),
        );
        assert!(wrong_key_store.list_records_sync().is_err());

        // Tampering ciphertext / AAD mismatch must fail authentication.
        db.with_rw_transaction(|tx| {
            tx.execute(
                "UPDATE local_credentials SET ciphertext = zeroblob(32) WHERE entity_id = 'llm_provider::openai'",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        assert!(
            store
                .get_fields_sync(CredentialCategory::LlmProvider, "openai")
                .is_err()
        );

        // Setting empty fields deletes row cleanly.
        let cleared = store
            .set_fields_sync(
                CredentialCategory::MediaServer,
                "emby-1",
                BTreeMap::new(),
                2_000,
            )
            .unwrap();
        assert!(!cleared.configured);
        assert_eq!(
            store
                .get_fields_sync(CredentialCategory::MediaServer, "emby-1")
                .unwrap(),
            None
        );
    }

    #[test]
    fn master_key_parsing_and_headless_file_fallback_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let key_path = dir.path().join(".sona-credential-master.key");
        let generated = load_or_create_file_master_key(&key_path).unwrap();
        let reloaded = load_or_create_file_master_key(&key_path).unwrap();
        assert_eq!(generated, reloaded);

        let hex_key = encode_master_key_hex(&generated);
        assert_eq!(parse_master_key_str(&hex_key).unwrap(), generated);
        let b64_key = URL_SAFE_NO_PAD.encode(generated);
        assert_eq!(parse_master_key_str(&b64_key).unwrap(), generated);
        assert!(parse_master_key_str("short").is_err());
    }

    #[test]
    fn migrate_legacy_app_config_credentials_is_idempotent_and_strips_app_config_secrets() {
        let db = Arc::new(crate::Database::open_in_memory().unwrap());
        let legacy_json = json!({
            "configVersion": 10,
            "httpServerApiKey": "http-legacy-secret",
            "llmSettings": {
                "providers": {
                    "openai": { "apiHost": "https://api.openai.com/v1", "apiKey": "sk-legacy-openai" }
                }
            },
            "asr": {
                "providers": {
                    "online": {
                        "deepgram": { "apiKey": "dg-legacy-secret" }
                    }
                }
            },
            "mediaServers": [
                {
                    "id": "srv-1",
                    "name": "Home",
                    "serverType": "emby",
                    "serverUrl": "https://emby.local",
                    "apiKey": "emby-legacy-secret"
                }
            ]
        });
        db.with_rw_transaction(|tx| {
            tx.execute(
                "INSERT INTO app_config (id, config, config_version, updated_at, http_server_api_key)
                 VALUES (1, ?1, 10, 500, 'http-legacy-secret')",
                [legacy_json.to_string()],
            )?;
            Ok(())
        })
        .unwrap();

        let store = SqliteLocalCredentialStore::new(
            Arc::clone(&db),
            Arc::new(StaticMasterKeyProvider([3_u8; 32])),
        );
        let migrated = store
            .migrate_legacy_app_config_credentials_sync(9_000)
            .unwrap();
        assert_eq!(migrated, 4);

        // Idempotent second run transfers 0 records.
        assert_eq!(
            store
                .migrate_legacy_app_config_credentials_sync(9_001)
                .unwrap(),
            0
        );

        assert_eq!(
            store
                .get_fields_sync(CredentialCategory::HttpApiServer, "default")
                .unwrap()
                .and_then(|f| f.get("apiKey").cloned())
                .as_deref(),
            Some("http-legacy-secret")
        );
        assert_eq!(
            store
                .get_fields_sync(CredentialCategory::LlmProvider, "openai")
                .unwrap()
                .and_then(|f| f.get("apiKey").cloned())
                .as_deref(),
            Some("sk-legacy-openai")
        );

        // Plaintext secrets stripped from `app_config` shadow, `config_portable`, and `config_device`.
        let app_config_raw: String = db
            .with_connection(|conn| {
                conn.query_row("SELECT config FROM app_config WHERE id = 1", [], |r| {
                    r.get(0)
                })
                .map_err(crate::DatabaseError::QueryError)
            })
            .unwrap();
        for secret in [
            "http-legacy-secret",
            "sk-legacy-openai",
            "dg-legacy-secret",
            "emby-legacy-secret",
        ] {
            assert!(
                !app_config_raw.contains(secret),
                "app_config leaked {secret}"
            );
        }

        // Verify startup projection column in app_config was also cleared of api key.
        let col_api_key: String = db
            .with_connection(|conn| {
                conn.query_row(
                    "SELECT http_server_api_key FROM app_config WHERE id = 1",
                    [],
                    |r| r.get(0),
                )
                .map_err(crate::DatabaseError::QueryError)
            })
            .unwrap();
        assert_eq!(col_api_key, "");
        let _ = FixedClock(1);
    }

    #[test]
    fn apply_restore_credentials_in_tx_purges_orphans_and_skips_unknown_portable_entities() {
        fn record(
            category: CredentialCategory,
            target_id: &str,
            secret: &str,
        ) -> LocalCredentialRecord {
            LocalCredentialRecord {
                entity_id: category.entity_id(target_id),
                payload: SyncedCredentialPayload {
                    category,
                    target_id: target_id.to_string(),
                    fields: BTreeMap::from([("apiKey".to_string(), secret.to_string())]),
                    updated_at_ms: 200,
                },
            }
        }

        let (db, store) = test_store([9_u8; 32]);

        let mut portable = sona_core::config::PortableConfig::default();
        portable
            .llm_catalog
            .providers
            .insert("openai".to_string(), Default::default());
        portable
            .asr_providers
            .online
            .insert("deepgram".to_string(), Default::default());
        db.with_rw_transaction(|tx| {
            crate::config_store::layered::save_portable_in_tx(tx, &portable, 1)
        })
        .unwrap();

        for (category, target_id, secret) in [
            (CredentialCategory::LlmProvider, "openai", "sk-openai-old"),
            (
                CredentialCategory::LlmProvider,
                "stale-provider",
                "sk-stale",
            ),
            (CredentialCategory::AsrBatch, "aliyun", "ali-secret"),
            (CredentialCategory::HttpApiServer, "default", "http-old"),
        ] {
            store
                .set_fields_sync(
                    category,
                    target_id,
                    BTreeMap::from([("apiKey".to_string(), secret.to_string())]),
                    100,
                )
                .unwrap();
        }

        let sealed = store
            .seal_records(&[
                record(CredentialCategory::LlmProvider, "openai", "sk-openai-new"),
                record(
                    CredentialCategory::LlmProvider,
                    "absent-provider",
                    "sk-absent",
                ),
                record(CredentialCategory::HttpApiServer, "default", "http-new"),
            ])
            .unwrap();
        db.with_rw_transaction(|tx| {
            SqliteLocalCredentialStore::<crate::Database>::apply_restore_credentials_in_tx(
                tx, &sealed, true,
            )
        })
        .unwrap();

        let secret_of = |category: CredentialCategory, target_id: &str| {
            store
                .get_fields_sync(category, target_id)
                .unwrap()
                .and_then(|fields| fields.get("apiKey").cloned())
        };
        assert_eq!(
            secret_of(CredentialCategory::LlmProvider, "openai").as_deref(),
            Some("sk-openai-new")
        );
        assert_eq!(
            secret_of(CredentialCategory::LlmProvider, "stale-provider"),
            None
        );
        assert_eq!(
            secret_of(CredentialCategory::LlmProvider, "absent-provider"),
            None
        );
        assert_eq!(
            secret_of(CredentialCategory::AsrBatch, "aliyun").as_deref(),
            Some("ali-secret")
        );
        assert_eq!(
            secret_of(CredentialCategory::HttpApiServer, "default").as_deref(),
            Some("http-new")
        );

        // `restore = false` still purges orphans and inserts nothing.
        store
            .set_fields_sync(
                CredentialCategory::AsrOnline,
                "gone-asr",
                BTreeMap::from([("apiKey".to_string(), "dg-gone".to_string())]),
                300,
            )
            .unwrap();
        db.with_rw_transaction(|tx| {
            SqliteLocalCredentialStore::<crate::Database>::apply_restore_credentials_in_tx(
                tx,
                &[],
                false,
            )
        })
        .unwrap();
        assert_eq!(secret_of(CredentialCategory::AsrOnline, "gone-asr"), None);
        assert_eq!(
            secret_of(CredentialCategory::LlmProvider, "openai").as_deref(),
            Some("sk-openai-new")
        );
    }

    #[test]
    fn lenient_listing_reports_undecryptable_rows_and_snapshot_apply_never_deletes_them() {
        fn fields(secret: &str) -> BTreeMap<String, String> {
            BTreeMap::from([("apiKey".to_string(), secret.to_string())])
        }

        let (db, store_a) = test_store([21_u8; 32]);
        let store_b = SqliteLocalCredentialStore::new(
            Arc::clone(&db),
            Arc::new(StaticMasterKeyProvider([22_u8; 32])),
        );

        store_a
            .set_fields_sync(
                CredentialCategory::LlmProvider,
                "openai",
                fields("sk-openai"),
                100,
            )
            .unwrap();
        store_a
            .set_fields_sync(CredentialCategory::AsrOnline, "deepgram", fields("dg"), 100)
            .unwrap();
        // Sealed under a different master key: undecryptable for `store_a`.
        store_b
            .set_fields_sync(
                CredentialCategory::MediaServer,
                "srv-1",
                fields("emby"),
                100,
            )
            .unwrap();

        let (records, failures) = store_a.list_records_with_failures_sync().unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(failures, vec!["media_server::srv-1".to_string()]);

        let (statuses, failures) = store_a.list_statuses_with_failures_sync().unwrap();
        assert_eq!(statuses.len(), 2);
        assert_eq!(failures, vec!["media_server::srv-1".to_string()]);

        // Strict listing stays strict.
        assert!(store_a.list_records_sync().is_err());
        assert!(store_a.list_statuses_sync().is_err());

        // Extracted records are upserted; an extracted record without fields deletes its row.
        let extracted = vec![
            LocalCredentialRecord {
                entity_id: "llm_provider::openai".to_string(),
                payload: SyncedCredentialPayload {
                    category: CredentialCategory::LlmProvider,
                    target_id: "openai".to_string(),
                    fields: fields("sk-openai-new"),
                    updated_at_ms: 200,
                },
            },
            LocalCredentialRecord {
                entity_id: "asr_online::deepgram".to_string(),
                payload: SyncedCredentialPayload {
                    category: CredentialCategory::AsrOnline,
                    target_id: "deepgram".to_string(),
                    fields: BTreeMap::new(),
                    updated_at_ms: 200,
                },
            },
        ];
        db.with_rw_transaction(|tx| {
            store_a
                .apply_extracted_snapshot_in_tx(tx, &extracted, &|_| false)
                .map_err(|err| crate::DatabaseError::Internal(err.to_string()))
        })
        .unwrap();
        assert_eq!(
            store_a
                .get_fields_sync(CredentialCategory::LlmProvider, "openai")
                .unwrap()
                .and_then(|f| f.get("apiKey").cloned())
                .as_deref(),
            Some("sk-openai-new")
        );
        assert_eq!(
            store_a
                .get_fields_sync(CredentialCategory::AsrOnline, "deepgram")
                .unwrap(),
            None
        );

        // A predicate selecting everything deletes decryptable rows but never undecryptable ones.
        db.with_rw_transaction(|tx| {
            store_a
                .apply_extracted_snapshot_in_tx(tx, &[], &|_| true)
                .map_err(|err| crate::DatabaseError::Internal(err.to_string()))
        })
        .unwrap();
        assert_eq!(
            store_a
                .get_fields_sync(CredentialCategory::LlmProvider, "openai")
                .unwrap(),
            None
        );
        let remaining: Vec<String> = db
            .with_connection(|conn| {
                let mut stmt = conn.prepare("SELECT entity_id FROM local_credentials")?;
                let rows = stmt
                    .query_map([], |row| row.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(rows)
            })
            .unwrap();
        assert_eq!(remaining, vec!["media_server::srv-1".to_string()]);
    }

    #[test]
    fn migrates_wrapped_sona_config_and_http_column_and_preserves_existing_file_key() {
        let temp = tempfile::tempdir().unwrap();
        let db_dir = temp.path().join("db");
        std::fs::create_dir_all(&db_dir).unwrap();
        let db = Arc::new(crate::Database::open(&db_dir).unwrap());
        let wrapped = json!({
            "sona-config": {
                "llmSettings": {
                    "providers": {
                        "openai": { "apiKey": "sk-wrapped-mig" }
                    }
                }
            }
        });
        db.with_rw_transaction(|tx| {
            tx.execute(
                "INSERT INTO app_config (id, config, config_version, updated_at, http_server_api_key)
                 VALUES (1, ?1, 10, 555, 'http-col-secret')",
                [wrapped.to_string()],
            )?;
            Ok(())
        })
        .unwrap();

        let store = SqliteLocalCredentialStore::new(
            Arc::clone(&db),
            Arc::new(StaticMasterKeyProvider([3_u8; 32])),
        );
        let migrated = store
            .migrate_legacy_app_config_credentials_sync(1234)
            .unwrap();
        assert_eq!(migrated, 2);
        assert_eq!(
            store
                .get_fields_sync(CredentialCategory::LlmProvider, "openai")
                .unwrap()
                .and_then(|f| f.get("apiKey").cloned())
                .as_deref(),
            Some("sk-wrapped-mig")
        );
        assert_eq!(
            store
                .get_fields_sync(CredentialCategory::HttpApiServer, "default")
                .unwrap()
                .and_then(|f| f.get("apiKey").cloned())
                .as_deref(),
            Some("http-col-secret")
        );

        // Concurrent/existing file master key is never overwritten
        let key_file = temp.path().join(".fallback.key");
        let k1 = load_or_create_file_master_key(&key_file).unwrap();
        let k2 = load_or_create_file_master_key(&key_file).unwrap();
        assert_eq!(k1, k2);
        assert_eq!(
            derive_keyring_account_id(&db_dir),
            derive_keyring_account_id(&std::fs::canonicalize(&db_dir).unwrap())
        );

        // Non-existent nested path still matches canonicalized ancestor
        let future_dir = db_dir.join("nested-profile");
        let expected_before = derive_keyring_account_id(&future_dir);
        std::fs::create_dir_all(&future_dir).unwrap();
        assert_eq!(expected_before, derive_keyring_account_id(&future_dir));
    }

    #[test]
    fn migrate_legacy_credentials_merges_missing_multifields_into_existing_row() {
        let (db, store) = test_store([5_u8; 32]);
        store
            .set_fields_sync(
                CredentialCategory::AsrOnline,
                "volcengine-doubao",
                BTreeMap::from([("apiKey".to_string(), "existing-api".to_string())]),
                100,
            )
            .unwrap();

        let legacy_json = json!({
            "asr": {
                "providers": {
                    "online": {
                        "volcengine-doubao": {
                            "apiKey": "old-api",
                            "appKey": "volc-app",
                            "accessKey": "volc-access"
                        }
                    }
                }
            }
        });
        db.with_rw_transaction(|tx| {
            tx.execute(
                "INSERT INTO app_config (id, config, config_version, updated_at, http_server_api_key)
                 VALUES (1, ?1, 10, 500, '')",
                [legacy_json.to_string()],
            )?;
            Ok(())
        })
        .unwrap();

        let migrated = store
            .migrate_legacy_app_config_credentials_sync(1_000)
            .unwrap();
        assert_eq!(migrated, 1);
        let merged = store
            .get_fields_sync(CredentialCategory::AsrOnline, "volcengine-doubao")
            .unwrap()
            .unwrap();
        assert_eq!(
            merged.get("apiKey").map(String::as_str),
            Some("existing-api")
        );
        assert_eq!(merged.get("appKey").map(String::as_str), Some("volc-app"));
        assert_eq!(
            merged.get("accessKey").map(String::as_str),
            Some("volc-access")
        );
    }

    #[test]
    fn delete_all_local_credentials_needs_no_master_key() {
        let (db, store) = test_store([7_u8; 32]);
        for (idx, (category, target_id)) in [
            (CredentialCategory::LlmProvider, "openai"),
            (CredentialCategory::AsrOnline, "deepgram"),
        ]
        .into_iter()
        .enumerate()
        {
            let mut fields = BTreeMap::new();
            fields.insert("apiKey".to_string(), format!("secret-{idx}"));
            store
                .set_fields_sync(category, target_id, fields, 1_000 + idx as u64)
                .unwrap();
        }
        assert_eq!(store.list_records_sync().unwrap().len(), 2);

        // A different master key cannot decrypt the rows, yet the reset still works.
        let wrong_key_store = SqliteLocalCredentialStore::new(
            Arc::clone(&db),
            Arc::new(StaticMasterKeyProvider([9_u8; 32])),
        );
        assert!(wrong_key_store.list_records_sync().is_err());

        assert_eq!(delete_all_local_credentials_in_db(db.as_ref()).unwrap(), 2);
        assert!(store.list_records_sync().unwrap().is_empty());
    }

    #[test]
    fn delete_all_local_credentials_marks_synced_envelopes_unapplied() {
        let (db, store) = test_store([7_u8; 32]);
        let mut fields = BTreeMap::new();
        fields.insert("apiKey".to_string(), "sk-secret".to_string());
        store
            .set_fields_sync(CredentialCategory::LlmProvider, "openai", fields, 1_000)
            .unwrap();

        db.with_rw_transaction(|tx| {
            tx.execute(
                "INSERT INTO sync_entity_versions (
                    entity_kind, entity_id, field_name, operation_json, applied_to_domain
                 ) VALUES (
                    '\"credential_profile\"', 'llm_provider::openai', 'envelope', '{}', 1
                 )",
                [],
            )?;
            Ok(())
        })
        .unwrap();

        assert_eq!(delete_all_local_credentials_in_db(db.as_ref()).unwrap(), 1);
        assert!(store.list_records_sync().unwrap().is_empty());

        let applied: i64 = db
            .with_connection(|conn| {
                Ok(conn.query_row(
                    "SELECT applied_to_domain
                     FROM sync_entity_versions
                     WHERE entity_kind = '\"credential_profile\"' AND entity_id = 'llm_provider::openai'",
                    [],
                    |row| row.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(applied, 0);
    }

    #[test]
    fn list_records_with_failures_preserves_corrupted_rows() {
        let (db, store) = test_store([7_u8; 32]);
        let mut fields = BTreeMap::new();
        fields.insert("apiKey".to_string(), "sk-valid".to_string());
        store
            .set_fields_sync(CredentialCategory::LlmProvider, "openai", fields, 1_000)
            .unwrap();

        db.with_rw_transaction(|tx| {
            tx.execute(
                "INSERT INTO local_credentials (
                    entity_id, category, target_id, nonce, ciphertext, updated_at
                 ) VALUES (
                    'llm_provider::corrupt', 'llm_provider', 'corrupt', X'000000000000000000000000000000000000000000000000', X'DEADBEEF', 2000
                 )",
                [],
            )?;
            Ok(())
        })
        .unwrap();

        assert!(store.list_records_sync().is_err());
        let (records, failed) = store.list_records_with_failures_sync().unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].entity_id, "llm_provider::openai");
        assert_eq!(failed, vec!["llm_provider::corrupt".to_string()]);

        let total_rows: i64 = db
            .with_connection(|conn| {
                conn.query_row("SELECT COUNT(*) FROM local_credentials", [], |r| r.get(0))
                    .map_err(crate::DatabaseError::QueryError)
            })
            .unwrap();
        assert_eq!(total_rows, 2);
    }
}
