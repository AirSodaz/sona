use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use sona_core::models::preset_models::{
    DEFAULT_MODEL_RULES, DEFAULT_VAD_MODEL_ID, LanguageMode, ModelCatalogSectionType,
    ModelDependencyConfigKey, ModelDependencyRequest, ModelLabel, ModelSelectionPaths,
    TimestampSupportHint, build_model_catalog_snapshot_with_installed_ids, find_preset_model,
    preset_models,
};

#[test]
fn qwen_presets_are_verified_batch_bundles() {
    let onnx_model = find_preset_model("sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25").unwrap();
    assert_eq!(onnx_model.engine.as_deref(), Some("sherpa-onnx"));
    assert!(onnx_model.supports_mode("batch"));
    assert!(onnx_model.supports_mode("streaming"));
    let onnx_rules = onnx_model.resolved_rules();
    assert!(onnx_rules.requires_vad);
    assert!(!onnx_rules.requires_punctuation);
    assert_eq!(onnx_rules.initial_refresh_rate_ms, Some(400));
    assert_eq!(onnx_model.artifacts.len(), 6);
    let onnx_fc = onnx_model.file_config.as_ref().unwrap();
    assert_eq!(onnx_fc.conv_frontend.as_deref(), Some("conv_frontend.onnx"));
    assert_eq!(onnx_fc.encoder.as_deref(), Some("encoder.int8.onnx"));
    assert_eq!(onnx_fc.decoder.as_deref(), Some("decoder.int8.onnx"));
    assert_eq!(onnx_fc.tokenizer.as_deref(), Some("tokenizer"));

    for (id, expected_model, expected_mmproj) in [
        (
            "qwen3-asr-0.6b-q8-gguf",
            "Qwen3-ASR-0.6B-Q8_0.gguf",
            "mmproj-Qwen3-ASR-0.6B-Q8_0.gguf",
        ),
        (
            "qwen3-asr-1.7b-q8-gguf",
            "Qwen3-ASR-1.7B-Q8_0.gguf",
            "mmproj-Qwen3-ASR-1.7B-Q8_0.gguf",
        ),
    ] {
        let model = find_preset_model(id).unwrap();
        assert_eq!(model.engine.as_deref(), Some("llama-cpp"));
        assert!(model.supports_mode("batch"));
        assert!(model.supports_mode("streaming"));
        let rules = model.resolved_rules();
        assert!(rules.requires_vad);
        assert!(!rules.requires_punctuation);
        assert!(rules.initial_refresh_rate_ms.is_some());
        assert_eq!(model.artifacts.len(), 2);
        assert_eq!(
            model.file_config.as_ref().unwrap().model.as_deref(),
            Some(expected_model)
        );
        assert_eq!(
            model.file_config.as_ref().unwrap().mmproj.as_deref(),
            Some(expected_mmproj)
        );
        assert!(model.artifacts.iter().all(|artifact| {
            artifact.sha256.as_ref().is_some_and(|sha256| {
                sha256.len() == 64
                    && sha256
                        .chars()
                        .all(|character| character.is_ascii_hexdigit())
            })
        }));
    }
}
#[test]
fn confucius4_r2t2_presets_are_verified_bundles() {
    for (id, expected_version, expected_model, expected_mmproj) in [
        (
            "confucius4-r2t2-q8-gguf",
            "Q8_0",
            "Confucius4-R2T2-Q8_0.gguf",
            "mmproj-Confucius4-R2T2-Q8_0.gguf",
        ),
        (
            "confucius4-r2t2-f16-gguf",
            "F16",
            "Confucius4-R2T2-f16.gguf",
            "mmproj-Confucius4-R2T2-f16.gguf",
        ),
    ] {
        let model = find_preset_model(id).unwrap();
        assert_eq!(model.model_type, "qwen3-asr");
        assert_eq!(model.engine.as_deref(), Some("llama-cpp"));
        assert!(model.supports_mode("batch"));
        assert!(model.supports_mode("streaming"));
        assert_eq!(model.languages.len(), 30);
        assert_eq!(model.language_mode, LanguageMode::Auto);
        assert_eq!(model.group_id.as_deref(), Some("confucius4-r2t2"));
        assert_eq!(model.version_label.as_deref(), Some(expected_version));

        let rules = model.resolved_rules();
        assert!(rules.requires_vad);
        assert!(!rules.requires_punctuation);
        assert_eq!(rules.initial_refresh_rate_ms, Some(400));

        let file_config = model.file_config.as_ref().unwrap();
        assert_eq!(file_config.model.as_deref(), Some(expected_model));
        assert_eq!(file_config.mmproj.as_deref(), Some(expected_mmproj));
        assert_eq!(model.artifacts.len(), 2);
        assert!(model.artifacts.iter().all(|artifact| {
            artifact.sha256.as_ref().is_some_and(|sha256| {
                sha256.len() == 64
                    && sha256
                        .chars()
                        .all(|character| character.is_ascii_hexdigit())
            })
        }));
    }
}
#[test]
fn parakeet_tdt_presets_are_verified_batch_bundles() {
    for (
        id,
        expected_version,
        expected_encoder,
        expected_decoder,
        expected_joiner,
        expected_artifacts,
    ) in [
        (
            "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8",
            "0.6B V3 Int8",
            "encoder.int8.onnx",
            "decoder.int8.onnx",
            "joiner.int8.onnx",
            4,
        ),
        (
            "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3",
            "0.6B V3 Fp32",
            "encoder.onnx",
            "decoder.onnx",
            "joiner.onnx",
            5,
        ),
        (
            "sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8",
            "0.6B Ultra Int8",
            "encoder.int8.onnx",
            "decoder.int8.onnx",
            "joiner.int8.onnx",
            4,
        ),
        (
            "sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra",
            "0.6B Ultra Fp32",
            "encoder.onnx",
            "decoder.onnx",
            "joiner.onnx",
            5,
        ),
        (
            "sherpa-onnx-nemo-parakeet-tdt-0.6b-redux-int8",
            "0.6B Redux Int8",
            "encoder.int8.onnx",
            "decoder.int8.onnx",
            "joiner.int8.onnx",
            6,
        ),
        (
            "sherpa-onnx-nemo-parakeet-tdt-0.6b-redux",
            "0.6B Redux Fp32",
            "encoder.onnx",
            "decoder.onnx",
            "joiner.onnx",
            6,
        ),
    ] {
        let model = find_preset_model(id).unwrap();

        assert_eq!(model.model_type, "parakeet-tdt");
        assert_eq!(model.engine.as_deref(), Some("sherpa-onnx"));
        assert!(model.supports_mode("batch"));
        assert!(model.supports_mode("streaming"));
        assert_eq!(model.language_mode, LanguageMode::Auto);
        assert_eq!(model.languages.len(), 25);
        assert_eq!(model.group_id.as_deref(), Some("parakeet-tdt"));
        assert_eq!(model.version_label.as_deref(), Some(expected_version));
        assert_eq!(model.labels, vec![ModelLabel::Accurate]);

        let rules = model.resolved_rules();
        assert!(rules.requires_vad);
        assert!(!rules.requires_punctuation);
        assert_eq!(
            rules.timestamp_support_hint,
            Some(TimestampSupportHint::Token)
        );
        assert_eq!(rules.initial_refresh_rate_ms, Some(200));
        let file_config = model.file_config.as_ref().unwrap();
        assert_eq!(file_config.encoder.as_deref(), Some(expected_encoder));
        assert_eq!(file_config.decoder.as_deref(), Some(expected_decoder));
        assert_eq!(file_config.joiner.as_deref(), Some(expected_joiner));
        assert_eq!(file_config.tokens.as_deref(), Some("tokens.txt"));
        assert_eq!(model.artifacts.len(), expected_artifacts);
    }
}
#[test]
fn moonshine_presets_are_verified_batch_bundles() {
    for (
        id,
        expected_version,
        expected_encoder,
        expected_decoder,
        expected_languages,
        expected_mode,
    ) in [
        (
            "sherpa-onnx-moonshine-base-zh-quantized-2026-02-27",
            "Base ZH Quantized",
            "encoder_model.ort",
            "decoder_model_merged.ort",
            vec!["en", "zh"],
            LanguageMode::Auto,
        ),
        (
            "sherpa-onnx-moonshine-base-en-quantized-2026-02-27",
            "Base EN Quantized",
            "encoder_model.ort",
            "decoder_model_merged.ort",
            vec!["en"],
            LanguageMode::Fixed,
        ),
        (
            "sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27",
            "Tiny EN Quantized",
            "encoder_model.ort",
            "decoder_model_merged.ort",
            vec!["en"],
            LanguageMode::Fixed,
        ),
        (
            "sherpa-onnx-moonshine-base-ja-quantized-2026-02-27",
            "Base JA Quantized",
            "encoder_model.ort",
            "decoder_model_merged.ort",
            vec!["ja"],
            LanguageMode::Fixed,
        ),
        (
            "sherpa-onnx-moonshine-tiny-ja-quantized-2026-02-27",
            "Tiny JA Quantized",
            "encoder_model.ort",
            "decoder_model_merged.ort",
            vec!["ja"],
            LanguageMode::Fixed,
        ),
        (
            "sherpa-onnx-moonshine-tiny-ko-quantized-2026-02-27",
            "Tiny KO Quantized",
            "encoder_model.ort",
            "decoder_model_merged.ort",
            vec!["ko"],
            LanguageMode::Fixed,
        ),
        (
            "sherpa-onnx-moonshine-base-es-quantized-2026-02-27",
            "Base ES Quantized",
            "encoder_model.ort",
            "decoder_model_merged.ort",
            vec!["es"],
            LanguageMode::Fixed,
        ),
        (
            "sherpa-onnx-moonshine-base-ar-quantized-2026-02-27",
            "Base AR Quantized",
            "encoder_model.ort",
            "decoder_model_merged.ort",
            vec!["ar"],
            LanguageMode::Fixed,
        ),
        (
            "sherpa-onnx-moonshine-base-vi-quantized-2026-02-27",
            "Base VI Quantized",
            "encoder_model.ort",
            "decoder_model_merged.ort",
            vec!["vi"],
            LanguageMode::Fixed,
        ),
        (
            "sherpa-onnx-moonshine-base-uk-quantized-2026-02-27",
            "Base UK Quantized",
            "encoder_model.ort",
            "decoder_model_merged.ort",
            vec!["uk"],
            LanguageMode::Fixed,
        ),
    ] {
        let model = find_preset_model(id).unwrap();

        assert_eq!(model.model_type, "moonshine");
        assert_eq!(model.engine.as_deref(), Some("sherpa-onnx"));
        assert!(model.supports_mode("batch"));
        assert!(model.supports_mode("streaming"));
        assert_eq!(model.language_mode, expected_mode);
        assert_eq!(model.languages, expected_languages);
        assert_eq!(model.group_id.as_deref(), Some("moonshine-v2"));
        assert_eq!(model.version_label.as_deref(), Some(expected_version));

        let rules = model.resolved_rules();
        assert!(rules.requires_vad);
        assert!(!rules.requires_punctuation);
        assert_eq!(rules.initial_refresh_rate_ms, Some(200));
        let file_config = model.file_config.as_ref().unwrap();
        assert_eq!(file_config.encoder.as_deref(), Some(expected_encoder));
        assert_eq!(file_config.decoder.as_deref(), Some(expected_decoder));
        assert_eq!(file_config.tokens.as_deref(), Some("tokens.txt"));
        assert_eq!(model.artifacts.len(), 3);
    }
}
#[test]
fn paraformer_presets_are_verified_streaming_bundles() {
    for (id, expected_version, expected_encoder, expected_decoder) in [
        (
            "sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en-int8",
            "Int8",
            "encoder.int8.onnx",
            "decoder.int8.onnx",
        ),
        (
            "sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en",
            "Fp32",
            "encoder.onnx",
            "decoder.onnx",
        ),
    ] {
        let model = find_preset_model(id).unwrap();
        assert_eq!(model.model_type, "paraformer");
        assert_eq!(model.engine.as_deref(), Some("sherpa-onnx"));
        assert!(model.supports_mode("streaming"));
        assert!(!model.supports_mode("batch"));
        assert_eq!(model.language_mode, LanguageMode::Auto);
        assert_eq!(model.group_id.as_deref(), Some("paraformer"));
        assert_eq!(model.version_label.as_deref(), Some(expected_version));

        let rules = model.resolved_rules();
        assert!(!rules.requires_vad);
        assert!(rules.requires_punctuation);

        let file_config = model.file_config.as_ref().unwrap();
        assert_eq!(file_config.encoder.as_deref(), Some(expected_encoder));
        assert_eq!(file_config.decoder.as_deref(), Some(expected_decoder));
        assert_eq!(file_config.tokens.as_deref(), Some("tokens.txt"));
        assert_eq!(model.artifacts.len(), 3);
    }
}
#[test]
fn funasr_nano_presets_are_verified_bundles() {
    for (
        id,
        expected_version,
        expected_adaptor,
        expected_llm,
        expected_embedding,
        expected_refresh,
    ) in [
        (
            "sherpa-onnx-funasr-nano-int8-2025-12-30",
            "Int8",
            "encoder_adaptor.int8.onnx",
            "llm.int8.onnx",
            "embedding.int8.onnx",
            500,
        ),
        (
            "sherpa-onnx-funasr-nano-fp16-2025-12-30",
            "Fp16",
            "encoder_adaptor.int8.onnx",
            "llm.fp16.onnx",
            "embedding.int8.onnx",
            600,
        ),
        (
            "sherpa-onnx-funasr-nano-2025-12-30",
            "Fp32",
            "encoder_adaptor.onnx",
            "llm.fp32.onnx",
            "embedding.onnx",
            800,
        ),
    ] {
        let model = find_preset_model(id).unwrap();
        assert_eq!(model.model_type, "funasr-nano");
        assert_eq!(model.engine.as_deref(), Some("sherpa-onnx"));
        assert!(model.supports_mode("streaming"));
        assert!(model.supports_mode("batch"));
        assert_eq!(model.language_mode, LanguageMode::Selectable);
        assert_eq!(model.languages, vec!["en", "ja", "zh"]);
        assert_eq!(model.group_id.as_deref(), Some("funasr-nano"));
        assert_eq!(model.version_label.as_deref(), Some(expected_version));

        let rules = model.resolved_rules();
        assert!(rules.requires_vad);
        assert!(rules.requires_punctuation);
        assert_eq!(rules.initial_refresh_rate_ms, Some(expected_refresh));

        let file_config = model.file_config.as_ref().unwrap();
        assert_eq!(
            file_config.encoder_adaptor.as_deref(),
            Some(expected_adaptor)
        );
        assert_eq!(file_config.llm.as_deref(), Some(expected_llm));
        assert_eq!(file_config.embedding.as_deref(), Some(expected_embedding));
        assert_eq!(file_config.tokenizer.as_deref(), Some("Qwen3-0.6B"));
    }
}

