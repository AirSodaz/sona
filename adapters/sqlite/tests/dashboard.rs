use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::NaiveDate;
use serde_json::json;
use sha2::{Digest, Sha256};
use sona_application::dashboard::DashboardSnapshotTime;
use sona_core::dashboard::DashboardError;
use sona_core::history::mutation_repository::HistoryMutationRepository;
use sona_core::history::query_repository::HistoryQueryRepository;
use sona_core::history::{HistoryIdGenerator, HistorySaveRecordingRequest};
use sona_core::history_store::HistoryStore;
use sona_core::llm::usage::{LlmUsageCategory, TokenUsage, UsageRecord};
use sona_core::ports::time::{ClockError, ClockPort};
use sona_core::project::ProjectCreateInput;
use sona_core::project::ports::{ProjectIdGenerator, ProjectRepository};
use sona_sqlite::llm_usage::{read_stats, record_usage};
use sona_sqlite::{
    Database, SqliteHistoryStore, SqliteProjectAdapter, create_dashboard_service,
    load_dashboard_snapshot,
};

struct HistoryClock;

impl ClockPort for HistoryClock {
    fn now_ms(&self) -> Result<u64, ClockError> {
        Ok(1_700_000_000_000)
    }
}

struct HistoryIds;

impl HistoryIdGenerator for HistoryIds {
    fn generate_id(&self) -> String {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        format!(
            "dashboard-history-{}",
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        )
    }
}

fn history_store(path: &Path, database: Arc<Database>) -> SqliteHistoryStore {
    SqliteHistoryStore::with_environment(
        path.to_path_buf(),
        database,
        Arc::new(HistoryClock),
        Arc::new(HistoryIds),
    )
}

struct ProjectId;

impl ProjectIdGenerator for ProjectId {
    fn generate_id(&self) -> String {
        "project-dashboard".to_string()
    }
}

fn snapshot_time() -> DashboardSnapshotTime {
    DashboardSnapshotTime {
        generated_at: "2026-07-13T08:00:00.000Z".to_string(),
        today: NaiveDate::from_ymd_opt(2026, 7, 13).unwrap(),
        local_utc_offset_seconds: 0,
    }
}

fn file_hashes(root: &Path) -> BTreeMap<PathBuf, String> {
    fn visit(root: &Path, current: &Path, files: &mut BTreeMap<PathBuf, String>) {
        let mut entries = fs::read_dir(current)
            .unwrap()
            .map(|entry| entry.unwrap())
            .collect::<Vec<_>>();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                visit(root, &path, files);
            } else {
                let relative = path.strip_prefix(root).unwrap().to_path_buf();
                let digest = Sha256::digest(fs::read(&path).unwrap());
                files.insert(relative, hex::encode(digest));
            }
        }
    }

    let mut files = BTreeMap::new();
    visit(root, root, &mut files);
    files
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
}

#[test]
fn read_only_snapshot_includes_analytics_usage() {
    let dir = tempfile::tempdir().unwrap();
    let writer = Database::open(dir.path()).unwrap();
    record_usage(
        &writer,
        &UsageRecord {
            occurred_at: "2026-07-13T07:00:00Z".to_string(),
            provider: "test-provider".to_string(),
            category: LlmUsageCategory::Summary,
            usage: Some(TokenUsage {
                prompt_tokens: 20,
                completion_tokens: 5,
                total_tokens: 25,
                ..TokenUsage::default()
            }),
            project_id: None,
        },
    )
    .unwrap();

    let read_only = Database::open_read_only_with_analytics(dir.path()).unwrap();
    let stats = read_stats(&read_only).unwrap();

    assert_eq!(stats.totals.total_tokens, 25);
    drop(writer);
}

