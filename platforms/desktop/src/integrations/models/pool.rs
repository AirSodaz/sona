use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use parking_lot::{Condvar, Mutex, RwLock};
use sona_core::ports::llm::{LlmPortError, LlmPortErrorKind};
use sona_core::ports::translation::{
    TranslationEngineKind, TranslationEnginePort, TranslationPortError,
};
use sona_core::runtime::model_memory::{
    EvictedModelSummary, LoadedModelGuard, ModelFamily, ModelMemoryEstimationHint,
    ModelMemoryPurgeResult, ModelMemoryRegistry, RegisteredModelSpec, llama_gpu_offload_ratio,
    path_size_mb,
};
use sona_llama_cpp::llama_cpp_2::llama_backend::LlamaBackend;
use sona_llama_cpp::llama_cpp_2::model::LlamaModel;
use sona_llama_cpp::{
    LlamaGpuBackend, LlamaModelHandle, LlamaModelProvider,
    effective_llama_execution_provider_for_backend, load_llama_model,
};
use sona_translation_onnx::OnnxNmtAdapter;
use sona_translation_onnx::model::{OnnxCacheMode, resolve_onnx_cache_mode};
use tokio::sync::Notify;

pub const DEFAULT_IDLE_TTL_SECS: u64 = 300;
pub const DEFAULT_MAX_IDLE_LLM: usize = 1;
pub const DEFAULT_MAX_IDLE_NMT: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelReleaseMode {
    Immediate,
    Standard,
    Never,
}

impl From<&str> for ModelReleaseMode {
    fn from(s: &str) -> Self {
        if s.eq_ignore_ascii_case("immediate") {
            ModelReleaseMode::Immediate
        } else if s.eq_ignore_ascii_case("never") {
            ModelReleaseMode::Never
        } else {
            ModelReleaseMode::Standard
        }
    }
}

pub struct ModelEntry<T> {
    pub id: String,
    pub instance: Arc<T>,
    pub active_leases: Arc<AtomicUsize>,
    pub last_used_at: Arc<Mutex<Instant>>,
    pub is_switched_out: Arc<AtomicBool>,
    // Field order matters: `instance` drops before `_memory_guard` unregisters.
    pub _memory_guard: LoadedModelGuard,
}

pub struct ModelLease<T: Send + Sync + 'static> {
    model: Arc<T>,
    active_leases: Arc<AtomicUsize>,
    last_used_at: Arc<Mutex<Instant>>,
    is_switched_out: Arc<AtomicBool>,
    reaper_notify: Arc<Notify>,
    release_mode: Arc<RwLock<ModelReleaseMode>>,
}

impl<T: Send + Sync + 'static> ModelLease<T> {
    pub fn model_arc(&self) -> Arc<T> {
        Arc::clone(&self.model)
    }
}

impl<T: Send + Sync + 'static> Deref for ModelLease<T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        &self.model
    }
}

#[async_trait]
impl TranslationEnginePort for ModelLease<OnnxNmtAdapter> {
    async fn translate(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<String, TranslationPortError> {
        self.model.translate(text, source_lang, target_lang).await
    }

    fn engine_kind(&self) -> TranslationEngineKind {
        TranslationEngineKind::OnnxNmt
    }
}

impl<T: Send + Sync + 'static> Drop for ModelLease<T> {
    fn drop(&mut self) {
        let prev = self.active_leases.fetch_sub(1, Ordering::SeqCst);
        if prev == 1 {
            *self.last_used_at.lock() = Instant::now();
            let mode = *self.release_mode.read();
            if self.is_switched_out.load(Ordering::Relaxed) || mode == ModelReleaseMode::Immediate {
                self.reaper_notify.notify_one();
            }
        }
    }
}

pub type PoolGpuAccelerationProvider = Arc<dyn Fn() -> Option<String> + Send + Sync>;
pub type ExternalIdleModelPruner = Arc<
    dyn Fn(Option<Duration>) -> Pin<Box<dyn Future<Output = Vec<EvictedModelSummary>> + Send>>
        + Send
        + Sync,
>;
pub type AsrBusyChecker = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

type LlamaCacheKey = (PathBuf, LlamaGpuBackend, u32);
type OnnxCacheKey = (String, String, OnnxCacheMode);
type OnnxLoadingNotifier = (Mutex<HashSet<OnnxCacheKey>>, Condvar);

#[derive(Default)]
struct LivePrepareHandoffState {
    in_flight: usize,
    grace_by_key: HashMap<String, VecDeque<Instant>>,
}

impl LivePrepareHandoffState {
    fn prune_expired(&mut self, now: Instant) {
        self.grace_by_key.retain(|_, deadlines| {
            deadlines.retain(|until| now < *until);
            !deadlines.is_empty()
        });
    }
}

/// RAII guard protecting a `prepare_live_transcription` -> `start_*_live_transcription`
/// transition from `Immediate` / Game-Mode eviction when live residency is disabled.
///
/// While held, `in_flight > 0` suppresses immediate external ASR eviction for the full
/// duration of model loading. Call [`Self::finish_ok`] to arm a short post-prepare grace
/// window scoped to this guard's request key (supporting concurrent prepares for the same
/// key); dropping without calling `finish_ok` (error or cancellation) decrements `in_flight`
/// without clobbering any overlapping prepare's grace window.
pub struct LivePrepareHandoffGuard {
    state: Arc<Mutex<LivePrepareHandoffState>>,
    key: String,
    finished: bool,
}

impl LivePrepareHandoffGuard {
    pub fn finish_ok(mut self, grace: Duration) {
        self.finished = true;
        let now = Instant::now();
        let mut state = self.state.lock();
        state.in_flight = state.in_flight.saturating_sub(1);
        state.prune_expired(now);
        let deadline = now + grace;
        state
            .grace_by_key
            .entry(self.key.clone())
            .or_default()
            .push_back(deadline);
    }
}

impl Drop for LivePrepareHandoffGuard {
    fn drop(&mut self) {
        if !self.finished {
            let mut state = self.state.lock();
            state.in_flight = state.in_flight.saturating_sub(1);
        }
    }
}

