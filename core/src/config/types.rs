use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "specta")]
use specta::Type;

pub use super::VoiceTypingPlatformAppsRecord;
use super::{
    HotwordSetRecord, PolishKeywordSetRecord, PolishPresetRecord, SummaryTemplateRecord,
    TextReplacementRuleRecord, TextReplacementSetRecord, VoiceTypingContextRuleRecord,
};
use crate::network::NetworkProxyConfig;
use crate::ports::asr::{AsrEngine, AsrMode};
use crate::transcription::speaker::SpeakerProfile;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
pub enum AppLanguagePreference {
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "en")]
    English,
    #[serde(rename = "zh")]
    SimplifiedChinese,
    #[serde(rename = "zh-TW")]
    TraditionalChinese,
    #[serde(rename = "ja")]
    Japanese,
    #[serde(rename = "ko")]
    Korean,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum AppTheme {
    #[serde(alias = "system")]
    Auto,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum AppFont {
    System,
    #[serde(alias = "arial")]
    Sans,
    Rounded,
    #[serde(alias = "georgia")]
    Serif,
    Mono,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum AppLogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum ProjectsViewMode {
    List,
    Grid,
    Table,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum VoiceTypingMode {
    Hold,
    Toggle,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum VoiceTypingProcessingMode {
    Raw,
    Polish,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "snake_case")]
pub enum VoiceTypingPlacement {
    Caret,
    BottomCenter,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum GpuAcceleration {
    #[serde(alias = "directml")]
    Auto,
    Cpu,
    Vulkan,
    #[serde(alias = "coreml")]
    Metal,
    Cuda,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct AppAsrModelSelection {
    #[serde(default = "default_asr_engine")]
    pub engine: AsrEngine,
    #[serde(default = "default_asr_mode")]
    pub mode: AsrMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default)]
    pub model_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
}

fn default_asr_engine() -> AsrEngine {
    AsrEngine::Local
}

fn default_asr_mode() -> AsrMode {
    AsrMode::Streaming
}

fn default_streaming_asr_selection() -> AppAsrModelSelection {
    AppAsrModelSelection {
        engine: AsrEngine::Local,
        mode: AsrMode::Streaming,
        model_id: None,
        model_path: String::new(),
        provider_id: None,
        profile_id: None,
    }
}

fn default_batch_asr_selection() -> AppAsrModelSelection {
    AppAsrModelSelection {
        engine: AsrEngine::Local,
        mode: AsrMode::Batch,
        model_id: None,
        model_path: String::new(),
        provider_id: None,
        profile_id: None,
    }
}

impl Default for AppAsrModelSelection {
    fn default() -> Self {
        default_streaming_asr_selection()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct AppAsrSelections {
    #[serde(default = "default_streaming_asr_selection")]
    pub live: AppAsrModelSelection,
    #[serde(default = "default_streaming_asr_selection")]
    pub caption: AppAsrModelSelection,
    #[serde(default = "default_streaming_asr_selection")]
    pub voice_typing: AppAsrModelSelection,
    #[serde(default = "default_batch_asr_selection")]
    pub batch: AppAsrModelSelection,
}

impl Default for AppAsrSelections {
    fn default() -> Self {
        Self {
            live: default_streaming_asr_selection(),
            caption: default_streaming_asr_selection(),
            voice_typing: default_streaming_asr_selection(),
            batch: default_batch_asr_selection(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct AppAsrProviderConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<BTreeMap<String, specta_typescript::Unknown>>)
    )]
    pub online: Option<BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Unknown>)
    )]
    pub volcengine_doubao: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Unknown>)
    )]
    pub groq_whisper: Option<Value>,
    #[serde(flatten)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct AppAsrConfig {
    #[serde(default)]
    pub selections: AppAsrSelections,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<AppAsrProviderConfig>,
    #[serde(flatten)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "specta", derive(Type))]
pub enum MediaServerType {
    Emby,
    Jellyfin,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(Type))]
pub enum MediaServerStreamMode {
    #[default]
    Auto,
    AudioStream,
    DirectStream,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(Type))]
