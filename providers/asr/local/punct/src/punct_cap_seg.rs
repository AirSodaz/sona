//! Native ONNX Runtime engine for multilingual `PunctCapSeg` punctuation,
//! true-casing, and sentence-boundary models (`pcs-47lang` & `xlm-roberta` 47-lang).

use crate::ort_runtime::create_session;
use crate::sentencepiece::{EncodedPiece, SentencePieceModel};
use crate::shared::{NUM_THREADS, resolve_model_onnx_path};
use ndarray::Array2;
use ort::session::Session;
use ort::value::TensorRef;
use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use sona_core::ports::punctuation::{
    PunctuationEngineKind, PunctuationEnginePort, PunctuationModel,
};
use sona_core::text::cjk::{is_cjk_ideograph_or_kana, is_cjk_punctuation};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Native ONNX Runtime engine for 47-language PunctCapSeg models.
///
/// Claims directories containing a PunctCapSeg `config.yaml` (`pre_labels` +
/// `post_labels`), a SentencePiece `.model` file, and an `.onnx` model.
#[derive(Debug, Clone, Copy, Default)]
pub struct PunctCapSegOnnxEngine;

#[derive(Clone, Debug)]
struct PunctCapSegConfig {
    max_length: usize,
    pre_labels: Vec<String>,
    post_labels: Vec<String>,
    pre_null_idx: usize,
    post_null_idx: usize,
}

fn has_punct_cap_seg_config(dir: &Path) -> bool {
    let config_path = dir.join("config.yaml");
    let Ok(meta) = std::fs::metadata(&config_path) else {
        return false;
    };
    if !meta.is_file() || meta.len() > MAX_CONFIG_YAML_BYTES {
        return false;
    }
    std::fs::read_to_string(&config_path)
        .ok()
        .is_some_and(|t| parse_punct_cap_seg_yaml(&t, &config_path).is_ok())
}

fn resolve_bundle_dir(model_path: &Path) -> Option<PathBuf> {
    let dir = if model_path.is_dir() {
        model_path
    } else {
        model_path.parent()?
    };
    if has_punct_cap_seg_config(dir) {
        return Some(dir.to_path_buf());
    }
    if dir.file_name().and_then(|n| n.to_str()) == Some("onnx")
        && let Some(parent) = dir.parent()
        && has_punct_cap_seg_config(parent)
    {
        return Some(parent.to_path_buf());
    }
    None
}

fn resolve_bundle_paths(model_path: &Path) -> Option<(PathBuf, PathBuf, PathBuf)> {
    let dir = resolve_bundle_dir(model_path)?;
    let config_path = dir.join("config.yaml");

    let mut sp_models: Vec<PathBuf> = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("model"))
        })
        .collect();
    sp_models.sort();
    let sp_model = sp_models.into_iter().next()?;

    let onnx_path = if model_path.is_file() {
        if !model_path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("onnx"))
        {
            return None;
        }
        model_path.to_path_buf()
    } else if model_path != dir && model_path.is_dir() {
        resolve_model_onnx_path(model_path).ok()?
    } else {
        resolve_model_onnx_path(&dir).ok()?
    };

    Some((onnx_path, sp_model, config_path))
}

impl PunctuationEnginePort for PunctCapSegOnnxEngine {
    fn engine_kind(&self) -> PunctuationEngineKind {
        PunctuationEngineKind::PunctCapSegOnnx
    }

    fn can_handle(&self, model_path: &Path) -> bool {
        if !model_path.exists() {
            return false;
        }
        resolve_bundle_paths(model_path).is_some()
    }

    fn load(
        &self,
        model_path: &Path,
        num_threads: i32,
    ) -> Result<Arc<dyn PunctuationModel>, AsrPortError> {
        let (onnx_path, sp_path, config_path) =
            resolve_bundle_paths(model_path).ok_or_else(|| {
                AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!(
                        "PunctCapSeg bundle incomplete in {} (expected onnx + *.model + config.yaml)",
                        model_path.display()
                    ),
                )
            })?;
        let threads = if num_threads > 0 {
            num_threads
        } else {
            NUM_THREADS
        };
        Ok(Arc::new(PunctCapSegModel::load(
            &onnx_path,
            &sp_path,
            &config_path,
            threads,
        )?))
    }
}

pub struct PunctCapSegModel {
    session: Mutex<Session>,
    tokenizer: SentencePieceModel,
    config: PunctCapSegConfig,
    input_name: String,
    has_attention_mask: bool,
    lowercase_input: bool,
}

#[derive(Clone, Debug)]
struct TokenPrediction {
    pre_label: usize,
    post_label: usize,
    cap_mask: Vec<bool>,
}

const MAX_CONFIG_YAML_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PUNCT_CAP_SEG_LENGTH: usize = 16_384;

