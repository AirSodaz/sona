use crate::services::DesktopServices;

use super::types::DownloadPresetModelRequest;

pub async fn get_model_catalog(services: &DesktopServices) -> Result<serde_json::Value, String> {
    let models_dir = services.active_models_dir();
    let snapshot = tokio::task::spawn_blocking(move || {
        let _ = sona_runtime_fs::ensure_directory_exists(&models_dir);
        sona_runtime_fs::build_model_catalog_snapshot(&models_dir)
    })
    .await
    .map_err(|e| e.to_string())?;
    serde_json::to_value(&snapshot).map_err(|e| e.to_string())
}

pub async fn download_preset_model(
    services: &DesktopServices,
    req: DownloadPresetModelRequest,
) -> Result<String, String> {
    let download_id = req
        .download_id
        .unwrap_or_else(|| format!("mcp-{}", uuid::Uuid::new_v4()));
    let emitter = services.emitter.clone();
    let downloads_service = services.downloads.clone();
    let model_id = req.model_id;

    let loaded_config = services.config.load().ok().flatten();
    let (_, config_mirror_prefs, metered_policy) =
        crate::platform::network::extract_network_settings_from_config(loaded_config.as_ref());
    let mirror_prefs = match req
        .mirror
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
    {
        Some(explicit) => sona_model_downloads::parse_download_mirror(explicit).to_preferences(),
        None => config_mirror_prefs,
    };

    let models_dir = services.active_models_dir();
    let resolved = sona_core::models::downloads::resolve_model_download(&model_id, &models_dir)
        .map_err(|e| e.to_string())?;
    let already_valid = sona_model_downloads::installed_model_is_valid(&resolved)
        .await
        .map_err(|e| e.to_string())?;
    if !already_valid {
        sona_model_downloads::enforce_metered_download_policy(metered_policy, false)
            .await
            .map_err(|e| e.to_string())?;
    }

    match services
        .downloads
        .acquire_or_join_model_download(model_id.clone(), download_id)
    {
        crate::platform::model_downloads::ModelDownloadSlot::Owner {
            download_id,
            notify,
            guard,
        } => {
            let models_dir_clone = models_dir.clone();
            let dl_id_clone = download_id.clone();
            tokio::spawn(async move {
                if let Err(e) = crate::platform::model_downloads::run_owned_preset_model_download(
                    emitter,
                    &models_dir_clone,
                    &downloads_service,
                    model_id,
                    dl_id_clone,
                    notify,
                    guard,
                    mirror_prefs,
                )
                .await
                {
                    log::error!("[AgentControl] Background model download failed: {e}");
                }
            });
            Ok(download_id)
        }
        crate::platform::model_downloads::ModelDownloadSlot::Joined {
            canonical_download_id,
            ..
        } => Ok(canonical_download_id),
    }
}

pub async fn cancel_download(
    services: &DesktopServices,
    download_id: String,
) -> Result<bool, String> {
    Ok(services.downloads.notify_download(&download_id).await)
}

pub async fn delete_preset_model(
    services: &DesktopServices,
    model_id: String,
) -> Result<bool, String> {
    crate::platform::model_downloads::delete_preset_model(&services.active_models_dir(), &model_id)
        .await?;
    Ok(true)
}
