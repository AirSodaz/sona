//! Language capability, coercion, and display helpers matching Tauri's
//! `platforms/desktop/frontend/src/utils/languages.ts` and
//! `TranscriptionOptions.tsx` 1:1.

use gpui_kit::SharedString;
use sona_core::models::preset_models::LanguageMode;

use crate::i18n::{Locale, tr};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageOption {
    pub value: String,
    pub label: SharedString,
    pub group: Option<SharedString>,
}

const COMMON_LANGUAGE_CODES: &[&str] = &["zh", "en", "ja", "ko", "yue"];

/// Matches `TranscriptionOptions.tsx` capsule summary label for `auto`.
pub fn auto_capsule_label(locale: Locale) -> SharedString {
    match locale {
        Locale::Zh | Locale::ZhTw => SharedString::from("自动检测"),
        Locale::Ja => SharedString::from("自動"),
        Locale::Ko => SharedString::from("자동"),
        Locale::En => SharedString::from("Auto"),
    }
}

/// Matches `buildLanguagePickerOptions` in `languages.ts` for the `auto` entry.
pub fn auto_picker_label(locale: Locale) -> SharedString {
    match locale {
        Locale::Zh => SharedString::from("自动检测"),
        Locale::ZhTw => SharedString::from("自動偵測"),
        Locale::Ja => SharedString::from("自動検出"),
        Locale::Ko => SharedString::from("자동 감지"),
        Locale::En => SharedString::from("Auto detect"),
    }
}