impl PunctCapSegModel {
    pub fn load(
        onnx_path: &Path,
        sp_path: &Path,
        config_path: &Path,
        num_threads: i32,
    ) -> Result<Self, AsrPortError> {
        let meta = std::fs::metadata(config_path).map_err(|err| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Failed to stat PunctCapSeg config {}: {err}",
                    config_path.display()
                ),
            )
        })?;
        if meta.len() > MAX_CONFIG_YAML_BYTES {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "PunctCapSeg config {} exceeds max size ({} bytes)",
                    config_path.display(),
                    MAX_CONFIG_YAML_BYTES
                ),
            ));
        }
        let config_text = std::fs::read_to_string(config_path).map_err(|err| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Failed to read PunctCapSeg config {}: {err}",
                    config_path.display()
                ),
            )
        })?;
        let config = parse_punct_cap_seg_yaml(&config_text, config_path)?;
        let tokenizer = SentencePieceModel::load(sp_path)?;
        let session = create_session(onnx_path, num_threads)?;

        let input_name = session
            .inputs()
            .iter()
            .find(|i| i.name() == "input_ids" || i.name() == "subword_ids")
            .or_else(|| session.inputs().first())
            .map(|i| i.name().to_string())
            .ok_or_else(|| {
                AsrPortError::new(
                    AsrPortErrorKind::Model,
                    "PunctCapSeg ONNX model has no inputs",
                )
            })?;
        let has_attention_mask = session
            .inputs()
            .iter()
            .any(|i| i.name() == "attention_mask");
        let lowercase_input = detect_lowercase_vocab(sp_path, &tokenizer.piece_to_id);

        Ok(Self {
            session: Mutex::new(session),
            tokenizer,
            config,
            input_name,
            has_attention_mask,
            lowercase_input,
        })
    }

    fn predict_window(&self, token_ids: &[i64]) -> Result<Vec<TokenPrediction>, AsrPortError> {
        let seq_len = token_ids.len() + 2; // <s> + tokens + </s>
        let mut input_ids = Vec::with_capacity(seq_len);
        input_ids.push(self.tokenizer.bos_id);
        input_ids.extend_from_slice(token_ids);
        input_ids.push(self.tokenizer.eos_id);

        let ids_arr = Array2::from_shape_vec((1, seq_len), input_ids)
            .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?;
        let mask_arr = if self.has_attention_mask {
            Some(
                Array2::from_shape_vec((1, seq_len), vec![1i64; seq_len])
                    .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?,
            )
        } else {
            None
        };

        let mut inputs = Vec::with_capacity(2);
        inputs.push((
            self.input_name.as_str(),
            ort::session::SessionInputValue::from(
                TensorRef::from_array_view(ids_arr.view())
                    .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?,
            ),
        ));
        if let Some(ref mask) = mask_arr {
            inputs.push((
                "attention_mask",
                ort::session::SessionInputValue::from(
                    TensorRef::from_array_view(mask.view())
                        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?,
                ),
            ));
        }

        let mut session = self.session.lock().unwrap_or_else(|e| e.into_inner());
        let outputs = session.run(inputs).map_err(|e| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("PunctCapSeg inference failed: {e}"),
            )
        })?;

        let pre_tensor = outputs.get("pre_preds").ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                "Missing 'pre_preds' output in PunctCapSeg model",
            )
        })?;
        let post_tensor = outputs.get("post_preds").ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                "Missing 'post_preds' output in PunctCapSeg model",
            )
        })?;
        let cap_tensor = outputs.get("cap_preds").ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                "Missing 'cap_preds' output in PunctCapSeg model",
            )
        })?;

        let pre_indices = extract_index_sequence(
            pre_tensor,
            seq_len,
            "pre_preds",
            self.config.pre_labels.len(),
            self.config.pre_null_idx,
        )?;
        let post_indices = extract_index_sequence(
            post_tensor,
            seq_len,
            "post_preds",
            self.config.post_labels.len(),
            self.config.post_null_idx,
        )?;
        let (cap_dim, cap_flat) = extract_cap_masks(cap_tensor, seq_len)?;

        let mut out = Vec::with_capacity(token_ids.len());
        for i in 0..token_ids.len() {
            let pos = i + 1; // skip leading <s>
            let cap_start = pos * cap_dim;
            let cap_mask = if cap_dim > 0 && cap_start + cap_dim <= cap_flat.len() {
                cap_flat[cap_start..cap_start + cap_dim].to_vec()
            } else {
                Vec::new()
            };
            out.push(TokenPrediction {
                pre_label: pre_indices
                    .get(pos)
                    .copied()
                    .unwrap_or(self.config.pre_null_idx),
                post_label: post_indices
                    .get(pos)
                    .copied()
                    .unwrap_or(self.config.post_null_idx),
                cap_mask,
            });
        }
        Ok(out)
    }
}

fn extract_index_sequence(
    value: &ort::value::Value,
    seq_len: usize,
    name: &str,
    expected_classes: usize,
    default_idx: usize,
) -> Result<Vec<usize>, AsrPortError> {
    if let Ok((shape, data)) = value.try_extract_tensor::<i64>() {
        let dims: &[i64] = shape;
        if (dims.len() == 2 && dims[0] == 1 && dims[1] >= 0) || (dims.len() == 1 && dims[0] >= 0) {
            let steps = usize::try_from(*dims.last().unwrap()).map_err(|_| {
                AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("PunctCapSeg '{name}' step count overflows usize"),
                )
            })?;
            if data.len() < steps || steps < seq_len {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("PunctCapSeg '{name}' shape {dims:?} does not cover seq_len {seq_len}"),
                ));
            }
            let mut out = Vec::with_capacity(seq_len);
            for &v in data.iter().take(seq_len) {
                let idx = usize::try_from(v).map_err(|_| {
                    AsrPortError::new(
                        AsrPortErrorKind::Runtime,
                        format!("PunctCapSeg '{name}' prediction index {v} is negative"),
                    )
                })?;
                if idx >= expected_classes {
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::Runtime,
                        format!(
                            "PunctCapSeg '{name}' prediction index {idx} out of bounds for {expected_classes} labels"
                        ),
                    ));
                }
                out.push(idx);
            }
            return Ok(out);
        }
        return Err(AsrPortError::new(
            AsrPortErrorKind::Runtime,
            format!("Unexpected PunctCapSeg '{name}' i64 shape: {dims:?}"),
        ));
    }
    if let Ok((shape, data)) = value.try_extract_tensor::<i32>() {
        let dims: &[i64] = shape;
        if (dims.len() == 2 && dims[0] == 1 && dims[1] >= 0) || (dims.len() == 1 && dims[0] >= 0) {
            let steps = usize::try_from(*dims.last().unwrap()).map_err(|_| {
                AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("PunctCapSeg '{name}' step count overflows usize"),
                )
            })?;
            if data.len() < steps || steps < seq_len {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("PunctCapSeg '{name}' shape {dims:?} does not cover seq_len {seq_len}"),
                ));
            }
            let mut out = Vec::with_capacity(seq_len);
            for &v in data.iter().take(seq_len) {
                let idx = usize::try_from(v).map_err(|_| {
                    AsrPortError::new(
                        AsrPortErrorKind::Runtime,
                        format!("PunctCapSeg '{name}' prediction index {v} is negative"),
                    )
                })?;
                if idx >= expected_classes {
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::Runtime,
                        format!(
                            "PunctCapSeg '{name}' prediction index {idx} out of bounds for {expected_classes} labels"
                        ),
                    ));
                }
                out.push(idx);
            }
            return Ok(out);
        }
        return Err(AsrPortError::new(
            AsrPortErrorKind::Runtime,
            format!("Unexpected PunctCapSeg '{name}' i32 shape: {dims:?}"),
        ));
    }
    if let Ok((shape, data)) = value.try_extract_tensor::<f32>() {
        let dims: &[i64] = shape;
        if dims.len() == 3 && dims[0] == 1 && dims[1] >= 0 && dims[2] > 0 {
            let steps_total = usize::try_from(dims[1]).map_err(|_| {
                AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("PunctCapSeg '{name}' step count overflows usize"),
                )
            })?;
            let classes = usize::try_from(dims[2]).map_err(|_| {
                AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("PunctCapSeg '{name}' class count overflows usize"),
                )
            })?;
            if classes != expected_classes {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!(
                        "PunctCapSeg '{name}' class count {classes} does not match config label count {expected_classes}"
                    ),
                ));
            }
            let required = steps_total.checked_mul(classes).ok_or_else(|| {
                AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!("PunctCapSeg '{name}' element count overflows usize"),
                )
            })?;
            if data.len() < required || steps_total < seq_len {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    format!(
                        "PunctCapSeg '{name}' buffer len {} / shape {dims:?} insufficient for seq_len {seq_len}",
                        data.len()
                    ),
                ));
            }
            let mut out = Vec::with_capacity(seq_len);
            for t in 0..seq_len {
                let row_start = t.checked_mul(classes).ok_or_else(|| {
                    AsrPortError::new(AsrPortErrorKind::Runtime, "Index overflow")
                })?;
                let row = &data[row_start..row_start + classes];
                let best = row
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| v.is_finite())
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .map(|(idx, _)| idx)
                    .unwrap_or(default_idx);
                out.push(best);
            }
            return Ok(out);
        }
        return Err(AsrPortError::new(
            AsrPortErrorKind::Runtime,
            format!("Unexpected PunctCapSeg '{name}' f32 shape: {dims:?}"),
        ));
    }
    Err(AsrPortError::new(
        AsrPortErrorKind::Runtime,
        format!("Unsupported tensor type for PunctCapSeg output '{name}'"),
    ))
}

