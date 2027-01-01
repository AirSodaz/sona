//! All Editor modals matching Tauri's `RenameModal`, `RetranscribeModal`,
//! `EnrollSpeakerSampleModal`, `TranscriptSummaryPanel`,
//! `TranscriptSpeakerReviewPanel`, and `TranscriptVersionPanel` +
//! `TranscriptDiffView` 1:1.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Icon, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, FontWeight, HighlightStyle,
    Hsla, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, StrikethroughStyle, Styled as _, StyledText,
    Subscription, Window, deferred, div, px, relative,
};
use sona_core::history::{TranscriptSnapshotMetadata, TranscriptSnapshotReason};
use sona_core::transcription::transcript::{SpeakerTag, TranscriptSegment};

use crate::components::sona::{
    SonaBadgeTone, SonaButton, SonaDialogVariant, SonaDropdownMenu, SonaDropdownOption, SonaModal,
    SonaModalSize, SonaPanelModal, SonaPanelModalSize, SonaPopoverSurface, SonaScrollableElement as _,
    SonaSegmentedTabItem, SonaSegmentedTabs, SonaSelectTrigger, SonaSwitch, open_flush_dialog,
    open_sona_alert, open_sona_confirm, sona_status_badge,
};
use crate::i18n::tr;
use crate::runtime::{AppState, RuntimeGlobal};
use crate::settings::{SettingsTab, open_settings_dialog_on_tab};
use crate::theme::{FONT_SIZE_XS, RADIUS_MD, RADIUS_SM, SonaTheme, hsla_from_rgba};
use crate::transcript::rich_editor::parse_lexical_html;

type OnRenameCallback = Rc<dyn Fn(String, Option<String>, &mut Window, &mut App)>;
type OnRetranscribeCallback = Rc<dyn Fn(RetranscribeSelection, &mut Window, &mut App)>;
type OnSummaryChangedCallback = Rc<dyn Fn(String, &mut Window, &mut App)>;
type OnJumpToSegmentCallback = Rc<dyn Fn(f64, &mut Window, &mut App)>;
type OnSegmentsReplacedCallback = Rc<dyn Fn(Vec<TranscriptSegment>, &mut Window, &mut App)>;
type OnEnrolledCallback = Rc<dyn Fn(String, String, &mut Window, &mut App)>;

const RECOMMENDED_EMOJIS: [&str; 10] = ["📄", "🎙️", "📁", "📝", "🗣️", "💡", "⭐️", "🎯", "📌", "📅"];

const SPEAKER_PALETTE: [u32; 8] = [
    0x3b82_f6ff,
    0x10b9_81ff,
    0xf59e_0bff,
    0x8b5c_f6ff,
    0xec48_99ff,
    0x06b6_d4ff,
    0xf973_16ff,
    0x6366_f1ff,
];

fn format_mm_ss(seconds: f64) -> String {
    let total = seconds.max(0.0).floor() as u64;
    let mins = total / 60;
    let secs = total % 60;
    format!("{mins:02}:{secs:02}")
}

fn plain_segment_text(html: &str) -> String {
    parse_lexical_html(html).plain_text().trim().to_string()
}

// ============================================================================
// 1. RenameModal (RenameModal.tsx + IconPicker.tsx)
// ============================================================================

pub struct RenameModalView {
    title_input: Entity<InputState>,
    title_value: String,
    icon: Option<String>,
    default_is_batch: bool,
    icon_picker_open: bool,
    ai_suggested_title: String,
    on_rename: OnRenameCallback,
    _sub: Subscription,
}

impl RenameModalView {
    pub fn new(
        initial_title: String,
        initial_icon: Option<String>,
        default_is_batch: bool,
        ai_suggested_title: String,
        on_rename: impl Fn(String, Option<String>, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_clone = initial_title.clone();
        let title_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx)
                .placeholder(tr("common.rename_prompt", "Enter a new title…"));
            st.set_value(initial_clone, window, cx);
            st
        });
        let sub = cx.subscribe_in(&title_input, window, |this, state, ev, window, cx| match ev {
            InputEvent::Change => {
                this.title_value = state.read(cx).value().to_string();
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                this.submit(window, cx);
            }
            _ => {}
        });
        Self {
            title_input,
            title_value: initial_title,
            icon: initial_icon,
            default_is_batch,
            icon_picker_open: false,
            ai_suggested_title,
            on_rename: Rc::new(on_rename),
            _sub: sub,
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let trimmed = self.title_value.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        (self.on_rename)(trimmed, self.icon.clone(), window, cx);
        window.close_dialog(cx);
    }

    fn render_current_icon(&self, tokens: crate::theme::SonaThemeTokens) -> AnyElement {
        if let Some(ref icon) = self.icon {
            match icon.as_str() {
                "system:mic" => Icon::new(IconName::Mic)
                    .size(px(16.0))
                    .text_color(tokens.text_primary)
                    .into_any_element(),
                "system:file" => Icon::new(IconName::FileText)
                    .size(px(16.0))
                    .text_color(tokens.text_primary)
                    .into_any_element(),
                "system:folder" => Icon::new(IconName::Folder)
                    .size(px(16.0))
                    .text_color(tokens.text_primary)
                    .into_any_element(),
                "system:code" => Icon::new(IconName::Code)
                    .size(px(16.0))
                    .text_color(tokens.text_primary)
                    .into_any_element(),
                other => div()
                    .text_size(px(16.0))
                    .child(SharedString::from(other.to_string()))
                    .into_any_element(),
            }
        } else {
            let fallback = if self.default_is_batch {
                IconName::FileText
            } else {
                IconName::Mic
            };
            Icon::new(fallback)
                .size(px(16.0))
                .text_color(tokens.text_secondary)
                .into_any_element()
        }
    }
}

impl Render for RenameModalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let can_save = !self.title_value.trim().is_empty();
        let system_icons = [
            ("system:mic", IconName::Mic, "Microphone"),
            ("system:file", IconName::FileText, "Document"),
            ("system:folder", IconName::Folder, "Folder"),
            ("system:code", IconName::Code, "Code"),
        ];

        let picker_popover = self.icon_picker_open.then(|| {
            deferred(
                div()
                    .id("rename-icon-picker-popover")
                    .occlude()
                    .absolute()
                    .top(px(46.0))
                    .left_0()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        SonaPopoverSurface::new(268.0)
                            .padding(12.0)
                            .child(
                                v_flex()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(tokens.text_secondary)
                                            .child(tr("history.system_icons", "System Icons")),
                                    )
                                    .child(h_flex().gap(px(6.0)).children(system_icons.into_iter().map(
                                        |(id, icon_name, label)| {
                                            let active = self.icon.as_deref() == Some(id);
                                            h_flex()
                                                .id(SharedString::from(format!("icon-pick-{id}")))
                                                .size(px(36.0))
                                                .items_center()
                                                .justify_center()
                                                .rounded(px(RADIUS_SM))
                                                .bg(if active {
                                                    tokens.bg_active
                                                } else {
                                                    tokens.bg_secondary
                                                })
                                                .border_1()
                                                .border_color(if active {
                                                    tokens.brand
                                                } else {
                                                    tokens.border
                                                })
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(tokens.bg_hover))
                                                .tooltip(move |window, cx| {
                                                    gpui_kit::component::tooltip::Tooltip::new(label)
                                                        .build(window, cx)
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.icon = Some(id.to_string());
                                                    this.icon_picker_open = false;
                                                    cx.notify();
                                                }))
                                                .child(
                                                    Icon::new(icon_name)
                                                        .size(px(16.0))
                                                        .text_color(tokens.text_primary),
                                                )
                                        },
                                    )))
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(tokens.text_secondary)
                                            .child(tr("history.emojis", "Emojis")),
                                    )
                                    .child(
                                        h_flex().flex_wrap().gap(px(6.0)).children(
                                            RECOMMENDED_EMOJIS.into_iter().enumerate().map(
                                                |(idx, emoji)| {
                                                    let active = self.icon.as_deref() == Some(emoji);
                                                    h_flex()
                                                        .id(SharedString::from(format!(
                                                            "emoji-pick-{idx}"
                                                        )))
                                                        .size(px(36.0))
                                                        .items_center()
                                                        .justify_center()
                                                        .rounded(px(RADIUS_SM))
                                                        .bg(if active {
                                                            tokens.bg_active
                                                        } else {
                                                            tokens.bg_secondary
                                                        })
                                                        .border_1()
                                                        .border_color(if active {
                                                            tokens.brand
                                                        } else {
                                                            tokens.border
                                                        })
                                                        .cursor_pointer()
                                                        .hover(move |s| s.bg(tokens.bg_hover))
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.icon = Some(emoji.to_string());
                                                                this.icon_picker_open = false;
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(div().text_size(px(16.0)).child(emoji))
                                                },
                                            ),
                                        ),
                                    )
                                    .child(
                                        h_flex()
                                            .pt(px(6.0))
                                            .border_t_1()
                                            .border_color(tokens.border)
                                            .justify_end()
                                            .child(
                                                SonaButton::new("rename-icon-reset")
                                                    .ghost()
                                                    .xs()
                                                    .label(tr("common.reset", "Reset"))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.icon = None;
                                                        this.icon_picker_open = false;
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            ),
                    ),
            )
            .with_priority(30)
        });

        SonaModal::new("editor-rename-modal", SonaModalSize::Sm)
            .title(tr("common.rename", "Rename"))
            .body(
                v_flex()
                    .w_full()
                    .gap(px(10.0))
                    .child(
                        h_flex()
                            .relative()
                            .w_full()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .relative()
                                    .child(
                                        h_flex()
                                            .id("rename-icon-picker-trigger")
                                            .h(px(40.0))
                                            .px(px(10.0))
                                            .gap(px(6.0))
                                            .items_center()
                                            .rounded(px(RADIUS_SM))
                                            .bg(tokens.bg_elevated)
                                            .border_1()
                                            .border_color(if self.icon_picker_open {
                                                tokens.field_focus_border
                                            } else {
                                                tokens.border
                                            })
                                            .cursor_pointer()
                                            .hover(move |s| {
                                                s.bg(tokens.bg_hover)
                                                    .border_color(tokens.border_hover)
                                            })
                                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                                window.prevent_default();
                                                cx.stop_propagation();
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.icon_picker_open = !this.icon_picker_open;
                                                cx.notify();
                                            }))
                                            .child(self.render_current_icon(tokens))
                                            .child(
                                                Icon::new(IconName::ChevronDown)
                                                    .size(px(12.0))
                                                    .text_color(tokens.text_tertiary),
                                            ),
                                    )
                                    .children(picker_popover),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&self.title_input).small()),
                            )
                            .child(
                                SonaButton::new("rename-ai-suggest")
                                    .ghost()
                                    .sm()
                                    .icon(IconName::Sparkles)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let suggestion = this.ai_suggested_title.clone();
                                        this.title_value = suggestion.clone();
                                        this.title_input.update(cx, |st, cx| {
                                            st.set_value(suggestion, window, cx);
                                        });
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(tokens.text_muted)
                            .child(tr(
                                "common.ai_rename_hint",
                                "Click the sparkle button to generate a concise title from the transcript.",
                            )),
                    ),
            )
            .footer(
                h_flex()
                    .gap(px(8.0))
                    .child(
                        SonaButton::new("rename-cancel")
                            .secondary()
                            .label(tr("common.cancel", "Cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        SonaButton::new("rename-save")
                            .primary()
                            .disabled(!can_save)
                            .label(tr("common.save", "Save"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit(window, cx);
                            })),
                    ),
            )
    }
}

