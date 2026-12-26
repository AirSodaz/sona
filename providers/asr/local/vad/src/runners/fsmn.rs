use super::VadModelRunner;
use crate::fbank::{CmvnParams, FRAME_LENGTH_SAMPLES, FRAME_SHIFT_SAMPLES, FbankExtractor};
use ndarray::{ArrayD, ArrayView4, ArrayViewD, IxDyn};
use ort::session::Session;
use ort::value::{TensorRef, Value};
use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};

const CACHE_SHAPE: [usize; 4] = [1, 128, 19, 1];
const CACHE_LEN: usize = 128 * 19;

pub struct FsmnVadRunner {
    session: Arc<Mutex<Session>>,
    fbank: FbankExtractor,
    cmvn: CmvnParams,
    // Ping-pong caches for 4 FSMN layers
    cache0: Vec<f32>,
    cache1: Vec<f32>,
    cache2: Vec<f32>,
    cache3: Vec<f32>,
    out_cache0: Vec<f32>,
    out_cache1: Vec<f32>,
    out_cache2: Vec<f32>,
    out_cache3: Vec<f32>,
    // Streaming sample buffer
    sample_buffer: Vec<f32>,
    // Streaming normalized 80-dim fbank frame history with silence flags (up to 5 frames for symmetric LFR)
    fbank_history: VecDeque<([f32; 80], bool)>,
    window_size: usize,
}

