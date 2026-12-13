use crate::transcription::postprocess::TranscriptNormalizationOptions;
use serde::{Deserialize, Serialize};

#[cfg(feature = "specta")]
use specta::Type;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum TranscriptTimingLevel {
    Token,
    Segment,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum TranscriptTimingSource {
    Model,
    Derived,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct TranscriptTimingUnit {
    pub text: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub start: f64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub end: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct TranscriptTiming {
    pub level: TranscriptTimingLevel,
    pub source: TranscriptTimingSource,
    pub units: Vec<TranscriptTimingUnit>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct SpeakerTag {
    pub id: String,
    pub label: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub score: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct SpeakerCandidate {
    pub profile_id: String,
    pub profile_name: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub score: f32,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub rank: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct SpeakerAttribution {
    pub group_id: String,
    pub anonymous_label: String,
    pub state: String,
    pub source: String,
    pub confidence: String,
    pub candidates: Vec<SpeakerCandidate>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct TranscriptSegment {
    pub id: String,
    pub text: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub start: f64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub end: f64,
    pub is_final: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timing: Option<TranscriptTiming>,
    // Legacy raw fields are still written for compatibility with older
    // persisted transcript records and upgrade paths.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<Vec<specta_typescript::Number>>)
    )]
    pub timestamps: Option<Vec<f32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<Vec<specta_typescript::Number>>)
    )]
    pub durations: Option<Vec<f32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft_translation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker: Option<SpeakerTag>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker_attribution: Option<SpeakerAttribution>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct TranscriptUpdate {
    pub remove_ids: Vec<String>,
    pub upsert_segments: Vec<TranscriptSegment>,
}

const MAX_SEGMENT_LENGTH_CJK: usize = 36;
const MAX_SEGMENT_LENGTH_WESTERN: usize = 84;
const ABBREVIATIONS: &[&str] = &[
    "mr", "mrs", "ms", "dr", "prof", "sr", "jr", "st", "vs", "etc", "no", "op", "vol", "fig",
    "inc", "ltd", "co", "dept",
];

#[derive(Clone, Debug)]
struct TokenMap<'a> {
    start_indices: Vec<usize>,
    end_indices: Vec<usize>,
    timestamps: &'a [f32],
}

#[derive(Clone, Debug)]
struct SplitterState {
    current_text: String,
    current_start: f64,
    current_segment_start: f64,
    effective_char_index: usize,
    last_token_index: usize,
    next_token_slice_start: usize,
}

pub fn ensure_transcript_segment_timing(segment: &mut TranscriptSegment) {
    segment.start = segment.start.max(0.0);
    segment.end = segment.end.max(segment.start);

    let timing = segment
        .timing
        .take()
        .map(|timing| TranscriptTiming {
            level: timing.level,
            source: timing.source,
            units: normalize_timing_units(timing.units, segment.start, segment.end),
        })
        .filter(|timing| !timing.units.is_empty())
        .or_else(|| build_timing_from_legacy(segment))
        .unwrap_or_else(|| build_segment_level_timing(segment, TranscriptTimingSource::Derived));

    segment.timing = Some(timing);
}

pub fn normalize_recognizer_text(text: &str) -> String {
    crate::transcription::postprocess::strip_model_control_tags(text)
}

pub fn synthesize_durations(timestamps: &[f32], end_time: f32) -> Option<Vec<f32>> {
    if timestamps.is_empty() {
        return None;
    }

    let mut durations = Vec::with_capacity(timestamps.len());
    for index in 0..timestamps.len() {
        let next_time = if index + 1 < timestamps.len() {
            timestamps[index + 1]
        } else {
            end_time
        };
        durations.push(next_time - timestamps[index]);
    }

    Some(durations)
}

/// Canonicalize timing without building history search or preview text.
pub fn normalize_transcript_segments(
    mut segments: Vec<TranscriptSegment>,
) -> Vec<TranscriptSegment> {
    for segment in &mut segments {
        ensure_transcript_segment_timing(segment);
    }
    segments
}

fn is_meaningful_segment_char(ch: char) -> bool {
    ch.is_alphanumeric()
}

fn effective_length(text: &str) -> usize {
    text.chars()
        .filter(|ch| is_meaningful_segment_char(*ch))
        .count()
}

fn ends_with_abbreviation(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }

    let last_word = trimmed
        .split_whitespace()
        .last()
        .unwrap_or_default()
        .trim_matches(|ch: char| !ch.is_alphanumeric())
        .to_ascii_lowercase();
    ABBREVIATIONS.iter().any(|value| *value == last_word)
}

fn contains_cjk(text: &str) -> bool {
    text.chars()
        .any(crate::transcription::text_alignment::is_cjk_char)
}

fn is_strong_split_char(ch: char) -> bool {
    matches!(ch, '.' | '?' | '!' | '\u{3002}' | '\u{FF01}' | '\u{FF1F}')
}

fn is_weak_split_char(ch: char) -> bool {
    matches!(ch, ',' | ';' | ':' | '\u{FF0C}' | '\u{FF1B}' | '\u{FF1A}')
}

fn split_text_parts(text: &str, is_delimiter: impl Fn(char) -> bool) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut delimiter = false;
    for (index, ch) in text.char_indices() {
        let next = is_delimiter(ch);
        if index > 0 && next != delimiter {
            parts.push(&text[start..index]);
            start = index;
        }
        delimiter = next;
    }
    // An empty result means no boundary: leave the entire segment intact.
    if start != 0 {
        parts.push(&text[start..]);
    }
    parts
}