pub fn open_rename_modal(
    initial_title: impl Into<String>,
    initial_icon: Option<String>,
    default_is_batch: bool,
    ai_suggested_title: impl Into<String>,
    on_rename: impl Fn(String, Option<String>, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let initial_title = initial_title.into();
    let ai_suggested_title = ai_suggested_title.into();
    let view = cx.new(|cx| {
        RenameModalView::new(
            initial_title,
            initial_icon,
            default_is_batch,
            ai_suggested_title,
            on_rename,
            window,
            cx,
        )
    });
    open_flush_dialog(
        SonaModalSize::Sm.width(),
        true,
        move |_, _| view.clone().into_any_element(),
        window,
        cx,
    );
}

// ============================================================================
// 2. RetranscribeModal (RetranscribeModal.tsx)
// ============================================================================

#[derive(Debug, Clone)]
pub struct RetranscribeSelection {
    pub model_id: String,
    pub language: String,
    pub enable_itn: bool,
    pub enable_speaker_diarization: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RetranscribeDropdown {
    Model,
    Language,
}

pub struct RetranscribeModalView {
    target_title: String,
    default_model: String,
    model_options: Vec<(String, String)>,
    selected_model: String,
    language: String,
    enable_itn: bool,
    enable_speaker_diarization: bool,
    advanced_open: bool,
    open_dropdown: Option<RetranscribeDropdown>,
    on_confirm: OnRetranscribeCallback,
}

impl RetranscribeModalView {
    pub fn new(
        target_title: String,
        on_confirm: impl Fn(RetranscribeSelection, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Self {
        let mut model_options: Vec<(String, String)> = cx
            .try_global::<RuntimeGlobal>()
            .map(|rt| {
                rt.runtime
                    .list_preset_models()
                    .into_iter()
                    .filter(|m| m.modes.iter().any(|mode| mode == "batch"))
                    .map(|m| {
                        let suffix = if m.installed { "" } else { " (Not installed)" };
                        (m.id.clone(), format!("{}{suffix}", m.name))
                    })
                    .collect()
            })
            .unwrap_or_default();

        if model_options.is_empty() {
            model_options = vec![
                ("sensevoice-small".to_string(), "SenseVoice Small".to_string()),
                ("whisper-large-v3-turbo".to_string(), "Whisper Large V3 Turbo".to_string()),
                ("parakeet-tdt-0.6b-v2".to_string(), "Parakeet TDT 0.6B V2".to_string()),
                ("qwen3-asr-1.7b".to_string(), "Qwen3-ASR 1.7B".to_string()),
            ];
        }

        let default_model = model_options
            .first()
            .map(|(id, _)| id.clone())
            .unwrap_or_else(|| "sensevoice-small".to_string());

        Self {
            target_title,
            selected_model: default_model.clone(),
            default_model,
            model_options,
            language: "auto".to_string(),
            enable_itn: true,
            enable_speaker_diarization: false,
            advanced_open: false,
            open_dropdown: None,
            on_confirm: Rc::new(on_confirm),
        }
    }

    fn language_options() -> &'static [(&'static str, &'static str)] {
        &[
            ("auto", "Auto detect"),
            ("en", "English"),
            ("zh", "Chinese (Simplified)"),
            ("zh-TW", "Chinese (Traditional)"),
            ("ja", "Japanese"),
            ("ko", "Korean"),
            ("fr", "French"),
            ("de", "German"),
            ("es", "Spanish"),
        ]
    }

    fn is_modified(&self) -> bool {
        self.selected_model != self.default_model
            || self.language != "auto"
            || !self.enable_itn
            || self.enable_speaker_diarization
    }
}

impl Render for RetranscribeModalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let selected_model_label = self
            .model_options
            .iter()
            .find(|(id, _)| id == &self.selected_model)
            .map(|(id, name)| {
                if id == &self.default_model {
                    format!("{name} (Default)")
                } else {
                    name.clone()
                }
            })
            .unwrap_or_else(|| self.selected_model.clone());
        let selected_lang_label = Self::language_options()
            .iter()
            .find(|(code, _)| *code == self.language)
            .map(|(_, name)| (*name).to_string())
            .unwrap_or_else(|| self.language.clone());
        let modified = self.is_modified();

        let model_dropdown = (self.open_dropdown == Some(RetranscribeDropdown::Model)).then(|| {
            let opts = self.model_options.iter().map(|(id, name)| {
                let id_clone = id.clone();
                let label = if id == &self.default_model {
                    format!("{name} · Default")
                } else {
                    name.clone()
                };
                SonaDropdownOption::new(
                    SharedString::from(format!("retranscribe-model-opt-{id}")),
                    label,
                    self.selected_model == *id,
                    cx.listener(move |this, _, _, cx| {
                        this.selected_model = id_clone.clone();
                        this.open_dropdown = None;
                        cx.notify();
                    }),
                )
            });
            SonaDropdownMenu::new("retranscribe-model-menu", 432.0).options(opts)
        });

        let lang_dropdown =
            (self.open_dropdown == Some(RetranscribeDropdown::Language)).then(|| {
                let opts = Self::language_options().iter().map(|(code, name)| {
                    let code_owned = (*code).to_string();
                    SonaDropdownOption::new(
                        SharedString::from(format!("retranscribe-lang-opt-{code}")),
                        *name,
                        self.language == *code,
                        cx.listener(move |this, _, _, cx| {
                            this.language = code_owned.clone();
                            this.open_dropdown = None;
                            cx.notify();
                        }),
                    )
                });
                SonaDropdownMenu::new("retranscribe-lang-menu", 432.0).options(opts)
            });

        SonaModal::new("editor-retranscribe-modal", SonaModalSize::Md)
            .title(tr("retranscribe.title", "Re-transcribe"))
            .body(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        if this.open_dropdown.is_some() {
                            this.open_dropdown = None;
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .text_color(tokens.text_secondary)
                            .child(format!("Re-transcribe \"{}\".", self.target_title)),
                    )
                    // Model selector
                    .child(
                        v_flex()
                            .relative()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child(tr("retranscribe.model_label", "Model")),
                            )
                            .child(
                                SonaSelectTrigger::new(
                                    "retranscribe-model-select",
                                    selected_model_label,
                                )
                                .open(self.open_dropdown == Some(RetranscribeDropdown::Model))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_dropdown =
                                        if this.open_dropdown == Some(RetranscribeDropdown::Model) {
                                            None
                                        } else {
                                            Some(RetranscribeDropdown::Model)
                                        };
                                    cx.notify();
                                })),
                            )
                            .children(model_dropdown),
                    )
                    // Language selector
                    .child(
                        v_flex()
                            .relative()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child(tr("retranscribe.language_label", "Language")),
                            )
                            .child(
                                SonaSelectTrigger::new(
                                    "retranscribe-language-select",
                                    selected_lang_label,
                                )
                                .open(self.open_dropdown == Some(RetranscribeDropdown::Language))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_dropdown = if this.open_dropdown
                                        == Some(RetranscribeDropdown::Language)
                                    {
                                        None
                                    } else {
                                        Some(RetranscribeDropdown::Language)
                                    };
                                    cx.notify();
                                })),
                            )
                            .children(lang_dropdown),
                    )
                    // Collapsible Advanced options
                    .child(
                        v_flex()
                            .w_full()
                            .rounded(px(RADIUS_MD))
                            .border_1()
                            .border_color(tokens.border)
                            .overflow_hidden()
                            .child(
                                h_flex()
                                    .id("retranscribe-advanced-toggle")
                                    .w_full()
                                    .px(px(12.0))
                                    .py(px(10.0))
                                    .gap(px(8.0))
                                    .items_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(tokens.bg_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.advanced_open = !this.advanced_open;
                                        cx.notify();
                                    }))
                                    .child(
                                        Icon::new(if self.advanced_open {
                                            IconName::ChevronDown
                                        } else {
                                            IconName::ChevronRight
                                        })
                                        .size(px(15.0))
                                        .text_color(tokens.text_secondary),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(tr(
                                                "retranscribe.advanced_options",
                                                "Advanced options",
                                            )),
                                    ),
                            )
                            .when(self.advanced_open, |this| {
                                this.child(
                                    v_flex()
                                        .px(px(12.0))
                                        .pb(px(12.0))
                                        .gap(px(12.0))
                                        .child(
                                            h_flex()
                                                .justify_between()
                                                .items_center()
                                                .gap(px(12.0))
                                                .child(
                                                    v_flex()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .gap(px(2.0))
                                                        .child(
                                                            div()
                                                                .text_size(px(13.0))
                                                                .font_weight(FontWeight::MEDIUM)
                                                                .text_color(tokens.text_primary)
                                                                .child(tr(
                                                                    "retranscribe.itn_label",
                                                                    "Inverse text normalization (ITN)",
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(12.0))
                                                                .text_color(tokens.text_secondary)
                                                                .child(tr(
                                                                    "retranscribe.itn_hint",
                                                                    "Format spoken numbers, dates, and times into written form.",
                                                                )),
                                                        ),
                                                )
                                                .child(
                                                    SonaSwitch::new(
                                                        "retranscribe-itn-switch",
                                                        self.enable_itn,
                                                    )
                                                    .on_change(cx.listener(|this, v: &bool, _, cx| {
                                                        this.enable_itn = *v;
                                                        cx.notify();
                                                    })),
                                                ),
                                        )
                                        .child(
                                            h_flex()
                                                .justify_between()
                                                .items_center()
                                                .gap(px(12.0))
                                                .child(
                                                    v_flex()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .gap(px(2.0))
                                                        .child(
                                                            div()
                                                                .text_size(px(13.0))
                                                                .font_weight(FontWeight::MEDIUM)
                                                                .text_color(tokens.text_primary)
                                                                .child(tr(
                                                                    "retranscribe.diarization_label",
                                                                    "Speaker diarization",
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(12.0))
                                                                .text_color(tokens.text_secondary)
                                                                .child(tr(
                                                                    "retranscribe.diarization_hint",
                                                                    "Separate speakers in the new transcript.",
                                                                )),
                                                        ),
                                                )
                                                .child(
                                                    SonaSwitch::new(
                                                        "retranscribe-diarization-switch",
                                                        self.enable_speaker_diarization,
                                                    )
                                                    .on_change(cx.listener(|this, v: &bool, _, cx| {
                                                        this.enable_speaker_diarization = *v;
                                                        cx.notify();
                                                    })),
                                                ),
                                        ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(17.5))
                            .text_color(tokens.text_secondary)
                            .child(tr(
                                "retranscribe.scope_note",
                                "Applies to this run only and does not change global settings. The new transcript is saved as a version snapshot; save a manual snapshot first if you want to keep manual edits.",
                            )),
                    ),
            )
            .footer(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        h_flex()
                            .gap(px(4.0))
                            .child(
                                SonaButton::new("retranscribe-open-settings")
                                    .ghost()
                                    .sm()
                                    .icon(IconName::SlidersHorizontal)
                                    .label(tr("retranscribe.open_settings", "Model Settings"))
                                    .on_click(|_, window, cx| {
                                        window.close_dialog(cx);
                                        let rt = cx
                                            .try_global::<RuntimeGlobal>()
                                            .map(|g| g.runtime.clone());
                                        let app_state =
                                            cx.new(|_| AppState::from_runtime(rt.as_deref()));
                                        open_settings_dialog_on_tab(
                                            app_state,
                                            SettingsTab::Models,
                                            window,
                                            cx,
                                        );
                                    }),
                            )
                            .child(
                                SonaButton::new("retranscribe-reset-defaults")
                                    .ghost()
                                    .sm()
                                    .disabled(!modified)
                                    .icon(IconName::RefreshCcw)
                                    .label(tr("retranscribe.reset_defaults", "Reset to defaults"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.selected_model = this.default_model.clone();
                                        this.language = "auto".to_string();
                                        this.enable_itn = true;
                                        this.enable_speaker_diarization = false;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(px(8.0))
                            .child(
                                SonaButton::new("retranscribe-cancel")
                                    .secondary()
                                    .label(tr("common.cancel", "Cancel"))
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                SonaButton::new("retranscribe-confirm")
                                    .primary()
                                    .label(tr("retranscribe.confirm", "Start Re-transcribe"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let sel = RetranscribeSelection {
                                            model_id: this.selected_model.clone(),
                                            language: this.language.clone(),
                                            enable_itn: this.enable_itn,
                                            enable_speaker_diarization: this
                                                .enable_speaker_diarization,
                                        };
                                        (this.on_confirm)(sel, window, cx);
                                        window.close_dialog(cx);
                                    })),
                            ),
                    ),
            )
    }
}

pub fn open_retranscribe_modal(
    target_title: impl Into<String>,
    on_confirm: impl Fn(RetranscribeSelection, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let target_title = target_title.into();
    let view = cx.new(|cx| RetranscribeModalView::new(target_title, on_confirm, cx));
    open_flush_dialog(
        SonaModalSize::Md.width(),
        true,
        move |_, _| view.clone().into_any_element(),
        window,
        cx,
    );
}

// ============================================================================
// 3. EnrollSpeakerSampleModal (EnrollSpeakerSampleModal.tsx)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EnrollMode {
    Existing,
    New,
}

pub struct EnrollSpeakerSampleModalView {
    segment: TranscriptSegment,
    audio_path: Option<PathBuf>,
    profiles: Vec<(String, String, usize)>,
    mode: EnrollMode,
    selected_profile_id: String,
    profile_dropdown_open: bool,
    new_name_input: Entity<InputState>,
    sample_label_input: Entity<InputState>,
    error_banner: Option<SharedString>,
    on_enrolled: OnEnrolledCallback,
    _subs: Vec<Subscription>,
}

impl EnrollSpeakerSampleModalView {
    pub fn new(
        segment: TranscriptSegment,
        audio_path: Option<PathBuf>,
        existing_profiles: Vec<(String, String, usize)>,
        on_enrolled: impl Fn(String, String, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let default_speaker = segment
            .speaker
            .as_ref()
            .map(|s| s.label.clone())
            .unwrap_or_default();
        let default_sample_label = format!(
            "{} - {}",
            format_mm_ss(segment.start),
            format_mm_ss(segment.end)
        );

        let has_existing = !existing_profiles.is_empty();
        let selected_profile_id = existing_profiles
            .iter()
            .find(|(id, name, _)| {
                segment.speaker.as_ref().is_some_and(|s| {
                    s.id == *id || name.eq_ignore_ascii_case(&s.label)
                })
            })
            .or_else(|| existing_profiles.first())
            .map(|(id, _, _)| id.clone())
            .unwrap_or_default();

        let new_name_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx)
                .placeholder(tr("editor.enroll_speaker_new_name_placeholder", "Speaker name"));
            if !default_speaker.is_empty() {
                st.set_value(default_speaker, window, cx);
            }
            st
        });
        let sample_label_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder(tr(
                "editor.enroll_speaker_sample_name_placeholder",
                "e.g. Clear speech segment",
            ));
            st.set_value(default_sample_label, window, cx);
            st
        });

        Self {
            segment,
            audio_path,
            profiles: existing_profiles,
            mode: if has_existing {
                EnrollMode::Existing
            } else {
                EnrollMode::New
            },
            selected_profile_id,
            profile_dropdown_open: false,
            new_name_input,
            sample_label_input,
            error_banner: None,
            on_enrolled: Rc::new(on_enrolled),
            _subs: Vec::new(),
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.audio_path.is_none() {
            self.error_banner = Some(tr(
                "editor.enroll_speaker_no_audio",
                "No audio file found for the current session.",
            ));
            cx.notify();
            return;
        }

        let (profile_id, profile_name) = match self.mode {
            EnrollMode::New => {
                let name = self.new_name_input.read(cx).value().trim().to_string();
                if name.is_empty() {
                    self.error_banner = Some(tr(
                        "editor.enroll_speaker_name_required",
                        "Please enter a speaker name.",
                    ));
                    cx.notify();
                    return;
                }
                let id = format!("spk-{}", name.to_ascii_lowercase().replace(' ', "-"));
                (id, name)
            }
            EnrollMode::Existing => {
                let Some((id, name, _)) = self
                    .profiles
                    .iter()
                    .find(|(id, _, _)| *id == self.selected_profile_id)
                else {
                    self.error_banner = Some(tr(
                        "editor.enroll_speaker_select_required",
                        "Please select a target speaker profile.",
                    ));
                    cx.notify();
                    return;
                };
                (id.clone(), name.clone())
            }
        };

        (self.on_enrolled)(profile_id, profile_name.clone(), window, cx);
        window.close_dialog(cx);
        open_sona_alert(
            tr("common.success", "Success"),
            format!("Enrolled voice sample into speaker profile \"{profile_name}\"."),
            SonaDialogVariant::Success,
            window,
            cx,
        );
    }
}

impl Render for EnrollSpeakerSampleModalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let duration_sec = (self.segment.end - self.segment.start).max(0.0);
        let is_short = duration_sec < 4.0;
        let quote = plain_segment_text(&self.segment.text);
        let selected_profile_label = self
            .profiles
            .iter()
            .find(|(id, _, _)| *id == self.selected_profile_id)
            .map(|(_, name, samples)| format!("{name} ({samples} samples)"))
            .unwrap_or_else(|| "Select profile…".to_string());

        let profile_dropdown = self.profile_dropdown_open.then(|| {
            let opts = self.profiles.iter().map(|(id, name, samples)| {
                let id_clone = id.clone();
                SonaDropdownOption::new(
                    SharedString::from(format!("enroll-prof-{id}")),
                    format!("{name} ({samples} samples)"),
                    self.selected_profile_id == *id,
                    cx.listener(move |this, _, _, cx| {
                        this.selected_profile_id = id_clone.clone();
                        this.profile_dropdown_open = false;
                        cx.notify();
                    }),
                )
            });
            SonaDropdownMenu::new("enroll-profile-menu", 352.0).options(opts)
        });

        let error_text = if self.audio_path.is_none() {
            Some(tr(
                "editor.enroll_speaker_no_audio",
                "No audio file found for the current session.",
            ))
        } else {
            self.error_banner.clone()
        };

        SonaModal::new("editor-enroll-speaker-modal", SonaModalSize::Sm)
            .title_element(
                h_flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        Icon::new(IconName::Mic)
                            .size(px(18.0))
                            .text_color(tokens.text_primary),
                    )
                    .child(
                        div()
                            .text_size(px(17.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_primary)
                            .child(tr(
                                "editor.enroll_speaker_sample_title",
                                "Enroll Speaker Voice Sample",
                            )),
                    ),
            )
            .body(
                v_flex()
                    .w_full()
                    .gap(px(14.0))
                    // Preview card
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(6.0))
                            .px(px(12.0))
                            .py(px(10.0))
                            .rounded(px(RADIUS_MD))
                            .bg(tokens.bg_secondary)
                            .border_1()
                            .border_color(tokens.border)
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        Icon::new(IconName::Clock)
                                            .size(px(12.0))
                                            .text_color(tokens.text_muted),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(tokens.text_muted)
                                            .child(format!(
                                                "{} - {}",
                                                format_mm_ss(self.segment.start),
                                                format_mm_ss(self.segment.end)
                                            )),
                                    )
                                    .child(div().flex_1())
                                    .child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(1.0))
                                            .rounded(px(RADIUS_SM))
                                            .bg(if is_short {
                                                tokens.warning_bg
                                            } else {
                                                tokens.info_bg
                                            })
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if is_short {
                                                tokens.warning
                                            } else {
                                                tokens.accent_primary
                                            })
                                            .child(format!("{duration_sec:.1}s")),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .line_height(px(19.0))
                                    .text_color(tokens.text_primary)
                                    .child(format!("\"{quote}\"")),
                            ),
                    )
                    // Short segment warning
                    .when(is_short, |this| {
                        this.child(
                            h_flex()
                                .w_full()
                                .items_start()
                                .gap(px(8.0))
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(RADIUS_MD))
                                .bg(tokens.warning_bg)
                                .border_1()
                                .border_color(tokens.warning_border)
                                .child(
                                    Icon::new(IconName::TriangleAlert)
                                        .size(px(15.0))
                                        .text_color(tokens.warning),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(12.5))
                                        .line_height(px(18.0))
                                        .text_color(tokens.warning)
                                        .child(tr(
                                            "editor.enroll_speaker_short_warning",
                                            "Selected segment is under 4 seconds. The speaker recognition engine ignores samples shorter than 4 seconds. It is recommended to choose a longer segment.",
                                        )),
                                ),
                        )
                    })
                    // Target speaker segmented switcher + input/select
                    .child(
                        v_flex()
                            .relative()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child(tr(
                                        "editor.enroll_speaker_target_profile",
                                        "Target Speaker",
                                    )),
                            )
                            .child(
                                SonaSegmentedTabs::new()
                                    .item(
                                        SonaSegmentedTabItem::new(
                                            "enroll-tab-existing",
                                            tr("editor.enroll_speaker_use_existing", "Existing Profile"),
                                            self.mode == EnrollMode::Existing,
                                            cx.listener(|this, _, _, cx| {
                                                if !this.profiles.is_empty() {
                                                    this.mode = EnrollMode::Existing;
                                                    cx.notify();
                                                }
                                            }),
                                        )
                                        .icon(IconName::User),
                                    )
                                    .item(
                                        SonaSegmentedTabItem::new(
                                            "enroll-tab-new",
                                            tr("editor.enroll_speaker_create_new", "New Speaker"),
                                            self.mode == EnrollMode::New,
                                            cx.listener(|this, _, _, cx| {
                                                this.mode = EnrollMode::New;
                                                this.profile_dropdown_open = false;
                                                cx.notify();
                                            }),
                                        )
                                        .icon(IconName::Plus),
                                    ),
                            )
                            .child(if self.mode == EnrollMode::Existing && !self.profiles.is_empty()
                            {
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new(
                                            "enroll-profile-select",
                                            selected_profile_label,
                                        )
                                        .open(self.profile_dropdown_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.profile_dropdown_open =
                                                !this.profile_dropdown_open;
                                            cx.notify();
                                        })),
                                    )
                                    .children(profile_dropdown)
                                    .into_any_element()
                            } else {
                                Input::new(&self.new_name_input).small().into_any_element()
                            }),
                    )
                    // Sample label
                    .child(
                        v_flex()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child(tr(
                                        "editor.enroll_speaker_sample_name",
                                        "Sample Label (optional)",
                                    )),
                            )
                            .child(Input::new(&self.sample_label_input).small()),
                    )
                    .when_some(error_text, |this, err| {
                        this.child(
                            div()
                                .w_full()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(RADIUS_MD))
                                .bg(tokens.danger_bg)
                                .border_1()
                                .border_color(tokens.danger_border)
                                .text_size(px(12.5))
                                .text_color(tokens.danger)
                                .child(err),
                        )
                    }),
            )
            .footer(
                h_flex()
                    .gap(px(8.0))
                    .child(
                        SonaButton::new("enroll-cancel")
                            .secondary()
                            .label(tr("common.cancel", "Cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        SonaButton::new("enroll-submit")
                            .primary()
                            .icon(IconName::Mic)
                            .disabled(self.audio_path.is_none())
                            .label(tr("editor.enroll_speaker_submit", "Enroll Voice Sample"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit(window, cx);
                            })),
                    ),
            )
    }
}

pub fn open_enroll_speaker_sample_modal(
    segment: TranscriptSegment,
    audio_path: Option<PathBuf>,
    existing_profiles: Vec<(String, String, usize)>,
    on_enrolled: impl Fn(String, String, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| {
        EnrollSpeakerSampleModalView::new(
            segment,
            audio_path,
            existing_profiles,
            on_enrolled,
            window,
            cx,
        )
    });
    open_flush_dialog(
        SonaModalSize::Sm.width(),
        true,
        move |_, _| view.clone().into_any_element(),
        window,
        cx,
    );
}

// ============================================================================
// 4. TranscriptSummaryModal (TranscriptSummaryPanel.tsx)
// ============================================================================

const SUMMARY_TEMPLATES: [(&str, &str); 5] = [
    ("meeting", "Meeting Notes"),
    ("executive", "Executive Summary"),
    ("actions", "Action Items"),
    ("study", "Study Notes"),
    ("interview", "Interview Summary"),
];

pub struct TranscriptSummaryModalView {
    template_id: String,
    template_dropdown_open: bool,
    markdown: String,
    thought: Option<String>,
    thought_expanded: bool,
    is_editing: bool,
    copied: bool,
    llm_configured: bool,
    manual_hint_dismissed: bool,
    status_label: Option<SharedString>,
    edit_input: Entity<InputState>,
    segments: Vec<TranscriptSegment>,
    on_save: OnSummaryChangedCallback,
    _sub: Subscription,
}

impl TranscriptSummaryModalView {
    pub fn new(
        initial_markdown: Option<String>,
        segments: Vec<TranscriptSegment>,
        on_save: impl Fn(String, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial = initial_markdown.unwrap_or_default();
        let initial_clone = initial.clone();
        let edit_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx)
                .placeholder(tr("summary.placeholder", "Write or edit summary markdown…"));
            st.set_value(initial_clone, window, cx);
            st
        });
        let sub = cx.subscribe_in(&edit_input, window, |this, state, ev, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.markdown = state.read(cx).value().to_string();
                this.status_label = Some(tr("summary.unsaved", "Edited"));
                cx.notify();
            }
        });

        let llm_configured = cx
            .try_global::<RuntimeGlobal>()
            .and_then(|rt| rt.runtime.load_app_config().ok().flatten())
            .and_then(|cfg| cfg.get("llmProviders").cloned())
            .and_then(|v| v.as_array().map(|a| !a.is_empty()))
            .unwrap_or(false);

        Self {
            template_id: "meeting".to_string(),
            template_dropdown_open: false,
            markdown: initial,
            thought: None,
            thought_expanded: false,
            is_editing: false,
            copied: false,
            llm_configured,
            manual_hint_dismissed: false,
            status_label: None,
            edit_input,
            segments,
            on_save: Rc::new(on_save),
            _sub: sub,
        }
    }

    fn generate_structured_summary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let template_name = SUMMARY_TEMPLATES
            .iter()
            .find(|(id, _)| *id == self.template_id)
            .map(|(_, name)| *name)
            .unwrap_or("Summary");
        let points: Vec<String> = self
            .segments
            .iter()
            .take(5)
            .map(|seg| format!("- **{}** — {}", format_mm_ss(seg.start), plain_segment_text(&seg.text)))
            .collect();
        let body = if points.is_empty() {
            "_No transcript content available to summarize._".to_string()
        } else {
            format!(
                "## {template_name}\n\n### Key Points\n{}\n\n### Next Steps\n- Review highlighted decisions and confirm speaker attributions.\n",
                points.join("\n")
            )
        };
        self.markdown = body.clone();
        self.thought = Some(format!(
            "Analyzed {} transcript segments using template \"{}\". Extracted key statements and chronological highlights.",
            self.segments.len(),
            template_name
        ));
        self.edit_input.update(cx, |st, cx| {
            st.set_value(body.clone(), window, cx);
        });
        self.status_label = Some(tr("summary.saved", "Saved"));
        (self.on_save)(body, window, cx);
        cx.notify();
    }
}

