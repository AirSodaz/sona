use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::ConfigError;
use super::credentials::is_credential_field_key;
use super::defaults::{DEFAULT_POLISH_PRESET_ID, DEFAULT_SUMMARY_TEMPLATE_ID};
use super::layered::{
    AsrProvidersPortableConfig, LlmCatalogPortableConfig, MediaServerMetadata, PortableConfig,
    normalize_id_string, strip_secret_keys_from_value,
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

pub fn redact_sensitive_config(value: &Value, strip_paths: bool) -> Value {
    match value {
        Value::Object(object) => Value::Object(
            object
                .iter()
                .filter(|(key, _)| !is_sensitive_key(key, strip_paths))
                .map(|(key, value)| (key.clone(), redact_sensitive_config(value, strip_paths)))
                .collect(),
        ),
        Value::Array(values) => Value::Array(
            values
                .iter()
                .map(|value| redact_sensitive_config(value, strip_paths))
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
        &val, true,
    )))
}

fn apply_asr_providers(portable: &mut PortableConfig, value: &Value) -> Result<(), ConfigError> {
    let mut incoming = redact_sensitive_config(value, true);
    strip_secret_keys_from_value(&mut incoming);
    let existing = serde_json::to_value(&portable.asr_providers).map_err(ConfigError::Json)?;
    let merged = preserve_local_localhost_providers(&existing, &incoming);
    portable.asr_providers =
        serde_json::from_value::<AsrProvidersPortableConfig>(merged).map_err(ConfigError::Json)?;
    Ok(())
}

fn remove_asr_providers(portable: &mut PortableConfig) {
    portable.asr_providers = AsrProvidersPortableConfig::default();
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
    let local_provider_ids: BTreeSet<String> = obj
        .get("providers")
        .and_then(Value::as_object)
        .map(|providers| {
            providers
                .iter()
                .filter(|(_, val)| val.as_object().is_some_and(has_localhost_endpoint))
                .map(|(id, _)| id.clone())
                .collect()
        })
        .unwrap_or_default();

    for key in ["providers", "customProviders", "models", "modelOrder"] {
        if let Some(entry) = obj.get(key) {
            let mut sanitized = sanitize_portable_providers(&redact_sensitive_config(entry, false));
            if key == "customProviders" && !local_provider_ids.is_empty() {
                sanitized = filter_localhost_custom_providers(&sanitized, &local_provider_ids);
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
    let Some(incoming_map) = value.as_object() else {
        return Err(ConfigError::Validation {
            field: "llm.providers".to_string(),
            reason: "llm.providers must be a JSON object.".to_string(),
        });
    };
    let existing_val = serde_json::to_value(&portable.llm_catalog).map_err(ConfigError::Json)?;
    let mut current_map = existing_val.as_object().cloned().unwrap_or_default();
    let existing_providers_snapshot = current_map.get("providers").cloned();

    for key in ["providers", "customProviders", "models", "modelOrder"] {
        let Some(incoming_entry) = incoming_map.get(key) else {
            continue;
        };
        let mut clean_incoming = redact_sensitive_config(incoming_entry, false);
        strip_secret_keys_from_value(&mut clean_incoming);
        let merged = if let Some(existing_entry) = current_map.get(key) {
            match key {
                "providers" => preserve_local_localhost_providers(existing_entry, &clean_incoming),
                "customProviders" => {
                    let with_inline =
                        preserve_local_localhost_providers(existing_entry, &clean_incoming);
                    preserve_local_localhost_custom_provider_entries(
                        existing_entry,
                        &with_inline,
                        existing_providers_snapshot.as_ref(),
                    )
                }
                _ => clean_incoming,
            }
        } else {
            clean_incoming
        };
        current_map.insert(key.to_string(), merged);
    }

    portable.llm_catalog =
        serde_json::from_value::<LlmCatalogPortableConfig>(Value::Object(current_map))
            .map_err(ConfigError::Json)?;
    Ok(())
}

fn remove_llm_providers(portable: &mut PortableConfig) {
    portable.llm_catalog = LlmCatalogPortableConfig::default();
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
    let id = normalize_legacy_template_or_preset_value(value).ok_or_else(|| {
        ConfigError::Validation {
            field: "summaryTemplateId".to_string(),
            reason: "summaryTemplateId must be a non-empty string.".to_string(),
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
    let id = normalize_legacy_template_or_preset_value(value).ok_or_else(|| {
        ConfigError::Validation {
            field: "polishPresetId".to_string(),
            reason: "polishPresetId must be a non-empty string.".to_string(),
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
    let mut clean = redact_sensitive_config(value, false);
    strip_secret_keys_from_value(&mut clean);
    portable.media_servers.servers =
        serde_json::from_value::<Vec<MediaServerMetadata>>(clean).map_err(ConfigError::Json)?;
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
}