fn build_token_map<'a>(tokens: &[String], timestamps: &'a [f32]) -> Option<TokenMap<'a>> {
    if tokens.is_empty() || tokens.len() != timestamps.len() {
        return None;
    }

    let mut start_indices = Vec::with_capacity(tokens.len());
    let mut end_indices = Vec::with_capacity(tokens.len());
    let mut current_len = 0usize;

    for token in tokens {
        let token_len = effective_length(token);
        start_indices.push(current_len);
        current_len += token_len;
        end_indices.push(current_len);
    }

    Some(TokenMap {
        start_indices,
        end_indices,
        timestamps,
    })
}

fn find_timestamp_from_map(
    map: &TokenMap<'_>,
    effective_index: usize,
    hint_index: usize,
) -> Option<(f32, usize)> {
    if hint_index < map.start_indices.len()
        && map.start_indices[hint_index] <= effective_index
        && effective_index < map.end_indices[hint_index]
    {
        return Some((map.timestamps[hint_index], hint_index));
    }

    let next = hint_index + 1;
    if next < map.start_indices.len()
        && map.start_indices[next] <= effective_index
        && effective_index < map.end_indices[next]
    {
        return Some((map.timestamps[next], next));
    }

    let mut left = if hint_index < map.start_indices.len()
        && map.start_indices[hint_index] <= effective_index
    {
        hint_index
    } else {
        0
    };
    let mut right = map.start_indices.len().saturating_sub(1);
    let mut index = None;

    while left <= right {
        let mid = (left + right) / 2;
        if map.start_indices[mid] <= effective_index {
            index = Some(mid);
            left = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            right = mid - 1;
        }
    }

    let found_index = index?;
    if effective_index >= map.end_indices[found_index] {
        return None;
    }

    Some((map.timestamps[found_index], found_index))
}

