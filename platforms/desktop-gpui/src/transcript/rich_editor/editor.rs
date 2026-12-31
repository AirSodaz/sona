use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{
    App, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, FontStyle, FontWeight,
    GlobalElementId, InteractiveElement as _, IntoElement, KeyBinding, LayoutId, MouseButton,
    MouseDownEvent, PaintQuad, ParentElement as _, Pixels, Point, Render, SharedString,
    StrikethroughStyle, Style, Styled as _, TextAlign, TextRun, UTF16Selection, UnderlineStyle,
    Window, WrappedLine, actions, div, fill, point, px, size,
};

use super::document::{InlineFormatFlags, RichTextDocument};
use super::html_codec::{parse_lexical_html, serialize_lexical_html};
use crate::theme::SonaTheme;

const MERGE_ARM_TIMEOUT: Duration = Duration::from_millis(1500);
const EDITOR_KEY_CONTEXT: &str = "SonaSegmentEditor";

actions!(
    sona_segment_editor,
    [
        Backspace,
        Delete,
        MoveLeft,
        MoveRight,
        SelectLeft,
        SelectRight,
        SelectAll,
        MoveHome,
        MoveEnd,
        SplitSegment,
        CancelEdit,
        ToggleBold,
        ToggleItalic,
        ToggleUnderline,
        ToggleStrikethrough,
        ToggleCode,
        Undo,
        Redo,
        Copy,
        Cut,
        Paste,
    ]
);

pub fn bind_editor_keys(cx: &mut App) {
    let ctx = Some(EDITOR_KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new("left", MoveLeft, ctx),
        KeyBinding::new("right", MoveRight, ctx),
        KeyBinding::new("shift-left", SelectLeft, ctx),
        KeyBinding::new("shift-right", SelectRight, ctx),
        KeyBinding::new("home", MoveHome, ctx),
        KeyBinding::new("end", MoveEnd, ctx),
        KeyBinding::new("enter", SplitSegment, ctx),
        KeyBinding::new("escape", CancelEdit, ctx),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-a", SelectAll, ctx),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-a", SelectAll, ctx),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-b", ToggleBold, ctx),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-b", ToggleBold, ctx),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-i", ToggleItalic, ctx),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-i", ToggleItalic, ctx),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-u", ToggleUnderline, ctx),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-u", ToggleUnderline, ctx),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-shift-x", ToggleStrikethrough, ctx),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-shift-x", ToggleStrikethrough, ctx),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-e", ToggleCode, ctx),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-e", ToggleCode, ctx),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-z", Undo, ctx),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-z", Undo, ctx),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-shift-z", Redo, ctx),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-y", Redo, ctx),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-c", Copy, ctx),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-c", Copy, ctx),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-x", Cut, ctx),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-x", Cut, ctx),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-v", Paste, ctx),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-v", Paste, ctx),
    ]);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SegmentEditorEvent {
    Changed {
        segment_id: String,
        html: String,
    },
    SplitRequested {
        segment_id: String,
        left_html: String,
        right_html: String,
    },
    MergePreviousRequested {
        segment_id: String,
    },
    Committed {
        segment_id: String,
        html: String,
    },
}

#[derive(Debug, Clone)]
struct EditorSnapshot {
    document: RichTextDocument,
    selection: Range<usize>,
    selection_reversed: bool,
}

/// Custom GPUI inline rich-text segment editor implementing `EntityInputHandler`
/// for native CJK IME, 5 inline formats (`bold`, `italic`, `underline`,
/// `strikethrough`, `code`), Enter splitting, Backspace double-tap merge guard,
/// and lossless Lexical HTML round-tripping.
pub struct SegmentEditor {
    segment_id: String,
    document: RichTextDocument,
    selection: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    pending_formats: InlineFormatFlags,
    undo_stack: Vec<EditorSnapshot>,
    redo_stack: Vec<EditorSnapshot>,
    merge_armed_at: Option<Instant>,
    focus_handle: FocusHandle,
    last_lines: Arc<Vec<WrappedLine>>,
    last_line_height: Pixels,
    last_bounds: Option<Bounds<Pixels>>,
}

