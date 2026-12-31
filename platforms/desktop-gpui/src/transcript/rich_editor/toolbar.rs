use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable as _, h_flex};
use gpui_kit::{App, Entity, IntoElement, ParentElement as _, Styled as _, Window, div};

use super::document::InlineFormatFlags;
use super::editor::SegmentEditor;
use crate::i18n::tr;
use crate::theme::SonaTheme;

/// Formatting toolbar synced with the active inline `SegmentEditor`'s
/// selection formats, undo/redo stacks, and segment split action.
#[derive(IntoElement)]
pub struct EditorToolbar {
    editor: Entity<SegmentEditor>,
}

impl EditorToolbar {
    pub fn new(editor: Entity<SegmentEditor>) -> Self {
        Self { editor }
    }
}

impl gpui_kit::RenderOnce for EditorToolbar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let (active_flags, can_undo, can_redo, can_split) = {
            let ed = self.editor.read(cx);
            (
                ed.active_formats(),
                ed.has_undo(),
                ed.has_redo(),
                ed.is_splittable(),
            )
        };

        let format_buttons = [
            ("fmt-bold", "B", InlineFormatFlags::BOLD, "Bold"),
            ("fmt-italic", "I", InlineFormatFlags::ITALIC, "Italic"),
            (
                "fmt-underline",
                "U",
                InlineFormatFlags::UNDERLINE,
                "Underline",
            ),
            (
                "fmt-strike",
                "S",
                InlineFormatFlags::STRIKETHROUGH,
                "Strikethrough",
            ),
            ("fmt-code", "</>", InlineFormatFlags::CODE, "Inline Code"),
        ]
        .into_iter()
        .map(|(id, glyph, flag, tooltip)| {
            let editor = self.editor.clone();
            Button::new(id)
                .ghost()
                .xsmall()
                .selected(active_flags.contains(flag))
                .label(glyph)
                .tooltip(tooltip)
                .on_click(move |_, _, cx| {
                    editor.update(cx, |ed, cx| ed.toggle_format(flag, cx));
                })
        });

        let editor_undo = self.editor.clone();
        let editor_redo = self.editor.clone();
        let editor_split = self.editor.clone();

        h_flex()
            .w_full()
            .justify_between()
            .px_3()
            .py_1()
            .bg(tokens.bg_secondary)
            .border_b_1()
            .border_color(tokens.border_subtle)
            .child(h_flex().gap_1().children(format_buttons))
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new("fmt-split")
                            .ghost()
                            .xsmall()
                            .disabled(!can_split)
                            .label(tr("editor.split_segment", "Split"))
                            .on_click(move |_, _, cx| {
                                editor_split.update(cx, |ed, cx| ed.request_split(cx));
                            }),
                    )
                    .child(
                        div()
                            .w(gpui_kit::px(1.0))
                            .h(gpui_kit::px(14.0))
                            .bg(tokens.border),
                    )
                    .child(
                        Button::new("fmt-undo")
                            .ghost()
                            .xsmall()
                            .disabled(!can_undo)
                            .label(tr("common.undo", "Undo"))
                            .on_click(move |_, _, cx| {
                                editor_undo.update(cx, |ed, cx| ed.undo(cx));
                            }),
                    )
                    .child(
                        Button::new("fmt-redo")
                            .ghost()
                            .xsmall()
                            .disabled(!can_redo)
                            .label(tr("common.redo", "Redo"))
                            .on_click(move |_, _, cx| {
                                editor_redo.update(cx, |ed, cx| ed.redo(cx));
                            }),
                    ),
            )
    }
}
