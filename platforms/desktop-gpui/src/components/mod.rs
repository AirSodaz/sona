pub mod audio_player;
pub mod export_modal;

use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, div, px,
};

pub use audio_player::AudioPlayerBar;
pub use export_modal::open_export_dialog;

use crate::theme::SonaTheme;

/// Sona's signature floating-island surface container matching the Tauri UI
/// visual hierarchy (elevated warm surface, hairline border, soft radius).
#[derive(IntoElement)]
pub struct FloatingIsland {
    children: Vec<AnyElement>,
    padding_px: f32,
}

impl FloatingIsland {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
            padding_px: 16.0,
        }
    }

    pub fn with_padding(mut self, padding_px: f32) -> Self {
        self.padding_px = padding_px;
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl Default for FloatingIsland {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for FloatingIsland {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        div()
            .flex()
            .flex_col()
            .bg(tokens.bg_elevated)
            .border_1()
            .border_color(tokens.border)
            .rounded(tokens.radius_md)
            .p(px(self.padding_px))
            .children(self.children)
    }
}
