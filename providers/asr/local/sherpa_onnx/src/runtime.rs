use crate::recognizer::{Recognizer, SafeStream};
use crate::speaker::SafeSpeakerEmbeddingExtractor;
use sona_core::ports::asr::TranscriptNormalizationOptions;
use sona_core::ports::punctuation::PunctuationModel;
use sona_core::ports::vad::{StreamingVadPort, VadEngineSet, VadSessionLease};
use sona_core::runtime::model_memory::{EvictedModelSummary, LoadedModelGuard};
use sona_core::transcription::postprocess::TranscriptPostprocessor;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, OnceCell};

pub type RecognizerCell = Arc<OnceCell<Arc<Recognizer>>>;
pub type PunctuationCell = Arc<OnceCell<Arc<dyn PunctuationModel>>>;

type FallbackKey = (ModelConfigKey, Option<String>);
type FallbackProviderMap = HashMap<FallbackKey, (u64, Option<String>)>;

/// Holds the active live-prepared model leases so prepared streaming/voice-typing models
/// remain resident under the unified lease-based eviction rule without special pin flags.
#[derive(Default)]
pub(crate) struct PreparedLiveLeases {
    // Field order matters: refresh `last_used_at` before releasing model Arcs.
    pub _recognizer_touch: Option<crate::batch::TouchOnDrop>,
    pub _punctuation_touch: Option<crate::batch::TouchOnDrop>,
    pub _speaker_touch: Option<crate::speaker::TouchOnDrop>,
    pub _recognizer: Option<Arc<Recognizer>>,
    pub _punctuation: Option<Arc<dyn PunctuationModel>>,
    pub _vad: Option<VadSessionLease>,
    pub _speaker: Option<Arc<SafeSpeakerEmbeddingExtractor>>,
    pub vad_path: Option<std::path::PathBuf>,
}

#[derive(Clone)]
pub struct RecognizerPool {
    recognizers: Arc<Mutex<HashMap<ModelConfigKey, RecognizerCell>>>,
    punctuations: Arc<Mutex<HashMap<String, PunctuationCell>>>,
    recognizer_guards: Arc<std::sync::Mutex<HashMap<ModelConfigKey, LoadedModelGuard>>>,
    punctuation_guards: Arc<std::sync::Mutex<HashMap<String, LoadedModelGuard>>>,
    recognizer_last_used:
        Arc<std::sync::Mutex<HashMap<ModelConfigKey, Arc<std::sync::Mutex<Instant>>>>>,
    punctuation_last_used: Arc<std::sync::Mutex<HashMap<String, Arc<std::sync::Mutex<Instant>>>>>,
    /// Maps `(base_config_key, primary_provider)` to `(cuda_addon_epoch, fallback_provider)`
    /// when a primary GPU provider failed and was rekeyed to a fallback provider.
    fallback_providers: Arc<std::sync::Mutex<FallbackProviderMap>>,
    /// Tracks live CUDA recognizers that were removed from `recognizers` by `clear()` while
    /// an active streaming session still held an `Arc<Recognizer>`.
    evicted_cuda_recognizers: Arc<std::sync::Mutex<Vec<std::sync::Weak<Recognizer>>>>,
    prepared_live: Arc<std::sync::Mutex<PreparedLiveLeases>>,
    keep_live_resident: Arc<AtomicBool>,
    pub(crate) vad_engines: Arc<Mutex<Option<VadEngineSet>>>,
}

impl Default for RecognizerPool {
    fn default() -> Self {
        Self::new()
    }
}

impl RecognizerPool {
    pub fn new() -> Self {
        Self {
            recognizers: Arc::new(Mutex::new(HashMap::new())),
            punctuations: Arc::new(Mutex::new(HashMap::new())),
            recognizer_guards: Arc::new(std::sync::Mutex::new(HashMap::new())),
            punctuation_guards: Arc::new(std::sync::Mutex::new(HashMap::new())),
            recognizer_last_used: Arc::new(std::sync::Mutex::new(HashMap::new())),
            punctuation_last_used: Arc::new(std::sync::Mutex::new(HashMap::new())),
            fallback_providers: Arc::new(std::sync::Mutex::new(HashMap::new())),
            evicted_cuda_recognizers: Arc::new(std::sync::Mutex::new(Vec::new())),
            prepared_live: Arc::new(std::sync::Mutex::new(PreparedLiveLeases::default())),
            keep_live_resident: Arc::new(AtomicBool::new(true)),
            vad_engines: Arc::new(Mutex::new(None)),
        }
    }

    pub fn with_vad_engines(vad_engines: VadEngineSet) -> Self {
        Self {
            recognizers: Arc::new(Mutex::new(HashMap::new())),
            punctuations: Arc::new(Mutex::new(HashMap::new())),
            recognizer_guards: Arc::new(std::sync::Mutex::new(HashMap::new())),
            punctuation_guards: Arc::new(std::sync::Mutex::new(HashMap::new())),
            recognizer_last_used: Arc::new(std::sync::Mutex::new(HashMap::new())),
            punctuation_last_used: Arc::new(std::sync::Mutex::new(HashMap::new())),
            fallback_providers: Arc::new(std::sync::Mutex::new(HashMap::new())),
            evicted_cuda_recognizers: Arc::new(std::sync::Mutex::new(Vec::new())),
            prepared_live: Arc::new(std::sync::Mutex::new(PreparedLiveLeases::default())),
            keep_live_resident: Arc::new(AtomicBool::new(true)),
            vad_engines: Arc::new(Mutex::new(Some(vad_engines))),
        }
    }

    pub fn set_live_residency(&self, keep_resident: bool) {
        self.keep_live_resident
            .store(keep_resident, Ordering::Release);
    }

    pub fn is_live_resident(&self) -> bool {
        self.keep_live_resident.load(Ordering::Acquire)
    }

    pub(crate) fn set_prepared_live(&self, leases: PreparedLiveLeases) -> PreparedLiveLeases {
        let mut guard = self.prepared_live.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::replace(&mut *guard, leases)
    }

    pub fn clear_prepared_live(&self) {
        let old = self.set_prepared_live(PreparedLiveLeases::default());
        drop(old);
    }

    /// Drops live-prepared leases on a blocking thread without force-evicting cached
    /// models, refreshing their `last_used_at` timestamps so they follow the active
    /// VRAM release policy.
    pub async fn clear_prepared_live_leases(&self) {
        let old = self.set_prepared_live(PreparedLiveLeases::default());
        let _ = tokio::task::spawn_blocking(move || drop(old)).await;
    }

    pub(crate) fn touch_recognizer(
        &self,
        key: &ModelConfigKey,
        shared_last_used: Option<Arc<std::sync::Mutex<Instant>>>,
    ) -> crate::batch::TouchOnDrop {
        let mut map = self
            .recognizer_last_used
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let ts = if let Some(shared) = shared_last_used {
            let entry = map
                .entry(key.clone())
                .or_insert_with(|| Arc::clone(&shared));
            if !Arc::ptr_eq(entry, &shared) {
                *entry = shared;
            }
            Arc::clone(entry)
        } else {
            Arc::clone(
                map.entry(key.clone())
                    .or_insert_with(|| Arc::new(std::sync::Mutex::new(Instant::now()))),
            )
        };
        *ts.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        crate::batch::TouchOnDrop(ts)
    }

    pub(crate) fn touch_punctuation(&self, canonical_key: &str) -> crate::batch::TouchOnDrop {
        let mut map = self
            .punctuation_last_used
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let ts = Arc::clone(
            map.entry(canonical_key.to_string())
                .or_insert_with(|| Arc::new(std::sync::Mutex::new(Instant::now()))),
        );
        *ts.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        crate::batch::TouchOnDrop(ts)
    }

    /// Extracts unleased (`strong_count <= 1`) recognizer and punctuation entries that satisfy
    /// `max_idle` together with their memory guards from `self`, without touching `prepared_live`.
    async fn take_unleased_live_pool_entries(
        &self,
        max_idle: Option<Duration>,
    ) -> (
        Vec<RecognizerCell>,
        Vec<LoadedModelGuard>,
        Vec<PunctuationCell>,
        Vec<LoadedModelGuard>,
    ) {
        let (dropped_recognizers, dropped_recognizer_guards) = {
            let mut recognizers = self.recognizers.lock().await;
            let mut last_used_map = self
                .recognizer_last_used
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let keys_to_remove: Vec<ModelConfigKey> = recognizers
                .iter()
                .filter(|(k, cell)| {
                    let unleased = Arc::strong_count(cell) <= 1
                        && cell.get().is_none_or(|r| Arc::strong_count(r) <= 1);
                    if !unleased {
                        return false;
                    }
                    let Some(ttl) = max_idle else {
                        return true;
                    };
                    last_used_map.get(*k).is_none_or(|ts| {
                        ts.lock().unwrap_or_else(|e| e.into_inner()).elapsed() >= ttl
                    })
                })
                .map(|(k, _)| k.clone())
                .collect();
            let mut dropped_cells = Vec::with_capacity(keys_to_remove.len());
            let mut dropped_guards = Vec::with_capacity(keys_to_remove.len());
            let mut guards = self.recognizer_guards.lock().ok();
            for key in keys_to_remove {
                if let Some(cell) = recognizers.remove(&key) {
                    dropped_cells.push(cell);
                }
                if let Some(ref mut guard_map) = guards
                    && let Some(guard) = guard_map.remove(&key)
                {
                    dropped_guards.push(guard);
                }
                last_used_map.remove(&key);
            }
            (dropped_cells, dropped_guards)
        };

        let (dropped_punctuations, dropped_punctuation_guards) = {
            let mut punctuations = self.punctuations.lock().await;
            let mut last_used_map = self
                .punctuation_last_used
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let keys_to_remove: Vec<String> = punctuations
                .iter()
                .filter(|(path, cell)| {
                    let unleased = Arc::strong_count(cell) <= 1
                        && cell.get().is_none_or(|p| Arc::strong_count(p) <= 1);
                    if !unleased {
                        return false;
                    }
                    let Some(ttl) = max_idle else {
                        return true;
                    };
                    last_used_map.get(*path).is_none_or(|ts| {
                        ts.lock().unwrap_or_else(|e| e.into_inner()).elapsed() >= ttl
                    })
                })
                .map(|(path, _)| path.clone())
                .collect();
            let mut dropped_cells = Vec::with_capacity(keys_to_remove.len());
            let mut dropped_guards = Vec::with_capacity(keys_to_remove.len());
            let mut guards = self.punctuation_guards.lock().ok();
            for key in keys_to_remove {
                if let Some(cell) = punctuations.remove(&key) {
                    dropped_cells.push(cell);
                }
                if let Some(ref mut guard_map) = guards
                    && let Some(guard) = guard_map.remove(&key)
                {
                    dropped_guards.push(guard);
                }
                last_used_map.remove(&key);
            }
            (dropped_cells, dropped_guards)
        };

        (
            dropped_recognizers,
            dropped_recognizer_guards,
            dropped_punctuations,
            dropped_punctuation_guards,
        )
    }

