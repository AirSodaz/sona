use clap::Args;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use crate::{CliError, CliOutput, CliResult};
use sona_api_server::{
    ApiServerPlatform, ApiServerPlatformError, ApiServerServiceParts, ApiServerStartError,
    OnlineBatchRequest, RunningApiServer, start_api_server_runtime,
};
use sona_core::runtime::config::ServeConfigSection;
use sona_core::runtime::serve::{ServeRuntimeArgs, resolve_serve_runtime_options};
use sona_core::transcription::transcript::TranscriptSegment;

#[derive(Clone, Default)]
struct CliApiServerPlatform;

#[derive(Clone, Debug)]
struct CliGpuAvailabilityProvider {
    gpu_acceleration: Option<String>,
}

#[async_trait::async_trait]
impl sona_core::ports::runtime::GpuAvailabilityPort for CliGpuAvailabilityProvider {
    async fn is_gpu_available(&self) -> bool {
        let caps = self.gpu_backend_capabilities().await;
        let mode = self.gpu_acceleration.as_deref().unwrap_or("auto");
        caps.supports_mode(mode) && !mode.trim().eq_ignore_ascii_case("cpu")
    }

    async fn gpu_backend_capabilities(&self) -> sona_core::runtime::gpu::GpuBackendCapabilities {
        let (sherpa_cuda, llama_res, nvidia_gpu_detected) = tokio::join!(
            sona_sherpa_onnx::gpu::check_gpu_availability(),
            tokio::task::spawn_blocking(|| {
                let caps = sona_llama_cpp::gpu_backend_capabilities();
                let vulkan_reason = if caps.vulkan {
                    None
                } else {
                    sona_llama_cpp::vulkan_unavailable_reason()
                };
                (caps, vulkan_reason)
            }),
            tokio::task::spawn_blocking(sona_core::runtime::gpu::has_nvidia_gpu),
        );
        let sherpa_cuda = sherpa_cuda.unwrap_or(false);
        let (llama_caps, vulkan_unavailable_reason) = llama_res.unwrap_or_default();
        let nvidia_gpu_detected = nvidia_gpu_detected.unwrap_or(false);
        sona_core::runtime::gpu::GpuBackendCapabilities {
            cuda: sherpa_cuda || llama_caps.cuda,
            vulkan: llama_caps.vulkan,
            metal: llama_caps.metal,
            nvidia_gpu_detected: nvidia_gpu_detected || sherpa_cuda || llama_caps.cuda,
            vulkan_unavailable_reason,
            llama_cpp: llama_caps,
            onnx: sona_core::runtime::gpu::EngineGpuBackends {
                cuda: sherpa_cuda,
                vulkan: false,
                metal: false,
            },
        }
    }
}

