use super::defaults::*;
use super::types::MigrationResult;
use crate::network::{
    GitHubMirrorStrategy, HuggingFaceMirrorStrategy, MeteredDownloadPolicy, MirrorPreferences,
    NetworkProxyConfig, NetworkProxyMode,
};
use crate::ports::asr::{
    VOLCENGINE_DOUBAO_LEGACY_PROVIDER_KEY, VOLCENGINE_DOUBAO_PROVIDER_ID, online_asr_providers,
};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

/// Global auto-polish/translate/summary flags that moved into project pipelines.
///
/// Only drives the `should_upgrade_config` trigger; the keys themselves are
/// stripped by `upgrade_config`'s tail removal list.
const LEGACY_GLOBAL_AUTO_KEYS: [&str; 4] = [
    "autoPolish",
    "autoPolishFrequency",
    "autoTranslate",
    "autoSummary",
];

pub(crate) fn migrate_app_config_inner(
    saved_config: Option<Value>,
    default_rule_set_name: &str,
) -> MigrationResult {
    let Some(source) = saved_config else {
        return MigrationResult {
            config: default_config(),
            migrated: false,
        };
    };

    let needs_upgrade = should_upgrade_config(&source);
    if !needs_upgrade {
        let normalized = normalize_current_config(source.clone());
        let config = remove_internal_marker(normalized);
        return MigrationResult {
            migrated: current_config_needs_persist(&source, &config),
            config,
        };
    }

    MigrationResult {
        config: upgrade_config(source, default_rule_set_name),
        migrated: true,
    }
}

pub(crate) fn resolve_effective_config_inner(
    global_config: Value,
    _project: Option<&Value>,
) -> Value {
    let mut config = as_object_clone(&global_config).unwrap_or_default();
    let global_summary_template_id = string_at(&Value::Object(config.clone()), "summaryTemplateId");
    let custom_templates = config.get("summaryCustomTemplates");
    config.insert(
        "summaryTemplateId".to_string(),
        Value::String(coerce_summary_template_id(
            global_summary_template_id.as_deref(),
            custom_templates,
        )),
    );
    let selected_polish_preset_id = config.get("polishPresetId").and_then(flatten_id_value);
    let polish_preset_id =
        coerce_polish_preset_id(selected_polish_preset_id, config.get("polishCustomPresets"));
    config.insert(
        "polishPresetId".to_string(),
        Value::String(polish_preset_id),
    );

    Value::Object(config)
}

fn should_upgrade_config(config: &Value) -> bool {
    let version = config
        .get("configVersion")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if version < CURRENT_CONFIG_VERSION {
        return true;
    }
    if LEGACY_GLOBAL_AUTO_KEYS
        .iter()
        .any(|key| config.get(*key).is_some())
    {
        return true;
    }

    if config.get("summaryEnabled").is_none() {
        return true;
    }

    if config.get("httpServerEnabled").is_none() {
        return true;
    }

    if config.get("mcpEnabled").is_none() {
        return true;
    }

    if config.get("keepMicrophoneActive").is_none() {
        return true;
    }

    if config.get("modelDownloadMirror").is_some()
        || !config.get("networkProxy").is_some_and(Value::is_object)
        || config
            .get("networkProxy")
            .and_then(Value::as_object)
            .is_some_and(|obj| obj.contains_key("bypass"))
        || config.get("githubMirror").is_none()
        || config.get("huggingfaceMirror").is_none()
        || config.get("meteredDownloadPolicy").is_none()
    {
        return true;
    }

    for key in [
        "polishCustomPresets",
        "polishKeywordSets",
        "summaryCustomTemplates",
        "speakerProfiles",
    ] {
        if !config.get(key).is_some_and(Value::is_array) {
            return true;
        }
    }

    if normalize_log_level(config.get("logLevel"))
        != config
            .get("logLevel")
            .and_then(Value::as_str)
            .unwrap_or("info")
    {
        return true;
    }

    for key in ["polishPresetId", "summaryTemplateId"] {
        if config.get(key).and_then(flatten_id_value).is_none() {
            return true;
        }
    }

    !has_valid_or_legacy_current_asr_config(config)
}

fn normalize_current_config(existing: Value) -> Value {
    let original = existing.clone();
    let mut config = merge_default(existing);
    let summary_custom_templates =
        normalize_summary_custom_templates(config.get("summaryCustomTemplates"));
    let summary_template_id = coerce_summary_template_id(
        config.get("summaryTemplateId").and_then(flatten_id_value),
        Some(&summary_custom_templates),
    );
    let polish_custom_presets = normalize_polish_custom_presets(config.get("polishCustomPresets"));
    let polish_preset_id = coerce_polish_preset_id(
        config.get("polishPresetId").and_then(flatten_id_value),
        Some(&polish_custom_presets),
    );
    let polish_keyword_sets = migrate_legacy_polish_keywords(
        config.get("polishKeywords").and_then(Value::as_str),
        Some(&normalize_polish_keyword_sets(
            config.get("polishKeywordSets"),
        )),
    );

    set(&mut config, "configVersion", json!(CURRENT_CONFIG_VERSION));
    let llm_settings = ensure_llm_state(&config);
    let summary_enabled = config
        .get("summaryEnabled")
        .and_then(Value::as_bool)
        .map(Value::Bool)
        .unwrap_or(json!(true));
    let log_level = normalize_log_level(config.get("logLevel"));
    let speaker_profiles = normalize_speaker_profiles(config.get("speakerProfiles"));
    let asr_config = normalize_asr_config(&config);

    set(&mut config, "llmSettings", llm_settings);
    set(&mut config, "summaryEnabled", summary_enabled);
    set(&mut config, "summaryTemplateId", json!(summary_template_id));
    set(
        &mut config,
        "summaryCustomTemplates",
        summary_custom_templates,
    );
    set(&mut config, "polishKeywords", json!(""));
    set(&mut config, "polishPresetId", json!(polish_preset_id));
    set(&mut config, "polishCustomPresets", polish_custom_presets);
    set(&mut config, "polishKeywordSets", polish_keyword_sets);
    set(&mut config, "logLevel", json!(log_level));
    let http_server_enabled = bool_at(&config, "httpServerEnabled").unwrap_or(false);
    let http_server_port = number_or_default(&config, "httpServerPort", 14200);
    let http_server_host = string_or_default(&config, "httpServerHost", "127.0.0.1");
    let http_server_api_key = string_or_default(&config, "httpServerApiKey", "");
    let keep_microphone_active = bool_at(&config, "keepMicrophoneActive").unwrap_or(false);
    let ffmpeg_path = string_or_default(&config, "ffmpegPath", "");
    let ffmpeg_enabled =
        bool_at(&original, "ffmpegEnabled").unwrap_or_else(|| !ffmpeg_path.trim().is_empty());

    set(&mut config, "speakerProfiles", speaker_profiles);
    set(&mut config, "asr", asr_config);
    set(&mut config, "httpServerEnabled", json!(http_server_enabled));
    set(&mut config, "httpServerPort", json!(http_server_port));
    set(&mut config, "httpServerHost", json!(http_server_host));
    set(&mut config, "httpServerApiKey", json!(http_server_api_key));
    set(
        &mut config,
        "keepMicrophoneActive",
        json!(keep_microphone_active),
    );
    set(&mut config, "ffmpegEnabled", json!(ffmpeg_enabled));
    set(&mut config, "ffmpegPath", json!(ffmpeg_path));
    let live_speaker_embedding_path =
        string_or_default(&config, "liveSpeakerEmbeddingModelPath", "");
    let live_speaker_diarization_enabled = bool_at(&original, "liveSpeakerDiarizationEnabled")
        .unwrap_or_else(|| !live_speaker_embedding_path.trim().is_empty());
    let batch_speaker_embedding_path =
        string_or_default(&config, "batchSpeakerEmbeddingModelPath", "");
    let batch_speaker_segmentation_path =
        string_or_default(&config, "batchSpeakerSegmentationModelPath", "");
    let batch_speaker_diarization_enabled = bool_at(&original, "batchSpeakerDiarizationEnabled")
        .unwrap_or_else(|| {
            !batch_speaker_embedding_path.trim().is_empty()
                && !batch_speaker_segmentation_path.trim().is_empty()
        });
    set(
        &mut config,
        "liveSpeakerDiarizationEnabled",
        json!(live_speaker_diarization_enabled),
    );
    set(
        &mut config,
        "batchSpeakerDiarizationEnabled",
        json!(batch_speaker_diarization_enabled),
    );
    let mcp_enabled = bool_at(&config, "mcpEnabled").unwrap_or(false);
    let mcp_permission_mode = string_or_default(&config, "mcpPermissionMode", "full");
    let mcp_allow_recording = bool_at(&config, "mcpAllowRecording").unwrap_or(true);
    let mcp_allow_transcript_edit = bool_at(&config, "mcpAllowTranscriptEdit").unwrap_or(true);
    let mcp_allow_destructive = bool_at(&config, "mcpAllowDestructive").unwrap_or(false);
    let mcp_allow_settings_update = bool_at(&config, "mcpAllowSettingsUpdate").unwrap_or(false);
    let mcp_allow_model_management = bool_at(&config, "mcpAllowModelManagement").unwrap_or(true);
    let mcp_notify_on_mutation = bool_at(&config, "mcpNotifyOnMutation").unwrap_or(true);
    let mcp_audit_log_enabled = bool_at(&config, "mcpAuditLogEnabled").unwrap_or(true);
    set(&mut config, "mcpEnabled", json!(mcp_enabled));
    set(&mut config, "mcpPermissionMode", json!(mcp_permission_mode));
    set(&mut config, "mcpAllowRecording", json!(mcp_allow_recording));
    set(
        &mut config,
        "mcpAllowTranscriptEdit",
        json!(mcp_allow_transcript_edit),
    );
    set(
        &mut config,
        "mcpAllowDestructive",
        json!(mcp_allow_destructive),
    );
    set(
        &mut config,
        "mcpAllowSettingsUpdate",
        json!(mcp_allow_settings_update),
    );
    set(
        &mut config,
        "mcpAllowModelManagement",
        json!(mcp_allow_model_management),
    );
    set(
        &mut config,
        "mcpNotifyOnMutation",
        json!(mcp_notify_on_mutation),
    );
    set(
        &mut config,
        "mcpAuditLogEnabled",
        json!(mcp_audit_log_enabled),
    );
    let default_lang = string_at(&config, "language").unwrap_or_else(|| "auto".to_string());
    let batch_language = string_at(&original, "batchLanguage")
        .or_else(|| string_at(&original, "language"))
        .unwrap_or_else(|| default_lang.clone());
    set(&mut config, "batchLanguage", json!(batch_language));
    normalize_network_fields(&original, &mut config);
    sanitize_typed_config_fields(&mut config);
    set(&mut config, "__original", original);
    config
}

