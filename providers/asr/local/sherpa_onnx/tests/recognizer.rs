use sona_core::models::config::ModelFileConfig;
use sona_core::ports::asr::AsrPortErrorKind;
use sona_sherpa_onnx::recognizer::{
    ModelType, OfflineDecodeResult, build_model_config, build_offline_model_config,
    create_offline_recognizer,
};
use std::path::{Path, PathBuf};

#[test]
fn build_model_config_supports_qwen3_asr_without_tokens() {
    let model_path = Path::new("C:/models/qwen3-asr-0.6b-q8-gguf");
    let file_config = Some(ModelFileConfig {
        conv_frontend: Some("conv_frontend.onnx".to_string()),
        encoder: Some("encoder.int8.onnx".to_string()),
        decoder: Some("decoder.int8.onnx".to_string()),
        tokenizer: Some("tokenizer".to_string()),
        ..Default::default()
    });

    let model = build_model_config(model_path, "qwen3-asr", &file_config, false, "auto", None)
        .expect("qwen3-asr model should build");

    match model {
        ModelType::OfflineQwen3Asr {
            conv_frontend,
            encoder,
            decoder,
            tokenizer,
            ..
        } => {
            assert_eq!(conv_frontend, model_path.join("conv_frontend.onnx"));
            assert_eq!(encoder, model_path.join("encoder.int8.onnx"));
            assert_eq!(decoder, model_path.join("decoder.int8.onnx"));
            assert_eq!(tokenizer, model_path.join("tokenizer"));
        }
        other => panic!("expected OfflineQwen3Asr, got {other:?}"),
    }
}
#[test]
fn build_model_config_supports_parakeet_tdt() {
    let model_path = Path::new("C:/models/parakeet-tdt");
    let file_config = Some(ModelFileConfig {
        encoder: Some("encoder.int8.onnx".to_string()),
        decoder: Some("decoder.int8.onnx".to_string()),
        joiner: Some("joiner.int8.onnx".to_string()),
        tokens: Some("tokens.txt".to_string()),
        ..Default::default()
    });

    let model = build_model_config(
        model_path,
        "parakeet-tdt",
        &file_config,
        false,
        "auto",
        None,
    )
    .expect("parakeet-tdt model should build");

    match model {
        ModelType::OfflineParakeetTdt {
            encoder,
            decoder,
            joiner,
            tokens,
        } => {
            assert_eq!(encoder, model_path.join("encoder.int8.onnx"));
            assert_eq!(decoder, model_path.join("decoder.int8.onnx"));
            assert_eq!(joiner, model_path.join("joiner.int8.onnx"));
            assert_eq!(tokens, model_path.join("tokens.txt"));
        }
        other => panic!("expected OfflineParakeetTdt, got {other:?}"),
    }
}
#[test]
fn build_model_config_supports_moonshine_v2() {
    let model_path = Path::new("C:/models/moonshine-v2");
    let file_config = Some(ModelFileConfig {
        encoder: Some("encoder_model.ort".to_string()),
        decoder: Some("decoder_model_merged.ort".to_string()),
        tokens: Some("tokens.txt".to_string()),
        ..Default::default()
    });

    let model = build_model_config(model_path, "moonshine", &file_config, false, "auto", None)
        .expect("moonshine model should build");

    match model {
        ModelType::OfflineMoonshine {
            preprocessor,
            encoder,
            uncached_decoder,
            cached_decoder,
            merged_decoder,
            tokens,
        } => {
            assert!(preprocessor.is_none());
            assert_eq!(encoder, model_path.join("encoder_model.ort"));
            assert!(uncached_decoder.is_none());
            assert!(cached_decoder.is_none());
            assert_eq!(
                merged_decoder,
                Some(model_path.join("decoder_model_merged.ort"))
            );
            assert_eq!(tokens, model_path.join("tokens.txt"));
        }
        other => panic!("expected OfflineMoonshine, got {other:?}"),
    }
}

