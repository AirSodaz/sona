import { fireEvent, render } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  showWindowSystemMenu: vi.fn().mockResolvedValue(undefined),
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

import {
  getTopmostModalDragStrip,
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
});
