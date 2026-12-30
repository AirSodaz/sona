use super::*;
use async_trait::async_trait;
use serde::Serialize;
use sona_application::llm::{
    LlmRuntimeService, LlmTaskEvent, LlmTaskObserver, LlmTaskObserverError, LlmTaskService,
};
use sona_core::llm::runtime::LlmStreamDelta;
use sona_core::ports::event::EventEmitterPort;
use sona_core::ports::llm::{
    LlmCompletionPort, LlmModelMetadataPort, LlmPortError, LlmStreamingPort, LlmTaskDelayPort,
    LlmTranslationPort, LlmTranslationRequest,
};
use sona_sqlite::Database;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager};

#[derive(Clone)]
struct CommandEventEmitter {
    emitter: Arc<dyn EventEmitterPort>,
}

impl CommandEventEmitter {
    fn new(emitter: Arc<dyn EventEmitterPort>) -> Self {
        Self { emitter }
    }

    fn emit<T>(&self, event: &str, payload: T) -> Result<(), String>
    where
        T: Serialize + Clone,
    {
        let value = serde_json::to_value(payload).map_err(|error| error.to_string())?;
        self.emitter
            .emit(event, value)
            .map_err(|error| error.to_string())
    }

    fn emit_progress(&self, payload: LlmTaskProgressPayload) -> Result<(), String> {
        self.emit(LLM_TASK_PROGRESS_EVENT, payload)
    }

    fn emit_chunk<T>(&self, payload: LlmTaskChunkPayload<T>) -> Result<(), String>
    where
        T: Serialize + Clone,
    {
        self.emit(LLM_TASK_CHUNK_EVENT, payload)
    }

    fn emit_text(&self, payload: LlmTaskTextPayload) -> Result<(), String> {
        self.emit(LLM_TASK_TEXT_EVENT, payload)
    }
}

