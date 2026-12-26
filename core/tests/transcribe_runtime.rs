use std::fs;
use std::path::PathBuf;

use sona_core::export::ExportFormat;
use sona_core::models::preset_models::PresetModel;
use sona_core::models::preset_models::{DEFAULT_PUNCTUATION_MODEL_ID, DEFAULT_VAD_MODEL_ID};
use sona_core::runtime::config::{TranscribeConfigSection, TranscribeLiveConfigSection};
use sona_core::runtime::error::RuntimeValidationError;
use sona_core::transcription::runtime::{
    BatchTranscribeOptions, DEFAULT_BATCH_JOBS, DEFAULT_LANGUAGE, DEFAULT_THREADS,
    DEFAULT_VAD_BUFFER_SIZE, LiveTranscribeOptions, OutputTarget, plan_batch_output_files,
    resolve_batch_jobs, resolve_batch_transcribe_plan_with_install_checker, resolve_export_format,
    resolve_live_transcribe_plan_with_install_checker, resolve_output_target,
    should_run_path_batch,
};
use tempfile::tempdir;

#[test]
fn parse_transcribe_config_file_reads_shared_and_section_values() {
    let config = sona_core::runtime::config::parse_transcribe_config_file(
        r#"
models_dir = "/shared/models"
gpu_acceleration = "cuda"
model_id = "legacy-model"

[transcribe]
language = "ja"
"#,
        "sona-cli.toml",
    )
    .unwrap();

    assert_eq!(config.models_dir, Some(PathBuf::from("/shared/models")));
    assert_eq!(config.gpu_acceleration.as_deref(), Some("cuda"));
    assert_eq!(config.model_id.as_deref(), Some("legacy-model"));
    assert_eq!(config.language.as_deref(), Some("ja"));
}

#[test]
fn export_format_and_output_target_follow_cli_defaults() {
    assert_eq!(
        resolve_export_format(None, None).unwrap(),
        ExportFormat::Json
    );
    assert_eq!(
        resolve_export_format(None, Some(PathBuf::from("out.srt").as_path())).unwrap(),
        ExportFormat::Srt
    );
    assert_eq!(
        resolve_export_format(Some("json"), Some(PathBuf::from("out.txt").as_path())).unwrap(),
        ExportFormat::Json
    );

    assert_eq!(resolve_output_target(None), OutputTarget::Stdout);
    assert_eq!(
        resolve_output_target(Some(PathBuf::from("out.json"))),
        OutputTarget::File(PathBuf::from("out.json"))
    );
}

#[test]
fn invalid_export_format_preserves_validation_context() {
    let error = resolve_export_format(Some("docx"), None).unwrap_err();

    assert_eq!(error.subject, "export_format");
    assert_eq!(error.message, "Unsupported export format: docx");
}

#[test]
fn batch_jobs_default_to_one_and_reject_zero() {
    assert_eq!(resolve_batch_jobs(None).unwrap(), DEFAULT_BATCH_JOBS);
    assert_eq!(resolve_batch_jobs(Some(2)).unwrap(), 2);
    assert_eq!(
        resolve_batch_jobs(Some(0)).unwrap_err(),
        RuntimeValidationError::new("batch_jobs", "--jobs must be greater than 0.")
    );
}

#[test]
fn should_run_path_batch_detects_multiple_inputs_and_globs() {
    assert!(!should_run_path_batch(&[PathBuf::from("sample.wav")]));
    assert!(should_run_path_batch(&[
        PathBuf::from("sample.wav"),
        PathBuf::from("second.wav")
    ]));
    assert!(should_run_path_batch(&[PathBuf::from("*.wav")]));
}

