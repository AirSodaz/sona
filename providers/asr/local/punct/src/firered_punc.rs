//! Native ONNX Runtime punctuation engine for FireRedTeam's FireRedPunc
//! (`chinese-lert-base` weight-only 8-bit ONNX export).

use crate::ort_runtime::create_session;
use crate::shared::NUM_THREADS;
use crate::wordpiece::{WordPieceToken, WordPieceTokenizer};
use ndarray::Array2;
use ort::session::Session;
use ort::value::TensorRef;
use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use sona_core::ports::punctuation::{
    PunctuationEngineKind, PunctuationEnginePort, PunctuationModel,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_WINDOW_TOKENS: usize = 250;
const WINDOW_STRIDE_TOKENS: usize = 200;
const MAX_OUT_DICT_INDEX: usize = 10_000;

/// Native ONNX Runtime FireRedPunc engine (ZH + EN).
///
/// Claims model directories containing `tokenizer.json` and `out_dict`
/// alongside a FireRedPunc ONNX model (`punc.q8w.onnx` or `*.onnx`), including
/// layouts where the ONNX file lives inside an `onnx/` subdirectory.
#[derive(Debug, Clone, Copy, Default)]
pub struct FireRedPuncOnnxEngine;

fn resolve_bundle_dir(model_path: &Path) -> Option<PathBuf> {
    let dir = if model_path.is_dir() {
        model_path
    } else {
        model_path.parent()?
    };
    if dir.join("tokenizer.json").is_file() && dir.join("out_dict").is_file() {
        return Some(dir.to_path_buf());
    }
    if dir.file_name().and_then(|n| n.to_str()) == Some("onnx")
        && let Some(parent) = dir.parent()
        && parent.join("tokenizer.json").is_file()
        && parent.join("out_dict").is_file()
    {
        return Some(parent.to_path_buf());
    }
    None
}

fn resolve_bundle_paths(model_path: &Path) -> Option<(PathBuf, PathBuf, PathBuf)> {
    let dir = resolve_bundle_dir(model_path)?;
    let tokenizer = dir.join("tokenizer.json");
    let out_dict = dir.join("out_dict");
    let onnx = if model_path.is_file() {
        if !model_path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("onnx"))
        {
            return None;
        }
        model_path.to_path_buf()
    } else if model_path != dir && model_path.is_dir() {
        let preferred = model_path.join("punc.q8w.onnx");
        if preferred.is_file() {
            preferred
        } else {
            crate::shared::resolve_model_onnx_path(model_path).ok()?
        }
    } else {
        let preferred = dir.join("punc.q8w.onnx");
        if preferred.is_file() {
            preferred
        } else {
            crate::shared::resolve_model_onnx_path(&dir).ok()?
        }
    };
    Some((onnx, tokenizer, out_dict))
}

impl PunctuationEnginePort for FireRedPuncOnnxEngine {
    fn engine_kind(&self) -> PunctuationEngineKind {
        PunctuationEngineKind::FireRedPuncOnnx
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
        let (onnx_path, tokenizer_path, out_dict_path) =
            resolve_bundle_paths(model_path).ok_or_else(|| {
                AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!(
                        "FireRedPunc bundle incomplete in {} (expected onnx + tokenizer.json + out_dict)",
                        model_path.display()
                    ),
                )
            })?;
        let threads = if num_threads > 0 {
            num_threads
        } else {
            NUM_THREADS
        };
        Ok(Arc::new(FireRedPuncModel::load(
            &onnx_path,
            &tokenizer_path,
            &out_dict_path,
            threads,
        )?))
    }
}

pub struct FireRedPuncModel {
    session: Mutex<Session>,
    tokenizer: WordPieceTokenizer,
    labels: Vec<String>,
    has_token_type_ids: bool,
}

const MAX_OUT_DICT_BYTES: u64 = 1024 * 1024;

