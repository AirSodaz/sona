use crate::runners::VadModelRunner;
use crate::runners::firered::FireRedVadRunner;
use crate::runners::fsmn::FsmnVadRunner;
use crate::runners::silero::SileroVadRunner;
use crate::shared::{
    SUPPORTED_SAMPLE_RATE, reject_unsupported_rate, resolve_model_onnx_path,
    resolve_model_onnx_path_for_kind,
};
use crate::state_machine::UniversalVadStateMachine;
use crate::streaming::NativeStreamingVad;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use sona_core::ports::vad::{
    SpeechSpan, StreamingVadPort, VadDetectionOptions, VadEngineKind, VadEnginePort,
    VadSessionLease,
};
use sona_core::runtime::model_memory::{
    EvictedModelSummary, LeaseCounter, LoadedModelGuard, ModelFamily, ModelMemoryEstimationHint,
    ModelMemoryRegistry, RegisteredModelSpec, path_size_mb,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub(crate) struct TouchOnDrop(Arc<Mutex<Instant>>);

impl Drop for TouchOnDrop {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }
}

struct NativeVadSessionLease {
    // Field order matters: refresh `last_used_at` before releasing the `session` Arc.
    _touch: TouchOnDrop,
    _session: Arc<Mutex<Session>>,
}

fn acquire_session_lease_for_kind(
    model_path: &Path,
    kind: VadEngineKind,
) -> Result<VadSessionLease, AsrPortError> {
    let onnx_path = resolve_model_onnx_path_for_kind(model_path, kind)?;
    let (session, touch) = get_or_create_session_for_kind_with_touch(&onnx_path, kind)?;
    Ok(Box::new(NativeVadSessionLease {
        _touch: touch,
        _session: session,
    }))
}

struct GuardedVadSession {
    engine_kind: VadEngineKind,
    model_entry_id: String,
    last_used_at: Arc<Mutex<Instant>>,
    // Field order matters: drop `session` before `_memory_guard` unregisters.
    session: Arc<Mutex<Session>>,
    _memory_guard: LoadedModelGuard,
}

static SESSION_CACHE: LazyLock<Mutex<HashMap<PathBuf, GuardedVadSession>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static ORT_DYLIB_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Ensures the global ONNX Runtime library and environment are initialized without retaining a
/// static `Arc<Environment>`, allowing `ort`'s exit hook to call `ReleaseEnv` cleanly.
fn ensure_ort_initialized() -> Result<(), AsrPortError> {
    if ort::environment::Environment::current().is_ok() {
        return Ok(());
    }
    let dylib_path =
        ORT_DYLIB_PATH.get_or_init(sona_core::runtime::paths::resolve_bundled_onnxruntime_dylib);
    if let Some(dylib_path) = dylib_path {
        let _ = ort::init_from(dylib_path)
            .map_err(|e| AsrPortError::new(AsrPortErrorKind::Model, e.to_string()))?
            .commit();
    } else {
        let _ = ort::init().commit();
    }
    ort::environment::Environment::current()
        .map(|_| ())
        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Model, e.to_string()))
}

fn should_retain_cached_vad(
    strong_count: usize,
    idle_elapsed: Duration,
    max_idle: Option<Duration>,
) -> bool {
    if strong_count > 1 {
        return true;
    }
    if let Some(ttl) = max_idle
        && idle_elapsed < ttl
    {
        return true;
    }
    false
}

/// Prunes unleased idle VAD sessions according to `max_idle`.
///
/// Drops evicted native ONNX sessions outside the cache mutex and returns their memory summaries.
pub fn prune_idle_sessions_with_policy(max_idle: Option<Duration>) -> Vec<EvictedModelSummary> {
    let evicted = {
        let mut cache = SESSION_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let mut dropped = Vec::new();
        let keys_to_remove: Vec<PathBuf> = cache
            .iter()
            .filter_map(|(path, entry)| {
                let idle_elapsed = entry
                    .last_used_at
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .elapsed();
                let retain = should_retain_cached_vad(
                    Arc::strong_count(&entry.session),
                    idle_elapsed,
                    max_idle,
                );
                (!retain).then(|| path.clone())
            })
            .collect();
        for key in keys_to_remove {
            if let Some(entry) = cache.remove(&key) {
                dropped.push(entry);
            }
        }
        dropped
    };

    let registry = ModelMemoryRegistry::global();
    let summaries: Vec<EvictedModelSummary> = evicted
        .iter()
        .map(|entry| {
            registry
                .entry_summary_for_id(&entry.model_entry_id)
                .unwrap_or(EvictedModelSummary {
                    id: entry.model_entry_id.clone(),
                    family: ModelFamily::Vad,
                    display_name: entry.model_entry_id.clone(),
                    estimated_ram_mb: None,
                    estimated_vram_mb: None,
                })
        })
        .collect();
    drop(evicted);
    summaries
}

/// Prunes idle VAD sessions from the global cache.
///
/// Retains any session currently held by an active runner or stream (`Arc::strong_count > 1`)
/// or matching the designated active model path.
pub fn prune_idle_sessions(active_path: Option<&Path>) {
    let evicted = {
        let mut cache = SESSION_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let active_canonical = active_path
            .map(|p| resolve_model_onnx_path(p).unwrap_or_else(|_| p.to_path_buf()))
            .map(|p| p.canonicalize().unwrap_or_else(|_| p.to_path_buf()));
        let mut dropped = Vec::new();
        let keys_to_remove: Vec<PathBuf> = cache
            .iter()
            .filter_map(|(path, entry)| {
                if let Some(ref active) = active_canonical
                    && path == active
                {
                    return None;
                }
                (Arc::strong_count(&entry.session) <= 1).then(|| path.clone())
            })
            .collect();
        for key in keys_to_remove {
            if let Some(entry) = cache.remove(&key) {
                dropped.push(entry);
            }
        }
        dropped
    };
    drop(evicted);
}

