use std::collections::BTreeMap;

use serde_json::Value;
use sona_core::config::{
    CredentialStatus, DeviceConfig, DeviceConfigPatch, PortableConfig, PortableConfigPatch,
    extract_config_credentials, upsert_config_credential,
};
use sona_core::ports::time::ClockPort;
use sona_core::sync::CredentialCategory;
use sona_runtime_fs::SystemClock;
use tauri::State;

use crate::services::DesktopServices;

#[tauri::command]
pub fn load_app_config(services: State<'_, DesktopServices>) -> Result<Option<Value>, String> {
    let Some(mut config) = services.config.load()? else {
        return Ok(None);
    };
    let (records, failures) = services
        .credentials
        .list_records_with_failures_sync()
        .map_err(|err| {
            log::error!("[Config] Failed to load local credentials during load_app_config: {err}");
            err.to_string()
        })?;
    for entity_id in &failures {
        log::error!(
            "[Config] Skipping undecryptable credential row '{entity_id}' during load_app_config"
        );
    }
    for record in &records {
        // ASR batch/streaming secrets stay runtime-only (injected by the runtime injectors);
        // overlaying them here would let a re-save duplicate them as `asr_online` rows.
        if matches!(
            record.payload.category,
            CredentialCategory::LlmProvider
                | CredentialCategory::LlmModel
                | CredentialCategory::AsrOnline
                | CredentialCategory::MediaServer
                | CredentialCategory::HttpApiServer
        ) {
            upsert_config_credential(&mut config, record);
        }
    }
    Ok(Some(config))
}

#[tauri::command]
pub async fn save_app_config(
    app: tauri::AppHandle,
    services: State<'_, DesktopServices>,
    config: Value,
) -> Result<(), String> {
    sona_core::config::validate_app_config(&config)
        .map_err(|error| format!("Invalid app config: {error}"))?;
    sync_credentials_from_legacy_app_config(&services, &config)?;
    services.config.save_stripped_legacy(&config)?;
    crate::platform::network::sync_global_network_proxy_from_config(Some(&config));
    if let Some(mode_str) = config.get("localModelReleaseMode").and_then(|v| v.as_str()) {
        services.local_model_pool.set_release_mode(mode_str.into());
    }
    let game_enabled = config
        .get("gameModeEnabled")
        .and_then(|v| v.as_bool())
        .unwrap_or_else(|| services.local_model_pool.is_game_mode_enabled());
    let game_procs = config
        .get("gameModeProcessList")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    services
        .local_model_pool
        .set_game_mode(game_enabled, game_procs);
    let gpu_mode = config
        .get("gpuAcceleration")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    if let Some(controller) =
        tauri::Manager::try_state::<crate::app::server::ApiServerController>(&app)
    {
        controller.replace_gpu_acceleration(gpu_mode).await;
    }
    Ok(())
}

#[tauri::command]
pub fn load_portable_config(
    services: State<'_, DesktopServices>,
) -> Result<PortableConfig, String> {
    services.config.load_portable()
}

#[tauri::command]
pub fn save_portable_config(
    services: State<'_, DesktopServices>,
    config: PortableConfig,
) -> Result<PortableConfig, String> {
    services.config.save_portable(config)
}

#[tauri::command]
pub fn patch_portable_config(
    services: State<'_, DesktopServices>,
    patch: PortableConfigPatch,
) -> Result<PortableConfig, String> {
    services.config.patch_portable(&patch)
}

#[tauri::command]
pub fn load_device_config(services: State<'_, DesktopServices>) -> Result<DeviceConfig, String> {
    services.config.load_device()
}

#[tauri::command]
pub async fn save_device_config(
    app: tauri::AppHandle,
    services: State<'_, DesktopServices>,
    config: DeviceConfig,
) -> Result<DeviceConfig, String> {
    let saved = services.config.save_device(config)?;
    apply_device_config_runtime_effects(&app, &services, &saved).await;
    Ok(saved)
}

#[tauri::command]
pub async fn patch_device_config(
    app: tauri::AppHandle,
    services: State<'_, DesktopServices>,
    patch: DeviceConfigPatch,
) -> Result<DeviceConfig, String> {
    let saved = services.config.patch_device(&patch)?;
    apply_device_config_runtime_effects(&app, &services, &saved).await;
    Ok(saved)
}

#[tauri::command]
pub fn list_credential_statuses(
    services: State<'_, DesktopServices>,
) -> Result<Vec<CredentialStatus>, String> {
    let (statuses, failures) = services
        .credentials
        .list_statuses_with_failures_sync()
        .map_err(|err| err.to_string())?;
    for entity_id in &failures {
        log::error!(
            "[Config] Skipping undecryptable credential row '{entity_id}' while listing credential statuses"
        );
    }
    Ok(statuses)
}

