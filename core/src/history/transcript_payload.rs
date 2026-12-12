use serde::Deserialize;
use serde_json::{Map, Value, from_value};

use crate::history::error::HistoryTranscriptError;
use crate::transcription::transcript::{TranscriptSegment, normalize_transcript_segments};

pub struct NormalizedHistoryTranscript {
    pub segments: Vec<TranscriptSegment>,
    pub preview_text: String,
    pub search_content: String,
}

pub fn normalize_history_transcript_segments(
    segments: Value,
) -> Result<NormalizedHistoryTranscript, HistoryTranscriptError> {
    let Value::Array(segments) = segments else {
        return Err(HistoryTranscriptError::ExpectedArray {
            subject: "History transcript segments".to_string(),
        });
    };
    let parsed_segments = segments
        .into_iter()
        .enumerate()
        .map(|(index, segment)| parse_history_transcript_segment(segment, index))
        .collect::<Result<Vec<_>, _>>()?;

    Ok(canonicalize_history_transcript_segments(parsed_segments))
}

pub fn canonicalize_history_transcript_segments(
    segments: Vec<TranscriptSegment>,
) -> NormalizedHistoryTranscript {
    let segments = normalize_transcript_segments(segments);
    let capacity =
        segments.iter().map(|seg| seg.text.len()).sum::<usize>() + segments.len().saturating_sub(1);
    let mut search_content = String::with_capacity(capacity);
    for (index, segment) in segments.iter().enumerate() {
        if index != 0 {
            search_content.push(' ');
        }
        append_search_text(&mut search_content, &segment.text);
    }
    let preview_text = preview_text_from_search_content(&search_content, !segments.is_empty());
    NormalizedHistoryTranscript {
        segments,
        preview_text,
        search_content,
    }
}

fn parse_history_transcript_segment(
    segment: Value,
    index: usize,
) -> Result<TranscriptSegment, HistoryTranscriptError> {
    // Borrow on the strict path and reuse the owned object for legacy repair.
    match TranscriptSegment::deserialize(&segment) {
        Ok(segment) => Ok(segment),
        Err(strict_error) => {
            let Value::Object(mut normalized) = segment else {
                return Err(HistoryTranscriptError::SegmentMustBeObject {
                    index,
                    reason: strict_error.to_string(),
                });
            };

            ensure_string_field(&mut normalized, "id", &format!("segment-{index}"));
            ensure_string_field(&mut normalized, "text", "");
            ensure_number_field(&mut normalized, "start", 0.0);
            let start = normalized
                .get("start")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            ensure_number_field(&mut normalized, "end", start);
            if normalized.get("isFinal").and_then(Value::as_bool).is_none() {
                normalized.insert("isFinal".to_string(), Value::Bool(true));
            }

            from_value(Value::Object(normalized)).map_err(|error| {
                HistoryTranscriptError::InvalidSegmentSchema {
                    index,
                    reason: error.to_string(),
                }
            })
        }
    }
}

fn ensure_string_field(source: &mut Map<String, Value>, key: &str, fallback: &str) {
    if source.get(key).and_then(Value::as_str).is_some() {
        return;
    }

    source.insert(key.to_string(), Value::String(fallback.to_string()));
}

fn ensure_number_field(source: &mut Map<String, Value>, key: &str, fallback: f64) {
    if source.get(key).and_then(Value::as_f64).is_some() {
        return;
    }

    source.insert(key.to_string(), Value::from(fallback));
}

fn append_search_text(result: &mut String, text: &str) {
    if !text.contains(['<', '>']) {
        result.push_str(text);
        return;
    }
    let mut in_tag = false;
    for ch in text.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => result.push(ch),
            _ => {}
        }
    }
}

fn preview_text_from_search_content(search_content: &str, has_segments: bool) -> String {
    let mut preview_text = search_content.chars().take(100).collect::<String>();
    if has_segments {
        preview_text.push_str("...");
    }
    preview_text
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn search_content_preserves_boundaries_and_legacy_field_defaults() {
        let result = normalize_history_transcript_segments(json!([
            { "text": "<b>hello</b> world<open", "start": 2.5 },
            { "text": "" },
            { "text": "語音>識別" },
            { "text": 12, "id": null, "isFinal": 1 }
        ]))
        .unwrap();
        assert_eq!(result.search_content, "hello world  語音識別 ");
        assert_eq!(result.preview_text, "hello world  語音識別 ...");
        assert_eq!(result.segments[0].end, 2.5);
        assert_eq!(result.segments[3].id, "segment-3");
        assert!(result.segments[3].is_final);
        let empty = normalize_history_transcript_segments(json!([])).unwrap();
        assert!(empty.search_content.is_empty() && empty.preview_text.is_empty());
    }

    #[test]
    fn malformed_segments_keep_their_original_indices() {
        assert!(matches!(
            normalize_history_transcript_segments(json!([{}, null])),
            Err(HistoryTranscriptError::SegmentMustBeObject { index: 1, .. })
        ));
        assert!(matches!(
            normalize_history_transcript_segments(json!([{}, {"timestamps": "invalid"}])),
            Err(HistoryTranscriptError::InvalidSegmentSchema { index: 1, .. })
        ));
        assert!(matches!(
            normalize_history_transcript_segments(json!({})),
            Err(HistoryTranscriptError::ExpectedArray { .. })
        ));
    }
}