impl EventEmitter<SegmentEditorEvent> for SegmentEditor {}

impl SegmentEditor {
    pub fn new(
        segment_id: impl Into<String>,
        initial_html: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let document = parse_lexical_html(initial_html);
        let end = document.len();
        let pending_formats = document.formats_at(end);
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        Self {
            segment_id: segment_id.into(),
            document,
            selection: end..end,
            selection_reversed: false,
            marked_range: None,
            pending_formats,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            merge_armed_at: None,
            focus_handle,
            last_lines: Arc::new(Vec::new()),
            last_line_height: px(22.0),
            last_bounds: None,
        }
    }

    pub fn segment_id(&self) -> &str {
        &self.segment_id
    }

    pub fn document(&self) -> &RichTextDocument {
        &self.document
    }

    pub fn to_html(&self) -> String {
        serialize_lexical_html(&self.document)
    }

    pub fn selection(&self) -> Range<usize> {
        self.selection.clone()
    }

    pub fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selection.start
        } else {
            self.selection.end
        }
    }

    pub fn active_formats(&self) -> InlineFormatFlags {
        if self.selection.is_empty() {
            self.pending_formats
        } else {
            self.document.common_formats_in(self.selection.clone())
        }
    }

    pub fn has_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn has_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn is_splittable(&self) -> bool {
        let pos = self.cursor_offset();
        pos > 0 && pos < self.document.len()
    }

    pub fn is_merge_armed(&self) -> bool {
        self.merge_armed_at
            .is_some_and(|armed| armed.elapsed() <= MERGE_ARM_TIMEOUT)
    }

    fn push_undo(&mut self) {
        self.undo_stack.push(EditorSnapshot {
            document: self.document.clone(),
            selection: self.selection.clone(),
            selection_reversed: self.selection_reversed,
        });
        if self.undo_stack.len() > 100 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn emit_changed(&self, cx: &mut Context<Self>) {
        cx.emit(SegmentEditorEvent::Changed {
            segment_id: self.segment_id.clone(),
            html: self.to_html(),
        });
    }

    pub fn toggle_format(&mut self, flag: InlineFormatFlags, cx: &mut Context<Self>) {
        self.merge_armed_at = None;
        if self.selection.is_empty() {
            self.pending_formats.toggle(flag);
        } else {
            self.push_undo();
            self.document.toggle_format(self.selection.clone(), flag);
            self.pending_formats = self.document.common_formats_in(self.selection.clone());
            self.emit_changed(cx);
        }
        cx.notify();
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(EditorSnapshot {
                document: self.document.clone(),
                selection: self.selection.clone(),
                selection_reversed: self.selection_reversed,
            });
            self.document = prev.document;
            self.selection = prev.selection;
            self.selection_reversed = prev.selection_reversed;
            self.marked_range = None;
            self.pending_formats = self.document.formats_at(self.cursor_offset());
            self.emit_changed(cx);
            cx.notify();
        }
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(EditorSnapshot {
                document: self.document.clone(),
                selection: self.selection.clone(),
                selection_reversed: self.selection_reversed,
            });
            self.document = next.document;
            self.selection = next.selection;
            self.selection_reversed = next.selection_reversed;
            self.marked_range = None;
            self.pending_formats = self.document.formats_at(self.cursor_offset());
            self.emit_changed(cx);
            cx.notify();
        }
    }

    pub fn request_split(&mut self, cx: &mut Context<Self>) {
        if self.marked_range.is_some() || !self.is_splittable() {
            return;
        }
        let pos = self.cursor_offset();
        let (left, right) = self.document.split_at(pos);
        cx.emit(SegmentEditorEvent::SplitRequested {
            segment_id: self.segment_id.clone(),
            left_html: serialize_lexical_html(&left),
            right_html: serialize_lexical_html(&right),
        });
    }

    fn move_cursor(&mut self, offset: usize, keep_anchor: bool, cx: &mut Context<Self>) {
        let clamped = self.document.clamp_char_boundary(offset);
        self.merge_armed_at = None;
        if keep_anchor {
            let anchor = if self.selection_reversed {
                self.selection.end
            } else {
                self.selection.start
            };
            if clamped < anchor {
                self.selection = clamped..anchor;
                self.selection_reversed = true;
            } else {
                self.selection = anchor..clamped;
                self.selection_reversed = false;
            }
        } else {
            self.selection = clamped..clamped;
            self.selection_reversed = false;
        }
        self.pending_formats = self.document.formats_at(self.cursor_offset());
        cx.notify();
    }

    fn handle_backspace(&mut self, cx: &mut Context<Self>) {
        if self.selection.is_empty() && self.selection.start == 0 {
            if self.is_merge_armed() {
                self.merge_armed_at = None;
                cx.emit(SegmentEditorEvent::MergePreviousRequested {
                    segment_id: self.segment_id.clone(),
                });
            } else {
                self.merge_armed_at = Some(Instant::now());
            }
            cx.notify();
            return;
        }

        self.merge_armed_at = None;
        let range = if self.selection.is_empty() {
            let prev = self.document.prev_char_boundary(self.selection.start);
            prev..self.selection.start
        } else {
            self.selection.clone()
        };
        self.push_undo();
        let caret = self
            .document
            .replace_range(range, "", InlineFormatFlags::empty());
        self.selection = caret..caret;
        self.selection_reversed = false;
        self.pending_formats = self.document.formats_at(caret);
        self.emit_changed(cx);
        cx.notify();
    }

    fn handle_delete(&mut self, cx: &mut Context<Self>) {
        self.merge_armed_at = None;
        let range = if self.selection.is_empty() {
            if self.selection.end >= self.document.len() {
                return;
            }
            let next = self.document.next_char_boundary(self.selection.end);
            self.selection.end..next
        } else {
            self.selection.clone()
        };
        self.push_undo();
        let caret = self
            .document
            .replace_range(range, "", InlineFormatFlags::empty());
        self.selection = caret..caret;
        self.selection_reversed = false;
        self.pending_formats = self.document.formats_at(caret);
        self.emit_changed(cx);
        cx.notify();
    }

    fn handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        if let Some(ix) = self.index_for_point(event.position) {
            self.move_cursor(ix, event.modifiers.shift, cx);
        }
    }

    fn index_for_point(&self, point: Point<Pixels>) -> Option<usize> {
        let bounds = self.last_bounds?;
        let local = point - bounds.origin;
        let line_height = self.last_line_height;
        if line_height <= px(0.0) || self.last_lines.is_empty() {
            return Some(self.document.len());
        }

        let mut y_cursor = px(0.0);
        let mut byte_offset = 0usize;
        for (idx, line) in self.last_lines.iter().enumerate() {
            let line_size = line.size(line_height);
            let is_last = idx + 1 == self.last_lines.len();
            if local.y < y_cursor + line_size.height || is_last {
                let rel_pt =
                    gpui_kit::point(local.x.max(px(0.0)), (local.y - y_cursor).max(px(0.0)));
                let local_ix = line
                    .closest_index_for_position(rel_pt, line_height)
                    .unwrap_or_else(|nearest| nearest);
                return Some(self.document.clamp_char_boundary(byte_offset + local_ix));
            }
            y_cursor += line_size.height;
            byte_offset += line.len() + 1;
        }
        Some(self.document.len())
    }

    fn point_for_index(&self, target_byte: usize) -> Option<Point<Pixels>> {
        let bounds = self.last_bounds?;
        let line_height = self.last_line_height;
        if self.last_lines.is_empty() {
            return Some(bounds.origin);
        }

        let mut y_cursor = px(0.0);
        let mut byte_offset = 0usize;
        for (idx, line) in self.last_lines.iter().enumerate() {
            let line_end = byte_offset + line.len();
            let is_last = idx + 1 == self.last_lines.len();
            if target_byte <= line_end || is_last {
                let local_ix = target_byte.saturating_sub(byte_offset).min(line.len());
                if let Some(pos) = line.position_for_index(local_ix, line_height) {
                    return Some(bounds.origin + gpui_kit::point(pos.x, y_cursor + pos.y));
                }
                return Some(bounds.origin + gpui_kit::point(px(0.0), y_cursor));
            }
            y_cursor += line.size(line_height).height;
            byte_offset = line_end + 1;
        }
        Some(bounds.origin)
    }

    fn build_text_runs(&self, window: &Window, cx: &App) -> Vec<TextRun> {
        let tokens = SonaTheme::global(cx).tokens;
        let base_font = window.text_style().font();

        if self.document.is_empty() {
            return vec![TextRun {
                len: 0,
                font: base_font,
                color: tokens.text_primary,
                background_color: None,
                underline: None,
                strikethrough: None,
            }];
        }

        // Collect all split boundaries: format runs + IME marked range.
        let mut boundaries = vec![0usize, self.document.len()];
        for span in self.document.spans() {
            boundaries.push(span.start);
            boundaries.push(span.end);
        }
        if let Some(marked) = &self.marked_range {
            boundaries.push(marked.start.min(self.document.len()));
            boundaries.push(marked.end.min(self.document.len()));
        }
        boundaries.sort_unstable();
        boundaries.dedup();

        let mut runs = Vec::with_capacity(boundaries.len());
        for pair in boundaries.windows(2) {
            let start = pair[0];
            let end = pair[1];
            if start >= end {
                continue;
            }
            let flags = self.document.common_formats_in(start..end);
            let is_marked = self
                .marked_range
                .as_ref()
                .is_some_and(|m| start >= m.start && end <= m.end);

            let mut font = base_font.clone();
            if flags.contains(InlineFormatFlags::BOLD) {
                font.weight = FontWeight::BOLD;
            }
            if flags.contains(InlineFormatFlags::ITALIC) {
                font.style = FontStyle::Italic;
            }
            let background_color = if flags.contains(InlineFormatFlags::CODE) {
                Some(tokens.bg_secondary)
            } else {
                None
            };
            let underline = if is_marked {
                Some(UnderlineStyle {
                    thickness: px(1.5),
                    color: Some(tokens.brand),
                    wavy: true,
                })
            } else if flags.contains(InlineFormatFlags::UNDERLINE) {
                Some(UnderlineStyle {
                    thickness: px(1.0),
                    color: Some(tokens.text_primary),
                    wavy: false,
                })
            } else {
                None
            };
            let strikethrough = if flags.contains(InlineFormatFlags::STRIKETHROUGH) {
                Some(StrikethroughStyle {
                    thickness: px(1.0),
                    color: Some(tokens.text_secondary),
                })
            } else {
                None
            };

            runs.push(TextRun {
                len: end - start,
                font,
                color: tokens.text_primary,
                background_color,
                underline,
                strikethrough,
            });
        }
        runs
    }
}

