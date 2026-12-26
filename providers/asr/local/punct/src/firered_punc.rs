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

/// Native ONNX Runtime FireRedPunc engine (ZH + EN).
///
/// Claims model directories containing `tokenizer.json` and `out_dict`
/// alongside a FireRedPunc ONNX model (`punc.q8w.onnx` or `*.onnx`).
#[derive(Debug, Clone, Copy, Default)]
pub struct FireRedPuncOnnxEngine;

fn resolve_bundle_paths(model_path: &Path) -> Option<(PathBuf, PathBuf, PathBuf)> {
    let dir = if model_path.is_dir() {
        model_path
    } else {
        model_path.parent()?
    };
    let tokenizer = dir.join("tokenizer.json");
    let out_dict = dir.join("out_dict");
    if !tokenizer.is_file() || !out_dict.is_file() {
        return None;
    }
    let onnx = if model_path.is_file() && model_path.extension().is_some_and(|ext| ext == "onnx") {
        model_path.to_path_buf()
    } else {
        let preferred = dir.join("punc.q8w.onnx");
        if preferred.is_file() {
            preferred
        } else {
            crate::shared::resolve_model_onnx_path(dir).ok()?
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

impl FireRedPuncModel {
    pub fn load(
        onnx_path: &Path,
        tokenizer_path: &Path,
        out_dict_path: &Path,
        num_threads: i32,
    ) -> Result<Self, AsrPortError> {
        let tokenizer = WordPieceTokenizer::from_file(tokenizer_path)?;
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
        if dims.len() != 3 || dims[0] != 1 || dims[2] <= 0 {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!("Unexpected FireRedPunc logits shape: {dims:?}"),
            ));
        }

        let out_steps = dims[1] as usize;
        let num_classes = dims[2] as usize;
        // FireRedPunc slices off [CLS] inside the ONNX graph (`seq_minus_1`),
        // returning `token_ids.len()` rows; if another export keeps [CLS] at 0,
        // offset by 1 automatically.
        let offset = if out_steps == token_ids.len() + 1 {
            1
        } else {
            0
        };
        if out_steps < offset + token_ids.len() {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Runtime,
                format!(
                    "FireRedPunc logits step count {out_steps} smaller than expected {}",
                    offset + token_ids.len()
                ),
            ));
        }

        let mut preds = Vec::with_capacity(token_ids.len());
        for i in 0..token_ids.len() {
            let row_start = (offset + i) * num_classes;
            let row = &data[row_start..row_start + num_classes];
            let best = row
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(idx, _)| idx)
                .unwrap_or(0);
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
    let mut labels = vec!["<space>".to_string(); max_idx + 1];
    for (idx, label) in entries {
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
        other => other,
    }
}

fn reconstruct_text(tokens: &[WordPieceToken], preds: &[usize], labels: &[String]) -> String {
    let has_cjk = tokens.iter().any(|t| t.is_cjk);
    let ascii_only = !has_cjk;
    let mut out = String::new();
    let mut prev_was_non_cjk_word = false;
    let mut prev_was_ascii_punct = false;

    for (i, tok) in tokens.iter().enumerate() {
        let next_is_continuation = tokens.get(i + 1).is_some_and(|n| n.is_continuation);

        if !tok.is_continuation
            && !tok.is_punct
            && !out.is_empty()
            && !tok.is_cjk
            && (prev_was_non_cjk_word || prev_was_ascii_punct)
        {
            out.push(' ');
        }
        out.push_str(&tok.original);

        if tok.is_punct {
            prev_was_non_cjk_word = false;
            prev_was_ascii_punct = tok.original.chars().all(|c| c.is_ascii_punctuation());
            continue;
        }

        // Only apply punctuation prediction at the final subword of a word.
        let mut emitted_punct = false;
        let mut emitted_ascii_punct = false;
        if !next_is_continuation {
            let next_is_existing_punct = tokens.get(i + 1).is_some_and(|n| n.is_punct);
            if !next_is_existing_punct {
                let pred_idx = preds.get(i).copied().unwrap_or(0);
                if let Some(label) = labels.get(pred_idx)
                    && label != "<space>"
                    && !label.is_empty()
                {
                    let rendered = map_punct_for_context(label, ascii_only);
                    out.push_str(rendered);
                    emitted_punct = true;
                    emitted_ascii_punct = rendered.chars().all(|c| c.is_ascii_punctuation());
                }
            }
        }

        prev_was_non_cjk_word = !tok.is_cjk && !emitted_punct;
        prev_was_ascii_punct = emitted_ascii_punct;
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_out_dict_and_reconstructs_mixed_and_english_text() {
        let labels =
            parse_out_dict("<space> 0\n， 1\n。 2\n？ 3\n！ 4\n", Path::new("out_dict")).unwrap();
        assert_eq!(labels, vec!["<space>", "，", "。", "？", "！"]);

        let zh_tokens = vec![
            WordPieceToken {
                id: 1,
                original: "你".into(),
                is_continuation: false,
                is_cjk: true,
                is_punct: false,
            },
            WordPieceToken {
                id: 2,
                original: "好".into(),
                is_continuation: false,
                is_cjk: true,
                is_punct: false,
            },
            WordPieceToken {
                id: 3,
                original: "Open".into(),
                is_continuation: false,
                is_cjk: false,
                is_punct: false,
            },
            WordPieceToken {
                id: 4,
                original: "AI".into(),
                is_continuation: true,
                is_cjk: false,
                is_punct: false,
            },
        ];
        // Pred on "Open" (index 2) must be ignored since "AI" is its continuation
        let preds = vec![0, 1, 1, 2];
        assert_eq!(
            reconstruct_text(&zh_tokens, &preds, &labels),
            "你好，OpenAI。"
        );

        // Pure English maps full-width marks to ASCII punctuation with spacing
        let en_tokens = vec![
            WordPieceToken {
                id: 1,
                original: "Hello".into(),
                is_continuation: false,
                is_cjk: false,
                is_punct: false,
            },
            WordPieceToken {
                id: 2,
                original: "world".into(),
                is_continuation: false,
                is_cjk: false,
                is_punct: false,
            },
        ];
        assert_eq!(
            reconstruct_text(&en_tokens, &[1, 2], &labels),
            "Hello, world."
        );
    }

    #[test]
    fn can_handle_requires_complete_fireredpunc_bundle() {
        let root = std::env::temp_dir().join(format!(
            "sona-fireredpunc-dispatch-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("punc.q8w.onnx"), b"stub").unwrap();
        assert!(!FireRedPuncOnnxEngine.can_handle(&root));

        std::fs::write(root.join("tokenizer.json"), b"{}").unwrap();
        assert!(!FireRedPuncOnnxEngine.can_handle(&root));

        std::fs::write(root.join("out_dict"), b"<space> 0\n").unwrap();
        assert!(FireRedPuncOnnxEngine.can_handle(&root));

        let _ = std::fs::remove_dir_all(&root);
    }
}
