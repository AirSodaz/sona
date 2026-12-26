use super::*;
use crate::Database;
use crate::history_store::sql::HISTORY_ITEM_ROW_COLUMNS;
use serde_json::json;
use sona_core::history::mutation_repository::{HistoryItemMetaPatch, HistoryMutationError};
// Types the production `store` module does not import itself, so `use super::*`
// cannot supply them.
use sona_core::history::{
    HistoryDraftSource, HistoryItemKind, HistoryWorkspaceDateFilter, HistoryWorkspaceFilterType,
    HistoryWorkspaceScope, HistoryWorkspaceSortOrder,
};
use sona_core::history_store::HistoryStoreError;
use sona_core::ports::fs::{FileSystemError, FileSystemOperation};
use std::path::PathBuf;
use tempfile::tempdir;

fn segment_value(id: &str, text: &str, start: f64, end: f64) -> TranscriptSegment {
    serde_json::from_value(json!({
        "id": id,
        "text": text,
        "start": start,
        "end": end,
        "isFinal": true
    }))
    .unwrap()
}

fn set_history_timestamp(store: &SqliteHistoryStore, history_id: &str, timestamp: u64) {
    store
        .get_db()
        .unwrap()
        .with_connection(|conn| {
            conn.execute(
                "UPDATE history_items SET timestamp = ?1 WHERE id = ?2",
                rusqlite::params![timestamp as i64, history_id],
            )?;
            Ok(())
        })
        .unwrap();
}

fn insert_workspace_item(
    store: &SqliteHistoryStore,
    id: &str,
    timestamp: i64,
    duration: f64,
    title: &str,
    kind: &str,
) {
    store
        .get_db()
        .unwrap()
        .with_connection(|conn| {
            conn.execute(
                "INSERT INTO history_items (
                        id, timestamp, duration, title, preview_text, search_content, kind
                     ) VALUES (?1, ?2, ?3, ?4, ?4, ?4, ?5)",
                rusqlite::params![id, timestamp, duration, title, kind],
            )?;
            Ok(())
        })
        .unwrap();
}

fn saved_audio_path(root: &tempfile::TempDir, item: &HistoryItemRecord) -> PathBuf {
    root.path().join("history").join(&item.audio_path)
}

fn table_columns(conn: &rusqlite::Connection, table: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .unwrap();
    let rows = stmt.query_map([], |row| row.get::<_, String>(1)).unwrap();

    rows.collect::<Result<Vec<_>, _>>().unwrap()
}

fn assert_query_not_found<T>(result: Result<T, HistoryStoreError>, expected_id: &str) {
    match result {
        Err(HistoryStoreError::Database(message)) => {
            assert!(message.contains(expected_id));
        }
        Ok(_) => panic!("expected NotFoundError for missing history item"),
        Err(error) => panic!("expected NotFoundError, got {error:?}"),
    }
}

fn assert_mutation_not_found<T>(result: Result<T, HistoryMutationError>, expected_id: &str) {
    match result {
        Err(HistoryMutationError::NotFound(message)) => {
            assert!(message.contains(expected_id));
        }
        Ok(_) => panic!("expected NotFoundError for missing history item"),
        Err(error) => panic!("expected NotFoundError, got {error:?}"),
    }
}

#[test]
fn history_column_shape_matches_schema() {
    let db = Database::open_in_memory().unwrap();
    db.with_connection(|conn| {
        let mut expected: Vec<String> = HISTORY_ITEM_ROW_COLUMNS
            .iter()
            .map(|column| (*column).to_string())
            .collect();
        expected.push("created_at".to_string());
        expected.sort();
        let mut actual = table_columns(conn, "history_items");
        actual.sort();

        assert_eq!(actual, expected);
        Ok(())
    })
    .unwrap();
}

#[test]
fn history_row_mapper_reads_columns_by_name() {
    let db = Database::open_in_memory().unwrap();
    db.with_connection(|conn| {
            conn.execute(
                "INSERT INTO projects (id, name, icon, color, sort_order, created_at, updated_at)
                 VALUES ('project-name-map', 'Mapped Tag', 'folder', '', 0, 1000, 1000)",
                [],
            )?;
            conn.execute(
                "INSERT INTO history_items (
                    id, timestamp, duration, audio_path, audio_status, transcript_path,
                    title, preview_text, icon, kind, search_content, project_id, deleted_at, status, draft_source
                )
                VALUES (
                    'history-name-map', 1234, 42.5, 'audio.wav', 'removed', 'history-name-map.json',
                    'Mapped title', 'Mapped preview', 'sparkles', 'batch', 'Mapped search',
                    'project-name-map', NULL, 'draft', 'live_record'
                )",
                [],
            )?;

            let mut stmt = conn.prepare(
                "SELECT
                    draft_source AS draft_source,
                    status AS status,
                    deleted_at AS deleted_at,
                    search_content AS search_content,
                    kind AS kind,
                    project_id AS project_id,
                    icon AS icon,
                    preview_text AS preview_text,
                    title AS title,
                    transcript_path AS transcript_path,
                    audio_status AS audio_status,
                    audio_path AS audio_path,
                    duration AS duration,
                    timestamp AS timestamp,
                    id AS id
                 FROM history_items
                 WHERE id = 'history-name-map'",
            )?;
            let item = stmt.query_row([], map_row_to_item)?;

            assert_eq!(item.id, "history-name-map");
            assert_eq!(item.timestamp, 1234);
            assert_eq!(item.duration, 42.5);
            assert_eq!(item.audio_path, "audio.wav");
            assert_eq!(item.audio_status, HistoryAudioStatus::Removed);
            assert_eq!(item.transcript_path, "history-name-map.json");
            assert_eq!(item.title, "Mapped title");
            assert_eq!(item.preview_text, "Mapped preview");
            assert_eq!(item.icon.as_deref(), Some("sparkles"));
            assert_eq!(item.kind, HistoryItemKind::Batch);
            assert_eq!(item.search_content, "Mapped search");
            assert_eq!(item.project_id.as_deref(), Some("project-name-map"));
            assert_eq!(item.status, HistoryItemStatus::Draft);
            assert_eq!(item.draft_source, Some(HistoryDraftSource::LiveRecord));
            Ok(())
        })
        .unwrap();
}

#[test]
fn audio_cleanup_removes_only_eligible_audio_and_preserves_text() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let old_item = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value(
                "seg-old",
                "Keep the old transcript",
                0.0,
                1.0,
            )],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![1, 2, 3, 4]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();
    let recent_item = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value("seg-new", "Keep recent audio", 0.0, 1.0)],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![5, 6]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();

    set_history_timestamp(&store, &old_item.id, 1);

    let preview = store
        .preview_audio_cleanup(HistoryAudioCleanupRequest {
            retention_days: Some(7),
            exclude_history_id: None,
            exclude_history_ids: None,
        })
        .unwrap();
    assert_eq!(preview.eligible_count, 1);
    assert_eq!(preview.removed_count, 1);
    assert_eq!(preview.removed_bytes, 4);
    assert_eq!(preview.missing_marked_count, 0);
    assert_eq!(preview.failed_count, 0);
    assert_eq!(preview.skipped_active_count, 0);
    assert!(saved_audio_path(&root, &old_item).exists());

    let report = store
        .cleanup_audio(HistoryAudioCleanupRequest {
            retention_days: Some(7),
            exclude_history_id: None,
            exclude_history_ids: None,
        })
        .unwrap();
    assert_eq!(report, preview);
    assert!(!saved_audio_path(&root, &old_item).exists());
    assert!(saved_audio_path(&root, &recent_item).exists());

    let items = store.list_items().unwrap();
    let cleaned = items.iter().find(|item| item.id == old_item.id).unwrap();
    let kept = items.iter().find(|item| item.id == recent_item.id).unwrap();
    assert_eq!(cleaned.audio_status, HistoryAudioStatus::Removed);
    assert_eq!(kept.audio_status, HistoryAudioStatus::Available);

    let transcript = store.load_transcript(&old_item.id).unwrap().unwrap();
    assert_eq!(transcript[0].text, "Keep the old transcript");
}

#[test]
fn audio_cleanup_skips_active_history_and_drafts() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let active = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value("seg-active", "Active transcript", 0.0, 1.0)],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![1]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();
    let draft = store
        .create_live_draft(HistoryCreateLiveDraftRequest {
            id: None,
            audio_extension: "wav".to_string(),
            project_id: None,
            icon: None,
        })
        .unwrap()
        .item;
    std::fs::write(saved_audio_path(&root, &draft), [9, 9, 9]).unwrap();
    set_history_timestamp(&store, &active.id, 1);
    set_history_timestamp(&store, &draft.id, 1);

    let report = store
        .cleanup_audio(HistoryAudioCleanupRequest {
            retention_days: Some(0),
            exclude_history_id: Some(active.id.clone()),
            exclude_history_ids: None,
        })
        .unwrap();

    assert_eq!(report.eligible_count, 0);
    assert_eq!(report.removed_count, 0);
    assert_eq!(report.skipped_active_count, 1);
    assert!(saved_audio_path(&root, &active).exists());
    assert!(saved_audio_path(&root, &draft).exists());

    let items = store.list_items().unwrap();
    assert_eq!(
        items
            .iter()
            .find(|item| item.id == active.id)
            .unwrap()
            .audio_status,
        HistoryAudioStatus::Available
    );
    assert_eq!(
        items
            .iter()
            .find(|item| item.id == draft.id)
            .unwrap()
            .audio_status,
        HistoryAudioStatus::Available
    );
}

#[test]
fn audio_cleanup_marks_missing_audio_without_deleting_history() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let missing = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value(
                "seg-missing",
                "Text survives missing audio",
                0.0,
                1.0,
            )],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![1]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();
    set_history_timestamp(&store, &missing.id, 1);
    std::fs::remove_file(saved_audio_path(&root, &missing)).unwrap();

    let report = store
        .cleanup_audio(HistoryAudioCleanupRequest {
            retention_days: Some(0),
            exclude_history_id: None,
            exclude_history_ids: None,
        })
        .unwrap();

    assert_eq!(report.eligible_count, 1);
    assert_eq!(report.removed_count, 0);
    assert_eq!(report.removed_bytes, 0);
    assert_eq!(report.missing_marked_count, 1);
    assert_eq!(report.failed_count, 0);

    let item = store
        .list_items()
        .unwrap()
        .into_iter()
        .find(|item| item.id == missing.id)
        .unwrap();
    assert_eq!(item.audio_status, HistoryAudioStatus::Missing);
    let transcript = store.load_transcript(&missing.id).unwrap().unwrap();
    assert_eq!(transcript[0].text, "Text survives missing audio");
}

#[cfg(windows)]
#[test]
fn audio_cleanup_keeps_available_when_file_deletion_fails() {
    use std::os::windows::fs::OpenOptionsExt;

    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let item = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value(
                "seg-fail",
                "Text survives delete failure",
                0.0,
                1.0,
            )],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![1, 2, 3]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();
    set_history_timestamp(&store, &item.id, 1);

    let audio_path = saved_audio_path(&root, &item);
    let locked_file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&audio_path)
        .unwrap();

    let report = store
        .cleanup_audio(HistoryAudioCleanupRequest {
            retention_days: Some(0),
            exclude_history_id: None,
            exclude_history_ids: None,
        })
        .unwrap();

    assert_eq!(report.eligible_count, 1);
    assert_eq!(report.removed_count, 0);
    assert_eq!(report.removed_bytes, 0);
    assert_eq!(report.missing_marked_count, 0);
    assert_eq!(report.failed_count, 1);
    assert!(audio_path.exists());

    let item = store
        .list_items()
        .unwrap()
        .into_iter()
        .find(|candidate| candidate.id == item.id)
        .unwrap();
    assert_eq!(item.audio_status, HistoryAudioStatus::Available);

    drop(locked_file);
}

#[test]
fn audio_cleanup_disabled_when_retention_is_none() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let item = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value("seg-keep", "Keep forever", 0.0, 1.0)],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![1, 2]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();
    set_history_timestamp(&store, &item.id, 1);

    let report = store
        .cleanup_audio(HistoryAudioCleanupRequest {
            retention_days: None,
            exclude_history_id: None,
            exclude_history_ids: None,
        })
        .unwrap();

    assert_eq!(report, HistoryAudioCleanupReport::default());
    assert!(saved_audio_path(&root, &item).exists());
    assert_eq!(
        store.list_items().unwrap()[0].audio_status,
        HistoryAudioStatus::Available
    );
}

#[test]
fn audio_cleanup_skips_multiple_excluded_history_ids() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let create_item = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value("seg-1", "Create open", 0.0, 1.0)],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![1]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();
    let project_item = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value("seg-2", "Project open", 0.0, 1.0)],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![2]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();
    let stale_item = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value("seg-3", "Old item", 0.0, 1.0)],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![3, 4]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();

    for id in [&create_item.id, &project_item.id, &stale_item.id] {
        set_history_timestamp(&store, id, 1);
    }

    let report = store
        .cleanup_audio(HistoryAudioCleanupRequest {
            retention_days: Some(0),
            exclude_history_id: Some(create_item.id.clone()),
            exclude_history_ids: Some(vec![create_item.id.clone(), project_item.id.clone()]),
        })
        .unwrap();

    assert_eq!(report.skipped_active_count, 2);
    assert_eq!(report.eligible_count, 1);
    assert_eq!(report.removed_count, 1);
    assert!(saved_audio_path(&root, &create_item).exists());
    assert!(saved_audio_path(&root, &project_item).exists());
    assert!(!saved_audio_path(&root, &stale_item).exists());
}

