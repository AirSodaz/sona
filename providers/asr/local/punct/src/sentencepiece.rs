//! Pure-Rust SentencePiece protobuf reader and Unigram Viterbi tokenizer
//! used by multilingual PunctCapSeg ONNX punctuation models.

use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug)]
pub(crate) struct PieceEntry {
    pub piece: String,
    pub score: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct SentencePieceModel {
    pub pieces: Vec<PieceEntry>,
    pub piece_to_id: HashMap<String, i64>,
    pub unk_id: i64,
    pub bos_id: i64,
    pub eos_id: i64,
    max_piece_len: usize,
}

impl SentencePieceModel {
    pub fn load(path: &Path) -> Result<Self, AsrPortError> {
        let bytes = std::fs::read(path).map_err(|err| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Failed to read SentencePiece model {}: {err}",
                    path.display()
                ),
            )
        })?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AsrPortError> {
        let mut idx = 0;
        let mut pieces = Vec::new();
        let mut piece_to_id = HashMap::new();
        let mut max_piece_len = 0usize;

        while idx < bytes.len() {
            let (tag, new_idx) = read_varint(bytes, idx)?;
            idx = new_idx;
            let wire_type = tag & 0x7;
            let field_num = tag >> 3;

            if field_num == 1 && wire_type == 2 {
                let (len, new_idx) = read_varint(bytes, idx)?;
                idx = new_idx;
                let sub_end = idx
                    .checked_add(len as usize)
                    .filter(|&end| end <= bytes.len())
                    .ok_or_else(|| {
                        AsrPortError::new(
                            AsrPortErrorKind::Model,
                            "Unexpected EOF reading SentencePiece entry",
                        )
                    })?;
                let entry = parse_sentencepiece_entry(&bytes[idx..sub_end])?;
                idx = sub_end;
                let token_id = pieces.len() as i64;
                max_piece_len = max_piece_len.max(entry.piece.chars().count());
                piece_to_id.insert(entry.piece.clone(), token_id);
                pieces.push(entry);
            } else {
                idx = skip_field(bytes, idx, wire_type)?;
            }
        }

        if pieces.is_empty() {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                "SentencePiece model contains no vocabulary pieces",
            ));
        }

        let unk_id = piece_to_id.get("<unk>").copied().unwrap_or(0);
        let bos_id = piece_to_id.get("<s>").copied().unwrap_or(1);
        let eos_id = piece_to_id.get("</s>").copied().unwrap_or(2);

        Ok(Self {
            pieces,
            piece_to_id,
            unk_id,
            bos_id,
            eos_id,
            max_piece_len: max_piece_len.max(1),
        })
    }

    /// Encodes `text` using Viterbi Unigram segmentation, returning `(token_id, piece_text)`
    /// pairs without BOS/EOS wrappers. Unknown characters preserve their literal text so
    /// reconstruction never drops characters.
    pub fn encode_with_pieces(&self, text: &str) -> Vec<(i64, String)> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }

        let mut normalized = String::with_capacity(trimmed.len() + 8);
        for ch in trimmed.chars() {
            if ch.is_whitespace() {
                if !normalized.ends_with('\u{2581}') {
                    normalized.push('\u{2581}');
                }
            } else {
                if normalized.is_empty() {
                    normalized.push('\u{2581}');
                }
                normalized.push(ch);
            }
        }

        let offsets: Vec<usize> = normalized
            .char_indices()
            .map(|(offset, _)| offset)
            .chain(std::iter::once(normalized.len()))
            .collect();
        let n = offsets.len() - 1;
        if n == 0 {
            return Vec::new();
        }

        let mut best_score = vec![f32::NEG_INFINITY; n + 1];
        let mut best_prev = vec![(0usize, self.unk_id); n + 1];
        best_score[0] = 0.0;

        let unk_score = self
            .pieces
            .get(self.unk_id as usize)
            .map_or(-100.0, |p| if p.score < 0.0 { p.score } else { -100.0 });

        for i in 0..n {
            if best_score[i] == f32::NEG_INFINITY {
                continue;
            }
            let max_l = self.max_piece_len.min(n - i);
            for len in 1..=max_l {
                let sub = &normalized[offsets[i]..offsets[i + len]];
                if let Some(&token_id) = self.piece_to_id.get(sub) {
                    let score = self
                        .pieces
                        .get(token_id as usize)
                        .map_or(-100.0, |p| p.score);
                    let candidate = best_score[i] + score;
                    if candidate > best_score[i + len] {
                        best_score[i + len] = candidate;
                        best_prev[i + len] = (i, token_id);
                    }
                }
            }

            let unk_candidate = best_score[i] + unk_score;
            if unk_candidate > best_score[i + 1] {
                best_score[i + 1] = unk_candidate;
                best_prev[i + 1] = (i, self.unk_id);
            }
        }

        let mut tokens = Vec::new();
        let mut curr = n;
        while curr > 0 {
            let (prev, token_id) = best_prev[curr];
            let slice = &normalized[offsets[prev]..offsets[curr]];
            let piece_text = if token_id == self.unk_id {
                slice.to_string()
            } else {
                self.pieces
                    .get(token_id as usize)
                    .map(|p| p.piece.clone())
                    .unwrap_or_else(|| slice.to_string())
            };
            tokens.push((token_id, piece_text));
            curr = prev;
        }
        tokens.reverse();
        tokens
    }
}

