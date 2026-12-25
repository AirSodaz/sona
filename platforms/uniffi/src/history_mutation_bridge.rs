use crate::application_context::ContextSource;
use crate::mapper::{history_transcript_segments_from_ffi, history_transcript_segments_to_ffi};
use crate::{
    FfiHistoryCommitTranscriptEditRequestV1, FfiHistoryCommitTranscriptEditResultV1,
    FfiHistoryCompleteLiveDraftRequestV1, FfiHistoryCreateLiveDraftRequestV1,
    FfiHistoryCreateTranscriptSnapshotRequestV1, FfiHistoryDeleteItemsRequestV1,
    FfiHistoryDeleteTranscriptSnapshotRequestV1, FfiHistoryItemRecordV1,
    FfiHistorySaveImportedFileRequestV1, FfiHistorySaveRecordingRequestV1,
    FfiHistorySummaryPayloadV1, FfiHistoryTrashItemsRequestV1, FfiHistoryUpdateItemMetaRequestV1,
    FfiHistoryUpdateProjectAssignmentsRequestV1, FfiHistoryUpdateTranscriptRequestV1,
    FfiHistoryUpdateTranscriptSnapshotMetaRequestV1, FfiLiveRecordingDraftResultV1,
    FfiTranscriptEditOperationV1, FfiTranscriptSegment, FfiTranscriptSnapshotMetadataV1,
    SonaCoreBindingError, SonaCoreBindingResult,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use sona_application::history::HistoryMutationService;
use sona_application::history::HistoryQueryService;
use sona_core::history::mutation_repository::{
    HistoryCommitTranscriptEditRequest, HistoryCompleteLiveDraftRequest,
    HistoryCreateTranscriptSnapshotRequest, HistoryDeleteItemsRequest, HistoryMutationError,
    HistoryTrashItemsRequest, HistoryUpdateProjectAssignmentsRequest,
    HistoryUpdateTranscriptRequest,
};
use sona_core::history::transcript_edit::apply_transcript_edit;
use sona_core::history::transcript_payload::normalize_history_transcript_segments;
use sona_core::history::{
    HistorySaveImportedFileRequest, HistorySaveRecordingRequest, HistorySummaryPayload,
    HistoryWorkspaceDateFilter, HistoryWorkspaceFilterType, HistoryWorkspaceQueryRequest,
    HistoryWorkspaceScope, HistoryWorkspaceSortOrder, TranscriptSnapshotReason,
    TranscriptSummaryRecordPayload,
};
use sona_core::history_store::HistoryStore;
use sona_runtime_fs::{SystemClock, UuidGenerator};
use sona_sqlite::{DatabaseError, DeferredSqliteHistoryMutationRepository};
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HistorySaveRecordingMetadata {
    segments: Value,
    duration: f64,
    #[serde(default)]
    project_id: Option<String>,
    audio_extension: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HistoryCompleteLiveDraftJsonRequest {
    history_id: String,
    segments: Value,
    duration: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HistorySaveImportedFileJsonRequest {
    id: Option<String>,
    source_path: String,
    segments: Value,
    duration: f64,
    #[serde(default)]
    project_id: Option<String>,
    converted_source_path: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HistoryUpdateTranscriptJsonRequest {
    history_id: String,
    segments: Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HistoryCreateTranscriptSnapshotJsonRequest {
    history_id: String,
    reason: TranscriptSnapshotReason,
    segments: Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyHistoryReassignProjectRequest {
    current_project_id: String,
    next_project_id: Option<String>,
}

pub(crate) async fn create_history_live_draft_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request = parse_request(&request_json)?;
    run_mutation(context, move |service| service.create_live_draft(request)).await
}

pub(crate) async fn create_history_live_draft_v1(
    context: impl Into<ContextSource>,
    request: FfiHistoryCreateLiveDraftRequestV1,
) -> SonaCoreBindingResult<FfiLiveRecordingDraftResultV1> {
    run_typed_mutation(context, move |service| {
        service.create_live_draft(request.into())
    })
    .await
    .map(Into::into)
}

pub(crate) async fn complete_history_live_draft_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: HistoryCompleteLiveDraftJsonRequest = parse_request(&request_json)?;
    let request = HistoryCompleteLiveDraftRequest {
        history_id: request.history_id,
        segments: parse_legacy_segments(request.segments)?,
        duration: request.duration,
        initial_segments: None,
    };
    run_mutation(context, move |service| service.complete_live_draft(request)).await
}

pub(crate) async fn complete_history_live_draft_v1(
    context: impl Into<ContextSource>,
    request: FfiHistoryCompleteLiveDraftRequestV1,
) -> SonaCoreBindingResult<FfiHistoryItemRecordV1> {
    let request = request.try_into().map_err(history_input_error)?;
    run_typed_mutation(context, move |service| service.complete_live_draft(request))
        .await
        .map(Into::into)
}

pub(crate) async fn save_history_recording_json(
    context: impl Into<ContextSource>,
    request_json: String,
    audio_bytes: Option<Vec<u8>>,
    native_audio_path: Option<String>,
) -> SonaCoreBindingResult<String> {
    let metadata: HistorySaveRecordingMetadata = parse_request(&request_json)?;
    let request = HistorySaveRecordingRequest {
        segments: parse_legacy_segments(metadata.segments)?,
        duration: metadata.duration,
        project_id: metadata.project_id,
        audio_bytes,
        native_audio_path,
        audio_extension: metadata.audio_extension,
    };
    run_mutation(context, move |service| service.save_recording(request)).await
}

pub(crate) async fn save_history_recording_v1(
    context: impl Into<ContextSource>,
    request: FfiHistorySaveRecordingRequestV1,
) -> SonaCoreBindingResult<FfiHistoryItemRecordV1> {
    let request = request.try_into().map_err(history_input_error)?;
    run_typed_mutation(context, move |service| service.save_recording(request))
        .await
        .map(Into::into)
}

pub(crate) async fn save_history_imported_file_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: HistorySaveImportedFileJsonRequest = parse_request(&request_json)?;
    let request = HistorySaveImportedFileRequest {
        audio: None,
        draft: false,
        id: request.id,
        source_path: request.source_path,
        segments: parse_legacy_segments(request.segments)?,
        duration: request.duration,
        project_id: request.project_id,
        converted_source_path: request.converted_source_path,
        initial_segments: None,
    };
    run_mutation(context, move |service| service.save_imported_file(request)).await
}

pub(crate) async fn save_history_imported_file_v1(
    context: impl Into<ContextSource>,
    request: FfiHistorySaveImportedFileRequestV1,
) -> SonaCoreBindingResult<FfiHistoryItemRecordV1> {
    let request = request.try_into().map_err(history_input_error)?;
    run_typed_mutation(context, move |service| service.save_imported_file(request))
        .await
        .map(Into::into)
}

pub(crate) async fn delete_history_items_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: HistoryDeleteItemsRequest = parse_request(&request_json)?;
    let deleted_at = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(history_mutation_error)?
            .as_millis(),
    )
    .map_err(history_mutation_error)?;
    run_mutation(context, move |service| {
        service.trash_items(HistoryTrashItemsRequest {
            ids: request.ids,
            deleted_at,
        })
    })
    .await
}

pub(crate) async fn trash_history_items_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: HistoryTrashItemsRequest = parse_request(&request_json)?;
    run_mutation(context, move |service| service.trash_items(request)).await
}

