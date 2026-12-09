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
    if let Ok(records) = services.credentials.list_records_sync() {
        for record in &records {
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
pub fn load_portable_config(services: State<'_, DesktopServices>) -> Result<PortableConfig, String> {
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
    services
        .credentials
        .list_statuses_sync()
        .map_err(|err| err.to_string())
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

fn sync_credentials_from_legacy_app_config(
    services: &DesktopServices,
    config: &Value,
) -> Result<(), String> {
    let now_ms = SystemClock.now_ms().unwrap_or(0);
    let extracted = extract_config_credentials(config, now_ms);
    let extracted_ids: std::collections::BTreeSet<&str> =
        extracted.iter().map(|r| r.entity_id.as_str()).collect();

    for record in &extracted {
        services
            .credentials
            .upsert_record_sync(record)
            .map_err(|err| err.to_string())?;
    }

    // Delete credentials whose container exists in the payload with an explicitly cleared secret.
    if let Some(root) = config.as_object() {
        if (root.contains_key("httpServerApiKey") || root.contains_key("http_server_api_key"))
            && !extracted_ids.contains("http_api_server::default")
        {
            services
                .credentials
                .delete_sync("http_api_server::default")
                .map_err(|err| err.to_string())?;
        }
        if let Some(llm) = root.get("llmSettings").and_then(Value::as_object) {
            if let Some(providers) = llm.get("providers").and_then(Value::as_object) {
                for id in providers.keys() {
                    let entity_id = format!("llm_provider::{id}");
                    if !extracted_ids.contains(entity_id.as_str()) {
                        services
                            .credentials
                            .delete_sync(&entity_id)
                            .map_err(|err| err.to_string())?;
                    }
                }
            }
            if let Some(models) = llm.get("models").and_then(Value::as_object) {
                for id in models.keys() {
                    let entity_id = format!("llm_model::{id}");
                    if !extracted_ids.contains(entity_id.as_str()) {
                        services
                            .credentials
                            .delete_sync(&entity_id)
                            .map_err(|err| err.to_string())?;
                    }
                }
            }
        }
        if let Some(online) = root
            .get("asr")
            .and_then(|v| v.get("providers"))
            .and_then(|v| v.get("online"))
            .and_then(Value::as_object)
        {
            for id in online.keys() {
                let entity_id = format!("asr_online::{id}");
                if !extracted_ids.contains(entity_id.as_str()) {
                    services
                        .credentials
                        .delete_sync(&entity_id)
                        .map_err(|err| err.to_string())?;
                }
            }
        }
        if let Some(Value::Array(servers)) = root
            .get("mediaServers")
            .or_else(|| root.get("media_servers"))
        {
            for server in servers {
                if let Some(id) = server.get("id").and_then(Value::as_str) {
                    let entity_id = format!("media_server::{id}");
                    if !extracted_ids.contains(entity_id.as_str()) {
                        services
                            .credentials
                            .delete_sync(&entity_id)
                            .map_err(|err| err.to_string())?;
                    }
                }
            }
        }
    }
    Ok(())
}