fn parse_sentencepiece_entry(bytes: &[u8]) -> Result<PieceEntry, AsrPortError> {
    let mut idx = 0;
    let mut piece = String::new();
    let mut score = 0.0f32;

    while idx < bytes.len() {
        let (tag, new_idx) = read_varint(bytes, idx)?;
        idx = new_idx;
        let wire_type = tag & 0x7;
        let field_num = tag >> 3;

        match (field_num, wire_type) {
            (1, 2) => {
                let (len, new_idx) = read_varint(bytes, idx)?;
                idx = new_idx;
                let end = idx
                    .checked_add(len as usize)
                    .filter(|&e| e <= bytes.len())
                    .ok_or_else(|| {
                        AsrPortError::new(
                            AsrPortErrorKind::Model,
                            "Unexpected EOF reading SentencePiece string",
                        )
                    })?;
                piece = String::from_utf8_lossy(&bytes[idx..end]).into_owned();
                idx = end;
            }
            (2, 5) => {
                if idx + 4 > bytes.len() {
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::Model,
                        "Unexpected EOF reading SentencePiece score",
                    ));
                }
                score = f32::from_le_bytes(bytes[idx..idx + 4].try_into().unwrap());
                idx += 4;
            }
            _ => {
                idx = skip_field(bytes, idx, wire_type)?;
            }
        }
    }

    Ok(PieceEntry { piece, score })
}

fn read_varint(bytes: &[u8], mut idx: usize) -> Result<(u64, usize), AsrPortError> {
    let mut result = 0u64;
    let mut shift = 0u32;
    while idx < bytes.len() {
        let b = bytes[idx];
        idx += 1;
        result |= ((b & 0x7f) as u64) << shift;
        if (b & 0x80) == 0 {
            return Ok((result, idx));
        }
        shift += 7;
        if shift >= 64 {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                "Protobuf varint overflow in SentencePiece model",
            ));
        }
    }
    Err(AsrPortError::new(
        AsrPortErrorKind::Model,
        "Unexpected EOF reading protobuf varint",
    ))
}

fn skip_field(bytes: &[u8], idx: usize, wire_type: u64) -> Result<usize, AsrPortError> {
    match wire_type {
        0 => read_varint(bytes, idx).map(|(_, next)| next),
        1 => idx
            .checked_add(8)
            .filter(|&e| e <= bytes.len())
            .ok_or_else(|| {
                AsrPortError::new(AsrPortErrorKind::Model, "Unexpected EOF skipping i64")
            }),
        2 => {
            let (len, next) = read_varint(bytes, idx)?;
            next.checked_add(len as usize)
                .filter(|&e| e <= bytes.len())
                .ok_or_else(|| {
                    AsrPortError::new(AsrPortErrorKind::Model, "Unexpected EOF skipping bytes")
                })
        }
        5 => idx
            .checked_add(4)
            .filter(|&e| e <= bytes.len())
            .ok_or_else(|| {
                AsrPortError::new(AsrPortErrorKind::Model, "Unexpected EOF skipping i32")
            }),
        _ => Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            format!("Unsupported protobuf wire type {wire_type} in SentencePiece model"),
        )),
    }
}