impl FireRedPuncModel {
    pub fn load(
        onnx_path: &Path,
        tokenizer_path: &Path,
        out_dict_path: &Path,
        num_threads: i32,
    ) -> Result<Self, AsrPortError> {
        let tokenizer = WordPieceTokenizer::from_file(tokenizer_path)?;
        let out_dict_meta = std::fs::metadata(out_dict_path).map_err(|err| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Failed to stat FireRedPunc out_dict {}: {err}",
                    out_dict_path.display()
                ),
            )
        })?;
        if out_dict_meta.len() > MAX_OUT_DICT_BYTES {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "FireRedPunc out_dict {} exceeds max size ({} bytes)",
                    out_dict_path.display(),
                    MAX_OUT_DICT_BYTES
                ),
            ));
        }
        let out_dict_text = std::fs::read_to_string(out_dict_path).map_err(|err| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Failed to read FireRedPunc out_dict {}: {err}",
                    out_dict_path.display()
                ),
            )
        })?;
        let labels = parse_out_dict(&out_dict_text, out_dict_path)?;
        let session = create_session(onnx_path, num_threads)?;

        let has_input_ids = session.inputs().iter().any(|i| i.name() == "input_ids");
        let has_attention_mask = session
            .inputs()
            .iter()
            .any(|i| i.name() == "attention_mask");
        let has_token_type_ids = session
            .inputs()
            .iter()
            .any(|i| i.name() == "token_type_ids");
        if !has_input_ids || !has_attention_mask {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                "Unsupported FireRedPunc ONNX model: missing 'input_ids' or 'attention_mask'",
            ));
        }

        Ok(Self {
            session: Mutex::new(session),
            tokenizer,
            labels,
            has_token_type_ids,
        })
    }

    fn predict_window(&self, token_ids: &[i64]) -> Result<Vec<usize>, AsrPortError> {
        let seq_len = token_ids.len() + 1; // [CLS] + tokens
        let mut input_ids = Vec::with_capacity(seq_len);
        input_ids.push(self.tokenizer.cls_id());
        input_ids.extend_from_slice(token_ids);
        let attention_mask = vec![1i64; seq_len];

        let ids_arr = Array2::from_shape_vec((1, seq_len), input_ids)
            .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?;
        let mask_arr = Array2::from_shape_vec((1, seq_len), attention_mask)
            .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?;
        let token_type_arr = if self.has_token_type_ids {
            Some(
                Array2::from_shape_vec((1, seq_len), vec![0i64; seq_len])
                    .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?,
            )
        } else {
            None
        };

        let mut inputs = Vec::with_capacity(3);
        inputs.push((
            "input_ids",
            ort::session::SessionInputValue::from(
                TensorRef::from_array_view(ids_arr.view())
                    .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?,
            ),
        ));
        inputs.push((
            "attention_mask",
            ort::session::SessionInputValue::from(
                TensorRef::from_array_view(mask_arr.view())
                    .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?,
            ),
        ));
        if let Some(ref tt) = token_type_arr {
            inputs.push((
                "token_type_ids",
                ort::session::SessionInputValue::from(
                    TensorRef::from_array_view(tt.view())
                        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Runtime, e.to_string()))?,
                ),
            ));
        }

        let mut session = self.session.lock().unwrap_or_else(|e| e.into_inner());
        let outputs = session.run(inputs).map_err(|e| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("FireRedPunc inference failed: {e}"),
            )
        })?;

        let logits_val = outputs
            .get("logits")
            .or_else(|| {
                if outputs.len() > 0 {
                    Some(&outputs[0])
                } else {
                    None
                }
            })
            .ok_or_else(|| {
                AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    "Missing logits output from FireRedPunc model",
                )
            })?;

        let (shape, data) = logits_val.try_extract_tensor::<f32>().map_err(|e| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("Failed to extract FireRedPunc logits: {e}"),
            )
        })?;
        let dims: &[i64] = shape;
        if dims.len() != 3 || dims[0] != 1 || dims[1] < 0 || dims[2] <= 0 {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("Unexpected FireRedPunc logits shape: {dims:?}"),
            ));
        }

        let out_steps = usize::try_from(dims[1]).map_err(|_| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("FireRedPunc logits step count overflows usize: {}", dims[1]),
            )
        })?;
        let num_classes = usize::try_from(dims[2]).map_err(|_| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!(
                    "FireRedPunc logits class count overflows usize: {}",
                    dims[2]
                ),
            )
        })?;
        if num_classes != self.labels.len() {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!(
                    "FireRedPunc logits class count {num_classes} does not match out_dict label count {}",
                    self.labels.len()
                ),
            ));
        }
        let required_elems = out_steps.checked_mul(num_classes).ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Runtime,
                "FireRedPunc logits element count overflows usize",
            )
        })?;
        if data.len() < required_elems {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!(
                    "FireRedPunc logits buffer length {} smaller than shape {dims:?}",
                    data.len()
                ),
            ));
        }
        // FireRedPunc slices off [CLS] inside the ONNX graph (`seq_minus_1`),
        // returning `token_ids.len()` rows; if another export keeps [CLS] at 0,
        // offset by 1 automatically.
        let offset = if out_steps == token_ids.len() + 1 {
            1
        } else if out_steps == token_ids.len() {
            0
        } else {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!(
                    "FireRedPunc logits step count {out_steps} does not match expected {} or {}",
                    token_ids.len(),
                    token_ids.len() + 1
                ),
            ));
        };

        let blank_idx = self.labels.iter().position(|l| l == "<space>").unwrap_or(0);
        let mut preds = Vec::with_capacity(token_ids.len());
        for i in 0..token_ids.len() {
            let row_start = (offset + i).checked_mul(num_classes).ok_or_else(|| {
                AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    "FireRedPunc logits row index overflows usize",
                )
            })?;
            let row_end = row_start.checked_add(num_classes).ok_or_else(|| {
                AsrPortError::new(
                    AsrPortErrorKind::Runtime,
                    "FireRedPunc logits row end overflows usize",
                )
            })?;
            let row = &data[row_start..row_end];
            let best = row
                .iter()
                .enumerate()
                .filter(|(_, v)| v.is_finite())
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(idx, _)| idx)
                .unwrap_or(blank_idx);
            preds.push(best);
        }
        Ok(preds)
    }
}

