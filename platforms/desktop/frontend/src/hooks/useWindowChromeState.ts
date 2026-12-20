import { useEffect, useState } from 'react';
import { TauriEvent } from '../services/tauri/events';
import { listen } from '../services/tauri/platform/events';
import { getCurrentWindow } from '../services/tauri/platform/windows';
import { type DesktopPlatform, getDesktopPlatform } from '../utils/platform';

export interface CaptionButtonState {
  maximizeHovered: boolean;
  maximizePressed: boolean;
}

export interface WindowChromeState {
  platform: DesktopPlatform;
  isMaximized: boolean;
  isFullscreen: boolean;
  isFocused: boolean;
  maximizeHovered: boolean;
  maximizePressed: boolean;
}

/**
 * Tracks native window chrome state (maximized, fullscreen, focused, and
 * Windows native `HTMAXBUTTON` hover/press feedback) and mirrors key flags to
 * `document.documentElement` data attributes for CSS styling.
 *
 * Gracefully degrades to static defaults when running outside a Tauri host
 * (for example, Vite/Playwright browser tests).
 */
export function useWindowChromeState(): WindowChromeState {
  const platform = getDesktopPlatform();
  const [isMaximized, setIsMaximized] = useState(false);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [isFocused, setIsFocused] = useState(true);
  const [captionButtonState, setCaptionButtonState] = useState<CaptionButtonState>({
    maximizeHovered: false,
    maximizePressed: false,
  });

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

    const syncFocusState = async () => {
      if (!appWindow) return;
      try {
        const focused = await appWindow.isFocused();
        if (!disposed) {
          setIsFocused(focused);
        }
      } catch {
        // Ignore transient errors during window teardown or browser mocks.
      }
    };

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
          setIsFocused(focused);
          if (!focused) {
            setCaptionButtonState({ maximizeHovered: false, maximizePressed: false });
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
      void listen<CaptionButtonState>(TauriEvent.window.captionButtonState, (event) => {
        if (!disposed && event.payload) {
          setCaptionButtonState({
            maximizeHovered: Boolean(event.payload.maximizeHovered),
            maximizePressed: Boolean(event.payload.maximizePressed),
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

  useEffect(() => {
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
    maximizeHovered: captionButtonState.maximizeHovered,
    maximizePressed: captionButtonState.maximizePressed,
  };
}
