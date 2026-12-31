pub mod url_stream_modal;

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Bounds, Context, Entity, ExternalPaths, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Task, Window, canvas, div, fill, point, px, size, white,
};
use serde_json::json;
use sona_core::history::{
    HistoryImportedAudio, HistorySaveImportedFileRequest, HistorySaveRecordingRequest,
};
use sona_core::transcription::transcript::TranscriptSegment;
use sona_desktop_runtime::{
    BatchQueueItem, BatchQueueStatus, BatchSourceKind, CaptureSourceKind, LiveCaptureSnapshot,
    TranscriptionOptionsSnapshot, UiSoundCue,
};

use crate::components::{LEFT_PANEL_WIDTH, MainWorkspaceStage};
use crate::i18n::tr;
use crate::runtime::{AppState, RuntimeGlobal};
use crate::theme::SonaTheme;
use crate::transcript::TranscriptWorkbench;
use url_stream_modal::open_url_stream_dialog;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CreateSection {
    #[default]
    LiveRecord,
    BatchImport,
}

/// Interactive `Create` workspace aligned 1:1 with Tauri's `CreateWorkspacePanel`:
/// 350px seamless left panel (`Live Record` / `Batch Import` segmented tabs,
/// 160px waveform + circular 64px record controls, dashed dropzone / grouped
/// queue cards, and bottom Parameter Settings capsule + dropup popover) paired
/// with the rounded-top-left `TranscriptWorkbench` main island.
pub struct CreateWorkspaceView {
    app_state: Entity<AppState>,
    workbench: Entity<TranscriptWorkbench>,
    active_section: CreateSection,
    source_kind: CaptureSourceKind,
    capture_snapshot: LiveCaptureSnapshot,
    capture_error: Option<SharedString>,
    options: TranscriptionOptionsSnapshot,
    options_popover_open: bool,
    queue_items: Vec<BatchQueueItem>,
    _meter_task: Option<Task<()>>,
}

impl CreateWorkspaceView {
    pub fn new(
        app_state: Entity<AppState>,
        workbench: Entity<TranscriptWorkbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (options, queue_items, capture_snapshot) =
            if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
                let cfg = rt_global.runtime.load_app_config().ok().flatten();
                let mut opts = TranscriptionOptionsSnapshot::default();
                if let Some(cfg) = cfg {
                    if let Some(lang) = cfg.get("language").and_then(|v| v.as_str()) {
                        opts.source_language = lang.to_string();
                    }
                    if let Some(model) = cfg.get("selectedModelId").and_then(|v| v.as_str()) {
                        opts.model_id = model.to_string();
                    }
                    if let Some(diar) = cfg
                        .get("enableSpeakerDiarization")
                        .and_then(|v| v.as_bool())
                    {
                        opts.enable_diarization = diar;
                    }
                    if let Some(polish) = cfg.get("autoPolish").and_then(|v| v.as_bool()) {
                        opts.auto_polish = polish;
                    }
                }
                opts.project_id = app_state.read(cx).active_project_id.clone();
                (
                    opts,
                    rt_global.runtime.batch().list(),
                    rt_global.runtime.capture().snapshot(),
                )
            } else {
                (
                    TranscriptionOptionsSnapshot::default(),
                    Vec::new(),
                    LiveCaptureSnapshot::default(),
                )
            };

