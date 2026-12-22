use serde_json::json;
use sona_core::config::{
    AppConfig, AppFont, AppLanguagePreference, CURRENT_CONFIG_VERSION, DEFAULT_LLM_PROVIDER,
    default_config, validate_app_config,
};
use sona_core::config::{migrate_app_config, resolve_effective_config};
use sona_core::llm::providers::find_llm_provider_by_id_or_alias;

#[test]
fn default_config_and_llm_provider_manifest_are_core_owned() {
    let config = default_config();
    let provider = find_llm_provider_by_id_or_alias("openai").expect("openai alias should exist");

    assert_eq!(config["configVersion"], json!(CURRENT_CONFIG_VERSION));
    assert_eq!(
        config["llmSettings"]["activeProvider"],
        DEFAULT_LLM_PROVIDER
    );
    assert_eq!(provider.id, "open_ai");
    assert_eq!(provider.defaults.api_host, "https://api.openai.com");
}

#[test]
fn default_config_conforms_to_the_typed_app_config_contract() {
    let config = default_config();
    let typed: AppConfig =
        serde_json::from_value(config).expect("default config should match AppConfig");

    assert_eq!(typed.app_language, Some(AppLanguagePreference::Auto));
    assert_eq!(typed.streaming_model_path.as_deref(), Some(""));
    assert_eq!(typed.batch_model_path.as_deref(), Some(""));
    assert_eq!(typed.language.as_deref(), Some("auto"));
    assert_eq!(typed.caption_translation_font_size, Some(16.0));
    assert_eq!(
        typed.caption_translation_font_color.as_deref(),
        Some("#4EC39D")
    );
    assert_eq!(typed.caption_font_color.as_deref(), Some("#F4F3EF"));
    assert_eq!(typed.caption_background_color.as_deref(), Some("#1E1E21"));
    assert_eq!(typed.caption_stroke_color.as_deref(), Some("#1E1E21"));
    assert_eq!(typed.live_speaker_diarization_enabled, Some(false));
    assert_eq!(typed.batch_speaker_diarization_enabled, Some(false));
}

#[test]
fn typed_app_config_preserves_unknown_future_fields() {
    let mut config = default_config();
    config["futureHostSetting"] = json!({ "enabled": true });

    let typed: AppConfig =
        serde_json::from_value(config).expect("unknown config fields should be preserved");
    let encoded = serde_json::to_value(typed).expect("typed config should serialize");

    assert_eq!(encoded["futureHostSetting"]["enabled"], true);
}

#[test]
fn typed_app_config_validation_rejects_invalid_known_fields() {
    let mut config = default_config();
    config["appLanguage"] = json!(42);

    assert!(validate_app_config(&config).is_err());
}

#[test]
fn current_config_migration_emits_typed_string_ids() {
    let result = migrate_app_config(Some(default_config()), "Default Rules".to_string());

    validate_app_config(&result.config).expect("normalized config should match AppConfig");
    assert_eq!(result.config["summaryTemplateId"], "general");
    assert_eq!(result.config["polishPresetId"], "clean");
}

#[test]
fn current_config_migration_repairs_invalid_typed_scalar_fields() {
    let mut config = default_config();
    config["appLanguage"] = json!(42);
    config["theme"] = json!("neon");
    config["font"] = json!("papyrus");
    config["captionWindowWidth"] = json!("wide");
    config["voiceTypingMode"] = json!("press");
    config["captionTranslationFontSize"] = json!("huge");
    config["captionTranslationFontColor"] = json!(12345);

    let result = migrate_app_config(Some(config), "Default Rules".to_string());

    validate_app_config(&result.config).expect("migration output should match AppConfig");
    assert!(result.migrated);
    assert_eq!(result.config["appLanguage"], "auto");
    assert_eq!(result.config["theme"], "auto");
    assert_eq!(result.config["font"], "system");
    assert_eq!(result.config["captionWindowWidth"], 800);
    assert_eq!(result.config["voiceTypingMode"], "hold");
    assert_eq!(result.config["captionTranslationFontSize"], 16);
    assert_eq!(result.config["captionTranslationFontColor"], "#4EC39D");
}