fn normalize_network_proxy_value(raw: Option<&Value>) -> Value {
    let obj = raw.and_then(Value::as_object);
    let mode = obj
        .and_then(|map| map.get("mode"))
        .and_then(Value::as_str)
        .map(NetworkProxyMode::parse)
        .unwrap_or(NetworkProxyMode::System);
    let raw_url = obj
        .and_then(|map| map.get("url"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_string();
    let explicit_username = obj
        .and_then(|map| map.get("username"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let explicit_password = obj
        .and_then(|map| map.get("password"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let candidate = NetworkProxyConfig {
        mode,
        url: raw_url.clone(),
        username: explicit_username.clone(),
        password: explicit_password.clone(),
    };
    let normalized = candidate
        .normalized_for_storage()
        .unwrap_or(NetworkProxyConfig {
            mode,
            url: raw_url,
            username: explicit_username,
            password: explicit_password,
        });

    let mut proxy = Map::new();
    proxy.insert("mode".to_string(), json!(normalized.mode.as_str()));
    proxy.insert("url".to_string(), json!(normalized.url));
    if let Some(username) = normalized.username {
        proxy.insert("username".to_string(), json!(username));
    }
    if let Some(password) = normalized.password {
        proxy.insert("password".to_string(), json!(password));
    }
    Value::Object(proxy)
}

fn normalize_network_fields(source: &Value, target: &mut Value) {
    let legacy = source
        .get("modelDownloadMirror")
        .and_then(Value::as_str)
        .map(MirrorPreferences::from_legacy_mirror);

    let github_mirror = source
        .get("githubMirror")
        .and_then(Value::as_str)
        .map(|s| GitHubMirrorStrategy::parse(s).as_str())
        .unwrap_or_else(|| {
            legacy
                .as_ref()
                .map_or("auto", |prefs| prefs.github_mirror.as_str())
        });
    let huggingface_mirror = source
        .get("huggingfaceMirror")
        .and_then(Value::as_str)
        .map(|s| HuggingFaceMirrorStrategy::parse(s).as_str())
        .unwrap_or_else(|| {
            legacy
                .as_ref()
                .map_or("auto", |prefs| prefs.huggingface_mirror.as_str())
        });
    let github_custom_mirror_url = source
        .get("githubCustomMirrorUrl")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    let huggingface_custom_mirror_url = source
        .get("huggingfaceCustomMirrorUrl")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    let metered_download_policy = source
        .get("meteredDownloadPolicy")
        .and_then(Value::as_str)
        .map(|s| MeteredDownloadPolicy::parse(s).as_str())
        .unwrap_or("ask");

    set(
        target,
        "networkProxy",
        normalize_network_proxy_value(source.get("networkProxy")),
    );
    set(target, "githubMirror", json!(github_mirror));
    set(
        target,
        "githubCustomMirrorUrl",
        json!(github_custom_mirror_url),
    );
    set(target, "huggingfaceMirror", json!(huggingface_mirror));
    set(
        target,
        "huggingfaceCustomMirrorUrl",
        json!(huggingface_custom_mirror_url),
    );
    set(
        target,
        "meteredDownloadPolicy",
        json!(metered_download_policy),
    );
    if let Some(obj) = target.as_object_mut() {
        obj.remove("modelDownloadMirror");
    }
}

fn remove_internal_marker(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.remove("__original");
    }
    value
}

fn flatten_id_value(value: &Value) -> Option<&str> {
    value.as_str().or_else(|| {
        value
            .get("Builtin")
            .or_else(|| value.get("Custom"))
            .and_then(Value::as_str)
    })
}

fn current_config_needs_persist(existing: &Value, normalized: &Value) -> bool {
    if existing.get("llmSettings") != normalized.get("llmSettings") {
        return true;
    }
    if existing.get("batchLanguage") != normalized.get("batchLanguage")
        || existing.get("liveLanguage") != normalized.get("liveLanguage")
    {
        return true;
    }
    if existing.get("summaryEnabled") != normalized.get("summaryEnabled") {
        return true;
    }
    if existing.get("polishCustomPresets") != normalized.get("polishCustomPresets")
        || existing.get("polishPresetId") != normalized.get("polishPresetId")
        || existing.get("configVersion") != normalized.get("configVersion")
    {
        return true;
    }
    if existing.get("summaryCustomTemplates") != normalized.get("summaryCustomTemplates")
        || existing.get("summaryTemplateId") != normalized.get("summaryTemplateId")
    {
        return true;
    }
    if existing.get("polishKeywordSets") != normalized.get("polishKeywordSets")
        || existing
            .get("polishKeywords")
            .and_then(Value::as_str)
            .unwrap_or_default()
            != normalized
                .get("polishKeywords")
                .and_then(Value::as_str)
                .unwrap_or_default()
    {
        return true;
    }
    if existing.get("speakerProfiles") != normalized.get("speakerProfiles") {
        return true;
    }
    if asr_config_needs_persist(existing.get("asr"), normalized.get("asr")) {
        return true;
    }
    if existing.get("httpServerEnabled") != normalized.get("httpServerEnabled")
        || existing.get("httpServerPort") != normalized.get("httpServerPort")
        || existing.get("httpServerHost") != normalized.get("httpServerHost")
        || existing.get("httpServerApiKey") != normalized.get("httpServerApiKey")
    {
        return true;
    }
    if existing.get("keepMicrophoneActive") != normalized.get("keepMicrophoneActive") {
        return true;
    }
    if existing.get("ffmpegEnabled") != normalized.get("ffmpegEnabled") {
        return true;
    }
    if existing.get("ffmpegPath") != normalized.get("ffmpegPath") {
        return true;
    }
    if existing.get("liveSpeakerDiarizationEnabled")
        != normalized.get("liveSpeakerDiarizationEnabled")
        || existing.get("batchSpeakerDiarizationEnabled")
            != normalized.get("batchSpeakerDiarizationEnabled")
    {
        return true;
    }
    if existing.get("gpuAcceleration").is_some()
        && existing.get("gpuAcceleration") != normalized.get("gpuAcceleration")
    {
        return true;
    }
    if existing.get("font").is_some() && existing.get("font") != normalized.get("font") {
        return true;
    }
    if existing.get("mcpEnabled") != normalized.get("mcpEnabled")
        || existing.get("mcpPermissionMode") != normalized.get("mcpPermissionMode")
        || existing.get("mcpAllowRecording") != normalized.get("mcpAllowRecording")
        || existing.get("mcpAllowTranscriptEdit") != normalized.get("mcpAllowTranscriptEdit")
        || existing.get("mcpAllowDestructive") != normalized.get("mcpAllowDestructive")
        || existing.get("mcpAllowSettingsUpdate") != normalized.get("mcpAllowSettingsUpdate")
        || existing.get("mcpAllowModelManagement") != normalized.get("mcpAllowModelManagement")
        || existing.get("mcpNotifyOnMutation") != normalized.get("mcpNotifyOnMutation")
        || existing.get("mcpAuditLogEnabled") != normalized.get("mcpAuditLogEnabled")
    {
        return true;
    }
    if existing.get("captionDisplayMode") != normalized.get("captionDisplayMode")
        || existing.get("captionBilingualOrder") != normalized.get("captionBilingualOrder")
        || existing.get("captionDisplayPriority") != normalized.get("captionDisplayPriority")
        || existing.get("captionWindowX") != normalized.get("captionWindowX")
        || existing.get("captionWindowY") != normalized.get("captionWindowY")
        || existing.get("captionFontSize") != normalized.get("captionFontSize")
        || existing.get("captionFontColor") != normalized.get("captionFontColor")
        || existing.get("captionTranslationFontSize")
            != normalized.get("captionTranslationFontSize")
        || existing.get("captionTranslationFontColor")
            != normalized.get("captionTranslationFontColor")
        || existing.get("captionBackgroundColor") != normalized.get("captionBackgroundColor")
        || existing.get("captionBackgroundOpacity") != normalized.get("captionBackgroundOpacity")
        || existing.get("captionTextStroke") != normalized.get("captionTextStroke")
        || existing.get("captionStrokeWidth") != normalized.get("captionStrokeWidth")
        || existing.get("captionStrokeColor") != normalized.get("captionStrokeColor")
        || existing.get("captionTextShadow") != normalized.get("captionTextShadow")
        || existing.get("captionTextAlign") != normalized.get("captionTextAlign")
        || existing.get("captionDisappearDelay") != normalized.get("captionDisappearDelay")
        || existing.get("captionLockShortcut") != normalized.get("captionLockShortcut")
        || existing.get("realtimeTranslationEnabled")
            != normalized.get("realtimeTranslationEnabled")
        || existing.get("realtimeTranslationSourceLanguage")
            != normalized.get("realtimeTranslationSourceLanguage")
        || existing.get("realtimeTranslationTargetLanguage")
            != normalized.get("realtimeTranslationTargetLanguage")
        || existing.get("realtimeTranslationEngine") != normalized.get("realtimeTranslationEngine")
        || existing.get("realtimeTranslationModelId")
            != normalized.get("realtimeTranslationModelId")
        || existing.get("localModelReleaseMode") != normalized.get("localModelReleaseMode")
        || existing.get("keepLiveAsrResident") != normalized.get("keepLiveAsrResident")
        || existing.get("gameModeEnabled") != normalized.get("gameModeEnabled")
        || existing.get("gameModeProcessList") != normalized.get("gameModeProcessList")
        || existing.get("voiceTypingRealtimePreview")
            != normalized.get("voiceTypingRealtimePreview")
        || existing.get("networkProxy") != normalized.get("networkProxy")
        || existing.get("githubMirror") != normalized.get("githubMirror")
        || existing.get("githubCustomMirrorUrl") != normalized.get("githubCustomMirrorUrl")
        || existing.get("huggingfaceMirror") != normalized.get("huggingfaceMirror")
        || existing.get("huggingfaceCustomMirrorUrl")
            != normalized.get("huggingfaceCustomMirrorUrl")
        || existing.get("meteredDownloadPolicy") != normalized.get("meteredDownloadPolicy")
    {
        return true;
    }
    existing.get("logLevel") != normalized.get("logLevel")
}

fn asr_config_needs_persist(existing: Option<&Value>, normalized: Option<&Value>) -> bool {
    if existing == normalized {
        return false;
    }
    let Some(existing) = existing else {
        return normalized.is_some();
    };
    let Some(normalized) = normalized else {
        return true;
    };
    if existing.get("selections") != normalized.get("selections") {
        return true;
    }

    let existing_providers = existing.get("providers").and_then(|v| v.get("online"));
    let normalized_providers = normalized.get("providers").and_then(|v| v.get("online"));

    for provider in online_asr_providers() {
        let existing_provider = existing_providers.and_then(|v| v.get(&provider.id));
        let normalized_provider = normalized_providers.and_then(|v| v.get(&provider.id));

        // Handle legacy Volcengine provider key lookup
        let existing_provider =
            if provider.id == VOLCENGINE_DOUBAO_PROVIDER_ID && existing_provider.is_none() {
                existing
                    .get("providers")
                    .and_then(|v| v.get(VOLCENGINE_DOUBAO_LEGACY_PROVIDER_KEY))
            } else {
                existing_provider
            };

        if existing_provider != normalized_provider {
            if let (None, Some(norm_prov)) = (existing_provider, normalized_provider) {
                if *norm_prov != provider.defaults {
                    return true;
                }
            } else {
                return true;
            }
        }
    }

    false
}

fn upgrade_config(parsed: Value, default_rule_set_name: &str) -> Value {
    let mut config = merge_default(parsed.clone());
    let streaming_model_path = first_string(
        &parsed,
        &[
            "streamingModelPath",
            "recognitionModelPath",
            "offlineModelPath",
            "modelPath",
        ],
    )
    .unwrap_or_default();
    let batch_model_path = first_string(
        &parsed,
        &[
            "batchModelPath",
            "offlineModelPath",
            "recognitionModelPath",
            "modelPath",
        ],
    )
    .unwrap_or_default();
    let live_punctuation_model_path = first_string(
        &parsed,
        &["livePunctuationModelPath", "punctuationModelPath"],
    )
    .unwrap_or_default();
    let batch_punctuation_model_path = first_string(
        &parsed,
        &["batchPunctuationModelPath", "punctuationModelPath"],
    )
    .unwrap_or_default();
    let live_vad_model_path =
        first_string(&parsed, &["liveVadModelPath", "vadModelPath"]).unwrap_or_default();
    let batch_vad_model_path =
        first_string(&parsed, &["batchVadModelPath", "vadModelPath"]).unwrap_or_default();
    let live_vad_buffer_size = ["liveVadBufferSize", "vadBufferSize", "vadBuffer"]
        .iter()
        .find_map(|key| parsed.get(*key).and_then(Value::as_f64))
        .unwrap_or(5.0);
    let batch_vad_buffer_size = ["batchVadBufferSize", "vadBufferSize", "vadBuffer"]
        .iter()
        .find_map(|key| parsed.get(*key).and_then(Value::as_f64))
        .unwrap_or(5.0);
    let normalized_polish_custom_presets =
        normalize_polish_custom_presets(parsed.get("polishCustomPresets"));
    let normalized_summary_custom_templates =
        normalize_summary_custom_templates(parsed.get("summaryCustomTemplates"));
    let normalized_polish_keyword_sets =
        normalize_polish_keyword_sets(parsed.get("polishKeywordSets"));
    let (polish_preset_id, polish_custom_presets) = migrate_legacy_polish_selection(
        parsed.get("polishPresetId").and_then(Value::as_str),
        parsed.get("polishScenario").and_then(Value::as_str),
        parsed.get("polishContext").and_then(Value::as_str),
        &normalized_polish_custom_presets,
        Some("Imported Preset"),
    );
    let live_speaker_embedding_path =
        string_or_default(&parsed, "liveSpeakerEmbeddingModelPath", "");
    let live_speaker_diarization_enabled = bool_at(&parsed, "liveSpeakerDiarizationEnabled")
        .unwrap_or_else(|| !live_speaker_embedding_path.trim().is_empty());
    let batch_speaker_embedding_path =
        string_or_default(&parsed, "batchSpeakerEmbeddingModelPath", "");
    let batch_speaker_segmentation_path =
        string_or_default(&parsed, "batchSpeakerSegmentationModelPath", "");
    let batch_speaker_diarization_enabled = bool_at(&parsed, "batchSpeakerDiarizationEnabled")
        .unwrap_or_else(|| {
            !batch_speaker_embedding_path.trim().is_empty()
                && !batch_speaker_segmentation_path.trim().is_empty()
        });

    for (key, value) in [
        ("configVersion", json!(CURRENT_CONFIG_VERSION)),
        ("streamingModelPath", json!(streaming_model_path.clone())),
        ("batchModelPath", json!(batch_model_path.clone())),
        (
            "livePunctuationModelPath",
            json!(live_punctuation_model_path),
        ),
        (
            "batchPunctuationModelPath",
            json!(batch_punctuation_model_path),
        ),
        ("liveVadModelPath", json!(live_vad_model_path)),
        ("batchVadModelPath", json!(batch_vad_model_path)),
        (
            "liveSpeakerDiarizationEnabled",
            json!(live_speaker_diarization_enabled),
        ),
        (
            "batchSpeakerDiarizationEnabled",
            json!(batch_speaker_diarization_enabled),
        ),
        (
            "enableITN",
            json!(bool_at(&parsed, "enableITN").unwrap_or(true)),
        ),
        ("liveVadBufferSize", json!(live_vad_buffer_size)),
        ("batchVadBufferSize", json!(batch_vad_buffer_size)),
        (
            "batchVadEnabled",
            json!(bool_at(&parsed, "batchVadEnabled").unwrap_or(true)),
        ),
        (
            "maxConcurrent",
            json!(number_or_default(&parsed, "maxConcurrent", 2)),
        ),
        (
            "appLanguage",
            json!(string_or_default(&parsed, "appLanguage", "auto")),
        ),
        ("theme", json!(string_or_default(&parsed, "theme", "auto"))),
        ("font", json!(string_or_default(&parsed, "font", "system"))),
        (
            "language",
            json!(string_or_default(&parsed, "language", "auto")),
        ),
        (
            "enableTimeline",
            json!(bool_at(&parsed, "enableTimeline").unwrap_or(false)),
        ),
        (
            "batchLanguage",
            json!(
                first_string(&parsed, &["batchLanguage", "language"])
                    .unwrap_or_else(|| "auto".to_string())
            ),
        ),
        (
            "minimizeToTrayOnExit",
            json!(bool_at(&parsed, "minimizeToTrayOnExit").unwrap_or(true)),
        ),
        (
            "lockWindow",
            json!(bool_at(&parsed, "lockWindow").unwrap_or(false)),
        ),
        (
            "alwaysOnTop",
            json!(bool_at(&parsed, "alwaysOnTop").unwrap_or(true)),
        ),
        (
            "microphoneId",
            json!(string_or_default(&parsed, "microphoneId", "default")),
        ),
        (
            "microphoneBoost",
            json!(number_f64_or_default(&parsed, "microphoneBoost", 1.0)),
        ),
        (
            "systemAudioDeviceId",
            json!(string_or_default(&parsed, "systemAudioDeviceId", "default")),
        ),
        (
            "muteDuringRecording",
            json!(bool_at(&parsed, "muteDuringRecording").unwrap_or(false)),
        ),
        (
            "keepMicrophoneActive",
            json!(bool_at(&parsed, "keepMicrophoneActive").unwrap_or(false)),
        ),
        (
            "ffmpegEnabled",
            json!(bool_at(&parsed, "ffmpegEnabled").unwrap_or_else(|| {
                !string_or_default(&parsed, "ffmpegPath", "")
                    .trim()
                    .is_empty()
            })),
        ),
        (
            "ffmpegPath",
            json!(string_or_default(&parsed, "ffmpegPath", "")),
        ),
        (
            "startOnLaunch",
            json!(bool_at(&parsed, "startOnLaunch").unwrap_or(false)),
        ),
        (
            "captionWindowWidth",
            json!(number_or_default(&parsed, "captionWindowWidth", 800)),
        ),
        (
            "captionWindowX",
            match parsed.get("captionWindowX").and_then(Value::as_f64) {
                Some(v) => json!(v),
                None => Value::Null,
            },
        ),
        (
            "captionWindowY",
            match parsed.get("captionWindowY").and_then(Value::as_f64) {
                Some(v) => json!(v),
                None => Value::Null,
            },
        ),
        (
            "captionFontSize",
            json!(number_or_default(&parsed, "captionFontSize", 22)),
        ),
        (
            "captionFontColor",
            json!(string_or_default(
                &parsed,
                "captionFontColor",
                DEFAULT_CAPTION_FONT_COLOR
            )),
        ),
        (
            "captionTranslationFontSize",
            json!(number_or_default(&parsed, "captionTranslationFontSize", 16)),
        ),
        (
            "captionTranslationFontColor",
            json!(string_or_default(
                &parsed,
                "captionTranslationFontColor",
                DEFAULT_CAPTION_TRANSLATION_FONT_COLOR
            )),
        ),
        (
            "captionBackgroundColor",
            json!(string_or_default(
                &parsed,
                "captionBackgroundColor",
                DEFAULT_CAPTION_BACKGROUND_COLOR
            )),
        ),
        (
            "captionBackgroundOpacity",
            json!(number_f64_or_default(
                &parsed,
                "captionBackgroundOpacity",
                0.72
            )),
        ),
        (
            "captionDisplayMode",
            json!(string_or_default(
                &parsed,
                "captionDisplayMode",
                "bilingual"
            )),
        ),
        (
            "captionBilingualOrder",
            json!(string_or_default(
                &parsed,
                "captionBilingualOrder",
                "original_first"
            )),
        ),
        (
            "captionDisplayPriority",
            json!(
                parsed
                    .get("captionDisplayPriority")
                    .and_then(non_empty_str)
                    .map(ToString::to_string)
                    .unwrap_or_else(|| {
                        match parsed.get("captionDisplayMode").and_then(non_empty_str) {
                            Some("translation") => "translation_only".to_string(),
                            Some("original") => "original_only".to_string(),
                            _ => {
                                if parsed.get("captionBilingualOrder").and_then(non_empty_str)
                                    == Some("translation_first")
                                {
                                    "translation_main".to_string()
                                } else {
                                    "original_main".to_string()
                                }
                            }
                        }
                    })
            ),
        ),
        (
            "captionTextStroke",
            json!(bool_at(&parsed, "captionTextStroke").unwrap_or(false)),
        ),
        (
            "captionStrokeWidth",
            json!(number_f64_or_default(&parsed, "captionStrokeWidth", 2.0)),
        ),
        (
            "captionStrokeColor",
            json!(string_or_default(
                &parsed,
                "captionStrokeColor",
                DEFAULT_CAPTION_STROKE_COLOR
            )),
        ),
        (
            "captionTextShadow",
            json!(bool_at(&parsed, "captionTextShadow").unwrap_or(true)),
        ),
        (
            "captionTextAlign",
            json!(string_or_default(&parsed, "captionTextAlign", "center")),
        ),
        (
            "captionDisappearDelay",
            json!(number_f64_or_default(&parsed, "captionDisappearDelay", 4.0)),
        ),
        (
            "captionLockShortcut",
            json!(string_or_default(&parsed, "captionLockShortcut", "Alt+C")),
        ),
        (
            "realtimeTranslationEnabled",
            json!(bool_at(&parsed, "realtimeTranslationEnabled").unwrap_or(false)),
        ),
        (
            "realtimeTranslationSourceLanguage",
            json!(string_or_default(
                &parsed,
                "realtimeTranslationSourceLanguage",
                "en"
            )),
        ),
        (
            "realtimeTranslationTargetLanguage",
            json!(string_or_default(
                &parsed,
                "realtimeTranslationTargetLanguage",
                "zh"
            )),
        ),
        (
            "realtimeTranslationEngine",
            json!(string_or_default(
                &parsed,
                "realtimeTranslationEngine",
                "onnx"
            )),
        ),
        (
            "realtimeTranslationModelId",
            parsed
                .get("realtimeTranslationModelId")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map_or(Value::Null, |v| json!(v)),
        ),
        ("llmSettings", ensure_llm_state(&parsed)),
        (
            "summaryEnabled",
            json!(bool_at(&parsed, "summaryEnabled").unwrap_or(true)),
        ),
        (
            "summaryTemplateId",
            json!(coerce_summary_template_id(
                parsed
                    .get("summaryTemplateId")
                    .and_then(Value::as_str)
                    .or_else(|| parsed.get("summaryTemplate").and_then(Value::as_str)),
                Some(&normalized_summary_custom_templates)
            )),
        ),
        (
            "summaryCustomTemplates",
            normalized_summary_custom_templates,
        ),
        (
            "translationLanguage",
            json!(string_or_default(&parsed, "translationLanguage", "zh")),
        ),
        ("polishKeywords", json!("")),
        ("polishPresetId", json!(polish_preset_id)),
        ("polishCustomPresets", polish_custom_presets),
        (
            "polishKeywordSets",
            migrate_legacy_polish_keywords(
                parsed.get("polishKeywords").and_then(Value::as_str),
                Some(&normalized_polish_keyword_sets),
            ),
        ),
        (
            "autoCheckUpdates",
            json!(bool_at(&parsed, "autoCheckUpdates").unwrap_or(true)),
        ),
        (
            "autoDownloadUpdates",
            json!(bool_at(&parsed, "autoDownloadUpdates").unwrap_or(true)),
        ),
        (
            "logLevel",
            json!(normalize_log_level(parsed.get("logLevel"))),
        ),
        (
            "textReplacementSets",
            parsed
                .get("textReplacementSets")
                .filter(|v| v.is_array())
                .cloned()
                .unwrap_or_else(|| json!([])),
        ),
        (
            "hotwordSets",
            parsed
                .get("hotwordSets")
                .filter(|v| v.is_array())
                .cloned()
                .unwrap_or_else(|| json!([])),
        ),
        (
            "speakerProfiles",
            normalize_speaker_profiles(parsed.get("speakerProfiles")),
        ),
        (
            "hotwords",
            parsed
                .get("hotwords")
                .filter(|v| v.is_array())
                .cloned()
                .unwrap_or_else(|| json!([])),
        ),
        (
            "liveRecordShortcut",
            json!(string_or_default(
                &parsed,
                "liveRecordShortcut",
                "Ctrl + Space"
            )),
        ),
        (
            "voiceTypingEnabled",
            json!(bool_at(&parsed, "voiceTypingEnabled").unwrap_or(false)),
        ),
        (
            "voiceTypingShortcut",
            json!(string_or_default(&parsed, "voiceTypingShortcut", "Alt+V")),
        ),
        (
            "voiceTypingMode",
            json!(string_or_default(&parsed, "voiceTypingMode", "hold")),
        ),
        (
            "voiceTypingRealtimePreview",
            json!(bool_at(&parsed, "voiceTypingRealtimePreview").unwrap_or(true)),
        ),
        (
            "httpServerEnabled",
            json!(bool_at(&parsed, "httpServerEnabled").unwrap_or(false)),
        ),
        (
            "httpServerPort",
            json!(number_or_default(&parsed, "httpServerPort", 14200)),
        ),
        (
            "httpServerHost",
            json!(string_or_default(&parsed, "httpServerHost", "127.0.0.1")),
        ),
        (
            "httpServerApiKey",
            json!(string_or_default(&parsed, "httpServerApiKey", "")),
        ),
        (
            "mcpEnabled",
            json!(bool_at(&parsed, "mcpEnabled").unwrap_or(false)),
        ),
        (
            "mcpPermissionMode",
            json!(string_or_default(&parsed, "mcpPermissionMode", "full")),
        ),
        (
            "mcpAllowRecording",
            json!(bool_at(&parsed, "mcpAllowRecording").unwrap_or(true)),
        ),
        (
            "mcpAllowTranscriptEdit",
            json!(bool_at(&parsed, "mcpAllowTranscriptEdit").unwrap_or(true)),
        ),
        (
            "mcpAllowDestructive",
            json!(bool_at(&parsed, "mcpAllowDestructive").unwrap_or(false)),
        ),
        (
            "mcpAllowSettingsUpdate",
            json!(bool_at(&parsed, "mcpAllowSettingsUpdate").unwrap_or(false)),
        ),
        (
            "mcpAllowModelManagement",
            json!(bool_at(&parsed, "mcpAllowModelManagement").unwrap_or(true)),
        ),
        (
            "mcpNotifyOnMutation",
            json!(bool_at(&parsed, "mcpNotifyOnMutation").unwrap_or(true)),
        ),
        (
            "mcpAuditLogEnabled",
            json!(bool_at(&parsed, "mcpAuditLogEnabled").unwrap_or(true)),
        ),
    ] {
        set(&mut config, key, value);
    }
    let mut asr_source = config.clone();
    if let Some(asr) = parsed.get("asr") {
        set(&mut asr_source, "asr", asr.clone());
    }
    let asr_config = normalize_asr_config(&asr_source);
    set(&mut config, "asr", asr_config);

    if config
        .get("textReplacementSets")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty)
        && let Some(rules) = parsed.get("textReplacements").and_then(Value::as_array)
        && !rules.is_empty()
    {
        set(
            &mut config,
            "textReplacementSets",
            json!([{
                "id": "default-set",
                "name": default_rule_set_name,
                "enabled": true,
                "ignoreCase": false,
                "rules": map_legacy_text_replacement_rules(rules),
            }]),
        );
    }

    if config
        .get("hotwordSets")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty)
        && let Some(words) = parsed.get("hotwords").and_then(Value::as_array)
        && !words.is_empty()
    {
        let rules = words
            .iter()
            .enumerate()
            .filter_map(|(index, value)| {
                value
                    .as_str()
                    .map(|text| json!({ "id": format!("hw-{index}"), "text": text }))
            })
            .collect::<Vec<_>>();
        set(
            &mut config,
            "hotwordSets",
            json!([{
                "id": "default-hotword-set",
                "name": default_rule_set_name,
                "enabled": true,
                "rules": rules,
            }]),
        );
    }

    if let Some(object) = config.as_object_mut() {
        for key in [
            "punctuationModelPath",
            "vadModelPath",
            "vadBufferSize",
            "vadBuffer",
            "recognitionModelPath",
            "offlineModelPath",
            "modelPath",
            "autoPolish",
            "autoPolishFrequency",
            "autoTranslate",
            "autoSummary",
            "modelDownloadMirror",
        ] {
            object.remove(key);
        }
    }

    normalize_network_fields(&parsed, &mut config);
    sanitize_typed_config_fields(&mut config);
    config
}

fn sanitize_typed_config_fields(config: &mut Value) {
    let Some(config) = config.as_object_mut() else {
        return;
    };
    let defaults = default_config().as_object().cloned().unwrap_or_default();

    if let Some(gpu) = config.get("gpuAcceleration").and_then(Value::as_str) {
        match gpu {
            "coreml" => {
                config.insert("gpuAcceleration".to_string(), json!("metal"));
            }
            "directml" => {
                config.insert("gpuAcceleration".to_string(), json!("auto"));
            }
            _ => {}
        }
    }

    if let Some(font) = config.get("font").and_then(Value::as_str) {
        match font {
            "arial" => {
                config.insert("font".to_string(), json!("sans"));
            }
            "georgia" => {
                config.insert("font".to_string(), json!("serif"));
            }
            _ => {}
        }
    }

    for (key, allowed) in [
        (
            "appLanguage",
            &["auto", "en", "zh", "zh-TW", "ja", "ko"][..],
        ),
        ("theme", &["auto", "light", "dark"][..]),
        ("font", &["system", "sans", "rounded", "serif", "mono"][..]),
        ("logLevel", &["trace", "debug", "info", "warn", "error"][..]),
        ("projectsViewMode", &["list", "grid", "table"][..]),
        ("voiceTypingMode", &["hold", "toggle"][..]),
        (
            "gpuAcceleration",
            &["auto", "cpu", "vulkan", "metal", "cuda"][..],
        ),
        (
            "githubMirror",
            &["auto", "direct", "ghnet", "ghproxy", "custom"][..],
        ),
        (
            "huggingfaceMirror",
            &["auto", "direct", "hf-mirror", "custom"][..],
        ),
        ("meteredDownloadPolicy", &["allow", "ask", "block"][..]),
    ] {
        repair_field_type(config, &defaults, key, |value| {
            value.as_str().is_some_and(|value| allowed.contains(&value))
        });
    }

    for key in [
        "liveRecordShortcut",
        "microphoneId",
        "systemAudioDeviceId",
        "ffmpegPath",
        "streamingModelPath",
        "batchModelPath",
        "livePunctuationModelPath",
        "liveVadModelPath",
        "liveSpeakerSegmentationModelPath",
        "liveSpeakerEmbeddingModelPath",
        "liveAlignmentModelPath",
        "batchPunctuationModelPath",
        "batchVadModelPath",
        "batchSpeakerSegmentationModelPath",
        "batchSpeakerEmbeddingModelPath",
        "batchAlignmentModelPath",
        "githubCustomMirrorUrl",
        "huggingfaceCustomMirrorUrl",
        "captionFontColor",
        "captionTranslationFontColor",
        "captionBackgroundColor",
        "captionStrokeColor",
        "captionLockShortcut",
        "language",
        "summaryTemplateId",
        "translationLanguage",
        "polishKeywords",
        "polishPresetId",
        "polishContext",
        "polishScenario",
        "voiceTypingShortcut",
        "httpServerHost",
        "httpServerApiKey",
        "httpServerIpWhitelist",
    ] {
        repair_field_type(config, &defaults, key, Value::is_string);
    }

    for key in [
        "minimizeToTrayOnExit",
        "autoCheckUpdates",
        "autoDownloadUpdates",
        "muteDuringRecording",
        "keepMicrophoneActive",
        "ffmpegEnabled",
        "lockWindow",
        "alwaysOnTop",
        "startOnLaunch",
        "enableTimeline",
        "enableITN",
        "batchVadEnabled",
        "summaryEnabled",
        "voiceTypingEnabled",
        "httpServerEnabled",
        "mcpEnabled",
        "mcpAllowRecording",
        "mcpAllowTranscriptEdit",
        "mcpAllowDestructive",
        "mcpAllowSettingsUpdate",
        "mcpAllowModelManagement",
        "mcpNotifyOnMutation",
        "mcpAuditLogEnabled",
        "realtimeTranslationEnabled",
        "voiceTypingRealtimePreview",
        "captionTextStroke",
        "captionTextShadow",
        "liveSpeakerDiarizationEnabled",
        "batchSpeakerDiarizationEnabled",
    ] {
        repair_field_type(config, &defaults, key, Value::is_boolean);
    }

    for key in [
        "configVersion",
        "maxConcurrent",
        "httpServerPort",
        "httpServerMaxConcurrent",
        "httpServerMaxQueueSize",
        "httpServerMaxStreaming",
        "httpServerMaxUploadSizeMB",
        "httpServerJobTtlMinutes",
    ] {
        repair_field_type(config, &defaults, key, |value| value.as_i64().is_some());
    }

    for key in [
        "microphoneBoost",
        "captionWindowWidth",
        "captionFontSize",
        "captionTranslationFontSize",
        "captionBackgroundOpacity",
        "captionStrokeWidth",
        "captionDisappearDelay",
        "liveVadBufferSize",
        "batchVadBufferSize",
        "llmRequestTimeoutSeconds",
    ] {
        repair_field_type(config, &defaults, key, Value::is_number);
    }

    for key in [
        "summaryCustomTemplates",
        "polishCustomPresets",
        "textReplacementSets",
        "hotwordSets",
        "polishKeywordSets",
        "speakerProfiles",
        "hotwords",
        "textReplacements",
    ] {
        repair_field_type(config, &defaults, key, Value::is_array);
    }

    repair_field_type(config, &defaults, "historyAudioRetentionDays", |value| {
        value.is_null() || value.as_i64().is_some()
    });
    repair_field_type(config, &defaults, "mcpPermissionMode", |value| {
        value
            .as_str()
            .is_some_and(|mode| matches!(mode, "full" | "read_only" | "granular"))
    });
    repair_field_type(config, &defaults, "captionDisplayMode", |value| {
        value
            .as_str()
            .is_some_and(|m| matches!(m, "bilingual" | "translation" | "original"))
    });
    repair_field_type(config, &defaults, "captionBilingualOrder", |value| {
        value
            .as_str()
            .is_some_and(|o| matches!(o, "original_first" | "translation_first"))
    });
    repair_field_type(config, &defaults, "captionWindowX", |value| {
        value.is_null() || value.as_f64().is_some()
    });
    repair_field_type(config, &defaults, "captionWindowY", |value| {
        value.is_null() || value.as_f64().is_some()
    });
    repair_field_type(config, &defaults, "captionDisplayPriority", |value| {
        value.as_str().is_some_and(|p| {
            matches!(
                p,
                "original_main" | "translation_main" | "original_only" | "translation_only"
            )
        })
    });
    repair_field_type(config, &defaults, "captionTextAlign", |value| {
        value
            .as_str()
            .is_some_and(|a| matches!(a, "left" | "center" | "right"))
    });
    repair_field_type(
        config,
        &defaults,
        "realtimeTranslationSourceLanguage",
        |value| value.as_str().is_some_and(|s| !s.trim().is_empty()),
    );
    repair_field_type(
        config,
        &defaults,
        "realtimeTranslationTargetLanguage",
        |value| value.as_str().is_some_and(|s| !s.trim().is_empty()),
    );
    repair_field_type(config, &defaults, "realtimeTranslationEngine", |value| {
        value
            .as_str()
            .is_some_and(|engine| matches!(engine, "onnx" | "llama-cpp" | "online"))
    });
    repair_field_type(config, &defaults, "realtimeTranslationModelId", |value| {
        value.is_null() || value.as_str().is_some_and(|s| !s.trim().is_empty())
    });
    repair_field_type(config, &defaults, "localModelReleaseMode", |value| {
        value
            .as_str()
            .is_some_and(|mode| matches!(mode, "immediate" | "standard" | "never"))
    });
    repair_field_type(config, &defaults, "keepLiveAsrResident", |value| {
        value.is_boolean()
    });
    repair_field_type(config, &defaults, "gameModeEnabled", |value| {
        value.is_boolean()
    });
    repair_field_type(config, &defaults, "gameModeProcessList", |value| {
        value.is_string()
    });
}

fn repair_field_type(
    config: &mut Map<String, Value>,
    defaults: &Map<String, Value>,
    key: &str,
    is_valid: impl Fn(&Value) -> bool,
) {
    if config.get(key).is_none_or(is_valid) {
        return;
    }
    if let Some(default) = defaults.get(key) {
        config.insert(key.to_string(), default.clone());
    } else {
        config.remove(key);
    }
}

fn merge_default(source: Value) -> Value {
    let mut base = as_object_clone(&default_config()).unwrap_or_default();
    if let Some(source_object) = source.as_object() {
        for (key, value) in source_object {
            base.insert(key.clone(), value.clone());
        }
    }
    Value::Object(base)
}

fn is_online_asr_engine(engine: Option<&str>) -> bool {
    matches!(engine, Some("online") | Some("volcengine-doubao"))
}

fn normalize_asr_providers(providers: Option<&Value>) -> Value {
    let mut online = Map::new();
    let online_providers_val = providers.and_then(|v| v.get("online"));

    for provider in online_asr_providers() {
        let existing = online_providers_val.and_then(|v| v.get(&provider.id));

        let existing = if provider.id == VOLCENGINE_DOUBAO_PROVIDER_ID && existing.is_none() {
            providers.and_then(|v| v.get(VOLCENGINE_DOUBAO_LEGACY_PROVIDER_KEY))
        } else {
            existing
        };

        let mut norm = match provider.defaults.as_object() {
            Some(obj) => obj.clone(),
            None => continue,
        };
        if let Some(existing_obj) = existing.and_then(Value::as_object) {
            for (k, default_v) in &norm.clone() {
                if let Some(existing_v) = existing_obj.get(k)
                    && std::mem::discriminant(existing_v) == std::mem::discriminant(default_v)
                {
                    if let (Some(ext_s), Some(def_s)) = (existing_v.as_str(), default_v.as_str()) {
                        let ext_s = ext_s.trim();
                        if ext_s.is_empty() && !def_s.is_empty() {
                            continue;
                        }
                        if provider.id == VOLCENGINE_DOUBAO_PROVIDER_ID {
                            if k == "batchEndpoint"
                                && (ext_s.contains("idle/submit") || ext_s.ends_with("/submit"))
                            {
                                continue;
                            }
                            if k == "batchResourceId"
                                && (ext_s == "volc.bigasr.auc_idle" || ext_s == "volc.seedasr.auc")
                            {
                                continue;
                            }
                        }
                        norm.insert(k.clone(), Value::String(ext_s.to_string()));
                    } else {
                        norm.insert(k.clone(), existing_v.clone());
                    }
                }
            }

            if let Some(added_models) = existing_obj.get("addedModels").and_then(Value::as_array) {
                let clean_added: Vec<Value> = added_models
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| Value::String(s.to_string()))
                    .collect();
                norm.insert("addedModels".to_string(), Value::Array(clean_added));
            }
        }
        online.insert(provider.id.clone(), Value::Object(norm));
    }

    json!({
        "online": online
    })
}

fn has_valid_asr_config(config: &Value) -> bool {
    let Some(selections) = config
        .get("asr")
        .and_then(|value| value.get("selections"))
        .and_then(Value::as_object)
    else {
        return false;
    };

    for (slot, expected_mode) in [
        ("live", "streaming"),
        ("caption", "streaming"),
        ("voiceTyping", "streaming"),
        ("batch", "batch"),
    ] {
        let Some(selection) = selections.get(slot).and_then(Value::as_object) else {
            return false;
        };
        let engine = selection.get("engine").and_then(Value::as_str);
        if !matches!(
            engine,
            Some("local") | Some("local-sherpa") | Some("online")
        ) {
            return false;
        }
        if selection.get("mode").and_then(Value::as_str) != Some(expected_mode) {
            return false;
        }
        if !selection.get("modelPath").is_some_and(Value::is_string) {
            return false;
        }
        if engine == Some("online") {
            let provider_id = selection.get("providerId").and_then(Value::as_str);
            if provider_id.is_none()
                || !online_asr_providers()
                    .iter()
                    .any(|p| Some(p.id.as_str()) == provider_id)
            {
                return false;
            }
            if !selection.get("profileId").is_some_and(Value::is_string) {
                return false;
            }
        }
    }

    config
        .get("asr")
        .and_then(|v| v.get("providers"))
        .and_then(Value::as_object)
        .is_some()
}

fn has_valid_or_legacy_current_asr_config(config: &Value) -> bool {
    if has_valid_asr_config(config) {
        return true;
    }
    let Some(asr) = config.get("asr") else {
        return false;
    };
    let Some(selections) = asr.get("selections") else {
        return false;
    };
    for (slot, expected_mode) in [
        ("live", "streaming"),
        ("caption", "streaming"),
        ("voiceTyping", "streaming"),
        ("batch", "batch"),
    ] {
        let Some(selection) = selections.get(slot).and_then(Value::as_object) else {
            return false;
        };
        if !matches!(
            selection.get("engine").and_then(Value::as_str),
            Some("local") | Some("local-sherpa")
        ) {
            return false;
        }
        if selection.get("mode").and_then(Value::as_str) != Some(expected_mode) {
            return false;
        }
        if !selection.get("modelPath").is_some_and(Value::is_string) {
            return false;
        }
    }
    asr.get("providers").is_none()
}

fn normalize_asr_selection(
    existing: Option<&Value>,
    expected_mode: &str,
    fallback_model_path: String,
) -> Value {
    if is_online_asr_engine(
        existing
            .and_then(|value| value.get("engine"))
            .and_then(Value::as_str),
    ) {
        let provider_id = existing
            .and_then(|value| value.get("providerId"))
            .and_then(non_empty_str)
            .filter(|value| online_asr_providers().iter().any(|p| p.id == *value))
            .unwrap_or(VOLCENGINE_DOUBAO_PROVIDER_ID);
        let profile_id = existing
            .and_then(|value| value.get("profileId"))
            .and_then(non_empty_str)
            .map(str::to_string)
            .unwrap_or_else(|| {
                online_asr_providers()
                    .iter()
                    .find(|p| p.id == provider_id)
                    .map(|p| p.profile_id.clone())
                    .unwrap_or_default()
            });
        return json!({
            "engine": "online",
            "mode": expected_mode,
            "modelId": Value::Null,
            "modelPath": "",
            "providerId": provider_id,
            "profileId": profile_id,
        });
    }

    let model_id = existing
        .and_then(|value| value.get("modelId"))
        .filter(|value| value.is_string() || value.is_null())
        .cloned()
        .unwrap_or(Value::Null);
    let model_path = existing
        .and_then(|value| value.get("modelPath"))
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
        .unwrap_or(fallback_model_path);

    json!({
        "engine": "local",
        "mode": expected_mode,
        "modelId": model_id,
        "modelPath": model_path,
    })
}

fn normalize_asr_config(config: &Value) -> Value {
    let streaming_model_path = string_at(config, "streamingModelPath").unwrap_or_default();
    let batch_model_path = string_at(config, "batchModelPath")
        .or_else(|| string_at(config, "offlineModelPath"))
        .unwrap_or_default();
    let selections = config.get("asr").and_then(|value| value.get("selections"));
    let providers = config.get("asr").and_then(|value| value.get("providers"));

    let existing_selection = |slot: &str| selections.and_then(|value| value.get(slot));

    json!({
        "selections": {
            "live": normalize_asr_selection(
                existing_selection("live"),
                "streaming",
                streaming_model_path.clone(),
            ),
            "caption": normalize_asr_selection(
                existing_selection("caption"),
                "streaming",
                streaming_model_path.clone(),
            ),
            "voiceTyping": normalize_asr_selection(
                existing_selection("voiceTyping"),
                "streaming",
                streaming_model_path,
            ),
            "batch": normalize_asr_selection(
                existing_selection("batch"),
                "batch",
                batch_model_path,
            ),
        },
        "providers": normalize_asr_providers(providers),
    })
}

fn normalize_log_level(value: Option<&Value>) -> &'static str {
    match value.and_then(Value::as_str) {
        Some("trace") => "trace",
        Some("debug") => "debug",
        Some("info") => "info",
        Some("warn") => "warn",
        Some("error") => "error",
        _ => "info",
    }
}

fn normalize_summary_custom_templates(value: Option<&Value>) -> Value {
    let mut seen = HashSet::new();
    let mut normalized = Vec::new();
    let Some(templates) = value.and_then(Value::as_array) else {
        return json!([]);
    };

    for (index, template) in templates.iter().enumerate() {
        let Some(object) = template.as_object() else {
            continue;
        };
        let id = object
            .get("id")
            .and_then(non_empty_str)
            .map(str::to_string)
            .unwrap_or_else(|| {
                format!(
                    "summary-template-{}",
                    hash_string(&format!(
                        "{}-{}-{index}",
                        object
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default(),
                        object
                            .get("instructions")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                    ))
                )
            });
        if !seen.insert(id.clone()) {
            continue;
        }
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        let instructions = object
            .get("instructions")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        if name.is_empty() || instructions.is_empty() {
            continue;
        }
        normalized.push(json!({ "id": id, "name": name, "instructions": instructions }));
    }

    Value::Array(normalized)
}

fn coerce_summary_template_id(
    template_id: Option<&str>,
    custom_templates: Option<&Value>,
) -> String {
    if template_id.is_some_and(|id| BUILTIN_SUMMARY_TEMPLATE_IDS.contains(&id)) {
        return template_id.unwrap().to_string();
    }
    if let Some(custom_id) = template_id
        && custom_templates
            .and_then(Value::as_array)
            .is_some_and(|templates| {
                templates
                    .iter()
                    .any(|template| template.get("id").and_then(Value::as_str) == Some(custom_id))
            })
    {
        return custom_id.to_string();
    }
    DEFAULT_SUMMARY_TEMPLATE_ID.to_string()
}

fn normalize_polish_custom_presets(value: Option<&Value>) -> Value {
    let mut seen = HashSet::new();
    let mut normalized = Vec::new();
    let Some(presets) = value.and_then(Value::as_array) else {
        return json!([]);
    };

    for (index, preset) in presets.iter().enumerate() {
        let Some(object) = preset.as_object() else {
            continue;
        };
        let id = object
            .get("id")
            .and_then(non_empty_str)
            .map(str::to_string)
            .unwrap_or_else(|| {
                format!(
                    "custom-{}",
                    hash_string(&format!(
                        "{}-{}-{index}",
                        object
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default(),
                        object
                            .get("context")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                    ))
                )
            });
        if !seen.insert(id.clone()) {
            continue;
        }
        let context = object
            .get("context")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        if context.is_empty() {
            continue;
        }
        let name = object
            .get("name")
            .and_then(non_empty_str)
            .map(str::to_string)
            .unwrap_or_else(|| build_imported_preset_name(None, context));
        normalized.push(json!({ "id": id, "name": name, "context": context }));
    }

    Value::Array(normalized)
}

fn coerce_polish_preset_id(preset_id: Option<&str>, custom_presets: Option<&Value>) -> String {
    if preset_id.is_some_and(|id| BUILTIN_POLISH_PRESET_IDS.contains(&id)) {
        return preset_id.unwrap().to_string();
    }
    if let Some(custom_id) = preset_id
        && custom_presets
            .and_then(Value::as_array)
            .is_some_and(|presets| {
                presets
                    .iter()
                    .any(|preset| preset.get("id").and_then(Value::as_str) == Some(custom_id))
            })
    {
        return custom_id.to_string();
    }
    DEFAULT_POLISH_PRESET_ID.to_string()
}

fn migrate_legacy_polish_selection(
    preset_id: Option<&str>,
    scenario: Option<&str>,
    context: Option<&str>,
    existing_custom_presets: &Value,
    preferred_name: Option<&str>,
) -> (String, Value) {
    let custom_presets = normalize_polish_custom_presets(Some(existing_custom_presets));
    let coerced = coerce_polish_preset_id(preset_id, Some(&custom_presets));
    if preset_id.is_some_and(|id| id == coerced) {
        return (coerced, custom_presets);
    }
    if scenario.is_some_and(|value| BUILTIN_POLISH_PRESET_IDS.contains(&value)) {
        return (scenario.unwrap().to_string(), custom_presets);
    }
    let context = context.unwrap_or_default().trim();
    if context.is_empty() {
        return (DEFAULT_POLISH_PRESET_ID.to_string(), custom_presets);
    }
    ensure_polish_custom_preset(&custom_presets, context, preferred_name)
}

fn ensure_polish_custom_preset(
    existing_custom_presets: &Value,
    context: &str,
    preferred_name: Option<&str>,
) -> (String, Value) {
    let normalized_context = context.trim();
    let mut custom_presets = normalize_polish_custom_presets(Some(existing_custom_presets))
        .as_array()
        .cloned()
        .unwrap_or_default();
    if let Some(existing) = custom_presets.iter().find(|preset| {
        preset
            .get("context")
            .and_then(Value::as_str)
            .is_some_and(|value| value.trim().eq_ignore_ascii_case(normalized_context))
    }) {
        return (
            existing
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or(DEFAULT_POLISH_PRESET_ID)
                .to_string(),
            Value::Array(custom_presets),
        );
    }

    let preset_id = format!("custom-{}", hash_string(normalized_context));
    custom_presets.push(json!({
        "id": preset_id,
        "name": build_imported_preset_name(preferred_name, normalized_context),
        "context": normalized_context,
    }));
    (preset_id, Value::Array(custom_presets))
}

fn build_imported_preset_name(preferred_name: Option<&str>, context: &str) -> String {
    let base = preferred_name
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("Imported Preset");
    format!("{} ({})", base, &hash_string(context)[0..6])
}

fn normalize_polish_keyword_sets(value: Option<&Value>) -> Value {
    let mut seen = HashSet::new();
    let mut normalized = Vec::new();
    let Some(sets) = value.and_then(Value::as_array) else {
        return json!([]);
    };

    for (index, set_value) in sets.iter().enumerate() {
        let Some(object) = set_value.as_object() else {
            continue;
        };
        let keywords = object
            .get("keywords")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let name = object
            .get("name")
            .and_then(non_empty_str)
            .map(str::to_string)
            .unwrap_or_else(|| build_fallback_polish_keyword_set_name(keywords, index));
        let id = object
            .get("id")
            .and_then(non_empty_str)
            .map(str::to_string)
            .unwrap_or_else(|| {
                format!(
                    "polish-keywords-{}",
                    hash_string(&format!("{name}-{keywords}-{index}"))
                )
            });
        if !seen.insert(id.clone()) {
            continue;
        }
        normalized.push(json!({
            "id": id,
            "name": name,
            "enabled": object.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            "keywords": keywords,
        }));
    }

    Value::Array(normalized)
}

fn migrate_legacy_polish_keywords(
    legacy_keywords: Option<&str>,
    existing_sets: Option<&Value>,
) -> Value {
    let normalized_sets = normalize_polish_keyword_sets(existing_sets);
    let normalized_keywords = legacy_keywords.unwrap_or_default().trim();
    if normalized_keywords.is_empty() {
        return normalized_sets;
    }

    let mut sets = normalized_sets.as_array().cloned().unwrap_or_default();
    if let Some(existing_index) = sets.iter().position(|set| {
        set.get("keywords")
            .and_then(Value::as_str)
            .is_some_and(|keywords| keywords.trim() == normalized_keywords)
    }) {
        if sets[existing_index].get("enabled").and_then(Value::as_bool) == Some(true) {
            return Value::Array(sets);
        }
        if let Some(object) = sets[existing_index].as_object_mut() {
            object.insert("enabled".to_string(), json!(true));
        }
        return Value::Array(sets);
    }

    sets.push(json!({
        "id": format!("polish-keywords-{}", hash_string(normalized_keywords)),
        "name": format!("Imported Keywords ({})", &hash_string(normalized_keywords)[0..6]),
        "enabled": true,
        "keywords": normalized_keywords,
    }));
    Value::Array(sets)
}

fn build_fallback_polish_keyword_set_name(keywords: &str, index: usize) -> String {
    let trimmed = keywords.trim();
    if trimmed.is_empty() {
        format!("Untitled Keywords {}", index + 1)
    } else {
        format!("Imported Keywords ({})", &hash_string(trimmed)[0..6])
    }
}

fn normalize_speaker_profiles(value: Option<&Value>) -> Value {
    let profiles = value
        .and_then(Value::as_array)
        .map(|profiles| {
            profiles
                .iter()
                .filter_map(normalize_speaker_profile)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Value::Array(profiles)
}

fn normalize_speaker_profile(value: &Value) -> Option<Value> {
    let object = value.as_object()?;
    let id = object.get("id").and_then(non_empty_str)?.to_string();
    let samples = object
        .get("samples")
        .and_then(Value::as_array)
        .map(|samples| {
            samples
                .iter()
                .filter_map(normalize_speaker_profile_sample)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Some(json!({
        "id": id,
        "name": object.get("name").and_then(non_empty_str).unwrap_or("Speaker Profile"),
        "enabled": object.get("enabled").and_then(Value::as_bool).unwrap_or(true),
        "samples": samples,
    }))
}

fn normalize_speaker_profile_sample(value: &Value) -> Option<Value> {
    let object = value.as_object()?;
    let id = object.get("id").and_then(non_empty_str)?.to_string();
    let file_path = object.get("filePath").and_then(non_empty_str)?.to_string();
    Some(json!({
        "id": id,
        "filePath": file_path,
        "sourceName": object.get("sourceName").and_then(non_empty_str).unwrap_or("Sample"),
        "durationSeconds": object.get("durationSeconds").and_then(Value::as_f64).filter(|value| value.is_finite()).unwrap_or(0.0).max(0.0),
    }))
}

fn map_legacy_text_replacement_rules(rules: &[Value]) -> Vec<Value> {
    rules
        .iter()
        .map(|rule| {
            json!({
                "id": rule.get("id").cloned().unwrap_or(Value::Null),
                "from": rule.get("from").cloned().unwrap_or(Value::Null),
                "to": rule.get("to").cloned().unwrap_or(Value::Null),
            })
        })
        .collect()
}

fn ensure_llm_state(source: &Value) -> Value {
    let mut custom_providers =
        normalize_stored_custom_providers(source.pointer("/llmSettings/customProviders"));
    if needs_legacy_openai_compatible_provider(source) {
        custom_providers.insert(
            LEGACY_OPENAI_COMPATIBLE_PROVIDER.to_string(),
            json!({
                "id": LEGACY_OPENAI_COMPATIBLE_PROVIDER,
                "name": "OpenAI Compatible",
                "strategy": "openai_compatible",
                "createdAt": LEGACY_OPENAI_COMPATIBLE_CREATED_AT,
            }),
        );
    }

    let current_provider = normalize_provider(
        source
            .pointer("/llmSettings/activeProvider")
            .or_else(|| source.get("llmServiceType"))
            .or_else(|| source.pointer("/llm/provider")),
    );
    let mut providers = normalize_stored_providers(
        source.pointer("/llmSettings/providers"),
        Some(&custom_providers),
    );

    if let Some(llm) = source.get("llm").and_then(Value::as_object) {
        let provider = normalize_provider(llm.get("provider"));
        providers.insert(
            provider.clone(),
            sanitize_provider_setting(
                &provider,
                Some(provider_setting_from_values(
                    llm.get("baseUrl").and_then(trimmed_string),
                    llm.get("apiKey").and_then(trimmed_string),
                    llm.get("apiPath").and_then(trimmed_string),
                    llm.get("apiVersion").and_then(trimmed_string),
                )),
                Some(&custom_providers),
            ),
        );
    } else {
        let legacy_setting = provider_setting_from_values(
            first_trimmed(source, &["llmBaseUrl", "aiBaseUrl", "baseUrl"]),
            first_trimmed(source, &["llmApiKey", "aiApiKey", "apiKey"]),
            first_trimmed(source, &["llmApiPath", "aiApiPath", "apiPath"]),
            first_trimmed(source, &["llmApiVersion", "aiApiVersion", "apiVersion"]),
        );
        if legacy_setting.as_object().is_some_and(|setting| {
            setting
                .values()
                .any(|value| value.as_str().is_some_and(|text| !text.is_empty()))
        }) {
            let current = providers.get(&current_provider).cloned();
            providers.insert(
                current_provider.clone(),
                sanitize_provider_setting(
                    &current_provider,
                    merge_object_values(legacy_setting, current),
                    Some(&custom_providers),
                ),
            );
        }
    }

    providers.insert(
        current_provider.clone(),
        sanitize_provider_setting(
            &current_provider,
            providers.get(&current_provider).cloned(),
            Some(&custom_providers),
        ),
    );

    let models = normalize_stored_models(source.pointer("/llmSettings/models"));
    let model_order =
        normalize_stored_model_order(source.pointer("/llmSettings/modelOrder"), &models);
    let model_discovery =
        normalize_stored_model_discovery(source.pointer("/llmSettings/modelDiscovery"));
    let selections =
        normalize_stored_selections(source.pointer("/llmSettings/selections"), &models);

    let mut settings = json!({
        "activeProvider": current_provider,
        "customProviders": custom_providers,
        "providers": providers,
        "models": models,
        "modelOrder": model_order,
        "modelDiscovery": model_discovery,
        "selections": selections,
    });

    settings = bootstrap_missing_model_selections(settings, resolve_legacy_bootstrap_model(source));
    settings = apply_legacy_temperature(settings, source.pointer("/llm/temperature"));
    ensure_summary_model_selection(settings)
}

fn normalize_provider(value: Option<&Value>) -> String {
    let Some(provider) = value.and_then(Value::as_str) else {
        return DEFAULT_LLM_PROVIDER.to_string();
    };
    normalize_provider_str(provider)
}

fn is_translation_only_provider(provider: &str) -> bool {
    matches!(
        provider,
        "google_translate"
            | "google_translate_free"
            | "deepl"
            | "microsoft_translator"
            | "libre_translate"
            | "deeplx"
            | "baidu_translate"
            | "youdao_translate"
    )
}

fn normalize_provider_str(provider: &str) -> String {
    if is_custom_provider_id(provider) {
        return provider.to_string();
    }
    if is_translation_only_provider(provider) {
        return provider.to_string();
    }
    if provider == "openai_compatible" || provider == "open_ai_compatible" {
        return LEGACY_OPENAI_COMPATIBLE_PROVIDER.to_string();
    }

    if let Some(llm_provider) = crate::llm::providers::find_llm_provider_by_id_or_alias(provider) {
        return llm_provider.id.clone();
    }

    DEFAULT_LLM_PROVIDER.to_string()
}

fn is_custom_provider_id(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("custom-") else {
        return false;
    };
    !rest.is_empty()
        && rest
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
        && !rest.starts_with('-')
        && !rest.ends_with('-')
}

fn provider_strategy_from_custom_providers<'a>(
    provider: &str,
    custom_providers: Option<&'a Map<String, Value>>,
) -> Option<&'a str> {
    custom_providers?
        .get(provider)?
        .get("strategy")
        .and_then(Value::as_str)
}

fn provider_defaults(
    provider: &str,
    custom_providers: Option<&Map<String, Value>>,
) -> Map<String, Value> {
    if is_custom_provider_id(provider) {
        let api_path = match provider_strategy_from_custom_providers(provider, custom_providers) {
            Some("openai_responses") => Some("/v1/responses"),
            Some("anthropic") | Some("gemini") => None,
            _ => Some("/v1/chat/completions"),
        };
        let mut defaults = Map::new();
        defaults.insert("apiHost".to_string(), json!(""));
        defaults.insert("apiKey".to_string(), json!(""));
        if let Some(api_path) = api_path {
            defaults.insert("apiPath".to_string(), json!(api_path));
        }
        return defaults;
    }

    if is_translation_only_provider(provider) {
        let mut defaults = Map::new();
        let default_host = match provider {
            "google_translate_free" => "https://translate.googleapis.com/translate_a/single",
            "google_translate" => "https://translation.googleapis.com/language/translate/v2",
            "deepl" => "https://api-free.deepl.com",
            "microsoft_translator" => "https://api.cognitive.microsofttranslator.com",
            "baidu_translate" => "https://fanyi-api.baidu.com/api/trans/vip/translate",
            "youdao_translate" => "https://openapi.youdao.com/api",
            _ => "",
        };
        defaults.insert("apiHost".to_string(), json!(default_host));
        defaults.insert("apiKey".to_string(), json!(""));
        return defaults;
    }

    if let Some(llm_provider) = crate::llm::providers::find_llm_provider_by_id_or_alias(provider) {
        let mut defaults = Map::new();
        defaults.insert("apiHost".to_string(), json!(llm_provider.defaults.api_host));
        defaults.insert("apiKey".to_string(), json!(""));
        if let Some(api_path) = &llm_provider.defaults.api_path {
            defaults.insert("apiPath".to_string(), json!(api_path));
        }
        if let Some(api_version) = &llm_provider.defaults.api_version {
            defaults.insert("apiVersion".to_string(), json!(api_version));
        }
        return defaults;
    }

    let mut defaults = Map::new();
    defaults.insert("apiHost".to_string(), json!(""));
    defaults.insert("apiKey".to_string(), json!(""));
    defaults
}

fn sanitize_provider_setting(
    provider: &str,
    setting: Option<Value>,
    custom_providers: Option<&Map<String, Value>>,
) -> Value {
    let defaults = provider_defaults(provider, custom_providers);

    // Google Translate Free is a fixed built-in endpoint. Persisted values are
    // ignored so a stale custom gateway URL (e.g. https://api2.apiaqi.com)
    // cannot break the free translation path.
    if provider == "google_translate_free" {
        return Value::Object(defaults);
    }

    let mut merged = defaults;
    if let Some(setting_object) = setting.and_then(|value| value.as_object().cloned()) {
        for key in [
            "apiHost",
            "apiKey",
            "apiPath",
            "apiVersion",
            "appId",
            "apiRegion",
        ] {
            if let Some(value) = setting_object.get(key) {
                merged.insert(key.to_string(), value.clone());
            }
        }
    }
    Value::Object(merged)
}

fn normalize_stored_custom_providers(value: Option<&Value>) -> Map<String, Value> {
    let mut custom_providers = Map::new();
    let Some(object) = value.and_then(Value::as_object) else {
        return custom_providers;
    };

    for (raw_provider, raw_setting) in object {
        let Some(setting) = raw_setting.as_object() else {
            continue;
        };
        let provider = setting
            .get("id")
            .and_then(Value::as_str)
            .map(normalize_provider_str)
            .unwrap_or_else(|| normalize_provider_str(raw_provider));
        if !is_custom_provider_id(&provider) {
            continue;
        }
        let Some(strategy) = setting
            .get("strategy")
            .and_then(Value::as_str)
            .filter(|strategy| {
                matches!(
                    *strategy,
                    "openai_compatible" | "openai_responses" | "anthropic" | "gemini"
                )
            })
        else {
            continue;
        };
        let name = setting
            .get("name")
            .and_then(non_empty_str)
            .unwrap_or(&provider);
        let created_at = setting
            .get("createdAt")
            .and_then(non_empty_str)
            .unwrap_or(LEGACY_OPENAI_COMPATIBLE_CREATED_AT);
        custom_providers.insert(
            provider.clone(),
            json!({
                "id": provider,
                "name": name,
                "strategy": strategy,
                "createdAt": created_at,
            }),
        );
    }

    custom_providers
}

fn needs_legacy_openai_compatible_provider(source: &Value) -> bool {
    let is_legacy_provider = |value: Option<&Value>| {
        matches!(
            value.and_then(Value::as_str),
            Some("open_ai_compatible" | "openai_compatible")
        )
    };

    if is_legacy_provider(source.pointer("/llmSettings/activeProvider"))
        || is_legacy_provider(source.pointer("/llm/provider"))
        || is_legacy_provider(source.get("llmServiceType"))
    {
        return true;
    }

    if source
        .pointer("/llmSettings/providers")
        .and_then(Value::as_object)
        .is_some_and(|providers| {
            providers
                .keys()
                .any(|provider| provider == "open_ai_compatible" || provider == "openai_compatible")
        })
    {
        return true;
    }

    source
        .pointer("/llmSettings/models")
        .and_then(Value::as_object)
        .is_some_and(|models| {
            models.values().any(|entry| {
                matches!(
                    entry.get("provider").and_then(Value::as_str),
                    Some("open_ai_compatible" | "openai_compatible")
                )
            })
        })
}

fn normalize_stored_providers(
    value: Option<&Value>,
    custom_providers: Option<&Map<String, Value>>,
) -> Map<String, Value> {
    let mut providers = Map::new();
    if let Some(object) = value.and_then(Value::as_object) {
        for (raw_provider, raw_setting) in object {
            let provider = normalize_provider(Some(&Value::String(raw_provider.clone())));
            providers.insert(
                provider.clone(),
                sanitize_provider_setting(&provider, Some(raw_setting.clone()), custom_providers),
            );
        }
    }
    providers
}

fn normalize_stored_models(value: Option<&Value>) -> Map<String, Value> {
    let mut models = Map::new();
    let Some(object) = value.and_then(Value::as_object) else {
        return models;
    };
    for raw_entry in object.values() {
        let Some(entry) = raw_entry.as_object() else {
            continue;
        };
        let Some(id) = entry.get("id").and_then(non_empty_str) else {
            continue;
        };
        let Some(model) = entry.get("model").and_then(non_empty_str) else {
            continue;
        };
        let provider = normalize_provider(entry.get("provider"));
        let mut normalized = Map::new();
        normalized.insert("id".to_string(), json!(id));
        normalized.insert("provider".to_string(), json!(provider));
        normalized.insert("model".to_string(), json!(model));
        if let Some(source) = entry
            .get("source")
            .and_then(Value::as_str)
            .filter(|source| matches!(*source, "manual" | "discovered"))
        {
            normalized.insert("source".to_string(), json!(source));
        }
        if let Some(metadata) = normalize_model_metadata(entry.get("metadata")) {
            normalized.insert("metadata".to_string(), metadata);
        }
        if let Some(overrides) = normalize_model_metadata_overrides(entry.get("metadataOverrides"))
        {
            normalized.insert("metadataOverrides".to_string(), overrides);
        }
        models.insert(id.to_string(), Value::Object(normalized));
    }
    models
}

const MODEL_METADATA_KEYS: [&str; 17] = [
    "displayName",
    "inputPrice",
    "outputPrice",
    "cacheReadPrice",
    "cacheWritePrice",
    "contextWindow",
    "maxOutputTokens",
    "knowledgeCutoff",
    "releaseDate",
    "lastUpdated",
    "inputModalities",
    "outputModalities",
    "supportsMultimodal",
    "supportsTools",
    "supportsReasoning",
    "supportsStructuredOutput",
    "supportsPromptCaching",
];

fn normalize_model_metadata(value: Option<&Value>) -> Option<Value> {
    let source = value?.as_object()?;
    let mut metadata = Map::new();
    for key in [
        "displayName",
        "knowledgeCutoff",
        "releaseDate",
        "lastUpdated",
    ] {
        if let Some(value) = source.get(key).and_then(non_empty_str) {
            metadata.insert(key.to_string(), json!(value));
        }
    }
    for key in [
        "inputPrice",
        "outputPrice",
        "cacheReadPrice",
        "cacheWritePrice",
    ] {
        if let Some(value) = source
            .get(key)
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && *value >= 0.0)
        {
            metadata.insert(key.to_string(), json!(value));
        }
    }
    for key in ["contextWindow", "maxOutputTokens"] {
        if let Some(value) = source.get(key).and_then(Value::as_u64) {
            metadata.insert(key.to_string(), json!(value));
        }
    }
    for key in [
        "supportsMultimodal",
        "supportsTools",
        "supportsReasoning",
        "supportsStructuredOutput",
        "supportsPromptCaching",
    ] {
        if let Some(value) = source.get(key).and_then(Value::as_bool) {
            metadata.insert(key.to_string(), json!(value));
        }
    }
    for key in ["inputModalities", "outputModalities"] {
        if let Some(values) =
            normalize_string_values(source.get(key), &["text", "image", "audio", "video", "pdf"])
        {
            metadata.insert(key.to_string(), values);
        }
    }
    if let Some(values) =
        normalize_string_values(source.get("metadataSources"), &["provider", "models_dev"])
    {
        metadata.insert("metadataSources".to_string(), values);
    }
    (!metadata.is_empty()).then_some(Value::Object(metadata))
}

fn normalize_model_metadata_overrides(value: Option<&Value>) -> Option<Value> {
    let source = value?.as_object()?;
    let mut overrides = Map::new();
    for key in MODEL_METADATA_KEYS {
        if source.get(key).and_then(Value::as_bool) == Some(true) {
            overrides.insert(key.to_string(), Value::Bool(true));
        }
    }
    (!overrides.is_empty()).then_some(Value::Object(overrides))
}

fn normalize_string_values(value: Option<&Value>, allowed: &[&str]) -> Option<Value> {
    let mut seen = HashSet::new();
    let values = value?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .filter(|value| allowed.contains(value))
        .filter(|value| seen.insert((*value).to_string()))
        .map(|value| json!(value))
        .collect::<Vec<_>>();
    (!values.is_empty()).then_some(Value::Array(values))
}

fn normalize_stored_model_discovery(value: Option<&Value>) -> Map<String, Value> {
    let mut discovery = Map::new();
    let Some(source) = value.and_then(Value::as_object) else {
        return discovery;
    };
    for (raw_provider, raw_status) in source {
        let Some(status) = raw_status.as_object() else {
            continue;
        };
        let (Some(fetched_at), Some(expires_at)) = (
            status.get("fetchedAt").and_then(non_empty_str),
            status.get("expiresAt").and_then(non_empty_str),
        ) else {
            continue;
        };
        let provider = normalize_provider(Some(&Value::String(raw_provider.clone())));
        discovery.insert(
            provider,
            json!({ "fetchedAt": fetched_at, "expiresAt": expires_at }),
        );
    }
    discovery
}

fn normalize_stored_model_order(value: Option<&Value>, models: &Map<String, Value>) -> Vec<Value> {
    let mut seen = HashSet::new();
    let mut ordered = Vec::new();
    if let Some(order) = value.and_then(Value::as_array) {
        for entry in order {
            if let Some(id) = entry.as_str().filter(|id| models.contains_key(*id))
                && seen.insert(id.to_string())
            {
                ordered.push(json!(id));
            }
        }
    }
    for id in models.keys() {
        if seen.insert(id.clone()) {
            ordered.push(json!(id));
        }
    }
    ordered
}

fn normalize_stored_selections(
    value: Option<&Value>,
    models: &Map<String, Value>,
) -> Map<String, Value> {
    let mut selections = Map::new();
    let Some(object) = value.and_then(Value::as_object) else {
        return selections;
    };
    for key in ["polishModelId", "translationModelId", "summaryModelId"] {
        if let Some(id) = object
            .get(key)
            .and_then(Value::as_str)
            .filter(|id| models.contains_key(*id))
        {
            let model_provider = models
                .get(id)
                .and_then(|m| m.get("provider"))
                .and_then(Value::as_str);
            if matches!(key, "polishModelId" | "summaryModelId")
                && model_provider.is_some_and(is_translation_only_provider)
            {
                continue;
            }
            selections.insert(key.to_string(), json!(id));
        }
    }
    for key in [
        "polishTemperature",
        "translationTemperature",
        "summaryTemperature",
    ] {
        if let Some(value) = normalize_temperature(object.get(key)) {
            selections.insert(key.to_string(), json!(value));
        }
    }
    for key in [
        "polishReasoningEnabled",
        "translationReasoningEnabled",
        "summaryReasoningEnabled",
    ] {
        if let Some(value) = object.get(key).and_then(Value::as_bool) {
            selections.insert(key.to_string(), json!(value));
        }
    }
    for key in [
        "polishReasoningLevel",
        "translationReasoningLevel",
        "summaryReasoningLevel",
    ] {
        if let Some(value) = object
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| matches!(*value, "low" | "medium" | "high"))
        {
            selections.insert(key.to_string(), json!(value));
        }
    }
    selections
}

fn resolve_legacy_bootstrap_model(source: &Value) -> Option<(String, String)> {
    if let Some(providers) = source
        .pointer("/llmSettings/providers")
        .and_then(Value::as_object)
    {
        for (provider, setting) in providers {
            if let Some(model) = setting.get("model").and_then(trimmed_string) {
                return Some((
                    normalize_provider(Some(&Value::String(provider.clone()))),
                    model,
                ));
            }
        }
    }
    let provider = normalize_provider(
        source
            .pointer("/llmSettings/activeProvider")
            .or_else(|| source.pointer("/llm/provider"))
            .or_else(|| source.get("llmServiceType")),
    );
    let model = source
        .pointer("/llm/model")
        .and_then(trimmed_string)
        .or_else(|| first_trimmed(source, &["llmModel", "aiModel", "model"]))?;
    Some((provider, model))
}

fn bootstrap_missing_model_selections(
    mut settings: Value,
    legacy_model: Option<(String, String)>,
) -> Value {
    if settings
        .get("modelOrder")
        .and_then(Value::as_array)
        .is_some_and(|order| !order.is_empty())
    {
        return settings;
    }
    let (provider, model) =
        legacy_model.unwrap_or_else(|| (DEFAULT_LLM_PROVIDER.to_string(), "default".to_string()));
    let model_id = create_model_id(&provider, &model);
    let mut models = Map::new();
    models.insert(
        model_id.clone(),
        json!({ "id": model_id, "provider": provider, "model": model.trim() }),
    );
    set_pointer(&mut settings, "/models", Value::Object(models));
    set_pointer(&mut settings, "/modelOrder", json!([model_id.clone()]));
    set_pointer(
        &mut settings,
        "/selections/translationModelId",
        json!(model_id.clone()),
    );
    if !is_translation_only_provider(&provider) {
        set_pointer(&mut settings, "/selections/polishModelId", json!(model_id));
    }
    settings
}

fn apply_legacy_temperature(mut settings: Value, legacy_temperature: Option<&Value>) -> Value {
    if let Some(temperature) = normalize_temperature(legacy_temperature) {
        if settings.pointer("/selections/polishTemperature").is_none() {
            set_pointer(
                &mut settings,
                "/selections/polishTemperature",
                json!(temperature),
            );
        }
        if settings
            .pointer("/selections/translationTemperature")
            .is_none()
        {
            set_pointer(
                &mut settings,
                "/selections/translationTemperature",
                json!(temperature),
            );
        }
    }
    settings
}

fn ensure_summary_model_selection(mut settings: Value) -> Value {
    if settings.pointer("/selections/summaryModelId").is_some() {
        return settings;
    }
    let Some(polish_model_id) = settings
        .pointer("/selections/polishModelId")
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return settings;
    };
    let Some(provider) = settings
        .pointer(&format!("/models/{polish_model_id}/provider"))
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return settings;
    };
    if !is_translation_only_provider(&provider) {
        set_pointer(
            &mut settings,
            "/selections/summaryModelId",
            json!(polish_model_id),
        );
    }
    settings
}

