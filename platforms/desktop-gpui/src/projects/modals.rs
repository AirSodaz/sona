use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Icon, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, FontWeight, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, white,
};
use sona_core::project::{
    ProjectCascadeAction, ProjectCreateInput, ProjectPipelineConfig, ProjectRecord,
    ProjectUpdateInput,
};

use crate::components::sona::{
    SonaButton, SonaModal, SonaModalSize, SonaSwitch, open_flush_dialog,
};
use crate::i18n::tr;
use crate::runtime::RuntimeGlobal;
use crate::theme::{RADIUS_MD, RADIUS_SM, SonaTheme, parse_hex_color};

const COLOR_SWATCHES: [&str; 8] = [
    "#D97757", "#3B82F6", "#10B981", "#8B5CF6", "#F59E0B", "#EC4899", "#06B6D4", "#64748B",
];

type OnProjectsChanged = Box<dyn Fn(&mut Window, &mut App) + 'static>;

pub struct ProjectEditorModalView {
    editing_id: Option<String>,
    name_input: Entity<InputState>,
    desc_input: Entity<InputState>,
    selected_color: String,
    pipeline_enabled: bool,
    auto_polish: bool,
    auto_translate: bool,
    auto_summary: bool,
    error_message: Option<SharedString>,
    on_saved: OnProjectsChanged,
}

impl ProjectEditorModalView {
    pub fn new(
        existing: Option<ProjectRecord>,
        on_saved: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_name = existing
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_default();
        let initial_desc = existing
            .as_ref()
            .map(|p| p.description.clone())
            .unwrap_or_default();
        let selected_color = existing
            .as_ref()
            .and_then(|p| p.color.clone())
            .unwrap_or_else(|| COLOR_SWATCHES[0].to_string());
        let pipeline = existing
            .as_ref()
            .and_then(|p| p.pipeline.clone())
            .unwrap_or_default();

        let name_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder(tr("projects.name_placeholder", "Project name"));
            if !initial_name.is_empty() {
                state.set_value(initial_name, window, cx);
            }
            state
        });
        let desc_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder(tr("projects.desc_placeholder", "Optional description"));
            if !initial_desc.is_empty() {
                state.set_value(initial_desc, window, cx);
            }
            state
        });

        Self {
            editing_id: existing.map(|p| p.id),
            name_input,
            desc_input,
            selected_color,
            pipeline_enabled: pipeline.enabled,
            auto_polish: pipeline.auto_polish,
            auto_translate: pipeline.auto_translate,
            auto_summary: pipeline.auto_summary,
            error_message: None,
            on_saved: Box::new(on_saved),
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.error_message = Some(tr("projects.name_required", "Project name is required."));
            cx.notify();
            return;
        }
        let desc = self.desc_input.read(cx).value().trim().to_string();
        let pipeline = Some(ProjectPipelineConfig {
            enabled: self.pipeline_enabled,
            auto_polish: self.auto_polish,
            auto_translate: self.auto_translate,
            auto_summary: self.auto_summary,
            ..ProjectPipelineConfig::default()
        });

        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
            return;
        };
        let result = if let Some(id) = self.editing_id.as_deref() {
            rt_global
                .runtime
                .update_project(
                    id,
                    ProjectUpdateInput {
                        name: Some(name),
                        description: Some(desc),
                        icon: None,
                        color: Some(self.selected_color.clone()),
                        pipeline,
                    },
                )
                .map(|_| ())
        } else {
            rt_global
                .runtime
                .create_project(ProjectCreateInput {
                    name,
                    description: Some(desc),
                    icon: None,
                    color: Some(self.selected_color.clone()),
                    pipeline,
                })
                .map(|_| ())
        };

        match result {
            Ok(()) => {
                (self.on_saved)(window, cx);
                window.close_dialog(cx);
            }
            Err(err) => {
                self.error_message = Some(SharedString::from(err.to_string()));
                cx.notify();
            }
        }
    }
}

