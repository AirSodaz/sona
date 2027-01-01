use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, FocusHandle, Focusable, FontWeight, Global,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
    WindowControlArea, deferred, div, img, px, rgb, white,
};
use sona_desktop_runtime::network::extract_network_settings_from_config;

use crate::app::actions::{
    CheckForUpdates, FindInTranscript, OpenSettings, Quit, ReplaceInTranscript, SwitchModeCreate,
    SwitchModeProjects, SwitchModeTools, ToggleTheme,
};
use crate::components::sona::{SonaButton, SonaModalShell, SonaSelectTrigger};
use crate::i18n::tr;
use crate::overlays::{OverlayManagerGlobal, close_caption_window, open_caption_window};
use crate::platform::icon::restore_window_from_tray;
use crate::platform::tray::{SystemTrayGlobal, TrayCommand};
use crate::platform::updater::{
    AvailableUpdate, UpdateCheckOutcome, UpdaterUiState, check_for_updates,
    download_and_verify_update, launch_verified_installer,
};
use crate::projects::ProjectsView;
use crate::projects::modals::open_create_project_dialog;
use crate::runtime::{AppMode, AppState, RuntimeGlobal, TokioRuntimeGlobal};
use crate::settings::release_notes::open_release_notes_dialog;
use crate::settings::{SettingsTab, SettingsView};

/// Shared global flag distinguishing an explicit Quit (Tray Quit / Ctrl+Q) from
/// a normal window Close button click when Minimize-to-Tray is enabled.
#[derive(Clone, Default)]
pub struct ForceQuitFlag(pub Arc<AtomicBool>);

impl Global for ForceQuitFlag {}

