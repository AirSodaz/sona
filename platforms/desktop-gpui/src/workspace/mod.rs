pub mod url_stream_modal;

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, Bounds, Context, Entity, ExternalPaths, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Task, Window, canvas, div, fill, point, px, size,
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

use crate::components::FloatingIsland;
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

/// Interactive `Create` workspace uniting live microphone/loopback recording
/// with a real-time waveform canvas, drag-and-drop/dialog batch & URL stream
/// import with a grouped queue sidebar, transcription options bar, and the
/// right-hand `TranscriptWorkbench`.
pub struct CreateWorkspaceView {
    app_state: Entity<AppState>,
    workbench: Entity<TranscriptWorkbench>,
    active_section: CreateSection,
    source_kind: CaptureSourceKind,
    capture_snapshot: LiveCaptureSnapshot,
    capture_error: Option<SharedString>,
    options: TranscriptionOptionsSnapshot,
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
            queue_items,
            _meter_task: None,
        }
    }

    pub fn active_section(&self) -> CreateSection {
        self.active_section
    }

    pub fn set_active_section(&mut self, section: CreateSection, cx: &mut Context<Self>) {
        self.active_section = section;
        cx.notify();
    }

    pub fn options(&self) -> &TranscriptionOptionsSnapshot {
        &self.options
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
            tokens.border
        };
        let idle_color = tokens.border_subtle;

        div()
            .w_full()
            .h(px(44.0))
            .px_2()
            .py_1()
            .rounded(tokens.radius_xs)
            .bg(tokens.bg_secondary)
            .border_1()
            .border_color(tokens.border_subtle)
            .child(
                canvas(
                    move |_bounds, _window, _cx| (),
                    move |bounds: Bounds<gpui_kit::Pixels>, _state, window, _cx| {
                        let count = bars.len().max(1);
                        let gap = px(3.0);
                        let total_gap = gap * (count.saturating_sub(1) as f32);
                        let bar_w = ((bounds.size.width - total_gap) / count as f32).max(px(2.0));
                        let max_h = bounds.size.height.max(px(4.0));

                        for (idx, level) in bars.iter().enumerate() {
                            let normalized = level.clamp(0.08, 1.0);
                            let h = max_h * normalized;
                            let x = bounds.origin.x + (bar_w + gap) * idx as f32;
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

    fn render_live_record_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let snap = &self.capture_snapshot;
        let expanded = self.active_section == CreateSection::LiveRecord || snap.is_recording;

        FloatingIsland::new()
            .with_padding(14.0)
            .child(
                h_flex()
                    .id("create-live-header")
                    .justify_between()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_active_section(CreateSection::LiveRecord, cx);
                    }))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Icon::new(IconName::Mic).small().text_color(
                                if snap.is_recording {
                                    tokens.recording
                                } else {
                                    tokens.brand
                                },
                            ))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.text_primary)
                                    .child(tr("live.title", "Live Recording")),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if snap.is_recording {
                                tokens.recording
                            } else {
                                tokens.text_tertiary
                            })
                            .child(format_elapsed_ms(snap.elapsed_ms)),
                    ),
            )
            .child(v_flex().children(expanded.then(|| {
                v_flex()
                    .pt_3()
                    .gap_3()
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("live-src-mic")
                                    .ghost()
                                    .xsmall()
                                    .selected(self.source_kind == CaptureSourceKind::Microphone)
                                    .label(tr("live.microphone", "Microphone"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.source_kind = CaptureSourceKind::Microphone;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("live-src-sys")
                                    .ghost()
                                    .xsmall()
                                    .selected(self.source_kind == CaptureSourceKind::SystemAudio)
                                    .label(tr("live.system_audio", "System Audio"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.source_kind = CaptureSourceKind::SystemAudio;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(self.render_waveform(cx))
                    .children(
                        self.capture_error
                            .clone()
                            .map(|err| div().text_xs().text_color(tokens.danger).child(err)),
                    )
                    .child(if !snap.is_recording {
                        Button::new("start-live-record")
                            .primary()
                            .w_full()
                            .icon(IconName::Mic)
                            .label(tr("live.start", "Start Recording"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.start_recording(cx);
                            }))
                            .into_any_element()
                    } else {
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("pause-live-record")
                                    .outline()
                                    .flex_1()
                                    .label(if snap.is_paused {
                                        tr("live.resume", "Resume")
                                    } else {
                                        tr("live.pause", "Pause")
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_pause_recording(cx);
                                    })),
                            )
                            .child(
                                Button::new("stop-live-record")
                                    .danger()
                                    .flex_1()
                                    .label(tr("live.stop", "Stop"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.stop_recording(cx);
                                    })),
                            )
                            .into_any_element()
                    })
            })))
    }

    fn render_batch_import_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let summary = cx
            .try_global::<RuntimeGlobal>()
            .map(|rt| rt.runtime.batch().summary())
            .unwrap_or_default();

        FloatingIsland::new()
            .with_padding(14.0)
            .child(
                h_flex()
                    .id("create-batch-header")
                    .justify_between()
                    .mb_2()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_active_section(CreateSection::BatchImport, cx);
                    }))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Icon::new(IconName::Upload).small().text_color(tokens.brand))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.text_primary)
                                    .child(tr("batch.title", "Batch Import")),
                            ),
                    )
                    .children((summary.total > 0).then(|| {
                        div()
                            .text_xs()
                            .text_color(tokens.text_tertiary)
                            .child(format!("{} items", summary.total))
                    })),
            )
            .child(
                v_flex()
                    .id("batch-dropzone")
                    .w_full()
                    .p_3()
                    .gap_2()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border_subtle)
                    .on_drop(cx.listener(|this, paths: &ExternalPaths, _window, cx| {
                        this.enqueue_paths(paths.paths().to_vec(), cx);
                    }))
                    .child(div().text_xs().text_color(tokens.text_secondary).child(tr(
                        "batch.drop_hint",
                        "Drop audio or video files here, or import a stream URL.",
                    )))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("batch-import-files")
                                    .outline()
                                    .small()
                                    .flex_1()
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
                    ),
            )
            .child(self.render_queue_list(cx))
    }

    fn render_queue_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        if self.queue_items.is_empty() {
            return div().into_any_element();
        }

        let summary = cx
            .try_global::<RuntimeGlobal>()
            .map(|rt| rt.runtime.batch().summary())
            .unwrap_or_default();

        v_flex()
            .pt_3()
            .gap_2()
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(tokens.text_secondary)
                            .child(format!(
                                "Queued: {} · Done: {}",
                                summary.queued + summary.running,
                                summary.completed
                            )),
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
                v_flex()
                    .gap_1()
                    .children(self.queue_items.iter().take(6).map(|item| {
                        let id_run = item.id.clone();
                        let id_remove = item.id.clone();
                        let (status_text, progress) = match &item.status {
                            BatchQueueStatus::Queued => ("Queued".to_string(), None),
                            BatchQueueStatus::Running { progress_pct } => {
                                (format!("{progress_pct}%"), Some(*progress_pct as f32))
                            }
                            BatchQueueStatus::Completed { .. } => ("Done".to_string(), Some(100.0)),
                            BatchQueueStatus::Failed { .. } => ("Failed".to_string(), None),
                            BatchQueueStatus::Cancelled => ("Cancelled".to_string(), None),
                        };
                        let open_history_id = match &item.status {
                            BatchQueueStatus::Completed { history_id } => Some(history_id.clone()),
                            _ => None,
                        };

                        v_flex()
                            .p_2()
                            .gap_1()
                            .rounded(tokens.radius_xs)
                            .bg(tokens.bg_secondary)
                            .border_1()
                            .border_color(tokens.border_subtle)
                            .child(
                                h_flex()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_1()
                                            .overflow_hidden()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(SharedString::from(item.title.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(tokens.text_tertiary)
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
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.workbench.update(cx, |wb, cx| {
                                                    wb.load_history_item(
                                                        &hid,
                                                        SharedString::from(title.clone()),
                                                        cx,
                                                    );
                                                });
                                            }),
                                        )
                                    }))
                                    .children(open_history_id.is_none().then(|| {
                                        Button::new(SharedString::from(format!(
                                            "q-import-{}",
                                            item.id
                                        )))
                                        .ghost()
                                        .xsmall()
                                        .label(tr("batch.process", "Process"))
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.import_queue_item_to_history(&id_run, cx);
                                            }),
                                        )
                                    }))
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "q-rm-{}",
                                            item.id
                                        )))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Close)
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                                                    rt.runtime.batch().remove(&id_remove);
                                                    this.sync_queue(cx);
                                                }
                                            }),
                                        ),
                                    ),
                            )
                    })),
            )
            .into_any_element()
    }

    fn render_options_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let trans_label = self
            .options
            .translation_target
            .as_deref()
            .unwrap_or("Off")
            .to_uppercase();

        FloatingIsland::new().with_padding(12.0).child(
            v_flex()
                .gap_2()
                .child(
                    h_flex()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(tokens.text_secondary)
                                .child(tr("options.language", "Language")),
                        )
                        .child(
                            Button::new("opt-source-lang")
                                .ghost()
                                .xsmall()
                                .label(self.options.source_language.to_uppercase())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cycle_source_language(cx);
                                })),
                        ),
                )
                .child(
                    h_flex()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(tokens.text_secondary)
                                .child(tr("options.translation", "Live Translation")),
                        )
                        .child(
                            Button::new("opt-translation-target")
                                .ghost()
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
                        .child(
                            div()
                                .text_xs()
                                .text_color(tokens.text_secondary)
                                .child(tr("options.diarization", "Speaker Diarization")),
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
                        .child(
                            div()
                                .text_xs()
                                .text_color(tokens.text_secondary)
                                .child(tr("options.auto_polish", "Auto Polish")),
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
                ),
        )
    }
}

impl Render for CreateWorkspaceView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        h_flex()
            .size_full()
            .items_stretch()
            .gap_3()
            .p_3()
            .bg(tokens.bg_primary)
            .child(
                v_flex()
                    .id("create-left-column")
                    .w(px(340.0))
                    .flex_shrink_0()
                    .h_full()
                    .gap_3()
                    .overflow_y_scroll()
                    .child(self.render_live_record_card(cx))
                    .child(self.render_batch_import_card(cx))
                    .child(div().flex_1())
                    .child(self.render_options_bar(cx)),
            )
            .child(v_flex().flex_1().h_full().child(self.workbench.clone()))
    }
}

fn format_elapsed_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}
