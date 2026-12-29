use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Emitter, Manager};

pub(crate) const MAIN_TRAY_ID: &str = "main-tray";
pub(crate) const TRAY_APP_NAME: &str = "Sona";

const DEFAULT_SHOW_LABEL: &str = "Show Main Window";
const DEFAULT_CAPTION_LABEL: &str = "Live Caption";
const DEFAULT_SETTINGS_LABEL: &str = "Settings";
const DEFAULT_UPDATES_LABEL: &str = "Check for Updates";
const DEFAULT_STOP_RECORDING_LABEL: &str = "Stop Recording";
const DEFAULT_DISCONNECT_AGENT_LABEL: &str = "Disconnect Agent";
const DEFAULT_QUIT_LABEL: &str = "Quit";

pub(crate) const TRAY_OPEN_SETTINGS_EVENT: &str = "open-settings";
pub(crate) const TRAY_TOGGLE_CAPTION_EVENT: &str = "toggle-caption";
pub(crate) const TRAY_CHECK_UPDATES_EVENT: &str = "check-updates";
pub(crate) const TRAY_REQUEST_QUIT_EVENT: &str = "request-quit";
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) const TRAY_FILE_NEW_EVENT: &str = "menu-file-new";
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) const TRAY_FILE_IMPORT_EVENT: &str = "menu-file-import";
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) const TRAY_VIEW_MODE_EVENT: &str = "menu-view-mode";

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) const SONA_REPO_URL: &str = "https://github.com/AirSodaz/sona";

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacosAppMenuUpdate {
    pub file_menu_title: Option<String>,
    pub edit_menu_title: Option<String>,
    pub view_menu_title: Option<String>,
    pub window_menu_title: Option<String>,
    pub help_menu_title: Option<String>,
    pub about_text: Option<String>,
    pub updates_text: Option<String>,
    pub settings_text: Option<String>,
    pub services_text: Option<String>,
    pub hide_text: Option<String>,
    pub hide_others_text: Option<String>,
    pub show_all_text: Option<String>,
    pub quit_text: Option<String>,
    pub new_text: Option<String>,
    pub import_text: Option<String>,
    pub close_window_text: Option<String>,
    pub undo_text: Option<String>,
    pub redo_text: Option<String>,
    pub cut_text: Option<String>,
    pub copy_text: Option<String>,
    pub paste_text: Option<String>,
    pub select_all_text: Option<String>,
    pub mode_create_text: Option<String>,
    pub mode_projects_text: Option<String>,
    pub mode_tools_text: Option<String>,
    pub caption_text: Option<String>,
    pub fullscreen_text: Option<String>,
    pub active_mode: Option<String>,
    pub minimize_text: Option<String>,
    pub zoom_text: Option<String>,
    pub bring_all_to_front_text: Option<String>,
    pub github_text: Option<String>,
    pub open_logs_text: Option<String>,
    pub notices_text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TrayTexts {
    pub status_label_template: String,
    pub status_idle: String,
    pub status_recording: String,
    pub status_agent_connected: String,
    pub stop_recording: String,
    pub disconnect_agent: String,
}

impl Default for TrayTexts {
    fn default() -> Self {
        Self {
            status_label_template: "Status: {{status}}".to_string(),
            status_idle: "Idle".to_string(),
            status_recording: "Recording".to_string(),
            status_agent_connected: "Agent Connected".to_string(),
            stop_recording: DEFAULT_STOP_RECORDING_LABEL.to_string(),
            disconnect_agent: DEFAULT_DISCONNECT_AGENT_LABEL.to_string(),
        }
    }
}

pub(crate) struct TrayMenuUpdate {
    pub show_text: String,
    pub settings_text: String,
    pub updates_text: String,
    pub quit_text: String,
    pub caption_text: String,
    pub caption_checked: bool,
    pub disconnect_agent_text: Option<String>,
    pub stop_recording_text: Option<String>,
    pub status_label_text: Option<String>,
    pub status_idle_text: Option<String>,
    pub status_recording_text: Option<String>,
    pub status_agent_connected_text: Option<String>,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub macos_app_menu: Option<MacosAppMenuUpdate>,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn non_empty_menu_text(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|text| !text.is_empty())
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn normalize_macos_menu_mode(mode: Option<&str>) -> Option<&'static str> {
    match mode.map(str::trim) {
        Some("create") => Some("create"),
        Some("projects") => Some("projects"),
        Some("tools") => Some("tools"),
        _ => None,
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn resolve_macos_menu_view_mode(menu_id: &str) -> Option<&'static str> {
    match menu_id {
        "view_mode_create" => Some("create"),
        "view_mode_projects" => Some("projects"),
        "view_mode_tools" => Some("tools"),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
#[derive(Clone)]
struct MacosAppMenuItems {
    file_submenu: tauri::menu::Submenu<tauri::Wry>,
    edit_submenu: tauri::menu::Submenu<tauri::Wry>,
    view_submenu: tauri::menu::Submenu<tauri::Wry>,
    window_submenu: tauri::menu::Submenu<tauri::Wry>,
    help_submenu: tauri::menu::Submenu<tauri::Wry>,
    about_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    updates_item: tauri::menu::MenuItem<tauri::Wry>,
    settings_item: tauri::menu::MenuItem<tauri::Wry>,
    services_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    hide_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    hide_others_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    show_all_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    quit_item: tauri::menu::MenuItem<tauri::Wry>,
    new_item: tauri::menu::MenuItem<tauri::Wry>,
    import_item: tauri::menu::MenuItem<tauri::Wry>,
    close_window_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    undo_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    redo_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    cut_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    copy_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    paste_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    select_all_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    mode_create_item: tauri::menu::CheckMenuItem<tauri::Wry>,
    mode_projects_item: tauri::menu::CheckMenuItem<tauri::Wry>,
    mode_tools_item: tauri::menu::CheckMenuItem<tauri::Wry>,
    caption_item: tauri::menu::CheckMenuItem<tauri::Wry>,
    fullscreen_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    minimize_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    zoom_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    bring_all_to_front_item: tauri::menu::PredefinedMenuItem<tauri::Wry>,
    github_item: tauri::menu::MenuItem<tauri::Wry>,
    open_logs_item: tauri::menu::MenuItem<tauri::Wry>,
    notices_item: tauri::menu::MenuItem<tauri::Wry>,
}

struct TrayInner {
    status_item: tauri::menu::MenuItem<tauri::Wry>,
    disconnect_item: tauri::menu::MenuItem<tauri::Wry>,
    stop_recording_item: tauri::menu::MenuItem<tauri::Wry>,
    #[cfg(target_os = "macos")]
    macos_app_menu: MacosAppMenuItems,
    #[cfg(target_os = "macos")]
    macos_active_mode: &'static str,
    texts: TrayTexts,
}

#[derive(Clone)]
pub struct TrayState {
    inner: Arc<parking_lot::Mutex<TrayInner>>,
    menu_update_lock: Arc<tokio::sync::Mutex<()>>,
    pub agent_connected: Arc<AtomicBool>,
    pub is_recording: Arc<AtomicBool>,
}

pub(crate) fn merge_tray_texts(current: &TrayTexts, update: &TrayMenuUpdate) -> TrayTexts {
    TrayTexts {
        status_label_template: update
            .status_label_text
            .clone()
            .unwrap_or_else(|| current.status_label_template.clone()),
        status_idle: update
            .status_idle_text
            .clone()
            .unwrap_or_else(|| current.status_idle.clone()),
        status_recording: update
            .status_recording_text
            .clone()
            .unwrap_or_else(|| current.status_recording.clone()),
        status_agent_connected: update
            .status_agent_connected_text
            .clone()
            .unwrap_or_else(|| current.status_agent_connected.clone()),
        stop_recording: update
            .stop_recording_text
            .clone()
            .unwrap_or_else(|| current.stop_recording.clone()),
        disconnect_agent: update
            .disconnect_agent_text
            .clone()
            .unwrap_or_else(|| current.disconnect_agent.clone()),
    }
}

pub(crate) fn format_tray_status_summary(
    texts: &TrayTexts,
    is_recording: bool,
    agent_connected: bool,
) -> String {
    match (is_recording, agent_connected) {
        (true, true) => format!(
            "{} · {}",
            texts.status_recording, texts.status_agent_connected
        ),
        (true, false) => texts.status_recording.clone(),
        (false, true) => texts.status_agent_connected.clone(),
        (false, false) => texts.status_idle.clone(),
    }
}

pub(crate) fn format_tray_status_menu_text(
    texts: &TrayTexts,
    is_recording: bool,
    agent_connected: bool,
) -> String {
    let summary = format_tray_status_summary(texts, is_recording, agent_connected);
    if texts.status_label_template.contains("{{status}}") {
        texts.status_label_template.replace("{{status}}", &summary)
    } else if texts.status_label_template.trim().is_empty() {
        summary
    } else {
        format!("{}: {summary}", texts.status_label_template.trim())
    }
}

pub(crate) fn format_tray_tooltip(
    texts: &TrayTexts,
    is_recording: bool,
    agent_connected: bool,
) -> String {
    if !is_recording && !agent_connected {
        return TRAY_APP_NAME.to_string();
    }
    let summary = format_tray_status_summary(texts, is_recording, agent_connected);
    format!("{TRAY_APP_NAME} · {summary}")
}

fn load_platform_tray_icon(
    #[allow(unused_variables)] is_recording: bool,
) -> Result<tauri::image::Image<'static>, tauri::Error> {
    #[cfg(target_os = "macos")]
    {
        let bytes: &[u8] = if is_recording {
            include_bytes!("../../icons/tray-macos-recording.png")
        } else {
            include_bytes!("../../icons/tray-macos-template.png")
        };
        tauri::image::Image::from_bytes(bytes)
    }

    #[cfg(not(target_os = "macos"))]
    {
        tauri::image::Image::from_bytes(include_bytes!("../../icons/128x128.png"))
    }
}

fn sync_tray_macos_icon(#[allow(unused_variables)] app: &tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let app_handle = app.clone();
        if let Err(err) = app.run_on_main_thread(move || {
            let is_recording = app_handle
                .try_state::<TrayState>()
                .map(|s| s.is_recording.load(Ordering::SeqCst))
                .unwrap_or(false);
            if let Some(tray) = app_handle.tray_by_id(MAIN_TRAY_ID) {
                match load_platform_tray_icon(is_recording) {
                    Ok(icon) => {
                        if let Err(err) = tray.set_icon_with_as_template(Some(icon), !is_recording)
                        {
                            log::warn!("[Tray] Failed to update macOS tray icon: {err}");
                        }
                    }
                    Err(err) => {
                        log::warn!("[Tray] Failed to decode macOS tray icon: {err}");
                    }
                }
            }
        }) {
            log::warn!("[Tray] Failed to schedule macOS tray icon update on main thread: {err}");
        }
    }
}

fn sync_tray_status_and_tooltip(app: &tauri::AppHandle) {
    let app_handle = app.clone();
    if let Err(err) = app.run_on_main_thread(move || {
        let Some(tray_state) = app_handle.try_state::<TrayState>() else {
            return;
        };
        // Read the latest state and snapshot handles on the main thread so rapid updates
        // converge monotonically, then release the mutex before calling Tauri UI methods.
        let (
            status_item,
            disconnect_item,
            stop_recording_item,
            status_text,
            tooltip,
            is_recording,
            is_connected,
        ) = {
            let guard = tray_state.inner.lock();
            let is_connected = tray_state.agent_connected.load(Ordering::SeqCst);
            let is_recording = tray_state.is_recording.load(Ordering::SeqCst);
            let status_text =
                format_tray_status_menu_text(&guard.texts, is_recording, is_connected);
            let tooltip = format_tray_tooltip(&guard.texts, is_recording, is_connected);
            (
                guard.status_item.clone(),
                guard.disconnect_item.clone(),
                guard.stop_recording_item.clone(),
                status_text,
                tooltip,
                is_recording,
                is_connected,
            )
        };

        if let Err(err) = status_item.set_text(&status_text) {
            log::warn!("[Tray] Failed to update status menu item text: {err}");
        }
        if let Err(err) = disconnect_item.set_enabled(is_connected) {
            log::warn!("[Tray] Failed to update disconnect menu item state: {err}");
        }
        if let Err(err) = stop_recording_item.set_enabled(is_recording) {
            log::warn!("[Tray] Failed to update stop recording menu item state: {err}");
        }
        if let Some(tray) = app_handle.tray_by_id(MAIN_TRAY_ID)
            && let Err(err) = tray.set_tooltip(Some(&tooltip))
        {
            log::warn!("[Tray] Failed to update tray tooltip: {err}");
        }
    }) {
        log::warn!("[Tray] Failed to schedule tray status update on main thread: {err}");
    }
}

pub fn set_agent_connected(app: &tauri::AppHandle, connected: bool) {
    if let Some(tray_state) = app.try_state::<TrayState>() {
        tray_state
            .agent_connected
            .store(connected, Ordering::SeqCst);
        sync_tray_status_and_tooltip(app);
    }
}

pub fn set_recording_active(app: &tauri::AppHandle, active: bool) {
    if let Some(tray_state) = app.try_state::<TrayState>() {
        let previous = tray_state.is_recording.swap(active, Ordering::SeqCst);
        sync_tray_status_and_tooltip(app);
        if previous != active {
            sync_tray_macos_icon(app);
        }
    }
}

struct BuiltTrayMenu {
    menu: tauri::menu::Menu<tauri::Wry>,
    status_item: tauri::menu::MenuItem<tauri::Wry>,
    disconnect_item: tauri::menu::MenuItem<tauri::Wry>,
    stop_recording_item: tauri::menu::MenuItem<tauri::Wry>,
}

struct BuildTrayMenuArgs<'a> {
    status_text: &'a str,
    show_text: &'a str,
    caption_text: &'a str,
    caption_checked: bool,
    settings_text: &'a str,
    updates_text: &'a str,
    stop_recording_text: &'a str,
    stop_recording_enabled: bool,
    disconnect_agent_text: &'a str,
    disconnect_agent_enabled: bool,
    quit_text: &'a str,
}

fn settings_accelerator() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("Cmd+,")
    } else {
        None
    }
}