fn normalize_project_id(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

#[derive(Clone)]
struct UsageRecorder {
    emitter: Arc<dyn EventEmitterPort>,
    database: Option<Arc<Database>>,
    config: LlmConfig,
    category: LlmUsageCategory,
    project_id: Option<String>,
}

impl UsageRecorder {
    fn new(
        emitter: Arc<dyn EventEmitterPort>,
        database: Option<Arc<Database>>,
        config: LlmConfig,
        category: LlmUsageCategory,
        project_id: Option<String>,
    ) -> Self {
        Self {
            emitter,
            database,
            config,
            category,
            project_id: normalize_project_id(project_id.as_deref()),
        }
    }

    fn record(&self, response: &StandardLlmResponse) {
        self.record_usage(response.usage.clone());
    }

    fn record_usage(&self, usage: Option<TokenUsage>) {
        let occurred_at = crate::platform::time::utc_now_rfc3339();
        if let Some(db) = &self.database
            && let Err(error) = crate::platform::llm_usage::record_usage(
                db.as_ref(),
                &UsageRecord {
                    occurred_at: occurred_at.clone(),
                    provider: self.config.provider.as_str(),
                    category: self.category,
                    usage: usage.clone(),
                    project_id: self.project_id.clone(),
                },
            )
        {
            log::warn!(
                "[LLM] failed to persist usage: provider={:?} category={:?} error={}",
                self.config.provider,
                self.category,
                error
            );
        }

        emit_llm_usage_event(
            self.emitter.as_ref(),
            &self.config,
            self.category,
            occurred_at,
            usage,
        );
    }
}

#[derive(Clone)]
struct DesktopTaskRuntime {
    inner: DesktopLlmAdapter,
    usage: UsageRecorder,
}

impl DesktopTaskRuntime {
    fn new(
        services: &crate::services::DesktopServices,
        config: LlmConfig,
        category: LlmUsageCategory,
        project_id: Option<String>,
    ) -> Self {
        let models_dir = Some(services.active_models_dir());
        let cache_dir = Some(services.active_data_dir().join("cache"));
        let db = services.sqlite.current_database().ok();
        Self {
            inner: DesktopLlmAdapter::with_services(models_dir, cache_dir, Some(services)),
            usage: UsageRecorder::new(services.emitter.clone(), db, config, category, project_id),
        }
    }
}

#[async_trait]
impl LlmCompletionPort for DesktopTaskRuntime {
    async fn complete(
        &self,
        request: LlmCompletionRequest,
    ) -> Result<StandardLlmResponse, LlmPortError> {
        let response = self.inner.complete(request).await?;
        self.usage.record(&response);
        Ok(response)
    }
}

#[async_trait]
impl LlmModelMetadataPort for DesktopTaskRuntime {
    async fn describe_model(
        &self,
        config: &LlmConfig,
    ) -> Result<Option<LlmModelSummary>, LlmPortError> {
        self.inner.describe_model(config).await
    }
}

#[async_trait]
impl LlmStreamingPort for DesktopTaskRuntime {
    async fn stream_completion(
        &self,
        request: LlmCompletionRequest,
        emit_delta: &mut (dyn FnMut(LlmStreamDelta) -> Result<(), LlmPortError> + Send),
    ) -> Result<StandardLlmResponse, LlmPortError> {
        let response = self.inner.stream_completion(request, emit_delta).await?;
        self.usage.record(&response);
        Ok(response)
    }
}

#[async_trait]
impl LlmTaskDelayPort for DesktopTaskRuntime {
    async fn delay(&self, duration: Duration) {
        self.inner.delay(duration).await;
    }
}

#[async_trait]
impl LlmTranslationPort for DesktopTaskRuntime {
    async fn translate_batch(
        &self,
        request: LlmTranslationRequest,
    ) -> Result<Vec<String>, LlmPortError> {
        let translations = self.inner.translate_batch(request).await?;
        self.usage.record_usage(None);
        Ok(translations)
    }
}

type PolishChunkCallback<'a> = Box<dyn FnMut(&[PolishedSegment]) -> Result<(), String> + Send + 'a>;
type TranslateChunkCallback<'a> =
    Box<dyn FnMut(&[TranslatedSegment]) -> Result<(), String> + Send + 'a>;

struct CommandTaskObserver<'a> {
    events: CommandEventEmitter,
    polish_chunk: Option<Mutex<PolishChunkCallback<'a>>>,
    translate_chunk: Option<Mutex<TranslateChunkCallback<'a>>>,
}

impl<'a> CommandTaskObserver<'a> {
    fn polish<F>(emitter: Arc<dyn EventEmitterPort>, on_chunk: F) -> Self
    where
        F: FnMut(&[PolishedSegment]) -> Result<(), String> + Send + 'a,
    {
        Self {
            events: CommandEventEmitter::new(emitter),
            polish_chunk: Some(Mutex::new(Box::new(on_chunk))),
            translate_chunk: None,
        }
    }

    fn translate<F>(emitter: Arc<dyn EventEmitterPort>, on_chunk: F) -> Self
    where
        F: FnMut(&[TranslatedSegment]) -> Result<(), String> + Send + 'a,
    {
        Self {
            events: CommandEventEmitter::new(emitter),
            polish_chunk: None,
            translate_chunk: Some(Mutex::new(Box::new(on_chunk))),
        }
    }

    fn summary(emitter: Arc<dyn EventEmitterPort>) -> Self {
        Self {
            events: CommandEventEmitter::new(emitter),
            polish_chunk: None,
            translate_chunk: None,
        }
    }
}