pub struct MediaServerProfile {
    pub id: String,
    pub name: String,
    pub server_type: MediaServerType,
    pub server_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admin_user_id: Option<String>,
    #[serde(default)]
    pub allow_invalid_certs: bool,
    #[serde(default)]
    pub stream_mode: MediaServerStreamMode,
    #[serde(default)]
    #[cfg_attr(
        feature = "specta",
        specta(type = specta_typescript::Number)
    )]
    pub created_at: i64,
    #[serde(default)]
    #[cfg_attr(
        feature = "specta",
        specta(type = specta_typescript::Number)
    )]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub config_version: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_language: Option<AppLanguagePreference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<AppTheme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<AppFont>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimize_to_tray_on_exit: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_start: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silent_start: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_check_updates: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_download_updates: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_level: Option<AppLogLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projects_view_mode: Option<ProjectsViewMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_record_shortcut: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub microphone_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub microphone_boost: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_audio_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mute_during_recording: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_microphone_active: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ffmpeg_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ffmpeg_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asr: Option<AppAsrConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streaming_model_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_model_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_punctuation_model_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_vad_model_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_speaker_segmentation_model_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_speaker_embedding_model_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_alignment_model_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_speaker_diarization_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_punctuation_model_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_vad_model_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_speaker_segmentation_model_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_speaker_embedding_model_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_alignment_model_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_speaker_diarization_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker_diarization_sensitivity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_download_mirror: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_proxy: Option<NetworkProxyConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github_mirror: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github_custom_mirror_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub huggingface_mirror: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub huggingface_custom_mirror_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metered_download_policy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_window: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_on_top: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_on_launch: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_window_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_window_x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_window_y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_font_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_font_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_translation_font_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_translation_font_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_background_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_background_opacity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_display_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_bilingual_order: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_display_priority: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_text_stroke: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_stroke_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_stroke_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_text_shadow: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_text_align: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_disappear_delay: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_lock_shortcut: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realtime_translation_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realtime_translation_source_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realtime_translation_target_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realtime_translation_engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realtime_translation_model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enable_timeline: Option<bool>,
    #[serde(
        default,
        rename = "enableITN",
        alias = "enableItn",
        skip_serializing_if = "Option::is_none"
    )]
    pub enable_itn: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_vad_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_vad_buffer_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_vad_buffer_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub max_concurrent: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_acceleration: Option<GpuAcceleration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Unknown>)
    )]
    pub llm_settings: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_template_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_custom_templates: Option<Vec<SummaryTemplateRecord>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polish_keywords: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polish_preset_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polish_custom_presets: Option<Vec<PolishPresetRecord>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polish_context: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polish_scenario: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_request_timeout_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_replacement_sets: Option<Vec<TextReplacementSetRecord>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hotword_sets: Option<Vec<HotwordSetRecord>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polish_keyword_sets: Option<Vec<PolishKeywordSetRecord>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker_profiles: Option<Vec<SpeakerProfile>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hotwords: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_replacements: Option<Vec<TextReplacementRuleRecord>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_typing_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_typing_shortcut: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_typing_mode: Option<VoiceTypingMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_typing_processing_mode: Option<VoiceTypingProcessingMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_typing_sound_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_typing_cjk_spacing_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_typing_polish_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_typing_placement: Option<VoiceTypingPlacement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_typing_realtime_preview: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_typing_quick_recall_shortcut: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_typing_context_awareness_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_typing_context_preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_typing_context_rules: Option<Vec<VoiceTypingContextRuleRecord>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_server_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_server_host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub http_server_port: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_server_api_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub http_server_max_concurrent: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub http_server_max_queue_size: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub http_server_max_streaming: Option<i64>,
    #[serde(
        default,
        rename = "httpServerMaxUploadSizeMB",
        alias = "httpServerMaxUploadSizeMb",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub http_server_max_upload_size_mb: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub http_server_job_ttl_minutes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_server_ip_whitelist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub history_audio_retention_days: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_permission_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_allow_recording: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_allow_transcript_edit: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_allow_destructive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_allow_settings_update: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_allow_model_management: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_notify_on_mutation: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_audit_log_enabled: Option<bool>,
    #[serde(
        default,
        rename = "embyServerUrl",
        alias = "emby_server_url",
        skip_serializing_if = "Option::is_none"
    )]
    pub emby_server_url: Option<String>,
    #[serde(
        default,
        rename = "embyUsername",
        alias = "emby_username",
        skip_serializing_if = "Option::is_none"
    )]
    pub emby_username: Option<String>,
    #[serde(
        default,
        rename = "embyApiKey",
        alias = "emby_api_key",
        skip_serializing_if = "Option::is_none"
    )]
    pub emby_api_key: Option<String>,
    #[serde(
        default,
        rename = "embyAllowInvalidCerts",
        alias = "emby_allow_invalid_certs",
        skip_serializing_if = "Option::is_none"
    )]
    pub emby_allow_invalid_certs: Option<bool>,
    #[serde(
        default,
        rename = "embyAdminUserId",
        alias = "emby_admin_user_id",
        skip_serializing_if = "Option::is_none"
    )]
    pub emby_admin_user_id: Option<String>,
    #[serde(
        default,
        rename = "embyProcessingSettings",
        alias = "emby_processing_settings",
        alias = "embyToolOverrides",
        alias = "emby_tool_overrides",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Unknown>)
    )]
    pub emby_processing_settings: Option<Value>,
    #[serde(
        default,
        rename = "mediaServers",
        alias = "media_servers",
        skip_serializing_if = "Option::is_none"
    )]
    pub media_servers: Option<Vec<MediaServerProfile>>,
    #[serde(
        default,
        rename = "activeMediaServerId",
        alias = "active_media_server_id",
        skip_serializing_if = "Option::is_none"
    )]
    pub active_media_server_id: Option<String>,
    #[serde(flatten)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MigrationResult {
    pub config: Value,
    pub migrated: bool,
}