fn prune_idle_sessions_for_kind(kind: VadEngineKind, active_path: Option<&Path>) {
    let evicted = {
        let mut cache = SESSION_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let active_canonical = active_path
            .map(|p| resolve_model_onnx_path_for_kind(p, kind).unwrap_or_else(|_| p.to_path_buf()))
            .map(|p| p.canonicalize().unwrap_or_else(|_| p.to_path_buf()));
        let keys_to_remove: Vec<PathBuf> = cache
            .iter()
            .filter_map(|(path, entry)| {
                if entry.engine_kind != kind {
                    return None;
                }
                if let Some(ref active) = active_canonical
                    && path == active
                {
                    return None;
                }
                (Arc::strong_count(&entry.session) <= 1).then(|| path.clone())
            })
            .collect();
        let mut dropped = Vec::with_capacity(keys_to_remove.len());
        for key in keys_to_remove {
            if let Some(entry) = cache.remove(&key) {
                dropped.push(entry);
            }
        }
        dropped
    };
    drop(evicted);
}

fn prune_idle_session_for_kind_path(kind: VadEngineKind, path: &Path) {
    let canonical =
        resolve_model_onnx_path_for_kind(path, kind).unwrap_or_else(|_| path.to_path_buf());
    let canonical = canonical.canonicalize().unwrap_or(canonical);
    let evicted = {
        let mut cache = SESSION_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let should_remove = cache.get(&canonical).is_some_and(|entry| {
            entry.engine_kind == kind && Arc::strong_count(&entry.session) <= 1
        });
        if should_remove {
            cache.remove(&canonical)
        } else {
            None
        }
    };
    drop(evicted);
}

/// Clears all cached ONNX sessions unconditionally.
pub fn clear_session_cache() {
    let evicted: Vec<GuardedVadSession> = {
        let mut cache = SESSION_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        cache.drain().map(|(_, entry)| entry).collect()
    };
    drop(evicted);
}

/// Clears cached ONNX sessions whose path matches `predicate`.
pub fn clear_session_cache_matching<F: Fn(&Path) -> bool>(predicate: F) {
    let evicted: Vec<GuardedVadSession> = {
        let mut cache = SESSION_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let keys: Vec<PathBuf> = cache
            .keys()
            .filter(|path| predicate(path))
            .cloned()
            .collect();
        keys.into_iter().filter_map(|k| cache.remove(&k)).collect()
    };
    drop(evicted);
}

fn clear_session_cache_for_kind(kind: VadEngineKind) {
    let evicted: Vec<GuardedVadSession> = {
        let mut cache = SESSION_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let keys: Vec<PathBuf> = cache
            .iter()
            .filter(|(_, entry)| entry.engine_kind == kind)
            .map(|(path, _)| path.clone())
            .collect();
        keys.into_iter().filter_map(|k| cache.remove(&k)).collect()
    };
    drop(evicted);
}

/// Returns the current number of cached sessions.
pub fn cached_session_count() -> usize {
    SESSION_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .len()
}

/// Returns the current number of cached sessions matching a predicate.
pub fn cached_session_count_matching<F: Fn(&Path) -> bool>(predicate: F) -> usize {
    SESSION_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .keys()
        .filter(|p| predicate(p))
        .count()
}

fn cached_session_count_for_kind(kind: VadEngineKind) -> usize {
    SESSION_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .filter(|entry| entry.engine_kind == kind)
        .count()
}

pub(crate) fn infer_engine_kind_for_path(path: &Path) -> VadEngineKind {
    if is_firered_vad_model_path(path) {
        VadEngineKind::FireRedVadOnnx
    } else if is_fsmn_vad_model_path(path) {
        VadEngineKind::FsmnVadOnnx
    } else {
        VadEngineKind::SileroOnnx
    }
}

pub(crate) fn get_or_create_session(path: &Path) -> Result<Arc<Mutex<Session>>, AsrPortError> {
    get_or_create_session_for_kind(path, infer_engine_kind_for_path(path))
}

pub(crate) fn get_or_create_session_for_kind(
    path: &Path,
    engine_kind: VadEngineKind,
) -> Result<Arc<Mutex<Session>>, AsrPortError> {
    get_or_create_session_for_kind_with_touch(path, engine_kind).map(|(session, _)| session)
}

fn get_or_create_session_for_kind_with_touch(
    path: &Path,
    engine_kind: VadEngineKind,
) -> Result<(Arc<Mutex<Session>>, TouchOnDrop), AsrPortError> {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let model_id = format!("vad:{}", canonical.display());
    {
        let cache = SESSION_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = cache.get(&canonical) {
            if entry.engine_kind != engine_kind {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!(
                        "VAD session cache kind mismatch for {}: cached {:?}, requested {:?}",
                        canonical.display(),
                        entry.engine_kind,
                        engine_kind
                    ),
                ));
            }
            *entry.last_used_at.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
            ModelMemoryRegistry::global().touch_model(&model_id);
            return Ok((
                entry.session.clone(),
                TouchOnDrop(Arc::clone(&entry.last_used_at)),
            ));
        }
    }

    ensure_ort_initialized()?;
    let registry = ModelMemoryRegistry::global();
    let window = registry.begin_load_window();
    let session = Session::builder()
        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Model, e.to_string()))?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Model, e.to_string()))?
        .with_intra_threads(1)
        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Model, e.to_string()))?
        .with_inter_threads(1)
        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Model, e.to_string()))?
        .commit_from_file(&canonical)
        .map_err(|e| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!("Failed to load VAD model from {}: {e}", path.display()),
            )
        })?;

    let session_arc = Arc::new(Mutex::new(session));
    let mut cache = SESSION_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = cache.get(&canonical) {
        let _ = registry.finish_load_window(
            window,
            &ModelMemoryEstimationHint {
                execution_provider: "cpu".to_string(),
                uses_mmap: false,
                file_size_mb: None,
                kv_cache_estimate_mb: None,
                gpu_offload_ratio: Some(0.0),
            },
        );
        if existing.engine_kind != engine_kind {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "VAD session cache kind mismatch for {}: cached {:?}, requested {:?}",
                    canonical.display(),
                    existing.engine_kind,
                    engine_kind
                ),
            ));
        }
        *existing
            .last_used_at
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Instant::now();
        registry.touch_model(&model_id);
        return Ok((
            existing.session.clone(),
            TouchOnDrop(Arc::clone(&existing.last_used_at)),
        ));
    }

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
        family: ModelFamily::Vad,
        display_name: canonical
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("VAD")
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
        lease_counter: Some(LeaseCounter::from_arc_refs(&session_arc)),
        default_leases: 0,
    });
    let last_used_at = Arc::new(Mutex::new(Instant::now()));
    cache.insert(
        canonical,
        GuardedVadSession {
            engine_kind,
            model_entry_id: model_id,
            last_used_at: Arc::clone(&last_used_at),
            session: session_arc.clone(),
            _memory_guard: guard,
        },
    );
    Ok((session_arc, TouchOnDrop(last_used_at)))
}