#[test]
fn firered_asr2_aed_presets_are_verified_bundles() {
    for (
        id,
        expected_version,
        expected_encoder,
        expected_decoder,
        expected_artifacts,
        expected_refresh,
        expected_recommended,
    ) in [
        (
            "sherpa-onnx-fire-red-asr2-zh_en-int8-2026-02-26",
            "AED Int8",
            "encoder.int8.onnx",
            "decoder.int8.onnx",
            3,
            600,
            Some(true),
        ),
        (
            "sherpa-onnx-fire-red-asr2-zh_en-2026-02-26",
            "AED Fp32",
            "encoder.onnx",
            "decoder.onnx",
            4,
            900,
            None,
        ),
    ] {
        let model = find_preset_model(id).unwrap();
        assert_eq!(model.model_type, "fire-red-asr");
        assert_eq!(model.engine.as_deref(), Some("sherpa-onnx"));
        assert!(model.supports_mode("batch"));
        assert!(model.supports_mode("streaming"));
        assert_eq!(model.language_mode, LanguageMode::Auto);
        assert_eq!(model.languages, vec!["en", "zh"]);
        assert_eq!(model.group_id.as_deref(), Some("firered-asr2"));
        assert_eq!(model.version_label.as_deref(), Some(expected_version));
        assert_eq!(model.is_recommended, expected_recommended);

        let rules = model.resolved_rules();
        assert!(rules.requires_vad);
        assert!(rules.requires_punctuation);
        assert_eq!(rules.initial_refresh_rate_ms, Some(expected_refresh));

        let file_config = model.file_config.as_ref().unwrap();
        assert_eq!(file_config.encoder.as_deref(), Some(expected_encoder));
        assert_eq!(file_config.decoder.as_deref(), Some(expected_decoder));
        assert_eq!(file_config.tokens.as_deref(), Some("tokens.txt"));
        assert_eq!(model.artifacts.len(), expected_artifacts);
    }
}

