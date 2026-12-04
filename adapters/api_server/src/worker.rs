use std::path::{Path as StdPath, PathBuf};
use std::sync::Arc;

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use sona_core::ports::asr::{BatchTranscriberPort, BatchTranscriptionObserver};
use sona_core::ports::runtime::{BatchTranscribePlanPort, RuntimeCapabilityError};
use sona_core::runtime::logging::{redacted_endpoint, sanitize_log_text};
use sona_core::transcription::runtime::BatchTranscribeOptions;
use sona_core::transcription::transcript::TranscriptUpdate;
use tokio::sync::mpsc;

use crate::jobs::{JobManager, JobStatus, TranscriptionJob};
use crate::platform::{ApiServerPlatform, ApiServerTranscriptionDefaults, OnlineBatchRequest};

type HmacSha256 = Hmac<Sha256>;

struct ApiJobObserver(String);

impl BatchTranscriptionObserver for ApiJobObserver {
    fn diagnostic_id(&self) -> Option<&str> {
        Some(&self.0)
    }

    fn on_progress(&self, _progress: f32) {}

    fn on_transcript_update(&self, _update: &TranscriptUpdate) {}
}

async fn remove_job_file_if_local(path: &StdPath) {
    if !sona_core::history::is_network_url(&path.to_string_lossy()) {
        let _ = tokio::fs::remove_file(path).await;
    }
}
fn build_webhook_client(
    proxy_cfg: &sona_core::network::NetworkProxyConfig,
) -> Result<reqwest::Client, String> {
    let builder = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none());
    let builder = sona_core::apply_network_proxy_to_reqwest_builder!(builder, proxy_cfg)?;
    builder.build().map_err(|error| error.to_string())
}

pub(crate) async fn send_webhook(job: &TranscriptionJob, status: &JobStatus) {
    let Some(webhook_url) = &job.webhook_url else {
        return;
    };
    if webhook_url.is_empty() {
        return;
    }

    let mut payload = serde_json::Map::new();
    payload.insert(
        "job_id".to_string(),
        serde_json::Value::String(job.job_id.clone()),
    );

    match status {
        JobStatus::Completed(segments) => {
            payload.insert(
                "status".to_string(),
                serde_json::Value::String("Completed".to_string()),
            );
            payload.insert(
                "segments".to_string(),
                serde_json::to_value(segments).unwrap_or_default(),
            );
        }
        JobStatus::Failed(error) => {
            payload.insert(
                "status".to_string(),
                serde_json::Value::String("Failed".to_string()),
            );
            payload.insert(
                "error".to_string(),
                serde_json::Value::String(error.clone()),
            );
        }
        _ => return,
    }

    let payload_str = serde_json::to_string(&payload).unwrap_or_default();

    static WEBHOOK_CLIENT: std::sync::LazyLock<std::sync::RwLock<Option<(u64, reqwest::Client)>>> =
        std::sync::LazyLock::new(|| std::sync::RwLock::new(None));
    let generation = sona_core::network::network_proxy_generation();
    let cached = WEBHOOK_CLIENT.read().ok().and_then(|guard| {
        guard
            .as_ref()
            .filter(|(g, _)| *g == generation)
            .map(|(_, client)| client.clone())
    });
    let client = match cached {
        Some(client) => client,
        None => {
            let proxy_cfg = sona_core::network::global_network_proxy_config();
            match build_webhook_client(&proxy_cfg) {
                Ok(rebuilt) => {
                    if sona_core::network::network_proxy_generation() == generation
                        && let Ok(mut guard) = WEBHOOK_CLIENT.write()
                    {
                        *guard = Some((generation, rebuilt.clone()));
                    }
                    rebuilt
                }
                Err(error) => {
                    log::warn!(
                        "[Server] webhook skipped due to proxy configuration error: job_id={} endpoint={} error={}",
                        job.job_id,
                        redacted_endpoint(webhook_url),
                        sanitize_log_text(&error)
                    );
                    return;
                }
            }
        }
    };

    let mut request = client
        .post(webhook_url)
        .header("Content-Type", "application/json");

    if let Some(secret) = &job.webhook_secret
        && !secret.is_empty()
        && let Ok(mut mac) = HmacSha256::new_from_slice(secret.as_bytes())
    {
        mac.update(payload_str.as_bytes());
        let result = mac.finalize().into_bytes();
        let hex_signature = hex::encode(result);
        request = request.header("X-Sona-Signature", format!("sha256={}", hex_signature));
    }

    match request.body(payload_str).send().await {
        Ok(response) => {
            if !response.status().is_success() {
                log::warn!(
                    "[Server] webhook delivery failed: job_id={} endpoint={} status={}",
                    job.job_id,
                    redacted_endpoint(webhook_url),
                    response.status()
                );
            }
        }
        Err(error) => {
            log::warn!(
                "[Server] webhook delivery error: job_id={} endpoint={} error={}",
                job.job_id,
                redacted_endpoint(webhook_url),
                sanitize_log_text(&error.to_string())
            );
        }
    }
}

