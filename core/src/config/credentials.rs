use std::collections::BTreeMap;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::sync::{CredentialCategory, LocalCredentialRecord, SyncError, SyncedCredentialPayload};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CredentialStatus {
    pub entity_id: String,
    pub category: CredentialCategory,
    pub target_id: String,
    pub configured: bool,
    pub field_keys: Vec<String>,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub updated_at_ms: u64,
}

/// Platform-agnostic secure local credential store port.
/// Desktop implements this with OS Keyring master-key + SQLite AEAD envelope encryption;
/// Android implements it with AndroidKeyStore-backed encrypted storage.
#[async_trait]
pub trait LocalCredentialStorePort: Send + Sync {
    async fn list_statuses(&self) -> Result<Vec<CredentialStatus>, SyncError>;
    async fn list_records(&self) -> Result<Vec<LocalCredentialRecord>, SyncError>;
    async fn get_fields(
        &self,
        category: CredentialCategory,
        target_id: &str,
    ) -> Result<Option<BTreeMap<String, String>>, SyncError>;
    async fn set_fields(
        &self,
        category: CredentialCategory,
        target_id: &str,
        fields: BTreeMap<String, String>,
        updated_at_ms: u64,
    ) -> Result<(), SyncError>;
    async fn upsert_record(&self, record: &LocalCredentialRecord) -> Result<bool, SyncError>;
    async fn delete(&self, entity_id: &str) -> Result<(), SyncError>;
}

/// Every credential entity id still referenced by the portable config.
/// Rows for portable categories that are absent here are orphans and may be purged.
pub fn portable_credential_entity_ids(
    portable: &super::layered::PortableConfig,
) -> std::collections::BTreeSet<String> {
    let mut ids = std::collections::BTreeSet::new();
    for id in portable.llm_catalog.providers.keys() {
        ids.insert(CredentialCategory::LlmProvider.entity_id(id));
    }
    for id in portable.llm_catalog.models.keys() {
        ids.insert(CredentialCategory::LlmModel.entity_id(id));
    }
    for id in portable.asr_providers.online.keys() {
        ids.insert(CredentialCategory::AsrOnline.entity_id(id));
    }
    for server in &portable.media_servers.servers {
        let id = server.id.trim();
        if !id.is_empty() {
            ids.insert(CredentialCategory::MediaServer.entity_id(id));
        }
    }
    ids
}

/// Returns true if a JSON field name represents a secret/credential key.
pub fn is_credential_field_key(key: &str) -> bool {
    let normalized: String = key
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    if normalized == "tokenlimitkey" || normalized == "tokenlimit" || normalized.ends_with("tokens")
    {
        return false;
    }
    normalized.contains("apikey")
        || normalized.contains("accesskey")
        || normalized.contains("appkey")
        || normalized.contains("privatekey")
        || normalized.contains("token")
        || normalized.contains("secret")
        || normalized.contains("password")
        || normalized.contains("credential")
}

fn extract_secret_fields(object: &Map<String, Value>) -> BTreeMap<String, String> {
    let mut fields = BTreeMap::new();
    for (key, value) in object {
        if is_credential_field_key(key)
            && let Some(secret) = value.as_str()
            && !secret.trim().is_empty()
        {
            fields.insert(key.clone(), secret.to_string());
        }
    }
    fields
}

fn make_record(
    category: CredentialCategory,
    target_id: impl Into<String>,
    fields: BTreeMap<String, String>,
    updated_at_ms: u64,
) -> Option<LocalCredentialRecord> {
    if fields.is_empty() {
        return None;
    }
    let raw_target_id = target_id.into();
    let trimmed = raw_target_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    let target_id = trimmed.to_string();
    let entity_id = category.entity_id(&target_id);
    Some(LocalCredentialRecord {
        entity_id,
        payload: SyncedCredentialPayload {
            category,
            target_id,
            fields,
            updated_at_ms,
        },
    })
}

