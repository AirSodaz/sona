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
        let normalized = raw.trim().replace('_', "-").to_ascii_lowercase();
        if normalized == "ja" || normalized.starts_with("ja-") {
            Self::Ja
        } else if normalized == "ko" || normalized.starts_with("ko-") {
            Self::Ko
        } else if normalized == "zh" || normalized.starts_with("zh-") {
            if normalized.contains("hant")
                || normalized.contains("-tw")
                || normalized.contains("-hk")
                || normalized.contains("-mo")
            {
                Self::ZhTw
            } else {
                Self::Zh
            }
        } else {
            Self::En
        }
    }
}

/// User-selected app language preference matching Tauri's `AppLanguagePreference`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LocalePreference {
    #[default]
    Auto,
    Fixed(Locale),
}

impl LocalePreference {
    pub const ALL: [Self; 6] = [
        Self::Auto,
        Self::Fixed(Locale::En),
        Self::Fixed(Locale::Zh),
        Self::Fixed(Locale::ZhTw),
        Self::Fixed(Locale::Ja),
        Self::Fixed(Locale::Ko),
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Fixed(locale) => locale.code(),
        }
    }

    pub fn label(self) -> SharedString {
        match self {
            Self::Auto => tr("common.auto", "Automatic"),
            Self::Fixed(locale) => SharedString::from(locale.native_name()),
        }
    }

    pub fn parse(raw: &str) -> Self {
        let normalized = raw.trim().replace('_', "-").to_ascii_lowercase();
        if normalized.is_empty() || normalized == "auto" {
            Self::Auto
        } else {
            Self::Fixed(Locale::parse(&normalized))
        }
    }

    pub fn resolve(self) -> Locale {
        match self {
            Self::Auto => detect_system_locale(),
            Self::Fixed(locale) => locale,
        }
    }
}

/// Detects the OS display locale and maps it to one of Sona's supported locales.
pub fn detect_system_locale() -> Locale {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::GetUserDefaultLocaleName;
        let mut buffer = [0u16; 85];
        // SAFETY: `buffer` is a valid writable UTF-16 buffer of length `buffer.len()`.
        let len = unsafe { GetUserDefaultLocaleName(&mut buffer) };
        if len > 1 {
            let raw = String::from_utf16_lossy(&buffer[..(len as usize - 1)]);
            if !raw.trim().is_empty() {
                return Locale::parse(&raw);
            }
        }
    }

    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(var) {
            let trimmed = value.trim();
            if trimmed.is_empty()
                || trimmed.eq_ignore_ascii_case("C")
                || trimmed.eq_ignore_ascii_case("POSIX")
            {
                continue;
            }
            let tag = trimmed.split('.').next().unwrap_or(trimmed);
            return Locale::parse(tag);
        }
    }

    Locale::En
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
        assert_eq!(Locale::parse("zh_CN"), Locale::Zh);
        assert_eq!(Locale::parse("zh-TW"), Locale::ZhTw);
        assert_eq!(Locale::parse("zh_HK"), Locale::ZhTw);
        assert_eq!(Locale::parse("zh-MO"), Locale::ZhTw);
        assert_eq!(Locale::parse("zh-Hant"), Locale::ZhTw);
        assert_eq!(Locale::parse("ja-JP"), Locale::Ja);
        assert_eq!(Locale::parse("ko"), Locale::Ko);
        assert_eq!(Locale::parse("en-US"), Locale::En);
    }

    #[test]
    fn parses_locale_preferences() {
        assert_eq!(LocalePreference::parse(""), LocalePreference::Auto);
        assert_eq!(LocalePreference::parse("auto"), LocalePreference::Auto);
        assert_eq!(LocalePreference::parse("AUTO"), LocalePreference::Auto);
        assert_eq!(
            LocalePreference::parse("zh-TW"),
            LocalePreference::Fixed(Locale::ZhTw)
        );
        assert_eq!(
            LocalePreference::parse("ja_JP"),
            LocalePreference::Fixed(Locale::Ja)
        );
        assert_eq!(LocalePreference::Auto.code(), "auto");
        assert_eq!(LocalePreference::Fixed(Locale::Zh).code(), "zh");
        assert_eq!(LocalePreference::ALL.len(), 6);
        assert_eq!(LocalePreference::ALL[0], LocalePreference::Auto);
    }

    #[test]
    fn translates_known_keys_in_en_and_zh() {
        rust_i18n::set_locale("en");
        assert_eq!(tr("common.save", "fallback").as_ref(), "Save");
        assert_eq!(tr("common.auto", "fallback").as_ref(), "Automatic");
        rust_i18n::set_locale("zh");
        assert_ne!(tr("common.save", "fallback").as_ref(), "fallback");
        assert_eq!(tr("common.auto", "fallback").as_ref(), "自动");
        rust_i18n::set_locale("en");
    }
}