/// Everything the transcription worker loop needs besides its job channel.
/// Bundled so the loop keeps one dependency parameter instead of seven.
pub(crate) struct TranscriptionWorkerDeps {
    pub job_manager: JobManager,
    pub models_dir: PathBuf,
    pub max_concurrent: usize,
    pub transcription_defaults: ApiServerTranscriptionDefaults,
    pub live_gpu_acceleration: Arc<tokio::sync::RwLock<Option<String>>>,
    pub batch_transcriber: Arc<dyn BatchTranscriberPort>,
    pub batch_plan_resolver: Arc<dyn BatchTranscribePlanPort>,
    pub platform: Arc<dyn ApiServerPlatform>,
}

pub(crate) async fn start_worker_loop(
    mut receiver: mpsc::Receiver<TranscriptionJob>,
    mut shutdown_rx: tokio::sync::oneshot::Receiver<()>,
    deps: TranscriptionWorkerDeps,
) {
    let TranscriptionWorkerDeps {
        job_manager: shared_job_manager,
        models_dir: shared_models_dir,
        max_concurrent,
        transcription_defaults,
        live_gpu_acceleration: shared_live_gpu_acceleration,
        batch_transcriber: shared_batch_transcriber,
        batch_plan_resolver: shared_batch_plan_resolver,
        platform: shared_platform,
    } = deps;
    let semaphore = Arc::new(tokio::sync::Semaphore::new(max_concurrent));

    loop {
        let job = tokio::select! {
            biased;
            _ = &mut shutdown_rx => {
                log::info!("[Server] worker loop received shutdown signal");
                break;
            }
            job = receiver.recv() => {
                match job {
                    Some(j) => j,
                    None => break,
                }
            }
        };

        if shared_job_manager.get_job(&job.job_id).await.is_none() {
            continue;
        }

        let permit = tokio::select! {
            biased;
            _ = &mut shutdown_rx => {
                log::info!("[Server] worker loop received shutdown signal");
                break;
            }
            permit = semaphore.clone().acquire_owned() => {
                match permit {
                    Ok(p) => p,
                    Err(_) => break,
                }
            }
        };

        if shared_job_manager.get_job(&job.job_id).await.is_none() {
            drop(permit);
            continue;
        }

        let job_id = job.job_id.clone();
        let file_path = job.file_path.clone();
        let job_manager = shared_job_manager.clone();
        let models_dir = shared_models_dir.clone();
        let defaults = transcription_defaults.clone();
        let live_gpu_acceleration = Arc::clone(&shared_live_gpu_acceleration);
        let batch_transcriber = shared_batch_transcriber.clone();
        let batch_plan_resolver = shared_batch_plan_resolver.clone();
        let platform = shared_platform.clone();

        let handle = tokio::spawn(async move {
            let _permit = permit;
            if job_manager.get_job(&job.job_id).await.is_none() {
                remove_job_file_if_local(&job.file_path).await;
                return;
            }
            job_manager
                .update_job(&job.job_id, JobStatus::Processing)
                .await;
            let started = std::time::Instant::now();
            log::info!(
                "[ServerJob] task_start job_id={} engine={} model_id={} language={}",
                job.job_id,
                job.engine,
                sanitize_log_text(&job.model_id),
                sanitize_log_text(&job.language)
            );
            let final_status = if job.engine == "Online" {
                if let Some(provider_id) = job.online_provider_id.clone() {
                    let request = OnlineBatchRequest {
                        file_path: job.file_path.clone(),
                        provider_id,
                        profile_id: job.model_id.clone(),
                        config: job.online_provider_config.clone().unwrap_or_default(),
                        language: if job.language == "auto" {
                            "".to_string()
                        } else {
                            job.language.clone()
                        },
                        hotwords: job.hotwords.clone(),
                    };
                    match platform.transcribe_online_batch(request).await {
                        Ok(segments) => JobStatus::Completed(segments),
                        Err(error) => JobStatus::Failed(error.to_string()),
                    }
                } else {
                    JobStatus::Failed("Missing online provider ID".to_string())
                }
            } else {
                let mut effective_defaults = defaults.clone();
                effective_defaults.gpu_acceleration = live_gpu_acceleration.read().await.clone();
                let options =
                    build_local_transcribe_options(&job, &models_dir, &effective_defaults);
                match batch_plan_resolver.resolve_batch_transcribe_plan(options) {
                    Ok(plan) => match batch_transcriber
                        .transcribe_with_observer(
                            plan,
                            Arc::new(ApiJobObserver(job.job_id.clone())),
                        )
                        .await
                    {
                        Ok(segments) => JobStatus::Completed(segments),
                        Err(e) => JobStatus::Failed(e.to_string()),
                    },
                    Err(RuntimeCapabilityError::BatchPlan { reason }) => JobStatus::Failed(reason),
                    Err(error) => JobStatus::Failed(error.to_string()),
                }
            };

            if job_manager.get_job(&job.job_id).await.is_none() {
                remove_job_file_if_local(&job.file_path).await;
                return;
            }
            job_manager
                .update_job(&job.job_id, final_status.clone())
                .await;
            match &final_status {
                JobStatus::Completed(segments) => log::info!(
                    "[ServerJob] task_complete job_id={} status=completed segments={} elapsed_ms={}",
                    job.job_id,
                    segments.len(),
                    started.elapsed().as_millis()
                ),
                JobStatus::Failed(error) => log::error!(
                    "[ServerJob] task_failed job_id={} elapsed_ms={} error={}",
                    job.job_id,
                    started.elapsed().as_millis(),
                    sanitize_log_text(error)
                ),
                _ => {}
            }

            if job.webhook_url.is_some() {
                let job_clone = job.clone();
                let status_clone = final_status.clone();
                tokio::spawn(async move {
                    send_webhook(&job_clone, &status_clone).await;
                });
            }

            if matches!(final_status, JobStatus::Failed(_)) {
                remove_job_file_if_local(&job.file_path).await;
            }
        });
        let handle_abort = handle.abort_handle();
        let was_set = shared_job_manager
            .set_abort_handle(&job_id, handle_abort)
            .await;
        if !was_set {
            handle.abort();
            remove_job_file_if_local(&file_path).await;
        }
    }
}

