use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::{App, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use crate::components::FloatingIsland;
use crate::i18n::tr;
use crate::theme::SonaTheme;

/// Right-hand transcript editing workbench placeholder (M3 target: custom
/// inline rich-text `SegmentEditor` + native `cpal`/`symphonia`/WSOLA player).
pub fn render_transcript_workbench(_window: &mut Window, cx: &mut App) -> impl IntoElement {
    let tokens = SonaTheme::global(cx).tokens;

    FloatingIsland::new()
        .with_padding(0.0)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .px_4()
                .py_3()
                .border_b_1()
                .border_color(tokens.border_subtle)
                .child(
                    h_flex()
                        .gap_2()
                        .child(Icon::new(IconName::Mic).small().text_color(tokens.brand))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .text_color(tokens.text_primary)
                                .child(tr("transcript.untitled", "Untitled Transcript")),
                        ),
                )
                .child(
                    h_flex()
                        .gap_1()
                        .child(
                            Button::new("workbench-polish")
                                .ghost()
                                .small()
                                .icon(IconName::Sparkles)
                                .label(tr("transcript.polish", "Polish")),
                        )
                        .child(
                            Button::new("workbench-export")
                                .ghost()
                                .small()
                                .icon(IconName::Upload)
                                .label(tr("common.export", "Export")),
                        ),
                ),
        )
        .child(
            v_flex()
                .flex_1()
                .min_h(px(320.0))
                .items_center()
                .justify_center()
                .gap_2()
                .p_6()
                .child(
                    Icon::new(IconName::Mic)
                        .large()
                        .text_color(tokens.text_muted),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_color(tokens.text_secondary)
                        .child(tr("transcript.empty_title", "Ready to transcribe")),
                )
                .child(div().text_xs().text_color(tokens.text_tertiary).child(tr(
                    "transcript.empty_hint",
                    "Start a live recording or import audio/video files on the left.",
                ))),
        )
}
