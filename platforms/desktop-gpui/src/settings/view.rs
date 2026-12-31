use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window, div, px, svg,
};
use serde_json::json;
use sona_core::models::catalog::ModelSummary;
use sona_desktop_runtime::{AudioDevicesSnapshot, StorageDiskBreakdown};

use crate::i18n::{Locale, set_locale, tr};
use crate::platform::{install_native_menus, open_external_url, open_in_system};
use crate::runtime::{AppState, RuntimeGlobal};
use crate::settings::search::{SETTINGS_TAB_GROUPS, SettingsTab, search_settings};
use crate::theme::{SonaTheme, ThemePreference, apply_sona_theme};

/// Retained stateful Settings center view supporting all 4 groups / 10 tabs,
/// live instant search, real SQLite config persistence, device enumeration,
/// model catalog inspection, LLM provider listing, and storage breakdown.
pub struct SettingsView {
    app_state: Entity<AppState>,
    active_tab: SettingsTab,
    search_input: Entity<InputState>,
    search_query: String,
    model_scenario_live: bool,
    minimize_to_tray: bool,
    models: Vec<ModelSummary>,
    audio_devices: AudioDevicesSnapshot,
    storage_breakdown: StorageDiskBreakdown,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(
        app_state: Entity<AppState>,
        initial_tab: SettingsTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("settings.search_placeholder", "Search settings..."))
        });
        let search_sub = cx.subscribe_in(&search_input, window, |this, state, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.search_query = state.read(cx).value().to_string();
                cx.notify();
            }
        });
        let app_sub = cx.observe(&app_state, |_this, _, cx| cx.notify());

        let (models, audio_devices, storage_breakdown, minimize_to_tray) =
            if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
                let rt = &rt_global.runtime;
                let models = rt.list_preset_models();
                let devices = rt.list_audio_devices();
                let breakdown = rt.collect_storage_breakdown();
                let minimize = rt
                    .load_app_config()
                    .ok()
                    .flatten()
                    .and_then(|v| {
                        v.get("minimizeToTrayOnExit")
                            .or_else(|| v.get("minimize_to_tray_on_exit"))
                            .and_then(|b| b.as_bool())
                    })
                    .unwrap_or(false);
                (models, devices, breakdown, minimize)
            } else {
                (
                    Vec::new(),
                    AudioDevicesSnapshot::default(),
                    StorageDiskBreakdown::default(),
                    false,
                )
            };

        Self {
            app_state,
            active_tab: initial_tab,
            search_input,
            search_query: String::new(),
            model_scenario_live: true,
            minimize_to_tray,
            models,
            audio_devices,
            storage_breakdown,
            _subscriptions: vec![search_sub, app_sub],
        }
    }

    pub fn active_tab(&self) -> SettingsTab {
        self.active_tab
    }

    pub fn set_active_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.active_tab = tab;
        cx.notify();
    }

    fn persist_setting(&self, key: &str, value: serde_json::Value, cx: &App) {
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>()
            && let Err(err) = rt_global.runtime.set_app_setting(key, &value)
        {
            log::warn!("[Settings] Failed to persist setting '{key}': {err}");
        }
    }

    fn refresh_hardware_and_storage(&mut self, cx: &mut Context<Self>) {
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
            self.models = rt_global.runtime.list_preset_models();
            self.audio_devices = rt_global.runtime.list_audio_devices();
            self.storage_breakdown = rt_global.runtime.collect_storage_breakdown();
            cx.notify();
        }
    }

    fn tab_icon(tab: SettingsTab) -> IconName {
        match tab {
            SettingsTab::General => IconName::Settings,
            SettingsTab::Shortcuts => IconName::Keyboard,
            SettingsTab::About => IconName::Info,
            SettingsTab::Microphone => IconName::Mic,
            SettingsTab::Models => IconName::Cpu,
            SettingsTab::Vocabulary => IconName::Book,
            SettingsTab::LlmService => IconName::Sparkles,
            SettingsTab::Storage => IconName::HardDrive,
            SettingsTab::Sync => IconName::Cloud,
            SettingsTab::Network => IconName::Globe,
        }
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let search_hits = search_settings(&self.search_query);
        let searching = !self.search_query.trim().is_empty();

        v_flex()
            .w(px(220.0))
            .flex_shrink_0()
            .h_full()
            .gap_2()
            .pr_3()
            .border_r_1()
            .border_color(tokens.border_subtle)
            .child(
                Input::new(&self.search_input)
                    .small()
                    .cleanable(true)
                    .prefix(Icon::new(IconName::Search).xsmall()),
            )
            .child(if searching {
                v_flex()
                    .flex_1()
                    .gap_1()
                    .children(if search_hits.is_empty() {
                        vec![
                            div()
                                .px_2()
                                .py_3()
                                .text_xs()
                                .text_color(tokens.text_tertiary)
                                .child(tr("common.no_results", "No matching options"))
                                .into_any_element(),
                        ]
                    } else {
                        search_hits
                            .into_iter()
                            .enumerate()
                            .map(|(ix, hit)| {
                                let tab = hit.tab;
                                let id = SharedString::from(format!("settings-search-hit-{ix}"));
                                Button::new(id)
                                    .ghost()
                                    .small()
                                    .w_full()
                                    .icon(Self::tab_icon(tab))
                                    .label(hit.title)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.active_tab = tab;
                                        this.search_query.clear();
                                        this.search_input.update(cx, |input, cx| {
                                            input.set_value("", window, cx);
                                        });
                                        cx.notify();
                                    }))
                                    .into_any_element()
                            })
                            .collect()
                    })
                    .into_any_element()
            } else {
                v_flex()
                    .flex_1()
                    .gap_3()
                    .children(SETTINGS_TAB_GROUPS.iter().map(|group| {
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .px_2()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(tokens.text_tertiary)
                                    .child(tr(group.label_key, group.default_label)),
                            )
                            .children(group.tabs.iter().copied().map(|tab| {
                                Button::new(tab.id())
                                    .ghost()
                                    .small()
                                    .w_full()
                                    .selected(self.active_tab == tab)
                                    .icon(Self::tab_icon(tab))
                                    .label(tab.label())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_active_tab(tab, cx);
                                    }))
                            }))
                    }))
                    .into_any_element()
            })
    }

    fn render_general_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let state = self.app_state.read(cx);
        let current_pref = state.theme_preference;
        let current_locale = state.locale;

        let theme_buttons = [
            (ThemePreference::Light, "settings.theme_light", "Light"),
            (ThemePreference::Dark, "settings.theme_dark", "Dark"),
            (ThemePreference::Auto, "common.auto", "Automatic"),
        ]
        .into_iter()
        .map(|(pref, key, fallback)| {
            let id = SharedString::from(format!("settings-theme-{}", pref.as_str()));
            Button::new(id)
                .outline()
                .small()
                .selected(current_pref == pref)
                .label(tr(key, fallback))
                .on_click(cx.listener(move |this, _, window, cx| {
                    apply_sona_theme(pref, window.appearance(), cx);
                    this.persist_setting("theme", json!(pref.as_str()), cx);
                    this.app_state.update(cx, |s, cx| {
                        s.theme_preference = pref;
                        cx.notify();
                    });
                }))
        });

        let locale_buttons = Locale::ALL.into_iter().map(|loc| {
            let id = SharedString::from(format!("settings-locale-{}", loc.code()));
            Button::new(id)
                .outline()
                .small()
                .selected(current_locale == loc)
                .label(loc.native_name())
                .on_click(cx.listener(move |this, _, _, cx| {
                    set_locale(loc, cx);
                    install_native_menus(cx);
                    this.persist_setting("language", json!(loc.code()), cx);
                    this.app_state.update(cx, |s, cx| {
                        s.locale = loc;
                        cx.notify();
                    });
                }))
        });

        v_flex()
            .gap_4()
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(tokens.text_primary)
                            .child(tr("settings.appearance", "Appearance")),
                    )
                    .child(h_flex().gap_2().children(theme_buttons)),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(tokens.text_primary)
                            .child(tr("settings.language", "Language")),
                    )
                    .child(h_flex().flex_wrap().gap_2().children(locale_buttons)),
            )
            .child(
                h_flex()
                    .justify_between()
                    .p_3()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border)
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child(tr("settings.minimize_to_tray", "Minimize to Tray")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(tokens.text_secondary)
                                    .child(tr(
                                        "settings.minimize_to_tray_desc",
                                        "Keep Sona running in the system tray when closing the main window.",
                                    )),
                            ),
                    )
                    .child(
                        Switch::new("settings-minimize-to-tray")
                            .checked(self.minimize_to_tray)
                            .on_change(cx.listener(|this, checked, _, cx| {
                                this.minimize_to_tray = *checked;
                                this.persist_setting("minimizeToTrayOnExit", json!(*checked), cx);
                                cx.notify();
                            })),
                    ),
            )
    }

    fn render_microphone_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;

        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(tokens.text_primary)
                            .child(tr("settings.input_device", "Audio Input Devices")),
                    )
                    .child(
                        Button::new("settings-refresh-devices")
                            .outline()
                            .xsmall()
                            .label(tr("common.refresh", "Refresh"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.refresh_hardware_and_storage(cx);
                            })),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .children(if self.audio_devices.microphones.is_empty() {
                        vec![
                            div()
                                .p_3()
                                .rounded(tokens.radius_sm)
                                .bg(tokens.bg_secondary)
                                .text_xs()
                                .text_color(tokens.text_secondary)
                                .child(tr(
                                    "settings.no_mic_devices",
                                    "No microphone devices found.",
                                ))
                                .into_any_element(),
                        ]
                    } else {
                        self.audio_devices
                            .microphones
                            .iter()
                            .map(|dev| {
                                h_flex()
                                    .justify_between()
                                    .px_3()
                                    .py_2()
                                    .rounded(tokens.radius_xs)
                                    .bg(tokens.bg_secondary)
                                    .border_1()
                                    .border_color(tokens.border_subtle)
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(tokens.text_primary)
                                            .child(SharedString::from(dev.name.clone())),
                                    )
                                    .into_any_element()
                            })
                            .collect()
                    }),
            )
            .child(
                div()
                    .pt_2()
                    .text_sm()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(tokens.text_primary)
                    .child(tr(
                        "settings.system_audio_devices",
                        "System Audio Loopback Devices",
                    )),
            )
            .child(
                v_flex()
                    .gap_1()
                    .children(self.audio_devices.system_outputs.iter().take(6).map(|dev| {
                        h_flex()
                            .justify_between()
                            .px_3()
                            .py_2()
                            .rounded(tokens.radius_xs)
                            .bg(tokens.bg_secondary)
                            .border_1()
                            .border_color(tokens.border_subtle)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(tokens.text_primary)
                                    .child(SharedString::from(dev.name.clone())),
                            )
                    })),
            )
    }

    fn render_models_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let target_mode = if self.model_scenario_live {
            "streaming"
        } else {
            "batch"
        };
        let filtered: Vec<&ModelSummary> = self
            .models
            .iter()
            .filter(|m| {
                m.modes.is_empty()
                    || m.modes.iter().any(|mode| {
                        mode == target_mode || mode == "live" && target_mode == "streaming"
                    })
            })
            .collect();
        let installed_count = filtered.iter().filter(|m| m.installed).count();

        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("models-scenario-live")
                                    .outline()
                                    .small()
                                    .selected(self.model_scenario_live)
                                    .label(tr("models.scenario_live", "Live ASR"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.model_scenario_live = true;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("models-scenario-batch")
                                    .outline()
                                    .small()
                                    .selected(!self.model_scenario_live)
                                    .label(tr("models.scenario_batch", "Batch ASR"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.model_scenario_live = false;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(div().text_xs().text_color(tokens.text_secondary).child(
                        SharedString::from(format!(
                            "{installed_count} / {} installed",
                            filtered.len()
                        )),
                    )),
            )
            .child(
                v_flex()
                    .gap_2()
                    .children(filtered.into_iter().take(12).map(|m| {
                        let status_label = if m.installed {
                            tr("common.installed", "Installed")
                        } else {
                            tr("common.not_installed", "Not Installed")
                        };
                        let status_color = if m.installed {
                            tokens.success
                        } else {
                            tokens.text_tertiary
                        };
                        h_flex()
                            .justify_between()
                            .px_3()
                            .py_2()
                            .rounded(tokens.radius_sm)
                            .bg(tokens.bg_secondary)
                            .border_1()
                            .border_color(tokens.border_subtle)
                            .child(
                                v_flex()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(SharedString::from(m.name.clone())),
                                    )
                                    .child(div().text_xs().text_color(tokens.text_tertiary).child(
                                        SharedString::from(format!(
                                            "{} · {}",
                                            m.model_type, m.size
                                        )),
                                    )),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(status_color)
                                    .child(status_label),
                            )
                    })),
            )
    }

    fn render_llm_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let providers = cx
            .try_global::<RuntimeGlobal>()
            .map(|rt| rt.runtime.list_llm_providers())
            .unwrap_or(&[]);

        v_flex()
            .gap_3()
            .child(
                div()
                    .text_xs()
                    .text_color(tokens.text_secondary)
                    .child(SharedString::from(format!(
                        "{} built-in LLM providers ready for polish, translation, and summary.",
                        providers.len()
                    ))),
            )
            .child(
                v_flex()
                    .gap_2()
                    .children(providers.iter().take(12).map(|provider| {
                        let icon_path =
                            SharedString::from(format!("sona/providers/{}.svg", provider.id));
                        h_flex()
                            .justify_between()
                            .px_3()
                            .py_2()
                            .rounded(tokens.radius_sm)
                            .bg(tokens.bg_secondary)
                            .border_1()
                            .border_color(tokens.border_subtle)
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(svg().path(icon_path).size(px(16.0)).flex_shrink_0())
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(SharedString::from(provider.id.clone())),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(tokens.text_tertiary)
                                    .child(SharedString::from(provider.defaults.api_host.clone())),
                            )
                    })),
            )
    }

    fn render_storage_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let storage_info = self.app_state.read(cx).storage_info.clone();
        let b = &self.storage_breakdown;

        let rows = [
            ("Database (SQLite)", b.database_bytes),
            ("Retained Audio & Profiles", b.audio_bytes),
            ("Downloaded Models", b.models_bytes),
            ("Cache & Temporary", b.temp_bytes),
            ("Other", b.other_bytes),
        ];

        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(tokens.text_primary)
                            .child(SharedString::from(format!(
                                "Total: {}",
                                format_bytes(b.total_bytes)
                            ))),
                    )
                    .child(
                        Button::new("storage-refresh")
                            .outline()
                            .xsmall()
                            .label(tr("common.refresh", "Refresh"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.refresh_hardware_and_storage(cx);
                            })),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .p_3()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border_subtle)
                    .children(rows.into_iter().map(|(label, bytes)| {
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(tokens.text_secondary)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child(SharedString::from(format_bytes(bytes))),
                            )
                    })),
            )
            .children(storage_info.map(|info| {
                let data_path = std::path::PathBuf::from(&info.data_dir);
                let models_path = std::path::PathBuf::from(&info.models_dir);
                v_flex()
                    .gap_2()
                    .p_3()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border)
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_2()
                            .child(
                                v_flex()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .text_color(tokens.text_secondary)
                                            .child(tr(
                                                "settings.storage.data_dir",
                                                "Data Directory",
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(tokens.text_primary)
                                            .child(SharedString::from(info.data_dir.clone())),
                                    ),
                            )
                            .child(
                                Button::new("storage-open-data")
                                    .ghost()
                                    .small()
                                    .icon(IconName::Folder)
                                    .label(tr("common.open", "Open"))
                                    .on_click(move |_, _, _| {
                                        let _ = open_in_system(&data_path);
                                    }),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_2()
                            .child(
                                v_flex()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .text_color(tokens.text_secondary)
                                            .child(tr(
                                                "settings.storage.models_dir",
                                                "Models Directory",
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(tokens.text_primary)
                                            .child(SharedString::from(info.models_dir.clone())),
                                    ),
                            )
                            .child(
                                Button::new("storage-open-models")
                                    .ghost()
                                    .small()
                                    .icon(IconName::Folder)
                                    .label(tr("common.open", "Open"))
                                    .on_click(move |_, _, _| {
                                        let _ = open_in_system(&models_path);
                                    }),
                            ),
                    )
            }))
    }

    fn render_about_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let state = self.app_state.read(cx);
        let version = state.build_version.clone();
        let channel = state.build_channel.clone();

        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_3()
                    .child(svg().path("sona/sona.svg").size(px(36.0)).flex_shrink_0())
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(tokens.text_primary)
                                    .child("Sona Desktop (GPUI)"),
                            )
                            .child(div().text_xs().text_color(tokens.text_secondary).child(
                                SharedString::from(format!(
                                    "Version {version} · Channel {channel}"
                                )),
                            )),
                    ),
            )
            .child(
                h_flex().gap_2().child(
                    Button::new("about-open-github")
                        .outline()
                        .small()
                        .label("GitHub")
                        .on_click(|_, _, _| {
                            let _ = open_external_url("https://github.com/AirSodaz/sona");
                        }),
                ),
            )
    }

    fn render_placeholder_tab(
        &self,
        title: SharedString,
        detail: &str,
        cx: &App,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        v_flex()
            .gap_2()
            .p_4()
            .rounded(tokens.radius_sm)
            .bg(tokens.bg_secondary)
            .border_1()
            .border_color(tokens.border_subtle)
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(tokens.text_primary)
                    .child(title),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(tokens.text_secondary)
                    .child(SharedString::from(detail.to_string())),
            )
    }

    fn render_active_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let header_title = self.active_tab.label();

        let body = match self.active_tab {
            SettingsTab::General => self.render_general_tab(cx).into_any_element(),
            SettingsTab::Microphone => self.render_microphone_tab(cx).into_any_element(),
            SettingsTab::Models => self.render_models_tab(cx).into_any_element(),
            SettingsTab::LlmService => self.render_llm_tab(cx).into_any_element(),
            SettingsTab::Storage => self.render_storage_tab(cx).into_any_element(),
            SettingsTab::About => self.render_about_tab(cx).into_any_element(),
            SettingsTab::Shortcuts => self
                .render_placeholder_tab(
                    tr("shortcuts.title", "Shortcuts"),
                    "Global and in-app shortcut recorder (wired to global-hotkey in M6).",
                    cx,
                )
                .into_any_element(),
            SettingsTab::Vocabulary => self
                .render_placeholder_tab(
                    tr("settings.vocabulary", "Vocabulary"),
                    "Unified dictionary, YAML import/export, speaker profiles, and summary templates.",
                    cx,
                )
                .into_any_element(),
            SettingsTab::Sync => self
                .render_placeholder_tab(
                    tr("settings.sync.title", "Cloud Sync"),
                    "End-to-end encrypted WebDAV/S3 vault setup, QR pairing, and conflict center (M7).",
                    cx,
                )
                .into_any_element(),
            SettingsTab::Network => self
                .render_placeholder_tab(
                    tr("settings.network.title", "Network"),
                    "HTTP/SOCKS proxy configuration, mirror priorities, and connectivity probe (M7).",
                    cx,
                )
                .into_any_element(),
        };

        v_flex()
            .id("settings-detail-scroll")
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .pl_4()
            .gap_3()
            .child(
                div()
                    .pb_2()
                    .border_b_1()
                    .border_color(tokens.border_subtle)
                    .text_base()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(tokens.text_primary)
                    .child(header_title),
            )
            .child(body)
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .w_full()
            .h(px(520.0))
            .items_stretch()
            .child(self.render_sidebar(cx))
            .child(self.render_active_pane(cx))
    }
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}
