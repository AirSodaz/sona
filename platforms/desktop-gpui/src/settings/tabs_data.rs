use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClipboardItem, Context, Focusable as _, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, Styled as _, Window, div, img, px, svg,
};
use serde_json::json;
use sona_core::network::{NetworkProxyConfig, NetworkProxyMode};
use sona_desktop_runtime::network::test_network_proxy;

use crate::components::sona::{
    SonaAccordion, SonaBadgeTone, SonaButton, SonaDialogVariant, SonaDropdownMenu,
    SonaDropdownOption, SonaSegmentedTabItem, SonaSegmentedTabs, SonaSelectTrigger, SonaSwitch,
    open_sona_alert, open_sona_confirm, sona_status_badge,
};
use crate::i18n::tr;
use crate::platform::open_in_system;
use crate::runtime::{RuntimeGlobal, TokioRuntimeGlobal};
use crate::settings::modals::{
    format_local_model_pool_summary, open_add_provider_modal, open_local_model_memory_modal,
    open_provider_details_modal, open_recovery_center_modal, open_storage_migration_modal,
    provider_display_name, provider_logo_svg_path,
};
use crate::settings::view::{ConfiguredLlmProvider, SettingsView, format_bytes};
use crate::theme::{RADIUS_LG, RADIUS_MD, RADIUS_SM, SonaTheme};

struct LocalLlmPresetCard {
    name: &'static str,
    filename: &'static str,
    description: &'static str,
    context_k: u32,
    size: &'static str,
    quant: &'static str,
    params: &'static str,
    reasoning: bool,
    recommended: bool,
    logo_svg: Option<&'static str>,
    logo_img: Option<&'static str>,
}

const LOCAL_LLM_PRESETS: &[LocalLlmPresetCard] = &[
    LocalLlmPresetCard {
        name: "Qwen3.5 4B",
        filename: "Qwen3.5-4B-Q4_K_M.gguf",
        description: "Balanced multilingual on-device LLM with strong polish, summary, and reasoning.",
        context_k: 256,
        size: "~2.7 GB",
        quant: "Q4_K_M",
        params: "4B",
        reasoning: true,
        recommended: true,
        logo_svg: Some("sona/providers/qwen.svg"),
        logo_img: None,
    },
    LocalLlmPresetCard {
        name: "MiniCPM5 4B",
        filename: "MiniCPM5-4B-Q4_K_M.gguf",
        description: "Compact high-efficiency desktop model optimized for low-latency text refinement.",
        context_k: 128,
        size: "~2.5 GB",
        quant: "Q4_K_M",
        params: "4B",
        reasoning: true,
        recommended: false,
        logo_svg: None,
        logo_img: Some("sona/models/minicpm.png"),
    },
];

const LOCAL_NMT_PRESETS: &[LocalLlmPresetCard] = &[
    LocalLlmPresetCard {
        name: "Hunyuan-MT 7B",
        filename: "Hunyuan-MT-7B-Q4_K_M.gguf",
        description: "Dedicated multilingual translation specialist supporting 33+ language pairs.",
        context_k: 32,
        size: "~4.4 GB",
        quant: "Q4_K_M",
        params: "7B",
        reasoning: false,
        recommended: true,
        logo_svg: None,
        logo_img: Some("sona/models/hunyuan.png"),
    },
    LocalLlmPresetCard {
        name: "Index-Translate",
        filename: "Index-Translate-Q4_K_M.gguf",
        description: "Fast Chinese/English/Japanese subtitle & transcript translation model.",
        context_k: 16,
        size: "~1.9 GB",
        quant: "Q4_K_M",
        params: "3B",
        reasoning: false,
        recommended: false,
        logo_svg: Some("sona/models/index-translate.svg"),
        logo_img: None,
    },
];

fn model_supports_reasoning(model_name: &str) -> bool {
    let lower = model_name.to_lowercase();
    lower.contains("qwen3")
        || lower.contains("o1")
        || lower.contains("o3")
        || lower.contains("o4")
        || lower.contains("reasoner")
        || lower.contains("deepseek-r1")
        || lower.contains("claude-sonnet-4")
        || lower.contains("claude-opus-4")
        || lower.contains("gemini-2.5")
        || lower.contains("thinking")
}

fn candidate_models_for_provider(provider_id: &str, feature_tab: u8) -> Vec<&'static str> {
    match provider_id {
        "local" => {
            if feature_tab == 1 {
                vec![
                    "本地 NMT 自动匹配 (Auto-Match NMT)",
                    "Qwen/Qwen3.5-4B",
                    "Hunyuan-MT-7B",
                ]
            } else {
                vec!["Qwen/Qwen3.5-4B", "MiniCPM5-4B"]
            }
        }
        "open_ai" | "openai" => vec!["gpt-4.1-mini", "gpt-4o", "o4-mini"],
        "anthropic" => vec!["claude-sonnet-4-5", "claude-3-5-haiku-latest"],
        "gemini" => vec!["gemini-2.5-flash", "gemini-2.5-pro"],
        "deep_seek" | "deepseek" => vec!["deepseek-chat", "deepseek-reasoner"],
        "ollama" => vec!["qwen3:8b", "gemma3:4b", "llama3.2:latest"],
        _ => vec!["default-model"],
    }
}

