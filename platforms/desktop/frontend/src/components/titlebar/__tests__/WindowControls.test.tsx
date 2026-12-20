import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  minimize: vi.fn().mockResolvedValue(undefined),
  toggleMaximize: vi.fn().mockResolvedValue(undefined),
  close: vi.fn().mockResolvedValue(undefined),
  setTitlebarHitRegions: vi.fn().mockResolvedValue(undefined),
}));

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: { defaultValue?: string }) => options?.defaultValue ?? key,
  }),
}));

vi.mock('../../../services/tauri/app', () => ({
  setTitlebarHitRegions: mocks.setTitlebarHitRegions,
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

  it('renders controls on Windows and wires actions + maximize hit rect reporting', () => {
    const { unmount } = render(
      <WindowControls
        platform="windows"
        isMaximized={false}
        maximizeHovered={true}
        maximizePressed={false}
      />
    );

    const minimizeBtn = screen.getByRole('button', { name: 'Minimize' });
    const maximizeBtn = screen.getByRole('button', { name: 'Maximize' });
    const closeBtn = screen.getByRole('button', { name: 'Close' });

    expect(maximizeBtn.classList.contains('is-hovered')).toBe(true);
    expect(maximizeBtn.classList.contains('is-pressed')).toBe(false);
    expect(mocks.setTitlebarHitRegions).toHaveBeenCalled();

    fireEvent.click(minimizeBtn);
    fireEvent.click(maximizeBtn);
    fireEvent.click(closeBtn);

    expect(mocks.minimize).toHaveBeenCalledTimes(1);
    expect(mocks.toggleMaximize).toHaveBeenCalledTimes(1);
    expect(mocks.close).toHaveBeenCalledTimes(1);

    unmount();
    expect(mocks.setTitlebarHitRegions).toHaveBeenLastCalledWith(null);
  });

  it('shows Restore label when maximized and does not report Windows hit rects on Linux', () => {
    render(
      <WindowControls
        platform="linux"
        isMaximized={true}
        maximizeHovered={false}
        maximizePressed={false}
      />
    );

    expect(screen.getByRole('button', { name: 'Restore' })).toBeTruthy();
    expect(mocks.setTitlebarHitRegions).not.toHaveBeenCalled();
  });
});