/// Extracts structured credential records from a Desktop `app_config` JSON object.
pub fn extract_config_credentials(
    config: &Value,
    updated_at_ms: u64,
) -> Vec<LocalCredentialRecord> {
    let Some(root) = super::layered::unwrap_app_config_payload(config).as_object() else {
        return Vec::new();
    };
    let mut records = Vec::new();

    if let Some(llm) = root.get("llmSettings").and_then(Value::as_object) {
        if let Some(providers) = llm.get("providers").and_then(Value::as_object) {
            for (provider_id, provider_value) in providers {
                if let Some(obj) = provider_value.as_object()
                    && let Some(record) = make_record(
                        CredentialCategory::LlmProvider,
                        provider_id,
                        extract_secret_fields(obj),
                        updated_at_ms,
                    )
                {
                    records.push(record);
                }
            }
        }
        if let Some(models) = llm.get("models").and_then(Value::as_object) {
            for (model_id, model_value) in models {
                if let Some(obj) = model_value.as_object()
                    && let Some(record) = make_record(
                        CredentialCategory::LlmModel,
                        model_id,
                        extract_secret_fields(obj),
                        updated_at_ms,
                    )
                {
                    records.push(record);
                }
            }
        }
    }

    if let Some(asr) = root.get("asr").and_then(Value::as_object)
        && let Some(providers) = asr.get("providers").and_then(Value::as_object)
    {
        if let Some(online) = providers.get("online").and_then(Value::as_object) {
            for (provider_id, provider_value) in online {
                if let Some(obj) = provider_value.as_object()
                    && let Some(record) = make_record(
                        CredentialCategory::AsrOnline,
                        provider_id,
                        extract_secret_fields(obj),
                        updated_at_ms,
                    )
                {
                    records.push(record);
                }
            }
        }
        for (legacy_key, canonical_id) in [
            ("volcengineDoubao", "volcengine-doubao"),
            ("volcengine_doubao", "volcengine-doubao"),
            ("groqWhisper", "groq-whisper"),
            ("groq_whisper", "groq-whisper"),
        ] {
            if let Some(obj) = providers.get(legacy_key).and_then(Value::as_object)
                && !records
                    .iter()
                    .any(|r| r.entity_id == CredentialCategory::AsrOnline.entity_id(canonical_id))
                && let Some(record) = make_record(
                    CredentialCategory::AsrOnline,
                    canonical_id,
                    extract_secret_fields(obj),
                    updated_at_ms,
                )
            {
                records.push(record);
            }
        }
    }

    if let Some(media_servers) = root
        .get("mediaServers")
        .or_else(|| root.get("media_servers"))
        .and_then(Value::as_array)
    {
        for server in media_servers {
            if let Some(obj) = server.as_object()
                && let Some(id) = obj.get("id").and_then(Value::as_str)
                && let Some(record) = make_record(
                    CredentialCategory::MediaServer,
                    id,
                    extract_secret_fields(obj),
                    updated_at_ms,
                )
            {
                records.push(record);
            }
        }
    } else if let Some(emby_key) = root
        .get("embyApiKey")
        .or_else(|| root.get("emby_api_key"))
        .or_else(|| root.get("embyToken"))
        .or_else(|| root.get("emby_token"))
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
    {
        let mut fields = BTreeMap::new();
        fields.insert("apiKey".to_string(), emby_key.to_string());
        if let Some(record) = make_record(
            CredentialCategory::MediaServer,
            "default-emby",
            fields,
            updated_at_ms,
        ) {
            records.push(record);
        }
    }

    if let Some(api_key) = root
        .get("httpServerApiKey")
        .or_else(|| root.get("http_server_api_key"))
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
    {
        let mut fields = BTreeMap::new();
        fields.insert("apiKey".to_string(), api_key.to_string());
        if let Some(record) = make_record(
            CredentialCategory::HttpApiServer,
            "default",
            fields,
            updated_at_ms,
        ) {
            records.push(record);
        }
    }

    records
}