#[test]
fn read_only_dashboard_composes_all_ports_without_mutating_active_wal() {
    let dir = tempfile::tempdir().unwrap();
    let writer = Arc::new(Database::open(dir.path()).unwrap());
    let history = history_store(dir.path(), Arc::clone(&writer));
    history.ensure_ready().unwrap();
    let projects = SqliteProjectAdapter::new(
        Arc::clone(&writer),
        Arc::new(ProjectId),
        Arc::new(HistoryClock),
    );
    projects
        .create_project(ProjectCreateInput {
            name: "Dashboard".to_string(),
            description: None,
            icon: None,
            color: None,
            pipeline: None,
        })
        .unwrap();

    let unicode_text = "你好, dashboard 🌍";
    history
        .save_recording(HistorySaveRecordingRequest {
            segments: serde_json::from_value(json!([{
                "id": "segment-identified",
                "text": unicode_text,
                "start": 0.0,
                "end": 2.5,
                "isFinal": true,
                "speaker": {
                    "id": "speaker-alice",
                    "label": "Alice",
                    "kind": "identified",
                    "score": 0.95
                }
            }]))
            .unwrap(),
            duration: 2.5,
            project_id: Some("project-dashboard".to_string()),
            audio_bytes: Some(vec![1, 2, 3]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();
    history
        .save_recording(HistorySaveRecordingRequest {
            segments: serde_json::from_value(json!([{
                "id": "segment-anonymous",
                "text": "plain",
                "start": 0.0,
                "end": 1.5,
                "isFinal": true,
                "speaker": {
                    "id": "speaker-1",
                    "label": "Speaker 1",
                    "kind": "anonymous",
                    "score": null
                }
            }]))
            .unwrap(),
            duration: 1.5,
            project_id: None,
            audio_bytes: Some(vec![4, 5]),
            native_audio_path: None,
            audio_extension: Some("wav".to_string()),
        })
        .unwrap();
    record_usage(
        writer.as_ref(),
        &UsageRecord {
            occurred_at: "2026-07-13T07:00:00Z".to_string(),
            provider: "test-provider".to_string(),
            category: LlmUsageCategory::Summary,
            usage: Some(TokenUsage {
                prompt_tokens: 20,
                completion_tokens: 5,
                total_tokens: 25,
                ..TokenUsage::default()
            }),
            project_id: None,
        },
    )
    .unwrap();

    let writer_items = HistoryQueryRepository::list_items(&history).unwrap();
    assert_eq!(
        writer_items
            .iter()
            .filter(|item| item.project_id.is_some())
            .count(),
        1
    );

    assert!(dir.path().join("sona.db-wal").is_file());
    assert!(dir.path().join("sona.db-shm").is_file());
    assert!(dir.path().join("sona-analytics.db-wal").is_file());
    assert!(dir.path().join("sona-analytics.db-shm").is_file());
    let before = file_hashes(dir.path());

    let read_only = Arc::new(Database::open_read_only_with_analytics(dir.path()).unwrap());
    let read_only_history = history_store(dir.path(), Arc::clone(&read_only));
    let read_only_items = HistoryQueryRepository::list_items(&read_only_history).unwrap();
    assert_eq!(
        read_only_items
            .iter()
            .filter(|item| item.project_id.is_some())
            .count(),
        1
    );
    let service = create_dashboard_service(dir.path().to_path_buf(), read_only);
    let runtime = runtime();
    let shallow = runtime
        .block_on(service.build_snapshot_at(false, snapshot_time()))
        .unwrap();
    let deep = runtime
        .block_on(load_dashboard_snapshot(
            dir.path().to_path_buf(),
            true,
            snapshot_time(),
        ))
        .unwrap();

    assert_eq!(shallow.generated_at, "2026-07-13T08:00:00.000Z");
    assert_eq!(shallow.content.overview.item_count, 2);
    assert_eq!(shallow.content.overview.project_count, 1);
    assert_eq!(shallow.content.overview.total_duration_seconds, 4.0);
    assert_eq!(shallow.content.overview.unassigned_count, 1);
    assert_eq!(shallow.content.overview.assigned_count, 1);
    assert_eq!(shallow.llm_usage.totals.total_tokens, 25);
    assert!(!shallow.content.overview.is_deep_loaded);
    assert!(shallow.content.speakers.is_none());

    assert!(deep.content.overview.is_deep_loaded);
    assert_eq!(
        deep.content.overview.transcript_character_count,
        Some((unicode_text.encode_utf16().count() + "plain".len()) as u64)
    );
    let speakers = deep.content.speakers.unwrap();
    assert_eq!(speakers.identified_speaker_count, 1);
    assert_eq!(speakers.anonymous_speaker_slot_count, 1);
    assert_eq!(speakers.speaker_tagged_segment_count, 2);
    assert_eq!(speakers.top_identified_speakers[0].label, "Alice");

    assert_eq!(file_hashes(dir.path()), before);
    drop(writer);
}

#[test]
fn lazy_dashboard_entrypoint_rejects_future_schema() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path()).unwrap();
    db.with_write_connection(|connection| {
        connection.execute("INSERT INTO schema_version (version) VALUES (99)", [])?;
        Ok(())
    })
    .unwrap();
    drop(db);

    let error = runtime()
        .block_on(load_dashboard_snapshot(
            dir.path().to_path_buf(),
            false,
            snapshot_time(),
        ))
        .unwrap_err();

    assert!(matches!(
        error,
        DashboardError::Internal(reason) if reason.contains("99")
    ));
}

#[test]
fn lazy_dashboard_entrypoint_rejects_missing_directory_without_creating_it() {
    let root = tempfile::tempdir().unwrap();
    let missing = root.path().join("missing");

    let error = runtime()
        .block_on(load_dashboard_snapshot(
            missing.clone(),
            false,
            snapshot_time(),
        ))
        .unwrap_err();

    assert!(matches!(error, DashboardError::Internal(_)));
    assert!(!missing.exists());
}

#[test]
fn range_dashboard_usage_reads_extended_tokens_and_filters_window() {
    use sona_core::dashboard::models::DashboardTimeRange;
    use sona_sqlite::llm_usage::read_dashboard_stats_for_range;

    let dir = tempfile::tempdir().unwrap();
    let writer = Database::open(dir.path()).unwrap();
    writer
        .with_write_connection(|conn| {
            conn.execute(
                "INSERT INTO projects (id, name, created_at, updated_at) VALUES ('proj-alpha', 'Alpha', 0, 0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();

    // Recent call (within 7d of 2026-07-13) with cached/reasoning tokens
    record_usage(
        &writer,
        &UsageRecord {
            occurred_at: "2026-07-12T23:30:00Z".to_string(),
            provider: "open_ai".to_string(),
            category: LlmUsageCategory::Summary,
            usage: Some(TokenUsage {
                prompt_tokens: 100,
                completion_tokens: 40,
                total_tokens: 140,
                cached_input_tokens: 60,
                cache_creation_input_tokens: 10,
                reasoning_tokens: 20,
            }),
            project_id: Some("proj-alpha".to_string()),
        },
    )
    .unwrap();

    // Older call (outside 7d, inside 30d)
    record_usage(
        &writer,
        &UsageRecord {
            occurred_at: "2026-06-25T10:00:00Z".to_string(),
            provider: "anthropic".to_string(),
            category: LlmUsageCategory::Polish,
            usage: Some(TokenUsage {
                prompt_tokens: 50,
                completion_tokens: 10,
                total_tokens: 60,
                cached_input_tokens: 0,
                cache_creation_input_tokens: 0,
                reasoning_tokens: 5,
            }),
            project_id: None,
        },
    )
    .unwrap();

    let today = NaiveDate::from_ymd_opt(2026, 7, 13).unwrap();

    // In UTC, 2026-07-12T23:30Z is 2026-07-12; in UTC+8 it is 2026-07-13.
    let week_utc =
        read_dashboard_stats_for_range(&writer, DashboardTimeRange::Days7, today, 0).unwrap();
    assert_eq!(week_utc.total_llm_call_count, 2);
    assert_eq!(week_utc.llm_usage.totals.call_count, 1);
    assert_eq!(week_utc.llm_usage.totals.total_tokens, 140);
    assert_eq!(week_utc.extended_tokens.cached_input_tokens, 60);
    assert_eq!(week_utc.extended_tokens.cache_creation_input_tokens, 10);
    assert_eq!(week_utc.extended_tokens.reasoning_tokens, 20);
    assert!((week_utc.extended_tokens.avg_tokens_per_call - 140.0).abs() < 1e-6);
    assert_eq!(week_utc.llm_usage.recent_daily.len(), 7);
    assert_eq!(
        week_utc
            .llm_usage
            .recent_daily
            .iter()
            .find(|p| p.stats.call_count == 1)
            .map(|p| p.date.as_str()),
        Some("2026-07-12")
    );

    let week_plus8 =
        read_dashboard_stats_for_range(&writer, DashboardTimeRange::Days7, today, 8 * 3600)
            .unwrap();
    assert_eq!(
        week_plus8
            .llm_usage
            .recent_daily
            .iter()
            .find(|p| p.stats.call_count == 1)
            .map(|p| p.date.as_str()),
        Some("2026-07-13")
    );
    assert_eq!(
        week_plus8.llm_usage.last_updated_display.as_deref(),
        Some("2026-07-13")
    );

    let month =
        read_dashboard_stats_for_range(&writer, DashboardTimeRange::Days30, today, 0).unwrap();
    assert_eq!(month.llm_usage.totals.call_count, 2);
    assert_eq!(month.llm_usage.totals.total_tokens, 200);
    assert_eq!(month.extended_tokens.reasoning_tokens, 25);
    assert!((month.extended_tokens.avg_tokens_per_call - 100.0).abs() < 1e-6);
    assert_eq!(month.llm_usage.recent_daily.len(), 30);

    // Add a connection_test row (project_id: None) and confirm Inbox includes it so All == Projects + Inbox
    record_usage(
        &writer,
        &UsageRecord {
            occurred_at: "2026-07-12T12:00:00Z".to_string(),
            provider: "open_ai".to_string(),
            category: LlmUsageCategory::ConnectionTest,
            usage: Some(TokenUsage {
                prompt_tokens: 5,
                completion_tokens: 5,
                total_tokens: 10,
                ..TokenUsage::default()
            }),
            project_id: None,
        },
    )
    .unwrap();

    use sona_core::dashboard::models::DashboardProjectScope;
    use sona_sqlite::llm_usage::read_dashboard_stats_for_range_and_scope;

    let all_scoped = read_dashboard_stats_for_range_and_scope(
        &writer,
        DashboardTimeRange::Days30,
        &DashboardProjectScope::All,
        today,
        0,
    )
    .unwrap();
    assert_eq!(all_scoped.llm_usage.totals.call_count, 3);
    assert_eq!(all_scoped.llm_usage.totals.total_tokens, 210);

    let proj_scoped = read_dashboard_stats_for_range_and_scope(
        &writer,
        DashboardTimeRange::Days30,
        &DashboardProjectScope::Project {
            project_id: "proj-alpha".to_string(),
        },
        today,
        0,
    )
    .unwrap();
    assert_eq!(proj_scoped.llm_usage.totals.call_count, 1);
    assert_eq!(proj_scoped.llm_usage.totals.total_tokens, 140);
    assert_eq!(proj_scoped.extended_tokens.cached_input_tokens, 60);
    assert_eq!(
        proj_scoped.llm_usage.started_at.as_deref(),
        Some("2026-07-12T23:30:00Z")
    );
    assert_eq!(
        proj_scoped.llm_usage.last_updated_at.as_deref(),
        Some("2026-07-12T23:30:00Z")
    );

    let inbox_scoped = read_dashboard_stats_for_range_and_scope(
        &writer,
        DashboardTimeRange::Days30,
        &DashboardProjectScope::Inbox,
        today,
        0,
    )
    .unwrap();
    assert_eq!(inbox_scoped.llm_usage.totals.call_count, 2);
    assert_eq!(inbox_scoped.llm_usage.totals.total_tokens, 70);
    assert_eq!(inbox_scoped.extended_tokens.reasoning_tokens, 5);
    assert_eq!(
        inbox_scoped.llm_usage.started_at.as_deref(),
        Some("2026-06-25T10:00:00Z")
    );
    assert_eq!(
        inbox_scoped.llm_usage.last_updated_at.as_deref(),
        Some("2026-07-12T12:00:00Z")
    );
    assert_eq!(
        all_scoped.llm_usage.totals.call_count,
        proj_scoped.llm_usage.totals.call_count + inbox_scoped.llm_usage.totals.call_count
    );
    assert_eq!(
        all_scoped.llm_usage.totals.total_tokens,
        proj_scoped.llm_usage.totals.total_tokens + inbox_scoped.llm_usage.totals.total_tokens
    );
    assert_eq!(all_scoped.total_llm_call_count, 3);
    assert_eq!(proj_scoped.total_llm_call_count, 3);
    assert_eq!(inbox_scoped.total_llm_call_count, 3);
    assert_eq!(
        all_scoped.extended_tokens.cached_input_tokens,
        proj_scoped.extended_tokens.cached_input_tokens
            + inbox_scoped.extended_tokens.cached_input_tokens
    );
    assert_eq!(
        all_scoped.extended_tokens.cache_creation_input_tokens,
        proj_scoped.extended_tokens.cache_creation_input_tokens
            + inbox_scoped.extended_tokens.cache_creation_input_tokens
    );
    assert_eq!(
        all_scoped.extended_tokens.reasoning_tokens,
        proj_scoped.extended_tokens.reasoning_tokens
            + inbox_scoped.extended_tokens.reasoning_tokens
    );
    assert!(
        inbox_scoped
            .llm_usage
            .by_category
            .iter()
            .any(|item| item.key == "connection_test")
    );
}

#[test]
fn scoped_dashboard_usage_normalizes_blank_project_ids_into_inbox_and_partitions_all() {
    use sona_core::dashboard::models::{DashboardProjectScope, DashboardTimeRange};
    use sona_sqlite::llm_usage::read_dashboard_stats_for_range_and_scope;

    let dir = tempfile::tempdir().unwrap();
    let writer = Database::open(dir.path()).unwrap();
    writer
        .with_write_connection(|conn| {
            conn.execute(
                "INSERT INTO projects (id, name, created_at, updated_at) VALUES ('proj-a', 'Project A', 0, 0), ('proj-b', 'Project B', 0, 0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();

    let insert_raw_row = |occurred_at: &str,
                          provider: &str,
                          category: &str,
                          prompt: i64,
                          completion: i64,
                          total: i64,
                          cached_input: i64,
                          cache_creation: i64,
                          reasoning: i64,
                          project_id: Option<&str>| {
        writer
            .with_write_connection(|conn| {
                conn.execute(
                    "INSERT INTO analytics.llm_usage (
                        occurred_at, provider, category, prompt_tokens, completion_tokens,
                        total_tokens, cached_input_tokens, cache_creation_input_tokens,
                        reasoning_tokens, project_id
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    rusqlite::params![
                        occurred_at,
                        provider,
                        category,
                        prompt,
                        completion,
                        total,
                        cached_input,
                        cache_creation,
                        reasoning,
                        project_id,
                    ],
                )?;
                Ok(())
            })
            .unwrap();
    };

    // Named projects (including padded project_id stored directly in SQLite).
    insert_raw_row(
        "2026-07-10T10:00:00Z",
        "open_ai",
        "summary",
        20,
        10,
        30,
        4,
        2,
        3,
        Some("proj-a"),
    );
    insert_raw_row(
        "2026-07-11T08:00:00Z",
        "open_ai",
        "polish",
        10,
        5,
        15,
        2,
        1,
        1,
        Some("  proj-a  "),
    );
    insert_raw_row(
        "2026-07-12T10:00:00Z",
        "anthropic",
        "translation",
        12,
        8,
        20,
        1,
        0,
        1,
        Some("proj-b"),
    );

    // Pre-upgrade / unassigned rows: NULL, empty string, whitespace-only (in-window & out-of-window).
    insert_raw_row(
        "2026-05-01T00:00:00Z",
        "open_ai",
        "generic",
        7,
        3,
        10,
        0,
        0,
        0,
        Some(""),
    );
    insert_raw_row(
        "2026-06-20T09:00:00Z",
        "open_ai",
        "connection_test",
        5,
        5,
        10,
        0,
        0,
        0,
        None,
    );
    insert_raw_row(
        "2026-07-10T12:00:00Z",
        "open_ai",
        "generic",
        6,
        4,
        10,
        5,
        1,
        2,
        Some(""),
    );
    // Extended-only row (reasoning_tokens = 2, core prompt/completion/total = 0) intentionally
    // remains in calls_without_usage so avg_tokens_per_call is not diluted by total_tokens = 0.
    insert_raw_row(
        "2026-07-13T01:00:00Z",
        "anthropic",
        "title_generation",
        0,
        0,
        0,
        0,
        0,
        2,
        Some("   "),
    );

    let today = NaiveDate::from_ymd_opt(2026, 7, 13).unwrap();
    let all = read_dashboard_stats_for_range_and_scope(
        &writer,
        DashboardTimeRange::Days30,
        &DashboardProjectScope::All,
        today,
        0,
    )
    .unwrap();
    let inbox = read_dashboard_stats_for_range_and_scope(
        &writer,
        DashboardTimeRange::Days30,
        &DashboardProjectScope::Inbox,
        today,
        0,
    )
    .unwrap();
    let proj_a = read_dashboard_stats_for_range_and_scope(
        &writer,
        DashboardTimeRange::Days30,
        &DashboardProjectScope::Project {
            project_id: "proj-a".to_string(),
        },
        today,
        0,
    )
    .unwrap();
    let proj_b = read_dashboard_stats_for_range_and_scope(
        &writer,
        DashboardTimeRange::Days30,
        &DashboardProjectScope::Project {
            project_id: "proj-b".to_string(),
        },
        today,
        0,
    )
    .unwrap();

    // Padded "  proj-a  " merges into proj-a; NULL, "", and "   " all belong to Inbox.
    // total_llm_call_count is global across all scopes.
    assert_eq!(all.total_llm_call_count, 7);
    assert_eq!(proj_a.total_llm_call_count, 7);
    assert_eq!(proj_a.llm_usage.totals.total_tokens, 45);
    assert_eq!(proj_b.total_llm_call_count, 7);
    assert_eq!(proj_b.llm_usage.totals.total_tokens, 20);
    assert_eq!(inbox.total_llm_call_count, 7);
    assert_eq!(inbox.llm_usage.totals.call_count, 3);
    assert_eq!(inbox.llm_usage.totals.calls_with_usage, 2);
    assert_eq!(inbox.llm_usage.totals.calls_without_usage, 1);
    assert_eq!(inbox.llm_usage.totals.total_tokens, 20);

    // Exact partition: All == Inbox + proj-a + proj-b across scoped counts, tokens, extended tokens, timestamps, daily buckets.
    assert_eq!(
        all.llm_usage.totals.call_count,
        inbox.llm_usage.totals.call_count
            + proj_a.llm_usage.totals.call_count
            + proj_b.llm_usage.totals.call_count
    );
    assert_eq!(
        all.llm_usage.totals.calls_with_usage,
        inbox.llm_usage.totals.calls_with_usage
            + proj_a.llm_usage.totals.calls_with_usage
            + proj_b.llm_usage.totals.calls_with_usage
    );
    assert_eq!(
        all.llm_usage.totals.calls_without_usage,
        inbox.llm_usage.totals.calls_without_usage
            + proj_a.llm_usage.totals.calls_without_usage
            + proj_b.llm_usage.totals.calls_without_usage
    );
    assert_eq!(
        all.llm_usage.totals.prompt_tokens,
        inbox.llm_usage.totals.prompt_tokens
            + proj_a.llm_usage.totals.prompt_tokens
            + proj_b.llm_usage.totals.prompt_tokens
    );
    assert_eq!(
        all.llm_usage.totals.completion_tokens,
        inbox.llm_usage.totals.completion_tokens
            + proj_a.llm_usage.totals.completion_tokens
            + proj_b.llm_usage.totals.completion_tokens
    );
    assert_eq!(
        all.llm_usage.totals.total_tokens,
        inbox.llm_usage.totals.total_tokens
            + proj_a.llm_usage.totals.total_tokens
            + proj_b.llm_usage.totals.total_tokens
    );
    assert_eq!(
        all.extended_tokens.cached_input_tokens,
        inbox.extended_tokens.cached_input_tokens
            + proj_a.extended_tokens.cached_input_tokens
            + proj_b.extended_tokens.cached_input_tokens
    );
    assert_eq!(
        all.extended_tokens.cache_creation_input_tokens,
        inbox.extended_tokens.cache_creation_input_tokens
            + proj_a.extended_tokens.cache_creation_input_tokens
            + proj_b.extended_tokens.cache_creation_input_tokens
    );
    assert_eq!(
        all.extended_tokens.reasoning_tokens,
        inbox.extended_tokens.reasoning_tokens
            + proj_a.extended_tokens.reasoning_tokens
            + proj_b.extended_tokens.reasoning_tokens
    );

    assert_eq!(
        all.llm_usage.started_at.as_deref(),
        Some("2026-05-01T00:00:00Z")
    );
    assert_eq!(all.llm_usage.started_at, inbox.llm_usage.started_at);
    assert_eq!(
        all.llm_usage.last_updated_at.as_deref(),
        Some("2026-07-13T01:00:00Z")
    );
    assert_eq!(
        all.llm_usage.last_updated_at,
        inbox.llm_usage.last_updated_at
    );

    assert_eq!(all.llm_usage.recent_daily.len(), 30);
    assert_eq!(
        all.llm_usage.recent_daily.len(),
        inbox.llm_usage.recent_daily.len()
    );
    assert_eq!(
        all.llm_usage.recent_daily.len(),
        proj_a.llm_usage.recent_daily.len()
    );
    assert_eq!(
        all.llm_usage.recent_daily.len(),
        proj_b.llm_usage.recent_daily.len()
    );
    for (((a, i), pa), pb) in all
        .llm_usage
        .recent_daily
        .iter()
        .zip(&inbox.llm_usage.recent_daily)
        .zip(&proj_a.llm_usage.recent_daily)
        .zip(&proj_b.llm_usage.recent_daily)
    {
        assert_eq!(a.date, i.date);
        assert_eq!(a.date, pa.date);
        assert_eq!(a.date, pb.date);
        assert_eq!(
            a.stats.call_count,
            i.stats.call_count + pa.stats.call_count + pb.stats.call_count
        );
        assert_eq!(
            a.stats.calls_with_usage,
            i.stats.calls_with_usage + pa.stats.calls_with_usage + pb.stats.calls_with_usage
        );
        assert_eq!(
            a.stats.calls_without_usage,
            i.stats.calls_without_usage
                + pa.stats.calls_without_usage
                + pb.stats.calls_without_usage
        );
        assert_eq!(
            a.stats.prompt_tokens,
            i.stats.prompt_tokens + pa.stats.prompt_tokens + pb.stats.prompt_tokens
        );
        assert_eq!(
            a.stats.completion_tokens,
            i.stats.completion_tokens + pa.stats.completion_tokens + pb.stats.completion_tokens
        );
        assert_eq!(
            a.stats.total_tokens,
            i.stats.total_tokens + pa.stats.total_tokens + pb.stats.total_tokens
        );
    }
}

#[test]
fn orphaned_usage_project_id_groups_into_inbox_and_delete_clears_usage() {
    use sona_core::dashboard::models::{DashboardProjectScope, DashboardTimeRange};
    use sona_sqlite::llm_usage::read_dashboard_stats_for_range_and_scope;

    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(dir.path()).unwrap());
    db.with_write_connection(|conn| {
        conn.execute(
            "INSERT INTO projects (id, name, created_at, updated_at) VALUES ('proj-live', 'Live', 0, 0), ('proj-del', 'To Delete', 0, 0)",
            [],
        )?;
        Ok(())
    })
    .unwrap();

    for (occurred_at, project_id, tokens) in [
        ("2026-07-10T10:00:00Z", Some("proj-live"), 30_u64),
        ("2026-07-11T10:00:00Z", Some("proj-del"), 20_u64),
        // Orphaned project_id (not present in `projects`, simulating a backup/sync mismatch)
        ("2026-07-12T10:00:00Z", Some("proj-orphan"), 15_u64),
    ] {
        record_usage(
            db.as_ref(),
            &UsageRecord {
                occurred_at: occurred_at.to_string(),
                provider: "open_ai".to_string(),
                category: LlmUsageCategory::Summary,
                usage: Some(TokenUsage {
                    prompt_tokens: tokens,
                    completion_tokens: 0,
                    total_tokens: tokens,
                    ..TokenUsage::default()
                }),
                project_id: project_id.map(str::to_string),
            },
        )
        .unwrap();
    }

    let today = NaiveDate::from_ymd_opt(2026, 7, 13).unwrap();

    let all = read_dashboard_stats_for_range_and_scope(
        db.as_ref(),
        DashboardTimeRange::Days30,
        &DashboardProjectScope::All,
        today,
        0,
    )
    .unwrap();
    let inbox = read_dashboard_stats_for_range_and_scope(
        db.as_ref(),
        DashboardTimeRange::Days30,
        &DashboardProjectScope::Inbox,
        today,
        0,
    )
    .unwrap();
    let live = read_dashboard_stats_for_range_and_scope(
        db.as_ref(),
        DashboardTimeRange::Days30,
        &DashboardProjectScope::Project {
            project_id: "proj-live".to_string(),
        },
        today,
        0,
    )
    .unwrap();
    let del = read_dashboard_stats_for_range_and_scope(
        db.as_ref(),
        DashboardTimeRange::Days30,
        &DashboardProjectScope::Project {
            project_id: "proj-del".to_string(),
        },
        today,
        0,
    )
    .unwrap();
    let orphan = read_dashboard_stats_for_range_and_scope(
        db.as_ref(),
        DashboardTimeRange::Days30,
        &DashboardProjectScope::Project {
            project_id: "proj-orphan".to_string(),
        },
        today,
        0,
    )
    .unwrap();

    assert_eq!(all.llm_usage.totals.total_tokens, 65);
    assert_eq!(live.llm_usage.totals.total_tokens, 30);
    assert_eq!(del.llm_usage.totals.total_tokens, 20);
    assert_eq!(inbox.llm_usage.totals.total_tokens, 15);
    assert_eq!(orphan.llm_usage.totals.total_tokens, 0);

    let projects =
        SqliteProjectAdapter::new(Arc::clone(&db), Arc::new(ProjectId), Arc::new(HistoryClock));
    ProjectRepository::delete_project_with_cascade(
        &projects,
        "proj-del",
        sona_core::project::ProjectCascadeAction::MoveToInbox,
    )
    .unwrap();

    let del_pid_count: i64 = db
        .with_read_connection(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM analytics.llm_usage WHERE project_id = 'proj-del'",
                [],
                |row| row.get(0),
            )
            .map_err(Into::into)
        })
        .unwrap();
    assert_eq!(del_pid_count, 0);

    let inbox_after = read_dashboard_stats_for_range_and_scope(
        db.as_ref(),
        DashboardTimeRange::Days30,
        &DashboardProjectScope::Inbox,
        today,
        0,
    )
    .unwrap();
    assert_eq!(inbox_after.llm_usage.totals.total_tokens, 35);
    assert_eq!(
        all.llm_usage.totals.total_tokens,
        live.llm_usage.totals.total_tokens + inbox_after.llm_usage.totals.total_tokens
    );

    // DeleteItems cascade must also clear analytics.llm_usage.project_id.
    ProjectRepository::delete_project_with_cascade(
        &projects,
        "proj-live",
        sona_core::project::ProjectCascadeAction::DeleteItems,
    )
    .unwrap();
    let live_pid_count: i64 = db
        .with_read_connection(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM analytics.llm_usage WHERE project_id = 'proj-live'",
                [],
                |row| row.get(0),
            )
            .map_err(Into::into)
        })
        .unwrap();
    assert_eq!(live_pid_count, 0);
}

#[test]
fn dashboard_usage_sorts_mixed_offsets_skips_invalid_dates_and_uses_project_index() {
    use sona_core::dashboard::models::{DashboardProjectScope, DashboardTimeRange};
    use sona_sqlite::llm_usage::{
        read_dashboard_stats_for_range_and_scope, read_earliest_usage_date,
    };

    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path()).unwrap();
    db.with_write_connection(|conn| {
        conn.execute(
            "INSERT INTO projects (id, name, created_at, updated_at) VALUES ('proj-idx', 'Indexed', 0, 0)",
            [],
        )?;
        conn.execute(
            "INSERT INTO analytics.llm_usage (
                occurred_at, provider, category, prompt_tokens, completion_tokens, total_tokens, project_id
             ) VALUES
                ('2026-06-30T16:00:00Z', 'open_ai', 'summary', 10, 0, 10, 'proj-idx'),
                ('2026-07-01T00:00:00+09:00', 'open_ai', 'summary', 20, 0, 20, char(9) || 'proj-idx' || char(10)),
                ('not-a-timestamp', 'open_ai', 'generic', 5, 0, 5, 'proj-idx')",
            [],
        )?;
        Ok(())
    })
    .unwrap();

    let today = NaiveDate::from_ymd_opt(2026, 7, 13).unwrap();
    let all = read_dashboard_stats_for_range_and_scope(
        &db,
        DashboardTimeRange::Days30,
        &DashboardProjectScope::Project {
            project_id: "proj-idx".to_string(),
        },
        today,
        0,
    )
    .unwrap();
    assert_eq!(
        all.llm_usage.started_at.as_deref(),
        Some("2026-07-01T00:00:00+09:00")
    );
    assert_eq!(
        all.llm_usage.last_updated_at.as_deref(),
        Some("2026-06-30T16:00:00Z")
    );
    assert_eq!(all.llm_usage.totals.call_count, 2);
    assert_eq!(all.llm_usage.totals.total_tokens, 30);
    assert_eq!(
        all.llm_usage
            .recent_daily
            .iter()
            .find(|p| p.date == "2026-07-13")
            .unwrap()
            .stats
            .call_count,
        0
    );

    let unbounded = read_dashboard_stats_for_range_and_scope(
        &db,
        DashboardTimeRange::All,
        &DashboardProjectScope::Project {
            project_id: "proj-idx".to_string(),
        },
        today,
        0,
    )
    .unwrap();
    assert_eq!(unbounded.llm_usage.totals.call_count, 3);
    assert_eq!(unbounded.llm_usage.totals.total_tokens, 35);
    assert_eq!(
        read_earliest_usage_date(&db, 0).unwrap(),
        Some(NaiveDate::from_ymd_opt(2026, 6, 30).unwrap())
    );

    let plan_details: Vec<String> = db
        .with_read_connection(|conn| {
            let mut stmt = conn.prepare(
                "EXPLAIN QUERY PLAN
                 SELECT u.occurred_at FROM analytics.llm_usage u
                 WHERE NULLIF(TRIM(u.project_id, char(9, 10, 13, 32)), '') = 'proj-idx'
                   AND EXISTS (SELECT 1 FROM projects p WHERE p.id = 'proj-idx')",
            )?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(3))?;
            rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        })
        .unwrap();
    assert!(
        plan_details
            .iter()
            .any(|line| line.contains("idx_llm_usage_project_id")),
        "expected query plan to use idx_llm_usage_project_id, got: {plan_details:?}"
    );
}

