use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClipboardItem, Context, Focusable as _, FontWeight, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div, img, px,
};
use serde_json::json;
use sona_core::models::catalog::ModelSummary;

use crate::components::sona::{
    SonaAccordion, SonaBadgeTone, SonaButton, SonaDialogVariant, SonaDropdownMenu,
    SonaDropdownOption, SonaSegmentedTabItem, SonaSegmentedTabs, SonaSelectTrigger, SonaSwitch,
    open_sona_confirm, sona_status_badge,
};
use crate::i18n::tr;
use crate::platform::open_in_system;
use crate::settings::modals::{format_local_model_pool_summary, open_local_model_memory_modal};
use crate::settings::search::SettingsTab;
use crate::settings::view::SettingsView;
use crate::theme::{RADIUS_LG, RADIUS_MD, RADIUS_SM, SonaTheme, SonaThemeTokens};

struct CloudAsrDef {
    id: &'static str,
    name: &'static str,
    logo: &'static str,
    description: &'static str,
    languages: &'static [&'static str],
    supports_live: bool,
    supports_batch: bool,
    supports_diarization: bool,
    models: &'static [(&'static str, &'static str, &'static str)],
}

const CLOUD_ASR_PROVIDERS: &[CloudAsrDef] = &[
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

fn model_brand_logo(model: &ModelSummary) -> Option<&'static str> {
    let lower = format!("{} {}", model.id, model.name).to_lowercase();
    if lower.contains("sensevoice") {
        Some("sona/models/sensevoice.png")
    } else if lower.contains("paraformer") {
        Some("sona/models/paraformer.png")
    } else if lower.contains("whisper") {
        Some("sona/models/whisper.png")
    } else if lower.contains("zipformer") || lower.contains("sherpa") {
        Some("sona/models/zipformer.png")
    } else if lower.contains("funasr") || lower.contains("qwen") {
        Some("sona/models/funasr.png")
    } else if lower.contains("firered") {
        Some("sona/models/firered.png")
    } else if lower.contains("dolphin") {
        Some("sona/models/dolphin.png")
    } else if lower.contains("moonshine") {
        Some("sona/models/moonshine.png")
    } else if lower.contains("nemo") || lower.contains("parakeet") || lower.contains("canary") {
        Some("sona/models/nvidia.png")
    } else {
        None
    }
}

fn model_engine_label(model: &ModelSummary) -> &'static str {
    let lower = model.id.to_lowercase();
    if lower.contains("gguf") || lower.contains("qwen") {
        "GGUF"
    } else if lower.contains("ort") || lower.contains("silero") || lower.contains("align") {
        "ONNX Runtime"
    } else {
        "ONNX"
    }
}

fn model_ratings(model: &ModelSummary) -> (u8, u8) {
    let lower = model.id.to_lowercase();
    if lower.contains("large") || lower.contains("firered") || lower.contains("parakeet") {
        (5, 3)
    } else if lower.contains("sensevoice") || lower.contains("paraformer") {
        (4, 5)
    } else if lower.contains("tiny") || lower.contains("mini") || lower.contains("moonshine") {
        (3, 5)
    } else {
        (4, 4)
    }
}