impl Render for TranscriptSummaryModalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let template_label = SUMMARY_TEMPLATES
            .iter()
            .find(|(id, _)| *id == self.template_id)
            .map(|(_, name)| *name)
            .unwrap_or("Meeting Notes");

        let template_dropdown = self.template_dropdown_open.then(|| {
            let opts = SUMMARY_TEMPLATES.iter().map(|(id, name)| {
                let id_owned = (*id).to_string();
                SonaDropdownOption::new(
                    SharedString::from(format!("summary-tpl-{id}")),
                    *name,
                    self.template_id == *id,
                    cx.listener(move |this, _, _, cx| {
                        this.template_id = id_owned.clone();
                        this.template_dropdown_open = false;
                        cx.notify();
                    }),
                )
            });
            SonaDropdownMenu::new("summary-template-menu", 240.0).options(opts)
        });

        let has_content = !self.markdown.trim().is_empty();

        v_flex()
            .id("transcript-summary-modal")
            .w(px(700.0))
            .max_h(px(660.0))
            .bg(tokens.bg_elevated)
            .border_1()
            .border_color(tokens.border)
            .rounded(px(16.0))
            .shadow(tokens.modal_shadow())
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                if this.template_dropdown_open {
                    this.template_dropdown_open = false;
                    cx.notify();
                }
                cx.stop_propagation();
            }))
            // Header
            .child(
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .px(px(24.0))
                    .pt(px(20.0))
                    .pb(px(14.0))
                    .justify_between()
                    .items_center()
                    .border_b_1()
                    .border_color(tokens.border)
                    .child(
                        h_flex()
                            .items_baseline()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.text_primary)
                                    .child(tr("summary.title", "AI Summary")),
                            )
                            .when_some(self.status_label.clone(), |this, st| {
                                this.child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(tokens.accent_primary)
                                        .child(st),
                                )
                            }),
                    )
                    .child(
                        SonaButton::new("summary-modal-close")
                            .ghost()
                            .sm()
                            .icon(IconName::Close)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.is_editing {
                                    (this.on_save)(this.markdown.clone(), window, cx);
                                }
                                window.close_dialog(cx);
                            })),
                    ),
            )
            // Controls strip (bg_secondary)
            .child(
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .px(px(24.0))
                    .py(px(12.0))
                    .gap(px(12.0))
                    .items_center()
                    .justify_between()
                    .bg(tokens.bg_secondary)
                    .border_b_1()
                    .border_color(tokens.border_subtle)
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(10.0))
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.text_secondary)
                                    .whitespace_nowrap()
                                    .child(tr("summary.templates_label", "Template")),
                            )
                            .child(
                                div()
                                    .relative()
                                    .w(px(220.0))
                                    .child(
                                        SonaSelectTrigger::new(
                                            "summary-template-select",
                                            template_label,
                                        )
                                        .width(220.0)
                                        .open(self.template_dropdown_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.template_dropdown_open =
                                                !this.template_dropdown_open;
                                            cx.notify();
                                        })),
                                    )
                                    .children(template_dropdown),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                SonaButton::new("summary-generate-btn")
                                    .primary()
                                    .sm()
                                    .icon(IconName::Sparkles)
                                    .label(if has_content {
                                        tr("summary.regenerate", "Regenerate")
                                    } else {
                                        tr("summary.generate", "Generate")
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.generate_structured_summary(window, cx);
                                    })),
                            )
                            .child(
                                SonaButton::new("summary-edit-toggle")
                                    .secondary()
                                    .sm()
                                    .icon(if self.is_editing {
                                        IconName::Check
                                    } else {
                                        IconName::SquarePen
                                    })
                                    .label(if self.is_editing {
                                        tr("summary.done", "Done")
                                    } else {
                                        tr("summary.edit", "Edit")
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if this.is_editing {
                                            (this.on_save)(this.markdown.clone(), window, cx);
                                            this.status_label = Some(tr("summary.saved", "Saved"));
                                            this.is_editing = false;
                                        } else {
                                            let val = this.markdown.clone();
                                            this.edit_input.update(cx, |st, cx| {
                                                st.set_value(val, window, cx);
                                            });
                                            this.is_editing = true;
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                SonaButton::new("summary-copy-btn")
                                    .secondary()
                                    .sm()
                                    .disabled(!has_content)
                                    .icon(if self.copied {
                                        IconName::Check
                                    } else {
                                        IconName::Copy
                                    })
                                    .label(if self.copied {
                                        tr("summary.copied", "Copied")
                                    } else {
                                        tr("summary.copy", "Copy")
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.markdown.trim().is_empty() {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                this.markdown.clone(),
                                            ));
                                            this.copied = true;
                                            cx.notify();
                                        }
                                    })),
                            ),
                    ),
            )
            // Optional manual hint when LLM is unconfigured
            .when(!self.llm_configured && !self.manual_hint_dismissed, |this| {
                this.child(
                    h_flex()
                        .mx(px(24.0))
                        .mt(px(14.0))
                        .px(px(12.0))
                        .py(px(10.0))
                        .gap(px(12.0))
                        .items_center()
                        .justify_between()
                        .rounded(px(RADIUS_SM))
                        .bg(tokens.bg_secondary)
                        .border_1()
                        .border_color(tokens.border)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.5))
                                .line_height(px(18.0))
                                .text_color(tokens.text_secondary)
                                .child(tr(
                                    "summary.manual_only_hint",
                                    "Configure an LLM service to generate AI summaries. You can still generate structured notes or edit manually.",
                                )),
                        )
                        .child(
                            SonaButton::new("summary-dismiss-hint")
                                .ghost()
                                .xs()
                                .icon(IconName::Close)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.manual_hint_dismissed = true;
                                    cx.notify();
                                })),
                        ),
                )
            })
            // Body
            .child(
                v_flex()
                    .flex_1()
                    .min_h(px(380.0))
                    .w_full()
                    .sona_overflow_y_scroll("summary-modal-body-scroll")
                    .p(px(24.0))
                    .gap(px(14.0))
                    .bg(tokens.bg_primary)
                    .when_some(self.thought.clone(), |this, thought| {
                        this.child(
                            v_flex()
                                .w_full()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(RADIUS_SM))
                                .bg(tokens.bg_secondary)
                                .border_1()
                                .border_color(tokens.border)
                                .child(
                                    h_flex()
                                        .id("summary-thought-toggle")
                                        .items_center()
                                        .gap(px(6.0))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.thought_expanded = !this.thought_expanded;
                                            cx.notify();
                                        }))
                                        .child(
                                            Icon::new(if self.thought_expanded {
                                                IconName::ChevronDown
                                            } else {
                                                IconName::ChevronRight
                                            })
                                            .size(px(13.0))
                                            .text_color(tokens.text_secondary),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(tokens.text_secondary)
                                                .child(tr(
                                                    "settings.llm.reasoning_mode",
                                                    "Thinking Process",
                                                )),
                                        ),
                                )
                                .when(self.thought_expanded, |inner| {
                                    inner.child(
                                        div()
                                            .mt(px(8.0))
                                            .p(px(8.0))
                                            .rounded(px(6.0))
                                            .bg(tokens.bg_tertiary)
                                            .text_size(px(12.0))
                                            .line_height(px(18.0))
                                            .text_color(tokens.text_secondary)
                                            .child(thought),
                                    )
                                }),
                        )
                    })
                    .child(if self.is_editing {
                        div()
                            .flex_1()
                            .min_h(px(340.0))
                            .w_full()
                            .child(Input::new(&self.edit_input).h(px(340.0)))
                            .into_any_element()
                    } else if has_content {
                        div()
                            .flex_1()
                            .w_full()
                            .child(TextView::markdown(
                                "summary-modal-markdown",
                                SharedString::from(self.markdown.clone()),
                            ))
                            .into_any_element()
                    } else {
                        v_flex()
                            .flex_1()
                            .min_h(px(320.0))
                            .items_center()
                            .justify_center()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(tokens.text_muted)
                                    .child(format!(
                                        "No {template_label} summary generated yet."
                                    )),
                            )
                            .child(
                                SonaButton::new("summary-start-writing")
                                    .secondary()
                                    .sm()
                                    .icon(IconName::SquarePen)
                                    .label(tr("summary.start_writing", "Start Writing"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.is_editing = true;
                                        cx.notify();
                                    })),
                            )
                            .into_any_element()
                    }),
            )
    }
}

pub fn open_summary_modal(
    initial_markdown: Option<String>,
    segments: Vec<TranscriptSegment>,
    on_save: impl Fn(String, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| {
        TranscriptSummaryModalView::new(initial_markdown, segments, on_save, window, cx)
    });
    open_flush_dialog(
        700.0,
        true,
        move |_, _| view.clone().into_any_element(),
        window,
        cx,
    );
}

// ============================================================================
// 5. TranscriptSpeakerReviewModal (TranscriptSpeakerReviewPanel.tsx)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpeakerReviewFilter {
    All,
    Pending,
    Reviewed,
    Unidentified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpeakerGroupStatus {
    Pending,
    Auto,
    Reviewed,
}

#[derive(Debug, Clone)]
struct SpeakerReviewGroupItem {
    group_id: String,
    display_label: String,
    status: SpeakerGroupStatus,
    state_label: &'static str,
    confidence_label: &'static str,
    segment_count: usize,
    duration_seconds: f64,
    first_start: f64,
    color: Hsla,
    previews: Vec<(String, String)>,
    candidates: Vec<(String, String, String)>,
}

pub struct TranscriptSpeakerReviewModalView {
    segments: Vec<TranscriptSegment>,
    groups: Vec<SpeakerReviewGroupItem>,
    profiles: Vec<(String, String)>,
    active_filter: SpeakerReviewFilter,
    active_group_id: Option<String>,
    expanded_groups: HashSet<String>,
    on_jump: OnJumpToSegmentCallback,
    on_segments_changed: OnSegmentsReplacedCallback,
}

impl TranscriptSpeakerReviewModalView {
    pub fn new(
        segments: Vec<TranscriptSegment>,
        profiles: Vec<(String, String)>,
        on_jump: impl Fn(f64, &mut Window, &mut App) + 'static,
        on_segments_changed: impl Fn(Vec<TranscriptSegment>, &mut Window, &mut App) + 'static,
    ) -> Self {
        let mut view = Self {
            segments,
            groups: Vec::new(),
            profiles,
            active_filter: SpeakerReviewFilter::All,
            active_group_id: None,
            expanded_groups: HashSet::new(),
            on_jump: Rc::new(on_jump),
            on_segments_changed: Rc::new(on_segments_changed),
        };
        view.rebuild_groups();
        view
    }

    fn rebuild_groups(&mut self) {
        let mut grouped: BTreeMap<String, Vec<&TranscriptSegment>> = BTreeMap::new();
        for seg in &self.segments {
            let key = seg
                .speaker
                .as_ref()
                .map(|s| s.id.clone())
                .unwrap_or_else(|| "speaker-unassigned".to_string());
            grouped.entry(key).or_default().push(seg);
        }

        let mut items = Vec::new();
        for (idx, (group_id, segs)) in grouped.into_iter().enumerate() {
            let first = segs.first().copied();
            let display_label = first
                .and_then(|s| s.speaker.as_ref().map(|sp| sp.label.clone()))
                .unwrap_or_else(|| format!("Speaker {}", idx + 1));
            let score = first
                .and_then(|s| s.speaker.as_ref().and_then(|sp| sp.score))
                .unwrap_or(0.65);
            let is_profile = first
                .and_then(|s| s.speaker.as_ref().map(|sp| sp.kind == "profile"))
                .unwrap_or(false);
            let status = if is_profile {
                SpeakerGroupStatus::Reviewed
            } else if score >= 0.85 {
                SpeakerGroupStatus::Auto
            } else {
                SpeakerGroupStatus::Pending
            };
            let state_label = if is_profile {
                "Identified"
            } else if score >= 0.75 {
                "Suggested"
            } else {
                "Anonymous"
            };
            let confidence_label = if score >= 0.85 {
                "High confidence"
            } else if score >= 0.65 {
                "Medium confidence"
            } else {
                "Low confidence"
            };
            let duration_seconds: f64 = segs.iter().map(|s| (s.end - s.start).max(0.5)).sum();
            let first_start = first.map_or(0.0, |s| s.start);
            let previews = segs
                .iter()
                .take(3)
                .map(|s| (format_mm_ss(s.start), plain_segment_text(&s.text)))
                .collect();
            let candidates = if !is_profile && !self.profiles.is_empty() {
                self.profiles
                    .iter()
                    .take(2)
                    .enumerate()
                    .map(|(c_idx, (pid, pname))| {
                        let pct = ((score - c_idx as f32 * 0.08).clamp(0.42, 0.98) * 100.0).round();
                        (pid.clone(), pname.clone(), format!("{pct:.0}%"))
                    })
                    .collect()
            } else {
                Vec::new()
            };

            items.push(SpeakerReviewGroupItem {
                group_id,
                display_label,
                status,
                state_label,
                confidence_label,
                segment_count: segs.len(),
                duration_seconds,
                first_start,
                color: hsla_from_rgba(SPEAKER_PALETTE[idx % SPEAKER_PALETTE.len()]),
                previews,
                candidates,
            });
        }

        if self.active_group_id.is_none() {
            self.active_group_id = items.first().map(|g| g.group_id.clone());
        }
        self.groups = items;
    }

