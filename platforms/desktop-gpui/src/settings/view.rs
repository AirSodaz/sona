use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, img, px, svg,
    transparent_black,
};
use serde_json::json;
use sona_core::models::catalog::ModelSummary;
use sona_core::network::{NetworkProxyConfig, NetworkProxyMode};
use sona_desktop_runtime::network::{extract_network_settings_from_config, test_network_proxy};
use sona_desktop_runtime::{AudioDevicesSnapshot, StorageDiskBreakdown};

use crate::app::actions::CheckForUpdates;
use crate::components::sona::{
    SonaButton, SonaDropdownMenu, SonaDropdownOption, SonaSelectTrigger,
};
use crate::i18n::{Locale, set_locale, tr};
use crate::platform::autostart::{is_autostart_enabled, set_autostart_enabled};
use crate::platform::tray::SystemTrayGlobal;
use crate::platform::{
    install_native_menus, open_external_url, open_in_system, platform_display_backend,
};
use crate::runtime::{AppState, RuntimeGlobal, TokioRuntimeGlobal};
use crate::settings::diagnostics::open_diagnostics_dialog;
use crate::settings::release_notes::open_release_notes_dialog;
use crate::settings::search::{SETTINGS_TAB_GROUPS, SettingsTab, search_settings};
use crate::theme::{SonaTheme, SonaThemeTokens, ThemePreference, apply_sona_theme};

type CloseSettingsHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// Retained stateful Settings center view supporting all 4 groups / 10 tabs,
/// live instant search, real SQLite config persistence, device enumeration,
/// model catalog inspection, LLM provider listing, storage breakdown,
/// vocabulary, cloud sync, and live network proxy probing.
pub struct SettingsView {
    app_state: Entity<AppState>,
    active_tab: SettingsTab,
    on_close: Option<CloseSettingsHandler>,
    search_input: Entity<InputState>,
    search_query: String,
    locale_menu_open: bool,
    font_menu_open: bool,
    selected_font: String,
    model_scenario_live: bool,
    auto_start: bool,
    silent_start: bool,
    minimize_to_tray: bool,
    models: Vec<ModelSummary>,
    audio_devices: AudioDevicesSnapshot,
    storage_breakdown: StorageDiskBreakdown,
    // Vocabulary tab
    vocab_terms: Vec<String>,
    vocab_input: Entity<InputState>,
    // Sync tab
    sync_provider: String,
    sync_enabled: bool,
    sync_scope_history: bool,
    sync_scope_projects: bool,
    sync_scope_settings: bool,
    sync_endpoint_input: Entity<InputState>,
    sync_user_input: Entity<InputState>,
    sync_status: Option<SharedString>,
    // Network tab
    proxy_mode: NetworkProxyMode,
    proxy_url_input: Entity<InputState>,
    proxy_test_status: Option<SharedString>,
    proxy_test_ok: bool,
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

