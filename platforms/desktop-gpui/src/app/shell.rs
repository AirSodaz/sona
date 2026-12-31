use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, TitleBar, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, deferred, div, img, px,
};

use crate::app::actions::{
    OpenSettings, Quit, SwitchModeCreate, SwitchModeProjects, SwitchModeTools, ToggleTheme,
};
use crate::i18n::tr;
use crate::projects::ProjectsView;
use crate::runtime::{AppMode, AppState};
use crate::settings::{SettingsTab, open_settings_dialog, open_settings_dialog_on_tab};
use crate::theme::{
    ResolvedTheme, SonaTheme, ThemePreference, apply_sona_theme, parse_hex_color,
};
use crate::tools::ToolsView;
use crate::transcript::TranscriptWorkbench;
use crate::workspace::CreateWorkspaceView;

/// Main Sona GPUI application shell reproducing the Tauri client's 1:1 visual
/// architecture: seamless `bg_secondary` titlebar & left rail framing a
/// rounded-top-left `bg_primary` main workspace island, 3-column integrated
/// header with centered segmented mode control and project selector dropdown.
pub struct SonaShell {
    app_state: Entity<AppState>,
    workbench: Entity<TranscriptWorkbench>,
    create_workspace: Entity<CreateWorkspaceView>,
    projects_view: Entity<ProjectsView>,
    tools_view: Entity<ToolsView>,
    project_menu_open: bool,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
    #[cfg(feature = "driver")]
    _visual_scene_task: Option<gpui_kit::Task<()>>,
}

impl SonaShell {
    pub fn new(app_state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let workbench = cx.new(|cx| TranscriptWorkbench::new(window, cx));
        let create_workspace =
            cx.new(|cx| CreateWorkspaceView::new(app_state.clone(), workbench.clone(), cx));
        let projects_view =
            cx.new(|cx| ProjectsView::new(app_state.clone(), workbench.clone(), window, cx));
        let tools_view = cx.new(|cx| ToolsView::new(app_state.clone(), window, cx));

        let state_observer = cx.observe(&app_state, |_this, _entity, cx| {
            cx.notify();
        });

        let appearance_observer = cx.observe_window_appearance(window, |this, window, cx| {
            let pref = this.app_state.read(cx).theme_preference;
            if pref == ThemePreference::Auto {
                apply_sona_theme(pref, window.appearance(), cx);
            }
        });

        #[cfg(feature = "driver")]
        let visual_scene_task = crate::app::visual_scenes::attach_visual_scene_driver(window, cx);

        Self {
            app_state,
            workbench,
            create_workspace,
            projects_view,
            tools_view,
            project_menu_open: false,
            focus_handle,
            _subscriptions: vec![state_observer, appearance_observer],
            #[cfg(feature = "driver")]
            _visual_scene_task: visual_scene_task,
        }
    }

    pub fn app_state(&self) -> &Entity<AppState> {
        &self.app_state
    }

    pub fn workbench(&self) -> &Entity<TranscriptWorkbench> {
        &self.workbench
    }

    #[cfg(feature = "driver")]
    pub fn create_workspace(&self) -> &Entity<CreateWorkspaceView> {
        &self.create_workspace
    }

    #[cfg(feature = "driver")]
    pub fn projects_view(&self) -> &Entity<ProjectsView> {
        &self.projects_view
    }

    #[cfg(feature = "driver")]
    pub fn set_project_menu_open(&mut self, open: bool) {
        self.project_menu_open = open;
    }

    fn set_mode(&mut self, mode: AppMode, cx: &mut Context<Self>) {
        self.project_menu_open = false;
        self.app_state.update(cx, |state, cx| {
            if state.mode != mode {
                state.mode = mode;
                cx.notify();
            }
        });
    }

    fn select_active_project(&mut self, project_id: Option<String>, cx: &mut Context<Self>) {
        self.project_menu_open = false;
        self.app_state.update(cx, |state, cx| {
            state.active_project_id = project_id;
            cx.notify();
        });
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let resolved = SonaTheme::global(cx).tokens.resolved;
        let next = match resolved {
            ResolvedTheme::Light => ThemePreference::Dark,
            ResolvedTheme::Dark => ThemePreference::Light,
        };
        apply_sona_theme(next, window.appearance(), cx);
        self.app_state.update(cx, |state, cx| {
            state.theme_preference = next;
            cx.notify();
        });
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.project_menu_open = false;
        open_settings_dialog(self.app_state.clone(), window, cx);
    }

