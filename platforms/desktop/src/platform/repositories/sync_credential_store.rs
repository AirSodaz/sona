use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use keyring::{Entry, Error as KeyringError};
use sona_core::config::{CredentialStatus, LocalCredentialStorePort};
use sona_core::sync::{
    CredentialCategory, LocalCredentialRecord, SyncCredentialStorePort, SyncError,
};
use sona_sqlite::{
    ENV_CREDENTIAL_KEY_HEX, ENV_CREDENTIAL_MASTER_KEY, MasterKeyProvider, SealedCredentialRow,
    SqliteLocalCredentialStore, SqliteTransaction, derive_keyring_account_id,
    encode_master_key_hex, generate_random_master_key, parse_master_key_str,
};
use zeroize::{Zeroize, Zeroizing};

use crate::platform::database::DesktopSqliteState;

const CREDENTIAL_KEYRING_SERVICE: &str = "com.asoda.sona.credentials";
const FALLBACK_KEY_FILE_NAME: &str = ".sona-credential-master.key";

type ExistingCredentialsCheck = Arc<dyn Fn() -> Result<bool, String> + Send + Sync>;

pub struct DesktopMasterKeyProvider {
    app_local_data_dir: PathBuf,
    cached: Mutex<Option<Zeroizing<[u8; 32]>>>,
    existing_credentials_check: Option<ExistingCredentialsCheck>,
}

impl DesktopMasterKeyProvider {
    pub fn new(app_local_data_dir: PathBuf) -> Self {
        Self {
            app_local_data_dir,
            cached: Mutex::new(None),
            existing_credentials_check: None,
        }
    }

    pub fn with_sqlite(app_local_data_dir: PathBuf, sqlite: DesktopSqliteState) -> Self {
        Self {
            app_local_data_dir,
            cached: Mutex::new(None),
            existing_credentials_check: Some(Arc::new(move || {
                let db = sqlite.current_database()?;
                sona_sqlite::has_any_local_credentials_in_db(db.as_ref())
                    .map_err(|err| err.to_string())
            })),
        }
    }

    #[cfg(test)]
    fn with_credentials_check(
        app_local_data_dir: PathBuf,
        check: ExistingCredentialsCheck,
    ) -> Self {
        Self {
            app_local_data_dir,
            cached: Mutex::new(None),
            existing_credentials_check: Some(check),
        }
    }

    fn resolve_on_keyring_error(
        &self,
        fallback_path: &std::path::Path,
        keyring_err: &SyncError,
    ) -> Result<[u8; 32], SyncError> {
        if !fallback_path.is_file()
            && let Some(check) = &self.existing_credentials_check
        {
            match check() {
                Ok(true) => {
                    return Err(SyncError::SecretStore(format!(
                        "OS Keyring unavailable ({keyring_err}) and sealed credentials already exist without a fallback key file; refusing to generate a new master key."
                    )));
                }
                Ok(false) => {}
                Err(check_err) => {
                    return Err(SyncError::SecretStore(format!(
                        "OS Keyring unavailable ({keyring_err}) and failed to verify whether sealed credentials exist ({check_err}); refusing to generate a new master key."
                    )));
                }
            }
        }
        log::warn!(
            "[Credentials] OS Keyring unavailable ({keyring_err}); using restricted fallback key file at '{}'",
            fallback_path.display()
        );
        load_or_create_fallback_master_key(fallback_path)
    }

    fn delete_fallback_master_key(&self) -> Result<(), SyncError> {
        let fallback_path = self.app_local_data_dir.join(FALLBACK_KEY_FILE_NAME);
        if fallback_path.exists() {
            if !fallback_path.is_file() {
                return Err(SyncError::SecretStore(format!(
                    "Fallback credential master key path '{}' is not a regular file.",
                    fallback_path.display()
                )));
            }
            if let Err(err) = std::fs::remove_file(&fallback_path)
                && err.kind() != std::io::ErrorKind::NotFound
            {
                return Err(SyncError::SecretStore(format!(
                    "Failed to remove fallback credential master key '{}': {err}",
                    fallback_path.display()
                )));
            }
        }
        Ok(())
    }