#[test]
fn audio_cleanup_concurrent_calls_do_not_double_count_or_mark_missing() {
    let root = tempdir().unwrap();
    let db = Database::open(root.path()).unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let item = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value("seg-race", "Concurrent cleanup", 0.0, 1.0)],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![1, 2, 3, 4, 5]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();
    set_history_timestamp(&store, &item.id, 1);

    let db_a = Database::open(root.path()).unwrap();
    let db_b = Database::open(root.path()).unwrap();
    let store_a = SqliteHistoryStore::with_db(root.path().to_path_buf(), db_a);
    let store_b = SqliteHistoryStore::with_db(root.path().to_path_buf(), db_b);
    let barrier = std::sync::Barrier::new(2);

    let (report_a, report_b) = std::thread::scope(|scope| {
        let handle_a = scope.spawn(|| {
            barrier.wait();
            store_a
                .cleanup_audio(HistoryAudioCleanupRequest {
                    retention_days: Some(0),
                    exclude_history_id: None,
                    exclude_history_ids: None,
                })
                .unwrap()
        });
        let handle_b = scope.spawn(|| {
            barrier.wait();
            store_b
                .cleanup_audio(HistoryAudioCleanupRequest {
                    retention_days: Some(0),
                    exclude_history_id: None,
                    exclude_history_ids: None,
                })
                .unwrap()
        });
        (handle_a.join().unwrap(), handle_b.join().unwrap())
    });

    assert_eq!(report_a.removed_count + report_b.removed_count, 1);
    assert_eq!(report_a.removed_bytes + report_b.removed_bytes, 5);
    assert_eq!(
        report_a.missing_marked_count + report_b.missing_marked_count,
        0
    );
    assert_eq!(report_a.failed_count + report_b.failed_count, 0);
    assert!(!saved_audio_path(&root, &item).exists());

    let updated = store
        .list_items()
        .unwrap()
        .into_iter()
        .find(|candidate| candidate.id == item.id)
        .unwrap();
    assert_eq!(updated.audio_status, HistoryAudioStatus::Removed);
}

#[test]
fn audio_status_conditional_update_respects_expected_status() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let item = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value("seg-cond", "Conditional status", 0.0, 1.0)],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![1]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();

    assert!(
        store
            .update_audio_status_if_matches(
                &item.id,
                HistoryAudioStatus::Available,
                HistoryAudioStatus::Removed,
                true,
            )
            .unwrap()
    );
    assert!(
        !store
            .update_audio_status_if_matches(
                &item.id,
                HistoryAudioStatus::Available,
                HistoryAudioStatus::Missing,
                true,
            )
            .unwrap()
    );
    let updated = store
        .list_items()
        .unwrap()
        .into_iter()
        .find(|candidate| candidate.id == item.id)
        .unwrap();
    assert_eq!(updated.audio_status, HistoryAudioStatus::Removed);
}

#[test]
fn save_imported_file_rolls_back_db_and_cleans_staging_when_promote_fails() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let source_path = root.path().join("source.wav");
    std::fs::write(&source_path, [1, 2, 3]).unwrap();
    let target_path = root.path().join("history").join("promote-fail.wav");
    std::fs::write(&target_path, [9, 9, 9]).unwrap();

    let result = store.save_imported_file(HistorySaveImportedFileRequest {
        audio: None,
        draft: false,
        id: Some("promote-fail".to_string()),
        source_path: source_path.to_string_lossy().to_string(),
        converted_source_path: None,
        segments: vec![segment_value("seg-promote", "Promote failure", 0.0, 1.0)],
        duration: 1.0,
        project_id: None,
        initial_segments: None,
    });

    assert!(
        matches!(result, Err(HistoryMutationError::Internal(message)) if message.contains("History audio target already exists"))
    );
    assert_query_not_found(store.load_transcript("promote-fail"), "promote-fail");
    assert_eq!(std::fs::read(&target_path).unwrap(), vec![9, 9, 9]);
    let staged_entries = std::fs::read_dir(root.path().join("history"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .contains(STAGED_AUDIO_MARKER)
        })
        .count();
    assert_eq!(staged_entries, 0);
}

#[test]
fn mutation_readiness_filesystem_failures_preserve_operation_and_path() {
    let root = tempdir().unwrap();
    let blocked_app_data = root.path().join("app-data-file");
    std::fs::write(&blocked_app_data, [1]).unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(blocked_app_data, db);

    let result = store.create_live_draft(HistoryCreateLiveDraftRequest {
        id: Some("draft-1".to_string()),
        audio_extension: "wav".to_string(),
        project_id: None,
        icon: None,
    });

    assert!(matches!(
        result,
        Err(HistoryMutationError::FileSystem(FileSystemError {
            operation: FileSystemOperation::CreateDirectory,
            path,
            ..
        })) if path == root.path().join("app-data-file").join(HISTORY_DIR_NAME)
    ));
}

#[test]
fn history_file_lock_serializes_staging_cleanup_across_store_handles() {
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    let root = tempdir().unwrap();
    let first = SqliteHistoryStore::with_db(
        root.path().to_path_buf(),
        Database::open_in_memory().unwrap(),
    );
    let second = SqliteHistoryStore::with_db(
        root.path().to_path_buf(),
        Database::open_in_memory().unwrap(),
    );
    let history_dir = root.path().join(HISTORY_DIR_NAME);
    let staging_path = history_dir.join(format!("active{STAGED_AUDIO_MARKER}test"));
    let staging_path_for_first = staging_path.clone();
    let (staged_tx, staged_rx) = mpsc::channel();

    thread::scope(|scope| {
        let first_handle = scope.spawn(move || {
            first
                .with_history_file_lock(|| {
                    std::fs::create_dir_all(&history_dir)
                        .map_err(|error| HistoryMutationError::Internal(error.to_string()))?;
                    std::fs::write(&staging_path_for_first, [1, 2, 3])
                        .map_err(|error| HistoryMutationError::Internal(error.to_string()))?;
                    staged_tx.send(()).unwrap();
                    thread::sleep(Duration::from_millis(150));
                    assert!(staging_path_for_first.exists());
                    Ok(())
                })
                .unwrap();
        });
        let second_handle = scope.spawn(move || {
            staged_rx.recv().unwrap();
            let started = Instant::now();
            second
                .with_history_file_lock(|| {
                    second
                        .cleanup_stale_staged_audio_files()
                        .map_err(HistoryMutationError::from)
                })
                .unwrap();
            assert!(started.elapsed() >= Duration::from_millis(100));
        });
        first_handle.join().unwrap();
        second_handle.join().unwrap();
    });

    assert!(!staging_path.exists());
}

#[test]
fn test_sqlite_store_crud() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    // Insert referenced project first to satisfy foreign key constraint
    store
        .get_db()
        .unwrap()
        .with_connection(|conn| {
            conn.execute(
                "INSERT INTO projects (id, name, icon, color, sort_order, created_at, updated_at)
                     VALUES ('project-1', 'Project One', 'folder', '', 0, 1000, 1000)",
                [],
            )?;
            Ok(())
        })
        .unwrap();

    // 1. Save recording
    let recording = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value("seg-1", "Hello world", 0.0, 2.0)],
            duration: 2.0,
            project_id: Some("project-1".to_string()),
            audio_bytes: Some(vec![1, 2, 3]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();

    assert_eq!(recording.preview_text, "Hello world...");
    assert_eq!(recording.search_content, "Hello world");
    assert_eq!(recording.audio_status, HistoryAudioStatus::Available);

    // 2. Load transcript
    let transcript = store.load_transcript(&recording.id).unwrap().unwrap();
    assert_eq!(transcript.len(), 1);
    assert_eq!(transcript[0].text, "Hello world");

    // 3. Update transcript
    let updated = store
        .update_transcript(
            &recording.id,
            vec![segment_value("seg-1", "Hello updated", 0.0, 3.0)],
        )
        .unwrap();
    assert_eq!(updated.preview_text, "Hello updated...");

    // 4. Update item metadata
    store
        .update_item_meta(
            &recording.id,
            HistoryItemMetaPatch {
                title: Some("New Title".to_string()),
                ..HistoryItemMetaPatch::default()
            },
        )
        .unwrap();
    store
        .update_project_assignments(std::slice::from_ref(&recording.id), None)
        .unwrap();
    let items = store.list_items().unwrap();
    assert_eq!(items[0].title, "New Title");
    assert_eq!(items[0].project_id, None);

    // 5. Load summary & save summary
    assert_eq!(store.load_summary(&recording.id).unwrap(), None);
    store
        .save_summary(
            &recording.id,
            HistorySummaryPayload {
                active_template_id: "summary-1".to_string(),
                record: None,
            },
        )
        .unwrap();
    assert_eq!(
        store.load_summary(&recording.id).unwrap(),
        Some(HistorySummaryPayload {
            active_template_id: "summary-1".to_string(),
            record: None,
        })
    );

    // 6. Delete item
    store
        .trash_items(std::slice::from_ref(&recording.id), 10_000)
        .unwrap();
    let items = store.list_items().unwrap();
    assert!(items.is_empty());
}

#[test]
fn update_transcript_missing_history_returns_not_found() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    assert_mutation_not_found(
        store.update_transcript(
            "missing-history",
            vec![segment_value("seg-1", "Missing", 0.0, 1.0)],
        ),
        "missing-history",
    );
}

#[test]
fn missing_summary_write_checks_source_lifecycle_and_existing_records_before_sync() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();
    store.get_db().unwrap().with_connection(|connection| {
        connection.execute(
            "INSERT INTO sync_state (id, vault_id, device_id, preset) VALUES (1, 'vault-1', 'device-1', '\"full\"')",
            [],
        )?;
        Ok(())
    }).unwrap();
    let base = vec![segment_value("seg-1", "Original", 0.0, 1.0)];
    let recording = store
        .save_recording(HistorySaveRecordingRequest {
            segments: base.clone(),
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![1, 2, 3]),
            native_audio_path: None,
            audio_extension: None,
        })
        .unwrap();
    let outbox_count = || {
        store
            .get_db()
            .unwrap()
            .with_connection(|connection| {
                Ok(
                    connection.query_row("SELECT COUNT(*) FROM sync_outbox", [], |row| {
                        row.get::<_, i64>(0)
                    })?,
                )
            })
            .unwrap()
    };
    let mut summary = HistorySummaryPayload {
        active_template_id: "t".into(),
        record: Some(sona_core::history::TranscriptSummaryRecordPayload {
            template_id: "t".into(),
            content: "First summary".into(),
            thought: None,
            generated_at: "now".into(),
            source_fingerprint: "stale".into(),
        }),
    };
    let before = outbox_count();
    assert!(
        !store
            .save_missing_summary(&recording.id, summary.clone())
            .unwrap()
    );
    assert_eq!(outbox_count(), before);
    summary.record.as_mut().unwrap().source_fingerprint =
        sona_core::llm::jobs::compute_summary_source_fingerprint(&base);
    assert!(
        store
            .save_missing_summary(&recording.id, summary.clone())
            .unwrap()
    );
    let saved = outbox_count();
    assert!(saved > before);
    let mut later = summary.clone();
    later.record.as_mut().unwrap().content = "Must not overwrite".into();
    assert!(!store.save_missing_summary(&recording.id, later).unwrap());
    assert_eq!(
        store.load_summary(&recording.id).unwrap(),
        Some(summary.clone())
    );
    assert_eq!(outbox_count(), saved);
    store.delete_summary(&recording.id).unwrap();
    store
        .trash_items(std::slice::from_ref(&recording.id), 42)
        .unwrap();
    assert!(!store.save_missing_summary(&recording.id, summary).unwrap());
    assert_eq!(store.load_summary(&recording.id).unwrap(), None);
}

