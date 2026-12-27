use std::collections::HashMap;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use async_trait::async_trait;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use sona_core::llm::provider_protocol::{LlmModality, LlmModelSummary, StandardLlmResponse};
use sona_core::llm::requests::{LlmConfig, LlmModelsRequest};
use sona_core::llm::runtime::{LlmCompletionRequest, LlmStreamDelta};
use sona_core::llm::usage::TokenUsage;
use sona_core::ports::llm::{
    LlmCompletionPort, LlmModelDiscoveryPort, LlmModelMetadataPort, LlmPortError, LlmPortErrorKind,
    LlmStreamingPort,
};
use sona_core::runtime::model_memory::{
    LeaseCounter, LoadedModelGuard, ModelFamily, ModelMemoryEstimationHint, ModelMemoryRegistry,
    RegisteredModelSpec, llama_gpu_offload_ratio, path_size_mb,
};

use crate::batch::{
    LlamaGpuBackend, effective_llama_execution_provider_for_backend, get_llama_backend,
    load_llama_model, resolve_gpu_offload_target_with_probe,
};

pub const DEFAULT_LOCAL_LLM_MODEL: &str = "Qwen/Qwen3.5-4B";
pub const DEFAULT_LOCAL_LLM_FILENAME: &str = "Qwen3.5-4B-Q4_K_M.gguf";
pub const DEFAULT_LOCAL_LLM_MAX_CONTEXT_WINDOW: u32 = 262_144;
pub const DEFAULT_LOCAL_LLM_MAX_OUTPUT_TOKENS: usize = 4096;
const N_BATCH: usize = 512;
type ModelCacheKey = (PathBuf, LlamaGpuBackend, u32);
struct GuardedLlmModel {
    model: Arc<LlamaModel>,
    _memory_guard: LoadedModelGuard,
}
static LLM_MODEL_CACHE: LazyLock<Mutex<HashMap<ModelCacheKey, GuardedLlmModel>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn prune_idle_llm_models() {
    if let Ok(mut cache) = LLM_MODEL_CACHE.lock() {
        cache.retain(|_, entry| Arc::strong_count(&entry.model) > 1);
    }
}

pub fn clear_all_llm_models() {
    if let Ok(mut cache) = LLM_MODEL_CACHE.lock() {
        cache.clear();
    }
}

pub(crate) fn has_active_cuda_models() -> bool {
    LLM_MODEL_CACHE.lock().is_ok_and(|cache| {
        cache
            .keys()
            .any(|(_, gpu_backend, _)| *gpu_backend == LlamaGpuBackend::Cuda)
    })
}

/// A RAII handle to an active LLaMA model instance.
///
/// NOTE: This struct intentionally does NOT implement `Clone`.
/// The `_guard` field holds an opaque RAII lease (such as `ModelLease<LlamaModel>`)
/// that increments the active lease count on creation and decrements it on `Drop`.
/// Deriving or implementing `Clone` would duplicate the model reference without
/// incrementing the underlying pool's lease counter, which would lead to premature
/// model eviction or lease accounting bugs.
pub struct LlamaModelHandle {
    model: Arc<LlamaModel>,
    _guard: Option<Arc<dyn std::any::Any + Send + Sync>>,
}

impl std::ops::Deref for LlamaModelHandle {
    type Target = LlamaModel;
    fn deref(&self) -> &Self::Target {
        &self.model
    }
}

impl LlamaModelHandle {
    pub fn new(
        model: Arc<LlamaModel>,
        guard: Option<Arc<dyn std::any::Any + Send + Sync>>,
    ) -> Self {
        Self {
            model,
            _guard: guard,
        }
    }

    pub fn from_model(model: Arc<LlamaModel>) -> Self {
        Self {
            model,
            _guard: None,
        }
    }

    pub fn model_arc(&self) -> Arc<LlamaModel> {
        Arc::clone(&self.model)
    }
}

#[async_trait]
pub trait LlamaModelProvider: Send + Sync {
    async fn acquire_model(
        &self,
        backend: &'static LlamaBackend,
        model_path: &Path,
        gpu_backend: LlamaGpuBackend,
        n_gpu_layers: u32,
    ) -> Result<LlamaModelHandle, LlmPortError>;
}

pub type GpuAccelerationProvider = Arc<dyn Fn() -> Option<String> + Send + Sync>;

#[derive(Clone, Default)]
pub struct LlamaCppLlmEngine {
    models_dir: Option<PathBuf>,
    model_provider: Option<Arc<dyn LlamaModelProvider>>,
    gpu_acceleration_provider: Option<GpuAccelerationProvider>,
}

impl std::fmt::Debug for LlamaCppLlmEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LlamaCppLlmEngine")
            .field("models_dir", &self.models_dir)
            .field("has_custom_provider", &self.model_provider.is_some())
            .field(
                "has_gpu_acceleration_provider",
                &self.gpu_acceleration_provider.is_some(),
            )
            .finish()
    }
}

