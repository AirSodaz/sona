use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Map, Value};
use sona_core::config::credentials::{
    delete_config_credential, extract_config_credentials, upsert_config_credential,
};
use sona_core::ports::time::ClockPort;
use sona_core::sync::{LocalCredentialRecord, SyncCredentialStorePort, SyncError};
use sona_runtime_fs::SystemClock;

use crate::platform::database::DesktopSqliteState;

/// Reads and writes synced credential profiles from Desktop's `app_config` JSON store.
pub struct DesktopSyncCredentialStore {
    sqlite: DesktopSqliteState,
}

impl DesktopSyncCredentialStore {
    pub fn new(sqlite: DesktopSqliteState) -> Self {
        Self { sqlite }
    }
}

#[async_trait]
impl SyncCredentialStorePort for DesktopSyncCredentialStore {
    async fn list_local_credentials(&self) -> Result<Vec<LocalCredentialRecord>, SyncError> {
        let context = self
            .sqlite
            .current_context()
            .map_err(SyncError::LocalRepository)?;
        let adapter = context.app_config_adapter(Arc::new(SystemClock));
        let config = adapter
            .load_config()
            .map_err(|error| SyncError::LocalRepository(error.to_string()))?;
        let Some(config) = config else {
            return Ok(Vec::new());
        };
        let now_ms = SystemClock.now_ms().unwrap_or(0);
        Ok(extract_config_credentials(&config, now_ms))
    }

    async fn upsert_local_credential(
        &self,
        record: &LocalCredentialRecord,
    ) -> Result<(), SyncError> {
        let context = self
            .sqlite
            .current_context()
            .map_err(SyncError::LocalRepository)?;
        let adapter = context.app_config_adapter(Arc::new(SystemClock));
        let mut config = adapter
            .load_config()
            .map_err(|error| SyncError::LocalRepository(error.to_string()))?
            .unwrap_or_else(|| Value::Object(Map::new()));
        if upsert_config_credential(&mut config, record) {
            adapter
                .save_config(&config)
                .map_err(|error| SyncError::LocalRepository(error.to_string()))?;
        }
        Ok(())
    }

    async fn delete_local_credential(&self, entity_id: &str) -> Result<(), SyncError> {
        let context = self
            .sqlite
            .current_context()
            .map_err(SyncError::LocalRepository)?;
        let adapter = context.app_config_adapter(Arc::new(SystemClock));
        let Some(mut config) = adapter
            .load_config()
            .map_err(|error| SyncError::LocalRepository(error.to_string()))?
        else {
            return Ok(());
        };
        if delete_config_credential(&mut config, entity_id) {
            adapter
                .save_config(&config)
                .map_err(|error| SyncError::LocalRepository(error.to_string()))?;
        }
        Ok(())
    }
}