fn split_segment_by_parts<F, G>(
    mut segment: TranscriptSegment,
    is_delimiter: F,
    check_abbreviations: bool,
    next_id: &mut G,
) -> Vec<TranscriptSegment>
where
    F: Fn(char) -> bool + Copy,
    G: FnMut() -> String,
{
    let parts = split_text_parts(&segment.text, is_delimiter);
    if parts.is_empty() {
        return vec![segment];
    }

    let token_map = segment
        .tokens
        .as_deref()
        .zip(segment.timestamps.as_deref())
        .and_then(|(tokens, timestamps)| build_token_map(tokens, timestamps));
    let total_duration = segment.end - segment.start;
    let total_char_len = segment.text.chars().count().max(1);

    let mut state = SplitterState {
        current_text: String::new(),
        current_start: segment.start,
        current_segment_start: token_map
            .as_ref()
            .and_then(|map| map.timestamps.first().copied())
            .map(|value| value as f64)
            .unwrap_or(segment.start),
        effective_char_index: 0,
        last_token_index: 0,
        next_token_slice_start: 0,
    };

    let mut results = Vec::new();
    // Token ranges are disjoint, so move each string into its child once.
    let mut child_tokens = |range: std::ops::Range<usize>| {
        segment
            .tokens
            .as_mut()
            .map(|tokens| tokens[range].iter_mut().map(std::mem::take).collect())
    };

    for part in parts {
        let part_effective_len = effective_length(part);
        let is_delimiter_part = part.chars().next().map(is_delimiter).unwrap_or(false);

        if is_delimiter_part {
            let should_merge = check_abbreviations
                && part.contains('.')
                && ends_with_abbreviation(&state.current_text);
            state.current_text.push_str(part);
            state.effective_char_index += part_effective_len;

            if should_merge {
                continue;
            }

            let fallback_ratio = state.current_text.chars().count() as f64 / total_char_len as f64;
            let fallback_segment_end = state.current_start + fallback_ratio * total_duration;

            let mut segment_end = fallback_segment_end;
            let mut current_tokens = None;
            let mut current_timestamps = None;
            let mut current_durations = None;

            if let Some(map) = token_map.as_ref() {
                let mut slice_end = map.timestamps.len();
                if let Some((timestamp, found_index)) =
                    find_timestamp_from_map(map, state.effective_char_index, state.last_token_index)
                {
                    slice_end = found_index;
                    segment_end = timestamp as f64;
                    state.last_token_index = found_index;
                }

                if slice_end > state.next_token_slice_start {
                    let range = state.next_token_slice_start..slice_end;
                    current_tokens = child_tokens(range.clone());
                    current_timestamps = Some(map.timestamps[range].to_vec());
                    if let Some(durations) = segment
                        .durations
                        .as_ref()
                        .filter(|values| values.len() == map.timestamps.len())
                    {
                        current_durations =
                            Some(durations[state.next_token_slice_start..slice_end].to_vec());
                    }
                    state.next_token_slice_start = slice_end;
                }

                if let Some(timestamps) = current_timestamps
                    .as_ref()
                    .filter(|values| !values.is_empty())
                {
                    state.current_segment_start = timestamps[0] as f64;
                }
            }

            let child = TranscriptSegment {
                id: if results.is_empty() {
                    segment.id.clone()
                } else {
                    next_id()
                },
                text: state.current_text.trim().to_string(),
                start: state.current_segment_start,
                end: segment_end.max(state.current_segment_start),
                is_final: true,
                timing: None,
                tokens: current_tokens,
                timestamps: current_timestamps,
                durations: current_durations,
                translation: segment.translation.clone(),
                draft_translation: None,
                speaker: segment.speaker.clone(),
                speaker_attribution: segment.speaker_attribution.clone(),
            };

            results.push(child);

            state.current_start = segment_end;
            state.current_segment_start = segment_end;
            state.current_text.clear();

            if let Some(map) = token_map.as_ref()
                && state.last_token_index == state.next_token_slice_start
                && state.next_token_slice_start < map.timestamps.len()
            {
                state.current_segment_start = map.timestamps[state.next_token_slice_start] as f64;
                state.current_start = state.current_segment_start;
            }

            continue;
        }

        state.current_text.push_str(part);
        state.effective_char_index += part_effective_len;
    }

    if !state.current_text.trim().is_empty() {
        let mut current_tokens = None;
        let mut current_timestamps = None;
        let mut current_durations = None;

        if let Some(map) = token_map.as_ref() {
            let range = state.next_token_slice_start..map.timestamps.len();
            current_tokens = child_tokens(range.clone());
            current_timestamps = Some(map.timestamps[range].to_vec());
            if let Some(durations) = segment
                .durations
                .as_ref()
                .filter(|values| values.len() == map.timestamps.len())
            {
                current_durations = Some(durations[state.next_token_slice_start..].to_vec());
            }
            if let Some(timestamps) = current_timestamps
                .as_ref()
                .filter(|values| !values.is_empty())
            {
                state.current_segment_start = timestamps[0] as f64;
            }
        }

        let child = TranscriptSegment {
            id: if results.is_empty() {
                segment.id.clone()
            } else {
                next_id()
            },
            text: state.current_text.trim().to_string(),
            start: state.current_segment_start,
            end: segment.end,
            is_final: true,
            timing: None,
            tokens: current_tokens,
            timestamps: current_timestamps,
            durations: current_durations,
            translation: segment.translation.clone(),
            draft_translation: None,
            speaker: segment.speaker.clone(),
            speaker_attribution: segment.speaker_attribution.clone(),
        };

        results.push(child);
    }

    results
}