fn ensure_object_field<'a>(
    parent: &'a mut Map<String, Value>,
    key: &str,
) -> &'a mut Map<String, Value> {
    if !parent.get(key).is_some_and(Value::is_object) {
        parent.insert(key.to_string(), Value::Object(Map::new()));
    }
    parent
        .get_mut(key)
        .and_then(Value::as_object_mut)
        .expect("inserted object")
}

/// Applies a credential record into a Desktop `app_config` JSON object.
/// Returns `true` if the configuration object was modified.
pub fn upsert_config_credential(config: &mut Value, record: &LocalCredentialRecord) -> bool {
    let Some(root) = super::layered::unwrap_app_config_payload_mut(config).as_object_mut() else {
        return false;
    };
    let payload = &record.payload;
    if payload.fields.is_empty() {
        return false;
    }

    match payload.category {
        CredentialCategory::LlmProvider => {
            let llm = ensure_object_field(root, "llmSettings");
            let providers = ensure_object_field(llm, "providers");
            let target = ensure_object_field(providers, &payload.target_id);
            apply_fields_to_map(target, &payload.fields)
        }
        CredentialCategory::LlmModel => {
            let llm = ensure_object_field(root, "llmSettings");
            let models = ensure_object_field(llm, "models");
            let target = ensure_object_field(models, &payload.target_id);
            apply_fields_to_map(target, &payload.fields)
        }
        CredentialCategory::AsrOnline
        | CredentialCategory::AsrBatch
        | CredentialCategory::AsrStreaming => {
            let asr = ensure_object_field(root, "asr");
            let providers = ensure_object_field(asr, "providers");
            let online = ensure_object_field(providers, "online");
            let target = ensure_object_field(online, &payload.target_id);
            apply_fields_to_map(target, &payload.fields)
        }
        CredentialCategory::MediaServer => {
            let mut changed = false;
            let servers_key = if root.contains_key("mediaServers") {
                "mediaServers"
            } else if root.contains_key("media_servers") {
                "media_servers"
            } else {
                "mediaServers"
            };
            if let Some(Value::Array(items)) = root.get_mut(servers_key) {
                for item in items.iter_mut() {
                    if let Some(obj) = item.as_object_mut()
                        && obj.get("id").and_then(Value::as_str) == Some(payload.target_id.as_str())
                    {
                        changed |= apply_fields_to_map(obj, &payload.fields);
                    }
                }
            }
            if !changed
                && payload.target_id == "default-emby"
                && let Some(api_key) = payload.fields.get("apiKey")
                && root.contains_key("embyServerUrl")
            {
                let current = root.get("embyApiKey").and_then(Value::as_str).unwrap_or("");
                if current != api_key {
                    root.insert("embyApiKey".to_string(), Value::String(api_key.clone()));
                    changed = true;
                }
            }
            changed
        }
        CredentialCategory::HttpApiServer => {
            let Some(api_key) = payload
                .fields
                .get("apiKey")
                .or_else(|| payload.fields.get("api_key"))
            else {
                return false;
            };
            let current = root
                .get("httpServerApiKey")
                .and_then(Value::as_str)
                .unwrap_or("");
            if current == api_key {
                false
            } else {
                root.insert(
                    "httpServerApiKey".to_string(),
                    Value::String(api_key.clone()),
                );
                true
            }
        }
    }
}

