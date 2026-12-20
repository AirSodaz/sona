//! Native Linux popup window menu for the frameless main window.
//!
//! Uses Tauri's built-in `tauri::menu` + `ContextMenu::popup` so GTK renders a
//! native context menu with zero extra Cargo dependencies.

#[cfg(any(target_os = "linux", test))]
pub const WINDOW_MENU_MINIMIZE_ID: &str = "sona.window.minimize";
#[cfg(any(target_os = "linux", test))]
pub const WINDOW_MENU_TOGGLE_MAXIMIZE_ID: &str = "sona.window.toggle_maximize";
#[cfg(any(target_os = "linux", test))]
pub const WINDOW_MENU_ALWAYS_ON_TOP_ID: &str = "sona.window.always_on_top";
#[cfg(any(target_os = "linux", test))]
pub const WINDOW_MENU_CLOSE_ID: &str = "sona.window.close";

#[cfg(any(target_os = "linux", test))]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedSystemMenuLabels {
    pub minimize: String,
    pub toggle_maximize: String,
    pub always_on_top: String,
    pub close: String,
}

#[cfg(any(target_os = "linux", test))]
fn non_empty_or(value: Option<&str>, fallback: &str) -> String {
    match value.map(str::trim) {
        Some(text) if !text.is_empty() => text.to_string(),
        _ => fallback.to_string(),
    }
}

#[cfg(any(target_os = "linux", test))]
pub fn resolve_menu_labels(
    labels: Option<&super::windows_chrome::SystemMenuLabels>,
    is_maximized: bool,
) -> ResolvedSystemMenuLabels {
    let toggle_maximize = if is_maximized {
        non_empty_or(labels.and_then(|l| l.restore.as_deref()), "Restore")
    } else {
        non_empty_or(labels.and_then(|l| l.maximize.as_deref()), "Maximize")
    };
    ResolvedSystemMenuLabels {
        minimize: non_empty_or(labels.and_then(|l| l.minimize.as_deref()), "Minimize"),
        toggle_maximize,
        always_on_top: non_empty_or(
            labels.and_then(|l| l.always_on_top.as_deref()),
            "Always on Top",
        ),
        close: non_empty_or(labels.and_then(|l| l.close.as_deref()), "Close"),
    }
}

#[cfg(any(target_os = "linux", test))]
pub fn is_window_system_menu_id(id: &str) -> bool {
    matches!(
        id,
        WINDOW_MENU_MINIMIZE_ID
            | WINDOW_MENU_TOGGLE_MAXIMIZE_ID
            | WINDOW_MENU_ALWAYS_ON_TOP_ID
            | WINDOW_MENU_CLOSE_ID
    )
}

#[cfg(target_os = "linux")]
pub fn show_linux_system_menu<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
    labels: Option<&super::windows_chrome::SystemMenuLabels>,
) -> Result<(), String> {
    let window_for_menu = window.clone();
    let owned_labels = labels.cloned();

    window
        .run_on_main_thread(move || {
            if let Err(error) = popup_linux_system_menu(&window_for_menu, owned_labels.as_ref()) {
                log::warn!("[LinuxChrome] Failed to open native window menu: {error}");
            }
        })
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
fn popup_linux_system_menu<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
    labels: Option<&super::windows_chrome::SystemMenuLabels>,
) -> Result<(), String> {
    use tauri::menu::{CheckMenuItem, ContextMenu, Menu, MenuItem, PredefinedMenuItem};

    let is_maximized = window.is_maximized().unwrap_or(false);
    let is_always_on_top = window.is_always_on_top().unwrap_or(false);
    let text = resolve_menu_labels(labels, is_maximized);

    let minimize = MenuItem::with_id(
        window,
        WINDOW_MENU_MINIMIZE_ID,
        &text.minimize,
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let toggle_maximize = MenuItem::with_id(
        window,
        WINDOW_MENU_TOGGLE_MAXIMIZE_ID,
        &text.toggle_maximize,
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let always_on_top = CheckMenuItem::with_id(
        window,
        WINDOW_MENU_ALWAYS_ON_TOP_ID,
        &text.always_on_top,
        true,
        is_always_on_top,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let separator = PredefinedMenuItem::separator(window).map_err(|e| e.to_string())?;
    let close = MenuItem::with_id(
        window,
        WINDOW_MENU_CLOSE_ID,
        &text.close,
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;

    let menu = Menu::with_items(
        window,
        &[
            &minimize,
            &toggle_maximize,
            &always_on_top,
            &separator,
            &close,
        ],
    )
    .map_err(|e| e.to_string())?;

    menu.popup(window.as_ref().window())
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
pub fn handle_linux_system_menu_event<R: tauri::Runtime>(app: &tauri::AppHandle<R>, menu_id: &str) {
    use tauri::Manager;

    if !is_window_system_menu_id(menu_id) {
        return;
    }
    let Some(window) = app.get_webview_window(crate::app::window::MAIN_WINDOW_LABEL) else {
        return;
    };

    match menu_id {
        WINDOW_MENU_MINIMIZE_ID => {
            let _ = window.minimize();
        }
        WINDOW_MENU_TOGGLE_MAXIMIZE_ID => {
            if window.is_maximized().unwrap_or(false) {
                let _ = window.unmaximize();
            } else {
                let _ = window.maximize();
            }
        }
        WINDOW_MENU_ALWAYS_ON_TOP_ID => {
            let next = !window.is_always_on_top().unwrap_or(false);
            let _ = window.set_always_on_top(next);
        }
        WINDOW_MENU_CLOSE_ID => {
            let _ = window.close();
        }
        _ => {}
    }
}

#[cfg(not(target_os = "linux"))]
#[allow(dead_code)]
pub fn handle_linux_system_menu_event<R: tauri::Runtime>(
    _app: &tauri::AppHandle<R>,
    _menu_id: &str,
) {
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::system::SystemMenuLabels;

    #[test]
    fn resolves_default_labels_for_restored_and_maximized_windows() {
        let restored = resolve_menu_labels(None, false);
        assert_eq!(restored.minimize, "Minimize");
        assert_eq!(restored.toggle_maximize, "Maximize");
        assert_eq!(restored.always_on_top, "Always on Top");
        assert_eq!(restored.close, "Close");

        let maximized = resolve_menu_labels(None, true);
        assert_eq!(maximized.toggle_maximize, "Restore");
    }

    #[test]
    fn resolves_custom_localized_labels_and_falls_back_on_blank() {
        let custom = SystemMenuLabels {
            restore: Some("还原".to_string()),
            maximize: Some("最大化".to_string()),
            minimize: Some("  ".to_string()),
            always_on_top: Some("置顶".to_string()),
            close: Some("关闭".to_string()),
        };

        let resolved = resolve_menu_labels(Some(&custom), true);
        assert_eq!(resolved.minimize, "Minimize");
        assert_eq!(resolved.toggle_maximize, "还原");
        assert_eq!(resolved.always_on_top, "置顶");
        assert_eq!(resolved.close, "关闭");
    }

    #[test]
    fn recognizes_only_window_system_menu_ids() {
        assert!(is_window_system_menu_id(WINDOW_MENU_MINIMIZE_ID));
        assert!(is_window_system_menu_id(WINDOW_MENU_TOGGLE_MAXIMIZE_ID));
        assert!(is_window_system_menu_id(WINDOW_MENU_ALWAYS_ON_TOP_ID));
        assert!(is_window_system_menu_id(WINDOW_MENU_CLOSE_ID));
        assert!(!is_window_system_menu_id("tray.quit"));
    }
}
