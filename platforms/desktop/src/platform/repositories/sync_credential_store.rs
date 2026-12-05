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
    ) -> Result<bool, SyncError> {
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
                .save_config_without_sync(&config)
                .map_err(|error| SyncError::LocalRepository(error.to_string()))?;
            return Ok(true);
        }
        let already_present = extract_config_credentials(&config, 0)
            .iter()
            .any(|existing| {
                existing.entity_id == record.entity_id
                    && existing.payload.fields == record.payload.fields
            });
        Ok(already_present)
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
                .save_config_without_sync(&config)
                .map_err(|error| SyncError::LocalRepository(error.to_string()))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;
    use sona_core::sync::{
        CredentialCategory, SyncPresetV1, SyncRepositoryFactory, SyncedCredentialPayload,
    };

    use super::*;

    #[tokio::test]
    async fn upsert_and_delete_credential_do_not_enqueue_portable_settings_in_outbox() {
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
                        "openai": { "baseUrl": "https://api.openai.com/v1" }
                    }
                }
            }))
            .unwrap();

        let repo = ctx
            .sync_repository_factory(Arc::new(SystemClock))
            .initialize("vault-1", "device-1", SyncPresetV1::Standard)
            .unwrap();
        let baseline_pending = repo.pending_operation_count().unwrap();

        let store = DesktopSyncCredentialStore::new(sqlite);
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
        assert!(
            !store
                .upsert_local_credential(&LocalCredentialRecord {
                    entity_id: "media_server::0".to_string(),
                    payload: SyncedCredentialPayload {
                        category: CredentialCategory::MediaServer,
                        target_id: "0".to_string(),
                        fields: BTreeMap::from([("apiKey".to_string(), "emby-token".to_string())]),
                        updated_at_ms: 1_000,
                    },
                })
                .await
                .unwrap()
        );

        assert_eq!(repo.pending_operation_count().unwrap(), baseline_pending);
        let updated = adapter.load_config().unwrap().unwrap();
        assert_eq!(
            updated["llmSettings"]["providers"]["openai"]["apiKey"],
            "sk-test-123"
        );

        store
            .delete_local_credential("llm_provider::openai")
            .await
            .unwrap();
        assert_eq!(repo.pending_operation_count().unwrap(), baseline_pending);
        let cleared = adapter.load_config().unwrap().unwrap();
        assert_eq!(cleared["llmSettings"]["providers"]["openai"]["apiKey"], "");
    }
}
