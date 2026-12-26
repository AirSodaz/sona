//! Pure-Rust BERT WordPiece tokenizer reading Hugging Face `tokenizer.json`.
//!
//! Preserves original casing slices for each word so downstream punctuation
//! models trained on lowercased BERT vocabularies (such as FireRedPunc) do not
//! destroy ASR capitalization.

use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use sona_core::text::cjk::{is_cjk_ideograph_or_kana, is_cjk_punctuation};
use std::collections::HashMap;
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WordPieceToken {
    pub id: i64,
    pub original: String,
    pub is_continuation: bool,
    pub is_cjk: bool,
    pub is_punct: bool,
    pub preceded_by_space: bool,
}

pub(crate) struct WordPieceTokenizer {
    vocab: HashMap<String, i64>,
    unk_id: i64,
    cls_id: i64,
    continuing_prefix: String,
    max_input_chars_per_word: usize,
    lowercase: bool,
    strip_accents: bool,
}

fn parse_normalizer_flags(root: &serde_json::Value) -> (bool, bool) {
    fn inspect(node: &serde_json::Value, lowercase: &mut Option<bool>, strip: &mut Option<bool>) {
        let Some(obj) = node.as_object() else {
            return;
        };
        let ty = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
        match ty {
            "BertNormalizer" => {
                let lc = obj
                    .get("lowercase")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                *lowercase = Some(lc);
                match obj.get("strip_accents") {
                    Some(v) if v.is_boolean() => {
                        *strip = v.as_bool();
                    }
                    None | Some(serde_json::Value::Null) => {
                        *strip = Some(lc);
                    }
                    _ => {}
                }
            }
            "Lowercase" => {
                *lowercase = Some(true);
            }
            "StripAccents" => {
                *strip = Some(true);
            }
            "Sequence" => {
                if let Some(list) = obj.get("normalizers").and_then(|v| v.as_array()) {
                    for child in list {
                        inspect(child, lowercase, strip);
                    }
                }
            }
            _ => {}
        }
    }

    let mut lowercase: Option<bool> = None;
    let mut strip: Option<bool> = None;
    let (lc, sa) = match root.get("normalizer") {
        None => (true, true),
        Some(serde_json::Value::Null) => (false, false),
        Some(normalizer) => {
            inspect(normalizer, &mut lowercase, &mut strip);
            let lc = lowercase.unwrap_or(false);
            let sa = strip.unwrap_or(false);
            (lc, sa)
        }
    };
    (lc, sa)
}

fn normalize_char_for_lookup(ch: char, lowercase: bool, strip_accents: bool) -> String {
    let mut out = String::new();
    let push_ch = |c: char, out: &mut String| {
        if strip_accents {
            for d in c.nfd() {
                if !is_combining_accent(d) {
                    out.push(d);
                }
            }
        } else {
            out.push(c);
        }
    };
    if lowercase {
        for lc in ch.to_lowercase() {
            push_ch(lc, &mut out);
        }
    } else {
        push_ch(ch, &mut out);
    }
    out
}

