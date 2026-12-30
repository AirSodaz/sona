use async_trait::async_trait;
use sona_api_server::{
    ApiServerDashboardSnapshot, ApiServerPlatform, ApiServerPlatformError, ApiServerServiceParts,
    LLM_POLISH_UNAVAILABLE, LLM_TRANSLATE_UNAVAILABLE, ONLINE_ASR_BATCH_UNAVAILABLE,
    OnlineBatchRequest, RunningApiServer, start_api_server_runtime,
};
use sona_core::runtime::serve::{ServeRuntimeArgs, resolve_serve_runtime_options};
use std::collections::HashMap;
use std::sync::Arc;
use tauri::Manager;
use tokio::sync::Mutex as AsyncMutex;

pub const DESKTOP_ONLINE_ASR_BATCH_UNAVAILABLE: &str = "Online ASR batch is unavailable in the desktop app because no online ASR configuration is loaded. Start the API Server from the desktop app to use configured Online ASR providers.";

fn local_batch_transcriber() -> sona_application::local_asr::LocalBatchTranscriberRouter {
    sona_application::local_asr::LocalBatchTranscriberRouter::new(
        crate::integrations::asr::local_asr_registry_default(),
    )
}

#[derive(Clone)]
struct DesktopGpuAvailabilityProvider {
    gpu_acceleration: Arc<tokio::sync::RwLock<Option<String>>>,
}

#[async_trait]
impl sona_core::ports::runtime::GpuAvailabilityPort for DesktopGpuAvailabilityProvider {
    async fn is_gpu_available(&self) -> bool {
        let caps = self.gpu_backend_capabilities().await;
        let guard = self.gpu_acceleration.read().await;
        let mode = guard.as_deref().unwrap_or("auto");
        caps.supports_mode(mode) && !mode.trim().eq_ignore_ascii_case("cpu")
    }

    async fn gpu_backend_capabilities(&self) -> sona_core::runtime::gpu::GpuBackendCapabilities {
        crate::platform::hardware::check_gpu_backend_capabilities().await
    }
}

pub struct ApiServerController {
    running_server: Arc<AsyncMutex<Option<RunningApiServer>>>,
    online_asr_config: Arc<tokio::sync::RwLock<HashMap<String, serde_json::Value>>>,
    gpu_acceleration: Arc<tokio::sync::RwLock<Option<String>>>,
}

impl Default for ApiServerController {
    fn default() -> Self {
        Self {
            running_server: Arc::new(AsyncMutex::new(None)),
            online_asr_config: Arc::new(tokio::sync::RwLock::new(HashMap::new())),
            gpu_acceleration: Arc::new(tokio::sync::RwLock::new(None)),
        }
    }
}

impl ApiServerController {
    pub(crate) fn online_asr_config(
        &self,
    ) -> Arc<tokio::sync::RwLock<HashMap<String, serde_json::Value>>> {
        self.online_asr_config.clone()
    }

    pub(crate) fn gpu_acceleration(&self) -> Arc<tokio::sync::RwLock<Option<String>>> {
        self.gpu_acceleration.clone()
    }

    pub(crate) async fn replace_gpu_acceleration(&self, gpu_acceleration: Option<String>) {
        let normalized = sona_core::runtime::gpu::resolve_gpu_acceleration(gpu_acceleration)
            .ok()
            .flatten();
        *self.gpu_acceleration.write().await = normalized.clone();
        let handle = self
            .running_server
            .lock()
            .await
            .as_ref()
            .map(RunningApiServer::dashboard_handle);
        if let Some(handle) = handle {
            handle.set_gpu_acceleration(normalized).await;
        }
    }

    pub(crate) async fn replace_online_asr_config(
        &self,
        config_map: HashMap<String, serde_json::Value>,
    ) {
        *self.online_asr_config.write().await = config_map;
    }

    pub(crate) async fn take_running_server(&self) -> Option<RunningApiServer> {
        self.running_server.lock().await.take()
    }