impl ForceQuitFlag {
    pub fn mark_quit(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_quit_requested(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}
use crate::theme::{
    FONT_SIZE_MD, FONT_SIZE_SM, FONT_SIZE_XS, RADIUS_LG, RADIUS_MD, RADIUS_SM, SHADOW_XL,
    SonaTheme, ThemePreference, apply_sona_theme, box_shadows, parse_hex_color,
};
use crate::tools::ToolsView;
use crate::transcript::TranscriptWorkbench;
use crate::workspace::CreateWorkspaceView;

/// Main Sona GPUI application shell aligned pixel-for-pixel with Tauri's
/// `.app-header` + `.app-shell` architecture:
/// - Seamless 48px `bg_secondary` integrated titlebar with absolutely centered
///   376×36px mode switcher (`x = 460` @ 1280px), Inbox/Project selector
///   (`x = 52`), and right-aligned 32×32px Sync / Notifications / Settings
///   triggers separated from Windows window controls by a 1×18px hairline.
/// - Native Message Center popover, First-Run Guide overlay, and Error Dialog.
pub struct SonaShell {
    app_state: Entity<AppState>,
    workbench: Entity<TranscriptWorkbench>,
    create_workspace: Entity<CreateWorkspaceView>,
    projects_view: Entity<ProjectsView>,
    tools_view: Entity<ToolsView>,
    project_menu_open: bool,
    project_search_input: Entity<InputState>,
    project_search_query: String,
    notifications_open: bool,
    first_run_open: bool,
    error_dialog: Option<(SharedString, SharedString)>,
    settings_overlay: Option<Entity<SettingsView>>,
    updater_state: UpdaterUiState,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
    _tray_task: Option<Task<()>>,
    _updater_task: Option<Task<()>>,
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
        let project_search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("projects.search_projects", "Search projects…"))
        });
        let project_search_sub = cx.subscribe_in(
            &project_search_input,
            window,
            |this, state, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.project_search_query = state.read(cx).value().to_string();
                    cx.notify();
                }
            },
        );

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
            project_search_input,
            project_search_query: String::new(),
            notifications_open: false,
            first_run_open: false,
            error_dialog: None,
            settings_overlay: None,
            updater_state: UpdaterUiState::Idle,
            focus_handle,
            _subscriptions: vec![state_observer, appearance_observer, project_search_sub],
            _tray_task: None,
            _updater_task: None,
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

    pub fn is_settings_open(&self) -> bool {
        self.settings_overlay.is_some()
    }

    pub fn is_project_menu_open(&self) -> bool {
        self.project_menu_open
    }

    pub fn is_notifications_open(&self) -> bool {
        self.notifications_open
    }

    pub fn updater_state(&self) -> &UpdaterUiState {
        &self.updater_state
    }

    /// Attaches the native OS system-tray event channel so clicks on the tray
    /// icon or menu items wake the main window and dispatch directly into Sona.
    pub fn attach_tray_receiver(
        &mut self,
        rx: async_channel::Receiver<TrayCommand>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(cmd) = rx.recv().await {
                let _ = this.update_in(cx, |shell, window, cx| match cmd {
                    TrayCommand::ShowMainWindow => {
                        restore_window_from_tray(window);
                    }
                    TrayCommand::StopRecording => {
                        if let Some(rt) = cx.try_global::<RuntimeGlobal>() {
                            let _ = rt.runtime.capture().stop();
                        }
                        if let Some(tray) = cx.try_global::<SystemTrayGlobal>() {
                            let cap_open = cx
                                .try_global::<OverlayManagerGlobal>()
                                .is_some_and(|g| g.caption_state.read(cx).is_open);
                            tray.sync_state(false, cap_open);
                        }
                        cx.notify();
                    }
                    TrayCommand::ToggleCaption => {
                        let is_open = cx
                            .try_global::<OverlayManagerGlobal>()
                            .is_some_and(|g| g.caption_state.read(cx).is_open);
                        if is_open {
                            close_caption_window(cx);
                        } else {
                            open_caption_window(cx);
                        }
                        if let Some(tray) = cx.try_global::<SystemTrayGlobal>() {
                            tray.sync_state(false, !is_open);
                        }
                        cx.notify();
                    }
                    TrayCommand::OpenSettings => {
                        restore_window_from_tray(window);
                        shell.open_settings(window, cx);
                    }
                    TrayCommand::CheckForUpdates => {
                        restore_window_from_tray(window);
                        shell.trigger_update_check(cx);
                    }
                    TrayCommand::Quit => {
                        if let Some(flag) = cx.try_global::<ForceQuitFlag>() {
                            flag.mark_quit();
                        }
                        cx.quit();
                    }
                });
            }
        });
        self._tray_task = Some(task);
    }

    pub fn trigger_update_check(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.updater_state,
            UpdaterUiState::Checking | UpdaterUiState::Downloading { .. }
        ) {
            return;
        }
        self.updater_state = UpdaterUiState::Checking;
        cx.notify();

        let proxy = cx.try_global::<RuntimeGlobal>().map(|rt| {
            let cfg = rt.runtime.load_app_config().ok().flatten();
            let (proxy_cfg, _, _) = extract_network_settings_from_config(cfg.as_ref());
            proxy_cfg
        });
        let Some(tokio_rt) = cx.try_global::<TokioRuntimeGlobal>() else {
            self.updater_state =
                UpdaterUiState::Error("Background runtime unavailable.".to_string());
            cx.notify();
            return;
        };
        let handle = tokio_rt.handle();

        self._updater_task = Some(cx.spawn(async move |this, cx| {
            let outcome = handle
                .spawn(async move { check_for_updates(None, proxy.as_ref()).await })
                .await;
            let _ = this.update(cx, |shell, cx| {
                shell.updater_state = match outcome {
                    Ok(Ok(UpdateCheckOutcome::UpToDate { .. })) => UpdaterUiState::UpToDate,
                    Ok(Ok(UpdateCheckOutcome::UpdateAvailable(update))) => {
                        UpdaterUiState::Available(update)
                    }
                    Ok(Err(err)) => UpdaterUiState::Error(err),
                    Err(join_err) => UpdaterUiState::Error(join_err.to_string()),
                };
                cx.notify();
            });
        }));
    }

    fn start_update_download(&mut self, update: AvailableUpdate, cx: &mut Context<Self>) {
        self.updater_state = UpdaterUiState::Downloading {
            update: update.clone(),
            progress_pct: 0,
        };
        cx.notify();

        let proxy = cx.try_global::<RuntimeGlobal>().map(|rt| {
            let cfg = rt.runtime.load_app_config().ok().flatten();
            let (proxy_cfg, _, _) = extract_network_settings_from_config(cfg.as_ref());
            proxy_cfg
        });
        let Some(tokio_rt) = cx.try_global::<TokioRuntimeGlobal>() else {
            self.updater_state =
                UpdaterUiState::Error("Background runtime unavailable.".to_string());
            cx.notify();
            return;
        };
        let handle = tokio_rt.handle();
        let (prog_tx, prog_rx) = async_channel::unbounded::<u8>();

        let update_for_dl = update.clone();
        self._updater_task = Some(cx.spawn(async move |this, cx| {
            let dl_join = handle.spawn(async move {
                download_and_verify_update(&update_for_dl, proxy.as_ref(), |pct| {
                    let _ = prog_tx.try_send(pct);
                })
                .await
            });

            while let Ok(pct) = prog_rx.recv().await {
                let _ = this.update(cx, |shell, cx| {
                    if let UpdaterUiState::Downloading { progress_pct, .. } =
                        &mut shell.updater_state
                    {
                        *progress_pct = pct;
                        cx.notify();
                    }
                });
            }

            let res = dl_join.await;
            let _ = this.update(cx, |shell, cx| {
                shell.updater_state = match res {
                    Ok(Ok(path)) => UpdaterUiState::ReadyToInstall {
                        update,
                        installer_path: path,
                    },
                    Ok(Err(err)) => UpdaterUiState::Error(err),
                    Err(join_err) => UpdaterUiState::Error(join_err.to_string()),
                };
                cx.notify();
            });
        }));
    }

    fn render_update_notification_card(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        if matches!(self.updater_state, UpdaterUiState::Idle) {
            return None;
        }
        let tokens = SonaTheme::global(cx).tokens;

        let (title, body, progress, actions): (
            SharedString,
            SharedString,
            Option<f32>,
            Vec<gpui_kit::AnyElement>,
        ) = match &self.updater_state {
            UpdaterUiState::Idle => return None,
            UpdaterUiState::Checking => (
                tr("update.checking_title", "Checking for Updates…"),
                tr(
                    "update.checking_body",
                    "Connecting to GitHub Releases to check for a newer version of Sona.",
                ),
                None,
                vec![],
            ),
            UpdaterUiState::UpToDate => (
                tr("update.up_to_date_title", "You're up to date"),
                SharedString::from(format!(
                    "Sona v{} is already the latest version.",
                    env!("CARGO_PKG_VERSION")
                )),
                None,
                vec![
                    SonaButton::new("update-ok-btn")
                        .secondary()
                        .sm()
                        .label(tr("common.ok", "OK"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.updater_state = UpdaterUiState::Idle;
                            cx.notify();
                        }))
                        .into_any_element(),
                ],
            ),
            UpdaterUiState::Available(update) => {
                let u_dl = update.clone();
                let ver = SharedString::from(update.new_version.clone());
                let channel = self.app_state.read(cx).build_channel.clone();
                (
                    SharedString::from(format!("Update Available · v{}", update.new_version)),
                    SharedString::from(if update.notes.trim().is_empty() {
                        format!(
                            "A new version of Sona (v{}) is ready to download and verify.",
                            update.new_version
                        )
                    } else {
                        update.notes.lines().take(3).collect::<Vec<_>>().join(" ")
                    }),
                    None,
                    vec![
                        SonaButton::new("update-notes-btn")
                            .ghost()
                            .sm()
                            .label(tr("release_notes.title", "Release Notes"))
                            .on_click(move |_, window, cx| {
                                open_release_notes_dialog(ver.clone(), channel.clone(), window, cx);
                            })
                            .into_any_element(),
                        SonaButton::new("update-later-btn")
                            .secondary()
                            .sm()
                            .label(tr("common.later", "Later"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.updater_state = UpdaterUiState::Idle;
                                cx.notify();
                            }))
                            .into_any_element(),
                        SonaButton::new("update-download-btn")
                            .primary()
                            .sm()
                            .icon(IconName::Download)
                            .label(tr("update.download_install", "Download & Verify"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.start_update_download(u_dl.clone(), cx);
                            }))
                            .into_any_element(),
                    ],
                )
            }
            UpdaterUiState::Downloading {
                update,
                progress_pct,
            } => (
                SharedString::from(format!("Downloading v{}…", update.new_version)),
                SharedString::from(format!(
                    "Downloading release package and verifying Minisign signature ({progress_pct}%)…"
                )),
                Some(*progress_pct as f32),
                vec![],
            ),
            UpdaterUiState::ReadyToInstall {
                update,
                installer_path,
            } => {
                let path_install = installer_path.clone();
                (
                    SharedString::from(format!("v{} Verified & Ready", update.new_version)),
                    SharedString::from(
                        "Minisign signature verified. Launch the installer to complete the update.",
                    ),
                    Some(100.0),
                    vec![
                        SonaButton::new("update-install-later")
                            .secondary()
                            .sm()
                            .label(tr("common.later", "Later"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.updater_state = UpdaterUiState::Idle;
                                cx.notify();
                            }))
                            .into_any_element(),
                        SonaButton::new("update-install-now")
                            .primary()
                            .sm()
                            .label(tr("update.install_now", "Install & Restart"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                match launch_verified_installer(&path_install) {
                                    Ok(()) => {
                                        if let Some(flag) = cx.try_global::<ForceQuitFlag>() {
                                            flag.mark_quit();
                                        }
                                        cx.quit();
                                    }
                                    Err(err) => {
                                        this.updater_state = UpdaterUiState::Error(err);
                                        cx.notify();
                                    }
                                }
                            }))
                            .into_any_element(),
                    ],
                )
            }
            UpdaterUiState::Error(err) => (
                tr("update.error_title", "Update Check Failed"),
                SharedString::from(err.clone()),
                None,
                vec![
                    SonaButton::new("update-retry-btn")
                        .secondary()
                        .sm()
                        .label(tr("common.retry", "Retry"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.trigger_update_check(cx);
                        }))
                        .into_any_element(),
                ],
            ),
        };

        Some(
            deferred(
                v_flex()
                    .id("sona-update-notification")
                    .occlude()
                    .absolute()
                    .bottom(px(24.0))
                    .right(px(24.0))
                    .w(px(360.0))
                    .p(px(16.0))
                    .gap(px(10.0))
                    .rounded(px(RADIUS_LG))
                    .bg(tokens.bg_elevated)
                    .border_1()
                    .border_color(tokens.border)
                    .shadow(box_shadows(SHADOW_XL))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                h_flex()
                                    .gap(px(8.0))
                                    .items_center()
                                    .child(
                                        Icon::new(IconName::Download)
                                            .size(px(16.0))
                                            .text_color(tokens.text_primary),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(FONT_SIZE_MD))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(tokens.text_primary)
                                            .child(title),
                                    ),
                            )
                            .child(
                                SonaButton::new("update-card-close")
                                    .ghost()
                                    .xs()
                                    .icon(IconName::Close)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.updater_state = UpdaterUiState::Idle;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(FONT_SIZE_SM))
                            .text_color(tokens.text_secondary)
                            .child(body),
                    )
                    .children(progress.map(|pct| Progress::new("update-dl-progress").value(pct)))
                    .when(!actions.is_empty(), |this| {
                        this.child(
                            h_flex()
                                .pt(px(4.0))
                                .justify_end()
                                .gap(px(8.0))
                                .children(actions),
                        )
                    }),
            )
            .with_priority(45)
            .into_any_element(),
        )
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
    pub fn set_driver_overlays(
        &mut self,
        project_menu_open: bool,
        notifications_open: bool,
        first_run_open: bool,
        error_dialog: Option<(SharedString, SharedString)>,
    ) {
        self.project_menu_open = project_menu_open;
        self.notifications_open = notifications_open;
        self.first_run_open = first_run_open;
        self.error_dialog = error_dialog;
        self.settings_overlay = None;
    }

    pub fn open_settings_on_tab(
        &mut self,
        tab: SettingsTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_popovers();
        let weak_shell = cx.entity().downgrade();
        let app_state = self.app_state.clone();
        let view = cx.new(|cx| {
            let mut v = SettingsView::new(app_state, tab, window, cx);
            v.set_on_close(move |_, cx| {
                let _ = weak_shell.update(cx, |shell, cx| {
                    shell.settings_overlay = None;
                    shell.create_workspace.update(cx, |ws, cx| {
                        ws.refresh_from_runtime(cx);
                    });
                    cx.notify();
                });
            });
            v
        });
        self.settings_overlay = Some(view);
        cx.notify();
    }

    fn dismiss_popovers(&mut self) {
        self.project_menu_open = false;
        self.notifications_open = false;
    }

    fn set_mode(&mut self, mode: AppMode, cx: &mut Context<Self>) {
        self.dismiss_popovers();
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
            crate::theme::ResolvedTheme::Light => ThemePreference::Dark,
            crate::theme::ResolvedTheme::Dark => ThemePreference::Light,
        };
        apply_sona_theme(next, window.appearance(), cx);
        self.app_state.update(cx, |state, cx| {
            state.theme_preference = next;
            cx.notify();
        });
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_on_tab(SettingsTab::General, window, cx);
    }

    fn project_item_count(&self, project_id: Option<&str>, cx: &Context<Self>) -> usize {
        self.app_state
            .read(cx)
            .history_items
            .iter()
            .filter(|item| item.project_id.as_deref() == project_id)
            .count()
    }

    fn render_project_selector(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
            .and_then(parse_hex_color);
        let projects = state.projects.clone();
        let is_open = self.project_menu_open;
        let inbox_count = self.project_item_count(None, cx);
        let proj_search_focused = self
            .project_search_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let trigger_focus = window
            .use_keyed_state("header-proj-sel-focus", cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focus_ring = tokens.control_focus_ring();

        div()
            .relative()
            .child(
                h_flex()
                    .id("header-project-selector")
                    .debug_selector(|| "header-project-selector".to_string())
                    .h(px(30.0))
                    .max_w(px(190.0))
                    .px(px(10.0))
                    .gap(px(7.0))
                    .items_center()
                    .rounded(px(RADIUS_SM))
                    .bg(if is_open {
                        tokens.bg_hover
                    } else {
                        tokens.bg_elevated
                    })
                    .border_1()
                    .border_color(if is_open {
                        tokens.border_hover
                    } else {
                        tokens.border
                    })
                    .cursor_pointer()
                    .track_focus(&trigger_focus)
                    .tab_stop(true)
                    .focus_visible(move |s| s.shadow(focus_ring.clone()))
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .hover(|s| s.bg(tokens.bg_hover).border_color(tokens.border_hover))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.notifications_open = false;
                        this.project_menu_open = !this.project_menu_open;
                        cx.notify();
                    }))
                    .child(if let Some(color) = dot_color {
                        div()
                            .size(px(8.0))
                            .rounded_full()
                            .bg(color)
                            .flex_shrink_0()
                            .into_any_element()
                    } else {
                        Icon::new(IconName::Inbox)
                            .size(px(14.0))
                            .text_color(tokens.text_primary)
                            .into_any_element()
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(FONT_SIZE_SM))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(tokens.text_primary)
                            .child(project_label),
                    )
                    .child(
                        Icon::new(if is_open {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .size(px(13.0))
                        .text_color(tokens.text_muted),
                    ),
            )
            .children(is_open.then(|| {
                let inbox_active = active_id.is_none();
                let query_lower = self.project_search_query.trim().to_ascii_lowercase();
                let project_rows: Vec<_> = projects
                    .into_iter()
                    .filter(|proj| {
                        query_lower.is_empty()
                            || proj.name.to_ascii_lowercase().contains(&query_lower)
                    })
                    .map(|proj| {
                        let is_sel = active_id.as_deref() == Some(proj.id.as_str());
                        let pid = proj.id.clone();
                        let count = self.project_item_count(Some(&proj.id), cx);
                        let color = proj
                            .color
                            .as_deref()
                            .and_then(parse_hex_color)
                            .unwrap_or(tokens.brand);
                        h_flex()
                            .id(SharedString::from(format!("proj-pop-{}", proj.id)))
                            .w_full()
                            .h(px(33.0))
                            .px(px(8.0))
                            .gap(px(8.0))
                            .items_center()
                            .rounded(px(8.0))
                            .bg(if is_sel {
                                tokens.bg_secondary
                            } else {
                                gpui_kit::transparent_black()
                            })
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .hover(|s| s.bg(tokens.bg_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_active_project(Some(pid.clone()), cx);
                            }))
                            .child(Icon::new(IconName::Folder).size(px(14.0)).text_color(color))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(FONT_SIZE_SM))
                                    .font_weight(if is_sel {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(tokens.text_primary)
                                    .child(SharedString::from(proj.name)),
                            )
                            .children(is_sel.then(|| {
                                Icon::new(IconName::Check)
                                    .size(px(13.0))
                                    .text_color(tokens.text_primary)
                            }))
                            .child(
                                div()
                                    .text_size(px(FONT_SIZE_XS))
                                    .text_color(tokens.text_tertiary)
                                    .child(count.to_string()),
                            )
                    })
                    .collect();

                deferred(
                    v_flex()
                        .id("project-selector-popover")
                        .occlude()
                        .absolute()
                        .top(px(36.0))
                        .left_0()
                        .w(px(280.0))
                        .p(px(8.0))
                        .gap(px(2.0))
                        .rounded(px(RADIUS_MD))
                        .bg(tokens.bg_elevated)
                        .border_1()
                        .border_color(tokens.border)
                        .shadow(box_shadows(SHADOW_XL))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .child(
                            h_flex()
                                .w_full()
                                .h(px(32.0))
                                .mb(px(6.0))
                                .px(px(8.0))
                                .gap(px(6.0))
                                .items_center()
                                .rounded(px(8.0))
                                .bg(if proj_search_focused {
                                    tokens.field_focus_surface
                                } else {
                                    tokens.bg_secondary
                                })
                                .border_1()
                                .border_color(if proj_search_focused {
                                    tokens.field_focus_border
                                } else {
                                    tokens.border
                                })
                                .when(proj_search_focused, |this| {
                                    this.shadow(tokens.field_focus_shadow())
                                })
                                .child(
                                    Icon::new(IconName::Search)
                                        .size(px(14.0))
                                        .text_color(tokens.text_muted),
                                )
                                .child(
                                    div().flex_1().min_w_0().child(
                                        Input::new(&self.project_search_input)
                                            .appearance(false)
                                            .xsmall(),
                                    ),
                                ),
                        )
                        .child(
                            h_flex()
                                .id("proj-pop-inbox")
                                .w_full()
                                .h(px(33.0))
                                .px(px(8.0))
                                .gap(px(8.0))
                                .items_center()
                                .rounded(px(8.0))
                                .bg(if inbox_active {
                                    tokens.bg_secondary
                                } else {
                                    gpui_kit::transparent_black()
                                })
                                .cursor_pointer()
                                .hover(|s| s.bg(tokens.bg_hover))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.select_active_project(None, cx);
                                }))
                                .child(
                                    Icon::new(IconName::Inbox)
                                        .size(px(14.0))
                                        .text_color(tokens.text_primary),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .text_size(px(FONT_SIZE_SM))
                                        .font_weight(if inbox_active {
                                            FontWeight::MEDIUM
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(tokens.text_primary)
                                        .child(tr("projects.inbox", "Inbox")),
                                )
                                .children(inbox_active.then(|| {
                                    Icon::new(IconName::Check)
                                        .size(px(13.0))
                                        .text_color(tokens.text_primary)
                                }))
                                .child(
                                    div()
                                        .text_size(px(FONT_SIZE_XS))
                                        .text_color(tokens.text_tertiary)
                                        .child(inbox_count.to_string()),
                                ),
                        )
                        .children(project_rows)
                        .child(
                            h_flex()
                                .mt(px(6.0))
                                .pt(px(8.0))
                                .px(px(4.0))
                                .border_t_1()
                                .border_color(tokens.border_subtle)
                                .justify_between()
                                .items_center()
                                .child(
                                    h_flex()
                                        .id("proj-pop-new")
                                        .gap(px(4.0))
                                        .items_center()
                                        .cursor_pointer()
                                        .text_size(px(FONT_SIZE_XS))
                                        .text_color(tokens.text_secondary)
                                        .hover(|s| s.text_color(tokens.text_primary))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.project_menu_open = false;
                                            open_create_project_dialog(|_, _| {}, window, cx);
                                        }))
                                        .child(Icon::new(IconName::Plus).size(px(12.0)))
                                        .child(tr("projects.new_project", "New Project")),
                                )
                                .child(
                                    div()
                                        .id("proj-pop-manage")
                                        .cursor_pointer()
                                        .text_size(px(FONT_SIZE_XS))
                                        .text_color(tokens.text_secondary)
                                        .hover(|s| s.text_color(tokens.text_primary))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_mode(AppMode::Projects, cx);
                                        }))
                                        .child(tr("projects.open_center", "Open Project Center")),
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
                "panel.create",
                "Create",
            ),
            (
                AppMode::Projects,
                "nav-mode-projects",
                IconName::Book,
                "panel.projects",
                "Projects",
            ),
            (
                AppMode::Tools,
                "nav-mode-tools",
                IconName::Wrench,
                "panel.tools",
                "Tools",
            ),
        ];

        h_flex()
            .w(px(376.0))
            .h(px(36.0))
            .px(px(4.0))
            .py(px(3.0))
            .gap(px(4.0))
            .items_center()
            .rounded(px(RADIUS_MD))
            .bg(tokens.bg_tertiary)
            .children(modes.into_iter().map(|(mode, id, icon, key, fallback)| {
                let selected = current_mode == mode;
                h_flex()
                    .id(id)
                    .debug_selector(move || id.to_string())
                    .w(px(120.0))
                    .h(px(30.0))
                    .px(px(12.0))
                    .gap(px(8.0))
                    .items_center()
                    .justify_center()
                    .rounded(px(RADIUS_SM))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .when(selected, |this| {
                        this.bg(tokens.bg_elevated)
                            .shadow(tokens.shadow_sm())
                            .text_color(tokens.text_primary)
                    })
                    .when(!selected, |this| {
                        this.text_color(tokens.text_muted)
                            .hover(|s| s.text_color(tokens.text_secondary))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_mode(mode, cx);
                    }))
                    .child(Icon::new(icon).size(px(15.0)).text_color(if selected {
                        tokens.text_primary
                    } else {
                        tokens.text_muted
                    }))
                    .child(
                        div()
                            .text_size(px(FONT_SIZE_MD))
                            .font_weight(if selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .child(tr(key, fallback)),
                    )
            }))
    }

    fn render_header_icon_btn(
        id: &'static str,
        icon: IconName,
        active: bool,
        tokens: crate::theme::SonaThemeTokens,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        h_flex()
            .id(id)
            .debug_selector(move || id.to_string())
            .size(px(32.0))
            .items_center()
            .justify_center()
            .rounded(px(RADIUS_SM))
            .bg(if active {
                tokens.bg_hover
            } else {
                gpui_kit::transparent_black()
            })
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .hover(move |s| s.bg(tokens.bg_hover))
            .child(
                Icon::new(icon)
                    .size(px(14.0))
                    .text_color(tokens.text_primary),
            )
    }

    fn render_header(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let state = self.app_state.read(cx);
        let sync_label = state.sync_status_label.clone();
        let sync_dot_color = if sync_label.to_ascii_lowercase().contains("error") {
            tokens.danger
        } else {
            tokens.success
        };
        let is_maximized = window.is_maximized();
        let left_inset = if cfg!(target_os = "macos") {
            78.0
        } else {
            14.0
        };

        // Three-zone seamless titlebar where ONLY the empty flex-1 spacers carry
        // `WindowControlArea::Drag`. Left controls, centered mode switcher, and
        // right action buttons live purely in HTCLIENT so Windows never steals
        // clicks into a modal HTCAPTION window-drag loop.
        h_flex()
            .w_full()
            .h(px(48.0))
            .bg(tokens.bg_secondary)
            .items_center()
            .child(
                // Left half (equal flex_1 width to right half -> keeps center nav dead-center)
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .h_full()
                            .pl(px(left_inset))
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                img("sona/icons/128x128.png")
                                    .size(px(26.0))
                                    .rounded(px(6.0))
                                    .flex_shrink_0(),
                            )
                            .child(self.render_project_selector(window, cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .window_control_area(WindowControlArea::Drag),
                    ),
            )
            .child(
                // Mathematically centered 376×36px mode switcher (pure HTCLIENT)
                h_flex()
                    .flex_shrink_0()
                    .h_full()
                    .items_center()
                    .child(self.render_mode_nav(cx)),
            )
            .child(
                // Right half (equal flex_1 width to left half)
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .window_control_area(WindowControlArea::Drag),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .h_full()
                            .items_center()
                            .gap(px(4.0))
                            .when(cfg!(target_os = "macos"), |this| this.pr(px(14.0)))
                            .child(
                                div()
                                    .relative()
                                    .child(
                                        Self::render_header_icon_btn(
                                            "header-sync-pill",
                                            IconName::Cloud,
                                            false,
                                            tokens,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.open_settings_on_tab(
                                                    SettingsTab::Sync,
                                                    window,
                                                    cx,
                                                );
                                            }),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .top(px(5.0))
                                            .right(px(5.0))
                                            .size(px(7.0))
                                            .rounded_full()
                                            .bg(sync_dot_color),
                                    ),
                            )
                            .child(
                                Self::render_header_icon_btn(
                                    "header-notifications",
                                    IconName::Bell,
                                    self.notifications_open,
                                    tokens,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.project_menu_open = false;
                                        this.notifications_open = !this.notifications_open;
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                Self::render_header_icon_btn(
                                    "header-settings",
                                    IconName::Settings,
                                    false,
                                    tokens,
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.open_settings(window, cx);
                                    },
                                )),
                            )
                            .when(!cfg!(target_os = "macos"), |this| {
                                this.child(
                                    div()
                                        .w(px(1.0))
                                        .h(px(18.0))
                                        .ml(px(6.0))
                                        .mr(px(2.0))
                                        .bg(tokens.border_hover),
                                )
                                .child(
                                    h_flex()
                                        .h_full()
                                        .items_center()
                                        .child(
                                            h_flex()
                                                .id("win-ctrl-min")
                                                .w(px(46.0))
                                                .h_full()
                                                .items_center()
                                                .justify_center()
                                                .window_control_area(WindowControlArea::Min)
                                                .text_color(tokens.text_secondary)
                                                .hover(|s| {
                                                    s.bg(tokens.bg_hover)
                                                        .text_color(tokens.text_primary)
                                                })
                                                .child(
                                                    div()
                                                        .w(px(10.0))
                                                        .h(px(1.25))
                                                        .bg(tokens.text_secondary),
                                                ),
                                        )
                                        .child(
                                            h_flex()
                                                .id("win-ctrl-max")
                                                .w(px(46.0))
                                                .h_full()
                                                .items_center()
                                                .justify_center()
                                                .window_control_area(WindowControlArea::Max)
                                                .text_color(tokens.text_secondary)
                                                .hover(|s| {
                                                    s.bg(tokens.bg_hover)
                                                        .text_color(tokens.text_primary)
                                                })
                                                .child(if is_maximized {
                                                    Icon::new(IconName::Minimize)
                                                        .size(px(12.0))
                                                        .into_any_element()
                                                } else {
                                                    div()
                                                        .size(px(10.0))
                                                        .border_1()
                                                        .border_color(tokens.text_secondary)
                                                        .rounded(px(1.0))
                                                        .into_any_element()
                                                }),
                                        )
                                        .child(
                                            h_flex()
                                                .id("win-ctrl-close")
                                                .w(px(46.0))
                                                .h_full()
                                                .items_center()
                                                .justify_center()
                                                .window_control_area(WindowControlArea::Close)
                                                .text_color(tokens.text_secondary)
                                                .hover(|s| s.bg(rgb(0xe81123)).text_color(white()))
                                                .child(Icon::new(IconName::Close).size(px(14.0))),
                                        ),
                                )
                            }),
                    ),
            )
    }

    fn render_notifications_popover(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        deferred(
            v_flex()
                .id("message-center-popover")
                .occlude()
                .absolute()
                .top(px(46.0))
                .right(px(190.0))
                .w(px(376.0))
                .min_h(px(134.0))
                .p(px(18.0))
                .gap(px(16.0))
                .rounded(px(RADIUS_LG))
                .bg(tokens.bg_elevated)
                .border_1()
                .border_color(tokens.border)
                .shadow(box_shadows(SHADOW_XL))
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    h_flex().justify_between().items_center().child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_primary)
                            .child(tr("notifications.title", "Message Center")),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .py(px(16.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(FONT_SIZE_SM))
                        .text_color(tokens.text_secondary)
                        .child(tr("notifications.empty", "No active messages right now.")),
                ),
        )
        .with_priority(15)
    }

    fn render_first_run_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        deferred(
            h_flex()
                .id("first-run-guide-overlay")
                .occlude()
                .absolute()
                .inset_0()
                .bg(tokens.bg_primary)
                .child(
                    // Left 38% warm brand sidebar
                    v_flex()
                        .w(px(486.0))
                        .h_full()
                        .bg(tokens.bg_secondary)
                        .px(px(48.0))
                        .pt(px(320.0))
                        .gap(px(14.0))
                        .child(
                            div()
                                .size(px(44.0))
                                .rounded(px(12.0))
                                .bg(tokens.bg_primary)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(img("sona/icons/128x128.png").size(px(30.0))),
                        )
                        .child(
                            div()
                                .text_size(px(28.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(tokens.text_primary)
                                .child("Welcome to Sona"),
                        )
                        .child(
                            div()
                                .text_size(px(15.0))
                                .text_color(tokens.text_secondary)
                                .child(
                                    "We'll set up local transcription so you can quickly start speech-to-text.",
                                ),
                        ),
                )
                .child(
                    // Right 62% setup wizard step
                    v_flex()
                        .flex_1()
                        .h_full()
                        .bg(tokens.bg_primary)
                        .justify_between()
                        .child(
                            v_flex()
                                .w_full()
                                .max_w(px(640.0))
                                .pt(px(48.0))
                                .px(px(48.0))
                                .gap(px(28.0))
                                .child(
                                    h_flex()
                                        .gap(px(14.0))
                                        .items_center()
                                        .child(
                                            h_flex()
                                                .gap(px(8.0))
                                                .items_center()
                                                .child(
                                                    div()
                                                        .size(px(22.0))
                                                        .rounded_full()
                                                        .bg(tokens.bg_tertiary)
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .child(
                                                            Icon::new(IconName::Check)
                                                                .size(px(12.0))
                                                                .text_color(tokens.text_secondary),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(FONT_SIZE_SM))
                                                        .text_color(tokens.text_primary)
                                                        .child("Models"),
                                                ),
                                        )
                                        .child(
                                            h_flex()
                                                .h(px(34.0))
                                                .px(px(14.0))
                                                .gap(px(8.0))
                                                .items_center()
                                                .rounded_full()
                                                .bg(tokens.bg_elevated)
                                                .border_1()
                                                .border_color(tokens.border)
                                                .child(
                                                    div()
                                                        .size(px(20.0))
                                                        .rounded_full()
                                                        .bg(tokens.bg_tertiary)
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_size(px(11.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(tokens.text_primary)
                                                        .child("2"),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(FONT_SIZE_SM))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(tokens.text_primary)
                                                        .child("Microphone"),
                                                ),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(22.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(tokens.text_primary)
                                                .child("Allow microphone access"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(FONT_SIZE_MD))
                                                .text_color(tokens.text_secondary)
                                                .child(
                                                    "Sona uses your microphone first. You can change this later in Settings for other inputs or system audio capture.",
                                                ),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .w_full()
                                        .max_w(px(544.0))
                                        .p(px(20.0))
                                        .gap(px(48.0))
                                        .rounded(px(RADIUS_MD))
                                        .bg(tokens.bg_secondary)
                                        .border_1()
                                        .border_color(tokens.border)
                                        .child(
                                            v_flex()
                                                .gap(px(4.0))
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(tokens.text_tertiary)
                                                        .child("DEFAULT SOURCE"),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(FONT_SIZE_MD))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(tokens.text_primary)
                                                        .child("Microphone live record"),
                                                ),
                                        )
                                        .child(
                                            v_flex()
                                                .gap(px(4.0))
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(tokens.text_tertiary)
                                                        .child("SELECTED INPUT"),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(FONT_SIZE_MD))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(tokens.text_primary)
                                                        .child("Auto (Follow system)"),
                                                ),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .w_full()
                                        .max_w(px(544.0))
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(FONT_SIZE_SM))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(tokens.text_primary)
                                                .child("Microphone Selection"),
                                        )
                                        .child(SonaSelectTrigger::new(
                                            "first-run-mic-select",
                                            "Auto (Follow system)",
                                        ))
                                        .child(
                                            div()
                                                .text_size(px(FONT_SIZE_XS))
                                                .text_color(tokens.text_secondary)
                                                .child(
                                                    "Choose which microphone Sona should use when you start live recording.",
                                                ),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .w_full()
                                        .max_w(px(544.0))
                                        .p(px(16.0))
                                        .gap(px(4.0))
                                        .rounded(px(RADIUS_MD))
                                        .bg(tokens.danger_bg)
                                        .border_1()
                                        .border_color(tokens.danger_border)
                                        .child(
                                            div()
                                                .text_size(px(FONT_SIZE_SM))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(tokens.danger)
                                                .child("Microphone permission is still needed"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(FONT_SIZE_XS))
                                                .text_color(tokens.danger)
                                                .child(
                                                    "Allow microphone access to finish setup and make the first live recording path work.",
                                                ),
                                        ),
                                ),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .h(px(68.0))
                                .px(px(48.0))
                                .border_t_1()
                                .border_color(tokens.border)
                                .justify_between()
                                .items_center()
                                .child(
                                    SonaButton::new("first-run-later")
                                        .ghost()
                                        .label("Later")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.first_run_open = false;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    h_flex()
                                        .gap(px(10.0))
                                        .child(SonaButton::new("first-run-back").secondary().label("Back"))
                                        .child(
                                            SonaButton::new("first-run-retry")
                                                .primary()
                                                .label("Try Permission Again"),
                                        ),
                                ),
                        ),
                ),
        )
        .with_priority(30)
    }

    fn render_error_dialog_overlay(
        &self,
        title: SharedString,
        message: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        deferred(
            div()
                .id("sona-error-dialog-scrim")
                .occlude()
                .absolute()
                .inset_0()
                .bg(tokens.modal_backdrop)
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.error_dialog = None;
                        cx.notify();
                    }),
                )
                .child(
                    SonaModalShell::new(400.0)
                        .child(
                            h_flex()
                                .px(px(24.0))
                                .pt(px(24.0))
                                .pb(px(16.0))
                                .justify_between()
                                .items_center()
                                .child(
                                    h_flex()
                                        .gap(px(10.0))
                                        .items_center()
                                        .child(
                                            Icon::new(IconName::CircleAlert)
                                                .size(px(22.0))
                                                .text_color(tokens.danger),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(18.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(tokens.text_primary)
                                                .child(title),
                                        ),
                                )
                                .child(
                                    SonaButton::new("error-dialog-close")
                                        .ghost()
                                        .sm()
                                        .icon(IconName::Close)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.error_dialog = None;
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .px(px(24.0))
                                .pb(px(20.0))
                                .min_h(px(24.0))
                                .text_size(px(FONT_SIZE_MD))
                                .text_color(tokens.text_secondary)
                                .child(message),
                        )
                        .child(
                            h_flex()
                                .px(px(24.0))
                                .py(px(16.0))
                                .bg(tokens.bg_subtle)
                                .border_t_1()
                                .border_color(tokens.border)
                                .justify_end()
                                .child(
                                    SonaButton::new("error-dialog-ok")
                                        .danger()
                                        .label("OK")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.error_dialog = None;
                                            cx.notify();
                                        })),
                                ),
                        ),
                ),
        )
        .with_priority(40)
    }
}

