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
const BATCH_CHUNK_FRAMES: usize = 500;

#[derive(Clone, Copy, Debug)]
struct FireRedVadMeta {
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
        let num_blocks = value
            .get("num_blocks")
            .and_then(|v| v.as_u64())
            .unwrap_or(DEFAULT_NUM_BLOCKS as u64) as usize;
        let proj_dim = value
            .get("proj_dim")
            .and_then(|v| v.as_u64())
            .unwrap_or(DEFAULT_PROJ_DIM as u64) as usize;
        let cache_len = value
            .get("cache_len")
            .and_then(|v| v.as_u64())
            .unwrap_or(DEFAULT_CACHE_LEN as u64) as usize;
        if num_blocks == 0 || proj_dim == 0 || cache_len == 0 {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Invalid FireRedVAD metadata dimensions in {}: num_blocks={num_blocks}, proj_dim={proj_dim}, cache_len={cache_len}",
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
    sample_buffer: Vec<f32>,
    window_size: usize,
}

impl FireRedVadRunner {
    pub fn from_session(
        session: Arc<Mutex<Session>>,
        path: Option<&Path>,
    ) -> Result<Self, AsrPortError> {
        let search_dir = path.map(|p| {
            if p.is_dir() {
                p.to_path_buf()
            } else {
                p.parent().unwrap_or_else(|| Path::new("")).to_path_buf()
            }
        });

        let meta = if let Some(ref dir) = search_dir {
            let meta_path = dir.join("model_meta.json");
            if meta_path.is_file() {
                FireRedVadMeta::load(&meta_path)?
            } else {
                FireRedVadMeta::default()
            }
        } else {
            FireRedVadMeta::default()
        };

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
        }

        let cmvn = if let Some(ref dir) = search_dir {
            let json_path = dir.join("cmvn.json");
            if json_path.is_file() {
                CmvnParams::load_firered_json(&json_path)?
            } else {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!(
                        "Missing FireRedVAD CMVN file 'cmvn.json' in {}",
                        dir.display()
                    ),
                ));
            }
        } else {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                "FireRedVAD requires a model path to load cmvn.json",
            ));
        };

        let cache_elems = meta.proj_dim * meta.cache_len;
        let caches = (0..meta.num_blocks)
            .map(|_| vec![0.0f32; cache_elems])
            .collect();

        Ok(Self {
            session,
            fbank: FbankExtractor::new_povey(),
            cmvn,
            meta,
            cache_in_names,
            cache_out_names,
            caches,
            sample_buffer: Vec::with_capacity(1600),
            window_size: FRAME_SHIFT_SAMPLES,
        })
    }

    pub fn from_file(path: &Path) -> Result<Self, AsrPortError> {
        let onnx_path = crate::shared::resolve_model_onnx_path(path)?;
        let session = crate::engine::get_or_create_session(&onnx_path)?;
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
        let outputs = session.run(inputs).map_err(|e| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("FireRedVAD inference failed: {e}"),
            )
        })?;

        let probs_tensor = outputs.get("probs").ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                "Missing 'probs' in FireRedVAD output",
            )
        })?;
        let (_, probs_data) = probs_tensor.try_extract_tensor::<f32>().map_err(|e| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("Failed to extract FireRedVAD probs: {e}"),
            )
        })?;
        if probs_data.len() < num_frames {
            let actual_len = probs_data.len();
            drop(outputs);
            self.reset_state();
            return Err(AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!(
                    "FireRedVAD probs output length {actual_len} smaller than frame count {num_frames}"
                ),
            ));
        }

        let probs: Vec<f32> = probs_data[..num_frames]
            .iter()
            .map(|&v| {
                if v.is_finite() {
                    v.clamp(0.0, 1.0)
                } else {
                    0.0
                }
            })
            .collect();

        let proj_dim = self.meta.proj_dim;
        let cache_len = self.meta.cache_len;
        let mut next_caches = Vec::with_capacity(self.meta.num_blocks);

        let extract_result: Result<(), String> = (|| {
            for name in &self.cache_out_names {
                let tensor = outputs
                    .get(name.as_str())
                    .ok_or_else(|| format!("Missing '{name}' in FireRedVAD output"))?;
                let (shape, data) = tensor
                    .try_extract_tensor::<f32>()
                    .map_err(|e| format!("Failed to extract '{name}': {e}"))?;
                let dims: &[i64] = shape;
                if dims.len() != 3 || dims[0] != 1 || dims[1] as usize != proj_dim || dims[2] <= 0 {
                    return Err(format!("Unexpected FireRedVAD '{name}' shape: {dims:?}"));
                }
                if data.iter().any(|v| !v.is_finite()) {
                    return Err(format!(
                        "FireRedVAD '{name}' output contains non-finite values"
                    ));
                }
                let out_len = dims[2] as usize;
                let mut next = vec![0.0f32; proj_dim * cache_len];
                copy_trailing_cache(data, out_len, &mut next, cache_len, proj_dim);
                next_caches.push(next);
            }
            Ok(())
        })();

        drop(outputs);
        if let Err(msg) = extract_result {
            self.reset_state();
            return Err(AsrPortError::new(AsrPortErrorKind::Runtime, msg));
        }

        self.caches = next_caches;
        Ok(probs)
    }
}

