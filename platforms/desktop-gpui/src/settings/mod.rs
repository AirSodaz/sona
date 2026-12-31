use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{App, Entity, ParentElement as _, SharedString, Styled as _, Window, div, px};

use crate::i18n::{Locale, set_locale, tr};
use crate::platform::{install_native_menus, open_in_system};
use crate::runtime::AppState;
use crate::theme::{SonaTheme, ThemePreference, apply_sona_theme};

/// Opens Sona's Settings modal via GPUI `Root` dialog layer with live theme,
/// 5-language locale switching, and verified shared storage paths.
pub fn open_settings_dialog(app_state: Entity<AppState>, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |dialog, window, cx| {
        let tokens = SonaTheme::global(cx).tokens;
        let state = app_state.read(cx);
        let current_pref = state.theme_preference;
        let current_locale = state.locale;
        let storage_info = state.storage_info.clone();
        let build_version = state.build_version.clone();

        let theme_buttons = [
            (ThemePreference::Light, "settings.theme_light", "Light"),
            (ThemePreference::Dark, "settings.theme_dark", "Dark"),
            (ThemePreference::Auto, "common.auto", "Automatic"),
        ]
        .into_iter()
        .map(|(pref, key, fallback)| {
            let state_handle = app_state.clone();
            let id = SharedString::from(format!("settings-theme-{}", pref.as_str()));
            Button::new(id)
                .outline()
                .small()
                .selected(current_pref == pref)
                .label(tr(key, fallback))
                .on_click(move |_, window, cx| {
                    let appearance = window.appearance();
                    apply_sona_theme(pref, appearance, cx);
                    state_handle.update(cx, |s, cx| {
                        s.theme_preference = pref;
                        cx.notify();
                    });
                })
        });

        let locale_buttons = Locale::ALL.into_iter().map(|loc| {
            let state_handle = app_state.clone();
            let id = SharedString::from(format!("settings-locale-{}", loc.code()));
            Button::new(id)
                .outline()
                .small()
                .selected(current_locale == loc)
                .label(loc.native_name())
                .on_click(move |_, _, cx| {
                    set_locale(loc, cx);
                    install_native_menus(cx);
                    state_handle.update(cx, |s, cx| {
                        s.locale = loc;
                        cx.notify();
                    });
                })
        });

        let data_dir_row = storage_info.as_ref().map(|info| {
            let data_path = std::path::PathBuf::from(&info.data_dir);
            let models_path = info.models_dir.clone();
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
                                        .child(tr("settings.storage.data_dir", "Data Directory")),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(tokens.text_primary)
                                        .child(SharedString::from(info.data_dir.clone())),
                                ),
                        )
                        .child(
                            Button::new("settings-open-data-dir")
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
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(tokens.text_secondary)
                                .child(tr("settings.storage.models_dir", "Models Directory")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(tokens.text_primary)
                                .child(SharedString::from(models_path)),
                        ),
                )
        });

        let _ = window;
        dialog
            .title(tr("header.settings", "Settings"))
            .w(px(640.0))
            .child(
                v_flex()
                    .gap_4()
                    .py_2()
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
                    .children(data_dir_row)
                    .child(
                        h_flex()
                            .justify_between()
                            .pt_2()
                            .border_t_1()
                            .border_color(tokens.border_subtle)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(tokens.text_tertiary)
                                    .child(tr("settings.about", "About")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(tokens.text_secondary)
                                    .child(SharedString::from(format!("Sona {build_version}"))),
                            ),
                    ),
            )
    });
}