pub struct LocalModelPool {
    llama_models: Mutex<HashMap<LlamaCacheKey, Arc<ModelEntry<LlamaModel>>>>,
    onnx_models: Mutex<HashMap<OnnxCacheKey, Arc<ModelEntry<OnnxNmtAdapter>>>>,
    llama_in_flight: Arc<Mutex<HashSet<String>>>,
    llama_notify: Arc<Notify>,
    onnx_loading: Arc<OnnxLoadingNotifier>,
    reaper_notify: Arc<Notify>,
    release_mode: Arc<RwLock<ModelReleaseMode>>,
    gpu_acceleration_provider: RwLock<Option<PoolGpuAccelerationProvider>>,
    external_idle_pruner: RwLock<Option<ExternalIdleModelPruner>>,
    asr_busy_checker: RwLock<Option<AsrBusyChecker>>,
    batch_queue_active: AtomicBool,
    live_prepare_handoff: Arc<Mutex<LivePrepareHandoffState>>,
    game_mode_enabled: Arc<AtomicBool>,
    game_mode_processes: Arc<RwLock<HashSet<String>>>,
    idle_ttl: RwLock<Duration>,
    max_idle_llm_count: usize,
    max_idle_nmt_count: usize,
    shutdown: Arc<AtomicBool>,
}

