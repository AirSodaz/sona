use crate::application_context::ContextSource;
use crate::mapper::{history_transcript_to_ffi, history_workspace_result_to_ffi};
use crate::{
    FfiHistoryItemRecordV1, FfiHistorySummaryPayloadV1, FfiHistoryWorkspaceQueryRequestV1,
    FfiHistoryWorkspaceQueryResultV1, FfiTranscriptSegment, FfiTranscriptSnapshotMetadataV1,
    FfiTranscriptSnapshotRecordV1, FfiTranscriptSummaryRecordV1, SonaCoreBindingError,
    SonaCoreBindingResult,
};
use sona_application::history::HistoryQueryService;
use sona_core::history::HistorySummaryPayload;
use sona_core::history::query_repository::HistoryQueryError;
use sona_core::history::workspace_query::validate_workspace_query_request;
use sona_core::history::{HistoryListOptions, HistoryWorkspaceQueryRequest};
use sona_core::history_store::HistoryStore;
use std::path::Path;
use std::sync::Arc;

pub(crate) async fn list_history_items_json(
    context: impl Into<ContextSource>,
    limit: Option<u64>,
    offset: Option<u64>,
) -> SonaCoreBindingResult<String> {
    let opts = HistoryListOptions {
        limit: parse_pagination_value("limit", limit)?,
        offset: parse_pagination_value("offset", offset)?,
    };
    let context = context.into();
    run_blocking(move || {
        with_service(context, |service| service.list_items(opts)).and_then(canonical_json)
    })
    .await
}

pub(crate) async fn list_history_items_v1(
    context: impl Into<ContextSource>,
    limit: Option<u64>,
    offset: Option<u64>,
) -> SonaCoreBindingResult<Vec<FfiHistoryItemRecordV1>> {
    let opts = HistoryListOptions {
        limit: parse_typed_pagination_value("limit", limit)?,
        offset: parse_typed_pagination_value("offset", offset)?,
    };
    let context = context.into();
    run_blocking(move || {
        with_typed_service(context, |service| service.list_items(opts))
            .map(|items| items.into_iter().map(Into::into).collect())
    })
    .await
}

pub(crate) async fn get_history_item_v1(
    context: impl Into<ContextSource>,
    history_id: String,
) -> SonaCoreBindingResult<Option<FfiHistoryItemRecordV1>> {
    validate_nonblank_input("history ID", &history_id)?;
    let context = context.into();
    run_blocking(move || {
        with_typed_service(context, |service| service.get_item(&history_id))
            .map(|item| item.map(Into::into))
    })
    .await
}

pub(crate) async fn query_history_workspace_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let context = context.into();
    run_blocking(move || {
        let request: HistoryWorkspaceQueryRequest =
            serde_json::from_str(&request_json).map_err(history_query_error)?;
        with_service(context, |service| service.query_workspace(request)).and_then(canonical_json)
    })
    .await
}

pub(crate) async fn query_history_workspace_v1(
    context: impl Into<ContextSource>,
    request: FfiHistoryWorkspaceQueryRequestV1,
) -> SonaCoreBindingResult<FfiHistoryWorkspaceQueryResultV1> {
    let request: HistoryWorkspaceQueryRequest = request.try_into().map_err(history_input_error)?;
    validate_workspace_query_request(&request).map_err(history_typed_query_error)?;
    let context = context.into();
    run_blocking(move || {
        with_typed_service(context, |service| service.query_workspace(request))
            .and_then(|result| history_workspace_result_to_ffi(result).map_err(history_query_error))
    })
    .await
}

pub(crate) async fn load_history_transcript_json(
    context: impl Into<ContextSource>,
    history_id: String,
) -> SonaCoreBindingResult<String> {
    let context = context.into();
    run_blocking(move || {
        with_service(context, |service| service.load_transcript(&history_id))
            .and_then(canonical_json)
    })
    .await
}