#[test]
fn batch_output_plans_preserve_relative_paths_when_recursive() {
    let dir = tempdir().unwrap();
    let input_dir = dir.path().join("input");
    let output_dir = dir.path().join("output");
    fs::create_dir_all(input_dir.join("nested")).unwrap();
    let meeting = input_dir.join("meeting.wav");
    let call = input_dir.join("nested").join("call.mp3");
    fs::write(&meeting, "").unwrap();
    fs::write(&call, "").unwrap();

    let plans = plan_batch_output_files(
        &[meeting, call],
        &input_dir,
        &output_dir,
        ExportFormat::Srt,
        true,
        false,
    )
    .unwrap();

    let outputs = plans
        .iter()
        .map(|plan| {
            plan.output_path
                .strip_prefix(&output_dir)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect::<Vec<_>>();

    assert_eq!(outputs, vec!["meeting.srt", "nested/call.srt"]);
}

#[test]
fn batch_output_plans_reject_duplicate_outputs_without_recursive_structure() {
    let dir = tempdir().unwrap();
    let input_dir = dir.path().join("input");
    let output_dir = dir.path().join("output");
    fs::create_dir_all(&input_dir).unwrap();
    let wav = input_dir.join("demo.wav");
    let mp4 = input_dir.join("demo.mp4");
    fs::write(&wav, "").unwrap();
    fs::write(&mp4, "").unwrap();

    let error = plan_batch_output_files(
        &[wav, mp4],
        &input_dir,
        &output_dir,
        ExportFormat::Json,
        false,
        false,
    )
    .unwrap_err();

    assert_eq!(error.subject, "batch_output");
    assert!(error.message.contains("would overwrite"));
    assert!(error.message.contains("demo.json"));
}

fn temp_transcribe_options() -> BatchTranscribeOptions {
    BatchTranscribeOptions {
        input: PathBuf::from("sample.wav"),
        output: None,
        format: None,
        language: None,
        model_id: None,
        models_dir: None,
        default_models_dir: None,
        vad_model_id: None,
        punctuation_model_id: None,
        threads: None,
        enable_itn: None,
        hotwords: None,
        gpu_acceleration: None,
        vad_buffer: None,
        save_wav: None,
        quiet: false,
        force: false,
        ffmpeg_path: None,
    }
}

fn test_model_exists(model: &PresetModel, models_dir: &std::path::Path) -> bool {
    model.resolve_install_path(models_dir).exists()
}

fn installed_whisper_fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempdir().unwrap();
    let input_path = dir.path().join("sample.wav");
    let models_dir = dir.path().join("models");
    fs::write(&input_path, "").unwrap();
    fs::create_dir_all(models_dir.join("sherpa-onnx-whisper-turbo")).unwrap();
    fs::write(models_dir.join("silero_vad.onnx"), "").unwrap();
    fs::create_dir_all(models_dir.join(DEFAULT_VAD_MODEL_ID)).unwrap();
    (dir, input_path, models_dir)
}

fn installed_funasr_fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempdir().unwrap();
    let input_path = dir.path().join("sample.wav");
    let models_dir = dir.path().join("models");
    fs::write(&input_path, "").unwrap();
    fs::create_dir_all(models_dir.join("sherpa-onnx-funasr-nano-int8-2025-12-30")).unwrap();
    fs::create_dir_all(models_dir.join(DEFAULT_VAD_MODEL_ID)).unwrap();
    fs::create_dir_all(models_dir.join(DEFAULT_PUNCTUATION_MODEL_ID)).unwrap();
    (dir, input_path, models_dir)
}

fn installed_firered_fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempdir().unwrap();
    let input_path = dir.path().join("sample.wav");
    let models_dir = dir.path().join("models");
    fs::write(&input_path, "").unwrap();
    fs::create_dir_all(models_dir.join("sherpa-onnx-fire-red-asr2-zh_en-int8-2026-02-26")).unwrap();
    fs::create_dir_all(models_dir.join(DEFAULT_VAD_MODEL_ID)).unwrap();
    fs::create_dir_all(models_dir.join(DEFAULT_PUNCTUATION_MODEL_ID)).unwrap();
    (dir, input_path, models_dir)
}