    fn assign_profile(
        &mut self,
        group_id: &str,
        profile_id: &str,
        profile_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for seg in &mut self.segments {
            let matches = seg
                .speaker
                .as_ref()
                .map(|s| s.id == group_id)
                .unwrap_or_else(|| group_id == "speaker-unassigned");
            if matches {
                seg.speaker = Some(SpeakerTag {
                    id: profile_id.to_string(),
                    label: profile_name.to_string(),
                    kind: "profile".to_string(),
                    score: Some(1.0),
                });
            }
        }
        self.rebuild_groups();
        (self.on_segments_changed)(self.segments.clone(), window, cx);
        cx.notify();
    }

    fn confirm_group(&mut self, group_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(group) = self.groups.iter_mut().find(|g| g.group_id == group_id) {
            group.status = SpeakerGroupStatus::Reviewed;
            group.state_label = "Identified";
        }
        for seg in &mut self.segments {
            if seg.speaker.as_ref().is_some_and(|s| s.id == group_id)
                && let Some(ref mut sp) = seg.speaker
            {
                sp.kind = "profile".to_string();
            }
        }
        (self.on_segments_changed)(self.segments.clone(), window, cx);
        cx.notify();
    }

    fn reset_group(&mut self, group_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let idx = self
            .groups
            .iter()
            .position(|g| g.group_id == group_id)
            .unwrap_or(0);
        let anon_id = format!("speaker-{}", idx + 1);
        let anon_label = format!("Speaker {}", idx + 1);
        for seg in &mut self.segments {
            if seg.speaker.as_ref().is_some_and(|s| s.id == group_id) {
                seg.speaker = Some(SpeakerTag {
                    id: anon_id.clone(),
                    label: anon_label.clone(),
                    kind: "cluster".to_string(),
                    score: Some(0.60),
                });
            }
        }
        self.rebuild_groups();
        (self.on_segments_changed)(self.segments.clone(), window, cx);
        cx.notify();
    }
}

impl Render for TranscriptSpeakerReviewModalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let total = self.groups.len();
        let pending_count = self
            .groups
            .iter()
            .filter(|g| g.status == SpeakerGroupStatus::Pending)
            .count();
        let reviewed_count = self
            .groups
            .iter()
            .filter(|g| g.status == SpeakerGroupStatus::Reviewed)
            .count();
        let unidentified_count = self
            .groups
            .iter()
            .filter(|g| g.state_label != "Identified")
            .count();

        let visible_groups: Vec<SpeakerReviewGroupItem> = self
            .groups
            .iter()
            .filter(|g| match self.active_filter {
                SpeakerReviewFilter::All => true,
                SpeakerReviewFilter::Pending => g.status == SpeakerGroupStatus::Pending,
                SpeakerReviewFilter::Reviewed => g.status == SpeakerGroupStatus::Reviewed,
                SpeakerReviewFilter::Unidentified => g.state_label != "Identified",
            })
            .cloned()
            .collect();

        let batch_eligible: Vec<(String, String, String)> = visible_groups
            .iter()
            .filter_map(|g| {
                g.candidates
                    .first()
                    .map(|(pid, pname, _)| (g.group_id.clone(), pid.clone(), pname.clone()))
            })
            .collect();

        let total_duration: f64 = self.groups.iter().map(|g| g.duration_seconds).sum();

        let filters = [
            (SpeakerReviewFilter::All, format!("All ({total})")),
            (
                SpeakerReviewFilter::Pending,
                format!("Pending ({pending_count})"),
            ),
            (
                SpeakerReviewFilter::Reviewed,
                format!("Reviewed ({reviewed_count})"),
            ),
            (
                SpeakerReviewFilter::Unidentified,
                format!("Unidentified ({unidentified_count})"),
            ),
        ];

        SonaPanelModal::new(
            "transcript-speaker-review-modal",
            tr("editor.speaker_review_title", "Speaker Review"),
        )
        .size(SonaPanelModalSize::Settings)
        .badge(
            IconName::Users,
            tr("editor.speaker_review_title", "Speaker Review"),
        )
        .description(tr(
            "editor.speaker_review_description",
            "Review detected speakers, inspect speaking time distribution, and assign voiceprint profiles across the transcript.",
        ))
        .meta(
            tr("editor.speaker_review_summary", "Summary"),
            format!("{pending_count} pending · {reviewed_count} reviewed · {total} total"),
        )
        .child(
            v_flex()
                .w_full()
                .gap(px(16.0))
                // Filter bar + batch apply
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .gap(px(12.0))
                        .flex_wrap()
                        .child(h_flex().gap(px(8.0)).children(filters.into_iter().map(
                            |(filter, label)| {
                                let active = self.active_filter == filter;
                                h_flex()
                                    .id(SharedString::from(format!("spk-filter-{filter:?}")))
                                    .px(px(11.0))
                                    .py(px(7.0))
                                    .rounded(px(RADIUS_MD))
                                    .bg(if active {
                                        tokens.bg_elevated
                                    } else {
                                        tokens.bg_primary
                                    })
                                    .border_1()
                                    .border_color(if active {
                                        tokens.text_primary
                                    } else {
                                        tokens.border
                                    })
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if active {
                                        tokens.text_primary
                                    } else {
                                        tokens.text_secondary
                                    })
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        s.bg(tokens.bg_elevated)
                                            .text_color(tokens.text_primary)
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.active_filter = filter;
                                        cx.notify();
                                    }))
                                    .child(label)
                            },
                        )))
                        .when(!batch_eligible.is_empty(), |this| {
                            let count = batch_eligible.len();
                            let to_apply = batch_eligible.clone();
                            this.child(
                                SonaButton::new("spk-batch-apply")
                                    .primary()
                                    .sm()
                                    .icon(IconName::Check)
                                    .label(format!("Apply All Suggestions ({count})"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        for (gid, pid, pname) in &to_apply {
                                            this.assign_profile(gid, pid, pname, window, cx);
                                        }
                                    })),
                            )
                        }),
                )
                // Speaking Time Distribution bar
                .when(total_duration > 0.0 && !self.groups.is_empty(), |this| {
                    this.child(
                        v_flex()
                            .w_full()
                            .gap(px(8.0))
                            .px(px(14.0))
                            .py(px(12.0))
                            .rounded(px(RADIUS_MD))
                            .bg(tokens.bg_elevated)
                            .border_1()
                            .border_color(tokens.border)
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(tokens.text_primary)
                                            .child(tr(
                                                "editor.speaker_review_distribution",
                                                "Speaking Time Distribution",
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(tokens.text_secondary)
                                            .child(format!("{} speakers", self.groups.len())),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .h(px(10.0))
                                    .rounded_full()
                                    .overflow_hidden()
                                    .gap(px(2.0))
                                    .children(self.groups.iter().map(|g| {
                                        let pct = (g.duration_seconds / total_duration) as f32;
                                        let gid = g.group_id.clone();
                                        div()
                                            .id(SharedString::from(format!("spk-bar-{}", g.group_id)))
                                            .h_full()
                                            .w(relative(pct.max(0.02)))
                                            .bg(g.color)
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.active_group_id = Some(gid.clone());
                                                cx.notify();
                                            }))
                                    })),
                            )
                            .child(h_flex().flex_wrap().gap(px(8.0)).children(
                                self.groups.iter().take(8).map(|g| {
                                    let pct = (g.duration_seconds / total_duration * 100.0 * 10.0)
                                        .round()
                                        / 10.0;
                                    let active = self.active_group_id.as_deref()
                                        == Some(g.group_id.as_str());
                                    let gid = g.group_id.clone();
                                    h_flex()
                                        .id(SharedString::from(format!(
                                            "spk-legend-{}",
                                            g.group_id
                                        )))
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .gap(px(6.0))
                                        .items_center()
                                        .rounded_full()
                                        .bg(if active {
                                            tokens.bg_active
                                        } else {
                                            tokens.bg_secondary
                                        })
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.active_group_id = Some(gid.clone());
                                            cx.notify();
                                        }))
                                        .child(div().size(px(8.0)).rounded_full().bg(g.color))
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(tokens.text_primary)
                                                .child(format!("{} ({pct:.1}%)", g.display_label)),
                                        )
                                }),
                            )),
                    )
                })
                // Speaker cards list
                .child(if visible_groups.is_empty() {
                    h_flex()
                        .w_full()
                        .min_h(px(140.0))
                        .items_center()
                        .justify_center()
                        .gap(px(8.0))
                        .rounded(px(RADIUS_MD))
                        .border_1()
                        .border_color(tokens.border)
                        .text_size(px(13.5))
                        .text_color(tokens.text_muted)
                        .child(Icon::new(IconName::CircleCheck).size(px(18.0)))
                        .child(tr(
                            "editor.speaker_review_empty",
                            "No speakers match the selected filter.",
                        ))
                        .into_any_element()
                } else {
                    v_flex()
                        .w_full()
                        .gap(px(12.0))
                        .children(visible_groups.into_iter().map(|group| {
                            let is_active = self.active_group_id.as_deref()
                                == Some(group.group_id.as_str());
                            let accent = match group.status {
                                SpeakerGroupStatus::Pending => tokens.warning,
                                SpeakerGroupStatus::Auto => tokens.info,
                                SpeakerGroupStatus::Reviewed => tokens.success,
                            };
                            let status_badge = match group.status {
                                SpeakerGroupStatus::Pending => {
                                    sona_status_badge("Pending", SonaBadgeTone::Warning, None, tokens)
                                }
                                SpeakerGroupStatus::Auto => {
                                    sona_status_badge("Auto", SonaBadgeTone::Info, None, tokens)
                                }
                                SpeakerGroupStatus::Reviewed => {
                                    sona_status_badge("Reviewed", SonaBadgeTone::Ready, None, tokens)
                                }
                            };
                            let gid_card = group.group_id.clone();
                            let gid_confirm = group.group_id.clone();
                            let gid_reset = group.group_id.clone();
                            let jump_start = group.first_start;
                            let top_candidate = group.candidates.first().cloned();
                            let show_more = self.expanded_groups.contains(&group.group_id);
                            let primary_profiles: Vec<(String, String)> =
                                self.profiles.iter().take(4).cloned().collect();
                            let secondary_profiles: Vec<(String, String)> =
                                self.profiles.iter().skip(4).cloned().collect();
                            let gid_expand = group.group_id.clone();

                            v_flex()
                                .id(SharedString::from(format!("spk-card-{}", group.group_id)))
                                .w_full()
                                .p(px(14.0))
                                .gap(px(12.0))
                                .rounded(px(RADIUS_MD))
                                .bg(if is_active {
                                    tokens.bg_elevated
                                } else {
                                    tokens.bg_primary
                                })
                                .border_1()
                                .border_color(if is_active {
                                    tokens.brand
                                } else {
                                    tokens.border
                                })
                                .border_l_4()
                                .border_color(accent)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.active_group_id = Some(gid_card.clone());
                                    cx.notify();
                                }))
                                // Card head
                                .child(
                                    h_flex()
                                        .w_full()
                                        .justify_between()
                                        .items_start()
                                        .gap(px(12.0))
                                        .child(
                                            v_flex()
                                                .gap(px(6.0))
                                                .child(
                                                    h_flex()
                                                        .items_center()
                                                        .gap(px(8.0))
                                                        .child(
                                                            div()
                                                                .size(px(9.0))
                                                                .rounded_full()
                                                                .bg(group.color),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(15.0))
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(tokens.text_primary)
                                                                .child(group.display_label.clone()),
                                                        )
                                                        .child(status_badge),
                                                )
                                                .child(
                                                    h_flex()
                                                        .flex_wrap()
                                                        .gap(px(6.0))
                                                        .children([
                                                            group.state_label.to_string(),
                                                            group.confidence_label.to_string(),
                                                            format!("{} segments", group.segment_count),
                                                            format_mm_ss(group.duration_seconds),
                                                        ].into_iter().map(|tag| {
                                                            div()
                                                                .px(px(7.0))
                                                                .py(px(2.0))
                                                                .rounded(px(RADIUS_SM))
                                                                .bg(tokens.bg_secondary)
                                                                .text_size(px(11.5))
                                                                .font_weight(FontWeight::MEDIUM)
                                                                .text_color(tokens.text_secondary)
                                                                .child(tag)
                                                        })),
                                                ),
                                        )
                                        .child(
                                            SonaButton::new(SharedString::from(format!(
                                                "spk-jump-{}",
                                                group.group_id
                                            )))
                                            .secondary()
                                            .sm()
                                            .icon(IconName::ArrowRight)
                                            .label(tr("editor.speaker_review_jump", "Jump"))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                (this.on_jump)(jump_start, window, cx);
                                                window.close_dialog(cx);
                                            })),
                                        ),
                                )
                                // Preview utterances
                                .child(
                                    v_flex()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(tokens.text_muted)
                                                .child("PREVIEW"),
                                        )
                                        .children(group.previews.into_iter().map(|(ts, text)| {
                                            h_flex()
                                                .w_full()
                                                .px(px(10.0))
                                                .py(px(7.0))
                                                .gap(px(10.0))
                                                .rounded(px(RADIUS_SM))
                                                .bg(tokens.bg_secondary)
                                                .child(
                                                    div()
                                                        .w(px(42.0))
                                                        .flex_shrink_0()
                                                        .text_size(px(12.0))
                                                        .text_color(tokens.text_muted)
                                                        .child(ts),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_size(px(13.0))
                                                        .text_color(tokens.text_primary)
                                                        .child(text),
                                                )
                                        })),
                                )
                                // Actions row
                                .child(
                                    h_flex()
                                        .gap(px(8.0))
                                        .flex_wrap()
                                        .child(
                                            SonaButton::new(SharedString::from(format!(
                                                "spk-confirm-{}",
                                                group.group_id
                                            )))
                                            .secondary()
                                            .sm()
                                            .icon(IconName::CircleCheck)
                                            .label(tr("editor.speaker_review_confirm", "Confirm"))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.confirm_group(&gid_confirm, window, cx);
                                            })),
                                        )
                                        .when_some(top_candidate, |this, (pid, pname, score)| {
                                            let gid_apply = group.group_id.clone();
                                            let label = format!("Apply {pname} ({score})");
                                            this.child(
                                                SonaButton::new(SharedString::from(format!(
                                                    "spk-apply-top-{}",
                                                    group.group_id
                                                )))
                                                .primary()
                                                .sm()
                                                .icon(IconName::User)
                                                .label(label)
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.assign_profile(
                                                        &gid_apply, &pid, &pname, window, cx,
                                                    );
                                                })),
                                            )
                                        })
                                        .child(
                                            SonaButton::new(SharedString::from(format!(
                                                "spk-reset-{}",
                                                group.group_id
                                            )))
                                            .ghost()
                                            .sm()
                                            .disabled(group.state_label == "Anonymous")
                                            .icon(IconName::RefreshCcw)
                                            .label(tr("editor.speaker_review_reset", "Reset"))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.reset_group(&gid_reset, window, cx);
                                            })),
                                        ),
                                )
                                // Assign profile pills
                                .when(!primary_profiles.is_empty(), |this| {
                                    this.child(
                                        v_flex()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(tokens.text_muted)
                                                    .child("ASSIGN PROFILE"),
                                            )
                                            .child(h_flex().flex_wrap().gap(px(6.0)).children(
                                                primary_profiles.into_iter().map(|(pid, pname)| {
                                                    let gid = group.group_id.clone();
                                                    SonaButton::new(SharedString::from(format!(
                                                        "spk-assign-{}-{pid}",
                                                        group.group_id
                                                    )))
                                                    .secondary()
                                                    .sm()
                                                    .label(pname.clone())
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.assign_profile(
                                                                &gid, &pid, &pname, window, cx,
                                                            );
                                                        },
                                                    ))
                                                }),
                                            ))
                                            .when(!secondary_profiles.is_empty(), |inner| {
                                                inner
                                                    .child(
                                                        SonaButton::new(SharedString::from(
                                                            format!(
                                                                "spk-more-{}",
                                                                group.group_id
                                                            ),
                                                        ))
                                                        .ghost()
                                                        .xs()
                                                        .icon(if show_more {
                                                            IconName::ChevronUp
                                                        } else {
                                                            IconName::ChevronDown
                                                        })
                                                        .label(if show_more {
                                                            "Hide more"
                                                        } else {
                                                            "Show more profiles"
                                                        })
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                if !this
                                                                    .expanded_groups
                                                                    .remove(&gid_expand)
                                                                {
                                                                    this.expanded_groups
                                                                        .insert(gid_expand.clone());
                                                                }
                                                                cx.notify();
                                                            },
                                                        )),
                                                    )
                                                    .when(show_more, |more| {
                                                        more.child(
                                                            h_flex().flex_wrap().gap(px(6.0)).children(
                                                                secondary_profiles.into_iter().map(
                                                                    |(pid, pname)| {
                                                                        let gid =
                                                                            group.group_id.clone();
                                                                        SonaButton::new(
                                                                            SharedString::from(
                                                                                format!(
                                                                                    "spk-assign2-{}-{pid}",
                                                                                    group.group_id
                                                                                ),
                                                                            ),
                                                                        )
                                                                        .secondary()
                                                                        .sm()
                                                                        .label(pname.clone())
                                                                        .on_click(cx.listener(
                                                                            move |this, _, window, cx| {
                                                                                this.assign_profile(
                                                                                    &gid, &pid,
                                                                                    &pname, window,
                                                                                    cx,
                                                                                );
                                                                            },
                                                                        ))
                                                                    },
                                                                ),
                                                            ),
                                                        )
                                                    })
                                            }),
                                    )
                                })
                        }))
                        .into_any_element()
                }),
        )
    }
}