impl Default for LocalModelPool {
    fn default() -> Self {
        Self {
            llama_models: Mutex::new(HashMap::new()),
            onnx_models: Mutex::new(HashMap::new()),
            llama_in_flight: Arc::new(Mutex::new(HashSet::new())),
            llama_notify: Arc::new(Notify::new()),
            onnx_loading: Arc::new((Mutex::new(HashSet::new()), Condvar::new())),
            reaper_notify: Arc::new(Notify::new()),
            release_mode: Arc::new(RwLock::new(ModelReleaseMode::Standard)),
            gpu_acceleration_provider: RwLock::new(None),
            external_idle_pruner: RwLock::new(None),
            asr_busy_checker: RwLock::new(None),
            batch_queue_active: AtomicBool::new(false),
            live_prepare_handoff: Arc::new(Mutex::new(LivePrepareHandoffState::default())),
            game_mode_enabled: Arc::new(AtomicBool::new(false)),
            game_mode_processes: Arc::new(RwLock::new(HashSet::new())),
            idle_ttl: RwLock::new(Duration::from_secs(DEFAULT_IDLE_TTL_SECS)),
            max_idle_llm_count: DEFAULT_MAX_IDLE_LLM,
            max_idle_nmt_count: DEFAULT_MAX_IDLE_NMT,
            shutdown: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl LocalModelPool {
    pub fn set_gpu_acceleration_provider(&self, provider: Option<PoolGpuAccelerationProvider>) {
        *self.gpu_acceleration_provider.write() = provider;
    }

    pub fn set_external_idle_pruner(&self, pruner: Option<ExternalIdleModelPruner>) {
        *self.external_idle_pruner.write() = pruner;
    }

    pub fn set_asr_busy_checker(&self, checker: Option<AsrBusyChecker>) {
        *self.asr_busy_checker.write() = checker;
    }

    pub fn set_batch_queue_active(&self, active: bool) {
        let was_active = self.batch_queue_active.swap(active, Ordering::SeqCst);
        if was_active && !active {
            self.reaper_notify.notify_one();
        }
    }

    pub fn is_batch_queue_active(&self) -> bool {
        self.batch_queue_active.load(Ordering::SeqCst)
    }

    /// Begins an in-flight live prepare handoff guard, suppressing `Immediate`/Game-Mode
    /// eviction for the entire duration of model loading and (after [`LivePrepareHandoffGuard::finish_ok`])
    /// for a short handoff grace window until `start_*_live_transcription` acquires the session.
    pub fn begin_live_prepare_handoff(&self) -> LivePrepareHandoffGuard {
        self.begin_live_prepare_handoff_for(String::new())
    }

    pub fn begin_live_prepare_handoff_for(&self, key: String) -> LivePrepareHandoffGuard {
        let mut state = self.live_prepare_handoff.lock();
        state.prune_expired(Instant::now());
        state.in_flight = state.in_flight.saturating_add(1);
        LivePrepareHandoffGuard {
            state: Arc::clone(&self.live_prepare_handoff),
            key,
            finished: false,
        }
    }

    pub fn clear_live_prepare_handoff(&self) {
        self.live_prepare_handoff.lock().grace_by_key.clear();
    }

    pub fn clear_live_prepare_handoff_for(&self, key: &str) {
        let mut state = self.live_prepare_handoff.lock();
        state.prune_expired(Instant::now());
        if let Some(deadlines) = state.grace_by_key.get_mut(key) {
            deadlines.pop_front();
            if deadlines.is_empty() {
                state.grace_by_key.remove(key);
            }
        }
    }

    fn has_active_live_prepare_handoff(&self) -> bool {
        let mut state = self.live_prepare_handoff.lock();
        state.prune_expired(Instant::now());
        if state.in_flight > 0 {
            return true;
        }
        !state.grace_by_key.is_empty()
    }

    async fn check_asr_busy(&self) -> bool {
        let checker = self.asr_busy_checker.read().clone();
        match checker {
            Some(checker) => checker().await,
            None => false,
        }
    }

    async fn prune_external_idle(&self, max_idle: Option<Duration>) -> Vec<EvictedModelSummary> {
        let pruner = self.external_idle_pruner.read().clone();
        match pruner {
            Some(pruner) => pruner(max_idle).await,
            None => Vec::new(),
        }
    }

    pub fn has_active_cuda_llama_models(&self) -> bool {
        self.llama_models
            .lock()
            .keys()
            .any(|(_, gpu_backend, _)| *gpu_backend == LlamaGpuBackend::Cuda)
    }

    pub fn has_active_cuda_onnx_models(&self) -> bool {
        self.onnx_models
            .lock()
            .values()
            .any(|entry| entry.instance.execution_provider() == "cuda")
    }

    fn configured_gpu_acceleration(&self) -> Option<String> {
        self.gpu_acceleration_provider
            .read()
            .as_ref()
            .and_then(|provider| provider())
    }
    pub fn new() -> Arc<Self> {
        let pool = Arc::new(Self::default());

        // Spawn background reaper task if a Tokio reactor is active
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let weak_pool = Arc::downgrade(&pool);
            handle.spawn(async move {
                Self::run_reaper_loop(weak_pool).await;
            });
        }

        pool
    }

    pub fn set_release_mode(&self, mode: ModelReleaseMode) {
        *self.release_mode.write() = mode;
        if mode == ModelReleaseMode::Immediate {
            self.reaper_notify.notify_one();
        }
    }

    pub fn release_mode(&self) -> ModelReleaseMode {
        *self.release_mode.read()
    }

    pub fn set_game_mode(&self, enabled: bool, processes: &str) {
        self.game_mode_enabled.store(enabled, Ordering::Relaxed);
        let set: HashSet<String> = processes
            .split([',', '\n', '\r'])
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .flat_map(|s| {
                let stripped = s.strip_suffix(".exe").unwrap_or(&s).to_string();
                vec![s, stripped]
            })
            .collect();
        *self.game_mode_processes.write() = set;
        if enabled {
            self.reaper_notify.notify_one();
        }
    }

    pub fn is_game_mode_enabled(&self) -> bool {
        self.game_mode_enabled.load(Ordering::Relaxed)
    }

    pub fn should_purge_on_task_end(&self) -> bool {
        let mode = *self.release_mode.read();
        mode == ModelReleaseMode::Immediate || self.check_game_mode_foreground()
    }

    pub fn check_game_mode_foreground(&self) -> bool {
        if !self.game_mode_enabled.load(Ordering::Relaxed) {
            return false;
        }
        let list = self.game_mode_processes.read();
        if list.is_empty() {
            return false;
        }
        if let Ok(Some(fg)) = crate::platform::system::get_foreground_window_info() {
            let app = fg.app_name.to_lowercase();
            if list.contains(&app) {
                return true;
            }
            let stripped = app.strip_suffix(".exe").unwrap_or(&app);
            if list.contains(stripped) {
                return true;
            }
        }
        false
    }

    pub fn mark_all_switched_out(&self) {
        {
            let cache = self.llama_models.lock();
            for entry in cache.values() {
                entry.is_switched_out.store(true, Ordering::Relaxed);
            }
        }
        {
            let cache = self.onnx_models.lock();
            for entry in cache.values() {
                entry.is_switched_out.store(true, Ordering::Relaxed);
            }
        }
        self.reaper_notify.notify_one();
    }

    pub fn set_idle_ttl(&self, ttl: Duration) {
        *self.idle_ttl.write() = ttl;
    }

    pub fn idle_ttl(&self) -> Duration {
        *self.idle_ttl.read()
    }

    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
        self.reaper_notify.notify_one();
    }

    // ------------------------------------------------------------------------
    // LLM (LlamaModel) Management
    // ------------------------------------------------------------------------

    pub async fn acquire_llama_model(
        &self,
        backend: &'static LlamaBackend,
        model_path: &Path,
        gpu_backend: LlamaGpuBackend,
        n_gpu_layers: u32,
    ) -> Result<ModelLease<LlamaModel>, LlmPortError> {
        let canonical = model_path.canonicalize().map_err(|error| {
            LlmPortError::new(
                LlmPortErrorKind::Unavailable,
                format!(
                    "Failed to canonicalize local model path '{}': {error}",
                    model_path.display()
                ),
            )
        })?;

        let cache_key = (canonical, gpu_backend, n_gpu_layers);
        let model_entry_id = format!(
            "pool_llm:{}:{}:{}",
            cache_key.0.display(),
            cache_key.1.as_str(),
            cache_key.2
        );
        let in_flight_key = format!(
            "llama:{}:{}:{}",
            cache_key.0.display(),
            cache_key.1.as_str(),
            cache_key.2
        );

        loop {
            // Fast path: check if already loaded
            {
                let cache = self.llama_models.lock();
                if let Some(entry) = cache.get(&cache_key) {
                    entry.active_leases.fetch_add(1, Ordering::SeqCst);
                    entry.is_switched_out.store(false, Ordering::Relaxed);
                    ModelMemoryRegistry::global().touch_model(&entry.id);
                    return Ok(ModelLease {
                        model: Arc::clone(&entry.instance),
                        active_leases: Arc::clone(&entry.active_leases),
                        last_used_at: Arc::clone(&entry.last_used_at),
                        is_switched_out: Arc::clone(&entry.is_switched_out),
                        reaper_notify: Arc::clone(&self.reaper_notify),
                        release_mode: Arc::clone(&self.release_mode),
                    });
                }
            }

            // Single-flight synchronization with pre-registered notification
            let notified = self.llama_notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            let must_wait = {
                let mut in_flight = self.llama_in_flight.lock();
                if !in_flight.contains(&in_flight_key) {
                    in_flight.insert(in_flight_key.clone());
                    false
                } else {
                    true
                }
            };

            if !must_wait {
                break;
            }

            let _ = tokio::time::timeout(Duration::from_secs(5), notified).await;
        }

        struct InFlightGuard {
            set: Arc<Mutex<HashSet<String>>>,
            key: String,
            notify: Arc<Notify>,
        }
        impl Drop for InFlightGuard {
            fn drop(&mut self) {
                self.set.lock().remove(&self.key);
                self.notify.notify_waiters();
            }
        }
        let _guard = InFlightGuard {
            set: Arc::clone(&self.llama_in_flight),
            key: in_flight_key,
            notify: Arc::clone(&self.llama_notify),
        };

        // Evict idle models if capacity exceeded before loading new model
        self.evict_excess_idle_llm().await;

        let registry = ModelMemoryRegistry::global();
        let window = registry.begin_load_window();
        let path_to_load = cache_key.0.clone();
        let model_arc = tokio::task::spawn_blocking(move || {
            // Cancellation must not release the lease while native code is running.
            let _guard =
                (gpu_backend == LlamaGpuBackend::Cuda).then(sona_llama_cpp::begin_cuda_model_load);
            load_llama_model(backend, &path_to_load, gpu_backend, n_gpu_layers).map_err(|error| {
                LlmPortError::new(LlmPortErrorKind::Unavailable, error.to_string())
            })
        })
        .await
        .map_err(|e| LlmPortError::new(LlmPortErrorKind::Unavailable, e.to_string()))??;

        let active_leases = Arc::new(AtomicUsize::new(1));
        let last_used_at = Arc::new(Mutex::new(Instant::now()));
        let is_switched_out = Arc::new(AtomicBool::new(false));
        let file_size_mb = path_size_mb(&cache_key.0);
        let gpu_offload_ratio = llama_gpu_offload_ratio(n_gpu_layers, model_arc.n_layer());
        let exec_provider =
            effective_llama_execution_provider_for_backend(n_gpu_layers, gpu_backend);
        let measured = registry.finish_load_window(
            window,
            &ModelMemoryEstimationHint {
                execution_provider: exec_provider.to_string(),
                uses_mmap: true,
                file_size_mb,
                kv_cache_estimate_mb: Some(256.0),
                gpu_offload_ratio: Some(gpu_offload_ratio),
            },
        );
        let memory_guard = registry.register_model(RegisteredModelSpec {
            id: model_entry_id.clone(),
            family: ModelFamily::LocalLlm,
            display_name: cache_key
                .0
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Local LLM")
                .to_string(),
            model_path: cache_key.0.to_string_lossy().into_owned(),
            execution_provider: exec_provider.to_string(),
            uses_mmap: true,
            file_size_mb,
            ram_delta_mb: measured.ram_delta_mb,
            vram_delta_mb: measured.vram_delta_mb,
            estimated_ram_mb: measured.estimated_ram_mb,
            estimated_vram_mb: measured.estimated_vram_mb,
            attribution_confidence: measured.attribution_confidence,
            active_leases: Some(Arc::downgrade(&active_leases)),
            lease_counter: None,
            default_leases: 1,
        });

        let entry = Arc::new(ModelEntry {
            id: model_entry_id,
            instance: Arc::clone(&model_arc),
            active_leases: Arc::clone(&active_leases),
            last_used_at: Arc::clone(&last_used_at),
            is_switched_out: Arc::clone(&is_switched_out),
            _memory_guard: memory_guard,
        });

        {
            let mut cache = self.llama_models.lock();
            cache.insert(cache_key, entry);
        }

        Ok(ModelLease {
            model: model_arc,
            active_leases,
            last_used_at,
            is_switched_out,
            reaper_notify: Arc::clone(&self.reaper_notify),
            release_mode: Arc::clone(&self.release_mode),
        })
    }

    async fn evict_excess_idle_llm(&self) {
        let to_drop = {
            let mut cache = self.llama_models.lock();
            let mut idle_keys: Vec<(LlamaCacheKey, Instant)> = cache
                .iter()
                .filter(|(_, entry)| entry.active_leases.load(Ordering::Relaxed) == 0)
                .map(|(k, entry)| (k.clone(), *entry.last_used_at.lock()))
                .collect();

            if idle_keys.len() >= self.max_idle_llm_count {
                idle_keys.sort_by_key(|(_, t)| *t);
                let excess = idle_keys.len() - self.max_idle_llm_count + 1;
                let mut dropped = Vec::new();
                for (k, _) in idle_keys.into_iter().take(excess) {
                    if let Some(entry) = cache.remove(&k) {
                        dropped.push(entry);
                    }
                }
                dropped
            } else {
                Vec::new()
            }
        };

        if !to_drop.is_empty() {
            tokio::task::spawn_blocking(move || {
                drop(to_drop);
            })
            .await
            .ok();
        }
    }

    // ------------------------------------------------------------------------
    // ONNX NMT Management
    // ------------------------------------------------------------------------

    pub fn acquire_onnx_model(
        &self,
        source_lang: &str,
        target_lang: &str,
        models_dir: &Path,
    ) -> Result<ModelLease<OnnxNmtAdapter>, TranslationPortError> {
        let src = crate::integrations::translation::normalize_language_code(source_lang);
        let tgt = crate::integrations::translation::normalize_language_code(target_lang);
        let configured_gpu = self.configured_gpu_acceleration();
        let cache_mode = resolve_onnx_cache_mode(configured_gpu.as_deref());
        let use_cuda = matches!(
            cache_mode,
            OnnxCacheMode::ExplicitCuda { .. } | OnnxCacheMode::Auto { try_cuda: true, .. }
        );
        let requested_mode = match cache_mode {
            OnnxCacheMode::ExplicitCuda { .. } => "cuda".to_string(),
            OnnxCacheMode::Auto { .. } => "auto".to_string(),
            OnnxCacheMode::CpuOnly => "cpu".to_string(),
        };
        let cache_key = (src.to_string(), tgt.to_string(), cache_mode);

        // Fast path: check if already loaded
        {
            let cache = self.onnx_models.lock();
            if let Some(entry) = cache.get(&cache_key) {
                entry.active_leases.fetch_add(1, Ordering::SeqCst);
                entry.is_switched_out.store(false, Ordering::Relaxed);
                ModelMemoryRegistry::global().touch_model(&entry.id);
                return Ok(ModelLease {
                    model: Arc::clone(&entry.instance),
                    active_leases: Arc::clone(&entry.active_leases),
                    last_used_at: Arc::clone(&entry.last_used_at),
                    is_switched_out: Arc::clone(&entry.is_switched_out),
                    reaper_notify: Arc::clone(&self.reaper_notify),
                    release_mode: Arc::clone(&self.release_mode),
                });
            }
        }

        // Single-flight synchronization with Condvar
        let (lock, cvar) = &*self.onnx_loading;
        let mut in_flight = lock.lock();
        loop {
            {
                let cache = self.onnx_models.lock();
                if let Some(entry) = cache.get(&cache_key) {
                    entry.active_leases.fetch_add(1, Ordering::SeqCst);
                    entry.is_switched_out.store(false, Ordering::Relaxed);
                    ModelMemoryRegistry::global().touch_model(&entry.id);
                    return Ok(ModelLease {
                        model: Arc::clone(&entry.instance),
                        active_leases: Arc::clone(&entry.active_leases),
                        last_used_at: Arc::clone(&entry.last_used_at),
                        is_switched_out: Arc::clone(&entry.is_switched_out),
                        reaper_notify: Arc::clone(&self.reaper_notify),
                        release_mode: Arc::clone(&self.release_mode),
                    });
                }
            }

            if in_flight.insert(cache_key.clone()) {
                break;
            }
            cvar.wait(&mut in_flight);
        }
        drop(in_flight);

        struct OnnxInFlightGuard<'a> {
            loading: &'a OnnxLoadingNotifier,
            key: OnnxCacheKey,
        }
        impl<'a> Drop for OnnxInFlightGuard<'a> {
            fn drop(&mut self) {
                let (lock, cvar) = self.loading;
                let mut in_flight = lock.lock();
                in_flight.remove(&self.key);
                cvar.notify_all();
            }
        }
        let _guard = OnnxInFlightGuard {
            loading: &self.onnx_loading,
            key: cache_key.clone(),
        };

        let model_id = format!("opus-mt-{src}-{tgt}");
        let Some(preset) = sona_core::models::preset_models::find_preset_model(&model_id) else {
            return Err(TranslationPortError::invalid_language(format!(
                "No preset translation model found for language pair {src}->{tgt} ({model_id})"
            )));
        };

        let model_dir = preset.resolve_install_path(models_dir);
        if !model_dir.is_dir() {
            return Err(TranslationPortError::model_not_ready(format!(
                "Model directory does not exist: {}",
                model_dir.display()
            )));
        }

        for artifact in &preset.artifacts {
            let file = model_dir.join(&artifact.filename);
            if !file.is_file() {
                return Err(TranslationPortError::model_not_ready(format!(
                    "Missing model file: {}. Please download the model in settings.",
                    file.display()
                )));
            }
        }

        self.evict_excess_idle_onnx_sync();

        let registry = ModelMemoryRegistry::global();
        let window = registry.begin_load_window();
        let adapter = Arc::new(
            OnnxNmtAdapter::new(Some(model_dir.clone()), 2).with_gpu_acceleration(requested_mode),
        );
        adapter.ensure_loaded()?;

        let actual_ep = adapter.execution_provider();
        let actual_use_cuda = actual_ep == "cuda";
        let onnx_entry_id = if use_cuda && !actual_use_cuda {
            format!("pool_nmt:{src}->{tgt}:cpu-fallback")
        } else {
            format!("pool_nmt:{src}->{tgt}:{actual_ep}")
        };

        let active_leases = Arc::new(AtomicUsize::new(1));
        let last_used_at = Arc::new(Mutex::new(Instant::now()));
        let is_switched_out = Arc::new(AtomicBool::new(false));
        let file_size_mb = path_size_mb(&model_dir);
        let measured = registry.finish_load_window(
            window,
            &ModelMemoryEstimationHint {
                execution_provider: actual_ep.to_string(),
                uses_mmap: false,
                file_size_mb,
                kv_cache_estimate_mb: None,
                gpu_offload_ratio: Some(if actual_use_cuda { 1.0 } else { 0.0 }),
            },
        );
        let memory_guard = registry.register_model(RegisteredModelSpec {
            id: onnx_entry_id.clone(),
            family: ModelFamily::OnnxNmt,
            display_name: format!("ONNX NMT ({src}->{tgt})"),
            model_path: model_dir.to_string_lossy().into_owned(),
            execution_provider: actual_ep.to_string(),
            uses_mmap: false,
            file_size_mb,
            ram_delta_mb: measured.ram_delta_mb,
            vram_delta_mb: measured.vram_delta_mb,
            estimated_ram_mb: measured.estimated_ram_mb,
            estimated_vram_mb: measured.estimated_vram_mb,
            attribution_confidence: measured.attribution_confidence,
            active_leases: Some(Arc::downgrade(&active_leases)),
            lease_counter: None,
            default_leases: 1,
        });

        let entry = Arc::new(ModelEntry {
            id: onnx_entry_id,
            instance: Arc::clone(&adapter),
            active_leases: Arc::clone(&active_leases),
            last_used_at: Arc::clone(&last_used_at),
            is_switched_out: Arc::clone(&is_switched_out),
            _memory_guard: memory_guard,
        });

        {
            let mut cache = self.onnx_models.lock();
            cache.insert(cache_key, entry);
        }

        Ok(ModelLease {
            model: adapter,
            active_leases,
            last_used_at,
            is_switched_out,
            reaper_notify: Arc::clone(&self.reaper_notify),
            release_mode: Arc::clone(&self.release_mode),
        })
    }