impl LlamaCppLlmEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_models_dir(models_dir: Option<PathBuf>) -> Self {
        Self {
            models_dir,
            model_provider: None,
            gpu_acceleration_provider: None,
        }
    }

    pub fn with_models_dir_and_provider(
        models_dir: Option<PathBuf>,
        model_provider: Option<Arc<dyn LlamaModelProvider>>,
    ) -> Self {
        Self {
            models_dir,
            model_provider,
            gpu_acceleration_provider: None,
        }
    }

    pub fn with_gpu_acceleration_provider(
        mut self,
        provider: Option<GpuAccelerationProvider>,
    ) -> Self {
        self.gpu_acceleration_provider = provider;
        self
    }

    pub fn with_gpu_acceleration(self, value: impl Into<String>) -> Self {
        let value = value.into();
        self.with_gpu_acceleration_provider(Some(Arc::new(move || Some(value.clone()))))
    }

    pub fn set_models_dir(&mut self, models_dir: Option<PathBuf>) {
        self.models_dir = models_dir;
    }

    pub fn set_model_provider(&mut self, model_provider: Option<Arc<dyn LlamaModelProvider>>) {
        self.model_provider = model_provider;
    }

    pub fn set_gpu_acceleration_provider(&mut self, provider: Option<GpuAccelerationProvider>) {
        self.gpu_acceleration_provider = provider;
    }

    pub fn models_dir(&self) -> Option<&Path> {
        self.models_dir.as_deref()
    }

    fn resolve_gpu_target_with_provider(
        provider: Option<&GpuAccelerationProvider>,
    ) -> Result<(LlamaGpuBackend, u32), LlmPortError> {
        let configured = provider.and_then(|f| f());
        let (gpu_backend, n_gpu_layers, gpu_active) =
            resolve_gpu_offload_target_with_probe(configured.as_deref(), true)
                .map_err(|error| LlmPortError::new(LlmPortErrorKind::InvalidRequest, error))?;
        log::info!(
            "[LocalLLM] GPU offload resolution configured={:?} resolved_backend={} n_gpu_layers={} gpu_active={}",
            configured,
            gpu_backend.as_str(),
            n_gpu_layers,
            gpu_active
        );
        Ok((gpu_backend, n_gpu_layers))
    }

    #[cfg(test)]
    fn resolve_n_gpu_layers(&self) -> Result<u32, LlmPortError> {
        Self::resolve_gpu_target_with_provider(self.gpu_acceleration_provider.as_ref())
            .map(|(_, layers)| layers)
    }

    async fn acquire_model_with_layers(
        &self,
        backend: &'static LlamaBackend,
        model_path: &Path,
        gpu_backend: LlamaGpuBackend,
        n_gpu_layers: u32,
    ) -> Result<LlamaModelHandle, LlmPortError> {
        if let Some(provider) = &self.model_provider {
            provider
                .acquire_model(backend, model_path, gpu_backend, n_gpu_layers)
                .await
        } else {
            let path = model_path.to_path_buf();
            let model = tokio::task::spawn_blocking(move || {
                load_cached_model(backend, &path, gpu_backend, n_gpu_layers)
            })
            .await
            .map_err(|error| {
                LlmPortError::new(
                    LlmPortErrorKind::Unavailable,
                    format!("Failed to load llama.cpp model: {error}"),
                )
            })??;
            Ok(LlamaModelHandle::from_model(model))
        }
    }

    async fn acquire_model_for_path(
        &self,
        model_path: &Path,
    ) -> Result<(&'static LlamaBackend, LlamaModelHandle, u32), LlmPortError> {
        let gpu_provider = self.gpu_acceleration_provider.clone();
        let (backend, gpu_backend, n_gpu_layers) = tokio::task::spawn_blocking(move || {
            let (gpu_backend, n_gpu_layers) =
                Self::resolve_gpu_target_with_provider(gpu_provider.as_ref())?;
            let backend = get_llama_backend().map_err(|error| {
                LlmPortError::new(
                    LlmPortErrorKind::Unavailable,
                    format!("Failed to initialize llama.cpp backend: {error}"),
                )
            })?;
            Ok::<_, LlmPortError>((backend, gpu_backend, n_gpu_layers))
        })
        .await
        .map_err(|error| {
            LlmPortError::new(
                LlmPortErrorKind::Unavailable,
                format!("Failed to initialize llama.cpp runtime: {error}"),
            )
        })??;

        match self
            .acquire_model_with_layers(backend, model_path, gpu_backend, n_gpu_layers)
            .await
        {
            Ok(handle) => Ok((backend, handle, n_gpu_layers)),
            Err(error) if n_gpu_layers > 0 => {
                log::warn!(
                    "[LocalLLM] GPU model load failed (backend={}, n_gpu_layers={n_gpu_layers}); retrying on CPU: {error}",
                    gpu_backend.as_str()
                );
                let handle = self
                    .acquire_model_with_layers(backend, model_path, LlamaGpuBackend::Cpu, 0)
                    .await?;
                Ok((backend, handle, 0))
            }
            Err(error) => Err(error),
        }
    }

    /// Acquires a handle to the requested LLaMA model from the provider or cache.
    pub async fn acquire_model_handle(
        &self,
        model_name_or_path: &str,
    ) -> Result<LlamaModelHandle, LlmPortError> {
        let model_path = self.resolve_model_path(model_name_or_path, None)?;
        let (_, handle, _) = self.acquire_model_for_path(&model_path).await?;
        Ok(handle)
    }

    /// Resolves the candidate GGUF model path from configuration, models directory, and defaults.
    pub fn resolve_model_path(
        &self,
        model_name_or_path: &str,
        api_host: Option<&str>,
    ) -> Result<PathBuf, LlmPortError> {
        let trimmed_name = model_name_or_path.trim();
        let target_model = if trimmed_name.is_empty() {
            DEFAULT_LOCAL_LLM_MODEL
        } else {
            trimmed_name
        };

        // 1. Check if model name itself is an existing file
        let direct_path = Path::new(target_model);
        if direct_path.is_file() {
            return Ok(direct_path.to_path_buf());
        }

        // 2. Check if api_host is configured and is an existing file or directory
        let api_host_clean = api_host
            .map(str::trim)
            .filter(|h| !h.is_empty() && !h.starts_with("http://") && !h.starts_with("https://"));

        if let Some(host) = api_host_clean {
            let host_path = Path::new(host);
            if host_path.is_file() {
                return Ok(host_path.to_path_buf());
            }
            if host_path.is_dir()
                && let Some(found) = find_model_in_dir(host_path, target_model)
            {
                return Ok(found);
            }
        }

        // 3. Check models_dir
        if let Some(dir) = &self.models_dir
            && dir.is_dir()
            && let Some(found) = find_model_in_dir(dir, target_model)
        {
            return Ok(found);
        }

        // Model not found - build a descriptive error message with search paths
        let mut searched_locations = Vec::new();
        if let Some(host) = api_host_clean {
            searched_locations.push(format!("API Host path: '{host}'"));
        }
        if let Some(dir) = &self.models_dir {
            searched_locations.push(format!("Models directory: '{}'", dir.display()));
        }
        if searched_locations.is_empty() {
            searched_locations.push(format!("Working directory: '{}'", direct_path.display()));
        }

        let dir_display = self
            .models_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "models".to_string());
        let matched_preset = sona_core::llm::local_models::find_local_llm_model(target_model);
        let expected_filename = matched_preset
            .map(|p| p.filename.as_str())
            .unwrap_or(DEFAULT_LOCAL_LLM_FILENAME);
        let download_hint = matched_preset
            .and_then(|p| p.download.as_ref())
            .map(|d| format!("Model download: {}", d.url))
            .unwrap_or_else(|| {
                "Model download: https://huggingface.co/unsloth/Qwen3.5-4B-GGUF or https://hf-mirror.com/unsloth/Qwen3.5-4B-GGUF".to_string()
            });

        Err(LlmPortError::new(
            LlmPortErrorKind::Unavailable,
            format!(
                "Local model '{target_model}' not found.\n\
                 Searched in:\n  - {}\n\
                 Please place the model file '{expected_filename}' in '{dir_display}', \
                 or specify the full GGUF file path in the 'Model Path' field of Local provider settings.\n\
                 {download_hint}",
                searched_locations.join("\n  - ")
            ),
        ))
    }

    /// Lists local models found in the models directory and custom path.
    pub fn scan_local_models(&self, api_host: Option<&str>) -> Vec<LlmModelSummary> {
        let mut models = Vec::new();
        let mut seen_names = std::collections::HashSet::new();

        let api_host_clean = api_host
            .map(str::trim)
            .filter(|h| !h.is_empty() && !h.starts_with("http://") && !h.starts_with("https://"));

        // Helper to add a GGUF file
        let mut add_model_entry = |file_path: &Path| {
            if let Some(file_name) = file_path.file_name().and_then(|s| s.to_str()) {
                if sona_core::llm::local_models::is_non_llm_model_file(file_name) {
                    return;
                }
                if let Some(preset) = sona_core::llm::local_models::find_local_llm_model(file_name)
                {
                    if seen_names.insert(preset.model.clone()) {
                        models.push(preset.to_model_summary());
                    }
                    return;
                }
            }
            if let Some(stem) = file_path.file_stem().and_then(|s| s.to_str()) {
                if sona_core::llm::local_models::is_non_llm_model_file(stem) {
                    return;
                }
                if let Some(preset) = sona_core::llm::local_models::find_local_llm_model(stem) {
                    if seen_names.insert(preset.model.clone()) {
                        models.push(preset.to_model_summary());
                    }
                    return;
                }
                let name = stem.to_string();
                if seen_names.insert(name.clone()) {
                    let mut summary = LlmModelSummary {
                        model: name.clone(),
                        context_window: Some(262_144),
                        max_output_tokens: Some(4096),
                        input_modalities: vec![LlmModality::Text],
                        output_modalities: vec![LlmModality::Text],
                        ..Default::default()
                    };
                    let caps = sona_core::llm::capabilities::LlmModelCapabilities::resolve(
                        sona_core::llm::tasks::LlmProviderStrategy::Local,
                        &name,
                        "",
                        Some(&summary),
                    );
                    summary.supports_reasoning = Some(caps.reasoning);
                    summary.reasoning_mode = Some(caps.reasoning_mode);
                    summary.supported_thinking_levels = caps.supported_thinking_levels;
                    summary.supports_temperature = Some(caps.supports_temperature);
                    summary.token_limit_key = Some(caps.token_limit_key.as_str().to_string());
                    models.push(summary);
                }
            }
        };

        // 1. Scan api_host if directory
        if let Some(host) = api_host_clean {
            let host_path = Path::new(host);
            if host_path.is_file() && is_gguf_file(host_path) {
                add_model_entry(host_path);
            } else if host_path.is_dir() {
                scan_dir_for_gguf(host_path, 2, &mut add_model_entry);
            }
        }

        // 2. Scan models_dir
        if let Some(dir) = &self.models_dir
            && dir.is_dir()
        {
            scan_dir_for_gguf(dir, 3, &mut add_model_entry);
        }

        // 3. For presets from sona_core::llm::local_models, only add if actually installed!
        for preset in sona_core::llm::local_models::local_llm_models() {
            let is_installed = if let Some(dir) = &self.models_dir
                && dir.is_dir()
            {
                preset.is_installed_in_dir(dir) || find_model_in_dir(dir, &preset.model).is_some()
            } else {
                false
            } || if let Some(host) = api_host_clean {
                let host_path = Path::new(host);
                if host_path.is_file() {
                    host_path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| {
                            s.eq_ignore_ascii_case(&preset.id)
                                || s.eq_ignore_ascii_case(&preset.filename)
                        })
                } else if host_path.is_dir() {
                    preset.is_installed_in_dir(host_path)
                        || find_model_in_dir(host_path, &preset.model).is_some()
                } else {
                    false
                }
            } else {
                false
            };

            if is_installed && seen_names.insert(preset.model.clone()) {
                models.push(preset.to_model_summary());
            }
        }

        models
    }
}