impl LlmTaskObserver for CommandTaskObserver<'_> {
    fn on_event(&self, event: LlmTaskEvent) -> Result<(), LlmTaskObserverError> {
        let result = (|| -> Result<(), String> {
            match event {
                LlmTaskEvent::Progress(payload) => self.events.emit_progress(payload),
                LlmTaskEvent::PolishChunk(payload) => {
                    if let Some(callback) = &self.polish_chunk {
                        let mut callback = callback.lock().map_err(|error| error.to_string())?;
                        callback(&payload.items)?;
                    }
                    self.events.emit_chunk(payload)
                }
                LlmTaskEvent::TranslateChunk(payload) => {
                    if let Some(callback) = &self.translate_chunk {
                        let mut callback = callback.lock().map_err(|error| error.to_string())?;
                        callback(&payload.items)?;
                    }
                    self.events.emit_chunk(payload)
                }
                LlmTaskEvent::Text(payload) => self.events.emit_text(payload),
                LlmTaskEvent::SummaryChunk(_) | LlmTaskEvent::Completed(_) => Ok(()),
            }
        })();
        result.map_err(|reason| LlmTaskObserverError { reason })
    }
}

pub(super) async fn complete_llm_with_port<P>(
    request: LlmCompletionRequest,
    port: P,
) -> Result<LlmCompletionResponse, String>
where
    P: Clone + LlmCompletionPort + LlmModelMetadataPort,
{
    LlmRuntimeService::new(&port, port.clone())
        .complete(request)
        .await
        .map_err(|error| error.to_string())
}

pub(crate) async fn complete_llm_command(
    services: &crate::services::DesktopServices,
    request: LlmCompletionRequest,
) -> Result<LlmCompletionResponse, String> {
    complete_llm_command_with_project(services, request, None).await
}

pub(crate) async fn complete_llm_command_with_project(
    services: &crate::services::DesktopServices,
    request: LlmCompletionRequest,
    project_id: Option<String>,
) -> Result<LlmCompletionResponse, String> {
    let category = request.source.unwrap_or(LlmGenerateSource::Generic).into();
    let db = services.sqlite.current_database().ok();
    let usage = UsageRecorder::new(
        services.emitter.clone(),
        db,
        request.config.clone(),
        category,
        project_id,
    );
    let models_dir = Some(services.active_models_dir());
    let cache_dir = Some(services.active_data_dir().join("cache"));
    let adapter = DesktopLlmAdapter::with_services(models_dir, cache_dir, Some(services));
    let response = complete_llm_with_port(request, adapter).await?;
    usage.record_usage(response.usage.clone());
    Ok(response)
}

pub(crate) async fn generate_llm_text_command(
    services: &crate::services::DesktopServices,
    request: LlmGenerateRequest,
) -> Result<String, String> {
    let project_id = request.project_id.clone();
    Ok(
        complete_llm_command_with_project(services, request.into(), project_id)
            .await?
            .text,
    )
}

pub(crate) async fn polish_transcript_segments_command(
    services: &crate::services::DesktopServices,
    request: PolishSegmentsRequest,
) -> Result<Vec<PolishedSegment>, String> {
    polish_transcript_segments_with_observer(services, request, None, |_| Ok(())).await
}

pub(super) async fn polish_transcript_segments_with_observer<F>(
    services: &crate::services::DesktopServices,
    request: PolishSegmentsRequest,
    project_id: Option<String>,
    on_chunk_items: F,
) -> Result<Vec<PolishedSegment>, String>
where
    F: FnMut(&[PolishedSegment]) -> Result<(), String> + Send,
{
    let runtime = DesktopTaskRuntime::new(
        services,
        request.config.clone(),
        LlmUsageCategory::Polish,
        project_id,
    );
    let observer = CommandTaskObserver::polish(services.emitter.clone(), on_chunk_items);
    LlmTaskService::new(runtime)
        .polish(request, &observer)
        .await
        .map_err(|error| error.to_string())
}

pub(crate) async fn translate_transcript_segments_command(
    services: &crate::services::DesktopServices,
    request: TranslateSegmentsRequest,
) -> Result<Vec<TranslatedSegment>, String> {
    translate_transcript_segments_with_observer(services, request, None, |_| Ok(())).await
}