#[test]
fn asr_catalog_sections_follow_specified_display_order() {
    let snapshot =
        build_model_catalog_snapshot_with_installed_ids(Path::new("C:/models"), &HashSet::new());
    let asr_section = snapshot
        .sections
        .iter()
        .find(|section| section.section_type == ModelCatalogSectionType::Asr)
        .unwrap();

    let group_keys: Vec<&str> = asr_section.groups.iter().map(|g| g.key.as_str()).collect();
    assert_eq!(
        group_keys,
        vec![
            "sensevoice",
            "qwen3-asr",
            "confucius4-r2t2",
            "firered-asr2",
            "rumble-2-flash",
            "whisper",
            "omnilingual-asr",
            "paraformer",
            "funasr-nano",
            "sherpa-onnx-streaming-zipformer-zh-xlarge-int8-2025-06-30",
            "x-asr",
            "parakeet-tdt",
            "parakeet-unified",
            "dolphin",
            "moonshine-v2",
            "canary",
            "haas-ja",
        ]
    );
}
#[test]
fn whisper_presets_are_verified_bundles() {
    for (
        id,
        expected_version,
        expected_encoder,
        expected_decoder,
        expected_tokens,
        expected_refresh,
    ) in [
        (
            "sherpa-onnx-whisper-turbo",
            "Large Turbo",
            "turbo-encoder.int8.onnx",
            "turbo-decoder.int8.onnx",
            "turbo-tokens.txt",
            400,
        ),
        (
            "sherpa-onnx-whisper-large-v3",
            "Large-v3",
            "large-v3-encoder.int8.onnx",
            "large-v3-decoder.int8.onnx",
            "large-v3-tokens.txt",
            800,
        ),
        (
            "sherpa-onnx-whisper-medium-aishell",
            "Medium-AISHELL",
            "medium-aishell-encoder.int8.onnx",
            "medium-aishell-decoder.int8.onnx",
            "medium-aishell-tokens.txt",
            600,
        ),
    ] {
        let model = find_preset_model(id).unwrap();
        assert_eq!(model.model_type, "whisper");
        assert_eq!(model.engine.as_deref(), Some("sherpa-onnx"));
        assert!(model.supports_mode("streaming"));
        assert!(model.supports_mode("batch"));
        assert_eq!(model.language_mode, LanguageMode::Selectable);
        assert_eq!(model.group_id.as_deref(), Some("whisper"));
        assert_eq!(model.version_label.as_deref(), Some(expected_version));

        let rules = model.resolved_rules();
        assert!(rules.requires_vad);
        assert!(!rules.requires_punctuation);
        assert_eq!(rules.initial_refresh_rate_ms, Some(expected_refresh));

        let file_config = model.file_config.as_ref().unwrap();
        assert_eq!(file_config.encoder.as_deref(), Some(expected_encoder));
        assert_eq!(file_config.decoder.as_deref(), Some(expected_decoder));
        assert_eq!(file_config.tokens.as_deref(), Some(expected_tokens));
        assert_eq!(model.artifacts.len(), 3);
    }
}

#[test]
fn x_asr_presets_are_verified_streaming_bundles() {
    for (id, expected_version, expected_encoder, expected_joiner, expected_size) in [
        (
            "sherpa-onnx-x-asr-160ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05",
            "160ms Int8",
            "encoder.int8.onnx",
            "joiner.int8.onnx",
            "~128 MB",
        ),
        (
            "sherpa-onnx-x-asr-160ms-streaming-zipformer-transducer-zh-en-punct-2026-06-05",
            "160ms Fp32",
            "encoder.onnx",
            "joiner.onnx",
            "~557 MB",
        ),
        (
            "sherpa-onnx-x-asr-1920ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05",
            "1920ms Int8",
            "encoder.int8.onnx",
            "joiner.int8.onnx",
            "~128 MB",
        ),
        (
            "sherpa-onnx-x-asr-1920ms-streaming-zipformer-transducer-zh-en-punct-2026-06-05",
            "1920ms Fp32",
            "encoder.onnx",
            "joiner.onnx",
            "~557 MB",
        ),
    ] {
        let model = find_preset_model(id).unwrap();
        assert_eq!(model.model_type, "zipformer");
        assert_eq!(model.engine.as_deref(), Some("sherpa-onnx"));
        assert!(model.supports_mode("streaming"));
        assert!(!model.supports_mode("batch"));
        assert_eq!(model.language_mode, LanguageMode::Auto);
        assert_eq!(model.languages, vec!["en".to_string(), "zh".to_string()]);
        assert_eq!(model.group_id.as_deref(), Some("x-asr"));
        assert_eq!(model.version_label.as_deref(), Some(expected_version));
        assert_eq!(model.size, expected_size);
        assert!(model.is_archive());

        let rules = model.resolved_rules();
        assert!(!rules.requires_vad);
        assert!(!rules.requires_punctuation);

        let file_config = model.file_config.as_ref().unwrap();
        assert_eq!(file_config.encoder.as_deref(), Some(expected_encoder));
        assert_eq!(file_config.decoder.as_deref(), Some("decoder.onnx"));
        assert_eq!(file_config.joiner.as_deref(), Some(expected_joiner));
        assert_eq!(file_config.tokens.as_deref(), Some("tokens.txt"));
        assert_eq!(model.artifacts.len(), 1);
    }
}