fn quit_accelerator() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("Cmd+Q")
    } else {
        None
    }
}

fn build_tray_menu<M: Manager<tauri::Wry>>(
    manager: &M,
    args: BuildTrayMenuArgs<'_>,
) -> Result<BuiltTrayMenu, String> {
    use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};

    let status_item = MenuItem::with_id(manager, "status", args.status_text, false, None::<&str>)
        .map_err(|e| e.to_string())?;
    let show_item = MenuItem::with_id(manager, "show", args.show_text, true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let caption_item = CheckMenuItem::with_id(
        manager,
        "toggle_caption",
        args.caption_text,
        true,
        args.caption_checked,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let settings_item = MenuItem::with_id(
        manager,
        "settings",
        args.settings_text,
        true,
        settings_accelerator(),
    )
    .map_err(|e| e.to_string())?;
    let updates_item = MenuItem::with_id(
        manager,
        "check_updates",
        args.updates_text,
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let stop_recording_item = MenuItem::with_id(
        manager,
        "stop_recording",
        args.stop_recording_text,
        args.stop_recording_enabled,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let disconnect_item = MenuItem::with_id(
        manager,
        "disconnect_agent",
        args.disconnect_agent_text,
        args.disconnect_agent_enabled,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let quit_item = MenuItem::with_id(manager, "quit", args.quit_text, true, quit_accelerator())
        .map_err(|e| e.to_string())?;

    let sep_top = PredefinedMenuItem::separator(manager).map_err(|e| e.to_string())?;
    let sep_mid = PredefinedMenuItem::separator(manager).map_err(|e| e.to_string())?;
    let sep_bottom = PredefinedMenuItem::separator(manager).map_err(|e| e.to_string())?;

    let menu = Menu::with_items(
        manager,
        &[
            &status_item,
            &sep_top,
            &show_item,
            &caption_item,
            &settings_item,
            &updates_item,
            &sep_mid,
            &stop_recording_item,
            &disconnect_item,
            &sep_bottom,
            &quit_item,
        ],
    )
    .map_err(|e| e.to_string())?;

    Ok(BuiltTrayMenu {
        menu,
        status_item,
        disconnect_item,
        stop_recording_item,
    })
}

/// Installs a custom macOS application menu that keeps `Settings…` (`Cmd+,`) and
/// `Quit` (`Cmd+Q`) routed through Sona's own menu handlers (and `quitGuard`) instead of
/// `PredefinedMenuItem::quit` which calls `NSApplication.terminate:` directly.
#[cfg(target_os = "macos")]
fn setup_macos_app_menu(app: &tauri::App) -> Result<MacosAppMenuItems, Box<dyn std::error::Error>> {
    use tauri::menu::{
        AboutMetadata, CheckMenuItem, HELP_SUBMENU_ID, Menu, MenuItem, PredefinedMenuItem, Submenu,
        WINDOW_SUBMENU_ID,
    };

    let app_handle = app.handle();
    let pkg_info = app_handle.package_info();
    let config = app_handle.config();
    let app_name = pkg_info.name.clone();
    let about_metadata = AboutMetadata {
        name: Some(app_name.clone()),
        version: Some(pkg_info.version.to_string()),
        copyright: config.bundle.copyright.clone(),
        ..Default::default()
    };

    let about_item = PredefinedMenuItem::about(
        app_handle,
        Some(&format!("About {app_name}")),
        Some(about_metadata),
    )?;
    let updates_item = MenuItem::with_id(
        app_handle,
        "check_updates",
        "Check for Updates…",
        true,
        None::<&str>,
    )?;
    let settings_item =
        MenuItem::with_id(app_handle, "settings", "Settings…", true, Some("Cmd+,"))?;
    let services_item = PredefinedMenuItem::services(app_handle, Some("Services"))?;
    let hide_item = PredefinedMenuItem::hide(app_handle, Some(&format!("Hide {app_name}")))?;
    let hide_others_item = PredefinedMenuItem::hide_others(app_handle, Some("Hide Others"))?;
    let show_all_item = PredefinedMenuItem::show_all(app_handle, Some("Show All"))?;
    let quit_item = MenuItem::with_id(
        app_handle,
        "quit",
        format!("Quit {app_name}"),
        true,
        Some("Cmd+Q"),
    )?;

    let app_submenu = Submenu::with_items(
        app_handle,
        &app_name,
        true,
        &[
            &about_item,
            &PredefinedMenuItem::separator(app_handle)?,
            &updates_item,
            &settings_item,
            &PredefinedMenuItem::separator(app_handle)?,
            &services_item,
            &PredefinedMenuItem::separator(app_handle)?,
            &hide_item,
            &hide_others_item,
            &show_all_item,
            &PredefinedMenuItem::separator(app_handle)?,
            &quit_item,
        ],
    )?;

    let new_item = MenuItem::with_id(app_handle, "file_new", "New Recording", true, Some("Cmd+N"))?;
    let import_item = MenuItem::with_id(
        app_handle,
        "file_import",
        "Import Audio/Video…",
        true,
        Some("Cmd+O"),
    )?;
    let close_window_item = PredefinedMenuItem::close_window(app_handle, Some("Close Window"))?;
    let file_submenu = Submenu::with_items(
        app_handle,
        "File",
        true,
        &[
            &new_item,
            &import_item,
            &PredefinedMenuItem::separator(app_handle)?,
            &close_window_item,
        ],
    )?;

    let undo_item = PredefinedMenuItem::undo(app_handle, Some("Undo"))?;
    let redo_item = PredefinedMenuItem::redo(app_handle, Some("Redo"))?;
    let cut_item = PredefinedMenuItem::cut(app_handle, Some("Cut"))?;
    let copy_item = PredefinedMenuItem::copy(app_handle, Some("Copy"))?;
    let paste_item = PredefinedMenuItem::paste(app_handle, Some("Paste"))?;
    let select_all_item = PredefinedMenuItem::select_all(app_handle, Some("Select All"))?;
    let edit_submenu = Submenu::with_items(
        app_handle,
        "Edit",
        true,
        &[
            &undo_item,
            &redo_item,
            &PredefinedMenuItem::separator(app_handle)?,
            &cut_item,
            &copy_item,
            &paste_item,
            &select_all_item,
        ],
    )?;

    let mode_create_item = CheckMenuItem::with_id(
        app_handle,
        "view_mode_create",
        "Create",
        true,
        true,
        Some("Cmd+1"),
    )?;
    let mode_projects_item = CheckMenuItem::with_id(
        app_handle,
        "view_mode_projects",
        "Projects",
        true,
        false,
        Some("Cmd+2"),
    )?;
    let mode_tools_item = CheckMenuItem::with_id(
        app_handle,
        "view_mode_tools",
        "Tools",
        true,
        false,
        Some("Cmd+3"),
    )?;
    let caption_item = CheckMenuItem::with_id(
        app_handle,
        "toggle_caption",
        DEFAULT_CAPTION_LABEL,
        true,
        false,
        Some("Cmd+Shift+C"),
    )?;
    let fullscreen_item = PredefinedMenuItem::fullscreen(app_handle, Some("Enter Full Screen"))?;
    let view_submenu = Submenu::with_items(
        app_handle,
        "View",
        true,
        &[
            &mode_create_item,
            &mode_projects_item,
            &mode_tools_item,
            &PredefinedMenuItem::separator(app_handle)?,
            &caption_item,
            &PredefinedMenuItem::separator(app_handle)?,
            &fullscreen_item,
        ],
    )?;

    let minimize_item = PredefinedMenuItem::minimize(app_handle, Some("Minimize"))?;
    let zoom_item = PredefinedMenuItem::maximize(app_handle, Some("Zoom"))?;
    let bring_all_to_front_item =
        PredefinedMenuItem::bring_all_to_front(app_handle, Some("Bring All to Front"))?;
    let window_submenu = Submenu::with_id_and_items(
        app_handle,
        WINDOW_SUBMENU_ID,
        "Window",
        true,
        &[
            &minimize_item,
            &zoom_item,
            &PredefinedMenuItem::separator(app_handle)?,
            &bring_all_to_front_item,
        ],
    )?;

    let github_item = MenuItem::with_id(
        app_handle,
        "help_github",
        format!("{app_name} on GitHub"),
        true,
        None::<&str>,
    )?;
    let open_logs_item = MenuItem::with_id(
        app_handle,
        "help_logs",
        "Open Log Folder",
        true,
        None::<&str>,
    )?;
    let notices_item = MenuItem::with_id(
        app_handle,
        "help_notices",
        "Third-Party Notices",
        true,
        None::<&str>,
    )?;
    let help_submenu = Submenu::with_id_and_items(
        app_handle,
        HELP_SUBMENU_ID,
        "Help",
        true,
        &[&github_item, &open_logs_item, &notices_item],
    )?;

    let menu = Menu::with_items(
        app_handle,
        &[
            &app_submenu,
            &file_submenu,
            &edit_submenu,
            &view_submenu,
            &window_submenu,
            &help_submenu,
        ],
    )?;

    app.set_menu(menu)?;
    Ok(MacosAppMenuItems {
        file_submenu,
        edit_submenu,
        view_submenu,
        window_submenu,
        help_submenu,
        about_item,
        updates_item,
        settings_item,
        services_item,
        hide_item,
        hide_others_item,
        show_all_item,
        quit_item,
        new_item,
        import_item,
        close_window_item,
        undo_item,
        redo_item,
        cut_item,
        copy_item,
        paste_item,
        select_all_item,
        mode_create_item,
        mode_projects_item,
        mode_tools_item,
        caption_item,
        fullscreen_item,
        minimize_item,
        zoom_item,
        bring_all_to_front_item,
        github_item,
        open_logs_item,
        notices_item,
    })
}

#[cfg(target_os = "macos")]
fn set_menu_text_if_present(
    label: &str,
    value: Option<&str>,
    apply: impl FnOnce(&str) -> tauri::Result<()>,
) {
    if let Some(text) = non_empty_menu_text(value)
        && let Err(err) = apply(text)
    {
        log::warn!("[Tray] Failed to update macOS app menu {label}: {err}");
    }
}

#[cfg(target_os = "macos")]
fn apply_macos_view_mode_checkmarks(items: &MacosAppMenuItems, active_mode: &str) {
    if let Err(err) = items.mode_create_item.set_checked(active_mode == "create") {
        log::warn!("[Tray] Failed to update macOS Create mode checkmark: {err}");
    }
    if let Err(err) = items
        .mode_projects_item
        .set_checked(active_mode == "projects")
    {
        log::warn!("[Tray] Failed to update macOS Projects mode checkmark: {err}");
    }
    if let Err(err) = items.mode_tools_item.set_checked(active_mode == "tools") {
        log::warn!("[Tray] Failed to update macOS Tools mode checkmark: {err}");
    }
}

#[cfg(target_os = "macos")]
fn restore_macos_view_mode_checkmarks(app: &tauri::AppHandle) {
    let app_handle = app.clone();
    if let Err(err) = app.run_on_main_thread(move || {
        let Some(tray_state) = app_handle.try_state::<TrayState>() else {
            return;
        };
        let (items, active_mode) = {
            let guard = tray_state.inner.lock();
            (guard.macos_app_menu.clone(), guard.macos_active_mode)
        };
        apply_macos_view_mode_checkmarks(&items, active_mode);
    }) {
        log::warn!("[Tray] Failed to restore macOS view mode checkmarks on main thread: {err}");
    }
}

#[cfg(target_os = "macos")]
fn apply_macos_app_menu_update(
    app: &tauri::AppHandle,
    items: MacosAppMenuItems,
    caption_checked: bool,
    fallback_updates_text: String,
    menu_update: Option<MacosAppMenuUpdate>,
) {
    if let Err(err) = app.run_on_main_thread(move || {
        if let Err(err) = items.caption_item.set_checked(caption_checked) {
            log::warn!("[Tray] Failed to update macOS app menu Live Caption state: {err}");
        }

        let Some(m) = menu_update else {
            return;
        };

        set_menu_text_if_present("File submenu", m.file_menu_title.as_deref(), |t| {
            items.file_submenu.set_text(t)
        });
        set_menu_text_if_present("Edit submenu", m.edit_menu_title.as_deref(), |t| {
            items.edit_submenu.set_text(t)
        });
        set_menu_text_if_present("View submenu", m.view_menu_title.as_deref(), |t| {
            items.view_submenu.set_text(t)
        });
        set_menu_text_if_present("Window submenu", m.window_menu_title.as_deref(), |t| {
            items.window_submenu.set_text(t)
        });
        set_menu_text_if_present("Help submenu", m.help_menu_title.as_deref(), |t| {
            items.help_submenu.set_text(t)
        });

        set_menu_text_if_present("About", m.about_text.as_deref(), |t| {
            items.about_item.set_text(t)
        });
        let effective_updates_text = non_empty_menu_text(m.updates_text.as_deref())
            .or_else(|| non_empty_menu_text(Some(&fallback_updates_text)));
        set_menu_text_if_present("Check for Updates", effective_updates_text, |t| {
            items.updates_item.set_text(t)
        });
        set_menu_text_if_present("Settings", m.settings_text.as_deref(), |t| {
            items.settings_item.set_text(t)
        });
        set_menu_text_if_present("Services", m.services_text.as_deref(), |t| {
            items.services_item.set_text(t)
        });
        set_menu_text_if_present("Hide", m.hide_text.as_deref(), |t| {
            items.hide_item.set_text(t)
        });
        set_menu_text_if_present("Hide Others", m.hide_others_text.as_deref(), |t| {
            items.hide_others_item.set_text(t)
        });
        set_menu_text_if_present("Show All", m.show_all_text.as_deref(), |t| {
            items.show_all_item.set_text(t)
        });
        set_menu_text_if_present("Quit", m.quit_text.as_deref(), |t| {
            items.quit_item.set_text(t)
        });

        set_menu_text_if_present("New Recording", m.new_text.as_deref(), |t| {
            items.new_item.set_text(t)
        });
        set_menu_text_if_present("Import", m.import_text.as_deref(), |t| {
            items.import_item.set_text(t)
        });
        set_menu_text_if_present("Close Window", m.close_window_text.as_deref(), |t| {
            items.close_window_item.set_text(t)
        });

        set_menu_text_if_present("Undo", m.undo_text.as_deref(), |t| {
            items.undo_item.set_text(t)
        });
        set_menu_text_if_present("Redo", m.redo_text.as_deref(), |t| {
            items.redo_item.set_text(t)
        });
        set_menu_text_if_present("Cut", m.cut_text.as_deref(), |t| items.cut_item.set_text(t));
        set_menu_text_if_present("Copy", m.copy_text.as_deref(), |t| {
            items.copy_item.set_text(t)
        });
        set_menu_text_if_present("Paste", m.paste_text.as_deref(), |t| {
            items.paste_item.set_text(t)
        });
        set_menu_text_if_present("Select All", m.select_all_text.as_deref(), |t| {
            items.select_all_item.set_text(t)
        });

        set_menu_text_if_present("View Create", m.mode_create_text.as_deref(), |t| {
            items.mode_create_item.set_text(t)
        });
        set_menu_text_if_present("View Projects", m.mode_projects_text.as_deref(), |t| {
            items.mode_projects_item.set_text(t)
        });
        set_menu_text_if_present("View Tools", m.mode_tools_text.as_deref(), |t| {
            items.mode_tools_item.set_text(t)
        });
        set_menu_text_if_present("Live Caption", m.caption_text.as_deref(), |t| {
            items.caption_item.set_text(t)
        });
        set_menu_text_if_present("Enter Full Screen", m.fullscreen_text.as_deref(), |t| {
            items.fullscreen_item.set_text(t)
        });
        if let Some(active_mode) = normalize_macos_menu_mode(m.active_mode.as_deref()) {
            apply_macos_view_mode_checkmarks(&items, active_mode);
        }

        set_menu_text_if_present("Minimize", m.minimize_text.as_deref(), |t| {
            items.minimize_item.set_text(t)
        });
        set_menu_text_if_present("Zoom", m.zoom_text.as_deref(), |t| {
            items.zoom_item.set_text(t)
        });
        set_menu_text_if_present(
            "Bring All to Front",
            m.bring_all_to_front_text.as_deref(),
            |t| items.bring_all_to_front_item.set_text(t),
        );

        set_menu_text_if_present("GitHub", m.github_text.as_deref(), |t| {
            items.github_item.set_text(t)
        });
        set_menu_text_if_present("Open Log Folder", m.open_logs_text.as_deref(), |t| {
            items.open_logs_item.set_text(t)
        });
        set_menu_text_if_present("Third-Party Notices", m.notices_text.as_deref(), |t| {
            items.notices_item.set_text(t)
        });
    }) {
        log::warn!("[Tray] Failed to schedule macOS app menu update on main thread: {err}");
    }
}

pub(crate) async fn update_tray_menu(
    app: tauri::AppHandle,
    update: TrayMenuUpdate,
) -> Result<(), String> {
    #[cfg(desktop)]
    {
        let Some(tray_state) = app.try_state::<TrayState>() else {
            return Ok(());
        };

        // Serialize menu rebuilds so concurrent frontend calls cannot install out-of-order
        // menus or leave TrayState holding orphaned MenuItem handles.
        let _update_guard = tray_state.menu_update_lock.lock().await;

        let (updated_texts, is_connected, is_rec) = {
            let mut inner = tray_state.inner.lock();
            inner.texts = merge_tray_texts(&inner.texts, &update);
            (
                inner.texts.clone(),
                tray_state.agent_connected.load(Ordering::SeqCst),
                tray_state.is_recording.load(Ordering::SeqCst),
            )
        };

        let status_text = format_tray_status_menu_text(&updated_texts, is_rec, is_connected);

        let built = build_tray_menu(
            &app,
            BuildTrayMenuArgs {
                status_text: &status_text,
                show_text: &update.show_text,
                caption_text: &update.caption_text,
                caption_checked: update.caption_checked,
                settings_text: &update.settings_text,
                updates_text: &update.updates_text,
                stop_recording_text: &updated_texts.stop_recording,
                stop_recording_enabled: is_rec,
                disconnect_agent_text: &updated_texts.disconnect_agent,
                disconnect_agent_enabled: is_connected,
                quit_text: &update.quit_text,
            },
        )?;

        #[cfg(target_os = "macos")]
        let macos_app_menu = {
            let mut inner = tray_state.inner.lock();
            inner.status_item = built.status_item;
            inner.disconnect_item = built.disconnect_item;
            inner.stop_recording_item = built.stop_recording_item;
            if let Some(active_mode) = update
                .macos_app_menu
                .as_ref()
                .and_then(|m| normalize_macos_menu_mode(m.active_mode.as_deref()))
            {
                inner.macos_active_mode = active_mode;
            }
            inner.macos_app_menu.clone()
        };
        #[cfg(not(target_os = "macos"))]
        {
            let mut inner = tray_state.inner.lock();
            inner.status_item = built.status_item;
            inner.disconnect_item = built.disconnect_item;
            inner.stop_recording_item = built.stop_recording_item;
        }

        #[cfg(target_os = "macos")]
        apply_macos_app_menu_update(
            &app,
            macos_app_menu,
            update.caption_checked,
            update.updates_text.clone(),
            update.macos_app_menu,
        );

        if let Some(tray) = app.tray_by_id(MAIN_TRAY_ID) {
            tray.set_menu(Some(built.menu)).map_err(|e| e.to_string())?;
        }

        sync_tray_status_and_tooltip(&app);
    }
    Ok(())
}

pub(crate) fn setup_tray(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(desktop)]
    {
        use tauri::tray::TrayIconBuilder;

        #[cfg(target_os = "macos")]
        let macos_app_menu = setup_macos_app_menu(app)?;

        let default_texts = TrayTexts::default();
        let initial_status_text = format_tray_status_menu_text(&default_texts, false, false);
        let initial_tooltip = format_tray_tooltip(&default_texts, false, false);

        let built = build_tray_menu(
            app,
            BuildTrayMenuArgs {
                status_text: &initial_status_text,
                show_text: DEFAULT_SHOW_LABEL,
                caption_text: DEFAULT_CAPTION_LABEL,
                caption_checked: false,
                settings_text: DEFAULT_SETTINGS_LABEL,
                updates_text: DEFAULT_UPDATES_LABEL,
                stop_recording_text: DEFAULT_STOP_RECORDING_LABEL,
                stop_recording_enabled: false,
                disconnect_agent_text: DEFAULT_DISCONNECT_AGENT_LABEL,
                disconnect_agent_enabled: false,
                quit_text: DEFAULT_QUIT_LABEL,
            },
        )
        .map_err(std::io::Error::other)?;

        let tray_state = TrayState {
            inner: Arc::new(parking_lot::Mutex::new(TrayInner {
                status_item: built.status_item,
                disconnect_item: built.disconnect_item,
                stop_recording_item: built.stop_recording_item,
                #[cfg(target_os = "macos")]
                macos_app_menu,
                #[cfg(target_os = "macos")]
                macos_active_mode: "create",
                texts: default_texts,
            })),
            menu_update_lock: Arc::new(tokio::sync::Mutex::new(())),
            agent_connected: Arc::new(AtomicBool::new(false)),
            is_recording: Arc::new(AtomicBool::new(false)),
        };
        app.manage(tray_state);

        let icon = load_platform_tray_icon(false)?;

        let mut builder = TrayIconBuilder::with_id(MAIN_TRAY_ID)
            .icon(icon)
            .tooltip(initial_tooltip)
            .menu(&built.menu)
            // On macOS, status bar extras open their menu on left-click;
            // on Windows/Linux, left-click restores the main window and right-click opens the menu.
            .show_menu_on_left_click(cfg!(target_os = "macos"))
            .on_menu_event(move |app, event| match event.id.as_ref() {
                "show" => {
                    crate::app::window::show_main_window(app);
                }
                "toggle_caption" => {
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.emit(TRAY_TOGGLE_CAPTION_EVENT, ());
                    }
                }
                "settings" => {
                    crate::app::window::show_main_window(app);
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.emit(TRAY_OPEN_SETTINGS_EVENT, ());
                    }
                }
                "check_updates" => {
                    crate::app::window::show_main_window(app);
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.emit(TRAY_CHECK_UPDATES_EVENT, ());
                    }
                }
                "quit" => {
                    if let Some(window) = app.get_webview_window("main") {
                        // Do not pop open a hidden window before quitGuard confirms active tasks.
                        let _ = window.emit(TRAY_REQUEST_QUIT_EVENT, ());
                    } else {
                        app.exit(0);
                    }
                }
                "disconnect_agent" => {
                    crate::platform::agent_control::disconnect_all_agents(app);
                }
                "stop_recording" => {
                    crate::platform::agent_control::stop_recording_from_tray(app);
                }
                "file_new" => {
                    crate::app::window::show_main_window(app);
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.emit(TRAY_FILE_NEW_EVENT, ());
                    }
                }
                "file_import" => {
                    crate::app::window::show_main_window(app);
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.emit(TRAY_FILE_IMPORT_EVENT, ());
                    }
                }
                id if resolve_macos_menu_view_mode(id).is_some() => {
                    if let Some(mode) = resolve_macos_menu_view_mode(id) {
                        // muda toggles CheckMenuItem state unconditionally before firing MenuEvent;
                        // restore the last synced active mode immediately so blocked or same-mode
                        // clicks never leave checkmarks out of sync with the frontend.
                        #[cfg(target_os = "macos")]
                        restore_macos_view_mode_checkmarks(app);
                        crate::app::window::show_main_window(app);
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.emit(TRAY_VIEW_MODE_EVENT, mode);
                        }
                    }
                }
                "help_github" => {
                    let app_handle = app.clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        use tauri_plugin_opener::OpenerExt;
                        if let Err(err) = app_handle.opener().open_url(SONA_REPO_URL, None::<&str>)
                        {
                            log::warn!("[Tray] Failed to open repository URL: {err}");
                        }
                    });
                }
                "help_logs" => {
                    let app_handle = app.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(err) =
                            crate::platform::runtime_status::open_log_folder(app_handle).await
                        {
                            log::warn!("[Tray] Failed to open log folder: {err}");
                        }
                    });
                }
                "help_notices" => {
                    let app_handle = app.clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        if let Err(err) =
                            crate::platform::runtime_status::open_third_party_notices(app_handle)
                        {
                            log::warn!("[Tray] Failed to open third-party notices: {err}");
                        }
                    });
                }
                _ => {}
            });

        #[cfg(target_os = "macos")]
        {
            builder = builder.icon_as_template(true);
        }

        #[cfg(not(target_os = "macos"))]
        {
            builder = builder.on_tray_icon_event(|tray, event| {
                use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
                let should_show = matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    }
                );

                if should_show {
                    crate::app::window::show_main_window(tray.app_handle());
                }
            });
        }

        let _tray = builder.build(app)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_update() -> TrayMenuUpdate {
        TrayMenuUpdate {
            show_text: "Show".to_string(),
            settings_text: "Settings".to_string(),
            updates_text: "Updates".to_string(),
            quit_text: "Quit".to_string(),
            caption_text: "Caption".to_string(),
            caption_checked: false,
            disconnect_agent_text: None,
            stop_recording_text: None,
            status_label_text: None,
            status_idle_text: None,
            status_recording_text: None,
            status_agent_connected_text: None,
            macos_app_menu: None,
        }
    }

    #[test]
    fn normalizes_macos_menu_mode_and_view_ids() {
        assert_eq!(normalize_macos_menu_mode(Some("create")), Some("create"));
        assert_eq!(
            normalize_macos_menu_mode(Some("  projects ")),
            Some("projects")
        );
        assert_eq!(normalize_macos_menu_mode(Some("tools")), Some("tools"));
        assert_eq!(normalize_macos_menu_mode(Some("invalid")), None);
        assert_eq!(normalize_macos_menu_mode(None), None);

        assert_eq!(
            resolve_macos_menu_view_mode("view_mode_create"),
            Some("create")
        );
        assert_eq!(
            resolve_macos_menu_view_mode("view_mode_projects"),
            Some("projects")
        );
        assert_eq!(
            resolve_macos_menu_view_mode("view_mode_tools"),
            Some("tools")
        );
        assert_eq!(resolve_macos_menu_view_mode("settings"), None);
    }

    #[test]
    fn filters_blank_macos_menu_labels() {
        assert_eq!(non_empty_menu_text(None), None);
        assert_eq!(non_empty_menu_text(Some("")), None);
        assert_eq!(non_empty_menu_text(Some("   \t  ")), None);
        assert_eq!(non_empty_menu_text(Some("  设置… ")), Some("设置…"));
    }

    #[test]
    fn deserializes_macos_app_menu_update_from_camel_case_json() {
        let json = r#"{
            "fileMenuTitle": "File",
            "editMenuTitle": "Edit",
            "viewMenuTitle": "View",
            "windowMenuTitle": "Window",
            "helpMenuTitle": "Help",
            "aboutText": "About Sona",
            "updatesText": "Check for Updates…",
            "settingsText": "Settings…",
            "servicesText": "Services",
            "hideText": "Hide Sona",
            "hideOthersText": "Hide Others",
            "showAllText": "Show All",
            "quitText": "Quit Sona",
            "newText": "New Recording",
            "importText": "Import Audio/Video…",
            "closeWindowText": "Close Window",
            "undoText": "Undo",
            "redoText": "Redo",
            "cutText": "Cut",
            "copyText": "Copy",
            "pasteText": "Paste",
            "selectAllText": "Select All",
            "modeCreateText": "Create",
            "modeProjectsText": "Projects",
            "modeToolsText": "Tools",
            "captionText": "Live Caption",
            "fullscreenText": "Enter Full Screen",
            "activeMode": "projects",
            "minimizeText": "Minimize",
            "zoomText": "Zoom",
            "bringAllToFrontText": "Bring All to Front",
            "githubText": "Sona on GitHub",
            "openLogsText": "Open Log Folder",
            "noticesText": "Third-Party Notices"
        }"#;
        let parsed: MacosAppMenuUpdate =
            serde_json::from_str(json).expect("camelCase menu payload should deserialize");
        assert_eq!(parsed.file_menu_title.as_deref(), Some("File"));
        assert_eq!(parsed.edit_menu_title.as_deref(), Some("Edit"));
        assert_eq!(parsed.view_menu_title.as_deref(), Some("View"));
        assert_eq!(parsed.window_menu_title.as_deref(), Some("Window"));
        assert_eq!(parsed.help_menu_title.as_deref(), Some("Help"));
        assert_eq!(parsed.about_text.as_deref(), Some("About Sona"));
        assert_eq!(parsed.updates_text.as_deref(), Some("Check for Updates…"));
        assert_eq!(parsed.settings_text.as_deref(), Some("Settings…"));
        assert_eq!(parsed.services_text.as_deref(), Some("Services"));
        assert_eq!(parsed.hide_text.as_deref(), Some("Hide Sona"));
        assert_eq!(parsed.hide_others_text.as_deref(), Some("Hide Others"));
        assert_eq!(parsed.show_all_text.as_deref(), Some("Show All"));
        assert_eq!(parsed.quit_text.as_deref(), Some("Quit Sona"));
        assert_eq!(parsed.new_text.as_deref(), Some("New Recording"));
        assert_eq!(parsed.import_text.as_deref(), Some("Import Audio/Video…"));
        assert_eq!(parsed.close_window_text.as_deref(), Some("Close Window"));
        assert_eq!(parsed.undo_text.as_deref(), Some("Undo"));
        assert_eq!(parsed.redo_text.as_deref(), Some("Redo"));
        assert_eq!(parsed.cut_text.as_deref(), Some("Cut"));
        assert_eq!(parsed.copy_text.as_deref(), Some("Copy"));
        assert_eq!(parsed.paste_text.as_deref(), Some("Paste"));
        assert_eq!(parsed.select_all_text.as_deref(), Some("Select All"));
        assert_eq!(parsed.mode_create_text.as_deref(), Some("Create"));
        assert_eq!(parsed.mode_projects_text.as_deref(), Some("Projects"));
        assert_eq!(parsed.mode_tools_text.as_deref(), Some("Tools"));
        assert_eq!(parsed.caption_text.as_deref(), Some("Live Caption"));
        assert_eq!(parsed.fullscreen_text.as_deref(), Some("Enter Full Screen"));
        assert_eq!(parsed.active_mode.as_deref(), Some("projects"));
        assert_eq!(parsed.minimize_text.as_deref(), Some("Minimize"));
        assert_eq!(parsed.zoom_text.as_deref(), Some("Zoom"));
        assert_eq!(
            parsed.bring_all_to_front_text.as_deref(),
            Some("Bring All to Front")
        );
        assert_eq!(parsed.github_text.as_deref(), Some("Sona on GitHub"));
        assert_eq!(parsed.open_logs_text.as_deref(), Some("Open Log Folder"));
        assert_eq!(parsed.notices_text.as_deref(), Some("Third-Party Notices"));
    }

    #[test]
    fn test_tray_state_flag_transitions() {
        let agent_connected = Arc::new(AtomicBool::new(false));
        let is_recording = Arc::new(AtomicBool::new(false));

        assert!(!agent_connected.load(Ordering::SeqCst));
        assert!(!is_recording.load(Ordering::SeqCst));

        agent_connected.store(true, Ordering::SeqCst);
        assert!(agent_connected.load(Ordering::SeqCst));

        is_recording.store(true, Ordering::SeqCst);
        assert!(is_recording.load(Ordering::SeqCst));

        agent_connected.store(false, Ordering::SeqCst);
        assert!(!agent_connected.load(Ordering::SeqCst));

        is_recording.store(false, Ordering::SeqCst);
        assert!(!is_recording.load(Ordering::SeqCst));
    }

    #[test]
    fn merge_tray_texts_updates_provided_fields_and_preserves_omitted_ones() {
        let initial = TrayTexts::default();
        let partial = TrayMenuUpdate {
            status_recording_text: Some("正在录音".to_string()),
            status_idle_text: Some("空闲".to_string()),
            stop_recording_text: Some("停止录音".to_string()),
            ..empty_update()
        };

        let merged = merge_tray_texts(&initial, &partial);
        assert_eq!(merged.status_label_template, "Status: {{status}}");
        assert_eq!(merged.status_idle, "空闲");
        assert_eq!(merged.status_recording, "正在录音");
        assert_eq!(merged.status_agent_connected, "Agent Connected");
        assert_eq!(merged.stop_recording, "停止录音");
        assert_eq!(merged.disconnect_agent, "Disconnect Agent");

        let next_partial = TrayMenuUpdate {
            disconnect_agent_text: Some("断开 Agent".to_string()),
            ..empty_update()
        };
        let merged_next = merge_tray_texts(&merged, &next_partial);
        assert_eq!(merged_next.stop_recording, "停止录音");
        assert_eq!(merged_next.disconnect_agent, "断开 Agent");
    }

    #[test]
    fn formats_status_and_tooltip_for_idle_and_active_states() {
        let texts = TrayTexts::default();

        assert_eq!(format_tray_tooltip(&texts, false, false), "Sona");
        assert_eq!(
            format_tray_status_menu_text(&texts, false, false),
            "Status: Idle"
        );

        assert_eq!(format_tray_tooltip(&texts, true, false), "Sona · Recording");
        assert_eq!(
            format_tray_status_menu_text(&texts, true, false),
            "Status: Recording"
        );

        assert_eq!(
            format_tray_tooltip(&texts, false, true),
            "Sona · Agent Connected"
        );
        assert_eq!(
            format_tray_status_menu_text(&texts, false, true),
            "Status: Agent Connected"
        );

        assert_eq!(
            format_tray_tooltip(&texts, true, true),
            "Sona · Recording · Agent Connected"
        );
        assert_eq!(
            format_tray_status_menu_text(&texts, true, true),
            "Status: Recording · Agent Connected"
        );
    }

    #[test]
    fn formats_localized_status_without_placeholder_fallback() {
        let texts = TrayTexts {
            status_label_template: "状态：{{status}}".to_string(),
            status_idle: "空闲".to_string(),
            status_recording: "正在录音".to_string(),
            status_agent_connected: "Agent 已连接".to_string(),
            ..TrayTexts::default()
        };

        assert_eq!(
            format_tray_status_menu_text(&texts, false, false),
            "状态：空闲"
        );
        assert_eq!(format_tray_tooltip(&texts, true, false), "Sona · 正在录音");

        let fallback_texts = TrayTexts {
            status_label_template: "Status".to_string(),
            ..texts
        };
        assert_eq!(
            format_tray_status_menu_text(&fallback_texts, false, true),
            "Status: Agent 已连接"
        );
    }

    #[test]
    fn embedded_macos_tray_icons_decode_cleanly() {
        let template_icon =
            tauri::image::Image::from_bytes(include_bytes!("../../icons/tray-macos-template.png"))
                .expect("template icon should decode");
        assert_eq!((template_icon.width(), template_icon.height()), (44, 44));
        // AppKit template images expect pure black RGB channels with alpha mask.
        let mut has_opaque_pixel = false;
        for px in template_icon.rgba().as_chunks::<4>().0 {
            if px[3] > 0 {
                has_opaque_pixel = true;
                assert_eq!((px[0], px[1], px[2]), (0, 0, 0));
            }
        }
        assert!(has_opaque_pixel);

        let recording_icon =
            tauri::image::Image::from_bytes(include_bytes!("../../icons/tray-macos-recording.png"))
                .expect("recording icon should decode");
        assert_eq!((recording_icon.width(), recording_icon.height()), (44, 44));
    }
}