fn split_segment_by_punctuation_rules<G>(
    segment: TranscriptSegment,
    next_id: &mut G,
    final_segments: &mut Vec<TranscriptSegment>,
) where
    G: FnMut() -> String,
{
    let first_pass = split_segment_by_parts(segment, is_strong_split_char, true, next_id);

    for segment in first_pass {
        let limit = if contains_cjk(&segment.text) {
            MAX_SEGMENT_LENGTH_CJK
        } else {
            MAX_SEGMENT_LENGTH_WESTERN
        };

        if segment.text.chars().count() > limit {
            final_segments.extend(split_segment_by_parts(
                segment,
                is_weak_split_char,
                false,
                next_id,
            ));
        } else {
            final_segments.push(segment);
        }
    }
}

pub fn apply_timeline_normalization_with_id_generator<F>(
    segments: Vec<TranscriptSegment>,
    options: TranscriptNormalizationOptions,
    mut next_id: F,
) -> Vec<TranscriptSegment>
where
    F: FnMut() -> String,
{
    if !options.enable_timeline {
        return normalize_transcript_segments(segments);
    }

    let mut results = Vec::with_capacity(segments.len());
    for segment in segments {
        if segment.is_final {
            split_segment_by_punctuation_rules(segment, &mut next_id, &mut results);
        } else {
            results.push(segment);
        }
    }

    results.sort_by(|left, right| {
        left.start
            .partial_cmp(&right.start)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                left.end
                    .partial_cmp(&right.end)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });

    normalize_transcript_segments(results)
}

pub fn build_transcript_update_with_id_generator<F>(
    segment: TranscriptSegment,
    options: TranscriptNormalizationOptions,
    next_id: F,
) -> TranscriptUpdate
where
    F: FnMut() -> String,
{
    let remove_ids = if options.enable_timeline && segment.is_final {
        vec![segment.id.clone()]
    } else {
        Vec::new()
    };

    TranscriptUpdate {
        remove_ids,
        upsert_segments: apply_timeline_normalization_with_id_generator(
            vec![segment],
            options,
            next_id,
        ),
    }
}

pub(crate) fn normalize_timing_units_impl(
    units: Vec<(String, f64, f64)>,
    segment_start: f64,
    segment_end: f64,
) -> Vec<(String, f64, f64)> {
    let safe_start = segment_start.max(0.0);
    let safe_end = segment_end.max(safe_start);

    let unit_count = units.len();

    units
        .into_iter()
        .enumerate()
        .filter_map(|(index, (text, start, end))| {
            if text.is_empty() {
                return None;
            }

            let s = start.max(safe_start).min(safe_end);
            let fallback_end = if index + 1 == unit_count { safe_end } else { s };
            let e = end.max(fallback_end).min(safe_end).max(s);

            Some((text, s, e))
        })
        .collect()
}

fn normalize_timing_units(
    units: Vec<TranscriptTimingUnit>,
    segment_start: f64,
    segment_end: f64,
) -> Vec<TranscriptTimingUnit> {
    let tuples = units
        .into_iter()
        .map(|u| (u.text, u.start, u.end))
        .collect();
    normalize_timing_units_impl(tuples, segment_start, segment_end)
        .into_iter()
        .map(|(text, start, end)| TranscriptTimingUnit { text, start, end })
        .collect()
}

fn build_segment_level_timing(
    segment: &TranscriptSegment,
    source: TranscriptTimingSource,
) -> TranscriptTiming {
    TranscriptTiming {
        level: TranscriptTimingLevel::Segment,
        source,
        units: vec![TranscriptTimingUnit {
            text: segment.text.clone(),
            start: segment.start,
            end: segment.end,
        }],
    }
}