fn installed_llama_qwen_fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempdir().unwrap();
    let input_path = dir.path().join("sample.wav");
    let models_dir = dir.path().join("models");
    fs::write(&input_path, "").unwrap();
    fs::create_dir_all(models_dir.join("qwen3-asr-0.6b-q8-gguf")).unwrap();
    fs::create_dir_all(models_dir.join(DEFAULT_VAD_MODEL_ID)).unwrap();
    (dir, input_path, models_dir)
}

fn installed_omnilingual_fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempdir().unwrap();
    let input_path = dir.path().join("sample.wav");
    let models_dir = dir.path().join("models");
    fs::write(&input_path, "").unwrap();
    fs::create_dir_all(
        models_dir.join("sherpa-onnx-omnilingual-asr-1600-languages-1B-ctc-v2-int8-2026-02-05"),
    )
    .unwrap();
    fs::create_dir_all(models_dir.join(DEFAULT_VAD_MODEL_ID)).unwrap();
    fs::create_dir_all(models_dir.join(DEFAULT_PUNCTUATION_MODEL_ID)).unwrap();
    (dir, input_path, models_dir)
}

fn temp_live_options() -> LiveTranscribeOptions {
    LiveTranscribeOptions {
        output: None,
        format: None,
        model_id: None,
        models_dir: None,
        default_models_dir: None,
        vad_model_id: None,
        punctuation_model_id: None,
        threads: None,
        enable_itn: None,
        language: None,
        hotwords: None,
        gpu_acceleration: None,
        vad_buffer: None,
        force: false,
        enable_partial_decoding: None,
    }
}

#[test]
fn resolve_live_transcribe_plan_passes_enable_partial_decoding() {
    let (_dir, models_dir) = installed_streaming_paraformer_fixture();
    let mut options = temp_live_options();
    options.model_id =
        Some("sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en".to_string());
    options.models_dir = Some(models_dir);
    options.enable_partial_decoding = Some(false);

    let plan = resolve_live_transcribe_plan_with_install_checker(options, None, test_model_exists)
        .unwrap();

    assert_eq!(plan.enable_partial_decoding, Some(false));
    let req = plan.to_local_streaming_request("test");
    assert_eq!(req.enable_partial_decoding, Some(false));
}

fn installed_streaming_paraformer_fixture() -> (tempfile::TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    let models_dir = dir.path().join("models");
    fs::create_dir_all(
        models_dir.join("sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en"),
    )
    .unwrap();
    fs::create_dir_all(models_dir.join(DEFAULT_PUNCTUATION_MODEL_ID)).unwrap();
    (dir, models_dir)
}

#[test]
fn live_plan_resolves_streaming_model_companions_and_config_precedence() {
    let (_dir, models_dir) = installed_streaming_paraformer_fixture();
    let mut cli = temp_live_options();
    cli.output = Some(PathBuf::from("live.srt"));
    cli.model_id = Some("sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en".to_string());
    cli.models_dir = Some(models_dir.clone());
    cli.threads = Some(8);

    let plan = resolve_live_transcribe_plan_with_install_checker(
        cli,
        Some(TranscribeLiveConfigSection {
            threads: Some(2),
            hotwords: Some("Sona".to_string()),
            ..Default::default()
        }),
        test_model_exists,
    )
    .unwrap();

    assert_eq!(
        plan.model_id,
        "sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en"
    );
    assert_eq!(plan.num_threads, 8);
    assert_eq!(plan.hotwords.as_deref(), Some("Sona"));
    assert_eq!(plan.export_format, Some(ExportFormat::Srt));
    assert_eq!(plan.output_path, Some(PathBuf::from("live.srt")));
    assert!(
        plan.punctuation_model
            .as_deref()
            .unwrap()
            .contains(DEFAULT_PUNCTUATION_MODEL_ID)
    );
    let request = plan.to_local_streaming_request("cli-live-session");
    assert_eq!(request.instance_id, "cli-live-session");
    assert_eq!(request.model_path, plan.model_path);
    assert_eq!(request.num_threads, 8);
    assert_eq!(request.hotwords.as_deref(), Some("Sona"));
}