impl FsmnVadRunner {
    pub fn from_session(
        session: Arc<Mutex<Session>>,
        path: Option<&Path>,
    ) -> Result<Self, AsrPortError> {
        let session_metadata = session.lock().unwrap_or_else(|e| e.into_inner());
        let has_speech = session_metadata
            .inputs()
            .iter()
            .any(|i| i.name() == "speech");
        let has_caches = (0..4).all(|idx| {
            let in_name = format!("in_cache{idx}");
            session_metadata
                .inputs()
                .iter()
                .any(|i| i.name() == in_name)
        });
        if !has_speech || !has_caches {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                "Unsupported FSMN model: missing 'speech' or 'in_cache0..3' inputs",
            ));
        }

        if let Some(speech_input) = session_metadata
            .inputs()
            .iter()
            .find(|i| i.name() == "speech")
        {
            if let Some(elem_type) = speech_input.dtype().tensor_type()
                && elem_type != ort::value::TensorElementType::Float32
            {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!("Unsupported FSMN 'speech' dtype {elem_type:?} (expected Float32)"),
                ));
            }
            if let Some(shape) = speech_input.dtype().tensor_shape()
                && (shape.len() != 3
                    || (shape[0] > 0 && shape[0] != 1)
                    || (shape[2] > 0 && shape[2] != 400))
            {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!("Unsupported FSMN 'speech' shape {shape:?} (expected [1, T, 400])"),
                ));
            }
        }
        for idx in 0..4 {
            let in_name = format!("in_cache{idx}");
            if let Some(cache_input) = session_metadata
                .inputs()
                .iter()
                .find(|i| i.name() == in_name)
            {
                if let Some(elem_type) = cache_input.dtype().tensor_type()
                    && elem_type != ort::value::TensorElementType::Float32
                {
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::Model,
                        format!(
                            "Unsupported FSMN '{in_name}' dtype {elem_type:?} (expected Float32)"
                        ),
                    ));
                }
                if let Some(shape) = cache_input.dtype().tensor_shape()
                    && (shape.len() != 4
                        || (shape[0] > 0 && shape[0] != 1)
                        || (shape[1] > 0 && shape[1] != 128)
                        || (shape[2] > 0 && shape[2] != 19)
                        || (shape[3] > 0 && shape[3] != 1))
                {
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::Model,
                        format!(
                            "Unsupported FSMN '{in_name}' shape {shape:?} (expected [1, 128, 19, 1])"
                        ),
                    ));
                }
            }
        }

        let has_logits = session_metadata
            .outputs()
            .iter()
            .any(|o| o.name() == "logits");
        let has_out_caches = (0..4).all(|idx| {
            let out_name = format!("out_cache{idx}");
            session_metadata
                .outputs()
                .iter()
                .any(|o| o.name() == out_name)
        });
        if !has_logits || !has_out_caches {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                "Unsupported FSMN model: missing 'logits' or 'out_cache0..3' outputs",
            ));
        }
        drop(session_metadata);

        let mut cmvn = CmvnParams::default();
        if let Some(p) = path {
            let search_dir = if p.is_dir() {
                p.to_path_buf()
            } else {
                p.parent().unwrap_or_else(|| Path::new("")).to_path_buf()
            };
            let candidates = ["am.mvn", "vad.mvn"];
            for candidate in &candidates {
                let cand_path = search_dir.join(candidate);
                if cand_path.is_file() {
                    match CmvnParams::load_am_mvn(&cand_path) {
                        Ok(loaded) => {
                            cmvn = loaded;
                            break;
                        }
                        Err(err) => {
                            log::warn!(
                                "Failed to load candidate CMVN file at {}: {err}. Falling back to default CMVN.",
                                cand_path.display()
                            );
                        }
                    }
                }
            }
        }
        Ok(Self {
            session,
            fbank: FbankExtractor::new(),
            cmvn,
            cache0: vec![0.0f32; CACHE_LEN],
            cache1: vec![0.0f32; CACHE_LEN],
            cache2: vec![0.0f32; CACHE_LEN],
            cache3: vec![0.0f32; CACHE_LEN],
            out_cache0: vec![0.0f32; CACHE_LEN],
            out_cache1: vec![0.0f32; CACHE_LEN],
            out_cache2: vec![0.0f32; CACHE_LEN],
            out_cache3: vec![0.0f32; CACHE_LEN],
            sample_buffer: Vec::with_capacity(1600),
            fbank_history: VecDeque::with_capacity(6),
            window_size: FRAME_SHIFT_SAMPLES, // 160 samples (10ms) hop
        })
    }

    fn reset_caches(&mut self) {
        self.cache0.fill(0.0);
        self.cache1.fill(0.0);
        self.cache2.fill(0.0);
        self.cache3.fill(0.0);
        self.out_cache0.fill(0.0);
        self.out_cache1.fill(0.0);
        self.out_cache2.fill(0.0);
        self.out_cache3.fill(0.0);
    }

    fn run_batch_chunk(
        &mut self,
        chunk_feats: Vec<[f32; 400]>,
        chunk_silence: &[bool],
        carry_caches: bool,
        all_probs: &mut Vec<f32>,
    ) -> Result<(), AsrPortError> {
        let chunk_len = chunk_feats.len();
        let speech_arr = Self::batch_feature_array(chunk_feats)?;
        let speech_val = Value::from_array(speech_arr).map_err(|e| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("Failed to bind batch FSMN tensor: {e}"),
            )
        })?;

        let c0_view = ArrayView4::from_shape(CACHE_SHAPE, &self.cache0)
            .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?;
        let c1_view = ArrayView4::from_shape(CACHE_SHAPE, &self.cache1)
            .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?;
        let c2_view = ArrayView4::from_shape(CACHE_SHAPE, &self.cache2)
            .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?;
        let c3_view = ArrayView4::from_shape(CACHE_SHAPE, &self.cache3)
            .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?;
        let inputs = vec![
            ("speech", ort::session::SessionInputValue::from(speech_val)),
            (
                "in_cache0",
                ort::session::SessionInputValue::from(
                    TensorRef::from_array_view(c0_view)
                        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?,
                ),
            ),
            (
                "in_cache1",
                ort::session::SessionInputValue::from(
                    TensorRef::from_array_view(c1_view)
                        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?,
                ),
            ),
            (
                "in_cache2",
                ort::session::SessionInputValue::from(
                    TensorRef::from_array_view(c2_view)
                        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?,
                ),
            ),
            (
                "in_cache3",
                ort::session::SessionInputValue::from(
                    TensorRef::from_array_view(c3_view)
                        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?,
                ),
            ),
        ];

        let session_handle = Arc::clone(&self.session);
        let mut session = session_handle.lock().unwrap_or_else(|e| e.into_inner());
        let outputs = session.run(inputs).map_err(|e| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("Batch FSMN VAD inference failed: {e}"),
            )
        })?;

        let logits_tensor = outputs.get("logits").ok_or_else(|| {
            AsrPortError::new(AsrPortErrorKind::Runtime, "Missing logits in FSMN output")
        })?;
        let (shape, logits_data) = logits_tensor.try_extract_tensor::<f32>().map_err(|e| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("Failed to extract FSMN logits: {e}"),
            )
        })?;
        let num_classes = validate_fsmn_batch_logits_shape(shape, logits_data.len(), chunk_len)?;

        for (t, &is_silence) in chunk_silence.iter().enumerate() {
            let start = t * num_classes;
            let end = (t + 1) * num_classes;
            all_probs.push(Self::extract_prob_from_slice(
                &logits_data[start..end],
                is_silence,
            ));
        }

        if carry_caches {
            for i in 0..4 {
                let name = match i {
                    0 => "out_cache0",
                    1 => "out_cache1",
                    2 => "out_cache2",
                    _ => "out_cache3",
                };
                let cache_tensor = outputs.get(name).ok_or_else(|| {
                    AsrPortError::new(
                        AsrPortErrorKind::Runtime,
                        format!("Missing {name} in FSMN batch output"),
                    )
                })?;
                let (_, data) = cache_tensor.try_extract_tensor::<f32>().map_err(|e| {
                    AsrPortError::new(
                        AsrPortErrorKind::Runtime,
                        format!("Failed to extract {name}: {e}"),
                    )
                })?;
                if data.len() != CACHE_LEN {
                    let len = data.len();
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::Runtime,
                        format!("Invalid FSMN batch {name} length {len} (expected {CACHE_LEN})"),
                    ));
                }
                if data.iter().any(|v| !v.is_finite()) {
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::Runtime,
                        format!("FSMN batch {name} contains non-finite values"),
                    ));
                }
                match i {
                    0 => self.out_cache0.copy_from_slice(data),
                    1 => self.out_cache1.copy_from_slice(data),
                    2 => self.out_cache2.copy_from_slice(data),
                    _ => self.out_cache3.copy_from_slice(data),
                }
            }
            std::mem::swap(&mut self.cache0, &mut self.out_cache0);
            std::mem::swap(&mut self.cache1, &mut self.out_cache1);
            std::mem::swap(&mut self.cache2, &mut self.out_cache2);
            std::mem::swap(&mut self.cache3, &mut self.out_cache3);
        }
        Ok(())
    }

    pub fn from_file(path: &Path) -> Result<Self, AsrPortError> {
        let onnx_path = crate::shared::resolve_model_onnx_path_for_kind(
            path,
            sona_core::ports::vad::VadEngineKind::FsmnVadOnnx,
        )?;
        let session = crate::engine::get_or_create_session_for_kind(
            &onnx_path,
            sona_core::ports::vad::VadEngineKind::FsmnVadOnnx,
        )?;
        Self::from_session(session, Some(&onnx_path))
    }

    fn batch_feature_array(features: Vec<[f32; 400]>) -> Result<ArrayD<f32>, AsrPortError> {
        let num_frames = features.len();
        // Transfer the contiguous frame allocation directly into the ONNX input array.
        ArrayD::from_shape_vec(IxDyn(&[1, num_frames, 400]), features.into_flattened()).map_err(
            |e| {
                AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("Failed to build batch FSMN tensor: {e}"),
                )
            },
        )
    }

    fn extract_prob_from_slice(slice: &[f32], is_silence_audio: bool) -> f32 {
        if is_silence_audio {
            return 0.0;
        }

        let prob = if slice.len() == 2 {
            let l0 = slice[0];
            let l1 = slice[1];
            if !l0.is_finite() || !l1.is_finite() {
                0.0
            } else if l0 >= 0.0 && l1 >= 0.0 && (l0 + l1 - 1.0).abs() < 1e-2 {
                l1.clamp(0.0, 1.0)
            } else {
                let max_l = l0.max(l1);
                let e0 = (l0 - max_l).exp();
                let e1 = (l1 - max_l).exp();
                let sum = e0 + e1;
                if sum.is_finite() && sum > 0.0 {
                    (e1 / sum).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            }
        } else if slice.len() == 1 {
            let s = slice[0];
            if !s.is_finite() {
                0.0
            } else {
                (1.0 / (1.0 + (-s).exp())).clamp(0.0, 1.0)
            }
        } else if !slice.is_empty() {
            let noise_score = if slice.iter().all(|&v| v >= 0.0)
                && (slice.iter().sum::<f32>() - 1.0).abs() < 1e-2
            {
                slice[0]
            } else {
                let max_l = slice.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                let sum: f32 = slice.iter().map(|&v| (v - max_l).exp()).sum();
                if sum.is_finite() && sum > 0.0 {
                    (slice[0] - max_l).exp() / sum
                } else {
                    1.0
                }
            };
            if noise_score.is_finite() {
                (1.0 - noise_score.clamp(0.0, 1.0)).clamp(0.0, 1.0)
            } else {
                0.0
            }
        } else {
            0.0
        };

        if prob.is_nan() { 0.0 } else { prob }
    }
}