impl Focusable for SegmentEditor {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EntityInputHandler for SegmentEditor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.document.utf16_range_to_utf8(range_utf16);
        *actual_range = Some(self.document.utf8_range_to_utf16(range.clone()));
        Some(self.document.plain_text()[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.document.utf8_range_to_utf16(self.selection.clone()),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|r| self.document.utf8_range_to_utf16(r.clone()))
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.merge_armed_at = None;
        let range = range_utf16
            .map(|r| self.document.utf16_range_to_utf8(r))
            .or_else(|| self.marked_range.take())
            .unwrap_or_else(|| self.selection.clone());

        self.push_undo();
        let insert_flags = self.pending_formats;
        let caret = self.document.replace_range(range, new_text, insert_flags);
        self.selection = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        self.emit_changed(cx);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.merge_armed_at = None;
        let range = range_utf16
            .map(|r| self.document.utf16_range_to_utf8(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selection.clone());

        let start = range.start;
        let insert_flags = self.pending_formats;
        let end = self.document.replace_range(range, new_text, insert_flags);

        if new_text.is_empty() {
            self.marked_range = None;
        } else {
            self.marked_range = Some(start..end);
        }

        self.selection = if let Some(rel_utf16) = new_selected_range_utf16 {
            let base_utf16 = self.document.utf8_to_utf16(start);
            self.document
                .utf16_range_to_utf8((base_utf16 + rel_utf16.start)..(base_utf16 + rel_utf16.end))
        } else {
            end..end
        };
        self.selection_reversed = false;
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.document.utf16_range_to_utf8(range_utf16);
        let origin = self.point_for_index(range.start).unwrap_or(bounds.origin);
        Some(Bounds::new(origin, size(px(2.0), self.last_line_height)))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        self.index_for_point(point)
            .map(|byte_ix| self.document.utf8_to_utf16(byte_ix))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selection = self.document.utf16_range_to_utf8(range_utf16);
        self.selection_reversed = false;
        self.pending_formats = self.document.common_formats_in(self.selection.clone());
        cx.notify();
    }
}

impl Render for SegmentEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let is_merge_armed = self.is_merge_armed();
        let entity = cx.entity();