/// Clears sensitive fields for a given credential entity ID from a Desktop `app_config` JSON object.
pub fn delete_config_credential(config: &mut Value, entity_id: &str) -> bool {
    let Some(category) = CredentialCategory::from_entity_id(entity_id) else {
        return false;
    };
    let target_id = &entity_id[category.entity_prefix().len()..];
    let Some(root) = super::layered::unwrap_app_config_payload_mut(config).as_object_mut() else {
        return false;
    };

    match category {
        CredentialCategory::LlmProvider => root
            .get_mut("llmSettings")
            .and_then(Value::as_object_mut)
            .and_then(|llm| llm.get_mut("providers"))
            .and_then(Value::as_object_mut)
            .and_then(|providers| providers.get_mut(target_id))
            .and_then(Value::as_object_mut)
            .is_some_and(clear_secret_fields),
        CredentialCategory::LlmModel => root
            .get_mut("llmSettings")
            .and_then(Value::as_object_mut)
            .and_then(|llm| llm.get_mut("models"))
            .and_then(Value::as_object_mut)
            .and_then(|models| models.get_mut(target_id))
            .and_then(Value::as_object_mut)
            .is_some_and(clear_secret_fields),
        CredentialCategory::AsrOnline
        | CredentialCategory::AsrBatch
        | CredentialCategory::AsrStreaming => root
            .get_mut("asr")
            .and_then(Value::as_object_mut)
            .and_then(|asr| asr.get_mut("providers"))
            .and_then(Value::as_object_mut)
            .and_then(|providers| providers.get_mut("online"))
            .and_then(Value::as_object_mut)
            .and_then(|online| online.get_mut(target_id))
            .and_then(Value::as_object_mut)
            .is_some_and(clear_secret_fields),
        CredentialCategory::MediaServer => {
            let mut changed = false;
            for key in ["mediaServers", "media_servers"] {
                if let Some(Value::Array(items)) = root.get_mut(key) {
                    for item in items.iter_mut() {
                        if let Some(obj) = item.as_object_mut()
                            && obj.get("id").and_then(Value::as_str) == Some(target_id)
                        {
                            changed |= clear_secret_fields(obj);
                        }
                    }
                }
            }
            if target_id == "default-emby" {
                for legacy_key in ["embyApiKey", "emby_api_key", "embyToken", "emby_token"] {
                    if let Some(Value::String(s)) = root.get_mut(legacy_key)
                        && !s.is_empty()
                    {
                        *s = String::new();
                        changed = true;
                    }
                }
            }
            changed
        }
        CredentialCategory::HttpApiServer => {
            let mut changed = false;
            for key in ["httpServerApiKey", "http_server_api_key"] {
                if let Some(Value::String(s)) = root.get_mut(key)
                    && !s.is_empty()
                {
                    *s = String::new();
                    changed = true;
                }
            }
            changed
        }
    }
}

fn apply_fields_to_map(target: &mut Map<String, Value>, fields: &BTreeMap<String, String>) -> bool {
    let mut changed = false;
    for (key, value) in fields {
        let same = target.get(key).and_then(Value::as_str) == Some(value.as_str());
        if !same {
            target.insert(key.clone(), Value::String(value.clone()));
            changed = true;
        }
    }
    changed
}