/// Silero VAD engine running on native ONNX Runtime.
///
/// Supports Silero V4, V5, and V6 models with automatic state node and dimension detection.
/// Acts as the default fallback for custom ONNX models.
#[derive(Debug, Clone, Copy, Default)]
pub struct SileroOnnxEngine;

impl VadEnginePort for SileroOnnxEngine {
    fn engine_kind(&self) -> VadEngineKind {
        VadEngineKind::SileroOnnx
    }

    fn can_handle(&self, model_path: &Path) -> bool {
        if model_path.is_file()
            && model_path
                .extension()
                .is_none_or(|e| !e.eq_ignore_ascii_case("onnx"))
        {
            return false;
        }
        !is_firered_vad_model_path(model_path) && !is_fsmn_vad_model_path(model_path)
    }

    fn detect(
        &self,
        samples: &[f32],
        sample_rate: u32,
        options: &VadDetectionOptions,
    ) -> Result<Vec<SpeechSpan>, AsrPortError> {
        reject_unsupported_rate("SileroOnnxEngine", sample_rate)?;
        reject_unsupported_rate("SileroOnnxEngine", options.sample_rate)?;
        let onnx_path =
            resolve_model_onnx_path_for_kind(&options.model_path, VadEngineKind::SileroOnnx)?;
        let (session, touch) =
            get_or_create_session_for_kind_with_touch(&onnx_path, VadEngineKind::SileroOnnx)?;
        let mut runner = SileroVadRunner::from_session(session)?;
        // Declare after `runner` so `touch` refreshes `last_used_at` before `session` drops.
        let _touch = touch;

        let probs = runner.predict_probs_batch(samples)?;
        let mut batch_options = options.clone();
        batch_options.speech_pad_seconds = 0.0;
        let mut state_machine = UniversalVadStateMachine::new(&batch_options, sample_rate);
        let mut spans = state_machine.batch_detect(&probs, runner.window_size());
        for span in &mut spans {
            span.start_sample = span.start_sample.min(samples.len());
            span.end_sample = span.end_sample.min(samples.len());
        }
        spans.retain(|s| s.start_sample < s.end_sample);
        Ok(spans)
    }

    fn create_stream_detector(
        &self,
        options: &VadDetectionOptions,
    ) -> Result<Box<dyn StreamingVadPort>, AsrPortError> {
        reject_unsupported_rate("SileroOnnxEngine", options.sample_rate)?;
        let onnx_path =
            resolve_model_onnx_path_for_kind(&options.model_path, VadEngineKind::SileroOnnx)?;
        let (session, touch) =
            get_or_create_session_for_kind_with_touch(&onnx_path, VadEngineKind::SileroOnnx)?;
        let runner = SileroVadRunner::from_session(session)?;
        Ok(Box::new(
            NativeStreamingVad::new(Box::new(runner), options, SUPPORTED_SAMPLE_RATE)
                .with_touch_on_drop(touch),
        ))
    }

    fn acquire_session_lease(&self, model_path: &Path) -> Result<VadSessionLease, AsrPortError> {
        acquire_session_lease_for_kind(model_path, VadEngineKind::SileroOnnx)
    }

    fn prune_idle(&self, active_path: Option<&Path>) {
        prune_idle_sessions_for_kind(VadEngineKind::SileroOnnx, active_path);
    }

    fn prune_idle_path(&self, path: &Path) {
        prune_idle_session_for_kind_path(VadEngineKind::SileroOnnx, path);
    }

    fn clear_cache(&self) {
        clear_session_cache_for_kind(VadEngineKind::SileroOnnx);
    }

    fn cached_count(&self) -> usize {
        cached_session_count_for_kind(VadEngineKind::SileroOnnx)
    }
}

/// Alibaba FunASR FSMN-VAD engine running on native ONNX Runtime.
///
/// Uses an embedded 80-dim log-mel filterbank frontend and context cache for streaming
/// and single-call vectorized evaluation for batch processing.
#[derive(Debug, Clone, Copy, Default)]
pub struct FsmnVadOnnxEngine;

impl VadEnginePort for FsmnVadOnnxEngine {
    fn engine_kind(&self) -> VadEngineKind {
        VadEngineKind::FsmnVadOnnx
    }

    fn can_handle(&self, model_path: &Path) -> bool {
        is_fsmn_vad_model_path(model_path)
    }

