use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
    transparent_black,
};
use sona_core::models::catalog::ModelSummary;
use sona_core::network::NetworkProxyMode;
use sona_desktop_runtime::network::extract_network_settings_from_config;
use sona_desktop_runtime::{AudioDevicesSnapshot, StorageDiskBreakdown};

use crate::components::sona::{
    SonaButton, SonaDialogVariant, SonaScrollableElement as _, open_sona_confirm,
};
use crate::i18n::tr;
use crate::platform::autostart::is_autostart_enabled;
use crate::runtime::{AppState, RuntimeGlobal, TokioRuntimeGlobal};
use crate::settings::search::{SETTINGS_TAB_GROUPS, SettingsTab, search_settings};
use crate::theme::{RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XL, SonaTheme, SonaThemeTokens};

pub(super) type CloseSettingsHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// In-flight preset model download state tracked by `SettingsView`.
#[derive(Clone, Debug)]
pub(super) struct ActiveModelDownload {
    pub progress: f32,
    pub status: String,
    pub cancel: Arc<tokio::sync::Notify>,
}

/// Configured LLM provider entry editable in Settings -> LLM Service.
#[derive(Clone, Debug)]
pub(super) struct ConfiguredLlmProvider {
    pub id: String,
    pub label: String,
    pub api_host: String,
    pub api_key: String,
    pub requires_api_key: bool,
    pub is_translation_only: bool,
    pub is_custom: bool,
}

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
    pub(super) log_level: String,
    pub(super) log_level_menu_open: bool,
    pub(super) auto_start: bool,
    pub(super) silent_start: bool,
    pub(super) minimize_to_tray: bool,
    pub(super) auto_check_updates: bool,
    pub(super) auto_download_updates: bool,
    // Shortcuts tab
    pub(super) live_record_shortcut: String,
    pub(super) capturing_shortcut: bool,
    // Input Device (Microphone) tab
    pub(super) audio_devices: AudioDevicesSnapshot,
    pub(super) selected_mic_name: String,
    pub(super) mic_menu_open: bool,
    pub(super) mic_boost: f32,
    pub(super) keep_mic_active: bool,
    pub(super) selected_system_audio: String,
    pub(super) system_audio_menu_open: bool,
    pub(super) mute_during_recording: bool,
    pub(super) ffmpeg_enabled: bool,
    pub(super) ffmpeg_path: String,
    // Model Settings tab
    pub(super) models: Vec<ModelSummary>,
    pub(super) model_scenario_live: bool,
    pub(super) selected_live_model: String,
    pub(super) selected_batch_model: String,
    pub(super) model_select_menu_open: bool,
    pub(super) enable_diarization: bool,
    pub(super) embedding_model: String,
    pub(super) embedding_menu_open: bool,
    pub(super) segmentation_model: String,
    pub(super) segmentation_menu_open: bool,
    pub(super) speaker_sensitivity: String,
    pub(super) alignment_model: String,
    pub(super) alignment_menu_open: bool,
    pub(super) models_advanced_open: bool,
    pub(super) punctuation_model: String,
    pub(super) punctuation_menu_open: bool,
    pub(super) vad_model: String,
    pub(super) vad_menu_open: bool,
    pub(super) vad_buffer_size: f32,
    pub(super) batch_vad_enabled: bool,
    pub(super) live_sentence_only: bool,
    pub(super) model_engine_filter: String,
    pub(super) model_engine_menu_open: bool,
    pub(super) model_status_filter: String,
    pub(super) model_status_menu_open: bool,
    pub(super) model_tag_filter: String,
    pub(super) model_tag_menu_open: bool,
    pub(super) model_search_input: Entity<InputState>,
    pub(super) model_search_query: String,
    pub(super) model_accordions_open: [bool; 6],
    pub(super) model_downloads: HashMap<String, ActiveModelDownload>,
    pub(super) model_download_error: Option<(String, String)>,
    pub(super) expanded_cloud_asr: Option<String>,
    pub(super) cloud_asr_api_keys: HashMap<String, String>,
    pub(super) cloud_asr_key_input: Entity<InputState>,
    pub(super) cloud_asr_added_models: HashSet<String>,
    pub(super) cloud_asr_test_msg: Option<(String, String)>,
    pub(super) enable_itn: bool,
    pub(super) max_concurrent: u32,
    pub(super) gpu_acceleration: String,
    pub(super) gpu_menu_open: bool,
    pub(super) local_model_release_mode: String,
    pub(super) keep_live_asr_resident: bool,
    pub(super) game_mode_enabled: bool,
    // Vocabulary tab
    pub(super) vocab_subtab: u8,
    pub(super) vocab_prompts_subtab: u8,
    pub(super) vocab_code_mode: bool,
    pub(super) vocab_scope: String,
    pub(super) vocab_terms: Vec<String>,
    pub(super) vocab_input: Entity<InputState>,
    pub(super) translation_target_lang: String,
    pub(super) translation_target_menu_open: bool,
    // LLM Service tab
    pub(super) llm_feature_tab: u8,
    pub(super) llm_feature_providers: [String; 3],
    pub(super) llm_feature_models: [String; 3],
    pub(super) llm_feature_temps: [f32; 3],
    pub(super) llm_feature_reasoning_on: [bool; 3],
    pub(super) llm_feature_reasoning_level: [String; 3],
    pub(super) llm_provider_menu_open: bool,
    pub(super) llm_model_menu_open: bool,
    pub(super) llm_model_input: Entity<InputState>,
    pub(super) llm_expanded_provider: Option<String>,
    pub(super) llm_local_subtab: u8,
    pub(super) llm_configured_providers: Vec<ConfiguredLlmProvider>,
    pub(super) llm_edit_host_input: Entity<InputState>,
    pub(super) llm_edit_key_input: Entity<InputState>,
    pub(super) llm_request_timeout_secs: u32,
    // Storage tab
    pub(super) storage_breakdown: StorageDiskBreakdown,
    pub(super) history_audio_retention: String,
    pub(super) retention_menu_open: bool,
    pub(super) storage_cleanup_result: Option<SharedString>,
    // Sync tab
    pub(super) sync_provider: String,
    pub(super) sync_enabled: bool,
    pub(super) sync_editing_storage: bool,
    pub(super) sync_preset: String,
    pub(super) sync_preset_menu_open: bool,
    pub(super) sync_show_header_pill: bool,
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
    pub(super) proxy_user_input: Entity<InputState>,
    pub(super) proxy_pass_input: Entity<InputState>,
    pub(super) proxy_test_status: Option<SharedString>,
    pub(super) proxy_test_ok: bool,
    pub(super) github_mirror: String,
    pub(super) github_mirror_menu_open: bool,
    pub(super) github_custom_mirror_input: Entity<InputState>,
    pub(super) hf_mirror: String,
    pub(super) hf_mirror_menu_open: bool,
    pub(super) hf_custom_mirror_input: Entity<InputState>,
    pub(super) metered_policy: String,
    pub(super) metered_policy_menu_open: bool,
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
        let model_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(
                "settings.model_filter_search_placeholder",
                "Search models…",
            ))
        });
        let model_search_sub =
            cx.subscribe_in(&model_search_input, window, |this, state, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.model_search_query = state.read(cx).value().to_string();
                    cx.notify();
                }
            });
        let app_sub = cx.observe(&app_state, |_this, _, cx| cx.notify());

        let (models, audio_devices, storage_breakdown, cfg) =
            if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
                let rt = &rt_global.runtime;
                (
                    rt.list_preset_models(),
                    rt.list_audio_devices(),
                    rt.collect_storage_breakdown(),
                    rt.load_app_config().ok().flatten(),
                )
            } else {
                (
                    Vec::new(),
                    AudioDevicesSnapshot::default(),
                    StorageDiskBreakdown::default(),
                    None,
                )
            };

        let get_bool = |key: &str, default: bool| -> bool {
            cfg.as_ref()
                .and_then(|v| v.get(key).and_then(|b| b.as_bool()))
                .unwrap_or(default)
        };
        let get_str = |key: &str, default: &str| -> String {
            cfg.as_ref()
                .and_then(|v| v.get(key).and_then(|s| s.as_str()))
                .unwrap_or(default)
                .to_string()
        };

        let auto_start = cfg
            .as_ref()
            .and_then(|v| {
                v.get("autoStart")
                    .or_else(|| v.get("auto_start"))
                    .and_then(|b| b.as_bool())
            })
            .unwrap_or_else(is_autostart_enabled);
        let silent_start = cfg
            .as_ref()
            .and_then(|v| {
                v.get("silentStart")
                    .or_else(|| v.get("silent_start"))
                    .and_then(|b| b.as_bool())
            })
            .unwrap_or(false);
        let minimize_to_tray = cfg
            .as_ref()
            .and_then(|v| {
                v.get("minimizeToTrayOnExit")
                    .or_else(|| v.get("minimize_to_tray_on_exit"))
                    .and_then(|b| b.as_bool())
            })
            .unwrap_or(true);
        let mic_boost = cfg
            .as_ref()
            .and_then(|v| v.get("microphoneBoost").and_then(|n| n.as_f64()))
            .unwrap_or(1.0) as f32;
        let vocab_terms: Vec<String> = cfg
            .as_ref()
            .and_then(|v| v.get("customVocabulary"))
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let (proxy_cfg, _, _) = extract_network_settings_from_config(cfg.as_ref());

        let sync_endpoint = get_str("syncEndpoint", "");
        let sync_user = get_str("syncUsername", "");

        let vocab_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Term (e.g. Sona) or From -> To")
        });
        let cloud_asr_key_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("API Key / X-Api-Key"));
        let llm_model_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Qwen/Qwen3.5-4B")
        });
        let llm_model_sub =
            cx.subscribe_in(&llm_model_input, window, |this, state, ev, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    let idx = this.llm_feature_tab as usize;
                    if idx < 3 {
                        this.llm_feature_models[idx] = state.read(cx).value().to_string();
                    }
                    cx.notify();
                }
            });
        let llm_edit_host_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://api.openai.com/v1"));
        let llm_edit_key_input = cx.new(|cx| InputState::new(window, cx).placeholder("sk-..."));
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
                InputState::new(window, cx).placeholder("http://127.0.0.1:7890");
            if !proxy_cfg.url.is_empty() {
                st.set_value(proxy_cfg.url.clone(), window, cx);
            }
            st
        });
        let proxy_user_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Optional");
            if let Some(u) = proxy_cfg.username.clone() {
                st.set_value(u, window, cx);
            }
            st
        });
        let proxy_pass_input = cx.new(|cx| InputState::new(window, cx).placeholder("Optional"));
        let github_custom_mirror_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://gh-proxy.org/"));
        let hf_custom_mirror_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://hf-mirror.com"));

        let llm_configured_providers = vec![
            ConfiguredLlmProvider {
                id: "ollama".to_string(),
                label: "Ollama".to_string(),
                api_host: "http://127.0.0.1:11434".to_string(),
                api_key: String::new(),
                requires_api_key: false,
                is_translation_only: false,
                is_custom: false,
            },
            ConfiguredLlmProvider {
                id: "open_ai".to_string(),
                label: "OpenAI".to_string(),
                api_host: "https://api.openai.com/v1".to_string(),
                api_key: String::new(),
                requires_api_key: true,
                is_translation_only: false,
                is_custom: false,
            },
        ];

        Self {
            app_state,
            active_tab: initial_tab,
            on_close: None,
            search_input,
            search_query: String::new(),
            locale_menu_open: false,
            font_menu_open: false,
            selected_font: get_str("font", "System Default"),
            log_level: get_str("logLevel", "info"),
            log_level_menu_open: false,
            auto_start,
            silent_start,
            minimize_to_tray,
            auto_check_updates: get_bool("autoCheckUpdates", true),
            auto_download_updates: get_bool("autoDownloadUpdates", true),
            live_record_shortcut: get_str("liveRecordShortcut", "Ctrl + Space"),
            capturing_shortcut: false,
            audio_devices,
            selected_mic_name: get_str("microphoneDevice", "Auto (Follow system)"),
            mic_menu_open: false,
            mic_boost,
            keep_mic_active: get_bool("keepMicrophoneActive", false),
            selected_system_audio: get_str("systemAudioDeviceId", "Auto (Follow system)"),
            system_audio_menu_open: false,
            mute_during_recording: get_bool("muteDuringRecording", false),
            ffmpeg_enabled: get_bool("ffmpegEnabled", false),
            ffmpeg_path: get_str("ffmpegPath", ""),
            models,
            model_scenario_live: true,
            selected_live_model: get_str("selectedModelId", "Select live model..."),
            selected_batch_model: get_str("selectedBatchModelId", "Select batch model..."),
            model_select_menu_open: false,
            enable_diarization: get_bool("enableSpeakerDiarization", true),
            embedding_model: get_str("speakerEmbeddingModel", "Off"),
            embedding_menu_open: false,
            segmentation_model: get_str("speakerSegmentationModel", "Off"),
            segmentation_menu_open: false,
            speaker_sensitivity: get_str("speakerDiarizationSensitivity", "balanced"),
            alignment_model: get_str("alignmentModel", "Off"),
            alignment_menu_open: false,
            models_advanced_open: false,
            punctuation_model: get_str("punctuationModel", "Select punctuation model"),
            punctuation_menu_open: false,
            vad_model: get_str("vadModel", "Select VAD model"),
            vad_menu_open: false,
            vad_buffer_size: cfg
                .as_ref()
                .and_then(|v| v.get("liveVadBufferSize").and_then(|n| n.as_f64()))
                .unwrap_or(5.0) as f32,
            batch_vad_enabled: get_bool("batchVadEnabled", true),
            live_sentence_only: get_bool("liveSentenceOnly", false),
            model_engine_filter: "all".to_string(),
            model_engine_menu_open: false,
            model_status_filter: "all".to_string(),
            model_status_menu_open: false,
            model_tag_filter: "all".to_string(),
            model_tag_menu_open: false,
            model_search_input,
            model_search_query: String::new(),
            model_accordions_open: [true, false, false, false, false, false],
            model_downloads: HashMap::new(),
            model_download_error: None,
            expanded_cloud_asr: None,
            cloud_asr_api_keys: HashMap::new(),
            cloud_asr_key_input,
            cloud_asr_added_models: HashSet::new(),
            cloud_asr_test_msg: None,
            enable_itn: get_bool("enableITN", true),
            max_concurrent: cfg
                .as_ref()
                .and_then(|v| v.get("maxConcurrent").and_then(|n| n.as_u64()))
                .unwrap_or(2) as u32,
            gpu_acceleration: get_str("gpuAcceleration", "auto"),
            gpu_menu_open: false,
            local_model_release_mode: get_str("localModelReleaseMode", "standard"),
            keep_live_asr_resident: get_bool("keepLiveAsrResident", true),
            game_mode_enabled: get_bool("gameModeEnabled", false),
            vocab_subtab: 0,
            vocab_prompts_subtab: 0,
            vocab_code_mode: false,
            vocab_scope: "all".to_string(),
            vocab_terms,
            vocab_input,
            translation_target_lang: get_str("defaultTranslationTargetLanguage", "English"),
            translation_target_menu_open: false,
            llm_feature_tab: 0,
            llm_feature_providers: ["local".into(), "local".into(), "local".into()],
            llm_feature_models: [
                String::new(),
                "本地 NMT 自动匹配 (Auto-Match NMT)".into(),
                String::new(),
            ],
            llm_feature_temps: [1.0, 0.3, 0.7],
            llm_feature_reasoning_on: [false, false, false],
            llm_feature_reasoning_level: ["medium".into(), "medium".into(), "medium".into()],
            llm_provider_menu_open: false,
            llm_model_menu_open: false,
            llm_model_input,
            llm_expanded_provider: None,
            llm_local_subtab: 0,
            llm_configured_providers,
            llm_edit_host_input,
            llm_edit_key_input,
            llm_request_timeout_secs: cfg
                .as_ref()
                .and_then(|v| v.get("llmRequestTimeoutSeconds").and_then(|n| n.as_u64()))
                .unwrap_or(180) as u32,
            storage_breakdown,
            history_audio_retention: get_str("historyAudioRetentionDays", "forever"),
            retention_menu_open: false,
            storage_cleanup_result: None,
            sync_provider: get_str("syncProvider", "webdav"),
            sync_enabled: get_bool("syncEnabled", false),
            sync_editing_storage: false,
            sync_preset: get_str("syncPreset", "standard"),
            sync_preset_menu_open: false,
            sync_show_header_pill: get_bool("syncShowHeaderIndicator", true),
            sync_scope_history: true,
            sync_scope_projects: true,
            sync_scope_settings: true,
            sync_endpoint_input,
            sync_user_input,
            sync_status: None,
            proxy_mode: proxy_cfg.mode,
            proxy_mode_menu_open: false,
            proxy_url_input,
            proxy_user_input,
            proxy_pass_input,
            proxy_test_status: None,
            proxy_test_ok: false,
            github_mirror: get_str("githubMirror", "auto"),
            github_mirror_menu_open: false,
            github_custom_mirror_input,
            hf_mirror: get_str("huggingfaceMirror", "auto"),
            hf_mirror_menu_open: false,
            hf_custom_mirror_input,
            metered_policy: get_str("meteredDownloadPolicy", "ask"),
            metered_policy_menu_open: false,
            _subscriptions: vec![search_sub, model_search_sub, llm_model_sub, app_sub],
        }
    }

    pub fn active_tab(&self) -> SettingsTab {
        self.active_tab
    }

    pub fn close_all_dropdowns(&mut self) {
        self.locale_menu_open = false;
        self.font_menu_open = false;
        self.log_level_menu_open = false;
        self.mic_menu_open = false;
        self.system_audio_menu_open = false;
        self.model_select_menu_open = false;
        self.embedding_menu_open = false;
        self.segmentation_menu_open = false;
        self.alignment_menu_open = false;
        self.punctuation_menu_open = false;
        self.vad_menu_open = false;
        self.model_engine_menu_open = false;
        self.model_status_menu_open = false;
        self.model_tag_menu_open = false;
        self.gpu_menu_open = false;
        self.translation_target_menu_open = false;
        self.llm_provider_menu_open = false;
        self.llm_model_menu_open = false;
        self.retention_menu_open = false;
        self.sync_preset_menu_open = false;
        self.proxy_mode_menu_open = false;
        self.github_mirror_menu_open = false;
        self.hf_mirror_menu_open = false;
        self.metered_policy_menu_open = false;
    }

    pub fn has_open_dropdown(&self) -> bool {
        self.locale_menu_open
            || self.font_menu_open
            || self.log_level_menu_open
            || self.mic_menu_open
            || self.system_audio_menu_open
            || self.model_select_menu_open
            || self.embedding_menu_open
            || self.segmentation_menu_open
            || self.alignment_menu_open
            || self.punctuation_menu_open
            || self.vad_menu_open
            || self.model_engine_menu_open
            || self.model_status_menu_open
            || self.model_tag_menu_open
            || self.gpu_menu_open
            || self.translation_target_menu_open
            || self.llm_provider_menu_open
            || self.llm_model_menu_open
            || self.retention_menu_open
            || self.sync_preset_menu_open
            || self.proxy_mode_menu_open
            || self.github_mirror_menu_open
            || self.hf_mirror_menu_open
            || self.metered_policy_menu_open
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

    pub(super) fn start_model_download(&mut self, model_id: String, cx: &mut Context<Self>) {
        if self.model_downloads.contains_key(&model_id) {
            return;
        }
        let Some(rt_global) = cx.try_global::<RuntimeGlobal>().cloned() else {
            self.model_download_error = Some((model_id, "Runtime unavailable".to_string()));
            cx.notify();
            return;
        };
        let Some(tokio_global) = cx.try_global::<TokioRuntimeGlobal>().cloned() else {
            self.model_download_error =
                Some((model_id, "Background runtime unavailable".to_string()));
            cx.notify();
            return;
        };
        let models_dir = rt_global.runtime.paths().active_models_dir();
        let resolved =
            match sona_core::models::downloads::resolve_model_download(&model_id, &models_dir) {
                Ok(r) => r,
                Err(err) => {
                    self.model_download_error = Some((model_id, err.to_string()));
                    cx.notify();
                    return;
                }
            };
        let mirror_prefs = sona_model_downloads::parse_download_mirror(&self.github_mirror)
            .to_preferences();
        let proxy = sona_core::network::global_network_proxy_config();
        let cancel = Arc::new(tokio::sync::Notify::new());
        let cancel_worker = cancel.clone();

        self.model_download_error = None;
        self.model_downloads.insert(
            model_id.clone(),
            ActiveModelDownload {
                progress: 0.0,
                status: tr("settings.downloading_queued", "Queued").to_string(),
                cancel,
            },
        );
        cx.notify();

        enum DlMsg {
            Progress(f32, String),
            Done(Result<(), String>),
        }
        let (tx, rx) = async_channel::unbounded::<DlMsg>();
        let tx_prog = tx.clone();

        tokio_global.spawn(async move {
            let result = sona_model_downloads::download_model_with_options(
                &resolved,
                cancel_worker,
                &mirror_prefs,
                &proxy,
                move |p| {
                    let pct = if p.total_bytes > 0 {
                        (p.downloaded_bytes as f32 / p.total_bytes as f32 * 100.0).clamp(0.0, 100.0)
                    } else {
                        0.0
                    };
                    let label = match p.stage {
                        sona_model_downloads::ModelDownloadStage::Downloading => "Downloading",
                        sona_model_downloads::ModelDownloadStage::Verifying => "Verifying",
                        sona_model_downloads::ModelDownloadStage::Installing => "Installing",
                    };
                    let _ = tx_prog.try_send(DlMsg::Progress(pct, label.to_string()));
                },
            )
            .await;
            let mapped = result.map(|_| ()).map_err(|err| err.to_string());
            let _ = tx.try_send(DlMsg::Done(mapped));
        });

        let mid = model_id;
        cx.spawn(async move |this, cx| {
            while let Ok(msg) = rx.recv().await {
                match msg {
                    DlMsg::Progress(pct, status) => {
                        let _ = this.update(cx, |this, cx| {
                            if let Some(entry) = this.model_downloads.get_mut(&mid) {
                                entry.progress = pct;
                                entry.status = status;
                                cx.notify();
                            }
                        });
                    }
                    DlMsg::Done(res) => {
                        let _ = this.update(cx, |this, cx| {
                            this.model_downloads.remove(&mid);
                            match res {
                                Ok(()) => {
                                    this.model_download_error = None;
                                    this.refresh_hardware_and_storage(cx);
                                }
                                Err(err) => {
                                    if !err.to_lowercase().contains("cancel") {
                                        this.model_download_error = Some((mid.clone(), err));
                                    }
                                    cx.notify();
                                }
                            }
                        });
                        break;
                    }
                }
            }
        })
        .detach();
    }

    pub(super) fn cancel_model_download(&mut self, model_id: &str, cx: &mut Context<Self>) {
        if let Some(entry) = self.model_downloads.remove(model_id) {
            entry.cancel.notify_waiters();
            cx.notify();
        }
    }

    pub(super) fn confirm_delete_model(
        &mut self,
        model_id: String,
        model_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(rt_global) = cx.try_global::<RuntimeGlobal>().cloned() else {
            return;
        };
        let Some(tokio_global) = cx.try_global::<TokioRuntimeGlobal>().cloned() else {
            return;
        };
        let models_dir = rt_global.runtime.paths().active_models_dir();
        let ent = cx.entity().clone();
        let title = tr("common.delete", "Delete");
        let message = format!("{model_name}?");

        open_sona_confirm(
            title,
            SharedString::from(message),
            None,
            tr("common.delete", "Delete"),
            SonaDialogVariant::Error,
            move |_window, cx| {
                let dir = models_dir.clone();
                let mid = model_id.clone();
                let ent_done = ent.clone();
                let (tx, rx) = async_channel::bounded::<Result<(), String>>(1);
                tokio_global.spawn(async move {
                    let res = tokio::task::spawn_blocking(move || {
                        sona_llama_cpp::prune_idle_llm_models();
                        sona_llama_cpp::prune_idle_llama_models();
                        sona_model_downloads::delete_installed_model(&dir, &mid)
                            .map(|_| ())
                            .map_err(|err| err.to_string())
                    })
                    .await
                    .map_err(|err| err.to_string())
                    .and_then(|r| r);
                    let _ = tx.try_send(res);
                });
                cx.spawn(async move |cx| {
                    if let Ok(res) = rx.recv().await {
                        ent_done.update(cx, |this, cx| match res {
                            Ok(()) => this.refresh_hardware_and_storage(cx),
                            Err(err) => {
                                log::warn!("[Models] Failed to delete model: {err}");
                                this.model_download_error = Some(("delete".to_string(), err));
                                cx.notify();
                            }
                        });
                    }
                })
                .detach();
            },
            window,
            cx,
        );
    }

    pub(super) fn refresh_local_memory_policy_from_config(&mut self, cx: &mut Context<Self>) {
        if let Some(rt) = cx.try_global::<RuntimeGlobal>()
            && let Ok(Some(cfg)) = rt.runtime.load_app_config()
        {
            if let Some(m) = cfg.get("localModelReleaseMode").and_then(|v| v.as_str()) {
                self.local_model_release_mode = m.to_string();
            }
            if let Some(b) = cfg.get("keepLiveAsrResident").and_then(|v| v.as_bool()) {
                self.keep_live_asr_resident = b;
            }
            if let Some(b) = cfg.get("gameModeEnabled").and_then(|v| v.as_bool()) {
                self.game_mode_enabled = b;
            }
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

    /// Reusable Tauri `.settings-section-header` (`17.6px` semibold title + optional hint).
    pub(super) fn section_header(
        icon: IconName,
        title: impl Into<SharedString>,
        description: Option<SharedString>,
        tokens: SonaThemeTokens,
    ) -> gpui_kit::Div {
        v_flex()
            .gap(px(4.0))
            .mb(px(4.0))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(Icon::new(icon).size(px(18.0)).text_color(tokens.text_muted))
                    .child(
                        div()
                            .text_size(px(16.5))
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
            .gap(px(28.0))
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

    /// Indented nested settings row matching `.settings-item-container.indented`.
    pub(super) fn setting_row_indented(
        title: impl Into<SharedString>,
        hint: Option<SharedString>,
        control: AnyElement,
        border_bottom: bool,
        tokens: SonaThemeTokens,
    ) -> gpui_kit::Div {
        h_flex()
            .w_full()
            .px(px(24.0))
            .py(px(16.0))
            .gap(px(24.0))
            .justify_between()
            .items_center()
            .bg(tokens.bg_secondary_soft)
            .border_l_2()
            .border_color(tokens.border)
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
                            .text_size(px(14.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(tokens.text_primary)
                            .child(title.into()),
                    )
                    .children(hint.map(|h| {
                        div()
                            .text_size(px(12.5))
                            .text_color(tokens.text_muted)
                            .child(h)
                    })),
            )
            .child(div().flex_shrink_0().child(control))
    }

    /// Reusable Tauri `.settings-scenario-card` button (`min_h 80px`, `px 16`,
    /// `py 12`, `rounded 12px`, `focus_visible` Apple ring) used in Model Settings,
    /// Vocabulary, and LLM Service.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn scenario_tab_card(
        id: &'static str,
        icon: IconName,
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        selected: bool,
        tokens: SonaThemeTokens,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let focus_handle = window
            .use_keyed_state(
                SharedString::from(format!("settings-scenario-focus-{id}")),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let ring = tokens.control_focus_ring();
        let on_click = Rc::new(on_click);
        let key_click = on_click.clone();

        h_flex()
            .id(id)
            .flex_1()
            .min_w_0()
            .min_h(px(79.5))
            .px(px(16.0))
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
                tokens.border
            } else {
                transparent_black()
            })
            .when(selected, |this| {
                this.shadow(tokens.apple_control_shadow_rest())
            })
            .when(!selected, |this| {
                this.hover(move |s| s.bg(tokens.bg_hover))
            })
            .cursor_pointer()
            .track_focus(&focus_handle)
            .tab_stop(true)
            .focus_visible(move |s| s.shadow(ring.clone()))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(move |ev, window, cx| on_click(ev, window, cx))
            .on_key_down(move |ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "enter" || ev.keystroke.key == "space" {
                    key_click(&ClickEvent::default(), window, cx);
                    cx.stop_propagation();
                }
            })
            .child(
                div()
                    .size(px(34.0))
                    .rounded(px(RADIUS_SM))
                    .bg(if selected {
                        tokens.bg_active
                    } else {
                        tokens.bg_secondary
                    })
                    .border_1()
                    .border_color(if selected {
                        tokens.border_hover
                    } else {
                        transparent_black()
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(Icon::new(icon).size(px(17.0)).text_color(if selected {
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
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if selected {
                                tokens.text_primary
                            } else {
                                tokens.text_secondary
                            })
                            .child(title.into()),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(tokens.text_muted)
                            .child(subtitle.into()),
                    ),
            )
            .into_any_element()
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
                    .flex_1()
                    .min_h_0()
                    .sona_overflow_y_scroll("settings-search-results")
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
                    .flex_1()
                    .min_h_0()
                    .sona_overflow_y_scroll("settings-tabs-scroll")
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
                                        SharedString::from(format!(
                                            "settings-tab-focus-{}",
                                            tab.id()
                                        )),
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

    fn render_active_pane(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let header_title = self.active_tab.label();
        let header_icon = Self::tab_icon(self.active_tab);
        let subtitle = match self.active_tab {
            SettingsTab::General => tr(
                "settings.general_description",
                "Manage basic application behaviors and appearance.",
            ),
            SettingsTab::Shortcuts => {
                tr("settings.shortcuts_description", "View application hotkeys.")
            }
            SettingsTab::About => SharedString::from(""),
            SettingsTab::Microphone => tr(
                "settings.microphone_description",
                "Configure input devices for voice recording.",
            ),
            SettingsTab::Models => tr(
                "settings.model_settings_description",
                "Manage local transcription models and processing behavior.",
            ),
            SettingsTab::Vocabulary => tr(
                "settings.vocabulary_description",
                "Manage custom vocabulary, hotwords, polish keyword sets, text polish context presets, and summary templates.",
            ),
            SettingsTab::LlmService => tr(
                "settings.llm.description",
                "Configure LLM providers and models used for polishing, translating, and summarizing transcripts.",
            ),
            SettingsTab::Storage => tr(
                "settings.storage.description",
                "Review local data usage and clean managed storage without deleting transcript text.",
            ),
            SettingsTab::Sync => tr(
                "settings.sync.page_description",
                "End-to-end encrypted synchronization across devices with WebDAV.",
            ),
            SettingsTab::Network => tr(
                "settings.network.description",
                "Configure client-wide network proxy, separate GitHub & Hugging Face download mirrors, and metered-network download rules.",
            ),
        };
        let on_close = self.on_close.clone();
        let show_page_header = self.active_tab != SettingsTab::About;

        let body = match self.active_tab {
            SettingsTab::General => self.render_general_tab(window, cx).into_any_element(),
            SettingsTab::Shortcuts => self.render_shortcuts_tab(cx).into_any_element(),
            SettingsTab::About => self.render_about_tab(cx).into_any_element(),
            SettingsTab::Microphone => self.render_microphone_tab(cx).into_any_element(),
            SettingsTab::Models => self.render_models_tab(window, cx).into_any_element(),
            SettingsTab::Vocabulary => self.render_vocabulary_tab(window, cx).into_any_element(),
            SettingsTab::LlmService => self.render_llm_tab(window, cx).into_any_element(),
            SettingsTab::Storage => self.render_storage_tab(cx).into_any_element(),
            SettingsTab::Sync => self.render_sync_tab(cx).into_any_element(),
            SettingsTab::Network => self.render_network_tab(window, cx).into_any_element(),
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
                    .pb(px(16.0))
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
            // Scrollable tab host matching `.settings-content-scroll` + `.settings-tab-container`
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .sona_overflow_y_scroll("settings-detail-scroll")
                    .px(px(32.0))
                    .pb(px(32.0))
                    .child(
                        v_flex()
                            .w_full()
                            .max_w(px(776.0))
                            .gap(px(32.0))
                            .children(show_page_header.then(|| {
                                v_flex()
                                    .w_full()
                                    .pb(px(24.0))
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .mb(px(4.0))
                                            .child(
                                                Icon::new(header_icon)
                                                    .size(px(26.0))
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
                                            .mb(px(24.0))
                                            .text_size(px(14.5))
                                            .text_color(tokens.text_muted)
                                            .child(subtitle),
                                    )
                                    .child(div().w_full().h(px(1.0)).bg(tokens.border))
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
            .child(self.render_active_pane(window, cx))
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