fn is_gguf_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("gguf"))
}

fn scan_dir_for_gguf<F>(dir: &Path, max_depth: usize, callback: &mut F)
where
    F: FnMut(&Path),
{
    if max_depth == 0 {
        return;
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && is_gguf_file(&path) {
            callback(&path);
        } else if path.is_dir() {
            scan_dir_for_gguf(&path, max_depth - 1, callback);
        }
    }
}

fn find_model_in_dir(dir: &Path, target: &str) -> Option<PathBuf> {
    // 1. Check if target or its bare name matches any preset from local_models registry
    let bare_name = target.split('/').next_back().unwrap_or(target);
    let matched_preset = sona_core::llm::local_models::find_local_llm_model(target)
        .or_else(|| sona_core::llm::local_models::find_local_llm_model(bare_name));

    if let Some(preset) = matched_preset {
        let preset_candidates = [
            dir.join(&preset.filename),
            dir.join(&preset.id).join(&preset.filename),
            dir.join(format!("{}.gguf", preset.id)),
            dir.join(format!("{}-gguf", preset.id))
                .join(&preset.filename),
        ];
        for c in preset_candidates {
            if c.is_file() {
                return Some(c);
            }
        }
    }

    // 2. Exact file or with .gguf extension
    let candidate = dir.join(target);
    if candidate.is_file() {
        return Some(candidate);
    }
    let with_ext = dir.join(format!("{target}.gguf"));
    if with_ext.is_file() {
        return Some(with_ext);
    }

    let candidate_bare = dir.join(bare_name);
    if candidate_bare.is_file() {
        return Some(candidate_bare);
    }
    let candidate_bare_ext = dir.join(format!("{bare_name}.gguf"));
    if candidate_bare_ext.is_file() {
        return Some(candidate_bare_ext);
    }

    // 3. Check known standard files for Qwen3.5-4B fallback
    let is_qwen3_5_4b = target.eq_ignore_ascii_case("Qwen/Qwen3.5-4B")
        || target.eq_ignore_ascii_case("qwen3.5-4b")
        || target.eq_ignore_ascii_case("Qwen3.5-4B")
        || target.to_ascii_lowercase().contains("qwen3.5-4b");

    if is_qwen3_5_4b {
        let standard_candidates = [
            dir.join(DEFAULT_LOCAL_LLM_FILENAME),
            dir.join("Qwen3.5-4B.gguf"),
            dir.join("qwen3.5-4b").join(DEFAULT_LOCAL_LLM_FILENAME),
            dir.join("qwen3.5-4b").join("Qwen3.5-4B.gguf"),
            dir.join("qwen3.5-4b-gguf").join(DEFAULT_LOCAL_LLM_FILENAME),
            dir.join("qwen3.5-4b-gguf").join("Qwen3.5-4B.gguf"),
        ];
        for c in standard_candidates {
            if c.is_file() {
                return Some(c);
            }
        }
    }

    let is_qwen3_1_7b = target.eq_ignore_ascii_case("Qwen/Qwen3-1.7B-Instruct")
        || target.eq_ignore_ascii_case("Qwen/Qwen3-1.7B")
        || target.eq_ignore_ascii_case("qwen3-1.7b-instruct")
        || target.eq_ignore_ascii_case("qwen3-1.7b")
        || target.eq_ignore_ascii_case("Qwen3-1.7B-Instruct")
        || target.eq_ignore_ascii_case("Qwen3-1.7B")
        || target.to_ascii_lowercase().contains("qwen3-1.7b");

    if is_qwen3_1_7b {
        let candidates = [
            dir.join("Qwen3-1.7B-Q4_K_M.gguf"),
            dir.join("Qwen3-1.7B-Instruct-Q4_K_M.gguf"),
            dir.join("Qwen3-1.7B-Instruct.gguf"),
            dir.join("Qwen3-1.7B.gguf"),
            dir.join("qwen3-1.7b").join("Qwen3-1.7B-Q4_K_M.gguf"),
            dir.join("qwen3-1.7b")
                .join("Qwen3-1.7B-Instruct-Q4_K_M.gguf"),
            dir.join("qwen3-1.7b").join("Qwen3-1.7B-Instruct.gguf"),
            dir.join("qwen3-1.7b").join("Qwen3-1.7B.gguf"),
            dir.join("qwen3-1.7b-gguf").join("Qwen3-1.7B-Q4_K_M.gguf"),
            dir.join("qwen3-1.7b-gguf")
                .join("Qwen3-1.7B-Instruct-Q4_K_M.gguf"),
            dir.join("qwen3-1.7b-gguf").join("Qwen3-1.7B.gguf"),
        ];
        for c in candidates {
            if c.is_file() {
                return Some(c);
            }
        }
    }

    let target_lower = target.to_ascii_lowercase();
    let is_legacy_hy_mt1_5_1_8b = target_lower.contains("hy-mt1.5-1.8b");
    let is_legacy_hy_mt2_7b = target_lower.contains("hy-mt2-7b");

    if is_legacy_hy_mt1_5_1_8b || is_legacy_hy_mt2_7b {
        let legacy_candidates = if is_legacy_hy_mt1_5_1_8b {
            [
                dir.join("HY-MT1.5-1.8B-Q4_K_M.gguf"),
                dir.join("HY-MT1.5-1.8B.gguf"),
                dir.join("hy-mt1.5-1.8b").join("HY-MT1.5-1.8B-Q4_K_M.gguf"),
                dir.join("hy-mt1.5-1.8b").join("HY-MT1.5-1.8B.gguf"),
            ]
        } else {
            [
                dir.join("Hy-MT2-7B-Q4_K_M.gguf"),
                dir.join("Hy-MT2-7B.gguf"),
                dir.join("hy-mt2-7b").join("Hy-MT2-7B-Q4_K_M.gguf"),
                dir.join("hy-mt2-7b").join("Hy-MT2-7B.gguf"),
            ]
        };
        for c in legacy_candidates {
            if c.is_file() {
                return Some(c);
            }
        }
    }

    // 4. Subdirectory matching bare name or preset id
    let mut subdirs = vec![dir.join(bare_name.to_lowercase())];
    if let Some(preset) = matched_preset {
        subdirs.push(dir.join(preset.id.to_lowercase()));
    }
    for subdir in subdirs {
        if subdir.is_dir()
            && let Ok(entries) = std::fs::read_dir(&subdir)
        {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() && is_gguf_file(&p) {
                    return Some(p);
                }
            }
        }
    }

    // 5. Search top-level files matching target, bare name, or preset metadata
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && is_gguf_file(&p) {
                if let Some(file_name) = p.file_name().and_then(|s| s.to_str())
                    && let Some(preset) = matched_preset
                    && file_name.eq_ignore_ascii_case(&preset.filename)
                {
                    return Some(p);
                }
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    if let Some(preset) = matched_preset
                        && (stem.eq_ignore_ascii_case(&preset.id)
                            || stem.to_ascii_lowercase().contains(&preset.id))
                    {
                        return Some(p);
                    }
                    if stem.eq_ignore_ascii_case(bare_name)
                        || (is_qwen3_5_4b && stem.to_ascii_lowercase().contains("qwen3.5-4b"))
                        || (is_qwen3_1_7b && stem.to_ascii_lowercase().contains("qwen3-1.7b"))
                        || (is_legacy_hy_mt1_5_1_8b
                            && stem.to_ascii_lowercase().contains("hy-mt1.5-1.8b"))
                        || (is_legacy_hy_mt2_7b && stem.to_ascii_lowercase().contains("hy-mt2-7b"))
                    {
                        return Some(p);
                    }
                }
            }
        }
    }

    None
}

