//! Native Windows title-bar chrome that follows the in-app theme and merges
//! the window caption into the application header.
//!
//! Sona keeps the operating system window styles (`WS_THICKFRAME | WS_CAPTION`
//! etc.) so that Aero Snap, Snap Layouts, Win+Arrow, rounded corners, drop
//! shadows, animations, and the system menu keep working natively.
//!
//! `DWMWA_CAPTION_COLOR` and friends require Windows 11 (build 22000). On
//! Windows 10 the calls fail harmlessly and the default frame is kept, so
//! every attribute write is deliberately best-effort.

use serde::{Deserialize, Serialize};

/// Event emitted when Windows native non-client hit-testing drives the
/// hover/pressed state of the custom maximize button (for Snap Layouts).
pub const CAPTION_BUTTON_STATE_EVENT: &str = "window-caption-button-state";

/// The resolved application theme, after `auto` has been matched against the
/// OS color-scheme preference. Only the two concrete values are accepted so
/// that the frontend cannot accidentally hand us an unresolved preference.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ResolvedTheme {
    Light,
    Dark,
}

/// Physical-pixel rectangle in main-window client coordinates.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub struct TitlebarHitRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl TitlebarHitRect {
    #[cfg(any(target_os = "windows", test))]
    pub const fn contains(self, x: i32, y: i32) -> bool {
        self.width > 0
            && self.height > 0
            && x >= self.x
            && x < self.x.saturating_add(self.width)
            && y >= self.y
            && y < self.y.saturating_add(self.height)
    }
}

/// State payload emitted to the frontend for the native `HTMAXBUTTON` button.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionButtonStatePayload {
    pub maximize_hovered: bool,
    pub maximize_pressed: bool,
}

/// Logical hit-test result for the top custom title-bar region.
#[cfg(any(target_os = "windows", test))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TitlebarHitKind {
    Client,
    Top,
    TopLeft,
    TopRight,
    MaxButton,
}

/// Computes the adjusted top edge returned from `WM_NCCALCSIZE`.
///
/// When restored, returning `orig_top` collapses only the native caption band
/// while `DefSubclassProc` keeps the invisible side/bottom resize borders.
/// When maximized, Windows extends the frame past the monitor edge by
/// `frame_y`, so we pull the top edge back inward to avoid clipping the header.
#[cfg(any(target_os = "windows", test))]
const fn compute_nccalcsize_top(orig_top: i32, is_maximized: bool, frame_y: i32) -> i32 {
    if is_maximized {
        orig_top.saturating_add(frame_y)
    } else {
        orig_top
    }
}

/// Classifies a client-relative cursor position for the custom top frame.
#[cfg(any(target_os = "windows", test))]
fn hit_test_titlebar(
    x: i32,
    y: i32,
    client_width: i32,
    resize_border_x: i32,
    resize_border_y: i32,
    is_maximized: bool,
    maximize_rect: Option<TitlebarHitRect>,
) -> TitlebarHitKind {
    if !is_maximized && y >= 0 && y < resize_border_y {
        if x >= 0 && x < resize_border_x {
            return TitlebarHitKind::TopLeft;
        }
        if x >= client_width.saturating_sub(resize_border_x) && x < client_width {
            return TitlebarHitKind::TopRight;
        }
        return TitlebarHitKind::Top;
    }

    if let Some(rect) = maximize_rect
        && rect.contains(x, y)
    {
        return TitlebarHitKind::MaxButton;
    }

    TitlebarHitKind::Client
}

/// Caption, text, and border colors for one theme.
///
/// These mirror the `--color-bg-secondary`, `--color-text-primary` and
/// `--color-border` custom properties in `frontend/src/styles/base.css`.
/// Keeping them here (rather than reading CSS) is intentional: the window
/// frame is drawn by DWM in the native coordinate space and must not block
/// on the webview.
#[cfg(any(target_os = "windows", test))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ChromePalette {
    /// Base caption color. Must be opaque.
    caption: u32,
    /// Caption text *and* the glyph color of the minimize/maximize/close
    /// buttons.
    text: u32,
    /// The 1px frame outline drawn around the whole window.
    border: u32,
}