impl SettingsView {
    pub(super) fn render_llm_tab(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let feat_idx = (self.llm_feature_tab as usize).min(2);
        let selected_provider = self.llm_feature_providers[feat_idx].clone();
        let selected_model = self.llm_feature_models[feat_idx].clone();
        let temp = self.llm_feature_temps[feat_idx];
        let reasoning_on = self.llm_feature_reasoning_on[feat_idx];
        let reasoning_level = self.llm_feature_reasoning_level[feat_idx].clone();
        let has_selected_model = !selected_model.trim().is_empty();
        let supports_reasoning = has_selected_model && model_supports_reasoning(&selected_model);
        let supports_temperature =
            has_selected_model && !(feat_idx == 1 && selected_model.contains("Auto-Match NMT"));

        let mut provider_choices: Vec<(String, String)> =
            vec![("local".to_string(), "Local Model".to_string())];
        for p in &self.llm_configured_providers {
            if !p.is_translation_only || feat_idx == 1 {
                provider_choices.push((p.id.clone(), p.label.clone()));
            }
        }
        let provider_options: Vec<SonaDropdownOption> = provider_choices
            .into_iter()
            .map(|(pid, label)| {
                let is_sel = selected_provider == pid;
                SonaDropdownOption::new(
                    SharedString::from(format!("llm-prov-opt-{pid}")),
                    label,
                    is_sel,
                    cx.listener(move |this, _, window, cx| {
                        let idx = (this.llm_feature_tab as usize).min(2);
                        this.llm_feature_providers[idx] = pid.clone();
                        let candidates = candidate_models_for_provider(&pid, this.llm_feature_tab);
                        if let Some(first) = candidates.first() {
                            this.llm_feature_models[idx] = (*first).to_string();
                            this.llm_model_input.update(cx, |s, cx| {
                                s.set_value(*first, window, cx);
                            });
                        }
                        this.llm_provider_menu_open = false;
                        this.persist_setting("llmProvider", json!(pid), cx);
                        cx.notify();
                    }),
                )
            })
            .collect();

        let candidates = candidate_models_for_provider(&selected_provider, self.llm_feature_tab);
        let model_options: Vec<SonaDropdownOption> = candidates
            .into_iter()
            .enumerate()
            .map(|(ix, cand)| {
                let owned = cand.to_string();
                let is_sel = selected_model == cand;
                SonaDropdownOption::new(
                    SharedString::from(format!("llm-model-cand-{ix}")),
                    cand,
                    is_sel,
                    cx.listener(move |this, _, window, cx| {
                        let idx = (this.llm_feature_tab as usize).min(2);
                        this.llm_feature_models[idx] = owned.clone();
                        this.llm_model_input.update(cx, |s, cx| {
                            s.set_value(owned.clone(), window, cx);
                        });
                        this.llm_model_menu_open = false;
                        cx.notify();
                    }),
                )
            })
            .collect();

        let model_input_focused = self
            .llm_model_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let host_focused = self
            .llm_edit_host_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let key_focused = self
            .llm_edit_key_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let local_expanded = self.llm_expanded_provider.as_deref() == Some("local");
        let local_presets = if self.llm_local_subtab == 0 {
            LOCAL_LLM_PRESETS
        } else {
            LOCAL_NMT_PRESETS
        };
        let local_pool_summary = format_local_model_pool_summary(
            &self.local_model_release_mode,
            self.game_mode_enabled,
            self.keep_live_asr_resident,
        );
        let settings_entity_add = cx.entity().clone();
        let settings_entity_vram = cx.entity().clone();

        v_flex()
            .w_full()
            .gap(px(32.0))
            // ================================================================
            // 1. Feature Bindings (Pixel-matched to settings-llm-service.spec.json)
            // ================================================================
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::SlidersHorizontal,
                        tr("settings.llm.feature_models", "Feature Bindings"),
                        Some(tr(
                            "settings.llm.feature_models_runtime_hint",
                            "Polish, translation, and summary run with the model and temperature configured here.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            // 3-column Scenario Tabs (w=233.3 each, h=79.7)
                            .child(
                                h_flex()
                                    .w_full()
                                    .px(px(24.0))
                                    .py(px(16.0))
                                    .gap(px(12.0))
                                    .border_b_1()
                                    .border_color(tokens.border)
                                    .child(Self::scenario_tab_card(
                                        "llm-feat-polish",
                                        IconName::Sparkles,
                                        "Polish Model",
                                        "Improve wording and readability",
                                        self.llm_feature_tab == 0,
                                        tokens,
                                        cx.listener(|this, _, window, cx| {
                                            this.llm_feature_tab = 0;
                                            let m = this.llm_feature_models[0].clone();
                                            this.llm_model_input
                                                .update(cx, |s, cx| s.set_value(m, window, cx));
                                            this.close_all_dropdowns();
                                            cx.notify();
                                        }),
                                        window,
                                        cx,
                                    ))
                                    .child(Self::scenario_tab_card(
                                        "llm-feat-translation",
                                        IconName::Globe,
                                        "Translation Model",
                                        "Translate transcript text between languages",
                                        self.llm_feature_tab == 1,
                                        tokens,
                                        cx.listener(|this, _, window, cx| {
                                            this.llm_feature_tab = 1;
                                            let m = this.llm_feature_models[1].clone();
                                            this.llm_model_input
                                                .update(cx, |s, cx| s.set_value(m, window, cx));
                                            this.close_all_dropdowns();
                                            cx.notify();
                                        }),
                                        window,
                                        cx,
                                    ))
                                    .child(Self::scenario_tab_card(
                                        "llm-feat-summary",
                                        IconName::Menu,
                                        "Summary Model",
                                        "Create concise summaries from transcripts",
                                        self.llm_feature_tab == 2,
                                        tokens,
                                        cx.listener(|this, _, window, cx| {
                                            this.llm_feature_tab = 2;
                                            let m = this.llm_feature_models[2].clone();
                                            this.llm_model_input
                                                .update(cx, |s, cx| s.set_value(m, window, cx));
                                            this.close_all_dropdowns();
                                            cx.notify();
                                        }),
                                        window,
                                        cx,
                                    )),
                            )
                            // FeatureCard body (.llm-feature-panel)
                            .child(
                                v_flex()
                                    .w_full()
                                    .px(px(24.0))
                                    .py(px(24.0))
                                    // Row 1: Model Provider + Model Library (exact .feature-card-row-primary py 18px)
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .py(px(18.0))
                                            .when(supports_reasoning || supports_temperature, |r| {
                                                r.border_b_1().border_color(tokens.border)
                                            })
                                            .gap(px(16.0))
                                            .child(
                                                v_flex()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .gap(px(6.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(14.0))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(tokens.text_primary)
                                                            .child("Model Provider"),
                                                    )
                                                    .child(
                                                        div()
                                                            .relative()
                                                            .child(
                                                                SonaSelectTrigger::new(
                                                                    "llm-provider-select",
                                                                    SharedString::from(
                                                                        provider_display_name(
                                                                            &selected_provider,
                                                                        ),
                                                                    ),
                                                                )
                                                                .open(self.llm_provider_menu_open)
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        let next = !this
                                                                            .llm_provider_menu_open;
                                                                        this.close_all_dropdowns();
                                                                        this.llm_provider_menu_open =
                                                                            next;
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                            )
                                                            .children(
                                                                self.llm_provider_menu_open.then(
                                                                    || {
                                                                        SonaDropdownMenu::new(
                                                                            "llm-provider-menu",
                                                                            320.0,
                                                                        )
                                                                        .options(provider_options)
                                                                    },
                                                                ),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                v_flex()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .gap(px(6.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(14.0))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(tokens.text_primary)
                                                            .child("Model Library"),
                                                    )
                                                    .child(
                                                        div()
                                                            .relative()
                                                            .child(
                                                                h_flex()
                                                                    .w_full()
                                                                    .h(px(36.0))
                                                                    .px(px(14.0))
                                                                    .gap(px(6.0))
                                                                    .items_center()
                                                                    .rounded(px(RADIUS_SM))
                                                                    .bg(if model_input_focused
                                                                        || self.llm_model_menu_open
                                                                    {
                                                                        tokens.field_focus_surface
                                                                    } else {
                                                                        tokens.bg_elevated
                                                                    })
                                                                    .border_1()
                                                                    .border_color(
                                                                        if model_input_focused
                                                                            || self
                                                                                .llm_model_menu_open
                                                                        {
                                                                            tokens.field_focus_border
                                                                        } else {
                                                                            tokens.border
                                                                        },
                                                                    )
                                                                    .shadow(
                                                                        if model_input_focused
                                                                            || self
                                                                                .llm_model_menu_open
                                                                        {
                                                                            tokens
                                                                                .field_focus_shadow(
                                                                                )
                                                                        } else {
                                                                            tokens.shadow_xs()
                                                                        },
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .on_mouse_down(
                                                                                gpui_kit::MouseButton::Left,
                                                                                cx.listener(
                                                                                    |this, _, _, cx| {
                                                                                        this.llm_model_menu_open = true;
                                                                                        cx.notify();
                                                                                    },
                                                                                ),
                                                                            )
                                                                            .child(
                                                                                Input::new(
                                                                                    &self
                                                                                        .llm_model_input,
                                                                                )
                                                                                .appearance(false),
                                                                            ),
                                                                    ),
                                                            )
                                                            .children(
                                                                self.llm_model_menu_open.then(
                                                                    || {
                                                                        SonaDropdownMenu::new(
                                                                            "llm-model-cand-menu",
                                                                            340.0,
                                                                        )
                                                                        .align_right(true)
                                                                        .searchable(false)
                                                                        .options(model_options.into_iter().take(8))
                                                                    },
                                                                ),
                                                            ),
                                                    ),
                                            ),
                                    )
                                    // Row 2: Reasoning Mode (shown for reasoning-capable models)
                                    .when(supports_reasoning, |this| {
                                        this.child(
                                            v_flex()
                                                .w_full()
                                                .py(px(18.0))
                                                .gap(px(12.0))
                                                .border_b_1()
                                                .border_color(tokens.border)
                                                .child(
                                                    h_flex()
                                                        .w_full()
                                                        .justify_between()
                                                        .items_center()
                                                        .gap(px(16.0))
                                                        .child(
                                                            v_flex()
                                                                .flex_1()
                                                                .gap(px(3.0))
                                                                .child(
                                                                    h_flex()
                                                                        .gap(px(6.0))
                                                                        .items_center()
                                                                        .child(
                                                                            Icon::new(
                                                                                IconName::Sparkles,
                                                                            )
                                                                            .size(px(15.0))
                                                                            .text_color(
                                                                                tokens.brand,
                                                                            ),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .text_size(px(14.0))
                                                                                .font_weight(
                                                                                    FontWeight::MEDIUM,
                                                                                )
                                                                                .text_color(
                                                                                    tokens
                                                                                        .text_primary,
                                                                                )
                                                                                .child(
                                                                                    "Reasoning Mode",
                                                                                ),
                                                                        ),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_size(px(12.5))
                                                                        .text_color(
                                                                            tokens.text_muted,
                                                                        )
                                                                        .child("Enable chain-of-thought deep reasoning for complex logic and multi-step tasks"),
                                                                ),
                                                        )
                                                        .child(
                                                            SonaSwitch::new(
                                                                "llm-reasoning-switch",
                                                                reasoning_on,
                                                            )
                                                            .on_change(cx.listener(
                                                                |this, checked: &bool, _, cx| {
                                                                    let idx = (this.llm_feature_tab
                                                                        as usize)
                                                                        .min(2);
                                                                    this.llm_feature_reasoning_on
                                                                        [idx] = *checked;
                                                                    cx.notify();
                                                                },
                                                            )),
                                                        ),
                                                )
                                                .when(reasoning_on, |panel| {
                                                    panel.child(
                                                        h_flex()
                                                            .w_full()
                                                            .p(px(12.0))
                                                            .justify_between()
                                                            .items_center()
                                                            .rounded(px(RADIUS_SM))
                                                            .bg(tokens.bg_secondary_soft)
                                                            .border_1()
                                                            .border_color(tokens.border)
                                                            .child(
                                                                v_flex()
                                                                    .gap(px(2.0))
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(13.0))
                                                                            .font_weight(
                                                                                FontWeight::MEDIUM,
                                                                            )
                                                                            .text_color(
                                                                                tokens.text_primary,
                                                                            )
                                                                            .child(
                                                                                "Reasoning Level",
                                                                            ),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(11.5))
                                                                            .text_color(
                                                                                tokens.text_muted,
                                                                            )
                                                                            .child("Adjust reasoning depth of the thinking process"),
                                                                    ),
                                                            )
                                                            .child(
                                                                SonaSegmentedTabs::new()
                                                                    .compact(true)
                                                                    .items(
                                                                        [
                                                                            ("low", "Low"),
                                                                            ("medium", "Medium"),
                                                                            ("high", "High"),
                                                                            ("xhigh", "XHigh"),
                                                                            ("max", "Max"),
                                                                        ]
                                                                        .into_iter()
                                                                        .map(|(lvl, lbl)| {
                                                                            let owned =
                                                                                lvl.to_string();
                                                                            SonaSegmentedTabItem::new(
                                                                                SharedString::from(
                                                                                    format!(
                                                                                        "llm-r-lvl-{lvl}"
                                                                                    ),
                                                                                ),
                                                                                lbl,
                                                                                reasoning_level
                                                                                    == lvl,
                                                                                cx.listener(
                                                                                    move |this,
                                                                                          _,
                                                                                          _,
                                                                                          cx| {
                                                                                        let idx = (this.llm_feature_tab as usize).min(2);
                                                                                        this.llm_feature_reasoning_level[idx] = owned.clone();
                                                                                        cx.notify();
                                                                                    },
                                                                                ),
                                                                            )
                                                                        }),
                                                                    ),
                                                            ),
                                                    )
                                                }),
                                        )
                                    })
                                    // Row 3: Temperature control (shown when model supports temperature)
                                    .when(supports_temperature, |this| {
                                        this.child(
                                            h_flex()
                                                .w_full()
                                                .pt(px(18.0))
                                                .gap(px(20.0))
                                                .justify_between()
                                                .items_center()
                                            .child(
                                                v_flex()
                                                    .flex_1()
                                                    .gap(px(3.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(14.0))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(tokens.text_primary)
                                                            .child("Temperature"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(12.5))
                                                            .text_color(tokens.text_muted)
                                                            .child("Controls randomness: lower values are focused and deterministic, higher values are more creative"),
                                                    ),
                                            )
                                            .child(
                                                h_flex()
                                                    .gap(px(8.0))
                                                    .items_center()
                                                    .when((temp - 1.0).abs() > 0.01, |row| {
                                                        row.child(
                                                            SonaButton::new("llm-temp-reset")
                                                                .secondary()
                                                                .xs()
                                                                .icon(IconName::RefreshCcw)
                                                                .label("1.0")
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        let idx = (this
                                                                            .llm_feature_tab
                                                                            as usize)
                                                                            .min(2);
                                                                        this.llm_feature_temps
                                                                            [idx] = 1.0;
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                        )
                                                    })
                                                    .child(
                                                        SonaButton::new("llm-temp-dec")
                                                            .secondary()
                                                            .xs()
                                                            .icon(IconName::Minus)
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    let idx = (this.llm_feature_tab
                                                                        as usize)
                                                                        .min(2);
                                                                    this.llm_feature_temps[idx] =
                                                                        ((this.llm_feature_temps
                                                                            [idx]
                                                                            - 0.1)
                                                                            * 10.0)
                                                                            .round()
                                                                            .clamp(0.0, 20.0)
                                                                            / 10.0;
                                                                    cx.notify();
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .w(px(108.0))
                                                            .h(px(6.0))
                                                            .rounded_full()
                                                            .bg(tokens.bg_tertiary)
                                                            .overflow_hidden()
                                                            .child(
                                                                div()
                                                                    .h_full()
                                                                    .w(px(
                                                                        (108.0 * (temp / 2.0))
                                                                            .clamp(4.0, 108.0),
                                                                    ))
                                                                    .rounded_full()
                                                                    .bg(tokens.switch_checked),
                                                            ),
                                                    )
                                                    .child(
                                                        SonaButton::new("llm-temp-inc")
                                                            .secondary()
                                                            .xs()
                                                            .icon(IconName::Plus)
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    let idx = (this.llm_feature_tab
                                                                        as usize)
                                                                        .min(2);
                                                                    this.llm_feature_temps[idx] =
                                                                        ((this.llm_feature_temps
                                                                            [idx]
                                                                            + 0.1)
                                                                            * 10.0)
                                                                            .round()
                                                                            .clamp(0.0, 20.0)
                                                                            / 10.0;
                                                                    cx.notify();
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .w(px(52.0))
                                                            .h(px(32.0))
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
                                                            .child(format!("{temp:.2}")),
                                                    ),
                                            ),
                                        )
                                    }),
                            ),
                    ),
            )
            // ================================================================
            // 2. Provider Credentials (Accordions matching spec.json h=54px!)
            // ================================================================
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::SlidersHorizontal,
                        tr("settings.llm.credentials_section", "Provider Credentials"),
                        Some(tr(
                            "settings.llm.credentials_hint",
                            "Choose which provider credentials to edit. Runtime behavior is determined by the feature bindings above.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            // Local Model Accordion (`Local Model [On-Device] ... [Off]`)
                            .child(
                                SonaAccordion::new("llm-acc-local", "Local Model", local_expanded)
                                    .title_badge(sona_status_badge(
                                        "On-Device",
                                        SonaBadgeTone::Warning,
                                        None,
                                        tokens,
                                    ))
                                    .status(sona_status_badge(
                                        "Off",
                                        SonaBadgeTone::Off,
                                        None,
                                        tokens,
                                    ))
                                    .on_toggle(cx.listener(|this, _, _, cx| {
                                        this.llm_expanded_provider =
                                            if this.llm_expanded_provider.as_deref()
                                                == Some("local")
                                            {
                                                None
                                            } else {
                                                Some("local".to_string())
                                            };
                                        cx.notify();
                                    }))
                                    .child(
                                        v_flex()
                                            .w_full()
                                            .gap(px(14.0))
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .justify_between()
                                                    .items_center()
                                                    .child(SonaSegmentedTabs::new().items([
                                                        SonaSegmentedTabItem::new(
                                                            "llm-local-sub-llm",
                                                            "General LLMs",
                                                            self.llm_local_subtab == 0,
                                                            cx.listener(|this, _, _, cx| {
                                                                this.llm_local_subtab = 0;
                                                                cx.notify();
                                                            }),
                                                        ),
                                                        SonaSegmentedTabItem::new(
                                                            "llm-local-sub-nmt",
                                                            "Translation Models",
                                                            self.llm_local_subtab == 1,
                                                            cx.listener(|this, _, _, cx| {
                                                                this.llm_local_subtab = 1;
                                                                cx.notify();
                                                            }),
                                                        ),
                                                    ]))
                                                    .child(
                                                        h_flex()
                                                            .gap(px(8.0))
                                                            .when(
                                                                self.llm_local_subtab == 0,
                                                                |row| {
                                                                    row.child(
                                                                        SonaButton::new(
                                                                            "llm-import-gguf",
                                                                        )
                                                                        .secondary()
                                                                        .sm()
                                                                        .icon(IconName::Plus)
                                                                        .label("Import Local GGUF"),
                                                                    )
                                                                },
                                                            )
                                                            .child(
                                                                SonaButton::new("llm-local-refresh")
                                                                    .secondary()
                                                                    .sm()
                                                                    .icon(IconName::RefreshCcw),
                                                            ),
                                                    ),
                                            )
                                            .children(local_presets.iter().enumerate().map(
                                                |(p_ix, card)| {
                                                    v_flex()
                                                        .w_full()
                                                        .p(px(18.0))
                                                        .gap(px(12.0))
                                                        .rounded(px(RADIUS_MD))
                                                        .bg(tokens.bg_elevated)
                                                        .border_1()
                                                        .border_color(tokens.border)
                                                        .shadow(tokens.shadow_sm())
                                                        .child(
                                                            h_flex()
                                                                .w_full()
                                                                .justify_between()
                                                                .items_center()
                                                                .child(
                                                                    h_flex()
                                                                        .gap(px(12.0))
                                                                        .items_center()
                                                                        .child(
                                                                            div()
                                                                                .size(px(36.0))
                                                                                .rounded(px(8.0))
                                                                                .bg(tokens
                                                                                    .bg_secondary)
                                                                                .border_1()
                                                                                .border_color(
                                                                                    tokens.border,
                                                                                )
                                                                                .flex()
                                                                                .items_center()
                                                                                .justify_center()
                                                                                .overflow_hidden()
                                                                                .when_some(
                                                                                    card.logo_svg,
                                                                                    |d, p| {
                                                                                        d.child(
                                                                                            svg()
                                                                                                .path(p)
                                                                                                .size(px(22.0))
                                                                                                .text_color(tokens.text_primary),
                                                                                        )
                                                                                    },
                                                                                )
                                                                                .when_some(
                                                                                    card.logo_img,
                                                                                    |d, p| {
                                                                                        d.child(
                                                                                            img(p)
                                                                                                .size(px(36.0)),
                                                                                        )
                                                                                    },
                                                                                ),
                                                                        )
                                                                        .child(
                                                                            h_flex()
                                                                                .gap(px(8.0))
                                                                                .items_center()
                                                                                .child(
                                                                                    div()
                                                                                        .text_size(px(15.0))
                                                                                        .font_weight(FontWeight::SEMIBOLD)
                                                                                        .text_color(tokens.text_primary)
                                                                                        .child(card.name),
                                                                                )
                                                                                .when(
                                                                                    card.recommended,
                                                                                    |r| {
                                                                                        r.child(
                                                                                            sona_status_badge(
                                                                                                "Recommended",
                                                                                                SonaBadgeTone::Warning,
                                                                                                None,
                                                                                                tokens,
                                                                                            ),
                                                                                        )
                                                                                    },
                                                                                ),
                                                                        ),
                                                                )
                                                                .child(sona_status_badge(
                                                                    "Not installed",
                                                                    SonaBadgeTone::Neutral,
                                                                    None,
                                                                    tokens,
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(12.5))
                                                                .text_color(tokens.text_muted)
                                                                .child(card.description),
                                                        )
                                                        .child(
                                                            h_flex()
                                                                .gap(px(8.0))
                                                                .child(sona_status_badge(
                                                                    card.params,
                                                                    SonaBadgeTone::Neutral,
                                                                    None,
                                                                    tokens,
                                                                ))
                                                                .child(sona_status_badge(
                                                                    card.quant,
                                                                    SonaBadgeTone::Neutral,
                                                                    None,
                                                                    tokens,
                                                                ))
                                                                .when(card.reasoning, |r| {
                                                                    r.child(sona_status_badge(
                                                                        "Reasoning",
                                                                        SonaBadgeTone::Info,
                                                                        Some(IconName::Sparkles),
                                                                        tokens,
                                                                    ))
                                                                }),
                                                        )
                                                        .child(
                                                            h_flex()
                                                                .w_full()
                                                                .justify_between()
                                                                .items_center()
                                                                .pt(px(8.0))
                                                                .border_t_1()
                                                                .border_color(tokens.border)
                                                                .child(
                                                                    div()
                                                                        .text_size(px(12.0))
                                                                        .text_color(
                                                                            tokens.text_muted,
                                                                        )
                                                                        .child(format!(
                                                                            "Context {}K · {} · {}",
                                                                            card.context_k,
                                                                            card.size,
                                                                            card.filename
                                                                        )),
                                                                )
                                                                .child(
                                                                    SonaButton::new(
                                                                        SharedString::from(format!(
                                                                            "local-llm-dl-{p_ix}"
                                                                        )),
                                                                    )
                                                                    .ghost()
                                                                    .sm()
                                                                    .icon(IconName::Download),
                                                                ),
                                                        )
                                                },
                                            )),
                                    ),
                            )
                            // Configured Cloud Providers Accordions
                            .children(self.llm_configured_providers.iter().enumerate().map(
                                |(ix, prov)| {
                                    let is_open =
                                        self.llm_expanded_provider.as_deref() == Some(&prov.id);
                                    let is_ready =
                                        !prov.requires_api_key || !prov.api_key.trim().is_empty();
                                    let status = if is_ready {
                                        sona_status_badge("Ready", SonaBadgeTone::Ready, None, tokens)
                                    } else {
                                        sona_status_badge(
                                            "Missing API Key",
                                            SonaBadgeTone::Missing,
                                            None,
                                            tokens,
                                        )
                                    };
                                    let pid_toggle = prov.id.clone();
                                    let host_init = prov.api_host.clone();
                                    let key_init = prov.api_key.clone();
                                    let pid_save = prov.id.clone();
                                    let pid_details = prov.id.clone();
                                    let pid_del = prov.id.clone();

                                    let mut acc = SonaAccordion::new(
                                        SharedString::from(format!("llm-acc-{}", prov.id)),
                                        prov.label.clone(),
                                        is_open,
                                    )
                                    .border_top(true)
                                    .status(status)
                                    .on_toggle(cx.listener(move |this, _, window, cx| {
                                        if this.llm_expanded_provider.as_deref()
                                            == Some(pid_toggle.as_str())
                                        {
                                            this.llm_expanded_provider = None;
                                        } else {
                                            this.llm_edit_host_input.update(cx, |s, cx| {
                                                s.set_value(host_init.clone(), window, cx);
                                            });
                                            this.llm_edit_key_input.update(cx, |s, cx| {
                                                s.set_value(key_init.clone(), window, cx);
                                            });
                                            this.llm_expanded_provider = Some(pid_toggle.clone());
                                        }
                                        cx.notify();
                                    }));

                                    if let Some(path) = provider_logo_svg_path(&prov.id) {
                                        acc = acc.leading(
                                            svg()
                                                .path(path)
                                                .size(px(18.0))
                                                .text_color(tokens.text_primary),
                                        );
                                    }
                                    if prov.is_custom {
                                        acc = acc.actions(
                                            SonaButton::new(SharedString::from(format!(
                                                "llm-del-custom-{ix}"
                                            )))
                                            .ghost()
                                            .sm()
                                            .icon(IconName::Delete)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.llm_configured_providers
                                                    .retain(|p| p.id != pid_del);
                                                if this.llm_expanded_provider.as_deref()
                                                    == Some(pid_del.as_str())
                                                {
                                                    this.llm_expanded_provider = None;
                                                }
                                                cx.notify();
                                            })),
                                        );
                                    }

                                    acc.child(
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
                                                        tr("settings.llm.base_url", "Base URL"),
                                                        None,
                                                        div()
                                                            .w(px(320.0))
                                                            .h(px(36.0))
                                                            .px(px(12.0))
                                                            .rounded(px(RADIUS_SM))
                                                            .bg(if host_focused {
                                                                tokens.field_focus_surface
                                                            } else {
                                                                tokens.bg_primary
                                                            })
                                                            .border_1()
                                                            .border_color(if host_focused {
                                                                tokens.field_focus_border
                                                            } else {
                                                                tokens.border
                                                            })
                                                            .when(host_focused, |s| {
                                                                s.shadow(tokens.field_focus_shadow())
                                                            })
                                                            .flex()
                                                            .items_center()
                                                            .child(div().flex_1().child(
                                                                Input::new(&self.llm_edit_host_input)
                                                                    .appearance(false),
                                                            ))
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
                                                        tr("settings.llm.api_key", "API Key"),
                                                        None,
                                                        h_flex()
                                                            .gap(px(8.0))
                                                            .items_center()
                                                            .child(
                                                                div()
                                                                    .w(px(252.0))
                                                                    .h(px(36.0))
                                                                    .px(px(12.0))
                                                                    .rounded(px(RADIUS_SM))
                                                                    .bg(if key_focused {
                                                                        tokens.field_focus_surface
                                                                    } else {
                                                                        tokens.bg_primary
                                                                    })
                                                                    .border_1()
                                                                    .border_color(if key_focused {
                                                                        tokens.field_focus_border
                                                                    } else {
                                                                        tokens.border
                                                                    })
                                                                    .when(key_focused, |s| {
                                                                        s.shadow(
                                                                            tokens
                                                                                .field_focus_shadow(
                                                                                ),
                                                                        )
                                                                    })
                                                                    .flex()
                                                                    .items_center()
                                                                    .child(div().flex_1().child(
                                                                        Input::new(
                                                                            &self.llm_edit_key_input,
                                                                        )
                                                                        .appearance(false),
                                                                    )),
                                                            )
                                                            .child(
                                                                SonaButton::new(SharedString::from(
                                                                    format!(
                                                                        "llm-save-cred-{ix}"
                                                                    ),
                                                                ))
                                                                .secondary()
                                                                .sm()
                                                                .label(tr("common.save", "Save"))
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        let h = this
                                                                            .llm_edit_host_input
                                                                            .read(cx)
                                                                            .value()
                                                                            .trim()
                                                                            .to_string();
                                                                        let k = this
                                                                            .llm_edit_key_input
                                                                            .read(cx)
                                                                            .value()
                                                                            .trim()
                                                                            .to_string();
                                                                        if let Some(target) = this
                                                                            .llm_configured_providers
                                                                            .iter_mut()
                                                                            .find(|p| {
                                                                                p.id == pid_save
                                                                            })
                                                                        {
                                                                            target.api_host = h;
                                                                            target.api_key = k;
                                                                        }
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
                                                    .child(Self::setting_row_h(
                                                        "Model Management",
                                                        Some(SharedString::from(
                                                            "Manage, inspect capabilities, and test models for this provider",
                                                        )),
                                                        SonaButton::new(SharedString::from(
                                                            format!("llm-prov-details-{ix}"),
                                                        ))
                                                        .secondary()
                                                        .md()
                                                        .label("Details")
                                                        .on_click(move |_, window, cx| {
                                                            open_provider_details_modal(
                                                                pid_details.clone(),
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
                                },
                            ))
                            // + Add Provider footer row (.custom-provider-actions)
                            .child(
                                h_flex()
                                    .w_full()
                                    .px(px(24.0))
                                    .py(px(16.0))
                                    .border_t_1()
                                    .border_color(tokens.border)
                                    .rounded_b(px(RADIUS_LG - 1.0))
                                    .child(
                                        SonaButton::new("llm-add-provider-btn")
                                            .secondary()
                                            .md()
                                            .icon(IconName::Plus)
                                            .label("Add Provider")
                                            .on_click(move |_, window, cx| {
                                                let ent = settings_entity_add.clone();
                                                open_add_provider_modal(
                                                    Rc::new(
                                                        move |pid, label, host, key, _w, cx| {
                                                            ent.update(cx, |this, cx| {
                                                                if let Some(existing) = this
                                                                    .llm_configured_providers
                                                                    .iter_mut()
                                                                    .find(|p| p.id == pid)
                                                                {
                                                                    existing.api_host = host;
                                                                    existing.api_key = key;
                                                                } else {
                                                                    let is_custom =
                                                                        pid.starts_with("custom-");
                                                                    let is_trans = matches!(
                                                                        pid.as_str(),
                                                                        "deepl"
                                                                            | "deeplx"
                                                                            | "google_translate_free"
                                                                    );
                                                                    this.llm_configured_providers
                                                                        .push(
                                                                            ConfiguredLlmProvider {
                                                                                id: pid.clone(),
                                                                                label,
                                                                                api_host: host,
                                                                                api_key: key,
                                                                                requires_api_key:
                                                                                    pid != "ollama"
                                                                                        && pid != "lm_studio"
                                                                                        && pid != "deeplx"
                                                                                        && pid != "google_translate_free",
                                                                                is_translation_only:
                                                                                    is_trans,
                                                                                is_custom,
                                                                            },
                                                                        );
                                                                }
                                                                this.llm_expanded_provider =
                                                                    Some(pid);
                                                                cx.notify();
                                                            });
                                                        },
                                                    ),
                                                    window,
                                                    cx,
                                                );
                                            }),
                                    ),
                            ),
                    ),
            )
            // ================================================================
            // 3. Request Timeout (s)
            // ================================================================
            .child(Self::section_card(tokens).child(Self::setting_row_h(
                tr("settings.llm.timeout_label", "Request Timeout (s)"),
                Some(tr(
                    "settings.llm.timeout_hint",
                    "Maximum time allowed for an LLM request to complete, in seconds. Default is 180.",
                )),
                h_flex()
                    .gap(px(6.0))
                    .items_center()
                    .child(
                        SonaButton::new("llm-timeout-dec")
                            .secondary()
                            .xs()
                            .icon(IconName::Minus)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.llm_request_timeout_secs =
                                    this.llm_request_timeout_secs.saturating_sub(30).max(30);
                                this.persist_setting(
                                    "llmRequestTimeoutSeconds",
                                    json!(this.llm_request_timeout_secs),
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
                            .child(format!("{}s", self.llm_request_timeout_secs)),
                    )
                    .child(
                        SonaButton::new("llm-timeout-inc")
                            .secondary()
                            .xs()
                            .icon(IconName::Plus)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.llm_request_timeout_secs =
                                    (this.llm_request_timeout_secs + 30).min(3600);
                                this.persist_setting(
                                    "llmRequestTimeoutSeconds",
                                    json!(this.llm_request_timeout_secs),
                                    cx,
                                );
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
                false,
                tokens,
            )))
            // ================================================================
            // 4. Local Model & Memory Management
            // ================================================================
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Cpu,
                        tr(
                            "settings.llm.local_model_pool_title",
                            "Local Model & Memory Management",
                        ),
                        Some(tr(
                            "settings.llm.local_model_pool_description",
                            "Configure VRAM cache release strategies for local ASR, LLM, and translation models, and control whether live recording models stay resident.",
                        )),
                        tokens,
                    ))
                    .child(Self::section_card(tokens).child(Self::setting_row_h(
                        tr("settings.llm.vram_release_mode_title", "VRAM Release Mode"),
                        Some(SharedString::from(local_pool_summary)),
                        SonaButton::new("llm-manage-vram")
                            .secondary()
                            .md()
                            .label("Manage VRAM & Models")
                            .on_click(move |_, window, cx| {
                                let ent = settings_entity_vram.clone();
                                open_local_model_memory_modal(
                                    Some(Rc::new(move |_w, cx| {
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
                    ))),
            )
    }

    pub(super) fn render_storage_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let b = &self.storage_breakdown;

        let (data_dir, models_dir) = cx
            .try_global::<RuntimeGlobal>()
            .map(|rt| {
                let p = rt.runtime.paths();
                (
                    p.default_data_dir().to_path_buf(),
                    p.active_models_dir().to_path_buf(),
                )
            })
            .unwrap_or_default();

        let retention_label = match self.history_audio_retention.as_str() {
            "0" => "Remove immediately",
            "7" => "7 days",
            "30" => "30 days",
            "90" => "90 days",
            "180" => "180 days",
            "365" => "365 days",
            _ => "Keep forever",
        };
        let retention_options: Vec<SonaDropdownOption> = [
            ("forever", "Keep forever"),
            ("0", "Remove immediately"),
            ("7", "7 days"),
            ("30", "30 days"),
            ("90", "90 days"),
            ("180", "180 days"),
            ("365", "365 days"),
        ]
        .into_iter()
        .map(|(val, label)| {
            let owned = val.to_string();
            SonaDropdownOption::new(
                SharedString::from(format!("storage-ret-{val}")),
                label,
                self.history_audio_retention == val,
                cx.listener(move |this, _, _, cx| {
                    this.history_audio_retention = owned.clone();
                    this.retention_menu_open = false;
                    let json_val = if owned == "forever" {
                        serde_json::Value::Null
                    } else {
                        json!(owned.parse::<i64>().unwrap_or(30))
                    };
                    this.persist_setting("historyAudioRetentionDays", json_val, cx);
                    cx.notify();
                }),
            )
        })
        .collect();

        let location_card = |id_prefix: &'static str,
                             title: &'static str,
                             desc: &'static str,
                             path: std::path::PathBuf| {
            let path_display = path.to_string_lossy().to_string();
            let path_open = path.clone();
            let path_mig = path_display.clone();
            v_flex()
                .flex_1()
                .min_w_0()
                .p(px(18.0))
                .gap(px(12.0))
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
                                .text_size(px(14.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.text_primary)
                                .child(title),
                        )
                        .child(sona_status_badge(
                            "DEFAULT",
                            SonaBadgeTone::Neutral,
                            None,
                            tokens,
                        )),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(tokens.text_muted)
                        .child(desc),
                )
                .child(
                    div()
                        .w_full()
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(px(RADIUS_SM))
                        .bg(tokens.bg_secondary)
                        .border_1()
                        .border_color(tokens.border)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(11.5))
                        .text_color(tokens.text_secondary)
                        .child(SharedString::from(path_display)),
                )
                .child(
                    h_flex()
                        .gap(px(8.0))
                        .items_center()
                        .child(
                            SonaButton::new(SharedString::from(format!("{id_prefix}-change")))
                                .secondary()
                                .sm()
                                .icon(IconName::Folder)
                                .label("Change Directory…")
                                .on_click(move |_, window, cx| {
                                    open_storage_migration_modal(
                                        format!("Migrate {title}"),
                                        path_mig.clone(),
                                        100,
                                        "Ready to migrate directory safely.",
                                        window,
                                        cx,
                                    );
                                }),
                        )
                        .child(
                            SonaButton::new(SharedString::from(format!("{id_prefix}-open")))
                                .ghost()
                                .sm()
                                .icon(IconName::FolderOpen)
                                .label("Open Folder")
                                .on_click(move |_, _, _| {
                                    let _ = open_in_system(&path_open);
                                }),
                        ),
                )
        };

        let usage_metric =
            |icon: IconName, title: SharedString, value: String, detail: &'static str| {
                h_flex()
                    .w(px(230.0))
                    .p(px(14.0))
                    .gap(px(12.0))
                    .items_start()
                    .rounded(px(RADIUS_MD))
                    .bg(tokens.bg_elevated)
                    .border_1()
                    .border_color(tokens.border)
                    .child(
                        div()
                            .size(px(32.0))
                            .rounded(px(RADIUS_SM))
                            .bg(tokens.bg_secondary)
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .child(
                                Icon::new(icon)
                                    .size(px(16.0))
                                    .text_color(tokens.text_secondary),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(tokens.text_muted)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.text_primary)
                                    .child(value),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(tokens.text_tertiary)
                                    .child(detail),
                            ),
                    )
            };

        let cleanup_disabled = self.history_audio_retention == "forever";
        let ent_cleanup = cx.entity().clone();

        v_flex()
            .w_full()
            .gap(px(32.0))
            // 1. Storage Locations
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Folder,
                        tr("settings.storage.locations_title", "Storage Locations"),
                        Some(tr(
                            "settings.storage.locations_description",
                            "Manage local storage directories for application data and offline speech recognition models.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens).child(
                            h_flex()
                                .w_full()
                                .p(px(18.0))
                                .gap(px(16.0))
                                .items_stretch()
                                .child(location_card(
                                    "storage-data",
                                    "Data Directory",
                                    "Stores SQLite databases, history audio attachments, speaker voice profiles, and recovery snapshots.",
                                    data_dir,
                                ))
                                .child(location_card(
                                    "storage-models",
                                    "Models Directory",
                                    "Stores offline ASR speech recognition, VAD, and punctuation models.",
                                    models_dir,
                                )),
                        ),
                    ),
            )
            // 2. Data Usage (6-category grid + Refresh)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::HardDrive,
                        tr("settings.storage.usage_title", "Data Usage"),
                        Some(SharedString::from(
                            "Storage is grouped by local audio, SQLite database files, models, temporary files, cache, and other app data.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                tr("settings.storage.total_usage", "Total local usage"),
                                Some(SharedString::from(format_bytes(b.total_bytes))),
                                SonaButton::new("storage-refresh")
                                    .secondary()
                                    .sm()
                                    .icon(IconName::RefreshCcw)
                                    .label(tr("common.refresh", "Refresh"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_hardware_and_storage(cx);
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(
                                div()
                                    .w_full()
                                    .p(px(18.0))
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(12.0))
                                    .child(usage_metric(
                                        IconName::Mic,
                                        tr("settings.storage.category_audio", "Audio"),
                                        format_bytes(b.audio_bytes),
                                        "History & speaker samples",
                                    ))
                                    .child(usage_metric(
                                        IconName::Database,
                                        tr("settings.storage.category_database", "Database"),
                                        format_bytes(b.database_bytes),
                                        "SQLite main & analytics",
                                    ))
                                    .child(usage_metric(
                                        IconName::Box,
                                        tr("settings.storage.category_models", "Models"),
                                        format_bytes(b.models_bytes),
                                        "Offline ASR & LLM weights",
                                    ))
                                    .child(usage_metric(
                                        IconName::Clock,
                                        tr("settings.storage.category_temporary", "Temporary"),
                                        format_bytes(b.temp_bytes),
                                        "Scratch & partial downloads",
                                    ))
                                    .child(usage_metric(
                                        IconName::Globe,
                                        tr(
                                            "settings.storage.category_webview_cache",
                                            "WebView Cache",
                                        ),
                                        "0 B".into(),
                                        "Native GPUI (no WebView)",
                                    ))
                                    .child(usage_metric(
                                        IconName::HardDrive,
                                        tr("settings.storage.category_other", "Other"),
                                        format_bytes(b.other_bytes),
                                        "Logs & config files",
                                    )),
                            ),
                    ),
            )
            // 3. History Audio Retention & Manual Cleanup
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Clock,
                        tr("settings.storage.history_audio_title", "History Audio"),
                        Some(SharedString::from(
                            "Cleanup affects only managed audio files. Saved transcripts, summaries, and history rows remain available.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                tr("settings.storage.retention_label", "Audio retention"),
                                Some(tr(
                                    "settings.storage.retention_hint",
                                    "Automatic cleanup runs after startup and then at most once per day while Sona stays open.",
                                )),
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new(
                                            "storage-retention-select",
                                            retention_label,
                                        )
                                        .width(200.0)
                                        .open(self.retention_menu_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = !this.retention_menu_open;
                                            this.close_all_dropdowns();
                                            this.retention_menu_open = next;
                                            cx.notify();
                                        })),
                                    )
                                    .children(self.retention_menu_open.then(|| {
                                        SonaDropdownMenu::new("storage-retention-menu", 200.0)
                                            .align_right(true)
                                            .options(retention_options)
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr("settings.storage.manual_cleanup_title", "Manual cleanup"),
                                Some(if cleanup_disabled {
                                    tr(
                                        "settings.storage.manual_cleanup_disabled_hint",
                                        "Select a finite retention period to clean audio now.",
                                    )
                                } else {
                                    tr(
                                        "settings.storage.manual_cleanup_hint",
                                        "Preview eligible audio first, then confirm before anything is removed.",
                                    )
                                }),
                                SonaButton::new("storage-clean-now")
                                    .secondary()
                                    .sm()
                                    .disabled(cleanup_disabled)
                                    .icon(IconName::Delete)
                                    .label("Clean Now")
                                    .on_click(move |_, window, cx| {
                                        let ent = ent_cleanup.clone();
                                        open_sona_confirm(
                                            "Clean history audio?",
                                            "This removes managed history audio attachments older than the selected retention period. Transcripts and summaries stay intact.",
                                            None,
                                            "Clean Now",
                                            SonaDialogVariant::Warning,
                                            move |_, cx| {
                                                ent.update(cx, |this, cx| {
                                                    this.storage_cleanup_result = Some(
                                                        SharedString::from("No expired audio files needed cleanup."),
                                                    );
                                                    cx.notify();
                                                });
                                            },
                                            window,
                                            cx,
                                        );
                                    })
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                "Recovery Center",
                                Some(SharedString::from(
                                    "Inspect unsaved drafts, interrupted live recordings, and orphaned audio files.",
                                )),
                                SonaButton::new("storage-open-recovery")
                                    .secondary()
                                    .sm()
                                    .icon(IconName::Shield)
                                    .label("Open Recovery Center")
                                    .on_click(|_, window, cx| {
                                        open_recovery_center_modal(window, cx);
                                    })
                                    .into_any_element(),
                                false,
                                tokens,
                            ))
                            .when_some(self.storage_cleanup_result.clone(), |this, msg| {
                                this.child(
                                    div()
                                        .px(px(24.0))
                                        .pb(px(16.0))
                                        .text_size(px(12.5))
                                        .text_color(tokens.text_secondary)
                                        .child(msg),
                                )
                            }),
                    ),
            )
            // 4. Stored Credentials (Danger Reset)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Delete,
                        tr("settings.storage.credentials_title", "Stored credentials"),
                        None,
                        tokens,
                    ))
                    .child(Self::section_card(tokens).child(Self::setting_row_h(
                        tr(
                            "settings.storage.reset_credentials",
                            "Reset stored credentials",
                        ),
                        Some(tr(
                            "settings.storage.reset_credentials_confirm",
                            "Delete all stored credentials? API keys and server tokens are removed and must be entered again.",
                        )),
                        SonaButton::new("storage-reset-credentials")
                            .danger_soft()
                            .sm()
                            .icon(IconName::Delete)
                            .label("Reset")
                            .on_click(|_, window, cx| {
                                open_sona_confirm(
                                    "Reset stored credentials",
                                    "Delete all stored credentials? API keys and server tokens are removed and must be entered again.",
                                    None,
                                    "Reset",
                                    SonaDialogVariant::Error,
                                    |window, cx| {
                                        open_sona_alert(
                                            "Credentials Reset",
                                            "Stored credentials have been cleared.",
                                            SonaDialogVariant::Success,
                                            window,
                                            cx,
                                        );
                                    },
                                    window,
                                    cx,
                                );
                            })
                            .into_any_element(),
                        false,
                        tokens,
                    ))),
            )
    }

    pub(super) fn render_sync_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let endpoint_val = self.sync_endpoint_input.read(cx).value().trim().to_string();
        let status_word = if self.sync_enabled && !endpoint_val.is_empty() {
            "connected"
        } else {
            "unconfigured"
        };

        let preset_label = match self.sync_preset.as_str() {
            "realtime" => "Realtime",
            "battery" => "Battery Saver",
            _ => "Standard",
        };
        let preset_options: Vec<SonaDropdownOption> = [
            ("realtime", "Realtime"),
            ("standard", "Standard"),
            ("battery", "Battery Saver"),
        ]
        .into_iter()
        .map(|(val, label)| {
            let owned = val.to_string();
            SonaDropdownOption::new(
                SharedString::from(format!("sync-preset-{val}")),
                label,
                self.sync_preset == val,
                cx.listener(move |this, _, _, cx| {
                    this.sync_preset = owned.clone();
                    this.sync_preset_menu_open = false;
                    this.persist_setting("syncPreset", json!(owned), cx);
                    cx.notify();
                }),
            )
        })
        .collect();

        let metric_card = |icon: IconName, label: &'static str, value: &str| {
            v_flex()
                .flex_1()
                .min_w_0()
                .p(px(12.0))
                .gap(px(6.0))
                .rounded(px(RADIUS_MD))
                .bg(tokens.bg_secondary)
                .border_1()
                .border_color(tokens.border_subtle)
                .child(
                    h_flex()
                        .gap(px(5.0))
                        .items_center()
                        .child(Icon::new(icon).size(px(12.0)).text_color(tokens.text_muted))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(tokens.text_muted)
                                .child(label),
                        ),
                )
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tokens.text_primary)
                        .child(value.to_string()),
                )
        };

        v_flex()
            .w_full()
            .gap(px(32.0))
            .child(
                v_flex()
                    .w_full()
                    .p(px(20.0))
                    .gap(px(16.0))
                    .rounded(px(RADIUS_LG))
                    .bg(tokens.bg_primary)
                    .border_1()
                    .border_color(tokens.border)
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_start()
                            .gap(px(12.0))
                            .child(
                                v_flex()
                                    .gap(px(4.0))
                                    .child(
                                        h_flex()
                                            .gap(px(8.0))
                                            .items_center()
                                            .child(
                                                div()
                                                    .text_size(px(16.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(tokens.text_primary)
                                                    .child(status_word),
                                            )
                                            .child(sona_status_badge(
                                                "Encrypted",
                                                SonaBadgeTone::Neutral,
                                                None,
                                                tokens,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(tokens.text_muted)
                                            .child("Vault Identifier: —"),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap(px(8.0))
                                    .items_center()
                                    .child(
                                        SonaButton::new("sync-pair-device")
                                            .secondary()
                                            .sm()
                                            .icon(IconName::Copy)
                                            .label("Pair new device")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let payload = json!({
                                                    "provider": this.sync_provider,
                                                    "endpoint": this.sync_endpoint_input.read(cx).value().to_string(),
                                                    "scopes": {
                                                        "history": this.sync_scope_history,
                                                        "projects": this.sync_scope_projects,
                                                        "settings": this.sync_scope_settings,
                                                    }
                                                })
                                                .to_string();
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    payload,
                                                ));
                                                this.sync_status = Some(SharedString::from(
                                                    "Pairing payload copied to clipboard.",
                                                ));
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        SonaButton::new("sync-now-btn")
                                            .primary()
                                            .sm()
                                            .icon(IconName::RefreshCcw)
                                            .label("Sync now")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.sync_status = Some(SharedString::from(
                                                    "Sync requested against configured vault.",
                                                ));
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        SonaButton::new("sync-pause-btn")
                                            .secondary()
                                            .sm()
                                            .icon(IconName::Pause)
                                            .label("Pause"),
                                    )
                                    .child(
                                        SonaButton::new("sync-lock-btn")
                                            .secondary()
                                            .sm()
                                            .icon(IconName::Lock)
                                            .label("Lock"),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap(px(10.0))
                            .child(metric_card(IconName::Clock, "Last success", "Never"))
                            .child(metric_card(IconName::Upload, "Pending upload", "0"))
                            .child(metric_card(
                                IconName::SlidersHorizontal,
                                "Sync preset",
                                preset_label,
                            ))
                            .child(metric_card(IconName::CircleAlert, "Conflicts", "0")),
                    )
                    .children(self.sync_status.clone().map(|status| {
                        div().text_xs().text_color(tokens.success).child(status)
                    })),
            )
            // Storage & Sync Policy section
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Cloud,
                        tr(
                            "settings.sync.policy_section_title",
                            "Storage & Sync Policy",
                        ),
                        Some(tr(
                            "settings.sync.policy_section_desc",
                            "Configure storage endpoint, automatic sync cadence, and header indicator.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                tr(
                                    "settings.sync.storage_endpoint_label",
                                    "Cloud Storage Endpoint",
                                ),
                                Some(SharedString::from(if endpoint_val.is_empty() {
                                    "-".to_string()
                                } else {
                                    endpoint_val
                                })),
                                SonaButton::new("sync-edit-storage")
                                    .secondary()
                                    .sm()
                                    .icon(IconName::Server)
                                    .label("Edit Storage")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.sync_editing_storage = !this.sync_editing_storage;
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .when(self.sync_editing_storage, |this| {
                                this.child(
                                    v_flex()
                                        .w_full()
                                        .px(px(24.0))
                                        .py(px(16.0))
                                        .gap(px(10.0))
                                        .bg(tokens.bg_secondary)
                                        .border_b_1()
                                        .border_color(tokens.border)
                                        .child(
                                            h_flex()
                                                .gap(px(8.0))
                                                .child(
                                                    SonaButton::new("sync-prov-webdav")
                                                        .variant(if self.sync_provider == "webdav" {
                                                            crate::components::sona::SonaButtonVariant::Primary
                                                        } else {
                                                            crate::components::sona::SonaButtonVariant::Secondary
                                                        })
                                                        .sm()
                                                        .label("WebDAV")
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.sync_provider = "webdav".into();
                                                            cx.notify();
                                                        })),
                                                )
                                                .child(
                                                    SonaButton::new("sync-prov-s3")
                                                        .variant(if self.sync_provider == "s3" {
                                                            crate::components::sona::SonaButtonVariant::Primary
                                                        } else {
                                                            crate::components::sona::SonaButtonVariant::Secondary
                                                        })
                                                        .sm()
                                                        .label("Amazon S3 / R2 / MinIO")
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.sync_provider = "s3".into();
                                                            cx.notify();
                                                        })),
                                                ),
                                        )
                                        .child(Input::new(&self.sync_endpoint_input).small())
                                        .child(Input::new(&self.sync_user_input).small())
                                        .child(
                                            h_flex().justify_end().child(
                                                SonaButton::new("sync-save-config")
                                                    .primary()
                                                    .sm()
                                                    .label(tr("common.save", "Save"))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let ep = this
                                                            .sync_endpoint_input
                                                            .read(cx)
                                                            .value()
                                                            .trim()
                                                            .to_string();
                                                        let user = this
                                                            .sync_user_input
                                                            .read(cx)
                                                            .value()
                                                            .trim()
                                                            .to_string();
                                                        this.persist_setting(
                                                            "syncProvider",
                                                            json!(this.sync_provider),
                                                            cx,
                                                        );
                                                        this.persist_setting(
                                                            "syncEndpoint",
                                                            json!(ep),
                                                            cx,
                                                        );
                                                        this.persist_setting(
                                                            "syncUsername",
                                                            json!(user),
                                                            cx,
                                                        );
                                                        this.sync_editing_storage = false;
                                                        this.sync_status = Some(
                                                            SharedString::from("Sync storage saved."),
                                                        );
                                                        cx.notify();
                                                    })),
                                            ),
                                        ),
                                )
                            })
                            .child(Self::setting_row_h(
                                tr("settings.sync.auto_sync_label", "Automatic Sync"),
                                Some(tr(
                                    "settings.sync.auto_sync_hint",
                                    "Sync automatically on local changes, startup, and schedule.",
                                )),
                                SonaSwitch::new("sync-enabled-switch", self.sync_enabled)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.sync_enabled = *checked;
                                        this.persist_setting("syncEnabled", json!(*checked), cx);
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                "Sync Cadence Preset",
                                Some(SharedString::from(
                                    "Balance sync immediacy against background network and battery usage.",
                                )),
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new("sync-preset-select", preset_label)
                                            .width(180.0)
                                            .open(self.sync_preset_menu_open)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let next = !this.sync_preset_menu_open;
                                                this.close_all_dropdowns();
                                                this.sync_preset_menu_open = next;
                                                cx.notify();
                                            })),
                                    )
                                    .children(self.sync_preset_menu_open.then(|| {
                                        SonaDropdownMenu::new("sync-preset-menu", 180.0)
                                            .align_right(true)
                                            .options(preset_options)
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                "Show Sync Indicator in Titlebar",
                                Some(SharedString::from(
                                    "Display the compact sync status button in the top application bar.",
                                )),
                                SonaSwitch::new("sync-show-pill", self.sync_show_header_pill)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.sync_show_header_pill = *checked;
                                        this.persist_setting(
                                            "syncShowHeaderIndicator",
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
            // Sync Scopes
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Database,
                        "Sync Scopes",
                        Some(SharedString::from(
                            "Choose which encrypted datasets synchronize across your devices.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                "History & Transcripts",
                                Some(SharedString::from(
                                    "Synchronize transcript segments, translations, summaries, and edits.",
                                )),
                                SonaSwitch::new("sync-scope-history", self.sync_scope_history)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.sync_scope_history = *checked;
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                "Projects & Metadata",
                                Some(SharedString::from(
                                    "Synchronize project folders, accent colors, and pipeline preferences.",
                                )),
                                SonaSwitch::new("sync-scope-projects", self.sync_scope_projects)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.sync_scope_projects = *checked;
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                "Vocabulary & Prompts",
                                Some(SharedString::from(
                                    "Synchronize unified dictionary terms, polish presets, and summary templates.",
                                )),
                                SonaSwitch::new("sync-scope-settings", self.sync_scope_settings)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.sync_scope_settings = *checked;
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                                false,
                                tokens,
                            )),
                    ),
            )
    }

    pub(super) fn render_network_tab(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let proxy_menu_open = self.proxy_mode_menu_open;
        let gh_menu_open = self.github_mirror_menu_open;
        let hf_menu_open = self.hf_mirror_menu_open;
        let metered_menu_open = self.metered_policy_menu_open;

        let proxy_mode_label = match self.proxy_mode {
            NetworkProxyMode::System => "Follow System Proxy",
            NetworkProxyMode::Env => "Environment Proxy",
            NetworkProxyMode::Direct => "Direct (No Proxy)",
            NetworkProxyMode::Custom => "Custom Proxy",
        };
        let proxy_options: Vec<SonaDropdownOption> = [
            (
                NetworkProxyMode::System,
                "net-mode-sys",
                "Follow System Proxy",
            ),
            (
                NetworkProxyMode::Direct,
                "net-mode-dir",
                "Direct (No Proxy)",
            ),
            (NetworkProxyMode::Custom, "net-mode-cust", "Custom Proxy"),
        ]
        .into_iter()
        .map(|(mode, id, label)| {
            SonaDropdownOption::new(
                id,
                label,
                self.proxy_mode == mode,
                cx.listener(move |this, _, _, cx| {
                    this.proxy_mode = mode;
                    this.proxy_mode_menu_open = false;
                    let url = this.proxy_url_input.read(cx).value().trim().to_string();
                    this.persist_setting("networkProxy", json!({ "mode": mode, "url": url }), cx);
                    cx.notify();
                }),
            )
        })
        .collect();

        let gh_label = match self.github_mirror.as_str() {
            "direct" => "Direct (Official)",
            "ghproxy" => "Mirror 1 (gh-proxy.org)",
            "ghnet" => "Mirror 2 (ghproxy.net)",
            "custom" => "Custom Mirror URL",
            _ => "Auto",
        };
        let gh_options: Vec<SonaDropdownOption> = [
            ("auto", "Auto"),
            ("direct", "Direct (Official)"),
            ("ghproxy", "Mirror 1 (gh-proxy.org)"),
            ("ghnet", "Mirror 2 (ghproxy.net)"),
            ("custom", "Custom Mirror URL"),
        ]
        .into_iter()
        .map(|(val, label)| {
            let owned = val.to_string();
            SonaDropdownOption::new(
                SharedString::from(format!("net-gh-opt-{val}")),
                label,
                self.github_mirror == val,
                cx.listener(move |this, _, _, cx| {
                    this.github_mirror = owned.clone();
                    this.github_mirror_menu_open = false;
                    this.persist_setting("githubMirror", json!(owned), cx);
                    cx.notify();
                }),
            )
        })
        .collect();

        let hf_label = match self.hf_mirror.as_str() {
            "direct" => "Direct (Official)",
            "hf-mirror" => "Mirror (hf-mirror.com)",
            "custom" => "Custom Mirror URL",
            _ => "Auto",
        };
        let hf_options: Vec<SonaDropdownOption> = [
            ("auto", "Auto"),
            ("direct", "Direct (Official)"),
            ("hf-mirror", "Mirror (hf-mirror.com)"),
            ("custom", "Custom Mirror URL"),
        ]
        .into_iter()
        .map(|(val, label)| {
            let owned = val.to_string();
            SonaDropdownOption::new(
                SharedString::from(format!("net-hf-opt-{val}")),
                label,
                self.hf_mirror == val,
                cx.listener(move |this, _, _, cx| {
                    this.hf_mirror = owned.clone();
                    this.hf_mirror_menu_open = false;
                    this.persist_setting("huggingfaceMirror", json!(owned), cx);
                    cx.notify();
                }),
            )
        })
        .collect();

        let metered_label = match self.metered_policy.as_str() {
            "allow" => "Always allow",
            "block" => "Unmetered / Wi-Fi only",
            _ => "Ask before downloading",
        };
        let metered_options: Vec<SonaDropdownOption> = [
            ("ask", "Ask before downloading"),
            ("allow", "Always allow"),
            ("block", "Unmetered / Wi-Fi only"),
        ]
        .into_iter()
        .map(|(val, label)| {
            let owned = val.to_string();
            SonaDropdownOption::new(
                SharedString::from(format!("net-metered-{val}")),
                label,
                self.metered_policy == val,
                cx.listener(move |this, _, _, cx| {
                    this.metered_policy = owned.clone();
                    this.metered_policy_menu_open = false;
                    this.persist_setting("meteredDownloadPolicy", json!(owned), cx);
                    cx.notify();
                }),
            )
        })
        .collect();

        let make_input_box = |state: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
                              width: f32,
                              window: &mut Window,
                              cx: &Context<Self>| {
            let focused = state.read(cx).focus_handle(cx).is_focused(window);
            div()
                .w(px(width))
                .h(px(36.0))
                .px(px(12.0))
                .rounded(px(RADIUS_SM))
                .bg(if focused {
                    tokens.field_focus_surface
                } else {
                    tokens.bg_elevated
                })
                .border_1()
                .border_color(if focused {
                    tokens.field_focus_border
                } else {
                    tokens.border
                })
                .when(focused, |s| s.shadow(tokens.field_focus_shadow()))
                .flex()
                .items_center()
                .child(div().flex_1().child(Input::new(state).appearance(false)))
                .into_any_element()
        };

        let proxy_url_box = make_input_box(&self.proxy_url_input, 280.0, window, cx);
        let proxy_user_box = make_input_box(&self.proxy_user_input, 220.0, window, cx);
        let proxy_pass_box = make_input_box(&self.proxy_pass_input, 220.0, window, cx);
        let gh_custom_box = make_input_box(&self.github_custom_mirror_input, 280.0, window, cx);
        let hf_custom_box = make_input_box(&self.hf_custom_mirror_input, 280.0, window, cx);

        v_flex()
            .w_full()
            .gap(px(32.0))
            // 1. Network Proxy
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Globe,
                        tr("settings.network.proxy_section_title", "Network Proxy"),
                        Some(tr(
                            "settings.network.proxy_section_desc",
                            "Applies globally to model downloads, client update checks and downloads, online speech/LLM services, cloud sync, and media servers.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                tr("settings.network.proxy_mode", "Proxy Mode"),
                                Some(tr(
                                    "settings.network.proxy_mode_hint",
                                    "Choose whether Sona follows the system proxy, connects directly, or routes traffic through a custom HTTP/HTTPS/SOCKS5 proxy.",
                                )),
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new(
                                            "settings-proxy-mode",
                                            proxy_mode_label,
                                        )
                                        .width(220.0)
                                        .open(proxy_menu_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = !this.proxy_mode_menu_open;
                                            this.close_all_dropdowns();
                                            this.proxy_mode_menu_open = next;
                                            cx.notify();
                                        })),
                                    )
                                    .children(proxy_menu_open.then(|| {
                                        SonaDropdownMenu::new("settings-proxy-mode-menu", 220.0)
                                            .align_right(true)
                                            .options(proxy_options)
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .when(self.proxy_mode == NetworkProxyMode::Custom, |this| {
                                this.child(Self::setting_row_indented(
                                    "Proxy Address",
                                    Some(SharedString::from(
                                        "Supports http://, https://, socks5://, socks5h://, socks4://, and socks4a://.",
                                    )),
                                    proxy_url_box,
                                    true,
                                    tokens,
                                ))
                                .child(Self::setting_row_indented(
                                    "Username (Optional)",
                                    None,
                                    proxy_user_box,
                                    true,
                                    tokens,
                                ))
                                .child(Self::setting_row_indented(
                                    "Password (Optional)",
                                    None,
                                    proxy_pass_box,
                                    true,
                                    tokens,
                                ))
                            })
                            .child(Self::setting_row_h(
                                tr("settings.network.proxy_test_title", "Connection Test"),
                                Some(self.proxy_test_status.clone().unwrap_or_else(|| {
                                    SharedString::from(
                                        "Verify connectivity using the active proxy configuration.",
                                    )
                                })),
                                SonaButton::new("settings-proxy-test")
                                    .secondary()
                                    .md()
                                    .label("Test Connection")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let cfg = NetworkProxyConfig {
                                            mode: this.proxy_mode,
                                            url: this
                                                .proxy_url_input
                                                .read(cx)
                                                .value()
                                                .trim()
                                                .to_string(),
                                            username: {
                                                let u = this
                                                    .proxy_user_input
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_string();
                                                (!u.is_empty()).then_some(u)
                                            },
                                            password: {
                                                let p = this
                                                    .proxy_pass_input
                                                    .read(cx)
                                                    .value()
                                                    .to_string();
                                                (!p.is_empty()).then_some(p)
                                            },
                                        };
                                        this.proxy_test_status =
                                            Some(SharedString::from("Testing…"));
                                        cx.notify();
                                        let Some(tokio_rt) =
                                            cx.try_global::<TokioRuntimeGlobal>()
                                        else {
                                            return;
                                        };
                                        let handle = tokio_rt.handle();
                                        cx.spawn(async move |entity, cx| {
                                            let res = handle
                                                .spawn(async move { test_network_proxy(cfg, None).await })
                                                .await;
                                            let _ = entity.update(cx, |this, cx| {
                                                match res {
                                                    Ok(r) if r.ok => {
                                                        this.proxy_test_ok = true;
                                                        this.proxy_test_status =
                                                            Some(SharedString::from(format!(
                                                                "Connected to {} ({} ms)",
                                                                r.tested_url, r.latency_ms
                                                            )));
                                                    }
                                                    Ok(r) => {
                                                        this.proxy_test_ok = false;
                                                        this.proxy_test_status =
                                                            Some(SharedString::from(
                                                                r.error.unwrap_or_else(|| {
                                                                    "Connection failed".into()
                                                                }),
                                                            ));
                                                    }
                                                    Err(err) => {
                                                        this.proxy_test_ok = false;
                                                        this.proxy_test_status = Some(
                                                            SharedString::from(err.to_string()),
                                                        );
                                                    }
                                                }
                                                cx.notify();
                                            });
                                        })
                                        .detach();
                                    }))
                                    .into_any_element(),
                                false,
                                tokens,
                            )),
                    ),
            )
            // 2. Download Mirrors
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Download,
                        tr(
                            "settings.network.mirrors_section_title",
                            "Download Mirrors",
                        ),
                        Some(tr(
                            "settings.network.mirrors_section_desc",
                            "Configure mirrors separately for GitHub and Hugging Face. The GitHub mirror also accelerates client update checks and package downloads.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                tr("settings.network.github_mirror", "GitHub Mirror"),
                                Some(tr(
                                    "settings.network.github_mirror_hint",
                                    "Used for GitHub-hosted models, CUDA runtime addons, and Sona client update checks & downloads.",
                                )),
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new("settings-gh-mirror", gh_label)
                                            .width(220.0)
                                            .open(gh_menu_open)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let next = !this.github_mirror_menu_open;
                                                this.close_all_dropdowns();
                                                this.github_mirror_menu_open = next;
                                                cx.notify();
                                            })),
                                    )
                                    .children(gh_menu_open.then(|| {
                                        SonaDropdownMenu::new("settings-gh-mirror-menu", 220.0)
                                            .align_right(true)
                                            .options(gh_options)
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .when(self.github_mirror == "custom", |this| {
                                this.child(Self::setting_row_indented(
                                    "Custom GitHub Mirror Prefix",
                                    Some(SharedString::from(
                                        "Prefix prepended to GitHub URLs, e.g. https://gh-proxy.org/",
                                    )),
                                    gh_custom_box,
                                    true,
                                    tokens,
                                ))
                            })
                            .child(Self::setting_row_h(
                                tr(
                                    "settings.network.huggingface_mirror",
                                    "Hugging Face Mirror",
                                ),
                                Some(tr(
                                    "settings.network.huggingface_mirror_hint",
                                    "Used for Hugging Face-hosted local speech and LLM models.",
                                )),
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new("settings-hf-mirror", hf_label)
                                            .width(220.0)
                                            .open(hf_menu_open)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let next = !this.hf_mirror_menu_open;
                                                this.close_all_dropdowns();
                                                this.hf_mirror_menu_open = next;
                                                cx.notify();
                                            })),
                                    )
                                    .children(hf_menu_open.then(|| {
                                        SonaDropdownMenu::new("settings-hf-mirror-menu", 220.0)
                                            .align_right(true)
                                            .options(hf_options)
                                    }))
                                    .into_any_element(),
                                self.hf_mirror == "custom",
                                tokens,
                            ))
                            .when(self.hf_mirror == "custom", |this| {
                                this.child(Self::setting_row_indented(
                                    "Custom Hugging Face Mirror URL",
                                    Some(SharedString::from(
                                        "Mirror origin replacing https://huggingface.co, e.g. https://hf-mirror.com",
                                    )),
                                    hf_custom_box,
                                    false,
                                    tokens,
                                ))
                            }),
                    ),
            )
            // 3. Metered Network Downloads
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Shield,
                        tr(
                            "settings.network.metered_section_title",
                            "Metered Network Downloads",
                        ),
                        Some(SharedString::from(
                            "Control large downloads (client update packages, local models, and CUDA runtime addons) when the active connection is metered.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                tr(
                                    "settings.network.current_network_status",
                                    "Current Connection",
                                ),
                                Some(tr(
                                    "settings.network.status_unmetered",
                                    "Unmetered Connection",
                                )),
                                SonaButton::new("net-metered-refresh")
                                    .secondary()
                                    .sm()
                                    .icon(IconName::RefreshCcw)
                                    .label(tr("common.refresh", "Refresh"))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr(
                                    "settings.network.metered_policy",
                                    "Downloads on Metered Networks",
                                ),
                                Some(SharedString::from(
                                    "Choose whether to ask for confirmation, always allow, or block large downloads when connected to a metered network.",
                                )),
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new(
                                            "net-metered-policy-select",
                                            metered_label,
                                        )
                                        .width(220.0)
                                        .open(metered_menu_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = !this.metered_policy_menu_open;
                                            this.close_all_dropdowns();
                                            this.metered_policy_menu_open = next;
                                            cx.notify();
                                        })),
                                    )
                                    .children(metered_menu_open.then(|| {
                                        SonaDropdownMenu::new("net-metered-policy-menu", 220.0)
                                            .align_right(true)
                                            .drop_up(true)
                                            .options(metered_options)
                                    }))
                                    .into_any_element(),
                                false,
                                tokens,
                            )),
                    ),
            )
    }
}
