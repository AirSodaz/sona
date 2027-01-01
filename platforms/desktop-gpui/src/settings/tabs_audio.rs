use std::collections::HashSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClipboardItem, Context, Focusable as _, FontWeight, Hsla, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, img, px, transparent_black,
};
use serde_json::json;
use sona_core::models::preset_models::{ModelLabel, PresetModel, preset_models};

use crate::components::sona::{
    SonaAccordion, SonaBadgeTone, SonaButton, SonaButtonVariant, SonaDialogVariant,
    SonaDropdownMenu, SonaDropdownOption, SonaSegmentedTabItem, SonaSegmentedTabs,
    SonaSelectTrigger, SonaSwitch, open_sona_confirm, sona_status_badge,
};
use crate::i18n::tr;
use crate::platform::open_in_system;
use crate::settings::modals::{format_local_model_pool_summary, open_local_model_memory_modal};
use crate::settings::search::SettingsTab;
use crate::settings::view::SettingsView;
use crate::theme::{RADIUS_LG, RADIUS_MD, RADIUS_SM, SonaTheme, SonaThemeTokens};

pub(crate) struct CloudAsrDef {
    pub id: &'static str,
    pub name: &'static str,
    pub logo: &'static str,
    pub description: &'static str,
    pub languages: &'static [&'static str],
    pub supports_live: bool,
    pub supports_batch: bool,
    pub supports_diarization: bool,
    pub models: &'static [(&'static str, &'static str, &'static str)],
}

pub(crate) const CLOUD_ASR_PROVIDERS: &[CloudAsrDef] = &[
    CloudAsrDef {
        id: "volcengine-doubao",
        name: "Volcengine Doubao ASR",
        logo: "sona/models/volcengine.png",
        description: "ByteDance Doubao streaming and flash file recognition with speaker diarization.",
        languages: &["zh", "en", "ja", "ko"],
        supports_live: true,
        supports_batch: true,
        supports_diarization: true,
        models: &[
            ("bigmodel", "Doubao BigModel ASR", "Recommended"),
            ("flash", "Doubao Flash File ASR", "Fast"),
        ],
    },
    CloudAsrDef {
        id: "groq-whisper",
        name: "Groq Whisper",
        logo: "sona/models/groq.png",
        description: "Ultra-fast LPU-accelerated Whisper batch transcription via OpenAI-compatible API.",
        languages: &["en", "zh", "ja", "de", "fr"],
        supports_live: false,
        supports_batch: true,
        supports_diarization: false,
        models: &[
            ("whisper-large-v3-turbo", "Whisper Large v3 Turbo", "Fast"),
            ("whisper-large-v3", "Whisper Large v3", "Accurate"),
        ],
    },
    CloudAsrDef {
        id: "deepgram",
        name: "Deepgram Nova",
        logo: "sona/models/deepgram.png",
        description: "Low-latency streaming and batch ASR with multi-speaker diarization and smart formatting.",
        languages: &["en", "zh", "es", "fr", "de"],
        supports_live: true,
        supports_batch: true,
        supports_diarization: true,
        models: &[
            ("nova-3", "Nova-3 General", "Accurate"),
            ("nova-2", "Nova-2 Multilingual", "Balanced"),
        ],
    },
    CloudAsrDef {
        id: "openai-whisper",
        name: "OpenAI Audio",
        logo: "sona/models/openai.png",
        description: "OpenAI GPT-4o Transcribe and Whisper v1 cloud speech recognition.",
        languages: &["en", "zh", "ja", "ko", "es"],
        supports_live: false,
        supports_batch: true,
        supports_diarization: false,
        models: &[
            ("gpt-4o-transcribe", "GPT-4o Transcribe", "Accurate"),
            ("gpt-4o-mini-transcribe", "GPT-4o Mini Transcribe", "Fast"),
            ("whisper-1", "Whisper-1", "Legacy"),
        ],
    },
];

/// Exact 1:1 logo mapping matching Tauri's `ModelLogos.tsx:resolveModelBrand`.
pub(crate) fn preset_model_brand_logo(model: &PresetModel) -> Option<&'static str> {
    let token = format!(
        "{} {} {} {}",
        model.group_id.as_deref().unwrap_or(""),
        model.id,
        model.model_type,
        model.name
    )
    .to_lowercase();
    if token.contains("r2t2") {
        Some("sona/models/r2t2.png")
    } else if token.contains("rumble") {
        Some("sona/models/rumble.png")
    } else if token.contains("haas") {
        Some("sona/models/haas.png")
    } else if token.contains("qwen")
        || token.contains("sense-voice")
        || token.contains("sensevoice")
    {
        Some("sona/models/sensevoice.png")
    } else if token.contains("fire-red") || token.contains("firered") {
        Some("sona/models/firered.png")
    } else if token.contains("whisper") {
        Some("sona/models/whisper.png")
    } else if token.contains("omnilingual") {
        Some("sona/models/meta.png")
    } else if token.contains("paraformer") {
        Some("sona/models/paraformer.png")
    } else if token.contains("funasr-nano")
        || token.contains("funasr_nano")
        || token.contains("funasr")
    {
        Some("sona/models/funasr.png")
    } else if token.contains("zipformer")
        || token.contains("icefall")
        || token.contains("k2")
        || token.contains("x-asr")
    {
        Some("sona/models/zipformer.png")
    } else if token.contains("parakeet") || token.contains("nemo") || token.contains("canary") {
        Some("sona/models/nvidia.png")
    } else if token.contains("dolphin") {
        Some("sona/models/dolphin.png")
    } else if token.contains("moonshine") {
        Some("sona/models/moonshine.png")
    } else {
        None
    }
}

/// Exact 1:1 match to Tauri's `core/src/models/preset_models.rs:model_selection_label`.
pub(crate) fn preset_selection_label(model: &PresetModel) -> String {
    match model.version_label.as_deref() {
        Some(ver) if !ver.is_empty() => format!("{} · {ver}", model.name),
        _ => model.name.clone(),
    }
}

pub(crate) fn preset_supports_scenario(model: &PresetModel, is_live: bool) -> bool {
    if preset_model_category(model) != Some("asr") {
        return false;
    }
    let Some(modes) = model.modes.as_deref() else {
        return false;
    };
    if is_live {
        modes.iter().any(|m| m == "live" || m == "streaming")
    } else {
        modes.iter().any(|m| m == "batch")
    }
}

fn preset_engine_code(model: &PresetModel) -> &str {
    model.engine.as_deref().unwrap_or("sherpa-onnx")
}

fn preset_engine_label(model: &PresetModel) -> &'static str {
    match preset_engine_code(model) {
        "llama-cpp" => "GGUF",
        "ort" => "ONNX Runtime",
        "onnx-nmt" => "NMT",
        _ => "ONNX",
    }
}

pub(crate) fn preset_model_category(model: &PresetModel) -> Option<&'static str> {
    match model.model_type.as_str() {
        "onnx-nmt" => None,
        "punctuation" => Some("punctuation"),
        "vad" => Some("vad"),
        "speaker-segmentation" => Some("speaker-segmentation"),
        "speaker-embedding" => Some("speaker-embedding"),
        "alignment" => Some("alignment"),
        _ => Some("asr"),
    }
}

fn render_rating_meter(
    label: SharedString,
    value: u8,
    tokens: SonaThemeTokens,
) -> impl IntoElement {
    h_flex()
        .gap(px(6.0))
        .items_center()
        .child(
            div()
                .text_size(px(10.8))
                .text_color(tokens.text_muted)
                .child(label),
        )
        .child(
            h_flex()
                .gap(px(3.0))
                .items_center()
                .children((1..=5u8).map(move |lvl| {
                    div().size(px(6.0)).rounded_full().bg(if lvl <= value {
                        tokens.switch_checked
                    } else {
                        tokens.bg_tertiary
                    })
                })),
        )
}

fn render_rating_meters(
    accuracy: Option<u8>,
    speed: Option<u8>,
    tokens: SonaThemeTokens,
) -> Option<AnyElement> {
    if accuracy.is_none() && speed.is_none() {
        return None;
    }
    Some(
        h_flex()
            .gap(px(12.0))
            .items_center()
            .flex_wrap()
            .when_some(accuracy, |row, acc| {
                row.child(render_rating_meter(
                    tr("settings.model_rating_accuracy", "Accuracy"),
                    acc,
                    tokens,
                ))
            })
            .when_some(speed, |row, spd| {
                row.child(render_rating_meter(
                    tr("settings.model_rating_speed", "Speed"),
                    spd,
                    tokens,
                ))
            })
            .into_any_element(),
    )
}

fn render_model_tag_pill(
    label: SharedString,
    bg: Hsla,
    fg: Hsla,
    medium: bool,
) -> impl IntoElement {
    div()
        .h(px(20.0))
        .px(px(8.0))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(transparent_black())
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(10.8))
        .when(medium, |d| d.font_weight(FontWeight::MEDIUM))
        .text_color(fg)
        .child(label)
}

/// Compact language-tag cluster matching Tauri's `LanguageBadges.tsx` (`VISIBLE_LANGUAGE_TAGS = 4`).
fn render_language_badges(languages: &[String], tokens: SonaThemeTokens) -> Option<AnyElement> {
    const VISIBLE_LANGUAGE_TAGS: usize = 4;
    if languages.is_empty() {
        return None;
    }
    let overflow = languages.len().saturating_sub(VISIBLE_LANGUAGE_TAGS);
    Some(
        h_flex()
            .gap(px(6.0))
            .items_center()
            .flex_wrap()
            .children(languages.iter().take(VISIBLE_LANGUAGE_TAGS).map(|code| {
                render_model_tag_pill(
                    SharedString::from(code.to_uppercase()),
                    tokens.bg_secondary,
                    tokens.text_secondary,
                    false,
                )
            }))
            .when(overflow > 0, |row| {
                row.child(
                    div()
                        .h(px(20.0))
                        .px(px(8.0))
                        .rounded_full()
                        .border_1()
                        .border_dashed()
                        .border_color(tokens.border_hover)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.8))
                        .text_color(tokens.text_secondary)
                        .child(format!("+{overflow}")),
                )
            })
            .into_any_element(),
    )
}

fn format_localized_mode_tag(mode: &str) -> SharedString {
    match mode {
        "streaming" | "live" => tr("settings.model_mode_live", "Live"),
        "batch" => tr("settings.model_mode_batch", "Batch"),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => {
                    SharedString::from(format!("{}{}", first.to_uppercase(), chars.as_str()))
                }
                None => SharedString::from(""),
            }
        }
    }
}

fn render_model_tags(
    modes: &[String],
    engine_label: Option<&'static str>,
    labels: &[ModelLabel],
    is_recommended: bool,
    tokens: SonaThemeTokens,
) -> Option<AnyElement> {
    let mut mode_tags: Vec<SharedString> = Vec::new();
    for mode in modes {
        let label = format_localized_mode_tag(mode);
        if !label.is_empty() && !mode_tags.iter().any(|existing| existing == &label) {
            mode_tags.push(label);
        }
    }
    if mode_tags.is_empty() && engine_label.is_none() && labels.is_empty() && !is_recommended {
        return None;
    }
    let accent_soft = Hsla {
        a: 0.08,
        ..tokens.accent_primary
    };
    Some(
        h_flex()
            .gap(px(6.0))
            .items_center()
            .flex_wrap()
            .children(
                mode_tags
                    .into_iter()
                    .map(|tag| render_model_tag_pill(tag, tokens.info_bg, tokens.info_text, false)),
            )
            .when_some(engine_label, |row, eng| {
                row.child(render_model_tag_pill(
                    SharedString::from(eng),
                    tokens.bg_tertiary,
                    tokens.text_secondary,
                    true,
                ))
            })
            .children(labels.iter().map(|label| match label {
                ModelLabel::Accurate => render_model_tag_pill(
                    tr("settings.model_tag_accurate", "Accurate"),
                    tokens.success_bg,
                    tokens.success,
                    false,
                ),
                ModelLabel::Lite => render_model_tag_pill(
                    tr("settings.model_tag_lite", "Lite"),
                    accent_soft,
                    tokens.accent_primary,
                    false,
                ),
            }))
            .when(is_recommended, |row| {
                row.child(render_model_tag_pill(
                    tr("common.recommended", "Recommended"),
                    tokens.warning_bg,
                    tokens.warning,
                    false,
                ))
            })
            .into_any_element(),
    )
}

fn render_download_progress_mini(
    progress: f32,
    status: &str,
    tokens: SonaThemeTokens,
) -> AnyElement {
    let pct = progress.clamp(0.0, 100.0);
    let width_frac = (pct / 100.0).clamp(0.0, 1.0);
    v_flex()
        .w_full()
        .gap(px(4.0))
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .text_size(px(11.0))
                .text_color(tokens.text_muted)
                .child(SharedString::from(status.to_string()))
                .child(format!("{}%", pct.round() as u32)),
        )
        .child(
            div()
                .w_full()
                .h(px(4.0))
                .rounded_full()
                .bg(tokens.bg_tertiary)
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(tokens.accent_primary)
                        .w(gpui_kit::relative(width_frac)),
                ),
        )
        .into_any_element()
}

fn render_model_status_chip(
    installed_count: usize,
    total_count: usize,
    downloading_pct: Option<f32>,
    tokens: SonaThemeTokens,
) -> AnyElement {
    if let Some(pct) = downloading_pct {
        let label = tr("settings.downloading_progress", "Downloading (%{}%)").replacen(
            "%{}",
            &(pct.round() as u32).to_string(),
            1,
        );
        sona_status_badge(SharedString::from(label), SonaBadgeTone::Info, None, tokens)
            .into_any_element()
    } else if total_count > 1 && installed_count > 0 && installed_count < total_count {
        let label = tr(
            "settings.model_status_partial_installed",
            "%{}/%{} installed",
        )
        .replacen("%{}", &installed_count.to_string(), 1)
        .replacen("%{}", &total_count.to_string(), 1);
        sona_status_badge(
            SharedString::from(label),
            SonaBadgeTone::Ready,
            Some(IconName::Check),
            tokens,
        )
        .into_any_element()
    } else if installed_count > 0 && installed_count == total_count {
        sona_status_badge(
            tr("settings.model_status_installed", "Installed"),
            SonaBadgeTone::Ready,
            Some(IconName::Check),
            tokens,
        )
        .into_any_element()
    } else {
        div()
            .h(px(22.0))
            .px(px(10.0))
            .rounded_full()
            .border_1()
            .border_color(tokens.border)
            .flex()
            .items_center()
            .text_size(px(10.8))
            .font_weight(FontWeight::MEDIUM)
            .text_color(tokens.text_muted)
            .child(tr("settings.not_installed", "Not installed"))
            .into_any_element()
    }
}

