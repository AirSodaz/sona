use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use sona_core::history::mutation_repository::{
    HistoryCreateTranscriptSnapshotRequest, HistoryDeleteItemsRequest, HistoryMutationRepository,
    HistoryTrashItemsRequest,
};
use sona_core::history::query_repository::HistoryQueryRepository;
use sona_core::history::{
    HistoryCreateLiveDraftRequest, HistoryIdGenerator, HistorySaveRecordingRequest,
    HistoryWorkspaceDateFilter, HistoryWorkspaceFilterType, HistoryWorkspaceQueryRequest,
    HistoryWorkspaceQueryResult, HistoryWorkspaceScope, HistoryWorkspaceSortOrder,
    TranscriptSnapshotReason,
};
use sona_core::ports::time::{ClockError, ClockPort};
use sona_core::project::ProjectCreateInput;
use sona_core::project::ports::{ProjectIdGenerator, ProjectRepository};
use sona_core::sync::{SyncLocalRepository, SyncPresetV1};
use sona_core::transcription::transcript::TranscriptSegment;
use sona_sqlite::{Database, SqliteHistoryStore, SqliteProjectAdapter, SqliteSyncRepository};

struct TestClock;

impl ClockPort for TestClock {
    fn now_ms(&self) -> Result<u64, ClockError> {
        Ok(1_700_000_000_000)
    }
}

struct TestIds;

impl HistoryIdGenerator for TestIds {
    fn generate_id(&self) -> String {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        format!("history-test-{}", NEXT_ID.fetch_add(1, Ordering::Relaxed))
    }
}

fn history_store(root: &std::path::Path, db: Arc<Database>) -> SqliteHistoryStore {
    SqliteHistoryStore::with_environment(
        root.to_path_buf(),
        db,
        Arc::new(TestClock),
        Arc::new(TestIds),
    )
}

struct FixedProjectId(String);

impl ProjectIdGenerator for FixedProjectId {
    fn generate_id(&self) -> String {
        self.0.clone()
    }
}

fn seed_project(db: Arc<Database>, id: &str) -> SqliteProjectAdapter {
    let adapter = SqliteProjectAdapter::new(
        db,
        Arc::new(FixedProjectId(id.to_string())),
        Arc::new(TestClock),
    );
    adapter
        .create_project(ProjectCreateInput {
            name: id.to_string(),
            description: None,
            icon: Some("folder".to_string()),
            color: Some("#2563EB".to_string()),
            pipeline: None,
        })
        .unwrap();
    adapter
}