    fn evict_excess_idle_onnx_sync(&self) {
        let dropped = {
            let mut cache = self.onnx_models.lock();
            let mut idle_keys: Vec<(OnnxCacheKey, Instant)> = cache
                .iter()
                .filter(|(_, entry)| entry.active_leases.load(Ordering::Relaxed) == 0)
                .map(|(k, entry)| (k.clone(), *entry.last_used_at.lock()))
                .collect();

            if idle_keys.len() >= self.max_idle_nmt_count {
                idle_keys.sort_by_key(|(_, t)| *t);
                let excess = idle_keys.len() - self.max_idle_nmt_count + 1;
                let mut dropped = Vec::new();
                for (k, _) in idle_keys.into_iter().take(excess) {
                    if let Some(entry) = cache.remove(&k) {
                        dropped.push(entry);
                    }
                }
                dropped
            } else {
                Vec::new()
            }
        };
        drop(dropped);
    }

    // ------------------------------------------------------------------------
    // Purge & Reaper
    // ------------------------------------------------------------------------

    pub async fn purge_all_idle(&self) -> ModelMemoryPurgeResult {
        let registry = ModelMemoryRegistry::global();
        let before = registry.sample_process_memory();

        let (llm_dropped, onnx_dropped) = {
            let mut llm_cache = self.llama_models.lock();
            let mut onnx_cache = self.onnx_models.lock();

            let mut llm_dropped = Vec::new();
            let mut onnx_dropped = Vec::new();

            llm_cache.retain(|_, entry| {
                if entry.active_leases.load(Ordering::Relaxed) == 0 {
                    llm_dropped.push(Arc::clone(entry));
                    false
                } else {
                    true
                }
            });

            onnx_cache.retain(|_, entry| {
                if entry.active_leases.load(Ordering::Relaxed) == 0 {
                    onnx_dropped.push(Arc::clone(entry));
                    false
                } else {
                    true
                }
            });

            (llm_dropped, onnx_dropped)
        };

        let mut evicted_models: Vec<EvictedModelSummary> = Vec::new();
        for entry in &llm_dropped {
            evicted_models.push(registry.entry_summary_for_id(&entry.id).unwrap_or(
                EvictedModelSummary {
                    id: entry.id.clone(),
                    family: ModelFamily::LocalLlm,
                    display_name: entry.id.clone(),
                    estimated_ram_mb: None,
                    estimated_vram_mb: None,
                },
            ));
        }
        for entry in &onnx_dropped {
            evicted_models.push(registry.entry_summary_for_id(&entry.id).unwrap_or(
                EvictedModelSummary {
                    id: entry.id.clone(),
                    family: ModelFamily::OnnxNmt,
                    display_name: entry.id.clone(),
                    estimated_ram_mb: None,
                    estimated_vram_mb: None,
                },
            ));
        }

        if !llm_dropped.is_empty() || !onnx_dropped.is_empty() {
            tokio::task::spawn_blocking(move || {
                drop(llm_dropped);
                drop(onnx_dropped);
            })
            .await
            .ok();
        }

        let external_evicted = self.prune_external_idle(None).await;
        evicted_models.extend(external_evicted);

        let ram_vals: Vec<f64> = evicted_models
            .iter()
            .filter_map(|m| m.estimated_ram_mb)
            .collect();
        let vram_vals: Vec<f64> = evicted_models
            .iter()
            .filter_map(|m| m.estimated_vram_mb)
            .collect();
        let snapshot = registry.snapshot();
        let after = snapshot.process.clone();

        ModelMemoryPurgeResult {
            evicted_model_count: evicted_models.len(),
            evicted_models,
            estimated_freed_ram_mb: (!ram_vals.is_empty()).then(|| ram_vals.iter().sum::<f64>()),
            estimated_freed_vram_mb: (!vram_vals.is_empty()).then(|| vram_vals.iter().sum::<f64>()),
            before,
            after,
            snapshot,
        }
    }