fn validate_cap_shape(
    dims: &[i64],
    data_len: usize,
    seq_len: usize,
) -> Result<usize, AsrPortError> {
    if dims.len() != 3 || dims[0] != 1 || dims[1] < 0 || dims[2] <= 0 {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Runtime,
            format!("Unexpected PunctCapSeg cap_preds shape: {dims:?}"),
        ));
    }
    let steps = usize::try_from(dims[1]).map_err(|_| {
        AsrPortError::new(
            AsrPortErrorKind::Runtime,
            "PunctCapSeg cap_preds step count overflows usize",
        )
    })?;
    let width = usize::try_from(dims[2]).map_err(|_| {
        AsrPortError::new(
            AsrPortErrorKind::Runtime,
            "PunctCapSeg cap_preds width overflows usize",
        )
    })?;
    let required = steps.checked_mul(width).ok_or_else(|| {
        AsrPortError::new(
            AsrPortErrorKind::Runtime,
            "PunctCapSeg cap_preds element count overflows usize",
        )
    })?;
    if steps < seq_len || data_len < required {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Runtime,
            format!(
                "PunctCapSeg cap_preds buffer len {data_len} / shape {dims:?} insufficient for seq_len {seq_len}"
            ),
        ));
    }
    Ok(width)
}

fn extract_cap_masks(
    value: &ort::value::Value,
    seq_len: usize,
) -> Result<(usize, Vec<bool>), AsrPortError> {
    if let Ok((shape, data)) = value.try_extract_tensor::<bool>() {
        let width = validate_cap_shape(shape, data.len(), seq_len)?;
        return Ok((width, data.to_vec()));
    }
    if let Ok((shape, data)) = value.try_extract_tensor::<i64>() {
        let width = validate_cap_shape(shape, data.len(), seq_len)?;
        return Ok((width, data.iter().map(|&v| v != 0).collect()));
    }
    if let Ok((shape, data)) = value.try_extract_tensor::<i32>() {
        let width = validate_cap_shape(shape, data.len(), seq_len)?;
        return Ok((width, data.iter().map(|&v| v != 0).collect()));
    }
    if let Ok((shape, data)) = value.try_extract_tensor::<u8>() {
        let width = validate_cap_shape(shape, data.len(), seq_len)?;
        return Ok((width, data.iter().map(|&v| v != 0).collect()));
    }
    if let Ok((shape, data)) = value.try_extract_tensor::<f32>() {
        let width = validate_cap_shape(shape, data.len(), seq_len)?;
        return Ok((
            width,
            data.iter().map(|&v| v.is_finite() && v > 0.5).collect(),
        ));
    }
    Err(AsrPortError::new(
        AsrPortErrorKind::Runtime,
        "Unsupported tensor type for PunctCapSeg output 'cap_preds'",
    ))
}

fn window_commit_bounds(
    start: usize,
    end: usize,
    total_len: usize,
    pred_len: usize,
    max_window: usize,
    stride: usize,
) -> (usize, usize) {
    let overlap = max_window.saturating_sub(stride);
    let left_overlap = overlap / 2;
    let right_overlap = overlap - left_overlap;
    let commit_start = if start == 0 { 0 } else { left_overlap };
    let commit_end = if end == total_len {
        pred_len
    } else {
        pred_len.saturating_sub(right_overlap)
    };
    (commit_start, commit_end)
}

impl PunctuationModel for PunctCapSegModel {
    fn punctuate(&self, text: &str) -> Result<String, AsrPortError> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(text.to_string());
        }

        let all_upper = is_all_uppercase_text(trimmed);
        let should_lowercase = self.lowercase_input || all_upper;
        let input_text = if should_lowercase {
            trimmed.to_lowercase()
        } else {
            trimmed.to_string()
        };
        let mut encoded = self.tokenizer.encode_pieces(&input_text);
        if encoded.is_empty() {
            return Ok(text.to_string());
        }
        if self.lowercase_input && !all_upper {
            restore_unk_casing_from_original(&mut encoded, trimmed, self.tokenizer.unk_id);
        }

        let token_ids: Vec<i64> = encoded.iter().map(|p| p.id).collect();
        let max_window = self.config.max_length.saturating_sub(2).max(2);
        let stride = (max_window / 4).saturating_mul(3).max(1);

        let mut merged = vec![
            TokenPrediction {
                pre_label: self.config.pre_null_idx,
                post_label: self.config.post_null_idx,
                cap_mask: Vec::new(),
            };
            token_ids.len()
        ];

        if token_ids.len() <= max_window {
            merged = self.predict_window(&token_ids)?;
        } else {
            let mut start = 0;
            while start < token_ids.len() {
                let end = (start + max_window).min(token_ids.len());
                let preds = self.predict_window(&token_ids[start..end])?;
                let (commit_start, commit_end) = window_commit_bounds(
                    start,
                    end,
                    token_ids.len(),
                    preds.len(),
                    max_window,
                    stride,
                );
                merged[(start + commit_start)..(start + commit_end)]
                    .clone_from_slice(&preds[commit_start..commit_end]);
                if end == token_ids.len() {
                    break;
                }
                start += stride;
            }
        }

        Ok(reconstruct_punct_cap_seg_with_context(
            &encoded,
            &merged,
            &self.config,
            Some(self.tokenizer.unk_id),
            !should_lowercase,
        ))
    }
}

