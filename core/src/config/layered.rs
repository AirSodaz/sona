use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value, json};

use super::credentials::is_credential_field_key;
use super::defaults::{
    CURRENT_CONFIG_VERSION, DEFAULT_LLM_PROVIDER, DEFAULT_POLISH_PRESET_ID,
    DEFAULT_SUMMARY_TEMPLATE_ID, create_default_voice_typing_context_rules, default_asr_config,
};
use super::repository::VoiceTypingContextRuleRecord;
use super::types::{
    AppAsrSelections, AppConfig, AppFont, AppLanguagePreference, AppLogLevel, AppTheme,
    GpuAcceleration, MediaServerStreamMode, MediaServerType, ProjectsViewMode, VoiceTypingMode,
    VoiceTypingPlacement, VoiceTypingProcessingMode,
};
use super::{AppConfigStartupProjection, ConfigError};
use crate::network::NetworkProxyConfig;
use crate::runtime::gpu::DEFAULT_GPU_ACCELERATION;
use crate::runtime::serve::{
    DEFAULT_JOB_TTL_MINUTES, DEFAULT_MAX_CONCURRENT, DEFAULT_MAX_QUEUE_SIZE, DEFAULT_MAX_STREAMING,
    DEFAULT_MAX_UPLOAD_SIZE_MB, DEFAULT_SERVE_HOST, DEFAULT_SERVE_IP_WHITELIST, DEFAULT_SERVE_PORT,
};

pub const CURRENT_LAYERED_CONFIG_VERSION: i64 = 11;

/// Three-state patch wrapper distinguishing omitted fields (`Unchanged`),
/// explicit value updates (`Set`), and explicit clearing (`Clear`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PatchField<T> {
    #[default]
    Unchanged,
    Set(T),
    Clear,
}

impl<T> PatchField<T> {
    pub fn is_unchanged(&self) -> bool {
        matches!(self, Self::Unchanged)
    }

    pub fn apply_option(&self, target: &mut Option<T>)
    where
        T: Clone,
    {
        match self {
            Self::Unchanged => {}
            Self::Set(value) => *target = Some(value.clone()),
            Self::Clear => *target = None,
        }
    }

    pub fn apply_with_default(&self, target: &mut T, default_fn: impl FnOnce() -> T)
    where
        T: Clone,
    {
        match self {
            Self::Unchanged => {}
            Self::Set(value) => *target = value.clone(),
            Self::Clear => *target = default_fn(),
        }
    }
}

impl<T: Serialize> Serialize for PatchField<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Unchanged | Self::Clear => serializer.serialize_none(),
            Self::Set(value) => value.serialize(serializer),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for PatchField<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Option::<T>::deserialize(deserializer)? {
            Some(value) => Ok(Self::Set(value)),
            None => Ok(Self::Clear),
        }
    }
}

#[cfg(feature = "specta")]
impl<T: specta::Type> specta::Type for PatchField<T> {
    fn definition(types: &mut specta::Types) -> specta::datatype::DataType {
        <Option<T> as specta::Type>::definition(types)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct OnlineAsrProviderPortableConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_models: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streaming_endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_resource_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streaming_resource_id: Option<String>,
    #[serde(flatten)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct AsrProvidersPortableConfig {
    #[serde(default)]
    pub online: BTreeMap<String, OnlineAsrProviderPortableConfig>,
    #[serde(flatten)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct LlmProviderPortableConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_region: Option<String>,
    #[serde(flatten)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct LlmCatalogPortableConfig {
    pub providers: BTreeMap<String, LlmProviderPortableConfig>,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Unknown))]
    pub custom_providers: Value,
    #[cfg_attr(feature = "specta", specta(type = BTreeMap<String, specta_typescript::Unknown>))]
    pub models: BTreeMap<String, Value>,
    pub model_order: Vec<String>,
    #[serde(flatten)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub extra: BTreeMap<String, Value>,
}

