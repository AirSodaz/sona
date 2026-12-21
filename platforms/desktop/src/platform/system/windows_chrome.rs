//! Native Windows title-bar chrome that follows the in-app theme and merges
//! the window caption into the application header.
//!
//! Sona keeps the operating system window styles (`WS_THICKFRAME | WS_CAPTION`
//! etc.) so that Aero Snap, Snap Layouts, Win+Arrow, rounded corners, drop
//! shadows, animations, and the system menu keep working natively.
//!
//! On Windows, WebView2 hosts its rendered surface in child HWNDs owned by
//! `msedgewebview2.exe`, which cannot be reliably subclassed cross-process.
//! To guarantee native `HTCAPTION`, `HTMINBUTTON`, `HTMAXBUTTON`, `HTCLOSE`,
//! and top resize hit-testing (including Windows 11 Snap Layouts), we mount
//! a transparent, region-clipped, same-thread Win32 overlay child window above
//! the WebView2 container covering only the active non-client title-bar rects.
//!
//! `DWMWA_CAPTION_COLOR` and friends require Windows 11 (build 22000). On
//! Windows 10 the calls fail harmlessly and the default frame is kept, so
//! every attribute write is deliberately best-effort.

use serde::{Deserialize, Serialize};

/// Event emitted when Windows native non-client hit-testing drives the
/// hover/pressed state of the custom window caption buttons.
pub const CAPTION_BUTTON_STATE_EVENT: &str = "window-caption-button-state";

/// Event emitted when Windows native non-client hit-testing receives a titlebar
/// pointer-down or completes a non-drag left click on an `HTCAPTION` region.
pub const TITLEBAR_INTERACTION_EVENT: &str = "window-titlebar-interaction";

/// Native Windows titlebar interaction kind forwarded to the frontend so
/// popovers can dismiss on non-client pointer-down and modals can distinguish
/// a pure caption click from a window drag.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TitlebarInteractionKind {
    PointerDown,
    CaptionClick,
}

/// Payload emitted on [`TITLEBAR_INTERACTION_EVENT`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitlebarInteractionPayload {
    pub kind: TitlebarInteractionKind,
}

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

    #[cfg(any(target_os = "windows", test))]
    pub const fn is_non_empty(self) -> bool {
        self.width > 0 && self.height > 0
    }

    #[cfg(any(target_os = "windows", test))]
    pub const fn bottom(self) -> i32 {
        self.y.saturating_add(self.height)
    }
}

/// Physical-pixel hit regions reported by the frontend title bar.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitlebarHitRegions {
    #[serde(default)]
    pub minimize_button: Option<TitlebarHitRect>,
    #[serde(default)]
    pub maximize_button: Option<TitlebarHitRect>,
    #[serde(default)]
    pub close_button: Option<TitlebarHitRect>,
    #[serde(default)]
    pub caption_rects: Vec<TitlebarHitRect>,
    #[serde(default)]
    pub header_height_px: Option<i32>,
}

/// Localized labels for non-Windows native popup window menus.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SystemMenuLabels {
    #[serde(default)]
    pub restore: Option<String>,
    #[serde(default)]
    pub maximize: Option<String>,
    #[serde(default)]
    pub minimize: Option<String>,
    #[serde(default)]
    pub always_on_top: Option<String>,
    #[serde(default)]
    pub close: Option<String>,
}

/// State payload emitted to the frontend for the native caption buttons and
/// authoritative Windows top-level window activation state.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionButtonStatePayload {
    pub minimize_hovered: bool,
    pub minimize_pressed: bool,
    pub maximize_hovered: bool,
    pub maximize_pressed: bool,
    pub close_hovered: bool,
    pub close_pressed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_active: Option<bool>,
}

#[cfg(any(target_os = "windows", test))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CaptionButton {
    Minimize,
    Maximize,
    Close,
}

#[cfg(any(target_os = "windows", test))]
impl CaptionButtonStatePayload {
    fn pressed_button(self) -> Option<CaptionButton> {
        if self.minimize_pressed {
            Some(CaptionButton::Minimize)
        } else if self.maximize_pressed {
            Some(CaptionButton::Maximize)
        } else if self.close_pressed {
            Some(CaptionButton::Close)
        } else {
            None
        }
    }

    fn set_hovered(&mut self, button: Option<CaptionButton>) {
        self.minimize_hovered = button == Some(CaptionButton::Minimize);
        self.maximize_hovered = button == Some(CaptionButton::Maximize);
        self.close_hovered = button == Some(CaptionButton::Close);
    }

    fn set_pressed(&mut self, button: Option<CaptionButton>) {
        self.minimize_pressed = button == Some(CaptionButton::Minimize);
        self.maximize_pressed = button == Some(CaptionButton::Maximize);
        self.close_pressed = button == Some(CaptionButton::Close);
    }

    /// Updates hover state during non-client mouse movement.
    ///
    /// While a caption button is actively pressed, moving over another button
    /// or the caption band suppresses hover on other buttons instead of
    /// highlighting two controls simultaneously.
    fn apply_mouse_move(&mut self, hit_button: Option<CaptionButton>) {
        if let Some(pressed) = self.pressed_button() {
            if hit_button == Some(pressed) {
                self.set_hovered(Some(pressed));
            } else {
                self.set_hovered(None);
            }
        } else {
            self.set_hovered(hit_button);
        }
    }

    /// Completes a left-button release over `hit_button`, always clearing any
    /// latched pressed state. Returns the button to activate only when the
    /// release occurred over the same button that was pressed.
    fn apply_mouse_up(&mut self, hit_button: Option<CaptionButton>) -> Option<CaptionButton> {
        let activated = self
            .pressed_button()
            .filter(|pressed| Some(*pressed) == hit_button);
        if activated.is_some() {
            self.clear_buttons();
        } else {
            self.set_pressed(None);
            self.set_hovered(hit_button);
        }
        activated
    }

    fn clear_buttons(&mut self) {
        self.minimize_hovered = false;
        self.minimize_pressed = false;
        self.maximize_hovered = false;
        self.maximize_pressed = false;
        self.close_hovered = false;
        self.close_pressed = false;
    }

    fn set_window_active(&mut self, active: bool) {
        self.window_active = Some(active);
        if !active {
            self.clear_buttons();
        }
    }
}