#[test]
fn all_range_weekly_buckets_do_not_fold_future_dates_into_last_bucket() {
    use sona_core::dashboard::models::{DashboardProjectScope, DashboardTimeRange};
    use sona_sqlite::llm_usage::{
        read_dashboard_stats_for_range_and_scope, read_earliest_usage_date_for_scope,
    };

    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path()).unwrap();
    db.with_write_connection(|conn| {
        conn.execute(
            "INSERT INTO projects (id, name, created_at, updated_at) VALUES ('proj-wk', 'Weekly', 0, 0)",
            [],
        )?;
        // 2026-05-15 to 2026-07-13 is 60 days -> Week granularity in `All`.
        // 2026-07-15 is 2 days after `today` (2026-07-13) and must NOT be folded into the last bucket.
        conn.execute(
            "INSERT INTO analytics.llm_usage (
                occurred_at, provider, category, prompt_tokens, completion_tokens, total_tokens, project_id
             ) VALUES
                ('2026-05-15T10:00:00Z', 'open_ai', 'summary', 10, 0, 10, 'proj-wk'),
                ('2026-07-15T10:00:00Z', 'open_ai', 'summary', 99, 0, 99, 'proj-wk')",
            [],
        )?;
        Ok(())
    })
    .unwrap();

    let today = NaiveDate::from_ymd_opt(2026, 7, 13).unwrap();
    let res = read_dashboard_stats_for_range_and_scope(
        &db,
        DashboardTimeRange::All,
        &DashboardProjectScope::Project {
            project_id: "proj-wk".to_string(),
        },
        today,
        0,
    )
    .unwrap();
    let bucket_tokens: u64 = res
        .llm_usage
        .recent_daily
        .iter()
        .map(|p| p.stats.total_tokens)
        .sum();
    assert_eq!(bucket_tokens, 10);
    assert_eq!(res.llm_usage.totals.total_tokens, 109);
    assert_eq!(
        read_earliest_usage_date_for_scope(
            &db,
            &DashboardProjectScope::Project {
                project_id: "proj-wk".to_string()
            },
            Some(today),
            0
        )
        .unwrap(),
        Some(NaiveDate::from_ymd_opt(2026, 5, 15).unwrap())
    );
}
