use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px, transparent_black,
};
use sona_core::models::catalog::ModelSummary;
use sona_core::network::{NetworkProxyConfig, NetworkProxyMode};
use sona_desktop_runtime::network::extract_network_settings_from_config;
use sona_desktop_runtime::{AudioDevicesSnapshot, StorageDiskBreakdown};

use crate::components::sona::SonaButton;
use crate::i18n::tr;
use crate::platform::autostart::is_autostart_enabled;
use crate::runtime::{AppState, RuntimeGlobal};
use crate::settings::search::{SETTINGS_TAB_GROUPS, SettingsTab, search_settings};
use crate::theme::{RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XL, SonaTheme, SonaThemeTokens};

pub(super) type CloseSettingsHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// Retained stateful Settings center view aligned 1:1 with Tauri's
/// `Settings.css` / `SettingsShared.css` across all 4 groups / 10 tabs.
pub struct SettingsView {
    pub(super) app_state: Entity<AppState>,
    pub(super) active_tab: SettingsTab,
    pub(super) on_close: Option<CloseSettingsHandler>,
    pub(super) search_input: Entity<InputState>,
    pub(super) search_query: String,
    // General tab
    pub(super) locale_menu_open: bool,
    pub(super) font_menu_open: bool,
    pub(super) selected_font: String,
    pub(super) auto_start: bool,
    pub(super) silent_start: bool,
    pub(super) minimize_to_tray: bool,
    // Input Device (Microphone) tab
    pub(super) audio_devices: AudioDevicesSnapshot,
    pub(super) selected_mic_name: String,
    pub(super) mic_menu_open: bool,
    pub(super) mic_boost: f32,
    pub(super) keep_mic_active: bool,
    // Model Settings tab
    pub(super) models: Vec<ModelSummary>,
    pub(super) model_scenario_live: bool,
    pub(super) selected_live_model: String,
    pub(super) selected_batch_model: String,
    pub(super) model_select_menu_open: bool,
    pub(super) enable_diarization: bool,
    pub(super) embedding_model: String,
    pub(super) embedding_menu_open: bool,
    // Vocabulary tab
    pub(super) vocab_subtab: u8,
    pub(super) vocab_code_mode: bool,
    pub(super) vocab_scope: String,
    pub(super) vocab_terms: Vec<String>,
    pub(super) vocab_input: Entity<InputState>,
    // LLM Service tab
    pub(super) llm_feature_tab: u8,
    pub(super) llm_provider_id: String,
    pub(super) llm_provider_menu_open: bool,
    pub(super) llm_model_name: String,
    // Storage tab
    pub(super) storage_breakdown: StorageDiskBreakdown,
    // Sync tab
    pub(super) sync_provider: String,
    pub(super) sync_enabled: bool,
    pub(super) sync_editing_storage: bool,
    pub(super) sync_scope_history: bool,
    pub(super) sync_scope_projects: bool,
    pub(super) sync_scope_settings: bool,
    pub(super) sync_endpoint_input: Entity<InputState>,
    pub(super) sync_user_input: Entity<InputState>,
    pub(super) sync_status: Option<SharedString>,
    // Network tab
    pub(super) proxy_mode: NetworkProxyMode,
    pub(super) proxy_mode_menu_open: bool,
    pub(super) proxy_url_input: Entity<InputState>,
    pub(super) proxy_test_status: Option<SharedString>,
    pub(super) proxy_test_ok: bool,
    pub(super) github_mirror: String,
    pub(super) github_mirror_menu_open: bool,
    pub(super) hf_mirror: String,
    pub(super) hf_mirror_menu_open: bool,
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
            mic_boost,
            keep_mic_active,
            enable_diarization,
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
            let boost = cfg
                .as_ref()
                .and_then(|v| v.get("microphoneBoost").and_then(|n| n.as_f64()))
                .unwrap_or(1.0) as f32;
            let keep_active = cfg
                .as_ref()
                .and_then(|v| v.get("keepMicrophoneActive").and_then(|b| b.as_bool()))
                .unwrap_or(false);
            let diar = cfg
                .as_ref()
                .and_then(|v| v.get("enableSpeakerDiarization").and_then(|b| b.as_bool()))
                .unwrap_or(true);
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
                boost,
                keep_active,
                diar,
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
                1.0,
                false,
                true,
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
                .placeholder("Term (e.g. Sona) or From -> To")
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
            auto_start,
            silent_start,
            minimize_to_tray,
            audio_devices,
            selected_mic_name: "Auto (Follow system)".to_string(),
            mic_menu_open: false,
            mic_boost,
            keep_mic_active,
            models,
            model_scenario_live: true,
            selected_live_model: "Select live model...".to_string(),
            selected_batch_model: "Select batch model...".to_string(),
            model_select_menu_open: false,
            enable_diarization,
            embedding_model: "Off".to_string(),
            embedding_menu_open: false,
            vocab_subtab: 0,
            vocab_code_mode: false,
            vocab_scope: "all".to_string(),
            vocab_terms,
            vocab_input,
            llm_feature_tab: 0,
            llm_provider_id: "local".to_string(),
            llm_provider_menu_open: false,
            llm_model_name: "Qwen/Qwen3.5-4B".to_string(),
            storage_breakdown,
            sync_provider,
            sync_enabled,
            sync_editing_storage: false,
            sync_scope_history: true,
            sync_scope_projects: true,
            sync_scope_settings: true,
            sync_endpoint_input,
            sync_user_input,
            sync_status: None,
            proxy_mode: proxy_cfg.mode,
            proxy_mode_menu_open: false,
            proxy_url_input,
            proxy_test_status: None,
            proxy_test_ok: false,
            github_mirror: "Official (GitHub)".to_string(),
            github_mirror_menu_open: false,
            hf_mirror: "Official (Hugging Face)".to_string(),
            hf_mirror_menu_open: false,
            _subscriptions: vec![search_sub, app_sub],
        }
    }

    pub fn active_tab(&self) -> SettingsTab {
        self.active_tab
    }

    pub fn close_all_dropdowns(&mut self) {
        self.locale_menu_open = false;
        self.font_menu_open = false;
        self.mic_menu_open = false;
        self.model_select_menu_open = false;
        self.embedding_menu_open = false;
        self.llm_provider_menu_open = false;
        self.proxy_mode_menu_open = false;
        self.github_mirror_menu_open = false;
        self.hf_mirror_menu_open = false;
    }

    pub fn has_open_dropdown(&self) -> bool {
        self.locale_menu_open
            || self.font_menu_open
            || self.mic_menu_open
            || self.model_select_menu_open
            || self.embedding_menu_open
            || self.llm_provider_menu_open
            || self.proxy_mode_menu_open
            || self.github_mirror_menu_open
            || self.hf_mirror_menu_open
    }

    pub fn set_active_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.active_tab = tab;
        self.close_all_dropdowns();
        cx.notify();
    }

    pub fn set_on_close(&mut self, handler: impl Fn(&mut Window, &mut App) + 'static) {
        self.on_close = Some(Rc::new(handler));
    }

    pub(super) fn persist_setting(&self, key: &str, value: serde_json::Value, cx: &App) {
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>()
            && let Err(err) = rt_global.runtime.set_app_setting(key, &value)
        {
            log::warn!("[Settings] Failed to persist setting '{key}': {err}");
        }
    }

    pub(super) fn refresh_hardware_and_storage(&mut self, cx: &mut Context<Self>) {
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
            self.models = rt_global.runtime.list_preset_models();
            self.audio_devices = rt_global.runtime.list_audio_devices();
            self.storage_breakdown = rt_global.runtime.collect_storage_breakdown();
            cx.notify();
        }
    }

    pub(super) fn tab_icon(tab: SettingsTab) -> IconName {
        match tab {
            SettingsTab::General => IconName::Settings,
            SettingsTab::Shortcuts => IconName::Keyboard,
            SettingsTab::About => IconName::Info,
            SettingsTab::Microphone => IconName::Mic,
            SettingsTab::Models => IconName::Box,
            SettingsTab::Vocabulary => IconName::Book,
            SettingsTab::LlmService => IconName::Bot,
            SettingsTab::Storage => IconName::HardDrive,
            SettingsTab::Sync => IconName::Cloud,
            SettingsTab::Network => IconName::Globe,
        }
    }

    /// Reusable Tauri `.settings-section-header` (`17.5px` semibold title + optional hint).
    pub(super) fn section_header(
        icon: IconName,
        title: impl Into<SharedString>,
        description: Option<SharedString>,
        tokens: SonaThemeTokens,
    ) -> gpui_kit::Div {
        v_flex()
            .gap(px(4.0))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(Icon::new(icon).size(px(16.0)).text_color(tokens.text_muted))
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_primary)
                            .child(title.into()),
                    ),
            )
            .children(description.map(|desc| {
                div()
                    .text_size(px(13.0))
                    .text_color(tokens.text_muted)
                    .child(desc)
            }))
    }

    /// Reusable Tauri `.settings-section-content` bordered 16px-radius card container.
    pub(super) fn section_card(tokens: SonaThemeTokens) -> gpui_kit::Div {
        v_flex()
            .w_full()
            .rounded(px(RADIUS_LG))
            .bg(tokens.bg_primary)
            .border_1()
            .border_color(tokens.border)
    }

    /// Reusable horizontal `.settings-item-container` row (`px(24) py(24)` with
    /// Tauri's `1px var(--color-border)` separator).
    pub(super) fn setting_row_h(
        title: impl Into<SharedString>,
        hint: Option<SharedString>,
        control: AnyElement,
        border_bottom: bool,
        tokens: SonaThemeTokens,
    ) -> gpui_kit::Div {
        h_flex()
            .w_full()
            .px(px(24.0))
            .py(px(24.0))
            .gap(px(24.0))
            .justify_between()
            .items_center()
            .when(border_bottom, |this| {
                this.border_b_1().border_color(tokens.border)
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(tokens.text_primary)
                            .child(title.into()),
                    )
                    .children(hint.map(|h| {
                        div()
                            .text_size(px(13.0))
                            .text_color(tokens.text_muted)
                            .child(h)
                    })),
            )
            .child(div().flex_shrink_0().child(control))
    }

    /// Reusable Tauri `.settings-scenario-card` button used in Model Settings,
    /// Vocabulary, and LLM Service feature/scenario tabs.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn scenario_tab_card(
        id: &'static str,
        icon: IconName,
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        selected: bool,
        tokens: SonaThemeTokens,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        h_flex()
            .id(id)
            .flex_1()
            .min_w_0()
            .px(px(14.0))
            .py(px(12.0))
            .gap(px(12.0))
            .items_center()
            .rounded(px(RADIUS_MD))
            .bg(if selected {
                tokens.bg_elevated
            } else {
                transparent_black()
            })
            .border_1()
            .border_color(if selected {
                tokens.border_hover
            } else {
                transparent_black()
            })
            .when(selected, |this| this.shadow(tokens.shadow_xs()))
            .when(!selected, |this| {
                this.hover(move |s| s.bg(tokens.bg_secondary))
            })
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(on_click)
            .child(
                div()
                    .size(px(30.0))
                    .rounded(px(RADIUS_SM))
                    .bg(if selected {
                        tokens.bg_secondary
                    } else {
                        tokens.bg_tertiary
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(Icon::new(icon).size(px(15.0)).text_color(if selected {
                        tokens.text_primary
                    } else {
                        tokens.text_secondary
                    })),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_primary)
                            .child(title.into()),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(tokens.text_muted)
                            .child(subtitle.into()),
                    ),
            )
    }

    fn render_sidebar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let search_hits = search_settings(&self.search_query);
        let searching = !self.search_query.trim().is_empty();
        let search_focused = self.search_input.read(cx).focus_handle(cx).is_focused(window);
        let tab_focus_ring = tokens.control_focus_ring();

        v_flex()
            .w(px(280.0))
            .flex_shrink_0()
            .h_full()
            .rounded_l(px(RADIUS_XL - 1.0))
            .pt(px(18.0))
            .pb(px(16.0))
            .gap(px(4.0))
            .bg(tokens.bg_secondary)
            .border_r_1()
            .border_color(tokens.border)
            .child(
                div().px(px(16.0)).pb(px(12.0)).child(
                    h_flex()
                        .w_full()
                        .h(px(36.0))
                        .px(px(10.0))
                        .gap(px(8.0))
                        .items_center()
                        .rounded(px(RADIUS_SM))
                        .bg(if search_focused {
                            tokens.field_focus_surface
                        } else {
                            tokens.bg_secondary_soft
                        })
                        .border_1()
                        .border_color(if search_focused {
                            tokens.field_focus_border
                        } else {
                            transparent_black()
                        })
                        .when(search_focused, |this| {
                            this.shadow(tokens.field_focus_shadow())
                        })
                        .child(
                            Icon::new(IconName::Search)
                                .size(px(14.0))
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
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(tokens.bg_tertiary)
                                .border_1()
                                .border_color(tokens.border)
                                .text_size(px(10.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(tokens.text_muted)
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
                    .px(px(16.0))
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
                                    .h(px(38.0))
                                    .px(px(12.0))
                                    .gap(px(10.0))
                                    .items_center()
                                    .rounded(px(RADIUS_MD))
                                    .cursor_pointer()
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
                    .px(px(16.0))
                    .pt(px(2.0))
                    .pb(px(16.0))
                    .gap(px(4.0))
                    .children(SETTINGS_TAB_GROUPS.iter().enumerate().map(|(g_ix, group)| {
                        v_flex()
                            .gap(px(4.0))
                            .when(g_ix > 0, |this| {
                                this.mt(px(8.0))
                                    .pt(px(12.0))
                                    .border_t_1()
                                    .border_color(tokens.border)
                            })
                            .child(
                                div()
                                    .px(px(12.0))
                                    .pt(px(4.0))
                                    .pb(px(4.0))
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.text_tertiary)
                                    .child(tr(group.label_key, group.default_label).to_uppercase()),
                            )
                            .children(group.tabs.iter().copied().map(|tab| {
                                let is_active = self.active_tab == tab;
                                let tab_focus = window
                                    .use_keyed_state(
                                        SharedString::from(format!("settings-tab-focus-{}", tab.id())),
                                        cx,
                                        |_, cx| cx.focus_handle(),
                                    )
                                    .read(cx)
                                    .clone();
                                let ring = tab_focus_ring.clone();
                                h_flex()
                                    .id(tab.id())
                                    .w_full()
                                    .h(px(40.0))
                                    .px(px(12.0))
                                    .gap(px(12.0))
                                    .items_center()
                                    .rounded(px(RADIUS_MD))
                                    .bg(if is_active {
                                        tokens.bg_elevated
                                    } else {
                                        transparent_black()
                                    })
                                    .when(is_active, |this| this.shadow(tokens.shadow_sm()))
                                    .when(!is_active, |this| {
                                        this.hover(|s| s.bg(tokens.bg_hover))
                                    })
                                    .cursor_pointer()
                                    .track_focus(&tab_focus)
                                    .tab_stop(true)
                                    .focus_visible(move |s| s.shadow(ring.clone()))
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
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::MEDIUM)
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

    fn render_active_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let header_title = self.active_tab.label();
        let header_icon = Self::tab_icon(self.active_tab);
        let subtitle = match self.active_tab {
            SettingsTab::General => "Manage basic application behaviors and appearance.",
            SettingsTab::Shortcuts => "View application hotkeys.",
            SettingsTab::About => "",
            SettingsTab::Microphone => "Configure input devices for voice recording.",
            SettingsTab::Models => "Manage local transcription models and processing behavior.",
            SettingsTab::Vocabulary => {
                "Manage custom vocabulary, hotwords, polish keyword sets, text polish context presets, and summary templates."
            }
            SettingsTab::LlmService => {
                "Configure LLM providers and models used for polishing, translating, and summarizing transcripts."
            }
            SettingsTab::Storage => {
                "Review local data usage and clean managed storage without deleting transcript text."
            }
            SettingsTab::Sync => {
                "End-to-end encrypted synchronization across devices with WebDAV."
            }
            SettingsTab::Network => {
                "Configure client-wide network proxy, separate GitHub & Hugging Face download mirrors, and metered-network download rules."
            }
        };
        let on_close = self.on_close.clone();
        let show_page_header = self.active_tab != SettingsTab::About;

        let body = match self.active_tab {
            SettingsTab::General => self.render_general_tab(cx).into_any_element(),
            SettingsTab::Shortcuts => self.render_shortcuts_tab(cx).into_any_element(),
            SettingsTab::About => self.render_about_tab(cx).into_any_element(),
            SettingsTab::Microphone => self.render_microphone_tab(cx).into_any_element(),
            SettingsTab::Models => self.render_models_tab(cx).into_any_element(),
            SettingsTab::Vocabulary => self.render_vocabulary_tab(cx).into_any_element(),
            SettingsTab::LlmService => self.render_llm_tab(cx).into_any_element(),
            SettingsTab::Storage => self.render_storage_tab(cx).into_any_element(),
            SettingsTab::Sync => self.render_sync_tab(cx).into_any_element(),
            SettingsTab::Network => self.render_network_tab(cx).into_any_element(),
        };

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded_r(px(RADIUS_XL - 1.0))
            .bg(tokens.bg_primary)
            // Sticky top close button row matching `.settings-close-btn-container`
            .child(
                h_flex()
                    .w_full()
                    .pt(px(16.0))
                    .pr(px(24.0))
                    .pb(px(12.0))
                    .justify_end()
                    .flex_shrink_0()
                    .children(on_close.map(|handler| {
                        SonaButton::new("settings-close-btn")
                            .ghost()
                            .md()
                            .icon(IconName::Close)
                            .on_click(move |_, window, cx| handler(window, cx))
                    })),
            )
            // Scrollable tab host matching `.settings-content-scroll`
            .child(
                v_flex()
                    .id("settings-detail-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .px(px(32.0))
                    .pb(px(32.0))
                    .child(
                        v_flex()
                            .w_full()
                            .max_w(px(776.0))
                            .gap(px(44.0))
                            .children(show_page_header.then(|| {
                                v_flex()
                                    .w_full()
                                    .gap(px(6.0))
                                    .pb(px(30.0))
                                    .border_b_1()
                                    .border_color(tokens.border)
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap(px(10.0))
                                            .child(
                                                Icon::new(header_icon)
                                                    .size(px(24.0))
                                                    .text_color(tokens.text_primary),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(22.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(tokens.text_primary)
                                                    .child(header_title),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .text_color(tokens.text_secondary)
                                            .child(subtitle),
                                    )
                            }))
                            .child(body),
                    ),
            )
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .size_full()
            .items_stretch()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.has_open_dropdown() {
                        this.close_all_dropdowns();
                        cx.notify();
                    }
                }),
            )
            .child(self.render_sidebar(window, cx))
            .child(self.render_active_pane(cx))
    }
}

pub(super) fn format_bytes(bytes: u64) -> String {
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
