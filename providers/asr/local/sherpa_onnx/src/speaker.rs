use hound::SampleFormat;
use sherpa_onnx::{
    FastClusteringConfig, OfflineSpeakerDiarization, OfflineSpeakerDiarizationConfig,
    OfflineSpeakerSegmentationModelConfig, OfflineSpeakerSegmentationPyannoteModelConfig,
    SpeakerEmbeddingExtractor, SpeakerEmbeddingExtractorConfig,
};
use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use sona_core::runtime::model_memory::{
    EvictedModelSummary, LeaseCounter, LoadedModelGuard, ModelFamily, ModelMemoryEstimationHint,
    ModelMemoryRegistry, RegisteredModelSpec, path_size_mb,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

pub struct SafeSpeakerEmbeddingExtractor(pub(crate) SpeakerEmbeddingExtractor);
unsafe impl Send for SafeSpeakerEmbeddingExtractor {}
unsafe impl Sync for SafeSpeakerEmbeddingExtractor {}

#[derive(Clone)]
pub(crate) struct TouchOnDrop(Arc<Mutex<Instant>>);

impl Drop for TouchOnDrop {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }
}

struct GuardedExtractor {
    // Field order matters: drop `extractor` before `_memory_guard` unregisters.
    extractor: Arc<SafeSpeakerEmbeddingExtractor>,
    model_entry_id: String,
    last_used_at: Arc<Mutex<Instant>>,
    _memory_guard: LoadedModelGuard,
}

static EXTRACTOR_CACHE: LazyLock<Mutex<HashMap<PathBuf, GuardedExtractor>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SampleCacheKey {
    model_path: PathBuf,
    file_path: PathBuf,
    file_size: u64,
    modified: SystemTime,
}

static SAMPLE_EMBEDDING_CACHE: LazyLock<Mutex<HashMap<SampleCacheKey, Vec<f32>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn preload_speaker_embedding_extractor(
    embedding_model: &Path,
) -> Result<Arc<SafeSpeakerEmbeddingExtractor>, AsrPortError> {
    acquire_speaker_embedding_extractor(embedding_model).map(|(extractor, _)| extractor)
}

pub(crate) fn acquire_speaker_embedding_extractor(
    embedding_model: &Path,
) -> Result<(Arc<SafeSpeakerEmbeddingExtractor>, TouchOnDrop), AsrPortError> {
    crate::ensure_windows_runtime_dlls();
    let key = embedding_model.to_path_buf();
    let model_entry_id = format!("speaker:{}", key.display());
    let mut cache = EXTRACTOR_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(entry) = cache.get(&key) {
        *entry.last_used_at.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        ModelMemoryRegistry::global().touch_model(&model_entry_id);
        return Ok((
            Arc::clone(&entry.extractor),
            TouchOnDrop(Arc::clone(&entry.last_used_at)),
        ));
    }

    let registry = ModelMemoryRegistry::global();
    let window = registry.begin_load_window();
    let extractor = SpeakerEmbeddingExtractor::create(&SpeakerEmbeddingExtractorConfig {
        model: Some(embedding_model.to_string_lossy().into_owned()),
        num_threads: 1,
        debug: false,
        provider: Some("cpu".to_string()),
    })
    .ok_or_else(|| {
        AsrPortError::new(
            AsrPortErrorKind::Model,
            "Failed to create speaker embedding extractor",
        )
    })?;

    let safe_extractor = Arc::new(SafeSpeakerEmbeddingExtractor(extractor));
    let file_size_mb = path_size_mb(embedding_model);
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
        id: model_entry_id.clone(),
        family: ModelFamily::Speaker,
        display_name: embedding_model
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Speaker Embedding")
            .to_string(),
        model_path: embedding_model.to_string_lossy().into_owned(),
        execution_provider: "cpu".to_string(),
        uses_mmap: false,
        file_size_mb,
        ram_delta_mb: measured.ram_delta_mb,
        vram_delta_mb: measured.vram_delta_mb,
        estimated_ram_mb: measured.estimated_ram_mb,
        estimated_vram_mb: measured.estimated_vram_mb,
        attribution_confidence: measured.attribution_confidence,
        active_leases: None,
        lease_counter: Some(LeaseCounter::from_arc_refs(&safe_extractor)),
        default_leases: 0,
    });
    let last_used_at = Arc::new(Mutex::new(Instant::now()));
    cache.insert(
        key,
        GuardedExtractor {
            extractor: Arc::clone(&safe_extractor),
            model_entry_id,
            last_used_at: Arc::clone(&last_used_at),
            _memory_guard: guard,
        },
    );
    Ok((safe_extractor, TouchOnDrop(last_used_at)))
}

