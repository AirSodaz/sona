use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    Bounds, ClipboardItem, Context, Entity, FontWeight, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, Window, canvas, div, fill, point, px, size,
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
            preview_text: SharedString::from("Speak now…"),
            levels: [0.22, 0.45, 0.72, 0.48, 0.25],
            history: Vec::new(),
            is_open: false,
        }
    }
}

/// Borderless, transparent, non-activating always-on-top dictation pill with
/// 5-bar real-time voice level meter.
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
        let preview = state.preview_text.clone();
        let copy_text = preview.to_string();
        let (phase_label, accent) = match state.phase {
            VoiceTypingPhase::Idle => ("Ready", tokens.text_tertiary),
            VoiceTypingPhase::Listening => ("Listening", tokens.recording),
            VoiceTypingPhase::Polishing => ("Polishing", tokens.brand),
            VoiceTypingPhase::Done => ("Inserted", tokens.success),
        };

        let mut bg = tokens.bg_elevated;
        bg.a = 0.94;

        h_flex()
            .size_full()
            .items_center()
            .gap_3()
            .px_4()
            .py_2()
            .rounded(tokens.radius_lg)
            .bg(bg)
            .border_1()
            .border_color(accent)
            .child(
                div().w(px(34.0)).h(px(24.0)).child(
                    canvas(
                        move |_bounds, _window, _cx| (),
                        move |bounds: Bounds<gpui_kit::Pixels>, _, window, _| {
                            let gap = px(3.0);
                            let count = levels.len();
                            let bar_w = ((bounds.size.width - gap * (count - 1) as f32)
                                / count as f32)
                                .max(px(3.0));
                            let max_h = bounds.size.height.max(px(4.0));
                            for (i, lvl) in levels.iter().enumerate() {
                                let h = max_h * lvl.clamp(0.18, 1.0);
                                let x = bounds.origin.x + (bar_w + gap) * i as f32;
                                let y = bounds.origin.y + (max_h - h) * 0.5;
                                window.paint_quad(fill(
                                    Bounds::new(point(x, y), size(bar_w, h)),
                                    accent,
                                ));
                            }
                        },
                    )
                    .size_full(),
                ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .overflow_hidden()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(accent)
                            .child(phase_label),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(tokens.text_primary)
                            .child(preview),
                    ),
            )
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new("vt-overlay-copy")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Copy)
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                            }),
                    )
                    .child(
                        Button::new("vt-overlay-close")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Close)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.state.update(cx, |s, cx| {
                                    s.is_open = false;
                                    cx.notify();
                                });
                                window.remove_window();
                            })),
                    ),
            )
    }
}