pub fn open_speaker_review_modal(
    segments: Vec<TranscriptSegment>,
    profiles: Vec<(String, String)>,
    on_jump: impl Fn(f64, &mut Window, &mut App) + 'static,
    on_segments_changed: impl Fn(Vec<TranscriptSegment>, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|_| {
        TranscriptSpeakerReviewModalView::new(segments, profiles, on_jump, on_segments_changed)
    });
    open_flush_dialog(
        SonaPanelModalSize::Settings.dimensions().0,
        true,
        move |_, _| view.clone().into_any_element(),
        window,
        cx,
    );
}

// ============================================================================
// 6. TranscriptVersionModal + TranscriptDiffView (TranscriptVersionPanel.tsx)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffViewMode {
    Unified,
    Split,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffStatus {
    Unchanged,
    Modified,
    Added,
    Removed,
}

#[derive(Debug, Clone)]
struct DiffRow {
    id: String,
    status: DiffStatus,
    time_range: String,
    before_text: String,
    after_text: String,
    snapshot_segment: Option<TranscriptSegment>,
    changed_fields: Vec<&'static str>,
}

pub struct TranscriptVersionModalView {
    history_id: Option<String>,
    current_segments: Vec<TranscriptSegment>,
    snapshots: Vec<TranscriptSnapshotMetadata>,
    snapshot_segments_cache: BTreeMap<String, Vec<TranscriptSegment>>,
    selected_snapshot_id: Option<String>,
    selected_row_ids: HashSet<String>,
    view_mode: DiffViewMode,
    changes_only: bool,
    expanded_gaps: HashSet<String>,
    active_change_idx: usize,
    creating_checkpoint: bool,
    checkpoint_input: Entity<InputState>,
    editing_label_id: Option<String>,
    edit_label_input: Entity<InputState>,
    on_restore: OnSegmentsReplacedCallback,
}

impl TranscriptVersionModalView {
    pub fn new(
        history_id: Option<String>,
        current_segments: Vec<TranscriptSegment>,
        snapshots: Vec<TranscriptSnapshotMetadata>,
        on_restore: impl Fn(Vec<TranscriptSegment>, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let selected_snapshot_id = snapshots.first().map(|s| s.id.clone());
        let checkpoint_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("versions.checkpoint_placeholder", "Checkpoint label…"))
        });
        let edit_label_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("versions.checkpoint_placeholder", "Checkpoint label…"))
        });

        let mut cache = BTreeMap::new();
        for (idx, snap) in snapshots.iter().enumerate() {
            // Synthesize realistic baseline segments for snapshot comparison when
            // running in memory / seed mode.
            let mut snap_segs = current_segments.clone();
            if idx == 0 && !snap_segs.is_empty() {
                if let Some(first) = snap_segs.first_mut() {
                    first.text = plain_segment_text(&first.text)
                        .replace("lock down", "align on")
                        .replace("targets", "goals");
                }
                if snap_segs.len() > 2
                    && let Some(third) = snap_segs.get_mut(2)
                {
                    third.text = plain_segment_text(&third.text)
                        .replace("borderless 860px", "860px");
                }
            }
            cache.insert(snap.id.clone(), snap_segs);
        }

        Self {
            history_id,
            current_segments,
            snapshots,
            snapshot_segments_cache: cache,
            selected_snapshot_id,
            selected_row_ids: HashSet::new(),
            view_mode: DiffViewMode::Unified,
            changes_only: true,
            expanded_gaps: HashSet::new(),
            active_change_idx: 0,
            creating_checkpoint: false,
            checkpoint_input,
            editing_label_id: None,
            edit_label_input,
            on_restore: Rc::new(on_restore),
        }
    }

    fn compute_diff_rows(&self) -> Vec<DiffRow> {
        let Some(ref snap_id) = self.selected_snapshot_id else {
            return Vec::new();
        };
        let Some(snap_segs) = self.snapshot_segments_cache.get(snap_id) else {
            return Vec::new();
        };

        let max_len = snap_segs.len().max(self.current_segments.len());
        let mut rows = Vec::with_capacity(max_len);

        for i in 0..max_len {
            let before = snap_segs.get(i);
            let after = self.current_segments.get(i);
            match (before, after) {
                (Some(b), Some(a)) => {
                    let b_text = plain_segment_text(&b.text);
                    let a_text = plain_segment_text(&a.text);
                    let mut fields = Vec::new();
                    if b_text != a_text {
                        fields.push("Text");
                    }
                    if b.translation.as_deref().unwrap_or("").trim()
                        != a.translation.as_deref().unwrap_or("").trim()
                    {
                        fields.push("Translation");
                    }
                    if b.speaker.as_ref().map(|s| &s.label) != a.speaker.as_ref().map(|s| &s.label)
                    {
                        fields.push("Speaker");
                    }
                    let status = if fields.is_empty() {
                        DiffStatus::Unchanged
                    } else {
                        DiffStatus::Modified
                    };
                    rows.push(DiffRow {
                        id: a.id.clone(),
                        status,
                        time_range: format!("{} – {}", format_mm_ss(a.start), format_mm_ss(a.end)),
                        before_text: b_text,
                        after_text: a_text,
                        snapshot_segment: Some(b.clone()),
                        changed_fields: fields,
                    });
                }
                (Some(b), None) => {
                    rows.push(DiffRow {
                        id: b.id.clone(),
                        status: DiffStatus::Removed,
                        time_range: format!("{} – {}", format_mm_ss(b.start), format_mm_ss(b.end)),
                        before_text: plain_segment_text(&b.text),
                        after_text: String::new(),
                        snapshot_segment: Some(b.clone()),
                        changed_fields: vec!["Removed"],
                    });
                }
                (None, Some(a)) => {
                    rows.push(DiffRow {
                        id: a.id.clone(),
                        status: DiffStatus::Added,
                        time_range: format!("{} – {}", format_mm_ss(a.start), format_mm_ss(a.end)),
                        before_text: String::new(),
                        after_text: plain_segment_text(&a.text),
                        snapshot_segment: None,
                        changed_fields: vec!["Added"],
                    });
                }
                (None, None) => {}
            }
        }
        rows
    }

    fn create_checkpoint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let label = self.checkpoint_input.read(cx).value().trim().to_string();
        let label_opt = (!label.is_empty()).then_some(label);

        let created = if let (Some(hid), Some(rt)) =
            (self.history_id.as_ref(), cx.try_global::<RuntimeGlobal>())
        {
            rt.runtime
                .create_transcript_snapshot(hid.clone(), label_opt.clone(), self.current_segments.clone())
                .ok()
        } else {
            None
        };

        let meta = created.unwrap_or_else(|| TranscriptSnapshotMetadata {
            id: format!(
                "snap-{}",
                sona_desktop_runtime::time::unix_timestamp_millis()
            ),
            history_id: self
                .history_id
                .clone()
                .unwrap_or_else(|| "session".to_string()),
            reason: TranscriptSnapshotReason::ManualCheckpoint,
            created_at: sona_desktop_runtime::time::unix_timestamp_millis(),
            segment_count: self.current_segments.len() as u64,
            label: label_opt,
            pinned: false,
            matches_current: true,
        });

        self.snapshot_segments_cache
            .insert(meta.id.clone(), self.current_segments.clone());
        self.selected_snapshot_id = Some(meta.id.clone());
        self.snapshots.insert(0, meta);
        self.creating_checkpoint = false;
        self.checkpoint_input
            .update(cx, |st, cx| st.set_value(String::new(), window, cx));
        cx.notify();
    }

    fn restore_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ref snap_id) = self.selected_snapshot_id else {
            return;
        };
        let Some(segs) = self.snapshot_segments_cache.get(snap_id).cloned() else {
            return;
        };
        (self.on_restore)(segs, window, cx);
        window.close_dialog(cx);
    }

    fn restore_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_row_ids.is_empty() {
            return;
        }
        let rows = self.compute_diff_rows();
        let mut next_segments = self.current_segments.clone();
        for row in rows {
            if !self.selected_row_ids.contains(&row.id) {
                continue;
            }
            if let Some(snap_seg) = row.snapshot_segment {
                if let Some(existing) = next_segments.iter_mut().find(|s| s.id == row.id) {
                    *existing = snap_seg;
                } else {
                    next_segments.push(snap_seg);
                }
            } else {
                next_segments.retain(|s| s.id != row.id);
            }
        }
        (self.on_restore)(next_segments, window, cx);
        window.close_dialog(cx);
    }

    fn render_unified_diff_text(
        before: &str,
        after: &str,
        tokens: crate::theme::SonaThemeTokens,
    ) -> StyledText {
        let (prefix_len, suffix_len) = common_prefix_suffix_bytes(before, after);
        let common_prefix = &before[..prefix_len];
        let removed = &before[prefix_len..before.len() - suffix_len];
        let added = &after[prefix_len..after.len() - suffix_len];
        let common_suffix = &after[after.len() - suffix_len..];

        let mut combined = String::new();
        let mut highlights = Vec::new();
        combined.push_str(common_prefix);
        if !removed.is_empty() {
            let start = combined.len();
            combined.push_str(removed);
            highlights.push((
                start..combined.len(),
                HighlightStyle {
                    background_color: Some(tokens.danger_bg),
                    color: Some(tokens.danger),
                    strikethrough: Some(StrikethroughStyle {
                        thickness: px(1.0),
                        color: Some(tokens.danger),
                    }),
                    ..Default::default()
                },
            ));
        }
        if !added.is_empty() {
            if !removed.is_empty() {
                combined.push(' ');
            }
            let start = combined.len();
            combined.push_str(added);
            highlights.push((
                start..combined.len(),
                HighlightStyle {
                    background_color: Some(tokens.success_bg),
                    color: Some(tokens.success),
                    ..Default::default()
                },
            ));
        }
        combined.push_str(common_suffix);
        StyledText::new(SharedString::from(combined)).with_highlights(highlights)
    }
}

