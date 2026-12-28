use tauri::{AppHandle, Runtime, State};

use crate::integrations::asr::TranscriptSegment;
use crate::platform::history_repository::{
    BackupManifest, ExportBackupArchiveRequest, HistoryAudioCleanupReport,
    HistoryAudioCleanupRequest, HistoryCreateLiveDraftRequest, HistoryItemRecord,
    HistoryListOptions, HistorySaveImportedFileRequest, HistorySaveRecordingRequest,
    HistoryWorkspaceDateFilter, HistoryWorkspaceFilterType, HistoryWorkspaceQueryRequest,
    HistoryWorkspaceQueryResult, HistoryWorkspaceScope, HistoryWorkspaceSortOrder,
    LiveRecordingDraftResult, PreparedBackupImport, TranscriptDiffResult, TranscriptDiffRow,
    TranscriptSnapshotMetadata, TranscriptSnapshotReason, TranscriptSnapshotRecord,
};
use crate::services::DesktopServices;
use sona_core::history::HistorySummaryPayload;
use sona_core::history::mutation_repository::{
    HistoryCommitTranscriptEditRequest, HistoryCommitTranscriptEditResult,
    HistoryCompleteLiveDraftRequest, HistoryCreateTranscriptSnapshotRequest,
    HistoryDeleteItemsRequest, HistoryDeleteTranscriptSnapshotRequest, HistoryItemMetaPatch,
    HistoryTrashItemsRequest, HistoryUpdateItemMetaRequest, HistoryUpdateProjectAssignmentsRequest,
    HistoryUpdateTranscriptRequest, HistoryUpdateTranscriptSnapshotMetaRequest,
};
use sona_core::history_store::HistoryStore;

