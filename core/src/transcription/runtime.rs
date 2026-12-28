use crate::export::ExportFormat;
use crate::models::paths::ModelsDirStatus;
use crate::models::preset_models::{
    COMPATIBLE_PUNCTUATION_MODEL_IDS, COMPATIBLE_VAD_MODEL_IDS, DEFAULT_PUNCTUATION_MODEL_ID,
    DEFAULT_VAD_MODEL_ID, PresetModel, find_preset_model,
};
use crate::runtime::config::{TranscribeConfigSection, TranscribeLiveConfigSection};
use crate::runtime::error::RuntimeValidationError;
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

pub const DEFAULT_BATCH_JOBS: usize = 1;
pub const DEFAULT_THREADS: i32 = 4;
pub const DEFAULT_LANGUAGE: &str = "auto";
pub const DEFAULT_VAD_BUFFER_SIZE: f32 = 5.0;
const SUPPORTED_BATCH_MEDIA_EXTENSIONS: &[&str] = &[
    "wav", "mp3", "m4a", "aiff", "flac", "ogg", "wma", "aac", "opus", "amr", "mp4", "webm", "mov",
    "mkv", "avi", "wmv", "flv", "3gp",
];
const GLOB_PATTERN_CHARS: &[char] = &['*', '?', '['];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputTarget {
    Stdout,
    File(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchOutputPlan {
    pub input_path: PathBuf,
    pub output_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchInputSource {
    pub inputs: Vec<PathBuf>,
    pub base_dir: PathBuf,
    pub preserve_relative_paths: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BatchTranscribeOptions {
    pub input: PathBuf,
    pub output: Option<PathBuf>,
    pub format: Option<String>,
    pub language: Option<String>,
    pub model_id: Option<String>,
    pub models_dir: Option<PathBuf>,
    pub default_models_dir: Option<PathBuf>,
    pub vad_model_id: Option<String>,
    pub punctuation_model_id: Option<String>,
    pub threads: Option<i32>,
    pub enable_itn: Option<bool>,
    pub hotwords: Option<String>,
    pub gpu_acceleration: Option<String>,
    pub vad_buffer: Option<f32>,
    pub save_wav: Option<PathBuf>,
    pub quiet: bool,
    pub force: bool,
    pub ffmpeg_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BatchTranscribePlan {
    pub input_path: PathBuf,
    pub save_to_path: Option<PathBuf>,
    pub engine: crate::ports::asr::LocalAsrEngine,
    pub model_path: String,
    pub num_threads: i32,
    pub enable_itn: bool,
    pub language: String,
    pub punctuation_model: Option<String>,
    pub alignment_model: Option<String>,
    pub vad_model: Option<String>,
    pub vad_buffer: f32,
    pub batch_segmentation_mode: crate::ports::asr::BatchSegmentationMode,
    pub model_type: String,
    pub file_config: Option<crate::models::config::ModelFileConfig>,
    pub hotwords: Option<String>,
    pub speaker_processing: Option<crate::transcription::speaker::SpeakerProcessingConfig>,
    pub gpu_acceleration: Option<String>,
    pub export_format: ExportFormat,
    pub output_target: OutputTarget,
    pub quiet: bool,
    pub ffmpeg_enabled: bool,
    pub ffmpeg_path: Option<String>,
    pub stream_input_options: Option<crate::ports::asr::StreamInputOptions>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiveTranscribeOptions {
    pub output: Option<PathBuf>,
    pub format: Option<String>,
    pub model_id: Option<String>,
    pub models_dir: Option<PathBuf>,
    pub default_models_dir: Option<PathBuf>,
    pub vad_model_id: Option<String>,
    pub punctuation_model_id: Option<String>,
    pub threads: Option<i32>,
    pub enable_itn: Option<bool>,
    pub language: Option<String>,
    pub hotwords: Option<String>,
    pub gpu_acceleration: Option<String>,
    pub vad_buffer: Option<f32>,
    pub force: bool,
    pub enable_partial_decoding: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiveTranscribePlan {
    pub engine: crate::ports::asr::LocalAsrEngine,
    pub model_id: String,
    pub model_path: String,
    pub num_threads: i32,
    pub enable_itn: bool,
    pub language: String,
    pub punctuation_model: Option<String>,
    pub alignment_model: Option<String>,
    pub vad_model: Option<String>,
    pub vad_buffer: f32,
    pub model_type: String,
    pub file_config: Option<crate::models::config::ModelFileConfig>,
    pub hotwords: Option<String>,
    pub speaker_processing: Option<crate::transcription::speaker::SpeakerProcessingConfig>,
    pub gpu_acceleration: Option<String>,
    pub export_format: Option<ExportFormat>,
    pub output_path: Option<PathBuf>,
    pub enable_partial_decoding: Option<bool>,
}

impl LiveTranscribePlan {
    pub fn to_local_streaming_request(
        &self,
        instance_id: impl Into<String>,
    ) -> crate::ports::asr::LocalSherpaStreamingRequest {
        crate::ports::asr::LocalSherpaStreamingRequest {
            instance_id: instance_id.into(),
            model_path: self.model_path.clone(),
            num_threads: self.num_threads,
            enable_itn: self.enable_itn,
            language: self.language.clone(),
            punctuation_model: self.punctuation_model.clone(),
            alignment_model: self.alignment_model.clone(),
            vad_model: self.vad_model.clone(),
            vad_buffer: self.vad_buffer,
            model_type: self.model_type.clone(),
            file_config: self.file_config.clone(),
            hotwords: self.hotwords.clone(),
            speaker_processing: self.speaker_processing.clone(),
            normalization_options: Default::default(),
            postprocess_options: Default::default(),
            gpu_acceleration: self.gpu_acceleration.clone(),
            initial_refresh_rate_ms: crate::models::preset_models::find_preset_model(
                &self.model_id,
            )
            .and_then(|m| m.resolved_rules().initial_refresh_rate_ms),
            enable_partial_decoding: self.enable_partial_decoding,
        }
    }
    pub fn to_streaming_spec(
        &self,
    ) -> Result<crate::ports::asr::StreamingInferenceSpec, crate::ports::asr::AsrPortError> {
        let request = crate::ports::asr::AsrTranscriptionRequest {
            mode: crate::ports::asr::AsrMode::Streaming,
            language: self.language.clone(),
            enable_itn: self.enable_itn,
            normalization_options: Default::default(),
            postprocess_options: Default::default(),
            hotwords: self.hotwords.clone(),
            speaker_processing: self.speaker_processing.clone(),
            engine_config: crate::ports::asr::AsrEngineConfig::Local {
                local_engine: self.engine,
                model_id: Some(self.model_id.clone()),
                model_path: self.model_path.clone(),
                num_threads: self.num_threads,
                punctuation_model: self.punctuation_model.clone(),
                alignment_model: self.alignment_model.clone(),
                vad_model: self.vad_model.clone(),
                vad_buffer: self.vad_buffer,
                batch_segmentation_mode: Default::default(),
                model_type: self.model_type.clone(),
                file_config: Box::new(self.file_config.clone()),
                gpu_acceleration: self.gpu_acceleration.clone(),
                initial_refresh_rate_ms: crate::models::preset_models::find_preset_model(
                    &self.model_id,
                )
                .and_then(|m| m.resolved_rules().initial_refresh_rate_ms),
                enable_partial_decoding: self.enable_partial_decoding,
                ffmpeg_enabled: None,
                ffmpeg_path: None,
                stream_input_options: None,
            },
        };
        crate::ports::asr::StreamingInferenceSpec::from_request(&request)
    }
}

pub fn resolve_export_format(
    format: Option<&str>,
    output: Option<&Path>,
) -> Result<ExportFormat, RuntimeValidationError> {
    if let Some(value) = format {
        return ExportFormat::parse(value)
            .map_err(|error| RuntimeValidationError::new("export_format", error.to_string()));
    }

    match output {
        Some(path) => ExportFormat::from_output_path(path)
            .map_err(|error| RuntimeValidationError::new("export_format", error.to_string())),
        None => Ok(ExportFormat::Json),
    }
}

pub fn resolve_output_target(output: Option<PathBuf>) -> OutputTarget {
    match output {
        Some(path) => OutputTarget::File(path),
        None => OutputTarget::Stdout,
    }
}

pub fn resolve_batch_jobs(value: Option<usize>) -> Result<usize, RuntimeValidationError> {
    let jobs = value.unwrap_or(DEFAULT_BATCH_JOBS);
    if jobs == 0 {
        Err(RuntimeValidationError::new(
            "batch_jobs",
            "--jobs must be greater than 0.",
        ))
    } else {
        Ok(jobs)
    }
}

pub fn should_run_path_batch(inputs: &[PathBuf]) -> bool {
    inputs.len() > 1
        || inputs
            .iter()
            .any(|input| path_contains_glob_pattern(input.as_path()))
}

pub fn plan_batch_output_files(
    inputs: &[PathBuf],
    input_dir: &Path,
    output_dir: &Path,
    format: ExportFormat,
    preserve_relative_paths: bool,
    force: bool,
) -> Result<Vec<BatchOutputPlan>, RuntimeValidationError> {
    let extension = export_format_name(format);
    let mut seen_outputs = HashSet::new();
    let mut plans = Vec::with_capacity(inputs.len());

    for input_path in inputs {
        let relative_output =
            batch_relative_output_path(input_path, input_dir, extension, preserve_relative_paths)?;
        let output_path = output_dir.join(relative_output);
        let output_key = output_path.to_string_lossy().to_ascii_lowercase();
        if !seen_outputs.insert(output_key) {
            return Err(RuntimeValidationError::new(
                "batch_output",
                format!(
                    "Batch output path {} would overwrite another result. Use --recursive to preserve directories or remove duplicate input stems.",
                    output_path.display()
                ),
            ));
        }
        let _ = force;

        plans.push(BatchOutputPlan {
            input_path: input_path.clone(),
            output_path,
        });
    }

    Ok(plans)
}

fn path_contains_glob_pattern(path: &Path) -> bool {
    path.to_string_lossy()
        .chars()
        .any(|character| GLOB_PATTERN_CHARS.contains(&character))
}

pub fn common_input_parent(inputs: &[PathBuf]) -> Result<PathBuf, RuntimeValidationError> {
    if inputs.is_empty() {
        return Err(RuntimeValidationError::new(
            "batch_input",
            "Missing input file path.",
        ));
    }

    let mut common = match inputs[0].parent() {
        Some(parent) => parent
            .components()
            .filter(|component| !matches!(component, Component::CurDir))
            .collect::<PathBuf>(),
        None => {
            return Err(RuntimeValidationError::new(
                "batch_input",
                "Input path has no parent directory.",
            ));
        }
    };

    for path in &inputs[1..] {
        let parent = path.parent().ok_or_else(|| {
            RuntimeValidationError::new("batch_input", "Input path has no parent directory.")
        })?;

        let mut new_common = PathBuf::new();
        let mut common_components = common.components();
        let mut parent_components = parent
            .components()
            .filter(|component| !matches!(component, Component::CurDir));

        while let (Some(left), Some(right)) = (common_components.next(), parent_components.next()) {
            if left == right {
                new_common.push(left);
            } else {
                break;
            }
        }
        common = new_common;
    }

    Ok(common)
}

fn export_format_name(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Json => "json",
        ExportFormat::Txt => "txt",
        ExportFormat::Srt => "srt",
        ExportFormat::Vtt => "vtt",
        ExportFormat::Md => "md",
    }
}

pub fn is_supported_batch_media_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            let normalized = extension.trim_start_matches('.').to_ascii_lowercase();
            SUPPORTED_BATCH_MEDIA_EXTENSIONS.contains(&normalized.as_str())
        })
        .unwrap_or(false)
}

fn batch_relative_output_path(
    input_path: &Path,
    input_dir: &Path,
    extension: &str,
    preserve_relative_paths: bool,
) -> Result<PathBuf, RuntimeValidationError> {
    if preserve_relative_paths {
        let relative = input_path.strip_prefix(input_dir).map_err(|_| {
            RuntimeValidationError::new(
                "batch_output",
                format!(
                    "Input file {} is not inside --input-dir {}.",
                    input_path.display(),
                    input_dir.display()
                ),
            )
        })?;
        let mut output = relative.to_path_buf();
        output.set_extension(extension);
        return Ok(output);
    }

    let stem = input_path.file_stem().ok_or_else(|| {
        RuntimeValidationError::new(
            "batch_output",
            format!(
                "Unable to derive output file name from {}.",
                input_path.display()
            ),
        )
    })?;
    let mut output = PathBuf::from(stem);
    output.set_extension(extension);
    Ok(output)
}

pub fn resolve_batch_transcribe_plan_with_install_checker(
    options: BatchTranscribeOptions,
    config: Option<TranscribeConfigSection>,
    is_installed: fn(&PresetModel, &Path) -> bool,
) -> Result<BatchTranscribePlan, RuntimeValidationError> {
    resolve_batch_transcribe_plan_with_install_checker_and_models_dir_status(
        options,
        config,
        is_installed,
        |_| ModelsDirStatus::Missing,
    )
}

pub fn resolve_live_transcribe_plan_with_install_checker(
    options: LiveTranscribeOptions,
    config: Option<TranscribeLiveConfigSection>,
    is_installed: fn(&PresetModel, &Path) -> bool,
) -> Result<LiveTranscribePlan, RuntimeValidationError> {
    resolve_live_transcribe_plan_with_install_checker_and_models_dir_status(
        options,
        config,
        is_installed,
        |_| ModelsDirStatus::Missing,
    )
}

pub fn resolve_live_transcribe_plan_with_install_checker_and_models_dir_status(
    options: LiveTranscribeOptions,
    config: Option<TranscribeLiveConfigSection>,
    is_installed: fn(&PresetModel, &Path) -> bool,
    models_dir_status: fn(&Path) -> ModelsDirStatus,
) -> Result<LiveTranscribePlan, RuntimeValidationError> {
    let config = config.unwrap_or_default();
    if options.output.is_none() && options.format.is_some() {
        return Err(RuntimeValidationError::new(
            "live_transcribe",
            "--format requires --output for live transcription.",
        ));
    }
    let export_format = options
        .output
        .as_deref()
        .map(|path| resolve_export_format(options.format.as_deref(), Some(path)))
        .transpose()?;
    let resolved = resolve_local_transcribe_settings(
        LocalTranscribeSettings {
            model_id: options.model_id.or(config.model_id),
            models_dir: options.models_dir.or(config.models_dir),
            default_models_dir: options.default_models_dir,
            vad_model_id: options.vad_model_id.or(config.vad_model_id),
            punctuation_model_id: options.punctuation_model_id.or(config.punctuation_model_id),
            threads: options.threads.or(config.threads),
            enable_itn: options.enable_itn.or(config.enable_itn),
            language: options.language.or(config.language),
            hotwords: options.hotwords.or(config.hotwords),
            gpu_acceleration: options.gpu_acceleration.or(config.gpu_acceleration),
            vad_buffer: options.vad_buffer.or(config.vad_buffer_size),
        },
        "streaming",
        "live_transcribe",
        "Missing required streaming model. Pass -m/--model-id, set model_id in --config, or use --online-provider (run 'sona-cli models download sensevoice' or 'sona-cli models list --recommended' to install a model).",
        is_installed,
        models_dir_status,
    )?;
    let _ = options.force;
    Ok(LiveTranscribePlan {
        engine: resolved.engine,
        model_id: resolved.model_id,
        model_path: resolved.model_path,
        num_threads: resolved.num_threads,
        enable_itn: resolved.enable_itn,
        language: resolved.language,
        punctuation_model: resolved.punctuation_model,
        vad_model: resolved.vad_model,
        alignment_model: None,
        vad_buffer: resolved.vad_buffer,
        model_type: resolved.model_type,
        file_config: resolved.file_config,
        hotwords: resolved.hotwords,
        speaker_processing: None,
        gpu_acceleration: resolved.gpu_acceleration,
        export_format,
        output_path: options.output,
        enable_partial_decoding: options.enable_partial_decoding,
    })
}

pub fn resolve_batch_transcribe_plan_with_install_checker_and_models_dir_status(
    options: BatchTranscribeOptions,
    config: Option<TranscribeConfigSection>,
    is_installed: fn(&PresetModel, &Path) -> bool,
    models_dir_status: fn(&Path) -> ModelsDirStatus,
) -> Result<BatchTranscribePlan, RuntimeValidationError> {
    let config = config.unwrap_or_default();
    let output_target = resolve_output_target(options.output.clone());
    let export_format = resolve_export_format(
        options.format.as_deref().or(config.format.as_deref()),
        match &output_target {
            OutputTarget::Stdout => None,
            OutputTarget::File(path) => Some(path.as_path()),
        },
    )?;
    let resolved = resolve_local_transcribe_settings(
        LocalTranscribeSettings {
            model_id: options.model_id.or(config.model_id),
            models_dir: options.models_dir.or(config.models_dir),
            default_models_dir: options.default_models_dir,
            vad_model_id: options.vad_model_id.or(config.vad_model_id),
            punctuation_model_id: options.punctuation_model_id.or(config.punctuation_model_id),
            threads: options.threads.or(config.threads),
            enable_itn: options.enable_itn.or(config.enable_itn),
            language: options.language.or(config.language),
            hotwords: options.hotwords.or(config.hotwords),
            gpu_acceleration: options.gpu_acceleration.or(config.gpu_acceleration),
            vad_buffer: options.vad_buffer.or(config.vad_buffer_size),
        },
        "batch",
        "batch_transcribe",
        "Missing required batch model. Pass -m/--model-id, set model_id in --config, or use --online-provider (run 'sona-cli models download whisper-turbo' or 'sona-cli models list --recommended' to install a model).",
        is_installed,
        models_dir_status,
    )?;

    Ok(BatchTranscribePlan {
        input_path: options.input,
        save_to_path: options.save_wav,
        engine: resolved.engine,
        model_path: resolved.model_path,
        num_threads: resolved.num_threads,
        enable_itn: resolved.enable_itn,
        language: resolved.language,
        punctuation_model: resolved.punctuation_model,
        alignment_model: None,
        vad_model: resolved.vad_model,
        vad_buffer: resolved.vad_buffer,
        batch_segmentation_mode: crate::ports::asr::BatchSegmentationMode::Vad,
        model_type: resolved.model_type,
        file_config: resolved.file_config,
        hotwords: resolved.hotwords,
        speaker_processing: None,
        gpu_acceleration: resolved.gpu_acceleration,
        export_format,
        output_target,
        quiet: options.quiet || config.quiet.unwrap_or(false),
        ffmpeg_enabled: options
            .ffmpeg_path
            .as_ref()
            .is_some_and(|p| !p.trim().is_empty())
            || config.ffmpeg_enabled.unwrap_or_else(|| {
                config
                    .ffmpeg_path
                    .as_ref()
                    .is_some_and(|p| !p.trim().is_empty())
            }),
        ffmpeg_path: options
            .ffmpeg_path
            .or(config.ffmpeg_path)
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty()),
        stream_input_options: None,
    })
}

struct LocalTranscribeSettings {
    model_id: Option<String>,
    models_dir: Option<PathBuf>,
    default_models_dir: Option<PathBuf>,
    vad_model_id: Option<String>,
    punctuation_model_id: Option<String>,
    threads: Option<i32>,
    enable_itn: Option<bool>,
    language: Option<String>,
    hotwords: Option<String>,
    gpu_acceleration: Option<String>,
    vad_buffer: Option<f32>,
}

struct ResolvedLocalTranscribeSettings {
    model_id: String,
    engine: crate::ports::asr::LocalAsrEngine,
    model_path: String,
    num_threads: i32,
    enable_itn: bool,
    language: String,
    punctuation_model: Option<String>,
    vad_model: Option<String>,
    vad_buffer: f32,
    model_type: String,
    file_config: Option<crate::models::config::ModelFileConfig>,
    hotwords: Option<String>,
    gpu_acceleration: Option<String>,
}

fn resolve_local_transcribe_settings(
    settings: LocalTranscribeSettings,
    mode: &'static str,
    validation_subject: &'static str,
    missing_model_error: &'static str,
    is_installed: fn(&PresetModel, &Path) -> bool,
    models_dir_status: fn(&Path) -> ModelsDirStatus,
) -> Result<ResolvedLocalTranscribeSettings, RuntimeValidationError> {
    let gpu_acceleration =
        crate::runtime::gpu::resolve_gpu_acceleration(settings.gpu_acceleration)?;
    let model_id = settings
        .model_id
        .ok_or_else(|| RuntimeValidationError::new("model_id", missing_model_error))?;
    let model = resolve_model_for_mode(&model_id, mode)?;
    let engine_name = model.engine.as_deref().unwrap_or("sherpa-onnx");
    let engine = crate::ports::asr::LocalAsrEngine::from_name(engine_name).ok_or_else(|| {
        RuntimeValidationError::new(
            "model_id",
            format!("Model '{model_id}' uses unsupported local ASR engine '{engine_name}'."),
        )
    })?;
    let models_dir = crate::models::paths::resolve_models_dir(
        settings.models_dir,
        settings.default_models_dir,
        models_dir_status,
    )?;
    let threads = settings.threads.unwrap_or(DEFAULT_THREADS);
    if threads <= 0 {
        return Err(RuntimeValidationError::new(
            validation_subject,
            "threads must be greater than 0",
        ));
    }
    let vad_buffer = settings.vad_buffer.unwrap_or(DEFAULT_VAD_BUFFER_SIZE);
    if !vad_buffer.is_finite() || vad_buffer <= 0.0 {
        return Err(RuntimeValidationError::new(
            validation_subject,
            "vad_buffer must be greater than 0",
        ));
    }
    let rules = model.resolved_rules();
    let model_path = require_installed_model(model, &models_dir, is_installed)?;
    let vad_model = if rules.requires_vad {
        let companion_id = resolve_default_companion_id(
            settings.vad_model_id,
            DEFAULT_VAD_MODEL_ID,
            COMPATIBLE_VAD_MODEL_IDS,
            &models_dir,
            is_installed,
        );
        Some(require_installed_companion(
            &companion_id,
            &models_dir,
            is_installed,
            validation_subject,
        )?)
    } else {
        optional_installed_companion(
            settings.vad_model_id.as_deref(),
            &models_dir,
            is_installed,
            validation_subject,
        )?
    };
    let punctuation_model = if rules.requires_punctuation {
        let companion_id = resolve_default_companion_id(
            settings.punctuation_model_id,
            DEFAULT_PUNCTUATION_MODEL_ID,
            COMPATIBLE_PUNCTUATION_MODEL_IDS,
            &models_dir,
            is_installed,
        );
        Some(require_installed_companion(
            &companion_id,
            &models_dir,
            is_installed,
            validation_subject,
        )?)
    } else {
        optional_installed_companion(
            settings.punctuation_model_id.as_deref(),
            &models_dir,
            is_installed,
            validation_subject,
        )?
    };
    Ok(ResolvedLocalTranscribeSettings {
        model_id,
        engine,
        model_path,
        num_threads: threads,
        enable_itn: settings.enable_itn.unwrap_or(false),
        language: settings
            .language
            .unwrap_or_else(|| DEFAULT_LANGUAGE.to_string()),
        punctuation_model,
        vad_model,
        vad_buffer,
        model_type: model.model_type.clone(),
        file_config: model.file_config.clone(),
        hotwords: settings.hotwords,
        gpu_acceleration,
    })
}

fn resolve_model_for_mode(
    model_id: &str,
    mode: &'static str,
) -> Result<&'static PresetModel, RuntimeValidationError> {
    let model = find_preset_model(model_id).ok_or_else(|| {
        RuntimeValidationError::new(
            "model_id",
            crate::models::preset_models::format_unknown_model_error(model_id),
        )
    })?;
    if !model.supports_mode(mode) {
        return Err(RuntimeValidationError::new(
            "model_id",
            format!("Model '{model_id}' does not support {mode} transcription."),
        ));
    }
    Ok(model)
}

fn require_installed_model(
    model: &PresetModel,
    models_dir: &Path,
    is_installed: fn(&PresetModel, &Path) -> bool,
) -> Result<String, RuntimeValidationError> {
    let path = model.resolve_install_path(models_dir);
    if !is_installed(model, models_dir) {
        return Err(RuntimeValidationError::new(
            "model_id",
            format!(
                "Model '{}' was not found at {}. Download it with 'sona-cli models download {}', or pass --models-dir explicitly if your models live elsewhere.",
                model.id,
                path.display(),
                model.id,
            ),
        ));
    }
    Ok(path.to_string_lossy().to_string())
}

fn resolve_default_companion_id(
    explicit_id: Option<String>,
    default_id: &str,
    compatible_ids: &[&str],
    models_dir: &Path,
    is_installed: fn(&PresetModel, &Path) -> bool,
) -> String {
    if let Some(id) = explicit_id {
        return id;
    }
    for candidate_id in compatible_ids {
        if let Some(model) = find_preset_model(candidate_id)
            && is_installed(model, models_dir)
        {
            return (*candidate_id).to_string();
        }
    }
    default_id.to_string()
}

fn require_installed_companion(
    model_id: &str,
    models_dir: &Path,
    is_installed: fn(&PresetModel, &Path) -> bool,
    validation_subject: &'static str,
) -> Result<String, RuntimeValidationError> {
    let model = find_preset_model(model_id).ok_or_else(|| {
        RuntimeValidationError::new(
            validation_subject,
            crate::models::preset_models::format_unknown_companion_model_error(model_id),
        )
    })?;
    let path = model.resolve_install_path(models_dir);
    if !is_installed(model, models_dir) {
        return Err(RuntimeValidationError::new(
            validation_subject,
            format!(
                "Companion model '{model_id}' was not found at {}. Download it with 'sona-cli models download {model_id}', or pass --models-dir explicitly if your models live elsewhere.",
                path.display()
            ),
        ));
    }
    Ok(path.to_string_lossy().to_string())
}

fn optional_installed_companion(
    model_id: Option<&str>,
    models_dir: &Path,
    is_installed: fn(&PresetModel, &Path) -> bool,
    validation_subject: &'static str,
) -> Result<Option<String>, RuntimeValidationError> {
    model_id
        .map(|id| require_installed_companion(id, models_dir, is_installed, validation_subject))
        .transpose()
}