impl VadModelRunner for FsmnVadRunner {
    fn window_size(&self) -> usize {
        self.window_size
    }

    fn frame_delay_samples(&self) -> usize {
        // 2 warmup chunks (0..320) + 2 additional chunks waiting for symmetric LFR (5 frames).
        4 * FRAME_SHIFT_SAMPLES
    }

    fn reset_state(&mut self) {
        self.reset_caches();
        self.sample_buffer.clear();
        self.fbank_history.clear();
    }

    fn step(&mut self, chunk: &[f32]) -> Result<f32, AsrPortError> {
        if chunk.len() != self.window_size {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Unsupported,
                format!(
                    "FsmnVadRunner expected chunk of {} samples (got {})",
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
        // 1. Extract 80-dim log-mel fbank for current 400-sample window
        let mut frame_80 = self.fbank.extract_frame(if has_non_finite {
            &zero_window
        } else {
            raw_window
        });
        self.cmvn.apply(&mut frame_80);
        if frame_80.iter().any(|v| !v.is_finite()) {
            // Extreme finite PCM (e.g. |s| >= 1e34) can overflow to INF - INF = NaN in fbank.
            frame_80 = self.fbank.extract_frame(&zero_window);
            self.cmvn.apply(&mut frame_80);
            is_silence = true;
        }
        // Shift buffer by 160 samples (10ms)
        self.sample_buffer.drain(..FRAME_SHIFT_SAMPLES);

        // 2. Symmetric LFR: lfr_m = 5, left_pad = 2.
        // Pad left context with the first frame on stream start
        if self.fbank_history.is_empty() {
            self.fbank_history.push_back((frame_80, is_silence));
            self.fbank_history.push_back((frame_80, is_silence));
        }
        self.fbank_history.push_back((frame_80, is_silence));

        // Require 5 frames before evaluating the center frame (slot 2)
        if self.fbank_history.len() < 5 {
            return Ok(0.0);
        }
        while self.fbank_history.len() > 5 {
            self.fbank_history.pop_front();
        }
        let center_is_silence = self.fbank_history[2].1;
        let mut stacked_400 = [0.0f32; 400];
        for (dst, (frame, _)) in stacked_400
            .as_chunks_mut::<80>()
            .0
            .iter_mut()
            .zip(&self.fbank_history)
        {
            *dst = *frame;
        }
        // 3. Bind ONNX inputs: speech [1, 1, 400] and in_cache0..3 [1, 128, 19, 1]
        let speech_view =
            ArrayViewD::from_shape(IxDyn(&[1, 1, 400]), &stacked_400).map_err(|e| {
                AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("Failed to build FSMN speech tensor view: {e}"),
                )
            })?;
        let speech_val = TensorRef::from_array_view(speech_view).map_err(|e| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("Failed to bind FSMN speech input: {e}"),
            )
        })?;

