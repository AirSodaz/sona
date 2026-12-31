use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    Selectable as _, Sizable as _, TitleBar, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::{
    AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Window, div, px, svg,
};

use crate::app::actions::{
    OpenSettings, Quit, SwitchModeCreate, SwitchModeProjects, SwitchModeTools, ToggleTheme,
};
use crate::i18n::tr;
use crate::projects::ProjectsView;
use crate::runtime::{AppMode, AppState};
use crate::settings::{SettingsTab, open_settings_dialog, open_settings_dialog_on_tab};
use crate::theme::{ResolvedTheme, SonaTheme, ThemePreference, apply_sona_theme};
use crate::tools::ToolsView;
use crate::transcript::TranscriptWorkbench;
use crate::workspace::CreateWorkspaceView;

/// Main Sona GPUI application shell reproducing the Tauri client's top-bar
/// 3-mode navigation (`Create` / `Projects` / `Tools`), header pills, and
/// warm floating-island workspace layout.
pub struct SonaShell {
    app_state: Entity<AppState>,
    workbench: Entity<TranscriptWorkbench>,
    create_workspace: Entity<CreateWorkspaceView>,
    projects_view: Entity<ProjectsView>,
    tools_view: Entity<ToolsView>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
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

        Self {
            app_state,
            workbench,
            create_workspace,
            projects_view,
            tools_view,
            focus_handle,
            _subscriptions: vec![state_observer, appearance_observer],
        }
    }

    pub fn app_state(&self) -> &Entity<AppState> {
        &self.app_state
    }

    pub fn workbench(&self) -> &Entity<TranscriptWorkbench> {
        &self.workbench
    }

    fn set_mode(&mut self, mode: AppMode, cx: &mut Context<Self>) {
        self.app_state.update(cx, |state, cx| {
            if state.mode != mode {
                state.mode = mode;
                cx.notify();
            }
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
        open_settings_dialog(self.app_state.clone(), window, cx);
    }

    fn render_mode_nav(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let current_mode = self.app_state.read(cx).mode;

        let modes = [
            (AppMode::Create, "nav-mode-create", "nav.create", "Create"),
            (
                AppMode::Projects,
                "nav-mode-projects",
                "nav.projects",
                "Projects",
            ),
            (AppMode::Tools, "nav-mode-tools", "nav.tools", "Tools"),
        ];

        h_flex()
            .gap_1()
            .p(px(3.0))
            .rounded(tokens.radius_sm)
            .bg(tokens.bg_secondary_soft)
            .border_1()
            .border_color(tokens.border_subtle)
            .children(modes.into_iter().map(|(mode, id, key, fallback)| {
                let selected = current_mode == mode;
                Button::new(id)
                    .ghost()
                    .xsmall()
                    .selected(selected)
                    .label(tr(key, fallback))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_mode(mode, cx);
                    }))
            }))
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let state = self.app_state.read(cx);
        let project_label: SharedString = state
            .active_project_name()
            .map(|name| SharedString::from(name.to_string()))
            .unwrap_or_else(|| tr("projects.all", "All Projects"));
        let sync_label = state.sync_status_label.clone();
        let theme_icon = match tokens.resolved {
            ResolvedTheme::Light => IconName::Moon,
            ResolvedTheme::Dark => IconName::Sun,
        };

        TitleBar::new().child(
            h_flex()
                .w_full()
                .justify_between()
                .pr_2()
                .child(
                    h_flex()
                        .gap_2()
                        .child(svg().path("sona/sona.svg").size(px(20.0)).flex_shrink_0())
                        .child(
                            Button::new("header-project-selector")
                                .ghost()
                                .xsmall()
                                .label(project_label)
                                .icon(IconName::ChevronDown)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_mode(AppMode::Projects, cx);
                                })),
                        ),
                )
                .child(self.render_mode_nav(cx))
                .child(
                    h_flex()
                        .gap_1()
                        .child(
                            Button::new("header-sync-pill")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Cloud)
                                .label(sync_label)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    open_settings_dialog_on_tab(
                                        this.app_state.clone(),
                                        SettingsTab::Sync,
                                        window,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("header-notifications")
                                .ghost()
                                .xsmall()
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
                                .xsmall()
                                .icon(theme_icon)
                                .tooltip(tr("settings.theme", "Toggle Theme"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_theme(window, cx);
                                })),
                        )
                        .child(
                            Button::new("header-settings")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Settings)
                                .tooltip(tr("header.settings", "Settings"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_settings(window, cx);
                                })),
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
            .bg(tokens.bg_primary)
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
