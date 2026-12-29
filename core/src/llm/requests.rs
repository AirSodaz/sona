use crate::domain::LlmProvider;
pub use crate::history::{HistorySummaryPayload, TranscriptSummaryRecordPayload};
pub use crate::llm::tasks::PolishMode;
use crate::llm::tasks::{
    LlmProviderStrategy, LlmSegmentInput, LlmTaskType, SummarySegmentInput, SummaryTemplateConfig,
};
use crate::llm::usage::{LlmGenerateSource, LlmUsageCategory, TokenUsage};
use crate::transcription::postprocess::TranscriptTextReplacementRuleSet;
use crate::transcription::transcript::TranscriptSegment;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[cfg(feature = "specta")]
use specta::Type;

#[derive(Serialize, Clone, Debug)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct LlmConfig {
    pub provider: LlmProvider,
    pub strategy: LlmProviderStrategy,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub api_path: Option<String>,
    pub api_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_region: Option<String>,
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub temperature: Option<f32>,
    pub reasoning_enabled: Option<bool>,
    pub reasoning_level: Option<String>,
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub timeout_seconds: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLlmConfig {
    provider: LlmProvider,
    strategy: Option<LlmProviderStrategy>,
    base_url: String,
    api_key: String,
    model: String,
    api_path: Option<String>,
    api_version: Option<String>,
    #[serde(default)]
    app_id: Option<String>,
    #[serde(default)]
    api_region: Option<String>,
    temperature: Option<f32>,
    reasoning_enabled: Option<bool>,
    reasoning_level: Option<String>,
    timeout_seconds: Option<u64>,
}

impl<'de> Deserialize<'de> for LlmConfig {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = RawLlmConfig::deserialize(deserializer)?;
        Ok(Self {
            strategy: raw
                .strategy
                .unwrap_or_else(|| LlmProviderStrategy::from_provider(&raw.provider)),
            provider: raw.provider,
            base_url: raw.base_url,
            api_key: raw.api_key,
            model: raw.model,
            api_path: raw.api_path,
            api_version: raw.api_version,
            app_id: raw.app_id,
            api_region: raw.api_region,
            temperature: raw.temperature,
            reasoning_enabled: raw.reasoning_enabled,
            reasoning_level: raw.reasoning_level,
            timeout_seconds: raw.timeout_seconds,
        })
    }
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            provider: LlmProvider::Builtin(crate::domain::BuiltinLlmProvider::GoogleTranslateFree),
            strategy: LlmProviderStrategy::GoogleTranslateFree,
            base_url: String::new(),
            api_key: String::new(),
            model: String::new(),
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
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
#[error("{reason}")]
pub struct LlmRequestValidationError {
    pub field: String,
    pub reason: String,
}

impl LlmRequestValidationError {
    pub fn new(field: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            reason: reason.into(),
        }
    }
}

pub fn validate_llm_config(config: &LlmConfig) -> Result<(), LlmRequestValidationError> {
    if config.model.trim().is_empty() {
        return Err(LlmRequestValidationError::new(
            "model",
            "Model name cannot be empty",
        ));
    }

    Ok(())
}

pub fn validate_task_request(
    task_id: &str,
    config: &LlmConfig,
) -> Result<(), LlmRequestValidationError> {
    if task_id.trim().is_empty() {
        return Err(LlmRequestValidationError::new(
            "task_id",
            "Task ID cannot be empty",
        ));
    }

    validate_llm_config(config)
}

pub fn validate_llm_generate_request(
    request: &LlmGenerateRequest,
) -> Result<(), LlmRequestValidationError> {
    validate_llm_config(&request.config)?;

    if request.input.trim().is_empty() {
        return Err(LlmRequestValidationError::new(
            "input",
            "Input cannot be empty",
        ));
    }

    Ok(())
}

pub fn validate_polish_segments_request(
    request: &PolishSegmentsRequest,
) -> Result<(), LlmRequestValidationError> {
    validate_task_request(&request.task_id, &request.config)?;

    if request.config.strategy.is_translation_only() {
        let name = request.config.strategy.translation_only_display_name();
        return Err(LlmRequestValidationError::new(
            "strategy",
            format!("{name} does not support transcript polishing"),
        ));
    }

    Ok(())
}

