use crate::integrations::asr::AsrState;
use crate::platform::paths::{PathKind, PathPort};
use sona_application::diagnostics::DiagnosticsService;

pub use sona_core::runtime::diagnostics::{
    DeviceOptionInput, DeviceProbeInput, DiagnosticsConfigInput, DiagnosticsCoreInput,
    DiagnosticsCoreSnapshot, HardwareDiagnosticsSnapshot, LiveTranscriptionDiagnosticsSnapshot,
    ModelRuleInput, ModelRulesInput, ModelSummaryInput, PathStatusesInput,
    RuntimeEnvironmentStatus, RuntimePathStatus, SelectedModelsInput, VoiceTypingReadinessInput,
};
use sona_runtime_fs::FsDiagnosticsEnrichmentRepository;

fn validate_diagnostics_input(input: &DiagnosticsCoreInput) -> Result<(), String> {
    sona_ts_bind::validate_diagnostics_input_for_typescript(input)
        .map_err(|error| error.to_string())
}

fn validate_diagnostics_snapshot(snapshot: &DiagnosticsCoreSnapshot) -> Result<(), String> {
    sona_ts_bind::validate_diagnostics_snapshot_for_typescript(snapshot)
        .map_err(|error| error.to_string())
}

pub async fn get_diagnostics_core_snapshot(
    provider: &dyn PathPort,
    asr: &AsrState,
    input: DiagnosticsCoreInput,
) -> Result<DiagnosticsCoreSnapshot, String> {
    let data_dir = provider
        .resolve_path(PathKind::AppLocalData)
        .map_err(|error| error.to_string())?;
    let models_dir = data_dir.join("models");
    let log_dir = provider
        .resolve_path(PathKind::AppLogData)
        .map_err(|error| error.to_string())?;
    get_diagnostics_core_snapshot_with_paths(log_dir, data_dir, models_dir, asr, input).await
}

pub async fn get_diagnostics_core_snapshot_with_dirs(
    log_dir: std::path::PathBuf,
    models_dir: std::path::PathBuf,
    asr: &AsrState,
    input: DiagnosticsCoreInput,
) -> Result<DiagnosticsCoreSnapshot, String> {
    let data_dir = models_dir
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| models_dir.clone());
    get_diagnostics_core_snapshot_with_paths(log_dir, data_dir, models_dir, asr, input).await
}

