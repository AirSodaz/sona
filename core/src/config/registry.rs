use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::ConfigError;
use super::credentials::is_credential_field_key;
use super::defaults::{DEFAULT_POLISH_PRESET_ID, DEFAULT_SUMMARY_TEMPLATE_ID};
use super::layered::{
    AsrProvidersPortableConfig, CREDENTIAL_ID_MAP_KEYS, LlmCatalogPortableConfig,
    MediaServerMetadata, OnlineAsrProviderPortableConfig, PortableConfig, normalize_id_string,
    strip_secret_keys_from_value,
};
use crate::sync::SyncScopeConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortableScopeGate {
    AiAndAsrConfigs,
    TemplatesAndPrompts,
    MediaServers,
    Vocabularies,
}

impl PortableScopeGate {
    pub fn allows(self, scope: &SyncScopeConfig) -> bool {
        match self {
            Self::AiAndAsrConfigs => scope.ai_and_asr_configs,
            Self::TemplatesAndPrompts => scope.templates_and_prompts,
            Self::MediaServers => scope.media_servers,
            Self::Vocabularies => scope.vocabularies,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortableMergePolicy {
    Overwrite,
    PreserveLocalhostEntries,
}

pub struct PortableRegistryEntry {
    pub wire_key: &'static str,
    pub entity_id: &'static str,
    pub scope_gate: PortableScopeGate,
    pub merge_policy: PortableMergePolicy,
    pub extract: fn(&PortableConfig) -> Option<Value>,
    pub cleared_wire_value: Option<fn() -> Value>,
    pub apply: fn(&mut PortableConfig, &Value) -> Result<(), ConfigError>,
    pub remove: fn(&mut PortableConfig),
}

pub const PORTABLE_CONFIG_ENTRIES: &[PortableRegistryEntry] = &[
    PortableRegistryEntry {
        wire_key: "asr.providers",
        entity_id: "app-config::asr.providers",
        scope_gate: PortableScopeGate::AiAndAsrConfigs,
        merge_policy: PortableMergePolicy::PreserveLocalhostEntries,
        extract: extract_asr_providers,
        cleared_wire_value: None,
        apply: apply_asr_providers,
        remove: remove_asr_providers,
    },
    PortableRegistryEntry {
        wire_key: "llm.providers",
        entity_id: "app-config::llm.providers",
        scope_gate: PortableScopeGate::AiAndAsrConfigs,
        merge_policy: PortableMergePolicy::PreserveLocalhostEntries,
        extract: extract_llm_providers,
        cleared_wire_value: None,
        apply: apply_llm_providers,
        remove: remove_llm_providers,
    },
    PortableRegistryEntry {
        wire_key: "summaryEnabled",
        entity_id: "app-config::summaryEnabled",
        scope_gate: PortableScopeGate::TemplatesAndPrompts,
        merge_policy: PortableMergePolicy::Overwrite,
        extract: |cfg| Some(json!(cfg.text_processing.summary_enabled)),
        cleared_wire_value: None,
        apply: apply_summary_enabled,
        remove: |cfg| cfg.text_processing.summary_enabled = true,
    },
    PortableRegistryEntry {
        wire_key: "summaryTemplateId",
        entity_id: "app-config::summaryTemplateId",
        scope_gate: PortableScopeGate::TemplatesAndPrompts,
        merge_policy: PortableMergePolicy::Overwrite,
        extract: |cfg| Some(json!(cfg.text_processing.summary_template_id)),
        cleared_wire_value: None,
        apply: apply_summary_template_id,
        remove: |cfg| {
            cfg.text_processing.summary_template_id = DEFAULT_SUMMARY_TEMPLATE_ID.to_string();
        },
    },
    PortableRegistryEntry {
        wire_key: "polishPresetId",
        entity_id: "app-config::polishPresetId",
        scope_gate: PortableScopeGate::TemplatesAndPrompts,
        merge_policy: PortableMergePolicy::Overwrite,
        extract: |cfg| Some(json!(cfg.text_processing.polish_preset_id)),
        cleared_wire_value: None,
        apply: apply_polish_preset_id,
        remove: |cfg| {
            cfg.text_processing.polish_preset_id = DEFAULT_POLISH_PRESET_ID.to_string();
        },
    },
    PortableRegistryEntry {
        wire_key: "polishKeywords",
        entity_id: "app-config::polishKeywords",
        scope_gate: PortableScopeGate::TemplatesAndPrompts,
        merge_policy: PortableMergePolicy::Overwrite,
        extract: |cfg| Some(json!(cfg.text_processing.polish_keywords)),
        cleared_wire_value: None,
        apply: apply_polish_keywords,
        remove: |cfg| cfg.text_processing.polish_keywords.clear(),
    },
    PortableRegistryEntry {
        wire_key: "polishContext",
        entity_id: "app-config::polishContext",
        scope_gate: PortableScopeGate::TemplatesAndPrompts,
        merge_policy: PortableMergePolicy::Overwrite,
        extract: |cfg| {
            cfg.text_processing
                .polish_context
                .as_ref()
                .map(|v| json!(v))
        },
        cleared_wire_value: Some(|| Value::Null),
        apply: apply_polish_context,
        remove: |cfg| cfg.text_processing.polish_context = None,
    },
    PortableRegistryEntry {
        wire_key: "polishScenario",
        entity_id: "app-config::polishScenario",
        scope_gate: PortableScopeGate::TemplatesAndPrompts,
        merge_policy: PortableMergePolicy::Overwrite,
        extract: |cfg| {
            cfg.text_processing
                .polish_scenario
                .as_ref()
                .map(|v| json!(v))
        },
        cleared_wire_value: Some(|| Value::Null),
        apply: apply_polish_scenario,
        remove: |cfg| cfg.text_processing.polish_scenario = None,
    },
    PortableRegistryEntry {
        wire_key: "mediaServers",
        entity_id: "app-config::mediaServers",
        scope_gate: PortableScopeGate::MediaServers,
        merge_policy: PortableMergePolicy::Overwrite,
        extract: extract_media_servers,
        cleared_wire_value: None,
        apply: apply_media_servers,
        remove: |cfg| {
            cfg.media_servers.servers.clear();
            cfg.media_servers.active_media_server_id = None;
        },
    },
    PortableRegistryEntry {
        wire_key: "activeMediaServerId",
        entity_id: "app-config::activeMediaServerId",
        scope_gate: PortableScopeGate::MediaServers,
        merge_policy: PortableMergePolicy::Overwrite,
        extract: |cfg| {
            cfg.media_servers
                .active_media_server_id
                .as_ref()
                .map(|id| json!(id))
        },
        cleared_wire_value: Some(|| Value::Null),
        apply: apply_active_media_server_id,
        remove: |cfg| cfg.media_servers.active_media_server_id = None,
    },
    PortableRegistryEntry {
        wire_key: "dictionaryContent",
        entity_id: "app-config::dictionaryContent",
        scope_gate: PortableScopeGate::Vocabularies,
        merge_policy: PortableMergePolicy::Overwrite,
        extract: |cfg| {
            if cfg.dictionary_content.is_empty() {
                None
            } else {
                Some(json!(cfg.dictionary_content))
            }
        },
        cleared_wire_value: Some(|| json!("")),
        apply: apply_dictionary_content,
        remove: |cfg| cfg.dictionary_content.clear(),
    },
];

pub const RETIRED_SETTING_KEYS: &[&str] = &[
    // Historical retired keys
    "autoPolish",
    "autoPolishFrequency",
    "autoTranslate",
    "autoSummary",
    // Moved to DeviceConfig in Phase 1
    "language",
    "liveLanguage",
    "batchLanguage",
    "enableTimeline",
    "enableITN",
    "batchVadEnabled",
    "vadBufferSize",
    "liveVadBufferSize",
    "batchVadBufferSize",
    "maxConcurrent",
    "translationLanguage",
    "llmRequestTimeoutSeconds",
    "asr.selections",
    "llm.activeSelection",
];

pub const RETIRED_SETTING_ENTITY_IDS: &[&str] = &[
    "app-config::autoPolish",
    "app-config::autoPolishFrequency",
    "app-config::autoTranslate",
    "app-config::autoSummary",
    "app-config::language",
    "app-config::liveLanguage",
    "app-config::batchLanguage",
    "app-config::enableTimeline",
    "app-config::enableITN",
    "app-config::batchVadEnabled",
    "app-config::vadBufferSize",
    "app-config::liveVadBufferSize",
    "app-config::batchVadBufferSize",
    "app-config::maxConcurrent",
    "app-config::translationLanguage",
    "app-config::llmRequestTimeoutSeconds",
    "app-config::asr.selections",
    "app-config::llm.activeSelection",
];

pub fn find_portable_entry_by_key(wire_key: &str) -> Option<&'static PortableRegistryEntry> {
    PORTABLE_CONFIG_ENTRIES
        .iter()
        .find(|entry| entry.wire_key == wire_key)
}

pub fn find_portable_entry_by_entity_id(entity_id: &str) -> Option<&'static PortableRegistryEntry> {
    PORTABLE_CONFIG_ENTRIES
        .iter()
        .find(|entry| entry.entity_id == entity_id)
}

pub fn is_retired_setting_key(wire_key: &str) -> bool {
    RETIRED_SETTING_KEYS.contains(&wire_key)
}

pub fn is_retired_setting_entity_id(entity_id: &str) -> bool {
    entity_id
        .strip_prefix("app-config::")
        .is_some_and(is_retired_setting_key)
}

pub fn is_legacy_envelope_setting_key(wire_key: &str) -> bool {
    matches!(wire_key, "asr" | "llmSettings")
}

pub fn is_legacy_envelope_entity_id(entity_id: &str) -> bool {
    entity_id
        .strip_prefix("app-config::")
        .is_some_and(is_legacy_envelope_setting_key)
}

pub fn is_supported_setting_key(wire_key: &str) -> bool {
    find_portable_entry_by_key(wire_key).is_some()
        || is_retired_setting_key(wire_key)
        || is_legacy_envelope_setting_key(wire_key)
}

pub fn is_supported_setting_entity_id(entity_id: &str) -> bool {
    entity_id
        .strip_prefix("app-config::")
        .is_some_and(is_supported_setting_key)
}

/// Applies legacy full-envelope keys (`app-config::asr` or `app-config::llmSettings`) received from
/// pre-split peers: only extracts provider/catalog metadata into `PortableConfig`, ignoring local
/// engine selections and stripping all secret keys.
pub fn apply_legacy_envelope_setting(
    portable: &mut PortableConfig,
    wire_key: &str,
    value: &Value,
) -> Result<(), ConfigError> {
    match wire_key {
        "asr" => {
            if let Some(providers) = value.get("providers") {
                apply_asr_providers(portable, providers)?;
            }
            Ok(())
        }
        "llmSettings" => {
            let Some(incoming_map) = value.as_object() else {
                return Ok(());
            };
            let mut filtered = Map::new();
            for key in ["providers", "customProviders", "models", "modelOrder"] {
                if let Some(val) = incoming_map.get(key) {
                    filtered.insert(key.to_string(), val.clone());
                }
            }
            if !filtered.is_empty() {
                apply_llm_providers(portable, &Value::Object(filtered))?;
            }
            Ok(())
        }
        _ => Err(ConfigError::Validation {
            field: wire_key.to_string(),
            reason: format!("Unsupported legacy envelope setting key: {wire_key}"),
        }),
    }
}

pub fn is_localhost_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return false;
    }
    let after_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(trimmed);
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .trim();
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, hp)| hp)
        .unwrap_or(authority);
    let host = if let Some(bracketed) = host_port.strip_prefix('[') {
        bracketed
            .split(']')
            .next()
            .map(|inner| format!("[{}]", inner.to_ascii_lowercase()))
            .unwrap_or_default()
    } else {
        host_port
            .split(':')
            .next()
            .unwrap_or("")
            .trim_end_matches('.')
            .to_ascii_lowercase()
    };
    matches!(
        host.as_str(),
        "localhost" | "127.0.0.1" | "0.0.0.0" | "[::1]"
    )
}

