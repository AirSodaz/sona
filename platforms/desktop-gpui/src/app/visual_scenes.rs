use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::WindowExt as _;
use gpui_kit::{Context, SharedString, Task, Window, WindowAppearance};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sona_core::history::{
    HistoryAudioStatus, HistoryItemKind, HistoryItemRecord, HistoryItemStatus,
    HistoryWorkspaceItemCounts, HistoryWorkspaceScope, TranscriptSnapshotMetadata,
    TranscriptSnapshotReason,
};
use sona_core::project::ProjectRecord;
use sona_core::transcription::transcript::{SpeakerTag, TranscriptSegment};
use sona_desktop_runtime::{
    BatchQueueItem, BatchQueueStatus, BatchSourceKind, CaptureSourceKind, LiveCaptureSnapshot,
    TranscriptionOptionsSnapshot,
};

use crate::app::SonaShell;
use crate::components::open_export_dialog;
use crate::i18n::{Locale, LocalePreference, set_locale};
use crate::overlays::{
    OverlayManagerGlobal, VoiceTypingPhase, close_caption_window, close_voice_typing_overlay,
    open_caption_window, open_voice_typing_overlay,
};
use crate::projects::ProjectsViewMode;
use crate::projects::dashboard::open_dashboard_dialog;
use crate::projects::modals::open_create_project_dialog;
use crate::runtime::{AppMode, ToolId};
use crate::settings::{SettingsTab, open_diagnostics_dialog};
use crate::theme::{ThemePreference, apply_sona_theme};
use crate::workspace::CreateSection;
use crate::workspace::url_stream_modal::open_url_stream_dialog;

#[derive(Debug, Deserialize)]
struct SceneRequest {
    seq: u64,
    id: String,
    theme: String,
    locale: String,
    mode: String,
    substate: String,
}

#[derive(Debug, Serialize)]
struct SceneAck {
    seq: u64,
    ok: bool,
    id: String,
}

#[derive(Debug, Clone)]
struct LoadedSeed {
    projects: Vec<ProjectRecord>,
    history_items: Vec<HistoryItemRecord>,
    counts: HistoryWorkspaceItemCounts,
    transcript_title: SharedString,
    transcript_segments: Vec<TranscriptSegment>,
    summary_markdown: SharedString,
    snapshots: Vec<TranscriptSnapshotMetadata>,
    batch_items: Vec<BatchQueueItem>,
    live_elapsed_ms: u64,
    live_waveform_bars: Vec<f32>,
    #[allow(dead_code)]
    caption_primary: SharedString,
    #[allow(dead_code)]
    caption_secondary: SharedString,
}

impl Default for LoadedSeed {
    fn default() -> Self {
        Self {
            projects: Vec::new(),
            history_items: Vec::new(),
            counts: HistoryWorkspaceItemCounts {
                inbox: 0,
                trash: 0,
                by_project_id: BTreeMap::new(),
            },
            transcript_title: SharedString::from("Untitled Transcript"),
            transcript_segments: Vec::new(),
            summary_markdown: SharedString::default(),
            snapshots: Vec::new(),
            batch_items: Vec::new(),
            live_elapsed_ms: 84_000,
            live_waveform_bars: vec![0.2; 32],
            caption_primary: SharedString::from("Listening for speech…"),
            caption_secondary: SharedString::default(),
        }
    }
}

impl LoadedSeed {
    fn load_from_env() -> Self {
        let Some(path) = std::env::var_os("SONA_VISUAL_SEED_PATH") else {
            return Self::default();
        };
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            return Self::default();
        };

        let mut projects = Vec::new();
        if let Some(arr) = val.get("projects").and_then(Value::as_array) {
            for (idx, p) in arr.iter().enumerate() {
                projects.push(ProjectRecord {
                    id: p
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    name: p
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    description: p
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    icon: p.get("icon").and_then(Value::as_str).map(String::from),
                    color: p.get("color").and_then(Value::as_str).map(String::from),
                    sort_order: p
                        .get("sortOrder")
                        .and_then(Value::as_u64)
                        .unwrap_or(idx as u64) as usize,
                    created_at: p.get("createdAt").and_then(Value::as_u64).unwrap_or(0),
                    updated_at: p.get("updatedAt").and_then(Value::as_u64).unwrap_or(0),
                    pipeline: None,
                });
            }
        }