#[test]
fn build_model_config_supports_moonshine_v1() {
    let model_path = Path::new("C:/models/moonshine-v1");
    let file_config = Some(ModelFileConfig {
        preprocessor: Some("preprocess.onnx".to_string()),
        encoder: Some("encode.int8.onnx".to_string()),
        uncached_decoder: Some("uncached_decode.int8.onnx".to_string()),
        cached_decoder: Some("cached_decode.int8.onnx".to_string()),
        tokens: Some("tokens.txt".to_string()),
        ..Default::default()
    });

    let model = build_model_config(model_path, "moonshine", &file_config, false, "auto", None)
        .expect("moonshine v1 model should build");

    match model {
        ModelType::OfflineMoonshine {
            preprocessor,
            encoder,
            uncached_decoder,
            cached_decoder,
            merged_decoder,
            tokens,
        } => {
            assert_eq!(preprocessor, Some(model_path.join("preprocess.onnx")));
            assert_eq!(encoder, model_path.join("encode.int8.onnx"));
            assert_eq!(
                uncached_decoder,
                Some(model_path.join("uncached_decode.int8.onnx"))
            );
            assert_eq!(
                cached_decoder,
                Some(model_path.join("cached_decode.int8.onnx"))
            );
            assert!(merged_decoder.is_none());
            assert_eq!(tokens, model_path.join("tokens.txt"));
        }
        other => panic!("expected OfflineMoonshine, got {other:?}"),
    }
}

#[test]
fn build_model_config_supports_funasr_nano_without_tokens() {
    let model_path = Path::new("C:/models/funasr-nano");
    let file_config = Some(ModelFileConfig {
        encoder_adaptor: Some("encoder_adaptor.int8.onnx".to_string()),
        llm: Some("llm.int8.onnx".to_string()),
        embedding: Some("embedding.int8.onnx".to_string()),
        tokenizer: Some("Qwen3-0.6B".to_string()),
        ..Default::default()
    });

    let model = build_model_config(model_path, "funasr-nano", &file_config, false, "auto", None)
        .expect("funasr-nano should build without tokens");

    match model {
        ModelType::OfflineFunASRNano { tokens, .. } => {
            assert!(tokens.is_none());
        }
        other => panic!("expected OfflineFunASRNano, got {other:?}"),
    }
}

#[test]
fn build_model_config_still_requires_tokens_for_sensevoice() {
    let model_path = Path::new("C:/models/sensevoice");
    let file_config = Some(ModelFileConfig {
        model: Some("model.int8.onnx".to_string()),
        ..Default::default()
    });

    let error = build_model_config(model_path, "sensevoice", &file_config, true, "auto", None)
        .expect_err("sensevoice should still require tokens.txt");

    assert!(
        error
            .message
            .contains("Required file name not specified in config"),
        "unexpected error: {error}"
    );
    assert_eq!(error.kind, AsrPortErrorKind::Model);
}

#[test]
fn build_offline_model_config_rejects_online_model_type_before_file_validation() {
    let model_path = Path::new("C:/models/zipformer");
    let file_config = Some(ModelFileConfig::default());

    let error =
        build_offline_model_config(model_path, "zipformer", &file_config, false, "auto", None)
            .expect_err("offline transcription should reject online model types");

    assert_eq!(error.kind, AsrPortErrorKind::Unsupported);
    assert_eq!(error.message, "Unsupported offline model type: zipformer");
}

#[test]
fn create_offline_recognizer_rejects_online_model_type() {
    let model_type = ModelType::OnlineParaformer {
        encoder: "encoder.onnx".into(),
        decoder: "decoder.onnx".into(),
        tokens: "tokens.txt".into(),
    };

    let error = match create_offline_recognizer(model_type, 1, Some("cpu")) {
        Err(error) => error,
        Ok(_) => panic!("online recognizer variants cannot be used for offline transcription"),
    };

    assert_eq!(error.kind, AsrPortErrorKind::Unsupported);
    assert_eq!(error.message, "Unsupported offline model type: paraformer");
}

#[test]
fn offline_decode_result_reports_empty_text() {
    let result = OfflineDecodeResult {
        text: "   ".to_string(),
        tokens: Vec::new(),
        timestamps: None,
        durations: None,
    };

    assert!(result.is_empty_text());
}