impl Render for ProjectEditorModalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let name_focused = self.name_input.read(cx).focus_handle(cx).is_focused(window);
        let desc_focused = self.desc_input.read(cx).focus_handle(cx).is_focused(window);
        let modal_title = if self.editing_id.is_some() {
            tr("projects.settings", "Project Settings")
        } else {
            tr("projects.new_project", "New Project")
        };

        SonaModal::new("project-editor-modal", SonaModalSize::Md)
            .title(modal_title)
            .body(
                v_flex()
                    .w_full()
                    .gap(px(16.0))
                    .child(
                        v_flex()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child(tr("projects.name", "Name")),
                            )
                            .child(
                                div()
                                    .h(px(36.0))
                                    .px(px(12.0))
                                    .rounded(px(RADIUS_SM))
                                    .bg(if name_focused {
                                        tokens.field_focus_surface
                                    } else {
                                        tokens.bg_elevated
                                    })
                                    .border_1()
                                    .border_color(if name_focused {
                                        tokens.field_focus_border
                                    } else {
                                        tokens.border
                                    })
                                    .when(name_focused, |s| s.shadow(tokens.field_focus_shadow()))
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .flex_1()
                                            .child(Input::new(&self.name_input).appearance(false)),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child(tr("projects.description", "Description")),
                            )
                            .child(
                                div()
                                    .h(px(36.0))
                                    .px(px(12.0))
                                    .rounded(px(RADIUS_SM))
                                    .bg(if desc_focused {
                                        tokens.field_focus_surface
                                    } else {
                                        tokens.bg_elevated
                                    })
                                    .border_1()
                                    .border_color(if desc_focused {
                                        tokens.field_focus_border
                                    } else {
                                        tokens.border
                                    })
                                    .when(desc_focused, |s| s.shadow(tokens.field_focus_shadow()))
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .flex_1()
                                            .child(Input::new(&self.desc_input).appearance(false)),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_primary)
                                    .child(tr("projects.color", "Accent Color")),
                            )
                            .child(h_flex().gap(px(10.0)).items_center().children(
                                COLOR_SWATCHES.into_iter().map(|hex| {
                                    let selected = self.selected_color.eq_ignore_ascii_case(hex);
                                    let swatch_color = parse_hex_color(hex).unwrap_or(tokens.brand);
                                    div()
                                        .id(SharedString::from(format!("proj-color-{hex}")))
                                        .size(px(26.0))
                                        .rounded_full()
                                        .bg(swatch_color)
                                        .border(if selected { px(2.0) } else { px(1.0) })
                                        .border_color(if selected {
                                            tokens.text_primary
                                        } else {
                                            tokens.border
                                        })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                            window.prevent_default();
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.selected_color = hex.to_string();
                                            cx.notify();
                                        }))
                                        .when(selected, |d| {
                                            d.child(
                                                Icon::new(IconName::Check)
                                                    .size(px(13.0))
                                                    .text_color(white()),
                                            )
                                        })
                                }),
                            )),
                    )
                    .child(
                        v_flex()
                            .p(px(14.0))
                            .gap(px(12.0))
                            .rounded(px(RADIUS_MD))
                            .bg(tokens.bg_primary)
                            .border_1()
                            .border_color(tokens.border)
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(tr(
                                                "projects.pipeline",
                                                "Project Auto Pipeline",
                                            )),
                                    )
                                    .child(
                                        SonaSwitch::new(
                                            "proj-pipeline-enabled",
                                            self.pipeline_enabled,
                                        )
                                        .on_change(
                                            cx.listener(|this, checked: &bool, _, cx| {
                                                this.pipeline_enabled = *checked;
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            )
                            .children(self.pipeline_enabled.then(|| {
                                h_flex()
                                    .gap(px(18.0))
                                    .pt(px(8.0))
                                    .border_t_1()
                                    .border_color(tokens.border)
                                    .child(
                                        h_flex()
                                            .gap(px(8.0))
                                            .items_center()
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(tokens.text_secondary)
                                                    .child(tr("options.auto_polish", "Polish")),
                                            )
                                            .child(
                                                SonaSwitch::new(
                                                    "proj-pipeline-polish",
                                                    self.auto_polish,
                                                )
                                                .on_change(cx.listener(
                                                    |this, checked: &bool, _, cx| {
                                                        this.auto_polish = *checked;
                                                        cx.notify();
                                                    },
                                                )),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .gap(px(8.0))
                                            .items_center()
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(tokens.text_secondary)
                                                    .child(tr("options.translation", "Translate")),
                                            )
                                            .child(
                                                SonaSwitch::new(
                                                    "proj-pipeline-translate",
                                                    self.auto_translate,
                                                )
                                                .on_change(cx.listener(
                                                    |this, checked: &bool, _, cx| {
                                                        this.auto_translate = *checked;
                                                        cx.notify();
                                                    },
                                                )),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .gap(px(8.0))
                                            .items_center()
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(tokens.text_secondary)
                                                    .child(tr("summary.title", "Summary")),
                                            )
                                            .child(
                                                SonaSwitch::new(
                                                    "proj-pipeline-summary",
                                                    self.auto_summary,
                                                )
                                                .on_change(cx.listener(
                                                    |this, checked: &bool, _, cx| {
                                                        this.auto_summary = *checked;
                                                        cx.notify();
                                                    },
                                                )),
                                            ),
                                    )
                            })),
                    )
                    .children(self.error_message.clone().map(|err| {
                        div()
                            .text_size(px(12.5))
                            .text_color(tokens.danger)
                            .child(err)
                    })),
            )
            .footer(
                h_flex()
                    .gap(px(8.0))
                    .child(
                        SonaButton::new("proj-modal-cancel")
                            .secondary()
                            .label(tr("common.cancel", "Cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        SonaButton::new("proj-modal-save")
                            .primary()
                            .icon(IconName::Check)
                            .label(tr("common.save", "Save"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save(window, cx);
                            })),
                    ),
            )
    }
}