pub fn prune_idle_speaker_caches_with_policy(
    max_idle: Option<Duration>,
) -> Vec<EvictedModelSummary> {
    let (evicted, cache_empty) = {
        let mut cache = EXTRACTOR_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let keys_to_remove: Vec<PathBuf> = cache
            .iter()
            .filter_map(|(path, entry)| {
                if Arc::strong_count(&entry.extractor) > 1 {
                    return None;
                }
                let idle_elapsed = entry
                    .last_used_at
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .elapsed();
                if let Some(ttl) = max_idle
                    && idle_elapsed < ttl
                {
                    return None;
                }
                Some(path.clone())
            })
            .collect();
        let mut dropped = Vec::with_capacity(keys_to_remove.len());
        for key in keys_to_remove {
            if let Some(entry) = cache.remove(&key) {
                dropped.push(entry);
            }
        }
        (dropped, cache.is_empty())
    };

    if cache_empty && !evicted.is_empty() {
        let mut sample_cache = SAMPLE_EMBEDDING_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        sample_cache.clear();
    }

    let registry = ModelMemoryRegistry::global();
    let summaries: Vec<EvictedModelSummary> = evicted
        .iter()
        .map(|entry| {
            registry
                .entry_summary_for_id(&entry.model_entry_id)
                .unwrap_or(EvictedModelSummary {
                    id: entry.model_entry_id.clone(),
                    family: ModelFamily::Speaker,
                    display_name: entry.model_entry_id.clone(),
                    estimated_ram_mb: None,
                    estimated_vram_mb: None,
                })
        })
        .collect();
    drop(evicted);
    summaries
}

/// Evicts only the specific cached speaker extractor matching `target` when it has
/// zero active leases (`strong_count <= 1`), leaving unrelated idle batch extractors intact.
pub(crate) fn prune_idle_speaker_if_unleased(
    target: &std::sync::Weak<SafeSpeakerEmbeddingExtractor>,
) {
    let (evicted, cache_empty) = {
        let mut cache = EXTRACTOR_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let target_ptr = target.as_ptr();
        let keys_to_remove: Vec<PathBuf> = cache
            .iter()
            .filter(|(_, entry)| {
                std::ptr::eq(Arc::as_ptr(&entry.extractor), target_ptr)
                    && Arc::strong_count(&entry.extractor) <= 1
            })
            .map(|(path, _)| path.clone())
            .collect();
        let mut dropped = Vec::with_capacity(keys_to_remove.len());
        for key in keys_to_remove {
            if let Some(entry) = cache.remove(&key) {
                dropped.push(entry);
            }
        }
        (dropped, cache.is_empty())
    };
    if cache_empty && !evicted.is_empty() {
        let mut sample_cache = SAMPLE_EMBEDDING_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        sample_cache.clear();
    }
    drop(evicted);
}

pub fn clear_speaker_caches() {
    let evicted: Vec<GuardedExtractor> = {
        let mut cache = EXTRACTOR_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        cache.drain().map(|(_, v)| v).collect()
    };
    let mut cache = SAMPLE_EMBEDDING_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    cache.clear();
    drop(evicted);
}
const SAMPLE_RATE: i32 = 16_000;

