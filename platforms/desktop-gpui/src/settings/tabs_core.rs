use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    Context, FontWeight, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, img, px, rgb,
};
use serde_json::json;

use crate::app::actions::CheckForUpdates;
use crate::components::sona::{
    SonaDropdownMenu, SonaDropdownOption, SonaSelectTrigger, SonaSwitch,
};
use crate::i18n::{Locale, set_locale, tr};
use crate::platform::autostart::set_autostart_enabled;
use crate::platform::tray::SystemTrayGlobal;
use crate::platform::{install_native_menus, open_external_url, open_in_system};
use crate::runtime::RuntimeGlobal;
use crate::settings::diagnostics::open_diagnostics_dialog;
use crate::settings::release_notes::open_release_notes_dialog;
use crate::settings::view::SettingsView;
use crate::theme::{RADIUS_LG, RADIUS_MD, SonaTheme, SonaThemeTokens, ThemePreference, apply_sona_theme};

impl SettingsView {
    pub(super) fn render_theme_preview_card(
        &self,
        pref: ThemePreference,
        label: SharedString,
        active: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let inner_radius = px(RADIUS_MD - 1.5);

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

    pub(super) fn render_general_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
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

        let font_options: Vec<SonaDropdownOption> = [
            "System Default",
            "Inter",
            "Noto Sans",
            "Source Han Sans",
            "JetBrains Mono",
        ]
        .into_iter()
        .enumerate()
        .map(|(ix, font_name)| {
            let owned = font_name.to_string();
            SonaDropdownOption::new(
                SharedString::from(format!("settings-font-opt-{ix}")),
                font_name,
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

        v_flex()
            .w_full()
            .gap(px(24.0))
            .child(Self::section_header(
                IconName::Languages,
                "General Preferences",
                None,
                tokens,
            ))
            .child(
                Self::section_card(tokens)
                    .child(Self::setting_row_h(
                        tr("settings.language", "Language"),
                        Some(SharedString::from("Change the display language.")),
                        div()
                            .relative()
                            .child(
                                SonaSelectTrigger::new(
                                    "settings-locale-select",
                                    current_locale.native_name(),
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
                    .child(Self::setting_row_h(
                        "Font",
                        None,
                        div()
                            .relative()
                            .child(
                                SonaSelectTrigger::new(
                                    "settings-font-select",
                                    SharedString::from(selected_font),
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
                        true,
                        tokens,
                    ))
                    .child(Self::setting_row_h(
                        tr("settings.auto_start", "Launch on startup"),
                        Some(tr(
                            "settings.auto_start_desc",
                            "Automatically start Sona when you sign in to your computer.",
                        )),
                        SonaSwitch::new("settings-auto-start", self.auto_start)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                if let Err(err) = set_autostart_enabled(*checked) {
                                    log::warn!("[Settings] Autostart update failed: {err}");
                                }
                                this.auto_start = *checked;
                                this.persist_setting("autoStart", json!(*checked), cx);
                                cx.notify();
                            }))
                            .into_any_element(),
                        true,
                        tokens,
                    ))
                    .child(Self::setting_row_h(
                        tr("settings.silent_start", "Silent Start"),
                        Some(tr(
                            "settings.silent_start_desc",
                            "Start minimized to the system tray when launched at login.",
                        )),
                        SonaSwitch::new("settings-silent-start", self.silent_start)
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
                        tr("settings.minimize_to_tray", "Minimize to Tray"),
                        Some(tr(
                            "settings.minimize_to_tray_desc",
                            "Keep Sona running in the system tray when closing the main window.",
                        )),
                        SonaSwitch::new("settings-minimize-to-tray", self.minimize_to_tray)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.minimize_to_tray = *checked;
                                this.persist_setting("minimizeToTrayOnExit", json!(*checked), cx);
                                cx.notify();
                            }))
                            .into_any_element(),
                        false,
                        tokens,
                    )),
            )
    }

    pub(super) fn render_shortcuts_tab(&self, cx: &Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let mod_key = if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Ctrl"
        };

        let kbd = |label: SharedString, tokens: SonaThemeTokens| {
            div()
                .h(px(28.0))
                .px(px(10.0))
                .rounded(px(7.0))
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

        v_flex()
            .w_full()
            .gap(px(28.0))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(14.0))
                    .child(Self::section_header(
                        IconName::Mic,
                        "Live Recording",
                        None,
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                "Start / Stop Recording",
                                None,
                                h_flex()
                                    .gap(px(8.0))
                                    .items_center()
                                    .child(kbd(SharedString::from(format!("{mod_key} + Space")), tokens))
                                    .child(
                                        Icon::new(IconName::SquarePen)
                                            .size(px(14.0))
                                            .text_color(tokens.text_muted),
                                    )
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                "Pause / Resume Recording",
                                None,
                                kbd(SharedString::from("Space"), tokens).into_any_element(),
                                false,
                                tokens,
                            )),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(14.0))
                    .child(Self::section_header(IconName::Play, "Playback", None, tokens))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                "Play / Pause",
                                None,
                                h_flex()
                                    .gap(px(6.0))
                                    .items_center()
                                    .child(kbd(SharedString::from("Space"), tokens))
                                    .child(div().text_xs().text_color(tokens.text_muted).child("/"))
                                    .child(kbd(SharedString::from("K"), tokens))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                "Seek Backward 5s / Seek Forward 5s",
                                None,
                                h_flex()
                                    .gap(px(6.0))
                                    .items_center()
                                    .child(kbd(SharedString::from("←"), tokens))
                                    .child(div().text_xs().text_color(tokens.text_muted).child("/"))
                                    .child(kbd(SharedString::from("→"), tokens))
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
                        IconName::SquarePen,
                        "Editor & Navigation",
                        None,
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                "Bold / Italic / Underline",
                                None,
                                kbd(SharedString::from(format!("{mod_key} + B / I / U")), tokens)
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                "Undo / Redo",
                                None,
                                h_flex()
                                    .gap(px(6.0))
                                    .items_center()
                                    .child(kbd(SharedString::from(format!("{mod_key} + Z")), tokens))
                                    .child(div().text_xs().text_color(tokens.text_muted).child("/"))
                                    .child(kbd(SharedString::from(format!("{mod_key} + Y")), tokens))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                "Open Settings",
                                None,
                                kbd(SharedString::from(format!("{mod_key} + ,")), tokens)
                                    .into_any_element(),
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
                           title: &'static str,
                           subtitle: &'static str| {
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
                    .child("Sona is a powerful, local transcript editor providing fast, accurate, and private speech-to-text capabilities."),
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
                            "Source Code",
                            "github.com/AirSodaz/sona",
                        )
                        .on_click(|_, _, _| {
                            let _ = open_external_url("https://github.com/AirSodaz/sona");
                        }),
                    )
                    .child(
                        action_card(
                            "about-open-logs",
                            IconName::FolderOpen,
                            "Open Log Folder",
                            "Open the directory where application logs are stored.",
                        )
                        .on_click(|_, _, cx| {
                            if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                                let _ = open_in_system(rt.runtime.paths().default_data_dir());
                            }
                        }),
                    )
                    .child(
                        action_card(
                            "about-release-notes",
                            IconName::Heart,
                            "Third-Party Notices",
                            "View licenses and notices for software included with Sona.",
                        )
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
                        action_card(
                            "about-check-updates",
                            IconName::Download,
                            "Software Updates",
                            "Check for Updates from GitHub Releases.",
                        )
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(CheckForUpdates), cx);
                        }),
                    ),
            )
            .child(
                h_flex()
                    .pt(px(8.0))
                    .gap(px(14.0))
                    .items_center()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(tokens.text_tertiary)
                            .child("MIT License"),
                    )
                    .child(div().text_size(px(12.0)).text_color(tokens.border_hover).child("·"))
                    .child(
                        div()
                            .id("about-open-diagnostics")
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .text_color(tokens.text_tertiary)
                            .hover(|s| s.text_color(tokens.text_primary))
                            .on_click(move |_, window, cx| {
                                open_diagnostics_dialog(app_state_diag.clone(), window, cx);
                            })
                            .child("System Diagnostics"),
                    ),
            )
    }
}