fn detect_lowercase_vocab(
    sp_path: &Path,
    piece_to_id: &std::collections::HashMap<String, i64>,
) -> bool {
    if sp_path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.to_ascii_lowercase().contains("lowercase"))
    {
        return true;
    }
    let mut alpha_pieces = 0usize;
    let mut upper_pieces = 0usize;
    for piece in piece_to_id.keys() {
        let mut has_casable = false;
        let mut has_upper = false;
        for c in piece.chars() {
            if c.is_uppercase() {
                has_casable = true;
                has_upper = true;
                break;
            }
            if c.is_lowercase() {
                has_casable = true;
            }
        }
        if has_casable {
            alpha_pieces += 1;
            if has_upper {
                upper_pieces += 1;
            }
        }
    }
    alpha_pieces >= 100 && upper_pieces * 200 < alpha_pieces
}

fn is_all_uppercase_text(text: &str) -> bool {
    let mut has_upper = false;
    for ch in text.chars() {
        if ch.is_lowercase() {
            return false;
        }
        if ch.is_uppercase() {
            has_upper = true;
        }
    }
    has_upper
}

fn restore_unk_casing_from_original(encoded: &mut [EncodedPiece], original: &str, unk_id: i64) {
    let mut cursor = 0usize;
    let total = original.len();

    for piece in encoded.iter_mut() {
        if piece.is_byte_continuation {
            continue;
        }
        while cursor < total {
            let Some(ch) = original[cursor..].chars().next() else {
                break;
            };
            if ch.is_whitespace() {
                cursor += ch.len_utf8();
            } else {
                break;
            }
        }
        if piece.text.is_empty() {
            continue;
        }
        let start = cursor;
        let mut matched = true;
        let mut next_cursor = cursor;
        for p_ch in piece.text.chars() {
            let Some(o_ch) = original[next_cursor..].chars().next() else {
                matched = false;
                break;
            };
            let p_lower: String = p_ch.to_lowercase().collect();
            let o_lower: String = o_ch.to_lowercase().collect();
            if p_lower == o_lower {
                next_cursor += o_ch.len_utf8();
            } else {
                matched = false;
                break;
            }
        }
        if !matched {
            // Stop restoring if normalization changed character boundaries unexpectedly.
            break;
        }
        if piece.id == unk_id {
            piece.text = original[start..next_cursor].to_string();
        }
        cursor = next_cursor;
    }
}

fn compute_opening_quote_flags_for_pieces(encoded: &[EncodedPiece]) -> Vec<bool> {
    let mut flags = vec![false; encoded.len()];
    let mut double_open = false;
    let mut single_open = false;

    for (i, piece) in encoded.iter().enumerate() {
        if piece.is_byte_continuation || piece.text.is_empty() {
            continue;
        }
        let chars: Vec<char> = piece.text.chars().collect();
        for (idx, &ch) in chars.iter().enumerate() {
            let prev_char = if idx > 0 {
                Some(chars[idx - 1])
            } else if piece.starts_with_space {
                Some(' ')
            } else {
                encoded[..i]
                    .iter()
                    .rev()
                    .find_map(|p| p.text.chars().next_back())
            };
            let next_char = if idx + 1 < chars.len() {
                Some(chars[idx + 1])
            } else {
                encoded[i + 1..].iter().find_map(|p| p.text.chars().next())
            };
            let preceded_by_space = prev_char.is_none_or(char::is_whitespace);

            match ch {
                '"' => {
                    let is_open = if preceded_by_space {
                        true
                    } else {
                        !double_open
                    };
                    if idx == 0 {
                        flags[i] = is_open;
                    }
                    double_open = is_open;
                }
                '\'' => {
                    let prev_word = prev_char.is_some_and(char::is_alphanumeric);
                    let next_word = next_char.is_some_and(char::is_alphanumeric);
                    // Contraction apostrophe (e.g. "I'm") is neither opening nor closing.
                    if prev_word && next_word {
                        continue;
                    }
                    // Trailing possessive/clipped apostrophe when no single quote is open.
                    if prev_word && !next_word && !single_open {
                        continue;
                    }
                    let is_open = if preceded_by_space {
                        true
                    } else {
                        !single_open
                    };
                    if idx == 0 {
                        flags[i] = is_open;
                    }
                    single_open = is_open;
                }
                _ => {}
            }
        }
    }
    flags
}

fn is_ascii_closing_or_sentence_punct(ch: char) -> bool {
    matches!(ch, '.' | ',' | '?' | '!' | ';' | ':' | ')' | ']' | '}')
}

fn is_cjk_opening_bracket(ch: char) -> bool {
    matches!(
        ch,
        '（' | '［' | '｛' | '《' | '「' | '『' | '【' | '“' | '‘'
    )
}

fn is_closing_delimiter_char(ch: char) -> bool {
    matches!(
        ch,
        ')' | ']' | '}' | '）' | '］' | '｝' | '》' | '」' | '』' | '】' | '"' | '\'' | '”' | '’'
    )
}

fn is_sentence_post_punct_char(ch: char) -> bool {
    matches!(
        ch,
        '.' | ','
            | '?'
            | '!'
            | ';'
            | ':'
            | '。'
            | '，'
            | '？'
            | '！'
            | '、'
            | '；'
            | '：'
            | '؟'
            | '،'
            | '।'
            | '۔'
    )
}

#[cfg(test)]
fn reconstruct_punct_cap_seg(
    encoded: &[EncodedPiece],
    preds: &[TokenPrediction],
    config: &PunctCapSegConfig,
) -> String {
    reconstruct_punct_cap_seg_with_context(encoded, preds, config, None, false)
}