    fn resolve_with_env_override(
        &self,
        env_override: Option<String>,
    ) -> Result<[u8; 32], SyncError> {
        if let Some(raw_env) = env_override
            && !raw_env.trim().is_empty()
        {
            return parse_master_key_str(&raw_env);
        }

        let account_id = derive_keyring_account_id(&self.app_local_data_dir);
        let fallback_path = self.app_local_data_dir.join(FALLBACK_KEY_FILE_NAME);
        match load_or_import_keyring_master_key(
            CREDENTIAL_KEYRING_SERVICE,
            &account_id,
            &fallback_path,
            self.existing_credentials_check.as_ref(),
        ) {
            Ok(key) => Ok(key),
            Err(keyring_err) => self.resolve_on_keyring_error(&fallback_path, &keyring_err),
        }
    }
}

impl MasterKeyProvider for DesktopMasterKeyProvider {
    fn load_or_create_master_key(&self) -> Result<[u8; 32], SyncError> {
        let mut guard = self.cached.lock().map_err(|_| {
            SyncError::SecretStore("Credential master key cache mutex was poisoned.".to_string())
        })?;
        if let Some(ref key) = *guard {
            return Ok(**key);
        }
        let env_val = std::env::var(ENV_CREDENTIAL_MASTER_KEY)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| {
                std::env::var(ENV_CREDENTIAL_KEY_HEX)
                    .ok()
                    .filter(|v| !v.trim().is_empty())
            });
        let resolved = self.resolve_with_env_override(env_val)?;
        *guard = Some(Zeroizing::new(resolved));
        Ok(resolved)
    }

    fn invalidate_cache(&self) {
        if let Ok(mut guard) = self.cached.lock() {
            *guard = None;
        }
    }

    fn delete_stored_master_key(&self) -> Result<(), SyncError> {
        self.invalidate_cache();
        self.delete_fallback_master_key()?;
        let account_id = derive_keyring_account_id(&self.app_local_data_dir);
        let entry = Entry::new(CREDENTIAL_KEYRING_SERVICE, &account_id)
            .map_err(|err| SyncError::SecretStore(err.to_string()))?;
        match entry.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
            Err(err) => Err(SyncError::SecretStore(err.to_string())),
        }
    }
}

fn load_or_create_fallback_master_key(
    fallback_path: &std::path::Path,
) -> Result<[u8; 32], SyncError> {
    #[cfg(windows)]
    {
        load_or_create_windows_dpapi_master_key(fallback_path)
    }
    #[cfg(not(windows))]
    {
        sona_sqlite::load_or_create_file_master_key(fallback_path)
    }
}

fn load_or_import_keyring_master_key(
    service: &str,
    account: &str,
    fallback_path: &std::path::Path,
    existing_credentials_check: Option<&ExistingCredentialsCheck>,
) -> Result<[u8; 32], SyncError> {
    let entry =
        Entry::new(service, account).map_err(|err| SyncError::SecretStore(err.to_string()))?;
    match entry.get_secret() {
        Ok(secret) => decode_keyring_secret(&secret),
        Err(KeyringError::NoEntry) => {
            // Generating a fresh key here would orphan every already-sealed credential row.
            if !fallback_path.is_file()
                && let Some(check) = existing_credentials_check
            {
                match check() {
                    Ok(true) => {
                        return Err(SyncError::SecretStore(
                            "OS Keyring entry is missing while sealed credentials already exist without a fallback key file; refusing to generate a new master key.".to_string(),
                        ));
                    }
                    Err(check_err) => {
                        return Err(SyncError::SecretStore(format!(
                            "Failed to verify whether sealed credentials exist ({check_err}); refusing to generate a new master key."
                        )));
                    }
                    Ok(false) => {}
                }
            }
            let key = if fallback_path.is_file() {
                // Prevent keyring/fallback split-brain if a fallback key was already created.
                load_or_create_fallback_master_key(fallback_path)?
            } else {
                generate_random_master_key()?
            };
            let encoded = Zeroizing::new(encode_master_key_hex(&key));
            entry
                .set_secret(encoded.as_bytes())
                .map_err(|err| SyncError::SecretStore(err.to_string()))?;
            // Verify readback to avoid silent truncation/persistence issues.
            let stored = Zeroizing::new(
                entry
                    .get_secret()
                    .map_err(|err| SyncError::SecretStore(err.to_string()))?,
            );
            let mut readback = decode_keyring_secret(&stored)?;
            let matches = readback == key;
            readback.zeroize();
            if !matches {
                return Err(SyncError::SecretStore(
                    "Keyring master key readback verification failed.".to_string(),
                ));
            }
            if fallback_path.is_file() {
                let _ = std::fs::remove_file(fallback_path);
            }
            Ok(key)
        }
        Err(err) => Err(SyncError::SecretStore(err.to_string())),
    }
}