        div()
            .id(SharedString::from(format!(
                "segment-editor-{}",
                self.segment_id
            )))
            .key_context(EDITOR_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .w_full()
            .px_2()
            .py_1()
            .rounded(tokens.radius_xs)
            .bg(tokens.bg_input)
            .border_1()
            .border_color(if is_merge_armed {
                tokens.warning
            } else {
                tokens.brand
            })
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_mouse_down))
            .on_action(cx.listener(|this, _: &Backspace, _, cx| this.handle_backspace(cx)))
            .on_action(cx.listener(|this, _: &Delete, _, cx| this.handle_delete(cx)))
            .on_action(cx.listener(|this, _: &MoveLeft, _, cx| {
                let target = if !this.selection.is_empty() {
                    this.selection.start
                } else {
                    this.document.prev_char_boundary(this.selection.start)
                };
                this.move_cursor(target, false, cx);
            }))
            .on_action(cx.listener(|this, _: &MoveRight, _, cx| {
                let target = if !this.selection.is_empty() {
                    this.selection.end
                } else {
                    this.document.next_char_boundary(this.selection.end)
                };
                this.move_cursor(target, false, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| {
                let prev = this.document.prev_char_boundary(this.cursor_offset());
                this.move_cursor(prev, true, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| {
                let next = this.document.next_char_boundary(this.cursor_offset());
                this.move_cursor(next, true, cx);
            }))
            .on_action(cx.listener(|this, _: &MoveHome, _, cx| this.move_cursor(0, false, cx)))
            .on_action(cx.listener(|this, _: &MoveEnd, _, cx| {
                let end = this.document.len();
                this.move_cursor(end, false, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.selection = 0..this.document.len();
                this.selection_reversed = false;
                this.pending_formats = this.document.common_formats_in(this.selection.clone());
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SplitSegment, _, cx| this.request_split(cx)))
            .on_action(cx.listener(|this, _: &CancelEdit, _, cx| {
                cx.emit(SegmentEditorEvent::Committed {
                    segment_id: this.segment_id.clone(),
                    html: this.to_html(),
                });
            }))
            .on_action(cx.listener(|this, _: &ToggleBold, _, cx| {
                this.toggle_format(InlineFormatFlags::BOLD, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleItalic, _, cx| {
                this.toggle_format(InlineFormatFlags::ITALIC, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleUnderline, _, cx| {
                this.toggle_format(InlineFormatFlags::UNDERLINE, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleStrikethrough, _, cx| {
                this.toggle_format(InlineFormatFlags::STRIKETHROUGH, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleCode, _, cx| {
                this.toggle_format(InlineFormatFlags::CODE, cx);
            }))
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo(cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.redo(cx)))
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                if !this.selection.is_empty() {
                    let selected = &this.document.plain_text()[this.selection.clone()];
                    cx.write_to_clipboard(ClipboardItem::new_string(selected.to_string()));
                }
            }))
            .on_action(cx.listener(|this, _: &Cut, _, cx| {
                if !this.selection.is_empty() {
                    let selected = this.document.plain_text()[this.selection.clone()].to_string();
                    cx.write_to_clipboard(ClipboardItem::new_string(selected));
                    this.push_undo();
                    let caret = this.document.replace_range(
                        this.selection.clone(),
                        "",
                        InlineFormatFlags::empty(),
                    );
                    this.selection = caret..caret;
                    this.selection_reversed = false;
                    this.emit_changed(cx);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &Paste, window, cx| {
                if let Some(item) = cx.read_from_clipboard()
                    && let Some(text) = item.text()
                {
                    this.replace_text_in_range(None, &text, window, cx);
                }
            }))
            .child(RichTextCanvasElement { editor: entity })
    }
}

struct RichTextCanvasElement {
    editor: Entity<SegmentEditor>,
}

struct RichTextPrepaintState {
    lines: Arc<Vec<WrappedLine>>,
    line_height: Pixels,
    cursor_quad: Option<PaintQuad>,
    selection_quads: Vec<PaintQuad>,
}

impl Element for RichTextCanvasElement {
    type RequestLayoutState = ();
    type PrepaintState = RichTextPrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui_kit::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = gpui_kit::relative(1.0).into();
        let line_height = window.line_height();
        let line_count = self
            .editor
            .read(cx)
            .last_lines
            .iter()
            .map(|l| l.wrap_boundaries.len() + 1)
            .sum::<usize>()
            .max(1);
        style.min_size.height = (line_height * line_count as f32).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui_kit::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let font_size = window.text_style().font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let wrap_width = Some(bounds.size.width.max(px(40.0)));
        let tokens = SonaTheme::global(cx).tokens;

        let (text, runs, selection, cursor_offset, is_focused) = {
            let ed = self.editor.read(cx);
            (
                SharedString::from(ed.document.plain_text().to_string()),
                ed.build_text_runs(window, cx),
                ed.selection.clone(),
                ed.cursor_offset(),
                ed.focus_handle.is_focused(window),
            )
        };

        let lines = Arc::new(if text.is_empty() {
            Vec::new()
        } else {
            window
                .text_system()
                .shape_text(text, font_size, &runs, wrap_width, None)
                .map(|sv| sv.into_vec())
                .unwrap_or_default()
        });

        self.editor.update(cx, |ed, _| {
            ed.last_lines = Arc::clone(&lines);
            ed.last_line_height = line_height;
            ed.last_bounds = Some(bounds);
        });

        let mut selection_quads = Vec::new();
        let mut cursor_quad = None;

        if is_focused {
            let ed = self.editor.read(cx);
            if selection.is_empty() {
                let caret_origin = ed.point_for_index(cursor_offset).unwrap_or(bounds.origin);
                cursor_quad = Some(fill(
                    Bounds::new(caret_origin, size(px(1.5), line_height)),
                    tokens.brand,
                ));
            } else if let (Some(p0), Some(p1)) = (
                ed.point_for_index(selection.start),
                ed.point_for_index(selection.end),
            ) {
                let x0 = p0.x.min(p1.x);
                let x1 = p0.x.max(p1.x).max(x0 + px(4.0));
                let y0 = p0.y.min(p1.y);
                let height = (p0.y.max(p1.y) - y0) + line_height;
                selection_quads.push(fill(
                    Bounds::new(point(x0, y0), size(x1 - x0, height)),
                    tokens.brand_light,
                ));
            }
        }

        RichTextPrepaintState {
            lines,
            line_height,
            cursor_quad,
            selection_quads,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui_kit::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.editor.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.editor.clone()),
            cx,
        );

        for quad in prepaint.selection_quads.drain(..) {
            window.paint_quad(quad);
        }

        let mut origin = bounds.origin;
        for line in prepaint.lines.iter() {
            let _ = line.paint_background(
                origin,
                prepaint.line_height,
                TextAlign::Left,
                Some(bounds),
                window,
                cx,
            );
            let _ = line.paint(
                origin,
                prepaint.line_height,
                TextAlign::Left,
                Some(bounds),
                window,
                cx,
            );
            origin.y += line.size(prepaint.line_height).height;
        }

        if let Some(quad) = prepaint.cursor_quad.take() {
            window.paint_quad(quad);
        }
    }
}
