use super::VadModelRunner;
use crate::fbank::{
    CmvnParams, FRAME_LENGTH_SAMPLES, FRAME_SHIFT_SAMPLES, FbankExtractor, NUM_MEL_BINS,
};
use ndarray::{ArrayView3, ArrayViewD, IxDyn};
use ort::session::Session;
use ort::value::TensorRef;
use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use std::path::Path;
use std::sync::{Arc, Mutex};

const DEFAULT_NUM_BLOCKS: usize = 8;
const DEFAULT_PROJ_DIM: usize = 128;
const DEFAULT_CACHE_LEN: usize = 10;
const MAX_NUM_BLOCKS: usize = 64;
const MAX_PROJ_DIM: usize = 4096;
const MAX_CACHE_LEN: usize = 4096;
const MAX_TOTAL_CACHE_ELEMENTS: usize = 16 * 1024 * 1024; // 64 MiB of f32
const BATCH_CHUNK_FRAMES: usize = 500;

#[derive(Clone, Copy, Debug)]
pub(crate) struct FireRedVadMeta {
    num_blocks: usize,
    proj_dim: usize,
    cache_len: usize,
}

impl Default for FireRedVadMeta {
    fn default() -> Self {
        Self {
            num_blocks: DEFAULT_NUM_BLOCKS,
            proj_dim: DEFAULT_PROJ_DIM,
            cache_len: DEFAULT_CACHE_LEN,
        }
    }
}

fn parse_meta_dim(
    value: &serde_json::Value,
    key: &str,
    default: usize,
    max: usize,
    source: &Path,
) -> Result<usize, AsrPortError> {
    let Some(raw) = value.get(key) else {
        return Ok(default);
    };
    let num = raw.as_u64().ok_or_else(|| {
        AsrPortError::new(
            AsrPortErrorKind::Model,
            format!(
                "Invalid type for '{key}' in FireRedVAD metadata {}: expected unsigned integer",
                source.display()
            ),
        )
    })?;
    let dim = usize::try_from(num).map_err(|_| {
        AsrPortError::new(
            AsrPortErrorKind::Model,
            format!(
                "'{key}' value {num} overflows usize in FireRedVAD metadata {}",
                source.display()
            ),
        )
    })?;
    if dim == 0 || dim > max {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            format!(
                "Invalid FireRedVAD metadata '{key}'={dim} in {} (expected 1..={max})",
                source.display()
            ),
        ));
    }
    Ok(dim)
}

fn validate_optional_exact_meta(
    value: &serde_json::Value,
    key: &str,
    expected: u64,
    source: &Path,
) -> Result<(), AsrPortError> {
    let Some(raw) = value.get(key) else {
        return Ok(());
    };
    let actual = raw.as_u64().ok_or_else(|| {
        AsrPortError::new(
            AsrPortErrorKind::Model,
            format!(
                "Invalid type for '{key}' in FireRedVAD metadata {}: expected integer",
                source.display()
            ),
        )
    })?;
    if actual != expected {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            format!(
                "Unsupported FireRedVAD '{key}'={actual} in {} (expected {expected})",
                source.display()
            ),
        ));
    }
    Ok(())
}

