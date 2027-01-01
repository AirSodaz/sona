use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, px,
};
use sona_desktop_runtime::{DesktopDiagnosticsReport, DiagnosticSeverity};

use crate::components::sona::{
    SonaBadgeTone, SonaButton, SonaPanelModal, SonaPanelModalSize, open_flush_dialog,
    sona_status_badge,
};
use crate::i18n::tr;
use crate::runtime::{AppState, RuntimeGlobal};
use crate::settings::{SettingsTab, open_settings_dialog_on_tab};
use crate::theme::{RADIUS_LG, SonaTheme};

pub struct DiagnosticsModalView {
    app_state: Entity<AppState>,
    report: Option<DesktopDiagnosticsReport>,
}

impl DiagnosticsModalView {
    pub fn new(app_state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let report = cx
            .try_global::<RuntimeGlobal>()
            .map(|rt| rt.runtime.collect_diagnostics());
        Self { app_state, report }
    }

    pub fn report(&self) -> Option<&DesktopDiagnosticsReport> {
        self.report.as_ref()
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.report = cx
            .try_global::<RuntimeGlobal>()
            .map(|rt| rt.runtime.collect_diagnostics());
        cx.notify();
    }

    fn parse_tab(id: &str) -> SettingsTab {
        match id {
            "storage" => SettingsTab::Storage,
            "models" => SettingsTab::Models,
            "microphone" => SettingsTab::Microphone,
            "network" => SettingsTab::Network,
            "sync" => SettingsTab::Sync,
            _ => SettingsTab::General,
        }
    }
}

impl Render for DiagnosticsModalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let header_actions = SonaButton::new("diag-refresh")
            .secondary()
            .sm()
            .icon(IconName::RefreshCcw)
            .label(tr("common.refresh", "Refresh"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.refresh(cx);
            }));

        let (meta_value, body) = if let Some(report) = self.report.as_ref() {
            let meta = format!("Platform: {} · Checked: {}", report.platform, report.generated_at);
            let total = report.checks.len();
            let rows: Vec<_> = report
                .checks
                .iter()
                .enumerate()
                .map(|(ix, item)| {
                    let (icon, color, tone, status_txt) = match item.severity {
                        DiagnosticSeverity::Ok => (
                            IconName::CircleCheck,
                            tokens.success,
                            SonaBadgeTone::Ready,
                            tr("common.ready", "Ready"),
                        ),
                        DiagnosticSeverity::Warning => (
                            IconName::TriangleAlert,
                            tokens.warning,
                            SonaBadgeTone::Warning,
                            tr("common.warning", "Warning"),
                        ),
                        DiagnosticSeverity::Error => (
                            IconName::CircleX,
                            tokens.danger,
                            SonaBadgeTone::Missing,
                            tr("common.error", "Error"),
                        ),
                    };
                    let target_tab = item.suggested_settings_tab.as_deref().map(Self::parse_tab);
                    let app_state = self.app_state.clone();
                    let btn_id = SharedString::from(format!("diag-fix-{}", item.id));

                    h_flex()
                        .w_full()
                        .px(px(22.0))
                        .py(px(18.0))
                        .gap(px(16.0))
                        .justify_between()
                        .items_center()
                        .when(ix + 1 < total, |this| {
                            this.border_b_1().border_color(tokens.border)
                        })
                        .child(
                            h_flex()
                                .gap(px(12.0))
                                .items_start()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .pt(px(2.0))
                                        .child(Icon::new(icon).small().text_color(color)),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(3.0))
                                        .child(
                                            h_flex()
                                                .gap(px(8.0))
                                                .items_center()
                                                .child(
                                                    div()
                                                        .text_size(px(14.5))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(tokens.text_primary)
                                                        .child(SharedString::from(
                                                            item.title.clone(),
                                                        )),
                                                )
                                                .child(sona_status_badge(
                                                    status_txt, tone, None, tokens,
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .text_color(tokens.text_muted)
                                                .child(SharedString::from(item.summary.clone())),
                                        ),
                                ),
                        )
                        .children(target_tab.map(|tab| {
                            SonaButton::new(btn_id)
                                .secondary()
                                .sm()
                                .label(tr("settings.title", "Settings"))
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    open_settings_dialog_on_tab(
                                        app_state.clone(),
                                        tab,
                                        window,
                                        cx,
                                    );
                                })
                        }))
                })
                .collect();

            let card = v_flex()
                .w_full()
                .rounded(px(RADIUS_LG))
                .bg(tokens.bg_primary)
                .border_1()
                .border_color(tokens.border)
                .children(rows)
                .into_any_element();
            (meta, card)
        } else {
            (
                "Runtime unavailable".to_string(),
                div()
                    .p(px(24.0))
                    .rounded(px(RADIUS_LG))
                    .bg(tokens.bg_elevated)
                    .border_1()
                    .border_color(tokens.border)
                    .text_size(px(13.5))
                    .text_color(tokens.text_secondary)
                    .child("Runtime unavailable.")
                    .into_any_element(),
            )
        };

        SonaPanelModal::new(
            "diagnostics-panel-modal",
            tr(
                "settings.diagnostics.title",
                "Model & Environment Diagnostics",
            ),
        )
        .size(SonaPanelModalSize::Settings)
        .badge(
            IconName::Activity,
            tr("settings.diagnostics.entry_title", "Diagnostics"),
        )
        .description(tr(
            "settings.diagnostics.entry_description",
            "Open a dedicated diagnostics page for the local transcription path, runtime readiness, and packaged environment checks.",
        ))
        .header_actions(header_actions)
        .meta("Environment", meta_value)
        .on_back(|window, cx| window.close_dialog(cx))
        .child(body)
    }
}

pub fn open_diagnostics_dialog(app_state: Entity<AppState>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| DiagnosticsModalView::new(app_state, cx));
    let (w, _) = SonaPanelModalSize::Settings.dimensions();
    open_flush_dialog(
        w,
        true,
        move |_, _| view.clone().into_any_element(),
        window,
        cx,
    );
}
