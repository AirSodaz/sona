use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Selectable as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, px,
};
use sona_core::project::{
    ProjectCascadeAction, ProjectCreateInput, ProjectPipelineConfig, ProjectRecord,
    ProjectUpdateInput,
};

use crate::i18n::tr;
use crate::runtime::RuntimeGlobal;
use crate::theme::SonaTheme;

const COLOR_SWATCHES: [&str; 6] = [
    "#D97757", "#3B82F6", "#10B981", "#8B5CF6", "#F59E0B", "#EC4899",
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        v_flex()
            .w_full()
            .gap_3()
            .py_2()
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_secondary)
                            .child(tr("projects.name", "Name")),
                    )
                    .child(Input::new(&self.name_input).small()),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_secondary)
                            .child(tr("projects.description", "Description")),
                    )
                    .child(Input::new(&self.desc_input).small()),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_secondary)
                            .child(tr("projects.color", "Accent Color")),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .children(COLOR_SWATCHES.into_iter().map(|hex| {
                                let selected = self.selected_color.eq_ignore_ascii_case(hex);
                                Button::new(SharedString::from(format!("proj-color-{hex}")))
                                    .outline()
                                    .xsmall()
                                    .selected(selected)
                                    .label(hex)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.selected_color = hex.to_string();
                                        cx.notify();
                                    }))
                            })),
                    ),
            )
            .child(
                v_flex()
                    .p_3()
                    .gap_2()
                    .rounded(tokens.radius_xs)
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
                                    .text_color(tokens.text_primary)
                                    .child(tr("projects.pipeline", "Project Auto Pipeline")),
                            )
                            .child(
                                Switch::new("proj-pipeline-enabled")
                                    .checked(self.pipeline_enabled)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.pipeline_enabled = *checked;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .children(self.pipeline_enabled.then(|| {
                        h_flex()
                            .gap_4()
                            .pt_1()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        div().text_xs().child(tr("options.auto_polish", "Polish")),
                                    )
                                    .child(
                                        Switch::new("proj-pipeline-polish")
                                            .checked(self.auto_polish)
                                            .on_click(cx.listener(
                                                |this, checked: &bool, _, cx| {
                                                    this.auto_polish = *checked;
                                                    cx.notify();
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .child(tr("options.translation", "Translate")),
                                    )
                                    .child(
                                        Switch::new("proj-pipeline-translate")
                                            .checked(self.auto_translate)
                                            .on_click(cx.listener(
                                                |this, checked: &bool, _, cx| {
                                                    this.auto_translate = *checked;
                                                    cx.notify();
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(div().text_xs().child(tr("summary.title", "Summary")))
                                    .child(
                                        Switch::new("proj-pipeline-summary")
                                            .checked(self.auto_summary)
                                            .on_click(cx.listener(
                                                |this, checked: &bool, _, cx| {
                                                    this.auto_summary = *checked;
                                                    cx.notify();
                                                },
                                            )),
                                    ),
                            )
                    })),
            )
            .children(
                self.error_message
                    .clone()
                    .map(|err| div().text_xs().text_color(tokens.danger).child(err)),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .pt_2()
                    .child(
                        Button::new("proj-modal-cancel")
                            .ghost()
                            .small()
                            .label(tr("common.cancel", "Cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("proj-modal-save")
                            .primary()
                            .small()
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
    window.open_dialog(cx, move |dialog, _window, _cx| {
        dialog
            .title(tr("projects.new_project", "New Project"))
            .w(px(520.0))
            .child(view.clone())
    });
}

pub fn open_edit_project_dialog(
    project: ProjectRecord,
    on_saved: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| ProjectEditorModalView::new(Some(project), on_saved, window, cx));
    window.open_dialog(cx, move |dialog, _window, _cx| {
        dialog
            .title(tr("projects.settings", "Project Settings"))
            .w(px(520.0))
            .child(view.clone())
    });
}

pub fn open_delete_project_dialog(
    project: ProjectRecord,
    on_deleted: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let project_id = project.id.clone();
    let project_name = project.name.clone();
    let cb = std::rc::Rc::new(on_deleted);
    let cb_inbox = cb.clone();
    let cb_delete = cb;
    let pid_inbox = project_id.clone();
    let pid_delete = project_id;

    window.open_dialog(cx, move |dialog, _window, cx| {
        let tokens = SonaTheme::global(cx).tokens;
        let cb_inbox = cb_inbox.clone();
        let cb_delete = cb_delete.clone();
        let pid_inbox = pid_inbox.clone();
        let pid_delete = pid_delete.clone();

        dialog
            .title(tr("projects.delete_project", "Delete Project"))
            .w(px(460.0))
            .child(
                v_flex()
                    .gap_4()
                    .py_2()
                    .child(
                        div()
                            .text_sm()
                            .text_color(tokens.text_secondary)
                            .child(format!(
                                "Choose what happens to transcripts inside \"{project_name}\":"
                            )),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("del-proj-move-inbox")
                                    .outline()
                                    .small()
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
                                Button::new("del-proj-delete-items")
                                    .danger()
                                    .small()
                                    .label(tr(
                                        "projects.delete_with_items",
                                        "Delete Project & Items",
                                    ))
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
                    ),
            )
    });
}