pub(crate) async fn trash_history_items_v1(
    context: impl Into<ContextSource>,
    request: FfiHistoryTrashItemsRequestV1,
) -> SonaCoreBindingResult<()> {
    run_typed_mutation(context, move |service| service.trash_items(request.into())).await
}

pub(crate) async fn restore_history_items_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: HistoryDeleteItemsRequest = parse_request(&request_json)?;
    run_mutation(context, move |service| service.restore_items(request)).await
}

pub(crate) async fn restore_history_items_v1(
    context: impl Into<ContextSource>,
    request: FfiHistoryDeleteItemsRequestV1,
) -> SonaCoreBindingResult<()> {
    run_typed_mutation(context, move |service| {
        service.restore_items(request.into())
    })
    .await
}

pub(crate) async fn purge_history_items_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: HistoryDeleteItemsRequest = parse_request(&request_json)?;
    run_mutation(context, move |service| service.purge_items(request)).await
}

pub(crate) async fn purge_history_items_v1(
    context: impl Into<ContextSource>,
    request: FfiHistoryDeleteItemsRequestV1,
) -> SonaCoreBindingResult<()> {
    run_typed_mutation(context, move |service| service.purge_items(request.into())).await
}

pub(crate) async fn update_history_transcript_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: HistoryUpdateTranscriptJsonRequest = parse_request(&request_json)?;
    let request = HistoryUpdateTranscriptRequest {
        history_id: request.history_id,
        segments: parse_legacy_segments(request.segments)?,
    };
    run_mutation(context, move |service| service.update_transcript(request)).await
}

