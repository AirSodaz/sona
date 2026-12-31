use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, FontStyle, FontWeight, HighlightStyle,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, StrikethroughStyle, Styled as _, StyledText, Subscription,
    UnderlineStyle, Window, div, px,
};
use sona_core::history::TranscriptSnapshotMetadata;
use sona_core::transcription::transcript::TranscriptSegment;

use super::rich_editor::{
    EditorToolbar, InlineFormatFlags, SegmentEditor, SegmentEditorEvent, parse_lexical_html,
    serialize_lexical_html,
};
use crate::components::{AudioPlayerBar, open_export_dialog};
use crate::i18n::tr;
use crate::runtime::RuntimeGlobal;
use crate::theme::SonaTheme;

/// Full stateful transcript editing workbench aligned 1:1 with Tauri's
/// `TranscriptWorkbench` + `TranscriptEditor`:
/// - Direct `bg_primary` reading surface (no nested outer card border);
/// - 54px minimalist header with icon, title, autosave status, and icon actions;
/// - Centered floating `EditorToolbar` when editing a segment;
/// - Clean borderless 3-column reading layout (`64px` timestamp gutter | wide
///   17px relaxed-line-height prose | speaker pill & translation);
/// - Floating bottom-right word-count badge + native `AudioPlayerBar`.
pub struct TranscriptWorkbench {
    history_id: Option<String>,
    title: SharedString,
    segments: Vec<TranscriptSegment>,
    editing_segment_id: Option<String>,
    active_editor: Option<Entity<SegmentEditor>>,
    editor_subscription: Option<Subscription>,
    search_input: Entity<InputState>,
    search_query: String,
    show_search: bool,
    show_summary: bool,
    show_versions: bool,
    summary_markdown: Option<SharedString>,
    snapshots: Vec<TranscriptSnapshotMetadata>,
    audio_path: Option<PathBuf>,
    is_dirty: bool,
    _subscriptions: Vec<Subscription>,
}