unsafe extern "C" {
    fn SherpaOnnxSpeakerEmbeddingManagerGetEmbedding(
        p: *const sherpa_onnx_sys::SpeakerEmbeddingManager,
        name: *const std::os::raw::c_char,
    ) -> *const std::os::raw::c_float;
    fn SherpaOnnxSpeakerEmbeddingManagerDestroyEmbedding(v: *const std::os::raw::c_float);
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeakerDiarizationSegment {
    pub start: f32,
    pub end: f32,
    pub speaker: i32,
    pub confidence: f32,
}

pub struct SafeSpeakerEmbeddingManager {
    ptr: *const sherpa_onnx_sys::SpeakerEmbeddingManager,
    dim: i32,
    lock: Mutex<()>,
}

unsafe impl Send for SafeSpeakerEmbeddingManager {}
unsafe impl Sync for SafeSpeakerEmbeddingManager {}

impl Drop for SafeSpeakerEmbeddingManager {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            unsafe {
                sherpa_onnx_sys::SherpaOnnxDestroySpeakerEmbeddingManager(self.ptr);
            }
        }
    }
}

impl SafeSpeakerEmbeddingManager {
    pub fn create(dim: i32) -> Option<Self> {
        crate::ensure_windows_runtime_dlls();
        if dim <= 0 {
            return None;
        }
        let ptr = unsafe { sherpa_onnx_sys::SherpaOnnxCreateSpeakerEmbeddingManager(dim) };
        if ptr.is_null() {
            None
        } else {
            Some(Self {
                ptr,
                dim,
                lock: Mutex::new(()),
            })
        }
    }

    pub fn dim(&self) -> i32 {
        self.dim
    }

