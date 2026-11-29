use super::types::{
    AsrMode, AsrTranscriptionRequest, BatchTranscriptionRequest, TranscriptSegment,
    TranscriptUpdate,
};
use super::{AsrBatchProcessor, AsrPortError, AsrProviderAdapter, AsrState};
use async_trait::async_trait;
use sona_core::export::ExportFormat;
use sona_core::ports::asr::{
    BatchTranscriberPort, BatchTranscriptionObserver, LOCAL_SHERPA_ONNX_PROVIDER_ID,
    validate_local_asr_mode,
};
use sona_core::runtime::logging::diagnostic_label;
use sona_core::transcription::runtime::{BatchTranscribePlan, OutputTarget};
use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
pub struct DesktopLocalProviderAdapter;

#[async_trait]
impl AsrProviderAdapter for DesktopLocalProviderAdapter {
    fn provider_id(&self) -> &'static str {
        LOCAL_SHERPA_ONNX_PROVIDER_ID
    }

    fn create_batch_processor(
        &self,
        request: &AsrTranscriptionRequest,
    ) -> Result<Option<Arc<dyn AsrBatchProcessor>>, AsrPortError> {
        validate_local_asr_mode(request, AsrMode::Batch)?;
        Ok(Some(Arc::new(LocalAsrBatchProcessor)))
    }
}

pub struct LocalAsrBatchProcessor;

struct TauriBatchTranscriptionObserver {
    emitter: Arc<dyn crate::platform::event::EventEmitterPort>,
    progress_path: String,
    instance_id: Option<String>,
    cancel_rx: Option<tokio::sync::watch::Receiver<bool>>,
}

impl BatchTranscriptionObserver for TauriBatchTranscriptionObserver {
    fn diagnostic_id(&self) -> Option<&str> {
        self.instance_id.as_deref()
    }

    fn on_progress(&self, progress: f32) {
        let _ = self.emitter.emit(
            super::BATCH_PROGRESS_EVENT,
            serde_json::json!([&self.progress_path, progress, &self.instance_id]),
        );
    }

    fn on_transcript_update(&self, update: &TranscriptUpdate) {
        let Some(instance_id) = self.instance_id.as_deref() else {
            return;
        };
        let payload = match serde_json::to_value(update) {
            Ok(payload) => payload,
            Err(error) => {
                log::warn!("[ASR] failed to serialize batch transcript update: {error}");
                return;
            }
        };
        let _ = self
            .emitter
            .emit(&super::recognizer_output_event(instance_id), payload);
    }

    fn is_cancelled(&self) -> bool {
        self.cancel_rx
            .as_ref()
            .map(|rx| *rx.borrow())
            .unwrap_or(false)
    }
}

