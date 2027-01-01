pub mod diagnostics;
pub mod release_notes;
pub mod search;
mod tabs_audio;
mod tabs_core;
mod tabs_data;
pub mod view;

use gpui_kit::component::WindowExt as _;
use gpui_kit::{App, AppContext as _, Entity, ParentElement as _, Window, px};

use crate::i18n::tr;
use crate::runtime::AppState;
pub use diagnostics::{DiagnosticsModalView, open_diagnostics_dialog};
pub use release_notes::open_release_notes_dialog;
pub use search::SettingsTab;
pub use view::SettingsView;

/// Opens Sona's 4-group 10-tab Settings modal inside GPUI's `Root` dialog layer.
pub fn open_settings_dialog(app_state: Entity<AppState>, window: &mut Window, cx: &mut App) {
    open_settings_dialog_on_tab(app_state, SettingsTab::General, window, cx);
}

pub fn open_settings_dialog_on_tab(
    app_state: Entity<AppState>,
    initial_tab: SettingsTab,
    window: &mut Window,
    cx: &mut App,
) {
    let settings_view = cx.new(|cx| SettingsView::new(app_state, initial_tab, window, cx));
    window.open_dialog(cx, move |dialog, _window, _cx| {
        dialog
            .title(tr("header.settings", "Settings"))
            .w(px(980.0))
            .child(settings_view.clone())
    });
}