    pub fn add(&self, name: &str, embedding: &[f32]) -> bool {
        if embedding.len() != self.dim as usize {
            return false;
        }

        let c_name = match std::ffi::CString::new(name) {
            Ok(v) => v,
            Err(_) => return false,
        };

        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            sherpa_onnx_sys::SherpaOnnxSpeakerEmbeddingManagerAdd(
                self.ptr,
                c_name.as_ptr(),
                embedding.as_ptr(),
            ) == 1
        }
    }

    pub fn add_list(&self, name: &str, embeddings: &[Vec<f32>]) -> bool {
        if embeddings.is_empty() || embeddings.iter().any(|v| v.len() != self.dim as usize) {
            return false;
        }

        let c_name = match std::ffi::CString::new(name) {
            Ok(v) => v,
            Err(_) => return false,
        };

        let mut ptrs: Vec<*const f32> = embeddings.iter().map(|v| v.as_ptr()).collect();
        ptrs.push(std::ptr::null());

        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            sherpa_onnx_sys::SherpaOnnxSpeakerEmbeddingManagerAddList(
                self.ptr,
                c_name.as_ptr(),
                ptrs.as_ptr(),
            ) == 1
        }
    }

    pub fn get_best_matches(
        &self,
        embedding: &[f32],
        threshold: f32,
        n: i32,
    ) -> Vec<SpeakerEmbeddingMatch> {
        if embedding.len() != self.dim as usize {
            return Vec::new();
        }

        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let r = sherpa_onnx_sys::SherpaOnnxSpeakerEmbeddingManagerGetBestMatches(
                self.ptr,
                embedding.as_ptr(),
                threshold,
                n,
            );
            if r.is_null() {
                return Vec::new();
            }

            let result = &*r;
            if result.count <= 0 || result.matches.is_null() {
                sherpa_onnx_sys::SherpaOnnxSpeakerEmbeddingManagerFreeBestMatches(r);
                return Vec::new();
            }
            let matches = std::slice::from_raw_parts(result.matches, result.count as usize)
                .iter()
                .map(|m| SpeakerEmbeddingMatch {
                    score: m.score,
                    name: if m.name.is_null() {
                        String::new()
                    } else {
                        std::ffi::CStr::from_ptr(m.name)
                            .to_string_lossy()
                            .into_owned()
                    },
                })
                .collect::<Vec<_>>();
            sherpa_onnx_sys::SherpaOnnxSpeakerEmbeddingManagerFreeBestMatches(r);
            matches
        }
    }

    pub fn get_embedding(&self, name: &str) -> Option<Vec<f32>> {
        let c_name = match std::ffi::CString::new(name) {
            Ok(v) => v,
            Err(_) => return None,
        };

        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let ptr = SherpaOnnxSpeakerEmbeddingManagerGetEmbedding(self.ptr, c_name.as_ptr());
            if ptr.is_null() {
                return None;
            }
            let slice = std::slice::from_raw_parts(ptr, self.dim as usize);
            let vec = slice.to_vec();
            SherpaOnnxSpeakerEmbeddingManagerDestroyEmbedding(ptr);
            Some(vec)
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpeakerEmbeddingMatch {
    pub name: String,
    pub score: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeakerModelThresholds {
    /// Dynamic clustering merge threshold for new/unknown speakers
    pub dynamic_merge_threshold: f32,
    /// Temporal continuity bonus threshold when recent speaker matches
    pub continuity_threshold: f32,
    /// Maximum gap (seconds) to consider consecutive speech from same speaker
    pub max_continuity_gap_seconds: f64,
    /// Minimum similarity score to auto-identify as an enrolled profile
    pub auto_identify_threshold: f32,
    /// Minimum similarity score to display enrolled profile as candidate
    pub candidate_display_threshold: f32,
    /// Post-cluster oversegmentation repair threshold (merging redundant clusters)
    pub repair_merge_threshold: f32,
    /// Minimum turn audio duration (seconds) required to run neural embedding extraction
    pub min_turn_duration_seconds: f32,
}

impl Default for SpeakerModelThresholds {
    fn default() -> Self {
        Self::general()
    }
}

impl SpeakerModelThresholds {
    pub fn campplus() -> Self {
        Self {
            dynamic_merge_threshold: 0.48,
            continuity_threshold: 0.40,
            max_continuity_gap_seconds: 3.0,
            auto_identify_threshold: 0.58,
            candidate_display_threshold: 0.46,
            repair_merge_threshold: 0.52,
            min_turn_duration_seconds: 0.5,
        }
    }

    pub fn eres2net() -> Self {
        Self {
            dynamic_merge_threshold: 0.54,
            continuity_threshold: 0.46,
            max_continuity_gap_seconds: 3.0,
            auto_identify_threshold: 0.64,
            candidate_display_threshold: 0.50,
            repair_merge_threshold: 0.58,
            min_turn_duration_seconds: 0.5,
        }
    }

    pub fn eres2net_large() -> Self {
        Self {
            dynamic_merge_threshold: 0.58,
            continuity_threshold: 0.50,
            max_continuity_gap_seconds: 3.0,
            auto_identify_threshold: 0.68,
            candidate_display_threshold: 0.55,
            repair_merge_threshold: 0.62,
            min_turn_duration_seconds: 0.5,
        }
    }

    pub fn general() -> Self {
        Self {
            dynamic_merge_threshold: 0.50,
            continuity_threshold: 0.42,
            max_continuity_gap_seconds: 3.0,
            auto_identify_threshold: 0.60,
            candidate_display_threshold: 0.48,
            repair_merge_threshold: 0.54,
            min_turn_duration_seconds: 0.5,
        }
    }

    pub fn from_model_path(path: &Path) -> Self {
        let path_str = path.to_string_lossy().to_lowercase();
        if path_str.contains("eres2net_large") {
            Self::eres2net_large()
        } else if path_str.contains("eres2net") {
            Self::eres2net()
        } else if path_str.contains("campplus") || path_str.contains("cam++") {
            Self::campplus()
        } else {
            Self::general()
        }
    }

    pub fn with_sensitivity(mut self, sensitivity: Option<&str>) -> Self {
        match sensitivity
            .unwrap_or("balanced")
            .trim()
            .to_lowercase()
            .as_str()
        {
            "permissive" | "loose" => {
                self.dynamic_merge_threshold = (self.dynamic_merge_threshold - 0.05).max(0.35);
                self.continuity_threshold = (self.continuity_threshold - 0.05).max(0.30);
                self.repair_merge_threshold = (self.repair_merge_threshold - 0.05).max(0.40);
                self.auto_identify_threshold = (self.auto_identify_threshold - 0.05).max(0.45);
                self.candidate_display_threshold =
                    (self.candidate_display_threshold - 0.05).max(0.35);
            }
            "strict" | "tight" => {
                self.dynamic_merge_threshold = (self.dynamic_merge_threshold + 0.05).min(0.90);
                self.continuity_threshold = (self.continuity_threshold + 0.05).min(0.85);
                self.repair_merge_threshold = (self.repair_merge_threshold + 0.05).min(0.90);
                self.auto_identify_threshold = (self.auto_identify_threshold + 0.05).min(0.90);
                self.candidate_display_threshold =
                    (self.candidate_display_threshold + 0.05).min(0.85);
            }
            _ => {}
        }
        self
    }

    /// Derives thresholds tailored for offline batch diarization.
    /// In batch diarization, cluster centroids are averaged over purified speech spans,
    /// so cosine similarity of the same speaker is typically slightly higher than single streaming turns.
    pub fn for_batch_diarization(model_path: &Path, sensitivity: Option<&str>) -> Self {
        let mut t = Self::from_model_path(model_path).with_sensitivity(sensitivity);
        t.repair_merge_threshold = (t.repair_merge_threshold + 0.10).clamp(0.55, 0.85);
        t
    }
}

pub struct SpeakerEmbeddingIndex {
    pub(crate) model_path: PathBuf,
    // Field order matters: refresh `last_used_at` before releasing the `extractor` Arc.
    _touch_on_drop: Option<TouchOnDrop>,
    extractor: Option<Arc<SafeSpeakerEmbeddingExtractor>>,
    manager: SafeSpeakerEmbeddingManager,
}

impl SpeakerEmbeddingIndex {
    pub fn new(embedding_model: &Path) -> Result<Self, AsrPortError> {
        let (extractor, touch) = acquire_speaker_embedding_extractor(embedding_model)?;
        let manager = SafeSpeakerEmbeddingManager::create(extractor.0.dim()).ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                "Failed to create speaker embedding manager",
            )
        })?;

        Ok(Self {
            model_path: embedding_model.to_path_buf(),
            extractor: Some(extractor),
            _touch_on_drop: Some(touch),
            manager,
        })
    }

    pub fn get_embedding(&self, name: &str) -> Option<Vec<f32>> {
        self.manager.get_embedding(name)
    }

    pub fn dim(&self) -> i32 {
        self.manager.dim()
    }

    pub fn add_profile_embeddings(
        &self,
        profile_id: &str,
        profile_name: &str,
        embeddings: &[Vec<f32>],
    ) -> Result<(), AsrPortError> {
        if self.manager.add_list(profile_id, embeddings) {
            Ok(())
        } else {
            Err(AsrPortError::runtime(format!(
                "Failed to index speaker profile {profile_name}"
            )))
        }
    }

    pub fn compute_embedding_for_wav_file(
        &self,
        file_path: &str,
    ) -> Result<Option<Vec<f32>>, AsrPortError> {
        let path = Path::new(file_path);
        let metadata = std::fs::metadata(path).ok();
        let cache_key = metadata.as_ref().and_then(|meta| {
            let file_size = meta.len();
            let modified = meta.modified().ok()?;
            Some(SampleCacheKey {
                model_path: self.model_path.clone(),
                file_path: path.to_path_buf(),
                file_size,
                modified,
            })
        });

        if let Some(key) = &cache_key {
            let cache = SAMPLE_EMBEDDING_CACHE
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(emb) = cache.get(key) {
                return Ok(Some(emb.clone()));
            }
        }

        let samples = load_profile_sample_wav(file_path)?;
        let emb = self.compute_embedding_for_samples(&samples)?;

        if let (Some(key), Some(emb_vec)) = (cache_key, emb.as_ref()) {
            let mut cache = SAMPLE_EMBEDDING_CACHE
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            cache.insert(key, emb_vec.clone());
        }

        Ok(emb)
    }

    pub fn compute_embedding_for_span(
        &self,
        samples: &[f32],
        start: f32,
        end: f32,
    ) -> Result<Option<Vec<f32>>, AsrPortError> {
        let start_index = ((start.max(0.0)) * SAMPLE_RATE as f32).floor() as usize;
        let end_index = ((end.max(start)) * SAMPLE_RATE as f32).ceil() as usize;
        if start_index >= samples.len() || end_index <= start_index {
            return Ok(None);
        }

        let bounded_end = end_index.min(samples.len());
        self.compute_embedding_for_samples(&samples[start_index..bounded_end])
    }

    pub fn best_matches(
        &self,
        embedding: &[f32],
        threshold: f32,
        max_matches: i32,
    ) -> Vec<SpeakerEmbeddingMatch> {
        self.manager
            .get_best_matches(embedding, threshold, max_matches)
            .into_iter()
            .map(|best_match| SpeakerEmbeddingMatch {
                name: best_match.name,
                score: best_match.score,
            })
            .collect()
    }

    pub fn compute_embedding_for_samples(
        &self,
        samples: &[f32],
    ) -> Result<Option<Vec<f32>>, AsrPortError> {
        if samples.is_empty() {
            return Ok(None);
        }

        let extractor = self
            .extractor
            .as_ref()
            .ok_or_else(|| AsrPortError::runtime("Speaker embedding extractor not initialized"))?;
        let stream = extractor
            .0
            .create_stream()
            .ok_or_else(|| AsrPortError::runtime("Failed to create speaker embedding stream"))?;
        stream.accept_waveform(SAMPLE_RATE, samples);
        stream.input_finished();

        if !extractor.0.is_ready(&stream) {
            return Ok(None);
        }

        Ok(extractor.0.compute(&stream))
    }
}

