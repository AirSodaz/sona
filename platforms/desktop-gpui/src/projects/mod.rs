pub mod dashboard;
pub mod modals;

use std::collections::{HashMap, HashSet};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, px, transparent_black,
};
use sona_core::history::{
    HistoryItemKind, HistoryItemRecord, HistoryWorkspaceDateFilter, HistoryWorkspaceFilterType,
    HistoryWorkspaceItemCounts, HistoryWorkspaceQueryRequest, HistoryWorkspaceScope,
    HistoryWorkspaceSortOrder,
};
use sona_core::project::ProjectRecord;

use crate::components::sona::{SonaDropdownMenu, SonaDropdownOption};
use crate::components::{LEFT_PANEL_WIDTH, MainWorkspaceStage};
use crate::i18n::tr;
use crate::runtime::{AppState, RuntimeGlobal};
use crate::theme::{SonaTheme, parse_hex_color};
use crate::transcript::TranscriptWorkbench;
use dashboard::open_dashboard_dialog;
use modals::{open_create_project_dialog, open_delete_project_dialog, open_edit_project_dialog};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProjectsViewMode {
    #[default]
    List,
    Grid,
    Table,
}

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
            .shadow_md()
            .text_xs()
            .text_color(tokens.text_primary)
            .child(self.0.clone())
    }
}

/// 2-column `Projects` workbench aligned 1:1 with Tauri's `ProjectsView`:
/// - Seamless 350px `bg_secondary` left rail (`All` / `Inbox` / `Trash` scopes,
///   draggable project rows with color dots & item counts, Analytics button);
/// - Rounded-top-left `bg_primary` main archive island featuring scope hero
///   header, search/filter/sort + List/Grid/Table view switcher toolbar, rich
///   elevated history cards, and on-demand full detail `TranscriptWorkbench`.
pub struct ProjectsView {
    app_state: Entity<AppState>,
    workbench: Entity<TranscriptWorkbench>,
    scope: HistoryWorkspaceScope,
    view_mode: ProjectsViewMode,
    opened_history_id: Option<String>,
    opened_history_title: Option<SharedString>,
    search_input: Entity<InputState>,
    search_query: String,
    last_locale: crate::i18n::Locale,
    filter_type: HistoryWorkspaceFilterType,
    sort_order: HistoryWorkspaceSortOrder,
    filter_menu_open: bool,
    page_limit: usize,
    items: Vec<HistoryItemRecord>,
    total_count: usize,
    has_more: bool,
    counts: HistoryWorkspaceItemCounts,
    selected_ids: HashSet<String>,
    #[cfg(feature = "driver")]
    driver_seeded: bool,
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