impl TranscriptWorkbench {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("common.search_placeholder", "Search transcript…"))
        });
        let search_sub = cx.subscribe_in(&search_input, window, |this, state, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.search_query = state.read(cx).value().to_string();
                cx.notify();
            }
        });

        Self {
            history_id: None,
            title: tr("transcript.untitled", "Untitled Transcript"),
            segments: Vec::new(),
            editing_segment_id: None,
            active_editor: None,
            editor_subscription: None,
            search_input,
            search_query: String::new(),
            show_search: false,
            show_summary: false,
            show_versions: false,
            summary_markdown: None,
            snapshots: Vec::new(),
            audio_path: None,
            is_dirty: false,
            _subscriptions: vec![search_sub],
        }
    }

    pub fn segments(&self) -> &[TranscriptSegment] {
        &self.segments
    }

    pub fn active_editor(&self) -> Option<&Entity<SegmentEditor>> {
        self.active_editor.as_ref()
    }

    #[cfg(feature = "driver")]
    #[allow(clippy::too_many_arguments)]
    pub fn apply_driver_state(
        &mut self,
        history_id: Option<String>,
        title: SharedString,
        segments: Vec<TranscriptSegment>,
        show_search: bool,
        search_query: String,
        show_summary: bool,
        summary_markdown: Option<SharedString>,
        show_versions: bool,
        snapshots: Vec<TranscriptSnapshotMetadata>,
        cx: &mut Context<Self>,
    ) {
        self.history_id = history_id;
        self.title = title;
        self.segments = segments;
        self.show_search = show_search;
        self.search_query = search_query;
        self.show_summary = show_summary;
        self.summary_markdown = summary_markdown;
        self.show_versions = show_versions;
        self.snapshots = snapshots;
        self.editing_segment_id = None;
        self.active_editor = None;
        self.editor_subscription = None;
        self.is_dirty = false;
        cx.notify();
    }

    pub fn load_segments(
        &mut self,
        history_id: Option<String>,
        title: impl Into<SharedString>,
        segments: Vec<TranscriptSegment>,
        cx: &mut Context<Self>,
    ) {
        self.history_id = history_id;
        self.title = title.into();
        self.segments = segments;
        self.editing_segment_id = None;
        self.active_editor = None;
        self.editor_subscription = None;
        self.is_dirty = false;
        cx.notify();
    }

    /// Loads a persisted history item's transcript, snapshots, and retained
    /// audio track directly from `DesktopRuntime`.
    pub fn load_history_item(
        &mut self,
        history_id: &str,
        title: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
            return;
        };
        let rt = rt_global.runtime.clone();
        let segments = rt
            .load_history_transcript(history_id)
            .ok()
            .flatten()
            .unwrap_or_default();
        let snapshots = rt.list_transcript_snapshots(history_id).unwrap_or_default();
        let audio_path = rt.resolve_history_audio_path(history_id).ok().flatten();
        if let Some(ref path) = audio_path {
            let _ = rt.player().load(path.clone());
        } else {
            let _ = rt.player().stop();
        }

        self.history_id = Some(history_id.to_string());
        self.title = title.into();
        self.segments = segments;
        self.snapshots = snapshots;
        self.audio_path = audio_path;
        self.editing_segment_id = None;
        self.active_editor = None;
        self.editor_subscription = None;
        self.is_dirty = false;
        cx.notify();
    }

    pub fn start_editing(&mut self, segment_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(seg) = self.segments.iter().find(|s| s.id == segment_id) else {
            return;
        };
        let html = seg.text.clone();
        let seg_id_owned = seg.id.clone();

        let editor = cx.new(|cx| SegmentEditor::new(seg_id_owned.clone(), &html, window, cx));
        let sub = cx.subscribe_in(&editor, window, |this, _, event, window, cx| match event {
            SegmentEditorEvent::Changed { segment_id, html } => {
                if let Some(seg) = this.segments.iter_mut().find(|s| s.id == *segment_id) {
                    seg.text = html.clone();
                    this.is_dirty = true;
                }
                cx.notify();
            }
            SegmentEditorEvent::SplitRequested {
                segment_id,
                left_html,
                right_html,
            } => {
                this.split_segment(segment_id, left_html, right_html, window, cx);
            }
            SegmentEditorEvent::MergePreviousRequested { segment_id } => {
                this.merge_segment_with_previous(segment_id, window, cx);
            }
            SegmentEditorEvent::Committed { segment_id, html } => {
                if let Some(seg) = this.segments.iter_mut().find(|s| s.id == *segment_id) {
                    seg.text = html.clone();
                    this.is_dirty = true;
                }
                this.editing_segment_id = None;
                this.active_editor = None;
                this.editor_subscription = None;
                this.persist_if_backed(cx);
                cx.notify();
            }
        });

        self.editing_segment_id = Some(seg_id_owned);
        self.active_editor = Some(editor);
        self.editor_subscription = Some(sub);
        cx.notify();
    }

    fn split_segment(
        &mut self,
        segment_id: &str,
        left_html: &str,
        right_html: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.segments.iter().position(|s| s.id == segment_id) else {
            return;
        };
        let original = self.segments[ix].clone();
        let left_len = parse_lexical_html(left_html).len().max(1);
        let right_len = parse_lexical_html(right_html).len().max(1);
        let ratio = left_len as f64 / (left_len + right_len) as f64;
        let mid_time = original.start + (original.end - original.start) * ratio;

        self.segments[ix].text = left_html.to_string();
        self.segments[ix].end = mid_time;
        self.segments[ix].tokens = None;

        let new_id = next_segment_id();
        let mut right_seg = original;
        right_seg.id = new_id.clone();
        right_seg.text = right_html.to_string();
        right_seg.start = mid_time;
        right_seg.tokens = None;

        self.segments.insert(ix + 1, right_seg);
        self.is_dirty = true;
        self.persist_if_backed(cx);
        self.start_editing(&new_id, window, cx);
    }

    fn merge_segment_with_previous(
        &mut self,
        segment_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.segments.iter().position(|s| s.id == segment_id) else {
            return;
        };
        if ix == 0 {
            return;
        }
        let current = self.segments.remove(ix);
        let prev = &mut self.segments[ix - 1];
        let mut prev_doc = parse_lexical_html(&prev.text);
        let curr_doc = parse_lexical_html(&current.text);
        prev_doc.merge_with(&curr_doc);
        prev.text = serialize_lexical_html(&prev_doc);
        prev.end = current.end.max(prev.end);
        prev.tokens = None;
        let target_id = prev.id.clone();

        self.is_dirty = true;
        self.persist_if_backed(cx);
        self.start_editing(&target_id, window, cx);
    }

    pub fn persist_if_backed(&mut self, cx: &mut Context<Self>) {
        if !self.is_dirty {
            return;
        }
        let Some(history_id) = self.history_id.clone() else {
            return;
        };
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
            match rt_global
                .runtime
                .update_history_transcript(history_id, self.segments.clone())
            {
                Ok(_) => {
                    self.is_dirty = false;
                }
                Err(err) => {
                    log::warn!("[TranscriptWorkbench] Failed to persist transcript edit: {err}");
                }
            }
        }
    }

    fn seek_to_seconds(&self, seconds: f64, cx: &App) {
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
            let ms = (seconds.max(0.0) * 1000.0).round() as u64;
            let _ = rt_global.runtime.player().seek_ms(ms);
        }
    }

    fn total_word_count(&self) -> usize {
        self.segments
            .iter()
            .map(|seg| {
                let plain = parse_lexical_html(&seg.text);
                count_words_mixed(plain.plain_text())
            })
            .sum()
    }

    fn render_readonly_rich_text(&self, html: &str, cx: &App) -> StyledText {
        let tokens = SonaTheme::global(cx).tokens;
        let doc = parse_lexical_html(html);
        let text = doc.plain_text().to_string();
        let mut highlights: Vec<(std::ops::Range<usize>, HighlightStyle)> = Vec::new();

        for (range, flags) in doc.runs() {
            if flags.is_empty() {
                continue;
            }
            let style = HighlightStyle {
                font_weight: flags
                    .contains(InlineFormatFlags::BOLD)
                    .then_some(FontWeight::BOLD),
                font_style: flags
                    .contains(InlineFormatFlags::ITALIC)
                    .then_some(FontStyle::Italic),
                background_color: flags
                    .contains(InlineFormatFlags::CODE)
                    .then_some(tokens.bg_subtle),
                underline: flags
                    .contains(InlineFormatFlags::UNDERLINE)
                    .then_some(UnderlineStyle {
                        thickness: px(1.0),
                        color: Some(tokens.text_primary),
                        wavy: false,
                    }),
                strikethrough: flags.contains(InlineFormatFlags::STRIKETHROUGH).then_some(
                    StrikethroughStyle {
                        thickness: px(1.0),
                        color: Some(tokens.text_secondary),
                    },
                ),
                ..Default::default()
            };
            highlights.push((range, style));
        }

        let needle = self.search_query.trim().to_ascii_lowercase();
        if !needle.is_empty() {
            let lower = text.to_ascii_lowercase();
            let mut start_search = 0usize;
            while let Some(pos) = lower[start_search..].find(&needle) {
                let abs = start_search + pos;
                let end = (abs + needle.len()).min(text.len());
                if text.is_char_boundary(abs) && text.is_char_boundary(end) {
                    highlights.push((
                        abs..end,
                        HighlightStyle {
                            background_color: Some(tokens.search_highlight),
                            ..Default::default()
                        },
                    ));
                }
                start_search = abs + needle.len().max(1);
                if start_search >= lower.len() {
                    break;
                }
            }
        }

        StyledText::new(SharedString::from(text)).with_highlights(highlights)
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        h_flex()
            .w_full()
            .h(px(54.0))
            .justify_between()
            .items_center()
            .px(px(24.0))
            .border_b_1()
            .border_color(tokens.border)
            .flex_shrink_0()
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Icon::new(IconName::FileText)
                            .small()
                            .text_color(tokens.text_secondary),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_primary)
                            .child(self.title.clone()),
                    )
                    .children(self.is_dirty.then(|| {
                        div()
                            .text_xs()
                            .text_color(tokens.text_muted)
                            .child(tr("editor.unsaved", "Unsaved"))
                    })),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        Button::new("workbench-search-toggle")
                            .ghost()
                            .small()
                            .selected(self.show_search)
                            .icon(IconName::Search)
                            .tooltip(tr("common.search", "Search"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_search = !this.show_search;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("workbench-summary-toggle")
                            .ghost()
                            .small()
                            .selected(self.show_summary)
                            .icon(IconName::Sparkles)
                            .label(tr("summary.title", "Summary"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_summary = !this.show_summary;
                                if this.show_summary {
                                    this.show_versions = false;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("workbench-versions-toggle")
                            .ghost()
                            .small()
                            .selected(self.show_versions)
                            .icon(IconName::Clock)
                            .tooltip(tr("versions.title", "Version History"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_versions = !this.show_versions;
                                if this.show_versions {
                                    this.show_summary = false;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("workbench-export")
                            .ghost()
                            .small()
                            .icon(IconName::Download)
                            .label(tr("common.export", "Export…"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                open_export_dialog(
                                    this.title.to_string(),
                                    this.segments.clone(),
                                    window,
                                    cx,
                                );
                            })),
                    )
                    .children(self.is_dirty.then(|| {
                        Button::new("workbench-save")
                            .primary()
                            .small()
                            .label(tr("common.save", "Save"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.persist_if_backed(cx);
                                cx.notify();
                            }))
                    })),
            )
    }

    fn render_segments(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        if self.segments.is_empty() {
            return v_flex()
                .flex_1()
                .size_full()
                .items_center()
                .justify_center()
                .gap(px(14.0))
                .p(px(32.0))
                .child(
                    div()
                        .size(px(56.0))
                        .rounded(tokens.radius_lg)
                        .bg(tokens.bg_secondary)
                        .border_1()
                        .border_color(tokens.border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(IconName::Mic)
                                .large()
                                .text_color(tokens.text_muted),
                        ),
                )
                .child(
                    v_flex()
                        .items_center()
                        .gap(px(6.0))
                        .max_w(px(360.0))
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.text_primary)
                                .child(tr("transcript.empty_title", "Ready to transcribe")),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_center()
                                .text_color(tokens.text_secondary)
                                .child(tr(
                                    "transcript.empty_hint",
                                    "Start a live recording, drop media files, or open a transcript from Projects.",
                                )),
                        ),
                )
                .into_any_element();
        }

        let rows = self.segments.iter().map(|seg| {
            let seg_id = seg.id.clone();
            let seg_id_click = seg.id.clone();
            let start_sec = seg.start;
            let timestamp = format_timestamp(seg.start);
            let is_editing = self.editing_segment_id.as_deref() == Some(seg_id.as_str());
            let speaker = seg.speaker.as_ref().map(|sp| sp.label.clone());

            let content = if is_editing && let Some(editor) = self.active_editor.as_ref() {
                editor.clone().into_any_element()
            } else {
                div()
                    .id(SharedString::from(format!("seg-body-{seg_id}")))
                    .w_full()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(tokens.radius_xs)
                    .text_base()
                    .line_height(px(29.0))
                    .text_color(tokens.text_primary)
                    .hover(|s| s.bg(tokens.bg_subtle))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.start_editing(&seg_id_click, window, cx);
                    }))
                    .child(self.render_readonly_rich_text(&seg.text, cx))
                    .into_any_element()
            };

            let translation = seg
                .translation
                .as_ref()
                .filter(|t| !t.trim().is_empty())
                .map(|t| {
                    div()
                        .px(px(6.0))
                        .pt(px(2.0))
                        .text_sm()
                        .line_height(px(22.0))
                        .text_color(tokens.text_secondary)
                        .child(SharedString::from(t.clone()))
                });

            v_flex()
                .id(SharedString::from(format!("seg-row-{seg_id}")))
                .w_full()
                .max_w(px(860.0))
                .mx_auto()
                .px(px(16.0))
                .py(px(6.0))
                .rounded(tokens.radius_md)
                .when(is_editing, |this| this.bg(tokens.bg_subtle))
                .children(speaker.map(|sp| {
                    h_flex().pl(px(76.0)).pb(px(6.0)).child(
                        div()
                            .px(px(10.0))
                            .py(px(2.0))
                            .rounded_full()
                            .bg(tokens.bg_secondary)
                            .border_1()
                            .border_color(tokens.border_subtle)
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_secondary)
                            .child(SharedString::from(sp)),
                    )
                }))
                .child(
                    h_flex()
                        .w_full()
                        .items_start()
                        .gap(px(16.0))
                        .child(
                            div().w(px(60.0)).flex_shrink_0().pt(px(4.0)).child(
                                h_flex().justify_end().child(
                                    Button::new(SharedString::from(format!("seg-ts-{seg_id}")))
                                        .ghost()
                                        .xsmall()
                                        .label(SharedString::from(timestamp))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.seek_to_seconds(start_sec, cx);
                                        })),
                                ),
                            ),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(content)
                                .children(translation),
                        ),
                )
        });

        let word_count = self.total_word_count();

        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                v_flex()
                    .id("transcript-segments-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .px(px(16.0))
                    .pt(px(20.0))
                    .pb(px(72.0))
                    .gap(px(4.0))
                    .children(rows),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(16.0))
                    .right(px(24.0))
                    .h(px(28.0))
                    .px(px(10.0))
                    .rounded_full()
                    .bg(tokens.bg_elevated)
                    .border_1()
                    .border_color(tokens.border)
                    .shadow_sm()
                    .flex()
                    .items_center()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.text_secondary)
                    .child(format!("{word_count} words")),
            )
            .into_any_element()
    }
}