pub fn open_create_project_dialog(
    on_saved: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| ProjectEditorModalView::new(None, on_saved, window, cx));
    open_flush_dialog(
        SonaModalSize::Md.width(),
        true,
        move |_, _| view.clone().into_any_element(),
        window,
        cx,
    );
}

pub fn open_edit_project_dialog(
    project: ProjectRecord,
    on_saved: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| ProjectEditorModalView::new(Some(project), on_saved, window, cx));
    open_flush_dialog(
        SonaModalSize::Md.width(),
        true,
        move |_, _| view.clone().into_any_element(),
        window,
        cx,
    );
}

pub fn open_delete_project_dialog(
    project: ProjectRecord,
    on_deleted: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let project_id = project.id.clone();
    let project_name = project.name.clone();
    let cb = Rc::new(on_deleted);

    open_flush_dialog(
        SonaModalSize::Md.width(),
        true,
        move |_window, cx| {
            let tokens = SonaTheme::global(cx).tokens;
            let cb_inbox = cb.clone();
            let cb_delete = cb.clone();
            let pid_inbox = project_id.clone();
            let pid_delete = project_id.clone();

            SonaModal::new("delete-project-modal", SonaModalSize::Md)
                .title(tr("projects.delete_project", "Delete Project"))
                .body(
                    div()
                        .text_size(px(14.0))
                        .text_color(tokens.text_secondary)
                        .child(format!(
                            "Choose what happens to transcripts inside \"{project_name}\":"
                        )),
                )
                .footer(
                    h_flex()
                        .gap(px(8.0))
                        .child(
                            SonaButton::new("del-proj-cancel")
                                .ghost()
                                .label(tr("common.cancel", "Cancel"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            SonaButton::new("del-proj-move-inbox")
                                .secondary()
                                .label(tr("projects.move_to_inbox", "Move Items to Inbox"))
                                .on_click(move |_, window, cx| {
                                    if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                                        let _ = rt.runtime.delete_project(
                                            &pid_inbox,
                                            ProjectCascadeAction::MoveToInbox,
                                        );
                                    }
                                    (cb_inbox)(window, cx);
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            SonaButton::new("del-proj-delete-items")
                                .danger()
                                .label(tr("projects.delete_with_items", "Delete Project & Items"))
                                .on_click(move |_, window, cx| {
                                    if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                                        let _ = rt.runtime.delete_project(
                                            &pid_delete,
                                            ProjectCascadeAction::DeleteItems,
                                        );
                                    }
                                    (cb_delete)(window, cx);
                                    window.close_dialog(cx);
                                }),
                        ),
                )
                .into_any_element()
        },
        window,
        cx,
    );
}