pub(crate) async fn update_history_transcript_v1(
    context: impl Into<ContextSource>,
    request: FfiHistoryUpdateTranscriptRequestV1,
) -> SonaCoreBindingResult<FfiHistoryItemRecordV1> {
    let request = request.try_into().map_err(history_input_error)?;
    run_typed_mutation(context, move |service| service.update_transcript(request))
        .await
        .map(Into::into)
}

pub(crate) async fn history_audio_cleanup_v1(
    context: impl Into<ContextSource>,
    retention_days: u64,
    exclude_history_ids: Vec<String>,
    apply: bool,
) -> SonaCoreBindingResult<crate::FfiHistoryAudioCleanupReportV1> {
    let request = sona_core::history::HistoryAudioCleanupRequest {
        retention_days: Some(retention_days),
        exclude_history_id: None,
        exclude_history_ids: Some(exclude_history_ids),
    };
    let context = context.into();
    tokio::task::spawn_blocking(move || {
        let resolved = context.resolve().map_err(history_mutation_error)?;
        let store = resolved.history_store();
        let report = if apply {
            store.cleanup_audio(request)
        } else {
            store.preview_audio_cleanup(request)
        }
        .map_err(history_mutation_error)?;
        Ok(crate::FfiHistoryAudioCleanupReportV1 {
            eligible_count: report.eligible_count,
            removed_count: report.removed_count,
            removed_bytes: report.removed_bytes,
            missing_marked_count: report.missing_marked_count,
            failed_count: report.failed_count,
            skipped_active_count: report.skipped_active_count,
        })
    })
    .await
    .map_err(history_mutation_error)?
}

fn summary_payload(payload: FfiHistorySummaryPayloadV1) -> HistorySummaryPayload {
    HistorySummaryPayload {
        active_template_id: payload.active_template_id,
        record: payload.record.map(|record| TranscriptSummaryRecordPayload {
            template_id: record.template_id,
            content: record.content,
            thought: None,
            generated_at: record.generated_at,
            source_fingerprint: record.source_fingerprint,
        }),
    }
}

pub(crate) async fn save_history_summary_v1(
    context: impl Into<ContextSource>,
    history_id: String,
    payload: FfiHistorySummaryPayloadV1,
) -> SonaCoreBindingResult<()> {
    let payload = summary_payload(payload);
    let context = context.into();
    tokio::task::spawn_blocking(move || {
        let resolved = context.resolve().map_err(history_mutation_error)?;
        resolved
            .history_store()
            .save_summary(&history_id, payload)
            .map_err(history_mutation_error)
    })
    .await
    .map_err(history_mutation_error)?
}

pub(crate) async fn save_missing_history_summary_v1(
    context: impl Into<ContextSource>,
    history_id: String,
    payload: FfiHistorySummaryPayloadV1,
) -> SonaCoreBindingResult<bool> {
    let payload = summary_payload(payload);
    let context = context.into();
    tokio::task::spawn_blocking(move || {
        let resolved = context.resolve().map_err(history_mutation_error)?;
        resolved
            .history_store()
            .save_missing_summary(&history_id, payload)
            .map_err(history_mutation_error)
    })
    .await
    .map_err(history_mutation_error)?
}

pub(crate) async fn delete_history_summary_v1(
    context: impl Into<ContextSource>,
    history_id: String,
) -> SonaCoreBindingResult<()> {
    let context = context.into();
    tokio::task::spawn_blocking(move || {
        let resolved = context.resolve().map_err(history_mutation_error)?;
        resolved
            .history_store()
            .delete_summary(&history_id)
            .map_err(history_mutation_error)
    })
    .await
    .map_err(history_mutation_error)?
}

pub(crate) async fn create_history_transcript_snapshot_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: HistoryCreateTranscriptSnapshotJsonRequest = parse_request(&request_json)?;
    let request = HistoryCreateTranscriptSnapshotRequest {
        history_id: request.history_id,
        reason: request.reason,
        segments: parse_legacy_segments(request.segments)?,
        label: None,
        pinned: false,
        allow_duplicate: false,
    };
    run_mutation(context, move |service| {
        service.create_transcript_snapshot(request)
    })
    .await
}

pub(crate) async fn create_history_transcript_snapshot_v1(
    context: impl Into<ContextSource>,
    request: FfiHistoryCreateTranscriptSnapshotRequestV1,
) -> SonaCoreBindingResult<FfiTranscriptSnapshotMetadataV1> {
    let request = request.try_into().map_err(history_input_error)?;
    run_typed_mutation(context, move |service| {
        service.create_transcript_snapshot(request)
    })
    .await
    .map(Into::into)
}

