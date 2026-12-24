import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { useAppUpdaterStore } from '../../stores/appUpdaterStore';
import { ReleaseNotesModal } from '../ReleaseNotesModal';

const openUrlMock = vi.fn();
const installUpdateMock = vi.fn();
const relaunchToUpdateMock = vi.fn();

vi.mock('../../services/tauri/platform/opener', () => ({
  openUrl: (...args: unknown[]) => openUrlMock(...args),
}));

vi.mock('../../utils/channel', () => ({
  getAppBuildInfo: () => ({
    semver: '0.10.13',
    channel: 'stable',
    displayVersion: '0.10.13',
    isUpdateSupported: true,
  }),
  getAppReleaseChannel: () => 'stable',
  formatChannelBadgeLabel: (channel: string) => (channel === 'nightly' ? 'Nightly' : 'Stable'),
}));

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) => {
      if (key === 'settings.update_whats_new_title') return `Updated to v${options?.version}`;
      if (key === 'settings.update_release_notes_modal_title')
        return `Release notes — v${options?.version}`;
      if (key === 'settings.update_whats_new_dismiss') return 'Got it';
      if (key === 'settings.update_view_release') return 'View release on GitHub';
      if (key === 'settings.update_btn_install') return 'Install Update';
      if (key === 'settings.update_btn_relaunch') return 'Relaunch';
      return (options?.defaultValue as string) ?? key;
    },
    i18n: { language: 'en' },
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
}));

describe('ReleaseNotesModal', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    window.localStorage.clear();
    openUrlMock.mockResolvedValue(undefined);
    useAppUpdaterStore.setState({
      status: 'idle',
      releaseNotesModal: null,
      whatsNewVisible: false,
      installUpdate: installUpdateMock,
      relaunchToUpdate: relaunchToUpdateMock,
    });
  });

  it('persists dismissed version when closing a whats-new modal', () => {
    useAppUpdaterStore.setState({
      releaseNotesModal: {
        version: '0.10.13',
        body: '### Features\n\n- **desktop:** new release notes modal',
        date: '2026-12-24T00:00:00Z',
        source: 'whats-new',
      },
    });

    render(<ReleaseNotesModal />);

    expect(screen.getByText('Updated to v0.10.13')).toBeDefined();
    expect(screen.getByText('desktop:')).toBeDefined();

    fireEvent.click(screen.getByRole('button', { name: 'Got it' }));

    expect(useAppUpdaterStore.getState().releaseNotesModal).toBeNull();
    expect(useAppUpdaterStore.getState().whatsNewVisible).toBe(false);
    expect(window.localStorage.getItem('sona_updater_whats_new_dismissed')).toBe('0.10.13');
  });

  it('triggers installUpdate from an available update modal and opens GitHub release page', () => {
    useAppUpdaterStore.setState({
      status: 'available',
      releaseNotesModal: {
        version: '0.10.14',
        body: '### Fixes\n\n- **core:** fix edge case',
        date: null,
        source: 'update',
      },
    });

    render(<ReleaseNotesModal />);

    expect(screen.getByText('Release notes — v0.10.14')).toBeDefined();

    fireEvent.click(screen.getByRole('button', { name: 'View release on GitHub' }));
    expect(openUrlMock).toHaveBeenCalledWith(
      'https://github.com/AirSodaz/sona/releases/tag/v0.10.14'
    );

    fireEvent.click(screen.getByRole('button', { name: 'Install Update' }));
    expect(useAppUpdaterStore.getState().releaseNotesModal).toBeNull();
    expect(installUpdateMock).toHaveBeenCalledTimes(1);
  });
});
