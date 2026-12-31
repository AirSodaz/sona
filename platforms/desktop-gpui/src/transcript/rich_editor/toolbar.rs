use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable as _, h_flex};
use gpui_kit::{App, Entity, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use super::document::InlineFormatFlags;
use super::editor::SegmentEditor;
use crate::i18n::tr;
use crate::theme::SonaTheme;

/// Floating pill formatting toolbar matching Tauri's `.editor-toolbar`:
/// centered elevated capsule with crisp Lucide format icons, vertical hairline
/// dividers, segment split, and undo/redo actions.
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
            ("fmt-bold", IconName::Bold, InlineFormatFlags::BOLD, "Bold (Ctrl+B)"),
            (
                "fmt-italic",
                IconName::Italic,
                InlineFormatFlags::ITALIC,
                "Italic (Ctrl+I)",
            ),
            (
                "fmt-underline",
                IconName::Underline,
                InlineFormatFlags::UNDERLINE,
                "Underline (Ctrl+U)",
            ),
            (
                "fmt-strike",
                IconName::Strikethrough,
                InlineFormatFlags::STRIKETHROUGH,
                "Strikethrough",
            ),
            ("fmt-code", IconName::Code, InlineFormatFlags::CODE, "Inline Code"),
        ]
        .into_iter()
        .map(|(id, icon, flag, tooltip)| {
            let editor = self.editor.clone();
            Button::new(id)
                .ghost()
                .xsmall()
                .selected(active_flags.contains(flag))
                .icon(icon)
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
            .justify_center()
            .pt(px(10.0))
            .px(px(16.0))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(6.0))
                    .py(px(4.0))
                    .rounded(tokens.radius_lg)
                    .bg(tokens.bg_elevated)
                    .border_1()
                    .border_color(tokens.border)
                    .shadow_md()
                    .children(format_buttons)
                    .child(div().w(px(1.0)).h(px(16.0)).mx(px(3.0)).bg(tokens.border))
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
                    .child(div().w(px(1.0)).h(px(16.0)).mx(px(3.0)).bg(tokens.border))
                    .child(
                        Button::new("fmt-undo")
                            .ghost()
                            .xsmall()
                            .disabled(!can_undo)
                            .icon(IconName::Undo2)
                            .tooltip(tr("common.undo", "Undo"))
                            .on_click(move |_, _, cx| {
                                editor_undo.update(cx, |ed, cx| ed.undo(cx));
                            }),
                    )
                    .child(
                        Button::new("fmt-redo")
                            .ghost()
                            .xsmall()
                            .disabled(!can_redo)
                            .icon(IconName::Redo2)
                            .tooltip(tr("common.redo", "Redo"))
                            .on_click(move |_, _, cx| {
                                editor_redo.update(cx, |ed, cx| ed.redo(cx));
                            }),
                    ),
            )
    }
}
