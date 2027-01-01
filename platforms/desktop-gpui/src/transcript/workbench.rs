use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, FontStyle, FontWeight,
    HighlightStyle, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    ParentElement as _, Pixels, Point, Render, SharedString, StatefulInteractiveElement as _,
    StrikethroughStyle, Styled as _, StyledText, Subscription, UnderlineStyle, Window, deferred,
    div, px, relative, transparent_black,
};
use sona_core::history::TranscriptSnapshotMetadata;
use sona_core::transcription::transcript::{SpeakerTag, TranscriptSegment};

use super::modals::{
    open_enroll_speaker_sample_modal, open_rename_modal, open_retranscribe_modal,
    open_speaker_review_modal, open_summary_modal, open_version_panel_modal,
};
use super::rich_editor::{
    EditorToolbar, InlineFormatFlags, SegmentEditor, SegmentEditorEvent, parse_lexical_html,
    serialize_lexical_html,
};
use crate::components::sona::{
    SonaButton, SonaContextMenu, SonaContextMenuItem, SonaPopoverSurface,
    SonaScrollableElement as _, SonaSwitch,
};
use crate::components::{AudioPlayerBar, open_export_dialog};
use crate::i18n::tr;
use crate::runtime::RuntimeGlobal;
use crate::theme::{
    FONT_SIZE_SM, FONT_SIZE_XS, RADIUS_MD, RADIUS_SM, SHADOW_LG, SHADOW_XL, SonaTheme,
    SonaThemeTokens, box_shadows, hsla_from_rgba,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeaderDropdown {
    Polish,
    Translate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TranslatePickerField {
    Source,
    Target,
}

#[derive(Debug, Clone)]
struct SegmentContextMenuState {
    segment_id: String,
    position: Point<Pixels>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SearchMatch {
    segment_id: String,
    in_translation: bool,
    start: usize,
    end: usize,
}

const POLISH_MODES: [(&str, &str); 6] = [
    ("standard", "Standard"),
    ("meeting", "Meeting Minutes"),
    ("interview", "Interview"),
    ("presentation", "Presentation"),
    ("technical", "Technical"),
    ("note", "Quick Note"),
];

const TRANSLATION_LANGUAGES: [(&str, &str, bool); 16] = [
    ("auto", "Auto detect", true),
    ("zh", "Chinese (Simplified)", true),
    ("zh-TW", "Chinese (Traditional)", true),
    ("en", "English", true),
    ("ja", "Japanese", true),
    ("ko", "Korean", true),
    ("fr", "French", true),
    ("de", "German", true),
    ("es", "Spanish", true),
    ("pt", "Portuguese", true),
    ("ru", "Russian", false),
    ("it", "Italian", false),
    ("ar", "Arabic", false),
    ("hi", "Hindi", false),
    ("nl", "Dutch", false),
    ("vi", "Vietnamese", false),
];

/// Full stateful transcript editing workbench aligned 1:1 with Tauri's
/// `TranscriptWorkbench` + `TranscriptEditor` + `SegmentItem` + `SearchUI`:
/// - Direct `bg_primary` reading surface (no nested outer card border);
/// - 52px minimalist header with icon, title, Rename/Summary/Speaker Review/Versions
///   modal triggers on the left, and Retranscribe/Polish dropdown/Translate dropdown/
///   Export/Close actions on the right;
/// - Centered floating `EditorToolbar` when editing a segment;
/// - Borderless 3-column reading layout (`60px` timestamp gutter | wide 18px
///   relaxed-line-height prose & inline-editable translation | hover actions &
///   inline delete confirmation popover);
/// - Speaker pill badge with speaker-correction popover & voiceprint enrollment;
/// - Right-click `SonaContextMenu` on segments;
/// - Floating bottom-center Search & Replace island + bottom-right word count pill +
///   native `AudioPlayerBar`.
pub struct TranscriptWorkbench {
    history_id: Option<String>,
    title: SharedString,
    icon: Option<String>,
    default_is_batch: bool,
    segments: Vec<TranscriptSegment>,
    editing_segment_id: Option<String>,
    active_editor: Option<Entity<SegmentEditor>>,
    editor_subscription: Option<Subscription>,
    editing_translation_id: Option<String>,
    translation_input: Entity<InputState>,
    // Header dropdowns
    open_header_dropdown: Option<HeaderDropdown>,
    polish_mode: String,
    polish_undo_segments: Option<Vec<TranscriptSegment>>,
    polish_redo_segments: Option<Vec<TranscriptSegment>>,
    show_translations: bool,
    realtime_translation: bool,
    source_language: String,
    target_language: String,
    translate_picker_field: Option<TranslatePickerField>,
    translate_lang_search_input: Entity<InputState>,
    translate_lang_query: String,
    // Segment-level popovers & menus
    speaker_menu_segment_id: Option<String>,
    speaker_menu_show_all: bool,
    delete_confirm_segment_id: Option<String>,
    context_menu: Option<SegmentContextMenuState>,
    // Floating Search & Replace island
    search_input: Entity<InputState>,
    replace_input: Entity<InputState>,
    search_query: String,
    replace_query: String,
    show_search: bool,
    show_replace: bool,
    case_sensitive: bool,
    include_translation: bool,
    active_match_index: usize,
    // Modals backing data
    summary_markdown: Option<SharedString>,
    snapshots: Vec<TranscriptSnapshotMetadata>,
    speaker_profiles: Vec<(String, String, usize)>,
    audio_path: Option<PathBuf>,
    active_segment_id: Option<String>,
    is_dirty: bool,
    status_notice: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl TranscriptWorkbench {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr("search.placeholder", "Find in transcript…"))
        });
        let replace_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("search.replace_placeholder", "Replace with…"))
        });
        let translation_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("editor.translation_placeholder", "Enter translation…"))
        });
        let translate_lang_search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("translation.search_placeholder", "Search languages…"))
        });

        let search_sub =
            cx.subscribe_in(
                &search_input,
                window,
                |this, state, event, _, cx| match event {
                    InputEvent::Change => {
                        this.search_query = state.read(cx).value().to_string();
                        this.active_match_index = 0;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        this.step_search_match(1);
                        cx.notify();
                    }
                    _ => {}
                },
            );

        let replace_sub =
            cx.subscribe_in(
                &replace_input,
                window,
                |this, state, event, _, cx| match event {
                    InputEvent::Change => {
                        this.replace_query = state.read(cx).value().to_string();
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        this.replace_current_match(cx);
                    }
                    _ => {}
                },
            );

        let translation_sub =
            cx.subscribe_in(&translation_input, window, |this, _, event, _, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.commit_translation_edit(cx);
                }
            });

        let lang_search_sub = cx.subscribe_in(
            &translate_lang_search_input,
            window,
            |this, state, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.translate_lang_query = state.read(cx).value().to_string();
                    cx.notify();
                }
            },
        );

        Self {
            history_id: None,
            title: tr("transcript.untitled", "Untitled Transcript"),
            icon: None,
            default_is_batch: false,
            segments: Vec::new(),
            editing_segment_id: None,
            active_editor: None,
            editor_subscription: None,
            editing_translation_id: None,
            translation_input,
            open_header_dropdown: None,
            polish_mode: "standard".to_string(),
            polish_undo_segments: None,
            polish_redo_segments: None,
            show_translations: true,
            realtime_translation: false,
            source_language: "auto".to_string(),
            target_language: "zh".to_string(),
            translate_picker_field: Some(TranslatePickerField::Target),
            translate_lang_search_input,
            translate_lang_query: String::new(),
            speaker_menu_segment_id: None,
            speaker_menu_show_all: false,
            delete_confirm_segment_id: None,
            context_menu: None,
            search_input,
            replace_input,
            search_query: String::new(),
            replace_query: String::new(),
            show_search: false,
            show_replace: false,
            case_sensitive: false,
            include_translation: false,
            active_match_index: 0,
            summary_markdown: None,
            snapshots: Vec::new(),
            speaker_profiles: vec![
                ("prof-alex".to_string(), "Alex Chen".to_string(), 3),
                ("prof-maya".to_string(), "Maya Lin".to_string(), 2),
                ("prof-david".to_string(), "David Park".to_string(), 4),
            ],
            audio_path: None,
            active_segment_id: None,
            is_dirty: false,
            status_notice: None,
            _subscriptions: vec![search_sub, replace_sub, translation_sub, lang_search_sub],
        }
    }

    pub fn segments(&self) -> &[TranscriptSegment] {
        &self.segments
    }

    pub fn active_editor(&self) -> Option<&Entity<SegmentEditor>> {
        self.active_editor.as_ref()
    }

    pub fn toggle_search(&mut self, open_replace: bool, cx: &mut Context<Self>) {
        self.show_search = true;
        if open_replace {
            self.show_replace = true;
        }
        self.dismiss_floating_menus();
        cx.notify();
    }

    fn dismiss_floating_menus(&mut self) {
        self.open_header_dropdown = None;
        self.speaker_menu_segment_id = None;
        self.speaker_menu_show_all = false;
        self.delete_confirm_segment_id = None;
        self.context_menu = None;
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
        _show_summary: bool,
        summary_markdown: Option<SharedString>,
        _show_versions: bool,
        snapshots: Vec<TranscriptSnapshotMetadata>,
        cx: &mut Context<Self>,
    ) {
        self.history_id = history_id;
        self.title = title;
        self.segments = segments;
        self.show_search = show_search;
        self.search_query = search_query;
        self.active_match_index = 0;
        self.summary_markdown = summary_markdown;
        self.snapshots = snapshots;
        self.editing_segment_id = None;
        self.active_editor = None;
        self.editor_subscription = None;
        self.editing_translation_id = None;
        self.dismiss_floating_menus();
        self.is_dirty = false;
        self.status_notice = None;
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
        self.editing_translation_id = None;
        self.dismiss_floating_menus();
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
        self.editing_translation_id = None;
        self.dismiss_floating_menus();
        self.is_dirty = false;
        cx.notify();
    }

    pub fn start_editing(&mut self, segment_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((seg_id_owned, html)) = self
            .segments
            .iter()
            .find(|s| s.id == segment_id)
            .map(|s| (s.id.clone(), s.text.clone()))
        else {
            return;
        };
        self.dismiss_floating_menus();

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

    fn start_editing_translation(
        &mut self,
        segment_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(initial) = self
            .segments
            .iter()
            .find(|s| s.id == segment_id)
            .map(|s| s.translation.clone().unwrap_or_default())
        else {
            return;
        };
        self.dismiss_floating_menus();
        self.show_translations = true;
        self.editing_translation_id = Some(segment_id.to_string());
        self.translation_input.update(cx, |st, cx| {
            st.set_value(initial, window, cx);
        });
        cx.notify();
    }

    fn commit_translation_edit(&mut self, cx: &mut Context<Self>) {
        let Some(seg_id) = self.editing_translation_id.take() else {
            return;
        };
        let next = self.translation_input.read(cx).value().trim().to_string();
        if let Some(seg) = self.segments.iter_mut().find(|s| s.id == seg_id) {
            seg.translation = (!next.is_empty()).then_some(next);
            seg.draft_translation = None;
            self.is_dirty = true;
        }
        self.persist_if_backed(cx);
        cx.notify();
    }

    fn cancel_translation_edit(&mut self, cx: &mut Context<Self>) {
        self.editing_translation_id = None;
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

    fn merge_segment_with_next(&mut self, segment_id: &str, cx: &mut Context<Self>) {
        let Some(ix) = self.segments.iter().position(|s| s.id == segment_id) else {
            return;
        };
        if ix + 1 >= self.segments.len() {
            return;
        }
        let next = self.segments.remove(ix + 1);
        let curr = &mut self.segments[ix];
        let mut curr_doc = parse_lexical_html(&curr.text);
        let next_doc = parse_lexical_html(&next.text);
        curr_doc.merge_with(&next_doc);
        curr.text = serialize_lexical_html(&curr_doc);
        curr.end = next.end.max(curr.end);
        if let (Some(a), Some(b)) = (curr.translation.as_mut(), next.translation.as_deref())
            && !b.trim().is_empty()
        {
            if !a.is_empty() {
                a.push(' ');
            }
            a.push_str(b.trim());
        } else if curr.translation.is_none() {
            curr.translation = next.translation;
        }
        curr.tokens = None;
        self.is_dirty = true;
        self.persist_if_backed(cx);
        cx.notify();
    }

    fn delete_segment(&mut self, segment_id: &str, cx: &mut Context<Self>) {
        self.segments.retain(|s| s.id != segment_id);
        if self.editing_segment_id.as_deref() == Some(segment_id) {
            self.editing_segment_id = None;
            self.active_editor = None;
            self.editor_subscription = None;
        }
        if self.delete_confirm_segment_id.as_deref() == Some(segment_id) {
            self.delete_confirm_segment_id = None;
        }
        self.is_dirty = true;
        self.persist_if_backed(cx);
        cx.notify();
    }

    fn assign_speaker_for_group(
        &mut self,
        source_group_id: &str,
        profile_id: &str,
        profile_name: &str,
        cx: &mut Context<Self>,
    ) {
        for seg in &mut self.segments {
            if seg
                .speaker
                .as_ref()
                .is_some_and(|s| s.id == source_group_id)
            {
                seg.speaker = Some(SpeakerTag {
                    id: profile_id.to_string(),
                    label: profile_name.to_string(),
                    kind: "profile".to_string(),
                    score: Some(1.0),
                });
            }
        }
        self.speaker_menu_segment_id = None;
        self.speaker_menu_show_all = false;
        self.is_dirty = true;
        self.persist_if_backed(cx);
        cx.notify();
    }

    fn reset_speaker_for_group(&mut self, source_group_id: &str, cx: &mut Context<Self>) {
        for seg in &mut self.segments {
            if seg
                .speaker
                .as_ref()
                .is_some_and(|s| s.id == source_group_id)
            {
                seg.speaker = Some(SpeakerTag {
                    id: "speaker-1".to_string(),
                    label: "Speaker 1".to_string(),
                    kind: "cluster".to_string(),
                    score: Some(0.6),
                });
            }
        }
        self.speaker_menu_segment_id = None;
        self.speaker_menu_show_all = false;
        self.is_dirty = true;
        self.persist_if_backed(cx);
        cx.notify();
    }

    fn run_polish(&mut self, cx: &mut Context<Self>) {
        self.polish_undo_segments = Some(self.segments.clone());
        self.polish_redo_segments = None;
        for seg in &mut self.segments {
            let plain = parse_lexical_html(&seg.text)
                .plain_text()
                .trim()
                .to_string();
            if !plain.is_empty() {
                let mut chars = plain.chars();
                let capitalized = match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => plain,
                };
                seg.text = capitalized;
            }
        }
        self.open_header_dropdown = None;
        self.is_dirty = true;
        self.status_notice = Some(SharedString::from(format!(
            "Polished {} segments ({} mode).",
            self.segments.len(),
            self.polish_mode
        )));
        self.persist_if_backed(cx);
        cx.notify();
    }

    fn undo_polish(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.polish_undo_segments.take() {
            self.polish_redo_segments = Some(self.segments.clone());
            self.segments = prev;
            self.open_header_dropdown = None;
            self.is_dirty = true;
            self.status_notice = Some(tr("polish.undone", "Polish undone."));
            self.persist_if_backed(cx);
            cx.notify();
        }
    }

    fn redo_polish(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.polish_redo_segments.take() {
            self.polish_undo_segments = Some(self.segments.clone());
            self.segments = next;
            self.open_header_dropdown = None;
            self.is_dirty = true;
            self.status_notice = Some(tr("polish.redone", "Polish reapplied."));
            self.persist_if_backed(cx);
            cx.notify();
        }
    }

    fn compute_search_matches(&self) -> Vec<SearchMatch> {
        let query = self.search_query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        let needle = if self.case_sensitive {
            query.to_string()
        } else {
            query.to_ascii_lowercase()
        };
        let mut out = Vec::new();
        for seg in &self.segments {
            let doc = parse_lexical_html(&seg.text);
            let text = doc.plain_text();
            let hay = if self.case_sensitive {
                text.to_string()
            } else {
                text.to_ascii_lowercase()
            };
            let mut offset = 0usize;
            while let Some(pos) = hay[offset..].find(&needle) {
                let start = offset + pos;
                let end = (start + needle.len()).min(text.len());
                if text.is_char_boundary(start) && text.is_char_boundary(end) {
                    out.push(SearchMatch {
                        segment_id: seg.id.clone(),
                        in_translation: false,
                        start,
                        end,
                    });
                }
                offset = start + needle.len().max(1);
                if offset >= hay.len() {
                    break;
                }
            }
            if self.include_translation
                && let Some(ref trans) = seg.translation
            {
                let hay = if self.case_sensitive {
                    trans.clone()
                } else {
                    trans.to_ascii_lowercase()
                };
                let mut offset = 0usize;
                while let Some(pos) = hay[offset..].find(&needle) {
                    let start = offset + pos;
                    let end = (start + needle.len()).min(trans.len());
                    if trans.is_char_boundary(start) && trans.is_char_boundary(end) {
                        out.push(SearchMatch {
                            segment_id: seg.id.clone(),
                            in_translation: true,
                            start,
                            end,
                        });
                    }
                    offset = start + needle.len().max(1);
                    if offset >= hay.len() {
                        break;
                    }
                }
            }
        }
        out
    }

    fn step_search_match(&mut self, delta: isize) {
        let count = self.compute_search_matches().len();
        if count == 0 {
            self.active_match_index = 0;
            return;
        }
        let next = (self.active_match_index as isize + delta).rem_euclid(count as isize);
        self.active_match_index = next as usize;
    }

    fn replace_current_match(&mut self, cx: &mut Context<Self>) {
        let matches = self.compute_search_matches();
        let Some(active) = matches.get(self.active_match_index) else {
            return;
        };
        let replacement = self.replace_query.clone();
        if let Some(seg) = self.segments.iter_mut().find(|s| s.id == active.segment_id) {
            if active.in_translation {
                if let Some(ref mut trans) = seg.translation
                    && active.end <= trans.len()
                    && trans.is_char_boundary(active.start)
                    && trans.is_char_boundary(active.end)
                {
                    trans.replace_range(active.start..active.end, &replacement);
                    self.is_dirty = true;
                }
            } else {
                let mut plain = parse_lexical_html(&seg.text).plain_text().to_string();
                if active.end <= plain.len()
                    && plain.is_char_boundary(active.start)
                    && plain.is_char_boundary(active.end)
                {
                    plain.replace_range(active.start..active.end, &replacement);
                    seg.text = plain;
                    self.is_dirty = true;
                }
            }
        }
        self.persist_if_backed(cx);
        cx.notify();
    }

    fn replace_all_matches(&mut self, cx: &mut Context<Self>) {
        let query = self.search_query.trim().to_string();
        if query.is_empty() {
            return;
        }
        let replacement = self.replace_query.clone();
        let mut changed = false;
        for seg in &mut self.segments {
            let plain = parse_lexical_html(&seg.text).plain_text().to_string();
            let replaced = replace_all_str(&plain, &query, &replacement, self.case_sensitive);
            if replaced != plain {
                seg.text = replaced;
                changed = true;
            }
            if self.include_translation
                && let Some(ref trans) = seg.translation
            {
                let replaced_t = replace_all_str(trans, &query, &replacement, self.case_sensitive);
                if replaced_t != *trans {
                    seg.translation = Some(replaced_t);
                    changed = true;
                }
            }
        }
        if changed {
            self.is_dirty = true;
            self.active_match_index = 0;
            self.persist_if_backed(cx);
            cx.notify();
        }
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

    fn seek_to_seconds(&mut self, seconds: f64, seg_id: Option<String>, cx: &mut Context<Self>) {
        self.active_segment_id = seg_id;
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
            let ms = (seconds.max(0.0) * 1000.0).round() as u64;
            let _ = rt_global.runtime.player().seek_ms(ms);
        }
        cx.notify();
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

    fn ai_suggested_title(&self) -> String {
        self.segments
            .first()
            .map(|s| {
                let plain = parse_lexical_html(&s.text).plain_text().trim().to_string();
                let words: Vec<&str> = plain.split_whitespace().take(6).collect();
                if words.is_empty() {
                    self.title.to_string()
                } else {
                    words.join(" ")
                }
            })
            .unwrap_or_else(|| self.title.to_string())
    }

    fn open_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_floating_menus();
        let entity = cx.entity().clone();
        let history_id = self.history_id.clone();
        open_rename_modal(
            self.title.to_string(),
            self.icon.clone(),
            self.default_is_batch,
            self.ai_suggested_title(),
            move |new_title, new_icon, _, cx| {
                if let (Some(hid), Some(rt)) =
                    (history_id.as_ref(), cx.try_global::<RuntimeGlobal>())
                {
                    let _ = rt
                        .runtime
                        .rename_history_item(hid.clone(), new_title.clone());
                }
                entity.update(cx, |this, cx| {
                    this.title = SharedString::from(new_title);
                    this.icon = new_icon;
                    cx.notify();
                });
            },
            window,
            cx,
        );
    }

    fn open_summary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_floating_menus();
        let entity = cx.entity().clone();
        open_summary_modal(
            self.summary_markdown.as_ref().map(|s| s.to_string()),
            self.segments.clone(),
            move |next_md, _, cx| {
                entity.update(cx, |this, cx| {
                    this.summary_markdown = Some(SharedString::from(next_md));
                    cx.notify();
                });
            },
            window,
            cx,
        );
    }

    fn open_speaker_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_floating_menus();
        let entity_jump = cx.entity().clone();
        let entity_change = cx.entity().clone();
        let profiles: Vec<(String, String)> = self
            .speaker_profiles
            .iter()
            .map(|(id, name, _)| (id.clone(), name.clone()))
            .collect();
        open_speaker_review_modal(
            self.segments.clone(),
            profiles,
            move |seconds, _, cx| {
                entity_jump.update(cx, |this, cx| {
                    this.seek_to_seconds(seconds, None, cx);
                });
            },
            move |updated_segments, _, cx| {
                entity_change.update(cx, |this, cx| {
                    this.segments = updated_segments;
                    this.is_dirty = true;
                    this.persist_if_backed(cx);
                    cx.notify();
                });
            },
            window,
            cx,
        );
    }

    fn open_version_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_floating_menus();
        let entity = cx.entity().clone();
        open_version_panel_modal(
            self.history_id.clone(),
            self.segments.clone(),
            self.snapshots.clone(),
            move |restored, _, cx| {
                entity.update(cx, |this, cx| {
                    this.segments = restored;
                    this.is_dirty = true;
                    this.status_notice = Some(tr(
                        "versions.restored_notice",
                        "Restored transcript from selected snapshot.",
                    ));
                    this.persist_if_backed(cx);
                    cx.notify();
                });
            },
            window,
            cx,
        );
    }

    fn open_retranscribe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_floating_menus();
        let entity = cx.entity().clone();
        open_retranscribe_modal(
            self.title.to_string(),
            move |selection, _, cx| {
                entity.update(cx, |this, cx| {
                    this.status_notice = Some(SharedString::from(format!(
                        "Queued re-transcription with {} ({})",
                        selection.model_id, selection.language
                    )));
                    cx.notify();
                });
            },
            window,
            cx,
        );
    }

    fn open_enroll_sample(
        &mut self,
        segment: TranscriptSegment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_floating_menus();
        let entity = cx.entity().clone();
        let source_group = segment.speaker.as_ref().map(|s| s.id.clone());
        open_enroll_speaker_sample_modal(
            segment,
            self.audio_path.clone(),
            self.speaker_profiles.clone(),
            move |profile_id, profile_name, _, cx| {
                entity.update(cx, |this, cx| {
                    if let Some(existing) = this
                        .speaker_profiles
                        .iter_mut()
                        .find(|(id, _, _)| *id == profile_id)
                    {
                        existing.2 += 1;
                    } else {
                        this.speaker_profiles
                            .push((profile_id.clone(), profile_name.clone(), 1));
                    }
                    if let Some(ref gid) = source_group {
                        this.assign_speaker_for_group(gid, &profile_id, &profile_name, cx);
                    }
                });
            },
            window,
            cx,
        );
    }

    fn render_readonly_rich_text(
        &self,
        seg_id: &str,
        html: &str,
        matches: &[SearchMatch],
        active_match: Option<&SearchMatch>,
        cx: &App,
    ) -> StyledText {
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

        let active_bg = hsla_from_rgba((tokens.palette.warning & 0xffff_ff00) | 0x73);
        for m in matches {
            if m.segment_id == seg_id && !m.in_translation && m.end <= text.len() {
                let is_active = active_match.is_some_and(|am| am == m);
                highlights.push((
                    m.start..m.end,
                    HighlightStyle {
                        background_color: Some(if is_active {
                            active_bg
                        } else {
                            tokens.search_highlight
                        }),
                        font_weight: is_active.then_some(FontWeight::SEMIBOLD),
                        ..Default::default()
                    },
                ));
            }
        }

        StyledText::new(SharedString::from(text)).with_highlights(highlights)
    }

    fn render_highlighted_translation(
        &self,
        seg_id: &str,
        trans: &str,
        matches: &[SearchMatch],
        active_match: Option<&SearchMatch>,
        tokens: SonaThemeTokens,
    ) -> StyledText {
        let mut highlights = Vec::new();
        let active_bg = hsla_from_rgba((tokens.palette.warning & 0xffff_ff00) | 0x73);
        for m in matches {
            if m.segment_id == seg_id && m.in_translation && m.end <= trans.len() {
                let is_active = active_match.is_some_and(|am| am == m);
                highlights.push((
                    m.start..m.end,
                    HighlightStyle {
                        background_color: Some(if is_active {
                            active_bg
                        } else {
                            tokens.search_highlight
                        }),
                        font_weight: is_active.then_some(FontWeight::SEMIBOLD),
                        ..Default::default()
                    },
                ));
            }
        }
        StyledText::new(SharedString::from(trans.to_string())).with_highlights(highlights)
    }

    fn render_header_icon(&self, tokens: SonaThemeTokens) -> AnyElement {
        if let Some(ref icon) = self.icon {
            match icon.as_str() {
                "system:mic" => Icon::new(IconName::Mic)
                    .size(px(16.0))
                    .text_color(tokens.text_secondary)
                    .into_any_element(),
                "system:file" => Icon::new(IconName::FileText)
                    .size(px(16.0))
                    .text_color(tokens.text_secondary)
                    .into_any_element(),
                "system:folder" => Icon::new(IconName::Folder)
                    .size(px(16.0))
                    .text_color(tokens.text_secondary)
                    .into_any_element(),
                "system:code" => Icon::new(IconName::Code)
                    .size(px(16.0))
                    .text_color(tokens.text_secondary)
                    .into_any_element(),
                other => div()
                    .text_size(px(16.0))
                    .child(SharedString::from(other.to_string()))
                    .into_any_element(),
            }
        } else {
            let icon_name = if self.default_is_batch {
                IconName::FileText
            } else {
                IconName::Mic
            };
            Icon::new(icon_name)
                .size(px(16.0))
                .text_color(tokens.text_secondary)
                .into_any_element()
        }
    }

    fn render_header_icon_btn(
        id: &'static str,
        icon: IconName,
        size_px: f32,
        radius_px: f32,
        tooltip: SharedString,
        tokens: SonaThemeTokens,
        on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        h_flex()
            .id(id)
            .debug_selector(move || id.to_string())
            .size(px(size_px))
            .items_center()
            .justify_center()
            .rounded(px(radius_px))
            .bg(transparent_black())
            .text_color(tokens.text_secondary)
            .cursor_pointer()
            .hover(move |s| s.bg(tokens.bg_hover).text_color(tokens.text_primary))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
            })
            .on_click(on_click)
            .child(Icon::new(icon).size(px(16.0)))
    }

    fn render_polish_dropdown(
        &self,
        tokens: SonaThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let can_undo = self.polish_undo_segments.is_some();
        let can_redo = self.polish_redo_segments.is_some();

        deferred(
            v_flex()
                .id("polish-menu-dropdown")
                .occlude()
                .absolute()
                .top(px(42.0))
                .right_0()
                .min_w(px(210.0))
                .p(px(5.0))
                .gap(px(2.0))
                .rounded(px(RADIUS_MD))
                .bg(tokens.bg_elevated)
                .border_1()
                .border_color(tokens.border)
                .shadow(box_shadows(SHADOW_XL))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    h_flex()
                        .id("polish-action-start")
                        .w_full()
                        .h(px(32.0))
                        .px(px(10.0))
                        .gap(px(8.0))
                        .items_center()
                        .rounded(px(8.0))
                        .text_size(px(FONT_SIZE_SM))
                        .text_color(tokens.text_primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(tokens.bg_hover))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.run_polish(cx);
                        }))
                        .child(
                            Icon::new(IconName::Sparkles)
                                .size(px(15.0))
                                .text_color(tokens.text_muted),
                        )
                        .child(tr("polish.start", "Start Polish")),
                )
                .when(can_undo, |this| {
                    this.child(
                        h_flex()
                            .id("polish-action-undo")
                            .w_full()
                            .h(px(32.0))
                            .px(px(10.0))
                            .gap(px(8.0))
                            .items_center()
                            .rounded(px(8.0))
                            .text_size(px(FONT_SIZE_SM))
                            .text_color(tokens.text_primary)
                            .cursor_pointer()
                            .hover(move |s| s.bg(tokens.bg_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.undo_polish(cx);
                            }))
                            .child(
                                Icon::new(IconName::Undo2)
                                    .size(px(15.0))
                                    .text_color(tokens.text_muted),
                            )
                            .child(tr("polish.undo", "Undo Polish")),
                    )
                })
                .when(can_redo, |this| {
                    this.child(
                        h_flex()
                            .id("polish-action-redo")
                            .w_full()
                            .h(px(32.0))
                            .px(px(10.0))
                            .gap(px(8.0))
                            .items_center()
                            .rounded(px(8.0))
                            .text_size(px(FONT_SIZE_SM))
                            .text_color(tokens.text_primary)
                            .cursor_pointer()
                            .hover(move |s| s.bg(tokens.bg_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.redo_polish(cx);
                            }))
                            .child(
                                Icon::new(IconName::Redo2)
                                    .size(px(15.0))
                                    .text_color(tokens.text_muted),
                            )
                            .child(tr("polish.redo", "Redo Polish")),
                    )
                })
                .child(div().w_full().h(px(1.0)).my(px(4.0)).bg(tokens.border))
                .child(
                    div()
                        .px(px(10.0))
                        .pt(px(4.0))
                        .pb(px(3.0))
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tokens.text_secondary)
                        .child(tr("polish.mode_label", "Polish Mode")),
                )
                .children(POLISH_MODES.iter().map(|(id, label)| {
                    let selected = self.polish_mode == *id;
                    let id_owned = (*id).to_string();
                    h_flex()
                        .id(SharedString::from(format!("polish-mode-{id}")))
                        .w_full()
                        .h(px(30.0))
                        .px(px(10.0))
                        .gap(px(8.0))
                        .items_center()
                        .rounded(px(8.0))
                        .when(selected, |s| s.bg(tokens.bg_secondary))
                        .text_size(px(FONT_SIZE_SM))
                        .text_color(tokens.text_primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(tokens.bg_hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.polish_mode = id_owned.clone();
                            this.open_header_dropdown = None;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .w(px(14.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(selected, |inner| {
                                    inner.child(
                                        Icon::new(IconName::Check)
                                            .size(px(13.0))
                                            .text_color(tokens.text_primary),
                                    )
                                }),
                        )
                        .child(*label)
                })),
        )
        .with_priority(35)
        .into_any_element()
    }

    fn render_translate_dropdown(
        &self,
        tokens: SonaThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let has_translation = self.segments.iter().any(|s| {
            s.translation
                .as_deref()
                .is_some_and(|t| !t.trim().is_empty())
        });
        let source_label = language_display_name(&self.source_language);
        let target_label = language_display_name(&self.target_language);
        let active_field = self.translate_picker_field;
        let query_lower = self.translate_lang_query.trim().to_ascii_lowercase();

        let lang_options: Vec<(&'static str, &'static str, bool)> = TRANSLATION_LANGUAGES
            .iter()
            .copied()
            .filter(|(code, name, _)| {
                if active_field == Some(TranslatePickerField::Target) && *code == "auto" {
                    return false;
                }
                if query_lower.is_empty() {
                    true
                } else {
                    code.to_ascii_lowercase().contains(&query_lower)
                        || name.to_ascii_lowercase().contains(&query_lower)
                }
            })
            .collect();

        let common_opts: Vec<_> = if query_lower.is_empty() {
            lang_options
                .iter()
                .copied()
                .filter(|(_, _, c)| *c)
                .collect()
        } else {
            Vec::new()
        };
        let other_opts: Vec<_> = if query_lower.is_empty() {
            lang_options
                .iter()
                .copied()
                .filter(|(_, _, c)| !*c)
                .collect()
        } else {
            lang_options
        };

        deferred(
            v_flex()
                .id("translation-menu-dropdown")
                .occlude()
                .absolute()
                .top(px(42.0))
                .right_0()
                .w(px(330.0))
                .p(px(5.0))
                .gap(px(2.0))
                .rounded(px(RADIUS_MD))
                .bg(tokens.bg_elevated)
                .border_1()
                .border_color(tokens.border)
                .shadow(box_shadows(SHADOW_XL))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                // Primary action: Start Translation / Retranslate
                .child(
                    h_flex()
                        .id("translate-action-run")
                        .w_full()
                        .h(px(32.0))
                        .px(px(10.0))
                        .gap(px(8.0))
                        .items_center()
                        .rounded(px(8.0))
                        .text_size(px(FONT_SIZE_SM))
                        .text_color(tokens.text_primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(tokens.bg_hover))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_translations = true;
                            this.open_header_dropdown = None;
                            this.status_notice = Some(SharedString::from(format!(
                                "Translation target set to {} → {}.",
                                language_display_name(&this.source_language),
                                language_display_name(&this.target_language)
                            )));
                            cx.notify();
                        }))
                        .child(
                            Icon::new(if has_translation {
                                IconName::SquarePen
                            } else {
                                IconName::Play
                            })
                            .size(px(15.0))
                            .text_color(tokens.text_muted),
                        )
                        .child(if has_translation {
                            tr("translation.retranslate", "Retranslate")
                        } else {
                            tr("translation.start", "Start Translation")
                        }),
                )
                // Toggle visibility
                .child(
                    h_flex()
                        .id("translate-action-visibility")
                        .w_full()
                        .h(px(32.0))
                        .px(px(10.0))
                        .gap(px(8.0))
                        .items_center()
                        .rounded(px(8.0))
                        .text_size(px(FONT_SIZE_SM))
                        .text_color(tokens.text_primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(tokens.bg_hover))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_translations = !this.show_translations;
                            this.open_header_dropdown = None;
                            cx.notify();
                        }))
                        .child(
                            Icon::new(IconName::Eye)
                                .size(px(15.0))
                                .text_color(tokens.text_muted),
                        )
                        .child(if self.show_translations {
                            tr("translation.hide", "Hide Translation")
                        } else {
                            tr("translation.show", "Show Translation")
                        }),
                )
                // Real-time bilingual toggle card
                .child(
                    h_flex()
                        .mx(px(4.0))
                        .my(px(4.0))
                        .px(px(10.0))
                        .py(px(7.0))
                        .justify_between()
                        .items_center()
                        .gap(px(8.0))
                        .rounded(px(RADIUS_SM))
                        .bg(tokens.bg_secondary)
                        .border_1()
                        .border_color(tokens.border)
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tokens.text_primary)
                                        .child(tr(
                                            "translation.realtime_toggle",
                                            "Real-time Bilingual Translation",
                                        )),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(tokens.text_secondary)
                                        .child("Follow speech · Auto catch-up"),
                                ),
                        )
                        .child(
                            SonaSwitch::new("translate-realtime-switch", self.realtime_translation)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    this.realtime_translation = *checked;
                                    cx.notify();
                                })),
                        ),
                )
                // Language Pair Selector (TranslationLanguagePairSelector.tsx)
                .child(
                    v_flex()
                        .w_full()
                        .pt(px(6.0))
                        .mt(px(2.0))
                        .border_t_1()
                        .border_color(tokens.border_subtle)
                        .gap(px(6.0))
                        .child(
                            h_flex()
                                .w_full()
                                .px(px(5.0))
                                .items_end()
                                .gap(px(6.0))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(3.0))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(tokens.text_secondary)
                                                .child(tr(
                                                    "translation.source_language",
                                                    "Source language",
                                                )),
                                        )
                                        .child(
                                            h_flex()
                                                .id("translate-source-btn")
                                                .w_full()
                                                .h(px(28.0))
                                                .px(px(10.0))
                                                .items_center()
                                                .rounded(px(RADIUS_SM))
                                                .bg(
                                                    if active_field
                                                        == Some(TranslatePickerField::Source)
                                                    {
                                                        tokens.bg_active
                                                    } else {
                                                        tokens.bg_secondary
                                                    },
                                                )
                                                .border_1()
                                                .border_color(
                                                    if active_field
                                                        == Some(TranslatePickerField::Source)
                                                    {
                                                        tokens.brand
                                                    } else {
                                                        tokens.border
                                                    },
                                                )
                                                .text_size(px(12.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(tokens.text_primary)
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.translate_picker_field = if this
                                                        .translate_picker_field
                                                        == Some(TranslatePickerField::Source)
                                                    {
                                                        None
                                                    } else {
                                                        Some(TranslatePickerField::Source)
                                                    };
                                                    cx.notify();
                                                }))
                                                .child(source_label),
                                        ),
                                )
                                .child(
                                    SonaButton::new("translate-swap-langs")
                                        .secondary()
                                        .sm()
                                        .icon(IconName::RefreshCcw)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next_target = if this.source_language == "auto" {
                                                if this.target_language.starts_with("zh") {
                                                    "en".to_string()
                                                } else {
                                                    "zh".to_string()
                                                }
                                            } else {
                                                this.source_language.clone()
                                            };
                                            this.source_language = this.target_language.clone();
                                            this.target_language = next_target;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(3.0))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(tokens.text_secondary)
                                                .child(tr(
                                                    "translation.target_language",
                                                    "Target language",
                                                )),
                                        )
                                        .child(
                                            h_flex()
                                                .id("translate-target-btn")
                                                .w_full()
                                                .h(px(28.0))
                                                .px(px(10.0))
                                                .items_center()
                                                .rounded(px(RADIUS_SM))
                                                .bg(
                                                    if active_field
                                                        == Some(TranslatePickerField::Target)
                                                    {
                                                        tokens.bg_active
                                                    } else {
                                                        tokens.bg_secondary
                                                    },
                                                )
                                                .border_1()
                                                .border_color(
                                                    if active_field
                                                        == Some(TranslatePickerField::Target)
                                                    {
                                                        tokens.brand
                                                    } else {
                                                        tokens.border
                                                    },
                                                )
                                                .text_size(px(12.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(tokens.text_primary)
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.translate_picker_field = if this
                                                        .translate_picker_field
                                                        == Some(TranslatePickerField::Target)
                                                    {
                                                        None
                                                    } else {
                                                        Some(TranslatePickerField::Target)
                                                    };
                                                    cx.notify();
                                                }))
                                                .child(target_label),
                                        ),
                                ),
                        )
                        .when_some(active_field, |this, field| {
                            this.child(
                                div().px(px(5.0)).child(
                                    Input::new(&self.translate_lang_search_input)
                                        .small()
                                        .cleanable(true)
                                        .prefix(Icon::new(IconName::Search).xsmall()),
                                ),
                            )
                            .child(
                                v_flex()
                                    .max_h(px(192.0))
                                    .sona_overflow_y_scroll("translate-lang-options-scroll")
                                    .gap(px(2.0))
                                    .when(!common_opts.is_empty(), |list| {
                                        list.child(
                                            div()
                                                .px(px(10.0))
                                                .py(px(4.0))
                                                .text_size(px(10.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(tokens.text_muted)
                                                .child("COMMONLY USED"),
                                        )
                                        .children(
                                            common_opts.into_iter().map(|(code, name, _)| {
                                                self.render_lang_option_row(
                                                    field, code, name, tokens, cx,
                                                )
                                            }),
                                        )
                                    })
                                    .when(!other_opts.is_empty(), |list| {
                                        list.when(query_lower.is_empty(), |l| {
                                            l.child(
                                                div()
                                                    .px(px(10.0))
                                                    .pt(px(6.0))
                                                    .pb(px(4.0))
                                                    .text_size(px(10.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(tokens.text_muted)
                                                    .child("ALL LANGUAGES"),
                                            )
                                        })
                                        .children(
                                            other_opts.into_iter().map(|(code, name, _)| {
                                                self.render_lang_option_row(
                                                    field, code, name, tokens, cx,
                                                )
                                            }),
                                        )
                                    }),
                            )
                        }),
                ),
        )
        .with_priority(35)
        .into_any_element()
    }

    fn render_lang_option_row(
        &self,
        field: TranslatePickerField,
        code: &'static str,
        name: &'static str,
        tokens: SonaThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = match field {
            TranslatePickerField::Source => self.source_language == code,
            TranslatePickerField::Target => self.target_language == code,
        };
        let code_owned = code.to_string();
        h_flex()
            .id(SharedString::from(format!("lang-opt-{field:?}-{code}")))
            .w_full()
            .h(px(30.0))
            .px(px(10.0))
            .gap(px(8.0))
            .items_center()
            .rounded(px(8.0))
            .when(selected, |s| s.bg(tokens.bg_secondary))
            .text_size(px(FONT_SIZE_SM))
            .text_color(tokens.text_primary)
            .cursor_pointer()
            .hover(move |s| s.bg(tokens.bg_hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                match field {
                    TranslatePickerField::Source => this.source_language = code_owned.clone(),
                    TranslatePickerField::Target => this.target_language = code_owned.clone(),
                }
                this.translate_picker_field = None;
                this.translate_lang_query.clear();
                cx.notify();
            }))
            .child(
                div()
                    .w(px(14.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(selected, |inner| {
                        inner.child(
                            Icon::new(IconName::Check)
                                .size(px(13.0))
                                .text_color(tokens.text_primary),
                        )
                    }),
            )
            .child(name)
            .into_any_element()
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let show_versions_btn = self
            .history_id
            .as_deref()
            .is_some_and(|id| !id.is_empty() && id != "current")
            || !self.snapshots.is_empty();
        let show_retranscribe_btn = self.audio_path.is_some();
        let polish_open = self.open_header_dropdown == Some(HeaderDropdown::Polish);
        let translate_open = self.open_header_dropdown == Some(HeaderDropdown::Translate);

        h_flex()
            .w_full()
            .h(px(52.0))
            .justify_between()
            .items_center()
            .px(px(24.0))
            .border_b_1()
            .border_color(tokens.border)
            .flex_shrink_0()
            // Left: source icon + title + Rename + Summary + Speaker Review + Version History
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.0))
                    .flex_1()
                    .min_w_0()
                    .child(self.render_header_icon(tokens))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_primary)
                            .child(self.title.clone()),
                    )
                    .child(Self::render_header_icon_btn(
                        "workbench-rename-btn",
                        IconName::SquarePen,
                        28.0,
                        13.0,
                        tr("common.rename", "Rename"),
                        tokens,
                        cx.listener(|this, _, window, cx| {
                            this.open_rename(window, cx);
                        }),
                    ))
                    .child(Self::render_header_icon_btn(
                        "workbench-summary-toggle",
                        IconName::Menu,
                        28.0,
                        13.0,
                        tr("summary.title", "AI Summary"),
                        tokens,
                        cx.listener(|this, _, window, cx| {
                            this.open_summary(window, cx);
                        }),
                    ))
                    .child(Self::render_header_icon_btn(
                        "workbench-speaker-review-toggle",
                        IconName::Users,
                        28.0,
                        13.0,
                        tr("editor.speaker_review_title", "Speaker Review"),
                        tokens,
                        cx.listener(|this, _, window, cx| {
                            this.open_speaker_review(window, cx);
                        }),
                    ))
                    .when(show_versions_btn, |this| {
                        this.child(Self::render_header_icon_btn(
                            "workbench-versions-toggle",
                            IconName::Clock,
                            28.0,
                            13.0,
                            tr("versions.title", "Version History"),
                            tokens,
                            cx.listener(|this, _, window, cx| {
                                this.open_version_history(window, cx);
                            }),
                        ))
                    }),
            )
            // Right: Retranscribe + Polish dropdown + Translate dropdown + Export + Close
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.0))
                    .flex_shrink_0()
                    .when(show_retranscribe_btn, |this| {
                        this.child(Self::render_header_icon_btn(
                            "workbench-retranscribe-btn",
                            IconName::RefreshCcw,
                            36.0,
                            16.0,
                            tr("retranscribe.title", "Re-transcribe"),
                            tokens,
                            cx.listener(|this, _, window, cx| {
                                this.open_retranscribe(window, cx);
                            }),
                        ))
                    })
                    // Polish split dropdown trigger (50×36)
                    .child(
                        div()
                            .relative()
                            .child(
                                h_flex()
                                    .id("workbench-polish")
                                    .debug_selector(|| "workbench-polish".to_string())
                                    .w(px(50.0))
                                    .h(px(36.0))
                                    .px(px(8.0))
                                    .gap(px(4.0))
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(16.0))
                                    .bg(if polish_open {
                                        tokens.bg_hover
                                    } else {
                                        transparent_black()
                                    })
                                    .text_color(if polish_open {
                                        tokens.text_primary
                                    } else {
                                        tokens.text_secondary
                                    })
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        s.bg(tokens.bg_hover).text_color(tokens.text_primary)
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                        window.prevent_default();
                                        cx.stop_propagation();
                                    })
                                    .tooltip(|window, cx| {
                                        gpui_kit::component::tooltip::Tooltip::new(tr(
                                            "polish.title",
                                            "AI Polish",
                                        ))
                                        .build(window, cx)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_header_dropdown = if this.open_header_dropdown
                                            == Some(HeaderDropdown::Polish)
                                        {
                                            None
                                        } else {
                                            Some(HeaderDropdown::Polish)
                                        };
                                        this.speaker_menu_segment_id = None;
                                        this.context_menu = None;
                                        cx.notify();
                                    }))
                                    .child(Icon::new(IconName::Sparkles).size(px(16.0)))
                                    .child(Icon::new(IconName::ChevronDown).size(px(12.0))),
                            )
                            .when(polish_open, |this| {
                                this.child(self.render_polish_dropdown(tokens, cx))
                            }),
                    )
                    // Translate split dropdown trigger (50×36)
                    .child(
                        div()
                            .relative()
                            .child(
                                h_flex()
                                    .id("workbench-translate")
                                    .debug_selector(|| "workbench-translate".to_string())
                                    .w(px(50.0))
                                    .h(px(36.0))
                                    .px(px(8.0))
                                    .gap(px(4.0))
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(16.0))
                                    .bg(if translate_open {
                                        tokens.bg_hover
                                    } else {
                                        transparent_black()
                                    })
                                    .text_color(if translate_open {
                                        tokens.text_primary
                                    } else {
                                        tokens.text_secondary
                                    })
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        s.bg(tokens.bg_hover).text_color(tokens.text_primary)
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                        window.prevent_default();
                                        cx.stop_propagation();
                                    })
                                    .tooltip(|window, cx| {
                                        gpui_kit::component::tooltip::Tooltip::new(tr(
                                            "translation.translate_all",
                                            "Translate Transcript",
                                        ))
                                        .build(window, cx)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_header_dropdown = if this.open_header_dropdown
                                            == Some(HeaderDropdown::Translate)
                                        {
                                            None
                                        } else {
                                            Some(HeaderDropdown::Translate)
                                        };
                                        this.speaker_menu_segment_id = None;
                                        this.context_menu = None;
                                        cx.notify();
                                    }))
                                    .child(Icon::new(IconName::Languages).size(px(16.0)))
                                    .child(Icon::new(IconName::ChevronDown).size(px(12.0))),
                            )
                            .when(translate_open, |this| {
                                this.child(self.render_translate_dropdown(tokens, cx))
                            }),
                    )
                    // Export (36×36)
                    .child(Self::render_header_icon_btn(
                        "workbench-export",
                        IconName::Download,
                        36.0,
                        16.0,
                        tr("common.export", "Export…"),
                        tokens,
                        cx.listener(|this, _, window, cx| {
                            this.dismiss_floating_menus();
                            open_export_dialog(
                                this.title.to_string(),
                                this.segments.clone(),
                                window,
                                cx,
                            );
                        }),
                    ))
                    // Close (36×36)
                    .child(Self::render_header_icon_btn(
                        "workbench-clear",
                        IconName::Close,
                        36.0,
                        16.0,
                        tr("common.close", "Close"),
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.segments.clear();
                            this.editing_segment_id = None;
                            this.active_editor = None;
                            this.editor_subscription = None;
                            this.editing_translation_id = None;
                            this.dismiss_floating_menus();
                            this.is_dirty = false;
                            cx.notify();
                        }),
                    )),
            )
    }

    fn render_speaker_correction_popover(
        &self,
        seg: &TranscriptSegment,
        tokens: SonaThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let group_id = seg
            .speaker
            .as_ref()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        let can_reset = seg.speaker.as_ref().is_some_and(|s| s.kind == "profile");
        let primary_profiles: Vec<_> = self.speaker_profiles.iter().take(4).cloned().collect();
        let secondary_profiles: Vec<_> = self.speaker_profiles.iter().skip(4).cloned().collect();
        let seg_for_enroll = seg.clone();

        deferred(
            div()
                .id(SharedString::from(format!("speaker-popover-{}", seg.id)))
                .occlude()
                .absolute()
                .top(px(28.0))
                .left_0()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    SonaPopoverSurface::new(250.0).padding(12.0).child(
                        v_flex()
                            .w_full()
                            .gap(px(10.0))
                            .child(
                                v_flex()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(tokens.text_primary)
                                            .child(tr(
                                                "editor.speaker_correction_title",
                                                "Assign speaker profile",
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .line_height(px(16.5))
                                            .text_color(tokens.text_secondary)
                                            .child(tr(
                                                "editor.speaker_correction_hint",
                                                "Applies to every matching speaker segment in this transcript.",
                                            )),
                                    ),
                            )
                            .child(v_flex().gap(px(6.0)).children(primary_profiles.into_iter().map(
                                |(pid, pname, _)| {
                                    let gid = group_id.clone();
                                    let pid_click = pid.clone();
                                    let pname_click = pname.clone();
                                    h_flex()
                                        .id(SharedString::from(format!(
                                            "spk-corr-{}-{pid}",
                                            seg.id
                                        )))
                                        .w_full()
                                        .px(px(10.0))
                                        .py(px(7.0))
                                        .rounded(px(RADIUS_SM))
                                        .bg(tokens.bg_primary)
                                        .border_1()
                                        .border_color(tokens.border)
                                        .text_size(px(13.0))
                                        .text_color(tokens.text_primary)
                                        .cursor_pointer()
                                        .hover(move |s| {
                                            s.bg(tokens.bg_secondary)
                                                .border_color(tokens.accent_primary)
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.assign_speaker_for_group(
                                                &gid,
                                                &pid_click,
                                                &pname_click,
                                                cx,
                                            );
                                        }))
                                        .child(pname)
                                },
                            )))
                            .when(can_reset, |this| {
                                let gid = group_id.clone();
                                this.child(
                                    h_flex()
                                        .id(SharedString::from(format!("spk-reset-{}", seg.id)))
                                        .w_full()
                                        .px(px(10.0))
                                        .py(px(7.0))
                                        .rounded(px(RADIUS_SM))
                                        .bg(tokens.bg_primary)
                                        .border_1()
                                        .border_color(tokens.border)
                                        .text_size(px(12.5))
                                        .text_color(tokens.text_secondary)
                                        .cursor_pointer()
                                        .hover(move |s| {
                                            s.bg(tokens.bg_secondary)
                                                .text_color(tokens.text_primary)
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.reset_speaker_for_group(&gid, cx);
                                        }))
                                        .child(tr(
                                            "editor.speaker_review_reset",
                                            "Restore anonymous label",
                                        )),
                                )
                            })
                            .child(
                                h_flex()
                                    .id(SharedString::from(format!("spk-enroll-{}", seg.id)))
                                    .w_full()
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .gap(px(6.0))
                                    .items_center()
                                    .rounded(px(RADIUS_SM))
                                    .bg(tokens.bg_primary)
                                    .border_1()
                                    .border_color(tokens.border)
                                    .text_size(px(13.0))
                                    .text_color(tokens.text_primary)
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        s.bg(tokens.bg_secondary)
                                            .border_color(tokens.accent_primary)
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_enroll_sample(
                                            seg_for_enroll.clone(),
                                            window,
                                            cx,
                                        );
                                    }))
                                    .child(Icon::new(IconName::Mic).size(px(14.0)))
                                    .child(tr(
                                        "editor.enroll_speaker_sample",
                                        "Enroll as Voice Sample",
                                    )),
                            )
                            .when(!secondary_profiles.is_empty(), |this| {
                                this.child(
                                    v_flex()
                                        .gap(px(6.0))
                                        .child(
                                            SonaButton::new("spk-corr-expand")
                                                .ghost()
                                                .xs()
                                                .label(if self.speaker_menu_show_all {
                                                    "Hide more profiles"
                                                } else {
                                                    "Show all speaker profiles"
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.speaker_menu_show_all =
                                                        !this.speaker_menu_show_all;
                                                    cx.notify();
                                                })),
                                        )
                                        .when(self.speaker_menu_show_all, |inner| {
                                            inner.children(secondary_profiles.into_iter().map(
                                                |(pid, pname, _)| {
                                                    let gid = group_id.clone();
                                                    let pid_click = pid.clone();
                                                    let pname_click = pname.clone();
                                                    h_flex()
                                                        .id(SharedString::from(format!(
                                                            "spk-corr2-{}-{pid}",
                                                            seg.id
                                                        )))
                                                        .w_full()
                                                        .px(px(10.0))
                                                        .py(px(7.0))
                                                        .rounded(px(RADIUS_SM))
                                                        .bg(tokens.bg_primary)
                                                        .border_1()
                                                        .border_color(tokens.border)
                                                        .text_size(px(12.5))
                                                        .text_color(tokens.text_secondary)
                                                        .cursor_pointer()
                                                        .hover(move |s| s.bg(tokens.bg_secondary))
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.assign_speaker_for_group(
                                                                    &gid,
                                                                    &pid_click,
                                                                    &pname_click,
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                        .child(pname)
                                                },
                                            ))
                                        }),
                                )
                            }),
                    ),
                ),
        )
        .with_priority(35)
        .into_any_element()
    }

    fn render_floating_search_island(
        &self,
        matches: &[SearchMatch],
        tokens: SonaThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count_text = if !matches.is_empty() {
            format!(
                "{}/{}",
                (self.active_match_index + 1).min(matches.len()),
                matches.len()
            )
        } else if !self.search_query.trim().is_empty() {
            "0/0".to_string()
        } else {
            String::new()
        };
        let can_replace = !matches.is_empty();

        deferred(
            v_flex()
                .id("search-ui-container")
                .occlude()
                .absolute()
                .bottom(px(16.0))
                .left(relative(0.5))
                .ml(px(-220.0))
                .w(px(440.0))
                .p(px(6.0))
                .gap(px(6.0))
                .rounded(px(RADIUS_MD))
                .bg(tokens.bg_elevated)
                .border_1()
                .border_color(tokens.border)
                .shadow(box_shadows(SHADOW_XL))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                // Row 1: Search bar
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            SonaButton::new("search-toggle-replace")
                                .ghost()
                                .xs()
                                .icon(if self.show_replace {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_replace = !this.show_replace;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(&self.search_input)
                                    .small()
                                    .cleanable(true)
                                    .prefix(Icon::new(IconName::Search).xsmall()),
                            ),
                        )
                        .child(
                            h_flex()
                                .id("search-case-sensitive")
                                .h(px(24.0))
                                .px(px(6.0))
                                .items_center()
                                .justify_center()
                                .rounded(px(6.0))
                                .bg(if self.case_sensitive {
                                    tokens.bg_active
                                } else {
                                    transparent_black()
                                })
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if self.case_sensitive {
                                    tokens.text_primary
                                } else {
                                    tokens.text_muted
                                })
                                .cursor_pointer()
                                .hover(move |s| s.bg(tokens.bg_hover))
                                .tooltip(|window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(tr(
                                        "search.case_sensitive",
                                        "Match case",
                                    ))
                                    .build(window, cx)
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.case_sensitive = !this.case_sensitive;
                                    this.active_match_index = 0;
                                    cx.notify();
                                }))
                                .child("Aa"),
                        )
                        .child(
                            h_flex()
                                .id("search-include-translation")
                                .size(px(24.0))
                                .items_center()
                                .justify_center()
                                .rounded(px(6.0))
                                .bg(if self.include_translation {
                                    tokens.bg_active
                                } else {
                                    transparent_black()
                                })
                                .text_color(if self.include_translation {
                                    tokens.text_primary
                                } else {
                                    tokens.text_muted
                                })
                                .cursor_pointer()
                                .hover(move |s| s.bg(tokens.bg_hover))
                                .tooltip(|window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(tr(
                                        "search.include_translation",
                                        "Include translations",
                                    ))
                                    .build(window, cx)
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.include_translation = !this.include_translation;
                                    this.active_match_index = 0;
                                    cx.notify();
                                }))
                                .child(Icon::new(IconName::Languages).size(px(13.0))),
                        )
                        .when(!count_text.is_empty(), |this| {
                            this.child(
                                div()
                                    .px(px(4.0))
                                    .text_size(px(12.0))
                                    .text_color(tokens.text_muted)
                                    .child(count_text),
                            )
                        })
                        .child(div().w(px(1.0)).h(px(14.0)).mx(px(2.0)).bg(tokens.border))
                        .child(
                            SonaButton::new("search-prev-match")
                                .ghost()
                                .xs()
                                .icon(IconName::ChevronUp)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.step_search_match(-1);
                                    cx.notify();
                                })),
                        )
                        .child(
                            SonaButton::new("search-next-match")
                                .ghost()
                                .xs()
                                .icon(IconName::ChevronDown)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.step_search_match(1);
                                    cx.notify();
                                })),
                        )
                        .child(
                            SonaButton::new("search-close")
                                .ghost()
                                .xs()
                                .icon(IconName::Close)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_search = false;
                                    this.show_replace = false;
                                    cx.notify();
                                })),
                        ),
                )
                // Row 2: Replace row
                .when(self.show_replace, |this| {
                    this.child(
                        h_flex()
                            .w_full()
                            .pl(px(28.0))
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&self.replace_input).small()),
                            )
                            .child(
                                SonaButton::new("search-replace-one")
                                    .secondary()
                                    .xs()
                                    .disabled(!can_replace)
                                    .label(tr("search.replace", "Replace"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.replace_current_match(cx);
                                    })),
                            )
                            .child(
                                SonaButton::new("search-replace-all")
                                    .secondary()
                                    .xs()
                                    .disabled(!can_replace)
                                    .label(tr("search.replace_all", "Replace All"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.replace_all_matches(cx);
                                    })),
                            ),
                    )
                }),
        )
        .with_priority(30)
        .into_any_element()
    }

    fn render_context_menu(
        &self,
        menu: &SegmentContextMenuState,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let seg_idx = self.segments.iter().position(|s| s.id == menu.segment_id)?;
        let seg = self.segments[seg_idx].clone();
        let has_next = seg_idx + 1 < self.segments.len();
        let has_translation = seg
            .translation
            .as_deref()
            .is_some_and(|t| !t.trim().is_empty());
        let has_speaker = seg.speaker.is_some();

        let copy_text = parse_lexical_html(&seg.text).plain_text().to_string();
        let seg_id_edit = seg.id.clone();
        let seg_id_trans = seg.id.clone();
        let seg_id_merge = seg.id.clone();
        let seg_id_del = seg.id.clone();
        let seg_for_enroll = seg.clone();
        let mod_key = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl+"
        };

        let mut ctx_menu = SonaContextMenu::new()
            .item(
                SonaContextMenuItem::new("seg-ctx-copy", tr("common.copy", "Copy"))
                    .icon(IconName::Copy)
                    .shortcut(format!("{mod_key}C"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                        this.context_menu = None;
                        cx.notify();
                    })),
            )
            .item(
                SonaContextMenuItem::new("seg-ctx-edit", tr("editor.edit_segment", "Edit segment"))
                    .icon(IconName::SquarePen)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.start_editing(&seg_id_edit, window, cx);
                    })),
            )
            .item(
                SonaContextMenuItem::new(
                    "seg-ctx-translation",
                    if has_translation {
                        tr("editor.edit_translation", "Edit translation")
                    } else {
                        tr("editor.add_translation", "Add translation")
                    },
                )
                .icon(IconName::Languages)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.start_editing_translation(&seg_id_trans, window, cx);
                })),
            );

        if has_speaker {
            ctx_menu = ctx_menu.item(
                SonaContextMenuItem::new(
                    "seg-ctx-enroll",
                    tr("editor.enroll_speaker_sample", "Enroll as Voice Sample"),
                )
                .icon(IconName::Mic)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_enroll_sample(seg_for_enroll.clone(), window, cx);
                })),
            );
        }

        if has_next {
            ctx_menu = ctx_menu.item(
                SonaContextMenuItem::new(
                    "seg-ctx-merge",
                    tr("editor.merge_tooltip", "Merge with next"),
                )
                .icon(IconName::CornerDownLeft)
                .with_divider(true)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    this.merge_segment_with_next(&seg_id_merge, cx);
                })),
            );
        }

        ctx_menu = ctx_menu.item(
            SonaContextMenuItem::new("seg-ctx-delete", tr("common.delete", "Delete"))
                .icon(IconName::Trash)
                .danger(true)
                .with_divider(!has_next)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    this.delete_segment(&seg_id_del, cx);
                })),
        );

        Some(
            deferred(
                div()
                    .id("segment-context-menu-overlay")
                    .occlude()
                    .absolute()
                    .left(menu.position.x)
                    .top(menu.position.y)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(ctx_menu),
            )
            .with_priority(45)
            .into_any_element(),
        )
    }

    fn render_segments(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        if self.segments.is_empty() {
            let empty_copy = tr(
                "editor.empty_state",
                "No transcript segments yet.\nStart recording or import a file.",
            );
            let lines: Vec<SharedString> = empty_copy
                .split('\n')
                .map(|s| SharedString::from(s.to_string()))
                .collect();
            return v_flex()
                .flex_1()
                .size_full()
                .items_center()
                .justify_center()
                .gap(px(14.0))
                .p(px(32.0))
                .child(
                    Icon::new(IconName::CirclePlus)
                        .size(px(36.0))
                        .text_color(tokens.text_disabled),
                )
                .child(
                    v_flex()
                        .items_center()
                        .gap(px(2.0))
                        .children(lines.into_iter().map(|line| {
                            div()
                                .text_size(px(13.5))
                                .text_center()
                                .text_color(tokens.text_secondary)
                                .child(line)
                        })),
                )
                .into_any_element();
        }

        let matches = self.compute_search_matches();
        let active_match = matches.get(self.active_match_index);
        let total_segments = self.segments.len();

        let rows: Vec<AnyElement> = self
            .segments
            .iter()
            .enumerate()
            .map(|(idx, seg)| {
                let seg_id = seg.id.clone();
                let seg_id_edit = seg.id.clone();
                let seg_id_edit_btn = seg.id.clone();
                let seg_id_seek = seg.id.clone();
                let seg_id_ts = seg.id.clone();
                let seg_id_merge = seg.id.clone();
                let seg_id_del_toggle = seg.id.clone();
                let seg_id_del_confirm = seg.id.clone();
                let seg_id_ctx = seg.id.clone();
                let seg_id_trans_btn = seg.id.clone();
                let seg_start = seg.start;
                let has_next = idx + 1 < total_segments;

                let is_editing = self.editing_segment_id.as_deref() == Some(seg_id.as_str());
                let is_active = self.active_segment_id.as_deref() == Some(seg_id.as_str());
                let is_editing_trans =
                    self.editing_translation_id.as_deref() == Some(seg_id.as_str());
                let is_speaker_menu_open =
                    self.speaker_menu_segment_id.as_deref() == Some(seg_id.as_str());
                let is_delete_open =
                    self.delete_confirm_segment_id.as_deref() == Some(seg_id.as_str());

                let prev_speaker_id = idx
                    .checked_sub(1)
                    .and_then(|pi| self.segments.get(pi))
                    .and_then(|p| p.speaker.as_ref())
                    .map(|s| s.id.as_str());
                let show_speaker_badge = seg.speaker.as_ref().is_some_and(|sp| {
                    !sp.label.trim().is_empty() && prev_speaker_id != Some(sp.id.as_str())
                });

                let speaker_row = show_speaker_badge.then(|| {
                    let sp_label = seg
                        .speaker
                        .as_ref()
                        .map(|s| s.label.clone())
                        .unwrap_or_default();
                    let seg_id_spk = seg.id.clone();
                    v_flex()
                        .ml(px(76.0))
                        .mb(px(8.0))
                        .items_start()
                        .relative()
                        .child(
                            h_flex()
                                .id(SharedString::from(format!("speaker-badge-{seg_id}")))
                                .items_center()
                                .gap(px(6.0))
                                .px(px(10.0))
                                .py(px(2.0))
                                .rounded_full()
                                .bg(if is_speaker_menu_open {
                                    tokens.bg_tertiary
                                } else {
                                    tokens.bg_secondary
                                })
                                .border_1()
                                .border_color(if is_speaker_menu_open {
                                    tokens.border
                                } else {
                                    transparent_black()
                                })
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if is_speaker_menu_open {
                                    tokens.text_primary
                                } else {
                                    tokens.text_secondary
                                })
                                .cursor_pointer()
                                .hover(move |s| {
                                    s.bg(tokens.bg_tertiary)
                                        .border_color(tokens.border)
                                        .text_color(tokens.text_primary)
                                })
                                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.speaker_menu_segment_id =
                                        if this.speaker_menu_segment_id.as_deref()
                                            == Some(seg_id_spk.as_str())
                                        {
                                            None
                                        } else {
                                            Some(seg_id_spk.clone())
                                        };
                                    this.speaker_menu_show_all = false;
                                    this.open_header_dropdown = None;
                                    this.context_menu = None;
                                    cx.notify();
                                }))
                                .child(sp_label),
                        )
                        .when(is_speaker_menu_open, |this| {
                            this.child(self.render_speaker_correction_popover(seg, tokens, cx))
                        })
                });

                let content = if is_editing && let Some(editor) = self.active_editor.as_ref() {
                    editor.clone().into_any_element()
                } else {
                    div()
                        .id(SharedString::from(format!("seg-body-{seg_id}")))
                        .w_full()
                        .rounded(tokens.radius_xs)
                        .text_size(px(16.875))
                        .line_height(px(30.375))
                        .text_color(tokens.text_primary)
                        .cursor_text()
                        .on_click(cx.listener(
                            move |this, ev: &gpui_kit::ClickEvent, window, cx| {
                                if ev.click_count() >= 2 {
                                    this.start_editing(&seg_id_edit, window, cx);
                                } else {
                                    this.seek_to_seconds(seg_start, Some(seg_id_seek.clone()), cx);
                                }
                            },
                        ))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                this.open_header_dropdown = None;
                                this.speaker_menu_segment_id = None;
                                this.delete_confirm_segment_id = None;
                                this.context_menu = Some(SegmentContextMenuState {
                                    segment_id: seg_id_ctx.clone(),
                                    position: ev.position,
                                });
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        )
                        .child(self.render_readonly_rich_text(
                            &seg.id,
                            &seg.text,
                            &matches,
                            active_match,
                            cx,
                        ))
                        .into_any_element()
                };

                let translation_block = if is_editing_trans {
                    Some(
                        h_flex()
                            .mt(px(4.0))
                            .w_full()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&self.translation_input).small()),
                            )
                            .child(
                                SonaButton::new(SharedString::from(format!("trans-save-{seg_id}")))
                                    .ghost()
                                    .xs()
                                    .icon(IconName::Check)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.commit_translation_edit(cx);
                                    })),
                            )
                            .child(
                                SonaButton::new(SharedString::from(format!(
                                    "trans-cancel-{seg_id}"
                                )))
                                .ghost()
                                .xs()
                                .icon(IconName::Close)
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.cancel_translation_edit(cx);
                                    },
                                )),
                            )
                            .into_any_element(),
                    )
                } else if self.show_translations
                    && let Some(ref trans) = seg.translation
                    && !trans.trim().is_empty()
                {
                    let seg_id_trans_dbl = seg.id.clone();
                    Some(
                        h_flex()
                            .id(SharedString::from(format!("seg-trans-{seg_id}")))
                            .group("seg-trans")
                            .mt(px(4.0))
                            .w_full()
                            .items_start()
                            .gap(px(6.0))
                            .on_click(cx.listener(
                                move |this, ev: &gpui_kit::ClickEvent, window, cx| {
                                    if ev.click_count() >= 2 {
                                        this.start_editing_translation(
                                            &seg_id_trans_dbl,
                                            window,
                                            cx,
                                        );
                                    }
                                },
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(13.5))
                                    .line_height(px(20.25))
                                    .text_color(tokens.text_secondary)
                                    .child(self.render_highlighted_translation(
                                        &seg.id,
                                        trans,
                                        &matches,
                                        active_match,
                                        tokens,
                                    )),
                            )
                            .child(
                                h_flex()
                                    .id(SharedString::from(format!("seg-trans-edit-{seg_id}")))
                                    .size(px(22.0))
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(6.0))
                                    .opacity(0.0)
                                    .group_hover("seg-trans", |s| s.opacity(1.0))
                                    .text_color(tokens.text_muted)
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        s.bg(tokens.bg_secondary).text_color(tokens.text_primary)
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.start_editing_translation(
                                            &seg_id_trans_btn,
                                            window,
                                            cx,
                                        );
                                    }))
                                    .child(Icon::new(IconName::SquarePen).size(px(12.0))),
                            )
                            .into_any_element(),
                    )
                } else {
                    None
                };

                let delete_popover =
                    is_delete_open.then(|| {
                        deferred(
                            h_flex()
                                .id(SharedString::from(format!("seg-del-popover-{seg_id}")))
                                .occlude()
                                .absolute()
                                .top(px(32.0))
                                .right_0()
                                .p(px(4.0))
                                .gap(px(4.0))
                                .items_center()
                                .rounded(px(RADIUS_MD))
                                .bg(tokens.bg_elevated)
                                .border_1()
                                .border_color(tokens.border)
                                .shadow(box_shadows(SHADOW_LG))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child(
                                    SonaButton::new(SharedString::from(format!(
                                        "seg-del-confirm-{seg_id}"
                                    )))
                                    .danger()
                                    .xs()
                                    .label(tr("common.delete", "Delete"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.delete_segment(&seg_id_del_confirm, cx);
                                    })),
                                )
                                .child(
                                    SonaButton::new(SharedString::from(format!(
                                        "seg-del-cancel-{seg_id}"
                                    )))
                                    .ghost()
                                    .xs()
                                    .label(tr("common.cancel", "Cancel"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.delete_confirm_segment_id = None;
                                        cx.notify();
                                    })),
                                ),
                        )
                        .with_priority(35)
                    });

                let seg_enroll_btn = seg.speaker.as_ref().map(|_| {
                    let seg_clone = seg.clone();
                    h_flex()
                        .id(SharedString::from(format!("seg-act-enroll-{seg_id}")))
                        .size(px(28.0))
                        .items_center()
                        .justify_center()
                        .rounded(px(13.0))
                        .text_color(tokens.text_secondary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(tokens.bg_hover).text_color(tokens.text_primary))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_enroll_sample(seg_clone.clone(), window, cx);
                        }))
                        .child(Icon::new(IconName::Mic).size(px(14.0)))
                });

                let reveal_chrome = is_editing || is_active || is_delete_open;
                let group_name: SharedString = format!("seg-row-{seg_id}").into();

                v_flex()
                    .id(SharedString::from(format!("seg-row-{seg_id}")))
                    .group(group_name.clone())
                    .w_full()
                    .max_w(px(900.0))
                    .mx_auto()
                    .px(px(16.0))
                    .py(px(4.0))
                    .rounded(tokens.radius_md)
                    .when(is_editing, |this| this.bg(tokens.bg_subtle))
                    .children(speaker_row)
                    .child(
                        h_flex()
                            .w_full()
                            .items_start()
                            .gap(px(16.0))
                            // Col 1: 60px timestamp gutter
                            .child(
                                h_flex()
                                    .id(SharedString::from(format!("seg-ts-{seg_id}")))
                                    .w(px(60.0))
                                    .h(px(30.375))
                                    .flex_shrink_0()
                                    .items_center()
                                    .justify_end()
                                    .text_size(px(12.0))
                                    .text_color(if is_active {
                                        tokens.accent_primary
                                    } else {
                                        tokens.text_muted
                                    })
                                    .opacity(if reveal_chrome { 1.0 } else { 0.0 })
                                    .group_hover(group_name.clone(), |s| s.opacity(1.0))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.seek_to_seconds(
                                            seg_start,
                                            Some(seg_id_ts.clone()),
                                            cx,
                                        );
                                    }))
                                    .child(format_timestamp(seg.start)),
                            )
                            // Col 2: wide reading text + translation
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(content)
                                    .children(translation_block),
                            )
                            // Col 3: hover segment actions (Edit / Merge / Enroll / Delete+confirm)
                            .child(
                                h_flex()
                                    .w(px(124.0))
                                    .h(px(30.375))
                                    .flex_shrink_0()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(4.0))
                                    .opacity(if reveal_chrome { 1.0 } else { 0.0 })
                                    .group_hover(group_name, |s| s.opacity(1.0))
                                    .child(
                                        h_flex()
                                            .id(SharedString::from(format!(
                                                "seg-act-edit-{seg_id}"
                                            )))
                                            .size(px(28.0))
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(13.0))
                                            .text_color(tokens.text_secondary)
                                            .cursor_pointer()
                                            .hover(move |s| {
                                                s.bg(tokens.bg_hover)
                                                    .text_color(tokens.text_primary)
                                            })
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.start_editing(&seg_id_edit_btn, window, cx);
                                            }))
                                            .child(Icon::new(IconName::SquarePen).size(px(14.0))),
                                    )
                                    .when(has_next, |this| {
                                        this.child(
                                            h_flex()
                                                .id(SharedString::from(format!(
                                                    "seg-act-merge-{seg_id}"
                                                )))
                                                .size(px(28.0))
                                                .items_center()
                                                .justify_center()
                                                .rounded(px(13.0))
                                                .text_color(tokens.text_secondary)
                                                .cursor_pointer()
                                                .hover(move |s| {
                                                    s.bg(tokens.bg_hover)
                                                        .text_color(tokens.text_primary)
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.merge_segment_with_next(&seg_id_merge, cx);
                                                }))
                                                .child(
                                                    Icon::new(IconName::CornerDownLeft)
                                                        .size(px(14.0)),
                                                ),
                                        )
                                    })
                                    .children(seg_enroll_btn)
                                    .child(
                                        div()
                                            .relative()
                                            .child(
                                                h_flex()
                                                    .id(SharedString::from(format!(
                                                        "seg-act-del-{seg_id}"
                                                    )))
                                                    .size(px(28.0))
                                                    .items_center()
                                                    .justify_center()
                                                    .rounded(px(13.0))
                                                    .bg(if is_delete_open {
                                                        tokens.danger_bg
                                                    } else {
                                                        transparent_black()
                                                    })
                                                    .text_color(if is_delete_open {
                                                        tokens.danger
                                                    } else {
                                                        tokens.text_secondary
                                                    })
                                                    .cursor_pointer()
                                                    .hover(move |s| {
                                                        s.bg(tokens.danger_bg)
                                                            .text_color(tokens.danger)
                                                    })
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        |_, window, cx| {
                                                            window.prevent_default();
                                                            cx.stop_propagation();
                                                        },
                                                    )
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.delete_confirm_segment_id = if this
                                                            .delete_confirm_segment_id
                                                            .as_deref()
                                                            == Some(seg_id_del_toggle.as_str())
                                                        {
                                                            None
                                                        } else {
                                                            Some(seg_id_del_toggle.clone())
                                                        };
                                                        cx.notify();
                                                    }))
                                                    .child(
                                                        Icon::new(IconName::Trash).size(px(14.0)),
                                                    ),
                                            )
                                            .children(delete_popover),
                                    ),
                            ),
                    )
                    .into_any_element()
            })
            .collect();

        let word_count = self.total_word_count();
        let search_island = self
            .show_search
            .then(|| self.render_floating_search_island(&matches, tokens, cx));

        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                v_flex()
                    .size_full()
                    .sona_overflow_y_scroll("transcript-segments-scroll")
                    .px(px(16.0))
                    .pb(px(80.0))
                    .child(div().w_full().h(px(56.0)).flex_shrink_0())
                    .children(rows),
            )
            .children(search_island)
            .child(
                div()
                    .absolute()
                    .bottom(px(16.0))
                    .right(px(20.0))
                    .h(px(26.0))
                    .px(px(10.0))
                    .rounded_full()
                    .bg(tokens.bg_elevated)
                    .border_1()
                    .border_color(tokens.border)
                    .shadow(tokens.shadow_xs())
                    .flex()
                    .items_center()
                    .text_size(px(11.5))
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

        let toolbar = self.active_editor.as_ref().map(|ed| {
            deferred(
                div()
                    .absolute()
                    .top(px(10.0))
                    .left(relative(0.5))
                    .ml(px(-148.0))
                    .child(EditorToolbar::new(ed.clone())),
            )
            .with_priority(20)
        });

        let autosave_badge = (self.is_dirty || self.active_editor.is_some()).then(|| {
            let label = if self.is_dirty {
                tr("editor.autosave_saving", "Saving...")
            } else {
                tr("editor.autosave_saved", "Saved")
            };
            div()
                .absolute()
                .top(px(14.0))
                .right(px(24.0))
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if self.is_dirty {
                    tokens.info
                } else {
                    tokens.text_muted
                })
                .child(label)
        });

        let notice_banner = self.status_notice.clone().map(|notice| {
            h_flex()
                .w_full()
                .px(px(24.0))
                .py(px(8.0))
                .justify_between()
                .items_center()
                .gap(px(12.0))
                .bg(tokens.bg_secondary)
                .border_b_1()
                .border_color(tokens.border)
                .child(
                    div()
                        .text_size(px(FONT_SIZE_XS))
                        .text_color(tokens.text_primary)
                        .child(notice),
                )
                .child(
                    SonaButton::new("workbench-notice-dismiss")
                        .ghost()
                        .xs()
                        .icon(IconName::Close)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.status_notice = None;
                            cx.notify();
                        })),
                )
        });

        let context_menu_el = self
            .context_menu
            .as_ref()
            .and_then(|menu| self.render_context_menu(menu, cx));

        let player_bar = if self.audio_path.is_some() {
            cx.try_global::<RuntimeGlobal>()
                .map(|rt| AudioPlayerBar::new(rt.runtime.player().clone(), true))
        } else {
            None
        };

        v_flex()
            .relative()
            .size_full()
            .bg(tokens.bg_primary)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.open_header_dropdown.is_some()
                        || this.speaker_menu_segment_id.is_some()
                        || this.delete_confirm_segment_id.is_some()
                        || this.context_menu.is_some()
                    {
                        this.dismiss_floating_menus();
                        cx.notify();
                    }
                }),
            )
            .children(has_content.then(|| self.render_header(cx)))
            .children(notice_banner)
            .child(
                h_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .items_stretch()
                    .child(self.render_segments(cx))
                    .children(autosave_badge)
                    .children(toolbar),
            )
            .children(context_menu_el)
            .children(player_bar)
    }
}

fn language_display_name(code: &str) -> &'static str {
    TRANSLATION_LANGUAGES
        .iter()
        .find(|(c, _, _)| *c == code)
        .map(|(_, name, _)| *name)
        .unwrap_or("English")
}

fn replace_all_str(source: &str, needle: &str, replacement: &str, case_sensitive: bool) -> String {
    if needle.is_empty() {
        return source.to_string();
    }
    if case_sensitive {
        return source.replace(needle, replacement);
    }
    let lower_src = source.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(source.len());
    let mut cursor = 0usize;
    while let Some(pos) = lower_src[cursor..].find(&lower_needle) {
        let abs = cursor + pos;
        let end = (abs + lower_needle.len()).min(source.len());
        if source.is_char_boundary(abs) && source.is_char_boundary(end) {
            out.push_str(&source[cursor..abs]);
            out.push_str(replacement);
            cursor = end;
        } else {
            break;
        }
    }
    out.push_str(&source[cursor..]);
    out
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
