import { fireEvent, render } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  showWindowSystemMenu: vi.fn().mockResolvedValue(undefined),
  startDragging: vi.fn().mockResolvedValue(undefined),
  toggleMaximize: vi.fn().mockResolvedValue(undefined),
  platform: 'windows' as 'windows' | 'macos' | 'linux',
}));

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (_key: string, options?: { defaultValue?: string }) => options?.defaultValue ?? _key,
  }),
}));

vi.mock('../../../utils/platform', () => ({
  getDesktopPlatform: () => mocks.platform,
}));

vi.mock('../../../services/tauri/app', () => ({
  showWindowSystemMenu: mocks.showWindowSystemMenu,
}));

vi.mock('../../../services/tauri/platform/windows', () => ({
  getCurrentWindow: () => ({
    startDragging: mocks.startDragging,
    toggleMaximize: mocks.toggleMaximize,
  }),
}));

import { createRef } from 'react';
import {
  getTopmostModalDragStrip,
  getTopmostModalDragStripEntry,
  handleTopmostModalCaptionClick,
  ModalDragStrip,
  subscribeModalDragStrips,
} from '../ModalDragStrip';

describe('ModalDragStrip', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.platform = 'windows';
  });

  it('registers and unregisters the topmost strip and notifies subscribers', () => {
    const listener = vi.fn();
    const unsubscribe = subscribeModalDragStrips(listener);

    const first = render(<ModalDragStrip />);
    const firstEl = first.container.firstChild as HTMLElement;
    expect(getTopmostModalDragStrip()).toBe(firstEl);

    const second = render(<ModalDragStrip />);
    const secondEl = second.container.firstChild as HTMLElement;
    expect(getTopmostModalDragStrip()).toBe(secondEl);

    second.unmount();
    expect(getTopmostModalDragStrip()).toBe(firstEl);

    first.unmount();
    expect(getTopmostModalDragStrip()).toBeNull();
    expect(listener).toHaveBeenCalledTimes(4);
    unsubscribe();
  });

  it('opens the system menu on right-click and stops propagation when configured', () => {
    const backdropClick = vi.fn();
    const { container } = render(
      <div onClick={backdropClick}>
        <ModalDragStrip stopClickPropagation />
      </div>
    );
    const strip = container.querySelector('.modal-drag-strip') as HTMLElement;

    fireEvent.click(strip);
    expect(backdropClick).not.toHaveBeenCalled();

    fireEvent.contextMenu(strip, { screenX: 120, screenY: 12 });
    expect(mocks.showWindowSystemMenu).toHaveBeenCalledWith(120, 12, undefined);
  });

  it('ignores context menu on macOS', () => {
    mocks.platform = 'macos';
    const { container } = render(<ModalDragStrip />);
    const strip = container.querySelector('.modal-drag-strip') as HTMLElement;

    fireEvent.contextMenu(strip, { screenX: 120, screenY: 12 });
    expect(mocks.showWindowSystemMenu).not.toHaveBeenCalled();
  });

  it('tracks shellRef exclusion and routes caption clicks only to the topmost strip', () => {
    const shellRef = createRef<HTMLDivElement>();
    const shellEl = document.createElement('div');
    shellRef.current = shellEl;
    const onClose = vi.fn();

    const modal = render(
      <ModalDragStrip shellRef={shellRef} onBackdropClick={onClose} stopClickPropagation />
    );

    expect(getTopmostModalDragStripEntry()?.excludeElement).toBe(shellEl);
    expect(handleTopmostModalCaptionClick()).toBe(true);
    expect(onClose).toHaveBeenCalledTimes(1);

    // Non-dismissible modal above blocks caption click from falling through.
    const blocking = render(<ModalDragStrip stopClickPropagation />);
    expect(handleTopmostModalCaptionClick()).toBe(false);
    expect(onClose).toHaveBeenCalledTimes(1);

    blocking.unmount();
    modal.unmount();
    expect(handleTopmostModalCaptionClick()).toBe(false);
  });

  it('distinguishes click vs drag and double-click on non-Windows dismissible modals', () => {
    mocks.platform = 'linux';
    const onClose = vi.fn();
    const { container } = render(<ModalDragStrip onBackdropClick={onClose} stopClickPropagation />);
    const strip = container.querySelector('.modal-drag-strip') as HTMLElement;

    // Dismissible non-Windows strip manages drag threshold manually rather than via data-tauri-drag-region.
    expect(strip.hasAttribute('data-tauri-drag-region')).toBe(false);

    // Pure click (movement below threshold) closes the modal without starting window drag.
    fireEvent.mouseDown(strip, { button: 0, detail: 1, clientX: 100, clientY: 16 });
    fireEvent.mouseMove(window, { clientX: 101, clientY: 17 });
    fireEvent.mouseUp(window);
    fireEvent.click(strip);
    expect(mocks.startDragging).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalledTimes(1);

    // Drag past threshold starts window drag and suppresses backdrop close.
    fireEvent.mouseDown(strip, { button: 0, detail: 1, clientX: 100, clientY: 16 });
    fireEvent.mouseMove(window, { clientX: 112, clientY: 16 });
    fireEvent.mouseUp(window);
    fireEvent.click(strip);
    expect(mocks.startDragging).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);

    // Double-click toggles maximize and suppresses backdrop close.
    fireEvent.mouseDown(strip, { button: 0, detail: 2, clientX: 100, clientY: 16 });
    fireEvent.click(strip);
    expect(mocks.toggleMaximize).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