fn decode_keyring_secret(bytes: &[u8]) -> Result<[u8; 32], SyncError> {
    if bytes.len() == 32 {
        let mut key = [0_u8; 32];
        key.copy_from_slice(bytes);
        return Ok(key);
    }
    let as_str = std::str::from_utf8(bytes)
        .map_err(|err| SyncError::SecretStore(format!("Invalid UTF-8 in keyring secret: {err}")))?;
    parse_master_key_str(as_str)
}

/// Encrypted local SQLite credential store for Desktop (`local_credentials` table + OS Keyring/env master key).
#[derive(Clone)]
pub struct DesktopCredentialStore {
    sqlite: DesktopSqliteState,
    key_provider: Arc<dyn MasterKeyProvider>,
    load_unavailable: Arc<AtomicBool>,
}

pub type DesktopSyncCredentialStore = DesktopCredentialStore;

impl DesktopCredentialStore {
    pub fn new(sqlite: DesktopSqliteState, app_local_data_dir: PathBuf) -> Self {
        let key_provider = Arc::new(DesktopMasterKeyProvider::with_sqlite(
            app_local_data_dir,
            sqlite.clone(),
        ));
        Self::with_key_provider(sqlite, key_provider)
    }

    pub fn with_key_provider(
        sqlite: DesktopSqliteState,
        key_provider: Arc<dyn MasterKeyProvider>,
    ) -> Self {
        Self {
            sqlite,
            key_provider,
            load_unavailable: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn note_load_unavailable(&self, unavailable: bool) {
        self.load_unavailable.store(unavailable, Ordering::SeqCst);
    }

    pub fn was_load_unavailable(&self) -> bool {
        self.load_unavailable.load(Ordering::SeqCst)
    }

    fn store(&self) -> Result<SqliteLocalCredentialStore, SyncError> {
        let context = self
            .sqlite
            .current_context()
            .map_err(SyncError::LocalRepository)?;
        Ok(context.local_credential_store(Arc::clone(&self.key_provider)))
    }

    /// Recovery path when the keyring entry is gone: drops every sealed row so a fresh
    /// master key can be generated on the next read, deletes stored key material, and
    /// invalidates any cached key.
    pub fn reset_all_sync(&self) -> Result<usize, SyncError> {
        let db = self
            .sqlite
            .current_database()
            .map_err(SyncError::LocalRepository)?;
        let deleted = sona_sqlite::delete_all_local_credentials_in_db(db.as_ref())
            .map_err(|err| SyncError::LocalRepository(err.to_string()))?;
        self.key_provider.delete_stored_master_key()?;
        self.key_provider.invalidate_cache();
        self.note_load_unavailable(false);
        Ok(deleted)
    }

    pub fn list_statuses_sync(&self) -> Result<Vec<CredentialStatus>, SyncError> {
        self.store()?.list_statuses_sync()
    }

    pub fn list_records_sync(&self) -> Result<Vec<LocalCredentialRecord>, SyncError> {
        self.store()?.list_records_sync()
    }

    pub fn list_records_with_failures_sync(
        &self,
    ) -> Result<(Vec<LocalCredentialRecord>, Vec<String>), SyncError> {
        self.store()?.list_records_with_failures_sync()
    }

    pub fn list_statuses_with_failures_sync(
        &self,
    ) -> Result<(Vec<CredentialStatus>, Vec<String>), SyncError> {
        self.store()?.list_statuses_with_failures_sync()
    }

    pub fn prepare_snapshot_subkey(
        &self,
        extracted: &[LocalCredentialRecord],
    ) -> Result<Option<Zeroizing<[u8; 32]>>, SyncError> {
        self.store()?.prepare_subkey_for_snapshot(extracted)
    }

    pub fn apply_extracted_snapshot_in_tx_with_subkey(
        tx: &SqliteTransaction<'_>,
        subkey: Option<&[u8; 32]>,
        extracted: &[LocalCredentialRecord],
        should_delete: &dyn Fn(&CredentialStatus) -> bool,
    ) -> Result<(), sona_sqlite::DatabaseError> {
        SqliteLocalCredentialStore::<sona_sqlite::Database>::apply_extracted_snapshot_in_tx_with_subkey(
            tx,
            subkey,
            extracted,
            should_delete,
        )
        .map_err(|err| sona_sqlite::DatabaseError::Internal(err.to_string()))
    }

    pub fn list_records_with_failures_in_tx(
        tx: &SqliteTransaction<'_>,
        subkey: Option<&[u8; 32]>,
    ) -> Result<(Vec<LocalCredentialRecord>, Vec<String>), SyncError> {
        SqliteLocalCredentialStore::<sona_sqlite::Database>::list_records_with_failures_in_tx(
            tx, subkey,
        )
    }

    /// Applies an extracted credential snapshot atomically in one write transaction.
    pub fn apply_extracted_snapshot_sync(
        &self,
        extracted: &[LocalCredentialRecord],
        should_delete: &dyn Fn(&CredentialStatus) -> bool,
    ) -> Result<(), SyncError> {
        let db = self
            .sqlite
            .current_database()
            .map_err(SyncError::LocalRepository)?;
        let subkey = self.prepare_snapshot_subkey(extracted)?;
        db.with_rw_transaction(|tx| {
            Self::apply_extracted_snapshot_in_tx_with_subkey(
                tx,
                subkey.as_deref(),
                extracted,
                should_delete,
            )
        })
        .map_err(|err| SyncError::LocalRepository(err.to_string()))
    }

    pub fn get_fields_sync(
        &self,
        category: CredentialCategory,
        target_id: &str,
    ) -> Result<Option<BTreeMap<String, String>>, SyncError> {
        self.store()?.get_fields_sync(category, target_id)
    }

    pub fn set_fields_sync(
        &self,
        category: CredentialCategory,
        target_id: &str,
        fields: BTreeMap<String, String>,
        updated_at_ms: u64,
    ) -> Result<CredentialStatus, SyncError> {
        self.store()?
            .set_fields_sync(category, target_id, fields, updated_at_ms)
    }

    pub fn upsert_record_sync(&self, record: &LocalCredentialRecord) -> Result<bool, SyncError> {
        self.store()?.upsert_record_sync(record)
    }

    pub fn delete_sync(&self, entity_id: &str) -> Result<(), SyncError> {
        self.store()?.delete_sync(entity_id)
    }

    pub fn migrate_legacy_app_config_credentials_sync(
        &self,
        updated_at_ms: u64,
    ) -> Result<usize, SyncError> {
        self.store()?
            .migrate_legacy_app_config_credentials_sync(updated_at_ms)
    }

    pub fn seal_records_sync(
        &self,
        records: &[LocalCredentialRecord],
    ) -> Result<Vec<SealedCredentialRow>, SyncError> {
        self.store()?.seal_records(records)
    }

    pub fn apply_restore_credentials_in_tx(
        tx: &SqliteTransaction<'_>,
        sealed: &[SealedCredentialRow],
        restore: bool,
    ) -> Result<(), sona_sqlite::DatabaseError> {
        SqliteLocalCredentialStore::<sona_sqlite::Database>::apply_restore_credentials_in_tx(
            tx, sealed, restore,
        )
    }
}

#[cfg(windows)]
fn load_or_create_windows_dpapi_master_key(path: &std::path::Path) -> Result<[u8; 32], SyncError> {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
    use std::fs;
    use std::io::Write;

    const DPAPI_PREFIX: &str = "dpapi:";

    if path.exists() && !path.is_file() {
        return Err(SyncError::SecretStore(format!(
            "Fallback credential master key path '{}' exists and is not a regular file.",
            path.display()
        )));
    }

    if path.is_file() {
        let raw = Zeroizing::new(fs::read_to_string(path).map_err(|err| {
            SyncError::SecretStore(format!(
                "Failed to read DPAPI credential master key '{}': {err}",
                path.display()
            ))
        })?);
        let trimmed = raw.trim();
        if let Some(encoded) = trimmed.strip_prefix(DPAPI_PREFIX) {
            let encrypted =
                Zeroizing::new(BASE64_STANDARD.decode(encoded.trim()).map_err(|err| {
                    SyncError::SecretStore(format!(
                        "Invalid base64 DPAPI credential master key '{}': {err}",
                        path.display()
                    ))
                })?);
            let decrypted = Zeroizing::new(dpapi_unprotect(&encrypted)?);
            let parsed = if decrypted.len() == 32 {
                let mut key = [0_u8; 32];
                key.copy_from_slice(&decrypted);
                Ok(key)
            } else {
                std::str::from_utf8(&decrypted)
                    .map_err(|err| {
                        SyncError::SecretStore(format!("Invalid UTF-8 in DPAPI key: {err}"))
                    })
                    .and_then(parse_master_key_str)
            };
            return parsed;
        }

        // Migrate legacy plaintext hex/base64 fallback key into Windows DPAPI wrapping.
        let migrated_key = parse_master_key_str(trimmed)?;
        let protected = Zeroizing::new(dpapi_protect(&migrated_key)?);
        let payload = Zeroizing::new(format!(
            "{DPAPI_PREFIX}{}",
            BASE64_STANDARD.encode(&*protected)
        ));
        let tmp_path = path.with_extension(format!("key.tmp.{}", uuid::Uuid::new_v4()));
        let write_res = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp_path)
            .and_then(|mut f| f.write_all(payload.as_bytes()).and_then(|_| f.sync_all()))
            .and_then(|_| fs::rename(&tmp_path, path));
        if let Err(err) = write_res {
            let _ = fs::remove_file(&tmp_path);
            log::warn!(
                "[Credentials] Failed to migrate fallback key '{}' to DPAPI format: {err}",
                path.display()
            );
        }
        return Ok(migrated_key);
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            SyncError::SecretStore(format!(
                "Failed to create credential key directory '{}': {err}",
                parent.display()
            ))
        })?;
    }

    let key = generate_random_master_key()?;
    let protected = Zeroizing::new(dpapi_protect(&key)?);
    let payload = Zeroizing::new(format!(
        "{DPAPI_PREFIX}{}",
        BASE64_STANDARD.encode(&*protected)
    ));
    let tmp_path = path.with_extension(format!("key.tmp.{}", uuid::Uuid::new_v4()));
    let write_res = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp_path)
        .and_then(|mut f| f.write_all(payload.as_bytes()).and_then(|_| f.sync_all()));
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(SyncError::SecretStore(format!(
            "Failed to create temporary DPAPI credential key file '{}': {err}",
            tmp_path.display()
        )));
    }
    let link_res = match fs::hard_link(&tmp_path, path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists || path.exists() => {
            let _ = fs::remove_file(&tmp_path);
            return load_or_create_windows_dpapi_master_key(path);
        }
        Err(err) if err.kind() == std::io::ErrorKind::Unsupported && !path.exists() => {
            fs::rename(&tmp_path, path)
        }
        Err(err) => Err(err),
    };
    let _ = fs::remove_file(&tmp_path);
    if let Err(err) = link_res {
        if path.exists() {
            return load_or_create_windows_dpapi_master_key(path);
        }
        return Err(SyncError::SecretStore(format!(
            "Failed to finalize DPAPI credential key file '{}': {err}",
            path.display()
        )));
    }
    Ok(key)
}

