use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, FontWeight, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Window, div, px,
};
use sona_desktop_runtime::TranscriptionOptionsSnapshot;

use crate::components::sona::{SonaButton, SonaModal, SonaModalSize, open_flush_dialog};
use crate::i18n::tr;
use crate::runtime::RuntimeGlobal;
use crate::theme::{RADIUS_SM, SonaTheme};

type OnEnqueuedCallback = Box<dyn Fn(&mut Window, &mut App) + 'static>;

pub struct UrlStreamModalView {
    url_input: Entity<InputState>,
    title_input: Entity<InputState>,
    options: TranscriptionOptionsSnapshot,
    error_message: Option<SharedString>,
    on_enqueued: OnEnqueuedCallback,
}

impl UrlStreamModalView {
    pub fn new(
        options: TranscriptionOptionsSnapshot,
        on_enqueued: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let url_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("https://example.com/audio.mp3 or rtsp://...")
        });
        let title_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("batch.url_title_placeholder", "Optional custom title"))
        });
        Self {
            url_input,
            title_input,
            options,
            error_message: None,
            on_enqueued: Box::new(on_enqueued),
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.url_input.read(cx).value().to_string();
        let title = self.title_input.read(cx).value().to_string();
        let opt_title = (!title.trim().is_empty()).then_some(title);

        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
            self.error_message = Some(SharedString::from("Desktop runtime unavailable"));
            cx.notify();
            return;
        };

        match rt_global
            .runtime
            .batch()
            .enqueue_url_stream(&url, opt_title, self.options.clone())
        {
            Ok(_) => {
                self.error_message = None;
                (self.on_enqueued)(window, cx);
                window.close_dialog(cx);
            }
            Err(err) => {
                self.error_message = Some(SharedString::from(err.to_string()));
                cx.notify();
            }
        }
    }
}

impl Render for UrlStreamModalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let url_focused = self.url_input.read(cx).focus_handle(cx).is_focused(window);
        let title_focused = self
            .title_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);

        SonaModal::new("url-stream-import-modal", SonaModalSize::Md)
            .title(tr("batch.import_url", "Import URL / Stream"))
            .body(
                v_flex()
                    .w_full()
                    .gap(px(14.0))
                    .child(
                        v_flex()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child(tr("batch.stream_url", "Stream or Media URL")),
                            )
                            .child(
                                div()
                                    .h(px(36.0))
                                    .px(px(12.0))
                                    .rounded(px(RADIUS_SM))
                                    .bg(if url_focused {
                                        tokens.field_focus_surface
                                    } else {
                                        tokens.bg_elevated
                                    })
                                    .border_1()
                                    .border_color(if url_focused {
                                        tokens.field_focus_border
                                    } else {
                                        tokens.border
                                    })
                                    .when(url_focused, |s| s.shadow(tokens.field_focus_shadow()))
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .flex_1()
                                            .child(Input::new(&self.url_input).appearance(false)),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child(tr("batch.stream_title", "Title (optional)")),
                            )
                            .child(
                                div()
                                    .h(px(36.0))
                                    .px(px(12.0))
                                    .rounded(px(RADIUS_SM))
                                    .bg(if title_focused {
                                        tokens.field_focus_surface
                                    } else {
                                        tokens.bg_elevated
                                    })
                                    .border_1()
                                    .border_color(if title_focused {
                                        tokens.field_focus_border
                                    } else {
                                        tokens.border
                                    })
                                    .when(title_focused, |s| s.shadow(tokens.field_focus_shadow()))
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .flex_1()
                                            .child(Input::new(&self.title_input).appearance(false)),
                                    ),
                            ),
                    )
                    .children(self.error_message.clone().map(|err| {
                        div()
                            .text_size(px(12.5))
                            .text_color(tokens.danger)
                            .child(err)
                    })),
            )
            .footer(
                h_flex()
                    .gap(px(8.0))
                    .child(
                        SonaButton::new("url-stream-cancel")
                            .secondary()
                            .label(tr("common.cancel", "Cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        SonaButton::new("url-stream-submit")
                            .primary()
                            .icon(IconName::Plus)
                            .label(tr("batch.add_to_queue", "Add to Queue"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit(window, cx);
                            })),
                    ),
            )
    }
}

pub fn open_url_stream_dialog(
    options: TranscriptionOptionsSnapshot,
    on_enqueued: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| UrlStreamModalView::new(options, on_enqueued, window, cx));
    open_flush_dialog(
        SonaModalSize::Md.width(),
        true,
        move |_, _| view.clone().into_any_element(),
        window,
        cx,
    );
}
