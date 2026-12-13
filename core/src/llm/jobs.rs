use std::collections::HashMap;

use crate::llm::tasks::{LlmSegmentInput, PolishedSegment, SummarySegmentInput, TranslatedSegment};
use crate::transcription::transcript::TranscriptSegment;

pub fn normalized_job_history_id(job_history_id: Option<&str>) -> Option<String> {
    job_history_id
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "current")
        .map(str::to_string)
}

pub fn segment_inputs_from_transcript(segments: &[TranscriptSegment]) -> Vec<LlmSegmentInput> {
    segments
        .iter()
        .map(|segment| LlmSegmentInput {
            id: segment.id.clone(),
            text: segment.text.clone(),
        })
        .collect()
}

pub fn summary_inputs_from_transcript(segments: &[TranscriptSegment]) -> Vec<SummarySegmentInput> {
    segments
        .iter()
        .map(|segment| {
            let text = segment
                .speaker
                .as_ref()
                .map(|speaker| format!("{}: {}", speaker.label, segment.text))
                .unwrap_or_else(|| segment.text.clone());
            SummarySegmentInput {
                id: segment.id.clone(),
                text,
                start: segment.start as f32,
                end: segment.end as f32,
                is_final: segment.is_final,
            }
        })
        .collect()
}

pub fn merge_translated_items_into_segments(
    mut segments: Vec<TranscriptSegment>,
    items: &[TranslatedSegment],
) -> Vec<TranscriptSegment> {
    let items_by_id: HashMap<&str, &TranslatedSegment> =
        items.iter().map(|item| (item.id.as_str(), item)).collect();
    for segment in &mut segments {
        if let Some(item) = items_by_id.get(segment.id.as_str()) {
            segment.translation = Some(item.translation.clone());
        }
    }
    segments
}

pub fn merge_polished_items_into_segments(
    mut segments: Vec<TranscriptSegment>,
    items: &[PolishedSegment],
) -> Vec<TranscriptSegment> {
    let items_by_id: HashMap<&str, &PolishedSegment> =
        items.iter().map(|item| (item.id.as_str(), item)).collect();
    for segment in &mut segments {
        if let Some(item) = items_by_id.get(segment.id.as_str()) {
            segment.text = item.text.clone();
        }
    }
    segments
}

pub fn compute_summary_source_fingerprint(segments: &[TranscriptSegment]) -> String {
    segments
        .iter()
        .map(|segment| {
            let (speaker_id, speaker_label, speaker_kind) =
                segment.speaker.as_ref().map_or(("", "", ""), |speaker| {
                    (
                        speaker.id.as_str(),
                        speaker.label.as_str(),
                        speaker.kind.as_str(),
                    )
                });
            format!(
                "{}:{}:{}:{}:{}:{}:{}:{}",
                segment.id,
                segment.text,
                segment.start,
                segment.end,
                segment.is_final,
                speaker_id,
                speaker_label,
                speaker_kind
            )
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// Compare against the same source fields used when generating a summary. Legacy
/// desktop records omitted speaker fields or included an optional confidence score.
/// Match the known current row first: text itself can contain `:` and `|`.
pub fn is_summary_stale(fingerprint: &str, segments: &[TranscriptSegment]) -> bool {
    let mut remaining = fingerprint;
    for (index, segment) in segments.iter().enumerate() {
        if index != 0 {
            let Some(rest) = remaining.strip_prefix('|') else {
                return true;
            };
            remaining = rest;
        }
        let row = compute_summary_source_fingerprint(std::slice::from_ref(segment));
        if let Some(rest) = remaining.strip_prefix(&row) {
            remaining = rest;
            if let Some(scored) = remaining.strip_prefix(':') {
                let score = scored.split('|').next().unwrap_or_default();
                if !score.is_empty() && !score.parse::<f64>().is_ok_and(f64::is_finite) {
                    return true;
                }
                remaining = &scored[score.len()..];
            }
        } else if segment.speaker.is_none()
            && let Some(rest) = row
                .strip_suffix(":::")
                .and_then(|old| remaining.strip_prefix(old))
        {
            remaining = rest;
        } else {
            return true;
        }
    }
    !remaining.is_empty()
}
