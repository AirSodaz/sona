use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, px, rgba, svg, transparent_black, white,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sona_core::automation::repository::AutomationRuleRecord;

use crate::components::{LEFT_PANEL_WIDTH, MainWorkspaceStage};
use crate::i18n::tr;
use crate::overlays::{
    OverlayManagerGlobal, close_caption_window, close_voice_typing_overlay, ensure_overlay_globals,
    open_caption_window, open_voice_typing_overlay,
};
use crate::runtime::{AppState, RuntimeGlobal, ToolId};
use crate::theme::SonaTheme;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MediaServerProfile {
    pub id: String,
    pub server_type: String,
    pub name: String,
    pub url: String,
    pub username: String,
}

fn tool_meta(tool: ToolId) -> (&'static str, IconName, SharedString, SharedString) {
    match tool {
        ToolId::Subtitles => (
            "tool-subtitles",
            IconName::Captions,
            tr("tools.subtitles.title", "Live Subtitles"),
            tr(
                "tools.subtitles.subtitle",
                "Desktop floating bilingual subtitles with click-through locking.",
            ),
        ),
        ToolId::VoiceTyping => (
            "tool-voice-typing",
            IconName::Keyboard,
            tr("tools.voice_typing.title", "Voice Typing"),
            tr(
                "tools.voice_typing.subtitle",
                "System-wide dictation with non-activating overlay and text injection.",
            ),
        ),
        ToolId::ApiServer => (
            "tool-api-server",
            IconName::Server,
            tr("tools.api_server.title", "API Server"),
            tr(
                "tools.api_server.subtitle",
                "Local OpenAI-compatible HTTP audio transcription API.",
            ),
        ),
        ToolId::Automation => (
            "tool-automation",
            IconName::FolderSync,
            tr("tools.automation.title", "Automation"),
            tr(
                "tools.automation.subtitle",
                "Watch folders and route recordings into projects or exports.",
            ),
        ),
        ToolId::Mcp => (
            "tool-mcp",
            IconName::Bot,
            tr("tools.mcp.title", "MCP Agents"),
            tr(
                "tools.mcp.subtitle",
                "Model Context Protocol bridge for AI coding and desktop agents.",
            ),
        ),
        ToolId::Cli => (
            "tool-cli",
            IconName::Terminal,
            tr("tools.cli.title", "Sona CLI"),
            tr(
                "tools.cli.subtitle",
                "Standalone command line interface and shell completions.",
            ),
        ),
        ToolId::MediaServer => (
            "tool-media-server",
            IconName::Tv,
            tr("tools.media_server.title", "Media Server Subtitles"),
            tr(
                "tools.media_server.subtitle",
                "Unified Emby & Jellyfin library browser and subtitle upload.",
            ),
        ),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolStatusTone {
    Active,
    Inactive,
}

/// Interactive `Tools` workbench covering all 7 Sona desktop tools:
/// Live Subtitles, Voice Typing, HTTP API Server, Automation, MCP Agents,
/// Sona CLI, and unified Emby/Jellyfin Media Server Subtitles.
pub struct ToolsView {
    app_state: Entity<AppState>,
    voice_typing_enabled: bool,
    voice_typing_hold_mode: bool,
    api_server_enabled: bool,
    api_server_port: u16,
    mcp_enabled: bool,
    automation_rules: Vec<AutomationRuleRecord>,
    rule_name_input: Entity<InputState>,
    rule_dir_input: Entity<InputState>,
    media_servers: Vec<MediaServerProfile>,
    ms_type: String,
    ms_name_input: Entity<InputState>,
    ms_url_input: Entity<InputState>,
    ms_user_input: Entity<InputState>,
    status_banner: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl ToolsView {
    pub fn new(app_state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        ensure_overlay_globals(cx);

        let rule_name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("automation.rule_name_placeholder", "Rule name"))
        });
        let rule_dir_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(
                "automation.watch_dir_placeholder",
                "Folder path to watch (e.g. D:\\Recordings)",
            ))
        });

        let ms_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Living Room Emby"));
        let ms_url_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("http://192.168.1.10:8096"));
        let ms_user_input = cx.new(|cx| InputState::new(window, cx).placeholder("admin"));

        let (vt_enabled, api_enabled, api_port, mcp_enabled, automation_rules, media_servers) =
            if let Some(rt_global) = cx.try_global::<RuntimeGlobal>() {
                let cfg = rt_global.runtime.load_app_config().ok().flatten();
                let vt = cfg
                    .as_ref()
                    .and_then(|c| c.get("voiceTypingEnabled").and_then(|v| v.as_bool()))
                    .unwrap_or(false);
                let api = cfg
                    .as_ref()
                    .and_then(|c| c.get("apiServerEnabled").and_then(|v| v.as_bool()))
                    .unwrap_or(false);
                let port = cfg
                    .as_ref()
                    .and_then(|c| c.get("apiServerPort").and_then(|v| v.as_u64()))
                    .unwrap_or(8787) as u16;
                let mcp = cfg
                    .as_ref()
                    .and_then(|c| c.get("mcpEnabled").and_then(|v| v.as_bool()))
                    .unwrap_or(false);
                let servers: Vec<MediaServerProfile> = cfg
                    .as_ref()
                    .and_then(|c| c.get("mediaServers"))
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                let rules = rt_global
                    .runtime
                    .list_automation_rules()
                    .unwrap_or_default();
                (vt, api, port, mcp, rules, servers)
            } else {
                (false, false, 8787, false, Vec::new(), Vec::new())
            };

        let state_sub = cx.observe(&app_state, |_, _, cx| cx.notify());
        let cap_state = cx.global::<OverlayManagerGlobal>().caption_state.clone();
        let vt_state = cx
            .global::<OverlayManagerGlobal>()
            .voice_typing_state
            .clone();
        let cap_sub = cx.observe(&cap_state, |_, _, cx| cx.notify());
        let vt_sub = cx.observe(&vt_state, |_, _, cx| cx.notify());

        Self {
            app_state,
            voice_typing_enabled: vt_enabled,
            voice_typing_hold_mode: true,
            api_server_enabled: api_enabled,
            api_server_port: api_port,
            mcp_enabled,
            automation_rules,
            rule_name_input,
            rule_dir_input,
            media_servers,
            ms_type: "emby".to_string(),
            ms_name_input,
            ms_url_input,
            ms_user_input,
            status_banner: None,
            _subscriptions: vec![state_sub, cap_sub, vt_sub],
        }
    }

    pub fn automation_rules(&self) -> &[AutomationRuleRecord] {
        &self.automation_rules
    }

    pub fn add_automation_rule_from_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.rule_name_input.read(cx).value().trim().to_string();
        let dir = self.rule_dir_input.read(cx).value().trim().to_string();
        if name.is_empty() || dir.is_empty() {
            self.status_banner = Some(SharedString::from(
                "Provide both a rule name and watch directory.",
            ));
            cx.notify();
            return;
        }
        if let Some(rt) = cx.try_global::<RuntimeGlobal>().map(|g| g.runtime.clone()) {
            match rt.add_automation_rule(name, dir, String::new(), false, false) {
                Ok(_) => {
                    self.automation_rules = rt.list_automation_rules().unwrap_or_default();
                    self.rule_name_input
                        .update(cx, |inp, cx| inp.set_value("", window, cx));
                    self.rule_dir_input
                        .update(cx, |inp, cx| inp.set_value("", window, cx));
                    self.status_banner = Some(SharedString::from("Automation rule saved."));
                    cx.notify();
                }
                Err(err) => {
                    self.status_banner = Some(SharedString::from(err.to_string()));
                    cx.notify();
                }
            }
        }
    }

    fn save_media_servers(&self, cx: &App) {
        if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
            let _ = rt
                .runtime
                .set_app_setting("mediaServers", &json!(self.media_servers));
        }
    }

    fn add_media_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.ms_name_input.read(cx).value().trim().to_string();
        let url = self.ms_url_input.read(cx).value().trim().to_string();
        let username = self.ms_user_input.read(cx).value().trim().to_string();
        if name.is_empty() || url.is_empty() {
            self.status_banner = Some(SharedString::from("Server name and URL are required."));
            cx.notify();
            return;
        }
        let profile = MediaServerProfile {
            id: format!("ms-{}", sona_desktop_runtime::time::unix_timestamp_millis()),
            server_type: self.ms_type.clone(),
            name,
            url,
            username,
        };
        self.media_servers.push(profile);
        self.save_media_servers(cx);
        self.ms_name_input
            .update(cx, |inp, cx| inp.set_value("", window, cx));
        self.ms_url_input
            .update(cx, |inp, cx| inp.set_value("", window, cx));
        self.ms_user_input
            .update(cx, |inp, cx| inp.set_value("", window, cx));
        self.status_banner = Some(SharedString::from("Media server profile added."));
        cx.notify();
    }

    fn render_subtitles_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let cap_state = cx.global::<OverlayManagerGlobal>().caption_state.clone();
        let snap = cap_state.read(cx);
        let is_open = snap.is_open;
        let bilingual = snap.bilingual;
        let locked = snap.locked;
        let font_size = snap.font_size_px;
        let preview_primary = if snap.primary_text.is_empty() {
            SharedString::from("Sona live subtitles will appear here in real time.")
        } else {
            snap.primary_text.clone()
        };
        let preview_secondary = snap
            .translation_text
            .clone()
            .unwrap_or_else(|| SharedString::from("Sona 实时双语字幕预览效果。"));

        v_flex()
            .gap(px(20.0))
            .child(
                v_flex()
                    .w_full()
                    .min_h(px(140.0))
                    .p(px(28.0))
                    .items_center()
                    .justify_center()
                    .rounded(tokens.radius_md)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_dashed()
                    .border_color(tokens.border_hover)
                    .child(
                        v_flex()
                            .px(px(24.0))
                            .py(px(16.0))
                            .gap(px(6.0))
                            .items_center()
                            .rounded(px(18.0))
                            .bg(rgba(0x141414d9))
                            .border_1()
                            .border_color(rgba(0xffffff24))
                            .shadow_lg()
                            .child(
                                div()
                                    .text_size(px(font_size))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(white())
                                    .child(preview_primary),
                            )
                            .children(bilingual.then(|| {
                                div()
                                    .text_size(px((font_size * 0.82).max(12.0)))
                                    .text_color(rgba(0xffffffc4))
                                    .child(preview_secondary)
                            })),
                    ),
            )
            .child(
                h_flex()
                    .justify_between()
                    .p(px(16.0))
                    .rounded(tokens.radius_md)
                    .bg(tokens.bg_elevated)
                    .border_1()
                    .border_color(tokens.border)
                    .shadow_2xs()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.text_primary)
                                    .child(tr(
                                        "subtitles.window_control",
                                        "Floating Caption Window",
                                    )),
                            )
                            .child(div().text_xs().text_color(tokens.text_secondary).child(
                                if is_open {
                                    "Caption overlay is active on screen."
                                } else {
                                    "Launch an always-on-top transparent caption overlay."
                                },
                            )),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("sub-test-line")
                                    .outline()
                                    .small()
                                    .label(tr("subtitles.test", "Test Line"))
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        let st = cx
                                            .global::<OverlayManagerGlobal>()
                                            .caption_state
                                            .clone();
                                        st.update(cx, |s, cx| {
                                            s.primary_text = SharedString::from(
                                                "Sona GPUI live captions running natively.",
                                            );
                                            s.translation_text = Some(SharedString::from(
                                                "Sona GPUI 原生实时双语字幕已就绪。",
                                            ));
                                            cx.notify();
                                        });
                                    })),
                            )
                            .child(
                                Button::new("sub-toggle-window")
                                    .primary()
                                    .small()
                                    .label(if is_open {
                                        tr("subtitles.close_window", "Close Overlay")
                                    } else {
                                        tr("subtitles.open_window", "Open Overlay")
                                    })
                                    .on_click(move |_, _, cx| {
                                        if is_open {
                                            close_caption_window(cx);
                                        } else {
                                            open_caption_window(cx);
                                        }
                                    }),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .p(px(16.0))
                    .gap(px(14.0))
                    .rounded(tokens.radius_md)
                    .bg(tokens.bg_elevated)
                    .border_1()
                    .border_color(tokens.border)
                    .shadow_2xs()
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .child(tr("subtitles.bilingual", "Bilingual Mode")),
                            )
                            .child(Switch::new("sub-bilingual").checked(bilingual).on_click(
                                |checked: &bool, _, cx| {
                                    let st =
                                        cx.global::<OverlayManagerGlobal>().caption_state.clone();
                                    let v = *checked;
                                    st.update(cx, |s, cx| {
                                        s.bilingual = v;
                                        cx.notify();
                                    });
                                },
                            )),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .child(tr("subtitles.lock", "Lock Window (Click-through)")),
                            )
                            .child(Switch::new("sub-lock").checked(locked).on_click(
                                |checked: &bool, _, cx| {
                                    let st =
                                        cx.global::<OverlayManagerGlobal>().caption_state.clone();
                                    let v = *checked;
                                    st.update(cx, |s, cx| {
                                        s.locked = v;
                                        cx.notify();
                                    });
                                },
                            )),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .child(format!("Font Size: {:.0} px", font_size)),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        Button::new("sub-font-dec")
                                            .outline()
                                            .xsmall()
                                            .label("A-")
                                            .on_click(|_, _, cx| {
                                                let st = cx
                                                    .global::<OverlayManagerGlobal>()
                                                    .caption_state
                                                    .clone();
                                                st.update(cx, |s, cx| {
                                                    s.font_size_px =
                                                        (s.font_size_px - 2.0).max(14.0);
                                                    cx.notify();
                                                });
                                            }),
                                    )
                                    .child(
                                        Button::new("sub-font-inc")
                                            .outline()
                                            .xsmall()
                                            .label("A+")
                                            .on_click(|_, _, cx| {
                                                let st = cx
                                                    .global::<OverlayManagerGlobal>()
                                                    .caption_state
                                                    .clone();
                                                st.update(cx, |s, cx| {
                                                    s.font_size_px =
                                                        (s.font_size_px + 2.0).min(36.0);
                                                    cx.notify();
                                                });
                                            }),
                                    ),
                            ),
                    ),
            )
    }

    fn render_voice_typing_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let vt_state = cx
            .global::<OverlayManagerGlobal>()
            .voice_typing_state
            .clone();
        let is_open = vt_state.read(cx).is_open;
        let history = vt_state.read(cx).history.clone();

        v_flex()
            .gap_4()
            .child(
                h_flex()
                    .justify_between()
                    .p_3()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border_subtle)
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr("voice_typing.enable", "Enable Global Voice Typing")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(tokens.text_secondary)
                                    .child("Non-activating overlay + OS text injection"),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("vt-toggle-overlay")
                                    .outline()
                                    .small()
                                    .label(if is_open {
                                        "Hide Overlay"
                                    } else {
                                        "Preview Overlay"
                                    })
                                    .on_click(move |_, _, cx| {
                                        if is_open {
                                            close_voice_typing_overlay(cx);
                                        } else {
                                            open_voice_typing_overlay(cx);
                                        }
                                    }),
                            )
                            .child(
                                Switch::new("vt-enable-switch")
                                    .checked(self.voice_typing_enabled)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.voice_typing_enabled = *checked;
                                        if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                                            let _ = rt.runtime.set_app_setting(
                                                "voiceTypingEnabled",
                                                &json!(*checked),
                                            );
                                        }
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .justify_between()
                    .p_3()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border_subtle)
                    .child(
                        div()
                            .text_xs()
                            .child(tr("voice_typing.trigger", "Trigger Mode")),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("vt-mode-hold")
                                    .ghost()
                                    .xsmall()
                                    .selected(self.voice_typing_hold_mode)
                                    .label("Hold to Talk")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.voice_typing_hold_mode = true;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("vt-mode-toggle")
                                    .ghost()
                                    .xsmall()
                                    .selected(!self.voice_typing_hold_mode)
                                    .label("Press to Toggle")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.voice_typing_hold_mode = false;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_secondary)
                            .child(tr("voice_typing.history", "Recent Dictations")),
                    )
                    .child(if history.is_empty() {
                        div()
                            .text_xs()
                            .text_color(tokens.text_tertiary)
                            .child("No voice typing entries yet.")
                            .into_any_element()
                    } else {
                        v_flex()
                            .gap_1()
                            .children(history.into_iter().take(10).map(|entry| {
                                let text_copy = entry.text.clone();
                                h_flex()
                                    .justify_between()
                                    .p_2()
                                    .rounded(tokens.radius_xs)
                                    .bg(tokens.bg_secondary)
                                    .child(div().text_xs().child(entry.text))
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "vt-copy-{}",
                                            entry.id
                                        )))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Copy)
                                        .on_click(
                                            move |_, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    text_copy.clone(),
                                                ));
                                            },
                                        ),
                                    )
                            }))
                            .into_any_element()
                    }),
            )
    }

    fn render_api_server_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let base_url = format!("http://127.0.0.1:{}", self.api_server_port);
        let curl_cmd = format!(
            "curl -X POST {base_url}/v1/audio/transcriptions -F file=@sample.wav -F model=sona-local"
        );
        let curl_copy = curl_cmd.clone();

        v_flex()
            .gap_4()
            .child(
                h_flex()
                    .justify_between()
                    .p_3()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border_subtle)
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Local OpenAI-compatible HTTP Server"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(tokens.text_secondary)
                                    .child(format!("Endpoint: {base_url}")),
                            ),
                    )
                    .child(
                        Switch::new("api-server-enable")
                            .checked(self.api_server_enabled)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.api_server_enabled = *checked;
                                if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                                    let _ = rt
                                        .runtime
                                        .set_app_setting("apiServerEnabled", &json!(*checked));
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(
                v_flex()
                    .p_3()
                    .gap_2()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border_subtle)
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.text_secondary)
                                    .child("Quick Example"),
                            )
                            .child(
                                Button::new("api-copy-curl")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Copy)
                                    .label(tr("common.copy", "Copy"))
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            curl_copy.clone(),
                                        ));
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(tokens.text_primary)
                            .child(curl_cmd),
                    ),
            )
    }

    fn render_automation_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        v_flex()
            .gap_4()
            .child(
                v_flex()
                    .p_3()
                    .gap_2()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border_subtle)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_secondary)
                            .child(tr("automation.add_rule", "Add Watch Folder Rule")),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(180.0))
                                    .child(Input::new(&self.rule_name_input).small()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .child(Input::new(&self.rule_dir_input).small()),
                            )
                            .child(
                                Button::new("auto-add-rule")
                                    .primary()
                                    .small()
                                    .icon(IconName::Plus)
                                    .label(tr("common.add", "Add"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_automation_rule_from_inputs(window, cx);
                                    })),
                            ),
                    ),
            )
            .child(if self.automation_rules.is_empty() {
                div()
                    .p_4()
                    .text_xs()
                    .text_color(tokens.text_secondary)
                    .child("No folder watch rules configured yet.")
                    .into_any_element()
            } else {
                v_flex()
                    .gap_2()
                    .children(self.automation_rules.iter().map(|rule| {
                        let id_toggle = rule.id.clone();
                        let id_del = rule.id.clone();
                        h_flex()
                            .justify_between()
                            .p_3()
                            .rounded(tokens.radius_sm)
                            .bg(tokens.bg_secondary)
                            .border_1()
                            .border_color(tokens.border_subtle)
                            .child(
                                v_flex()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(SharedString::from(rule.name.clone())),
                                    )
                                    .child(
                                        div().text_xs().text_color(tokens.text_tertiary).child(
                                            SharedString::from(rule.watch_directory.clone()),
                                        ),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        Switch::new(SharedString::from(format!(
                                            "auto-sw-{}",
                                            rule.id
                                        )))
                                        .checked(rule.enabled)
                                        .on_click(
                                            cx.listener(move |this, checked: &bool, _, cx| {
                                                if let Some(rt) = cx
                                                    .try_global::<RuntimeGlobal>()
                                                    .map(|g| g.runtime.clone())
                                                {
                                                    let _ = rt.toggle_automation_rule(
                                                        &id_toggle, *checked,
                                                    );
                                                    this.automation_rules = rt
                                                        .list_automation_rules()
                                                        .unwrap_or_default();
                                                    cx.notify();
                                                }
                                            }),
                                        ),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "auto-del-{}",
                                            rule.id
                                        )))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Delete)
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                if let Some(rt) = cx
                                                    .try_global::<RuntimeGlobal>()
                                                    .map(|g| g.runtime.clone())
                                                {
                                                    let _ = rt.delete_automation_rule(&id_del);
                                                    this.automation_rules = rt
                                                        .list_automation_rules()
                                                        .unwrap_or_default();
                                                    cx.notify();
                                                }
                                            }),
                                        ),
                                    ),
                            )
                    }))
                    .into_any_element()
            })
    }

    fn render_mcp_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let clients = [
            ("Antigravity", "sona/clients/antigravity.svg"),
            ("Cursor", "sona/clients/cursor.svg"),
            ("Devin", "sona/clients/devin.svg"),
            ("MCP", "sona/clients/mcp.svg"),
            ("Pi-OMP", "sona/clients/pi-omp.svg"),
        ];
        let mcp_json = r#"{"mcpServers":{"sona":{"command":"sona-mcp"}}}"#;

        v_flex()
            .gap_4()
            .child(
                h_flex()
                    .justify_between()
                    .p_3()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border_subtle)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Enable MCP Agent Bridge"),
                    )
                    .child(
                        Switch::new("mcp-enable-switch")
                            .checked(self.mcp_enabled)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.mcp_enabled = *checked;
                                if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                                    let _ =
                                        rt.runtime.set_app_setting("mcpEnabled", &json!(*checked));
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .children(clients.into_iter().map(|(name, path)| {
                        h_flex()
                            .gap_2()
                            .px_3()
                            .py_2()
                            .rounded(tokens.radius_xs)
                            .bg(tokens.bg_secondary)
                            .border_1()
                            .border_color(tokens.border_subtle)
                            .child(
                                svg()
                                    .path(path)
                                    .size(px(18.0))
                                    .text_color(tokens.text_primary),
                            )
                            .child(div().text_xs().font_weight(FontWeight::MEDIUM).child(name))
                    })),
            )
            .child(
                h_flex()
                    .justify_between()
                    .p_3()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border_subtle)
                    .child(div().text_xs().child(mcp_json))
                    .child(
                        Button::new("mcp-copy-json")
                            .outline()
                            .xsmall()
                            .icon(IconName::Copy)
                            .label(tr("common.copy", "Copy JSON"))
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    mcp_json.to_string(),
                                ));
                            }),
                    ),
            )
    }

    fn render_cli_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let shells = [
            (
                "PowerShell",
                "sona completions powershell | Out-String | Invoke-Expression",
            ),
            ("Bash", "eval \"$(sona completions bash)\""),
            ("Zsh", "eval \"$(sona completions zsh)\""),
            ("Fish", "sona completions fish | source"),
        ];
        v_flex()
            .gap_3()
            .children(shells.into_iter().map(|(shell, cmd)| {
                let cmd_copy = cmd.to_string();
                h_flex()
                    .justify_between()
                    .p_3()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border_subtle)
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(shell),
                            )
                            .child(div().text_xs().text_color(tokens.text_tertiary).child(cmd)),
                    )
                    .child(
                        Button::new(SharedString::from(format!("cli-copy-{shell}")))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Copy)
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(cmd_copy.clone()));
                            }),
                    )
            }))
    }

    fn render_media_server_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        v_flex()
            .gap_4()
            .child(
                v_flex()
                    .p_3()
                    .gap_2()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border_subtle)
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.text_secondary)
                                    .child(
                                        "Add Emby / Jellyfin Server (Unified sona-media-server)",
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        Button::new("ms-type-emby")
                                            .ghost()
                                            .xsmall()
                                            .selected(self.ms_type == "emby")
                                            .label("Emby")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.ms_type = "emby".to_string();
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("ms-type-jellyfin")
                                            .ghost()
                                            .xsmall()
                                            .selected(self.ms_type == "jellyfin")
                                            .label("Jellyfin")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.ms_type = "jellyfin".to_string();
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(160.0))
                                    .child(Input::new(&self.ms_name_input).small()),
                            )
                            .child(div().flex_1().child(Input::new(&self.ms_url_input).small()))
                            .child(
                                div()
                                    .w(px(120.0))
                                    .child(Input::new(&self.ms_user_input).small()),
                            )
                            .child(
                                Button::new("ms-add-btn")
                                    .primary()
                                    .small()
                                    .icon(IconName::Plus)
                                    .label(tr("common.add", "Add"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_media_server(window, cx);
                                    })),
                            ),
                    ),
            )
            .child(if self.media_servers.is_empty() {
                div()
                    .p_4()
                    .text_xs()
                    .text_color(tokens.text_secondary)
                    .child("No Emby or Jellyfin servers configured yet.")
                    .into_any_element()
            } else {
                v_flex()
                    .gap_2()
                    .children(self.media_servers.iter().map(|srv| {
                        let id_rm = srv.id.clone();
                        h_flex()
                            .justify_between()
                            .p_3()
                            .rounded(tokens.radius_sm)
                            .bg(tokens.bg_secondary)
                            .border_1()
                            .border_color(tokens.border_subtle)
                            .child(
                                v_flex()
                                    .gap_1()
                                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(
                                        SharedString::from(format!(
                                            "[{}] {}",
                                            srv.server_type.to_uppercase(),
                                            srv.name
                                        )),
                                    ))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(tokens.text_tertiary)
                                            .child(SharedString::from(srv.url.clone())),
                                    ),
                            )
                            .child(
                                Button::new(SharedString::from(format!("ms-rm-{}", srv.id)))
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Delete)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.media_servers.retain(|s| s.id != id_rm);
                                        this.save_media_servers(cx);
                                        cx.notify();
                                    })),
                            )
                    }))
                    .into_any_element()
            })
    }
    fn tool_status(&self, tool: ToolId, cx: &App) -> (SharedString, ToolStatusTone) {
        let cap_open = cx
            .global::<OverlayManagerGlobal>()
            .caption_state
            .read(cx)
            .is_open;
        match tool {
            ToolId::Subtitles => {
                if cap_open {
                    (SharedString::from("Running"), ToolStatusTone::Active)
                } else {
                    (SharedString::from("Stopped"), ToolStatusTone::Inactive)
                }
            }
            ToolId::VoiceTyping => {
                if self.voice_typing_enabled {
                    (SharedString::from("Ready"), ToolStatusTone::Active)
                } else {
                    (SharedString::from("Disabled"), ToolStatusTone::Inactive)
                }
            }
            ToolId::ApiServer => {
                if self.api_server_enabled {
                    (
                        SharedString::from(format!(":{}", self.api_server_port)),
                        ToolStatusTone::Active,
                    )
                } else {
                    (SharedString::from("Disabled"), ToolStatusTone::Inactive)
                }
            }
            ToolId::Automation => {
                let enabled_count = self.automation_rules.iter().filter(|r| r.enabled).count();
                if enabled_count > 0 {
                    (
                        SharedString::from(format!("Watching · {enabled_count}")),
                        ToolStatusTone::Active,
                    )
                } else {
                    (SharedString::from("Stopped"), ToolStatusTone::Inactive)
                }
            }
            ToolId::Mcp => {
                if self.mcp_enabled {
                    (SharedString::from("Enabled"), ToolStatusTone::Active)
                } else {
                    (SharedString::from("Disabled"), ToolStatusTone::Inactive)
                }
            }
            ToolId::Cli => (SharedString::from("Ready"), ToolStatusTone::Inactive),
            ToolId::MediaServer => {
                if let Some(first) = self.media_servers.first() {
                    (
                        SharedString::from(first.name.clone()),
                        ToolStatusTone::Active,
                    )
                } else {
                    (
                        SharedString::from("Not Connected"),
                        ToolStatusTone::Inactive,
                    )
                }
            }
        }
    }

    fn render_status_badge(
        label: SharedString,
        tone: ToolStatusTone,
        cx: &App,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let (bg, fg) = match tone {
            ToolStatusTone::Active => (tokens.success_bg, tokens.success),
            ToolStatusTone::Inactive => (tokens.bg_tertiary, tokens.text_muted),
        };
        h_flex()
            .px(px(7.0))
            .py(px(2.0))
            .gap(px(5.0))
            .items_center()
            .rounded_full()
            .bg(bg)
            .flex_shrink_0()
            .child(div().size(px(6.0)).rounded_full().bg(fg).flex_shrink_0())
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .child(label),
            )
    }
}