pub fn build_local_transcribe_options(
    job: &TranscriptionJob,
    models_dir: &StdPath,
    defaults: &ApiServerTranscriptionDefaults,
) -> BatchTranscribeOptions {
    let (vad_model_id, punctuation_model_id) = defaults.companion_models_for(&job.model_id);
    BatchTranscribeOptions {
        input: job.file_path.clone(),
        output: None,
        format: None,
        language: if job.language == "auto" {
            None
        } else {
            Some(job.language.clone())
        },
        model_id: Some(job.model_id.clone()),
        models_dir: Some(models_dir.to_path_buf()),
        default_models_dir: None,
        vad_model_id,
        punctuation_model_id,
        threads: None,
        enable_itn: None,
        hotwords: job.hotwords.clone(),
        gpu_acceleration: defaults.gpu_acceleration.clone(),
        vad_buffer: None,
        save_wav: None,
        quiet: true,
        force: true,
        ffmpeg_path: defaults.ffmpeg_path.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_core::network::{NetworkProxyConfig, NetworkProxyMode};

    #[test]
    fn webhook_client_fails_closed_on_invalid_custom_proxy() {
        let invalid = NetworkProxyConfig {
            mode: NetworkProxyMode::Custom,
            url: String::new(),
            ..Default::default()
        };
        assert!(build_webhook_client(&invalid).is_err());

        let valid = NetworkProxyConfig::default();
        assert!(build_webhook_client(&valid).is_ok());
    }
}
