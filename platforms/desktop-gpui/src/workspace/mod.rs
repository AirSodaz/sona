pub mod languages;
pub mod url_stream_modal;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Bounds, Context, Entity, ExternalPaths, FontWeight, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, PathPromptOptions, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, Window, canvas, deferred, div, fill, point,
    px, size, white,
};
use serde_json::{Value, json};
use sona_core::history::{
    HistoryImportedAudio, HistorySaveImportedFileRequest, HistorySaveRecordingRequest,
};
use sona_core::models::preset_models::{LanguageMode, preset_models};
use sona_core::transcription::transcript::TranscriptSegment;
use sona_desktop_runtime::{
    BatchQueueItem, BatchQueueStatus, BatchSourceKind, CaptureSourceKind, LiveCaptureSnapshot,
    TranscriptionOptionsSnapshot, UiSoundCue,
};

use crate::components::sona::{
    SonaButton, SonaDropdownMenu, SonaDropdownOption, SonaScrollableElement as _,
    SonaSelectTrigger, SonaSwitch,
};
use crate::components::{LEFT_PANEL_WIDTH, MainWorkspaceStage};
use crate::i18n::{current_locale, tr};
use crate::runtime::{AppState, RuntimeGlobal};
use crate::settings::{
    CLOUD_ASR_PROVIDERS, preset_model_brand_logo, preset_selection_label, preset_supports_scenario,
};
use crate::theme::{FONT_SIZE_SM, FONT_SIZE_XS, RADIUS_LG, SHADOW_LG, SonaTheme, box_shadows};
use crate::transcript::TranscriptWorkbench;
use languages::{
    auto_capsule_label, build_language_picker_options, coerce_language, language_display_name,
};
use url_stream_modal::open_url_stream_dialog;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CreateSection {
    #[default]
    LiveRecord,
    BatchImport,
}

#[derive(Debug, Clone)]
struct ActiveModelInfo {
    value: String,
    display_label: String,
    logo: Option<&'static str>,
    is_online: bool,
    online_provider_id: Option<&'static str>,
    cloud_speaker_supported: bool,
    language_mode: Option<LanguageMode>,
    languages: Vec<String>,
}

#[derive(Debug, Clone, Default)]
struct CreateParamState {
    installed_model_ids: HashSet<String>,
    cloud_api_keys: HashMap<String, String>,
    cloud_speaker_flags: HashMap<String, bool>,
    live_model_id: String,
    batch_model_id: String,
    live_language: String,
    batch_language: String,
    live_speaker_diarization: bool,
    batch_speaker_diarization: bool,
    live_speaker_configured: bool,
    batch_speaker_configured: bool,
    enable_timeline: bool,
}