        let c0_view = ArrayView4::from_shape(CACHE_SHAPE, &self.cache0)
            .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?;
        let c1_view = ArrayView4::from_shape(CACHE_SHAPE, &self.cache1)
            .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?;
        let c2_view = ArrayView4::from_shape(CACHE_SHAPE, &self.cache2)
            .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?;
        let c3_view = ArrayView4::from_shape(CACHE_SHAPE, &self.cache3)
            .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?;
        let inputs = vec![
            ("speech", ort::session::SessionInputValue::from(speech_val)),
            (
                "in_cache0",
                ort::session::SessionInputValue::from(
                    TensorRef::from_array_view(c0_view)
                        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?,
                ),
            ),
            (
                "in_cache1",
                ort::session::SessionInputValue::from(
                    TensorRef::from_array_view(c1_view)
                        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?,
                ),
            ),
            (
                "in_cache2",
                ort::session::SessionInputValue::from(
                    TensorRef::from_array_view(c2_view)
                        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?,
                ),
            ),
            (
                "in_cache3",
                ort::session::SessionInputValue::from(
                    TensorRef::from_array_view(c3_view)
                        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?,
                ),
            ),
        ];

        let session_handle = Arc::clone(&self.session);
        let mut session = session_handle.lock().unwrap_or_else(|e| e.into_inner());
        let outputs = match session.run(inputs) {
            Ok(outputs) => outputs,
            Err(e) => {
                self.reset_caches();
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("FSMN VAD inference failed: {e}"),
                ));
            }
        };

        let logits_tensor = match outputs.get("logits") {
            Some(t) => t,
            None => {
                drop(outputs);
                self.reset_caches();
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    "Missing logits in FSMN output",
                ));
            }
        };
        let (logits_shape, logits_data) = match logits_tensor.try_extract_tensor::<f32>() {
            Ok(res) => res,
            Err(e) => {
                drop(outputs);
                self.reset_caches();
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("Failed to extract FSMN logits: {e}"),
                ));
            }
        };
        let dims: &[i64] = logits_shape;
        let valid_shape = (dims.len() == 3 && dims[0] == 1 && dims[1] == 1 && dims[2] > 0)
            || (dims.len() == 2 && dims[0] == 1 && dims[1] > 0)
            || (dims.len() == 1 && dims[0] > 0);
        let expected_classes = valid_shape
            .then(|| usize::try_from(*dims.last().unwrap()).ok())
            .flatten();
        if expected_classes.is_none()
            || logits_data.is_empty()
            || expected_classes != Some(logits_data.len())
        {
            let msg = format!(
                "Unexpected FSMN logits shape {dims:?} / length {}",
                logits_data.len()
            );
            drop(outputs);
            self.reset_caches();
            return Err(AsrPortError::new(AsrPortErrorKind::Runtime, msg));
        }

        let prob = Self::extract_prob_from_slice(logits_data, center_is_silence);
        // Update caches and reset only caches on malformed output (keep audio/LFR buffers intact)
        for i in 0..4 {
            let name = match i {
                0 => "out_cache0",
                1 => "out_cache1",
                2 => "out_cache2",
                _ => "out_cache3",
            };
            let cache_tensor = match outputs.get(name) {
                Some(t) => t,
                None => {
                    drop(outputs);
                    self.reset_caches();
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::Runtime,
                        format!("Missing {name} in FSMN output"),
                    ));
                }
            };
            let (_, data) = match cache_tensor.try_extract_tensor::<f32>() {
                Ok(res) => res,
                Err(e) => {
                    drop(outputs);
                    self.reset_caches();
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::Runtime,
                        format!("Failed to extract {name}: {e}"),
                    ));
                }
            };
            if data.len() != CACHE_LEN {
                let len = data.len();
                drop(outputs);
                self.reset_caches();
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("Expected {CACHE_LEN} elements for {name}, got {len}"),
                ));
            }
            if data.iter().any(|v| !v.is_finite()) {
                drop(outputs);
                self.reset_caches();
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("FSMN {name} output contains non-finite values"),
                ));
            }
            match i {
                0 => self.out_cache0.copy_from_slice(data),
                1 => self.out_cache1.copy_from_slice(data),
                2 => self.out_cache2.copy_from_slice(data),
                _ => self.out_cache3.copy_from_slice(data),
            }
        }

        std::mem::swap(&mut self.cache0, &mut self.out_cache0);
        std::mem::swap(&mut self.cache1, &mut self.out_cache1);
        std::mem::swap(&mut self.cache2, &mut self.out_cache2);
        std::mem::swap(&mut self.cache3, &mut self.out_cache3);
        self.fbank_history.pop_front();
        Ok(prob)
    }

    fn predict_probs_batch(&mut self, samples: &[f32]) -> Result<Vec<f32>, AsrPortError> {
        const BATCH_CHUNK_FRAMES: usize = 500;
        self.reset_state();
        if samples.is_empty() {
            return Ok(Vec::new());
        }

        // Stream 80-dim fbank + symmetric 5-frame LFR in chunks of BATCH_CHUNK_FRAMES without
        // copying the full PCM slice or materializing all 400-dim frames upfront.
        let total_frames = samples.len().div_ceil(FRAME_SHIFT_SAMPLES);
        let mut window_buf = [0.0f32; FRAME_LENGTH_SAMPLES];
        let mut all_probs = Vec::with_capacity(total_frames);

        // Pre-seed rolling 5-frame LFR window: [f0, f0, f0, f1, f2] for center frame 0.
        let first = extract_fsmn_batch_frame(
            &self.fbank,
            &self.cmvn,
            samples,
            total_frames,
            0,
            &mut window_buf,
        );
        let frame1 = if total_frames > 1 {
            extract_fsmn_batch_frame(
                &self.fbank,
                &self.cmvn,
                samples,
                total_frames,
                1,
                &mut window_buf,
            )
        } else {
            first
        };
        let frame2 = if total_frames > 2 {
            extract_fsmn_batch_frame(
                &self.fbank,
                &self.cmvn,
                samples,
                total_frames,
                2,
                &mut window_buf,
            )
        } else {
            frame1
        };
        let mut ring: [([f32; 80], bool); 5] = [first, first, first, frame1, frame2];

        let mut offset = 0usize;
        while offset < total_frames {
            let end = (offset + BATCH_CHUNK_FRAMES).min(total_frames);
            let chunk_len = end - offset;
            let mut chunk_feats = Vec::with_capacity(chunk_len);
            let mut chunk_silence = Vec::with_capacity(chunk_len);

            for t in offset..end {
                let mut stacked = [0.0f32; 400];
                for (dst, (src, _)) in stacked.as_chunks_mut::<80>().0.iter_mut().zip(&ring) {
                    *dst = *src;
                }
                chunk_feats.push(stacked);
                chunk_silence.push(ring[2].1);

                // Advance rolling window for next frame (t + 1), whose right edge is t + 3.
                if t + 1 < total_frames {
                    let next_right = if t + 3 < total_frames {
                        extract_fsmn_batch_frame(
                            &self.fbank,
                            &self.cmvn,
                            samples,
                            total_frames,
                            t + 3,
                            &mut window_buf,
                        )
                    } else {
                        ring[4]
                    };
                    ring.rotate_left(1);
                    ring[4] = next_right;
                }
            }

            if let Err(err) = self.run_batch_chunk(
                chunk_feats,
                &chunk_silence,
                end < total_frames,
                &mut all_probs,
            ) {
                self.reset_state();
                return Err(err);
            }
            offset = end;
        }

        self.reset_state();
        Ok(all_probs)
    }
}