    /// Prunes unleased (`strong_count <= 1`) entries in `recognizers` and `punctuations`
    /// whose idle time meets `max_idle` (`None` = evict immediately) while keeping active
    /// and live-prepared leases intact.
    ///
    /// Drops native model destructors on a blocking thread and returns their memory summaries.
    pub async fn prune_unleased_entries_with_summaries(
        &self,
        max_idle: Option<Duration>,
    ) -> Vec<EvictedModelSummary> {
        let (
            dropped_recognizers,
            dropped_recognizer_guards,
            dropped_punctuations,
            dropped_punctuation_guards,
        ) = self.take_unleased_live_pool_entries(max_idle).await;

        let mut summaries = Vec::new();
        for guard in &dropped_recognizer_guards {
            if let Some(summary) = guard.summary() {
                summaries.push(summary);
            }
        }
        for guard in &dropped_punctuation_guards {
            if let Some(summary) = guard.summary() {
                summaries.push(summary);
            }
        }

        if !dropped_recognizers.is_empty()
            || !dropped_recognizer_guards.is_empty()
            || !dropped_punctuations.is_empty()
            || !dropped_punctuation_guards.is_empty()
        {
            let _ = tokio::task::spawn_blocking(move || {
                drop(dropped_recognizers);
                drop(dropped_recognizer_guards);
                drop(dropped_punctuations);
                drop(dropped_punctuation_guards);
            })
            .await;
        }

        summaries
    }

    /// Atomically checks `keep_live_resident` under the `prepared_live` lock so a
    /// concurrent `set_live_residency(false)` + `clear_prepared_live_leases()` cannot
    /// race with an in-flight model load and leave leaked resident leases behind.
    ///
    /// When still resident, replaces `prepared_live` and evicts only the replaced live
    /// entries that now have zero leases. When residency was disabled mid-load, clears
    /// `prepared_live` and drops `leases` on a blocking thread without force-evicting caches.
    pub(crate) async fn replace_prepared_live_if_resident_and_prune(
        &self,
        leases: PreparedLiveLeases,
    ) {
        let (stored, old, rejected) = {
            let mut guard = self.prepared_live.lock().unwrap_or_else(|e| e.into_inner());
            if self.keep_live_resident.load(Ordering::Acquire) {
                let old = std::mem::replace(&mut *guard, leases);
                (true, old, None)
            } else {
                let old = std::mem::take(&mut *guard);
                (false, old, Some(leases))
            }
        };

        if !stored {
            let _ = tokio::task::spawn_blocking(move || {
                drop(old);
                drop(rejected);
            })
            .await;
            return;
        }

        self.evict_replaced_prepared_live(old).await;
    }

    /// Replaces `prepared_live` and evicts only the replaced live entries that now have zero
    /// leases (recognizers, punctuations, and the specific old live offline/speaker/VAD models),
    /// leaving unrelated idle batch models intact under the unified memory release policy.
    pub(crate) async fn replace_prepared_live_and_prune(&self, leases: PreparedLiveLeases) {
        let old = self.set_prepared_live(leases);
        self.evict_replaced_prepared_live(old).await;
    }

    async fn evict_replaced_prepared_live(&self, old: PreparedLiveLeases) {
        let old_recognizer_weak = old._recognizer.as_ref().map(Arc::downgrade);
        let old_punctuation_weak = old._punctuation.as_ref().map(Arc::downgrade);
        let old_offline_weak = old
            ._recognizer
            .as_ref()
            .and_then(|rec| rec.shared_offline_weak());
        let old_speaker_weak = old._speaker.as_ref().map(Arc::downgrade);
        let old_vad_path = old.vad_path.clone();

        // Drop `old` off the async worker first so replaced live Arcs drop before inspecting pool refcounts.
        let _ = tokio::task::spawn_blocking(move || drop(old)).await;

        // Evict only the replaced live pool entries (never unrelated TTL-retained entries)
        // before checking `OFFLINE_RECOGNIZER_CACHE` refcounts so any released
        // `SharedOfflineRecognizer` drops its `Arc<SafeOfflineRecognizer>` first.
        let (dropped_recognizers, dropped_recognizer_guards) = if let Some(target_rec) =
            old_recognizer_weak
        {
            let mut recognizers = self.recognizers.lock().await;
            let target_ptr = target_rec.as_ptr();
            let mut last_used_map = self
                .recognizer_last_used
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let keys_to_remove: Vec<ModelConfigKey> = recognizers
                .iter()
                .filter(|(_, cell)| {
                    Arc::strong_count(cell) <= 1
                        && cell.get().is_some_and(|r| {
                            std::ptr::eq(Arc::as_ptr(r), target_ptr) && Arc::strong_count(r) <= 1
                        })
                })
                .map(|(k, _)| k.clone())
                .collect();
            let mut dropped_cells = Vec::with_capacity(keys_to_remove.len());
            let mut dropped_guards = Vec::with_capacity(keys_to_remove.len());
            let mut guards = self.recognizer_guards.lock().ok();
            for key in keys_to_remove {
                if let Some(cell) = recognizers.remove(&key) {
                    dropped_cells.push(cell);
                }
                if let Some(ref mut guard_map) = guards
                    && let Some(guard) = guard_map.remove(&key)
                {
                    dropped_guards.push(guard);
                }
                last_used_map.remove(&key);
            }
            (dropped_cells, dropped_guards)
        } else {
            (Vec::new(), Vec::new())
        };

        let (dropped_punctuations, dropped_punctuation_guards) = if let Some(target_punct) =
            old_punctuation_weak
        {
            let mut punctuations = self.punctuations.lock().await;
            let target_ptr = target_punct.as_ptr();
            let mut last_used_map = self
                .punctuation_last_used
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let keys_to_remove: Vec<String> = punctuations
                .iter()
                .filter(|(_, cell)| {
                    Arc::strong_count(cell) <= 1
                        && cell.get().is_some_and(|p| {
                            std::ptr::eq(Arc::as_ptr(p), target_ptr) && Arc::strong_count(p) <= 1
                        })
                })
                .map(|(k, _)| k.clone())
                .collect();
            let mut dropped_cells = Vec::with_capacity(keys_to_remove.len());
            let mut dropped_guards = Vec::with_capacity(keys_to_remove.len());
            let mut guards = self.punctuation_guards.lock().ok();
            for key in keys_to_remove {
                if let Some(cell) = punctuations.remove(&key) {
                    dropped_cells.push(cell);
                }
                if let Some(ref mut guard_map) = guards
                    && let Some(guard) = guard_map.remove(&key)
                {
                    dropped_guards.push(guard);
                }
                last_used_map.remove(&key);
            }
            (dropped_cells, dropped_guards)
        } else {
            (Vec::new(), Vec::new())
        };

        let vad_engines = self.vad_engines.lock().await.clone();

        let _ = tokio::task::spawn_blocking(move || {
            drop(dropped_recognizers);
            drop(dropped_recognizer_guards);
            drop(dropped_punctuations);
            drop(dropped_punctuation_guards);
            if let Some(weak_offline) = old_offline_weak {
                crate::batch::prune_idle_offline_recognizer_if_unleased(&weak_offline);
            }
            if let Some(weak_speaker) = old_speaker_weak {
                crate::speaker::prune_idle_speaker_if_unleased(&weak_speaker);
            }
            if let (Some(vad_path), Some(engines)) = (old_vad_path, vad_engines) {
                engines.prune_idle_path(&vad_path);
            }
        })
        .await;
    }

    /// Releases live-prepared leases when another engine becomes the active live ASR engine,
    /// without force-evicting unrelated idle batch models.
    pub async fn release_prepared_live_resources(&self) {
        self.replace_prepared_live_and_prune(PreparedLiveLeases::default())
            .await;
    }

    /// Prunes all unleased live pool entries (recognizers, punctuations, VADs).
    pub(crate) async fn prune_unleased_live_entries(&self) {
        let (
            dropped_recognizers,
            dropped_recognizer_guards,
            dropped_punctuations,
            dropped_punctuation_guards,
        ) = self.take_unleased_live_pool_entries(None).await;
        let vad_engines = self.vad_engines.lock().await.clone();

        let _ = tokio::task::spawn_blocking(move || {
            drop(dropped_recognizers);
            drop(dropped_recognizer_guards);
            drop(dropped_punctuations);
            drop(dropped_punctuation_guards);
            if let Some(engines) = vad_engines {
                engines.prune_idle(None);
            }
        })
        .await;
    }

    pub async fn set_vad_engines(&self, vad_engines: VadEngineSet) {
        let mut vads = self.vad_engines.lock().await;
        *vads = Some(vad_engines);
    }

    fn prune_idle_recognizers_locked(
        recognizers: &mut HashMap<ModelConfigKey, RecognizerCell>,
        active_key: Option<&ModelConfigKey>,
        allowed_providers: Option<&[Option<String>]>,
    ) {
        recognizers.retain(|k, cell| {
            if let Some(active) = active_key
                && k.is_same_model_config(active)
            {
                if let Some(allowed) = allowed_providers {
                    if allowed.contains(&k.gpu_provider) {
                        return true;
                    }
                } else {
                    return true;
                }
            }
            if Arc::strong_count(cell) > 1 {
                return true;
            }
            cell.get().is_some_and(|r| Arc::strong_count(r) > 1)
        });
    }

    fn prune_idle_punctuations_locked(
        punctuations: &mut HashMap<String, PunctuationCell>,
        active_path: Option<&str>,
    ) {
        punctuations.retain(|path, cell| {
            if let Some(active) = active_path
                && path.as_str() == active
            {
                return true;
            }
            if Arc::strong_count(cell) > 1 {
                return true;
            }
            cell.get().is_some_and(|p| Arc::strong_count(p) > 1)
        });
    }

    pub async fn prune_all_idle(&self) {
        self.clear_prepared_live_leases().await;
        self.prune_unleased_live_entries().await;

        let _ = tokio::task::spawn_blocking(|| {
            let _ = crate::speaker::prune_idle_speaker_caches_with_policy(None);
            crate::batch::prune_idle_offline_batch_caches();
        })
        .await;
    }

