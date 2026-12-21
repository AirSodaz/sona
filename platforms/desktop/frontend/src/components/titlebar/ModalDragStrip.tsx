import type React from 'react';
import { type RefObject, useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { getCurrentWindow } from '../../services/tauri/platform/windows';
import { getDesktopPlatform } from '../../utils/platform';
import { openWindowSystemMenu } from './windowSystemMenu';

const DRAG_THRESHOLD_PX = 4;

interface RegisteredModalDragStrip {
  element: HTMLElement;
  getExcludeElement: () => HTMLElement | null;
  getOnBackdropClick: () => (() => void) | undefined;
}

export interface ModalDragStripSnapshot {
  element: HTMLElement;
  excludeElement: HTMLElement | null;
}

const activeStrips: RegisteredModalDragStrip[] = [];
const listeners = new Set<() => void>();

function notifyListeners(): void {
  for (const listener of listeners) {
    listener();
  }
}

export function getTopmostModalDragStrip(): HTMLElement | null {
  return activeStrips.length > 0 ? activeStrips[activeStrips.length - 1].element : null;
}

export function getTopmostModalDragStripEntry(): ModalDragStripSnapshot | null {
  if (activeStrips.length === 0) {
    return null;
  }
  const topmost = activeStrips[activeStrips.length - 1];
  return {
    element: topmost.element,
    excludeElement: topmost.getExcludeElement(),
  };
}

/**
 * Handles a completed non-drag native caption click (Windows `HTCAPTION`) for
 * the topmost modal overlay only. Non-dismissible top modals swallow the click
 * without falling through to any underlying modal.
 */
export function handleTopmostModalCaptionClick(): boolean {
  if (activeStrips.length === 0) {
    return false;
  }
  const topmost = activeStrips[activeStrips.length - 1];
  const onBackdropClick = topmost.getOnBackdropClick();
  if (!onBackdropClick) {
    return false;
  }
  onBackdropClick();
  return true;
}

export function subscribeModalDragStrips(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export interface ModalDragStripProps {
  /** Stop click events from bubbling to modal backdrop click-to-close handlers. */
  stopClickPropagation?: boolean;
  /** Optional modal shell ref excluded from native titlebar hit rects when overlapping the top bar. */
  shellRef?: RefObject<HTMLElement | null>;
  /** Called when the user performs a pure single-click (without dragging) on this drag strip. */
  onBackdropClick?: () => void;
}

/**
 * Shared full-titlebar drag strip rendered inside full-viewport overlays/modals
 * so dragging and right-click system menus continue to work while pure single
 * clicks on dismissible modals still close the topmost modal.
 */
export function ModalDragStrip({
  stopClickPropagation = false,
  shellRef,
  onBackdropClick,
}: ModalDragStripProps): React.JSX.Element {
  const { t } = useTranslation();
  const ref = useRef<HTMLDivElement | null>(null);
  const shellRefRef = useRef<RefObject<HTMLElement | null> | undefined>(shellRef);
  const onBackdropClickRef = useRef<(() => void) | undefined>(onBackdropClick);
  const didDragRef = useRef(false);
  const cleanupDragTrackingRef = useRef<(() => void) | null>(null);

  shellRefRef.current = shellRef;
  onBackdropClickRef.current = onBackdropClick;

  useEffect(() => {
    const element = ref.current;
    if (!element) {
      return;
    }
    const entry: RegisteredModalDragStrip = {
      element,
      getExcludeElement: () => shellRefRef.current?.current ?? null,
      getOnBackdropClick: () => onBackdropClickRef.current,
    };
    activeStrips.push(entry);
    notifyListeners();
    return () => {
      cleanupDragTrackingRef.current?.();
      cleanupDragTrackingRef.current = null;
      const index = activeStrips.lastIndexOf(entry);
      if (index !== -1) {
        activeStrips.splice(index, 1);
      }
      notifyListeners();
    };
  }, []);

  const platform = getDesktopPlatform();
  const usePointerDragThreshold = platform !== 'windows' && Boolean(onBackdropClick);

  const handleMouseDown = (event: React.MouseEvent<HTMLDivElement>) => {
    if (event.button !== 0) {
      return;
    }
    didDragRef.current = false;

    if (!usePointerDragThreshold) {
      return;
    }

    cleanupDragTrackingRef.current?.();
    cleanupDragTrackingRef.current = null;

    if (event.detail >= 2) {
      didDragRef.current = true;
      void getCurrentWindow()
        .toggleMaximize()
        .catch(() => {});
      return;
    }

    const startX = event.clientX;
    const startY = event.clientY;

    const cleanup = () => {
      window.removeEventListener('mousemove', handleMouseMove);
      window.removeEventListener('mouseup', handleMouseUp);
      window.removeEventListener('blur', handleBlur);
      if (cleanupDragTrackingRef.current === cleanup) {
        cleanupDragTrackingRef.current = null;
      }
    };

    const handleMouseMove = (moveEvent: MouseEvent) => {
      const dx = moveEvent.clientX - startX;
      const dy = moveEvent.clientY - startY;
      if (Math.hypot(dx, dy) >= DRAG_THRESHOLD_PX) {
        didDragRef.current = true;
        cleanup();
        void getCurrentWindow()
          .startDragging()
          .catch(() => {});
      }
    };

    const handleMouseUp = () => {
      cleanup();
    };

    const handleBlur = () => {
      cleanup();
    };

    cleanupDragTrackingRef.current = cleanup;
    window.addEventListener('mousemove', handleMouseMove);
    window.addEventListener('mouseup', handleMouseUp);
    window.addEventListener('blur', handleBlur);
  };

  const handleClick = (event: React.MouseEvent<HTMLDivElement>) => {
    if (stopClickPropagation) {
      event.stopPropagation();
    }
    if (didDragRef.current) {
      didDragRef.current = false;
      return;
    }
    onBackdropClickRef.current?.();
  };

  const handleContextMenu = (event: React.MouseEvent<HTMLDivElement>) => {
    if (platform === 'macos') {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    openWindowSystemMenu(event.screenX, event.screenY, t, platform);
  };

  return (
    <div
      ref={ref}
      className="modal-drag-strip"
      {...(usePointerDragThreshold ? {} : { 'data-tauri-drag-region': '' })}
      aria-hidden="true"
      onMouseDown={handleMouseDown}
      onClick={stopClickPropagation || onBackdropClick ? handleClick : undefined}
      onContextMenu={handleContextMenu}
    />
  );
}