#[test]
fn current_config_migration_maps_legacy_fonts_and_preserves_rounded() {
    let base = migrate_app_config(Some(default_config()), "Default Rules".to_string()).config;

    let mut arial = base.clone();
    arial["font"] = json!("arial");
    let arial_result = migrate_app_config(Some(arial), "Default Rules".to_string());
    validate_app_config(&arial_result.config).expect("arial migration should match AppConfig");
    assert!(arial_result.migrated);
    assert_eq!(arial_result.config["font"], "sans");

    let mut georgia = base.clone();
    georgia["font"] = json!("georgia");
    let georgia_result = migrate_app_config(Some(georgia), "Default Rules".to_string());
    validate_app_config(&georgia_result.config).expect("georgia migration should match AppConfig");
    assert!(georgia_result.migrated);
    assert_eq!(georgia_result.config["font"], "serif");

    let mut invalid_type = base.clone();
    invalid_type["font"] = json!(123);
    let invalid_type_result = migrate_app_config(Some(invalid_type), "Default Rules".to_string());
    validate_app_config(&invalid_type_result.config)
        .expect("non-string font migration should match AppConfig");
    assert!(invalid_type_result.migrated);
    assert_eq!(invalid_type_result.config["font"], "system");

    let mut legacy_v9 = base.clone();
    legacy_v9["configVersion"] = json!(9);
    legacy_v9["font"] = json!("georgia");
    let legacy_v9_result = migrate_app_config(Some(legacy_v9), "Default Rules".to_string());
    validate_app_config(&legacy_v9_result.config)
        .expect("legacy v9 font migration should match AppConfig");
    assert!(legacy_v9_result.migrated);
    assert_eq!(legacy_v9_result.config["font"], "serif");

    let mut rounded = base;
    rounded["font"] = json!("rounded");
    let rounded_result = migrate_app_config(Some(rounded), "Default Rules".to_string());
    validate_app_config(&rounded_result.config).expect("rounded migration should match AppConfig");
    assert!(!rounded_result.migrated);
    assert_eq!(rounded_result.config["font"], "rounded");

    let alias_sans: AppFont =
        serde_json::from_value(json!("arial")).expect("arial alias should deserialize");
    let alias_serif: AppFont =
        serde_json::from_value(json!("georgia")).expect("georgia alias should deserialize");
    assert_eq!(alias_sans, AppFont::Sans);
    assert_eq!(alias_serif, AppFont::Serif);
}

#[test]
fn migration_normalizes_llm_provider_aliases_from_core_manifest() {
    let mut saved = default_config();
    saved["configVersion"] = json!(7);
    saved["llmSettings"]["activeProvider"] = json!("openai");

    let result = migrate_app_config(Some(saved), "Default Rules".to_string());

    assert_eq!(
        result.config["llmSettings"]["providers"]["open_ai"]["apiHost"],
        "https://api.openai.com"
    );
}

#[test]
fn effective_config_resolution_ignores_legacy_project_defaults() {
    let global = json!({
        "summaryTemplateId": "meeting",
        "summaryCustomTemplates": [],
        "translationLanguage": "zh"
    });
    let project = json!({
        "defaults": {
            "translationLanguage": "ja"
        }
    });

    let resolved = resolve_effective_config(global, Some(project));

    assert_eq!(resolved["summaryTemplateId"], "meeting");
    assert_eq!(resolved["polishPresetId"], "clean");
    assert_eq!(resolved["translationLanguage"], "zh");
}

#[test]
fn migration_normalizes_legacy_gpu_acceleration_options() {
    let mut config_coreml = default_config();
    config_coreml["gpuAcceleration"] = json!("coreml");
    let result_coreml = migrate_app_config(Some(config_coreml), "Default Rules".to_string());
    assert_eq!(result_coreml.config["gpuAcceleration"], "metal");
    assert!(result_coreml.migrated);

    let mut config_directml = default_config();
    config_directml["gpuAcceleration"] = json!("directml");
    let result_directml = migrate_app_config(Some(config_directml), "Default Rules".to_string());
    assert_eq!(result_directml.config["gpuAcceleration"], "auto");
    assert!(result_directml.migrated);

    let mut config_vulkan = default_config();
    config_vulkan["gpuAcceleration"] = json!("vulkan");
    let result_vulkan = migrate_app_config(Some(config_vulkan), "Default Rules".to_string());
    assert_eq!(result_vulkan.config["gpuAcceleration"], "vulkan");
}

