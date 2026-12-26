//! Pure-Rust SentencePiece protobuf reader and Unigram Viterbi tokenizer
//! used by multilingual PunctCapSeg ONNX punctuation models.

use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use std::collections::HashMap;
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

const MAX_SP_MODEL_BYTES: u64 = 64 * 1024 * 1024;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EncodedPiece {
    pub id: i64,
    pub text: String,
    pub starts_with_space: bool,
    pub raw_has_metaspace: bool,
    pub is_byte_continuation: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct SentencePieceModel {
    pub pieces: Vec<PieceEntry>,
    pub piece_to_id: HashMap<String, i64>,
    pub byte_pieces: [Option<i64>; 256],
    pub byte_fallback: bool,
    pub unk_id: i64,
    pub bos_id: i64,
    pub eos_id: i64,
    min_normal_score: f32,
    max_piece_len: usize,
}

impl SentencePieceModel {
    pub fn load(path: &Path) -> Result<Self, AsrPortError> {
        let meta = std::fs::metadata(path).map_err(|err| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Failed to stat SentencePiece model {}: {err}",
                    path.display()
                ),
            )
        })?;
        if meta.len() > MAX_SP_MODEL_BYTES {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "SentencePiece model {} exceeds max size ({} bytes)",
                    path.display(),
                    MAX_SP_MODEL_BYTES
                ),
            ));
        }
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
        let mut byte_pieces = [None; 256];
        let mut byte_fallback = false;
        let mut spec_unk_id: Option<i64> = None;
        let mut spec_bos_id: Option<i64> = None;
        let mut spec_eos_id: Option<i64> = None;
        let mut unknown_piece_id: Option<i64> = None;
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
                        if entry.piece_type == PieceType::Unknown {
                            unknown_piece_id.get_or_insert(token_id);
                        }
                        if entry.piece_type == PieceType::Byte
                            && let Some(byte_val) = parse_byte_piece(&entry.piece)
                        {
                            byte_pieces[usize::from(byte_val)].get_or_insert(token_id);
                        }
                        special_piece_to_id
                            .entry(entry.piece.clone())
                            .or_insert(token_id);
                    }
                }
                pieces.push(entry);
            } else if field_num == 2 && wire_type == 2 {
                let (len, new_idx) = read_varint(bytes, idx)?;
                idx = new_idx;
                let spec_len = usize::try_from(len).map_err(|_| {
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        "SentencePiece trainer_spec length exceeds platform address space",
                    )
                })?;
                let sub_end = idx
                    .checked_add(spec_len)
                    .filter(|&end| end <= bytes.len())
                    .ok_or_else(|| {
                        AsrPortError::new(
                            AsrPortErrorKind::Model,
                            "Unexpected EOF reading SentencePiece trainer_spec",
                        )
                    })?;
                let spec = parse_trainer_spec(&bytes[idx..sub_end])?;
                idx = sub_end;
                if let Some(mt) = spec.model_type
                    && mt != 1
                {
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::Model,
                        format!(
                            "Unsupported SentencePiece model_type={mt} (only UNIGRAM=1 is supported)"
                        ),
                    ));
                }
                if let Some(bf) = spec.byte_fallback {
                    byte_fallback = bf;
                }
                if let Some(id) = spec.unk_id {
                    spec_unk_id = Some(id);
                }
                if let Some(id) = spec.bos_id {
                    spec_bos_id = Some(id);
                }
                if let Some(id) = spec.eos_id {
                    spec_eos_id = Some(id);
                }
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

        let valid_spec_id = |id: Option<i64>| -> Option<i64> {
            id.filter(|&v| v >= 0 && (v as usize) < pieces.len())
        };
        let lookup_special = |token: &str, fallback: i64| -> Result<i64, AsrPortError> {
            let id = special_piece_to_id
                .get(token)
                .or_else(|| piece_to_id.get(token))
                .copied()
                .unwrap_or(fallback);
            if id < 0 || (id as usize) >= pieces.len() {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!(
                        "SentencePiece special token '{token}' ID {id} is out of bounds for vocab size {}",
                        pieces.len()
                    ),
                ));
            }
            Ok(id)
        };
        let unk_id = match valid_spec_id(spec_unk_id).or(unknown_piece_id) {
            Some(id) => id,
            None => lookup_special("<unk>", 0)?,
        };
        let bos_id = match valid_spec_id(spec_bos_id) {
            Some(id) => id,
            None => lookup_special("<s>", 1)?,
        };
        let eos_id = match valid_spec_id(spec_eos_id) {
            Some(id) => id,
            None => lookup_special("</s>", 2)?,
        };

        Ok(Self {
            pieces,
            piece_to_id,
            byte_pieces,
            byte_fallback,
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

    #[cfg(test)]
    pub fn encode_with_pieces(&self, text: &str) -> Vec<(i64, String)> {
        self.encode_pieces(text)
            .into_iter()
            .map(|p| {
                let text = if p.starts_with_space {
                    format!("\u{2581}{}", p.text)
                } else {
                    p.text
                };
                (p.id, text)
            })
            .collect()
    }

    /// Encodes `text` using Viterbi Unigram segmentation, returning structured pieces
    /// without BOS/EOS wrappers. Preserves literal `▁`, merges consecutive `<unk>` runs,
    /// and emits `<0xXX>` byte-fallback tokens when enabled by `TrainerSpec`.
    pub fn encode_pieces(&self, text: &str) -> Vec<EncodedPiece> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }

        let mut normalized = String::with_capacity(trimmed.len() + 8);
        let mut is_boundary: Vec<bool> = Vec::with_capacity(trimmed.len() + 8);
        for ch in trimmed.nfkc() {
            if ch.is_whitespace() {
                if !is_boundary.last().copied().unwrap_or(false) {
                    normalized.push('\u{2581}');
                    is_boundary.push(true);
                }
            } else {
                if normalized.is_empty() {
                    normalized.push('\u{2581}');
                    is_boundary.push(true);
                }
                normalized.push(ch);
                is_boundary.push(false);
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

        let mut best_score = vec![f64::NEG_INFINITY; n + 1];
        let mut best_prev = vec![(0usize, self.unk_id); n + 1];
        best_score[0] = 0.0;

        let unk_penalty = f64::from(self.min_normal_score) - 10.0;
        let unk_score = self
            .pieces
            .get(self.unk_id as usize)
            .map_or(unk_penalty, |p| {
                if p.score.is_finite() && p.score < self.min_normal_score {
                    f64::from(p.score)
                } else {
                    unk_penalty
                }
            });

        for i in 0..n {
            if best_score[i] == f64::NEG_INFINITY {
                continue;
            }
            let max_l = self.max_piece_len.min(n - i);
            for len in 1..=max_l {
                // Never match a literal user `▁` as a synthetic word-boundary marker.
                let last_idx = i + len - 1;
                let last_char = &normalized[offsets[last_idx]..offsets[last_idx + 1]];
                if last_char == "\u{2581}" && !is_boundary[last_idx] {
                    break;
                }
                let sub = &normalized[offsets[i]..offsets[i + len]];
                if let Some(&token_id) = self.piece_to_id.get(sub) {
                    let score = self
                        .pieces
                        .get(token_id as usize)
                        .map_or(unk_penalty, |p| f64::from(p.score));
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

        let mut raw_spans = Vec::new();
        let mut curr = n;
        while curr > 0 {
            let (prev, token_id) = best_prev[curr];
            raw_spans.push((prev, curr, token_id));
            curr = prev;
        }
        raw_spans.reverse();

        let mut tokens: Vec<EncodedPiece> = Vec::new();
        let mut pending_unk_space = false;
        for (start, end, token_id) in raw_spans {
            let slice = &normalized[offsets[start]..offsets[end]];
            let starts_with_space = is_boundary[start];
            let bare_slice = if starts_with_space {
                slice.strip_prefix('\u{2581}').unwrap_or(slice)
            } else {
                slice
            };

            if token_id == self.unk_id {
                if self.byte_fallback
                    && !bare_slice.is_empty()
                    && bare_slice
                        .bytes()
                        .all(|b| self.byte_pieces[usize::from(b)].is_some())
                {
                    let mut pending_space = starts_with_space || pending_unk_space;
                    pending_unk_space = false;
                    for ch in bare_slice.chars() {
                        let mut buf = [0u8; 4];
                        let bytes = ch.encode_utf8(&mut buf).as_bytes();
                        for (bi, &byte) in bytes.iter().enumerate() {
                            let byte_id = self.byte_pieces[usize::from(byte)].unwrap();
                            tokens.push(EncodedPiece {
                                id: byte_id,
                                text: if bi == 0 {
                                    ch.to_string()
                                } else {
                                    String::new()
                                },
                                starts_with_space: bi == 0 && pending_space,
                                raw_has_metaspace: false,
                                is_byte_continuation: bi > 0,
                            });
                        }
                        pending_space = false;
                    }
                    continue;
                }

                // Merge consecutive <unk> runs into a single token (standard Unigram behavior).
                if let Some(last) = tokens.last_mut()
                    && last.id == self.unk_id
                    && !last.is_byte_continuation
                {
                    if starts_with_space && !last.text.is_empty() {
                        if !bare_slice.is_empty() {
                            last.text.push(' ');
                            pending_unk_space = false;
                        } else {
                            pending_unk_space = true;
                        }
                    } else if pending_unk_space && !bare_slice.is_empty() {
                        last.text.push(' ');
                        pending_unk_space = false;
                    }
                    last.text.push_str(bare_slice);
                    continue;
                }

                let effective_space = starts_with_space || pending_unk_space;
                pending_unk_space = false;
                tokens.push(EncodedPiece {
                    id: self.unk_id,
                    text: bare_slice.to_string(),
                    starts_with_space: effective_space,
                    raw_has_metaspace: false,
                    is_byte_continuation: false,
                });
            } else {
                let effective_space = starts_with_space || pending_unk_space;
                pending_unk_space = false;
                let raw_piece = self
                    .pieces
                    .get(token_id as usize)
                    .map(|p| p.piece.as_str())
                    .unwrap_or(slice);
                let raw_has_metaspace = raw_piece.starts_with('\u{2581}');
                let text = if starts_with_space {
                    raw_piece
                        .strip_prefix('\u{2581}')
                        .unwrap_or(raw_piece)
                        .to_string()
                } else {
                    raw_piece.to_string()
                };
                tokens.push(EncodedPiece {
                    id: token_id,
                    text,
                    starts_with_space: effective_space,
                    raw_has_metaspace,
                    is_byte_continuation: false,
                });
            }
        }
        tokens
    }
}

fn parse_byte_piece(piece: &str) -> Option<u8> {
    let hex = piece.strip_prefix("<0x")?.strip_suffix('>')?;
    if hex.len() != 2 {
        return None;
    }
    u8::from_str_radix(hex, 16).ok()
}

#[derive(Default)]
struct ParsedTrainerSpec {
    model_type: Option<u64>,
    byte_fallback: Option<bool>,
    unk_id: Option<i64>,
    bos_id: Option<i64>,
    eos_id: Option<i64>,
}

fn parse_trainer_spec(bytes: &[u8]) -> Result<ParsedTrainerSpec, AsrPortError> {
    let mut idx = 0;
    let mut spec = ParsedTrainerSpec::default();
    while idx < bytes.len() {
        let (tag, new_idx) = read_varint(bytes, idx)?;
        idx = new_idx;
        let wire_type = tag & 0x7;
        let field_num = tag >> 3;
        match (field_num, wire_type) {
            (3, 0) => {
                let (val, new_idx) = read_varint(bytes, idx)?;
                idx = new_idx;
                spec.model_type = Some(val);
            }
            (35, 0) => {
                let (val, new_idx) = read_varint(bytes, idx)?;
                idx = new_idx;
                spec.byte_fallback = Some(val != 0);
            }
            (40, 0) => {
                let (val, new_idx) = read_varint(bytes, idx)?;
                idx = new_idx;
                spec.unk_id = Some(i64::from(val as i32));
            }
            (41, 0) => {
                let (val, new_idx) = read_varint(bytes, idx)?;
                idx = new_idx;
                spec.bos_id = Some(i64::from(val as i32));
            }
            (42, 0) => {
                let (val, new_idx) = read_varint(bytes, idx)?;
                idx = new_idx;
                spec.eos_id = Some(i64::from(val as i32));
            }
            _ => {
                idx = skip_field(bytes, idx, wire_type)?;
            }
        }
    }
    Ok(spec)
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
        if shift == 63 && b > 1 {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                "Protobuf varint overflow in SentencePiece model",
            ));
        }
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

    fn push_trainer_spec(buf: &mut Vec<u8>, model_type: Option<u64>, byte_fallback: bool) {
        let mut spec = Vec::new();
        if let Some(mt) = model_type {
            spec.push(0x18); // field 3, varint
            push_varint(&mut spec, mt);
        }
        if byte_fallback {
            // field 35, wire type 0 => (35 << 3) | 0 = 280
            push_varint(&mut spec, 35 << 3);
            push_varint(&mut spec, 1);
        }
        buf.push(0x12); // ModelProto field 2 (trainer_spec)
        push_varint(buf, spec.len() as u64);
        buf.extend_from_slice(&spec);
    }

    #[test]
    fn rejects_non_unigram_and_overflowing_varint() {
        let mut bpe = Vec::new();
        push_piece(&mut bpe, "<unk>", -1.0, PieceType::Unknown as u64);
        push_trainer_spec(&mut bpe, Some(2), false); // BPE = 2
        assert!(SentencePieceModel::from_bytes(&bpe).is_err());

        // 10th byte with bit 1 set overflows u64
        let bad_varint = [0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x02];
        assert!(read_varint(&bad_varint, 0).is_err());
    }

    #[test]
    fn merges_consecutive_unks_preserves_literal_marker_and_supports_byte_fallback() {
        let mut proto = Vec::new();
        push_piece(&mut proto, "<unk>", -1.0, PieceType::Unknown as u64);
        push_piece(&mut proto, "<s>", 0.0, PieceType::Control as u64);
        push_piece(&mut proto, "</s>", 0.0, PieceType::Control as u64);
        push_piece(&mut proto, "\u{2581}hi", -1.0, PieceType::Normal as u64);
        let model = SentencePieceModel::from_bytes(&proto).unwrap();

        let unk_run = model.encode_pieces("xyz");
        assert_eq!(unk_run.len(), 1);
        assert_eq!(unk_run[0].id, model.unk_id);
        assert_eq!(unk_run[0].text, "xyz");
        assert!(unk_run[0].starts_with_space);

        let literal_marker = model.encode_pieces("\u{2581}");
        assert_eq!(literal_marker.len(), 1);
        assert_eq!(literal_marker[0].text, "\u{2581}");
        assert!(literal_marker[0].starts_with_space);

        // Byte fallback enabled with full 256-byte table
        let mut bf_proto = Vec::new();
        push_piece(&mut bf_proto, "<unk>", -1.0, PieceType::Unknown as u64);
        push_piece(&mut bf_proto, "<s>", 0.0, PieceType::Control as u64);
        push_piece(&mut bf_proto, "</s>", 0.0, PieceType::Control as u64);
        push_piece(&mut bf_proto, "\u{2581}", -5.0, PieceType::Normal as u64);
        for b in 0u8..=255 {
            push_piece(
                &mut bf_proto,
                &format!("<0x{b:02X}>"),
                0.0,
                PieceType::Byte as u64,
            );
        }
        push_trainer_spec(&mut bf_proto, Some(1), true);
        let bf_model = SentencePieceModel::from_bytes(&bf_proto).unwrap();
        let pieces = bf_model.encode_pieces("é");
        // Leading `▁` token + 2 UTF-8 byte tokens (0xC3, 0xA9)
        assert_eq!(pieces.len(), 3);
        assert!(pieces[0].starts_with_space);
        assert_eq!(pieces[0].text, "");
        assert_eq!(pieces[1].text, "é");
        assert!(!pieces[1].starts_with_space);
        assert!(!pieces[1].is_byte_continuation);
        assert_eq!(pieces[2].text, "");
        assert!(pieces[2].is_byte_continuation);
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

    #[test]
    fn preserves_space_between_consecutive_oov_words_and_merges_split_trainer_specs() {
        let mut proto = Vec::new();
        push_piece(&mut proto, "<unk>", -1.0, PieceType::Unknown as u64);
        push_piece(&mut proto, "<s>", 0.0, PieceType::Control as u64);
        push_piece(&mut proto, "</s>", 0.0, PieceType::Control as u64);
        // No standalone `▁` piece and byte_fallback disabled
        let model = SentencePieceModel::from_bytes(&proto).unwrap();
        let pieces = model.encode_pieces("x y");
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].text, "x y");
        assert!(pieces[0].starts_with_space);

        // Split TrainerSpec messages: second spec omits field 35 and must not clobber byte_fallback
        let mut split_proto = Vec::new();
        push_piece(&mut split_proto, "<unk>", -1.0, PieceType::Unknown as u64);
        push_piece(&mut split_proto, "<s>", 0.0, PieceType::Control as u64);
        push_piece(&mut split_proto, "</s>", 0.0, PieceType::Control as u64);
        push_piece(
            &mut split_proto,
            "\u{2581}é",
            -1.0,
            PieceType::Normal as u64,
        );
        push_trainer_spec(&mut split_proto, Some(1), true);
        let spec_only_type = [0x18u8, 0x01]; // field 3 = 1, field 35 omitted
        split_proto.push(0x12);
        push_varint(&mut split_proto, spec_only_type.len() as u64);
        split_proto.extend_from_slice(&spec_only_type);
        let split_model = SentencePieceModel::from_bytes(&split_proto).unwrap();
        assert!(split_model.byte_fallback);
        // NFD input "e\u{0301}" normalizes via NFKC to match NFC piece "▁é"
        assert_eq!(split_model.encode_pieces("e\u{0301}")[0].id, 3);
    }

    #[test]
    fn preserves_space_after_unk_before_known_piece_without_metaspace() {
        let mut proto = Vec::new();
        push_piece(&mut proto, "<unk>", -1.0, PieceType::Unknown as u64);
        push_piece(&mut proto, "<s>", 0.0, PieceType::Control as u64);
        push_piece(&mut proto, "</s>", 0.0, PieceType::Control as u64);
        // Vocab has "hi" without leading ▁ and no standalone ▁
        push_piece(&mut proto, "hi", -1.0, PieceType::Normal as u64);
        let model = SentencePieceModel::from_bytes(&proto).unwrap();

        let pieces = model.encode_pieces("x hi");
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[0].id, model.unk_id);
        assert_eq!(pieces[0].text, "x");
        assert!(pieces[0].starts_with_space);
        assert!(!pieces[0].raw_has_metaspace);
        assert_eq!(pieces[1].id, 3);
        assert_eq!(pieces[1].text, "hi");
        assert!(pieces[1].starts_with_space);
        assert!(!pieces[1].raw_has_metaspace);
    }
}