    pub async fn clear(&self) {
        self.clear_prepared_live_leases().await;
        let (dropped_recognizers, dropped_recognizer_guards) = {
            let mut recognizers = self.recognizers.lock().await;
            if let Ok(mut evicted) = self.evicted_cuda_recognizers.lock() {
                evicted.retain(|weak| weak.strong_count() > 0);
                for (k, cell) in recognizers.iter() {
                    if k.gpu_provider
                        .as_deref()
                        .is_some_and(|p| p.eq_ignore_ascii_case("cuda"))
                        && let Some(recognizer) = cell.get()
                        && Arc::strong_count(recognizer) > 1
                    {
                        evicted.push(Arc::downgrade(recognizer));
                    }
                }
            }
            let cells: Vec<RecognizerCell> = recognizers.drain().map(|(_, v)| v).collect();
            let guards: Vec<LoadedModelGuard> = self
                .recognizer_guards
                .lock()
                .map(|mut map| map.drain().map(|(_, v)| v).collect())
                .unwrap_or_default();
            if let Ok(mut last_used) = self.recognizer_last_used.lock() {
                last_used.clear();
            }
            if let Ok(mut fallbacks) = self.fallback_providers.lock() {
                fallbacks.clear();
            }
            (cells, guards)
        };

        let (dropped_punctuations, dropped_punctuation_guards) = {
            let mut punctuations = self.punctuations.lock().await;
            let cells: Vec<PunctuationCell> = punctuations.drain().map(|(_, v)| v).collect();
            let guards: Vec<LoadedModelGuard> = self
                .punctuation_guards
                .lock()
                .map(|mut map| map.drain().map(|(_, v)| v).collect())
                .unwrap_or_default();
            if let Ok(mut last_used) = self.punctuation_last_used.lock() {
                last_used.clear();
            }
            (cells, guards)
        };

        let vad_engines = self.vad_engines.lock().await.clone();

        let _ = tokio::task::spawn_blocking(move || {
            drop(dropped_recognizers);
            drop(dropped_recognizer_guards);
            drop(dropped_punctuations);
            drop(dropped_punctuation_guards);
            if let Some(engines) = vad_engines {
                engines.clear();
            }
            crate::speaker::clear_speaker_caches();
            crate::batch::prune_offline_batch_caches();
        })
        .await;
    }

    pub async fn prune_idle_punctuations(&self, active_path: Option<&str>) {
        let canonical_active = active_path.map(|p| {
            std::path::Path::new(p)
                .canonicalize()
                .map(|c| c.to_string_lossy().into_owned())
                .unwrap_or_else(|_| p.to_string())
        });
        let mut punctuations = self.punctuations.lock().await;
        Self::prune_idle_punctuations_locked(&mut punctuations, canonical_active.as_deref());
        if let Ok(mut guards) = self.punctuation_guards.lock() {
            guards.retain(|k, _| punctuations.contains_key(k));
        }
        if let Ok(mut last_used) = self.punctuation_last_used.lock() {
            last_used.retain(|k, _| punctuations.contains_key(k));
        }
    }

    pub async fn prune_idle_vads(&self, active_path: Option<&str>) {
        let vads = self.vad_engines.lock().await;
        if let Some(ref engines) = *vads {
            engines.prune_idle(active_path.map(std::path::Path::new));
        }
    }

    pub async fn cached_vad_count(&self) -> usize {
        let vads = self.vad_engines.lock().await;
        vads.as_ref().map(|e| e.cached_count()).unwrap_or(0)
    }

    pub async fn recognizer_cell_for_gpu_plan(
        &self,
        key: &ModelConfigKey,
        provider_options: Vec<Option<String>>,
        primary_provider: Option<String>,
    ) -> (RecognizerCell, bool) {
        let (cell, is_new, _) = self
            .recognizer_cell_and_provider_for_gpu_plan(key, provider_options, primary_provider)
            .await;
        (cell, is_new)
    }

    pub async fn has_active_cuda_recognizer(&self) -> bool {
        let recognizers = self.recognizers.lock().await;
        let has_pooled_active = recognizers.iter().any(|(k, cell)| {
            k.gpu_provider
                .as_deref()
                .is_some_and(|p| p.eq_ignore_ascii_case("cuda"))
                && if let Some(recognizer) = cell.get() {
                    Arc::strong_count(recognizer) > 1
                } else {
                    Arc::strong_count(cell) > 1
                }
        });
        if has_pooled_active {
            return true;
        }
        self.evicted_cuda_recognizers
            .lock()
            .is_ok_and(|mut evicted| {
                evicted.retain(|weak| weak.strong_count() > 0);
                !evicted.is_empty()
            })
    }

    pub async fn recognizer_cell_and_provider_for_gpu_plan(
        &self,
        key: &ModelConfigKey,
        provider_options: Vec<Option<String>>,
        primary_provider: Option<String>,
    ) -> (RecognizerCell, bool, Option<String>) {
        let mut recognizers = self.recognizers.lock().await;
        Self::prune_idle_recognizers_locked(&mut recognizers, Some(key), Some(&provider_options));
        if let Ok(mut guards) = self.recognizer_guards.lock() {
            guards.retain(|k, _| recognizers.contains_key(k));
        }
        if let Ok(mut last_used) = self.recognizer_last_used.lock() {
            last_used.retain(|k, _| recognizers.contains_key(k));
        }

        let current_epoch = sona_core::runtime::cuda_addon::cuda_addon_epoch();
        if let Ok(mut fallbacks) = self.fallback_providers.lock() {
            fallbacks.retain(|(base, _), (epoch, fallback_provider)| {
                *epoch == current_epoch
                    && recognizers.contains_key(&base.with_gpu_provider(fallback_provider.clone()))
            });
        }

        // Always prefer an already-cached cell for the plan's primary provider before checking
        // fallback cells, so a prior CPU cell does not mask newly available CUDA acceleration.
        let existing = recognizers
            .get(&key.with_gpu_provider(primary_provider.clone()))
            .cloned()
            .map(|cell| (cell, primary_provider.clone()))
            .or_else(|| {
                let recorded_fallback = self.fallback_providers.lock().ok().and_then(|fallbacks| {
                    fallbacks
                        .get(&(key.with_gpu_provider(None), primary_provider.clone()))
                        .filter(|(epoch, _)| *epoch == current_epoch)
                        .map(|(_, provider)| provider.clone())
                });
                recorded_fallback.and_then(|fallback_provider| {
                    provider_options
                        .iter()
                        .any(|option| option == &fallback_provider)
                        .then(|| {
                            recognizers
                                .get(&key.with_gpu_provider(fallback_provider.clone()))
                                .cloned()
                                .map(|cell| (cell, fallback_provider))
                        })
                        .flatten()
                })
            });

        if let Some((cell, matched_provider)) = existing {
            (cell, false, matched_provider)
        } else {
            let cell = Arc::new(OnceCell::new());
            recognizers.insert(
                key.with_gpu_provider(primary_provider.clone()),
                cell.clone(),
            );
            (cell, true, primary_provider)
        }
    }

    pub async fn register_recognizer_gpu_provider(
        &self,
        key: &ModelConfigKey,
        provider: Option<String>,
        cell: RecognizerCell,
    ) {
        self.recognizers
            .lock()
            .await
            .insert(key.with_gpu_provider(provider), cell);
    }

    pub async fn rekey_recognizer_gpu_provider(
        &self,
        key: &ModelConfigKey,
        from_provider: &Option<String>,
        to_provider: Option<String>,
        cell: RecognizerCell,
    ) {
        let mut recognizers = self.recognizers.lock().await;
        if from_provider != &to_provider {
            let old_key = key.with_gpu_provider(from_provider.clone());
            if recognizers
                .get(&old_key)
                .is_some_and(|existing| Arc::ptr_eq(existing, &cell))
            {
                recognizers.remove(&old_key);
                if let Ok(mut last_used) = self.recognizer_last_used.lock()
                    && let Some(ts) = last_used.remove(&old_key)
                {
                    last_used.insert(key.with_gpu_provider(to_provider.clone()), ts);
                }
            }
            if let Ok(mut fallbacks) = self.fallback_providers.lock() {
                fallbacks.insert(
                    (key.with_gpu_provider(None), from_provider.clone()),
                    (
                        sona_core::runtime::cuda_addon::cuda_addon_epoch(),
                        to_provider.clone(),
                    ),
                );
            }
        }
        recognizers.insert(key.with_gpu_provider(to_provider), cell);
    }

    pub async fn resolve_recognizer_gpu_provider(
        &self,
        key: &ModelConfigKey,
        cell: &RecognizerCell,
    ) -> Option<Option<String>> {
        let recognizers = self.recognizers.lock().await;
        recognizers.iter().find_map(|(k, existing)| {
            (k.is_same_model_config(key) && Arc::ptr_eq(existing, cell))
                .then(|| k.gpu_provider.clone())
        })
    }

    pub async fn register_recognizer_memory_guard(
        &self,
        key: ModelConfigKey,
        cell: &RecognizerCell,
        guard: LoadedModelGuard,
    ) {
        let recognizers = self.recognizers.lock().await;
        if recognizers
            .get(&key)
            .is_some_and(|existing| Arc::ptr_eq(existing, cell))
            && let Ok(mut guards) = self.recognizer_guards.lock()
        {
            guards.insert(key, guard);
        }
    }

    pub async fn register_punctuation_memory_guard(
        &self,
        path: String,
        cell: &PunctuationCell,
        guard: LoadedModelGuard,
    ) {
        let punctuations = self.punctuations.lock().await;
        if punctuations
            .get(&path)
            .is_some_and(|existing| Arc::ptr_eq(existing, cell))
            && let Ok(mut guards) = self.punctuation_guards.lock()
        {
            guards.insert(path, guard);
        }
    }

    pub async fn punctuation_cell_for_path(&self, path: String) -> PunctuationCell {
        let mut punctuations = self.punctuations.lock().await;
        Self::prune_idle_punctuations_locked(&mut punctuations, Some(&path));
        if let Ok(mut guards) = self.punctuation_guards.lock() {
            guards.retain(|k, _| punctuations.contains_key(k));
        }
        if let Ok(mut last_used) = self.punctuation_last_used.lock() {
            last_used.retain(|k, _| punctuations.contains_key(k));
        }
        punctuations
            .entry(path)
            .or_insert_with(|| Arc::new(OnceCell::new()))
            .clone()
    }

    #[cfg(test)]
    pub async fn cached_recognizer_count(&self) -> usize {
        self.recognizers.lock().await.len()
    }