impl PunctuationModel for FireRedPuncModel {
    fn punctuate(&self, text: &str) -> Result<String, AsrPortError> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(text.to_string());
        }

        let tokens = self.tokenizer.tokenize(trimmed);
        if tokens.is_empty() {
            return Ok(text.to_string());
        }

        let token_ids: Vec<i64> = tokens.iter().map(|t| t.id).collect();
        let mut merged_preds = vec![0usize; tokens.len()];

        if token_ids.len() <= MAX_WINDOW_TOKENS {
            merged_preds = self.predict_window(&token_ids)?;
        } else {
            let mut start = 0;
            while start < token_ids.len() {
                let end = (start + MAX_WINDOW_TOKENS).min(token_ids.len());
                let window_preds = self.predict_window(&token_ids[start..end])?;
                let commit_start = if start == 0 {
                    0
                } else {
                    (MAX_WINDOW_TOKENS - WINDOW_STRIDE_TOKENS) / 2
                };
                let commit_end = if end == token_ids.len() {
                    window_preds.len()
                } else {
                    window_preds.len() - (MAX_WINDOW_TOKENS - WINDOW_STRIDE_TOKENS) / 2
                };
                merged_preds[(start + commit_start)..(start + commit_end)]
                    .copy_from_slice(&window_preds[commit_start..commit_end]);
                if end == token_ids.len() {
                    break;
                }
                start += WINDOW_STRIDE_TOKENS;
            }
        }

        Ok(reconstruct_text(&tokens, &merged_preds, &self.labels))
    }
}

fn parse_out_dict(content: &str, source: &Path) -> Result<Vec<String>, AsrPortError> {
    let mut entries: Vec<(usize, String)> = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let label = parts.next().ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Malformed out_dict line '{trimmed}' in {}",
                    source.display()
                ),
            )
        })?;
        let idx_str = parts.next().ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Missing class index on line '{trimmed}' in {}",
                    source.display()
                ),
            )
        })?;
        let idx: usize = idx_str.parse().map_err(|err| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Invalid class index '{idx_str}' in {}: {err}",
                    source.display()
                ),
            )
        })?;
        entries.push((idx, label.to_string()));
    }
    if entries.is_empty() {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            format!("Empty FireRedPunc out_dict at {}", source.display()),
        ));
    }
    let max_idx = entries.iter().map(|(i, _)| *i).max().unwrap_or(0);
    if max_idx > MAX_OUT_DICT_INDEX {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            format!(
                "FireRedPunc out_dict index {max_idx} exceeds safety limit {MAX_OUT_DICT_INDEX} in {}",
                source.display()
            ),
        ));
    }
    let mut labels = vec!["<space>".to_string(); max_idx + 1];
    let mut seen = vec![false; max_idx + 1];
    for (idx, label) in entries {
        if seen[idx] {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Duplicate class index {idx} in FireRedPunc out_dict {}",
                    source.display()
                ),
            ));
        }
        seen[idx] = true;
        labels[idx] = label;
    }
    Ok(labels)
}

fn map_punct_for_context(mark: &str, ascii_only_text: bool) -> &str {
    if !ascii_only_text {
        return mark;
    }
    match mark {
        "，" => ",",
        "。" => ".",
        "？" => "?",
        "！" => "!",
        "、" => ",",
        "；" => ";",
        "：" => ":",
        other => other,
    }
}

fn is_unambiguous_closing_bracket(text: &str) -> bool {
    !text.is_empty()
        && text.chars().all(|c| {
            matches!(
                c,
                ')' | ']' | '}' | '）' | '］' | '｝' | '》' | '」' | '』' | '】' | '”'
            )
        })
}

fn is_quote_or_apostrophe(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| matches!(c, '\'' | '’' | '"' | '”'))
}

fn is_word_or_closing_char(ch: char) -> bool {
    ch.is_alphanumeric()
        || matches!(
            ch,
            ')' | ']'
                | '}'
                | '）'
                | '］'
                | '｝'
                | '》'
                | '」'
                | '』'
                | '】'
                | '.'
                | '!'
                | '?'
                | '。'
                | '！'
                | '？'
        )
}