#[test]
fn live_plan_resolves_llama_qwen3_streaming_model() {
    let (_dir, _input_path, models_dir) = installed_llama_qwen_fixture();
    let mut cli = temp_live_options();
    cli.model_id = Some("qwen3-asr-0.6b-q8-gguf".to_string());
    cli.models_dir = Some(models_dir);

    let plan =
        resolve_live_transcribe_plan_with_install_checker(cli, None, test_model_exists).unwrap();

    assert_eq!(plan.model_id, "qwen3-asr-0.6b-q8-gguf");
    assert!(plan.vad_model.is_some());
    let request = plan.to_local_streaming_request("cli-llama-qwen-live");
    assert_eq!(request.instance_id, "cli-llama-qwen-live");
    assert_eq!(request.model_type, "qwen3-asr");
    assert_eq!(request.initial_refresh_rate_ms, Some(400));
}

#[test]
fn live_plan_resolves_firered_streaming_model() {
    let (_dir, _input_path, models_dir) = installed_firered_fixture();
    let mut cli = temp_live_options();
    cli.model_id = Some("sherpa-onnx-fire-red-asr2-zh_en-int8-2026-02-26".to_string());
    cli.models_dir = Some(models_dir.clone());

    let plan =
        resolve_live_transcribe_plan_with_install_checker(cli, None, test_model_exists).unwrap();

    assert_eq!(
        plan.model_id,
        "sherpa-onnx-fire-red-asr2-zh_en-int8-2026-02-26"
    );
    assert!(plan.vad_model.is_some());
    assert!(plan.punctuation_model.is_some());
    let request = plan.to_local_streaming_request("cli-firered-live");
    assert_eq!(request.instance_id, "cli-firered-live");
    assert_eq!(request.model_type, "fire-red-asr");
    assert_eq!(request.initial_refresh_rate_ms, Some(600));
}

#[test]
fn live_plan_resolves_omnilingual_streaming_model() {
    let (_dir, _input_path, models_dir) = installed_omnilingual_fixture();
    let mut cli = temp_live_options();
    cli.model_id =
        Some("sherpa-onnx-omnilingual-asr-1600-languages-1B-ctc-v2-int8-2026-02-05".to_string());
    cli.models_dir = Some(models_dir.clone());

    let plan =
        resolve_live_transcribe_plan_with_install_checker(cli, None, test_model_exists).unwrap();

    assert_eq!(
        plan.model_id,
        "sherpa-onnx-omnilingual-asr-1600-languages-1B-ctc-v2-int8-2026-02-05"
    );
    assert!(plan.vad_model.is_some());
    assert!(plan.punctuation_model.is_some());
    let request = plan.to_local_streaming_request("cli-omnilingual-live");
    assert_eq!(request.instance_id, "cli-omnilingual-live");
    assert_eq!(request.model_type, "omnilingual");
    assert_eq!(request.initial_refresh_rate_ms, Some(500));
}

#[test]
fn live_plan_resolves_funasr_nano_streaming_model() {
    let (_dir, _input_path, models_dir) = installed_funasr_fixture();
    let mut cli = temp_live_options();
    cli.model_id = Some("sherpa-onnx-funasr-nano-int8-2025-12-30".to_string());
    cli.models_dir = Some(models_dir.clone());

    let plan =
        resolve_live_transcribe_plan_with_install_checker(cli, None, test_model_exists).unwrap();

    assert_eq!(plan.model_id, "sherpa-onnx-funasr-nano-int8-2025-12-30");
    assert!(plan.vad_model.is_some());
    assert!(plan.punctuation_model.is_some());
    let request = plan.to_local_streaming_request("cli-funasr-live");
    assert_eq!(request.instance_id, "cli-funasr-live");
    assert_eq!(request.model_type, "funasr-nano");
    assert_eq!(request.initial_refresh_rate_ms, Some(500));
}

