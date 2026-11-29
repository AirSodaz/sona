use super::*;
use log::warn;
use sona_core::ports::event::EventEmitterPort;

use async_trait::async_trait;
use sona_core::domain::{BuiltinLlmProvider, LlmProvider};
use sona_core::llm::provider_protocol::{LlmModelSummary, StandardLlmResponse};
use sona_core::llm::requests::{LlmConfig, LlmModelsRequest};
use sona_core::llm::runtime::{LlmCompletionRequest, LlmStreamDelta};
use sona_core::llm::tasks::LlmProviderStrategy;
use sona_core::ports::llm::{
    LlmCompletionPort, LlmModelDiscoveryPort, LlmModelMetadataPort, LlmPortError, LlmPortErrorKind,
    LlmStreamingPort, LlmTaskDelayPort, LlmTextGeneratorPort, LlmTranslationPort,
    LlmTranslationRequest,
};
use sona_llama_cpp::LlamaCppLlmEngine;
use sona_online_llm::OnlineLlmAdapter;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Default)]
pub(crate) struct DesktopLlmAdapter {
    online: OnlineLlmAdapter,
    local: LlamaCppLlmEngine,
    models_dir: Option<PathBuf>,
    #[allow(dead_code)]
    cache_dir: Option<PathBuf>,
    local_model_pool: Option<std::sync::Arc<crate::integrations::models::LocalModelPool>>,
    translation_pool:
        Option<std::sync::Arc<crate::integrations::translation::TranslationModelPool>>,
    local_nmt_semaphore: Option<std::sync::Arc<tokio::sync::Semaphore>>,
    local_llm_semaphore: Option<std::sync::Arc<tokio::sync::Semaphore>>,
}

fn detect_source_language(texts: &[String]) -> &'static str {
    for text in texts {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        for ch in trimmed.chars() {
            if ('\u{3040}'..='\u{309F}').contains(&ch) || ('\u{30A0}'..='\u{30FF}').contains(&ch) {
                return "ja";
            }
        }
        for ch in trimmed.chars() {
            if ('\u{4E00}'..='\u{9FFF}').contains(&ch) {
                return "zh";
            }
        }
    }
    "en"
}

pub(crate) fn gpu_acceleration_provider(
    config: std::sync::Arc<crate::platform::app_config::AppConfigService>,
) -> std::sync::Arc<dyn Fn() -> Option<String> + Send + Sync> {
    std::sync::Arc::new(move || {
        config
            .get_setting("gpuAcceleration")
            .ok()
            .flatten()
            .and_then(|value| value.as_str().map(str::to_string))
    })
}

impl DesktopLlmAdapter {
    pub(crate) fn new(models_dir: Option<PathBuf>, cache_dir: Option<PathBuf>) -> Self {
        Self::with_pool(models_dir, cache_dir, None)
    }

    pub(crate) fn with_pool(
        models_dir: Option<PathBuf>,
        cache_dir: Option<PathBuf>,
        translation_pool: Option<
            std::sync::Arc<crate::integrations::translation::TranslationModelPool>,
        >,
    ) -> Self {
        Self::with_resources(models_dir, cache_dir, None, translation_pool, None, None)
    }

    pub(crate) fn with_services(
        models_dir: Option<PathBuf>,
        cache_dir: Option<PathBuf>,
        services: Option<&crate::services::DesktopServices>,
    ) -> Self {
        let mut adapter = Self::with_resources(
            models_dir,
            cache_dir,
            services.map(|s| std::sync::Arc::clone(&s.local_model_pool)),
            services.map(|s| std::sync::Arc::clone(&s.translation_pool)),
            services.map(|s| std::sync::Arc::clone(&s.local_nmt_semaphore)),
            services.map(|s| std::sync::Arc::clone(&s.local_llm_semaphore)),
        );
        if let Some(services) = services {
            adapter
                .local
                .set_gpu_acceleration_provider(Some(gpu_acceleration_provider(
                    services.config.clone(),
                )));
        }
        adapter
    }

    pub(crate) fn with_resources(
        models_dir: Option<PathBuf>,
        cache_dir: Option<PathBuf>,
        local_model_pool: Option<std::sync::Arc<crate::integrations::models::LocalModelPool>>,
        translation_pool: Option<
            std::sync::Arc<crate::integrations::translation::TranslationModelPool>,
        >,
        local_nmt_semaphore: Option<std::sync::Arc<tokio::sync::Semaphore>>,
        local_llm_semaphore: Option<std::sync::Arc<tokio::sync::Semaphore>>,
    ) -> Self {
        if let Some(dir) = &cache_dir {
            sona_online_llm::init_models_dev_cache_dir(dir.clone());
        }
        let local_provider = local_model_pool
            .as_ref()
            .map(|p| p.clone() as std::sync::Arc<dyn sona_llama_cpp::LlamaModelProvider>);
        Self {
            online: OnlineLlmAdapter,
            local: LlamaCppLlmEngine::with_models_dir_and_provider(
                models_dir.clone(),
                local_provider,
            ),
            models_dir,
            cache_dir,
            local_model_pool,
            translation_pool,
            local_nmt_semaphore,
            local_llm_semaphore,
        }
    }