fn copy_trailing_cache(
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
        let d = c * dst_len + dst_skip;
        dst[d..d + copy_len].copy_from_slice(&src[s..s + copy_len]);
    }
}

fn is_digital_silence(samples: &[f32]) -> bool {
    let mut sum_sq = 0.0f32;
    for &s in samples {
        sum_sq += s * s;
    }
    sum_sq < 1e-10
}

impl VadModelRunner for FireRedVadRunner {
    fn window_size(&self) -> usize {
        self.window_size
    }

    fn reset_state(&mut self) {
        for cache in &mut self.caches {
            cache.fill(0.0);
        }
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

        let is_silence = is_digital_silence(&self.sample_buffer[..FRAME_LENGTH_SAMPLES]);
        let mut frame = self
            .fbank
            .extract_frame(&self.sample_buffer[..FRAME_LENGTH_SAMPLES]);
        self.cmvn.apply(&mut frame);
        self.sample_buffer.drain(..FRAME_SHIFT_SAMPLES);

        let probs = self.run_frames(&frame, 1)?;
        if is_silence {
            return Ok(0.0);
        }
        Ok(probs[0])
    }

    fn predict_probs_batch(&mut self, samples: &[f32]) -> Result<Vec<f32>, AsrPortError> {
        self.reset_state();
        if samples.len() < FRAME_LENGTH_SAMPLES {
            return Ok(Vec::new());
        }

        let num_frames = (samples.len() - FRAME_LENGTH_SAMPLES) / FRAME_SHIFT_SAMPLES + 1;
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
                let window = &samples[start..start + FRAME_LENGTH_SAMPLES];
                chunk_silence.push(is_digital_silence(window));
                let mut frame = self.fbank.extract_frame(window);
                self.cmvn.apply(&mut frame);
                chunk_feats.extend_from_slice(&frame);
            }

            let probs = self.run_frames(&chunk_feats, chunk_len)?;
            for (prob, silent) in probs.into_iter().zip(chunk_silence.iter().copied()) {
                all_probs.push(if silent { 0.0 } else { prob });
            }
            frame_idx = chunk_end;
        }

        Ok(all_probs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_trailing_cache_handles_same_longer_and_shorter_lengths() {
        // Same length
        let src = [1.0, 2.0, 3.0, 4.0];
        let mut dst = [0.0; 4];
        copy_trailing_cache(&src, 2, &mut dst, 2, 2);
        assert_eq!(dst, [1.0, 2.0, 3.0, 4.0]);

        // Longer source keeps trailing elements per channel
        let src_long = [1.0, 2.0, 3.0, 10.0, 20.0, 30.0];
        let mut dst_short = [0.0; 4];
        copy_trailing_cache(&src_long, 3, &mut dst_short, 2, 2);
        assert_eq!(dst_short, [2.0, 3.0, 20.0, 30.0]);

        // Shorter source right-aligns per channel
        let src_short = [5.0, 9.0];
        let mut dst_long = [0.0; 4];
        copy_trailing_cache(&src_short, 1, &mut dst_long, 2, 2);
        assert_eq!(dst_long, [0.0, 5.0, 0.0, 9.0]);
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