        let mut history_items = Vec::new();
        let mut by_project_id: BTreeMap<String, usize> = BTreeMap::new();
        let mut inbox = 0usize;
        if let Some(arr) = val.get("historyItems").and_then(Value::as_array) {
            for item in arr {
                let id = item
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let project_id = item
                    .get("projectId")
                    .and_then(Value::as_str)
                    .map(String::from);
                if let Some(ref pid) = project_id {
                    *by_project_id.entry(pid.clone()).or_insert(0) += 1;
                } else {
                    inbox += 1;
                }
                let kind = match item.get("kind").and_then(Value::as_str) {
                    Some("file") | Some("batch") => HistoryItemKind::Batch,
                    _ => HistoryItemKind::Recording,
                };
                let title = item
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let preview = item
                    .get("preview")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let has_audio = item
                    .get("hasAudio")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                history_items.push(HistoryItemRecord {
                    id: id.clone(),
                    timestamp: item.get("timestamp").and_then(Value::as_u64).unwrap_or(0),
                    duration: item.get("duration").and_then(Value::as_f64).unwrap_or(0.0),
                    audio_path: if has_audio {
                        format!("{id}.wav")
                    } else {
                        String::new()
                    },
                    audio_status: if has_audio {
                        HistoryAudioStatus::Available
                    } else {
                        HistoryAudioStatus::Missing
                    },
                    transcript_path: format!("{id}.json"),
                    title,
                    preview_text: preview.clone(),
                    icon: None,
                    kind,
                    search_content: preview,
                    project_id,
                    deleted_at: None,
                    status: HistoryItemStatus::Complete,
                    draft_source: None,
                });
            }
        }