fn load_cached_model(
    backend: &'static LlamaBackend,
    model_path: &Path,
    gpu_backend: LlamaGpuBackend,
    n_gpu_layers: u32,
) -> Result<Arc<LlamaModel>, LlmPortError> {
    let canonical = model_path.canonicalize().map_err(|error| {
        LlmPortError::new(
            LlmPortErrorKind::Unavailable,
            format!(
                "Failed to canonicalize local model path '{}': {error}",
                model_path.display()
            ),
        )
    })?;
    let _cuda_load_guard =
        (gpu_backend == LlamaGpuBackend::Cuda).then(crate::batch::begin_cuda_model_load);
    let cache_key = (canonical, gpu_backend, n_gpu_layers);
    let model_entry_id = format!(
        "llama_llm:{}:{}:{}",
        cache_key.0.display(),
        cache_key.1.as_str(),
        cache_key.2
    );
    let mut cache = LLM_MODEL_CACHE.lock().map_err(|_| {
        LlmPortError::new(
            LlmPortErrorKind::Unavailable,
            "llama.cpp local model cache lock poisoned",
        )
    })?;

    if let Some(entry) = cache.get(&cache_key) {
        ModelMemoryRegistry::global().touch_model(&model_entry_id);
        return Ok(Arc::clone(&entry.model));
    }

    // Evict unused models
    cache.retain(|k, entry| k == &cache_key || Arc::strong_count(&entry.model) > 1);

    let registry = ModelMemoryRegistry::global();
    let window = registry.begin_load_window();
    let model = load_llama_model(backend, &cache_key.0, gpu_backend, n_gpu_layers)
        .map_err(|error| LlmPortError::new(LlmPortErrorKind::Unavailable, error.to_string()))?;
    let file_size_mb = path_size_mb(&cache_key.0);
    let gpu_offload_ratio = llama_gpu_offload_ratio(n_gpu_layers, model.n_layer());
    let exec_provider = effective_llama_execution_provider_for_backend(n_gpu_layers, gpu_backend);
    log::info!(
        "[llama-cpp] loaded LLM model path={} requested_n_gpu_layers={} effective_provider={} gpu_offload_ratio={:.2}",
        cache_key.0.display(),
        n_gpu_layers,
        exec_provider,
        gpu_offload_ratio
    );
    let measured = registry.finish_load_window(
        window,
        &ModelMemoryEstimationHint {
            execution_provider: exec_provider.to_string(),
            uses_mmap: true,
            file_size_mb,
            kv_cache_estimate_mb: Some(256.0),
            gpu_offload_ratio: Some(gpu_offload_ratio),
        },
    );
    let guard = registry.register_model(RegisteredModelSpec {
        id: model_entry_id,
        family: ModelFamily::LocalLlm,
        display_name: cache_key
            .0
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Local LLM")
            .to_string(),
        model_path: cache_key.0.to_string_lossy().into_owned(),
        execution_provider: exec_provider.to_string(),
        uses_mmap: true,
        file_size_mb,
        ram_delta_mb: measured.ram_delta_mb,
        vram_delta_mb: measured.vram_delta_mb,
        estimated_ram_mb: measured.estimated_ram_mb,
        estimated_vram_mb: measured.estimated_vram_mb,
        attribution_confidence: measured.attribution_confidence,
        active_leases: None,
        lease_counter: Some(LeaseCounter::from_arc_refs(&model)),
        default_leases: 0,
    });

    cache.insert(
        cache_key,
        GuardedLlmModel {
            model: Arc::clone(&model),
            _memory_guard: guard,
        },
    );
    Ok(model)
}

pub(crate) fn prepare_chat_messages(
    system_prompt: Option<&str>,
    input: &str,
    model_name: &str,
    reasoning_enabled: bool,
    thinking_level: &sona_core::llm::runtime::ThinkingLevel,
) -> (Option<String>, String) {
    use sona_core::llm::runtime::ThinkingLevel;

    let lower_name = model_name.to_lowercase();
    let is_qwen = lower_name.contains("qwen")
        && !sona_core::llm::local_models::is_non_llm_model_file(model_name);
    if !reasoning_enabled {
        let no_think_instruction = "Answer directly and concisely. Do not output any thinking process, internal monologue, or <think> tags.";
        let sys = match system_prompt {
            Some(s) if !s.trim().is_empty() => {
                format!("{s}\n\n[Instruction: {no_think_instruction}]")
            }
            _ => format!("[Instruction: {no_think_instruction}]"),
        };
        let user = if is_qwen {
            format!("/no_think\n{input}")
        } else {
            input.to_string()
        };
        (Some(sys), user)
    } else {
        let dynamic_instruction = match thinking_level {
            ThinkingLevel::Minimal => {
                "Thinking effort: minimal. Keep your internal thought process extremely brief and concise before answering."
                    .to_string()
            }
            ThinkingLevel::Low => {
                "Thinking effort: low. Keep your internal thought process concise and focus on key steps."
                    .to_string()
            }
            ThinkingLevel::Medium | ThinkingLevel::Auto => {
                "Thinking effort: medium. Think step by step before answering."
                    .to_string()
            }
            ThinkingLevel::High => {
                "Thinking effort: high. Think thoroughly, exploring key considerations and details carefully before answering."
                    .to_string()
            }
            ThinkingLevel::Xhigh | ThinkingLevel::Max => {
                "Thinking effort: maximum. Think deeply, rigorously, and exhaustively, evaluating all possibilities and verifying reasoning before answering."
                    .to_string()
            }
            ThinkingLevel::Budget(budget) => {
                format!("Thinking budget: approximately {budget} tokens. Plan and bound your internal thinking process within this token budget before answering.")
            }
            ThinkingLevel::None => String::new(),
        };

        let sys = if !dynamic_instruction.is_empty() {
            match system_prompt {
                Some(s) if !s.trim().is_empty() => {
                    format!("{s}\n\n[Reasoning Guidance: {dynamic_instruction}]")
                }
                _ => format!("[Reasoning Guidance: {dynamic_instruction}]"),
            }
        } else {
            system_prompt.unwrap_or_default().to_string()
        };

        let user = if is_qwen {
            format!("/think\n{input}")
        } else {
            input.to_string()
        };
        (
            if sys.trim().is_empty() {
                None
            } else {
                Some(sys)
            },
            user,
        )
    }
}