    pub(crate) async fn set_running_server(&self, running_server: RunningApiServer) {
        *self.running_server.lock().await = Some(running_server);
    }

    pub(crate) async fn dashboard_snapshot(&self) -> Result<ApiServerDashboardSnapshot, String> {
        let dashboard = self
            .running_server
            .lock()
            .await
            .as_ref()
            .map(RunningApiServer::dashboard_handle)
            .ok_or_else(|| "API server is not running".to_string())?;

        dashboard
            .snapshot()
            .await
            .map_err(|error| error.to_string())
    }
    pub(crate) async fn active_job_count(&self) -> (usize, usize) {
        if let Some(server) = &*self.running_server.lock().await {
            server.active_job_count().await
        } else {
            (0, 0)
        }
    }

    pub(crate) async fn has_active_jobs(&self) -> bool {
        let (processing, pending) = self.active_job_count().await;
        processing > 0 || pending > 0
    }

    pub(crate) async fn stop_for_storage_migration(&self) -> Result<bool, String> {
        let mut lock = self.running_server.lock().await;
        let Some(server) = lock.as_ref() else {
            return Ok(false);
        };
        if server.has_active_jobs().await {
            let (processing, pending) = server.active_job_count().await;
            return Err(format!(
                "Cannot migrate storage while API server has active transcription jobs (processing: {processing}, pending: {pending}). Please wait for tasks to finish or stop the API server."
            ));
        }
        let server = lock.take().expect("checked is_some");
        drop(lock);
        server.stop().await.map_err(|error| {
            format!("Failed to stop API server cleanly before migration: {error}")
        })?;
        log::info!("[Storage] API server cleanly stopped for storage migration.");
        Ok(true)
    }
}

#[derive(Clone)]
struct TauriApiServerPlatform {
    app: Option<tauri::AppHandle>,
}

impl TauriApiServerPlatform {
    fn from_app(app: Option<tauri::AppHandle>) -> Self {
        Self { app }
    }

    fn app_handle(&self) -> Option<&tauri::AppHandle> {
        self.app.as_ref()
    }
}

#[async_trait]
impl ApiServerPlatform for TauriApiServerPlatform {
    async fn transcribe_online_batch(
        &self,
        request: OnlineBatchRequest,
    ) -> Result<Vec<sona_core::transcription::transcript::TranscriptSegment>, ApiServerPlatformError>
    {
        let Some(app_handle) = self.app_handle() else {
            return Err(ApiServerPlatformError::unavailable(
                ONLINE_ASR_BATCH_UNAVAILABLE,
            ));
        };
        if request.config.is_null()
            || request
                .config
                .get("apiKey")
                .and_then(serde_json::Value::as_str)
                .is_none_or(str::is_empty)
        {
            return Err(ApiServerPlatformError::unavailable(
                DESKTOP_ONLINE_ASR_BATCH_UNAVAILABLE,
            ));
        }

        let services = app_handle.state::<crate::services::DesktopServices>();
        let asr_request = sona_api_server::online_batch_request_to_core_request(&request);
        let result = crate::integrations::asr::process_batch_file(
            services.emitter.clone(),
            &services.asr,
            request.file_path,
            None,
            asr_request,
            None,
            None,
        )
        .await
        .map_err(|error| ApiServerPlatformError::transcription(error.to_string()));
        if services.local_model_pool.should_purge_on_task_end() {
            services.local_model_pool.purge_idle_on_task_end().await;
        }
        result
    }