    fn detect(
        &self,
        samples: &[f32],
        sample_rate: u32,
        options: &VadDetectionOptions,
    ) -> Result<Vec<SpeechSpan>, AsrPortError> {
        reject_unsupported_rate("FsmnVadOnnxEngine", sample_rate)?;
        reject_unsupported_rate("FsmnVadOnnxEngine", options.sample_rate)?;
        let onnx_path =
            resolve_model_onnx_path_for_kind(&options.model_path, VadEngineKind::FsmnVadOnnx)?;
        let (session, touch) =
            get_or_create_session_for_kind_with_touch(&onnx_path, VadEngineKind::FsmnVadOnnx)?;
        let mut runner = FsmnVadRunner::from_session(session, Some(&onnx_path))?;
        // Declare after `runner` so `touch` refreshes `last_used_at` before `session` drops.
        let _touch = touch;

        let probs = runner.predict_probs_batch(samples)?;
        let mut batch_options = options.clone();
        batch_options.speech_pad_seconds = 0.0;
        let mut state_machine = UniversalVadStateMachine::new(&batch_options, sample_rate);
        let mut spans = state_machine.batch_detect(&probs, runner.window_size());
        for span in &mut spans {
            span.start_sample = span.start_sample.min(samples.len());
            span.end_sample = span.end_sample.min(samples.len());
        }
        spans.retain(|s| s.start_sample < s.end_sample);
        Ok(spans)
    }

    fn create_stream_detector(
        &self,
        options: &VadDetectionOptions,
    ) -> Result<Box<dyn StreamingVadPort>, AsrPortError> {
        reject_unsupported_rate("FsmnVadOnnxEngine", options.sample_rate)?;
        let onnx_path =
            resolve_model_onnx_path_for_kind(&options.model_path, VadEngineKind::FsmnVadOnnx)?;
        let (session, touch) =
            get_or_create_session_for_kind_with_touch(&onnx_path, VadEngineKind::FsmnVadOnnx)?;
        let runner = FsmnVadRunner::from_session(session, Some(&onnx_path))?;
        Ok(Box::new(
            NativeStreamingVad::new(Box::new(runner), options, SUPPORTED_SAMPLE_RATE)
                .with_touch_on_drop(touch),
        ))
    }

    fn acquire_session_lease(&self, model_path: &Path) -> Result<VadSessionLease, AsrPortError> {
        acquire_session_lease_for_kind(model_path, VadEngineKind::FsmnVadOnnx)
    }

    fn prune_idle(&self, active_path: Option<&Path>) {
        prune_idle_sessions_for_kind(VadEngineKind::FsmnVadOnnx, active_path);
    }

    fn prune_idle_path(&self, path: &Path) {
        prune_idle_session_for_kind_path(VadEngineKind::FsmnVadOnnx, path);
    }

    fn clear_cache(&self) {
        clear_session_cache_for_kind(VadEngineKind::FsmnVadOnnx);
    }

    fn cached_count(&self) -> usize {
        cached_session_count_for_kind(VadEngineKind::FsmnVadOnnx)
    }
}

/// FireRedTeam FireRedVAD (Stream-VAD DFSMN) engine running on native ONNX Runtime.
///
/// Uses an embedded 80-dim Kaldi Povey log-mel filterbank frontend, JSON CMVN,
/// and 8-layer streaming DFSMN caches for both live streaming and batch detection.
#[derive(Debug, Clone, Copy, Default)]
pub struct FireRedVadOnnxEngine;

impl VadEnginePort for FireRedVadOnnxEngine {
    fn engine_kind(&self) -> VadEngineKind {
        VadEngineKind::FireRedVadOnnx
    }

    fn can_handle(&self, model_path: &Path) -> bool {
        is_firered_vad_model_path(model_path)
    }

    fn detect(
        &self,
        samples: &[f32],
        sample_rate: u32,
        options: &VadDetectionOptions,
    ) -> Result<Vec<SpeechSpan>, AsrPortError> {
        reject_unsupported_rate("FireRedVadOnnxEngine", sample_rate)?;
        reject_unsupported_rate("FireRedVadOnnxEngine", options.sample_rate)?;
        let onnx_path =
            resolve_model_onnx_path_for_kind(&options.model_path, VadEngineKind::FireRedVadOnnx)?;
        let (meta, cmvn) = FireRedVadRunner::validate_bundle_files(&onnx_path)?;
        let (session, touch) =
            get_or_create_session_for_kind_with_touch(&onnx_path, VadEngineKind::FireRedVadOnnx)?;
        let mut runner = FireRedVadRunner::from_session_with_bundle(session, meta, cmvn)?;
        // Declare after `runner` so `touch` refreshes `last_used_at` before `session` drops.
        let _touch = touch;

        let probs = runner.predict_probs_batch(samples)?;
        let mut batch_options = options.clone();
        batch_options.speech_pad_seconds = 0.0;
        let mut state_machine = UniversalVadStateMachine::new(&batch_options, sample_rate);
        let mut spans = state_machine.batch_detect(&probs, runner.window_size());
        for span in &mut spans {
            span.start_sample = span.start_sample.min(samples.len());
            span.end_sample = span.end_sample.min(samples.len());
        }
        spans.retain(|s| s.start_sample < s.end_sample);
        Ok(spans)
    }

    fn create_stream_detector(
        &self,
        options: &VadDetectionOptions,
    ) -> Result<Box<dyn StreamingVadPort>, AsrPortError> {
        reject_unsupported_rate("FireRedVadOnnxEngine", options.sample_rate)?;
        let onnx_path =
            resolve_model_onnx_path_for_kind(&options.model_path, VadEngineKind::FireRedVadOnnx)?;
        let (meta, cmvn) = FireRedVadRunner::validate_bundle_files(&onnx_path)?;
        let (session, touch) =
            get_or_create_session_for_kind_with_touch(&onnx_path, VadEngineKind::FireRedVadOnnx)?;
        let runner = FireRedVadRunner::from_session_with_bundle(session, meta, cmvn)?;
        Ok(Box::new(
            NativeStreamingVad::new(Box::new(runner), options, SUPPORTED_SAMPLE_RATE)
                .with_touch_on_drop(touch),
        ))
    }

