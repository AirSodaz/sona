use serde::{Deserialize, Serialize};
#[cfg(feature = "specta")]
use specta::Type;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, RwLock, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

pub const BYTES_PER_MB: f64 = 1024.0 * 1024.0;

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "snake_case")]
pub enum MemoryScope {
    Process,
    DeviceGlobal,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "snake_case")]
pub enum AttributionConfidence {
    ExactDelta,
    CalibratedEstimate,
    FileSizeFallback,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "snake_case")]
pub enum ModelFamily {
    AsrStreaming,
    AsrBatch,
    LocalLlm,
    OnnxNmt,
    Vad,
    Punctuation,
    Aligner,
    Speaker,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct GpuAdapterMemoryReading {
    pub name: String,
    pub dedicated_used_mb: f64,
    pub shared_used_mb: Option<f64>,
    pub budget_mb: Option<f64>,
    pub source: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ProcessMemoryReading {
    /// Process private anonymous commit (e.g. Windows `PrivateUsage`, Linux `Private_Dirty`).
    /// Does not include file-backed `mmap` model weights.
    #[serde(default)]
    pub private_commit_mb: Option<f64>,
    /// Process resident working set / physical footprint (e.g. Windows `WorkingSetSize`,
    /// macOS `ri_phys_footprint`, Linux `Pss`/`Rss`). Includes `mmap` model weights when faulted in.
    #[serde(default)]
    pub resident_working_set_mb: Option<f64>,
    /// Process-scoped dedicated GPU VRAM (DXGI hardware adapters sum, valid NVML PID, or Linux
    /// `fdinfo` deduplicated by `drm-client-id`). `None` on macOS unified memory or when unavailable.
    #[serde(default)]
    pub process_vram_mb: Option<f64>,
    #[serde(default)]
    pub process_vram_shared_mb: Option<f64>,
    #[serde(default)]
    pub vram_source: Option<String>,
    #[serde(default)]
    pub vram_scope: Option<MemoryScope>,
    /// Device-global VRAM fallback (e.g. Linux `/sys/class/drm/card*/device/mem_info_vram_used`).
    /// Never mixed into `process_vram_mb` or model delta attribution.
    #[serde(default)]
    pub device_global_vram_mb: Option<f64>,
    #[serde(default)]
    pub gpu_adapters: Vec<GpuAdapterMemoryReading>,
}

impl ProcessMemoryReading {
    /// Returns the preferred process RAM reading for general display (resident working set /
    /// physical footprint, falling back to private commit).
    pub fn preferred_ram_mb(&self) -> Option<f64> {
        self.resident_working_set_mb.or(self.private_commit_mb)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct LoadedModelMemoryEntry {
    pub id: String,
    pub family: ModelFamily,
    pub display_name: String,
    pub model_path: String,
    pub execution_provider: String,
    pub uses_mmap: bool,
    pub file_size_mb: Option<f64>,
    pub ram_delta_mb: Option<f64>,
    pub vram_delta_mb: Option<f64>,
    pub estimated_ram_mb: Option<f64>,
    pub estimated_vram_mb: Option<f64>,
    pub attribution_confidence: AttributionConfidence,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub active_leases: usize,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub loaded_at_ms: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub last_used_at_ms: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelMemorySnapshot {
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub sampled_at_ms: u64,
    #[serde(default)]
    pub process: ProcessMemoryReading,
    #[serde(default)]
    pub tracked_model_ram_mb: Option<f64>,
    #[serde(default)]
    pub tracked_model_vram_mb: Option<f64>,
    /// Resident RAM minus tracked model estimates: reflects host Rust runtime, audio buffers,
    /// and native allocator arena baseline (excludes separate WebView renderer subprocesses).
    #[serde(default)]
    pub host_runtime_ram_mb: Option<f64>,
    #[serde(default)]
    pub loaded_models: Vec<LoadedModelMemoryEntry>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct EvictedModelSummary {
    pub id: String,
    pub family: ModelFamily,
    pub display_name: String,
    pub estimated_ram_mb: Option<f64>,
    pub estimated_vram_mb: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelMemoryPurgeResult {
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub evicted_model_count: usize,
    #[serde(default)]
    pub evicted_models: Vec<EvictedModelSummary>,
    #[serde(default)]
    pub estimated_freed_ram_mb: Option<f64>,
    #[serde(default)]
    pub estimated_freed_vram_mb: Option<f64>,
    #[serde(default)]
    pub before: ProcessMemoryReading,
    #[serde(default)]
    pub after: ProcessMemoryReading,
    #[serde(default)]
    pub snapshot: ModelMemorySnapshot,
}

/// Host-supplied probe for process RAM and GPU VRAM.
pub trait MemoryProbePort: Send + Sync {
    fn sample_process_memory(&self) -> ProcessMemoryReading;
}

#[derive(Debug, Default)]
pub struct NoopMemoryProbe;

impl MemoryProbePort for NoopMemoryProbe {
    fn sample_process_memory(&self) -> ProcessMemoryReading {
        ProcessMemoryReading::default()
    }
}

#[derive(Clone, Debug)]
pub struct LoadMeasurementWindow {
    pub before: ProcessMemoryReading,
    start_load_epoch: u64,
    start_unload_epoch: u64,
    overlap_at_start: bool,
    in_flight_loads: Weak<AtomicUsize>,
    completed: bool,
}

impl Drop for LoadMeasurementWindow {
    fn drop(&mut self) {
        if !self.completed
            && let Some(counter) = self.in_flight_loads.upgrade()
        {
            counter.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

#[derive(Clone)]
pub struct LeaseCounter(Arc<dyn Fn() -> usize + Send + Sync>);

impl LeaseCounter {
    pub fn from_fn(counter: impl Fn() -> usize + Send + Sync + 'static) -> Self {
        Self(Arc::new(counter))
    }

    pub fn combine(counters: impl IntoIterator<Item = Self>) -> Self {
        let counters: Vec<_> = counters.into_iter().collect();
        Self::from_fn(move || counters.iter().map(Self::current).sum())
    }

    pub fn from_atomic(counter: &Arc<AtomicUsize>) -> Self {
        let weak = Arc::downgrade(counter);
        Self(Arc::new(move || {
            weak.upgrade()
                .map(|c| c.load(Ordering::Relaxed))
                .unwrap_or(0)
        }))
    }

    pub fn from_arc_refs<T: Send + Sync + ?Sized + 'static>(arc: &Arc<T>) -> Self {
        Self::from_arc_refs_with_baseline(arc, 1)
    }

    pub fn from_arc_refs_with_baseline<T: Send + Sync + ?Sized + 'static>(
        arc: &Arc<T>,
        baseline_refs: usize,
    ) -> Self {
        let weak = Arc::downgrade(arc);
        Self(Arc::new(move || {
            weak.strong_count().saturating_sub(baseline_refs)
        }))
    }

    pub fn current(&self) -> usize {
        (self.0)()
    }
}

impl std::fmt::Debug for LeaseCounter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LeaseCounter(..)")
    }
}

#[derive(Clone, Debug)]
pub struct ModelMemoryEstimationHint {
    pub execution_provider: String,
    pub uses_mmap: bool,
    pub file_size_mb: Option<f64>,
    pub kv_cache_estimate_mb: Option<f64>,
    pub gpu_offload_ratio: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct CompletedLoadMeasurement {
    pub before: ProcessMemoryReading,
    pub after: ProcessMemoryReading,
    pub working_set_delta_mb: Option<f64>,
    pub private_commit_delta_mb: Option<f64>,
    pub ram_delta_mb: Option<f64>,
    pub vram_delta_mb: Option<f64>,
    pub estimated_ram_mb: Option<f64>,
    pub estimated_vram_mb: Option<f64>,
    pub attribution_confidence: AttributionConfidence,
    pub had_concurrent_activity: bool,
}

#[derive(Clone, Debug)]
pub struct RegisteredModelSpec {
    pub id: String,
    pub family: ModelFamily,
    pub display_name: String,
    pub model_path: String,
    pub execution_provider: String,
    pub uses_mmap: bool,
    pub file_size_mb: Option<f64>,
    pub ram_delta_mb: Option<f64>,
    pub vram_delta_mb: Option<f64>,
    pub estimated_ram_mb: Option<f64>,
    pub estimated_vram_mb: Option<f64>,
    pub attribution_confidence: AttributionConfidence,
    pub active_leases: Option<Weak<AtomicUsize>>,
    pub lease_counter: Option<LeaseCounter>,
    pub default_leases: usize,
}

struct RegisteredModelRecord {
    spec: RegisteredModelSpec,
    loaded_at_ms: u64,
    last_used_at_ms: u64,
}

/// RAII guard that removes a model's memory entry when the underlying model cache entry drops.
#[derive(Debug)]
pub struct LoadedModelGuard {
    registry: Weak<ModelMemoryRegistry>,
    entry_handle: u64,
}

impl LoadedModelGuard {
    pub fn noop() -> Self {
        Self {
            registry: Weak::new(),
            entry_handle: 0,
        }
    }

    /// Returns the memory summary for this guard's tracked model entry while it is still registered.
    pub fn summary(&self) -> Option<EvictedModelSummary> {
        if self.entry_handle == 0 {
            return None;
        }
        self.registry
            .upgrade()
            .and_then(|registry| registry.entry_summary_for_handle(self.entry_handle))
    }
}

impl Drop for LoadedModelGuard {
    fn drop(&mut self) {
        if self.entry_handle == 0 {
            return;
        }
        if let Some(registry) = self.registry.upgrade() {
            registry.remove_entry(self.entry_handle);
        }
    }
}

pub struct ModelMemoryRegistry {
    probe: RwLock<Arc<dyn MemoryProbePort>>,
    in_flight_loads: Arc<AtomicUsize>,
    load_epoch: AtomicU64,
    unload_epoch: AtomicU64,
    next_entry_handle: AtomicU64,
    entries: Mutex<HashMap<u64, RegisteredModelRecord>>,
}

static GLOBAL_MODEL_MEMORY_REGISTRY: LazyLock<Arc<ModelMemoryRegistry>> =
    LazyLock::new(|| ModelMemoryRegistry::with_probe(Arc::new(NoopMemoryProbe)));

impl Default for ModelMemoryRegistry {
    fn default() -> Self {
        Self {
            probe: RwLock::new(Arc::new(NoopMemoryProbe)),
            in_flight_loads: Arc::new(AtomicUsize::new(0)),
            load_epoch: AtomicU64::new(0),
            unload_epoch: AtomicU64::new(0),
            next_entry_handle: AtomicU64::new(1),
            entries: Mutex::new(HashMap::new()),
        }
    }
}

impl ModelMemoryRegistry {
    pub fn global() -> &'static Arc<ModelMemoryRegistry> {
        &GLOBAL_MODEL_MEMORY_REGISTRY
    }

    pub fn with_probe(probe: Arc<dyn MemoryProbePort>) -> Arc<Self> {
        Arc::new(Self {
            probe: RwLock::new(probe),
            ..Self::default()
        })
    }

    pub fn install_probe(&self, probe: Arc<dyn MemoryProbePort>) {
        if let Ok(mut guard) = self.probe.write() {
            *guard = probe;
        }
    }

    pub fn sample_process_memory(&self) -> ProcessMemoryReading {
        let probe = self
            .probe
            .read()
            .map(|guard| Arc::clone(&guard))
            .unwrap_or_else(|_| Arc::new(NoopMemoryProbe));
        probe.sample_process_memory()
    }

    /// Starts a lock-free load measurement window without blocking concurrent loads.
    pub fn begin_load_window(&self) -> LoadMeasurementWindow {
        let start_load_epoch = self.load_epoch.fetch_add(1, Ordering::AcqRel) + 1;
        let start_unload_epoch = self.unload_epoch.load(Ordering::Acquire);
        let overlap_at_start = self.in_flight_loads.fetch_add(1, Ordering::AcqRel) > 0;
        let before = self.sample_process_memory();
        LoadMeasurementWindow {
            before,
            start_load_epoch,
            start_unload_epoch,
            overlap_at_start,
            in_flight_loads: Arc::downgrade(&self.in_flight_loads),
            completed: false,
        }
    }

    /// Completes a lock-free load measurement window and calibrates RAM/VRAM attribution.
    pub fn finish_load_window(
        &self,
        mut window: LoadMeasurementWindow,
        hint: &ModelMemoryEstimationHint,
    ) -> CompletedLoadMeasurement {
        let after = self.sample_process_memory();
        window.completed = true;
        let prev_in_flight = self.in_flight_loads.fetch_sub(1, Ordering::AcqRel);
        let end_load_epoch = self.load_epoch.load(Ordering::Acquire);
        let end_unload_epoch = self.unload_epoch.load(Ordering::Acquire);

        let had_concurrent_activity = window.overlap_at_start
            || prev_in_flight > 1
            || end_load_epoch != window.start_load_epoch
            || end_unload_epoch != window.start_unload_epoch;

        calibrate_load_measurement(window.before.clone(), after, had_concurrent_activity, hint)
    }

    pub fn register_model(self: &Arc<Self>, spec: RegisteredModelSpec) -> LoadedModelGuard {
        let now = now_millis();
        let entry_handle = self.next_entry_handle.fetch_add(1, Ordering::Relaxed);
        let record = RegisteredModelRecord {
            spec,
            loaded_at_ms: now,
            last_used_at_ms: now,
        };
        if let Ok(mut entries) = self.entries.lock() {
            entries.insert(entry_handle, record);
        }
        LoadedModelGuard {
            registry: Arc::downgrade(self),
            entry_handle,
        }
    }

    pub fn touch_model(&self, model_id: &str) {
        let now = now_millis();
        if let Ok(mut entries) = self.entries.lock() {
            for record in entries.values_mut() {
                if record.spec.id == model_id {
                    record.last_used_at_ms = now;
                }
            }
        }
    }

    pub fn set_model_family(&self, model_id: &str, family: ModelFamily) {
        if let Ok(mut entries) = self.entries.lock() {
            for record in entries.values_mut() {
                if record.spec.id == model_id {
                    record.spec.family = family;
                }
            }
        }
    }

    pub fn set_model_lease_counter(&self, model_id: &str, lease_counter: LeaseCounter) {
        if let Ok(mut entries) = self.entries.lock() {
            for record in entries.values_mut() {
                if record.spec.id == model_id {
                    record.spec.active_leases = None;
                    record.spec.lease_counter = Some(lease_counter.clone());
                }
            }
        }
    }

    pub(crate) fn entry_summary_for_handle(
        &self,
        entry_handle: u64,
    ) -> Option<EvictedModelSummary> {
        let entries = self.entries.lock().ok()?;
        entries.get(&entry_handle).map(|r| EvictedModelSummary {
            id: r.spec.id.clone(),
            family: r.spec.family,
            display_name: r.spec.display_name.clone(),
            estimated_ram_mb: r.spec.estimated_ram_mb,
            estimated_vram_mb: r.spec.estimated_vram_mb,
        })
    }

    pub fn entry_summary_for_id(&self, model_id: &str) -> Option<EvictedModelSummary> {
        let entries = self.entries.lock().ok()?;
        entries
            .values()
            .find(|r| r.spec.id == model_id)
            .map(|r| EvictedModelSummary {
                id: r.spec.id.clone(),
                family: r.spec.family,
                display_name: r.spec.display_name.clone(),
                estimated_ram_mb: r.spec.estimated_ram_mb,
                estimated_vram_mb: r.spec.estimated_vram_mb,
            })
    }

    fn remove_entry(&self, entry_handle: u64) {
        self.unload_epoch.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut entries) = self.entries.lock() {
            entries.remove(&entry_handle);
        }
    }

    pub fn snapshot(&self) -> ModelMemorySnapshot {
        let process = self.sample_process_memory();
        let sampled_at_ms = now_millis();

        let mut loaded_models: Vec<LoadedModelMemoryEntry> = self
            .entries
            .lock()
            .map(|entries| {
                entries
                    .values()
                    .map(|record| {
                        let active_leases = record
                            .spec
                            .lease_counter
                            .as_ref()
                            .map(LeaseCounter::current)
                            .or_else(|| {
                                record
                                    .spec
                                    .active_leases
                                    .as_ref()
                                    .and_then(|weak| weak.upgrade())
                                    .map(|count| count.load(Ordering::Relaxed))
                            })
                            .unwrap_or(record.spec.default_leases);
                        LoadedModelMemoryEntry {
                            id: record.spec.id.clone(),
                            family: record.spec.family,
                            display_name: record.spec.display_name.clone(),
                            model_path: record.spec.model_path.clone(),
                            execution_provider: record.spec.execution_provider.clone(),
                            uses_mmap: record.spec.uses_mmap,
                            file_size_mb: record.spec.file_size_mb,
                            ram_delta_mb: record.spec.ram_delta_mb,
                            vram_delta_mb: record.spec.vram_delta_mb,
                            estimated_ram_mb: record.spec.estimated_ram_mb,
                            estimated_vram_mb: record.spec.estimated_vram_mb,
                            attribution_confidence: record.spec.attribution_confidence,
                            active_leases,
                            loaded_at_ms: record.loaded_at_ms,
                            last_used_at_ms: record.last_used_at_ms,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        loaded_models.sort_by(|a, b| {
            a.loaded_at_ms
                .cmp(&b.loaded_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });

        let ram_estimates: Vec<f64> = loaded_models
            .iter()
            .filter_map(|m| m.estimated_ram_mb)
            .collect();
        let tracked_model_ram_mb =
            (!ram_estimates.is_empty()).then(|| ram_estimates.iter().sum::<f64>());

        let vram_estimates: Vec<f64> = loaded_models
            .iter()
            .filter_map(|m| m.estimated_vram_mb)
            .collect();
        let tracked_model_vram_mb =
            (!vram_estimates.is_empty()).then(|| vram_estimates.iter().sum::<f64>());

        let host_runtime_ram_mb = match (process.preferred_ram_mb(), tracked_model_ram_mb) {
            (Some(proc_ram), Some(tracked)) => Some((proc_ram - tracked).max(0.0)),
            (Some(proc_ram), None) => Some(proc_ram),
            _ => None,
        };

        ModelMemorySnapshot {
            sampled_at_ms,
            process,
            tracked_model_ram_mb,
            tracked_model_vram_mb,
            host_runtime_ram_mb,
            loaded_models,
        }
    }
}

fn delta_opt(before: Option<f64>, after: Option<f64>) -> Option<f64> {
    match (before, after) {
        (Some(b), Some(a)) => Some(a - b),
        _ => None,
    }
}

fn is_gpu_provider(provider: &str) -> bool {
    let lower = provider.trim().to_ascii_lowercase();
    matches!(lower.as_str(), "cuda" | "vulkan" | "metal" | "gpu" | "auto")
}

fn calibrate_load_measurement(
    before: ProcessMemoryReading,
    after: ProcessMemoryReading,
    had_concurrent_activity: bool,
    hint: &ModelMemoryEstimationHint,
) -> CompletedLoadMeasurement {
    let working_set_delta_mb = delta_opt(
        before.resident_working_set_mb,
        after.resident_working_set_mb,
    );
    let private_commit_delta_mb = delta_opt(before.private_commit_mb, after.private_commit_mb);

    // For mmap-backed models (e.g. llama.cpp GGUF), weights sit in file-backed Working Set,
    // so resident_working_set_mb reflects weight paging while private_commit_mb captures KV/scratch.
    let raw_ram_delta_mb = if hint.uses_mmap {
        working_set_delta_mb.or(private_commit_delta_mb)
    } else {
        private_commit_delta_mb.or(working_set_delta_mb)
    };

    // Only treat VRAM delta as process-scoped when source scope is Process (never DeviceGlobal).
    let raw_vram_delta_mb = match (before.vram_scope, after.vram_scope) {
        (Some(MemoryScope::Process), Some(MemoryScope::Process)) => {
            delta_opt(before.process_vram_mb, after.process_vram_mb)
        }
        _ => None,
    };

    let offload_ratio = hint.gpu_offload_ratio.unwrap_or_else(|| {
        if is_gpu_provider(&hint.execution_provider) {
            1.0
        } else {
            0.0
        }
    });
    let kv_mb = hint.kv_cache_estimate_mb.unwrap_or(0.0).max(0.0);
    let file_mb = hint.file_size_mb.unwrap_or(0.0).max(0.0);
    let is_metal = hint.execution_provider.eq_ignore_ascii_case("metal");
    let ram_weight_mb = if is_metal {
        file_mb
    } else {
        file_mb * (1.0 - offload_ratio).max(0.0)
    };

    let baseline_vram_mb = (file_mb * offload_ratio + kv_mb * offload_ratio).max(0.0);
    let baseline_ram_mb = if is_metal {
        (file_mb + kv_mb).max(0.0)
    } else {
        (ram_weight_mb + kv_mb * (1.0 - offload_ratio) + file_mb * 0.1 * offload_ratio).max(0.0)
    };

    let clean_ram_delta = (!had_concurrent_activity)
        .then_some(raw_ram_delta_mb)
        .flatten()
        .filter(|d| d.is_finite() && *d > 0.5);
    let clean_vram_delta = (!had_concurrent_activity)
        .then_some(raw_vram_delta_mb)
        .flatten()
        .filter(|d| d.is_finite() && *d > 0.5);

    let (estimated_ram_mb, ram_exact) = match clean_ram_delta {
        Some(delta) if !hint.uses_mmap || ram_weight_mb <= 0.0 || delta >= ram_weight_mb * 0.25 => {
            (Some(delta), true)
        }
        Some(delta) => (Some(delta.max(baseline_ram_mb)), false),
        None if baseline_ram_mb > 0.0 => (Some(baseline_ram_mb), false),
        None => (None, false),
    };

    let (estimated_vram_mb, vram_exact) = if offload_ratio <= 0.0 || is_metal {
        (clean_vram_delta, true)
    } else {
        match clean_vram_delta {
            Some(delta) if file_mb <= 0.0 || delta >= baseline_vram_mb * 0.25 => {
                (Some(delta), true)
            }
            Some(delta) => (Some(delta.max(baseline_vram_mb)), false),
            None if baseline_vram_mb > 0.0 => (Some(baseline_vram_mb), false),
            None => (None, false),
        }
    };

    let needs_separate_vram = offload_ratio > 0.0 && !is_metal;
    let has_usable_delta = clean_ram_delta.is_some()
        || clean_vram_delta.is_some()
        || (had_concurrent_activity && (raw_ram_delta_mb.is_some() || raw_vram_delta_mb.is_some()));
    let attribution_confidence =
        if !had_concurrent_activity && ram_exact && (!needs_separate_vram || vram_exact) {
            AttributionConfidence::ExactDelta
        } else if (estimated_ram_mb.is_some() || estimated_vram_mb.is_some()) && has_usable_delta {
            AttributionConfidence::CalibratedEstimate
        } else {
            AttributionConfidence::FileSizeFallback
        };

    CompletedLoadMeasurement {
        before,
        after,
        working_set_delta_mb,
        private_commit_delta_mb,
        ram_delta_mb: raw_ram_delta_mb,
        vram_delta_mb: raw_vram_delta_mb,
        estimated_ram_mb,
        estimated_vram_mb,
        attribution_confidence,
        had_concurrent_activity,
    }
}

/// Computes the effective GPU offload ratio for a llama.cpp model given `n_gpu_layers` and total layers.
pub fn llama_gpu_offload_ratio(n_gpu_layers: u32, total_layers: u32) -> f64 {
    if n_gpu_layers == 0 {
        0.0
    } else {
        let layers = total_layers.max(1);
        (n_gpu_layers.min(layers) as f64 / layers as f64).clamp(0.0, 1.0)
    }
}

/// Maps `n_gpu_layers` to the execution provider label reported in diagnostics.
pub fn llama_execution_provider(n_gpu_layers: u32) -> &'static str {
    llama_execution_provider_for_backend(n_gpu_layers, None)
}

/// Maps `n_gpu_layers` and optional resolved backend name (`"cuda"`, `"vulkan"`, `"metal"`)
/// to the execution provider label reported in diagnostics.
pub fn llama_execution_provider_for_backend(
    n_gpu_layers: u32,
    backend: Option<&str>,
) -> &'static str {
    if n_gpu_layers == 0 {
        return "cpu";
    }
    match backend
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("cuda") => "cuda",
        Some("vulkan") => "vulkan",
        Some("metal") => "metal",
        _ if cfg!(target_os = "macos") => "metal",
        _ => "gpu",
    }
}

/// Computes total file size in MB for a file or directory (up to depth 2, ignoring hidden files).
pub fn path_size_mb(path: &Path) -> Option<f64> {
    let bytes = path_size_bytes(path, 0)?;
    (bytes > 0).then_some(bytes as f64 / BYTES_PER_MB)
}

pub fn paths_size_mb(paths: &[&Path]) -> Option<f64> {
    let mut total: u64 = 0;
    for path in paths {
        if let Some(bytes) = path_size_bytes(path, 0) {
            total = total.saturating_add(bytes);
        }
    }
    (total > 0).then_some(total as f64 / BYTES_PER_MB)
}

fn path_size_bytes(path: &Path, depth: usize) -> Option<u64> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.is_file() {
        return Some(meta.len());
    }
    if meta.is_dir() && depth < 2 {
        let mut sum: u64 = 0;
        let entries = std::fs::read_dir(path).ok()?;
        for entry in entries.flatten() {
            if let Some(child_bytes) = path_size_bytes(&entry.path(), depth + 1) {
                sum = sum.saturating_add(child_bytes);
            }
        }
        return Some(sum);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    struct SequenceProbe {
        readings: Mutex<VecDeque<ProcessMemoryReading>>,
    }

    impl SequenceProbe {
        fn new(readings: Vec<ProcessMemoryReading>) -> Self {
            Self {
                readings: Mutex::new(readings.into_iter().collect()),
            }
        }
    }

    impl MemoryProbePort for SequenceProbe {
        fn sample_process_memory(&self) -> ProcessMemoryReading {
            let mut guard = self.readings.lock().unwrap();
            if guard.len() > 1 {
                guard.pop_front().unwrap()
            } else {
                guard.front().cloned().unwrap_or_default()
            }
        }
    }

    #[test]
    fn serial_clean_load_produces_exact_delta_and_raii_cleanup() {
        let registry = ModelMemoryRegistry::with_probe(Arc::new(SequenceProbe::new(vec![
            ProcessMemoryReading {
                private_commit_mb: Some(120.0),
                resident_working_set_mb: Some(150.0),
                process_vram_mb: Some(50.0),
                vram_scope: Some(MemoryScope::Process),
                vram_source: Some("dxgi".to_string()),
                ..Default::default()
            },
            ProcessMemoryReading {
                private_commit_mb: Some(320.0),
                resident_working_set_mb: Some(350.0),
                process_vram_mb: Some(250.0),
                vram_scope: Some(MemoryScope::Process),
                vram_source: Some("dxgi".to_string()),
                ..Default::default()
            },
            ProcessMemoryReading {
                private_commit_mb: Some(320.0),
                resident_working_set_mb: Some(350.0),
                process_vram_mb: Some(250.0),
                vram_scope: Some(MemoryScope::Process),
                vram_source: Some("dxgi".to_string()),
                ..Default::default()
            },
        ])));

        let window = registry.begin_load_window();
        let measured = registry.finish_load_window(
            window,
            &ModelMemoryEstimationHint {
                execution_provider: "cuda".to_string(),
                uses_mmap: false,
                file_size_mb: Some(180.0),
                kv_cache_estimate_mb: None,
                gpu_offload_ratio: Some(0.5),
            },
        );

        assert!(!measured.had_concurrent_activity);
        assert_eq!(
            measured.attribution_confidence,
            AttributionConfidence::ExactDelta
        );
        assert_eq!(measured.ram_delta_mb, Some(200.0));
        assert_eq!(measured.vram_delta_mb, Some(200.0));

        let leases = Arc::new(AtomicUsize::new(2));
        let guard = registry.register_model(RegisteredModelSpec {
            id: "asr-1".to_string(),
            family: ModelFamily::AsrStreaming,
            display_name: "SenseVoice".to_string(),
            model_path: "models/sensevoice".to_string(),
            execution_provider: "cuda".to_string(),
            uses_mmap: false,
            file_size_mb: Some(180.0),
            ram_delta_mb: measured.ram_delta_mb,
            vram_delta_mb: measured.vram_delta_mb,
            estimated_ram_mb: measured.estimated_ram_mb,
            estimated_vram_mb: measured.estimated_vram_mb,
            attribution_confidence: measured.attribution_confidence,
            active_leases: Some(Arc::downgrade(&leases)),
            lease_counter: None,
            default_leases: 0,
        });

        let snap = registry.snapshot();
        assert_eq!(snap.loaded_models.len(), 1);
        assert_eq!(snap.loaded_models[0].active_leases, 2);
        assert_eq!(snap.tracked_model_ram_mb, Some(200.0));
        assert_eq!(snap.host_runtime_ram_mb, Some(150.0));

        drop(guard);
        let after_drop = registry.snapshot();
        assert!(after_drop.loaded_models.is_empty());
    }

    #[test]
    fn concurrent_load_downgrades_to_calibrated_estimate_without_blocking() {
        let registry = ModelMemoryRegistry::with_probe(Arc::new(SequenceProbe::new(vec![
            ProcessMemoryReading {
                resident_working_set_mb: Some(200.0),
                ..Default::default()
            },
            ProcessMemoryReading {
                resident_working_set_mb: Some(210.0),
                ..Default::default()
            },
            ProcessMemoryReading {
                resident_working_set_mb: Some(215.0),
                ..Default::default()
            },
            ProcessMemoryReading {
                resident_working_set_mb: Some(220.0),
                ..Default::default()
            },
        ])));

        let w1 = registry.begin_load_window();
        let w2 = registry.begin_load_window();

        let m2 = registry.finish_load_window(
            w2,
            &ModelMemoryEstimationHint {
                execution_provider: "cpu".to_string(),
                uses_mmap: true,
                file_size_mb: Some(2000.0),
                kv_cache_estimate_mb: Some(128.0),
                gpu_offload_ratio: Some(0.0),
            },
        );
        let m1 = registry.finish_load_window(
            w1,
            &ModelMemoryEstimationHint {
                execution_provider: "cpu".to_string(),
                uses_mmap: false,
                file_size_mb: Some(50.0),
                kv_cache_estimate_mb: None,
                gpu_offload_ratio: Some(0.0),
            },
        );

        assert!(m1.had_concurrent_activity);
        assert!(m2.had_concurrent_activity);
        assert_eq!(
            m2.attribution_confidence,
            AttributionConfidence::CalibratedEstimate
        );
        assert_eq!(m2.estimated_ram_mb, Some(2128.0));
    }

    #[test]
    fn device_global_vram_is_never_used_for_process_vram_delta() {
        let registry = ModelMemoryRegistry::with_probe(Arc::new(SequenceProbe::new(vec![
            ProcessMemoryReading {
                private_commit_mb: Some(100.0),
                resident_working_set_mb: Some(110.0),
                process_vram_mb: None,
                device_global_vram_mb: Some(1000.0),
                vram_scope: Some(MemoryScope::DeviceGlobal),
                ..Default::default()
            },
            ProcessMemoryReading {
                private_commit_mb: Some(150.0),
                resident_working_set_mb: Some(160.0),
                process_vram_mb: None,
                device_global_vram_mb: Some(1800.0),
                vram_scope: Some(MemoryScope::DeviceGlobal),
                ..Default::default()
            },
        ])));

        let w = registry.begin_load_window();
        let measured = registry.finish_load_window(
            w,
            &ModelMemoryEstimationHint {
                execution_provider: "vulkan".to_string(),
                uses_mmap: true,
                file_size_mb: Some(500.0),
                kv_cache_estimate_mb: Some(64.0),
                gpu_offload_ratio: Some(1.0),
            },
        );

        assert_eq!(measured.vram_delta_mb, None);
        assert_eq!(measured.estimated_vram_mb, Some(564.0));
        assert_eq!(
            measured.attribution_confidence,
            AttributionConfidence::CalibratedEstimate
        );
    }

    #[test]
    fn mmap_model_prefers_working_set_over_private_commit() {
        let registry = ModelMemoryRegistry::with_probe(Arc::new(SequenceProbe::new(vec![
            ProcessMemoryReading {
                private_commit_mb: Some(100.0),
                resident_working_set_mb: Some(120.0),
                ..Default::default()
            },
            ProcessMemoryReading {
                private_commit_mb: Some(140.0),
                resident_working_set_mb: Some(2620.0),
                ..Default::default()
            },
        ])));

        let w = registry.begin_load_window();
        let measured = registry.finish_load_window(
            w,
            &ModelMemoryEstimationHint {
                execution_provider: "cpu".to_string(),
                uses_mmap: true,
                file_size_mb: Some(2400.0),
                kv_cache_estimate_mb: Some(100.0),
                gpu_offload_ratio: Some(0.0),
            },
        );

        assert_eq!(measured.private_commit_delta_mb, Some(40.0));
        assert_eq!(measured.working_set_delta_mb, Some(2500.0));
        assert_eq!(measured.ram_delta_mb, Some(2500.0));
        assert_eq!(measured.estimated_ram_mb, Some(2500.0));
        assert_eq!(
            measured.attribution_confidence,
            AttributionConfidence::ExactDelta
        );
    }

    #[test]
    fn dropped_load_window_releases_in_flight_count_for_subsequent_loads() {
        let registry = ModelMemoryRegistry::with_probe(Arc::new(SequenceProbe::new(vec![
            ProcessMemoryReading {
                private_commit_mb: Some(100.0),
                resident_working_set_mb: Some(100.0),
                ..Default::default()
            },
            ProcessMemoryReading {
                private_commit_mb: Some(100.0),
                resident_working_set_mb: Some(100.0),
                ..Default::default()
            },
            ProcessMemoryReading {
                private_commit_mb: Some(250.0),
                resident_working_set_mb: Some(250.0),
                ..Default::default()
            },
        ])));

        let failed_window = registry.begin_load_window();
        drop(failed_window);

        let next_window = registry.begin_load_window();
        let measured = registry.finish_load_window(
            next_window,
            &ModelMemoryEstimationHint {
                execution_provider: "cpu".to_string(),
                uses_mmap: false,
                file_size_mb: Some(140.0),
                kv_cache_estimate_mb: None,
                gpu_offload_ratio: Some(0.0),
            },
        );

        assert!(!measured.had_concurrent_activity);
        assert_eq!(measured.ram_delta_mb, Some(150.0));
        assert_eq!(
            measured.attribution_confidence,
            AttributionConfidence::ExactDelta
        );
    }

    #[test]
    fn arc_ref_lease_counter_reflects_live_and_idle_states() {
        let registry = ModelMemoryRegistry::with_probe(Arc::new(NoopMemoryProbe));
        let cached = Arc::new(42usize);
        let _guard = registry.register_model(RegisteredModelSpec {
            id: "vad:test".to_string(),
            family: ModelFamily::Vad,
            display_name: "silero_vad.onnx".to_string(),
            model_path: "models/silero_vad.onnx".to_string(),
            execution_provider: "cpu".to_string(),
            uses_mmap: false,
            file_size_mb: Some(2.0),
            ram_delta_mb: Some(10.0),
            vram_delta_mb: None,
            estimated_ram_mb: Some(10.0),
            estimated_vram_mb: None,
            attribution_confidence: AttributionConfidence::ExactDelta,
            active_leases: None,
            lease_counter: Some(LeaseCounter::from_arc_refs(&cached)),
            default_leases: 0,
        });

        assert_eq!(registry.snapshot().loaded_models[0].active_leases, 0);
        let active = Arc::clone(&cached);
        assert_eq!(registry.snapshot().loaded_models[0].active_leases, 1);
        drop(active);
        assert_eq!(registry.snapshot().loaded_models[0].active_leases, 0);
    }

    #[test]
    fn arc_ref_lease_counter_supports_a_pool_baseline() {
        let cached = Arc::new(42usize);
        let counter = LeaseCounter::from_arc_refs_with_baseline(&cached, 2);

        assert_eq!(counter.current(), 0);
        let active = Arc::clone(&cached);
        assert_eq!(counter.current(), 0);
        let active_session = Arc::clone(&cached);
        assert_eq!(counter.current(), 1);
        drop(active);
        assert_eq!(counter.current(), 0);
        drop(active_session);
    }

    #[test]
    fn non_positive_serial_delta_falls_back_to_file_size_confidence() {
        let registry = ModelMemoryRegistry::with_probe(Arc::new(SequenceProbe::new(vec![
            ProcessMemoryReading {
                private_commit_mb: Some(200.0),
                resident_working_set_mb: Some(240.0),
                ..Default::default()
            },
            ProcessMemoryReading {
                private_commit_mb: Some(198.0),
                resident_working_set_mb: Some(238.0),
                ..Default::default()
            },
        ])));

        let w = registry.begin_load_window();
        let measured = registry.finish_load_window(
            w,
            &ModelMemoryEstimationHint {
                execution_provider: "cpu".to_string(),
                uses_mmap: false,
                file_size_mb: Some(150.0),
                kv_cache_estimate_mb: None,
                gpu_offload_ratio: Some(0.0),
            },
        );

        assert_eq!(measured.estimated_ram_mb, Some(150.0));
        assert_eq!(
            measured.attribution_confidence,
            AttributionConfidence::FileSizeFallback
        );
    }

    #[test]
    fn full_gpu_offload_mmap_with_small_host_ram_delta_stays_exact_delta() {
        let registry = ModelMemoryRegistry::with_probe(Arc::new(SequenceProbe::new(vec![
            ProcessMemoryReading {
                private_commit_mb: Some(120.0),
                resident_working_set_mb: Some(150.0),
                process_vram_mb: Some(100.0),
                vram_scope: Some(MemoryScope::Process),
                vram_source: Some("dxgi".to_string()),
                ..Default::default()
            },
            ProcessMemoryReading {
                private_commit_mb: Some(150.0),
                resident_working_set_mb: Some(185.0),
                process_vram_mb: Some(2600.0),
                vram_scope: Some(MemoryScope::Process),
                vram_source: Some("dxgi".to_string()),
                ..Default::default()
            },
        ])));

        let w = registry.begin_load_window();
        let measured = registry.finish_load_window(
            w,
            &ModelMemoryEstimationHint {
                execution_provider: llama_execution_provider(99).to_string(),
                uses_mmap: true,
                file_size_mb: Some(2400.0),
                kv_cache_estimate_mb: Some(256.0),
                gpu_offload_ratio: Some(llama_gpu_offload_ratio(99, 32)),
            },
        );

        assert_eq!(measured.estimated_ram_mb, Some(35.0));
        assert_eq!(measured.estimated_vram_mb, Some(2500.0));
        assert_eq!(
            measured.attribution_confidence,
            AttributionConfidence::ExactDelta
        );
        assert_eq!(llama_gpu_offload_ratio(0, 32), 0.0);
        assert_eq!(llama_gpu_offload_ratio(16, 32), 0.5);
        assert_eq!(llama_gpu_offload_ratio(u32::MAX, 32), 1.0);
    }
}
