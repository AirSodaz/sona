use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use sona_core::sync::{LocalCredentialRecord, SyncCredentialStorePort, SyncError};

use crate::{SonaCoreBindingError, SonaCoreBindingResult};

/// Foreign bridge implemented by Android / mobile hosts to read and write
/// encrypted local credentials (LLM, Batch ASR, Streaming ASR) stored in OS
/// keystores / encrypted DataStore.
#[uniffi::export(foreign)]
#[async_trait]
pub trait FfiAppCredentialBridge: Send + Sync {
    async fn list_local_credentials_json(&self) -> SonaCoreBindingResult<String>;
    async fn upsert_local_credential_json(
        &self,
        record_json: String,
    ) -> SonaCoreBindingResult<bool>;
    async fn delete_local_credential(&self, entity_id: String) -> SonaCoreBindingResult<()>;
}

#[derive(Default)]
pub(crate) struct HostAppCredentialStore {
    registration: RwLock<Option<Arc<dyn FfiAppCredentialBridge>>>,
}

impl HostAppCredentialStore {
    pub(crate) fn new(registration: Option<Arc<dyn FfiAppCredentialBridge>>) -> Self {
        Self {
            registration: RwLock::new(registration),
        }
    }

    pub(crate) fn register(&self, bridge: Arc<dyn FfiAppCredentialBridge>) {
        *self
            .registration
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(bridge);
    }

    pub(crate) fn is_registered(&self) -> bool {
        self.registered().is_some()
    }

    fn registered(&self) -> Option<Arc<dyn FfiAppCredentialBridge>> {
        self.registration
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

#[async_trait]
impl SyncCredentialStorePort for HostAppCredentialStore {
    fn supports_multiple_credentials_per_category(
        &self,
        category: sona_core::sync::CredentialCategory,
    ) -> bool {
        let _ = category;
        true
    }

    async fn list_local_credentials(&self) -> Result<Vec<LocalCredentialRecord>, SyncError> {
        let Some(callback) = self.registered() else {
            return Ok(Vec::new());
        };
        let raw_json = callback
            .list_local_credentials_json()
            .await
            .map_err(credential_bridge_error)?;
        if raw_json.trim().is_empty() {
            return Ok(Vec::new());
        }
        serde_json::from_str(&raw_json)
            .map_err(|error| SyncError::LocalRepository(error.to_string()))
    }

    async fn upsert_local_credential(
        &self,
        record: &LocalCredentialRecord,
    ) -> Result<bool, SyncError> {
        let Some(callback) = self.registered() else {
            return Ok(false);
        };
        let record_json = serde_json::to_string(record)
            .map_err(|error| SyncError::LocalRepository(error.to_string()))?;
        callback
            .upsert_local_credential_json(record_json)
            .await
            .map_err(credential_bridge_error)
    }

    async fn delete_local_credential(&self, entity_id: &str) -> Result<(), SyncError> {
        let Some(callback) = self.registered() else {
            return Ok(());
        };
        callback
            .delete_local_credential(entity_id.to_string())
            .await
            .map_err(credential_bridge_error)
    }
}

fn credential_bridge_error(error: SonaCoreBindingError) -> SyncError {
    SyncError::LocalRepository(error.to_string())
}