fn hash_string(value: &str) -> String {
    let mut hash: u32 = 5381;
    for unit in value.encode_utf16() {
        hash = hash.wrapping_shl(5).wrapping_add(hash) ^ u32::from(unit);
    }
    format!("{hash:08x}")
}

fn create_model_id(provider: &str, model: &str) -> String {
    let mut normalized = String::new();
    let mut last_dash = false;
    for ch in model.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            normalized.push(ch);
            last_dash = false;
        } else if !last_dash {
            normalized.push('-');
            last_dash = true;
        }
    }
    let normalized = normalized.trim_matches('-');
    if normalized.is_empty() {
        format!("{provider}-model")
    } else {
        format!("{provider}-{normalized}")
    }
}

fn set(config: &mut Value, key: &str, value: Value) {
    if let Some(object) = config.as_object_mut() {
        object.insert(key.to_string(), value);
    }
}

fn set_pointer(value: &mut Value, pointer: &str, next_value: Value) {
    let parts = pointer
        .trim_start_matches('/')
        .split('/')
        .collect::<Vec<_>>();
    if parts.is_empty() {
        *value = next_value;
        return;
    }
    let mut current = value;
    for part in &parts[..parts.len() - 1] {
        if !current.is_object() {
            *current = json!({});
        }
        let object = current.as_object_mut().expect("object just created");
        current = object
            .entry((*part).to_string())
            .or_insert_with(|| json!({}));
    }
    if let Some(object) = current.as_object_mut() {
        object.insert(parts[parts.len() - 1].to_string(), next_value);
    }
}

