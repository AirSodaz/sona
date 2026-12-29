import { type RefObject, useLayoutEffect } from 'react';
import { getTopMostOverlay } from '../utils/focusUtils';

export const MODAL_BACKDROP_OWNER_ATTR = 'data-modal-backdrop-owner';
export const MODAL_CLOSING_BACKDROP_ATTR = 'data-closing-backdrop';
const activeOverlays = new Set<HTMLElement>();

export function syncModalBackdropOwner(): void {
  const topOverlay = getTopMostOverlay(activeOverlays);
  for (const overlay of activeOverlays) {
    if (overlay === topOverlay) {
      overlay.setAttribute(MODAL_BACKDROP_OWNER_ATTR, 'true');
    } else {
      overlay.removeAttribute(MODAL_BACKDROP_OWNER_ATTR);
    }
  }
}

export function useModalBackdropOwner(
  overlayRef: RefObject<HTMLElement | null>,
  isOpen: boolean
): void {
  useLayoutEffect(() => {
    const element = overlayRef.current;
    if (!isOpen || !element) {
      return;
    }
    element.removeAttribute(MODAL_CLOSING_BACKDROP_ATTR);
    activeOverlays.add(element);
    syncModalBackdropOwner();
    return () => {
      const wasOwner = element.hasAttribute(MODAL_BACKDROP_OWNER_ATTR);
      activeOverlays.delete(element);
      element.removeAttribute(MODAL_BACKDROP_OWNER_ATTR);
      if (wasOwner && getTopMostOverlay(activeOverlays) === null) {
        element.setAttribute(MODAL_CLOSING_BACKDROP_ATTR, 'true');
      } else {
        element.removeAttribute(MODAL_CLOSING_BACKDROP_ATTR);
      }
      syncModalBackdropOwner();
    };
  }, [overlayRef, isOpen]);
}
