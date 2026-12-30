use crate::audio::extract_and_resample_audio_with_options_cancellable;
use crate::gpu::{
    GpuAccelerationPlan, GpuFallbackNotice, is_int8_model, resolve_gpu_acceleration_plan,
};
use crate::recognizer::{
    SafeOfflineRecognizer, build_offline_model_config, create_offline_recognizer,
    decode_offline_samples,
};
use async_trait::async_trait;
use sona_core::models::config::ModelFileConfig;
use sona_core::ports::aligner::{AlignerEngineSet, SegmentAlignerPort, load_configured_aligner};
use sona_core::ports::asr::{
    AsrPortError, AsrPortErrorKind, BatchSegmentationMode, BatchTranscriberPort,
    BatchTranscriptionObserver, LocalAsrEngine, NoopBatchTranscriptionObserver,
    local_asr_engine_mismatch,
};
use sona_core::ports::punctuation::{
    PunctuationEngineSet, PunctuationModel, apply_optional_punctuation, load_configured_punctuation,
};
use sona_core::ports::vad::{VadDetectionOptions, VadEngineSet};
use sona_core::runtime::logging::diagnostic_label;
use sona_core::runtime::model_memory::{
    CompletedLoadMeasurement, EvictedModelSummary, LeaseCounter, LoadedModelGuard, ModelFamily,
    ModelMemoryEstimationHint, ModelMemoryRegistry, RegisteredModelSpec, path_size_mb,
};
use sona_core::transcription::runtime::BatchTranscribePlan;
use sona_core::transcription::segmentation::{BATCH_SEGMENTATION_SAMPLE_RATE, plan_batch_audio};
use sona_core::transcription::transcript::{
    TranscriptSegment, TranscriptUpdate, ensure_transcript_segment_timing,
    normalize_recognizer_text, synthesize_durations,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub(crate) struct TouchOnDrop(pub(crate) Arc<Mutex<Instant>>);

impl Drop for TouchOnDrop {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineRecognizerCacheKey {
    pub model_path: PathBuf,
    pub model_type: String,
    pub file_config: Option<ModelFileConfig>,
    pub enable_itn: bool,
    pub language: String,
    pub hotwords: Option<String>,
    pub num_threads: i32,
    pub provider: Option<String>,
    pub cuda_addon_epoch: u64,
}

impl OfflineRecognizerCacheKey {
    fn base_config_key(&self) -> Self {
        Self {
            provider: None,
            cuda_addon_epoch: 0,
            ..self.clone()
        }
    }

    fn matches_config(&self, other: &Self) -> bool {
        self.model_path == other.model_path
            && self.model_type == other.model_type
            && self.file_config == other.file_config
            && self.enable_itn == other.enable_itn
            && self.language == other.language
            && self.hotwords == other.hotwords
            && self.num_threads == other.num_threads
    }

    fn with_provider_and_epoch(&self, provider: Option<String>, cuda_addon_epoch: u64) -> Self {
        Self {
            provider,
            cuda_addon_epoch,
            ..self.clone()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OfflineFallbackEntry {
    base_key: OfflineRecognizerCacheKey,
    primary_provider: Option<String>,
    cuda_addon_epoch: u64,
    fallback_provider: Option<String>,
}

struct GuardedBatchModel<T: ?Sized> {
    // Field order matters: drop `model` first so memory is released before `_memory_guard` unregisters.
    model: Arc<T>,
    model_entry_id: String,
    last_used_at: Arc<Mutex<Instant>>,
    _memory_guard: LoadedModelGuard,
}

struct CachedOfflineRecognizer {
    key: OfflineRecognizerCacheKey,
    entry: GuardedBatchModel<SafeOfflineRecognizer>,
    model_entry_id: String,
    shared_recognizer_refs: Arc<AtomicUsize>,
    is_cached: Arc<AtomicBool>,
}

impl Drop for CachedOfflineRecognizer {
    fn drop(&mut self) {
        self.is_cached.store(false, Ordering::Release);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum OfflineRecognizerUse {
    Live,
    Batch,
}

pub(crate) struct AcquiredOfflineRecognizer {
    // Field order matters: refresh `last_used_at` before releasing the `recognizer` Arc.
    pub _touch_on_drop: TouchOnDrop,
    pub recognizer: Arc<SafeOfflineRecognizer>,
    pub provider: Option<String>,
    pub created: bool,
    pub model_entry_id: String,
    pub load_measurement: Option<CompletedLoadMeasurement>,
    pub shared_recognizer_refs: Arc<AtomicUsize>,
}

type OfflineRecognizerCache = Vec<CachedOfflineRecognizer>;
type OfflineFallbackCache = Vec<OfflineFallbackEntry>;
type CachedPunctuation = Option<(PathBuf, GuardedBatchModel<dyn PunctuationModel>)>;
type CachedAligner = Option<(PathBuf, GuardedBatchModel<dyn SegmentAlignerPort>)>;

static OFFLINE_RECOGNIZER_CACHE: LazyLock<Mutex<OfflineRecognizerCache>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

static ACTIVE_CUDA_OFFLINE_REFS: LazyLock<Mutex<Vec<std::sync::Weak<SafeOfflineRecognizer>>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

static OFFLINE_FALLBACK_PROVIDER: LazyLock<Mutex<OfflineFallbackCache>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

static PUNCTUATION_CACHE: LazyLock<Mutex<CachedPunctuation>> = LazyLock::new(|| Mutex::new(None));

static ALIGNER_CACHE: LazyLock<Mutex<CachedAligner>> = LazyLock::new(|| Mutex::new(None));

fn offline_model_lease_counter<T: Send + Sync + 'static>(
    recognizer: &Arc<T>,
    shared_recognizer_refs: &Arc<AtomicUsize>,
    is_cached: &Arc<AtomicBool>,
) -> LeaseCounter {
    let weak_recognizer = Arc::downgrade(recognizer);
    let weak_shared_recognizer_refs = Arc::downgrade(shared_recognizer_refs);
    let weak_is_cached = Arc::downgrade(is_cached);
    LeaseCounter::from_fn(move || {
        let cache_ref = weak_is_cached
            .upgrade()
            .is_some_and(|is_cached| is_cached.load(Ordering::Acquire))
            as usize;
        let shared_refs = weak_shared_recognizer_refs
            .upgrade()
            .map(|counter| counter.load(Ordering::Relaxed))
            .unwrap_or(0);
        weak_recognizer
            .strong_count()
            .saturating_sub(cache_ref + shared_refs)
    })
}

pub(crate) fn offline_model_entry_id(
    key: &OfflineRecognizerCacheKey,
    provider_label: &str,
) -> String {
    let canonical_path = key
        .model_path
        .canonicalize()
        .unwrap_or_else(|_| key.model_path.clone());
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    };
    mix(&key.num_threads.to_le_bytes());
    mix(&[u8::from(key.enable_itn)]);
    mix(key.language.as_bytes());
    if let Some(hotwords) = key.hotwords.as_deref() {
        mix(hotwords.as_bytes());
    }
    if let Some(fc) = key.file_config.as_ref() {
        for name in fc.file_names() {
            mix(name.as_bytes());
        }
    }
    format!(
        "asr_offline:{}:{}:{}:{hash:016x}",
        canonical_path.display(),
        key.model_type,
        provider_label
    )
}

pub(crate) fn get_or_create_offline_recognizer(
    key: OfflineRecognizerCacheKey,
    usage: OfflineRecognizerUse,
) -> Result<AcquiredOfflineRecognizer, AsrPortError> {
    let provider_label = key.provider.clone().unwrap_or_else(|| "cpu".to_string());
    let model_entry_id = offline_model_entry_id(&key, &provider_label);
    let mut cache = OFFLINE_RECOGNIZER_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(cached) = cache.iter_mut().find(|cached| cached.key == key) {
        let cached_model_entry_id = cached.model_entry_id.clone();
        *cached
            .entry
            .last_used_at
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Instant::now();
        let registry = ModelMemoryRegistry::global();
        registry.touch_model(&cached_model_entry_id);
        registry.set_model_family(
            &cached_model_entry_id,
            if cached.shared_recognizer_refs.load(Ordering::Acquire) > 0
                || usage == OfflineRecognizerUse::Live
            {
                ModelFamily::AsrStreaming
            } else {
                ModelFamily::AsrBatch
            },
        );
        return Ok(AcquiredOfflineRecognizer {
            recognizer: Arc::clone(&cached.entry.model),
            provider: key.provider.clone(),
            created: false,
            model_entry_id: cached_model_entry_id,
            load_measurement: None,
            shared_recognizer_refs: Arc::clone(&cached.shared_recognizer_refs),
            _touch_on_drop: TouchOnDrop(Arc::clone(&cached.entry.last_used_at)),
        });
    }

    let registry = ModelMemoryRegistry::global();
    let window = registry.begin_load_window();
    let model_type = build_offline_model_config(
        &key.model_path,
        &key.model_type,
        &key.file_config,
        key.enable_itn,
        &key.language,
        key.hotwords.clone(),
    )?;

    let recognizer = Arc::new(create_offline_recognizer(
        model_type,
        key.num_threads,
        key.provider.as_deref(),
    )?);

    let file_size_mb = path_size_mb(&key.model_path);
    let is_gpu = !provider_label.eq_ignore_ascii_case("cpu");
    if provider_label.eq_ignore_ascii_case("cuda")
        && let Ok(mut refs) = ACTIVE_CUDA_OFFLINE_REFS.lock()
    {
        refs.retain(|weak| weak.strong_count() > 0);
        refs.push(Arc::downgrade(&recognizer));
    }
    let measured = registry.finish_load_window(
        window,
        &ModelMemoryEstimationHint {
            execution_provider: provider_label.clone(),
            uses_mmap: false,
            file_size_mb,
            kv_cache_estimate_mb: None,
            gpu_offload_ratio: Some(if is_gpu { 0.8 } else { 0.0 }),
        },
    );
    let shared_recognizer_refs = Arc::new(AtomicUsize::new(0));
    let is_cached = Arc::new(AtomicBool::new(true));
    let lease_counter =
        offline_model_lease_counter(&recognizer, &shared_recognizer_refs, &is_cached);
    let guard = registry.register_model(RegisteredModelSpec {
        id: model_entry_id.clone(),
        family: if usage == OfflineRecognizerUse::Live {
            ModelFamily::AsrStreaming
        } else {
            ModelFamily::AsrBatch
        },
        display_name: key
            .model_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&key.model_type)
            .to_string(),
        model_path: key.model_path.to_string_lossy().into_owned(),
        execution_provider: provider_label,
        uses_mmap: false,
        file_size_mb,
        ram_delta_mb: measured.ram_delta_mb,
        vram_delta_mb: measured.vram_delta_mb,
        estimated_ram_mb: measured.estimated_ram_mb,
        estimated_vram_mb: measured.estimated_vram_mb,
        attribution_confidence: measured.attribution_confidence,
        active_leases: None,
        lease_counter: Some(lease_counter),
        default_leases: 0,
    });

    // Intentionally evict unleased idle offline recognizers before inserting a new one to
    // bound peak RAM/VRAM usage across large ASR models, independent of the idle TTL policy.
    cache.retain(|cached| keep_offline_cache_entry(Arc::strong_count(&cached.entry.model)));
    let last_used_at = Arc::new(Mutex::new(Instant::now()));
    cache.push(CachedOfflineRecognizer {
        key: key.clone(),
        entry: GuardedBatchModel {
            model: Arc::clone(&recognizer),
            model_entry_id: model_entry_id.clone(),
            last_used_at: Arc::clone(&last_used_at),
            _memory_guard: guard,
        },
        model_entry_id: model_entry_id.clone(),
        shared_recognizer_refs: Arc::clone(&shared_recognizer_refs),
        is_cached,
    });
    prune_offline_fallback_entries(&cache);
    Ok(AcquiredOfflineRecognizer {
        recognizer,
        provider: key.provider.clone(),
        created: true,
        model_entry_id,
        load_measurement: Some(measured),
        shared_recognizer_refs,
        _touch_on_drop: TouchOnDrop(last_used_at),
    })
}

pub(crate) type AcquiredPunctuation = (Arc<dyn PunctuationModel>, TouchOnDrop);
pub(crate) type AcquiredAligner = (Arc<dyn SegmentAlignerPort>, TouchOnDrop);

pub(crate) fn get_or_create_punctuation(
    engines: &PunctuationEngineSet,
    path: Option<&Path>,
) -> Result<Option<AcquiredPunctuation>, AsrPortError> {
    let Some(path) = path else {
        return Ok(None);
    };
    if path.as_os_str().is_empty() {
        return Ok(None);
    }
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let model_id = format!("punct_batch:{}", canonical.display());
    let mut cache = PUNCTUATION_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, entry)) = cache
        .as_ref()
        .filter(|(cached_path, _)| cached_path == &canonical)
    {
        *entry.last_used_at.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        ModelMemoryRegistry::global().touch_model(&model_id);
        return Ok(Some((
            Arc::clone(&entry.model),
            TouchOnDrop(Arc::clone(&entry.last_used_at)),
        )));
    }
    *cache = None;
    let registry = ModelMemoryRegistry::global();
    let window = registry.begin_load_window();
    if let Some(loaded) = load_configured_punctuation(engines, Some(&canonical))? {
        let file_size_mb = path_size_mb(&canonical);
        let measured = registry.finish_load_window(
            window,
            &ModelMemoryEstimationHint {
                execution_provider: "cpu".to_string(),
                uses_mmap: false,
                file_size_mb,
                kv_cache_estimate_mb: None,
                gpu_offload_ratio: Some(0.0),
            },
        );
        let guard = registry.register_model(RegisteredModelSpec {
            id: model_id.clone(),
            family: ModelFamily::Punctuation,
            display_name: canonical
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Punctuation")
                .to_string(),
            model_path: canonical.to_string_lossy().into_owned(),
            execution_provider: "cpu".to_string(),
            uses_mmap: false,
            file_size_mb,
            ram_delta_mb: measured.ram_delta_mb,
            vram_delta_mb: measured.vram_delta_mb,
            estimated_ram_mb: measured.estimated_ram_mb,
            estimated_vram_mb: measured.estimated_vram_mb,
            attribution_confidence: measured.attribution_confidence,
            active_leases: None,
            lease_counter: Some(LeaseCounter::from_arc_refs(&loaded)),
            default_leases: 0,
        });
        let last_used_at = Arc::new(Mutex::new(Instant::now()));
        *cache = Some((
            canonical,
            GuardedBatchModel {
                model: Arc::clone(&loaded),
                model_entry_id: model_id,
                last_used_at: Arc::clone(&last_used_at),
                _memory_guard: guard,
            },
        ));
        Ok(Some((loaded, TouchOnDrop(last_used_at))))
    } else {
        drop(window);
        *cache = None;
        Ok(None)
    }
}

pub(crate) fn get_or_create_aligner(
    engines: &AlignerEngineSet,
    path: Option<&Path>,
) -> Result<Option<AcquiredAligner>, AsrPortError> {
    let Some(path) = path else {
        return Ok(None);
    };
    if path.as_os_str().is_empty() {
        return Ok(None);
    }
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let model_id = format!("aligner:{}", canonical.display());
    let mut cache = ALIGNER_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, entry)) = cache
        .as_ref()
        .filter(|(cached_path, _)| cached_path == &canonical)
    {
        *entry.last_used_at.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        ModelMemoryRegistry::global().touch_model(&model_id);
        return Ok(Some((
            Arc::clone(&entry.model),
            TouchOnDrop(Arc::clone(&entry.last_used_at)),
        )));
    }
    *cache = None;
    let registry = ModelMemoryRegistry::global();
    let window = registry.begin_load_window();
    if let Some(loaded) = load_configured_aligner(engines, Some(&canonical))
        .map_err(|err| AsrPortError::new(AsrPortErrorKind::Model, err.to_string()))?
    {
        let file_size_mb = path_size_mb(&canonical);
        let measured = registry.finish_load_window(
            window,
            &ModelMemoryEstimationHint {
                execution_provider: "cpu".to_string(),
                uses_mmap: false,
                file_size_mb,
                kv_cache_estimate_mb: None,
                gpu_offload_ratio: Some(0.0),
            },
        );
        let guard = registry.register_model(RegisteredModelSpec {
            id: model_id.clone(),
            family: ModelFamily::Aligner,
            display_name: canonical
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Aligner")
                .to_string(),
            model_path: canonical.to_string_lossy().into_owned(),
            execution_provider: "cpu".to_string(),
            uses_mmap: false,
            file_size_mb,
            ram_delta_mb: measured.ram_delta_mb,
            vram_delta_mb: measured.vram_delta_mb,
            estimated_ram_mb: measured.estimated_ram_mb,
            estimated_vram_mb: measured.estimated_vram_mb,
            attribution_confidence: measured.attribution_confidence,
            active_leases: None,
            lease_counter: Some(LeaseCounter::from_arc_refs(&loaded)),
            default_leases: 0,
        });
        let last_used_at = Arc::new(Mutex::new(Instant::now()));
        *cache = Some((
            canonical,
            GuardedBatchModel {
                model: Arc::clone(&loaded),
                model_entry_id: model_id,
                last_used_at: Arc::clone(&last_used_at),
                _memory_guard: guard,
            },
        ));
        Ok(Some((loaded, TouchOnDrop(last_used_at))))
    } else {
        drop(window);
        *cache = None;
        Ok(None)
    }
}