    /// Purges unleased idle models at the end of a task (Immediate mode / Game Mode).
    ///
    /// Always evicts unleased local LLM and ONNX NMT models, and evicts unleased external
    /// batch ASR caches only when no batch queue or ASR task is active (keeping multi-file
    /// batch queues warm between consecutive files).
    pub async fn purge_idle_on_task_end(&self) {
        let (llm_dropped, onnx_dropped) = {
            let mut llm_cache = self.llama_models.lock();
            let mut onnx_cache = self.onnx_models.lock();

            let mut llm_dropped = Vec::new();
            let mut onnx_dropped = Vec::new();

            llm_cache.retain(|_, entry| {
                if entry.active_leases.load(Ordering::Relaxed) == 0 {
                    llm_dropped.push(Arc::clone(entry));
                    false
                } else {
                    true
                }
            });

            onnx_cache.retain(|_, entry| {
                if entry.active_leases.load(Ordering::Relaxed) == 0 {
                    onnx_dropped.push(Arc::clone(entry));
                    false
                } else {
                    true
                }
            });

            (llm_dropped, onnx_dropped)
        };

        if !llm_dropped.is_empty() || !onnx_dropped.is_empty() {
            tokio::task::spawn_blocking(move || {
                drop(llm_dropped);
                drop(onnx_dropped);
            })
            .await
            .ok();
        }

        if !self.is_batch_queue_active()
            && !self.has_active_live_prepare_handoff()
            && !self.check_asr_busy().await
            && !self.is_batch_queue_active()
            && !self.has_active_live_prepare_handoff()
        {
            let _ = self.prune_external_idle(None).await;
        }
    }