pub(crate) async fn update_history_transcript_snapshot_meta_v1(
    context: impl Into<ContextSource>,
    request: FfiHistoryUpdateTranscriptSnapshotMetaRequestV1,
) -> SonaCoreBindingResult<FfiTranscriptSnapshotMetadataV1> {
    run_typed_mutation(context, move |service| {
        service.update_transcript_snapshot_meta(request.into())
    })
    .await
    .map(Into::into)
}

pub(crate) async fn delete_history_transcript_snapshot_v1(
    context: impl Into<ContextSource>,
    request: FfiHistoryDeleteTranscriptSnapshotRequestV1,
) -> SonaCoreBindingResult<()> {
    run_typed_mutation(context, move |service| {
        service.delete_transcript_snapshot(request.into())
    })
    .await
}

fn transcript_diff(
    snapshot: Vec<FfiTranscriptSegment>,
    current: Vec<FfiTranscriptSegment>,
) -> SonaCoreBindingResult<Vec<sona_core::history::TranscriptDiffRow>> {
    use sona_core::history::transcript_diff::build_transcript_diff;
    Ok(build_transcript_diff(
        history_transcript_segments_from_ffi(snapshot).map_err(history_input_error)?,
        history_transcript_segments_from_ffi(current).map_err(history_input_error)?,
    )
    .rows)
}

pub(crate) fn build_transcript_diff_v1(
    snapshot: Vec<FfiTranscriptSegment>,
    current: Vec<FfiTranscriptSegment>,
) -> SonaCoreBindingResult<Vec<crate::FfiTranscriptDiffRowV1>> {
    Ok(transcript_diff(snapshot, current)?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub(crate) fn restore_transcript_diff_rows_v1(
    snapshot: Vec<FfiTranscriptSegment>,
    current: Vec<FfiTranscriptSegment>,
    selected_row_ids: Vec<String>,
) -> SonaCoreBindingResult<Vec<FfiTranscriptSegment>> {
    use sona_core::history::transcript_diff::restore_transcript_diff_rows;
    let rows = transcript_diff(snapshot, current)?;
    Ok(history_transcript_segments_to_ffi(
        restore_transcript_diff_rows(rows, selected_row_ids),
    ))
}

// Unlike successive autosaves in a manual editing session, each completed operation
// needs its own undo point. SQLite checks the baseline and writes both records atomically.
pub(crate) async fn commit_history_transcript_change_v1(
    context: impl Into<ContextSource>,
    history_id: String,
    reason: crate::FfiTranscriptSnapshotReasonV1,
    base_segments: Vec<FfiTranscriptSegment>,
    edited_segments: Vec<FfiTranscriptSegment>,
    snapshot_label: Option<String>,
) -> SonaCoreBindingResult<FfiHistoryCommitTranscriptEditResultV1> {
    use sona_core::history::HistoryIdGenerator;
    let request = HistoryCommitTranscriptEditRequest {
        history_id,
        edit_session_id: UuidGenerator.generate_id(),
        reason: Some(reason.into()),
        base_segments: history_transcript_segments_from_ffi(base_segments)
            .map_err(history_input_error)?,
        edited_segments: history_transcript_segments_from_ffi(edited_segments)
            .map_err(history_input_error)?,
        snapshot_label,
    };
    run_typed_mutation(context, move |service| {
        service.commit_transcript_edit(request)
    })
    .await
    .map(Into::into)
}

pub(crate) fn apply_transcript_edit_v1(
    segments: Vec<FfiTranscriptSegment>,
    operation: FfiTranscriptEditOperationV1,
) -> SonaCoreBindingResult<Vec<FfiTranscriptSegment>> {
    let segments = history_transcript_segments_from_ffi(segments).map_err(history_input_error)?;
    apply_transcript_edit(segments, operation.into())
        .map(history_transcript_segments_to_ffi)
        .map_err(history_typed_mutation_error)
}

pub(crate) async fn commit_history_transcript_edit_v1(
    context: impl Into<ContextSource>,
    request: FfiHistoryCommitTranscriptEditRequestV1,
) -> SonaCoreBindingResult<FfiHistoryCommitTranscriptEditResultV1> {
    let request: HistoryCommitTranscriptEditRequest =
        request.try_into().map_err(history_input_error)?;
    run_typed_mutation(context, move |service| {
        service.commit_transcript_edit(request)
    })
    .await
    .map(Into::into)
}

pub(crate) async fn update_history_item_meta_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request = parse_request(&request_json)?;
    run_mutation(context, move |service| service.update_item_meta(request)).await
}

pub(crate) async fn update_history_item_meta_v1(
    context: impl Into<ContextSource>,
    request: FfiHistoryUpdateItemMetaRequestV1,
) -> SonaCoreBindingResult<()> {
    run_typed_mutation(context, move |service| {
        service.update_item_meta(request.into())
    })
    .await
}

pub(crate) async fn update_history_project_assignments_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: HistoryUpdateProjectAssignmentsRequest = parse_request(&request_json)?;
    run_mutation(context, move |service| {
        service.update_project_assignments(request)
    })
    .await
}