#[async_trait::async_trait]
impl ApiServerPlatform for CliApiServerPlatform {
    async fn transcribe_online_batch(
        &self,
        request: OnlineBatchRequest,
    ) -> Result<Vec<TranscriptSegment>, ApiServerPlatformError> {
        let core_request = request.to_core_request();
        crate::asr_adapter::online_batch_transcribe(request.file_path, core_request)
            .await
            .map_err(|error| ApiServerPlatformError::transcription(error.to_string()))
    }
}
#[derive(Debug, Args)]
#[command(
    about = "Run the shared local HTTP API server",
    after_help = "Core Endpoints:\n  GET  /health                  Health check and status\n  GET  /info                    Server info, model list, and capabilities\n  POST /v1/transcriptions       Submit batch transcription\n  GET  /v1/transcriptions/jobs  List transcription jobs\n  WS   /v1/streaming              Real-time streaming\n\nAuthentication:\n  When --api-key is set, provide header 'Authorization: Bearer <API_KEY>'.\n\nExamples:\n  sona-cli serve\n  sona-cli serve --host 127.0.0.1 --port 14200\n  sona-cli serve --api-key my-secret-token\n  sona-cli serve --config ./sona-cli.toml"
)]
pub struct ServeArgs {
    /// Optional config file, usually sona-cli.toml.
    #[arg(short, long, value_name = "FILE")]
    config: Option<PathBuf>,
    /// Host/IP address to bind [default: 127.0.0.1].
    #[arg(long, help = "Host/IP address to bind [default: 127.0.0.1]")]
    host: Option<String>,
    /// TCP port to bind [default: 14200].
    #[arg(short = 'p', long, help = "TCP port to bind [default: 14200]")]
    port: Option<u16>,
    /// Bearer token required for private endpoints.
    #[arg(long = "api-key")]
    api_key: Option<String>,
    /// Models directory containing installed presets.
    #[arg(long = "models-dir")]
    models_dir: Option<PathBuf>,
    /// Comma-separated IP whitelist, for example localhost,192.168.1.0/24.
    #[arg(long = "ip-whitelist")]
    ip_whitelist: Option<String>,
    /// Maximum concurrent streaming sessions.
    #[arg(long = "max-streaming")]
    max_streaming: Option<usize>,
    /// Maximum concurrent transcription jobs.
    #[arg(long = "max-concurrent")]
    max_concurrent: Option<usize>,
    /// Maximum queued transcription jobs; 0 means effectively unbounded.
    #[arg(long = "max-queue-size")]
    max_queue_size: Option<usize>,
    /// Maximum upload size in MiB; 0 disables the request body limit.
    #[arg(long = "max-upload-size-mb")]
    max_upload_size_mb: Option<usize>,
    /// Completed job retention window in minutes; 0 disables cleanup.
    #[arg(long = "job-ttl-minutes")]
    job_ttl_minutes: Option<u64>,
    /// GPU acceleration mode: auto, cpu, vulkan, metal, or cuda.
    #[arg(
        long = "gpu-acceleration",
        value_name = "MODE",
        value_parser = crate::runtime::gpu_acceleration_value_parser()
    )]
    gpu_acceleration: Option<String>,
    /// VAD model id override.
    #[arg(long = "vad-model-id")]
    vad_model_id: Option<String>,
    /// Punctuation model id override.
    #[arg(long = "punctuation-model-id")]
    punctuation_model_id: Option<String>,
    /// Custom path to the ffmpeg executable.
    #[arg(long = "ffmpeg-path", value_name = "PATH")]
    ffmpeg_path: Option<String>,
}