/// Localized display name matching `languages.ts` (`FALLBACK_NAMES` + common CJK exonyms).
pub fn language_display_name(code: &str, locale: Locale) -> SharedString {
    let lower = code.trim().to_ascii_lowercase();
    if matches!(locale, Locale::Zh | Locale::ZhTw) {
        let zh = match lower.as_str() {
            "zh" => Some("中文"),
            "en" => Some("英语"),
            "ja" => Some("日语"),
            "ko" => Some(if matches!(locale, Locale::ZhTw) {
                "韓語"
            } else {
                "韩语"
            }),
            "yue" => Some(if matches!(locale, Locale::ZhTw) {
                "粵語"
            } else {
                "粤语"
            }),
            "fr" => Some("法语"),
            "de" => Some("德语"),
            "es" => Some("西班牙语"),
            "it" => Some("意大利语"),
            "pt" => Some("葡萄牙语"),
            "ru" => Some("俄语"),
            "ar" => Some("阿拉伯语"),
            "hi" => Some("印地语"),
            "th" => Some("泰语"),
            "vi" => Some("越南语"),
            "id" => Some("印度尼西亚语"),
            "ms" => Some("马来语"),
            "nl" => Some("荷兰语"),
            "pl" => Some("波兰语"),
            "tr" => Some("土耳其语"),
            "uk" => Some("乌克兰语"),
            "cs" => Some("捷克语"),
            "sv" => Some("瑞典语"),
            "da" => Some("丹麦语"),
            "fi" => Some("芬兰语"),
            "no" | "nn" => Some("挪威语"),
            "el" => Some("希腊语"),
            "he" => Some("希伯来语"),
            "hu" => Some("匈牙利语"),
            "ro" => Some("罗马尼亚语"),
            _ => None,
        };
        if let Some(name) = zh {
            return SharedString::from(name);
        }
    } else if matches!(locale, Locale::Ja) {
        let ja = match lower.as_str() {
            "zh" => Some("中国語"),
            "en" => Some("英語"),
            "ja" => Some("日本語"),
            "ko" => Some("韓国語"),
            "yue" => Some("広東語"),
            "fr" => Some("フランス語"),
            "de" => Some("ドイツ語"),
            "es" => Some("スペイン語"),
            "it" => Some("イタリア語"),
            "pt" => Some("ポルトガル語"),
            "ru" => Some("ロシア語"),
            _ => None,
        };
        if let Some(name) = ja {
            return SharedString::from(name);
        }
    } else if matches!(locale, Locale::Ko) {
        let ko = match lower.as_str() {
            "zh" => Some("중국어"),
            "en" => Some("영어"),
            "ja" => Some("일본어"),
            "ko" => Some("한국어"),
            "yue" => Some("광둥어"),
            "fr" => Some("프랑스어"),
            "de" => Some("독일어"),
            "es" => Some("스페인어"),
            "it" => Some("이탈리아어"),
            "pt" => Some("포르투갈어"),
            "ru" => Some("러시아어"),
            _ => None,
        };
        if let Some(name) = ko {
            return SharedString::from(name);
        }
    }

    let en = match lower.as_str() {
        "af" => "Afrikaans",
        "am" => "Amharic",
        "ar" => "Arabic",
        "as" => "Assamese",
        "az" => "Azerbaijani",
        "ba" => "Bashkir",
        "be" => "Belarusian",
        "bg" => "Bulgarian",
        "bn" => "Bengali",
        "bo" => "Tibetan",
        "br" => "Breton",
        "bs" => "Bosnian",
        "ca" => "Catalan",
        "cs" => "Czech",
        "cy" => "Welsh",
        "da" => "Danish",
        "de" => "German",
        "el" => "Greek",
        "en" => "English",
        "es" => "Spanish",
        "et" => "Estonian",
        "eu" => "Basque",
        "fa" => "Persian",
        "fi" => "Finnish",
        "fil" => "Filipino",
        "fo" => "Faroese",
        "fr" => "French",
        "gl" => "Galician",
        "gu" => "Gujarati",
        "ha" => "Hausa",
        "haw" => "Hawaiian",
        "he" => "Hebrew",
        "hi" => "Hindi",
        "hr" => "Croatian",
        "ht" => "Haitian Creole",
        "hu" => "Hungarian",
        "hy" => "Armenian",
        "id" => "Indonesian",
        "is" => "Icelandic",
        "it" => "Italian",
        "ja" => "Japanese",
        "jv" | "jw" => "Javanese",
        "ka" => "Georgian",
        "kab" => "Kabyle",
        "kk" => "Kazakh",
        "km" => "Khmer",
        "kn" => "Kannada",
        "ko" => "Korean",
        "ks" => "Kashmiri",
        "ky" => "Kyrgyz",
        "la" => "Latin",
        "lb" => "Luxembourgish",
        "ln" => "Lingala",
        "lo" => "Lao",
        "lt" => "Lithuanian",
        "lv" => "Latvian",
        "mg" => "Malagasy",
        "mi" => "Maori",
        "mk" => "Macedonian",
        "ml" => "Malayalam",
        "mn" => "Mongolian",
        "mr" => "Marathi",
        "ms" => "Malay",
        "mt" => "Maltese",
        "my" => "Myanmar",
        "ne" => "Nepali",
        "nl" => "Dutch",
        "nn" => "Nynorsk",
        "no" => "Norwegian",
        "oc" => "Occitan",
        "or" => "Odia",
        "pa" => "Punjabi",
        "pl" => "Polish",
        "ps" => "Pashto",
        "pt" => "Portuguese",
        "ro" => "Romanian",
        "ru" => "Russian",
        "sa" => "Sanskrit",
        "sd" => "Sindhi",
        "si" => "Sinhala",
        "sk" => "Slovak",
        "sl" => "Slovenian",
        "sn" => "Shona",
        "so" => "Somali",
        "sq" => "Albanian",
        "sr" => "Serbian",
        "su" => "Sundanese",
        "sv" => "Swedish",
        "sw" => "Swahili",
        "ta" => "Tamil",
        "te" => "Telugu",
        "tg" => "Tajik",
        "th" => "Thai",
        "tk" => "Turkmen",
        "tl" => "Tagalog",
        "tr" => "Turkish",
        "tt" => "Tatar",
        "ug" => "Uyghur",
        "uk" => "Ukrainian",
        "ur" => "Urdu",
        "uz" => "Uzbek",
        "vi" => "Vietnamese",
        "yi" => "Yiddish",
        "yo" => "Yoruba",
        "yue" => "Cantonese",
        "zh" => "Chinese",
        _ => return SharedString::from(code.to_uppercase()),
    };
    SharedString::from(en)
}

