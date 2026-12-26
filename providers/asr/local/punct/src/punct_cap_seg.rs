//! Native ONNX Runtime engine for multilingual `PunctCapSeg` punctuation,
//! true-casing, and sentence-boundary models (`pcs-47lang` & `xlm-roberta` 47-lang).

use crate::ort_runtime::create_session;
use crate::sentencepiece::SentencePieceModel;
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
}

fn resolve_bundle_dir(model_path: &Path) -> Option<PathBuf> {
    let dir = if model_path.is_dir() {
        model_path
    } else {
        model_path.parent()?
    };
    let has_bundle = |d: &Path| {
        let config_path = d.join("config.yaml");
        if !config_path.is_file() {
            return false;
        }
        std::fs::read_to_string(&config_path)
            .ok()
            .is_some_and(|t| t.contains("pre_labels:") && t.contains("post_labels:"))
    };
    if has_bundle(dir) {
        return Some(dir.to_path_buf());
    }
    if model_path.is_file()
        && dir.file_name().and_then(|n| n.to_str()) == Some("onnx")
        && let Some(parent) = dir.parent()
        && has_bundle(parent)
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
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "model"))
        .collect();
    sp_models.sort();
    let sp_model = sp_models.into_iter().next()?;

    let onnx_path = if model_path.is_file() && model_path.extension().is_some_and(|e| e == "onnx") {
        model_path.to_path_buf()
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

impl PunctCapSegModel {
    pub fn load(
        onnx_path: &Path,
        sp_path: &Path,
        config_path: &Path,
        num_threads: i32,
    ) -> Result<Self, AsrPortError> {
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
        let lowercase_input = sp_path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.to_ascii_lowercase().contains("lowercase"))
            || ["\u{2581}The", "\u{2581}In", "\u{2581}A", "\u{2581}I"]
                .iter()
                .all(|tok| !tokenizer.piece_to_id.contains_key(*tok));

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

        let pre_indices = extract_index_sequence(pre_tensor, seq_len, "pre_preds")?;
        let post_indices = extract_index_sequence(post_tensor, seq_len, "post_preds")?;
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
                pre_label: pre_indices.get(pos).copied().unwrap_or(0),
                post_label: post_indices.get(pos).copied().unwrap_or(0),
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
            return Ok(data
                .iter()
                .take(seq_len)
                .map(|&v| v.max(0) as usize)
                .collect());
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
            return Ok(data
                .iter()
                .take(seq_len)
                .map(|&v| v.max(0) as usize)
                .collect());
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
                    .unwrap_or(0);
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

        let input_text = if self.lowercase_input {
            trimmed.to_lowercase()
        } else {
            trimmed.to_string()
        };
        let encoded = self.tokenizer.encode_with_pieces(&input_text);
        if encoded.is_empty() {
            return Ok(text.to_string());
        }

        let token_ids: Vec<i64> = encoded.iter().map(|(id, _)| *id).collect();
        let max_window = self.config.max_length.saturating_sub(2).max(2);
        let stride = (max_window * 3 / 4).max(1);

        let mut merged = vec![
            TokenPrediction {
                pre_label: 0,
                post_label: 0,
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

        Ok(reconstruct_punct_cap_seg(&encoded, &merged, &self.config))
    }
}

fn reconstruct_punct_cap_seg(
    encoded: &[(i64, String)],
    preds: &[TokenPrediction],
    config: &PunctCapSegConfig,
) -> String {
    let mut out = String::new();

    for (i, (_, piece)) in encoded.iter().enumerate() {
        let pred = &preds[i];
        let starts_with_space = piece.starts_with('\u{2581}');
        let bare = piece.strip_prefix('\u{2581}').unwrap_or(piece.as_str());

        let pre = config
            .pre_labels
            .get(pred.pre_label)
            .map(String::as_str)
            .filter(|&l| l != "<NULL>");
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
                .or_else(|| bare.chars().next());
            let skip_space = match (prev_char, next_char) {
                (Some(p), _) if p.is_whitespace() => true,
                (Some(p), Some(n))
                    if is_cjk_ideograph_or_kana(p) && is_cjk_ideograph_or_kana(n) =>
                {
                    true
                }
                (Some(p), _) if is_cjk_punctuation(p) => true,
                (_, Some(n)) if is_cjk_punctuation(n) => true,
                _ => false,
            };
            if !skip_space {
                out.push(' ');
            }
        }

        if let Some(pre_mark) = pre {
            out.push_str(pre_mark);
        }

        // Apply per-character truecasing. For `<ACRONYM>` (`1-800-BAD-CODE/punctuators`),
        // insert periods after each alphanumeric character while respecting `cap_mask`.
        // `cap_preds` aligns with raw SentencePiece piece chars including leading `▁`.
        let cap_offset = usize::from(starts_with_space);
        for (char_idx, ch) in bare.chars().enumerate() {
            let should_upper = pred
                .cap_mask
                .get(char_idx + cap_offset)
                .copied()
                .unwrap_or(false);
            if should_upper && !is_cjk_ideograph_or_kana(ch) {
                for up in ch.to_uppercase() {
                    out.push(up);
                }
            } else {
                out.push(ch);
            }
            if is_acronym && ch.is_alphanumeric() {
                out.push('.');
            }
        }

        if let Some(post_mark) = post {
            // Avoid emitting post-punctuation before any text or duplicating a trailing mark
            if !out.is_empty() && !out.ends_with(post_mark) {
                out.push_str(post_mark);
            }
        }
    }

    out.trim().to_string()
}

fn strip_yaml_comment(line: &str) -> &str {
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    let mut chars = line.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if let Some(q) = in_quote {
            if q == '"' && escaped {
                escaped = false;
            } else if q == '"' && ch == '\\' {
                escaped = true;
            } else if ch == q {
                if q == '\'' && chars.peek().is_some_and(|&(_, next)| next == '\'') {
                    let _ = chars.next();
                } else {
                    in_quote = None;
                }
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
        } else if ch == '#' {
            return line[..idx].trim_end();
        }
    }
    line
}

fn parse_punct_cap_seg_yaml(
    content: &str,
    source: &Path,
) -> Result<PunctCapSegConfig, AsrPortError> {
    let mut max_length = 128usize;
    let mut pre_labels = Vec::new();
    let mut post_labels = Vec::new();

    #[derive(Clone, Copy)]
    enum Section {
        None,
        Pre,
        Post,
    }
    let mut section = Section::None;

    for raw_line in content.lines() {
        let line = strip_yaml_comment(raw_line.trim()).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("max_length:") {
            section = Section::None;
            let val = rest.trim().parse::<usize>().map_err(|err| {
                AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!(
                        "Invalid max_length '{rest}' in PunctCapSeg config {}: {err}",
                        source.display()
                    ),
                )
            })?;
            if val < 4 {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!(
                        "max_length {val} must be >= 4 in PunctCapSeg config {}",
                        source.display()
                    ),
                ));
            }
            max_length = val;
            continue;
        }
        if let Some(rest) = line.strip_prefix("pre_labels:") {
            section = Section::Pre;
            let closed = extract_yaml_items(rest, &mut pre_labels);
            if closed {
                section = Section::None;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("post_labels:") {
            section = Section::Post;
            let closed = extract_yaml_items(rest, &mut post_labels);
            if closed {
                section = Section::None;
            }
            continue;
        }

        let is_quoted_or_list = line.starts_with('"')
            || line.starts_with('\'')
            || line.starts_with('-')
            || line.starts_with(']');
        if !is_quoted_or_list && (line.ends_with(':') || line.contains(':')) {
            section = Section::None;
            continue;
        }

        match section {
            Section::Pre => {
                if extract_yaml_items(line, &mut pre_labels) {
                    section = Section::None;
                }
            }
            Section::Post => {
                if extract_yaml_items(line, &mut post_labels) {
                    section = Section::None;
                }
            }
            Section::None => {}
        }
    }

    if pre_labels.is_empty() || post_labels.is_empty() {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            format!(
                "Failed to parse pre_labels/post_labels from PunctCapSeg config {}",
                source.display()
            ),
        ));
    }

    Ok(PunctCapSegConfig {
        max_length,
        pre_labels,
        post_labels,
    })
}