#[test]
fn sensevoice_presets_are_verified_bundles() {
    for (id, expected_version, expected_model) in [
        (
            "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
            "Int8",
            "model.int8.onnx",
        ),
        (
            "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17",
            "Fp32",
            "model.onnx",
        ),
    ] {
        let model = find_preset_model(id).unwrap();
        assert_eq!(model.model_type, "sensevoice");
        assert_eq!(model.engine.as_deref(), Some("sherpa-onnx"));
        assert!(model.supports_mode("streaming"));
        assert!(model.supports_mode("batch"));
        assert_eq!(model.language_mode, LanguageMode::Selectable);
        assert_eq!(model.group_id.as_deref(), Some("sensevoice"));
        assert_eq!(model.version_label.as_deref(), Some(expected_version));

        let rules = model.resolved_rules();
        assert!(rules.requires_vad);
        assert!(!rules.requires_punctuation);

        let file_config = model.file_config.as_ref().unwrap();
        assert_eq!(file_config.model.as_deref(), Some(expected_model));
        assert_eq!(file_config.tokens.as_deref(), Some("tokens.txt"));
        assert_eq!(model.artifacts.len(), 2);
    }
}
#[test]
fn omnilingual_presets_are_verified_bundles() {
    for (id, expected_version, expected_model, expected_artifacts, expected_refresh) in [
        (
            "sherpa-onnx-omnilingual-asr-1600-languages-1B-ctc-v2-int8-2026-02-05",
            "1B Int8",
            "model.int8.onnx",
            2,
            500,
        ),
        (
            "sherpa-onnx-omnilingual-asr-1600-languages-1B-ctc-v2-2026-02-05",
            "1B Fp32",
            "model.onnx",
            3,
            800,
        ),
    ] {
        let model = find_preset_model(id).unwrap();
        assert_eq!(model.model_type, "omnilingual");
        assert_eq!(model.engine.as_deref(), Some("sherpa-onnx"));
        assert!(model.supports_mode("streaming"));
        assert!(model.supports_mode("batch"));
        assert_eq!(model.language_mode, LanguageMode::Auto);
        assert_eq!(model.group_id.as_deref(), Some("omnilingual-asr"));
        assert_eq!(model.version_label.as_deref(), Some(expected_version));

        let rules = model.resolved_rules();
        assert!(rules.requires_vad);
        assert!(rules.requires_punctuation);
        assert_eq!(rules.initial_refresh_rate_ms, Some(expected_refresh));

        let file_config = model.file_config.as_ref().unwrap();
        assert_eq!(file_config.model.as_deref(), Some(expected_model));
        assert_eq!(file_config.tokens.as_deref(), Some("tokens.txt"));
        assert_eq!(model.artifacts.len(), expected_artifacts);
    }
}

#[test]
fn all_preset_artifacts_have_valid_sha256_and_positive_size() {
    for model in preset_models() {
        assert!(
            !model.artifacts.is_empty(),
            "model '{}' should have at least one artifact",
            model.id
        );
        for artifact in &model.artifacts {
            assert!(
                artifact.size_bytes.is_some_and(|size| size > 0),
                "artifact '{}' in model '{}' should have positive sizeBytes",
                artifact.filename,
                model.id
            );
            assert!(
                artifact.sha256.as_ref().is_some_and(|sha256| {
                    sha256.len() == 64 && sha256.chars().all(|c| c.is_ascii_hexdigit())
                }),
                "artifact '{}' in model '{}' should have a valid 64-char hex sha256",
                artifact.filename,
                model.id
            );
        }
    }
}

#[test]
fn all_preset_sizes_match_binary_artifact_totals() {
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

    for model in preset_models() {
        let total_bytes: u64 = model
            .artifacts
            .iter()
            .filter_map(|artifact| artifact.size_bytes)
            .sum();
        let expected = if total_bytes as f64 >= GIB {
            format!("~{:.2} GB", total_bytes as f64 / GIB)
        } else if total_bytes as f64 >= 10.0 * MIB {
            format!("~{:.0} MB", (total_bytes as f64 / MIB).round())
        } else {
            format!("~{:.1} MB", total_bytes as f64 / MIB)
        };
        assert_eq!(
            model.size, expected,
            "model '{}' ({total_bytes} bytes) size label should match 1024-base formatting",
            model.id
        );
    }
}

#[test]
fn grouped_presets_share_consistent_family_labels() {
    let mut labels_by_group: HashMap<&str, (&str, &[ModelLabel])> = HashMap::new();
    for model in preset_models() {
        let Some(group_id) = model.group_id.as_deref() else {
            continue;
        };
        if let Some((first_id, expected_labels)) = labels_by_group.get(group_id) {
            assert_eq!(
                model.labels.as_slice(),
                *expected_labels,
                "group '{group_id}' has inconsistent labels between '{first_id}' and '{}'",
                model.id
            );
        } else {
            labels_by_group.insert(group_id, (model.id.as_str(), model.labels.as_slice()));
        }
    }
}

#[test]
fn resolves_model_paths_without_filesystem_status_checks() {
    let directory_model = find_preset_model("qwen3-asr-0.6b-q8-gguf").unwrap();
    assert_eq!(
        directory_model.resolve_install_path(Path::new("C:/models")),
        PathBuf::from("C:/models/qwen3-asr-0.6b-q8-gguf")
    );

    let file_model = find_preset_model("silero-v5-vad").unwrap();
    assert_eq!(
        file_model.resolve_install_path(Path::new("C:/models")),
        PathBuf::from("C:/models/silero_vad_v5.onnx")
    );
    assert_eq!(
        file_model.resolve_download_path(Path::new("C:/models")),
        PathBuf::from("C:/models/silero_vad_v5.onnx")
    );

    let default_vad = find_preset_model(DEFAULT_VAD_MODEL_ID).unwrap();
    assert_eq!(
        default_vad.resolve_install_path(Path::new("C:/models")),
        PathBuf::from("C:/models/firered-vad")
    );

    let multi_file_model = find_preset_model("sherpa-onnx-whisper-turbo").unwrap();
    assert_eq!(
        multi_file_model.resolve_download_path(Path::new("C:/models")),
        PathBuf::from("C:/models/sherpa-onnx-whisper-turbo")
    );
}

#[test]
fn preset_rules_and_modes_are_core_domain_metadata() {
    let vad = find_preset_model(DEFAULT_VAD_MODEL_ID).unwrap();
    assert_eq!(vad.resolved_rules(), DEFAULT_MODEL_RULES);
    assert!(!vad.supports_mode("batch"));

    let offline = find_preset_model("sherpa-onnx-whisper-turbo").unwrap();
    assert!(offline.supports_mode("batch"));
}

#[test]
fn builds_catalog_snapshot_from_injected_install_status() {
    let installed_ids = HashSet::from([
        "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17".to_string(),
        DEFAULT_VAD_MODEL_ID.to_string(),
    ]);

    let snapshot =
        build_model_catalog_snapshot_with_installed_ids(Path::new("C:/models"), &installed_ids);

    assert_eq!(snapshot.models_dir, "C:/models");
    let default_vad = snapshot
        .models
        .iter()
        .find(|model| model.id == DEFAULT_VAD_MODEL_ID)
        .unwrap();
    assert!(default_vad.is_installed);
    assert!(default_vad.install_path.ends_with("firered-vad"));

    let asr_section = snapshot
        .sections
        .iter()
        .find(|section| section.section_type == ModelCatalogSectionType::Asr)
        .unwrap();
    let sensevoice_group = asr_section
        .groups
        .iter()
        .find(|group| group.key == "sensevoice")
        .unwrap();
    assert_eq!(
        sensevoice_group
            .models
            .iter()
            .map(|model| model.id.as_str())
            .collect::<Vec<_>>(),
        vec![
            "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
            "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17",
        ]
    );

    let int8_path = snapshot
        .model_path_by_id
        .get("sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17")
        .unwrap()
        .clone();
    assert_eq!(
        snapshot.restore_defaults.streaming_model_path,
        Some(int8_path.clone())
    );
    assert_eq!(snapshot.restore_defaults.batch_model_path, Some(int8_path));
    assert_eq!(
        snapshot.restore_defaults.vad_model_path,
        snapshot.model_path_by_id.get(DEFAULT_VAD_MODEL_ID).cloned()
    );

    let sense_voice_dependencies = snapshot
        .dependency_requests_by_model_id
        .get("sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17")
        .unwrap();
    assert_eq!(
        sense_voice_dependencies,
        &vec![ModelDependencyRequest {
            model_id: DEFAULT_VAD_MODEL_ID.to_string(),
            config_key: ModelDependencyConfigKey::VadModelPath,
            install_path: snapshot.model_path_by_id[DEFAULT_VAD_MODEL_ID].clone(),
            is_installed: true,
        }]
    );
}