pub async fn run_serve(
    args: ServeArgs,
    proxy: Option<String>,
    io: &mut (dyn crate::CliIo + Send),
) -> CliResult<CliOutput> {
    let config = load_config(args.config.as_ref())?;
    let _ = crate::network::apply_cli_proxy(
        proxy.as_deref(),
        config.as_ref().and_then(|c| c.proxy.as_deref()),
    )?;
    let cuda_models_dir_hint = args
        .models_dir
        .clone()
        .or_else(|| config.as_ref().and_then(|c| c.models_dir.clone()))
        .or_else(crate::desktop_paths::default_models_dir);
    let _ = sona_runtime_fs::try_auto_activate_cuda_addon_for_models_dir(
        cuda_models_dir_hint.as_deref(),
    );
    let temp_dir = default_temp_dir();
    let resolved = resolve_serve_runtime_options(
        ServeRuntimeArgs {
            host: args.host,
            port: args.port,
            api_key: args.api_key,
            models_dir: args.models_dir,
            default_models_dir: crate::desktop_paths::default_models_dir(),
            ip_whitelist: args.ip_whitelist,
            max_streaming: args.max_streaming,
            max_concurrent: args.max_concurrent,
            max_queue_size: args.max_queue_size,
            max_upload_size_mb: args.max_upload_size_mb,
            job_ttl_minutes: args.job_ttl_minutes,
            gpu_acceleration: args.gpu_acceleration,
            vad_model_id: args.vad_model_id,
            punctuation_model_id: args.punctuation_model_id,
            ffmpeg_path: args.ffmpeg_path,
        },
        config,
    )
    .map_err(|error| CliError::Validation(error.to_string()))?;

    let host = resolved.host.clone();
    let port = resolved.port;
    let has_api_key = !resolved.api_key.is_empty();
    let server_gpu_acceleration = resolved.transcription_defaults.gpu_acceleration.clone();
    let RunningApiServer {
        normalized_ip_whitelist,
        mut shutdown_tx,
        mut join_handle,
        dashboard,
        ..
    } = start_api_server_runtime(ApiServerServiceParts {
        resolved,
        temp_dir,
        online_asr_config: Arc::new(tokio::sync::RwLock::new(resolve_cli_online_asr_config())),
        batch_transcriber: Arc::new(crate::asr_adapter::local_batch_transcriber()),
        media_validator: Arc::new(sona_media_detector::MagicNumberMediaFileValidator),
        gpu_availability: Arc::new(CliGpuAvailabilityProvider {
            gpu_acceleration: server_gpu_acceleration,
        }),
        model_catalog: Arc::new(sona_runtime_fs::RuntimeModelCatalogProvider),
        batch_plan_resolver: Arc::new(sona_runtime_fs::RuntimeBatchTranscribePlanResolver),
        platform: Arc::new(CliApiServerPlatform),
        streaming_transcriber: Some(crate::asr_adapter::streaming_transcriber()),
        web_dist_dir: None,
    })
    .await
    .map_err(|error| match error {
        ApiServerStartError::Configuration(error) => CliError::Validation(error.to_string()),
        ApiServerStartError::Runtime(error) => CliError::Network(error.to_string()),
    })?;

    let auth_hint = if has_api_key {
        " (auth: Bearer token required)".to_string()
    } else {
        String::new()
    };
    writeln!(
        io.stderr(),
        "Serving Sona API on http://{host}:{port} (allowed clients: {normalized_ip_whitelist}){auth_hint}\n\
         Endpoints:\n\
           GET  http://{host}:{port}/health                  Health check\n\
           GET  http://{host}:{port}/info                    Server info & models\n\
           POST http://{host}:{port}/v1/transcriptions       Submit batch transcription\n\
           GET  http://{host}:{port}/v1/transcriptions/jobs  List transcription jobs\n\
           WS   ws://{host}:{port}/v1/streaming              Real-time streaming"
    )
    .map_err(|error| CliError::Io(format!("Failed to write banner: {error}")))?;

    loop {
        tokio::select! {
            sig = wait_for_shutdown_signal() => {
                let signal_name = sig.map_err(|error| CliError::Io(format!("Failed to wait for shutdown signal: {error}")))?;
                let (processing, pending) = dashboard.active_job_count().await;
                let total_active = processing + pending;
                if total_active > 0 && io.stdin_is_terminal() && signal_name != "SIGTERM" {
                    write!(
                        io.stderr(),
                        "\nWarning: There are {} active/pending transcription task(s) (processing: {}, pending: {}).\nAre you sure you want to exit? [y/N]: ",
                        total_active, processing, pending
                    )
                    .map_err(|error| CliError::Io(format!("Failed to write confirmation prompt: {error}")))?;
                    io.stderr()
                        .flush()
                        .map_err(|error| CliError::Io(format!("Failed to flush confirmation prompt: {error}")))?;

                    let outcome = {
                        let mut prompt_fut = io.prompt_line_async();
                        tokio::select! {
                            read_res = &mut prompt_fut => {
                                PromptOutcome::Read(read_res)
                            }
                            ctrl_c_again = wait_for_shutdown_signal() => {
                                ctrl_c_again.map_err(|error| CliError::Io(format!("Failed to wait for shutdown signal: {error}")))?;
                                PromptOutcome::Forced
                            }
                        }
                    };

                    match evaluate_exit_confirmation(outcome, io.stderr())? {
                        ExitConfirmation::Proceed => {}
                        ExitConfirmation::Cancelled => continue,
                    }
                } else if total_active > 0 {
                    writeln!(
                        io.stderr(),
                        "\nShutting down Sona API server ({signal_name}) with {} active/pending task(s)...",
                        total_active
                    )
                    .map_err(|error| CliError::Io(format!("Failed to write shutdown notice: {error}")))?;
                }
                if let Some(sender) = shutdown_tx.take() {
                    let _ = sender.send(());
                }
                join_handle
                    .await
                    .map_err(|error| CliError::Other(format!("API server task failed: {error}")))?
                    .map_err(|error| CliError::Other(error.to_string()))?;
                return Ok(CliOutput::stderr("Stopped Sona API server".to_string()));
            }
            result = &mut join_handle => {
                result
                    .map_err(|error| CliError::Other(format!("API server task failed: {error}")))?
                    .map_err(|error| CliError::Other(error.to_string()))?;
                return Ok(CliOutput::stderr("API server stopped".to_string()));
            }
        }
    }
}

