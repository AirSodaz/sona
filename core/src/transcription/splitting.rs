use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::text::cjk::is_cjk_char;
use crate::transcription::transcript::{
    TranscriptSegment, TranscriptTiming, TranscriptTimingLevel, TranscriptTimingSource,
    TranscriptTimingUnit, ensure_transcript_segment_timing,
};

#[cfg(feature = "specta")]
use specta::Type;

const MAX_SEGMENT_LENGTH_CJK: usize = 36;
const MAX_SEGMENT_LENGTH_WESTERN: usize = 84;
const MIN_SUBTITLE_LENGTH_CJK: usize = 6;
const MIN_SUBTITLE_LENGTH_WESTERN: usize = 14;

/// Gaps strictly larger than this threshold (seconds) are preserved between split segments,
/// with up to `MAX_LEAD_PAD_SECONDS` lead-in and `MAX_TAIL_PAD_SECONDS` readable tail padding.
pub const GAP_PRESERVE_THRESHOLD_SECONDS: f64 = 0.30;
pub const MAX_LEAD_PAD_SECONDS: f64 = 0.10;
pub const MAX_TAIL_PAD_SECONDS: f64 = 0.15;

/// Minimum acoustic pause (seconds) between adjacent timed units to qualify as a hard
/// break boundary in subtitle mode (when both sides are non-trivial).
const HARD_PAUSE_SPLIT_SECONDS: f64 = 1.0;
/// Minimum acoustic pause (seconds) to act as a preferred soft break point in balanced DP.
const SOFT_PAUSE_SPLIT_SECONDS: f64 = 0.35;

