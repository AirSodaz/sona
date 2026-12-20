export type DesktopPlatform = 'windows' | 'macos' | 'linux';

function getPlatformHint(): string {
  if (typeof navigator === 'undefined') {
    return '';
  }
  return `${navigator.platform || ''} ${navigator.userAgent || ''}`;
}

/**
 * Returns true when running on an Apple platform (macOS, iOS, iPadOS).
 * Reads `navigator` dynamically so callers reflect runtime environment changes and test mocks.
 */
export function isMacPlatform(): boolean {
  return /Mac|iPhone|iPad|iPod/i.test(getPlatformHint());
}

/**
 * Returns true when running on Windows.
 */
export function isWindowsPlatform(): boolean {
  return /Win/i.test(getPlatformHint());
}

/**
 * Returns true when running on Linux (excluding Android).
 */
export function isLinuxPlatform(): boolean {
  const hint = getPlatformHint();
  return /Linux/i.test(hint) && !/Android/i.test(hint);
}

/**
 * Resolves the active desktop platform for window chrome layout and controls.
 */
export function getDesktopPlatform(): DesktopPlatform {
  if (isMacPlatform()) {
    return 'macos';
  }
  if (isLinuxPlatform()) {
    return 'linux';
  }
  return 'windows';
}