async fn wait_for_shutdown_signal() -> std::io::Result<&'static str> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigterm = signal(SignalKind::terminate())?;
        tokio::select! {
            res = tokio::signal::ctrl_c() => res.map(|()| "SIGINT (Ctrl+C)"),
            _ = sigterm.recv() => Ok("SIGTERM"),
        }
    }
    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c().await.map(|()| "Ctrl+C")
    }
}

fn load_config(path: Option<&PathBuf>) -> CliResult<Option<ServeConfigSection>> {
    let resolved = crate::init_config::resolve_config_path(path);
    let Some(path) = resolved.as_ref() else {
        return Ok(None);
    };
    sona_runtime_fs::load_serve_config_file(path)
        .map(Some)
        .map_err(|error| CliError::Validation(error.to_string()))
}

fn resolve_cli_online_asr_config() -> HashMap<String, serde_json::Value> {
    let mut config_map = HashMap::new();
    for provider in sona_core::ports::asr::online_asr_providers() {
        let mut key = provider
            .default_api_key_env()
            .and_then(|env_name| std::env::var(env_name).ok());

        if key.is_none() && provider.id == "volcengine-doubao" {
            key = std::env::var("VOLCENGINE_API_KEY").ok();
        }

        if let Some(raw_key) = key {
            let trimmed = raw_key.trim();
            if !trimmed.is_empty() {
                let mut provider_obj = serde_json::Map::new();
                if let Some(defaults) = provider.defaults.as_object() {
                    provider_obj.extend(defaults.clone());
                }
                provider_obj.insert(
                    "apiKey".to_string(),
                    serde_json::Value::String(trimmed.to_string()),
                );
                config_map.insert(provider.id.clone(), serde_json::Value::Object(provider_obj));
            }
        }
    }
    config_map
}

fn default_temp_dir() -> PathBuf {
    std::env::temp_dir().join("sona-api-server")
}

#[derive(Debug, PartialEq, Eq)]
enum ExitConfirmation {
    Proceed,
    Cancelled,
}

enum PromptOutcome {
    Read(std::io::Result<Option<String>>),
    Forced,
}

