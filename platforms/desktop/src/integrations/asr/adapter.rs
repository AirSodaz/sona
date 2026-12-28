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
use sona_core::transcription::postprocess::{
    TranscriptNormalizationOptions, TranscriptPostprocessor,
};
use sona_core::transcription::runtime::{BatchTranscribePlan, OutputTarget};
use sona_core::transcription::transcript::apply_timeline_normalization_with_id_generator;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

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

#[derive(Default)]
struct TrackedRawSegment {
    allocated_extra_ids: Vec<String>,
    active_ids: Vec<String>,
    last_raw: Option<TranscriptSegment>,
    last_output: Vec<TranscriptSegment>,
}

struct TauriBatchTranscriptionObserver {
    emitter: Arc<dyn crate::platform::event::EventEmitterPort>,
    progress_path: String,
    instance_id: Option<String>,
    cancel_rx: Option<tokio::sync::watch::Receiver<bool>>,
    normalization_options: TranscriptNormalizationOptions,
    postprocessor: TranscriptPostprocessor,
    emitted_children: Mutex<HashMap<String, TrackedRawSegment>>,
    received_audio_ms: Mutex<Option<f64>>,
}

impl TauriBatchTranscriptionObserver {
    fn emit_raw_transcript_update(&self, update: &TranscriptUpdate) {
        let Some(instance_id) = self.instance_id.as_deref() else {
            return;
        };
        if update.remove_ids.is_empty() && update.upsert_segments.is_empty() {
            return;
        }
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

    fn normalize_and_track_update(
        &self,
        raw_remove_ids: &[String],
        raw_segments: Vec<TranscriptSegment>,
    ) -> TranscriptUpdate {
        let (update, _) = self.normalize_and_track_inner(raw_remove_ids, raw_segments, false);
        update
    }

    /// Normalizes incoming raw segments while caching unchanged final outputs per parent ID.
    /// Returns `(full_update, changed_upserts)` so `finalize_segments` can avoid re-running DP
    /// or re-broadcasting already-emitted identical segments over IPC.
    fn normalize_and_track_inner(
        &self,
        raw_remove_ids: &[String],
        raw_segments: Vec<TranscriptSegment>,
        collect_changes: bool,
    ) -> (TranscriptUpdate, Vec<TranscriptSegment>) {
        let mut tracked = self
            .emitted_children
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut remove_ids = Vec::new();
        let mut upsert_segments = Vec::with_capacity(raw_segments.len());
        let mut changed_upserts = Vec::new();

        for removed_parent_id in raw_remove_ids {
            if let Some(entry) = tracked.remove(removed_parent_id) {
                if entry.active_ids.is_empty() {
                    remove_ids.push(removed_parent_id.clone());
                } else {
                    remove_ids.extend(entry.active_ids);
                }
            } else {
                remove_ids.push(removed_parent_id.clone());
            }
        }

        let mut seen = (raw_segments.len() > 1).then(|| HashSet::with_capacity(raw_segments.len()));
        for raw_segment in raw_segments {
            let repeated = seen
                .as_mut()
                .is_some_and(|ids| !ids.insert(raw_segment.id.clone()));
            let entry = tracked.entry(raw_segment.id.clone()).or_default();
            if entry.last_raw.as_ref() == Some(&raw_segment) {
                if !repeated {
                    upsert_segments.extend(entry.last_output.iter().cloned());
                }
                continue;
            }
            // Only an earlier occurrence in this update can have pending children here.
            if repeated && !entry.active_ids.is_empty() {
                let previous_ids: HashSet<_> = entry.active_ids.iter().collect();
                upsert_segments.retain(|seg| !previous_ids.contains(&seg.id));
                changed_upserts.retain(|seg: &TranscriptSegment| !previous_ids.contains(&seg.id));
            }
            if !raw_segment.is_final {
                // Track non-final partial IDs so if the final output is empty or dropped by
                // postprocessing, `finalize_segments` removes the ghost partial cleanly.
                remove_ids.extend(
                    entry
                        .active_ids
                        .drain(..)
                        .filter(|id| id != &raw_segment.id),
                );
                entry.active_ids.push(raw_segment.id.clone());
                entry.last_raw = None;
                entry.last_output.clear();
                if collect_changes {
                    changed_upserts.push(raw_segment.clone());
                }
                upsert_segments.push(raw_segment);
                continue;
            }

            let raw_snapshot = raw_segment.clone();
            let postprocessed = self.postprocessor.process_segments(vec![raw_segment]);
            let mut extra_cursor = 0usize;
            let processed = apply_timeline_normalization_with_id_generator(
                postprocessed,
                self.normalization_options,
                || {
                    let id = if let Some(existing) = entry.allocated_extra_ids.get(extra_cursor) {
                        existing.clone()
                    } else {
                        let created = uuid::Uuid::new_v4().to_string();
                        entry.allocated_extra_ids.push(created.clone());
                        created
                    };
                    extra_cursor += 1;
                    id
                },
            );
            let new_active_ids: Vec<String> = processed.iter().map(|seg| seg.id.clone()).collect();

            for old_id in &entry.active_ids {
                if !new_active_ids.contains(old_id) {
                    remove_ids.push(old_id.clone());
                }
            }
            entry.active_ids = new_active_ids;
            entry.last_raw = Some(raw_snapshot);
            entry.last_output = processed.clone();
            if collect_changes {
                changed_upserts.extend(processed.iter().cloned());
            }
            upsert_segments.extend(processed);
        }

        dedup_remove_ids(&mut remove_ids, &upsert_segments);
        (
            TranscriptUpdate {
                remove_ids,
                upsert_segments,
            },
            changed_upserts,
        )
    }

    fn finalize_segments(
        &self,
        raw_segments: Vec<TranscriptSegment>,
    ) -> (Vec<String>, Vec<TranscriptSegment>, Vec<TranscriptSegment>) {
        let final_parent_ids: HashSet<String> = raw_segments
            .iter()
            .filter(|seg| seg.is_final)
            .map(|seg| seg.id.clone())
            .collect();
        let (mut update, changed_upserts) = self.normalize_and_track_inner(&[], raw_segments, true);

        {
            let mut tracked = self
                .emitted_children
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let dropped_parents: Vec<String> = tracked
                .keys()
                .filter(|parent_id| !final_parent_ids.contains(*parent_id))
                .cloned()
                .collect();
            for parent_id in dropped_parents {
                if let Some(entry) = tracked.remove(&parent_id) {
                    update.remove_ids.extend(entry.active_ids);
                }
            }
        }

        if self.normalization_options.enable_timeline {
            update.upsert_segments.sort_by(|left, right| {
                left.start
                    .partial_cmp(&right.start)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| {
                        left.end
                            .partial_cmp(&right.end)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
            });
        }

        dedup_remove_ids(&mut update.remove_ids, &update.upsert_segments);
        (update.remove_ids, update.upsert_segments, changed_upserts)
    }
}

fn dedup_remove_ids(remove_ids: &mut Vec<String>, upsert_segments: &[TranscriptSegment]) {
    if remove_ids.is_empty() {
        return;
    }
    let active_upserts: HashSet<&str> = upsert_segments.iter().map(|s| s.id.as_str()).collect();
    let mut seen = HashSet::with_capacity(remove_ids.len());
    remove_ids.retain(|id| !active_upserts.contains(id.as_str()) && seen.insert(id.clone()));
}

impl BatchTranscriptionObserver for TauriBatchTranscriptionObserver {
    fn diagnostic_id(&self) -> Option<&str> {
        self.instance_id.as_deref()
    }

    fn on_audio_duration_ms(&self, duration_ms: f64) {
        *self
            .received_audio_ms
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(duration_ms);
    }

    fn on_progress(&self, progress: f32) {
        let _ = self.emitter.emit(
            super::BATCH_PROGRESS_EVENT,
            serde_json::json!([&self.progress_path, progress, &self.instance_id]),
        );
    }

    fn on_transcript_update(&self, update: &TranscriptUpdate) {
        if self.instance_id.is_none() {
            return;
        }
        let normalized_update =
            self.normalize_and_track_update(&update.remove_ids, update.upsert_segments.clone());
        self.emit_raw_transcript_update(&normalized_update);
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
        let normalization_options = request.normalization_options;
        let postprocessor = request.postprocessor.clone();
        let observer = Arc::new(TauriBatchTranscriptionObserver {
            emitter,
            progress_path,
            instance_id: request.instance_id.clone(),
            cancel_rx: cancel_registration.as_ref().map(|(_, rx, _)| rx.clone()),
            normalization_options,
            postprocessor,
            emitted_children: Mutex::new(HashMap::new()),
            received_audio_ms: Mutex::default(),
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
            stream_input_options: request.stream_input_options,
        };
        let transcriber =
            sona_application::local_asr::LocalBatchTranscriberRouter::new(state.registry.clone());

        let batch_started = std::time::Instant::now();
        let transcribe_fut = transcriber.transcribe_with_observer(plan, observer.clone());

        let result = transcribe_fut.await;
        drop(cancel_registration);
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
        let (stale_remove_ids, output, changed_upserts) = observer.finalize_segments(segments);
        let elapsed_ms = super::metrics::duration_to_ms(batch_started.elapsed());
        let last_segment_ms = output
            .iter()
            .map(|segment| segment.end)
            .fold(0.0_f64, f64::max)
            * 1000.0;
        let audio_duration_ms = observer
            .received_audio_ms
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .unwrap_or(last_segment_ms);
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
            "[BatchASR] complete instance_id={} raw_segments={} output_segments={} last_end_s={:.3} audio_duration_ms={audio_duration_ms:.2} elapsed_ms={elapsed_ms}",
            diagnostic_label(observer.diagnostic_id()),
            raw_count,
            output.len(),
            last_segment_ms / 1000.0,
        );
        observer.emit_raw_transcript_update(&TranscriptUpdate {
            remove_ids: stale_remove_ids,
            upsert_segments: changed_upserts,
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
                ffmpeg_enabled: None,
                ffmpeg_path: None,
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
            normalization_options: TranscriptNormalizationOptions::default(),
            postprocessor: TranscriptPostprocessor::default(),
            emitted_children: Mutex::new(HashMap::new()),
            received_audio_ms: Mutex::default(),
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

    #[test]
    fn batch_observer_splits_subtitles_in_real_time_with_stable_child_ids() {
        let emitter = Arc::new(MockEventEmitter::new());
        let observer = TauriBatchTranscriptionObserver {
            emitter: emitter.clone(),
            progress_path: "https://example.com/stream.mkv".to_string(),
            instance_id: Some("batch-sub".to_string()),
            cancel_rx: None,
            normalization_options: TranscriptNormalizationOptions {
                enable_timeline: true,
            },
            postprocessor: TranscriptPostprocessor::default(),
            emitted_children: Mutex::new(HashMap::new()),
            received_audio_ms: Mutex::default(),
        };
        let raw_segment = TranscriptSegment {
            id: "raw-1".to_string(),
            text: "第一句在这里。第二句在这里。第三句在这里。".to_string(),
            start: 0.0,
            end: 12.0,
            is_final: true,
            timing: None,
            tokens: None,
            timestamps: None,
            durations: None,
            translation: None,
            draft_translation: None,
            speaker: None,
            speaker_attribution: None,
        };

        // Streaming pass immediately emits 3 subtitle-sized children.
        observer.on_transcript_update(&TranscriptUpdate {
            remove_ids: Vec::new(),
            upsert_segments: vec![raw_segment.clone()],
        });

        let streamed: TranscriptUpdate = {
            let emitted = emitter.emitted.lock().unwrap();
            assert_eq!(emitted.len(), 1);
            serde_json::from_value(emitted[0].1.clone()).unwrap()
        };
        assert_eq!(streamed.upsert_segments.len(), 3);
        assert_eq!(streamed.upsert_segments[0].id, "raw-1");
        assert_eq!(streamed.upsert_segments[0].text, "第一句在这里。");
        assert_eq!(streamed.upsert_segments[1].text, "第二句在这里。");
        assert_eq!(streamed.upsert_segments[2].text, "第三句在这里。");

        // Finalize pass reuses the exact same child IDs & text (so streaming translations are preserved)
        // and reports zero redundant changed_upserts.
        let (stale_ids, final_segments, changed_upserts) =
            observer.finalize_segments(vec![raw_segment]);
        assert!(stale_ids.is_empty());
        assert!(changed_upserts.is_empty());
        assert_eq!(
            final_segments
                .iter()
                .map(|s| (&s.id, &s.text))
                .collect::<Vec<_>>(),
            streamed
                .upsert_segments
                .iter()
                .map(|s| (&s.id, &s.text))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn batch_observer_removes_orphaned_children_on_refinement_or_parent_removal() {
        let emitter = Arc::new(MockEventEmitter::new());
        let observer = TauriBatchTranscriptionObserver {
            emitter: emitter.clone(),
            progress_path: "C:/audio/demo.wav".to_string(),
            instance_id: Some("batch-prune".to_string()),
            cancel_rx: None,
            normalization_options: TranscriptNormalizationOptions {
                enable_timeline: true,
            },
            postprocessor: TranscriptPostprocessor::default(),
            emitted_children: Mutex::new(HashMap::new()),
            received_audio_ms: Mutex::default(),
        };

        let make_seg = |id: &str, text: &str| TranscriptSegment {
            id: id.to_string(),
            text: text.to_string(),
            start: 0.0,
            end: 9.0,
            is_final: true,
            timing: None,
            tokens: None,
            timestamps: None,
            durations: None,
            translation: None,
            draft_translation: None,
            speaker: None,
            speaker_attribution: None,
        };

        // Initial emit splits raw-1 into 3 children and raw-2 into 2 children.
        let first = observer.normalize_and_track_update(
            &[],
            vec![
                make_seg("raw-1", "一。二。三。"),
                make_seg("raw-2", "四。五。"),
            ],
        );
        assert_eq!(first.upsert_segments.len(), 5);
        let raw1_third_child = first.upsert_segments[2].id.clone();
        let raw2_children: Vec<String> = first.upsert_segments[3..5]
            .iter()
            .map(|s| s.id.clone())
            .collect();

        // Refining raw-1 to only 2 sentences removes the orphaned 3rd child ID.
        let refined = observer.normalize_and_track_update(&[], vec![make_seg("raw-1", "一。二。")]);
        assert_eq!(refined.upsert_segments.len(), 2);
        assert_eq!(refined.remove_ids, vec![raw1_third_child]);

        // Removing parent raw-2 expands to all of its tracked child IDs.
        let removed = observer.normalize_and_track_update(&["raw-2".to_string()], vec![]);
        assert_eq!(removed.remove_ids, raw2_children);

        // Emit a non-final ghost partial that never produces a final segment.
        let mut partial = make_seg("ghost-partial", "嗯");
        partial.is_final = false;
        let _ = observer.normalize_and_track_update(&[], vec![partial]);

        // Finalizing with empty segments cleans up remaining raw-1 children AND ghost-partial.
        let (final_stale, final_out, _) = observer.finalize_segments(vec![]);
        assert!(final_out.is_empty());
        assert_eq!(final_stale.len(), 3);
        assert!(final_stale.contains(&"raw-1".to_string()));
        assert!(final_stale.contains(&"ghost-partial".to_string()));
    }

    #[test]
    fn batch_observer_handles_duplicate_parent_shrinking_in_single_update() {
        let emitter = Arc::new(MockEventEmitter::new());
        let observer = TauriBatchTranscriptionObserver {
            emitter,
            progress_path: "C:/audio/demo.wav".to_string(),
            instance_id: Some("batch-dup".to_string()),
            cancel_rx: None,
            normalization_options: TranscriptNormalizationOptions {
                enable_timeline: true,
            },
            postprocessor: TranscriptPostprocessor::default(),
            emitted_children: Mutex::new(HashMap::new()),
            received_audio_ms: Mutex::default(),
        };
        let make_seg = |text: &str| TranscriptSegment {
            id: "raw-1".to_string(),
            text: text.to_string(),
            start: 0.0,
            end: 9.0,
            is_final: true,
            timing: None,
            tokens: None,
            timestamps: None,
            durations: None,
            translation: None,
            draft_translation: None,
            speaker: None,
            speaker_attribution: None,
        };

        let update = observer
            .normalize_and_track_update(&[], vec![make_seg("一。二。三。"), make_seg("一。二。")]);
        assert_eq!(update.upsert_segments.len(), 2);
        let mut partial = make_seg("partial");
        partial.is_final = false;
        let (_, final_segments, changes) =
            observer.finalize_segments(vec![partial, make_seg("done"), make_seg("done")]);
        assert_eq!(final_segments.len(), 1);
        assert_eq!(changes, final_segments);
        assert_eq!(final_segments[0].text, "done");
        assert_eq!(update.remove_ids.len(), 1);
        assert!(
            !update
                .upsert_segments
                .iter()
                .any(|seg| seg.id == update.remove_ids[0])
        );
    }
}
