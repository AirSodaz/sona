pub mod dashboard;
pub mod modals;

use std::collections::HashSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window, div, px,
};
use sona_core::history::{
    HistoryItemKind, HistoryItemRecord, HistoryWorkspaceDateFilter, HistoryWorkspaceFilterType,
    HistoryWorkspaceItemCounts, HistoryWorkspaceQueryRequest, HistoryWorkspaceScope,
    HistoryWorkspaceSortOrder,
};
use sona_core::project::ProjectRecord;

use crate::components::FloatingIsland;
use crate::i18n::tr;
use crate::runtime::{AppState, RuntimeGlobal};
use crate::theme::SonaTheme;
use crate::transcript::TranscriptWorkbench;
use dashboard::open_dashboard_dialog;
use modals::{open_create_project_dialog, open_delete_project_dialog, open_edit_project_dialog};

#[derive(Clone)]
struct DraggedProject(String);

struct DragProjectPreview(SharedString);
impl Render for DragProjectPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        div()
            .px_3()
            .py_1()
            .rounded(tokens.radius_xs)
            .bg(tokens.bg_elevated)
            .border_1()
            .border_color(tokens.brand)
            .text_xs()
            .text_color(tokens.text_primary)
            .child(self.0.clone())
    }
}

/// Full 3-column `Projects` workspace backed by `DesktopRuntime::query_workspace`,
/// project drag-and-drop reordering, CRUD modals, multi-select batch operations,
/// and the 3-tab `DashboardModal`.
pub struct ProjectsView {
    app_state: Entity<AppState>,
    workbench: Entity<TranscriptWorkbench>,
    scope: HistoryWorkspaceScope,
    search_input: Entity<InputState>,
    search_query: String,
    filter_type: HistoryWorkspaceFilterType,
    sort_order: HistoryWorkspaceSortOrder,
    page_limit: usize,
    items: Vec<HistoryItemRecord>,
    total_count: usize,
    has_more: bool,
    counts: HistoryWorkspaceItemCounts,
    selected_ids: HashSet<String>,
    _subscriptions: Vec<Subscription>,
}

