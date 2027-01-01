use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClipboardItem, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, px, transparent_black,
};
use serde_json::json;

use crate::components::sona::{
    SonaButton, SonaDropdownMenu, SonaDropdownOption, SonaSelectTrigger, SonaSwitch,
};
use crate::i18n::tr;
use crate::settings::search::SettingsTab;
use crate::settings::view::SettingsView;
use crate::theme::{RADIUS_LG, RADIUS_SM, SonaTheme};

impl SettingsView {
    pub(super) fn render_microphone_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let mic_menu_open = self.mic_menu_open;
        let selected_mic = self.selected_mic_name.clone();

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

        let boost_display = if (self.mic_boost - self.mic_boost.round()).abs() < 0.05 {
            format!("{}", self.mic_boost.round() as i32)
        } else {
            format!("{:.1}", self.mic_boost)
        };

        v_flex()
            .w_full()
            .gap(px(28.0))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(14.0))
                    .child(Self::section_header(
                        IconName::SlidersHorizontal,
                        "Microphone",
                        None,
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            // Row 1: Vertical Microphone Selection + test/refresh action
                            .child(
                                v_flex()
                                    .w_full()
                                    .px(px(22.0))
                                    .py(px(20.0))
                                    .gap(px(12.0))
                                    .border_b_1()
                                    .border_color(tokens.border_subtle)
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
                                                    .text_size(px(12.5))
                                                    .text_color(tokens.text_muted)
                                                    .child("Select the microphone input device."),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .gap(px(12.0))
                                            .items_center()
                                            .child(
                                                div()
                                                    .relative()
                                                    .flex_1()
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
                                                            340.0,
                                                        )
                                                        .options(mic_options)
                                                    })),
                                            )
                                            .child(
                                                SonaButton::new("settings-refresh-devices")
                                                    .secondary()
                                                    .sm()
                                                    .icon(IconName::RefreshCcw)
                                                    .label(tr("common.refresh", "Refresh"))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.refresh_hardware_and_storage(cx);
                                                    })),
                                            ),
                                    ),
                            )
                            // Row 2: Microphone Boost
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
                                                    (this.mic_boost - 0.5).clamp(1.0, 5.0);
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
                                            .w(px(54.0))
                                            .h(px(30.0))
                                            .rounded(px(RADIUS_SM))
                                            .bg(tokens.bg_elevated)
                                            .border_1()
                                            .border_color(tokens.border)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(13.0))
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
                                                    (this.mic_boost + 0.5).clamp(1.0, 5.0);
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
                                            .text_size(px(12.5))
                                            .text_color(tokens.text_muted)
                                            .child("x"),
                                    )
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            // Row 3: Keep Microphone Active
                            .child(Self::setting_row_h(
                                "Keep Microphone Active",
                                Some(SharedString::from(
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
            .child(
                v_flex()
                    .w_full()
                    .gap(px(14.0))
                    .child(Self::section_header(
                        IconName::Volume2,
                        "System Audio",
                        Some(SharedString::from("Configure capture of the speaker loopback.")),
                        tokens,
                    ))
                    .child(Self::section_card(tokens).children(
                        if self.audio_devices.system_outputs.is_empty() {
                            vec![
                                div()
                                    .px(px(22.0))
                                    .py(px(18.0))
                                    .text_size(px(13.0))
                                    .text_color(tokens.text_muted)
                                    .child(tr(
                                        "settings.no_loopback_devices",
                                        "No system loopback devices detected.",
                                    ))
                                    .into_any_element(),
                            ]
                        } else {
                            let len = self.audio_devices.system_outputs.len();
                            self.audio_devices
                                .system_outputs
                                .iter()
                                .enumerate()
                                .map(|(ix, dev)| {
                                    Self::setting_row_h(
                                        dev.name.clone(),
                                        Some(SharedString::from("System loopback output")),
                                        div()
                                            .px(px(8.0))
                                            .py(px(2.0))
                                            .rounded_full()
                                            .bg(tokens.bg_secondary)
                                            .text_xs()
                                            .text_color(tokens.text_secondary)
                                            .child("Ready")
                                            .into_any_element(),
                                        ix + 1 < len,
                                        tokens,
                                    )
                                    .into_any_element()
                                })
                                .collect()
                        },
                    )),
            )
    }

    pub(super) fn render_models_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let is_live = self.model_scenario_live;
        let model_menu_open = self.model_select_menu_open;
        let emb_menu_open = self.embedding_menu_open;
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
            .take(12)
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

        let installed_count = self.models.iter().filter(|m| m.installed).count();

        v_flex()
            .w_full()
            .gap(px(28.0))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(14.0))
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
                            // 2-column Scenario Tabs
                            .child(
                                h_flex()
                                    .w_full()
                                    .px(px(22.0))
                                    .py(px(16.0))
                                    .gap(px(12.0))
                                    .border_b_1()
                                    .border_color(tokens.border_subtle)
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
                                    ))
                                    .child(Self::scenario_tab_card(
                                        "models-scenario-batch",
                                        IconName::FileText,
                                        "Batch import",
                                        "Import audio or video files for offline transcription",
                                        !is_live,
                                        tokens,
                                        cx.listener(|this, _, _, cx| {
                                            this.model_scenario_live = false;
                                            this.close_all_dropdowns();
                                            cx.notify();
                                        }),
                                    )),
                            )
                            // Recognition model selector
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
                                        .width(220.0)
                                        .open(model_menu_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = !this.model_select_menu_open;
                                            this.close_all_dropdowns();
                                            this.model_select_menu_open = next;
                                            cx.notify();
                                        })),
                                    )
                                    .children(model_menu_open.then(|| {
                                        SonaDropdownMenu::new("settings-recognition-model-menu", 240.0)
                                            .align_right(true)
                                            .options(model_options)
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            // Speaker Diarization & Recognition
                            .child(
                                h_flex()
                                    .w_full()
                                    .px(px(22.0))
                                    .py(px(20.0))
                                    .gap(px(16.0))
                                    .justify_between()
                                    .items_center()
                                    .border_b_1()
                                    .border_color(tokens.border_subtle)
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .gap(px(4.0))
                                            .child(
                                                h_flex()
                                                    .gap(px(10.0))
                                                    .items_center()
                                                    .child(
                                                        Icon::new(IconName::Users)
                                                            .size(px(15.0))
                                                            .text_color(tokens.text_secondary),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(14.5))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(tokens.text_primary)
                                                            .child("Speaker Diarization & Recognition"),
                                                    )
                                                    .child(
                                                        div()
                                                            .px(px(7.0))
                                                            .py(px(1.0))
                                                            .rounded_full()
                                                            .bg(if self.enable_diarization {
                                                                tokens.success_bg
                                                            } else {
                                                                tokens.bg_secondary
                                                            })
                                                            .text_size(px(11.0))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(if self.enable_diarization {
                                                                tokens.success
                                                            } else {
                                                                tokens.text_muted
                                                            })
                                                            .child(if self.enable_diarization {
                                                                "Enabled"
                                                            } else {
                                                                "Off"
                                                            }),
                                                    )
                                                    .child(
                                                        SonaSwitch::new(
                                                            "settings-diarization-switch",
                                                            self.enable_diarization,
                                                        )
                                                        .on_change(cx.listener(
                                                            |this, checked: &bool, _, cx| {
                                                                this.enable_diarization = *checked;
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
                                            .icon(IconName::Users)
                                            .label("0 speakers →")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.vocab_subtab = 2;
                                                this.set_active_tab(SettingsTab::Vocabulary, cx);
                                            })),
                                    ),
                            )
                            // Speaker Embedding Model
                            .child(Self::setting_row_h(
                                "Speaker Embedding Model",
                                Some(SharedString::from(
                                    "Used to match diarized speakers against your known speaker profiles.",
                                )),
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new(
                                            "settings-embedding-model",
                                            SharedString::from(self.embedding_model.clone()),
                                        )
                                        .width(220.0)
                                        .open(emb_menu_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = !this.embedding_menu_open;
                                            this.close_all_dropdowns();
                                            this.embedding_menu_open = next;
                                            cx.notify();
                                        })),
                                    )
                                    .children(emb_menu_open.then(|| {
                                        SonaDropdownMenu::new("settings-embedding-menu", 240.0)
                                            .align_right(true)
                                            .drop_up(true)
                                            .options(embedding_options)
                                    }))
                                    .into_any_element(),
                                false,
                                tokens,
                            )),
                    ),
            )
            // Local Model Catalog below the fold
            .child(
                v_flex()
                    .w_full()
                    .gap(px(14.0))
                    .child(Self::section_header(
                        IconName::Cpu,
                        format!("Local Model Management ({installed_count} / {} installed)", self.models.len()),
                        Some(SharedString::from(
                            "Download and manage offline Sherpa-ONNX, Whisper, and punctuation models.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens).children(
                            scenario_models.iter().take(8).enumerate().map(|(ix, m)| {
                                let badge_bg = if m.installed {
                                    tokens.success_bg
                                } else {
                                    tokens.bg_secondary
                                };
                                let badge_fg = if m.installed {
                                    tokens.success
                                } else {
                                    tokens.text_secondary
                                };
                                Self::setting_row_h(
                                    m.name.clone(),
                                    Some(SharedString::from(format!(
                                        "{} · {}",
                                        m.model_type, m.size
                                    ))),
                                    div()
                                        .px(px(10.0))
                                        .py(px(3.0))
                                        .rounded_full()
                                        .bg(badge_bg)
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(badge_fg)
                                        .child(if m.installed {
                                            "Installed"
                                        } else {
                                            "Not Installed"
                                        })
                                        .into_any_element(),
                                    ix + 1 < scenario_models.len().min(8),
                                    tokens,
                                )
                            }),
                        ),
                    ),
            )
    }

    pub(super) fn render_vocabulary_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let subtab = self.vocab_subtab;
        let code_mode = self.vocab_code_mode;
        let projects = self.app_state.read(cx).projects.clone();
        let term_count = self.vocab_terms.len();

        let subtab_body = match subtab {
            1 => v_flex()
                .w_full()
                .gap(px(14.0))
                .child(Self::section_header(
                    IconName::Sparkles,
                    "AI Prompts & Templates",
                    Some(SharedString::from(
                        "Manage reusable text polish context presets and structured summary templates.",
                    )),
                    tokens,
                ))
                .child(
                    Self::section_card(tokens)
                        .child(Self::setting_row_h(
                            "Default Polish Context",
                            Some(SharedString::from(
                                "Fix punctuation, remove filler words, and preserve technical terms.",
                            )),
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded_full()
                                .bg(tokens.bg_secondary)
                                .text_xs()
                                .text_color(tokens.text_secondary)
                                .child("Active")
                                .into_any_element(),
                            true,
                            tokens,
                        ))
                        .child(Self::setting_row_h(
                            "Meeting Summary Template",
                            Some(SharedString::from(
                                "Extract key decisions, action items, owners, and open questions.",
                            )),
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded_full()
                                .bg(tokens.bg_secondary)
                                .text_xs()
                                .text_color(tokens.text_secondary)
                                .child("Built-in")
                                .into_any_element(),
                            false,
                            tokens,
                        )),
                )
                .into_any_element(),
            2 => v_flex()
                .w_full()
                .gap(px(14.0))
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
                    .gap(px(14.0))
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
                            // Toolbar: Visual / YAML Code + actions
                            .child(
                                h_flex()
                                    .w_full()
                                    .px(px(18.0))
                                    .py(px(12.0))
                                    .justify_between()
                                    .items_center()
                                    .border_b_1()
                                    .border_color(tokens.border_subtle)
                                    .child(
                                        h_flex()
                                            .p(px(3.0))
                                            .gap(px(2.0))
                                            .rounded(px(RADIUS_SM))
                                            .bg(tokens.bg_secondary)
                                            .child(
                                                h_flex()
                                                    .id("vocab-mode-visual")
                                                    .h(px(26.0))
                                                    .px(px(10.0))
                                                    .gap(px(5.0))
                                                    .items_center()
                                                    .rounded(px(6.0))
                                                    .bg(if !code_mode {
                                                        tokens.bg_elevated
                                                    } else {
                                                        transparent_black()
                                                    })
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.vocab_code_mode = false;
                                                        cx.notify();
                                                    }))
                                                    .child(Icon::new(IconName::Eye).size(px(12.0)))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .child("Visual"),
                                                    ),
                                            )
                                            .child(
                                                h_flex()
                                                    .id("vocab-mode-yaml")
                                                    .h(px(26.0))
                                                    .px(px(10.0))
                                                    .gap(px(5.0))
                                                    .items_center()
                                                    .rounded(px(6.0))
                                                    .bg(if code_mode {
                                                        tokens.bg_elevated
                                                    } else {
                                                        transparent_black()
                                                    })
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.vocab_code_mode = true;
                                                        cx.notify();
                                                    }))
                                                    .child(Icon::new(IconName::Code).size(px(12.0)))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .child("YAML Code"),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .gap(px(6.0))
                                            .items_center()
                                            .child(
                                                SonaButton::new("vocab-new-entry")
                                                    .primary()
                                                    .sm()
                                                    .icon(IconName::Plus)
                                                    .label("New Entry"),
                                            )
                                            .child(
                                                SonaButton::new("vocab-format")
                                                    .ghost()
                                                    .sm()
                                                    .label("Format"),
                                            )
                                            .child(
                                                SonaButton::new("vocab-copy")
                                                    .ghost()
                                                    .sm()
                                                    .icon(IconName::Copy)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let yaml = this.vocab_terms.join("\n");
                                                        cx.write_to_clipboard(
                                                            ClipboardItem::new_string(yaml),
                                                        );
                                                    })),
                                            ),
                                    ),
                            )
                            // Quick Add row
                            .child(
                                h_flex()
                                    .w_full()
                                    .px(px(18.0))
                                    .py(px(14.0))
                                    .gap(px(10.0))
                                    .items_center()
                                    .border_b_1()
                                    .border_color(tokens.border_subtle)
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(tokens.text_muted)
                                            .child("Target:"),
                                    )
                                    .child(SonaSelectTrigger::new(
                                        "vocab-target-scope",
                                        "Global (All)",
                                    ))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(Input::new(&self.vocab_input).small()),
                                    )
                                    .child(
                                        SonaButton::new("vocab-add-term")
                                            .secondary()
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
                            // Scope filter pills
                            .child(
                                h_flex()
                                    .w_full()
                                    .flex_wrap()
                                    .px(px(18.0))
                                    .py(px(12.0))
                                    .gap(px(6.0))
                                    .children(scopes.into_iter().map(|(sid, label, count)| {
                                        let active = self.vocab_scope == sid;
                                        let sid_click = sid.clone();
                                        h_flex()
                                            .id(SharedString::from(format!("vocab-scope-{sid}")))
                                            .h(px(26.0))
                                            .px(px(10.0))
                                            .gap(px(6.0))
                                            .items_center()
                                            .rounded_full()
                                            .bg(if active {
                                                tokens.bg_secondary
                                            } else {
                                                tokens.bg_elevated
                                            })
                                            .border_1()
                                            .border_color(if active {
                                                tokens.border_hover
                                            } else {
                                                tokens.border
                                            })
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.vocab_scope = sid_click.clone();
                                                cx.notify();
                                            }))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(if active {
                                                        FontWeight::MEDIUM
                                                    } else {
                                                        FontWeight::NORMAL
                                                    })
                                                    .text_color(tokens.text_primary)
                                                    .child(label),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(tokens.text_muted)
                                                    .child(count.to_string()),
                                            )
                                    })),
                            )
                            // Active terms list (when populated)
                            .when(!self.vocab_terms.is_empty(), |this| {
                                this.child(
                                    h_flex()
                                        .w_full()
                                        .flex_wrap()
                                        .px(px(18.0))
                                        .pb(px(16.0))
                                        .gap(px(8.0))
                                        .children(self.vocab_terms.iter().enumerate().map(
                                            |(ix, term)| {
                                                let t = term.clone();
                                                h_flex()
                                                    .h(px(28.0))
                                                    .px(px(10.0))
                                                    .gap(px(6.0))
                                                    .items_center()
                                                    .rounded_full()
                                                    .bg(tokens.bg_secondary)
                                                    .border_1()
                                                    .border_color(tokens.border)
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(tokens.text_primary)
                                                            .child(SharedString::from(t.clone())),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "vocab-rm-{ix}"
                                                            )))
                                                            .cursor_pointer()
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.vocab_terms
                                                                        .retain(|x| x != &t);
                                                                    this.persist_setting(
                                                                        "customVocabulary",
                                                                        json!(this.vocab_terms),
                                                                        cx,
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child(
                                                                Icon::new(IconName::Close)
                                                                    .size(px(11.0))
                                                                    .text_color(tokens.text_muted),
                                                            ),
                                                    )
                                            },
                                        )),
                                )
                            }),
                    )
                    .into_any_element()
            }
        };

        v_flex()
            .w_full()
            .gap(px(24.0))
            // Top 3-column bordered Scenario Tabs matching Tauri's SettingsVocabularyTab
            .child(
                h_flex()
                    .w_full()
                    .p(px(10.0))
                    .gap(px(8.0))
                    .rounded(px(RADIUS_LG))
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border)
                    .child(Self::scenario_tab_card(
                        "vocab-tab-recognition",
                        IconName::Languages,
                        "Recognition & Correction",
                        "Hotwords and text replacement rules",
                        subtab == 0,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.vocab_subtab = 0;
                            cx.notify();
                        }),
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
                    ))
                    .child(Self::scenario_tab_card(
                        "vocab-tab-speakers",
                        IconName::Users,
                        "Speaker Profiles",
                        "Voiceprint profiles and audio samples",
                        subtab == 2,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.vocab_subtab = 2;
                            cx.notify();
                        }),
                    )),
            )
            .child(subtab_body)
    }
}