    #[cfg(test)]
    pub async fn cached_punctuation_count(&self) -> usize {
        self.punctuations.lock().await.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModelConfigKey {
    pub model_path: String,
    pub model_type: String,
    pub num_threads: i32,
    pub enable_itn: bool,
    pub language: String,
    pub hotwords: Option<String>,
    pub gpu_provider: Option<String>,
}

impl ModelConfigKey {
    pub fn new(
        model_path: String,
        model_type: String,
        num_threads: i32,
        enable_itn: bool,
        language: String,
        hotwords: Option<String>,
        gpu_provider: Option<String>,
    ) -> Self {
        Self {
            model_path,
            model_type,
            num_threads,
            enable_itn,
            language,
            hotwords,
            gpu_provider,
        }
    }

    pub fn with_gpu_provider(&self, gpu_provider: Option<String>) -> Self {
        Self {
            gpu_provider,
            ..self.clone()
        }
    }

    pub fn is_same_model_config(&self, other: &ModelConfigKey) -> bool {
        self.model_path == other.model_path
            && self.model_type == other.model_type
            && self.num_threads == other.num_threads
            && self.enable_itn == other.enable_itn
            && self.language == other.language
            && self.hotwords == other.hotwords
    }
}

pub fn buffered_sample_count(chunks: &[Vec<f32>]) -> usize {
    chunks.iter().map(|chunk| chunk.len()).sum()
}

pub fn start_instance_runtime(instance: &mut SherpaInstance, stream: Option<SafeStream>) {
    instance.stream = stream;
    reset_instance_runtime_state(instance);
    instance.is_running = true;
}

pub fn stop_instance_runtime(instance: &mut SherpaInstance) {
    instance.stream = None;
    reset_instance_runtime_state(instance);
    instance.is_running = false;
}

fn reset_instance_runtime_state(instance: &mut SherpaInstance) {
    let initial_refresh_rate = instance.offline_state.backoff().initial_interval_ms();
    instance.total_samples = 0;
    instance.segment_start_time = 0.0;
    instance.offline_state = OfflineState::with_initial_refresh_rate(initial_refresh_rate);
    instance.current_segment_id = None;
    instance.clear_partial_metric_sample();
    instance.record_diagnostics = RecordDiagnosticsState::default();
    instance.last_partial_decode_ms.store(0, Ordering::Release);
    instance.current_turn_samples.clear();
    instance.reset_or_reload_vad();
    if let Some(tracker) = instance.speaker_tracker.as_ref()
        && let Ok(mut guard) = tracker.lock()
    {
        guard.reset_session();
    }
}

pub struct SherpaInstance {
    // Field order matters: refresh `last_used_at` before releasing model Arcs.
    _recognizer_touch: Option<crate::batch::TouchOnDrop>,
    _punctuation_touch: Option<crate::batch::TouchOnDrop>,
    recognizer: Option<Arc<Recognizer>>,
    stream: Option<SafeStream>,
    vad: Option<Box<dyn StreamingVadPort>>,
    punctuation: Option<Arc<dyn PunctuationModel>>,
    pub total_samples: usize,
    pub segment_start_time: f64,
    pub offline_state: OfflineState,
    vad_model: Option<String>,
    vad_buffer: f32,
    pub current_segment_id: Option<String>,
    last_partial_metric_sample: usize,
    is_running: bool,
    pub record_diagnostics: RecordDiagnosticsState,
    pub normalization_options: TranscriptNormalizationOptions,
    pub postprocessor: TranscriptPostprocessor,
    pub last_partial_decode_ms: Arc<AtomicU64>,
    pub speaker_tracker:
        Option<Arc<std::sync::Mutex<crate::streaming::speaker_tracker::OnlineSpeakerTracker>>>,
    pub current_turn_samples: Vec<f32>,
    pub enable_partial_decoding: bool,
}
impl Default for SherpaInstance {
    fn default() -> Self {
        Self {
            _recognizer_touch: None,
            _punctuation_touch: None,
            recognizer: None,
            stream: None,
            vad: None,
            punctuation: None,
            total_samples: 0,
            segment_start_time: 0.0,
            offline_state: OfflineState::default(),
            vad_model: None,
            vad_buffer: 0.0,
            current_segment_id: None,
            last_partial_metric_sample: 0,
            is_running: false,
            record_diagnostics: RecordDiagnosticsState::default(),
            normalization_options: TranscriptNormalizationOptions::default(),
            postprocessor: TranscriptPostprocessor::default(),
            last_partial_decode_ms: Arc::new(AtomicU64::new(0)),
            speaker_tracker: None,
            current_turn_samples: Vec::new(),
            enable_partial_decoding: true,
        }
    }
}

impl SherpaInstance {
    pub fn is_running(&self) -> bool {
        self.is_running
    }

    pub fn recognizer(&self) -> Option<&Recognizer> {
        self.recognizer.as_deref()
    }

    pub fn recognizer_clone(&self) -> Option<Arc<Recognizer>> {
        self.recognizer.clone()
    }

    pub fn set_recognizer(&mut self, recognizer: Arc<Recognizer>) {
        self.recognizer = Some(recognizer);
    }

    pub(crate) fn set_recognizer_with_touch(
        &mut self,
        recognizer: Arc<Recognizer>,
        touch: crate::batch::TouchOnDrop,
    ) {
        self._recognizer_touch = Some(touch);
        self.recognizer = Some(recognizer);
    }

    pub fn punctuation(&self) -> Option<&dyn PunctuationModel> {
        self.punctuation.as_deref()
    }

    pub fn punctuation_clone(&self) -> Option<Arc<dyn PunctuationModel>> {
        self.punctuation.clone()
    }

    pub fn has_punctuation(&self) -> bool {
        self.punctuation.is_some()
    }

    pub fn set_punctuation(&mut self, punctuation: Option<Arc<dyn PunctuationModel>>) {
        self.punctuation = punctuation;
    }

    pub(crate) fn set_punctuation_with_touch(
        &mut self,
        punctuation: Option<Arc<dyn PunctuationModel>>,
        touch: Option<crate::batch::TouchOnDrop>,
    ) {
        self._punctuation_touch = touch;
        self.punctuation = punctuation;
    }

    pub fn configure_vad_instance(
        &mut self,
        vad: Option<Box<dyn StreamingVadPort>>,
        vad_model: Option<String>,
        vad_buffer: f32,
    ) {
        self.vad = vad;
        self.vad_model = vad_model;
        self.vad_buffer = vad_buffer;
    }

    pub fn vad_model(&self) -> Option<&str> {
        self.vad_model.as_deref()
    }

    pub fn reset_or_reload_vad(&mut self) {
        if let Some(vad) = self.vad.as_mut() {
            vad.reset();
        }
    }
    pub fn has_vad_configuration(&self) -> bool {
        self.vad_model.is_some()
    }
    pub fn has_active_vad(&self) -> bool {
        self.vad.is_some()
    }

    pub fn vad(&self) -> Option<&dyn StreamingVadPort> {
        self.vad.as_deref()
    }

    pub fn vad_mut(&mut self) -> Option<&mut (dyn StreamingVadPort + 'static)> {
        self.vad.as_deref_mut()
    }
    pub fn vad_buffer(&self) -> f32 {
        self.vad_buffer
    }

    pub fn stream(&self) -> Option<&SafeStream> {
        self.stream.as_ref()
    }

    pub fn take_stream(&mut self) -> Option<SafeStream> {
        self.stream.take()
    }

    pub fn restore_stream(&mut self, stream: SafeStream) {
        self.stream = Some(stream);
    }

    pub fn should_record_partial_metric(&self, interval_samples: usize) -> bool {
        self.last_partial_metric_sample == 0
            || self
                .total_samples
                .saturating_sub(self.last_partial_metric_sample)
                >= interval_samples
    }

    pub fn mark_partial_metric_sample(&mut self) {
        self.last_partial_metric_sample = self.total_samples;
    }

    pub fn clear_partial_metric_sample(&mut self) {
        self.last_partial_metric_sample = 0;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackoffLevel {
    /// Level 0: baseline refresh rate (e.g. 200ms)
    Normal = 0,
    /// Level 1: 1.5x baseline (e.g. 300ms)
    Relaxed = 1,
    /// Level 2: 2.5x baseline (e.g. 500ms)
    Conservative = 2,
    /// Level 3: 4.0x baseline (e.g. 800ms)
    Sparse = 3,
    /// Level 4: SentenceOnly (0 partial refreshes during speech, only VAD segment final)
    SentenceOnly = 4,
}

impl BackoffLevel {
    pub fn step_down(self) -> Self {
        match self {
            Self::Normal => Self::Relaxed,
            Self::Relaxed => Self::Conservative,
            Self::Conservative => Self::Sparse,
            Self::Sparse | Self::SentenceOnly => Self::SentenceOnly,
        }
    }

    pub fn step_up(self) -> Self {
        match self {
            Self::SentenceOnly => Self::Sparse,
            Self::Sparse => Self::Conservative,
            Self::Conservative => Self::Relaxed,
            Self::Relaxed | Self::Normal => Self::Normal,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicBackoffState {
    initial_interval_ms: u64,
    level: BackoffLevel,
    consecutive_clean_utterances: u32,
    overrun_in_current_utterance: bool,
}

impl Default for DynamicBackoffState {
    fn default() -> Self {
        Self::new(200)
    }
}

impl DynamicBackoffState {
    pub fn new(initial_interval_ms: u64) -> Self {
        Self {
            initial_interval_ms: initial_interval_ms.max(50),
            level: BackoffLevel::Normal,
            consecutive_clean_utterances: 0,
            overrun_in_current_utterance: false,
        }
    }

    pub fn initial_interval_ms(&self) -> u64 {
        self.initial_interval_ms
    }

    pub fn set_initial_interval_ms(&mut self, interval_ms: u64) {
        self.initial_interval_ms = interval_ms.max(50);
    }

    pub fn level(&self) -> BackoffLevel {
        self.level
    }

    pub fn is_sentence_only(&self) -> bool {
        self.level == BackoffLevel::SentenceOnly
    }

    pub fn current_interval_ms(&self) -> Option<u64> {
        match self.level {
            BackoffLevel::Normal => Some(self.initial_interval_ms),
            BackoffLevel::Relaxed => Some((self.initial_interval_ms * 3) / 2),
            BackoffLevel::Conservative => Some((self.initial_interval_ms * 5) / 2),
            BackoffLevel::Sparse => Some(self.initial_interval_ms * 4),
            BackoffLevel::SentenceOnly => None,
        }
    }

    pub fn should_run_partial(&self, elapsed: std::time::Duration) -> bool {
        match self.current_interval_ms() {
            Some(interval_ms) => elapsed.as_millis() as u64 >= interval_ms,
            None => false,
        }
    }

    pub fn record_overrun(&mut self) {
        self.overrun_in_current_utterance = true;
        self.consecutive_clean_utterances = 0;
        self.level = self.level.step_down();
    }

    pub fn record_decode_duration(&mut self, decode_ms: u64) {
        if let Some(target_interval) = self.current_interval_ms() {
            // If decode time exceeds 85% of target interval, step down
            if decode_ms * 100 > target_interval * 85 {
                self.overrun_in_current_utterance = true;
                self.consecutive_clean_utterances = 0;
                self.level = self.level.step_down();
            }
        }
    }

    pub fn on_utterance_end(&mut self, clean: bool) {
        if clean && !self.overrun_in_current_utterance {
            self.consecutive_clean_utterances = self.consecutive_clean_utterances.saturating_add(1);
            if self.consecutive_clean_utterances >= 2 {
                self.level = self.level.step_up();
                self.consecutive_clean_utterances = 0;
            }
        } else {
            self.consecutive_clean_utterances = 0;
        }
        self.overrun_in_current_utterance = false;
    }
}

pub struct OfflineState {
    speech_buffer: Vec<Vec<f32>>,
    ring_buffer: VecDeque<Vec<f32>>,
    is_speaking: bool,
    last_inference_time: Instant,
    utterance_start_sample: usize,
    backoff: DynamicBackoffState,
}

impl Default for OfflineState {
    fn default() -> Self {
        Self {
            speech_buffer: Vec::new(),
            ring_buffer: VecDeque::new(),
            is_speaking: false,
            last_inference_time: Instant::now(),
            utterance_start_sample: 0,
            backoff: DynamicBackoffState::default(),
        }
    }
}

impl OfflineState {
    pub fn with_initial_refresh_rate(initial_refresh_rate_ms: u64) -> Self {
        Self {
            speech_buffer: Vec::new(),
            ring_buffer: VecDeque::new(),
            is_speaking: false,
            last_inference_time: Instant::now(),
            utterance_start_sample: 0,
            backoff: DynamicBackoffState::new(initial_refresh_rate_ms),
        }
    }

    pub fn backoff(&self) -> &DynamicBackoffState {
        &self.backoff
    }

    pub fn backoff_mut(&mut self) -> &mut DynamicBackoffState {
        &mut self.backoff
    }

    pub fn set_initial_refresh_rate(&mut self, rate_ms: u64) {
        self.backoff.set_initial_interval_ms(rate_ms);
    }

    pub fn is_speech_active(&self) -> bool {
        self.is_speaking
    }

    pub fn begin_speech(&mut self, total_samples: usize, samples_to_keep: usize) {
        self.is_speaking = true;
        let context = self.ring_context(samples_to_keep);
        let context_len = context.len();
        if !context.is_empty() {
            self.speech_buffer.push(context);
        }
        self.utterance_start_sample = total_samples.saturating_sub(context_len);
        self.ring_buffer.clear();
    }

    pub fn push_speech_chunk(&mut self, samples: Vec<f32>) {
        self.speech_buffer.push(samples);
    }
    pub fn finish_speech(&mut self) {
        self.is_speaking = false;
    }

    pub fn finish_speech_with_chunk(&mut self, samples: Vec<f32>) {
        self.is_speaking = false;
        self.push_speech_chunk(samples);
    }

    pub fn clear_speech_buffer(&mut self) {
        self.speech_buffer.clear();
    }

    pub fn buffered_speech_chunk_count(&self) -> usize {
        self.speech_buffer.len()
    }

    pub fn buffered_speech_sample_count(&self) -> usize {
        buffered_sample_count(&self.speech_buffer)
    }

    pub fn push_ring_chunk(&mut self, samples: Vec<f32>, max_chunks: usize) {
        self.ring_buffer.push_back(samples);
        while self.ring_buffer.len() > max_chunks {
            self.ring_buffer.pop_front();
        }
    }

    pub fn push_ring_chunk_with_sample_limit(
        &mut self,
        samples: Vec<f32>,
        max_samples: usize,
        trim_slack_samples: usize,
    ) {
        self.ring_buffer.push_back(samples);
        let mut ring_len = self.ring_sample_count();
        while ring_len > max_samples + trim_slack_samples {
            if let Some(first) = self.ring_buffer.front() {
                let first_len = first.len();
                if ring_len.saturating_sub(first_len) >= max_samples {
                    self.ring_buffer.pop_front();
                    ring_len = ring_len.saturating_sub(first_len);
                } else {
                    break;
                }
            } else {
                break;
            }
        }
    }

    pub fn ring_sample_count(&self) -> usize {
        self.ring_buffer.iter().map(Vec::len).sum()
    }

    pub fn speech_chunks(&self) -> &[Vec<f32>] {
        &self.speech_buffer
    }

    pub fn utterance_start_seconds(&self, sample_rate: f64) -> f64 {
        self.utterance_start_sample as f64 / sample_rate
    }

    pub fn should_run_partial(&self, now: Instant) -> bool {
        let elapsed = now.duration_since(self.last_inference_time);
        self.backoff.should_run_partial(elapsed)
    }

    pub fn should_run_inference(&self, now: Instant, min_interval_ms: u128) -> bool {
        now.duration_since(self.last_inference_time).as_millis() > min_interval_ms
    }

    pub fn mark_inference_time(&mut self, now: Instant) {
        self.last_inference_time = now;
    }

    pub fn record_overrun(&mut self) {
        self.backoff.record_overrun();
    }

    pub fn record_decode_duration(&mut self, decode_ms: u64) {
        self.backoff.record_decode_duration(decode_ms);
    }

    pub fn on_utterance_end(&mut self, clean: bool) {
        self.backoff.on_utterance_end(clean);
    }

    fn ring_context(&self, samples_to_keep: usize) -> Vec<f32> {
        if self.ring_buffer.is_empty() {
            return Vec::new();
        }

        let ring_flat: Vec<f32> = self.ring_buffer.iter().flatten().copied().collect();
        let keep_start = ring_flat.len().saturating_sub(samples_to_keep);
        ring_flat[keep_start..].to_vec()
    }
}

#[derive(Default)]
pub struct RecordDiagnosticsState {
    first_sample_logged: bool,
    skipped_while_stopped_logged: bool,
    first_segment_emitted: Arc<AtomicBool>,
}

impl RecordDiagnosticsState {
    pub fn should_log_first_sample(&self) -> bool {
        !self.first_sample_logged
    }

    pub fn mark_first_sample_logged(&mut self) {
        self.first_sample_logged = true;
    }

    pub fn should_log_skipped_while_stopped(&self) -> bool {
        !self.skipped_while_stopped_logged
    }

    pub fn mark_skipped_while_stopped_logged(&mut self) {
        self.skipped_while_stopped_logged = true;
    }

    pub fn first_segment_emitted_flag(&self) -> &Arc<AtomicBool> {
        &self.first_segment_emitted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(provider: Option<&str>) -> ModelConfigKey {
        ModelConfigKey {
            model_path: "C:/models/demo".to_string(),
            model_type: "sensevoice".to_string(),
            num_threads: 4,
            enable_itn: true,
            language: "auto".to_string(),
            hotwords: None,
            gpu_provider: provider.map(str::to_string),
        }
    }

    #[test]
    fn model_config_key_separates_gpu_provider() {
        assert_ne!(key(Some("cpu")), key(Some("cuda")));
        assert_ne!(key(Some("cpu")), key(None));
        assert_eq!(key(Some("cpu")), key(Some("cpu")));
    }

    #[tokio::test]
    async fn recognizer_pool_reuses_cells_across_gpu_fallback_aliases() {
        let pool = RecognizerPool::new();
        let base_key = key(None);

        let (cell, is_new) = pool
            .recognizer_cell_for_gpu_plan(
                &base_key,
                vec![Some("cuda".to_string()), Some("cpu".to_string())],
                Some("cuda".to_string()),
            )
            .await;

        assert!(is_new);

        pool.register_recognizer_gpu_provider(&base_key, Some("cpu".to_string()), cell.clone())
            .await;

        let (fallback_cell, fallback_is_new) = pool
            .recognizer_cell_for_gpu_plan(
                &base_key,
                vec![Some("cpu".to_string()), Some("cuda".to_string())],
                Some("cpu".to_string()),
            )
            .await;

        assert!(!fallback_is_new);
        assert!(Arc::ptr_eq(&cell, &fallback_cell));
    }

    #[tokio::test]
    async fn recognizer_pool_rekey_removes_stale_primary_provider_and_reports_matched_provider() {
        let pool = RecognizerPool::new();
        let base_key = key(None);

        let (cell, is_new, matched) = pool
            .recognizer_cell_and_provider_for_gpu_plan(
                &base_key,
                vec![Some("cuda".to_string()), None],
                Some("cuda".to_string()),
            )
            .await;
        assert!(is_new);
        assert_eq!(matched.as_deref(), Some("cuda"));
        let rec = Arc::new(Recognizer::test_dummy());
        assert!(cell.set(rec.clone()).is_ok());

        pool.rekey_recognizer_gpu_provider(
            &base_key,
            &Some("cuda".to_string()),
            None,
            cell.clone(),
        )
        .await;

        let (reused_cell, reused_is_new, reused_matched) = pool
            .recognizer_cell_and_provider_for_gpu_plan(
                &base_key,
                vec![Some("cuda".to_string()), None],
                Some("cuda".to_string()),
            )
            .await;
        assert!(!reused_is_new);
        assert_eq!(reused_matched, None);
        assert!(Arc::ptr_eq(&cell, &reused_cell));
    }

    #[tokio::test]
    async fn recognizer_pool_does_not_mask_newly_available_cuda_with_prior_cpu_cell() {
        let pool = RecognizerPool::new();
        let base_key = key(None);

        let (cpu_cell, cpu_is_new, cpu_matched) = pool
            .recognizer_cell_and_provider_for_gpu_plan(
                &base_key,
                vec![Some("cpu".to_string())],
                Some("cpu".to_string()),
            )
            .await;
        assert!(cpu_is_new);
        assert_eq!(cpu_matched.as_deref(), Some("cpu"));
        assert!(cpu_cell.set(Arc::new(Recognizer::test_dummy())).is_ok());

        // Switching to an auto plan with CUDA available must allocate a primary CUDA cell
        // instead of reusing the prior unrelated CPU cell.
        let (cuda_cell, cuda_is_new, cuda_matched) = pool
            .recognizer_cell_and_provider_for_gpu_plan(
                &base_key,
                vec![Some("cuda".to_string()), Some("cpu".to_string())],
                Some("cuda".to_string()),
            )
            .await;
        assert!(cuda_is_new);
        assert_eq!(cuda_matched.as_deref(), Some("cuda"));
        assert!(!Arc::ptr_eq(&cpu_cell, &cuda_cell));

        // If CUDA initialization fails and is rekeyed to CPU within the same epoch,
        // subsequent auto queries reuse that fallback cell rather than failing repeatedly.
        pool.rekey_recognizer_gpu_provider(
            &base_key,
            &Some("cuda".to_string()),
            Some("cpu".to_string()),
            cuda_cell.clone(),
        )
        .await;
        let _keep_alive = Arc::new(Recognizer::test_dummy());
        let _ = cuda_cell.set(_keep_alive.clone());

        let (fallback_cell, fallback_is_new, fallback_matched) = pool
            .recognizer_cell_and_provider_for_gpu_plan(
                &base_key,
                vec![Some("cuda".to_string()), Some("cpu".to_string())],
                Some("cuda".to_string()),
            )
            .await;
        assert!(!fallback_is_new);
        assert_eq!(fallback_matched.as_deref(), Some("cpu"));
        assert!(Arc::ptr_eq(&cuda_cell, &fallback_cell));

        // Once the CUDA addon epoch bumps (e.g. addon reactivated), stale fallback mapping clears.
        sona_core::runtime::cuda_addon::deactivate_cuda_addon();
        let (retried_cell, retried_is_new, retried_matched) = pool
            .recognizer_cell_and_provider_for_gpu_plan(
                &base_key,
                vec![Some("cuda".to_string()), Some("cpu".to_string())],
                Some("cuda".to_string()),
            )
            .await;
        assert!(retried_is_new);
        assert_eq!(retried_matched.as_deref(), Some("cuda"));
        assert!(!Arc::ptr_eq(&cuda_cell, &retried_cell));
    }

    #[tokio::test]
    async fn recognizer_pool_reuses_punctuation_cells_by_path() {
        let pool = RecognizerPool::new();

        let first = pool
            .punctuation_cell_for_path("C:/models/punctuation.onnx".to_string())
            .await;
        let second = pool
            .punctuation_cell_for_path("C:/models/punctuation.onnx".to_string())
            .await;

        assert!(Arc::ptr_eq(&first, &second));
    }

    #[tokio::test]
    async fn recognizer_pool_evicts_idle_models_on_key_switch() {
        let pool = RecognizerPool::new();
        let key1 = key(None);
        let mut key2 = key(None);
        key2.model_type = "whisper".to_string();
        key2.model_path = "C:/models/whisper".to_string();
        let mut key3 = key(None);
        key3.model_type = "paraformer".to_string();
        key3.model_path = "C:/models/paraformer".to_string();

        // 1. Load model 1 into pool
        let (cell1, is_new1) = pool
            .recognizer_cell_for_gpu_plan(
                &key1,
                vec![Some("cpu".to_string())],
                Some("cpu".to_string()),
            )
            .await;
        assert!(is_new1);
        let rec1 = Arc::new(Recognizer::test_dummy());
        assert!(cell1.set(rec1.clone()).is_ok());
        // Drop local references so only the pool holds cell1/rec1 (strong_count == 1)
        drop(rec1);
        drop(cell1);
        assert_eq!(pool.cached_recognizer_count().await, 1);

        // 2. Switch to model 2: model 1 is idle and should be evicted
        let (cell2, is_new2) = pool
            .recognizer_cell_for_gpu_plan(
                &key2,
                vec![Some("cpu".to_string())],
                Some("cpu".to_string()),
            )
            .await;
        assert!(is_new2);
        // Only model 2 remains in pool
        assert_eq!(pool.cached_recognizer_count().await, 1);

        // 3. Model 2 is actively used by a session (strong_count == 2)
        let rec2 = Arc::new(Recognizer::test_dummy());
        assert!(cell2.set(rec2.clone()).is_ok());
        let active_session_rec2 = rec2.clone();
        drop(rec2);
        drop(cell2);
        assert_eq!(Arc::strong_count(&active_session_rec2), 2);

        // 4. Switch to model 3 while model 2 is still active in a session
        let (cell3, is_new3) = pool
            .recognizer_cell_for_gpu_plan(
                &key3,
                vec![Some("cpu".to_string())],
                Some("cpu".to_string()),
            )
            .await;
        assert!(is_new3);
        // Both model 2 (active) and model 3 (new) are in the pool
        assert_eq!(pool.cached_recognizer_count().await, 2);

        // 5. Session finishes and releases model 2 (strong_count drops to 1)
        drop(active_session_rec2);

        // Re-querying or pruning with model 3 active evicts model 2
        let (cell3_again, is_new3_again) = pool
            .recognizer_cell_for_gpu_plan(
                &key3,
                vec![Some("cpu".to_string())],
                Some("cpu".to_string()),
            )
            .await;
        assert!(!is_new3_again);
        assert!(Arc::ptr_eq(&cell3, &cell3_again));
        // Model 2 was evicted, only model 3 remains
        assert_eq!(pool.cached_recognizer_count().await, 1);

        // 6. prune_all_idle removes model 3 as well if it's idle
        let rec3 = Arc::new(Recognizer::test_dummy());
        assert!(cell3.set(rec3).is_ok());
        drop(cell3);
        drop(cell3_again);
        pool.prune_all_idle().await;
        assert_eq!(pool.cached_recognizer_count().await, 0);
    }

    #[tokio::test]
    async fn recognizer_pool_evicts_idle_model_on_gpu_provider_switch() {
        let pool = RecognizerPool::new();
        let key_base = key(None);

        // Load model on cuda
        let (cell_cuda, is_new1) = pool
            .recognizer_cell_for_gpu_plan(
                &key_base,
                vec![Some("cuda".to_string())],
                Some("cuda".to_string()),
            )
            .await;
        assert!(is_new1);
        let rec_cuda = Arc::new(Recognizer::test_dummy());
        assert!(cell_cuda.set(rec_cuda).is_ok());
        let weak_cuda = Arc::downgrade(&cell_cuda);
        drop(cell_cuda);
        assert_eq!(pool.cached_recognizer_count().await, 1);

        // Switch to cpu only: cuda is idle and should be evicted
        let (cell_cpu, is_new2) = pool
            .recognizer_cell_for_gpu_plan(
                &key_base,
                vec![Some("cpu".to_string())],
                Some("cpu".to_string()),
            )
            .await;
        assert!(is_new2);
        assert_eq!(weak_cuda.strong_count(), 0);
        assert!(cell_cpu.get().is_none());
        // CUDA instance was evicted, only CPU instance remains
        assert_eq!(pool.cached_recognizer_count().await, 1);
    }

    #[tokio::test]
    async fn punctuation_pool_evicts_idle_punctuations_on_switch() {
        let pool = RecognizerPool::new();
        let path1 = "C:/models/punct1.onnx".to_string();
        let path2 = "C:/models/punct2.onnx".to_string();

        let cell1 = pool.punctuation_cell_for_path(path1.clone()).await;
        let punct1: Arc<dyn PunctuationModel> =
            Arc::new(crate::punctuation::Punctuation::test_dummy());
        assert!(cell1.set(punct1).is_ok());
        drop(cell1);
        assert_eq!(pool.cached_punctuation_count().await, 1);

        // Switch to punct2: punct1 is idle and should be evicted
        let cell2 = pool.punctuation_cell_for_path(path2.clone()).await;
        assert_eq!(pool.cached_punctuation_count().await, 1);

        // Actively held punct2
        let punct2: Arc<dyn PunctuationModel> =
            Arc::new(crate::punctuation::Punctuation::test_dummy());
        assert!(cell2.set(punct2.clone()).is_ok());
        let active_session_punct = punct2.clone();
        drop(punct2);
        drop(cell2);

        // Re-accessing punct1 while punct2 is active keeps punct2
        let _ = pool.punctuation_cell_for_path(path1.clone()).await;
        assert_eq!(pool.cached_punctuation_count().await, 2);

        drop(active_session_punct);
        pool.prune_idle_punctuations(Some(&path1)).await;
        assert_eq!(pool.cached_punctuation_count().await, 1);

        pool.prune_all_idle().await;
        assert_eq!(pool.cached_punctuation_count().await, 0);
    }

    #[tokio::test]
    async fn vad_pool_caches_recycles_and_prunes_vad() {
        let pool = RecognizerPool::new();
        assert_eq!(pool.cached_vad_count().await, 0);

        pool.set_vad_engines(VadEngineSet::empty()).await;
        assert_eq!(pool.cached_vad_count().await, 0);

        // Pruning on empty cache is safe
        pool.prune_idle_vads(None).await;
        assert_eq!(pool.cached_vad_count().await, 0);

        // Prune all clears any idle vads
        pool.prune_all_idle().await;
        assert_eq!(pool.cached_vad_count().await, 0);
    }

    #[test]
    fn vad_configuration_is_owned_by_the_runtime_instance() {
        let mut instance = SherpaInstance::default();

        instance.configure_vad_instance(None, Some(String::new()), 0.75);

        assert!(instance.has_vad_configuration());
        assert_eq!(instance.vad_buffer(), 0.75);
        assert!(instance.vad().is_none());
    }

    #[test]
    fn partial_metric_sample_tracking_is_interval_based() {
        let mut instance = SherpaInstance::default();

        assert!(instance.should_record_partial_metric(16_000));

        instance.total_samples = 8_000;
        instance.mark_partial_metric_sample();

        instance.total_samples = 23_999;
        assert!(!instance.should_record_partial_metric(16_000));

        instance.total_samples = 24_000;
        assert!(instance.should_record_partial_metric(16_000));

        instance.clear_partial_metric_sample();
        assert!(instance.should_record_partial_metric(16_000));
    }

    #[test]
    fn start_and_stop_reset_per_run_state_without_dropping_attachments() {
        let mut instance = SherpaInstance {
            total_samples: 42,
            segment_start_time: 1.25,
            vad_model: Some("vad.onnx".to_string()),
            current_segment_id: Some("segment-1".to_string()),
            record_diagnostics: RecordDiagnosticsState {
                first_sample_logged: true,
                skipped_while_stopped_logged: true,
                first_segment_emitted: Arc::new(AtomicBool::new(true)),
            },
            ..Default::default()
        };
        instance.total_samples = 24;
        instance.mark_partial_metric_sample();
        instance.total_samples = 42;
        instance.offline_state.push_speech_chunk(vec![1.0, 2.0]);
        instance.offline_state.push_ring_chunk(vec![3.0], 10);

        start_instance_runtime(&mut instance, None);

        assert!(instance.is_running());
        assert_eq!(instance.total_samples, 0);
        assert_eq!(instance.segment_start_time, 0.0);
        assert!(instance.offline_state.speech_chunks().is_empty());
        assert_eq!(instance.offline_state.ring_sample_count(), 0);
        assert_eq!(instance.current_segment_id, None);
        assert!(instance.should_record_partial_metric(1));
        assert!(instance.record_diagnostics.should_log_first_sample());
        assert!(
            instance
                .record_diagnostics
                .should_log_skipped_while_stopped()
        );
        assert_eq!(instance.vad_model.as_deref(), Some("vad.onnx"));

        instance.total_samples = 9;
        instance.current_segment_id = Some("segment-2".to_string());
        stop_instance_runtime(&mut instance);

        assert!(!instance.is_running());
        assert_eq!(instance.total_samples, 0);
        assert_eq!(instance.current_segment_id, None);
        assert!(instance.stream().is_none());
        assert_eq!(instance.vad_model.as_deref(), Some("vad.onnx"));
    }

    #[test]
    fn buffered_sample_count_sums_chunk_lengths() {
        assert_eq!(
            buffered_sample_count(&[vec![0.0, 1.0], vec![2.0], vec![]]),
            3
        );
    }

    #[test]
    fn offline_state_moves_ring_context_into_speech_buffer() {
        let mut state = OfflineState::default();
        state.push_ring_chunk(vec![1.0, 2.0], 10);
        state.push_ring_chunk(vec![3.0, 4.0, 5.0], 10);

        state.begin_speech(100, 3);

        assert!(state.is_speech_active());
        assert_eq!(state.speech_chunks(), &[vec![3.0, 4.0, 5.0]]);
        assert!((state.utterance_start_seconds(10.0) - 9.7).abs() < f64::EPSILON);

        state.push_speech_chunk(vec![6.0]);
        state.finish_speech_with_chunk(vec![7.0]);

        assert!(!state.is_speech_active());
        assert_eq!(
            state.speech_chunks(),
            &[vec![3.0, 4.0, 5.0], vec![6.0], vec![7.0]]
        );

        state.clear_speech_buffer();

        assert!(state.speech_chunks().is_empty());
    }

    #[test]
    fn offline_state_trims_ring_buffer_by_sample_budget() {
        let mut state = OfflineState::default();

        state.push_ring_chunk_with_sample_limit(vec![1.0; 3_000], 4_800, 4_000);
        state.push_ring_chunk_with_sample_limit(vec![2.0; 3_000], 4_800, 4_000);
        state.push_ring_chunk_with_sample_limit(vec![3.0; 3_000], 4_800, 4_000);

        assert_eq!(state.ring_sample_count(), 6_000);
    }

    #[test]
    fn offline_state_tracks_inference_interval() {
        let mut state = OfflineState::default();
        let now = Instant::now();

        state.mark_inference_time(now - std::time::Duration::from_millis(250));

        assert!(state.should_run_inference(now, 200));

        state.mark_inference_time(now);

        assert!(!state.should_run_inference(now, 200));
    }

    #[test]
    fn dynamic_backoff_steps_down_on_overrun_and_recovers_after_clean_utterances() {
        let mut backoff = DynamicBackoffState::new(200);
        assert_eq!(backoff.level(), BackoffLevel::Normal);
        assert_eq!(backoff.current_interval_ms(), Some(200));
        assert!(!backoff.is_sentence_only());

        // Overrun 1: Relaxed (1.5x -> 300ms)
        backoff.record_overrun();
        assert_eq!(backoff.level(), BackoffLevel::Relaxed);
        assert_eq!(backoff.current_interval_ms(), Some(300));

        // Overrun 2: Conservative (2.5x -> 500ms)
        backoff.record_overrun();
        assert_eq!(backoff.level(), BackoffLevel::Conservative);
        assert_eq!(backoff.current_interval_ms(), Some(500));

        // Overrun 3: Sparse (4.0x -> 800ms)
        backoff.record_overrun();
        assert_eq!(backoff.level(), BackoffLevel::Sparse);
        assert_eq!(backoff.current_interval_ms(), Some(800));

        // Overrun 4: SentenceOnly (None)
        backoff.record_overrun();
        assert_eq!(backoff.level(), BackoffLevel::SentenceOnly);
        assert_eq!(backoff.current_interval_ms(), None);
        assert!(backoff.is_sentence_only());
        assert!(!backoff.should_run_partial(std::time::Duration::from_secs(10)));

        // Overrun occurred in current utterance
        backoff.record_overrun();
        assert_eq!(backoff.level(), BackoffLevel::SentenceOnly);

        // Utterance with overrun ends (cleans overrun flag, clean count = 0)
        backoff.on_utterance_end(true);
        assert_eq!(backoff.level(), BackoffLevel::SentenceOnly);

        // Clean utterance 1: clean count = 1 (needs 2 consecutive clean utterances to step up)
        backoff.on_utterance_end(true);
        assert_eq!(backoff.level(), BackoffLevel::SentenceOnly);

        // Clean utterance 2: clean count = 2 -> recovers to Sparse
        backoff.on_utterance_end(true);
        assert_eq!(backoff.level(), BackoffLevel::Sparse);
        assert_eq!(backoff.current_interval_ms(), Some(800));

        // Clean utterance 3: clean count = 1
        backoff.on_utterance_end(true);
        assert_eq!(backoff.level(), BackoffLevel::Sparse);

        // Clean utterance 4: clean count = 2 -> recovers to Conservative
        backoff.on_utterance_end(true);
        assert_eq!(backoff.level(), BackoffLevel::Conservative);
        backoff.on_utterance_end(false);
        backoff.on_utterance_end(true);
        assert_eq!(backoff.level(), BackoffLevel::Conservative);
    }

    #[test]
    fn dynamic_backoff_steps_down_on_high_decode_duration() {
        let mut backoff = DynamicBackoffState::new(200);
        assert_eq!(backoff.level(), BackoffLevel::Normal);

        // Decode time 150ms <= 200 * 0.85 (170ms) -> no step down
        backoff.record_decode_duration(150);
        assert_eq!(backoff.level(), BackoffLevel::Normal);

        // Decode time 180ms > 200 * 0.85 -> steps down to Relaxed (300ms)
        backoff.record_decode_duration(180);
        assert_eq!(backoff.level(), BackoffLevel::Relaxed);
        assert_eq!(backoff.current_interval_ms(), Some(300));
    }

    #[tokio::test]
    async fn recognizer_pool_resolves_rekeyed_provider_and_skips_orphaned_memory_guards() {
        use sona_core::runtime::model_memory::{
            AttributionConfidence, ModelFamily, ModelMemoryRegistry, NoopMemoryProbe,
            RegisteredModelSpec,
        };

        let pool = RecognizerPool::new();
        let base_key = key(None);
        let (cell, _, _) = pool
            .recognizer_cell_and_provider_for_gpu_plan(
                &base_key,
                vec![Some("cuda".to_string()), None],
                Some("cuda".to_string()),
            )
            .await;
        pool.rekey_recognizer_gpu_provider(
            &base_key,
            &Some("cuda".to_string()),
            None,
            cell.clone(),
        )
        .await;

        assert_eq!(
            pool.resolve_recognizer_gpu_provider(&base_key, &cell).await,
            Some(None)
        );

        let registry = ModelMemoryRegistry::with_probe(Arc::new(NoopMemoryProbe));
        let make_guard = |id: &str| {
            registry.register_model(RegisteredModelSpec {
                id: id.to_string(),
                family: ModelFamily::AsrStreaming,
                display_name: "Demo".to_string(),
                model_path: "C:/models/demo".to_string(),
                execution_provider: "cpu".to_string(),
                uses_mmap: false,
                file_size_mb: Some(10.0),
                ram_delta_mb: None,
                vram_delta_mb: None,
                estimated_ram_mb: Some(10.0),
                estimated_vram_mb: None,
                attribution_confidence: AttributionConfidence::FileSizeFallback,
                active_leases: None,
                lease_counter: None,
                default_leases: 0,
            })
        };

        let punct_path = "C:/models/punct.onnx".to_string();
        let punct_cell = pool.punctuation_cell_for_path(punct_path.clone()).await;

        // Clear the pool before late guard registrations arrive; guards must drop instead of leaking.
        pool.clear().await;
        pool.register_recognizer_memory_guard(
            base_key.with_gpu_provider(None),
            &cell,
            make_guard("stale-rec"),
        )
        .await;
        pool.register_punctuation_memory_guard(punct_path, &punct_cell, make_guard("stale-punct"))
            .await;

        assert!(registry.snapshot().loaded_models.is_empty());
    }

    #[tokio::test]
    async fn recognizer_pool_tracks_active_cuda_recognizers_across_prune_and_clear() {
        let pool = RecognizerPool::new();
        let base_key = key(None);
        let (cell, _, _) = pool
            .recognizer_cell_and_provider_for_gpu_plan(
                &base_key,
                vec![Some("cuda".to_string()), Some("cpu".to_string())],
                Some("cuda".to_string()),
            )
            .await;

        let active_recognizer = Arc::new(Recognizer::test_dummy());
        assert!(cell.set(active_recognizer.clone()).is_ok());
        drop(cell);

        // Active caller holds `active_recognizer` (strong_count == 2):
        // must report active CUDA recognizer even after prune_all_idle() and clear().
        assert!(pool.has_active_cuda_recognizer().await);
        pool.prune_all_idle().await;
        assert!(pool.has_active_cuda_recognizer().await);
        pool.clear().await;
        assert!(pool.has_active_cuda_recognizer().await);

        // Once the active caller drops its handle, the pool has no live CUDA recognizers.
        drop(active_recognizer);
        assert!(!pool.has_active_cuda_recognizer().await);

        // An idle cached CUDA recognizer (strong_count == 1) does not block addon operations.
        let (idle_cell, _, _) = pool
            .recognizer_cell_and_provider_for_gpu_plan(
                &base_key,
                vec![Some("cuda".to_string())],
                Some("cuda".to_string()),
            )
            .await;
        assert!(idle_cell.set(Arc::new(Recognizer::test_dummy())).is_ok());
        drop(idle_cell);
        assert!(!pool.has_active_cuda_recognizer().await);
    }

    #[tokio::test]
    async fn replace_prepared_live_evicts_old_live_recognizer_and_retains_new_one() {
        let pool = RecognizerPool::new();
        let key_a = ModelConfigKey::new(
            "models/model-a".to_string(),
            "zipformer".to_string(),
            2,
            false,
            "zh".to_string(),
            None,
            None,
        );
        let key_b = ModelConfigKey::new(
            "models/model-b".to_string(),
            "zipformer".to_string(),
            2,
            false,
            "zh".to_string(),
            None,
            None,
        );

        let (cell_a, _, _) = pool
            .recognizer_cell_and_provider_for_gpu_plan(&key_a, vec![None], None)
            .await;
        let rec_a = Arc::new(Recognizer::test_dummy());
        assert!(cell_a.set(Arc::clone(&rec_a)).is_ok());
        let weak_a = Arc::downgrade(&rec_a);
        drop(cell_a);

        // Prepare live model A: pool + prepared_live keep it alive.
        pool.replace_prepared_live_and_prune(PreparedLiveLeases {
            _recognizer: Some(rec_a),
            ..Default::default()
        })
        .await;
        assert_eq!(weak_a.strong_count(), 2);

        // Switch live model to B: A's prepared lease drops and A is evicted from the pool, while B stays resident.
        let (cell_b, _, _) = pool
            .recognizer_cell_and_provider_for_gpu_plan(&key_b, vec![None], None)
            .await;
        let rec_b = Arc::new(Recognizer::test_dummy());
        assert!(cell_b.set(Arc::clone(&rec_b)).is_ok());
        let weak_b = Arc::downgrade(&rec_b);
        drop(cell_b);

        pool.replace_prepared_live_and_prune(PreparedLiveLeases {
            _recognizer: Some(rec_b),
            ..Default::default()
        })
        .await;
        assert_eq!(weak_a.strong_count(), 0);
        assert_eq!(weak_b.strong_count(), 2);

        // Releasing live resources (e.g. switching to llama.cpp or online ASR) evicts B.
        pool.release_prepared_live_resources().await;
        assert_eq!(weak_b.strong_count(), 0);
    }

    #[tokio::test]
    async fn prune_unleased_entries_with_summaries_evicts_only_orphaned_entries() {
        use sona_core::runtime::model_memory::{
            AttributionConfidence, ModelFamily, ModelMemoryRegistry, NoopMemoryProbe,
            RegisteredModelSpec,
        };

        let pool = RecognizerPool::new();
        let registry = ModelMemoryRegistry::with_probe(Arc::new(NoopMemoryProbe));
        let key_orphan = ModelConfigKey::new(
            "models/orphan".to_string(),
            "zipformer".to_string(),
            2,
            false,
            "zh".to_string(),
            None,
            None,
        );
        let key_live = ModelConfigKey::new(
            "models/live".to_string(),
            "zipformer".to_string(),
            2,
            false,
            "zh".to_string(),
            None,
            None,
        );

        let (cell_orphan, _, _) = pool
            .recognizer_cell_and_provider_for_gpu_plan(&key_orphan, vec![None], None)
            .await;
        let rec_orphan = Arc::new(Recognizer::test_dummy());
        assert!(cell_orphan.set(Arc::clone(&rec_orphan)).is_ok());
        let weak_orphan = Arc::downgrade(&rec_orphan);
        let guard_orphan = registry.register_model(RegisteredModelSpec {
            id: "asr_streaming:orphan".to_string(),
            family: ModelFamily::AsrStreaming,
            display_name: "Orphan Zipformer".to_string(),
            model_path: "models/orphan".to_string(),
            execution_provider: "cpu".to_string(),
            uses_mmap: false,
            file_size_mb: Some(120.0),
            ram_delta_mb: Some(120.0),
            vram_delta_mb: None,
            estimated_ram_mb: Some(120.0),
            estimated_vram_mb: None,
            attribution_confidence: AttributionConfidence::ExactDelta,
            active_leases: None,
            lease_counter: None,
            default_leases: 0,
        });
        pool.register_recognizer_memory_guard(
            key_orphan.with_gpu_provider(None),
            &cell_orphan,
            guard_orphan,
        )
        .await;
        drop(cell_orphan);

        // Simulate an active recording holding `rec_orphan` while live prepares `key_live`.
        let (cell_live, _, _) = pool
            .recognizer_cell_and_provider_for_gpu_plan(&key_live, vec![None], None)
            .await;
        let rec_live = Arc::new(Recognizer::test_dummy());
        assert!(cell_live.set(Arc::clone(&rec_live)).is_ok());
        let weak_live = Arc::downgrade(&rec_live);
        drop(cell_live);

        pool.replace_prepared_live_and_prune(PreparedLiveLeases {
            _recognizer: Some(rec_live),
            ..Default::default()
        })
        .await;
        // Orphan is still held by active recording (`rec_orphan`), so it survives switch.
        assert_eq!(weak_orphan.strong_count(), 2);
        assert_eq!(weak_live.strong_count(), 2);

        // Recording finishes: orphan drops to strong_count == 1.
        drop(rec_orphan);
        assert_eq!(weak_orphan.strong_count(), 1);

        // Policy pruner evicts the orphaned entry with its summary and keeps `key_live` intact.
        let summaries = pool.prune_unleased_entries_with_summaries(None).await;
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].id, "asr_streaming:orphan");
        assert_eq!(summaries[0].estimated_ram_mb, Some(120.0));
        assert_eq!(weak_orphan.strong_count(), 0);
        assert_eq!(weak_live.strong_count(), 2);
        assert!(registry.snapshot().loaded_models.is_empty());
    }

    #[tokio::test]
    async fn clear_prepared_live_leases_and_ttl_policy_retain_until_expired() {
        let pool = RecognizerPool::new();
        assert!(pool.is_live_resident());

        let key = ModelConfigKey::new(
            "models/live-ttl".to_string(),
            "zipformer".to_string(),
            2,
            false,
            "zh".to_string(),
            None,
            None,
        );
        let (cell, _, _) = pool
            .recognizer_cell_and_provider_for_gpu_plan(&key, vec![None], None)
            .await;
        let rec = Arc::new(Recognizer::test_dummy());
        assert!(cell.set(Arc::clone(&rec)).is_ok());
        let weak = Arc::downgrade(&rec);
        drop(cell);

        let touch = pool.touch_recognizer(&key, None);
        pool.replace_prepared_live_and_prune(PreparedLiveLeases {
            _recognizer_touch: Some(touch),
            _recognizer: Some(rec),
            ..Default::default()
        })
        .await;
        assert_eq!(weak.strong_count(), 2);

        // Turning live residency off clears prepared_live without force-evicting the cached model.
        pool.set_live_residency(false);
        assert!(!pool.is_live_resident());
        pool.clear_prepared_live_leases().await;
        assert_eq!(weak.strong_count(), 1);

        // Under Standard TTL (5 min), the freshly released entry stays cached.
        let summaries = pool
            .prune_unleased_entries_with_summaries(Some(Duration::from_secs(300)))
            .await;
        assert!(summaries.is_empty());
        assert_eq!(weak.strong_count(), 1);

        // Under Immediate / manual Purge Now (`None`), the unleased entry is evicted immediately.
        let _ = pool.prune_unleased_entries_with_summaries(None).await;
        assert_eq!(weak.strong_count(), 0);
    }

    #[tokio::test]
    async fn replace_prepared_live_if_resident_discards_leases_when_disabled_mid_load() {
        let pool = RecognizerPool::new();
        let key = ModelConfigKey::new(
            "models/toctou-live".to_string(),
            "zipformer".to_string(),
            2,
            false,
            "zh".to_string(),
            None,
            None,
        );
        let (cell, _, _) = pool
            .recognizer_cell_and_provider_for_gpu_plan(&key, vec![None], None)
            .await;
        let rec = Arc::new(Recognizer::test_dummy());
        assert!(cell.set(Arc::clone(&rec)).is_ok());
        let weak = Arc::downgrade(&rec);
        drop(cell);

        // Residency is turned off while an in-flight load was running.
        pool.set_live_residency(false);
        let touch = pool.touch_recognizer(&key, None);
        pool.replace_prepared_live_if_resident_and_prune(PreparedLiveLeases {
            _recognizer_touch: Some(touch),
            _recognizer: Some(rec),
            ..Default::default()
        })
        .await;

        // Prepared lease must NOT be retained (strong_count == 1), while cache stays intact for policy.
        assert_eq!(weak.strong_count(), 1);
    }

    #[tokio::test]
    async fn prune_unleased_retains_initialized_cell_held_by_concurrent_caller() {
        let pool = RecognizerPool::new();
        let key = ModelConfigKey::new(
            "models/concurrent-cell".to_string(),
            "zipformer".to_string(),
            2,
            false,
            "zh".to_string(),
            None,
            None,
        );
        let (cell, _, _) = pool
            .recognizer_cell_and_provider_for_gpu_plan(&key, vec![None], None)
            .await;
        let rec = Arc::new(Recognizer::test_dummy());
        assert!(cell.set(Arc::clone(&rec)).is_ok());
        let weak = Arc::downgrade(&rec);
        drop(rec);

        // `cell` is still held by a concurrent caller before cloning the inner Arc (`strong_count(rec) == 1`, `strong_count(cell) == 2`).
        assert_eq!(weak.strong_count(), 1);
        let _ = pool.prune_unleased_entries_with_summaries(None).await;
        assert_eq!(weak.strong_count(), 1);

        // Once the concurrent caller drops `cell`, eviction succeeds.
        drop(cell);
        let _ = pool.prune_unleased_entries_with_summaries(None).await;
        assert_eq!(weak.strong_count(), 0);
    }

    #[tokio::test]
    async fn replace_prepared_live_preserves_unrelated_unleased_entries() {
        let pool = RecognizerPool::new();
        let key_old = ModelConfigKey::new(
            "models/old-live".to_string(),
            "zipformer".to_string(),
            2,
            false,
            "zh".to_string(),
            None,
            None,
        );
        let key_other = ModelConfigKey::new(
            "models/other-ttl".to_string(),
            "zipformer".to_string(),
            2,
            false,
            "zh".to_string(),
            None,
            None,
        );

        let (cell_old, _, _) = pool
            .recognizer_cell_and_provider_for_gpu_plan(&key_old, vec![None], None)
            .await;
        let rec_old = Arc::new(Recognizer::test_dummy());
        assert!(cell_old.set(Arc::clone(&rec_old)).is_ok());
        let weak_old = Arc::downgrade(&rec_old);
        drop(cell_old);

        let (cell_other, _, _) = pool
            .recognizer_cell_and_provider_for_gpu_plan(&key_other, vec![None], None)
            .await;
        let rec_other = Arc::new(Recognizer::test_dummy());
        assert!(cell_other.set(Arc::clone(&rec_other)).is_ok());
        let weak_other = Arc::downgrade(&rec_other);
        drop(cell_other);
        drop(rec_other);

        pool.replace_prepared_live_and_prune(PreparedLiveLeases {
            _recognizer: Some(rec_old),
            ..Default::default()
        })
        .await;
        assert_eq!(weak_old.strong_count(), 2);
        assert_eq!(weak_other.strong_count(), 1);

        // Replacing `rec_old` evicts ONLY `rec_old`; unrelated unleased `rec_other` stays cached.
        pool.release_prepared_live_resources().await;
        assert_eq!(weak_old.strong_count(), 0);
        assert_eq!(weak_other.strong_count(), 1);
    }

    #[test]
    fn prune_idle_recognizers_locked_retains_initialized_cell_held_by_concurrent_caller() {
        let key = ModelConfigKey::new(
            "models/locked-cell".to_string(),
            "zipformer".to_string(),
            2,
            false,
            "zh".to_string(),
            None,
            None,
        );
        let cell: RecognizerCell = Arc::new(OnceCell::new());
        assert!(cell.set(Arc::new(Recognizer::test_dummy())).is_ok());
        let mut map = HashMap::new();
        map.insert(key.clone(), Arc::clone(&cell));

        RecognizerPool::prune_idle_recognizers_locked(&mut map, None, None);
        assert!(map.contains_key(&key));

        drop(cell);
        RecognizerPool::prune_idle_recognizers_locked(&mut map, None, None);
        assert!(!map.contains_key(&key));
    }
}