fn is_combining_accent(ch: char) -> bool {
    matches!(
        ch,
        '\u{0300}'..='\u{036F}'
            | '\u{0483}'..='\u{0489}'
            | '\u{0591}'..='\u{05BD}'
            | '\u{05BF}'
            | '\u{05C1}'..='\u{05C2}'
            | '\u{05C4}'..='\u{05C5}'
            | '\u{05C7}'
            | '\u{0610}'..='\u{061A}'
            | '\u{064B}'..='\u{065F}'
            | '\u{0670}'
            | '\u{0900}'..='\u{0902}'
            | '\u{093A}'
            | '\u{093C}'
            | '\u{0941}'..='\u{0948}'
            | '\u{094D}'
            | '\u{0951}'..='\u{0957}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

const MAX_TOKENIZER_JSON_BYTES: u64 = 64 * 1024 * 1024;
const MAX_INPUT_CHARS_PER_WORD_CAP: usize = 512;

impl WordPieceTokenizer {
    pub fn from_file(path: &Path) -> Result<Self, AsrPortError> {
        let metadata = std::fs::metadata(path).map_err(|err| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Failed to stat WordPiece tokenizer {}: {err}",
                    path.display()
                ),
            )
        })?;
        if metadata.len() > MAX_TOKENIZER_JSON_BYTES {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "WordPiece tokenizer {} exceeds max size ({} bytes)",
                    path.display(),
                    MAX_TOKENIZER_JSON_BYTES
                ),
            ));
        }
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
        if let Some(model_type) = model.get("type").and_then(|v| v.as_str())
            && model_type != "WordPiece"
        {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Unsupported tokenizer model.type '{model_type}' in {} (expected 'WordPiece')",
                    source.display()
                ),
            ));
        }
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
            let id = id_val.as_i64().ok_or_else(|| {
                AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!("Non-integer token ID for '{tok}' in {}", source.display()),
                )
            })?;
            if id < 0 {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!("Negative token ID {id} for '{tok}' in {}", source.display()),
                ));
            }
            vocab.insert(tok.clone(), id);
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
            .map(|v| usize::try_from(v).unwrap_or(MAX_INPUT_CHARS_PER_WORD_CAP))
            .unwrap_or(100)
            .clamp(1, MAX_INPUT_CHARS_PER_WORD_CAP);
        let (lowercase, strip_accents) = parse_normalizer_flags(&root);

        let unk_id = vocab.get(unk_token).copied().ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!("Missing unk_token '{unk_token}' in {}", source.display()),
            )
        })?;
        let cls_id = vocab.get("[CLS]").copied().ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!("Missing '[CLS]' token in {}", source.display()),
            )
        })?;

        Ok(Self {
            vocab,
            unk_id,
            cls_id,
            continuing_prefix,
            max_input_chars_per_word,
            lowercase,
            strip_accents,
        })
    }

    pub fn cls_id(&self) -> i64 {
        self.cls_id
    }

    pub fn tokenize(&self, text: &str) -> Vec<WordPieceToken> {
        let mut out = Vec::new();
        let mut candidate = String::new();
        for piece in pre_tokenize(text) {
            if piece.is_cjk {
                let id = self.vocab.get(&piece.text).copied().unwrap_or(self.unk_id);
                out.push(WordPieceToken {
                    id,
                    original: piece.text,
                    is_continuation: false,
                    is_cjk: true,
                    is_punct: false,
                    preceded_by_space: piece.preceded_by_space,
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
                    preceded_by_space: piece.preceded_by_space,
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
                    preceded_by_space: piece.preceded_by_space,
                });
                continue;
            }

            let mut norm_word = String::with_capacity(piece.text.len());
            let mut norm_offsets = Vec::with_capacity(orig_chars.len() + 1);
            norm_offsets.push(0);
            for &c in &orig_chars {
                norm_word.push_str(&normalize_char_for_lookup(
                    c,
                    self.lowercase,
                    self.strip_accents,
                ));
                norm_offsets.push(norm_word.len());
            }

            let mut subwords = Vec::new();
            let mut start = 0;
            let mut bad = false;
            while start < orig_chars.len() {
                let mut end = orig_chars.len();
                let mut found: Option<(i64, usize)> = None;
                while start < end {
                    let substr = &norm_word[norm_offsets[start]..norm_offsets[end]];
                    let lookup = if start == 0 {
                        substr
                    } else {
                        candidate.clear();
                        candidate.push_str(&self.continuing_prefix);
                        candidate.push_str(substr);
                        candidate.as_str()
                    };
                    if let Some(&id) = self.vocab.get(lookup) {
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
                            preceded_by_space: start == 0 && piece.preceded_by_space,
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
                    preceded_by_space: piece.preceded_by_space,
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
    preceded_by_space: bool,
}

fn is_bert_punctuation(ch: char) -> bool {
    // Exclude alphanumeric characters (e.g. Latin-1 `µ`, `²`, `½`, `ª`) and CJK
    // ideographic zero (`〇`) / iteration mark (`々`) which sit in punctuation ranges.
    if ch.is_alphanumeric() || matches!(ch, '\u{3005}' | '\u{3007}') {
        return false;
    }
    ch.is_ascii_punctuation()
        || is_cjk_punctuation(ch)
        || matches!(
            ch,
            '\u{00A1}'..='\u{00BF}'
                | '\u{00D7}'
                | '\u{00F7}'
                | '\u{2010}'..='\u{2027}'
                | '\u{2030}'..='\u{205E}'
                | '\u{20A0}'..='\u{20CF}'
                | '～'
                | '「'
                | '」'
                | '『'
                | '』'
                | '【'
                | '】'
                | '《'
                | '》'
        )
}

fn is_ignored_char(ch: char) -> bool {
    if ch == '\0' || ch == '\u{FFFD}' {
        return true;
    }
    // Preserve ZWNJ (\u{200C}) and ZWJ (\u{200D}) for Persian/Indic text and emoji sequences.
    // Note: ZWSP (\u{200B}) is handled as whitespace in pre_tokenize so adjacent words stay split.
    if matches!(
        ch,
        '\u{FEFF}' | '\u{200E}' | '\u{200F}' | '\u{2060}' | '\u{00AD}'
    ) {
        return true;
    }
    if ch == '\t' || ch == '\n' || ch == '\r' {
        return false;
    }
    ch.is_control()
}

fn pre_tokenize(text: &str) -> Vec<PreToken> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut buf_preceded_by_space = false;
    let mut pending_space = false;

    let flush_buf =
        |buf: &mut String, buf_preceded_by_space: &mut bool, out: &mut Vec<PreToken>| {
            if !buf.is_empty() {
                out.push(PreToken {
                    text: std::mem::take(buf),
                    is_cjk: false,
                    is_punct: false,
                    preceded_by_space: *buf_preceded_by_space,
                });
                *buf_preceded_by_space = false;
            }
        };

    for ch in text.chars() {
        if ch.is_whitespace() || ch == '\u{200B}' {
            flush_buf(&mut buf, &mut buf_preceded_by_space, &mut out);
            pending_space = !out.is_empty();
        } else if is_ignored_char(ch) {
            continue;
        } else if is_cjk_ideograph_or_kana(ch) || matches!(ch, '\u{3005}' | '\u{3007}') {
            flush_buf(&mut buf, &mut buf_preceded_by_space, &mut out);
            out.push(PreToken {
                text: ch.to_string(),
                is_cjk: true,
                is_punct: false,
                preceded_by_space: pending_space,
            });
            pending_space = false;
        } else if is_bert_punctuation(ch) {
            flush_buf(&mut buf, &mut buf_preceded_by_space, &mut out);
            out.push(PreToken {
                text: ch.to_string(),
                is_cjk: false,
                is_punct: true,
                preceded_by_space: pending_space,
            });
            pending_space = false;
        } else {
            if buf.is_empty() {
                buf_preceded_by_space = pending_space;
                pending_space = false;
            }
            buf.push(ch);
        }
    }
    flush_buf(&mut buf, &mut buf_preceded_by_space, &mut out);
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
                "max_input_chars_per_word": 10,
                "vocab": {
                    "[PAD]": 0,
                    "[UNK]": 100,
                    "[CLS]": 101,
                    "[SEP]": 102,
                    "你": 872,
                    "好": 1962,
                    "open": 2330,
                    "##ai": 4886,
                    "world": 2088,
                    "hello": 7592,
                    "—": 500,
                    "안녕": 600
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

    #[test]
    fn splits_unicode_punct_filters_format_chars_and_keeps_hangul_words() {
        let tok = sample_tokenizer();
        let tokens = tok.tokenize("\u{FEFF}Hello—World\u{200B} 안녕");
        assert_eq!(tokens.len(), 4);
        assert_eq!(tokens[0].original, "Hello");
        assert_eq!(tokens[0].id, 7592);
        assert_eq!(tokens[1].original, "—");
        assert!(tokens[1].is_punct);
        assert_eq!(tokens[2].original, "World");
        assert_eq!(tokens[3].original, "안녕");
        assert!(!tokens[3].is_cjk);
    }

    #[test]
    fn maps_overlong_word_to_unk_and_handles_empty_input() {
        let tok = sample_tokenizer();
        assert!(tok.tokenize("   ").is_empty());
        let tokens = tok.tokenize("supercalifragilistic");
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].id, 100);
        assert_eq!(tokens[0].original, "supercalifragilistic");
    }

    #[test]
    fn rejects_malformed_tokenizer_json() {
        let negative_id = serde_json::json!({
            "model": { "vocab": { "[UNK]": -1, "[CLS]": 1 } }
        })
        .to_string();
        assert!(WordPieceTokenizer::from_json_str(&negative_id, Path::new("t.json")).is_err());

        let missing_cls = serde_json::json!({
            "model": { "vocab": { "[UNK]": 0 } }
        })
        .to_string();
        assert!(WordPieceTokenizer::from_json_str(&missing_cls, Path::new("t.json")).is_err());
    }

    #[test]
    fn respects_normalizer_flags_preserves_zwj_zwnj_and_splits_latin1_punct() {
        let uncased_json = serde_json::json!({
            "normalizer": { "type": "BertNormalizer", "lowercase": true, "strip_accents": null },
            "model": {
                "vocab": {
                    "[UNK]": 0,
                    "[CLS]": 1,
                    "cafe": 2,
                    "naive": 3,
                    "hola": 4,
                    "¿": 5,
                    "€": 6,
                    "100": 7,
                    "a\u{200c}b": 8
                }
            }
        })
        .to_string();
        let uncased =
            WordPieceTokenizer::from_json_str(&uncased_json, Path::new("t.json")).unwrap();
        let toks = uncased.tokenize("Café naïve ¿hola €100 a\u{200c}b");
        assert_eq!(toks[0].id, 2);
        assert_eq!(toks[0].original, "Café");
        assert_eq!(toks[1].id, 3);
        assert_eq!(toks[1].original, "naïve");
        assert_eq!(toks[2].id, 5);
        assert_eq!(toks[2].original, "¿");
        assert!(toks[2].is_punct);
        assert_eq!(toks[3].id, 4);
        assert_eq!(toks[4].id, 6);
        assert_eq!(toks[4].original, "€");
        assert!(toks[4].is_punct);
        assert_eq!(toks[5].id, 7);
        assert_eq!(toks[6].original, "a\u{200c}b");
        assert_eq!(toks[6].id, 8);

        let cased_json = serde_json::json!({
            "normalizer": { "type": "BertNormalizer", "lowercase": false, "strip_accents": false },
            "model": {
                "vocab": { "[UNK]": 0, "[CLS]": 1, "Hello": 2, "hello": 3 }
            }
        })
        .to_string();
        let cased = WordPieceTokenizer::from_json_str(&cased_json, Path::new("t.json")).unwrap();
        assert_eq!(cased.tokenize("Hello")[0].id, 2);
        assert_eq!(cased.tokenize("hello")[0].id, 3);

        // Emoji ZWJ sequence must survive untouched
        let emoji = "👨\u{200D}👩\u{200D}👧";
        assert_eq!(cased.tokenize(emoji)[0].original, emoji);

        // null normalizer disables lowercasing and accent stripping
        let null_norm_json = serde_json::json!({
            "normalizer": null,
            "model": {
                "vocab": { "[UNK]": 0, "[CLS]": 1, "Café": 2, "hello": 3, "world": 4 }
            }
        })
        .to_string();
        let null_norm =
            WordPieceTokenizer::from_json_str(&null_norm_json, Path::new("t.json")).unwrap();
        assert_eq!(null_norm.tokenize("Café")[0].id, 2);
        // Zero-width space splits adjacent words instead of fusing them
        let zwsp_toks = null_norm.tokenize("hello\u{200B}world");
        assert_eq!(zwsp_toks.len(), 2);
        assert_eq!(zwsp_toks[0].id, 3);
        assert_eq!(zwsp_toks[1].id, 4);

        // StripAccents-only sequence keeps original casing
        let strip_only_json = serde_json::json!({
            "normalizer": {
                "type": "Sequence",
                "normalizers": [
                    { "type": "NFD" },
                    { "type": "StripAccents" }
                ]
            },
            "model": {
                "vocab": { "[UNK]": 0, "[CLS]": 1, "Cafe": 2, "cafe": 3 }
            }
        })
        .to_string();
        let strip_only =
            WordPieceTokenizer::from_json_str(&strip_only_json, Path::new("t.json")).unwrap();
        assert_eq!(strip_only.tokenize("Café")[0].id, 2);

        // Excessive max_input_chars_per_word is clamped safely
        let clamped_json = serde_json::json!({
            "model": {
                "max_input_chars_per_word": 999999,
                "vocab": { "[UNK]": 0, "[CLS]": 1 }
            }
        })
        .to_string();
        let clamped =
            WordPieceTokenizer::from_json_str(&clamped_json, Path::new("t.json")).unwrap();
        assert_eq!(
            clamped.max_input_chars_per_word,
            MAX_INPUT_CHARS_PER_WORD_CAP
        );

        // BertNormalizer with omitted lowercase & strip_accents defaults both to true
        let default_bert_json = serde_json::json!({
            "normalizer": { "type": "BertNormalizer" },
            "model": {
                "vocab": { "[UNK]": 0, "[CLS]": 1, "cafe": 2 }
            }
        })
        .to_string();
        let default_bert =
            WordPieceTokenizer::from_json_str(&default_bert_json, Path::new("t.json")).unwrap();
        assert_eq!(default_bert.tokenize("Café")[0].id, 2);

        // Latin-1 alphanumeric symbols (`µ`, `²`, `½`) and CJK `〇`/`々` are not punctuation
        assert!(!is_bert_punctuation('µ'));
        assert!(!is_bert_punctuation('²'));
        assert!(!is_bert_punctuation('½'));
        assert!(!is_bert_punctuation('〇'));
        assert!(!is_bert_punctuation('々'));
        let unit_toks = default_bert.tokenize("10µs");
        assert_eq!(unit_toks.len(), 1);
        assert!(!unit_toks[0].is_punct);

        // Non-WordPiece model.type must be rejected
        let bpe_json = serde_json::json!({
            "model": {
                "type": "BPE",
                "vocab": { "[UNK]": 0, "[CLS]": 1 }
            }
        })
        .to_string();
        assert!(WordPieceTokenizer::from_json_str(&bpe_json, Path::new("bpe.json")).is_err());

        // Long near-max OOV word returns single [UNK] without quadratic/cubic blowup
        let long_word = format!("{}Ω", "a".repeat(99));
        let single_tok = serde_json::json!({
            "model": {
                "type": "WordPiece",
                "vocab": { "[UNK]": 0, "[CLS]": 1, "a": 2, "##a": 3 }
            }
        })
        .to_string();
        let tok = WordPieceTokenizer::from_json_str(&single_tok, Path::new("wp.json")).unwrap();
        let out = tok.tokenize(&long_word);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, 0);

        // Control whitespace splits words instead of fusing them.
        let ctrl_ws = tok.tokenize("a\u{000C}a\u{000B}a");
        assert_eq!(ctrl_ws.len(), 3);
        assert!(ctrl_ws[1].preceded_by_space);
        assert!(ctrl_ws[2].preceded_by_space);

        // CJK zero `〇` and iteration mark `々` split as individual CJK tokens.
        let cjk_special = pre_tokenize("二零〇〇年");
        assert_eq!(
            cjk_special
                .iter()
                .map(|t| t.text.as_str())
                .collect::<Vec<_>>(),
            vec!["二", "零", "〇", "〇", "年"]
        );
        assert!(cjk_special.iter().all(|t| t.is_cjk));
    }
}