    async fn acquire_semaphore(
        semaphore: Option<&std::sync::Arc<tokio::sync::Semaphore>>,
    ) -> Result<Option<tokio::sync::OwnedSemaphorePermit>, LlmPortError> {
        match semaphore {
            Some(sem) => std::sync::Arc::clone(sem)
                .acquire_owned()
                .await
                .map(Some)
                .map_err(|_| {
                    LlmPortError::new(
                        LlmPortErrorKind::Unavailable,
                        "Local execution semaphore closed",
                    )
                }),
            None => Ok(None),
        }
    }

    pub(crate) fn is_local_config(config: &LlmConfig) -> bool {
        matches!(
            config.provider,
            LlmProvider::Builtin(BuiltinLlmProvider::Local)
        ) || config.strategy == LlmProviderStrategy::Local
            || config.strategy == LlmProviderStrategy::LocalNmt
    }
}

#[async_trait]
impl LlmTextGeneratorPort for DesktopLlmAdapter {
    async fn generate_text(
        &self,
        request: sona_core::llm::requests::LlmGenerateRequest,
    ) -> Result<StandardLlmResponse, LlmPortError> {
        self.complete(request.into()).await
    }
}

#[async_trait]
impl LlmCompletionPort for DesktopLlmAdapter {
    async fn complete(
        &self,
        request: LlmCompletionRequest,
    ) -> Result<StandardLlmResponse, LlmPortError> {
        if Self::is_local_config(&request.config) {
            let _permit = Self::acquire_semaphore(self.local_llm_semaphore.as_ref()).await?;
            self.local.complete(request).await
        } else {
            self.online.complete(request).await
        }
    }
}

#[async_trait]
impl LlmStreamingPort for DesktopLlmAdapter {
    async fn stream_completion(
        &self,
        request: LlmCompletionRequest,
        emit_delta: &mut (dyn FnMut(LlmStreamDelta) -> Result<(), LlmPortError> + Send),
    ) -> Result<StandardLlmResponse, LlmPortError> {
        if Self::is_local_config(&request.config) {
            let _permit = Self::acquire_semaphore(self.local_llm_semaphore.as_ref()).await?;
            self.local.stream_completion(request, emit_delta).await
        } else {
            self.online.stream_completion(request, emit_delta).await
        }
    }
}

#[async_trait]
impl LlmModelMetadataPort for DesktopLlmAdapter {
    async fn describe_model(
        &self,
        config: &LlmConfig,
    ) -> Result<Option<LlmModelSummary>, LlmPortError> {
        if Self::is_local_config(config) {
            self.local.describe_model(config).await
        } else {
            self.online.describe_model(config).await
        }
    }
}

#[async_trait]
impl LlmModelDiscoveryPort for DesktopLlmAdapter {
    async fn list_models(
        &self,
        request: LlmModelsRequest,
    ) -> Result<Vec<LlmModelSummary>, LlmPortError> {
        let is_local = matches!(
            request.provider,
            LlmProvider::Builtin(BuiltinLlmProvider::Local)
        ) || matches!(request.strategy, Some(LlmProviderStrategy::Local));
        if is_local {
            self.local.list_models(request).await
        } else {
            self.online.list_models(request).await
        }
    }
}

#[async_trait]
impl LlmTaskDelayPort for DesktopLlmAdapter {
    async fn delay(&self, duration: Duration) {
        self.online.delay(duration).await;
    }
}

