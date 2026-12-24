use crate::application_context::ContextSource;
use crate::mapper::{
    FfiSpeakerProfileSampleV1, FfiSpeakerProfileV1, history_transcript_segments_from_ffi,
    history_transcript_segments_to_ffi,
};
use crate::{
    FfiSpeakerChangeV1, FfiSpeakerFilterV1, FfiSpeakerProfileChoiceV1, FfiSpeakerReviewV1,
    FfiTranscriptSegment, SonaCoreBindingError, SonaCoreBindingResult,
};
#[cfg(test)]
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
    if value.is_empty()
        || value.len() > 128
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(invalid(format!("Invalid {label}")));
    }
    Ok(value.to_string())
}

fn validate_sample_file_path(profile_dir: &Path, file_path: &str) -> SonaCoreBindingResult<String> {
    if file_path.is_empty() {
        return Ok(String::new());
    }
    let path = Path::new(file_path);
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
        || !path.is_absolute()
        || !path.starts_with(profile_dir)
    {
        return Err(invalid("Invalid sample file_path"));
    }
    Ok(file_path.to_string())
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

fn remove_file_if_exists(path: &Path) -> SonaCoreBindingResult<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => {
            log::warn!(
                "[SpeakerProfiles] Failed to remove file {}: {error}",
                path.display()
            );
            Err(repository(format!(
                "Failed to remove speaker sample file: {error}"
            )))
        }
    }
}

