import { useEffect, useLayoutEffect, useState } from 'react';
import { handleTopmostModalCaptionClick } from '../components/titlebar/ModalDragStrip';
import { TauriEvent, type TitlebarInteractionPayload } from '../services/tauri/events';
import { listen } from '../services/tauri/platform/events';
import { getCurrentWindow } from '../services/tauri/platform/windows';
import { type DesktopPlatform, getDesktopPlatform } from '../utils/platform';

/**
 * Dispatches synthetic outside pointer/mouse-down events on the document root
 * when the Windows native title-bar overlay handles a non-client click. This
 * allows all popovers, dropdowns, and context menus that listen for outside
 * `mousedown`/`pointerdown` to dismiss immediately without interfering with
 * native window dragging.
 */
export function dispatchTitlebarOutsidePointerDown(): void {
  const target = document.documentElement;
  if (!target) {
    return;
  }
  const pointerDownEvent =
    typeof PointerEvent !== 'undefined'
      ? new PointerEvent('pointerdown', {
          bubbles: true,
          cancelable: true,
          button: 0,
          buttons: 0,
        })
      : new MouseEvent('pointerdown', {
          bubbles: true,
          cancelable: true,
          button: 0,
          buttons: 0,
        });
  target.dispatchEvent(pointerDownEvent);
  target.dispatchEvent(
    new MouseEvent('mousedown', {
      bubbles: true,
      cancelable: true,
      button: 0,
      buttons: 0,
    })
  );
}

export interface CaptionButtonState {
  minimizeHovered: boolean;
  minimizePressed: boolean;
  maximizeHovered: boolean;
  maximizePressed: boolean;
  closeHovered: boolean;
  closePressed: boolean;
}

interface CaptionButtonStateEventPayload extends CaptionButtonState {
  windowActive?: boolean;
}

export interface WindowChromeState extends CaptionButtonState {
  platform: DesktopPlatform;
  isMaximized: boolean;
  isFullscreen: boolean;
  isFocused: boolean;
}

const EMPTY_CAPTION_BUTTON_STATE: CaptionButtonState = {
  minimizeHovered: false,
  minimizePressed: false,
  maximizeHovered: false,
  maximizePressed: false,
  closeHovered: false,
  closePressed: false,
};

/**
 * Tracks native window chrome state (maximized, fullscreen, focused, and
 * Windows native `HTMINBUTTON`/`HTMAXBUTTON`/`HTCLOSE` hover/press feedback)
 * and mirrors key flags to `document.documentElement` data attributes for CSS
 * styling.
 *
 * Gracefully degrades to static defaults when running outside a Tauri host
 * (for example, Vite/Playwright browser tests).
 */