    async fn polish_segments(
        &self,
        segments: Vec<sona_core::transcription::transcript::TranscriptSegment>,
        config: Option<sona_core::llm::requests::LlmConfig>,
    ) -> Result<Vec<sona_core::transcription::transcript::TranscriptSegment>, ApiServerPlatformError>
    {
        let Some(app_handle) = self.app_handle() else {
            return Err(ApiServerPlatformError::unavailable(LLM_POLISH_UNAVAILABLE));
        };

        let llm_config = match config {
            Some(c) => c,
            None => crate::platform::api_server_config::load_feature_llm_config_for_app(
                app_handle, "polish",
            )
            .ok_or_else(|| {
                ApiServerPlatformError::unavailable(
                    "No LLM configuration provided or configured for polish",
                )
            })?,
        };

        let request = sona_core::llm::requests::PolishSegmentsRequest {
            task_id: uuid::Uuid::new_v4().to_string(),
            config: llm_config,
            segments: sona_core::llm::jobs::segment_inputs_from_transcript(&segments),
            chunk_size: None,
            context: None,
            keywords: None,
            mode: None,
        };

        let polished_items = crate::integrations::llm::polish_transcript_segments_command_for_app(
            app_handle.clone(),
            request,
        )
        .await
        .map_err(ApiServerPlatformError::unavailable)?;

        let segments =
            sona_core::llm::jobs::merge_polished_items_into_segments(segments, &polished_items);
        Ok(segments)
    }

    async fn translate_segments(
        &self,
        segments: Vec<sona_core::transcription::transcript::TranscriptSegment>,
        target_language: String,
        config: Option<sona_core::llm::requests::LlmConfig>,
    ) -> Result<Vec<sona_core::transcription::transcript::TranscriptSegment>, ApiServerPlatformError>
    {
        let Some(app_handle) = self.app_handle() else {
            return Err(ApiServerPlatformError::unavailable(
                LLM_TRANSLATE_UNAVAILABLE,
            ));
        };

        let llm_config = match config {
            Some(c) => c,
            None => crate::platform::api_server_config::load_feature_llm_config_for_app(
                app_handle,
                "translation",
            )
            .ok_or_else(|| {
                ApiServerPlatformError::unavailable(
                    "No LLM configuration provided or configured for translation",
                )
            })?,
        };

        let request = sona_core::llm::requests::TranslateSegmentsRequest {
            task_id: uuid::Uuid::new_v4().to_string(),
            config: llm_config,
            segments: sona_core::llm::jobs::segment_inputs_from_transcript(&segments),
            chunk_size: None,
            target_language,
            target_language_name: None,
            source_language: None,
            context: None,
            keywords: None,
            post_process_replacements: None,
        };

        let translated_items =
            crate::integrations::llm::translate_transcript_segments_command_for_app(
                app_handle.clone(),
                request,
            )
            .await
            .map_err(ApiServerPlatformError::unavailable)?;

        let segments =
            sona_core::llm::jobs::merge_translated_items_into_segments(segments, &translated_items);
        Ok(segments)
    }
}

pub async fn refresh_online_asr_config(
    controller: &ApiServerController,
    config_map: HashMap<String, serde_json::Value>,
) {
    controller.replace_online_asr_config(config_map).await;
}