    fn acquire_session_lease(&self, model_path: &Path) -> Result<VadSessionLease, AsrPortError> {
        acquire_session_lease_for_kind(model_path, VadEngineKind::FireRedVadOnnx)
    }

    fn prune_idle(&self, active_path: Option<&Path>) {
        prune_idle_sessions_for_kind(VadEngineKind::FireRedVadOnnx, active_path);
    }

    fn prune_idle_path(&self, path: &Path) {
        prune_idle_session_for_kind_path(VadEngineKind::FireRedVadOnnx, path);
    }

    fn clear_cache(&self) {
        clear_session_cache_for_kind(VadEngineKind::FireRedVadOnnx);
    }

    fn cached_count(&self) -> usize {
        cached_session_count_for_kind(VadEngineKind::FireRedVadOnnx)
    }
}

fn dir_has_firered_onnx(dir: &Path) -> bool {
    if dir.join("firered_vad.onnx").is_file() {
        return true;
    }
    std::fs::read_dir(dir).ok().is_some_and(|entries| {
        entries.flatten().any(|entry| {
            entry.path().is_file()
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case("firered_vad.onnx"))
        })
    })
}

fn dir_has_firered_markers(dir: &Path) -> bool {
    let has_mvn = dir.join("am.mvn").is_file() || dir.join("vad.mvn").is_file();
    let has_cmvn = dir.join("cmvn.json").is_file();
    let has_meta = dir.join("model_meta.json").is_file();
    dir_has_firered_onnx(dir) || (has_cmvn && (has_meta || !has_mvn))
}

pub(crate) fn is_firered_vad_model_path(model_path: &Path) -> bool {
    let is_onnx = model_path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("onnx"));
    if model_path.is_file() && !is_onnx {
        return false;
    }
    let is_firered = |s: &str| {
        let lower = s.to_ascii_lowercase();
        lower.contains("firered") || lower.contains("fire-red") || lower.contains("fire_red")
    };
    let is_other_vad = |s: &str| {
        let lower = s.to_ascii_lowercase();
        lower.contains("silero") || lower.contains("fsmn")
    };
    if model_path.is_dir() {
        let name_is_other_vad = model_path
            .file_name()
            .and_then(|f| f.to_str())
            .is_some_and(is_other_vad);
        let has_strong_firered_markers = dir_has_firered_onnx(model_path)
            || (model_path.join("cmvn.json").is_file()
                && model_path.join("model_meta.json").is_file());
        if has_strong_firered_markers || (!name_is_other_vad && dir_has_firered_markers(model_path))
        {
            return true;
        }
        if model_path.join("am.mvn").is_file() || model_path.join("vad.mvn").is_file() {
            return false;
        }
    }
    if let Some(name) = model_path.file_name().and_then(|f| f.to_str()) {
        // Do not hijack Silero/FSMN models even if their name also mentions firered.
        if is_other_vad(name) {
            return false;
        }
        if is_firered(name) {
            return true;
        }
    }
    if model_path.is_dir() {
        return false;
    }
    let parent = model_path.parent().unwrap_or_else(|| Path::new(""));
    let parent_has_firered_bundle =
        !parent.as_os_str().is_empty() && dir_has_firered_markers(parent);
    let parent_has_fsmn_bundle =
        parent.join("am.mvn").is_file() || parent.join("vad.mvn").is_file();
    if is_onnx && parent_has_firered_bundle {
        return true;
    }
    if is_onnx
        && !parent.as_os_str().is_empty()
        && !parent_has_fsmn_bundle
        && parent
            .file_name()
            .and_then(|f| f.to_str())
            .is_some_and(is_firered)
    {
        return true;
    }
    false
}

