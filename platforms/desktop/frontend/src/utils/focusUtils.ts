import { lightTokens } from '../styles/tokens';

export const MODAL_OVERLAY_SELECTOR =
  '.shared-modal-overlay, .panel-modal-overlay, .settings-overlay, .provider-modal-backdrop, [data-focus-trap-overlay]';
export const FOCUSABLE_SELECTOR = [
  'button:not([disabled])',
  '[href]',
  'input:not([disabled])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
].join(', ');

const INTEGER_Z_INDEX_RE = /^-?\d+$/;
const CSS_VAR_RE = /^var\(\s*(--z-[a-z0-9-]+)(?:\s*,\s*([^)]+))?\s*\)$/i;

const MODAL_Z = Number(lightTokens.zIndex.modal);
const MODAL_PANEL_Z = Number(lightTokens.zIndex.modalPanel);
const MODAL_SETTINGS_Z = Number(lightTokens.zIndex.modalSettings);

const Z_INDEX_VAR_VALUES = new Map<string, number>(
  Object.entries(lightTokens.zIndex).map(([key, value]) => [
    `--z-${key.replace(/[A-Z]/g, (m) => `-${m.toLowerCase()}`)}`,
    Number(value),
  ])
);

export function parseZIndex(raw: string): number | null {
  const trimmed = raw.trim();
  if (!trimmed || trimmed === 'auto') {
    return null;
  }
  const varMatch = CSS_VAR_RE.exec(trimmed);
  if (varMatch) {
    const tokenValue = Z_INDEX_VAR_VALUES.get(varMatch[1].toLowerCase());
    if (tokenValue !== undefined && Number.isFinite(tokenValue)) {
      return tokenValue;
    }
    return varMatch[2] ? parseZIndex(varMatch[2]) : null;
  }
  if (!INTEGER_Z_INDEX_RE.test(trimmed)) {
    return null;
  }
  const numeric = Number.parseInt(trimmed, 10);
  return Number.isSafeInteger(numeric) ? numeric : null;
}

export function resolveOverlayZIndex(element: HTMLElement): number {
  const computedZ = parseZIndex(window.getComputedStyle(element).zIndex);
  if (computedZ !== null) {
    return computedZ;
  }
  const inlineZ = parseZIndex(element.style.zIndex);
  if (inlineZ !== null) {
    return inlineZ;
  }
  // Unstyled test environment fallback matching stylesheet layering
  if (element.classList.contains('shared-modal-overlay')) return MODAL_Z;
  if (element.classList.contains('panel-modal-overlay')) return MODAL_PANEL_Z;
  if (element.classList.contains('settings-overlay')) return MODAL_SETTINGS_Z;
  return 0;
}

export function isEligibleOverlay(element: HTMLElement): boolean {
  if (!element.isConnected) return false;
  return element.closest('[hidden], [aria-hidden="true"], [inert]') === null;
}

export function compareOverlayOrder(a: HTMLElement, b: HTMLElement): number {
  const zDiff = resolveOverlayZIndex(a) - resolveOverlayZIndex(b);
  if (zDiff !== 0) {
    return zDiff;
  }
  const position = a.compareDocumentPosition(b);
  if (position & Node.DOCUMENT_POSITION_FOLLOWING) return -1;
  if (position & Node.DOCUMENT_POSITION_PRECEDING) return 1;
  return 0;
}

export function getTopMostOverlay(candidates: Iterable<HTMLElement>): HTMLElement | null {
  let topOverlay: HTMLElement | null = null;
  for (const overlay of candidates) {
    if (!isEligibleOverlay(overlay)) {
      continue;
    }
    if (!topOverlay || compareOverlayOrder(topOverlay, overlay) < 0) {
      topOverlay = overlay;
    }
  }
  return topOverlay;
}

function isDisabledForFocus(element: HTMLElement): boolean {
  return (
    element.getAttribute('aria-disabled') === 'true' ||
    element.hasAttribute('disabled') ||
    element.closest('[aria-hidden="true"], [hidden], [inert]') !== null
  );
}

export function getFocusableElements(container: HTMLElement): HTMLElement[] {
  return Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter(
    (element) => !isDisabledForFocus(element)
  );
}

export function isGlobalDialogOpen(): boolean {
  return document.querySelector('[data-modal-layer="global-dialog"]') !== null;
}

export function isTopMostModal(container: HTMLElement | null): boolean {
  if (!container) {
    return false;
  }

  if (isGlobalDialogOpen() && !container.closest('[data-modal-layer="global-dialog"]')) {
    return false;
  }

  const overlays = document.querySelectorAll<HTMLElement>(MODAL_OVERLAY_SELECTOR);
  const topOverlay = getTopMostOverlay(overlays);
  return !topOverlay || topOverlay.contains(container);
}