#[test]
fn migration_preserves_added_models_for_online_asr_providers() {
    let mut config = default_config();
    config["asr"]["providers"]["online"]["volcengine-doubao"]["addedModels"] =
        json!(["volc.bigasr.auc_turbo", "volc.seedasr.sauc.duration"]);
    config["asr"]["providers"]["online"]["groq-whisper"] = json!({
        "apiKey": "test-key",
        "model": "whisper-large-v3",
        "batchEndpoint": "https://api.groq.com/openai/v1/audio/transcriptions",
        "addedModels": ["whisper-large-v3-turbo", "whisper-large-v3"]
    });

    let result = migrate_app_config(Some(config.clone()), "Default Rules".to_string());

    assert_eq!(
        result.config["asr"]["providers"]["online"]["volcengine-doubao"]["addedModels"],
        json!(["volc.bigasr.auc_turbo", "volc.seedasr.sauc.duration"])
    );
    assert_eq!(
        result.config["asr"]["providers"]["online"]["groq-whisper"]["addedModels"],
        json!(["whisper-large-v3-turbo", "whisper-large-v3"])
    );
}

#[test]
fn migration_enables_ffmpeg_when_legacy_config_has_custom_ffmpeg_path() {
    let mut config = default_config();
    config.as_object_mut().unwrap().remove("ffmpegEnabled");
    config["ffmpegPath"] = json!("C:\\custom\\ffmpeg.exe");

    let result = migrate_app_config(Some(config), "Default Rules".to_string());
    assert_eq!(result.config["ffmpegEnabled"], true);
    assert_eq!(result.config["ffmpegPath"], "C:\\custom\\ffmpeg.exe");

    let mut empty_ffmpeg_config = default_config();
    empty_ffmpeg_config
        .as_object_mut()
        .unwrap()
        .remove("ffmpegEnabled");
    empty_ffmpeg_config["ffmpegPath"] = json!("");

    let empty_result = migrate_app_config(Some(empty_ffmpeg_config), "Default Rules".to_string());
    assert_eq!(empty_result.config["ffmpegEnabled"], false);
}

#[test]
fn migration_populates_and_validates_mcp_config_defaults() {
    let mut legacy_config = default_config();
    let obj = legacy_config.as_object_mut().unwrap();
    obj.remove("mcpEnabled");
    obj.remove("mcpPermissionMode");
    obj.remove("mcpAllowRecording");
    obj.remove("mcpAllowTranscriptEdit");
    obj.remove("mcpAllowDestructive");
    obj.remove("mcpAllowSettingsUpdate");
    obj.remove("mcpAllowModelManagement");
    obj.remove("mcpNotifyOnMutation");
    obj.remove("mcpAuditLogEnabled");

    let result = migrate_app_config(Some(legacy_config), "Default Rules".to_string());
    assert!(result.migrated);
    assert_eq!(result.config["mcpEnabled"], false);
    assert_eq!(result.config["mcpPermissionMode"], "full");
    assert_eq!(result.config["mcpAllowRecording"], true);
    assert_eq!(result.config["mcpAllowTranscriptEdit"], true);
    assert_eq!(result.config["mcpAllowDestructive"], false);
    assert_eq!(result.config["mcpAllowSettingsUpdate"], false);
    assert_eq!(result.config["mcpAllowModelManagement"], true);
    assert_eq!(result.config["mcpNotifyOnMutation"], true);
    assert_eq!(result.config["mcpAuditLogEnabled"], true);

    let typed: AppConfig = serde_json::from_value(result.config.clone())
        .expect("migrated config should deserialize into AppConfig");
    assert_eq!(typed.mcp_enabled, Some(false));
    assert_eq!(typed.mcp_permission_mode.as_deref(), Some("full"));
    assert_eq!(typed.mcp_allow_destructive, Some(false));
}

