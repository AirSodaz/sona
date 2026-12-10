use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use serde::Deserialize;
use sona_core::sync::{LocalCredentialRecord, SyncCredentialStorePort, SyncError};

use crate::{SonaCoreBindingError, SonaCoreBindingResult};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LenientCredentialEnvelopeWire {
    #[serde(default)]
    records: Vec<LocalCredentialRecord>,
    #[serde(default)]
    failed_entity_ids: Vec<String>,
}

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

    fn require_registered(&self) -> Result<Arc<dyn FfiAppCredentialBridge>, SyncError> {
        self.registered().ok_or_else(|| {
            SyncError::SecretStore("No host app credential bridge is registered.".to_string())
        })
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
        let (records, failed_entity_ids) = self.list_local_credentials_lenient().await?;
        if !failed_entity_ids.is_empty() {
            return Err(SyncError::SecretStore(format!(
                "Host app credential store reported {} unreadable credential row(s): {}",
                failed_entity_ids.len(),
                failed_entity_ids.join(", ")
            )));
        }
        Ok(records)
    }

    async fn list_local_credentials_lenient(
        &self,
    ) -> Result<(Vec<LocalCredentialRecord>, Vec<String>), SyncError> {
        let callback = self.require_registered()?;
        let raw_json = callback
            .list_local_credentials_json()
            .await
            .map_err(credential_bridge_error)?;
        let trimmed = raw_json.trim();
        if trimmed.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let value: serde_json::Value = serde_json::from_str(trimmed)
            .map_err(|error| SyncError::LocalRepository(error.to_string()))?;
        match value {
            serde_json::Value::Array(_) => {
                let records: Vec<LocalCredentialRecord> = serde_json::from_value(value)
                    .map_err(|error| SyncError::LocalRepository(error.to_string()))?;
                Ok((records, Vec::new()))
            }
            serde_json::Value::Object(_) => {
                let envelope: LenientCredentialEnvelopeWire = serde_json::from_value(value)
                    .map_err(|error| SyncError::LocalRepository(error.to_string()))?;
                Ok((envelope.records, envelope.failed_entity_ids))
            }
            _ => Err(SyncError::LocalRepository(
                "Host app credential listing must return a JSON array or envelope object."
                    .to_string(),
            )),
        }
    }

    async fn upsert_local_credential(
        &self,
        record: &LocalCredentialRecord,
    ) -> Result<bool, SyncError> {
        let callback = self.require_registered()?;
        let record_json = serde_json::to_string(record)
            .map_err(|error| SyncError::LocalRepository(error.to_string()))?;
        callback
            .upsert_local_credential_json(record_json)
            .await
            .map_err(credential_bridge_error)
    }

    async fn delete_local_credential(&self, entity_id: &str) -> Result<(), SyncError> {
        let callback = self.require_registered()?;
        callback
            .delete_local_credential(entity_id.to_string())
            .await
            .map_err(credential_bridge_error)
    }
}

fn credential_bridge_error(error: SonaCoreBindingError) -> SyncError {
    SyncError::LocalRepository(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sona_core::sync::{CredentialCategory, SyncedCredentialPayload};
    use std::collections::BTreeMap;

    struct StubBridge {
        response: String,
    }

    #[async_trait]
    impl FfiAppCredentialBridge for StubBridge {
        async fn list_local_credentials_json(&self) -> SonaCoreBindingResult<String> {
            Ok(self.response.clone())
        }

        async fn upsert_local_credential_json(
            &self,
            _record_json: String,
        ) -> SonaCoreBindingResult<bool> {
            Ok(true)
        }

        async fn delete_local_credential(&self, _entity_id: String) -> SonaCoreBindingResult<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn host_app_credential_store_fails_closed_when_unregistered() {
        let store = HostAppCredentialStore::default();
        assert!(store.list_local_credentials().await.is_err());
        assert!(store.list_local_credentials_lenient().await.is_err());
        let sample = LocalCredentialRecord {
            entity_id: "llm_provider::openai".to_string(),
            payload: SyncedCredentialPayload {
                category: CredentialCategory::LlmProvider,
                target_id: "openai".to_string(),
                fields: BTreeMap::from([("apiKey".to_string(), "sk-1".to_string())]),
                updated_at_ms: 100,
            },
        };
        assert!(store.upsert_local_credential(&sample).await.is_err());
        assert!(
            store
                .delete_local_credential("llm_provider::openai")
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn host_app_credential_store_parses_array_and_lenient_envelope_formats() {
        let array_payload = json!([{
            "entityId": "llm_provider::openai",
            "payload": {
                "category": "llm_provider",
                "targetId": "openai",
                "fields": { "apiKey": "sk-arr" },
                "updatedAtMs": 42
            }
        }])
        .to_string();
        let store_arr = HostAppCredentialStore::new(Some(Arc::new(StubBridge {
            response: array_payload,
        })));
        let listed = store_arr.list_local_credentials().await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].entity_id, "llm_provider::openai");

        let envelope_payload = json!({
            "records": [{
                "entityId": "llm_provider::openai",
                "payload": {
                    "category": "llm_provider",
                    "targetId": "openai",
                    "fields": { "apiKey": "sk-env" },
                    "updatedAtMs": 55
                }
            }],
            "failedEntityIds": ["asr_online::deepgram"]
        })
        .to_string();
        let store_env = HostAppCredentialStore::new(Some(Arc::new(StubBridge {
            response: envelope_payload,
        })));
        let (records, failed) = store_env.list_local_credentials_lenient().await.unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(failed, vec!["asr_online::deepgram".to_string()]);

        let err = store_env.list_local_credentials().await.unwrap_err();
        assert!(err.to_string().contains("asr_online::deepgram"), "{err}");
    }
}