pub async fn get_diagnostics_core_snapshot_with_paths(
    log_dir: std::path::PathBuf,
    data_dir: std::path::PathBuf,
    models_dir: std::path::PathBuf,
    asr: &AsrState,
    mut input: DiagnosticsCoreInput,
) -> Result<DiagnosticsCoreSnapshot, String> {
    validate_diagnostics_input(&input)?;
    input.asr_runtime_metrics = asr.metrics_snapshot().await;
    input.model_memory = sona_core::runtime::model_memory::ModelMemoryRegistry::global().snapshot();
    let live = asr.live_coordinator().metrics().await;
    input.live_transcription = LiveTranscriptionDiagnosticsSnapshot {
        active_sources: live.active_sources,
        active_pipelines: live.active_pipelines,
        active_consumers: live.active_consumers,
        shared_pipelines: live.shared_pipelines,
        avoided_feed_count: live.avoided_feed_count,
    };

    match crate::platform::models::hardware::check_gpu_availability().await {
        Ok(available) => {
            input.hardware.gpu_available = Some(available);
            input.hardware.gpu_probe_error = None;
        }
        Err(error) => {
            input.hardware.gpu_available = None;
            input.hardware.gpu_probe_error = Some(error);
        }
    }

    let snapshot = tokio::task::spawn_blocking(move || {
        let custom_ffmpeg = input.config.ffmpeg_path.as_str();
        input.runtime_environment =
            crate::platform::runtime_status::resolve_runtime_environment_status_for_log_dir_and_custom_ffmpeg(
                log_dir,
                Some(custom_ffmpeg),
            )?;
        let cuda_dir = data_dir.join(sona_core::runtime::cuda_addon::CUDA_ADDON_SUBPATH);
        input.hardware.cuda_addon =
            Some(sona_core::runtime::cuda_addon::inspect_cuda_addon_directory(&cuda_dir));
        input.hardware.os = std::env::consts::OS.to_string();
        input.hardware.arch = std::env::consts::ARCH.to_string();
        let repository = FsDiagnosticsEnrichmentRepository::new(models_dir);
        DiagnosticsService::new(std::sync::Arc::new(repository))
            .build_snapshot_at(input, sona_runtime_fs::diagnostics_scanned_at_now())
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())??;
    validate_diagnostics_snapshot(&snapshot)?;
    Ok(snapshot)
}

pub async fn get_diagnostics_core_snapshot_for_services(
    services: &crate::services::DesktopServices,
    input: DiagnosticsCoreInput,
) -> Result<DiagnosticsCoreSnapshot, String> {
    get_diagnostics_core_snapshot_with_paths(
        services.app_log_dir().to_path_buf(),
        services.active_data_dir(),
        services.active_models_dir(),
        &services.asr,
        input,
    )
    .await
}

pub async fn get_diagnostics_core_snapshot_with_models_dir(
    provider: &dyn PathPort,
    models_dir: std::path::PathBuf,
    asr: &AsrState,
    input: DiagnosticsCoreInput,
) -> Result<DiagnosticsCoreSnapshot, String> {
    let data_dir = provider
        .resolve_path(PathKind::AppLocalData)
        .map_err(|error| error.to_string())?;
    let log_dir = provider
        .resolve_path(PathKind::AppLogData)
        .map_err(|error| error.to_string())?;
    get_diagnostics_core_snapshot_with_paths(log_dir, data_dir, models_dir, asr, input).await
}

pub async fn get_diagnostics_core_snapshot_for_app<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    asr: &AsrState,
    input: DiagnosticsCoreInput,
) -> Result<DiagnosticsCoreSnapshot, String> {
    let provider = crate::platform::paths::TauriPathProvider::from_app(app);
    let data_dir = crate::platform::storage_location::resolve_active_data_dir_for_app(app)?;
    let models_dir = crate::platform::storage_location::resolve_active_models_dir_for_app(app)?;
    let log_dir = provider
        .resolve_path(PathKind::AppLogData)
        .map_err(|error| error.to_string())?;
    get_diagnostics_core_snapshot_with_paths(log_dir, data_dir, models_dir, asr, input).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input_with_unsafe_metric() -> DiagnosticsCoreInput {
        let mut input: DiagnosticsCoreInput = serde_json::from_value(serde_json::json!({
            "config": {
                "streamingModelPath": "",
                "batchModelPath": ""
            },
            "permissionState": "prompt",
            "microphoneProbe": {
                "options": [],
                "available": false,
                "errorMessage": null
            },
            "systemAudioProbe": {
                "options": [],
                "available": false,
                "errorMessage": null
            },
            "voiceTypingReadiness": {
                "state": "off",
                "lastErrorMessage": null
            }
        }))
        .unwrap();
        input.asr_runtime_metrics.model_load =
            Some(sona_core::transcription::asr_metrics::AsrModelLoadMetric {
                occurred_at_ms: sona_ts_bind::TYPESCRIPT_MAX_SAFE_INTEGER + 1,
                instance_id: "instance-1".to_string(),
                model_path: "model.onnx".to_string(),
                model_type: "streaming".to_string(),
                recognizer_kind: "online".to_string(),
                num_threads: 4,
                reused_from_pool: false,
                load_ms: 1.0,
                rss_before_mb: None,
                rss_after_mb: None,
                rss_delta_mb: None,
                process_rss_mb: None,
                working_set_before_mb: None,
                working_set_after_mb: None,
                working_set_delta_mb: None,
                vram_before_mb: None,
                vram_after_mb: None,
                vram_delta_mb: None,
                process_vram_mb: None,
            });
        input
    }

    #[test]
    fn diagnostics_tauri_transport_rejects_unsafe_metrics_in_both_directions() {
        let input = input_with_unsafe_metric();
        let input_error = validate_diagnostics_input(&input).unwrap_err();
        assert!(input_error.contains("occurredAtMs"), "{input_error}");

        let snapshot = sona_core::runtime::diagnostics::build_diagnostics_core_snapshot_at(
            input,
            "2026-07-17T00:00:00Z".to_string(),
        );
        let output_error = validate_diagnostics_snapshot(&snapshot).unwrap_err();
        assert!(output_error.contains("occurredAtMs"), "{output_error}");
    }

    #[tokio::test]
    async fn desktop_diagnostics_populates_hardware_and_preserves_probe_source() {
        let temp = tempfile::tempdir().unwrap();
        let log_dir = temp.path().join("logs");
        let data_dir = temp.path().join("data");
        let models_dir = data_dir.join("models");
        std::fs::create_dir_all(&log_dir).unwrap();
        std::fs::create_dir_all(&models_dir).unwrap();

        let asr = AsrState::new();
        let mut input = input_with_unsafe_metric();
        input.asr_runtime_metrics.model_load = None;
        input.microphone_probe.source = Some("native".to_string());
        input.config.gpu_acceleration = "cuda".to_string();

        let snapshot =
            get_diagnostics_core_snapshot_with_paths(log_dir, data_dir, models_dir, &asr, input)
                .await
                .unwrap();

        assert_eq!(snapshot.hardware.os, std::env::consts::OS);
        assert_eq!(snapshot.hardware.arch, std::env::consts::ARCH);
        assert!(snapshot.hardware.cuda_addon.is_some());
        assert_eq!(snapshot.microphone_probe.source.as_deref(), Some("native"));
        assert_eq!(snapshot.config.gpu_acceleration, "cuda");
    }
}
