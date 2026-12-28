use super::factory::create_desktop_streaming_asr_factory;
use super::local_asr_registry;
use super::metrics::{
    AsrInferenceMetric, AsrMetricsStore, AsrModelLoadMetric, AsrRuntimeMetricsSnapshot,
    new_metrics_store, set_batch_inference_metric, set_live_inference_metric,
    set_model_load_metric, snapshot_metrics,
};
use sona_application::live_transcription::LiveTranscriptionCoordinator;
use sona_application::local_asr::LocalAsrRegistry;
use sona_sherpa_onnx::runtime::RecognizerPool;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::{Mutex, watch};

/// Registry that maps batch `instance_id` to a cancellation-signal sender.
///
/// Each in-flight `process_batch_file` call registers itself here. The
/// corresponding `cancel_batch_task` Tauri command looks up the sender and
/// sends a cancellation signal; the processor's `tokio::select!` branch then
/// wins and returns an error immediately.
pub(crate) struct BatchCancelGuard {
    senders: Arc<std::sync::Mutex<HashMap<String, Arc<watch::Sender<bool>>>>>,
    instance_id: Option<String>,
    sender: Arc<watch::Sender<bool>>,
}

impl BatchCancelGuard {
    #[cfg(test)]
    pub fn instance_id(&self) -> Option<&str> {
        self.instance_id.as_deref()
    }
}

impl Drop for BatchCancelGuard {
    fn drop(&mut self) {
        if let Some(id) = self.instance_id.take()
            && let Ok(mut senders) = self.senders.lock()
            && senders
                .get(&id)
                .is_some_and(|current| Arc::ptr_eq(current, &self.sender))
        {
            let sender = std::mem::replace(
                &mut self.sender,
                Arc::new(tokio::sync::watch::channel(false).0),
            );
            drop(sender);
            if senders
                .get(&id)
                .is_some_and(|current| Arc::strong_count(current) <= 1)
            {
                senders.remove(&id);
            }
        }
    }
}

#[derive(Default, Clone)]
pub(crate) struct BatchCancelRegistry {
    senders: Arc<std::sync::Mutex<HashMap<String, Arc<watch::Sender<bool>>>>>,
    /// Tracks cancellation requests that arrived before `register(instance_id)` ran
    /// (e.g., user clicked cancel while Tauri IPC / event listener setup was in flight).
    pre_cancelled: Arc<std::sync::Mutex<HashMap<String, std::time::Instant>>>,
}

const PRE_CANCEL_TTL: std::time::Duration = std::time::Duration::from_secs(120);

impl BatchCancelRegistry {
    #[cfg(test)]
    pub fn new() -> Self {
        Self {
            senders: Arc::new(std::sync::Mutex::new(HashMap::new())),
            pre_cancelled: Arc::new(std::sync::Mutex::new(HashMap::new())),
        }
    }

    fn prune_pre_cancelled(map: &mut HashMap<String, std::time::Instant>) {
        let now = std::time::Instant::now();
        map.retain(|_, ts| now.saturating_duration_since(*ts) < PRE_CANCEL_TTL);
    }

    /// Register a new cancellation channel for `instance_id`.
    ///
    /// Returns the receiver that the processor should watch along with a
    /// RAII `BatchCancelGuard` that removes the registration automatically on drop.
    pub async fn register(&self, instance_id: &str) -> (watch::Receiver<bool>, BatchCancelGuard) {
        let already_cancelled = self
            .pre_cancelled
            .lock()
            .map(|mut map| {
                Self::prune_pre_cancelled(&mut map);
                map.remove(instance_id).is_some()
            })
            .unwrap_or(false);

        if let Ok(mut senders) = self.senders.lock() {
            if let Some(existing_tx) = senders.get(instance_id)
                && Arc::strong_count(existing_tx) > 1
            {
                if already_cancelled {
                    let _ = existing_tx.send(true);
                }
                let rx = existing_tx.subscribe();
                let guard = BatchCancelGuard {
                    senders: Arc::clone(&self.senders),
                    instance_id: Some(instance_id.to_string()),
                    sender: existing_tx.clone(),
                };
                return (rx, guard);
            }
            let (tx, rx) = watch::channel(already_cancelled);
            let tx = Arc::new(tx);
            senders.insert(instance_id.to_string(), tx.clone());
            let guard = BatchCancelGuard {
                senders: Arc::clone(&self.senders),
                instance_id: Some(instance_id.to_string()),
                sender: tx,
            };
            (rx, guard)
        } else {
            let (tx, rx) = watch::channel(already_cancelled);
            (
                rx,
                BatchCancelGuard {
                    senders: Arc::clone(&self.senders),
                    instance_id: Some(instance_id.to_string()),
                    sender: Arc::new(tx),
                },
            )
        }
    }