    pub(crate) async fn reap_once(&self) {
        let mode = *self.release_mode.read();
        let ttl = *self.idle_ttl.read();
        let is_game_fg = self.check_game_mode_foreground();
        let suppress_immediate = if mode == ModelReleaseMode::Immediate || is_game_fg {
            self.is_batch_queue_active()
                || self.has_active_live_prepare_handoff()
                || self.check_asr_busy().await
        } else {
            false
        };
        let is_game_fg_effective = is_game_fg && !suppress_immediate;

        let (llm_dropped, onnx_dropped) = {
            let mut llm_cache = self.llama_models.lock();
            let mut onnx_cache = self.onnx_models.lock();

            let mut llm_dropped = Vec::new();
            let mut onnx_dropped = Vec::new();

            llm_cache.retain(|_, entry| {
                if entry.active_leases.load(Ordering::Relaxed) == 0 {
                    let is_switched = entry.is_switched_out.load(Ordering::Relaxed);
                    let elapsed = entry.last_used_at.lock().elapsed();

                    if is_switched
                        || mode == ModelReleaseMode::Immediate
                        || is_game_fg_effective
                        || (mode == ModelReleaseMode::Standard && elapsed >= ttl)
                    {
                        llm_dropped.push(Arc::clone(entry));
                        return false;
                    }
                }
                true
            });

            onnx_cache.retain(|_, entry| {
                if entry.active_leases.load(Ordering::Relaxed) == 0 {
                    let is_switched = entry.is_switched_out.load(Ordering::Relaxed);
                    let elapsed = entry.last_used_at.lock().elapsed();

                    if is_switched
                        || mode == ModelReleaseMode::Immediate
                        || is_game_fg_effective
                        || (mode == ModelReleaseMode::Standard && elapsed >= ttl)
                    {
                        onnx_dropped.push(Arc::clone(entry));
                        return false;
                    }
                }
                true
            });

            (llm_dropped, onnx_dropped)
        };

        if !llm_dropped.is_empty() || !onnx_dropped.is_empty() {
            tokio::task::spawn_blocking(move || {
                drop(llm_dropped);
                drop(onnx_dropped);
            })
            .await
            .ok();
        }

        let external_policy =
            if (mode == ModelReleaseMode::Immediate || is_game_fg) && !suppress_immediate {
                // Re-check right before pruning so a batch queue start or live prepare
                // that began during `check_asr_busy().await` or model drops is respected.
                if self.is_batch_queue_active() || self.has_active_live_prepare_handoff() {
                    None
                } else {
                    Some(None)
                }
            } else if mode == ModelReleaseMode::Standard {
                Some(Some(ttl))
            } else {
                None
            };

        if let Some(max_idle) = external_policy {
            let _ = self.prune_external_idle(max_idle).await;
        }
    }

    async fn run_reaper_loop(weak_pool: std::sync::Weak<Self>) {
        loop {
            let Some(pool) = weak_pool.upgrade() else {
                break;
            };
            if pool.shutdown.load(Ordering::Relaxed) {
                break;
            }
            let reaper_notify = Arc::clone(&pool.reaper_notify);
            drop(pool);

            // Wake every 3 seconds for game mode check or TTL, or immediately when reaper_notify fires
            let _ = tokio::time::timeout(Duration::from_secs(3), reaper_notify.notified()).await;

            let Some(pool) = weak_pool.upgrade() else {
                break;
            };
            if pool.shutdown.load(Ordering::Relaxed) {
                break;
            }

            pool.reap_once().await;
        }
    }
}