const ENDPOINT_FIELD_KEYS: &[&str] = &[
    "baseUrl",
    "apiHost",
    "endpoint",
    "url",
    "batchEndpoint",
    "streamingEndpoint",
];

pub fn sanitize_portable_providers(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(_, val)| !val.as_object().is_some_and(has_localhost_endpoint))
                .map(|(k, v)| (k.clone(), sanitize_portable_providers(v)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .filter(|val| !val.as_object().is_some_and(has_localhost_endpoint))
                .map(sanitize_portable_providers)
                .collect(),
        ),
        _ => value.clone(),
    }
}

pub fn redact_sensitive_config(value: &Value, strip_paths: bool, root_is_id_map: bool) -> Value {
    match value {
        Value::Object(object) => Value::Object(
            object
                .iter()
                .filter(|(key, _)| root_is_id_map || !is_sensitive_key(key, strip_paths))
                .map(|(key, value)| {
                    let child_is_id_map = (!root_is_id_map
                        && CREDENTIAL_ID_MAP_KEYS.contains(&key.as_str()))
                        || (root_is_id_map && key == "online");
                    (
                        key.clone(),
                        redact_sensitive_config(value, strip_paths, child_is_id_map),
                    )
                })
                .collect(),
        ),
        Value::Array(values) => Value::Array(
            values
                .iter()
                .map(|value| redact_sensitive_config(value, strip_paths, false))
                .collect(),
        ),
        _ => value.clone(),
    }
}

fn is_sensitive_key(key: &str, strip_paths: bool) -> bool {
    is_credential_field_key(key)
        || (strip_paths && {
            let normalized = key
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>();
            normalized.ends_with("path") || normalized.contains("directory")
        })
}