#[allow(clippy::too_many_arguments)]
pub async fn start_api_server(
    app: tauri::AppHandle,
    controller: tauri::State<'_, ApiServerController>,
    host: String,
    port: u16,
    api_key: String,
    max_concurrent: usize,
    max_queue_size: usize,
    max_upload_size_mb: usize,
    job_ttl_minutes: u64,
    max_streaming: usize,
    ip_whitelist: String,
    gpu_acceleration: String,
) -> Result<String, String> {
    crate::platform::api_server_config::ensure_start_api_key(&api_key)?;
    let runtime_dirs =
        crate::platform::api_server_runtime::resolve_api_server_runtime_dirs_for_app(&app)?;
    let temp_dir = runtime_dirs.temp_dir;
    let models_dir = runtime_dirs.models_dir;

    let online_asr_config = controller.online_asr_config();
    let platform = Arc::new(TauriApiServerPlatform::from_app(Some(app.clone())));
    let recognizer_pool = crate::integrations::asr::recognizer_pool_for_app(Some(&app));
    let registry = crate::integrations::asr::local_asr_registry(recognizer_pool.clone());
    let streaming_transcriber = Arc::new(
        crate::integrations::asr::create_desktop_streaming_asr_factory(registry, recognizer_pool),
    );
    let ffmpeg_path = crate::platform::api_server_config::load_ffmpeg_path_for_app(&app);
    let resolved = resolve_serve_runtime_options(
        ServeRuntimeArgs {
            host: Some(host),
            port: Some(port),
            api_key: Some(api_key),
            default_models_dir: Some(models_dir),
            ip_whitelist: Some(ip_whitelist),
            max_streaming: Some(max_streaming),
            max_concurrent: Some(max_concurrent),
            max_queue_size: Some(max_queue_size),
            max_upload_size_mb: Some(max_upload_size_mb),
            job_ttl_minutes: Some(job_ttl_minutes),
            gpu_acceleration: Some(gpu_acceleration),
            ffmpeg_path,
            ..Default::default()
        },
        None,
    )
    .map_err(|error| error.to_string())?;

    let previous_server = controller.take_running_server().await;
    if let Some(server) = previous_server {
        server.dashboard.abort_all_active().await;
        if let Err(error) = server.stop().await {
            log::warn!("Previous HTTP API Server stopped with error: {}", error);
        }
    }

    refresh_online_asr_config(
        &controller,
        crate::platform::api_server_config::load_online_asr_config_for_app(&app),
    )
    .await;

    let server_gpu_acceleration = resolved.transcription_defaults.gpu_acceleration.clone();
    controller
        .replace_gpu_acceleration(server_gpu_acceleration)
        .await;
    let running_server = start_api_server_runtime(ApiServerServiceParts {
        resolved,
        temp_dir,
        online_asr_config,
        batch_transcriber: Arc::new(local_batch_transcriber()),
        media_validator: Arc::new(sona_media_detector::MagicNumberMediaFileValidator),
        gpu_availability: Arc::new(DesktopGpuAvailabilityProvider {
            gpu_acceleration: controller.gpu_acceleration(),
        }),
        model_catalog: Arc::new(sona_runtime_fs::RuntimeModelCatalogProvider),
        batch_plan_resolver: Arc::new(sona_runtime_fs::RuntimeBatchTranscribePlanResolver),
        platform,
        streaming_transcriber: Some(streaming_transcriber),
        web_dist_dir: None,
    })
    .await
    .map_err(|error| error.to_string())?;
    let normalized_whitelist = running_server.normalized_ip_whitelist.clone();
    controller.set_running_server(running_server).await;

    Ok(normalized_whitelist)
}
#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum StopApiServerError {
    #[error("Active jobs running (processing: {processing}, pending: {pending})")]
    ActiveJobsRunning { processing: usize, pending: usize },
    #[error("API server stop failed: {0}")]
    System(String),
}

pub async fn stop_api_server(
    controller: tauri::State<'_, ApiServerController>,
    force: bool,
) -> Result<(), StopApiServerError> {
    if !force && controller.has_active_jobs().await {
        let (processing, pending) = controller.active_job_count().await;
        return Err(StopApiServerError::ActiveJobsRunning {
            processing,
            pending,
        });
    }
    let running_server = controller.take_running_server().await;
    if let Some(server) = running_server {
        if force {
            let aborted = server.dashboard.abort_all_active().await;
            log::info!("Forced stop aborted {} active task(s)", aborted);
        }
        server
            .stop()
            .await
            .map_err(|error| StopApiServerError::System(error.to_string()))?;
        log::info!("Sent shutdown signal to API server.");
    }
    Ok(())
}