pub fn validate_translate_segments_request(
    request: &TranslateSegmentsRequest,
) -> Result<(), LlmRequestValidationError> {
    validate_task_request(&request.task_id, &request.config)?;

    if request.target_language.trim().is_empty() {
        return Err(LlmRequestValidationError::new(
            "target_language",
            "Target language cannot be empty",
        ));
    }

    if let Some(source_language) = &request.source_language {
        let trimmed_src = source_language.trim();
        if trimmed_src.is_empty() {
            return Err(LlmRequestValidationError::new(
                "source_language",
                "Source language cannot be empty when provided",
            ));
        }
        if trimmed_src.eq_ignore_ascii_case(request.target_language.trim()) {
            return Err(LlmRequestValidationError::new(
                "source_language",
                "Source language cannot be the same as target language",
            ));
        }
    }

    Ok(())
}

pub fn validate_summarize_transcript_request(
    request: &SummarizeTranscriptRequest,
) -> Result<(), LlmRequestValidationError> {
    validate_task_request(&request.task_id, &request.config)?;
    crate::llm::tasks::validate_summary_strategy(request.config.strategy)
        .map_err(|error| LlmRequestValidationError::new("strategy", error.to_string()))
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct LlmGenerateRequest {
    pub config: LlmConfig,
    pub input: String,
    pub source: Option<LlmGenerateSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct LlmUsageEventPayload {
    pub occurred_at: String,
    pub provider: LlmProvider,
    pub model: String,
    pub category: LlmUsageCategory,
    pub usage: Option<TokenUsage>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct LlmModelsRequest {
    pub provider: LlmProvider,
    #[serde(default)]
    pub strategy: Option<LlmProviderStrategy>,
    pub base_url: String,
    pub api_key: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct PolishSegmentsRequest {
    pub task_id: String,
    pub config: LlmConfig,
    pub segments: Vec<LlmSegmentInput>,
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub chunk_size: Option<usize>,
    pub context: Option<String>,
    #[serde(default)]
    pub keywords: Option<String>,
    #[serde(default)]
    pub mode: Option<PolishMode>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct TranslateSegmentsRequest {
    pub task_id: String,
    pub config: LlmConfig,
    pub segments: Vec<LlmSegmentInput>,
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub chunk_size: Option<usize>,
    pub target_language: String,
    pub target_language_name: Option<String>,
    #[serde(default)]
    pub source_language: Option<String>,
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub keywords: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_process_replacements: Option<Vec<TranscriptTextReplacementRuleSet>>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct SummarizeTranscriptRequest {
    pub task_id: String,
    pub config: LlmConfig,
    pub template: SummaryTemplateConfig,
    pub segments: Vec<SummarySegmentInput>,
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub chunk_char_budget: Option<usize>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct TranscriptLlmJobRequest {
    pub task_id: String,
    pub task_type: LlmTaskType,
    pub job_history_id: Option<String>,
    pub config: LlmConfig,
    pub segments: Vec<TranscriptSegment>,
    pub target_language: Option<String>,
    pub target_language_name: Option<String>,
    #[serde(default)]
    pub source_language: Option<String>,
    pub context: Option<String>,
    pub keywords: Option<String>,
    #[serde(default)]
    pub mode: Option<PolishMode>,
    pub template: Option<SummaryTemplateConfig>,
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub chunk_size: Option<usize>,
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub chunk_char_budget: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_process_replacements: Option<Vec<TranscriptTextReplacementRuleSet>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
}

impl TranscriptLlmJobRequest {
    pub fn sanitize_for_task(&mut self) {
        match self.task_type {
            LlmTaskType::Translate => {
                self.context = None;
                self.mode = None;
                self.template = None;
                self.chunk_size = None;
                self.chunk_char_budget = None;
            }
            LlmTaskType::Polish => {
                self.source_language = None;
                self.target_language = None;
                self.target_language_name = None;
                self.template = None;
                self.chunk_size = None;
                self.chunk_char_budget = None;
                self.post_process_replacements = None;
            }
            LlmTaskType::Summary => {
                self.source_language = None;
                self.target_language = None;
                self.target_language_name = None;
                self.context = None;
                self.keywords = None;
                self.mode = None;
                self.post_process_replacements = None;
                self.snapshot_label = None;
            }
        }
    }
}