/// Logical hit-test result for the top custom title-bar region.
#[cfg(any(target_os = "windows", test))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TitlebarHitKind {
    Client,
    Top,
    TopLeft,
    TopRight,
    MinButton,
    MaxButton,
    CloseButton,
    Caption,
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
///
/// `allow_top_resize` should be `true` only when the window is neither
/// maximized nor borderless fullscreen (i.e. it still has `WS_THICKFRAME`).
#[cfg(any(target_os = "windows", test))]
fn hit_test_titlebar(
    x: i32,
    y: i32,
    client_width: i32,
    resize_border_x: i32,
    resize_border_y: i32,
    allow_top_resize: bool,
    regions: &TitlebarHitRegions,
) -> TitlebarHitKind {
    if allow_top_resize && y >= 0 && y < resize_border_y {
        if x >= 0 && x < resize_border_x {
            return TitlebarHitKind::TopLeft;
        }
        if x >= client_width.saturating_sub(resize_border_x) && x < client_width {
            return TitlebarHitKind::TopRight;
        }
        return TitlebarHitKind::Top;
    }

    if regions.close_button.is_some_and(|rect| rect.contains(x, y)) {
        return TitlebarHitKind::CloseButton;
    }
    if regions
        .maximize_button
        .is_some_and(|rect| rect.contains(x, y))
    {
        return TitlebarHitKind::MaxButton;
    }
    if regions
        .minimize_button
        .is_some_and(|rect| rect.contains(x, y))
    {
        return TitlebarHitKind::MinButton;
    }
    if regions.caption_rects.iter().any(|rect| rect.contains(x, y)) {
        return TitlebarHitKind::Caption;
    }

    TitlebarHitKind::Client
}

/// Computes the vertical span needed for the transparent native hit-test overlay.
#[cfg(any(target_os = "windows", test))]
fn compute_overlay_height(
    allow_top_resize: bool,
    resize_border_y: i32,
    regions: &TitlebarHitRegions,
) -> i32 {
    let mut bottom = if allow_top_resize { resize_border_y } else { 0 };
    for rect in [
        regions.minimize_button,
        regions.maximize_button,
        regions.close_button,
    ]
    .into_iter()
    .flatten()
    {
        if rect.is_non_empty() {
            bottom = bottom.max(rect.bottom());
        }
    }
    for rect in &regions.caption_rects {
        if rect.is_non_empty() {
            bottom = bottom.max(rect.bottom());
        }
    }
    bottom
}

/// Converts a physical-pixel client-space rectangle into screen coordinates
/// given the screen position of client origin `(0, 0)`.
#[cfg(any(target_os = "windows", test))]
const fn rect_to_screen_bounds(
    rect: TitlebarHitRect,
    origin_x: i32,
    origin_y: i32,
) -> (i32, i32, i32, i32) {
    let left = origin_x.saturating_add(rect.x);
    let top = origin_y.saturating_add(rect.y);
    let right = left.saturating_add(rect.width);
    let bottom = top.saturating_add(rect.height);
    (left, top, right, bottom)
}

/// Insets the top edge of a client-space titlebar or caption-button rect below
/// the restored top resize border so `WM_GETTITLEBARINFOEX` agrees with
/// `WM_NCHITTEST` (no overlap between `rgrect[3]` and `HTTOP`).
#[cfg(any(target_os = "windows", test))]
const fn inset_titlebar_rect_top(rect: TitlebarHitRect, top_inset: i32) -> TitlebarHitRect {
    if top_inset <= 0 || rect.y >= top_inset {
        return rect;
    }
    let bottom = rect.bottom();
    if bottom <= top_inset {
        return rect;
    }
    TitlebarHitRect {
        x: rect.x,
        y: top_inset,
        width: rect.width,
        height: bottom.saturating_sub(top_inset),
    }
}

/// Physical-pixel window bounds `(left, top, right, bottom)` used to distinguish
/// a pure caption click from a window move/resize/snap drag.
#[cfg(any(target_os = "windows", test))]
type WindowBounds = (i32, i32, i32, i32);

/// Returns `true` when an `HTCAPTION` left-button interaction completed without
/// moving, resizing, or toggling the maximized state of the window (including
/// drags cancelled back to their starting bounds).
#[cfg(any(target_os = "windows", test))]
fn should_emit_caption_click(
    before: Option<WindowBounds>,
    after: Option<WindowBounds>,
    was_maximized: bool,
    is_maximized: bool,
    moved_during_capture: bool,
) -> bool {
    if moved_during_capture || was_maximized != is_maximized {
        return false;
    }
    match (before, after) {
        (Some(before_bounds), Some(after_bounds)) => before_bounds == after_bounds,
        _ => false,
    }
}