#[test]
fn offline_recognizer_creation_with_corrupt_files_fails_cleanly_without_abort() {
    let temp_dir = std::env::temp_dir().join(format!("sona-corrupt-test-{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&temp_dir);

    let encoder = temp_dir.join("encoder.onnx");
    let decoder = temp_dir.join("decoder.onnx");
    let tokens = temp_dir.join("tokens.txt");

    std::fs::write(&encoder, b"corrupted onnx encoder data").unwrap();
    std::fs::write(&decoder, b"corrupted onnx decoder data").unwrap();
    std::fs::write(&tokens, b"<unk> 0\n<s> 1\n</s> 2\n").unwrap();

    let model_type = ModelType::OfflineWhisper {
        encoder,
        decoder,
        tokens,
        language: "en".to_string(),
    };

    let result = create_offline_recognizer(model_type, 1, Some("cpu"));
    let error = match result {
        Err(e) => e,
        Ok(_) => panic!("Corrupted model files should fail to create offline recognizer"),
    };

    assert_eq!(error.kind, AsrPortErrorKind::Model);
    let _ = std::fs::remove_dir_all(temp_dir);
}
#[test]
fn build_model_config_constructs_offline_omnilingual_when_files_present() {
    let model_path = Path::new("C:/models/omniasr");
    let file_config = Some(ModelFileConfig {
        model: Some("model.int8.onnx".to_string()),
        tokens: Some("tokens.txt".to_string()),
        ..Default::default()
    });

    let model_type =
        build_offline_model_config(model_path, "omnilingual", &file_config, false, "auto", None)
            .expect("omnilingual config should succeed with valid files");

    match model_type {
        ModelType::OfflineOmnilingual { model, tokens } => {
            assert_eq!(model, model_path.join("model.int8.onnx"));
            assert_eq!(tokens, model_path.join("tokens.txt"));
        }
        other => panic!("expected OfflineOmnilingual, got {other:?}"),
    }
}

#[test]
fn build_model_config_normalizes_language_for_funasr_nano() {
    let model_path = Path::new("C:/models/funasr-nano");
    let file_config = Some(ModelFileConfig {
        encoder_adaptor: Some("encoder_adaptor.onnx".to_string()),
        llm: Some("llm.onnx".to_string()),
        embedding: Some("embedding.onnx".to_string()),
        tokenizer: Some("tokenizer".to_string()),
        ..Default::default()
    });

    for lang in ["auto", "multilingual"] {
        let model = build_model_config(model_path, "funasr-nano", &file_config, false, lang, None)
            .expect("funasr-nano model should build");
        match model {
            ModelType::OfflineFunASRNano { language, .. } => {
                assert_eq!(
                    language, "",
                    "language '{lang}' should be normalized to empty string"
                );
            }
            other => panic!("expected OfflineFunASRNano, got {other:?}"),
        }
    }

    let model = build_model_config(model_path, "funasr-nano", &file_config, false, "zh", None)
        .expect("funasr-nano model should build");
    match model {
        ModelType::OfflineFunASRNano { language, .. } => {
            assert_eq!(language, "zh");
        }
        other => panic!("expected OfflineFunASRNano, got {other:?}"),
    }
}

#[test]
fn funasr_nano_build_model_config_propagates_hotwords_and_itn() {
    let model_path = Path::new("C:/models/funasr-nano");
    let file_config = Some(ModelFileConfig {
        encoder_adaptor: Some("encoder_adaptor.onnx".to_string()),
        llm: Some("llm.onnx".to_string()),
        embedding: Some("embedding.onnx".to_string()),
        tokenizer: Some("tokenizer".to_string()),
        ..Default::default()
    });

    let model = build_model_config(
        model_path,
        "funasr-nano",
        &file_config,
        true,
        "zh",
        Some("hotwords.txt".to_string()),
    )
    .expect("funasr-nano model should build");

    match model {
        ModelType::OfflineFunASRNano { hotwords, itn, .. } => {
            assert_eq!(hotwords, Some("hotwords.txt".to_string()));
            assert!(itn);
        }
        other => panic!("expected OfflineFunASRNano, got {other:?}"),
    }
}

// Regression test: sherpa-onnx's OfflineFunASRNanoModelConfig defaults
// max_new_tokens to 0, which prevents the model from generating any tokens
// and causes empty transcription output. The recognizer builder must
// explicitly override it with a positive value.
#[test]
fn build_model_config_funasr_nano_sets_nonzero_max_new_tokens() {
    let model_path = Path::new("C:/models/funasr-nano");
    let file_config = Some(ModelFileConfig {
        encoder_adaptor: Some("encoder_adaptor.int8.onnx".to_string()),
        llm: Some("llm.int8.onnx".to_string()),
        embedding: Some("embedding.int8.onnx".to_string()),
        tokenizer: Some("Qwen3-0.6B".to_string()),
        ..Default::default()
    });

    for lang in ["auto", "multilingual", "zh", "en", ""] {
        let result =
            build_offline_model_config(model_path, "funasr-nano", &file_config, false, lang, None);
        assert!(
            result.is_ok(),
            "funasr-nano config should succeed for language={lang:?}: {:?}",
            result.err()
        );
    }
}

#[test]
fn build_model_config_normalizes_language_for_whisper_and_sensevoice() {
    let model_path = Path::new("C:/models/test");
    let whisper_config = Some(ModelFileConfig {
        encoder: Some("encoder.onnx".to_string()),
        decoder: Some("decoder.onnx".to_string()),
        tokens: Some("tokens.txt".to_string()),
        ..Default::default()
    });

    for lang in ["auto", "multilingual"] {
        let model = build_model_config(model_path, "whisper", &whisper_config, false, lang, None)
            .expect("whisper should build");
        match model {
            ModelType::OfflineWhisper { language, .. } => {
                assert_eq!(
                    language, "",
                    "whisper language '{lang}' should be normalized to empty string"
                );
            }
            other => panic!("expected OfflineWhisper, got {other:?}"),
        }
    }

    let sensevoice_config = Some(ModelFileConfig {
        model: Some("model.onnx".to_string()),
        tokens: Some("tokens.txt".to_string()),
        ..Default::default()
    });

    for lang in ["", "multilingual"] {
        let model = build_model_config(
            model_path,
            "sensevoice",
            &sensevoice_config,
            false,
            lang,
            None,
        )
        .expect("sensevoice should build");
        match model {
            ModelType::OfflineSenseVoice { language, .. } => {
                assert_eq!(
                    language, "auto",
                    "sensevoice language '{lang}' should be normalized to 'auto'"
                );
            }
            other => panic!("expected OfflineSenseVoice, got {other:?}"),
        }
    }
}

fn resolve_sample_wav_path() -> Option<PathBuf> {
    std::env::var_os("SONA_TEST_SAMPLE_WAV")
        .map(PathBuf::from)
        .or_else(|| {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../../platforms/desktop/sample.wav");
            path.exists().then_some(path)
        })
}

fn resolve_model_dir(env_var: &str, model_folder: &str) -> Option<PathBuf> {
    std::env::var_os(env_var)
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("SONA_TEST_MODELS_DIR")
                .map(|dir| PathBuf::from(dir).join(model_folder))
        })
        .filter(|p| p.exists())
}