pub(super) async fn translate_transcript_segments_with_observer<F>(
    services: &crate::services::DesktopServices,
    request: TranslateSegmentsRequest,
    project_id: Option<String>,
    on_chunk_items: F,
) -> Result<Vec<TranslatedSegment>, String>
where
    F: FnMut(&[TranslatedSegment]) -> Result<(), String> + Send,
{
    let runtime = DesktopTaskRuntime::new(
        services,
        request.config.clone(),
        LlmUsageCategory::Translation,
        project_id,
    );
    let observer = CommandTaskObserver::translate(services.emitter.clone(), on_chunk_items);
    LlmTaskService::new(runtime)
        .translate(request, &observer)
        .await
        .map_err(|error| error.to_string())
}

pub(crate) async fn summarize_transcript_command(
    services: &crate::services::DesktopServices,
    request: SummarizeTranscriptRequest,
) -> Result<TranscriptSummaryResult, String> {
    summarize_transcript_with_project(services, request, None).await
}

pub(super) async fn summarize_transcript_with_project(
    services: &crate::services::DesktopServices,
    request: SummarizeTranscriptRequest,
    project_id: Option<String>,
) -> Result<TranscriptSummaryResult, String> {
    let runtime = DesktopTaskRuntime::new(
        services,
        request.config.clone(),
        LlmUsageCategory::Summary,
        project_id,
    );
    let observer = CommandTaskObserver::summary(services.emitter.clone());
    LlmTaskService::new(runtime)
        .summarize(request, &observer)
        .await
        .map_err(|error| error.to_string())
}

#[allow(dead_code)]
pub(crate) async fn polish_transcript_segments_command_for_app(
    app: AppHandle,
    request: PolishSegmentsRequest,
) -> Result<Vec<PolishedSegment>, String> {
    let services = app.state::<crate::services::DesktopServices>();
    polish_transcript_segments_command(&services, request).await
}

#[allow(dead_code)]
pub(crate) async fn translate_transcript_segments_command_for_app(
    app: AppHandle,
    request: TranslateSegmentsRequest,
) -> Result<Vec<TranslatedSegment>, String> {
    let services = app.state::<crate::services::DesktopServices>();
    translate_transcript_segments_command(&services, request).await
}

#[allow(dead_code)]
pub(crate) async fn list_llm_models_command(
    request: LlmModelsRequest,
) -> Result<Vec<LlmModelSummary>, String> {
    list_llm_models_with_models_dir(request, None).await
}

pub(crate) async fn list_llm_models_with_dirs(
    request: LlmModelsRequest,
    models_dir: Option<std::path::PathBuf>,
    cache_dir: Option<std::path::PathBuf>,
) -> Result<Vec<LlmModelSummary>, String> {
    let adapter = DesktopLlmAdapter::new(models_dir, cache_dir);
    LlmRuntimeService::new(&adapter, adapter.clone())
        .list_models(request)
        .await
        .map_err(|error| error.to_string())
}

#[allow(dead_code)]
pub(crate) async fn list_llm_models_with_models_dir(
    request: LlmModelsRequest,
    models_dir: Option<std::path::PathBuf>,
) -> Result<Vec<LlmModelSummary>, String> {
    list_llm_models_with_dirs(request, models_dir, None).await
}

#[allow(dead_code)]
pub(crate) async fn describe_llm_model_command(
    config: LlmConfig,
) -> Result<Option<LlmModelSummary>, String> {
    describe_llm_model_with_dirs(config, None, None).await
}

pub(crate) async fn describe_llm_model_with_dirs(
    config: LlmConfig,
    models_dir: Option<std::path::PathBuf>,
    cache_dir: Option<std::path::PathBuf>,
) -> Result<Option<LlmModelSummary>, String> {
    let adapter = DesktopLlmAdapter::new(models_dir, cache_dir);
    LlmRuntimeService::new(&adapter, adapter.clone())
        .describe_model(&config)
        .await
        .map_err(|error| error.to_string())
}

#[allow(dead_code)]
pub(crate) async fn describe_llm_model_with_models_dir(
    config: LlmConfig,
    models_dir: Option<std::path::PathBuf>,
) -> Result<Option<LlmModelSummary>, String> {
    describe_llm_model_with_dirs(config, models_dir, None).await
}