pub(crate) fn is_fsmn_vad_model_path(model_path: &Path) -> bool {
    let is_onnx = model_path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("onnx"));
    if model_path.is_file() && !is_onnx {
        return false;
    }
    let check_str = |s: &str| s.to_ascii_lowercase().contains("fsmn");
    let check_other = |s: &str| {
        let lower = s.to_ascii_lowercase();
        lower.contains("silero")
            || lower.contains("firered")
            || lower.contains("fire-red")
            || lower.contains("fire_red")
    };
    if model_path.is_dir() {
        if dir_has_firered_markers(model_path) {
            return false;
        }
        if model_path.join("am.mvn").is_file() || model_path.join("vad.mvn").is_file() {
            return true;
        }
        if let Some(name) = model_path.file_name().and_then(|f| f.to_str()) {
            if check_other(name) {
                return false;
            }
            if check_str(name) {
                return true;
            }
        }
        if let Ok(entries) = std::fs::read_dir(model_path) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str()
                    && ((check_str(name)
                        && entry
                            .path()
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("onnx")))
                        || name == "am.mvn"
                        || name == "vad.mvn")
                {
                    return true;
                }
            }
        }
        return false;
    }

    if let Some(name) = model_path.file_name().and_then(|f| f.to_str()) {
        if check_other(name) {
            return false;
        }
        if check_str(name) {
            return true;
        }
    }
    let parent = model_path.parent().unwrap_or_else(|| Path::new(""));
    let parent_has_firered_bundle =
        !parent.as_os_str().is_empty() && dir_has_firered_markers(parent);
    if is_onnx && parent_has_firered_bundle {
        return false;
    }
    let sibling_mvn =
        is_onnx && (parent.join("am.mvn").is_file() || parent.join("vad.mvn").is_file());
    if sibling_mvn {
        return true;
    }
    if !parent.as_os_str().is_empty()
        && parent
            .file_name()
            .and_then(|f| f.to_str())
            .is_some_and(check_other)
    {
        return false;
    }

    !parent.as_os_str().is_empty()
        && parent
            .file_name()
            .and_then(|f| f.to_str())
            .is_some_and(check_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_kind_and_dispatch_routing() {
        let silero = SileroOnnxEngine;
        let fsmn = FsmnVadOnnxEngine;
        let firered = FireRedVadOnnxEngine;

        assert_eq!(silero.engine_kind(), VadEngineKind::SileroOnnx);
        assert_eq!(fsmn.engine_kind(), VadEngineKind::FsmnVadOnnx);
        assert_eq!(firered.engine_kind(), VadEngineKind::FireRedVadOnnx);

        assert!(firered.can_handle(Path::new("models/firered-vad")));
        assert!(firered.can_handle(Path::new("models/firered-vad/firered_vad.onnx")));
        assert!(firered.can_handle(Path::new("models/fire-red/model.onnx")));
        assert!(firered.can_handle(Path::new("models/fire_red_vad/model.onnx")));
        assert!(!silero.can_handle(Path::new("models/firered-vad/firered_vad.onnx")));
        assert!(!fsmn.can_handle(Path::new("models/firered-vad/firered_vad.onnx")));
        assert!(!firered.can_handle(Path::new("models/silero_vad_v5.onnx")));
        assert!(!firered.can_handle(Path::new("models/fsmn_vad.onnx")));
        // Silero/FSMN inside a *firered* parent dir must NOT be hijacked by FireRedVAD
        assert!(!firered.can_handle(Path::new("models/firered/silero_vad.onnx")));
        assert!(silero.can_handle(Path::new("models/firered/silero_vad.onnx")));
        assert!(!firered.can_handle(Path::new("models/fire-red-asr2/fsmn_vad.onnx")));
        assert!(fsmn.can_handle(Path::new("models/fire-red-asr2/fsmn_vad.onnx")));
        // FireRed inside an *fsmn* parent dir must NOT match FSMN
        assert!(firered.can_handle(Path::new("models/fsmn-backup/firered_vad.onnx")));
        assert!(!fsmn.can_handle(Path::new("models/fsmn-backup/firered_vad.onnx")));

        let root = std::env::temp_dir().join(format!(
            "sona-vad-dispatch-order-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let fr_dir = root.join("firered-vad");
        std::fs::create_dir_all(&fr_dir).unwrap();
        std::fs::write(fr_dir.join("firered_vad.onnx"), b"stub").unwrap();
        let fsmn_file = root.join("fsmn_vad.onnx");
        std::fs::write(&fsmn_file, b"stub").unwrap();
        let silero_file = root.join("silero_vad_v5.onnx");
        std::fs::write(&silero_file, b"stub").unwrap();

        let engines = crate::built_in_engines();
        assert_eq!(
            engines.resolve(Some(&fr_dir)).unwrap().engine_kind(),
            VadEngineKind::FireRedVadOnnx
        );
        assert_eq!(
            engines.resolve(Some(&fsmn_file)).unwrap().engine_kind(),
            VadEngineKind::FsmnVadOnnx
        );
        assert_eq!(
            engines.resolve(Some(&silero_file)).unwrap().engine_kind(),
            VadEngineKind::SileroOnnx
        );
        let _ = std::fs::remove_dir_all(&root);

        assert!(fsmn.can_handle(Path::new("models/fsmn_vad.onnx")));
        assert!(fsmn.can_handle(Path::new("models/speech_fsmn_vad_zh-cn-16k-common.onnx")));
        assert!(fsmn.can_handle(Path::new("speech_fsmn_vad_zh-cn-16k-common/model.onnx")));
        assert!(!fsmn.can_handle(Path::new("models/silero_vad.onnx")));
        assert!(!fsmn.can_handle(Path::new("models/silero/model.onnx")));
        assert!(fsmn.can_handle(Path::new("/home/silero/models/fsmn_vad.onnx")));
        assert!(fsmn.can_handle(Path::new("D:/projects/silero_experiment/fsmn/model.onnx")));
        assert!(silero.can_handle(Path::new("models/silero_vad.onnx")));
        assert!(silero.can_handle(Path::new("models/silero_vad_v5.onnx")));
        assert!(silero.can_handle(Path::new("models/silero_vad_v6.onnx")));
        assert!(!silero.can_handle(Path::new("models/fsmn_vad.onnx")));
        // Fallback for custom onnx models
        assert!(silero.can_handle(Path::new("models/custom_vad_model.onnx")));
    }

    #[test]
    fn detect_rejects_unsupported_sample_rate() {
        let silero = SileroOnnxEngine;
        let mut opts = VadDetectionOptions::batch_defaults("mock.onnx");
        let err = silero.detect(&[0.0; 1600], 44_100, &opts).unwrap_err();
        assert_eq!(err.kind, AsrPortErrorKind::Unsupported);

        opts.sample_rate = 8_000;
        let err = silero.detect(&[0.0; 1600], 16_000, &opts).unwrap_err();
        assert_eq!(err.kind, AsrPortErrorKind::Unsupported);

        let err = match silero.create_stream_detector(&opts) {
            Err(e) => e,
            Ok(_) => panic!("expected error for unsupported sample rate"),
        };
        assert_eq!(err.kind, AsrPortErrorKind::Unsupported);

        let firered = FireRedVadOnnxEngine;
        let err = firered.detect(&[0.0; 1600], 8_000, &opts).unwrap_err();
        assert_eq!(err.kind, AsrPortErrorKind::Unsupported);
        let err = match firered.create_stream_detector(&opts) {
            Err(e) => e,
            Ok(_) => panic!("expected error for unsupported sample rate"),
        };
        assert_eq!(err.kind, AsrPortErrorKind::Unsupported);
    }

    #[test]
    fn non_onnx_files_under_firered_dir_are_not_claimed() {
        let root =
            std::env::temp_dir().join(format!("sona-firered-non-onnx-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("firered-vad");
        std::fs::create_dir_all(&dir).unwrap();
        let cmvn = dir.join("cmvn.json");
        std::fs::write(&cmvn, b"{}").unwrap();
        assert!(!FireRedVadOnnxEngine.can_handle(&cmvn));
        assert!(!SileroOnnxEngine.can_handle(&cmvn));
        assert!(!FsmnVadOnnxEngine.can_handle(&cmvn));
        assert!(crate::built_in_engines().resolve(Some(&cmvn)).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn firered_routing_precedence_and_onnx_resolution_edge_cases() {
        let silero = SileroOnnxEngine;
        let fsmn = FsmnVadOnnxEngine;
        let firered = FireRedVadOnnxEngine;

        // `other` takes precedence over `firered` in filename
        assert!(!firered.can_handle(Path::new("models/silero_firered_test.onnx")));
        assert!(silero.can_handle(Path::new("models/silero_firered_test.onnx")));

        let root = std::env::temp_dir().join(format!(
            "sona-firered-routing-edges-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);

        // FireRed directory with both firered_vad.onnx and model.onnx (no model_meta.json)
        let dual_dir = root.join("dual");
        std::fs::create_dir_all(&dual_dir).unwrap();
        std::fs::write(dual_dir.join("firered_vad.onnx"), b"fr").unwrap();
        std::fs::write(dual_dir.join("model.onnx"), b"other").unwrap();
        assert_eq!(
            resolve_model_onnx_path(&dual_dir).unwrap(),
            dual_dir.join("firered_vad.onnx")
        );

        // FSMN model.onnx + am.mvn inside a *firered* directory must route to FSMN
        let fsmn_in_fr = root.join("firered-test");
        std::fs::create_dir_all(&fsmn_in_fr).unwrap();
        let fsmn_model = fsmn_in_fr.join("model.onnx");
        std::fs::write(&fsmn_model, b"fsmn").unwrap();
        std::fs::write(fsmn_in_fr.join("am.mvn"), b"mvn").unwrap();
        assert!(!firered.can_handle(&fsmn_model));
        assert!(fsmn.can_handle(&fsmn_model));

        // Directory named `fsmn` containing cmvn.json + model_meta.json routes exclusively to FireRed
        let fr_in_fsmn = root.join("fsmn");
        std::fs::create_dir_all(&fr_in_fsmn).unwrap();
        std::fs::write(fr_in_fsmn.join("cmvn.json"), b"{}").unwrap();
        std::fs::write(fr_in_fsmn.join("model_meta.json"), b"{}").unwrap();
        assert!(firered.can_handle(&fr_in_fsmn));
        assert!(!fsmn.can_handle(&fr_in_fsmn));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn session_cache_returns_identical_arc_pointer() {
        let silero_candidates = [
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../models/silero_vad.onnx"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../models/silero_vad_v5.onnx"),
        ];
        if let Some(path) = silero_candidates.iter().find(|p| p.is_file()) {
            let s1 = get_or_create_session(path).expect("session 1 loads");
            let s2 = get_or_create_session(path).expect("session 2 loads");
            assert!(
                Arc::ptr_eq(&s1, &s2),
                "Session Arc pointer should be identical across calls"
            );
        }
    }

    #[test]
    fn test_session_cache_prune_and_clear() {
        let silero_candidates = [
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../models/silero_vad.onnx"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../models/silero_vad_v5.onnx"),
        ];
        if let Some(path) = silero_candidates.iter().find(|p| p.is_file()) {
            let session = get_or_create_session(path).expect("session loads");
            assert!(cached_session_count() >= 1);

            // Active path retention
            prune_idle_sessions(Some(path));
            assert!(cached_session_count() >= 1);

            // Strong count retention when held by runner/external Arc
            drop(session); // Now only held by cache (strong_count == 1)

            // Pruning without active path removes idle session
            prune_idle_sessions(None);
            assert_eq!(cached_session_count(), 0);

            // Repopulate and clear
            let _ = get_or_create_session(path);
            assert!(cached_session_count() >= 1);
            clear_session_cache();
            assert_eq!(cached_session_count(), 0);
        }
    }

    #[test]
    fn firered_and_fsmn_routing_edge_cases_do_not_overlap() {
        let base =
            std::env::temp_dir().join(format!("sona-vad-routing-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);

        // 1. Directory named "firered-test" containing only am.mvn + model.onnx must route to FSMN
        let fsmn_named_firered = base.join("firered-test");
        std::fs::create_dir_all(&fsmn_named_firered).unwrap();
        std::fs::write(fsmn_named_firered.join("model.onnx"), b"stub").unwrap();
        std::fs::write(fsmn_named_firered.join("am.mvn"), b"stub").unwrap();
        assert!(!is_firered_vad_model_path(&fsmn_named_firered));
        assert!(is_fsmn_vad_model_path(&fsmn_named_firered));

        // 2. Directory containing both FireRed bundle and am.mvn must only be claimed by FireRed
        let both_markers = base.join("hybrid-vad");
        std::fs::create_dir_all(&both_markers).unwrap();
        let both_onnx = both_markers.join("MODEL.ONNX");
        std::fs::write(&both_onnx, b"stub").unwrap();
        std::fs::write(both_markers.join("cmvn.json"), b"{}").unwrap();
        std::fs::write(both_markers.join("model_meta.json"), b"{}").unwrap();
        std::fs::write(both_markers.join("am.mvn"), b"stub").unwrap();
        assert!(is_firered_vad_model_path(&both_onnx));
        assert!(!is_fsmn_vad_model_path(&both_onnx));

        // 3. Uppercase .ONNX file resolves cleanly
        let resolved = crate::shared::resolve_model_onnx_path(&both_markers).unwrap();
        assert_eq!(resolved, both_onnx);

        // 4. FSMN dir without am.mvn inside a *firered* parent must still route to FSMN
        let nested_fsmn = base.join("firered_parent").join("vad_dir");
        std::fs::create_dir_all(&nested_fsmn).unwrap();
        std::fs::write(nested_fsmn.join("fsmn_vad.onnx"), b"stub").unwrap();
        assert!(is_fsmn_vad_model_path(&nested_fsmn));
        assert!(!is_firered_vad_model_path(&nested_fsmn));

        // 5. Silero dir inside an *fsmn* parent must NOT be hijacked by FSMN
        let nested_silero = base.join("fsmn_experiments").join("custom_vad");
        std::fs::create_dir_all(&nested_silero).unwrap();
        std::fs::write(nested_silero.join("model.onnx"), b"stub").unwrap();
        assert!(!is_fsmn_vad_model_path(&nested_silero));
        assert!(SileroOnnxEngine.can_handle(&nested_silero));

        // 6. FireRed bundle with cmvn.json only (no model_meta.json) routes to FireRed
        let cmvn_only = base.join("custom_firered");
        std::fs::create_dir_all(&cmvn_only).unwrap();
        std::fs::write(cmvn_only.join("model.onnx"), b"stub").unwrap();
        std::fs::write(cmvn_only.join("cmvn.json"), b"{}").unwrap();
        assert!(is_firered_vad_model_path(&cmvn_only));
        assert!(!is_fsmn_vad_model_path(&cmvn_only));

        // 7. Mixed directory with silero_vad.onnx + fsmn_vad.onnx resolves engine-appropriate file
        let mixed_dir = base.join("mixed_vad_dir");
        std::fs::create_dir_all(&mixed_dir).unwrap();
        std::fs::write(mixed_dir.join("silero_vad.onnx"), b"silero").unwrap();
        std::fs::write(mixed_dir.join("fsmn_vad.onnx"), b"fsmn").unwrap();
        assert_eq!(
            resolve_model_onnx_path_for_kind(&mixed_dir, VadEngineKind::FsmnVadOnnx).unwrap(),
            mixed_dir.join("fsmn_vad.onnx")
        );
        assert_eq!(
            resolve_model_onnx_path_for_kind(&mixed_dir, VadEngineKind::SileroOnnx).unwrap(),
            mixed_dir.join("silero_vad.onnx")
        );

        // 8. FireRed bundle file inside an *fsmn* parent must NOT be claimed by FSMN
        let firered_in_fsmn = base.join("fsmn_parent_dir");
        std::fs::create_dir_all(&firered_in_fsmn).unwrap();
        let fr_onnx = firered_in_fsmn.join("model.onnx");
        std::fs::write(&fr_onnx, b"stub").unwrap();
        std::fs::write(firered_in_fsmn.join("cmvn.json"), b"{}").unwrap();
        assert!(is_firered_vad_model_path(&fr_onnx));
        assert!(!is_fsmn_vad_model_path(&fr_onnx));

        // 9. cmvn.json + am.mvn (without model_meta.json/firered_vad.onnx) resolves via shared routing
        let cmvn_and_mvn = base.join("cmvn_and_mvn");
        std::fs::create_dir_all(&cmvn_and_mvn).unwrap();
        std::fs::write(cmvn_and_mvn.join("model.onnx"), b"stub").unwrap();
        std::fs::write(cmvn_and_mvn.join("fsmn_vad.onnx"), b"stub").unwrap();
        std::fs::write(cmvn_and_mvn.join("cmvn.json"), b"{}").unwrap();
        std::fs::write(cmvn_and_mvn.join("am.mvn"), b"stub").unwrap();
        assert_eq!(
            infer_engine_kind_for_path(&cmvn_and_mvn),
            VadEngineKind::FsmnVadOnnx
        );
        assert_eq!(
            crate::shared::resolve_model_onnx_path(&cmvn_and_mvn).unwrap(),
            cmvn_and_mvn.join("fsmn_vad.onnx")
        );

        // 10. Non-existent non-ONNX file under a firered-named parent must NOT be claimed
        assert!(!is_firered_vad_model_path(Path::new(
            "models/firered-vad/config.json"
        )));

        // 11. Directory named fsmn_* with only an unrelated cmvn.json (no model_meta/firered_vad.onnx)
        // must NOT be hijacked by FireRedVAD
        let fsmn_with_cmvn = base.join("fsmn_unrelated_cmvn");
        std::fs::create_dir_all(&fsmn_with_cmvn).unwrap();
        std::fs::write(fsmn_with_cmvn.join("cmvn.json"), b"{}").unwrap();
        assert!(!is_firered_vad_model_path(&fsmn_with_cmvn));

        // 12. FireRed ONNX filename preference picks *firered*.onnx before generic model.onnx
        let fr_mixed = base.join("firered_mixed_onnx");
        std::fs::create_dir_all(&fr_mixed).unwrap();
        std::fs::write(fr_mixed.join("model.onnx"), b"stub").unwrap();
        std::fs::write(fr_mixed.join("firered_vad_int8.onnx"), b"stub").unwrap();
        assert_eq!(
            resolve_model_onnx_path_for_kind(&fr_mixed, VadEngineKind::FireRedVadOnnx).unwrap(),
            fr_mixed.join("firered_vad_int8.onnx")
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn cached_vad_retention_policy_respects_leases_and_ttl() {
        let ttl = Duration::from_secs(300);

        // Any active or live-prepared lease (strong_count > 1) is always retained.
        assert!(should_retain_cached_vad(2, Duration::from_secs(600), None));
        assert!(should_retain_cached_vad(
            2,
            Duration::from_secs(600),
            Some(ttl)
        ));

        // Unleased session respects TTL window.
        assert!(should_retain_cached_vad(
            1,
            Duration::from_secs(60),
            Some(ttl)
        ));
        assert!(!should_retain_cached_vad(
            1,
            Duration::from_secs(300),
            Some(ttl)
        ));

        // Immediate purge (max_idle = None) evicts unleased session right away.
        assert!(!should_retain_cached_vad(1, Duration::from_secs(0), None));
    }
}
