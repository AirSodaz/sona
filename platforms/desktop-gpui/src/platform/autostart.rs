//! Cross-platform Auto-Start on login (Windows Registry Run key, macOS
//! LaunchAgent plist, Linux XDG autostart `.desktop`) and silent-launch CLI
//! flag parity with `platforms/desktop/src/app/window.rs`.

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchVisibility {
    Silent,
    Focus,
}

/// Parses `--silent`, `--minimized`, `--hidden`, `--focus`, and `sona://`
/// query parameters verbatim from process arguments.
pub fn parse_launch_visibility_from_args(
    args: impl IntoIterator<Item = impl AsRef<str>>,
) -> Option<LaunchVisibility> {
    let mut silent_flag = false;

    for arg in args {
        let raw = arg.as_ref().trim();
        let lower = raw.to_lowercase();

        if lower == "--focus"
            || lower == "--focus=true"
            || lower == "--focus=1"
            || lower == "--silent=false"
        {
            return Some(LaunchVisibility::Focus);
        }

        if lower == "--silent"
            || lower == "--minimized"
            || lower == "--hidden"
            || lower == "--silent=true"
            || lower == "--silent=1"
        {
            silent_flag = true;
        }

        let is_sona_url = lower.starts_with("sona://")
            || (lower.contains("://")
                && lower
                    .split("://")
                    .next()
                    .is_some_and(|scheme| scheme == "sona"));

        if is_sona_url && let Some((_, query_part)) = raw.split_once('?') {
            let query_str = query_part.split('#').next().unwrap_or(query_part);
            for param in query_str.split('&') {
                if param.is_empty() {
                    continue;
                }
                let (k, v) = match param.split_once('=') {
                    Some((k, v)) => (k.trim().to_lowercase(), v.trim().to_lowercase()),
                    None => (param.trim().to_lowercase(), String::new()),
                };

                if (k == "focus" && (v == "true" || v == "1"))
                    || (k == "silent" && (v == "false" || v == "0"))
                {
                    return Some(LaunchVisibility::Focus);
                }
                if k == "silent" && (v == "true" || v == "1") {
                    silent_flag = true;
                }
            }
        }
    }

    if silent_flag {
        Some(LaunchVisibility::Silent)
    } else {
        None
    }
}