impl CreateParamState {
    fn from_config_and_models(cfg: Option<&Value>, installed_model_ids: HashSet<String>) -> Self {
        let mut state = Self {
            installed_model_ids,
            live_language: "auto".to_string(),
            batch_language: "auto".to_string(),
            ..Default::default()
        };
        let Some(cfg) = cfg else {
            return state;
        };

        let get_trimmed = |key: &str| -> Option<String> {
            cfg.get(key)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        };
        let is_configured_model = |val: &Option<String>| {
            val.as_deref()
                .is_some_and(|s| !s.is_empty() && !s.eq_ignore_ascii_case("off"))
        };

        if let Some(m) = get_trimmed("selectedModelId") {
            state.live_model_id = m;
        }
        if let Some(m) = get_trimmed("selectedBatchModelId") {
            state.batch_model_id = m;
        }
        if let Some(base_lang) = get_trimmed("language") {
            state.live_language = base_lang.clone();
            state.batch_language = base_lang;
        }
        if let Some(l) = get_trimmed("liveLanguage") {
            state.live_language = l;
        }
        if let Some(l) = get_trimmed("batchLanguage") {
            state.batch_language = l;
        }
        state.enable_timeline = cfg
            .get("enableTimeline")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let legacy_diar = cfg
            .get("enableSpeakerDiarization")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        state.live_speaker_diarization = cfg
            .get("liveSpeakerDiarizationEnabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(legacy_diar);
        state.batch_speaker_diarization = cfg
            .get("batchSpeakerDiarizationEnabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(legacy_diar);

        let global_seg = is_configured_model(&get_trimmed("speakerSegmentationModel"));
        let global_emb = is_configured_model(&get_trimmed("speakerEmbeddingModel"));
        let live_seg =
            is_configured_model(&get_trimmed("liveSpeakerSegmentationModelPath")) || global_seg;
        let live_emb =
            is_configured_model(&get_trimmed("liveSpeakerEmbeddingModelPath")) || global_emb;
        let batch_seg =
            is_configured_model(&get_trimmed("batchSpeakerSegmentationModelPath")) || global_seg;
        let batch_emb =
            is_configured_model(&get_trimmed("batchSpeakerEmbeddingModelPath")) || global_emb;
        state.live_speaker_configured = live_seg && live_emb;
        state.batch_speaker_configured = batch_seg && batch_emb;

        // Read online ASR provider config matching Tauri's `config.asr.providers.online.<id>`
        // (and legacy `config.asr.providers.volcengineDoubao`).
        if let Some(providers) = cfg.get("asr").and_then(|a| a.get("providers")) {
            let online = providers.get("online");
            for prov in CLOUD_ASR_PROVIDERS {
                let p_cfg = online.and_then(|o| o.get(prov.id)).or_else(|| {
                    if prov.id == "volcengine-doubao" {
                        providers.get("volcengineDoubao")
                    } else {
                        None
                    }
                });
                if let Some(p_cfg) = p_cfg {
                    if let Some(key) = p_cfg
                        .get("apiKey")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        state
                            .cloud_api_keys
                            .insert(prov.id.to_string(), key.to_string());
                    }
                    if let Some(diar) = p_cfg.get("speakerDiarization").and_then(|v| v.as_bool()) {
                        state.cloud_speaker_flags.insert(prov.id.to_string(), diar);
                    }
                }
            }
        }

        // Also respect `config.asr.selections.<slot>` when present (Tauri schema).
        if let Some(selections) = cfg.get("asr").and_then(|a| a.get("selections")) {
            for (slot, is_live) in [("streaming", true), ("live", true), ("batch", false)] {
                let Some(sel) = selections.get(slot) else {
                    continue;
                };
                let engine = sel.get("engine").and_then(|v| v.as_str()).unwrap_or("");
                let resolved = if engine == "online" {
                    let pid = sel
                        .get("providerId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("volcengine-doubao");
                    match sel
                        .get("modelId")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                    {
                        Some(mid) => format!("{pid}::{mid}"),
                        None => pid.to_string(),
                    }
                } else {
                    sel.get("modelId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string()
                };
                if !resolved.is_empty() {
                    if is_live {
                        state.live_model_id = resolved;
                    } else {
                        state.batch_model_id = resolved;
                    }
                }
            }
        }

        state
    }
}

/// Interactive `Create` workspace aligned 1:1 with Tauri's `CreateWorkspacePanel`:
/// 350px seamless left panel (`Live Record` / `Batch Import` segmented tabs,
/// 160px waveform + circular 64px record controls, dashed dropzone / grouped
/// queue cards, and bottom Parameter Settings capsule + dropup popover) paired
/// with the rounded-top-left `TranscriptWorkbench` main island.
pub struct CreateWorkspaceView {
    app_state: Entity<AppState>,
    workbench: Entity<TranscriptWorkbench>,
    active_section: CreateSection,
    source_kind: CaptureSourceKind,
    source_menu_open: bool,
    capture_snapshot: LiveCaptureSnapshot,
    capture_error: Option<SharedString>,
    options: TranscriptionOptionsSnapshot,
    params: CreateParamState,
    options_popover_open: bool,
    param_model_menu_open: bool,
    param_lang_menu_open: bool,
    queue_items: Vec<BatchQueueItem>,
    _meter_task: Option<Task<()>>,
}

impl CreateWorkspaceView {
    pub fn new(
        app_state: Entity<AppState>,
        workbench: Entity<TranscriptWorkbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (params, options, queue_items, capture_snapshot) =
            if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
                let cfg = rt_global.runtime.load_app_config().ok().flatten();
                let installed_ids: HashSet<String> = rt_global
                    .runtime
                    .list_preset_models()
                    .into_iter()
                    .filter(|m| m.installed)
                    .map(|m| m.id)
                    .collect();
                let params = CreateParamState::from_config_and_models(cfg.as_ref(), installed_ids);
                let mut opts = TranscriptionOptionsSnapshot {
                    source_language: params.live_language.clone(),
                    model_id: params.live_model_id.clone(),
                    enable_diarization: params.live_speaker_diarization,
                    project_id: app_state.read(cx).active_project_id.clone(),
                    ..Default::default()
                };
                if let Some(polish) = cfg
                    .as_ref()
                    .and_then(|c| c.get("autoPolish").and_then(|v| v.as_bool()))
                {
                    opts.auto_polish = polish;
                }
                (
                    params,
                    opts,
                    rt_global.runtime.batch().list(),
                    rt_global.runtime.capture().snapshot(),
                )
            } else {
                (
                    CreateParamState::default(),
                    TranscriptionOptionsSnapshot::default(),
                    Vec::new(),
                    LiveCaptureSnapshot::default(),
                )
            };

        Self {
            app_state,
            workbench,
            active_section: CreateSection::LiveRecord,
            source_kind: CaptureSourceKind::Microphone,
            source_menu_open: false,
            capture_snapshot,
            capture_error: None,
            options,
            params,
            options_popover_open: false,
            param_model_menu_open: false,
            param_lang_menu_open: false,
            queue_items,
            _meter_task: None,
        }
    }

    pub fn refresh_from_runtime(&mut self, cx: &mut Context<Self>) {
        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
            return;
        };
        let cfg = rt_global.runtime.load_app_config().ok().flatten();
        let installed_ids: HashSet<String> = rt_global
            .runtime
            .list_preset_models()
            .into_iter()
            .filter(|m| m.installed)
            .map(|m| m.id)
            .collect();
        self.params = CreateParamState::from_config_and_models(cfg.as_ref(), installed_ids);
        self.sync_options_snapshot();
        if let Some(polish) = cfg
            .as_ref()
            .and_then(|c| c.get("autoPolish").and_then(|v| v.as_bool()))
        {
            self.options.auto_polish = polish;
        }
        cx.notify();
    }

    fn is_live(&self) -> bool {
        self.active_section == CreateSection::LiveRecord
    }

    fn active_model_id(&self) -> &str {
        if self.is_live() {
            &self.params.live_model_id
        } else {
            &self.params.batch_model_id
        }
    }

    fn active_language(&self) -> &str {
        if self.is_live() {
            &self.params.live_language
        } else {
            &self.params.batch_language
        }
    }

    fn sync_options_snapshot(&mut self) {
        let is_live = self.is_live();
        self.options.model_id = if is_live {
            self.params.live_model_id.clone()
        } else {
            self.params.batch_model_id.clone()
        };
        self.options.source_language = if is_live {
            self.params.live_language.clone()
        } else {
            self.params.batch_language.clone()
        };
        self.options.enable_diarization = if is_live {
            self.params.live_speaker_diarization
        } else {
            self.params.batch_speaker_diarization
        };
    }

    fn resolve_active_model_info(&self, is_live: bool) -> ActiveModelInfo {
        let raw_id = if is_live {
            self.params.live_model_id.trim()
        } else {
            self.params.batch_model_id.trim()
        };

        if !raw_id.is_empty() {
            // 1. Local preset match (by id, selection label, or name)
            if let Some(model) = preset_models().iter().find(|p| {
                preset_supports_scenario(p, is_live)
                    && (raw_id == p.id || raw_id == preset_selection_label(p) || raw_id == p.name)
            }) {
                return ActiveModelInfo {
                    value: model.id.clone(),
                    display_label: preset_selection_label(model),
                    logo: preset_model_brand_logo(model),
                    is_online: false,
                    online_provider_id: None,
                    cloud_speaker_supported: false,
                    language_mode: Some(model.language_mode),
                    languages: model.languages.clone(),
                };
            }

            // 2. Cloud ASR match (`provider::model`, `provider`, or Settings' `"{mlabel} · {prov.name}"`)
            for prov in CLOUD_ASR_PROVIDERS {
                let supports_slot = if is_live {
                    prov.supports_live
                } else {
                    prov.supports_batch
                };
                if !supports_slot {
                    continue;
                }
                if raw_id == prov.id {
                    let default_model = prov.models.first();
                    let label = match default_model {
                        Some((_, mlabel, _)) => format!("{mlabel} · {}", prov.name),
                        None => prov.name.to_string(),
                    };
                    return ActiveModelInfo {
                        value: raw_id.to_string(),
                        display_label: label,
                        logo: Some(prov.logo),
                        is_online: true,
                        online_provider_id: Some(prov.id),
                        cloud_speaker_supported: !is_live && prov.supports_diarization,
                        language_mode: Some(LanguageMode::Selectable),
                        languages: prov.languages.iter().map(|s| (*s).to_string()).collect(),
                    };
                }
                for (mid, mlabel, _) in prov.models {
                    let qualified = format!("{}::{mid}", prov.id);
                    let display = format!("{mlabel} · {}", prov.name);
                    if raw_id == qualified || raw_id == display {
                        return ActiveModelInfo {
                            value: qualified,
                            display_label: display,
                            logo: Some(prov.logo),
                            is_online: true,
                            online_provider_id: Some(prov.id),
                            cloud_speaker_supported: !is_live && prov.supports_diarization,
                            language_mode: Some(LanguageMode::Selectable),
                            languages: prov.languages.iter().map(|s| (*s).to_string()).collect(),
                        };
                    }
                }
            }

            // Fallback matching `TranscriptionOptions.tsx`: strip `provider::` prefix if present.
            let fallback_label = raw_id
                .split_once("::")
                .map(|(_, sub)| if sub.is_empty() { raw_id } else { sub })
                .unwrap_or(raw_id)
                .to_string();
            return ActiveModelInfo {
                value: raw_id.to_string(),
                display_label: fallback_label,
                logo: None,
                is_online: false,
                online_provider_id: None,
                cloud_speaker_supported: false,
                language_mode: None,
                languages: Vec::new(),
            };
        }

        ActiveModelInfo {
            value: String::new(),
            display_label: String::new(),
            logo: None,
            is_online: false,
            online_provider_id: None,
            cloud_speaker_supported: false,
            language_mode: None,
            languages: Vec::new(),
        }
    }

    fn persist_scenario_language(&mut self, is_live: bool, lang: &str, cx: &App) {
        if is_live {
            self.params.live_language = lang.to_string();
        } else {
            self.params.batch_language = lang.to_string();
        }
        self.sync_options_snapshot();
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
            if is_live {
                let _ = rt_global
                    .runtime
                    .set_app_setting("liveLanguage", &json!(lang));
                let _ = rt_global.runtime.set_app_setting("language", &json!(lang));
            } else {
                let _ = rt_global
                    .runtime
                    .set_app_setting("batchLanguage", &json!(lang));
            }
        }
    }

