use gpui_kit::component::text::TextView;
use gpui_kit::component::{WindowExt as _, v_flex};
use gpui_kit::{App, ParentElement as _, SharedString, Styled as _, Window, div, px};

use crate::i18n::tr;
use crate::theme::SonaTheme;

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

    window.open_dialog(cx, move |dialog, _window, cx| {
        let tokens = SonaTheme::global(cx).tokens;
        dialog
            .title(tr("release_notes.title", "What's New in Sona"))
            .w(px(600.0))
            .child(
                v_flex().w_full().gap_3().py_2().child(
                    div()
                        .p_3()
                        .rounded(tokens.radius_sm)
                        .bg(tokens.bg_secondary)
                        .child(TextView::markdown("release-notes-md", markdown.clone())),
                ),
            )
    });
}