pub fn run_speaker_diarization(
    samples: &[f32],
    segmentation_model: &Path,
    embedding_model: &Path,
) -> Result<Vec<SpeakerDiarizationSegment>, AsrPortError> {
    crate::ensure_windows_runtime_dlls();
    let diarization_config = OfflineSpeakerDiarizationConfig {
        segmentation: OfflineSpeakerSegmentationModelConfig {
            pyannote: OfflineSpeakerSegmentationPyannoteModelConfig {
                model: Some(segmentation_model.to_string_lossy().into_owned()),
                window_shift_ratio: 0.1,
            },
            num_threads: 1,
            debug: false,
            provider: Some("cpu".to_string()),
        },
        embedding: SpeakerEmbeddingExtractorConfig {
            model: Some(embedding_model.to_string_lossy().into_owned()),
            num_threads: 1,
            debug: false,
            provider: Some("cpu".to_string()),
        },
        clustering: FastClusteringConfig {
            num_clusters: -1,
            threshold: 0.5,
            compute_confidence: true,
        },
        ..Default::default()
    };

    let diarizer = OfflineSpeakerDiarization::create(&diarization_config).ok_or_else(|| {
        AsrPortError::new(
            AsrPortErrorKind::Model,
            "Failed to create offline speaker diarizer",
        )
    })?;
    let result = diarizer
        .process(samples)
        .ok_or_else(|| AsrPortError::runtime("Speaker diarization returned no result"))?;

    Ok(result
        .sort_by_start_time()
        .into_iter()
        .map(|segment| SpeakerDiarizationSegment {
            start: segment.start,
            end: segment.end,
            speaker: segment.speaker,
            confidence: segment.confidence,
        })
        .collect())
}

