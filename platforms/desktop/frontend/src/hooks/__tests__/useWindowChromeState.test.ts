import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => {
  let resizeCb: (() => void) | null = null;
  let focusCb: ((event: { payload: boolean }) => void) | null = null;
  const eventListeners = new Map<string, (event: { payload: unknown }) => void>();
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
    listen: vi
      .fn()
      .mockImplementation(async (event: string, cb: (event: { payload: unknown }) => void) => {
        eventListeners.set(event, cb);
        return () => {
          if (eventListeners.get(event) === cb) {
            eventListeners.delete(event);
          }
        };
      }),
    clearEventListeners: () => eventListeners.clear(),
    emitResize: () => resizeCb?.(),
    emitFocus: (focused: boolean) => focusCb?.({ payload: focused }),
    emitCaptionState: (payload: {
      minimizeHovered: boolean;
      minimizePressed: boolean;
      maximizeHovered: boolean;
      maximizePressed: boolean;
      closeHovered: boolean;
      closePressed: boolean;
      windowActive?: boolean;
    }) => eventListeners.get('window-caption-button-state')?.({ payload }),
    emitTitlebarInteraction: (payload: { kind: 'pointer-down' | 'caption-click' }) =>
      eventListeners.get('window-titlebar-interaction')?.({ payload }),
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

import { render } from '@testing-library/react';
import { createElement } from 'react';
import { ModalDragStrip } from '../../components/titlebar/ModalDragStrip';
import { useWindowChromeState } from '../useWindowChromeState';

describe('useWindowChromeState', () => {
  const originalTauriInternals = (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;

  beforeEach(() => {
    vi.clearAllMocks();
    mocks.clearEventListeners();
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
      expect(mocks.listen).toHaveBeenCalledTimes(2);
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

  it('stays focused on launch when outer-window isFocused() is false but document has focus', async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    mocks.isFocused.mockResolvedValue(false);
    const hasFocusSpy = vi.spyOn(document, 'hasFocus').mockReturnValue(true);

    try {
      const { result } = renderHook(() => useWindowChromeState());
      await waitFor(() => {
        expect(mocks.isFocused).toHaveBeenCalledTimes(1);
      });
      expect(result.current.isFocused).toBe(true);
      expect(document.documentElement.getAttribute('data-window-focused')).toBe('true');
    } finally {
      hasFocusSpy.mockRestore();
    }
  });

  it('syncs native Windows windowActive updates from captionButtonState without stale overwrite', async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    let resolveInitialFocus: ((value: boolean) => void) | null = null;
    mocks.isFocused.mockImplementation(
      () =>
        new Promise<boolean>((resolve) => {
          resolveInitialFocus = resolve;
        })
    );
    const hasFocusSpy = vi.spyOn(document, 'hasFocus').mockReturnValue(false);

    try {
      const { result } = renderHook(() => useWindowChromeState());
      await waitFor(() => {
        expect(mocks.listen).toHaveBeenCalledTimes(2);
      });

      act(() => {
        mocks.emitCaptionState({
          minimizeHovered: false,
          minimizePressed: false,
          maximizeHovered: false,
          maximizePressed: false,
          closeHovered: false,
          closePressed: false,
          windowActive: true,
        });
      });

      // Late stale `isFocused() => false` must not clobber live WM_ACTIVATE state.
      await act(async () => {
        resolveInitialFocus?.(false);
        await Promise.resolve();
      });

      expect(result.current.isFocused).toBe(true);
      expect(document.documentElement.getAttribute('data-window-focused')).toBe('true');

      act(() => {
        mocks.emitCaptionState({
          minimizeHovered: false,
          minimizePressed: false,
          maximizeHovered: false,
          maximizePressed: false,
          closeHovered: false,
          closePressed: false,
          windowActive: false,
        });
      });

      expect(result.current.isFocused).toBe(false);
      expect(document.documentElement.getAttribute('data-window-focused')).toBe('false');
    } finally {
      hasFocusSpy.mockRestore();
    }
  });

  it('dispatches outside pointer/mouse-down events on native titlebar pointer-down', async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const onPointerDown = vi.fn();
    const onMouseDown = vi.fn();
    window.addEventListener('pointerdown', onPointerDown, true);
    document.addEventListener('mousedown', onMouseDown);

    try {
      renderHook(() => useWindowChromeState());
      await waitFor(() => {
        expect(mocks.listen).toHaveBeenCalledTimes(2);
      });

      act(() => {
        mocks.emitTitlebarInteraction({ kind: 'pointer-down' });
      });

      expect(onPointerDown).toHaveBeenCalledTimes(1);
      expect(onMouseDown).toHaveBeenCalledTimes(1);
      expect(onMouseDown.mock.calls[0][0].target).toBe(document.documentElement);
    } finally {
      window.removeEventListener('pointerdown', onPointerDown, true);
      document.removeEventListener('mousedown', onMouseDown);
    }
  });

  it('closes only the topmost dismissible modal on native caption-click', async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const lowerClose = vi.fn();
    const upperClose = vi.fn();

    renderHook(() => useWindowChromeState());
    await waitFor(() => {
      expect(mocks.listen).toHaveBeenCalledTimes(2);
    });

    const lower = render(
      createElement(ModalDragStrip, { onBackdropClick: lowerClose, stopClickPropagation: true })
    );
    const upper = render(
      createElement(ModalDragStrip, { onBackdropClick: upperClose, stopClickPropagation: true })
    );

    try {
      act(() => {
        mocks.emitTitlebarInteraction({ kind: 'caption-click' });
      });

      expect(upperClose).toHaveBeenCalledTimes(1);
      expect(lowerClose).not.toHaveBeenCalled();

      upper.unmount();

      // A non-dismissible top modal must swallow the caption-click without closing the lower modal.
      const blocking = render(createElement(ModalDragStrip, { stopClickPropagation: true }));
      try {
        act(() => {
          mocks.emitTitlebarInteraction({ kind: 'caption-click' });
        });
        expect(lowerClose).not.toHaveBeenCalled();
      } finally {
        blocking.unmount();
      }

      act(() => {
        mocks.emitTitlebarInteraction({ kind: 'caption-click' });
      });
      expect(lowerClose).toHaveBeenCalledTimes(1);
    } finally {
      lower.unmount();
    }
  });
});
