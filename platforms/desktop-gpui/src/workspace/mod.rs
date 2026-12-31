use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::{App, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use crate::components::FloatingIsland;
use crate::i18n::tr;
use crate::theme::SonaTheme;
use crate::transcript::render_transcript_workbench;

/// `Create` mode: two-column workspace combining live recording + batch import
/// accordion on the left and the active `TranscriptWorkbench` on the right.
pub fn render_create_workspace(window: &mut Window, cx: &mut App) -> impl IntoElement {
    let tokens = SonaTheme::global(cx).tokens;

    h_flex()
        .size_full()
        .items_stretch()
        .gap_3()
        .p_3()
        .bg(tokens.bg_primary)
        .child(
            v_flex()
                .w(px(340.0))
                .flex_shrink_0()
                .h_full()
                .gap_3()
                .child(
                    FloatingIsland::new()
                        .with_padding(16.0)
                        .child(
                            h_flex()
                                .justify_between()
                                .mb_3()
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .child(
                                            Icon::new(IconName::Mic)
                                                .small()
                                                .text_color(tokens.recording),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                .text_color(tokens.text_primary)
                                                .child(tr("live.title", "Live Recording")),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(tokens.text_tertiary)
                                        .child("00:00"),
                                ),
                        )
                        .child(
                            Button::new("start-live-record")
                                .primary()
                                .w_full()
                                .icon(IconName::Mic)
                                .label(tr("live.start", "Start Recording")),
                        ),
                )
                .child(
                    FloatingIsland::new()
                        .with_padding(16.0)
                        .child(
                            h_flex()
                                .gap_2()
                                .mb_2()
                                .child(Icon::new(IconName::Upload).small().text_color(tokens.brand))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(tokens.text_primary)
                                        .child(tr("batch.title", "Batch Import")),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(tokens.text_secondary)
                                .mb_3()
                                .child(tr(
                                    "batch.drop_hint",
                                    "Drop audio or video files here, or import a stream URL.",
                                )),
                        )
                        .child(
                            Button::new("batch-import-files")
                                .outline()
                                .w_full()
                                .icon(IconName::Plus)
                                .label(tr("batch.select_files", "Import Media Files")),
                        ),
                )
                .child(div().flex_1())
                .child(
                    FloatingIsland::new().with_padding(12.0).child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(tokens.text_secondary)
                                    .child(tr("common.transcription_preset", "Preset")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child(tr("common.auto", "Automatic")),
                            ),
                    ),
                ),
        )
        .child(
            v_flex()
                .flex_1()
                .h_full()
                .child(render_transcript_workbench(window, cx)),
        )
}