fn render_rating_meter(label: &'static str, value: u8, tokens: SonaThemeTokens) -> impl IntoElement {
    h_flex()
        .gap(px(5.0))
        .items_center()
        .child(
            div()
                .text_size(px(11.0))
                .text_color(tokens.text_muted)
                .child(label),
        )
        .child(h_flex().gap(px(3.0)).items_center().children((1..=5u8).map(
            move |lvl| {
                div()
                    .size(px(6.0))
                    .rounded_full()
                    .bg(if lvl <= value {
                        tokens.switch_checked
                    } else {
                        tokens.bg_tertiary
                    })
            },
        )))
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
                        "Microphone",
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
                                                    .child("Microphone Selection"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .text_color(tokens.text_muted)
                                                    .child("Select the microphone input device."),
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
                                "Microphone Boost",
                                Some(SharedString::from(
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
                                "Keep Microphone Active",
                                Some(SharedString::from(
                                    "Turn on to keep the microphone warm for lower voice typing latency. Leave off to release it whenever you are not recording.",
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
                        "System Audio",
                        Some(SharedString::from("Configure capture of the speaker loopback.")),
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
                                                    .child("System Audio Device"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .text_color(tokens.text_muted)
                                                    .child("Choose the loopback output device used to capture meeting or desktop audio."),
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
                                "Mute System Audio During Recording",
                                Some(SharedString::from(
                                    "Mute desktop speaker playback while recording from microphone to prevent acoustic echo.",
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
                        "Audio Decoder (FFmpeg)",
                        Some(SharedString::from(
                            "Used for demuxing and resampling media files during batch import. When disabled, Sona uses its built-in pure-Rust decoder.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                "Enable FFmpeg Decoder",
                                Some(SharedString::from(
                                    "Use system or custom FFmpeg for broader video/audio container support.",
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

        let scenario_models: Vec<_> = self
            .models
            .iter()
            .filter(|m| {
                if is_live {
                    m.modes.iter().any(|mode| mode == "live" || mode == "streaming")
                        || m.modes.is_empty()
                } else {
                    m.modes.iter().any(|mode| mode == "batch" || mode == "offline")
                        || m.modes.is_empty()
                }
            })
            .collect();

        let model_options: Vec<SonaDropdownOption> = scenario_models
            .iter()
            .take(14)
            .enumerate()
            .map(|(ix, m)| {
                let name = m.name.clone();
                let is_sel = current_model_label == name;
                SonaDropdownOption::new(
                    SharedString::from(format!("settings-model-opt-{ix}")),
                    name.clone(),
                    is_sel,
                    cx.listener(move |this, _, _, cx| {
                        if this.model_scenario_live {
                            this.selected_live_model = name.clone();
                            this.persist_setting("selectedModelId", json!(name), cx);
                        } else {
                            this.selected_batch_model = name.clone();
                            this.persist_setting("selectedBatchModelId", json!(name), cx);
                        }
                        this.model_select_menu_open = false;
                        cx.notify();
                    }),
                )
            })
            .collect();

        let embedding_options: Vec<SonaDropdownOption> = [
            "Off",
            "3D-Speaker ERes2Net (Recommended)",
            "WeSpeaker ResNet34-LM",
        ]
        .into_iter()
        .enumerate()
        .map(|(ix, label)| {
            let owned = label.to_string();
            let is_sel = self.embedding_model == label;
            SonaDropdownOption::new(
                SharedString::from(format!("settings-emb-opt-{ix}")),
                label,
                is_sel,
                cx.listener(move |this, _, _, cx| {
                    this.embedding_model = owned.clone();
                    this.embedding_menu_open = false;
                    this.persist_setting("speakerEmbeddingModel", json!(owned), cx);
                    cx.notify();
                }),
            )
        })
        .collect();

        let segmentation_options: Vec<SonaDropdownOption> = [
            "Off",
            "Pyannote Segmentation 3.0",
            "Reverb Diarization V1",
        ]
        .into_iter()
        .enumerate()
        .map(|(ix, label)| {
            let owned = label.to_string();
            let is_sel = self.segmentation_model == label;
            SonaDropdownOption::new(
                SharedString::from(format!("settings-seg-opt-{ix}")),
                label,
                is_sel,
                cx.listener(move |this, _, _, cx| {
                    this.segmentation_model = owned.clone();
                    this.segmentation_menu_open = false;
                    this.persist_setting("speakerSegmentationModel", json!(owned), cx);
                    cx.notify();
                }),
            )
        })
        .collect();

        let alignment_options: Vec<SonaDropdownOption> =
            ["Off", "Wav2Vec2 CTC Aligner", "MMS Forced Alignment"]
                .into_iter()
                .enumerate()
                .map(|(ix, label)| {
                    let owned = label.to_string();
                    let is_sel = self.alignment_model == label;
                    SonaDropdownOption::new(
                        SharedString::from(format!("settings-align-opt-{ix}")),
                        label,
                        is_sel,
                        cx.listener(move |this, _, _, cx| {
                            this.alignment_model = owned.clone();
                            this.alignment_menu_open = false;
                            this.persist_setting("alignmentModel", json!(owned), cx);
                            cx.notify();
                        }),
                    )
                })
                .collect();

        let punctuation_options: Vec<SonaDropdownOption> = [
            "CT-Transformer Punctuation (ZH/EN)",
            "Sherpa-ONNX Punctuation Multilingual",
        ]
        .into_iter()
        .enumerate()
        .map(|(ix, label)| {
            let owned = label.to_string();
            let is_sel = self.punctuation_model == label;
            SonaDropdownOption::new(
                SharedString::from(format!("settings-punct-opt-{ix}")),
                label,
                is_sel,
                cx.listener(move |this, _, _, cx| {
                    this.punctuation_model = owned.clone();
                    this.punctuation_menu_open = false;
                    this.persist_setting("punctuationModel", json!(owned), cx);
                    cx.notify();
                }),
            )
        })
        .collect();

        let vad_options: Vec<SonaDropdownOption> = ["Silero VAD v5", "TEN VAD"]
            .into_iter()
            .enumerate()
            .map(|(ix, label)| {
                let owned = label.to_string();
                let is_sel = self.vad_model == label;
                SonaDropdownOption::new(
                    SharedString::from(format!("settings-vad-opt-{ix}")),
                    label,
                    is_sel,
                    cx.listener(move |this, _, _, cx| {
                        this.vad_model = owned.clone();
                        this.vad_menu_open = false;
                        this.persist_setting("vadModel", json!(owned), cx);
                        cx.notify();
                    }),
                )
            })
            .collect();

        let gpu_label = match self.gpu_acceleration.as_str() {
            "cpu" => "Off",
            "vulkan" => "Vulkan",
            "metal" => "Metal",
            "cuda" => "CUDA",
            _ => "Auto",
        };
        let gpu_options: Vec<SonaDropdownOption> = [
            ("auto", "Auto"),
            ("cpu", "Off"),
            ("vulkan", "Vulkan"),
            ("metal", "Metal"),
            ("cuda", "CUDA"),
        ]
        .into_iter()
        .map(|(val, label)| {
            let owned = val.to_string();
            SonaDropdownOption::new(
                SharedString::from(format!("settings-gpu-opt-{val}")),
                label,
                self.gpu_acceleration == val,
                cx.listener(move |this, _, _, cx| {
                    this.gpu_acceleration = owned.clone();
                    this.gpu_menu_open = false;
                    this.persist_setting("gpuAcceleration", json!(owned), cx);
                    cx.notify();
                }),
            )
        })
        .collect();

        let engine_filter_label = match self.model_engine_filter.as_str() {
            "onnx" => "ONNX",
            "ort" => "ONNX Runtime",
            "gguf" => "GGUF",
            _ => "All Engines",
        };
        let engine_filter_opts: Vec<SonaDropdownOption> = [
            ("all", "All Engines"),
            ("onnx", "ONNX"),
            ("ort", "ONNX Runtime"),
            ("gguf", "GGUF"),
        ]
        .into_iter()
        .map(|(val, label)| {
            let owned = val.to_string();
            SonaDropdownOption::new(
                SharedString::from(format!("model-flt-eng-{val}")),
                label,
                self.model_engine_filter == val,
                cx.listener(move |this, _, _, cx| {
                    this.model_engine_filter = owned.clone();
                    this.model_engine_menu_open = false;
                    cx.notify();
                }),
            )
        })
        .collect();

        let status_filter_label = match self.model_status_filter.as_str() {
            "installed" => "Installed",
            "not-installed" => "Not Installed",
            _ => "All Statuses",
        };
        let status_filter_opts: Vec<SonaDropdownOption> = [
            ("all", "All Statuses"),
            ("installed", "Installed"),
            ("not-installed", "Not Installed"),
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

        let tag_filter_label = match self.model_tag_filter.as_str() {
            "accurate" => "Accurate",
            "lite" => "Lite",
            _ => "All Tags",
        };
        let tag_filter_opts: Vec<SonaDropdownOption> =
            [("all", "All Tags"), ("accurate", "Accurate"), ("lite", "Lite")]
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

        let matches_filter = |m: &ModelSummary| -> bool {
            if self.model_status_filter == "installed" && !m.installed {
                return false;
            }
            if self.model_status_filter == "not-installed" && m.installed {
                return false;
            }
            if self.model_engine_filter != "all" {
                let eng = model_engine_label(m).to_lowercase();
                if self.model_engine_filter == "onnx" && eng != "onnx" {
                    return false;
                }
                if self.model_engine_filter == "ort" && eng != "onnx runtime" {
                    return false;
                }
                if self.model_engine_filter == "gguf" && eng != "gguf" {
                    return false;
                }
            }
            model_search_q.is_empty()
                || m.name.to_lowercase().contains(&model_search_q)
                || m.id.to_lowercase().contains(&model_search_q)
        };

        let categories: [(&str, &str, usize); 6] = [
            ("asr", "Recognition Models", 0),
            ("punctuation", "Punctuation Models", 1),
            ("vad", "VAD Models", 2),
            ("speaker-segmentation", "Speaker Segmentation Models", 3),
            ("speaker-embedding", "Speaker Embedding Models", 4),
            ("alignment", "CTC Alignment Models", 5),
        ];

        let categorize = |m: &ModelSummary| -> &'static str {
            let t = m.model_type.to_lowercase();
            let id = m.id.to_lowercase();
            if t.contains("punct") || id.contains("punct") {
                "punctuation"
            } else if t.contains("vad") || id.contains("vad") {
                "vad"
            } else if t.contains("segment") || id.contains("pyannote") {
                "speaker-segmentation"
            } else if t.contains("embed") || t.contains("speaker") || id.contains("eres2net") || id.contains("wespeaker") {
                "speaker-embedding"
            } else if t.contains("align") || id.contains("align") || id.contains("ctc") {
                "alignment"
            } else {
                "asr"
            }
        };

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
                        "Feature Bindings",
                        Some(SharedString::from(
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
                                        "Live recording",
                                        "Dictate from your microphone and see text instantly",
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
                                        "Batch import",
                                        "Import audio or video files for offline transcription",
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
                                "Recognition model",
                                Some(SharedString::from(if is_live {
                                    "Used for real-time microphone transcription."
                                } else {
                                    "Used for offline file transcription."
                                })),
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new(
                                            "settings-recognition-model",
                                            SharedString::from(current_model_label),
                                        )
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
                                                                    .child("Speaker Diarization & Recognition"),
                                                            )
                                                            .child(sona_status_badge(
                                                                if self.enable_diarization {
                                                                    "Enabled"
                                                                } else {
                                                                    "Disabled"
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
                                                            .child("Distinguish distinct speaker turns and automatically match against your voiceprint library."),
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
                                            "Speaker Embedding Model",
                                            Some(SharedString::from(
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
                                            "Speaker Segmentation Model",
                                            Some(SharedString::from(if is_live {
                                                "In live mode, boundaries are driven by speech turns; segmentation model is optional."
                                            } else {
                                                "Used to split recordings into anonymous speaker turns."
                                            })),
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
                                            "Separation Sensitivity",
                                            Some(SharedString::from(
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
                                "CTC Alignment Model",
                                Some(SharedString::from(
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
                                                    "Punctuation Model",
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
                                                    "VAD Model",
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
                                                    "VAD Buffer Size (s)",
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
                                                        "Low-Power Sentence-Only Mode",
                                                        Some(SharedString::from(
                                                            "Wait for VAD speech pause and transcribe complete sentences at once. Saves battery on laptops.",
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
                                                        "Enable Batch VAD Segmentation",
                                                        Some(SharedString::from(
                                                            "Split long offline audio files by voice activity before decoding.",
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
                        "Local Model Management",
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
                                                .width(146.0)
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
                                                    156.0,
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
                                                .width(126.0)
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
                                                    140.0,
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
                                                .width(114.0)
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
                                            .min_w(px(150.0))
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
                                let cat_models: Vec<&ModelSummary> = self
                                    .models
                                    .iter()
                                    .filter(|m| categorize(m) == cat_key && matches_filter(m))
                                    .collect();
                                let installed_in_cat =
                                    cat_models.iter().filter(|m| m.installed).count();
                                let status_badge = if installed_in_cat > 0 {
                                    sona_status_badge(
                                        if cat_key == "vad"
                                            || cat_key == "punctuation"
                                            || cat_key == "alignment"
                                        {
                                            SharedString::from("Ready")
                                        } else {
                                            SharedString::from(format!(
                                                "{installed_in_cat} installed"
                                            ))
                                        },
                                        SonaBadgeTone::Ready,
                                        None,
                                        tokens,
                                    )
                                } else {
                                    sona_status_badge(
                                        "Not installed",
                                        SonaBadgeTone::Off,
                                        None,
                                        tokens,
                                    )
                                };

                                let cards: Vec<gpui_kit::AnyElement> = if cat_models.is_empty() {
                                    vec![
                                        div()
                                            .py(px(10.0))
                                            .text_size(px(13.0))
                                            .text_color(tokens.text_muted)
                                            .child("No matching models")
                                            .into_any_element(),
                                    ]
                                } else {
                                    cat_models
                                        .into_iter()
                                        .enumerate()
                                        .map(|(m_ix, m)| {
                                            let logo = model_brand_logo(m);
                                            let engine = model_engine_label(m);
                                            let (acc, spd) = model_ratings(m);
                                            let is_asr = cat_key == "asr";
                                            let status_chip = if m.installed {
                                                sona_status_badge(
                                                    "Installed",
                                                    SonaBadgeTone::Ready,
                                                    Some(IconName::Check),
                                                    tokens,
                                                )
                                            } else {
                                                sona_status_badge(
                                                    "Not installed",
                                                    SonaBadgeTone::Neutral,
                                                    None,
                                                    tokens,
                                                )
                                            };

                                            v_flex()
                                                .w_full()
                                                .p(px(20.0))
                                                .gap(px(12.0))
                                                .rounded(px(RADIUS_MD))
                                                .bg(tokens.bg_elevated)
                                                .border_1()
                                                .border_color(tokens.border)
                                                .shadow(tokens.shadow_sm())
                                                // Header: Logo + Name + Language pills | Status chip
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
                                                                                    m.name.clone(),
                                                                                ),
                                                                        )
                                                                        .children(
                                                                            m.languages
                                                                                .iter()
                                                                                .take(4)
                                                                                .map(|lang| {
                                                                                    div()
                                                                                        .h(px(20.0))
                                                                                        .px(px(7.0))
                                                                                        .rounded_full()
                                                                                        .bg(tokens.bg_secondary)
                                                                                        .flex()
                                                                                        .items_center()
                                                                                        .text_size(px(11.0))
                                                                                        .text_color(tokens.text_secondary)
                                                                                        .child(lang.to_uppercase())
                                                                                }),
                                                                        ),
                                                                ),
                                                        )
                                                        .child(status_chip),
                                                )
                                                // Description
                                                .child(
                                                    div()
                                                        .text_size(px(12.5))
                                                        .text_color(tokens.text_muted)
                                                        .child(format!(
                                                            "{} · Local {} model ({})",
                                                            m.id, engine, m.model_type
                                                        )),
                                                )
                                                // Footer: Semantic tags + Ratings | Size + Action
                                                .child(
                                                    h_flex()
                                                        .w_full()
                                                        .justify_between()
                                                        .items_center()
                                                        .gap(px(12.0))
                                                        .child(
                                                            h_flex()
                                                                .gap(px(8.0))
                                                                .items_center()
                                                                .flex_wrap()
                                                                .children(
                                                                    m.modes.iter().map(|mode| {
                                                                        let label = if mode
                                                                            == "streaming"
                                                                            || mode == "live"
                                                                        {
                                                                            "Live"
                                                                        } else {
                                                                            "Batch"
                                                                        };
                                                                        div()
                                                                            .h(px(20.0))
                                                                            .px(px(8.0))
                                                                            .rounded_full()
                                                                            .bg(tokens.info_bg)
                                                                            .flex()
                                                                            .items_center()
                                                                            .text_size(px(11.0))
                                                                            .font_weight(
                                                                                FontWeight::MEDIUM,
                                                                            )
                                                                            .text_color(tokens.info)
                                                                            .child(label)
                                                                    }),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .h(px(20.0))
                                                                        .px(px(8.0))
                                                                        .rounded_full()
                                                                        .bg(tokens.bg_tertiary)
                                                                        .flex()
                                                                        .items_center()
                                                                        .text_size(px(11.0))
                                                                        .font_weight(
                                                                            FontWeight::MEDIUM,
                                                                        )
                                                                        .text_color(
                                                                            tokens.text_secondary,
                                                                        )
                                                                        .child(engine),
                                                                )
                                                                .when(is_asr, |row| {
                                                                    row.child(render_rating_meter(
                                                                        "Accuracy", acc, tokens,
                                                                    ))
                                                                    .child(render_rating_meter(
                                                                        "Speed", spd, tokens,
                                                                    ))
                                                                }),
                                                        )
                                                        .child(
                                                            h_flex()
                                                                .gap(px(10.0))
                                                                .items_center()
                                                                .child(
                                                                    div()
                                                                        .text_size(px(12.5))
                                                                        .text_color(
                                                                            tokens.text_muted,
                                                                        )
                                                                        .child(m.size.clone()),
                                                                )
                                                                .child(if m.installed {
                                                                    SonaButton::new(
                                                                        SharedString::from(format!(
                                                                            "model-del-{cat_key}-{m_ix}"
                                                                        )),
                                                                    )
                                                                    .ghost()
                                                                    .sm()
                                                                    .icon(IconName::Delete)
                                                                } else {
                                                                    SonaButton::new(
                                                                        SharedString::from(format!(
                                                                            "model-dl-{cat_key}-{m_ix}"
                                                                        )),
                                                                    )
                                                                    .ghost()
                                                                    .sm()
                                                                    .icon(IconName::Download)
                                                                }),
                                                        ),
                                                )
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
                        "Online Model Management",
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
                        "Transcription Settings",
                        Some(SharedString::from(
                            "Configure post-processing, concurrency, hardware acceleration, and VRAM residency.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                "Inverse Text Normalization (ITN)",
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
                                "Max Concurrent Batch Tasks",
                                Some(SharedString::from(
                                    "Maximum number of batch files transcribed simultaneously (1–4).",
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
                                "GPU Acceleration",
                                Some(SharedString::from(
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
                                "Local Model & Memory Management",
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
                            "Default Target Language",
                            Some(SharedString::from(
                                "Default destination language when translating transcripts from the toolbar.",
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
                    "Speaker Profiles",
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
                        "Unified Dictionary",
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
