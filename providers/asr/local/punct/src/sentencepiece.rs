//! Pure-Rust SentencePiece protobuf reader and Unigram Viterbi tokenizer
//! used by multilingual PunctCapSeg ONNX punctuation models.

use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use std::collections::HashMap;
use std::path::Path;

/// `SentencePiece.Type` enum values from `sentencepiece_model.proto`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PieceType {
    Normal = 1,
    Unknown = 2,
    Control = 3,
    UserDefined = 4,
    Unused = 5,
    Byte = 6,
}

impl PieceType {
    fn from_proto(value: u64) -> Self {
        match value {
            1 => Self::Normal,
            2 => Self::Unknown,
            3 => Self::Control,
            4 => Self::UserDefined,
            5 => Self::Unused,
            6 => Self::Byte,
            _ => Self::Normal,
        }
    }

    fn is_segmentable(self) -> bool {
        matches!(self, Self::Normal | Self::UserDefined)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PieceEntry {
    pub piece: String,
    pub score: f32,
    pub piece_type: PieceType,
}

#[derive(Clone, Debug)]
pub(crate) struct SentencePieceModel {
    pub pieces: Vec<PieceEntry>,
    pub piece_to_id: HashMap<String, i64>,
    pub unk_id: i64,
    pub bos_id: i64,
    pub eos_id: i64,
    min_normal_score: f32,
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
        let mut special_piece_to_id = HashMap::new();
        let mut max_piece_len = 0usize;
        let mut min_normal_score = 0.0f32;
        let mut has_normal_score = false;

        while idx < bytes.len() {
            let (tag, new_idx) = read_varint(bytes, idx)?;
            idx = new_idx;
            let wire_type = tag & 0x7;
            let field_num = tag >> 3;

            if field_num == 1 && wire_type == 2 {
                let (len, new_idx) = read_varint(bytes, idx)?;
                idx = new_idx;
                let entry_len = usize::try_from(len).map_err(|_| {
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        "SentencePiece entry length exceeds platform address space",
                    )
                })?;
                let sub_end = idx
                    .checked_add(entry_len)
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
                if !entry.piece.is_empty() {
                    if entry.piece_type.is_segmentable() {
                        max_piece_len = max_piece_len.max(entry.piece.chars().count());
                        if entry.score.is_finite()
                            && (!has_normal_score || entry.score < min_normal_score)
                        {
                            min_normal_score = entry.score;
                            has_normal_score = true;
                        }
                        piece_to_id.entry(entry.piece.clone()).or_insert(token_id);
                    } else {
                        special_piece_to_id
                            .entry(entry.piece.clone())
                            .or_insert(token_id);
                    }
                }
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

        let lookup_special = |token: &str, fallback: i64| {
            special_piece_to_id
                .get(token)
                .or_else(|| piece_to_id.get(token))
                .copied()
                .unwrap_or(fallback)
        };
        let unk_id = lookup_special("<unk>", 0);
        let bos_id = lookup_special("<s>", 1);
        let eos_id = lookup_special("</s>", 2);

        Ok(Self {
            pieces,
            piece_to_id,
            unk_id,
            bos_id,
            eos_id,
            min_normal_score: if has_normal_score {
                min_normal_score
            } else {
                -10.0
            },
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
            // Avoid colliding literal `▁` in user text with SentencePiece's word-boundary marker.
            if ch.is_whitespace() || ch == '\u{2581}' {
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

        let unk_penalty = self.min_normal_score - 10.0;
        let unk_score = self
            .pieces
            .get(self.unk_id as usize)
            .map_or(unk_penalty, |p| {
                if p.score.is_finite() && p.score < self.min_normal_score {
                    p.score
                } else {
                    unk_penalty
                }
            });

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
                        .map_or(unk_penalty, |p| p.score);
                    if !score.is_finite() {
                        continue;
                    }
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
    let mut piece_type = PieceType::Normal;

    while idx < bytes.len() {
        let (tag, new_idx) = read_varint(bytes, idx)?;
        idx = new_idx;
        let wire_type = tag & 0x7;
        let field_num = tag >> 3;

        match (field_num, wire_type) {
            (1, 2) => {
                let (len, new_idx) = read_varint(bytes, idx)?;
                idx = new_idx;
                let str_len = usize::try_from(len).map_err(|_| {
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        "SentencePiece string length exceeds platform address space",
                    )
                })?;
                let end = idx
                    .checked_add(str_len)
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
            (3, 0) => {
                let (raw_type, new_idx) = read_varint(bytes, idx)?;
                idx = new_idx;
                piece_type = PieceType::from_proto(raw_type);
            }
            _ => {
                idx = skip_field(bytes, idx, wire_type)?;
            }
        }
    }

    Ok(PieceEntry {
        piece,
        score,
        piece_type,
    })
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
            let skip_len = usize::try_from(len).map_err(|_| {
                AsrPortError::new(
                    AsrPortErrorKind::Model,
                    "Protobuf field length exceeds platform address space",
                )
            })?;
            next.checked_add(skip_len)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn push_varint(buf: &mut Vec<u8>, mut val: u64) {
        loop {
            let mut byte = (val & 0x7f) as u8;
            val >>= 7;
            if val != 0 {
                byte |= 0x80;
            }
            buf.push(byte);
            if val == 0 {
                break;
            }
        }
    }

    fn push_piece(buf: &mut Vec<u8>, piece: &str, score: f32, piece_type: u64) {
        let mut entry = Vec::new();
        entry.push(0x0a); // field 1, bytes
        push_varint(&mut entry, piece.len() as u64);
        entry.extend_from_slice(piece.as_bytes());
        entry.push(0x15); // field 2, float32
        entry.extend_from_slice(&score.to_le_bytes());
        entry.push(0x18); // field 3, varint (type)
        push_varint(&mut entry, piece_type);

        buf.push(0x0a); // ModelProto field 1 (pieces)
        push_varint(buf, entry.len() as u64);
        buf.extend_from_slice(&entry);
    }

    #[test]
    fn control_unknown_and_byte_pieces_do_not_hijack_viterbi() {
        let mut proto = Vec::new();
        push_piece(&mut proto, "<unk>", -1.0, PieceType::Unknown as u64);
        push_piece(&mut proto, "<s>", 0.0, PieceType::Control as u64);
        push_piece(&mut proto, "</s>", 0.0, PieceType::Control as u64);
        push_piece(&mut proto, "<0x41>", 0.0, PieceType::Byte as u64);
        push_piece(&mut proto, "\u{2581}", -5.0, PieceType::Normal as u64);
        push_piece(&mut proto, "<", -6.0, PieceType::Normal as u64);
        push_piece(&mut proto, "/", -6.0, PieceType::Normal as u64);
        push_piece(&mut proto, "s", -6.0, PieceType::Normal as u64);
        push_piece(&mut proto, ">", -6.0, PieceType::Normal as u64);
        push_piece(&mut proto, "", 0.0, PieceType::Normal as u64);
        push_piece(&mut proto, "\u{2581}hi", -2.0, PieceType::Normal as u64);

        let model = SentencePieceModel::from_bytes(&proto).unwrap();
        assert_eq!(model.unk_id, 0);
        assert_eq!(model.bos_id, 1);
        assert_eq!(model.eos_id, 2);
        assert!(!model.piece_to_id.contains_key("</s>"));
        assert!(!model.piece_to_id.contains_key("<0x41>"));
        assert!(!model.piece_to_id.contains_key(""));

        let encoded = model.encode_with_pieces("</s> hi");
        assert!(encoded.iter().all(|(id, _)| *id != model.eos_id));
        assert!(encoded.iter().any(|(_, p)| p == "\u{2581}hi"));
    }

    #[test]
    fn rejects_empty_and_truncated_models() {
        assert!(SentencePieceModel::from_bytes(&[]).is_err());
        assert!(SentencePieceModel::from_bytes(&[0x0a, 0x10, 0x01]).is_err());
    }

    #[test]
    fn handles_non_finite_unk_score_without_breaking_viterbi() {
        let mut proto = Vec::new();
        push_piece(
            &mut proto,
            "<unk>",
            f32::NEG_INFINITY,
            PieceType::Unknown as u64,
        );
        push_piece(&mut proto, "<s>", 0.0, PieceType::Control as u64);
        push_piece(&mut proto, "</s>", 0.0, PieceType::Control as u64);
        push_piece(&mut proto, "\u{2581}ok", -1.5, PieceType::Normal as u64);
        let model = SentencePieceModel::from_bytes(&proto).unwrap();
        let encoded = model.encode_with_pieces("ok");
        assert_eq!(encoded, vec![(3, "\u{2581}ok".to_string())]);
    }
}
