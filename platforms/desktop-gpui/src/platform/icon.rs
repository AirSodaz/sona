//! Native application icon (Taskbar / Alt-Tab on Windows, Dock on macOS) and
//! native window hide/restore helpers for Minimize-to-Tray parity.

use gpui_kit::{AssetSource as _, Window};

use crate::assets::SonaAssets;

/// Decoded 32-bit RGBA bitmap ready for OS icon APIs (`tray-icon`, Win32 `HICON`).
#[derive(Debug, Clone)]
pub struct RgbaIconData {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Decodes an embedded PNG asset (e.g. `sona/icons/32x32.png`) into packed
/// 8-bit RGBA pixels.
pub fn decode_embedded_png_rgba(asset_path: &str) -> Result<RgbaIconData, String> {
    let bytes = SonaAssets
        .load(asset_path)
        .map_err(|e| format!("failed to load asset '{asset_path}': {e}"))?
        .ok_or_else(|| format!("embedded asset '{asset_path}' not found"))?;
    decode_png_bytes_rgba(&bytes)
}

pub fn decode_png_bytes_rgba(bytes: &[u8]) -> Result<RgbaIconData, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("PNG header error: {e}"))?;
    let buf_len = reader
        .output_buffer_size()
        .ok_or_else(|| "PNG buffer size overflow".to_string())?;
    let mut buf = vec![0u8; buf_len];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("PNG decode error: {e}"))?;
    let raw = &buf[..info.buffer_size()];

    let rgba = match info.color_type {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for chunk in raw.as_chunks::<3>().0 {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for chunk in raw.as_chunks::<2>().0 {
                out.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for &g in raw {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        other => return Err(format!("unsupported PNG color type: {other:?}")),
    };

    Ok(RgbaIconData {
        rgba,
        width: info.width,
        height: info.height,
    })
}

/// Applies the Sona application icon to the macOS Dock (and sets activation
/// policy to Regular on normal launch). Safe to call on all platforms.
pub fn install_app_dock_icon() {
    #[cfg(target_os = "macos")]
    {
        use objc2::AnyThread as _;
        use objc2_app_kit::{NSApplication, NSImage};
        use objc2_foundation::{MainThreadMarker, NSData};

        if let Some(mtm) = MainThreadMarker::new()
            && let Ok(Some(bytes)) = SonaAssets.load("sona/icons/128x128@2x.png")
        {
            let data = NSData::with_bytes(&bytes);
            if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
                let app = NSApplication::sharedApplication(mtm);
                unsafe {
                    app.setApplicationIconImage(Some(&image));
                }
            }
        }
    }
}

/// Sets macOS Dock visibility: `true` = `Regular` (Dock icon visible),
/// `false` = `Accessory` (menu-bar only when minimized to tray).
pub fn set_dock_visible(_visible: bool) {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
        use objc2_foundation::MainThreadMarker;

        if let Some(mtm) = MainThreadMarker::new() {
            let app = NSApplication::sharedApplication(mtm);
            let policy = if _visible {
                NSApplicationActivationPolicy::Regular
            } else {
                NSApplicationActivationPolicy::Accessory
            };
            app.setActivationPolicy(policy);
        }
    }
}

/// Applies Sona's Taskbar / Alt-Tab `HICON` to the native window on Windows.
pub fn apply_window_icon(window: &Window) {
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            ICON_BIG, ICON_SMALL, SendMessageW, WM_SETICON,
        };

        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return;
        };
        let hwnd = HWND(win32.hwnd.get() as *mut core::ffi::c_void);

        if let Ok(big) = decode_embedded_png_rgba("sona/icons/128x128.png")
            && let Some(hicon_big) = create_win32_hicon(&big)
        {
            unsafe {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(ICON_BIG as usize)),
                    Some(LPARAM(hicon_big.0 as isize)),
                );
            }
        }
        if let Ok(small) = decode_embedded_png_rgba("sona/icons/32x32.png")
            && let Some(hicon_small) = create_win32_hicon(&small)
        {
            unsafe {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(ICON_SMALL as usize)),
                    Some(LPARAM(hicon_small.0 as isize)),
                );
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    let _ = window;
}

/// Hides the main window into the system tray without terminating the process.
pub fn hide_window_to_tray(window: &Window) {
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};

        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(win32) = handle.as_raw()
        {
            let hwnd = HWND(win32.hwnd.get() as *mut core::ffi::c_void);
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        let _ = window;
        set_dock_visible(false);
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        window.minimize_window();
    }
}

/// Restores the main window from tray/minimized state and focuses it.
pub fn restore_window_from_tray(window: &Window) {
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            IsIconic, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
        };

        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(win32) = handle.as_raw()
        {
            let hwnd = HWND(win32.hwnd.get() as *mut core::ffi::c_void);
            unsafe {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                } else {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                }
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        set_dock_visible(true);
    }

    window.activate_window();
}

#[cfg(target_os = "windows")]
fn create_win32_hicon(
    icon: &RgbaIconData,
) -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
        DeleteObject, GetDC, ReleaseDC,
    };
    use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, ICONINFO};

    let w = icon.width as i32;
    let h = icon.height as i32;
    if w <= 0 || h <= 0 {
        return None;
    }

    let mut bgra = vec![0u8; icon.rgba.len()];
    for (dst, src) in bgra
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(icon.rgba.as_chunks::<4>().0.iter())
    {
        dst[0] = src[2]; // B
        dst[1] = src[1]; // G
        dst[2] = src[0]; // R
        dst[3] = src[3]; // A
    }

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    unsafe {
        let hdc = GetDC(None);
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let color_bmp =
            CreateDIBSection(Some(hdc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let _ = ReleaseDC(None, hdc);
        if bits.is_null() {
            let _ = DeleteObject(color_bmp.into());
            return None;
        }
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());

        let mask_bmp = CreateBitmap(w, h, 1, 1, None);
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let hicon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(color_bmp.into());
        let _ = DeleteObject(mask_bmp.into());
        hicon
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_embedded_app_and_tray_icons() {
        let small = decode_embedded_png_rgba("sona/icons/32x32.png").unwrap();
        assert_eq!(small.width, 32);
        assert_eq!(small.height, 32);
        assert_eq!(small.rgba.len(), 32 * 32 * 4);

        let large = decode_embedded_png_rgba("sona/icons/128x128.png").unwrap();
        assert_eq!(large.width, 128);
        assert_eq!(large.height, 128);
        assert_eq!(large.rgba.len(), 128 * 128 * 4);
    }
}
