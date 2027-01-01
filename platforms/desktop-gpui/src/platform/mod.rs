pub mod autostart;
pub mod icon;
pub mod tray;
pub mod updater;

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const WINDOW_STATE_FILE: &str = "gpui-window-state.json";
const INSTANCE_LOCK_FILE: &str = "sona-gpui.lock";

/// Cross-platform single-instance file lock guard (Windows, macOS, Linux).
/// Keeps an exclusive OS file lock open for the lifetime of the app process.
pub struct SingleInstanceGuard {
    _file: File,
    path: PathBuf,
}

impl SingleInstanceGuard {
    pub fn try_acquire(data_dir: &Path) -> Result<Self, std::io::Error> {
        std::fs::create_dir_all(data_dir)?;
        let path = data_dir.join(INSTANCE_LOCK_FILE);
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&path)?;
        file.try_lock().map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                format!("Another Sona GPUI instance is already running: {err}"),
            )
        })?;
        Ok(Self { _file: file, path })
    }

    pub fn lock_path(&self) -> &Path {
        &self.path
    }
}

/// Identifies the current OS desktop display backend (Windows, macOS, Linux Wayland/X11).
pub fn platform_display_backend() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "windows-directx"
    }
    #[cfg(target_os = "macos")]
    {
        "macos-metal"
    }
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var("XDG_SESSION_TYPE")
                .map(|v| v.eq_ignore_ascii_case("wayland"))
                .unwrap_or(false)
        {
            "linux-wayland"
        } else {
            "linux-x11"
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        "other"
    }
}

/// Persisted main window geometry saved inside Sona's default config directory.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PersistedWindowGeometry {
    pub width: f32,
    pub height: f32,
    pub is_maximized: bool,
}

impl Default for PersistedWindowGeometry {
    fn default() -> Self {
        Self {
            width: 1280.0,
            height: 820.0,
            is_maximized: false,
        }
    }
}

impl PersistedWindowGeometry {
    pub fn clamped(self) -> Self {
        Self {
            width: self.width.clamp(920.0, 3840.0),
            height: self.height.clamp(620.0, 2160.0),
            is_maximized: self.is_maximized,
        }
    }
}

pub fn load_window_geometry(config_dir: &Path) -> PersistedWindowGeometry {
    let path = config_dir.join(WINDOW_STATE_FILE);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<PersistedWindowGeometry>(&raw).ok())
        .map(PersistedWindowGeometry::clamped)
        .unwrap_or_default()
}

pub fn save_window_geometry(
    config_dir: &Path,
    geometry: PersistedWindowGeometry,
) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(config_dir)?;
    let path = config_dir.join(WINDOW_STATE_FILE);
    let json = serde_json::to_string_pretty(&geometry.clamped()).map_err(std::io::Error::other)?;
    std::fs::write(path, json)
}

pub fn open_in_system(target: &Path) -> Result<(), std::io::Error> {
    open::that(target)
}

pub fn open_external_url(url: &str) -> Result<(), std::io::Error> {
    open::that(url)
}

pub fn window_options_for_app(
    geometry: PersistedWindowGeometry,
    cx: &mut gpui_kit::App,
) -> gpui_kit::WindowOptions {
    use gpui_kit::component::TitleBar;
    use gpui_kit::{Bounds, Size, WindowBounds, WindowOptions, px, size};

    let clamped = geometry.clamped();
    let window_bounds = if clamped.is_maximized {
        WindowBounds::Maximized(Bounds::centered(
            None,
            size(px(clamped.width), px(clamped.height)),
            cx,
        ))
    } else {
        WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(clamped.width), px(clamped.height)),
            cx,
        ))
    };

    let mut titlebar = TitleBar::title_bar_options();
    titlebar.title = Some("Sona".into());

    WindowOptions {
        window_bounds: Some(window_bounds),
        titlebar: Some(titlebar),
        window_min_size: Some(Size {
            width: px(920.0),
            height: px(620.0),
        }),
        ..WindowOptions::default()
    }
}

pub fn install_native_menus(cx: &mut gpui_kit::App) {
    use crate::app::actions::{
        OpenSettings, Quit, SwitchModeCreate, SwitchModeProjects, SwitchModeTools, ToggleTheme,
    };
    use crate::i18n::tr;
    use gpui_kit::{Menu, MenuItem};

    cx.set_menus(vec![
        Menu {
            name: "Sona".into(),
            items: vec![
                MenuItem::action(tr("header.settings", "Settings"), OpenSettings),
                MenuItem::separator(),
                MenuItem::action(tr("tray.quit", "Quit Sona"), Quit),
            ],
            disabled: false,
        },
        Menu {
            name: tr("menu.view", "View"),
            items: vec![
                MenuItem::action(tr("nav.create", "Create"), SwitchModeCreate),
                MenuItem::action(tr("nav.projects", "Projects"), SwitchModeProjects),
                MenuItem::action(tr("nav.tools", "Tools"), SwitchModeTools),
                MenuItem::separator(),
                MenuItem::action(tr("settings.theme", "Toggle Theme"), ToggleTheme),
            ],
            disabled: false,
        },
    ]);
}

pub fn config_state_path(config_dir: &Path) -> PathBuf {
    config_dir.join(WINDOW_STATE_FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_and_clamps_window_geometry() {
        let temp = tempfile::tempdir().unwrap();
        let saved = PersistedWindowGeometry {
            width: 400.0,
            height: 10000.0,
            is_maximized: false,
        };
        save_window_geometry(temp.path(), saved).unwrap();
        let loaded = load_window_geometry(temp.path());
        assert_eq!(loaded.width, 920.0);
        assert_eq!(loaded.height, 2160.0);
    }

    #[test]
    fn single_instance_guard_prevents_duplicate_locks_and_releases_on_drop() {
        let temp = tempfile::tempdir().unwrap();
        let first = SingleInstanceGuard::try_acquire(temp.path()).unwrap();
        assert!(SingleInstanceGuard::try_acquire(temp.path()).is_err());
        drop(first);
        let second = SingleInstanceGuard::try_acquire(temp.path()).unwrap();
        assert!(second.lock_path().exists());
    }
}