fn has_localhost_endpoint(obj: &Map<String, Value>) -> bool {
    ENDPOINT_FIELD_KEYS
        .iter()
        .filter_map(|k| obj.get(*k).and_then(Value::as_str))
        .any(is_localhost_url)
}

pub fn preserve_local_localhost_providers(existing: &Value, merged: &Value) -> Value {
    match (existing, merged) {
        (Value::Object(existing_map), Value::Object(merged_map)) => {
            let mut out = merged_map.clone();
            for (key, existing_val) in existing_map {
                if let Some(obj) = existing_val.as_object()
                    && has_localhost_endpoint(obj)
                {
                    out.entry(key.clone())
                        .or_insert_with(|| existing_val.clone());
                } else if let Some(merged_child) = out.get(key).cloned() {
                    out.insert(
                        key.clone(),
                        preserve_local_localhost_providers(existing_val, &merged_child),
                    );
                }
            }
            Value::Object(out)
        }
        (Value::Array(existing_arr), Value::Array(merged_arr)) => {
            let mut out = merged_arr.clone();
            let existing_ids: BTreeSet<String> = out
                .iter()
                .filter_map(|v| v.as_object()?.get("id")?.as_str().map(str::to_string))
                .collect();
            for item in existing_arr {
                let Some(obj) = item.as_object() else {
                    continue;
                };
                if !has_localhost_endpoint(obj) {
                    continue;
                }
                if let Some(id) = obj.get("id").and_then(Value::as_str)
                    && !existing_ids.contains(id)
                {
                    out.push(item.clone());
                }
            }
            Value::Array(out)
        }
        _ => merged.clone(),
    }
}

pub fn preserve_local_localhost_custom_provider_entries(
    existing_custom: &Value,
    merged_custom: &Value,
    existing_providers: Option<&Value>,
) -> Value {
    let Some(providers_map) = existing_providers.and_then(Value::as_object) else {
        return merged_custom.clone();
    };
    let is_local_custom = |id: &str| {
        providers_map
            .get(id)
            .and_then(Value::as_object)
            .is_some_and(has_localhost_endpoint)
    };
    match (existing_custom, merged_custom) {
        (Value::Object(existing_map), Value::Object(merged_map)) => {
            let mut out = merged_map.clone();
            for (key, val) in existing_map {
                let id = val
                    .as_object()
                    .and_then(|o| o.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or(key.as_str());
                if is_local_custom(id) {
                    out.entry(key.clone()).or_insert_with(|| val.clone());
                }
            }
            Value::Object(out)
        }
        (Value::Array(existing_arr), Value::Array(merged_arr)) => {
            let mut out = merged_arr.clone();
            let existing_ids: BTreeSet<String> = out
                .iter()
                .filter_map(|v| v.as_object()?.get("id")?.as_str().map(str::to_string))
                .collect();
            for item in existing_arr {
                let Some(obj) = item.as_object() else {
                    continue;
                };
                if let Some(id) = obj.get("id").and_then(Value::as_str)
                    && is_local_custom(id)
                    && !existing_ids.contains(id)
                {
                    out.push(item.clone());
                }
            }
            Value::Array(out)
        }
        _ => merged_custom.clone(),
    }
}

fn extract_asr_providers(portable: &PortableConfig) -> Option<Value> {
    let val = serde_json::to_value(&portable.asr_providers).ok()?;
    Some(sanitize_portable_providers(&redact_sensitive_config(
        &val, false, false,
    )))
}

fn apply_asr_providers(portable: &mut PortableConfig, value: &Value) -> Result<(), ConfigError> {
    let previous = portable.asr_providers.clone();
    let mut incoming = redact_sensitive_config(value, false, false);
    strip_secret_keys_from_value(&mut incoming, false);
    let existing = serde_json::to_value(&portable.asr_providers).map_err(ConfigError::Json)?;
    let merged = preserve_local_localhost_providers(&existing, &incoming);
    let mut parsed =
        serde_json::from_value::<AsrProvidersPortableConfig>(merged).map_err(ConfigError::Json)?;
    for (id, provider) in parsed.online.iter_mut() {
        if let Some(prev) = previous.online.get(id) {
            super::layered::merge_missing_extra(&mut provider.extra, &prev.extra);
        }
    }
    super::layered::merge_missing_extra(&mut parsed.extra, &previous.extra);
    for (legacy_key, canonical_id) in [
        ("volcengineDoubao", "volcengine-doubao"),
        ("volcengine_doubao", "volcengine-doubao"),
        ("groqWhisper", "groq-whisper"),
        ("groq_whisper", "groq-whisper"),
    ] {
        if let Some(legacy_val) = parsed.extra.remove(legacy_key)
            && !parsed.online.contains_key(canonical_id)
            && let Ok(provider) =
                serde_json::from_value::<OnlineAsrProviderPortableConfig>(legacy_val)
        {
            parsed.online.insert(canonical_id.to_string(), provider);
        }
    }
    portable.asr_providers = parsed;
    Ok(())
}

fn remove_asr_providers(portable: &mut PortableConfig) {
    if apply_asr_providers(portable, &json!({ "online": {} })).is_err() {
        portable.asr_providers = AsrProvidersPortableConfig::default();
    }
}

fn collect_localhost_provider_ids(providers: Option<&Value>) -> BTreeSet<String> {
    providers
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter(|(_, val)| val.as_object().is_some_and(has_localhost_endpoint))
                .map(|(id, _)| id.clone())
                .collect()
        })
        .unwrap_or_default()
}

fn is_local_llm_model_entry(val: &Value, local_provider_ids: &BTreeSet<String>) -> bool {
    let Some(obj) = val.as_object() else {
        return false;
    };
    if has_localhost_endpoint(obj) {
        return true;
    }
    obj.get("provider")
        .and_then(Value::as_str)
        .is_some_and(|provider_id| local_provider_ids.contains(provider_id))
}

fn collect_localhost_model_ids(
    models: Option<&Value>,
    local_provider_ids: &BTreeSet<String>,
) -> BTreeSet<String> {
    models
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter(|(_, val)| is_local_llm_model_entry(val, local_provider_ids))
                .map(|(id, _)| id.clone())
                .collect()
        })
        .unwrap_or_default()
}

fn preserve_local_llm_models(
    existing_models: &Value,
    incoming_models: &Value,
    local_provider_ids: &BTreeSet<String>,
) -> Value {
    let Some(existing_map) = existing_models.as_object() else {
        return incoming_models.clone();
    };
    let mut out = incoming_models.as_object().cloned().unwrap_or_default();
    for (id, val) in existing_map {
        if is_local_llm_model_entry(val, local_provider_ids) {
            out.entry(id.clone()).or_insert_with(|| val.clone());
        }
    }
    Value::Object(out)
}