fn non_empty_str(value: &Value) -> Option<&str> {
    value
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn trimmed_string(value: &Value) -> Option<String> {
    non_empty_str(value).map(str::to_string)
}

fn string_at(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

fn string_or_default(value: &Value, key: &str, default: &str) -> String {
    value
        .get(key)
        .and_then(non_empty_str)
        .unwrap_or(default)
        .to_string()
}

fn first_string(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| string_at(value, key).filter(|text| !text.is_empty()))
}

fn first_trimmed(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(trimmed_string))
}

fn bool_at(value: &Value, key: &str) -> Option<bool> {
    value.get(key).and_then(Value::as_bool)
}

fn number_or_default(value: &Value, key: &str, default: i64) -> i64 {
    value
        .get(key)
        .and_then(Value::as_i64)
        .filter(|value| *value != 0)
        .unwrap_or(default)
}

fn number_f64_or_default(value: &Value, key: &str, default: f64) -> f64 {
    value.get(key).and_then(Value::as_f64).unwrap_or(default)
}

fn normalize_temperature(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(Value::as_f64)
        .filter(|temperature| *temperature >= 0.0 && *temperature <= 2.0)
}

fn as_object_clone(value: &Value) -> Option<Map<String, Value>> {
    value.as_object().cloned()
}

fn provider_setting_from_values(
    api_host: Option<String>,
    api_key: Option<String>,
    api_path: Option<String>,
    api_version: Option<String>,
) -> Value {
    let mut object = Map::new();
    if let Some(value) = api_host {
        object.insert("apiHost".to_string(), json!(value));
    }
    if let Some(value) = api_key {
        object.insert("apiKey".to_string(), json!(value));
    }
    if let Some(value) = api_path {
        object.insert("apiPath".to_string(), json!(value));
    }
    if let Some(value) = api_version {
        object.insert("apiVersion".to_string(), json!(value));
    }
    Value::Object(object)
}

fn merge_object_values(first: Value, second: Option<Value>) -> Option<Value> {
    let mut object = first.as_object().cloned().unwrap_or_default();
    if let Some(second_object) = second.and_then(|value| value.as_object().cloned()) {
        for (key, value) in second_object {
            object.insert(key, value);
        }
    }
    Some(Value::Object(object))
}