pub(crate) async fn load_history_transcript_v1(
    context: impl Into<ContextSource>,
    history_id: String,
) -> SonaCoreBindingResult<Option<Vec<FfiTranscriptSegment>>> {
    validate_nonblank_input("history ID", &history_id)?;
    let context = context.into();
    run_blocking(move || {
        with_typed_service(context, |service| service.load_transcript(&history_id))
            .map(history_transcript_to_ffi)
    })
    .await
}

pub(crate) async fn load_history_summary_v1(
    context: impl Into<ContextSource>,
    history_id: String,
) -> SonaCoreBindingResult<Option<FfiHistorySummaryPayloadV1>> {
    validate_nonblank_input("history ID", &history_id)?;
    let context = context.into();
    run_blocking(move || {
        let app_data_dir = context.app_data_dir().map_err(history_query_error)?;
        ensure_existing_directory(&app_data_dir)?;
        let resolved = context.resolve().map_err(history_query_error)?;
        resolved
            .history_store()
            .load_summary(&history_id)
            .map(|value| value.map(summary_to_ffi))
            .map_err(history_query_error)
    })
    .await
}

fn summary_to_ffi(value: HistorySummaryPayload) -> FfiHistorySummaryPayloadV1 {
    FfiHistorySummaryPayloadV1 {
        active_template_id: value.active_template_id,
        record: value.record.map(|record| FfiTranscriptSummaryRecordV1 {
            template_id: record.template_id,
            content: record.content,
            generated_at: record.generated_at,
            source_fingerprint: record.source_fingerprint,
        }),
    }
}

pub(crate) async fn resolve_history_audio_source_v1(
    context: impl Into<ContextSource>,
    history_id: String,
) -> SonaCoreBindingResult<Option<String>> {
    validate_nonblank_input("history ID", &history_id)?;
    let context = context.into();
    run_blocking(move || {
        let app_data_dir = context.app_data_dir().map_err(history_query_error)?;
        ensure_existing_directory(&app_data_dir)?;
        let context = context.resolve().map_err(history_query_error)?;
        context
            .history_store()
            .resolve_audio_path(&history_id)
            .map_err(history_typed_query_error)
    })
    .await
}

pub(crate) async fn list_history_transcript_snapshots_v1(
    context: impl Into<ContextSource>,
    history_id: String,
) -> SonaCoreBindingResult<Vec<FfiTranscriptSnapshotMetadataV1>> {
    validate_nonblank_input("history ID", &history_id)?;
    let context = context.into();
    run_blocking(move || {
        with_typed_service(context, |service| {
            service.list_transcript_snapshots(&history_id)
        })
        .map(|snapshots| snapshots.into_iter().map(Into::into).collect())
    })
    .await
}

pub(crate) async fn list_history_transcript_snapshots_json(
    context: impl Into<ContextSource>,
    history_id: String,
) -> SonaCoreBindingResult<String> {
    let context = context.into();
    run_blocking(move || {
        with_service(context, |service| {
            service.list_transcript_snapshots(&history_id)
        })
        .and_then(canonical_json)
    })
    .await
}

pub(crate) async fn load_history_transcript_snapshot_json(
    context: impl Into<ContextSource>,
    history_id: String,
    snapshot_id: String,
) -> SonaCoreBindingResult<String> {
    let context = context.into();
    run_blocking(move || {
        with_service(context, |service| {
            service.load_transcript_snapshot(&history_id, &snapshot_id)
        })
        .and_then(canonical_json)
    })
    .await
}

pub(crate) async fn load_history_transcript_snapshot_v1(
    context: impl Into<ContextSource>,
    history_id: String,
    snapshot_id: String,
) -> SonaCoreBindingResult<Option<FfiTranscriptSnapshotRecordV1>> {
    validate_nonblank_input("history ID", &history_id)?;
    validate_nonblank_input("snapshot ID", &snapshot_id)?;
    let context = context.into();
    run_blocking(move || {
        with_typed_service(context, |service| {
            service.load_transcript_snapshot(&history_id, &snapshot_id)
        })
        .map(|snapshot| snapshot.map(Into::into))
    })
    .await
}