impl Default for LlmCatalogPortableConfig {
    fn default() -> Self {
        let mut providers = BTreeMap::new();
        providers.insert(
            DEFAULT_LLM_PROVIDER.to_string(),
            LlmProviderPortableConfig {
                api_host: Some("https://translate.googleapis.com/translate_a/single".to_string()),
                ..Default::default()
            },
        );
        Self {
            providers,
            custom_providers: Value::Object(Map::new()),
            models: BTreeMap::new(),
            model_order: Vec::new(),
            extra: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct TextProcessingPortableConfig {
    pub summary_enabled: bool,
    pub summary_template_id: String,
    pub polish_preset_id: String,
    pub polish_keywords: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polish_context: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polish_scenario: Option<String>,
}

impl Default for TextProcessingPortableConfig {
    fn default() -> Self {
        Self {
            summary_enabled: true,
            summary_template_id: DEFAULT_SUMMARY_TEMPLATE_ID.to_string(),
            polish_preset_id: DEFAULT_POLISH_PRESET_ID.to_string(),
            polish_keywords: String::new(),
            polish_context: None,
            polish_scenario: None,
        }
    }
}

/// Non-secret media server metadata stored in `PortableConfig`.
/// Credentials are stored exclusively in `LocalCredentialStorePort`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct MediaServerMetadata {
    pub id: String,
    pub name: String,
    pub server_type: MediaServerType,
    pub server_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admin_user_id: Option<String>,
    #[serde(default)]
    pub allow_invalid_certs: bool,
    #[serde(default)]
    pub stream_mode: MediaServerStreamMode,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub created_at: i64,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct MediaServersPortableConfig {
    pub servers: Vec<MediaServerMetadata>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_media_server_id: Option<String>,
}

/// Layer 1: Cross-device portable configuration (strictly zero plaintext secrets).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct PortableConfig {
    pub asr_providers: AsrProvidersPortableConfig,
    pub llm_catalog: LlmCatalogPortableConfig,
    pub text_processing: TextProcessingPortableConfig,
    pub media_servers: MediaServersPortableConfig,
    pub dictionary_content: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct TextProcessingPortablePatch {
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub summary_enabled: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub summary_template_id: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub polish_preset_id: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub polish_keywords: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub polish_context: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub polish_scenario: PatchField<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct MediaServersPortablePatch {
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub servers: PatchField<Vec<MediaServerMetadata>>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub active_media_server_id: PatchField<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct PortableConfigPatch {
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub asr_providers: PatchField<AsrProvidersPortableConfig>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub llm_catalog: PatchField<LlmCatalogPortableConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_processing: Option<TextProcessingPortablePatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_servers: Option<MediaServersPortablePatch>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub dictionary_content: PatchField<String>,
}

impl PortableConfig {
    pub fn default_seeded() -> Self {
        let mut config = Self::default();
        if let Value::Object(asr_obj) = default_asr_config()
            && let Some(providers) = asr_obj.get("providers")
            && let Ok(parsed) =
                serde_json::from_value::<AsrProvidersPortableConfig>(providers.clone())
        {
            config.asr_providers = parsed;
        }
        let _ = config.normalize_and_validate();
        config
    }

    pub fn apply_patch(&mut self, patch: &PortableConfigPatch) -> Result<(), ConfigError> {
        let mut candidate = self.clone();
        match &patch.asr_providers {
            PatchField::Unchanged => {}
            PatchField::Clear => {
                candidate.asr_providers = AsrProvidersPortableConfig::default();
            }
            PatchField::Set(next) => {
                let mut merged = next.clone();
                merge_missing_extra(&mut merged.extra, &candidate.asr_providers.extra);
                for (id, provider) in &mut merged.online {
                    if let Some(prev_provider) = candidate.asr_providers.online.get(id) {
                        merge_missing_extra(&mut provider.extra, &prev_provider.extra);
                    }
                }
                candidate.asr_providers = merged;
            }
        }
        match &patch.llm_catalog {
            PatchField::Unchanged => {}
            PatchField::Clear => {
                candidate.llm_catalog = LlmCatalogPortableConfig::default();
            }
            PatchField::Set(next) => {
                let mut merged = next.clone();
                merge_missing_extra(&mut merged.extra, &candidate.llm_catalog.extra);
                for (id, provider) in &mut merged.providers {
                    if let Some(prev_provider) = candidate.llm_catalog.providers.get(id) {
                        merge_missing_extra(&mut provider.extra, &prev_provider.extra);
                    }
                }
                candidate.llm_catalog = merged;
            }
        }
        if let Some(tp) = &patch.text_processing {
            tp.summary_enabled
                .apply_with_default(&mut candidate.text_processing.summary_enabled, || true);
            tp.summary_template_id
                .apply_with_default(&mut candidate.text_processing.summary_template_id, || {
                    DEFAULT_SUMMARY_TEMPLATE_ID.to_string()
                });
            tp.polish_preset_id
                .apply_with_default(&mut candidate.text_processing.polish_preset_id, || {
                    DEFAULT_POLISH_PRESET_ID.to_string()
                });
            tp.polish_keywords
                .apply_with_default(&mut candidate.text_processing.polish_keywords, String::new);
            tp.polish_context
                .apply_option(&mut candidate.text_processing.polish_context);
            tp.polish_scenario
                .apply_option(&mut candidate.text_processing.polish_scenario);
        }
        if let Some(ms) = &patch.media_servers {
            ms.servers
                .apply_with_default(&mut candidate.media_servers.servers, Vec::new);
            ms.active_media_server_id
                .apply_option(&mut candidate.media_servers.active_media_server_id);
        }
        patch
            .dictionary_content
            .apply_with_default(&mut candidate.dictionary_content, String::new);
        candidate.normalize_and_validate()?;
        *self = candidate;
        Ok(())
    }

    pub fn normalize_and_validate(&mut self) -> Result<(), ConfigError> {
        // Strip any stray credential keys from ASR and LLM portable maps.
        strip_secret_keys_from_map(&mut self.asr_providers.extra);
        for provider in self.asr_providers.online.values_mut() {
            strip_secret_keys_from_map(&mut provider.extra);
        }

        strip_secret_keys_from_map(&mut self.llm_catalog.extra);
        for provider in self.llm_catalog.providers.values_mut() {
            strip_secret_keys_from_map(&mut provider.extra);
        }
        strip_secret_keys_from_value(&mut self.llm_catalog.custom_providers, true);
        for model in self.llm_catalog.models.values_mut() {
            strip_secret_keys_from_value(model, false);
        }

        // Deduplicate model_order preserving original order, trimming whitespace, and filtering empty IDs.
        let mut seen = BTreeSet::new();
        let mut trimmed_order = Vec::with_capacity(self.llm_catalog.model_order.len());
        for id in &self.llm_catalog.model_order {
            let trimmed = id.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
                trimmed_order.push(trimmed.to_string());
            }
        }
        self.llm_catalog.model_order = trimmed_order;

        // Normalize text processing defaults & legacy enum wrappers.
        self.text_processing.summary_template_id =
            normalize_id_string(&self.text_processing.summary_template_id)
                .unwrap_or_else(|| DEFAULT_SUMMARY_TEMPLATE_ID.to_string());
        self.text_processing.polish_preset_id =
            normalize_id_string(&self.text_processing.polish_preset_id)
                .unwrap_or_else(|| DEFAULT_POLISH_PRESET_ID.to_string());

        // Normalize media servers metadata and keep activeMediaServerId consistent.
        for server in &mut self.media_servers.servers {
            server.id = server.id.trim().to_string();
            server.name = server.name.trim().to_string();
            server.server_url = server.server_url.trim().to_string();
            if server.id.is_empty() {
                return Err(ConfigError::Validation {
                    field: "mediaServers[].id".to_string(),
                    reason: "Media server entry must have a non-empty id.".to_string(),
                });
            }
            if server.server_url.is_empty() {
                return Err(ConfigError::Validation {
                    field: format!("mediaServers.{}.serverUrl", server.id),
                    reason: format!(
                        "Media server '{}' must have a non-empty serverUrl.",
                        server.id
                    ),
                });
            }
        }
        if let Some(active) = self.media_servers.active_media_server_id.as_deref() {
            let trimmed = active.trim();
            if trimmed.is_empty()
                || !self
                    .media_servers
                    .servers
                    .iter()
                    .any(|server| server.id == trimmed)
            {
                self.media_servers.active_media_server_id = None;
            } else if trimmed != active {
                self.media_servers.active_media_server_id = Some(trimmed.to_string());
            }
        }

        // Validate round-trip serde serialization without secrets.
        let _ = serde_json::to_value(&*self).map_err(ConfigError::Json)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct GeneralDeviceConfig {
    pub app_language: AppLanguagePreference,
    pub theme: AppTheme,
    pub auto_check_updates: bool,
    pub auto_download_updates: bool,
    pub log_level: AppLogLevel,
}

impl Default for GeneralDeviceConfig {
    fn default() -> Self {
        Self {
            app_language: AppLanguagePreference::Auto,
            theme: AppTheme::Auto,
            auto_check_updates: true,
            auto_download_updates: true,
            log_level: AppLogLevel::Info,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct NetworkDeviceConfig {
    pub network_proxy: NetworkProxyConfig,
    pub github_mirror: String,
    pub github_custom_mirror_url: String,
    pub huggingface_mirror: String,
    pub huggingface_custom_mirror_url: String,
    pub metered_download_policy: String,
}

impl Default for NetworkDeviceConfig {
    fn default() -> Self {
        Self {
            network_proxy: NetworkProxyConfig::default(),
            github_mirror: "auto".to_string(),
            github_custom_mirror_url: String::new(),
            huggingface_mirror: "auto".to_string(),
            huggingface_custom_mirror_url: String::new(),
            metered_download_policy: "ask".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct TranscriptionDeviceConfig {
    pub language: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_language: Option<String>,
    pub batch_language: String,
    pub enable_timeline: bool,
    #[serde(rename = "enableITN", alias = "enableItn")]
    pub enable_itn: bool,
    pub batch_vad_enabled: bool,
    pub live_vad_buffer_size: f64,
    pub batch_vad_buffer_size: f64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub max_concurrent: i64,
    pub translation_language: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_request_timeout_seconds: Option<f64>,
}

impl Default for TranscriptionDeviceConfig {
    fn default() -> Self {
        Self {
            language: "auto".to_string(),
            live_language: None,
            batch_language: "auto".to_string(),
            enable_timeline: false,
            enable_itn: true,
            batch_vad_enabled: true,
            live_vad_buffer_size: 5.0,
            batch_vad_buffer_size: 5.0,
            max_concurrent: 2,
            translation_language: "zh".to_string(),
            llm_request_timeout_seconds: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct EngineSelectionsDeviceConfig {
    pub asr: AppAsrSelections,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_active_provider: Option<String>,
    #[cfg_attr(feature = "specta", specta(type = BTreeMap<String, specta_typescript::Unknown>))]
    pub llm_selections: BTreeMap<String, Value>,
}

impl Default for EngineSelectionsDeviceConfig {
    fn default() -> Self {
        Self {
            asr: AppAsrSelections::default(),
            llm_active_provider: Some(DEFAULT_LLM_PROVIDER.to_string()),
            llm_selections: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct LocalModelsDeviceConfig {
    pub streaming_model_path: String,
    pub batch_model_path: String,
    pub live_punctuation_model_path: String,
    pub live_vad_model_path: String,
    pub live_speaker_segmentation_model_path: String,
    pub live_speaker_embedding_model_path: String,
    pub live_alignment_model_path: String,
    pub live_speaker_diarization_enabled: bool,
    pub batch_punctuation_model_path: String,
    pub batch_vad_model_path: String,
    pub batch_speaker_segmentation_model_path: String,
    pub batch_speaker_embedding_model_path: String,
    pub batch_alignment_model_path: String,
    pub batch_speaker_diarization_enabled: bool,
    pub speaker_diarization_sensitivity: String,
}

impl Default for LocalModelsDeviceConfig {
    fn default() -> Self {
        Self {
            streaming_model_path: String::new(),
            batch_model_path: String::new(),
            live_punctuation_model_path: String::new(),
            live_vad_model_path: String::new(),
            live_speaker_segmentation_model_path: String::new(),
            live_speaker_embedding_model_path: String::new(),
            live_alignment_model_path: String::new(),
            live_speaker_diarization_enabled: false,
            batch_punctuation_model_path: String::new(),
            batch_vad_model_path: String::new(),
            batch_speaker_segmentation_model_path: String::new(),
            batch_speaker_embedding_model_path: String::new(),
            batch_alignment_model_path: String::new(),
            batch_speaker_diarization_enabled: false,
            speaker_diarization_sensitivity: "balanced".to_string(),
        }
    }
}

/// Desktop-only device configuration (excludes secrets such as `httpServerApiKey`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct DesktopDeviceConfig {
    pub font: AppFont,
    pub minimize_to_tray_on_exit: bool,
    pub auto_start: bool,
    pub silent_start: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projects_view_mode: Option<ProjectsViewMode>,
    pub live_record_shortcut: String,
    pub microphone_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub microphone_boost: Option<f64>,
    pub system_audio_device_id: String,
    pub mute_during_recording: bool,
    pub keep_microphone_active: bool,
    pub ffmpeg_enabled: bool,
    pub ffmpeg_path: String,
    pub gpu_acceleration: GpuAcceleration,
    pub local_model_release_mode: String,
    pub keep_live_asr_resident: bool,
    pub game_mode_enabled: bool,
    pub game_mode_process_list: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_sentence_only: Option<bool>,
    pub lock_window: bool,
    pub always_on_top: bool,
    pub start_on_launch: bool,
    pub caption_window_width: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_window_x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_window_y: Option<f64>,
    pub caption_font_size: f64,
    pub caption_font_color: String,
    pub caption_translation_font_size: f64,
    pub caption_translation_font_color: String,
    pub caption_background_color: String,
    pub caption_background_opacity: f64,
    pub caption_display_mode: String,
    pub caption_bilingual_order: String,
    pub caption_display_priority: String,
    pub caption_text_stroke: bool,
    pub caption_stroke_width: f64,
    pub caption_stroke_color: String,
    pub caption_text_shadow: bool,
    pub caption_text_align: String,
    pub caption_disappear_delay: f64,
    pub caption_lock_shortcut: String,
    pub realtime_translation_enabled: bool,
    pub realtime_translation_source_language: String,
    pub realtime_translation_target_language: String,
    pub realtime_translation_engine: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realtime_translation_model_id: Option<String>,
    pub voice_typing_enabled: bool,
    pub voice_typing_shortcut: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_typing_translate_shortcut: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_typing_target_language: Option<String>,
    pub voice_typing_mode: VoiceTypingMode,
    pub voice_typing_processing_mode: VoiceTypingProcessingMode,
    pub voice_typing_sound_enabled: bool,
    pub voice_typing_cjk_spacing_enabled: bool,
    pub voice_typing_polish_prompt: String,
    pub voice_typing_placement: VoiceTypingPlacement,
    pub voice_typing_realtime_preview: bool,
    pub voice_typing_quick_recall_shortcut: String,
    pub voice_typing_context_awareness_enabled: bool,
    pub voice_typing_context_preset: String,
    pub voice_typing_context_rules: Vec<VoiceTypingContextRuleRecord>,
    pub http_server_enabled: bool,
    pub http_server_host: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub http_server_port: i64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub http_server_max_concurrent: i64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub http_server_max_queue_size: i64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub http_server_max_streaming: i64,
    #[serde(
        rename = "httpServerMaxUploadSizeMB",
        alias = "httpServerMaxUploadSizeMb"
    )]
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub http_server_max_upload_size_mb: i64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub http_server_job_ttl_minutes: i64,
    pub http_server_ip_whitelist: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub history_audio_retention_days: Option<i64>,
    pub mcp_enabled: bool,
    pub mcp_permission_mode: String,
    pub mcp_allow_recording: bool,
    pub mcp_allow_transcript_edit: bool,
    pub mcp_allow_destructive: bool,
    pub mcp_allow_settings_update: bool,
    pub mcp_allow_model_management: bool,
    pub mcp_notify_on_mutation: bool,
    pub mcp_audit_log_enabled: bool,
    #[serde(
        default,
        rename = "embyProcessingSettings",
        alias = "emby_processing_settings",
        alias = "embyToolOverrides",
        alias = "emby_tool_overrides",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Unknown>))]
    pub emby_processing_settings: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_auto_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub sync_interval_minutes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_header_pill_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enable_cloud_sync: Option<bool>,
    #[serde(flatten)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub extra: BTreeMap<String, Value>,
}

impl Default for DesktopDeviceConfig {
    fn default() -> Self {
        let context_rules: Vec<VoiceTypingContextRuleRecord> =
            serde_json::from_value(create_default_voice_typing_context_rules()).unwrap_or_default();
        Self {
            font: AppFont::System,
            minimize_to_tray_on_exit: true,
            auto_start: false,
            silent_start: false,
            projects_view_mode: None,
            live_record_shortcut: "Ctrl + Space".to_string(),
            microphone_id: "default".to_string(),
            microphone_boost: None,
            system_audio_device_id: "default".to_string(),
            mute_during_recording: false,
            keep_microphone_active: false,
            ffmpeg_enabled: false,
            ffmpeg_path: String::new(),
            gpu_acceleration: GpuAcceleration::Auto,
            local_model_release_mode: "standard".to_string(),
            keep_live_asr_resident: true,
            game_mode_enabled: false,
            game_mode_process_list: String::new(),
            live_sentence_only: None,
            lock_window: false,
            always_on_top: true,
            start_on_launch: false,
            caption_window_width: 800.0,
            caption_window_x: None,
            caption_window_y: None,
            caption_font_size: 22.0,
            caption_font_color: "#F4F3EF".to_string(),
            caption_translation_font_size: 16.0,
            caption_translation_font_color: "#4EC39D".to_string(),
            caption_background_color: "#1E1E21".to_string(),
            caption_background_opacity: 0.72,
            caption_display_mode: "bilingual".to_string(),
            caption_bilingual_order: "original_first".to_string(),
            caption_display_priority: "translation_main".to_string(),
            caption_text_stroke: false,
            caption_stroke_width: 2.0,
            caption_stroke_color: "#1E1E21".to_string(),
            caption_text_shadow: true,
            caption_text_align: "center".to_string(),
            caption_disappear_delay: 4.0,
            caption_lock_shortcut: "Alt+C".to_string(),
            realtime_translation_enabled: false,
            realtime_translation_source_language: "en".to_string(),
            realtime_translation_target_language: "zh".to_string(),
            realtime_translation_engine: "onnx".to_string(),
            realtime_translation_model_id: None,
            voice_typing_enabled: false,
            voice_typing_shortcut: "Alt+V".to_string(),
            voice_typing_translate_shortcut: None,
            voice_typing_target_language: None,
            voice_typing_mode: VoiceTypingMode::Hold,
            voice_typing_processing_mode: VoiceTypingProcessingMode::Raw,
            voice_typing_sound_enabled: true,
            voice_typing_cjk_spacing_enabled: true,
            voice_typing_polish_prompt: String::new(),
            voice_typing_placement: VoiceTypingPlacement::Caret,
            voice_typing_realtime_preview: true,
            voice_typing_quick_recall_shortcut: "Alt + Shift + H".to_string(),
            voice_typing_context_awareness_enabled: true,
            voice_typing_context_preset: "auto".to_string(),
            voice_typing_context_rules: context_rules,
            http_server_enabled: false,
            http_server_host: DEFAULT_SERVE_HOST.to_string(),
            http_server_port: i64::from(DEFAULT_SERVE_PORT),
            http_server_max_concurrent: DEFAULT_MAX_CONCURRENT as i64,
            http_server_max_queue_size: DEFAULT_MAX_QUEUE_SIZE as i64,
            http_server_max_streaming: DEFAULT_MAX_STREAMING as i64,
            http_server_max_upload_size_mb: DEFAULT_MAX_UPLOAD_SIZE_MB as i64,
            http_server_job_ttl_minutes: DEFAULT_JOB_TTL_MINUTES as i64,
            http_server_ip_whitelist: DEFAULT_SERVE_IP_WHITELIST.to_string(),
            history_audio_retention_days: None,
            mcp_enabled: false,
            mcp_permission_mode: "full".to_string(),
            mcp_allow_recording: true,
            mcp_allow_transcript_edit: true,
            mcp_allow_destructive: false,
            mcp_allow_settings_update: false,
            mcp_allow_model_management: true,
            mcp_notify_on_mutation: true,
            mcp_audit_log_enabled: true,
            emby_processing_settings: None,
            sync_auto_enabled: None,
            sync_interval_minutes: None,
            sync_header_pill_mode: None,
            enable_cloud_sync: None,
            extra: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct AndroidReadingPreferences {
    pub text_size: String,
    pub line_spacing: String,
    pub show_timestamps: bool,
    pub display_mode: String,
}

impl Default for AndroidReadingPreferences {
    fn default() -> Self {
        Self {
            text_size: "standard".to_string(),
            line_spacing: "comfortable".to_string(),
            show_timestamps: true,
            display_mode: "bilingual".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct AndroidDeviceConfig {
    pub pure_black_dark_enabled: bool,
    pub color_source: String,
    pub palette_preset: String,
    pub custom_seed_color_argb: i32,
    pub palette_style: String,
    pub contrast_level: String,
    pub reading_preferences: AndroidReadingPreferences,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignored_update_version_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub history_audio_retention_days: Option<i64>,
    pub local_model_revision: i32,
    pub datastore_migration_version: i32,
}

impl Default for AndroidDeviceConfig {
    fn default() -> Self {
        Self {
            pure_black_dark_enabled: false,
            color_source: "preset".to_string(),
            palette_preset: "terracotta".to_string(),
            custom_seed_color_argb: 0xFF2B638B_u32 as i32,
            palette_style: "tonal_spot".to_string(),
            contrast_level: "standard".to_string(),
            reading_preferences: AndroidReadingPreferences::default(),
            ignored_update_version_code: None,
            history_audio_retention_days: None,
            local_model_revision: 0,
            datastore_migration_version: 0,
        }
    }
}

/// Layer 2: Device-local configuration (never synced, zero plaintext secrets).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct DeviceConfig {
    pub general: GeneralDeviceConfig,
    pub network: NetworkDeviceConfig,
    pub transcription: TranscriptionDeviceConfig,
    pub engine_selections: EngineSelectionsDeviceConfig,
    pub local_models: LocalModelsDeviceConfig,
    pub desktop: DesktopDeviceConfig,
    pub android: AndroidDeviceConfig,
    #[serde(flatten)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct GeneralDevicePatch {
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub app_language: PatchField<AppLanguagePreference>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub theme: PatchField<AppTheme>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub auto_check_updates: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub auto_download_updates: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub log_level: PatchField<AppLogLevel>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct NetworkDevicePatch {
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub network_proxy: PatchField<NetworkProxyConfig>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub github_mirror: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub github_custom_mirror_url: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub huggingface_mirror: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub huggingface_custom_mirror_url: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub metered_download_policy: PatchField<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct TranscriptionDevicePatch {
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub language: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub live_language: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub batch_language: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub enable_timeline: PatchField<bool>,
    #[serde(
        default,
        rename = "enableITN",
        alias = "enableItn",
        skip_serializing_if = "PatchField::is_unchanged"
    )]
    pub enable_itn: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub batch_vad_enabled: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub live_vad_buffer_size: PatchField<f64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub batch_vad_buffer_size: PatchField<f64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub max_concurrent: PatchField<i64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub translation_language: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub llm_request_timeout_seconds: PatchField<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct EngineSelectionsDevicePatch {
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub asr: PatchField<AppAsrSelections>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub llm_active_provider: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<BTreeMap<String, specta_typescript::Unknown>>)
    )]
    pub llm_selections: PatchField<BTreeMap<String, Value>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct LocalModelsDevicePatch {
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub streaming_model_path: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub batch_model_path: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub live_punctuation_model_path: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub live_vad_model_path: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub live_speaker_segmentation_model_path: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub live_speaker_embedding_model_path: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub live_alignment_model_path: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub live_speaker_diarization_enabled: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub batch_punctuation_model_path: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub batch_vad_model_path: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub batch_speaker_segmentation_model_path: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub batch_speaker_embedding_model_path: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub batch_alignment_model_path: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub batch_speaker_diarization_enabled: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub speaker_diarization_sensitivity: PatchField<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct DesktopDevicePatch {
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub font: PatchField<AppFont>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub minimize_to_tray_on_exit: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub auto_start: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub silent_start: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub projects_view_mode: PatchField<ProjectsViewMode>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub live_record_shortcut: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub microphone_id: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub microphone_boost: PatchField<f64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub system_audio_device_id: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub mute_during_recording: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub keep_microphone_active: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub ffmpeg_enabled: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub ffmpeg_path: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub gpu_acceleration: PatchField<GpuAcceleration>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub local_model_release_mode: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub keep_live_asr_resident: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub game_mode_enabled: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub game_mode_process_list: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub live_sentence_only: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub lock_window: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub always_on_top: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub start_on_launch: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_window_width: PatchField<f64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_window_x: PatchField<f64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_window_y: PatchField<f64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_font_size: PatchField<f64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_font_color: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_translation_font_size: PatchField<f64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_translation_font_color: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_background_color: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_background_opacity: PatchField<f64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_display_mode: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_bilingual_order: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_display_priority: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_text_stroke: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_stroke_width: PatchField<f64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_stroke_color: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_text_shadow: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_text_align: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_disappear_delay: PatchField<f64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub caption_lock_shortcut: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub realtime_translation_enabled: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub realtime_translation_source_language: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub realtime_translation_target_language: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub realtime_translation_engine: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub realtime_translation_model_id: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub voice_typing_enabled: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub voice_typing_shortcut: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub voice_typing_translate_shortcut: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub voice_typing_target_language: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub voice_typing_mode: PatchField<VoiceTypingMode>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub voice_typing_processing_mode: PatchField<VoiceTypingProcessingMode>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub voice_typing_sound_enabled: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub voice_typing_cjk_spacing_enabled: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub voice_typing_polish_prompt: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub voice_typing_placement: PatchField<VoiceTypingPlacement>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub voice_typing_realtime_preview: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub voice_typing_quick_recall_shortcut: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub voice_typing_context_awareness_enabled: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub voice_typing_context_preset: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub voice_typing_context_rules: PatchField<Vec<VoiceTypingContextRuleRecord>>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub http_server_enabled: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub http_server_host: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub http_server_port: PatchField<i64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub http_server_max_concurrent: PatchField<i64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub http_server_max_queue_size: PatchField<i64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub http_server_max_streaming: PatchField<i64>,
    #[serde(
        default,
        rename = "httpServerMaxUploadSizeMB",
        alias = "httpServerMaxUploadSizeMb",
        skip_serializing_if = "PatchField::is_unchanged"
    )]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub http_server_max_upload_size_mb: PatchField<i64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub http_server_job_ttl_minutes: PatchField<i64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub http_server_ip_whitelist: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub history_audio_retention_days: PatchField<i64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub mcp_enabled: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub mcp_permission_mode: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub mcp_allow_recording: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub mcp_allow_transcript_edit: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub mcp_allow_destructive: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub mcp_allow_settings_update: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub mcp_allow_model_management: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub mcp_notify_on_mutation: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub mcp_audit_log_enabled: PatchField<bool>,
    #[serde(
        default,
        rename = "embyProcessingSettings",
        alias = "emby_processing_settings",
        alias = "embyToolOverrides",
        alias = "emby_tool_overrides",
        skip_serializing_if = "PatchField::is_unchanged"
    )]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Unknown>))]
    pub emby_processing_settings: PatchField<Value>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub sync_auto_enabled: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub sync_interval_minutes: PatchField<i64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub sync_header_pill_mode: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub enable_cloud_sync: PatchField<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct AndroidReadingPreferencesPatch {
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub text_size: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub line_spacing: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub show_timestamps: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub display_mode: PatchField<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct AndroidDevicePatch {
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub pure_black_dark_enabled: PatchField<bool>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub color_source: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub palette_preset: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub custom_seed_color_argb: PatchField<i32>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub palette_style: PatchField<String>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub contrast_level: PatchField<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading_preferences: Option<AndroidReadingPreferencesPatch>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub ignored_update_version_code: PatchField<i32>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub history_audio_retention_days: PatchField<i64>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub local_model_revision: PatchField<i32>,
    #[serde(default, skip_serializing_if = "PatchField::is_unchanged")]
    pub datastore_migration_version: PatchField<i32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct DeviceConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub general: Option<GeneralDevicePatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<NetworkDevicePatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcription: Option<TranscriptionDevicePatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine_selections: Option<EngineSelectionsDevicePatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_models: Option<LocalModelsDevicePatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop: Option<DesktopDevicePatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub android: Option<AndroidDevicePatch>,
}

impl DeviceConfig {
    pub fn apply_patch(&mut self, patch: &DeviceConfigPatch) -> Result<(), ConfigError> {
        let mut candidate = self.clone();
        if let Some(general) = &patch.general {
            general
                .app_language
                .apply_with_default(&mut candidate.general.app_language, || {
                    AppLanguagePreference::Auto
                });
            general
                .theme
                .apply_with_default(&mut candidate.general.theme, || AppTheme::Auto);
            general
                .auto_check_updates
                .apply_with_default(&mut candidate.general.auto_check_updates, || true);
            general
                .auto_download_updates
                .apply_with_default(&mut candidate.general.auto_download_updates, || true);
            general
                .log_level
                .apply_with_default(&mut candidate.general.log_level, || AppLogLevel::Info);
        }
        if let Some(network) = &patch.network {
            network.network_proxy.apply_with_default(
                &mut candidate.network.network_proxy,
                NetworkProxyConfig::default,
            );
            network
                .github_mirror
                .apply_with_default(&mut candidate.network.github_mirror, || "auto".to_string());
            network
                .github_custom_mirror_url
                .apply_with_default(&mut candidate.network.github_custom_mirror_url, String::new);
            network
                .huggingface_mirror
                .apply_with_default(&mut candidate.network.huggingface_mirror, || {
                    "auto".to_string()
                });
            network.huggingface_custom_mirror_url.apply_with_default(
                &mut candidate.network.huggingface_custom_mirror_url,
                String::new,
            );
            network
                .metered_download_policy
                .apply_with_default(&mut candidate.network.metered_download_policy, || {
                    "ask".to_string()
                });
        }
        if let Some(tx) = &patch.transcription {
            tx.language
                .apply_with_default(&mut candidate.transcription.language, || "auto".to_string());
            tx.live_language
                .apply_option(&mut candidate.transcription.live_language);
            tx.batch_language
                .apply_with_default(&mut candidate.transcription.batch_language, || {
                    "auto".to_string()
                });
            tx.enable_timeline
                .apply_with_default(&mut candidate.transcription.enable_timeline, || false);
            tx.enable_itn
                .apply_with_default(&mut candidate.transcription.enable_itn, || true);
            tx.batch_vad_enabled
                .apply_with_default(&mut candidate.transcription.batch_vad_enabled, || true);
            tx.live_vad_buffer_size
                .apply_with_default(&mut candidate.transcription.live_vad_buffer_size, || 5.0);
            tx.batch_vad_buffer_size
                .apply_with_default(&mut candidate.transcription.batch_vad_buffer_size, || 5.0);
            tx.max_concurrent
                .apply_with_default(&mut candidate.transcription.max_concurrent, || 2);
            tx.translation_language
                .apply_with_default(&mut candidate.transcription.translation_language, || {
                    "zh".to_string()
                });
            tx.llm_request_timeout_seconds
                .apply_option(&mut candidate.transcription.llm_request_timeout_seconds);
        }
        if let Some(sel) = &patch.engine_selections {
            sel.asr.apply_with_default(
                &mut candidate.engine_selections.asr,
                AppAsrSelections::default,
            );
            sel.llm_active_provider
                .apply_option(&mut candidate.engine_selections.llm_active_provider);
            sel.llm_selections.apply_with_default(
                &mut candidate.engine_selections.llm_selections,
                BTreeMap::new,
            );
        }
        if let Some(local_models) = &patch.local_models {
            apply_local_models_patch(&mut candidate.local_models, local_models);
        }
        if let Some(desktop) = &patch.desktop {
            apply_desktop_patch(&mut candidate.desktop, desktop);
        }
        if let Some(android) = &patch.android {
            apply_android_patch(&mut candidate.android, android);
        }
        candidate.normalize_and_validate()?;
        *self = candidate;
        Ok(())
    }

    pub fn normalize_and_validate(&mut self) -> Result<(), ConfigError> {
        strip_secret_keys_from_map(&mut self.extra);
        strip_secret_keys_from_map(&mut self.desktop.extra);
        for val in self.engine_selections.llm_selections.values_mut() {
            strip_secret_keys_from_value(val, false);
        }
        if let Some(emby_settings) = self.desktop.emby_processing_settings.as_mut() {
            strip_secret_keys_from_value(emby_settings, false);
        }
        self.extra.remove("httpServerApiKey");
        self.extra.remove("http_server_api_key");
        self.desktop.extra.remove("httpServerApiKey");
        self.desktop.extra.remove("http_server_api_key");

        if !self.transcription.live_vad_buffer_size.is_finite()
            || self.transcription.live_vad_buffer_size <= 0.0
        {
            self.transcription.live_vad_buffer_size = 5.0;
        }
        if !self.transcription.batch_vad_buffer_size.is_finite()
            || self.transcription.batch_vad_buffer_size <= 0.0
        {
            self.transcription.batch_vad_buffer_size = 5.0;
        }
        if self
            .transcription
            .llm_request_timeout_seconds
            .is_some_and(|v| !v.is_finite() || v <= 0.0)
        {
            self.transcription.llm_request_timeout_seconds = None;
        }
        if self
            .desktop
            .microphone_boost
            .is_some_and(|v| !v.is_finite())
        {
            self.desktop.microphone_boost = None;
        }
        if self
            .desktop
            .history_audio_retention_days
            .is_some_and(|v| v < 0)
        {
            self.desktop.history_audio_retention_days = None;
        }
        if self
            .android
            .history_audio_retention_days
            .is_some_and(|v| v < 0)
        {
            self.android.history_audio_retention_days = None;
        }
        if !self.desktop.caption_window_width.is_finite() {
            self.desktop.caption_window_width = 800.0;
        }
        if self
            .desktop
            .caption_window_x
            .is_some_and(|v| !v.is_finite())
        {
            self.desktop.caption_window_x = None;
        }
        if self
            .desktop
            .caption_window_y
            .is_some_and(|v| !v.is_finite())
        {
            self.desktop.caption_window_y = None;
        }
        if !self.desktop.caption_font_size.is_finite() {
            self.desktop.caption_font_size = 22.0;
        }
        if !self.desktop.caption_translation_font_size.is_finite() {
            self.desktop.caption_translation_font_size = 16.0;
        }
        if !self.desktop.caption_background_opacity.is_finite() {
            self.desktop.caption_background_opacity = 0.72;
        }
        if !self.desktop.caption_stroke_width.is_finite() {
            self.desktop.caption_stroke_width = 2.0;
        }
        if !self.desktop.caption_disappear_delay.is_finite() {
            self.desktop.caption_disappear_delay = 4.0;
        }
        if self.transcription.max_concurrent < 1 {
            self.transcription.max_concurrent = 2;
        }
        if self.transcription.language.trim().is_empty() {
            self.transcription.language = "auto".to_string();
        }
        if self.transcription.batch_language.trim().is_empty() {
            self.transcription.batch_language = self.transcription.language.clone();
        }
        if self.transcription.translation_language.trim().is_empty() {
            self.transcription.translation_language = "zh".to_string();
        }
        if self.desktop.http_server_host.trim().is_empty() {
            self.desktop.http_server_host = DEFAULT_SERVE_HOST.to_string();
        }
        if !(1..=65535).contains(&self.desktop.http_server_port) {
            self.desktop.http_server_port = i64::from(DEFAULT_SERVE_PORT);
        }
        if self.desktop.http_server_max_concurrent < 1 {
            self.desktop.http_server_max_concurrent = DEFAULT_MAX_CONCURRENT as i64;
        }
        if self.desktop.http_server_max_queue_size < 1 {
            self.desktop.http_server_max_queue_size = DEFAULT_MAX_QUEUE_SIZE as i64;
        }
        if self.desktop.http_server_max_upload_size_mb < 1 {
            self.desktop.http_server_max_upload_size_mb = DEFAULT_MAX_UPLOAD_SIZE_MB as i64;
        }
        if self.desktop.http_server_job_ttl_minutes < 1 {
            self.desktop.http_server_job_ttl_minutes = DEFAULT_JOB_TTL_MINUTES as i64;
        }
        if self.desktop.http_server_max_streaming < 1 {
            self.desktop.http_server_max_streaming = DEFAULT_MAX_STREAMING as i64;
        }
        if self.desktop.http_server_ip_whitelist.trim().is_empty() {
            self.desktop.http_server_ip_whitelist = DEFAULT_SERVE_IP_WHITELIST.to_string();
        }
        Ok(())
    }

    pub fn startup_projection(&self) -> AppConfigStartupProjection {
        AppConfigStartupProjection {
            http_server_enabled: self.desktop.http_server_enabled,
            host: self.desktop.http_server_host.clone(),
            port: self.desktop.http_server_port,
            // Zero plaintext API keys in config tables or projections;
            // ApiServerController loads the key from LocalCredentialStorePort.
            api_key: String::new(),
            max_concurrent: self.desktop.http_server_max_concurrent,
            max_queue_size: self.desktop.http_server_max_queue_size,
            max_upload_size_mb: self.desktop.http_server_max_upload_size_mb,
            job_ttl_minutes: self.desktop.http_server_job_ttl_minutes,
            max_streaming: self.desktop.http_server_max_streaming,
            ip_whitelist: self.desktop.http_server_ip_whitelist.clone(),
            gpu_acceleration: gpu_acceleration_wire(self.desktop.gpu_acceleration).to_string(),
        }
    }
}

pub(crate) fn merge_missing_extra(
    target: &mut BTreeMap<String, Value>,
    previous: &BTreeMap<String, Value>,
) {
    for (key, value) in previous {
        target.entry(key.clone()).or_insert_with(|| value.clone());
    }
    target.retain(|_, v| !v.is_null());
}

fn apply_local_models_patch(target: &mut LocalModelsDeviceConfig, patch: &LocalModelsDevicePatch) {
    patch
        .streaming_model_path
        .apply_with_default(&mut target.streaming_model_path, String::new);
    patch
        .batch_model_path
        .apply_with_default(&mut target.batch_model_path, String::new);
    patch
        .live_punctuation_model_path
        .apply_with_default(&mut target.live_punctuation_model_path, String::new);
    patch
        .live_vad_model_path
        .apply_with_default(&mut target.live_vad_model_path, String::new);
    patch
        .live_speaker_segmentation_model_path
        .apply_with_default(
            &mut target.live_speaker_segmentation_model_path,
            String::new,
        );
    patch
        .live_speaker_embedding_model_path
        .apply_with_default(&mut target.live_speaker_embedding_model_path, String::new);
    patch
        .live_alignment_model_path
        .apply_with_default(&mut target.live_alignment_model_path, String::new);
    patch
        .live_speaker_diarization_enabled
        .apply_with_default(&mut target.live_speaker_diarization_enabled, || false);
    patch
        .batch_punctuation_model_path
        .apply_with_default(&mut target.batch_punctuation_model_path, String::new);
    patch
        .batch_vad_model_path
        .apply_with_default(&mut target.batch_vad_model_path, String::new);
    patch
        .batch_speaker_segmentation_model_path
        .apply_with_default(
            &mut target.batch_speaker_segmentation_model_path,
            String::new,
        );
    patch
        .batch_speaker_embedding_model_path
        .apply_with_default(&mut target.batch_speaker_embedding_model_path, String::new);
    patch
        .batch_alignment_model_path
        .apply_with_default(&mut target.batch_alignment_model_path, String::new);
    patch
        .batch_speaker_diarization_enabled
        .apply_with_default(&mut target.batch_speaker_diarization_enabled, || false);
    patch
        .speaker_diarization_sensitivity
        .apply_with_default(&mut target.speaker_diarization_sensitivity, || {
            "balanced".to_string()
        });
}

fn apply_desktop_patch(target: &mut DesktopDeviceConfig, patch: &DesktopDevicePatch) {
    patch
        .font
        .apply_with_default(&mut target.font, || AppFont::System);
    patch
        .minimize_to_tray_on_exit
        .apply_with_default(&mut target.minimize_to_tray_on_exit, || true);
    patch
        .auto_start
        .apply_with_default(&mut target.auto_start, || false);
    patch
        .silent_start
        .apply_with_default(&mut target.silent_start, || false);
    patch
        .projects_view_mode
        .apply_option(&mut target.projects_view_mode);
    patch
        .live_record_shortcut
        .apply_with_default(&mut target.live_record_shortcut, || {
            "Ctrl + Space".to_string()
        });
    patch
        .microphone_id
        .apply_with_default(&mut target.microphone_id, || "default".to_string());
    patch
        .microphone_boost
        .apply_option(&mut target.microphone_boost);
    patch
        .system_audio_device_id
        .apply_with_default(&mut target.system_audio_device_id, || "default".to_string());
    patch
        .mute_during_recording
        .apply_with_default(&mut target.mute_during_recording, || false);
    patch
        .keep_microphone_active
        .apply_with_default(&mut target.keep_microphone_active, || false);
    patch
        .ffmpeg_enabled
        .apply_with_default(&mut target.ffmpeg_enabled, || false);
    patch
        .ffmpeg_path
        .apply_with_default(&mut target.ffmpeg_path, String::new);
    patch
        .gpu_acceleration
        .apply_with_default(&mut target.gpu_acceleration, || GpuAcceleration::Auto);
    patch
        .local_model_release_mode
        .apply_with_default(&mut target.local_model_release_mode, || {
            "standard".to_string()
        });
    patch
        .keep_live_asr_resident
        .apply_with_default(&mut target.keep_live_asr_resident, || true);
    patch
        .game_mode_enabled
        .apply_with_default(&mut target.game_mode_enabled, || false);
    patch
        .game_mode_process_list
        .apply_with_default(&mut target.game_mode_process_list, String::new);
    patch
        .live_sentence_only
        .apply_option(&mut target.live_sentence_only);
    patch
        .lock_window
        .apply_with_default(&mut target.lock_window, || false);
    patch
        .always_on_top
        .apply_with_default(&mut target.always_on_top, || true);
    patch
        .start_on_launch
        .apply_with_default(&mut target.start_on_launch, || false);
    patch
        .caption_window_width
        .apply_with_default(&mut target.caption_window_width, || 800.0);
    patch
        .caption_window_x
        .apply_option(&mut target.caption_window_x);
    patch
        .caption_window_y
        .apply_option(&mut target.caption_window_y);
    patch
        .caption_font_size
        .apply_with_default(&mut target.caption_font_size, || 22.0);
    patch
        .caption_font_color
        .apply_with_default(&mut target.caption_font_color, || "#F4F3EF".to_string());
    patch
        .caption_translation_font_size
        .apply_with_default(&mut target.caption_translation_font_size, || 16.0);
    patch
        .caption_translation_font_color
        .apply_with_default(&mut target.caption_translation_font_color, || {
            "#4EC39D".to_string()
        });
    patch
        .caption_background_color
        .apply_with_default(&mut target.caption_background_color, || {
            "#1E1E21".to_string()
        });
    patch
        .caption_background_opacity
        .apply_with_default(&mut target.caption_background_opacity, || 0.72);
    patch
        .caption_display_mode
        .apply_with_default(&mut target.caption_display_mode, || "bilingual".to_string());
    patch
        .caption_bilingual_order
        .apply_with_default(&mut target.caption_bilingual_order, || {
            "original_first".to_string()
        });
    patch
        .caption_display_priority
        .apply_with_default(&mut target.caption_display_priority, || {
            "translation_main".to_string()
        });
    patch
        .caption_text_stroke
        .apply_with_default(&mut target.caption_text_stroke, || false);
    patch
        .caption_stroke_width
        .apply_with_default(&mut target.caption_stroke_width, || 2.0);
    patch
        .caption_stroke_color
        .apply_with_default(&mut target.caption_stroke_color, || "#1E1E21".to_string());
    patch
        .caption_text_shadow
        .apply_with_default(&mut target.caption_text_shadow, || true);
    patch
        .caption_text_align
        .apply_with_default(&mut target.caption_text_align, || "center".to_string());
    patch
        .caption_disappear_delay
        .apply_with_default(&mut target.caption_disappear_delay, || 4.0);
    patch
        .caption_lock_shortcut
        .apply_with_default(&mut target.caption_lock_shortcut, || "Alt+C".to_string());
    patch
        .realtime_translation_enabled
        .apply_with_default(&mut target.realtime_translation_enabled, || false);
    patch
        .realtime_translation_source_language
        .apply_with_default(&mut target.realtime_translation_source_language, || {
            "en".to_string()
        });
    patch
        .realtime_translation_target_language
        .apply_with_default(&mut target.realtime_translation_target_language, || {
            "zh".to_string()
        });
    patch
        .realtime_translation_engine
        .apply_with_default(&mut target.realtime_translation_engine, || {
            "onnx".to_string()
        });
    patch
        .realtime_translation_model_id
        .apply_option(&mut target.realtime_translation_model_id);
    patch
        .voice_typing_enabled
        .apply_with_default(&mut target.voice_typing_enabled, || false);
    patch
        .voice_typing_shortcut
        .apply_with_default(&mut target.voice_typing_shortcut, || "Alt+V".to_string());
    patch
        .voice_typing_translate_shortcut
        .apply_option(&mut target.voice_typing_translate_shortcut);
    patch
        .voice_typing_target_language
        .apply_option(&mut target.voice_typing_target_language);
    patch
        .voice_typing_mode
        .apply_with_default(&mut target.voice_typing_mode, || VoiceTypingMode::Hold);
    patch
        .voice_typing_processing_mode
        .apply_with_default(&mut target.voice_typing_processing_mode, || {
            VoiceTypingProcessingMode::Raw
        });
    patch
        .voice_typing_sound_enabled
        .apply_with_default(&mut target.voice_typing_sound_enabled, || true);
    patch
        .voice_typing_cjk_spacing_enabled
        .apply_with_default(&mut target.voice_typing_cjk_spacing_enabled, || true);
    patch
        .voice_typing_polish_prompt
        .apply_with_default(&mut target.voice_typing_polish_prompt, String::new);
    patch
        .voice_typing_placement
        .apply_with_default(&mut target.voice_typing_placement, || {
            VoiceTypingPlacement::Caret
        });
    patch
        .voice_typing_realtime_preview
        .apply_with_default(&mut target.voice_typing_realtime_preview, || true);
    patch
        .voice_typing_quick_recall_shortcut
        .apply_with_default(&mut target.voice_typing_quick_recall_shortcut, || {
            "Alt + Shift + H".to_string()
        });
    patch
        .voice_typing_context_awareness_enabled
        .apply_with_default(&mut target.voice_typing_context_awareness_enabled, || true);
    patch
        .voice_typing_context_preset
        .apply_with_default(&mut target.voice_typing_context_preset, || {
            "auto".to_string()
        });
    patch
        .voice_typing_context_rules
        .apply_with_default(&mut target.voice_typing_context_rules, || {
            serde_json::from_value(create_default_voice_typing_context_rules()).unwrap_or_default()
        });
    patch
        .http_server_enabled
        .apply_with_default(&mut target.http_server_enabled, || false);
    patch
        .http_server_host
        .apply_with_default(&mut target.http_server_host, || {
            DEFAULT_SERVE_HOST.to_string()
        });
    patch
        .http_server_port
        .apply_with_default(&mut target.http_server_port, || {
            i64::from(DEFAULT_SERVE_PORT)
        });
    patch
        .http_server_max_concurrent
        .apply_with_default(&mut target.http_server_max_concurrent, || {
            DEFAULT_MAX_CONCURRENT as i64
        });
    patch
        .http_server_max_queue_size
        .apply_with_default(&mut target.http_server_max_queue_size, || {
            DEFAULT_MAX_QUEUE_SIZE as i64
        });
    patch
        .http_server_max_streaming
        .apply_with_default(&mut target.http_server_max_streaming, || {
            DEFAULT_MAX_STREAMING as i64
        });
    patch
        .http_server_max_upload_size_mb
        .apply_with_default(&mut target.http_server_max_upload_size_mb, || {
            DEFAULT_MAX_UPLOAD_SIZE_MB as i64
        });
    patch
        .http_server_job_ttl_minutes
        .apply_with_default(&mut target.http_server_job_ttl_minutes, || {
            DEFAULT_JOB_TTL_MINUTES as i64
        });
    patch
        .http_server_ip_whitelist
        .apply_with_default(&mut target.http_server_ip_whitelist, || {
            DEFAULT_SERVE_IP_WHITELIST.to_string()
        });
    patch
        .history_audio_retention_days
        .apply_option(&mut target.history_audio_retention_days);
    patch
        .mcp_enabled
        .apply_with_default(&mut target.mcp_enabled, || false);
    patch
        .mcp_permission_mode
        .apply_with_default(&mut target.mcp_permission_mode, || "full".to_string());
    patch
        .mcp_allow_recording
        .apply_with_default(&mut target.mcp_allow_recording, || true);
    patch
        .mcp_allow_transcript_edit
        .apply_with_default(&mut target.mcp_allow_transcript_edit, || true);
    patch
        .mcp_allow_destructive
        .apply_with_default(&mut target.mcp_allow_destructive, || false);
    patch
        .mcp_allow_settings_update
        .apply_with_default(&mut target.mcp_allow_settings_update, || false);
    patch
        .mcp_allow_model_management
        .apply_with_default(&mut target.mcp_allow_model_management, || true);
    patch
        .mcp_notify_on_mutation
        .apply_with_default(&mut target.mcp_notify_on_mutation, || true);
    patch
        .mcp_audit_log_enabled
        .apply_with_default(&mut target.mcp_audit_log_enabled, || true);
    patch
        .emby_processing_settings
        .apply_option(&mut target.emby_processing_settings);
    patch
        .sync_auto_enabled
        .apply_option(&mut target.sync_auto_enabled);
    patch
        .sync_interval_minutes
        .apply_option(&mut target.sync_interval_minutes);
    patch
        .sync_header_pill_mode
        .apply_option(&mut target.sync_header_pill_mode);
    patch
        .enable_cloud_sync
        .apply_option(&mut target.enable_cloud_sync);
}

fn apply_android_patch(target: &mut AndroidDeviceConfig, patch: &AndroidDevicePatch) {
    let defaults = AndroidDeviceConfig::default();
    patch
        .pure_black_dark_enabled
        .apply_with_default(&mut target.pure_black_dark_enabled, || {
            defaults.pure_black_dark_enabled
        });
    patch
        .color_source
        .apply_with_default(&mut target.color_source, || defaults.color_source.clone());
    patch
        .palette_preset
        .apply_with_default(&mut target.palette_preset, || {
            defaults.palette_preset.clone()
        });
    patch
        .custom_seed_color_argb
        .apply_with_default(&mut target.custom_seed_color_argb, || {
            defaults.custom_seed_color_argb
        });
    patch
        .palette_style
        .apply_with_default(&mut target.palette_style, || defaults.palette_style.clone());
    patch
        .contrast_level
        .apply_with_default(&mut target.contrast_level, || {
            defaults.contrast_level.clone()
        });
    if let Some(reading) = &patch.reading_preferences {
        let reading_defaults = AndroidReadingPreferences::default();
        reading
            .text_size
            .apply_with_default(&mut target.reading_preferences.text_size, || {
                reading_defaults.text_size.clone()
            });
        reading
            .line_spacing
            .apply_with_default(&mut target.reading_preferences.line_spacing, || {
                reading_defaults.line_spacing.clone()
            });
        reading
            .show_timestamps
            .apply_with_default(&mut target.reading_preferences.show_timestamps, || {
                reading_defaults.show_timestamps
            });
        reading
            .display_mode
            .apply_with_default(&mut target.reading_preferences.display_mode, || {
                reading_defaults.display_mode.clone()
            });
    }
    patch
        .ignored_update_version_code
        .apply_option(&mut target.ignored_update_version_code);
    patch
        .history_audio_retention_days
        .apply_option(&mut target.history_audio_retention_days);
    patch
        .local_model_revision
        .apply_with_default(&mut target.local_model_revision, || {
            defaults.local_model_revision
        });
    patch
        .datastore_migration_version
        .apply_with_default(&mut target.datastore_migration_version, || {
            defaults.datastore_migration_version
        });
}

fn gpu_acceleration_wire(mode: GpuAcceleration) -> &'static str {
    match mode {
        GpuAcceleration::Auto => DEFAULT_GPU_ACCELERATION,
        GpuAcceleration::Cpu => "cpu",
        GpuAcceleration::Vulkan => "vulkan",
        GpuAcceleration::Metal => "metal",
        GpuAcceleration::Cuda => "cuda",
    }
}

pub(crate) fn normalize_id_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(trimmed)
        && let Some(inner) = obj
            .get("Builtin")
            .or_else(|| obj.get("Custom"))
            .and_then(Value::as_str)
    {
        let inner = inner.trim();
        return if inner.is_empty() {
            None
        } else {
            Some(inner.to_string())
        };
    }
    Some(trimmed.to_string())
}

pub fn unwrap_app_config_payload(raw: &Value) -> &Value {
    raw.get("sona-config")
        .filter(|v| v.is_object())
        .or_else(|| raw.get("sona_config").filter(|v| v.is_object()))
        .or_else(|| raw.get("config").filter(|v| v.is_object()))
        .unwrap_or(raw)
}

pub(crate) fn unwrap_app_config_payload_mut(raw: &mut Value) -> &mut Value {
    let key = if raw.get("sona-config").is_some_and(Value::is_object) {
        Some("sona-config")
    } else if raw.get("sona_config").is_some_and(Value::is_object) {
        Some("sona_config")
    } else if raw.get("config").is_some_and(Value::is_object) {
        Some("config")
    } else {
        None
    };
    match key {
        Some(k) => raw.get_mut(k).expect("checked object"),
        None => raw,
    }
}

/// Splits a legacy flat `app_config` JSON (or a layered `{ "portable": ..., "device": ... }` archive)
/// into normalized `(PortableConfig, DeviceConfig)` with ALL plaintext credentials stripped.
pub fn split_flat_app_config(raw: &Value) -> Result<(PortableConfig, DeviceConfig), ConfigError> {
    let payload = unwrap_app_config_payload(raw);
    let Some(obj) = payload.as_object() else {
        return Err(ConfigError::Validation {
            field: "appConfig".to_string(),
            reason: "App config payload must be a JSON object.".to_string(),
        });
    };

    if obj.get("portable").is_some_and(Value::is_object)
        || obj.get("device").is_some_and(Value::is_object)
    {
        let mut portable: PortableConfig = obj
            .get("portable")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(ConfigError::Json)?
            .unwrap_or_default();
        let mut device: DeviceConfig = obj
            .get("device")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(ConfigError::Json)?
            .unwrap_or_default();
        portable.normalize_and_validate()?;
        device.normalize_and_validate()?;
        return Ok((portable, device));
    }

    // Parse via the existing tolerant `AppConfig` schema after stripping secret fields
    // and handling a couple of historical aliases.
    // `strip_secret_keys_from_flat_app_config` preserves `networkProxy` (proxy auth is not
    // stored in `LocalCredentialStorePort`) and id-map entries such as `asr.providers.online`.
    let mut sanitized = Value::Object(obj.clone());
    strip_secret_keys_from_flat_app_config(&mut sanitized);
    if let Some(map) = sanitized.as_object_mut() {
        // Flatten any legacy {"Builtin": id} / {"Custom": id} template/preset values.
        for key in ["summaryTemplateId", "polishPresetId"] {
            if let Some(val) = map.get(key).cloned()
                && let Some(obj_val) = val.as_object()
                && let Some(id) = obj_val
                    .get("Builtin")
                    .or_else(|| obj_val.get("Custom"))
                    .and_then(Value::as_str)
            {
                map.insert(key.to_string(), Value::String(id.to_string()));
            }
        }
        // Carry legacy `vadBufferSize` / `vadBuffer` if specialized live/batch sizes are absent.
        if let Some(legacy_vad) = map
            .get("vadBufferSize")
            .or_else(|| map.get("vadBuffer"))
            .and_then(Value::as_f64)
        {
            map.entry("liveVadBufferSize".to_string())
                .or_insert_with(|| json!(legacy_vad));
            map.entry("batchVadBufferSize".to_string())
                .or_insert_with(|| json!(legacy_vad));
        }
        // Drop Library-layer keys before strict AppConfig deserialization so unmigrated
        // legacy array entries (e.g. textReplacements without ids) don't block splitting.
        for library_key in [
            "summaryCustomTemplates",
            "polishCustomPresets",
            "textReplacementSets",
            "hotwordSets",
            "polishKeywordSets",
            "speakerProfiles",
            "hotwords",
            "textReplacements",
        ] {
            map.remove(library_key);
        }
    }

    let typed: AppConfig = serde_json::from_value(sanitized.clone()).map_err(ConfigError::Json)?;

    let mut portable = PortableConfig::default();
    if let Some(asr) = &typed.asr
        && let Some(providers) = &asr.providers
    {
        let providers_val = serde_json::to_value(providers).map_err(ConfigError::Json)?;
        portable.asr_providers =
            serde_json::from_value(providers_val).map_err(ConfigError::Json)?;
        for (legacy_key, canonical_id) in [
            ("volcengineDoubao", "volcengine-doubao"),
            ("volcengine_doubao", "volcengine-doubao"),
            ("groqWhisper", "groq-whisper"),
            ("groq_whisper", "groq-whisper"),
        ] {
            if let Some(legacy_val) = portable.asr_providers.extra.remove(legacy_key)
                && !portable.asr_providers.online.contains_key(canonical_id)
                && let Ok(parsed_provider) =
                    serde_json::from_value::<OnlineAsrProviderPortableConfig>(legacy_val)
            {
                portable
                    .asr_providers
                    .online
                    .insert(canonical_id.to_string(), parsed_provider);
            }
        }
    }

    if let Some(llm_val) = &typed.llm_settings
        && let Some(llm_obj) = llm_val.as_object()
    {
        let mut catalog_obj = Map::new();
        for (key, val) in llm_obj {
            if matches!(key.as_str(), "activeProvider" | "selections") {
                continue;
            }
            if matches!(key.as_str(), "providers" | "models" | "modelOrder") && val.is_null() {
                continue;
            }
            catalog_obj.insert(key.clone(), val.clone());
        }
        if !catalog_obj.is_empty() {
            portable.llm_catalog =
                serde_json::from_value(Value::Object(catalog_obj)).map_err(ConfigError::Json)?;
        }
    }

    if let Some(v) = typed.summary_enabled {
        portable.text_processing.summary_enabled = v;
    }
    if let Some(v) = typed.summary_template_id {
        portable.text_processing.summary_template_id = v;
    }
    if let Some(v) = typed.polish_preset_id {
        portable.text_processing.polish_preset_id = v;
    }
    if let Some(v) = typed.polish_keywords {
        portable.text_processing.polish_keywords = v;
    }
    portable.text_processing.polish_context = typed.polish_context;
    portable.text_processing.polish_scenario = typed.polish_scenario;

    if let Some(servers) = typed.media_servers {
        portable.media_servers.servers = servers
            .into_iter()
            .filter_map(|server| {
                let id = server.id.trim().to_string();
                let url = server.server_url.trim().to_string();
                if id.is_empty() || url.is_empty() {
                    return None;
                }
                Some(MediaServerMetadata {
                    id,
                    name: server.name,
                    server_type: server.server_type,
                    server_url: url,
                    username: server.username,
                    admin_user_id: server.admin_user_id,
                    allow_invalid_certs: server.allow_invalid_certs,
                    stream_mode: server.stream_mode,
                    created_at: server.created_at,
                    updated_at: server.updated_at,
                })
            })
            .collect();
    } else if let Some(emby_url) = typed.emby_server_url.filter(|s| !s.trim().is_empty()) {
        portable.media_servers.servers.push(MediaServerMetadata {
            id: "default-emby".to_string(),
            name: "Emby".to_string(),
            server_type: MediaServerType::Emby,
            server_url: emby_url.trim().to_string(),
            username: typed.emby_username.clone(),
            admin_user_id: typed.emby_admin_user_id.clone(),
            allow_invalid_certs: typed.emby_allow_invalid_certs.unwrap_or(false),
            stream_mode: MediaServerStreamMode::default(),
            created_at: 0,
            updated_at: 0,
        });
        portable.media_servers.active_media_server_id = Some("default-emby".to_string());
    }
    if typed.active_media_server_id.is_some() {
        portable.media_servers.active_media_server_id = typed.active_media_server_id;
    }
    if let Some(dict) = typed.extra.get("dictionaryContent").and_then(Value::as_str) {
        portable.dictionary_content = dict.to_string();
    }

    let mut device = DeviceConfig::default();
    if let Some(v) = typed.app_language {
        device.general.app_language = v;
    }
    if let Some(v) = typed.theme {
        device.general.theme = v;
    }
    if let Some(v) = typed.auto_check_updates {
        device.general.auto_check_updates = v;
    }
    if let Some(v) = typed.auto_download_updates {
        device.general.auto_download_updates = v;
    }
    if let Some(v) = typed.log_level {
        device.general.log_level = v;
    }

    if let Some(legacy_mirror) = typed.model_download_mirror.as_deref() {
        let prefs = crate::network::MirrorPreferences::from_legacy_mirror(legacy_mirror);
        if typed.github_mirror.is_none() {
            device.network.github_mirror = prefs.github_mirror.as_str().to_string();
        }
        if typed.huggingface_mirror.is_none() {
            device.network.huggingface_mirror = prefs.huggingface_mirror.as_str().to_string();
        }
    }
    if let Some(v) = typed.network_proxy {
        device.network.network_proxy = v;
    }
    if let Some(v) = typed.github_mirror {
        device.network.github_mirror = v;
    }
    if let Some(v) = typed.github_custom_mirror_url {
        device.network.github_custom_mirror_url = v;
    }
    if let Some(v) = typed.huggingface_mirror {
        device.network.huggingface_mirror = v;
    }
    if let Some(v) = typed.huggingface_custom_mirror_url {
        device.network.huggingface_custom_mirror_url = v;
    }
    if let Some(v) = typed.metered_download_policy {
        device.network.metered_download_policy = v;
    }

    if let Some(v) = typed.language {
        device.transcription.language = v;
    }
    device.transcription.live_language = typed.live_language;
    if let Some(v) = typed.batch_language {
        device.transcription.batch_language = v;
    }
    if let Some(v) = typed.enable_timeline {
        device.transcription.enable_timeline = v;
    }
    if let Some(v) = typed.enable_itn {
        device.transcription.enable_itn = v;
    }
    if let Some(v) = typed.batch_vad_enabled {
        device.transcription.batch_vad_enabled = v;
    }
    if let Some(v) = typed.live_vad_buffer_size {
        device.transcription.live_vad_buffer_size = v;
    }
    if let Some(v) = typed.batch_vad_buffer_size {
        device.transcription.batch_vad_buffer_size = v;
    }
    if let Some(v) = typed.max_concurrent {
        device.transcription.max_concurrent = v;
    }
    if let Some(v) = typed.translation_language {
        device.transcription.translation_language = v;
    }
    device.transcription.llm_request_timeout_seconds = typed.llm_request_timeout_seconds;

    if let Some(asr) = typed.asr {
        device.engine_selections.asr = asr.selections;
    }
    if let Some(llm_val) = &typed.llm_settings
        && let Some(llm_obj) = llm_val.as_object()
    {
        device.engine_selections.llm_active_provider = llm_obj
            .get("activeProvider")
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(sels) = llm_obj.get("selections").and_then(Value::as_object) {
            device.engine_selections.llm_selections =
                sels.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        }
    }

    if let Some(v) = typed.streaming_model_path {
        device.local_models.streaming_model_path = v;
    }
    if let Some(v) = typed.batch_model_path {
        device.local_models.batch_model_path = v;
    }
    if let Some(v) = typed.live_punctuation_model_path {
        device.local_models.live_punctuation_model_path = v;
    }
    if let Some(v) = typed.live_vad_model_path {
        device.local_models.live_vad_model_path = v;
    }
    if let Some(v) = typed.live_speaker_segmentation_model_path {
        device.local_models.live_speaker_segmentation_model_path = v;
    }
    if let Some(v) = typed.live_speaker_embedding_model_path {
        device.local_models.live_speaker_embedding_model_path = v;
    }
    if let Some(v) = typed.live_alignment_model_path {
        device.local_models.live_alignment_model_path = v;
    }
    if let Some(v) = typed.live_speaker_diarization_enabled {
        device.local_models.live_speaker_diarization_enabled = v;
    }
    if let Some(v) = typed.batch_punctuation_model_path {
        device.local_models.batch_punctuation_model_path = v;
    }
    if let Some(v) = typed.batch_vad_model_path {
        device.local_models.batch_vad_model_path = v;
    }
    if let Some(v) = typed.batch_speaker_segmentation_model_path {
        device.local_models.batch_speaker_segmentation_model_path = v;
    }
    if let Some(v) = typed.batch_speaker_embedding_model_path {
        device.local_models.batch_speaker_embedding_model_path = v;
    }
    if let Some(v) = typed.batch_alignment_model_path {
        device.local_models.batch_alignment_model_path = v;
    }
    if let Some(v) = typed.batch_speaker_diarization_enabled {
        device.local_models.batch_speaker_diarization_enabled = v;
    }
    if let Some(v) = typed.speaker_diarization_sensitivity {
        device.local_models.speaker_diarization_sensitivity = v;
    }

    if let Some(v) = typed.font {
        device.desktop.font = v;
    }
    if let Some(v) = typed.minimize_to_tray_on_exit {
        device.desktop.minimize_to_tray_on_exit = v;
    }
    if let Some(v) = typed.auto_start {
        device.desktop.auto_start = v;
    }
    if let Some(v) = typed.silent_start {
        device.desktop.silent_start = v;
    }
    device.desktop.projects_view_mode = typed.projects_view_mode;
    if let Some(v) = typed.live_record_shortcut {
        device.desktop.live_record_shortcut = v;
    }
    if let Some(v) = typed.microphone_id {
        device.desktop.microphone_id = v;
    }
    device.desktop.microphone_boost = typed.microphone_boost;
    if let Some(v) = typed.system_audio_device_id {
        device.desktop.system_audio_device_id = v;
    }
    if let Some(v) = typed.mute_during_recording {
        device.desktop.mute_during_recording = v;
    }
    if let Some(v) = typed.keep_microphone_active {
        device.desktop.keep_microphone_active = v;
    }
    if let Some(v) = typed.ffmpeg_enabled {
        device.desktop.ffmpeg_enabled = v;
    }
    if let Some(v) = typed.ffmpeg_path {
        device.desktop.ffmpeg_path = v;
    }
    if let Some(v) = typed.gpu_acceleration {
        device.desktop.gpu_acceleration = v;
    }
    if let Some(v) = typed.lock_window {
        device.desktop.lock_window = v;
    }
    if let Some(v) = typed.always_on_top {
        device.desktop.always_on_top = v;
    }
    if let Some(v) = typed.start_on_launch {
        device.desktop.start_on_launch = v;
    }
    if let Some(v) = typed.caption_window_width {
        device.desktop.caption_window_width = v;
    }
    device.desktop.caption_window_x = typed.caption_window_x;
    device.desktop.caption_window_y = typed.caption_window_y;
    if let Some(v) = typed.caption_font_size {
        device.desktop.caption_font_size = v;
    }
    if let Some(v) = typed.caption_font_color {
        device.desktop.caption_font_color = v;
    }
    if let Some(v) = typed.caption_translation_font_size {
        device.desktop.caption_translation_font_size = v;
    }
    if let Some(v) = typed.caption_translation_font_color {
        device.desktop.caption_translation_font_color = v;
    }
    if let Some(v) = typed.caption_background_color {
        device.desktop.caption_background_color = v;
    }
    if let Some(v) = typed.caption_background_opacity {
        device.desktop.caption_background_opacity = v;
    }
    if let Some(v) = typed.caption_display_mode {
        device.desktop.caption_display_mode = v;
    }
    if let Some(v) = typed.caption_bilingual_order {
        device.desktop.caption_bilingual_order = v;
    }
    if let Some(v) = typed.caption_display_priority {
        device.desktop.caption_display_priority = v;
    }
    if let Some(v) = typed.caption_text_stroke {
        device.desktop.caption_text_stroke = v;
    }
    if let Some(v) = typed.caption_stroke_width {
        device.desktop.caption_stroke_width = v;
    }
    if let Some(v) = typed.caption_stroke_color {
        device.desktop.caption_stroke_color = v;
    }
    if let Some(v) = typed.caption_text_shadow {
        device.desktop.caption_text_shadow = v;
    }
    if let Some(v) = typed.caption_text_align {
        device.desktop.caption_text_align = v;
    }
    if let Some(v) = typed.caption_disappear_delay {
        device.desktop.caption_disappear_delay = v;
    }
    if let Some(v) = typed.caption_lock_shortcut {
        device.desktop.caption_lock_shortcut = v;
    }
    if let Some(v) = typed.realtime_translation_enabled {
        device.desktop.realtime_translation_enabled = v;
    }
    if let Some(v) = typed.realtime_translation_source_language {
        device.desktop.realtime_translation_source_language = v;
    }
    if let Some(v) = typed.realtime_translation_target_language {
        device.desktop.realtime_translation_target_language = v;
    }
    if let Some(v) = typed.realtime_translation_engine {
        device.desktop.realtime_translation_engine = v;
    }
    device.desktop.realtime_translation_model_id = typed.realtime_translation_model_id;
    if let Some(v) = typed.voice_typing_enabled {
        device.desktop.voice_typing_enabled = v;
    }
    if let Some(v) = typed.voice_typing_shortcut {
        device.desktop.voice_typing_shortcut = v;
    }
    if let Some(v) = typed.voice_typing_mode {
        device.desktop.voice_typing_mode = v;
    }
    if let Some(v) = typed.voice_typing_processing_mode {
        device.desktop.voice_typing_processing_mode = v;
    }
    if let Some(v) = typed.voice_typing_sound_enabled {
        device.desktop.voice_typing_sound_enabled = v;
    }
    if let Some(v) = typed.voice_typing_cjk_spacing_enabled {
        device.desktop.voice_typing_cjk_spacing_enabled = v;
    }
    if let Some(v) = typed.voice_typing_polish_prompt {
        device.desktop.voice_typing_polish_prompt = v;
    }
    if let Some(v) = typed.voice_typing_placement {
        device.desktop.voice_typing_placement = v;
    }
    if let Some(v) = typed.voice_typing_realtime_preview {
        device.desktop.voice_typing_realtime_preview = v;
    }
    if let Some(v) = typed.voice_typing_quick_recall_shortcut {
        device.desktop.voice_typing_quick_recall_shortcut = v;
    }
    if let Some(v) = typed.voice_typing_context_awareness_enabled {
        device.desktop.voice_typing_context_awareness_enabled = v;
    }
    if let Some(v) = typed.voice_typing_context_preset {
        device.desktop.voice_typing_context_preset = v;
    }
    if let Some(v) = typed.voice_typing_context_rules {
        device.desktop.voice_typing_context_rules = v;
    }
    if let Some(v) = typed.http_server_enabled {
        device.desktop.http_server_enabled = v;
    }
    if let Some(v) = typed.http_server_host {
        device.desktop.http_server_host = v;
    }
    if let Some(v) = typed.http_server_port {
        device.desktop.http_server_port = v;
    }
    if let Some(v) = typed.http_server_max_concurrent {
        device.desktop.http_server_max_concurrent = v;
    }
    if let Some(v) = typed.http_server_max_queue_size {
        device.desktop.http_server_max_queue_size = v;
    }
    if let Some(v) = typed.http_server_max_streaming {
        device.desktop.http_server_max_streaming = v;
    }
    if let Some(v) = typed.http_server_max_upload_size_mb {
        device.desktop.http_server_max_upload_size_mb = v;
    }
    if let Some(v) = typed.http_server_job_ttl_minutes {
        device.desktop.http_server_job_ttl_minutes = v;
    }
    if let Some(v) = typed.http_server_ip_whitelist {
        device.desktop.http_server_ip_whitelist = v;
    }
    device.desktop.history_audio_retention_days = typed.history_audio_retention_days;
    if let Some(v) = typed.mcp_enabled {
        device.desktop.mcp_enabled = v;
    }
    if let Some(v) = typed.mcp_permission_mode {
        device.desktop.mcp_permission_mode = v;
    }
    if let Some(v) = typed.mcp_allow_recording {
        device.desktop.mcp_allow_recording = v;
    }
    if let Some(v) = typed.mcp_allow_transcript_edit {
        device.desktop.mcp_allow_transcript_edit = v;
    }
    if let Some(v) = typed.mcp_allow_destructive {
        device.desktop.mcp_allow_destructive = v;
    }
    if let Some(v) = typed.mcp_allow_settings_update {
        device.desktop.mcp_allow_settings_update = v;
    }
    if let Some(v) = typed.mcp_allow_model_management {
        device.desktop.mcp_allow_model_management = v;
    }
    if let Some(v) = typed.mcp_notify_on_mutation {
        device.desktop.mcp_notify_on_mutation = v;
    }
    if let Some(v) = typed.mcp_audit_log_enabled {
        device.desktop.mcp_audit_log_enabled = v;
    }
    device.desktop.emby_processing_settings = typed.emby_processing_settings;

    // Extract fields stored in AppConfig.extra onto strong DesktopDeviceConfig / Android fields.
    if let Some(val) = typed
        .extra
        .get("localModelReleaseMode")
        .and_then(Value::as_str)
    {
        device.desktop.local_model_release_mode = val.to_string();
    }
    if let Some(val) = typed
        .extra
        .get("keepLiveAsrResident")
        .and_then(Value::as_bool)
    {
        device.desktop.keep_live_asr_resident = val;
    }
    if let Some(val) = typed.extra.get("gameModeEnabled").and_then(Value::as_bool) {
        device.desktop.game_mode_enabled = val;
    }
    if let Some(val) = typed
        .extra
        .get("gameModeProcessList")
        .and_then(Value::as_str)
    {
        device.desktop.game_mode_process_list = val.to_string();
    }
    if let Some(val) = typed.extra.get("liveSentenceOnly").and_then(Value::as_bool) {
        device.desktop.live_sentence_only = Some(val);
    }
    if let Some(val) = typed
        .extra
        .get("voiceTypingTranslateShortcut")
        .and_then(Value::as_str)
    {
        device.desktop.voice_typing_translate_shortcut = Some(val.to_string());
    }
    if let Some(val) = typed
        .extra
        .get("voiceTypingTargetLanguage")
        .and_then(Value::as_str)
    {
        device.desktop.voice_typing_target_language = Some(val.to_string());
    }
    if let Some(val) = typed.extra.get("syncAutoEnabled").and_then(Value::as_bool) {
        device.desktop.sync_auto_enabled = Some(val);
    }
    if let Some(val) = typed
        .extra
        .get("syncIntervalMinutes")
        .and_then(Value::as_i64)
    {
        device.desktop.sync_interval_minutes = Some(val);
    }
    if let Some(val) = typed
        .extra
        .get("syncHeaderPillMode")
        .and_then(Value::as_str)
    {
        device.desktop.sync_header_pill_mode = Some(val.to_string());
    }
    if let Some(val) = typed.extra.get("enableCloudSync").and_then(Value::as_bool) {
        device.desktop.enable_cloud_sync = Some(val);
    }

    if let Some(android_val) = typed.extra.get("android")
        && let Ok(parsed_android) =
            serde_json::from_value::<AndroidDeviceConfig>(android_val.clone())
    {
        device.android = parsed_android;
    }

    // Preserve unknown non-secret extra keys on DeviceConfig while dropping known handled/library/retired keys.
    for (k, v) in typed.extra {
        if !is_handled_extra_key(&k) && !is_credential_field_key(&k) {
            device.extra.insert(k, v);
        }
    }

    portable.normalize_and_validate()?;
    device.normalize_and_validate()?;
    Ok((portable, device))
}

/// Composes a Phase-1 compatibility flat `app_config` payload from `PortableConfig` + `DeviceConfig`.
/// Never injects secrets.
pub fn compose_flat_app_config(portable: &PortableConfig, device: &DeviceConfig) -> Value {
    let mut out = Map::new();
    out.insert("configVersion".to_string(), json!(CURRENT_CONFIG_VERSION));

    merge_object_fields(&mut out, &device.general);
    merge_object_fields(&mut out, &device.network);
    merge_object_fields(&mut out, &device.transcription);
    merge_object_fields(&mut out, &device.local_models);

    for (k, v) in to_object_map(&device.desktop) {
        out.insert(k, v);
    }

    // Recompose `asr`
    let mut asr_map = Map::new();
    asr_map.insert(
        "selections".to_string(),
        serde_json::to_value(&device.engine_selections.asr).unwrap_or(Value::Null),
    );
    asr_map.insert(
        "providers".to_string(),
        serde_json::to_value(&portable.asr_providers).unwrap_or_else(|_| json!({})),
    );
    out.insert("asr".to_string(), Value::Object(asr_map));

    // Recompose `llmSettings`
    let mut llm_map = to_object_map(&portable.llm_catalog);
    if let Some(active) = &device.engine_selections.llm_active_provider {
        llm_map.insert("activeProvider".to_string(), Value::String(active.clone()));
    }
    llm_map.insert(
        "selections".to_string(),
        serde_json::to_value(&device.engine_selections.llm_selections)
            .unwrap_or_else(|_| json!({})),
    );
    out.insert("llmSettings".to_string(), Value::Object(llm_map));

    // Recompose portable text processing + media servers + dictionaryContent
    merge_object_fields(&mut out, &portable.text_processing);
    out.insert(
        "mediaServers".to_string(),
        serde_json::to_value(&portable.media_servers.servers).unwrap_or_else(|_| json!([])),
    );
    if let Some(active) = &portable.media_servers.active_media_server_id {
        out.insert(
            "activeMediaServerId".to_string(),
            Value::String(active.clone()),
        );
    }
    out.insert(
        "dictionaryContent".to_string(),
        Value::String(portable.dictionary_content.clone()),
    );

    if device.android != AndroidDeviceConfig::default() {
        out.insert(
            "android".to_string(),
            serde_json::to_value(&device.android).unwrap_or_else(|_| json!({})),
        );
    }

    for (k, v) in &device.extra {
        if !out.contains_key(k) {
            out.insert(k.clone(), v.clone());
        }
    }

    Value::Object(out)
}

/// Composes a flat `PortableConfig`-only payload (with empty `Library` placeholders)
/// for Backup v6 export where `DeviceConfig` must be excluded.
pub fn compose_portable_backup_config(portable: &PortableConfig) -> Value {
    let mut out = Map::new();
    out.insert("configVersion".to_string(), json!(CURRENT_CONFIG_VERSION));
    out.insert(
        "asr".to_string(),
        json!({
            "providers": serde_json::to_value(&portable.asr_providers).unwrap_or_else(|_| json!({}))
        }),
    );
    out.insert(
        "llmSettings".to_string(),
        serde_json::to_value(&portable.llm_catalog).unwrap_or_else(|_| json!({})),
    );
    merge_object_fields(&mut out, &portable.text_processing);
    out.insert(
        "mediaServers".to_string(),
        serde_json::to_value(&portable.media_servers.servers).unwrap_or_else(|_| json!([])),
    );
    if let Some(active) = &portable.media_servers.active_media_server_id {
        out.insert(
            "activeMediaServerId".to_string(),
            Value::String(active.clone()),
        );
    }
    out.insert(
        "dictionaryContent".to_string(),
        Value::String(portable.dictionary_content.clone()),
    );
    Value::Object(out)
}

fn to_object_map<T: Serialize>(value: &T) -> Map<String, Value> {
    match serde_json::to_value(value) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

fn merge_object_fields<T: Serialize>(target: &mut Map<String, Value>, value: &T) {
    for (k, v) in to_object_map(value) {
        target.insert(k, v);
    }
}

fn is_handled_extra_key(key: &str) -> bool {
    matches!(
        key,
        "dictionaryContent"
            | "localModelReleaseMode"
            | "keepLiveAsrResident"
            | "gameModeEnabled"
            | "gameModeProcessList"
            | "liveSentenceOnly"
            | "voiceTypingTranslateShortcut"
            | "voiceTypingTargetLanguage"
            | "syncAutoEnabled"
            | "syncIntervalMinutes"
            | "syncHeaderPillMode"
            | "enableCloudSync"
            | "android"
            | "vadBufferSize"
            | "vadBuffer"
            | "embyToken"
            | "emby_token"
            | "httpServerApiKey"
            | "http_server_api_key"
            | "autoPolish"
            | "autoPolishFrequency"
            | "autoTranslate"
            | "autoSummary"
            | "modelDownloadMirror"
            | "summaryCustomTemplates"
            | "polishCustomPresets"
            | "textReplacementSets"
            | "hotwordSets"
            | "polishKeywordSets"
            | "speakerProfiles"
            | "hotwords"
            | "textReplacements"
    )
}

/// Object keys whose *keys* are user-chosen identifiers (provider/model ids), not field names.
/// Secret stripping must never delete entries from these maps, even when an identifier itself
/// looks credential-like (e.g. `my-secret-llm`, `token-asr`).
pub(crate) const CREDENTIAL_ID_MAP_KEYS: &[&str] =
    &["providers", "customProviders", "models", "online"];

pub(crate) fn strip_secret_keys_from_map(map: &mut BTreeMap<String, Value>) {
    map.retain(|key, _| !is_credential_field_key(key));
    for value in map.values_mut() {
        strip_secret_keys_from_value(value, false);
    }
}

pub fn strip_secret_keys_from_value(value: &mut Value, root_is_id_map: bool) {
    match value {
        Value::Object(map) => {
            if root_is_id_map {
                for val in map.values_mut() {
                    strip_secret_keys_from_value(val, false);
                }
            } else {
                map.retain(|key, _| !is_credential_field_key(key));
                for (key, val) in map.iter_mut() {
                    let child_is_id_map = CREDENTIAL_ID_MAP_KEYS.contains(&key.as_str());
                    strip_secret_keys_from_value(val, child_is_id_map);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                strip_secret_keys_from_value(item, false);
            }
        }
        _ => {}
    }
}

/// Strips secret fields from a flat `app_config` payload (root may be wrapped in
/// `sona-config` / `sona_config` / `config`) without deleting id-map entries the
/// key-name heuristic cannot see (`asr.providers.online`) and without touching
/// `networkProxy`, whose password is not a `LocalCredentialStorePort` secret.
pub fn strip_secret_keys_from_flat_app_config(raw: &mut Value) {
    let root = unwrap_app_config_payload_mut(raw);
    let saved_proxies: Vec<(&'static str, Value)> = ["networkProxy", "network_proxy"]
        .into_iter()
        .filter_map(|key| root.get(key).cloned().map(|value| (key, value)))
        .collect();
    let saved_online = root
        .get("asr")
        .and_then(|asr| asr.get("providers"))
        .and_then(|providers| providers.get("online"))
        .cloned();

    strip_secret_keys_from_value(root, false);

    if let Some(map) = root.as_object_mut() {
        for (key, value) in saved_proxies {
            map.insert(key.to_string(), value);
        }
    }
    if let Some(mut online) = saved_online {
        strip_secret_keys_from_value(&mut online, true);
        if let Some(providers) = root
            .get_mut("asr")
            .and_then(Value::as_object_mut)
            .and_then(|asr| asr.get_mut("providers"))
            .and_then(Value::as_object_mut)
        {
            providers.insert("online".to_string(), online);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_field_three_state_serde_and_apply() {
        let json_patch = json!({
            "mediaServers": {
                "activeMediaServerId": "srv-1"
            },
            "textProcessing": {
                "polishKeywords": "sona,audio",
                "polishContext": null
            }
        });
        let patch: PortableConfigPatch = serde_json::from_value(json_patch).unwrap();
        assert!(patch.asr_providers.is_unchanged());
        assert!(patch.dictionary_content.is_unchanged());
        assert_eq!(
            patch.media_servers.as_ref().unwrap().active_media_server_id,
            PatchField::Set("srv-1".to_string())
        );
        assert!(patch.media_servers.as_ref().unwrap().servers.is_unchanged());
        assert_eq!(
            patch.text_processing.as_ref().unwrap().polish_context,
            PatchField::Clear
        );
        assert_eq!(
            patch.text_processing.as_ref().unwrap().polish_keywords,
            PatchField::Set("sona,audio".to_string())
        );

        let mut portable = PortableConfig::default();
        portable.media_servers.servers.push(MediaServerMetadata {
            id: "srv-1".to_string(),
            name: "Home".to_string(),
            server_type: MediaServerType::Emby,
            server_url: "https://emby.local".to_string(),
            username: None,
            admin_user_id: None,
            allow_invalid_certs: false,
            stream_mode: MediaServerStreamMode::default(),
            created_at: 0,
            updated_at: 0,
        });
        portable.text_processing.polish_context = Some("initial".to_string());
        portable.apply_patch(&patch).unwrap();
        assert_eq!(
            portable.media_servers.active_media_server_id.as_deref(),
            Some("srv-1")
        );
        assert_eq!(portable.text_processing.polish_keywords, "sona,audio");
        assert_eq!(portable.text_processing.polish_context, None);

        let clear_patch: PortableConfigPatch = serde_json::from_value(json!({
            "mediaServers": { "activeMediaServerId": null }
        }))
        .unwrap();
        portable.apply_patch(&clear_patch).unwrap();
        assert_eq!(portable.media_servers.active_media_server_id, None);
        assert_eq!(portable.text_processing.polish_keywords, "sona,audio");

        let device_patch: DeviceConfigPatch = serde_json::from_value(json!({
            "general": { "theme": "dark" },
            "transcription": { "translationLanguage": "ja", "liveLanguage": null }
        }))
        .unwrap();
        let mut device = DeviceConfig::default();
        device.transcription.live_language = Some("en".to_string());
        device.apply_patch(&device_patch).unwrap();
        assert_eq!(device.general.theme, AppTheme::Dark);
        assert_eq!(device.transcription.translation_language, "ja");
        assert_eq!(device.transcription.live_language, None);
    }

    #[test]
    fn granular_desktop_and_portable_patches_preserve_extra_and_untouched_fields() {
        let mut device = DeviceConfig::default();
        device.desktop.microphone_boost = Some(2.5);
        device
            .desktop
            .extra
            .insert("legacyDesktopCustomFlag".to_string(), json!("keep-me"));

        let patch: DeviceConfigPatch = serde_json::from_value(json!({
            "desktop": {
                "font": "mono",
                "httpServerPort": 9090
            },
            "localModels": {
                "batchModelPath": "/models/batch.onnx"
            }
        }))
        .unwrap();
        device.apply_patch(&patch).unwrap();

        assert_eq!(device.desktop.font, AppFont::Mono);
        assert_eq!(device.desktop.http_server_port, 9090);
        assert_eq!(device.desktop.microphone_boost, Some(2.5));
        assert_eq!(
            device.desktop.extra.get("legacyDesktopCustomFlag"),
            Some(&json!("keep-me"))
        );
        assert_eq!(device.local_models.batch_model_path, "/models/batch.onnx");
        assert_eq!(
            device.local_models.speaker_diarization_sensitivity,
            "balanced"
        );

        let mut portable = PortableConfig::default();
        portable
            .asr_providers
            .extra
            .insert("legacyAsrExt".to_string(), json!(true));
        let mut dg = OnlineAsrProviderPortableConfig::default();
        dg.extra
            .insert("customRegionTag".to_string(), json!("ap-east"));
        portable
            .asr_providers
            .online
            .insert("deepgram".to_string(), dg);
        portable
            .llm_catalog
            .extra
            .insert("catalogExt".to_string(), json!(42));
        let mut openai = LlmProviderPortableConfig::default();
        openai
            .extra
            .insert("providerExt".to_string(), json!("kept"));
        portable
            .llm_catalog
            .providers
            .insert("openai".to_string(), openai);

        let portable_patch: PortableConfigPatch = serde_json::from_value(json!({
            "asrProviders": {
                "online": {
                    "deepgram": { "model": "nova-3" }
                }
            },
            "llmCatalog": {
                "providers": {
                    "openai": { "apiHost": "https://api.openai.com/v1" }
                },
                "customProviders": {},
                "models": {},
                "modelOrder": []
            }
        }))
        .unwrap();
        portable.apply_patch(&portable_patch).unwrap();

        assert_eq!(
            portable.asr_providers.extra.get("legacyAsrExt"),
            Some(&json!(true))
        );
        assert_eq!(
            portable
                .asr_providers
                .online
                .get("deepgram")
                .and_then(|p| p.extra.get("customRegionTag")),
            Some(&json!("ap-east"))
        );
        assert_eq!(
            portable.llm_catalog.extra.get("catalogExt"),
            Some(&json!(42))
        );
        assert_eq!(
            portable
                .llm_catalog
                .providers
                .get("openai")
                .and_then(|p| p.extra.get("providerExt")),
            Some(&json!("kept"))
        );
    }

    #[test]
    fn split_flat_app_config_strips_all_secrets_and_routes_fields() {
        let raw = json!({
            "configVersion": 10,
            "theme": "system",
            "appLanguage": "zh",
            "language": "en",
            "translationLanguage": "ja",
            "polishKeywords": "meeting,rust",
            "dictionaryContent": "terms:\n  - Sona",
            "httpServerEnabled": true,
            "httpServerApiKey": "http-secret-key",
            "llmSettings": {
                "activeProvider": "openai",
                "providers": {
                    "openai": {
                        "apiHost": "https://api.openai.com/v1",
                        "apiKey": "sk-llm-secret"
                    }
                },
                "customProviders": {},
                "models": {
                    "m1": { "id": "m1", "provider": "openai", "apiKey": "sk-model-secret" }
                },
                "modelOrder": ["m1"],
                "selections": {
                    "summary": { "provider": "openai", "modelId": "m1" }
                }
            },
            "asr": {
                "selections": {
                    "batch": { "engine": "online", "provider": "deepgram" }
                },
                "providers": {
                    "online": {
                        "deepgram": {
                            "apiKey": "asr-secret-key",
                            "model": "nova-2"
                        }
                    }
                }
            },
            "mediaServers": [
                {
                    "id": "srv-1",
                    "name": "Home Emby",
                    "serverType": "emby",
                    "serverUrl": "https://emby.example.com",
                    "apiKey": "emby-secret-token"
                }
            ],
            "activeMediaServerId": "srv-1"
        });

        let (portable, device) = split_flat_app_config(&raw).unwrap();

        assert_eq!(device.general.theme, AppTheme::Auto);
        assert_eq!(
            device.general.app_language,
            AppLanguagePreference::SimplifiedChinese
        );
        assert_eq!(device.transcription.language, "en");
        assert_eq!(device.transcription.translation_language, "ja");
        assert_eq!(
            device.engine_selections.llm_active_provider.as_deref(),
            Some("openai")
        );
        assert!(
            device
                .engine_selections
                .llm_selections
                .contains_key("summary")
        );
        assert!(device.desktop.http_server_enabled);

        assert_eq!(portable.text_processing.polish_keywords, "meeting,rust");
        assert_eq!(portable.dictionary_content, "terms:\n  - Sona");
        assert_eq!(portable.media_servers.servers.len(), 1);
        assert_eq!(portable.media_servers.servers[0].id, "srv-1");
        assert_eq!(
            portable.media_servers.active_media_server_id.as_deref(),
            Some("srv-1")
        );
        assert_eq!(
            portable
                .asr_providers
                .online
                .get("deepgram")
                .and_then(|p| p.model.as_deref()),
            Some("nova-2")
        );

        let portable_json = serde_json::to_string(&portable).unwrap();
        let device_json = serde_json::to_string(&device).unwrap();
        for secret in [
            "http-secret-key",
            "sk-llm-secret",
            "sk-model-secret",
            "asr-secret-key",
            "emby-secret-token",
            "apiKey",
        ] {
            assert!(
                !portable_json.contains(secret),
                "portable config leaked {secret}: {portable_json}"
            );
            assert!(
                !device_json.contains(secret),
                "device config leaked {secret}: {device_json}"
            );
        }
    }

    #[test]
    fn patches_are_atomic_preserve_enable_itn_and_delete_null_extra_keys() {
        let mut portable = PortableConfig::default();
        let mut initial_extra = BTreeMap::new();
        initial_extra.insert("customRegion".to_string(), json!("cn-east"));
        initial_extra.insert("keepMe".to_string(), json!("yes"));
        portable.asr_providers.online.insert(
            "volcengine-doubao".to_string(),
            OnlineAsrProviderPortableConfig {
                model: Some("seed-asr".to_string()),
                extra: initial_extra,
                ..Default::default()
            },
        );
        portable.media_servers.servers.push(MediaServerMetadata {
            id: "srv-1".to_string(),
            name: "Home".to_string(),
            server_type: MediaServerType::Emby,
            server_url: "https://emby.local".to_string(),
            username: None,
            admin_user_id: None,
            allow_invalid_certs: false,
            stream_mode: MediaServerStreamMode::default(),
            created_at: 0,
            updated_at: 0,
        });

        // Invalid mediaServers patch must roll back earlier fields atomically.
        let invalid_patch: PortableConfigPatch = serde_json::from_value(json!({
            "dictionaryContent": "- ShouldRollback",
            "mediaServers": {
                "servers": [{
                    "id": "bad",
                    "name": "Bad",
                    "serverType": "emby",
                    "serverUrl": "   "
                }]
            }
        }))
        .unwrap();
        assert!(portable.apply_patch(&invalid_patch).is_err());
        assert_eq!(portable.dictionary_content, "");
        assert_eq!(portable.media_servers.servers[0].id, "srv-1");

        // Null in extra explicitly deletes that key while omitting another key preserves it.
        let delete_extra_patch: PortableConfigPatch = serde_json::from_value(json!({
            "asrProviders": {
                "online": {
                    "volcengine-doubao": {
                        "model": "seed-asr",
                        "customRegion": null
                    }
                }
            }
        }))
        .unwrap();
        portable.apply_patch(&delete_extra_patch).unwrap();
        let volc = portable
            .asr_providers
            .online
            .get("volcengine-doubao")
            .unwrap();
        assert!(!volc.extra.contains_key("customRegion"));
        assert_eq!(
            volc.extra.get("keepMe").and_then(Value::as_str),
            Some("yes")
        );

        // enableITN alias works on TranscriptionDevicePatch
        let mut device = DeviceConfig::default();
        assert!(device.transcription.enable_itn);
        let dev_patch: DeviceConfigPatch = serde_json::from_value(json!({
            "transcription": { "enableITN": false }
        }))
        .unwrap();
        device.apply_patch(&dev_patch).unwrap();
        assert!(!device.transcription.enable_itn);
    }

    #[test]
    fn split_flat_app_config_preserves_proxy_password_migrates_mirror_and_folds_legacy_asr() {
        let raw = json!({
            "device": "desktop-flag-not-an-object",
            "modelDownloadMirror": "direct",
            "networkProxy": {
                "mode": "custom",
                "url": "http://127.0.0.1:7890",
                "username": "alice",
                "password": "proxy-secret-password"
            },
            "llmSettings": {
                "models": {
                    "gpt-4o": {
                        "id": "gpt-4o",
                        "provider": "openai",
                        "model": "gpt-4o",
                        "metadata": {
                            "maxOutputTokens": 4096,
                            "tokenLimitKey": "max_completion_tokens"
                        }
                    }
                }
            },
            "asr": {
                "providers": {
                    "volcengineDoubao": { "model": "seed-asr", "apiKey": "secret-volc" }
                }
            }
        });

        let (portable, device) = split_flat_app_config(&raw).unwrap();
        assert_eq!(
            device.network.network_proxy.password.as_deref(),
            Some("proxy-secret-password")
        );
        assert_eq!(device.network.github_mirror, "direct");
        assert_eq!(device.network.huggingface_mirror, "direct");
        assert_eq!(
            device.extra.get("device").and_then(Value::as_str),
            Some("desktop-flag-not-an-object")
        );
        assert_eq!(
            portable.llm_catalog.models["gpt-4o"]["metadata"]["maxOutputTokens"],
            json!(4096)
        );
        assert_eq!(
            portable.llm_catalog.models["gpt-4o"]["metadata"]["tokenLimitKey"],
            json!("max_completion_tokens")
        );
        assert_eq!(
            portable
                .asr_providers
                .online
                .get("volcengine-doubao")
                .and_then(|p| p.model.as_deref()),
            Some("seed-asr")
        );
        assert!(
            !portable
                .asr_providers
                .extra
                .contains_key("volcengineDoubao")
        );
    }

    #[test]
    fn roundtrip_preserves_none_llm_active_provider_and_clamps_port_and_floats() {
        let mut portable = PortableConfig::default_seeded();
        portable
            .llm_catalog
            .extra
            .insert("catalogVersion".to_string(), json!(2));
        let mut device = DeviceConfig::default();
        device.engine_selections.llm_active_provider = None;
        device.desktop.http_server_port = 70_000;
        device.desktop.caption_font_size = f64::NAN;
        device.desktop.caption_window_x = Some(f64::INFINITY);
        device.desktop.history_audio_retention_days = Some(-7);
        device.android.history_audio_retention_days = Some(-1);
        device.transcription.llm_request_timeout_seconds = Some(f64::NAN);
        device.normalize_and_validate().unwrap();

        assert_eq!(
            device.desktop.http_server_port,
            i64::from(DEFAULT_SERVE_PORT)
        );
        assert_eq!(device.desktop.caption_font_size, 22.0);
        assert_eq!(device.desktop.caption_window_x, None);
        assert_eq!(device.desktop.history_audio_retention_days, None);
        assert_eq!(device.android.history_audio_retention_days, None);
        assert_eq!(device.transcription.llm_request_timeout_seconds, None);

        let flat = compose_flat_app_config(&portable, &device);
        let (round_portable, round_device) = split_flat_app_config(&flat).unwrap();
        assert_eq!(round_device.engine_selections.llm_active_provider, None);
        assert_eq!(
            round_portable.llm_catalog.extra.get("catalogVersion"),
            Some(&json!(2))
        );

        let null_catalog_flat = json!({
            "llmSettings": {
                "activeProvider": null,
                "providers": null,
                "models": null,
                "modelOrder": null
            }
        });
        let (_, null_device) = split_flat_app_config(&null_catalog_flat).unwrap();
        assert_eq!(null_device.engine_selections.llm_active_provider, None);
    }

    #[test]
    fn flat_strip_keeps_online_id_map_entries_and_network_proxy() {
        let mut value = json!({
            "asr": { "providers": { "online": { "token-asr": { "apiKey": "sk" } } } },
            "networkProxy": { "password": "p" },
            "llmSettings": { "providers": { "openai": { "apiKey": "sk" } } }
        });

        strip_secret_keys_from_flat_app_config(&mut value);

        assert!(value["asr"]["providers"]["online"]["token-asr"].is_object());
        assert!(
            value["asr"]["providers"]["online"]["token-asr"]
                .get("apiKey")
                .is_none()
        );
        assert_eq!(value["networkProxy"]["password"], json!("p"));
        assert!(
            value["llmSettings"]["providers"]["openai"]
                .get("apiKey")
                .is_none()
        );
    }

    #[test]
    fn android_device_patch_updates_granularly_without_clobbering_siblings() {
        let mut device = DeviceConfig::default();
        device.android.pure_black_dark_enabled = true;
        device.android.color_source = "custom".to_string();
        device.android.reading_preferences.text_size = "large".to_string();
        device.android.reading_preferences.display_mode = "focus".to_string();

        let patch: DeviceConfigPatch = serde_json::from_value(json!({
            "android": {
                "readingPreferences": {
                    "displayMode": "compact"
                }
            }
        }))
        .unwrap();
        device.apply_patch(&patch).unwrap();

        assert!(device.android.pure_black_dark_enabled);
        assert_eq!(device.android.color_source, "custom");
        assert_eq!(device.android.reading_preferences.text_size, "large");
        assert_eq!(device.android.reading_preferences.display_mode, "compact");
    }
}