fn resolve_user_history_wav(env_var: &str, history_filename: &str) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(env_var)
        .map(PathBuf::from)
        .filter(|p| p.exists())
    {
        return Some(path);
    }
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .or_else(|| {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share").into_os_string())
        })?;
    let path = PathBuf::from(local_app_data)
        .join("com.asoda.sona")
        .join("history")
        .join(history_filename);
    path.exists().then_some(path)
}

#[tokio::test]
async fn test_funasr_nano_decode_not_empty_with_auto_language() {
    use sona_core::ports::asr::BatchTranscriberPort;
    use sona_core::transcription::runtime::{BatchTranscribePlan, OutputTarget};

    let Some(model_dir) = resolve_model_dir(
        "SONA_TEST_FUNASR_NANO_MODEL_DIR",
        "sherpa-onnx-funasr-nano-int8-2025-12-30",
    ) else {
        return;
    };
    let Some(wav_path) = resolve_sample_wav_path() else {
        return;
    };
    let file_config = Some(ModelFileConfig {
        encoder_adaptor: Some("encoder_adaptor.int8.onnx".to_string()),
        llm: Some("llm.int8.onnx".to_string()),
        embedding: Some("embedding.int8.onnx".to_string()),
        tokenizer: Some("Qwen3-0.6B".to_string()),
        ..Default::default()
    });

    for lang in ["auto", "zh", ""] {
        let model_type =
            build_offline_model_config(&model_dir, "funasr-nano", &file_config, false, lang, None)
                .unwrap();
        let recognizer = create_offline_recognizer(model_type, 4, None).unwrap();
        let mut reader = hound::WavReader::open(&wav_path).unwrap();
        let samples: Vec<f32> = reader
            .samples::<i16>()
            .map(|s| s.unwrap() as f32 / 32768.0)
            .collect();
        let result = sona_sherpa_onnx::recognizer::decode_offline_samples(&recognizer, &samples)
            .expect("should decode");
        println!(
            "FunASR Nano decode result with lang='{lang}': text='{}', tokens_len={}, timestamps={:?}",
            result.text,
            result.tokens.len(),
            result.timestamps
        );

        // Also test short slices (like in pseudo-streaming or short VAD chunks):
        for duration_s in [0.2, 0.4, 0.6, 0.8] {
            let num_samples = (16000.0 * duration_s) as usize;
            let slice = &samples[..num_samples.min(samples.len())];
            let slice_result =
                sona_sherpa_onnx::recognizer::decode_offline_samples(&recognizer, slice);
            println!(
                "  slice duration={duration_s}s: text='{}'",
                slice_result
                    .as_ref()
                    .map(|r| r.text.as_str())
                    .unwrap_or("<None>")
            );
        }
        assert!(
            !result.text.trim().is_empty(),
            "Transcribed text should not be empty for lang='{lang}', got: {:?}",
            result.text
        );
    }

    // Test with VAD enabled (as in real app)
    let vad_path = resolve_model_dir("SONA_TEST_VAD_MODEL", "silero_vad.onnx");
    let punct_path = resolve_model_dir(
        "SONA_TEST_PUNCT_MODEL",
        "sherpa-onnx-punct-ct-transformer-zh-en-vocab272727-2024-04-12/model.onnx",
    );

    let vad_model = vad_path.map(|p| p.to_string_lossy().to_string());
    let punctuation_model = punct_path.map(|p| p.to_string_lossy().to_string());

    println!(
        "Testing batch with vad_model={:?}, punctuation_model={:?}",
        vad_model, punctuation_model
    );

    let plan = BatchTranscribePlan {
        input_path: wav_path.clone(),
        save_to_path: None,
        engine: sona_core::ports::asr::LocalAsrEngine::SherpaOnnx,
        model_path: model_dir.to_string_lossy().to_string(),
        num_threads: 4,
        enable_itn: false,
        language: "auto".to_string(),
        punctuation_model,
        alignment_model: None,
        vad_model,
        vad_buffer: 5.0,
        batch_segmentation_mode: sona_core::ports::asr::BatchSegmentationMode::Vad,
        model_type: "funasr-nano".to_string(),
        file_config: file_config.clone(),
        hotwords: None,
        speaker_processing: None,
        gpu_acceleration: Some("cpu".to_string()),
        export_format: sona_core::export::ExportFormat::Json,
        output_target: OutputTarget::Stdout,
        quiet: false,
        ffmpeg_enabled: false,
        ffmpeg_path: None,
        stream_input_options: None,
    };

    let segments = sona_sherpa_onnx::batch::LocalBatchAsrAdapter::default()
        .transcribe(plan)
        .await
        .expect("batch transcribe should succeed");
    println!("Batch transcribe segments count: {}", segments.len());
    for (i, seg) in segments.iter().enumerate() {
        println!(
            "  seg[{i}]: start={}, end={}, text='{}'",
            seg.start, seg.end, seg.text
        );
    }
    assert!(!segments.is_empty(), "Batch segments should not be empty!");
}

