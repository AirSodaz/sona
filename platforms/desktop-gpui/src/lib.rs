rust_i18n::i18n!("locales", fallback = "en");

pub mod app;
pub mod assets;
pub mod components;
pub mod i18n;
pub mod overlays;
pub mod platform;
pub mod projects;
pub mod runtime;
pub mod settings;
pub mod theme;
pub mod tools;
pub mod transcript;
pub mod workspace;

use std::sync::Arc;

use gpui_kit::{AppContext as _, TaskExt as _};
use sona_desktop_runtime::DesktopRuntime;

use crate::app::SonaShell;
use crate::app::actions::bind_global_keys;
use crate::assets::SonaAssets;
use crate::i18n::set_locale;
use crate::platform::{install_native_menus, load_window_geometry, window_options_for_app};
use crate::runtime::{
    AppState, GpuiEventBus, RuntimeGlobal, TokioRuntimeGlobal, attach_event_pump,
};
use crate::theme::apply_sona_theme;

/// Launches the Sona GPUI desktop application.
pub fn run() {
    let tokio_global =
        TokioRuntimeGlobal::new().expect("Failed to initialize shared Tokio runtime");
    let event_bus = GpuiEventBus::new();

    let runtime = DesktopRuntime::builder()
        .with_emitter(Arc::new(event_bus.clone()))
        .build()
        .ok()
        .map(Arc::new);

    let initial_geometry = runtime
        .as_deref()
        .map(|rt| load_window_geometry(rt.paths().default_data_dir()))
        .unwrap_or_default();

    gpui_kit::application()
        .with_assets(SonaAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            cx.set_global(tokio_global);
            if let Some(rt) = runtime.clone() {
                cx.set_global(RuntimeGlobal {
                    runtime: rt,
                    events: event_bus.clone(),
                });
            }

            bind_global_keys(cx);

            let initial_state = AppState::from_runtime(runtime.as_deref());
            let initial_pref = initial_state.theme_preference;
            let initial_locale = initial_state.locale;

            set_locale(initial_locale, cx);
            install_native_menus(cx);

            let app_state = cx.new(|_| initial_state);
            attach_event_pump(&event_bus, app_state.clone(), cx).detach();

            let options = window_options_for_app(initial_geometry, cx);
            gpui_kit::open_window(options, cx, move |window, cx| {
                apply_sona_theme(initial_pref, window.appearance(), cx);
                cx.new(|cx| SonaShell::new(app_state.clone(), window, cx))
            })
            .detach_and_log_err(cx);
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{TestAppContext, VisualTestContext, WindowAppearance};
    use sona_desktop_runtime::DesktopPaths;

    #[gpui_kit::test]
    async fn shell_switches_modes_tools_and_themes(cx: &mut TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let event_bus = GpuiEventBus::new();
        let runtime = DesktopRuntime::builder()
            .with_paths(DesktopPaths::from_root(temp.path().to_path_buf()))
            .with_emitter(Arc::new(event_bus.clone()))
            .build()
            .unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
            set_locale(crate::i18n::Locale::En, cx);
            apply_sona_theme(
                crate::theme::ThemePreference::Light,
                WindowAppearance::Light,
                cx,
            );
        });

        let app_state = cx.update(|cx| cx.new(|_| AppState::from_runtime(Some(&runtime))));
        let window_handle =
            cx.add_window(|window, cx| SonaShell::new(app_state.clone(), window, cx));

        let mut visual_cx = VisualTestContext::from_window(window_handle.into(), cx);
        visual_cx.run_until_parked();

        assert_eq!(
            visual_cx.read(|cx| app_state.read(cx).mode),
            crate::runtime::AppMode::Create
        );

        visual_cx.update(|_window, cx| {
            app_state.update(cx, |state, cx| {
                state.mode = crate::runtime::AppMode::Tools;
                state.active_tool = crate::runtime::ToolId::MediaServer;
                cx.notify();
            });
        });
        visual_cx.run_until_parked();

        assert_eq!(
            visual_cx.read(|cx| app_state.read(cx).mode),
            crate::runtime::AppMode::Tools
        );
        assert_eq!(
            visual_cx.read(|cx| app_state.read(cx).active_tool),
            crate::runtime::ToolId::MediaServer
        );
    }
}