/// Exact 1:1 port of `buildLanguagePickerOptions` in `languages.ts`.
pub fn build_language_picker_options(
    mode: Option<LanguageMode>,
    languages: &[String],
    locale: Locale,
) -> Vec<LanguageOption> {
    let Some(mode) = mode else {
        return vec![LanguageOption {
            value: "auto".to_string(),
            label: auto_capsule_label(locale),
            group: None,
        }];
    };

    let auto_option = || LanguageOption {
        value: "auto".to_string(),
        label: auto_picker_label(locale),
        group: None,
    };

    match mode {
        LanguageMode::Fixed => {
            if let Some(only) = languages.first() {
                vec![LanguageOption {
                    value: only.clone(),
                    label: language_display_name(only, locale),
                    group: None,
                }]
            } else {
                vec![auto_option()]
            }
        }
        LanguageMode::Selectable => {
            let common_group = tr("languages.common", "Common languages");
            let mut common = Vec::new();
            let mut rest = Vec::new();
            for code in languages {
                let is_common = COMMON_LANGUAGE_CODES
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(code));
                let opt = LanguageOption {
                    value: code.clone(),
                    label: language_display_name(code, locale),
                    group: is_common.then(|| common_group.clone()),
                };
                if is_common {
                    common.push(opt);
                } else {
                    rest.push(opt);
                }
            }
            let mut out = Vec::with_capacity(1 + common.len() + rest.len());
            out.push(auto_option());
            out.extend(common);
            out.extend(rest);
            out
        }
        LanguageMode::Auto | LanguageMode::None => vec![auto_option()],
    }
}

/// Exact 1:1 port of `coerceLanguage` in `languages.ts`.
pub fn coerce_language(
    mode: Option<LanguageMode>,
    languages: &[String],
    configured: &str,
) -> String {
    let trimmed = configured.trim();
    let lang = if trimmed.is_empty() { "auto" } else { trimmed };
    let Some(mode) = mode else {
        return lang.to_string();
    };
    match mode {
        LanguageMode::None => "auto".to_string(),
        LanguageMode::Fixed => languages
            .first()
            .cloned()
            .unwrap_or_else(|| "auto".to_string()),
        LanguageMode::Selectable => {
            if lang.eq_ignore_ascii_case("auto") {
                return "auto".to_string();
            }
            languages
                .iter()
                .find(|code| code.eq_ignore_ascii_case(lang))
                .cloned()
                .unwrap_or_else(|| "auto".to_string())
        }
        LanguageMode::Auto => "auto".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coerces_language_per_mode() {
        let langs = vec!["zh".to_string(), "en".to_string(), "ja".to_string()];
        assert_eq!(
            coerce_language(Some(LanguageMode::Auto), &langs, "ja"),
            "auto"
        );
        assert_eq!(
            coerce_language(Some(LanguageMode::Fixed), &["zh".into()], "en"),
            "zh"
        );
        assert_eq!(
            coerce_language(Some(LanguageMode::Selectable), &langs, "EN"),
            "en"
        );
        assert_eq!(
            coerce_language(Some(LanguageMode::Selectable), &langs, "fr"),
            "auto"
        );
    }

    #[test]
    fn groups_common_languages_first() {
        let langs = vec![
            "fr".to_string(),
            "zh".to_string(),
            "de".to_string(),
            "en".to_string(),
        ];
        let opts =
            build_language_picker_options(Some(LanguageMode::Selectable), &langs, Locale::En);
        assert_eq!(opts.len(), 5);
        assert_eq!(opts[0].value, "auto");
        assert_eq!(opts[1].value, "zh");
        assert!(opts[1].group.is_some());
        assert_eq!(opts[2].value, "en");
        assert!(opts[2].group.is_some());
        assert_eq!(opts[3].value, "fr");
        assert!(opts[3].group.is_none());
    }
}
