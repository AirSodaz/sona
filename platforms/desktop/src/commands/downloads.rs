use tauri::State;

use crate::services::DesktopServices;

#[tauri::command]
pub async fn cancel_download(
    services: State<'_, DesktopServices>,
    id: String,
) -> Result<bool, String> {
    Ok(services.downloads.notify_download(&id).await)
}

#[tauri::command]
pub async fn has_active_downloads(services: State<'_, DesktopServices>) -> Result<bool, String> {
    Ok(services.downloads.has_active_downloads().await)
}

#[tauri::command]
pub async fn list_active_downloads(
    services: State<'_, DesktopServices>,
) -> Result<Vec<crate::platform::model_downloads::ActiveDownloadSnapshot>, String> {
    Ok(services.downloads.list_active_downloads().await)
}

#[tauri::command]
pub async fn download_file(
    services: State<'_, DesktopServices>,
    url: String,
    output_path: String,
    id: String,
    expected_sha256: Option<String>,
) -> Result<(), String> {
    crate::platform::model_downloads::download_file(
        services.emitter.clone(),
        &services.downloads,
        url,
        output_path,
        id,
        expected_sha256,
    )
    .await
}

fn resolve_command_mirror_preferences(
    services: &DesktopServices,
    mirror: Option<String>,
    mirror_prefs: Option<sona_core::network::MirrorPreferences>,
) -> sona_core::network::MirrorPreferences {
    if let Some(prefs) = mirror_prefs {
        return prefs;
    }
    if let Some(legacy_mirror) = mirror {
        return sona_model_downloads::parse_download_mirror(&legacy_mirror).to_preferences();
    }
    let loaded = services.config.load().ok().flatten();
    let (_, prefs, _) =
        crate::platform::network::extract_network_settings_from_config(loaded.as_ref());
    prefs
}

#[tauri::command]
pub async fn download_preset_model(
    services: State<'_, DesktopServices>,
    model_id: String,
    download_id: String,
    mirror: Option<String>,
    mirror_prefs: Option<sona_core::network::MirrorPreferences>,
) -> Result<String, String> {
    let prefs = resolve_command_mirror_preferences(&services, mirror, mirror_prefs);
    crate::platform::model_downloads::download_preset_model_with_preferences(
        services.emitter.clone(),
        &services.active_models_dir(),
        &services.downloads,
        model_id,
        download_id,
        prefs,
    )
    .await
}

#[tauri::command]
pub async fn delete_preset_model(
    services: State<'_, DesktopServices>,
    model_id: String,
) -> Result<(), String> {
    crate::platform::model_downloads::delete_preset_model(&services.active_models_dir(), &model_id)
        .await
}

