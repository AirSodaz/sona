//! Native System Tray icon & menu powered by `tray-icon`, matching Tauri's
//! `platforms/desktop/src/app/tray.rs` menu hierarchy and live status updates.

use gpui_kit::Global;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{
    Icon as TrayRgbaIcon, MouseButton as TrayMouseButton, MouseButtonState, TrayIcon,
    TrayIconBuilder, TrayIconEvent,
};

use crate::i18n::tr;
use crate::platform::icon::decode_embedded_png_rgba;

const MENU_ID_SHOW: &str = "sona-tray-show";
const MENU_ID_STATUS: &str = "sona-tray-status";
const MENU_ID_STOP_RECORDING: &str = "sona-tray-stop-recording";
const MENU_ID_TOGGLE_CAPTION: &str = "sona-tray-toggle-caption";
const MENU_ID_SETTINGS: &str = "sona-tray-settings";
const MENU_ID_CHECK_UPDATES: &str = "sona-tray-check-updates";
const MENU_ID_QUIT: &str = "sona-tray-quit";

/// High-level commands dispatched from the OS system tray into GPUI's main loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    ShowMainWindow,
    StopRecording,
    ToggleCaption,
    OpenSettings,
    CheckForUpdates,
    Quit,
}

/// Retains the native `TrayIcon` and live menu item handles as a GPUI Global so
/// the tray stays alive for the lifetime of the app and can update status/labels.
pub struct SystemTrayGlobal {
    _tray: TrayIcon,
    status_item: MenuItem,
    stop_recording_item: MenuItem,
    caption_item: CheckMenuItem,
    show_item: MenuItem,
    settings_item: MenuItem,
    updates_item: MenuItem,
    quit_item: MenuItem,
}

impl Global for SystemTrayGlobal {}

impl SystemTrayGlobal {
    /// Initializes the OS system tray icon + menu and returns both the Global
    /// holder and an async receiver that wakes GPUI on any tray interaction.
    pub fn try_install() -> Result<(Self, async_channel::Receiver<TrayCommand>), String> {
        let icon_path = if cfg!(target_os = "macos") {
            "sona/icons/tray-macos-template.png"
        } else {
            "sona/icons/32x32.png"
        };
        let decoded = decode_embedded_png_rgba(icon_path)?;
        let tray_icon_img = TrayRgbaIcon::from_rgba(decoded.rgba, decoded.width, decoded.height)
            .map_err(|e| format!("failed to build tray icon image: {e}"))?;

        let show_item = MenuItem::with_id(
            MENU_ID_SHOW,
            tr("tray.show_main_window", "Show Main Window").as_ref(),
            true,
            None,
        );
        let status_item = MenuItem::with_id(
            MENU_ID_STATUS,
            format!("{}: {}", tr("tray.status", "Status"), tr("tray.idle", "Idle")),
            false,
            None,
        );
        let stop_recording_item = MenuItem::with_id(
            MENU_ID_STOP_RECORDING,
            tr("tray.stop_recording", "Stop Recording").as_ref(),
            false,
            None,
        );
        let caption_item = CheckMenuItem::with_id(
            MENU_ID_TOGGLE_CAPTION,
            tr("tray.live_caption", "Live Caption").as_ref(),
            true,
            false,
            None,
        );
        let settings_item = MenuItem::with_id(
            MENU_ID_SETTINGS,
            tr("header.settings", "Settings").as_ref(),
            true,
            None,
        );
        let updates_item = MenuItem::with_id(
            MENU_ID_CHECK_UPDATES,
            tr("tray.check_updates", "Check for Updates").as_ref(),
            true,
            None,
        );
        let quit_item = MenuItem::with_id(
            MENU_ID_QUIT,
            tr("tray.quit", "Quit Sona").as_ref(),
            true,
            None,
        );

        let menu = Menu::new();
        menu.append_items(&[
            &show_item,
            &PredefinedMenuItem::separator(),
            &status_item,
            &stop_recording_item,
            &caption_item,
            &PredefinedMenuItem::separator(),
            &settings_item,
            &updates_item,
            &PredefinedMenuItem::separator(),
            &quit_item,
        ])
        .map_err(|e| format!("failed to populate tray menu: {e}"))?;

        let (tx, rx) = async_channel::unbounded::<TrayCommand>();

        let tx_menu = tx.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            let cmd = match event.id().0.as_str() {
                MENU_ID_SHOW => Some(TrayCommand::ShowMainWindow),
                MENU_ID_STOP_RECORDING => Some(TrayCommand::StopRecording),
                MENU_ID_TOGGLE_CAPTION => Some(TrayCommand::ToggleCaption),
                MENU_ID_SETTINGS => Some(TrayCommand::OpenSettings),
                MENU_ID_CHECK_UPDATES => Some(TrayCommand::CheckForUpdates),
                MENU_ID_QUIT => Some(TrayCommand::Quit),
                _ => None,
            };
            if let Some(cmd) = cmd {
                let _ = tx_menu.try_send(cmd);
            }
        })));

        let tx_icon = tx;
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            match event {
                TrayIconEvent::Click {
                    button: TrayMouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: TrayMouseButton::Left,
                    ..
                } => {
                    let _ = tx_icon.try_send(TrayCommand::ShowMainWindow);
                }
                _ => {}
            }
        }));

        #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
        let mut builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Sona")
            .with_icon(tray_icon_img)
            .with_menu_on_left_click(false);
        #[cfg(target_os = "macos")]
        {
            builder = builder.with_icon_as_template(true);
        }

        let tray = builder
            .build()
            .map_err(|e| format!("failed to create OS system tray icon: {e}"))?;

        Ok((
            Self {
                _tray: tray,
                status_item,
                stop_recording_item,
                caption_item,
                show_item,
                settings_item,
                updates_item,
                quit_item,
            },
            rx,
        ))
    }

    /// Refreshes tray menu text & live recording/caption state (called on
    /// locale switches or recording/overlay transitions).
    pub fn sync_state(&self, is_recording: bool, caption_open: bool) {
        let status_word = if is_recording {
            tr("tray.recording", "Recording")
        } else {
            tr("tray.idle", "Idle")
        };
        self.status_item
            .set_text(format!("{}: {}", tr("tray.status", "Status"), status_word));
        self.stop_recording_item.set_enabled(is_recording);
        self.stop_recording_item
            .set_text(tr("tray.stop_recording", "Stop Recording").as_ref());
        self.caption_item.set_checked(caption_open);
        self.caption_item
            .set_text(tr("tray.live_caption", "Live Caption").as_ref());
        self.show_item
            .set_text(tr("tray.show_main_window", "Show Main Window").as_ref());
        self.settings_item
            .set_text(tr("header.settings", "Settings").as_ref());
        self.updates_item
            .set_text(tr("tray.check_updates", "Check for Updates").as_ref());
        self.quit_item
            .set_text(tr("tray.quit", "Quit Sona").as_ref());
    }
}
