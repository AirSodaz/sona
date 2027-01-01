pub mod generated_tokens;

use gpui_kit::component::scroll::ScrollbarMode;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{
    App, BoxShadow, Global, Hsla, Pixels, WindowAppearance, hsla, px, rgb, rgba, transparent_black,
};

pub use generated_tokens::{
    DARK_PALETTE, FONT_SIZE_2XL, FONT_SIZE_2XS, FONT_SIZE_3XL, FONT_SIZE_BASE, FONT_SIZE_LG,
    FONT_SIZE_MD, FONT_SIZE_SM, FONT_SIZE_XL, FONT_SIZE_XS, GeneratedThemePalette, LIGHT_PALETTE,
    RADIUS_FULL, RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XL, RADIUS_XS, SHADOW_GLOW, SHADOW_LG,
    SHADOW_MD, SHADOW_SM, SHADOW_XL, SHADOW_XS, SPACING_2XL, SPACING_LG, SPACING_MD, SPACING_SM,
    SPACING_XL, SPACING_XS, ShadowSpec, box_shadows, hsla_from_rgba,
};

/// User-selected theme preference persisted in app config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePreference {
    Light,
    Dark,
    #[default]
    Auto,
}

impl ThemePreference {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Auto => "auto",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::Auto,
        }
    }

    pub fn resolve(self, appearance: WindowAppearance) -> ResolvedTheme {
        match self {
            Self::Light => ResolvedTheme::Light,
            Self::Dark => ResolvedTheme::Dark,
            Self::Auto => match appearance {
                WindowAppearance::Dark | WindowAppearance::VibrantDark => ResolvedTheme::Dark,
                _ => ResolvedTheme::Light,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedTheme {
    Light,
    Dark,
}

/// Sona semantic visual tokens auto-generated 1:1 from
/// `platforms/desktop/frontend/src/styles/tokens.json` so views never hardcode
/// hex literals while preserving Sona's exact warm palette, control surfaces,
/// and multi-layer elevation shadows.
#[derive(Debug, Clone, Copy)]
pub struct SonaThemeTokens {
    pub resolved: ResolvedTheme,
    pub palette: &'static GeneratedThemePalette,
    pub bg_primary: Hsla,
    pub bg_secondary: Hsla,
    pub bg_tertiary: Hsla,
    pub bg_elevated: Hsla,
    pub bg_hover: Hsla,
    pub bg_active: Hsla,
    pub bg_subtle: Hsla,
    pub bg_secondary_soft: Hsla,
    pub bg_input: Hsla,
    pub accent_primary: Hsla,
    pub accent_secondary: Hsla,
    pub accent_purple: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_tertiary: Hsla,
    pub text_muted: Hsla,
    pub text_disabled: Hsla,
    pub border: Hsla,
    pub border_hover: Hsla,
    pub border_subtle: Hsla,
    pub field_focus_surface: Hsla,
    pub field_focus_border: Hsla,
    pub field_focus_halo: Hsla,
    pub brand: Hsla,
    pub brand_light: Hsla,
    pub brand_glow: Hsla,
    pub recording: Hsla,
    pub recording_glow: Hsla,
    pub success: Hsla,
    pub success_bg: Hsla,
    pub success_border: Hsla,
    pub warning: Hsla,
    pub warning_bg: Hsla,
    pub warning_border: Hsla,
    pub danger: Hsla,
    pub danger_bg: Hsla,
    pub danger_border: Hsla,
    pub info: Hsla,
    pub info_bg: Hsla,
    pub info_text: Hsla,
    pub search_highlight: Hsla,
    pub switch_checked: Hsla,
    pub chart_1: Hsla,
    pub chart_2: Hsla,
    pub chart_3: Hsla,
    pub chart_4: Hsla,
    pub chart_grid: Hsla,
    pub chart_track: Hsla,
    pub modal_backdrop: Hsla,
    pub radius_xs: Pixels,
    pub radius_sm: Pixels,
    pub radius_md: Pixels,
    pub radius_lg: Pixels,
    pub radius_xl: Pixels,
}

impl SonaThemeTokens {
    fn from_palette(resolved: ResolvedTheme, p: &'static GeneratedThemePalette) -> Self {
        let info_bg = hsla_from_rgba((p.info & 0xffff_ff00) | 0x20);
        let search_highlight = match resolved {
            ResolvedTheme::Light => hsla_from_rgba((p.warning & 0xffff_ff00) | 0x40),
            ResolvedTheme::Dark => hsla_from_rgba((p.warning & 0xffff_ff00) | 0x66),
        };
        Self {
            resolved,
            palette: p,
            bg_primary: hsla_from_rgba(p.bg_primary),
            bg_secondary: hsla_from_rgba(p.bg_secondary),
            bg_tertiary: hsla_from_rgba(p.bg_tertiary),
            bg_elevated: hsla_from_rgba(p.bg_elevated),
            bg_hover: hsla_from_rgba(p.bg_hover),
            bg_active: hsla_from_rgba(p.bg_active),
            bg_subtle: hsla_from_rgba(p.bg_subtle),
            bg_secondary_soft: hsla_from_rgba(p.bg_secondary_soft),
            bg_input: hsla_from_rgba(p.bg_input),
            accent_primary: hsla_from_rgba(p.accent_primary),
            accent_secondary: hsla_from_rgba(p.accent_secondary),
            accent_purple: hsla_from_rgba(p.accent_purple),
            text_primary: hsla_from_rgba(p.text_primary),
            text_secondary: hsla_from_rgba(p.text_secondary),
            text_tertiary: hsla_from_rgba(p.text_tertiary),
            text_muted: hsla_from_rgba(p.text_muted),
            text_disabled: hsla_from_rgba(p.text_disabled),
            border: hsla_from_rgba(p.border),
            border_hover: hsla_from_rgba(p.border_hover),
            border_subtle: hsla_from_rgba(p.border_subtle),
            field_focus_surface: hsla_from_rgba(p.apple_field_focus_surface),
            field_focus_border: hsla_from_rgba(p.apple_field_focus_border),
            field_focus_halo: hsla_from_rgba(p.apple_field_focus_halo),
            brand: hsla_from_rgba(p.brand),
            brand_light: hsla_from_rgba(p.brand_light),
            brand_glow: hsla_from_rgba(p.brand_glow),
            recording: hsla_from_rgba(p.recording),
            recording_glow: hsla_from_rgba(p.recording_glow),
            success: hsla_from_rgba(p.success),
            success_bg: hsla_from_rgba(p.success_bg),
            success_border: hsla_from_rgba(p.success_border),
            warning: hsla_from_rgba(p.warning),
            warning_bg: hsla_from_rgba(p.warning_bg),
            warning_border: hsla_from_rgba(p.warning_border),
            danger: hsla_from_rgba(p.danger),
            danger_bg: hsla_from_rgba(p.danger_bg),
            danger_border: hsla_from_rgba(p.danger_border),
            info: hsla_from_rgba(p.info),
            info_bg,
            info_text: hsla_from_rgba(p.info_text),
            search_highlight,
            switch_checked: hsla_from_rgba(p.switch_checked),
            chart_1: hsla_from_rgba(p.chart_primary),
            chart_2: hsla_from_rgba(p.chart_secondary),
            chart_3: hsla_from_rgba(p.chart_tertiary),
            chart_4: hsla_from_rgba(p.chart_quaternary),
            chart_grid: hsla_from_rgba(p.chart_grid),
            chart_track: hsla_from_rgba(p.chart_track),
            modal_backdrop: hsla_from_rgba(p.modal_backdrop_bg),
            radius_xs: px(RADIUS_XS),
            radius_sm: px(RADIUS_SM),
            radius_md: px(RADIUS_MD),
            radius_lg: px(RADIUS_LG),
            radius_xl: px(RADIUS_XL),
        }
    }

    pub fn light() -> Self {
        Self::from_palette(ResolvedTheme::Light, &LIGHT_PALETTE)
    }

    pub fn dark() -> Self {
        Self::from_palette(ResolvedTheme::Dark, &DARK_PALETTE)
    }

    pub fn for_resolved(resolved: ResolvedTheme) -> Self {
        match resolved {
            ResolvedTheme::Light => Self::light(),
            ResolvedTheme::Dark => Self::dark(),
        }
    }

    pub fn apple_control_shadow_rest(&self) -> Vec<BoxShadow> {
        box_shadows(self.palette.apple_control_shadow_rest)
    }

    pub fn apple_control_shadow_hover(&self) -> Vec<BoxShadow> {
        box_shadows(self.palette.apple_control_shadow_hover)
    }

    pub fn modal_shadow(&self) -> Vec<BoxShadow> {
        box_shadows(self.palette.modal_shadow)
    }

    pub fn modal_shadow_panel(&self) -> Vec<BoxShadow> {
        box_shadows(self.palette.modal_shadow_panel)
    }

    /// Exact Tauri `--apple-control-focus-ring`:
    /// `0 0 0 2px bg_primary, 0 0 0 4px accent_primary@18%`.
    pub fn control_focus_ring(&self) -> Vec<BoxShadow> {
        let halo_alpha = match self.resolved {
            ResolvedTheme::Light => 0x2e,
            ResolvedTheme::Dark => 0x42,
        };
        let outer = hsla_from_rgba((self.palette.accent_primary & 0xffff_ff00) | halo_alpha);
        vec![
            BoxShadow {
                color: self.bg_primary,
                offset: gpui_kit::point(px(0.0), px(0.0)),
                blur_radius: px(0.0),
                spread_radius: px(2.0),
                inset: false,
            },
            BoxShadow {
                color: outer,
                offset: gpui_kit::point(px(0.0), px(0.0)),
                blur_radius: px(0.0),
                spread_radius: px(4.0),
                inset: false,
            },
        ]
    }

    /// Exact Tauri `--button-danger-focus-ring`:
    /// `0 0 0 2px bg_primary, 0 0 0 4px error@24%`.
    pub fn danger_focus_ring(&self) -> Vec<BoxShadow> {
        let outer = hsla_from_rgba((self.palette.danger & 0xffff_ff00) | 0x3d);
        vec![
            BoxShadow {
                color: self.bg_primary,
                offset: gpui_kit::point(px(0.0), px(0.0)),
                blur_radius: px(0.0),
                spread_radius: px(2.0),
                inset: false,
            },
            BoxShadow {
                color: outer,
                offset: gpui_kit::point(px(0.0), px(0.0)),
                blur_radius: px(0.0),
                spread_radius: px(4.0),
                inset: false,
            },
        ]
    }

    /// Exact Tauri `--apple-field-focus-shadow` (`0 0 0 3px field_focus_halo`).
    pub fn field_focus_shadow(&self) -> Vec<BoxShadow> {
        vec![
            BoxShadow {
                color: hsla_from_rgba(self.palette.apple_control_topline),
                offset: gpui_kit::point(px(0.0), px(1.0)),
                blur_radius: px(0.0),
                spread_radius: px(0.0),
                inset: true,
            },
            BoxShadow {
                color: self.field_focus_halo,
                offset: gpui_kit::point(px(0.0), px(0.0)),
                blur_radius: px(0.0),
                spread_radius: px(3.0),
                inset: false,
            },
        ]
    }

    /// Soft red glow matching Tauri's `.control-button.start` (`0 4px 12px recording_glow`).
    pub fn recording_button_shadow(&self) -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: self.recording_glow,
            offset: gpui_kit::point(px(0.0), px(4.0)),
            blur_radius: px(12.0),
            spread_radius: px(0.0),
            inset: false,
        }]
    }

    pub fn shadow_xs(&self) -> Vec<BoxShadow> {
        box_shadows(SHADOW_XS)
    }

    pub fn shadow_sm(&self) -> Vec<BoxShadow> {
        box_shadows(SHADOW_SM)
    }

    pub fn shadow_md(&self) -> Vec<BoxShadow> {
        box_shadows(SHADOW_MD)
    }

    pub fn shadow_lg(&self) -> Vec<BoxShadow> {
        box_shadows(SHADOW_LG)
    }
}