fn segment(text: &str) -> TranscriptSegment {
    TranscriptSegment {
        id: format!("segment-{text}"),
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

fn query(store: &SqliteHistoryStore, scope: HistoryWorkspaceScope) -> HistoryWorkspaceQueryResult {
    HistoryQueryRepository::query_workspace(
        store,
        HistoryWorkspaceQueryRequest {
            scope,
            query: String::new(),
            filter_type: HistoryWorkspaceFilterType::All,
            date_filter: HistoryWorkspaceDateFilter::All,
            sort_order: HistoryWorkspaceSortOrder::Newest,
            limit: 200,
            offset: 0,
        },
    )
    .unwrap()
}

#[test]
fn project_scopes_and_trash_lifecycle_preserve_then_purge_children_and_audio() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(root.path()).unwrap());
    seed_project(Arc::clone(&db), "tag-priority");
    seed_project(Arc::clone(&db), "tag-secondary");
    let store = history_store(root.path(), Arc::clone(&db));

    let tagged = HistoryMutationRepository::save_recording(
        &store,
        HistorySaveRecordingRequest {
            segments: vec![segment("tagged")],
            duration: 1.0,
            project_id: Some("tag-secondary".to_string()),
            audio_bytes: Some(vec![1, 2, 3, 4]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        },
    )
    .unwrap();
    HistoryMutationRepository::create_transcript_snapshot(
        &store,
        HistoryCreateTranscriptSnapshotRequest {
            history_id: tagged.id.clone(),
            reason: TranscriptSnapshotReason::Polish,
            segments: vec![segment("snapshot")],
            label: None,
            pinned: false,
            allow_duplicate: false,
        },
    )
    .unwrap();
    HistoryMutationRepository::save_recording(
        &store,
        HistorySaveRecordingRequest {
            segments: vec![segment("untagged")],
            duration: 2.0,
            project_id: None,
            audio_bytes: Some(vec![5, 6]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        },
    )
    .unwrap();

    let all = query(&store, HistoryWorkspaceScope::All);
    assert_eq!(all.filtered_item_count, 2);
    assert_eq!(all.item_counts.inbox, 1);
    assert_eq!(all.item_counts.trash, 0);
    assert_eq!(all.item_counts.by_project_id["tag-secondary"], 1);
    let reloaded = all
        .filtered_items
        .iter()
        .find(|item| item.id == tagged.id)
        .unwrap();
    assert_eq!(reloaded.project_id.as_deref(), Some("tag-secondary"));
    assert_eq!(
        query(&store, HistoryWorkspaceScope::Inbox).filtered_item_count,
        1
    );
    assert_eq!(
        query(
            &store,
            HistoryWorkspaceScope::Project {
                project_id: "tag-secondary".to_string(),
            },
        )
        .filtered_item_count,
        1
    );
    let audio_path = root.path().join("history").join(&tagged.audio_path);
    assert!(audio_path.is_file());
    HistoryMutationRepository::trash_items(
        &store,
        HistoryTrashItemsRequest {
            ids: vec![tagged.id.clone()],
            deleted_at: 900,
        },
    )
    .unwrap();

    assert_eq!(
        query(&store, HistoryWorkspaceScope::All).filtered_item_count,
        1
    );
    let trash = query(&store, HistoryWorkspaceScope::Trash);
    assert_eq!(trash.filtered_item_count, 1);
    assert_eq!(trash.filtered_items[0].deleted_at, Some(900));
    assert_eq!(
        trash.filtered_items[0].project_id.as_deref(),
        Some("tag-secondary")
    );
    assert!(audio_path.is_file());
    assert_eq!(
        HistoryQueryRepository::load_transcript(&store, &tagged.id)
            .unwrap()
            .unwrap()[0]
            .text,
        "tagged"
    );
    assert_eq!(
        HistoryQueryRepository::list_transcript_snapshots(&store, &tagged.id)
            .unwrap()
            .len(),
        2
    );

    HistoryMutationRepository::restore_items(
        &store,
        HistoryDeleteItemsRequest {
            ids: vec![tagged.id.clone()],
        },
    )
    .unwrap();
    let restored = query(
        &store,
        HistoryWorkspaceScope::Project {
            project_id: "tag-secondary".to_string(),
        },
    );
    assert_eq!(restored.filtered_item_count, 1);
    assert_eq!(restored.filtered_items[0].deleted_at, None);

    HistoryMutationRepository::trash_items(
        &store,
        HistoryTrashItemsRequest {
            ids: vec![tagged.id.clone()],
            deleted_at: 901,
        },
    )
    .unwrap();
    HistoryMutationRepository::purge_items(
        &store,
        HistoryDeleteItemsRequest {
            ids: vec![tagged.id.clone()],
        },
    )
    .unwrap();

    assert_eq!(
        query(&store, HistoryWorkspaceScope::Trash).filtered_item_count,
        0
    );
    assert!(!audio_path.exists());
    let (transcript_count, snapshot_count) = db
        .with_read_connection(|connection| {
            let transcript_count = connection.query_row(
                "SELECT COUNT(*) FROM history_transcripts WHERE history_id = ?1",
                [&tagged.id],
                |row| row.get::<_, i64>(0),
            )?;
            let snapshot_count = connection.query_row(
                "SELECT COUNT(*) FROM transcript_snapshots WHERE history_id = ?1",
                [&tagged.id],
                |row| row.get::<_, i64>(0),
            )?;
            Ok((transcript_count, snapshot_count))
        })
        .unwrap();
    assert_eq!(transcript_count, 0);
    assert_eq!(snapshot_count, 0);
}

#[test]
fn purging_items_removes_both_live_drafts_and_active_history_and_audio() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(root.path()).unwrap());
    let store = history_store(root.path(), db);
    let draft = HistoryMutationRepository::create_live_draft(
        &store,
        HistoryCreateLiveDraftRequest {
            id: Some("live-draft".to_string()),
            audio_extension: "wav".to_string(),
            project_id: None,
            icon: None,
        },
    )
    .unwrap();
    std::fs::write(&draft.audio_absolute_path, [1, 2, 3]).unwrap();
    let active = HistoryMutationRepository::save_recording(
        &store,
        HistorySaveRecordingRequest {
            segments: vec![segment("active")],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![4, 5, 6]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        },
    )
    .unwrap();
    let active_audio_path = root.path().join("history").join(&active.audio_path);
    assert!(active_audio_path.is_file());

    HistoryMutationRepository::purge_items(
        &store,
        HistoryDeleteItemsRequest {
            ids: vec![draft.item.id.clone(), active.id.clone()],
        },
    )
    .unwrap();

    assert!(!std::path::Path::new(&draft.audio_absolute_path).exists());
    assert!(!active_audio_path.exists());
    let all = query(&store, HistoryWorkspaceScope::All);
    assert_eq!(all.filtered_item_count, 0);
}