impl FireRedVadMeta {
    fn load(path: &Path) -> Result<Self, AsrPortError> {
        let content = std::fs::read_to_string(path).map_err(|err| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Failed to read FireRedVAD metadata at {}: {err}",
                    path.display()
                ),
            )
        })?;
        let value: serde_json::Value = serde_json::from_str(&content).map_err(|err| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Failed to parse FireRedVAD metadata at {}: {err}",
                    path.display()
                ),
            )
        })?;
        let num_blocks = parse_meta_dim(
            &value,
            "num_blocks",
            DEFAULT_NUM_BLOCKS,
            MAX_NUM_BLOCKS,
            path,
        )?;
        let proj_dim = parse_meta_dim(&value, "proj_dim", DEFAULT_PROJ_DIM, MAX_PROJ_DIM, path)?;
        let cache_len =
            parse_meta_dim(&value, "cache_len", DEFAULT_CACHE_LEN, MAX_CACHE_LEN, path)?;
        validate_optional_exact_meta(&value, "fbank_dim", NUM_MEL_BINS as u64, path)?;
        validate_optional_exact_meta(&value, "output_dim", 1, path)?;
        validate_optional_exact_meta(&value, "frame_length_ms", 25, path)?;
        validate_optional_exact_meta(&value, "frame_shift_ms", 10, path)?;
        validate_optional_exact_meta(&value, "sample_rate", 16_000, path)?;
        let total_cache_elems = num_blocks
            .checked_mul(proj_dim)
            .and_then(|v| v.checked_mul(cache_len))
            .ok_or_else(|| {
                AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!(
                        "FireRedVAD cache size overflows usize in {}",
                        path.display()
                    ),
                )
            })?;
        if total_cache_elems > MAX_TOTAL_CACHE_ELEMENTS {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "FireRedVAD total cache size {total_cache_elems} exceeds limit {MAX_TOTAL_CACHE_ELEMENTS} in {}",
                    path.display()
                ),
            ));
        }
        Ok(Self {
            num_blocks,
            proj_dim,
            cache_len,
        })
    }
}

/// Native ONNX Runtime runner for FireRedTeam's FireRedVAD Stream-VAD (8-layer DFSMN).
pub struct FireRedVadRunner {
    session: Arc<Mutex<Session>>,
    fbank: FbankExtractor,
    cmvn: CmvnParams,
    meta: FireRedVadMeta,
    cache_in_names: Vec<String>,
    cache_out_names: Vec<String>,
    caches: Vec<Vec<f32>>,
    next_caches: Vec<Vec<f32>>,
    sample_buffer: Vec<f32>,
    window_size: usize,
}

