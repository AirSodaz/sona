import type React from 'react';
import { useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { useTitlebarHitRegions } from '../../hooks/useTitlebarHitRegions';
import { getCurrentWindow } from '../../services/tauri/platform/windows';
import type { DesktopPlatform } from '../../utils/platform';
import { openWindowSystemMenu } from './windowSystemMenu';

interface WindowControlsProps {
  platform: DesktopPlatform;
  isMaximized: boolean;
  isFullscreen?: boolean;
  minimizeHovered?: boolean;
  minimizePressed?: boolean;
  maximizeHovered: boolean;
  maximizePressed: boolean;
  closeHovered?: boolean;
  closePressed?: boolean;
}

function buildButtonClassName(baseClass: string, hovered: boolean, pressed: boolean): string {
  return ['window-control-btn', baseClass, hovered ? 'is-hovered' : '', pressed ? 'is-pressed' : '']
    .filter(Boolean)
    .join(' ');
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
  isFullscreen = false,
  minimizeHovered = false,
  minimizePressed = false,
  maximizeHovered,
  maximizePressed,
  closeHovered = false,
  closePressed = false,
}: WindowControlsProps): React.JSX.Element | null {
  const { t } = useTranslation();
  const minimizeButtonRef = useRef<HTMLButtonElement | null>(null);
  const maximizeButtonRef = useRef<HTMLButtonElement | null>(null);
  const closeButtonRef = useRef<HTMLButtonElement | null>(null);

  useTitlebarHitRegions({
    platform,
    isFullscreen,
    isMaximized,
    minimizeButtonRef,
    maximizeButtonRef,
    closeButtonRef,
  });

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

  const handleContextMenu = (event: React.MouseEvent<HTMLDivElement>) => {
    event.preventDefault();
    event.stopPropagation();
    openWindowSystemMenu(event.screenX, event.screenY, t, platform);
  };

  const minimizeLabel = t('header.window_minimize', { defaultValue: 'Minimize' });
  const maximizeLabel = isMaximized
    ? t('header.window_restore', { defaultValue: 'Restore' })
    : t('header.window_maximize', { defaultValue: 'Maximize' });
  const closeLabel = t('header.window_close', { defaultValue: 'Close' });
  // Omit HTML `title` on Windows so WebView tooltips do not collide with
  // native Snap Layouts / non-client chrome; keep them on Linux.
  const showHtmlTooltips = platform !== 'windows';

  return (
    <div
      className="window-controls"
      data-tauri-drag-region="false"
      onContextMenu={handleContextMenu}
    >
      <button
        ref={minimizeButtonRef}
        type="button"
        className={buildButtonClassName(
          'window-control-btn--minimize',
          minimizeHovered,
          minimizePressed
        )}
        aria-label={minimizeLabel}
        title={showHtmlTooltips ? minimizeLabel : undefined}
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
        className={buildButtonClassName(
          'window-control-btn--maximize',
          maximizeHovered,
          maximizePressed
        )}
        aria-label={maximizeLabel}
        title={showHtmlTooltips ? maximizeLabel : undefined}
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
        ref={closeButtonRef}
        type="button"
        className={buildButtonClassName('window-control-btn--close', closeHovered, closePressed)}
        aria-label={closeLabel}
        title={showHtmlTooltips ? closeLabel : undefined}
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