#[test]
fn live_plan_resolves_whisper_turbo_streaming_model() {
    let (_dir, _input_path, models_dir) = installed_whisper_fixture();
    let mut cli = temp_live_options();
    cli.model_id = Some("sherpa-onnx-whisper-turbo".to_string());
    cli.models_dir = Some(models_dir.clone());

    let plan =
        resolve_live_transcribe_plan_with_install_checker(cli, None, test_model_exists).unwrap();

    assert_eq!(plan.model_id, "sherpa-onnx-whisper-turbo");
    assert!(plan.vad_model.is_some());
    let request = plan.to_local_streaming_request("cli-whisper-live");
    assert_eq!(request.instance_id, "cli-whisper-live");
    assert_eq!(request.model_type, "whisper");
    assert_eq!(request.initial_refresh_rate_ms, Some(400));
}

#[test]
fn live_plan_rejects_format_without_output_path() {
    let mut cli = temp_live_options();
    cli.format = Some("srt".to_string());

    let error = resolve_live_transcribe_plan_with_install_checker(cli, None, test_model_exists)
        .unwrap_err();

    assert_eq!(
        error,
        RuntimeValidationError::new(
            "live_transcribe",
            "--format requires --output for live transcription.",
        )
    );
}

#[test]
fn batch_plan_cli_values_override_config_file_values() {
    let (_dir, input_path, models_dir) = installed_whisper_fixture();

    let mut cli = temp_transcribe_options();
    cli.input = input_path;
    cli.model_id = Some("sherpa-onnx-whisper-turbo".to_string());
    cli.models_dir = Some(models_dir.clone());
    cli.vad_model_id = Some("silero-vad".to_string());
    cli.threads = Some(8);
    cli.enable_itn = Some(true);
    cli.hotwords = Some("cli-term".to_string());

    let resolved = resolve_batch_transcribe_plan_with_install_checker(
        cli,
        Some(TranscribeConfigSection {
            threads: Some(2),
            enable_itn: Some(false),
            hotwords: Some("config-term".to_string()),
            model_id: Some("ignored".to_string()),
            ..Default::default()
        }),
        test_model_exists,
    )
    .unwrap();

    assert_eq!(resolved.num_threads, 8);
    assert!(resolved.enable_itn);
    assert_eq!(resolved.hotwords.as_deref(), Some("cli-term"));
    assert_eq!(
        resolved.model_path,
        models_dir
            .join("sherpa-onnx-whisper-turbo")
            .to_string_lossy()
            .to_string()
    );
}

#[test]
fn batch_plan_defaults_gpu_language_threads_and_vad_buffer() {
    let (_dir, input_path, models_dir) = installed_whisper_fixture();

    let mut cli = temp_transcribe_options();
    cli.input = input_path;
    cli.model_id = Some("sherpa-onnx-whisper-turbo".to_string());
    cli.models_dir = Some(models_dir);
    cli.vad_model_id = Some("silero-vad".to_string());

    let resolved =
        resolve_batch_transcribe_plan_with_install_checker(cli, None, test_model_exists).unwrap();

    assert_eq!(resolved.gpu_acceleration.as_deref(), Some("auto"));
    assert_eq!(resolved.language, DEFAULT_LANGUAGE);
    assert_eq!(resolved.num_threads, DEFAULT_THREADS);
    assert_eq!(resolved.vad_buffer, DEFAULT_VAD_BUFFER_SIZE);
}

#[test]
fn batch_plan_defaults_required_companions_when_omitted() {
    let (_dir, input_path, models_dir) = installed_funasr_fixture();

    let mut cli = temp_transcribe_options();
    cli.input = input_path;
    cli.model_id = Some("sherpa-onnx-funasr-nano-int8-2025-12-30".to_string());
    cli.models_dir = Some(models_dir.clone());

    let resolved =
        resolve_batch_transcribe_plan_with_install_checker(cli, None, test_model_exists).unwrap();

    assert_eq!(
        resolved.vad_model.as_deref(),
        Some(
            models_dir
                .join(DEFAULT_VAD_MODEL_ID)
                .to_string_lossy()
                .as_ref()
        )
    );
    assert_eq!(
        resolved.punctuation_model.as_deref(),
        Some(
            models_dir
                .join(DEFAULT_PUNCTUATION_MODEL_ID)
                .to_string_lossy()
                .as_ref()
        )
    );
}