pub(crate) async fn update_history_project_assignments_v1(
    context: impl Into<ContextSource>,
    request: FfiHistoryUpdateProjectAssignmentsRequestV1,
) -> SonaCoreBindingResult<()> {
    run_typed_mutation(context, move |service| {
        service.update_project_assignments(request.into())
    })
    .await
}

pub(crate) async fn reassign_history_project_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: LegacyHistoryReassignProjectRequest = parse_request(&request_json)?;
    reassign_history_project(context, request).await
}

async fn reassign_history_project(
    context: impl Into<ContextSource>,
    request: LegacyHistoryReassignProjectRequest,
) -> SonaCoreBindingResult<String> {
    let context = context.into();
    tokio::task::spawn_blocking(move || {
        let app_data_dir = context.app_data_dir().map_err(history_mutation_error)?;
        ensure_existing_directory(&app_data_dir)?;
        let context = context.resolve().map_err(history_mutation_error)?;
        let query = HistoryQueryService::new(Arc::new(context.history_store()));
        let mut ids = Vec::new();
        for scope in [HistoryWorkspaceScope::All, HistoryWorkspaceScope::Trash] {
            let mut offset = 0;
            loop {
                let page = query
                    .query_workspace(HistoryWorkspaceQueryRequest {
                        scope: scope.clone(),
                        query: String::new(),
                        filter_type: HistoryWorkspaceFilterType::All,
                        date_filter: HistoryWorkspaceDateFilter::All,
                        sort_order: HistoryWorkspaceSortOrder::Newest,
                        limit: 200,
                        offset,
                    })
                    .map_err(history_mutation_error)?;
                ids.extend(
                    page.filtered_items
                        .iter()
                        .filter(|item| {
                            item.project_id.as_deref() == Some(&request.current_project_id)
                        })
                        .map(|item| item.id.clone()),
                );
                if !page.has_more {
                    break;
                }
                offset += page.filtered_items.len();
            }
        }
        let mutation = HistoryMutationService::new(Arc::new(context.history_store()));
        mutation
            .update_project_assignments(HistoryUpdateProjectAssignmentsRequest {
                ids,
                project_id: request.next_project_id,
            })
            .map_err(history_mutation_error)?;
        canonical_json(())
    })
    .await
    .map_err(history_mutation_error)?
}

fn parse_request<T: DeserializeOwned>(request_json: &str) -> SonaCoreBindingResult<T> {
    serde_json::from_str(request_json)
        .map_err(HistoryMutationError::Serialization)
        .map_err(history_mutation_error)
}

fn parse_legacy_segments(
    segments: Value,
) -> SonaCoreBindingResult<Vec<sona_core::transcription::transcript::TranscriptSegment>> {
    normalize_history_transcript_segments(segments)
        .map(|normalized| normalized.segments)
        .map_err(|error| HistoryMutationError::InvalidRequest(error.to_string()))
        .map_err(history_mutation_error)
}

async fn run_mutation<T, F>(
    context: impl Into<ContextSource>,
    operation: F,
) -> SonaCoreBindingResult<String>
where
    T: serde::Serialize + Send + 'static,
    F: FnOnce(HistoryMutationService) -> Result<T, HistoryMutationError> + Send + 'static,
{
    run_mutation_operation(context, operation, false)
        .await
        .and_then(canonical_json)
}

async fn run_typed_mutation<T, F>(
    context: impl Into<ContextSource>,
    operation: F,
) -> SonaCoreBindingResult<T>
where
    T: Send + 'static,
    F: FnOnce(HistoryMutationService) -> Result<T, HistoryMutationError> + Send + 'static,
{
    run_mutation_operation(context, operation, true).await
}