impl Focusable for SonaShell {
    fn focus_handle(&self, _cx: &gpui_kit::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SonaShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let mode = self.app_state.read(cx).mode;

        let body = match mode {
            AppMode::Create => self.create_workspace.clone().into_any_element(),
            AppMode::Projects => self.projects_view.clone().into_any_element(),
            AppMode::Tools => self.tools_view.clone().into_any_element(),
        };

        v_flex()
            .id("sona-shell-root")
            .relative()
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(tokens.bg_secondary)
            .text_color(tokens.text_primary)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    if this.error_dialog.is_some() {
                        this.error_dialog = None;
                        cx.notify();
                    } else if this.settings_overlay.is_some() {
                        this.settings_overlay = None;
                        this.create_workspace.update(cx, |ws, cx| {
                            ws.refresh_from_runtime(cx);
                        });
                        cx.notify();
                    } else if this.project_menu_open || this.notifications_open {
                        this.dismiss_popovers();
                        cx.notify();
                    }
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.project_menu_open || this.notifications_open {
                        this.dismiss_popovers();
                        cx.notify();
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.open_settings(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| {
                this.toggle_theme(window, cx);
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
            .on_action(cx.listener(|this, _: &CheckForUpdates, _, cx| {
                this.trigger_update_check(cx);
            }))
            .on_action(cx.listener(|this, _: &FindInTranscript, _, cx| {
                this.workbench
                    .update(cx, |wb, cx| wb.toggle_search(false, cx));
            }))
            .on_action(cx.listener(|this, _: &ReplaceInTranscript, _, cx| {
                this.workbench
                    .update(cx, |wb, cx| wb.toggle_search(true, cx));
            }))
            .on_action(|_: &Quit, _window, cx| {
                if let Some(flag) = cx.try_global::<ForceQuitFlag>() {
                    flag.mark_quit();
                }
                cx.quit();
            })
            .child(self.render_header(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(body),
            )
            .children(
                self.notifications_open
                    .then(|| self.render_notifications_popover(cx)),
            )
            .children(
                self.first_run_open
                    .then(|| self.render_first_run_overlay(cx)),
            )
            .children(self.settings_overlay.clone().map(|view| {
                deferred(
                    div()
                        .id("sona-settings-modal-scrim")
                        .occlude()
                        .absolute()
                        .inset_0()
                        .bg(tokens.modal_backdrop)
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.settings_overlay = None;
                                this.create_workspace.update(cx, |ws, cx| {
                                    ws.refresh_from_runtime(cx);
                                });
                                cx.notify();
                            }),
                        )
                        .child(
                            SonaModalShell::new(1120.0)
                                .height(704.0)
                                .panel(true)
                                .child(view),
                        ),
                )
                .with_priority(35)
            }))
            .children(
                self.error_dialog
                    .clone()
                    .map(|(title, msg)| self.render_error_dialog_overlay(title, msg, cx)),
            )
            .children(self.render_update_notification_card(cx))
    }
}
