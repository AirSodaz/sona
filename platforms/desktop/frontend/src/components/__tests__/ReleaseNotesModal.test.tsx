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

const { mockBuildInfo } = vi.hoisted(() => ({
  mockBuildInfo: {
    semver: '0.10.13',
    channel: 'stable' as 'stable' | 'nightly',
    commitSha: '1111111',
    buildNumber: null as string | null,
    displayVersion: '0.10.13',
    isUpdateSupported: true,
  },
}));

vi.mock('../../utils/channel', () => ({
  getAppBuildInfo: () => ({ ...mockBuildInfo }),
  getAppReleaseChannel: () => mockBuildInfo.channel,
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
    mockBuildInfo.semver = '0.10.13';
    mockBuildInfo.channel = 'stable';
    mockBuildInfo.commitSha = '1111111';
    mockBuildInfo.buildNumber = null;
    mockBuildInfo.displayVersion = '0.10.13';
    useAppUpdaterStore.setState({
      status: 'idle',
      isRelaunching: false,
      releaseNotesModal: null,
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

  it('shows skipped nightly banner and opens exact GitHub compare URL', () => {
    mockBuildInfo.channel = 'nightly';
    mockBuildInfo.commitSha = '1111111';
    mockBuildInfo.buildNumber = '42';
    mockBuildInfo.displayVersion = '0.10.13-nightly.42';

    useAppUpdaterStore.setState({
      status: 'available',
      releaseNotesModal: {
        version: '0.10.13-nightly.45',
        body: [
          '<!-- sona-nightly: from=4444444 to=5555555 to_build=45 -->',
          '',
          '### Features',
          '',
          '- **desktop:** nightly build improvements',
          '',
          '**Full Changelog**: https://github.com/AirSodaz/sona/compare/4444444...5555555',
        ].join('\n'),
        date: '2026-12-25T00:00:00Z',
        source: 'update',
      },
    });

    render(<ReleaseNotesModal />);

    expect(screen.queryByText('Nightly')).toBeNull();
    expect(screen.getByRole('note')).toBeDefined();

    fireEvent.click(screen.getByRole('button', { name: 'View full comparison' }));
    expect(openUrlMock).toHaveBeenCalledWith(
      'https://github.com/AirSodaz/sona/compare/1111111...5555555'
    );

    fireEvent.click(screen.getByRole('button', { name: 'Compare changes on GitHub' }));
    expect(openUrlMock).toHaveBeenCalledTimes(2);
  });

  it('resets collapsed Other Changes state when switching to another release version', () => {
    const body = [
      '### Features',
      '',
      '- **desktop:** primary feature',
      '',
      '### Other Changes',
      '',
      '- chore: internal cleanup',
    ].join('\n');

    useAppUpdaterStore.setState({
      status: 'available',
      releaseNotesModal: {
        version: '0.10.14',
        body,
        date: null,
        source: 'update',
      },
    });

    const { rerender } = render(<ReleaseNotesModal />);
    const toggle = screen.getByRole('button', { name: /Other Changes \(1\)/ });
    fireEvent.click(toggle);
    expect(toggle.getAttribute('aria-expanded')).toBe('true');

    useAppUpdaterStore.setState({
      releaseNotesModal: {
        version: '0.10.15',
        body,
        date: null,
        source: 'update',
      },
    });
    rerender(<ReleaseNotesModal />);

    const nextToggle = screen.getByRole('button', { name: /Other Changes \(1\)/ });
    expect(nextToggle.getAttribute('aria-expanded')).toBe('false');
  });
});
