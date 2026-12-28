use serde::{Deserialize, Serialize};

use crate::text::cjk::join_text_with_boundary_space;
use crate::transcription::transcript::{
    TranscriptSegment, TranscriptTiming, TranscriptTimingLevel, TranscriptTimingSource,
    TranscriptTimingUnit, ensure_transcript_segment_timing, normalize_timing_units_impl,
};

use super::mutation_repository::HistoryMutationError;

#[cfg(feature = "specta")]
use specta::Type;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TranscriptEditOperation {
    UpdateText {
        segment_id: String,
        text: String,
    },
    UpdateTranslation {
        segment_id: String,
        translation: Option<String>,
    },
    Delete {
        segment_id: String,
    },
    MergeNext {
        segment_id: String,
    },
    Split {
        segment_id: String,
        new_segment_id: String,
        left_text: String,
        right_text: String,
        left_translation: Option<String>,
        right_translation: Option<String>,
    },
}

pub fn apply_transcript_edit(
    mut segments: Vec<TranscriptSegment>,
    operation: TranscriptEditOperation,
) -> Result<Vec<TranscriptSegment>, HistoryMutationError> {
    match operation {
        TranscriptEditOperation::UpdateText { segment_id, text } => {
            let segment = find_segment_mut(&mut segments, &segment_id)?;
            segment.text = required_text("Transcript text", text)?;
            segment.draft_translation = None;
            reset_timing(segment);
        }
        TranscriptEditOperation::UpdateTranslation {
            segment_id,
            translation,
        } => {
            let segment = find_segment_mut(&mut segments, &segment_id)?;
            segment.translation = optional_text(translation);
            segment.draft_translation = None;
        }
        TranscriptEditOperation::Delete { segment_id } => {
            let index = find_segment_index(&segments, &segment_id)?;
            segments.remove(index);
        }
        TranscriptEditOperation::MergeNext { segment_id } => {
            let index = find_segment_index(&segments, &segment_id)?;
            if index + 1 >= segments.len() {
                return Err(invalid(
                    "The final transcript segment cannot be merged forward.",
                ));
            }
            let first = &segments[index];
            let second = &segments[index + 1];
            if !first.is_final || !second.is_final {
                return Err(invalid("Only final transcript segments can be merged."));
            }
            if speaker_identity(first) != speaker_identity(second) {
                return Err(invalid(
                    "Transcript segments with different speakers cannot be merged.",
                ));
            }
            let mut merged = first.clone();
            merged.text = join_text(&first.text, &second.text);
            merged.translation =
                join_optional_text(first.translation.as_deref(), second.translation.as_deref());
            merged.draft_translation = None;
            merged.start = first.start.min(second.start);
            merged.end = first.end.max(second.end);
            merged.timing = merge_timing_units(first, second, &merged);
            if merged.timing.is_some() {
                merged.tokens = None;
                merged.timestamps = None;
                merged.durations = None;
                ensure_transcript_segment_timing(&mut merged);
            } else {
                reset_timing(&mut merged);
            }
            segments.splice(index..=index + 1, [merged]);
        }
        TranscriptEditOperation::Split {
            segment_id,
            new_segment_id,
            left_text,
            right_text,
            left_translation,
            right_translation,
        } => {
            validate_id("New segment ID", &new_segment_id)?;
            let new_segment_id = new_segment_id.trim().to_string();
            if segments.iter().any(|segment| segment.id == new_segment_id) {
                return Err(invalid("New transcript segment ID already exists."));
            }
            let index = find_segment_index(&segments, &segment_id)?;
            let original = segments[index].clone();
            if !original.is_final {
                return Err(invalid("Only final transcript segments can be split."));
            }
            let left_text = required_text("Left transcript text", left_text)?;
            let right_text = required_text("Right transcript text", right_text)?;
            let left_translation = optional_text(left_translation);
            let right_translation = optional_text(right_translation);
            if original
                .translation
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
                && (left_translation.is_none() || right_translation.is_none())
            {
                return Err(invalid(
                    "Both translated halves are required when splitting a translated segment.",
                ));
            }

            let split = crate::transcription::splitting::split_transcript_segment(
                original,
                left_text,
                right_text,
                new_segment_id,
                left_translation,
                right_translation,
            );
            segments.splice(index..=index, [split.segment_left, split.segment_right]);
        }
    }
    Ok(segments)
}

