/**
 * Returns true when running on an Apple platform (macOS, iOS, iPadOS).
 * Reads `navigator` dynamically so callers reflect runtime environment changes and test mocks.
 */
export function isMacPlatform(): boolean {
  return (
    typeof navigator !== 'undefined' &&
    /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent)
  );
}