#[cfg(windows)]
fn dpapi_protect(plaintext: &[u8]) -> Result<Vec<u8>, SyncError> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
    };

    struct LocalAllocGuard(*mut u8);
    impl Drop for LocalAllocGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = LocalFree(Some(HLOCAL(self.0.cast())));
                }
            }
        }
    }

    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(plaintext.len()).map_err(|_| {
            SyncError::SecretStore("DPAPI plaintext length exceeds Windows limit.".to_string())
        })?,
        pbData: plaintext.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &input,
            windows::core::PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    }
    .map_err(|err| SyncError::SecretStore(format!("Windows CryptProtectData failed: {err}")))?;
    let _guard = LocalAllocGuard(output.pbData);
    let len = usize::try_from(output.cbData).map_err(|_| {
        SyncError::SecretStore("DPAPI output length conversion failed.".to_string())
    })?;
    if len == 0 {
        return Ok(Vec::new());
    }
    let bytes = unsafe { std::slice::from_raw_parts(output.pbData, len) }.to_vec();
    Ok(bytes)
}

#[cfg(windows)]
fn dpapi_unprotect(ciphertext: &[u8]) -> Result<Vec<u8>, SyncError> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
    };

    struct LocalAllocGuard(*mut u8, usize);
    impl Drop for LocalAllocGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    std::ptr::write_bytes(self.0, 0, self.1);
                    let _ = LocalFree(Some(HLOCAL(self.0.cast())));
                }
            }
        }
    }

    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(ciphertext.len()).map_err(|_| {
            SyncError::SecretStore("DPAPI ciphertext length exceeds Windows limit.".to_string())
        })?,
        pbData: ciphertext.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    }
    .map_err(|err| SyncError::SecretStore(format!("Windows CryptUnprotectData failed: {err}")))?;
    let len = usize::try_from(output.cbData).map_err(|_| {
        SyncError::SecretStore("DPAPI output length conversion failed.".to_string())
    })?;
    let _guard = LocalAllocGuard(output.pbData, len);
    if len == 0 {
        return Ok(Vec::new());
    }
    let bytes = unsafe { std::slice::from_raw_parts(output.pbData, len) }.to_vec();
    Ok(bytes)
}