const ABBREVIATIONS: &[&str] = &[
    "mr", "mrs", "ms", "dr", "prof", "sr", "jr", "st", "vs", "etc", "no", "op", "vol", "fig",
    "inc", "ltd", "co", "dept",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimingPrecision {
    /// Fine-grained token/word units with explicit spoken durations (`[start, end]`).
    ExactSpan,
    /// Token/subword start timestamps without true durations (e.g. CTC / Paraformer / SenseVoice).
    StartOnly,
    /// Multi-word / coarse anchor units (or mid-unit split inside a multi-char unit).
    CoarseAnchor,
    /// Segment-level timing only (`[segment.start, segment.end]`).
    SegmentOnly,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct SplitTranscriptSegmentResult {
    pub segment_left: TranscriptSegment,
    pub segment_right: TranscriptSegment,
}

#[derive(Clone, Debug)]
struct CanonicalUnit {
    text: String,
    start: f64,
    end: f64,
    legacy_token_range: Option<Range<usize>>,
}

#[derive(Clone, Debug)]
struct NormalizedChar {
    ch: char,
    /// Byte offset in the plain-text string (start of original char).
    byte_start: usize,
    /// Byte offset in the plain-text string (end of original char).
    byte_end: usize,
    /// For unit streams: index into `units`. Unused for target plain-text stream.
    unit_idx: usize,
    /// Normalized char index within `units[unit_idx]`.
    unit_char_pos: usize,
}

#[derive(Clone, Copy, Debug)]
struct AlignedCharAnchor {
    text_byte_start: usize,
    text_byte_end: usize,
    unit_idx: usize,
    unit_char_pos: usize,
    unit_char_total: usize,
}

#[derive(Clone, Debug)]
struct SegmentTimingContext {
    precision: TimingPrecision,
    source: TranscriptTimingSource,
    units: Vec<CanonicalUnit>,
    /// True if legacy `tokens` / `timestamps` arrays on the original segment match 1:1 with `units`.
    legacy_aligned_to_units: bool,
}

fn safe_clamp(value: f64, min: f64, max: f64) -> f64 {
    let lo = if min.is_finite() { min } else { 0.0 };
    let hi = if max.is_finite() { max.max(lo) } else { lo };
    if !value.is_finite() {
        return lo;
    }
    value.clamp(lo, hi)
}

/// Strips simple HTML tags and decodes common HTML entities so rich-text desktop segments
/// can be aligned accurately against plain timing units.
pub fn strip_html_to_plain_text(input: &str) -> String {
    if !input.contains('<') && !input.contains('&') {
        return input.to_string();
    }

    let mut stripped = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(next_b) = bytes.get(i + 1).copied()
            && (next_b.is_ascii_alphabetic() || next_b == b'/' || next_b == b'!')
            && let Some(rel_close) = input[i + 1..].find('>')
        {
            let close_idx = i + 1 + rel_close;
            // Ensure no nested unclosed '<' inside the candidate tag.
            if !input[i + 1..close_idx].contains('<') {
                i = close_idx + 1;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap();
        stripped.push(ch);
        i += ch.len_utf8();
    }

    if !stripped.contains('&') {
        return stripped;
    }

    decode_basic_html_entities(&stripped)
}

fn decode_basic_html_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some(rel_semi) = text[i..].find(';')
        {
            let entity = &text[i..=i + rel_semi];
            if let Some(decoded) = decode_single_entity(entity) {
                out.push_str(&decoded);
                i += rel_semi + 1;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn decode_single_entity(entity: &str) -> Option<String> {
    match entity.to_ascii_lowercase().as_str() {
        "&nbsp;" => Some(" ".to_string()),
        "&amp;" => Some("&".to_string()),
        "&lt;" => Some("<".to_string()),
        "&gt;" => Some(">".to_string()),
        "&quot;" => Some("\"".to_string()),
        "&#39;" | "&apos;" => Some("'".to_string()),
        lower if lower.starts_with("&#x") && lower.ends_with(';') => {
            let hex = &lower[3..lower.len() - 1];
            let cp = u32::from_str_radix(hex, 16).ok()?;
            let ch = char::from_u32(cp)?;
            Some(if ch == '\u{00a0}' {
                " ".to_string()
            } else {
                ch.to_string()
            })
        }
        lower if lower.starts_with("&#") && lower.ends_with(';') => {
            let dec = &lower[2..lower.len() - 1];
            let cp = dec.parse::<u32>().ok()?;
            let ch = char::from_u32(cp)?;
            Some(if ch == '\u{00a0}' {
                " ".to_string()
            } else {
                ch.to_string()
            })
        }
        _ => None,
    }
}

/// Decouples inter-word / inter-sentence silence from start-only timestamps so a long pause
/// before the next token does not get absorbed into the preceding token's spoken end.
pub fn regularize_start_only_windows(
    tokens: &[String],
    timestamps: &[f32],
    segment_start: f64,
    segment_end: f64,
) -> Vec<(f64, f64)> {
    let n = tokens.len().min(timestamps.len());
    if n == 0 {
        return Vec::new();
    }

    let safe_start = if segment_start.is_finite() {
        segment_start.max(0.0)
    } else {
        0.0
    };
    let safe_end = if segment_end.is_finite() {
        segment_end.max(safe_start)
    } else {
        safe_start
    };

    // Estimate median speaking rate (seconds per acoustic weight) from non-pause intervals.
    let mut rates = Vec::with_capacity(n);
    for i in 0..n {
        let ts = safe_clamp(timestamps[i] as f64, safe_start, safe_end);
        let next_ts = if i + 1 < n {
            safe_clamp(timestamps[i + 1] as f64, ts, safe_end)
        } else {
            safe_end
        };
        let gap = (next_ts - ts).max(0.0);
        let weight = token_speech_weight(&tokens[i]).max(0.25);
        if gap > 0.01 && gap / weight < 0.85 {
            rates.push(gap / weight);
        }
    }

    let sec_per_weight = if rates.is_empty() {
        0.22
    } else {
        rates.sort_by(|a, b| a.total_cmp(b));
        safe_clamp(rates[rates.len() / 2], 0.08, 0.45)
    };

    let mut windows = Vec::with_capacity(n);
    for i in 0..n {
        let start = safe_clamp(timestamps[i] as f64, safe_start, safe_end);
        let next_start = if i + 1 < n {
            safe_clamp(timestamps[i + 1] as f64, start, safe_end)
        } else {
            safe_end
        };
        let raw_span = (next_start - start).max(0.0);
        let weight = token_speech_weight(&tokens[i]).max(0.35);
        let max_spoken = (weight * sec_per_weight * 1.8).clamp(0.12, 0.90 * weight.max(1.0));
        let end = if raw_span > max_spoken + 0.15 {
            (start + max_spoken).min(next_start)
        } else {
            next_start
        };
        windows.push((start, end.max(start)));
    }

    windows
}

fn looks_like_synthesized_durations(
    tokens: &[String],
    timestamps: &[f32],
    durations: &[f32],
    segment_end: f64,
) -> bool {
    if timestamps.is_empty()
        || timestamps.len() != durations.len()
        || tokens.len() != timestamps.len()
    {
        return false;
    }

    if timestamps.len() == 1 {
        let d = (durations[0] as f64).max(0.0);
        let expected = (segment_end - timestamps[0] as f64).max(0.0);
        let weight = token_speech_weight(&tokens[0]).max(1.0);
        let threshold = (weight * 1.2).max(3.5);
        return d > threshold && (d - expected).abs() <= 0.015;
    }

    let mut checked = 0usize;
    let mut exact_next_matches = 0usize;
    let mut positive_durs = Vec::with_capacity(durations.len());
    let mut max_dur = 0.0f64;

    for i in 0..timestamps.len() {
        let d = (durations[i] as f64).max(0.0);
        if d > 0.01 {
            positive_durs.push(d);
        }
        if d > max_dur {
            max_dur = d;
        }
        let next = if i + 1 < timestamps.len() {
            timestamps[i + 1] as f64
        } else {
            segment_end
        };
        let expected = (next - timestamps[i] as f64).max(0.0);
        checked += 1;
        if (d - expected).abs() <= 0.015 {
            exact_next_matches += 1;
        }
    }

    if positive_durs.is_empty() {
        return false;
    }
    positive_durs.sort_by(|a, b| a.total_cmp(b));
    let median_dur = positive_durs[(positive_durs.len() - 1) / 2];

    // Only treat durations as synthesized-with-swallowed-silence if virtually all durations
    // equal `next_ts - ts` AND there is a genuine outlier pause (>1.5s and >3x median).
    max_dur > 1.5
        && max_dur > median_dur * 3.0
        && checked >= 2
        && exact_next_matches * 10 >= checked * 9
}

fn has_degenerate_timestamps(units: &[CanonicalUnit], safe_start: f64, safe_end: f64) -> bool {
    if units.len() <= 1 || safe_end - safe_start <= 0.5 {
        return false;
    }
    let first_start = units.first().map(|u| u.start).unwrap_or(safe_start);
    let last_start = units.last().map(|u| u.start).unwrap_or(first_start);
    if (last_start - first_start).abs() >= 1e-4 {
        return false;
    }
    // Identical start timestamps across all units: if every non-final unit has zero span
    // (e.g. from `synthesize_durations` giving `[0, 0, ..., segment_dur]`), the token
    // timestamps carry no intra-segment timing information.
    let all_non_final_zero_span = units[..units.len() - 1]
        .iter()
        .all(|u| (u.end - u.start).abs() < 1e-4);
    if all_non_final_zero_span {
        return true;
    }
    let max_end = units.iter().map(|u| u.end).fold(first_start, f64::max);
    (max_end - first_start) < (safe_end - safe_start) * 0.5
}

fn canonicalize_unit_monotonicity(units: &mut [CanonicalUnit], safe_start: f64, safe_end: f64) {
    let mut prev_start = safe_start;
    for i in 0..units.len() {
        let s = safe_clamp(units[i].start, prev_start, safe_end);
        let e = safe_clamp(units[i].end, s, safe_end);
        units[i].start = s;
        units[i].end = e;
        if i > 0 && units[i - 1].end > s {
            units[i - 1].end = s.max(units[i - 1].start);
        }
        prev_start = s;
    }
}

fn extract_timing_context(segment: &TranscriptSegment) -> SegmentTimingContext {
    let safe_start = segment.start.max(0.0);
    let safe_end = segment.end.max(safe_start);

    // Prefer structured `timing.units` when it is Token-level with usable units.
    if let Some(timing) = segment.timing.as_ref()
        && timing.level == TranscriptTimingLevel::Token
        && !timing.units.is_empty()
    {
        let has_matching_legacy = segment
            .tokens
            .as_ref()
            .zip(segment.timestamps.as_ref())
            .is_some_and(|(toks, ts)| !toks.is_empty() && toks.len() == ts.len());

        let legacy_is_start_only = segment
            .tokens
            .as_ref()
            .zip(segment.timestamps.as_ref())
            .is_some_and(|(toks, ts)| {
                toks.len() == ts.len()
                    && match segment.durations.as_deref() {
                        None => true,
                        Some(durs) if durs.len() != toks.len() => true,
                        Some(durs) => looks_like_synthesized_durations(toks, ts, durs, safe_end),
                    }
            });

        // Only re-regularize structured timing units when legacy metadata proves this segment
        // came from start-only timestamps (no explicit durations or synthesized-pause durations).
        let units_look_start_only = legacy_is_start_only;

        let mut units: Vec<CanonicalUnit> = if units_look_start_only && !timing.units.is_empty() {
            let texts: Vec<String> = timing.units.iter().map(|u| u.text.clone()).collect();
            let starts: Vec<f32> = timing.units.iter().map(|u| u.start as f32).collect();
            let regularized = regularize_start_only_windows(&texts, &starts, safe_start, safe_end);
            timing
                .units
                .iter()
                .zip(regularized)
                .enumerate()
                .map(|(idx, (u, (s, e)))| CanonicalUnit {
                    text: u.text.clone(),
                    start: s,
                    end: e,
                    legacy_token_range: if has_matching_legacy
                        && segment
                            .tokens
                            .as_ref()
                            .is_some_and(|t| t.len() == timing.units.len())
                    {
                        Some(idx..idx + 1)
                    } else {
                        None
                    },
                })
                .collect()
        } else {
            timing
                .units
                .iter()
                .enumerate()
                .map(|(idx, u)| {
                    let s = safe_clamp(u.start, safe_start, safe_end);
                    let e = safe_clamp(u.end, s, safe_end);
                    CanonicalUnit {
                        text: u.text.clone(),
                        start: s,
                        end: e,
                        legacy_token_range: if has_matching_legacy
                            && segment
                                .tokens
                                .as_ref()
                                .is_some_and(|t| t.len() == timing.units.len())
                        {
                            Some(idx..idx + 1)
                        } else {
                            None
                        },
                    }
                })
                .collect()
        };

        // Ensure monotonic non-overlapping starts/ends in canonical units.
        canonicalize_unit_monotonicity(&mut units, safe_start, safe_end);

        if has_degenerate_timestamps(&units, safe_start, safe_end) {
            return SegmentTimingContext {
                precision: TimingPrecision::SegmentOnly,
                source: timing.source,
                units: Vec::new(),
                legacy_aligned_to_units: false,
            };
        }

        let precision = classify_units_precision(&units, units_look_start_only);
        let legacy_aligned_to_units = has_matching_legacy
            && segment
                .tokens
                .as_ref()
                .is_some_and(|t| t.len() == units.len());

        return SegmentTimingContext {
            precision,
            source: timing.source,
            units,
            legacy_aligned_to_units,
        };
    }

    // Fallback to legacy `tokens` + `timestamps` if present (e.g., before `ensure_transcript_segment_timing`).
    if let (Some(tokens), Some(timestamps)) =
        (segment.tokens.as_deref(), segment.timestamps.as_deref())
        && !tokens.is_empty()
        && tokens.len() == timestamps.len()
    {
        let explicit_durations = segment
            .durations
            .as_deref()
            .filter(|d| d.len() == tokens.len());
        let is_start_only = match explicit_durations {
            None => true,
            Some(durs) => looks_like_synthesized_durations(tokens, timestamps, durs, safe_end),
        };

        let windows: Vec<(f64, f64)> = if is_start_only {
            regularize_start_only_windows(tokens, timestamps, safe_start, safe_end)
        } else {
            let durs = explicit_durations.unwrap();
            timestamps
                .iter()
                .enumerate()
                .map(|(i, ts)| {
                    let s = safe_clamp(*ts as f64, safe_start, safe_end);
                    let dur = if durs[i].is_finite() {
                        (durs[i] as f64).max(0.0)
                    } else {
                        0.0
                    };
                    let e = safe_clamp(s + dur, s, safe_end);
                    (s, e)
                })
                .collect()
        };

        let mut units: Vec<CanonicalUnit> = tokens
            .iter()
            .zip(windows)
            .enumerate()
            .map(|(idx, (tok, (s, e)))| CanonicalUnit {
                text: tok.clone(),
                start: s,
                end: e,
                legacy_token_range: Some(idx..idx + 1),
            })
            .collect();

        canonicalize_unit_monotonicity(&mut units, safe_start, safe_end);

        if has_degenerate_timestamps(&units, safe_start, safe_end) {
            return SegmentTimingContext {
                precision: TimingPrecision::SegmentOnly,
                source: TranscriptTimingSource::Model,
                units: Vec::new(),
                legacy_aligned_to_units: false,
            };
        }

        let precision = classify_units_precision(&units, is_start_only);
        return SegmentTimingContext {
            precision,
            source: TranscriptTimingSource::Model,
            units,
            legacy_aligned_to_units: true,
        };
    }

    SegmentTimingContext {
        precision: TimingPrecision::SegmentOnly,
        source: segment
            .timing
            .as_ref()
            .map(|t| t.source)
            .unwrap_or(TranscriptTimingSource::Derived),
        units: Vec::new(),
        legacy_aligned_to_units: false,
    }
}

fn classify_units_precision(units: &[CanonicalUnit], start_only: bool) -> TimingPrecision {
    if units.is_empty() {
        return TimingPrecision::SegmentOnly;
    }
    let total_words_or_cjk: usize = units
        .iter()
        .map(|u| count_semantic_tokens(&u.text).max(usize::from(!u.text.trim().is_empty())))
        .sum();
    let non_empty_units = units
        .iter()
        .filter(|u| !u.text.trim().is_empty())
        .count()
        .max(1);
    if total_words_or_cjk > non_empty_units * 2 {
        return TimingPrecision::CoarseAnchor;
    }
    if start_only {
        TimingPrecision::StartOnly
    } else {
        TimingPrecision::ExactSpan
    }
}

fn count_semantic_tokens(text: &str) -> usize {
    let mut count = 0usize;
    let mut in_word = false;
    for ch in text.chars() {
        if is_cjk_char(ch) {
            if in_word {
                count += 1;
                in_word = false;
            }
            count += 1;
        } else if ch.is_alphanumeric() {
            in_word = true;
        } else if in_word {
            count += 1;
            in_word = false;
        }
    }
    if in_word {
        count += 1;
    }
    count
}

fn extract_normalized_text_chars(plain_text: &str) -> Vec<NormalizedChar> {
    let mut out = Vec::with_capacity(plain_text.len());
    for (byte_start, ch) in plain_text.char_indices() {
        let byte_end = byte_start + ch.len_utf8();
        for lower in ch.to_lowercase() {
            if lower.is_alphanumeric() {
                out.push(NormalizedChar {
                    ch: lower,
                    byte_start,
                    byte_end,
                    unit_idx: 0,
                    unit_char_pos: 0,
                });
            }
        }
    }
    out
}

fn extract_normalized_unit_chars(units: &[CanonicalUnit]) -> (Vec<NormalizedChar>, Vec<usize>) {
    let mut out = Vec::new();
    let mut unit_char_totals = vec![0usize; units.len()];
    for (unit_idx, unit) in units.iter().enumerate() {
        let plain = strip_html_to_plain_text(&unit.text);
        let mut local_idx = 0usize;
        for (byte_start, ch) in plain.char_indices() {
            let byte_end = byte_start + ch.len_utf8();
            for lower in ch.to_lowercase() {
                if lower.is_alphanumeric() {
                    out.push(NormalizedChar {
                        ch: lower,
                        byte_start,
                        byte_end,
                        unit_idx,
                        unit_char_pos: local_idx,
                    });
                    local_idx += 1;
                }
            }
        }
        unit_char_totals[unit_idx] = local_idx;
    }
    (out, unit_char_totals)
}

/// Globally aligns normalized characters of `plain_text` to `units` using Banded Needleman-Wunsch DP.
/// Returns `None` if either stream is empty or text has diverged too heavily (>55% edit distance).
fn align_plain_text_to_units(
    plain_text: &str,
    units: &[CanonicalUnit],
) -> Option<Vec<AlignedCharAnchor>> {
    let text_chars = extract_normalized_text_chars(plain_text);
    let (unit_chars, unit_totals) = extract_normalized_unit_chars(units);

    let n = text_chars.len();
    let m = unit_chars.len();
    if n == 0 || m == 0 {
        return None;
    }

    // Fast path: exact character-by-character identity (most common in unedited ASR output).
    if n == m
        && text_chars
            .iter()
            .zip(&unit_chars)
            .all(|(a, b)| a.ch == b.ch)
    {
        return Some(
            text_chars
                .iter()
                .zip(&unit_chars)
                .map(|(tc, uc)| AlignedCharAnchor {
                    text_byte_start: tc.byte_start,
                    text_byte_end: tc.byte_end,
                    unit_idx: uc.unit_idx,
                    unit_char_pos: uc.unit_char_pos,
                    unit_char_total: unit_totals[uc.unit_idx].max(1),
                })
                .collect(),
        );
    }

    // A length mismatch is a lower bound on edit distance. Reject heavily
    // rewritten text before allocating a wide band, even for short token lists.
    let diff = n.abs_diff(m);
    if diff as f64 > n.max(m) as f64 * 0.55 {
        return None;
    }
    let band = (diff + 24).max(32).min(n.max(m));
    let width = band.checked_mul(2)?.checked_add(1)?;
    const MAX_ALIGNMENT_CELLS: usize = 4 * 1024 * 1024;
    let cells = n.checked_add(1)?.checked_mul(width)?;
    if cells > MAX_ALIGNMENT_CELLS {
        return None;
    }

    // Scores need just two rows. Keep one byte per cell for traceback.
    // Column k = i + band - j, so diag, up and left are k, k-1 and k+1.
    let inf = u32::MAX / 4;
    let mut previous = vec![inf; width];
    let mut current = vec![inf; width];
    let mut back = vec![0u8; cells];
    for j in 0..=m.min(band) {
        previous[band - j] = j as u32;
        back[band - j] = 2;
    }
    for i in 1..=n {
        current.fill(inf);
        if i <= band {
            current[i + band] = i as u32;
            back[i * width + i + band] = 1;
        }
        for j in i.saturating_sub(band).max(1)..=(i + band).min(m) {
            let k = i + band - j;
            let sub_cost = if text_chars[i - 1].ch == unit_chars[j - 1].ch {
                0
            } else {
                2
            };
            let mut best = previous[k] + sub_cost;
            let mut dir = 0;
            if k > 0 && previous[k - 1] + 1 < best {
                best = previous[k - 1] + 1;
                dir = 1;
            }
            if k + 1 < width && current[k + 1] + 1 < best {
                best = current[k + 1] + 1;
                dir = 2;
            }
            current[k] = best;
            back[i * width + k] = dir;
        }
        std::mem::swap(&mut previous, &mut current);
    }
    let final_cost = previous[n + band - m];
    let max_len = n.max(m) as f64;
    // Divergence guard: if edit cost implies >55% mismatch (e.g. completely rewritten text),
    // gracefully fall back to acoustic-weighted segment interpolation.
    if final_cost >= inf || (final_cost as f64) > max_len * 1.10 {
        return None;
    }

    let mut anchors = Vec::with_capacity(n);
    let mut i = n;
    let mut j = m;
    while i > 0 || j > 0 {
        let dir = back[i * width + (i + band - j)];
        match dir {
            0 if i > 0 && j > 0 => {
                let tc = &text_chars[i - 1];
                let uc = &unit_chars[j - 1];
                if tc.ch == uc.ch {
                    anchors.push(AlignedCharAnchor {
                        text_byte_start: tc.byte_start,
                        text_byte_end: tc.byte_end,
                        unit_idx: uc.unit_idx,
                        unit_char_pos: uc.unit_char_pos,
                        unit_char_total: unit_totals[uc.unit_idx].max(1),
                    });
                }
                i -= 1;
                j -= 1;
            }
            1 if i > 0 => {
                i -= 1;
            }
            2 if j > 0 => {
                j -= 1;
            }
            _ => {
                if i > 0 {
                    i -= 1;
                } else {
                    j -= 1;
                }
            }
        }
    }

    anchors.reverse();
    if anchors.is_empty() {
        None
    } else {
        Some(anchors)
    }
}

/// Computes acoustic speech weight of a token (excluding prosodic trailing pauses).
fn token_speech_weight(text: &str) -> f64 {
    let (speech, _pause) = measure_acoustic_weights(text);
    speech
}

fn is_strong_pause_char(ch: char) -> bool {
    matches!(ch, '.' | '?' | '!' | '\u{3002}' | '\u{FF01}' | '\u{FF1F}')
}

fn is_medium_pause_char(ch: char) -> bool {
    matches!(ch, '\u{2026}' | '\u{2014}')
}

fn is_weak_pause_char(ch: char) -> bool {
    matches!(
        ch,
        ',' | ';' | ':' | '\u{FF0C}' | '\u{FF1B}' | '\u{FF1A}' | '\u{3001}'
    )
}

fn is_latin_vowel(ch: char) -> bool {
    matches!(ch.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
}

fn estimate_latin_word_syllables(word: &str) -> f64 {
    let chars: Vec<char> = word.chars().collect();
    if chars.is_empty() {
        return 0.0;
    }
    if chars.len() <= 2 {
        return 1.0;
    }
    let mut groups = 0usize;
    let mut prev_vowel = false;
    for &ch in &chars {
        let v = is_latin_vowel(ch);
        if v && !prev_vowel {
            groups += 1;
        }
        prev_vowel = v;
    }
    // Silent trailing 'e' heuristic for English words > 3 chars.
    if chars.last().is_some_and(|c| c.eq_ignore_ascii_case(&'e')) && groups > 1 {
        groups -= 1;
    }
    let est = groups.max(1) as f64;
    est.clamp(1.0, (chars.len() as f64 / 2.0).max(1.0))
}

/// Returns `(speech_weight, trailing_pause_weight)` for a plain-text span.
/// Punctuation pauses inside the span add to total weight; pauses at the very end are
/// separated into `trailing_pause_weight` so splitting right after punctuation keeps
/// the spoken end tight before the pause.
fn measure_acoustic_weights(plain_text: &str) -> (f64, f64) {
    let mut speech = 0.0f64;
    let mut pending_pause = 0.0f64;

    let chars: Vec<char> = plain_text.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if is_cjk_char(ch) {
            speech += pending_pause;
            pending_pause = 0.0;
            speech += 1.0;
            i += 1;
        } else if ch.is_numeric() {
            speech += pending_pause;
            pending_pause = 0.0;
            speech += 0.85;
            i += 1;
        } else if ch.is_alphabetic() {
            speech += pending_pause;
            pending_pause = 0.0;
            let start = i;
            while i < chars.len() && chars[i].is_alphabetic() && !is_cjk_char(chars[i]) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            if word.is_ascii() {
                speech += estimate_latin_word_syllables(&word);
            } else {
                speech += (word.chars().count() as f64 * 0.45).max(1.0);
            }
        } else if is_strong_pause_char(ch) {
            // Avoid counting decimal points (e.g. "3.14") as sentence pauses.
            let is_decimal = ch == '.'
                && i > 0
                && i + 1 < chars.len()
                && chars[i - 1].is_numeric()
                && chars[i + 1].is_numeric();
            if !is_decimal {
                pending_pause = pending_pause.max(1.6);
            }
            i += 1;
        } else if is_medium_pause_char(ch) {
            pending_pause = pending_pause.max(1.2);
            i += 1;
        } else if is_weak_pause_char(ch) {
            pending_pause = pending_pause.max(0.7);
            i += 1;
        } else {
            i += 1;
        }
    }

    (speech, pending_pause)
}

/// Applies the tight-speech-bounds + readable tail-pad policy across a boundary:
/// - If `gap > 0.30s`: preserve silence gap, adding up to `0.15s` tail pad to `left_end`.
/// - If `gap <= 0.30s`: join contiguously at midpoint (never clipping either side).
pub fn resolve_boundary_with_gap_policy(
    left_speech_end: f64,
    right_speech_start: f64,
    min_time: f64,
    max_time: f64,
) -> (f64, f64) {
    let safe_min = if min_time.is_finite() {
        min_time.max(0.0)
    } else {
        0.0
    };
    let safe_max = if max_time.is_finite() {
        max_time.max(safe_min)
    } else {
        safe_min
    };
    let l = safe_clamp(left_speech_end, safe_min, safe_max);
    let r = safe_clamp(right_speech_start, l, safe_max);
    let gap = r - l;

    if gap > GAP_PRESERVE_THRESHOLD_SECONDS {
        let left_end = (l + MAX_TAIL_PAD_SECONDS).min(r);
        (left_end, r)
    } else {
        let join = safe_clamp(l + gap * 0.5, safe_min, safe_max);
        (join, join)
    }
}

/// Interpolates `(left_speech_end, right_speech_start)` inside a single time span `[t0, t1]`
/// using the acoustic syllable + prosodic-pause model.
fn interpolate_weighted_boundary(
    left_plain: &str,
    right_plain: &str,
    t0: f64,
    t1: f64,
) -> (f64, f64) {
    let safe_t0 = t0.max(0.0);
    let safe_t1 = t1.max(safe_t0);
    let duration = safe_t1 - safe_t0;
    if duration <= 0.0 {
        return (safe_t0, safe_t0);
    }

    let (left_speech, left_pause) = measure_acoustic_weights(left_plain);
    let (right_speech, right_pause) = measure_acoustic_weights(right_plain);
    let total = left_speech + left_pause + right_speech + right_pause;
    boundary_from_weights(left_speech, left_pause, total, safe_t0, safe_t1)
}

fn boundary_from_weights(
    left_speech: f64,
    left_pause: f64,
    total: f64,
    safe_t0: f64,
    safe_t1: f64,
) -> (f64, f64) {
    let duration = safe_t1 - safe_t0;
    if total <= 0.0 {
        let mid = safe_t0 + duration * 0.5;
        return (mid, mid);
    }

    let speech_end = safe_t0 + (left_speech / total) * duration;
    let right_start = safe_t0 + ((left_speech + left_pause) / total) * duration;
    resolve_boundary_with_gap_policy(speech_end, right_start, safe_t0, safe_t1)
}

/// Resolves exact boundary `(left_end, right_start)` at a byte offset in `plain_text`
/// using aligned anchors + canonical units (or Tier 4 weighted fallback).
fn resolve_split_boundary(
    plain_text: &str,
    split_byte: usize,
    segment_start: f64,
    segment_end: f64,
    ctx: &SegmentTimingContext,
    anchors: Option<&[AlignedCharAnchor]>,
) -> (f64, f64) {
    let safe_start = segment_start.max(0.0);
    let safe_end = segment_end.max(safe_start);
    let split_byte = split_byte.min(plain_text.len());
    let left_plain = &plain_text[..split_byte];
    let right_plain = &plain_text[split_byte..];

    let Some(anchors) = anchors else {
        return interpolate_weighted_boundary(left_plain, right_plain, safe_start, safe_end);
    };
    if anchors.is_empty() || ctx.units.is_empty() || ctx.precision == TimingPrecision::SegmentOnly {
        return interpolate_weighted_boundary(left_plain, right_plain, safe_start, safe_end);
    }

    // Find the last anchor strictly on the left (`text_byte_end <= split_byte`)
    // and the first anchor strictly on the right (`text_byte_start >= split_byte`).
    let left_anchor = anchors[..anchors.partition_point(|a| a.text_byte_end <= split_byte)].last();
    let right_anchor = anchors.get(anchors.partition_point(|a| a.text_byte_start < split_byte));

    match (left_anchor, right_anchor) {
        (Some(la), Some(ra)) => {
            if la.unit_idx == ra.unit_idx {
                // Split falls INSIDE a single unit (e.g. coarse phrase/word unit or ITN merged token).
                let unit = &ctx.units[la.unit_idx];
                let first = anchors.partition_point(|a| a.unit_idx < la.unit_idx);
                let after = anchors.partition_point(|a| a.unit_idx <= la.unit_idx);
                let unit_start_byte = anchors[first].text_byte_start;
                let unit_end_byte = anchors[after - 1].text_byte_end;
                let sub_left =
                    &plain_text[unit_start_byte..split_byte.clamp(unit_start_byte, unit_end_byte)];
                let sub_right =
                    &plain_text[split_byte.clamp(unit_start_byte, unit_end_byte)..unit_end_byte];
                return interpolate_weighted_boundary(sub_left, sub_right, unit.start, unit.end);
            }

            // Check if there is unaligned text between `la.text_byte_end` and `ra.text_byte_start`
            // (e.g. user inserted a phrase or ITN expanded between two matched anchors).
            let between_left = &plain_text[la.text_byte_end..split_byte];
            let between_right = &plain_text[split_byte..ra.text_byte_start];
            let has_unaligned_speech =
                token_speech_weight(between_left) > 0.0 || token_speech_weight(between_right) > 0.0;

            let left_unit = &ctx.units[la.unit_idx];
            let right_unit = &ctx.units[ra.unit_idx];

            // Compute exact end of left anchor (interpolated if la didn't reach end of left_unit)
            let la_end_time = if la.unit_char_pos + 1 >= la.unit_char_total {
                left_unit.end
            } else {
                let frac = (la.unit_char_pos + 1) as f64 / la.unit_char_total.max(1) as f64;
                left_unit.start + (left_unit.end - left_unit.start) * frac
            };
            // Compute exact start of right anchor (interpolated if ra doesn't start at 0 of right_unit)
            let ra_start_time = if ra.unit_char_pos == 0 {
                right_unit.start
            } else {
                let frac = ra.unit_char_pos as f64 / ra.unit_char_total.max(1) as f64;
                right_unit.start + (right_unit.end - right_unit.start) * frac
            };

            if has_unaligned_speech {
                // Anchor-constrained interpolation across the gap between matched anchors.
                return interpolate_weighted_boundary(
                    between_left,
                    between_right,
                    la_end_time,
                    ra_start_time.max(la_end_time),
                );
            }

            resolve_boundary_with_gap_policy(la_end_time, ra_start_time, safe_start, safe_end)
        }
        (None, Some(ra)) => {
            // Split is before the first matched anchor (leading inserted text).
            let right_unit = &ctx.units[ra.unit_idx];
            let ra_start = right_unit.start;
            let span_right = &plain_text[split_byte..ra.text_byte_start];
            if token_speech_weight(left_plain) > 0.0 && ra_start > safe_start {
                return interpolate_weighted_boundary(left_plain, span_right, safe_start, ra_start);
            }
            interpolate_weighted_boundary(left_plain, right_plain, safe_start, safe_end)
        }
        (Some(la), None) => {
            // Split is after the last matched anchor (trailing inserted text).
            let left_unit = &ctx.units[la.unit_idx];
            let la_end = left_unit.end;
            let span_left = &plain_text[la.text_byte_end..split_byte];
            if token_speech_weight(right_plain) > 0.0 && safe_end > la_end {
                return interpolate_weighted_boundary(span_left, right_plain, la_end, safe_end);
            }
            interpolate_weighted_boundary(left_plain, right_plain, safe_start, safe_end)
        }
        (None, None) => {
            interpolate_weighted_boundary(left_plain, right_plain, safe_start, safe_end)
        }
    }
}

/// Projects timing units for a child slice `[slice_start_byte..slice_end_byte]` of `plain_text`.
fn slice_timing_for_range(
    plain_text: &str,
    byte_range: Range<usize>,
    child_start: f64,
    child_end: f64,
    ctx: &SegmentTimingContext,
    anchors: Option<&[AlignedCharAnchor]>,
) -> Option<TranscriptTiming> {
    if ctx.precision == TimingPrecision::SegmentOnly || ctx.units.is_empty() {
        return None;
    }
    let anchors = anchors?;

    let start = anchors.partition_point(|a| a.text_byte_start < byte_range.start);
    let end = anchors.partition_point(|a| a.text_byte_end <= byte_range.end);
    let slice_anchors = anchors.get(start..end)?;
    if slice_anchors.is_empty() {
        return None;
    }

    let slice_raw = &plain_text[byte_range.clone()];
    let leading_ws = slice_raw.len() - slice_raw.trim_start().len();
    let trailing_ws = slice_raw.len() - slice_raw.trim_end().len();
    let trimmed_start = byte_range.start + leading_ws;
    let trimmed_end = byte_range.end.saturating_sub(trailing_ws);
    if trimmed_start >= trimmed_end {
        return None;
    }
    let expected_text = &plain_text[trimmed_start..trimmed_end];

    let first_anchor = slice_anchors.first().unwrap();
    let mut first_unit = first_anchor.unit_idx;
    let last_anchor = slice_anchors.last().unwrap();
    let mut last_unit = last_anchor.unit_idx;

    // Include immediate leading punctuation-only units that belong to this child slice.
    let leading_slice =
        plain_text[trimmed_start..first_anchor.text_byte_start.max(trimmed_start)].trim();
    if !leading_slice.is_empty() {
        let mut rem = leading_slice;
        while first_unit > 0 {
            let prev_u = ctx.units[first_unit - 1].text.trim();
            if !prev_u.is_empty()
                && !prev_u.chars().any(|c| c.is_alphanumeric())
                && let Some(rest) = rem.strip_suffix(prev_u)
            {
                first_unit -= 1;
                rem = rest.trim_end();
            } else {
                break;
            }
        }
    }

    // Include immediate trailing punctuation-only units that belong to this child slice.
    let trailing_slice = plain_text[last_anchor.text_byte_end.min(trimmed_end)..trimmed_end].trim();
    if !trailing_slice.is_empty() {
        let mut rem = trailing_slice;
        while last_unit + 1 < ctx.units.len() {
            let next_u = ctx.units[last_unit + 1].text.trim();
            if !next_u.is_empty()
                && !next_u.chars().any(|c| c.is_alphanumeric())
                && let Some(rest) = rem.strip_prefix(next_u)
            {
                last_unit += 1;
                rem = rest.trim_start();
            } else {
                break;
            }
        }
    }

    let mut units = Vec::with_capacity(last_unit - first_unit + 1);
    for (idx, u) in ctx
        .units
        .iter()
        .enumerate()
        .take(last_unit + 1)
        .skip(first_unit)
    {
        let unit_text = if idx == first_unit || idx == last_unit {
            let lo = slice_anchors.partition_point(|a| a.unit_idx < idx);
            let hi = slice_anchors.partition_point(|a| a.unit_idx <= idx);
            let unit_anchors_in_slice = &slice_anchors[lo..hi];
            if let (Some(first_a), Some(last_a)) =
                (unit_anchors_in_slice.first(), unit_anchors_in_slice.last())
            {
                let span_start = if idx == first_unit {
                    if first_a.unit_char_pos > 0 {
                        first_a.text_byte_start
                    } else {
                        trimmed_start
                    }
                } else {
                    first_a.text_byte_start
                };
                let span_end = if idx == last_unit {
                    if last_a.unit_char_pos + 1 < last_a.unit_char_total {
                        last_a.text_byte_end
                    } else {
                        trimmed_end
                    }
                } else {
                    last_a.text_byte_end
                };

                if first_a.unit_char_pos > 0 || last_a.unit_char_pos + 1 < last_a.unit_char_total {
                    plain_text[span_start.max(trimmed_start)..span_end.min(trimmed_end)].to_string()
                } else if idx == first_unit && idx == last_unit {
                    expected_text.to_string()
                } else if idx == last_unit {
                    // Clip any cross-boundary trailing punctuation (e.g. `「` in `句。「`) to `trimmed_end`.
                    let avail = &plain_text[first_a.text_byte_start..trimmed_end];
                    if u.text.len() > avail.len() && u.text.starts_with(avail) {
                        avail.to_string()
                    } else if u.text.len() > avail.len() {
                        // Unit also carries leading punctuation before first_a; strip only cross-boundary suffix.
                        let trimmed_u = u.text.trim_end();
                        if let Some(pos) = trimmed_u.find(avail) {
                            trimmed_u[..pos + avail.len()].to_string()
                        } else {
                            avail.to_string()
                        }
                    } else {
                        u.text.clone()
                    }
                } else {
                    // idx == first_unit && idx < last_unit: clip any leading cross-boundary prefix.
                    let avail_prefix = &plain_text[trimmed_start..last_a.text_byte_end];
                    if u.text.len() > avail_prefix.len() && u.text.ends_with(avail_prefix) {
                        avail_prefix.to_string()
                    } else {
                        u.text.clone()
                    }
                }
            } else {
                u.text.clone()
            }
        } else {
            u.text.clone()
        };

        if unit_text.is_empty() {
            continue;
        }
        let s = safe_clamp(u.start, child_start, child_end);
        let e = safe_clamp(u.end, s, child_end);
        units.push(TranscriptTimingUnit {
            text: unit_text,
            start: s,
            end: e,
        });
    }

    if units.is_empty() {
        return None;
    }

    // Preserve any leading/trailing slice punctuation (e.g. `「` split off a merged CJK unit)
    // so concatenated unit text stays exact with the child segment text.
    let joined: String = units.iter().map(|u| u.text.as_str()).collect();
    if joined != expected_text {
        if let Some(rest) = expected_text.strip_suffix(&joined)
            && !rest.is_empty()
            && !rest.chars().any(|c| c.is_alphanumeric())
        {
            units[0].text.insert_str(0, rest);
        } else if let Some(rest) = expected_text.strip_prefix(&joined)
            && !rest.is_empty()
            && !rest.chars().any(|c| c.is_alphanumeric())
        {
            units.last_mut().unwrap().text.push_str(rest);
        } else if let Some(pos) = expected_text.find(&joined) {
            let prefix = &expected_text[..pos];
            let suffix = &expected_text[pos + joined.len()..];
            if !prefix.chars().any(|c| c.is_alphanumeric())
                && !suffix.chars().any(|c| c.is_alphanumeric())
            {
                if !prefix.is_empty() {
                    units[0].text.insert_str(0, prefix);
                }
                if !suffix.is_empty() {
                    units.last_mut().unwrap().text.push_str(suffix);
                }
            }
        }
    }

    Some(TranscriptTiming {
        level: TranscriptTimingLevel::Token,
        source: ctx.source,
        units,
    })
}

/// Computes the legacy token range `[start_tok..end_tok)` corresponding to `byte_range`
/// when legacy `tokens`/`timestamps` are present, guaranteeing disjoint monotonic partitioning
/// across sequential child slices.
fn compute_legacy_token_range(
    byte_range: Range<usize>,
    is_last_slice: bool,
    total_legacy_tokens: usize,
    next_token_cursor: &mut usize,
    ctx: &SegmentTimingContext,
    anchors: Option<&[AlignedCharAnchor]>,
) -> Range<usize> {
    let start_tok = (*next_token_cursor).min(total_legacy_tokens);
    if is_last_slice {
        *next_token_cursor = total_legacy_tokens;
        return start_tok..total_legacy_tokens;
    }

    let Some(anchors) = anchors else {
        return start_tok..start_tok;
    };

    // Find the first anchor strictly after `byte_range.end` that maps to a legacy token.
    let end_tok = if let Some(next_anchor) =
        anchors.get(anchors.partition_point(|a| a.text_byte_start < byte_range.end))
    {
        ctx.units
            .get(next_anchor.unit_idx)
            .and_then(|u| u.legacy_token_range.as_ref())
            .map(|r| r.start)
            .unwrap_or(next_anchor.unit_idx)
            .clamp(start_tok, total_legacy_tokens)
    } else {
        total_legacy_tokens
    };

    *next_token_cursor = end_tok;
    start_tok..end_tok
}

/// Authoritative manual split for a single `TranscriptSegment`.
///
/// Works seamlessly across all timestamp precision tiers (`ExactSpan`, `StartOnly`,
/// `CoarseAnchor`, `SegmentOnly`), handles HTML-formatted desktop text, preserves token-level
/// `timing` and legacy arrays on both halves, and enforces the tight-speech-bounds + tail-pad
/// boundary policy.
pub fn split_transcript_segment(
    mut segment: TranscriptSegment,
    left_text: String,
    right_text: String,
    new_segment_id: String,
    left_translation: Option<String>,
    right_translation: Option<String>,
) -> SplitTranscriptSegmentResult {
    segment.start = segment.start.max(0.0);
    segment.end = segment.end.max(segment.start);

    let left_plain = strip_html_to_plain_text(&left_text);
    let right_plain = strip_html_to_plain_text(&right_text);
    let combined_plain = format!("{left_plain}{right_plain}");
    let split_byte = left_plain.len();

    let ctx = extract_timing_context(&segment);
    let anchors = if ctx.precision != TimingPrecision::SegmentOnly {
        align_plain_text_to_units(&combined_plain, &ctx.units)
    } else {
        None
    };

    let (left_end, right_start) = resolve_split_boundary(
        &combined_plain,
        split_byte,
        segment.start,
        segment.end,
        &ctx,
        anchors.as_deref(),
    );

    let left_timing = slice_timing_for_range(
        &combined_plain,
        0..split_byte,
        segment.start,
        left_end,
        &ctx,
        anchors.as_deref(),
    );
    let right_timing = slice_timing_for_range(
        &combined_plain,
        split_byte..combined_plain.len(),
        right_start,
        segment.end,
        &ctx,
        anchors.as_deref(),
    );

    // Slice legacy token arrays if present and aligned.
    let (left_legacy, right_legacy) = slice_legacy_arrays_for_two(
        &mut segment,
        0..split_byte,
        split_byte..combined_plain.len(),
        &ctx,
        anchors.as_deref(),
    );

    let mut segment_left = TranscriptSegment {
        id: segment.id.clone(),
        text: left_text,
        start: segment.start,
        end: left_end,
        is_final: segment.is_final,
        timing: left_timing,
        tokens: left_legacy.0,
        timestamps: left_legacy.1,
        durations: left_legacy.2,
        translation: left_translation,
        draft_translation: None,
        speaker: segment.speaker.clone(),
        speaker_attribution: segment.speaker_attribution.clone(),
    };
    ensure_transcript_segment_timing(&mut segment_left);

    let mut segment_right = TranscriptSegment {
        id: new_segment_id,
        text: right_text,
        start: right_start,
        end: segment.end,
        is_final: segment.is_final,
        timing: right_timing,
        tokens: right_legacy.0,
        timestamps: right_legacy.1,
        durations: right_legacy.2,
        translation: right_translation,
        draft_translation: None,
        speaker: segment.speaker,
        speaker_attribution: segment.speaker_attribution,
    };
    ensure_transcript_segment_timing(&mut segment_right);

    SplitTranscriptSegmentResult {
        segment_left,
        segment_right,
    }
}

type LegacyTuple = (Option<Vec<String>>, Option<Vec<f32>>, Option<Vec<f32>>);

fn slice_legacy_arrays_for_two(
    segment: &mut TranscriptSegment,
    left_range: Range<usize>,
    right_range: Range<usize>,
    ctx: &SegmentTimingContext,
    anchors: Option<&[AlignedCharAnchor]>,
) -> (LegacyTuple, LegacyTuple) {
    let total_tokens = match (segment.tokens.as_ref(), segment.timestamps.as_ref()) {
        (Some(t), Some(ts)) if !t.is_empty() && t.len() == ts.len() => t.len(),
        _ => return ((None, None, None), (None, None, None)),
    };

    if !ctx.legacy_aligned_to_units || anchors.is_none() {
        return ((None, None, None), (None, None, None));
    }

    let mut cursor = 0usize;
    let l_tok_range =
        compute_legacy_token_range(left_range, false, total_tokens, &mut cursor, ctx, anchors);
    let r_tok_range =
        compute_legacy_token_range(right_range, true, total_tokens, &mut cursor, ctx, anchors);

    let tokens = segment.tokens.take().unwrap();
    let timestamps = segment.timestamps.take().unwrap();
    let durations = segment.durations.take().filter(|d| d.len() == total_tokens);

    let mut tok_iter = tokens.into_iter();
    let left_tokens: Vec<String> = tok_iter.by_ref().take(l_tok_range.len()).collect();
    let right_tokens: Vec<String> = tok_iter.take(r_tok_range.len()).collect();

    let left_ts = timestamps[l_tok_range.clone()].to_vec();
    let right_ts = timestamps[r_tok_range.clone()].to_vec();
    let (left_dur, right_dur) = match durations {
        Some(d) => (Some(d[l_tok_range].to_vec()), Some(d[r_tok_range].to_vec())),
        None => (None, None),
    };

    (
        (
            (!left_tokens.is_empty()).then_some(left_tokens),
            (!left_ts.is_empty()).then_some(left_ts),
            left_dur.filter(|d| !d.is_empty()),
        ),
        (
            (!right_tokens.is_empty()).then_some(right_tokens),
            (!right_ts.is_empty()).then_some(right_ts),
            right_dur.filter(|d| !d.is_empty()),
        ),
    )
}

// ---------------------------------------------------------------------------
// Subtitle Mode: Hard Breaks + Balanced DP Line-Breaking
// ---------------------------------------------------------------------------

fn contains_cjk(text: &str) -> bool {
    text.chars().any(is_cjk_char)
}

fn is_strong_split_char(ch: char) -> bool {
    matches!(ch, '.' | '?' | '!' | '\u{3002}' | '\u{FF01}' | '\u{FF1F}')
}

fn is_weak_split_char(ch: char) -> bool {
    matches!(
        ch,
        ',' | ';' | ':' | '\u{FF0C}' | '\u{FF1B}' | '\u{FF1A}' | '\u{3001}'
    )
}

fn is_closing_wrapper_char(ch: char) -> bool {
    matches!(
        ch,
        '"' | '\''
            | ')'
            | ']'
            | '}'
            | '\u{201D}'
            | '\u{2019}'
            | '\u{FF09}'
            | '\u{3011}'
            | '\u{300D}'
            | '\u{300F}'
            | '\u{300B}'
            | '\u{3009}'
    )
}

fn ends_with_abbreviation(prefix: &str) -> bool {
    let trimmed = prefix.trim_end();
    if trimmed.is_empty() {
        return false;
    }
    let last_token = trimmed.split_whitespace().next_back().unwrap_or_default();
    let stripped = last_token.trim_matches(|ch: char| !ch.is_alphanumeric());
    if stripped.is_empty() {
        return false;
    }
    // Single-letter initials like "U.S." / "A." or dotted abbreviations like "e.g." / "i.e." / "U.S.A."
    if stripped.len() == 1 && stripped.chars().all(|c| c.is_ascii_alphabetic()) {
        return true;
    }
    if stripped.contains('.')
        && stripped
            .split('.')
            .all(|part| part.len() == 1 && part.chars().all(|c| c.is_ascii_alphabetic()))
    {
        return true;
    }
    let lower = stripped.to_ascii_lowercase();
    ABBREVIATIONS.iter().any(|abbr| *abbr == lower)
}

/// Finds Pass 1 hard sentence break byte offsets in `text`:
/// - Strong punctuation (with abbreviation, decimal/version, domain/filename, and closing-quote guards)
/// - Major acoustic pauses (`>= HARD_PAUSE_SPLIT_SECONDS`) between non-trivial word-boundary units
fn find_hard_break_offsets(
    text: &str,
    ctx: &SegmentTimingContext,
    anchors: Option<&[AlignedCharAnchor]>,
) -> Vec<usize> {
    let mut breaks = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0usize;

    while i < chars.len() {
        let (byte_idx, ch) = chars[i];
        if is_strong_split_char(ch) {
            // Consume consecutive strong punctuation (e.g. "...", "?!", "！！")
            let mut end_i = i + 1;
            while end_i < chars.len() && is_strong_split_char(chars[end_i].1) {
                end_i += 1;
            }
            let punct_slice_end = if end_i < chars.len() {
                chars[end_i].0
            } else {
                text.len()
            };
            let punct_str = &text[byte_idx..punct_slice_end];

            // Decimal / version number guard (e.g. "3.14", "v1.2")
            let is_decimal = punct_str == "."
                && i > 0
                && end_i < chars.len()
                && chars[i - 1].1.is_ascii_digit()
                && chars[end_i].1.is_ascii_digit();

            // Domain / filename / dotted identifier guard (e.g. "example.com", "main.rs"):
            // an ASCII sentence period must be followed (after closing wrappers) by EOF, whitespace, or CJK.
            let mut after_wrappers = end_i;
            while after_wrappers < chars.len() && is_closing_wrapper_char(chars[after_wrappers].1) {
                after_wrappers += 1;
            }
            let is_embedded_ascii_dot = punct_str == "."
                && after_wrappers < chars.len()
                && !chars[after_wrappers].1.is_whitespace()
                && !is_cjk_char(chars[after_wrappers].1);

            if !is_decimal
                && !is_embedded_ascii_dot
                && !(punct_str == "." && ends_with_abbreviation(&text[..byte_idx]))
            {
                let break_byte = if after_wrappers < chars.len() {
                    chars[after_wrappers].0
                } else {
                    text.len()
                };
                if break_byte > 0 && break_byte < text.len() {
                    breaks.push(break_byte);
                }
                i = after_wrappers;
            } else {
                i = end_i;
            }
        } else {
            i += 1;
        }
    }

    // Also detect major acoustic pauses (>= 1.0s) in token-level timing when both sides are non-trivial.
    if let Some(anchors) = anchors
        && ctx.precision != TimingPrecision::SegmentOnly
        && anchors.len() >= 4
    {
        for (pair_idx, pair) in anchors.windows(2).enumerate() {
            let a = pair[0];
            let b = pair[1];
            if a.unit_idx >= b.unit_idx {
                continue;
            }
            // Require at least 2 alphanumeric anchors on each side to avoid 1-char orphans.
            let left_count = pair_idx + 1;
            let right_count = anchors.len() - left_count;
            if left_count < 2 || right_count < 2 {
                continue;
            }
            // Never split inside an unbroken ASCII/Latin word (BPE subwords with no separator).
            if a.text_byte_end == b.text_byte_start {
                let a_ch = text[a.text_byte_start..a.text_byte_end].chars().next();
                let b_ch = text[b.text_byte_start..b.text_byte_end].chars().next();
                if matches!((a_ch, b_ch), (Some(lc), Some(rc)) if lc.is_ascii_alphanumeric() && rc.is_ascii_alphanumeric())
                {
                    continue;
                }
            }
            let gap = max_inter_unit_gap(&ctx.units, a.unit_idx, b.unit_idx);
            if gap >= HARD_PAUSE_SPLIT_SECONDS {
                let break_byte = choose_clean_break_byte(text, a.text_byte_end, b.text_byte_start);
                if break_byte > 0 && break_byte < text.len() {
                    breaks.push(break_byte);
                }
            }
        }
    }

    breaks.sort_unstable();
    breaks.dedup();
    breaks
}

/// Computes the largest genuine inter-unit silence gap between `left_unit_idx` and
/// `right_unit_idx` (never confusing intervening punctuation/space tokens with silence).
fn max_inter_unit_gap(units: &[CanonicalUnit], left_unit_idx: usize, right_unit_idx: usize) -> f64 {
    if left_unit_idx >= right_unit_idx || right_unit_idx >= units.len() {
        return 0.0;
    }
    let mut max_gap = 0.0f64;
    for k in left_unit_idx..right_unit_idx {
        let g = (units[k + 1].start - units[k].end).max(0.0);
        if g > max_gap {
            max_gap = g;
        }
    }
    max_gap
}

fn is_opening_wrapper_char(ch: char) -> bool {
    matches!(
        ch,
        '(' | '['
            | '{'
            | '\u{201C}' // “
            | '\u{2018}' // ‘
            | '\u{300C}' // 「
            | '\u{300E}' // 『
            | '\u{FF08}' // （
            | '\u{300A}' // 《
            | '\u{3010}' // 【
            | '\u{3014}' // 〔
    )
}

fn choose_clean_break_byte(text: &str, left_end: usize, right_start: usize) -> usize {
    let clamped_l = left_end.min(text.len());
    let clamped_r = right_start.clamp(clamped_l, text.len());
    let between = &text[clamped_l..clamped_r];
    // Keep trailing punctuation attached to left, but leave leading whitespace and
    // opening quotes/brackets attached to the right child.
    let trimmed_right =
        between.trim_end_matches(|ch: char| ch.is_whitespace() || is_opening_wrapper_char(ch));
    clamped_l + trimmed_right.len()
}

#[derive(Clone, Copy, Debug)]
enum BreakKind {
    WeakPunct,
    AcousticPause,
    WordBoundary,
}

#[derive(Clone, Copy, Debug)]
struct CandidateBreak {
    byte_offset: usize,
    kind: BreakKind,
    pause_seconds: f64,
}

/// Computes the acoustic pause (if any) between the aligned units immediately before and after
/// `byte_offset` in `full_text`.
fn pause_at_byte_offset(
    byte_offset: usize,
    ctx: &SegmentTimingContext,
    anchors: Option<&[AlignedCharAnchor]>,
) -> f64 {
    let Some(anchors) = anchors else {
        return 0.0;
    };
    if ctx.precision == TimingPrecision::SegmentOnly || ctx.units.is_empty() {
        return 0.0;
    }
    let left_idx = anchors.partition_point(|a| a.text_byte_end <= byte_offset);
    let left = left_idx.checked_sub(1).and_then(|idx| anchors.get(idx));
    let right_idx = anchors.partition_point(|a| a.text_byte_start < byte_offset);
    let right = anchors.get(right_idx);
    match (left, right) {
        (Some(la), Some(ra)) if la.unit_idx < ra.unit_idx => {
            max_inter_unit_gap(&ctx.units, la.unit_idx, ra.unit_idx)
        }
        _ => 0.0,
    }
}

/// Balanced DP line-breaker for an overlong clause `[clause_start..clause_end]` inside `full_text`.
/// Minimizes length imbalance + overflow + tiny-orphan penalties while strongly favoring
/// weak punctuation and acoustic pause boundaries.
fn balanced_dp_split_clause(
    full_text: &str,
    clause_range: Range<usize>,
    ctx: &SegmentTimingContext,
    anchors: Option<&[AlignedCharAnchor]>,
) -> Vec<Range<usize>> {
    let clause = &full_text[clause_range.clone()];
    let trimmed_start_delta = clause.len() - clause.trim_start().len();
    let trimmed_end_delta = clause.len() - clause.trim_end().len();
    let trimmed_start = clause_range.start + trimmed_start_delta;
    let trimmed_end = clause_range.end.saturating_sub(trimmed_end_delta);
    if trimmed_start >= trimmed_end {
        return Vec::new();
    }

    let trimmed = &full_text[trimmed_start..trimmed_end];
    let is_cjk = contains_cjk(trimmed);
    let max_len = if is_cjk {
        MAX_SEGMENT_LENGTH_CJK
    } else {
        MAX_SEGMENT_LENGTH_WESTERN
    };
    let min_len = if is_cjk {
        MIN_SUBTITLE_LENGTH_CJK
    } else {
        MIN_SUBTITLE_LENGTH_WESTERN
    };

    let total_len = trimmed.chars().count();
    if total_len <= max_len {
        return std::iter::once(trimmed_start..trimmed_end).collect();
    }

    // Collect candidate break offsets strictly inside `trimmed_start..trimmed_end`.
    let mut candidates: Vec<CandidateBreak> = Vec::new();
    let chars: Vec<(usize, char)> = trimmed.char_indices().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let (rel_byte, ch) = chars[i];
        let abs_byte = trimmed_start + rel_byte;
        let next_abs = if i + 1 < chars.len() {
            trimmed_start + chars[i + 1].0
        } else {
            trimmed_end
        };

        if is_weak_split_char(ch) {
            // Guard against splitting inside formatted numbers ("1,000,000"), times ("12:30"),
            // or URL schemes ("https://...").
            let is_numeric_comma_or_colon = matches!(ch, ',' | ':')
                && i > 0
                && i + 1 < chars.len()
                && chars[i - 1].1.is_ascii_digit()
                && chars[i + 1].1.is_ascii_digit();
            let is_url_scheme_colon =
                ch == ':' && i + 2 < chars.len() && chars[i + 1].1 == '/' && chars[i + 2].1 == '/';
            if is_numeric_comma_or_colon || is_url_scheme_colon {
                i += 1;
                continue;
            }

            let mut end_i = i + 1;
            while end_i < chars.len()
                && (is_weak_split_char(chars[end_i].1) || is_closing_wrapper_char(chars[end_i].1))
            {
                end_i += 1;
            }
            let break_abs = if end_i < chars.len() {
                trimmed_start + chars[end_i].0
            } else {
                trimmed_end
            };
            if break_abs > trimmed_start && break_abs < trimmed_end {
                let pause = pause_at_byte_offset(break_abs, ctx, anchors);
                candidates.push(CandidateBreak {
                    byte_offset: break_abs,
                    kind: BreakKind::WeakPunct,
                    pause_seconds: pause,
                });
            }
            i = end_i;
            continue;
        }

        if ch.is_whitespace() {
            // Break before the whitespace run (trim will clean spaces on right).
            if abs_byte > trimmed_start && abs_byte < trimmed_end {
                let pause = pause_at_byte_offset(abs_byte, ctx, anchors);
                candidates.push(CandidateBreak {
                    byte_offset: abs_byte,
                    kind: if pause >= SOFT_PAUSE_SPLIT_SECONDS {
                        BreakKind::AcousticPause
                    } else {
                        BreakKind::WordBoundary
                    },
                    pause_seconds: pause,
                });
            }
            while i < chars.len() && chars[i].1.is_whitespace() {
                i += 1;
            }
            continue;
        }

        // For spaceless CJK scripts (ideographs/kana, excluding space-delimited Hangul),
        // allow breaking after a CJK char or at CJK/non-CJK transitions.
        if next_abs > trimmed_start
            && next_abs < trimmed_end
            && (crate::text::cjk::is_cjk_ideograph_or_kana(ch)
                || (i + 1 < chars.len()
                    && crate::text::cjk::is_cjk_ideograph_or_kana(chars[i + 1].1)))
            && !is_closing_wrapper_char(chars.get(i + 1).map(|c| c.1).unwrap_or(' '))
            && !is_weak_split_char(chars.get(i + 1).map(|c| c.1).unwrap_or(' '))
        {
            let pause = pause_at_byte_offset(next_abs, ctx, anchors);
            candidates.push(CandidateBreak {
                byte_offset: next_abs,
                kind: if pause >= SOFT_PAUSE_SPLIT_SECONDS {
                    BreakKind::AcousticPause
                } else {
                    BreakKind::WordBoundary
                },
                pause_seconds: pause,
            });
        }

        i += 1;
    }

    // Deduplicate candidate offsets, keeping the highest-priority kind at each offset.
    candidates.sort_by_key(|c| c.byte_offset);
    let mut merged: Vec<CandidateBreak> = Vec::with_capacity(candidates.len() + 2);
    merged.push(CandidateBreak {
        byte_offset: trimmed_start,
        kind: BreakKind::WordBoundary,
        pause_seconds: 0.0,
    });
    for cand in candidates {
        if let Some(last) = merged.last_mut()
            && last.byte_offset == cand.byte_offset
        {
            let better = matches!(cand.kind, BreakKind::WeakPunct)
                || (matches!(cand.kind, BreakKind::AcousticPause)
                    && matches!(last.kind, BreakKind::WordBoundary));
            if better {
                *last = cand;
            } else {
                last.pause_seconds = last.pause_seconds.max(cand.pause_seconds);
            }
        } else {
            merged.push(cand);
        }
    }
    if merged.last().is_some_and(|c| c.byte_offset < trimmed_end) {
        merged.push(CandidateBreak {
            byte_offset: trimmed_end,
            kind: BreakKind::WordBoundary,
            pause_seconds: 0.0,
        });
    }

    if merged.len() <= 2 {
        return std::iter::once(trimmed_start..trimmed_end).collect();
    }

    let num_lines = total_len.div_ceil(max_len).max(2);
    let target_len = total_len as f64 / num_lines as f64;

    let m = merged.len();
    // Precompute O(1) trimmed char-count indices for each candidate boundary so DP stays O(M * max_len).
    let mut start_after_ws = vec![0usize; m];
    let mut end_before_ws = vec![0usize; m];
    {
        let mut char_idx = 0usize;
        let mut cand_k = 0usize;
        let mut non_ws_end_char = 0usize;
        let mut next_non_ws_from: Vec<usize> = vec![total_len; chars.len() + 1];
        let mut next_non_ws = total_len;
        for idx in (0..chars.len()).rev() {
            if !chars[idx].1.is_whitespace() {
                next_non_ws = idx;
            }
            next_non_ws_from[idx] = next_non_ws;
        }

        for &(rel_byte, ch) in &chars {
            let abs_byte = trimmed_start + rel_byte;
            while cand_k < m && merged[cand_k].byte_offset <= abs_byte {
                start_after_ws[cand_k] = next_non_ws_from[char_idx];
                end_before_ws[cand_k] = non_ws_end_char;
                cand_k += 1;
            }
            char_idx += 1;
            if !ch.is_whitespace() {
                non_ws_end_char = char_idx;
            }
        }
        while cand_k < m {
            start_after_ws[cand_k] = total_len;
            end_before_ws[cand_k] = non_ws_end_char;
            cand_k += 1;
        }
    }

    let mut dp = vec![f64::INFINITY; m];
    let mut prev = vec![0usize; m];
    dp[0] = 0.0;
    let prune_len = max_len.saturating_mul(2).max(max_len + 16);

    for j in 1..m {
        let is_end = j + 1 == m;
        let break_bonus = if is_end {
            0.0
        } else {
            match merged[j].kind {
                BreakKind::WeakPunct => -220.0 - 45.0 * merged[j].pause_seconds.min(1.5),
                BreakKind::AcousticPause => -130.0 * merged[j].pause_seconds.min(1.5),
                BreakKind::WordBoundary => 0.0,
            }
        };

        for i in (0..j).rev() {
            let len = end_before_ws[j].saturating_sub(start_after_ws[i]);
            if len == 0 {
                continue;
            }
            if len > prune_len && dp[j].is_finite() {
                break;
            }
            if !dp[i].is_finite() {
                continue;
            }

            let mut cost = (len as f64 - target_len).powi(2) * 1.5;

            if len > max_len {
                let over = (len - max_len) as f64;
                cost += 5_000.0 + over * over * 50.0;
            }
            if len < min_len {
                let under = (min_len - len) as f64;
                cost += under * under * 45.0;
            }

            let total_cost = dp[i] + cost + break_bonus;
            if total_cost < dp[j] {
                dp[j] = total_cost;
                prev[j] = i;
            }
        }
    }

    if !dp[m - 1].is_finite() {
        return std::iter::once(trimmed_start..trimmed_end).collect();
    }

    let mut ranges = Vec::new();
    let mut cur = m - 1;
    while cur > 0 {
        let p = prev[cur];
        let raw_start = merged[p].byte_offset;
        let raw_end = merged[cur].byte_offset;
        let raw = &full_text[raw_start..raw_end];
        let s = raw_start + (raw.len() - raw.trim_start().len());
        let e = raw_end.saturating_sub(raw.len() - raw.trim_end().len());
        if s < e {
            ranges.push(s..e);
        }
        cur = p;
    }
    ranges.reverse();
    if ranges.is_empty() {
        std::iter::once(trimmed_start..trimmed_end).collect()
    } else {
        ranges
    }
}

/// Tightens `[start, end]` against aligned token speech bounds when leading or trailing
/// silence strictly exceeds `GAP_PRESERVE_THRESHOLD_SECONDS`, preserving up to
/// `MAX_LEAD_PAD_SECONDS` lead-in and `MAX_TAIL_PAD_SECONDS` tail-out readability padding.
/// Never trims across unaligned leading or trailing spoken text.
fn tighten_bounds_to_anchors(
    plain_text: &str,
    start: f64,
    end: f64,
    ctx: &SegmentTimingContext,
    anchors: Option<&[AlignedCharAnchor]>,
) -> (f64, f64) {
    let safe_start = start.max(0.0);
    let safe_end = end.max(safe_start);
    if ctx.precision == TimingPrecision::SegmentOnly || ctx.units.is_empty() {
        return (safe_start, safe_end);
    }
    let Some(anchors) = anchors else {
        return (safe_start, safe_end);
    };
    let (Some(first_anchor), Some(last_anchor)) = (anchors.first(), anchors.last()) else {
        return (safe_start, safe_end);
    };
    let (Some(first_unit), Some(last_unit)) = (
        ctx.units.get(first_anchor.unit_idx),
        ctx.units.get(last_anchor.unit_idx),
    ) else {
        return (safe_start, safe_end);
    };

    let speech_start = first_unit.start.clamp(safe_start, safe_end);
    let speech_end = last_unit.end.clamp(speech_start, safe_end);

    let has_unaligned_leading_speech =
        token_speech_weight(&plain_text[..first_anchor.text_byte_start.min(plain_text.len())])
            > 0.0;
    let has_unaligned_trailing_speech =
        token_speech_weight(&plain_text[last_anchor.text_byte_end.min(plain_text.len())..]) > 0.0;

    let tight_start = if !has_unaligned_leading_speech
        && speech_start - safe_start > GAP_PRESERVE_THRESHOLD_SECONDS
    {
        (speech_start - MAX_LEAD_PAD_SECONDS).max(safe_start)
    } else {
        safe_start
    };
    let tight_end = if !has_unaligned_trailing_speech
        && safe_end - speech_end > GAP_PRESERVE_THRESHOLD_SECONDS
    {
        (speech_end + MAX_TAIL_PAD_SECONDS).min(safe_end)
    } else {
        safe_end
    };

    (tight_start, tight_end.max(tight_start))
}

/// Splits a `TranscriptSegment` for Subtitle Mode (`enable_timeline`):
/// 1. Pass 1: Hard sentence punctuation (abbreviation & decimal safe) + major acoustic pauses (>=1.0s).
/// 2. Pass 2: Balanced DP line-breaking on overlong clauses (preferring weak punctuation & acoustic pauses,
///    avoiding tiny orphan fragments, balancing line lengths).
/// 3. Pass 3: Unified precision-adaptive timestamp projection preserving token timing & disjoint legacy tokens.
pub fn split_segment_for_subtitles<G>(
    mut segment: TranscriptSegment,
    next_id: &mut G,
) -> Vec<TranscriptSegment>
where
    G: FnMut() -> String,
{
    segment.start = segment.start.max(0.0);
    segment.end = segment.end.max(segment.start);

    if segment.text.trim().is_empty() {
        return vec![segment];
    }

    let ctx = extract_timing_context(&segment);
    let anchors = if ctx.precision != TimingPrecision::SegmentOnly {
        align_plain_text_to_units(&segment.text, &ctx.units)
    } else {
        None
    };

    // Pass 1: Hard boundaries.
    let hard_breaks = find_hard_break_offsets(&segment.text, &ctx, anchors.as_deref());
    let mut clause_ranges = Vec::with_capacity(hard_breaks.len() + 1);
    let mut cursor = 0usize;
    for b in hard_breaks {
        if b > cursor {
            clause_ranges.push(cursor..b);
            cursor = b;
        }
    }
    if cursor < segment.text.len() {
        clause_ranges.push(cursor..segment.text.len());
    }

    // Pass 2: Balanced DP line-breaking on each clause.
    let mut final_ranges: Vec<Range<usize>> = Vec::with_capacity(clause_ranges.len());
    for clause_range in clause_ranges {
        final_ranges.extend(balanced_dp_split_clause(
            &segment.text,
            clause_range,
            &ctx,
            anchors.as_deref(),
        ));
    }

    // Merge punctuation-only slices into an adjacent slice so standalone punctuation
    // (e.g. `"..."` in `"Hello! ... World!"`) never collapses to a 0-duration subtitle.
    let mut merged_ranges: Vec<Range<usize>> = Vec::with_capacity(final_ranges.len());
    for range in final_ranges {
        let has_alnum = segment.text[range.clone()]
            .chars()
            .any(|c| c.is_alphanumeric());
        if !has_alnum && let Some(prev) = merged_ranges.last_mut() {
            prev.end = range.end;
        } else {
            merged_ranges.push(range);
        }
    }
    if merged_ranges.len() >= 2
        && !segment.text[merged_ranges[0].clone()]
            .chars()
            .any(|c| c.is_alphanumeric())
    {
        let first_start = merged_ranges.remove(0).start;
        merged_ranges[0].start = first_start;
    }
    let final_ranges = merged_ranges;

    let (tight_start, tight_end) = tighten_bounds_to_anchors(
        &segment.text,
        segment.start,
        segment.end,
        &ctx,
        anchors.as_deref(),
    );

    // Fast path: no split occurred — tighten outer silence bounds in-place (zero-copy).
    if final_ranges.len() <= 1 {
        let bounds_changed = (tight_start - segment.start).abs() > f64::EPSILON
            || (tight_end - segment.end).abs() > f64::EPSILON;
        if bounds_changed {
            segment.start = tight_start;
            segment.end = tight_end;
            if let Some(timing) = segment.timing.as_mut() {
                for unit in &mut timing.units {
                    unit.start = safe_clamp(unit.start, tight_start, tight_end);
                    unit.end = safe_clamp(unit.end, unit.start, tight_end);
                }
            }
        }
        return vec![segment];
    }

    // Pass 3: Resolve boundaries between consecutive slices and build child segments.
    let slice_count = final_ranges.len();
    let mut starts = vec![tight_start; slice_count];
    let mut ends = vec![tight_end; slice_count];

    // One segment or a coarse timing unit may cover hundreds of lines. Sum
    // disjoint spans once instead of remeasuring both halves at every cut.
    let mut weighted = vec![None; slice_count - 1];
    let mut fill_span = |span: Range<usize>, t0: f64, t1: f64| {
        let cuts = &final_ranges[..slice_count - 1];
        let first = cuts.partition_point(|r| r.end <= span.start);
        let after = cuts.partition_point(|r| r.end < span.end);
        if after <= first + 1 {
            return;
        }
        let mut cursor = span.start;
        let mut total = 0.0;
        for idx in first..after {
            let cut = cuts[idx].end;
            let (speech, pause) = measure_acoustic_weights(&segment.text[cursor..cut]);
            total += speech;
            weighted[idx] = Some((total, pause));
            total += pause;
            cursor = cut;
        }
        let (speech, pause) = measure_acoustic_weights(&segment.text[cursor..span.end]);
        total += speech + pause;
        for (speech, pause) in weighted[first..after].iter_mut().flatten() {
            (*speech, *pause) = boundary_from_weights(*speech, *pause, total, t0, t1);
        }
    };
    if let Some(anchors) = &anchors {
        for group in anchors.chunk_by(|a, b| a.unit_idx == b.unit_idx) {
            // At least three anchors are needed for two distinct internal cuts.
            if group.len() >= 3 {
                let unit = &ctx.units[group[0].unit_idx];
                fill_span(
                    group[0].text_byte_start..group[group.len() - 1].text_byte_end,
                    unit.start,
                    unit.end,
                );
            }
        }
    } else {
        fill_span(0..segment.text.len(), tight_start, tight_end);
    }
    for idx in 0..slice_count - 1 {
        let (left_end, right_start) = weighted[idx].unwrap_or_else(|| {
            resolve_split_boundary(
                &segment.text,
                final_ranges[idx].end,
                tight_start,
                tight_end,
                &ctx,
                anchors.as_deref(),
            )
        });
        ends[idx] = left_end.max(starts[idx]);
        starts[idx + 1] = right_start.max(ends[idx]);
    }
    ends[slice_count - 1] = tight_end.max(starts[slice_count - 1]);

    // Move legacy token strings once across disjoint child slices.
    let total_legacy_tokens = match (segment.tokens.as_ref(), segment.timestamps.as_ref()) {
        (Some(t), Some(ts)) if !t.is_empty() && t.len() == ts.len() => t.len(),
        _ => 0,
    };
    let has_valid_durations = segment
        .durations
        .as_ref()
        .is_some_and(|d| d.len() == total_legacy_tokens && total_legacy_tokens > 0);
    let mut legacy_cursor = 0usize;

    let mut results = Vec::with_capacity(slice_count);
    for (idx, range) in final_ranges.into_iter().enumerate() {
        let is_last = idx + 1 == slice_count;
        let child_start = starts[idx];
        let child_end = ends[idx].max(child_start);

        let child_timing = slice_timing_for_range(
            &segment.text,
            range.clone(),
            child_start,
            child_end,
            &ctx,
            anchors.as_deref(),
        );

        let (child_tokens, child_timestamps, child_durations) =
            if total_legacy_tokens > 0 && ctx.legacy_aligned_to_units && anchors.is_some() {
                let tok_range = compute_legacy_token_range(
                    range.clone(),
                    is_last,
                    total_legacy_tokens,
                    &mut legacy_cursor,
                    &ctx,
                    anchors.as_deref(),
                );
                if tok_range.is_empty() {
                    (None, None, None)
                } else {
                    let moved_tokens = segment.tokens.as_mut().map(|tokens| {
                        tokens[tok_range.clone()]
                            .iter_mut()
                            .map(std::mem::take)
                            .collect::<Vec<_>>()
                    });
                    let sliced_ts = segment
                        .timestamps
                        .as_ref()
                        .map(|ts| ts[tok_range.clone()].to_vec());
                    let sliced_durs = if has_valid_durations {
                        segment.durations.as_ref().map(|d| d[tok_range].to_vec())
                    } else {
                        None
                    };
                    (moved_tokens, sliced_ts, sliced_durs)
                }
            } else {
                (None, None, None)
            };

        results.push(TranscriptSegment {
            id: if idx == 0 {
                segment.id.clone()
            } else {
                next_id()
            },
            text: segment.text[range].trim().to_string(),
            start: child_start,
            end: child_end,
            is_final: segment.is_final,
            timing: child_timing,
            tokens: child_tokens,
            timestamps: child_timestamps,
            durations: child_durations,
            translation: None,
            draft_translation: None,
            speaker: segment.speaker.clone(),
            speaker_attribution: segment.speaker_attribution.clone(),
        });
    }

    results
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_segment(text: &str, start: f64, end: f64) -> TranscriptSegment {
        TranscriptSegment {
            id: "seg-1".to_string(),
            text: text.to_string(),
            start,
            end,
            is_final: true,
            timing: None,
            tokens: None,
            timestamps: None,
            durations: None,
            translation: None,
            draft_translation: None,
            speaker: None,
            speaker_attribution: None,
        }
    }

    #[test]
    fn oversized_alignment_falls_back_before_allocating_the_matrix() {
        let mut seg = base_segment("test", 0.0, 30.0);
        seg.tokens = Some(vec!["a".repeat(50), "b".repeat(50)]);
        seg.timestamps = Some(vec![0.0, 15.0]);
        let ctx = extract_timing_context(&seg);
        assert!(!ctx.units.is_empty());
        assert!(align_plain_text_to_units(&"a".repeat(10_000), &ctx.units).is_none());
        let mut units = ctx.units;
        units[0].text = "a".repeat(3_000);
        assert!(align_plain_text_to_units(&"a".repeat(5_000), &units).is_none());
    }

    #[test]
    fn long_subtitle_weights_match_independent_split_boundaries() {
        let text = "Hello world. ".repeat(800);
        let parts =
            split_segment_for_subtitles(base_segment(&text, 0.0, 800.0), &mut || "next".into());
        assert_eq!(parts.len(), 800);
        for count in [1, 250, 799] {
            let (left, right) = text.split_at(count * "Hello world. ".len());
            let (end, start) = interpolate_weighted_boundary(left, right, 0.0, 800.0);
            assert!((parts[count - 1].end - end).abs() < 1e-6);
            assert!((parts[count].start - start).abs() < 1e-6);
        }
    }

    #[test]
    fn coarse_units_keep_their_own_time_span_across_many_cuts() {
        let phrase = "Hello world. ".repeat(400);
        let mut segment = base_segment(&phrase.repeat(2), 0.0, 800.0);
        segment.tokens = Some(vec![phrase.clone(), phrase.clone()]);
        segment.timestamps = Some(vec![0.0, 500.0]);
        segment.durations = Some(vec![490.0, 300.0]);
        let parts = split_segment_for_subtitles(segment, &mut || "next".into());
        assert_eq!(parts.len(), 800);
        let (left, right) = phrase
            .trim_end_matches([' ', '.'])
            .split_at(200 * "Hello world. ".len());
        for (idx, t0, t1) in [(200, 0.0, 490.0), (600, 500.0, 800.0)] {
            let (end, start) = interpolate_weighted_boundary(left, right, t0, t1);
            assert!((parts[idx - 1].end - end).abs() < 1e-6);
            assert!((parts[idx].start - start).abs() < 1e-6);
        }
    }

    #[test]
    fn manual_split_on_segment_level_timing_never_produces_zero_duration_left() {
        // Reproduces the desktop bug where timing.level == Segment has 1 unit.
        let mut seg = base_segment("你好世界欢迎来到测试", 10.0, 20.0);
        ensure_transcript_segment_timing(&mut seg);
        assert_eq!(
            seg.timing.as_ref().unwrap().level,
            TranscriptTimingLevel::Segment
        );
        assert_eq!(seg.timing.as_ref().unwrap().units.len(), 1);

        let res = split_transcript_segment(
            seg,
            "你好世界".to_string(),
            "欢迎来到测试".to_string(),
            "seg-2".to_string(),
            None,
            None,
        );

        assert!(res.segment_left.end > 13.0 && res.segment_left.end < 15.0);
        assert_eq!(res.segment_left.end, res.segment_right.start);
        assert_eq!(res.segment_left.start, 10.0);
        assert_eq!(res.segment_right.end, 20.0);
    }

    #[test]
    fn mixed_cjk_and_english_segment_split_uses_syllable_weights_not_raw_chars() {
        // "我们在使用" = 5 CJK syllables (weight 5.0)
        // "TypeScript" = ~2 syllables (weight 2.0), NOT 10 raw chars!
        let seg = base_segment("我们在使用 TypeScript", 0.0, 7.0);
        let res = split_transcript_segment(
            seg,
            "我们在使用".to_string(),
            " TypeScript".to_string(),
            "seg-2".to_string(),
            None,
            None,
        );

        // With raw char count: 5 / 16 * 7 = 2.18s (wrong!).
        // With syllable weighting: 5 / (5 + 2) * 7 = 5.0s (accurate!).
        assert!(
            res.segment_left.end > 4.0 && res.segment_left.end < 5.6,
            "expected syllable-weighted split around ~5.0s, got {}",
            res.segment_left.end
        );
    }

    #[test]
    fn exact_span_token_split_preserves_silence_gap_with_readable_tail_pad() {
        // Pause of 1.4s between "hello" (ends 2.1s) and "world" (starts 3.5s)
        let mut seg = base_segment("hello world", 1.0, 4.5);
        seg.timing = Some(TranscriptTiming {
            level: TranscriptTimingLevel::Token,
            source: TranscriptTimingSource::Model,
            units: vec![
                TranscriptTimingUnit {
                    text: "hello".into(),
                    start: 1.0,
                    end: 2.1,
                },
                TranscriptTimingUnit {
                    text: "world".into(),
                    start: 3.5,
                    end: 4.5,
                },
            ],
        });

        let res = split_transcript_segment(
            seg,
            "hello".to_string(),
            " world".to_string(),
            "seg-2".to_string(),
            None,
            None,
        );

        assert!((res.segment_left.end - 2.25).abs() < 1e-6);
        assert!((res.segment_right.start - 3.5).abs() < 1e-6);
        // Preserves token-level timing on both halves!
        assert_eq!(
            res.segment_left.timing.as_ref().unwrap().level,
            TranscriptTimingLevel::Token
        );
        assert_eq!(
            res.segment_right.timing.as_ref().unwrap().level,
            TranscriptTimingLevel::Token
        );
    }

    #[test]
    fn short_gap_below_threshold_joins_contiguously() {
        let mut seg = base_segment("one two", 0.0, 2.0);
        seg.timing = Some(TranscriptTiming {
            level: TranscriptTimingLevel::Token,
            source: TranscriptTimingSource::Model,
            units: vec![
                TranscriptTimingUnit {
                    text: "one".into(),
                    start: 0.0,
                    end: 0.9,
                },
                TranscriptTimingUnit {
                    text: "two".into(),
                    start: 1.1,
                    end: 2.0,
                },
            ],
        });

        let res = split_transcript_segment(
            seg,
            "one".to_string(),
            " two".to_string(),
            "seg-2".to_string(),
            None,
            None,
        );

        assert!((res.segment_left.end - 1.0).abs() < 1e-6);
        assert!((res.segment_right.start - 1.0).abs() < 1e-6);
    }

    #[test]
    fn start_only_tokens_decouple_silence_before_splitting() {
        // CTC / Paraformer style: start timestamps only, 2.5s silence between "好" and "世"
        let mut seg = base_segment("你好世界", 0.0, 4.5);
        seg.tokens = Some(vec!["你".into(), "好".into(), "世".into(), "界".into()]);
        seg.timestamps = Some(vec![0.0, 0.25, 3.0, 3.3]);
        seg.durations = None;

        let res = split_transcript_segment(
            seg,
            "你好".to_string(),
            "世界".to_string(),
            "seg-2".to_string(),
            None,
            None,
        );

        // "好" starts at 0.25s and regularized speech end is well before 3.0s;
        // left.end must NOT absorb the entire 2.75s pause!
        assert!(
            res.segment_left.end < 1.2,
            "left.end should decouple silence, got {}",
            res.segment_left.end
        );
        assert!((res.segment_right.start - 3.0).abs() < 1e-3);
    }

    #[test]
    fn banded_dp_alignment_resists_itn_and_html_formatting_drift() {
        // Raw model tokens had "twenty" "twenty" "six", ITN turned text into "2026" + HTML bold!
        let mut seg = base_segment("<p>In <b>2026</b> we launch Sona.</p>", 0.0, 5.0);
        seg.timing = Some(TranscriptTiming {
            level: TranscriptTimingLevel::Token,
            source: TranscriptTimingSource::Model,
            units: vec![
                TranscriptTimingUnit {
                    text: "In".into(),
                    start: 0.0,
                    end: 0.3,
                },
                TranscriptTimingUnit {
                    text: "twenty".into(),
                    start: 0.3,
                    end: 0.9,
                },
                TranscriptTimingUnit {
                    text: "twenty".into(),
                    start: 0.9,
                    end: 1.5,
                },
                TranscriptTimingUnit {
                    text: "six".into(),
                    start: 1.5,
                    end: 2.0,
                },
                TranscriptTimingUnit {
                    text: "we".into(),
                    start: 2.1,
                    end: 2.4,
                },
                TranscriptTimingUnit {
                    text: "launch".into(),
                    start: 2.4,
                    end: 3.2,
                },
                TranscriptTimingUnit {
                    text: "Sona".into(),
                    start: 3.3,
                    end: 4.5,
                },
            ],
        });

        let res = split_transcript_segment(
            seg,
            "<p>In <b>2026</b></p>".to_string(),
            "<p> we launch Sona.</p>".to_string(),
            "seg-2".to_string(),
            None,
            None,
        );

        // Despite "twenty twenty six" vs "2026" mismatch, "we" still anchors cleanly at 2.1s!
        assert!(
            res.segment_right.start >= 2.0 && res.segment_right.start <= 2.2,
            "expected right.start anchored near 'we' (2.1s), got {}",
            res.segment_right.start
        );
        assert_eq!(res.segment_left.text, "<p>In <b>2026</b></p>");
        assert_eq!(res.segment_right.text, "<p> we launch Sona.</p>");
    }

    #[test]
    fn consecutive_splits_preserve_token_precision() {
        let mut seg = base_segment("alpha beta gamma delta", 0.0, 8.0);
        seg.timing = Some(TranscriptTiming {
            level: TranscriptTimingLevel::Token,
            source: TranscriptTimingSource::Model,
            units: vec![
                TranscriptTimingUnit {
                    text: "alpha".into(),
                    start: 0.0,
                    end: 1.0,
                },
                TranscriptTimingUnit {
                    text: "beta".into(),
                    start: 1.0,
                    end: 2.0,
                },
                TranscriptTimingUnit {
                    text: "gamma".into(),
                    start: 4.0,
                    end: 5.5,
                },
                TranscriptTimingUnit {
                    text: "delta".into(),
                    start: 6.0,
                    end: 8.0,
                },
            ],
        });

        let first = split_transcript_segment(
            seg,
            "alpha".into(),
            " beta gamma delta".into(),
            "seg-2".into(),
            None,
            None,
        );
        let second = split_transcript_segment(
            first.segment_right,
            "beta".into(),
            " gamma delta".into(),
            "seg-3".into(),
            None,
            None,
        );

        // Second split still knows exact 2.0s -> 4.0s silence gap!
        assert!((second.segment_left.end - 2.15).abs() < 1e-6);
        assert!((second.segment_right.start - 4.0).abs() < 1e-6);
    }

    #[test]
    fn subtitle_balanced_dp_avoids_tiny_orphan_and_balances_lines() {
        // 42 CJK chars: weak punct right after 2-char "嗯，" and another weak punct near the middle.
        let text = "嗯，这是一段用于测试专业字幕平衡断行算法的长句子，希望切分结果长度尽量均衡自然";
        let seg = base_segment(text, 0.0, 10.0);
        let mut counter = 1usize;
        let parts = split_segment_for_subtitles(seg, &mut || {
            counter += 1;
            format!("seg-{counter}")
        });

        assert_eq!(
            parts.len(),
            2,
            "expected 2 balanced subtitle lines, got {:?}",
            parts.iter().map(|p| &p.text).collect::<Vec<_>>()
        );
        assert!(
            parts[0].text.chars().count() >= 15 && parts[1].text.chars().count() >= 10,
            "should not emit tiny orphan '嗯，', got {:?}",
            parts.iter().map(|p| &p.text).collect::<Vec<_>>()
        );
        assert!(parts[0].text.ends_with('，'));
    }

    #[test]
    fn subtitle_splits_unpunctuated_long_cjk_text_cleanly() {
        let text = "今天我们要测试一个完全没有任何标点符号的超长连续语音识别字幕段落看看动态规划断行能不能把它切分得非常均衡合理";
        let seg = base_segment(text, 0.0, 15.0);
        let mut counter = 1usize;
        let parts = split_segment_for_subtitles(seg, &mut || {
            counter += 1;
            format!("seg-{counter}")
        });

        assert_eq!(parts.len(), 2);
        let l0 = parts[0].text.chars().count();
        let l1 = parts[1].text.chars().count();
        assert!(l0 <= MAX_SEGMENT_LENGTH_CJK && l1 <= MAX_SEGMENT_LENGTH_CJK);
        assert!(
            l0.abs_diff(l1) <= 4,
            "expected balanced lengths, got {l0} and {l1}"
        );
    }

    #[test]
    fn subtitle_respects_decimals_and_abbreviations() {
        let seg = base_segment("Dr. Lee released v1.2 today. Next sentence!", 0.0, 6.0);
        let mut counter = 1usize;
        let parts = split_segment_for_subtitles(seg, &mut || {
            counter += 1;
            format!("seg-{counter}")
        });

        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].text, "Dr. Lee released v1.2 today.");
        assert_eq!(parts[1].text, "Next sentence!");
    }

    #[test]
    fn subtitle_splits_at_major_acoustic_pause_even_without_punctuation() {
        let mut seg = base_segment("first clause here second clause here", 0.0, 6.0);
        seg.timing = Some(TranscriptTiming {
            level: TranscriptTimingLevel::Token,
            source: TranscriptTimingSource::Model,
            units: vec![
                TranscriptTimingUnit {
                    text: "first".into(),
                    start: 0.0,
                    end: 0.4,
                },
                TranscriptTimingUnit {
                    text: "clause".into(),
                    start: 0.4,
                    end: 0.9,
                },
                TranscriptTimingUnit {
                    text: "here".into(),
                    start: 0.9,
                    end: 1.4,
                },
                // 1.6s silence pause!
                TranscriptTimingUnit {
                    text: "second".into(),
                    start: 3.0,
                    end: 3.6,
                },
                TranscriptTimingUnit {
                    text: "clause".into(),
                    start: 3.6,
                    end: 4.3,
                },
                TranscriptTimingUnit {
                    text: "here".into(),
                    start: 4.3,
                    end: 5.0,
                },
            ],
        });
        let mut counter = 1usize;
        let parts = split_segment_for_subtitles(seg, &mut || {
            counter += 1;
            format!("seg-{counter}")
        });

        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].text, "first clause here");
        assert_eq!(parts[1].text, "second clause here");
        assert!((parts[0].end - 1.55).abs() < 1e-6);
        assert!((parts[1].start - 3.0).abs() < 1e-6);
        assert!((parts[1].end - 5.15).abs() < 1e-6);
    }

    #[test]
    fn subtitle_unsplit_segment_tightens_lead_and_tail_vad_silence_in_place() {
        let mut seg = base_segment("おはようございます。", 90.0, 120.0);
        let tokens: Vec<String> = vec![
            "お".into(),
            "は".into(),
            "よ".into(),
            "う".into(),
            "ご".into(),
            "ざ".into(),
            "い".into(),
            "ま".into(),
            "す".into(),
        ];
        let first_tok_ptr = tokens[0].as_ptr();
        seg.tokens = Some(tokens);
        seg.timestamps = Some(vec![
            102.4, 102.6, 102.8, 103.0, 103.2, 103.5, 103.8, 104.1, 104.4,
        ]);
        // Synthesized durations where the last token absorbs 15.6s of trailing VAD silence.
        seg.durations = Some(vec![0.2, 0.2, 0.2, 0.2, 0.3, 0.3, 0.3, 0.3, 15.6]);

        let parts = split_segment_for_subtitles(seg, &mut || panic!("should not split"));
        assert_eq!(parts.len(), 1);
        // Preserves zero-copy token storage pointer
        assert_eq!(parts[0].tokens.as_ref().unwrap()[0].as_ptr(), first_tok_ptr);
        // Tightened lead silence (102.4 - 0.10 = 102.30) and tail silence (well below 120.0)
        assert!(
            (parts[0].start - 102.3).abs() < 0.02,
            "expected tightened start ~102.30, got {}",
            parts[0].start
        );
        assert!(
            parts[0].end > 104.5 && parts[0].end < 105.6,
            "expected tightened end around ~105.0, got {}",
            parts[0].end
        );
    }

    #[test]
    fn subtitle_single_token_vad_slice_tightens_synthesized_tail_silence() {
        let mut seg = base_segment("はい", 90.0, 120.0);
        seg.tokens = Some(vec!["はい".into()]);
        seg.timestamps = Some(vec![102.4]);
        seg.durations = Some(vec![17.6]);

        let parts = split_segment_for_subtitles(seg, &mut || panic!("should not split"));
        assert_eq!(parts.len(), 1);
        assert!((parts[0].start - 102.3).abs() < 0.02);
        assert!(
            parts[0].end > 102.5 && parts[0].end < 104.0,
            "expected single token tail tightened, got {}",
            parts[0].end
        );
    }

    #[test]
    fn subtitle_multi_part_split_tightens_leading_and_trailing_silence() {
        let mut seg = base_segment("第一句。第二句。", 90.0, 120.0);
        seg.timing = Some(TranscriptTiming {
            level: TranscriptTimingLevel::Token,
            source: TranscriptTimingSource::Model,
            units: vec![
                TranscriptTimingUnit {
                    text: "第".into(),
                    start: 92.0,
                    end: 92.3,
                },
                TranscriptTimingUnit {
                    text: "一".into(),
                    start: 92.3,
                    end: 92.6,
                },
                TranscriptTimingUnit {
                    text: "句".into(),
                    start: 92.6,
                    end: 93.0,
                },
                TranscriptTimingUnit {
                    text: "第".into(),
                    start: 94.0,
                    end: 94.3,
                },
                TranscriptTimingUnit {
                    text: "二".into(),
                    start: 94.3,
                    end: 94.6,
                },
                TranscriptTimingUnit {
                    text: "句".into(),
                    start: 94.6,
                    end: 95.0,
                },
            ],
        });

        let mut counter = 1usize;
        let parts = split_segment_for_subtitles(seg, &mut || {
            counter += 1;
            format!("seg-{counter}")
        });
        assert_eq!(parts.len(), 2);
        assert!((parts[0].start - 91.9).abs() < 1e-6);
        assert!((parts[0].end - 93.15).abs() < 1e-6);
        assert!((parts[1].start - 94.0).abs() < 1e-6);
        assert!((parts[1].end - 95.15).abs() < 1e-6);
    }

    #[test]
    fn subtitle_segment_only_and_unaligned_edges_do_not_over_trim_bounds() {
        // Segment-only timing keeps [start, end] intact.
        let seg_only = base_segment("短句", 90.0, 120.0);
        let parts = split_segment_for_subtitles(seg_only, &mut || panic!("should not split"));
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].start, 90.0);
        assert_eq!(parts[0].end, 120.0);

        // Unaligned leading/trailing speech prevents over-trimming outer bounds.
        let mut unaligned = base_segment("intro matched outro", 10.0, 25.0);
        unaligned.timing = Some(TranscriptTiming {
            level: TranscriptTimingLevel::Token,
            source: TranscriptTimingSource::Model,
            units: vec![TranscriptTimingUnit {
                text: "matched".into(),
                start: 15.0,
                end: 16.0,
            }],
        });
        let parts = split_segment_for_subtitles(unaligned, &mut || panic!("should not split"));
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].start, 10.0);
        assert_eq!(parts[0].end, 25.0);

        // Fullwidth trailing digits are spoken speech and must not be trimmed as trailing silence.
        let mut fullwidth = base_segment("今年２０２６", 10.0, 20.0);
        fullwidth.timing = Some(TranscriptTiming {
            level: TranscriptTimingLevel::Token,
            source: TranscriptTimingSource::Model,
            units: vec![
                TranscriptTimingUnit {
                    text: "今".into(),
                    start: 10.0,
                    end: 10.5,
                },
                TranscriptTimingUnit {
                    text: "年".into(),
                    start: 10.5,
                    end: 11.0,
                },
            ],
        });
        let parts = split_segment_for_subtitles(fullwidth, &mut || panic!("should not split"));
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].end, 20.0);
    }

    #[test]
    fn subtitle_segment_only_multi_sentence_split_distributes_timestamps_linearly() {
        let text = "第一句测试。第二句测试。第三句测试。第四句测试。第五句测试。第六句测试。第七句测试。第八句测试。第九句测试。第十句测试。";
        let seg = base_segment(text, 0.0, 30.0);
        let mut counter = 1usize;
        let parts = split_segment_for_subtitles(seg, &mut || {
            counter += 1;
            format!("seg-{counter}")
        });

        assert_eq!(parts.len(), 10);
        for (i, part) in parts.iter().enumerate() {
            let dur = part.end - part.start;
            assert!(
                dur > 2.0 && dur < 4.0,
                "slice {i} expected ~3.0s duration, got {dur:.3}s ([{:.3}, {:.3}])",
                part.start,
                part.end
            );
            if i > 0 {
                assert!(part.start >= parts[i - 1].end - 1e-6);
            }
        }
        assert!((parts.last().unwrap().end - 30.0).abs() < 1e-6);
    }

    #[test]
    fn subtitle_two_token_vad_slice_tightens_and_slow_single_token_is_preserved() {
        // 2-token utterance with synthesized 17.8s tail silence must tighten.
        let mut two_tok = base_segment("はい", 90.0, 120.0);
        two_tok.tokens = Some(vec!["は".into(), "い".into()]);
        two_tok.timestamps = Some(vec![102.0, 102.2]);
        two_tok.durations = Some(vec![0.2, 17.8]);
        let parts = split_segment_for_subtitles(two_tok, &mut || panic!("should not split"));
        assert_eq!(parts.len(), 1);
        assert!((parts[0].start - 101.9).abs() < 0.02);
        assert!(
            parts[0].end < 103.5,
            "expected tightened end, got {}",
            parts[0].end
        );

        // Genuine 2.6s slow/drawn-out single-token utterance must NOT be over-trimmed.
        let mut slow_one = base_segment("えええー", 0.0, 2.6);
        slow_one.tokens = Some(vec!["えええー".into()]);
        slow_one.timestamps = Some(vec![0.0]);
        slow_one.durations = Some(vec![2.6]);
        let parts = split_segment_for_subtitles(slow_one, &mut || panic!("should not split"));
        assert_eq!(parts.len(), 1);
        assert!((parts[0].end - 2.6).abs() < 1e-6);

        // Degenerate identical timestamps must fall back to SegmentOnly without collapsing duration.
        let mut degen = base_segment("你好世界", 10.0, 15.0);
        degen.tokens = Some(vec!["你".into(), "好".into(), "世".into(), "界".into()]);
        degen.timestamps = Some(vec![10.0, 10.0, 10.0, 10.0]);
        degen.durations = None;
        let parts = split_segment_for_subtitles(degen, &mut || panic!("should not split"));
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].start, 10.0);
        assert_eq!(parts[0].end, 15.0);
    }

    #[test]
    fn degenerate_identical_timestamps_with_synthesized_durations_do_not_collapse_to_zero() {
        let mut seg = base_segment("你好。世界。", 10.0, 15.0);
        seg.tokens = Some(vec!["你".into(), "好".into(), "世".into(), "界".into()]);
        seg.timestamps = Some(vec![10.0, 10.0, 10.0, 10.0]);
        seg.durations = Some(vec![0.0, 0.0, 0.0, 5.0]);
        crate::transcription::transcript::ensure_transcript_segment_timing(&mut seg);

        let mut next = 1usize;
        let parts = split_segment_for_subtitles(seg, &mut || {
            next += 1;
            format!("seg-{next}")
        });
        assert_eq!(parts.len(), 2);
        assert!(parts[0].end > parts[0].start + 1.0);
        assert!(parts[1].end > parts[1].start + 1.0);
    }

    #[test]
    fn nan_timestamps_and_literal_less_than_do_not_panic_or_truncate() {
        assert_eq!(
            strip_html_to_plain_text("x < 5 and y > 2"),
            "x < 5 and y > 2"
        );
        assert_eq!(
            strip_html_to_plain_text("<b>bold</b> &amp; ok"),
            "bold & ok"
        );

        let mut seg = base_segment("Hello world. Next line.", 0.0, 6.0);
        seg.tokens = Some(vec![
            "Hello".into(),
            "world".into(),
            "Next".into(),
            "line".into(),
        ]);
        seg.timestamps = Some(vec![f32::NAN, 0.4, 3.0, 3.5]);
        seg.durations = Some(vec![f32::NAN, 0.5, 0.5, 0.5]);
        let mut next = 1usize;
        let parts = split_segment_for_subtitles(seg, &mut || {
            next += 1;
            format!("seg-{next}")
        });
        assert_eq!(parts.len(), 2);
    }

    #[test]
    fn punctuation_guards_preserve_domains_abbreviations_numbers_and_quotes() {
        let seg = base_segment(
            "Visit example.com or check main.rs, e.g. U.S.A. today.",
            0.0,
            5.0,
        );
        let parts = split_segment_for_subtitles(seg, &mut || panic!("should not hard-split"));
        assert_eq!(parts.len(), 1);

        // Cross-boundary CJK quotes preserve exact timing unit text match on both children.
        let mut quoted = base_segment("第一句。「第二句。」", 0.0, 6.0);
        quoted.tokens = Some(vec![
            "第".into(),
            "一".into(),
            "句".into(),
            "第".into(),
            "二".into(),
            "句".into(),
        ]);
        quoted.timestamps = Some(vec![0.0, 0.5, 1.0, 3.0, 3.5, 4.0]);
        quoted.durations = Some(vec![0.5, 0.5, 0.5, 0.5, 0.5, 0.5]);
        crate::transcription::transcript::ensure_transcript_segment_timing(&mut quoted);
        let mut next = 1usize;
        let parts = split_segment_for_subtitles(quoted, &mut || {
            next += 1;
            format!("seg-{next}")
        });
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].text, "第一句。");
        assert_eq!(parts[1].text, "「第二句。」");
        for part in &parts {
            let joined: String = part
                .timing
                .as_ref()
                .expect("timing preserved")
                .units
                .iter()
                .map(|u| u.text.as_str())
                .collect();
            assert_eq!(joined, part.text);
        }
    }

    #[test]
    fn trailing_silence_tightening_survives_ensure_transcript_segment_timing() {
        let mut seg = base_segment("Hello world", 0.0, 10.0);
        seg.timing = Some(TranscriptTiming {
            level: TranscriptTimingLevel::Token,
            source: TranscriptTimingSource::Model,
            units: vec![
                TranscriptTimingUnit {
                    text: "Hello ".into(),
                    start: 0.5,
                    end: 1.0,
                },
                TranscriptTimingUnit {
                    text: "world".into(),
                    start: 1.0,
                    end: 1.6,
                },
            ],
        });
        crate::transcription::transcript::ensure_transcript_segment_timing(&mut seg);
        let parts = split_segment_for_subtitles(seg, &mut || panic!("should not split"));
        assert_eq!(parts.len(), 1);
        assert!(
            parts[0].end < 2.0,
            "expected trailing silence tightened near 1.75s, got {}",
            parts[0].end
        );
    }

    #[test]
    fn split_segment_for_subtitles_clears_translation_on_all_children() {
        let mut seg = base_segment("第一句。第二句。", 0.0, 4.0);
        seg.translation = Some("First. Second.".to_string());
        seg.draft_translation = Some("Draft.".to_string());
        let mut next = 1usize;
        let parts = split_segment_for_subtitles(seg, &mut || {
            next += 1;
            format!("seg-{next}")
        });
        assert_eq!(parts.len(), 2);
        assert!(parts.iter().all(|p| p.translation.is_none()));
        assert!(parts.iter().all(|p| p.draft_translation.is_none()));
    }
}
