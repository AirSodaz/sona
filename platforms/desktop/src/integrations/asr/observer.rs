use super::metrics::{AsrMetricsStore, set_live_inference_metric, set_model_load_metric};
use super::{recognizer_output_event, recording_translation_event};
use crate::platform::event::EventEmitterPort;
use sona_core::ports::asr::{AsrRuntimeObserver, AsrTranscriptUpdateEvent};
use sona_core::transcription::asr_metrics::{AsrInferenceMetric, AsrModelLoadMetric};
use std::sync::Arc;

pub(crate) struct TauriAsrRuntimeObserver {
    emitter: Arc<dyn EventEmitterPort>,
    metrics: AsrMetricsStore,
    recording_session_id: Option<String>,
}

impl TauriAsrRuntimeObserver {
    pub(crate) fn new(emitter: Arc<dyn EventEmitterPort>, metrics: AsrMetricsStore) -> Self {
        Self {
            emitter,
            metrics,
            recording_session_id: None,
        }
    }

    pub(crate) fn for_recording(
        emitter: Arc<dyn EventEmitterPort>,
        metrics: AsrMetricsStore,
        session_id: String,
    ) -> Self {
        Self {
            emitter,
            metrics,
            recording_session_id: Some(session_id),
        }
    }
}

impl AsrRuntimeObserver for TauriAsrRuntimeObserver {
    fn on_translation_drain_started(&self, _instance_id: &str, budget: std::time::Duration) {
        if let Some(session_id) = &self.recording_session_id
            && let Err(error) = self.emitter.emit(
                &recording_translation_event(session_id),
                serde_json::json!({
                    "sessionId": session_id,
                    "stage": "background_started",
                    "timeoutMs": u64::try_from(budget.as_millis()).unwrap_or(u64::MAX),
                }),
            )
        {
            log::warn!("[ASR] failed to emit recording translation drain budget: {error}");
        }
    }

    fn on_transcript_update(&self, event: &AsrTranscriptUpdateEvent) {
        if let Some(session_id) = &self.recording_session_id {
            if let Err(error) = self.emitter.emit(
                &recording_translation_event(session_id),
                serde_json::json!({
                    "sessionId": session_id,
                    "stage": event.stage,
                    "update": event.update,
                }),
            ) {
                // Do not log the session id: CodeQL treats the recording session identifier as
                // sensitive (`rust/cleartext-logging`), and the event target already carries it.
                log::warn!(
                    "[ASR] failed to emit recording translation update for stage {}: {error}",
                    event.stage
                );
            }
            return;
        }
        let payload = match serde_json::to_value(&event.update) {
            Ok(payload) => payload,
            Err(error) => {
                log::warn!("[ASR] failed to serialize transcript update: {error}");
                return;
            }
        };
        let _ = self
            .emitter
            .emit(&recognizer_output_event(&event.instance_id), payload);
    }

    fn on_model_load(&self, metric: &AsrModelLoadMetric) {
        set_model_load_metric(&self.metrics, metric.clone());
    }