fn preserve_local_llm_model_order(
    existing_order: &Value,
    incoming_order: &Value,
    local_model_ids: &BTreeSet<String>,
) -> Value {
    let Some(incoming_arr) = incoming_order.as_array() else {
        return incoming_order.clone();
    };
    let mut out = incoming_arr.clone();
    let mut seen: BTreeSet<String> = out
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    if let Some(existing_arr) = existing_order.as_array() {
        for item in existing_arr {
            if let Some(id) = item.as_str()
                && local_model_ids.contains(id)
                && seen.insert(id.to_string())
            {
                out.push(Value::String(id.to_string()));
            }
        }
    }
    for id in local_model_ids {
        if seen.insert(id.clone()) {
            out.push(Value::String(id.clone()));
        }
    }
    Value::Array(out)
}

fn filter_localhost_custom_providers(
    value: &Value,
    local_provider_ids: &BTreeSet<String>,
) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(key, val)| {
                    let id = val
                        .as_object()
                        .and_then(|o| o.get("id"))
                        .and_then(Value::as_str)
                        .unwrap_or(key.as_str());
                    !local_provider_ids.contains(id)
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .filter(|val| {
                    val.as_object()
                        .and_then(|o| o.get("id"))
                        .and_then(Value::as_str)
                        .is_none_or(|id| !local_provider_ids.contains(id))
                })
                .cloned()
                .collect(),
        ),
        _ => value.clone(),
    }
}