impl FireRedVadRunner {
    /// Pre-validates sidecar metadata and CMVN files before loading/caching the ONNX session.
    pub(crate) fn validate_bundle_files(
        path: &Path,
    ) -> Result<(FireRedVadMeta, CmvnParams), AsrPortError> {
        let dir = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or_else(|| Path::new(""))
        };
        let meta_path = dir.join("model_meta.json");
        let meta = if meta_path.is_file() {
            FireRedVadMeta::load(&meta_path)?
        } else {
            FireRedVadMeta::default()
        };
        let json_path = dir.join("cmvn.json");
        if !json_path.is_file() {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Missing FireRedVAD CMVN file 'cmvn.json' in {}",
                    dir.display()
                ),
            ));
        }
        let cmvn = CmvnParams::load_firered_json(&json_path)?;
        Ok((meta, cmvn))
    }

    pub fn from_session(
        session: Arc<Mutex<Session>>,
        path: Option<&Path>,
    ) -> Result<Self, AsrPortError> {
        let model_path = path.ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                "FireRedVAD requires a model path to load cmvn.json",
            )
        })?;
        let (meta, cmvn) = Self::validate_bundle_files(model_path)?;
        Self::from_session_with_bundle(session, meta, cmvn)
    }

    pub(crate) fn from_session_with_bundle(
        session: Arc<Mutex<Session>>,
        meta: FireRedVadMeta,
        cmvn: CmvnParams,
    ) -> Result<Self, AsrPortError> {
        let cache_in_names: Vec<String> =
            (0..meta.num_blocks).map(|i| format!("cache_{i}")).collect();
        let cache_out_names: Vec<String> = (0..meta.num_blocks)
            .map(|i| format!("new_cache_{i}"))
            .collect();

        {
            let session_guard = session.lock().unwrap_or_else(|e| e.into_inner());
            let has_feat = session_guard.inputs().iter().any(|i| i.name() == "feat");
            let has_caches = cache_in_names
                .iter()
                .all(|name| session_guard.inputs().iter().any(|i| i.name() == name));
            if !has_feat || !has_caches {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!(
                        "Unsupported FireRedVAD model: missing 'feat' or 'cache_0..{}' inputs",
                        meta.num_blocks.saturating_sub(1)
                    ),
                ));
            }
            if let Some(feat_input) = session_guard.inputs().iter().find(|i| i.name() == "feat") {
                if let Some(elem_type) = feat_input.dtype().tensor_type()
                    && elem_type != ort::value::TensorElementType::Float32
                {
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::Model,
                        format!(
                            "Unsupported FireRedVAD 'feat' dtype {elem_type:?} (expected Float32)"
                        ),
                    ));
                }
                if let Some(shape) = feat_input.dtype().tensor_shape() {
                    if shape.len() != 3 {
                        return Err(AsrPortError::new(
                            AsrPortErrorKind::Model,
                            format!(
                                "Unsupported FireRedVAD 'feat' rank {} (expected 3)",
                                shape.len()
                            ),
                        ));
                    }
                    if shape[2] > 0 && shape[2] != NUM_MEL_BINS as i64 {
                        return Err(AsrPortError::new(
                            AsrPortErrorKind::Model,
                            format!(
                                "Unsupported FireRedVAD 'feat' dim {} (expected {NUM_MEL_BINS})",
                                shape[2]
                            ),
                        ));
                    }
                }
            }
            let has_probs = session_guard.outputs().iter().any(|o| o.name() == "probs");
            let has_out_caches = cache_out_names
                .iter()
                .all(|name| session_guard.outputs().iter().any(|o| o.name() == name));
            if !has_probs || !has_out_caches {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!(
                        "Unsupported FireRedVAD model: missing 'probs' or 'new_cache_0..{}' outputs",
                        meta.num_blocks.saturating_sub(1)
                    ),
                ));
            }
            for name in &cache_in_names {
                if let Some(input) = session_guard.inputs().iter().find(|i| i.name() == name) {
                    if let Some(elem_type) = input.dtype().tensor_type()
                        && elem_type != ort::value::TensorElementType::Float32
                    {
                        return Err(AsrPortError::new(
                            AsrPortErrorKind::Model,
                            format!(
                                "Unsupported FireRedVAD '{name}' dtype {elem_type:?} (expected Float32)"
                            ),
                        ));
                    }
                    if let Some(shape) = input.dtype().tensor_shape()
                        && (shape.len() != 3
                            || (shape[0] > 0 && shape[0] != 1)
                            || (shape[1] > 0 && shape[1] != meta.proj_dim as i64)
                            || (shape[2] > 0 && shape[2] != meta.cache_len as i64))
                    {
                        return Err(AsrPortError::new(
                            AsrPortErrorKind::Model,
                            format!(
                                "Unsupported FireRedVAD '{name}' shape {shape:?} (expected [1, {}, {}])",
                                meta.proj_dim, meta.cache_len
                            ),
                        ));
                    }
                }
            }
        }

        let cache_elems = meta.proj_dim.checked_mul(meta.cache_len).ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                "FireRedVAD cache size overflows usize",
            )
        })?;
        let caches: Vec<Vec<f32>> = (0..meta.num_blocks)
            .map(|_| vec![0.0f32; cache_elems])
            .collect();
        let next_caches = caches.clone();

        Ok(Self {
            session,
            fbank: FbankExtractor::new_povey(),
            cmvn,
            meta,
            cache_in_names,
            cache_out_names,
            caches,
            next_caches,
            sample_buffer: Vec::with_capacity(1600),
            window_size: FRAME_SHIFT_SAMPLES,
        })
    }

    pub fn from_file(path: &Path) -> Result<Self, AsrPortError> {
        let onnx_path = crate::shared::resolve_model_onnx_path_for_kind(
            path,
            sona_core::ports::vad::VadEngineKind::FireRedVadOnnx,
        )?;
        Self::validate_bundle_files(&onnx_path)?;
        let session = crate::engine::get_or_create_session_for_kind(
            &onnx_path,
            sona_core::ports::vad::VadEngineKind::FireRedVadOnnx,
        )?;
        Self::from_session(session, Some(&onnx_path))
    }

    fn run_frames(
        &mut self,
        feat_flat: &[f32],
        num_frames: usize,
    ) -> Result<Vec<f32>, AsrPortError> {
        let feat_view = ArrayViewD::from_shape(IxDyn(&[1, num_frames, NUM_MEL_BINS]), feat_flat)
            .map_err(|e| {
                AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("Failed to build FireRedVAD feature tensor view: {e}"),
                )
            })?;
        let feat_val = TensorRef::from_array_view(feat_view).map_err(|e| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("Failed to bind FireRedVAD feature input: {e}"),
            )
        })?;

        let cache_shape = (1, self.meta.proj_dim, self.meta.cache_len);
        let mut inputs = Vec::with_capacity(1 + self.meta.num_blocks);
        inputs.push(("feat", ort::session::SessionInputValue::from(feat_val)));
        for (name, buf) in self.cache_in_names.iter().zip(self.caches.iter()) {
            let view = ArrayView3::from_shape(cache_shape, buf)
                .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?;
            let val = TensorRef::from_array_view(view)
                .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?;
            inputs.push((name.as_str(), ort::session::SessionInputValue::from(val)));
        }

        let session_handle = Arc::clone(&self.session);
        let mut session = session_handle.lock().unwrap_or_else(|e| e.into_inner());
        let outputs = match session.run(inputs) {
            Ok(out) => out,
            Err(e) => {
                self.reset_caches();
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("FireRedVAD inference failed: {e}"),
                ));
            }
        };

        let probs_tensor = match outputs.get("probs") {
            Some(t) => t,
            None => {
                drop(outputs);
                self.reset_caches();
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    "Missing 'probs' in FireRedVAD output",
                ));
            }
        };
        let (probs_shape, probs_data) = match probs_tensor.try_extract_tensor::<f32>() {
            Ok(res) => res,
            Err(e) => {
                drop(outputs);
                self.reset_caches();
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("Failed to extract FireRedVAD probs: {e}"),
                ));
            }
        };
        let probs_dims: &[i64] = probs_shape;
        let expected_probs_shape = (probs_dims.len() == 3
            && probs_dims[0] == 1
            && probs_dims[1] == num_frames as i64
            && probs_dims[2] == 1)
            || (probs_dims.len() == 2 && probs_dims[0] == 1 && probs_dims[1] == num_frames as i64);
        if !expected_probs_shape || probs_data.len() != num_frames {
            let msg = format!(
                "Unexpected FireRedVAD probs shape {probs_dims:?} / length {} for {num_frames} frames",
                probs_data.len()
            );
            drop(outputs);
            self.reset_caches();
            return Err(AsrPortError::new(AsrPortErrorKind::Runtime, msg));
        }

        let mut saw_non_finite = false;
        let probs: Vec<f32> = probs_data
            .iter()
            .map(|&v| {
                if v.is_finite() {
                    v.clamp(0.0, 1.0)
                } else {
                    saw_non_finite = true;
                    0.0
                }
            })
            .collect();
        if saw_non_finite {
            log::warn!("FireRedVAD emitted non-finite speech probabilities; clamping to 0.0");
        }

        let proj_dim = self.meta.proj_dim;
        let cache_len = self.meta.cache_len;

        let extract_result: Result<(), String> = (|| {
            for (block_idx, name) in self.cache_out_names.iter().enumerate() {
                let tensor = outputs
                    .get(name.as_str())
                    .ok_or_else(|| format!("Missing '{name}' in FireRedVAD output"))?;
                let (shape, data) = tensor
                    .try_extract_tensor::<f32>()
                    .map_err(|e| format!("Failed to extract '{name}': {e}"))?;
                let dims: &[i64] = shape;
                if dims.len() != 3 || dims[0] != 1 || dims[1] != proj_dim as i64 || dims[2] <= 0 {
                    return Err(format!("Unexpected FireRedVAD '{name}' shape: {dims:?}"));
                }
                let out_len = usize::try_from(dims[2])
                    .map_err(|_| format!("FireRedVAD '{name}' length overflows usize"))?;
                if proj_dim.checked_mul(out_len) != Some(data.len()) {
                    return Err(format!(
                        "FireRedVAD '{name}' buffer length {} does not match shape {dims:?}",
                        data.len()
                    ));
                }
                if data.iter().any(|v| !v.is_finite()) {
                    return Err(format!(
                        "FireRedVAD '{name}' output contains non-finite values"
                    ));
                }
                copy_trailing_cache(
                    &self.caches[block_idx],
                    data,
                    out_len,
                    &mut self.next_caches[block_idx],
                    cache_len,
                    proj_dim,
                );
            }
            Ok(())
        })();

        drop(outputs);
        if let Err(msg) = extract_result {
            self.reset_caches();
            return Err(AsrPortError::new(AsrPortErrorKind::Runtime, msg));
        }

        std::mem::swap(&mut self.caches, &mut self.next_caches);
        Ok(probs)
    }

    fn reset_caches(&mut self) {
        for cache in &mut self.caches {
            cache.fill(0.0);
        }
        for cache in &mut self.next_caches {
            cache.fill(0.0);
        }
    }
}