#[test]
fn commit_transcript_edit_is_atomic_and_detects_stale_baselines() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();
    store.get_db().unwrap().with_connection(|connection| {
        connection.execute(
            "INSERT INTO sync_state (id, vault_id, device_id, preset) VALUES (1, 'vault-1', 'device-1', '\"full\"')",
            [],
        )?;
        Ok(())
    }).unwrap();
    let base = vec![segment_value("seg-1", "Original", 0.0, 1.0)];
    let recording = store
        .save_recording(HistorySaveRecordingRequest {
            segments: base.clone(),
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![1, 2, 3]),
            native_audio_path: None,
            audio_extension: None,
        })
        .unwrap();
    let outbox_count = || {
        store
            .get_db()
            .unwrap()
            .with_connection(|connection| {
                Ok(
                    connection.query_row("SELECT COUNT(*) FROM sync_outbox", [], |row| {
                        row.get::<_, i64>(0)
                    })?,
                )
            })
            .unwrap()
    };
    let before_unchanged = outbox_count();

    let unchanged = store
        .commit_transcript_edit(
            &recording.id,
            "session-1",
            base.clone(),
            base.clone(),
            None,
            None,
        )
        .unwrap();
    assert!(matches!(
        unchanged,
        HistoryCommitTranscriptEditResult::Unchanged
    ));
    assert_eq!(outbox_count(), before_unchanged);
    let initial_snapshots = store.list_transcript_snapshots(&recording.id).unwrap();
    assert_eq!(initial_snapshots.len(), 1);
    assert_eq!(
        initial_snapshots[0].reason,
        TranscriptSnapshotReason::Initial
    );
    assert!(initial_snapshots[0].matches_current);

    let external = vec![segment_value("seg-1", "External", 0.0, 1.0)];
    store
        .update_transcript(&recording.id, external.clone())
        .unwrap();
    let before_conflict = outbox_count();
    let conflict = store
        .commit_transcript_edit(
            &recording.id,
            "session-1",
            base,
            vec![segment_value("seg-1", "Draft", 0.0, 1.0)],
            None,
            None,
        )
        .unwrap();
    assert!(matches!(
        conflict,
        HistoryCommitTranscriptEditResult::Conflict { .. }
    ));
    assert_eq!(outbox_count(), before_conflict);
    let stale_base = vec![segment_value("seg-1", "Original", 0.0, 1.0)];
    let matching_current = store
        .commit_transcript_edit(
            &recording.id,
            "session-1",
            stale_base,
            external.clone(),
            None,
            None,
        )
        .unwrap();
    assert!(matches!(
        matching_current,
        HistoryCommitTranscriptEditResult::Unchanged
    ));
    assert_eq!(outbox_count(), before_conflict);

    let current_after_external = store.load_transcript(&recording.id).unwrap().unwrap();
    assert_eq!(current_after_external[0].text, "External");
    assert_eq!(
        store
            .list_transcript_snapshots(&recording.id)
            .unwrap()
            .len(),
        1
    );

    let edited = vec![segment_value("seg-1", "Manual edit", 0.0, 1.0)];
    let committed = store
        .commit_transcript_edit(
            &recording.id,
            "session-1",
            current_after_external.clone(),
            edited.clone(),
            None,
            None,
        )
        .unwrap();
    let snapshot = match committed {
        HistoryCommitTranscriptEditResult::Committed { snapshot, .. } => snapshot,
        other => panic!("expected committed edit, got {other:?}"),
    };
    assert!(snapshot.is_none());
    assert_eq!(
        store.load_transcript(&recording.id).unwrap().unwrap()[0].text,
        "Manual edit"
    );
    assert_eq!(
        store
            .list_transcript_snapshots(&recording.id)
            .unwrap()
            .len(),
        1
    );
    // Manual edit compacts onto existing transcript outbox rows without creating a snapshot row.
    assert_eq!(outbox_count(), before_conflict);

    // Speaker edits and Restore do not create automatic snapshots while preserving conflict checks.
    let speaker_edited = vec![segment_value("seg-1", "Speaker edit", 0.0, 1.0)];
    let committed_speaker = store
        .commit_transcript_edit(
            &recording.id,
            "session-speaker",
            edited,
            speaker_edited.clone(),
            Some(TranscriptSnapshotReason::SpeakerEdit),
            None,
        )
        .unwrap();
    assert!(matches!(
        committed_speaker,
        HistoryCommitTranscriptEditResult::Committed { snapshot: None, .. }
    ));
    assert_eq!(
        store
            .list_transcript_snapshots(&recording.id)
            .unwrap()
            .len(),
        1
    );

    // Special actions (Polish / Translate / Retranscribe) create a post-action milestone snapshot.
    let polished = vec![segment_value("seg-1", "Polished text", 0.0, 1.0)];
    let committed_polish = store
        .commit_transcript_edit(
            &recording.id,
            "session-polish",
            speaker_edited,
            polished.clone(),
            Some(TranscriptSnapshotReason::Polish),
            Some("Clean Spoken".to_string()),
        )
        .unwrap();
    let polish_snapshot = match committed_polish {
        HistoryCommitTranscriptEditResult::Committed {
            snapshot: Some(snapshot),
            ..
        } => snapshot,
        other => panic!("expected committed polish with snapshot, got {other:?}"),
    };
    assert_eq!(polish_snapshot.reason, TranscriptSnapshotReason::Polish);
    assert_eq!(polish_snapshot.label.as_deref(), Some("Clean Spoken"));
    assert!(polish_snapshot.matches_current);
    let list_after_polish = store.list_transcript_snapshots(&recording.id).unwrap();
    assert_eq!(list_after_polish.len(), 2);
    // Newest post-action milestone comes first; Initial stays anchored at the bottom.
    assert_eq!(list_after_polish[0].id, polish_snapshot.id);
    assert!(list_after_polish[0].matches_current);
    assert_eq!(
        list_after_polish[1].reason,
        TranscriptSnapshotReason::Initial
    );
    assert!(!list_after_polish[1].matches_current);
    assert_eq!(
        store
            .load_transcript_snapshot(&recording.id, &polish_snapshot.id)
            .unwrap()
            .unwrap()
            .segments,
        normalize_transcript_segments(polished.clone())
    );
    assert!(outbox_count() > before_conflict);

    // Restoring to an older snapshot updates current transcript without creating a new snapshot.
    let restored_to_initial = store
        .commit_transcript_edit(
            &recording.id,
            "session-restore",
            polished.clone(),
            vec![segment_value("seg-1", "Original", 0.0, 1.0)],
            Some(TranscriptSnapshotReason::Restore),
            None,
        )
        .unwrap();
    assert!(matches!(
        restored_to_initial,
        HistoryCommitTranscriptEditResult::Committed { snapshot: None, .. }
    ));
    let list_after_restore = store.list_transcript_snapshots(&recording.id).unwrap();
    assert_eq!(list_after_restore.len(), 2);
    assert!(!list_after_restore[0].matches_current);
    assert!(list_after_restore[1].matches_current);

    // Reusing the same edit_session_id reuses the snapshot without creating duplicates.
    let polished_again = vec![segment_value("seg-1", "Polished again", 0.0, 1.0)];
    let committed_again = store
        .commit_transcript_edit(
            &recording.id,
            "session-polish",
            vec![segment_value("seg-1", "Original", 0.0, 1.0)],
            polished_again,
            Some(TranscriptSnapshotReason::Polish),
            None,
        )
        .unwrap();
    let repeated_snapshot = match committed_again {
        HistoryCommitTranscriptEditResult::Committed {
            snapshot: Some(snapshot),
            ..
        } => snapshot,
        other => panic!("expected committed edit, got {other:?}"),
    };
    assert_eq!(repeated_snapshot.id, polish_snapshot.id);
    assert!(!repeated_snapshot.matches_current);
    assert_eq!(
        store
            .list_transcript_snapshots(&recording.id)
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn complete_live_draft_missing_history_returns_not_found() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    assert_mutation_not_found(
        store.complete_live_draft(
            "missing-history",
            vec![segment_value("seg-1", "Missing", 0.0, 1.0)],
            1.0,
            None,
        ),
        "missing-history",
    );
}

#[test]
fn update_item_meta_missing_history_returns_not_found() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    assert_mutation_not_found(
        store.update_item_meta(
            "missing-history",
            HistoryItemMetaPatch {
                title: Some("Missing".to_string()),
                ..HistoryItemMetaPatch::default()
            },
        ),
        "missing-history",
    );
}

#[test]
fn create_transcript_snapshot_missing_history_returns_not_found() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    assert_mutation_not_found(
        store.create_transcript_snapshot(
            "missing-history",
            TranscriptSnapshotReason::Polish,
            vec![segment_value("seg-1", "Missing", 0.0, 1.0)],
        ),
        "missing-history",
    );
}

#[test]
fn save_imported_file_duplicate_id_does_not_overwrite_existing_audio() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let first_source = root.path().join("first.wav");
    let second_source = root.path().join("second.wav");
    std::fs::write(&first_source, [1, 2, 3]).unwrap();
    std::fs::write(&second_source, [9, 8, 7]).unwrap();

    let item = store
        .save_imported_file(HistorySaveImportedFileRequest {
            audio: None,
            draft: false,
            id: Some("import-1".to_string()),
            source_path: first_source.to_string_lossy().to_string(),
            segments: vec![segment_value("seg-1", "Original import", 0.0, 1.0)],
            duration: 1.0,
            project_id: None,
            converted_source_path: None,
            initial_segments: None,
        })
        .unwrap();
    let audio_path = root.path().join("history").join(&item.audio_path);
    assert_eq!(std::fs::read(&audio_path).unwrap(), vec![1, 2, 3]);

    let duplicate = store.save_imported_file(HistorySaveImportedFileRequest {
        audio: None,
        draft: false,
        id: Some("import-1".to_string()),
        source_path: second_source.to_string_lossy().to_string(),
        segments: vec![segment_value("seg-2", "Duplicate import", 0.0, 1.0)],
        duration: 1.0,
        project_id: None,
        converted_source_path: None,
        initial_segments: None,
    });

    assert!(duplicate.is_err());
    assert_eq!(std::fs::read(&audio_path).unwrap(), vec![1, 2, 3]);
    assert_eq!(store.list_items().unwrap().len(), 1);
}

#[test]
fn test_save_imported_stream_url_without_audio_file() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let item = store
        .save_imported_file(HistorySaveImportedFileRequest {
            audio: None,
            draft: false,
            id: Some("stream-1".to_string()),
            source_path: "https://example.com/audio/podcast.mp3?token=secret".to_string(),
            segments: vec![segment_value("seg-1", "Stream transcript text", 0.0, 5.0)],
            duration: 5.0,
            project_id: None,
            converted_source_path: None,
            initial_segments: None,
        })
        .unwrap();
    assert_eq!(item.id, "stream-1");
    assert_eq!(item.title, "Batch podcast.mp3");
    assert_eq!(item.audio_path, "");
    assert_eq!(item.audio_status, HistoryAudioStatus::Removed);
    assert_eq!(item.preview_text, "Stream transcript text...");
    let history_dir = root.path().join("history");
    if history_dir.exists() {
        let entries = std::fs::read_dir(&history_dir).unwrap().collect::<Vec<_>>();
        assert!(
            entries.is_empty(),
            "History audio dir should not contain files for audio-less stream"
        );
    }

    let loaded = store.get_item("stream-1").unwrap().unwrap();
    assert_eq!(loaded.title, "Batch podcast.mp3");
    assert_eq!(loaded.audio_path, "");
    assert_eq!(loaded.audio_status, HistoryAudioStatus::Removed);
    let segments = store
        .load_transcript("stream-1")
        .unwrap()
        .expect("transcript segments");
    assert_eq!(segments.len(), 1);
    assert_eq!(segments[0].text, "Stream transcript text");
    assert_eq!(store.resolve_audio_path("stream-1").unwrap(), None);
    let stream_snapshots = store.list_transcript_snapshots("stream-1").unwrap();
    assert_eq!(stream_snapshots.len(), 1);
    assert_eq!(
        stream_snapshots[0].reason,
        TranscriptSnapshotReason::Initial
    );
    assert!(stream_snapshots[0].pinned);
}

#[test]
fn test_save_imported_stream_url_with_retained_audio_file() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let temp_audio_dir = tempdir().unwrap();
    let temp_wav_path = temp_audio_dir.path().join("recorded_stream.wav");
    std::fs::write(&temp_wav_path, b"RIFF....WAVEfmt ....data....").unwrap();

    let item = store
        .save_imported_file(HistorySaveImportedFileRequest {
            audio: None,
            draft: false,
            id: Some("stream-retained".to_string()),
            source_path: "https://example.com/audio/podcast.mp3?token=secret".to_string(),
            segments: vec![segment_value("seg-1", "Retained stream text", 0.0, 5.0)],
            duration: 5.0,
            project_id: None,
            converted_source_path: Some(temp_wav_path.to_string_lossy().to_string()),
            initial_segments: None,
        })
        .unwrap();

    assert_eq!(item.id, "stream-retained");
    assert_ne!(item.audio_path, "");
    assert_eq!(item.audio_status, HistoryAudioStatus::Available);

    let resolved = store.resolve_audio_path("stream-retained").unwrap();
    assert!(resolved.is_some());
    let resolved_path = resolved.unwrap();
    assert!(std::path::Path::new(&resolved_path).exists());
}

#[test]
fn resolve_audio_path_marks_available_item_missing_without_deleting_text() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let recording = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value("seg-1", "Keep text", 0.0, 1.0)],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![1]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();

    std::fs::remove_file(root.path().join("history").join(&recording.audio_path)).unwrap();

    assert_eq!(store.resolve_audio_path(&recording.id).unwrap(), None);
    let item = store
        .list_items()
        .unwrap()
        .into_iter()
        .find(|item| item.id == recording.id)
        .unwrap();
    assert_eq!(item.audio_status, HistoryAudioStatus::Missing);
    let transcript = store.load_transcript(&recording.id).unwrap().unwrap();
    assert_eq!(transcript[0].text, "Keep text");
}