/// Decides whether the main window should start hidden in the system tray.
pub fn should_start_silently_from_args_and_config(
    args: impl IntoIterator<Item = impl AsRef<str>>,
    config: Option<&serde_json::Value>,
) -> bool {
    let args: Vec<String> = args
        .into_iter()
        .map(|s| s.as_ref().trim().to_string())
        .collect();

    if let Some(visibility) = parse_launch_visibility_from_args(&args) {
        return matches!(visibility, LaunchVisibility::Silent);
    }

    if args
        .iter()
        .any(|arg| arg.eq_ignore_ascii_case("--autostart"))
    {
        return config.is_some_and(|config| {
            let auto_start = config
                .get("autoStart")
                .or_else(|| config.get("auto_start"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let silent_start = config
                .get("silentStart")
                .or_else(|| config.get("silent_start"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let minimize_to_tray = config
                .get("minimizeToTrayOnExit")
                .or_else(|| config.get("minimize_to_tray_on_exit"))
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            auto_start && silent_start && minimize_to_tray
        });
    }

    false
}

/// Formats the Windows Run-key command line value for the given executable.
pub fn format_windows_run_command(exe_path: &Path) -> String {
    format!("\"{}\" --autostart", exe_path.display())
}

/// Formats a macOS LaunchAgent plist for auto-start.
pub fn format_macos_launch_agent_plist(exe_path: &Path) -> String {
    let escaped = exe_path
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.asoda.sona</string>
    <key>ProgramArguments</key>
    <array>
        <string>{escaped}</string>
        <string>--autostart</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#
    )
}

/// Formats a Linux XDG `.desktop` autostart entry.
pub fn format_linux_desktop_entry(exe_path: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Sona\nExec=\"{}\" --autostart\nX-GNOME-Autostart-enabled=true\n",
        exe_path.display()
    )
}

/// Queries the OS for whether Sona is currently registered to start at login.
pub fn is_autostart_enabled() -> bool {
    #[cfg(target_os = "windows")]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        hkcu.open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
            .ok()
            .and_then(|key| key.get_value::<String, _>("Sona").ok())
            .is_some_and(|v| !v.trim().is_empty())
    }

    #[cfg(target_os = "macos")]
    {
        macos_launch_agent_path().is_some_and(|p| p.exists())
    }

    #[cfg(target_os = "linux")]
    {
        linux_autostart_desktop_path().is_some_and(|p| p.exists())
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        false
    }
}

/// Enables or disables Sona's login auto-start registration with the OS.
pub fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    let exe_path = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;

    #[cfg(target_os = "windows")]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
            .map_err(|e| format!("failed to open Windows Run registry key: {e}"))?;

        if enabled {
            let cmd = format_windows_run_command(&exe_path);
            key.set_value("Sona", &cmd)
                .map_err(|e| format!("failed to write Windows Run value: {e}"))?;
        } else {
            let _ = key.delete_value("Sona");
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let path = macos_launch_agent_path()
            .ok_or_else(|| "could not resolve macOS LaunchAgents path".to_string())?;
        if enabled {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&path, format_macos_launch_agent_plist(&exe_path))
                .map_err(|e| e.to_string())?;
        } else if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    {
        let path = linux_autostart_desktop_path()
            .ok_or_else(|| "could not resolve Linux XDG autostart path".to_string())?;
        if enabled {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&path, format_linux_desktop_entry(&exe_path))
                .map_err(|e| e.to_string())?;
        } else if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
        Ok(())
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = (enabled, exe_path);
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn macos_launch_agent_path() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(|h| {
        std::path::PathBuf::from(h)
            .join("Library")
            .join("LaunchAgents")
            .join("com.asoda.sona.plist")
    })
}

#[cfg(target_os = "linux")]
fn linux_autostart_desktop_path() -> Option<std::path::PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        Some(
            std::path::PathBuf::from(xdg)
                .join("autostart")
                .join("sona.desktop"),
        )
    } else {
        std::env::var_os("HOME").map(|h| {
            std::path::PathBuf::from(h)
                .join(".config")
                .join("autostart")
                .join("sona.desktop")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_silent_focus_and_deep_link_flags() {
        assert_eq!(
            parse_launch_visibility_from_args(["sona", "--silent"]),
            Some(LaunchVisibility::Silent)
        );
        assert_eq!(
            parse_launch_visibility_from_args(["sona", "--silent", "--focus"]),
            Some(LaunchVisibility::Focus)
        );
        assert_eq!(
            parse_launch_visibility_from_args(["sona", "sona://open?silent=1"]),
            Some(LaunchVisibility::Silent)
        );
        assert_eq!(
            parse_launch_visibility_from_args(["sona", "sona://open?focus=true"]),
            Some(LaunchVisibility::Focus)
        );
    }

    #[test]
    fn autostart_honors_config_for_silent_launch() {
        let cfg = json!({
            "autoStart": true,
            "silentStart": true,
            "minimizeToTrayOnExit": true
        });
        assert!(should_start_silently_from_args_and_config(
            ["sona", "--autostart"],
            Some(&cfg)
        ));
        assert!(!should_start_silently_from_args_and_config(
            ["sona"],
            Some(&cfg)
        ));

        let cfg_no_silent = json!({
            "autoStart": true,
            "silentStart": false,
            "minimizeToTrayOnExit": true
        });
        assert!(!should_start_silently_from_args_and_config(
            ["sona", "--autostart"],
            Some(&cfg_no_silent)
        ));
    }

    #[test]
    fn formats_platform_autostart_entries() {
        let p = Path::new("/Applications/Sona.app/Contents/MacOS/sona");
        assert!(format_windows_run_command(p).ends_with("--autostart"));
        assert!(format_macos_launch_agent_plist(p).contains("<string>--autostart</string>"));
        assert!(format_linux_desktop_entry(p).contains("X-GNOME-Autostart-enabled=true"));
    }
}