fn should_retain_batch_cache_entry(
    strong_count: usize,
    idle_elapsed: Duration,
    max_idle: Option<Duration>,
) -> bool {
    if keep_offline_cache_entry(strong_count) {
        return true;
    }
    if let Some(ttl) = max_idle
        && idle_elapsed < ttl
    {
        return true;
    }
    false
}

pub fn prune_idle_offline_batch_caches_with_policy(
    max_idle: Option<Duration>,
) -> Vec<EvictedModelSummary> {
    let evicted_recognizers = {
        let mut cache = OFFLINE_RECOGNIZER_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut retained = Vec::with_capacity(cache.len());
        let mut dropped = Vec::new();
        for cached in cache.drain(..) {
            let idle_elapsed = cached
                .entry
                .last_used_at
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .elapsed();
            if should_retain_batch_cache_entry(
                Arc::strong_count(&cached.entry.model),
                idle_elapsed,
                max_idle,
            ) {
                retained.push(cached);
            } else {
                dropped.push(cached);
            }
        }
        *cache = retained;
        prune_offline_fallback_entries(&cache);
        dropped
    };

    let evicted_punct = {
        let mut punct = PUNCTUATION_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let should_evict = punct.as_ref().is_some_and(|(_, entry)| {
            let idle_elapsed = entry
                .last_used_at
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .elapsed();
            !should_retain_batch_cache_entry(
                Arc::strong_count(&entry.model),
                idle_elapsed,
                max_idle,
            )
        });
        if should_evict { punct.take() } else { None }
    };

    let evicted_aligner = {
        let mut aligner = ALIGNER_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let should_evict = aligner.as_ref().is_some_and(|(_, entry)| {
            let idle_elapsed = entry
                .last_used_at
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .elapsed();
            !should_retain_batch_cache_entry(
                Arc::strong_count(&entry.model),
                idle_elapsed,
                max_idle,
            )
        });
        if should_evict { aligner.take() } else { None }
    };

    let registry = ModelMemoryRegistry::global();
    let mut summaries = Vec::new();
    for cached in &evicted_recognizers {
        summaries.push(
            registry
                .entry_summary_for_id(&cached.model_entry_id)
                .unwrap_or(EvictedModelSummary {
                    id: cached.model_entry_id.clone(),
                    family: if cached.shared_recognizer_refs.load(Ordering::Acquire) > 0 {
                        ModelFamily::AsrStreaming
                    } else {
                        ModelFamily::AsrBatch
                    },
                    display_name: cached.model_entry_id.clone(),
                    estimated_ram_mb: None,
                    estimated_vram_mb: None,
                }),
        );
    }
    if let Some((_, entry)) = &evicted_punct {
        summaries.push(
            registry
                .entry_summary_for_id(&entry.model_entry_id)
                .unwrap_or(EvictedModelSummary {
                    id: entry.model_entry_id.clone(),
                    family: ModelFamily::Punctuation,
                    display_name: entry.model_entry_id.clone(),
                    estimated_ram_mb: None,
                    estimated_vram_mb: None,
                }),
        );
    }
    if let Some((_, entry)) = &evicted_aligner {
        summaries.push(
            registry
                .entry_summary_for_id(&entry.model_entry_id)
                .unwrap_or(EvictedModelSummary {
                    id: entry.model_entry_id.clone(),
                    family: ModelFamily::Aligner,
                    display_name: entry.model_entry_id.clone(),
                    estimated_ram_mb: None,
                    estimated_vram_mb: None,
                }),
        );
    }

    drop(evicted_recognizers);
    drop(evicted_punct);
    drop(evicted_aligner);
    summaries
}

