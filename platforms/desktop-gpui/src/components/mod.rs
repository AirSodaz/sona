pub mod audio_player;
pub mod export_modal;
pub mod sona;

use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, div, px,
};

pub use audio_player::AudioPlayerBar;
pub use export_modal::open_export_dialog;

use crate::theme::SonaTheme;

/// Exact width of the left workspace rail across `Create`, `Projects`, and
/// `Tools` modes, matching Tauri's `.panel-left` / `.projects-rail` / `.tools-sidebar`.
pub const LEFT_PANEL_WIDTH: f32 = 350.0;

/// Sona's elevated card surface container matching Tauri's warm-minimalist
/// cards (elevated background, hairline border, soft radius, subtle shadow).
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
            .shadow_xs()
            .p(px(self.padding_px))
            .children(self.children)
    }
}

/// Sona's signature right-hand main workspace island carved out from the
/// seamless warm-gray outer shell (`bg_secondary` header + left rail) with a
/// crisp 1px top/left hairline and 16px top-left corner radius, matching
/// Tauri's `.panel-right`, `.projects-main`, and `.tools-detail-pane`.
#[derive(IntoElement)]
pub struct MainWorkspaceStage {
    children: Vec<AnyElement>,
}

impl MainWorkspaceStage {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
        }
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl Default for MainWorkspaceStage {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for MainWorkspaceStage {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .bg(tokens.bg_primary)
            .border_t_1()
            .border_l_1()
            .border_color(tokens.border)
            .rounded_tl(tokens.radius_lg)
            .overflow_hidden()
            .children(self.children)
    }
}
