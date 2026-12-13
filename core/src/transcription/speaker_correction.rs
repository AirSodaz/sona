use crate::transcription::SpeakerCorrectionError;
use crate::transcription::speaker::SpeakerProfile;
use crate::transcription::transcript::{
    SpeakerAttribution, SpeakerCandidate, SpeakerTag, TranscriptSegment,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ApplySpeakerProfileToGroupRequest {
    pub segments: Vec<TranscriptSegment>,
    pub group_id: String,
    pub target_profile_id: String,
    pub speaker_profiles: Vec<SpeakerProfile>,
    pub enabled_speaker_profile_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SpeakerGroupRequest {
    pub segments: Vec<TranscriptSegment>,
    pub group_id: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SpeakerCorrectionResponse {
    pub segments: Vec<TranscriptSegment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled_speaker_profile_ids: Option<Vec<String>>,
}

pub(super) fn resolve_segment_group_id(segment: &TranscriptSegment) -> &str {
    segment
        .speaker_attribution
        .as_ref()
        .map(|a| a.group_id.as_str())
        .filter(|id| !id.trim().is_empty())
        .or_else(|| {
            segment
                .speaker
                .as_ref()
                .map(|s| s.id.as_str())
                .filter(|id| !id.trim().is_empty())
        })
        .unwrap_or_else(|| {
            if segment.speaker.is_some() || segment.speaker_attribution.is_some() {
                &segment.id
            } else {
                ""
            }
        })
}

fn confirmed_anonymous_label(segment: &TranscriptSegment) -> String {
    segment
        .speaker_attribution
        .as_ref()
        .map(|attribution| attribution.anonymous_label.clone())
        .filter(|label| !label.is_empty())
        .or_else(|| {
            segment
                .speaker
                .as_ref()
                .filter(|speaker| speaker.kind == "anonymous")
                .map(|speaker| speaker.label.clone())
        })
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| "Speaker".to_string())
}

fn candidates(segment: &TranscriptSegment) -> Vec<SpeakerCandidate> {
    segment
        .speaker_attribution
        .as_ref()
        .map(|attribution| attribution.candidates.clone())
        .unwrap_or_default()
}

fn ensure_group_id(group_id: &str) -> Result<(), SpeakerCorrectionError> {
    if group_id.trim().is_empty() {
        Err(SpeakerCorrectionError::MissingGroupId)
    } else {
        Ok(())
    }
}

fn ordered_enabled_speaker_profile_ids(
    profiles: &[SpeakerProfile],
    existing_ids: &[String],
    next_id: &str,
) -> Vec<String> {
    let enabled_ids: HashSet<&str> = existing_ids
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(next_id))
        .collect();

    profiles
        .iter()
        .filter(|profile| enabled_ids.contains(profile.id.as_str()))
        .map(|profile| profile.id.clone())
        .collect()
}

fn assign_profile(segment: &mut TranscriptSegment, group_id: &str, profile: &SpeakerProfile) {
    let anonymous_label = confirmed_anonymous_label(segment);
    segment.speaker = Some(SpeakerTag {
        id: profile.id.clone(),
        label: profile.name.clone(),
        kind: "identified".into(),
        score: None,
    });
    segment.speaker_attribution = Some(SpeakerAttribution {
        group_id: group_id.to_owned(),
        anonymous_label,
        state: "identified".into(),
        source: "manual".into(),
        confidence: "high".into(),
        candidates: candidates(segment),
    });
}

pub fn apply_speaker_profile_to_group_impl(
    request: ApplySpeakerProfileToGroupRequest,
) -> Result<SpeakerCorrectionResponse, SpeakerCorrectionError> {
    ensure_group_id(&request.group_id)?;

    let target_profile = request
        .speaker_profiles
        .iter()
        .find(|profile| profile.id == request.target_profile_id)
        .ok_or_else(|| SpeakerCorrectionError::ProfileNotFound {
            profile_id: request.target_profile_id.clone(),
        })?;

    let segments = request
        .segments
        .into_iter()
        .map(|mut segment| {
            if resolve_segment_group_id(&segment) == request.group_id {
                assign_profile(&mut segment, &request.group_id, target_profile);
            }
            segment
        })
        .collect();

    let enabled_speaker_profile_ids = ordered_enabled_speaker_profile_ids(
        &request.speaker_profiles,
        &request.enabled_speaker_profile_ids,
        &target_profile.id,
    );

    Ok(SpeakerCorrectionResponse {
        segments,
        enabled_speaker_profile_ids: Some(enabled_speaker_profile_ids),
    })
}

pub fn reset_speaker_group_to_anonymous_impl(
    request: SpeakerGroupRequest,
) -> Result<SpeakerCorrectionResponse, SpeakerCorrectionError> {
    ensure_group_id(&request.group_id)?;

    let segments = request
        .segments
        .into_iter()
        .map(|mut segment| {
            if resolve_segment_group_id(&segment) == request.group_id {
                let anonymous_label = confirmed_anonymous_label(&segment);
                segment.speaker = Some(SpeakerTag {
                    id: request.group_id.clone(),
                    label: anonymous_label.clone(),
                    kind: "anonymous".to_string(),
                    score: None,
                });
                segment.speaker_attribution = Some(SpeakerAttribution {
                    group_id: request.group_id.clone(),
                    anonymous_label,
                    state: "anonymous".to_string(),
                    source: "manual".to_string(),
                    confidence: "low".to_string(),
                    candidates: candidates(&segment),
                });
            }
            segment
        })
        .collect();

    Ok(SpeakerCorrectionResponse {
        segments,
        enabled_speaker_profile_ids: None,
    })
}

pub fn confirm_speaker_group_review_impl(
    request: SpeakerGroupRequest,
) -> Result<SpeakerCorrectionResponse, SpeakerCorrectionError> {
    ensure_group_id(&request.group_id)?;

    let segments = request
        .segments
        .into_iter()
        .map(|mut segment| {
            if resolve_segment_group_id(&segment) == request.group_id {
                let is_identified = segment
                    .speaker
                    .as_ref()
                    .map(|speaker| speaker.kind == "identified")
                    .unwrap_or(false);
                segment.speaker_attribution = Some(SpeakerAttribution {
                    group_id: request.group_id.clone(),
                    anonymous_label: confirmed_anonymous_label(&segment),
                    state: if is_identified {
                        "identified"
                    } else {
                        "anonymous"
                    }
                    .to_string(),
                    source: "manual".to_string(),
                    confidence: if is_identified { "high" } else { "low" }.to_string(),
                    candidates: candidates(&segment),
                });
            }
            segment
        })
        .collect();

    Ok(SpeakerCorrectionResponse {
        segments,
        enabled_speaker_profile_ids: None,
    })
}

/// A local label is not a voice profile. Never invent a profile ID for a typed name.
pub enum ManualSpeakerChange {
    LabelGroup {
        group_id: String,
        label: String,
    },
    NewGroup {
        segment_id: String,
        label: String,
    },
    AssignSegmentProfile {
        segment_id: String,
        profile: SpeakerProfile,
    },
    JoinGroup {
        segment_id: String,
        group_id: String,
    },
    Clear {
        segment_id: String,
    },
}

pub fn speaker_profile_in_scope(profile: &SpeakerProfile, project_id: Option<&str>) -> bool {
    profile.enabled
        && match profile.scope.as_str() {
            "global" => true,
            "project" => project_id
                .is_some_and(|id| !id.is_empty() && profile.project_ids.iter().any(|p| p == id)),
            _ => false,
        }
}

fn checked_label(label: &str) -> Result<&str, SpeakerCorrectionError> {
    let label = label.trim();
    if label.is_empty() || label.chars().count() > 100 || label.chars().any(char::is_control) {
        return Err(SpeakerCorrectionError::InvalidLabel);
    }
    Ok(label)
}

fn set_local_label(segment: &mut TranscriptSegment, id: &str, label: &str, new_group: bool) {
    let anonymous_label = if new_group {
        "Speaker".to_string()
    } else {
        confirmed_anonymous_label(segment)
    };
    segment.speaker = Some(SpeakerTag {
        id: id.into(),
        label: label.into(),
        kind: "anonymous".into(),
        score: None,
    });
    segment.speaker_attribution = Some(SpeakerAttribution {
        group_id: id.into(),
        anonymous_label,
        state: "anonymous".into(),
        source: "manual".into(),
        confidence: "low".into(),
        candidates: if new_group {
            vec![]
        } else {
            candidates(segment)
        },
    });
}

fn unique_index(segments: &[TranscriptSegment], id: &str) -> Result<usize, SpeakerCorrectionError> {
    let mut matches = segments.iter().enumerate().filter(|(_, s)| s.id == id);
    match (matches.next(), matches.next()) {
        (Some((index, _)), None) if !id.trim().is_empty() => Ok(index),
        _ => Err(SpeakerCorrectionError::InvalidSegment),
    }
}

pub fn apply_manual_speaker_change(
    mut segments: Vec<TranscriptSegment>,
    change: ManualSpeakerChange,
) -> Result<Vec<TranscriptSegment>, SpeakerCorrectionError> {
    use ManualSpeakerChange::*;
    match change {
        LabelGroup { group_id, label } => {
            ensure_group_id(&group_id)?;
            let label = checked_label(&label)?;
            let mut found = false;
            for segment in &mut segments {
                if resolve_segment_group_id(segment) == group_id {
                    set_local_label(segment, &group_id, label, false);
                    found = true;
                }
            }
            if !found {
                return Err(SpeakerCorrectionError::UnknownGroup);
            }
        }
        NewGroup { segment_id, label } => {
            let index = unique_index(&segments, &segment_id)?;
            let id = format!("manual-{}", uuid::Uuid::new_v4());
            set_local_label(&mut segments[index], &id, checked_label(&label)?, true);
        }
        AssignSegmentProfile {
            segment_id,
            profile,
        } => {
            let index = unique_index(&segments, &segment_id)?;
            let group_id = format!("manual-{}", uuid::Uuid::new_v4());
            let segment = &mut segments[index];
            segment.speaker = None;
            segment.speaker_attribution = None;
            assign_profile(segment, &group_id, &profile);
        }
        Clear { segment_id } => {
            let index = unique_index(&segments, &segment_id)?;
            segments[index].speaker = None;
            segments[index].speaker_attribution = None;
        }
        JoinGroup {
            segment_id,
            group_id,
        } => {
            ensure_group_id(&group_id)?;
            let index = unique_index(&segments, &segment_id)?;
            if resolve_segment_group_id(&segments[index]) == group_id {
                return Ok(segments);
            }
            let source = segments
                .iter()
                .filter(|s| resolve_segment_group_id(s) == group_id)
                .find(|s| s.speaker.is_some())
                .or_else(|| {
                    segments
                        .iter()
                        .find(|s| resolve_segment_group_id(s) == group_id)
                })
                .ok_or(SpeakerCorrectionError::UnknownGroup)?;
            let mut tag = source.speaker.clone().unwrap_or_else(|| SpeakerTag {
                id: group_id.clone(),
                label: confirmed_anonymous_label(source),
                kind: "anonymous".into(),
                score: None,
            });
            tag.score = None;
            let identified = tag.kind == "identified";
            let attribution = SpeakerAttribution {
                group_id,
                anonymous_label: confirmed_anonymous_label(source),
                state: if identified {
                    "identified"
                } else {
                    "anonymous"
                }
                .into(),
                source: "manual".into(),
                confidence: if identified { "high" } else { "low" }.into(),
                candidates: vec![],
            };
            segments[index].speaker = Some(tag);
            segments[index].speaker_attribution = Some(attribution);
        }
    }
    Ok(segments)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str, name: &str) -> SpeakerProfile {
        SpeakerProfile {
            id: id.to_string(),
            name: name.to_string(),
            enabled: true,
            scope: "global".to_string(),
            project_ids: vec![],
            samples: vec![],
        }
    }

    fn tag(id: &str, label: &str, kind: &str) -> SpeakerTag {
        SpeakerTag {
            id: id.to_string(),
            label: label.to_string(),
            kind: kind.to_string(),
            score: None,
        }
    }

    fn attribution(group_id: &str, anonymous_label: &str, state: &str) -> SpeakerAttribution {
        SpeakerAttribution {
            group_id: group_id.to_string(),
            anonymous_label: anonymous_label.to_string(),
            state: state.to_string(),
            source: "auto".to_string(),
            confidence: "medium".to_string(),
            candidates: vec![SpeakerCandidate {
                profile_id: "speaker-2".to_string(),
                profile_name: "Bob".to_string(),
                score: 0.88,
                rank: 1,
            }],
        }
    }

    fn segment(
        id: &str,
        speaker: Option<SpeakerTag>,
        speaker_attribution: Option<SpeakerAttribution>,
    ) -> TranscriptSegment {
        TranscriptSegment {
            id: id.to_string(),
            text: id.to_string(),
            start: 0.0,
            end: 1.0,
            is_final: true,
            timing: None,
            tokens: None,
            timestamps: None,
            durations: None,
            translation: None,
            draft_translation: None,
            speaker,
            speaker_attribution,
        }
    }

    #[test]
    fn assigns_profile_to_matching_group_and_preserves_anonymous_origin() {
        let response = apply_speaker_profile_to_group_impl(ApplySpeakerProfileToGroupRequest {
            segments: vec![
                segment(
                    "seg-a",
                    Some(tag("anonymous-1", "Speaker 1", "anonymous")),
                    Some(attribution("anonymous-1", "Speaker 1", "anonymous")),
                ),
                segment(
                    "seg-b",
                    Some(tag("speaker-2", "Bob", "identified")),
                    Some(attribution("anonymous-2", "Speaker 2", "identified")),
                ),
            ],
            group_id: "anonymous-1".to_string(),
            target_profile_id: "speaker-2".to_string(),
            speaker_profiles: vec![profile("speaker-1", "Alice"), profile("speaker-2", "Bob")],
            enabled_speaker_profile_ids: vec!["speaker-1".to_string()],
        })
        .unwrap();

        assert_eq!(
            response.segments[0].speaker,
            Some(tag("speaker-2", "Bob", "identified"))
        );
        assert_eq!(
            response.segments[0].speaker_attribution,
            Some(SpeakerAttribution {
                group_id: "anonymous-1".to_string(),
                anonymous_label: "Speaker 1".to_string(),
                state: "identified".to_string(),
                source: "manual".to_string(),
                confidence: "high".to_string(),
                candidates: attribution("anonymous-1", "Speaker 1", "anonymous").candidates,
            })
        );
        assert_eq!(
            response.segments[1].speaker,
            Some(tag("speaker-2", "Bob", "identified"))
        );
    }

    #[test]
    fn resolves_group_from_visible_speaker_when_attribution_is_missing() {
        let response = reset_speaker_group_to_anonymous_impl(SpeakerGroupRequest {
            segments: vec![segment(
                "seg-a",
                Some(tag("anonymous-1", "Speaker 1", "anonymous")),
                None,
            )],
            group_id: "anonymous-1".to_string(),
        })
        .unwrap();

        assert_eq!(
            response.segments[0]
                .speaker_attribution
                .as_ref()
                .map(|item| item.group_id.as_str()),
            Some("anonymous-1")
        );
    }

    #[test]
    fn resets_group_to_anonymous_and_preserves_candidates() {
        let response = reset_speaker_group_to_anonymous_impl(SpeakerGroupRequest {
            segments: vec![segment(
                "seg-a",
                Some(tag("speaker-2", "Bob", "identified")),
                Some(attribution("anonymous-1", "Speaker 1", "identified")),
            )],
            group_id: "anonymous-1".to_string(),
        })
        .unwrap();

        assert_eq!(
            response.segments[0].speaker,
            Some(tag("anonymous-1", "Speaker 1", "anonymous"))
        );
        let next_attribution = response.segments[0].speaker_attribution.as_ref().unwrap();
        assert_eq!(next_attribution.state, "anonymous");
        assert_eq!(next_attribution.source, "manual");
        assert_eq!(next_attribution.confidence, "low");
        assert_eq!(next_attribution.candidates.len(), 1);
    }

    #[test]
    fn confirms_review_without_changing_visible_speaker() {
        let response = confirm_speaker_group_review_impl(SpeakerGroupRequest {
            segments: vec![segment(
                "seg-a",
                Some(tag("speaker-2", "Bob", "identified")),
                Some(attribution("anonymous-1", "Speaker 1", "suggested")),
            )],
            group_id: "anonymous-1".to_string(),
        })
        .unwrap();

        assert_eq!(
            response.segments[0].speaker,
            Some(tag("speaker-2", "Bob", "identified"))
        );
        let next_attribution = response.segments[0].speaker_attribution.as_ref().unwrap();
        assert_eq!(next_attribution.state, "identified");
        assert_eq!(next_attribution.source, "manual");
        assert_eq!(next_attribution.confidence, "high");
    }

    #[test]
    fn keeps_enabled_profile_order_from_normalized_profiles() {
        let response = apply_speaker_profile_to_group_impl(ApplySpeakerProfileToGroupRequest {
            segments: vec![],
            group_id: "anonymous-1".to_string(),
            target_profile_id: "speaker-2".to_string(),
            speaker_profiles: vec![
                profile("speaker-2", "Bob"),
                profile("speaker-1", "Alice"),
                profile("speaker-3", "Carol"),
            ],
            enabled_speaker_profile_ids: vec!["speaker-1".to_string()],
        })
        .unwrap();

        assert_eq!(
            response.enabled_speaker_profile_ids,
            Some(vec!["speaker-2".to_string(), "speaker-1".to_string()])
        );
    }

    #[test]
    fn assigning_a_profile_to_one_segment_splits_it_without_confirming_its_old_group() {
        let first = segment(
            "a",
            Some(tag("g", "Speaker 1", "anonymous")),
            Some(attribution("g", "Speaker 1", "suggested")),
        );
        let mut second = first.clone();
        second.id = "b".into();
        let original = vec![first, second.clone()];
        let noop = apply_manual_speaker_change(
            original.clone(),
            ManualSpeakerChange::JoinGroup {
                segment_id: "a".into(),
                group_id: "g".into(),
            },
        )
        .unwrap();
        assert_eq!(noop, original);
        let updated = apply_manual_speaker_change(
            original,
            ManualSpeakerChange::AssignSegmentProfile {
                segment_id: "a".into(),
                profile: profile("p", "Alice"),
            },
        )
        .unwrap();
        assert_eq!(updated[1], second);
        assert_eq!(updated[0].speaker.as_ref().unwrap().id, "p");
        let attr = updated[0].speaker_attribution.as_ref().unwrap();
        assert_ne!(attr.group_id, "g");
        assert!(attr.candidates.is_empty());
        assert_eq!(attr.source, "manual");
    }

    #[test]
    fn manual_labels_are_document_local_and_segment_moves_leave_text_intact() {
        use ManualSpeakerChange::*;
        let mut first = segment("a", None, None);
        first.translation = Some("译文".into());
        let second = segment("b", None, None);
        let result = apply_manual_speaker_change(
            vec![first.clone(), second.clone()],
            NewGroup {
                segment_id: "a".into(),
                label: "  Guest  ".into(),
            },
        )
        .unwrap();
        assert_eq!(result[1], second);
        let group_id = resolve_segment_group_id(&result[0]).to_owned();
        assert_eq!(result[0].speaker.as_ref().unwrap().label, "Guest");
        let result = apply_manual_speaker_change(
            result,
            JoinGroup {
                segment_id: "b".into(),
                group_id: group_id.clone(),
            },
        )
        .unwrap();
        let result = apply_manual_speaker_change(
            result,
            LabelGroup {
                group_id,
                label: "Visitor".into(),
            },
        )
        .unwrap();
        assert!(
            result
                .iter()
                .all(|s| s.speaker.as_ref().unwrap().label == "Visitor")
        );
        let cleared = apply_manual_speaker_change(
            result,
            Clear {
                segment_id: "a".into(),
            },
        )
        .unwrap();
        assert_eq!(cleared[0], first);
        assert!(cleared[1].speaker.is_some());
        assert_eq!(
            apply_manual_speaker_change(
                vec![first.clone(), first.clone()],
                Clear {
                    segment_id: "a".into()
                }
            ),
            Err(SpeakerCorrectionError::InvalidSegment)
        );
        assert_eq!(
            apply_manual_speaker_change(
                vec![first],
                NewGroup {
                    segment_id: "a".into(),
                    label: "  ".into()
                }
            ),
            Err(SpeakerCorrectionError::InvalidLabel)
        );
    }

    #[test]
    fn legacy_identified_segment_without_ids_uses_review_key_and_resets_without_leaking_name() {
        let s = segment("s", Some(tag("", "Alice", "identified")), None);
        let snapshot = crate::transcription::speaker_review::build_speaker_review_snapshot(
            vec![s.clone()],
            crate::transcription::speaker_review::SpeakerReviewFilter::All,
        );
        let group_id = snapshot.groups[0].group_id.clone();
        assert_eq!(group_id, "s");
        let result = reset_speaker_group_to_anonymous_impl(SpeakerGroupRequest {
            segments: vec![s],
            group_id,
        })
        .unwrap();
        assert_eq!(
            result.segments[0].speaker.as_ref().unwrap().label,
            "Speaker"
        );
    }

    #[test]
    fn rejects_empty_group_id_and_missing_profile() {
        let empty_group_error = reset_speaker_group_to_anonymous_impl(SpeakerGroupRequest {
            segments: vec![],
            group_id: "  ".to_string(),
        })
        .unwrap_err();
        assert_eq!(empty_group_error, SpeakerCorrectionError::MissingGroupId);

        let missing_profile_error =
            apply_speaker_profile_to_group_impl(ApplySpeakerProfileToGroupRequest {
                segments: vec![],
                group_id: "anonymous-1".to_string(),
                target_profile_id: "missing".to_string(),
                speaker_profiles: vec![],
                enabled_speaker_profile_ids: vec![],
            })
            .unwrap_err();
        assert_eq!(
            missing_profile_error,
            SpeakerCorrectionError::ProfileNotFound {
                profile_id: "missing".to_string(),
            }
        );
    }
}