    fn set_speaker_diarization(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let is_live = self.is_live();
        let active_info = self.resolve_active_model_info(is_live);
        if active_info.is_online {
            let Some(pid) = active_info.online_provider_id else {
                return;
            };
            if !active_info.cloud_speaker_supported {
                return;
            }
            self.params
                .cloud_speaker_flags
                .insert(pid.to_string(), enabled);
            if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
                let mut asr = rt_global
                    .runtime
                    .load_app_config()
                    .ok()
                    .flatten()
                    .and_then(|c| c.get("asr").cloned())
                    .unwrap_or_else(|| json!({}));
                if !asr.is_object() {
                    asr = json!({});
                }
                let providers = asr
                    .as_object_mut()
                    .unwrap()
                    .entry("providers")
                    .or_insert_with(|| json!({}));
                if !providers.is_object() {
                    *providers = json!({});
                }
                let online = providers
                    .as_object_mut()
                    .unwrap()
                    .entry("online")
                    .or_insert_with(|| json!({}));
                if !online.is_object() {
                    *online = json!({});
                }
                let entry = online
                    .as_object_mut()
                    .unwrap()
                    .entry(pid)
                    .or_insert_with(|| json!({}));
                if !entry.is_object() {
                    *entry = json!({});
                }
                entry
                    .as_object_mut()
                    .unwrap()
                    .insert("speakerDiarization".to_string(), json!(enabled));
                if pid == "volcengine-doubao" {
                    let legacy = providers
                        .as_object_mut()
                        .unwrap()
                        .entry("volcengineDoubao")
                        .or_insert_with(|| json!({}));
                    if let Some(obj) = legacy.as_object_mut() {
                        obj.insert("speakerDiarization".to_string(), json!(enabled));
                    }
                }
                let _ = rt_global.runtime.set_app_setting("asr", &asr);
            }
        } else {
            if is_live {
                self.params.live_speaker_diarization = enabled;
            } else {
                self.params.batch_speaker_diarization = enabled;
            }
            self.sync_options_snapshot();
            if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
                let key = if is_live {
                    "liveSpeakerDiarizationEnabled"
                } else {
                    "batchSpeakerDiarizationEnabled"
                };
                let _ = rt_global.runtime.set_app_setting(key, &json!(enabled));
            }
        }
        cx.notify();
    }

    pub fn active_section(&self) -> CreateSection {
        self.active_section
    }

    pub fn set_active_section(&mut self, section: CreateSection, cx: &mut Context<Self>) {
        self.active_section = section;
        self.options_popover_open = false;
        self.source_menu_open = false;
        self.param_model_menu_open = false;
        self.param_lang_menu_open = false;
        self.sync_options_snapshot();
        cx.notify();
    }

    pub fn source_kind(&self) -> CaptureSourceKind {
        self.source_kind
    }

    pub fn is_source_menu_open(&self) -> bool {
        self.source_menu_open
    }

    pub fn options(&self) -> &TranscriptionOptionsSnapshot {
        &self.options
    }

    pub fn is_options_popover_open(&self) -> bool {
        self.options_popover_open
    }

    #[cfg(feature = "driver")]
    pub fn apply_driver_state(
        &mut self,
        section: CreateSection,
        capture_snapshot: LiveCaptureSnapshot,
        queue_items: Vec<BatchQueueItem>,
        options_popover_open: bool,
        cx: &mut Context<Self>,
    ) {
        self.refresh_from_runtime(cx);
        self.active_section = section;
        self.capture_snapshot = capture_snapshot;
        self.queue_items = queue_items;
        self.options_popover_open = options_popover_open;
        self.capture_error = None;
        cx.notify();
    }

    pub fn toggle_options_popover(&mut self, cx: &mut Context<Self>) {
        if self.is_live() && self.capture_snapshot.is_recording {
            self.options_popover_open = false;
            cx.notify();
            return;
        }
        let opening = !self.options_popover_open;
        if opening {
            self.refresh_from_runtime(cx);
        }
        self.options_popover_open = opening;
        self.source_menu_open = false;
        self.param_model_menu_open = false;
        self.param_lang_menu_open = false;
        cx.notify();
    }

    pub fn queue_items(&self) -> &[BatchQueueItem] {
        &self.queue_items
    }

    pub fn sync_queue(&mut self, cx: &mut Context<Self>) {
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
            self.queue_items = rt_global.runtime.batch().list();
            cx.notify();
        }
    }

    pub fn enqueue_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
            self.options.project_id = self.app_state.read(cx).active_project_id.clone();
            match rt_global
                .runtime
                .batch()
                .enqueue_local_files(paths, self.options.clone())
            {
                Ok(_) => {
                    self.active_section = CreateSection::BatchImport;
                    self.queue_items = rt_global.runtime.batch().list();
                    cx.notify();
                }
                Err(err) => {
                    log::warn!("[CreateWorkspace] Failed to enqueue files: {err}");
                }
            }
        }
    }

    fn pick_media_files(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(tr("batch.select_files", "Import Media Files")),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                view.enqueue_paths(paths, cx);
            });
        })
        .detach();
    }

    fn open_url_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity().downgrade();
        self.options.project_id = self.app_state.read(cx).active_project_id.clone();
        open_url_stream_dialog(
            self.options.clone(),
            move |_window, cx| {
                let _ = entity.update(cx, |view, cx| {
                    view.active_section = CreateSection::BatchImport;
                    view.sync_queue(cx);
                });
            },
            window,
            cx,
        );
    }

    fn start_recording(&mut self, cx: &mut Context<Self>) {
        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
            return;
        };
        self.options_popover_open = false;
        let rt = rt_global.runtime.clone();
        match rt.capture().start(self.source_kind, None) {
            Ok(snapshot) => {
                rt.player().play_cue(UiSoundCue::Start);
                self.capture_error = None;
                self.capture_snapshot = snapshot;
                self.spawn_meter_poller(cx);
                cx.notify();
            }
            Err(err) => {
                self.capture_error = Some(SharedString::from(err.to_string()));
                cx.notify();
            }
        }
    }

    fn toggle_pause_recording(&mut self, cx: &mut Context<Self>) {
        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
            return;
        };
        let next_paused = !self.capture_snapshot.is_paused;
        if let Ok(snapshot) = rt_global.runtime.capture().set_paused(next_paused) {
            self.capture_snapshot = snapshot;
            cx.notify();
        }
    }

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        self._meter_task = None;
        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
            return;
        };
        let rt = rt_global.runtime.clone();
        match rt.capture().stop() {
            Ok(artifact) => {
                rt.player().play_cue(UiSoundCue::Stop);
                self.capture_snapshot = LiveCaptureSnapshot::default();
                self.capture_error = None;

                let initial_segment = TranscriptSegment {
                    id: format!(
                        "rec-{}",
                        sona_desktop_runtime::time::unix_timestamp_millis()
                    ),
                    text: format!(
                        "Live {} recording ({:.1}s) — click to edit or retranscribe.",
                        artifact.source_kind.label(),
                        artifact.duration_secs
                    ),
                    start: 0.0,
                    end: artifact.duration_secs.max(0.5),
                    is_final: true,
                    timing: None,
                    tokens: None,
                    timestamps: None,
                    durations: None,
                    translation: None,
                    draft_translation: None,
                    speaker: None,
                    speaker_attribution: None,
                };
                let project_id = self.app_state.read(cx).active_project_id.clone();
                if let Ok(saved) = rt.save_recording_history(HistorySaveRecordingRequest {
                    segments: vec![initial_segment],
                    duration: artifact.duration_secs,
                    project_id,
                    audio_bytes: None,
                    native_audio_path: Some(artifact.wav_path.to_string_lossy().to_string()),
                    audio_extension: Some("wav".to_string()),
                }) {
                    self.refresh_history_and_open(&saved.id, &saved.title, cx);
                }
                cx.notify();
            }
            Err(err) => {
                self.capture_error = Some(SharedString::from(err.to_string()));
                cx.notify();
            }
        }
    }

    fn spawn_meter_poller(&mut self, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                let keep_going = this
                    .update(cx, |view, cx| {
                        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
                            return false;
                        };
                        let snap = rt_global.runtime.capture().snapshot();
                        let active = snap.is_recording;
                        view.capture_snapshot = snap;
                        cx.notify();
                        active
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        });
        self._meter_task = Some(task);
    }

    fn import_queue_item_to_history(&mut self, item_id: &str, cx: &mut Context<Self>) {
        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
            return;
        };
        let rt = rt_global.runtime.clone();
        let Some(item) = self.queue_items.iter().find(|i| i.id == item_id).cloned() else {
            return;
        };
        let _ = rt
            .batch()
            .set_status(&item.id, BatchQueueStatus::Running { progress_pct: 50 });

        let source_path = match &item.source {
            BatchSourceKind::LocalFile { path } => path.to_string_lossy().to_string(),
            BatchSourceKind::UrlStream { url } => url.clone(),
        };
        let duration = item.duration_secs.unwrap_or(0.0);
        let seg = TranscriptSegment {
            id: format!(
                "imp-{}",
                sona_desktop_runtime::time::unix_timestamp_millis()
            ),
            text: format!("Imported media: {} (ready for ASR / editing).", item.title),
            start: 0.0,
            end: duration.max(1.0),
            is_final: true,
            timing: None,
            tokens: None,
            timestamps: None,
            durations: None,
            translation: None,
            draft_translation: None,
            speaker: None,
            speaker_attribution: None,
        };

        match rt.save_imported_history(HistorySaveImportedFileRequest {
            id: None,
            source_path,
            segments: vec![seg],
            duration,
            project_id: item.options.project_id.clone(),
            converted_source_path: None,
            audio: Some(HistoryImportedAudio::TextOnly),
            draft: false,
            initial_segments: None,
        }) {
            Ok(saved) => {
                let _ = rt.batch().set_status(
                    &item.id,
                    BatchQueueStatus::Completed {
                        history_id: saved.id.clone(),
                    },
                );
                self.queue_items = rt.batch().list();
                self.refresh_history_and_open(&saved.id, &saved.title, cx);
            }
            Err(err) => {
                let _ = rt.batch().set_status(
                    &item.id,
                    BatchQueueStatus::Failed {
                        error: err.to_string(),
                    },
                );
                self.queue_items = rt.batch().list();
                cx.notify();
            }
        }
    }

    fn refresh_history_and_open(&mut self, history_id: &str, title: &str, cx: &mut Context<Self>) {
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>()
            && let Ok(items) = rt_global.runtime.list_history_items()
        {
            self.app_state.update(cx, |state, cx| {
                state.history_items = items;
                state.active_history_id = Some(history_id.to_string());
                cx.notify();
            });
        }
        let title = SharedString::from(title.to_string());
        self.workbench.update(cx, |wb, cx| {
            wb.load_history_item(history_id, title, cx);
        });
    }

    fn set_source_language(&mut self, lang: &str, cx: &mut Context<Self>) {
        let is_live = self.is_live();
        self.param_lang_menu_open = false;
        self.persist_scenario_language(is_live, lang, cx);
        cx.notify();
    }

    fn set_selected_model(&mut self, model_id: &str, cx: &mut Context<Self>) {
        let is_live = self.is_live();
        if is_live {
            self.params.live_model_id = model_id.to_string();
        } else {
            self.params.batch_model_id = model_id.to_string();
        }
        self.param_model_menu_open = false;
        if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
            let key = if is_live {
                "selectedModelId"
            } else {
                "selectedBatchModelId"
            };
            let _ = rt_global.runtime.set_app_setting(key, &json!(model_id));
        }
        // Coerce stale language silently onto what the newly selected model accepts.
        let info = self.resolve_active_model_info(is_live);
        let cur_lang = self.active_language().to_string();
        let coerced = coerce_language(info.language_mode, &info.languages, &cur_lang);
        if coerced != cur_lang {
            self.persist_scenario_language(is_live, &coerced, cx);
        } else {
            self.sync_options_snapshot();
        }
        cx.notify();
    }

    fn render_segmented_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let is_live = self.active_section == CreateSection::LiveRecord;
        let is_batch = !is_live;
        let is_recording = self.capture_snapshot.is_recording;
        let queue_count = self.queue_items.len();

        h_flex()
            .w_full()
            .h(px(54.0))
            .px(px(16.0))
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .child(
                h_flex()
                    .w_full()
                    .p(px(3.0))
                    .gap(px(4.0))
                    .rounded(tokens.radius_md)
                    .bg(tokens.bg_tertiary)
                    .child(
                        h_flex()
                            .id("create-tab-live")
                            .debug_selector(|| "create-tab-live".to_string())
                            .flex_1()
                            .h(px(30.0))
                            .px(px(10.0))
                            .gap(px(6.0))
                            .items_center()
                            .justify_center()
                            .rounded(tokens.radius_sm)
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .when(is_live, |this| {
                                this.bg(tokens.bg_elevated)
                                    .shadow_xs()
                                    .text_color(tokens.text_primary)
                            })
                            .when(!is_live, |this| {
                                this.text_color(tokens.text_muted)
                                    .hover(|s| s.text_color(tokens.text_secondary))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_active_section(CreateSection::LiveRecord, cx);
                            }))
                            .child(Icon::new(IconName::Mic).small().text_color(if is_live {
                                tokens.text_primary
                            } else {
                                tokens.text_muted
                            }))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(if is_live {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .child(tr("panel.live_record", "Live Record")),
                            )
                            .children((is_recording && !is_live).then(|| {
                                div()
                                    .size(px(7.0))
                                    .rounded_full()
                                    .bg(tokens.recording)
                                    .flex_shrink_0()
                            })),
                    )
                    .child(
                        h_flex()
                            .id("create-tab-batch")
                            .debug_selector(|| "create-tab-batch".to_string())
                            .flex_1()
                            .h(px(30.0))
                            .px(px(10.0))
                            .gap(px(6.0))
                            .items_center()
                            .justify_center()
                            .rounded(tokens.radius_sm)
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .when(is_batch, |this| {
                                this.bg(tokens.bg_elevated)
                                    .shadow_xs()
                                    .text_color(tokens.text_primary)
                            })
                            .when(!is_batch, |this| {
                                this.text_color(tokens.text_muted)
                                    .hover(|s| s.text_color(tokens.text_secondary))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_active_section(CreateSection::BatchImport, cx);
                            }))
                            .child(Icon::new(IconName::Folder).small().text_color(if is_batch {
                                tokens.text_primary
                            } else {
                                tokens.text_muted
                            }))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(if is_batch {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .child(tr("panel.batch_import", "Batch Import")),
                            )
                            .children((queue_count > 0 && !is_batch).then(|| {
                                div()
                                    .px(px(5.0))
                                    .h(px(16.0))
                                    .rounded_full()
                                    .bg(tokens.info)
                                    .text_color(tokens.info_text)
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(queue_count.to_string())
                            })),
                    ),
            )
    }

    fn render_waveform(&self, cx: &App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let bars = self.capture_snapshot.waveform_bars.clone();
        let is_recording = self.capture_snapshot.is_recording;
        let is_paused = self.capture_snapshot.is_paused;
        let active_color = if is_recording && !is_paused {
            tokens.recording
        } else if is_paused {
            tokens.warning
        } else {
            tokens.text_muted
        };

        div()
            .w_full()
            .h(px(160.0))
            .px(px(16.0))
            .py(px(24.0))
            .rounded(px(RADIUS_LG))
            .bg(tokens.bg_secondary)
            .border_1()
            .border_color(tokens.border)
            .overflow_hidden()
            .children(is_recording.then(|| {
                canvas(
                    move |_bounds, _window, _cx| (),
                    move |bounds: Bounds<gpui_kit::Pixels>, _state, window, _cx| {
                        let count = bars.len().max(1);
                        let gap = px(4.0);
                        let total_gap = gap * (count.saturating_sub(1) as f32);
                        let bar_w = ((bounds.size.width - total_gap) / count as f32)
                            .min(px(6.0))
                            .max(px(2.0));
                        let total_w = bar_w * (count as f32) + total_gap;
                        let start_x = bounds.origin.x + (bounds.size.width - total_w) * 0.5;
                        let max_h = bounds.size.height.max(px(8.0));

                        for (idx, level) in bars.iter().enumerate() {
                            let normalized = level.clamp(0.06, 1.0);
                            let h = (max_h * normalized).max(px(4.0));
                            let x = start_x + (bar_w + gap) * idx as f32;
                            let y = bounds.origin.y + (max_h - h) * 0.5;
                            window.paint_quad(fill(
                                Bounds::new(point(x, y), size(bar_w, h)),
                                active_color,
                            ));
                        }
                    },
                )
                .size_full()
            }))
    }

    fn render_live_record_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let snap = &self.capture_snapshot;
        let is_recording = snap.is_recording;
        let is_paused = snap.is_paused;

        let status_text = if is_recording {
            if is_paused {
                tr("live.recording_paused", "Recording paused")
            } else {
                tr("live.recording_active", "Recording…")
            }
        } else {
            tr("live.start_hint", "Click red button to start recording")
        };

        let source_label = match self.source_kind {
            CaptureSourceKind::Microphone => tr("live.source_microphone", "Microphone"),
            CaptureSourceKind::SystemAudio => tr("live.source_desktop", "System Audio"),
        };

        v_flex()
            .w_full()
            .h_full()
            .px(px(16.0))
            .pt(px(20.0))
            .pb(px(8.0))
            .items_center()
            .gap(px(24.0))
            .child(self.render_waveform(cx))
            .children(is_recording.then(|| {
                div()
                    .text_2xl()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.recording)
                    .child(format_elapsed_ms(snap.elapsed_ms))
            }))
            .child(
                h_flex()
                    .when(!is_recording, |this| this.mt(px(60.0)))
                    .items_center()
                    .justify_center()
                    .gap(px(24.0))
                    .children(is_recording.then(|| {
                        div()
                            .id("pause-live-record")
                            .size(px(56.0))
                            .rounded_full()
                            .bg(tokens.bg_elevated)
                            .border_1()
                            .border_color(tokens.border)
                            .shadow_xs()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .hover(|s| s.bg(tokens.bg_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_pause_recording(cx);
                            }))
                            .child(
                                Icon::new(if is_paused {
                                    IconName::Play
                                } else {
                                    IconName::Pause
                                })
                                .size(px(20.0))
                                .text_color(tokens.text_primary),
                            )
                    }))
                    .child(
                        div()
                            .id(if is_recording {
                                "stop-live-record"
                            } else {
                                "start-live-record"
                            })
                            .size(px(64.0))
                            .rounded_full()
                            .bg(tokens.recording)
                            .shadow(tokens.recording_button_shadow())
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if is_recording {
                                    this.stop_recording(cx);
                                } else {
                                    this.start_recording(cx);
                                }
                            }))
                            .child(div().size(px(24.0)).bg(white()).rounded(if is_recording {
                                px(6.0)
                            } else {
                                px(999.0)
                            })),
                    ),
            )
            .children((!is_recording).then(|| {
                h_flex()
                    .mt(px(14.0))
                    .gap(px(10.0))
                    .items_center()
                    .child(
                        Icon::new(if self.source_kind == CaptureSourceKind::Microphone {
                            IconName::Mic
                        } else {
                            IconName::Monitor
                        })
                        .size(px(16.0))
                        .text_color(tokens.text_secondary),
                    )
                    .child(
                        div()
                            .relative()
                            .child(
                                SonaSelectTrigger::new("live-src-dropdown", source_label)
                                    .width(180.0)
                                    .open(self.source_menu_open)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.source_menu_open = !this.source_menu_open;
                                        cx.notify();
                                    })),
                            )
                            .children(self.source_menu_open.then(|| {
                                let is_mic = self.source_kind == CaptureSourceKind::Microphone;
                                let mic_label = tr("live.source_microphone", "Microphone");
                                let sys_label = tr("live.source_desktop", "System Audio");
                                SonaDropdownMenu::new("live-src-dropdown-menu", 196.0)
                                    .option(
                                        SonaDropdownOption::new(
                                            "live-src-opt-mic",
                                            mic_label,
                                            is_mic,
                                            cx.listener(|this, _, _, cx| {
                                                this.source_kind = CaptureSourceKind::Microphone;
                                                this.source_menu_open = false;
                                                cx.notify();
                                            }),
                                        )
                                        .icon(IconName::Mic),
                                    )
                                    .option(
                                        SonaDropdownOption::new(
                                            "live-src-opt-sys",
                                            sys_label,
                                            !is_mic,
                                            cx.listener(|this, _, _, cx| {
                                                this.source_kind = CaptureSourceKind::SystemAudio;
                                                this.source_menu_open = false;
                                                cx.notify();
                                            }),
                                        )
                                        .icon(IconName::Monitor),
                                    )
                            })),
                    )
            }))
            .children(self.capture_error.clone().map(|err| {
                div()
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.danger_bg)
                    .border_1()
                    .border_color(tokens.danger_border)
                    .text_xs()
                    .text_color(tokens.danger)
                    .child(err)
            }))
            .child(
                div()
                    .text_size(px(FONT_SIZE_SM))
                    .text_color(tokens.text_secondary)
                    .child(status_text),
            )
    }

    fn render_batch_import_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;

        if self.queue_items.is_empty() {
            return v_flex()
                .w_full()
                .h_full()
                .px(px(16.0))
                .pt(px(16.0))
                .pb(px(12.0))
                .child(
                    v_flex()
                        .id("batch-dropzone")
                        .flex_1()
                        .px(px(22.0))
                        .py(px(32.0))
                        .gap(px(14.0))
                        .items_center()
                        .justify_center()
                        .rounded(px(RADIUS_LG))
                        .border_2()
                        .border_dashed()
                        .border_color(tokens.border_hover)
                        .bg(tokens.bg_secondary)
                        .hover(|s| s.border_color(tokens.brand).bg(tokens.brand_light))
                        .on_drop(cx.listener(|this, paths: &ExternalPaths, _window, cx| {
                            this.enqueue_paths(paths.paths().to_vec(), cx);
                        }))
                        .child(
                            Icon::new(IconName::Upload)
                                .size(px(40.0))
                                .text_color(tokens.text_muted),
                        )
                        .child(
                            v_flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_size(px(18.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tokens.text_primary)
                                        .child(tr("batch.drop_title", "Select or Drop File")),
                                )
                                .child(
                                    div()
                                        .text_size(px(FONT_SIZE_SM))
                                        .text_center()
                                        .text_color(tokens.text_secondary)
                                        .child(tr(
                                            "batch.drop_hint",
                                            "Drag and drop your audio or video file here, or click to browse from your computer.",
                                        )),
                                ),
                        )
                        .child(
                            v_flex()
                                .mt(px(6.0))
                                .items_center()
                                .gap(px(10.0))
                                .child(
                                    SonaButton::new("batch-import-files")
                                        .primary()
                                        .icon(IconName::Upload)
                                        .label(tr("batch.select_files", "Select File"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.pick_media_files(cx);
                                        })),
                                )
                                .child(
                                    SonaButton::new("batch-import-url")
                                        .secondary()
                                        .icon(IconName::Globe)
                                        .label(tr("batch.url", "Import Network Stream..."))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_url_modal(window, cx);
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .pt(px(10.0))
                                .text_size(px(FONT_SIZE_XS - 1.0))
                                .text_center()
                                .text_color(tokens.text_muted)
                                .child("Supports: .wav, .mp3, .m4a, .aiff, .flac, .ogg, .wma, .aac, .opus, .amr, .mp4, .webm, .mov, .mkv, .avi, .wmv, .flv, .3gp"),
                        ),
                )
                .into_any_element();
        }

        let summary = cx
            .try_global::<RuntimeGlobal>()
            .map(|rt| rt.runtime.batch().summary())
            .unwrap_or_default();
        let pct = if summary.total > 0 {
            ((summary.completed as f32 / summary.total as f32) * 100.0).round()
        } else {
            0.0
        };
        let (status_pill, pill_bg, pill_fg) = if summary.running > 0 {
            ("Processing", tokens.info_bg, tokens.info)
        } else if summary.failed > 0 {
            ("Attention", tokens.danger_bg, tokens.danger)
        } else if summary.completed == summary.total && summary.total > 0 {
            ("Complete", tokens.success_bg, tokens.success)
        } else {
            ("Queued", tokens.bg_tertiary, tokens.text_secondary)
        };

        v_flex()
            .id("batch-queue-dropzone")
            .w_full()
            .h_full()
            .px(px(16.0))
            .pt(px(14.0))
            .pb(px(8.0))
            .gap(px(12.0))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _window, cx| {
                this.enqueue_paths(paths.paths().to_vec(), cx);
            }))
            .child(
                v_flex()
                    .p(px(12.0))
                    .gap(px(10.0))
                    .rounded(tokens.radius_lg)
                    .bg(tokens.bg_elevated)
                    .border_1()
                    .border_color(tokens.border)
                    .shadow_xs()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(tokens.text_primary)
                                            .child(format!("Queue ({})", summary.total)),
                                    )
                                    .child(
                                        div()
                                            .px(px(8.0))
                                            .py(px(2.0))
                                            .rounded_full()
                                            .bg(pill_bg)
                                            .text_color(pill_fg)
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(status_pill),
                                    ),
                            )
                            .children((summary.completed + summary.failed > 0).then(|| {
                                Button::new("batch-clear-done")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("batch.clear_completed", "Clear"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                                            rt.runtime.batch().clear_completed();
                                            this.sync_queue(cx);
                                        }
                                    }))
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .child(Progress::new("batch-overall").value(pct)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(tokens.text_secondary)
                                    .child(format!("{pct:.0}%")),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("batch-import-files")
                                    .outline()
                                    .xsmall()
                                    .flex_1()
                                    .icon(IconName::Plus)
                                    .label(tr("batch.select_files", "Add Files"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.pick_media_files(cx);
                                    })),
                            )
                            .child(
                                Button::new("batch-import-url")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Globe)
                                    .label(tr("batch.url", "URL"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_url_modal(window, cx);
                                    })),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .sona_overflow_y_scroll("batch-queue-items-scroll")
                    .gap(px(8.0))
                    .children(self.queue_items.iter().map(|item| {
                        let id_run = item.id.clone();
                        let id_remove = item.id.clone();
                        let (status_text, status_color, progress) = match &item.status {
                            BatchQueueStatus::Queued => {
                                ("Queued".to_string(), tokens.text_muted, None)
                            }
                            BatchQueueStatus::Running { progress_pct } => (
                                format!("{progress_pct}%"),
                                tokens.info,
                                Some(*progress_pct as f32),
                            ),
                            BatchQueueStatus::Completed { .. } => {
                                ("Done".to_string(), tokens.success, None)
                            }
                            BatchQueueStatus::Failed { .. } => {
                                ("Failed".to_string(), tokens.danger, None)
                            }
                            BatchQueueStatus::Cancelled => {
                                ("Cancelled".to_string(), tokens.text_muted, None)
                            }
                        };
                        let open_history_id = match &item.status {
                            BatchQueueStatus::Completed { history_id } => Some(history_id.clone()),
                            _ => None,
                        };

                        v_flex()
                            .p(px(10.0))
                            .gap(px(6.0))
                            .rounded(tokens.radius_md)
                            .bg(tokens.bg_elevated)
                            .border_1()
                            .border_color(tokens.border)
                            .shadow_2xs()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(SharedString::from(item.title.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(status_color)
                                            .child(status_text),
                                    ),
                            )
                            .children(progress.map(|pct| {
                                Progress::new(SharedString::from(format!("q-prog-{}", item.id)))
                                    .value(pct)
                            }))
                            .child(
                                h_flex()
                                    .justify_end()
                                    .gap_1()
                                    .children(open_history_id.clone().map(|hid| {
                                        let title = item.title.clone();
                                        Button::new(SharedString::from(format!(
                                            "q-open-{}",
                                            item.id
                                        )))
                                        .ghost()
                                        .xsmall()
                                        .label(tr("common.open", "Open"))
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.workbench.update(cx, |wb, cx| {
                                                    wb.load_history_item(
                                                        &hid,
                                                        SharedString::from(title.clone()),
                                                        cx,
                                                    );
                                                });
                                            }),
                                        )
                                    }))
                                    .children(open_history_id.is_none().then(|| {
                                        Button::new(SharedString::from(format!(
                                            "q-import-{}",
                                            item.id
                                        )))
                                        .outline()
                                        .xsmall()
                                        .label(tr("batch.process", "Process"))
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.import_queue_item_to_history(&id_run, cx);
                                            }),
                                        )
                                    }))
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "q-rm-{}",
                                            item.id
                                        )))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Close)
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                                                    rt.runtime.batch().remove(&id_remove);
                                                    this.sync_queue(cx);
                                                }
                                            }),
                                        ),
                                    ),
                            )
                    })),
            )
            .into_any_element()
    }

    fn render_parameter_capsule_footer(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let locale = current_locale(cx);
        let is_live = self.is_live();
        let disabled = is_live && self.capture_snapshot.is_recording;
        let active_info = self.resolve_active_model_info(is_live);
        let raw_model_id = self.active_model_id().trim();

        let effective_language = coerce_language(
            active_info.language_mode,
            &active_info.languages,
            self.active_language(),
        );
        let active_lang_capsule_label =
            if effective_language.is_empty() || effective_language.eq_ignore_ascii_case("auto") {
                auto_capsule_label(locale)
            } else {
                language_display_name(&effective_language, locale)
            };

        let capsule_model_label: SharedString = if active_info.display_label.is_empty() {
            tr("batch.select_model", "Select model...")
        } else {
            SharedString::from(active_info.display_label.clone())
        };

        let is_open = self.options_popover_open && !disabled;
        let capsule_focus = window
            .use_keyed_state("param-capsule-focus", cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focus_ring = tokens.control_focus_ring();

        div()
            .relative()
            .w_full()
            .px(px(16.0))
            .pt(px(10.0))
            .pb(px(20.0))
            .flex_shrink_0()
            .children(is_open.then(|| {
                let param_model_open = self.param_model_menu_open;
                let param_lang_open = self.param_lang_menu_open;

                // Build real ASR model options matching Tauri's `buildAsrModelDropdownOptions`:
                // installed local ASR models for the active slot + configured online providers.
                let mut model_options: Vec<SonaDropdownOption> = preset_models()
                    .iter()
                    .filter(|p| preset_supports_scenario(p, is_live))
                    .filter(|p| {
                        self.params.installed_model_ids.contains(&p.id)
                            || raw_model_id == p.id
                            || raw_model_id == preset_selection_label(p)
                            || raw_model_id == p.name
                    })
                    .map(|p| {
                        let sel_label = preset_selection_label(p);
                        let is_sel = active_info.value == p.id && !active_info.is_online;
                        let pid = p.id.clone();
                        let mut opt = SonaDropdownOption::new(
                            SharedString::from(format!("param-model-opt-{}", p.id)),
                            sel_label,
                            is_sel,
                            cx.listener(move |this, _, _, cx| {
                                this.set_selected_model(&pid, cx);
                            }),
                        );
                        if let Some(logo) = preset_model_brand_logo(p) {
                            opt = opt.logo(logo);
                        }
                        opt
                    })
                    .collect();

                for prov in CLOUD_ASR_PROVIDERS {
                    let supports_slot = if is_live {
                        prov.supports_live
                    } else {
                        prov.supports_batch
                    };
                    if !supports_slot {
                        continue;
                    }
                    let is_configured = self
                        .params
                        .cloud_api_keys
                        .get(prov.id)
                        .is_some_and(|k| !k.trim().is_empty());
                    let is_prov_selected = active_info.online_provider_id == Some(prov.id);
                    if !is_configured && !is_prov_selected {
                        continue;
                    }
                    for (mid, mlabel, _) in prov.models {
                        let val = format!("{}::{mid}", prov.id);
                        let label = format!("{mlabel} · {}", prov.name);
                        let is_sel = active_info.is_online && active_info.display_label == label;
                        let val_click = val.clone();
                        model_options.push(
                            SonaDropdownOption::new(
                                SharedString::from(format!("param-model-opt-{}-{mid}", prov.id)),
                                label,
                                is_sel,
                                cx.listener(move |this, _, _, cx| {
                                    this.set_selected_model(&val_click, cx);
                                }),
                            )
                            .logo(prov.logo)
                            .online(true),
                        );
                    }
                }

                let model_empty = model_options.is_empty();
                let model_trigger_label: SharedString = if active_info.display_label.is_empty() {
                    if model_empty {
                        tr("batch.no_model_available", "No models available")
                    } else {
                        tr("batch.select_model", "Select model...")
                    }
                } else {
                    SharedString::from(active_info.display_label.clone())
                };
                let model_is_placeholder = active_info.display_label.is_empty();

                // Speaker diarization state matching `ParameterSettingsPopover.tsx`
                let has_local_speaker_models = if is_live {
                    self.params.live_speaker_configured
                } else {
                    self.params.batch_speaker_configured
                };
                let is_local_speaker_enabled = if is_live {
                    self.params.live_speaker_diarization
                } else {
                    self.params.batch_speaker_diarization
                };
                let (speaker_disabled, speaker_checked, speaker_hint, speaker_warning) =
                    if active_info.is_online {
                        if !active_info.cloud_speaker_supported {
                            (
                                true,
                                false,
                                tr(
                                    "batch.cloud_speaker_unsupported",
                                    "Current cloud model does not support speaker diarization",
                                ),
                                false,
                            )
                        } else {
                            let cloud_on = active_info
                                .online_provider_id
                                .and_then(|pid| self.params.cloud_speaker_flags.get(pid).copied())
                                .unwrap_or(true);
                            (
                                disabled,
                                cloud_on,
                                tr(
                                    "batch.speaker_diarization_hint",
                                    "Distinguish speakers and identify voices",
                                ),
                                false,
                            )
                        }
                    } else if is_local_speaker_enabled && !has_local_speaker_models {
                        (
                            disabled,
                            true,
                            tr(
                                "batch.speaker_unconfigured_hint",
                                "No model configured; feature not active",
                            ),
                            true,
                        )
                    } else {
                        (
                            disabled,
                            is_local_speaker_enabled,
                            tr(
                                "batch.speaker_diarization_hint",
                                "Distinguish speakers and identify voices",
                            ),
                            false,
                        )
                    };

                // Language picker state matching `ParameterSettingsPopover.tsx` + `languages.ts`
                let locks_language = matches!(
                    active_info.language_mode,
                    Some(LanguageMode::Auto | LanguageMode::Fixed)
                );
                let language_hint = match active_info.language_mode {
                    Some(LanguageMode::Fixed) => tr(
                        "batch.language_hint_fixed",
                        "This model only recognizes its built-in language",
                    ),
                    Some(LanguageMode::Auto) => tr(
                        "batch.language_hint_auto_detect",
                        "This model detects the language automatically",
                    ),
                    _ => tr("batch.language_hint", "Select audio language"),
                };
                let lang_picker_options = build_language_picker_options(
                    active_info.language_mode,
                    &active_info.languages,
                    locale,
                );
                let lang_trigger_label = lang_picker_options
                    .iter()
                    .find(|o| o.value.eq_ignore_ascii_case(&effective_language))
                    .map(|o| o.label.clone())
                    .unwrap_or_else(|| active_lang_capsule_label.clone());
                let lang_options: Vec<SonaDropdownOption> = lang_picker_options
                    .into_iter()
                    .map(|opt| {
                        let code = opt.value;
                        let is_sel = code.eq_ignore_ascii_case(&effective_language);
                        let mut row = SonaDropdownOption::new(
                            SharedString::from(format!("param-lang-opt-{code}")),
                            opt.label,
                            is_sel,
                            cx.listener(move |this, _, _, cx| {
                                this.set_source_language(&code, cx);
                            }),
                        );
                        if let Some(group) = opt.group {
                            row = row.group(group);
                        }
                        row
                    })
                    .collect();

                // Floating drop-up popover anchored above the capsule (`bottom: 100% + 8px`)
                // matching Tauri's `.parameter-settings-popover` without pushing layout above!
                deferred(
                    v_flex()
                        .id("parameter-settings-popover")
                        .occlude()
                        .absolute()
                        .bottom(px(60.0))
                        .left(px(16.0))
                        .right(px(16.0))
                        .p(px(16.0))
                        .gap(px(16.0))
                        .rounded(px(RADIUS_LG))
                        .bg(tokens.bg_elevated)
                        .border_1()
                        .border_color(tokens.border)
                        .shadow(box_shadows(SHADOW_LG))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        // 1. Model
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .gap(px(12.0))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(tokens.text_primary)
                                                .child(tr("batch.model", "Model")),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(tokens.text_muted)
                                                .child(tr(
                                                    "batch.model_hint",
                                                    "Select transcription model",
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .relative()
                                        .child(
                                            SonaSelectTrigger::new(
                                                "opt-model-select",
                                                model_trigger_label,
                                            )
                                            .logo(active_info.logo)
                                            .online(active_info.is_online)
                                            .placeholder(model_is_placeholder)
                                            .width(150.0)
                                            .open(param_model_open && !model_empty)
                                            .disabled(disabled || model_empty)
                                            .on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.param_lang_menu_open = false;
                                                    this.param_model_menu_open =
                                                        !this.param_model_menu_open;
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                        .children((param_model_open && !model_empty).then(|| {
                                            SonaDropdownMenu::new("opt-model-select-menu", 240.0)
                                                .align_right(true)
                                                .drop_up(true)
                                                .options(model_options)
                                        })),
                                ),
                        )
                        // 2. Timeline Mode
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .gap(px(12.0))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(tokens.text_primary)
                                                .child(tr("batch.timeline_mode", "Subtitle Mode")),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(tokens.text_muted)
                                                .child(tr(
                                                    "batch.timeline_hint",
                                                    "Split into smaller units",
                                                )),
                                        ),
                                )
                                .child(
                                    SonaSwitch::new(
                                        "opt-timeline-mode",
                                        self.params.enable_timeline,
                                    )
                                    .disabled(disabled)
                                    .on_change(cx.listener(
                                        |this, checked: &bool, _, cx| {
                                            this.params.enable_timeline = *checked;
                                            if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                                                let _ = rt.runtime.set_app_setting(
                                                    "enableTimeline",
                                                    &json!(*checked),
                                                );
                                            }
                                            cx.notify();
                                        },
                                    )),
                                ),
                        )
                        // 3. Speaker Diarization
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .gap(px(12.0))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(tokens.text_primary)
                                                .child(tr(
                                                    "batch.speaker_diarization",
                                                    "Speaker Diarization",
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(if speaker_warning {
                                                    tokens.warning
                                                } else {
                                                    tokens.text_muted
                                                })
                                                .child(speaker_hint),
                                        ),
                                )
                                .child(
                                    SonaSwitch::new("opt-diarization", speaker_checked)
                                        .disabled(speaker_disabled)
                                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                            this.set_speaker_diarization(*checked, cx);
                                        })),
                                ),
                        )
                        // 4. Language
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .gap(px(12.0))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(tokens.text_primary)
                                                .child(tr("batch.language", "Language")),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(tokens.text_muted)
                                                .child(language_hint),
                                        ),
                                )
                                .child(
                                    div()
                                        .relative()
                                        .child(
                                            SonaSelectTrigger::new(
                                                "opt-source-lang",
                                                lang_trigger_label,
                                            )
                                            .width(150.0)
                                            .open(param_lang_open && !locks_language)
                                            .disabled(disabled || locks_language)
                                            .disabled_opacity(0.75)
                                            .on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.param_model_menu_open = false;
                                                    this.param_lang_menu_open =
                                                        !this.param_lang_menu_open;
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                        .children((param_lang_open && !locks_language).then(
                                            || {
                                                SonaDropdownMenu::new("opt-source-lang-menu", 180.0)
                                                    .align_right(true)
                                                    .drop_up(true)
                                                    .options(lang_options)
                                            },
                                        )),
                                ),
                        ),
                )
                .with_priority(30)
            }))
            // Exact `.btn-parameter-settings` capsule (`min-height: 32px`, `padding: 6px 14px`,
            // `bg_primary`, `border-radius: 20px`, `brand` status dot, subtle shadow, focus ring)
            .child(
                h_flex().w_full().justify_center().child(
                    h_flex()
                        .id("parameter-settings-trigger")
                        .debug_selector(|| "parameter-settings-trigger".to_string())
                        .h(px(32.0))
                        .px(px(14.0))
                        .gap(px(8.0))
                        .items_center()
                        .justify_center()
                        .rounded(px(20.0))
                        .bg(if is_open {
                            tokens.bg_hover
                        } else {
                            tokens.bg_primary
                        })
                        .border_1()
                        .border_color(if is_open {
                            tokens.border_hover
                        } else {
                            tokens.border
                        })
                        .shadow(tokens.shadow_sm())
                        .when(disabled, |this| this.opacity(0.55).cursor_default())
                        .when(!disabled, |this| {
                            this.cursor_pointer()
                                .track_focus(&capsule_focus)
                                .tab_stop(true)
                                .focus_visible(move |s| s.shadow(focus_ring.clone()))
                                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                })
                                .hover(|s| s.bg(tokens.bg_hover).border_color(tokens.border_hover))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_options_popover(cx);
                                }))
                        })
                        .child(
                            div()
                                .size(px(6.0))
                                .rounded_full()
                                .bg(tokens.brand)
                                .flex_shrink_0(),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(4.0))
                                .min_w_0()
                                .child(
                                    div()
                                        .max_w(px(130.0))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tokens.text_primary)
                                        .child(capsule_model_label),
                                )
                                .child(
                                    div()
                                        .mx(px(1.0))
                                        .text_size(px(12.0))
                                        .text_color(tokens.text_muted)
                                        .child("/"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(tokens.text_secondary)
                                        .whitespace_nowrap()
                                        .child(active_lang_capsule_label),
                                ),
                        )
                        .child(
                            div().ml(px(2.0)).flex_shrink_0().child(
                                Icon::new(if is_open {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronUp
                                })
                                .size(px(14.0))
                                .text_color(if is_open {
                                    tokens.text_primary
                                } else {
                                    tokens.text_muted
                                }),
                            ),
                        ),
                ),
            )
    }
}