pub(crate) fn resolve_generation_token_limit(
    requested_tokens: Option<u64>,
    reasoning_enabled: bool,
    thinking_level: &sona_core::llm::runtime::ThinkingLevel,
) -> usize {
    use sona_core::llm::runtime::ThinkingLevel;

    let content_tokens =
        requested_tokens.unwrap_or(DEFAULT_LOCAL_LLM_MAX_OUTPUT_TOKENS as u64) as usize;

    if reasoning_enabled {
        let thinking_budget = match thinking_level {
            ThinkingLevel::Minimal => 1024,
            ThinkingLevel::Low => 2048,
            ThinkingLevel::Medium | ThinkingLevel::Auto => 4096,
            ThinkingLevel::High => 8192,
            ThinkingLevel::Xhigh | ThinkingLevel::Max => 16384,
            ThinkingLevel::Budget(budget) => *budget as usize,
            ThinkingLevel::None => 0,
        };
        content_tokens.saturating_add(thinking_budget)
    } else {
        content_tokens
    }
}

pub(crate) fn format_chatml_prompt(system_prompt: Option<&str>, user_input: &str) -> String {
    let mut prompt = String::new();
    if let Some(sys) = system_prompt.filter(|s| !s.trim().is_empty()) {
        prompt.push_str("<|im_start|>system\n");
        prompt.push_str(sys);
        if !sys.ends_with('\n') {
            prompt.push('\n');
        }
        prompt.push_str("<|im_end|>\n");
    }
    prompt.push_str("<|im_start|>user\n");
    prompt.push_str(user_input);
    if !user_input.ends_with('\n') {
        prompt.push('\n');
    }
    prompt.push_str("<|im_end|>\n<|im_start|>assistant\n");
    prompt
}

fn format_prompt(
    model: &LlamaModel,
    system_prompt: Option<&str>,
    input: &str,
    model_name: &str,
    reasoning_enabled: bool,
    thinking_level: &sona_core::llm::runtime::ThinkingLevel,
) -> Result<String, LlmPortError> {
    let (effective_sys, effective_input) = prepare_chat_messages(
        system_prompt,
        input,
        model_name,
        reasoning_enabled,
        thinking_level,
    );

    if let Ok(template) = model.chat_template(None) {
        let mut chat_messages = Vec::new();
        if let Some(sys) = &effective_sys
            && let Ok(msg) = LlamaChatMessage::new("system".to_string(), sys.to_string())
        {
            chat_messages.push(msg);
        }
        if let Ok(msg) = LlamaChatMessage::new("user".to_string(), effective_input.clone()) {
            chat_messages.push(msg);
        }

        if !chat_messages.is_empty()
            && let Ok(prompt) = model.apply_chat_template(&template, &chat_messages, true)
        {
            return Ok(prompt);
        }
    }

    // Fallback: ChatML format
    Ok(format_chatml_prompt(
        effective_sys.as_deref(),
        &effective_input,
    ))
}

struct GenerationContext {
    model: LlamaModelHandle,
    prompt_tokens: Vec<llama_cpp_2::token::LlamaToken>,
    max_output_tokens: usize,
    temperature: f32,
    reasoning_enabled: bool,
    delta_sender: Option<tokio::sync::mpsc::UnboundedSender<String>>,
}

struct LlmGenerationFailure {
    error: LlmPortError,
    pre_generation: bool,
}

fn run_llama_generation(
    backend: &'static LlamaBackend,
    gen_ctx: GenerationContext,
) -> Result<StandardLlmResponse, LlmGenerationFailure> {
    let model = gen_ctx.model;
    let prompt_tokens = gen_ctx.prompt_tokens;
    let max_output_tokens = gen_ctx.max_output_tokens;
    let temperature = gen_ctx.temperature;
    let delta_sender = gen_ctx.delta_sender;

    let n_ctx_train = model.n_ctx_train();
    let max_ctx = if n_ctx_train > 0 {
        n_ctx_train.clamp(2048, DEFAULT_LOCAL_LLM_MAX_CONTEXT_WINDOW)
    } else {
        DEFAULT_LOCAL_LLM_MAX_CONTEXT_WINDOW
    };
    let prompt_len = prompt_tokens.len() as u32;
    let needed = prompt_len.saturating_add(max_output_tokens as u32);
    let min_ctx = prompt_len.saturating_add(1).max(2048).min(max_ctx);
    let resolved_ctx = needed.clamp(min_ctx, max_ctx);
    let context_size = NonZeroU32::new(resolved_ctx).unwrap_or(NonZeroU32::new(4096).unwrap());

    let num_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(8) as i32;

    let context_params = LlamaContextParams::default()
        .with_n_ctx(Some(context_size))
        .with_n_batch(N_BATCH as u32)
        .with_n_threads(num_threads)
        .with_n_threads_batch(num_threads);

    let registry = crate::runtime::registry_read();
    let mut context = model
        .new_context(backend, context_params)
        .map_err(|error| LlmGenerationFailure {
            error: LlmPortError::new(
                LlmPortErrorKind::Unavailable,
                format!("Failed to create llama.cpp context: {error}"),
            ),
            pre_generation: true,
        })?;
    drop(registry);

    // Ingest prompt tokens in batches
    let mut batch = LlamaBatch::new(N_BATCH, 1);
    let mut current_pos = 0;

    for chunk in prompt_tokens.chunks(N_BATCH) {
        batch.clear();
        for (offset, &token) in chunk.iter().enumerate() {
            let pos = (current_pos + offset) as i32;
            let is_last = (current_pos + offset) == prompt_tokens.len() - 1;
            batch
                .add(token, pos, &[0], is_last)
                .map_err(|error| LlmGenerationFailure {
                    error: LlmPortError::new(
                        LlmPortErrorKind::Unavailable,
                        format!("Failed to add token to batch: {error}"),
                    ),
                    pre_generation: true,
                })?;
        }
        context
            .decode(&mut batch)
            .map_err(|error| LlmGenerationFailure {
                error: LlmPortError::new(
                    LlmPortErrorKind::Unavailable,
                    format!("llama.cpp prompt evaluation failed: {error}"),
                ),
                pre_generation: true,
            })?;
        current_pos += chunk.len();
    }

    // Sampler setup
    let mut sampler = if temperature <= 0.01 {
        LlamaSampler::greedy()
    } else {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u32)
            .unwrap_or(12345);
        LlamaSampler::chain_simple([LlamaSampler::temp(temperature), LlamaSampler::dist(seed)])
    };

    let mut decoder = encoding_rs::UTF_8.new_decoder();
    let mut piece_bytes = Vec::new();
    let mut piece = String::new();
    let mut generated_text = String::new();
    let mut generated_tokens = 0usize;

    let available = context.n_ctx().saturating_sub(current_pos as u32) as usize;
    let generation_limit = max_output_tokens.min(available);
    let mut stopped_by_eog = false;
    for _ in 0..generation_limit {
        let token = sampler.sample(&context, -1);
        if model.vocab().is_eog(token) {
            stopped_by_eog = true;
            break;
        }
        sampler.accept(token);
        piece_bytes.clear();
        model
            .vocab()
            .token_to_piece_into(token, &mut piece_bytes, false, None);
        crate::decode_piece_into(&mut decoder, &piece_bytes, &mut piece);

        generated_text.push_str(&piece);
        if let Some(tx) = &delta_sender
            && tx.send(std::mem::take(&mut piece)).is_err()
        {
            // Stream receiver has disconnected or cancelled
            stopped_by_eog = true;
            break;
        }
        generated_tokens += 1;

        batch.clear();
        batch
            .add(token, current_pos as i32, &[0], true)
            .map_err(|error| LlmGenerationFailure {
                error: LlmPortError::new(
                    LlmPortErrorKind::Unavailable,
                    format!("Failed to add generated token to batch: {error}"),
                ),
                pre_generation: false,
            })?;
        context
            .decode(&mut batch)
            .map_err(|error| LlmGenerationFailure {
                error: LlmPortError::new(
                    LlmPortErrorKind::Unavailable,
                    format!("llama.cpp token generation step failed: {error}"),
                ),
                pre_generation: false,
            })?;
        current_pos += 1;
    }

    if !stopped_by_eog {
        log::warn!(
            "[llama.cpp LLM] generation truncated: reached limit of {generation_limit} tokens (available context remaining: {available}), prompt tokens: {}",
            prompt_tokens.len()
        );
    }

    let (mut text, thought) =
        sona_core::llm::provider_protocol::strip_and_extract_inline_thoughts(&generated_text);

    if text.trim().is_empty() && !generated_text.trim().is_empty() {
        if !stopped_by_eog {
            log::warn!(
                "[llama.cpp LLM] generation stopped while inside unclosed thought block; recovering partial output"
            );
        }
        if !gen_ctx.reasoning_enabled {
            text = generated_text.trim().to_string();
        }
    }
    let reasoning_tokens = if let Some(th) = &thought {
        model.vocab().tokenize(th.as_bytes(), false, true).len() as u64
    } else {
        0
    };

    Ok(StandardLlmResponse {
        text,
        thought: if gen_ctx.reasoning_enabled {
            thought
        } else {
            None
        },
        usage: Some(TokenUsage {
            prompt_tokens: prompt_tokens.len() as u64,
            completion_tokens: generated_tokens as u64,
            total_tokens: (prompt_tokens.len() + generated_tokens) as u64,
            reasoning_tokens,
            ..Default::default()
        }),
    })
}

