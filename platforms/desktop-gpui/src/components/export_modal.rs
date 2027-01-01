use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div, px,
};
use sona_core::export::{ExportFormat, ExportMode, ExportTranscriptFileRequest};
use sona_core::transcription::transcript::TranscriptSegment;

use crate::components::sona::{
    SonaButton, SonaModal, SonaModalSize, SonaSegmentedTabItem, SonaSegmentedTabs,
    open_flush_dialog,
};
use crate::i18n::tr;
use crate::runtime::RuntimeGlobal;
use crate::theme::{FONT_SIZE_XS, RADIUS_MD, RADIUS_SM, SonaTheme};

pub struct ExportModalView {
    title: String,
    segments: Vec<TranscriptSegment>,
    format: ExportFormat,
    mode: ExportMode,
    status_message: Option<SharedString>,
    status_is_error: bool,
}

impl ExportModalView {
    pub fn new(title: impl Into<String>, segments: Vec<TranscriptSegment>) -> Self {
        Self {
            title: title.into(),
            segments,
            format: ExportFormat::Srt,
            mode: ExportMode::Original,
            status_message: None,
            status_is_error: false,
        }
    }

    fn extension(&self) -> &'static str {
        match self.format {
            ExportFormat::Srt => "srt",
            ExportFormat::Vtt => "vtt",
            ExportFormat::Txt => "txt",
            ExportFormat::Md => "md",
            ExportFormat::Json => "json",
        }
    }

    fn suggested_filename(&self) -> String {
        let base: String = self
            .title
            .chars()
            .map(|c| match c {
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
                other => other,
            })
            .collect();
        let trimmed = base.trim();
        let stem = if trimmed.is_empty() {
            "transcript"
        } else {
            trimmed
        };
        format!("{stem}.{}", self.extension())
    }

    fn trigger_export(&mut self, cx: &mut Context<Self>) {
        let start_dir = cx
            .try_global::<RuntimeGlobal>()
            .map(|rt| rt.runtime.paths().active_data_dir())
            .unwrap_or_else(|| PathBuf::from("."));
        let suggested = self.suggested_filename();
        let receiver = cx.prompt_for_new_path(&start_dir, Some(&suggested));
        let format = self.format;
        let mode = self.mode;
        let segments = self.segments.clone();

        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = receiver.await else {
                return;
            };
            let output_path = path.to_string_lossy().to_string();
            let result = cx.update(|cx| {
                let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
                    return Err("Desktop runtime unavailable".to_string());
                };
                rt_global
                    .runtime
                    .export_transcript(ExportTranscriptFileRequest {
                        segments,
                        format,
                        mode,
                        output_path: output_path.clone(),
                        bilingual_order: None,
                    })
                    .map_err(|e| e.to_string())
            });
            let _ = this.update(cx, |view, cx| {
                match result {
                    Ok(res) => {
                        view.status_is_error = false;
                        view.status_message = Some(SharedString::from(format!(
                            "Exported {} bytes → {}",
                            res.bytes_written, res.output_path
                        )));
                    }
                    Err(err) => {
                        view.status_is_error = true;
                        view.status_message = Some(SharedString::from(err));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for ExportModalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let formats = [
            (ExportFormat::Srt, "export-fmt-srt", "SRT", "Subtitles"),
            (ExportFormat::Vtt, "export-fmt-vtt", "VTT", "WebVTT"),
            (ExportFormat::Txt, "export-fmt-txt", "TXT", "Plain text"),
            (ExportFormat::Md, "export-fmt-md", "MD", "Markdown"),
            (ExportFormat::Json, "export-fmt-json", "JSON", "Structured"),
        ];
        let modes = [
            (ExportMode::Original, "export-mode-orig", "Original"),
            (ExportMode::Translation, "export-mode-trans", "Translation"),
            (ExportMode::Bilingual, "export-mode-bi", "Bilingual"),
        ];

        SonaModal::new("export-transcript-modal", SonaModalSize::Md)
            .title(tr("export.title", "Export Transcript"))
            .body(
                v_flex()
                    .w_full()
                    .gap(px(18.0))
                    .child(
                        v_flex()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child(tr("export.format", "Format")),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap(px(8.0))
                                    .flex_wrap()
                                    .children(formats.into_iter().map(|(fmt, id, ext, desc)| {
                                        let active = self.format == fmt;
                                        v_flex()
                                            .id(id)
                                            .w(px(80.0))
                                            .py(px(10.0))
                                            .px(px(8.0))
                                            .gap(px(2.0))
                                            .items_center()
                                            .rounded(px(RADIUS_MD))
                                            .bg(if active {
                                                tokens.bg_elevated
                                            } else {
                                                tokens.bg_primary
                                            })
                                            .border_1()
                                            .border_color(if active {
                                                tokens.brand
                                            } else {
                                                tokens.border
                                            })
                                            .when(active, |s| s.shadow(tokens.shadow_xs()))
                                            .cursor_pointer()
                                            .hover(move |s| {
                                                s.bg(tokens.bg_hover)
                                                    .border_color(tokens.border_hover)
                                            })
                                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                                window.prevent_default();
                                                cx.stop_propagation();
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.format = fmt;
                                                cx.notify();
                                            }))
                                            .child(
                                                div()
                                                    .text_size(px(13.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(if active {
                                                        tokens.brand
                                                    } else {
                                                        tokens.text_primary
                                                    })
                                                    .child(ext),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(tokens.text_muted)
                                                    .child(desc),
                                            )
                                    })),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child(tr("export.content", "Content")),
                            )
                            .child(SonaSegmentedTabs::new().items(modes.into_iter().map(
                                |(mode, id, label)| {
                                    SonaSegmentedTabItem::new(
                                        id,
                                        label,
                                        self.mode == mode,
                                        cx.listener(move |this, _, _, cx| {
                                            this.mode = mode;
                                            cx.notify();
                                        }),
                                    )
                                },
                            ))),
                    )
                    .children(self.status_message.clone().map(|msg| {
                        div()
                            .px(px(12.0))
                            .py(px(8.0))
                            .rounded(px(RADIUS_SM))
                            .bg(if self.status_is_error {
                                tokens.danger_bg
                            } else {
                                tokens.success_bg
                            })
                            .text_size(px(FONT_SIZE_XS))
                            .text_color(if self.status_is_error {
                                tokens.danger
                            } else {
                                tokens.success
                            })
                            .child(msg)
                    })),
            )
            .footer(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(tokens.text_muted)
                            .child(format!("{} segments", self.segments.len())),
                    )
                    .child(
                        h_flex()
                            .gap(px(8.0))
                            .child(
                                SonaButton::new("export-cancel")
                                    .secondary()
                                    .label(tr("common.cancel", "Cancel"))
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                SonaButton::new("export-choose-file")
                                    .primary()
                                    .icon(IconName::Download)
                                    .label(tr("export.save_file", "Save Export File…"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.trigger_export(cx);
                                    })),
                            ),
                    ),
            )
    }
}

/// Opens the native transcript Export dialog in Sona's modal chrome.
pub fn open_export_dialog(
    title: impl Into<String>,
    segments: Vec<TranscriptSegment>,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|_| ExportModalView::new(title, segments));
    open_flush_dialog(
        SonaModalSize::Md.width(),
        true,
        move |_, _| view.clone().into_any_element(),
        window,
        cx,
    );
}