fn extract_llm_providers(portable: &PortableConfig) -> Option<Value> {
    let mut out = Map::new();
    let val = serde_json::to_value(&portable.llm_catalog).ok()?;
    let obj = val.as_object()?;
    let local_provider_ids = collect_localhost_provider_ids(obj.get("providers"));
    let local_model_ids = collect_localhost_model_ids(obj.get("models"), &local_provider_ids);

    for key in ["providers", "customProviders", "models", "modelOrder"] {
        if let Some(entry) = obj.get(key) {
            let mut sanitized =
                sanitize_portable_providers(&redact_sensitive_config(entry, false, true));
            if key == "customProviders" && !local_provider_ids.is_empty() {
                sanitized = filter_localhost_custom_providers(&sanitized, &local_provider_ids);
            } else if key == "models"
                && !local_model_ids.is_empty()
                && let Value::Object(models_map) = sanitized
            {
                sanitized = Value::Object(
                    models_map
                        .into_iter()
                        .filter(|(id, _)| !local_model_ids.contains(id))
                        .collect(),
                );
            } else if key == "modelOrder"
                && !local_model_ids.is_empty()
                && let Value::Array(order) = sanitized
            {
                sanitized = Value::Array(
                    order
                        .into_iter()
                        .filter(|item| item.as_str().is_none_or(|id| !local_model_ids.contains(id)))
                        .collect(),
                );
            }
            out.insert(key.to_string(), sanitized);
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(Value::Object(out))
    }
}

fn apply_llm_providers(portable: &mut PortableConfig, value: &Value) -> Result<(), ConfigError> {
    let previous = portable.llm_catalog.clone();
    let Some(incoming_map) = value.as_object() else {
        return Err(ConfigError::Validation {
            field: "llm.providers".to_string(),
            reason: "llm.providers must be a JSON object.".to_string(),
        });
    };
    let existing_val = serde_json::to_value(&portable.llm_catalog).map_err(ConfigError::Json)?;
    let mut current_map = existing_val.as_object().cloned().unwrap_or_default();
    let existing_providers_snapshot = current_map.get("providers").cloned();
    let local_provider_ids = collect_localhost_provider_ids(existing_providers_snapshot.as_ref());
    let local_model_ids =
        collect_localhost_model_ids(current_map.get("models"), &local_provider_ids);

    for key in ["providers", "customProviders", "models", "modelOrder"] {
        let Some(incoming_entry) = incoming_map.get(key) else {
            continue;
        };
        let mut clean_incoming = redact_sensitive_config(incoming_entry, false, true);
        strip_secret_keys_from_value(&mut clean_incoming, true);
        let merged = if let Some(existing_entry) = current_map.get(key) {
            match key {
                "providers" => preserve_local_localhost_providers(existing_entry, &clean_incoming),
                "customProviders" => {
                    let with_inline =
                        preserve_local_localhost_providers(existing_entry, &clean_incoming);
                    let preserved = preserve_local_localhost_custom_provider_entries(
                        existing_entry,
                        &with_inline,
                        existing_providers_snapshot.as_ref(),
                    );
                    preserve_unknown_entry_fields(
                        existing_entry,
                        &preserved,
                        KnownEntryFields::CustomProvider,
                    )
                }
                "models" => {
                    let preserved = preserve_local_llm_models(
                        existing_entry,
                        &clean_incoming,
                        &local_provider_ids,
                    );
                    preserve_unknown_entry_fields(
                        existing_entry,
                        &preserved,
                        KnownEntryFields::LlmModel,
                    )
                }
                "modelOrder" => preserve_local_llm_model_order(
                    existing_entry,
                    &clean_incoming,
                    &local_model_ids,
                ),
                _ => clean_incoming,
            }
        } else {
            clean_incoming
        };
        current_map.insert(key.to_string(), merged);
    }

    let mut next = serde_json::from_value::<LlmCatalogPortableConfig>(Value::Object(current_map))
        .map_err(ConfigError::Json)?;
    for (id, provider) in next.providers.iter_mut() {
        if let Some(prev) = previous.providers.get(id) {
            super::layered::merge_missing_extra(&mut provider.extra, &prev.extra);
        }
    }
    super::layered::merge_missing_extra(&mut next.extra, &previous.extra);
    portable.llm_catalog = next;
    Ok(())
}

#[derive(Clone, Copy)]
enum KnownEntryFields {
    LlmModel,
    LlmModelMetadata,
    CustomProvider,
    GenericNested,
}

impl KnownEntryFields {
    fn contains(self, key: &str) -> bool {
        match self {
            Self::LlmModel => matches!(
                key,
                "id" | "provider"
                    | "model"
                    | "source"
                    | "metadata"
                    | "metadataOverrides"
                    | "temperature"
                    | "reasoningEnabled"
                    | "reasoningLevel"
                    | "reasoningBudget"
                    | "maxOutputTokens"
                    | "displayName"
                    | "description"
                    | "enabled"
                    | "apiPath"
                    | "apiVersion"
                    | "baseUrl"
                    | "apiHost"
                    | "strategy"
            ),
            Self::LlmModelMetadata => matches!(
                key,
                "displayName"
                    | "inputPrice"
                    | "outputPrice"
                    | "cacheReadPrice"
                    | "cacheWritePrice"
                    | "contextWindow"
                    | "maxOutputTokens"
                    | "knowledgeCutoff"
                    | "releaseDate"
                    | "lastUpdated"
                    | "inputModalities"
                    | "outputModalities"
                    | "supportsMultimodal"
                    | "supportsTools"
                    | "supportsReasoning"
                    | "supportsTemperature"
                    | "supportsStructuredOutput"
                    | "supportsPromptCaching"
                    | "metadataSources"
                    | "reasoningMode"
                    | "tokenLimitKey"
                    | "supportedThinkingLevels"
            ),
            Self::CustomProvider => matches!(
                key,
                "id" | "name"
                    | "strategy"
                    | "createdAt"
                    | "apiHost"
                    | "apiPath"
                    | "apiVersion"
                    | "appId"
                    | "apiRegion"
                    | "baseUrl"
                    | "description"
            ),
            Self::GenericNested => false,
        }
    }

    fn child_kind(self, key: &str) -> Option<Self> {
        match (self, key) {
            (Self::LlmModel, "metadata") => Some(Self::LlmModelMetadata),
            // User-cleared override flags must stay removed rather than merging from previous state.
            (Self::LlmModel, "metadataOverrides") => None,
            _ => Some(Self::GenericNested),
        }
    }
}

/// Keeps unknown (non-credential) fields that only the local entry carries when a remote payload
/// replaces the same id. Known optional schema fields omitted by the remote payload and entries
/// absent from `merged` stay cleared/deleted.
fn preserve_unknown_entry_fields(
    previous: &Value,
    merged: &Value,
    kind: KnownEntryFields,
) -> Value {
    match (previous, merged) {
        (Value::Object(previous_map), Value::Object(merged_map)) => {
            let mut out = merged_map.clone();
            for (id, previous_entry) in previous_map {
                let Some(next_entry) = out.get_mut(id) else {
                    continue;
                };
                if previous_entry.is_object() && next_entry.is_object() {
                    *next_entry = merge_unknown_object_fields(previous_entry, next_entry, kind);
                }
            }
            Value::Object(out)
        }
        (Value::Array(previous_arr), Value::Array(merged_arr)) => {
            let mut prev_by_id = std::collections::BTreeMap::new();
            for item in previous_arr {
                if let Some(id) = item
                    .as_object()
                    .and_then(|obj| obj.get("id"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                {
                    prev_by_id.insert(id, item);
                }
            }
            Value::Array(
                merged_arr
                    .iter()
                    .map(|next_entry| {
                        let Some(id) = next_entry
                            .as_object()
                            .and_then(|obj| obj.get("id"))
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|id| !id.is_empty())
                        else {
                            return next_entry.clone();
                        };
                        if let Some(previous_entry) = prev_by_id.get(id)
                            && previous_entry.is_object()
                            && next_entry.is_object()
                        {
                            merge_unknown_object_fields(previous_entry, next_entry, kind)
                        } else {
                            next_entry.clone()
                        }
                    })
                    .collect(),
            )
        }
        _ => merged.clone(),
    }
}

fn merge_unknown_object_fields(previous: &Value, next: &Value, kind: KnownEntryFields) -> Value {
    match (previous, next) {
        (Value::Object(previous_map), Value::Object(next_map)) => {
            let mut out = next_map.clone();
            for (key, previous_value) in previous_map {
                if is_credential_field_key(key) {
                    continue;
                }
                match out.get_mut(key) {
                    Some(next_value) => {
                        if let Some(child_kind) = kind.child_kind(key)
                            && previous_value.is_object()
                            && next_value.is_object()
                        {
                            *next_value =
                                merge_unknown_object_fields(previous_value, next_value, child_kind);
                        }
                    }
                    None if !kind.contains(key) => {
                        out.insert(key.clone(), previous_value.clone());
                    }
                    None => {}
                }
            }
            out.retain(|_, value| !value.is_null());
            Value::Object(out)
        }
        _ => next.clone(),
    }
}

fn remove_llm_providers(portable: &mut PortableConfig) {
    let empty_custom = if portable.llm_catalog.custom_providers.is_array() {
        json!([])
    } else {
        json!({})
    };
    let empty_payload = json!({
        "providers": {},
        "customProviders": empty_custom,
        "models": {},
        "modelOrder": []
    });
    if apply_llm_providers(portable, &empty_payload).is_err() {
        portable.llm_catalog = LlmCatalogPortableConfig::default();
    }
}

fn apply_summary_enabled(portable: &mut PortableConfig, value: &Value) -> Result<(), ConfigError> {
    let enabled = value.as_bool().ok_or_else(|| ConfigError::Validation {
        field: "summaryEnabled".to_string(),
        reason: "summaryEnabled must be a boolean value.".to_string(),
    })?;
    portable.text_processing.summary_enabled = enabled;
    Ok(())
}

fn normalize_legacy_template_or_preset_value(value: &Value) -> Option<String> {
    if let Some(s) = value.as_str() {
        return normalize_id_string(s);
    }
    if let Some(obj) = value.as_object()
        && let Some(id) = obj
            .get("Builtin")
            .or_else(|| obj.get("Custom"))
            .and_then(Value::as_str)
    {
        return normalize_id_string(id);
    }
    None
}

fn apply_summary_template_id(
    portable: &mut PortableConfig,
    value: &Value,
) -> Result<(), ConfigError> {
    if value.is_null() {
        portable.text_processing.summary_template_id = DEFAULT_SUMMARY_TEMPLATE_ID.to_string();
        return Ok(());
    }
    if value.as_str().is_some_and(|s| s.trim().is_empty()) {
        portable.text_processing.summary_template_id = DEFAULT_SUMMARY_TEMPLATE_ID.to_string();
        return Ok(());
    }
    let id = normalize_legacy_template_or_preset_value(value).ok_or_else(|| {
        ConfigError::Validation {
            field: "summaryTemplateId".to_string(),
            reason: "summaryTemplateId must be a string.".to_string(),
        }
    })?;
    portable.text_processing.summary_template_id = id;
    Ok(())
}

fn apply_polish_preset_id(portable: &mut PortableConfig, value: &Value) -> Result<(), ConfigError> {
    if value.is_null() {
        portable.text_processing.polish_preset_id = DEFAULT_POLISH_PRESET_ID.to_string();
        return Ok(());
    }
    if value.as_str().is_some_and(|s| s.trim().is_empty()) {
        portable.text_processing.polish_preset_id = DEFAULT_POLISH_PRESET_ID.to_string();
        return Ok(());
    }
    let id = normalize_legacy_template_or_preset_value(value).ok_or_else(|| {
        ConfigError::Validation {
            field: "polishPresetId".to_string(),
            reason: "polishPresetId must be a string.".to_string(),
        }
    })?;
    portable.text_processing.polish_preset_id = id;
    Ok(())
}

fn apply_polish_keywords(portable: &mut PortableConfig, value: &Value) -> Result<(), ConfigError> {
    let keywords = value.as_str().ok_or_else(|| ConfigError::Validation {
        field: "polishKeywords".to_string(),
        reason: "polishKeywords must be a string.".to_string(),
    })?;
    portable.text_processing.polish_keywords = keywords.to_string();
    Ok(())
}

fn apply_polish_context(portable: &mut PortableConfig, value: &Value) -> Result<(), ConfigError> {
    if value.is_null() {
        portable.text_processing.polish_context = None;
        return Ok(());
    }
    let text = value.as_str().ok_or_else(|| ConfigError::Validation {
        field: "polishContext".to_string(),
        reason: "polishContext must be a string or null.".to_string(),
    })?;
    portable.text_processing.polish_context = Some(text.to_string());
    Ok(())
}

fn apply_polish_scenario(portable: &mut PortableConfig, value: &Value) -> Result<(), ConfigError> {
    if value.is_null() {
        portable.text_processing.polish_scenario = None;
        return Ok(());
    }
    let text = value.as_str().ok_or_else(|| ConfigError::Validation {
        field: "polishScenario".to_string(),
        reason: "polishScenario must be a string or null.".to_string(),
    })?;
    portable.text_processing.polish_scenario = Some(text.to_string());
    Ok(())
}

fn extract_media_servers(portable: &PortableConfig) -> Option<Value> {
    serde_json::to_value(&portable.media_servers.servers).ok()
}

fn apply_media_servers(portable: &mut PortableConfig, value: &Value) -> Result<(), ConfigError> {
    let mut clean = redact_sensitive_config(value, false, false);
    strip_secret_keys_from_value(&mut clean, false);
    let Some(items) = clean.as_array() else {
        return Err(ConfigError::Validation {
            field: "mediaServers".to_string(),
            reason: "mediaServers must be a JSON array.".to_string(),
        });
    };
    let mut parsed = Vec::with_capacity(items.len());
    for item in items {
        match serde_json::from_value::<MediaServerMetadata>(item.clone()) {
            Ok(server) => parsed.push(server),
            Err(err) => {
                log::warn!(
                    "[ConfigRegistry] Skipping unrecognized/invalid mediaServer entry during remote apply: {err}"
                );
            }
        }
    }
    portable.media_servers.servers = parsed;
    Ok(())
}

fn apply_active_media_server_id(
    portable: &mut PortableConfig,
    value: &Value,
) -> Result<(), ConfigError> {
    if value.is_null() {
        portable.media_servers.active_media_server_id = None;
        return Ok(());
    }
    let id = value.as_str().ok_or_else(|| ConfigError::Validation {
        field: "activeMediaServerId".to_string(),
        reason: "activeMediaServerId must be a string or null.".to_string(),
    })?;
    let trimmed = id.trim();
    portable.media_servers.active_media_server_id = if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    };
    Ok(())
}

fn apply_dictionary_content(
    portable: &mut PortableConfig,
    value: &Value,
) -> Result<(), ConfigError> {
    if value.is_null() {
        portable.dictionary_content.clear();
        return Ok(());
    }
    let content = value.as_str().ok_or_else(|| ConfigError::Validation {
        field: "dictionaryContent".to_string(),
        reason: "dictionaryContent must be a string.".to_string(),
    })?;
    portable.dictionary_content = content.to_string();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleared_wire_values_roundtrip_via_apply_and_clear_extract() {
        let mut cfg = PortableConfig::default();
        cfg.text_processing.polish_context = Some("meeting notes".to_string());
        cfg.text_processing.polish_scenario = Some("engineering".to_string());
        cfg.media_servers.active_media_server_id = Some("srv-1".to_string());
        cfg.dictionary_content = "- Sona".to_string();

        for key in [
            "polishContext",
            "polishScenario",
            "activeMediaServerId",
            "dictionaryContent",
        ] {
            let entry = find_portable_entry_by_key(key).expect("registry entry");
            assert!((entry.extract)(&cfg).is_some(), "{key} initially populated");
            let clear_fn = entry
                .cleared_wire_value
                .expect("optional entry must declare cleared_wire_value");
            (entry.apply)(&mut cfg, &clear_fn()).unwrap();
            assert!(
                (entry.extract)(&cfg).is_none(),
                "{key} should extract None after applying cleared_wire_value"
            );
        }
    }

    #[test]
    fn localhost_filtering_handles_asr_endpoints_custom_providers_and_exact_hosts() {
        assert!(is_localhost_url("http://localhost:11434/v1"));
        assert!(is_localhost_url("https://user:pass@127.0.0.1:8080/api"));
        assert!(is_localhost_url("http://[::1]:8000"));
        assert!(is_localhost_url("ws://0.0.0.0:9000/ws"));
        assert!(!is_localhost_url("https://localhost.example.com/v1"));
        assert!(!is_localhost_url("https://127.0.0.1.nip.io/v1"));
        assert!(!is_localhost_url("http://127.0.0.10/v1"));

        let mut cfg = PortableConfig::default();
        cfg.asr_providers.online.insert(
            "local-asr".to_string(),
            super::super::layered::OnlineAsrProviderPortableConfig {
                batch_endpoint: Some("http://127.0.0.1:8081/transcribe".to_string()),
                ..Default::default()
            },
        );
        cfg.asr_providers.online.insert(
            "remote-asr".to_string(),
            super::super::layered::OnlineAsrProviderPortableConfig {
                streaming_endpoint: Some("https://localhost.example.com/ws".to_string()),
                ..Default::default()
            },
        );
        let asr_entry = find_portable_entry_by_key("asr.providers").unwrap();
        let exported_asr = (asr_entry.extract)(&cfg).unwrap();
        assert!(exported_asr["online"].get("local-asr").is_none());
        assert!(exported_asr["online"].get("remote-asr").is_some());

        // Applying remote ASR without local-asr preserves existing local localhost provider.
        (asr_entry.apply)(
            &mut cfg,
            &json!({
                "online": {
                    "remote-asr": { "streamingEndpoint": "https://api.example.com/ws" }
                }
            }),
        )
        .unwrap();
        assert!(cfg.asr_providers.online.contains_key("local-asr"));

        // Localhost custom LLM provider is filtered from both `providers` and `customProviders`.
        cfg.llm_catalog.providers.insert(
            "ollama-local".to_string(),
            super::super::layered::LlmProviderPortableConfig {
                api_host: Some("http://localhost:11434/v1".to_string()),
                ..Default::default()
            },
        );
        cfg.llm_catalog.custom_providers = json!([
            { "id": "ollama-local", "name": "Ollama", "strategy": "openai" },
            { "id": "remote-custom", "name": "Remote", "strategy": "openai" }
        ]);
        cfg.llm_catalog.models.insert(
            "m1".to_string(),
            json!({
                "id": "m1",
                "metadata": { "maxOutputTokens": 8192, "tokenLimitKey": "max_completion_tokens" }
            }),
        );
        let llm_entry = find_portable_entry_by_key("llm.providers").unwrap();
        let exported_llm = (llm_entry.extract)(&cfg).unwrap();
        assert!(exported_llm["providers"].get("ollama-local").is_none());
        let custom_arr = exported_llm["customProviders"].as_array().unwrap();
        assert_eq!(custom_arr.len(), 1);
        assert_eq!(custom_arr[0]["id"], "remote-custom");
        assert_eq!(
            exported_llm["models"]["m1"]["metadata"]["maxOutputTokens"],
            json!(8192)
        );
        assert_eq!(
            exported_llm["models"]["m1"]["metadata"]["tokenLimitKey"],
            json!("max_completion_tokens")
        );

        assert!((llm_entry.apply)(&mut cfg, &json!("invalid")).is_err());
    }

    #[test]
    fn localhost_llm_models_and_order_are_filtered_on_export_and_preserved_on_apply_and_remove() {
        let mut cfg = PortableConfig::default();
        cfg.llm_catalog.providers.insert(
            "ollama".to_string(),
            super::super::layered::LlmProviderPortableConfig {
                api_host: Some("http://localhost:11434/v1".to_string()),
                ..Default::default()
            },
        );
        cfg.llm_catalog.providers.insert(
            "openai".to_string(),
            super::super::layered::LlmProviderPortableConfig {
                api_host: Some("https://api.openai.com/v1".to_string()),
                ..Default::default()
            },
        );
        cfg.llm_catalog.models.insert(
            "ollama-llama3".to_string(),
            json!({ "id": "ollama-llama3", "provider": "ollama", "model": "llama3" }),
        );
        cfg.llm_catalog.models.insert(
            "gpt-4o".to_string(),
            json!({ "id": "gpt-4o", "provider": "openai", "model": "gpt-4o" }),
        );
        cfg.llm_catalog.model_order = vec!["ollama-llama3".to_string(), "gpt-4o".to_string()];

        let llm_entry = find_portable_entry_by_key("llm.providers").unwrap();
        let exported = (llm_entry.extract)(&cfg).unwrap();
        assert!(exported["models"].get("ollama-llama3").is_none());
        assert!(exported["models"].get("gpt-4o").is_some());
        assert_eq!(exported["modelOrder"], json!(["gpt-4o"]));

        // Remote apply without ollama models/order preserves local ollama models and modelOrder.
        (llm_entry.apply)(
            &mut cfg,
            &json!({
                "providers": { "openai": { "apiHost": "https://api.openai.com/v1" } },
                "models": { "gpt-4o": { "id": "gpt-4o", "provider": "openai", "model": "gpt-4o" } },
                "modelOrder": ["gpt-4o"]
            }),
        )
        .unwrap();
        assert!(cfg.llm_catalog.models.contains_key("ollama-llama3"));
        assert!(
            cfg.llm_catalog
                .model_order
                .contains(&"ollama-llama3".to_string())
        );

        // Remote remove also preserves localhost ASR/LLM providers and models.
        cfg.asr_providers.online.insert(
            "local-asr".to_string(),
            super::super::layered::OnlineAsrProviderPortableConfig {
                batch_endpoint: Some("http://127.0.0.1:8081/asr".to_string()),
                ..Default::default()
            },
        );
        let asr_entry = find_portable_entry_by_key("asr.providers").unwrap();
        (asr_entry.remove)(&mut cfg);
        (llm_entry.remove)(&mut cfg);
        assert!(cfg.asr_providers.online.contains_key("local-asr"));
        assert!(cfg.llm_catalog.providers.contains_key("ollama"));
        assert!(cfg.llm_catalog.models.contains_key("ollama-llama3"));
    }

    #[test]
    fn registry_apply_handles_empty_template_ids_and_future_media_server_types() {
        let mut cfg = PortableConfig::default();
        let tpl_entry = find_portable_entry_by_key("summaryTemplateId").unwrap();
        (tpl_entry.apply)(&mut cfg, &json!("   ")).unwrap();
        assert_eq!(
            cfg.text_processing.summary_template_id,
            DEFAULT_SUMMARY_TEMPLATE_ID
        );

        let ms_entry = find_portable_entry_by_key("mediaServers").unwrap();
        (ms_entry.apply)(
            &mut cfg,
            &json!([
                {
                    "id": "srv-1",
                    "name": "Emby",
                    "serverType": "emby",
                    "serverUrl": "https://emby.local"
                },
                {
                    "id": "srv-future",
                    "name": "Future",
                    "serverType": "future_media_type",
                    "serverUrl": "https://future.local"
                }
            ]),
        )
        .unwrap();
        assert_eq!(cfg.media_servers.servers.len(), 1);
        assert_eq!(cfg.media_servers.servers[0].id, "srv-1");
    }

    #[test]
    fn credential_like_identifiers_survive_normalize_extract_and_apply() {
        let mut cfg = PortableConfig::default();
        cfg.llm_catalog.models.insert(
            "openai-tiktoken".to_string(),
            json!({ "provider": "openai", "model": "tiktoken", "apiKey": "sk-x" }),
        );
        cfg.llm_catalog.custom_providers = json!({
            "my-secret-llm": { "strategy": "openai_compatible", "apiKey": "sk-y" }
        });
        cfg.asr_providers.online.insert(
            "token-asr".to_string(),
            serde_json::from_value::<OnlineAsrProviderPortableConfig>(json!({
                "apiKey": "sk-z",
                "speakerDiarization": true
            }))
            .unwrap(),
        );

        cfg.normalize_and_validate().unwrap();

        assert!(cfg.llm_catalog.models.contains_key("openai-tiktoken"));
        assert!(
            cfg.llm_catalog.models["openai-tiktoken"]
                .get("apiKey")
                .is_none()
        );
        assert!(
            cfg.llm_catalog
                .custom_providers
                .get("my-secret-llm")
                .is_some()
        );
        assert!(
            cfg.llm_catalog.custom_providers["my-secret-llm"]
                .get("apiKey")
                .is_none()
        );
        assert!(cfg.asr_providers.online.contains_key("token-asr"));
        assert!(
            !cfg.asr_providers.online["token-asr"]
                .extra
                .contains_key("apiKey")
        );

        let llm_entry = find_portable_entry_by_key("llm.providers").unwrap();
        let asr_entry = find_portable_entry_by_key("asr.providers").unwrap();

        let exported_llm = (llm_entry.extract)(&cfg).unwrap();
        let exported_asr = (asr_entry.extract)(&cfg).unwrap();
        assert!(exported_llm["models"].get("openai-tiktoken").is_some());
        assert!(
            exported_llm["customProviders"]
                .get("my-secret-llm")
                .is_some()
        );
        assert!(exported_asr["online"].get("token-asr").is_some());
        let exported_text =
            serde_json::to_string(&(exported_llm, exported_asr)).expect("serialize payloads");
        assert!(!exported_text.contains("apiKey"), "{exported_text}");

        // Remote payloads carrying the same ids keep them.
        (llm_entry.apply)(
            &mut cfg,
            &json!({
                "models": { "openai-tiktoken": { "provider": "openai", "model": "tiktoken" } },
                "customProviders": { "my-secret-llm": { "strategy": "openai_compatible" } }
            }),
        )
        .unwrap();
        (asr_entry.apply)(
            &mut cfg,
            &json!({ "online": { "token-asr": { "speakerDiarization": true } } }),
        )
        .unwrap();
        assert!(cfg.llm_catalog.models.contains_key("openai-tiktoken"));
        assert!(
            cfg.llm_catalog
                .custom_providers
                .get("my-secret-llm")
                .is_some()
        );
        assert!(cfg.asr_providers.online.contains_key("token-asr"));

        // Remote payloads omitting an id still delete it.
        (llm_entry.apply)(&mut cfg, &json!({ "models": {}, "customProviders": {} })).unwrap();
        (asr_entry.apply)(&mut cfg, &json!({ "online": {} })).unwrap();
        assert!(!cfg.llm_catalog.models.contains_key("openai-tiktoken"));
        assert!(
            cfg.llm_catalog
                .custom_providers
                .get("my-secret-llm")
                .is_none()
        );
        assert!(!cfg.asr_providers.online.contains_key("token-asr"));
    }

    #[test]
    fn unknown_entry_fields_survive_sync_apply_but_credentials_do_not() {
        let mut cfg = PortableConfig::default();
        cfg.asr_providers.online.insert(
            "deepgram".to_string(),
            serde_json::from_value::<OnlineAsrProviderPortableConfig>(json!({
                "speakerDiarization": true
            }))
            .unwrap(),
        );
        cfg.llm_catalog.models.insert(
            "gpt-4o".to_string(),
            json!({
                "provider": "openai",
                "model": "gpt-4o",
                "localOnlyHint": "keep-me",
                "secretNote": "do-not-resurrect"
            }),
        );

        let asr_entry = find_portable_entry_by_key("asr.providers").unwrap();
        let llm_entry = find_portable_entry_by_key("llm.providers").unwrap();

        // Remote payload without the local-only key keeps it; remote secrets stay stripped.
        (asr_entry.apply)(
            &mut cfg,
            &json!({ "online": { "deepgram": { "model": "nova-2", "apiKey": "sk-remote" } } }),
        )
        .unwrap();
        assert_eq!(
            cfg.asr_providers.online["deepgram"]
                .extra
                .get("speakerDiarization"),
            Some(&json!(true))
        );
        assert!(
            !cfg.asr_providers.online["deepgram"]
                .extra
                .contains_key("apiKey")
        );

        (llm_entry.apply)(
            &mut cfg,
            &json!({
                "models": { "gpt-4o": { "provider": "openai", "model": "gpt-4o" } }
            }),
        )
        .unwrap();
        assert_eq!(
            cfg.llm_catalog.models["gpt-4o"]["localOnlyHint"],
            json!("keep-me")
        );
        assert!(cfg.llm_catalog.models["gpt-4o"].get("secretNote").is_none());

        // An id missing from the remote payload is still deleted.
        (asr_entry.apply)(&mut cfg, &json!({ "online": {} })).unwrap();
        assert!(!cfg.asr_providers.online.contains_key("deepgram"));
    }

    #[test]
    fn cleared_known_optional_llm_fields_do_not_resurrect_on_sync_apply() {
        let mut cfg = PortableConfig::default();
        cfg.llm_catalog.custom_providers = json!({
            "custom-a": {
                "id": "custom-a",
                "name": "Custom A",
                "strategy": "openai_compatible",
                "createdAt": "2026-01-01T00:00:00Z",
                "apiPath": "/v1/custom",
                "extensionFlag": "keep-extension"
            }
        });
        cfg.llm_catalog.models.insert(
            "gpt-4o".to_string(),
            json!({
                "id": "gpt-4o",
                "provider": "openai",
                "model": "gpt-4o",
                "temperature": 0.7,
                "reasoningLevel": "high",
                "localOnlyHint": "keep-me",
                "metadata": {
                    "displayName": "GPT-4o Old",
                    "contextWindow": 128000,
                    "customMetaExt": "keep-meta"
                },
                "metadataOverrides": {
                    "contextWindow": true
                }
            }),
        );

        let llm_entry = find_portable_entry_by_key("llm.providers").unwrap();
        (llm_entry.apply)(
            &mut cfg,
            &json!({
                "customProviders": {
                    "custom-a": {
                        "id": "custom-a",
                        "name": "Custom A",
                        "strategy": "openai_compatible",
                        "createdAt": "2026-01-01T00:00:00Z"
                    }
                },
                "models": {
                    "gpt-4o": {
                        "id": "gpt-4o",
                        "provider": "openai",
                        "model": "gpt-4o",
                        "localOnlyHint": null,
                        "metadata": {},
                        "metadataOverrides": {}
                    }
                }
            }),
        )
        .unwrap();

        let custom = &cfg.llm_catalog.custom_providers["custom-a"];
        assert!(custom.get("apiPath").is_none());
        assert_eq!(custom["extensionFlag"], json!("keep-extension"));

        let model = &cfg.llm_catalog.models["gpt-4o"];
        assert!(model.get("temperature").is_none());
        assert!(model.get("reasoningLevel").is_none());
        assert!(model.get("localOnlyHint").is_none());
        assert!(model["metadata"].get("displayName").is_none());
        assert!(model["metadata"].get("contextWindow").is_none());
        assert_eq!(model["metadata"]["customMetaExt"], json!("keep-meta"));
        assert_eq!(model["metadataOverrides"], json!({}));
    }

    #[test]
    fn redact_keeps_asr_online_id_map_keys_and_media_server_array_merges_unknown_fields() {
        let redaction_input = json!({
            "asr": {
                "providers": {
                    "online": {
                        "api-token-provider": {
                            "apiKey": "secret-val",
                            "speakerDiarization": true
                        }
                    }
                }
            }
        });
        let redacted = redact_sensitive_config(&redaction_input, false, false);
        assert!(
            redacted["asr"]["providers"]["online"]
                .get("api-token-provider")
                .is_some()
        );
        assert!(
            redacted["asr"]["providers"]["online"]["api-token-provider"]
                .get("apiKey")
                .is_none()
        );
        assert_eq!(
            redacted["asr"]["providers"]["online"]["api-token-provider"]["speakerDiarization"],
            json!(true)
        );

        let existing = json!([
            {
                "id": "srv-1",
                "name": "Local Name",
                "localOnlyArrayTag": "keep-array-ext"
            }
        ]);
        let incoming = json!([
            {
                "id": "srv-1",
                "name": "Remote Name"
            }
        ]);
        let merged =
            preserve_unknown_entry_fields(&existing, &incoming, KnownEntryFields::GenericNested);
        assert_eq!(merged[0]["name"], json!("Remote Name"));
        assert_eq!(merged[0]["localOnlyArrayTag"], json!("keep-array-ext"));
    }
}