        Self {
            app_state,
            workbench,
            active_section: CreateSection::LiveRecord,
            source_kind: CaptureSourceKind::Microphone,
            capture_snapshot,
            capture_error: None,
            options,
            options_popover_open: false,
            queue_items,
            _meter_task: None,
        }
    }

    pub fn active_section(&self) -> CreateSection {
        self.active_section
    }

    pub fn set_active_section(&mut self, section: CreateSection, cx: &mut Context<Self>) {
        self.active_section = section;
        self.options_popover_open = false;
        cx.notify();
    }

    pub fn options(&self) -> &TranscriptionOptionsSnapshot {
        &self.options
    }

    pub fn is_options_popover_open(&self) -> bool {
        self.options_popover_open
    }

    #[cfg(feature = "driver")]
    pub fn apply_driver_state(
        &mut self,
        section: CreateSection,
        capture_snapshot: LiveCaptureSnapshot,
        queue_items: Vec<BatchQueueItem>,
        options_popover_open: bool,
        cx: &mut Context<Self>,
    ) {
        self.active_section = section;
        self.capture_snapshot = capture_snapshot;
        self.queue_items = queue_items;
        self.options_popover_open = options_popover_open;
        self.capture_error = None;
        cx.notify();
    }

    pub fn toggle_options_popover(&mut self, cx: &mut Context<Self>) {
        self.options_popover_open = !self.options_popover_open;
        cx.notify();
    }

    pub fn queue_items(&self) -> &[BatchQueueItem] {
        &self.queue_items
    }

    pub fn sync_queue(&mut self, cx: &mut Context<Self>) {
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
            self.queue_items = rt_global.runtime.batch().list();
            cx.notify();
        }
    }

    pub fn enqueue_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
            self.options.project_id = self.app_state.read(cx).active_project_id.clone();
            match rt_global
                .runtime
                .batch()
                .enqueue_local_files(paths, self.options.clone())
            {
                Ok(_) => {
                    self.active_section = CreateSection::BatchImport;
                    self.queue_items = rt_global.runtime.batch().list();
                    cx.notify();
                }
                Err(err) => {
                    log::warn!("[CreateWorkspace] Failed to enqueue files: {err}");
                }
            }
        }
    }

    fn pick_media_files(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(tr("batch.select_files", "Import Media Files")),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                view.enqueue_paths(paths, cx);
            });
        })
        .detach();
    }

    fn open_url_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity().downgrade();
        self.options.project_id = self.app_state.read(cx).active_project_id.clone();
        open_url_stream_dialog(
            self.options.clone(),
            move |_window, cx| {
                let _ = entity.update(cx, |view, cx| {
                    view.active_section = CreateSection::BatchImport;
                    view.sync_queue(cx);
                });
            },
            window,
            cx,
        );
    }

    fn start_recording(&mut self, cx: &mut Context<Self>) {
        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
            return;
        };
        self.options_popover_open = false;
        let rt = rt_global.runtime.clone();
        match rt.capture().start(self.source_kind, None) {
            Ok(snapshot) => {
                rt.player().play_cue(UiSoundCue::Start);
                self.capture_error = None;
                self.capture_snapshot = snapshot;
                self.spawn_meter_poller(cx);
                cx.notify();
            }
            Err(err) => {
                self.capture_error = Some(SharedString::from(err.to_string()));
                cx.notify();
            }
        }
    }

    fn toggle_pause_recording(&mut self, cx: &mut Context<Self>) {
        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
            return;
        };
        let next_paused = !self.capture_snapshot.is_paused;
        if let Ok(snapshot) = rt_global.runtime.capture().set_paused(next_paused) {
            self.capture_snapshot = snapshot;
            cx.notify();
        }
    }

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        self._meter_task = None;
        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
            return;
        };
        let rt = rt_global.runtime.clone();
        match rt.capture().stop() {
            Ok(artifact) => {
                rt.player().play_cue(UiSoundCue::Stop);
                self.capture_snapshot = LiveCaptureSnapshot::default();
                self.capture_error = None;

                let initial_segment = TranscriptSegment {
                    id: format!(
                        "rec-{}",
                        sona_desktop_runtime::time::unix_timestamp_millis()
                    ),
                    text: format!(
                        "Live {} recording ({:.1}s) — click to edit or retranscribe.",
                        artifact.source_kind.label(),
                        artifact.duration_secs
                    ),
                    start: 0.0,
                    end: artifact.duration_secs.max(0.5),
                    is_final: true,
                    timing: None,
                    tokens: None,
                    timestamps: None,
                    durations: None,
                    translation: None,
                    draft_translation: None,
                    speaker: None,
                    speaker_attribution: None,
                };
                let project_id = self.app_state.read(cx).active_project_id.clone();
                if let Ok(saved) = rt.save_recording_history(HistorySaveRecordingRequest {
                    segments: vec![initial_segment],
                    duration: artifact.duration_secs,
                    project_id,
                    audio_bytes: None,
                    native_audio_path: Some(artifact.wav_path.to_string_lossy().to_string()),
                    audio_extension: Some("wav".to_string()),
                }) {
                    self.refresh_history_and_open(&saved.id, &saved.title, cx);
                }
                cx.notify();
            }
            Err(err) => {
                self.capture_error = Some(SharedString::from(err.to_string()));
                cx.notify();
            }
        }
    }

    fn spawn_meter_poller(&mut self, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                let keep_going = this
                    .update(cx, |view, cx| {
                        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
                            return false;
                        };
                        let snap = rt_global.runtime.capture().snapshot();
                        let active = snap.is_recording;
                        view.capture_snapshot = snap;
                        cx.notify();
                        active
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        });
        self._meter_task = Some(task);
    }

    fn import_queue_item_to_history(&mut self, item_id: &str, cx: &mut Context<Self>) {
        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
            return;
        };
        let rt = rt_global.runtime.clone();
        let Some(item) = self.queue_items.iter().find(|i| i.id == item_id).cloned() else {
            return;
        };
        let _ = rt
            .batch()
            .set_status(&item.id, BatchQueueStatus::Running { progress_pct: 50 });

        let source_path = match &item.source {
            BatchSourceKind::LocalFile { path } => path.to_string_lossy().to_string(),
            BatchSourceKind::UrlStream { url } => url.clone(),
        };
        let duration = item.duration_secs.unwrap_or(0.0);
        let seg = TranscriptSegment {
            id: format!(
                "imp-{}",
                sona_desktop_runtime::time::unix_timestamp_millis()
            ),
            text: format!("Imported media: {} (ready for ASR / editing).", item.title),
            start: 0.0,
            end: duration.max(1.0),
            is_final: true,
            timing: None,
            tokens: None,
            timestamps: None,
            durations: None,
            translation: None,
            draft_translation: None,
            speaker: None,
            speaker_attribution: None,
        };

        match rt.save_imported_history(HistorySaveImportedFileRequest {
            id: None,
            source_path,
            segments: vec![seg],
            duration,
            project_id: item.options.project_id.clone(),
            converted_source_path: None,
            audio: Some(HistoryImportedAudio::TextOnly),
            draft: false,
            initial_segments: None,
        }) {
            Ok(saved) => {
                let _ = rt.batch().set_status(
                    &item.id,
                    BatchQueueStatus::Completed {
                        history_id: saved.id.clone(),
                    },
                );
                self.queue_items = rt.batch().list();
                self.refresh_history_and_open(&saved.id, &saved.title, cx);
            }
            Err(err) => {
                let _ = rt.batch().set_status(
                    &item.id,
                    BatchQueueStatus::Failed {
                        error: err.to_string(),
                    },
                );
                self.queue_items = rt.batch().list();
                cx.notify();
            }
        }
    }

    fn refresh_history_and_open(&mut self, history_id: &str, title: &str, cx: &mut Context<Self>) {
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>()
            && let Ok(items) = rt_global.runtime.list_history_items()
        {
            self.app_state.update(cx, |state, cx| {
                state.history_items = items;
                state.active_history_id = Some(history_id.to_string());
                cx.notify();
            });
        }
        let title = SharedString::from(title.to_string());
        self.workbench.update(cx, |wb, cx| {
            wb.load_history_item(history_id, title, cx);
        });
    }

    fn cycle_source_language(&mut self, cx: &mut Context<Self>) {
        const LANGS: [&str; 5] = ["auto", "zh", "en", "ja", "ko"];
        let idx = LANGS
            .iter()
            .position(|l| *l == self.options.source_language)
            .unwrap_or(0);
        let next = LANGS[(idx + 1) % LANGS.len()].to_string();
        self.options.source_language = next.clone();
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
            let _ = rt_global.runtime.set_app_setting("language", &json!(next));
        }
        cx.notify();
    }

    fn cycle_translation_target(&mut self, cx: &mut Context<Self>) {
        const TARGETS: [Option<&str>; 5] = [None, Some("zh"), Some("en"), Some("ja"), Some("ko")];
        let idx = TARGETS
            .iter()
            .position(|t| *t == self.options.translation_target.as_deref())
            .unwrap_or(0);
        self.options.translation_target = TARGETS[(idx + 1) % TARGETS.len()].map(str::to_string);
        cx.notify();
    }

    fn render_segmented_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let is_live = self.active_section == CreateSection::LiveRecord;
        let is_batch = !is_live;
        let is_recording = self.capture_snapshot.is_recording;
        let queue_count = self.queue_items.len();

        h_flex()
            .w_full()
            .h(px(54.0))
            .px(px(16.0))
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .child(
                h_flex()
                    .w_full()
                    .p(px(3.0))
                    .gap(px(4.0))
                    .rounded(tokens.radius_md)
                    .bg(tokens.bg_tertiary)
                    .child(
                        h_flex()
                            .id("create-tab-live")
                            .flex_1()
                            .h(px(30.0))
                            .px(px(10.0))
                            .gap(px(6.0))
                            .items_center()
                            .justify_center()
                            .rounded(tokens.radius_sm)
                            .when(is_live, |this| {
                                this.bg(tokens.bg_elevated)
                                    .shadow_xs()
                                    .text_color(tokens.text_primary)
                            })
                            .when(!is_live, |this| {
                                this.text_color(tokens.text_muted)
                                    .hover(|s| s.text_color(tokens.text_secondary))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_active_section(CreateSection::LiveRecord, cx);
                            }))
                            .child(Icon::new(IconName::Mic).small().text_color(if is_live {
                                tokens.text_primary
                            } else {
                                tokens.text_muted
                            }))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(if is_live {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .child(tr("live.title", "Live Record")),
                            )
                            .children((is_recording && !is_live).then(|| {
                                div()
                                    .size(px(7.0))
                                    .rounded_full()
                                    .bg(tokens.recording)
                                    .flex_shrink_0()
                            })),
                    )
                    .child(
                        h_flex()
                            .id("create-tab-batch")
                            .flex_1()
                            .h(px(30.0))
                            .px(px(10.0))
                            .gap(px(6.0))
                            .items_center()
                            .justify_center()
                            .rounded(tokens.radius_sm)
                            .when(is_batch, |this| {
                                this.bg(tokens.bg_elevated)
                                    .shadow_xs()
                                    .text_color(tokens.text_primary)
                            })
                            .when(!is_batch, |this| {
                                this.text_color(tokens.text_muted)
                                    .hover(|s| s.text_color(tokens.text_secondary))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_active_section(CreateSection::BatchImport, cx);
                            }))
                            .child(Icon::new(IconName::Folder).small().text_color(
                                if is_batch {
                                    tokens.text_primary
                                } else {
                                    tokens.text_muted
                                },
                            ))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(if is_batch {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .child(tr("batch.title", "Batch Import")),
                            )
                            .children((queue_count > 0 && !is_batch).then(|| {
                                div()
                                    .px(px(5.0))
                                    .h(px(16.0))
                                    .rounded_full()
                                    .bg(tokens.info)
                                    .text_color(tokens.info_text)
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(queue_count.to_string())
                            })),
                    ),
            )
    }

    fn render_waveform(&self, cx: &App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let bars = self.capture_snapshot.waveform_bars.clone();
        let is_recording = self.capture_snapshot.is_recording;
        let is_paused = self.capture_snapshot.is_paused;
        let active_color = if is_recording && !is_paused {
            tokens.recording
        } else if is_paused {
            tokens.warning
        } else {
            tokens.text_muted
        };
        let idle_color = tokens.border_hover;

        div()
            .w_full()
            .h(px(160.0))
            .px(px(16.0))
            .py(px(24.0))
            .rounded(tokens.radius_lg)
            .bg(tokens.bg_subtle)
            .border_1()
            .border_color(tokens.border)
            .overflow_hidden()
            .child(
                canvas(
                    move |_bounds, _window, _cx| (),
                    move |bounds: Bounds<gpui_kit::Pixels>, _state, window, _cx| {
                        let count = bars.len().max(1);
                        let gap = px(4.0);
                        let total_gap = gap * (count.saturating_sub(1) as f32);
                        let bar_w = ((bounds.size.width - total_gap) / count as f32)
                            .min(px(6.0))
                            .max(px(2.0));
                        let total_w = bar_w * (count as f32) + total_gap;
                        let start_x = bounds.origin.x + (bounds.size.width - total_w) * 0.5;
                        let max_h = bounds.size.height.max(px(8.0));

                        for (idx, level) in bars.iter().enumerate() {
                            let normalized = level.clamp(0.06, 1.0);
                            let h = (max_h * normalized).max(px(4.0));
                            let x = start_x + (bar_w + gap) * idx as f32;
                            let y = bounds.origin.y + (max_h - h) * 0.5;
                            let color = if *level > 0.02 {
                                active_color
                            } else {
                                idle_color
                            };
                            window
                                .paint_quad(fill(Bounds::new(point(x, y), size(bar_w, h)), color));
                        }
                    },
                )
                .size_full(),
            )
    }

    fn render_live_record_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let snap = &self.capture_snapshot;
        let is_recording = snap.is_recording;
        let is_paused = snap.is_paused;

        let status_text = if is_recording {
            if is_paused {
                tr("live.recording_paused", "Recording paused")
            } else {
                tr("live.recording_active", "Recording…")
            }
        } else {
            tr("live.start_hint", "Click to start recording")
        };

        v_flex()
            .w_full()
            .h_full()
            .px(px(16.0))
            .pt(px(20.0))
            .pb(px(8.0))
            .items_center()
            .gap(px(24.0))
            .child(self.render_waveform(cx))
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if is_recording {
                        tokens.recording
                    } else {
                        tokens.text_secondary
                    })
                    .child(format_elapsed_ms(snap.elapsed_ms)),
            )
            .child(
                h_flex()
                    .items_center()
                    .justify_center()
                    .gap(px(24.0))
                    .children(is_recording.then(|| {
                        div()
                            .id("pause-live-record")
                            .size(px(56.0))
                            .rounded_full()
                            .bg(tokens.bg_elevated)
                            .border_1()
                            .border_color(tokens.border)
                            .shadow_xs()
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|s| s.bg(tokens.bg_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_pause_recording(cx);
                            }))
                            .child(
                                Icon::new(if is_paused {
                                    IconName::Play
                                } else {
                                    IconName::Pause
                                })
                                .size(px(20.0))
                                .text_color(tokens.text_primary),
                            )
                    }))
                    .child(
                        div()
                            .id(if is_recording {
                                "stop-live-record"
                            } else {
                                "start-live-record"
                            })
                            .size(px(64.0))
                            .rounded_full()
                            .bg(tokens.recording)
                            .shadow_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if is_recording {
                                    this.stop_recording(cx);
                                } else {
                                    this.start_recording(cx);
                                }
                            }))
                            .child(
                                div()
                                    .size(px(24.0))
                                    .bg(white())
                                    .rounded(if is_recording { px(6.0) } else { px(999.0) }),
                            ),
                    ),
            )
            .children((!is_recording).then(|| {
                let is_mic = self.source_kind == CaptureSourceKind::Microphone;
                h_flex()
                    .p(px(3.0))
                    .gap(px(2.0))
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_tertiary)
                    .child(
                        h_flex()
                            .id("live-src-mic")
                            .h(px(30.0))
                            .px(px(12.0))
                            .gap(px(6.0))
                            .items_center()
                            .rounded(tokens.radius_xs)
                            .when(is_mic, |this| {
                                this.bg(tokens.bg_elevated)
                                    .shadow_2xs()
                                    .text_color(tokens.text_primary)
                            })
                            .when(!is_mic, |this| {
                                this.text_color(tokens.text_secondary)
                                    .hover(|s| s.text_color(tokens.text_primary))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.source_kind = CaptureSourceKind::Microphone;
                                cx.notify();
                            }))
                            .child(Icon::new(IconName::Mic).xsmall())
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(tr("live.microphone", "Microphone")),
                            ),
                    )
                    .child(
                        h_flex()
                            .id("live-src-sys")
                            .h(px(30.0))
                            .px(px(12.0))
                            .gap(px(6.0))
                            .items_center()
                            .rounded(tokens.radius_xs)
                            .when(!is_mic, |this| {
                                this.bg(tokens.bg_elevated)
                                    .shadow_2xs()
                                    .text_color(tokens.text_primary)
                            })
                            .when(is_mic, |this| {
                                this.text_color(tokens.text_secondary)
                                    .hover(|s| s.text_color(tokens.text_primary))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.source_kind = CaptureSourceKind::SystemAudio;
                                cx.notify();
                            }))
                            .child(Icon::new(IconName::Monitor).xsmall())
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(tr("live.system_audio", "System Audio")),
                            ),
                    )
            }))
            .children(self.capture_error.clone().map(|err| {
                div()
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.danger_bg)
                    .border_1()
                    .border_color(tokens.danger_border)
                    .text_xs()
                    .text_color(tokens.danger)
                    .child(err)
            }))
            .child(
                div()
                    .text_sm()
                    .text_color(tokens.text_muted)
                    .child(status_text),
            )
    }

    fn render_batch_import_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;

        if self.queue_items.is_empty() {
            return v_flex()
                .w_full()
                .h_full()
                .px(px(16.0))
                .pt(px(16.0))
                .pb(px(8.0))
                .child(
                    v_flex()
                        .id("batch-dropzone")
                        .flex_1()
                        .min_h(px(280.0))
                        .px(px(20.0))
                        .py(px(32.0))
                        .gap(px(16.0))
                        .items_center()
                        .justify_center()
                        .rounded(tokens.radius_xl)
                        .border_2()
                        .border_dashed()
                        .border_color(tokens.border_hover)
                        .bg(tokens.bg_secondary)
                        .hover(|s| s.border_color(tokens.brand).bg(tokens.brand_light))
                        .on_drop(cx.listener(|this, paths: &ExternalPaths, _window, cx| {
                            this.enqueue_paths(paths.paths().to_vec(), cx);
                        }))
                        .child(
                            div()
                                .size(px(48.0))
                                .rounded(tokens.radius_md)
                                .bg(tokens.bg_elevated)
                                .border_1()
                                .border_color(tokens.border)
                                .shadow_xs()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Upload)
                                        .size(px(22.0))
                                        .text_color(tokens.text_secondary),
                                ),
                        )
                        .child(
                            v_flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tokens.text_primary)
                                        .child(tr("batch.drop_title", "Drop audio or video files")),
                                )
                                .child(div().text_xs().text_color(tokens.text_secondary).child(
                                    tr(
                                        "batch.drop_hint",
                                        "Import local media files or paste a stream URL.",
                                    ),
                                )),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new("batch-import-files")
                                        .outline()
                                        .small()
                                        .icon(IconName::Plus)
                                        .label(tr("batch.select_files", "Import Files"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.pick_media_files(cx);
                                        })),
                                )
                                .child(
                                    Button::new("batch-import-url")
                                        .ghost()
                                        .small()
                                        .icon(IconName::Globe)
                                        .label(tr("batch.url", "URL"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_url_modal(window, cx);
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .pt_2()
                                .text_xs()
                                .text_color(tokens.text_muted)
                                .child("MP3 · WAV · M4A · MP4 · MKV · FLAC · OGG"),
                        ),
                )
                .into_any_element();
        }

        let summary = cx
            .try_global::<RuntimeGlobal>()
            .map(|rt| rt.runtime.batch().summary())
            .unwrap_or_default();
        let pct = if summary.total > 0 {
            ((summary.completed as f32 / summary.total as f32) * 100.0).round()
        } else {
            0.0
        };
        let (status_pill, pill_bg, pill_fg) = if summary.running > 0 {
            ("Processing", tokens.info_bg, tokens.info)
        } else if summary.failed > 0 {
            ("Attention", tokens.danger_bg, tokens.danger)
        } else if summary.completed == summary.total && summary.total > 0 {
            ("Complete", tokens.success_bg, tokens.success)
        } else {
            ("Queued", tokens.bg_tertiary, tokens.text_secondary)
        };

        v_flex()
            .id("batch-queue-dropzone")
            .w_full()
            .h_full()
            .px(px(16.0))
            .pt(px(14.0))
            .pb(px(8.0))
            .gap(px(12.0))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _window, cx| {
                this.enqueue_paths(paths.paths().to_vec(), cx);
            }))
            .child(
                v_flex()
                    .p(px(12.0))
                    .gap(px(10.0))
                    .rounded(tokens.radius_lg)
                    .bg(tokens.bg_elevated)
                    .border_1()
                    .border_color(tokens.border)
                    .shadow_xs()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(tokens.text_primary)
                                            .child(format!("Queue ({})", summary.total)),
                                    )
                                    .child(
                                        div()
                                            .px(px(8.0))
                                            .py(px(2.0))
                                            .rounded_full()
                                            .bg(pill_bg)
                                            .text_color(pill_fg)
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(status_pill),
                                    ),
                            )
                            .children((summary.completed + summary.failed > 0).then(|| {
                                Button::new("batch-clear-done")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("batch.clear_completed", "Clear"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                                            rt.runtime.batch().clear_completed();
                                            this.sync_queue(cx);
                                        }
                                    }))
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().flex_1().child(Progress::new("batch-overall").value(pct)))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(tokens.text_secondary)
                                    .child(format!("{pct:.0}%")),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("batch-import-files")
                                    .outline()
                                    .xsmall()
                                    .flex_1()
                                    .icon(IconName::Plus)
                                    .label(tr("batch.select_files", "Add Files"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.pick_media_files(cx);
                                    })),
                            )
                            .child(
                                Button::new("batch-import-url")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Globe)
                                    .label(tr("batch.url", "URL"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_url_modal(window, cx);
                                    })),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .id("batch-queue-items-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap(px(8.0))
                    .children(self.queue_items.iter().map(|item| {
                        let id_run = item.id.clone();
                        let id_remove = item.id.clone();
                        let (status_text, status_color, progress) = match &item.status {
                            BatchQueueStatus::Queued => ("Queued".to_string(), tokens.text_muted, None),
                            BatchQueueStatus::Running { progress_pct } => (
                                format!("{progress_pct}%"),
                                tokens.info,
                                Some(*progress_pct as f32),
                            ),
                            BatchQueueStatus::Completed { .. } => {
                                ("Done".to_string(), tokens.success, None)
                            }
                            BatchQueueStatus::Failed { .. } => {
                                ("Failed".to_string(), tokens.danger, None)
                            }
                            BatchQueueStatus::Cancelled => {
                                ("Cancelled".to_string(), tokens.text_muted, None)
                            }
                        };
                        let open_history_id = match &item.status {
                            BatchQueueStatus::Completed { history_id } => Some(history_id.clone()),
                            _ => None,
                        };

                        v_flex()
                            .p(px(10.0))
                            .gap(px(6.0))
                            .rounded(tokens.radius_md)
                            .bg(tokens.bg_elevated)
                            .border_1()
                            .border_color(tokens.border)
                            .shadow_2xs()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(SharedString::from(item.title.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(status_color)
                                            .child(status_text),
                                    ),
                            )
                            .children(progress.map(|pct| {
                                Progress::new(SharedString::from(format!("q-prog-{}", item.id)))
                                    .value(pct)
                            }))
                            .child(
                                h_flex()
                                    .justify_end()
                                    .gap_1()
                                    .children(open_history_id.clone().map(|hid| {
                                        let title = item.title.clone();
                                        Button::new(SharedString::from(format!(
                                            "q-open-{}",
                                            item.id
                                        )))
                                        .ghost()
                                        .xsmall()
                                        .label(tr("common.open", "Open"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.workbench.update(cx, |wb, cx| {
                                                wb.load_history_item(
                                                    &hid,
                                                    SharedString::from(title.clone()),
                                                    cx,
                                                );
                                            });
                                        }))
                                    }))
                                    .children(open_history_id.is_none().then(|| {
                                        Button::new(SharedString::from(format!(
                                            "q-import-{}",
                                            item.id
                                        )))
                                        .outline()
                                        .xsmall()
                                        .label(tr("batch.process", "Process"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.import_queue_item_to_history(&id_run, cx);
                                        }))
                                    }))
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "q-rm-{}",
                                            item.id
                                        )))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Close)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                                                rt.runtime.batch().remove(&id_remove);
                                                this.sync_queue(cx);
                                            }
                                        })),
                                    ),
                            )
                    })),
            )
            .into_any_element()
    }

    fn render_parameter_capsule_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let model_label = if self.options.model_id.trim().is_empty()
            || self.options.model_id.eq_ignore_ascii_case("auto")
        {
            "Local ASR".to_string()
        } else {
            self.options.model_id.clone()
        };
        let lang_label = if self.options.source_language.eq_ignore_ascii_case("auto") {
            "Auto".to_string()
        } else {
            self.options.source_language.to_uppercase()
        };
        let trans_label = self
            .options
            .translation_target
            .as_deref()
            .unwrap_or("Off")
            .to_uppercase();
        let is_open = self.options_popover_open;

        v_flex()
            .w_full()
            .px(px(20.0))
            .pt(px(12.0))
            .pb(px(18.0))
            .gap(px(10.0))
            .flex_shrink_0()
            .children(is_open.then(|| {
                v_flex()
                    .id("parameter-settings-popover")
                    .w_full()
                    .p(px(14.0))
                    .gap(px(12.0))
                    .rounded(tokens.radius_lg)
                    .bg(tokens.bg_elevated)
                    .border_1()
                    .border_color(tokens.border)
                    .shadow_lg()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                v_flex()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(tr("options.language", "Language")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(tokens.text_muted)
                                            .child("Source speech language"),
                                    ),
                            )
                            .child(
                                Button::new("opt-source-lang")
                                    .outline()
                                    .xsmall()
                                    .label(lang_label.clone())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cycle_source_language(cx);
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                v_flex()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(tr("options.translation", "Live Translation")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(tokens.text_muted)
                                            .child("Bilingual target language"),
                                    ),
                            )
                            .child(
                                Button::new("opt-translation-target")
                                    .outline()
                                    .xsmall()
                                    .label(trans_label)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cycle_translation_target(cx);
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                v_flex()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(tr("options.diarization", "Speaker Diarization")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(tokens.text_muted)
                                            .child("Distinguish speakers automatically"),
                                    ),
                            )
                            .child(
                                Switch::new("opt-diarization")
                                    .checked(self.options.enable_diarization)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.options.enable_diarization = *checked;
                                        if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                                            let _ = rt.runtime.set_app_setting(
                                                "enableSpeakerDiarization",
                                                &json!(*checked),
                                            );
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                v_flex()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(tr("options.auto_polish", "Auto Polish")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(tokens.text_muted)
                                            .child("Polish transcript after completion"),
                                    ),
                            )
                            .child(
                                Switch::new("opt-auto-polish")
                                    .checked(self.options.auto_polish)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.options.auto_polish = *checked;
                                        if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                                            let _ = rt
                                                .runtime
                                                .set_app_setting("autoPolish", &json!(*checked));
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
            }))
            .child(
                h_flex().w_full().justify_center().child(
                    h_flex()
                        .id("parameter-settings-trigger")
                        .h(px(34.0))
                        .px(px(14.0))
                        .gap(px(8.0))
                        .items_center()
                        .rounded_full()
                        .bg(if is_open {
                            tokens.bg_hover
                        } else {
                            tokens.bg_elevated
                        })
                        .border_1()
                        .border_color(if is_open {
                            tokens.border_hover
                        } else {
                            tokens.border
                        })
                        .shadow_xs()
                        .hover(|s| s.bg(tokens.bg_subtle).border_color(tokens.border_hover))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_options_popover(cx);
                        }))
                        .child(
                            div()
                                .size(px(7.0))
                                .rounded_full()
                                .bg(tokens.success)
                                .flex_shrink_0(),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(tokens.text_primary)
                                .child(SharedString::from(model_label)),
                        )
                        .child(div().text_xs().text_color(tokens.text_muted).child("/"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(tokens.text_secondary)
                                .child(SharedString::from(lang_label)),
                        )
                        .child(
                            Icon::new(if is_open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronUp
                            })
                            .xsmall()
                            .text_color(tokens.text_muted),
                        ),
                ),
            )
    }
}

impl Render for CreateWorkspaceView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let active_pane = match self.active_section {
            CreateSection::LiveRecord => self.render_live_record_pane(cx).into_any_element(),
            CreateSection::BatchImport => self.render_batch_import_pane(cx).into_any_element(),
        };

        h_flex()
            .size_full()
            .items_stretch()
            .bg(tokens.bg_secondary)
            .child(
                v_flex()
                    .id("create-left-column")
                    .w(px(LEFT_PANEL_WIDTH))
                    .flex_shrink_0()
                    .h_full()
                    .bg(tokens.bg_secondary)
                    .child(self.render_segmented_header(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_hidden()
                            .child(active_pane),
                    )
                    .child(self.render_parameter_capsule_footer(cx)),
            )
            .child(MainWorkspaceStage::new().child(self.workbench.clone()))
    }
}

fn format_elapsed_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}