#[async_trait]
impl LocalCredentialStorePort for DesktopCredentialStore {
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
impl SyncCredentialStorePort for DesktopCredentialStore {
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;
    use sona_core::sync::{
        CredentialCategory, SyncPresetV1, SyncRepositoryFactory, SyncedCredentialPayload,
    };
    use sona_runtime_fs::SystemClock;
    use sona_sqlite::StaticMasterKeyProvider;

    use super::*;

    #[tokio::test]
    async fn upsert_and_delete_credential_encrypt_locally_without_enqueueing_outbox() {
        let temp = tempfile::tempdir().unwrap();
        let ctx = Arc::new(sona_sqlite::SqliteApplicationContext::open(temp.path()).unwrap());
        let sqlite = DesktopSqliteState::new(Arc::clone(&ctx));
        let adapter = ctx.app_config_adapter(Arc::new(SystemClock));
        adapter
            .save_config(&json!({
                "language": "en",
                "llmSettings": {
                    "activeProvider": "openai",
                    "providers": {
                        "openai": { "apiHost": "https://api.openai.com/v1" }
                    }
                }
            }))
            .unwrap();

        let repo = ctx
            .sync_repository_factory(Arc::new(SystemClock))
            .initialize("vault-1", "device-1", SyncPresetV1::Standard)
            .unwrap();
        let baseline_pending = repo.pending_operation_count().unwrap();

        let store = DesktopCredentialStore::with_key_provider(
            sqlite,
            Arc::new(StaticMasterKeyProvider([0x11_u8; 32])),
        );
        assert!(
            store
                .upsert_local_credential(&LocalCredentialRecord {
                    entity_id: "llm_provider::openai".to_string(),
                    payload: SyncedCredentialPayload {
                        category: CredentialCategory::LlmProvider,
                        target_id: "openai".to_string(),
                        fields: BTreeMap::from([("apiKey".to_string(), "sk-test-123".to_string())]),
                        updated_at_ms: 1_000,
                    },
                })
                .await
                .unwrap()
        );

        assert_eq!(repo.pending_operation_count().unwrap(), baseline_pending);
        assert_eq!(
            store
                .get_fields_sync(CredentialCategory::LlmProvider, "openai")
                .unwrap()
                .and_then(|f| f.get("apiKey").cloned())
                .as_deref(),
            Some("sk-test-123")
        );

        // Plaintext secret must NEVER leak into app_config, config_portable, or config_device.
        let app_cfg = adapter.load_config().unwrap().unwrap();
        assert!(
            !serde_json::to_string(&app_cfg)
                .unwrap()
                .contains("sk-test-123")
        );
        let unified = ctx.unified_config_adapter(Arc::new(SystemClock));
        assert!(
            !serde_json::to_string(&unified.load_portable().unwrap())
                .unwrap()
                .contains("sk-test-123")
        );

        store
            .delete_local_credential("llm_provider::openai")
            .await
            .unwrap();
        assert_eq!(repo.pending_operation_count().unwrap(), baseline_pending);
        assert_eq!(
            store
                .get_fields_sync(CredentialCategory::LlmProvider, "openai")
                .unwrap(),
            None
        );
    }

