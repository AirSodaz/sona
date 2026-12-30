use super::factory::create_desktop_streaming_asr_factory;
use super::local_asr_registry;
use super::metrics::{
    AsrInferenceMetric, AsrMetricsStore, AsrModelLoadMetric, AsrRuntimeMetricsSnapshot,
    new_metrics_store, set_batch_inference_metric, set_live_inference_metric,
    set_model_load_metric, snapshot_metrics,
};
use sona_application::live_transcription::LiveTranscriptionCoordinator;
use sona_application::local_asr::{IdleResourcePruner, LocalAsrRegistry};
use sona_core::runtime::model_memory::EvictedModelSummary;
use sona_sherpa_onnx::runtime::RecognizerPool;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::{Mutex, watch};

#[derive(Default)]
struct BatchCancelState {
    senders: HashMap<String, Arc<watch::Sender<bool>>>,
    pre_cancelled: HashMap<String, std::time::Instant>,
}

pub(crate) struct BatchCancelGuard {
    state: Arc<std::sync::Mutex<BatchCancelState>>,
    instance_id: Option<String>,
    sender: Option<Arc<watch::Sender<bool>>>,
}

impl BatchCancelGuard {
    #[cfg(test)]
    pub fn instance_id(&self) -> Option<&str> {
        self.instance_id.as_deref()
    }
}

impl Drop for BatchCancelGuard {
    fn drop(&mut self) {
        let Some(id) = self.instance_id.take() else {
            return;
        };
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        // Release this guard's reference before unlocking, even if two guards drop together.
        let Some(sender) = self.sender.take() else {
            return;
        };
        if Arc::strong_count(&sender) == 2
            && state
                .senders
                .get(&id)
                .is_some_and(|tx| Arc::ptr_eq(tx, &sender))
        {
            state.senders.remove(&id);
        }
    }
}

#[derive(Default, Clone)]
pub(crate) struct BatchCancelRegistry {
    state: Arc<std::sync::Mutex<BatchCancelState>>,
}

const PRE_CANCEL_TTL: std::time::Duration = std::time::Duration::from_secs(120);

impl BatchCancelRegistry {
    #[cfg(test)]
    pub fn new() -> Self {
        Self::default()
    }

    fn prune_pre_cancelled(map: &mut HashMap<String, std::time::Instant>) {
        let now = std::time::Instant::now();
        map.retain(|_, ts| now.saturating_duration_since(*ts) < PRE_CANCEL_TTL);
    }

    /// Consume an early cancellation and publish the sender in one critical section.
    pub async fn register(&self, instance_id: &str) -> (watch::Receiver<bool>, BatchCancelGuard) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        Self::prune_pre_cancelled(&mut state.pre_cancelled);
        let cancelled = state.pre_cancelled.remove(instance_id).is_some();
        let sender = state
            .senders
            .entry(instance_id.to_string())
            .or_insert_with(|| Arc::new(watch::channel(cancelled).0))
            .clone();
        (
            sender.subscribe(),
            BatchCancelGuard {
                state: Arc::clone(&self.state),
                instance_id: Some(instance_id.to_string()),
                sender: Some(sender),
            },
        )
    }

    pub async fn cancel(&self, instance_id: &str) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = state.senders.get(instance_id) {
            tx.send_replace(true);
            true
        } else {
            if !instance_id.trim().is_empty() {
                Self::prune_pre_cancelled(&mut state.pre_cancelled);
                state
                    .pre_cancelled
                    .insert(instance_id.to_string(), std::time::Instant::now());
            }
            false
        }
    }

    #[cfg(test)]
    pub async fn remove(&self, instance_id: &str) {
        self.state.lock().unwrap().senders.remove(instance_id);
    }

    pub async fn has_active_tasks(&self) -> bool {
        !self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .senders
            .is_empty()
    }
}

#[derive(Clone)]
pub struct AsrState {
    pub(crate) recognizer_pool: RecognizerPool,
    pub(crate) registry: LocalAsrRegistry,
    pub(crate) metrics: AsrMetricsStore,
    pub(crate) live_coordinator: Arc<LiveTranscriptionCoordinator>,
    pub(crate) batch_cancel: Arc<BatchCancelRegistry>,
    live_asr_resident: Arc<AtomicBool>,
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
            live_asr_resident: Arc::new(AtomicBool::new(true)),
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

    pub fn set_live_asr_resident(&self, keep_resident: bool) -> bool {
        let previous = self.live_asr_resident.swap(keep_resident, Ordering::AcqRel);
        self.registry.set_live_residency(keep_resident);
        previous
    }

    pub fn is_live_asr_resident(&self) -> bool {
        self.live_asr_resident.load(Ordering::Acquire)
    }

    pub async fn clear_prepared_live_leases(&self) {
        self.registry.clear_prepared_live_leases().await;
    }

    pub async fn prune_idle_model_caches(&self) {
        self.registry.prune_idle_resources().await;
        sona_llama_cpp::prune_idle_llm_models();
    }

    /// Prunes unleased idle ASR and auxiliary caches (Sherpa live pool entries,
    /// Sherpa offline/punct/aligner/speaker, llama.cpp ASR, VAD) according to `max_idle`.
    /// Models held by active tasks or live-prepared leases keep `Arc::strong_count > 1`
    /// and are retained automatically.
    pub async fn prune_idle_batch_models_with_policy(
        &self,
        max_idle: Option<Duration>,
    ) -> Vec<EvictedModelSummary> {
        // First evict unleased (`strong_count <= 1`) entries from `recognizer_pool` that satisfy
        // `max_idle` (live-prepared models hold `strong_count >= 2` and stay intact) so any
        // released `SharedOfflineRecognizer` drops its Arc before we prune `OFFLINE_RECOGNIZER_CACHE`.
        let mut evicted = self
            .recognizer_pool
            .prune_unleased_entries_with_summaries(max_idle)
            .await;
        let batch_evicted = tokio::task::spawn_blocking(move || {
            let mut batch_evicted = sona_sherpa_onnx::prune_idle_batch_caches_with_policy(max_idle);
            batch_evicted.extend(sona_llama_cpp::prune_idle_llama_models_with_policy(
                max_idle,
            ));
            batch_evicted.extend(sona_vad::prune_idle_sessions_with_policy(max_idle));
            batch_evicted
        })
        .await
        .unwrap_or_default();
        evicted.extend(batch_evicted);
        evicted
    }

    pub async fn clear_model_caches(&self) {
        self.registry.clear_prepared_live_leases().await;
        self.recognizer_pool.clear().await;
        sona_llama_cpp::clear_all_llama_models();
        sona_llama_cpp::clear_all_llm_models();
        sona_vad::clear_session_cache();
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

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancellation_racing_registration_is_never_lost() {
        let registry = BatchCancelRegistry::new();
        for i in 0..100 {
            let id = format!("race-{i}");
            let peer = registry.clone();
            let task_id = id.clone();
            let cancel = tokio::spawn(async move { peer.cancel(&task_id).await });
            let (rx, guard) = registry.register(&id).await;
            cancel.await.unwrap();
            assert!(*rx.borrow());
            drop(guard);
        }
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