impl Render for ToolsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let active_tool = self.app_state.read(cx).active_tool;

        let sidebar_items: Vec<_> = ToolId::ALL
            .into_iter()
            .map(|tool| {
                let (id, icon, title, desc) = tool_meta(tool);
                let is_active = active_tool == tool;
                let (status_label, status_tone) = self.tool_status(tool, cx);

                h_flex()
                    .id(id)
                    .w_full()
                    .items_start()
                    .gap(px(12.0))
                    .p(px(10.0))
                    .rounded(tokens.radius_md)
                    .border_1()
                    .border_color(if is_active {
                        tokens.border
                    } else {
                        transparent_black()
                    })
                    .bg(if is_active {
                        tokens.bg_elevated
                    } else {
                        transparent_black()
                    })
                    .when(is_active, |this| this.shadow_xs())
                    .when(!is_active, |this| this.hover(|s| s.bg(tokens.bg_tertiary)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.app_state.update(cx, |s, cx| {
                            s.active_tool = tool;
                            cx.notify();
                        });
                    }))
                    .child(
                        div()
                            .size(px(32.0))
                            .rounded(tokens.radius_sm)
                            .bg(if is_active {
                                tokens.bg_active
                            } else {
                                tokens.bg_tertiary
                            })
                            .border_1()
                            .border_color(if is_active {
                                tokens.border_hover
                            } else {
                                transparent_black()
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .child(Icon::new(icon).small().text_color(if is_active {
                                tokens.text_primary
                            } else {
                                tokens.text_secondary
                            })),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(3.0))
                            .child(
                                h_flex()
                                    .w_full()
                                    .justify_between()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(title),
                                    )
                                    .child(Self::render_status_badge(
                                        status_label,
                                        status_tone,
                                        cx,
                                    )),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_xs()
                                    .text_color(tokens.text_muted)
                                    .child(desc),
                            ),
                    )
            })
            .collect();

        let (_, active_icon, active_title, active_desc) = tool_meta(active_tool);
        let (hero_status_label, hero_status_tone) = self.tool_status(active_tool, cx);
        let detail = match active_tool {
            ToolId::Subtitles => self.render_subtitles_panel(cx).into_any_element(),
            ToolId::VoiceTyping => self.render_voice_typing_panel(cx).into_any_element(),
            ToolId::ApiServer => self.render_api_server_panel(cx).into_any_element(),
            ToolId::Automation => self.render_automation_panel(cx).into_any_element(),
            ToolId::Mcp => self.render_mcp_panel(cx).into_any_element(),
            ToolId::Cli => self.render_cli_panel(cx).into_any_element(),
            ToolId::MediaServer => self.render_media_server_panel(cx).into_any_element(),
        };

        h_flex()
            .size_full()
            .items_stretch()
            .bg(tokens.bg_secondary)
            .child(
                v_flex()
                    .id("tools-sidebar-scroll")
                    .w(px(LEFT_PANEL_WIDTH))
                    .flex_shrink_0()
                    .h_full()
                    .overflow_y_scroll()
                    .p(px(12.0))
                    .gap(px(4.0))
                    .bg(tokens.bg_secondary)
                    .children(sidebar_items),
            )
            .child(
                MainWorkspaceStage::new().child(
                    v_flex()
                        .id("tools-detail-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .px(px(44.0))
                        .py(px(32.0))
                        .child(
                            v_flex()
                                .w_full()
                                .max_w(px(860.0))
                                .mx_auto()
                                .child(
                                    h_flex()
                                        .w_full()
                                        .justify_between()
                                        .items_start()
                                        .gap(px(16.0))
                                        .pb(px(24.0))
                                        .mb(px(24.0))
                                        .border_b_1()
                                        .border_color(tokens.border)
                                        .child(
                                            h_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .items_center()
                                                .gap(px(16.0))
                                                .child(
                                                    div()
                                                        .size(px(48.0))
                                                        .rounded(tokens.radius_md)
                                                        .bg(tokens.bg_secondary)
                                                        .border_1()
                                                        .border_color(tokens.border)
                                                        .shadow_xs()
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .flex_shrink_0()
                                                        .child(
                                                            Icon::new(active_icon)
                                                                .size(px(22.0))
                                                                .text_color(tokens.accent_primary),
                                                        ),
                                                )
                                                .child(
                                                    v_flex()
                                                        .gap(px(4.0))
                                                        .child(
                                                            div()
                                                                .text_xl()
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(tokens.text_primary)
                                                                .child(active_title),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_sm()
                                                                .text_color(tokens.text_secondary)
                                                                .child(active_desc),
                                                        ),
                                                ),
                                        )
                                        .child(Self::render_status_badge(
                                            hero_status_label,
                                            hero_status_tone,
                                            cx,
                                        )),
                                )
                                .children(self.status_banner.clone().map(|msg| {
                                    div()
                                        .mb(px(16.0))
                                        .px(px(12.0))
                                        .py(px(8.0))
                                        .rounded(tokens.radius_sm)
                                        .bg(tokens.brand_light)
                                        .border_1()
                                        .border_color(tokens.border)
                                        .text_xs()
                                        .text_color(tokens.brand)
                                        .child(msg)
                                }))
                                .child(detail),
                        ),
                ),
            )
    }
}