#[async_trait]
impl AsrBatchProcessor for LocalAsrBatchProcessor {
    async fn process_file(
        &self,
        emitter: Arc<dyn crate::platform::event::EventEmitterPort>,
        state: &AsrState,
        file_path: std::path::PathBuf,
        save_to_path: Option<std::path::PathBuf>,
        request: AsrTranscriptionRequest,
        speaker_processing: Option<sona_core::transcription::speaker::SpeakerProcessingConfig>,
        instance_id: Option<String>,
    ) -> Result<Vec<TranscriptSegment>, AsrPortError> {
        let request = BatchTranscriptionRequest::from_local_asr_request(
            file_path,
            save_to_path,
            request,
            speaker_processing,
            instance_id,
        )?;
        let cancel_registration = if let Some(id) = &request.instance_id {
            let (rx, guard) = state.batch_cancel.register(id).await;
            Some((id.clone(), rx, guard))
        } else {
            None
        };

        let progress_path = request.file_path.to_string_lossy().into_owned();
        let observer = Arc::new(TauriBatchTranscriptionObserver {
            emitter,
            progress_path,
            instance_id: request.instance_id.clone(),
            cancel_rx: cancel_registration.as_ref().map(|(_, rx, _)| rx.clone()),
        });
        observer.on_progress(0.0);
        log::info!(
            "[BatchASR] start instance_id={} engine={:?} model_type={} language={} segmentation={:?} ffmpeg={} vad_configured={} input_kind={}",
            diagnostic_label(observer.diagnostic_id()),
            request.engine,
            request.model_type,
            request.language,
            request.batch_segmentation_mode,
            request.ffmpeg_enabled,
            request.vad_model.is_some(),
            if sona_core::history::is_network_url(&observer.progress_path) {
                "network"
            } else {
                "file"
            },
        );

        let normalization_options = request.normalization_options;
        let postprocessor = request.postprocessor.clone();
        let plan = BatchTranscribePlan {
            input_path: request.file_path,
            save_to_path: request.save_to_path,
            engine: request.engine,
            model_path: request.model_path,
            num_threads: request.num_threads,
            enable_itn: request.enable_itn,
            language: request.language,
            punctuation_model: request.punctuation_model,
            alignment_model: request.alignment_model,
            vad_model: request.vad_model,
            vad_buffer: request.vad_buffer,
            batch_segmentation_mode: request.batch_segmentation_mode,
            model_type: request.model_type,
            file_config: request.file_config,
            hotwords: request.hotwords,
            speaker_processing: request.speaker_processing,
            gpu_acceleration: request.gpu_acceleration,
            export_format: ExportFormat::Json,
            output_target: OutputTarget::Stdout,
            quiet: true,
            ffmpeg_enabled: request.ffmpeg_enabled,
            ffmpeg_path: request.ffmpeg_path,
        };
        let transcriber =
            sona_application::local_asr::LocalBatchTranscriberRouter::new(state.registry.clone());

        let batch_started = std::time::Instant::now();
        let transcribe_fut = transcriber.transcribe_with_observer(plan, observer.clone());

        let result = if let Some((_id, mut rx, guard)) = cancel_registration {
            let result = tokio::select! {
                result = transcribe_fut => result,
                _ = async {
                    // Wait until the channel value changes to `true` (cancelled).
                    loop {
                        if *rx.borrow() {
                            break;
                        }
                        if rx.changed().await.is_err() {
                            // Sender was dropped — treat as cancellation.
                            break;
                        }
                        if *rx.borrow() {
                            break;
                        }
                    }
                } => Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED")),
            };
            drop(guard);
            result
        } else {
            transcribe_fut.await
        };
        let segments = match result {
            Ok(segments) => segments,
            Err(error) => {
                let diagnostic_id = diagnostic_label(observer.diagnostic_id());
                if error.code() == "TASK_CANCELLED" || observer.is_cancelled() {
                    log::info!(
                        "[BatchASR] cancelled instance_id={diagnostic_id} code={}",
                        error.code()
                    );
                } else {
                    log::error!(
                        "[BatchASR] failed instance_id={} code={} detail={}",
                        diagnostic_id,
                        error.code(),
                        sona_core::runtime::logging::sanitize_log_text(&error.to_string())
                    );
                }
                return Err(error);
            }
        };

        let raw_count = segments.len();
        let normalized =
            super::transcript::apply_timeline_normalization(segments, normalization_options);
        let output = postprocessor.process_segments(normalized);
        let elapsed_ms = super::metrics::duration_to_ms(batch_started.elapsed());
        let audio_duration_ms = output
            .iter()
            .map(|segment| segment.end)
            .fold(0.0_f64, f64::max)
            * 1000.0;
        let memory_reading =
            sona_core::runtime::model_memory::ModelMemoryRegistry::global().sample_process_memory();
        let batch_metric = super::metrics::AsrInferenceMetric {
            occurred_at_ms: super::metrics::current_time_millis(),
            source: "batch".to_string(),
            instance_id: request.instance_id.clone(),
            stage: "local_batch".to_string(),
            is_final: true,
            audio_duration_ms,
            buffered_samples: 0,
            audio_extract_ms: None,
            decode_ms: elapsed_ms,
            emit_latency_ms: None,
            total_ms: Some(elapsed_ms),
            rtf: sona_core::transcription::asr_metrics::calculate_rtf(
                elapsed_ms,
                audio_duration_ms,
            ),
            segment_count: Some(output.len()),
            process_rss_mb: memory_reading.preferred_ram_mb(),
            process_vram_mb: memory_reading.process_vram_mb,
        };
        state
            .record_batch_inference_metric(batch_metric.clone())
            .await;
        super::metrics::log_inference_metric(&batch_metric);
        log::info!(
            "[BatchASR] complete instance_id={} raw_segments={} output_segments={} last_end_s={:.3}",
            diagnostic_label(observer.diagnostic_id()),
            raw_count,
            output.len(),
            output
                .iter()
                .map(|segment| segment.end)
                .fold(0.0_f64, f64::max),
        );
        observer.on_transcript_update(&TranscriptUpdate {
            remove_ids: Vec::new(),
            upsert_segments: output.clone(),
        });
        observer.on_progress(100.0);
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::event::MockEventEmitter;
    use sona_core::ports::asr::{
        AsrEngineConfig, AsrPortErrorKind, LocalAsrEngine, OnlineAsrProviderRequest,
    };

    #[test]
    fn local_adapter_preserves_unsupported_engine_error_kind() {
        let request = AsrTranscriptionRequest {
            mode: AsrMode::Batch,
            language: "auto".to_string(),
            enable_itn: false,
            normalization_options: Default::default(),
            postprocess_options: Default::default(),
            hotwords: None,
            speaker_processing: None,
            engine_config: AsrEngineConfig::Online {
                provider: OnlineAsrProviderRequest {
                    provider_id: "test".to_string(),
                    profile_id: "test".to_string(),
                    config: serde_json::Value::Null,
                },
            },
        };

        let error = match DesktopLocalProviderAdapter.create_batch_processor(&request) {
            Err(error) => error,
            Ok(_) => panic!("online request should be rejected"),
        };
        assert_eq!(error.kind, AsrPortErrorKind::Unsupported);
    }

    #[test]
    fn explicit_local_engine_selects_llama_without_model_heuristics() {
        let mut request = AsrTranscriptionRequest::local_sherpa(
            AsrMode::Batch,
            "C:/models/custom".to_string(),
            4,
            false,
            "auto".to_string(),
            None,
            None,
            5.0,
            "custom-model-type".to_string(),
            None,
            None,
            Default::default(),
            Default::default(),
            None,
            Some("cpu".to_string()),
        );
        let AsrEngineConfig::Local { local_engine, .. } = &mut request.engine_config else {
            unreachable!();
        };
        *local_engine = LocalAsrEngine::LlamaCpp;

        let mapped = BatchTranscriptionRequest::from_local_asr_request(
            "input.wav".into(),
            None,
            request,
            None,
            None,
        )
        .unwrap();
        assert_eq!(mapped.engine, LocalAsrEngine::LlamaCpp);
    }

    #[test]
    fn batch_observer_correlates_progress_and_transcript_events() {
        let emitter = Arc::new(MockEventEmitter::new());
        let observer = TauriBatchTranscriptionObserver {
            emitter: emitter.clone(),
            progress_path: "C:/audio/demo.wav".to_string(),
            instance_id: Some("batch-1".to_string()),
            cancel_rx: None,
        };
        let segment = TranscriptSegment {
            id: "segment-1".to_string(),
            text: "partial".to_string(),
            start: 0.0,
            end: 1.0,
            is_final: false,
            timing: None,
            tokens: None,
            timestamps: None,
            durations: None,
            translation: None,
            draft_translation: None,
            speaker: None,
            speaker_attribution: None,
        };

        observer.on_progress(42.0);
        observer.on_transcript_update(&TranscriptUpdate {
            remove_ids: Vec::new(),
            upsert_segments: vec![segment],
        });

        let emitted = emitter.emitted.lock().unwrap();
        assert_eq!(emitted[0].0, super::super::BATCH_PROGRESS_EVENT);
        assert_eq!(
            emitted[0].1,
            serde_json::json!(["C:/audio/demo.wav", 42.0, "batch-1"])
        );
        assert_eq!(emitted[1].0, "recognizer-output-batch-1");
        assert_eq!(emitted[1].1["upsertSegments"][0]["text"], "partial");
    }
}