#[test]
fn migration_populates_live_and_batch_model_paths_and_buffer_sizes_from_legacy_config() {
    let mut legacy_config = default_config();
    legacy_config["configVersion"] = json!(7);
    let obj = legacy_config.as_object_mut().unwrap();
    obj.remove("liveVadBufferSize");
    obj.remove("batchVadBufferSize");
    obj.remove("livePunctuationModelPath");
    obj.remove("batchPunctuationModelPath");
    obj.remove("liveVadModelPath");
    obj.remove("batchVadModelPath");
    legacy_config["punctuationModelPath"] = json!("C:/models/punct.onnx");
    legacy_config["vadModelPath"] = json!("C:/models/vad.onnx");
    legacy_config["vadBufferSize"] = json!(10.0);
    legacy_config["batchModelPath"] = json!("C:/models/batch.onnx");

    let result = migrate_app_config(Some(legacy_config), "Default Rules".to_string());
    assert_eq!(
        result.config["livePunctuationModelPath"],
        "C:/models/punct.onnx"
    );
    assert_eq!(
        result.config["batchPunctuationModelPath"],
        "C:/models/punct.onnx"
    );
    assert_eq!(result.config["liveVadModelPath"], "C:/models/vad.onnx");
    assert_eq!(result.config["batchVadModelPath"], "C:/models/vad.onnx");
    assert_eq!(result.config["liveVadBufferSize"], 10.0);
    assert_eq!(result.config["batchVadBufferSize"], 10.0);
    assert_eq!(result.config["batchModelPath"], "C:/models/batch.onnx");
    assert!(result.config.get("punctuationModelPath").is_none());
    assert!(result.config.get("vadModelPath").is_none());
    assert!(result.config.get("vadBufferSize").is_none());
    assert_eq!(
        result.config["asr"]["selections"]["live"]["engine"],
        "local"
    );
    validate_app_config(&result.config).expect("migrated config should match AppConfig");
}

#[test]
fn migration_preserves_legacy_caption_display_mode_and_bilingual_order() {
    let mut config_translation = default_config();
    config_translation["configVersion"] = json!(7);
    let obj = config_translation.as_object_mut().unwrap();
    obj.remove("captionDisplayPriority");
    obj.insert("captionDisplayMode".to_string(), json!("translation"));
    let result = migrate_app_config(Some(config_translation), "Default Rules".to_string());
    assert_eq!(result.config["captionDisplayPriority"], "translation_only");
    validate_app_config(&result.config).expect("valid config");

    let mut config_original = default_config();
    config_original["configVersion"] = json!(7);
    let obj = config_original.as_object_mut().unwrap();
    obj.remove("captionDisplayPriority");
    obj.insert("captionDisplayMode".to_string(), json!("original"));
    let result = migrate_app_config(Some(config_original), "Default Rules".to_string());
    assert_eq!(result.config["captionDisplayPriority"], "original_only");
    validate_app_config(&result.config).expect("valid config");

    let mut config_bilingual_trans = default_config();
    config_bilingual_trans["configVersion"] = json!(7);
    let obj = config_bilingual_trans.as_object_mut().unwrap();
    obj.remove("captionDisplayPriority");
    obj.insert("captionDisplayMode".to_string(), json!("bilingual"));
    obj.insert(
        "captionBilingualOrder".to_string(),
        json!("translation_first"),
    );
    let result = migrate_app_config(Some(config_bilingual_trans), "Default Rules".to_string());
    assert_eq!(result.config["captionDisplayPriority"], "translation_main");
    validate_app_config(&result.config).expect("valid config");

    let mut config_bilingual_orig = default_config();
    config_bilingual_orig["configVersion"] = json!(7);
    let obj = config_bilingual_orig.as_object_mut().unwrap();
    obj.remove("captionDisplayPriority");
    obj.insert("captionDisplayMode".to_string(), json!("bilingual"));
    obj.insert("captionBilingualOrder".to_string(), json!("original_first"));
    let result = migrate_app_config(Some(config_bilingual_orig), "Default Rules".to_string());
    assert_eq!(result.config["captionDisplayPriority"], "original_main");
    validate_app_config(&result.config).expect("valid config");

    let mut config_unset = default_config();
    config_unset["configVersion"] = json!(7);
    let obj = config_unset.as_object_mut().unwrap();
    obj.remove("captionDisplayPriority");
    obj.remove("captionDisplayMode");
    obj.remove("captionBilingualOrder");
    let result = migrate_app_config(Some(config_unset), "Default Rules".to_string());
    assert_eq!(result.config["captionDisplayPriority"], "original_main");
    validate_app_config(&result.config).expect("valid config");
}