fn find_segment_index(
    segments: &[TranscriptSegment],
    segment_id: &str,
) -> Result<usize, HistoryMutationError> {
    validate_id("Transcript segment ID", segment_id)?;
    segments
        .iter()
        .position(|segment| segment.id == segment_id)
        .ok_or_else(|| invalid("Transcript segment was not found."))
}

fn find_segment_mut<'a>(
    segments: &'a mut [TranscriptSegment],
    segment_id: &str,
) -> Result<&'a mut TranscriptSegment, HistoryMutationError> {
    let index = find_segment_index(segments, segment_id)?;
    Ok(&mut segments[index])
}

fn merge_timing_units(
    first: &TranscriptSegment,
    second: &TranscriptSegment,
    merged: &TranscriptSegment,
) -> Option<TranscriptTiming> {
    let first_timing = first.timing.as_ref()?;
    let second_timing = second.timing.as_ref()?;
    if first_timing.level != TranscriptTimingLevel::Token
        || second_timing.level != TranscriptTimingLevel::Token
        || first_timing.units.is_empty()
        || second_timing.units.is_empty()
    {
        return None;
    }

    let first_joined: String = first_timing.units.iter().map(|u| u.text.as_str()).collect();
    let second_joined: String = second_timing
        .units
        .iter()
        .map(|u| u.text.as_str())
        .collect();
    let combined_raw = format!("{first_joined}{second_joined}");
    let combined_spaced = format!("{first_joined} {second_joined}");
    let insert_space = if combined_raw == merged.text {
        false
    } else if combined_spaced == merged.text {
        true
    } else {
        return None;
    };

    let mut tuples: Vec<(String, f64, f64)> = Vec::with_capacity(
        first_timing.units.len() + second_timing.units.len() + usize::from(insert_space),
    );
    for unit in &first_timing.units {
        tuples.push((unit.text.clone(), unit.start, unit.end));
    }
    if insert_space {
        let gap_start = first_timing
            .units
            .last()
            .map(|u| u.end)
            .unwrap_or(first.end);
        let gap_end = second_timing
            .units
            .first()
            .map(|u| u.start)
            .unwrap_or(second.start)
            .max(gap_start);
        tuples.push((" ".to_string(), gap_start, gap_end));
    }
    for unit in &second_timing.units {
        tuples.push((unit.text.clone(), unit.start, unit.end));
    }

    let normalized = normalize_timing_units_impl(tuples, merged.start, merged.end)
        .into_iter()
        .map(|(text, start, end)| TranscriptTimingUnit { text, start, end })
        .collect::<Vec<_>>();
    if normalized.is_empty() {
        return None;
    }

    let source = if first_timing.source == TranscriptTimingSource::Model
        && second_timing.source == TranscriptTimingSource::Model
    {
        TranscriptTimingSource::Model
    } else {
        TranscriptTimingSource::Derived
    };
    Some(TranscriptTiming {
        level: TranscriptTimingLevel::Token,
        source,
        units: normalized,
    })
}

fn reset_timing(segment: &mut TranscriptSegment) {
    segment.timing = None;
    segment.tokens = None;
    segment.timestamps = None;
    segment.durations = None;
    ensure_transcript_segment_timing(segment);
}

fn speaker_identity(segment: &TranscriptSegment) -> Option<(&str, Option<&str>)> {
    segment.speaker.as_ref().map(|speaker| {
        (
            speaker.id.as_str(),
            segment
                .speaker_attribution
                .as_ref()
                .map(|attribution| attribution.group_id.as_str()),
        )
    })
}

fn join_text(left: &str, right: &str) -> String {
    join_text_with_boundary_space(left, right)
}