#[test]
fn resolve_audio_path_preserves_removed_status_when_file_is_missing() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let recording = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value("seg-1", "Removed audio text", 0.0, 1.0)],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![1]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();
    store
        .update_item_meta(
            &recording.id,
            HistoryItemMetaPatch {
                audio_status: Some(HistoryAudioStatus::Removed),
                ..HistoryItemMetaPatch::default()
            },
        )
        .unwrap();
    std::fs::remove_file(root.path().join("history").join(&recording.audio_path)).unwrap();

    assert_eq!(store.resolve_audio_path(&recording.id).unwrap(), None);
    let item = store
        .list_items()
        .unwrap()
        .into_iter()
        .find(|item| item.id == recording.id)
        .unwrap();
    assert_eq!(item.audio_status, HistoryAudioStatus::Removed);
}

#[test]
fn ensure_ready_removes_stale_staging_files_without_removing_final_audio() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);

    let history_dir = root.path().join("history");
    std::fs::create_dir_all(&history_dir).unwrap();
    let final_audio = history_dir.join("orphan.wav");
    let staged_audio = history_dir.join("orphan.wav.sona-staging-old");
    std::fs::write(&final_audio, [1]).unwrap();
    std::fs::write(&staged_audio, [2]).unwrap();

    store.ensure_ready().unwrap();

    assert!(final_audio.exists());
    assert!(!staged_audio.exists());
}

#[test]
fn test_sqlite_store_cascades() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let recording = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value("seg-1", "Hello", 0.0, 1.0)],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![1]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();

    // Save summary
    store
        .save_summary(
            &recording.id,
            HistorySummaryPayload {
                active_template_id: "general".to_string(),
                record: None,
            },
        )
        .unwrap();
    // Create transcript snapshot
    store
        .create_transcript_snapshot(&recording.id, TranscriptSnapshotReason::Polish, Vec::new())
        .unwrap();

    // Verify they exist in DB
    store
        .get_db()
        .unwrap()
        .with_connection(|conn| {
            let t_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM history_transcripts WHERE history_id = ?1",
                [&recording.id],
                |r| r.get(0),
            )?;
            let s_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM history_summaries WHERE history_id = ?1",
                [&recording.id],
                |r| r.get(0),
            )?;
            let snap_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM transcript_snapshots WHERE history_id = ?1",
                [&recording.id],
                |r| r.get(0),
            )?;
            assert_eq!(t_count, 1);
            assert_eq!(s_count, 1);
            // save_recording creates an initial baseline snapshot in addition to the Polish snapshot.
            assert_eq!(snap_count, 2);
            Ok(())
        })
        .unwrap();

    // Delete parent item
    store
        .trash_items(std::slice::from_ref(&recording.id), 10_000)
        .unwrap();

    // Soft deletion keeps child records until the item is explicitly purged.
    store
        .get_db()
        .unwrap()
        .with_connection(|conn| {
            let child_count: i64 = conn.query_row(
                "SELECT (SELECT COUNT(*) FROM history_transcripts WHERE history_id = ?1)
                          + (SELECT COUNT(*) FROM history_summaries WHERE history_id = ?1)
                          + (SELECT COUNT(*) FROM transcript_snapshots WHERE history_id = ?1)",
                [&recording.id],
                |row| row.get(0),
            )?;
            assert_eq!(child_count, 4);
            Ok(())
        })
        .unwrap();
    store
        .purge_items(std::slice::from_ref(&recording.id))
        .unwrap();

    // Verify child tables are automatically pruned by ON DELETE CASCADE
    store
        .get_db()
        .unwrap()
        .with_connection(|conn| {
            let t_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM history_transcripts WHERE history_id = ?1",
                [&recording.id],
                |r| r.get(0),
            )?;
            let s_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM history_summaries WHERE history_id = ?1",
                [&recording.id],
                |r| r.get(0),
            )?;
            let snap_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM transcript_snapshots WHERE history_id = ?1",
                [&recording.id],
                |r| r.get(0),
            )?;
            assert_eq!(t_count, 0);
            assert_eq!(s_count, 0);
            assert_eq!(snap_count, 0);
            Ok(())
        })
        .unwrap();
}

#[test]
fn test_sqlite_store_workspace_query() {
    use sona_core::history::{
        HistoryWorkspaceDateFilter, HistoryWorkspaceFilterType, HistoryWorkspaceScope,
        HistoryWorkspaceSortOrder,
    };

    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    // Insert referenced project first to satisfy foreign key constraint
    store
        .get_db()
        .unwrap()
        .with_connection(|conn| {
            conn.execute(
                "INSERT INTO projects (id, name, icon, color, sort_order, created_at, updated_at)
                     VALUES ('project-1', 'Project One', 'folder', '', 0, 1000, 1000)",
                [],
            )?;
            Ok(())
        })
        .unwrap();

    // Create alpha item
    let _alpha = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value(
                "seg-1",
                "Alpha roadmap discussion",
                0.0,
                10.0,
            )],
            duration: 10.0,
            project_id: Some("project-1".to_string()),
            audio_bytes: Some(vec![1]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();

    // Create batch item
    let source_file = root.path().join("import.wav");
    std::fs::write(&source_file, [1, 2, 3]).unwrap();
    let _beta = store
        .save_imported_file(HistorySaveImportedFileRequest {
            audio: None,
            draft: false,
            id: None,
            source_path: source_file.to_string_lossy().to_string(),
            segments: vec![segment_value("seg-2", "Beta notes", 0.0, 20.0)],
            duration: 20.0,
            project_id: Some("project-1".to_string()),
            converted_source_path: None,
            initial_segments: None,
        })
        .unwrap();

    // Query workspace
    let result = store
        .query_workspace(HistoryWorkspaceQueryRequest {
            scope: HistoryWorkspaceScope::Project {
                project_id: "project-1".to_string(),
            },
            query: "roadmap".to_string(),
            filter_type: HistoryWorkspaceFilterType::Recording,
            date_filter: HistoryWorkspaceDateFilter::All,
            sort_order: HistoryWorkspaceSortOrder::TitleAsc,
            limit: 100,
            offset: 0,
        })
        .unwrap();

    assert_eq!(result.filtered_items.len(), 1);
    assert_eq!(
        result.filtered_items[0].preview_text,
        "Alpha roadmap discussion..."
    );
}

#[test]
fn workspace_query_applies_each_sort_before_pagination() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    insert_workspace_item(&store, "a", 100, 5.0, "Zula", "recording");
    insert_workspace_item(&store, "b", 300, 2.0, "alpha", "recording");
    insert_workspace_item(&store, "c", 200, 2.0, "Beta", "recording");
    insert_workspace_item(&store, "d", 300, 7.0, "alpha", "recording");
    insert_workspace_item(&store, "batch", 400, 1.0, "Ignored", "batch");

    let cases = [
        (HistoryWorkspaceSortOrder::Newest, ["d", "c"]),
        (HistoryWorkspaceSortOrder::Oldest, ["c", "b"]),
        (HistoryWorkspaceSortOrder::DurationDesc, ["a", "b"]),
        (HistoryWorkspaceSortOrder::DurationAsc, ["c", "a"]),
        (HistoryWorkspaceSortOrder::TitleAsc, ["d", "c"]),
    ];

    for query in ["", "a"] {
        for (sort_order, expected_ids) in cases {
            let result = store
                .query_workspace(HistoryWorkspaceQueryRequest {
                    scope: HistoryWorkspaceScope::All,
                    query: query.to_string(),
                    filter_type: HistoryWorkspaceFilterType::Recording,
                    date_filter: HistoryWorkspaceDateFilter::All,
                    sort_order,
                    limit: 2,
                    offset: 1,
                })
                .unwrap();

            assert_eq!(
                result
                    .filtered_items
                    .iter()
                    .map(|item| item.id.as_str())
                    .collect::<Vec<_>>(),
                expected_ids
            );
            assert_eq!(result.filtered_item_count, 4);
            assert!(result.has_more);
            assert_eq!(result.summary.total_items, 5);
        }
    }
}

#[test]
fn workspace_query_rejects_invalid_pagination() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    let result = store.query_workspace(HistoryWorkspaceQueryRequest {
        scope: HistoryWorkspaceScope::All,
        query: String::new(),
        filter_type: HistoryWorkspaceFilterType::All,
        date_filter: HistoryWorkspaceDateFilter::All,
        sort_order: HistoryWorkspaceSortOrder::Newest,
        limit: 1,
        offset: usize::MAX,
    });

    assert!(matches!(result, Err(HistoryStoreError::InvalidRequest(_))));
}

#[test]
fn workspace_query_paginates_exact_search_matches() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    insert_workspace_item(
        &store,
        "newest-miss",
        500,
        1.0,
        "Status update",
        "recording",
    );
    insert_workspace_item(
        &store,
        "first-match",
        400,
        1.0,
        "Roadmap alpha",
        "recording",
    );
    insert_workspace_item(
        &store,
        "middle-miss",
        300,
        1.0,
        "Release notes",
        "recording",
    );
    insert_workspace_item(
        &store,
        "second-match",
        200,
        1.0,
        "Roadmap beta",
        "recording",
    );

    let mut request = HistoryWorkspaceQueryRequest {
        scope: HistoryWorkspaceScope::All,
        query: "roadmap".to_string(),
        filter_type: HistoryWorkspaceFilterType::All,
        date_filter: HistoryWorkspaceDateFilter::All,
        sort_order: HistoryWorkspaceSortOrder::Newest,
        limit: 1,
        offset: 1,
    };
    let result = store.query_workspace(request.clone()).unwrap();

    assert_eq!(result.filtered_item_count, 2);
    assert!(!result.has_more);
    assert_eq!(result.filtered_items[0].id, "second-match");
    assert_eq!(
        result
            .search_match_by_item_id
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        vec!["second-match".to_string()]
    );
    request.offset = 20;
    let beyond = store.query_workspace(request).unwrap();
    assert_eq!(beyond.filtered_item_count, 2);
    assert!(!beyond.has_more);
    assert!(beyond.filtered_items.is_empty());
    assert!(beyond.search_match_by_item_id.is_empty());
}

#[test]
fn workspace_query_search_matches_nfkc_equivalent_text() {
    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    insert_workspace_item(
        &store,
        "full-width",
        100,
        1.0,
        "\u{ff21}\u{ff22}\u{ff23} planning",
        "recording",
    );

    let result = store
        .query_workspace(HistoryWorkspaceQueryRequest {
            scope: HistoryWorkspaceScope::All,
            query: "abc".to_string(),
            filter_type: HistoryWorkspaceFilterType::All,
            date_filter: HistoryWorkspaceDateFilter::All,
            sort_order: HistoryWorkspaceSortOrder::Newest,
            limit: 100,
            offset: 0,
        })
        .unwrap();

    assert_eq!(result.filtered_item_count, 1);
    assert_eq!(result.filtered_items[0].id, "full-width");
    assert!(result.search_match_by_item_id["full-width"].is_some());
}

#[test]
fn workspace_query_builds_metadata_and_page_from_one_read_snapshot() {
    let root = tempdir().unwrap();
    let store = SqliteHistoryStore::with_db(
        root.path().to_path_buf(),
        Database::open(root.path()).unwrap(),
    );
    store.ensure_ready().unwrap();
    insert_workspace_item(
        &store,
        "existing",
        100,
        1.0,
        "snapshotmarker existing",
        "recording",
    );

    let (start_write_tx, start_write_rx) = std::sync::mpsc::channel();
    let (write_done_tx, write_done_rx) = std::sync::mpsc::channel();
    let db_path = root.path().join("sona.db");
    let writer = std::thread::spawn(move || {
        start_write_rx.recv().unwrap();
        let conn = rusqlite::Connection::open(db_path).unwrap();
        conn.execute_batch("PRAGMA busy_timeout=5000;").unwrap();
        conn.execute(
            "INSERT INTO history_items (
                    id, timestamp, duration, title, preview_text, search_content, kind
                 ) VALUES ('concurrent', 200, 1.0, 'snapshotmarker concurrent',
                           'snapshotmarker concurrent', 'snapshotmarker concurrent', 'recording')",
            [],
        )
        .unwrap();
        write_done_tx.send(()).unwrap();
    });

    crate::set_workspace_match_test_hook(
        "snapshotmarker",
        Box::new(move || {
            start_write_tx.send(()).unwrap();
            write_done_rx.recv().unwrap();
        }),
    );

    let result = store
        .query_workspace(HistoryWorkspaceQueryRequest {
            scope: HistoryWorkspaceScope::All,
            query: "snapshotmarker".to_string(),
            filter_type: HistoryWorkspaceFilterType::All,
            date_filter: HistoryWorkspaceDateFilter::All,
            sort_order: HistoryWorkspaceSortOrder::Newest,
            limit: 100,
            offset: 0,
        })
        .unwrap();
    writer.join().unwrap();

    assert_eq!(result.filtered_item_count, 1);
    assert_eq!(result.filtered_items.len(), 1);
    assert_eq!(result.filtered_items[0].id, "existing");
    assert_eq!(result.summary.total_items, 1);
    assert_eq!(result.item_counts.inbox, 1);
}