fn load_full_speaker_profiles(
    context: ContextSource,
    project_id: Option<&str>,
) -> SonaCoreBindingResult<Vec<SpeakerProfile>> {
    let context = context.resolve().map_err(repository)?;
    let store = sona_sqlite::SqliteConfigStore::new(context.sqlite().database());
    let records = store.load_speaker_profiles().map_err(repository)?;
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

pub(crate) async fn list_speaker_profiles_v1(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<Vec<FfiSpeakerProfileV1>> {
    let context = context.into();
    tokio::task::spawn_blocking(move || list_speaker_profiles_v1_sync(context))
        .await
        .map_err(|error| repository(format!("Speaker profile list task failed: {error}")))?
}

fn list_speaker_profiles_v1_sync(
    context: ContextSource,
) -> SonaCoreBindingResult<Vec<FfiSpeakerProfileV1>> {
    let context = context.resolve().map_err(repository)?;
    let store = sona_sqlite::SqliteConfigStore::new(context.sqlite().database());
    let records = store.load_speaker_profiles().map_err(repository)?;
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

pub(crate) async fn save_speaker_profiles_v1(
    app_data_dir: String,
    profiles: Vec<FfiSpeakerProfileV1>,
) -> SonaCoreBindingResult<()> {
    tokio::task::spawn_blocking(move || save_speaker_profiles_v1_sync(app_data_dir, profiles))
        .await
        .map_err(|error| repository(format!("Speaker profile save task failed: {error}")))?
}

fn save_speaker_profiles_v1_sync(
    app_data_dir: String,
    profiles: Vec<FfiSpeakerProfileV1>,
) -> SonaCoreBindingResult<()> {
    let root = speaker_profiles_root(&app_data_dir)?;
    let mut seen_profile_ids = HashSet::new();
    let next_records: Vec<SpeakerProfile> = profiles
        .into_iter()
        .map(|p| {
            let id = validate_path_segment(&p.id, "profile_id")?;
            if !seen_profile_ids.insert(id.clone()) {
                return Err(invalid(format!("Duplicate profile_id: {id}")));
            }
            let profile_dir = root.join(&id);
            let mut seen_sample_ids = HashSet::new();
            let samples = p
                .samples
                .into_iter()
                .map(|s| {
                    let sample_id = validate_path_segment(&s.id, "sample_id")?;
                    if !seen_sample_ids.insert(sample_id.clone()) {
                        return Err(invalid(format!("Duplicate sample_id: {sample_id}")));
                    }
                    if !s.duration_seconds.is_finite() || s.duration_seconds < 0.0 {
                        return Err(invalid("sample duration_seconds must be finite and >= 0"));
                    }
                    let file_path = validate_sample_file_path(&profile_dir, &s.file_path)?;
                    Ok(SpeakerProfileSample {
                        id: sample_id,
                        file_path,
                        source_name: s.source_name,
                        duration_seconds: s.duration_seconds,
                    })
                })
                .collect::<SonaCoreBindingResult<Vec<_>>>()?;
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
                samples,
            })
        })
        .collect::<SonaCoreBindingResult<Vec<_>>>()?;

    let context = ContextSource::from(app_data_dir.clone())
        .resolve()
        .map_err(repository)?;
    let store = sona_sqlite::SqliteConfigStore::new(context.sqlite().database());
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

    let now_ms = sona_core::ports::time::ClockPort::now_ms(&SystemClock)
        .map_err(repository)?
        .min(i64::MAX as u64) as i64;
    let previous_ids: HashSet<String> = store
        .replace_speaker_profiles(&stored_records, now_ms)
        .map_err(repository)?
        .into_iter()
        .collect();

    let removed_candidates: Vec<String> = previous_ids
        .difference(&next_ids)
        .filter_map(|id| validate_path_segment(id, "profile_id").ok())
        .collect();
    if !removed_candidates.is_empty() {
        // Re-check persisted ids so a concurrent writer's newly created profile dir is not deleted.
        let current_ids: HashSet<String> = store
            .load_speaker_profiles()
            .map_err(repository)?
            .into_iter()
            .map(|p| p.id)
            .collect();
        for removed_id in removed_candidates {
            if !current_ids.contains(&removed_id) {
                remove_dir_if_exists(&root.join(removed_id));
            }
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
    if !start_seconds.is_finite()
        || !end_seconds.is_finite()
        || start_seconds < 0.0
        || end_seconds <= start_seconds
    {
        return Err(invalid(
            "start_seconds and end_seconds must be finite, with 0 <= start_seconds < end_seconds",
        ));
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

pub(crate) async fn delete_speaker_profile_sample_file_v1(
    app_data_dir: String,
    profile_id: String,
    sample_id: String,
) -> SonaCoreBindingResult<()> {
    tokio::task::spawn_blocking(move || {
        delete_speaker_profile_sample_file_v1_sync(app_data_dir, profile_id, sample_id)
    })
    .await
    .map_err(|error| repository(format!("Speaker sample delete task failed: {error}")))?
}

fn delete_speaker_profile_sample_file_v1_sync(
    app_data_dir: String,
    profile_id: String,
    sample_id: String,
) -> SonaCoreBindingResult<()> {
    let root = speaker_profiles_root(&app_data_dir)?;
    let safe_profile_id = validate_path_segment(&profile_id, "profile_id")?;
    let safe_sample_id = validate_path_segment(&sample_id, "sample_id")?;
    let profile_dir = root.join(&safe_profile_id);
    let recorded_path = ContextSource::from(app_data_dir)
        .resolve()
        .ok()
        .and_then(|context| {
            let store = sona_sqlite::SqliteConfigStore::new(context.sqlite().database());
            store.load_speaker_profiles().ok()
        })
        .and_then(|profiles| profiles.into_iter().find(|p| p.id == safe_profile_id))
        .and_then(|profile| profile.samples.into_iter().find(|s| s.id == safe_sample_id))
        .and_then(|sample| {
            let trimmed = sample.file_path.trim();
            if trimmed.is_empty() {
                None
            } else {
                validate_sample_file_path(&profile_dir, trimmed)
                    .ok()
                    .map(PathBuf::from)
            }
        });
    let target = recorded_path.unwrap_or_else(|| profile_dir.join(format!("{safe_sample_id}.wav")));
    remove_file_if_exists(&target)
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

// Project the existing SQLite library without sample paths for speaker choices/corrections.
fn profiles(
    context: ContextSource,
    project_id: Option<&str>,
) -> SonaCoreBindingResult<Vec<SpeakerProfile>> {
    let context = context.resolve().map_err(repository)?;
    let store = sona_sqlite::SqliteConfigStore::new(context.sqlite().database());
    let records = store.load_speaker_profiles().map_err(repository)?;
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
        let adapter = ctx
            .sqlite()
            .app_config_adapter(std::sync::Arc::new(SystemClock));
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

        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(save_speaker_profiles_v1(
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
        ))
        .unwrap();

        let loaded = rt.block_on(list_speaker_profiles_v1(path.clone())).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].samples.len(), 1);
        assert_eq!(loaded[0].samples[0].duration_seconds, 5.5);

        let sensitivity = adapter
            .get_setting("speakerDiarizationSensitivity")
            .unwrap()
            .unwrap();
        assert_eq!(sensitivity, "strict");

        // Reject path traversal and Windows dot segments
        for bad_id in ["../x", "...", "....", "a/b", "a\\b", ""] {
            assert!(
                rt.block_on(delete_speaker_profile_sample_file_v1(
                    path.clone(),
                    bad_id.into(),
                    "s1".into(),
                ))
                .is_err(),
                "expected error for delete profile id {bad_id:?}"
            );
            assert!(
                rt.block_on(save_speaker_profiles_v1(
                    path.clone(),
                    vec![FfiSpeakerProfileV1 {
                        id: bad_id.into(),
                        name: "Evil".into(),
                        enabled: true,
                        scope: "global".into(),
                        project_ids: vec![],
                        samples: vec![],
                    }]
                ))
                .is_err(),
                "expected error for save profile id {bad_id:?}"
            );
        }

        // Reject invalid sample id, out-of-root file_path, non-finite duration, duplicate ids
        assert!(
            rt.block_on(save_speaker_profiles_v1(
                path.clone(),
                vec![FfiSpeakerProfileV1 {
                    id: "p1".into(),
                    name: "Alice".into(),
                    enabled: true,
                    scope: "global".into(),
                    project_ids: vec![],
                    samples: vec![FfiSpeakerProfileSampleV1 {
                        id: "../bad".into(),
                        file_path: String::new(),
                        source_name: "clip.wav".into(),
                        duration_seconds: 5.0,
                    }],
                }]
            ))
            .is_err()
        );
        assert!(
            rt.block_on(save_speaker_profiles_v1(
                path.clone(),
                vec![FfiSpeakerProfileV1 {
                    id: "p1".into(),
                    name: "Alice".into(),
                    enabled: true,
                    scope: "global".into(),
                    project_ids: vec![],
                    samples: vec![FfiSpeakerProfileSampleV1 {
                        id: "s1".into(),
                        file_path: dir.path().join("other.wav").to_string_lossy().into_owned(),
                        source_name: "clip.wav".into(),
                        duration_seconds: 5.0,
                    }],
                }]
            ))
            .is_err()
        );
        for bad_dur in [f32::NAN, f32::INFINITY, -1.0] {
            assert!(
                rt.block_on(save_speaker_profiles_v1(
                    path.clone(),
                    vec![FfiSpeakerProfileV1 {
                        id: "p1".into(),
                        name: "Alice".into(),
                        enabled: true,
                        scope: "global".into(),
                        project_ids: vec![],
                        samples: vec![FfiSpeakerProfileSampleV1 {
                            id: "s1".into(),
                            file_path: String::new(),
                            source_name: "clip.wav".into(),
                            duration_seconds: bad_dur,
                        }],
                    }]
                ))
                .is_err()
            );
        }
        assert!(
            rt.block_on(save_speaker_profiles_v1(
                path.clone(),
                vec![
                    FfiSpeakerProfileV1 {
                        id: "dup".into(),
                        name: "A".into(),
                        enabled: true,
                        scope: "global".into(),
                        project_ids: vec![],
                        samples: vec![],
                    },
                    FfiSpeakerProfileV1 {
                        id: "dup".into(),
                        name: "B".into(),
                        enabled: true,
                        scope: "global".into(),
                        project_ids: vec![],
                        samples: vec![],
                    },
                ]
            ))
            .is_err()
        );

        // Reject invalid enroll time ranges before decoding
        for (start, end) in [
            (-10.0, -5.0),
            (0.0, f64::INFINITY),
            (f64::NAN, 1.0),
            (2.0, 2.0),
        ] {
            assert!(
                rt.block_on(enroll_speaker_profile_sample_from_audio_v1(
                    path.clone(),
                    "p1".into(),
                    "missing.wav".into(),
                    start,
                    end,
                    None,
                ))
                .is_err()
            );
        }

        // Delete sample file safely
        rt.block_on(delete_speaker_profile_sample_file_v1(
            path.clone(),
            "p1".into(),
            "s1".into(),
        ))
        .unwrap();
        assert!(!sample_file.exists());

        // Delete profile cleans directory even before app_config is seeded.
        rt.block_on(save_speaker_profiles_v1(path.clone(), vec![]))
            .unwrap();
        assert!(!sample_dir.exists());

        // Verify unrelated library/config domains are untouched by save_speaker_profiles_v1.
        let summary_template = sona_core::config::SummaryTemplateRecord {
            id: "tpl-1".into(),
            name: "Standup".into(),
            instructions: "Bullet points".into(),
        };
        adapter
            .save_config(&serde_json::json!({
                "sona-config": {
                    "speakerDiarizationSensitivity": "strict",
                    "summaryCustomTemplates": [summary_template]
                }
            }))
            .unwrap();

        rt.block_on(save_speaker_profiles_v1(
            path.clone(),
            vec![FfiSpeakerProfileV1 {
                id: "p2".into(),
                name: "Bob".into(),
                enabled: true,
                scope: "global".into(),
                project_ids: vec![],
                samples: vec![],
            }],
        ))
        .unwrap();
        let after = sona_sqlite::SqliteConfigStore::new(ctx.sqlite().database())
            .load_state()
            .unwrap()
            .unwrap();
        assert_eq!(after.library.summary_templates, vec![summary_template]);
        assert_eq!(after.library.speaker_profiles.len(), 1);
        assert_eq!(after.library.speaker_profiles[0].id, "p2");
        assert_eq!(
            adapter
                .get_setting("speakerDiarizationSensitivity")
                .unwrap()
                .unwrap(),
            "strict"
        );

        // Existing profile created_at is preserved on subsequent saves.
        let read_created_at = || -> i64 {
            ctx.sqlite()
                .database()
                .with_connection(|conn| {
                    conn.query_row(
                        "SELECT created_at FROM speaker_profiles WHERE id = 'p2'",
                        [],
                        |row| row.get(0),
                    )
                    .map_err(Into::into)
                })
                .unwrap()
        };
        ctx.sqlite()
            .database()
            .with_connection(|conn| {
                conn.execute(
                    "UPDATE speaker_profiles SET created_at = 123456 WHERE id = 'p2'",
                    [],
                )
                .map_err(Into::into)
            })
            .unwrap();
        rt.block_on(save_speaker_profiles_v1(
            path.clone(),
            vec![FfiSpeakerProfileV1 {
                id: "p2".into(),
                name: "Bob Renamed".into(),
                enabled: true,
                scope: "global".into(),
                project_ids: vec![],
                samples: vec![],
            }],
        ))
        .unwrap();
        assert_eq!(read_created_at(), 123456);
    }
}