fn compute_opening_quote_flags(tokens: &[WordPieceToken]) -> Vec<bool> {
    let mut flags = vec![false; tokens.len()];
    let mut double_quote_open = false;
    let mut single_quote_open = false;

    for (i, tok) in tokens.iter().enumerate() {
        if !tok.is_punct {
            continue;
        }
        match tok.original.as_str() {
            "\"" => {
                let is_open = if tok.preceded_by_space {
                    true
                } else {
                    !double_quote_open
                };
                flags[i] = is_open;
                double_quote_open = is_open;
            }
            "'" => {
                let prev_attached_word = i
                    .checked_sub(1)
                    .and_then(|p| tokens.get(p))
                    .is_some_and(|p| !tok.preceded_by_space && !p.is_punct && !p.is_cjk);
                let next_attached_word = tokens
                    .get(i + 1)
                    .is_some_and(|n| !n.preceded_by_space && !n.is_punct && !n.is_cjk);
                // Contraction apostrophe (e.g. "I'm") is neither an opening nor closing quote.
                if prev_attached_word && next_attached_word {
                    continue;
                }
                // Trailing possessive / clipped apostrophe (e.g. "boys'", "doin'") when no
                // single quote is currently open must not open a quote.
                if prev_attached_word && !next_attached_word && !single_quote_open {
                    continue;
                }
                let is_open = if tok.preceded_by_space {
                    true
                } else {
                    !single_quote_open
                };
                flags[i] = is_open;
                single_quote_open = is_open;
            }
            _ => {}
        }
    }
    flags
}

fn allows_punct_after_token(
    tokens: &[WordPieceToken],
    opening_quotes: &[bool],
    index: usize,
) -> bool {
    let tok = &tokens[index];
    if !tok.is_punct {
        return true;
    }
    if is_unambiguous_closing_bracket(&tok.original) {
        return true;
    }
    if !is_quote_or_apostrophe(&tok.original) {
        return false;
    }
    if opening_quotes.get(index).copied().unwrap_or(false) {
        return false;
    }
    let next = tokens.get(index + 1);
    let next_is_attached_non_cjk_word =
        next.is_some_and(|n| !n.preceded_by_space && !n.is_punct && !n.is_cjk);
    // Apostrophes inside contractions (e.g. "I'm", "don’t") and opening quotes before a
    // Latin word must never receive inserted punctuation, while Chinese closing quotes
    // directly followed by CJK characters (e.g. `他说"你好"然后走了`) remain eligible.
    if next_is_attached_non_cjk_word {
        return false;
    }
    // Closing quotes must follow a word/closer without intervening whitespace.
    let Some(prev) = index.checked_sub(1).and_then(|p| tokens.get(p)) else {
        return false;
    };
    !tok.preceded_by_space
        && prev
            .original
            .chars()
            .next_back()
            .is_some_and(is_word_or_closing_char)
}

fn is_sentence_ending_punct(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| matches!(c, '.' | '?' | '!' | ';' | '。' | '？' | '！' | '；'))
}

fn is_decimal_dot(tokens: &[WordPieceToken], index: usize) -> bool {
    let tok = &tokens[index];
    if tok.original != "." || tok.preceded_by_space {
        return false;
    }
    let prev_is_digit = index
        .checked_sub(1)
        .and_then(|p| tokens.get(p))
        .is_some_and(|t| {
            t.original
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_digit())
        });
    let next_is_attached_digit = tokens.get(index + 1).is_some_and(|n| {
        !n.preceded_by_space
            && n.original
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
    });
    prev_is_digit && next_is_attached_digit
}

fn is_closing_delimiter_token(text: &str) -> bool {
    is_unambiguous_closing_bracket(text) || is_quote_or_apostrophe(text)
}

fn is_sentence_or_closing_punct(text: &str) -> bool {
    !text.is_empty()
        && text.chars().all(|c| {
            matches!(
                c,
                '.' | ','
                    | '?'
                    | '!'
                    | ';'
                    | ':'
                    | '"'
                    | '\''
                    | ')'
                    | ']'
                    | '}'
                    | '…'
                    | '～'
                    | '。'
                    | '，'
                    | '？'
                    | '！'
                    | '、'
                    | '；'
                    | '：'
                    | '）'
                    | '］'
                    | '｝'
                    | '》'
                    | '」'
                    | '』'
                    | '】'
                    | '”'
                    | '’'
            )
        })
}

fn is_unspaced_joiner(tok: &WordPieceToken) -> bool {
    !tok.preceded_by_space && matches!(tok.original.as_str(), "-" | "/" | "—" | "–")
}

