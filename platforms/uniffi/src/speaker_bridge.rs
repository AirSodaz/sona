use crate::application_context::ContextSource;
use crate::mapper::{
    FfiSpeakerProfileSampleV1, FfiSpeakerProfileV1, history_transcript_segments_from_ffi,
    history_transcript_segments_to_ffi,
};
use crate::{
    FfiSpeakerChangeV1, FfiSpeakerFilterV1, FfiSpeakerProfileChoiceV1, FfiSpeakerReviewV1,
    FfiTranscriptSegment, SonaCoreBindingError, SonaCoreBindingResult,
};
use sona_core::config::AppConfigStore;
use sona_core::transcription::speaker::{
    SpeakerProcessingConfig, SpeakerProfile, SpeakerProfileSample,
};
use sona_core::transcription::speaker_correction::{
    self as correction, ApplySpeakerProfileToGroupRequest, ManualSpeakerChange, SpeakerGroupRequest,
};
use sona_core::transcription::speaker_review::build_speaker_review_snapshot;
use sona_runtime_fs::SystemClock;
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

impl From<SpeakerProfileSample> for FfiSpeakerProfileSampleV1 {
    fn from(value: SpeakerProfileSample) -> Self {
        Self {
            id: value.id,
            file_path: value.file_path,
            source_name: value.source_name,
            duration_seconds: value.duration_seconds,
        }
    }
}

impl From<FfiSpeakerProfileSampleV1> for SpeakerProfileSample {
    fn from(value: FfiSpeakerProfileSampleV1) -> Self {
        Self {
            id: value.id,
            file_path: value.file_path,
            source_name: value.source_name,
            duration_seconds: value.duration_seconds,
        }
    }
}

fn validate_path_segment(value: &str, label: &str) -> SonaCoreBindingResult<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(invalid(format!("{label} must not be empty")));
    }
    let mut components = Path::new(trimmed).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None) if !trimmed.contains('/') && !trimmed.contains('\\') => {
            Ok(trimmed.to_string())
        }
        _ => Err(invalid(format!("Invalid {label}"))),
    }
}

fn speaker_profiles_root(app_data_dir: &str) -> SonaCoreBindingResult<PathBuf> {
    let trimmed = app_data_dir.trim();
    if trimmed.is_empty() {
        return Err(invalid("app_data_dir must not be empty"));
    }
    Ok(PathBuf::from(trimmed).join("speaker-profiles"))
}

fn remove_dir_if_exists(path: &Path) {
    if path.exists()
        && let Err(error) = std::fs::remove_dir_all(path)
    {
        log::warn!(
            "[SpeakerProfiles] Failed to remove directory {}: {error}",
            path.display()
        );
    }
}

fn remove_file_if_exists(path: &Path) {
    if path.exists()
        && let Err(error) = std::fs::remove_file(path)
    {
        log::warn!(
            "[SpeakerProfiles] Failed to remove file {}: {error}",
            path.display()
        );
    }
}

fn load_full_speaker_profiles(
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
            samples: p
                .samples
                .into_iter()
                .map(|s| SpeakerProfileSample {
                    id: s.id,
                    file_path: s.file_path,
                    source_name: s.source_name,
                    duration_seconds: s.duration_seconds as f32,
                })
                .collect(),
        })
        .filter(|p| project_id.is_none() || correction::speaker_profile_in_scope(p, project_id))
        .collect())
}

pub(crate) fn load_speaker_processing_config(
    segmentation_model_path: Option<String>,
    embedding_model_path: Option<String>,
    sensitivity: Option<String>,
    app_data_dir: Option<String>,
    project_id: Option<String>,
) -> Option<SpeakerProcessingConfig> {
    let seg = segmentation_model_path
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let emb = embedding_model_path
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    if seg.is_none() && emb.is_none() {
        return None;
    }
    let speaker_profiles = app_data_dir
        .filter(|dir| !dir.trim().is_empty())
        .and_then(|dir| {
            let scope_project = project_id
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty());
            match load_full_speaker_profiles(ContextSource::from(dir), scope_project) {
                Ok(all) => {
                    let filtered: Vec<SpeakerProfile> = all
                        .into_iter()
                        .filter(|p| {
                            p.enabled && correction::speaker_profile_in_scope(p, scope_project)
                        })
                        .collect();
                    Some(filtered)
                }
                Err(error) => {
                    log::warn!(
                        "[SpeakerProfiles] Failed to load speaker profiles from SQLite: {error}"
                    );
                    None
                }
            }
        });
    Some(SpeakerProcessingConfig {
        speaker_segmentation_model_path: seg,
        speaker_embedding_model_path: emb,
        speaker_profiles,
        sensitivity: sensitivity
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty()),
    })
}