    #[test]
    fn master_key_provider_prefers_valid_env_key() {
        let temp = tempfile::tempdir().unwrap();
        let provider = DesktopMasterKeyProvider::new(temp.path().to_path_buf());
        let expected = [0xAB_u8; 32];
        let hex_key = encode_master_key_hex(&expected);
        let resolved = provider.resolve_with_env_override(Some(hex_key)).unwrap();
        assert_eq!(resolved, expected);
    }

    #[cfg(windows)]
    #[test]
    fn windows_dpapi_fallback_key_roundtrips_and_migrates_legacy_hex() {
        let temp = tempfile::tempdir().unwrap();
        let dpapi_path = temp.path().join(".sona-dpapi.key");
        let generated = load_or_create_windows_dpapi_master_key(&dpapi_path).unwrap();
        let raw_written = std::fs::read_to_string(&dpapi_path).unwrap();
        assert!(raw_written.starts_with("dpapi:"));
        assert!(!raw_written.contains(&encode_master_key_hex(&generated)));
        let reloaded = load_or_create_windows_dpapi_master_key(&dpapi_path).unwrap();
        assert_eq!(reloaded, generated);

        let legacy_path = temp.path().join(".sona-legacy.key");
        let legacy_key = [0xCD_u8; 32];
        std::fs::write(&legacy_path, encode_master_key_hex(&legacy_key)).unwrap();
        let migrated = load_or_create_windows_dpapi_master_key(&legacy_path).unwrap();
        assert_eq!(migrated, legacy_key);
        let migrated_raw = std::fs::read_to_string(&legacy_path).unwrap();
        assert!(migrated_raw.starts_with("dpapi:"));
    }

