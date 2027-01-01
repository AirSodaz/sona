use gpui_kit::assets::IconName;
use gpui_kit::component::chart::{AreaChart, BarChart, PieChart};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, FontWeight, Hsla, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, px,
};
use sona_core::dashboard::models::DashboardSnapshotDomainModel;

use crate::components::sona::{
    SonaButton, SonaPanelModal, SonaPanelModalSize, SonaSegmentedTabItem, SonaSegmentedTabs,
    open_flush_dialog,
};

use crate::i18n::tr;
use crate::runtime::{RuntimeGlobal, TokioRuntimeGlobal};
use crate::theme::SonaTheme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DashboardTab {
    #[default]
    Overview,
    Llm,
    Speakers,
}

#[derive(Clone)]
struct ChartRow {
    label: SharedString,
    value: f64,
    color: Hsla,
}

/// 3-tab analytics Dashboard modal (`Overview` / `LLM Usage` / `Speakers`)
/// powered by `SqliteDashboardService` and `gpui_kit::component::chart`.
pub struct DashboardModalView {
    active_tab: DashboardTab,
    snapshot: Option<DashboardSnapshotDomainModel>,
    loading: bool,
    error: Option<SharedString>,
}

impl DashboardModalView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            active_tab: DashboardTab::Overview,
            snapshot: None,
            loading: true,
            error: None,
        };
        view.reload(cx);
        view
    }

    pub fn active_tab(&self) -> DashboardTab {
        self.active_tab
    }

    pub fn set_active_tab(&mut self, tab: DashboardTab, cx: &mut Context<Self>) {
        self.active_tab = tab;
        cx.notify();
    }

    pub fn set_snapshot(&mut self, snapshot: DashboardSnapshotDomainModel, cx: &mut Context<Self>) {
        self.snapshot = Some(snapshot);
        self.loading = false;
        self.error = None;
        cx.notify();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
            self.loading = false;
            return;
        };
        let runtime = rt_global.runtime.clone();
        self.loading = true;
        self.error = None;

        if let Some(tokio_rt) = cx.try_global::<TokioRuntimeGlobal>() {
            let handle = tokio_rt.handle();
            cx.spawn(async move |this, cx| {
                let res = handle
                    .spawn(async move { runtime.load_dashboard_snapshot(true).await })
                    .await;
                let _ = this.update(cx, |view, cx| {
                    view.loading = false;
                    match res {
                        Ok(Ok(snap)) => {
                            view.snapshot = Some(snap);
                            view.error = None;
                        }
                        Ok(Err(err)) => {
                            view.error = Some(SharedString::from(err.to_string()));
                        }
                        Err(err) => {
                            view.error = Some(SharedString::from(err.to_string()));
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        } else {
            self.loading = false;
        }
    }

    fn kpi_card(
        label: SharedString,
        value: SharedString,
        sublabel: Option<SharedString>,
        cx: &App,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        v_flex()
            .flex_1()
            .p_3()
            .gap_1()
            .rounded(tokens.radius_sm)
            .bg(tokens.bg_secondary)
            .border_1()
            .border_color(tokens.border_subtle)
            .child(
                div()
                    .text_xs()
                    .text_color(tokens.text_secondary)
                    .child(label),
            )
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .text_color(tokens.text_primary)
                    .child(value),
            )
            .children(
                sublabel.map(|sub| div().text_xs().text_color(tokens.text_tertiary).child(sub)),
            )
    }

    fn render_overview_tab(
        &self,
        snap: &DashboardSnapshotDomainModel,
        cx: &App,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let ov = &snap.content.overview;

        let trend_data: Vec<ChartRow> = ov
            .recent_daily_items
            .iter()
            .map(|pt| ChartRow {
                label: SharedString::from(pt.date_label.clone()),
                value: pt.item_count as f64,
                color: tokens.brand,
            })
            .collect();

        let breakdown = vec![
            ChartRow {
                label: tr("projects.recordings", "Recordings"),
                value: ov.recording_count as f64,
                color: tokens.recording,
            },
            ChartRow {
                label: tr("projects.imports", "Imports"),
                value: ov.batch_count as f64,
                color: tokens.brand,
            },
        ];

        v_flex()
            .w_full()
            .gap_4()
            .child(
                h_flex()
                    .gap_3()
                    .child(Self::kpi_card(
                        tr("dashboard.total_items", "Total Items"),
                        SharedString::from(ov.item_count_display.clone()),
                        Some(SharedString::from(format!(
                            "{} projects",
                            ov.project_count_display
                        ))),
                        cx,
                    ))
                    .child(Self::kpi_card(
                        tr("dashboard.total_duration", "Audio Duration"),
                        SharedString::from(ov.total_duration_display.clone()),
                        ov.transcript_character_count_display
                            .as_ref()
                            .map(|c| SharedString::from(format!("{c} chars"))),
                        cx,
                    ))
                    .child(Self::kpi_card(
                        tr("dashboard.recordings", "Recordings"),
                        SharedString::from(ov.recording_count_display.clone()),
                        Some(SharedString::from(format!(
                            "{} batch imports",
                            ov.batch_count_display
                        ))),
                        cx,
                    )),
            )
            .child(
                h_flex()
                    .gap_3()
                    .items_stretch()
                    .child(
                        v_flex()
                            .flex_1()
                            .h(px(220.0))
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
                                    .child(tr("dashboard.daily_activity", "Recent Daily Items")),
                            )
                            .child(
                                div().flex_1().w_full().child(
                                    AreaChart::new(trend_data)
                                        .x(|r| r.label.clone())
                                        .y(|r| r.value)
                                        .stroke(tokens.brand)
                                        .fill(tokens.brand_light),
                                ),
                            ),
                    )
                    .child(
                        v_flex()
                            .w(px(220.0))
                            .h(px(220.0))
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
                                    .child(tr("dashboard.source_mix", "Source Mix")),
                            )
                            .child(
                                div().flex_1().w_full().child(
                                    PieChart::new(breakdown)
                                        .value(|r| r.value as f32)
                                        .color(|r| r.color)
                                        .inner_radius(36.0)
                                        .outer_radius(64.0),
                                ),
                            ),
                    ),
            )
    }

    fn render_llm_tab(&self, snap: &DashboardSnapshotDomainModel, cx: &App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let llm = &snap.llm_usage;

        let provider_rows: Vec<ChartRow> = llm
            .by_provider_top_rows
            .iter()
            .map(|row| ChartRow {
                label: SharedString::from(row.label.clone()),
                value: row.value as f64,
                color: tokens.brand,
            })
            .collect();

        v_flex()
            .w_full()
            .gap_4()
            .child(
                h_flex()
                    .gap_3()
                    .child(Self::kpi_card(
                        tr("dashboard.llm_calls", "LLM Calls"),
                        SharedString::from(llm.totals.call_count_display.clone()),
                        None,
                        cx,
                    ))
                    .child(Self::kpi_card(
                        tr("dashboard.total_tokens", "Total Tokens"),
                        SharedString::from(llm.totals.total_tokens_display.clone()),
                        Some(SharedString::from(format!(
                            "Prompt {} / Out {}",
                            llm.totals.prompt_tokens_display, llm.totals.completion_tokens_display
                        ))),
                        cx,
                    )),
            )
            .child(
                v_flex()
                    .w_full()
                    .h(px(220.0))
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
                            .child(tr("dashboard.tokens_by_provider", "Tokens by Provider")),
                    )
                    .child(if provider_rows.is_empty() {
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(tokens.text_tertiary)
                            .child(tr("dashboard.no_llm_usage", "No LLM usage recorded yet."))
                            .into_any_element()
                    } else {
                        div()
                            .flex_1()
                            .w_full()
                            .child(
                                BarChart::new(provider_rows)
                                    .band(|r| r.label.clone())
                                    .value(|r| r.value)
                                    .fill(move |_, _, _, _| tokens.brand),
                            )
                            .into_any_element()
                    }),
            )
    }

    fn render_speakers_tab(
        &self,
        snap: &DashboardSnapshotDomainModel,
        cx: &App,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let Some(speakers) = snap.content.speakers.as_ref() else {
            return div()
                .p_6()
                .text_xs()
                .text_color(tokens.text_secondary)
                .child(tr(
                    "dashboard.no_speaker_data",
                    "Speaker analytics not loaded.",
                ))
                .into_any_element();
        };

        let rows: Vec<ChartRow> = speakers
            .top_identified_speaker_rows
            .iter()
            .map(|s| ChartRow {
                label: SharedString::from(s.label.clone()),
                value: s.duration_seconds,
                color: tokens.success,
            })
            .collect();

        v_flex()
            .w_full()
            .gap_4()
            .child(
                h_flex()
                    .gap_3()
                    .child(Self::kpi_card(
                        tr("dashboard.identified_speakers", "Identified Speakers"),
                        SharedString::from(speakers.identified_speaker_count_display.clone()),
                        Some(SharedString::from(format!(
                            "{} anonymous slots",
                            speakers.anonymous_speaker_slot_count_display
                        ))),
                        cx,
                    ))
                    .child(Self::kpi_card(
                        tr("dashboard.speaker_coverage", "Duration Coverage"),
                        SharedString::from(speakers.duration_coverage_label.clone()),
                        Some(SharedString::from(
                            speakers.speaker_attributed_duration_display.clone(),
                        )),
                        cx,
                    )),
            )
            .child(
                v_flex()
                    .w_full()
                    .h(px(220.0))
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
                            .child(tr("dashboard.top_speakers", "Top Speakers (seconds)")),
                    )
                    .child(if rows.is_empty() {
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(tokens.text_tertiary)
                            .child(tr(
                                "dashboard.no_identified_speakers",
                                "No speaker profiles attributed yet.",
                            ))
                            .into_any_element()
                    } else {
                        div()
                            .flex_1()
                            .w_full()
                            .child(
                                BarChart::new(rows)
                                    .band(|r| r.label.clone())
                                    .value(|r| r.value)
                                    .fill(move |_, _, _, _| tokens.success),
                            )
                            .into_any_element()
                    }),
            )
            .into_any_element()
    }
}

