use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{
    App, Global, Hsla, Pixels, WindowAppearance, hsla, px, rgb, rgba, transparent_black,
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

/// Sona semantic visual tokens ported 1:1 from `tokens.json` so views never
/// hardcode hex literals while preserving Sona's warm Notion-like palette and
/// floating-island visual hierarchy.
#[derive(Debug, Clone, Copy)]
pub struct SonaThemeTokens {
    pub resolved: ResolvedTheme,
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
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_tertiary: Hsla,
    pub text_muted: Hsla,
    pub text_disabled: Hsla,
    pub border: Hsla,
    pub border_hover: Hsla,
    pub border_subtle: Hsla,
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
    pub radius_xs: Pixels,
    pub radius_sm: Pixels,
    pub radius_md: Pixels,
    pub radius_lg: Pixels,
    pub radius_xl: Pixels,
}

impl SonaThemeTokens {
    pub fn light() -> Self {
        Self {
            resolved: ResolvedTheme::Light,
            bg_primary: rgb(0xfaf9f7).into(),
            bg_secondary: rgb(0xf3f3f2).into(),
            bg_tertiary: rgb(0xe5e5e5).into(),
            bg_elevated: rgb(0xffffff).into(),
            bg_hover: rgb(0xebebeb).into(),
            bg_active: rgb(0xe0e0e0).into(),
            bg_subtle: rgb(0xf7f6f3).into(),
            bg_secondary_soft: rgb(0xeeedea).into(),
            bg_input: rgb(0xffffff).into(),
            accent_primary: rgb(0x2f2f2f).into(),
            accent_secondary: rgb(0xe6e6e6).into(),
            text_primary: rgb(0x37352f).into(),
            text_secondary: rgb(0x787774).into(),
            text_tertiary: rgb(0x8c8b87).into(),
            text_muted: rgb(0x9b9a97).into(),
            text_disabled: rgb(0xd3d1cb).into(),
            border: rgba(0x37352f17).into(),
            border_hover: rgba(0x37352f29).into(),
            border_subtle: rgba(0x37352f0d).into(),
            brand: rgb(0x5c4d43).into(),
            brand_light: rgba(0x5c4d4314).into(),
            brand_glow: rgba(0x5c4d4324).into(),
            recording: rgb(0xe03e3e).into(),
            recording_glow: rgba(0xe03e3e33).into(),
            success: rgb(0x4ea067).into(),
            success_bg: rgba(0x4ea0671f).into(),
            success_border: rgba(0x4ea06740).into(),
            warning: rgb(0xdfab01).into(),
            warning_bg: rgba(0xdfab011f).into(),
            warning_border: rgba(0xdfab0140).into(),
            danger: rgb(0xe03e3e).into(),
            danger_bg: rgba(0xe03e3e1f).into(),
            danger_border: rgba(0xe03e3e40).into(),
            info: rgb(0x0b6e99).into(),
            info_bg: rgba(0x0b6e9920).into(),
            info_text: rgb(0xffffff).into(),
            search_highlight: rgba(0xdfab0140).into(),
            switch_checked: rgb(0x4a4a4a).into(),
            chart_1: rgb(0x7c6352).into(),
            chart_2: rgb(0x3e7b7e).into(),
            chart_3: rgb(0xb78137).into(),
            chart_4: rgb(0x5c6f89).into(),
            chart_grid: rgba(0x37352f14).into(),
            radius_xs: px(6.),
            radius_sm: px(10.),
            radius_md: px(12.),
            radius_lg: px(16.),
            radius_xl: px(20.),
        }
    }

    pub fn dark() -> Self {
        Self {
            resolved: ResolvedTheme::Dark,
            bg_primary: rgb(0x191919).into(),
            bg_secondary: rgb(0x202020).into(),
            bg_tertiary: rgb(0x2c2c2c).into(),
            bg_elevated: rgb(0x2f2f2f).into(),
            bg_hover: rgb(0x373737).into(),
            bg_active: rgb(0x3f3f3f).into(),
            bg_subtle: rgb(0x232323).into(),
            bg_secondary_soft: rgb(0x262626).into(),
            bg_input: rgb(0x252525).into(),
            accent_primary: rgb(0xe0e0e0).into(),
            accent_secondary: rgb(0x474747).into(),
            text_primary: rgb(0xd4d4d4).into(),
            text_secondary: rgb(0x9b9a97).into(),
            text_tertiary: rgb(0x808080).into(),
            text_muted: rgb(0x707070).into(),
            text_disabled: rgb(0x4a4a4a).into(),
            border: rgba(0xffffff14).into(),
            border_hover: rgba(0xffffff24).into(),
            border_subtle: rgba(0xffffff0d).into(),
            brand: rgb(0xc4b5a8).into(),
            brand_light: rgba(0xc4b5a81a).into(),
            brand_glow: rgba(0xc4b5a82e).into(),
            recording: rgb(0xe03e3e).into(),
            recording_glow: rgba(0xe03e3e52).into(),
            success: rgb(0x4ea067).into(),
            success_bg: rgba(0x4ea06728).into(),
            success_border: rgba(0x4ea06745).into(),
            warning: rgb(0xdfab01).into(),
            warning_bg: rgba(0xdfab0128).into(),
            warning_border: rgba(0xdfab0145).into(),
            danger: rgb(0xe03e3e).into(),
            danger_bg: rgba(0xe03e3e28).into(),
            danger_border: rgba(0xe03e3e45).into(),
            info: rgb(0x4da3d4).into(),
            info_bg: rgba(0x4da3d428).into(),
            info_text: rgb(0x191919).into(),
            search_highlight: rgba(0xdfab0166).into(),
            switch_checked: rgb(0x4a4a4a).into(),
            chart_1: rgb(0xc4a992).into(),
            chart_2: rgb(0x68aba9).into(),
            chart_3: rgb(0xd4a259).into(),
            chart_4: rgb(0x8a9db8).into(),
            chart_grid: rgba(0xffffff14).into(),
            radius_xs: px(6.),
            radius_sm: px(10.),
            radius_md: px(12.),
            radius_lg: px(16.),
            radius_xl: px(20.),
        }
    }

    pub fn for_resolved(resolved: ResolvedTheme) -> Self {
        match resolved {
            ResolvedTheme::Light => Self::light(),
            ResolvedTheme::Dark => Self::dark(),
        }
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
    let mode = match resolved {
        ResolvedTheme::Light => ThemeMode::Light,
        ResolvedTheme::Dark => ThemeMode::Dark,
    };

    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        theme.radius = tokens.radius_sm;
        theme.radius_lg = tokens.radius_lg;

        let c = &mut theme.colors;
        c.background = tokens.bg_primary;
        c.foreground = tokens.text_primary;
        c.secondary = tokens.bg_elevated;
        c.secondary_hover = tokens.bg_hover;
        c.secondary_active = tokens.bg_active;
        c.secondary_foreground = tokens.text_primary;
        c.muted = tokens.bg_secondary;
        c.muted_foreground = tokens.text_secondary;
        c.accent = tokens.bg_hover;
        c.accent_foreground = tokens.text_primary;
        c.border = tokens.border;
        c.input = tokens.border_hover;
        c.ring = tokens.brand;
        c.primary = tokens.accent_primary;
        c.primary_hover = match resolved {
            ResolvedTheme::Light => rgb(0x242424).into(),
            ResolvedTheme::Dark => rgb(0xeeeeee).into(),
        };
        c.primary_active = match resolved {
            ResolvedTheme::Light => rgb(0x1f1f1f).into(),
            ResolvedTheme::Dark => rgb(0xbdbdbd).into(),
        };
        c.primary_foreground = match resolved {
            ResolvedTheme::Light => hsla(0., 0., 1., 1.),
            ResolvedTheme::Dark => rgb(0x191919).into(),
        };
        c.popover = tokens.bg_elevated;
        c.popover_foreground = tokens.text_primary;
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
        c.danger = tokens.danger;
        c.warning = tokens.warning;
        c.success = tokens.success;
        c.info = tokens.info;
        c.chart_1 = tokens.chart_1;
        c.chart_2 = tokens.chart_2;
        c.chart_3 = tokens.chart_3;
        c.chart_4 = tokens.chart_4;
        c.chart_grid = tokens.chart_grid;
    });

    cx.set_global(SonaTheme { preference, tokens });
    cx.refresh_windows();
}
