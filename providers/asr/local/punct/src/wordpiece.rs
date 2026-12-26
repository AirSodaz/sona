//! Pure-Rust BERT WordPiece tokenizer reading Hugging Face `tokenizer.json`.
//!
//! Preserves original casing slices for each word so downstream punctuation
//! models trained on lowercased BERT vocabularies (such as FireRedPunc) do not
//! destroy ASR capitalization.

use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use sona_core::text::cjk::is_cjk_char;
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WordPieceToken {
    pub id: i64,
    pub original: String,
    pub is_continuation: bool,
    pub is_cjk: bool,
    pub is_punct: bool,
}

pub(crate) struct WordPieceTokenizer {
    vocab: HashMap<String, i64>,
    unk_id: i64,
    cls_id: i64,
    sep_id: i64,
    continuing_prefix: String,
    max_input_chars_per_word: usize,
}

impl WordPieceTokenizer {
    pub fn from_file(path: &Path) -> Result<Self, AsrPortError> {
        let content = std::fs::read_to_string(path).map_err(|err| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Failed to read WordPiece tokenizer {}: {err}",
                    path.display()
                ),
            )
        })?;
        Self::from_json_str(&content, path)
    }

    pub fn from_json_str(content: &str, source: &Path) -> Result<Self, AsrPortError> {
        let root: serde_json::Value = serde_json::from_str(content).map_err(|err| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!("Failed to parse tokenizer JSON {}: {err}", source.display()),
            )
        })?;

        let model = root.get("model").ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!("Missing 'model' object in {}", source.display()),
            )
        })?;
        let vocab_obj = model
            .get("vocab")
            .and_then(|v| v.as_object())
            .ok_or_else(|| {
                AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!("Missing 'model.vocab' map in {}", source.display()),
                )
            })?;

        let mut vocab = HashMap::with_capacity(vocab_obj.len());
        for (tok, id_val) in vocab_obj {
            if let Some(id) = id_val.as_i64() {
                vocab.insert(tok.clone(), id);
            }
        }

        let unk_token = model
            .get("unk_token")
            .and_then(|v| v.as_str())
            .unwrap_or("[UNK]");
        let continuing_prefix = model
            .get("continuing_subword_prefix")
            .and_then(|v| v.as_str())
            .unwrap_or("##")
            .to_string();
        let max_input_chars_per_word = model
            .get("max_input_chars_per_word")
            .and_then(|v| v.as_u64())
            .unwrap_or(100) as usize;

        let unk_id = vocab.get(unk_token).copied().unwrap_or(100);
        let cls_id = vocab.get("[CLS]").copied().unwrap_or(101);
        let sep_id = vocab.get("[SEP]").copied().unwrap_or(102);

        Ok(Self {
            vocab,
            unk_id,
            cls_id,
            sep_id,
            continuing_prefix,
            max_input_chars_per_word,
        })
    }

    pub fn cls_id(&self) -> i64 {
        self.cls_id
    }

    #[allow(dead_code)]
    pub fn sep_id(&self) -> i64 {
        self.sep_id
    }

    pub fn tokenize(&self, text: &str) -> Vec<WordPieceToken> {
        let mut out = Vec::new();
        for piece in pre_tokenize(text) {
            if piece.is_cjk {
                let lower = piece.text.to_lowercase();
                let id = self.vocab.get(&lower).copied().unwrap_or(self.unk_id);
                out.push(WordPieceToken {
                    id,
                    original: piece.text,
                    is_continuation: false,
                    is_cjk: true,
                    is_punct: false,
                });
                continue;
            }
            if piece.is_punct {
                let id = self.vocab.get(&piece.text).copied().unwrap_or(self.unk_id);
                out.push(WordPieceToken {
                    id,
                    original: piece.text,
                    is_continuation: false,
                    is_cjk: false,
                    is_punct: true,
                });
                continue;
            }

            let orig_chars: Vec<char> = piece.text.chars().collect();
            if orig_chars.len() > self.max_input_chars_per_word {
                out.push(WordPieceToken {
                    id: self.unk_id,
                    original: piece.text,
                    is_continuation: false,
                    is_cjk: false,
                    is_punct: false,
                });
                continue;
            }

            let lower_chars: Vec<char> = orig_chars
                .iter()
                .map(|c| c.to_lowercase().next().unwrap_or(*c))
                .collect();

            let mut subwords = Vec::new();
            let mut start = 0;
            let mut bad = false;
            while start < lower_chars.len() {
                let mut end = lower_chars.len();
                let mut found: Option<(i64, usize)> = None;
                while start < end {
                    let mut candidate = String::new();
                    if start > 0 {
                        candidate.push_str(&self.continuing_prefix);
                    }
                    for &ch in &lower_chars[start..end] {
                        candidate.push(ch);
                    }
                    if let Some(&id) = self.vocab.get(&candidate) {
                        found = Some((id, end));
                        break;
                    }
                    end -= 1;
                }
                match found {
                    Some((id, next_start)) => {
                        let original_slice: String = orig_chars[start..next_start].iter().collect();
                        subwords.push(WordPieceToken {
                            id,
                            original: original_slice,
                            is_continuation: start > 0,
                            is_cjk: false,
                            is_punct: false,
                        });
                        start = next_start;
                    }
                    None => {
                        bad = true;
                        break;
                    }
                }
            }

            if bad || subwords.is_empty() {
                out.push(WordPieceToken {
                    id: self.unk_id,
                    original: piece.text,
                    is_continuation: false,
                    is_cjk: false,
                    is_punct: false,
                });
            } else {
                out.extend(subwords);
            }
        }
        out
    }
}