#[tauri::command]
pub async fn check_interrupted_download(
    services: State<'_, DesktopServices>,
    model_id: String,
) -> Result<Option<sona_core::models::downloads::InterruptedDownloadInfo>, String> {
    let models_dir = services.active_models_dir();
    tokio::task::spawn_blocking(move || {
        sona_core::models::downloads::inspect_interrupted_download(&models_dir, &model_id)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn clean_interrupted_download(
    services: State<'_, DesktopServices>,
    model_id: String,
) -> Result<bool, String> {
    let models_dir = services.active_models_dir();
    tokio::task::spawn_blocking(move || {
        sona_core::models::downloads::clean_interrupted_download(&models_dir, &model_id)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_cuda_addon_status(
    services: State<'_, DesktopServices>,
    mirror: Option<String>,
    mirror_prefs: Option<sona_core::network::MirrorPreferences>,
) -> Result<sona_core::runtime::cuda_addon::CudaAddonInspection, String> {
    let prefs = resolve_command_mirror_preferences(&services, mirror, mirror_prefs);
    let client = services.downloads.client()?;
    crate::platform::model_downloads::get_cuda_addon_status_with_preferences(
        &services.active_data_dir(),
        &client,
        &prefs,
    )
    .await
}

#[tauri::command]
pub async fn get_gpu_backend_capabilities() -> sona_core::runtime::gpu::RuntimeGpuCapabilities {
    let backends = crate::platform::models::hardware::check_gpu_backend_capabilities().await;
    sona_core::runtime::gpu::RuntimeGpuCapabilities {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        backends,
    }
}

#[tauri::command]
pub async fn activate_cuda_addon(
    services: State<'_, DesktopServices>,
) -> Result<sona_core::runtime::cuda_addon::CudaAddonInspection, String> {
    crate::platform::model_downloads::activate_cuda_addon(&services.active_data_dir()).await
}

pub(crate) async fn release_idle_cuda_caches_parts(
    asr: &crate::integrations::asr::AsrState,
    local_model_pool: &crate::integrations::models::LocalModelPool,
    translation_pool: &crate::integrations::translation::TranslationModelPool,
) -> bool {
    asr.prune_idle_model_caches().await;
    let _ = local_model_pool.purge_all_idle().await;
    translation_pool.prune_idle();
    sona_llama_cpp::prune_idle_llama_models();
    sona_llama_cpp::prune_idle_llm_models();
    asr.has_active_cuda_models().await
        || local_model_pool.has_active_cuda_llama_models()
        || local_model_pool.has_active_cuda_onnx_models()
        || translation_pool.has_active_cuda_models()
}

pub(crate) async fn release_idle_cuda_caches(services: &DesktopServices) -> bool {
    release_idle_cuda_caches_parts(
        &services.asr,
        &services.local_model_pool,
        &services.translation_pool,
    )
    .await
}

#[tauri::command]
pub async fn uninstall_cuda_addon(
    app: tauri::AppHandle,
    services: State<'_, DesktopServices>,
) -> Result<sona_core::runtime::cuda_addon::CudaAddonUninstallResult, String> {
    let has_active_pool_cuda = release_idle_cuda_caches(&services).await;

    let result = crate::platform::model_downloads::uninstall_cuda_addon(
        &services.active_data_dir(),
        has_active_pool_cuda,
    )
    .await?;

    if let Ok(Some(current)) = services.config.get_setting("gpuAcceleration")
        && current
            .as_str()
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("cuda"))
    {
        let _ = services
            .config
            .set_setting("gpuAcceleration", &serde_json::json!("auto"));
        if let Some(controller) =
            tauri::Manager::try_state::<crate::app::server::ApiServerController>(&app)
        {
            controller
                .replace_gpu_acceleration(Some("auto".to_string()))
                .await;
        }
    }

    Ok(result)
}

#[tauri::command]
pub async fn download_cuda_addon(
    services: State<'_, DesktopServices>,
    download_id: String,
    mirror: Option<String>,
    mirror_prefs: Option<sona_core::network::MirrorPreferences>,
    version: Option<String>,
    custom_url: Option<String>,
    expected_sha256: Option<String>,
) -> Result<sona_core::runtime::cuda_addon::CudaAddonInspection, String> {
    let prefs = resolve_command_mirror_preferences(&services, mirror, mirror_prefs);
    let cuda_dir = services
        .active_data_dir()
        .join(sona_core::runtime::cuda_addon::CUDA_ADDON_SUBPATH);
    let asr = std::sync::Arc::clone(&services.asr);
    let local_model_pool = std::sync::Arc::clone(&services.local_model_pool);
    let translation_pool = std::sync::Arc::clone(&services.translation_pool);

    crate::platform::model_downloads::download_and_install_cuda_addon_with_prepare_and_preferences(
        services.emitter.clone(),
        &services.active_data_dir(),
        &services.downloads,
        download_id,
        prefs,
        version,
        custom_url,
        expected_sha256,
        move || {
            let cuda_dir = cuda_dir.clone();
            let asr = std::sync::Arc::clone(&asr);
            let local_model_pool = std::sync::Arc::clone(&local_model_pool);
            let translation_pool = std::sync::Arc::clone(&translation_pool);
            async move {
                let has_active_pool_cuda = release_idle_cuda_caches_parts(
                    &asr,
                    &local_model_pool,
                    &translation_pool,
                )
                .await;
                if has_active_pool_cuda {
                    return Err(
                        "Cannot update the CUDA runtime addon while a CUDA model is actively running."
                            .to_string(),
                    );
                }
                if !cuda_dir.exists() {
                    return Ok(());
                }
                let unloaded = tokio::task::spawn_blocking(sona_llama_cpp::unload_cuda_backend)
                    .await
                    .map_err(|error| error.to_string())?
                    .map_err(|error| error.to_string())?;
                if !unloaded {
                    return Err(
                        "Cannot update the CUDA runtime addon while a CUDA model is actively running."
                            .to_string(),
                    );
                }
                Ok(())
            }
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::release_idle_cuda_caches_parts;

    #[tokio::test]
    async fn release_idle_cuda_caches_preserves_active_sherpa_cuda_guard() {
        let asr = crate::integrations::asr::AsrState::new();
        let local_model_pool = crate::integrations::models::LocalModelPool::new();
        let translation_pool = crate::integrations::translation::TranslationModelPool::new();

        let key = sona_sherpa_onnx::runtime::ModelConfigKey::new(
            "C:/models/demo".to_string(),
            "sensevoice".to_string(),
            4,
            true,
            "auto".to_string(),
            None,
            None,
        );
        let (cell, _, _) = asr
            .recognizer_pool()
            .recognizer_cell_and_provider_for_gpu_plan(
                &key,
                vec![Some("cuda".to_string())],
                Some("cuda".to_string()),
            )
            .await;

        assert!(release_idle_cuda_caches_parts(&asr, &local_model_pool, &translation_pool).await);

        drop(cell);
        assert!(!release_idle_cuda_caches_parts(&asr, &local_model_pool, &translation_pool).await);
    }
}