#[test]
fn current_config_migration_repairs_invalid_caption_and_language_scalars() {
    let mut config = default_config();
    config["language"] = json!(12345);
    config["captionDisplayPriority"] = json!("invalid_priority");
    config["captionStrokeWidth"] = json!("heavy");
    config["captionTextAlign"] = json!("justified");

    let result = migrate_app_config(Some(config), "Default Rules".to_string());
    validate_app_config(&result.config).expect("migration output should match AppConfig");

    assert_eq!(result.config["language"], "auto");
    assert_eq!(result.config["captionDisplayPriority"], "translation_main");
    assert_eq!(result.config["captionStrokeWidth"], 2.0);
    assert_eq!(result.config["captionTextAlign"], "center");
}
#[test]
fn speaker_diarization_enabled_migrates_from_model_paths_when_absent() {
    // Both batch models present -> batch diarization true
    let mut config_both = default_config();
    config_both["batchSpeakerEmbeddingModelPath"] = json!("/path/to/embed.onnx");
    config_both["batchSpeakerSegmentationModelPath"] = json!("/path/to/seg.onnx");
    config_both["liveSpeakerEmbeddingModelPath"] = json!("/path/to/live_embed.onnx");
    let obj = config_both.as_object_mut().unwrap();
    obj.remove("batchSpeakerDiarizationEnabled");
    obj.remove("liveSpeakerDiarizationEnabled");

    let result = migrate_app_config(Some(config_both), "Default Rules".to_string());
    validate_app_config(&result.config).expect("valid config");
    assert!(result.migrated);
    assert_eq!(result.config["batchSpeakerDiarizationEnabled"], true);
    assert_eq!(result.config["liveSpeakerDiarizationEnabled"], true);

    // Idempotency: second migration should not mark as migrated
    let second = migrate_app_config(Some(result.config.clone()), "Default Rules".to_string());
    assert!(!second.migrated);
    assert_eq!(second.config, result.config);

    // Live embedding present, batch models empty -> live true, batch false
    let mut config_live_only = default_config();
    config_live_only["liveSpeakerEmbeddingModelPath"] = json!("/path/to/live_embed.onnx");
    config_live_only["batchSpeakerEmbeddingModelPath"] = json!("");
    config_live_only["batchSpeakerSegmentationModelPath"] = json!("");
    let obj = config_live_only.as_object_mut().unwrap();
    obj.remove("batchSpeakerDiarizationEnabled");
    obj.remove("liveSpeakerDiarizationEnabled");

    let result = migrate_app_config(Some(config_live_only), "Default Rules".to_string());
    validate_app_config(&result.config).expect("valid config");
    assert_eq!(result.config["liveSpeakerDiarizationEnabled"], true);
    assert_eq!(result.config["batchSpeakerDiarizationEnabled"], false);

    // Only embedding model present -> batch diarization false
    let mut config_embed_only = default_config();
    config_embed_only["batchSpeakerEmbeddingModelPath"] = json!("/path/to/embed.onnx");
    config_embed_only["batchSpeakerSegmentationModelPath"] = json!("");
    config_embed_only["liveSpeakerEmbeddingModelPath"] = json!("");
    let obj = config_embed_only.as_object_mut().unwrap();
    obj.remove("batchSpeakerDiarizationEnabled");
    obj.remove("liveSpeakerDiarizationEnabled");

    let result = migrate_app_config(Some(config_embed_only), "Default Rules".to_string());
    validate_app_config(&result.config).expect("valid config");
    assert_eq!(result.config["batchSpeakerDiarizationEnabled"], false);
    assert_eq!(result.config["liveSpeakerDiarizationEnabled"], false);

    // Only segmentation model present -> batch diarization false
    let mut config_seg_only = default_config();
    config_seg_only["batchSpeakerEmbeddingModelPath"] = json!("");
    config_seg_only["batchSpeakerSegmentationModelPath"] = json!("/path/to/seg.onnx");
    let obj = config_seg_only.as_object_mut().unwrap();
    obj.remove("batchSpeakerDiarizationEnabled");

    let result = migrate_app_config(Some(config_seg_only), "Default Rules".to_string());
    validate_app_config(&result.config).expect("valid config");
    assert_eq!(result.config["batchSpeakerDiarizationEnabled"], false);

    // Explicitly set to false is preserved even if models present
    let mut config_explicit = default_config();
    config_explicit["batchSpeakerEmbeddingModelPath"] = json!("/path/to/embed.onnx");
    config_explicit["batchSpeakerSegmentationModelPath"] = json!("/path/to/seg.onnx");
    config_explicit["batchSpeakerDiarizationEnabled"] = json!(false);
    config_explicit["liveSpeakerEmbeddingModelPath"] = json!("/path/to/live_embed.onnx");
    config_explicit["liveSpeakerDiarizationEnabled"] = json!(false);

    let result = migrate_app_config(Some(config_explicit), "Default Rules".to_string());
    validate_app_config(&result.config).expect("valid config");
    assert_eq!(result.config["batchSpeakerDiarizationEnabled"], false);
    assert_eq!(result.config["liveSpeakerDiarizationEnabled"], false);
}