impl Render for DashboardModalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let tabs = [
            (
                DashboardTab::Overview,
                "dash-tab-overview",
                IconName::ChartPie,
                tr("dashboard.overview", "Overview"),
            ),
            (
                DashboardTab::Llm,
                "dash-tab-llm",
                IconName::Sparkles,
                tr("dashboard.llm", "LLM Usage"),
            ),
            (
                DashboardTab::Speakers,
                "dash-tab-speakers",
                IconName::User,
                tr("dashboard.speakers", "Speakers"),
            ),
        ];

        let body = if self.loading {
            div()
                .p_8()
                .text_xs()
                .text_color(tokens.text_secondary)
                .child(tr("common.loading", "Loading analytics…"))
                .into_any_element()
        } else if let Some(err) = self.error.clone() {
            div()
                .p_4()
                .text_xs()
                .text_color(tokens.danger)
                .child(err)
                .into_any_element()
        } else if let Some(snap) = self.snapshot.as_ref() {
            match self.active_tab {
                DashboardTab::Overview => self.render_overview_tab(snap, cx).into_any_element(),
                DashboardTab::Llm => self.render_llm_tab(snap, cx).into_any_element(),
                DashboardTab::Speakers => self.render_speakers_tab(snap, cx).into_any_element(),
            }
        } else {
            div()
                .p_6()
                .text_xs()
                .text_color(tokens.text_secondary)
                .child(tr("dashboard.empty", "No analytics data available."))
                .into_any_element()
        };

        let header_actions = h_flex()
            .gap(px(10.0))
            .items_center()
            .child(SonaSegmentedTabs::new().items(tabs.into_iter().map(
                |(tab, id, icon, label)| {
                    SonaSegmentedTabItem::new(
                        id,
                        label,
                        self.active_tab == tab,
                        cx.listener(move |this, _, _, cx| {
                            this.set_active_tab(tab, cx);
                        }),
                    )
                    .icon(icon)
                },
            )))
            .child(
                SonaButton::new("dash-refresh")
                    .secondary()
                    .sm()
                    .icon(IconName::RefreshCcw)
                    .label(tr("common.refresh", "Refresh"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reload(cx);
                    })),
            );

        SonaPanelModal::new(
            "dashboard-panel-modal",
            tr("dashboard.title", "Analytics Dashboard"),
        )
        .size(SonaPanelModalSize::Settings)
        .badge(IconName::ChartPie, "Statistics")
        .description("Review transcription activity, LLM usage & costs, and speaker speaking time.")
        .header_actions(header_actions)
        .child(div().flex_1().w_full().min_h(px(440.0)).child(body))
    }
}

pub fn open_dashboard_dialog(window: &mut Window, cx: &mut App) {
    let view = cx.new(DashboardModalView::new);
    let (w, _) = SonaPanelModalSize::Settings.dimensions();
    open_flush_dialog(
        w,
        true,
        move |_, _| view.clone().into_any_element(),
        window,
        cx,
    );
}