impl Render for TranscriptWorkbench {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let has_content = !self.segments.is_empty() || self.history_id.is_some();

        let toolbar = self
            .active_editor
            .as_ref()
            .map(|ed| EditorToolbar::new(ed.clone()));

        let search_bar = self.show_search.then(|| {
            h_flex()
                .w_full()
                .gap_2()
                .px(px(24.0))
                .py(px(8.0))
                .bg(tokens.bg_secondary)
                .border_b_1()
                .border_color(tokens.border)
                .child(
                    Input::new(&self.search_input)
                        .small()
                        .cleanable(true)
                        .prefix(Icon::new(IconName::Search).xsmall()),
                )
        });

        let side_drawer = if self.show_summary {
            let md = self
                .summary_markdown
                .clone()
                .unwrap_or_else(|| tr("summary.empty", "_No summary generated yet._"));
            Some(
                v_flex()
                    .w(px(300.0))
                    .flex_shrink_0()
                    .h_full()
                    .p(px(16.0))
                    .gap(px(10.0))
                    .border_l_1()
                    .border_color(tokens.border)
                    .bg(tokens.bg_subtle)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_secondary)
                            .child(tr("summary.title", "AI Summary")),
                    )
                    .child(TextView::markdown("transcript-summary-md", md)),
            )
        } else if self.show_versions {
            Some(
                v_flex()
                    .w(px(280.0))
                    .flex_shrink_0()
                    .h_full()
                    .p(px(16.0))
                    .gap(px(10.0))
                    .border_l_1()
                    .border_color(tokens.border)
                    .bg(tokens.bg_subtle)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_secondary)
                            .child(tr("versions.title", "Version History")),
                    )
                    .children(if self.snapshots.is_empty() {
                        vec![
                            div()
                                .text_xs()
                                .text_color(tokens.text_tertiary)
                                .child(tr("versions.empty", "No saved snapshots yet."))
                                .into_any_element(),
                        ]
                    } else {
                        self.snapshots
                            .iter()
                            .map(|snap| {
                                let label = snap
                                    .label
                                    .clone()
                                    .unwrap_or_else(|| snap.reason.as_str().to_string());
                                v_flex()
                                    .p(px(10.0))
                                    .rounded(tokens.radius_sm)
                                    .bg(tokens.bg_elevated)
                                    .border_1()
                                    .border_color(tokens.border)
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(SharedString::from(label)),
                                    )
                                    .child(div().text_xs().text_color(tokens.text_tertiary).child(
                                        SharedString::from(format!(
                                            "{} segments",
                                            snap.segment_count
                                        )),
                                    ))
                                    .into_any_element()
                            })
                            .collect()
                    }),
            )
        } else {
            None
        };

        let player_bar = if self.audio_path.is_some() {
            cx.try_global::<RuntimeGlobal>()
                .map(|rt| AudioPlayerBar::new(rt.runtime.player().clone(), true))
        } else {
            None
        };

        v_flex()
            .size_full()
            .bg(tokens.bg_primary)
            .children(has_content.then(|| self.render_header(cx)))
            .children(toolbar)
            .children(search_bar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .items_stretch()
                    .child(self.render_segments(cx))
                    .children(side_drawer),
            )
            .children(player_bar)
    }
}

fn count_words_mixed(text: &str) -> usize {
    let mut words = 0usize;
    let mut in_latin = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            in_latin = false;
        } else if ('\u{4E00}'..='\u{9FFF}').contains(&ch)
            || ('\u{3040}'..='\u{30FF}').contains(&ch)
            || ('\u{AC00}'..='\u{D7AF}').contains(&ch)
        {
            words += 1;
            in_latin = false;
        } else if ch.is_alphanumeric() {
            if !in_latin {
                words += 1;
                in_latin = true;
            }
        } else {
            in_latin = false;
        }
    }
    words
}

fn format_timestamp(seconds: f64) -> String {
    let total = seconds.max(0.0).floor() as u64;
    let mins = total / 60;
    let secs = total % 60;
    format!("{mins:02}:{secs:02}")
}

fn next_segment_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!(
        "seg-{}-{seq}",
        sona_desktop_runtime::time::unix_timestamp_millis()
    )
}
