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
    let (records, failures) = match services.credentials.list_records_with_failures_sync() {
        Ok(result) => {
            services.credentials.note_load_unavailable(false);
            result
        }
        Err(err) => {
            services.credentials.note_load_unavailable(true);
            log::error!("[Config] Credential store unavailable during load_app_config: {err}");
            (Vec::new(), Vec::new())
        }
    };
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
    save_app_config_atomic(&services, &config)?;
    crate::platform::network::sync_global_network_proxy_from_config(Some(&config));
    let root = sona_core::config::unwrap_app_config_payload(&config);
    if let Some(mode_str) = root.get("localModelReleaseMode").and_then(|v| v.as_str()) {
        services.local_model_pool.set_release_mode(mode_str.into());
    }
    let game_enabled = root
        .get("gameModeEnabled")
        .and_then(|v| v.as_bool())
        .unwrap_or_else(|| services.local_model_pool.is_game_mode_enabled());
    let game_procs = root
        .get("gameModeProcessList")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    services
        .local_model_pool
        .set_game_mode(game_enabled, game_procs);
    let keep_resident = root
        .get("keepLiveAsrResident")
        .and_then(|v| v.as_bool())
        .or_else(|| {
            services
                .config
                .get_setting("keepLiveAsrResident")
                .ok()
                .flatten()
                .and_then(|v| v.as_bool())
        })
        .unwrap_or(true);
    apply_live_asr_residency_effect(&services, keep_resident).await;
    let gpu_mode = root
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
        .unwrap_or_else(|err| {
            log::error!(
                "[Config] Credential store unavailable while listing credential statuses: {err}"
            );
            (Vec::new(), Vec::new())
        });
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
    } else if key == "keepLiveAsrResident"
        && let Some(keep_resident) = value.as_bool()
    {
        apply_live_asr_residency_effect(&services, keep_resident).await;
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
    apply_live_asr_residency_effect(services, device.desktop.keep_live_asr_resident).await;
    let gpu_mode = serde_json::to_value(device.desktop.gpu_acceleration)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string));
    if let Some(controller) =
        tauri::Manager::try_state::<crate::app::server::ApiServerController>(app)
    {
        controller.replace_gpu_acceleration(gpu_mode).await;
    }
}

pub(crate) async fn apply_live_asr_residency_effect(
    services: &DesktopServices,
    keep_resident: bool,
) {
    let was_resident = services.asr.set_live_asr_resident(keep_resident);
    if was_resident && !keep_resident {
        services.asr.clear_prepared_live_leases().await;
        if services.local_model_pool.should_purge_on_task_end() {
            services.local_model_pool.purge_idle_on_task_end().await;
        }
    }
}

/// Synchronizes `live_asr_resident` and clears resident `prepared_live` leases when disabled,
/// without running `purge_idle_on_task_end()` so in-flight `start_*`/`resume_*` calls do not
/// self-evict freshly prepared models before `acquire`.
pub(crate) async fn sync_live_asr_residency_without_purge(
    services: &DesktopServices,
    keep_resident: bool,
) {
    let was_resident = services.asr.set_live_asr_resident(keep_resident);
    if was_resident && !keep_resident {
        services.asr.clear_prepared_live_leases().await;
    }
}

pub(crate) async fn sync_runtime_model_memory_config(services: &DesktopServices) {
    if let Ok(Some(mode_val)) = services.config.get_setting("localModelReleaseMode")
        && let Some(mode_str) = mode_val.as_str()
    {
        services.local_model_pool.set_release_mode(mode_str.into());
    }
    let game_enabled = services
        .config
        .get_setting("gameModeEnabled")
        .ok()
        .flatten()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let game_procs = services
        .config
        .get_setting("gameModeProcessList")
        .ok()
        .flatten()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default();
    services
        .local_model_pool
        .set_game_mode(game_enabled, &game_procs);
    let keep_resident = services
        .config
        .get_setting("keepLiveAsrResident")
        .ok()
        .flatten()
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    apply_live_asr_residency_effect(services, keep_resident).await;
}

#[tauri::command]
pub async fn reset_local_credentials(
    app: tauri::AppHandle,
    services: State<'_, DesktopServices>,
) -> Result<usize, String> {
    let deleted = services
        .credentials
        .reset_all_sync()
        .map_err(|err| err.to_string())?;
    crate::app::setup::refresh_runtime_config_services(&app).await;
    Ok(deleted)
}

pub(crate) fn save_app_config_atomic(
    services: &DesktopServices,
    config: &Value,
) -> Result<(), String> {
    let now_ms = SystemClock.now_ms().unwrap_or(0);
    let extracted = extract_config_credentials(config, now_ms);
    let root = sona_core::config::unwrap_app_config_payload(config).as_object();
    let skip_prune = services.credentials.was_load_unavailable();
    let prepared_subkey = services
        .credentials
        .prepare_snapshot_subkey(&extracted)
        .map_err(|err| err.to_string())?;
    services.config.save_stripped_legacy_with_tx_hook(config, |tx| {
        crate::platform::sync_credential_store::DesktopCredentialStore::apply_extracted_snapshot_in_tx_with_subkey(
            tx,
            prepared_subkey.as_deref(),
            &extracted,
            &|status| {
                !skip_prune
                    && root.is_some_and(|root| {
                        sona_core::config::should_prune_config_credential(
                            status.category,
                            &status.target_id,
                            root,
                        )
                    })
            },
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_sqlite::StaticMasterKeyProvider;
    use std::sync::Arc;

    #[test]
    fn load_unavailable_flag_prevents_save_app_config_atomic_from_pruning_credentials() {
        let temp_dir = tempfile::tempdir().unwrap();
        let ctx = Arc::new(sona_sqlite::SqliteApplicationContext::open(temp_dir.path()).unwrap());
        let sqlite = crate::platform::database::DesktopSqliteState::new(ctx);
        let emitter = Arc::new(crate::platform::event::MockEventEmitter::new());
        let services = DesktopServices::builder()
            .sqlite(sqlite)
            .event_emitter(emitter)
            .credential_master_key_provider(Arc::new(StaticMasterKeyProvider([0x21_u8; 32])))
            .build()
            .unwrap();

        services
            .credentials
            .set_fields_sync(
                CredentialCategory::LlmProvider,
                "openai",
                BTreeMap::from([("apiKey".to_string(), "sk-keep-me".to_string())]),
                1_000,
            )
            .unwrap();
        services.credentials.note_load_unavailable(true);

        let payload = serde_json::json!({
            "configVersion": 10,
            "llmSettings": {
                "providers": {}
            }
        });
        save_app_config_atomic(&services, &payload).unwrap();

        assert_eq!(
            services
                .credentials
                .get_fields_sync(CredentialCategory::LlmProvider, "openai")
                .unwrap()
                .unwrap()
                .get("apiKey")
                .map(String::as_str),
            Some("sk-keep-me")
        );

        services.credentials.note_load_unavailable(false);
        save_app_config_atomic(&services, &payload).unwrap();
        assert!(
            services
                .credentials
                .get_fields_sync(CredentialCategory::LlmProvider, "openai")
                .unwrap()
                .is_none()
        );
    }
}