fn clear_secret_fields(target: &mut Map<String, Value>) -> bool {
    let mut changed = false;
    for (key, value) in target.iter_mut() {
        if is_credential_field_key(key)
            && let Value::String(s) = value
            && !s.is_empty()
        {
            *s = String::new();
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extracts_and_restores_all_credential_categories() {
        let config = json!({
            "httpServerApiKey": "http-secret",
            "llmSettings": {
                "providers": {
                    "openai": { "apiKey": "sk-openai", "baseUrl": "https://api.openai.com" }
                },
                "models": {
                    "custom-1": { "apiKey": "sk-custom" }
                }
            },
            "asr": {
                "providers": {
                    "online": {
                        "deepgram": { "apiKey": "dg-secret" }
                    }
                }
            },
            "mediaServers": [
                {
                    "id": "emby-home",
                    "name": "Home",
                    "serverType": "emby",
                    "serverUrl": "https://emby.local",
                    "apiKey": "emby-secret"
                }
            ]
        });

        let extracted = extract_config_credentials(&config, 1_000);
        assert_eq!(extracted.len(), 5);

        let mut target = json!({
            "mediaServers": [
                {
                    "id": "emby-home",
                    "name": "Home",
                    "serverType": "emby",
                    "serverUrl": "https://emby.local",
                    "apiKey": ""
                }
            ]
        });
        for record in &extracted {
            assert!(upsert_config_credential(&mut target, record));
        }

        assert_eq!(target["httpServerApiKey"], "http-secret");
        assert_eq!(
            target["llmSettings"]["providers"]["openai"]["apiKey"],
            "sk-openai"
        );
        assert_eq!(
            target["llmSettings"]["models"]["custom-1"]["apiKey"],
            "sk-custom"
        );
        assert_eq!(
            target["asr"]["providers"]["online"]["deepgram"]["apiKey"],
            "dg-secret"
        );
        assert_eq!(target["mediaServers"][0]["apiKey"], "emby-secret");

        assert!(delete_config_credential(
            &mut target,
            "http_api_server::default"
        ));
        assert_eq!(target["httpServerApiKey"], "");

        let mut legacy_emby = json!({
            "embyServerUrl": "https://emby.local",
            "embyApiKey": "legacy-key",
            "embyToken": "legacy-token"
        });
        assert!(delete_config_credential(
            &mut legacy_emby,
            "media_server::default-emby"
        ));
        assert_eq!(legacy_emby["embyApiKey"], "");
        assert_eq!(legacy_emby["embyToken"], "");
    }

    #[test]
    fn credential_key_classifier_excludes_token_limits_and_includes_access_app_private_keys() {
        assert!(!is_credential_field_key("maxOutputTokens"));
        assert!(!is_credential_field_key("maxTokens"));
        assert!(!is_credential_field_key("maxCompletionTokens"));
        assert!(!is_credential_field_key("tokenLimitKey"));
        assert!(!is_credential_field_key("token_limit"));

        assert!(is_credential_field_key("apiKey"));
        assert!(is_credential_field_key("accessKey"));
        assert!(is_credential_field_key("appKey"));
        assert!(is_credential_field_key("privateKey"));
        assert!(is_credential_field_key("accessToken"));
        assert!(is_credential_field_key("secretKey"));
    }

    #[test]
    fn wrapped_sona_config_envelopes_extract_upsert_and_delete_credentials() {
        let mut wrapped = json!({
            "sona-config": {
                "httpServerApiKey": "http-wrapped",
                "llmSettings": {
                    "providers": {
                        "openai": { "apiKey": "sk-wrapped" }
                    }
                },
                "asr": {
                    "providers": {
                        "online": {
                            "volcengine-doubao": {
                                "apiKey": "volc-key",
                                "appKey": "volc-app",
                                "accessKey": "volc-access"
                            }
                        }
                    }
                }
            }
        });

        let extracted = extract_config_credentials(&wrapped, 500);
        assert_eq!(extracted.len(), 3);
        let volc = extracted
            .iter()
            .find(|r| r.entity_id == "asr_online::volcengine-doubao")
            .expect("volc credential");
        assert_eq!(
            volc.payload.fields.get("appKey").map(String::as_str),
            Some("volc-app")
        );
        assert_eq!(
            volc.payload.fields.get("accessKey").map(String::as_str),
            Some("volc-access")
        );

        assert!(upsert_config_credential(
            &mut wrapped,
            &LocalCredentialRecord {
                entity_id: "llm_provider::anthropic".to_string(),
                payload: SyncedCredentialPayload {
                    category: CredentialCategory::LlmProvider,
                    target_id: "anthropic".to_string(),
                    fields: BTreeMap::from([("apiKey".to_string(), "sk-ant".to_string())]),
                    updated_at_ms: 600,
                },
            }
        ));
        assert_eq!(
            wrapped["sona-config"]["llmSettings"]["providers"]["anthropic"]["apiKey"],
            "sk-ant"
        );
        assert!(wrapped.get("llmSettings").is_none());

        assert!(delete_config_credential(
            &mut wrapped,
            "http_api_server::default"
        ));
        assert_eq!(wrapped["sona-config"]["httpServerApiKey"], "");
    }
}