#[test]
fn batch_plan_config_can_override_required_companion_default() {
    let (_dir, input_path, models_dir) = installed_whisper_fixture();

    let mut cli = temp_transcribe_options();
    cli.input = input_path;
    cli.model_id = Some("sherpa-onnx-whisper-turbo".to_string());
    cli.models_dir = Some(models_dir);

    let error = resolve_batch_transcribe_plan_with_install_checker(
        cli,
        Some(TranscribeConfigSection {
            vad_model_id: Some("custom-vad".to_string()),
            ..Default::default()
        }),
        test_model_exists,
    )
    .unwrap_err();

    assert_eq!(error.subject, "batch_transcribe");
    assert!(
        error
            .message
            .contains("Unknown companion model id: custom-vad")
    );
    assert!(!error.message.contains(DEFAULT_VAD_MODEL_ID));
}

#[test]
fn batch_plan_config_gpu_and_hotwords_are_used_when_cli_omits_them() {
    let (_dir, input_path, models_dir) = installed_whisper_fixture();

    let mut cli = temp_transcribe_options();
    cli.input = input_path;
    cli.model_id = Some("sherpa-onnx-whisper-turbo".to_string());
    cli.models_dir = Some(models_dir);
    cli.vad_model_id = Some("silero-vad".to_string());

    let resolved = resolve_batch_transcribe_plan_with_install_checker(
        cli,
        Some(TranscribeConfigSection {
            gpu_acceleration: Some("cpu".to_string()),
            hotwords: Some("config-hotword".to_string()),
            ..Default::default()
        }),
        test_model_exists,
    )
    .unwrap();

    assert_eq!(resolved.gpu_acceleration.as_deref(), Some("cpu"));
    assert_eq!(resolved.hotwords.as_deref(), Some("config-hotword"));
}

#[test]
fn batch_plan_falls_back_to_installed_legacy_companions_when_omitted() {
    let dir = tempfile::tempdir().unwrap();
    let input_path = dir.path().join("sample.wav");
    let models_dir = dir.path().join("models");
    fs::write(&input_path, "").unwrap();
    fs::create_dir_all(models_dir.join("sherpa-onnx-funasr-nano-int8-2025-12-30")).unwrap();
    fs::write(models_dir.join("silero_vad_v5.onnx"), "").unwrap();
    let legacy_punct_id = "sherpa-onnx-punct-ct-transformer-zh-en-vocab272727-2024-04-12";
    fs::create_dir_all(models_dir.join(legacy_punct_id)).unwrap();

    let mut cli = temp_transcribe_options();
    cli.input = input_path;
    cli.model_id = Some("sherpa-onnx-funasr-nano-int8-2025-12-30".to_string());
    cli.models_dir = Some(models_dir.clone());

    let resolved =
        resolve_batch_transcribe_plan_with_install_checker(cli, None, test_model_exists).unwrap();
    assert_eq!(
        resolved.vad_model.as_deref(),
        Some(
            models_dir
                .join("silero_vad_v5.onnx")
                .to_string_lossy()
                .as_ref()
        )
    );
    assert_eq!(
        resolved.punctuation_model.as_deref(),
        Some(models_dir.join(legacy_punct_id).to_string_lossy().as_ref())
    );
}