#[test]
fn test_workspace_query_with_reconciliation() {
    use sona_core::history::{
        HistoryWorkspaceDateFilter, HistoryWorkspaceFilterType, HistoryWorkspaceScope,
        HistoryWorkspaceSortOrder,
    };

    let root = tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    let store = SqliteHistoryStore::with_db(root.path().to_path_buf(), db);
    store.ensure_ready().unwrap();

    // Insert referenced project first to satisfy foreign key constraint
    store
        .get_db()
        .unwrap()
        .with_connection(|conn| {
            conn.execute(
                "INSERT INTO projects (id, name, icon, color, sort_order, created_at, updated_at)
                     VALUES ('project-1', 'Project One', 'folder', '', 0, 1000, 1000)",
                [],
            )?;
            Ok(())
        })
        .unwrap();

    // 1. Create a live draft item
    let draft_res = store
        .create_live_draft(HistoryCreateLiveDraftRequest {
            id: None,
            audio_extension: "wav".to_string(),
            project_id: Some("project-1".to_string()),
            icon: None,
        })
        .unwrap();

    // At this point, the draft is in the database with status = 'draft' and draft_source = 'live_record'.
    // But since there is no audio file yet (or segments in transcripts), reconcile_live_drafts should skip it.
    let result = store
        .query_workspace(HistoryWorkspaceQueryRequest {
            scope: HistoryWorkspaceScope::All,
            query: "".to_string(),
            filter_type: HistoryWorkspaceFilterType::All,
            date_filter: HistoryWorkspaceDateFilter::All,
            sort_order: HistoryWorkspaceSortOrder::Newest,
            limit: 100,
            offset: 0,
        })
        .unwrap();
    assert_eq!(result.filtered_items.len(), 1);
    assert_eq!(result.filtered_items[0].status, HistoryItemStatus::Draft);

    // 2. Write the audio file so reconcile_live_drafts will process it
    let audio_path = root.path().join("history").join(&draft_res.item.audio_path);
    if let Some(parent) = audio_path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&audio_path, [1, 2, 3]).unwrap();

    // 3. Insert some dummy transcript segments into history_transcripts
    let segments_str = serde_json::to_string(&json!([
        {
            "id": "seg-1",
            "text": "Hello world from reconciled draft",
            "start": 0.0,
            "end": 5.0
        }
    ]))
    .unwrap();
    store
        .get_db()
        .unwrap()
        .with_transaction(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO history_transcripts (history_id, segments) VALUES (?1, ?2)",
                rusqlite::params![draft_res.item.id, segments_str],
            )?;
            Ok(())
        })
        .unwrap();

    // 4. Query workspace while the live draft is still active in this process:
    //    reconcile_live_drafts MUST skip it so an in-progress recording never gets
    //    prematurely finalized with a truncated initial snapshot.
    let active_result = store
        .query_workspace(HistoryWorkspaceQueryRequest {
            scope: HistoryWorkspaceScope::All,
            query: "reconciled".to_string(),
            filter_type: HistoryWorkspaceFilterType::All,
            date_filter: HistoryWorkspaceDateFilter::All,
            sort_order: HistoryWorkspaceSortOrder::Newest,
            limit: 100,
            offset: 0,
        })
        .unwrap();
    assert!(active_result.filtered_items.is_empty());
    assert!(
        store
            .list_transcript_snapshots(&draft_res.item.id)
            .unwrap()
            .is_empty()
    );

    // 5. Simulate an app restart after crash (active live drafts map is empty)
    //    and verify reconcile_live_drafts recovers the orphaned draft.
    store
        .get_db()
        .unwrap()
        .unregister_active_live_draft(&draft_res.item.id);
    let result = store
        .query_workspace(HistoryWorkspaceQueryRequest {
            scope: HistoryWorkspaceScope::All,
            query: "reconciled".to_string(),
            filter_type: HistoryWorkspaceFilterType::All,
            date_filter: HistoryWorkspaceDateFilter::All,
            sort_order: HistoryWorkspaceSortOrder::Newest,
            limit: 100,
            offset: 0,
        })
        .unwrap();

    assert_eq!(result.filtered_items.len(), 1);
    assert_eq!(result.filtered_items[0].status, HistoryItemStatus::Complete);
    assert_eq!(
        result.filtered_items[0].preview_text,
        "Hello world from reconciled draft..."
    );
    let recovered_snapshots = store.list_transcript_snapshots(&draft_res.item.id).unwrap();
    assert_eq!(recovered_snapshots.len(), 1);
    assert_eq!(
        recovered_snapshots[0].reason,
        TranscriptSnapshotReason::Initial
    );
}