fn load_profile_sample_wav(file_path: &str) -> Result<Vec<f32>, AsrPortError> {
    let mut reader = hound::WavReader::open(file_path).map_err(|error| {
        AsrPortError::new(
            AsrPortErrorKind::FileSystem,
            format!("Failed to open speaker sample {file_path}: {error}"),
        )
    })?;
    let spec = reader.spec();
    if spec.channels != 1 {
        return Err(AsrPortError::invalid_request(format!(
            "Speaker sample must be mono wav: {file_path}"
        )));
    }
    if spec.sample_rate != SAMPLE_RATE as u32 {
        return Err(AsrPortError::invalid_request(format!(
            "Speaker sample must be 16k wav but got {} Hz: {file_path}",
            spec.sample_rate
        )));
    }

    match spec.sample_format {
        SampleFormat::Int => {
            if spec.bits_per_sample != 16 {
                return Err(AsrPortError::invalid_request(format!(
                    "Speaker sample must be 16-bit PCM wav: {file_path}"
                )));
            }
            reader
                .samples::<i16>()
                .map(|sample| {
                    sample
                        .map(|value| value as f32 / i16::MAX as f32)
                        .map_err(|error| {
                            AsrPortError::new(
                                AsrPortErrorKind::FileSystem,
                                format!("Failed to read speaker sample {file_path}: {error}"),
                            )
                        })
                })
                .collect()
        }
        SampleFormat::Float => reader
            .samples::<f32>()
            .map(|sample| {
                sample.map_err(|error| {
                    AsrPortError::new(
                        AsrPortErrorKind::FileSystem,
                        format!("Failed to read speaker sample {file_path}: {error}"),
                    )
                })
            })
            .collect(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaker_caches_can_be_cleared() {
        clear_speaker_caches();
        assert_eq!(EXTRACTOR_CACHE.lock().unwrap().len(), 0);
        assert_eq!(SAMPLE_EMBEDDING_CACHE.lock().unwrap().len(), 0);
    }

    #[test]
    fn speaker_embedding_export_returns_vector_and_none_for_missing() {
        let manager = SafeSpeakerEmbeddingManager::create(4).expect("create manager");
        let test_vec = vec![0.5, 0.5, 0.5, 0.5];
        assert!(manager.add_list("spk1", std::slice::from_ref(&test_vec)));

        let index = SpeakerEmbeddingIndex {
            model_path: PathBuf::new(),
            extractor: None,
            _touch_on_drop: None,
            manager,
        };
        assert_eq!(index.dim(), 4);

        let retrieved = index.get_embedding("spk1").expect("embedding should exist");
        assert_eq!(retrieved.len(), 4);

        let dot: f32 = retrieved.iter().zip(&test_vec).map(|(a, b)| a * b).sum();
        let norm_a: f32 = retrieved.iter().map(|a| a * a).sum::<f32>().sqrt();
        let norm_b: f32 = test_vec.iter().map(|b| b * b).sum::<f32>().sqrt();
        let sim = dot / (norm_a * norm_b);
        assert!(
            (sim - 1.0).abs() < 1e-4,
            "similarity should be close to 1.0, got {sim}"
        );

        assert!(index.get_embedding("non_existent").is_none());
    }

    #[test]
    fn speaker_embedding_manager_rejects_non_positive_dim() {
        assert!(SafeSpeakerEmbeddingManager::create(0).is_none());
        assert!(SafeSpeakerEmbeddingManager::create(-1).is_none());
        assert!(SafeSpeakerEmbeddingManager::create(-512).is_none());
    }
}
