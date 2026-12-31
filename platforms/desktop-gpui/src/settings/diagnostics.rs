use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, px,
};
use sona_desktop_runtime::{DesktopDiagnosticsReport, DiagnosticSeverity};

use crate::i18n::tr;
use crate::runtime::{AppState, RuntimeGlobal};
use crate::settings::{SettingsTab, open_settings_dialog_on_tab};
use crate::theme::SonaTheme;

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
        let Some(report) = self.report.as_ref() else {
            return div()
                .p_6()
                .text_xs()
                .text_color(tokens.text_secondary)
                .child("Runtime unavailable.")
                .into_any_element();
        };

        let rows: Vec<_> = report
            .checks
            .iter()
            .map(|item| {
                let (icon, color) = match item.severity {
                    DiagnosticSeverity::Ok => (IconName::CircleCheck, tokens.success),
                    DiagnosticSeverity::Warning => (IconName::TriangleAlert, tokens.warning),
                    DiagnosticSeverity::Error => (IconName::CircleX, tokens.danger),
                };
                let target_tab = item.suggested_settings_tab.as_deref().map(Self::parse_tab);
                let app_state = self.app_state.clone();
                let btn_id = SharedString::from(format!("diag-fix-{}", item.id));

                h_flex()
                    .justify_between()
                    .gap_3()
                    .p_3()
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_secondary)
                    .border_1()
                    .border_color(tokens.border_subtle)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_start()
                            .flex_1()
                            .child(Icon::new(icon).small().text_color(color))
                            .child(
                                v_flex()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(SharedString::from(item.title.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(tokens.text_secondary)
                                            .child(SharedString::from(item.summary.clone())),
                                    ),
                            ),
                    )
                    .children(target_tab.map(|tab| {
                        Button::new(btn_id)
                            .ghost()
                            .xsmall()
                            .label(tr("common.configure", "Configure"))
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                open_settings_dialog_on_tab(app_state.clone(), tab, window, cx);
                            })
                    }))
            })
            .collect();

        v_flex()
            .w_full()
            .gap_3()
            .py_2()
            .child(
                h_flex()
                    .justify_between()
                    .child(div().text_xs().text_color(tokens.text_tertiary).child(
                        SharedString::from(format!(
                            "Platform: {} · Checked: {}",
                            report.platform, report.generated_at
                        )),
                    ))
                    .child(
                        Button::new("diag-refresh")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Redo)
                            .label(tr("common.refresh", "Refresh"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.refresh(cx);
                            })),
                    ),
            )
            .child(v_flex().gap_2().children(rows))
            .into_any_element()
    }
}

pub fn open_diagnostics_dialog(app_state: Entity<AppState>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| DiagnosticsModalView::new(app_state, cx));
    window.open_dialog(cx, move |dialog, _window, _cx| {
        dialog
            .title(tr("diagnostics.title", "System Diagnostics"))
            .w(px(640.0))
            .child(view.clone())
    });
}
