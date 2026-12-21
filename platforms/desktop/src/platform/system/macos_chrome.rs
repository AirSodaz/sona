//! Native macOS title-bar traffic-light positioning for the integrated header.
//!
//! Sona's main window uses `TitleBarStyle::Overlay` with `hidden_title(true)`
//! and renders a 48px integrated `.app-header` (`--titlebar-height: 48px`).
//! Without custom positioning, AppKit leaves the standard 28pt titlebar
//! container at the top edge, placing the three traffic-light controls well
//! above the vertical center of the 48px header.
//!
//! This module resizes `NSTitlebarContainerView` (and its child
//! `NSTitlebarView`) to match the 48px header height and explicitly centers
//! the close, miniaturize, and zoom buttons vertically inside it while keeping
//! them in their native superview so hover glyphs, window tiling menus,
//! focus dimming, and accessibility keep working natively.

#[cfg(any(target_os = "macos", test))]
/// Logical height (in pt / CSS px) of the main window's integrated `.app-header`.
/// Keep in sync with `--titlebar-height` in `frontend/src/styles/titlebar.css`.
pub const MACOS_TITLEBAR_HEIGHT: f64 = 48.0;

#[cfg(any(target_os = "macos", test))]
/// Horizontal inset (in pt) from the left window edge to the close button frame.
/// With standard 14pt button frames and 20pt pitch, the three controls span
/// `[16, 70]`, matching the 16px right header padding and 18px vertical circle
/// margin while staying clear of `.app-header`'s left padding (`84px`).
pub const MACOS_TRAFFIC_LIGHT_X: f64 = 16.0;

#[cfg(any(target_os = "macos", test))]
/// Fallback center-to-center pitch between adjacent macOS traffic-light buttons
/// when the native spacing cannot be measured.
pub const MACOS_TRAFFIC_LIGHT_DEFAULT_SPACING: f64 = 20.0;

#[cfg(any(target_os = "macos", test))]
/// Frame comparison tolerance (in pt) used to avoid redundant AppKit mutations.
pub const MACOS_LAYOUT_EPSILON: f64 = 0.25;

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MacosTrafficLightLayout {
    pub titlebar_frame_height: f64,
    pub titlebar_origin_y: f64,
    pub button_spacing: f64,
    pub close_origin_x: f64,
    pub button_origin_y: f64,
}

#[cfg(any(target_os = "macos", test))]
pub fn compute_traffic_light_layout(
    window_height: f64,
    titlebar_height: f64,
    button_height: f64,
    observed_spacing: f64,
    inset_x: f64,
) -> MacosTrafficLightLayout {
    let safe_button_height = if button_height.is_finite() && button_height > 0.0 {
        button_height
    } else {
        0.0
    };
    let clamped_titlebar_height = if titlebar_height.is_finite() && titlebar_height > 0.0 {
        titlebar_height.max(safe_button_height)
    } else {
        safe_button_height
    };
    let titlebar_origin_y = if window_height.is_finite() {
        (window_height - clamped_titlebar_height).max(0.0)
    } else {
        0.0
    };
    let button_spacing = if observed_spacing.is_finite() && observed_spacing > 0.0 {
        observed_spacing
    } else {
        MACOS_TRAFFIC_LIGHT_DEFAULT_SPACING
    };
    let button_origin_y = compute_button_origin_y(clamped_titlebar_height, safe_button_height);

    MacosTrafficLightLayout {
        titlebar_frame_height: clamped_titlebar_height,
        titlebar_origin_y,
        button_spacing,
        close_origin_x: if inset_x.is_finite() && inset_x >= 0.0 {
            inset_x
        } else {
            MACOS_TRAFFIC_LIGHT_X
        },
        button_origin_y,
    }
}

#[cfg(any(target_os = "macos", test))]
pub fn compute_button_origin_y(titlebar_height: f64, button_height: f64) -> f64 {
    if !titlebar_height.is_finite() || !button_height.is_finite() {
        return 0.0;
    }
    ((titlebar_height - button_height) / 2.0).max(0.0)
}