struct PreToken {
    text: String,
    is_cjk: bool,
    is_punct: bool,
}

fn is_bert_punctuation(ch: char) -> bool {
    let cp = ch as u32;
    if (33..=47).contains(&cp)
        || (58..=64).contains(&cp)
        || (91..=96).contains(&cp)
        || (123..=126).contains(&cp)
    {
        return true;
    }
    ch.is_ascii_punctuation()
        || matches!(
            ch,
            '，' | '。'
                | '？'
                | '！'
                | '、'
                | '；'
                | '：'
                | '（'
                | '）'
                | '《'
                | '》'
                | '“'
                | '”'
                | '‘'
                | '’'
        )
}

fn is_control(ch: char) -> bool {
    if ch == '\t' || ch == '\n' || ch == '\r' {
        return false;
    }
    ch.is_control()
}

fn pre_tokenize(text: &str) -> Vec<PreToken> {
    let mut out = Vec::new();
    let mut buf = String::new();

    let flush_buf = |buf: &mut String, out: &mut Vec<PreToken>| {
        if !buf.is_empty() {
            out.push(PreToken {
                text: std::mem::take(buf),
                is_cjk: false,
                is_punct: false,
            });
        }
    };

    for ch in text.chars() {
        if ch == '\0' || ch == '\u{FFFD}' || is_control(ch) {
            continue;
        }
        if ch.is_whitespace() {
            flush_buf(&mut buf, &mut out);
        } else if is_cjk_char(ch) {
            flush_buf(&mut buf, &mut out);
            out.push(PreToken {
                text: ch.to_string(),
                is_cjk: true,
                is_punct: false,
            });
        } else if is_bert_punctuation(ch) {
            flush_buf(&mut buf, &mut out);
            out.push(PreToken {
                text: ch.to_string(),
                is_cjk: false,
                is_punct: true,
            });
        } else {
            buf.push(ch);
        }
    }
    flush_buf(&mut buf, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_tokenizer() -> WordPieceTokenizer {
        let json = serde_json::json!({
            "model": {
                "unk_token": "[UNK]",
                "continuing_subword_prefix": "##",
                "max_input_chars_per_word": 100,
                "vocab": {
                    "[PAD]": 0,
                    "[UNK]": 100,
                    "[CLS]": 101,
                    "[SEP]": 102,
                    "你": 872,
                    "好": 1962,
                    "open": 2330,
                    "##ai": 4886,
                    "world": 2088
                }
            }
        })
        .to_string();
        WordPieceTokenizer::from_json_str(&json, Path::new("tokenizer.json")).unwrap()
    }

    #[test]
    fn tokenizes_mixed_cjk_and_english_preserving_original_case() {
        let tok = sample_tokenizer();
        let tokens = tok.tokenize("你好 OpenAI World");
        assert_eq!(tokens.len(), 5);
        assert_eq!(tokens[0].id, 872);
        assert_eq!(tokens[0].original, "你");
        assert!(tokens[0].is_cjk);
        assert_eq!(tokens[1].id, 1962);
        assert_eq!(tokens[2].id, 2330);
        assert_eq!(tokens[2].original, "Open");
        assert!(!tokens[2].is_continuation);
        assert_eq!(tokens[3].id, 4886);
        assert_eq!(tokens[3].original, "AI");
        assert!(tokens[3].is_continuation);
        assert_eq!(tokens[4].id, 2088);
        assert_eq!(tokens[4].original, "World");
    }
}