    fn render_project_selector(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let state = self.app_state.read(cx);
        let active_id = state.active_project_id.clone();
        let active_project = active_id
            .as_deref()
            .and_then(|id| state.projects.iter().find(|p| p.id == id));

        let project_label: SharedString = active_project
            .map(|p| SharedString::from(p.name.clone()))
            .unwrap_or_else(|| tr("projects.inbox", "Inbox"));
        let dot_color = active_project
            .and_then(|p| p.color.as_deref())
            .and_then(parse_hex_color)
            .unwrap_or(tokens.brand);
        let projects = state.projects.clone();
        let is_open = self.project_menu_open;

        div()
            .relative()
            .child(
                h_flex()
                    .id("header-project-selector")
                    .h(px(30.0))
                    .max_w(px(196.0))
                    .px(px(10.0))
                    .gap(px(7.0))
                    .items_center()
                    .rounded(tokens.radius_xs)
                    .bg(tokens.bg_elevated)
                    .border_1()
                    .border_color(if is_open {
                        tokens.border_hover
                    } else {
                        tokens.border
                    })
                    .shadow_2xs()
                    .hover(|s| s.bg(tokens.bg_hover).border_color(tokens.border_hover))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.project_menu_open = !this.project_menu_open;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .size(px(8.0))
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
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(tokens.text_primary)
                            .child(project_label),
                    )
                    .child(
                        Icon::new(if is_open {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .xsmall()
                        .text_color(tokens.text_muted),
                    ),
            )
            .children(is_open.then(|| {
                let inbox_active = active_id.is_none();
                deferred(
                    v_flex()
                        .id("project-selector-popover")
                        .occlude()
                        .absolute()
                        .top(px(36.0))
                        .left_0()
                        .w(px(268.0))
                        .p(px(6.0))
                        .gap(px(2.0))
                        .rounded(tokens.radius_md)
                        .bg(tokens.bg_elevated)
                        .border_1()
                        .border_color(tokens.border)
                        .shadow_lg()
                        .child(
                            h_flex()
                                .id("proj-pop-inbox")
                                .w_full()
                                .h(px(32.0))
                                .px_2()
                                .gap_2()
                                .items_center()
                                .rounded(tokens.radius_xs)
                                .bg(if inbox_active {
                                    tokens.bg_secondary
                                } else {
                                    gpui_kit::transparent_black()
                                })
                                .hover(|s| s.bg(tokens.bg_hover))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.select_active_project(None, cx);
                                }))
                                .child(
                                    Icon::new(IconName::Inbox)
                                        .xsmall()
                                        .text_color(tokens.text_secondary),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .text_xs()
                                        .font_weight(if inbox_active {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(tokens.text_primary)
                                        .child(tr("projects.inbox", "Inbox")),
                                )
                                .children(inbox_active.then(|| {
                                    Icon::new(IconName::Check)
                                        .xsmall()
                                        .text_color(tokens.text_primary)
                                })),
                        )
                        .children(projects.into_iter().map(|proj| {
                            let is_sel = active_id.as_deref() == Some(proj.id.as_str());
                            let pid = proj.id.clone();
                            let color = proj
                                .color
                                .as_deref()
                                .and_then(parse_hex_color)
                                .unwrap_or(tokens.brand);
                            h_flex()
                                .id(SharedString::from(format!("proj-pop-{}", proj.id)))
                                .w_full()
                                .h(px(32.0))
                                .px_2()
                                .gap_2()
                                .items_center()
                                .rounded(tokens.radius_xs)
                                .bg(if is_sel {
                                    tokens.bg_secondary
                                } else {
                                    gpui_kit::transparent_black()
                                })
                                .hover(|s| s.bg(tokens.bg_hover))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.select_active_project(Some(pid.clone()), cx);
                                }))
                                .child(div().size(px(8.0)).rounded_full().bg(color).flex_shrink_0())
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .text_xs()
                                        .font_weight(if is_sel {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(tokens.text_primary)
                                        .child(SharedString::from(proj.name)),
                                )
                                .children(is_sel.then(|| {
                                    Icon::new(IconName::Check)
                                        .xsmall()
                                        .text_color(tokens.text_primary)
                                }))
                        }))
                        .child(
                            div()
                                .mt_1()
                                .pt_1()
                                .border_t_1()
                                .border_color(tokens.border_subtle)
                                .child(
                                    h_flex()
                                        .id("proj-pop-manage")
                                        .w_full()
                                        .h(px(28.0))
                                        .px_2()
                                        .gap_2()
                                        .items_center()
                                        .rounded(tokens.radius_xs)
                                        .hover(|s| s.bg(tokens.bg_hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_mode(AppMode::Projects, cx);
                                        }))
                                        .child(
                                            Icon::new(IconName::FolderOpen)
                                                .xsmall()
                                                .text_color(tokens.text_secondary),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(tokens.text_secondary)
                                                .child(tr(
                                                    "projects.manage",
                                                    "Manage Projects",
                                                )),
                                        ),
                                ),
                        ),
                )
                .with_priority(10)
            }))
    }

    fn render_mode_nav(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let current_mode = self.app_state.read(cx).mode;

        let modes = [
            (
                AppMode::Create,
                "nav-mode-create",
                IconName::SquarePen,
                "nav.create",
                "Create",
            ),
            (
                AppMode::Projects,
                "nav-mode-projects",
                IconName::Book,
                "nav.projects",
                "Projects",
            ),
            (
                AppMode::Tools,
                "nav-mode-tools",
                IconName::Wrench,
                "nav.tools",
                "Tools",
            ),
        ];

        h_flex()
            .p(px(3.0))
            .gap(px(4.0))
            .rounded(tokens.radius_md)
            .bg(tokens.bg_tertiary)
            .children(modes.into_iter().map(|(mode, id, icon, key, fallback)| {
                let selected = current_mode == mode;
                h_flex()
                    .id(id)
                    .min_w(px(116.0))
                    .h(px(30.0))
                    .px(px(12.0))
                    .gap(px(7.0))
                    .items_center()
                    .justify_center()
                    .rounded(tokens.radius_sm)
                    .when(selected, |this| {
                        this.bg(tokens.bg_elevated)
                            .shadow_xs()
                            .text_color(tokens.text_primary)
                    })
                    .when(!selected, |this| {
                        this.text_color(tokens.text_muted)
                            .hover(|s| s.text_color(tokens.text_secondary))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_mode(mode, cx);
                    }))
                    .child(Icon::new(icon).small().text_color(if selected {
                        tokens.text_primary
                    } else {
                        tokens.text_muted
                    }))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(if selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .child(tr(key, fallback)),
                    )
            }))
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let state = self.app_state.read(cx);
        let sync_label = state.sync_status_label.clone();
        let sync_dot_color = if sync_label.to_ascii_lowercase().contains("sync") {
            tokens.info
        } else if sync_label.to_ascii_lowercase().contains("error") {
            tokens.danger
        } else if sync_label.to_ascii_lowercase().contains("off")
            || sync_label.to_ascii_lowercase().contains("local")
        {
            tokens.text_muted
        } else {
            tokens.success
        };
        let theme_icon = match tokens.resolved {
            ResolvedTheme::Light => IconName::Moon,
            ResolvedTheme::Dark => IconName::Sun,
        };

        TitleBar::new().h(px(48.0)).child(
            h_flex()
                .w_full()
                .h_full()
                .items_center()
                .pl(px(4.0))
                .pr(px(4.0))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            img("sona/icons/128x128.png")
                                .size(px(28.0))
                                .rounded(px(6.0))
                                .flex_shrink_0(),
                        )
                        .child(self.render_project_selector(cx)),
                )
                .child(self.render_mode_nav(cx))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .justify_end()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            div()
                                .relative()
                                .child(
                                    Button::new("header-sync-pill")
                                        .ghost()
                                        .small()
                                        .icon(IconName::Cloud)
                                        .tooltip(sync_label)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.project_menu_open = false;
                                            open_settings_dialog_on_tab(
                                                this.app_state.clone(),
                                                SettingsTab::Sync,
                                                window,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .top(px(4.0))
                                        .right(px(4.0))
                                        .size(px(7.0))
                                        .rounded_full()
                                        .bg(sync_dot_color),
                                ),
                        )
                        .child(
                            Button::new("header-notifications")
                                .ghost()
                                .small()
                                .icon(IconName::Bell)
                                .tooltip(tr("notifications.title", "Notifications"))
                                .on_click(|_, window, cx| {
                                    window.push_notification(
                                        tr("notifications.empty", "No active notifications"),
                                        cx,
                                    );
                                }),
                        )
                        .child(
                            Button::new("header-theme-toggle")
                                .ghost()
                                .small()
                                .icon(theme_icon)
                                .tooltip(tr("settings.theme", "Toggle Theme"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_theme(window, cx);
                                })),
                        )
                        .child(
                            Button::new("header-settings")
                                .ghost()
                                .small()
                                .icon(IconName::Settings)
                                .tooltip(tr("header.settings", "Settings"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_settings(window, cx);
                                })),
                        )
                        .child(
                            div()
                                .w(px(1.0))
                                .h(px(18.0))
                                .mx(px(4.0))
                                .bg(tokens.border_hover),
                        ),
                ),
        )
    }
}

impl Focusable for SonaShell {
    fn focus_handle(&self, _cx: &gpui_kit::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SonaShell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let mode = self.app_state.read(cx).mode;

        let body = match mode {
            AppMode::Create => self.create_workspace.clone().into_any_element(),
            AppMode::Projects => self.projects_view.clone().into_any_element(),
            AppMode::Tools => self.tools_view.clone().into_any_element(),
        };

        v_flex()
            .id("sona-shell-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(tokens.bg_secondary)
            .text_color(tokens.text_primary)
            .on_action(cx.listener(|_, _: &Quit, _, cx| {
                cx.quit();
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.open_settings(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchModeCreate, _, cx| {
                this.set_mode(AppMode::Create, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchModeProjects, _, cx| {
                this.set_mode(AppMode::Projects, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchModeTools, _, cx| {
                this.set_mode(AppMode::Tools, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| {
                this.toggle_theme(window, cx);
            }))
            .child(self.render_header(cx))
            .child(div().flex_1().min_h_0().w_full().child(body))
    }
}