        let initial_locale = app_state.read(cx).locale;
        let mut view = Self {
            app_state,
            workbench,
            scope: HistoryWorkspaceScope::All,
            view_mode: ProjectsViewMode::List,
            opened_history_id: None,
            opened_history_title: None,
            search_input,
            search_query: String::new(),
            last_locale: initial_locale,
            filter_type: HistoryWorkspaceFilterType::All,
            sort_order: HistoryWorkspaceSortOrder::Newest,
            filter_menu_open: false,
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
            #[cfg(feature = "driver")]
            driver_seeded: false,
            _subscriptions: vec![search_sub, state_sub],
        };
        view.refresh_query(cx);
        view
    }

    pub fn scope(&self) -> &HistoryWorkspaceScope {
        &self.scope
    }

    pub fn view_mode(&self) -> ProjectsViewMode {
        self.view_mode
    }

    pub fn set_view_mode(&mut self, mode: ProjectsViewMode, cx: &mut Context<Self>) {
        self.view_mode = mode;
        cx.notify();
    }

    pub fn items(&self) -> &[HistoryItemRecord] {
        &self.items
    }

    pub fn selected_ids(&self) -> &HashSet<String> {
        &self.selected_ids
    }

    #[cfg(feature = "driver")]
    #[allow(clippy::too_many_arguments)]
    pub fn apply_driver_state(
        &mut self,
        scope: HistoryWorkspaceScope,
        view_mode: ProjectsViewMode,
        items: Vec<HistoryItemRecord>,
        counts: HistoryWorkspaceItemCounts,
        selected_ids: HashSet<String>,
        opened_history: Option<(String, SharedString)>,
        cx: &mut Context<Self>,
    ) {
        self.scope = scope;
        self.view_mode = view_mode;
        self.total_count = items.len();
        self.items = items;
        self.counts = counts;
        self.selected_ids = selected_ids;
        self.has_more = false;
        self.driver_seeded = true;
        if let Some((id, title)) = opened_history {
            self.opened_history_id = Some(id);
            self.opened_history_title = Some(title);
        } else {
            self.opened_history_id = None;
            self.opened_history_title = None;
        }
        cx.notify();
    }

    pub fn set_scope(&mut self, scope: HistoryWorkspaceScope, cx: &mut Context<Self>) {
        self.scope = scope.clone();
        self.opened_history_id = None;
        self.opened_history_title = None;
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

    pub fn open_item(&mut self, history_id: String, title: SharedString, cx: &mut Context<Self>) {
        self.opened_history_id = Some(history_id.clone());
        self.opened_history_title = Some(title.clone());
        self.app_state.update(cx, |s, cx| {
            s.active_history_id = Some(history_id.clone());
            cx.notify();
        });
        self.workbench.update(cx, |wb, cx| {
            wb.load_history_item(&history_id, title, cx);
        });
        cx.notify();
    }

    pub fn close_opened_item(&mut self, cx: &mut Context<Self>) {
        self.opened_history_id = None;
        self.opened_history_title = None;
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
        #[cfg(feature = "driver")]
        if self.driver_seeded {
            return;
        }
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

    #[allow(dead_code)]
    fn cycle_sort(&mut self, cx: &mut Context<Self>) {
        self.sort_order = match self.sort_order {
            HistoryWorkspaceSortOrder::Newest => HistoryWorkspaceSortOrder::Oldest,
            HistoryWorkspaceSortOrder::Oldest => HistoryWorkspaceSortOrder::DurationDesc,
            HistoryWorkspaceSortOrder::DurationDesc => HistoryWorkspaceSortOrder::TitleAsc,
            _ => HistoryWorkspaceSortOrder::Newest,
        };
        self.refresh_query(cx);
    }

    fn render_rail_scope_row(
        &self,
        id: &'static str,
        icon: IconName,
        label: SharedString,
        count: Option<usize>,
        scope: HistoryWorkspaceScope,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let active = self.scope == scope;
        h_flex()
            .id(id)
            .w_full()
            .h(px(36.0))
            .px(px(10.0))
            .gap(px(9.0))
            .items_center()
            .rounded(tokens.radius_md)
            .border_1()
            .border_color(if active {
                tokens.border
            } else {
                transparent_black()
            })
            .bg(if active {
                tokens.bg_elevated
            } else {
                transparent_black()
            })
            .when(active, |this| this.shadow_xs())
            .when(!active, |this| this.hover(|s| s.bg(tokens.bg_hover)))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_scope(scope.clone(), cx);
            }))
            .child(Icon::new(icon).small().text_color(if active {
                tokens.text_primary
            } else {
                tokens.text_secondary
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_sm()
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active {
                        tokens.text_primary
                    } else {
                        tokens.text_secondary
                    })
                    .child(label),
            )
            .children(count.map(|n| {
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.text_muted)
                    .child(n.to_string())
            }))
    }

    fn render_rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let projects: Vec<ProjectRecord> = self.app_state.read(cx).projects.clone();
        let all_count = self.counts.inbox
            + self.counts.by_project_id.values().copied().sum::<usize>();
        let entity_weak = cx.entity().downgrade();
        let weak_create = entity_weak.clone();

        let project_rows: Vec<_> = projects
            .into_iter()
            .map(|proj| {
                let pid = proj.id.clone();
                let pid_click = proj.id.clone();
                let pid_drag = proj.id.clone();
                let pid_drop = proj.id.clone();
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
                let dot_color = proj
                    .color
                    .as_deref()
                    .and_then(parse_hex_color)
                    .unwrap_or(tokens.brand);

                h_flex()
                    .id(SharedString::from(format!("proj-row-{pid}")))
                    .w_full()
                    .h(px(36.0))
                    .px(px(10.0))
                    .gap(px(8.0))
                    .items_center()
                    .rounded(tokens.radius_md)
                    .border_1()
                    .border_color(if is_selected {
                        tokens.border
                    } else {
                        transparent_black()
                    })
                    .bg(if is_selected {
                        tokens.bg_elevated
                    } else {
                        transparent_black()
                    })
                    .when(is_selected, |this| this.shadow_xs())
                    .when(!is_selected, |this| this.hover(|s| s.bg(tokens.bg_hover)))
                    .on_drag(DraggedProject(pid_drag), move |_, _, _, cx| {
                        let label = drag_label.clone();
                        cx.new(|_| DragProjectPreview(label))
                    })
                    .on_drop(cx.listener(move |this, dragged: &DraggedProject, _, cx| {
                        this.reorder_project_before(&dragged.0, &pid_drop, cx);
                    }))
                    .child(
                        h_flex()
                            .id(SharedString::from(format!("proj-nav-{pid}")))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .gap(px(9.0))
                            .items_center()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_scope(
                                    HistoryWorkspaceScope::Project {
                                        project_id: pid_click.clone(),
                                    },
                                    cx,
                                );
                            }))
                            .child(
                                div()
                                    .size(px(9.0))
                                    .rounded_full()
                                    .bg(dot_color)
                                    .flex_shrink_0(),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_sm()
                                    .font_weight(if is_selected {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if is_selected {
                                        tokens.text_primary
                                    } else {
                                        tokens.text_secondary
                                    })
                                    .child(SharedString::from(proj.name)),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(tokens.text_muted)
                            .child(count.to_string()),
                    )
            })
            .collect();

        let _ = (weak_create.clone(),);

        v_flex()
            .w(px(LEFT_PANEL_WIDTH))
            .flex_shrink_0()
            .h_full()
            .bg(tokens.bg_secondary)
            .child(
                v_flex()
                    .px(px(12.0))
                    .pt(px(14.0))
                    .pb(px(10.0))
                    .gap(px(2.0))
                    .border_b_1()
                    .border_color(tokens.border)
                    .child(self.render_rail_scope_row(
                        "scope-all",
                        IconName::List,
                        tr("projects.all_items", "All Items"),
                        Some(all_count),
                        HistoryWorkspaceScope::All,
                        cx,
                    ))
                    .child(self.render_rail_scope_row(
                        "scope-trash",
                        IconName::Trash,
                        tr("projects.trash", "Trash"),
                        Some(self.counts.trash),
                        HistoryWorkspaceScope::Trash,
                        cx,
                    )),
            )
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .px(px(16.0))
                    .pt(px(14.0))
                    .pb(px(8.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_secondary)
                            .child(tr("nav.projects", "PROJECTS").to_uppercase()),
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
                                        let _ = weak
                                            .update(cx, |v, cx| v.reload_projects_and_query(cx));
                                    },
                                    window,
                                    cx,
                                );
                            }),
                    ),
            )
            .child(
                v_flex()
                    .id("projects-rail-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(12.0))
                    .pb(px(12.0))
                    .gap(px(2.0))
                    .child(self.render_rail_scope_row(
                        "scope-inbox",
                        IconName::Inbox,
                        tr("projects.inbox", "Inbox"),
                        Some(self.counts.inbox),
                        HistoryWorkspaceScope::Inbox,
                        cx,
                    ))
                    .children(project_rows.into_iter().map(|r| r.into_any_element())),
            )
    }

    fn render_scope_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let projects = &self.app_state.read(cx).projects;
        let (icon, title, subtitle, accent_dot) = match &self.scope {
            HistoryWorkspaceScope::All => (
                IconName::List,
                tr("projects.all_items", "All Items"),
                tr(
                    "projects.all_desc",
                    "Browse, search, and organize all recorded and imported transcripts.",
                ),
                None,
            ),
            HistoryWorkspaceScope::Inbox => (
                IconName::Inbox,
                tr("projects.inbox", "Inbox"),
                tr(
                    "projects.inbox_desc",
                    "Inbox collects unassigned recordings and imports.",
                ),
                None,
            ),
            HistoryWorkspaceScope::Trash => (
                IconName::Trash,
                tr("projects.trash", "Trash"),
                tr(
                    "projects.trash_desc",
                    "Restore deleted transcripts or permanently purge them.",
                ),
                None,
            ),
            HistoryWorkspaceScope::Project { project_id } => {
                if let Some(p) = projects.iter().find(|p| p.id == *project_id) {
                    let dot = p
                        .color
                        .as_deref()
                        .and_then(parse_hex_color)
                        .unwrap_or(tokens.brand);
                    (
                        IconName::Folder,
                        SharedString::from(p.name.clone()),
                        SharedString::from(if p.description.trim().is_empty() {
                            "Custom project workspace.".to_string()
                        } else {
                            p.description.clone()
                        }),
                        Some(dot),
                    )
                } else {
                    (
                        IconName::Folder,
                        tr("nav.projects", "Project"),
                        SharedString::from(""),
                        None,
                    )
                }
            }
        };

        let total_secs: f64 = self.items.iter().map(|i| i.duration).sum();

        v_flex()
            .w_full()
            .px(px(28.0))
            .pt(px(22.0))
            .pb(px(16.0))
            .gap(px(8.0))
            .border_b_1()
            .border_color(tokens.border)
            .flex_shrink_0()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap(px(16.0))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(if let Some(c) = accent_dot {
                                div()
                                    .size(px(12.0))
                                    .rounded_full()
                                    .bg(c)
                                    .flex_shrink_0()
                                    .into_any_element()
                            } else {
                                Icon::new(icon)
                                    .size(px(20.0))
                                    .text_color(tokens.text_primary)
                                    .into_any_element()
                            })
                            .child(
                                div()
                                    .text_size(px(20.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.text_primary)
                                    .child(title),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(4.0))
                            .children(match &self.scope {
                                HistoryWorkspaceScope::Project { project_id } => {
                                    let proj_opt = self
                                        .app_state
                                        .read(cx)
                                        .projects
                                        .iter()
                                        .find(|p| p.id == *project_id)
                                        .cloned();
                                    let weak = cx.entity().downgrade();
                                    proj_opt.map(|proj| {
                                        let p_edit = proj.clone();
                                        let p_del = proj;
                                        let w_edit = weak.clone();
                                        let w_del = weak;
                                        h_flex()
                                            .gap(px(4.0))
                                            .child(
                                                Button::new("project-scope-edit")
                                                    .ghost()
                                                    .small()
                                                    .icon(IconName::Settings)
                                                    .on_click(move |_, window, cx| {
                                                        let w = w_edit.clone();
                                                        open_edit_project_dialog(
                                                            p_edit.clone(),
                                                            move |_, cx| {
                                                                let _ = w.update(cx, |v, cx| {
                                                                    v.reload_projects_and_query(cx)
                                                                });
                                                            },
                                                            window,
                                                            cx,
                                                        );
                                                    }),
                                            )
                                            .child(
                                                Button::new("project-scope-del")
                                                    .ghost()
                                                    .small()
                                                    .icon(IconName::Trash)
                                                    .on_click(move |_, window, cx| {
                                                        let w = w_del.clone();
                                                        open_delete_project_dialog(
                                                            p_del.clone(),
                                                            move |_, cx| {
                                                                let _ = w.update(cx, |v, cx| {
                                                                    v.set_scope(
                                                                        HistoryWorkspaceScope::All,
                                                                        cx,
                                                                    );
                                                                    v.reload_projects_and_query(cx);
                                                                });
                                                            },
                                                            window,
                                                            cx,
                                                        );
                                                    }),
                                            )
                                    })
                                }
                                _ => None,
                            })
                            .child(
                                Button::new("projects-open-dashboard")
                                    .ghost()
                                    .small()
                                    .icon(IconName::ChartPie)
                                    .tooltip(tr("dashboard.title", "Analytics Dashboard"))
                                    .on_click(|_, window, cx| {
                                        open_dashboard_dialog(window, cx);
                                    }),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(px(13.5))
                    .text_color(tokens.text_secondary)
                    .child(subtitle),
            )
            .child(
                h_flex()
                    .gap(px(8.0))
                    .items_center()
                    .text_size(px(12.0))
                    .text_color(tokens.text_secondary)
                    .child("Items")
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_primary)
                            .child(self.total_count.to_string()),
                    )
                    .child("·")
                    .child("Total duration")
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_primary)
                            .child(format_duration(total_secs)),
                    ),
            )
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;

        let view_buttons = [
            (ProjectsViewMode::List, "view-mode-list", IconName::List, "List view"),
            (
                ProjectsViewMode::Grid,
                "view-mode-grid",
                IconName::LayoutGrid,
                "Grid view",
            ),
            (
                ProjectsViewMode::Table,
                "view-mode-table",
                IconName::Table,
                "Table view",
            ),
        ];

        h_flex()
            .w_full()
            .justify_between()
            .items_center()
            .gap(px(12.0))
            .px(px(28.0))
            .py(px(14.0))
            .flex_shrink_0()
            .child(
                h_flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div().w(px(260.0)).child(
                            Input::new(&self.search_input)
                                .small()
                                .cleanable(true)
                                .prefix(Icon::new(IconName::Search).xsmall()),
                        ),
                    )
                    .child(
                        div()
                            .relative()
                            .child(
                                Button::new("proj-sort-cycle")
                                    .ghost()
                                    .small()
                                    .icon(IconName::SlidersHorizontal)
                                    .tooltip("Filter & Sort")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.filter_menu_open = !this.filter_menu_open;
                                        cx.notify();
                                    })),
                            )
                            .children(self.filter_menu_open.then(|| {
                                let ft = self.filter_type;
                                let so = self.sort_order;
                                SonaDropdownMenu::new("proj-filter-sort-menu", 196.0)
                                    .option(SonaDropdownOption::new(
                                        "flt-opt-all",
                                        tr("common.all", "All Items"),
                                        ft == HistoryWorkspaceFilterType::All,
                                        cx.listener(|this, _, _, cx| {
                                            this.filter_type = HistoryWorkspaceFilterType::All;
                                            this.filter_menu_open = false;
                                            this.refresh_query(cx);
                                        }),
                                    ))
                                    .option(SonaDropdownOption::new(
                                        "flt-opt-rec",
                                        tr("projects.rec", "Recordings"),
                                        ft == HistoryWorkspaceFilterType::Recording,
                                        cx.listener(|this, _, _, cx| {
                                            this.filter_type =
                                                HistoryWorkspaceFilterType::Recording;
                                            this.filter_menu_open = false;
                                            this.refresh_query(cx);
                                        }),
                                    ))
                                    .option(SonaDropdownOption::new(
                                        "flt-opt-batch",
                                        tr("projects.files", "Batch Imports"),
                                        ft == HistoryWorkspaceFilterType::Batch,
                                        cx.listener(|this, _, _, cx| {
                                            this.filter_type = HistoryWorkspaceFilterType::Batch;
                                            this.filter_menu_open = false;
                                            this.refresh_query(cx);
                                        }),
                                    ))
                                    .option(
                                        SonaDropdownOption::new(
                                            "sort-opt-newest",
                                            "Sort: Newest First",
                                            so == HistoryWorkspaceSortOrder::Newest,
                                            cx.listener(|this, _, _, cx| {
                                                this.sort_order =
                                                    HistoryWorkspaceSortOrder::Newest;
                                                this.filter_menu_open = false;
                                                this.refresh_query(cx);
                                            }),
                                        )
                                        .divider_before(true),
                                    )
                                    .option(SonaDropdownOption::new(
                                        "sort-opt-oldest",
                                        "Sort: Oldest First",
                                        so == HistoryWorkspaceSortOrder::Oldest,
                                        cx.listener(|this, _, _, cx| {
                                            this.sort_order = HistoryWorkspaceSortOrder::Oldest;
                                            this.filter_menu_open = false;
                                            this.refresh_query(cx);
                                        }),
                                    ))
                                    .option(SonaDropdownOption::new(
                                        "sort-opt-duration",
                                        "Sort: Longest Duration",
                                        so == HistoryWorkspaceSortOrder::DurationDesc,
                                        cx.listener(|this, _, _, cx| {
                                            this.sort_order =
                                                HistoryWorkspaceSortOrder::DurationDesc;
                                            this.filter_menu_open = false;
                                            this.refresh_query(cx);
                                        }),
                                    ))
                                    .option(SonaDropdownOption::new(
                                        "sort-opt-title",
                                        "Sort: Title A–Z",
                                        so == HistoryWorkspaceSortOrder::TitleAsc,
                                        cx.listener(|this, _, _, cx| {
                                            this.sort_order = HistoryWorkspaceSortOrder::TitleAsc;
                                            this.filter_menu_open = false;
                                            this.refresh_query(cx);
                                        }),
                                    ))
                            })),
                    ),
            )
            .child(
                h_flex()
                    .p(px(3.0))
                    .gap(px(2.0))
                    .rounded(tokens.radius_sm)
                    .bg(tokens.bg_elevated)
                    .border_1()
                    .border_color(tokens.border)
                    .children(view_buttons.into_iter().map(|(mode, id, icon, tip)| {
                        let active = self.view_mode == mode;
                        h_flex()
                            .id(id)
                            .size(px(28.0))
                            .items_center()
                            .justify_center()
                            .rounded(tokens.radius_xs)
                            .when(active, |this| {
                                this.bg(tokens.bg_secondary)
                                    .text_color(tokens.text_primary)
                            })
                            .when(!active, |this| {
                                this.text_color(tokens.text_secondary)
                                    .hover(|s| s.bg(tokens.bg_hover))
                            })
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_view_mode(mode, cx);
                            }))
                            .child(Icon::new(icon).xsmall())
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(tip).build(window, cx)
                            })
                    })),
            )
    }

    fn render_results_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let in_trash = self.scope == HistoryWorkspaceScope::Trash;

        let project_map: HashMap<String, (String, Option<String>)> = self
            .app_state
            .read(cx)
            .projects
            .iter()
            .map(|p| (p.id.clone(), (p.name.clone(), p.color.clone())))
            .collect();

        let selection_bar = (!self.selected_ids.is_empty()).then(|| {
            let sel_count = self.selected_ids.len();
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .px(px(16.0))
                .py(px(8.0))
                .mb(px(12.0))
                .rounded(tokens.radius_md)
                .bg(tokens.bg_elevated)
                .border_1()
                .border_color(tokens.brand)
                .shadow_sm()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tokens.text_primary)
                        .child(format!("{sel_count} selected")),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .children(in_trash.then(|| {
                            Button::new("sel-restore")
                                .outline()
                                .xsmall()
                                .label(tr("projects.restore", "Restore"))
                                .on_click(cx.listener(|this, _, _, cx| this.restore_selected(cx)))
                        }))
                        .children(in_trash.then(|| {
                            Button::new("sel-purge")
                                .danger()
                                .xsmall()
                                .label(tr("projects.purge", "Delete Permanently"))
                                .on_click(cx.listener(|this, _, _, cx| this.purge_selected(cx)))
                        }))
                        .children((!in_trash).then(|| {
                            Button::new("sel-trash")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Trash)
                                .label(tr("projects.trash", "Move to Trash"))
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

        if self.items.is_empty() {
            return v_flex()
                .flex_1()
                .size_full()
                .items_center()
                .justify_center()
                .gap(px(12.0))
                .p(px(32.0))
                .child(
                    div()
                        .size(px(52.0))
                        .rounded(tokens.radius_lg)
                        .bg(tokens.bg_secondary)
                        .border_1()
                        .border_color(tokens.border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(IconName::FolderOpen)
                                .large()
                                .text_color(tokens.text_muted),
                        ),
                )
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tokens.text_primary)
                        .child(tr("projects.empty_title", "No transcripts yet")),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(tokens.text_secondary)
                        .child(tr(
                            "projects.empty_hint",
                            "Record audio or import media in Create to populate this workspace.",
                        )),
                )
                .into_any_element();
        }

        let has_selection = !self.selected_ids.is_empty();
        let content = match self.view_mode {
            ProjectsViewMode::List => v_flex()
                .w_full()
                .gap(px(10.0))
                .children(self.items.iter().map(|item| {
                    let id = item.id.clone();
                    let id_check = item.id.clone();
                    let id_open = item.id.clone();
                    let title = SharedString::from(item.title.clone());
                    let title_open = title.clone();
                    let preview = SharedString::from(item.preview_text.clone());
                    let is_checked = self.selected_ids.contains(&id);
                    let show_checkbox = has_selection || is_checked;
                    let kind_icon = match item.kind {
                        HistoryItemKind::Recording => IconName::Mic,
                        HistoryItemKind::Batch => IconName::FileText,
                    };
                    let project_badge = if matches!(self.scope, HistoryWorkspaceScope::All) {
                        item.project_id.as_ref().and_then(|pid| {
                            project_map.get(pid).map(|(name, color)| {
                                (
                                    SharedString::from(name.clone()),
                                    color
                                        .as_deref()
                                        .and_then(parse_hex_color)
                                        .unwrap_or(tokens.brand),
                                )
                            })
                        })
                    } else {
                        None
                    };

                    h_flex()
                        .id(SharedString::from(format!("proj-hist-{id}")))
                        .w_full()
                        .items_start()
                        .gap(px(12.0))
                        .px(px(16.0))
                        .py(px(12.0))
                        .rounded(tokens.radius_md)
                        .bg(tokens.bg_elevated)
                        .border_1()
                        .border_color(if is_checked {
                            tokens.brand
                        } else {
                            tokens.border
                        })
                        .shadow_2xs()
                        .hover(|s| s.border_color(tokens.border_hover).shadow_sm())
                        .children(show_checkbox.then(|| {
                            div().pt(px(2.0)).child(
                                Checkbox::new(SharedString::from(format!("proj-chk-{id}")))
                                    .checked(is_checked)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_select_item(&id_check, cx);
                                    })),
                            )
                        }))
                        .child(
                            v_flex()
                                .id(SharedString::from(format!("proj-open-{id}")))
                                .flex_1()
                                .min_w_0()
                                .gap(px(6.0))
                                .cursor_pointer()
                                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !in_trash {
                                        this.open_item(id_open.clone(), title_open.clone(), cx);
                                    }
                                }))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .justify_between()
                                        .items_center()
                                        .gap(px(12.0))
                                        .child(
                                            h_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .items_center()
                                                .gap(px(8.0))
                                                .child(
                                                    Icon::new(kind_icon)
                                                        .small()
                                                        .text_color(tokens.text_tertiary),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .text_sm()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(tokens.text_primary)
                                                        .child(title),
                                                ),
                                        )
                                        .children(project_badge.map(|(pname, pcolor)| {
                                            h_flex()
                                                .px(px(8.0))
                                                .py(px(2.0))
                                                .gap(px(5.0))
                                                .items_center()
                                                .rounded_full()
                                                .bg(tokens.bg_secondary)
                                                .border_1()
                                                .border_color(tokens.border)
                                                .child(
                                                    div()
                                                        .size(px(6.0))
                                                        .rounded_full()
                                                        .bg(pcolor),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(tokens.text_secondary)
                                                        .child(pname),
                                                )
                                        })),
                                )
                                .children((!preview.is_empty()).then(|| {
                                    div()
                                        .text_sm()
                                        .text_color(tokens.text_secondary)
                                        .child(preview)
                                }))
                                .child(
                                    h_flex()
                                        .gap(px(14.0))
                                        .items_center()
                                        .text_xs()
                                        .text_color(tokens.text_tertiary)
                                        .child(
                                            h_flex()
                                                .gap(px(4.0))
                                                .items_center()
                                                .child(Icon::new(IconName::Clock).xsmall())
                                                .child(format_duration(item.duration)),
                                        )
                                        .child(div().child(match item.kind {
                                            HistoryItemKind::Recording => "Recording",
                                            HistoryItemKind::Batch => "Media File",
                                        })),
                                ),
                        )
                }))
                .into_any_element(),

            ProjectsViewMode::Grid => h_flex()
                .w_full()
                .flex_wrap()
                .items_stretch()
                .gap(px(14.0))
                .children(self.items.iter().map(|item| {
                    let id = item.id.clone();
                    let id_open = item.id.clone();
                    let title = SharedString::from(item.title.clone());
                    let title_open = title.clone();
                    let preview = SharedString::from(item.preview_text.clone());
                    let kind_icon = match item.kind {
                        HistoryItemKind::Recording => IconName::Mic,
                        HistoryItemKind::Batch => IconName::FileText,
                    };
                    v_flex()
                        .id(SharedString::from(format!("proj-grid-{id}")))
                        .w(px(276.0))
                        .h(px(192.0))
                        .p(px(16.0))
                        .gap(px(8.0))
                        .rounded(tokens.radius_md)
                        .bg(tokens.bg_elevated)
                        .border_1()
                        .border_color(tokens.border)
                        .shadow_2xs()
                        .hover(|s| s.border_color(tokens.border_hover).shadow_sm())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !in_trash {
                                this.open_item(id_open.clone(), title_open.clone(), cx);
                            }
                        }))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    Icon::new(kind_icon)
                                        .small()
                                        .text_color(tokens.text_tertiary),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tokens.text_primary)
                                        .child(title),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .overflow_hidden()
                                .text_xs()
                                .text_color(tokens.text_secondary)
                                .child(if preview.is_empty() {
                                    SharedString::from("No transcript preview yet.")
                                } else {
                                    preview
                                }),
                        )
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .pt(px(8.0))
                                .border_t_1()
                                .border_color(tokens.border_subtle)
                                .text_xs()
                                .text_color(tokens.text_tertiary)
                                .child(format_duration(item.duration))
                                .child(match item.kind {
                                    HistoryItemKind::Recording => "Recording",
                                    HistoryItemKind::Batch => "Media File",
                                }),
                        )
                }))
                .into_any_element(),

            ProjectsViewMode::Table => v_flex()
                .w_full()
                .rounded(tokens.radius_md)
                .bg(tokens.bg_elevated)
                .border_1()
                .border_color(tokens.border)
                .overflow_hidden()
                .child(
                    h_flex()
                        .w_full()
                        .px(px(16.0))
                        .py(px(10.0))
                        .bg(tokens.bg_secondary)
                        .border_b_1()
                        .border_color(tokens.border)
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tokens.text_muted)
                        .child(div().flex_1().child("TITLE"))
                        .child(div().w(px(140.0)).child("PROJECT"))
                        .child(div().w(px(90.0)).child("DURATION"))
                        .child(div().w(px(90.0)).child("TYPE")),
                )
                .children(self.items.iter().map(|item| {
                    let id = item.id.clone();
                    let id_open = item.id.clone();
                    let title = SharedString::from(item.title.clone());
                    let title_open = title.clone();
                    let project_name = item
                        .project_id
                        .as_ref()
                        .and_then(|pid| project_map.get(pid).map(|(n, _)| n.clone()))
                        .unwrap_or_else(|| "Inbox".to_string());
                    h_flex()
                        .id(SharedString::from(format!("proj-tbl-{id}")))
                        .w_full()
                        .px(px(16.0))
                        .py(px(10.0))
                        .items_center()
                        .border_b_1()
                        .border_color(tokens.border_subtle)
                        .hover(|s| s.bg(tokens.bg_subtle))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !in_trash {
                                this.open_item(id_open.clone(), title_open.clone(), cx);
                            }
                        }))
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
                        .child(
                            div()
                                .w(px(140.0))
                                .text_xs()
                                .text_color(tokens.text_secondary)
                                .child(SharedString::from(project_name)),
                        )
                        .child(
                            div()
                                .w(px(90.0))
                                .text_xs()
                                .text_color(tokens.text_tertiary)
                                .child(format_duration(item.duration)),
                        )
                        .child(
                            div()
                                .w(px(90.0))
                                .text_xs()
                                .text_color(tokens.text_tertiary)
                                .child(match item.kind {
                                    HistoryItemKind::Recording => "Recording",
                                    HistoryItemKind::Batch => "File",
                                }),
                        )
                }))
                .into_any_element(),
        };

        v_flex()
            .id("projects-results-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(24.0))
            .py(px(16.0))
            .children(selection_bar)
            .child(content)
            .children(self.has_more.then(|| {
                div().pt(px(14.0)).child(
                    Button::new("proj-load-more")
                        .outline()
                        .small()
                        .w_full()
                        .label(format!(
                            "Load more ({} / {})",
                            self.items.len(),
                            self.total_count
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.page_limit = this.page_limit.saturating_add(50);
                            this.refresh_query(cx);
                        })),
                )
            }))
            .into_any_element()
    }
}