/// Pack sRGB bytes into the `COLORREF` layout Windows expects.
///
/// `COLORREF` is `0x00BBGGRR`, i.e. *byte-reversed* relative to the familiar
/// `0xRRGGBB` hex notation. Passing an RGB literal straight through produces
/// a blue/red swap, which is the classic symptom of getting this wrong.
#[cfg(any(target_os = "windows", test))]
const fn colorref(r: u8, g: u8, b: u8) -> u32 {
    (b as u32) << 16 | (g as u32) << 8 | r as u32
}

#[cfg(any(target_os = "windows", test))]
const LIGHT_PALETTE: ChromePalette = ChromePalette {
    // #f3f3f2 - --color-bg-secondary
    caption: colorref(0xf3, 0xf3, 0xf2),
    // #37352f - --color-text-primary
    text: colorref(0x37, 0x35, 0x2f),
    // #e5e5e5 - --color-bg-tertiary, used as a readable frame outline
    border: colorref(0xe5, 0xe5, 0xe5),
};

#[cfg(any(target_os = "windows", test))]
const DARK_PALETTE: ChromePalette = ChromePalette {
    // #202020 - --color-bg-secondary
    caption: colorref(0x20, 0x20, 0x20),
    // #d4d4d4 - --color-text-primary
    text: colorref(0xd4, 0xd4, 0xd4),
    // #2c2c2c - --color-bg-tertiary
    border: colorref(0x2c, 0x2c, 0x2c),
};