async fn run_mutation_operation<T, F>(
    context: impl Into<ContextSource>,
    operation: F,
    typed_input_errors: bool,
) -> SonaCoreBindingResult<T>
where
    T: Send + 'static,
    F: FnOnce(HistoryMutationService) -> Result<T, HistoryMutationError> + Send + 'static,
{
    let context = context.into();
    tokio::task::spawn_blocking(move || {
        let app_data_dir = context.app_data_dir().map_err(history_mutation_error)?;
        // The deferred repository opens lazily, so the source is captured and
        // resolved only when a database is actually needed.
        let database_source = context.clone();
        let repository = Arc::new(
            DeferredSqliteHistoryMutationRepository::with_database_provider(
                app_data_dir,
                Arc::new(SystemClock),
                Arc::new(UuidGenerator),
                move |path| {
                    if !path.is_dir() {
                        return Err(DatabaseError::ConnectionError(format!(
                            "History app data directory does not exist: {}",
                            path.display()
                        )));
                    }
                    database_source
                        .clone()
                        .resolve()
                        .map(|context| context.sqlite().database())
                },
            ),
        );
        operation(HistoryMutationService::new(repository)).map_err(|error| {
            if typed_input_errors {
                history_typed_mutation_error(error)
            } else {
                history_mutation_error(error)
            }
        })
    })
    .await
    .map_err(history_mutation_error)?
}

fn history_typed_mutation_error(error: HistoryMutationError) -> SonaCoreBindingError {
    match error {
        HistoryMutationError::InvalidRequest(reason) => history_input_error(reason),
        error => history_mutation_error(error),
    }
}

fn history_input_error(reason: impl ToString) -> SonaCoreBindingError {
    SonaCoreBindingError::InvalidInput {
        reason: reason.to_string(),
    }
}

fn ensure_existing_directory(path: &Path) -> SonaCoreBindingResult<()> {
    if path.is_dir() {
        Ok(())
    } else {
        Err(history_mutation_error(format!(
            "History app data directory does not exist: {}",
            path.display()
        )))
    }
}

fn canonical_json(value: impl serde::Serialize) -> SonaCoreBindingResult<String> {
    let canonical = serde_json::to_value(value)
        .map_err(HistoryMutationError::Serialization)
        .map_err(history_mutation_error)?;
    serde_json::to_string(&canonical)
        .map_err(HistoryMutationError::Serialization)
        .map_err(history_mutation_error)
}