fn reconstruct_punct_cap_seg_with_context(
    encoded: &[EncodedPiece],
    preds: &[TokenPrediction],
    config: &PunctCapSegConfig,
    unk_id: Option<i64>,
    preserve_cased_partial: bool,
) -> String {
    let mut out = String::new();
    let opening_quotes = compute_opening_quote_flags_for_pieces(encoded);

    for (i, piece) in encoded.iter().enumerate() {
        let pred = &preds[i];
        let starts_with_space = piece.starts_with_space;
        let bare = piece.text.as_str();

        let pre = if piece.is_byte_continuation {
            None
        } else {
            config
                .pre_labels
                .get(pred.pre_label)
                .map(String::as_str)
                .filter(|&l| l != "<NULL>")
        };
        let post_raw = config
            .post_labels
            .get(pred.post_label)
            .map(String::as_str)
            .filter(|&l| l != "<NULL>");
        let is_acronym = post_raw == Some("<ACRONYM>");
        let post = post_raw.filter(|&l| l != "<ACRONYM>");

        // Apply SentencePiece word-boundary space; preserve spaces for Hangul/Korean.
        if starts_with_space && !out.is_empty() {
            let prev_char = out.chars().next_back();
            let next_char = pre
                .and_then(|s| s.chars().next())
                .or_else(|| bare.chars().next())
                .or_else(|| {
                    encoded[i + 1..]
                        .iter()
                        .enumerate()
                        .find_map(|(offset, next_piece)| {
                            let next_pre = if next_piece.is_byte_continuation {
                                None
                            } else {
                                config
                                    .pre_labels
                                    .get(preds[i + 1 + offset].pre_label)
                                    .map(String::as_str)
                                    .filter(|&l| l != "<NULL>")
                            };
                            next_pre
                                .and_then(|s| s.chars().next())
                                .or_else(|| next_piece.text.chars().next())
                        })
                });
            let skip_space = match (prev_char, next_char) {
                (Some(p), _) if p.is_whitespace() => true,
                (Some(p), Some(n))
                    if is_cjk_ideograph_or_kana(p) && is_cjk_ideograph_or_kana(n) =>
                {
                    true
                }
                (Some(p), Some(n))
                    if is_cjk_ideograph_or_kana(p) && is_ascii_closing_or_sentence_punct(n) =>
                {
                    true
                }
                (Some(p), _) if is_cjk_punctuation(p) => true,
                (Some(p), Some(n)) if is_cjk_punctuation(n) => {
                    !(is_cjk_opening_bracket(n) && !is_cjk_ideograph_or_kana(p))
                }
                (_, Some(n)) if is_cjk_punctuation(n) => true,
                _ => false,
            };
            if !skip_space {
                out.push(' ');
            }
        }

        let next_non_empty = encoded[i + 1..]
            .iter()
            .enumerate()
            .find(|(_, n)| !n.text.is_empty());
        let next_non_empty_text = next_non_empty.map(|(_, n)| n.text.as_str());

        if let Some(pre_mark) = pre
            && !out.ends_with(pre_mark)
            && !bare.starts_with(pre_mark)
            && !(bare.is_empty() && next_non_empty_text.is_some_and(|t| t.starts_with(pre_mark)))
        {
            out.push_str(pre_mark);
        }

        // Apply per-character truecasing. For `<ACRONYM>` (`1-800-BAD-CODE/punctuators`),
        // insert periods after each alphanumeric character while respecting `cap_mask`.
        // `cap_preds` aligns with raw SentencePiece piece chars including leading `▁`.
        let cap_offset = usize::from(piece.raw_has_metaspace);
        let is_unk = unk_id.is_some_and(|id| piece.id == id);
        let bare_char_count = bare.chars().count();
        let allow_lowercase = !is_unk
            && !(preserve_cased_partial && pred.cap_mask.len() < bare_char_count + cap_offset);
        let last_alnum_idx = bare
            .chars()
            .enumerate()
            .filter(|(_, c)| c.is_alphanumeric())
            .map(|(idx, _)| idx)
            .last();
        let next_starts_with_period = next_non_empty_text.is_some_and(|t| t.starts_with('.'));
        for (char_idx, ch) in bare.chars().enumerate() {
            match pred.cap_mask.get(char_idx + cap_offset).copied() {
                Some(true) if !is_cjk_ideograph_or_kana(ch) && !is_unk => {
                    for up in ch.to_uppercase() {
                        out.push(up);
                    }
                }
                Some(false) if allow_lowercase && !is_cjk_ideograph_or_kana(ch) => {
                    for lo in ch.to_lowercase() {
                        out.push(lo);
                    }
                }
                _ => out.push(ch),
            }
            if is_acronym
                && ch.is_alphanumeric()
                && !(next_starts_with_period && last_alnum_idx == Some(char_idx))
            {
                out.push('.');
            }
        }

        let next_starts_with_punct = next_non_empty.is_some_and(|(offset, n)| {
            let next_idx = i + 1 + offset;
            let is_open_quote = opening_quotes.get(next_idx).copied().unwrap_or(false);
            !is_open_quote
                && n.text
                    .chars()
                    .next()
                    .is_some_and(|c| is_sentence_post_punct_char(c) || is_closing_delimiter_char(c))
        });
        let trailing_is_space_or_punct = out
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || is_sentence_post_punct_char(c));

        if let Some(post_mark) = post
            && !(bare.is_empty() && !piece.is_byte_continuation)
            && !trailing_is_space_or_punct
            && !out.ends_with(post_mark)
            && !next_starts_with_punct
            && !encoded.get(i + 1).is_some_and(|n| n.is_byte_continuation)
        {
            out.push_str(post_mark);
        }
    }

    out.trim().to_string()
}

fn default_max_length() -> usize {
    128
}

#[derive(serde::Deserialize)]
struct RawPunctCapSegConfig {
    #[serde(default = "default_max_length")]
    max_length: usize,
    pre_labels: Vec<String>,
    post_labels: Vec<String>,
}

