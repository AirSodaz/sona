use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    ClipboardItem, Context, Entity, FontWeight, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, Window, div, px,
};

use crate::i18n::tr;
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
            bg_opacity: 0.84,
            locked: false,
            is_open: false,
        }
    }
}

/// Borderless, transparent, always-on-top bilingual live caption overlay.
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
        let tokens = SonaTheme::global(cx).tokens;
        let state = self.state.read(cx);
        let primary = state.primary_text.clone();
        let translation = state
            .bilingual
            .then(|| state.translation_text.clone())
            .flatten();
        let font_size = px(state.font_size_px.clamp(14.0, 36.0));
        let locked = state.locked;
        let mut bg = tokens.bg_elevated;
        bg.a = state.bg_opacity.clamp(0.35, 0.98);

        let copy_text = match &translation {
            Some(t) if !t.is_empty() => format!("{primary}\n{t}"),
            _ => primary.to_string(),
        };

        v_flex()
            .size_full()
            .justify_between()
            .px_5()
            .py_3()
            .rounded(tokens.radius_md)
            .bg(bg)
            .border_1()
            .border_color(if locked {
                tokens.border_subtle
            } else {
                tokens.brand
            })
            .child(
                h_flex()
                    .justify_between()
                    .children((!locked).then(|| {
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_tertiary)
                            .child(tr("tools.subtitles.title", "Live Subtitles"))
                    }))
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("caption-copy")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Copy)
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copy_text.clone(),
                                        ));
                                    }),
                            )
                            .child(
                                Button::new("caption-lock")
                                    .ghost()
                                    .xsmall()
                                    .label(if locked { "Unlock" } else { "Lock" })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.state.update(cx, |s, cx| {
                                            s.locked = !s.locked;
                                            cx.notify();
                                        });
                                    })),
                            )
                            .child(
                                Button::new("caption-close")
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
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .justify_center()
                    .gap_1()
                    .child(
                        div()
                            .text_size(font_size)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_primary)
                            .child(primary),
                    )
                    .children(translation.map(|tr_line| {
                        div()
                            .text_size(px((state.font_size_px * 0.8).clamp(12.0, 28.0)))
                            .text_color(tokens.text_secondary)
                            .child(tr_line)
                    })),
            )
    }
}
