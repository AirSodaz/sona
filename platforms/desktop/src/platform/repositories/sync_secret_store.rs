use async_trait::async_trait;
use keyring::{Entry, Error as KeyringError};
use sona_core::sync::{SyncError, SyncSecretStore};

const SYNC_KEYRING_SERVICE: &str = "com.asoda.sona.sync";

#[derive(Default)]
pub struct SystemSyncSecretStore;

impl SystemSyncSecretStore {
    fn entry(key: &str) -> Result<Entry, SyncError> {
        Entry::new(SYNC_KEYRING_SERVICE, key)
            .map_err(|error| SyncError::SecretStore(error.to_string()))
    }
}

#[async_trait]
impl SyncSecretStore for SystemSyncSecretStore {
    async fn read_secret(&self, key: &str) -> Result<Option<Vec<u8>>, SyncError> {
        let key = key.to_string();
        tokio::task::spawn_blocking(move || match Self::entry(&key)?.get_secret() {
            Ok(secret) => Ok(Some(secret)),
            Err(KeyringError::NoEntry) => Ok(None),
            Err(error) => Err(SyncError::SecretStore(error.to_string())),
        })
        .await
        .map_err(|error| SyncError::SecretStore(error.to_string()))?
    }

    async fn write_secret(&self, key: &str, value: &[u8]) -> Result<(), SyncError> {
        let key = key.to_string();
        let value = value.to_vec();
        tokio::task::spawn_blocking(move || {
            Self::entry(&key)?
                .set_secret(&value)
                .map_err(|error| SyncError::SecretStore(error.to_string()))
        })
        .await
        .map_err(|error| SyncError::SecretStore(error.to_string()))?
    }

    async fn delete_secret(&self, key: &str) -> Result<(), SyncError> {
        let key = key.to_string();
        tokio::task::spawn_blocking(move || match Self::entry(&key)?.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
            Err(error) => Err(SyncError::SecretStore(error.to_string())),
        })
        .await
        .map_err(|error| SyncError::SecretStore(error.to_string()))?
    }
}