fn join_optional_text(left: Option<&str>, right: Option<&str>) -> Option<String> {
    let joined = join_text(left.unwrap_or_default(), right.unwrap_or_default());
    (!joined.is_empty()).then_some(joined)
}

fn required_text(label: &str, value: String) -> Result<String, HistoryMutationError> {
    let value = value.trim().to_string();
    if value.is_empty() {
        Err(invalid(&format!("{label} must not be empty.")))
    } else {
        Ok(value)
    }
}

fn optional_text(value: Option<String>) -> Option<String> {
    value.and_then(|value| {
        let value = value.trim().to_string();
        (!value.is_empty()).then_some(value)
    })
}

fn validate_id(label: &str, value: &str) -> Result<(), HistoryMutationError> {
    if value.trim().is_empty() {
        Err(invalid(&format!("{label} must not be empty.")))
    } else {
        Ok(())
    }
}

fn invalid(message: &str) -> HistoryMutationError {
    HistoryMutationError::InvalidRequest(message.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcription::transcript::{
        SpeakerTag, TranscriptTiming, TranscriptTimingLevel, TranscriptTimingSource,
        TranscriptTimingUnit,
    };

    fn segment(id: &str, text: &str, start: f64, end: f64) -> TranscriptSegment {
        TranscriptSegment {
            id: id.to_string(),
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
    fn updating_original_text_clears_legacy_timing_and_rebuilds_derived_timing() {
        let mut original = segment("one", "before", 1.0, 3.0);
        original.tokens = Some(vec!["before".to_string()]);
        original.timestamps = Some(vec![1.0]);
        original.durations = Some(vec![2.0]);

        let changed = apply_transcript_edit(
            vec![original],
            TranscriptEditOperation::UpdateText {
                segment_id: "one".to_string(),
                text: "after".to_string(),
            },
        )
        .unwrap();

        assert_eq!(changed[0].text, "after");
        assert!(changed[0].tokens.is_none());
        assert!(changed[0].timestamps.is_none());
        assert!(changed[0].durations.is_none());
        assert_eq!(
            changed[0].timing.as_ref().unwrap().source,
            TranscriptTimingSource::Derived
        );
    }

    #[test]
    fn cjk_split_without_token_timing_uses_character_ratio() {
        let changed = apply_transcript_edit(
            vec![segment("one", "你好世界", 0.0, 8.0)],
            TranscriptEditOperation::Split {
                segment_id: "one".to_string(),
                new_segment_id: "two".to_string(),
                left_text: "你好".to_string(),
                right_text: "世界".to_string(),
                left_translation: None,
                right_translation: None,
            },
        )
        .unwrap();

        assert_eq!(changed.len(), 2);
        assert_eq!(changed[0].end, 4.0);
        assert_eq!(changed[1].start, 4.0);
    }

    #[test]
    fn split_prefers_nearest_token_timing_boundary() {
        let mut original = segment("one", "one two three", 0.0, 9.0);
        original.timing = Some(TranscriptTiming {
            level: TranscriptTimingLevel::Token,
            source: TranscriptTimingSource::Model,
            units: vec![
                TranscriptTimingUnit {
                    text: "one".into(),
                    start: 0.0,
                    end: 1.0,
                },
                TranscriptTimingUnit {
                    text: "two".into(),
                    start: 1.0,
                    end: 7.0,
                },
                TranscriptTimingUnit {
                    text: "three".into(),
                    start: 7.0,
                    end: 9.0,
                },
            ],
        });

        let changed = apply_transcript_edit(
            vec![original],
            TranscriptEditOperation::Split {
                segment_id: "one".into(),
                new_segment_id: "two".into(),
                left_text: "one two".into(),
                right_text: "three".into(),
                left_translation: None,
                right_translation: None,
            },
        )
        .unwrap();

        assert_eq!(changed[0].end, 7.0);
        assert_eq!(changed[1].start, 7.0);
    }

    #[test]
    fn translated_split_requires_both_translated_halves() {
        let mut original = segment("one", "hello world", 0.0, 2.0);
        original.translation = Some("你好世界".into());

        let result = apply_transcript_edit(
            vec![original],
            TranscriptEditOperation::Split {
                segment_id: "one".into(),
                new_segment_id: "two".into(),
                left_text: "hello".into(),
                right_text: "world".into(),
                left_translation: Some("你好".into()),
                right_translation: None,
            },
        );

        assert!(matches!(
            result,
            Err(HistoryMutationError::InvalidRequest(_))
        ));
    }

    #[test]
    fn merge_rejects_different_speakers_and_delete_allows_empty_transcript() {
        let mut first = segment("one", "first", 0.0, 1.0);
        first.speaker = Some(SpeakerTag {
            id: "a".into(),
            label: "A".into(),
            kind: "known".into(),
            score: None,
        });
        let mut second = segment("two", "second", 1.0, 2.0);
        second.speaker = Some(SpeakerTag {
            id: "b".into(),
            label: "B".into(),
            kind: "known".into(),
            score: None,
        });

        assert!(
            apply_transcript_edit(
                vec![first, second],
                TranscriptEditOperation::MergeNext {
                    segment_id: "one".into()
                },
            )
            .is_err()
        );

        let empty = apply_transcript_edit(
            vec![segment("last", "only", 0.0, 1.0)],
            TranscriptEditOperation::Delete {
                segment_id: "last".into(),
            },
        )
        .unwrap();
        assert!(empty.is_empty());
    }

    #[test]
    fn merge_cjk_and_latin_text_boundaries() {
        let cjk_first = segment("one", "你好", 0.0, 1.0);
        let cjk_second = segment("two", "世界", 1.0, 2.0);
        let merged_cjk = apply_transcript_edit(
            vec![cjk_first, cjk_second],
            TranscriptEditOperation::MergeNext {
                segment_id: "one".into(),
            },
        )
        .unwrap();
        assert_eq!(merged_cjk.len(), 1);
        assert_eq!(merged_cjk[0].text, "你好世界");

        let latin_first = segment("one", "hello", 0.0, 1.0);
        let latin_second = segment("two", "world", 1.0, 2.0);
        let merged_latin = apply_transcript_edit(
            vec![latin_first, latin_second],
            TranscriptEditOperation::MergeNext {
                segment_id: "one".into(),
            },
        )
        .unwrap();
        assert_eq!(merged_latin.len(), 1);
        assert_eq!(merged_latin[0].text, "hello world");
    }

    #[test]
    fn merge_next_preserves_token_timing_and_split_trims_new_id() {
        let mut first = segment("one", "hello", 0.0, 1.0);
        first.timing = Some(TranscriptTiming {
            level: TranscriptTimingLevel::Token,
            source: TranscriptTimingSource::Model,
            units: vec![TranscriptTimingUnit {
                text: "hello".into(),
                start: 0.1,
                end: 0.8,
            }],
        });
        let mut second = segment("two", "world", 1.2, 2.0);
        second.timing = Some(TranscriptTiming {
            level: TranscriptTimingLevel::Token,
            source: TranscriptTimingSource::Model,
            units: vec![TranscriptTimingUnit {
                text: "world".into(),
                start: 1.2,
                end: 1.9,
            }],
        });

        let merged = apply_transcript_edit(
            vec![first, second],
            TranscriptEditOperation::MergeNext {
                segment_id: "one".into(),
            },
        )
        .unwrap();
        let timing = merged[0].timing.as_ref().unwrap();
        assert_eq!(timing.level, TranscriptTimingLevel::Token);
        assert_eq!(timing.source, TranscriptTimingSource::Model);
        let joined: String = timing.units.iter().map(|u| u.text.as_str()).collect();
        assert_eq!(joined, "hello world");

        let split = apply_transcript_edit(
            merged,
            TranscriptEditOperation::Split {
                segment_id: "one".into(),
                new_segment_id: "  seg-2  ".into(),
                left_text: "hello".into(),
                right_text: "world".into(),
                left_translation: None,
                right_translation: None,
            },
        )
        .unwrap();
        assert_eq!(split[1].id, "seg-2");
    }
}