fn is_abbreviation_dot(tokens: &[WordPieceToken], index: usize) -> bool {
    let tok = &tokens[index];
    if tok.original != "." || tok.preceded_by_space {
        return false;
    }
    let Some(prev) = index.checked_sub(1).and_then(|p| tokens.get(p)) else {
        return false;
    };
    if prev.is_punct || prev.is_cjk {
        return false;
    }
    let lower = prev.original.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "dr" | "mr"
            | "mrs"
            | "ms"
            | "prof"
            | "sr"
            | "jr"
            | "st"
            | "vs"
            | "etc"
            | "eg"
            | "ie"
            | "e.g"
            | "i.e"
    ) || (lower.len() == 1
        && lower.chars().all(|c| c.is_ascii_alphabetic())
        && tokens.get(index + 1).is_some_and(|n| {
            !n.preceded_by_space && n.original.chars().all(|c| c.is_ascii_alphabetic())
        }))
}

fn next_token_blocks_inserted_punct(
    tokens: &[WordPieceToken],
    opening_quotes: &[bool],
    index: usize,
) -> bool {
    tokens.get(index + 1).is_some_and(|n| {
        n.is_punct
            && ((is_sentence_or_closing_punct(&n.original)
                && !opening_quotes.get(index + 1).copied().unwrap_or(false))
                || is_unspaced_joiner(n))
    })
}

fn is_predicted_sentence_break(
    tokens: &[WordPieceToken],
    opening_quotes: &[bool],
    preds: &[usize],
    labels: &[String],
    index: usize,
) -> bool {
    let next_is_continuation = tokens.get(index + 1).is_some_and(|n| n.is_continuation);
    if next_is_continuation
        || !allows_punct_after_token(tokens, opening_quotes, index)
        || next_token_blocks_inserted_punct(tokens, opening_quotes, index)
    {
        return false;
    }
    preds
        .get(index)
        .and_then(|&id| labels.get(id))
        .is_some_and(|label| label != "<space>" && is_sentence_ending_punct(label))
}

fn compute_clause_cjk_flags(
    tokens: &[WordPieceToken],
    opening_quotes: &[bool],
    preds: &[usize],
    labels: &[String],
) -> Vec<bool> {
    let mut flags = vec![false; tokens.len()];
    let mut clause_start = 0usize;
    while clause_start < tokens.len() {
        let mut clause_end = clause_start;
        let mut has_cjk = false;
        while clause_end < tokens.len() {
            let curr = &tokens[clause_end];
            if curr.is_punct
                && is_sentence_ending_punct(&curr.original)
                && !is_decimal_dot(tokens, clause_end)
                && !is_abbreviation_dot(tokens, clause_end)
            {
                if clause_end == clause_start {
                    has_cjk = curr.is_cjk;
                    clause_end += 1;
                }
                break;
            }
            if curr.is_cjk {
                has_cjk = true;
            }
            clause_end += 1;
            if is_predicted_sentence_break(tokens, opening_quotes, preds, labels, clause_end - 1) {
                break;
            }
        }
        for flag in &mut flags[clause_start..clause_end] {
            *flag = has_cjk;
        }
        clause_start = clause_end;
    }
    flags
}