#[test]
fn test_sqlite_store_fts_workspace_query() {
    use sona_core::history::{
        HistoryWorkspaceDateFilter, HistoryWorkspaceFilterType, HistoryWorkspaceScope,
        HistoryWorkspaceSortOrder,
    };

    let root = tempfile::TempDir::new().unwrap();
    let store = SqliteHistoryStore::with_db(
        root.path().to_path_buf(),
        Database::open_in_memory().unwrap(),
    );
    store.ensure_ready().unwrap();

    // Save test item with Chinese and English text
    let item = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![
                segment_value("seg-1", "你好世界，这是一个测试", 0.0, 2.0),
                segment_value("seg-2", "Fuzzy matching should be fast", 2.0, 4.0),
            ],
            duration: 4.0,
            project_id: None,
            audio_bytes: Some(vec![1, 2, 3]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();

    // Save second test item with full-width Chinese punctuation for punctuation matching
    let item_punc = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value("seg-3", "你好，世界，这是一个测试", 0.0, 2.0)],
            duration: 2.0,
            project_id: None,
            audio_bytes: Some(vec![1, 2, 3]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();

    // 1. Test Chinese search match
    let req_zh = HistoryWorkspaceQueryRequest {
        scope: HistoryWorkspaceScope::All,
        query: "你好世界".to_string(),
        filter_type: HistoryWorkspaceFilterType::All,
        date_filter: HistoryWorkspaceDateFilter::All,
        sort_order: HistoryWorkspaceSortOrder::Newest,
        limit: 100,
        offset: 0,
    };
    let res_zh = store.query_workspace(req_zh).unwrap();
    assert_eq!(res_zh.filtered_items.len(), 1);
    assert_eq!(res_zh.filtered_items[0].id, item.id);
    // New assertions verifying optimized behavior:
    assert_eq!(res_zh.filtered_item_count, 1);
    assert_eq!(res_zh.summary.total_items, 2); // Summary correctly counts all items in the scope

    // 2. Test fuzzy/substring match
    let req_fuzzy = HistoryWorkspaceQueryRequest {
        scope: HistoryWorkspaceScope::All,
        query: "fuzzy".to_string(),
        filter_type: HistoryWorkspaceFilterType::All,
        date_filter: HistoryWorkspaceDateFilter::All,
        sort_order: HistoryWorkspaceSortOrder::Newest,
        limit: 100,
        offset: 0,
    };
    let res_fuzzy = store.query_workspace(req_fuzzy).unwrap();
    assert_eq!(res_fuzzy.filtered_items.len(), 1);
    assert_eq!(res_fuzzy.filtered_items[0].id, item.id);

    // 3. Test non-matching query
    let req_none = HistoryWorkspaceQueryRequest {
        scope: HistoryWorkspaceScope::All,
        query: "unrelated".to_string(),
        filter_type: HistoryWorkspaceFilterType::All,
        date_filter: HistoryWorkspaceDateFilter::All,
        sort_order: HistoryWorkspaceSortOrder::Newest,
        limit: 100,
        offset: 0,
    };
    let res_none = store.query_workspace(req_none).unwrap();
    assert_eq!(res_none.filtered_items.len(), 0);

    // 4. Test queries with full-width Chinese punctuation successfully matching
    let req_punc1 = HistoryWorkspaceQueryRequest {
        scope: HistoryWorkspaceScope::All,
        query: "你好，世界".to_string(),
        filter_type: HistoryWorkspaceFilterType::All,
        date_filter: HistoryWorkspaceDateFilter::All,
        sort_order: HistoryWorkspaceSortOrder::Newest,
        limit: 100,
        offset: 0,
    };
    let res_punc1 = store.query_workspace(req_punc1).unwrap();
    assert_eq!(res_punc1.filtered_items.len(), 1);
    assert_eq!(res_punc1.filtered_items[0].id, item_punc.id);

    let req_punc2 = HistoryWorkspaceQueryRequest {
        scope: HistoryWorkspaceScope::All,
        query: "你好、世界".to_string(),
        filter_type: HistoryWorkspaceFilterType::All,
        date_filter: HistoryWorkspaceDateFilter::All,
        sort_order: HistoryWorkspaceSortOrder::Newest,
        limit: 100,
        offset: 0,
    };
    let res_punc2 = store.query_workspace(req_punc2).unwrap();
    assert_eq!(res_punc2.filtered_items.len(), 1);
    assert_eq!(res_punc2.filtered_items[0].id, item_punc.id);

    // 5. Test short Chinese query (6 bytes / 2 chars): valid for
    //    byte-level trigram — FTS should be used for both items
    let req_short_zh = HistoryWorkspaceQueryRequest {
        scope: HistoryWorkspaceScope::All,
        query: "你好".to_string(), // 2 chars, 6 bytes
        filter_type: HistoryWorkspaceFilterType::All,
        date_filter: HistoryWorkspaceDateFilter::All,
        sort_order: HistoryWorkspaceSortOrder::Newest,
        limit: 100,
        offset: 0,
    };
    let res_short_zh = store.query_workspace(req_short_zh).unwrap();
    let short_zh_ids: std::collections::HashSet<&str> = res_short_zh
        .filtered_items
        .iter()
        .map(|i| i.id.as_str())
        .collect();
    assert!(short_zh_ids.contains(item.id.as_str()));
    assert!(short_zh_ids.contains(item_punc.id.as_str()));

    // 6. Test short ASCII query (< 3 bytes): must fall back to in-memory
    //    matching on search_content loaded from DB
    let req_short_en = HistoryWorkspaceQueryRequest {
        scope: HistoryWorkspaceScope::All,
        query: "fa".to_string(), // 2 bytes — too short for trigram
        filter_type: HistoryWorkspaceFilterType::All,
        date_filter: HistoryWorkspaceDateFilter::All,
        sort_order: HistoryWorkspaceSortOrder::Newest,
        limit: 100,
        offset: 0,
    };
    let res_short_en = store.query_workspace(req_short_en).unwrap();
    assert_eq!(res_short_en.filtered_items.len(), 1);
    assert_eq!(res_short_en.filtered_items[0].id, item.id);
}

#[test]
fn save_recording_records_project_id_sync_field() {
    struct StaticClock(u64);
    impl sona_core::ports::time::ClockPort for StaticClock {
        fn now_ms(&self) -> Result<u64, sona_core::ports::time::ClockError> {
            Ok(self.0)
        }
    }

    let root = tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    crate::sync_repository::SqliteSyncRepository::initialize(
        Arc::clone(&db),
        Arc::new(StaticClock(1_000)),
        "vault-1",
        "device-1",
        sona_core::sync::SyncPresetV1::Standard,
    )
    .unwrap();
    db.with_rw_transaction(|tx| {
        tx.execute(
            "INSERT INTO projects (id, name, description, icon, color, sort_order, created_at, updated_at)
             VALUES ('proj-1', 'Work', '', '', '', 0, 1000, 1000)",
            [],
        )?;
        Ok(())
    })
    .unwrap();

    let store = SqliteHistoryStore::with_environment(
        root.path().to_path_buf(),
        Arc::clone(&db),
        Arc::new(StaticClock(1_000)),
        Arc::new(TestHistoryIds),
    );
    store.ensure_ready().unwrap();
    let item = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value("seg-1", "Hello sync", 0.0, 1.0)],
            duration: 1.0,
            project_id: Some("proj-1".to_string()),
            audio_bytes: Some(vec![1, 2, 3]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();

    db.with_connection(|conn| {
        let op_json: String = conn.query_row(
            "SELECT operation_json FROM sync_outbox
             WHERE entity_kind = '\"history_item\"' AND entity_id = ?1 AND field_name = 'projectId'",
            [&item.id],
            |row| row.get(0),
        )?;
        let parsed: serde_json::Value = serde_json::from_str(&op_json).unwrap();
        assert_eq!(parsed["kind"]["field"], "projectId");
        assert_eq!(parsed["kind"]["value"], "proj-1");
        Ok(())
    })
    .unwrap();
}

fn processed_import_request(
    id: Option<&str>,
    audio: sona_core::history::HistoryImportedAudio,
) -> HistorySaveImportedFileRequest {
    HistorySaveImportedFileRequest {
        id: id.map(str::to_owned),
        source_path: "D:/movies/original-long-movie.mkv".into(),
        converted_source_path: None,
        segments: vec![segment_value(
            "processed-segment",
            "Retained transcript",
            1.0,
            2.0,
        )],
        duration: 3.0,
        project_id: None,
        audio: Some(audio),
        draft: false,
        initial_segments: None,
    }
}

fn write_processed_audio(job: &sona_core::history::HistoryAudioJob) {
    let mut writer = sona_core::audio::wav::create_pcm_wav(
        std::path::Path::new(&job.audio_absolute_path),
        24000,
    )
    .unwrap();
    writer.write_samples(&vec![0.0; 24000]).unwrap();
    writer.write_samples(&vec![0.5; 48000]).unwrap();
    writer.finish().unwrap();
}

#[test]
fn managed_audio_is_renamed_and_same_token_retry_is_idempotent() {
    use sona_core::history::HistoryImportedAudio;
    let root = tempdir().unwrap();
    let store =
        SqliteHistoryStore::with_db(root.path().into(), Database::open_in_memory().unwrap());
    let job = HistoryMutationRepository::prepare_audio(&store).unwrap();
    write_processed_audio(&job);
    let alias = root.path().join("same-file.wav");
    std::fs::hard_link(&job.audio_absolute_path, &alias).unwrap();
    let request = processed_import_request(
        None,
        HistoryImportedAudio::Managed {
            token: job.token.clone(),
        },
    );
    let item = HistoryMutationRepository::save_imported_file(&store, request.clone()).unwrap();
    assert_eq!(item.id, job.token);
    assert_eq!(item.title, "Batch original-long-movie.mkv");
    assert_eq!(item.audio_status, HistoryAudioStatus::Available);
    assert!(!std::path::Path::new(&job.audio_absolute_path).exists());
    let final_path = saved_audio_path(&root, &item);
    assert_eq!(std::fs::metadata(&final_path).unwrap().len(), 144044);
    let samples = sona_core::audio::decode_audio_file(&final_path, 24000).unwrap();
    assert_eq!(samples.len(), 72000);
    assert!(samples[..24000].iter().all(|sample| *sample == 0.0));
    let retried = HistoryMutationRepository::save_imported_file(&store, request).unwrap();
    assert_eq!(retried, item);
    assert_eq!(store.list_items().unwrap().len(), 1);
    // A hard-linked alias observes the adopted file, proving adoption used rename.
    std::fs::write(&alias, b"same inode").unwrap();
    assert_eq!(std::fs::read(final_path).unwrap(), b"same inode");
    HistoryMutationRepository::discard_audio(&store, &job.token).unwrap();
}

#[test]
fn managed_url_audio_is_available_and_keeps_source_title() {
    use sona_core::history::HistoryImportedAudio;
    let root = tempdir().unwrap();
    let store =
        SqliteHistoryStore::with_db(root.path().into(), Database::open_in_memory().unwrap());
    let job = HistoryMutationRepository::prepare_audio(&store).unwrap();
    write_processed_audio(&job);
    let mut request =
        processed_import_request(None, HistoryImportedAudio::Managed { token: job.token });
    request.source_path = "https://example.com/library/movie.mkv?token=secret".into();
    let item = HistoryMutationRepository::save_imported_file(&store, request).unwrap();
    assert_eq!(item.title, "Batch movie.mkv");
    assert_eq!(item.audio_status, HistoryAudioStatus::Available);
    assert!(saved_audio_path(&root, &item).is_file());
}

#[test]
fn managed_audio_rollback_restores_file_and_keeps_token_bound() {
    use sona_core::history::HistoryImportedAudio;
    let root = tempdir().unwrap();
    let store =
        SqliteHistoryStore::with_db(root.path().into(), Database::open_in_memory().unwrap());
    store.ensure_ready().unwrap();
    let job = HistoryMutationRepository::prepare_audio(&store).unwrap();
    write_processed_audio(&job);
    store.get_db().unwrap().with_connection(|connection| {
        connection.execute_batch("CREATE TRIGGER fail_processed BEFORE INSERT ON history_items BEGIN SELECT RAISE(ABORT, 'injected database failure'); END;")?;
        Ok(())
    }).unwrap();
    let request = processed_import_request(
        Some("rollback-history"),
        HistoryImportedAudio::Managed {
            token: job.token.clone(),
        },
    );
    assert!(HistoryMutationRepository::save_imported_file(&store, request.clone()).is_err());
    assert!(std::path::Path::new(&job.audio_absolute_path).exists());
    assert!(
        !root
            .path()
            .join("history")
            .join(format!("{}.wav", job.token))
            .exists()
    );
    assert!(store.list_items().unwrap().is_empty());
    let conflict = processed_import_request(
        Some("different-history"),
        HistoryImportedAudio::Managed {
            token: job.token.clone(),
        },
    );
    assert!(HistoryMutationRepository::save_imported_file(&store, conflict).is_err());
    store
        .get_db()
        .unwrap()
        .with_connection(|connection| {
            connection.execute_batch("DROP TRIGGER fail_processed")?;
            Ok(())
        })
        .unwrap();
    let item = HistoryMutationRepository::save_imported_file(&store, request).unwrap();
    assert_eq!(item.audio_status, HistoryAudioStatus::Available);
}

#[test]
fn managed_conflict_preserves_existing_record_and_both_audio_files() {
    use sona_core::history::HistoryImportedAudio;
    let root = tempdir().unwrap();
    let store =
        SqliteHistoryStore::with_db(root.path().into(), Database::open_in_memory().unwrap());
    let first = HistoryMutationRepository::prepare_audio(&store).unwrap();
    write_processed_audio(&first);
    let item = HistoryMutationRepository::save_imported_file(
        &store,
        processed_import_request(
            Some("same-history"),
            HistoryImportedAudio::Managed { token: first.token },
        ),
    )
    .unwrap();
    let bytes = std::fs::read(saved_audio_path(&root, &item)).unwrap();
    let second = HistoryMutationRepository::prepare_audio(&store).unwrap();
    write_processed_audio(&second);
    let request = processed_import_request(
        Some("same-history"),
        HistoryImportedAudio::Managed {
            token: second.token.clone(),
        },
    );
    assert!(HistoryMutationRepository::save_imported_file(&store, request).is_err());
    assert_eq!(
        std::fs::read(saved_audio_path(&root, &item)).unwrap(),
        bytes
    );
    assert!(std::path::Path::new(&second.audio_absolute_path).exists());
    HistoryMutationRepository::discard_audio(&store, &second.token).unwrap();
}

#[test]
fn missing_unfinished_and_text_only_audio_keep_transcript_without_source_file() {
    use sona_core::history::HistoryImportedAudio;
    let root = tempdir().unwrap();
    let store =
        SqliteHistoryStore::with_db(root.path().into(), Database::open_in_memory().unwrap());
    let job = HistoryMutationRepository::prepare_audio(&store).unwrap();
    std::fs::write(&job.audio_absolute_path, [0; 44]).unwrap();
    for (index, mode) in [
        HistoryImportedAudio::Missing,
        HistoryImportedAudio::TextOnly,
        HistoryImportedAudio::Managed { token: job.token },
    ]
    .into_iter()
    .enumerate()
    {
        let item = HistoryMutationRepository::save_imported_file(
            &store,
            processed_import_request(Some(&format!("text-{index}")), mode),
        )
        .unwrap();
        assert_eq!(
            item.audio_status,
            if index == 1 {
                HistoryAudioStatus::Removed
            } else {
                HistoryAudioStatus::Missing
            }
        );
        assert_eq!(
            store.load_transcript(&item.id).unwrap().unwrap()[0].text,
            "Retained transcript"
        );
    }
}

#[test]
fn batch_draft_is_visible_and_completes_with_processed_audio() {
    use sona_core::history::HistoryImportedAudio;
    let root = tempdir().unwrap();
    let store =
        SqliteHistoryStore::with_db(root.path().into(), Database::open_in_memory().unwrap());
    let mut draft = processed_import_request(Some("batch-draft"), HistoryImportedAudio::TextOnly);
    draft.draft = true;
    draft.segments.clear();
    let draft_item = HistoryMutationRepository::save_imported_file(&store, draft).unwrap();
    assert_eq!(draft_item.status, HistoryItemStatus::Draft);
    assert_eq!(draft_item.draft_source, Some(HistoryDraftSource::Batch));
    assert_eq!(store.list_items().unwrap()[0].id, "batch-draft");
    HistoryMutationRepository::update_item_meta(
        &store,
        sona_core::history::mutation_repository::HistoryUpdateItemMetaRequest {
            history_id: "batch-draft".into(),
            updates: sona_core::history::mutation_repository::HistoryItemMetaPatch {
                title: Some("Renamed while processing".into()),
                icon: Some(Some("system:emby".into())),
                ..Default::default()
            },
        },
    )
    .unwrap();
    let job = HistoryMutationRepository::prepare_audio(&store).unwrap();
    write_processed_audio(&job);
    let complete = HistoryMutationRepository::save_imported_file(
        &store,
        processed_import_request(
            Some("batch-draft"),
            HistoryImportedAudio::Managed { token: job.token },
        ),
    )
    .unwrap();
    assert_eq!(complete.timestamp, draft_item.timestamp);
    assert_eq!(complete.status, HistoryItemStatus::Complete);
    assert_eq!(complete.draft_source, None);
    assert_eq!(complete.audio_status, HistoryAudioStatus::Available);
    assert_eq!(complete.title, "Renamed while processing");
    assert_eq!(complete.icon.as_deref(), Some("system:emby"));
    assert_eq!(store.get_item("batch-draft").unwrap().unwrap(), complete);
    assert_eq!(store.list_items().unwrap().len(), 1);
}

#[cfg(windows)]
#[test]
fn rename_failure_keeps_recognized_text_and_marks_audio_missing() {
    use sona_core::history::HistoryImportedAudio;
    use std::os::windows::fs::OpenOptionsExt;
    let root = tempdir().unwrap();
    let store =
        SqliteHistoryStore::with_db(root.path().into(), Database::open_in_memory().unwrap());
    let job = HistoryMutationRepository::prepare_audio(&store).unwrap();
    write_processed_audio(&job);
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(3)
        .open(&job.audio_absolute_path)
        .unwrap();
    let item = HistoryMutationRepository::save_imported_file(
        &store,
        processed_import_request(
            Some("rename-failed"),
            HistoryImportedAudio::Managed {
                token: job.token.clone(),
            },
        ),
    )
    .unwrap();
    assert_eq!(item.audio_status, HistoryAudioStatus::Missing);
    assert_eq!(
        store.load_transcript(&item.id).unwrap().unwrap()[0].text,
        "Retained transcript"
    );
    drop(held);
    HistoryMutationRepository::discard_audio(&store, &job.token).unwrap();
}

#[test]
#[ignore = "manual SQLite transcript update and snapshot timings with and without history sync"]
fn measure_history_writes() {
    use sona_core::sync::SyncScopeConfig;
    use std::time::Instant;
    for mode in ["local", "excluded", "enabled"] {
        let root = tempdir().unwrap();
        let store = SqliteHistoryStore::with_db(
            root.path().to_path_buf(),
            Database::open_in_memory().unwrap(),
        );
        store.ensure_ready().unwrap();
        insert_workspace_item(&store, "record", 1000, 4200., "Meeting", "recording");
        if mode != "local" {
            let scope = SyncScopeConfig {
                projects_and_history: mode == "enabled",
                ..Default::default()
            };
            store.get_db().unwrap().with_connection(|conn| {
                conn.execute("INSERT INTO sync_state (id, vault_id, device_id, preset, scope_json) VALUES (1, 'vault', 'device', '\"full\"', ?1)", [serde_json::to_string(&scope)?])?;
                Ok(())
            }).unwrap();
        }
        let segments: Vec<_> = (0..2000)
            .map(|idx| {
                let mut seg = segment_value(
                    &format!("seg-{idx}"),
                    "The next meeting starts at nine.",
                    idx as f64 * 2.,
                    idx as f64 * 2. + 1.5,
                );
                seg.tokens = Some(vec!["The".into(), "next".into(), "meeting".into()]);
                seg.timestamps = Some(vec![
                    seg.start as f32,
                    seg.start as f32 + 0.5,
                    seg.start as f32 + 1.,
                ]);
                seg
            })
            .collect();
        let start = Instant::now();
        store.update_transcript("record", segments.clone()).unwrap();
        let update = start.elapsed();
        let start = Instant::now();
        store
            .create_transcript_snapshot("record", TranscriptSnapshotReason::Polish, segments)
            .unwrap();
        let snapshot = start.elapsed();
        let start = Instant::now();
        for _ in 0..5 {
            assert_eq!(
                store.load_transcript("record").unwrap().unwrap().len(),
                2000
            );
        }
        println!(
            "history mode={mode} segments=2000 update={update:?} snapshot={snapshot:?} load_5x={:?}",
            start.elapsed()
        );
    }
}

#[test]
fn history_sync_skips_excluded_writes_and_seeds_retained_snapshots_on_expansion() {
    use crate::sync_repository::SqliteSyncRepository;
    use sona_core::sync::{SyncPresetV1, SyncScopeConfig};
    let root = tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let store = SqliteHistoryStore::with_environment(
        root.path().to_path_buf(),
        Arc::clone(&db),
        Arc::new(TestHistoryClock),
        Arc::new(TestHistoryIds),
    );
    store.ensure_ready().unwrap();
    insert_workspace_item(&store, "record", 1000, 10., "Meeting", "recording");
    let segments = vec![segment_value("part", "First", 0., 1.)];
    store.update_transcript("record", segments.clone()).unwrap();
    let count = |kind: &str| {
        db.with_connection(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM sync_outbox WHERE entity_kind = ?1",
                [serde_json::to_string(kind)?],
                |row| row.get::<_, i64>(0),
            )?)
        })
        .unwrap()
    };
    assert_eq!(count("transcript_segment"), 0);
    let mut scope = SyncScopeConfig::from_preset(SyncPresetV1::Content);
    scope.projects_and_history = false;
    let sync = SqliteSyncRepository::initialize_with_scope(
        Arc::clone(&db),
        Arc::new(TestHistoryClock),
        "vault",
        "device",
        SyncPresetV1::Content,
        &scope,
    )
    .unwrap();
    let edited = vec![segment_value("part", "Second", 0., 1.)];
    store.update_transcript("record", edited.clone()).unwrap();
    for index in 0..=TRANSCRIPT_SNAPSHOT_RETENTION_LIMIT {
        store
            .create_transcript_snapshot(
                "record",
                TranscriptSnapshotReason::Polish,
                vec![segment_value("part", &format!("First-{index}"), 0., 1.)],
            )
            .unwrap();
    }
    let retained = store.list_transcript_snapshots("record").unwrap();
    assert_eq!(retained.len(), TRANSCRIPT_SNAPSHOT_RETENTION_LIMIT);
    assert_eq!(sync.pending_operation_count().unwrap(), 0);
    assert_eq!(
        store.load_transcript("record").unwrap().unwrap()[0].text,
        "Second"
    );
    scope.projects_and_history = true;
    sync.update_scope_non_destructive(&scope).unwrap();
    assert_eq!(count("transcript_segment"), 2);
    assert_eq!(
        count("transcript_snapshot"),
        4 * TRANSCRIPT_SNAPSHOT_RETENTION_LIMIT as i64
    );
    sync.set_paused(true).unwrap();
    store
        .update_transcript("record", vec![segment_value("new", "Third", 0., 1.)])
        .unwrap();
    assert_eq!(count("transcript_segment"), 3); // two new fields and one tombstone
    // Force a deterministic eviction, independent of system clock resolution.
    db.with_connection(|conn| {
        conn.execute(
            "UPDATE transcript_snapshots SET created_at=0 WHERE history_id='record'",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    store
        .create_transcript_snapshot("record", TranscriptSnapshotReason::Polish, edited)
        .unwrap();
    assert_eq!(
        count("transcript_snapshot"),
        4 * TRANSCRIPT_SNAPSHOT_RETENTION_LIMIT as i64 + 1
    );
    assert_eq!(
        store.list_transcript_snapshots("record").unwrap().len(),
        TRANSCRIPT_SNAPSHOT_RETENTION_LIMIT
    );
}

#[test]
fn snapshot_deduplication_pin_baseline_protection_and_management() {
    let root = tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let store = SqliteHistoryStore::with_environment(
        root.path().to_path_buf(),
        Arc::clone(&db),
        Arc::new(TestHistoryClock),
        Arc::new(TestHistoryIds),
    );
    store.ensure_ready().unwrap();
    insert_workspace_item(&store, "record", 1000, 10., "Meeting", "recording");

    let baseline_segments = vec![segment_value("s1", "original ASR", 0., 1.)];
    let baseline = HistoryMutationRepository::create_transcript_snapshot(
        &store,
        HistoryCreateTranscriptSnapshotRequest {
            history_id: "record".to_string(),
            reason: TranscriptSnapshotReason::Polish,
            segments: baseline_segments.clone(),
            label: None,
            pinned: false,
            allow_duplicate: false,
        },
    )
    .unwrap();

    // Auto snapshot with identical content deduplicates against the latest snapshot.
    let deduped = HistoryMutationRepository::create_transcript_snapshot(
        &store,
        HistoryCreateTranscriptSnapshotRequest {
            history_id: "record".to_string(),
            reason: TranscriptSnapshotReason::Translate,
            segments: baseline_segments.clone(),
            label: None,
            pinned: false,
            allow_duplicate: false,
        },
    )
    .unwrap();
    assert_eq!(deduped.id, baseline.id);
    assert_eq!(store.list_transcript_snapshots("record").unwrap().len(), 1);

    // Explicit manual checkpoint with allow_duplicate=true succeeds with custom label & pin.
    let checkpoint = HistoryMutationRepository::create_transcript_snapshot(
        &store,
        HistoryCreateTranscriptSnapshotRequest {
            history_id: "record".to_string(),
            reason: TranscriptSnapshotReason::ManualCheckpoint,
            segments: baseline_segments.clone(),
            label: Some("Approved v1".to_string()),
            pinned: true,
            allow_duplicate: true,
        },
    )
    .unwrap();
    assert_ne!(checkpoint.id, baseline.id);
    assert_eq!(checkpoint.label.as_deref(), Some("Approved v1"));
    assert!(checkpoint.pinned);

    // Ensure earliest unpinned baseline has the smallest timestamp, then exceed retention limit.
    db.with_connection(|conn| {
        conn.execute(
            "UPDATE transcript_snapshots SET created_at = 1 WHERE history_id = 'record' AND id = ?1",
            [&baseline.id],
        )?;
        Ok(())
    })
    .unwrap();

    // Even unpinned ManualCheckpoint snapshots are protected from automatic retention eviction.
    let unpinned_manual = HistoryMutationRepository::create_transcript_snapshot(
        &store,
        HistoryCreateTranscriptSnapshotRequest {
            history_id: "record".to_string(),
            reason: TranscriptSnapshotReason::ManualCheckpoint,
            segments: vec![segment_value("s1", "manual unpinned", 0., 1.)],
            label: Some("Keep me".to_string()),
            pinned: false,
            allow_duplicate: true,
        },
    )
    .unwrap();

    for idx in 1..=(TRANSCRIPT_SNAPSHOT_RETENTION_LIMIT + 5) {
        HistoryMutationRepository::create_transcript_snapshot(
            &store,
            HistoryCreateTranscriptSnapshotRequest {
                history_id: "record".to_string(),
                reason: TranscriptSnapshotReason::Polish,
                segments: vec![segment_value("s1", &format!("edit-{idx}"), 0., 1.)],
                label: None,
                pinned: false,
                allow_duplicate: false,
            },
        )
        .unwrap();
    }

    let list = store.list_transcript_snapshots("record").unwrap();
    // 1 pinned checkpoint + 1 unpinned manual checkpoint + TRANSCRIPT_SNAPSHOT_RETENTION_LIMIT newest unpinned auto snapshots.
    assert_eq!(list.len(), TRANSCRIPT_SNAPSHOT_RETENTION_LIMIT + 2);
    assert!(list.iter().any(|s| s.id == checkpoint.id && s.pinned));
    assert!(list.iter().any(|s| s.id == unpinned_manual.id && !s.pinned));
    // Chronological order (newest first), not scrambled by pinned flag.
    assert!(list[0].created_at >= list[1].created_at);

    // Update label, then clear label & unpin without immediately evicting the unpinned snapshot.
    let updated = HistoryMutationRepository::update_transcript_snapshot_meta(
        &store,
        sona_core::history::mutation_repository::HistoryUpdateTranscriptSnapshotMetaRequest {
            history_id: "record".to_string(),
            snapshot_id: checkpoint.id.clone(),
            label: Some(Some("Renamed v1".to_string())),
            pinned: Some(true),
        },
    )
    .unwrap();
    assert_eq!(updated.label.as_deref(), Some("Renamed v1"));

    let unpinned = HistoryMutationRepository::update_transcript_snapshot_meta(
        &store,
        sona_core::history::mutation_repository::HistoryUpdateTranscriptSnapshotMetaRequest {
            history_id: "record".to_string(),
            snapshot_id: checkpoint.id.clone(),
            label: Some(None),
            pinned: Some(false),
        },
    )
    .unwrap();
    assert_eq!(unpinned.label, None);
    assert!(!unpinned.pinned);
    assert!(
        store
            .load_transcript_snapshot("record", &checkpoint.id)
            .unwrap()
            .is_some()
    );

    HistoryMutationRepository::delete_transcript_snapshot(
        &store,
        sona_core::history::mutation_repository::HistoryDeleteTranscriptSnapshotRequest {
            history_id: "record".to_string(),
            snapshot_id: checkpoint.id.clone(),
        },
    )
    .unwrap();
    assert!(
        store
            .load_transcript_snapshot("record", &checkpoint.id)
            .unwrap()
            .is_none()
    );
}

#[test]
fn first_completed_transcription_creates_protected_initial_snapshot() {
    let root = tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let store = SqliteHistoryStore::with_environment(
        root.path().to_path_buf(),
        Arc::clone(&db),
        Arc::new(TestHistoryClock),
        Arc::new(TestHistoryIds),
    );
    store.ensure_ready().unwrap();

    // 1) Live draft stays snapshot-free while draft, cleans any stray draft snapshots on finalize,
    // and creates a pinned Initial snapshot containing the finalized transcription.
    let draft = store
        .create_live_draft(HistoryCreateLiveDraftRequest {
            id: Some("live-1".to_string()),
            audio_extension: "wav".to_string(),
            project_id: None,
            icon: None,
        })
        .unwrap();
    assert!(
        store
            .list_transcript_snapshots(&draft.item.id)
            .unwrap()
            .is_empty()
    );
    // Simulate a stray draft-era snapshot before completion.
    store
        .create_transcript_snapshot(&draft.item.id, TranscriptSnapshotReason::ManualEdit, vec![])
        .unwrap();
    store
        .complete_live_draft(
            &draft.item.id,
            vec![
                segment_value("s1", "First live transcription (polished)", 0.0, 2.0),
                segment_value("s2", "Second live transcription (polished)", 2.0, 4.0),
            ],
            4.0,
            Some(vec![
                segment_value("s1", "First live transcription", 0.0, 2.0),
                segment_value("s2", "Second live transcription", 2.0, 4.0),
            ]),
        )
        .unwrap();
    let live_snapshots = store.list_transcript_snapshots(&draft.item.id).unwrap();
    assert_eq!(live_snapshots.len(), 1);
    assert_eq!(live_snapshots[0].reason, TranscriptSnapshotReason::Initial);
    assert!(live_snapshots[0].pinned);
    let loaded = store
        .load_transcript_snapshot(&draft.item.id, &live_snapshots[0].id)
        .unwrap()
        .unwrap();
    assert_eq!(loaded.segments.len(), 2);
    assert_eq!(loaded.segments[0].text, "First live transcription");
    assert_eq!(loaded.segments[1].text, "Second live transcription");
    let current_live = store.load_transcript(&draft.item.id).unwrap().unwrap();
    assert_eq!(current_live[0].text, "First live transcription (polished)");

    // 2) Direct recording save creates a pinned Initial snapshot immediately.
    let rec = store
        .save_recording(HistorySaveRecordingRequest {
            segments: vec![segment_value("r1", "Direct recording ASR", 0.0, 1.5)],
            duration: 1.5,
            project_id: None,
            audio_bytes: Some(vec![1, 2, 3]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();
    let rec_snapshots = store.list_transcript_snapshots(&rec.id).unwrap();
    assert_eq!(rec_snapshots.len(), 1);
    assert_eq!(rec_snapshots[0].reason, TranscriptSnapshotReason::Initial);
    assert!(rec_snapshots[0].pinned);

    // 3) Initial snapshot cannot be unpinned or deleted, and stays anchored at the bottom even after >50 auto snapshots.
    let initial_id = rec_snapshots[0].id.clone();
    assert!(matches!(
        HistoryMutationRepository::update_transcript_snapshot_meta(
            &store,
            sona_core::history::mutation_repository::HistoryUpdateTranscriptSnapshotMetaRequest {
                history_id: rec.id.clone(),
                snapshot_id: initial_id.clone(),
                label: None,
                pinned: Some(false),
            },
        ),
        Err(HistoryMutationError::InvalidRequest(_))
    ));
    assert!(matches!(
        HistoryMutationRepository::delete_transcript_snapshot(
            &store,
            sona_core::history::mutation_repository::HistoryDeleteTranscriptSnapshotRequest {
                history_id: rec.id.clone(),
                snapshot_id: initial_id,
            },
        ),
        Err(HistoryMutationError::InvalidRequest(_))
    ));

    for idx in 1..=(TRANSCRIPT_SNAPSHOT_RETENTION_LIMIT + 3) {
        store
            .create_transcript_snapshot(
                &rec.id,
                TranscriptSnapshotReason::Polish,
                vec![segment_value("r1", &format!("edit-{idx}"), 0.0, 1.5)],
            )
            .unwrap();
    }
    let after_edits = store.list_transcript_snapshots(&rec.id).unwrap();
    assert_eq!(after_edits.len(), TRANSCRIPT_SNAPSHOT_RETENTION_LIMIT + 1);
    assert_eq!(
        after_edits.last().unwrap().reason,
        TranscriptSnapshotReason::Initial
    );
    assert!(after_edits.last().unwrap().pinned);
}

#[test]
fn stored_segment_fast_path_matches_value_normalization_and_legacy_errors() {
    for json in [
        "[]",
        r#"[{"id":"a","text":"Hi!","start":-1.0,"end":1.25,"isFinal":false,"tokens":["Hi","!"],"timestamps":[0.123456789,0.99],"durations":[0.5,0.1],"translation":"你好"}]"#,
        r#"[{"id":"s","text":"one","start":1,"end":4,"isFinal":true,"timing":{"level":"token","source":"model","units":[{"text":"one","start":0.01,"end":5}]},"speaker":{"id":"p","label":"Pat","kind":"known","score":0.73}}]"#,
        r#"[{"text":"legacy","start":2.0},{"id":null,"text":12,"isFinal":null}]"#,
        r#"[{"text":"duplicate","text":"last","id":"id","start":0,"end":1,"isFinal":true}]"#,
    ] {
        let expected =
            normalize_history_transcript_segments(serde_json::from_str(json).unwrap()).unwrap();
        assert_eq!(decode_stored_segments(json).unwrap(), expected.segments);
    }
    assert!(matches!(
        decode_stored_segments("["),
        Err(DatabaseError::SerializationError(_))
    ));
    for json in ["{}", "[{},null]", r#"[{"timestamps":42}]"#] {
        let expected = normalize_history_transcript_segments(serde_json::from_str(json).unwrap())
            .err()
            .unwrap();
        assert!(
            matches!(decode_stored_segments(json),Err(DatabaseError::Internal(reason)) if reason == expected.to_string())
        );
    }
}

#[test]
#[ignore = "manual local transcript sync cost with unrelated entity versions"]
fn measure_history_sync_isolation() {
    use crate::sync_repository::SqliteSyncRepository;
    use sona_core::sync::SyncPresetV1;
    let root = tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let store = SqliteHistoryStore::with_environment(
        root.path().into(),
        Arc::clone(&db),
        Arc::new(TestHistoryClock),
        Arc::new(TestHistoryIds),
    );
    store.ensure_ready().unwrap();
    let _sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        Arc::new(TestHistoryClock),
        "vault",
        "device",
        SyncPresetV1::Content,
    )
    .unwrap();
    insert_workspace_item(&store, "target", 1000, 10., "Meeting", "recording");
    insert_workspace_item(&store, "long", 1000, 10., "Long", "recording");
    let short = vec![segment_value("a", "test", 0., 1.)];
    store.update_transcript("target", short.clone()).unwrap();
    for count in [0, 100_000] {
        if count > 0 {
            db.with_rw_transaction(|tx| {
                tx.execute(
                    "WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<?1)
                    INSERT INTO sync_entity_versions(entity_kind,entity_id,field_name,operation_json)
                    SELECT ?2, 'unrelated::s'||i,'text','{}' FROM seq",
                    rusqlite::params![count, serde_json::to_string(&SyncEntityKind::TranscriptSegment)?],
                )?;
                Ok(())
            }).unwrap();
        }
        let start = std::time::Instant::now();
        for _ in 0..25 {
            store.update_transcript("target", short.clone()).unwrap();
        }
        println!("unrelated={count} updates=25 elapsed={:?}", start.elapsed());
    }
    let mut long: Vec<_> = (0..2000)
        .map(|i| {
            segment_value(
                &format!("s{i}"),
                "example sentence",
                i as f64,
                i as f64 + 1.,
            )
        })
        .collect();
    let start = std::time::Instant::now();
    store.update_transcript("long", long.clone()).unwrap();
    println!("insert 2000 elapsed={:?}", start.elapsed());
    let start = std::time::Instant::now();
    for i in 0..5 {
        long[i].text.push('!');
        store.update_transcript("long", long.clone()).unwrap();
    }
    println!("single edit among 2000 x5 elapsed={:?}", start.elapsed());
}

fn history_library_fixture() -> (tempfile::TempDir, Arc<Database>) {
    let root = tempdir().unwrap();
    let db = Arc::new(Database::open(root.path()).unwrap());
    let mut segments: Vec<_> = (0..200)
        .map(|i| {
            let mut seg = segment_value(
                &format!("seg{i}"),
                "A sample meeting about speech recognition.",
                i as f64,
                i as f64 + 1.0,
            );
            seg.tokens = Some(
                "A sample meeting about speech recognition."
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect(),
            );
            seg.timestamps = Some((0..6).map(|j| i as f32 + j as f32 * 0.15).collect());
            seg
        })
        .collect();
    segments = normalize_transcript_segments(segments);
    let json = serde_json::to_string(&segments).unwrap();
    db.with_rw_transaction(|tx| {
        for i in 0..64 {
            let id = format!("h{i}");
            tx.execute("INSERT INTO history_items (id,timestamp) VALUES (?1,?2)", rusqlite::params![id,i])?;
            tx.execute("INSERT INTO history_transcripts (history_id,segments) VALUES (?1,?2)", rusqlite::params![id,json])?;
            for rev in 0..2 {
                tx.execute(
                    "INSERT INTO transcript_snapshots (history_id,id,reason,created_at,segment_count,segments)
                     VALUES (?1,?2,'polish',?3,200,?4)",
                    rusqlite::params![id, format!("rev{rev}"), rev, json],
                )?;
            }
        }
        Ok(())
    }).unwrap();
    println!(
        "histories=64 snapshots=128 segments_per_document=200 document_bytes={}",
        json.len()
    );
    (root, db)
}

fn seeded_library() -> (
    tempfile::TempDir,
    crate::sync_repository::SqliteSyncRepository,
    u64,
) {
    use crate::sync_repository::SqliteSyncRepository;
    use sona_core::sync::SyncPresetV1;
    let (root, db) = history_library_fixture();
    let start = std::time::Instant::now();
    let sync = SqliteSyncRepository::initialize(
        db,
        Arc::new(TestHistoryClock),
        "vault",
        "device",
        SyncPresetV1::Content,
    )
    .unwrap();
    println!("sync seed={:?}", start.elapsed());
    let start = std::time::Instant::now();
    let count = sync.pending_operation_count().unwrap();
    println!("pending={count} count={:?}", start.elapsed());
    assert_eq!(count, 64 * (8 + 1 + 400 + 8));
    (root, sync, count)
}

#[test]
#[ignore = "manual cold sync baseline time and process peak memory"]
fn measure_history_library_sync() {
    let (_root, _sync, _) = seeded_library();
}

#[test]
#[ignore = "manual scope change time and process peak memory with an unpublished library"]
fn measure_history_library_scope() {
    use sona_core::sync::SyncLocalRepository;
    let (_root, sync, count) = seeded_library();
    let mut scope = sync.load_runtime_state().unwrap().scope;
    scope.automation_rules = true;
    let start = std::time::Instant::now();
    sync.update_scope_non_destructive(&scope).unwrap();
    println!("expand={:?}", start.elapsed());
    assert_eq!(sync.pending_operation_count().unwrap(), count);
    scope.projects_and_history = false;
    let start = std::time::Instant::now();
    sync.update_scope_non_destructive(&scope).unwrap();
    println!("shrink={:?}", start.elapsed());
    assert_eq!(sync.pending_operation_count().unwrap(), 0);
}

#[test]
#[ignore = "manual local sync publication and checkpoint measurement, without network I/O"]
fn measure_history_library_publish() {
    use sona_core::sync::{SyncLocalRepository, SyncPublishedSegment};
    let (_root, sync, count) = seeded_library();
    let state = sync.load_runtime_state().unwrap();
    let mut read = std::time::Duration::ZERO;
    let mut write = std::time::Duration::ZERO;
    for sequence in state.next_sequence.. {
        let start = std::time::Instant::now();
        let mut operations = sync
            .load_pending_operations_for_scope(&state.scope, 256, 4 * 1024 * 1024)
            .unwrap();
        read += start.elapsed();
        if operations.is_empty() {
            break;
        }
        for operation in &mut operations {
            operation.source_sequence = sequence;
        }
        let start = std::time::Instant::now();
        sync.mark_segment_published(&SyncPublishedSegment {
            sequence,
            cipher_hash: format!("hash-{sequence}"),
            encrypted_bytes: 512,
            operations,
        })
        .unwrap();
        write += start.elapsed();
    }
    println!("outbox load={read:?} publish={write:?}");
    for _ in 0..3 {
        let start = std::time::Instant::now();
        let operations = sync.load_checkpoint_operations().unwrap();
        println!("checkpoint={:?}", start.elapsed());
        assert_eq!(operations.len() as u64, count);
    }
    let mut scope = state.scope;
    scope.projects_and_history = false;
    sync.update_scope_non_destructive(&scope).unwrap();
    let start = std::time::Instant::now();
    assert!(sync.load_checkpoint_operations().unwrap().is_empty());
    println!("excluded={:?}", start.elapsed());
}

#[test]
#[ignore = "manual backup generation time and process peak memory"]
fn measure_history_library_backup() {
    let (_root, db) = history_library_fixture();
    let start = std::time::Instant::now();
    let backup = db
        .with_rw_transaction(crate::history_store::load_history_backup_in_transaction)
        .unwrap();
    println!("backup load={:?}", start.elapsed());
    assert_eq!(backup.items.len(), 64);
    assert_eq!(backup.transcript_files.len(), 64);
    assert_eq!(backup.snapshot_files.len(), 192);
    let start = std::time::Instant::now();
    let prepared = crate::history_store::prepare_history_restore(&backup).unwrap();
    println!("backup prepare restore={:?}", start.elapsed());
    std::hint::black_box(prepared);
}

#[test]
fn backup_streams_legacy_rows_in_item_and_snapshot_order_and_rejects_invalid_documents() {
    use crate::history_store::load_history_backup_in_transaction;
    let db = Database::open_in_memory().unwrap();
    db.with_rw_transaction(|tx| {
        tx.execute_batch("INSERT INTO history_items (id,timestamp) VALUES ('z',3),('a',2),('b',2);
            INSERT INTO history_transcripts (history_id,segments) VALUES ('a','[]'),('b','[]');
            INSERT INTO history_summaries (history_id,payload) VALUES ('z','{}'),('b','{}');
            INSERT INTO transcript_snapshots (history_id,id,reason,created_at,segments) VALUES
            ('z','second','polish',1,'[]'),('z','first','polish',1,'[]'),('b','another','restore',5,'[]');")?;
        assert!(matches!(load_history_backup_in_transaction(tx), Err(DatabaseError::NotFoundError(_))));
        tx.execute("INSERT INTO history_transcripts (history_id,segments) VALUES ('z','{}')", [])?;
        assert!(matches!(load_history_backup_in_transaction(tx),Err(DatabaseError::Internal(msg)) if msg.contains("history item z")));
        tx.execute("UPDATE history_transcripts SET segments=?1 WHERE history_id='z'", [json!([{"text":"legacy"}]).to_string()])?;
        let backup=load_history_backup_in_transaction(tx)?;
        assert_eq!(backup.transcript_files[0].1.decode::<Value>().unwrap()[0]["id"], "segment-0");
        let names = |files: &[(String, sona_core::history::BackupDocument)]| files.iter().map(|(name,_)|name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&backup.transcript_files),["z.json","a.json","b.json"]);
        assert_eq!(names(&backup.summary_files),["z","b"]);
        assert_eq!(names(&backup.snapshot_files),["versions/z/index.json","versions/z/second.json","versions/z/first.json","versions/b/index.json","versions/b/another.json"]);
        Ok(())
    }).unwrap();
}

#[test]
#[ignore = "manual workspace search latency on a multi-megabyte transcript library"]
fn measure_history_workspace_search() {
    let root = tempdir().unwrap();
    let store =
        SqliteHistoryStore::with_db(root.path().to_owned(), Database::open_in_memory().unwrap());
    store.ensure_ready().unwrap();
    let plain = "A meeting with  multiple speakers about speech recognition. ".repeat(250);
    let mixed = "语音识别。 Sona， speech recognition and multilingual text. ".repeat(250);
    store
        .get_db()
        .unwrap()
        .with_rw_transaction(|tx| {
            let mut insert = tx.prepare(
                "INSERT INTO history_items(id,timestamp,title,preview_text,search_content)
             VALUES(?1,?2,'Meeting','Speech',?3)",
            )?;
            for i in 0..256 {
                let text = if i % 2 == 0 { &plain } else { &mixed };
                let suffix = if i % 16 == 0 { " ＡＢＣ marker" } else { "" };
                insert.execute(rusqlite::params![
                    format!("h{i}"),
                    i,
                    format!("{text}{suffix}")
                ])?;
            }
            Ok(())
        })
        .unwrap();
    for (query, count) in [
        ("not present", 0),
        ("abc marker", 16),
        ("recognition", 256),
        ("speech", 256),
    ] {
        let start = std::time::Instant::now();
        let result = store
            .query_workspace(HistoryWorkspaceQueryRequest {
                scope: HistoryWorkspaceScope::All,
                query: query.to_string(),
                filter_type: HistoryWorkspaceFilterType::All,
                date_filter: HistoryWorkspaceDateFilter::All,
                sort_order: HistoryWorkspaceSortOrder::Newest,
                limit: 20,
                offset: 0,
            })
            .unwrap();
        println!("{query} {count} elapsed={:?}", start.elapsed());
        assert_eq!(result.filtered_item_count, count);
        assert_eq!(result.filtered_items.len(), count.min(20));
        assert!(result.search_match_by_item_id.values().all(Option::is_some));
    }
}
