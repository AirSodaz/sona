use gpui_kit::{App, Global, SharedString};

/// Supported UI locales matching Sona's 5 bundled translation files in `locales/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    #[default]
    En,
    Zh,
    ZhTw,
    Ja,
    Ko,
}

impl Locale {
    pub const ALL: [Self; 5] = [Self::En, Self::Zh, Self::ZhTw, Self::Ja, Self::Ko];

    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Zh => "zh",
            Self::ZhTw => "zh-TW",
            Self::Ja => "ja",
            Self::Ko => "ko",
        }
    }

    pub fn native_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Zh => "简体中文",
            Self::ZhTw => "繁體中文",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
        }
    }

    pub fn parse(raw: &str) -> Self {
        let normalized = raw.trim().to_ascii_lowercase();
        if normalized.starts_with("zh-tw")
            || normalized.starts_with("zh_tw")
            || normalized.starts_with("zh-hk")
            || normalized.starts_with("zh-hant")
        {
            Self::ZhTw
        } else if normalized.starts_with("zh") {
            Self::Zh
        } else if normalized.starts_with("ja") {
            Self::Ja
        } else if normalized.starts_with("ko") {
            Self::Ko
        } else {
            Self::En
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ActiveLocale(pub Locale);

impl Global for ActiveLocale {}

pub fn set_locale(locale: Locale, cx: &mut App) {
    rust_i18n::set_locale(locale.code());
    cx.set_global(ActiveLocale(locale));
    cx.refresh_windows();
}

pub fn current_locale(cx: &App) -> Locale {
    cx.try_global::<ActiveLocale>()
        .map(|entry| entry.0)
        .unwrap_or_default()
}

/// Translates a dot-separated key using the active `rust-i18n` locale, falling
/// back to `default_value` when the key is absent.
pub fn tr(key: &str, default_value: &str) -> SharedString {
    let translated = rust_i18n::t!(key);
    if translated.as_ref() == key {
        SharedString::from(default_value.to_string())
    } else {
        SharedString::from(translated.into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_locale_variants() {
        assert_eq!(Locale::parse("zh-CN"), Locale::Zh);
        assert_eq!(Locale::parse("zh-TW"), Locale::ZhTw);
        assert_eq!(Locale::parse("zh-Hant"), Locale::ZhTw);
        assert_eq!(Locale::parse("ja-JP"), Locale::Ja);
        assert_eq!(Locale::parse("ko"), Locale::Ko);
        assert_eq!(Locale::parse("en-US"), Locale::En);
    }

    #[test]
    fn translates_known_keys_in_en_and_zh() {
        rust_i18n::set_locale("en");
        assert_eq!(tr("common.save", "fallback").as_ref(), "Save");
        rust_i18n::set_locale("zh");
        assert_ne!(tr("common.save", "fallback").as_ref(), "fallback");
        rust_i18n::set_locale("en");
    }
}
