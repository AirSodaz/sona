use crate::application_context::ContextSource;
use crate::mapper::{history_transcript_segments_from_ffi, history_transcript_segments_to_ffi};
use crate::{
    FfiSpeakerChangeV1, FfiSpeakerFilterV1, FfiSpeakerProfileChoiceV1, FfiSpeakerReviewV1,
    FfiTranscriptSegment, SonaCoreBindingError, SonaCoreBindingResult,
};
use sona_core::config::AppConfigStore;
use sona_core::transcription::speaker::SpeakerProfile;
use sona_core::transcription::speaker_correction::{
    self as correction, ApplySpeakerProfileToGroupRequest, ManualSpeakerChange, SpeakerGroupRequest,
};
use sona_core::transcription::speaker_review::build_speaker_review_snapshot;

fn invalid(reason: impl ToString) -> SonaCoreBindingError {
    SonaCoreBindingError::InvalidInput {
        reason: reason.to_string(),
    }
}

fn repository(reason: impl ToString) -> SonaCoreBindingError {
    SonaCoreBindingError::ConfigRepository {
        reason: reason.to_string(),
    }
}

pub(crate) fn build_speaker_review_v1(
    segments: Vec<FfiTranscriptSegment>,
    filter: FfiSpeakerFilterV1,
) -> SonaCoreBindingResult<FfiSpeakerReviewV1> {
    let segments = history_transcript_segments_from_ffi(segments).map_err(invalid)?;
    Ok(build_speaker_review_snapshot(segments, filter.into()).into())
}

// Project the existing SQLite library; never send sample paths to the Android UI.
fn profiles(
    context: ContextSource,
    project_id: Option<&str>,
) -> SonaCoreBindingResult<Vec<SpeakerProfile>> {
    let context = context.resolve().map_err(repository)?;
    let store = sona_sqlite::SqliteConfigStore::new(context.sqlite().database());
    let records = store
        .load_state()
        .map_err(repository)?
        .map(|s| s.library.speaker_profiles)
        .unwrap_or_default();
    Ok(records
        .into_iter()
        .map(|p| SpeakerProfile {
            id: p.id,
            name: p.name,
            scope: p.scope,
            enabled: p.enabled,
            project_ids: p.project_ids,
            samples: vec![],
        })
        .filter(|p| correction::speaker_profile_in_scope(p, project_id))
        .collect())
}

pub(crate) fn list_speaker_choices_v1(
    context: impl Into<ContextSource>,
    project_id: Option<String>,
) -> SonaCoreBindingResult<Vec<FfiSpeakerProfileChoiceV1>> {
    Ok(profiles(context.into(), project_id.as_deref())?
        .into_iter()
        .map(|p| FfiSpeakerProfileChoiceV1 {
            id: p.id,
            name: p.name,
        })
        .collect())
}

