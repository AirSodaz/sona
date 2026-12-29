import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => {
  let resizeCb: (() => void) | null = null;
  let focusCb: ((event: { payload: boolean }) => void) | null = null;
  const eventListeners = new Map<string, (event: { payload: unknown }) => void>();
  return {
    platform: 'windows' as 'windows' | 'macos' | 'linux',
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
  getDesktopPlatform: () => mocks.platform,
}));

import { render } from '@testing-library/react';
import { createElement } from 'react';
import { ModalDragStrip } from '../../components/titlebar/ModalDragStrip';
import { isTauriDragRegionEventTarget, useWindowChromeState } from '../useWindowChromeState';

describe('useWindowChromeState', () => {
  const originalTauriInternals = (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;

  beforeEach(() => {
    vi.clearAllMocks();
    mocks.clearEventListeners();
    mocks.platform = 'windows';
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

  it('bridges outside mousedown on macOS drag regions without blocking drag.js or duplicating pointerdown', () => {
    mocks.platform = 'macos';
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};

    const header = document.createElement('header');
    header.setAttribute('data-tauri-drag-region', '');
    document.body.appendChild(header);

    const onPointerDown = vi.fn();
    const onDocMouseDown = vi.fn();
    const onWinMouseDown = vi.fn();
    const fakeDragJs = vi.fn((event: MouseEvent) => {
      if (event.target === header) {
        event.preventDefault();
        event.stopImmediatePropagation();
      }
    });

    window.addEventListener('pointerdown', onPointerDown, true);
    document.addEventListener('mousedown', fakeDragJs);
    document.addEventListener('mousedown', onDocMouseDown);
    window.addEventListener('mousedown', onWinMouseDown);

    const { unmount } = renderHook(() => useWindowChromeState());
    try {
      const originalEvent = new MouseEvent('mousedown', {
        bubbles: true,
        cancelable: true,
        button: 0,
        detail: 1,
      });
      header.dispatchEvent(originalEvent);

      // fakeDragJs sees the synthetic event (ignored) and the original header event (intercepted).
      expect(fakeDragJs.mock.calls.filter(([e]) => e.target === header)).toHaveLength(1);
      expect(originalEvent.defaultPrevented).toBe(true);
      expect(onPointerDown).not.toHaveBeenCalled();
      expect(onDocMouseDown).toHaveBeenCalledTimes(1);
      expect(onDocMouseDown.mock.calls[0][0].target).toBe(document.documentElement);
      expect(onWinMouseDown).toHaveBeenCalledTimes(1);
      expect(onWinMouseDown.mock.calls[0][0].target).toBe(document.documentElement);

      // macOS double-click (detail === 2) does not call stopImmediatePropagation in drag.js.
      onDocMouseDown.mockClear();
      onWinMouseDown.mockClear();
      header.dispatchEvent(
        new MouseEvent('mousedown', { bubbles: true, cancelable: true, button: 0, detail: 2 })
      );
      expect(onDocMouseDown).not.toHaveBeenCalled();
      expect(onWinMouseDown).not.toHaveBeenCalled();

      // After unmount, the capture listener is removed.
      unmount();
      onDocMouseDown.mockClear();
      onWinMouseDown.mockClear();
      header.dispatchEvent(
        new MouseEvent('mousedown', { bubbles: true, cancelable: true, button: 0, detail: 1 })
      );
      expect(onDocMouseDown).not.toHaveBeenCalled();
      expect(onWinMouseDown).not.toHaveBeenCalled();
    } finally {
      window.removeEventListener('pointerdown', onPointerDown, true);
      document.removeEventListener('mousedown', fakeDragJs);
      document.removeEventListener('mousedown', onDocMouseDown);
      window.removeEventListener('mousedown', onWinMouseDown);
      header.remove();
    }
  });

  it('respects drag region exclusions, deep regions, direct children, and right-clicks on macOS', () => {
    mocks.platform = 'macos';
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};

    const header = document.createElement('header');
    header.setAttribute('data-tauri-drag-region', '');

    const button = document.createElement('button');
    const plainChild = document.createElement('span');
    const disabledChild = document.createElement('div');
    disabledChild.setAttribute('data-tauri-drag-region', 'false');
    const ownDragImg = document.createElement('img');
    ownDragImg.setAttribute('data-tauri-drag-region', '');
    const deepContainer = document.createElement('div');
    deepContainer.setAttribute('data-tauri-drag-region', 'deep');
    const deepInner = document.createElement('span');
    deepContainer.appendChild(deepInner);

    header.append(button, plainChild, disabledChild, ownDragImg, deepContainer);
    document.body.appendChild(header);

    const syntheticTargets: EventTarget[] = [];
    const onDocMouseDown = (event: MouseEvent) => {
      if (event.target === document.documentElement) {
        syntheticTargets.push(event.target);
      }
    };
    document.addEventListener('mousedown', onDocMouseDown);

    const { unmount } = renderHook(() => useWindowChromeState());
    try {
      // Clickable control, plain child without drag attr, explicit false opt-out,
      // right-click, middle-click, and triple-click must NOT trigger synthetic outside mousedown.
      button.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 0, detail: 1 }));
      plainChild.dispatchEvent(
        new MouseEvent('mousedown', { bubbles: true, button: 0, detail: 1 })
      );
      disabledChild.dispatchEvent(
        new MouseEvent('mousedown', { bubbles: true, button: 0, detail: 1 })
      );
      header.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 2, detail: 1 }));
      header.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 1, detail: 1 }));
      header.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 0, detail: 3 }));
      expect(syntheticTargets).toHaveLength(0);

      // Element carrying its own drag-region attr (e.g. logo img) and deep subtree DO trigger.
      ownDragImg.dispatchEvent(
        new MouseEvent('mousedown', { bubbles: true, button: 0, detail: 1 })
      );
      deepInner.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 0, detail: 1 }));
      expect(syntheticTargets).toHaveLength(2);
    } finally {
      unmount();
      document.removeEventListener('mousedown', onDocMouseDown);
      header.remove();
    }
  });

  it('matches Tauri 2.13.1 drag region semantics for true, blockers, nested false, SVG, and Shadow DOM', () => {
    const trueHeader = document.createElement('div');
    trueHeader.setAttribute('data-tauri-drag-region', 'true');
    const trueChild = document.createElement('span');
    trueHeader.appendChild(trueChild);

    const clickableWithAttr = document.createElement('button');
    clickableWithAttr.setAttribute('data-tauri-drag-region', '');

    const deep = document.createElement('div');
    deep.setAttribute('data-tauri-drag-region', 'deep');
    const editableTrue = document.createElement('div');
    editableTrue.setAttribute('contenteditable', 'true');
    const editableFalse = document.createElement('div');
    editableFalse.setAttribute('contenteditable', 'false');
    const tabZero = document.createElement('div');
    tabZero.setAttribute('tabindex', '0');
    const tabNeg = document.createElement('div');
    tabNeg.setAttribute('tabindex', '-1');
    const roleBtn = document.createElement('div');
    roleBtn.setAttribute('role', 'button');
    const nestedFalse = document.createElement('div');
    nestedFalse.setAttribute('data-tauri-drag-region', 'false');
    const nestedFalseChild = document.createElement('span');
    nestedFalse.appendChild(nestedFalseChild);
    const svgDeep = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    deep.append(editableTrue, editableFalse, tabZero, tabNeg, roleBtn, nestedFalse, svgDeep);

    const bare = document.createElement('div');
    bare.setAttribute('data-tauri-drag-region', '');
    const svgBare = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    bare.appendChild(svgBare);

    const host = document.createElement('div');
    host.setAttribute('data-tauri-drag-region', 'deep');
    const shadow = host.attachShadow({ mode: 'open' });
    const shadowSpan = document.createElement('span');
    shadow.appendChild(shadowSpan);

    expect(isTauriDragRegionEventTarget([trueHeader, document.body])).toBe(true);
    expect(isTauriDragRegionEventTarget([trueChild, trueHeader, document.body])).toBe(false);
    expect(isTauriDragRegionEventTarget([clickableWithAttr, document.body])).toBe(true);
    expect(isTauriDragRegionEventTarget([editableTrue, deep])).toBe(false);
    expect(isTauriDragRegionEventTarget([editableFalse, deep])).toBe(true);
    expect(isTauriDragRegionEventTarget([tabZero, deep])).toBe(false);
    expect(isTauriDragRegionEventTarget([tabNeg, deep])).toBe(true);
    expect(isTauriDragRegionEventTarget([roleBtn, deep])).toBe(false);
    expect(isTauriDragRegionEventTarget([nestedFalseChild, nestedFalse, deep])).toBe(false);
    expect(isTauriDragRegionEventTarget([svgBare, bare])).toBe(false);
    expect(isTauriDragRegionEventTarget([svgDeep, deep])).toBe(true);
    expect(isTauriDragRegionEventTarget([shadowSpan, shadow, host, document.body])).toBe(true);
  });

  it('bridges single and double-click drag-region mousedown on Linux and stays inactive outside Tauri or on Windows', () => {
    mocks.platform = 'linux';

    const header = document.createElement('header');
    header.setAttribute('data-tauri-drag-region', '');
    document.body.appendChild(header);

    const syntheticTargets: EventTarget[] = [];
    const onDocMouseDown = (event: MouseEvent) => {
      if (event.target === document.documentElement) {
        syntheticTargets.push(event.target);
      }
    };
    document.addEventListener('mousedown', onDocMouseDown);

    try {
      // Inactive outside Tauri runtime.
      const nonTauri = renderHook(() => useWindowChromeState());
      header.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 0, detail: 2 }));
      expect(syntheticTargets).toHaveLength(0);
      nonTauri.unmount();

      // Active inside Tauri runtime on Linux for both detail === 1 and detail === 2.
      (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
      const linux = renderHook(() => useWindowChromeState());
      header.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 0, detail: 1 }));
      header.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 0, detail: 2 }));
      expect(syntheticTargets).toHaveLength(2);
      linux.unmount();

      // Windows uses native WM_NCLBUTTONDOWN IPC instead of the capture-phase bridge.
      mocks.platform = 'windows';
      syntheticTargets.length = 0;
      const win = renderHook(() => useWindowChromeState());
      header.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 0, detail: 1 }));
      expect(syntheticTargets).toHaveLength(0);
      win.unmount();
    } finally {
      document.removeEventListener('mousedown', onDocMouseDown);
      header.remove();
    }
  });
});