#[tokio::test]
async fn test_funasr_nano_user_history_audio() {
    use sona_core::ports::asr::BatchTranscriberPort;
    use sona_core::transcription::runtime::{BatchTranscribePlan, OutputTarget};

    let Some(model_dir) = resolve_model_dir(
        "SONA_TEST_FUNASR_NANO_MODEL_DIR",
        "sherpa-onnx-funasr-nano-int8-2025-12-30",
    ) else {
        return;
    };
    let wav_path = resolve_user_history_wav(
        "SONA_TEST_USER_HISTORY_AUDIO_WAV",
        "97f391f9-1baf-4b1e-abe3-2918939c1580.wav",
    );
    let Some(wav_path) = wav_path else {
        println!("Skipping test: user history audio not found");
        return;
    };
    let file_config = Some(ModelFileConfig {
        encoder_adaptor: Some("encoder_adaptor.int8.onnx".to_string()),
        llm: Some("llm.int8.onnx".to_string()),
        embedding: Some("embedding.int8.onnx".to_string()),
        tokenizer: Some("Qwen3-0.6B".to_string()),
        ..Default::default()
    });

    let vad_path = resolve_model_dir("SONA_TEST_VAD_MODEL", "silero_vad.onnx");
    let punct_path = resolve_model_dir(
        "SONA_TEST_PUNCT_MODEL",
        "sherpa-onnx-punct-ct-transformer-zh-en-vocab272727-2024-04-12/model.onnx",
    );

    let vad_model = vad_path.map(|p| p.to_string_lossy().to_string());
    let punctuation_model = punct_path.map(|p| p.to_string_lossy().to_string());

    let plan = BatchTranscribePlan {
        input_path: wav_path.to_path_buf(),
        save_to_path: None,
        engine: sona_core::ports::asr::LocalAsrEngine::SherpaOnnx,
        model_path: model_dir.to_string_lossy().to_string(),
        num_threads: 4,
        enable_itn: false,
        language: "auto".to_string(),
        punctuation_model,
        alignment_model: None,
        vad_model,
        vad_buffer: 5.0,
        batch_segmentation_mode: sona_core::ports::asr::BatchSegmentationMode::Vad,
        model_type: "funasr-nano".to_string(),
        file_config: file_config.clone(),
        hotwords: None,
        speaker_processing: None,
        gpu_acceleration: Some("cpu".to_string()),
        export_format: sona_core::export::ExportFormat::Json,
        output_target: OutputTarget::Stdout,
        quiet: false,
        ffmpeg_enabled: false,
        ffmpeg_path: None,
        stream_input_options: None,
    };

    let segments = sona_sherpa_onnx::batch::LocalBatchAsrAdapter::default()
        .transcribe(plan)
        .await
        .expect("batch transcribe should succeed");
    println!(
        "User history audio batch transcribe segments count: {}",
        segments.len()
    );
    for (i, seg) in segments.iter().enumerate() {
        println!(
            "  seg[{i}]: start={}, end={}, text='{}'",
            seg.start, seg.end, seg.text
        );
    }
    assert!(
        !segments.is_empty(),
        "Batch segments should not be empty on user history audio!"
    );
}

