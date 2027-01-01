pub mod diagnostics;
pub mod modals;
pub mod release_notes;
pub mod search;
mod tabs_audio;
mod tabs_core;
mod tabs_data;
pub mod view;

use gpui_kit::component::WindowExt as _;
use gpui_kit::{App, AppContext as _, Entity, IntoElement as _, Window};

use crate::components::sona::{SonaModalShell, open_flush_dialog};
use crate::runtime::AppState;
pub use diagnostics::{DiagnosticsModalView, open_diagnostics_dialog};
pub use modals::{
    AboutDocumentKind, open_about_document_modal, open_add_provider_modal,
    open_local_model_memory_modal, open_provider_details_modal, open_recovery_center_modal,
    open_storage_migration_modal,
};
pub use release_notes::open_release_notes_dialog;
pub use search::SettingsTab;
pub(crate) use tabs_audio::{
    CLOUD_ASR_PROVIDERS, preset_model_brand_logo, preset_selection_label, preset_supports_scenario,
};
pub use view::SettingsView;

/// Opens Sona's 4-group 10-tab Settings modal inside GPUI's `Root` dialog layer
/// with Sona's flush 1120×704 panel shell.
pub fn open_settings_dialog(app_state: Entity<AppState>, window: &mut Window, cx: &mut App) {
    open_settings_dialog_on_tab(app_state, SettingsTab::General, window, cx);
}

pub fn open_settings_dialog_on_tab(
    app_state: Entity<AppState>,
    initial_tab: SettingsTab,
    window: &mut Window,
    cx: &mut App,
) {
    let settings_view = cx.new(|cx| {
        let mut view = SettingsView::new(app_state, initial_tab, window, cx);
        view.set_on_close(|window, cx| window.close_dialog(cx));
        view
    });
    open_flush_dialog(
        1120.0,
        true,
        move |_, _| {
            SonaModalShell::new(1120.0)
                .height(704.0)
                .panel(true)
                .child(settings_view.clone())
                .into_any_element()
        },
        window,
        cx,
    );
}