#[test]
fn legacy_installed_companions_satisfy_dependencies_and_restore_defaults() {
    let legacy_vad = "silero-v5-vad";
    let legacy_punct = "sherpa-onnx-punct-ct-transformer-zh-en-vocab272727-2024-04-12";
    let snapshot = build_model_catalog_snapshot_with_installed_ids(
        Path::new("C:/models"),
        &HashSet::from([
            "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17".to_string(),
            legacy_vad.to_string(),
            legacy_punct.to_string(),
        ]),
    );

    assert_eq!(
        snapshot.restore_defaults.vad_model_path,
        snapshot.model_path_by_id.get(legacy_vad).cloned()
    );

    let paraformer_deps = snapshot
        .dependency_requests_by_model_id
        .get("sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en")
        .unwrap();
    assert_eq!(
        paraformer_deps,
        &vec![ModelDependencyRequest {
            model_id: legacy_punct.to_string(),
            config_key: ModelDependencyConfigKey::PunctuationModelPath,
            install_path: snapshot.model_path_by_id[legacy_punct].clone(),
            is_installed: true,
        }]
    );

    let sense_voice_deps = snapshot
        .dependency_requests_by_model_id
        .get("sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17")
        .unwrap();
    assert_eq!(
        sense_voice_deps,
        &vec![ModelDependencyRequest {
            model_id: legacy_vad.to_string(),
            config_key: ModelDependencyConfigKey::VadModelPath,
            install_path: snapshot.model_path_by_id[legacy_vad].clone(),
            is_installed: true,
        }]
    );
}

#[test]
fn resolves_catalog_selection_ids_without_adapter_state() {
    let snapshot = build_model_catalog_snapshot_with_installed_ids(
        Path::new("C:/models"),
        &HashSet::from([
            "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17".to_string(),
            "3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx".to_string(),
        ]),
    );
    let int8_path = snapshot
        .model_path_by_id
        .get("sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17")
        .unwrap()
        .clone();

    let selected = sona_core::models::preset_models::resolve_model_catalog_selected_ids(
        &snapshot,
        &ModelSelectionPaths {
            streaming_model_path: int8_path,
            batch_model_path: "D:\\portable\\qwen3-asr-0.6b-q8-gguf".to_string(),
            speaker_segmentation_model_path: String::new(),
            speaker_embedding_model_path:
                "D:/models/3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx".to_string(),
            alignment_model_path: None,
        },
    );

    assert_eq!(
        selected.streaming,
        Some("sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17".to_string())
    );
    assert_eq!(selected.batch, Some("qwen3-asr-0.6b-q8-gguf".to_string()));
    assert_eq!(selected.speaker_segmentation, None);
    assert_eq!(
        selected.speaker_embedding,
        Some("3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx".to_string())
    );
}

#[test]
fn omnilingual_presets_support_both_asr_and_alignment() {
    let ids = [
        "sherpa-onnx-omnilingual-asr-1600-languages-1B-ctc-v2-int8-2026-02-05",
        "sherpa-onnx-omnilingual-asr-1600-languages-1B-ctc-v2-2026-02-05",
        "sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-v2-int8-2026-02-05",
        "sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-v2-2026-02-05",
        "sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-int8-2025-11-12",
        "sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-2025-11-12",
    ];

    for id in ids {
        let model = find_preset_model(id).unwrap_or_else(|| panic!("{id} must exist"));
        assert_eq!(model.model_type, "omnilingual");
        assert_eq!(model.engine.as_deref(), Some("sherpa-onnx"));
        assert_eq!(model.language_mode, LanguageMode::Auto);
        assert!(!model.languages.is_empty());
        assert!(!model.artifacts.is_empty());
    }

    let snapshot =
        build_model_catalog_snapshot_with_installed_ids(Path::new("D:/models"), &HashSet::new());

    let alignment_option_ids: HashSet<&str> = snapshot
        .selection_options
        .alignment
        .iter()
        .map(|opt| opt.id.as_str())
        .collect();

    let batch_option_ids: HashSet<&str> = snapshot
        .selection_options
        .batch
        .iter()
        .map(|opt| opt.id.as_str())
        .collect();

    for id in ids {
        assert!(
            alignment_option_ids.contains(id),
            "{id} must be available in alignment selection options"
        );
        assert!(
            batch_option_ids.contains(id),
            "{id} must be available in batch selection options"
        );
    }

    // Both ASR section and Alignment section must contain the omnilingual group
    let asr_section = snapshot
        .sections
        .iter()
        .find(|s| s.section_type == ModelCatalogSectionType::Asr)
        .expect("ASR section must exist");
    let alignment_section = snapshot
        .sections
        .iter()
        .find(|s| s.section_type == ModelCatalogSectionType::Alignment)
        .expect("Alignment section must exist");

    assert!(
        asr_section
            .groups
            .iter()
            .any(|g| g.key == "omnilingual-asr"),
        "ASR section must contain omnilingual-asr group"
    );
    assert!(
        alignment_section
            .groups
            .iter()
            .any(|g| g.key == "omnilingual-asr"),
        "Alignment section must contain omnilingual-asr group"
    );
}

/// Language metadata invariants shared by every surface (GUI, CLI, FFI).
///
/// The preset JSON is the single source of truth for language pickers, so it
/// must stay normalized: no legacy `multi` markers, no duplicates, ascending
/// ISO 639 codes, and modes that agree with the list shape.
#[test]
fn language_metadata_is_normalized_across_all_presets() {
    for model in preset_models() {
        assert!(
            model
                .languages
                .iter()
                .all(|code| !code.eq_ignore_ascii_case("multi")),
            "{} must not use the legacy multi marker",
            model.id
        );
        let mut sorted = model.languages.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            model.languages, sorted,
            "{} languages must be sorted+unique",
            model.id
        );
        for code in &model.languages {
            assert!(
                (2..=3).contains(&code.len()) && code.chars().all(|c| c.is_ascii_lowercase()),
                "{} has invalid language code {code}",
                model.id
            );
        }

        match model.language_mode {
            LanguageMode::Selectable => assert!(
                model.languages.len() >= 2,
                "{} selectable models should offer multiple languages",
                model.id
            ),
            LanguageMode::Auto => assert!(
                model.languages.len() >= 2,
                "{} auto models are multilingual by definition",
                model.id
            ),
            LanguageMode::Fixed => assert_eq!(
                model.languages.len(),
                1,
                "{} fixed models must declare exactly one language",
                model.id
            ),
            LanguageMode::None => assert!(
                model.languages.is_empty(),
                "{} non-ASR models must not declare languages",
                model.id
            ),
        }
    }
}