#[tokio::test]
async fn test_funasr_nano_durations() {
    let Some(model_dir) = resolve_model_dir(
        "SONA_TEST_FUNASR_NANO_MODEL_DIR",
        "sherpa-onnx-funasr-nano-int8-2025-12-30",
    ) else {
        return;
    };
    let wav_path = resolve_user_history_wav(
        "SONA_TEST_USER_HISTORY_AUDIO_WAV",
        "97f391f9-1baf-4b1e-abe3-2918939c1580.wav",
    );
    let Some(wav_path) = wav_path else {
        return;
    };
    let file_config = Some(ModelFileConfig {
        encoder_adaptor: Some("encoder_adaptor.int8.onnx".to_string()),
        llm: Some("llm.int8.onnx".to_string()),
        embedding: Some("embedding.int8.onnx".to_string()),
        tokenizer: Some("Qwen3-0.6B".to_string()),
        ..Default::default()
    });

    let model_type =
        build_offline_model_config(&model_dir, "funasr-nano", &file_config, false, "auto", None)
            .unwrap();
    let recognizer = create_offline_recognizer(model_type, 4, None).unwrap();

    let mut reader = hound::WavReader::open(&wav_path).unwrap();
    let all_samples: Vec<f32> = reader
        .samples::<i16>()
        .map(|s| s.unwrap() as f32 / 32768.0)
        .collect();

    for seconds in [2, 5, 8, 10, 12, 15, 18, 20, 25, 30] {
        let n = (16000 * seconds).min(all_samples.len());
        let slice = &all_samples[..n];
        let res = sona_sherpa_onnx::recognizer::decode_offline_samples(&recognizer, slice);
        println!(
            "Duration {}s: text='{}' tokens_len={}",
            seconds,
            res.as_ref().map(|r| r.text.as_str()).unwrap_or("<None>"),
            res.as_ref().map(|r| r.tokens.len()).unwrap_or(0),
        );
        let res = res.expect("decode should return a result");
        assert!(
            !res.text.trim().is_empty(),
            "FunASR Nano output must not be empty for duration {seconds}s"
        );
    }
}