#[cfg(any(target_os = "macos", test))]
pub fn compute_button_origin_x(close_origin_x: f64, button_spacing: f64, index: usize) -> f64 {
    close_origin_x + (index as f64 * button_spacing)
}

#[cfg(target_os = "macos")]
mod imp {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    use objc2::rc::{Retained, Weak};
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{ClassType, DefinedClass, MainThreadOnly, define_class, msg_send, sel};
    use objc2_app_kit::{
        NSButton, NSView, NSViewFrameDidChangeNotification, NSWindow, NSWindowButton,
        NSWindowDidBecomeKeyNotification, NSWindowDidChangeBackingPropertiesNotification,
        NSWindowDidChangeScreenNotification, NSWindowDidDeminiaturizeNotification,
        NSWindowDidEndLiveResizeNotification, NSWindowDidExitFullScreenNotification,
        NSWindowDidResignKeyNotification, NSWindowDidResizeNotification, NSWindowStyleMask,
        NSWindowWillCloseNotification,
    };
    use objc2_foundation::{
        MainThreadMarker, NSNotification, NSNotificationCenter, NSNotificationName,
        NSObjectProtocol,
    };

    use super::{
        MACOS_LAYOUT_EPSILON, MACOS_TITLEBAR_HEIGHT, MACOS_TRAFFIC_LIGHT_X,
        compute_button_origin_x, compute_button_origin_y, compute_traffic_light_layout,
    };

    thread_local! {
        static TRAFFIC_LIGHT_OBSERVERS: RefCell<HashMap<usize, Retained<MacosTrafficLightObserver>>> =
            RefCell::new(HashMap::new());
    }