impl Render for ProjectsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let current_locale = self.app_state.read(cx).locale;
        if self.last_locale != current_locale {
            self.last_locale = current_locale;
            let placeholder = tr("projects.search_placeholder", "Search transcripts…");
            self.search_input.update(cx, |input, cx| {
                input.set_placeholder(placeholder, window, cx);
            });
        }

        let main_content = if self.opened_history_id.is_some() {
            v_flex()
                .size_full()
                .child(
                    h_flex()
                        .w_full()
                        .h(px(44.0))
                        .px(px(16.0))
                        .items_center()
                        .gap(px(8.0))
                        .bg(tokens.bg_subtle)
                        .border_b_1()
                        .border_color(tokens.border)
                        .child(
                            Button::new("projects-detail-back")
                                .ghost()
                                .xsmall()
                                .icon(IconName::ArrowLeft)
                                .label(tr("common.back", "Back to Archive"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.close_opened_item(cx);
                                })),
                        ),
                )
                .child(div().flex_1().min_h_0().w_full().child(self.workbench.clone()))
                .into_any_element()
        } else {
            v_flex()
                .size_full()
                .child(self.render_scope_header(cx))
                .child(self.render_toolbar(cx))
                .child(self.render_results_body(cx))
                .into_any_element()
        };

        h_flex()
            .size_full()
            .items_stretch()
            .bg(tokens.bg_secondary)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.filter_menu_open {
                        this.filter_menu_open = false;
                        cx.notify();
                    }
                }),
            )
            .child(self.render_rail(cx))
            .child(MainWorkspaceStage::new().child(main_content))
    }
}

fn format_duration(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let mins = total / 60;
    let secs = total % 60;
    if mins >= 60 {
        let hrs = mins / 60;
        let rem_mins = mins % 60;
        format!("{hrs}h {rem_mins:02}m")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}