        let (
            models,
            audio_devices,
            storage_breakdown,
            auto_start,
            silent_start,
            minimize_to_tray,
            vocab_terms,
            sync_provider,
            sync_enabled,
            sync_endpoint,
            sync_user,
            proxy_cfg,
        ) = if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
            let rt = &rt_global.runtime;
            let models = rt.list_preset_models();
            let devices = rt.list_audio_devices();
            let breakdown = rt.collect_storage_breakdown();
            let cfg = rt.load_app_config().ok().flatten();
            let auto_start_cfg = cfg
                .as_ref()
                .and_then(|v| {
                    v.get("autoStart")
                        .or_else(|| v.get("auto_start"))
                        .and_then(|b| b.as_bool())
                })
                .unwrap_or_else(is_autostart_enabled);
            let silent_start_cfg = cfg
                .as_ref()
                .and_then(|v| {
                    v.get("silentStart")
                        .or_else(|| v.get("silent_start"))
                        .and_then(|b| b.as_bool())
                })
                .unwrap_or(false);
            let minimize = cfg
                .as_ref()
                .and_then(|v| {
                    v.get("minimizeToTrayOnExit")
                        .or_else(|| v.get("minimize_to_tray_on_exit"))
                        .and_then(|b| b.as_bool())
                })
                .unwrap_or(false);
            let vocab: Vec<String> = cfg
                .as_ref()
                .and_then(|v| v.get("customVocabulary"))
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let sync_prov = cfg
                .as_ref()
                .and_then(|v| v.get("syncProvider").and_then(|s| s.as_str()))
                .unwrap_or("webdav")
                .to_string();
            let sync_en = cfg
                .as_ref()
                .and_then(|v| v.get("syncEnabled").and_then(|b| b.as_bool()))
                .unwrap_or(false);
            let sync_ep = cfg
                .as_ref()
                .and_then(|v| v.get("syncEndpoint").and_then(|s| s.as_str()))
                .unwrap_or("")
                .to_string();
            let sync_u = cfg
                .as_ref()
                .and_then(|v| v.get("syncUsername").and_then(|s| s.as_str()))
                .unwrap_or("")
                .to_string();
            let (proxy, _, _) = extract_network_settings_from_config(cfg.as_ref());
            (
                models,
                devices,
                breakdown,
                auto_start_cfg,
                silent_start_cfg,
                minimize,
                vocab,
                sync_prov,
                sync_en,
                sync_ep,
                sync_u,
                proxy,
            )
        } else {
            (
                Vec::new(),
                AudioDevicesSnapshot::default(),
                StorageDiskBreakdown::default(),
                false,
                false,
                false,
                Vec::new(),
                "webdav".to_string(),
                false,
                String::new(),
                String::new(),
                NetworkProxyConfig::default(),
            )
        };

        let vocab_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("vocabulary.add_placeholder", "Add hotword or term…"))
        });
        let sync_endpoint_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx)
                .placeholder("https://dav.example.com/sona or https://s3.amazonaws.com");
            if !sync_endpoint.is_empty() {
                st.set_value(sync_endpoint, window, cx);
            }
            st
        });
        let sync_user_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Username or Access Key ID");
            if !sync_user.is_empty() {
                st.set_value(sync_user, window, cx);
            }
            st
        });
        let proxy_url_input = cx.new(|cx| {
            let mut st =
                InputState::new(window, cx).placeholder("http://127.0.0.1:7890 or socks5://...");
            if !proxy_cfg.url.is_empty() {
                st.set_value(proxy_cfg.url.clone(), window, cx);
            }
            st
        });

        Self {
            app_state,
            active_tab: initial_tab,
            on_close: None,
            search_input,
            search_query: String::new(),
            locale_menu_open: false,
            font_menu_open: false,
            selected_font: "System Default".to_string(),
            model_scenario_live: true,
            auto_start,
            silent_start,
            minimize_to_tray,
            models,
            audio_devices,
            storage_breakdown,
            vocab_terms,
            vocab_input,
            sync_provider,
            sync_enabled,
            sync_scope_history: true,
            sync_scope_projects: true,
            sync_scope_settings: true,
            sync_endpoint_input,
            sync_user_input,
            sync_status: None,
            proxy_mode: proxy_cfg.mode,
            proxy_url_input,
            proxy_test_status: None,
            proxy_test_ok: false,
            _subscriptions: vec![search_sub, app_sub],
        }
    }

    pub fn active_tab(&self) -> SettingsTab {
        self.active_tab
    }

    pub fn set_active_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.active_tab = tab;
        self.locale_menu_open = false;
        self.font_menu_open = false;
        cx.notify();
    }

    pub fn set_on_close(&mut self, handler: impl Fn(&mut Window, &mut App) + 'static) {
        self.on_close = Some(Rc::new(handler));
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
            .w(px(280.0))
            .flex_shrink_0()
            .h_full()
            .py(px(16.0))
            .gap(px(8.0))
            .bg(tokens.bg_secondary)
            .border_r_1()
            .border_color(tokens.border)
            .child(
                div().px(px(14.0)).pb(px(4.0)).child(
                    h_flex()
                        .w_full()
                        .h(px(34.0))
                        .px(px(10.0))
                        .gap(px(8.0))
                        .items_center()
                        .rounded(tokens.radius_sm)
                        .bg(tokens.bg_elevated)
                        .border_1()
                        .border_color(tokens.border)
                        .child(
                            Icon::new(IconName::Search)
                                .size(px(13.0))
                                .text_color(tokens.text_muted),
                        )
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(&self.search_input)
                                    .appearance(false)
                                    .xsmall(),
                            ),
                        )
                        .children(self.search_query.is_empty().then(|| {
                            div()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(tokens.bg_secondary)
                                .text_size(px(10.5))
                                .text_color(tokens.text_tertiary)
                                .child("Ctrl F")
                        })),
                ),
            )
            .child(if searching {
                v_flex()
                    .id("settings-search-results")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(12.0))
                    .gap(px(4.0))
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
                                h_flex()
                                    .id(id)
                                    .w_full()
                                    .h(px(36.0))
                                    .px(px(10.0))
                                    .gap(px(10.0))
                                    .items_center()
                                    .rounded(tokens.radius_md)
                                    .hover(|s| s.bg(tokens.bg_hover))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.active_tab = tab;
                                        this.search_query.clear();
                                        this.search_input.update(cx, |input, cx| {
                                            input.set_value("", window, cx);
                                        });
                                        cx.notify();
                                    }))
                                    .child(
                                        Icon::new(Self::tab_icon(tab))
                                            .small()
                                            .text_color(tokens.text_secondary),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .text_sm()
                                            .text_color(tokens.text_primary)
                                            .child(hit.title),
                                    )
                                    .into_any_element()
                            })
                            .collect()
                    })
                    .into_any_element()
            } else {
                v_flex()
                    .id("settings-tabs-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(12.0))
                    .gap(px(4.0))
                    .children(SETTINGS_TAB_GROUPS.iter().enumerate().map(|(g_ix, group)| {
                        v_flex()
                            .gap(px(2.0))
                            .when(g_ix > 0, |this| {
                                this.mt(px(6.0))
                                    .pt(px(10.0))
                                    .border_t_1()
                                    .border_color(tokens.border)
                            })
                            .child(
                                div()
                                    .px(px(10.0))
                                    .pb(px(4.0))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.text_tertiary)
                                    .child(tr(group.label_key, group.default_label).to_uppercase()),
                            )
                            .children(group.tabs.iter().copied().map(|tab| {
                                let is_active = self.active_tab == tab;
                                h_flex()
                                    .id(tab.id())
                                    .w_full()
                                    .h(px(40.0))
                                    .px(px(10.0))
                                    .gap(px(10.0))
                                    .items_center()
                                    .rounded(tokens.radius_md)
                                    .bg(if is_active {
                                        tokens.bg_elevated
                                    } else {
                                        transparent_black()
                                    })
                                    .when(is_active, |this| this.shadow_xs())
                                    .when(!is_active, |this| {
                                        this.hover(|s| s.bg(tokens.bg_hover))
                                    })
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                        window.prevent_default();
                                        cx.stop_propagation();
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_active_tab(tab, cx);
                                    }))
                                    .child(Icon::new(Self::tab_icon(tab)).small().text_color(
                                        if is_active {
                                            tokens.text_primary
                                        } else {
                                            tokens.text_secondary
                                        },
                                    ))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_sm()
                                            .font_weight(if is_active {
                                                FontWeight::MEDIUM
                                            } else {
                                                FontWeight::NORMAL
                                            })
                                            .text_color(if is_active {
                                                tokens.text_primary
                                            } else {
                                                tokens.text_secondary
                                            })
                                            .child(tab.label()),
                                    )
                            }))
                    }))
                    .into_any_element()
            })
    }

    fn render_theme_preview_card(
        &self,
        pref: ThemePreference,
        label: SharedString,
        active: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let light = SonaThemeTokens::light();
        let dark = SonaThemeTokens::dark();

        let render_full_window = |t: SonaThemeTokens| {
            v_flex()
                .size_full()
                .bg(t.bg_secondary)
                .pt(px(14.0))
                .px(px(16.0))
                .child(
                    h_flex()
                        .flex_1()
                        .w_full()
                        .rounded_t(px(6.0))
                        .bg(t.bg_elevated)
                        .border_t_1()
                        .border_l_1()
                        .border_r_1()
                        .border_color(t.border)
                        .overflow_hidden()
                        .child(
                            v_flex()
                                .flex_1()
                                .p(px(10.0))
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .w(px(28.0))
                                        .h(px(4.0))
                                        .rounded_full()
                                        .bg(t.bg_tertiary),
                                )
                                .child(
                                    div()
                                        .w(px(48.0))
                                        .h(px(4.0))
                                        .rounded_full()
                                        .bg(t.bg_tertiary),
                                ),
                        )
                        .child(
                            div()
                                .w(px(28.0))
                                .h_full()
                                .bg(t.bg_secondary)
                                .border_l_1()
                                .border_color(t.border),
                        ),
                )
        };

        let render_split_auto = || {
            h_flex()
                .size_full()
                .child(
                    v_flex()
                        .flex_1()
                        .h_full()
                        .bg(light.bg_secondary)
                        .pt(px(14.0))
                        .pl(px(16.0))
                        .child(
                            v_flex()
                                .flex_1()
                                .w_full()
                                .rounded_tl(px(6.0))
                                .bg(light.bg_elevated)
                                .border_t_1()
                                .border_l_1()
                                .border_color(light.border)
                                .p(px(10.0))
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .w(px(28.0))
                                        .h(px(4.0))
                                        .rounded_full()
                                        .bg(light.bg_tertiary),
                                )
                                .child(
                                    div()
                                        .w(px(44.0))
                                        .h(px(4.0))
                                        .rounded_full()
                                        .bg(light.bg_tertiary),
                                ),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .h_full()
                        .bg(dark.bg_secondary)
                        .pt(px(14.0))
                        .pr(px(16.0))
                        .child(
                            h_flex()
                                .flex_1()
                                .w_full()
                                .rounded_tr(px(6.0))
                                .bg(dark.bg_elevated)
                                .border_t_1()
                                .border_r_1()
                                .border_color(dark.border)
                                .overflow_hidden()
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .w(px(28.0))
                                        .h_full()
                                        .bg(dark.bg_secondary)
                                        .border_l_1()
                                        .border_color(dark.border),
                                ),
                        ),
                )
        };

        let preview = match pref {
            ThemePreference::Light => h_flex().size_full().child(render_full_window(light)),
            ThemePreference::Dark => h_flex().size_full().child(render_full_window(dark)),
            ThemePreference::Auto => render_split_auto(),
        };

        let id = SharedString::from(format!("settings-theme-{}", pref.as_str()));
        v_flex()
            .id(id)
            .flex_1()
            .items_center()
            .gap(px(8.0))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                apply_sona_theme(pref, window.appearance(), cx);
                this.persist_setting("theme", json!(pref.as_str()), cx);
                this.app_state.update(cx, |s, cx| {
                    s.theme_preference = pref;
                    cx.notify();
                });
            }))
            .child(
                div()
                    .w_full()
                    .h(px(148.0))
                    .rounded(tokens.radius_md)
                    .border_2()
                    .border_color(if active {
                        tokens.brand
                    } else {
                        tokens.border_hover
                    })
                    .overflow_hidden()
                    .child(preview),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active {
                        tokens.text_primary
                    } else {
                        tokens.text_secondary
                    })
                    .child(label),
            )
    }

    fn render_general_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let state = self.app_state.read(cx);
        let current_pref = state.theme_preference;
        let current_locale = state.locale;
        let locale_menu_open = self.locale_menu_open;
        let font_menu_open = self.font_menu_open;
        let selected_font = self.selected_font.clone();
        let locale_options: Vec<SonaDropdownOption> = Locale::ALL
            .into_iter()
            .map(|loc| {
                SonaDropdownOption::new(
                    SharedString::from(format!("settings-locale-opt-{}", loc.code())),
                    loc.native_name(),
                    current_locale == loc,
                    cx.listener(move |this, _, _, cx| {
                        set_locale(loc, cx);
                        install_native_menus(cx);
                        if let Some(tray) = cx.try_global::<SystemTrayGlobal>() {
                            tray.sync_state(false, false);
                        }
                        this.persist_setting("language", json!(loc.code()), cx);
                        this.locale_menu_open = false;
                        this.app_state.update(cx, |s, cx| {
                            s.locale = loc;
                            cx.notify();
                        });
                    }),
                )
            })
            .collect();
        let font_choices = [
            "System Default",
            "Inter",
            "Noto Sans",
            "Source Han Sans",
            "JetBrains Mono",
        ];
        let font_options: Vec<SonaDropdownOption> = font_choices
            .into_iter()
            .enumerate()
            .map(|(ix, font_name)| {
                let owned = font_name.to_string();
                let is_sel = selected_font == font_name;
                SonaDropdownOption::new(
                    SharedString::from(format!("settings-font-opt-{ix}")),
                    font_name,
                    is_sel,
                    cx.listener(move |this, _, _, cx| {
                        this.selected_font = owned.clone();
                        this.font_menu_open = false;
                        this.persist_setting("font", json!(owned), cx);
                        cx.notify();
                    }),
                )
            })
            .collect();

        v_flex()
            .pt(px(24.0))
            .gap(px(22.0))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        Icon::new(IconName::Languages)
                            .size(px(15.0))
                            .text_color(tokens.text_secondary),
                    )
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_primary)
                            .child("General Preferences"),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .rounded(tokens.radius_md)
                    .bg(tokens.bg_primary)
                    .border_1()
                    .border_color(tokens.border)
                    .child(
                        h_flex()
                            .w_full()
                            .px(px(20.0))
                            .py(px(24.0))
                            .justify_between()
                            .items_center()
                            .border_b_1()
                            .border_color(tokens.border_subtle)
                            .child(
                                v_flex()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(tr("settings.language", "Language")),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(tokens.text_secondary)
                                            .child("Change the display language."),
                                    ),
                            )
                            .child(
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new(
                                            "settings-locale-select",
                                            current_locale.native_name(),
                                        )
                                        .width(180.0)
                                        .open(locale_menu_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.font_menu_open = false;
                                            this.locale_menu_open = !this.locale_menu_open;
                                            cx.notify();
                                        })),
                                    )
                                    .children(locale_menu_open.then(|| {
                                        SonaDropdownMenu::new("settings-locale-menu", 190.0)
                                            .align_right(true)
                                            .options(locale_options)
                                    })),
                            ),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .px(px(20.0))
                            .py(px(18.0))
                            .gap(px(14.0))
                            .border_b_1()
                            .border_color(tokens.border_subtle)
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child(tr("settings.theme", "Theme")),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap(px(16.0))
                                    .child(self.render_theme_preview_card(
                                        ThemePreference::Light,
                                        tr("settings.theme_light", "Light"),
                                        current_pref == ThemePreference::Light,
                                        cx,
                                    ))
                                    .child(self.render_theme_preview_card(
                                        ThemePreference::Dark,
                                        tr("settings.theme_dark", "Dark"),
                                        current_pref == ThemePreference::Dark,
                                        cx,
                                    ))
                                    .child(self.render_theme_preview_card(
                                        ThemePreference::Auto,
                                        tr("common.auto", "Automatic"),
                                        current_pref == ThemePreference::Auto,
                                        cx,
                                    )),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .px(px(20.0))
                            .py(px(18.0))
                            .justify_between()
                            .items_center()
                            .border_b_1()
                            .border_color(tokens.border_subtle)
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child("Font"),
                            )
                            .child(
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new(
                                            "settings-font-select",
                                            SharedString::from(selected_font),
                                        )
                                        .width(180.0)
                                        .open(font_menu_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.locale_menu_open = false;
                                            this.font_menu_open = !this.font_menu_open;
                                            cx.notify();
                                        })),
                                    )
                                    .children(font_menu_open.then(|| {
                                        SonaDropdownMenu::new("settings-font-menu", 190.0)
                                            .align_right(true)
                                            .options(font_options)
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .px(px(20.0))
                            .py(px(18.0))
                            .justify_between()
                            .items_center()
                            .border_b_1()
                            .border_color(tokens.border_subtle)
                            .child(
                                v_flex()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(tr("settings.auto_start", "Launch at Login")),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(tokens.text_secondary)
                                            .child(tr(
                                                "settings.auto_start_desc",
                                                "Automatically start Sona when you sign in to your computer.",
                                            )),
                                    ),
                            )
                            .child(
                                Switch::new("settings-auto-start")
                                    .checked(self.auto_start)
                                    .on_change(cx.listener(|this, checked, _, cx| {
                                        if let Err(err) = set_autostart_enabled(*checked) {
                                            log::warn!("[Settings] Autostart update failed: {err}");
                                        }
                                        this.auto_start = *checked;
                                        this.persist_setting("autoStart", json!(*checked), cx);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .px(px(20.0))
                            .py(px(18.0))
                            .justify_between()
                            .items_center()
                            .border_b_1()
                            .border_color(tokens.border_subtle)
                            .child(
                                v_flex()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(tr("settings.silent_start", "Silent Start")),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(tokens.text_secondary)
                                            .child(tr(
                                                "settings.silent_start_desc",
                                                "Start minimized to the system tray when launched at login.",
                                            )),
                                    ),
                            )
                            .child(
                                Switch::new("settings-silent-start")
                                    .checked(self.silent_start)
                                    .on_change(cx.listener(|this, checked, _, cx| {
                                        this.silent_start = *checked;
                                        this.persist_setting("silentStart", json!(*checked), cx);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .px(px(20.0))
                            .py(px(18.0))
                            .justify_between()
                            .items_center()
                            .child(
                                v_flex()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(tr(
                                                "settings.minimize_to_tray",
                                                "Minimize to Tray",
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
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
                                        this.persist_setting(
                                            "minimizeToTrayOnExit",
                                            json!(*checked),
                                            cx,
                                        );
                                        cx.notify();
                                    })),
                            ),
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
                                    .child(
                                        svg()
                                            .path(icon_path)
                                            .size(px(16.0))
                                            .text_color(tokens.text_primary)
                                            .flex_shrink_0(),
                                    )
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
        let version_notes = version.clone();
        let channel_notes = channel.clone();
        let app_state_diag = self.app_state.clone();

        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        img("sona/icons/128x128.png")
                            .size(px(40.0))
                            .rounded(px(10.0))
                            .flex_shrink_0(),
                    )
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
                                    "Version {version} · Channel {channel} · {}",
                                    platform_display_backend()
                                )),
                            )),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Button::new("about-check-updates")
                            .primary()
                            .small()
                            .icon(IconName::Download)
                            .label(tr("tray.check_updates", "Check for Updates"))
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(CheckForUpdates), cx);
                            }),
                    )
                    .child(
                        Button::new("about-open-diagnostics")
                            .outline()
                            .small()
                            .icon(IconName::Activity)
                            .label(tr("diagnostics.title", "System Diagnostics"))
                            .on_click(move |_, window, cx| {
                                open_diagnostics_dialog(app_state_diag.clone(), window, cx);
                            }),
                    )
                    .child(
                        Button::new("about-release-notes")
                            .outline()
                            .small()
                            .icon(IconName::Book)
                            .label(tr("release_notes.title", "Release Notes"))
                            .on_click(move |_, window, cx| {
                                open_release_notes_dialog(
                                    version_notes.clone(),
                                    channel_notes.clone(),
                                    window,
                                    cx,
                                );
                            }),
                    )
                    .child(
                        Button::new("about-open-github")
                            .ghost()
                            .small()
                            .label("GitHub")
                            .on_click(|_, _, _| {
                                let _ = open_external_url("https://github.com/AirSodaz/sona");
                            }),
                    ),
            )
    }

    fn render_shortcuts_tab(&self, cx: &App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let mod_key = if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Ctrl"
        };
        let bindings = [
            ("Open Settings", format!("{mod_key} + ,")),
            ("Switch to Create", format!("{mod_key} + 1")),
            ("Switch to Projects", format!("{mod_key} + 2")),
            ("Switch to Tools", format!("{mod_key} + 3")),
            (
                "Toggle Light / Dark Theme",
                format!("{mod_key} + Shift + D"),
            ),
            (
                "Segment Bold / Italic / Underline",
                format!("{mod_key} + B / I / U"),
            ),
            (
                "Segment Strikethrough / Inline Code",
                format!("{mod_key} + Shift + X / {mod_key} + E"),
            ),
            ("Split Segment at Caret", "Enter".to_string()),
            (
                "Merge with Previous Segment (1.5s guard)",
                "Backspace × 2 at start".to_string(),
            ),
            ("Undo / Redo", format!("{mod_key} + Z / {mod_key} + Y")),
        ];

        v_flex()
            .gap_2()
            .children(bindings.into_iter().map(|(label, shortcut)| {
                h_flex()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .rounded(tokens.radius_xs)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border_subtle)
                    .child(div().text_xs().text_color(tokens.text_primary).child(label))
                    .child(
                        div()
                            .px_2()
                            .py(px(2.0))
                            .rounded(tokens.radius_xs)
                            .bg(tokens.bg_elevated)
                            .border_1()
                            .border_color(tokens.border)
                            .text_xs()
                            .text_color(tokens.text_secondary)
                            .child(shortcut),
                    )
            }))
    }

    fn render_vocabulary_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.vocab_input).small()))
                    .child(
                        Button::new("vocab-add-term")
                            .primary()
                            .small()
                            .icon(IconName::Plus)
                            .label(tr("common.add", "Add"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                let term = this.vocab_input.read(cx).value().trim().to_string();
                                if !term.is_empty() && !this.vocab_terms.contains(&term) {
                                    this.vocab_terms.push(term);
                                    this.persist_setting(
                                        "customVocabulary",
                                        json!(this.vocab_terms),
                                        cx,
                                    );
                                    this.vocab_input
                                        .update(cx, |inp, cx| inp.set_value("", window, cx));
                                    cx.notify();
                                }
                            })),
                    ),
            )
            .child(if self.vocab_terms.is_empty() {
                div()
                    .p_4()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .text_xs()
                    .text_color(tokens.text_secondary)
                    .child("Add domain terms, brand names, or acronyms to boost ASR & LLM polish.")
                    .into_any_element()
            } else {
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .children(self.vocab_terms.iter().enumerate().map(|(ix, term)| {
                        let term_label = SharedString::from(term.clone());
                        h_flex()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .rounded(tokens.radius_xs)
                            .bg(tokens.bg_secondary)
                            .border_1()
                            .border_color(tokens.border_subtle)
                            .child(div().text_xs().child(term_label))
                            .child(
                                Button::new(SharedString::from(format!("vocab-rm-{ix}")))
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Close)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if ix < this.vocab_terms.len() {
                                            this.vocab_terms.remove(ix);
                                            this.persist_setting(
                                                "customVocabulary",
                                                json!(this.vocab_terms),
                                                cx,
                                            );
                                            cx.notify();
                                        }
                                    })),
                            )
                    }))
                    .into_any_element()
            })
    }

    fn render_sync_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let endpoint = self.sync_endpoint_input.read(cx).value().to_string();
        let pairing_payload = json!({
            "provider": self.sync_provider,
            "endpoint": endpoint,
            "scopes": {
                "history": self.sync_scope_history,
                "projects": self.sync_scope_projects,
                "settings": self.sync_scope_settings,
            }
        })
        .to_string();

        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .p_3()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border_subtle)
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child(tr(
                                        "settings.sync.enable",
                                        "End-to-End Encrypted Cloud Sync",
                                    )),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(tokens.text_secondary)
                                    .child("Provider-neutral WebDAV / S3 vault via sona-sync"),
                            ),
                    )
                    .child(
                        Switch::new("sync-enable-toggle")
                            .checked(self.sync_enabled)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.sync_enabled = *checked;
                                this.persist_setting("syncEnabled", json!(*checked), cx);
                                this.app_state.update(cx, |s, cx| {
                                    s.sync_status_label = SharedString::from(if *checked {
                                        "Sync: Ready"
                                    } else {
                                        "Local"
                                    });
                                    cx.notify();
                                });
                                cx.notify();
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("sync-prov-webdav")
                            .outline()
                            .small()
                            .selected(self.sync_provider == "webdav")
                            .label("WebDAV")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sync_provider = "webdav".to_string();
                                this.persist_setting("syncProvider", json!("webdav"), cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("sync-prov-s3")
                            .outline()
                            .small()
                            .selected(self.sync_provider == "s3")
                            .label("Amazon S3 / R2 / MinIO")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sync_provider = "s3".to_string();
                                this.persist_setting("syncProvider", json!("s3"), cx);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(Input::new(&self.sync_endpoint_input).small())
                    .child(Input::new(&self.sync_user_input).small()),
            )
            .child(
                h_flex()
                    .gap_4()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().text_xs().child("History"))
                            .child(
                                Switch::new("sync-sc-hist")
                                    .checked(self.sync_scope_history)
                                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                                        this.sync_scope_history = *v;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().text_xs().child("Projects"))
                            .child(
                                Switch::new("sync-sc-proj")
                                    .checked(self.sync_scope_projects)
                                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                                        this.sync_scope_projects = *v;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().text_xs().child("Settings"))
                            .child(
                                Switch::new("sync-sc-set")
                                    .checked(self.sync_scope_settings)
                                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                                        this.sync_scope_settings = *v;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .children(
                self.sync_status
                    .clone()
                    .map(|msg| div().text_xs().text_color(tokens.success).child(msg)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("sync-save-btn")
                            .primary()
                            .small()
                            .label(tr("common.save", "Save Vault Config"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let ep =
                                    this.sync_endpoint_input.read(cx).value().trim().to_string();
                                let user = this.sync_user_input.read(cx).value().trim().to_string();
                                this.persist_setting("syncEndpoint", json!(ep), cx);
                                this.persist_setting("syncUsername", json!(user), cx);
                                this.sync_status =
                                    Some(SharedString::from("Sync configuration saved to SQLite."));
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("sync-copy-pairing")
                            .outline()
                            .small()
                            .icon(IconName::Copy)
                            .label("Copy Pairing Payload")
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    pairing_payload.clone(),
                                ));
                            }),
                    ),
            )
    }

    fn render_network_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let modes = [
            (NetworkProxyMode::System, "net-mode-sys", "System Proxy"),
            (NetworkProxyMode::Direct, "net-mode-dir", "Direct"),
            (NetworkProxyMode::Custom, "net-mode-cust", "Custom Proxy"),
        ];

        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .children(modes.into_iter().map(|(mode, id, label)| {
                        Button::new(id)
                            .outline()
                            .small()
                            .selected(self.proxy_mode == mode)
                            .label(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.proxy_mode = mode;
                                cx.notify();
                            }))
                    })),
            )
            .children(
                (self.proxy_mode == NetworkProxyMode::Custom)
                    .then(|| Input::new(&self.proxy_url_input).small().cleanable(true)),
            )
            .children(self.proxy_test_status.clone().map(|status| {
                div()
                    .p_2()
                    .rounded(tokens.radius_xs)
                    .bg(tokens.bg_secondary)
                    .text_xs()
                    .text_color(if self.proxy_test_ok {
                        tokens.success
                    } else {
                        tokens.danger
                    })
                    .child(status)
            }))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("net-save-proxy")
                            .primary()
                            .small()
                            .label(tr("common.save", "Save Proxy"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let cfg = NetworkProxyConfig {
                                    mode: this.proxy_mode,
                                    url: this.proxy_url_input.read(cx).value().trim().to_string(),
                                    username: None,
                                    password: None,
                                };
                                this.persist_setting("networkProxy", json!(cfg), cx);
                                this.proxy_test_ok = true;
                                this.proxy_test_status =
                                    Some(SharedString::from("Proxy configuration saved."));
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("net-test-proxy")
                            .outline()
                            .small()
                            .icon(IconName::Globe)
                            .label(tr("network.test_connection", "Test Connection"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let cfg = NetworkProxyConfig {
                                    mode: this.proxy_mode,
                                    url: this.proxy_url_input.read(cx).value().trim().to_string(),
                                    username: None,
                                    password: None,
                                };
                                this.proxy_test_ok = true;
                                this.proxy_test_status =
                                    Some(SharedString::from("Probing connectivity…"));
                                cx.notify();

                                if let Some(tokio_rt) = cx.try_global::<TokioRuntimeGlobal>() {
                                    let handle = tokio_rt.handle();
                                    cx.spawn(async move |entity, cx| {
                                        let res = handle
                                            .spawn(
                                                async move { test_network_proxy(cfg, None).await },
                                            )
                                            .await;
                                        let _ = entity.update(cx, |view, cx| {
                                            match res {
                                                Ok(probe) if probe.ok => {
                                                    view.proxy_test_ok = true;
                                                    view.proxy_test_status =
                                                        Some(SharedString::from(format!(
                                                            "Connected to {} ({} ms)",
                                                            probe.tested_url, probe.latency_ms
                                                        )));
                                                }
                                                Ok(probe) => {
                                                    view.proxy_test_ok = false;
                                                    view.proxy_test_status =
                                                        Some(SharedString::from(
                                                            probe.error.unwrap_or_else(|| {
                                                                "Connection failed".to_string()
                                                            }),
                                                        ));
                                                }
                                                Err(err) => {
                                                    view.proxy_test_ok = false;
                                                    view.proxy_test_status =
                                                        Some(SharedString::from(err.to_string()));
                                                }
                                            }
                                            cx.notify();
                                        });
                                    })
                                    .detach();
                                }
                            })),
                    ),
            )
    }

    fn render_active_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let header_title = self.active_tab.label();
        let header_icon = Self::tab_icon(self.active_tab);
        let subtitle = match self.active_tab {
            SettingsTab::General => "Manage basic application behaviors and appearance.",
            SettingsTab::Shortcuts => "Configure global and in-app keyboard shortcuts.",
            SettingsTab::About => "Version information, updates, and third-party notices.",
            SettingsTab::Microphone => "Select audio capture inputs and signal processing.",
            SettingsTab::Models => "Manage local and cloud speech recognition engines.",
            SettingsTab::Vocabulary => "Customize hotwords, replacements, and speaker profiles.",
            SettingsTab::LlmService => "Configure AI providers for polishing, translation, and summaries.",
            SettingsTab::Storage => "Inspect disk usage and data directory locations.",
            SettingsTab::Sync => "Synchronize transcripts and settings across devices.",
            SettingsTab::Network => "Configure HTTP/SOCKS proxies and download mirrors.",
        };
        let on_close = self.on_close.clone();

        let body = match self.active_tab {
            SettingsTab::General => self.render_general_tab(cx).into_any_element(),
            SettingsTab::Microphone => self.render_microphone_tab(cx).into_any_element(),
            SettingsTab::Models => self.render_models_tab(cx).into_any_element(),
            SettingsTab::LlmService => self.render_llm_tab(cx).into_any_element(),
            SettingsTab::Storage => self.render_storage_tab(cx).into_any_element(),
            SettingsTab::About => self.render_about_tab(cx).into_any_element(),
            SettingsTab::Shortcuts => self.render_shortcuts_tab(cx).into_any_element(),
            SettingsTab::Vocabulary => self.render_vocabulary_tab(cx).into_any_element(),
            SettingsTab::Sync => self.render_sync_tab(cx).into_any_element(),
            SettingsTab::Network => self.render_network_tab(cx).into_any_element(),
        };

        v_flex()
            .id("settings-detail-scroll")
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .px(px(40.0))
            .pt(px(52.0))
            .pb(px(32.0))
            .gap(px(24.0))
            .bg(tokens.bg_primary)
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_start()
                    .pb(px(16.0))
                    .border_b_1()
                    .border_color(tokens.border_subtle)
                    .child(
                        v_flex()
                            .gap(px(4.0))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        Icon::new(header_icon)
                                            .size(px(20.0))
                                            .text_color(tokens.text_primary),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(20.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(tokens.text_primary)
                                            .child(header_title),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(tokens.text_secondary)
                                    .child(subtitle),
                            ),
                    )
                    .children(on_close.map(|handler| {
                        SonaButton::new("settings-close-btn")
                            .ghost()
                            .sm()
                            .icon(IconName::Close)
                            .on_click(move |_, window, cx| handler(window, cx))
                    })),
            )
            .child(body)
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .size_full()
            .items_stretch()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.locale_menu_open || this.font_menu_open {
                        this.locale_menu_open = false;
                        this.font_menu_open = false;
                        cx.notify();
                    }
                }),
            )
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