    struct ApplyingGuard<'a>(&'a Cell<bool>);

    impl Drop for ApplyingGuard<'_> {
        fn drop(&mut self) {
            self.0.set(false);
        }
    }

    fn as_any_object<T: AsRef<NSObject>>(obj: &T) -> &AnyObject {
        obj.as_ref().as_super()
    }

    struct MacosTrafficLightObserverIvars {
        window: Weak<NSWindow>,
        observed_container: RefCell<Option<(usize, Weak<NSView>)>>,
        is_applying: Cell<bool>,
        is_detached: Cell<bool>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = MacosTrafficLightObserverIvars]
        struct MacosTrafficLightObserver;

        unsafe impl NSObjectProtocol for MacosTrafficLightObserver {}

        impl MacosTrafficLightObserver {
            #[unsafe(method(handleLayoutEvent:))]
            fn handle_layout_event(&self, _notification: Option<&NSNotification>) {
                self.reapply();
            }

            #[unsafe(method(handleWindowWillClose:))]
            fn handle_window_will_close(&self, _notification: Option<&NSNotification>) {
                self.detach();
            }
        }
    );

    impl Drop for MacosTrafficLightObserver {
        fn drop(&mut self) {
            self.detach();
        }
    }

    impl MacosTrafficLightObserver {
        fn new(mtm: MainThreadMarker, ns_window: &NSWindow) -> Retained<Self> {
            let observer = Self::alloc(mtm).set_ivars(MacosTrafficLightObserverIvars {
                window: Weak::new(ns_window),
                observed_container: RefCell::new(None),
                is_applying: Cell::new(false),
                is_detached: Cell::new(false),
            });
            let observer: Retained<Self> = unsafe { msg_send![super(observer), init] };
            observer.register_window_notifications(ns_window);
            observer
        }

        fn observer_object(&self) -> &AnyObject {
            self.as_super().as_super()
        }

        fn register_window_notifications(&self, ns_window: &NSWindow) {
            let center = NSNotificationCenter::defaultCenter();
            let observer_obj = self.observer_object();
            let window_obj = as_any_object(ns_window);

            let layout_notifications: [&NSNotificationName; 8] = unsafe {
                [
                    NSWindowDidResizeNotification,
                    NSWindowDidEndLiveResizeNotification,
                    NSWindowDidExitFullScreenNotification,
                    NSWindowDidDeminiaturizeNotification,
                    NSWindowDidBecomeKeyNotification,
                    NSWindowDidResignKeyNotification,
                    NSWindowDidChangeScreenNotification,
                    NSWindowDidChangeBackingPropertiesNotification,
                ]
            };

            for name in layout_notifications {
                unsafe {
                    center.addObserver_selector_name_object(
                        observer_obj,
                        sel!(handleLayoutEvent:),
                        Some(name),
                        Some(window_obj),
                    );
                }
            }

            unsafe {
                center.addObserver_selector_name_object(
                    observer_obj,
                    sel!(handleWindowWillClose:),
                    Some(NSWindowWillCloseNotification),
                    Some(window_obj),
                );
            }
        }

        fn ensure_container_observed(&self, container_view: &NSView) {
            let container_ptr = container_view as *const NSView as usize;
            let already_observed = self
                .ivars()
                .observed_container
                .borrow()
                .as_ref()
                .is_some_and(|(ptr, weak)| *ptr == container_ptr && weak.load().is_some());
            if already_observed {
                return;
            }

            let center = NSNotificationCenter::defaultCenter();
            let observer_obj = self.observer_object();

            if let Some((_, old_weak)) = self.ivars().observed_container.borrow_mut().take()
                && let Some(old_view) = old_weak.load()
            {
                let old_view_ref: &NSView = &old_view;
                let old_view_obj = as_any_object(old_view_ref);
                unsafe {
                    center.removeObserver_name_object(
                        observer_obj,
                        Some(NSViewFrameDidChangeNotification),
                        Some(old_view_obj),
                    );
                }
            }

            container_view.setPostsFrameChangedNotifications(true);
            let container_obj = as_any_object(container_view);
            unsafe {
                center.addObserver_selector_name_object(
                    observer_obj,
                    sel!(handleLayoutEvent:),
                    Some(NSViewFrameDidChangeNotification),
                    Some(container_obj),
                );
            }

            *self.ivars().observed_container.borrow_mut() =
                Some((container_ptr, Weak::new(container_view)));
        }

        fn reapply(&self) {
            if self.ivars().is_applying.get() || self.ivars().is_detached.get() {
                return;
            }
            self.ivars().is_applying.set(true);
            let _guard = ApplyingGuard(&self.ivars().is_applying);

            let Some(window) = self.ivars().window.load() else {
                return;
            };

            if let Some(container_view) = apply_traffic_light_layout_to_ns_window(&window) {
                self.ensure_container_observed(&container_view);
            }
        }

        fn detach(&self) {
            if self.ivars().is_detached.replace(true) {
                return;
            }
            let center = NSNotificationCenter::defaultCenter();
            unsafe {
                center.removeObserver(self.observer_object());
            }
            self.ivars().observed_container.borrow_mut().take();
        }
    }

    fn apply_traffic_light_layout_to_ns_window(window: &NSWindow) -> Option<Retained<NSView>> {
        if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
            return None;
        }

        let close = window.standardWindowButton(NSWindowButton::CloseButton)?;
        let miniaturize = window.standardWindowButton(NSWindowButton::MiniaturizeButton)?;
        let zoom = window.standardWindowButton(NSWindowButton::ZoomButton);

        let titlebar_view = unsafe { close.superview() }?;
        let titlebar_container_view = unsafe { titlebar_view.superview() }?;

        let close_rect = close.frame();
        let miniaturize_rect = miniaturize.frame();
        let window_frame = window.frame();

        let layout = compute_traffic_light_layout(
            window_frame.size.height,
            MACOS_TITLEBAR_HEIGHT,
            close_rect.size.height,
            miniaturize_rect.origin.x - close_rect.origin.x,
            MACOS_TRAFFIC_LIGHT_X,
        );

        let mut container_rect = titlebar_container_view.frame();
        if (container_rect.size.height - layout.titlebar_frame_height).abs() > MACOS_LAYOUT_EPSILON
            || (container_rect.origin.y - layout.titlebar_origin_y).abs() > MACOS_LAYOUT_EPSILON
        {
            container_rect.size.height = layout.titlebar_frame_height;
            container_rect.origin.y = layout.titlebar_origin_y;
            titlebar_container_view.setFrame(container_rect);
        }

        titlebar_container_view.layoutSubtreeIfNeeded();

        let mut titlebar_view_rect = titlebar_view.frame();
        if (titlebar_view_rect.size.height - layout.titlebar_frame_height).abs()
            > MACOS_LAYOUT_EPSILON
            || titlebar_view_rect.origin.y.abs() > MACOS_LAYOUT_EPSILON
        {
            titlebar_view_rect.size.height = layout.titlebar_frame_height;
            titlebar_view_rect.origin.y = 0.0;
            titlebar_view.setFrame(titlebar_view_rect);
            titlebar_view.layoutSubtreeIfNeeded();
        }

        let actual_titlebar_height = titlebar_view.bounds().size.height;
        let buttons: [Option<Retained<NSButton>>; 3] = [Some(close), Some(miniaturize), zoom];
        for (index, button) in buttons.into_iter().flatten().enumerate() {
            let mut rect = button.frame();
            let target_x =
                compute_button_origin_x(layout.close_origin_x, layout.button_spacing, index);
            let target_y = compute_button_origin_y(actual_titlebar_height, rect.size.height);
            if (rect.origin.x - target_x).abs() > MACOS_LAYOUT_EPSILON
                || (rect.origin.y - target_y).abs() > MACOS_LAYOUT_EPSILON
            {
                rect.origin.x = target_x;
                rect.origin.y = target_y;
                button.setFrameOrigin(rect.origin);
            }
        }

        Some(titlebar_container_view)
    }

    fn prune_detached_observers() {
        TRAFFIC_LIGHT_OBSERVERS.with(|observers| {
            observers.borrow_mut().retain(|_, observer| {
                !observer.ivars().is_detached.get() && observer.ivars().window.load().is_some()
            });
        });
    }

    pub fn install_macos_traffic_lights<R: tauri::Runtime>(
        window: &tauri::WebviewWindow<R>,
    ) -> Result<(), String> {
        let window_for_main = window.clone();
        window
            .run_on_main_thread(move || {
                let Some(mtm) = MainThreadMarker::new() else {
                    log::warn!("[MacosChrome] Skipping traffic light setup off main thread");
                    return;
                };
                let Ok(ns_window_ptr) = window_for_main.ns_window() else {
                    log::warn!("[MacosChrome] Failed to resolve NSWindow handle");
                    return;
                };
                if ns_window_ptr.is_null() {
                    log::warn!("[MacosChrome] NSWindow handle is null");
                    return;
                }

                let window_key = ns_window_ptr as usize;
                let ns_window: &NSWindow = unsafe { &*ns_window_ptr.cast() };

                prune_detached_observers();
                let observer = MacosTrafficLightObserver::new(mtm, ns_window);
                observer.reapply();

                TRAFFIC_LIGHT_OBSERVERS.with(|observers| {
                    observers.borrow_mut().insert(window_key, observer);
                });
            })
            .map_err(|e| e.to_string())
    }

    pub fn reapply_macos_traffic_lights<R: tauri::Runtime>(
        window: &tauri::WebviewWindow<R>,
    ) -> Result<(), String> {
        let window_for_main = window.clone();
        window
            .run_on_main_thread(move || {
                let Ok(ns_window_ptr) = window_for_main.ns_window() else {
                    return;
                };
                if ns_window_ptr.is_null() {
                    return;
                }
                let window_key = ns_window_ptr as usize;
                let observer = TRAFFIC_LIGHT_OBSERVERS
                    .with(|observers| observers.borrow().get(&window_key).cloned());
                if let Some(observer) = observer {
                    observer.reapply();
                } else {
                    let ns_window: &NSWindow = unsafe { &*ns_window_ptr.cast() };
                    let _ = apply_traffic_light_layout_to_ns_window(ns_window);
                }
            })
            .map_err(|e| e.to_string())
    }

    pub fn cleanup_macos_traffic_lights<R: tauri::Runtime>(window: &tauri::Window<R>) {
        let _ = window.run_on_main_thread(prune_detached_observers);
    }
}

