import type React from 'react';
import { useCallback, useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { setTitlebarHitRegions } from '../../services/tauri/app';
import { getCurrentWindow } from '../../services/tauri/platform/windows';
import type { DesktopPlatform } from '../../utils/platform';

interface WindowControlsProps {
  platform: DesktopPlatform;
  isMaximized: boolean;
  maximizeHovered: boolean;
  maximizePressed: boolean;
}

/**
 * Renders native-styled Windows / Linux window caption buttons (minimize,
 * maximize/restore, close) in an elevated fixed layer so they remain usable
 * even when full-viewport modal overlays are open.
 *
 * Returns `null` on macOS, which uses system traffic lights via
 * `TitleBarStyle::Overlay`.
 */
export function WindowControls({
  platform,
  isMaximized,
  maximizeHovered,
  maximizePressed,
}: WindowControlsProps): React.JSX.Element | null {
  const { t } = useTranslation();
  const maximizeButtonRef = useRef<HTMLButtonElement | null>(null);

  const reportMaximizeRect = useCallback(() => {
    if (platform !== 'windows') {
      return;
    }
    const button = maximizeButtonRef.current;
    if (!button) {
      void setTitlebarHitRegions(null).catch(() => {});
      return;
    }
    const rect = button.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    const x = Math.round(rect.left * dpr);
    const y = Math.round(rect.top * dpr);
    const right = Math.round(rect.right * dpr);
    const bottom = Math.round(rect.bottom * dpr);
    void setTitlebarHitRegions({
      x,
      y,
      width: Math.max(0, right - x),
      height: Math.max(0, bottom - y),
    }).catch(() => {});
  }, [platform]);

  useEffect(() => {
    if (platform !== 'windows') {
      return;
    }

    reportMaximizeRect();
    const rafId = window.requestAnimationFrame(reportMaximizeRect);

    const button = maximizeButtonRef.current;
    let observer: ResizeObserver | null = null;
    if (button && typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver(reportMaximizeRect);
      observer.observe(button);
    }

    window.addEventListener('resize', reportMaximizeRect);

    return () => {
      window.cancelAnimationFrame(rafId);
      window.removeEventListener('resize', reportMaximizeRect);
      observer?.disconnect();
      void setTitlebarHitRegions(null).catch(() => {});
    };
  }, [platform, reportMaximizeRect]);

  if (platform === 'macos') {
    return null;
  }

  const handleMinimize = () => {
    void getCurrentWindow()
      .minimize()
      .catch(() => {});
  };

  const handleToggleMaximize = () => {
    void getCurrentWindow()
      .toggleMaximize()
      .catch(() => {});
  };

  const handleClose = () => {
    // Call `close()` (not process exit) so CloseRequested / minimizeToTrayOnExit stay intact.
    void getCurrentWindow()
      .close()
      .catch(() => {});
  };

  const maximizeLabel = isMaximized
    ? t('header.window_restore', { defaultValue: 'Restore' })
    : t('header.window_maximize', { defaultValue: 'Maximize' });

  const maximizeClassName = [
    'window-control-btn',
    'window-control-btn--maximize',
    maximizeHovered ? 'is-hovered' : '',
    maximizePressed ? 'is-pressed' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <div className="window-controls" data-tauri-drag-region="false">
      <button
        type="button"
        className="window-control-btn window-control-btn--minimize"
        aria-label={t('header.window_minimize', { defaultValue: 'Minimize' })}
        onClick={handleMinimize}
        data-tauri-drag-region="false"
      >
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
          <path d="M0 5.5h10" stroke="currentColor" strokeWidth="1" fill="none" />
        </svg>
      </button>
      <button
        ref={maximizeButtonRef}
        type="button"
        className={maximizeClassName}
        aria-label={maximizeLabel}
        onClick={handleToggleMaximize}
        data-tauri-drag-region="false"
      >
        {isMaximized ? (
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
            <path d="M2.5 2.5V0.5h7v7H7.5" stroke="currentColor" strokeWidth="1" fill="none" />
            <rect
              x="0.5"
              y="2.5"
              width="7"
              height="7"
              stroke="currentColor"
              strokeWidth="1"
              fill="none"
            />
          </svg>
        ) : (
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
            <rect
              x="0.5"
              y="0.5"
              width="9"
              height="9"
              stroke="currentColor"
              strokeWidth="1"
              fill="none"
            />
          </svg>
        )}
      </button>
      <button
        type="button"
        className="window-control-btn window-control-btn--close"
        aria-label={t('header.window_close', { defaultValue: 'Close' })}
        onClick={handleClose}
        data-tauri-drag-region="false"
      >
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
          <path d="M0.5 0.5l9 9M9.5 0.5l-9 9" stroke="currentColor" strokeWidth="1" fill="none" />
        </svg>
      </button>
    </div>
  );
}