#[test]
fn speaker_diarization_enabled_upgrades_legacy_config_versions() {
    let mut legacy = default_config();
    legacy["configVersion"] = json!(7);
    legacy["batchSpeakerEmbeddingModelPath"] = json!("/path/to/embed.onnx");
    legacy["batchSpeakerSegmentationModelPath"] = json!("/path/to/seg.onnx");
    legacy["liveSpeakerEmbeddingModelPath"] = json!("/path/to/live_embed.onnx");
    let obj = legacy.as_object_mut().unwrap();
    obj.remove("batchSpeakerDiarizationEnabled");
    obj.remove("liveSpeakerDiarizationEnabled");

    let result = migrate_app_config(Some(legacy), "Default Rules".to_string());
    validate_app_config(&result.config).expect("valid config");
    assert_eq!(result.config["batchSpeakerDiarizationEnabled"], true);
    assert_eq!(result.config["liveSpeakerDiarizationEnabled"], true);
}

#[test]
fn migration_v9_strips_legacy_global_auto_keys_and_preserves_fallbacks() {
    let mut v8 = default_config();
    v8["configVersion"] = json!(8);
    v8["autoPolish"] = json!(true);
    v8["autoPolishFrequency"] = json!(10);
    v8["autoTranslate"] = json!(true);
    v8["autoSummary"] = json!(true);
    v8["polishPresetId"] = json!("formal");
    v8["translationLanguage"] = json!("ja");
    v8["summaryTemplateId"] = json!("meeting");
    v8["summaryEnabled"] = json!(true);

    let result = migrate_app_config(Some(v8), "Default Rules".to_string());
    assert!(result.migrated);
    assert_eq!(
        result.config["configVersion"],
        json!(CURRENT_CONFIG_VERSION)
    );
    assert!(result.config.get("autoPolish").is_none());
    assert!(result.config.get("autoPolishFrequency").is_none());
    assert!(result.config.get("autoTranslate").is_none());
    assert!(result.config.get("autoSummary").is_none());
    assert_eq!(result.config["polishPresetId"], "formal");
    assert_eq!(result.config["translationLanguage"], "ja");
    assert_eq!(result.config["summaryTemplateId"], "meeting");
    assert_eq!(result.config["summaryEnabled"], true);
    validate_app_config(&result.config).expect("migrated config should validate");

    // Even if configVersion is already current, presence of legacy keys triggers stripping
    let mut dirty_current = result.config.clone();
    dirty_current["autoPolish"] = json!(true);
    let cleaned = migrate_app_config(Some(dirty_current), "Default Rules".to_string());
    assert!(cleaned.migrated);
    assert!(cleaned.config.get("autoPolish").is_none());

    // Re-migrating an already-cleaned config is a fixed point.
    let again = migrate_app_config(Some(cleaned.config.clone()), "Default Rules".to_string());
    assert!(!again.migrated);
    assert_eq!(again.config, cleaned.config);
}

