import type { RefObject } from 'react';
import { useCallback, useEffect, useRef } from 'react';
import {
  getTopmostModalDragStripEntry,
  subscribeModalDragStrips,
} from '../components/titlebar/ModalDragStrip';
import {
  setTitlebarHitRegions,
  type TitlebarHitRect,
  type TitlebarHitRegions,
} from '../services/tauri/app';
import type { DesktopPlatform } from '../utils/platform';

export interface SimpleRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export const HEADER_INTERACTIVE_SELECTOR = [
  'button',
  'a',
  'input',
  'select',
  'textarea',
  '[role="button"]',
  '[role="tab"]',
  '[role="tablist"]',
  '[data-tauri-drag-region="false"]',
  '.tab-navigation',
  '.project-selector-trigger',
  '.sync-header-trigger',
  '.notification-center-trigger',
  '.window-controls',
  '.window-controls-spacer',
].join(', ');

export const EMPTY_TITLEBAR_HIT_REGIONS: TitlebarHitRegions = {
  minimizeButton: null,
  maximizeButton: null,
  closeButton: null,
  captionRects: [],
  headerHeightPx: null,
};

export function toPhysicalRect(rect: SimpleRect | DOMRect, dpr: number): TitlebarHitRect | null {
  const scale = Number.isFinite(dpr) && dpr > 0 ? dpr : 1;
  const x = Math.round(rect.left * scale);
  const y = Math.round(rect.top * scale);
  const right = Math.round(rect.right * scale);
  const bottom = Math.round(rect.bottom * scale);
  const width = right - x;
  const height = bottom - y;
  if (width <= 0 || height <= 0) {
    return null;
  }
  return { x, y, width, height };
}

/**
 * Splits a single-row title bar rectangle into draggable horizontal bands
 * after subtracting all overlapping interactive child rectangles.
 */
export function computeCaptionHitRects(
  headerRect: SimpleRect,
  exclusionRects: ReadonlyArray<SimpleRect>,
  dpr: number
): TitlebarHitRect[] {
  if (headerRect.right <= headerRect.left || headerRect.bottom <= headerRect.top) {
    return [];
  }

  const intervals: Array<[number, number]> = [];
  for (const rect of exclusionRects) {
    if (rect.bottom <= headerRect.top || rect.top >= headerRect.bottom) {
      continue;
    }
    const start = Math.max(headerRect.left, rect.left);
    const end = Math.min(headerRect.right, rect.right);
    if (end > start) {
      intervals.push([start, end]);
    }
  }

  intervals.sort((a, b) => a[0] - b[0] || a[1] - b[1]);

  const merged: Array<[number, number]> = [];
  for (const [start, end] of intervals) {
    const last = merged[merged.length - 1];
    if (!last || start > last[1]) {
      merged.push([start, end]);
    } else if (end > last[1]) {
      last[1] = end;
    }
  }

  const result: TitlebarHitRect[] = [];
  let cursor = headerRect.left;
  for (const [start, end] of merged) {
    if (start > cursor) {
      const strip = toPhysicalRect(
        { left: cursor, top: headerRect.top, right: start, bottom: headerRect.bottom },
        dpr
      );
      if (strip) {
        result.push(strip);
      }
    }
    cursor = Math.max(cursor, end);
  }
  if (cursor < headerRect.right) {
    const strip = toPhysicalRect(
      { left: cursor, top: headerRect.top, right: headerRect.right, bottom: headerRect.bottom },
      dpr
    );
    if (strip) {
      result.push(strip);
    }
  }
  return result;
}

/**
 * Splits a modal top drag strip rectangle into up to four non-overlapping
 * draggable rectangles after subtracting an overlapping modal dialog shell
 * (for example, on short viewports where a tall modal reaches into the top
 * 48px band).
 */