fn extract_fsmn_batch_frame(
    fbank: &FbankExtractor,
    cmvn: &CmvnParams,
    samples: &[f32],
    total_frames: usize,
    idx: usize,
    window_buf: &mut [f32; FRAME_LENGTH_SAMPLES],
) -> ([f32; 80], bool) {
    const ZERO_WINDOW: [f32; FRAME_LENGTH_SAMPLES] = [0.0f32; FRAME_LENGTH_SAMPLES];
    let clamped_idx = idx.min(total_frames - 1);
    let start = clamped_idx * FRAME_SHIFT_SAMPLES;
    let window: &[f32] = if start + FRAME_LENGTH_SAMPLES <= samples.len() {
        &samples[start..start + FRAME_LENGTH_SAMPLES]
    } else {
        window_buf.fill(0.0);
        let avail = samples.len().saturating_sub(start);
        window_buf[..avail].copy_from_slice(&samples[start..start + avail]);
        window_buf
    };
    let has_non_finite = window.iter().any(|s| !s.is_finite());
    let mut is_silence = has_non_finite || is_digital_silence(window);
    let mut feat = fbank.extract_frame(if has_non_finite { &ZERO_WINDOW } else { window });
    cmvn.apply(&mut feat);
    if feat.iter().any(|v| !v.is_finite()) {
        feat = fbank.extract_frame(&ZERO_WINDOW);
        cmvn.apply(&mut feat);
        is_silence = true;
    }
    (feat, is_silence)
}