#[test]
fn batch_plan_does_not_fall_back_to_english_only_online_punctuation() {
    let dir = tempfile::tempdir().unwrap();
    let input_path = dir.path().join("sample.wav");
    let models_dir = dir.path().join("models");
    fs::write(&input_path, "").unwrap();
    fs::create_dir_all(models_dir.join("sherpa-onnx-funasr-nano-int8-2025-12-30")).unwrap();
    fs::write(models_dir.join("silero_vad_v5.onnx"), "").unwrap();
    fs::create_dir_all(models_dir.join("sherpa-onnx-online-punct-en-2024-08-06")).unwrap();

    let mut cli = temp_transcribe_options();
    cli.input = input_path;
    cli.model_id = Some("sherpa-onnx-funasr-nano-int8-2025-12-30".to_string());
    cli.models_dir = Some(models_dir);

    let err = resolve_batch_transcribe_plan_with_install_checker(cli, None, test_model_exists)
        .unwrap_err();
    assert!(err.message.contains(DEFAULT_PUNCTUATION_MODEL_ID));
}

#[test]
fn batch_plan_config_ffmpeg_path_used_when_cli_omits_it() {
    let (_dir, input_path, models_dir) = installed_whisper_fixture();

    let mut cli = temp_transcribe_options();
    cli.input = input_path;
    cli.model_id = Some("sherpa-onnx-whisper-turbo".to_string());
    cli.models_dir = Some(models_dir);
    cli.vad_model_id = Some("silero-vad".to_string());

    let resolved = resolve_batch_transcribe_plan_with_install_checker(
        cli,
        Some(TranscribeConfigSection {
            ffmpeg_path: Some("/custom/bin/ffmpeg".to_string()),
            ..Default::default()
        }),
        test_model_exists,
    )
    .unwrap();

    assert_eq!(resolved.ffmpeg_path.as_deref(), Some("/custom/bin/ffmpeg"));
}

#[test]
fn batch_plan_cli_ffmpeg_path_overrides_config_file() {
    let (_dir, input_path, models_dir) = installed_whisper_fixture();

    let mut cli = temp_transcribe_options();
    cli.input = input_path;
    cli.model_id = Some("sherpa-onnx-whisper-turbo".to_string());
    cli.models_dir = Some(models_dir);
    cli.vad_model_id = Some("silero-vad".to_string());
    cli.ffmpeg_path = Some("/cli/bin/ffmpeg".to_string());

    let resolved = resolve_batch_transcribe_plan_with_install_checker(
        cli,
        Some(TranscribeConfigSection {
            ffmpeg_path: Some("/config/bin/ffmpeg".to_string()),
            ..Default::default()
        }),
        test_model_exists,
    )
    .unwrap();

    assert_eq!(resolved.ffmpeg_path.as_deref(), Some("/cli/bin/ffmpeg"));
}

#[test]
fn batch_plan_cli_gpu_overrides_config_file() {
    let (_dir, input_path, models_dir) = installed_whisper_fixture();

    let mut cli = temp_transcribe_options();
    cli.input = input_path;
    cli.model_id = Some("sherpa-onnx-whisper-turbo".to_string());
    cli.models_dir = Some(models_dir);
    cli.vad_model_id = Some("silero-vad".to_string());
    cli.gpu_acceleration = Some("cuda".to_string());

    let resolved = resolve_batch_transcribe_plan_with_install_checker(
        cli,
        Some(TranscribeConfigSection {
            gpu_acceleration: Some("cpu".to_string()),
            ..Default::default()
        }),
        test_model_exists,
    )
    .unwrap();

    assert_eq!(resolved.gpu_acceleration.as_deref(), Some("cuda"));
}

#[test]
fn batch_plan_invalid_gpu_fails_before_model_resolution() {
    let mut cli = temp_transcribe_options();
    cli.model_id = Some("not-a-real-model".to_string());
    cli.gpu_acceleration = Some("invalid_accel".to_string());

    let error = resolve_batch_transcribe_plan_with_install_checker(cli, None, test_model_exists)
        .unwrap_err();

    assert_eq!(error.subject, "gpu_acceleration");
    assert!(error.message.contains("gpu_acceleration"));
    assert!(error.message.contains("auto, cpu, vulkan, metal, cuda"));
    assert!(!error.message.contains("Unknown model id"));
}

