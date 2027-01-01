use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    Bounds, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    canvas, div, fill, point, px, rgb, rgba, size, white,
};

use crate::theme::SonaTheme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VoiceTypingPhase {
    #[default]
    Idle,
    Listening,
    Polishing,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceTypingHistoryEntry {
    pub id: String,
    pub text: String,
    pub timestamp_label: String,
}

/// Shared reactive state driving the non-activating `VoiceTypingOverlay` and
/// the `Tools > Voice Typing` history list.
pub struct VoiceTypingState {
    pub phase: VoiceTypingPhase,
    pub preview_text: SharedString,
    pub levels: [f32; 5],
    pub history: Vec<VoiceTypingHistoryEntry>,
    pub is_open: bool,
}

impl Default for VoiceTypingState {
    fn default() -> Self {
        Self {
            phase: VoiceTypingPhase::Listening,
            preview_text: SharedString::from("Listening..."),
            levels: [0.28, 0.56, 0.84, 0.62, 0.34],
            history: Vec::new(),
            is_open: false,
        }
    }
}

/// Borderless, transparent, non-activating always-on-top dictation pill
/// aligned 1:1 with Tauri's `VoiceTypingOverlay`.
pub struct VoiceTypingOverlayView {
    state: Entity<VoiceTypingState>,
    _subscription: Subscription,
}

impl VoiceTypingOverlayView {
    pub fn new(state: Entity<VoiceTypingState>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&state, |_, _, cx| cx.notify());
        Self {
            state,
            _subscription: subscription,
        }
    }
}

impl Render for VoiceTypingOverlayView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let state = self.state.read(cx);
        let levels = state.levels;
        let label = match state.phase {
            VoiceTypingPhase::Idle => "Ready",
            VoiceTypingPhase::Listening => "Listening...",
            VoiceTypingPhase::Polishing => "Polishing...",
            VoiceTypingPhase::Done => "Done",
        };
        let bar_color = tokens.success;

        div()
            .size_full()
            .bg(white())
            .pb(px(10.0))
            .flex()
            .items_center()
            .justify_center()
            .child(
                h_flex()
                    .h(px(48.0))
                    .px(px(18.0))
                    .gap(px(12.0))
                    .items_center()
                    .rounded(px(18.0))
                    .bg(rgb(0x2d2d2d))
                    .shadow_lg()
                    .child(
                        div().w(px(26.0)).h(px(18.0)).child(
                            canvas(
                                move |_bounds, _window, _cx| (),
                                move |bounds: Bounds<gpui_kit::Pixels>, _, window, _| {
                                    let gap = px(3.0);
                                    let bar_w = px(3.0);
                                    let max_h = bounds.size.height.max(px(4.0));
                                    for (i, lvl) in levels.iter().enumerate() {
                                        let h = (max_h * lvl.clamp(0.22, 1.0)).max(px(4.0));
                                        let x = bounds.origin.x + (bar_w + gap) * i as f32;
                                        let y = bounds.origin.y + (max_h - h) * 0.5;
                                        window.paint_quad(fill(
                                            Bounds::new(point(x, y), size(bar_w, h)),
                                            bar_color,
                                        ));
                                    }
                                },
                            )
                            .size_full(),
                        ),
                    )
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(white())
                            .child(label),
                    )
                    .child(
                        div()
                            .id("vt-overlay-close")
                            .cursor_pointer()
                            .pl(px(4.0))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.state.update(cx, |s, cx| {
                                    s.is_open = false;
                                    cx.notify();
                                });
                                window.remove_window();
                            }))
                            .child(
                                Icon::new(IconName::Close)
                                    .size(px(13.0))
                                    .text_color(rgba(0xffff_ff99)),
                            ),
                    ),
            )
    }
}