    fn on_live_inference(&self, metric: &AsrInferenceMetric) {
        set_live_inference_metric(&self.metrics, metric.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::TauriAsrRuntimeObserver;
    use crate::integrations::asr::metrics::{new_metrics_store, snapshot_metrics};
    use crate::platform::event::MockEventEmitter;
    use sona_core::ports::asr::{AsrRuntimeObserver, AsrTranscriptUpdateEvent};
    use sona_core::transcription::asr_metrics::{AsrInferenceMetric, AsrModelLoadMetric};
    use sona_core::transcription::transcript::TranscriptUpdate;
    use std::sync::Arc;

    fn model_load_metric() -> AsrModelLoadMetric {
        AsrModelLoadMetric {
            occurred_at_ms: 1,
            instance_id: "live-1".to_string(),
            model_path: "model".to_string(),
            model_type: "sensevoice".to_string(),
            recognizer_kind: "offline".to_string(),
            num_threads: 4,
            reused_from_pool: false,
            load_ms: 12.0,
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
        }
    }

    fn live_metric() -> AsrInferenceMetric {
        AsrInferenceMetric {
            occurred_at_ms: 2,
            source: "live".to_string(),
            instance_id: Some("live-1".to_string()),
            stage: "partial".to_string(),
            is_final: false,
            audio_duration_ms: 100.0,
            buffered_samples: 1_600,
            audio_extract_ms: None,
            decode_ms: 10.0,
            emit_latency_ms: None,
            total_ms: None,
            rtf: Some(0.1),
            segment_count: Some(1),
            process_rss_mb: None,
            process_vram_mb: None,
        }
    }

    #[test]
    fn emits_the_existing_instance_event_payload() {
        let emitter = Arc::new(MockEventEmitter::new());
        let observer = TauriAsrRuntimeObserver::new(emitter.clone(), new_metrics_store());
        let event = AsrTranscriptUpdateEvent {
            instance_id: "live-1".to_string(),
            stage: "partial".to_string(),
            update: TranscriptUpdate {
                remove_ids: vec!["old".to_string()],
                upsert_segments: Vec::new(),
            },
        };

        observer.on_transcript_update(&event);

        let emitted = emitter.emitted.lock().unwrap();
        assert_eq!(emitted.len(), 1);
        assert_eq!(emitted[0].0, "recognizer-output-live-1");
        assert_eq!(emitted[0].1, serde_json::to_value(event.update).unwrap());
    }

    #[test]
    fn recording_drain_budget_uses_the_session_channel() {
        let emitter = Arc::new(MockEventEmitter::new());
        let observer = TauriAsrRuntimeObserver::for_recording(
            emitter.clone(),
            new_metrics_store(),
            "old-session".to_string(),
        );
        observer.on_translation_drain_started("record", std::time::Duration::from_secs(42));
        let emitted = emitter.emitted.lock().unwrap();
        assert_eq!(emitted.len(), 1);
        assert_eq!(emitted[0].0, "recording-translation-old-session");
        assert_eq!(emitted[0].1["sessionId"], "old-session");
        assert_eq!(emitted[0].1["stage"], "background_started");
        assert_eq!(emitted[0].1["timeoutMs"], 42_000);
    }

    #[test]
    fn recording_background_updates_use_the_session_channel() {
        let emitter = Arc::new(MockEventEmitter::new());
        let observer = TauriAsrRuntimeObserver::for_recording(
            emitter.clone(),
            new_metrics_store(),
            "old-session".to_string(),
        );
        observer.on_transcript_update(&AsrTranscriptUpdateEvent {
            instance_id: "record".to_string(),
            stage: "background_complete".to_string(),
            update: TranscriptUpdate {
                remove_ids: Vec::new(),
                upsert_segments: Vec::new(),
            },
        });
        let emitted = emitter.emitted.lock().unwrap();
        assert_eq!(
            emitted.len(),
            1,
            "recording updates must not also reach the instance channel"
        );
        assert_eq!(emitted[0].0, "recording-translation-old-session");
        assert_eq!(emitted[0].1["sessionId"], "old-session");
        assert_eq!(emitted[0].1["stage"], "background_complete");
    }

    #[test]
    fn records_model_and_live_metrics_in_existing_slots() {
        let metrics = new_metrics_store();
        let observer =
            TauriAsrRuntimeObserver::new(Arc::new(MockEventEmitter::new()), metrics.clone());
        let model_load = model_load_metric();
        let live = live_metric();

        observer.on_model_load(&model_load);
        observer.on_live_inference(&live);

        let snapshot = snapshot_metrics(&metrics);
        assert_eq!(snapshot.model_load, Some(model_load));
        assert_eq!(snapshot.live_inference, Some(live));
    }
}