fn parse_punct_cap_seg_yaml(
    content: &str,
    source: &Path,
) -> Result<PunctCapSegConfig, AsrPortError> {
    let raw: RawPunctCapSegConfig = serde_saphyr::from_str(content).map_err(|err| {
        AsrPortError::new(
            AsrPortErrorKind::Model,
            format!(
                "Failed to parse PunctCapSeg config {}: {err}",
                source.display()
            ),
        )
    })?;
    if !(4..=MAX_PUNCT_CAP_SEG_LENGTH).contains(&raw.max_length) {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            format!(
                "max_length {} must be in 4..={MAX_PUNCT_CAP_SEG_LENGTH} in PunctCapSeg config {}",
                raw.max_length,
                source.display()
            ),
        ));
    }
    if raw.pre_labels.is_empty() || raw.post_labels.is_empty() {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            format!(
                "Failed to parse pre_labels/post_labels from PunctCapSeg config {}",
                source.display()
            ),
        ));
    }
    let pre_null_idx = raw
        .pre_labels
        .iter()
        .position(|l| l == "<NULL>")
        .unwrap_or(0);
    let post_null_idx = raw
        .post_labels
        .iter()
        .position(|l| l == "<NULL>")
        .unwrap_or(0);
    Ok(PunctCapSegConfig {
        max_length: raw.max_length,
        pre_labels: raw.pre_labels,
        post_labels: raw.post_labels,
        pre_null_idx,
        post_null_idx,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_punct_cap_seg_yaml_config() {
        let yaml = r#"
max_length: 256

pre_labels: [
  "<NULL>",
  "¿",
]

post_labels: [
  "<NULL>",
  "<ACRONYM>",
  ".",
  ",",
  "?",
  "。",
  "，",
]
"#;
        let cfg = parse_punct_cap_seg_yaml(yaml, Path::new("config.yaml")).unwrap();
        assert_eq!(cfg.max_length, 256);
        assert_eq!(cfg.pre_labels, vec!["<NULL>", "¿"]);
        assert_eq!(
            cfg.post_labels,
            vec!["<NULL>", "<ACRONYM>", ".", ",", "?", "。", "，"]
        );
    }

    #[test]
    fn reconstructs_multilingual_truecase_and_cjk_punctuation() {
        let cfg = PunctCapSegConfig {
            max_length: 128,
            pre_labels: vec!["<NULL>".into(), "¿".into()],
            post_labels: vec![
                "<NULL>".into(),
                "<ACRONYM>".into(),
                ".".into(),
                ",".into(),
                "？".into(),
                "。".into(),
            ],
            pre_null_idx: 0,
            post_null_idx: 0,
        };
        let ep = |id: i64, text: &str, starts_with_space: bool| EncodedPiece {
            id,
            text: text.into(),
            starts_with_space,
            raw_has_metaspace: starts_with_space,
            is_byte_continuation: false,
        };
        let encoded = vec![ep(10, "hello", true), ep(11, "us", true)];
        let preds = vec![
            TokenPrediction {
                pre_label: 0,
                post_label: 3,
                // index 0 corresponds to leading `▁`, index 1 to 'h'
                cap_mask: vec![false, true, false, false, false, false],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 1, // <ACRONYM>
                cap_mask: vec![false, true, true],
            },
        ];
        assert_eq!(
            reconstruct_punct_cap_seg(&encoded, &preds, &cfg),
            "Hello, U.S."
        );

        // CJK (Japanese/Chinese) omits extraneous spaces between ideograph/kana pieces
        let ja = vec![
            ep(20, "今日", true),
            ep(21, "は", true),
            ep(22, "晴れ", true),
        ];
        let ja_preds = vec![
            TokenPrediction {
                pre_label: 0,
                post_label: 0,
                cap_mask: vec![],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 0,
                cap_mask: vec![],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 5,
                cap_mask: vec![],
            },
        ];
        assert_eq!(
            reconstruct_punct_cap_seg(&ja, &ja_preds, &cfg),
            "今日は晴れ。"
        );

        // Korean (Hangul) preserves word spaces
        let ko = vec![
            ep(30, "안녕하세요", true),
            ep(31, "오늘", true),
            ep(32, "날씨가", true),
            ep(33, "좋네요", true),
        ];
        let ko_preds = vec![
            TokenPrediction {
                pre_label: 0,
                post_label: 0,
                cap_mask: vec![],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 0,
                cap_mask: vec![],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 0,
                cap_mask: vec![],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 2,
                cap_mask: vec![],
            },
        ];
        assert_eq!(
            reconstruct_punct_cap_seg(&ko, &ko_preds, &cfg),
            "안녕하세요 오늘 날씨가 좋네요."
        );
    }

    #[test]
    fn yaml_parser_handles_unquoted_flow_unicode_escapes_and_multiline_colon_lists() {
        let yaml = r##"
max_length: 256 # model limit
pre_labels:
  - "<NULL>"
  - "¿"
  - "#"
post_labels:
  ["<NULL>", ., "\u3002", ":", '''']
"##;
        let cfg = parse_punct_cap_seg_yaml(yaml, Path::new("config.yaml")).unwrap();
        assert_eq!(cfg.max_length, 256);
        assert_eq!(cfg.pre_labels, vec!["<NULL>", "¿", "#"]);
        assert_eq!(cfg.post_labels, vec!["<NULL>", ".", "。", ":", "'"]);

        let too_small = "max_length: 2\npre_labels: [\"<NULL>\"]\npost_labels: [\"<NULL>\"]\n";
        assert!(parse_punct_cap_seg_yaml(too_small, Path::new("config.yaml")).is_err());

        // Comment-only config must not pass `can_handle`
        let root = std::env::temp_dir().join(format!(
            "sona-punct-cap-seg-comment-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("model.onnx"), b"stub").unwrap();
        std::fs::write(root.join("sp.model"), b"stub").unwrap();
        std::fs::write(root.join("config.yaml"), b"# pre_labels:\n# post_labels:\n").unwrap();
        assert!(!PunctCapSegOnnxEngine.can_handle(&root));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn lowercase_vocab_heuristic_preserves_non_english_cased_vocab() {
        let mut pieces = std::collections::HashMap::new();
        for i in 0..120 {
            pieces.insert(format!("\u{2581}Слово{i}"), i as i64);
        }
        assert!(!detect_lowercase_vocab(Path::new("sp.model"), &pieces));
    }

    #[test]
    fn can_handle_supports_nested_onnx_subdirectory() {
        let root = std::env::temp_dir().join(format!(
            "sona-punct-cap-seg-nested-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("onnx")).unwrap();
        let nested = root.join("onnx").join("model_q8.onnx");
        std::fs::write(&nested, b"stub").unwrap();
        std::fs::write(root.join("sp.model"), b"stub").unwrap();
        std::fs::write(
            root.join("config.yaml"),
            b"pre_labels: [\"<NULL>\"]\npost_labels: [\"<NULL>\"]\n",
        )
        .unwrap();
        assert!(PunctCapSegOnnxEngine.can_handle(&root));
        assert!(PunctCapSegOnnxEngine.can_handle(&nested));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn window_commit_bounds_avoids_gap_and_overlap_on_odd_overlap() {
        let total = 25usize;
        let max_window = 11usize;
        let stride = 8usize; // overlap = 3 (odd: left=1, right=2)
        let mut covered = vec![0usize; total];
        let mut start = 0usize;
        loop {
            let end = (start + max_window).min(total);
            let (cs, ce) = window_commit_bounds(start, end, total, end - start, max_window, stride);
            for slot in &mut covered[(start + cs)..(start + ce)] {
                *slot += 1;
            }
            if end == total {
                break;
            }
            start += stride;
        }
        assert!(covered.iter().all(|&c| c == 1), "coverage={covered:?}");
    }

    #[test]
    fn rejects_excessive_max_length_in_yaml() {
        let yaml = r#"
max_length: 10000000000000000000
pre_labels: ["<NULL>"]
post_labels: ["<NULL>"]
"#;
        assert!(parse_punct_cap_seg_yaml(yaml, Path::new("config.yaml")).is_err());
    }

    #[test]
    fn standalone_space_piece_before_cjk_omits_spurious_space() {
        let cfg = PunctCapSegConfig {
            max_length: 128,
            pre_labels: vec!["<NULL>".into()],
            post_labels: vec!["<NULL>".into(), "。".into()],
            pre_null_idx: 0,
            post_null_idx: 0,
        };
        let encoded = vec![
            EncodedPiece {
                id: 1,
                text: "你好".into(),
                starts_with_space: true,
                raw_has_metaspace: true,
                is_byte_continuation: false,
            },
            EncodedPiece {
                id: 2,
                text: "".into(),
                starts_with_space: true,
                raw_has_metaspace: true,
                is_byte_continuation: false,
            },
            EncodedPiece {
                id: 3,
                text: "世".into(),
                starts_with_space: false,
                raw_has_metaspace: false,
                is_byte_continuation: false,
            },
            EncodedPiece {
                id: 4,
                text: "界".into(),
                starts_with_space: false,
                raw_has_metaspace: false,
                is_byte_continuation: false,
            },
        ];
        let preds = vec![
            TokenPrediction {
                pre_label: 0,
                post_label: 0,
                cap_mask: vec![],
            };
            4
        ];
        assert_eq!(
            reconstruct_punct_cap_seg(&encoded, &preds, &cfg),
            "你好世界"
        );
    }

    #[test]
    fn truecases_uppercase_dedups_existing_punct_and_suppresses_post_on_standalone_space() {
        let cfg = PunctCapSegConfig {
            max_length: 128,
            pre_labels: vec!["<NULL>".into(), "¿".into()],
            post_labels: vec!["<NULL>".into(), ",".into(), ".".into(), "?".into()],
            pre_null_idx: 0,
            post_null_idx: 0,
        };
        let ep = |id: i64, text: &str, space: bool| EncodedPiece {
            id,
            text: text.into(),
            starts_with_space: space,
            raw_has_metaspace: space,
            is_byte_continuation: false,
        };

        // Explicit cap_mask=false lowercases uppercase input characters.
        assert!(is_all_uppercase_text("HELLO FRIEND"));
        assert!(!is_all_uppercase_text("Hello friend"));
        let upper = vec![ep(1, "HELLO", true), ep(2, "WORLD", true)];
        let upper_preds = vec![
            TokenPrediction {
                pre_label: 0,
                post_label: 1,
                cap_mask: vec![false, true, false, false, false, false],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 2,
                cap_mask: vec![false, false, false, false, false, false],
            },
        ];
        assert_eq!(
            reconstruct_punct_cap_seg(&upper, &upper_preds, &cfg),
            "Hello, world."
        );

        // Already-punctuated input must not duplicate pre or post punctuation.
        let already_punct = vec![ep(1, "¿", true), ep(2, "hola", false), ep(3, "?", false)];
        let dup_preds = vec![
            TokenPrediction {
                pre_label: 1,
                post_label: 0,
                cap_mask: vec![],
            },
            TokenPrediction {
                pre_label: 1,
                post_label: 3,
                cap_mask: vec![true, false, false, false],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 3,
                cap_mask: vec![],
            },
        ];
        assert_eq!(
            reconstruct_punct_cap_seg(&already_punct, &dup_preds, &cfg),
            "¿Hola?"
        );

        // Standalone ▁ piece predicting post_label must not emit "Hello ,world".
        let standalone_space = vec![ep(1, "hello", true), ep(2, "", true), ep(3, "world", false)];
        let space_preds = vec![
            TokenPrediction {
                pre_label: 0,
                post_label: 0,
                cap_mask: vec![false, true, false, false, false, false],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 1,
                cap_mask: vec![],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 2,
                cap_mask: vec![false, false, false, false, false],
            },
        ];
        assert_eq!(
            reconstruct_punct_cap_seg(&standalone_space, &space_preds, &cfg),
            "Hello world."
        );

        // Standalone ▁ before existing punctuation must still suppress duplicate post/pre marks.
        let spaced_q = vec![ep(1, "hello", true), ep(2, "", true), ep(3, "?", false)];
        let spaced_q_preds = vec![
            TokenPrediction {
                pre_label: 0,
                post_label: 3,
                cap_mask: vec![false, true, false, false, false, false],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 0,
                cap_mask: vec![],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 3,
                cap_mask: vec![],
            },
        ];
        assert_eq!(
            reconstruct_punct_cap_seg(&spaced_q, &spaced_q_preds, &cfg),
            "Hello ?"
        );

        let spaced_pre = vec![ep(1, "", true), ep(2, "¿", false), ep(3, "hola", false)];
        let spaced_pre_preds = vec![
            TokenPrediction {
                pre_label: 1,
                post_label: 0,
                cap_mask: vec![],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 0,
                cap_mask: vec![],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 3,
                cap_mask: vec![true, false, false, false],
            },
        ];
        assert_eq!(
            reconstruct_punct_cap_seg(&spaced_pre, &spaced_pre_preds, &cfg),
            "¿Hola?"
        );

        // `<unk>` tokens keep original casing even when cap_mask predicts false.
        let unk_piece = vec![EncodedPiece {
            id: 0,
            text: "OpenAI".into(),
            starts_with_space: true,
            raw_has_metaspace: false,
            is_byte_continuation: false,
        }];
        let unk_preds = vec![TokenPrediction {
            pre_label: 0,
            post_label: 2,
            cap_mask: vec![false; 6],
        }];
        assert_eq!(
            reconstruct_punct_cap_seg_with_context(&unk_piece, &unk_preds, &cfg, Some(0), true),
            "OpenAI."
        );
    }

    #[test]
    fn lowercase_vocab_heuristic_ignores_caseless_cjk_majority() {
        let mut pieces = std::collections::HashMap::new();
        for i in 0..500 {
            pieces.insert(format!("词{i}"), i as i64);
        }
        pieces.insert("\u{2581}OpenAI".into(), 1000);
        pieces.insert("\u{2581}Rust".into(), 1001);
        assert!(!detect_lowercase_vocab(Path::new("sp.model"), &pieces));
    }

    #[test]
    fn closing_delimiter_blocks_inserted_post_punct_inside_brackets() {
        let cfg = PunctCapSegConfig {
            max_length: 128,
            pre_labels: vec!["<NULL>".into()],
            post_labels: vec!["<NULL>".into(), ",".into(), ".".into()],
            pre_null_idx: 0,
            post_null_idx: 0,
        };
        let pieces = vec![
            EncodedPiece {
                id: 1,
                text: "(".into(),
                starts_with_space: true,
                raw_has_metaspace: true,
                is_byte_continuation: false,
            },
            EncodedPiece {
                id: 2,
                text: "hello".into(),
                starts_with_space: false,
                raw_has_metaspace: false,
                is_byte_continuation: false,
            },
            EncodedPiece {
                id: 3,
                text: ")".into(),
                starts_with_space: false,
                raw_has_metaspace: false,
                is_byte_continuation: false,
            },
        ];
        let preds = vec![
            TokenPrediction {
                pre_label: 0,
                post_label: 0,
                cap_mask: vec![false],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 1,
                cap_mask: vec![false; 5],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 2,
                cap_mask: vec![false],
            },
        ];
        assert_eq!(reconstruct_punct_cap_seg(&pieces, &preds, &cfg), "(hello).");
    }

    #[test]
    fn opening_straight_quotes_do_not_suppress_preceding_punctuation() {
        let cfg = PunctCapSegConfig {
            max_length: 128,
            pre_labels: vec!["<NULL>".into()],
            post_labels: vec!["<NULL>".into(), ",".into(), ".".into()],
            pre_null_idx: 0,
            post_null_idx: 0,
        };
        let pieces = vec![
            EncodedPiece {
                id: 1,
                text: "He".into(),
                starts_with_space: false,
                raw_has_metaspace: false,
                is_byte_continuation: false,
            },
            EncodedPiece {
                id: 2,
                text: "said".into(),
                starts_with_space: true,
                raw_has_metaspace: true,
                is_byte_continuation: false,
            },
            EncodedPiece {
                id: 3,
                text: "\"hi\"".into(),
                starts_with_space: true,
                raw_has_metaspace: true,
                is_byte_continuation: false,
            },
        ];
        let preds = vec![
            TokenPrediction {
                pre_label: 0,
                post_label: 0,
                cap_mask: vec![true, false],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 1,
                cap_mask: vec![false; 5],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 2,
                cap_mask: vec![false; 5],
            },
        ];
        assert_eq!(
            reconstruct_punct_cap_seg(&pieces, &preds, &cfg),
            "He said, \"hi\"."
        );
    }

    #[test]
    fn restore_unk_casing_and_acronym_and_spacing_edge_cases() {
        let mut pieces = vec![
            EncodedPiece {
                id: 10,
                text: "hello".into(),
                starts_with_space: false,
                raw_has_metaspace: false,
                is_byte_continuation: false,
            },
            EncodedPiece {
                id: 0,
                text: "openai".into(),
                starts_with_space: true,
                raw_has_metaspace: true,
                is_byte_continuation: false,
            },
        ];
        restore_unk_casing_from_original(&mut pieces, "hello OpenAI", 0);
        assert_eq!(pieces[1].text, "OpenAI");

        let cfg = PunctCapSegConfig {
            max_length: 128,
            pre_labels: vec!["<NULL>".into()],
            post_labels: vec!["<NULL>".into(), "<ACRONYM>".into()],
            pre_null_idx: 0,
            post_null_idx: 0,
        };
        let acr_pieces = vec![
            EncodedPiece {
                id: 1,
                text: "us".into(),
                starts_with_space: false,
                raw_has_metaspace: false,
                is_byte_continuation: false,
            },
            EncodedPiece {
                id: 2,
                text: ".".into(),
                starts_with_space: false,
                raw_has_metaspace: false,
                is_byte_continuation: false,
            },
        ];
        let acr_preds = vec![
            TokenPrediction {
                pre_label: 0,
                post_label: 1,
                cap_mask: vec![true, true],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 0,
                cap_mask: vec![false],
            },
        ];
        assert_eq!(
            reconstruct_punct_cap_seg(&acr_pieces, &acr_preds, &cfg),
            "U.S."
        );

        let spacing_cfg = PunctCapSegConfig {
            max_length: 128,
            pre_labels: vec!["<NULL>".into()],
            post_labels: vec!["<NULL>".into()],
            pre_null_idx: 0,
            post_null_idx: 0,
        };
        let ja_q = vec![
            EncodedPiece {
                id: 1,
                text: "今日は".into(),
                starts_with_space: false,
                raw_has_metaspace: false,
                is_byte_continuation: false,
            },
            EncodedPiece {
                id: 2,
                text: "?".into(),
                starts_with_space: true,
                raw_has_metaspace: true,
                is_byte_continuation: false,
            },
        ];
        let ja_preds = vec![
            TokenPrediction {
                pre_label: 0,
                post_label: 0,
                cap_mask: vec![],
            },
            TokenPrediction {
                pre_label: 0,
                post_label: 0,
                cap_mask: vec![],
            },
        ];
        assert_eq!(
            reconstruct_punct_cap_seg(&ja_q, &ja_preds, &spacing_cfg),
            "今日は?"
        );

        let en_cjk_bracket = vec![
            EncodedPiece {
                id: 1,
                text: "hello".into(),
                starts_with_space: false,
                raw_has_metaspace: false,
                is_byte_continuation: false,
            },
            EncodedPiece {
                id: 2,
                text: "「world」".into(),
                starts_with_space: true,
                raw_has_metaspace: true,
                is_byte_continuation: false,
            },
        ];
        assert_eq!(
            reconstruct_punct_cap_seg(&en_cjk_bracket, &ja_preds, &spacing_cfg),
            "hello 「world」"
        );
    }
}
