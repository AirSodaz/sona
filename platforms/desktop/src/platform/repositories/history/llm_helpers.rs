use tauri::{AppHandle, Manager, Runtime};

#[cfg(test)]
use super::TranscriptSnapshotMetadata;
use super::{
    HistoryItemRecord, HistoryItemStatus, SqliteHistoryStore, TranscriptSnapshotReason,
    history_store,
};
use crate::integrations::asr::TranscriptSegment;
use sona_application::history::HistoryMutationService;
use sona_core::history::HistorySummaryPayload;
#[cfg(test)]
use sona_core::history::mutation_repository::HistoryCreateTranscriptSnapshotRequest;
use sona_core::history::mutation_repository::{
    HistoryCommitTranscriptEditRequest, HistoryCommitTranscriptEditResult, HistoryMutationError,
    HistoryUpdateTranscriptRequest,
};
use sona_core::history::query_repository::HistoryQueryRepository;
use sona_core::history_store::{HistoryStore, HistoryStoreError};

pub(crate) async fn run_llm_db_task<T, F, E>(
    sqlite: &crate::platform::database::DesktopSqliteState,
    task: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(SqliteHistoryStore) -> Result<T, E> + Send + 'static,
    E: ToString + Send + 'static,
{
    crate::services::db_runner::run_sqlite_task(sqlite, move |context| {
        task(history_store(&context))
    })
    .await
}

#[allow(dead_code)]
pub(crate) async fn run_llm_db_task_with_app<R, T, F, E>(
    app: &AppHandle<R>,
    task: F,
) -> Result<T, String>
where
    R: Runtime,
    T: Send + 'static,
    F: FnOnce(SqliteHistoryStore) -> Result<T, E> + Send + 'static,
    E: ToString + Send + 'static,
{
    let sqlite = app.state::<crate::platform::database::DesktopSqliteState>();
    run_llm_db_task(sqlite.inner(), task).await
}

#[cfg(test)]
pub(crate) fn create_llm_transcript_snapshot_record(
    repository: &impl HistoryQueryRepository,
    mutation_service: &HistoryMutationService,
    history_id: &str,
    reason: TranscriptSnapshotReason,
    segments: Vec<TranscriptSegment>,
) -> Result<Option<TranscriptSnapshotMetadata>, HistoryMutationError> {
    if history_id.trim().is_empty() || history_id == "current" || segments.is_empty() {
        return Ok(None);
    }

    let Some(item) = repository
        .get_item(history_id)
        .map_err(history_query_error_to_mutation)?
    else {
        return Ok(None);
    };

    if item.status == HistoryItemStatus::Draft {
        return Ok(None);
    }

    mutation_service
        .create_transcript_snapshot(HistoryCreateTranscriptSnapshotRequest {
            history_id: history_id.to_string(),
            reason,
            segments,
            label: None,
            pinned: false,
            allow_duplicate: false,
        })
        .map(Some)
}

pub(crate) fn commit_llm_transcript_rewrite_record(
    repository: &impl HistoryQueryRepository,
    mutation_service: &HistoryMutationService,
    history_id: &str,
    reason: TranscriptSnapshotReason,
    before_segments: Vec<TranscriptSegment>,
    after_segments: Vec<TranscriptSegment>,
    snapshot_label: Option<String>,
) -> Result<Option<HistoryItemRecord>, HistoryMutationError> {
    if history_id.trim().is_empty() || history_id == "current" {
        return Ok(None);
    }

    let Some(item) = repository
        .get_item(history_id)
        .map_err(history_query_error_to_mutation)?
    else {
        return Ok(None);
    };

    if item.status == HistoryItemStatus::Draft || before_segments.is_empty() {
        return mutation_service
            .update_transcript(HistoryUpdateTranscriptRequest {
                history_id: history_id.to_string(),
                segments: after_segments,
            })
            .map(Some);
    }

    let edit_session_id = uuid::Uuid::new_v4().to_string();
    match mutation_service.commit_transcript_edit(HistoryCommitTranscriptEditRequest {
        history_id: history_id.to_string(),
        edit_session_id,
        base_segments: before_segments,
        edited_segments: after_segments.clone(),
        reason: Some(reason),
        snapshot_label: snapshot_label.clone(),
    })? {
        HistoryCommitTranscriptEditResult::Committed { item, .. } => Ok(Some(*item)),
        HistoryCommitTranscriptEditResult::Unchanged => Ok(Some(item)),
        HistoryCommitTranscriptEditResult::Conflict { current_segments } => {
            if current_segments.is_empty() {
                return mutation_service
                    .update_transcript(HistoryUpdateTranscriptRequest {
                        history_id: history_id.to_string(),
                        segments: after_segments,
                    })
                    .map(Some);
            }
            match mutation_service.commit_transcript_edit(HistoryCommitTranscriptEditRequest {
                history_id: history_id.to_string(),
                edit_session_id: uuid::Uuid::new_v4().to_string(),
                base_segments: current_segments,
                edited_segments: after_segments.clone(),
                reason: Some(reason),
                snapshot_label,
            })? {
                HistoryCommitTranscriptEditResult::Committed { item, .. } => Ok(Some(*item)),
                HistoryCommitTranscriptEditResult::Unchanged => Ok(Some(item)),
                HistoryCommitTranscriptEditResult::Conflict { .. } => mutation_service
                    .update_transcript(HistoryUpdateTranscriptRequest {
                        history_id: history_id.to_string(),
                        segments: after_segments,
                    })
                    .map(Some),
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn update_llm_transcript_segments_record(
    mutation_service: &HistoryMutationService,
    history_id: &str,
    segments: Vec<TranscriptSegment>,
) -> Result<Option<HistoryItemRecord>, HistoryMutationError> {
    if history_id.trim().is_empty() || history_id == "current" {
        return Ok(None);
    }

    mutation_service
        .update_transcript(HistoryUpdateTranscriptRequest {
            history_id: history_id.to_string(),
            segments,
        })
        .map(Some)
}

fn history_query_error_to_mutation(error: HistoryStoreError) -> HistoryMutationError {
    match error {
        HistoryStoreError::InvalidRequest(reason) => HistoryMutationError::InvalidRequest(reason),
        HistoryStoreError::Database(reason) => HistoryMutationError::Database(reason),
        HistoryStoreError::Internal(reason) => HistoryMutationError::Internal(reason),
        HistoryStoreError::Serialization(error) => HistoryMutationError::Serialization(error),
        HistoryStoreError::Clock(error) => HistoryMutationError::Clock(error),
        HistoryStoreError::FileSystem(error) => HistoryMutationError::FileSystem(error),
    }
}

pub(crate) fn save_llm_summary_payload(
    repository: &impl HistoryStore,
    history_id: &str,
    summary_payload: HistorySummaryPayload,
) -> Result<(), HistoryStoreError> {
    if history_id.trim().is_empty() || history_id == "current" {
        return Ok(());
    }

    repository.save_summary(history_id, summary_payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::history_repository::{
        HISTORY_DIR_NAME, HistoryCreateLiveDraftRequest, HistorySaveRecordingRequest,
    };
    use sona_core::history::TranscriptSummaryRecordPayload;
    use sona_core::history::mutation_repository::HistoryMutationRepository;
    use sona_core::history::query_repository::HistoryQueryRepository;
    use sona_sqlite::Database;
    use std::sync::Arc;
    use tempfile::tempdir;

    fn segment(id: &str, text: &str) -> TranscriptSegment {
        TranscriptSegment {
            id: id.to_string(),
            text: text.to_string(),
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
        }
    }

    fn make_store() -> (tempfile::TempDir, Arc<SqliteHistoryStore>) {
        let root = tempdir().unwrap();
        let db = Database::open_in_memory().unwrap();
        let store = Arc::new(SqliteHistoryStore::with_environment(
            root.path().to_path_buf(),
            Arc::new(db),
            Arc::new(sona_runtime_fs::SystemClock),
            Arc::new(sona_runtime_fs::UuidGenerator),
        ));
        store.ensure_ready().unwrap();
        (root, store)
    }

    #[test]
    fn llm_history_helpers_create_snapshot_then_update_transcript() {
        let (_root, repository) = make_store();
        let mutation_service = HistoryMutationService::new(repository.clone());

        let item = repository
            .save_recording(HistorySaveRecordingRequest {
                segments: vec![segment("seg-1", "before")],
                duration: 1.0,
                project_id: None,
                audio_bytes: Some(vec![]),
                native_audio_path: None,
                audio_extension: None,
            })
            .unwrap();

        let snapshot = create_llm_transcript_snapshot_record(
            repository.as_ref(),
            &mutation_service,
            &item.id,
            TranscriptSnapshotReason::Translate,
            vec![segment("seg-1", "before-translate")],
        )
        .unwrap()
        .unwrap();

        let mut translated = segment("seg-1", "before-translate");
        translated.translation = Some("after".to_string());
        let updated =
            update_llm_transcript_segments_record(&mutation_service, &item.id, vec![translated])
                .unwrap()
                .unwrap();

        assert_eq!(snapshot.reason, TranscriptSnapshotReason::Translate);
        assert_eq!(updated.preview_text, "before-translate...");
        let snapshots = repository.list_transcript_snapshots(&item.id).unwrap();
        assert_eq!(snapshots.len(), 2);
        let snapshot_record = repository
            .load_transcript_snapshot(&item.id, &snapshot.id)
            .unwrap()
            .unwrap();
        assert_eq!(snapshot_record.segments[0].text, "before-translate");
        let transcript = repository.load_transcript(&item.id).unwrap().unwrap();
        assert_eq!(transcript[0].translation.as_deref(), Some("after"));
    }

    #[test]
    fn commit_llm_transcript_rewrite_creates_snapshot_only_when_changed() {
        let (_root, repository) = make_store();
        let mutation_service = HistoryMutationService::new(repository.clone());

        let item = repository
            .save_recording(HistorySaveRecordingRequest {
                segments: vec![segment("seg-1", "before")],
                duration: 1.0,
                project_id: None,
                audio_bytes: Some(vec![]),
                native_audio_path: None,
                audio_extension: None,
            })
            .unwrap();

        // Initial transcription result is automatically preserved as the original snapshot.
        let initial_snapshots = repository.list_transcript_snapshots(&item.id).unwrap();
        assert_eq!(initial_snapshots.len(), 1);
        assert_eq!(
            initial_snapshots[0].reason,
            TranscriptSnapshotReason::Initial
        );

        // Identical result should not create a new snapshot.
        let unchanged = commit_llm_transcript_rewrite_record(
            repository.as_ref(),
            &mutation_service,
            &item.id,
            TranscriptSnapshotReason::Polish,
            vec![segment("seg-1", "before")],
            vec![segment("seg-1", "before")],
            Some("Clean Spoken".to_string()),
        )
        .unwrap()
        .unwrap();
        assert_eq!(unchanged.id, item.id);
        assert_eq!(
            repository
                .list_transcript_snapshots(&item.id)
                .unwrap()
                .len(),
            1
        );

        // First rewrite creates a post-action Polish milestone snapshot with the new text and label.
        let updated = commit_llm_transcript_rewrite_record(
            repository.as_ref(),
            &mutation_service,
            &item.id,
            TranscriptSnapshotReason::Polish,
            vec![segment("seg-1", "before")],
            vec![segment("seg-1", "after polished")],
            Some("Clean Spoken".to_string()),
        )
        .unwrap()
        .unwrap();
        assert_eq!(updated.preview_text, "after polished...");
        let snapshots_after_first = repository.list_transcript_snapshots(&item.id).unwrap();
        assert_eq!(snapshots_after_first.len(), 2);
        assert_eq!(
            snapshots_after_first[0].reason,
            TranscriptSnapshotReason::Polish
        );
        assert_eq!(
            snapshots_after_first[0].label.as_deref(),
            Some("Clean Spoken")
        );
        assert!(snapshots_after_first[0].matches_current);
        assert_eq!(
            snapshots_after_first[1].reason,
            TranscriptSnapshotReason::Initial
        );
        assert!(!snapshots_after_first[1].matches_current);
        let stored = repository.load_transcript(&item.id).unwrap().unwrap();
        assert_eq!(stored[0].text, "after polished");

        // Second rewrite creates another post-action Polish milestone snapshot.
        let updated_again = commit_llm_transcript_rewrite_record(
            repository.as_ref(),
            &mutation_service,
            &item.id,
            TranscriptSnapshotReason::Polish,
            vec![segment("seg-1", "after polished")],
            vec![segment("seg-1", "final polished")],
            Some("Formal Written".to_string()),
        )
        .unwrap()
        .unwrap();
        assert_eq!(updated_again.preview_text, "final polished...");
        let snapshots = repository.list_transcript_snapshots(&item.id).unwrap();
        assert_eq!(snapshots.len(), 3);
        assert_eq!(snapshots[0].reason, TranscriptSnapshotReason::Polish);
        assert_eq!(snapshots[0].label.as_deref(), Some("Formal Written"));
        assert!(snapshots[0].matches_current);
        assert_eq!(snapshots[2].reason, TranscriptSnapshotReason::Initial);
    }

    #[test]
    fn llm_history_helpers_skip_current_jobs_without_writing() {
        let root = tempdir().unwrap();
        let db = Database::open_in_memory().unwrap();
        let repository = Arc::new(SqliteHistoryStore::with_environment(
            root.path().to_path_buf(),
            Arc::new(db),
            Arc::new(sona_runtime_fs::SystemClock),
            Arc::new(sona_runtime_fs::UuidGenerator),
        ));
        let mutation_service = HistoryMutationService::new(repository.clone());

        let snapshot = create_llm_transcript_snapshot_record(
            repository.as_ref(),
            &mutation_service,
            "current",
            TranscriptSnapshotReason::Polish,
            vec![segment("seg-1", "before")],
        )
        .unwrap();
        let updated = update_llm_transcript_segments_record(
            &mutation_service,
            "current",
            vec![segment("seg-1", "after")],
        )
        .unwrap();
        save_llm_summary_payload(
            repository.as_ref(),
            "current",
            HistorySummaryPayload {
                active_template_id: "general".to_string(),
                record: None,
            },
        )
        .unwrap();

        assert!(snapshot.is_none());
        assert!(updated.is_none());
        assert!(!root.path().join(HISTORY_DIR_NAME).exists());
    }

    #[test]
    fn llm_query_errors_keep_their_mutation_error_category() {
        for (query_error, expected) in [
            (
                HistoryStoreError::InvalidRequest("invalid".to_string()),
                "invalid",
            ),
            (
                HistoryStoreError::Database("database".to_string()),
                "database",
            ),
            (
                HistoryStoreError::Internal("internal".to_string()),
                "internal",
            ),
        ] {
            let mutation_error = history_query_error_to_mutation(query_error);
            match (expected, mutation_error) {
                ("invalid", HistoryMutationError::InvalidRequest(_))
                | ("database", HistoryMutationError::Database(_))
                | ("internal", HistoryMutationError::Internal(_)) => {}
                (_, error) => panic!("unexpected mapped error: {error:?}"),
            }
        }
    }

    #[test]
    fn llm_history_snapshot_helper_skips_drafts() {
        let (_root, repository) = make_store();
        let mutation_service = HistoryMutationService::new(repository.clone());

        let draft = repository
            .create_live_draft(HistoryCreateLiveDraftRequest {
                id: None,
                audio_extension: "wav".to_string(),
                project_id: None,
                icon: None,
            })
            .unwrap();

        let snapshot = create_llm_transcript_snapshot_record(
            repository.as_ref(),
            &mutation_service,
            &draft.item.id,
            TranscriptSnapshotReason::Polish,
            vec![segment("seg-1", "before")],
        )
        .unwrap();

        assert!(snapshot.is_none());
        assert!(
            repository
                .list_transcript_snapshots(&draft.item.id)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn llm_history_summary_helper_saves_sidecar_payload() {
        let (_root, repository) = make_store();

        let item = repository
            .save_recording(HistorySaveRecordingRequest {
                segments: vec![segment("seg-1", "test")],
                duration: 1.0,
                project_id: None,
                audio_bytes: Some(vec![]),
                native_audio_path: None,
                audio_extension: None,
            })
            .unwrap();

        save_llm_summary_payload(
            repository.as_ref(),
            &item.id,
            HistorySummaryPayload {
                active_template_id: "meeting".to_string(),
                record: Some(TranscriptSummaryRecordPayload {
                    template_id: "meeting".to_string(),
                    content: "Summary".to_string(),
                    thought: None,
                    generated_at: "2026-05-04T00:00:00.000Z".to_string(),
                    source_fingerprint: "fingerprint".to_string(),
                }),
            },
        )
        .unwrap();

        assert_eq!(
            repository.load_summary(&item.id).unwrap(),
            Some(HistorySummaryPayload {
                active_template_id: "meeting".to_string(),
                record: Some(TranscriptSummaryRecordPayload {
                    template_id: "meeting".to_string(),
                    content: "Summary".to_string(),
                    thought: None,
                    generated_at: "2026-05-04T00:00:00.000Z".to_string(),
                    source_fingerprint: "fingerprint".to_string(),
                }),
            })
        );
    }
}