#[test]
fn asr_language_modes_match_engine_capabilities() {
    let selectable = |id: &str| find_preset_model(id).unwrap().language_mode;
    let mode = |id: &str| find_preset_model(id).unwrap().language_mode;

    // Engines accepting a language parameter.
    assert_eq!(
        selectable("sherpa-onnx-whisper-large-v3"),
        LanguageMode::Selectable
    );
    assert_eq!(
        mode("sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17"),
        LanguageMode::Selectable
    );
    assert_eq!(
        mode("sherpa-onnx-funasr-nano-int8-2025-12-30"),
        LanguageMode::Selectable
    );

    // Engines ignoring or rejecting language overrides.
    assert_eq!(mode("qwen3-asr-0.6b-q8-gguf"), LanguageMode::Auto);
    assert_eq!(
        mode("sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25"),
        LanguageMode::Auto
    );
    assert_eq!(
        mode("sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en"),
        LanguageMode::Auto
    );
    assert_eq!(
        mode("sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en-int8"),
        LanguageMode::Auto
    );
    assert_eq!(
        mode("sherpa-onnx-dolphin-small-ctc-multi-lang-int8-2025-04-02"),
        LanguageMode::Auto
    );
    assert_eq!(
        mode("sherpa-onnx-fire-red-asr2-zh_en-int8-2026-02-26"),
        LanguageMode::Auto
    );
    assert_eq!(
        mode("sherpa-onnx-fire-red-asr2-zh_en-2026-02-26"),
        LanguageMode::Auto
    );
    assert_eq!(
        mode("sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8"),
        LanguageMode::Auto
    );
    assert_eq!(
        mode("sherpa-onnx-nemo-parakeet-tdt-0.6b-v3"),
        LanguageMode::Auto
    );
    assert_eq!(
        mode("sherpa-onnx-moonshine-base-zh-quantized-2026-02-27"),
        LanguageMode::Auto
    );
    assert_eq!(
        mode("sherpa-onnx-omnilingual-asr-1600-languages-1B-ctc-v2-int8-2026-02-05"),
        LanguageMode::Auto
    );
    assert_eq!(
        mode("sherpa-onnx-omnilingual-asr-1600-languages-1B-ctc-v2-2026-02-05"),
        LanguageMode::Auto
    );
    assert_eq!(
        mode("sherpa-onnx-x-asr-160ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05"),
        LanguageMode::Auto
    );

    // Single-language engines.
    assert_eq!(
        mode("sherpa-onnx-moonshine-base-en-quantized-2026-02-27"),
        LanguageMode::Fixed
    );
    assert_eq!(
        mode("sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27"),
        LanguageMode::Fixed
    );
    assert_eq!(
        mode("sherpa-onnx-streaming-zipformer-zh-xlarge-int8-2025-06-30"),
        LanguageMode::Fixed
    );

    // Companion models carry no language semantics anymore.
    assert_eq!(mode("silero-vad"), LanguageMode::None);
    assert_eq!(
        mode("sherpa-onnx-pyannote-segmentation-3-0"),
        LanguageMode::None
    );
}

#[test]
fn supports_language_follows_mode_rules() {
    let whisper = find_preset_model("sherpa-onnx-whisper-large-v3").unwrap();
    assert!(whisper.supports_language("auto"));
    assert!(whisper.supports_language("ja"));
    assert!(!whisper.supports_language("xx"));

    let zipformer =
        find_preset_model("sherpa-onnx-streaming-zipformer-zh-xlarge-int8-2025-06-30").unwrap();
    assert!(zipformer.supports_language("auto"));
    assert!(zipformer.supports_language("zh"));
    assert!(!zipformer.supports_language("en"));

    let x_asr = find_preset_model(
        "sherpa-onnx-x-asr-160ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05",
    )
    .unwrap();
    assert!(x_asr.supports_language("auto"));
    assert!(x_asr.supports_language("zh"));
    assert!(x_asr.supports_language("en"));
    assert!(!x_asr.supports_language("ja"));

    let vad = find_preset_model("silero-vad").unwrap();
    assert!(!vad.supports_language("auto"));

    let default_vad = find_preset_model(DEFAULT_VAD_MODEL_ID).unwrap();
    assert_eq!(default_vad.id, "firered-vad");
    assert!(!default_vad.supports_language("auto"));
}

#[test]
fn model_selection_labels_are_formatted_with_dot_separator() {
    let sensevoice =
        find_preset_model("sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17").unwrap();
    assert_eq!(sensevoice.selection_label(), "SenseVoice · Int8");

    let whisper = find_preset_model("sherpa-onnx-whisper-turbo").unwrap();
    assert_eq!(whisper.selection_label(), "Whisper · Large Turbo");

    let qwen = find_preset_model("sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25").unwrap();
    assert_eq!(qwen.selection_label(), "Qwen3 ASR · 0.6B Int8");

    let vad = find_preset_model("silero-vad").unwrap();
    assert_eq!(vad.selection_label(), "Silero - VAD");

    let snapshot =
        build_model_catalog_snapshot_with_installed_ids(Path::new("C:/models"), &HashSet::new());
    let sensevoice_opt = snapshot
        .selection_options
        .streaming
        .iter()
        .find(|opt| opt.id == "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17")
        .expect("SenseVoice option must exist");
    assert_eq!(sensevoice_opt.label, "SenseVoice · Int8");
}

#[test]
fn resolves_canonical_aliases_and_suggestions() {
    use sona_core::models::preset_models::{
        canonical_preset_model_id, format_unknown_model_error, suggest_preset_models,
    };

    assert_eq!(
        canonical_preset_model_id("whisper-turbo"),
        Some("sherpa-onnx-whisper-turbo")
    );
    assert_eq!(
        canonical_preset_model_id("sensevoice"),
        Some("sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17")
    );
    assert_eq!(
        canonical_preset_model_id("paraformer"),
        Some("sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en-int8")
    );
    assert_eq!(
        canonical_preset_model_id("confucius4-r2t2"),
        Some("confucius4-r2t2-q8-gguf")
    );
    assert_eq!(
        canonical_preset_model_id("r2t2"),
        Some("confucius4-r2t2-q8-gguf")
    );
    assert_eq!(
        canonical_preset_model_id("confucius4-r2t2-q8"),
        Some("confucius4-r2t2-q8-gguf")
    );
    assert_eq!(
        canonical_preset_model_id("confucius4-r2t2-f16"),
        Some("confucius4-r2t2-f16-gguf")
    );
    assert_eq!(
        canonical_preset_model_id("canary"),
        Some("sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr-int8")
    );
    assert_eq!(
        canonical_preset_model_id("canary-180m"),
        Some("sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr-int8")
    );
    assert_eq!(
        canonical_preset_model_id("canary-180m-int8"),
        Some("sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr-int8")
    );
    assert_eq!(
        canonical_preset_model_id("canary-180m-fp32"),
        Some("sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr")
    );
    assert_eq!(
        canonical_preset_model_id("canary-1b"),
        Some("sherpa-onnx-nemo-canary-1b-en-es-de-fr-int8")
    );
    assert_eq!(
        canonical_preset_model_id("canary-1b-int8"),
        Some("sherpa-onnx-nemo-canary-1b-en-es-de-fr-int8")
    );
    assert_eq!(
        canonical_preset_model_id("canary-1b-fp16"),
        Some("sherpa-onnx-nemo-canary-1b-en-es-de-fr")
    );
    assert_eq!(
        canonical_preset_model_id("canary-1b-fp32"),
        Some("sherpa-onnx-nemo-canary-1b-en-es-de-fr")
    );
    assert_eq!(
        canonical_preset_model_id("online-punct"),
        Some("sherpa-onnx-online-punct-en-2024-08-06")
    );
    assert_eq!(
        canonical_preset_model_id("online-punctuation"),
        Some("sherpa-onnx-online-punct-en-2024-08-06")
    );
    assert_eq!(
        canonical_preset_model_id("haas-ja"),
        Some("sherpa-onnx-nemo-haas-ja-v1.5-int8")
    );
    assert_eq!(
        canonical_preset_model_id("haas-ja-v1.5"),
        Some("sherpa-onnx-nemo-haas-ja-v1.5-int8")
    );
    assert_eq!(
        canonical_preset_model_id("haas-ja-v1.0"),
        Some("sherpa-onnx-nemo-haas-ja-v1.0-int8")
    );
    assert_eq!(
        canonical_preset_model_id("haas-ja-v1.0-fp32"),
        Some("sherpa-onnx-nemo-haas-ja-v1.0")
    );
    assert_eq!(
        canonical_preset_model_id("firered-vad"),
        Some("firered-vad")
    );
    assert_eq!(
        canonical_preset_model_id("punctuation"),
        Some("firered-punc-q8w")
    );
    assert_eq!(
        canonical_preset_model_id("firered-punc"),
        Some("firered-punc-q8w")
    );
    assert_eq!(
        canonical_preset_model_id("pcs-47lang"),
        Some("punct-pcs-47lang-int8")
    );
    assert_eq!(
        canonical_preset_model_id("xlm-roberta-punct"),
        Some("punct-xlm-roberta-47lang-int8")
    );
    let whisper = find_preset_model("whisper-turbo").expect("alias whisper-turbo must resolve");
    assert_eq!(whisper.id, "sherpa-onnx-whisper-turbo");

    let sensevoice = find_preset_model("sensevoice").expect("alias sensevoice must resolve");
    assert_eq!(
        sensevoice.id,
        "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17"
    );

    let suggestions = suggest_preset_models("whispr");
    assert!(suggestions.contains(&"whisper-turbo"));
    let confucius_suggestions = suggest_preset_models("confucius");
    assert!(confucius_suggestions.contains(&"confucius4-r2t2"));

    let r2t2_suggestions = suggest_preset_models("r2t2");
    assert!(r2t2_suggestions.contains(&"confucius4-r2t2"));

    let error_msg = format_unknown_model_error("whispr");
    assert!(error_msg.contains("Did you mean"));
    assert!(error_msg.contains("whisper-turbo"));
}