#[test]
fn direct_purge_of_active_item_without_trashing_deletes_record_and_audio() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(root.path()).unwrap());
    let store = history_store(root.path(), db);
    let active = HistoryMutationRepository::save_recording(
        &store,
        HistorySaveRecordingRequest {
            segments: vec![segment("active direct delete")],
            duration: 2.0,
            project_id: None,
            audio_bytes: Some(vec![1, 2, 3, 4]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        },
    )
    .unwrap();
    let active_audio_path = root.path().join("history").join(&active.audio_path);
    assert!(active_audio_path.is_file());
    assert_eq!(active.deleted_at, None);

    // Directly purge without moving to trash first
    HistoryMutationRepository::purge_items(
        &store,
        HistoryDeleteItemsRequest {
            ids: vec![active.id.clone()],
        },
    )
    .unwrap();

    assert!(!active_audio_path.exists());
    let all = query(&store, HistoryWorkspaceScope::All);
    assert_eq!(all.filtered_item_count, 0);
}

#[test]
fn trashing_unknown_or_already_trashed_items_does_not_enqueue_sync() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(root.path()).unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        Arc::new(TestClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    let store = history_store(root.path(), db);
    let item = HistoryMutationRepository::save_recording(
        &store,
        HistorySaveRecordingRequest {
            segments: vec![segment("sync")],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![1]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        },
    )
    .unwrap();
    let pending_count = || {
        sync.load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
            .unwrap()
            .len()
    };

    let before_unknown = pending_count();
    HistoryMutationRepository::trash_items(
        &store,
        HistoryTrashItemsRequest {
            ids: vec!["missing".to_string()],
            deleted_at: 500,
        },
    )
    .unwrap();
    assert_eq!(pending_count(), before_unknown);

    HistoryMutationRepository::trash_items(
        &store,
        HistoryTrashItemsRequest {
            ids: vec![item.id.clone()],
            deleted_at: 501,
        },
    )
    .unwrap();
    let after_first_trash = pending_count();
    HistoryMutationRepository::trash_items(
        &store,
        HistoryTrashItemsRequest {
            ids: vec![item.id],
            deleted_at: 502,
        },
    )
    .unwrap();
    assert_eq!(pending_count(), after_first_trash);
}

#[test]
fn restoring_unknown_or_active_items_does_not_enqueue_sync() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(root.path()).unwrap());
    let sync = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        Arc::new(TestClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Standard,
    )
    .unwrap();
    let store = history_store(root.path(), db);
    let item = HistoryMutationRepository::save_recording(
        &store,
        HistorySaveRecordingRequest {
            segments: vec![segment("active-sync")],
            duration: 1.0,
            project_id: None,
            audio_bytes: Some(vec![1]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        },
    )
    .unwrap();
    let pending_count = || {
        sync.load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
            .unwrap()
            .len()
    };

    let before_restore = pending_count();
    HistoryMutationRepository::restore_items(
        &store,
        HistoryDeleteItemsRequest {
            ids: vec!["missing".to_string(), item.id],
        },
    )
    .unwrap();

    assert_eq!(pending_count(), before_restore);
}

#[test]
fn deleting_project_keeps_history_and_moves_items_to_inbox() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(root.path()).unwrap());
    let tags = seed_project(Arc::clone(&db), "tag-a");
    seed_project(Arc::clone(&db), "tag-b");
    let store = history_store(root.path(), db);
    let item = HistoryMutationRepository::save_recording(
        &store,
        HistorySaveRecordingRequest {
            segments: vec![segment("kept")],
            duration: 1.0,
            project_id: Some("tag-a".to_string()),
            audio_bytes: Some(vec![1]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        },
    )
    .unwrap();

    tags.delete_project("tag-a").unwrap();
    let after_first_delete = query(&store, HistoryWorkspaceScope::All);
    assert_eq!(after_first_delete.filtered_item_count, 1);
    assert_eq!(after_first_delete.filtered_items[0].project_id, None);
    tags.delete_project("tag-b").unwrap();
    let inbox = query(&store, HistoryWorkspaceScope::Inbox);
    assert_eq!(inbox.filtered_item_count, 1);
    assert_eq!(inbox.filtered_items[0].id, item.id);
    assert_eq!(inbox.filtered_items[0].project_id, None);
}