#[test]
fn batch_plan_infers_export_format_from_output_path() {
    let (_dir, input_path, models_dir) = installed_whisper_fixture();

    let mut cli = temp_transcribe_options();
    cli.input = input_path;
    cli.output = Some(PathBuf::from("out.srt"));
    cli.model_id = Some("sherpa-onnx-whisper-turbo".to_string());
    cli.models_dir = Some(models_dir);
    cli.vad_model_id = Some("silero-vad".to_string());

    let resolved =
        resolve_batch_transcribe_plan_with_install_checker(cli, None, test_model_exists).unwrap();
    assert_eq!(resolved.export_format, ExportFormat::Srt);
}

#[test]
fn batch_plan_format_flag_overrides_output_extension() {
    let (_dir, input_path, models_dir) = installed_whisper_fixture();

    let mut cli = temp_transcribe_options();
    cli.input = input_path;
    cli.output = Some(PathBuf::from("out.txt"));
    cli.format = Some("json".to_string());
    cli.model_id = Some("sherpa-onnx-whisper-turbo".to_string());
    cli.models_dir = Some(models_dir);
    cli.vad_model_id = Some("silero-vad".to_string());

    let resolved =
        resolve_batch_transcribe_plan_with_install_checker(cli, None, test_model_exists).unwrap();
    assert_eq!(resolved.export_format, ExportFormat::Json);
}

#[test]
fn batch_plan_defaults_required_punctuation_constant_when_needed() {
    let (_dir, input_path, models_dir) = installed_funasr_fixture();

    let mut cli = temp_transcribe_options();
    cli.input = input_path;
    cli.model_id = Some("sherpa-onnx-funasr-nano-int8-2025-12-30".to_string());
    cli.models_dir = Some(models_dir);

    let resolved =
        resolve_batch_transcribe_plan_with_install_checker(cli, None, test_model_exists).unwrap();
    assert!(
        resolved
            .punctuation_model
            .as_deref()
            .unwrap()
            .contains(DEFAULT_PUNCTUATION_MODEL_ID)
    );
}

#[test]
fn live_transcribe_plan_to_streaming_spec_preserves_configuration() {
    let (_dir, models_dir) = installed_streaming_paraformer_fixture();
    let mut options = temp_live_options();
    options.model_id =
        Some("sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en".to_string());
    options.models_dir = Some(models_dir);
    options.language = Some("zh".to_string());
    options.enable_itn = Some(true);
    options.hotwords = Some("测试热词".to_string());

    let plan = resolve_live_transcribe_plan_with_install_checker(options, None, test_model_exists)
        .expect("plan should resolve");
    let spec = plan
        .to_streaming_spec()
        .expect("should produce valid streaming spec");

    assert_eq!(spec.engine(), sona_core::ports::asr::AsrEngine::Local);
    let request = spec.engine_request();
    assert_eq!(request.mode, sona_core::ports::asr::AsrMode::Streaming);
    assert_eq!(request.language, "zh");
    assert!(request.enable_itn);
    assert_eq!(request.hotwords.as_deref(), Some("测试热词"));

    match request.engine_config {
        sona_core::ports::asr::AsrEngineConfig::Local {
            local_engine,
            model_id,
            model_path,
            num_threads,
            punctuation_model,
            vad_model,
            vad_buffer,
            ..
        } => {
            assert_eq!(local_engine, plan.engine);
            assert_eq!(model_id.as_deref(), Some(plan.model_id.as_str()));
            assert_eq!(model_path, plan.model_path);
            assert_eq!(num_threads, plan.num_threads);
            assert_eq!(punctuation_model, plan.punctuation_model);
            assert_eq!(vad_model, plan.vad_model);
            assert_eq!(vad_buffer, plan.vad_buffer);
        }
        sona_core::ports::asr::AsrEngineConfig::Online { .. } => {
            panic!("expected local engine config");
        }
    }
}