pub(crate) fn list_speaker_profiles_v1(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<Vec<FfiSpeakerProfileV1>> {
    let context = context.into().resolve().map_err(repository)?;
    let store = sona_sqlite::SqliteConfigStore::new(context.sqlite().database());
    let records = store
        .load_state()
        .map_err(repository)?
        .map(|s| s.library.speaker_profiles)
        .unwrap_or_default();
    Ok(records
        .into_iter()
        .map(|p| FfiSpeakerProfileV1 {
            id: p.id,
            name: p.name,
            enabled: p.enabled,
            scope: p.scope,
            project_ids: p.project_ids,
            samples: p
                .samples
                .into_iter()
                .map(|s| FfiSpeakerProfileSampleV1 {
                    id: s.id,
                    file_path: s.file_path,
                    source_name: s.source_name,
                    duration_seconds: s.duration_seconds as f32,
                })
                .collect(),
        })
        .collect())
}

pub(crate) fn save_speaker_profiles_v1(
    app_data_dir: String,
    profiles: Vec<FfiSpeakerProfileV1>,
) -> SonaCoreBindingResult<()> {
    let root = speaker_profiles_root(&app_data_dir)?;
    let context = ContextSource::from(app_data_dir.clone())
        .resolve()
        .map_err(repository)?;
    let store = sona_sqlite::SqliteConfigStore::new(context.sqlite().database());
    let previous_ids: HashSet<String> = store
        .load_state()
        .map_err(repository)?
        .map(|s| {
            s.library
                .speaker_profiles
                .into_iter()
                .map(|p| p.id)
                .collect()
        })
        .unwrap_or_default();

    let next_records: Vec<SpeakerProfile> = profiles
        .into_iter()
        .map(|p| {
            let id = validate_path_segment(&p.id, "profile_id")?;
            Ok(SpeakerProfile {
                id,
                name: p.name,
                enabled: p.enabled,
                scope: if p.scope.trim().is_empty() {
                    "global".to_string()
                } else {
                    p.scope.trim().to_string()
                },
                project_ids: p.project_ids,
                samples: p.samples.into_iter().map(Into::into).collect(),
            })
        })
        .collect::<SonaCoreBindingResult<Vec<_>>>()?;

    let next_ids: HashSet<String> = next_records.iter().map(|p| p.id.clone()).collect();
    let stored_records: Vec<sona_core::config::SpeakerProfileRecord> = next_records
        .iter()
        .map(|p| sona_core::config::SpeakerProfileRecord {
            id: p.id.clone(),
            name: p.name.clone(),
            enabled: p.enabled,
            scope: p.scope.clone(),
            project_ids: p.project_ids.clone(),
            samples: p
                .samples
                .iter()
                .map(|s| sona_core::config::SpeakerProfileSampleRecord {
                    id: s.id.clone(),
                    file_path: s.file_path.clone(),
                    source_name: s.source_name.clone(),
                    duration_seconds: s.duration_seconds as f64,
                })
                .collect(),
        })
        .collect();

    if let Some(mut state) = store.load_state().map_err(repository)? {
        state.library.speaker_profiles = stored_records;
        state.updated_at = sona_core::ports::time::ClockPort::now_ms(&SystemClock)
            .unwrap_or(0)
            .min(i64::MAX as u64) as i64;
        store.replace_state(state).map_err(repository)?;
    } else {
        let payload = serde_json::to_value(&next_records).map_err(invalid)?;
        let adapter = context.sqlite().app_config_adapter(Arc::new(SystemClock));
        adapter
            .save_config(&serde_json::json!({
                "sona-config": {
                    "speakerProfiles": payload
                }
            }))
            .map_err(repository)?;
    }

    for removed_id in previous_ids.difference(&next_ids) {
        if let Ok(safe_id) = validate_path_segment(removed_id, "profile_id") {
            remove_dir_if_exists(&root.join(safe_id));
        }
    }
    Ok(())
}

pub(crate) async fn import_speaker_profile_sample_v1(
    app_data_dir: String,
    profile_id: String,
    source_path: String,
    source_name: Option<String>,
) -> SonaCoreBindingResult<FfiSpeakerProfileSampleV1> {
    let trimmed_dir = app_data_dir.trim();
    if trimmed_dir.is_empty() {
        return Err(invalid("app_data_dir must not be empty"));
    }
    let safe_profile_id = validate_path_segment(&profile_id, "profile_id")?;
    if source_path.trim().is_empty() {
        return Err(invalid("source_path must not be empty"));
    }
    sona_sherpa_onnx::speaker_processing::import_speaker_profile_sample(
        Path::new(trimmed_dir),
        safe_profile_id,
        source_path,
        source_name,
    )
    .await
    .map(Into::into)
    .map_err(Into::into)
}

pub(crate) async fn enroll_speaker_profile_sample_from_audio_v1(
    app_data_dir: String,
    profile_id: String,
    source_audio_path: String,
    start_seconds: f64,
    end_seconds: f64,
    source_name: Option<String>,
) -> SonaCoreBindingResult<FfiSpeakerProfileSampleV1> {
    let trimmed_dir = app_data_dir.trim();
    if trimmed_dir.is_empty() {
        return Err(invalid("app_data_dir must not be empty"));
    }
    let safe_profile_id = validate_path_segment(&profile_id, "profile_id")?;
    if source_audio_path.trim().is_empty() {
        return Err(invalid("source_audio_path must not be empty"));
    }
    sona_sherpa_onnx::speaker_processing::enroll_speaker_profile_sample_from_audio(
        Path::new(trimmed_dir),
        safe_profile_id,
        source_audio_path,
        start_seconds,
        end_seconds,
        source_name,
    )
    .await
    .map(Into::into)
    .map_err(Into::into)
}

pub(crate) fn delete_speaker_profile_sample_file_v1(
    app_data_dir: String,
    profile_id: String,
    sample_id: String,
) -> SonaCoreBindingResult<()> {
    let root = speaker_profiles_root(&app_data_dir)?;
    let safe_profile_id = validate_path_segment(&profile_id, "profile_id")?;
    let safe_sample_id = validate_path_segment(&sample_id, "sample_id")?;
    remove_file_if_exists(
        &root
            .join(safe_profile_id)
            .join(format!("{safe_sample_id}.wav")),
    );
    Ok(())
}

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

    #[test]
    fn speaker_profiles_crud_preserves_other_settings_and_cleans_removed_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();
        let ctx = ContextSource::from(path.clone()).resolve().unwrap();
        let adapter = ctx.sqlite().app_config_adapter(Arc::new(SystemClock));
        adapter
            .set_setting(
                "speakerDiarizationSensitivity",
                &serde_json::json!("strict"),
            )
            .unwrap();

        let sample_dir = dir.path().join("speaker-profiles").join("p1");
        std::fs::create_dir_all(&sample_dir).unwrap();
        let sample_file = sample_dir.join("s1.wav");
        std::fs::write(&sample_file, b"wav").unwrap();

        save_speaker_profiles_v1(
            path.clone(),
            vec![FfiSpeakerProfileV1 {
                id: "p1".into(),
                name: "Alice".into(),
                enabled: true,
                scope: "global".into(),
                project_ids: vec![],
                samples: vec![FfiSpeakerProfileSampleV1 {
                    id: "s1".into(),
                    file_path: sample_file.to_string_lossy().into_owned(),
                    source_name: "clip.wav".into(),
                    duration_seconds: 5.5,
                }],
            }],
        )
        .unwrap();

        let loaded = list_speaker_profiles_v1(path.clone()).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].samples.len(), 1);
        assert_eq!(loaded[0].samples[0].duration_seconds, 5.5);

        let sensitivity = adapter
            .get_setting("speakerDiarizationSensitivity")
            .unwrap()
            .unwrap();
        assert_eq!(sensitivity, "strict");

        // Reject path traversal
        assert!(
            delete_speaker_profile_sample_file_v1(path.clone(), "../x".into(), "s1".into())
                .is_err()
        );
        assert!(
            save_speaker_profiles_v1(
                path.clone(),
                vec![FfiSpeakerProfileV1 {
                    id: "../evil".into(),
                    name: "Evil".into(),
                    enabled: true,
                    scope: "global".into(),
                    project_ids: vec![],
                    samples: vec![],
                }]
            )
            .is_err()
        );

        // Delete sample file safely
        delete_speaker_profile_sample_file_v1(path.clone(), "p1".into(), "s1".into()).unwrap();
        assert!(!sample_file.exists());

        // Delete profile cleans directory
        save_speaker_profiles_v1(path, vec![]).unwrap();
        assert!(!sample_dir.exists());
    }
}