export function computeModalStripHitRects(
  stripRect: SimpleRect,
  excludeRect: SimpleRect | null,
  dpr: number
): TitlebarHitRect[] {
  if (stripRect.right <= stripRect.left || stripRect.bottom <= stripRect.top) {
    return [];
  }

  if (!excludeRect) {
    const full = toPhysicalRect(stripRect, dpr);
    return full ? [full] : [];
  }

  const ix1 = Math.max(stripRect.left, excludeRect.left);
  const iy1 = Math.max(stripRect.top, excludeRect.top);
  const ix2 = Math.min(stripRect.right, excludeRect.right);
  const iy2 = Math.min(stripRect.bottom, excludeRect.bottom);

  if (ix2 <= ix1 || iy2 <= iy1) {
    const full = toPhysicalRect(stripRect, dpr);
    return full ? [full] : [];
  }

  const candidates: SimpleRect[] = [];
  if (iy1 > stripRect.top) {
    candidates.push({
      left: stripRect.left,
      top: stripRect.top,
      right: stripRect.right,
      bottom: iy1,
    });
  }
  if (iy2 < stripRect.bottom) {
    candidates.push({
      left: stripRect.left,
      top: iy2,
      right: stripRect.right,
      bottom: stripRect.bottom,
    });
  }
  if (ix1 > stripRect.left) {
    candidates.push({
      left: stripRect.left,
      top: iy1,
      right: ix1,
      bottom: iy2,
    });
  }
  if (ix2 < stripRect.right) {
    candidates.push({
      left: ix2,
      top: iy1,
      right: stripRect.right,
      bottom: iy2,
    });
  }

  const result: TitlebarHitRect[] = [];
  for (const candidate of candidates) {
    const physical = toPhysicalRect(candidate, dpr);
    if (physical) {
      result.push(physical);
    }
  }
  return result;
}

function getElementRect(element: HTMLElement | null, dpr: number): TitlebarHitRect | null {
  if (!element) {
    return null;
  }
  return toPhysicalRect(element.getBoundingClientRect(), dpr);
}

export interface UseTitlebarHitRegionsOptions {
  platform: DesktopPlatform;
  isFullscreen: boolean;
  isMaximized: boolean;
  minimizeButtonRef: RefObject<HTMLButtonElement | null>;
  maximizeButtonRef: RefObject<HTMLButtonElement | null>;
  closeButtonRef: RefObject<HTMLButtonElement | null>;
}

/**
 * Synchronizes Windows native non-client hit-test regions for the three window
 * caption buttons and the active draggable title-bar band (either the topmost
 * `ModalDragStrip` or `.app-header` minus interactive controls).
 */