#[test]
fn migration_v10_splits_legacy_download_mirror_and_adds_network_defaults() {
    let mut v9 = default_config();
    let v9_obj = v9.as_object_mut().unwrap();
    v9_obj.insert("configVersion".to_string(), json!(9));
    v9_obj.insert("modelDownloadMirror".to_string(), json!("ghproxy"));
    for key in [
        "networkProxy",
        "githubMirror",
        "githubCustomMirrorUrl",
        "huggingfaceMirror",
        "huggingfaceCustomMirrorUrl",
        "meteredDownloadPolicy",
    ] {
        v9_obj.remove(key);
    }

    let result = migrate_app_config(Some(v9), "Default Rules".to_string());
    assert!(result.migrated);
    assert_eq!(
        result.config["configVersion"],
        json!(CURRENT_CONFIG_VERSION)
    );
    assert!(result.config.get("modelDownloadMirror").is_none());
    assert_eq!(result.config["githubMirror"], json!("ghproxy"));
    assert_eq!(result.config["huggingfaceMirror"], json!("auto"));
    assert_eq!(result.config["meteredDownloadPolicy"], json!("ask"));
    assert_eq!(result.config["networkProxy"]["mode"], json!("system"));
    validate_app_config(&result.config).expect("v10 config should validate");

    let mut hf_legacy = default_config();
    let hf_obj = hf_legacy.as_object_mut().unwrap();
    hf_obj.insert("configVersion".to_string(), json!(9));
    hf_obj.insert("modelDownloadMirror".to_string(), json!("hf-mirror"));
    for key in [
        "networkProxy",
        "githubMirror",
        "githubCustomMirrorUrl",
        "huggingfaceMirror",
        "huggingfaceCustomMirrorUrl",
        "meteredDownloadPolicy",
    ] {
        hf_obj.remove(key);
    }
    let hf_result = migrate_app_config(Some(hf_legacy), "Default Rules".to_string());
    assert_eq!(hf_result.config["githubMirror"], json!("auto"));
    assert_eq!(hf_result.config["huggingfaceMirror"], json!("hf-mirror"));

    for (legacy_key, expected_gh, expected_hf) in
        [("direct", "direct", "direct"), ("ghnet", "ghnet", "auto")]
    {
        let mut cfg = default_config();
        let obj = cfg.as_object_mut().unwrap();
        obj.insert("configVersion".to_string(), json!(9));
        obj.insert("modelDownloadMirror".to_string(), json!(legacy_key));
        for key in [
            "networkProxy",
            "githubMirror",
            "githubCustomMirrorUrl",
            "huggingfaceMirror",
            "huggingfaceCustomMirrorUrl",
            "meteredDownloadPolicy",
        ] {
            obj.remove(key);
        }
        let migrated = migrate_app_config(Some(cfg), "Default Rules".to_string());
        assert_eq!(migrated.config["githubMirror"], json!(expected_gh));
        assert_eq!(migrated.config["huggingfaceMirror"], json!(expected_hf));
    }
}

#[test]
fn migration_v10_repairs_dirty_network_fields_and_is_idempotent() {
    let mut dirty = default_config();
    let obj = dirty.as_object_mut().unwrap();
    obj.remove("githubMirror");
    obj.insert("modelDownloadMirror".to_string(), json!("ghnet"));
    obj.insert(
        "networkProxy".to_string(),
        json!({
            "mode": "custom",
            "url": "http://alice:s3cr3t@127.0.0.1:7890",
            "bypass": "localhost,127.0.0.1,::1",
        }),
    );

    let first = migrate_app_config(Some(dirty), "Default Rules".to_string());
    assert!(first.migrated);
    assert!(first.config.get("modelDownloadMirror").is_none());
    assert_eq!(first.config["githubMirror"], json!("ghnet"));
    assert_eq!(
        first.config["networkProxy"]["url"],
        json!("http://127.0.0.1:7890")
    );
    assert_eq!(first.config["networkProxy"]["username"], json!("alice"));
    assert_eq!(first.config["networkProxy"]["password"], json!("s3cr3t"));
    assert!(first.config["networkProxy"].get("bypass").is_none());

    let second = migrate_app_config(Some(first.config.clone()), "Default Rules".to_string());
    assert!(!second.migrated);
    assert_eq!(second.config, first.config);
}

#[test]
fn typed_app_config_validation_accepts_synced_partial_asr_and_redacted_fields() {
    let asr_providers_only = json!({
        "asr": {
            "providers": {
                "online": {
                    "deepgram": { "model": "nova-3" }
                }
            }
        }
    });
    validate_app_config(&asr_providers_only)
        .expect("synced asr.providers without selections should validate");

    let asr_redacted_model_path = json!({
        "asr": {
            "selections": {
                "live": { "engine": "online", "mode": "streaming", "providerId": "deepgram" },
                "caption": { "engine": "local", "mode": "streaming" },
                "voiceTyping": { "engine": "local", "mode": "streaming" },
                "batch": { "engine": "local", "mode": "batch" }
            }
        }
    });
    validate_app_config(&asr_redacted_model_path)
        .expect("synced asr.selections with redacted modelPath should validate");

    let redacted_media_servers = json!({
        "mediaServers": [
            {
                "id": "srv-1",
                "name": "Home Emby",
                "serverType": "emby",
                "serverUrl": "https://emby.example.com"
            }
        ]
    });
    validate_app_config(&redacted_media_servers)
        .expect("synced mediaServers with redacted apiKey should validate");
}