/// Parses a user-supplied `#RRGGBB` hex color (for persisted project colors)
/// inside the theme layer so views never embed raw color parsing.
pub fn parse_hex_color(raw: &str) -> Option<Hsla> {
    let trimmed = raw.trim().trim_start_matches('#');
    if trimmed.len() != 6 {
        return None;
    }
    let value = u32::from_str_radix(trimmed, 16).ok()?;
    Some(rgb(value).into())
}

#[derive(Debug, Clone, Copy)]
pub struct SonaTheme {
    pub preference: ThemePreference,
    pub tokens: SonaThemeTokens,
}

impl Global for SonaTheme {}

impl SonaTheme {
    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }
}

/// Applies Sona's warm light/dark tokens simultaneously to `SonaTheme` and
/// `gpui-kit`'s global `Theme` so built-in components match Sona's aesthetic.
pub fn apply_sona_theme(preference: ThemePreference, appearance: WindowAppearance, cx: &mut App) {
    let resolved = preference.resolve(appearance);
    let tokens = SonaThemeTokens::for_resolved(resolved);
    let p = tokens.palette;
    let mode = match resolved {
        ResolvedTheme::Light => ThemeMode::Light,
        ResolvedTheme::Dark => ThemeMode::Dark,
    };

    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        theme.radius = tokens.radius_sm;
        theme.radius_lg = tokens.radius_lg;
        theme.scrollbar_mode = ScrollbarMode::Always;

        let c = &mut theme.colors;
        c.background = tokens.bg_primary;
        c.foreground = tokens.text_primary;
        c.secondary = hsla_from_rgba(p.button_secondary_bg);
        c.secondary_hover = hsla_from_rgba(p.button_secondary_bg_hover);
        c.secondary_active = hsla_from_rgba(p.button_secondary_bg_pressed);
        c.secondary_foreground = hsla_from_rgba(p.button_secondary_text);
        c.muted = tokens.bg_secondary;
        c.muted_foreground = tokens.text_secondary;
        c.accent = tokens.bg_hover;
        c.accent_foreground = tokens.text_primary;
        c.border = tokens.border;
        c.input = tokens.border_hover;
        c.ring = hsla_from_rgba(p.apple_field_focus_border);
        c.primary = hsla_from_rgba(p.button_primary_bg);
        c.primary_hover = hsla_from_rgba(p.button_primary_bg_hover);
        c.primary_active = hsla_from_rgba(p.button_primary_bg_pressed);
        c.primary_foreground = hsla_from_rgba(p.button_primary_text);
        c.popover = tokens.bg_elevated;
        c.popover_foreground = tokens.text_primary;
        c.overlay = tokens.modal_backdrop;
        c.sidebar = tokens.bg_secondary;
        c.sidebar_foreground = tokens.text_primary;
        c.sidebar_border = tokens.border;
        c.sidebar_accent = tokens.bg_hover;
        c.sidebar_accent_foreground = tokens.text_primary;
        c.title_bar = tokens.bg_secondary;
        c.title_bar_border = transparent_black();
        c.tab_bar = tokens.bg_tertiary;
        c.tab_bar_segmented = tokens.bg_tertiary;
        c.tab = tokens.bg_tertiary;
        c.tab_active = tokens.bg_elevated;
        c.tab_foreground = tokens.text_muted;
        c.tab_active_foreground = tokens.text_primary;
        c.list = tokens.bg_elevated;
        c.list_hover = tokens.bg_hover;
        c.list_active = tokens.brand_light;
        c.list_active_border = tokens.brand;
        c.danger = hsla_from_rgba(p.button_danger_bg);
        c.warning = tokens.warning;
        c.success = tokens.success;
        c.info = tokens.info;
        c.chart_1 = tokens.chart_1;
        c.chart_2 = tokens.chart_2;
        c.chart_3 = tokens.chart_3;
        c.chart_4 = tokens.chart_4;
        c.chart_grid = tokens.chart_grid;
        c.scrollbar = transparent_black();
        c.scrollbar_thumb = tokens.text_disabled;
        c.scrollbar_thumb_hover = tokens.text_muted;
        let _ = (hsla(0., 0., 0., 0.), rgba(0));
    });

    cx.set_global(SonaTheme { preference, tokens });
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_tokens_cover_light_dark_and_shadows() {
        let light = SonaThemeTokens::light();
        let dark = SonaThemeTokens::dark();
        assert_eq!(light.palette.bg_primary, 0xfaf9_f7ff);
        assert_eq!(dark.palette.bg_primary, 0x1919_19ff);
        assert_eq!(light.modal_shadow().len(), 5);
        assert_eq!(dark.modal_shadow_panel().len(), 5);
        assert!(light.apple_control_shadow_rest().len() >= 2);
    }
}