        let transcript = val.get("transcript");
        let transcript_title = SharedString::from(
            transcript
                .and_then(|t| t.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("Untitled Transcript")
                .to_string(),
        );
        let summary_markdown = SharedString::from(
            transcript
                .and_then(|t| t.get("summaryMarkdown"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        );

        let mut transcript_segments = Vec::new();
        if let Some(arr) = transcript
            .and_then(|t| t.get("segments"))
            .and_then(Value::as_array)
        {
            for seg in arr {
                let speaker = seg
                    .get("speaker")
                    .and_then(Value::as_str)
                    .map(|label| SpeakerTag {
                        id: label.to_ascii_lowercase().replace(' ', "-"),
                        label: label.to_string(),
                        kind: "cluster".to_string(),
                        score: Some(0.95),
                    });
                transcript_segments.push(TranscriptSegment {
                    id: seg
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    text: seg
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    start: seg.get("start").and_then(Value::as_f64).unwrap_or(0.0),
                    end: seg.get("end").and_then(Value::as_f64).unwrap_or(0.0),
                    is_final: true,
                    timing: None,
                    tokens: None,
                    timestamps: None,
                    durations: None,
                    translation: seg
                        .get("translation")
                        .and_then(Value::as_str)
                        .map(String::from),
                    draft_translation: None,
                    speaker,
                    speaker_attribution: None,
                });
            }
        }

        let mut snapshots = Vec::new();
        if let Some(arr) = transcript
            .and_then(|t| t.get("snapshots"))
            .and_then(Value::as_array)
        {
            for (idx, snap) in arr.iter().enumerate() {
                snapshots.push(TranscriptSnapshotMetadata {
                    id: snap
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    history_id: "hist-01".to_string(),
                    reason: if idx == 0 {
                        TranscriptSnapshotReason::Initial
                    } else {
                        TranscriptSnapshotReason::ManualCheckpoint
                    },
                    created_at: snap.get("createdAt").and_then(Value::as_u64).unwrap_or(0),
                    segment_count: snap
                        .get("segmentCount")
                        .and_then(Value::as_u64)
                        .unwrap_or(6),
                    label: snap.get("label").and_then(Value::as_str).map(String::from),
                    pinned: idx == 1,
                    matches_current: idx == 1,
                });
            }
        }

        let mut batch_items = Vec::new();
        if let Some(arr) = val.get("batchQueue").and_then(Value::as_array) {
            for item in arr {
                let status = match item.get("status").and_then(Value::as_str) {
                    Some("processing") => BatchQueueStatus::Running {
                        progress_pct: item.get("progress").and_then(Value::as_u64).unwrap_or(64)
                            as u8,
                    },
                    Some("completed") => BatchQueueStatus::Completed {
                        history_id: "hist-02".to_string(),
                    },
                    Some("error") => BatchQueueStatus::Failed {
                        error: item
                            .get("error")
                            .and_then(Value::as_str)
                            .unwrap_or("Failed")
                            .to_string(),
                    },
                    _ => BatchQueueStatus::Queued,
                };
                batch_items.push(BatchQueueItem {
                    id: item
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    title: item
                        .get("fileName")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    source: BatchSourceKind::LocalFile {
                        path: PathBuf::from(
                            item.get("path")
                                .and_then(Value::as_str)
                                .unwrap_or_default(),
                        ),
                    },
                    duration_secs: item.get("duration").and_then(Value::as_f64),
                    media_valid: true,
                    status,
                    created_at_ms: 1_792_074_000_000,
                    options: TranscriptionOptionsSnapshot::default(),
                });
            }
        }

        let live = val.get("liveRecording");
        let live_elapsed_ms = live
            .and_then(|l| l.get("elapsedSeconds"))
            .and_then(Value::as_u64)
            .unwrap_or(84)
            * 1000;
        let live_waveform_bars = live
            .and_then(|l| l.get("waveformBars"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_f64)
                    .map(|v| v as f32)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|| vec![0.2; 32]);

        let caption = val.get("captionOverlay");
        let caption_primary = SharedString::from(
            caption
                .and_then(|c| c.get("primaryText"))
                .and_then(Value::as_str)
                .unwrap_or("Listening for speech…")
                .to_string(),
        );
        let caption_secondary = SharedString::from(
            caption
                .and_then(|c| c.get("secondaryText"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        );

        Self {
            projects,
            history_items,
            counts: HistoryWorkspaceItemCounts {
                inbox,
                trash: 0,
                by_project_id,
            },
            transcript_title,
            transcript_segments,
            summary_markdown,
            snapshots,
            batch_items,
            live_elapsed_ms,
            live_waveform_bars,
            caption_primary,
            caption_secondary,
        }
    }
}

/// Spawns a lightweight file-mailbox scene switcher when `SONA_VISUAL_SCENE_DIR`
/// is set under `--features driver`, enabling deterministic single-process
/// visual-parity capture across all 70+ scenes without coordinate clicking.
pub fn attach_visual_scene_driver(
    window: &mut Window,
    cx: &mut Context<SonaShell>,
) -> Option<Task<()>> {
    let scene_dir = std::env::var_os("SONA_VISUAL_SCENE_DIR").map(PathBuf::from)?;
    let seed = LoadedSeed::load_from_env();
    let req_path = scene_dir.join("request.json");
    let ack_path = scene_dir.join("ack.json");

    Some(cx.spawn_in(window, async move |this, cx| {
        let mut last_seq = 0u64;
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(25))
                .await;

            let Ok(raw) = std::fs::read_to_string(&req_path) else {
                continue;
            };
            let Ok(req) = serde_json::from_str::<SceneRequest>(&raw) else {
                continue;
            };
            if req.seq <= last_seq {
                continue;
            }
            last_seq = req.seq;
            let seed_clone = seed.clone();

            let applied = this.update_in(cx, |shell, window, cx| {
                apply_scene(shell, &req, &seed_clone, window, cx);
                window.refresh();
            });

            if applied.is_err() {
                break;
            }

            // Wait briefly for GPUI frame layout + paint before acking
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;

            let ack = SceneAck {
                seq: req.seq,
                ok: true,
                id: req.id,
            };
            if let Ok(json) = serde_json::to_string(&ack) {
                let tmp = ack_path.with_extension("json.tmp");
                if std::fs::write(&tmp, json).is_ok() {
                    let _ = std::fs::rename(&tmp, &ack_path);
                }
            }
        }
    }))
}

fn apply_scene(
    shell: &mut SonaShell,
    req: &SceneRequest,
    seed: &LoadedSeed,
    window: &mut Window,
    cx: &mut Context<SonaShell>,
) {
    // 1. Reset overlays, dialogs, and popovers
    window.close_all_dialogs(cx);
    close_caption_window(cx);
    close_voice_typing_overlay(cx);
    shell.set_driver_overlays(false, false, false, None);

    // 2. Apply theme & locale
    let pref = ThemePreference::parse(&req.theme);
    let appearance = match pref {
        ThemePreference::Dark => WindowAppearance::Dark,
        _ => WindowAppearance::Light,
    };
    apply_sona_theme(pref, appearance, cx);
    let locale = Locale::parse(&req.locale);
    set_locale(locale, cx);

    // 3. Seed AppState
    let mode = match req.mode.as_str() {
        "projects" => AppMode::Projects,
        "tools" => AppMode::Tools,
        _ => AppMode::Create,
    };
    let tool = match req.substate.as_str() {
        "voice-typing" => ToolId::VoiceTyping,
        "api-server" => ToolId::ApiServer,
        "automation" => ToolId::Automation,
        "mcp-agents" => ToolId::Mcp,
        "sona-cli" => ToolId::Cli,
        "media-server" => ToolId::MediaServer,
        _ => ToolId::Subtitles,
    };

    shell.app_state().update(cx, |state, cx| {
        state.mode = mode;
        state.active_tool = tool;
        state.theme_preference = pref;
        state.locale_preference = LocalePreference::Fixed(locale);
        state.locale = locale;
        state.projects = seed.projects.clone();
        state.history_items = seed.history_items.clone();
        state.notification_count = if req.substate == "notifications-empty" {
            0
        } else {
            3
        };
        cx.notify();
    });

    // 4. Configure CreateWorkspaceView + TranscriptWorkbench
    let mut capture = LiveCaptureSnapshot::default();
    if req.substate == "live-recording" {
        capture.is_recording = true;
        capture.elapsed_ms = seed.live_elapsed_ms;
        capture.waveform_bars = seed.live_waveform_bars.clone();
        capture.source_kind = CaptureSourceKind::Microphone;
    }
    let section = match req.substate.as_str() {
        "batch-empty" | "batch-populated" | "url-import-modal" => CreateSection::BatchImport,
        _ => CreateSection::LiveRecord,
    };
    let queue_items = if req.substate == "batch-populated" {
        seed.batch_items.clone()
    } else {
        Vec::new()
    };
    let param_popover = req.substate == "param-popover";

    shell.create_workspace().update(cx, |view, cx| {
        view.apply_driver_state(section, capture, queue_items, param_popover, cx);
    });

    let show_populated_transcript = matches!(
        req.substate.as_str(),
        "transcript-populated"
            | "transcript-search"
            | "transcript-speaker-review"
            | "transcript-summary"
            | "transcript-version-diff"
            | "detail-view"
            | "modal-export"
    );

    shell.workbench().update(cx, |wb, cx| {
        if show_populated_transcript {
            let wb_title = if req.mode == "projects" {
                seed.transcript_title.clone()
            } else {
                SharedString::from("Live Record")
            };
            wb.apply_driver_state(
                Some("hist-01".to_string()),
                wb_title,
                seed.transcript_segments.clone(),
                req.substate == "transcript-search",
                if req.substate == "transcript-search" {
                    "GPUI".to_string()
                } else {
                    String::new()
                },
                req.substate == "transcript-summary",
                Some(seed.summary_markdown.clone()),
                req.substate == "transcript-version-diff",
                seed.snapshots.clone(),
                cx,
            );
        } else {
            wb.apply_driver_state(
                None,
                SharedString::from("Untitled Transcript"),
                Vec::new(),
                false,
                String::new(),
                false,
                None,
                false,
                Vec::new(),
                cx,
            );
        }
    });

    // 5. Configure ProjectsView
    let view_mode = match req.substate.as_str() {
        "grid-populated" => ProjectsViewMode::Grid,
        "table-populated" => ProjectsViewMode::Table,
        _ => ProjectsViewMode::List,
    };
    let proj_items = if req.substate == "empty" {
        Vec::new()
    } else {
        seed.history_items.clone()
    };
    let proj_counts = if req.substate == "empty" {
        HistoryWorkspaceItemCounts {
            inbox: 0,
            trash: 0,
            by_project_id: BTreeMap::new(),
        }
    } else {
        seed.counts.clone()
    };
    let mut selected_ids = HashSet::new();
    if req.substate == "selection-bar" {
        selected_ids.insert("hist-01".to_string());
        selected_ids.insert("hist-02".to_string());
    }
    let opened = if req.substate == "detail-view" {
        Some(("hist-01".to_string(), seed.transcript_title.clone()))
    } else {
        None
    };

    shell.projects_view().update(cx, |pv, cx| {
        pv.apply_driver_state(
            HistoryWorkspaceScope::Inbox,
            view_mode,
            proj_items,
            proj_counts,
            selected_ids,
            opened,
            cx,
        );
    });

    // 6. Open requested popover / modal / independent overlay
    match req.substate.as_str() {
        "project-selector" => shell.set_driver_overlays(true, false, false, None),
        "notifications-populated" | "notifications-empty" => {
            shell.set_driver_overlays(false, true, false, None);
        }
        "first-run-guide" => shell.set_driver_overlays(false, false, true, None),
        "error-dialog" => shell.set_driver_overlays(
            false,
            false,
            false,
            Some((SharedString::from("Error"), SharedString::from(""))),
        ),
        "url-import-modal" => {
            open_url_stream_dialog(
                TranscriptionOptionsSnapshot::default(),
                |_, _| {},
                window,
                cx,
            );
        }
        "dashboard-modal" => open_dashboard_dialog(window, cx),
        "modal-export" => {
            open_export_dialog(
                seed.transcript_title.to_string(),
                seed.transcript_segments.clone(),
                window,
                cx,
            );
        }
        "modal-project-create" => open_create_project_dialog(|_, _| {}, window, cx),
        "modal-diagnostics" => open_diagnostics_dialog(shell.app_state().clone(), window, cx),
        s if s.starts_with("settings-") => {
            let tab = match s {
                "settings-shortcuts" => SettingsTab::Shortcuts,
                "settings-about" => SettingsTab::About,
                "settings-microphone" => SettingsTab::Microphone,
                "settings-models" => SettingsTab::Models,
                "settings-vocabulary" => SettingsTab::Vocabulary,
                "settings-llm-service" => SettingsTab::LlmService,
                "settings-storage" => SettingsTab::Storage,
                "settings-sync" => SettingsTab::Sync,
                "settings-network" => SettingsTab::Network,
                _ => SettingsTab::General,
            };
            shell.open_settings_on_tab(tab, window, cx);
        }
        "caption-window" if req.mode == "overlay" => {
            let state = cx.global::<OverlayManagerGlobal>().caption_state.clone();
            state.update(cx, |s, cx| {
                s.primary_text = SharedString::default();
                s.translation_text = None;
                s.bilingual = false;
                cx.notify();
            });
            open_caption_window(cx);
        }
        "voice-typing" if req.mode == "overlay" => {
            let state = cx
                .global::<OverlayManagerGlobal>()
                .voice_typing_state
                .clone();
            state.update(cx, |s, cx| {
                s.phase = VoiceTypingPhase::Listening;
                s.preview_text = SharedString::from("Listening for voice dictation…");
                s.levels = [0.28, 0.56, 0.84, 0.62, 0.34];
                cx.notify();
            });
            open_voice_typing_overlay(cx);
        }
        _ => {}
    }

    cx.notify();
}
