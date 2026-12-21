pub mod archive;
pub mod audio;
pub mod blocking;
pub mod console;
pub mod dialog;
pub mod env;
pub mod event;
pub mod host;
pub mod linux_chrome;
pub mod macos_chrome;
pub mod paths;
pub mod power;
pub mod status;
pub mod time;
pub mod windows_chrome;

pub use host::*;
pub use linux_chrome::handle_linux_system_menu_event;
#[cfg(target_os = "macos")]
pub use macos_chrome::{
    cleanup_macos_traffic_lights, install_macos_traffic_lights, reapply_macos_traffic_lights,
};
pub use power::SleepPreventionGuard;
pub use windows_chrome::{
    ResolvedTheme, SystemMenuLabels, TitlebarHitRect, TitlebarHitRegions, apply_window_chrome,
    install_custom_frame, show_system_menu, update_titlebar_hit_regions,
};