fn reconstruct_text(tokens: &[WordPieceToken], preds: &[usize], labels: &[String]) -> String {
    let mut out = String::new();
    let mut emitted_ascii_punct = false;
    let blank_idx = labels.iter().position(|l| l == "<space>").unwrap_or(0);
    let opening_quotes = compute_opening_quote_flags(tokens);
    let clause_has_cjk = compute_clause_cjk_flags(tokens, &opening_quotes, preds, labels);

    for (i, tok) in tokens.iter().enumerate() {
        let next_is_continuation = tokens.get(i + 1).is_some_and(|n| n.is_continuation);

        if !tok.is_continuation && !out.is_empty() {
            let need_space = if tok.preceded_by_space {
                // Keep original whitespace between tokens (e.g. "我用 OpenAI", "Hello world",
                // "it is -5", `he said "(hi)"`), while omitting it before existing closing or
                // sentence punctuation.
                opening_quotes[i] || !(tok.is_punct && is_sentence_or_closing_punct(&tok.original))
            } else {
                // Insert a space after newly emitted ASCII sentence punctuation when the next
                // token is a non-CJK word (e.g. "Hello, world.").
                emitted_ascii_punct && !tok.is_punct && !tok.is_cjk
            };
            if need_space {
                out.push(' ');
            }
        }
        out.push_str(&tok.original);
        emitted_ascii_punct = false;

        // Skip punctuation prediction on punctuation except closing brackets/quotes,
        // which may legitimately be followed by commas or periods (e.g. "(world),", "hi\".").
        if !allows_punct_after_token(tokens, &opening_quotes, i) {
            continue;
        }

        // Only apply punctuation prediction at the final subword of a word.
        if !next_is_continuation && !next_token_blocks_inserted_punct(tokens, &opening_quotes, i) {
            let pred_idx = preds.get(i).copied().unwrap_or(blank_idx);
            if let Some(label) = labels.get(pred_idx)
                && label != "<space>"
                && !label.is_empty()
            {
                let use_ascii = !clause_has_cjk[i];
                let rendered = map_punct_for_context(label, use_ascii);
                let prev_is_sentence_end = i
                    .checked_sub(1)
                    .and_then(|p| tokens.get(p))
                    .is_some_and(|prev| is_sentence_ending_punct(&prev.original));
                let suppress_duplicate_terminal = is_closing_delimiter_token(&tok.original)
                    && prev_is_sentence_end
                    && is_sentence_ending_punct(rendered);
                if !suppress_duplicate_terminal {
                    out.push_str(rendered);
                    emitted_ascii_punct = rendered.chars().all(|c| c.is_ascii_punctuation());
                }
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tok(
        original: &str,
        is_continuation: bool,
        is_cjk: bool,
        is_punct: bool,
        preceded_by_space: bool,
    ) -> WordPieceToken {
        WordPieceToken {
            id: 1,
            original: original.into(),
            is_continuation,
            is_cjk,
            is_punct,
            preceded_by_space,
        }
    }

    #[test]
    fn parses_out_dict_and_reconstructs_mixed_and_english_text() {
        let labels =
            parse_out_dict("<space> 0\n， 1\n。 2\n？ 3\n！ 4\n", Path::new("out_dict")).unwrap();
        assert_eq!(labels, vec!["<space>", "，", "。", "？", "！"]);

        let zh_tokens = vec![
            tok("你", false, true, false, false),
            tok("好", false, true, false, false),
            tok("Open", false, false, false, false),
            tok("AI", true, false, false, false),
        ];
        // Pred on "Open" (index 2) must be ignored since "AI" is its continuation
        assert_eq!(
            reconstruct_text(&zh_tokens, &[0, 1, 1, 2], &labels),
            "你好，OpenAI。"
        );

        // Pure English maps full-width marks to ASCII punctuation with spacing
        let en_tokens = vec![
            tok("Hello", false, false, false, false),
            tok("world", false, false, false, true),
        ];
        assert_eq!(
            reconstruct_text(&en_tokens, &[1, 2], &labels),
            "Hello, world."
        );
    }

    #[test]
    fn preserves_contractions_decimals_times_hyphens_quotes_and_mixed_spacing() {
        let labels =
            parse_out_dict("<space> 0\n， 1\n。 2\n？ 3\n！ 4\n", Path::new("out_dict")).unwrap();
        let tokens = vec![
            tok("I", false, false, false, false),
            tok("'", false, false, true, false),
            tok("m", false, false, false, false),
            tok("at", false, false, false, true),
            tok("3", false, false, false, true),
            tok(".", false, false, true, false),
            tok("14", false, false, false, false),
            tok("(", false, false, true, true),
            tok("12", false, false, false, false),
            tok(":", false, false, true, false),
            tok("30", false, false, false, false),
            tok(")", false, false, true, false),
            tok("well", false, false, false, true),
            tok("-", false, false, true, false),
            tok("known", false, false, false, false),
        ];
        let preds = vec![0; tokens.len()];
        assert_eq!(
            reconstruct_text(&tokens, &preds, &labels),
            "I'm at 3.14 (12:30) well-known"
        );

        // Preserves spacing around Latin tokens in Chinese sentences
        let mixed = vec![
            tok("我", false, true, false, false),
            tok("用", false, true, false, false),
            tok("OpenAI", false, false, false, true),
            tok("和", false, true, false, true),
            tok("Rust", false, false, false, true),
        ];
        assert_eq!(
            reconstruct_text(&mixed, &[0, 0, 0, 0, 2], &labels),
            "我用 OpenAI 和 Rust。"
        );
    }

    #[test]
    fn rejects_overflow_and_duplicate_indices_in_out_dict() {
        assert!(parse_out_dict("<space> 0\n， 999999\n", Path::new("out_dict")).is_err());
        assert!(parse_out_dict("<space> 0\n， 0\n", Path::new("out_dict")).is_err());
    }

    #[test]
    fn can_handle_requires_complete_fireredpunc_bundle_and_supports_nested_onnx_dir() {
        let root = std::env::temp_dir().join(format!(
            "sona-fireredpunc-dispatch-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("onnx")).unwrap();
        let nested_onnx = root.join("onnx").join("model_q8.onnx");
        std::fs::write(root.join("punc.q8w.onnx"), b"stub").unwrap();
        std::fs::write(&nested_onnx, b"stub").unwrap();
        assert!(!FireRedPuncOnnxEngine.can_handle(&root));

        std::fs::write(root.join("tokenizer.json"), b"{}").unwrap();
        assert!(!FireRedPuncOnnxEngine.can_handle(&root));

        std::fs::write(root.join("out_dict"), b"<space> 0\n").unwrap();
        assert!(FireRedPuncOnnxEngine.can_handle(&root));
        assert!(FireRedPuncOnnxEngine.can_handle(&nested_onnx));
        assert!(FireRedPuncOnnxEngine.can_handle(&root.join("onnx")));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn handles_closing_parens_clause_width_and_non_zero_blank_label() {
        let labels = parse_out_dict("， 0\n。 1\n<space> 2\n", Path::new("out_dict")).unwrap();

        // Punctuation allowed after closing ')'
        let paren_tokens = vec![
            tok("Hello", false, false, false, false),
            tok("(", false, false, true, true),
            tok("world", false, false, false, false),
            tok(")", false, false, true, false),
            tok("ok", false, false, false, true),
        ];
        assert_eq!(
            reconstruct_text(&paren_tokens, &[2, 2, 2, 0, 1], &labels),
            "Hello (world), ok."
        );

        // Mixed clause keeps full-width width consistently across "你好，Hello world"
        let mixed_clause = vec![
            tok("你", false, true, false, false),
            tok("好", false, true, false, false),
            tok("Hello", false, false, false, true),
            tok("world", false, false, false, true),
        ];
        assert_eq!(
            reconstruct_text(&mixed_clause, &[2, 0, 0, 1], &labels),
            "你好， Hello， world。"
        );

        // Fresh English sentence after "你好。" uses ASCII punctuation
        let new_sentence = vec![
            tok("你", false, true, false, false),
            tok("好", false, true, false, false),
            tok("。", false, false, true, false),
            tok("How", false, false, false, true),
            tok("are", false, false, false, true),
            tok("you", false, false, false, true),
        ];
        assert_eq!(
            reconstruct_text(&new_sentence, &[2, 2, 2, 2, 2, 1], &labels),
            "你好。 How are you."
        );

        // Intra-word apostrophe and hyphen never receive inserted punctuation,
        // even when the model predicts a non-blank label at those indices.
        let intra = vec![
            tok("I", false, false, false, false),
            tok("'", false, false, true, false),
            tok("m", false, false, false, false),
            tok("well", false, false, false, true),
            tok("-", false, false, true, false),
            tok("known", false, false, false, false),
        ];
        assert_eq!(
            reconstruct_text(&intra, &[2, 0, 2, 2, 0, 2], &labels),
            "I'm well-known"
        );

        // Opening quotes must not receive punctuation, while closing quotes may.
        let opening_quote = vec![
            tok("\"", false, false, true, false),
            tok("hello", false, false, false, false),
            tok("\"", false, false, true, false),
        ];
        assert_eq!(
            reconstruct_text(&opening_quote, &[0, 2, 1], &labels),
            "\"hello\"."
        );

        let spaced_quote = vec![
            tok("he", false, false, false, false),
            tok("said", false, false, false, true),
            tok("\"", false, false, true, true),
            tok("hi", false, false, false, false),
            tok("\"", false, false, true, false),
            tok("bye", false, false, false, true),
        ];
        assert_eq!(
            reconstruct_text(&spaced_quote, &[2, 2, 0, 2, 0, 2], &labels),
            "he said \"hi\", bye"
        );

        let curly_contraction = vec![
            tok("don", false, false, false, false),
            tok("’", false, false, true, false),
            tok("t", false, false, false, false),
        ];
        assert_eq!(
            reconstruct_text(&curly_contraction, &[2, 0, 2], &labels),
            "don’t"
        );
    }

    #[test]
    fn handles_bilingual_predicted_breaks_negatives_opening_quotes_and_cjk_closing_quotes() {
        let labels =
            parse_out_dict("<space> 0\n， 1\n。 2\n？ 3\n", Path::new("out_dict")).unwrap();

        // Unpunctuated bilingual transcript: predicted `。` ends CJK sentence, so subsequent
        // English sentence receives ASCII punctuation instead of full-width Chinese marks.
        let bilingual = vec![
            tok("你", false, true, false, false),
            tok("好", false, true, false, false),
            tok("Hello", false, false, false, true),
            tok("friend", false, false, false, true),
            tok("how", false, false, false, true),
            tok("are", false, false, false, true),
            tok("you", false, false, false, true),
        ];
        assert_eq!(
            reconstruct_text(&bilingual, &[0, 2, 0, 1, 0, 0, 3], &labels),
            "你好。 Hello friend, how are you?"
        );

        // Negative numbers, spaced hyphens, opening quotes before punctuation, and commas before opening quotes.
        let neg_and_quotes = vec![
            tok("it", false, false, false, false),
            tok("is", false, false, false, true),
            tok("-", false, false, true, true),
            tok("5", false, false, false, false),
            tok("he", false, false, false, true),
            tok("said", false, false, false, true),
            tok("\"", false, false, true, true),
            tok("(", false, false, true, false),
            tok("hi", false, false, false, false),
            tok(")", false, false, true, false),
            tok("\"", false, false, true, false),
        ];
        assert_eq!(
            reconstruct_text(&neg_and_quotes, &[0, 0, 0, 2, 0, 1, 0, 0, 0, 0, 2], &labels),
            "it is -5. he said, \"(hi)\"."
        );

        // Chinese closing quote directly followed by CJK allows inserted comma.
        let zh_quote = vec![
            tok("他", false, true, false, false),
            tok("说", false, true, false, false),
            tok("“", false, false, true, false),
            tok("好", false, true, false, false),
            tok("”", false, false, true, false),
            tok("然", false, true, false, false),
            tok("后", false, true, false, false),
        ];
        assert_eq!(
            reconstruct_text(&zh_quote, &[0, 0, 0, 0, 1, 0, 2], &labels),
            "他说“好”，然后。"
        );

        // Unspaced Chinese straight quotes: opening quote must NOT receive punctuation,
        // token before opening quote MAY receive punctuation, closing quote MAY receive punctuation.
        let zh_straight_quote = vec![
            tok("他", false, true, false, false),
            tok("说", false, true, false, false),
            tok("\"", false, false, true, false),
            tok("好", false, true, false, false),
            tok("\"", false, false, true, false),
            tok("然", false, true, false, false),
            tok("后", false, true, false, false),
        ];
        assert_eq!(
            reconstruct_text(&zh_straight_quote, &[0, 1, 1, 0, 1, 0, 2], &labels),
            "他说，\"好\"，然后。"
        );

        // Trailing possessive apostrophe must not be misclassified as an opening single quote.
        let possessive = vec![
            tok("The", false, false, false, false),
            tok("boys", false, false, false, true),
            tok("'", false, false, true, false),
            tok("hats", false, false, false, true),
        ];
        assert_eq!(
            reconstruct_text(&possessive, &[0, 1, 1, 2], &labels),
            "The boys', hats."
        );

        let possessive_before_period = vec![
            tok("The", false, false, false, false),
            tok("boys", false, false, false, true),
            tok("'", false, false, true, false),
            tok(".", false, false, true, false),
        ];
        assert!(!compute_opening_quote_flags(&possessive_before_period)[2]);

        // Closing quote/bracket wrapping an already-terminated sentence must not duplicate terminal punct.
        let quoted_sentence = vec![
            tok("他", false, true, false, false),
            tok("说", false, true, false, false),
            tok("“", false, false, true, false),
            tok("你", false, true, false, false),
            tok("好", false, true, false, false),
            tok("。", false, true, true, false),
            tok("”", false, false, true, false),
        ];
        assert_eq!(
            reconstruct_text(&quoted_sentence, &[0, 0, 0, 0, 0, 0, 2], &labels),
            "他说“你好。”"
        );

        let paren_sentence = vec![
            tok("He", false, false, false, false),
            tok("said", false, false, false, true),
            tok("(", false, false, true, true),
            tok("Hello", false, false, false, false),
            tok(".", false, false, true, false),
            tok(")", false, false, true, false),
        ];
        assert_eq!(
            reconstruct_text(&paren_sentence, &[0, 0, 0, 0, 0, 2], &labels),
            "He said (Hello.)"
        );

        // Unspaced joiners and ellipsis block inserted punctuation on the preceding token.
        let hyphenated = vec![
            tok("well", false, false, false, false),
            tok("-", false, false, true, false),
            tok("known", false, false, false, false),
        ];
        assert_eq!(
            reconstruct_text(&hyphenated, &[1, 0, 2], &labels),
            "well-known."
        );

        let ellipsis = vec![
            tok("你", false, true, false, false),
            tok("好", false, true, false, false),
            tok("…", false, false, true, false),
            tok("…", false, false, true, false),
        ];
        assert_eq!(
            reconstruct_text(&ellipsis, &[0, 1, 0, 0], &labels),
            "你好……"
        );

        // Common English title abbreviation must not cut a CJK clause before a predicted period.
        let zh_dr = vec![
            tok("我", false, true, false, false),
            tok("见", false, true, false, false),
            tok("了", false, true, false, false),
            tok("Dr", false, false, false, true),
            tok(".", false, false, true, false),
            tok("Smith", false, false, false, true),
        ];
        assert_eq!(
            reconstruct_text(&zh_dr, &[0, 0, 0, 0, 0, 2], &labels),
            "我见了 Dr. Smith。"
        );
    }
}