/// Computes the `TITLEBARINFOEX.rgstate[0]` flags for a visible custom title
/// bar while preserving `STATE_SYSTEM_FOCUSABLE` (`0x0010_0000`).
#[cfg(any(target_os = "windows", test))]
const fn normalize_titlebar_state(existing_state: u32) -> u32 {
    const STATE_SYSTEM_UNAVAILABLE: u32 = 0x0000_0001;
    const STATE_SYSTEM_INVISIBLE: u32 = 0x0000_8000;
    const STATE_SYSTEM_OFFSCREEN: u32 = 0x0001_0000;
    const STATE_SYSTEM_FOCUSABLE: u32 = 0x0010_0000;

    (existing_state & !(STATE_SYSTEM_UNAVAILABLE | STATE_SYSTEM_INVISIBLE | STATE_SYSTEM_OFFSCREEN))
        | STATE_SYSTEM_FOCUSABLE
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
        CAPTION_BUTTON_STATE_EVENT, CaptionButton, CaptionButtonStatePayload, ChromePalette,
        ResolvedTheme, TITLEBAR_INTERACTION_EVENT, TitlebarHitKind, TitlebarHitRect,
        TitlebarHitRegions, TitlebarInteractionKind, TitlebarInteractionPayload, WindowBounds,
        compute_nccalcsize_top, compute_overlay_height, hit_test_titlebar, inset_titlebar_rect_top,
        normalize_titlebar_state, rect_to_screen_bounds, should_emit_caption_click,
    };
    use parking_lot::Mutex;
    use std::collections::HashMap;
    use std::sync::{Arc, OnceLock};
    use tauri::{Emitter, Runtime, WebviewWindow};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_ROUND, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
    };
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, ClientToScreen, CombineRgn, CreateRectRgn, DeleteObject, EndPaint,
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, PAINTSTRUCT,
        RGN_OR, ScreenToClient, SetWindowRgn,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Controls::{HOVER_DEFAULT, MARGINS};
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        ReleaseCapture, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent,
    };
    use windows::Win32::UI::Shell::{
        ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, ABM_GETSTATE, ABS_AUTOHIDE,
        APPBARDATA, DefSubclassProc, RemoveWindowSubclass, SHAppBarMessage, SetWindowSubclass,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, EnableMenuItem, GWL_STYLE, GetClientRect,
        GetCursorPos, GetForegroundWindow, GetSystemMenu, GetWindowLongW, GetWindowRect, HTBOTTOM,
        HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLOSE, HTLEFT, HTMAXBUTTON, HTMINBUTTON, HTRIGHT,
        HTTOP, HTTOPLEFT, HTTOPRIGHT, HTTRANSPARENT, HWND_TOP, IsWindow, IsZoomed, MF_BYCOMMAND,
        MF_DISABLED, MF_ENABLED, MF_GRAYED, NCCALCSIZE_PARAMS, PostMessageW, RegisterClassW,
        SC_CLOSE, SC_KEYMENU, SC_MAXIMIZE, SC_MINIMIZE, SC_MOVE, SC_RESTORE, SC_SIZE, SM_CXFRAME,
        SM_CXPADDEDBORDER, SM_CYFRAME, SW_HIDE, SW_SHOWNA, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowPos,
        ShowWindow, TITLEBARINFOEX, TPM_LEFTALIGN, TPM_RETURNCMD, TrackPopupMenu, WA_INACTIVE,
        WM_ACTIVATE, WM_CAPTURECHANGED, WM_CREATE, WM_DPICHANGED, WM_ERASEBKGND,
        WM_GETTITLEBARINFOEX, WM_MOVING, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST,
        WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE,
        WM_NCRBUTTONDOWN, WM_NCRBUTTONUP, WM_NULL, WM_PAINT, WM_PARENTNOTIFY, WM_SIZE,
        WM_SYSCOMMAND, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_CLIPSIBLINGS, WS_EX_NOACTIVATE,
        WS_EX_NOREDIRECTIONBITMAP, WS_THICKFRAME, WS_VISIBLE,
    };
    use windows::core::w;

    const MAIN_SUBCLASS_ID: usize = 0x534F_4E41_0001;
    const MIN_RESIZE_BORDER_PX: i32 = 5;
    const DEFAULT_HEADER_HEIGHT_DIP: i32 = 48;
    const STATE_SYSTEM_INVISIBLE_FLAG: u32 = 0x0000_8000;
    const OVERLAY_CLASS_NAME: windows::core::PCWSTR = w!("SonaTitlebarHitOverlay");

    type StateEmitter = Arc<dyn Fn(CaptionButtonStatePayload) + Send + Sync>;
    type InteractionEmitter = Arc<dyn Fn(TitlebarInteractionPayload) + Send + Sync>;

    struct WindowChromeState {
        regions: TitlebarHitRegions,
        button_state: CaptionButtonStatePayload,
        overlay_hwnd: Option<isize>,
        emitter: StateEmitter,
        interaction_emitter: InteractionEmitter,
        tracking_caption_origin: Option<WindowBounds>,
        moved_during_caption_drag: bool,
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

    fn resize_hit_borders(hwnd: HWND) -> (i32, i32) {
        let dpi = get_window_dpi(hwnd);
        let padded = unsafe { GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) };
        let frame_x = unsafe { GetSystemMetricsForDpi(SM_CXFRAME, dpi) } + padded;
        // Use SM_CYFRAME (matching tao/Chromium) for the restored top hit-test
        // strip so it does not eat 11px+ off the top of the caption buttons at
        // high DPI while still giving a comfortable vertical resize edge.
        let top_hit_y = unsafe { GetSystemMetricsForDpi(SM_CYFRAME, dpi) };
        (
            frame_x.max(MIN_RESIZE_BORDER_PX),
            top_hit_y.max(MIN_RESIZE_BORDER_PX),
        )
    }

    fn maximized_frame_inset_y(hwnd: HWND) -> i32 {
        let dpi = get_window_dpi(hwnd);
        let padded = unsafe { GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) };
        let frame_y = unsafe { GetSystemMetricsForDpi(SM_CYFRAME, dpi) } + padded;
        frame_y.max(MIN_RESIZE_BORDER_PX)
    }

    fn is_window_foreground(hwnd: HWND) -> bool {
        unsafe { GetForegroundWindow() == hwnd }
    }

    fn default_header_height_px(hwnd: HWND) -> i32 {
        let dpi = get_window_dpi(hwnd) as i32;
        (DEFAULT_HEADER_HEIGHT_DIP * dpi + 48) / 96
    }

    fn hit_code(kind: TitlebarHitKind) -> Option<isize> {
        match kind {
            TitlebarHitKind::Client => None,
            TitlebarHitKind::Top => Some(HTTOP as isize),
            TitlebarHitKind::TopLeft => Some(HTTOPLEFT as isize),
            TitlebarHitKind::TopRight => Some(HTTOPRIGHT as isize),
            TitlebarHitKind::MinButton => Some(HTMINBUTTON as isize),
            TitlebarHitKind::MaxButton => Some(HTMAXBUTTON as isize),
            TitlebarHitKind::CloseButton => Some(HTCLOSE as isize),
            TitlebarHitKind::Caption => Some(HTCAPTION as isize),
        }
    }

    fn caption_button_from_hit(hit: u32) -> Option<CaptionButton> {
        match hit {
            HTMINBUTTON => Some(CaptionButton::Minimize),
            HTMAXBUTTON => Some(CaptionButton::Maximize),
            HTCLOSE => Some(CaptionButton::Close),
            _ => None,
        }
    }

    fn is_titlebar_hit(hit: u32) -> bool {
        matches!(hit, HTCAPTION | HTMINBUTTON | HTMAXBUTTON | HTCLOSE)
    }

    fn is_forwardable_frame_hit(hit: u32) -> bool {
        matches!(
            hit,
            HTCAPTION
                | HTTOP
                | HTTOPLEFT
                | HTTOPRIGHT
                | HTLEFT
                | HTRIGHT
                | HTBOTTOM
                | HTBOTTOMLEFT
                | HTBOTTOMRIGHT
        )
    }

    fn unpack_screen_point(lparam: LPARAM) -> POINT {
        let raw_x = ((lparam.0 as u32) & 0xFFFF) as i16 as i32;
        let raw_y = (((lparam.0 as u32) >> 16) & 0xFFFF) as i16 as i32;
        POINT { x: raw_x, y: raw_y }
    }

    fn window_style(hwnd: HWND) -> u32 {
        unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 }
    }

    fn has_resize_frame(hwnd: HWND) -> bool {
        (window_style(hwnd) & WS_THICKFRAME.0) != 0
    }

    fn has_caption_frame(hwnd: HWND) -> bool {
        (window_style(hwnd) & (WS_CAPTION.0 | WS_THICKFRAME.0)) != 0
    }

    fn classify_screen_point(parent: HWND, lparam: LPARAM) -> TitlebarHitKind {
        let mut pt = unpack_screen_point(lparam);
        if !unsafe { ScreenToClient(parent, &mut pt) }.as_bool() {
            return TitlebarHitKind::Client;
        }
        let mut client_rect = RECT::default();
        if unsafe { GetClientRect(parent, &mut client_rect) }.is_err() {
            return TitlebarHitKind::Client;
        }
        let regions = window_state(parent)
            .map(|state| state.lock().regions.clone())
            .unwrap_or_default();
        let allow_top_resize = !unsafe { IsZoomed(parent) }.as_bool() && has_resize_frame(parent);
        let (resize_x, resize_y) = resize_hit_borders(parent);
        hit_test_titlebar(
            pt.x,
            pt.y,
            client_rect.right.saturating_sub(client_rect.left),
            resize_x,
            resize_y,
            allow_top_resize,
            &regions,
        )
    }

    fn get_window_bounds(hwnd: HWND) -> Option<WindowBounds> {
        let mut rect = RECT::default();
        unsafe { GetWindowRect(hwnd, &mut rect) }
            .ok()
            .map(|()| (rect.left, rect.top, rect.right, rect.bottom))
    }

    fn emit_titlebar_interaction(hwnd: HWND, kind: TitlebarInteractionKind) {
        let Some(state) = window_state(hwnd) else {
            return;
        };
        let emitter = Arc::clone(&state.lock().interaction_emitter);
        emitter(TitlebarInteractionPayload { kind });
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

    fn handle_caption_button_move(parent: HWND, track_hwnd: HWND, hit: u32) {
        let hit_button = caption_button_from_hit(hit);
        if hit_button.is_some() {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_NONCLIENT | TME_LEAVE,
                hwndTrack: track_hwnd,
                dwHoverTime: HOVER_DEFAULT,
            };
            let _ = unsafe { TrackMouseEvent(&mut tme) };
        }
        emit_button_state_if_changed(parent, |s| {
            s.apply_mouse_move(hit_button);
        });
    }

    fn handle_caption_button_down(parent: HWND, hit: u32) -> bool {
        let Some(button) = caption_button_from_hit(hit) else {
            return false;
        };
        if button == CaptionButton::Maximize {
            let _ = unsafe { SetForegroundWindow(parent) };
        }
        emit_button_state_if_changed(parent, |s| {
            s.set_hovered(Some(button));
            s.set_pressed(Some(button));
        });
        true
    }

    fn handle_caption_button_up(parent: HWND, hit: u32) -> bool {
        let hit_button = caption_button_from_hit(hit);
        let mut activated = None;
        emit_button_state_if_changed(parent, |s| {
            activated = s.apply_mouse_up(hit_button);
        });
        if let Some(button) = activated {
            let cmd = match button {
                CaptionButton::Minimize => SC_MINIMIZE,
                CaptionButton::Maximize => {
                    if unsafe { IsZoomed(parent) }.as_bool() {
                        SC_RESTORE
                    } else {
                        SC_MAXIMIZE
                    }
                }
                CaptionButton::Close => SC_CLOSE,
            };
            let _ = unsafe {
                PostMessageW(Some(parent), WM_SYSCOMMAND, WPARAM(cmd as usize), LPARAM(0))
            };
        }
        hit_button.is_some()
    }

    fn register_overlay_class() {
        static REGISTERED: OnceLock<()> = OnceLock::new();
        REGISTERED.get_or_init(|| unsafe {
            let instance = GetModuleHandleW(None).unwrap_or_default();
            let class = WNDCLASSW {
                lpfnWndProc: Some(overlay_wnd_proc),
                hInstance: instance.into(),
                lpszClassName: OVERLAY_CLASS_NAME,
                ..Default::default()
            };
            let _ = RegisterClassW(&class);
        });
    }

    fn ensure_overlay_window(parent: HWND) -> Option<HWND> {
        if let Some(existing) = window_state(parent).and_then(|s| s.lock().overlay_hwnd) {
            return Some(HWND(existing as *mut _));
        }
        register_overlay_class();
        let instance = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
        // Use WS_EX_NOREDIRECTIONBITMAP (without WS_EX_TRANSPARENT) so the
        // region-clipped child overlay allocates no GDI redirection surface,
        // does not clip WebView2 painting, and is never skipped by
        // ChildWindowFromPointEx(..., CWP_SKIPTRANSPARENT) / shell hit-testing.
        let overlay = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE,
                OVERLAY_CLASS_NAME,
                w!(""),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
                0,
                0,
                0,
                0,
                Some(parent),
                None,
                Some(instance.into()),
                Some(parent.0 as *const _),
            )
        };
        let Ok(overlay_hwnd) = overlay else {
            log::warn!("[WindowsChrome] Failed to create titlebar hit overlay window");
            return None;
        };
        if let Some(state) = window_state(parent) {
            state.lock().overlay_hwnd = Some(overlay_hwnd.0 as isize);
        }
        Some(overlay_hwnd)
    }

    fn add_rect_to_region(target: windows::Win32::Graphics::Gdi::HRGN, rect: TitlebarHitRect) {
        if !rect.is_non_empty() {
            return;
        }
        unsafe {
            let part = CreateRectRgn(
                rect.x,
                rect.y,
                rect.x.saturating_add(rect.width),
                rect.y.saturating_add(rect.height),
            );
            if !part.is_invalid() {
                let _ = CombineRgn(Some(target), Some(target), Some(part), RGN_OR);
                let _ = DeleteObject(part.into());
            }
        }
    }

    fn sync_overlay_window(parent: HWND) {
        let Some(state) = window_state(parent) else {
            return;
        };
        let regions = state.lock().regions.clone();
        let Some(overlay) = ensure_overlay_window(parent) else {
            return;
        };

        let mut client_rect = RECT::default();
        if unsafe { GetClientRect(parent, &mut client_rect) }.is_err() {
            return;
        }
        let client_width = client_rect.right.saturating_sub(client_rect.left);
        let allow_top_resize = !unsafe { IsZoomed(parent) }.as_bool() && has_resize_frame(parent);
        let (_, resize_y) = resize_hit_borders(parent);
        let overlay_height = compute_overlay_height(allow_top_resize, resize_y, &regions);

        if client_width <= 0 || overlay_height <= 0 {
            unsafe {
                let empty = CreateRectRgn(0, 0, 0, 0);
                if !empty.is_invalid() && SetWindowRgn(overlay, Some(empty), false) == 0 {
                    // Windows only takes ownership of the region handle on success.
                    let _ = DeleteObject(empty.into());
                }
                let _ = ShowWindow(overlay, SW_HIDE);
            }
            return;
        }

        unsafe {
            let region = CreateRectRgn(0, 0, 0, 0);
            if !region.is_invalid() {
                if allow_top_resize && resize_y > 0 {
                    add_rect_to_region(
                        region,
                        TitlebarHitRect {
                            x: 0,
                            y: 0,
                            width: client_width,
                            height: resize_y,
                        },
                    );
                }
                for btn in [
                    regions.minimize_button,
                    regions.maximize_button,
                    regions.close_button,
                ]
                .into_iter()
                .flatten()
                {
                    add_rect_to_region(region, btn);
                }
                for rect in &regions.caption_rects {
                    add_rect_to_region(region, *rect);
                }
                if SetWindowRgn(overlay, Some(region), false) == 0 {
                    // Windows only takes ownership of `region` when SetWindowRgn succeeds.
                    let _ = DeleteObject(region.into());
                }
            }

            let _ = SetWindowPos(
                overlay,
                Some(HWND_TOP),
                0,
                0,
                client_width,
                overlay_height,
                SWP_NOACTIVATE,
            );
            let _ = ShowWindow(overlay, SW_SHOWNA);
        }
    }

    fn raise_overlay_z_order(parent: HWND) {
        let Some(overlay) = window_state(parent).and_then(|s| s.lock().overlay_hwnd) else {
            return;
        };
        unsafe {
            let _ = SetWindowPos(
                HWND(overlay as *mut _),
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    fn open_system_menu_at(hwnd: HWND, screen_x: i32, screen_y: i32) {
        unsafe {
            if !IsWindow(Some(hwnd)).as_bool() {
                return;
            }
            let menu = GetSystemMenu(hwnd, false);
            if menu.is_invalid() {
                return;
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

            // Win32 requires the owner window to be foreground before TrackPopupMenu
            // so clicking outside dismisses the menu reliably (even when opened from
            // an inactive window via the WS_EX_NOACTIVATE overlay).
            let _ = SetForegroundWindow(hwnd);
            let selected = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_LEFTALIGN,
                screen_x,
                screen_y,
                Some(0),
                hwnd,
                None,
            );
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            if selected.0 != 0 {
                let _ = PostMessageW(
                    Some(hwnd),
                    WM_SYSCOMMAND,
                    WPARAM(selected.0 as usize),
                    LPARAM(0),
                );
            }
        }
    }

    fn fill_titlebar_info_ex(hwnd: HWND, info: &mut TITLEBARINFOEX) {
        let Some(state) = window_state(hwnd) else {
            return;
        };
        let regions = state.lock().regions.clone();
        let mut client_rect = RECT::default();
        if unsafe { GetClientRect(hwnd, &mut client_rect) }.is_err() {
            return;
        }
        let mut origin = POINT { x: 0, y: 0 };
        if !unsafe { ClientToScreen(hwnd, &mut origin) }.as_bool() {
            return;
        }

        let client_width = client_rect.right.saturating_sub(client_rect.left);
        let header_height = regions
            .header_height_px
            .filter(|h| *h > 0)
            .unwrap_or_else(|| default_header_height_px(hwnd));
        let top_inset = if !unsafe { IsZoomed(hwnd) }.as_bool() && has_resize_frame(hwnd) {
            resize_hit_borders(hwnd).1
        } else {
            0
        };
        let titlebar_rect = inset_titlebar_rect_top(
            TitlebarHitRect {
                x: 0,
                y: 0,
                width: client_width,
                height: header_height,
            },
            top_inset,
        );
        let (tl, tt, tr, tb) = rect_to_screen_bounds(titlebar_rect, origin.x, origin.y);
        info.rcTitleBar = RECT {
            left: tl,
            top: tt,
            right: tr,
            bottom: tb,
        };
        info.rgstate[0] = normalize_titlebar_state(info.rgstate[0]);

        // Help button is unused.
        info.rgstate[4] = STATE_SYSTEM_INVISIBLE_FLAG;
        info.rgrect[4] = RECT::default();

        for (index, maybe_rect) in [
            (2usize, regions.minimize_button),
            (3usize, regions.maximize_button),
            (5usize, regions.close_button),
        ] {
            if let Some(rect) = maybe_rect.filter(|r| r.is_non_empty()) {
                let adjusted = inset_titlebar_rect_top(rect, top_inset);
                let (left, top, right, bottom) =
                    rect_to_screen_bounds(adjusted, origin.x, origin.y);
                info.rgstate[index] = 0;
                info.rgrect[index] = RECT {
                    left,
                    top,
                    right,
                    bottom,
                };
            }
        }
    }

    fn open_system_menu_anchored_top_left(hwnd: HWND) {
        let header_height = window_state(hwnd)
            .and_then(|s| s.lock().regions.header_height_px)
            .filter(|h| *h > 0)
            .unwrap_or_else(|| default_header_height_px(hwnd));
        let mut anchor = POINT {
            x: 0,
            y: header_height,
        };
        if unsafe { ClientToScreen(hwnd, &mut anchor) }.as_bool() {
            open_system_menu_at(hwnd, anchor.x, anchor.y);
        } else {
            let mut cursor = POINT::default();
            let _ = unsafe { GetCursorPos(&mut cursor) };
            open_system_menu_at(hwnd, cursor.x, cursor.y);
        }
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

        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut monitor_info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !unsafe { GetMonitorInfoW(monitor, &mut monitor_info) }.as_bool() {
            return;
        }

        let monitor_rect = monitor_info.rcMonitor;
        // ABM_GETAUTOHIDEBAREX queries per-monitor appbars so secondary monitor
        // auto-hide taskbars are also uncovered when maximized there.
        let has_auto_hide_bar_on_edge = |edge: u32| -> bool {
            let mut bar_data = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                uEdge: edge,
                rc: monitor_rect,
                ..Default::default()
            };
            unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut bar_data) != 0 }
        };

        if has_auto_hide_bar_on_edge(ABE_LEFT) {
            rect.left = rect.left.saturating_add(1);
        }
        if has_auto_hide_bar_on_edge(ABE_TOP) {
            rect.top = rect.top.saturating_add(1);
        }
        if has_auto_hide_bar_on_edge(ABE_RIGHT) {
            rect.right = rect.right.saturating_sub(1);
        }
        if has_auto_hide_bar_on_edge(ABE_BOTTOM) {
            rect.bottom = rect.bottom.saturating_sub(1);
        }
    }

    unsafe extern "system" fn overlay_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let parent =
            unsafe { windows::Win32::UI::WindowsAndMessaging::GetParent(hwnd).unwrap_or_default() };
        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let _ = unsafe { BeginPaint(hwnd, &mut ps) };
                let _ = unsafe { EndPaint(hwnd, &ps) };
                return LRESULT(0);
            }
            WM_GETTITLEBARINFOEX if !parent.is_invalid() => {
                return unsafe { SendMessageW(parent, msg, Some(wparam), Some(lparam)) };
            }
            WM_NCHITTEST => {
                if !parent.is_invalid() {
                    if let Some(code) = hit_code(classify_screen_point(parent, lparam)) {
                        return LRESULT(code);
                    }
                    return LRESULT(HTTRANSPARENT as isize);
                }
            }
            WM_NCMOUSEMOVE => {
                if !parent.is_invalid() {
                    handle_caption_button_move(parent, hwnd, wparam.0 as u32);
                }
            }
            WM_NCMOUSELEAVE => {
                if !parent.is_invalid() {
                    emit_button_state_if_changed(parent, |s| s.clear_buttons());
                }
            }
            WM_CAPTURECHANGED => {
                if !parent.is_invalid() {
                    emit_button_state_if_changed(parent, |s| s.set_pressed(None));
                }
            }
            WM_NCLBUTTONDOWN => {
                let hit = wparam.0 as u32;
                if !parent.is_invalid() {
                    if handle_caption_button_down(parent, hit) {
                        emit_titlebar_interaction(parent, TitlebarInteractionKind::PointerDown);
                        return LRESULT(0);
                    }
                    if is_forwardable_frame_hit(hit) {
                        emit_titlebar_interaction(parent, TitlebarInteractionKind::PointerDown);
                        let _ = unsafe { ReleaseCapture() };
                        if hit == HTCAPTION {
                            let before = get_window_bounds(parent);
                            let was_maximized = unsafe { IsZoomed(parent) }.as_bool();
                            if let Some(state) = window_state(parent) {
                                let mut guard = state.lock();
                                guard.tracking_caption_origin = before;
                                guard.moved_during_caption_drag = false;
                            }
                            let result = unsafe {
                                SendMessageW(parent, WM_NCLBUTTONDOWN, Some(wparam), Some(lparam))
                            };
                            let after = get_window_bounds(parent);
                            let is_maximized = unsafe { IsZoomed(parent) }.as_bool();
                            let moved_during_capture = window_state(parent)
                                .map(|state| {
                                    let mut guard = state.lock();
                                    guard.tracking_caption_origin = None;
                                    let moved = guard.moved_during_caption_drag;
                                    guard.moved_during_caption_drag = false;
                                    moved
                                })
                                .unwrap_or(false);
                            if should_emit_caption_click(
                                before,
                                after,
                                was_maximized,
                                is_maximized,
                                moved_during_capture,
                            ) {
                                emit_titlebar_interaction(
                                    parent,
                                    TitlebarInteractionKind::CaptionClick,
                                );
                            }
                            return result;
                        }
                        return unsafe {
                            SendMessageW(parent, WM_NCLBUTTONDOWN, Some(wparam), Some(lparam))
                        };
                    }
                }
            }
            WM_NCLBUTTONUP => {
                let hit = wparam.0 as u32;
                if !parent.is_invalid() && handle_caption_button_up(parent, hit) {
                    return LRESULT(0);
                }
            }
            WM_NCLBUTTONDBLCLK => {
                let hit = wparam.0 as u32;
                if !parent.is_invalid() && hit == HTCAPTION {
                    return unsafe {
                        SendMessageW(parent, WM_NCLBUTTONDBLCLK, Some(wparam), Some(lparam))
                    };
                }
            }
            WM_NCRBUTTONDOWN if is_titlebar_hit(wparam.0 as u32) => {
                if !parent.is_invalid() {
                    emit_titlebar_interaction(parent, TitlebarInteractionKind::PointerDown);
                }
                return LRESULT(0);
            }
            WM_NCRBUTTONUP if !parent.is_invalid() && is_titlebar_hit(wparam.0 as u32) => {
                let pt = unpack_screen_point(lparam);
                open_system_menu_at(parent, pt.x, pt.y);
                return LRESULT(0);
            }
            _ => {}
        }
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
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
            WM_NCCALCSIZE if lparam.0 != 0 => {
                if !has_caption_frame(hwnd) {
                    return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
                }
                let client_rect = if wparam.0 == 0 {
                    unsafe { &mut *(lparam.0 as *mut RECT) }
                } else {
                    unsafe { &mut (*(lparam.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0] }
                };
                let orig_top = client_rect.top;
                let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
                let is_maximized = unsafe { IsZoomed(hwnd) }.as_bool();
                let frame_y = maximized_frame_inset_y(hwnd);
                client_rect.top = compute_nccalcsize_top(orig_top, is_maximized, frame_y);
                if is_maximized {
                    adjust_for_auto_hide_taskbar(hwnd, client_rect);
                }
                return result;
            }
            WM_GETTITLEBARINFOEX if lparam.0 != 0 => {
                let _ = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
                let info = unsafe { &mut *(lparam.0 as *mut TITLEBARINFOEX) };
                if info.cbSize as usize >= std::mem::size_of::<TITLEBARINFOEX>() {
                    fill_titlebar_info_ex(hwnd, info);
                    return LRESULT(1);
                }
                return LRESULT(0);
            }
            WM_NCHITTEST => {
                if let Some(code) = hit_code(classify_screen_point(hwnd, lparam)) {
                    return LRESULT(code);
                }
            }
            WM_NCMOUSEMOVE => {
                handle_caption_button_move(hwnd, hwnd, wparam.0 as u32);
            }
            WM_NCMOUSELEAVE => {
                emit_button_state_if_changed(hwnd, |s| s.clear_buttons());
            }
            WM_CAPTURECHANGED => {
                emit_button_state_if_changed(hwnd, |s| s.set_pressed(None));
            }
            WM_MOVING if lparam.0 != 0 => {
                let rect = unsafe { &*(lparam.0 as *const RECT) };
                let current = (rect.left, rect.top, rect.right, rect.bottom);
                if let Some(state) = window_state(hwnd) {
                    let mut guard = state.lock();
                    if let Some(origin) = guard.tracking_caption_origin
                        && current != origin
                    {
                        guard.moved_during_caption_drag = true;
                    }
                }
            }
            WM_NCLBUTTONDOWN if handle_caption_button_down(hwnd, wparam.0 as u32) => {
                emit_titlebar_interaction(hwnd, TitlebarInteractionKind::PointerDown);
                return LRESULT(0);
            }
            WM_NCLBUTTONUP if handle_caption_button_up(hwnd, wparam.0 as u32) => {
                return LRESULT(0);
            }
            WM_NCRBUTTONDOWN if is_titlebar_hit(wparam.0 as u32) => {
                emit_titlebar_interaction(hwnd, TitlebarInteractionKind::PointerDown);
                return LRESULT(0);
            }
            WM_NCRBUTTONUP if is_titlebar_hit(wparam.0 as u32) => {
                let pt = unpack_screen_point(lparam);
                open_system_menu_at(hwnd, pt.x, pt.y);
                return LRESULT(0);
            }
            WM_SYSCOMMAND
                if (wparam.0 & 0xFFF0) == SC_KEYMENU as usize && lparam.0 == ' ' as isize =>
            {
                open_system_menu_anchored_top_left(hwnd);
                return LRESULT(0);
            }
            WM_PARENTNOTIFY if (wparam.0 & 0xFFFF) as u32 == WM_CREATE => {
                raise_overlay_z_order(hwnd);
            }
            WM_SIZE | WM_DPICHANGED => {
                emit_button_state_if_changed(hwnd, |s| s.set_pressed(None));
                let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
                sync_overlay_window(hwnd);
                return result;
            }
            WM_ACTIVATE => {
                let active = (wparam.0 & 0xFFFF) != WA_INACTIVE as usize;
                emit_button_state_if_changed(hwnd, |s| s.set_window_active(active));
            }
            WM_NCDESTROY => {
                if let Some(state) = registry().lock().remove(&(hwnd.0 as isize))
                    && let Some(overlay) = state.lock().overlay_hwnd.take()
                {
                    let _ = unsafe { DestroyWindow(HWND(overlay as *mut _)) };
                }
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
        let interaction_window = window.clone();
        let interaction_emitter: InteractionEmitter = Arc::new(move |payload| {
            let _ = interaction_window.emit(TITLEBAR_INTERACTION_EVENT, payload);
        });

        let mut inserted = false;
        let initial_button_state = CaptionButtonStatePayload {
            window_active: Some(is_window_foreground(hwnd)),
            ..CaptionButtonStatePayload::default()
        };
        registry().lock().entry(key).or_insert_with(|| {
            inserted = true;
            Arc::new(Mutex::new(WindowChromeState {
                regions: TitlebarHitRegions::default(),
                button_state: initial_button_state,
                overlay_hwnd: None,
                emitter,
                interaction_emitter,
                tracking_caption_origin: None,
                moved_during_caption_drag: false,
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
                if inserted {
                    registry().lock().remove(&key);
                }
                return Err("SetWindowSubclass failed for main window".to_string());
            }

            sync_overlay_window(hwnd);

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
        regions: TitlebarHitRegions,
    ) -> Result<(), String> {
        let raw = window.hwnd().map_err(|e| e.to_string())?;
        let hwnd_raw = raw.0 as isize;
        let hwnd = HWND(hwnd_raw as *mut _);
        if let Some(state) = window_state(hwnd) {
            state.lock().regions = regions;
            let _ = window.run_on_main_thread(move || {
                let main_hwnd = HWND(hwnd_raw as *mut _);
                sync_overlay_window(main_hwnd);
                // Re-broadcast the real Win32 foreground activation state so a
                // newly mounted WebView2 cannot stay stuck in an unfocused look
                // when tao's outer HWND lost keyboard focus to WebView2 on boot.
                let active = is_window_foreground(main_hwnd);
                if let Some(state) = window_state(main_hwnd) {
                    let (payload, emitter) = {
                        let mut guard = state.lock();
                        guard.button_state.set_window_active(active);
                        (guard.button_state, Arc::clone(&guard.emitter))
                    };
                    emitter(payload);
                }
            });
        }
        Ok(())
    }

    pub fn open_system_menu<R: Runtime>(
        window: &WebviewWindow<R>,
        fallback_x: i32,
        fallback_y: i32,
    ) -> Result<(), String> {
        let raw = window.hwnd().map_err(|e| e.to_string())?;
        let hwnd_raw = raw.0 as isize;
        let _ = window.run_on_main_thread(move || {
            let mut cursor = POINT {
                x: fallback_x,
                y: fallback_y,
            };
            unsafe {
                let _ = GetCursorPos(&mut cursor);
            }
            open_system_menu_at(HWND(hwnd_raw as *mut _), cursor.x, cursor.y);
        });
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
    regions: TitlebarHitRegions,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        imp::update_hit_regions(window, regions)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, regions);
        Ok(())
    }
}

/// Opens the native OS system menu at the current cursor position on Windows,
/// or a native GTK popup menu on Linux.
pub fn show_system_menu<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
    x: i32,
    y: i32,
    labels: Option<&SystemMenuLabels>,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let _ = labels;
        imp::open_system_menu(window, x, y)
    }

    #[cfg(target_os = "linux")]
    {
        let _ = (x, y);
        super::linux_chrome::show_linux_system_menu(window, labels)
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = (window, x, y, labels);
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
    fn classifies_top_resize_buttons_and_caption_regions() {
        let regions = TitlebarHitRegions {
            minimize_button: Some(TitlebarHitRect {
                x: 1062,
                y: 0,
                width: 46,
                height: 48,
            }),
            maximize_button: Some(TitlebarHitRect {
                x: 1108,
                y: 0,
                width: 46,
                height: 48,
            }),
            close_button: Some(TitlebarHitRect {
                x: 1154,
                y: 0,
                width: 46,
                height: 48,
            }),
            caption_rects: vec![TitlebarHitRect {
                x: 200,
                y: 0,
                width: 240,
                height: 48,
            }],
            header_height_px: Some(48),
        };

        assert_eq!(
            hit_test_titlebar(2, 2, 1200, 8, 6, true, &regions),
            TitlebarHitKind::TopLeft
        );
        assert_eq!(
            hit_test_titlebar(1196, 2, 1200, 8, 6, true, &regions),
            TitlebarHitKind::TopRight
        );
        assert_eq!(
            hit_test_titlebar(500, 3, 1200, 8, 6, true, &regions),
            TitlebarHitKind::Top
        );
        assert_eq!(
            hit_test_titlebar(1080, 20, 1200, 8, 6, true, &regions),
            TitlebarHitKind::MinButton
        );
        assert_eq!(
            hit_test_titlebar(1120, 20, 1200, 8, 6, true, &regions),
            TitlebarHitKind::MaxButton
        );
        assert_eq!(
            hit_test_titlebar(1170, 20, 1200, 8, 6, true, &regions),
            TitlebarHitKind::CloseButton
        );
        assert_eq!(
            hit_test_titlebar(250, 20, 1200, 8, 6, true, &regions),
            TitlebarHitKind::Caption
        );
        // Top resize strip is disabled when maximized or fullscreen so buttons/client own y=0.
        assert_eq!(
            hit_test_titlebar(1120, 0, 1200, 8, 6, false, &regions),
            TitlebarHitKind::MaxButton
        );
        assert_eq!(
            hit_test_titlebar(500, 0, 1200, 8, 6, false, &TitlebarHitRegions::default()),
            TitlebarHitKind::Client
        );
        assert_eq!(
            hit_test_titlebar(500, 20, 1200, 8, 6, true, &regions),
            TitlebarHitKind::Client
        );
    }

    #[test]
    fn computes_overlay_height_across_buttons_and_captions() {
        let empty = TitlebarHitRegions::default();
        // Maximized or borderless fullscreen with empty regions hides the overlay completely.
        assert_eq!(compute_overlay_height(false, 8, &empty), 0);
        assert_eq!(compute_overlay_height(true, 8, &empty), 8);

        let regions = TitlebarHitRegions {
            maximize_button: Some(TitlebarHitRect {
                x: 100,
                y: 0,
                width: 46,
                height: 48,
            }),
            caption_rects: vec![TitlebarHitRect {
                x: 0,
                y: 0,
                width: 90,
                height: 24,
            }],
            ..Default::default()
        };
        assert_eq!(compute_overlay_height(false, 8, &regions), 48);
    }

    #[test]
    fn tracks_caption_button_hover_press_and_cancel_release() {
        let mut payload = CaptionButtonStatePayload::default();
        payload.apply_mouse_move(Some(CaptionButton::Minimize));
        assert!(payload.minimize_hovered);

        payload.set_pressed(Some(CaptionButton::Minimize));
        assert!(payload.minimize_pressed);
        assert!(!payload.maximize_hovered);

        // Dragging onto another button while pressed suppresses the other button's hover.
        payload.apply_mouse_move(Some(CaptionButton::Close));
        assert!(!payload.minimize_hovered);
        assert!(!payload.close_hovered);
        assert!(payload.minimize_pressed);

        // Releasing over a different area (e.g. HTCAPTION) clears pressed without activating.
        assert_eq!(payload.apply_mouse_up(None), None);
        assert_eq!(payload, CaptionButtonStatePayload::default());

        // Pressing, dragging away, dragging back, and releasing activates the same button.
        payload.set_hovered(Some(CaptionButton::Close));
        payload.set_pressed(Some(CaptionButton::Close));
        payload.apply_mouse_move(None);
        assert!(!payload.close_hovered);
        assert!(payload.close_pressed);
        payload.apply_mouse_move(Some(CaptionButton::Close));
        assert!(payload.close_hovered);
        assert_eq!(
            payload.apply_mouse_up(Some(CaptionButton::Close)),
            Some(CaptionButton::Close)
        );
        assert_eq!(payload, CaptionButtonStatePayload::default());
    }

    #[test]
    fn converts_client_titlebar_rect_to_screen_bounds() {
        let rect = TitlebarHitRect {
            x: 1785,
            y: 0,
            width: 69,
            height: 72,
        };
        assert_eq!(
            rect_to_screen_bounds(rect, 284, 156),
            (2069, 156, 2138, 228)
        );
    }

    #[test]
    fn insets_restored_titlebar_rect_below_top_resize_strip() {
        let max_btn = TitlebarHitRect {
            x: 1761,
            y: 0,
            width: 69,
            height: 72,
        };
        assert_eq!(
            inset_titlebar_rect_top(max_btn, 5),
            TitlebarHitRect {
                x: 1761,
                y: 5,
                width: 69,
                height: 67,
            }
        );
        // Maximized windows have zero top inset and keep the full rect.
        assert_eq!(inset_titlebar_rect_top(max_btn, 0), max_btn);
        // Rects already below the resize strip are untouched.
        let lower = TitlebarHitRect {
            x: 1761,
            y: 8,
            width: 69,
            height: 40,
        };
        assert_eq!(inset_titlebar_rect_top(lower, 5), lower);
    }

    #[test]
    fn normalizes_titlebar_state_while_keeping_focusable_flag() {
        const STATE_SYSTEM_UNAVAILABLE: u32 = 0x0000_0001;
        const STATE_SYSTEM_INVISIBLE: u32 = 0x0000_8000;
        const STATE_SYSTEM_OFFSCREEN: u32 = 0x0001_0000;
        const STATE_SYSTEM_FOCUSABLE: u32 = 0x0010_0000;

        assert_eq!(normalize_titlebar_state(0), STATE_SYSTEM_FOCUSABLE);
        assert_eq!(
            normalize_titlebar_state(
                STATE_SYSTEM_UNAVAILABLE
                    | STATE_SYSTEM_INVISIBLE
                    | STATE_SYSTEM_OFFSCREEN
                    | STATE_SYSTEM_FOCUSABLE
            ),
            STATE_SYSTEM_FOCUSABLE
        );
    }

    #[test]
    fn preserves_window_active_flag_across_button_hover_and_leave() {
        let mut payload = CaptionButtonStatePayload::default();
        payload.set_window_active(true);
        assert_eq!(payload.window_active, Some(true));

        payload.apply_mouse_move(Some(CaptionButton::Maximize));
        assert!(payload.maximize_hovered);
        assert_eq!(payload.window_active, Some(true));

        payload.clear_buttons();
        assert!(!payload.maximize_hovered);
        assert_eq!(payload.window_active, Some(true));

        payload.apply_mouse_move(Some(CaptionButton::Close));
        payload.set_window_active(false);
        assert!(!payload.close_hovered);
        assert_eq!(payload.window_active, Some(false));
    }

    #[test]
    fn distinguishes_pure_caption_clicks_from_window_drags() {
        let origin = Some((100, 100, 1100, 800));
        let moved = Some((124, 118, 1124, 818));

        // Pure click without movement or state change emits a caption click.
        assert!(should_emit_caption_click(
            origin, origin, false, false, false
        ));
        assert!(should_emit_caption_click(origin, origin, true, true, false));

        // Moving the window suppresses caption click.
        assert!(!should_emit_caption_click(
            origin, moved, false, false, false
        ));
        // Unmaximizing via drag suppresses caption click even if bounds matched.
        assert!(!should_emit_caption_click(
            origin, origin, true, false, false
        ));
        // Dragging away and cancelling back to the starting bounds suppresses caption click.
        assert!(!should_emit_caption_click(
            origin, origin, false, false, true
        ));
        // Missing window bounds never emit spurious caption clicks.
        assert!(!should_emit_caption_click(
            None, origin, false, false, false
        ));
        assert!(!should_emit_caption_click(
            origin, None, false, false, false
        ));
    }

    #[test]
    fn serializes_titlebar_interaction_payloads_in_expected_wire_format() {
        assert_eq!(
            serde_json::to_string(&TitlebarInteractionPayload {
                kind: TitlebarInteractionKind::PointerDown,
            })
            .unwrap(),
            r#"{"kind":"pointer-down"}"#
        );
        assert_eq!(
            serde_json::to_string(&TitlebarInteractionPayload {
                kind: TitlebarInteractionKind::CaptionClick,
            })
            .unwrap(),
            r#"{"kind":"caption-click"}"#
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