#[async_trait]
impl LlamaModelProvider for LocalModelPool {
    async fn acquire_model(
        &self,
        backend: &'static LlamaBackend,
        model_path: &Path,
        gpu_backend: LlamaGpuBackend,
        n_gpu_layers: u32,
    ) -> Result<LlamaModelHandle, LlmPortError> {
        let lease = self
            .acquire_llama_model(backend, model_path, gpu_backend, n_gpu_layers)
            .await?;
        let model = lease.model_arc();
        Ok(LlamaModelHandle::new(model, Some(Arc::new(lease))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_model_release_mode_from_str() {
        assert_eq!(
            ModelReleaseMode::from("immediate"),
            ModelReleaseMode::Immediate
        );
        assert_eq!(
            ModelReleaseMode::from("IMMEDIATE"),
            ModelReleaseMode::Immediate
        );
        assert_eq!(ModelReleaseMode::from("never"), ModelReleaseMode::Never);
        assert_eq!(ModelReleaseMode::from("NEVER"), ModelReleaseMode::Never);
        assert_eq!(
            ModelReleaseMode::from("standard"),
            ModelReleaseMode::Standard
        );
        assert_eq!(
            ModelReleaseMode::from("anything_else"),
            ModelReleaseMode::Standard
        );
    }

    #[tokio::test]
    async fn test_pool_release_mode_and_ttl_config() {
        let pool = LocalModelPool::new();
        assert_eq!(pool.release_mode(), ModelReleaseMode::Standard);
        assert_eq!(pool.idle_ttl(), Duration::from_secs(DEFAULT_IDLE_TTL_SECS));

        pool.set_release_mode(ModelReleaseMode::Immediate);
        assert_eq!(pool.release_mode(), ModelReleaseMode::Immediate);

        pool.set_game_mode(true, "eldenring.exe, cs2.exe\ncyberpunk2077.exe");
        assert!(pool.is_game_mode_enabled());
        {
            let procs = pool.game_mode_processes.read();
            // Both with and without .exe are preserved for cross-platform robustness
            assert!(procs.contains("eldenring.exe"));
            assert!(procs.contains("eldenring"));
            assert!(procs.contains("cs2.exe"));
            assert!(procs.contains("cs2"));
            assert!(procs.contains("cyberpunk2077.exe"));
            assert!(procs.contains("cyberpunk2077"));
        }

        pool.set_idle_ttl(Duration::from_secs(60));
        assert_eq!(pool.idle_ttl(), Duration::from_secs(60));

        pool.shutdown();
    }

    #[tokio::test]
    async fn test_mark_all_switched_out_notifies_reaper() {
        let pool = LocalModelPool::new();
        pool.mark_all_switched_out();
        pool.shutdown();
    }

    #[test]
    fn test_pool_new_outside_tokio_runtime() {
        let pool = LocalModelPool::new();
        assert_eq!(pool.release_mode(), ModelReleaseMode::Standard);
        pool.shutdown();
    }

    #[tokio::test]
    async fn test_purge_all_idle() {
        let pool = LocalModelPool::new();
        pool.purge_all_idle().await;
        pool.shutdown();
    }

    #[tokio::test]
    async fn test_has_active_cuda_onnx_models_reflects_execution_provider() {
        let pool = LocalModelPool::new();
        assert!(!pool.has_active_cuda_onnx_models());

        let registry = ModelMemoryRegistry::global();
        let guard = registry.register_model(RegisteredModelSpec {
            id: "test_pool_nmt:en->zh:cpu-fallback".to_string(),
            family: ModelFamily::OnnxNmt,
            display_name: "ONNX NMT (en->zh)".to_string(),
            model_path: "models/opus-mt-en-zh".to_string(),
            execution_provider: "cpu".to_string(),
            uses_mmap: false,
            file_size_mb: None,
            ram_delta_mb: None,
            vram_delta_mb: None,
            estimated_ram_mb: None,
            estimated_vram_mb: None,
            attribution_confidence:
                sona_core::runtime::model_memory::AttributionConfidence::FileSizeFallback,
            active_leases: None,
            lease_counter: None,
            default_leases: 0,
        });
        let entry = Arc::new(ModelEntry {
            id: "test_pool_nmt:en->zh:cpu-fallback".to_string(),
            instance: Arc::new(OnnxNmtAdapter::new(None, 1)),
            active_leases: Arc::new(AtomicUsize::new(0)),
            last_used_at: Arc::new(Mutex::new(Instant::now())),
            is_switched_out: Arc::new(AtomicBool::new(false)),
            _memory_guard: guard,
        });
        pool.onnx_models.lock().insert(
            (
                "en".to_string(),
                "zh".to_string(),
                OnnxCacheMode::Auto {
                    try_cuda: true,
                    addon_epoch: 1,
                },
            ),
            entry,
        );
        // Even though the cache key requested CUDA preference, the bound EP is CPU.
        assert!(!pool.has_active_cuda_onnx_models());
        pool.shutdown();
    }

    #[tokio::test]
    async fn test_purge_all_idle_merges_external_batch_asr_evictions() {
        let pool = LocalModelPool::new();
        pool.set_external_idle_pruner(Some(Arc::new(|max_idle| {
            assert_eq!(max_idle, None);
            Box::pin(async {
                vec![EvictedModelSummary {
                    id: "asr_offline:demo".to_string(),
                    family: ModelFamily::AsrBatch,
                    display_name: "SenseVoice".to_string(),
                    estimated_ram_mb: Some(512.0),
                    estimated_vram_mb: Some(1024.0),
                }]
            })
        })));

        let result = pool.purge_all_idle().await;
        assert_eq!(result.evicted_model_count, 1);
        assert_eq!(result.evicted_models[0].family, ModelFamily::AsrBatch);
        assert_eq!(result.estimated_freed_ram_mb, Some(512.0));
        assert_eq!(result.estimated_freed_vram_mb, Some(1024.0));
        pool.shutdown();
    }

    #[tokio::test]
    async fn test_reap_once_respects_release_mode_and_batch_queue_active() {
        let pool = Arc::new(LocalModelPool::default());
        let recorded_calls: Arc<Mutex<Vec<Option<Duration>>>> = Arc::new(Mutex::new(Vec::new()));
        let recorded_ref = Arc::clone(&recorded_calls);
        pool.set_external_idle_pruner(Some(Arc::new(move |max_idle| {
            recorded_ref.lock().push(max_idle);
            Box::pin(async { Vec::new() })
        })));

        // Standard mode passes the configured idle TTL.
        pool.set_idle_ttl(Duration::from_secs(120));
        pool.set_release_mode(ModelReleaseMode::Standard);
        pool.reap_once().await;
        assert_eq!(*recorded_calls.lock(), vec![Some(Duration::from_secs(120))]);
        recorded_calls.lock().clear();

        // Immediate mode suppresses external ASR eviction while batch queue is active.
        pool.set_release_mode(ModelReleaseMode::Immediate);
        pool.set_batch_queue_active(true);
        pool.reap_once().await;
        assert!(recorded_calls.lock().is_empty());

        // Once batch queue goes idle, immediate mode triggers immediate external eviction (None).
        pool.set_batch_queue_active(false);
        pool.reap_once().await;
        assert_eq!(*recorded_calls.lock(), vec![None]);
        recorded_calls.lock().clear();

        // Never mode does not auto-prune external ASR models.
        pool.set_release_mode(ModelReleaseMode::Never);
        pool.reap_once().await;
        assert!(recorded_calls.lock().is_empty());
    }

    #[tokio::test]
    async fn test_purge_idle_on_task_end_respects_batch_queue_and_asr_busy() {
        let pool = Arc::new(LocalModelPool::default());
        let recorded_calls: Arc<Mutex<Vec<Option<Duration>>>> = Arc::new(Mutex::new(Vec::new()));
        let recorded_ref = Arc::clone(&recorded_calls);
        pool.set_external_idle_pruner(Some(Arc::new(move |max_idle| {
            recorded_ref.lock().push(max_idle);
            Box::pin(async { Vec::new() })
        })));
        let busy_flag = Arc::new(AtomicBool::new(false));
        let busy_ref = Arc::clone(&busy_flag);
        pool.set_asr_busy_checker(Some(Arc::new(move || {
            let is_busy = busy_ref.load(Ordering::SeqCst);
            Box::pin(async move { is_busy })
        })));

        // While batch queue is active, task-end purge does not evict external batch ASR caches.
        pool.set_batch_queue_active(true);
        pool.purge_idle_on_task_end().await;
        assert!(recorded_calls.lock().is_empty());

        // While an ASR task is busy, task-end purge does not evict external batch ASR caches.
        pool.set_batch_queue_active(false);
        busy_flag.store(true, Ordering::SeqCst);
        pool.purge_idle_on_task_end().await;
        assert!(recorded_calls.lock().is_empty());

        // Once both queue and ASR are idle, task-end purge immediately evicts external ASR caches.
        busy_flag.store(false, Ordering::SeqCst);
        pool.purge_idle_on_task_end().await;
        assert_eq!(*recorded_calls.lock(), vec![None]);
    }

    #[tokio::test]
    async fn test_live_prepare_handoff_suppresses_immediate_reaper_until_cleared() {
        let pool = Arc::new(LocalModelPool::default());
        let recorded_calls: Arc<Mutex<Vec<Option<Duration>>>> = Arc::new(Mutex::new(Vec::new()));
        let recorded_ref = Arc::clone(&recorded_calls);
        pool.set_external_idle_pruner(Some(Arc::new(move |max_idle| {
            recorded_ref.lock().push(max_idle);
            Box::pin(async { Vec::new() })
        })));
        pool.set_release_mode(ModelReleaseMode::Immediate);

        // In-flight guard suppresses both background reap_once and purge_idle_on_task_end.
        let guard_a = pool.begin_live_prepare_handoff();
        let guard_b = pool.begin_live_prepare_handoff();
        pool.reap_once().await;
        pool.purge_idle_on_task_end().await;
        assert!(recorded_calls.lock().is_empty());

        // Guard A finishing arms the post-prepare grace window; Guard B failing/dropping
        // does not clobber Guard A's grace window.
        guard_a.finish_ok(Duration::from_secs(5));
        drop(guard_b);
        pool.reap_once().await;
        pool.purge_idle_on_task_end().await;
        assert!(recorded_calls.lock().is_empty());

        // Manual purge_all_idle ignores handoff grace and evicts immediately.
        let _ = pool.purge_all_idle().await;
        assert_eq!(*recorded_calls.lock(), vec![None]);
        recorded_calls.lock().clear();

        // Clearing handoff resumes immediate eviction on reap_once and purge_idle_on_task_end.
        pool.clear_live_prepare_handoff();
        pool.reap_once().await;
        assert_eq!(*recorded_calls.lock(), vec![None]);
    }

    #[tokio::test]
    async fn test_keyed_live_prepare_handoff_does_not_clobber_other_keys() {
        let pool = Arc::new(LocalModelPool::default());
        let recorded_calls: Arc<Mutex<Vec<Option<Duration>>>> = Arc::new(Mutex::new(Vec::new()));
        let recorded_ref = Arc::clone(&recorded_calls);
        pool.set_external_idle_pruner(Some(Arc::new(move |max_idle| {
            recorded_ref.lock().push(max_idle);
            Box::pin(async { Vec::new() })
        })));
        pool.set_release_mode(ModelReleaseMode::Immediate);

        let guard_live = pool.begin_live_prepare_handoff_for("local:sherpa-onnx:a".to_string());
        let guard_caption = pool.begin_live_prepare_handoff_for("local:sherpa-onnx:b".to_string());
        guard_live.finish_ok(Duration::from_secs(5));
        guard_caption.finish_ok(Duration::from_secs(5));

        // Clearing key A must leave key B's grace window intact.
        pool.clear_live_prepare_handoff_for("local:sherpa-onnx:a");
        pool.reap_once().await;
        assert!(recorded_calls.lock().is_empty());

        // Clearing key B removes the last grace window and resumes immediate eviction.
        pool.clear_live_prepare_handoff_for("local:sherpa-onnx:b");
        pool.reap_once().await;
        assert_eq!(*recorded_calls.lock(), vec![None]);
    }

    #[tokio::test]
    async fn test_same_key_concurrent_prepare_handoffs_consume_one_per_clear() {
        let pool = Arc::new(LocalModelPool::default());
        let recorded_calls: Arc<Mutex<Vec<Option<Duration>>>> = Arc::new(Mutex::new(Vec::new()));
        let recorded_ref = Arc::clone(&recorded_calls);
        pool.set_external_idle_pruner(Some(Arc::new(move |max_idle| {
            recorded_ref.lock().push(max_idle);
            Box::pin(async { Vec::new() })
        })));
        pool.set_release_mode(ModelReleaseMode::Immediate);

        let guard_1 = pool.begin_live_prepare_handoff_for("local:sherpa-onnx:shared".to_string());
        let guard_2 = pool.begin_live_prepare_handoff_for("local:sherpa-onnx:shared".to_string());
        guard_1.finish_ok(Duration::from_secs(5));
        guard_2.finish_ok(Duration::from_secs(5));

        // First consumer finishing only consumes one slot; second consumer remains protected.
        pool.clear_live_prepare_handoff_for("local:sherpa-onnx:shared");
        pool.reap_once().await;
        assert!(recorded_calls.lock().is_empty());

        // Second consumer finishing clears the final slot and resumes immediate eviction.
        pool.clear_live_prepare_handoff_for("local:sherpa-onnx:shared");
        pool.reap_once().await;
        assert_eq!(*recorded_calls.lock(), vec![None]);

        // Expired entries are pruned even when `begin_live_prepare_handoff_for` runs in Standard mode.
        pool.set_release_mode(ModelReleaseMode::Standard);
        let short_guard = pool.begin_live_prepare_handoff_for("local:sherpa-onnx:old".to_string());
        short_guard.finish_ok(Duration::from_millis(1));
        tokio::time::sleep(Duration::from_millis(15)).await;
        let _next_guard = pool.begin_live_prepare_handoff_for("local:sherpa-onnx:new".to_string());
        assert!(
            !pool
                .live_prepare_handoff
                .lock()
                .grace_by_key
                .contains_key("local:sherpa-onnx:old")
        );
    }
}