#[tauri::command(rename_all = "camelCase")]
pub fn get_credential_fields(
    services: State<'_, DesktopServices>,
    category: CredentialCategory,
    target_id: String,
) -> Result<Option<BTreeMap<String, String>>, String> {
    services
        .credentials
        .get_fields_sync(category, &target_id)
        .map_err(|err| err.to_string())
}

#[tauri::command(rename_all = "camelCase")]
pub fn set_credential_fields(
    services: State<'_, DesktopServices>,
    category: CredentialCategory,
    target_id: String,
    fields: BTreeMap<String, String>,
) -> Result<CredentialStatus, String> {
    let now_ms = SystemClock.now_ms().unwrap_or(0);
    services
        .credentials
        .set_fields_sync(category, &target_id, fields, now_ms)
        .map_err(|err| err.to_string())
}

#[tauri::command(rename_all = "camelCase")]
pub fn delete_credential(
    services: State<'_, DesktopServices>,
    entity_id: String,
) -> Result<(), String> {
    services
        .credentials
        .delete_sync(&entity_id)
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn get_app_setting(
    services: State<'_, DesktopServices>,
    key: String,
) -> Result<Option<Value>, String> {
    services.config.get_setting(&key)
}

#[tauri::command]
pub async fn set_app_setting(
    app: tauri::AppHandle,
    services: State<'_, DesktopServices>,
    key: String,
    value: Value,
) -> Result<(), String> {
    services.config.set_setting(&key, &value)?;
    if key == "networkProxy" {
        crate::platform::network::sync_global_network_proxy_value(&value);
    } else if key == "localModelReleaseMode"
        && let Some(mode_str) = value.as_str()
    {
        services.local_model_pool.set_release_mode(mode_str.into());
    } else if key == "gameModeEnabled"
        && let Some(enabled) = value.as_bool()
    {
        let procs = services
            .config
            .get_setting("gameModeProcessList")
            .ok()
            .flatten()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default();
        services.local_model_pool.set_game_mode(enabled, &procs);
    } else if key == "gameModeProcessList"
        && let Some(procs) = value.as_str()
    {
        let enabled = services
            .config
            .get_setting("gameModeEnabled")
            .ok()
            .flatten()
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        services.local_model_pool.set_game_mode(enabled, procs);
    } else if key == "gpuAcceleration"
        && let Some(controller) =
            tauri::Manager::try_state::<crate::app::server::ApiServerController>(&app)
    {
        controller
            .replace_gpu_acceleration(value.as_str().map(str::to_string))
            .await;
    }
    Ok(())
}

#[tauri::command(rename_all = "camelCase")]
pub fn migrate_app_config(
    saved_config: Option<Value>,
    default_rule_set_name: String,
) -> sona_core::config::MigrationResult {
    sona_core::config::migrate_app_config(saved_config, default_rule_set_name)
}

#[tauri::command(rename_all = "camelCase")]
pub fn resolve_effective_config(global_config: Value, project: Option<Value>) -> Value {
    sona_core::config::resolve_effective_config(global_config, project)
}

async fn apply_device_config_runtime_effects(
    app: &tauri::AppHandle,
    services: &DesktopServices,
    device: &DeviceConfig,
) {
    if let Ok(proxy_val) = serde_json::to_value(&device.network.network_proxy) {
        crate::platform::network::sync_global_network_proxy_value(&proxy_val);
    }
    services
        .local_model_pool
        .set_release_mode(device.desktop.local_model_release_mode.as_str().into());
    services.local_model_pool.set_game_mode(
        device.desktop.game_mode_enabled,
        &device.desktop.game_mode_process_list,
    );
    let gpu_mode = serde_json::to_value(device.desktop.gpu_acceleration)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string));
    if let Some(controller) =
        tauri::Manager::try_state::<crate::app::server::ApiServerController>(app)
    {
        controller.replace_gpu_acceleration(gpu_mode).await;
    }
}