async fn run_blocking<T, F>(operation: F) -> SonaCoreBindingResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> SonaCoreBindingResult<T> + Send + 'static,
{
    tokio::task::spawn_blocking(operation)
        .await
        .map_err(history_query_error)?
}

fn with_service<T>(
    context: ContextSource,
    operation: impl FnOnce(HistoryQueryService) -> Result<T, HistoryQueryError>,
) -> SonaCoreBindingResult<T> {
    let app_data_dir = context.app_data_dir().map_err(history_query_error)?;
    ensure_existing_directory(&app_data_dir)?;
    let context = context.resolve().map_err(history_query_error)?;
    let repository = context.history_store();
    operation(HistoryQueryService::new(Arc::new(repository))).map_err(history_query_error)
}

fn with_typed_service<T>(
    context: ContextSource,
    operation: impl FnOnce(HistoryQueryService) -> Result<T, HistoryQueryError>,
) -> SonaCoreBindingResult<T> {
    let app_data_dir = context.app_data_dir().map_err(history_query_error)?;
    ensure_existing_directory(&app_data_dir)?;
    let context = context.resolve().map_err(history_query_error)?;
    let repository = context.history_store();
    operation(HistoryQueryService::new(Arc::new(repository))).map_err(history_typed_query_error)
}

fn ensure_existing_directory(path: &Path) -> SonaCoreBindingResult<()> {
    if path.is_dir() {
        Ok(())
    } else {
        Err(history_query_error(format!(
            "History app data directory does not exist: {}",
            path.display()
        )))
    }
}

fn parse_pagination_value(label: &str, value: Option<u64>) -> SonaCoreBindingResult<Option<usize>> {
    value
        .map(|value| {
            if value > i64::MAX as u64 {
                return Err(history_query_error(format!(
                    "History {label} exceeds the supported range"
                )));
            }
            usize::try_from(value).map_err(history_query_error)
        })
        .transpose()
}

fn parse_typed_pagination_value(
    label: &str,
    value: Option<u64>,
) -> SonaCoreBindingResult<Option<usize>> {
    value
        .map(|value| {
            if value > i64::MAX as u64 {
                return Err(history_input_error(format!(
                    "History {label} exceeds the supported range"
                )));
            }
            usize::try_from(value).map_err(history_input_error)
        })
        .transpose()
}

fn validate_nonblank_input(label: &str, value: &str) -> SonaCoreBindingResult<()> {
    if value.trim().is_empty() {
        Err(history_input_error(format!("{label} must not be empty")))
    } else {
        Ok(())
    }
}

fn canonical_json(value: impl serde::Serialize) -> SonaCoreBindingResult<String> {
    let canonical = serde_json::to_value(value).map_err(history_query_error)?;
    serde_json::to_string(&canonical).map_err(history_query_error)
}

fn history_query_error(reason: impl ToString) -> SonaCoreBindingError {
    SonaCoreBindingError::HistoryQuery {
        reason: reason.to_string(),
    }
}

fn history_input_error(reason: impl ToString) -> SonaCoreBindingError {
    SonaCoreBindingError::InvalidInput {
        reason: reason.to_string(),
    }
}