fn build_token_windows(
    timestamps: &[f32],
    durations: Option<&[f32]>,
    segment_end: f64,
) -> Vec<(f64, f64)> {
    timestamps
        .iter()
        .enumerate()
        .map(|(index, timestamp)| {
            let start = *timestamp as f64;
            let explicit_end = durations
                .and_then(|values| values.get(index))
                .map(|value| start + (*value as f64).max(0.0));
            let next_start = timestamps.get(index + 1).map(|value| *value as f64);
            let end = explicit_end
                .or(next_start)
                .unwrap_or(segment_end)
                .max(start);
            (start, end)
        })
        .collect()
}

fn build_aligned_timing_units(
    text: &str,
    tokens: &[String],
    timestamps: &[f32],
    durations: Option<&[f32]>,
    segment_end: f64,
) -> Option<Vec<TranscriptTimingUnit>> {
    if tokens.is_empty() || tokens.len() != timestamps.len() {
        return None;
    }

    let windows = build_token_windows(timestamps, durations, segment_end);
    let aligned_units =
        crate::transcription::text_alignment::align_text_units_to_tokens(text, tokens)?;

    Some(
        aligned_units
            .into_iter()
            .map(|unit| {
                let start = windows
                    .get(unit.token_index)
                    .map(|w| w.0)
                    .unwrap_or(segment_end);
                let end_token = unit.token_end_exclusive.max(unit.token_index + 1);
                let end = windows
                    .get(end_token.saturating_sub(1))
                    .map(|w| w.1)
                    .unwrap_or(segment_end)
                    .max(start);
                TranscriptTimingUnit {
                    text: unit.text,
                    start,
                    end,
                }
            })
            .collect(),
    )
}

fn build_timing_from_legacy(segment: &TranscriptSegment) -> Option<TranscriptTiming> {
    let tokens = segment.tokens.as_ref()?;
    let timestamps = segment.timestamps.as_ref()?;
    if tokens.is_empty() || tokens.len() != timestamps.len() {
        return None;
    }

    let durations = segment
        .durations
        .as_ref()
        .filter(|values| values.len() == tokens.len())
        .map(|values| values.as_slice());
    let units =
        build_aligned_timing_units(&segment.text, tokens, timestamps, durations, segment.end)?;
    let units = normalize_timing_units(units, segment.start, segment.end);
    if units.is_empty() {
        return None;
    }

    Some(TranscriptTiming {
        level: TranscriptTimingLevel::Token,
        source: TranscriptTimingSource::Model,
        units,
    })
}

fn is_meaningful_text_char(ch: char) -> bool {
    ch.is_alphanumeric()
}

fn extract_meaningful_text(text: &str) -> String {
    text.chars()
        .filter(|ch| is_meaningful_text_char(*ch))
        .collect()
}

fn extract_ascii_digits(text: &str) -> String {
    text.chars().filter(|ch| ch.is_ascii_digit()).collect()
}

fn is_preservable_trailing_punctuation(ch: char) -> bool {
    matches!(
        ch,
        '。' | '，'
            | '！'
            | '？'
            | '：'
            | '；'
            | '、'
            | '.'
            | ','
            | '!'
            | '?'
            | ':'
            | ';'
            | ')'
            | '）'
            | ']'
            | '】'
            | '}'
            | '」'
            | '』'
            | '》'
            | '〉'
            | '"'
            | '\''
            | '”'
            | '’'
    )
}

fn extract_trailing_punctuation(text: &str) -> String {
    let trimmed = text.trim_end();
    if trimmed.is_empty() {
        return String::new();
    }

    let mut start = trimmed.len();
    for (idx, ch) in trimmed.char_indices().rev() {
        if is_preservable_trailing_punctuation(ch) {
            start = idx;
        } else {
            break;
        }
    }

    if start < trimmed.len() {
        trimmed[start..].to_string()
    } else {
        String::new()
    }
}

fn merge_cleaned_text_with_trailing_punctuation(
    cleaned_text: &str,
    formatted_text: &str,
) -> String {
    let mut result = cleaned_text.trim().to_string();
    let trailing_punctuation = extract_trailing_punctuation(formatted_text);

    if !trailing_punctuation.is_empty() && !result.ends_with(&trailing_punctuation) {
        result.push_str(&trailing_punctuation);
    }

    result
}