fn should_prune_credential(
    status: &CredentialStatus,
    root: &serde_json::Map<String, Value>,
) -> bool {
    let has_llm = root.contains_key("llmSettings");
    let has_asr = root.contains_key("asr");
    let has_media_servers = root.contains_key("mediaServers")
        || root.contains_key("media_servers")
        || root.contains_key("embyApiKey")
        || root.contains_key("emby_api_key")
        || root.contains_key("embyToken")
        || root.contains_key("emby_token");
    let has_http_api =
        root.contains_key("httpServerApiKey") || root.contains_key("http_server_api_key");

    fn id_set(value: Option<&Value>) -> std::collections::BTreeSet<&str> {
        value
            .and_then(Value::as_object)
            .map(|map| {
                map.keys()
                    .map(|key| key.trim())
                    .filter(|key| !key.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }

    let present_llm_provider_ids =
        id_set(root.get("llmSettings").and_then(|llm| llm.get("providers")));
    let present_llm_model_ids = id_set(root.get("llmSettings").and_then(|llm| llm.get("models")));
    let present_asr_online_ids = id_set(
        root.get("asr")
            .and_then(|asr| asr.get("providers"))
            .and_then(|providers| providers.get("online")),
    );
    let present_media_server_ids: std::collections::BTreeSet<&str> = root
        .get("mediaServers")
        .or_else(|| root.get("media_servers"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str))
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let target_id = status.target_id.trim();
    match status.category {
        CredentialCategory::LlmProvider => has_llm && !present_llm_provider_ids.contains(target_id),
        CredentialCategory::LlmModel => has_llm && !present_llm_model_ids.contains(target_id),
        CredentialCategory::AsrOnline => has_asr && !present_asr_online_ids.contains(target_id),
        CredentialCategory::MediaServer => {
            has_media_servers && !present_media_server_ids.contains(target_id)
        }
        CredentialCategory::HttpApiServer => has_http_api,
        CredentialCategory::AsrBatch | CredentialCategory::AsrStreaming => false,
    }
}

fn sync_credentials_from_legacy_app_config(
    services: &DesktopServices,
    config: &Value,
) -> Result<(), String> {
    let now_ms = SystemClock.now_ms().unwrap_or(0);
    let extracted = extract_config_credentials(config, now_ms);
    let root = config.as_object();
    services
        .credentials
        .apply_extracted_snapshot_sync(&extracted, &|status| {
            root.is_some_and(|root| should_prune_credential(status, root))
        })
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(category: CredentialCategory, target_id: &str) -> CredentialStatus {
        CredentialStatus {
            entity_id: category.entity_id(target_id),
            category,
            target_id: target_id.to_string(),
            configured: true,
            field_keys: vec!["apiKey".to_string()],
            updated_at_ms: 0,
        }
    }

    #[test]
    fn prune_predicate_keeps_present_ids_without_secrets() {
        let root = serde_json::json!({
            "llmSettings": {
                "providers": { "openai": { "apiHost": "https://api.openai.com/v1" } },
                "models": { "gpt-4o": { "provider": "openai", "model": "gpt-4o" } }
            },
            "asr": { "providers": { "online": { "deepgram": { "model": "nova-2" } } } },
            "mediaServers": [{ "id": "srv-1", "name": "Home", "serverType": "emby", "serverUrl": "https://emby.local" }]
        });
        let root = root.as_object().unwrap();

        // Present without an apiKey: the stored secret must survive.
        assert!(!should_prune_credential(
            &status(CredentialCategory::LlmProvider, "openai"),
            root
        ));
        assert!(!should_prune_credential(
            &status(CredentialCategory::LlmModel, "gpt-4o"),
            root
        ));
        assert!(!should_prune_credential(
            &status(CredentialCategory::AsrOnline, "deepgram"),
            root
        ));
        assert!(!should_prune_credential(
            &status(CredentialCategory::MediaServer, "srv-1"),
            root
        ));

        // Absent from the payload: pruned.
        assert!(should_prune_credential(
            &status(CredentialCategory::LlmProvider, "gone"),
            root
        ));
        assert!(should_prune_credential(
            &status(CredentialCategory::LlmModel, "gone-model"),
            root
        ));
        assert!(should_prune_credential(
            &status(CredentialCategory::AsrOnline, "gone-asr"),
            root
        ));
        assert!(should_prune_credential(
            &status(CredentialCategory::MediaServer, "srv-gone"),
            root
        ));

        // Runtime-only categories and absent sections are never pruned.
        assert!(!should_prune_credential(
            &status(CredentialCategory::AsrBatch, "aliyun"),
            root
        ));
        assert!(!should_prune_credential(
            &status(CredentialCategory::AsrStreaming, "volc"),
            root
        ));
        assert!(!should_prune_credential(
            &status(CredentialCategory::HttpApiServer, "default"),
            root
        ));
    }

    #[test]
    fn prune_predicate_prunes_http_api_key_when_payload_omits_it() {
        let root = serde_json::json!({ "httpServerApiKey": "" });
        assert!(should_prune_credential(
            &status(CredentialCategory::HttpApiServer, "default"),
            root.as_object().unwrap()
        ));
    }
}