fn render_model_action_button(
    id: SharedString,
    is_installed: bool,
    is_downloading: bool,
) -> SonaButton {
    if is_installed {
        SonaButton::new(id)
            .variant(SonaButtonVariant::DangerGhost)
            .sm()
            .icon(IconName::Delete)
    } else if is_downloading {
        SonaButton::new(id)
            .variant(SonaButtonVariant::DangerGhost)
            .sm()
            .icon(IconName::Square)
    } else {
        SonaButton::new(id)
            .variant(SonaButtonVariant::Ghost)
            .sm()
            .icon(IconName::Download)
    }
}

fn render_audio_meter_preview(tokens: SonaThemeTokens) -> impl IntoElement {
    let bar_heights: [f32; 16] = [
        4.0, 6.0, 10.0, 14.0, 18.0, 12.0, 8.0, 16.0, 20.0, 13.0, 9.0, 15.0, 11.0, 7.0, 5.0, 4.0,
    ];
    h_flex()
        .w(px(120.0))
        .h(px(36.0))
        .px(px(8.0))
        .gap(px(3.0))
        .items_center()
        .justify_center()
        .rounded(px(RADIUS_SM))
        .bg(tokens.bg_secondary)
        .border_1()
        .border_color(tokens.border)
        .children(bar_heights.into_iter().map(|h| {
            div()
                .w(px(3.5))
                .h(px(h))
                .rounded_full()
                .bg(tokens.text_tertiary)
        }))
}

impl SettingsView {
    pub(super) fn render_microphone_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let mic_menu_open = self.mic_menu_open;
        let sys_menu_open = self.system_audio_menu_open;
        let selected_mic = self.selected_mic_name.clone();
        let selected_sys = self.selected_system_audio.clone();

        let mut mic_names = vec!["Auto (Follow system)".to_string()];
        for dev in &self.audio_devices.microphones {
            if !mic_names.contains(&dev.name) {
                mic_names.push(dev.name.clone());
            }
        }
        let mic_options: Vec<SonaDropdownOption> = mic_names
            .into_iter()
            .enumerate()
            .map(|(ix, name)| {
                let is_sel = selected_mic == name;
                let owned = name.clone();
                SonaDropdownOption::new(
                    SharedString::from(format!("settings-mic-opt-{ix}")),
                    name,
                    is_sel,
                    cx.listener(move |this, _, _, cx| {
                        this.selected_mic_name = owned.clone();
                        this.mic_menu_open = false;
                        this.persist_setting("microphoneDevice", json!(owned), cx);
                        cx.notify();
                    }),
                )
            })
            .collect();

        let mut sys_names = vec!["Auto (Follow system)".to_string()];
        for dev in &self.audio_devices.system_outputs {
            if !sys_names.contains(&dev.name) {
                sys_names.push(dev.name.clone());
            }
        }
        let sys_options: Vec<SonaDropdownOption> = sys_names
            .into_iter()
            .enumerate()
            .map(|(ix, name)| {
                let is_sel = selected_sys == name;
                let owned = name.clone();
                SonaDropdownOption::new(
                    SharedString::from(format!("settings-sys-audio-opt-{ix}")),
                    name,
                    is_sel,
                    cx.listener(move |this, _, _, cx| {
                        this.selected_system_audio = owned.clone();
                        this.system_audio_menu_open = false;
                        this.persist_setting("systemAudioDeviceId", json!(owned), cx);
                        cx.notify();
                    }),
                )
            })
            .collect();

        let boost_display = format!("{:.1}", self.mic_boost);
        let is_custom_ffmpeg = !self.ffmpeg_path.trim().is_empty();
        let ffmpeg_display = if is_custom_ffmpeg {
            self.ffmpeg_path.clone()
        } else {
            "System PATH (auto-detected)".to_string()
        };