fn copy_trailing_cache(
    prev: &[f32],
    src: &[f32],
    src_len: usize,
    dst: &mut [f32],
    dst_len: usize,
    proj_dim: usize,
) {
    if src_len == dst_len {
        dst.copy_from_slice(src);
        return;
    }
    let copy_len = src_len.min(dst_len);
    let src_skip = src_len.saturating_sub(copy_len);
    let dst_skip = dst_len.saturating_sub(copy_len);
    for c in 0..proj_dim {
        let s = c * src_len + src_skip;
        let d = c * dst_len;
        if dst_skip > 0 {
            let p = c * dst_len + copy_len;
            dst[d..d + dst_skip].copy_from_slice(&prev[p..p + dst_skip]);
        }
        dst[d + dst_skip..d + dst_skip + copy_len].copy_from_slice(&src[s..s + copy_len]);
    }
}

/// Detects pure digital silence (~-126 dBFS over a 400-sample frame) so very quiet
/// real speech is never suppressed while exact zero-padded silence stays at 0.0.
fn is_digital_silence(samples: &[f32]) -> bool {
    let mut sum_sq = 0.0f32;
    for &s in samples {
        if !s.is_finite() {
            return false;
        }
        sum_sq += s * s;
    }
    sum_sq.is_finite() && sum_sq < 1e-10
}