export function useWindowChromeState(): WindowChromeState {
  const platform = getDesktopPlatform();
  const [isMaximized, setIsMaximized] = useState(false);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [isFocused, setIsFocused] = useState(true);
  const [captionButtonState, setCaptionButtonState] = useState<CaptionButtonState>(
    EMPTY_CAPTION_BUTTON_STATE
  );

  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];

    const hasTauriWindow =
      typeof window !== 'undefined' && ('__TAURI_INTERNALS__' in window || '__TAURI__' in window);

    if (!hasTauriWindow) {
      return;
    }

    let appWindow: ReturnType<typeof getCurrentWindow> | null = null;
    try {
      appWindow = getCurrentWindow();
    } catch {
      return;
    }

    const syncGeometryState = async () => {
      if (!appWindow) return;
      try {
        const [maximized, fullscreen] = await Promise.all([
          appWindow.isMaximized(),
          appWindow.isFullscreen(),
        ]);
        if (!disposed) {
          setIsMaximized(maximized);
          setIsFullscreen(fullscreen);
        }
      } catch {
        // Ignore transient errors during window teardown or browser mocks.
      }
    };

    let hasAuthoritativeFocusUpdate = false;

    const syncFocusState = async () => {
      if (!appWindow) return;
      try {
        // On Windows, WebView2's child HWND claims keyboard focus immediately on
        // launch, which makes tao's outer-HWND `isFocused()` return `false` even
        // when the window is visibly foreground. Treat an already-focused DOM
        // document as focused until a live OS focus/activation event arrives.
        const focused = (await appWindow.isFocused()) || document.hasFocus();
        if (!disposed && !hasAuthoritativeFocusUpdate) {
          setIsFocused(focused);
        }
      } catch {
        // Ignore transient errors during window teardown or browser mocks.
      }
    };

    const handleDomFocus = () => {
      if (!disposed) {
        hasAuthoritativeFocusUpdate = true;
        setIsFocused(true);
      }
    };
    window.addEventListener('focus', handleDomFocus);
    unlisteners.push(() => {
      window.removeEventListener('focus', handleDomFocus);
    });

    void syncGeometryState();
    void syncFocusState();

    void appWindow
      .onResized(() => {
        void syncGeometryState();
      })
      .then((unlisten) => {
        if (disposed) {
          unlisten();
        } else {
          unlisteners.push(unlisten);
        }
      })
      .catch(() => {});

    void appWindow
      .onFocusChanged(({ payload: focused }) => {
        if (!disposed) {
          hasAuthoritativeFocusUpdate = true;
          setIsFocused(focused);
          if (!focused) {
            setCaptionButtonState(EMPTY_CAPTION_BUTTON_STATE);
          }
        }
      })
      .then((unlisten) => {
        if (disposed) {
          unlisten();
        } else {
          unlisteners.push(unlisten);
        }
      })
      .catch(() => {});

    if (platform === 'windows') {
      void listen<CaptionButtonStateEventPayload>(TauriEvent.window.captionButtonState, (event) => {
        if (!disposed && event.payload) {
          if (typeof event.payload.windowActive === 'boolean') {
            hasAuthoritativeFocusUpdate = true;
            setIsFocused(event.payload.windowActive);
          }
          setCaptionButtonState({
            minimizeHovered: Boolean(event.payload.minimizeHovered),
            minimizePressed: Boolean(event.payload.minimizePressed),
            maximizeHovered: Boolean(event.payload.maximizeHovered),
            maximizePressed: Boolean(event.payload.maximizePressed),
            closeHovered: Boolean(event.payload.closeHovered),
            closePressed: Boolean(event.payload.closePressed),
          });
        }
      })
        .then((unlisten) => {
          if (disposed) {
            unlisten();
          } else {
            unlisteners.push(unlisten);
          }
        })
        .catch(() => {});

      void listen<TitlebarInteractionPayload>(TauriEvent.window.titlebarInteraction, (event) => {
        if (disposed || !event.payload) {
          return;
        }
        if (event.payload.kind === 'pointer-down') {
          dispatchTitlebarOutsidePointerDown();
        } else if (event.payload.kind === 'caption-click') {
          handleTopmostModalCaptionClick();
        }
      })
        .then((unlisten) => {
          if (disposed) {
            unlisten();
          } else {
            unlisteners.push(unlisten);
          }
        })
        .catch(() => {});
    }

    return () => {
      disposed = true;
      for (const unlisten of unlisteners) {
        try {
          unlisten();
        } catch {
          // Ignore teardown errors.
        }
      }
    };
  }, [platform]);

  useLayoutEffect(() => {
    const root = document.documentElement;
    root.setAttribute('data-platform', platform);
    root.setAttribute('data-window-maximized', String(isMaximized));
    root.setAttribute('data-window-fullscreen', String(isFullscreen));
    root.setAttribute('data-window-focused', String(isFocused));
  }, [platform, isMaximized, isFullscreen, isFocused]);

  return {
    platform,
    isMaximized,
    isFullscreen,
    isFocused,
    ...captionButtonState,
  };
}