fn validate_fsmn_batch_logits_shape(
    shape: &[i64],
    data_len: usize,
    expected_frames: usize,
) -> Result<usize, AsrPortError> {
    if shape.len() != 3 || shape[0] != 1 || shape[1] < 0 || shape[2] <= 0 {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            format!("Unexpected FSMN output logits shape: {shape:?}"),
        ));
    }
    let out_frames = usize::try_from(shape[1]).map_err(|_| {
        AsrPortError::new(
            AsrPortErrorKind::Model,
            "FSMN output frame count overflows usize",
        )
    })?;
    if out_frames != expected_frames {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            format!("Expected {expected_frames} frames from FSMN, got {out_frames}"),
        ));
    }
    let num_classes = usize::try_from(shape[2]).map_err(|_| {
        AsrPortError::new(
            AsrPortErrorKind::Model,
            "FSMN output class count overflows usize",
        )
    })?;
    let required = out_frames.checked_mul(num_classes).ok_or_else(|| {
        AsrPortError::new(
            AsrPortErrorKind::Model,
            "FSMN output logits element count overflows usize",
        )
    })?;
    if data_len < required {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Runtime,
            format!("FSMN logits tensor truncated: expected {required} elements, got {data_len}"),
        ));
    }
    Ok(num_classes)
}

