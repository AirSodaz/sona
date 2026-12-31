pub mod caption_window;
pub mod voice_typing_overlay;

use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Global, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, point, px, size,
};

pub use caption_window::{CaptionState, CaptionWindowView};
pub use voice_typing_overlay::{
    VoiceTypingHistoryEntry, VoiceTypingOverlayView, VoiceTypingPhase, VoiceTypingState,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKind {
    Caption,
    VoiceTyping,
}

/// Global coordinator managing Sona's independent floating overlay windows
/// (`CaptionWindow` and non-activating `VoiceTypingOverlay`).
pub struct OverlayManagerGlobal {
    pub caption_state: Entity<CaptionState>,
    pub voice_typing_state: Entity<VoiceTypingState>,
    pub caption_window: Option<WindowHandle<CaptionWindowView>>,
    pub voice_typing_window: Option<WindowHandle<VoiceTypingOverlayView>>,
}

impl Global for OverlayManagerGlobal {}

pub fn ensure_overlay_globals(cx: &mut App) {
    if cx.try_global::<OverlayManagerGlobal>().is_some() {
        return;
    }
    let caption_state = cx.new(|_| CaptionState::default());
    let voice_typing_state = cx.new(|_| VoiceTypingState::default());
    cx.set_global(OverlayManagerGlobal {
        caption_state,
        voice_typing_state,
        caption_window: None,
        voice_typing_window: None,
    });
}

/// Opens the transparent, borderless, always-on-top `CaptionWindow` (or brings
/// the existing window up to date).
pub fn open_caption_window(cx: &mut App) {
    ensure_overlay_globals(cx);
    let caption_state = cx.global::<OverlayManagerGlobal>().caption_state.clone();
    caption_state.update(cx, |s, cx| {
        s.is_open = true;
        cx.notify();
    });

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(240.0), px(640.0)),
            size(px(760.0), px(132.0)),
        ))),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };

    let task = cx.open_window(options, move |_window, cx| {
        cx.new(|cx| CaptionWindowView::new(caption_state, cx))
    });
    cx.spawn(async move |cx| {
        if let Ok(handle) = task.await {
            cx.update(|cx| {
                cx.global_mut::<OverlayManagerGlobal>().caption_window = Some(handle);
            });
        }
    })
    .detach();
}

pub fn close_caption_window(cx: &mut App) {
    ensure_overlay_globals(cx);
    let handle = cx
        .global_mut::<OverlayManagerGlobal>()
        .caption_window
        .take();
    if let Some(handle) = handle {
        let _ = handle.update(cx, |_, window, _| {
            window.remove_window();
        });
    }
    let state = cx.global::<OverlayManagerGlobal>().caption_state.clone();
    state.update(cx, |s, cx| {
        s.is_open = false;
        cx.notify();
    });
}

/// Opens the transparent, borderless, **non-activating** always-on-top
/// `VoiceTypingOverlay` pill window.
pub fn open_voice_typing_overlay(cx: &mut App) {
    ensure_overlay_globals(cx);
    let vt_state = cx
        .global::<OverlayManagerGlobal>()
        .voice_typing_state
        .clone();
    vt_state.update(cx, |s, cx| {
        s.is_open = true;
        s.phase = VoiceTypingPhase::Listening;
        cx.notify();
    });

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(460.0), px(700.0)),
            size(px(420.0), px(68.0)),
        ))),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };

    let task = cx.open_window(options, move |_window, cx| {
        cx.new(|cx| VoiceTypingOverlayView::new(vt_state, cx))
    });
    cx.spawn(async move |cx| {
        if let Ok(handle) = task.await {
            cx.update(|cx| {
                cx.global_mut::<OverlayManagerGlobal>().voice_typing_window = Some(handle);
            });
        }
    })
    .detach();
}

pub fn close_voice_typing_overlay(cx: &mut App) {
    ensure_overlay_globals(cx);
    let handle = cx
        .global_mut::<OverlayManagerGlobal>()
        .voice_typing_window
        .take();
    if let Some(handle) = handle {
        let _ = handle.update(cx, |_, window, _| {
            window.remove_window();
        });
    }
    let state = cx
        .global::<OverlayManagerGlobal>()
        .voice_typing_state
        .clone();
    state.update(cx, |s, cx| {
        s.is_open = false;
        cx.notify();
    });
}