pub(crate) fn apply_speaker_change_v1(
    context: impl Into<ContextSource>,
    project_id: Option<String>,
    segments: Vec<FfiTranscriptSegment>,
    change: FfiSpeakerChangeV1,
) -> SonaCoreBindingResult<Vec<FfiTranscriptSegment>> {
    let segments = history_transcript_segments_from_ffi(segments).map_err(invalid)?;
    use FfiSpeakerChangeV1::*;
    let changed = match change {
        Confirm { group_id } => {
            correction::confirm_speaker_group_review_impl(SpeakerGroupRequest {
                segments,
                group_id,
            })
            .map(|r| r.segments)
        }
        Reset { group_id } => {
            correction::reset_speaker_group_to_anonymous_impl(SpeakerGroupRequest {
                segments,
                group_id,
            })
            .map(|r| r.segments)
        }
        AssignProfile {
            group_id,
            profile_id,
        } => {
            let speaker_profiles = profiles(context.into(), project_id.as_deref())?;
            correction::apply_speaker_profile_to_group_impl(ApplySpeakerProfileToGroupRequest {
                segments,
                group_id,
                target_profile_id: profile_id,
                enabled_speaker_profile_ids: speaker_profiles
                    .iter()
                    .map(|p| p.id.clone())
                    .collect(),
                speaker_profiles,
            })
            .map(|r| r.segments)
        }
        AssignSegmentProfile {
            segment_id,
            profile_id,
        } => {
            let profile = profiles(context.into(), project_id.as_deref())?
                .into_iter()
                .find(|p| p.id == profile_id)
                .ok_or_else(|| {
                    invalid(
                        sona_core::transcription::SpeakerCorrectionError::ProfileNotFound {
                            profile_id,
                        },
                    )
                })?;
            correction::apply_manual_speaker_change(
                segments,
                ManualSpeakerChange::AssignSegmentProfile {
                    segment_id,
                    profile,
                },
            )
        }
        LabelGroup { group_id, label } => correction::apply_manual_speaker_change(
            segments,
            ManualSpeakerChange::LabelGroup { group_id, label },
        ),
        NewGroup { segment_id, label } => correction::apply_manual_speaker_change(
            segments,
            ManualSpeakerChange::NewGroup { segment_id, label },
        ),
        JoinGroup {
            segment_id,
            group_id,
        } => correction::apply_manual_speaker_change(
            segments,
            ManualSpeakerChange::JoinGroup {
                segment_id,
                group_id,
            },
        ),
        Clear { segment_id } => correction::apply_manual_speaker_change(
            segments,
            ManualSpeakerChange::Clear { segment_id },
        ),
    }
    .map_err(invalid)?;
    Ok(history_transcript_segments_to_ffi(changed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FfiSpeakerChangeV1::*, FfiSpeakerTag};

    #[test]
    fn choices_and_corrections_use_current_sqlite_scope_and_preserve_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();
        let ctx = ContextSource::from(path.clone()).resolve().unwrap();
        let config = serde_json::json!({"sona-config": {"speakerProfiles": [
            {"id":"a","name":"Alice","enabled":true,"scope":"project","projectIds":["p"],"samples":[]},
            {"id":"b","name":"Bob","enabled":false,"samples":[]},
            {"id":"c","name":"Cal","enabled":true,"samples":[]}
        ]}});
        ctx.sqlite()
            .app_config_adapter(std::sync::Arc::new(sona_runtime_fs::SystemClock))
            .save_config(&config)
            .unwrap();
        assert_eq!(
            crate::list_speaker_choices_v1(path.clone(), None)
                .unwrap()
                .len(),
            1
        );
        let project = Some("p".to_string());
        assert_eq!(
            crate::list_speaker_choices_v1(path.clone(), project.clone())
                .unwrap()
                .len(),
            2
        );
        let segment = FfiTranscriptSegment {
            id: "1".into(),
            text: "hello".into(),
            start: 1.,
            end: 2.,
            is_final: true,
            timing: None,
            tokens: None,
            timestamps: None,
            durations: None,
            translation: Some("你好".into()),
            draft_translation: None,
            speaker: Some(FfiSpeakerTag {
                id: "g".into(),
                label: "Speaker 1".into(),
                kind: "anonymous".into(),
                score: None,
            }),
            speaker_attribution: None,
        };
        let assign = AssignProfile {
            group_id: "g".into(),
            profile_id: "a".into(),
        };
        assert!(
            crate::apply_speaker_change_v1(
                path.clone(),
                None,
                vec![segment.clone()],
                assign.clone()
            )
            .is_err()
        );
        let result =
            crate::apply_speaker_change_v1(path.clone(), project, vec![segment], assign).unwrap();
        assert_eq!(result[0].translation.as_deref(), Some("你好"));
        let snapshot =
            crate::build_speaker_review_v1(result.clone(), FfiSpeakerFilterV1::Reviewed).unwrap();
        assert_eq!(snapshot.groups[0].label, "Alice");
        assert_eq!(snapshot.groups[0].previews[0].text, "hello");
        assert_eq!(snapshot.pending, 0);
        let reset = crate::apply_speaker_change_v1(
            path,
            None,
            result,
            Reset {
                group_id: "g".into(),
            },
        )
        .unwrap();
        assert_eq!(reset[0].speaker.as_ref().unwrap().label, "Speaker 1");
    }
}