#[inline]
fn is_digital_silence(samples: &[f32]) -> bool {
    if samples.is_empty() {
        return true;
    }
    let mut sum_sq = 0.0f32;
    for &s in samples {
        if !s.is_finite() {
            return false;
        }
        sum_sq += s * s;
    }
    sum_sq < 1e-10
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_feature_array_reuses_storage_and_preserves_frame_order_and_float_bits() {
        for num_frames in [0, 1, 2, 7] {
            let values = [0.0, -0.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.25];
            let features: Vec<[f32; 400]> = (0..num_frames)
                .map(|frame| std::array::from_fn(|bin| values[(frame * 400 + bin) % values.len()]))
                .collect();
            let expected_bits: Vec<u32> = features.iter().flatten().map(|v| v.to_bits()).collect();
            let allocation = features.as_ptr().cast::<f32>();
            let array = FsmnVadRunner::batch_feature_array(features).unwrap();
            assert_eq!(array.shape(), &[1, num_frames, 400]);
            assert!(array.is_standard_layout());
            if num_frames > 0 {
                assert_eq!(array.as_ptr(), allocation);
            }
            assert_eq!(
                array.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                expected_bits
            );
        }
    }

    #[test]
    #[ignore = "manual comparison of copied and owned FSMN batch feature arrays"]
    fn measure_fsmn_batch_tensor() {
        use std::{hint::black_box, time::Instant};

        let iterations = 8;
        for num_frames in [1_000, 6_000, 60_000] {
            let fixture = vec![[0.5_f32; 400]; num_frames];
            let mut copy_ms = 0.0;
            let mut owned_ms = 0.0;
            for _ in 0..iterations {
                let features = fixture.clone();
                let started = Instant::now();
                let mut flat_data = Vec::with_capacity(num_frames * 400);
                for frame in black_box(&features) {
                    flat_data.extend_from_slice(frame);
                }
                let copied =
                    ArrayD::from_shape_vec(IxDyn(&[1, num_frames, 400]), flat_data).unwrap();
                copy_ms += started.elapsed().as_secs_f64() * 1000.0;
                black_box(&copied);

                let allocation = features.as_ptr().cast::<f32>();
                let started = Instant::now();
                let owned = FsmnVadRunner::batch_feature_array(black_box(features)).unwrap();
                owned_ms += started.elapsed().as_secs_f64() * 1000.0;
                assert_eq!(owned.as_ptr(), allocation);
                assert_eq!(owned, copied);
                black_box(owned);
            }
            println!(
                "fsmn-batch-tensor frames={num_frames} iterations={iterations} copy_ms={copy_ms:.3} owned_ms={owned_ms:.3} avoided_copy_bytes={}",
                num_frames * 400 * size_of::<f32>()
            );
        }
    }

    #[test]
    fn extract_prob_multi_class_and_binary() {
        // Binary softmax
        assert!((FsmnVadRunner::extract_prob_from_slice(&[0.1, 0.9], false) - 0.9).abs() < 1e-4);
        assert!((FsmnVadRunner::extract_prob_from_slice(&[0.9, 0.1], false) - 0.1).abs() < 1e-4);

        // Digital silence override
        assert_eq!(
            FsmnVadRunner::extract_prob_from_slice(&[0.1, 0.9], true),
            0.0
        );

        // Multi-class (noise score at index 0)
        let mut multi = vec![0.0f32; 248];
        multi[0] = 0.05; // noise score 0.05 -> speech prob 0.95
        multi[1] = 0.95;
        assert!((FsmnVadRunner::extract_prob_from_slice(&multi, false) - 0.95).abs() < 1e-4);

        multi[0] = 0.95; // noise score 0.95 -> speech prob 0.05
        multi[1] = 0.05;
        assert!((FsmnVadRunner::extract_prob_from_slice(&multi, false) - 0.05).abs() < 1e-4);

        // Multi-class unnormalized logits (dominant silence logit at index 0)
        let mut raw_logits = vec![-10.0f32; 248];
        raw_logits[0] = -1.0;
        assert!(FsmnVadRunner::extract_prob_from_slice(&raw_logits, false) < 0.05);
    }

    #[test]
    fn batch_logits_validation_rejects_negative_and_overflowing_shapes() {
        assert_eq!(
            validate_fsmn_batch_logits_shape(&[1, 2, 248], 496, 2).unwrap(),
            248
        );
        assert!(validate_fsmn_batch_logits_shape(&[-1, 2, 248], 496, 2).is_err());
        assert!(validate_fsmn_batch_logits_shape(&[1, -1, 248], 496, 2).is_err());
        assert!(validate_fsmn_batch_logits_shape(&[1, 2, -1], 496, 2).is_err());
        assert!(validate_fsmn_batch_logits_shape(&[1, 2, i64::MAX], 496, 2).is_err());
        assert!(validate_fsmn_batch_logits_shape(&[1, 2, 248], 10, 2).is_err());
    }
}