impl LlamaCppLlmEngine {
    pub(crate) async fn execute_completion_internal(
        &self,
        request: LlmCompletionRequest,
        delta_sender: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    ) -> Result<StandardLlmResponse, LlmPortError> {
        let model_path = self.resolve_model_path(
            &request.config.model,
            Some(request.config.base_url.as_str()),
        )?;

        let (backend, model, actual_n_gpu_layers) =
            self.acquire_model_for_path(&model_path).await?;
        let reasoning_enabled = request.effective_reasoning_enabled();
        let thinking_level = request.effective_thinking_level();
        let prompt = format_prompt(
            &model,
            request.system_prompt.as_deref(),
            &request.input,
            &request.config.model,
            reasoning_enabled,
            &thinking_level,
        )?;

        let prompt_tokens = model.vocab().tokenize(prompt.as_bytes(), false, true);

        if prompt_tokens.is_empty() {
            return Err(LlmPortError::new(
                LlmPortErrorKind::InvalidRequest,
                "Prompt resulted in empty token sequence",
            ));
        }
        let n_ctx_train = model.n_ctx_train() as usize;
        let max_supported_tokens = if n_ctx_train > 0 {
            n_ctx_train.min(DEFAULT_LOCAL_LLM_MAX_CONTEXT_WINDOW as usize)
        } else {
            DEFAULT_LOCAL_LLM_MAX_CONTEXT_WINDOW as usize
        };
        if prompt_tokens.len() >= max_supported_tokens {
            return Err(LlmPortError::new(
                LlmPortErrorKind::InvalidRequest,
                format!(
                    "Prompt token length ({}) exceeds maximum local context size ({})",
                    prompt_tokens.len(),
                    max_supported_tokens
                ),
            ));
        }

        let max_output_tokens = resolve_generation_token_limit(
            request.options.max_output_tokens,
            reasoning_enabled,
            &thinking_level,
        );
        let temperature = request.effective_temperature().unwrap_or(0.7);
        let fallback_prompt_tokens = (actual_n_gpu_layers > 0).then(|| prompt_tokens.clone());
        let fallback_delta_sender = (actual_n_gpu_layers > 0)
            .then(|| delta_sender.clone())
            .flatten();

        let gen_ctx = GenerationContext {
            model,
            prompt_tokens,
            max_output_tokens,
            temperature,
            reasoning_enabled,
            delta_sender,
        };

        let first_attempt =
            tokio::task::spawn_blocking(move || run_llama_generation(backend, gen_ctx))
                .await
                .map_err(|error| {
                    LlmPortError::new(
                        LlmPortErrorKind::Unavailable,
                        format!("Local LLM generation task failed: {error}"),
                    )
                })?;

        match first_attempt {
            Ok(response) => Ok(response),
            Err(LlmGenerationFailure {
                error,
                pre_generation,
            }) if actual_n_gpu_layers > 0
                && (pre_generation || fallback_delta_sender.is_none()) =>
            {
                log::warn!(
                    "[LocalLLM] GPU inference failed (n_gpu_layers={actual_n_gpu_layers}, pre_generation={pre_generation}); retrying on CPU: {error}"
                );
                let cpu_model = self
                    .acquire_model_with_layers(backend, &model_path, LlamaGpuBackend::Cpu, 0)
                    .await?;
                let cpu_ctx = GenerationContext {
                    model: cpu_model,
                    prompt_tokens: fallback_prompt_tokens.unwrap_or_default(),
                    max_output_tokens,
                    temperature,
                    reasoning_enabled,
                    delta_sender: fallback_delta_sender,
                };
                tokio::task::spawn_blocking(move || run_llama_generation(backend, cpu_ctx))
                    .await
                    .map_err(|join_error| {
                        LlmPortError::new(
                            LlmPortErrorKind::Unavailable,
                            format!("Local LLM generation task failed: {join_error}"),
                        )
                    })?
                    .map_err(|failure| failure.error)
            }
            Err(failure) => Err(failure.error),
        }
    }
}

#[async_trait]
impl LlmCompletionPort for LlamaCppLlmEngine {
    async fn complete(
        &self,
        request: LlmCompletionRequest,
    ) -> Result<StandardLlmResponse, LlmPortError> {
        self.execute_completion_internal(request, None).await
    }
}

#[async_trait]
impl LlmStreamingPort for LlamaCppLlmEngine {
    async fn stream_completion(
        &self,
        request: LlmCompletionRequest,
        emit_delta: &mut (dyn FnMut(LlmStreamDelta) -> Result<(), LlmPortError> + Send),
    ) -> Result<StandardLlmResponse, LlmPortError> {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();

        let engine = self.clone();
        let completion_handle =
            tokio::spawn(
                async move { engine.execute_completion_internal(request, Some(tx)).await },
            );
        let mut dual = sona_core::llm::streaming_protocol::DualStreamAccumulator::new(emit_delta);
        let mut demuxer = sona_core::llm::demuxer::ThoughtStreamDemuxer::new();

        while let Some(delta) = rx.recv().await {
            for chunk in demuxer.process(&delta) {
                match chunk.kind {
                    sona_core::llm::runtime::LlmStreamDeltaKind::Thought => {
                        dual.push_thought(&chunk.text)?;
                    }
                    sona_core::llm::runtime::LlmStreamDeltaKind::Content => {
                        dual.push_content(&chunk.text)?;
                    }
                }
            }
        }

        for chunk in demuxer.flush() {
            match chunk.kind {
                sona_core::llm::runtime::LlmStreamDeltaKind::Thought => {
                    dual.push_thought(&chunk.text)?;
                }
                sona_core::llm::runtime::LlmStreamDeltaKind::Content => {
                    dual.push_content(&chunk.text)?;
                }
            }
        }

        let mut response = completion_handle.await.map_err(|error| {
            LlmPortError::new(
                LlmPortErrorKind::Unavailable,
                format!("Streaming background task join error: {error}"),
            )
        })??;

        if !dual.content_text().is_empty() {
            response.text = dual.content_text().to_string();
        }
        if !dual.thought_text().is_empty() {
            response.thought = Some(dual.thought_text().to_string());
        }

        Ok(response)
    }
}