pub fn prune_idle_offline_batch_caches() {
    let _ = prune_idle_offline_batch_caches_with_policy(None);
}

fn keep_offline_cache_entry(strong_count: usize) -> bool {
    strong_count > 1
}

/// Evicts only the specific cached offline recognizer matching `target` when it has
/// zero active leases (`strong_count <= 1`), leaving unrelated idle batch models intact.
pub(crate) fn prune_idle_offline_recognizer_if_unleased(
    target: &std::sync::Weak<SafeOfflineRecognizer>,
) {
    let evicted = {
        let mut cache = OFFLINE_RECOGNIZER_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let target_ptr = target.as_ptr();
        let mut retained = Vec::with_capacity(cache.len());
        let mut dropped = Vec::new();
        for cached in cache.drain(..) {
            let is_target = std::ptr::eq(Arc::as_ptr(&cached.entry.model), target_ptr);
            if is_target && !keep_offline_cache_entry(Arc::strong_count(&cached.entry.model)) {
                dropped.push(cached);
            } else {
                retained.push(cached);
            }
        }
        *cache = retained;
        if !dropped.is_empty() {
            prune_offline_fallback_entries(&cache);
        }
        dropped
    };
    drop(evicted);
}

pub(crate) fn offline_recognizer_lease_counter(
    key: &OfflineRecognizerCacheKey,
) -> Option<LeaseCounter> {
    let cache = OFFLINE_RECOGNIZER_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    cache
        .iter()
        .find(|cached| cached.key == *key)
        .map(|cached| {
            offline_model_lease_counter(
                &cached.entry.model,
                &cached.shared_recognizer_refs,
                &cached.is_cached,
            )
        })
}

fn prune_offline_fallback_entries(cache: &[CachedOfflineRecognizer]) {
    let mut fallback = OFFLINE_FALLBACK_PROVIDER
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    fallback.retain(|entry| {
        cache.iter().any(|cached| {
            cached.key.matches_config(&entry.base_key)
                && cached.key.provider == entry.fallback_provider
                && cached.key.cuda_addon_epoch == entry.cuda_addon_epoch
        })
    });
}

pub fn prune_offline_batch_caches() {
    let evicted_recognizers: Vec<CachedOfflineRecognizer> = {
        let mut cache = OFFLINE_RECOGNIZER_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        cache.drain(..).collect()
    };
    {
        let mut fallback = OFFLINE_FALLBACK_PROVIDER
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        fallback.clear();
    }
    let evicted_punct = {
        let mut punct = PUNCTUATION_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        punct.take()
    };
    let evicted_aligner = {
        let mut aligner = ALIGNER_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        aligner.take()
    };
    drop(evicted_recognizers);
    drop(evicted_punct);
    drop(evicted_aligner);
}

fn select_offline_provider_candidates(
    base_key: &OfflineRecognizerCacheKey,
    gpu_plan: &GpuAccelerationPlan,
    current_epoch: u64,
    cached_keys: &[OfflineRecognizerCacheKey],
    fallback_entries: &mut Vec<OfflineFallbackEntry>,
) -> Vec<Option<String>> {
    let options = gpu_plan.provider_options();
    let primary_provider = options.first().cloned().flatten();

    fallback_entries.retain(|entry| {
        entry.cuda_addon_epoch == current_epoch
            && cached_keys.iter().any(|cached| {
                cached.matches_config(&entry.base_key)
                    && cached.provider == entry.fallback_provider
                    && cached.cuda_addon_epoch == current_epoch
            })
    });

    if cached_keys.iter().any(|cached| {
        cached.matches_config(base_key)
            && cached.provider == primary_provider
            && cached.cuda_addon_epoch == current_epoch
    }) {
        return vec![primary_provider];
    }

    if let Some(entry) = fallback_entries.iter().find(|entry| {
        entry.base_key.matches_config(base_key)
            && entry.primary_provider == primary_provider
            && entry.cuda_addon_epoch == current_epoch
            && options.contains(&entry.fallback_provider)
    }) {
        return vec![entry.fallback_provider.clone()];
    }

    options
}

