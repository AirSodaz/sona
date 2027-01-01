use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    img, px, rgb,
};
use serde_json::json;

use crate::app::actions::CheckForUpdates;
use crate::components::sona::{
    SonaButton, SonaDropdownMenu, SonaDropdownOption, SonaSelectTrigger, SonaSwitch,
};
use crate::i18n::{LocalePreference, set_locale, tr};
use crate::platform::autostart::set_autostart_enabled;
use crate::platform::tray::SystemTrayGlobal;
use crate::platform::{install_native_menus, open_external_url, open_in_system};
use crate::runtime::RuntimeGlobal;
use crate::settings::diagnostics::open_diagnostics_dialog;
use crate::settings::modals::{AboutDocumentKind, open_about_document_modal};
use crate::settings::release_notes::open_release_notes_dialog;
use crate::settings::view::SettingsView;
use crate::theme::{RADIUS_LG, RADIUS_MD, SonaTheme, SonaThemeTokens, ThemePreference, apply_sona_theme};

impl SettingsView {
    pub(super) fn render_theme_preview_card(
        &self,
        pref: ThemePreference,
        label: SharedString,
        active: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let inner_radius = px(RADIUS_MD - 1.5);
        let focus_handle = window
            .use_keyed_state(
                SharedString::from(format!("settings-theme-focus-{}", pref.as_str())),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let ring = tokens.control_focus_ring();

        let render_light_window = || {
            v_flex()
                .size_full()
                .rounded(inner_radius)
                .bg(rgb(0xf5f5f5))
                .pt(px(22.0))
                .px(px(44.0))
                .child(
                    h_flex()
                        .flex_1()
                        .w_full()
                        .rounded_t(px(8.0))
                        .bg(rgb(0xffffff))
                        .overflow_hidden()
                        .child(
                            v_flex()
                                .flex_1()
                                .p(px(14.0))
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .w(px(34.0))
                                        .h(px(6.0))
                                        .rounded_full()
                                        .bg(rgb(0xe5e5e5)),
                                )
                                .child(
                                    div()
                                        .w(px(62.0))
                                        .h(px(6.0))
                                        .rounded_full()
                                        .bg(rgb(0xe5e5e5)),
                                ),
                        )
                        .child(
                            div()
                                .w(px(40.0))
                                .h_full()
                                .rounded_tr(px(8.0))
                                .bg(rgb(0xf0f0f0))
                                .border_l_1()
                                .border_color(rgb(0xe5e5e5)),
                        ),
                )
        };

        let render_dark_window = || {
            v_flex()
                .size_full()
                .rounded(inner_radius)
                .bg(rgb(0x191919))
                .pt(px(22.0))
                .px(px(44.0))
                .child(
                    h_flex()
                        .flex_1()
                        .w_full()
                        .rounded_t(px(8.0))
                        .bg(rgb(0x2a2a2a))
                        .overflow_hidden()
                        .child(
                            v_flex()
                                .flex_1()
                                .p(px(14.0))
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .w(px(34.0))
                                        .h(px(6.0))
                                        .rounded_full()
                                        .bg(rgb(0x3e3e3e)),
                                )
                                .child(
                                    div()
                                        .w(px(62.0))
                                        .h(px(6.0))
                                        .rounded_full()
                                        .bg(rgb(0x3e3e3e)),
                                ),
                        )
                        .child(
                            div()
                                .w(px(40.0))
                                .h_full()
                                .rounded_tr(px(8.0))
                                .bg(rgb(0x202020))
                                .border_l_1()
                                .border_color(rgb(0x333333)),
                        ),
                )
        };