fn validate_history_input<T: serde::Serialize + ?Sized>(value: &T) -> Result<(), String> {
    sona_ts_bind::validate_typescript_safe_integers(value).map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn history_list_items(
    services: State<'_, DesktopServices>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Result<Vec<HistoryItemRecord>, String> {
    validate_history_input(&(limit, offset))?;
    let opts = HistoryListOptions { limit, offset };
    services
        .history
        .query_db(move |service| service.list_items(opts))
        .await
}

#[tauri::command]
pub async fn history_get_item(
    services: State<'_, DesktopServices>,
    history_id: String,
) -> Result<Option<HistoryItemRecord>, String> {
    services
        .history
        .query_db(move |service| service.get_item(&history_id))
        .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn history_query_workspace(
    services: State<'_, DesktopServices>,
    scope: HistoryWorkspaceScope,
    query: String,
    filter_type: HistoryWorkspaceFilterType,
    date_filter: HistoryWorkspaceDateFilter,
    sort_order: HistoryWorkspaceSortOrder,
    limit: usize,
    offset: usize,
) -> Result<HistoryWorkspaceQueryResult, String> {
    let request = HistoryWorkspaceQueryRequest {
        scope,
        query,
        filter_type,
        date_filter,
        sort_order,
        limit,
        offset,
    };
    validate_history_input(&request)?;
    services
        .history
        .query_db(move |service| service.query_workspace(request))
        .await
}

#[tauri::command]
pub async fn history_create_live_draft(
    services: State<'_, DesktopServices>,
    id: Option<String>,
    audio_extension: String,
    project_id: Option<String>,
    icon: Option<String>,
) -> Result<LiveRecordingDraftResult, String> {
    let request = HistoryCreateLiveDraftRequest {
        id,
        audio_extension,
        project_id,
        icon,
    };
    validate_history_input(&request)?;
    services
        .history
        .mutation_file(move |service| service.create_live_draft(request))
        .await
}

#[tauri::command]
pub async fn history_complete_live_draft(
    services: State<'_, DesktopServices>,
    history_id: String,
    segments: Vec<TranscriptSegment>,
    duration: f64,
    initial_segments: Option<Vec<TranscriptSegment>>,
) -> Result<HistoryItemRecord, String> {
    let request = HistoryCompleteLiveDraftRequest {
        history_id,
        segments,
        duration,
        initial_segments,
    };
    validate_history_input(&request)?;
    services
        .history
        .mutation_db(move |service| service.complete_live_draft(request))
        .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn history_save_recording(
    services: State<'_, DesktopServices>,
    segments: Vec<TranscriptSegment>,
    duration: f64,
    project_id: Option<String>,
    audio_bytes: Option<Vec<u8>>,
    native_audio_path: Option<String>,
    audio_extension: Option<String>,
) -> Result<HistoryItemRecord, String> {
    let request = HistorySaveRecordingRequest {
        segments,
        duration,
        project_id,
        audio_bytes,
        native_audio_path,
        audio_extension,
    };
    validate_history_input(&request)?;
    services
        .history
        .mutation_file(move |service| service.save_recording(request))
        .await
        .map_err(|err| {
            log::error!("[HistoryCommand] save_recording failed: {err}");
            err
        })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn history_save_recording_to_project(
    services: State<'_, DesktopServices>,
    segments: Vec<TranscriptSegment>,
    duration: f64,
    project_id: Option<String>,
    audio_bytes: Option<Vec<u8>>,
    native_audio_path: Option<String>,
    audio_extension: Option<String>,
) -> Result<HistoryItemRecord, String> {
    let request = HistorySaveRecordingRequest {
        segments,
        duration,
        project_id,
        audio_bytes,
        native_audio_path,
        audio_extension,
    };
    validate_history_input(&request)?;
    services
        .history
        .mutation_file(move |service| service.save_recording(request))
        .await
        .map_err(|err| {
            log::error!("[HistoryCommand] save_recording failed: {err}");
            err
        })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn history_save_imported_file(
    services: State<'_, DesktopServices>,
    id: Option<String>,
    source_path: String,
    segments: Vec<TranscriptSegment>,
    duration: f64,
    project_id: Option<String>,
    converted_source_path: Option<String>,
    audio: Option<sona_core::history::HistoryImportedAudio>,
    draft: Option<bool>,
    initial_segments: Option<Vec<TranscriptSegment>>,
) -> Result<HistoryItemRecord, String> {
    let request = HistorySaveImportedFileRequest {
        audio,
        draft: draft.unwrap_or(false),
        id,
        source_path,
        segments,
        duration,
        project_id,
        converted_source_path,
        initial_segments,
    };
    validate_history_input(&request)?;
    services
        .history
        .mutation_file(move |service| service.save_imported_file(request))
        .await
        .map_err(|err| {
            log::error!("[HistoryCommand] save_imported_file failed: {err}");
            err
        })
}

#[tauri::command]
pub async fn history_delete_items(
    services: State<'_, DesktopServices>,
    ids: Vec<String>,
) -> Result<(), String> {
    let deleted_at = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_millis(),
    )
    .map_err(|error| error.to_string())?;
    let request = HistoryTrashItemsRequest { ids, deleted_at };
    services
        .history
        .mutation_file(move |service| service.trash_items(request))
        .await
        .map_err(|err| {
            log::error!("[HistoryCommand] delete_items failed: {err}");
            err
        })
}

#[tauri::command]
pub async fn history_trash_items(
    services: State<'_, DesktopServices>,
    ids: Vec<String>,
    deleted_at: u64,
) -> Result<(), String> {
    let request = HistoryTrashItemsRequest { ids, deleted_at };
    validate_history_input(&request)?;
    services
        .history
        .mutation_file(move |service| service.trash_items(request))
        .await
        .map_err(|err| {
            log::error!("[HistoryCommand] trash_items failed: {err}");
            err
        })
}

#[tauri::command]
pub async fn history_restore_items(
    services: State<'_, DesktopServices>,
    ids: Vec<String>,
) -> Result<(), String> {
    validate_history_input(&ids)?;
    let request = HistoryDeleteItemsRequest { ids };
    services
        .history
        .mutation_file(move |service| service.restore_items(request))
        .await
}

#[tauri::command]
pub async fn history_purge_items(
    services: State<'_, DesktopServices>,
    ids: Vec<String>,
) -> Result<(), String> {
    validate_history_input(&ids)?;
    let request = HistoryDeleteItemsRequest { ids };
    services
        .history
        .mutation_file(move |service| service.purge_items(request))
        .await
}

#[tauri::command]
pub async fn history_load_transcript(
    services: State<'_, DesktopServices>,
    history_id: String,
) -> Result<Option<Vec<TranscriptSegment>>, String> {
    services
        .history
        .query_db(move |service| service.load_transcript(&history_id))
        .await
}

#[tauri::command]
pub async fn history_update_transcript(
    services: State<'_, DesktopServices>,
    history_id: String,
    segments: Vec<TranscriptSegment>,
) -> Result<HistoryItemRecord, String> {
    let request = HistoryUpdateTranscriptRequest {
        history_id,
        segments,
    };
    validate_history_input(&request)?;
    services
        .history
        .mutation_db(move |service| service.update_transcript(request))
        .await
        .map_err(|err| {
            log::error!("[HistoryCommand] update_transcript failed: {err}");
            err
        })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn history_save_imported_file_to_project(
    services: State<'_, DesktopServices>,
    id: Option<String>,
    source_path: String,
    segments: Vec<TranscriptSegment>,
    duration: f64,
    project_id: Option<String>,
    converted_source_path: Option<String>,
    audio: Option<sona_core::history::HistoryImportedAudio>,
    draft: Option<bool>,
    initial_segments: Option<Vec<TranscriptSegment>>,
) -> Result<HistoryItemRecord, String> {
    let request = HistorySaveImportedFileRequest {
        audio,
        draft: draft.unwrap_or(false),
        id,
        source_path,
        segments,
        duration,
        project_id,
        converted_source_path,
        initial_segments,
    };
    validate_history_input(&request)?;
    services
        .history
        .mutation_file(move |service| service.save_imported_file(request))
        .await
        .map_err(|err| {
            log::error!("[HistoryCommand] save_imported_file_to_project failed: {err}");
            err
        })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn history_commit_transcript_edit(
    services: State<'_, DesktopServices>,
    history_id: String,
    edit_session_id: String,
    base_segments: Vec<TranscriptSegment>,
    edited_segments: Vec<TranscriptSegment>,
    reason: Option<TranscriptSnapshotReason>,
    snapshot_label: Option<String>,
) -> Result<HistoryCommitTranscriptEditResult, String> {
    let request = HistoryCommitTranscriptEditRequest {
        history_id,
        edit_session_id,
        base_segments,
        edited_segments,
        reason,
        snapshot_label,
    };
    validate_history_input(&request)?;
    services
        .history
        .mutation_db(move |service| service.commit_transcript_edit(request))
        .await
        .map_err(|err| {
            log::error!("[HistoryCommand] commit_transcript_edit failed: {err}");
            err
        })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn history_create_transcript_snapshot(
    services: State<'_, DesktopServices>,
    history_id: String,
    reason: TranscriptSnapshotReason,
    segments: Vec<TranscriptSegment>,
    label: Option<String>,
    pinned: Option<bool>,
    allow_duplicate: Option<bool>,
) -> Result<TranscriptSnapshotMetadata, String> {
    let request = HistoryCreateTranscriptSnapshotRequest {
        history_id,
        reason,
        segments,
        label,
        pinned: pinned.unwrap_or(false),
        allow_duplicate: allow_duplicate.unwrap_or(false),
    };
    validate_history_input(&request)?;
    services
        .history
        .mutation_db(move |service| service.create_transcript_snapshot(request))
        .await
}

#[tauri::command]
pub async fn history_update_transcript_snapshot_meta(
    services: State<'_, DesktopServices>,
    history_id: String,
    snapshot_id: String,
    label: Option<String>,
    pinned: Option<bool>,
) -> Result<TranscriptSnapshotMetadata, String> {
    let label_patch = label.map(|raw| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    });
    let request = HistoryUpdateTranscriptSnapshotMetaRequest {
        history_id,
        snapshot_id,
        label: label_patch,
        pinned,
    };
    validate_history_input(&request)?;
    services
        .history
        .mutation_db(move |service| service.update_transcript_snapshot_meta(request))
        .await
}

#[tauri::command]
pub async fn history_delete_transcript_snapshot(
    services: State<'_, DesktopServices>,
    history_id: String,
    snapshot_id: String,
) -> Result<(), String> {
    let request = HistoryDeleteTranscriptSnapshotRequest {
        history_id,
        snapshot_id,
    };
    validate_history_input(&request)?;
    services
        .history
        .mutation_db(move |service| service.delete_transcript_snapshot(request))
        .await
}

#[tauri::command]
pub async fn history_list_transcript_snapshots(
    services: State<'_, DesktopServices>,
    history_id: String,
) -> Result<Vec<TranscriptSnapshotMetadata>, String> {
    services
        .history
        .query_db(move |service| service.list_transcript_snapshots(&history_id))
        .await
}

#[tauri::command]
pub async fn history_load_transcript_snapshot(
    services: State<'_, DesktopServices>,
    history_id: String,
    snapshot_id: String,
) -> Result<Option<TranscriptSnapshotRecord>, String> {
    services
        .history
        .query_db(move |service| service.load_transcript_snapshot(&history_id, &snapshot_id))
        .await
}

#[tauri::command]
pub fn history_build_transcript_diff(
    snapshot_segments: Vec<TranscriptSegment>,
    current_segments: Vec<TranscriptSegment>,
) -> Result<TranscriptDiffResult, String> {
    validate_history_input(&snapshot_segments)?;
    validate_history_input(&current_segments)?;
    let result = crate::platform::history_repository::build_transcript_diff(
        snapshot_segments,
        current_segments,
    );
    validate_history_input(&result)?;
    Ok(result)
}

#[tauri::command]
pub fn history_restore_transcript_diff_rows(
    rows: Vec<TranscriptDiffRow>,
    selected_row_ids: Vec<String>,
) -> Result<Vec<TranscriptSegment>, String> {
    validate_history_input(&rows)?;
    let result =
        crate::platform::history_repository::restore_transcript_diff_rows(rows, selected_row_ids);
    validate_history_input(&result)?;
    Ok(result)
}

#[tauri::command]
pub fn history_split_transcript_segment(
    segment: TranscriptSegment,
    left_text: String,
    right_text: String,
    new_segment_id: String,
    left_translation: Option<String>,
    right_translation: Option<String>,
) -> Result<sona_core::transcription::splitting::SplitTranscriptSegmentResult, String> {
    validate_history_input(&segment)?;
    if left_text.trim().is_empty() || right_text.trim().is_empty() {
        return Err("Split text must not be empty.".to_string());
    }
    let trimmed_new_id = new_segment_id.trim();
    if trimmed_new_id.is_empty() {
        return Err("New segment id must not be empty.".to_string());
    }
    if trimmed_new_id == segment.id.trim() {
        return Err("New segment id must differ from the original segment id.".to_string());
    }
    let (resolved_left_translation, resolved_right_translation) =
        if left_translation.is_none() && right_translation.is_none() {
            (segment.translation.clone(), None)
        } else {
            (left_translation, right_translation)
        };
    let result = sona_core::transcription::splitting::split_transcript_segment(
        segment,
        left_text,
        right_text,
        trimmed_new_id.to_string(),
        resolved_left_translation,
        resolved_right_translation,
    );
    validate_history_input(&result)?;
    Ok(result)
}

#[tauri::command]
pub async fn history_update_item_meta(
    services: State<'_, DesktopServices>,
    history_id: String,
    updates: HistoryItemMetaPatch,
) -> Result<(), String> {
    let request = HistoryUpdateItemMetaRequest {
        history_id,
        updates,
    };
    validate_history_input(&request)?;
    services
        .history
        .mutation_db(move |service| service.update_item_meta(request))
        .await
}

#[tauri::command]
pub async fn history_update_project_assignments(
    services: State<'_, DesktopServices>,
    ids: Vec<String>,
    project_id: Option<String>,
) -> Result<(), String> {
    let request = HistoryUpdateProjectAssignmentsRequest { ids, project_id };
    services
        .history
        .mutation_db(move |service| service.update_project_assignments(request))
        .await
}

#[tauri::command]
pub async fn history_reassign_project(
    services: State<'_, DesktopServices>,
    current_project_id: String,
    next_project_id: Option<String>,
) -> Result<(), String> {
    let items = services
        .history
        .query_db(move |service| {
            service.list_items(HistoryListOptions {
                limit: None,
                offset: None,
            })
        })
        .await?;
    let ids = items
        .into_iter()
        .filter(|item| item.project_id.as_deref() == Some(&current_project_id))
        .map(|item| item.id)
        .collect();
    let request = HistoryUpdateProjectAssignmentsRequest {
        ids,
        project_id: next_project_id,
    };
    services
        .history
        .mutation_db(move |service| service.update_project_assignments(request))
        .await
}
#[tauri::command]
pub async fn history_load_summary(
    services: State<'_, DesktopServices>,
    history_id: String,
) -> Result<Option<HistorySummaryPayload>, String> {
    services
        .history
        .db_task(move |repository| repository.load_summary(&history_id))
        .await
}

#[tauri::command]
pub async fn history_save_summary(
    services: State<'_, DesktopServices>,
    history_id: String,
    summary_payload: HistorySummaryPayload,
) -> Result<(), String> {
    services
        .history
        .db_task(move |repository| repository.save_summary(&history_id, summary_payload))
        .await
}

#[tauri::command]
pub async fn history_delete_summary(
    services: State<'_, DesktopServices>,
    history_id: String,
) -> Result<(), String> {
    services
        .history
        .db_task(move |repository| repository.delete_summary(&history_id))
        .await
}

#[tauri::command]
pub async fn history_resolve_audio_path(
    services: State<'_, DesktopServices>,
    history_id: String,
) -> Result<Option<String>, String> {
    services
        .history
        .file_task(move |repository| repository.resolve_audio_path(&history_id))
        .await
}

#[tauri::command]
pub async fn history_preview_audio_cleanup(
    services: State<'_, DesktopServices>,
    retention_days: Option<u64>,
    exclude_history_id: Option<String>,
    exclude_history_ids: Option<Vec<String>>,
) -> Result<HistoryAudioCleanupReport, String> {
    let request = HistoryAudioCleanupRequest {
        retention_days,
        exclude_history_id,
        exclude_history_ids,
    };
    validate_history_input(&request)?;
    services
        .history
        .file_task(move |repository| repository.preview_audio_cleanup(request))
        .await
}

#[tauri::command]
pub async fn history_cleanup_audio(
    services: State<'_, DesktopServices>,
    retention_days: Option<u64>,
    exclude_history_id: Option<String>,
    exclude_history_ids: Option<Vec<String>>,
) -> Result<HistoryAudioCleanupReport, String> {
    let request = HistoryAudioCleanupRequest {
        retention_days,
        exclude_history_id,
        exclude_history_ids,
    };
    validate_history_input(&request)?;
    services
        .history
        .file_task(move |repository| repository.cleanup_audio(request))
        .await
}

#[tauri::command]
pub async fn history_open_folder<R: Runtime>(
    app: AppHandle<R>,
    services: State<'_, DesktopServices>,
) -> Result<(), String> {
    let folder_path = services.history.ensure_history_folder()?;
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(folder_path.to_string_lossy(), None::<&str>)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn export_backup_archive(
    services: State<'_, DesktopServices>,
    request: ExportBackupArchiveRequest,
) -> Result<BackupManifest, String> {
    services.history.export_backup_archive(request).await
}

#[tauri::command]
pub async fn prepare_backup_import(
    services: State<'_, DesktopServices>,
    archive_path: String,
    password: Option<String>,
) -> Result<PreparedBackupImport, String> {
    services
        .history
        .prepare_backup_import(archive_path, password)
        .await
}

#[tauri::command]
pub async fn apply_prepared_history_import(
    app: tauri::AppHandle,
    services: State<'_, DesktopServices>,
    import_id: String,
    restore_credentials: Option<bool>,
) -> Result<(), String> {
    if let Ok(status) = services.sync.get_status().await
        && status.state != sona_core::sync::SyncLifecycleState::Disabled
    {
        services.sync.disconnect().await?;
    }
    services
        .history
        .apply_prepared_history_import(import_id, restore_credentials.unwrap_or(true))
        .await?;
    crate::app::setup::refresh_runtime_config_services(&app).await;
    Ok(())
}

#[tauri::command]
pub async fn dispose_prepared_backup_import(
    services: State<'_, DesktopServices>,
    import_id: String,
) -> Result<(), String> {
    services
        .history
        .dispose_prepared_backup_import(import_id)
        .await
}

#[tauri::command]
pub async fn history_prepare_audio(
    services: State<'_, DesktopServices>,
) -> Result<sona_core::history::HistoryAudioJob, String> {
    services
        .history
        .mutation_file(|service| service.prepare_audio())
        .await
}

#[tauri::command]
pub async fn history_discard_audio(
    services: State<'_, DesktopServices>,
    token: String,
) -> Result<(), String> {
    services
        .history
        .mutation_file(move |service| service.discard_audio(&token))
        .await
}