pub(crate) async fn acquire_offline_recognizer_for_gpu_plan<F>(
    base_key: OfflineRecognizerCacheKey,
    gpu_acceleration: Option<&str>,
    log_prefix: &str,
    mut is_cancelled: F,
    usage: OfflineRecognizerUse,
) -> Result<AcquiredOfflineRecognizer, AsrPortError>
where
    F: FnMut() -> bool,
{
    let is_int8 = is_int8_model(&base_key.model_path, base_key.file_config.as_ref());
    let gpu_plan = resolve_gpu_acceleration_plan(gpu_acceleration, is_int8).await;
    let current_epoch = sona_core::runtime::cuda_addon::cuda_addon_epoch();
    let primary_provider = gpu_plan.provider_options().first().cloned().flatten();

    let candidates = {
        let cache = OFFLINE_RECOGNIZER_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut fallback = OFFLINE_FALLBACK_PROVIDER
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let cached_keys: Vec<_> = cache.iter().map(|cached| cached.key.clone()).collect();
        select_offline_provider_candidates(
            &base_key,
            &gpu_plan,
            current_epoch,
            &cached_keys,
            &mut fallback,
        )
    };

    let mut last_error = None;
    let mut fallback_notice: Option<GpuFallbackNotice> = None;
    let mut active_recognizer = None;
    let mut active_provider: Option<String> = None;

    for provider in candidates {
        if is_cancelled() {
            return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
        }
        let cache_key = base_key.with_provider_and_epoch(provider.clone(), current_epoch);
        let load_res =
            tokio::task::spawn_blocking(move || get_or_create_offline_recognizer(cache_key, usage))
                .await
                .map_err(|join_err| {
                    AsrPortError::runtime(format!(
                        "Sherpa-ONNX offline recognizer load task panicked: {join_err}"
                    ))
                })?;
        match load_res {
            Ok(acquired) => {
                active_provider = provider;
                active_recognizer = Some(acquired);
                break;
            }
            Err(error)
                if provider
                    .as_deref()
                    .map(|p| gpu_plan.should_retry_after_failure(p))
                    .unwrap_or(false) =>
            {
                let failed_provider = provider.as_deref().unwrap_or("unknown");
                fallback_notice = Some(GpuFallbackNotice::cpu_fallback(
                    failed_provider,
                    error.to_string(),
                ));
                last_error = Some(error);
            }
            Err(error) => return Err(error),
        }
    }

    let acquired = match active_recognizer {
        Some(r) => r,
        None => {
            return Err(
                last_error.unwrap_or_else(|| AsrPortError::runtime("Recognizer creation failed."))
            );
        }
    };

    if active_provider != primary_provider {
        let mut fallback = OFFLINE_FALLBACK_PROVIDER
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        fallback.retain(|entry| {
            !(entry.base_key.matches_config(&base_key)
                && entry.primary_provider == primary_provider
                && entry.cuda_addon_epoch == current_epoch)
        });
        fallback.push(OfflineFallbackEntry {
            base_key: base_key.base_config_key(),
            primary_provider,
            cuda_addon_epoch: current_epoch,
            fallback_provider: active_provider.clone(),
        });
    }

    if let Some(notice) = fallback_notice.take() {
        let to_provider = active_provider.as_deref().unwrap_or(&notice.to_provider);
        log::warn!(
            "{} {log_prefix} initialization failed, falling back to {}: {}",
            notice.from_provider,
            to_provider,
            notice.error
        );
    }

    Ok(acquired)
}

/// Returns whether a cached or in-flight offline recognizer bound to `"cuda"` still has live callers.
pub fn has_active_cuda_offline_model() -> bool {
    let cache = OFFLINE_RECOGNIZER_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let cached_cuda_ptrs: Vec<_> = cache
        .iter()
        .filter_map(|cached| {
            cached
                .key
                .provider
                .as_deref()
                .is_some_and(|provider| provider.eq_ignore_ascii_case("cuda"))
                .then_some(Arc::as_ptr(&cached.entry.model))
        })
        .collect();
    if cache.iter().any(|cached| {
        cached
            .key
            .provider
            .as_deref()
            .is_some_and(|provider| provider.eq_ignore_ascii_case("cuda"))
            && Arc::strong_count(&cached.entry.model) > 1
    }) {
        return true;
    }
    ACTIVE_CUDA_OFFLINE_REFS.lock().is_ok_and(|mut refs| {
        refs.retain(|weak| weak.strong_count() > 0);
        refs.iter().any(|weak| {
            let ptr = weak.as_ptr();
            weak.strong_count() > 0 && !cached_cuda_ptrs.contains(&ptr)
        })
    })
}
#[derive(Clone)]
pub struct LocalBatchAsrAdapter {
    vad_engines: VadEngineSet,
    punctuation_engines: PunctuationEngineSet,
    aligner_engines: AlignerEngineSet,
}

impl Default for LocalBatchAsrAdapter {
    fn default() -> Self {
        Self {
            vad_engines: VadEngineSet::default(),
            punctuation_engines: PunctuationEngineSet::default(),
            aligner_engines: default_aligner_engines(),
        }
    }
}

pub fn default_aligner_engines() -> AlignerEngineSet {
    AlignerEngineSet::empty().register(Arc::new(crate::aligner::SherpaCtcAlignerEngine))
}

impl LocalBatchAsrAdapter {
    pub fn new(vad_engines: VadEngineSet, punctuation_engines: PunctuationEngineSet) -> Self {
        Self {
            vad_engines,
            punctuation_engines,
            aligner_engines: default_aligner_engines(),
        }
    }

    pub fn with_aligner_engines(mut self, aligner_engines: AlignerEngineSet) -> Self {
        self.aligner_engines = aligner_engines;
        self
    }

    /// Transcribes a batch plan in a single decode pass and degrades speaker
    /// diarization errors into a sanitized warning instead of failing the job.
    pub async fn transcribe_with_speaker_warning(
        &self,
        plan: BatchTranscribePlan,
    ) -> Result<(Vec<TranscriptSegment>, Option<String>), AsrPortError> {
        let job = BatchTranscriptionJob::from_plan(
            plan,
            &self.vad_engines,
            &self.punctuation_engines,
            &self.aligner_engines,
        )?;
        job.transcribe_with_speaker_warning(Arc::new(NoopBatchTranscriptionObserver))
            .await
    }
}

#[async_trait]
impl BatchTranscriberPort for LocalBatchAsrAdapter {
    async fn transcribe(
        &self,
        plan: BatchTranscribePlan,
    ) -> Result<Vec<TranscriptSegment>, AsrPortError> {
        let job = BatchTranscriptionJob::from_plan(
            plan,
            &self.vad_engines,
            &self.punctuation_engines,
            &self.aligner_engines,
        )?;
        job.transcribe(Arc::new(NoopBatchTranscriptionObserver))
            .await
    }

    async fn transcribe_with_observer(
        &self,
        plan: BatchTranscribePlan,
        observer: Arc<dyn BatchTranscriptionObserver>,
    ) -> Result<Vec<TranscriptSegment>, AsrPortError> {
        let job = BatchTranscriptionJob::from_plan(
            plan,
            &self.vad_engines,
            &self.punctuation_engines,
            &self.aligner_engines,
        )?;
        job.transcribe(observer).await
    }
}

#[derive(Clone)]
pub(crate) struct BatchTranscriptionJob {
    input_path: PathBuf,
    save_to_path: Option<PathBuf>,
    model_path: PathBuf,
    num_threads: i32,
    enable_itn: bool,
    language: String,
    punctuation_model: Option<PathBuf>,
    alignment_model: Option<PathBuf>,
    vad_model: Option<PathBuf>,
    vad_buffer: f32,
    batch_segmentation_mode: BatchSegmentationMode,
    model_type: String,
    file_config: Option<ModelFileConfig>,
    hotwords: Option<String>,
    speaker_processing: Option<sona_core::transcription::speaker::SpeakerProcessingConfig>,
    gpu_acceleration: Option<String>,
    quiet: bool,
    vad_engines: VadEngineSet,
    punct_engines: PunctuationEngineSet,
    aligner_engines: AlignerEngineSet,
    ffmpeg_enabled: bool,
    ffmpeg_path: Option<PathBuf>,
    stream_input_options: Option<sona_core::ports::asr::StreamInputOptions>,
}

impl BatchTranscriptionJob {
    pub(crate) fn from_plan(
        plan: BatchTranscribePlan,
        vad_engines: &VadEngineSet,
        punct_engines: &PunctuationEngineSet,
        aligner_engines: &AlignerEngineSet,
    ) -> Result<Self, AsrPortError> {
        if plan.engine != LocalAsrEngine::SherpaOnnx {
            return Err(local_asr_engine_mismatch(
                LocalAsrEngine::SherpaOnnx,
                plan.engine,
            ));
        }
        let is_stream = sona_core::history::is_network_url(&plan.input_path.to_string_lossy());
        if !is_stream && !plan.input_path.is_file() {
            return Err(AsrPortError::new(
                AsrPortErrorKind::InvalidRequest,
                format!(
                    "Input file must be an existing file: {}",
                    plan.input_path.display()
                ),
            ));
        }
        Ok(Self {
            input_path: plan.input_path,
            save_to_path: plan.save_to_path,
            model_path: PathBuf::from(plan.model_path),
            num_threads: plan.num_threads,
            enable_itn: plan.enable_itn,
            language: plan.language,
            punctuation_model: plan.punctuation_model.map(PathBuf::from),
            alignment_model: plan.alignment_model.map(PathBuf::from),
            vad_model: plan.vad_model.map(PathBuf::from),
            vad_buffer: plan.vad_buffer,
            batch_segmentation_mode: plan.batch_segmentation_mode,
            model_type: plan.model_type,
            file_config: plan.file_config,
            hotwords: plan.hotwords,
            speaker_processing: plan.speaker_processing,
            gpu_acceleration: plan.gpu_acceleration,
            quiet: plan.quiet,
            vad_engines: vad_engines.clone(),
            punct_engines: punct_engines.clone(),
            aligner_engines: aligner_engines.clone(),
            ffmpeg_enabled: plan.ffmpeg_enabled,
            ffmpeg_path: plan.ffmpeg_path.map(PathBuf::from),
            stream_input_options: plan.stream_input_options,
        })
    }