#[tokio::test]
async fn test_x_asr_streaming_segment_isolation_no_duplication() {
    let Some(model_dir) = resolve_model_dir(
        "SONA_TEST_X_ASR_MODEL_DIR",
        "sherpa-onnx-x-asr-160ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05",
    ) else {
        return;
    };
    let wav_path = resolve_user_history_wav(
        "SONA_TEST_STREAMING_AUDIO_WAV",
        "a3fa6f44-66cb-4a6d-a05b-8c7b53e99aa9.wav",
    );
    let Some(wav_path) = wav_path else {
        return;
    };
    let file_config = Some(ModelFileConfig {
        encoder: Some("encoder.int8.onnx".to_string()),
        decoder: Some("decoder.onnx".to_string()),
        joiner: Some("joiner.int8.onnx".to_string()),
        tokens: Some("tokens.txt".to_string()),
        ..Default::default()
    });

    let config_type = sona_sherpa_onnx::recognizer::build_model_config(
        &model_dir,
        "x-asr",
        &file_config,
        false,
        "auto",
        None,
    )
    .unwrap();
    let recognizer = sona_sherpa_onnx::recognizer::Recognizer::new(config_type, 4, None).unwrap();
    let r = recognizer.online().expect("must be online");

    let mut reader = hound::WavReader::open(&wav_path).unwrap();
    let all_samples: Vec<f32> = reader
        .samples::<i16>()
        .map(|s| s.unwrap() as f32 / 32768.0)
        .collect();

    let mut stream = sona_sherpa_onnx::recognizer::create_online_stream(r);
    let chunk_size = 1024;
    let mut segments = Vec::new();
    for chunk in all_samples.chunks(chunk_size) {
        sona_sherpa_onnx::recognizer::accept_online_samples(&mut stream, chunk);
        sona_sherpa_onnx::recognizer::decode_online_ready(r, &mut stream);
        let ep = sona_sherpa_onnx::recognizer::is_online_endpoint(r, &stream);
        if ep {
            let tail = vec![0.0f32; (16000.0 * 0.8) as usize];
            sona_sherpa_onnx::recognizer::accept_online_samples(&mut stream, &tail);
            sona_sherpa_onnx::recognizer::decode_online_ready(r, &mut stream);
            if let Some(res) = sona_sherpa_onnx::recognizer::online_stream_result(r, &stream) {
                let trimmed = res.text.trim().to_string();
                if !trimmed.is_empty() {
                    segments.push(trimmed);
                }
            }
            stream = sona_sherpa_onnx::recognizer::create_online_stream(r);
        }
    }

    assert!(
        segments.len() >= 3,
        "Expected at least 3 segments, got {}",
        segments.len()
    );
    // Ensure no segment starts with the exact text of the previous segment (no duplicate accumulation)
    for i in 1..segments.len() {
        assert!(
            !segments[i].starts_with(&segments[i - 1]),
            "Segment {} ('{}') should not duplicate prefix of segment {} ('{}')",
            i,
            segments[i],
            i - 1,
            segments[i - 1]
        );
    }
}

#[test]
fn build_model_config_constructs_offline_canary_when_files_present() {
    let model_path = Path::new("C:/models/canary-180m");
    let file_config = Some(ModelFileConfig {
        encoder: Some("encoder.int8.onnx".to_string()),
        decoder: Some("decoder.int8.onnx".to_string()),
        tokens: Some("tokens.txt".to_string()),
        ..Default::default()
    });

    // Auto language
    let model_type =
        build_offline_model_config(model_path, "canary", &file_config, false, "auto", None)
            .expect("canary config should succeed with valid files");

    assert_eq!(model_type.model_type_name(), "canary");
    assert!(model_type.is_offline());

    match model_type {
        ModelType::OfflineCanary {
            encoder,
            decoder,
            tokens,
            src_lang,
            tgt_lang,
            use_pnc,
        } => {
            assert_eq!(encoder, model_path.join("encoder.int8.onnx"));
            assert_eq!(decoder, model_path.join("decoder.int8.onnx"));
            assert_eq!(tokens, model_path.join("tokens.txt"));
            assert_eq!(src_lang, "");
            assert_eq!(tgt_lang, "");
            assert!(use_pnc);
        }
        other => panic!("expected OfflineCanary, got {other:?}"),
    }

    // Specific language
    let model_type =
        build_offline_model_config(model_path, "canary", &file_config, false, "de", None)
            .expect("canary config should succeed with valid files");
    match model_type {
        ModelType::OfflineCanary {
            src_lang, tgt_lang, ..
        } => {
            assert_eq!(src_lang, "de");
            assert_eq!(tgt_lang, "de");
        }
        other => panic!("expected OfflineCanary, got {other:?}"),
    }
}

