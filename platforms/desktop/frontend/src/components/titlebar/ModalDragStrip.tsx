import type React from 'react';
import { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { getDesktopPlatform } from '../../utils/platform';
import { openWindowSystemMenu } from './windowSystemMenu';

const activeStrips: HTMLElement[] = [];
const listeners = new Set<() => void>();

function notifyListeners(): void {
  for (const listener of listeners) {
    listener();
  }
}

export function getTopmostModalDragStrip(): HTMLElement | null {
  return activeStrips.length > 0 ? activeStrips[activeStrips.length - 1] : null;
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
}

/**
 * Shared top drag strip rendered inside full-viewport overlays/modals so
 * dragging and right-click system menus continue to work while keeping
 * backdrop click-to-close intact.
 */
export function ModalDragStrip({
  stopClickPropagation = false,
}: ModalDragStripProps): React.JSX.Element {
  const { t } = useTranslation();
  const ref = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const element = ref.current;
    if (!element) {
      return;
    }
    activeStrips.push(element);
    notifyListeners();
    return () => {
      const index = activeStrips.lastIndexOf(element);
      if (index !== -1) {
        activeStrips.splice(index, 1);
      }
      notifyListeners();
    };
  }, []);

  const handleContextMenu = (event: React.MouseEvent<HTMLDivElement>) => {
    const platform = getDesktopPlatform();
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
      data-tauri-drag-region
      aria-hidden="true"
      onClick={stopClickPropagation ? (event) => event.stopPropagation() : undefined}
      onContextMenu={handleContextMenu}
    />
  );
}