    #[test]
    fn fallback_master_key_is_reused_deterministically() {
        let temp = tempfile::tempdir().unwrap();
        let fallback = temp.path().join(FALLBACK_KEY_FILE_NAME);
        let first = load_or_create_fallback_master_key(&fallback).unwrap();
        let second = load_or_create_fallback_master_key(&fallback).unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn keyring_failure_fails_closed_when_credentials_exist_without_fallback_file() {
        let temp = tempfile::tempdir().unwrap();
        let fallback = temp.path().join(FALLBACK_KEY_FILE_NAME);
        let provider = DesktopMasterKeyProvider::with_credentials_check(
            temp.path().to_path_buf(),
            Arc::new(|| Ok(true)),
        );
        let err = provider
            .resolve_on_keyring_error(&fallback, &SyncError::SecretStore("locked".into()))
            .unwrap_err();
        assert!(
            matches!(err, SyncError::SecretStore(msg) if msg.contains("sealed credentials already exist"))
        );
        assert!(!fallback.exists());

        let clean_provider = DesktopMasterKeyProvider::with_credentials_check(
            temp.path().to_path_buf(),
            Arc::new(|| Ok(false)),
        );
        let generated = clean_provider
            .resolve_on_keyring_error(&fallback, &SyncError::SecretStore("locked".into()))
            .unwrap();
        assert!(fallback.is_file());
        assert_eq!(
            load_or_create_fallback_master_key(&fallback).unwrap(),
            generated
        );
    }

    #[test]
    fn missing_keyring_entry_fails_closed_when_credentials_exist_without_fallback_file() {
        let temp = tempfile::tempdir().unwrap();
        let fallback = temp.path().join(FALLBACK_KEY_FILE_NAME);
        let provider = DesktopMasterKeyProvider::with_credentials_check(
            temp.path().to_path_buf(),
            Arc::new(|| Ok(true)),
        );

        // The local keyring may return a hard error instead of `NoEntry`; either way no new key
        // file may be created while sealed credentials already exist.
        assert!(provider.load_or_create_master_key().is_err());
        assert!(!fallback.exists());
    }

    #[tokio::test]
    async fn list_local_credentials_lenient_isolates_corrupt_rows_and_reset_invalidates_cache() {
        use std::sync::atomic::{AtomicBool, Ordering};

        struct TrackingMasterKeyProvider {
            key: [u8; 32],
            invalidated: Arc<AtomicBool>,
        }

        impl MasterKeyProvider for TrackingMasterKeyProvider {
            fn load_or_create_master_key(&self) -> Result<[u8; 32], SyncError> {
                Ok(self.key)
            }

            fn invalidate_cache(&self) {
                self.invalidated.store(true, Ordering::SeqCst);
            }
        }

        let temp = tempfile::tempdir().unwrap();
        let ctx = Arc::new(sona_sqlite::SqliteApplicationContext::open(temp.path()).unwrap());
        let sqlite = DesktopSqliteState::new(Arc::clone(&ctx));
        let invalidated = Arc::new(AtomicBool::new(false));
        let key_provider = Arc::new(TrackingMasterKeyProvider {
            key: [7_u8; 32],
            invalidated: Arc::clone(&invalidated),
        });
        let store = DesktopCredentialStore::with_key_provider(sqlite.clone(), key_provider);

        store
            .set_fields_sync(
                CredentialCategory::LlmProvider,
                "openai",
                BTreeMap::from([("apiKey".to_string(), "sk-good".to_string())]),
                1_000,
            )
            .unwrap();

        // Corrupt one sibling row's ciphertext in SQLite.
        ctx.database()
            .with_rw_transaction(|tx| {
                tx.execute(
                    "INSERT INTO local_credentials (entity_id, category, target_id, nonce, ciphertext, updated_at)
                     VALUES ('llm_provider::broken', 'llm_provider', 'broken', X'000000000000000000000000000000000000000000000000', X'DEADBEEF', 1000)",
                    [],
                )?;
                Ok(())
            })
            .unwrap();

        assert!(store.list_local_credentials().await.is_err());
        let (records, failed) = store.list_local_credentials_lenient().await.unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].entity_id, "llm_provider::openai");
        assert_eq!(failed, vec!["llm_provider::broken".to_string()]);

        assert_eq!(store.reset_all_sync().unwrap(), 2);
        assert!(invalidated.load(Ordering::SeqCst));
        assert!(store.list_records_sync().unwrap().is_empty());
    }

    #[test]
    fn delete_fallback_master_key_removes_regular_file_and_rejects_directory() {
        let temp = tempfile::tempdir().unwrap();
        let fallback_file = temp.path().join(FALLBACK_KEY_FILE_NAME);
        std::fs::write(&fallback_file, b"fallback-key-bytes").unwrap();

        let provider = DesktopMasterKeyProvider::new(temp.path().to_path_buf());
        provider.delete_fallback_master_key().unwrap();
        assert!(!fallback_file.exists());

        std::fs::create_dir(&fallback_file).unwrap();
        let err = provider.delete_fallback_master_key().unwrap_err();
        assert!(err.to_string().contains("not a regular file"), "{err}");
    }
}
