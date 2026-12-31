use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, Entity, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px,
};

use crate::components::FloatingIsland;
use crate::i18n::tr;
use crate::runtime::AppState;
use crate::theme::SonaTheme;
use crate::transcript::render_transcript_workbench;

/// `Projects` mode: left project rail backed by persisted SQLite projects,
/// middle workspace results list, and right transcript workbench.
pub fn render_projects_view(
    app_state: &Entity<AppState>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let tokens = SonaTheme::global(cx).tokens;
    let state = app_state.read(cx);
    let projects = state.projects.clone();
    let active_project_id = state.active_project_id.clone();

    let rail_items = projects.into_iter().map(|project| {
        let project_id = project.id.clone();
        let is_selected = active_project_id.as_deref() == Some(project_id.as_str());
        let state_handle = app_state.clone();
        let label = SharedString::from(project.name.clone());
        let element_id = SharedString::from(format!("project-rail-{}", project.id));

        Button::new(element_id)
            .ghost()
            .small()
            .w_full()
            .selected(is_selected)
            .icon(IconName::Folder)
            .label(label)
            .on_click(move |_, _, cx| {
                let id = project_id.clone();
                state_handle.update(cx, |s, cx| {
                    s.active_project_id = Some(id);
                    cx.notify();
                });
            })
    });

    let all_selected = active_project_id.is_none();
    let state_for_all = app_state.clone();

    h_flex()
        .size_full()
        .items_stretch()
        .gap_3()
        .p_3()
        .bg(tokens.bg_primary)
        .child(
            FloatingIsland::new().with_padding(12.0).child(
                v_flex()
                    .w(px(210.0))
                    .h_full()
                    .gap_1()
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(tokens.text_tertiary)
                            .child(tr("nav.projects", "Projects")),
                    )
                    .child(
                        Button::new("project-rail-all")
                            .ghost()
                            .small()
                            .w_full()
                            .selected(all_selected)
                            .icon(IconName::Layers)
                            .label(tr("projects.all", "All Transcripts"))
                            .on_click(move |_, _, cx| {
                                state_for_all.update(cx, |s, cx| {
                                    s.active_project_id = None;
                                    cx.notify();
                                });
                            }),
                    )
                    .children(rail_items),
            ),
        )
        .child(
            FloatingIsland::new().with_padding(16.0).child(
                v_flex()
                    .w(px(300.0))
                    .h_full()
                    .gap_2()
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(tokens.text_primary)
                                    .child(
                                        app_state
                                            .read(cx)
                                            .active_project_name()
                                            .map(|n| SharedString::from(n.to_string()))
                                            .unwrap_or_else(|| {
                                                tr("projects.all", "All Transcripts")
                                            }),
                                    ),
                            )
                            .child(
                                Icon::new(IconName::Search)
                                    .small()
                                    .text_color(tokens.text_tertiary),
                            ),
                    )
                    .child(div().text_xs().text_color(tokens.text_secondary).child(tr(
                        "projects.empty_hint",
                        "Select or record a transcript to inspect and edit.",
                    ))),
            ),
        )
        .child(
            v_flex()
                .flex_1()
                .h_full()
                .child(render_transcript_workbench(window, cx)),
        )
}
