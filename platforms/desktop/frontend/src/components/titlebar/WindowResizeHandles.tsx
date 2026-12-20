import type React from 'react';
import { getCurrentWindow } from '../../services/tauri/platform/windows';

type ResizeDirection =
  'North' | 'South' | 'East' | 'West' | 'NorthEast' | 'NorthWest' | 'SouthEast' | 'SouthWest';

const RESIZE_HANDLES: ReadonlyArray<{ direction: ResizeDirection; className: string }> = [
  { direction: 'North', className: 'window-resize-handle window-resize-handle--n' },
  { direction: 'South', className: 'window-resize-handle window-resize-handle--s' },
  { direction: 'East', className: 'window-resize-handle window-resize-handle--e' },
  { direction: 'West', className: 'window-resize-handle window-resize-handle--w' },
  { direction: 'NorthEast', className: 'window-resize-handle window-resize-handle--ne' },
  { direction: 'NorthWest', className: 'window-resize-handle window-resize-handle--nw' },
  { direction: 'SouthEast', className: 'window-resize-handle window-resize-handle--se' },
  { direction: 'SouthWest', className: 'window-resize-handle window-resize-handle--sw' },
];

interface WindowResizeHandlesProps {
  visible: boolean;
}

/**
 * Provides invisible edge and corner resize hit targets for the frameless
 * Linux main window (`decorations: false`).
 */
export function WindowResizeHandles({
  visible,
}: WindowResizeHandlesProps): React.JSX.Element | null {
  if (!visible) {
    return null;
  }

  const handleMouseDown = (direction: ResizeDirection) => (event: React.MouseEvent) => {
    if (event.button !== 0) {
      return;
    }
    event.preventDefault();
    void getCurrentWindow()
      .startResizeDragging(direction)
      .catch(() => {});
  };

  return (
    <>
      {RESIZE_HANDLES.map(({ direction, className }) => (
        <div
          key={direction}
          className={className}
          aria-hidden="true"
          onMouseDown={handleMouseDown(direction)}
        />
      ))}
    </>
  );
}