#[test]
fn all_preset_models_have_valid_catalog_enums() {
    use sona_core::models::preset_models::{ModelCatalogMode, ModelCatalogModelType, ModelEngine};

    let presets = preset_models();
    assert!(!presets.is_empty(), "presets should not be empty");

    for model in presets {
        let model_type: Result<ModelCatalogModelType, _> = model.model_type.parse();
        assert!(
            model_type.is_ok(),
            "Model '{}' type '{}' failed to parse into ModelCatalogModelType: {:?}",
            model.id,
            model.model_type,
            model_type.err()
        );

        if let Some(modes) = &model.modes {
            for mode in modes {
                let parsed_mode: Result<ModelCatalogMode, _> = mode.parse();
                assert!(
                    parsed_mode.is_ok(),
                    "Model '{}' mode '{}' failed to parse into ModelCatalogMode: {:?}",
                    model.id,
                    mode,
                    parsed_mode.err()
                );
            }
        }

        let engine_str = model.engine.as_deref().unwrap_or("sherpa-onnx");
        let parsed_engine: Result<ModelEngine, _> = engine_str.parse();
        assert!(
            parsed_engine.is_ok(),
            "Model '{}' engine '{}' failed to parse into ModelEngine: {:?}",
            model.id,
            engine_str,
            parsed_engine.err()
        );
    }

    let snapshot =
        build_model_catalog_snapshot_with_installed_ids(Path::new("/dummy"), &HashSet::new());
    assert_eq!(snapshot.models.len(), presets.len());
}

#[test]
fn canary_presets_are_verified_bundles() {
    for (id, expected_encoder, expected_decoder) in [
        (
            "sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr-int8",
            "encoder.int8.onnx",
            "decoder.int8.onnx",
        ),
        (
            "sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr",
            "encoder.onnx",
            "decoder.onnx",
        ),
        (
            "sherpa-onnx-nemo-canary-1b-en-es-de-fr-int8",
            "encoder.int8.onnx",
            "decoder.int8.onnx",
        ),
        (
            "sherpa-onnx-nemo-canary-1b-en-es-de-fr",
            "encoder.fp16.onnx",
            "decoder.fp16.onnx",
        ),
    ] {
        let model = find_preset_model(id).unwrap();
        assert_eq!(model.name, "Canary");
        assert_eq!(model.group_id.as_deref(), Some("canary"));
        assert_eq!(model.model_type, "canary");
        assert_eq!(model.engine.as_deref(), Some("sherpa-onnx"));
        assert!(model.supports_mode("streaming"));
        assert!(model.supports_mode("batch"));
        assert_eq!(model.languages, vec!["de", "en", "es", "fr"]);

        let rules = model.resolved_rules();
        assert!(rules.requires_vad);
        assert!(!rules.requires_punctuation);
        assert!(rules.initial_refresh_rate_ms.is_some());

        let file_config = model.file_config.as_ref().unwrap();
        assert_eq!(file_config.encoder.as_deref(), Some(expected_encoder));
        assert_eq!(file_config.decoder.as_deref(), Some(expected_decoder));
        assert_eq!(file_config.tokens.as_deref(), Some("tokens.txt"));
    }
}