#[async_trait]
impl LlmTranslationPort for DesktopLlmAdapter {
    async fn translate_batch(
        &self,
        request: LlmTranslationRequest,
    ) -> Result<Vec<String>, LlmPortError> {
        if request.texts.is_empty() {
            return Ok(request.texts);
        }

        let is_nmt = request.config.strategy == LlmProviderStrategy::LocalNmt
            || (Self::is_local_config(&request.config)
                && (request.config.model.to_lowercase().contains("opus")
                    || request.config.model.to_lowercase() == "auto"
                    || request.config.model.is_empty()));

        if is_nmt {
            let (_model_src, model_tgt) = if let Some(stripped) =
                request.config.model.to_lowercase().strip_prefix("opus-mt-")
            {
                let parts: Vec<&str> = stripped.split('-').collect();
                if parts.len() == 2 {
                    (Some(parts[0].to_string()), Some(parts[1].to_string()))
                } else {
                    (None, None)
                }
            } else {
                (None, None)
            };

            let tgt_lang = if !request.target_language.trim().is_empty() {
                request.target_language.clone()
            } else if let Some(mt) = model_tgt {
                mt
            } else {
                request.target_language.clone()
            };
            let norm_tgt = crate::integrations::translation::normalize_language_code(&tgt_lang);

            let src_lang = if let Some(source_language) =
                request.source_language.as_deref().filter(|s| {
                    let trimmed = s.trim();
                    !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("auto")
                }) {
                source_language.to_string()
            } else {
                let detected = detect_source_language(&request.texts);
                let norm_detected =
                    crate::integrations::translation::normalize_language_code(detected);
                if norm_detected.eq_ignore_ascii_case(norm_tgt) {
                    return Ok(request.texts);
                }
                detected.to_string()
            };

            let norm_src = crate::integrations::translation::normalize_language_code(&src_lang);
            if norm_src.eq_ignore_ascii_case(norm_tgt) {
                return Ok(request.texts);
            }

            let _permit = Self::acquire_semaphore(self.local_nmt_semaphore.as_ref()).await?;
            let Some(models_dir) = &self.models_dir else {
                return Err(LlmPortError::new(
                    LlmPortErrorKind::Unavailable,
                    "Models directory not configured for local NMT",
                ));
            };
            let adapter: std::sync::Arc<dyn sona_core::ports::translation::TranslationEnginePort> =
                if let Some(pool) = &self.local_model_pool {
                    let lease = pool
                        .acquire_onnx_model(norm_src, norm_tgt, models_dir)
                        .map_err(|e| {
                            LlmPortError::new(
                                LlmPortErrorKind::Unavailable,
                                format!(
                                    "Failed to load local NMT model for {norm_src}->{norm_tgt}: {e}"
                                ),
                            )
                        })?;
                    std::sync::Arc::new(lease)
                } else {
                    let pool = self.translation_pool.clone().unwrap_or_else(|| {
                        std::sync::Arc::new(
                            crate::integrations::translation::TranslationModelPool::new(),
                        )
                    });
                    pool.get_or_load(norm_src, norm_tgt, models_dir)
                        .map_err(|e| {
                            LlmPortError::new(
                                LlmPortErrorKind::Unavailable,
                                format!(
                                    "Failed to load local NMT model for {norm_src}->{norm_tgt}: {e}"
                                ),
                            )
                        })?
                };

            let mut results = Vec::with_capacity(request.texts.len());
            for text in &request.texts {
                let translated =
                    adapter
                        .translate(text, norm_src, norm_tgt)
                        .await
                        .map_err(|e| {
                            LlmPortError::new(
                                LlmPortErrorKind::Unavailable,
                                format!("Local NMT translation failed: {e}"),
                            )
                        })?;
                results.push(translated);
            }
            Ok(results)
        } else if Self::is_local_config(&request.config) {
            let tgt_lang = request.target_language.trim();
            let norm_tgt = crate::integrations::translation::normalize_language_code(tgt_lang);
            let src_lang = request
                .source_language
                .as_deref()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("auto"))
                .unwrap_or_else(|| detect_source_language(&request.texts));
            let norm_src = crate::integrations::translation::normalize_language_code(src_lang);

            if norm_src.eq_ignore_ascii_case(norm_tgt) {
                return Ok(request.texts);
            }

            let _permit = Self::acquire_semaphore(self.local_llm_semaphore.as_ref()).await?;
            use sona_core::ports::translation::TranslationEnginePort;
            let adapter = sona_llama_cpp::translation::LlamaCppTranslationAdapter::new(
                std::sync::Arc::new(self.local.clone()),
                &request.config.model,
            );
            let mut results = Vec::with_capacity(request.texts.len());
            for text in &request.texts {
                let translated =
                    adapter
                        .translate(text, norm_src, norm_tgt)
                        .await
                        .map_err(|e| {
                            LlmPortError::new(
                                LlmPortErrorKind::Unavailable,
                                format!("Local LLM translation failed: {e}"),
                            )
                        })?;
                results.push(translated);
            }
            Ok(results)
        } else {
            self.online.translate_batch(request).await
        }
    }
}

pub(crate) fn emit_llm_usage_event(
    emitter: &dyn EventEmitterPort,
    config: &LlmConfig,
    category: LlmUsageCategory,
    occurred_at: String,
    usage: Option<TokenUsage>,
) {
    let payload = LlmUsageEventPayload {
        occurred_at,
        provider: config.provider.clone(),
        model: config.model.clone(),
        category,
        usage,
    };

    if let Ok(value) = serde_json::to_value(payload)
        && let Err(error) = emitter.emit(LLM_USAGE_RECORDED_EVENT, value)
    {
        warn!(
            "[LLM] failed to emit usage event: provider={:?} category={:?} error={}",
            config.provider, category, error
        );
    }
}