fn history_mutation_error(reason: impl ToString) -> SonaCoreBindingError {
    SonaCoreBindingError::HistoryMutation {
        reason: reason.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        complete_history_live_draft_json, create_history_live_draft_json,
        create_history_transcript_snapshot_json, delete_history_items_json,
        reassign_history_project_json, save_history_imported_file_json,
        save_history_recording_json, update_history_item_meta_json,
        update_history_project_assignments_json, update_history_transcript_json,
    };
    use crate::SonaCoreBindingError;
    use crate::history_query_bridge::load_history_transcript_json;
    use serde_json::{Value, json};

    fn app_data_dir(dir: &tempfile::TempDir) -> String {
        dir.path().to_string_lossy().into_owned()
    }

    fn canonical(output: String) -> Value {
        let value: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(serde_json::to_string(&value).unwrap(), output);
        value
    }

    #[tokio::test]
    async fn malformed_json_is_rejected_before_app_data_or_database_access() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("missing");

        let error =
            create_history_live_draft_json(missing.to_string_lossy().into_owned(), "{".to_string())
                .await
                .unwrap_err();

        assert!(matches!(
            error,
            SonaCoreBindingError::HistoryMutation { .. }
        ));
        assert!(error.to_string().starts_with("Serialization error:"));
        assert!(!missing.exists());
        assert!(!root.path().join("sona.db").exists());
    }

    #[tokio::test]
    async fn core_validation_runs_before_the_lazy_repository_opens_sqlite() {
        let dir = tempfile::tempdir().unwrap();

        let error = create_history_live_draft_json(
            app_data_dir(&dir),
            json!({"id": null, "audioExtension": "../wav", "projectId": null, "icon": null})
                .to_string(),
        )
        .await
        .unwrap_err();

        assert!(matches!(
            error,
            SonaCoreBindingError::HistoryMutation { .. }
        ));
        assert_eq!(
            error.to_string(),
            "Invalid history mutation: audio extension must contain only 1-16 ASCII letters or digits"
        );
        assert!(!dir.path().join("sona.db").exists());
    }

    #[tokio::test]
    async fn missing_native_recording_source_is_invalid_before_sqlite_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing-recording.wav");

        let error = save_history_recording_json(
            app_data_dir(&dir),
            json!({
                "segments": [],
                "duration": 1.0,
                "projectId": null,
                "audioExtension": "wav"
            })
            .to_string(),
            None,
            Some(missing.to_string_lossy().into_owned()),
        )
        .await
        .unwrap_err();

        assert!(matches!(
            error,
            SonaCoreBindingError::HistoryMutation { .. }
        ));
        assert!(
            error
                .to_string()
                .starts_with("Invalid history mutation: native recording source file")
        );
        assert!(!dir.path().join("sona.db").exists());
    }

    #[tokio::test]
    async fn missing_import_copy_source_is_invalid_before_sqlite_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing-import.wav");

        let error = save_history_imported_file_json(
            app_data_dir(&dir),
            json!({
                "id": null,
                "sourcePath": missing.to_string_lossy(),
                "segments": [],
                "duration": 1.0,
                "projectId": null,
                "convertedSourcePath": null
            })
            .to_string(),
        )
        .await
        .unwrap_err();

        assert!(matches!(
            error,
            SonaCoreBindingError::HistoryMutation { .. }
        ));
        assert!(
            error
                .to_string()
                .starts_with("Invalid history mutation: import source file")
        );
        assert!(!dir.path().join("sona.db").exists());
    }

    #[tokio::test]
    async fn selective_restore_preserves_other_edits_and_snapshots_only_successful_changes() {
        use crate::history_query_bridge::{
            list_history_transcript_snapshots_v1, load_history_transcript_snapshot_v1,
            load_history_transcript_v1,
        };
        use crate::{
            FfiHistoryCommitTranscriptEditResultV1 as Commit, FfiTranscriptDiffStatusV1 as Status,
            FfiTranscriptSnapshotReasonV1 as Reason,
        };
        let dir = tempfile::tempdir().unwrap();
        let app = app_data_dir(&dir);
        let id = "versions".to_string();
        create_history_live_draft_json(
            app.clone(),
            json!({"id": id, "audioExtension": "wav"}).to_string(),
        )
        .await
        .unwrap();
        complete_history_live_draft_json(
            app.clone(),
            json!({"historyId": id,"duration": 2.0,"segments": [
                {"id":"a","text":"one","start":0.0,"end":1.0,"isFinal":true},
                {"id":"b","text":"two","start":1.0,"end":2.0,"isFinal":true}
            ]})
            .to_string(),
        )
        .await
        .unwrap();
        let original = load_history_transcript_v1(app.clone(), id.clone())
            .await
            .unwrap()
            .unwrap();
        let mut translated = original.clone();
        translated[0].translation = Some("一".into());
        translated[1].translation = Some("二".into());
        let commit = |reason, base, next, label| {
            super::commit_history_transcript_change_v1(
                app.clone(),
                id.clone(),
                reason,
                base,
                next,
                label,
            )
        };
        let Commit::Committed {
            snapshot: Some(translate_snapshot),
            ..
        } = commit(
            Reason::Translate,
            original.clone(),
            translated.clone(),
            Some("Chinese".to_string()),
        )
        .await
        .unwrap()
        else {
            panic!("translate commit failed")
        };
        assert_eq!(translate_snapshot.reason, Reason::Translate);
        assert_eq!(translate_snapshot.label.as_deref(), Some("Chinese"));
        assert!(translate_snapshot.matches_current);
        let saved_translation =
            load_history_transcript_snapshot_v1(app.clone(), id.clone(), translate_snapshot.id)
                .await
                .unwrap()
                .unwrap();
        assert_eq!(saved_translation.segments, translated);

        let rows = super::build_transcript_diff_v1(original.clone(), translated.clone()).unwrap();
        assert_eq!(rows[0].status, Status::Modified);
        assert_eq!(
            (rows[0].snapshot_index, rows[0].current_index),
            (Some(0), Some(0))
        );
        let restored = super::restore_transcript_diff_rows_v1(
            original.clone(),
            translated.clone(),
            vec![rows[0].id.clone()],
        )
        .unwrap();
        assert_eq!(restored, vec![original[0].clone(), translated[1].clone()]);
        assert!(matches!(
            commit(Reason::Restore, translated.clone(), restored.clone(), None)
                .await
                .unwrap(),
            Commit::Committed { snapshot: None, .. }
        ));
        assert!(matches!(
            commit(Reason::Restore, translated, original, None)
                .await
                .unwrap(),
            Commit::Conflict { .. }
        ));
        assert!(matches!(
            commit(Reason::Restore, restored.clone(), restored.clone(), None)
                .await
                .unwrap(),
            Commit::Unchanged
        ));
        assert_eq!(
            load_history_transcript_v1(app.clone(), id.clone())
                .await
                .unwrap()
                .unwrap(),
            restored
        );
        assert_eq!(
            list_history_transcript_snapshots_v1(app, id)
                .await
                .unwrap()
                .len(),
            2
        );
    }

    #[tokio::test]
    async fn legacy_json_segments_are_normalized_at_the_uniffi_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let app_data = app_data_dir(&dir);

        create_history_live_draft_json(
            app_data.clone(),
            json!({
                "id": "legacy-live",
                "audioExtension": "wav",
                "projectId": null,
                "icon": null
            })
            .to_string(),
        )
        .await
        .unwrap();
        complete_history_live_draft_json(
            app_data.clone(),
            json!({
                "historyId": "legacy-live",
                "segments": [{"text": "legacy transcript"}],
                "duration": 1.0
            })
            .to_string(),
        )
        .await
        .unwrap();

        let transcript = canonical(
            load_history_transcript_json(app_data, "legacy-live".to_string())
                .await
                .unwrap(),
        );
        assert_eq!(transcript[0]["id"], "segment-0");
        assert_eq!(transcript[0]["isFinal"], true);
        assert_eq!(transcript[0]["timing"]["source"], "derived");
    }

    #[tokio::test]
    async fn all_history_mutations_return_canonical_json_and_unit_as_null() {
        let dir = tempfile::tempdir().unwrap();
        let app_data = app_data_dir(&dir);
        let segments = json!([{"id":"s1","text":"hello","start":0.0,"end":1.0,"isFinal":true}]);

        let draft = canonical(
            create_history_live_draft_json(
                app_data.clone(),
                json!({"id":"live-1","audioExtension":"wav","projectId":null,"icon":null})
                    .to_string(),
            )
            .await
            .unwrap(),
        );
        assert_eq!(draft["item"]["id"], "live-1");

        let completed = canonical(
            complete_history_live_draft_json(
                app_data.clone(),
                json!({"historyId":"live-1","segments":segments,"duration":1.0}).to_string(),
            )
            .await
            .unwrap(),
        );
        assert_eq!(completed["id"], "live-1");

        let recording = canonical(
            save_history_recording_json(
                app_data.clone(),
                json!({"segments":segments,"duration":1.0,"projectId":null,"audioExtension":"wav"})
                    .to_string(),
                Some(vec![1, 2, 3]),
                None,
            )
            .await
            .unwrap(),
        );
        let recording_id = recording["id"].as_str().unwrap().to_string();

        let source = dir.path().join("import.wav");
        std::fs::write(&source, [4_u8, 5, 6]).unwrap();
        let imported = canonical(
            save_history_imported_file_json(
                app_data.clone(),
                json!({
                    "id":"import-1",
                    "sourcePath":source.to_string_lossy(),
                    "segments":segments,
                    "duration":1.0,
                    "projectId":null,
                    "convertedSourcePath":null
                })
                .to_string(),
            )
            .await
            .unwrap(),
        );
        assert_eq!(imported["id"], "import-1");

        let transcript = canonical(
            update_history_transcript_json(
                app_data.clone(),
                json!({"historyId":recording_id,"segments":segments}).to_string(),
            )
            .await
            .unwrap(),
        );
        assert_eq!(transcript["id"], recording_id);

        let snapshot = canonical(
            create_history_transcript_snapshot_json(
                app_data.clone(),
                json!({"historyId":recording_id,"reason":"polish","segments":segments}).to_string(),
            )
            .await
            .unwrap(),
        );
        assert_eq!(snapshot["historyId"], recording_id);

        let units = [
            update_history_item_meta_json(
                app_data.clone(),
                json!({"historyId":recording_id,"updates":{"title":"Mobile title"}}).to_string(),
            )
            .await
            .unwrap(),
            update_history_project_assignments_json(
                app_data.clone(),
                json!({"ids":[recording_id],"projectId":null}).to_string(),
            )
            .await
            .unwrap(),
            reassign_history_project_json(
                app_data.clone(),
                json!({"currentProjectId":"unused","nextProjectId":null}).to_string(),
            )
            .await
            .unwrap(),
            delete_history_items_json(app_data, json!({"ids":["import-1"]}).to_string())
                .await
                .unwrap(),
        ];
        assert!(units.into_iter().all(|output| output == "null"));
    }
}