    /// Send the cancellation signal for `instance_id`.
    ///
    /// Returns `true` if a live registration was found, `false` otherwise.
    /// When no live registration exists yet, records a short-lived tombstone so a
    /// racing `register(instance_id)` call starts in the cancelled state.
    pub async fn cancel(&self, instance_id: &str) -> bool {
        let senders = self.senders.lock().ok();
        if let Some(senders) = senders
            && let Some(tx) = senders.get(instance_id)
        {
            let _ = tx.send(true);
            true
        } else {
            if !instance_id.trim().is_empty()
                && let Ok(mut pre) = self.pre_cancelled.lock()
            {
                Self::prune_pre_cancelled(&mut pre);
                pre.insert(instance_id.to_string(), std::time::Instant::now());
            }
            false
        }
    }

    /// Remove the registration for `instance_id` once the task has finished
    /// (either normally or by cancellation).
    #[cfg(test)]
    pub async fn remove(&self, instance_id: &str) {
        if let Ok(mut senders) = self.senders.lock() {
            senders.remove(instance_id);
        }
    }

    pub async fn has_active_tasks(&self) -> bool {
        self.senders.lock().map(|s| !s.is_empty()).unwrap_or(false)
    }
}

#[derive(Clone)]
pub struct AsrState {
    pub(crate) recognizer_pool: RecognizerPool,
    pub(crate) registry: LocalAsrRegistry,
    pub(crate) metrics: AsrMetricsStore,
    pub(crate) live_coordinator: Arc<LiveTranscriptionCoordinator>,
    pub(crate) batch_cancel: Arc<BatchCancelRegistry>,
    external_sources: Arc<Mutex<HashMap<String, ExternalSourceState>>>,
    next_external_generation: Arc<AtomicU64>,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalLiveSource {
    pub source_token: String,
    pub source_id: String,
    pub source_generation: u64,
    pub source_cursor: u64,
}

struct ExternalSourceState {
    source: sona_application::live_transcription::LiveSourceEpoch,
    sequence: u64,
    sample_cursor: u64,
}

impl Default for AsrState {
    fn default() -> Self {
        Self::new()
    }
}

impl AsrState {
    pub fn new() -> Self {
        let recognizer_pool = RecognizerPool::new();
        let registry = local_asr_registry(recognizer_pool.clone());
        let factory =
            create_desktop_streaming_asr_factory(registry.clone(), recognizer_pool.clone());
        Self {
            recognizer_pool,
            registry,
            metrics: new_metrics_store(),
            live_coordinator: Arc::new(factory.coordinator()),
            batch_cancel: Arc::new(BatchCancelRegistry::default()),
            external_sources: Arc::new(Mutex::new(HashMap::new())),
            next_external_generation: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn recognizer_pool(&self) -> RecognizerPool {
        self.recognizer_pool.clone()
    }

    pub(crate) fn metrics_store(&self) -> AsrMetricsStore {
        self.metrics.clone()
    }

    pub(crate) fn live_coordinator(&self) -> &LiveTranscriptionCoordinator {
        &self.live_coordinator
    }

    pub(crate) async fn create_external_source(&self) -> ExternalLiveSource {
        let generation = self
            .next_external_generation
            .fetch_add(1, Ordering::Relaxed);
        let token = uuid::Uuid::new_v4().to_string();
        let source = sona_application::live_transcription::LiveSourceEpoch::new(
            format!("external-source-{generation}"),
            generation,
        );
        self.external_sources.lock().await.insert(
            token.clone(),
            ExternalSourceState {
                source: source.clone(),
                sequence: 0,
                sample_cursor: 0,
            },
        );
        ExternalLiveSource {
            source_token: token,
            source_id: source.source_id,
            source_generation: source.generation,
            source_cursor: 0,
        }
    }

    pub(crate) async fn external_source(
        &self,
        token: &str,
    ) -> Option<(sona_application::live_transcription::LiveSourceEpoch, u64)> {
        self.external_sources
            .lock()
            .await
            .get(token)
            .map(|source| (source.source.clone(), source.sample_cursor))
    }

    pub(crate) async fn next_external_frame(
        &self,
        token: &str,
        samples: Vec<f32>,
    ) -> Option<(
        sona_application::live_transcription::LiveSourceEpoch,
        sona_core::ports::asr::AsrAudioFrame,
    )> {
        let mut sources = self.external_sources.lock().await;
        let source = sources.get_mut(token)?;
        source.sequence = source.sequence.saturating_add(1);
        let frame = sona_core::ports::asr::AsrAudioFrame::new(
            source.sequence,
            source.sample_cursor,
            samples,
        );
        source.sample_cursor = frame.end_sample();
        Some((source.source.clone(), frame))
    }

    pub(crate) async fn remove_external_source(
        &self,
        token: &str,
    ) -> Option<sona_application::live_transcription::LiveSourceEpoch> {
        self.external_sources
            .lock()
            .await
            .remove(token)
            .map(|source| source.source)
    }

    pub async fn record_model_load_metric(&self, metric: AsrModelLoadMetric) {
        set_model_load_metric(&self.metrics, metric);
    }

    pub async fn record_live_inference_metric(&self, metric: AsrInferenceMetric) {
        set_live_inference_metric(&self.metrics, metric);
    }

    pub async fn record_batch_inference_metric(&self, metric: AsrInferenceMetric) {
        set_batch_inference_metric(&self.metrics, metric);
    }

    pub async fn metrics_snapshot(&self) -> AsrRuntimeMetricsSnapshot {
        snapshot_metrics(&self.metrics)
    }

    pub async fn is_busy(&self) -> bool {
        if self.live_coordinator.is_active().await {
            return true;
        }
        if self.batch_cancel.has_active_tasks().await {
            return true;
        }
        false
    }

    pub async fn prune_idle_model_caches(&self) {
        self.recognizer_pool.prune_all_idle().await;
        sona_llama_cpp::prune_idle_llama_models();
        sona_llama_cpp::prune_idle_llm_models();
    }

    pub async fn clear_model_caches(&self) {
        self.recognizer_pool.clear().await;
        sona_llama_cpp::clear_all_llama_models();
        sona_llama_cpp::clear_all_llm_models();
    }

    pub async fn has_active_cuda_models(&self) -> bool {
        self.recognizer_pool.has_active_cuda_recognizer().await
            || sona_sherpa_onnx::batch::has_active_cuda_offline_model()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn batch_cancel_registry_registers_and_cancels() {
        let registry = BatchCancelRegistry::new();
        assert!(!registry.has_active_tasks().await);

        let (rx, guard) = registry.register("task-1").await;
        assert!(registry.has_active_tasks().await);
        assert_eq!(guard.instance_id(), Some("task-1"));
        assert!(!*rx.borrow());

        let cancelled = registry.cancel("task-1").await;
        assert!(cancelled);
        assert!(*rx.borrow());

        drop(guard);
        assert!(!registry.has_active_tasks().await);
    }

    #[tokio::test]
    async fn batch_cancel_guard_removes_on_drop_without_explicit_remove() {
        let registry = BatchCancelRegistry::new();
        assert!(!registry.has_active_tasks().await);

        {
            let (_rx, guard) = registry.register("task-drop").await;
            assert!(registry.has_active_tasks().await);
            assert_eq!(guard.instance_id(), Some("task-drop"));
        }
        // Guard dropped here, registration should be cleaned up
        assert!(!registry.has_active_tasks().await);
    }

    #[tokio::test]
    async fn batch_cancel_manual_remove_before_guard_drop_is_safe() {
        let registry = BatchCancelRegistry::new();
        let (_rx, guard) = registry.register("task-manual").await;
        assert!(registry.has_active_tasks().await);

        registry.remove("task-manual").await;
        assert!(!registry.has_active_tasks().await);

        // Dropping guard after manual remove does not panic or resurrect entry
        drop(guard);
        assert!(!registry.has_active_tasks().await);
    }

    #[tokio::test]
    async fn dropping_superseded_batch_guard_preserves_new_registration() {
        let registry = BatchCancelRegistry::new();
        let (_old_rx, old_guard) = registry.register("shared-id").await;
        let (_new_rx, new_guard) = registry.register("shared-id").await;

        drop(old_guard);
        assert!(registry.has_active_tasks().await);
        assert!(registry.cancel("shared-id").await);
        drop(new_guard);
        assert!(!registry.has_active_tasks().await);
    }

    #[tokio::test]
    async fn pre_spawn_cancellation_is_observed_by_worker_re_registration() {
        let registry = BatchCancelRegistry::new();
        let (_pre_rx, pre_guard) = registry.register("task-race").await;

        assert!(registry.cancel("task-race").await);

        let (worker_rx, worker_guard) = registry.register("task-race").await;
        assert!(*worker_rx.borrow());

        drop(pre_guard);
        assert!(registry.has_active_tasks().await);
        drop(worker_guard);
        assert!(!registry.has_active_tasks().await);
    }

    #[tokio::test]
    async fn cancel_before_register_is_preserved_via_tombstone() {
        let registry = BatchCancelRegistry::new();
        assert!(!registry.cancel("media-resolve-race").await);

        let (rx, guard) = registry.register("media-resolve-race").await;
        assert!(
            *rx.borrow(),
            "registration following an earlier cancel must start cancelled"
        );
        drop(guard);
        assert!(!registry.has_active_tasks().await);
    }
}