#[cfg(any(target_os = "windows", test))]
impl ResolvedTheme {
    const fn palette(self) -> ChromePalette {
        match self {
            ResolvedTheme::Light => LIGHT_PALETTE,
            ResolvedTheme::Dark => DARK_PALETTE,
        }
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::{
        CAPTION_BUTTON_STATE_EVENT, CaptionButtonStatePayload, ChromePalette, ResolvedTheme,
        TitlebarHitKind, TitlebarHitRect, compute_nccalcsize_top, hit_test_titlebar,
    };
    use parking_lot::Mutex;
    use std::collections::{HashMap, HashSet};
    use std::sync::{Arc, OnceLock};
    use tauri::{Emitter, Runtime, WebviewWindow};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_ROUND, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
    };
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ScreenToClient,
    };
    use windows::Win32::UI::Controls::{HOVER_DEFAULT, MARGINS};
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent,
    };
    use windows::Win32::UI::Shell::{
        ABE_BOTTOM, ABM_GETSTATE, ABM_GETTASKBARPOS, ABS_AUTOHIDE, APPBARDATA, DefSubclassProc,
        RemoveWindowSubclass, SHAppBarMessage, SetWindowSubclass,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnableMenuItem, EnumChildWindows, GetClientRect, GetCursorPos, GetSystemMenu, HTMAXBUTTON,
        HTTOP, HTTOPLEFT, HTTOPRIGHT, HTTRANSPARENT, IsZoomed, MF_BYCOMMAND, MF_DISABLED,
        MF_ENABLED, MF_GRAYED, NCCALCSIZE_PARAMS, PostMessageW, SC_MAXIMIZE, SC_MOVE, SC_RESTORE,
        SC_SIZE, SM_CXFRAME, SM_CXPADDEDBORDER, SM_CYFRAME, SW_MAXIMIZE, SW_RESTORE,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
        ShowWindow, TPM_LEFTALIGN, TPM_RETURNCMD, TrackPopupMenu, WA_INACTIVE, WM_ACTIVATE,
        WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
        WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_SIZE, WM_SYSCOMMAND,
    };
    use windows::core::BOOL;

    const MAIN_SUBCLASS_ID: usize = 0x534F_4E41_0001;
    const CHILD_SUBCLASS_ID: usize = 0x534F_4E41_0002;
    const MIN_RESIZE_BORDER_PX: i32 = 5;

    type StateEmitter = Arc<dyn Fn(CaptionButtonStatePayload) + Send + Sync>;

    struct WindowChromeState {
        maximize_button: Option<TitlebarHitRect>,
        button_state: CaptionButtonStatePayload,
        subclassed_children: HashSet<isize>,
        emitter: StateEmitter,
    }

    type StateRegistry = Mutex<HashMap<isize, Arc<Mutex<WindowChromeState>>>>;

    fn registry() -> &'static StateRegistry {
        static REGISTRY: OnceLock<StateRegistry> = OnceLock::new();
        REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
    }

    fn window_state(hwnd: HWND) -> Option<Arc<Mutex<WindowChromeState>>> {
        registry().lock().get(&(hwnd.0 as isize)).cloned()
    }

    fn get_window_dpi(hwnd: HWND) -> u32 {
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 { 96 } else { dpi }
    }

    fn resize_borders(hwnd: HWND) -> (i32, i32) {
        let dpi = get_window_dpi(hwnd);
        let padded = unsafe { GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) };
        let frame_x = unsafe { GetSystemMetricsForDpi(SM_CXFRAME, dpi) } + padded;
        let frame_y = unsafe { GetSystemMetricsForDpi(SM_CYFRAME, dpi) } + padded;
        (
            frame_x.max(MIN_RESIZE_BORDER_PX),
            frame_y.max(MIN_RESIZE_BORDER_PX),
        )
    }

    fn hit_code(kind: TitlebarHitKind) -> Option<isize> {
        match kind {
            TitlebarHitKind::Client => None,
            TitlebarHitKind::Top => Some(HTTOP as isize),
            TitlebarHitKind::TopLeft => Some(HTTOPLEFT as isize),
            TitlebarHitKind::TopRight => Some(HTTOPRIGHT as isize),
            TitlebarHitKind::MaxButton => Some(HTMAXBUTTON as isize),
        }
    }

    fn classify_screen_point(parent: HWND, lparam: LPARAM) -> TitlebarHitKind {
        let raw_x = ((lparam.0 as u32) & 0xFFFF) as i16 as i32;
        let raw_y = (((lparam.0 as u32) >> 16) & 0xFFFF) as i16 as i32;
        let mut pt = POINT { x: raw_x, y: raw_y };
        if !unsafe { ScreenToClient(parent, &mut pt) }.as_bool() {
            return TitlebarHitKind::Client;
        }
        let mut client_rect = RECT::default();
        if unsafe { GetClientRect(parent, &mut client_rect) }.is_err() {
            return TitlebarHitKind::Client;
        }
        let maximize_rect = window_state(parent).and_then(|state| state.lock().maximize_button);
        let is_maximized = unsafe { IsZoomed(parent) }.as_bool();
        let (resize_x, resize_y) = resize_borders(parent);
        hit_test_titlebar(
            pt.x,
            pt.y,
            client_rect.right.saturating_sub(client_rect.left),
            resize_x,
            resize_y,
            is_maximized,
            maximize_rect,
        )
    }

    fn emit_button_state_if_changed(
        hwnd: HWND,
        updater: impl FnOnce(&mut CaptionButtonStatePayload),
    ) -> bool {
        let Some(state) = window_state(hwnd) else {
            return false;
        };
        let (changed, next, emitter) = {
            let mut guard = state.lock();
            let prev = guard.button_state;
            updater(&mut guard.button_state);
            let next = guard.button_state;
            (next != prev, next, Arc::clone(&guard.emitter))
        };
        if changed {
            emitter(next);
        }
        changed
    }

    fn adjust_for_auto_hide_taskbar(hwnd: HWND, rect: &mut RECT) {
        let mut state_data = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            ..Default::default()
        };
        let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut state_data) };
        if (state & ABS_AUTOHIDE as usize) == 0 {
            return;
        }

        let mut bar_data = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            ..Default::default()
        };
        if unsafe { SHAppBarMessage(ABM_GETTASKBARPOS, &mut bar_data) } == 0 {
            return;
        }

        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut monitor_info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !unsafe { GetMonitorInfoW(monitor, &mut monitor_info) }.as_bool() {
            return;
        }

        let monitor_rect = monitor_info.rcMonitor;
        let taskbar_on_monitor = bar_data.rc.left < monitor_rect.right
            && bar_data.rc.right > monitor_rect.left
            && bar_data.rc.top < monitor_rect.bottom
            && bar_data.rc.bottom > monitor_rect.top;
        if !taskbar_on_monitor {
            return;
        }

        match bar_data.uEdge {
            0 => rect.left = rect.left.saturating_add(1), // ABE_LEFT
            1 => rect.top = rect.top.saturating_add(1),   // ABE_TOP
            2 => rect.right = rect.right.saturating_sub(1), // ABE_RIGHT
            ABE_BOTTOM => rect.bottom = rect.bottom.saturating_sub(1),
            _ => {}
        }
    }

    unsafe extern "system" fn enum_children_proc(child: HWND, lparam: LPARAM) -> BOOL {
        let parent = HWND(lparam.0 as *mut _);
        if let Some(state) = window_state(parent) {
            let key = child.0 as isize;
            let already = state.lock().subclassed_children.contains(&key);
            if !already {
                let installed = unsafe {
                    SetWindowSubclass(
                        child,
                        Some(webview_child_subclass_proc),
                        CHILD_SUBCLASS_ID,
                        parent.0 as usize,
                    )
                };
                if installed.as_bool() {
                    state.lock().subclassed_children.insert(key);
                }
            }
        }
        BOOL(1)
    }

    fn ensure_child_subclasses(parent: HWND) {
        unsafe {
            let _ = EnumChildWindows(
                Some(parent),
                Some(enum_children_proc),
                LPARAM(parent.0 as isize),
            );
        }
    }

    unsafe extern "system" fn webview_child_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _subclass_id: usize,
        ref_data: usize,
    ) -> LRESULT {
        let parent = HWND(ref_data as *mut _);
        match msg {
            WM_NCHITTEST => {
                if classify_screen_point(parent, lparam) != TitlebarHitKind::Client {
                    return LRESULT(HTTRANSPARENT as isize);
                }
            }
            WM_NCDESTROY => {
                if let Some(state) = window_state(parent) {
                    state.lock().subclassed_children.remove(&(hwnd.0 as isize));
                }
                let _ = unsafe {
                    RemoveWindowSubclass(hwnd, Some(webview_child_subclass_proc), CHILD_SUBCLASS_ID)
                };
            }
            _ => {}
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    unsafe extern "system" fn main_window_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _subclass_id: usize,
        _ref_data: usize,
    ) -> LRESULT {
        match msg {
            WM_NCCALCSIZE if wparam.0 != 0 => {
                let params = unsafe { &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS) };
                let orig_top = params.rgrc[0].top;
                let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
                let is_maximized = unsafe { IsZoomed(hwnd) }.as_bool();
                let (_, frame_y) = resize_borders(hwnd);
                params.rgrc[0].top = compute_nccalcsize_top(orig_top, is_maximized, frame_y);
                if is_maximized {
                    adjust_for_auto_hide_taskbar(hwnd, &mut params.rgrc[0]);
                }
                return result;
            }
            WM_NCHITTEST => {
                if let Some(code) = hit_code(classify_screen_point(hwnd, lparam)) {
                    return LRESULT(code);
                }
            }
            WM_NCMOUSEMOVE => {
                if wparam.0 as u32 == HTMAXBUTTON {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_NONCLIENT | TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: HOVER_DEFAULT,
                    };
                    let _ = unsafe { TrackMouseEvent(&mut tme) };
                    emit_button_state_if_changed(hwnd, |s| s.maximize_hovered = true);
                } else {
                    emit_button_state_if_changed(hwnd, |s| {
                        s.maximize_hovered = false;
                        s.maximize_pressed = false;
                    });
                }
            }
            WM_NCMOUSELEAVE => {
                emit_button_state_if_changed(hwnd, |s| {
                    s.maximize_hovered = false;
                    s.maximize_pressed = false;
                });
            }
            WM_NCLBUTTONDOWN if wparam.0 as u32 == HTMAXBUTTON => {
                emit_button_state_if_changed(hwnd, |s| {
                    s.maximize_hovered = true;
                    s.maximize_pressed = true;
                });
                return LRESULT(0);
            }
            WM_NCLBUTTONUP if wparam.0 as u32 == HTMAXBUTTON => {
                let was_pressed = window_state(hwnd)
                    .map(|state| state.lock().button_state.maximize_pressed)
                    .unwrap_or(false);
                emit_button_state_if_changed(hwnd, |s| {
                    s.maximize_pressed = false;
                    s.maximize_hovered = false;
                });
                if was_pressed {
                    let cmd = if unsafe { IsZoomed(hwnd) }.as_bool() {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    };
                    let _ = unsafe { ShowWindow(hwnd, cmd) };
                }
                return LRESULT(0);
            }
            WM_SIZE => {
                ensure_child_subclasses(hwnd);
            }
            WM_ACTIVATE if (wparam.0 & 0xFFFF) == WA_INACTIVE as usize => {
                emit_button_state_if_changed(hwnd, |s| {
                    s.maximize_hovered = false;
                    s.maximize_pressed = false;
                });
            }
            WM_NCDESTROY => {
                registry().lock().remove(&(hwnd.0 as isize));
                let _ = unsafe {
                    RemoveWindowSubclass(hwnd, Some(main_window_subclass_proc), MAIN_SUBCLASS_ID)
                };
            }
            _ => {}
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    pub fn install_frame<R: Runtime>(window: &WebviewWindow<R>) -> Result<(), String> {
        let raw = window.hwnd().map_err(|e| e.to_string())?;
        let hwnd = HWND(raw.0 as *mut _);
        let key = hwnd.0 as isize;

        let emitter_window = window.clone();
        let emitter: StateEmitter = Arc::new(move |payload| {
            let _ = emitter_window.emit(CAPTION_BUTTON_STATE_EVENT, payload);
        });

        registry().lock().entry(key).or_insert_with(|| {
            Arc::new(Mutex::new(WindowChromeState {
                maximize_button: None,
                button_state: CaptionButtonStatePayload::default(),
                subclassed_children: HashSet::new(),
                emitter,
            }))
        });

        unsafe {
            // Extend 1px of glass at the top edge so DWM keeps rounded corners
            // and drop shadows without painting an opaque white strip.
            let margins = MARGINS {
                cxLeftWidth: 0,
                cxRightWidth: 0,
                cyTopHeight: 1,
                cyBottomHeight: 0,
            };
            if let Err(error) = DwmExtendFrameIntoClientArea(hwnd, &margins) {
                log::debug!("[WindowsChrome] DwmExtendFrameIntoClientArea failed: {error}");
            }

            if !SetWindowSubclass(hwnd, Some(main_window_subclass_proc), MAIN_SUBCLASS_ID, 0)
                .as_bool()
            {
                return Err("SetWindowSubclass failed for main window".to_string());
            }

            ensure_child_subclasses(hwnd);

            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }

        Ok(())
    }

    pub fn update_hit_regions<R: Runtime>(
        window: &WebviewWindow<R>,
        maximize_button: Option<TitlebarHitRect>,
    ) -> Result<(), String> {
        let raw = window.hwnd().map_err(|e| e.to_string())?;
        let hwnd = HWND(raw.0 as *mut _);
        if let Some(state) = window_state(hwnd) {
            state.lock().maximize_button = maximize_button;
            ensure_child_subclasses(hwnd);
        }
        Ok(())
    }

    pub fn open_system_menu<R: Runtime>(
        window: &WebviewWindow<R>,
        fallback_x: i32,
        fallback_y: i32,
    ) -> Result<(), String> {
        let raw = window.hwnd().map_err(|e| e.to_string())?;
        let hwnd = HWND(raw.0 as *mut _);
        let mut cursor = POINT {
            x: fallback_x,
            y: fallback_y,
        };
        unsafe {
            let _ = GetCursorPos(&mut cursor);
            let menu = GetSystemMenu(hwnd, false);
            if menu.is_invalid() {
                return Ok(());
            }
            let is_maximized = IsZoomed(hwnd).as_bool();
            let enable = MF_BYCOMMAND | MF_ENABLED;
            let disable = MF_BYCOMMAND | MF_DISABLED | MF_GRAYED;
            let _ = EnableMenuItem(
                menu,
                SC_RESTORE,
                if is_maximized { enable } else { disable },
            );
            let _ = EnableMenuItem(
                menu,
                SC_MAXIMIZE,
                if is_maximized { disable } else { enable },
            );
            let _ = EnableMenuItem(menu, SC_MOVE, if is_maximized { disable } else { enable });
            let _ = EnableMenuItem(menu, SC_SIZE, if is_maximized { disable } else { enable });

            let selected = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_LEFTALIGN,
                cursor.x,
                cursor.y,
                Some(0),
                hwnd,
                None,
            );
            if selected.0 != 0 {
                let _ = PostMessageW(
                    Some(hwnd),
                    WM_SYSCOMMAND,
                    WPARAM(selected.0 as usize),
                    LPARAM(0),
                );
            }
        }
        Ok(())
    }

    /// Apply `palette` to the window's native frame.
    ///
    /// Returns `Ok(())` even when individual attributes are rejected, because
    /// a partially themed frame is still strictly better than a hard failure
    /// and pre-Windows-11 hosts reject most of these attributes by design.
    pub fn apply<R: Runtime>(
        window: &WebviewWindow<R>,
        theme: ResolvedTheme,
    ) -> Result<(), String> {
        let raw = window.hwnd().map_err(|e| e.to_string())?;
        let hwnd = HWND(raw.0 as *mut _);
        let palette: ChromePalette = theme.palette();

        unsafe {
            for (attribute, value) in [
                (DWMWA_CAPTION_COLOR, palette.caption),
                (DWMWA_TEXT_COLOR, palette.text),
                (DWMWA_BORDER_COLOR, palette.border),
            ] {
                // A rejected write (Windows 10, or a frame DWM declines to
                // recolor) is logged and skipped rather than propagated.
                if let Err(error) = write_color(hwnd, attribute, value) {
                    log::debug!(
                        "[WindowsChrome] Skipped frame color attribute {attribute:?} theme={theme:?} error={error}"
                    );
                }
            }

            // Windows 11 rounded corners; ignored on Windows 10.
            let corner = DWMWCP_ROUND;
            let result = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                std::ptr::from_ref(&corner).cast(),
                std::mem::size_of_val(&corner) as u32,
            );
            if let Err(error) = result {
                log::debug!(
                    "[WindowsChrome] Skipped corner preference theme={theme:?} error={error}"
                );
            }
        }

        Ok(())
    }

    /// # Safety
    ///
    /// `hwnd` must be a valid window handle owned by this process. `value` is
    /// borrowed for the duration of the call only, which matches the DWM
    /// contract for color attributes.
    unsafe fn write_color(
        hwnd: HWND,
        attribute: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE,
        value: u32,
    ) -> windows::core::Result<()> {
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                attribute,
                std::ptr::from_ref(&value).cast(),
                std::mem::size_of_val(&value) as u32,
            )
        }
    }
}

