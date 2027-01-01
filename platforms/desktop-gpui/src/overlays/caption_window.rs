use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Entity, FontWeight, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Subscription, Window, div, px, rgba, white,
};

use crate::theme::SonaTheme;

/// Shared reactive state driving the floating always-on-top `CaptionWindow`.
pub struct CaptionState {
    pub primary_text: SharedString,
    pub translation_text: Option<SharedString>,
    pub bilingual: bool,
    pub font_size_px: f32,
    pub bg_opacity: f32,
    pub locked: bool,
    pub is_open: bool,
}

impl Default for CaptionState {
    fn default() -> Self {
        Self {
            primary_text: SharedString::from("Listening for speech…"),
            translation_text: None,
            bilingual: true,
            font_size_px: 20.0,
            bg_opacity: 0.72,
            locked: false,
            is_open: false,
        }
    }
}

/// Borderless, transparent, always-on-top bilingual live caption overlay
/// aligned 1:1 with Tauri's `CaptionWindow`.
pub struct CaptionWindowView {
    state: Entity<CaptionState>,
    _subscription: Subscription,
}

impl CaptionWindowView {
    pub fn new(state: Entity<CaptionState>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&state, |_, _, cx| cx.notify());
        Self {
            state,
            _subscription: subscription,
        }
    }
}

impl Render for CaptionWindowView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _tokens = SonaTheme::global(cx).tokens;
        let state = self.state.read(cx);
        let primary = state.primary_text.clone();
        let translation = state
            .bilingual
            .then(|| state.translation_text.clone())
            .flatten();
        let font_size = px(state.font_size_px.clamp(14.0, 36.0));
        let bg = rgba(0x5555_55cc);

        div().size_full().bg(white()).child(
            div()
                .w_full()
                .min_h(px(46.0))
                .px(px(20.0))
                .py(px(10.0))
                .rounded(px(16.0))
                .bg(bg)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(4.0))
                .when(!primary.is_empty(), |this| {
                    this.child(
                        div()
                            .text_size(font_size)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(white())
                            .child(primary),
                    )
                })
                .children(translation.filter(|t| !t.is_empty()).map(|tr_line| {
                    div()
                        .text_size(px((state.font_size_px * 0.78).clamp(12.0, 28.0)))
                        .text_color(rgba(0xffff_ffcc))
                        .child(tr_line)
                })),
        )
    }
}
