pub mod app;
pub mod commands;
pub mod integrations;
pub mod platform;
pub mod services;

use tauri::{Emitter, Manager};

#[derive(Debug, thiserror::Error)]
pub enum DesktopTypescriptBindingError {
    #[error(transparent)]
    Binding(#[from] sona_ts_bind::TypescriptBindingError),

    #[error("Failed to write TypeScript bindings: {0}")]
    Write(#[from] std::io::Error),
}

/// Initializes and runs the Tauri application.
///
/// Sets up the download state, plugins (opener, dialog, fs, shell, http),
/// and registers invoke handlers.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if let Err(e) = run_app() {
        panic!("error while running tauri application: {:?}", e);
    }
}

#[cfg(debug_assertions)]
fn export_typescript_bindings() -> Result<(), DesktopTypescriptBindingError> {
    let bindings_path = typescript_bindings_path();
    export_typescript_bindings_to(&bindings_path)?;
    Ok(())
}

pub fn export_typescript_bindings_to(
    bindings_path: &std::path::Path,
) -> Result<bool, DesktopTypescriptBindingError> {
    let generated_bindings = sona_ts_bind::render_desktop_typescript_bindings()?;
    write_bindings_if_changed(bindings_path, generated_bindings.as_bytes()).map_err(Into::into)
}

fn typescript_bindings_path() -> std::path::PathBuf {
    sona_ts_bind::desktop_bindings_output("frontend")
}

fn write_bindings_if_changed(
    path: &std::path::Path,
    generated_bindings: &[u8],
) -> std::io::Result<bool> {
    match std::fs::read(path) {
        Ok(existing_bindings) if existing_bindings == generated_bindings => Ok(false),
        Ok(_) => {
            std::fs::write(path, generated_bindings)?;
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::write(path, generated_bindings)?;
            Ok(true)
        }
        Err(error) => Err(error),
    }
}

pub fn run_app() -> Result<(), tauri::Error> {
    let app_settings = crate::app::settings::AppSettings::new();
    let log_level_filter = app_settings.log_level_filter();

    // Enable browser reload, devtools, and right-click context menu in debug builds;
    // block them in production builds for a native desktop application experience.
    #[cfg(debug_assertions)]
    let prevent_default = tauri_plugin_prevent_default::debug();
    #[cfg(not(debug_assertions))]
    let prevent_default = tauri_plugin_prevent_default::Builder::new().build();

    #[cfg(debug_assertions)]
    export_typescript_bindings().expect("Failed to export typescript bindings");

    let app = tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(tauri_plugin_log::log::LevelFilter::Trace)
                .filter(move |metadata| log_level_filter.should_log(metadata))
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(5))
                .max_file_size(10 * 1024 * 1024) // 10MB
                .clear_targets()
                .targets([
                    tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::LogDir {
                        file_name: Some("appsona".to_string()),
                    }),
                    tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout),
                ])
                .format(|out, message, record| {
                    out.finish(format_args!(
                        "{}",
                        crate::platform::logging::format_record(&message.to_string(), record)
                    ));
                })
                .build(),
        )
        .setup(crate::app::setup::init)
        .on_menu_event(|app, event| {
            #[cfg(target_os = "linux")]
            crate::platform::system::handle_linux_system_menu_event(app, event.id.as_ref());
            #[cfg(not(target_os = "linux"))]
            let _ = (app, event);
        })
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                let app = window.app_handle();
                let state = app.state::<crate::app::settings::AppSettings>();
                let minimize = state.minimize_to_tray();

                match crate::app::settings::resolve_main_window_close_action(
                    window.label(),
                    minimize,
                ) {
                    crate::app::settings::MainWindowCloseAction::Ignore => {}
                    crate::app::settings::MainWindowCloseAction::HideToTray => {
                        crate::app::window::hide_main_window_to_tray(window);
                        api.prevent_close();
                    }
                    crate::app::settings::MainWindowCloseAction::RequestQuit => {
                        api.prevent_close();
                        let _ = window.emit(crate::app::tray::TRAY_REQUEST_QUIT_EVENT, ());
                    }
                }
            }
            tauri::WindowEvent::Destroyed => {
                #[cfg(target_os = "macos")]
                if window.label() == crate::app::window::MAIN_WINDOW_LABEL {
                    crate::platform::system::cleanup_macos_traffic_lights(window);
                }
            }
            _ => {}
        })
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_denylist(&["voice-typing", "caption"])
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::all()
                        .difference(tauri_plugin_window_state::StateFlags::VISIBLE),
                )
                .build(),
        )
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            let should_stay_silent = matches!(
                crate::app::window::parse_launch_visibility_from_args(&args),
                Some(crate::app::window::LaunchVisibility::Silent)
            );
            if !should_stay_silent {
                crate::app::window::show_main_window(app);
            }
        }))
        .plugin(tauri_plugin_deep_link::init())
        .manage(crate::app::server::ApiServerController::default())
        .manage(app_settings)
        .manage(crate::commands::network::PendingAppUpdateState::default())
        .manage(crate::app::window_state::AuxWindowStateStore::default())
        .manage(crate::platform::automation_runtime::AutomationRuntimeState::default())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_http::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(prevent_default)
        .invoke_handler(crate::commands::get_handlers())
        .build(tauri::generate_context!())?;

    app.run(|app_handle, event| {
        if let tauri::RunEvent::ExitRequested { code, .. } = &event
            && *code == Some(tauri::RESTART_EXIT_CODE)
            && let Some(pending) =
                app_handle.try_state::<crate::commands::network::PendingAppUpdateState>()
        {
            pending.mark_restart_requested();
        }
        if matches!(event, tauri::RunEvent::Exit) {
            crate::commands::network::apply_staged_update_on_exit(app_handle);
        }
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen {
            has_visible_windows,
            ..
        } = event
        {
            let should_restore = app_handle
                .get_webview_window(crate::app::window::MAIN_WINDOW_LABEL)
                .is_some_and(|w| {
                    crate::app::window::should_restore_main_window_on_reopen(
                        has_visible_windows,
                        w.is_visible().unwrap_or(false),
                        w.is_minimized().unwrap_or(false),
                    )
                });
            if should_restore {
                crate::app::window::show_main_window(app_handle);
            }
        }
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        export_typescript_bindings_to, typescript_bindings_path, write_bindings_if_changed,
    };
    use std::fs;

    #[test]
    fn resolves_typescript_binding_path_through_the_ts_adapter() {
        assert_eq!(
            typescript_bindings_path(),
            std::path::PathBuf::from("frontend").join("src/bindings.ts")
        );
    }

    #[test]
    fn writes_bindings_only_when_generated_content_changes() {
        let directory = tempfile::tempdir().unwrap();
        let bindings_path = directory.path().join("bindings.ts");
        fs::write(&bindings_path, b"existing bindings").unwrap();

        assert!(!write_bindings_if_changed(&bindings_path, b"existing bindings").unwrap());
        assert_eq!(fs::read(&bindings_path).unwrap(), b"existing bindings");

        assert!(write_bindings_if_changed(&bindings_path, b"updated bindings").unwrap());
        assert_eq!(fs::read(&bindings_path).unwrap(), b"updated bindings");
    }

    #[test]
    fn exports_registered_core_types_to_a_requested_path() {
        let directory = tempfile::tempdir().unwrap();
        let bindings_path = directory.path().join("bindings.ts");

        assert!(export_typescript_bindings_to(&bindings_path).unwrap());

        let bindings = fs::read_to_string(bindings_path).unwrap();
        assert!(bindings.contains("export type DashboardSnapshotDomainModel"));
    }
}
