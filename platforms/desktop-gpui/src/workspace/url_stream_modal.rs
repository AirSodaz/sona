use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, px,
};
use sona_desktop_runtime::TranscriptionOptionsSnapshot;

use crate::i18n::tr;
use crate::runtime::RuntimeGlobal;
use crate::theme::SonaTheme;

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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        v_flex()
            .w_full()
            .gap_3()
            .py_2()
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_secondary)
                            .child(tr("batch.stream_url", "Stream or Media URL")),
                    )
                    .child(Input::new(&self.url_input).small().cleanable(true)),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_secondary)
                            .child(tr("batch.stream_title", "Title (optional)")),
                    )
                    .child(Input::new(&self.title_input).small().cleanable(true)),
            )
            .children(
                self.error_message
                    .clone()
                    .map(|err| div().text_xs().text_color(tokens.danger).child(err)),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .pt_2()
                    .child(
                        Button::new("url-stream-cancel")
                            .ghost()
                            .small()
                            .label(tr("common.cancel", "Cancel"))
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("url-stream-submit")
                            .primary()
                            .small()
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
    window.open_dialog(cx, move |dialog, _window, _cx| {
        dialog
            .title(tr("batch.import_url", "Import URL / Stream"))
            .w(px(520.0))
            .child(view.clone())
    });
}