fn history_typed_query_error(error: HistoryQueryError) -> SonaCoreBindingError {
    match error {
        HistoryQueryError::InvalidRequest(reason) => history_input_error(reason),
        error => history_query_error(error),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        get_history_item_v1, list_history_items_json, list_history_transcript_snapshots_json,
        load_history_transcript_json, load_history_transcript_snapshot_json,
        query_history_workspace_json,
    };
    use crate::SonaCoreBindingError;
    use serde_json::{Value, json};
    use sona_core::history::mutation_repository::{
        HistoryCreateTranscriptSnapshotRequest, HistoryMutationRepository,
    };
    use sona_core::history::{HistorySaveRecordingRequest, TranscriptSnapshotReason};
    use sona_core::history_store::HistoryStore;
    use sona_sqlite::{Database, SqliteHistoryStore};
    use std::path::Path;
    use std::sync::Arc;

    fn create_fixture(app_data_dir: &Path) -> (String, String) {
        let database = Arc::new(Database::open(app_data_dir).unwrap());
        let store = SqliteHistoryStore::with_environment(
            app_data_dir.to_path_buf(),
            database,
            Arc::new(sona_runtime_fs::SystemClock),
            Arc::new(sona_runtime_fs::UuidGenerator),
        );
        store.ensure_ready().unwrap();
        let segments: Vec<sona_core::transcription::transcript::TranscriptSegment> =
            serde_json::from_value(json!([{
            "id": "segment-1",
            "text": "Hello mobile history",
            "start": 0.0,
            "end": 1.5,
            "isFinal": true
            }]))
            .unwrap();
        let item = store
            .save_recording(HistorySaveRecordingRequest {
                segments: segments.clone(),
                duration: 1.5,
                project_id: None,
                audio_bytes: Some(vec![1, 2, 3]),
                native_audio_path: None,
                audio_extension: Some("wav".to_string()),
            })
            .unwrap();
        let snapshot = store
            .create_transcript_snapshot(HistoryCreateTranscriptSnapshotRequest {
                history_id: item.id.clone(),
                reason: TranscriptSnapshotReason::Polish,
                segments,
                label: None,
                pinned: false,
                allow_duplicate: false,
            })
            .unwrap();
        (item.id, snapshot.id)
    }

    fn app_data_dir(dir: &tempfile::TempDir) -> String {
        dir.path().to_string_lossy().into_owned()
    }

    fn parse_canonical(output: &str) -> Value {
        let value: Value = serde_json::from_str(output).unwrap();
        assert_eq!(serde_json::to_string(&value).unwrap(), output);
        value
    }

    #[tokio::test]
    async fn audio_cleanup_previews_skips_active_and_keeps_transcript_and_versions() {
        let dir = tempfile::tempdir().unwrap();
        let (id, snapshot) = create_fixture(dir.path());
        let app = app_data_dir(&dir);
        let db = Database::open(dir.path()).unwrap();
        db.with_write_connection(|conn| {
            conn.execute(
                "UPDATE history_items SET timestamp = 1 WHERE id = ?1",
                [&id],
            )?;
            Ok(())
        })
        .unwrap();
        let immediate_preview = crate::preview_history_audio_cleanup_v1(app.clone(), 0, vec![])
            .await
            .unwrap();
        assert_eq!(
            (
                immediate_preview.removed_count,
                immediate_preview.removed_bytes
            ),
            (1, 3)
        );
        let preview = crate::preview_history_audio_cleanup_v1(app.clone(), 30, vec![])
            .await
            .unwrap();
        assert_eq!((preview.removed_count, preview.removed_bytes), (1, 3));
        let skipped = crate::cleanup_history_audio_v1(app.clone(), 30, vec![id.clone()])
            .await
            .unwrap();
        assert_eq!(
            (skipped.skipped_active_count, skipped.removed_count),
            (1, 0)
        );
        assert!(
            super::resolve_history_audio_source_v1(app.clone(), id.clone())
                .await
                .unwrap()
                .is_some()
        );
        let removed = crate::cleanup_history_audio_v1(app.clone(), 30, vec![])
            .await
            .unwrap();
        assert_eq!(preview, removed);
        assert!(
            super::resolve_history_audio_source_v1(app.clone(), id.clone())
                .await
                .unwrap()
                .is_none()
        );
        let segments = super::load_history_transcript_v1(app.clone(), id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(segments[0].text, "Hello mobile history");
        assert!(
            super::load_history_transcript_snapshot_v1(app, id, snapshot)
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn legacy_android_summary_hash_matches_only_unchanged_transcript_text() {
        use sha2::{Digest, Sha256};
        let dir = tempfile::tempdir().unwrap();
        let (id, _) = create_fixture(dir.path());
        let segments = super::load_history_transcript_v1(app_data_dir(&dir), id)
            .await
            .unwrap()
            .unwrap();
        let legacy = hex::encode(Sha256::digest(b"segment-1:Hello mobile history"));
        assert!(!crate::is_summary_stale_v1(legacy.clone(), segments.clone()).unwrap());
        let mut edited = segments;
        edited[0].text.push('!');
        assert!(crate::is_summary_stale_v1(legacy, edited).unwrap());
    }

    #[tokio::test]
    async fn all_history_query_bindings_return_canonical_persisted_state() {
        let dir = tempfile::tempdir().unwrap();
        let (history_id, snapshot_id) = create_fixture(dir.path());
        let app_data = app_data_dir(&dir);
        let request = json!({
            "scope": {"kind": "all"},
            "query": "mobile",
            "filterType": "all",
            "dateFilter": "all",
            "sortOrder": "newest",
            "limit": 20,
            "offset": 0
        })
        .to_string();

        let items = parse_canonical(
            &list_history_items_json(app_data.clone(), Some(20), Some(0))
                .await
                .unwrap(),
        );
        let workspace = parse_canonical(
            &query_history_workspace_json(app_data.clone(), request)
                .await
                .unwrap(),
        );
        let transcript = parse_canonical(
            &load_history_transcript_json(app_data.clone(), history_id.clone())
                .await
                .unwrap(),
        );
        let snapshots = parse_canonical(
            &list_history_transcript_snapshots_json(app_data.clone(), history_id.clone())
                .await
                .unwrap(),
        );
        let snapshot = parse_canonical(
            &load_history_transcript_snapshot_json(
                app_data,
                history_id.clone(),
                snapshot_id.clone(),
            )
            .await
            .unwrap(),
        );

        assert_eq!(items[0]["id"], history_id);
        let fetched_item = get_history_item_v1(app_data_dir(&dir), history_id.clone())
            .await
            .unwrap()
            .expect("item should exist");
        assert_eq!(fetched_item.id, history_id);
        assert!(
            get_history_item_v1(app_data_dir(&dir), "missing-id".to_string())
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(workspace["filteredItemCount"], 1);
        assert_eq!(transcript[0]["text"], "Hello mobile history");
        assert_eq!(snapshots[0]["id"], snapshot_id);
        assert_eq!(snapshot["metadata"]["id"], snapshot_id);
    }

    #[tokio::test]
    async fn invalid_inputs_use_history_query_error_without_creating_directories() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("missing");

        let errors = [
            list_history_items_json(missing.to_string_lossy().into_owned(), None, None)
                .await
                .unwrap_err(),
            query_history_workspace_json(app_data_dir(&root), "{".to_string())
                .await
                .unwrap_err(),
            list_history_items_json(app_data_dir(&root), Some(u64::MAX), None)
                .await
                .unwrap_err(),
        ];

        for error in errors {
            assert!(matches!(error, SonaCoreBindingError::HistoryQuery { .. }));
        }
        assert!(!missing.exists());
        assert!(!root.path().join("sona.db").exists());
    }

    #[tokio::test]
    async fn relative_unicode_app_data_paths_are_supported() {
        let current = std::env::current_dir().unwrap();
        let parent = tempfile::tempdir_in(&current).unwrap();
        let app_data_dir = parent.path().join("历史-移动端-🌍");
        std::fs::create_dir(&app_data_dir).unwrap();
        let (history_id, _) = create_fixture(&app_data_dir);
        let relative = app_data_dir.strip_prefix(&current).unwrap();

        let output =
            list_history_items_json(relative.to_string_lossy().into_owned(), Some(20), Some(0))
                .await
                .unwrap();
        let items = parse_canonical(&output);

        assert_eq!(items[0]["id"], history_id);
        let _ = crate::application_context::release_application_context(&app_data_dir).unwrap();
    }
}
