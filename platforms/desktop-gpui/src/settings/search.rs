use crate::i18n::tr;
use gpui_kit::SharedString;

/// The 10 canonical Settings tabs organized in Sona's exact 4 sidebar groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Shortcuts,
    About,
    Microphone,
    Models,
    Vocabulary,
    LlmService,
    Storage,
    Sync,
    Network,
}

#[derive(Debug, Clone, Copy)]
pub struct SettingsTabGroup {
    pub label_key: &'static str,
    pub default_label: &'static str,
    pub tabs: &'static [SettingsTab],
}

pub const SETTINGS_TAB_GROUPS: &[SettingsTabGroup] = &[
    SettingsTabGroup {
        label_key: "settings.group.general",
        default_label: "General",
        tabs: &[
            SettingsTab::General,
            SettingsTab::Shortcuts,
            SettingsTab::About,
        ],
    },
    SettingsTabGroup {
        label_key: "settings.group.audio",
        default_label: "Audio & Models",
        tabs: &[
            SettingsTab::Microphone,
            SettingsTab::Models,
            SettingsTab::Vocabulary,
        ],
    },
    SettingsTabGroup {
        label_key: "settings.group.intelligence",
        default_label: "Intelligence",
        tabs: &[SettingsTab::LlmService],
    },
    SettingsTabGroup {
        label_key: "settings.group.infrastructure",
        default_label: "Infrastructure",
        tabs: &[
            SettingsTab::Storage,
            SettingsTab::Sync,
            SettingsTab::Network,
        ],
    },
];

impl SettingsTab {
    pub fn id(self) -> &'static str {
        match self {
            Self::General => "settings-tab-general",
            Self::Shortcuts => "settings-tab-shortcuts",
            Self::About => "settings-tab-about",
            Self::Microphone => "settings-tab-microphone",
            Self::Models => "settings-tab-models",
            Self::Vocabulary => "settings-tab-vocabulary",
            Self::LlmService => "settings-tab-llm-service",
            Self::Storage => "settings-tab-storage",
            Self::Sync => "settings-tab-sync",
            Self::Network => "settings-tab-network",
        }
    }

    pub fn label(self) -> SharedString {
        match self {
            Self::General => tr("settings.general", "General"),
            Self::Shortcuts => tr("shortcuts.title", "Shortcuts"),
            Self::About => tr("settings.about", "About"),
            Self::Microphone => tr("settings.input_device", "Input Device"),
            Self::Models => tr("settings.model_hub", "Model Settings"),
            Self::Vocabulary => tr("settings.vocabulary", "Vocabulary"),
            Self::LlmService => tr("settings.llm.title", "LLM Service"),
            Self::Storage => tr("settings.storage.title", "Storage"),
            Self::Sync => tr("settings.sync.title", "Cloud Sync"),
            Self::Network => tr("settings.network.title", "Network"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SettingsSearchEntry {
    pub tab: SettingsTab,
    pub title: SharedString,
    pub keywords: &'static str,
}

/// Searches all indexed Settings entries case-insensitively across localized
/// titles and canonical keywords (English + Chinese).
pub fn search_settings(query: &str) -> Vec<SettingsSearchEntry> {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }

    let index: &[(SettingsTab, &str, &str, &str)] = &[
        (
            SettingsTab::General,
            "settings.appearance",
            "Appearance & Theme",
            "theme light dark auto 主题 浅色 深色 外观",
        ),
        (
            SettingsTab::General,
            "settings.language",
            "Interface Language",
            "language locale english chinese japanese korean 语言 简体 繁体 日语 韩语",
        ),
        (
            SettingsTab::General,
            "settings.minimize_to_tray",
            "Minimize to Tray",
            "tray autostart close quit 托盘 开机自启 退出",
        ),
        (
            SettingsTab::Shortcuts,
            "shortcuts.title",
            "Keyboard Shortcuts",
            "hotkey keybinding global shortcut voice typing 快捷键 热键",
        ),
        (
            SettingsTab::About,
            "settings.about",
            "About & Updates",
            "version update license github release notes 版本 更新 开源协议",
        ),
        (
            SettingsTab::Microphone,
            "settings.input_device",
            "Audio Input & Loopback Devices",
            "microphone audio device loopback speaker 麦克风 音频 设备 系统声音",
        ),
        (
            SettingsTab::Models,
            "settings.model_hub",
            "ASR & Companion Models",
            "model whisper sensevoice qwen sherpa llama vad punctuation cuda 模型 下载 显存",
        ),
        (
            SettingsTab::Vocabulary,
            "settings.vocabulary",
            "Dictionary, Context & Speaker Profiles",
            "dictionary hotwords vocabulary context speaker summary template 词典 热词 声纹 摘要模板",
        ),
        (
            SettingsTab::LlmService,
            "settings.llm.title",
            "LLM Providers & AI Tasks",
            "llm openai anthropic gemini deepseek ollama polish translate summary 大模型 供应商 润色 翻译",
        ),
        (
            SettingsTab::Storage,
            "settings.storage.title",
            "Storage Locations & Backup",
            "storage disk database backup restore migration audio cleanup 存储 备份 迁移 清理",
        ),
        (
            SettingsTab::Sync,
            "settings.sync.title",
            "End-to-End Encrypted Cloud Sync",
            "sync webdav s3 vault recovery qr conflict 云同步 加密 配对 冲突",
        ),
        (
            SettingsTab::Network,
            "settings.network.title",
            "Network Proxy & Mirrors",
            "proxy http socks mirror github huggingface metered 代理 镜像 网络",
        ),
    ];

    index
        .iter()
        .filter_map(|&(tab, key, fallback, keywords)| {
            let title = tr(key, fallback);
            let matched = title.to_ascii_lowercase().contains(&needle)
                || keywords.to_ascii_lowercase().contains(&needle)
                || tab.label().to_ascii_lowercase().contains(&needle);
            matched.then_some(SettingsSearchEntry {
                tab,
                title,
                keywords,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_settings_across_english_and_chinese_keywords() {
        let proxy_hits = search_settings("proxy");
        assert!(proxy_hits.iter().any(|h| h.tab == SettingsTab::Network));

        let zh_hits = search_settings("声纹");
        assert!(zh_hits.iter().any(|h| h.tab == SettingsTab::Vocabulary));

        let model_hits = search_settings("whisper");
        assert!(model_hits.iter().any(|h| h.tab == SettingsTab::Models));
    }
}
