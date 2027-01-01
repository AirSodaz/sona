use gpui_kit::component::text::TextView;
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::{
    App, FontWeight, IntoElement as _, ParentElement as _, SharedString, Styled as _, Window, div,
    px,
};

use crate::components::sona::{
    SonaBadgeTone, SonaButton, SonaModal, SonaModalSize, open_flush_dialog, sona_status_badge,
};
use crate::i18n::tr;
use crate::theme::{RADIUS_SM, SonaTheme};

pub fn open_release_notes_dialog(
    version: SharedString,
    channel: SharedString,
    window: &mut Window,
    cx: &mut App,
) {
    let markdown = format!(
        "## Sona {version} ({channel})\n\n\
         ### Highlights\n\
         - **Native GPUI Desktop Engine**: Hardware-accelerated UI with zero WebView overhead.\n\
         - **Shared `sona-desktop-runtime`**: 100% SQLite Schema v12, settings, and model compatibility with Sona Desktop.\n\
         - **Inline Rich-Text Segment Editor**: Native CJK IME support, 5 inline formats, lossless Lexical HTML round-trip, Enter split, and 1.5s Backspace merge guard.\n\
         - **Native WSOLA Audio Engine**: Pitch-preserving 0.5x–2.0x playback built on `symphonia` + `cpal` + `ringbuf`.\n\
         - **Full Workspace Parity**: Create, Projects + Dashboard Charts, 7 Tools + Floating Overlays, and 10-Tab Settings Center.\n"
    );

    open_flush_dialog(
        SonaModalSize::Lg.width(),
        true,
        move |_window, cx| {
            let tokens = SonaTheme::global(cx).tokens;
            let title_el = h_flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(px(18.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr("settings.update_release_notes_btn", "Release notes")),
                )
                .child(sona_status_badge(
                    SharedString::from(format!("v{version} · {channel}")),
                    SonaBadgeTone::Info,
                    None,
                    tokens,
                ));

            SonaModal::new("release-notes-modal", SonaModalSize::Lg)
                .max_height(600.0)
                .title_element(title_el)
                .body(
                    v_flex().w_full().child(
                        div()
                            .p(px(16.0))
                            .rounded(px(RADIUS_SM))
                            .bg(tokens.bg_primary)
                            .border_1()
                            .border_color(tokens.border)
                            .child(TextView::markdown("release-notes-md", markdown.clone())),
                    ),
                )
                .footer(
                    SonaButton::new("release-notes-close")
                        .secondary()
                        .label(tr("common.close", "Close"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .into_any_element()
        },
        window,
        cx,
    );
}