export function useTitlebarHitRegions({
  platform,
  isFullscreen,
  isMaximized,
  minimizeButtonRef,
  maximizeButtonRef,
  closeButtonRef,
}: UseTitlebarHitRegionsOptions): void {
  const lastSerializedRef = useRef<string>('');
  const lastWindowStateRef = useRef<string>('');
  const rafRef = useRef<number | null>(null);

  const reportNow = useCallback(() => {
    if (platform !== 'windows') {
      return;
    }

    let regions: TitlebarHitRegions;
    if (isFullscreen) {
      regions = EMPTY_TITLEBAR_HIT_REGIONS;
    } else {
      const dpr = window.devicePixelRatio || 1;
      const minimizeButton = getElementRect(minimizeButtonRef.current, dpr);
      const maximizeButton = getElementRect(maximizeButtonRef.current, dpr);
      const closeButton = getElementRect(closeButtonRef.current, dpr);

      const modalEntry = getTopmostModalDragStripEntry();
      const header = document.querySelector<HTMLElement>('.app-header');
      const headerHeightPx = header
        ? Math.round(header.getBoundingClientRect().height * dpr)
        : null;

      let captionRects: TitlebarHitRect[] = [];
      if (modalEntry) {
        const excludeRect = modalEntry.excludeElement
          ? modalEntry.excludeElement.getBoundingClientRect()
          : null;
        captionRects = computeModalStripHitRects(
          modalEntry.element.getBoundingClientRect(),
          excludeRect,
          dpr
        );
      } else if (header) {
        const headerRect = header.getBoundingClientRect();
        const exclusions: SimpleRect[] = [];
        for (const el of header.querySelectorAll<HTMLElement>(HEADER_INTERACTIVE_SELECTOR)) {
          const rect = el.getBoundingClientRect();
          if (rect.width > 0 && rect.height > 0) {
            exclusions.push(rect);
          }
        }
        captionRects = computeCaptionHitRects(headerRect, exclusions, dpr);
      }

      regions = {
        minimizeButton,
        maximizeButton,
        closeButton,
        captionRects,
        headerHeightPx: headerHeightPx && headerHeightPx > 0 ? headerHeightPx : null,
      };
    }

    const serialized = JSON.stringify(regions);
    if (serialized === lastSerializedRef.current) {
      return;
    }
    lastSerializedRef.current = serialized;
    void setTitlebarHitRegions(regions).catch(() => {});
  }, [platform, isFullscreen, minimizeButtonRef, maximizeButtonRef, closeButtonRef]);

  const scheduleReport = useCallback(() => {
    if (platform !== 'windows') {
      return;
    }
    if (rafRef.current !== null) {
      window.cancelAnimationFrame(rafRef.current);
    }
    rafRef.current = window.requestAnimationFrame(() => {
      rafRef.current = null;
      reportNow();
    });
  }, [platform, reportNow]);

  useEffect(() => {
    if (platform !== 'windows') {
      return;
    }

    const windowStateKey = `${isFullscreen}:${isMaximized}`;
    if (windowStateKey !== lastWindowStateRef.current) {
      lastWindowStateRef.current = windowStateKey;
      lastSerializedRef.current = '';
    }
    reportNow();
    scheduleReport();
  }, [platform, isFullscreen, isMaximized, reportNow, scheduleReport]);

  useEffect(() => {
    if (platform !== 'windows') {
      return;
    }

    let observer: ResizeObserver | null = null;
    if (typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver(scheduleReport);
      const header = document.querySelector<HTMLElement>('.app-header');
      if (header) {
        observer.observe(header);
      }
      for (const el of [
        minimizeButtonRef.current,
        maximizeButtonRef.current,
        closeButtonRef.current,
        document.querySelector<HTMLElement>('.app-header .app-logo'),
        document.querySelector<HTMLElement>('.app-header .tab-navigation'),
        document.querySelector<HTMLElement>('.app-header .header-actions'),
      ]) {
        if (el) {
          observer.observe(el);
        }
      }
    }

    let observedModalShell: HTMLElement | null = null;
    const syncObservedModalShell = () => {
      if (!observer) {
        return;
      }
      const nextShell = getTopmostModalDragStripEntry()?.excludeElement ?? null;
      if (observedModalShell === nextShell) {
        return;
      }
      if (observedModalShell) {
        observer.unobserve(observedModalShell);
      }
      observedModalShell = nextShell;
      if (observedModalShell) {
        observer.observe(observedModalShell);
      }
    };
    syncObservedModalShell();

    const unsubscribeModals = subscribeModalDragStrips(() => {
      syncObservedModalShell();
      scheduleReport();
    });
    window.addEventListener('resize', scheduleReport);

    // Re-arm resolution listener whenever window.devicePixelRatio changes (multi-monitor DPI move).
    // Use a narrow range around the current DPR to avoid fractional scaling float mismatches.
    let dprMediaQuery: MediaQueryList | null = null;
    const watchDevicePixelRatio = () => {
      dprMediaQuery?.removeEventListener('change', handleDprChange);
      if (typeof window.matchMedia !== 'function') {
        return;
      }
      const dpr = window.devicePixelRatio || 1;
      const minDpr = Math.max(0.01, dpr - 0.001).toFixed(4);
      const maxDpr = (dpr + 0.001).toFixed(4);
      dprMediaQuery = window.matchMedia(
        `(min-resolution: ${minDpr}dppx) and (max-resolution: ${maxDpr}dppx)`
      );
      dprMediaQuery.addEventListener('change', handleDprChange);
    };
    const handleDprChange = () => {
      lastSerializedRef.current = '';
      scheduleReport();
      watchDevicePixelRatio();
    };
    watchDevicePixelRatio();

    return () => {
      if (rafRef.current !== null) {
        window.cancelAnimationFrame(rafRef.current);
        rafRef.current = null;
      }
      window.removeEventListener('resize', scheduleReport);
      dprMediaQuery?.removeEventListener('change', handleDprChange);
      unsubscribeModals();
      observer?.disconnect();
      lastSerializedRef.current = '';
      void setTitlebarHitRegions(EMPTY_TITLEBAR_HIT_REGIONS).catch(() => {});
    };
  }, [platform, minimizeButtonRef, maximizeButtonRef, closeButtonRef, scheduleReport]);
}