impl ProjectsView {
    pub fn new(
        app_state: Entity<AppState>,
        workbench: Entity<TranscriptWorkbench>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("projects.search_placeholder", "Search transcripts…"))
        });

        let search_sub = cx.subscribe(&search_input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.search_query = input.read(cx).value().to_string();
                this.page_limit = 50;
                this.refresh_query(cx);
            }
        });

        let state_sub = cx.observe(&app_state, |this, _, cx| {
            this.refresh_query(cx);
        });

        let mut view = Self {
            app_state,
            workbench,
            scope: HistoryWorkspaceScope::All,
            search_input,
            search_query: String::new(),
            filter_type: HistoryWorkspaceFilterType::All,
            sort_order: HistoryWorkspaceSortOrder::Newest,
            page_limit: 50,
            items: Vec::new(),
            total_count: 0,
            has_more: false,
            counts: HistoryWorkspaceItemCounts {
                inbox: 0,
                trash: 0,
                by_project_id: Default::default(),
            },
            selected_ids: HashSet::new(),
            _subscriptions: vec![search_sub, state_sub],
        };
        view.refresh_query(cx);
        view
    }

    pub fn scope(&self) -> &HistoryWorkspaceScope {
        &self.scope
    }

    pub fn items(&self) -> &[HistoryItemRecord] {
        &self.items
    }

    pub fn selected_ids(&self) -> &HashSet<String> {
        &self.selected_ids
    }

    pub fn set_scope(&mut self, scope: HistoryWorkspaceScope, cx: &mut Context<Self>) {
        self.scope = scope.clone();
        self.selected_ids.clear();
        self.page_limit = 50;
        self.app_state.update(cx, |s, cx| {
            s.active_project_id = match scope {
                HistoryWorkspaceScope::Project { project_id } => Some(project_id),
                _ => None,
            };
            cx.notify();
        });
        self.refresh_query(cx);
    }

    pub fn set_search_query(&mut self, query: impl Into<String>, cx: &mut Context<Self>) {
        self.search_query = query.into();
        self.page_limit = 50;
        self.refresh_query(cx);
    }

    pub fn toggle_select_item(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.selected_ids.remove(id) {
            self.selected_ids.insert(id.to_string());
        }
        cx.notify();
    }

    pub fn reload_projects_and_query(&mut self, cx: &mut Context<Self>) {
        if let Some(runtime) = cx
            .try_global::<RuntimeGlobal>()
            .map(|rt| rt.runtime.clone())
        {
            let projects = runtime.list_projects().ok();
            let history = runtime.list_history_items().ok();
            self.app_state.update(cx, |s, cx| {
                if let Some(projects) = projects {
                    s.projects = projects;
                }
                if let Some(history) = history {
                    s.history_items = history;
                }
                cx.notify();
            });
        }
        self.refresh_query(cx);
    }

    pub fn refresh_query(&mut self, cx: &mut Context<Self>) {
        let Some(rt_global) = cx.try_global::<RuntimeGlobal>() else {
            return;
        };
        let req = HistoryWorkspaceQueryRequest {
            scope: self.scope.clone(),
            query: self.search_query.clone(),
            filter_type: self.filter_type,
            date_filter: HistoryWorkspaceDateFilter::All,
            sort_order: self.sort_order,
            limit: self.page_limit,
            offset: 0,
        };
        match rt_global.runtime.query_workspace(req) {
            Ok(result) => {
                self.items = result.filtered_items;
                self.total_count = result.filtered_item_count;
                self.has_more = result.has_more;
                self.counts = result.item_counts;
                cx.notify();
            }
            Err(err) => {
                log::warn!("[ProjectsView] query_workspace failed: {err}");
            }
        }
    }

    fn reorder_project_before(
        &mut self,
        dragged_id: &str,
        target_id: &str,
        cx: &mut Context<Self>,
    ) {
        if dragged_id == target_id {
            return;
        }
        let mut ids: Vec<String> = self
            .app_state
            .read(cx)
            .projects
            .iter()
            .map(|p| p.id.clone())
            .collect();
        let Some(from_idx) = ids.iter().position(|id| id == dragged_id) else {
            return;
        };
        let item = ids.remove(from_idx);
        let target_idx = ids
            .iter()
            .position(|id| id == target_id)
            .unwrap_or(ids.len());
        ids.insert(target_idx, item);

        if let Some(rt) = cx.try_global::<RuntimeGlobal>()
            && let Ok(reordered) = rt.runtime.reorder_projects(ids)
        {
            self.app_state.update(cx, |s, cx| {
                s.projects = reordered;
                cx.notify();
            });
            cx.notify();
        }
    }

    fn trash_selected(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.selected_ids.drain().collect();
        if ids.is_empty() {
            return;
        }
        if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
            let _ = rt.runtime.trash_history_items(ids);
        }
        self.reload_projects_and_query(cx);
    }

    fn restore_selected(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.selected_ids.drain().collect();
        if ids.is_empty() {
            return;
        }
        if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
            let _ = rt.runtime.restore_history_items(ids);
        }
        self.reload_projects_and_query(cx);
    }

    fn purge_selected(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.selected_ids.drain().collect();
        if ids.is_empty() {
            return;
        }
        if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
            let _ = rt.runtime.purge_history_items(ids);
        }
        self.reload_projects_and_query(cx);
    }

    fn cycle_sort(&mut self, cx: &mut Context<Self>) {
        self.sort_order = match self.sort_order {
            HistoryWorkspaceSortOrder::Newest => HistoryWorkspaceSortOrder::Oldest,
            HistoryWorkspaceSortOrder::Oldest => HistoryWorkspaceSortOrder::DurationDesc,
            HistoryWorkspaceSortOrder::DurationDesc => HistoryWorkspaceSortOrder::TitleAsc,
            _ => HistoryWorkspaceSortOrder::Newest,
        };
        self.refresh_query(cx);
    }

    fn render_rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let projects: Vec<ProjectRecord> = self.app_state.read(cx).projects.clone();
        let entity_weak = cx.entity().downgrade();

        let weak_create = entity_weak.clone();
        let project_rows: Vec<_> = projects
            .into_iter()
            .map(|proj| {
                let pid = proj.id.clone();
                let pid_click = proj.id.clone();
                let pid_drag = proj.id.clone();
                let pid_drop = proj.id.clone();
                let proj_for_edit = proj.clone();
                let proj_for_del = proj.clone();
                let drag_label = SharedString::from(proj.name.clone());
                let count = self
                    .counts
                    .by_project_id
                    .get(&proj.id)
                    .copied()
                    .unwrap_or(0);
                let is_selected = matches!(
                    &self.scope,
                    HistoryWorkspaceScope::Project { project_id } if project_id == &pid
                );
                let weak_edit = entity_weak.clone();
                let weak_del = entity_weak.clone();

                h_flex()
                    .id(SharedString::from(format!("proj-row-{pid}")))
                    .w_full()
                    .gap_1()
                    .items_center()
                    .on_drag(DraggedProject(pid_drag), move |_, _, _, cx| {
                        let label = drag_label.clone();
                        cx.new(|_| DragProjectPreview(label))
                    })
                    .on_drop(cx.listener(move |this, dragged: &DraggedProject, _, cx| {
                        this.reorder_project_before(&dragged.0, &pid_drop, cx);
                    }))
                    .child(
                        Button::new(SharedString::from(format!("proj-nav-{pid}")))
                            .ghost()
                            .xsmall()
                            .flex_1()
                            .selected(is_selected)
                            .icon(IconName::Folder)
                            .label(SharedString::from(if count > 0 {
                                format!("{} ({count})", proj.name)
                            } else {
                                proj.name.clone()
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_scope(
                                    HistoryWorkspaceScope::Project {
                                        project_id: pid_click.clone(),
                                    },
                                    cx,
                                );
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("proj-edit-{pid}")))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Settings)
                            .on_click(move |_, window, cx| {
                                let weak = weak_edit.clone();
                                open_edit_project_dialog(
                                    proj_for_edit.clone(),
                                    move |_, cx| {
                                        let _ = weak
                                            .update(cx, |v, cx| v.reload_projects_and_query(cx));
                                    },
                                    window,
                                    cx,
                                );
                            }),
                    )
                    .child(
                        Button::new(SharedString::from(format!("proj-del-{pid}")))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Delete)
                            .on_click(move |_, window, cx| {
                                let weak = weak_del.clone();
                                open_delete_project_dialog(
                                    proj_for_del.clone(),
                                    move |_, cx| {
                                        let _ = weak.update(cx, |v, cx| {
                                            v.set_scope(HistoryWorkspaceScope::All, cx);
                                            v.reload_projects_and_query(cx);
                                        });
                                    },
                                    window,
                                    cx,
                                );
                            }),
                    )
            })
            .collect();

        v_flex().w(px(236.0)).flex_shrink_0().h_full().child(
            FloatingIsland::new()
                .with_padding(12.0)
                .child(
                    h_flex()
                        .justify_between()
                        .mb_2()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.text_secondary)
                                .child(tr("nav.projects", "Projects")),
                        )
                        .child(
                            Button::new("projects-new-btn")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Plus)
                                .tooltip(tr("projects.new_project", "New Project"))
                                .on_click(move |_, window, cx| {
                                    let weak = weak_create.clone();
                                    open_create_project_dialog(
                                        move |_, cx| {
                                            let _ = weak.update(cx, |v, cx| {
                                                v.reload_projects_and_query(cx)
                                            });
                                        },
                                        window,
                                        cx,
                                    );
                                }),
                        ),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            Button::new("scope-all")
                                .ghost()
                                .small()
                                .w_full()
                                .selected(self.scope == HistoryWorkspaceScope::All)
                                .icon(IconName::FolderOpen)
                                .label(tr("projects.all", "All Projects"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_scope(HistoryWorkspaceScope::All, cx);
                                })),
                        )
                        .child(
                            Button::new("scope-inbox")
                                .ghost()
                                .small()
                                .w_full()
                                .selected(self.scope == HistoryWorkspaceScope::Inbox)
                                .icon(IconName::Inbox)
                                .label(SharedString::from(format!(
                                    "{} ({})",
                                    tr("projects.inbox", "Inbox"),
                                    self.counts.inbox
                                )))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_scope(HistoryWorkspaceScope::Inbox, cx);
                                })),
                        )
                        .children(project_rows)
                        .child(
                            div()
                                .pt_2()
                                .mt_1()
                                .border_t_1()
                                .border_color(tokens.border_subtle)
                                .child(
                                    Button::new("scope-trash")
                                        .ghost()
                                        .small()
                                        .w_full()
                                        .selected(self.scope == HistoryWorkspaceScope::Trash)
                                        .icon(IconName::Delete)
                                        .label(SharedString::from(format!(
                                            "{} ({})",
                                            tr("projects.trash", "Trash"),
                                            self.counts.trash
                                        )))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_scope(HistoryWorkspaceScope::Trash, cx);
                                        })),
                                ),
                        ),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .pt_2()
                        .border_t_1()
                        .border_color(tokens.border_subtle)
                        .child(
                            Button::new("projects-open-dashboard")
                                .outline()
                                .small()
                                .w_full()
                                .icon(IconName::ChartPie)
                                .label(tr("dashboard.title", "Analytics Dashboard"))
                                .on_click(|_, window, cx| {
                                    open_dashboard_dialog(window, cx);
                                }),
                        ),
                ),
        )
    }

    fn render_results_column(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let active_history_id = self.app_state.read(cx).active_history_id.clone();
        let in_trash = self.scope == HistoryWorkspaceScope::Trash;

        let sort_label = match self.sort_order {
            HistoryWorkspaceSortOrder::Newest => "Newest",
            HistoryWorkspaceSortOrder::Oldest => "Oldest",
            HistoryWorkspaceSortOrder::DurationDesc => "Longest",
            HistoryWorkspaceSortOrder::TitleAsc => "A–Z",
            _ => "Sort",
        };

        let selection_bar = (!self.selected_ids.is_empty()).then(|| {
            let sel_count = self.selected_ids.len();
            h_flex()
                .w_full()
                .justify_between()
                .px_2()
                .py_1()
                .mb_2()
                .rounded(tokens.radius_xs)
                .bg(tokens.brand_light)
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tokens.brand)
                        .child(format!("{sel_count} selected")),
                )
                .child(
                    h_flex()
                        .gap_1()
                        .children(in_trash.then(|| {
                            Button::new("sel-restore")
                                .ghost()
                                .xsmall()
                                .label(tr("projects.restore", "Restore"))
                                .on_click(cx.listener(|this, _, _, cx| this.restore_selected(cx)))
                        }))
                        .children(in_trash.then(|| {
                            Button::new("sel-purge")
                                .danger()
                                .xsmall()
                                .label(tr("projects.purge", "Purge"))
                                .on_click(cx.listener(|this, _, _, cx| this.purge_selected(cx)))
                        }))
                        .children((!in_trash).then(|| {
                            Button::new("sel-trash")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Delete)
                                .label(tr("projects.trash", "Trash"))
                                .on_click(cx.listener(|this, _, _, cx| this.trash_selected(cx)))
                        }))
                        .child(
                            Button::new("sel-clear")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Close)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.selected_ids.clear();
                                    cx.notify();
                                })),
                        ),
                )
        });

        let rows = if self.items.is_empty() {
            vec![
                div()
                    .p_4()
                    .text_xs()
                    .text_color(tokens.text_secondary)
                    .child(tr(
                        "projects.empty_hint",
                        "No transcripts match this filter.",
                    ))
                    .into_any_element(),
            ]
        } else {
            self.items
                .iter()
                .map(|item| {
                    let id = item.id.clone();
                    let id_check = item.id.clone();
                    let id_open = item.id.clone();
                    let title = SharedString::from(item.title.clone());
                    let title_open = title.clone();
                    let preview = SharedString::from(item.preview_text.clone());
                    let is_active = active_history_id.as_deref() == Some(id.as_str());
                    let is_checked = self.selected_ids.contains(&id);
                    let kind_icon = match item.kind {
                        HistoryItemKind::Recording => IconName::Mic,
                        HistoryItemKind::Batch => IconName::File,
                    };

                    h_flex()
                        .id(SharedString::from(format!("proj-hist-{id}")))
                        .w_full()
                        .items_start()
                        .gap_2()
                        .p_2()
                        .rounded(tokens.radius_xs)
                        .bg(if is_active {
                            tokens.brand_light
                        } else {
                            tokens.bg_secondary
                        })
                        .border_1()
                        .border_color(if is_active {
                            tokens.brand
                        } else {
                            tokens.border_subtle
                        })
                        .hover(|s| s.bg(tokens.bg_hover))
                        .child(
                            Checkbox::new(SharedString::from(format!("proj-chk-{id}")))
                                .checked(is_checked)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_select_item(&id_check, cx);
                                })),
                        )
                        .child(
                            v_flex()
                                .id(SharedString::from(format!("proj-open-{id}")))
                                .flex_1()
                                .gap_1()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let hid = id_open.clone();
                                    let t = title_open.clone();
                                    this.app_state.update(cx, |s, cx| {
                                        s.active_history_id = Some(hid.clone());
                                        cx.notify();
                                    });
                                    this.workbench.update(cx, |wb, cx| {
                                        wb.load_history_item(&hid, t, cx);
                                    });
                                }))
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .child(
                                            Icon::new(kind_icon)
                                                .xsmall()
                                                .text_color(tokens.text_tertiary),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(tokens.text_primary)
                                                .child(title),
                                        ),
                                )
                                .children((!preview.is_empty()).then(|| {
                                    div()
                                        .text_xs()
                                        .text_color(tokens.text_secondary)
                                        .child(preview)
                                })),
                        )
                        .into_any_element()
                })
                .collect()
        };

        v_flex().w(px(320.0)).flex_shrink_0().h_full().child(
            FloatingIsland::new()
                .with_padding(12.0)
                .child(
                    v_flex()
                        .gap_2()
                        .mb_2()
                        .child(
                            Input::new(&self.search_input)
                                .small()
                                .cleanable(true)
                                .prefix(Icon::new(IconName::Search).xsmall()),
                        )
                        .child(
                            h_flex()
                                .justify_between()
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .child(
                                            Button::new("flt-all")
                                                .ghost()
                                                .xsmall()
                                                .selected(
                                                    self.filter_type
                                                        == HistoryWorkspaceFilterType::All,
                                                )
                                                .label(tr("common.all", "All"))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.filter_type =
                                                        HistoryWorkspaceFilterType::All;
                                                    this.refresh_query(cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("flt-rec")
                                                .ghost()
                                                .xsmall()
                                                .selected(
                                                    self.filter_type
                                                        == HistoryWorkspaceFilterType::Recording,
                                                )
                                                .label(tr("projects.rec", "Rec"))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.filter_type =
                                                        HistoryWorkspaceFilterType::Recording;
                                                    this.refresh_query(cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("flt-batch")
                                                .ghost()
                                                .xsmall()
                                                .selected(
                                                    self.filter_type
                                                        == HistoryWorkspaceFilterType::Batch,
                                                )
                                                .label(tr("projects.files", "Files"))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.filter_type =
                                                        HistoryWorkspaceFilterType::Batch;
                                                    this.refresh_query(cx);
                                                })),
                                        ),
                                )
                                .child(
                                    Button::new("proj-sort-cycle")
                                        .ghost()
                                        .xsmall()
                                        .label(sort_label)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cycle_sort(cx);
                                        })),
                                ),
                        ),
                )
                .child(v_flex().children(selection_bar))
                .child(
                    v_flex()
                        .id("projects-results-scroll")
                        .flex_1()
                        .min_h_0()
                        .gap_2()
                        .overflow_y_scroll()
                        .children(rows)
                        .children(self.has_more.then(|| {
                            Button::new("proj-load-more")
                                .outline()
                                .xsmall()
                                .w_full()
                                .label(format!(
                                    "Load more ({} / {})",
                                    self.items.len(),
                                    self.total_count
                                ))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.page_limit = this.page_limit.saturating_add(50);
                                    this.refresh_query(cx);
                                }))
                        })),
                ),
        )
    }
}

impl Render for ProjectsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        h_flex()
            .size_full()
            .items_stretch()
            .gap_3()
            .p_3()
            .bg(tokens.bg_primary)
            .child(self.render_rail(cx))
            .child(self.render_results_column(cx))
            .child(v_flex().flex_1().h_full().child(self.workbench.clone()))
    }
}
