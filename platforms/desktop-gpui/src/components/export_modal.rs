use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Selectable as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, FontWeight, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, px,
};
use sona_core::export::{ExportFormat, ExportMode, ExportTranscriptFileRequest};
use sona_core::transcription::transcript::TranscriptSegment;

use crate::i18n::tr;
use crate::runtime::RuntimeGlobal;
use crate::theme::SonaTheme;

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
            (ExportFormat::Srt, "export-fmt-srt", "SRT Subtitles"),
            (ExportFormat::Vtt, "export-fmt-vtt", "WebVTT"),
            (ExportFormat::Txt, "export-fmt-txt", "Plain Text"),
            (ExportFormat::Md, "export-fmt-md", "Markdown"),
            (ExportFormat::Json, "export-fmt-json", "JSON"),
        ];
        let modes = [
            (ExportMode::Original, "export-mode-orig", "Original"),
            (ExportMode::Translation, "export-mode-trans", "Translation"),
            (ExportMode::Bilingual, "export-mode-bi", "Bilingual"),
        ];

        v_flex()
            .w_full()
            .gap_4()
            .py_2()
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_secondary)
                            .child(tr("export.format", "Format")),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .children(formats.into_iter().map(|(fmt, id, label)| {
                                Button::new(id)
                                    .outline()
                                    .small()
                                    .selected(self.format == fmt)
                                    .label(label)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.format = fmt;
                                        cx.notify();
                                    }))
                            })),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_secondary)
                            .child(tr("export.content", "Content")),
                    )
                    .child(h_flex().gap_2().children(modes.into_iter().map(
                        |(mode, id, label)| {
                            Button::new(id)
                                .outline()
                                .small()
                                .selected(self.mode == mode)
                                .label(label)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.mode = mode;
                                    cx.notify();
                                }))
                        },
                    ))),
            )
            .children(self.status_message.clone().map(|msg| {
                div()
                    .px_3()
                    .py_2()
                    .rounded(tokens.radius_xs)
                    .bg(tokens.bg_secondary)
                    .text_xs()
                    .text_color(if self.status_is_error {
                        tokens.danger
                    } else {
                        tokens.success
                    })
                    .child(msg)
            }))
            .child(
                h_flex()
                    .justify_between()
                    .pt_2()
                    .border_t_1()
                    .border_color(tokens.border_subtle)
                    .child(
                        div()
                            .text_xs()
                            .text_color(tokens.text_tertiary)
                            .child(format!("{} segments", self.segments.len())),
                    )
                    .child(
                        Button::new("export-choose-file")
                            .primary()
                            .small()
                            .icon(IconName::Download)
                            .label(tr("export.save_file", "Save Export File…"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.trigger_export(cx);
                            })),
                    ),
            )
    }
}

/// Opens the native transcript Export dialog.
pub fn open_export_dialog(
    title: impl Into<String>,
    segments: Vec<TranscriptSegment>,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|_| ExportModalView::new(title, segments));
    window.open_dialog(cx, move |dialog, _window, _cx| {
        dialog
            .title(tr("export.title", "Export Transcript"))
            .w(px(520.0))
            .child(view.clone())
    });
}