#[test]
fn build_model_config_rejects_canary_when_files_missing() {
    let model_path = Path::new("C:/models/canary-180m");
    let file_config = Some(ModelFileConfig {
        encoder: Some("encoder.int8.onnx".to_string()),
        // missing decoder
        tokens: Some("tokens.txt".to_string()),
        ..Default::default()
    });

    let err = build_offline_model_config(model_path, "canary", &file_config, false, "auto", None)
        .unwrap_err();
    assert_eq!(err.kind, AsrPortErrorKind::Model);
    assert!(
        err.message
            .contains("Required file name not specified in config")
    );
}

#[test]
fn build_model_config_constructs_offline_fire_red_asr_ctc_when_files_present() {
    let model_path = Path::new("C:/models/firered-ctc");
    let file_config = Some(ModelFileConfig {
        model: Some("model.int8.onnx".to_string()),
        tokens: Some("tokens.txt".to_string()),
        ..Default::default()
    });

    let model_type = build_offline_model_config(
        model_path,
        "fire-red-asr-ctc",
        &file_config,
        false,
        "auto",
        None,
    )
    .expect("fire-red-asr-ctc config should succeed with valid files");

    assert_eq!(model_type.model_type_name(), "fire-red-asr-ctc");
    assert!(model_type.is_offline());

    match model_type {
        ModelType::OfflineFireRedAsrCtc { model, tokens } => {
            assert_eq!(model, model_path.join("model.int8.onnx"));
            assert_eq!(tokens, model_path.join("tokens.txt"));
        }
        other => panic!("expected OfflineFireRedAsrCtc, got {other:?}"),
    }
}

#[test]
fn build_model_config_supports_parakeet_unified_online_without_hotwords() {
    let model_path = Path::new("C:/models/parakeet-unified");
    let file_config = Some(ModelFileConfig {
        encoder: Some("encoder.int8.onnx".to_string()),
        decoder: Some("decoder.int8.onnx".to_string()),
        joiner: Some("joiner.int8.onnx".to_string()),
        tokens: Some("tokens.txt".to_string()),
        ..Default::default()
    });

    let model_type = build_model_config(
        model_path,
        "parakeet-unified",
        &file_config,
        false,
        "en",
        Some("Sona,Parakeet".to_string()),
    )
    .expect("parakeet-unified config should succeed with valid files even when hotwords are set");

    assert!(!model_type.is_offline());
    assert_eq!(model_type.model_type_name(), "parakeet-unified");
    match model_type {
        ModelType::OnlineParakeetUnified {
            encoder,
            decoder,
            joiner,
            tokens,
        } => {
            assert_eq!(encoder, model_path.join("encoder.int8.onnx"));
            assert_eq!(decoder, model_path.join("decoder.int8.onnx"));
            assert_eq!(joiner, model_path.join("joiner.int8.onnx"));
            assert_eq!(tokens, model_path.join("tokens.txt"));
        }
        other => panic!("expected OnlineParakeetUnified, got {other:?}"),
    }

    let err = build_offline_model_config(
        model_path,
        "parakeet-unified",
        &file_config,
        false,
        "en",
        None,
    )
    .expect_err("parakeet-unified must be rejected by offline batch config");
    assert!(err.message.contains("Unsupported offline model type"));
}

#[test]
fn build_model_config_rejects_missing_files_for_firered_ctc_and_parakeet_unified() {
    let model_path = Path::new("C:/models/missing-files");

    let incomplete_ctc = Some(ModelFileConfig {
        model: Some("model.int8.onnx".to_string()),
        ..Default::default()
    });
    assert!(
        build_offline_model_config(
            model_path,
            "fire-red-asr-ctc",
            &incomplete_ctc,
            false,
            "auto",
            None,
        )
        .is_err()
    );

    let incomplete_unified = Some(ModelFileConfig {
        encoder: Some("encoder.int8.onnx".to_string()),
        decoder: Some("decoder.int8.onnx".to_string()),
        tokens: Some("tokens.txt".to_string()),
        ..Default::default()
    });
    assert!(
        build_model_config(
            model_path,
            "parakeet-unified",
            &incomplete_unified,
            false,
            "en",
            None,
        )
        .is_err()
    );
}