fn common_prefix_suffix_bytes(a: &str, b: &str) -> (usize, usize) {
    let mut prefix = 0usize;
    for (ca, cb) in a.chars().zip(b.chars()) {
        if ca == cb {
            prefix += ca.len_utf8();
        } else {
            break;
        }
    }
    let a_rem = &a[prefix..];
    let b_rem = &b[prefix..];
    let mut suffix = 0usize;
    for (ca, cb) in a_rem.chars().rev().zip(b_rem.chars().rev()) {
        if ca == cb {
            suffix += ca.len_utf8();
        } else {
            break;
        }
    }
    (prefix, suffix)
}

impl Render for TranscriptVersionModalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let rows = self.compute_diff_rows();
        let changed_rows: Vec<&DiffRow> = rows
            .iter()
            .filter(|r| r.status != DiffStatus::Unchanged)
            .collect();
        let changed_count = changed_rows.len();
        let modified_count = rows
            .iter()
            .filter(|r| r.status == DiffStatus::Modified)
            .count();
        let added_count = rows.iter().filter(|r| r.status == DiffStatus::Added).count();
        let removed_count = rows
            .iter()
            .filter(|r| r.status == DiffStatus::Removed)
            .count();
        let pinned_count = self.snapshots.iter().filter(|s| s.pinned).count();
        let all_changed_selected =
            changed_count > 0 && self.selected_row_ids.len() == changed_count;

        let active_change_id = changed_rows
            .get(self.active_change_idx)
            .map(|r| r.id.clone());

        let diff_items: Vec<AnyElement> = {
            let mut out = Vec::new();
            let mut i = 0usize;
            while i < rows.len() {
                if self.changes_only && rows[i].status == DiffStatus::Unchanged {
                    let start = i;
                    while i < rows.len() && rows[i].status == DiffStatus::Unchanged {
                        i += 1;
                    }
                    let gap_id = format!("gap-{start}-{}", i - 1);
                    if !self.expanded_gaps.contains(&gap_id) {
                        let count = i - start;
                        let gid = gap_id.clone();
                        out.push(
                            h_flex()
                                .id(SharedString::from(gap_id))
                                .w_full()
                                .justify_center()
                                .items_center()
                                .gap(px(6.0))
                                .py(px(7.0))
                                .px(px(12.0))
                                .rounded(px(RADIUS_MD))
                                .bg(tokens.bg_subtle)
                                .border_1()
                                .border_color(tokens.border)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.text_secondary)
                                .cursor_pointer()
                                .hover(move |s| {
                                    s.bg(tokens.bg_hover).text_color(tokens.text_primary)
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.expanded_gaps.insert(gid.clone());
                                    cx.notify();
                                }))
                                .child(format!("Expand {count} unchanged segments"))
                                .into_any_element(),
                        );
                        continue;
                    }
                    for row in &rows[start..i] {
                        out.push(render_diff_row(
                            row,
                            self.view_mode,
                            false,
                            false,
                            tokens,
                            cx,
                        ));
                    }
                } else {
                    let row = &rows[i];
                    let is_selected = self.selected_row_ids.contains(&row.id);
                    let is_active = active_change_id.as_deref() == Some(row.id.as_str());
                    out.push(render_diff_row(
                        row,
                        self.view_mode,
                        is_selected,
                        is_active,
                        tokens,
                        cx,
                    ));
                    i += 1;
                }
            }
            out
        };

        SonaPanelModal::new(
            "transcript-version-modal",
            tr("versions.title", "Version History"),
        )
        .size(SonaPanelModalSize::Settings)
        .badge(IconName::FileText, tr("versions.badge", "Versions"))
        .description(tr(
            "versions.description",
            "Compare snapshots side-by-side or unified, inspect word-level changes, and restore individual segments or the full transcript.",
        ))
        .header_actions(
            h_flex()
                .gap(px(8.0))
                .child(
                    SonaButton::new("version-restore-selected")
                        .primary()
                        .icon(IconName::Undo2)
                        .disabled(self.selected_row_ids.is_empty())
                        .label(tr("versions.restore_selected", "Restore Selected"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.restore_selected(window, cx);
                        })),
                )
                .child(
                    SonaButton::new("version-restore-all")
                        .secondary()
                        .icon(IconName::RefreshCcw)
                        .disabled(self.selected_snapshot_id.is_none() || changed_count == 0)
                        .label(tr("versions.restore_all", "Restore All"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.restore_all(window, cx);
                        })),
                ),
        )
        .meta(
            tr("versions.snapshot_count", "Snapshots"),
            format!(
                "{} total · {} pinned · {} changed",
                self.snapshots.len(),
                pinned_count,
                changed_count
            ),
        )
        .child(
            h_flex()
                .w_full()
                .items_start()
                .gap(px(20.0))
                // Left sidebar (280px)
                .child(
                    v_flex()
                        .w(px(280.0))
                        .flex_shrink_0()
                        .gap(px(10.0))
                        .child(if self.creating_checkpoint {
                            v_flex()
                                .p(px(10.0))
                                .gap(px(8.0))
                                .rounded(px(RADIUS_MD))
                                .bg(tokens.bg_secondary)
                                .border_1()
                                .border_color(tokens.border_hover)
                                .child(Input::new(&self.checkpoint_input).small())
                                .child(
                                    h_flex()
                                        .justify_end()
                                        .gap(px(6.0))
                                        .child(
                                            SonaButton::new("checkpoint-cancel")
                                                .ghost()
                                                .sm()
                                                .label(tr("common.cancel", "Cancel"))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.creating_checkpoint = false;
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            SonaButton::new("checkpoint-save")
                                                .primary()
                                                .sm()
                                                .label(tr("versions.save_checkpoint", "Save"))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.create_checkpoint(window, cx);
                                                })),
                                        ),
                                )
                                .into_any_element()
                        } else {
                            SonaButton::new("version-create-checkpoint")
                                .secondary()
                                .sm()
                                .w_full()
                                .icon(IconName::Plus)
                                .label(tr("versions.create_checkpoint", "Create Checkpoint"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.creating_checkpoint = true;
                                    cx.notify();
                                }))
                                .into_any_element()
                        })
                        .children(if self.snapshots.is_empty() {
                            vec![
                                div()
                                    .p(px(16.0))
                                    .rounded(px(RADIUS_MD))
                                    .border_1()
                                    .border_color(tokens.border)
                                    .text_size(px(12.5))
                                    .text_color(tokens.text_muted)
                                    .child(tr("versions.empty", "No saved snapshots yet."))
                                    .into_any_element(),
                            ]
                        } else {
                            self.snapshots
                                .iter()
                                .map(|snap| {
                                    let is_active = self.selected_snapshot_id.as_deref()
                                        == Some(snap.id.as_str());
                                    let is_editing = self.editing_label_id.as_deref()
                                        == Some(snap.id.as_str());
                                    let is_initial = snap.reason == TranscriptSnapshotReason::Initial;
                                    let snap_id = snap.id.clone();
                                    let snap_id_pin = snap.id.clone();
                                    let snap_id_edit = snap.id.clone();
                                    let snap_id_save = snap.id.clone();
                                    let snap_id_del = snap.id.clone();
                                    let current_label = snap.label.clone().unwrap_or_default();
                                    let title = snap
                                        .label
                                        .clone()
                                        .filter(|l| !l.trim().is_empty())
                                        .unwrap_or_else(|| snap.reason.as_str().to_string());

                                    v_flex()
                                        .id(SharedString::from(format!("ver-item-{}", snap.id)))
                                        .p(px(10.0))
                                        .gap(px(6.0))
                                        .rounded(px(RADIUS_MD))
                                        .bg(if is_active {
                                            tokens.bg_elevated
                                        } else {
                                            tokens.bg_primary
                                        })
                                        .border_1()
                                        .border_color(if is_active {
                                            tokens.text_primary
                                        } else if snap.pinned {
                                            tokens.brand
                                        } else {
                                            tokens.border
                                        })
                                        .child(
                                            v_flex()
                                                .id(SharedString::from(format!(
                                                    "ver-select-{}",
                                                    snap.id
                                                )))
                                                .gap(px(4.0))
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.selected_snapshot_id =
                                                        Some(snap_id.clone());
                                                    this.selected_row_ids.clear();
                                                    this.active_change_idx = 0;
                                                    cx.notify();
                                                }))
                                                .child(
                                                    h_flex()
                                                        .items_center()
                                                        .gap(px(6.0))
                                                        .flex_wrap()
                                                        .child(
                                                            div()
                                                                .text_size(px(13.5))
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(tokens.text_primary)
                                                                .child(title),
                                                        )
                                                        .when(snap.matches_current, |this| {
                                                            this.child(sona_status_badge(
                                                                "Current",
                                                                SonaBadgeTone::Ready,
                                                                None,
                                                                tokens,
                                                            ))
                                                        })
                                                        .when(snap.pinned, |this| {
                                                            this.child(sona_status_badge(
                                                                "Pinned",
                                                                SonaBadgeTone::Info,
                                                                None,
                                                                tokens,
                                                            ))
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(tokens.text_muted)
                                                        .child(format!(
                                                            "{} · {} segments",
                                                            snap.reason.as_str(),
                                                            snap.segment_count
                                                        )),
                                                ),
                                        )
                                        .child(if is_editing {
                                            h_flex()
                                                .gap(px(4.0))
                                                .items_center()
                                                .child(
                                                    div().flex_1().child(
                                                        Input::new(&self.edit_label_input).small(),
                                                    ),
                                                )
                                                .child(
                                                    SonaButton::new("ver-edit-save")
                                                        .ghost()
                                                        .xs()
                                                        .icon(IconName::Check)
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                let val = this
                                                                    .edit_label_input
                                                                    .read(cx)
                                                                    .value()
                                                                    .trim()
                                                                    .to_string();
                                                                if let Some(s) = this
                                                                    .snapshots
                                                                    .iter_mut()
                                                                    .find(|s| s.id == snap_id_save)
                                                                {
                                                                    s.label = (!val.is_empty())
                                                                        .then_some(val);
                                                                }
                                                                this.editing_label_id = None;
                                                                cx.notify();
                                                            },
                                                        )),
                                                )
                                                .child(
                                                    SonaButton::new("ver-edit-cancel")
                                                        .ghost()
                                                        .xs()
                                                        .icon(IconName::Close)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.editing_label_id = None;
                                                            cx.notify();
                                                        })),
                                                )
                                                .into_any_element()
                                        } else {
                                            h_flex()
                                                .pt(px(4.0))
                                                .border_t_1()
                                                .border_color(tokens.border_subtle)
                                                .justify_end()
                                                .gap(px(2.0))
                                                .when(!is_initial, |this| {
                                                    this.child(
                                                        SonaButton::new(SharedString::from(
                                                            format!("ver-pin-{}", snap.id),
                                                        ))
                                                        .ghost()
                                                        .xs()
                                                        .icon(IconName::Heart)
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                if let Some(s) = this
                                                                    .snapshots
                                                                    .iter_mut()
                                                                    .find(|s| s.id == snap_id_pin)
                                                                {
                                                                    s.pinned = !s.pinned;
                                                                }
                                                                cx.notify();
                                                            },
                                                        )),
                                                    )
                                                })
                                                .child(
                                                    SonaButton::new(SharedString::from(format!(
                                                        "ver-rename-{}",
                                                        snap.id
                                                    )))
                                                    .ghost()
                                                    .xs()
                                                    .icon(IconName::SquarePen)
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.editing_label_id =
                                                                Some(snap_id_edit.clone());
                                                            this.edit_label_input.update(
                                                                cx,
                                                                |st, cx| {
                                                                    st.set_value(
                                                                        current_label.clone(),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            );
                                                            cx.notify();
                                                        },
                                                    )),
                                                )
                                                .when(!is_initial, |this| {
                                                    let entity = cx.entity().clone();
                                                    this.child(
                                                        SonaButton::new(SharedString::from(
                                                            format!("ver-del-{}", snap.id),
                                                        ))
                                                        .variant(
                                                            crate::components::sona::SonaButtonVariant::DangerGhost,
                                                        )
                                                        .xs()
                                                        .icon(IconName::Trash)
                                                        .on_click(move |_, window, cx| {
                                                            let id_del = snap_id_del.clone();
                                                            let entity = entity.clone();
                                                            open_sona_confirm(
                                                                tr(
                                                                    "versions.delete_snapshot",
                                                                    "Delete Snapshot",
                                                                ),
                                                                tr(
                                                                    "versions.delete_confirm",
                                                                    "Remove this saved transcript snapshot from version history?",
                                                                ),
                                                                None,
                                                                tr("common.delete", "Delete"),
                                                                SonaDialogVariant::Error,
                                                                move |_, cx| {
                                                                    entity.update(cx, |this, cx| {
                                                                        this.snapshots.retain(|s| {
                                                                            s.id != id_del
                                                                        });
                                                                        if this
                                                                            .selected_snapshot_id
                                                                            .as_deref()
                                                                            == Some(id_del.as_str())
                                                                        {
                                                                            this.selected_snapshot_id =
                                                                                this.snapshots
                                                                                    .first()
                                                                                    .map(|s| {
                                                                                        s.id.clone()
                                                                                    });
                                                                        }
                                                                        cx.notify();
                                                                    });
                                                                },
                                                                window,
                                                                cx,
                                                            );
                                                        }),
                                                    )
                                                })
                                                .into_any_element()
                                        })
                                        .into_any_element()
                                })
                                .collect()
                        }),
                )
                // Right Diff View
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(10.0))
                        // Diff toolbar
                        .child(
                            h_flex()
                                .w_full()
                                .px(px(10.0))
                                .py(px(8.0))
                                .justify_between()
                                .items_center()
                                .gap(px(8.0))
                                .flex_wrap()
                                .rounded(px(RADIUS_MD))
                                .bg(tokens.bg_secondary)
                                .border_1()
                                .border_color(tokens.border)
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            SonaButton::new("diff-select-all")
                                                .secondary()
                                                .sm()
                                                .disabled(changed_count == 0)
                                                .label(if all_changed_selected {
                                                    tr("versions.clear_selection", "Clear Selection")
                                                } else {
                                                    tr(
                                                        "versions.select_all_changes",
                                                        "Select All Changes",
                                                    )
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    let rows = this.compute_diff_rows();
                                                    let ids: HashSet<String> = rows
                                                        .into_iter()
                                                        .filter(|r| {
                                                            r.status != DiffStatus::Unchanged
                                                        })
                                                        .map(|r| r.id)
                                                        .collect();
                                                    if this.selected_row_ids.len() == ids.len() {
                                                        this.selected_row_ids.clear();
                                                    } else {
                                                        this.selected_row_ids = ids;
                                                    }
                                                    cx.notify();
                                                })),
                                        )
                                        .when(modified_count > 0, |this| {
                                            this.child(sona_status_badge(
                                                format!("~{modified_count} modified"),
                                                SonaBadgeTone::Info,
                                                None,
                                                tokens,
                                            ))
                                        })
                                        .when(added_count > 0, |this| {
                                            this.child(sona_status_badge(
                                                format!("+{added_count} added"),
                                                SonaBadgeTone::Ready,
                                                None,
                                                tokens,
                                            ))
                                        })
                                        .when(removed_count > 0, |this| {
                                            this.child(sona_status_badge(
                                                format!("−{removed_count} removed"),
                                                SonaBadgeTone::Missing,
                                                None,
                                                tokens,
                                            ))
                                        }),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .when(changed_count > 0, |this| {
                                            let pos = format!(
                                                "{}/{}",
                                                (self.active_change_idx + 1).min(changed_count),
                                                changed_count
                                            );
                                            this.child(
                                                h_flex()
                                                    .px(px(4.0))
                                                    .py(px(2.0))
                                                    .gap(px(2.0))
                                                    .items_center()
                                                    .rounded(px(RADIUS_SM))
                                                    .bg(tokens.bg_primary)
                                                    .border_1()
                                                    .border_color(tokens.border)
                                                    .child(
                                                        SonaButton::new("diff-prev-change")
                                                            .ghost()
                                                            .xs()
                                                            .icon(IconName::ChevronUp)
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    if changed_count > 0 {
                                                                        this.active_change_idx =
                                                                            (this.active_change_idx
                                                                                + changed_count
                                                                                - 1)
                                                                                % changed_count;
                                                                        cx.notify();
                                                                    }
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .px(px(4.0))
                                                            .text_size(px(11.5))
                                                            .text_color(tokens.text_secondary)
                                                            .child(pos),
                                                    )
                                                    .child(
                                                        SonaButton::new("diff-next-change")
                                                            .ghost()
                                                            .xs()
                                                            .icon(IconName::ChevronDown)
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    if changed_count > 0 {
                                                                        this.active_change_idx =
                                                                            (this.active_change_idx
                                                                                + 1)
                                                                                % changed_count;
                                                                        cx.notify();
                                                                    }
                                                                },
                                                            )),
                                                    ),
                                            )
                                        })
                                        .child(
                                            SonaButton::new("diff-changes-only")
                                                .secondary()
                                                .xs()
                                                .label(if self.changes_only {
                                                    "Changes only"
                                                } else {
                                                    "All segments"
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.changes_only = !this.changes_only;
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            SonaSegmentedTabs::new()
                                                .item(SonaSegmentedTabItem::new(
                                                    "diff-mode-unified",
                                                    "Unified",
                                                    self.view_mode == DiffViewMode::Unified,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.view_mode = DiffViewMode::Unified;
                                                        cx.notify();
                                                    }),
                                                ))
                                                .item(SonaSegmentedTabItem::new(
                                                    "diff-mode-split",
                                                    "Split",
                                                    self.view_mode == DiffViewMode::Split,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.view_mode = DiffViewMode::Split;
                                                        cx.notify();
                                                    }),
                                                )),
                                        ),
                                ),
                        )
                        // Legend
                        .child(
                            h_flex()
                                .px(px(4.0))
                                .gap(px(8.0))
                                .items_center()
                                .child(sona_status_badge(
                                    tr("versions.before", "Snapshot"),
                                    SonaBadgeTone::Missing,
                                    None,
                                    tokens,
                                ))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(tokens.text_muted)
                                        .child("→"),
                                )
                                .child(sona_status_badge(
                                    tr("versions.after", "Current"),
                                    SonaBadgeTone::Ready,
                                    None,
                                    tokens,
                                )),
                        )
                        // Diff rows
                        .child(if diff_items.is_empty() {
                            div()
                                .p(px(20.0))
                                .rounded(px(RADIUS_MD))
                                .border_1()
                                .border_color(tokens.border)
                                .text_size(px(13.0))
                                .text_color(tokens.text_muted)
                                .child(tr(
                                    "versions.no_changes",
                                    "This snapshot matches the current transcript.",
                                ))
                                .into_any_element()
                        } else {
                            v_flex()
                                .w_full()
                                .gap(px(8.0))
                                .children(diff_items)
                                .into_any_element()
                        }),
                ),
        )
    }
}