#[async_trait]
impl LlmModelMetadataPort for LlamaCppLlmEngine {
    async fn describe_model(
        &self,
        config: &LlmConfig,
    ) -> Result<Option<LlmModelSummary>, LlmPortError> {
        let model_name = config.model.trim();
        let target = if model_name.is_empty() {
            DEFAULT_LOCAL_LLM_MODEL
        } else {
            model_name
        };
        let mut summary =
            if let Some(preset) = sona_core::llm::local_models::find_local_llm_model(target) {
                preset.to_model_summary()
            } else {
                LlmModelSummary {
                    model: target.to_string(),
                    context_window: Some(131_072),
                    max_output_tokens: Some(4096),
                    input_modalities: vec![LlmModality::Text],
                    output_modalities: vec![LlmModality::Text],
                    ..Default::default()
                }
            };

        let caps = sona_core::llm::capabilities::LlmModelCapabilities::resolve(
            config.strategy,
            &config.model,
            &config.base_url,
            Some(&summary),
        );
        summary.supports_reasoning = Some(caps.reasoning);
        summary.reasoning_mode = Some(caps.reasoning_mode);
        summary.supported_thinking_levels = caps.supported_thinking_levels;
        summary.supports_temperature = Some(caps.supports_temperature);
        summary.token_limit_key = Some(caps.token_limit_key.as_str().to_string());

        Ok(Some(summary))
    }
}
#[async_trait]
impl LlmModelDiscoveryPort for LlamaCppLlmEngine {
    async fn list_models(
        &self,
        request: LlmModelsRequest,
    ) -> Result<Vec<LlmModelSummary>, LlmPortError> {
        let api_host = if request.base_url.is_empty() {
            None
        } else {
            Some(request.base_url.as_str())
        };
        Ok(self.scan_local_models(api_host))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_model_fallback_error_message() {
        let engine = LlamaCppLlmEngine::new();
        let err = engine
            .resolve_model_path("non_existent_model.gguf", None)
            .unwrap_err();
        assert!(err.message.contains("Local model"));
        assert!(err.message.contains(DEFAULT_LOCAL_LLM_FILENAME));
    }

    #[test]
    fn scans_local_models_empty_when_not_downloaded() {
        let engine = LlamaCppLlmEngine::new();
        let list = engine.scan_local_models(None);
        assert!(
            list.is_empty(),
            "Un-downloaded models must not appear in scan_local_models"
        );
    }

    #[test]
    fn scans_local_models_includes_installed_preset_and_excludes_asr() {
        let temp_dir =
            std::env::temp_dir().join(format!("models_scan_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();

        // Installed LLM preset file
        let qwen_file = temp_dir.join(DEFAULT_LOCAL_LLM_FILENAME);
        std::fs::write(&qwen_file, b"dummy").unwrap();

        // ASR GGUF file and mmproj file
        let asr_file = temp_dir.join("Qwen3-ASR-0.6B-Q8_0.gguf");
        std::fs::write(&asr_file, b"dummy-asr").unwrap();
        let mmproj_file = temp_dir.join("mmproj-Qwen3-ASR-0.6B-Q8_0.gguf");
        std::fs::write(&mmproj_file, b"dummy-mmproj").unwrap();

        let engine = LlamaCppLlmEngine::with_models_dir(Some(temp_dir.clone()));
        let list = engine.scan_local_models(None);

        // Should include installed Qwen LLM
        assert!(list.iter().any(|m| m.model == DEFAULT_LOCAL_LLM_MODEL));
        // Should NOT include uninstalled gemma
        assert!(!list.iter().any(|m| m.model == "google/gemma-4-e2b"));
        // Should NOT include ASR or mmproj models
        assert!(
            !list
                .iter()
                .any(|m| m.model.contains("ASR") || m.model.contains("asr"))
        );
        assert!(!list.iter().any(|m| m.model.contains("mmproj")));

        let _ = std::fs::remove_dir_all(temp_dir);
    }
    fn test_config(model: &str) -> LlmConfig {
        LlmConfig {
            provider: sona_core::domain::LlmProvider::Builtin(
                sona_core::domain::BuiltinLlmProvider::Local,
            ),
            strategy: sona_core::llm::tasks::LlmProviderStrategy::Local,
            base_url: String::new(),
            api_key: String::new(),
            model: model.to_string(),
            api_path: None,
            api_version: None,
            app_id: None,
            api_region: None,
            temperature: None,
            reasoning_enabled: None,
            reasoning_level: None,
            timeout_seconds: None,
        }
    }

    #[tokio::test]
    async fn describe_model_returns_correct_metadata_for_presets() {
        let engine = LlamaCppLlmEngine::new();
        let qwen_summary = engine
            .describe_model(&test_config("Qwen/Qwen3.5-4B"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(qwen_summary.context_window, Some(262_144));
        assert_eq!(qwen_summary.supports_reasoning, Some(true));
        assert!(matches!(
            qwen_summary.reasoning_mode,
            Some(sona_core::llm::runtime::ReasoningMode::Effort { .. })
        ));
        assert_eq!(qwen_summary.supported_thinking_levels.len(), 6);

        let gemma_summary = engine
            .describe_model(&test_config("google/gemma-4-e2b"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(gemma_summary.context_window, Some(131_072));
        assert_eq!(gemma_summary.supports_reasoning, Some(true));

        let qwen3_summary = engine
            .describe_model(&test_config("Qwen/Qwen3-1.7B"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(qwen3_summary.context_window, Some(32_768));
        assert_eq!(qwen3_summary.supports_reasoning, Some(true));
    }
    #[test]
    fn resolves_gemma_4_e2b_preset_in_models_dir() {
        let temp_dir = std::env::temp_dir().join(format!("models_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let gemma_file = temp_dir.join("gemma-4-E2B-it-Q4_K_M.gguf");
        std::fs::write(&gemma_file, b"dummy").unwrap();

        let engine = LlamaCppLlmEngine::with_models_dir(Some(temp_dir.clone()));

        // Resolving by canonical model ID
        let resolved_by_model = engine
            .resolve_model_path("google/gemma-4-e2b", None)
            .expect("should resolve gemma by model name");
        assert_eq!(resolved_by_model, gemma_file);

        // Resolving by preset id
        let resolved_by_id = engine
            .resolve_model_path("gemma-4-e2b", None)
            .expect("should resolve gemma by preset id");
        assert_eq!(resolved_by_id, gemma_file);

        let _ = std::fs::remove_dir_all(temp_dir);
    }

    #[test]
    fn resolves_qwen3_1_7b_preset_in_models_dir() {
        let temp_dir = std::env::temp_dir().join(format!("models_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let qwen_file = temp_dir.join("Qwen3-1.7B-Q4_K_M.gguf");
        std::fs::write(&qwen_file, b"dummy").unwrap();

        let engine = LlamaCppLlmEngine::with_models_dir(Some(temp_dir.clone()));

        // Resolving by canonical model ID
        let resolved_by_model = engine
            .resolve_model_path("Qwen/Qwen3-1.7B", None)
            .expect("should resolve qwen3-1.7b by model name");
        assert_eq!(resolved_by_model, qwen_file);

        let resolved_by_instruct = engine
            .resolve_model_path("Qwen/Qwen3-1.7B-Instruct", None)
            .expect("should resolve qwen3-1.7b by instruct alias");
        assert_eq!(resolved_by_instruct, qwen_file);

        // Resolving by preset id
        let resolved_by_id = engine
            .resolve_model_path("qwen3-1.7b", None)
            .expect("should resolve qwen3-1.7b by preset id");
        assert_eq!(resolved_by_id, qwen_file);

        let _ = std::fs::remove_dir_all(temp_dir);
    }
    #[test]
    fn resolves_existing_file_directly() {
        let temp_path =
            std::env::temp_dir().join(format!("test_model_{}.gguf", uuid::Uuid::new_v4()));
        std::fs::write(&temp_path, b"test").unwrap();
        let engine = LlamaCppLlmEngine::new();
        let resolved = engine
            .resolve_model_path(temp_path.to_str().unwrap(), None)
            .unwrap();
        assert_eq!(resolved, temp_path);
        let _ = std::fs::remove_file(temp_path);
    }

    #[test]
    fn prepares_chat_messages_for_qwen_with_reasoning_disabled() {
        use sona_core::llm::runtime::ThinkingLevel;

        let (sys, user) = prepare_chat_messages(
            Some("You are a helpful assistant."),
            "Explain quantum computing",
            "Qwen/Qwen3.5-4B",
            false,
            &ThinkingLevel::None,
        );
        assert!(user.starts_with("/no_think\n"));
        assert!(user.contains("Explain quantum computing"));
        let sys_str = sys.unwrap();
        assert!(sys_str.contains("You are a helpful assistant."));
        assert!(sys_str.contains("Answer directly and concisely"));
    }

    #[test]
    fn prepares_chat_messages_for_qwen_with_reasoning_enabled_and_high_effort() {
        use sona_core::llm::runtime::ThinkingLevel;

        let (sys, user) = prepare_chat_messages(
            None,
            "Solve this math problem",
            "Qwen/Qwen3.5-4B",
            true,
            &ThinkingLevel::High,
        );
        assert!(user.starts_with("/think\n"));
        assert!(user.contains("Solve this math problem"));
        let sys_str = sys.unwrap();
        assert!(sys_str.contains("Thinking effort: high"));
    }

    #[test]
    fn prepares_chat_messages_with_budget() {
        use sona_core::llm::runtime::ThinkingLevel;

        let (sys, _user) = prepare_chat_messages(
            None,
            "Write an essay",
            "google/gemma-4-e2b",
            true,
            &ThinkingLevel::Budget(2048),
        );
        let sys_str = sys.unwrap();
        assert!(sys_str.contains("2048 tokens"));
    }

    #[test]
    fn format_chatml_prompt_constructs_valid_chatml() {
        let prompt = format_chatml_prompt(Some("You are a helper."), "Hello world");
        assert!(prompt.contains("<|im_start|>system\nYou are a helper.\n<|im_end|>"));
        assert!(prompt.contains("<|im_start|>user\nHello world\n<|im_end|>"));
        assert!(prompt.ends_with("<|im_start|>assistant\n"));
    }

    #[test]
    fn resolves_generation_token_limit_without_reasoning() {
        use sona_core::llm::runtime::ThinkingLevel;

        // Default content tokens when None is provided
        assert_eq!(
            resolve_generation_token_limit(None, false, &ThinkingLevel::None),
            DEFAULT_LOCAL_LLM_MAX_OUTPUT_TOKENS
        );

        // Explicit custom content tokens
        assert_eq!(
            resolve_generation_token_limit(Some(1024), false, &ThinkingLevel::None),
            1024
        );
    }

    #[test]
    fn resolves_generation_token_limit_with_reasoning_levels() {
        use sona_core::llm::runtime::ThinkingLevel;

        // Medium (default): 4096 content + 4096 thinking = 8192
        assert_eq!(
            resolve_generation_token_limit(None, true, &ThinkingLevel::Medium),
            8192
        );
        assert_eq!(
            resolve_generation_token_limit(None, true, &ThinkingLevel::Auto),
            8192
        );

        // Minimal: 4096 + 1024 = 5120
        assert_eq!(
            resolve_generation_token_limit(None, true, &ThinkingLevel::Minimal),
            5120
        );

        // Low: 4096 + 2048 = 6144
        assert_eq!(
            resolve_generation_token_limit(None, true, &ThinkingLevel::Low),
            6144
        );

        // High: 4096 + 8192 = 12288
        assert_eq!(
            resolve_generation_token_limit(None, true, &ThinkingLevel::High),
            12288
        );

        // Xhigh / Max: 4096 + 16384 = 20480
        assert_eq!(
            resolve_generation_token_limit(None, true, &ThinkingLevel::Xhigh),
            20480
        );
        assert_eq!(
            resolve_generation_token_limit(None, true, &ThinkingLevel::Max),
            20480
        );

        // Custom budget: 2000 content + 3000 thinking = 5000
        assert_eq!(
            resolve_generation_token_limit(Some(2000), true, &ThinkingLevel::Budget(3000)),
            5000
        );
    }

    #[test]
    fn prepares_chat_messages_excludes_asr_model_from_qwen_think_injection() {
        use sona_core::llm::runtime::ThinkingLevel;

        let (_, user) = prepare_chat_messages(
            None,
            "audio transcription text",
            "Qwen3-ASR-0.6B-Q8_0.gguf",
            true,
            &ThinkingLevel::High,
        );
        // Must NOT prepend /think for ASR model
        assert_eq!(user, "audio transcription text");
        assert!(!user.starts_with("/think"));
    }

    #[test]
    fn local_llm_constants_have_expected_bounds() {
        assert_eq!(DEFAULT_LOCAL_LLM_MAX_CONTEXT_WINDOW, 262_144);
        assert_eq!(DEFAULT_LOCAL_LLM_MAX_OUTPUT_TOKENS, 4096);
    }

    #[test]
    fn llm_engine_respects_gpu_acceleration_setting() {
        let cpu_engine = LlamaCppLlmEngine::new().with_gpu_acceleration("cpu");
        assert_eq!(cpu_engine.resolve_n_gpu_layers().unwrap(), 0);

        let caps = crate::batch::gpu_backend_capabilities();
        let expected_vulkan = if caps.vulkan { u32::MAX } else { 0 };
        let vulkan_engine = LlamaCppLlmEngine::new().with_gpu_acceleration("vulkan");
        assert_eq!(
            vulkan_engine.resolve_n_gpu_layers().unwrap(),
            expected_vulkan
        );

        let expected_cuda = if caps.cuda { u32::MAX } else { 0 };
        let cuda_engine = LlamaCppLlmEngine::new().with_gpu_acceleration("cuda");
        assert_eq!(cuda_engine.resolve_n_gpu_layers().unwrap(), expected_cuda);

        let expected_auto = if crate::batch::gpu_backend_available() {
            u32::MAX
        } else {
            0
        };
        let auto_engine = LlamaCppLlmEngine::new();
        assert_eq!(auto_engine.resolve_n_gpu_layers().unwrap(), expected_auto);

        // Legacy directml normalizes to auto through core::runtime::gpu
        let directml_engine = LlamaCppLlmEngine::new().with_gpu_acceleration("directml");
        assert_eq!(
            directml_engine.resolve_n_gpu_layers().unwrap(),
            expected_auto
        );

        let invalid_engine = LlamaCppLlmEngine::new().with_gpu_acceleration("invalid_accel");
        let err = invalid_engine.resolve_n_gpu_layers().unwrap_err();
        assert_eq!(err.kind, LlmPortErrorKind::InvalidRequest);
    }

    #[test]
    fn find_model_in_dir_resolves_legacy_hy_mt_presets() {
        let dir = std::env::temp_dir().join(format!("sona_legacy_hymt_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let legacy_1_8b = dir.join("HY-MT1.5-1.8B-Q4_K_M.gguf");
        std::fs::write(&legacy_1_8b, b"stub").unwrap();
        assert_eq!(
            find_model_in_dir(&dir, "hy-mt1.5-1.8b"),
            Some(legacy_1_8b.clone())
        );
        assert_eq!(
            find_model_in_dir(&dir, "tencent/HY-MT1.5-1.8B"),
            Some(legacy_1_8b)
        );

        let sub_7b_dir = dir.join("hy-mt2-7b");
        std::fs::create_dir_all(&sub_7b_dir).unwrap();
        let legacy_7b = sub_7b_dir.join("Hy-MT2-7B-Q4_K_M.gguf");
        std::fs::write(&legacy_7b, b"stub").unwrap();
        assert_eq!(
            find_model_in_dir(&dir, "hy-mt2-7b"),
            Some(legacy_7b.clone())
        );
        assert_eq!(
            find_model_in_dir(&dir, "tencent/Hy-MT2-7B"),
            Some(legacy_7b)
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