fn should_fallback_to_cleaned_text(cleaned_text: &str, formatted_text: &str) -> bool {
    let cleaned_meaningful = extract_meaningful_text(cleaned_text);
    if cleaned_meaningful.is_empty() {
        return false;
    }

    let formatted_meaningful = extract_meaningful_text(formatted_text);
    if formatted_meaningful.is_empty() {
        return true;
    }

    let cleaned_digits = extract_ascii_digits(cleaned_text);
    !cleaned_digits.is_empty() && extract_ascii_digits(formatted_text) != cleaned_digits
}

pub fn select_final_transcript_text(cleaned_text: &str, formatted_text: &str) -> String {
    let normalized_formatted = normalize_recognizer_text(formatted_text);
    if should_fallback_to_cleaned_text(cleaned_text, &normalized_formatted) {
        return merge_cleaned_text_with_trailing_punctuation(cleaned_text, &normalized_formatted);
    }

    normalized_formatted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_segment_keeps_camel_case_transport_shape() {
        let segment = TranscriptSegment {
            id: "seg-1".to_string(),
            text: "hello".to_string(),
            start: 0.0,
            end: 1.0,
            is_final: true,
            timing: None,
            tokens: None,
            timestamps: None,
            durations: None,
            translation: None,
            draft_translation: None,
            speaker: None,
            speaker_attribution: None,
        };

        let value = serde_json::to_value(segment).unwrap();

        assert_eq!(value["isFinal"], true);
        assert!(value.get("is_final").is_none());
    }

    fn sample_segment(text: &str, start: f64, end: f64) -> TranscriptSegment {
        TranscriptSegment {
            id: "segment-1".to_string(),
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
    #[ignore = "manual mixed-script ASR timing and timeline measurement"]
    fn measure_transcript_timeline() {
        use std::time::Instant;
        for (label, text) in [
            ("plain", "Sona 2026 今天测试 speech recognition"),
            ("split", "Dr. Lee 说你好。 Next sentence!"),
        ] {
            let segments = (0..2_000)
                .map(|i| {
                    let start = i as f64 * 4.0;
                    let mut segment = sample_segment(text, start, start + 4.0);
                    segment.id = format!("s{i}");
                    let tokens: Vec<_> = text.chars().map(|c| c.to_string()).collect();
                    segment.timestamps = Some(
                        (0..tokens.len())
                            .map(|n| start as f32 + n as f32 * 0.1)
                            .collect(),
                    );
                    segment.tokens = Some(tokens);
                    segment
                })
                .collect::<Vec<_>>();
            let canonical = normalize_transcript_segments(segments.clone());
            for (mode, source, enable_timeline) in
                [("align", &segments, false), ("timeline", &canonical, true)]
            {
                let mut elapsed = Vec::new();
                let mut children = 0;
                for _ in 0..7 {
                    let input = source.clone();
                    let start = Instant::now();
                    let output = apply_timeline_normalization_with_id_generator(
                        input,
                        TranscriptNormalizationOptions { enable_timeline },
                        || "child".to_string(),
                    );
                    elapsed.push(start.elapsed());
                    children = std::hint::black_box(&output).len();
                }
                elapsed.sort();
                println!("{label} {mode}: n={children} median={:?}", elapsed[3]);
                assert_eq!(
                    children,
                    if label == "split" && enable_timeline {
                        4_000
                    } else {
                        2_000
                    }
                );
            }
        }
    }

    #[test]
    fn ensure_transcript_segment_timing_builds_token_level_units_from_legacy_fields() {
        let mut segment = TranscriptSegment {
            text: "你好世界".to_string(),
            tokens: Some(vec![
                "你".to_string(),
                "好".to_string(),
                "世".to_string(),
                "界".to_string(),
            ]),
            timestamps: Some(vec![0.0, 0.25, 0.5, 0.75]),
            durations: Some(vec![0.25, 0.25, 0.25, 0.25]),
            ..sample_segment("你好世界", 0.0, 1.0)
        };

        ensure_transcript_segment_timing(&mut segment);

        let timing = segment.timing.expect("timing should exist");
        assert_eq!(timing.level, TranscriptTimingLevel::Token);
        assert_eq!(timing.source, TranscriptTimingSource::Model);
        assert_eq!(timing.units.len(), 4);
        assert_eq!(timing.units[0].text, "你");
        assert_eq!(timing.units[0].start, 0.0);
        assert_eq!(timing.units[3].text, "界");
        assert_eq!(timing.units[3].end, 1.0);
    }

    #[test]
    fn ensure_transcript_segment_timing_moves_existing_text_and_preserves_fallbacks() {
        let mut segment = sample_segment("hello", 1.0, 3.0);
        segment.timing = Some(TranscriptTiming {
            level: TranscriptTimingLevel::Token,
            source: TranscriptTimingSource::Model,
            units: vec![
                TranscriptTimingUnit {
                    text: String::new(),
                    start: 0.0,
                    end: 0.0,
                },
                TranscriptTimingUnit {
                    text: "hello".to_string(),
                    start: 0.0,
                    end: 2.0,
                },
            ],
        });
        let text_ptr = segment.timing.as_ref().unwrap().units[1].text.as_ptr();

        ensure_transcript_segment_timing(&mut segment);

        let timing = segment.timing.as_ref().unwrap();
        assert_eq!(timing.level, TranscriptTimingLevel::Token);
        assert_eq!(timing.source, TranscriptTimingSource::Model);
        assert_eq!(timing.units.len(), 1);
        assert_eq!(timing.units[0].text.as_ptr(), text_ptr);
        assert_eq!(timing.units[0].start, 1.0);
        assert_eq!(timing.units[0].end, 3.0);

        segment.timing.as_mut().unwrap().units[0].text.clear();
        segment.tokens = Some(vec!["hello".to_string()]);
        segment.timestamps = Some(vec![1.5]);
        ensure_transcript_segment_timing(&mut segment);
        let timing = segment.timing.as_ref().unwrap();
        assert_eq!(timing.source, TranscriptTimingSource::Model);
        assert_eq!(timing.units[0].text, "hello");
        assert_eq!(timing.units[0].start, 1.5);

        segment.timing.as_mut().unwrap().units.clear();
        segment.tokens = None;
        ensure_transcript_segment_timing(&mut segment);
        let timing = segment.timing.as_ref().unwrap();
        assert_eq!(timing.level, TranscriptTimingLevel::Segment);
        assert_eq!(timing.source, TranscriptTimingSource::Derived);
        assert_eq!(timing.units[0].text, "hello");
        assert_eq!(timing.units[0].start, 1.0);
    }

    #[test]
    fn ensure_transcript_segment_timing_falls_back_to_segment_level_without_token_timestamps() {
        let mut segment = TranscriptSegment {
            tokens: Some(vec!["Hello".to_string(), "world".to_string()]),
            ..sample_segment("Hello world", 1.0, 3.0)
        };

        ensure_transcript_segment_timing(&mut segment);

        let timing = segment.timing.expect("timing should exist");
        assert_eq!(timing.level, TranscriptTimingLevel::Segment);
        assert_eq!(timing.source, TranscriptTimingSource::Derived);
        assert_eq!(
            timing.units,
            vec![TranscriptTimingUnit {
                text: "Hello world".to_string(),
                start: 1.0,
                end: 3.0,
            }]
        );
    }

    #[test]
    fn normalize_recognizer_text_strips_leading_model_tags() {
        assert_eq!(
            normalize_recognizer_text("  <|zh|><|withitn|><|noise|> 123. "),
            "123."
        );
    }

    #[test]
    fn normalize_recognizer_text_strips_sil_tags() {
        assert_eq!(normalize_recognizer_text("<sil>"), "");
        assert_eq!(normalize_recognizer_text("  <sil>  "), "");
        assert_eq!(normalize_recognizer_text("<sil> 123. "), "123.");
        assert_eq!(normalize_recognizer_text("123. <sil>"), "123.");
        assert_eq!(
            normalize_recognizer_text("  <|zh|><|withitn|><sil> 123. "),
            "123."
        );
        assert_eq!(
            normalize_recognizer_text("<sil>你好<sil>世界<sil>"),
            "你好世界"
        );
    }

    #[test]
    fn synthesize_durations_uses_next_timestamp_and_segment_end() {
        let durations = synthesize_durations(&[0.0, 0.25, 0.75], 1.25).unwrap();

        assert_eq!(durations, vec![0.25, 0.5, 0.5]);
        assert_eq!(synthesize_durations(&[], 1.25), None);
    }

    #[test]
    fn timeline_moves_unsplit_storage_and_partitions_tokens_across_both_passes() {
        let options = TranscriptNormalizationOptions {
            enable_timeline: true,
        };
        let mut plain = sample_segment("Hello", 0.0, 1.0);
        plain.tokens = Some(vec!["Hello".to_owned()]);
        plain.timestamps = Some(vec![0.0]);
        let original = plain.tokens.as_ref().unwrap()[0].as_ptr();
        let result = apply_timeline_normalization_with_id_generator(vec![plain], options, || {
            panic!("no split")
        });
        assert_eq!(result[0].tokens.as_ref().unwrap()[0].as_ptr(), original);

        let text = format!("Dr. Lee! {}，{}", "你".repeat(20), "好".repeat(20));
        let mut segment = sample_segment(&text, 0.0, 60.0);
        let tokens = text.chars().map(|c| c.to_string()).collect::<Vec<_>>();
        let pointers = tokens.iter().map(|t| t.as_ptr()).collect::<Vec<_>>();
        segment.timestamps = Some((0..tokens.len()).map(|i| i as f32).collect());
        segment.durations = Some(vec![1.0; tokens.len()]);
        segment.tokens = Some(tokens);
        let mut ids = ["strong", "weak"].into_iter();
        let children =
            apply_timeline_normalization_with_id_generator(vec![segment], options, || {
                ids.next().unwrap().to_string()
            });
        assert_eq!(
            children.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            ["segment-1", "strong", "weak"]
        );
        assert_eq!(children[0].text, "Dr. Lee!");
        assert_eq!(
            children
                .iter()
                .flat_map(|s| s.tokens.as_ref().unwrap())
                .map(|t| t.as_ptr())
                .collect::<Vec<_>>(),
            pointers
        );
        for child in children {
            let count = child.tokens.unwrap().len();
            assert_eq!(child.timestamps.unwrap().len(), count);
            assert_eq!(child.durations.unwrap().len(), count);
        }
    }

    #[test]
    fn apply_timeline_normalization_splits_token_level_segments_with_supplied_ids() {
        let segment = TranscriptSegment {
            text: "Hello. World.".to_string(),
            tokens: Some(vec![
                "Hello".to_string(),
                ".".to_string(),
                "World".to_string(),
                ".".to_string(),
            ]),
            timestamps: Some(vec![0.0, 0.5, 1.0, 1.5]),
            durations: Some(vec![0.5; 4]),
            ..sample_segment("Hello. World.", 0.0, 2.0)
        };
        let mut generated_ids = ["split-segment-2"].into_iter();

        let results = apply_timeline_normalization_with_id_generator(
            vec![segment],
            TranscriptNormalizationOptions {
                enable_timeline: true,
            },
            || generated_ids.next().expect("split id").to_string(),
        );

        assert_eq!(results.len(), 2);
        assert_eq!(results[0].text, "Hello.");
        assert_eq!(results[1].text, "World.");
        assert_eq!(results[0].id, "segment-1");
        assert_eq!(results[1].id, "split-segment-2");
        assert_eq!(
            results[0].timing.as_ref().map(|timing| timing.level),
            Some(TranscriptTimingLevel::Token)
        );
        assert_eq!(
            results[0].timing.as_ref().map(|timing| timing.source),
            Some(TranscriptTimingSource::Model)
        );
        assert!(results[1].start >= results[0].end);
    }

    #[test]
    fn build_transcript_update_replaces_final_segments_atomically_when_timeline_enabled() {
        let mut generated_ids = ["split-segment-2"].into_iter();

        let update = build_transcript_update_with_id_generator(
            sample_segment("Hello. World.", 0.0, 2.0),
            TranscriptNormalizationOptions {
                enable_timeline: true,
            },
            || generated_ids.next().expect("split id").to_string(),
        );

        assert_eq!(update.remove_ids, vec!["segment-1".to_string()]);
        assert_eq!(update.upsert_segments.len(), 2);
        assert_eq!(update.upsert_segments[0].id, "segment-1");
        assert_eq!(update.upsert_segments[1].id, "split-segment-2");
    }

    #[test]
    fn select_final_transcript_text_falls_back_to_cleaned_digits_when_formatting_drops_them() {
        assert_eq!(select_final_transcript_text("123", "。"), "123。");
    }
}