pub fn start_from_app_handle(app_handle: &tauri::AppHandle) {
    let app_handle = app_handle.clone();
    tauri::async_runtime::spawn(async move {
        let settings =
            match crate::platform::api_server_config::load_api_server_startup_settings_for_app(
                &app_handle,
            ) {
                Ok(settings) => settings,
                Err(err) => {
                    log::error!("Failed to load API server startup settings safely: {err}");
                    return;
                }
            };

        if settings.enabled {
            let runtime_dirs =
                match crate::platform::api_server_runtime::resolve_api_server_runtime_dirs_for_app(
                    &app_handle,
                ) {
                    Ok(dirs) => dirs,
                    Err(e) => {
                        log::error!("Failed to get app_local_data_dir: {}", e);
                        return;
                    }
                };
            let temp_dir = runtime_dirs.temp_dir;
            let models_dir = runtime_dirs.models_dir;
            let ffmpeg_path =
                crate::platform::api_server_config::load_ffmpeg_path_for_app(&app_handle);
            let resolved = match resolve_serve_runtime_options(
                ServeRuntimeArgs {
                    default_models_dir: Some(models_dir),
                    ffmpeg_path,
                    ..Default::default()
                },
                Some(settings.config),
            ) {
                Ok(resolved) => resolved,
                Err(e) => {
                    log::error!("HTTP API Server failed to resolve startup settings: {}", e);
                    return;
                }
            };
            if let Err(e) =
                crate::platform::api_server_config::ensure_start_api_key(&resolved.api_key)
            {
                log::error!("{e}");
                return;
            }

            let controller = app_handle.state::<ApiServerController>();
            let online_asr_config = controller.online_asr_config();
            let platform = Arc::new(TauriApiServerPlatform::from_app(Some(app_handle.clone())));
            let recognizer_pool =
                crate::integrations::asr::recognizer_pool_for_app(Some(&app_handle));
            let registry = crate::integrations::asr::local_asr_registry(recognizer_pool.clone());
            let streaming_transcriber = Arc::new(
                crate::integrations::asr::create_desktop_streaming_asr_factory(
                    registry,
                    recognizer_pool,
                ),
            );
            refresh_online_asr_config(
                &controller,
                crate::platform::api_server_config::load_online_asr_config_for_app(&app_handle),
            )
            .await;

            let server_gpu_acceleration = resolved.transcription_defaults.gpu_acceleration.clone();
            controller
                .replace_gpu_acceleration(server_gpu_acceleration)
                .await;
            let running_server = match start_api_server_runtime(ApiServerServiceParts {
                resolved,
                temp_dir,
                online_asr_config,
                batch_transcriber: Arc::new(local_batch_transcriber()),
                media_validator: Arc::new(sona_media_detector::MagicNumberMediaFileValidator),
                gpu_availability: Arc::new(DesktopGpuAvailabilityProvider {
                    gpu_acceleration: controller.gpu_acceleration(),
                }),
                model_catalog: Arc::new(sona_runtime_fs::RuntimeModelCatalogProvider),
                batch_plan_resolver: Arc::new(sona_runtime_fs::RuntimeBatchTranscribePlanResolver),
                platform,
                streaming_transcriber: Some(streaming_transcriber),
                web_dist_dir: None,
            })
            .await
            {
                Ok(running_server) => running_server,
                Err(e) => {
                    log::error!("HTTP API Server failed: {}", e);
                    return;
                }
            };

            controller.set_running_server(running_server).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap as StdHashMap;

    #[tokio::test]
    async fn api_server_dashboard_snapshot_requires_a_running_server() {
        let controller = ApiServerController::default();

        let error = match controller.dashboard_snapshot().await {
            Ok(_) => panic!("controller without a server should reject dashboard reads"),
            Err(error) => error,
        };

        assert_eq!(error, "API server is not running");
    }

    #[tokio::test]
    async fn refresh_online_asr_config_updates_controller_before_server_start() {
        let controller = ApiServerController::default();
        let mut config_map = StdHashMap::new();
        config_map.insert(
            "volcengine".to_string(),
            serde_json::json!({
                "apiKey": "sqlite-key"
            }),
        );

        refresh_online_asr_config(&controller, config_map).await;

        let config_handle = controller.online_asr_config();
        let config = config_handle.read().await;
        assert_eq!(
            config
                .get("volcengine")
                .and_then(|value| value.get("apiKey"))
                .and_then(serde_json::Value::as_str),
            Some("sqlite-key")
        );
    }

    #[tokio::test]
    async fn stop_for_storage_migration_returns_false_when_no_server_running() {
        let controller = ApiServerController::default();
        let stopped = controller
            .stop_for_storage_migration()
            .await
            .expect("should succeed when no server is running");
        assert!(!stopped);
    }
}
