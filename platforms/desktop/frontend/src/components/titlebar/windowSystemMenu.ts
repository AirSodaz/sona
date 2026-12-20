import type { TFunction } from 'i18next';
import { type SystemMenuLabels, showWindowSystemMenu } from '../../services/tauri/app';
import type { DesktopPlatform } from '../../utils/platform';

export function buildSystemMenuLabels(t: TFunction): SystemMenuLabels {
  return {
    restore: t('header.window_restore', { defaultValue: 'Restore' }),
    maximize: t('header.window_maximize', { defaultValue: 'Maximize' }),
    minimize: t('header.window_minimize', { defaultValue: 'Minimize' }),
    alwaysOnTop: t('header.window_always_on_top', { defaultValue: 'Always on Top' }),
    close: t('header.window_close', { defaultValue: 'Close' }),
  };
}

/**
 * Opens the native OS window system menu on Windows and Linux.
 * No-op on macOS, which uses the native system title bar behavior.
 */
export function openWindowSystemMenu(
  screenX: number,
  screenY: number,
  t: TFunction,
  platform: DesktopPlatform
): void {
  if (platform === 'macos') {
    return;
  }
  const labels = platform === 'linux' ? buildSystemMenuLabels(t) : undefined;
  void showWindowSystemMenu(Math.round(screenX), Math.round(screenY), labels).catch(() => {});
}