        let render_split_auto = || {
            h_flex()
                .size_full()
                .rounded(inner_radius)
                .child(
                    v_flex()
                        .flex_1()
                        .h_full()
                        .rounded_l(inner_radius)
                        .bg(rgb(0xf5f5f5))
                        .pt(px(22.0))
                        .pl(px(44.0))
                        .child(
                            v_flex()
                                .flex_1()
                                .w_full()
                                .rounded_tl(px(8.0))
                                .bg(rgb(0xffffff))
                                .p(px(14.0))
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .w(px(34.0))
                                        .h(px(6.0))
                                        .rounded_full()
                                        .bg(rgb(0xe5e5e5)),
                                )
                                .child(
                                    div()
                                        .w(px(56.0))
                                        .h(px(6.0))
                                        .rounded_full()
                                        .bg(rgb(0xe5e5e5)),
                                ),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .h_full()
                        .rounded_r(inner_radius)
                        .bg(rgb(0x191919))
                        .pt(px(22.0))
                        .pr(px(44.0))
                        .child(
                            h_flex()
                                .flex_1()
                                .w_full()
                                .rounded_tr(px(8.0))
                                .bg(rgb(0x2a2a2a))
                                .overflow_hidden()
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .w(px(40.0))
                                        .h_full()
                                        .rounded_tr(px(8.0))
                                        .bg(rgb(0x202020))
                                        .border_l_1()
                                        .border_color(rgb(0x333333)),
                                ),
                        ),
                )
        };

        let preview = match pref {
            ThemePreference::Light => render_light_window().into_any_element(),
            ThemePreference::Dark => render_dark_window().into_any_element(),
            ThemePreference::Auto => render_split_auto().into_any_element(),
        };

        let id = SharedString::from(format!("settings-theme-{}", pref.as_str()));
        v_flex()
            .id(id)
            .flex_1()
            .items_center()
            .gap(px(12.0))
            .cursor_pointer()
            .track_focus(&focus_handle)
            .tab_stop(true)
            .focus_visible(move |s| s.rounded(px(RADIUS_MD)).shadow(ring.clone()))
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
                    .h(px(152.0))
                    .rounded(px(RADIUS_MD))
                    .border(if active { px(2.0) } else { px(1.0) })
                    .border_color(if active { tokens.brand } else { tokens.border })
                    .child(preview),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(if active {
                        FontWeight::MEDIUM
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

    pub(super) fn render_general_tab(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let state = self.app_state.read(cx);
        let current_pref = state.theme_preference;
        let current_locale_pref = state.locale_preference;
        let locale_menu_open = self.locale_menu_open;
        let font_menu_open = self.font_menu_open;
        let log_menu_open = self.log_level_menu_open;
        let selected_font = self.selected_font.clone();
        let app_state_diag = self.app_state.clone();

        let locale_options: Vec<SonaDropdownOption> = LocalePreference::ALL
            .into_iter()
            .map(|pref| {
                SonaDropdownOption::new(
                    SharedString::from(format!("settings-locale-opt-{}", pref.code())),
                    pref.label(),
                    current_locale_pref == pref,
                    cx.listener(move |this, _, _, cx| {
                        let resolved = pref.resolve();
                        set_locale(resolved, cx);
                        install_native_menus(cx);
                        if let Some(tray) = cx.try_global::<SystemTrayGlobal>() {
                            tray.sync_state(false, false);
                        }
                        this.persist_setting("appLanguage", json!(pref.code()), cx);
                        this.locale_menu_open = false;
                        this.app_state.update(cx, |s, cx| {
                            s.locale_preference = pref;
                            s.locale = resolved;
                            cx.notify();
                        });
                    }),
                )
            })
            .collect();

        let font_entries = [
            ("System Default", tr("settings.font_system", "System Default")),
            ("Inter", tr("settings.font_sans", "Sans Serif")),
            ("Noto Sans", tr("settings.font_rounded", "Rounded Sans")),
            ("Source Han Sans", tr("settings.font_serif", "Serif")),
            ("JetBrains Mono", tr("settings.font_mono", "Monospace")),
        ];
        let selected_font_label = font_entries
            .iter()
            .find(|(raw, _)| *raw == selected_font)
            .map(|(_, label)| label.clone())
            .unwrap_or_else(|| SharedString::from(selected_font.clone()));
        let font_options: Vec<SonaDropdownOption> = font_entries
            .into_iter()
            .enumerate()
            .map(|(ix, (font_name, display_label))| {
                let owned = font_name.to_string();
                SonaDropdownOption::new(
                    SharedString::from(format!("settings-font-opt-{ix}")),
                    display_label,
                    selected_font == font_name,
                    cx.listener(move |this, _, _, cx| {
                        this.selected_font = owned.clone();
                        this.font_menu_open = false;
                        this.persist_setting("font", json!(owned), cx);
                        cx.notify();
                    }),
                )
            })
            .collect();

        let log_level_label = match self.log_level.as_str() {
            "off" => SharedString::from("Off"),
            "error" => tr("settings.log_level_error", "Error"),
            "warn" => tr("settings.log_level_warn", "Warn"),
            "debug" => tr("settings.log_level_debug", "Debug"),
            "trace" => tr("settings.log_level_trace", "Trace"),
            _ => tr("settings.log_level_info", "Info"),
        };
        let log_level_options: Vec<SonaDropdownOption> = [
            ("off", SharedString::from("Off")),
            ("error", tr("settings.log_level_error", "Error")),
            ("warn", tr("settings.log_level_warn", "Warn")),
            ("info", tr("settings.log_level_info", "Info")),
            ("debug", tr("settings.log_level_debug", "Debug")),
            ("trace", tr("settings.log_level_trace", "Trace")),
        ]
        .into_iter()
        .map(|(val, label)| {
            let owned = val.to_string();
            SonaDropdownOption::new(
                SharedString::from(format!("settings-log-opt-{val}")),
                label,
                self.log_level == val,
                cx.listener(move |this, _, _, cx| {
                    this.log_level = owned.clone();
                    this.log_level_menu_open = false;
                    this.persist_setting("logLevel", json!(owned), cx);
                    cx.notify();
                }),
            )
        })
        .collect();

        let silent_disabled = !self.auto_start || !self.minimize_to_tray;
        let auto_dl_disabled = !self.auto_check_updates;

        v_flex()
            .w_full()
            .gap(px(32.0))
            // Section 1: General Preferences (Language, Theme, Font)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Languages,
                        tr("settings.general_title", "General Preferences"),
                        None,
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                tr("settings.language", "Language"),
                                Some(tr("settings.language_hint", "Change the display language.")),
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new(
                                            "settings-locale-select",
                                            current_locale_pref.label(),
                                        )
                                        .width(200.0)
                                        .open(locale_menu_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = !this.locale_menu_open;
                                            this.close_all_dropdowns();
                                            this.locale_menu_open = next;
                                            cx.notify();
                                        })),
                                    )
                                    .children(locale_menu_open.then(|| {
                                        SonaDropdownMenu::new("settings-locale-menu", 200.0)
                                            .align_right(true)
                                            .options(locale_options)
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(
                                v_flex()
                                    .w_full()
                                    .px(px(24.0))
                                    .py(px(24.0))
                                    .gap(px(16.0))
                                    .border_b_1()
                                    .border_color(tokens.border)
                                    .child(
                                        div()
                                            .text_size(px(14.5))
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
                                                window,
                                                cx,
                                            ))
                                            .child(self.render_theme_preview_card(
                                                ThemePreference::Dark,
                                                tr("settings.theme_dark", "Dark"),
                                                current_pref == ThemePreference::Dark,
                                                window,
                                                cx,
                                            ))
                                            .child(self.render_theme_preview_card(
                                                ThemePreference::Auto,
                                                tr("common.auto", "Automatic"),
                                                current_pref == ThemePreference::Auto,
                                                window,
                                                cx,
                                            )),
                                    ),
                            )
                            .child(Self::setting_row_h(
                                tr("settings.font", "Font"),
                                None,
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new(
                                            "settings-font-select",
                                            selected_font_label,
                                        )
                                        .width(240.0)
                                        .open(font_menu_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = !this.font_menu_open;
                                            this.close_all_dropdowns();
                                            this.font_menu_open = next;
                                            cx.notify();
                                        })),
                                    )
                                    .children(font_menu_open.then(|| {
                                        SonaDropdownMenu::new("settings-font-menu", 240.0)
                                            .align_right(true)
                                            .options(font_options)
                                    }))
                                    .into_any_element(),
                                false,
                                tokens,
                            )),
                    ),
            )
            // Section 2: Application Behavior, Logging & Updates (exact Tauri Section 2)
            .child(
                Self::section_card(tokens)
                    .child(Self::setting_row_h(
                        tr("settings.log_level", "Log Level"),
                        Some(tr(
                            "settings.log_level_hint",
                            "Controls how much detail Sona writes to the console and application log files.",
                        )),
                        div()
                            .relative()
                            .child(
                                SonaSelectTrigger::new("settings-log-level", log_level_label)
                                    .width(180.0)
                                    .open(log_menu_open)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let next = !this.log_level_menu_open;
                                        this.close_all_dropdowns();
                                        this.log_level_menu_open = next;
                                        cx.notify();
                                    })),
                            )
                            .children(log_menu_open.then(|| {
                                SonaDropdownMenu::new("settings-log-level-menu", 180.0)
                                    .align_right(true)
                                    .options(log_level_options)
                            }))
                            .into_any_element(),
                        true,
                        tokens,
                    ))
                    .child(Self::setting_row_h(
                        tr("settings.auto_start", "Launch on startup"),
                        Some(tr(
                            "settings.auto_start_hint",
                            "Automatically launch the application when your computer starts.",
                        )),
                        SonaSwitch::new("settings-auto-start", self.auto_start)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                if let Err(err) = set_autostart_enabled(*checked) {
                                    log::warn!("[Settings] Autostart update failed: {err}");
                                }
                                this.auto_start = *checked;
                                if !*checked {
                                    this.silent_start = false;
                                    this.persist_setting("silentStart", json!(false), cx);
                                }
                                this.persist_setting("autoStart", json!(*checked), cx);
                                cx.notify();
                            }))
                            .into_any_element(),
                        true,
                        tokens,
                    ))
                    .child(Self::setting_row_h(
                        tr("settings.minimize_to_tray", "Minimize to tray on exit"),
                        Some(tr(
                            "settings.minimize_to_tray_hint",
                            "When enabled, closing the window will minimize the application to the system tray instead of quitting.",
                        )),
                        SonaSwitch::new("settings-minimize-to-tray", self.minimize_to_tray)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.minimize_to_tray = *checked;
                                if !*checked {
                                    this.silent_start = false;
                                    this.persist_setting("silentStart", json!(false), cx);
                                }
                                this.persist_setting("minimizeToTrayOnExit", json!(*checked), cx);
                                cx.notify();
                            }))
                            .into_any_element(),
                        true,
                        tokens,
                    ))
                    .child(Self::setting_row_h(
                        tr("settings.silent_start", "Silent launch"),
                        Some(if silent_disabled {
                            tr(
                                "settings.silent_start_disabled_hint",
                                "Requires \"Launch on startup\" and \"Minimize to tray on exit\" to be enabled.",
                            )
                        } else {
                            tr(
                                "settings.silent_start_hint",
                                "Start minimized to the system tray on startup without displaying the main window.",
                            )
                        }),
                        SonaSwitch::new(
                            "settings-silent-start",
                            !silent_disabled && self.silent_start,
                        )
                        .disabled(silent_disabled)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            this.silent_start = *checked;
                            this.persist_setting("silentStart", json!(*checked), cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                        true,
                        tokens,
                    ))
                    .child(Self::setting_row_h(
                        tr(
                            "settings.auto_check_updates",
                            "Automatically check for updates",
                        ),
                        None,
                        SonaSwitch::new("settings-auto-check-updates", self.auto_check_updates)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.auto_check_updates = *checked;
                                this.persist_setting("autoCheckUpdates", json!(*checked), cx);
                                cx.notify();
                            }))
                            .into_any_element(),
                        true,
                        tokens,
                    ))
                    .child(Self::setting_row_h(
                        tr(
                            "settings.auto_download_updates",
                            "Automatically download updates",
                        ),
                        Some(if auto_dl_disabled {
                            tr(
                                "settings.auto_download_updates_disabled_hint",
                                "Requires \"Automatically check for updates\" to be enabled.",
                            )
                        } else {
                            tr(
                                "settings.auto_download_updates_hint",
                                "Automatically download updates in the background so you can restart to update or install when you exit.",
                            )
                        }),
                        SonaSwitch::new(
                            "settings-auto-download-updates",
                            !auto_dl_disabled && self.auto_download_updates,
                        )
                        .disabled(auto_dl_disabled)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            this.auto_download_updates = *checked;
                            this.persist_setting("autoDownloadUpdates", json!(*checked), cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                        false,
                        tokens,
                    )),
            )
            // Section 3: Model & Environment Diagnostics (exact Tauri Section 3)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Activity,
                        tr(
                            "settings.diagnostics.title",
                            "Model & Environment Diagnostics",
                        ),
                        Some(tr(
                            "settings.diagnostics.entry_description",
                            "Open a dedicated diagnostics page for the local transcription path, runtime readiness, and packaged environment checks.",
                        )),
                        tokens,
                    ))
                    .child(Self::section_card(tokens).child(Self::setting_row_h(
                        tr("settings.diagnostics.entry_title", "Diagnostics"),
                        Some(tr(
                            "settings.diagnostics.entry_hint",
                            "Review the current local setup and jump straight to the clearest fix when something is off.",
                        )),
                        SonaButton::new("settings-open-diagnostics")
                            .secondary()
                            .md()
                            .label(tr("settings.diagnostics.open_button", "Open Diagnostics"))
                            .on_click(move |_, window, cx| {
                                open_diagnostics_dialog(app_state_diag.clone(), window, cx);
                            })
                            .into_any_element(),
                        false,
                        tokens,
                    ))),
            )
    }

    pub(super) fn render_shortcuts_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let mod_key = if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Ctrl"
        };
        let replace_key = if cfg!(target_os = "macos") {
            "Cmd + Option + F"
        } else {
            "Ctrl + H"
        };
        let seek_edit_keys = if cfg!(target_os = "macos") {
            ("Ctrl + Alt + ←", "Ctrl + Alt + →")
        } else {
            ("Alt + ←", "Alt + →")
        };

        let kbd = |label: SharedString, tokens: SonaThemeTokens| {
            div()
                .h(px(28.0))
                .px(px(8.0))
                .min_w(px(28.0))
                .rounded(px(6.0))
                .bg(tokens.bg_secondary)
                .border_1()
                .border_color(tokens.border)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tokens.text_primary)
                .child(label)
        };

        let kbd_pair = |a: SharedString, b: SharedString, tokens: SonaThemeTokens| {
            h_flex()
                .gap(px(5.0))
                .items_center()
                .child(kbd(a, tokens))
                .child(div().text_xs().text_color(tokens.text_muted).child("/"))
                .child(kbd(b, tokens))
                .into_any_element()
        };

        v_flex()
            .w_full()
            .gap(px(32.0))
            // 1. Live Recording
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Mic,
                        tr("shortcuts.section_live", "Live Recording"),
                        None,
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                tr("shortcuts.record_start_stop", "Start / Stop Recording"),
                                None,
                                h_flex()
                                    .id("settings-shortcut-record-edit")
                                    .h(px(32.0))
                                    .px(px(10.0))
                                    .gap(px(8.0))
                                    .items_center()
                                    .rounded(px(8.0))
                                    .bg(if self.capturing_shortcut {
                                        tokens.field_focus_surface
                                    } else {
                                        tokens.bg_secondary
                                    })
                                    .border_1()
                                    .border_color(if self.capturing_shortcut {
                                        tokens.field_focus_border
                                    } else {
                                        tokens.border
                                    })
                                    .when(self.capturing_shortcut, |s| {
                                        s.shadow(tokens.field_focus_shadow())
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.capturing_shortcut = !this.capturing_shortcut;
                                        cx.notify();
                                    }))
                                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                                        if !this.capturing_shortcut {
                                            return;
                                        }
                                        if ev.keystroke.key == "escape" {
                                            this.capturing_shortcut = false;
                                            cx.notify();
                                            return;
                                        }
                                        let mut parts: Vec<String> = Vec::new();
                                        if ev.keystroke.modifiers.control {
                                            parts.push("Ctrl".into());
                                        }
                                        if ev.keystroke.modifiers.alt {
                                            parts.push("Alt".into());
                                        }
                                        if ev.keystroke.modifiers.shift {
                                            parts.push("Shift".into());
                                        }
                                        if ev.keystroke.modifiers.platform {
                                            parts.push("Cmd".into());
                                        }
                                        let key = ev.keystroke.key.to_uppercase();
                                        if !key.is_empty() {
                                            parts.push(if key == " " {
                                                "Space".into()
                                            } else {
                                                key
                                            });
                                        }
                                        if !parts.is_empty() {
                                            let combo = parts.join(" + ");
                                            this.live_record_shortcut = combo.clone();
                                            this.persist_setting(
                                                "liveRecordShortcut",
                                                json!(combo),
                                                cx,
                                            );
                                            this.capturing_shortcut = false;
                                            cx.notify();
                                        }
                                    }))
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(if self.capturing_shortcut {
                                                SharedString::from("Press keys…")
                                            } else {
                                                SharedString::from(
                                                    self.live_record_shortcut.clone(),
                                                )
                                            }),
                                    )
                                    .child(
                                        Icon::new(IconName::SquarePen)
                                            .size(px(13.0))
                                            .text_color(tokens.text_muted),
                                    )
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr("shortcuts.record_pause_resume", "Pause / Resume Recording"),
                                None,
                                kbd(SharedString::from("Space"), tokens).into_any_element(),
                                false,
                                tokens,
                            )),
                    ),
            )
            // 2. Playback (all 6 rows matching SettingsShortcutsTab.tsx)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Play,
                        tr("shortcuts.section_playback", "Playback"),
                        None,
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                tr("shortcuts.play_pause", "Play / Pause"),
                                None,
                                kbd_pair("Space".into(), "K".into(), tokens),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                SharedString::from(format!(
                                    "{} / {}",
                                    tr("shortcuts.seek_backward", "Seek Backward 5s"),
                                    tr("shortcuts.seek_forward", "Seek Forward 5s")
                                )),
                                None,
                                kbd_pair("←".into(), "→".into(), tokens),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                SharedString::from(format!(
                                    "{} / {}",
                                    tr("shortcuts.volume_up", "Volume Up"),
                                    tr("shortcuts.volume_down", "Volume Down")
                                )),
                                None,
                                kbd_pair("↑".into(), "↓".into(), tokens),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr("shortcuts.toggle_mute", "Toggle Mute"),
                                None,
                                kbd("M".into(), tokens).into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr(
                                    "shortcuts.play_pause_while_editing",
                                    "Play / pause while editing",
                                ),
                                None,
                                kbd("Alt + K".into(), tokens).into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr(
                                    "shortcuts.seek_while_editing",
                                    "Seek backward / forward 3s while editing",
                                ),
                                None,
                                kbd_pair(
                                    seek_edit_keys.0.into(),
                                    seek_edit_keys.1.into(),
                                    tokens,
                                ),
                                false,
                                tokens,
                            )),
                    ),
            )
            // 3. Search (all 5 rows matching SettingsShortcutsTab.tsx)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::Search,
                        tr("shortcuts.section_search", "Search"),
                        None,
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                tr(
                                    "shortcuts.find_current_context",
                                    "Find in current context",
                                ),
                                None,
                                kbd(SharedString::from(format!("{mod_key} + F")), tokens)
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr(
                                    "shortcuts.find_and_replace",
                                    "Find and replace in transcript",
                                ),
                                None,
                                kbd(SharedString::from(replace_key), tokens).into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr(
                                    "shortcuts.next_prev_transcript_match",
                                    "Next / previous transcript match",
                                ),
                                None,
                                kbd_pair("Enter".into(), "Shift + Enter".into(), tokens),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr(
                                    "shortcuts.navigate_workspace_results",
                                    "Navigate workspace search results",
                                ),
                                None,
                                kbd_pair("↑".into(), "↓".into(), tokens),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr(
                                    "shortcuts.clear_or_close_search",
                                    "Clear or close current search",
                                ),
                                None,
                                kbd("Esc".into(), tokens).into_any_element(),
                                false,
                                tokens,
                            )),
                    ),
            )
            // 4. Editor (all 10 rows matching SettingsShortcutsTab.tsx)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(Self::section_header(
                        IconName::SquarePen,
                        tr("shortcuts.section_editor", "Editor"),
                        None,
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                tr("shortcuts.editor_bold", "Bold"),
                                None,
                                kbd(SharedString::from(format!("{mod_key} + B")), tokens)
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr("shortcuts.editor_italic", "Italic"),
                                None,
                                kbd(SharedString::from(format!("{mod_key} + I")), tokens)
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr("shortcuts.editor_underline", "Underline"),
                                None,
                                kbd(SharedString::from(format!("{mod_key} + U")), tokens)
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr("shortcuts.editor_strikethrough", "Strikethrough"),
                                None,
                                kbd(SharedString::from(format!("{mod_key} + Shift + S")), tokens)
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr(
                                    "shortcuts.editor_split_segment",
                                    "Split segment at cursor",
                                ),
                                None,
                                kbd("Enter".into(), tokens).into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr("shortcuts.editor_save_exit", "Save and exit editing"),
                                None,
                                kbd("Shift + Enter".into(), tokens).into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr(
                                    "shortcuts.editor_save_navigate",
                                    "Save and edit next / previous segment",
                                ),
                                None,
                                kbd_pair(
                                    SharedString::from(format!("{mod_key} + Enter")),
                                    SharedString::from(format!("{mod_key} + Shift + Enter")),
                                    tokens,
                                ),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr(
                                    "shortcuts.editor_merge_prev",
                                    "Merge with previous segment (at start)",
                                ),
                                None,
                                kbd("Backspace × 2".into(), tokens).into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr(
                                    "shortcuts.editor_undo_redo",
                                    "Undo / redo transcript changes",
                                ),
                                None,
                                kbd_pair(
                                    SharedString::from(format!("{mod_key} + Z")),
                                    SharedString::from(if cfg!(target_os = "macos") {
                                        "Cmd + Shift + Z"
                                    } else {
                                        "Ctrl + Y"
                                    }),
                                    tokens,
                                ),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                tr(
                                    "shortcuts.editor_cancel",
                                    "Cancel editing (confirms if modified)",
                                ),
                                None,
                                kbd("Esc".into(), tokens).into_any_element(),
                                false,
                                tokens,
                            )),
                    ),
            )
    }

    pub(super) fn render_about_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let state = self.app_state.read(cx);
        let version = state.build_version.clone();
        let channel = state.build_channel.clone();
        let app_state_diag = self.app_state.clone();
        let version_notes = version.clone();
        let channel_notes = channel.clone();

        let action_card = |id: &'static str,
                           icon: IconName,
                           title: SharedString,
                           subtitle: SharedString,
                           trailing: IconName| {
            h_flex()
                .id(id)
                .w(px(440.0))
                .px(px(18.0))
                .py(px(14.0))
                .gap(px(14.0))
                .items_center()
                .rounded(px(RADIUS_LG))
                .bg(tokens.bg_elevated)
                .border_1()
                .border_color(tokens.border)
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .hover(move |s| s.bg(tokens.bg_subtle).border_color(tokens.border_hover))
                .child(
                    div()
                        .size(px(36.0))
                        .rounded(px(RADIUS_MD))
                        .bg(tokens.bg_secondary)
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .child(
                            Icon::new(icon)
                                .size(px(17.0))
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
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.text_primary)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(tokens.text_muted)
                                .child(subtitle),
                        ),
                )
                .child(
                    Icon::new(trailing)
                        .size(px(15.0))
                        .text_color(tokens.text_tertiary),
                )
        };

        let channel_label = if channel.eq_ignore_ascii_case("dev") {
            "Dev"
        } else {
            channel.as_ref()
        };

        v_flex()
            .w_full()
            .pt(px(46.0))
            .pb(px(16.0))
            .items_center()
            .gap(px(14.0))
            .child(
                div()
                    .size(px(64.0))
                    .rounded(px(16.0))
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border)
                    .shadow(tokens.shadow_sm())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(img("sona/icons/128x128.png").size(px(44.0))),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(26.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(tokens.text_primary)
                            .child("Sona"),
                    )
                    .child(
                        h_flex()
                            .h(px(26.0))
                            .px(px(10.0))
                            .gap(px(6.0))
                            .items_center()
                            .rounded_full()
                            .bg(tokens.bg_secondary)
                            .border_1()
                            .border_color(tokens.border)
                            .text_size(px(12.0))
                            .text_color(tokens.text_secondary)
                            .child(format!("v{version}"))
                            .child(div().text_color(tokens.border_hover).child("/"))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.warning)
                                    .child(SharedString::from(channel_label.to_string())),
                            ),
                    ),
            )
            .child(
                div()
                    .max_w(px(420.0))
                    .text_center()
                    .text_size(px(13.5))
                    .text_color(tokens.text_secondary)
                    .child(tr(
                    "settings.about_desc",
                    "Sona is a powerful, local transcript editor providing fast, accurate, and private speech-to-text capabilities.",
                )),
            )
            .child(
                v_flex()
                    .pt(px(8.0))
                    .gap(px(12.0))
                    .items_center()
                    .child(
                        action_card(
                            "about-open-github",
                            IconName::Globe,
                            tr("settings.about_source_code", "Source Code"),
                            SharedString::from("github.com/AirSodaz/sona"),
                            IconName::ExternalLink,
                        )
                        .on_click(|_, _, _| {
                            let _ = open_external_url("https://github.com/AirSodaz/sona");
                        }),
                    )
                    .child(
                        action_card(
                            "about-open-logs",
                            IconName::FolderOpen,
                            tr("settings.about_open_logs", "Open Log Folder"),
                            tr(
                                "settings.about_open_logs_desc",
                                "Open the directory where application logs are stored.",
                            ),
                            IconName::ExternalLink,
                        )
                        .on_click(|_, _, cx| {
                            if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                                let _ = open_in_system(rt.runtime.paths().default_data_dir());
                            }
                        }),
                    )
                    .child(
                        action_card(
                            "about-third-party-notices",
                            IconName::Heart,
                            tr("settings.about_built_with", "Third-Party Notices"),
                            tr(
                                "settings.about_built_with_desc",
                                "View licenses and notices for software included with Sona.",
                            ),
                            IconName::ChevronRight,
                        )
                        .on_click(|_, window, cx| {
                            open_about_document_modal(AboutDocumentKind::Notices, window, cx);
                        }),
                    )
                    .child(div().w(px(440.0)).h(px(1.0)).bg(tokens.border))
                    // Unified Update Card matching SettingsAboutTab.tsx
                    .child(
                        h_flex()
                            .w(px(440.0))
                            .px(px(18.0))
                            .py(px(14.0))
                            .gap(px(14.0))
                            .items_center()
                            .rounded(px(RADIUS_LG))
                            .bg(tokens.bg_elevated)
                            .border_1()
                            .border_color(tokens.border)
                            .child(
                                div()
                                    .size(px(36.0))
                                    .rounded(px(RADIUS_MD))
                                    .bg(tokens.bg_secondary)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .child(
                                        Icon::new(IconName::Download)
                                            .size(px(17.0))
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
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(tokens.text_primary)
                                            .child(tr(
                                                "settings.update_card_title",
                                                "Software Updates",
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(tokens.text_muted)
                                            .child(tr(
                                                "settings.update_last_checked_never",
                                                "Not checked yet",
                                            )),
                                    ),
                            )
                            .child(
                                SonaButton::new("about-check-updates-btn")
                                    .secondary()
                                    .sm()
                                    .label(tr("settings.about_check_updates", "Check for Updates"))
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(Box::new(CheckForUpdates), cx);
                                    }),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .pt(px(8.0))
                    .gap(px(14.0))
                    .items_center()
                    .child(
                        div()
                            .id("about-license-link")
                            .text_xs()
                            .text_color(tokens.text_muted)
                            .cursor_pointer()
                            .hover(move |s| s.text_color(tokens.text_primary))
                            .on_click(|_, window, cx| {
                                open_about_document_modal(AboutDocumentKind::License, window, cx);
                            })
                            .child(tr("settings.about_license", "MIT License")),
                    )
                    .child(div().text_xs().text_color(tokens.text_tertiary).child("·"))
                    .child(
                        div()
                            .id("about-release-notes-link")
                            .text_xs()
                            .text_color(tokens.text_muted)
                            .cursor_pointer()
                            .hover(move |s| s.text_color(tokens.text_primary))
                            .on_click(move |_, window, cx| {
                                open_release_notes_dialog(
                                    version_notes.clone(),
                                    channel_notes.clone(),
                                    window,
                                    cx,
                                );
                            })
                            .child(tr("settings.update_release_notes_btn", "Release notes")),
                    )
                    .child(div().text_xs().text_color(tokens.text_tertiary).child("·"))
                    .child(
                        div()
                            .id("about-diagnostics-link")
                            .text_xs()
                            .text_color(tokens.text_muted)
                            .cursor_pointer()
                            .hover(move |s| s.text_color(tokens.text_primary))
                            .on_click(move |_, window, cx| {
                                open_diagnostics_dialog(app_state_diag.clone(), window, cx);
                            })
                            .child(tr("settings.diagnostics.entry_title", "Diagnostics")),
                    ),
            )
    }
}