fn evaluate_exit_confirmation(
    outcome: PromptOutcome,
    stderr: &mut (dyn std::io::Write + Send),
) -> CliResult<ExitConfirmation> {
    match outcome {
        PromptOutcome::Read(Ok(Some(line))) => {
            let trimmed = line.trim();
            if trimmed.eq_ignore_ascii_case("y") || trimmed.eq_ignore_ascii_case("yes") {
                Ok(ExitConfirmation::Proceed)
            } else {
                writeln!(stderr, "Exit cancelled. Continuing Sona API server...").map_err(
                    |error| CliError::Io(format!("Failed to write exit cancellation: {error}")),
                )?;
                Ok(ExitConfirmation::Cancelled)
            }
        }
        PromptOutcome::Read(Ok(None)) => Ok(ExitConfirmation::Proceed),
        PromptOutcome::Read(Err(error)) => Err(CliError::Io(format!(
            "Failed to read exit confirmation: {error}"
        ))),
        PromptOutcome::Forced => {
            writeln!(stderr, "\nForced exit.").map_err(|error| {
                CliError::Io(format!("Failed to write forced exit notice: {error}"))
            })?;
            Ok(ExitConfirmation::Proceed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    #[test]
    fn exit_confirmation_confirms_on_y_and_yes() {
        let mut stderr = Vec::new();
        let outcome = PromptOutcome::Read(Ok(Some("y\n".to_string())));
        assert_eq!(
            evaluate_exit_confirmation(outcome, &mut stderr).unwrap(),
            ExitConfirmation::Proceed
        );
        assert!(stderr.is_empty());

        let outcome = PromptOutcome::Read(Ok(Some("YES\n".to_string())));
        assert_eq!(
            evaluate_exit_confirmation(outcome, &mut stderr).unwrap(),
            ExitConfirmation::Proceed
        );
        assert!(stderr.is_empty());
    }

    #[test]
    fn exit_confirmation_cancels_on_n_or_other_input() {
        let mut stderr = Vec::new();
        let outcome = PromptOutcome::Read(Ok(Some("n\n".to_string())));
        assert_eq!(
            evaluate_exit_confirmation(outcome, &mut stderr).unwrap(),
            ExitConfirmation::Cancelled
        );
        assert!(String::from_utf8_lossy(&stderr).contains("Exit cancelled"));

        let mut stderr = Vec::new();
        let outcome = PromptOutcome::Read(Ok(Some("anything else\n".to_string())));
        assert_eq!(
            evaluate_exit_confirmation(outcome, &mut stderr).unwrap(),
            ExitConfirmation::Cancelled
        );
        assert!(String::from_utf8_lossy(&stderr).contains("Exit cancelled"));
    }

    #[test]
    fn exit_confirmation_proceeds_on_eof() {
        let mut stderr = Vec::new();
        let outcome = PromptOutcome::Read(Ok(None));
        assert_eq!(
            evaluate_exit_confirmation(outcome, &mut stderr).unwrap(),
            ExitConfirmation::Proceed
        );
        assert!(stderr.is_empty());
    }

    #[test]
    fn exit_confirmation_propagates_io_error() {
        let mut stderr = Vec::new();
        let outcome = PromptOutcome::Read(Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "pipe broken",
        )));
        let error = evaluate_exit_confirmation(outcome, &mut stderr).unwrap_err();
        match error {
            CliError::Io(msg) => assert!(msg.contains("pipe broken")),
            other => panic!("expected CliError::Io, got {other:?}"),
        }
    }

    #[test]
    fn exit_confirmation_proceeds_on_forced_exit() {
        let mut stderr = Vec::new();
        let outcome = PromptOutcome::Forced;
        assert_eq!(
            evaluate_exit_confirmation(outcome, &mut stderr).unwrap(),
            ExitConfirmation::Proceed
        );
        assert!(String::from_utf8_lossy(&stderr).contains("Forced exit"));
    }

    #[tokio::test]
    async fn cli_api_server_platform_routes_online_batch() {
        let platform = CliApiServerPlatform;
        let request = OnlineBatchRequest {
            file_path: PathBuf::from("non-existent.wav"),
            provider_id: "groq-whisper".to_string(),
            profile_id: "default".to_string(),
            config: serde_json::json!({ "apiKey": "test-key" }),
            language: "en".to_string(),
            hotwords: None,
        };
        let result = platform.transcribe_online_batch(request).await;
        if let Err(err) = result {
            assert!(
                !err.to_string()
                    .contains(sona_api_server::ONLINE_ASR_BATCH_UNAVAILABLE),
                "CliApiServerPlatform should route online batch instead of returning unavailable"
            );
        }
    }

    #[test]
    fn resolve_cli_online_asr_config_loads_credentials_from_env() {
        let original = std::env::var("GROQ_API_KEY").ok();
        unsafe {
            std::env::set_var("GROQ_API_KEY", "test-groq-key-123");
        }
        let config = resolve_cli_online_asr_config();
        assert!(config.contains_key("groq-whisper"));
        let groq = config.get("groq-whisper").unwrap();
        assert_eq!(
            groq.get("apiKey").and_then(|v| v.as_str()),
            Some("test-groq-key-123")
        );
        match original {
            Some(val) => unsafe { std::env::set_var("GROQ_API_KEY", val) },
            None => unsafe { std::env::remove_var("GROQ_API_KEY") },
        }
    }
}
