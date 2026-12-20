import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => {
  let resizeCb: (() => void) | null = null;
  let focusCb: ((event: { payload: boolean }) => void) | null = null;
  let captionCb:
    | ((event: {
        payload: {
          minimizeHovered: boolean;
          minimizePressed: boolean;
          maximizeHovered: boolean;
          maximizePressed: boolean;
          closeHovered: boolean;
          closePressed: boolean;
        };
      }) => void)
    | null = null;
  return {
    isMaximized: vi.fn().mockResolvedValue(false),
    isFullscreen: vi.fn().mockResolvedValue(false),
    isFocused: vi.fn().mockResolvedValue(true),
    onResized: vi.fn().mockImplementation(async (cb: () => void) => {
      resizeCb = cb;
      return () => {
        resizeCb = null;
      };
    }),
    onFocusChanged: vi
      .fn()
      .mockImplementation(async (cb: (event: { payload: boolean }) => void) => {
        focusCb = cb;
        return () => {
          focusCb = null;
        };
      }),
    listen: vi.fn().mockImplementation(
      async (
        _event: string,
        cb: (event: {
          payload: {
            minimizeHovered: boolean;
            minimizePressed: boolean;
            maximizeHovered: boolean;
            maximizePressed: boolean;
            closeHovered: boolean;
            closePressed: boolean;
          };
        }) => void
      ) => {
        captionCb = cb;
        return () => {
          captionCb = null;
        };
      }
    ),
    emitResize: () => resizeCb?.(),
    emitFocus: (focused: boolean) => focusCb?.({ payload: focused }),
    emitCaptionState: (payload: {
      minimizeHovered: boolean;
      minimizePressed: boolean;
      maximizeHovered: boolean;
      maximizePressed: boolean;
      closeHovered: boolean;
      closePressed: boolean;
    }) => captionCb?.({ payload }),
  };
});

vi.mock('../../services/tauri/platform/windows', () => ({
  getCurrentWindow: () => ({
    isMaximized: mocks.isMaximized,
    isFullscreen: mocks.isFullscreen,
    isFocused: mocks.isFocused,
    onResized: mocks.onResized,
    onFocusChanged: mocks.onFocusChanged,
  }),
}));

vi.mock('../../services/tauri/platform/events', () => ({
  listen: mocks.listen,
}));

vi.mock('../../utils/platform', () => ({
  getDesktopPlatform: () => 'windows',
}));

import { useWindowChromeState } from '../useWindowChromeState';

describe('useWindowChromeState', () => {
  const originalTauriInternals = (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;

  beforeEach(() => {
    vi.clearAllMocks();
    mocks.isMaximized.mockResolvedValue(false);
    mocks.isFullscreen.mockResolvedValue(false);
    mocks.isFocused.mockResolvedValue(true);
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  });

  afterEach(() => {
    if (originalTauriInternals === undefined) {
      delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    } else {
      (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = originalTauriInternals;
    }
  });

  it('degrades gracefully outside a Tauri runtime', () => {
    const { result } = renderHook(() => useWindowChromeState());
    expect(result.current).toEqual({
      platform: 'windows',
      isMaximized: false,
      isFullscreen: false,
      isFocused: true,
      minimizeHovered: false,
      minimizePressed: false,
      maximizeHovered: false,
      maximizePressed: false,
      closeHovered: false,
      closePressed: false,
    });
    expect(document.documentElement.getAttribute('data-platform')).toBe('windows');
    expect(mocks.onResized).not.toHaveBeenCalled();
  });

  it('syncs maximized, focus, and all three caption button states inside Tauri', async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const { result } = renderHook(() => useWindowChromeState());

    await waitFor(() => {
      expect(mocks.onResized).toHaveBeenCalledTimes(1);
      expect(mocks.onFocusChanged).toHaveBeenCalledTimes(1);
      expect(mocks.listen).toHaveBeenCalledTimes(1);
    });

    mocks.isMaximized.mockResolvedValue(true);
    act(() => {
      mocks.emitResize();
      mocks.emitCaptionState({
        minimizeHovered: true,
        minimizePressed: false,
        maximizeHovered: false,
        maximizePressed: false,
        closeHovered: false,
        closePressed: true,
      });
    });

    await waitFor(() => {
      expect(result.current.isMaximized).toBe(true);
      expect(result.current.minimizeHovered).toBe(true);
      expect(result.current.closePressed).toBe(true);
    });

    act(() => {
      mocks.emitFocus(false);
    });

    expect(result.current.isFocused).toBe(false);
    expect(result.current.minimizeHovered).toBe(false);
    expect(result.current.closePressed).toBe(false);
    expect(document.documentElement.getAttribute('data-window-focused')).toBe('false');
  });
});