/// Parses quoted or unquoted YAML sequence items from a line, returning `true`
/// if an unquoted flow-sequence closing bracket `]` was encountered.
fn extract_yaml_items(line: &str, out: &mut Vec<String>) -> bool {
    let stripped = line.trim();
    if let Some(block_item) = stripped.strip_prefix("- ") {
        let val = block_item.trim();
        if val.starts_with('"') || val.starts_with('\'') {
            return extract_quoted_or_close(val, out);
        }
        if !val.is_empty() {
            out.push(val.to_string());
        }
        return false;
    }
    extract_quoted_or_close(stripped, out)
}

fn extract_quoted_or_close(line: &str, out: &mut Vec<String>) -> bool {
    let mut chars = line.chars().peekable();
    let mut closed = false;
    while let Some(ch) = chars.next() {
        if ch == '"' || ch == '\'' {
            let quote = ch;
            let mut item = String::new();
            while let Some(c) = chars.next() {
                if quote == '"' && c == '\\' {
                    if let Some(escaped) = chars.next() {
                        item.push(escaped);
                    }
                } else if quote == '\'' && c == '\'' && chars.peek().copied() == Some('\'') {
                    let _ = chars.next();
                    item.push('\'');
                } else if c == quote {
                    break;
                } else {
                    item.push(c);
                }
            }
            out.push(item);
        } else if ch == ']' {
            closed = true;
            break;
        }
    }
    closed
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
        };
        let encoded = vec![(10, "\u{2581}hello".into()), (11, "\u{2581}us".into())];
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
            (20, "\u{2581}今日".into()),
            (21, "\u{2581}は".into()),
            (22, "\u{2581}晴れ".into()),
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
            (30, "\u{2581}안녕하세요".into()),
            (31, "\u{2581}오늘".into()),
            (32, "\u{2581}날씨가".into()),
            (33, "\u{2581}좋네요".into()),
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
    fn yaml_parser_handles_single_quoted_colon_inline_comments_and_escaped_quotes() {
        let yaml = r#"
max_length: 256 # model limit
pre_labels: [
  '<NULL>',
  '¿',
] # end pre ]
post_labels: [
  '<NULL>',
  ':',
  '''',
  '.',
]
"#;
        let cfg = parse_punct_cap_seg_yaml(yaml, Path::new("config.yaml")).unwrap();
        assert_eq!(cfg.max_length, 256);
        assert_eq!(cfg.pre_labels, vec!["<NULL>", "¿"]);
        assert_eq!(cfg.post_labels, vec!["<NULL>", ":", "'", "."]);

        let too_small = "max_length: 2\npre_labels: [\"<NULL>\"]\npost_labels: [\"<NULL>\"]\n";
        assert!(parse_punct_cap_seg_yaml(too_small, Path::new("config.yaml")).is_err());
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
}