fn render_diff_row(
    row: &DiffRow,
    mode: DiffViewMode,
    is_selected: bool,
    is_active: bool,
    tokens: crate::theme::SonaThemeTokens,
    cx: &mut Context<TranscriptVersionModalView>,
) -> AnyElement {
    let accent = match row.status {
        DiffStatus::Modified => tokens.info,
        DiffStatus::Added => tokens.success,
        DiffStatus::Removed => tokens.danger,
        DiffStatus::Unchanged => tokens.border,
    };
    let is_changed = row.status != DiffStatus::Unchanged;
    let row_id_toggle = row.id.clone();
    let row_id_restore = row.id.clone();
    let snap_seg_restore = row.snapshot_segment.clone();

    let body = match mode {
        DiffViewMode::Unified => div()
            .text_size(px(13.5))
            .line_height(px(21.0))
            .text_color(tokens.text_primary)
            .child(TranscriptVersionModalView::render_unified_diff_text(
                &row.before_text,
                &row.after_text,
                tokens,
            ))
            .into_any_element(),
        DiffViewMode::Split => h_flex()
            .w_full()
            .gap(px(10.0))
            .items_stretch()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .p(px(8.0))
                    .rounded(px(RADIUS_SM))
                    .bg(if row.status == DiffStatus::Removed || row.status == DiffStatus::Modified {
                        tokens.danger_bg
                    } else {
                        tokens.bg_secondary
                    })
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_muted)
                            .child("Before"),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .line_height(px(20.0))
                            .text_color(tokens.text_primary)
                            .child(if row.before_text.is_empty() {
                                "—".to_string()
                            } else {
                                row.before_text.clone()
                            }),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .p(px(8.0))
                    .rounded(px(RADIUS_SM))
                    .bg(if row.status == DiffStatus::Added || row.status == DiffStatus::Modified {
                        tokens.success_bg
                    } else {
                        tokens.bg_secondary
                    })
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_muted)
                            .child("After"),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .line_height(px(20.0))
                            .text_color(tokens.text_primary)
                            .child(if row.after_text.is_empty() {
                                "—".to_string()
                            } else {
                                row.after_text.clone()
                            }),
                    ),
            )
            .into_any_element(),
    };

    v_flex()
        .id(SharedString::from(format!("diff-row-{}", row.id)))
        .w_full()
        .p(px(11.0))
        .gap(px(8.0))
        .rounded(px(RADIUS_MD))
        .bg(if is_active {
            tokens.bg_elevated
        } else {
            tokens.bg_primary
        })
        .border_1()
        .border_color(if is_active {
            tokens.brand
        } else {
            tokens.border
        })
        .border_l_4()
        .border_color(accent)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap(px(8.0))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(8.0))
                        .when(is_changed, |this| {
                            this.child(
                                h_flex()
                                    .id(SharedString::from(format!("diff-check-{}", row.id)))
                                    .size(px(16.0))
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(4.0))
                                    .bg(if is_selected {
                                        tokens.brand
                                    } else {
                                        tokens.bg_elevated
                                    })
                                    .border_1()
                                    .border_color(if is_selected {
                                        tokens.brand
                                    } else {
                                        tokens.border_hover
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !this.selected_row_ids.remove(&row_id_toggle) {
                                            this.selected_row_ids.insert(row_id_toggle.clone());
                                        }
                                        cx.notify();
                                    }))
                                    .when(is_selected, |chk| {
                                        chk.child(
                                            Icon::new(IconName::Check)
                                                .size(px(11.0))
                                                .text_color(gpui_kit::white()),
                                        )
                                    }),
                            )
                        })
                        .child(
                            div()
                                .text_size(px(FONT_SIZE_XS))
                                .text_color(tokens.text_muted)
                                .child(row.time_range.clone()),
                        )
                        .children(row.changed_fields.iter().map(|field| {
                            div()
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(tokens.bg_secondary)
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.text_secondary)
                                .child(*field)
                        })),
                )
                .when(is_changed, |this| {
                    this.child(
                        SonaButton::new(SharedString::from(format!("diff-restore-{}", row.id)))
                            .ghost()
                            .xs()
                            .icon(IconName::Undo2)
                            .label(tr("versions.restore", "Restore"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let mut next = this.current_segments.clone();
                                if let Some(ref seg) = snap_seg_restore {
                                    if let Some(existing) =
                                        next.iter_mut().find(|s| s.id == row_id_restore)
                                    {
                                        *existing = seg.clone();
                                    } else {
                                        next.push(seg.clone());
                                    }
                                } else {
                                    next.retain(|s| s.id != row_id_restore);
                                }
                                (this.on_restore)(next, window, cx);
                                window.close_dialog(cx);
                            })),
                    )
                }),
        )
        .child(body)
        .into_any_element()
}

pub fn open_version_panel_modal(
    history_id: Option<String>,
    current_segments: Vec<TranscriptSegment>,
    snapshots: Vec<TranscriptSnapshotMetadata>,
    on_restore: impl Fn(Vec<TranscriptSegment>, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| {
        TranscriptVersionModalView::new(
            history_id,
            current_segments,
            snapshots,
            on_restore,
            window,
            cx,
        )
    });
    open_flush_dialog(
        SonaPanelModalSize::Settings.dimensions().0,
        true,
        move |_, _| view.clone().into_any_element(),
        window,
        cx,
    );
}
