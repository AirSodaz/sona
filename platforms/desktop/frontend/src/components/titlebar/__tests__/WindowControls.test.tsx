import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { EMPTY_TITLEBAR_HIT_REGIONS } from '../../../hooks/useTitlebarHitRegions';

const mocks = vi.hoisted(() => ({
  minimize: vi.fn().mockResolvedValue(undefined),
  toggleMaximize: vi.fn().mockResolvedValue(undefined),
  close: vi.fn().mockResolvedValue(undefined),
  setTitlebarHitRegions: vi.fn().mockResolvedValue(undefined),
  showWindowSystemMenu: vi.fn().mockResolvedValue(undefined),
}));

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: { defaultValue?: string }) => options?.defaultValue ?? key,
  }),
}));

vi.mock('../../../services/tauri/app', () => ({
  setTitlebarHitRegions: mocks.setTitlebarHitRegions,
  showWindowSystemMenu: mocks.showWindowSystemMenu,
}));

vi.mock('../../../services/tauri/platform/windows', () => ({
  getCurrentWindow: () => ({
    minimize: mocks.minimize,
    toggleMaximize: mocks.toggleMaximize,
    close: mocks.close,
  }),
}));

import { WindowControls } from '../WindowControls';

describe('WindowControls', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('renders nothing on macOS', () => {
    const { container } = render(
      <WindowControls
        platform="macos"
        isMaximized={false}
        maximizeHovered={false}
        maximizePressed={false}
      />
    );
    expect(container.firstChild).toBeNull();
    expect(mocks.setTitlebarHitRegions).not.toHaveBeenCalled();
  });

  it('renders controls on Windows with native hover/pressed states and hit-region reporting', () => {
    const { unmount } = render(
      <WindowControls
        platform="windows"
        isMaximized={false}
        minimizeHovered={true}
        minimizePressed={false}
        maximizeHovered={false}
        maximizePressed={false}
        closeHovered={false}
        closePressed={true}
      />
    );

    const minimizeBtn = screen.getByRole('button', { name: 'Minimize' });
    const maximizeBtn = screen.getByRole('button', { name: 'Maximize' });
    const closeBtn = screen.getByRole('button', { name: 'Close' });

    expect(minimizeBtn.classList.contains('is-hovered')).toBe(true);
    expect(maximizeBtn.classList.contains('is-hovered')).toBe(false);
    expect(closeBtn.classList.contains('is-pressed')).toBe(true);
    expect(minimizeBtn.getAttribute('title')).toBeNull();
    expect(maximizeBtn.getAttribute('title')).toBeNull();
    expect(closeBtn.getAttribute('title')).toBeNull();
    expect(mocks.setTitlebarHitRegions).toHaveBeenCalled();

    fireEvent.click(minimizeBtn);
    fireEvent.click(maximizeBtn);
    fireEvent.click(closeBtn);

    expect(mocks.minimize).toHaveBeenCalledTimes(1);
    expect(mocks.toggleMaximize).toHaveBeenCalledTimes(1);
    expect(mocks.close).toHaveBeenCalledTimes(1);

    fireEvent.contextMenu(maximizeBtn, { screenX: 100, screenY: 20 });
    expect(mocks.showWindowSystemMenu).toHaveBeenCalledWith(100, 20, undefined);

    unmount();
    expect(mocks.setTitlebarHitRegions).toHaveBeenLastCalledWith(EMPTY_TITLEBAR_HIT_REGIONS);
  });

  it('shows Restore label when maximized and opens localized system menu on Linux', () => {
    render(
      <WindowControls
        platform="linux"
        isMaximized={true}
        maximizeHovered={false}
        maximizePressed={false}
      />
    );

    const minimizeBtn = screen.getByRole('button', { name: 'Minimize' });
    const restoreBtn = screen.getByRole('button', { name: 'Restore' });
    const closeBtn = screen.getByRole('button', { name: 'Close' });
    expect(restoreBtn).toBeTruthy();
    expect(minimizeBtn.getAttribute('title')).toBe('Minimize');
    expect(restoreBtn.getAttribute('title')).toBe('Restore');
    expect(closeBtn.getAttribute('title')).toBe('Close');
    expect(mocks.setTitlebarHitRegions).not.toHaveBeenCalled();

    fireEvent.contextMenu(restoreBtn, { screenX: 50, screenY: 10 });
    expect(mocks.showWindowSystemMenu).toHaveBeenCalledWith(50, 10, {
      restore: 'Restore',
      maximize: 'Maximize',
      minimize: 'Minimize',
      alwaysOnTop: 'Always on Top',
      close: 'Close',
    });
  });

  it('clears Windows hit regions when fullscreen', () => {
    render(
      <WindowControls
        platform="windows"
        isMaximized={false}
        isFullscreen={true}
        maximizeHovered={false}
        maximizePressed={false}
      />
    );

    expect(mocks.setTitlebarHitRegions).toHaveBeenCalledWith(EMPTY_TITLEBAR_HIT_REGIONS);
  });
});