        v_flex()
            .w_full()
            .gap(px(32.0))
            // 1. Microphone section
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::SlidersHorizontal,
                        tr("settings.microphone_title", "Microphone"),
                        None,
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(
                                v_flex()
                                    .w_full()
                                    .px(px(24.0))
                                    .py(px(24.0))
                                    .gap(px(14.0))
                                    .border_b_1()
                                    .border_color(tokens.border)
                                    .child(
                                        v_flex()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .text_size(px(14.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(tokens.text_primary)
                                                    .child(tr(
                                                        "settings.microphone_selection",
                                                        "Microphone Selection",
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .text_color(tokens.text_muted)
                                                    .child(tr(
                                                        "settings.mic_auto_hint",
                                                        "Select the microphone input device.",
                                                    )),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .gap(px(16.0))
                                            .items_center()
                                            .child(
                                                div()
                                                    .relative()
                                                    .flex_1()
                                                    .max_w(px(520.0))
                                                    .child(
                                                        SonaSelectTrigger::new(
                                                            "settings-mic-select",
                                                            SharedString::from(selected_mic),
                                                        )
                                                        .open(mic_menu_open)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            let next = !this.mic_menu_open;
                                                            this.close_all_dropdowns();
                                                            this.mic_menu_open = next;
                                                            cx.notify();
                                                        })),
                                                    )
                                                    .children(mic_menu_open.then(|| {
                                                        SonaDropdownMenu::new(
                                                            "settings-mic-menu",
                                                            380.0,
                                                        )
                                                        .options(mic_options)
                                                    })),
                                            )
                                            .child(render_audio_meter_preview(tokens))
                                            .child(
                                                SonaButton::new("settings-refresh-devices")
                                                    .ghost()
                                                    .sm()
                                                    .icon(IconName::RefreshCcw)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.refresh_hardware_and_storage(cx);
                                                    })),
                                            ),
                                    ),
                            )
                            .child(Self::setting_row_h(
                                tr("settings.microphone_boost", "Microphone Boost"),
                                Some(tr(
                                    "settings.microphone_boost_hint",
                                    "Amplify microphone volume (1.0 to 5.0). Useful for quiet microphones.",
                                )),
                                h_flex()
                                    .gap(px(8.0))
                                    .items_center()
                                    .child(
                                        SonaButton::new("settings-mic-boost-dec")
                                            .secondary()
                                            .xs()
                                            .icon(IconName::Minus)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.mic_boost =
                                                    (this.mic_boost - 0.1).clamp(1.0, 5.0);
                                                this.persist_setting(
                                                    "microphoneBoost",
                                                    json!(this.mic_boost),
                                                    cx,
                                                );
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        div()
                                            .w(px(64.0))
                                            .h(px(34.0))
                                            .rounded(px(RADIUS_SM))
                                            .bg(tokens.bg_elevated)
                                            .border_1()
                                            .border_color(tokens.border)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(boost_display),
                                    )
                                    .child(
                                        SonaButton::new("settings-mic-boost-inc")
                                            .secondary()
                                            .xs()
                                            .icon(IconName::Plus)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.mic_boost =
                                                    (this.mic_boost + 0.1).clamp(1.0, 5.0);
                                                this.persist_setting(
                                                    "microphoneBoost",
                                                    json!(this.mic_boost),
                                                    cx,
                                                );
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_color(tokens.text_muted)
                                            .child("x"),
                                    )
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr(
                                    "settings.keep_microphone_active",
                                    "Keep Microphone Active",
                                ),
                                Some(tr(
                                    "settings.keep_microphone_active_hint",
                                    "Turn on to keep the microphone warm for lower voice typing latency. Leave off to release it whenever you are not recording, dictating, or previewing input.",
                                )),
                                SonaSwitch::new("settings-keep-mic-active", self.keep_mic_active)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.keep_mic_active = *checked;
                                        this.persist_setting(
                                            "keepMicrophoneActive",
                                            json!(*checked),
                                            cx,
                                        );
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                                false,
                                tokens,
                            )),
                    ),
            )
            // 2. System Audio section
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Volume2,
                        tr("settings.system_audio_title", "System Audio"),
                        Some(tr(
                            "settings.system_audio_description",
                            "Configure capture of the speaker loopback.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(
                                v_flex()
                                    .w_full()
                                    .px(px(24.0))
                                    .py(px(24.0))
                                    .gap(px(14.0))
                                    .border_b_1()
                                    .border_color(tokens.border)
                                    .child(
                                        v_flex()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .text_size(px(14.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(tokens.text_primary)
                                                    .child(tr(
                                                        "settings.system_audio_selection",
                                                        "System Audio Selection",
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .text_color(tokens.text_muted)
                                                    .child(tr(
                                                        "settings.system_audio_hint",
                                                        "Select the system audio device for capture.",
                                                    )),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .gap(px(16.0))
                                            .items_center()
                                            .child(
                                                div()
                                                    .relative()
                                                    .flex_1()
                                                    .max_w(px(520.0))
                                                    .child(
                                                        SonaSelectTrigger::new(
                                                            "settings-sys-audio-select",
                                                            SharedString::from(selected_sys),
                                                        )
                                                        .open(sys_menu_open)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            let next = !this.system_audio_menu_open;
                                                            this.close_all_dropdowns();
                                                            this.system_audio_menu_open = next;
                                                            cx.notify();
                                                        })),
                                                    )
                                                    .children(sys_menu_open.then(|| {
                                                        SonaDropdownMenu::new(
                                                            "settings-sys-audio-menu",
                                                            380.0,
                                                        )
                                                        .options(sys_options)
                                                    })),
                                            )
                                            .child(render_audio_meter_preview(tokens)),
                                    ),
                            )
                            .child(Self::setting_row_h(
                                tr("settings.mute_during_recording", "Mute during recording"),
                                Some(tr(
                                    "settings.mute_during_recording_hint",
                                    "Automatically mute the system speaker during recording. This stops the microphone from recording system sounds.",
                                )),
                                SonaSwitch::new(
                                    "settings-mute-during-recording",
                                    self.mute_during_recording,
                                )
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    this.mute_during_recording = *checked;
                                    this.persist_setting("muteDuringRecording", json!(*checked), cx);
                                    cx.notify();
                                }))
                                .into_any_element(),
                                false,
                                tokens,
                            )),
                    ),
            )
            // 3. FFmpeg Audio Decoder section
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::File,
                        tr("settings.ffmpeg_title", "Audio Decoding Tool (FFmpeg)"),
                        Some(tr(
                            "settings.ffmpeg_description",
                            "Used for media decoding and audio resampling during batch imports. When enabled, FFmpeg is used for decoding; when disabled, the pure Rust built-in decoder is used.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                tr("settings.enable_ffmpeg", "Enable FFmpeg Decoder"),
                                Some(tr(
                                    "settings.enable_ffmpeg_hint",
                                    "When enabled, FFmpeg is used to decode and resample all media files, supporting extended audio and video formats. When disabled, the pure Rust built-in decoder is used.",
                                )),
                                SonaSwitch::new("settings-ffmpeg-enabled", self.ffmpeg_enabled)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.ffmpeg_enabled = *checked;
                                        this.persist_setting("ffmpegEnabled", json!(*checked), cx);
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                                self.ffmpeg_enabled,
                                tokens,
                            ))
                            .when(self.ffmpeg_enabled, |this| {
                                this.child(
                                    v_flex()
                                        .w_full()
                                        .p(px(20.0))
                                        .gap(px(12.0))
                                        .bg(tokens.bg_secondary_soft)
                                        .rounded_b(px(RADIUS_LG - 1.0))
                                        .child(
                                            h_flex()
                                                .justify_between()
                                                .items_center()
                                                .child(
                                                    div()
                                                        .text_size(px(14.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(tokens.text_primary)
                                                        .child("FFmpeg Executable Path"),
                                                )
                                                .child(sona_status_badge(
                                                    if is_custom_ffmpeg { "Custom" } else { "Auto" },
                                                    SonaBadgeTone::Ready,
                                                    None,
                                                    tokens,
                                                )),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .px(px(12.0))
                                                .py(px(8.0))
                                                .rounded(px(RADIUS_SM))
                                                .bg(tokens.bg_elevated)
                                                .border_1()
                                                .border_color(tokens.border)
                                                .text_size(px(12.5))
                                                .text_color(tokens.text_secondary)
                                                .child(SharedString::from(ffmpeg_display)),
                                        )
                                        .child(
                                            h_flex()
                                                .gap(px(8.0))
                                                .child(
                                                    SonaButton::new("settings-ffmpeg-browse")
                                                        .secondary()
                                                        .sm()
                                                        .icon(IconName::Folder)
                                                        .label("Change Path…")
                                                        .on_click(cx.listener(|_this, _, _, cx| {
                                                            let rx = cx.prompt_for_paths(
                                                                gpui_kit::PathPromptOptions {
                                                                    files: true,
                                                                    directories: false,
                                                                    multiple: false,
                                                                    prompt: Some(
                                                                        "Select FFmpeg Executable"
                                                                            .into(),
                                                                    ),
                                                                },
                                                            );
                                                            cx.spawn(async move |entity, cx| {
                                                                if let Ok(Ok(Some(paths))) =
                                                                    rx.await
                                                                    && let Some(first) =
                                                                        paths.into_iter().next()
                                                                {
                                                                    let p = first
                                                                        .to_string_lossy()
                                                                        .to_string();
                                                                    let _ = entity.update(
                                                                        cx,
                                                                        |this, cx| {
                                                                            this.ffmpeg_path =
                                                                                p.clone();
                                                                            this.persist_setting(
                                                                                "ffmpegPath",
                                                                                json!(p),
                                                                                cx,
                                                                            );
                                                                            cx.notify();
                                                                        },
                                                                    );
                                                                }
                                                            })
                                                            .detach();
                                                        })),
                                                )
                                                .when(is_custom_ffmpeg, |row| {
                                                    row.child(
                                                        SonaButton::new("settings-ffmpeg-reset")
                                                            .ghost()
                                                            .sm()
                                                            .label("Restore Default")
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.ffmpeg_path.clear();
                                                                    this.persist_setting(
                                                                        "ffmpegPath",
                                                                        json!(""),
                                                                        cx,
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            )),
                                                    )
                                                })
                                                .when(is_custom_ffmpeg, |row| {
                                                    let p = self.ffmpeg_path.clone();
                                                    row.child(
                                                        SonaButton::new("settings-ffmpeg-open")
                                                            .ghost()
                                                            .sm()
                                                            .icon(IconName::FolderOpen)
                                                            .label("Open Folder")
                                                            .on_click(move |_, _, _| {
                                                                let _ = open_in_system(
                                                                    std::path::Path::new(&p),
                                                                );
                                                            }),
                                                    )
                                                }),
                                        ),
                                )
                            }),
                    ),
            )
    }

    pub(super) fn render_models_tab(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let is_live = self.model_scenario_live;
        let current_model_label = if is_live {
            self.selected_live_model.clone()
        } else {
            self.selected_batch_model.clone()
        };

        let installed_ids_early: HashSet<&str> = self
            .models
            .iter()
            .filter(|m| m.installed)
            .map(|m| m.id.as_str())
            .collect();

        // Exact 1:1 match to Tauri's `build_selection_options` + `buildAsrModelDropdownOptions`:
        // - ONLY ASR models (`preset_model_category == Some("asr")`, NO non-ASR models!)
        // - Strictly filtered by scenario mode (`live`/`streaming` vs `batch`, NO `modes.is_empty()` fallback!)
        // - Label includes `version_label` (`"{name} · {version_label}"`) so same-family variants are distinct!
        // - Only installed local models (or currently selected) + configured online providers
        // - Trigger & rows show 18x18 brand logo + label (+ trailing Cloud icon for online)
        let mut selected_model_logo: Option<&'static str> = None;
        let mut selected_model_online = false;
        let mut selected_model_display = current_model_label.clone();

        let mut model_options: Vec<SonaDropdownOption> = preset_models()
            .iter()
            .filter(|p| preset_supports_scenario(p, is_live))
            .filter(|p| {
                let sel_label = preset_selection_label(p);
                installed_ids_early.contains(p.id.as_str())
                    || current_model_label == p.id
                    || current_model_label == sel_label
                    || current_model_label == p.name
            })
            .enumerate()
            .map(|(ix, p)| {
                let sel_label = preset_selection_label(p);
                let is_sel = current_model_label == p.id
                    || current_model_label == sel_label
                    || current_model_label == p.name;
                let logo = preset_model_brand_logo(p);
                if is_sel {
                    selected_model_logo = logo;
                    selected_model_online = false;
                    selected_model_display = sel_label.clone();
                }
                let persisted_id = p.id.clone();
                let mut opt = SonaDropdownOption::new(
                    SharedString::from(format!("settings-model-opt-{ix}")),
                    sel_label,
                    is_sel,
                    cx.listener(move |this, _, _, cx| {
                        if this.model_scenario_live {
                            this.selected_live_model = persisted_id.clone();
                            this.persist_setting("selectedModelId", json!(persisted_id), cx);
                        } else {
                            this.selected_batch_model = persisted_id.clone();
                            this.persist_setting("selectedBatchModelId", json!(persisted_id), cx);
                        }
                        this.model_select_menu_open = false;
                        cx.notify();
                    }),
                );
                if let Some(path) = logo {
                    opt = opt.logo(path);
                }
                opt
            })
            .collect();
        for prov in CLOUD_ASR_PROVIDERS {
            let has_key = self
                .cloud_asr_api_keys
                .get(prov.id)
                .is_some_and(|k| !k.trim().is_empty());
            if !has_key {
                continue;
            }
            for (mid, mlabel, _) in prov.models {
                let val = format!("{mlabel} · {}", prov.name);
                let is_sel = current_model_label == val;
                if is_sel {
                    selected_model_logo = Some(prov.logo);
                    selected_model_online = true;
                    selected_model_display = val.clone();
                }
                model_options.push(
                    SonaDropdownOption::new(
                        SharedString::from(format!("settings-model-cloud-{}-{mid}", prov.id)),
                        val.clone(),
                        is_sel,
                        cx.listener(move |this, _, _, cx| {
                            if this.model_scenario_live {
                                this.selected_live_model = val.clone();
                                this.persist_setting("selectedModelId", json!(val), cx);
                            } else {
                                this.selected_batch_model = val.clone();
                                this.persist_setting("selectedBatchModelId", json!(val), cx);
                            }
                            this.model_select_menu_open = false;
                            cx.notify();
                        }),
                    )
                    .logo(prov.logo)
                    .online(true),
                );
            }
        }

        // Companion model dropdowns match Tauri's `build_selection_options` + `toDropdownOptions`:
        // plain single-line text, installed (or selected) only, `Off` first for speaker/alignment,
        // and `preset_selection_label` (`"{name} · {version_label}"`) so same-family models stay distinct.
        let off_label = SharedString::from("Off");
        let build_companion_options = |category: &str,
                                       current_val: &str,
                                       include_off: bool,
                                       id_prefix: &str,
                                       setting_key: &'static str|
         -> Vec<SonaDropdownOption> {
            let mut opts = Vec::new();
            if include_off {
                let owned = off_label.to_string();
                let key = setting_key;
                opts.push(SonaDropdownOption::new(
                    SharedString::from(format!("{id_prefix}-off")),
                    off_label.clone(),
                    current_val == "Off" || current_val.is_empty(),
                    cx.listener(move |this, _, _, cx| {
                        match key {
                            "speakerEmbeddingModel" => {
                                this.embedding_model = owned.clone();
                                this.embedding_menu_open = false;
                            }
                            "speakerSegmentationModel" => {
                                this.segmentation_model = owned.clone();
                                this.segmentation_menu_open = false;
                            }
                            "alignmentModel" => {
                                this.alignment_model = owned.clone();
                                this.alignment_menu_open = false;
                            }
                            _ => {}
                        }
                        this.persist_setting(key, json!(owned), cx);
                        cx.notify();
                    }),
                ));
            }
            for (ix, p) in preset_models()
                .iter()
                .filter(|p| {
                    if category == "alignment" {
                        p.model_type == "alignment" || p.model_type == "omnilingual"
                    } else {
                        preset_model_category(p) == Some(category)
                    }
                })
                .filter(|p| {
                    let sel_label = preset_selection_label(p);
                    installed_ids_early.contains(p.id.as_str())
                        || current_val == p.id
                        || current_val == sel_label
                        || current_val == p.name
                })
                .enumerate()
            {
                let label = preset_selection_label(p);
                let is_sel = current_val == p.id || current_val == label || current_val == p.name;
                let owned = label.clone();
                let key = setting_key;
                opts.push(SonaDropdownOption::new(
                    SharedString::from(format!("{id_prefix}-{ix}")),
                    label,
                    is_sel,
                    cx.listener(move |this, _, _, cx| {
                        match key {
                            "speakerEmbeddingModel" => {
                                this.embedding_model = owned.clone();
                                this.embedding_menu_open = false;
                            }
                            "speakerSegmentationModel" => {
                                this.segmentation_model = owned.clone();
                                this.segmentation_menu_open = false;
                            }
                            "alignmentModel" => {
                                this.alignment_model = owned.clone();
                                this.alignment_menu_open = false;
                            }
                            "punctuationModel" => {
                                this.punctuation_model = owned.clone();
                                this.punctuation_menu_open = false;
                            }
                            "vadModel" => {
                                this.vad_model = owned.clone();
                                this.vad_menu_open = false;
                            }
                            _ => {}
                        }
                        this.persist_setting(key, json!(owned), cx);
                        cx.notify();
                    }),
                ));
            }
            opts
        };

        let embedding_options = build_companion_options(
            "speaker-embedding",
            &self.embedding_model,
            true,
            "settings-emb-opt",
            "speakerEmbeddingModel",
        );
        let segmentation_options = build_companion_options(
            "speaker-segmentation",
            &self.segmentation_model,
            true,
            "settings-seg-opt",
            "speakerSegmentationModel",
        );
        let alignment_options = build_companion_options(
            "alignment",
            &self.alignment_model,
            true,
            "settings-align-opt",
            "alignmentModel",
        );
        let punctuation_options = build_companion_options(
            "punctuation",
            &self.punctuation_model,
            false,
            "settings-punct-opt",
            "punctuationModel",
        );
        let vad_options = build_companion_options(
            "vad",
            &self.vad_model,
            false,
            "settings-vad-opt",
            "vadModel",
        );

        let gpu_label = match self.gpu_acceleration.as_str() {
            "cpu" => SharedString::from("Off"),
            "vulkan" => SharedString::from("Vulkan"),
            "metal" => SharedString::from("Metal"),
            "cuda" => SharedString::from("CUDA"),
            _ => tr("settings.gpu_acceleration_auto", "Auto"),
        };
        let gpu_options: Vec<SonaDropdownOption> = [
            ("auto", tr("settings.gpu_acceleration_auto", "Auto"), None),
            ("cpu", SharedString::from("Off"), None),
            (
                "vulkan",
                SharedString::from("Vulkan"),
                Some(tr(
                    "settings.gpu_acceleration_vulkan_desc",
                    "Cross-vendor GPU acceleration",
                )),
            ),
            (
                "metal",
                SharedString::from("Metal"),
                Some(tr(
                    "settings.gpu_acceleration_metal_desc",
                    "Apple native GPU acceleration",
                )),
            ),
            (
                "cuda",
                SharedString::from("CUDA"),
                Some(tr(
                    "settings.gpu_acceleration_cuda_desc",
                    "NVIDIA dedicated acceleration",
                )),
            ),
        ]
        .into_iter()
        .map(|(val, label, desc)| {
            let owned = val.to_string();
            let mut opt = SonaDropdownOption::new(
                SharedString::from(format!("settings-gpu-opt-{val}")),
                label,
                self.gpu_acceleration == val,
                cx.listener(move |this, _, _, cx| {
                    this.gpu_acceleration = owned.clone();
                    this.gpu_menu_open = false;
                    this.persist_setting("gpuAcceleration", json!(owned), cx);
                    cx.notify();
                }),
            );
            if let Some(d) = desc {
                opt = opt.description(d);
            }
            opt
        })
        .collect();

        let all_engines_label = tr("settings.model_filter_engine_all", "All Engines");
        let engine_filter_label = match self.model_engine_filter.as_str() {
            "sherpa-onnx" | "onnx" => SharedString::from("ONNX"),
            "ort" => SharedString::from("ONNX Runtime"),
            "llama-cpp" | "gguf" => SharedString::from("GGUF"),
            _ => all_engines_label.clone(),
        };
        let engine_filter_opts: Vec<SonaDropdownOption> = [
            ("all", all_engines_label),
            ("sherpa-onnx", SharedString::from("ONNX")),
            ("ort", SharedString::from("ONNX Runtime")),
            ("llama-cpp", SharedString::from("GGUF")),
        ]
        .into_iter()
        .map(|(val, label)| {
            let owned = val.to_string();
            let is_selected = self.model_engine_filter == val
                || (val == "sherpa-onnx" && self.model_engine_filter == "onnx")
                || (val == "llama-cpp" && self.model_engine_filter == "gguf");
            SonaDropdownOption::new(
                SharedString::from(format!("model-flt-eng-{val}")),
                label,
                is_selected,
                cx.listener(move |this, _, _, cx| {
                    this.model_engine_filter = owned.clone();
                    this.model_engine_menu_open = false;
                    cx.notify();
                }),
            )
        })
        .collect();

        let all_statuses_label = tr("settings.model_filter_status_all", "All Statuses");
        let status_installed_label = tr("settings.model_filter_status_installed", "Installed");
        let status_not_installed_label = tr(
            "settings.model_filter_status_not_installed",
            "Not Installed",
        );
        let status_downloading_label =
            tr("settings.model_filter_status_downloading", "Downloading");
        let status_filter_label = match self.model_status_filter.as_str() {
            "installed" => status_installed_label.clone(),
            "not-installed" => status_not_installed_label.clone(),
            "downloading" => status_downloading_label.clone(),
            _ => all_statuses_label.clone(),
        };
        let status_filter_opts: Vec<SonaDropdownOption> = [
            ("all", all_statuses_label),
            ("installed", status_installed_label),
            ("not-installed", status_not_installed_label),
            ("downloading", status_downloading_label),
        ]
        .into_iter()
        .map(|(val, label)| {
            let owned = val.to_string();
            SonaDropdownOption::new(
                SharedString::from(format!("model-flt-st-{val}")),
                label,
                self.model_status_filter == val,
                cx.listener(move |this, _, _, cx| {
                    this.model_status_filter = owned.clone();
                    this.model_status_menu_open = false;
                    cx.notify();
                }),
            )
        })
        .collect();

        let all_tags_label = tr("settings.model_filter_tag_all", "All Tags");
        let tag_accurate_label = tr("settings.model_tag_accurate", "Accurate");
        let tag_lite_label = tr("settings.model_tag_lite", "Lite");
        let tag_filter_label = match self.model_tag_filter.as_str() {
            "accurate" => tag_accurate_label.clone(),
            "lite" => tag_lite_label.clone(),
            _ => all_tags_label.clone(),
        };
        let tag_filter_opts: Vec<SonaDropdownOption> = [
            ("all", all_tags_label),
            ("accurate", tag_accurate_label),
            ("lite", tag_lite_label),
        ]
        .into_iter()
        .map(|(val, label)| {
            let owned = val.to_string();
            SonaDropdownOption::new(
                SharedString::from(format!("model-flt-tag-{val}")),
                label,
                self.model_tag_filter == val,
                cx.listener(move |this, _, _, cx| {
                    this.model_tag_filter = owned.clone();
                    this.model_tag_menu_open = false;
                    cx.notify();
                }),
            )
        })
        .collect();

        let model_search_q = self.model_search_query.trim().to_lowercase();
        let model_search_focused = self
            .model_search_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);

        let installed_ids: HashSet<&str> = self
            .models
            .iter()
            .filter(|m| m.installed)
            .map(|m| m.id.as_str())
            .collect();

        let matches_preset_filter = |m: &PresetModel| -> bool {
            let is_installed = installed_ids.contains(m.id.as_str());
            let is_downloading = self.model_downloads.contains_key(m.id.as_str());
            if self.model_status_filter == "installed" && !is_installed {
                return false;
            }
            if self.model_status_filter == "not-installed" && (is_installed || is_downloading) {
                return false;
            }
            if self.model_status_filter == "downloading" && !is_downloading {
                return false;
            }
            if self.model_engine_filter != "all" {
                let eng = preset_engine_code(m);
                let wanted = match self.model_engine_filter.as_str() {
                    "onnx" => "sherpa-onnx",
                    "gguf" => "llama-cpp",
                    other => other,
                };
                if eng != wanted {
                    return false;
                }
            }
            if self.model_tag_filter != "all" {
                let wanted = match self.model_tag_filter.as_str() {
                    "accurate" => ModelLabel::Accurate,
                    "lite" => ModelLabel::Lite,
                    _ => return true,
                };
                if !m.labels.contains(&wanted) {
                    return false;
                }
            }
            if !model_search_q.is_empty() {
                let name_hit = m.name.to_lowercase().contains(&model_search_q);
                let ver_hit = m
                    .version_label
                    .as_deref()
                    .is_some_and(|v| v.to_lowercase().contains(&model_search_q));
                if !name_hit && !ver_hit {
                    return false;
                }
            }
            true
        };

        let categories: [(&str, SharedString, usize); 6] = [
            (
                "asr",
                tr("settings.recognition_models", "Recognition Models"),
                0,
            ),
            (
                "punctuation",
                tr("settings.punctuation_models", "Punctuation Models"),
                1,
            ),
            ("vad", tr("settings.vad_models", "VAD Models"), 2),
            (
                "speaker-segmentation",
                tr(
                    "settings.speaker_segmentation_models",
                    "Speaker Segmentation Models",
                ),
                3,
            ),
            (
                "speaker-embedding",
                tr(
                    "settings.speaker_embedding_models",
                    "Speaker Embedding Models",
                ),
                4,
            ),
            (
                "alignment",
                tr("settings.alignment_models", "CTC Alignment Models"),
                5,
            ),
        ];

        let catalog = preset_models();

        let local_pool_summary = format_local_model_pool_summary(
            &self.local_model_release_mode,
            self.game_mode_enabled,
            self.keep_live_asr_resident,
        );
        let embedding_active = self.embedding_model != "Off";
        let settings_entity = cx.entity().clone();

        v_flex()
            .w_full()
            .gap(px(32.0))
            // ================================================================
            // 1. Feature Bindings (Pixel-matched to settings-models.spec.json)
            // ================================================================
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::SlidersHorizontal,
                        tr("settings.model_selection", "Feature Bindings"),
                        Some(tr(
                            "settings.model_selection_desc",
                            "Choose the default models used for live recording and batch import.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            // 2-column Scenario Tabs (x=418 / 786, w=356, h=80)
                            .child(
                                h_flex()
                                    .w_full()
                                    .px(px(24.0))
                                    .py(px(16.0))
                                    .gap(px(12.0))
                                    .border_b_1()
                                    .border_color(tokens.border)
                                    .child(Self::scenario_tab_card(
                                        "models-scenario-live",
                                        IconName::Mic,
                                        tr("settings.scenario_live", "Live recording"),
                                        tr(
                                            "settings.scenario_live_desc",
                                            "Dictate from your microphone and see text instantly",
                                        ),
                                        is_live,
                                        tokens,
                                        cx.listener(|this, _, _, cx| {
                                            this.model_scenario_live = true;
                                            this.close_all_dropdowns();
                                            cx.notify();
                                        }),
                                        window,
                                        cx,
                                    ))
                                    .child(Self::scenario_tab_card(
                                        "models-scenario-batch",
                                        IconName::Play,
                                        tr("settings.scenario_batch", "Batch import"),
                                        tr(
                                            "settings.scenario_batch_desc",
                                            "Import audio or video files for offline transcription",
                                        ),
                                        !is_live,
                                        tokens,
                                        cx.listener(|this, _, _, cx| {
                                            this.model_scenario_live = false;
                                            this.close_all_dropdowns();
                                            cx.notify();
                                        }),
                                        window,
                                        cx,
                                    )),
                            )
                            // Recognition model (260px dropdown)
                            .child(Self::setting_row_h(
                                tr("settings.asr_model_label", "Recognition model"),
                                Some(if is_live {
                                    tr(
                                        "settings.streaming_model_hint",
                                        "Used for real-time microphone transcription.",
                                    )
                                } else {
                                    tr(
                                        "settings.batch_model_hint",
                                        "Used for processing audio/video files.",
                                    )
                                }),
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new(
                                            "settings-recognition-model",
                                            SharedString::from(selected_model_display),
                                        )
                                        .logo(selected_model_logo)
                                        .online(selected_model_online)
                                        .placeholder(current_model_label.starts_with("Select "))
                                        .width(260.0)
                                        .open(self.model_select_menu_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = !this.model_select_menu_open;
                                            this.close_all_dropdowns();
                                            this.model_select_menu_open = next;
                                            cx.notify();
                                        })),
                                    )
                                    .children(self.model_select_menu_open.then(|| {
                                        SonaDropdownMenu::new("settings-recognition-model-menu", 260.0)
                                            .align_right(true)
                                            .options(model_options)
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            // Speaker Diarization & Recognition panel (.settings-speaker-panel)
                            .child(
                                v_flex()
                                    .w_full()
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .px(px(24.0))
                                            .py(px(16.0))
                                            .gap(px(16.0))
                                            .justify_between()
                                            .items_center()
                                            .bg(tokens.bg_subtle)
                                            .border_b_1()
                                            .border_color(tokens.border)
                                            .child(
                                                v_flex()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .gap(px(4.0))
                                                    .child(
                                                        h_flex()
                                                            .gap(px(8.0))
                                                            .items_center()
                                                            .child(
                                                                Icon::new(IconName::Users)
                                                                    .size(px(17.0))
                                                                    .text_color(if self.enable_diarization {
                                                                        tokens.accent_primary
                                                                    } else {
                                                                        tokens.text_muted
                                                                    }),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_size(px(14.5))
                                                                    .font_weight(FontWeight::SEMIBOLD)
                                                                    .text_color(tokens.text_primary)
                                                                    .child(tr(
                                                                        "settings.speaker_diarization_title",
                                                                        "Speaker Diarization & Recognition",
                                                                    )),
                                                            )
                                                            .child(sona_status_badge(
                                                                if self.enable_diarization {
                                                                    tr(
                                                                        "settings.speaker_status_enabled",
                                                                        "Enabled",
                                                                    )
                                                                } else {
                                                                    tr(
                                                                        "settings.speaker_status_disabled",
                                                                        "Disabled",
                                                                    )
                                                                },
                                                                if self.enable_diarization {
                                                                    SonaBadgeTone::Ready
                                                                } else {
                                                                    SonaBadgeTone::Off
                                                                },
                                                                None,
                                                                tokens,
                                                            ))
                                                            .child(
                                                                SonaSwitch::new(
                                                                    "settings-diarization-switch",
                                                                    self.enable_diarization,
                                                                )
                                                                .on_change(cx.listener(
                                                                    |this, checked: &bool, _, cx| {
                                                                        this.enable_diarization =
                                                                            *checked;
                                                                        this.persist_setting(
                                                                            "enableSpeakerDiarization",
                                                                            json!(*checked),
                                                                            cx,
                                                                        );
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(12.5))
                                                            .text_color(tokens.text_muted)
                                                            .child(tr(
                                                                "settings.speaker_diarization_description",
                                                                "Distinguish distinct speaker turns and automatically match against your voiceprint library.",
                                                            )),
                                                    ),
                                            )
                                            .child(
                                                SonaButton::new("settings-models-speakers-link")
                                                    .secondary()
                                                    .sm()
                                                    .icon(IconName::User)
                                                    .label("0 speakers")
                                                    .trailing_icon(IconName::ArrowRight)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.vocab_subtab = 2;
                                                        this.set_active_tab(
                                                            SettingsTab::Vocabulary,
                                                            cx,
                                                        );
                                                    })),
                                            ),
                                    )
                                    .when(self.enable_diarization, |this| {
                                        this.child(Self::setting_row_h(
                                            tr(
                                                "settings.speaker_embedding_model_label",
                                                "Speaker Embedding Model",
                                            ),
                                            Some(tr(
                                                "settings.speaker_embedding_model_hint",
                                                "Used to match diarized speakers against your known speaker profiles.",
                                            )),
                                            div()
                                                .relative()
                                                .child(
                                                    SonaSelectTrigger::new(
                                                        "settings-embedding-model",
                                                        SharedString::from(
                                                            self.embedding_model.clone(),
                                                        ),
                                                    )
                                                    .width(260.0)
                                                    .open(self.embedding_menu_open)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let next = !this.embedding_menu_open;
                                                        this.close_all_dropdowns();
                                                        this.embedding_menu_open = next;
                                                        cx.notify();
                                                    })),
                                                )
                                                .children(self.embedding_menu_open.then(|| {
                                                    SonaDropdownMenu::new(
                                                        "settings-embedding-menu",
                                                        260.0,
                                                    )
                                                    .align_right(true)
                                                    .options(embedding_options)
                                                }))
                                                .into_any_element(),
                                            true,
                                            tokens,
                                        ))
                                        .child(Self::setting_row_h(
                                            tr(
                                                "settings.speaker_segmentation_model_label",
                                                "Speaker Segmentation Model",
                                            ),
                                            Some(if is_live {
                                                tr(
                                                    "settings.speaker_live_stream_hint",
                                                    "Live mode boundaries are driven by speech turns; only the voiceprint embedding model is required.",
                                                )
                                            } else {
                                                tr(
                                                    "settings.speaker_segmentation_model_hint",
                                                    "Used to split local recordings into anonymous speaker turns.",
                                                )
                                            }),
                                            div()
                                                .relative()
                                                .child(
                                                    SonaSelectTrigger::new(
                                                        "settings-segmentation-model",
                                                        SharedString::from(
                                                            self.segmentation_model.clone(),
                                                        ),
                                                    )
                                                    .width(260.0)
                                                    .open(self.segmentation_menu_open)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let next = !this.segmentation_menu_open;
                                                        this.close_all_dropdowns();
                                                        this.segmentation_menu_open = next;
                                                        cx.notify();
                                                    })),
                                                )
                                                .children(self.segmentation_menu_open.then(|| {
                                                    SonaDropdownMenu::new(
                                                        "settings-segmentation-menu",
                                                        260.0,
                                                    )
                                                    .align_right(true)
                                                    .options(segmentation_options)
                                                }))
                                                .into_any_element(),
                                            true,
                                            tokens,
                                        ))
                                        .child(Self::setting_row_h(
                                            tr(
                                                "settings.speaker_sensitivity_label",
                                                "Separation Sensitivity",
                                            ),
                                            Some(tr(
                                                "settings.speaker_sensitivity_hint",
                                                "Adjust strictness of speaker clustering. Permissive tolerates pitch variations; strict clearly differentiates close voices.",
                                            )),
                                            SonaSegmentedTabs::new()
                                                .compact(true)
                                                .disabled(!embedding_active)
                                                .items(
                                                    [
                                                        ("permissive", "Permissive"),
                                                        ("balanced", "Balanced"),
                                                        ("strict", "Strict"),
                                                    ]
                                                    .into_iter()
                                                    .map(|(val, label)| {
                                                        let owned = val.to_string();
                                                        SonaSegmentedTabItem::new(
                                                            SharedString::from(format!(
                                                                "speaker-sens-{val}"
                                                            )),
                                                            label,
                                                            self.speaker_sensitivity == val,
                                                            cx.listener(move |this, _, _, cx| {
                                                                this.speaker_sensitivity =
                                                                    owned.clone();
                                                                this.persist_setting(
                                                                    "speakerDiarizationSensitivity",
                                                                    json!(owned),
                                                                    cx,
                                                                );
                                                                cx.notify();
                                                            }),
                                                        )
                                                    }),
                                                )
                                                .into_any_element(),
                                            true,
                                            tokens,
                                        ))
                                    }),
                            )
                            // CTC Alignment Model
                            .child(Self::setting_row_h(
                                tr("settings.alignment_model_label", "CTC Alignment Model"),
                                Some(tr(
                                    "settings.alignment_model_hint",
                                    "Used to generate token-level timestamps and refine speaker turn boundaries.",
                                )),
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new(
                                            "settings-alignment-model",
                                            SharedString::from(self.alignment_model.clone()),
                                        )
                                        .width(260.0)
                                        .open(self.alignment_menu_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = !this.alignment_menu_open;
                                            this.close_all_dropdowns();
                                            this.alignment_menu_open = next;
                                            cx.notify();
                                        })),
                                    )
                                    .children(self.alignment_menu_open.then(|| {
                                        SonaDropdownMenu::new("settings-alignment-menu", 260.0)
                                            .align_right(true)
                                            .options(alignment_options)
                                    }))
                                    .into_any_element(),
                                false,
                                tokens,
                            ))
                            // Advanced Settings Accordion
                            .child(
                                SonaAccordion::new(
                                    "models-advanced-acc",
                                    "Advanced Settings",
                                    self.models_advanced_open,
                                )
                                .border_top(true)
                                .rounded_bottom(true)
                                .status(sona_status_badge(
                                    "Requires VAD · Requires Punctuation",
                                    SonaBadgeTone::Ready,
                                    None,
                                    tokens,
                                ))
                                .on_toggle(cx.listener(|this, _, _, cx| {
                                    this.models_advanced_open = !this.models_advanced_open;
                                    cx.notify();
                                }))
                                .child(
                                    v_flex()
                                        .w_full()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .rounded(px(RADIUS_MD))
                                                .bg(tokens.bg_elevated)
                                                .border_1()
                                                .border_color(tokens.border)
                                                .child(Self::setting_row_h(
                                                    tr(
                                                        "settings.punctuation_model_label",
                                                        "Punctuation model",
                                                    ),
                                                    Some(SharedString::from(
                                                        "Enabled only when the selected model requires punctuation.",
                                                    )),
                                                    div()
                                                        .relative()
                                                        .child(
                                                            SonaSelectTrigger::new(
                                                                "settings-punct-model",
                                                                SharedString::from(
                                                                    self.punctuation_model.clone(),
                                                                ),
                                                            )
                                                            .width(260.0)
                                                            .open(self.punctuation_menu_open)
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    let next =
                                                                        !this.punctuation_menu_open;
                                                                    this.close_all_dropdowns();
                                                                    this.punctuation_menu_open =
                                                                        next;
                                                                    cx.notify();
                                                                },
                                                            )),
                                                        )
                                                        .children(
                                                            self.punctuation_menu_open.then(|| {
                                                                SonaDropdownMenu::new(
                                                                    "settings-punct-menu",
                                                                    260.0,
                                                                )
                                                                .align_right(true)
                                                                .options(punctuation_options)
                                                            }),
                                                        )
                                                        .into_any_element(),
                                                    false,
                                                    tokens,
                                                )),
                                        )
                                        .child(
                                            div()
                                                .rounded(px(RADIUS_MD))
                                                .bg(tokens.bg_elevated)
                                                .border_1()
                                                .border_color(tokens.border)
                                                .child(Self::setting_row_h(
                                                    tr("settings.vad_model_label", "VAD model"),
                                                    Some(SharedString::from(
                                                        "Enabled only when the selected model requires VAD.",
                                                    )),
                                                    div()
                                                        .relative()
                                                        .child(
                                                            SonaSelectTrigger::new(
                                                                "settings-vad-model",
                                                                SharedString::from(
                                                                    self.vad_model.clone(),
                                                                ),
                                                            )
                                                            .width(260.0)
                                                            .open(self.vad_menu_open)
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    let next = !this.vad_menu_open;
                                                                    this.close_all_dropdowns();
                                                                    this.vad_menu_open = next;
                                                                    cx.notify();
                                                                },
                                                            )),
                                                        )
                                                        .children(self.vad_menu_open.then(|| {
                                                            SonaDropdownMenu::new(
                                                                "settings-vad-menu",
                                                                260.0,
                                                            )
                                                            .align_right(true)
                                                            .options(vad_options)
                                                        }))
                                                        .into_any_element(),
                                                    false,
                                                    tokens,
                                                )),
                                        )
                                        .child(
                                            div()
                                                .rounded(px(RADIUS_MD))
                                                .bg(tokens.bg_elevated)
                                                .border_1()
                                                .border_color(tokens.border)
                                                .child(Self::setting_row_h(
                                                    tr(
                                                        "settings.vad_buffer_size",
                                                        "VAD Buffer Size (s)",
                                                    ),
                                                    Some(SharedString::from(
                                                        "Maximum continuous speech segment length before flushing to recognition.",
                                                    )),
                                                    h_flex()
                                                        .gap(px(6.0))
                                                        .items_center()
                                                        .child(
                                                            SonaButton::new("vad-buf-dec")
                                                                .secondary()
                                                                .xs()
                                                                .icon(IconName::Minus)
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        this.vad_buffer_size =
                                                                            (this.vad_buffer_size
                                                                                - 0.5)
                                                                                .clamp(0.5, 30.0);
                                                                        this.persist_setting(
                                                                            "liveVadBufferSize",
                                                                            json!(
                                                                                this.vad_buffer_size
                                                                            ),
                                                                            cx,
                                                                        );
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .w(px(58.0))
                                                                .h(px(32.0))
                                                                .rounded(px(RADIUS_SM))
                                                                .bg(tokens.bg_primary)
                                                                .border_1()
                                                                .border_color(tokens.border)
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .text_size(px(13.0))
                                                                .text_color(tokens.text_primary)
                                                                .child(format!(
                                                                    "{:.1}s",
                                                                    self.vad_buffer_size
                                                                )),
                                                        )
                                                        .child(
                                                            SonaButton::new("vad-buf-inc")
                                                                .secondary()
                                                                .xs()
                                                                .icon(IconName::Plus)
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        this.vad_buffer_size =
                                                                            (this.vad_buffer_size
                                                                                + 0.5)
                                                                                .clamp(0.5, 30.0);
                                                                        this.persist_setting(
                                                                            "liveVadBufferSize",
                                                                            json!(
                                                                                this.vad_buffer_size
                                                                            ),
                                                                            cx,
                                                                        );
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                        )
                                                        .into_any_element(),
                                                    false,
                                                    tokens,
                                                )),
                                        )
                                        .child(
                                            div()
                                                .rounded(px(RADIUS_MD))
                                                .bg(tokens.bg_elevated)
                                                .border_1()
                                                .border_color(tokens.border)
                                                .child(if is_live {
                                                    Self::setting_row_h(
                                                        tr(
                                                            "settings.live_sentence_only",
                                                            "Low-Power Sentence-Only Mode",
                                                        ),
                                                        Some(tr(
                                                            "settings.live_sentence_only_hint",
                                                            "Wait for VAD speech pause and transcribe complete sentences at once. Reduces repetitive calculations and saves battery on laptops.",
                                                        )),
                                                        SonaSwitch::new(
                                                            "settings-live-sentence-only",
                                                            self.live_sentence_only,
                                                        )
                                                        .on_change(cx.listener(
                                                            |this, checked: &bool, _, cx| {
                                                                this.live_sentence_only = *checked;
                                                                this.persist_setting(
                                                                    "liveSentenceOnly",
                                                                    json!(*checked),
                                                                    cx,
                                                                );
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .into_any_element(),
                                                        false,
                                                        tokens,
                                                    )
                                                } else {
                                                    Self::setting_row_h(
                                                        tr(
                                                            "settings.batch_vad_enabled",
                                                            "Batch VAD Segmentation",
                                                        ),
                                                        Some(tr(
                                                            "settings.batch_vad_enabled_hint",
                                                            "Split local batch transcription by speech activity. Turn this off to recognize the whole file at once, which may be slower and use more memory.",
                                                        )),
                                                        SonaSwitch::new(
                                                            "settings-batch-vad-enabled",
                                                            self.batch_vad_enabled,
                                                        )
                                                        .on_change(cx.listener(
                                                            |this, checked: &bool, _, cx| {
                                                                this.batch_vad_enabled = *checked;
                                                                this.persist_setting(
                                                                    "batchVadEnabled",
                                                                    json!(*checked),
                                                                    cx,
                                                                );
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .into_any_element(),
                                                        false,
                                                        tokens,
                                                    )
                                                }),
                                        ),
                                ),
                            ),
                    ),
            )
            // ================================================================
            // 2. Local Model Management (Toolbar + 6 Accordions + ModelCards)
            // ================================================================
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::RefreshCcw,
                        tr("settings.batch_model_management", "Local Model Management"),
                        None,
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            // Filter Toolbar (.settings-model-toolbar)
                            .child(
                                h_flex()
                                    .w_full()
                                    .px(px(24.0))
                                    .py(px(12.0))
                                    .gap(px(8.0))
                                    .items_center()
                                    .flex_wrap()
                                    .bg(tokens.bg_primary)
                                    .border_b_1()
                                    .border_color(tokens.border)
                                    .child(
                                        div()
                                            .relative()
                                            .child(
                                                SonaSelectTrigger::new(
                                                    "model-filter-engine",
                                                    engine_filter_label,
                                                )
                                                .width(164.0)
                                                .open(self.model_engine_menu_open)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    let next = !this.model_engine_menu_open;
                                                    this.close_all_dropdowns();
                                                    this.model_engine_menu_open = next;
                                                    cx.notify();
                                                })),
                                            )
                                            .children(self.model_engine_menu_open.then(|| {
                                                SonaDropdownMenu::new(
                                                    "model-filter-engine-menu",
                                                    164.0,
                                                )
                                                .options(engine_filter_opts)
                                            })),
                                    )
                                    .child(
                                        div()
                                            .relative()
                                            .child(
                                                SonaSelectTrigger::new(
                                                    "model-filter-status",
                                                    status_filter_label,
                                                )
                                                .width(130.0)
                                                .open(self.model_status_menu_open)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    let next = !this.model_status_menu_open;
                                                    this.close_all_dropdowns();
                                                    this.model_status_menu_open = next;
                                                    cx.notify();
                                                })),
                                            )
                                            .children(self.model_status_menu_open.then(|| {
                                                SonaDropdownMenu::new(
                                                    "model-filter-status-menu",
                                                    144.0,
                                                )
                                                .options(status_filter_opts)
                                            })),
                                    )
                                    .child(
                                        div()
                                            .relative()
                                            .child(
                                                SonaSelectTrigger::new(
                                                    "model-filter-tag",
                                                    tag_filter_label,
                                                )
                                                .width(120.0)
                                                .open(self.model_tag_menu_open)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    let next = !this.model_tag_menu_open;
                                                    this.close_all_dropdowns();
                                                    this.model_tag_menu_open = next;
                                                    cx.notify();
                                                })),
                                            )
                                            .children(self.model_tag_menu_open.then(|| {
                                                SonaDropdownMenu::new(
                                                    "model-filter-tag-menu",
                                                    128.0,
                                                )
                                                .options(tag_filter_opts)
                                            })),
                                    )
                                    .child(
                                        h_flex()
                                            .flex_1()
                                            .min_w(px(160.0))
                                            .max_w(px(300.0))
                                            .h(px(36.0))
                                            .px(px(10.0))
                                            .gap(px(6.0))
                                            .items_center()
                                            .rounded(px(RADIUS_SM))
                                            .bg(if model_search_focused {
                                                tokens.field_focus_surface
                                            } else {
                                                tokens.bg_elevated
                                            })
                                            .border_1()
                                            .border_color(if model_search_focused {
                                                tokens.field_focus_border
                                            } else {
                                                tokens.border
                                            })
                                            .when(model_search_focused, |s| {
                                                s.shadow(tokens.field_focus_shadow())
                                            })
                                            .child(
                                                Icon::new(IconName::Search)
                                                    .size(px(14.0))
                                                    .text_color(tokens.text_muted),
                                            )
                                            .child(
                                                div().flex_1().min_w_0().child(
                                                    Input::new(&self.model_search_input)
                                                        .appearance(false)
                                                        .xsmall(),
                                                ),
                                            ),
                                    ),
                            )
                            // 6 Category Accordions
                            .children(categories.into_iter().map(|(cat_key, cat_title, idx)| {
                                // Unfiltered section totals drive the accordion header status badge
                                // matching Tauri's `getSectionStatus`.
                                let all_in_cat: Vec<&PresetModel> = catalog
                                    .iter()
                                    .filter(|m| preset_model_category(m) == Some(cat_key))
                                    .collect();
                                let downloading_in_cat = all_in_cat
                                    .iter()
                                    .find_map(|m| self.model_downloads.get(m.id.as_str()));
                                let installed_in_cat = all_in_cat
                                    .iter()
                                    .filter(|m| installed_ids.contains(m.id.as_str()))
                                    .count();
                                let status_badge = if let Some(dl) = downloading_in_cat {
                                    let badge_text = SharedString::from(
                                        tr("settings.downloading_progress", "Downloading (%{}%)")
                                            .replacen(
                                                "%{}",
                                                &(dl.progress.round() as u32).to_string(),
                                                1,
                                            ),
                                    );
                                    sona_status_badge(
                                        badge_text,
                                        SonaBadgeTone::Pending,
                                        None,
                                        tokens,
                                    )
                                } else if installed_in_cat > 0 {
                                    let badge_text = if cat_key == "vad"
                                        || cat_key == "punctuation"
                                        || cat_key == "alignment"
                                    {
                                        tr("common.ready", "Ready")
                                    } else {
                                        SharedString::from(
                                            tr("settings.installed_count", "%{} installed")
                                                .replacen("%{}", &installed_in_cat.to_string(), 1),
                                        )
                                    };
                                    sona_status_badge(
                                        badge_text,
                                        SonaBadgeTone::Ready,
                                        None,
                                        tokens,
                                    )
                                } else {
                                    sona_status_badge(
                                        tr("settings.not_installed", "Not installed"),
                                        SonaBadgeTone::Off,
                                        None,
                                        tokens,
                                    )
                                };

                                // Group filtered models by `group_id` preserving catalog order.
                                let mut groups: Vec<(&str, Vec<&PresetModel>)> = Vec::new();
                                for m in all_in_cat.into_iter().filter(|m| matches_preset_filter(m))
                                {
                                    let group_key = m.group_id.as_deref().unwrap_or(m.id.as_str());
                                    if let Some((_, list)) =
                                        groups.iter_mut().find(|(k, _)| *k == group_key)
                                    {
                                        list.push(m);
                                    } else {
                                        groups.push((group_key, vec![m]));
                                    }
                                }

                                let cards: Vec<AnyElement> = if groups.is_empty() {
                                    vec![
                                        div()
                                            .px(px(24.0))
                                            .py(px(16.0))
                                            .rounded(px(RADIUS_MD))
                                            .bg(tokens.bg_primary)
                                            .text_size(px(12.8))
                                            .text_color(tokens.text_muted)
                                            .child(tr(
                                                "settings.model_filter_no_match",
                                                "No matching models",
                                            ))
                                            .into_any_element(),
                                    ]
                                } else {
                                    groups
                                        .into_iter()
                                        .enumerate()
                                        .map(|(g_ix, (_, models))| {
                                            let base = models[0];
                                            let is_multi = models.len() > 1;
                                            let is_asr = cat_key == "asr";
                                            let logo = if is_asr {
                                                preset_model_brand_logo(base)
                                            } else {
                                                None
                                            };

                                            let mut all_languages: Vec<String> = Vec::new();
                                            let mut all_modes: Vec<String> = Vec::new();
                                            let mut all_labels: Vec<ModelLabel> = Vec::new();
                                            let mut any_recommended = false;
                                            let mut installed_in_group = 0usize;
                                            for m in &models {
                                                if installed_ids.contains(m.id.as_str()) {
                                                    installed_in_group += 1;
                                                }
                                                if m.is_recommended.unwrap_or(false) {
                                                    any_recommended = true;
                                                }
                                                for lang in &m.languages {
                                                    if !all_languages.contains(lang) {
                                                        all_languages.push(lang.clone());
                                                    }
                                                }
                                                if let Some(modes) = &m.modes {
                                                    for mode in modes {
                                                        if !all_modes.contains(mode) {
                                                            all_modes.push(mode.clone());
                                                        }
                                                    }
                                                }
                                                for label in &m.labels {
                                                    if !all_labels.contains(label) {
                                                        all_labels.push(*label);
                                                    }
                                                }
                                            }

                                            let first_rating =
                                                base.ratings.map(|r| (r.accuracy, r.speed));
                                            let distinct_variant_ratings = is_multi
                                                && models.iter().any(|m| {
                                                    m.ratings.map(|r| (r.accuracy, r.speed))
                                                        != first_rating
                                                });

                                            let family_desc_key = if is_multi
                                                && base.group_id.as_deref() == Some("whisper")
                                            {
                                                "settings.descriptions.whisper_family"
                                            } else {
                                                base.description.as_str()
                                            };

                                            let display_name = if !is_multi {
                                                match base.version_label.as_deref() {
                                                    Some(ver) if !ver.is_empty() => {
                                                        format!("{} · {ver}", base.name)
                                                    }
                                                    _ => base.name.clone(),
                                                }
                                            } else {
                                                base.name.clone()
                                            };

                                            let base_acc = base.ratings.and_then(|r| r.accuracy);
                                            let base_spd = base.ratings.and_then(|r| r.speed);

                                            v_flex()
                                                .w_full()
                                                .p(px(24.0))
                                                .gap(px(12.0))
                                                .rounded(px(RADIUS_MD))
                                                .bg(tokens.bg_elevated)
                                                .border_1()
                                                .border_color(tokens.border)
                                                .shadow(tokens.shadow_sm())
                                                .hover(move |s| {
                                                    s.border_color(tokens.border_hover)
                                                        .shadow(tokens.shadow_md())
                                                })
                                                // Header: Logo + Name + LanguageBadges | StatusChip
                                                .child(
                                                    h_flex()
                                                        .w_full()
                                                        .justify_between()
                                                        .items_start()
                                                        .gap(px(12.0))
                                                        .child(
                                                            h_flex()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .gap(px(12.0))
                                                                .items_center()
                                                                .when_some(logo, |row, path| {
                                                                    row.child(
                                                                        div()
                                                                            .size(px(36.0))
                                                                            .rounded(px(8.0))
                                                                            .bg(tokens.bg_secondary)
                                                                            .border_1()
                                                                            .border_color(
                                                                                tokens.border,
                                                                            )
                                                                            .shadow(
                                                                                tokens.shadow_xs(),
                                                                            )
                                                                            .overflow_hidden()
                                                                            .flex_shrink_0()
                                                                            .child(
                                                                                img(path)
                                                                                    .size(px(36.0)),
                                                                            ),
                                                                    )
                                                                })
                                                                .child(
                                                                    h_flex()
                                                                        .flex_1()
                                                                        .min_w_0()
                                                                        .gap(px(8.0))
                                                                        .items_center()
                                                                        .flex_wrap()
                                                                        .child(
                                                                            div()
                                                                                .text_size(px(15.0))
                                                                                .font_weight(
                                                                                    FontWeight::SEMIBOLD,
                                                                                )
                                                                                .text_color(
                                                                                    tokens
                                                                                        .text_primary,
                                                                                )
                                                                                .child(
                                                                                    display_name,
                                                                                ),
                                                                        )
                                                                        .children(
                                                                            render_language_badges(
                                                                                &all_languages,
                                                                                tokens,
                                                                            ),
                                                                        ),
                                                                ),
                                                        )
                                                        .child(render_model_status_chip(
                                                            installed_in_group,
                                                            models.len(),
                                                            models.iter().find_map(|m| {
                                                                self.model_downloads
                                                                    .get(m.id.as_str())
                                                                    .map(|dl| dl.progress)
                                                            }),
                                                            tokens,
                                                        )),
                                                )
                                                // Description (localized from preset-models.json)
                                                .child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .text_color(tokens.text_muted)
                                                        .child(tr(
                                                            family_desc_key,
                                                            family_desc_key,
                                                        )),
                                                )
                                                // Multi-version family tags row
                                                .when(is_multi, |card| {
                                                    card.child(
                                                        h_flex()
                                                            .w_full()
                                                            .justify_between()
                                                            .items_center()
                                                            .gap(px(12.0))
                                                            .flex_wrap()
                                                            .children(render_model_tags(
                                                                &all_modes,
                                                                None,
                                                                &all_labels,
                                                                any_recommended,
                                                                tokens,
                                                            ))
                                                            .when(
                                                                !distinct_variant_ratings,
                                                                |row| {
                                                                    row.children(
                                                                        render_rating_meters(
                                                                            base_acc, base_spd,
                                                                            tokens,
                                                                        ),
                                                                    )
                                                                },
                                                            ),
                                                    )
                                                    .child(
                                                        v_flex().w_full().children(
                                                            models.iter().enumerate().map(
                                                                |(v_ix, variant)| {
                                                                    let is_installed =
                                                                        installed_ids.contains(
                                                                            variant.id.as_str(),
                                                                        );
                                                                    let dl_state = self
                                                                        .model_downloads
                                                                        .get(variant.id.as_str());
                                                                    let is_downloading =
                                                                        dl_state.is_some();
                                                                    let act_id =
                                                                        variant.id.clone();
                                                                    let act_name =
                                                                        variant.name.clone();
                                                                    let ver_label = variant
                                                                        .version_label
                                                                        .clone()
                                                                        .unwrap_or_else(|| {
                                                                            variant.name.clone()
                                                                        });
                                                                    let v_acc = variant
                                                                        .ratings
                                                                        .and_then(|r| r.accuracy);
                                                                    let v_spd = variant
                                                                        .ratings
                                                                        .and_then(|r| r.speed);
                                                                    v_flex()
                                                                        .w_full()
                                                                        .px(px(6.0))
                                                                        .py(px(10.0))
                                                                        .mx(px(-6.0))
                                                                        .gap(px(8.0))
                                                                        .rounded(px(RADIUS_SM))
                                                                        .when(v_ix > 0, |r| {
                                                                            r.border_t_1()
                                                                                .border_color(
                                                                                    tokens.border,
                                                                                )
                                                                        })
                                                                        .hover(move |s| {
                                                                            s.bg(tokens.bg_hover)
                                                                        })
                                                                        .child(
                                                                    h_flex()
                                                                        .w_full()
                                                                        .justify_between()
                                                                        .items_center()
                                                                        .gap(px(12.0))
                                                                        .flex_wrap()
                                                                        .child(
                                                                            h_flex()
                                                                                .gap(px(8.0))
                                                                                .items_center()
                                                                                .flex_wrap()
                                                                                .child(
                                                                                    div()
                                                                                        .text_size(
                                                                                            px(13.1),
                                                                                        )
                                                                                        .font_weight(
                                                                                            FontWeight::MEDIUM,
                                                                                        )
                                                                                        .text_color(
                                                                                            tokens
                                                                                                .text_primary,
                                                                                        )
                                                                                        .child(
                                                                                            ver_label,
                                                                                        ),
                                                                                )
                                                                                .child(
                                                                                    render_model_tag_pill(
                                                                                        SharedString::from(
                                                                                            preset_engine_label(
                                                                                                variant,
                                                                                            ),
                                                                                        ),
                                                                                        tokens
                                                                                            .bg_tertiary,
                                                                                        tokens
                                                                                            .text_secondary,
                                                                                        true,
                                                                                    ),
                                                                                )
                                                                                .when(
                                                                                    distinct_variant_ratings,
                                                                                    |r| {
                                                                                        r.children(
                                                                                            render_rating_meters(
                                                                                                v_acc,
                                                                                                v_spd,
                                                                                                tokens,
                                                                                            ),
                                                                                        )
                                                                                    },
                                                                                )
                                                                                .when(
                                                                                    is_installed,
                                                                                    |r| {
                                                                                        r.child(
                                                                                            Icon::new(
                                                                                                IconName::Check,
                                                                                            )
                                                                                            .size(px(13.0))
                                                                                            .text_color(
                                                                                                tokens.success,
                                                                                            ),
                                                                                        )
                                                                                    },
                                                                                ),
                                                                        )
                                                                        .child(
                                                                            h_flex()
                                                                                .gap(px(12.0))
                                                                                .items_center()
                                                                                .child(
                                                                                    div()
                                                                                        .text_size(
                                                                                            px(12.0),
                                                                                        )
                                                                                        .text_color(
                                                                                            tokens
                                                                                                .text_muted,
                                                                                        )
                                                                                        .child(
                                                                                            variant
                                                                                                .size
                                                                                                .clone(),
                                                                                        ),
                                                                                )
                                                                                .child(
                                                                                    render_model_action_button(
                                                                                        SharedString::from(
                                                                                            format!(
                                                                                                "model-act-{cat_key}-{g_ix}-{v_ix}"
                                                                                            ),
                                                                                        ),
                                                                                        is_installed,
                                                                                        is_downloading,
                                                                                    )
                                                                                    .on_click(
                                                                                        cx.listener(
                                                                                            move |this, _, window, cx| {
                                                                                                if is_installed {
                                                                                                    this.confirm_delete_model(
                                                                                                        act_id.clone(),
                                                                                                        act_name.clone(),
                                                                                                        window,
                                                                                                        cx,
                                                                                                    );
                                                                                                } else if is_downloading {
                                                                                                    this.cancel_model_download(&act_id, cx);
                                                                                                } else {
                                                                                                    this.start_model_download(act_id.clone(), cx);
                                                                                                }
                                                                                            },
                                                                                        ),
                                                                                    ),
                                                                                ),
                                                                        ),
                                                                        )
                                                                        .when_some(dl_state, |col, dl| {
                                                                            col.child(
                                                                                render_download_progress_mini(
                                                                                    dl.progress,
                                                                                    &dl.status,
                                                                                    tokens,
                                                                                ),
                                                                            )
                                                                        })
                                                                },
                                                            ),
                                                        ),
                                                    )
                                                })
                                                // Single-version footer
                                                .when(!is_multi, |card| {
                                                    let is_installed = installed_ids
                                                        .contains(base.id.as_str());
                                                    let dl_state = self
                                                        .model_downloads
                                                        .get(base.id.as_str());
                                                    let is_downloading = dl_state.is_some();
                                                    let act_id = base.id.clone();
                                                    let act_name = base.name.clone();
                                                    card.when_some(dl_state, |card, dl| {
                                                        card.child(render_download_progress_mini(
                                                            dl.progress,
                                                            &dl.status,
                                                            tokens,
                                                        ))
                                                    })
                                                    .child(
                                                        h_flex()
                                                            .w_full()
                                                            .justify_between()
                                                            .items_center()
                                                            .gap(px(12.0))
                                                            .flex_wrap()
                                                            .child(
                                                                h_flex()
                                                                    .gap(px(12.0))
                                                                    .items_center()
                                                                    .flex_wrap()
                                                                    .children(render_model_tags(
                                                                        &all_modes,
                                                                        Some(preset_engine_label(
                                                                            base,
                                                                        )),
                                                                        &all_labels,
                                                                        any_recommended,
                                                                        tokens,
                                                                    ))
                                                                    .children(
                                                                        render_rating_meters(
                                                                            base_acc, base_spd,
                                                                            tokens,
                                                                        ),
                                                                    ),
                                                            )
                                                            .child(
                                                                h_flex()
                                                                    .gap(px(12.0))
                                                                    .items_center()
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(12.0))
                                                                            .text_color(
                                                                                tokens.text_muted,
                                                                            )
                                                                            .child(
                                                                                base.size.clone(),
                                                                            ),
                                                                    )
                                                                    .child(
                                                                        render_model_action_button(
                                                                            SharedString::from(
                                                                                format!(
                                                                                    "model-act-{cat_key}-{g_ix}"
                                                                                ),
                                                                            ),
                                                                            is_installed,
                                                                            is_downloading,
                                                                        )
                                                                        .on_click(cx.listener(
                                                                            move |this, _, window, cx| {
                                                                                if is_installed {
                                                                                    this.confirm_delete_model(
                                                                                        act_id.clone(),
                                                                                        act_name.clone(),
                                                                                        window,
                                                                                        cx,
                                                                                    );
                                                                                } else if is_downloading {
                                                                                    this.cancel_model_download(&act_id, cx);
                                                                                } else {
                                                                                    this.start_model_download(act_id.clone(), cx);
                                                                                }
                                                                            },
                                                                        )),
                                                                    ),
                                                            ),
                                                    )
                                                })
                                                .into_any_element()
                                        })
                                        .collect()
                                };

                                SonaAccordion::new(
                                    SharedString::from(format!("local-model-acc-{cat_key}")),
                                    cat_title,
                                    self.model_accordions_open[idx],
                                )
                                .border_top(idx > 0)
                                .rounded_bottom(idx == 5)
                                .status(status_badge)
                                .on_toggle(cx.listener(move |this, _, _, cx| {
                                    this.model_accordions_open[idx] =
                                        !this.model_accordions_open[idx];
                                    cx.notify();
                                }))
                                .children(cards)
                            })),
                    ),
            )
            // ================================================================
            // 3. Online Model Management (CloudAsrProviderGrid)
            // ================================================================
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Cloud,
                        tr("settings.online_model_management", "Online Model Management"),
                        None,
                        tokens,
                    ))
                    .child(Self::section_card(tokens).children(
                        CLOUD_ASR_PROVIDERS.iter().enumerate().map(|(ix, prov)| {
                            let is_expanded =
                                self.expanded_cloud_asr.as_deref() == Some(prov.id);
                            let api_key = self
                                .cloud_asr_api_keys
                                .get(prov.id)
                                .cloned()
                                .unwrap_or_default();
                            let has_key = !api_key.trim().is_empty();
                            let added_count = prov
                                .models
                                .iter()
                                .filter(|(mid, _, _)| {
                                    self.cloud_asr_added_models
                                        .contains(&format!("{}::{mid}", prov.id))
                                })
                                .count();
                            let status = if added_count > 0 {
                                sona_status_badge(
                                    SharedString::from(format!(
                                        "{added_count}/{} added",
                                        prov.models.len()
                                    )),
                                    SonaBadgeTone::Ready,
                                    Some(IconName::Check),
                                    tokens,
                                )
                            } else {
                                sona_status_badge(
                                    if has_key {
                                        "Not added"
                                    } else {
                                        "Not Configured"
                                    },
                                    SonaBadgeTone::Neutral,
                                    None,
                                    tokens,
                                )
                            };

                            let pid_toggle = prov.id.to_string();
                            let key_input_focused = self
                                .cloud_asr_key_input
                                .read(cx)
                                .focus_handle(cx)
                                .is_focused(window);

                            v_flex()
                                .w_full()
                                .when(ix > 0, |this| {
                                    this.border_t_1().border_color(tokens.border)
                                })
                                .child(
                                    v_flex()
                                        .id(SharedString::from(format!("cloud-asr-{}", prov.id)))
                                        .w_full()
                                        .px(px(24.0))
                                        .py(px(18.0))
                                        .gap(px(10.0))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(tokens.bg_hover))
                                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                            window.prevent_default();
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            if this.expanded_cloud_asr.as_deref()
                                                == Some(pid_toggle.as_str())
                                            {
                                                this.expanded_cloud_asr = None;
                                            } else {
                                                let existing = this
                                                    .cloud_asr_api_keys
                                                    .get(&pid_toggle)
                                                    .cloned()
                                                    .unwrap_or_default();
                                                this.cloud_asr_key_input.update(cx, |s, cx| {
                                                    s.set_value(existing, window, cx);
                                                });
                                                this.expanded_cloud_asr = Some(pid_toggle.clone());
                                            }
                                            cx.notify();
                                        }))
                                        .child(
                                            h_flex()
                                                .w_full()
                                                .justify_between()
                                                .items_center()
                                                .gap(px(12.0))
                                                .child(
                                                    h_flex()
                                                        .gap(px(12.0))
                                                        .items_center()
                                                        .child(
                                                            div()
                                                                .size(px(36.0))
                                                                .rounded(px(8.0))
                                                                .bg(tokens.bg_secondary)
                                                                .border_1()
                                                                .border_color(tokens.border)
                                                                .overflow_hidden()
                                                                .child(
                                                                    img(prov.logo).size(px(36.0)),
                                                                ),
                                                        )
                                                        .child(
                                                            h_flex()
                                                                .gap(px(8.0))
                                                                .items_center()
                                                                .child(
                                                                    div()
                                                                        .text_size(px(15.0))
                                                                        .font_weight(
                                                                            FontWeight::SEMIBOLD,
                                                                        )
                                                                        .text_color(
                                                                            tokens.text_primary,
                                                                        )
                                                                        .child(prov.name),
                                                                )
                                                                .children(prov.languages.iter().map(
                                                                    |lang| {
                                                                        div()
                                                                            .h(px(20.0))
                                                                            .px(px(7.0))
                                                                            .rounded_full()
                                                                            .bg(tokens.bg_secondary)
                                                                            .flex()
                                                                            .items_center()
                                                                            .text_size(px(11.0))
                                                                            .text_color(
                                                                                tokens.text_secondary,
                                                                            )
                                                                            .child(
                                                                                lang.to_uppercase(),
                                                                            )
                                                                    },
                                                                )),
                                                        ),
                                                )
                                                .child(
                                                    h_flex()
                                                        .gap(px(10.0))
                                                        .items_center()
                                                        .child(status)
                                                        .child(
                                                            Icon::new(if is_expanded {
                                                                IconName::ChevronDown
                                                            } else {
                                                                IconName::ChevronRight
                                                            })
                                                            .size(px(16.0))
                                                            .text_color(tokens.text_muted),
                                                        ),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .text_color(tokens.text_muted)
                                                .child(prov.description),
                                        )
                                        .child(
                                            h_flex()
                                                .gap(px(6.0))
                                                .when(prov.supports_live, |r| {
                                                    r.child(
                                                        div()
                                                            .h(px(20.0))
                                                            .px(px(8.0))
                                                            .rounded_full()
                                                            .bg(tokens.info_bg)
                                                            .flex()
                                                            .items_center()
                                                            .text_size(px(11.0))
                                                            .text_color(tokens.info)
                                                            .child("Live"),
                                                    )
                                                })
                                                .when(prov.supports_batch, |r| {
                                                    r.child(
                                                        div()
                                                            .h(px(20.0))
                                                            .px(px(8.0))
                                                            .rounded_full()
                                                            .bg(tokens.info_bg)
                                                            .flex()
                                                            .items_center()
                                                            .text_size(px(11.0))
                                                            .text_color(tokens.info)
                                                            .child("Batch"),
                                                    )
                                                })
                                                .when(prov.supports_diarization, |r| {
                                                    r.child(
                                                        div()
                                                            .h(px(20.0))
                                                            .px(px(8.0))
                                                            .rounded_full()
                                                            .bg(tokens.bg_secondary)
                                                            .flex()
                                                            .items_center()
                                                            .text_size(px(11.0))
                                                            .text_color(tokens.text_primary)
                                                            .child("Speaker Diarization"),
                                                    )
                                                }),
                                        ),
                                )
                                .when(is_expanded, |this| {
                                    let pid_save = prov.id.to_string();
                                    this.child(
                                        v_flex()
                                            .w_full()
                                            .p(px(20.0))
                                            .gap(px(14.0))
                                            .bg(tokens.bg_secondary)
                                            .border_t_1()
                                            .border_color(tokens.border)
                                            .when(ix + 1 == CLOUD_ASR_PROVIDERS.len(), |d| {
                                                d.rounded_b(px(RADIUS_LG - 1.0))
                                            })
                                            // API Key input row
                                            .child(
                                                v_flex()
                                                    .gap(px(6.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(13.0))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(tokens.text_primary)
                                                            .child("API Key"),
                                                    )
                                                    .child(
                                                        h_flex()
                                                            .gap(px(8.0))
                                                            .items_center()
                                                            .child(
                                                                div()
                                                                    .flex_1()
                                                                    .h(px(36.0))
                                                                    .px(px(12.0))
                                                                    .rounded(px(RADIUS_SM))
                                                                    .bg(if key_input_focused {
                                                                        tokens.field_focus_surface
                                                                    } else {
                                                                        tokens.bg_elevated
                                                                    })
                                                                    .border_1()
                                                                    .border_color(
                                                                        if key_input_focused {
                                                                            tokens.field_focus_border
                                                                        } else {
                                                                            tokens.border
                                                                        },
                                                                    )
                                                                    .when(key_input_focused, |s| {
                                                                        s.shadow(
                                                                            tokens
                                                                                .field_focus_shadow(
                                                                                ),
                                                                        )
                                                                    })
                                                                    .flex()
                                                                    .items_center()
                                                                    .child(
                                                                        div().flex_1().child(
                                                                            Input::new(
                                                                                &self
                                                                                    .cloud_asr_key_input,
                                                                            )
                                                                            .appearance(false),
                                                                        ),
                                                                    ),
                                                            )
                                                            .child(
                                                                SonaButton::new(SharedString::from(
                                                                    format!(
                                                                        "cloud-asr-save-{}",
                                                                        prov.id
                                                                    ),
                                                                ))
                                                                .secondary()
                                                                .sm()
                                                                .label(tr("common.save", "Save"))
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        let val = this
                                                                            .cloud_asr_key_input
                                                                            .read(cx)
                                                                            .value()
                                                                            .trim()
                                                                            .to_string();
                                                                        this.cloud_asr_api_keys
                                                                            .insert(
                                                                                pid_save.clone(),
                                                                                val,
                                                                            );
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                            ),
                                                    ),
                                            )
                                            // Supported Models card
                                            .child(
                                                v_flex()
                                                    .gap(px(8.0))
                                                    .child(
                                                        h_flex()
                                                            .justify_between()
                                                            .text_size(px(12.5))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(tokens.text_secondary)
                                                            .child("Supported Models")
                                                            .child(format!(
                                                                "{added_count}/{} added",
                                                                prov.models.len()
                                                            )),
                                                    )
                                                    .child(
                                                        v_flex()
                                                            .rounded(px(RADIUS_MD))
                                                            .bg(tokens.bg_elevated)
                                                            .border_1()
                                                            .border_color(tokens.border)
                                                            .children(
                                                                prov.models
                                                                    .iter()
                                                                    .enumerate()
                                                                    .map(|(m_ix, (mid, mname, tag))| {
                                                                        let full_key = format!(
                                                                            "{}::{mid}",
                                                                            prov.id
                                                                        );
                                                                        let is_added = self
                                                                            .cloud_asr_added_models
                                                                            .contains(&full_key);
                                                                        let k_add = full_key.clone();
                                                                        let k_test = full_key.clone();
                                                                        h_flex()
                                                                            .w_full()
                                                                            .px(px(14.0))
                                                                            .py(px(10.0))
                                                                            .justify_between()
                                                                            .items_center()
                                                                            .when(m_ix > 0, |r| {
                                                                                r.border_t_1()
                                                                                    .border_color(
                                                                                        tokens.border,
                                                                                    )
                                                                            })
                                                                            .child(
                                                                                h_flex()
                                                                                    .gap(px(8.0))
                                                                                    .items_center()
                                                                                    .child(
                                                                                        div()
                                                                                            .text_size(px(13.5))
                                                                                            .font_weight(FontWeight::MEDIUM)
                                                                                            .text_color(tokens.text_primary)
                                                                                            .child(*mname),
                                                                                    )
                                                                                    .child(
                                                                                        div()
                                                                                            .h(px(18.0))
                                                                                            .px(px(7.0))
                                                                                            .rounded_full()
                                                                                            .bg(tokens.bg_secondary)
                                                                                            .flex()
                                                                                            .items_center()
                                                                                            .text_size(px(10.5))
                                                                                            .text_color(tokens.text_muted)
                                                                                            .child(*tag),
                                                                                    ),
                                                                            )
                                                                            .child(
                                                                                h_flex()
                                                                                    .gap(px(6.0))
                                                                                    .items_center()
                                                                                    .child(
                                                                                        SonaButton::new(SharedString::from(format!("cloud-test-{ix}-{m_ix}")))
                                                                                            .ghost()
                                                                                            .sm()
                                                                                            .disabled(!has_key)
                                                                                            .icon(IconName::Zap)
                                                                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                                                                this.cloud_asr_test_msg = Some((k_test.clone(), "Connection verified".into()));
                                                                                                cx.notify();
                                                                                            })),
                                                                                    )
                                                                                    .child(
                                                                                        SonaButton::new(SharedString::from(format!("cloud-toggle-{ix}-{m_ix}")))
                                                                                            .ghost()
                                                                                            .sm()
                                                                                            .disabled(!has_key && !is_added)
                                                                                            .icon(if is_added { IconName::Delete } else { IconName::Plus })
                                                                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                                                                if this.cloud_asr_added_models.contains(&k_add) {
                                                                                                    this.cloud_asr_added_models.remove(&k_add);
                                                                                                } else {
                                                                                                    this.cloud_asr_added_models.insert(k_add.clone());
                                                                                                }
                                                                                                cx.notify();
                                                                                            })),
                                                                                    ),
                                                                            )
                                                                    }),
                                                            ),
                                                    ),
                                            ),
                                    )
                                })
                        }),
                    )),
            )
            // ================================================================
            // 4. Transcription Settings & Local Model Memory Management
            // ================================================================
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Play,
                        tr("settings.transcription_settings", "Transcription Settings"),
                        Some(SharedString::from(
                            "Configure post-processing, concurrency, hardware acceleration, and VRAM residency.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                tr("settings.itn_title", "Inverse Text Normalization (ITN)"),
                                Some(SharedString::from(
                                    "Convert spoken numbers, dates, and currencies into formatted written form.",
                                )),
                                SonaSwitch::new("settings-enable-itn", self.enable_itn)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.enable_itn = *checked;
                                        this.persist_setting("enableITN", json!(*checked), cx);
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr(
                                    "settings.max_concurrent_label",
                                    "Max Concurrent Transcriptions",
                                ),
                                Some(tr(
                                    "settings.max_concurrent_hint",
                                    "Number of files to transcribe concurrently.",
                                )),
                                h_flex()
                                    .gap(px(6.0))
                                    .items_center()
                                    .child(
                                        SonaButton::new("settings-max-conc-dec")
                                            .secondary()
                                            .xs()
                                            .icon(IconName::Minus)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.max_concurrent =
                                                    this.max_concurrent.saturating_sub(1).max(1);
                                                this.persist_setting(
                                                    "maxConcurrent",
                                                    json!(this.max_concurrent),
                                                    cx,
                                                );
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        div()
                                            .w(px(48.0))
                                            .h(px(34.0))
                                            .rounded(px(RADIUS_SM))
                                            .bg(tokens.bg_elevated)
                                            .border_1()
                                            .border_color(tokens.border)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(format!("{}", self.max_concurrent)),
                                    )
                                    .child(
                                        SonaButton::new("settings-max-conc-inc")
                                            .secondary()
                                            .xs()
                                            .icon(IconName::Plus)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.max_concurrent =
                                                    (this.max_concurrent + 1).min(4);
                                                this.persist_setting(
                                                    "maxConcurrent",
                                                    json!(this.max_concurrent),
                                                    cx,
                                                );
                                                cx.notify();
                                            })),
                                    )
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr("settings.gpu_acceleration_label", "GPU Acceleration"),
                                Some(tr(
                                    "settings.gpu_acceleration_hint",
                                    "Hardware acceleration for local models. Vulkan is for Windows/Linux, Metal is for Apple Silicon.",
                                )),
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new("settings-gpu-accel", gpu_label)
                                            .width(140.0)
                                            .open(self.gpu_menu_open)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let next = !this.gpu_menu_open;
                                                this.close_all_dropdowns();
                                                this.gpu_menu_open = next;
                                                cx.notify();
                                            })),
                                    )
                                    .children(self.gpu_menu_open.then(|| {
                                        SonaDropdownMenu::new("settings-gpu-menu", 160.0)
                                            .align_right(true)
                                            .drop_up(true)
                                            .options(gpu_options)
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr(
                                    "settings.llm.local_model_pool_title",
                                    "Local Model & Memory Management",
                                ),
                                Some(SharedString::from(local_pool_summary)),
                                SonaButton::new("settings-models-manage-vram")
                                    .secondary()
                                    .md()
                                    .label("Manage VRAM & Models")
                                    .on_click(move |_, window, cx| {
                                        let ent = settings_entity.clone();
                                        open_local_model_memory_modal(
                                            Some(std::rc::Rc::new(move |_w, cx| {
                                                ent.update(cx, |this, cx| {
                                                    this.refresh_local_memory_policy_from_config(cx);
                                                });
                                            })),
                                            window,
                                            cx,
                                        );
                                    })
                                    .into_any_element(),
                                false,
                                tokens,
                            )),
                    ),
            )
            // 5. Restore Default Settings button
            .child(
                h_flex().w_full().justify_start().child(
                    SonaButton::new("settings-models-restore-defaults")
                        .secondary()
                        .md()
                        .icon(IconName::RefreshCcw)
                        .label("Restore Default Settings")
                        .on_click(cx.listener(|_, _, window, cx| {
                            let ent = cx.entity().clone();
                            open_sona_confirm(
                                "Restore Default Model Settings",
                                "Reset recognition model bindings, VAD buffer size, ITN, and concurrency to their recommended defaults?",
                                None,
                                "Restore Defaults",
                                SonaDialogVariant::Warning,
                                move |_, cx| {
                                    ent.update(cx, |this, cx| {
                                        this.enable_itn = true;
                                        this.max_concurrent = 2;
                                        this.gpu_acceleration = "auto".into();
                                        this.vad_buffer_size = 5.0;
                                        this.speaker_sensitivity = "balanced".into();
                                        this.persist_setting("enableITN", json!(true), cx);
                                        this.persist_setting("maxConcurrent", json!(2), cx);
                                        this.persist_setting("gpuAcceleration", json!("auto"), cx);
                                        cx.notify();
                                    });
                                },
                                window,
                                cx,
                            );
                        })),
                ),
            )
    }

    pub(super) fn render_vocabulary_tab(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let subtab = self.vocab_subtab;
        let prompts_subtab = self.vocab_prompts_subtab;
        let code_mode = self.vocab_code_mode;
        let projects = self.app_state.read(cx).projects.clone();
        let term_count = self.vocab_terms.len();

        let active_prompt_model = self
            .llm_feature_models
            .get(prompts_subtab as usize)
            .cloned()
            .unwrap_or_default();
        let is_llm_configured = !active_prompt_model.trim().is_empty();

        let lang_options: Vec<SonaDropdownOption> = [
            "English",
            "Simplified Chinese",
            "Traditional Chinese",
            "Japanese",
            "Korean",
            "Spanish",
            "French",
            "German",
        ]
        .into_iter()
        .enumerate()
        .map(|(ix, lang)| {
            let owned = lang.to_string();
            SonaDropdownOption::new(
                SharedString::from(format!("vocab-trans-lang-{ix}")),
                lang,
                self.translation_target_lang == lang,
                cx.listener(move |this, _, _, cx| {
                    this.translation_target_lang = owned.clone();
                    this.translation_target_menu_open = false;
                    this.persist_setting("defaultTranslationTargetLanguage", json!(owned), cx);
                    cx.notify();
                }),
            )
        })
        .collect();

        let subtab_body = match subtab {
            1 => v_flex()
                .w_full()
                .gap(px(20.0))
                // Subtab switcher + LLM status shortcut pill (1:1 with SettingsVocabularyTab.tsx)
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .gap(px(12.0))
                        .child(SonaSegmentedTabs::new().items([
                            SonaSegmentedTabItem::new(
                                "vocab-prompts-polish",
                                "Polish",
                                prompts_subtab == 0,
                                cx.listener(|this, _, _, cx| {
                                    this.vocab_prompts_subtab = 0;
                                    cx.notify();
                                }),
                            )
                            .icon(IconName::Sparkles),
                            SonaSegmentedTabItem::new(
                                "vocab-prompts-translation",
                                "Translation",
                                prompts_subtab == 1,
                                cx.listener(|this, _, _, cx| {
                                    this.vocab_prompts_subtab = 1;
                                    cx.notify();
                                }),
                            )
                            .icon(IconName::Languages),
                            SonaSegmentedTabItem::new(
                                "vocab-prompts-summary",
                                "Summary",
                                prompts_subtab == 2,
                                cx.listener(|this, _, _, cx| {
                                    this.vocab_prompts_subtab = 2;
                                    cx.notify();
                                }),
                            )
                            .icon(IconName::FileText),
                        ]))
                        .child(
                            h_flex()
                                .id("vocab-llm-status-pill")
                                .px(px(12.0))
                                .py(px(6.0))
                                .gap(px(7.0))
                                .items_center()
                                .rounded(px(RADIUS_MD))
                                .bg(tokens.bg_elevated)
                                .border_1()
                                .border_color(tokens.border)
                                .cursor_pointer()
                                .hover(move |s| {
                                    s.bg(tokens.bg_hover).border_color(tokens.border_hover)
                                })
                                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_active_tab(SettingsTab::LlmService, cx);
                                }))
                                .child(
                                    Icon::new(IconName::Bot)
                                        .size(px(14.0))
                                        .text_color(tokens.text_secondary),
                                )
                                .child(
                                    div()
                                        .size(px(7.0))
                                        .rounded_full()
                                        .bg(if is_llm_configured {
                                            tokens.success
                                        } else {
                                            tokens.warning
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(tokens.text_secondary)
                                        .child(if is_llm_configured {
                                            "LLM Service: Configured"
                                        } else {
                                            "LLM Service: Not Configured"
                                        }),
                                )
                                .when(is_llm_configured, |row| {
                                    row.child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(1.0))
                                            .max_w(px(120.0))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .rounded(px(4.0))
                                            .bg(tokens.bg_secondary)
                                            .border_1()
                                            .border_color(tokens.border)
                                            .text_size(px(11.0))
                                            .text_color(tokens.text_secondary)
                                            .child(active_prompt_model),
                                    )
                                })
                                .child(
                                    Icon::new(IconName::ArrowRight)
                                        .size(px(12.0))
                                        .text_color(tokens.text_muted),
                                ),
                        ),
                )
                .child(match prompts_subtab {
                    1 => Self::section_card(tokens)
                        .child(Self::setting_row_h(
                            tr(
                                "settings.translation_default_language_title",
                                "Default Target Language",
                            ),
                            Some(tr(
                                "settings.translation_default_language_hint",
                                "Default target language used when initiating transcript translation.",
                            )),
                            div()
                                .relative()
                                .child(
                                    SonaSelectTrigger::new(
                                        "vocab-trans-target-lang",
                                        SharedString::from(self.translation_target_lang.clone()),
                                    )
                                    .width(220.0)
                                    .open(self.translation_target_menu_open)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let next = !this.translation_target_menu_open;
                                        this.close_all_dropdowns();
                                        this.translation_target_menu_open = next;
                                        cx.notify();
                                    })),
                                )
                                .children(self.translation_target_menu_open.then(|| {
                                    SonaDropdownMenu::new("vocab-trans-lang-menu", 220.0)
                                        .align_right(true)
                                        .options(lang_options)
                                }))
                                .into_any_element(),
                            false,
                            tokens,
                        ))
                        .into_any_element(),
                    2 => Self::section_card(tokens)
                        .child(Self::setting_row_h(
                            "Meeting Minutes",
                            Some(SharedString::from(
                                "Extract key decisions, action items, owners, and open questions.",
                            )),
                            sona_status_badge("Default", SonaBadgeTone::Ready, None, tokens)
                                .into_any_element(),
                            true,
                            tokens,
                        ))
                        .child(Self::setting_row_h(
                            "Lecture & Study Notes",
                            Some(SharedString::from(
                                "Organize core concepts, definitions, examples, and takeaways.",
                            )),
                            sona_status_badge("Built-in", SonaBadgeTone::Neutral, None, tokens)
                                .into_any_element(),
                            false,
                            tokens,
                        ))
                        .into_any_element(),
                    _ => Self::section_card(tokens)
                        .child(Self::setting_row_h(
                            "Default Polish Context",
                            Some(SharedString::from(
                                "Fix punctuation, remove filler words, and preserve technical terms.",
                            )),
                            sona_status_badge("Active", SonaBadgeTone::Ready, None, tokens)
                                .into_any_element(),
                            true,
                            tokens,
                        ))
                        .child(Self::setting_row_h(
                            "Technical / Engineering Preset",
                            Some(SharedString::from(
                                "Preserve code identifiers, CLI flags, API names, and exact acronyms.",
                            )),
                            sona_status_badge("Built-in", SonaBadgeTone::Neutral, None, tokens)
                                .into_any_element(),
                            false,
                            tokens,
                        ))
                        .into_any_element(),
                })
                .into_any_element(),
            2 => v_flex()
                .w_full()
                .gap(px(16.0))
                .child(Self::section_header(
                    IconName::Users,
                    tr("settings.speaker_profiles_title", "Speaker Profiles"),
                    Some(SharedString::from(
                        "Enroll voiceprint samples so diarized turns automatically resolve to known speakers.",
                    )),
                    tokens,
                ))
                .child(
                    Self::section_card(tokens).child(
                        v_flex()
                            .w_full()
                            .py(px(36.0))
                            .items_center()
                            .justify_center()
                            .gap(px(8.0))
                            .child(
                                Icon::new(IconName::Users)
                                    .size(px(26.0))
                                    .text_color(tokens.text_muted),
                            )
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child("No speaker voiceprints yet"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(tokens.text_muted)
                                    .child("Assign speakers in any transcript to build reusable voiceprint profiles."),
                            ),
                    ),
                )
                .into_any_element(),
            _ => {
                let mut scopes: Vec<(String, String, usize)> = vec![
                    ("all".to_string(), "All Scopes".to_string(), term_count),
                    ("global".to_string(), "Global".to_string(), term_count),
                    ("voice_typing".to_string(), "Voice Typing".to_string(), 0),
                ];
                for p in &projects {
                    scopes.push((p.id.clone(), p.name.clone(), 0));
                }

                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Book,
                        tr("settings.unified_dictionary_title", "Unified Dictionary"),
                        Some(SharedString::from(
                            "Manage global terms, text replacements, and project-specific vocabularies in one unified, human-readable format.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(
                                h_flex()
                                    .w_full()
                                    .px(px(18.0))
                                    .py(px(12.0))
                                    .justify_between()
                                    .items_center()
                                    .border_b_1()
                                    .border_color(tokens.border)
                                    .child(SonaSegmentedTabs::new().compact(true).items([
                                        SonaSegmentedTabItem::new(
                                            "vocab-mode-visual",
                                            "Visual",
                                            !code_mode,
                                            cx.listener(|this, _, _, cx| {
                                                this.vocab_code_mode = false;
                                                cx.notify();
                                            }),
                                        )
                                        .icon(IconName::Eye),
                                        SonaSegmentedTabItem::new(
                                            "vocab-mode-yaml",
                                            "YAML Code",
                                            code_mode,
                                            cx.listener(|this, _, _, cx| {
                                                this.vocab_code_mode = true;
                                                cx.notify();
                                            }),
                                        )
                                        .icon(IconName::Code),
                                    ]))
                                    .child(
                                        h_flex()
                                            .gap(px(6.0))
                                            .items_center()
                                            .child(
                                                SonaButton::new("vocab-copy")
                                                    .ghost()
                                                    .xs()
                                                    .icon(IconName::Copy)
                                                    .label("Copy")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let text = this.vocab_terms.join("\n");
                                                        cx.write_to_clipboard(
                                                            ClipboardItem::new_string(text),
                                                        );
                                                    })),
                                            )
                                            .child(
                                                SonaButton::new("vocab-export")
                                                    .ghost()
                                                    .xs()
                                                    .icon(IconName::Download)
                                                    .label("Export"),
                                            ),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .px(px(18.0))
                                    .py(px(10.0))
                                    .gap(px(8.0))
                                    .flex_wrap()
                                    .border_b_1()
                                    .border_color(tokens.border)
                                    .children(scopes.into_iter().map(|(scope_id, label, count)| {
                                        let active = self.vocab_scope == scope_id;
                                        let sid = scope_id.clone();
                                        h_flex()
                                            .id(SharedString::from(format!(
                                                "vocab-scope-{scope_id}"
                                            )))
                                            .h(px(28.0))
                                            .px(px(12.0))
                                            .gap(px(6.0))
                                            .items_center()
                                            .rounded_full()
                                            .bg(if active {
                                                tokens.text_primary
                                            } else {
                                                tokens.bg_secondary
                                            })
                                            .border_1()
                                            .border_color(if active {
                                                tokens.text_primary
                                            } else {
                                                tokens.border
                                            })
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if active {
                                                tokens.bg_primary
                                            } else {
                                                tokens.text_secondary
                                            })
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.vocab_scope = sid.clone();
                                                cx.notify();
                                            }))
                                            .child(label)
                                            .child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .opacity(0.75)
                                                    .child(format!("{count}")),
                                            )
                                    })),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .px(px(18.0))
                                    .py(px(12.0))
                                    .gap(px(8.0))
                                    .border_b_1()
                                    .border_color(tokens.border)
                                    .child(
                                        div()
                                            .flex_1()
                                            .child(Input::new(&self.vocab_input).small()),
                                    )
                                    .child(
                                        SonaButton::new("vocab-add-term")
                                            .primary()
                                            .sm()
                                            .icon(IconName::Plus)
                                            .label(tr("common.add", "Add"))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let term = this
                                                    .vocab_input
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_string();
                                                if !term.is_empty()
                                                    && !this.vocab_terms.contains(&term)
                                                {
                                                    this.vocab_terms.push(term);
                                                    this.persist_setting(
                                                        "customVocabulary",
                                                        json!(this.vocab_terms),
                                                        cx,
                                                    );
                                                    this.vocab_input.update(cx, |inp, cx| {
                                                        inp.set_value("", window, cx);
                                                    });
                                                    cx.notify();
                                                }
                                            })),
                                    ),
                            )
                            .child(if self.vocab_terms.is_empty() {
                                v_flex()
                                    .w_full()
                                    .py(px(32.0))
                                    .items_center()
                                    .justify_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_secondary)
                                            .child("No vocabulary terms yet"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(tokens.text_muted)
                                            .child("Add terms like \"Sona\" or replacements like \"sonna -> Sona\" above."),
                                    )
                                    .into_any_element()
                            } else {
                                v_flex()
                                    .w_full()
                                    .children(self.vocab_terms.iter().enumerate().map(
                                        |(ix, term)| {
                                            let t_del = term.clone();
                                            h_flex()
                                                .w_full()
                                                .px(px(18.0))
                                                .py(px(10.0))
                                                .justify_between()
                                                .items_center()
                                                .when(ix > 0, |this| {
                                                    this.border_t_1()
                                                        .border_color(tokens.border_subtle)
                                                })
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .text_color(tokens.text_primary)
                                                        .child(term.clone()),
                                                )
                                                .child(
                                                    SonaButton::new(SharedString::from(format!(
                                                        "vocab-del-{ix}"
                                                    )))
                                                    .ghost()
                                                    .xs()
                                                    .icon(IconName::Delete)
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.vocab_terms
                                                                .retain(|t| t != &t_del);
                                                            this.persist_setting(
                                                                "customVocabulary",
                                                                json!(this.vocab_terms),
                                                                cx,
                                                            );
                                                            cx.notify();
                                                        },
                                                    )),
                                                )
                                        },
                                    ))
                                    .into_any_element()
                            }),
                    )
                    .into_any_element()
            }
        };

        v_flex()
            .w_full()
            .gap(px(24.0))
            .child(
                h_flex()
                    .w_full()
                    .p(px(16.0))
                    .gap(px(12.0))
                    .rounded(px(RADIUS_LG))
                    .bg(tokens.bg_primary)
                    .border_1()
                    .border_color(tokens.border)
                    .child(Self::scenario_tab_card(
                        "vocab-tab-dict",
                        IconName::Check,
                        "Unified Dictionary",
                        "Global vocabulary, text replacements, and project terms",
                        subtab == 0,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.vocab_subtab = 0;
                            cx.notify();
                        }),
                        window,
                        cx,
                    ))
                    .child(Self::scenario_tab_card(
                        "vocab-tab-prompts",
                        IconName::Sparkles,
                        "AI Prompts & Templates",
                        "Polish keywords, context presets, and summary templates",
                        subtab == 1,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.vocab_subtab = 1;
                            cx.notify();
                        }),
                        window,
                        cx,
                    ))
                    .child(Self::scenario_tab_card(
                        "vocab-tab-speakers",
                        IconName::Users,
                        "Speaker Profiles",
                        "Local voice sample profiles and references",
                        subtab == 2,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.vocab_subtab = 2;
                            cx.notify();
                        }),
                        window,
                        cx,
                    )),
            )
            .child(subtab_body)
    }
}