impl VadModelRunner for FireRedVadRunner {
    fn window_size(&self) -> usize {
        self.window_size
    }

    fn frame_delay_samples(&self) -> usize {
        // First 2 chunks (320 samples) are warmup before the initial 400-sample frame is scored.
        2 * FRAME_SHIFT_SAMPLES
    }

    fn reset_state(&mut self) {
        self.reset_caches();
        self.sample_buffer.clear();
    }

    fn step(&mut self, chunk: &[f32]) -> Result<f32, AsrPortError> {
        if chunk.len() != self.window_size {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Unsupported,
                format!(
                    "FireRedVadRunner expected chunk of {} samples (got {})",
                    self.window_size,
                    chunk.len()
                ),
            ));
        }
        self.sample_buffer.extend_from_slice(chunk);

        if self.sample_buffer.len() < FRAME_LENGTH_SAMPLES {
            return Ok(0.0);
        }

        let raw_window = &self.sample_buffer[..FRAME_LENGTH_SAMPLES];
        let has_non_finite = raw_window.iter().any(|s| !s.is_finite());
        let mut is_silence = has_non_finite || is_digital_silence(raw_window);
        let zero_window = [0.0f32; FRAME_LENGTH_SAMPLES];
        let mut frame = self.fbank.extract_frame(if has_non_finite {
            &zero_window
        } else {
            raw_window
        });
        self.cmvn.apply(&mut frame);
        if frame.iter().any(|v| !v.is_finite()) {
            // Extreme finite PCM (e.g. |s| >= 1e34) can overflow to INF - INF = NaN in fbank.
            frame = self.fbank.extract_frame(&zero_window);
            self.cmvn.apply(&mut frame);
            is_silence = true;
        }
        // Drain before inference (matching FsmnVadRunner) so transient errors keep
        // audio cursor aligned with NativeStreamingVad and prevent unbounded growth.
        self.sample_buffer.drain(..FRAME_SHIFT_SAMPLES);

        let probs = self.run_frames(&frame, 1)?;
        if is_silence {
            return Ok(0.0);
        }
        Ok(probs[0])
    }

    fn predict_probs_batch(&mut self, samples: &[f32]) -> Result<Vec<f32>, AsrPortError> {
        self.reset_state();
        if samples.is_empty() {
            return Ok(Vec::new());
        }

        // Zero-pad the trailing partial window so short clips (1..399 samples) and tail speech
        // are scored through samples.len().
        let num_frames = samples.len().div_ceil(FRAME_SHIFT_SAMPLES);
        let mut window_buf = [0.0f32; FRAME_LENGTH_SAMPLES];
        let zero_window = [0.0f32; FRAME_LENGTH_SAMPLES];
        let mut all_probs = Vec::with_capacity(num_frames);
        let mut chunk_feats = Vec::with_capacity(BATCH_CHUNK_FRAMES * NUM_MEL_BINS);
        let mut chunk_silence = Vec::with_capacity(BATCH_CHUNK_FRAMES);

        let mut frame_idx = 0;
        while frame_idx < num_frames {
            let chunk_end = (frame_idx + BATCH_CHUNK_FRAMES).min(num_frames);
            let chunk_len = chunk_end - frame_idx;
            chunk_feats.clear();
            chunk_silence.clear();

            for i in frame_idx..chunk_end {
                let start = i * FRAME_SHIFT_SAMPLES;
                let window: &[f32] = if start + FRAME_LENGTH_SAMPLES <= samples.len() {
                    &samples[start..start + FRAME_LENGTH_SAMPLES]
                } else {
                    window_buf.fill(0.0);
                    let avail = samples.len().saturating_sub(start);
                    window_buf[..avail].copy_from_slice(&samples[start..start + avail]);
                    &window_buf
                };
                let has_non_finite = window.iter().any(|s| !s.is_finite());
                let mut is_silence = has_non_finite || is_digital_silence(window);
                let mut frame =
                    self.fbank
                        .extract_frame(if has_non_finite { &zero_window } else { window });
                self.cmvn.apply(&mut frame);
                if frame.iter().any(|v| !v.is_finite()) {
                    frame = self.fbank.extract_frame(&zero_window);
                    self.cmvn.apply(&mut frame);
                    is_silence = true;
                }
                chunk_silence.push(is_silence);
                chunk_feats.extend_from_slice(&frame);
            }

            let probs = self.run_frames(&chunk_feats, chunk_len)?;
            for (prob, silent) in probs.into_iter().zip(chunk_silence.iter().copied()) {
                all_probs.push(if silent { 0.0 } else { prob });
            }
            frame_idx = chunk_end;
        }

        self.reset_state();
        Ok(all_probs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_load_validates_types_bounds_and_optional_fields() {
        let dir =
            std::env::temp_dir().join(format!("sona-firered-vad-meta-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let meta_path = dir.join("model_meta.json");

        std::fs::write(&meta_path, r#"{"num_blocks": 8, "proj_dim": 128, "cache_len": 10, "fbank_dim": 80, "output_dim": 1}"#).unwrap();
        let meta = FireRedVadMeta::load(&meta_path).unwrap();
        assert_eq!(meta.num_blocks, 8);
        assert_eq!(meta.proj_dim, 128);
        assert_eq!(meta.cache_len, 10);

        // Missing keys fall back to defaults
        std::fs::write(&meta_path, r#"{}"#).unwrap();
        let defaults = FireRedVadMeta::load(&meta_path).unwrap();
        assert_eq!(defaults.num_blocks, DEFAULT_NUM_BLOCKS);

        // Wrong type, zero, huge, and wrong fbank_dim must error
        for bad in [
            r#"{"num_blocks": "8"}"#,
            r#"{"num_blocks": -1}"#,
            r#"{"proj_dim": 0}"#,
            r#"{"cache_len": 9999999}"#,
            r#"{"fbank_dim": 40}"#,
            r#"not json"#,
        ] {
            std::fs::write(&meta_path, bad).unwrap();
            assert!(
                FireRedVadMeta::load(&meta_path).is_err(),
                "expected error for {bad}"
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_trailing_cache_handles_equal_shorter_and_longer_sources() {
        let prev_eq = vec![0.0; 6];
        let src_eq = vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let mut dst = vec![0.0; 6];
        copy_trailing_cache(&prev_eq, &src_eq, 3, &mut dst, 3, 2);
        assert_eq!(dst, src_eq);

        let prev_short = vec![0.0; 4];
        let src_long = vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
        let mut dst_short = vec![0.0; 4];
        copy_trailing_cache(&prev_short, &src_long, 4, &mut dst_short, 2, 2);
        assert_eq!(dst_short, vec![3.0, 4.0, 7.0, 8.0]);

        let prev_long = vec![10.0, 11.0, 12.0, 20.0, 21.0, 22.0];
        let src_short = vec![9.0, 8.0];
        let mut dst_long = vec![0.0; 6];
        copy_trailing_cache(&prev_long, &src_short, 1, &mut dst_long, 3, 2);
        assert_eq!(dst_long, vec![11.0, 12.0, 9.0, 21.0, 22.0, 8.0]);
    }

    #[test]
    fn digital_silence_handles_zeros_quiet_signal_and_non_finite() {
        assert!(is_digital_silence(&vec![0.0; FRAME_LENGTH_SAMPLES]));
        assert!(!is_digital_silence(&vec![0.01; FRAME_LENGTH_SAMPLES]));
        assert!(!is_digital_silence(&[f32::NAN; 4]));
        assert!(!is_digital_silence(&[f32::INFINITY; 4]));
    }

    #[test]
    fn firered_meta_rejects_excessive_total_cache_elements() {
        let dir = std::env::temp_dir().join(format!(
            "sona-firered-vad-meta-cap-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("model_meta.json");
        std::fs::write(
            &path,
            serde_json::json!({
                "num_blocks": 64,
                "proj_dim": 4096,
                "cache_len": 4096
            })
            .to_string(),
        )
        .unwrap();
        assert!(FireRedVadMeta::load(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_firered_cmvn_json() {
        let means: Vec<f64> = (0..80).map(|i| 10.0 + i as f64 * 0.1).collect();
        let inv_stddevs: Vec<f64> = (0..80).map(|_| 0.25).collect();
        let json = serde_json::json!({
            "dim": 80,
            "means": means,
            "inv_stddevs": inv_stddevs,
        })
        .to_string();

        let cmvn = CmvnParams::from_firered_json_str(&json, Path::new("cmvn.json")).unwrap();
        assert!((cmvn.shifts[0] - (-10.0)).abs() < 1e-5);
        assert!((cmvn.rescales[0] - 0.25).abs() < 1e-5);
        let mut feat = [14.0f32; 80];
        cmvn.apply(&mut feat);
        assert!((feat[0] - 1.0).abs() < 1e-5);
    }
}
