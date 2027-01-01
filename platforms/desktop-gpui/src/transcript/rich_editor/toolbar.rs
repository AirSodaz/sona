use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ClickEvent, Entity, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::document::InlineFormatFlags;
use super::editor::SegmentEditor;
use crate::i18n::tr;
use crate::theme::{RADIUS_LG, SHADOW_LG, SonaTheme, box_shadows};

/// Floating pill formatting toolbar matching Tauri's `EditorToolbar.tsx` and
/// `editor-toolbar.css` 1:1:
/// - Exact control order: `[Undo] [Redo] | [B] [I] [U] [S] [Code] | [Split ↵]`
/// - `28×28px` icon buttons with `on_mouse_down` `prevent_default()` so clicking
///   toolbar actions never steals focus or text selection from `SegmentEditor`.
#[derive(IntoElement)]
pub struct EditorToolbar {
    editor: Entity<SegmentEditor>,
}

impl EditorToolbar {
    pub fn new(editor: Entity<SegmentEditor>) -> Self {
        Self { editor }
    }

    fn render_tool_btn(
        id: &'static str,
        icon: IconName,
        active: bool,
        disabled: bool,
        tooltip: SharedString,
        tokens: crate::theme::SonaThemeTokens,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        h_flex()
            .id(id)
            .debug_selector(move || id.to_string())
            .size(px(28.0))
            .items_center()
            .justify_center()
            .rounded(px(9.0))
            .bg(if active {
                tokens.bg_secondary
            } else {
                gpui_kit::transparent_black()
            })
            .text_color(if disabled {
                tokens.text_disabled
            } else if active {
                tokens.text_primary
            } else {
                tokens.text_secondary
            })
            .when(disabled, |this| this.opacity(0.45))
            .when(!disabled, |this| {
                this.cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        // Crucial: prevent focus steal so SegmentEditor keeps its selection!
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .hover(move |s| {
                        s.bg(tokens.bg_hover)
                            .text_color(tokens.text_primary)
                    })
                    .on_click(on_click)
            })
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
            })
            .child(Icon::new(icon).size(px(15.0)))
    }
}

impl RenderOnce for EditorToolbar {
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

        let mod_key = if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Ctrl"
        };
        let redo_key = if cfg!(target_os = "macos") {
            "Cmd+Shift+Z"
        } else {
            "Ctrl+Y"
        };

        let editor_undo = self.editor.clone();
        let editor_redo = self.editor.clone();
        let editor_split = self.editor.clone();

        let format_buttons = [
            (
                "fmt-bold",
                IconName::Bold,
                InlineFormatFlags::BOLD,
                format!("{} ({mod_key}+B)", tr("editor.bold", "Bold")),
            ),
            (
                "fmt-italic",
                IconName::Italic,
                InlineFormatFlags::ITALIC,
                format!("{} ({mod_key}+I)", tr("editor.italic", "Italic")),
            ),
            (
                "fmt-underline",
                IconName::Underline,
                InlineFormatFlags::UNDERLINE,
                format!("{} ({mod_key}+U)", tr("editor.underline", "Underline")),
            ),
            (
                "fmt-strike",
                IconName::Strikethrough,
                InlineFormatFlags::STRIKETHROUGH,
                tr("editor.strikethrough", "Strikethrough").to_string(),
            ),
            (
                "fmt-code",
                IconName::Code,
                InlineFormatFlags::CODE,
                tr("editor.code", "Code").to_string(),
            ),
        ]
        .into_iter()
        .map(|(id, icon, flag, tooltip)| {
            let editor = self.editor.clone();
            Self::render_tool_btn(
                id,
                icon,
                active_flags.contains(flag),
                false,
                SharedString::from(tooltip),
                tokens,
                move |_, _, cx| {
                    editor.update(cx, |ed, cx| ed.toggle_format(flag, cx));
                },
            )
        });

        let split_tip = if can_split {
            SharedString::from(format!("{} (Enter)", tr("editor.split_segment", "Split segment")))
        } else {
            tr(
                "editor.split_unavailable_hint",
                "Place the cursor inside the text to split",
            )
        };

        h_flex()
            .id("sona-editor-toolbar")
            .occlude()
            .items_center()
            .gap(px(4.0))
            .px(px(6.0))
            .py(px(3.0))
            .rounded(px(RADIUS_LG))
            .bg(tokens.bg_elevated)
            .border_1()
            .border_color(tokens.border)
            .shadow(box_shadows(SHADOW_LG))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(Self::render_tool_btn(
                "fmt-undo",
                IconName::Undo2,
                false,
                !can_undo,
                SharedString::from(format!("{} ({mod_key}+Z)", tr("editor.undo", "Undo"))),
                tokens,
                move |_, _, cx| {
                    editor_undo.update(cx, |ed, cx| ed.undo(cx));
                },
            ))
            .child(Self::render_tool_btn(
                "fmt-redo",
                IconName::Redo2,
                false,
                !can_redo,
                SharedString::from(format!("{} ({redo_key})", tr("editor.redo", "Redo"))),
                tokens,
                move |_, _, cx| {
                    editor_redo.update(cx, |ed, cx| ed.redo(cx));
                },
            ))
            .child(div().w(px(1.0)).h(px(16.0)).mx(px(3.0)).bg(tokens.border))
            .children(format_buttons)
            .child(div().w(px(1.0)).h(px(16.0)).mx(px(3.0)).bg(tokens.border))
            .child(Self::render_tool_btn(
                "fmt-split",
                IconName::CornerDownLeft,
                false,
                !can_split,
                split_tip,
                tokens,
                move |_, _, cx| {
                    editor_split.update(cx, |ed, cx| ed.request_split(cx));
                },
            ))
    }
}