    async fn transcribe(
        self,
        observer: Arc<dyn BatchTranscriptionObserver>,
    ) -> Result<Vec<TranscriptSegment>, AsrPortError> {
        let (segments, _) = self.transcribe_inner(observer, true).await?;
        Ok(segments)
    }

    async fn transcribe_with_speaker_warning(
        self,
        observer: Arc<dyn BatchTranscriptionObserver>,
    ) -> Result<(Vec<TranscriptSegment>, Option<String>), AsrPortError> {
        self.transcribe_inner(observer, false).await
    }

    async fn transcribe_inner(
        self,
        observer: Arc<dyn BatchTranscriptionObserver>,
        fail_on_speaker_error: bool,
    ) -> Result<(Vec<TranscriptSegment>, Option<String>), AsrPortError> {
        if sona_core::history::is_network_url(&self.input_path.to_string_lossy()) {
            let stream_job: crate::stream_transcriber::StreamTranscriptionJob = self.into();
            return Ok((stream_job.transcribe(observer).await?, None));
        }

        let is_same_model = self
            .alignment_model
            .as_deref()
            .is_some_and(|align_path| is_same_model_target(align_path, &self.model_path));

        let aligner = if is_same_model {
            log::info!(
                "ASR model and CTC alignment model target the same model ({}); skipping redundant CTC alignment pass.",
                self.model_path.display()
            );
            None
        } else {
            let aligner_engines = self.aligner_engines.clone();
            let alignment_model = self.alignment_model.clone();
            tokio::task::spawn_blocking(move || {
                get_or_create_aligner(&aligner_engines, alignment_model.as_deref())
            })
            .await
            .map_err(|join_err| {
                AsrPortError::runtime(format!(
                    "Sherpa-ONNX aligner load task panicked: {join_err}"
                ))
            })??
        };
        let punct_engines = self.punct_engines.clone();
        let punctuation_model = self.punctuation_model.clone();
        let punctuation = tokio::task::spawn_blocking(move || {
            get_or_create_punctuation(&punct_engines, punctuation_model.as_deref())
        })
        .await
        .map_err(|join_err| {
            AsrPortError::runtime(format!(
                "Sherpa-ONNX punctuation load task panicked: {join_err}"
            ))
        })??;

        let (aligner, aligner_touch) = match aligner {
            Some((model, touch)) => (Some(model), Some(touch)),
            None => (None, None),
        };
        let (punctuation, punct_touch) = match punctuation {
            Some((model, touch)) => (Some(model), Some(touch)),
            None => (None, None),
        };

        if observer.is_cancelled() {
            return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
        }

        let base_key = OfflineRecognizerCacheKey {
            model_path: self.model_path.clone(),
            model_type: self.model_type.clone(),
            file_config: self.file_config.clone(),
            enable_itn: self.enable_itn,
            language: self.language.clone(),
            hotwords: self.hotwords.clone(),
            num_threads: self.num_threads,
            provider: None,
            cuda_addon_epoch: 0,
        };
        let recognizer = acquire_offline_recognizer_for_gpu_plan(
            base_key,
            self.gpu_acceleration.as_deref(),
            "recognizer",
            || observer.is_cancelled(),
            OfflineRecognizerUse::Batch,
        )
        .await?;

        self.transcribe_with_recognizer(
            Arc::clone(&recognizer.recognizer),
            aligner,
            aligner_touch,
            punctuation,
            punct_touch,
            observer,
            fail_on_speaker_error,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn transcribe_with_recognizer(
        &self,
        recognizer: Arc<SafeOfflineRecognizer>,
        aligner: Option<Arc<dyn SegmentAlignerPort>>,
        aligner_touch: Option<TouchOnDrop>,
        punctuation: Option<Arc<dyn PunctuationModel>>,
        punct_touch: Option<TouchOnDrop>,
        observer: Arc<dyn BatchTranscriptionObserver>,
        fail_on_speaker_error: bool,
    ) -> Result<(Vec<TranscriptSegment>, Option<String>), AsrPortError> {
        // Bind after parameters so touches refresh `last_used_at` before the Arcs drop.
        let _aligner_touch = aligner_touch;
        let _punct_touch = punct_touch;
        let progress_plan = LocalBatchProgressPlan::new(
            aligner.is_some(),
            self.speaker_processing.is_some(),
            self.save_to_path.is_some(),
        );
        let raw_samples = extract_and_resample_audio_with_options_cancellable(
            &self.input_path,
            16000,
            self.ffmpeg_enabled,
            self.ffmpeg_path.as_deref(),
            Some(observer.as_ref()),
        )
        .await?;
        observer.on_audio_duration_ms(raw_samples.len() as f64 / 16.0);
        observer.on_progress(progress_plan.decode_end);
        if observer.is_cancelled() {
            return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
        }
        let samples = Arc::new(raw_samples);
        let audio_writer = self.save_to_path.as_ref().and_then(|path| {
            sona_core::audio::wav::BackgroundWavWriter::from_samples(
                path.clone(),
                16000,
                samples.clone(),
            )
            .inspect_err(|error| log::error!("Failed to start retained audio writer: {error}"))
            .ok()
        });
        log::info!(
            "[BatchASR] audio_decoded instance_id={} samples={} sample_rate=16000 duration_s={:.3}",
            diagnostic_label(observer.diagnostic_id()),
            samples.len(),
            samples.len() as f64 / 16000.0,
        );
        let samples_clone = Arc::clone(&samples);
        let recognizer_clone = recognizer;
        let model_path_clone = self.model_path.clone();
        let punctuation_clone = punctuation;
        let vad_engines_clone = self.vad_engines.clone();
        let vad_model_clone = self.vad_model.clone();
        let vad_buffer = self.vad_buffer;
        let batch_segmentation_mode = self.batch_segmentation_mode;
        let observer_clone = Arc::clone(&observer);
        let asr_start_pct = progress_plan.vad_end;
        let asr_end_pct = progress_plan.asr_end;

        let segments = tokio::task::spawn_blocking(move || {
            transcribe_samples(
                &samples_clone,
                &recognizer_clone,
                &model_path_clone,
                punctuation_clone.as_deref(),
                &vad_engines_clone,
                vad_model_clone.as_deref(),
                vad_buffer,
                batch_segmentation_mode,
                asr_start_pct,
                asr_end_pct,
                observer_clone.as_ref(),
            )
        })
        .await
        .map_err(|join_err| {
            AsrPortError::runtime(format!(
                "Sherpa-ONNX batch worker task panicked: {join_err}"
            ))
        })??;
        if observer.is_cancelled() {
            return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
        }
        let segments_refined = aligner.is_some() || self.speaker_processing.is_some();
        let segments = if let Some(aligner) = aligner {
            observer.on_progress(progress_plan.asr_end);
            let aligned = match aligner.align_segments(&samples, 16000, &segments).await {
                Ok(aligned) => aligned,
                Err(err) => {
                    log::warn!(
                        "Forced alignment failed, falling back to unaligned segments: {err}"
                    );
                    segments
                }
            };
            observer.on_progress(progress_plan.align_end);
            aligned
        } else {
            segments
        };
        if observer.is_cancelled() {
            return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
        }
        let (segments, speaker_warning) = if self.speaker_processing.is_some() {
            let samples_for_speaker = Arc::clone(&samples);
            let segments_for_speaker = segments.clone();
            let speaker_cfg = self.speaker_processing.clone();
            let speaker_res = tokio::task::spawn_blocking(move || {
                crate::speaker_processing::annotate_segments_with_speakers(
                    &samples_for_speaker,
                    &segments_for_speaker,
                    speaker_cfg.as_ref(),
                )
            })
            .await
            .map_err(|join_err| {
                AsrPortError::runtime(format!(
                    "Sherpa-ONNX speaker diarization task panicked: {join_err}"
                ))
            })?;
            match speaker_res {
                Ok(annotated) => (annotated, None),
                Err(error) if !fail_on_speaker_error => {
                    let message =
                        sona_core::runtime::logging::sanitize_log_text(&error.to_string());
                    log::warn!(
                        "[LocalBatchASR] speaker diarization degraded gracefully: {message}"
                    );
                    (segments, Some(message))
                }
                Err(error) => return Err(error),
            }
        } else {
            (segments, None)
        };
        if self.speaker_processing.is_some() {
            observer.on_progress(progress_plan.speaker_end);
        }
        if observer.is_cancelled() {
            return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
        }
        if segments_refined {
            observer.on_transcript_update(&TranscriptUpdate {
                remove_ids: Vec::new(),
                upsert_segments: segments.clone(),
            });
        }
        if let Some(writer) = audio_writer {
            tokio::select! {
                result = writer.finish_async() => {
                    if let Err(error) = result {
                        log::error!("Failed to save processed audio: {error}");
                    }
                }
                _ = crate::stream_transcriber::wait_for_cancellation(observer.as_ref()) => {
                    return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
                }
            }
        }
        observer.on_progress(progress_plan.finalize_end);
        Ok((segments, speaker_warning))
    }
}

#[derive(Clone, Copy, Debug)]
struct LocalBatchProgressPlan {
    decode_end: f32,
    vad_end: f32,
    asr_end: f32,
    align_end: f32,
    speaker_end: f32,
    finalize_end: f32,
}

impl LocalBatchProgressPlan {
    fn new(has_aligner: bool, has_speaker: bool, has_save_audio: bool) -> Self {
        let decode_end = 8.0;
        let vad_end = 12.0;
        let finalize_span = if has_save_audio { 2.0 } else { 0.0 };
        let align_span = if has_aligner { 8.0 } else { 0.0 };
        let speaker_span = if has_speaker { 8.0 } else { 0.0 };
        let finalize_end = 100.0;
        let speaker_end = finalize_end - finalize_span;
        let align_end = speaker_end - speaker_span;
        let asr_end = align_end - align_span;
        Self {
            decode_end,
            vad_end,
            asr_end,
            align_end,
            speaker_end,
            finalize_end,
        }
    }

    fn asr_progress(
        asr_start: f32,
        asr_end: f32,
        completed_speech_s: f32,
        total_speech_s: f32,
    ) -> f32 {
        let ratio = if total_speech_s > 0.0 {
            (completed_speech_s / total_speech_s).clamp(0.0, 1.0)
        } else {
            1.0
        };
        asr_start + ratio * (asr_end - asr_start)
    }
}

#[allow(clippy::too_many_arguments)]
fn transcribe_samples(
    samples: &[f32],
    recognizer: &SafeOfflineRecognizer,
    model_path: &Path,
    punctuation: Option<&dyn PunctuationModel>,
    vad_engines: &VadEngineSet,
    vad_model: Option<&Path>,
    vad_buffer: f32,
    batch_segmentation_mode: BatchSegmentationMode,
    asr_start_pct: f32,
    asr_end_pct: f32,
    observer: &dyn BatchTranscriptionObserver,
) -> Result<Vec<TranscriptSegment>, AsrPortError> {
    let is_funasr_nano = recognizer.model_type() == "funasr-nano";
    let batch_segmentation_mode = if is_batch_vad_forced_model(recognizer.model_type(), model_path)
    {
        BatchSegmentationMode::Vad
    } else {
        batch_segmentation_mode
    };
    let vad_engine = vad_engines.resolve(vad_model);
    let mut vad_options = VadDetectionOptions::batch_defaults(vad_model.unwrap_or(Path::new("")));
    vad_options.buffer_seconds = vad_buffer;
    let audio_segments = plan_batch_audio(
        samples,
        BATCH_SEGMENTATION_SAMPLE_RATE,
        batch_segmentation_mode,
        vad_engine.as_deref(),
        &vad_options,
    );
    observer.on_progress(asr_start_pct);
    let effective_punctuation = if is_funasr_nano { None } else { punctuation };
    let diagnostic_id = diagnostic_label(observer.diagnostic_id());
    log::info!(
        "[BatchASR] segmentation instance_id={} mode={:?} vad_available={} slices={} duration_s={:.3}",
        diagnostic_id,
        batch_segmentation_mode,
        vad_engine.is_some(),
        audio_segments.len(),
        samples.len() as f64 / 16000.0,
    );

    let total_speech_duration: f32 = audio_segments.iter().map(|seg| seg.duration.max(0.0)).sum();
    let mut completed_speech_duration: f32 = 0.0;
    let mut results = Vec::new();
    for segment in audio_segments {
        log::debug!(
            "[BatchASR] slice_start instance_id={diagnostic_id} start_s={:.3} duration_s={:.3}",
            segment.start_time,
            segment.duration
        );
        if observer.is_cancelled() {
            return Err(AsrPortError::runtime("Task cancelled.").with_code("TASK_CANCELLED"));
        }
        if let Some(result) = decode_offline_samples(recognizer, &samples[segment.samples.clone()])
        {
            let cleaned_text = normalize_recognizer_text(&result.text);
            if cleaned_text.is_empty() {
                log::debug!(
                    "[BatchASR] slice_skipped instance_id={diagnostic_id} start_s={:.3} duration_s={:.3} reason=empty_recognition",
                    segment.start_time,
                    segment.duration
                );
            } else {
                let text = finalize_transcript_text(&cleaned_text, effective_punctuation);
                if text.is_empty() {
                    log::debug!(
                        "[BatchASR] slice_skipped instance_id={diagnostic_id} start_s={:.3} duration_s={:.3} reason=empty_after_punctuation",
                        segment.start_time,
                        segment.duration
                    );
                } else {
                    let timestamps_abs = result.timestamps.as_ref().map(|timestamps| {
                        timestamps
                            .iter()
                            .map(|timestamp| *timestamp + segment.start_time)
                            .collect::<Vec<_>>()
                    });
                    let durations = result
                        .durations
                        .filter(|d| !d.is_empty() && d.len() == result.tokens.len())
                        .or_else(|| {
                            timestamps_abs.as_ref().and_then(|timestamps| {
                                synthesize_durations(timestamps, segment.end_time())
                            })
                        });

                    let mut transcript_segment = TranscriptSegment {
                        id: uuid::Uuid::new_v4().to_string(),
                        text,
                        start: segment.start_time as f64,
                        end: segment.end_time() as f64,
                        is_final: true,
                        timing: None,
                        tokens: Some(result.tokens),
                        timestamps: timestamps_abs,
                        durations,
                        translation: None,
                        draft_translation: None,
                        speaker: None,
                        speaker_attribution: None,
                    };

                    ensure_transcript_segment_timing(&mut transcript_segment);
                    observer.on_transcript_update(&TranscriptUpdate {
                        remove_ids: Vec::new(),
                        upsert_segments: vec![transcript_segment.clone()],
                    });
                    results.push(transcript_segment);
                }
            }
        } else {
            log::warn!(
                "[BatchASR] slice_skipped instance_id={diagnostic_id} start_s={:.3} duration_s={:.3} reason=no_result",
                segment.start_time,
                segment.duration
            );
        }
        completed_speech_duration += segment.duration.max(0.0);
        observer.on_progress(LocalBatchProgressPlan::asr_progress(
            asr_start_pct,
            asr_end_pct,
            completed_speech_duration,
            total_speech_duration,
        ));
    }

    Ok(results)
}

pub(crate) fn finalize_transcript_text(
    cleaned_text: &str,
    punctuation: Option<&dyn PunctuationModel>,
) -> String {
    let result = cleaned_text.trim().to_string();
    if result.is_empty() {
        return result;
    }

    apply_optional_punctuation(punctuation, &result)
}

fn is_rumble_model_path(model_path: &Path) -> bool {
    let matches_component = |p: &Path| {
        p.file_name().and_then(|n| n.to_str()).is_some_and(|s| {
            s.to_ascii_lowercase()
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|token| token == "rumble")
        })
    };
    if matches_component(model_path) {
        return true;
    }
    model_path.is_file() && model_path.parent().is_some_and(matches_component)
}

fn is_batch_vad_forced_model(model_type: &str, model_path: &Path) -> bool {
    // Rumble-2-Flash reuses the qwen3-asr runtime type, but its catalog rules require VAD.
    if is_rumble_model_path(model_path) {
        return true;
    }
    !matches!(model_type, "qwen3-asr" | "parakeet-tdt")
}

fn is_same_model_target(path_a: &Path, path_b: &Path) -> bool {
    let can_a = std::fs::canonicalize(path_a).unwrap_or_else(|_| path_a.to_path_buf());
    let can_b = std::fs::canonicalize(path_b).unwrap_or_else(|_| path_b.to_path_buf());

    if can_a == can_b {
        return true;
    }

    let a_is_file = can_a.is_file();
    let b_is_file = can_b.is_file();

    // If both are files or both are directories, but not equal, they are distinct.
    if (a_is_file && b_is_file) || (!a_is_file && !b_is_file) {
        return false;
    }

    // Exactly one is a file and one is a directory.
    // The file is the same model target if it lives directly inside that directory
    // and is a recognized model file (e.g., model.onnx, model.int8.onnx).
    let (file_path, dir_path) = if a_is_file {
        (&can_a, &can_b)
    } else {
        (&can_b, &can_a)
    };

    if let Ok(resolved_onnx) = crate::audio::resolve_model_onnx_path(dir_path) {
        let can_resolved = std::fs::canonicalize(&resolved_onnx).unwrap_or(resolved_onnx);
        if &can_resolved == file_path {
            return true;
        }
    }

    if file_path.parent() == Some(dir_path)
        && let Some(file_name) = file_path.file_name().and_then(|n| n.to_str())
    {
        return matches!(
            file_name,
            "model.onnx" | "model.int8.onnx" | "model.fp16.onnx"
        );
    }

    false
}
impl From<BatchTranscriptionJob> for crate::stream_transcriber::StreamTranscriptionJob {
    fn from(job: BatchTranscriptionJob) -> Self {
        Self {
            url: job.input_path.to_string_lossy().to_string(),
            save_to_path: job.save_to_path,
            model_path: job.model_path,
            num_threads: job.num_threads,
            enable_itn: job.enable_itn,
            language: job.language,
            punctuation_model: job.punctuation_model,
            alignment_model: job.alignment_model,
            vad_model: job.vad_model,
            vad_buffer: job.vad_buffer,
            batch_segmentation_mode: job.batch_segmentation_mode,
            model_type: job.model_type,
            file_config: job.file_config,
            hotwords: job.hotwords,
            speaker_processing: job.speaker_processing,
            gpu_acceleration: job.gpu_acceleration,
            quiet: job.quiet,
            vad_engines: job.vad_engines,
            punct_engines: job.punct_engines,
            aligner_engines: job.aligner_engines,
            ffmpeg_enabled: job.ffmpeg_enabled,
            ffmpeg_path: job.ffmpeg_path,
            stream_input_options: job.stream_input_options,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use sona_core::export::ExportFormat;
    use sona_core::ports::asr::BatchTranscriberPort;
    use sona_core::transcription::runtime::{BatchTranscribePlan, OutputTarget};
    use std::path::PathBuf;

    #[tokio::test]
    async fn batch_transcription_rejects_missing_input_file() {
        let plan = BatchTranscribePlan {
            input_path: PathBuf::from("missing.wav"),
            save_to_path: None,
            engine: sona_core::ports::asr::LocalAsrEngine::SherpaOnnx,
            model_path: "C:/models/demo".to_string(),
            num_threads: 4,
            enable_itn: false,
            language: "auto".to_string(),
            punctuation_model: None,
            alignment_model: None,
            vad_model: None,
            vad_buffer: 5.0,
            batch_segmentation_mode: sona_core::ports::asr::BatchSegmentationMode::Vad,
            model_type: "whisper".to_string(),
            file_config: None,
            hotwords: None,
            speaker_processing: None,
            gpu_acceleration: Some("cpu".to_string()),
            export_format: ExportFormat::Json,
            output_target: OutputTarget::Stdout,
            quiet: true,
            ffmpeg_enabled: false,
            ffmpeg_path: None,
            stream_input_options: None,
        };

        let error = LocalBatchAsrAdapter::default()
            .transcribe(plan)
            .await
            .unwrap_err();
        assert_eq!(
            error.kind,
            sona_core::ports::asr::AsrPortErrorKind::InvalidRequest
        );
        assert!(error.message.contains("existing file"));
    }

    #[test]
    fn batch_transcription_accepts_network_stream_url_in_plan() {
        let plan = BatchTranscribePlan {
            input_path: PathBuf::from("https://example.com/audio/podcast.mp3?token=secret"),
            save_to_path: None,
            engine: sona_core::ports::asr::LocalAsrEngine::SherpaOnnx,
            model_path: "C:/models/demo".to_string(),
            num_threads: 4,
            enable_itn: false,
            language: "auto".to_string(),
            punctuation_model: None,
            alignment_model: None,
            vad_model: None,
            vad_buffer: 5.0,
            batch_segmentation_mode: sona_core::ports::asr::BatchSegmentationMode::Vad,
            model_type: "whisper".to_string(),
            file_config: None,
            hotwords: None,
            speaker_processing: None,
            gpu_acceleration: Some("cpu".to_string()),
            export_format: ExportFormat::Json,
            output_target: OutputTarget::Stdout,
            quiet: true,
            ffmpeg_enabled: false,
            ffmpeg_path: None,
            stream_input_options: None,
        };

        let vad_engines = VadEngineSet::default();
        let punct_engines = PunctuationEngineSet::default();
        let aligner_engines = AlignerEngineSet::default();

        let job =
            BatchTranscriptionJob::from_plan(plan, &vad_engines, &punct_engines, &aligner_engines);
        assert!(
            job.is_ok(),
            "Network stream URL should be accepted in BatchTranscriptionJob::from_plan"
        );
    }

    #[tokio::test]
    async fn adapter_mismatch_uses_shared_error_contract() {
        let mut plan = BatchTranscribePlan {
            input_path: PathBuf::from("missing.wav"),
            save_to_path: None,
            engine: sona_core::ports::asr::LocalAsrEngine::SherpaOnnx,
            model_path: "C:/models/demo".to_string(),
            num_threads: 4,
            enable_itn: false,
            language: "auto".to_string(),
            punctuation_model: None,
            vad_model: None,
            alignment_model: None,
            vad_buffer: 5.0,
            batch_segmentation_mode: sona_core::ports::asr::BatchSegmentationMode::Vad,
            model_type: "whisper".to_string(),
            file_config: None,
            hotwords: None,
            speaker_processing: None,
            ffmpeg_enabled: false,
            ffmpeg_path: None,
            gpu_acceleration: Some("cpu".to_string()),
            export_format: ExportFormat::Json,
            output_target: OutputTarget::Stdout,
            quiet: true,
            stream_input_options: None,
        };
        plan.engine = sona_core::ports::asr::LocalAsrEngine::LlamaCpp;

        let error = LocalBatchAsrAdapter::default()
            .transcribe(plan)
            .await
            .unwrap_err();
        assert_eq!(
            error.kind,
            sona_core::ports::asr::AsrPortErrorKind::Unsupported
        );
        assert_eq!(
            error.message,
            "Local ASR adapter 'sherpa-onnx' cannot execute engine 'llama-cpp'."
        );
    }

    #[test]
    fn adapter_configures_aligner_engine_set() {
        let adapter = LocalBatchAsrAdapter::default();
        assert_eq!(adapter.aligner_engines.engines().len(), 1);
        assert_eq!(
            adapter.aligner_engines.engines()[0].engine_kind(),
            sona_core::ports::aligner::AlignerEngineKind::CtcTrellisOnnx
        );
    }
    #[test]
    fn test_is_same_model_target() {
        let temp_dir = std::env::temp_dir().join(format!(
            "test_is_same_model_target_{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let model_file = temp_dir.join("model.onnx");
        std::fs::write(&model_file, b"test").unwrap();

        // Same path directly
        assert!(is_same_model_target(&temp_dir, &temp_dir));

        // Directory vs file inside directory
        assert!(is_same_model_target(&temp_dir, &model_file));
        assert!(is_same_model_target(&model_file, &temp_dir));

        // Distinct files in the same directory must NOT be considered the same target,
        // regardless of lexicographical or directory iteration order.
        let other_file = temp_dir.join("other_model.onnx");
        let earlier_file = temp_dir.join("a_other_model.onnx");
        std::fs::write(&other_file, b"test2").unwrap();
        std::fs::write(&earlier_file, b"test3").unwrap();
        assert!(!is_same_model_target(&model_file, &other_file));
        assert!(!is_same_model_target(&temp_dir, &other_file));
        assert!(!is_same_model_target(&temp_dir, &earlier_file));
        // Different paths
        let other_dir =
            std::env::temp_dir().join(format!("test_other_model_{}", uuid::Uuid::new_v4()));
        assert!(!is_same_model_target(&temp_dir, &other_dir));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
    #[test]
    fn test_offline_batch_caches_prune_and_clean() {
        prune_offline_batch_caches();
        assert!(OFFLINE_RECOGNIZER_CACHE.lock().unwrap().is_empty());
        assert!(OFFLINE_FALLBACK_PROVIDER.lock().unwrap().is_empty());
        assert!(PUNCTUATION_CACHE.lock().unwrap().is_none());
        assert!(ALIGNER_CACHE.lock().unwrap().is_none());
    }

    #[test]
    fn idle_pruning_releases_live_models_and_keeps_models_with_active_callers() {
        assert!(!keep_offline_cache_entry(1));
        assert!(keep_offline_cache_entry(2));
    }

    #[test]
    fn offline_model_lease_counter_excludes_cache_and_pool_recognizer_refs() {
        let cached_model = Arc::new(42usize);
        let shared_recognizer_refs = Arc::new(AtomicUsize::new(0));
        let is_cached = Arc::new(AtomicBool::new(true));
        let leases =
            offline_model_lease_counter(&cached_model, &shared_recognizer_refs, &is_cached);

        assert_eq!(leases.current(), 0);
        let batch_lease = Arc::clone(&cached_model);
        assert_eq!(leases.current(), 1);
        let _pool_recognizer = Arc::clone(&cached_model);
        shared_recognizer_refs.fetch_add(1, Ordering::Relaxed);
        assert_eq!(leases.current(), 1);
        drop(batch_lease);
        assert_eq!(leases.current(), 0);
    }

    #[test]
    fn batch_segment_transcription_prioritizes_native_durations_over_synthesized() {
        let raw_result = crate::recognizer::OfflineDecodeResult {
            text: "test segment".to_string(),
            tokens: vec!["test".to_string(), "segment".to_string()],
            timestamps: Some(vec![0.1, 0.6]),
            durations: Some(vec![0.42, 0.38]),
        };

        let timestamps_abs = raw_result
            .timestamps
            .as_ref()
            .map(|timestamps| timestamps.iter().map(|t| *t + 10.0).collect::<Vec<_>>());

        let fallback_durations = timestamps_abs
            .as_ref()
            .and_then(|ts| synthesize_durations(ts, 11.5));
        let final_durations = raw_result
            .durations
            .filter(|d| !d.is_empty())
            .or_else(|| fallback_durations.clone());

        assert_eq!(final_durations, Some(vec![0.42, 0.38]));
        assert_ne!(final_durations, fallback_durations);

        // An empty duration vector (produced by models without native duration support)
        // must not bypass synthesize_durations.
        let empty_result_durations: Option<Vec<f32>> = Some(Vec::new());
        let fallback_for_empty = empty_result_durations
            .filter(|d| !d.is_empty())
            .or_else(|| fallback_durations.clone());
        assert_eq!(fallback_for_empty, fallback_durations);
    }

    #[test]
    fn offline_cache_reuses_recorded_cpu_fallback_until_addon_epoch_changes() {
        let gpu_plan = GpuAccelerationPlan::for_platform(
            Some("auto"),
            crate::gpu::PlatformEnv::windows(true),
            false,
        );
        let base_key = OfflineRecognizerCacheKey {
            model_path: PathBuf::from("model.onnx"),
            model_type: "sensevoice".to_string(),
            file_config: None,
            enable_itn: false,
            language: "zh".to_string(),
            hotwords: None,
            num_threads: 4,
            provider: None,
            cuda_addon_epoch: 0,
        };
        let cached_cpu = base_key.with_provider_and_epoch(Some("cpu".to_string()), 1);
        let mut fallback = vec![OfflineFallbackEntry {
            base_key: base_key.base_config_key(),
            primary_provider: Some("cuda".to_string()),
            cuda_addon_epoch: 1,
            fallback_provider: Some("cpu".to_string()),
        }];
        let cached_keys = vec![cached_cpu.clone()];

        let same_epoch = select_offline_provider_candidates(
            &base_key,
            &gpu_plan,
            1,
            &cached_keys,
            &mut fallback,
        );
        assert_eq!(same_epoch, vec![Some("cpu".to_string())]);
        assert_eq!(fallback.len(), 1);

        let next_epoch = select_offline_provider_candidates(
            &base_key,
            &gpu_plan,
            2,
            &cached_keys,
            &mut fallback,
        );
        assert_eq!(
            next_epoch,
            vec![Some("cuda".to_string()), Some("cpu".to_string())]
        );
        assert!(fallback.is_empty());
    }

    #[test]
    fn offline_fallback_cache_is_independent_per_model_configuration() {
        let gpu_plan = GpuAccelerationPlan::for_platform(
            Some("auto"),
            crate::gpu::PlatformEnv::windows(true),
            false,
        );
        let first = OfflineRecognizerCacheKey {
            model_path: PathBuf::from("first.onnx"),
            model_type: "sensevoice".to_string(),
            file_config: None,
            enable_itn: false,
            language: "zh".to_string(),
            hotwords: None,
            num_threads: 4,
            provider: None,
            cuda_addon_epoch: 0,
        };
        let second = OfflineRecognizerCacheKey {
            model_path: PathBuf::from("second.onnx"),
            ..first.clone()
        };
        let first_cpu = first.with_provider_and_epoch(Some("cpu".to_string()), 1);
        let second_cpu = second.with_provider_and_epoch(Some("cpu".to_string()), 1);
        let mut fallbacks = vec![
            OfflineFallbackEntry {
                base_key: first.base_config_key(),
                primary_provider: Some("cuda".to_string()),
                cuda_addon_epoch: 1,
                fallback_provider: Some("cpu".to_string()),
            },
            OfflineFallbackEntry {
                base_key: second.base_config_key(),
                primary_provider: Some("cuda".to_string()),
                cuda_addon_epoch: 1,
                fallback_provider: Some("cpu".to_string()),
            },
        ];
        let cached_keys = [first_cpu, second_cpu];

        let first_candidates =
            select_offline_provider_candidates(&first, &gpu_plan, 1, &cached_keys, &mut fallbacks);
        let second_candidates =
            select_offline_provider_candidates(&second, &gpu_plan, 1, &cached_keys, &mut fallbacks);

        assert_eq!(first_candidates, vec![Some("cpu".to_string())]);
        assert_eq!(second_candidates, vec![Some("cpu".to_string())]);
        assert_eq!(fallbacks.len(), 2);
    }

    #[test]
    fn rumble_2_flash_is_not_exempt_from_batch_vad_despite_qwen3_asr_type() {
        assert!(!is_batch_vad_forced_model(
            "qwen3-asr",
            Path::new("C:/models/sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25")
        ));
        assert!(!is_batch_vad_forced_model(
            "qwen3-asr",
            Path::new("C:/Users/grumble/models/sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25")
        ));
        assert!(!is_batch_vad_forced_model(
            "parakeet-tdt",
            Path::new("C:/Users/grumble/models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8")
        ));
        assert!(is_batch_vad_forced_model(
            "qwen3-asr",
            Path::new("C:/models/sherpa-onnx-rumble-2-flash-int8-2026-12-04")
        ));
        assert!(!is_batch_vad_forced_model(
            "qwen3-asr",
            Path::new("C:/models/grumble-qwen3-asr-0.6B-int8")
        ));
        assert!(is_batch_vad_forced_model(
            "sensevoice",
            Path::new("C:/models/sherpa-onnx-sense-voice")
        ));
    }

    #[test]
    fn local_batch_progress_plan_is_monotonic_for_all_optional_stages() {
        for has_aligner in [false, true] {
            for has_speaker in [false, true] {
                for has_save_audio in [false, true] {
                    let plan =
                        LocalBatchProgressPlan::new(has_aligner, has_speaker, has_save_audio);
                    assert!(plan.decode_end > 0.0);
                    assert!(plan.vad_end > plan.decode_end);
                    assert!(plan.asr_end > plan.vad_end);
                    assert!(plan.align_end >= plan.asr_end);
                    assert!(plan.speaker_end >= plan.align_end);
                    assert!(plan.finalize_end >= plan.speaker_end);
                    assert!((plan.finalize_end - 100.0).abs() < f32::EPSILON);

                    let half = LocalBatchProgressPlan::asr_progress(
                        plan.vad_end,
                        plan.asr_end,
                        50.0,
                        100.0,
                    );
                    assert!(half > plan.vad_end && half < plan.asr_end);
                    let full = LocalBatchProgressPlan::asr_progress(
                        plan.vad_end,
                        plan.asr_end,
                        100.0,
                        100.0,
                    );
                    assert!((full - plan.asr_end).abs() < 1e-5);
                    if has_aligner {
                        assert!(plan.align_end > plan.asr_end);
                    }
                }
            }
        }
    }

    #[test]
    fn batch_cache_retention_policy_respects_leases_and_ttl() {
        let ttl = Duration::from_secs(300);

        // Any active or live-prepared lease (strong_count > 1) is always retained.
        assert!(should_retain_batch_cache_entry(
            2,
            Duration::from_secs(600),
            None
        ));
        assert!(should_retain_batch_cache_entry(
            2,
            Duration::from_secs(600),
            Some(ttl)
        ));

        // Unleased model respects TTL window.
        assert!(should_retain_batch_cache_entry(
            1,
            Duration::from_secs(120),
            Some(ttl)
        ));
        assert!(!should_retain_batch_cache_entry(
            1,
            Duration::from_secs(300),
            Some(ttl)
        ));

        // Immediate purge (max_idle = None) evicts unleased model immediately.
        assert!(!should_retain_batch_cache_entry(
            1,
            Duration::from_secs(0),
            None
        ));
    }
}