#[cfg(target_os = "macos")]
pub use imp::{
    cleanup_macos_traffic_lights, install_macos_traffic_lights, reapply_macos_traffic_lights,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centers_standard_16pt_traffic_lights_in_48pt_header() {
        let layout = compute_traffic_light_layout(
            800.0,
            MACOS_TITLEBAR_HEIGHT,
            16.0,
            20.0,
            MACOS_TRAFFIC_LIGHT_X,
        );

        assert_eq!(layout.titlebar_frame_height, 48.0);
        assert_eq!(layout.titlebar_origin_y, 752.0);
        assert_eq!(layout.button_spacing, 20.0);
        assert_eq!(layout.close_origin_x, 16.0);
        assert_eq!(layout.button_origin_y, 16.0);

        // Button vertical center = origin_y + button_height / 2 = 24.0 (exact center of 48pt).
        assert_eq!(layout.button_origin_y + 16.0 / 2.0, 24.0);
        assert_eq!(
            compute_button_origin_x(layout.close_origin_x, layout.button_spacing, 0),
            16.0
        );
        assert_eq!(
            compute_button_origin_x(layout.close_origin_x, layout.button_spacing, 1),
            36.0
        );
        assert_eq!(
            compute_button_origin_x(layout.close_origin_x, layout.button_spacing, 2),
            56.0
        );
    }

    #[test]
    fn centers_other_macos_button_heights_around_24pt_midline() {
        for button_height in [12.0_f64, 14.0, 16.0, 18.0] {
            let layout = compute_traffic_light_layout(
                900.0,
                MACOS_TITLEBAR_HEIGHT,
                button_height,
                20.0,
                MACOS_TRAFFIC_LIGHT_X,
            );
            let center = layout.button_origin_y + button_height / 2.0;
            assert!((center - 24.0).abs() < 1e-9);
        }
    }

    #[test]
    fn falls_back_to_default_spacing_when_observed_spacing_is_invalid() {
        for invalid in [0.0, -5.0, f64::NAN, f64::INFINITY] {
            let layout = compute_traffic_light_layout(800.0, 48.0, 16.0, invalid, 16.0);
            assert_eq!(layout.button_spacing, MACOS_TRAFFIC_LIGHT_DEFAULT_SPACING);
        }
    }

    #[test]
    fn clamps_titlebar_height_and_origin_for_degenerate_dimensions() {
        let short_bar = compute_traffic_light_layout(800.0, 10.0, 16.0, 20.0, 16.0);
        assert_eq!(short_bar.titlebar_frame_height, 16.0);
        assert_eq!(short_bar.button_origin_y, 0.0);
        assert_eq!(short_bar.titlebar_origin_y, 784.0);

        let tiny_window = compute_traffic_light_layout(20.0, 48.0, 16.0, 20.0, 16.0);
        assert_eq!(tiny_window.titlebar_origin_y, 0.0);
    }

    #[test]
    fn layout_reapplication_preserves_button_spacing_idempotently() {
        let first = compute_traffic_light_layout(800.0, 48.0, 16.0, 20.0, 16.0);
        let close_x = compute_button_origin_x(first.close_origin_x, first.button_spacing, 0);
        let min_x = compute_button_origin_x(first.close_origin_x, first.button_spacing, 1);

        let second = compute_traffic_light_layout(800.0, 48.0, 16.0, min_x - close_x, 16.0);
        assert_eq!(first, second);
    }
}