#[test]
fn new_sherpa_204_presets_are_verified_bundles() {
    for (id, expected_version, expected_model, expected_artifacts) in [
        (
            "sherpa-onnx-fire-red-asr2-ctc-zh_en-int8-2026-02-25",
            "CTC Int8",
            "model.int8.onnx",
            2,
        ),
        (
            "sherpa-onnx-fire-red-asr2-ctc-zh_en-2026-02-25",
            "CTC Fp32",
            "model.onnx",
            3,
        ),
    ] {
        let model = find_preset_model(id).unwrap();
        assert_eq!(model.name, "FireRedASR2");
        assert_eq!(model.group_id.as_deref(), Some("firered-asr2"));
        assert_eq!(model.model_type, "fire-red-asr-ctc");
        assert_eq!(model.version_label.as_deref(), Some(expected_version));
        assert!(model.supports_mode("streaming"));
        assert!(model.supports_mode("batch"));
        assert_eq!(model.artifacts.len(), expected_artifacts);
        let fc = model.file_config.as_ref().unwrap();
        assert_eq!(fc.model.as_deref(), Some(expected_model));
        assert_eq!(fc.tokens.as_deref(), Some("tokens.txt"));
    }

    for (id, expected_version, expected_encoder, expected_decoder) in [
        (
            "sherpa-onnx-rumble-2-flash-int8-2026-12-04",
            "Int8",
            "encoder.int8.onnx",
            "decoder.int8.onnx",
        ),
        (
            "sherpa-onnx-rumble-2-flash-2026-12-04",
            "Fp32",
            "encoder.onnx",
            "decoder.onnx",
        ),
    ] {
        let model = find_preset_model(id).unwrap();
        assert_eq!(model.group_id.as_deref(), Some("rumble-2-flash"));
        assert_eq!(model.model_type, "qwen3-asr");
        assert_eq!(model.version_label.as_deref(), Some(expected_version));
        assert_eq!(model.languages.len(), 45);
        assert_eq!(model.language_mode, LanguageMode::Auto);
        let fc = model.file_config.as_ref().unwrap();
        assert_eq!(fc.conv_frontend.as_deref(), Some("conv_frontend.onnx"));
        assert_eq!(fc.encoder.as_deref(), Some(expected_encoder));
        assert_eq!(fc.decoder.as_deref(), Some(expected_decoder));
        assert_eq!(fc.tokenizer.as_deref(), Some("tokenizer"));
    }

    for (id, expected_version, expected_encoder) in [
        (
            "sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-streaming-240ms",
            "240ms Int8",
            "encoder.int8.onnx",
        ),
        (
            "sherpa-onnx-nemo-parakeet-unified-en-0.6b-streaming-240ms",
            "240ms Fp32",
            "encoder.onnx",
        ),
        (
            "sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-streaming-1120ms",
            "1120ms Int8",
            "encoder.int8.onnx",
        ),
        (
            "sherpa-onnx-nemo-parakeet-unified-en-0.6b-streaming-1120ms",
            "1120ms Fp32",
            "encoder.onnx",
        ),
    ] {
        let model = find_preset_model(id).unwrap();
        assert_eq!(model.group_id.as_deref(), Some("parakeet-unified"));
        assert_eq!(model.model_type, "parakeet-unified");
        assert_eq!(model.version_label.as_deref(), Some(expected_version));
        assert!(model.supports_mode("streaming"));
        assert!(!model.supports_mode("batch"));
        assert_eq!(model.languages, vec!["en"]);
        assert_eq!(model.language_mode, LanguageMode::Fixed);
        let fc = model.file_config.as_ref().unwrap();
        assert_eq!(fc.encoder.as_deref(), Some(expected_encoder));
        assert_eq!(fc.tokens.as_deref(), Some("tokens.txt"));
    }

    for (id, expected_version, expected_encoder, expected_artifacts) in [
        (
            "sherpa-onnx-nemo-haas-ja-v1.5-int8",
            "v1.5 Int8",
            "encoder.int8.onnx",
            4,
        ),
        (
            "sherpa-onnx-nemo-haas-ja-v1.0-int8",
            "v1.0 Int8",
            "encoder.int8.onnx",
            4,
        ),
        (
            "sherpa-onnx-nemo-haas-ja-v1.0",
            "v1.0 Fp32",
            "encoder.onnx",
            5,
        ),
    ] {
        let haas = find_preset_model(id).unwrap();
        assert_eq!(haas.group_id.as_deref(), Some("haas-ja"));
        assert_eq!(haas.model_type, "parakeet-tdt");
        assert_eq!(haas.version_label.as_deref(), Some(expected_version));
        assert_eq!(haas.languages, vec!["ja"]);
        assert_eq!(haas.language_mode, LanguageMode::Fixed);
        assert_eq!(haas.labels, vec![ModelLabel::Accurate]);
        assert_eq!(
            haas.resolved_rules().timestamp_support_hint,
            Some(TimestampSupportHint::Token)
        );
        assert!(haas.supports_mode("streaming"));
        assert!(haas.supports_mode("batch"));
        assert_eq!(haas.artifacts.len(), expected_artifacts);
        let fc = haas.file_config.as_ref().unwrap();
        assert_eq!(fc.encoder.as_deref(), Some(expected_encoder));
        assert_eq!(fc.tokens.as_deref(), Some("tokens.txt"));
    }

    let firered_vad = find_preset_model("firered-vad").unwrap();
    assert_eq!(firered_vad.model_type, "vad");
    assert_eq!(firered_vad.engine.as_deref(), Some("ort"));
    assert_eq!(firered_vad.language_mode, LanguageMode::None);
    assert_eq!(firered_vad.size, "~2.2 MB");
    assert_eq!(firered_vad.artifacts.len(), 3);

    let firered_punc = find_preset_model("firered-punc-q8w").unwrap();
    assert_eq!(firered_punc.model_type, "punctuation");
    assert_eq!(firered_punc.engine.as_deref(), Some("ort"));
    assert_eq!(firered_punc.is_recommended, Some(true));
    assert_eq!(firered_punc.languages, vec!["en", "zh"]);
    assert_eq!(firered_punc.language_mode, LanguageMode::Auto);
    assert_eq!(firered_punc.size, "~155 MB");
    assert_eq!(firered_punc.artifacts.len(), 3);

    for (id, expected_version, expected_size) in [
        ("punct-pcs-47lang-int8", "Lite Int8", "~57 MB"),
        ("punct-xlm-roberta-47lang-int8", "XLM-R Int8", "~271 MB"),
    ] {
        let model = find_preset_model(id).unwrap();
        assert_eq!(model.model_type, "punctuation");
        assert_eq!(model.engine.as_deref(), Some("ort"));
        assert_eq!(model.group_id.as_deref(), Some("punct-47lang"));
        assert_eq!(model.version_label.as_deref(), Some(expected_version));
        assert_eq!(model.languages.len(), 47);
        assert_eq!(model.language_mode, LanguageMode::Auto);
        assert_eq!(model.size, expected_size);
        assert_eq!(model.artifacts.len(), 3);
    }

    assert_eq!(
        sona_core::models::preset_models::canonical_preset_model_id("haas-ja"),
        Some("sherpa-onnx-nemo-haas-ja-v1.5-int8")
    );
    assert_eq!(
        sona_core::models::preset_models::canonical_preset_model_id("haas-ja-int8"),
        Some("sherpa-onnx-nemo-haas-ja-v1.5-int8")
    );
    assert_eq!(
        sona_core::models::preset_models::canonical_preset_model_id("haas-ja-fp32"),
        Some("sherpa-onnx-nemo-haas-ja-v1.0")
    );
    assert_eq!(DEFAULT_VAD_MODEL_ID, "firered-vad");
    let haas_v1_int8 = find_preset_model("sherpa-onnx-nemo-haas-ja-v1.0-int8").unwrap();
    for artifact in &haas_v1_int8.artifacts {
        assert!(
            artifact
                .url
                .contains("/resolve/590e659cbb14dc72b709fb0d41a5a7239e9239f3/"),
            "expected pinned commit URL for {}",
            artifact.filename
        );
    }
}
#[test]
fn opus_mt_presets_are_verified_bundles() {
    for id in [
        "opus-mt-en-zh",
        "opus-mt-zh-en",
        "opus-mt-ja-zh",
        "opus-mt-zh-ja",
    ] {
        let model = find_preset_model(id).unwrap();
        assert_eq!(model.model_type, "onnx-nmt");
        assert_eq!(model.engine.as_deref(), Some("onnx-nmt"));
        assert_eq!(model.artifacts.len(), 5);

        let file_config = model.file_config.as_ref().unwrap();
        assert_eq!(file_config.encoder.as_deref(), Some("encoder_model.onnx"));
        assert_eq!(file_config.decoder.as_deref(), Some("decoder_model.onnx"));
        assert_eq!(file_config.source_spm.as_deref(), Some("source.spm"));
        assert_eq!(file_config.target_spm.as_deref(), Some("target.spm"));
        assert_eq!(file_config.vocab.as_deref(), Some("vocab.json"));
        for artifact in &model.artifacts {
            assert!(artifact.url.starts_with("https://huggingface.co/"));
            assert!(artifact.size_bytes.is_some_and(|s| s > 100_000));
        }
    }
}

#[test]
fn compatible_punctuation_fallback_excludes_english_only_online_punct() {
    use sona_core::models::preset_models::{
        COMPATIBLE_PUNCTUATION_MODEL_IDS, DEFAULT_PUNCTUATION_MODEL_ID, ModelDependencyConfigKey,
        build_model_catalog_snapshot_with_installed_ids,
    };
    use std::collections::HashSet;

    assert!(
        !COMPATIBLE_PUNCTUATION_MODEL_IDS.contains(&"sherpa-onnx-online-punct-en-2024-08-06"),
        "English-only online punctuator must not be part of generic fallback"
    );

    let mut installed = HashSet::new();
    installed.insert("sherpa-onnx-online-punct-en-2024-08-06".to_string());
    let snapshot =
        build_model_catalog_snapshot_with_installed_ids(std::path::Path::new("models"), &installed);
    let requests = snapshot
        .dependency_requests_by_model_id
        .get("sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en")
        .expect("paraformer should request punctuation");
    let punct_request = requests
        .iter()
        .find(|r| r.config_key == ModelDependencyConfigKey::PunctuationModelPath)
        .expect("punctuation dependency request should exist");
    assert_eq!(punct_request.model_id, DEFAULT_PUNCTUATION_MODEL_ID);
    assert!(!punct_request.is_installed);
}
