use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, Entity, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px,
};

use crate::components::FloatingIsland;
use crate::i18n::tr;
use crate::runtime::{AppState, ToolId};
use crate::theme::SonaTheme;

fn tool_meta(tool: ToolId) -> (&'static str, IconName, SharedString, SharedString) {
    match tool {
        ToolId::Subtitles => (
            "tool-subtitles",
            IconName::Tv,
            tr("tools.subtitles.title", "Live Subtitles"),
            tr(
                "tools.subtitles.subtitle",
                "Always-on-top bilingual caption window with click-through locking.",
            ),
        ),
        ToolId::VoiceTyping => (
            "tool-voice-typing",
            IconName::Keyboard,
            tr("tools.voice_typing.title", "Voice Typing"),
            tr(
                "tools.voice_typing.subtitle",
                "Global hotkey dictation with non-activating overlay and automatic text injection.",
            ),
        ),
        ToolId::ApiServer => (
            "tool-api-server",
            IconName::Server,
            tr("tools.api_server.title", "HTTP API Server"),
            tr(
                "tools.api_server.subtitle",
                "Local OpenAI-compatible HTTP transcription endpoint.",
            ),
        ),
        ToolId::Automation => (
            "tool-automation",
            IconName::Cpu,
            tr("tools.automation.title", "Automation"),
            tr(
                "tools.automation.subtitle",
                "Folder watch rules and automatic project pipelines.",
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
                "PATH integration and shell completion management.",
            ),
        ),
        ToolId::MediaServer => (
            "tool-media-server",
            IconName::Film,
            tr("tools.media_server.title", "Media Server Subtitles"),
            tr(
                "tools.media_server.subtitle",
                "Unified Emby & Jellyfin library browser, audio extraction, and subtitle upload.",
            ),
        ),
    }
}

/// `Tools` mode: left sidebar of 7 desktop tools paired with the active tool detail panel.
pub fn render_tools_view(
    app_state: &Entity<AppState>,
    _window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let tokens = SonaTheme::global(cx).tokens;
    let active_tool = app_state.read(cx).active_tool;

    let sidebar_buttons = ToolId::ALL.into_iter().map(|tool| {
        let (id, icon, title, _) = tool_meta(tool);
        let state_handle = app_state.clone();
        Button::new(id)
            .ghost()
            .small()
            .w_full()
            .selected(active_tool == tool)
            .icon(icon)
            .label(title)
            .on_click(move |_, _, cx| {
                state_handle.update(cx, |s, cx| {
                    s.active_tool = tool;
                    cx.notify();
                });
            })
    });

    let (_, active_icon, active_title, active_desc) = tool_meta(active_tool);

    h_flex()
        .size_full()
        .items_stretch()
        .gap_3()
        .p_3()
        .bg(tokens.bg_primary)
        .child(
            FloatingIsland::new().with_padding(12.0).child(
                v_flex()
                    .w(px(230.0))
                    .h_full()
                    .gap_1()
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(tokens.text_tertiary)
                            .child(tr("tools.title", "Tools")),
                    )
                    .children(sidebar_buttons),
            ),
        )
        .child(
            v_flex().flex_1().h_full().child(
                FloatingIsland::new().with_padding(24.0).child(
                    h_flex()
                        .gap_3()
                        .mb_3()
                        .child(Icon::new(active_icon).large().text_color(tokens.brand))
                        .child(
                            v_flex()
                                .gap_1()
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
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
                ),
            ),
        )
}
