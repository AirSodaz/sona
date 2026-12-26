use std::collections::HashMap;
use std::path::Path as StdPath;
use std::sync::Arc;

use sona_core::ports::asr::online_asr_providers;
use sona_core::ports::runtime::{GpuAvailabilityPort, ModelCatalogPort};

use crate::ApiServerPlatformError;
use crate::state::ServerState;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    pub status: String,
    pub uptime: u64,
    pub active_jobs: usize,
    pub pending_jobs: usize,
    pub cache_space_bytes: u64,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineAsrProviderInfo {
    pub id: String,
    pub languages: Vec<String>,
    pub language_mode: sona_core::models::preset_models::LanguageMode,
    pub configured: bool,
    pub supports_batch: bool,
    pub supports_streaming: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApiServerModelInfo {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub languages: Vec<String>,
    pub language_mode: sona_core::models::preset_models::LanguageMode,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApiServerAvailableModel {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub engine: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_name: Option<String>,
    pub brand: String,
    pub languages: Vec<String>,
    pub language_mode: sona_core::models::preset_models::LanguageMode,
}

fn resolve_model_brand(id: &str, name: &str) -> String {
    let token = format!("{id} {name}").to_lowercase();
    if token.contains("volcengine") || token.contains("doubao") {
        "volcengine".to_string()
    } else if token.contains("groq") {
        "groq".to_string()
    } else if token.contains("mistral") || token.contains("voxtral") {
        "mistral".to_string()
    } else if token.contains("openai") {
        "openai".to_string()
    } else if token.contains("deepgram") {
        "deepgram".to_string()
    } else if token.contains("assembly") {
        "assemblyai".to_string()
    } else if token.contains("elevenlabs") {
        "elevenlabs".to_string()
    } else if token.contains("sensevoice")
        || token.contains("sense-voice")
        || token.contains("qwen")
    {
        "sensevoice".to_string()
    } else if token.contains("whisper") {
        "whisper".to_string()
    } else if token.contains("paraformer") {
        "paraformer".to_string()
    } else if token.contains("funasr") {
        "funasr-nano".to_string()
    } else if token.contains("zipformer") || token.contains("icefall") || token.contains("k2") {
        "zipformer".to_string()
    } else if token.contains("firered") || token.contains("fire-red") {
        "firered".to_string()
    } else if token.contains("moonshine") {
        "moonshine".to_string()
    } else if token.contains("dolphin") {
        "dolphin".to_string()
    } else if token.contains("r2t2") {
        "r2t2".to_string()
    } else {
        "generic".to_string()
    }
}

fn provider_friendly_name(provider_id: &str) -> &str {
    match provider_id {
        "volcengine-doubao" => "火山引擎 豆包语音大模型",
        "groq-whisper" => "Groq Whisper",
        "mistral-voxtral" => "Mistral Voxtral",
        "openai-whisper" => "OpenAI Whisper",
        "deepgram" => "Deepgram",
        "assemblyai" => "AssemblyAI",
        "elevenlabs" => "ElevenLabs",
        _ => provider_id,
    }
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InfoResponse {
    pub platform: String,
    pub gpu_available: bool,
    pub gpu_backends: sona_core::runtime::gpu::GpuBackendCapabilities,
    pub models: Vec<ApiServerModelInfo>,
    pub vad_installed: bool,
    pub punctuation_installed: bool,
    pub online_asr_providers: Vec<OnlineAsrProviderInfo>,
    pub available_models: Vec<ApiServerAvailableModel>,
}

pub async fn build_info_response(
    gpu_availability: Arc<dyn GpuAvailabilityPort>,
    model_catalog: Arc<dyn ModelCatalogPort>,
    models_dir: &StdPath,
    online_asr_config: &HashMap<String, serde_json::Value>,
) -> Result<InfoResponse, ApiServerPlatformError> {
    let gpu_available = gpu_availability.is_gpu_available().await;
    let gpu_backends = gpu_availability.gpu_backend_capabilities().await;
    let models_dir = models_dir.to_path_buf();
    let snapshot = tokio::task::spawn_blocking(move || {
        model_catalog.build_model_catalog_snapshot(&models_dir)
    })
    .await
    .map_err(|error| {
        ApiServerPlatformError::information(format!("Failed to build model snapshot: {error}"))
    })?
    .map_err(|error| ApiServerPlatformError::information(error.to_string()))?;

    let installed_models = snapshot
        .models
        .iter()
        .filter(|m| m.is_installed && m.is_asr())
        .map(|m| ApiServerModelInfo {
            id: m.id.clone(),
            name: m.selection_label(),
            description: Some(m.description.clone()),
            languages: m.languages.clone(),
            language_mode: m.language_mode,
        })
        .collect::<Vec<_>>();
    let vad_installed = snapshot.models.iter().any(|m| {
        m.is_installed
            && m.model_type == sona_core::models::preset_models::ModelCatalogModelType::Vad
    });
    let punctuation_installed = snapshot.models.iter().any(|m| {
        m.is_installed
            && m.model_type == sona_core::models::preset_models::ModelCatalogModelType::Punctuation
    });

    let online_asr_providers: Vec<OnlineAsrProviderInfo> = online_asr_providers()
        .iter()
        .map(|provider| {
            let configured = online_asr_config
                .get(&provider.id)
                .and_then(|config| config.get("apiKey"))
                .and_then(serde_json::Value::as_str)
                .is_some_and(|api_key| !api_key.is_empty());
            OnlineAsrProviderInfo {
                id: provider.id.clone(),
                languages: provider.languages.clone(),
                language_mode: provider.language_mode,
                configured,
                supports_batch: provider.batch.local_file_mode.supported,
                supports_streaming: provider.streaming.supported.unwrap_or(false),
            }
        })
        .collect();

    let mut available_models = Vec::new();

    for m in &installed_models {
        available_models.push(ApiServerAvailableModel {
            id: m.id.clone(),
            name: m.name.clone(),
            description: m.description.clone(),
            engine: "local".to_string(),
            provider_id: None,
            provider_name: None,
            brand: resolve_model_brand(&m.id, &m.name),
            languages: m.languages.clone(),
            language_mode: m.language_mode,
        });
    }

    for provider in sona_core::ports::asr::online_asr_providers() {
        let configured = online_asr_config
            .get(&provider.id)
            .and_then(|config| config.get("apiKey"))
            .and_then(serde_json::Value::as_str)
            .is_some_and(|api_key| !api_key.is_empty());
        if !configured || !provider.batch.local_file_mode.supported {
            continue;
        }

        let provider_name = provider_friendly_name(&provider.id).to_string();
        let batch_models: Vec<_> = provider
            .models
            .iter()
            .filter(|m| m.modes.contains(&"batch".to_string()))
            .collect();

        if batch_models.is_empty() {
            let model_name = provider
                .spec
                .as_ref()
                .map(|s| s.model_name.clone())
                .unwrap_or_else(|| provider_name.clone());
            available_models.push(ApiServerAvailableModel {
                id: provider.id.clone(),
                name: model_name,
                description: None,
                engine: "online".to_string(),
                provider_id: Some(provider.id.clone()),
                provider_name: Some(provider_name),
                brand: resolve_model_brand(&provider.id, ""),
                languages: provider.languages.clone(),
                language_mode: provider.language_mode,
            });
        } else {
            for model in batch_models {
                let option_id = if provider.models.len() > 1 {
                    format!("{}::{}", provider.id, model.id)
                } else {
                    provider.id.clone()
                };
                available_models.push(ApiServerAvailableModel {
                    id: option_id,
                    name: model.name.clone(),
                    description: model.description.clone(),
                    engine: "online".to_string(),
                    provider_id: Some(provider.id.clone()),
                    provider_name: Some(provider_name.clone()),
                    brand: resolve_model_brand(&provider.id, &model.name),
                    languages: provider.languages.clone(),
                    language_mode: provider.language_mode,
                });
            }
        }
    }

    Ok(InfoResponse {
        platform: std::env::consts::OS.to_string(),
        gpu_available,
        gpu_backends,
        models: installed_models,
        vad_installed,
        punctuation_installed,
        online_asr_providers,
        available_models,
    })
}

static LAST_CACHE_SCAN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static CACHED_SPACE_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) async fn build_health_response(state: &ServerState) -> HealthResponse {
    let uptime = state.start_time.elapsed().as_secs();
    let last_scan = LAST_CACHE_SCAN.load(std::sync::atomic::Ordering::Relaxed);

    let cache_space_bytes = if last_scan > 0 && uptime.saturating_sub(last_scan) < 10 {
        CACHED_SPACE_BYTES.load(std::sync::atomic::Ordering::Relaxed)
    } else {
        let scanned = tokio::task::spawn_blocking({
            let temp_dir = state.temp_dir.clone();
            move || {
                walkdir::WalkDir::new(&temp_dir)
                    .into_iter()
                    .filter_map(|e| e.ok())
                    .filter_map(|e| e.metadata().ok())
                    .filter(|m| m.is_file())
                    .map(|m| m.len())
                    .sum()
            }
        })
        .await
        .unwrap_or(0);
        CACHED_SPACE_BYTES.store(scanned, std::sync::atomic::Ordering::Relaxed);
        LAST_CACHE_SCAN.store(uptime, std::sync::atomic::Ordering::Relaxed);
        scanned
    };
    let (active_jobs, pending_jobs) = state.job_manager.active_job_count().await;

    HealthResponse {
        status: "ok".to_string(),
        uptime,
        active_jobs,
        pending_jobs,
        cache_space_bytes,
    }
}
