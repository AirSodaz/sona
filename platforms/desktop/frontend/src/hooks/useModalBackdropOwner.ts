import { type RefObject, useLayoutEffect } from 'react';
import { getTopMostOverlay } from '../utils/focusUtils';

export const MODAL_BACKDROP_OWNER_ATTR = 'data-modal-backdrop-owner';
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
    activeOverlays.add(element);
    syncModalBackdropOwner();
    return () => {
      activeOverlays.delete(element);
      element.removeAttribute(MODAL_BACKDROP_OWNER_ATTR);
      syncModalBackdropOwner();
    };
  }, [overlayRef, isOpen]);
}