impl Render for CreateWorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let active_pane = match self.active_section {
            CreateSection::LiveRecord => self.render_live_record_pane(cx).into_any_element(),
            CreateSection::BatchImport => self.render_batch_import_pane(cx).into_any_element(),
        };

        h_flex()
            .size_full()
            .items_stretch()
            .bg(tokens.bg_secondary)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.source_menu_open
                        || this.param_model_menu_open
                        || this.param_lang_menu_open
                        || this.options_popover_open
                    {
                        this.source_menu_open = false;
                        this.param_model_menu_open = false;
                        this.param_lang_menu_open = false;
                        this.options_popover_open = false;
                        cx.notify();
                    }
                }),
            )
            .child(
                v_flex()
                    .id("create-left-column")
                    .w(px(LEFT_PANEL_WIDTH))
                    .flex_shrink_0()
                    .h_full()
                    .bg(tokens.bg_secondary)
                    .child(self.render_segmented_header(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_hidden()
                            .child(active_pane),
                    )
                    .child(self.render_parameter_capsule_footer(window, cx)),
            )
            .child(MainWorkspaceStage::new().child(self.workbench.clone()))
    }
}

fn format_elapsed_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scenario_specific_keys_and_speaker_status() {
        let cfg = json!({
            "selectedModelId": "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
            "selectedBatchModelId": "sherpa-onnx-whisper-turbo",
            "language": "en",
            "liveLanguage": "ja",
            "batchLanguage": "zh",
            "enableTimeline": true,
            "liveSpeakerDiarizationEnabled": true,
            "batchSpeakerDiarizationEnabled": false,
            "speakerSegmentationModel": "pyannote",
            "speakerEmbeddingModel": "Off",
            "batchSpeakerEmbeddingModelPath": "/models/emb.onnx",
            "asr": {
                "providers": {
                    "online": {
                        "deepgram": {
                            "apiKey": "dg-secret",
                            "speakerDiarization": false
                        }
                    }
                }
            }
        });
        let st = CreateParamState::from_config_and_models(Some(&cfg), HashSet::new());
        assert_eq!(
            st.live_model_id,
            "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17"
        );
        assert_eq!(st.batch_model_id, "sherpa-onnx-whisper-turbo");
        assert_eq!(st.live_language, "ja");
        assert_eq!(st.batch_language, "zh");
        assert!(st.enable_timeline);
        assert!(st.live_speaker_diarization);
        assert!(!st.batch_speaker_diarization);
        assert!(!st.live_speaker_configured);
        assert!(st.batch_speaker_configured);
        assert_eq!(
            st.cloud_api_keys.get("deepgram").map(String::as_str),
            Some("dg-secret")
        );
        assert_eq!(st.cloud_speaker_flags.get("deepgram"), Some(&false));
    }

    #[test]
    fn respects_tauri_asr_selections_slot() {
        let cfg = json!({
            "selectedModelId": "legacy-local",
            "asr": {
                "selections": {
                    "batch": {
                        "engine": "online",
                        "providerId": "deepgram",
                        "modelId": "nova-3"
                    }
                }
            }
        });
        let st = CreateParamState::from_config_and_models(Some(&cfg), HashSet::new());
        assert_eq!(st.live_model_id, "legacy-local");
        assert_eq!(st.batch_model_id, "deepgram::nova-3");
    }
}