/// Installs the custom frameless title-bar integration on Windows.
///
/// No-op on macOS and Linux, which use `TitleBarStyle::Overlay` and
/// `decorations(false)` respectively.
pub fn install_custom_frame<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        imp::install_frame(window)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        Ok(())
    }
}

/// Updates the physical-pixel hit regions reported by the frontend title bar.
pub fn update_titlebar_hit_regions<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
    maximize_button: Option<TitlebarHitRect>,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        imp::update_hit_regions(window, maximize_button)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, maximize_button);
        Ok(())
    }
}

/// Opens the native OS system menu on Windows at the current cursor position.
pub fn show_system_menu<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
    x: i32,
    y: i32,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        imp::open_system_menu(window, x, y)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, x, y);
        Ok(())
    }
}

/// Apply the native window chrome for `theme` on the given window.
///
/// On non-Windows targets this is a no-op: macOS and Linux keep their own
/// frame conventions and are themed by the platform, not by DWM.
pub fn apply_window_chrome<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
    theme: ResolvedTheme,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        imp::apply(window, theme)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, theme);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_colorref_in_byte_reversed_order() {
        // #f3f3f2 -> 0x00F2F3F3, proving blue/red are not swapped.
        assert_eq!(colorref(0xf3, 0xf3, 0xf2), 0x00F2_F3F3);
        assert_eq!(colorref(0x37, 0x35, 0x2f), 0x002F_3537);
        assert_eq!(colorref(0x00, 0x00, 0xff), 0x00FF_0000);
    }

    #[test]
    fn light_and_dark_palettes_are_distinct() {
        assert_ne!(
            ResolvedTheme::Light.palette(),
            ResolvedTheme::Dark.palette()
        );
    }

    #[test]
    fn dark_theme_uses_dark_caption_with_light_text() {
        let palette = ResolvedTheme::Dark.palette();

        // Caption must be the darker surface and text the lighter ink.
        let caption_luma = luminance(palette.caption);
        let text_luma = luminance(palette.text);

        assert!(
            caption_luma < text_luma,
            "dark theme should pair a dark caption with light text"
        );
    }

    #[test]
    fn light_theme_uses_light_caption_with_dark_text() {
        let palette = ResolvedTheme::Light.palette();

        let caption_luma = luminance(palette.caption);
        let text_luma = luminance(palette.text);

        assert!(
            caption_luma > text_luma,
            "light theme should pair a light caption with dark text"
        );
    }

    #[test]
    fn deserializes_only_concrete_themes() {
        assert_eq!(
            serde_json::from_str::<ResolvedTheme>("\"light\"").unwrap(),
            ResolvedTheme::Light
        );
        assert_eq!(
            serde_json::from_str::<ResolvedTheme>("\"dark\"").unwrap(),
            ResolvedTheme::Dark
        );
        // `auto` is resolved by the frontend and must not reach this layer.
        assert!(serde_json::from_str::<ResolvedTheme>("\"auto\"").is_err());
    }

    #[test]
    fn computes_nccalcsize_top_for_restored_and_maximized_windows() {
        assert_eq!(compute_nccalcsize_top(100, false, 8), 100);
        assert_eq!(compute_nccalcsize_top(-8, true, 8), 0);
        assert_eq!(compute_nccalcsize_top(12, true, 10), 22);
    }

    #[test]
    fn classifies_top_resize_strip_and_maximize_button() {
        let max_rect = TitlebarHitRect {
            x: 1108,
            y: 0,
            width: 46,
            height: 48,
        };

        assert_eq!(
            hit_test_titlebar(2, 2, 1200, 8, 6, false, Some(max_rect)),
            TitlebarHitKind::TopLeft
        );
        assert_eq!(
            hit_test_titlebar(1196, 2, 1200, 8, 6, false, Some(max_rect)),
            TitlebarHitKind::TopRight
        );
        assert_eq!(
            hit_test_titlebar(500, 3, 1200, 8, 6, false, Some(max_rect)),
            TitlebarHitKind::Top
        );
        assert_eq!(
            hit_test_titlebar(1120, 20, 1200, 8, 6, false, Some(max_rect)),
            TitlebarHitKind::MaxButton
        );
        // Top resize strip is disabled when maximized so maximize button owns y=0.
        assert_eq!(
            hit_test_titlebar(1120, 0, 1200, 8, 6, true, Some(max_rect)),
            TitlebarHitKind::MaxButton
        );
        assert_eq!(
            hit_test_titlebar(500, 20, 1200, 8, 6, false, Some(max_rect)),
            TitlebarHitKind::Client
        );
        assert_eq!(
            hit_test_titlebar(1154, 20, 1200, 8, 6, false, Some(max_rect)),
            TitlebarHitKind::Client
        );
    }

    /// Rec. 601 relative luminance, good enough to assert light/dark ordering.
    fn luminance(colorref: u32) -> u32 {
        let r = colorref & 0xFF;
        let g = (colorref >> 8) & 0xFF;
        let b = (colorref >> 16) & 0xFF;
        r * 299 + g * 587 + b * 114
    }
}
