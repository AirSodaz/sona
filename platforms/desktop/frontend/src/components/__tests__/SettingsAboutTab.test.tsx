import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  clearUptodateResetTimer,
  UPTODATE_RESET_DELAY_MS,
  useAppUpdaterStore,
} from '../../stores/appUpdaterStore';
import type * as ChannelModule from '../../utils/channel';
import * as channelUtils from '../../utils/channel';
import { SettingsAboutTab } from '../settings/SettingsAboutTab';

const checkMock = vi.fn();
const runGuardedQuitMock = vi.fn();

const { mockBuildInfo } = vi.hoisted(() => ({
  mockBuildInfo: {
    semver: '0.9.8',
    channel: 'stable' as const,
    commitSha: 'mocksha',
    isDirty: false,
    buildNumber: null,
    buildTimestamp: '2026-10-26T00:00:00Z',
    displayVersion: '0.9.8',
    isUpdateSupported: true,
  },
}));

vi.mock('../../utils/channel', async (importOriginal) => {
  const original = await importOriginal<typeof ChannelModule>();
  return {
    ...original,
    getAppBuildInfo: vi.fn(() => ({ ...mockBuildInfo })),
    getAppReleaseChannel: vi.fn(() => mockBuildInfo.channel),
  };
});

vi.mock('../../services/tauri/network', () => ({
  checkAppUpdateWithNetwork: (...args: unknown[]) => checkMock(...args),
  downloadAndInstallAppUpdate: vi.fn().mockResolvedValue(undefined),
  getNetworkStatus: vi.fn().mockResolvedValue({ isMetered: false, source: 'windows' }),
}));

vi.mock('@tauri-apps/plugin-process', () => ({
  relaunch: vi.fn(),
}));

vi.mock('@tauri-apps/plugin-opener', () => ({
  openUrl: vi.fn(),
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

vi.mock('../../services/quitGuard', () => ({
  runGuardedQuit: (...args: unknown[]) => runGuardedQuitMock(...args),
}));

vi.mock('../../stores/errorDialogStore', () => ({
  useErrorDialogStore: {
    getState: () => ({
      showError: vi.fn(),
    }),
  },
}));

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options?.version ? `${key}:${options.version}` : key,
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
}));

vi.mock('../../i18n', () => ({
  default: {
    t: (key: string, options?: Record<string, unknown>) =>
      options?.version ? `${key}:${options.version}` : key,
  },
}));

function makeUpdate(version: string) {
  return {
    available: true,
    currentVersion: '0.6.0',
    version,
    date: null,
    body: 'Release notes',
    downloadAndInstall: vi.fn().mockResolvedValue(undefined),
  };
}

function resetUpdaterStore() {
  clearUptodateResetTimer();
  useAppUpdaterStore.setState({
    status: 'idle',
    error: null,
    updateInfo: null,
    progress: 0,
    downloadedBytes: 0,
    totalBytes: null,
    isVerifying: false,
    installDeferred: false,
    lastCheckedAt: null,
    lastApplyError: null,
    dismissedVersion: null,
    notificationVisible: false,
    hasAutoCheckedThisSession: false,
    isRelaunching: false,
    releaseNotesModal: null,
  });
}
describe('SettingsAboutTab', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(channelUtils.getAppBuildInfo)
      .mockReset()
      .mockImplementation(() => ({ ...mockBuildInfo }));
    vi.mocked(channelUtils.getAppReleaseChannel)
      .mockReset()
      .mockImplementation(() => mockBuildInfo.channel);
    runGuardedQuitMock.mockReset();
    resetUpdaterStore();
  });
  afterEach(() => {
    clearUptodateResetTimer();
    vi.useRealTimers();
  });

  it('shows up-to-date message on manual check and automatically reverts to check button', async () => {
    vi.useFakeTimers();
    checkMock.mockResolvedValueOnce({
      available: false,
      currentVersion: '0.6.0',
      version: null,
      date: null,
      body: null,
    });

    render(<SettingsAboutTab />);

    expect(screen.getByRole('button', { name: 'settings.about_check_updates' })).toBeDefined();

    await act(async () => {
      screen.getByRole('button', { name: 'settings.about_check_updates' }).click();
      await Promise.resolve();
    });

    expect(screen.getByText('settings.update_not_available')).toBeDefined();
    expect(screen.queryByRole('button', { name: 'settings.about_check_updates' })).toBeNull();

    act(() => {
      vi.advanceTimersByTime(UPTODATE_RESET_DELAY_MS);
    });

    expect(screen.getByRole('button', { name: 'settings.about_check_updates' })).toBeDefined();
    expect(screen.queryByText('settings.update_not_available')).toBeNull();
  });

  it('resets uptodate status back to idle when component unmounts', () => {
    useAppUpdaterStore.setState({ status: 'uptodate' });

    const { unmount } = render(<SettingsAboutTab />);

    expect(useAppUpdaterStore.getState().status).toBe('uptodate');

    unmount();

    expect(useAppUpdaterStore.getState().status).toBe('idle');
  });

  it('renders app title and version badge containing version, divider, and channel', () => {
    const { container } = render(<SettingsAboutTab />);

    expect(screen.getByRole('heading', { level: 2, name: 'Sona' })).toBeDefined();
    const versionBadge = container.querySelector('.about-version-badge');
    expect(versionBadge).not.toBeNull();
    expect(versionBadge?.querySelector('.about-version-text')?.textContent).toMatch(
      /^v\d+\.\d+\.\d+/
    );
    expect(versionBadge?.querySelector('.about-version-divider')?.textContent).toBe('/');
    expect(versionBadge?.querySelector('.about-channel-text')?.textContent).toBe('Stable');
  });

  it('renders bundled notices and upstream links without opening an external file', async () => {
    const { invoke } = await import('@tauri-apps/api/core');
    const { openUrl } = await import('@tauri-apps/plugin-opener');

    render(<SettingsAboutTab />);
    fireEvent.click(screen.getByRole('button', { name: 'settings.about_built_with' }));
    const dialog = screen.getByRole('dialog', { name: 'settings.about_built_with' });
    expect(invoke).not.toHaveBeenCalledWith('open_third_party_notices');
    expect(openUrl).not.toHaveBeenCalled();
    expect(within(dialog).getAllByRole('table')).toHaveLength(5);
    expect(within(dialog).getByText('Bundled desktop binaries and native runtimes')).toBeDefined();
    expect(within(dialog).getByText('Maintenance')).toBeDefined();
    fireEvent.click(within(dialog).getByRole('button', { name: 'sherpa-onnx' }));
    await waitFor(() =>
      expect(openUrl).toHaveBeenCalledWith('https://github.com/k2-fsa/sherpa-onnx')
    );
    expect(useAppUpdaterStore.getState().releaseNotesModal).toBeNull();
  });

  it('opens MIT terms and follows the bundled notices link inside the app', () => {
    render(<SettingsAboutTab />);
    fireEvent.click(screen.getByRole('button', { name: 'settings.about_license' }));
    const license = screen.getByRole('dialog', { name: 'settings.about_license' });
    expect(within(license).getByText(/Permission is hereby granted/)).toBeDefined();
    expect(within(license).getByText(/THE SOFTWARE IS PROVIDED/)).toBeDefined();

    fireEvent.click(within(license).getByRole('button', { name: 'THIRD_PARTY_NOTICES.md' }));
    expect(screen.queryByRole('dialog', { name: 'settings.about_license' })).toBeNull();
    expect(screen.getByRole('dialog', { name: 'settings.about_built_with' })).toBeDefined();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.getByRole('button', { name: 'settings.about_license' })).toBeDefined();
  });

  it('shows the available update after a manual trigger even if the toast was dismissed', async () => {
    useAppUpdaterStore.setState({
      dismissedVersion: '1.2.3',
      notificationVisible: false,
    });
    checkMock.mockResolvedValueOnce(makeUpdate('1.2.3'));

    render(<SettingsAboutTab />);

    await act(async () => {
      screen.getByRole('button', { name: 'settings.about_check_updates' }).click();
      await Promise.resolve();
    });

    await waitFor(() => {
      expect(checkMock).toHaveBeenCalledWith(
        expect.objectContaining({
          githubMirror: 'auto',
        })
      );
      screen.getByText('settings.update_available:1.2.3');
    });

    expect(useAppUpdaterStore.getState().notificationVisible).toBe(true);
    expect(useAppUpdaterStore.getState().dismissedVersion).toBeNull();
    expect(useAppUpdaterStore.getState().status).toBe('available');
  });

  it('hides inline release summary on the update card and opens ReleaseNotesModal on click', () => {
    useAppUpdaterStore.setState({
      status: 'available',
      updateInfo: {
        version: '1.2.4',
        currentVersion: '0.9.8',
        date: '2026-12-24T00:00:00Z',
        body: '### Features\n\n- **desktop:** streaming updates\n- **android:** speaker review',
      },
      notificationVisible: true,
    });

    render(<SettingsAboutTab />);

    expect(screen.queryByText('desktop: streaming updates')).toBeNull();
    expect(screen.queryByText('android: speaker review')).toBeNull();
    screen.getByRole('button', { name: 'settings.update_release_notes_btn' }).click();

    expect(useAppUpdaterStore.getState().releaseNotesModal).toEqual({
      version: '1.2.4',
      body: '### Features\n\n- **desktop:** streaming updates\n- **android:** speaker review',
      date: '2026-12-24T00:00:00Z',
      source: 'update',
    });
  });

  it('uses distinct idle card title and warning icon when previous apply failed', () => {
    const { rerender, container } = render(<SettingsAboutTab />);

    expect(screen.getByText('settings.update_card_title')).toBeDefined();
    expect(screen.getByRole('button', { name: 'settings.about_check_updates' })).toBeDefined();

    useAppUpdaterStore.setState({
      status: 'downloaded',
      lastApplyError: 'Disk full',
      updateInfo: {
        version: '1.2.5',
        currentVersion: '0.9.8',
        date: null,
        body: null,
      },
    });
    rerender(<SettingsAboutTab />);

    expect(container.querySelector('.about-update-card.is-warning')).not.toBeNull();
    expect(container.querySelector('.about-card-icon.is-warning')).not.toBeNull();
  });

  it('does not duplicate title text as subtitle during verifying and installing states', () => {
    useAppUpdaterStore.setState({
      status: 'downloading',
      isVerifying: true,
      updateInfo: makeUpdate('1.2.5'),
    });
    const { rerender, container } = render(<SettingsAboutTab />);
    expect(screen.getAllByText('settings.update_verifying')).toHaveLength(1);
    expect(container.querySelector('.about-update-progress-text')).toBeNull();

    useAppUpdaterStore.setState({
      status: 'installing',
      isVerifying: false,
      updateInfo: makeUpdate('1.2.5'),
    });
    rerender(<SettingsAboutTab />);
    expect(screen.getAllByText('settings.update_installing')).toHaveLength(1);
    expect(container.querySelector('.about-update-progress-text')).toBeNull();
  });

  it('displays disabled update message and no check button when on dev channel', () => {
    vi.mocked(channelUtils.getAppBuildInfo).mockReturnValueOnce({
      semver: '0.9.8',
      channel: 'dev',
      commitSha: '3f2a1b0',
      isDirty: true,
      buildNumber: null,
      buildTimestamp: '2026-10-26T00:00:00Z',
      displayVersion: '0.9.8+dev.3f2a1b0.dirty',
      isUpdateSupported: false,
    });
    vi.mocked(channelUtils.getAppReleaseChannel).mockReturnValueOnce('dev');

    const { container } = render(<SettingsAboutTab />);
    expect(screen.queryByRole('button', { name: 'settings.about_check_updates' })).toBeNull();
    expect(screen.getByText('settings.update_disabled_for_channel')).toBeDefined();
    expect(container.querySelector('.about-version-badge.channel-dev')).not.toBeNull();
    expect(container.querySelector('.about-version-text')?.textContent).toBe(
      'v0.9.8+dev.3f2a1b0.dirty'
    );
  });

  it('renders accessible download progress, byte counters, Cancel button, and disables relaunch while relaunching', () => {
    useAppUpdaterStore.setState({
      status: 'downloading',
      progress: 42,
      downloadedBytes: 42 * 1024 * 1024,
      totalBytes: 100 * 1024 * 1024,
      isVerifying: false,
      updateInfo: makeUpdate('1.2.5'),
    });

    const { rerender } = render(<SettingsAboutTab />);
    const progressbar = screen.getByRole('progressbar', { name: 'settings.update_downloading' });
    expect(progressbar.getAttribute('aria-valuenow')).toBe('42');
    expect(screen.getByText('42.0 MB / 100.0 MB (42%)')).toBeDefined();
    expect(screen.getByRole('button', { name: 'common.cancel' })).toBeDefined();

    useAppUpdaterStore.setState({
      status: 'downloaded',
      isRelaunching: true,
      updateInfo: makeUpdate('1.2.5'),
    });
    rerender(<SettingsAboutTab />);
    const relaunchBtn = screen.getByRole('button', {
      name: 'settings.update_btn_relaunch',
    }) as HTMLButtonElement;
    const checkBtn = screen.getByRole('button', {
      name: 'settings.about_check_updates',
    }) as HTMLButtonElement;
    expect(relaunchBtn.disabled).toBe(true);
    expect(checkBtn.disabled).toBe(true);
  });

  it('allows manually re-checking for newer updates while a staged update is downloaded', async () => {
    useAppUpdaterStore.setState({
      status: 'downloaded',
      installDeferred: true,
      updateInfo: makeUpdate('1.2.5'),
    });
    checkMock.mockResolvedValueOnce({
      available: true,
      currentVersion: '0.9.8',
      version: '1.2.6',
      date: null,
      body: 'Hotfix release',
      alreadyStaged: false,
      lastApplyError: null,
    });

    render(<SettingsAboutTab />);

    await act(async () => {
      screen.getByRole('button', { name: 'settings.about_check_updates' }).click();
      await Promise.resolve();
    });

    await waitFor(() => {
      expect(checkMock).toHaveBeenCalledTimes(1);
      expect(useAppUpdaterStore.getState().status).toBe('available');
      expect(useAppUpdaterStore.getState().updateInfo?.version).toBe('1.2.6');
    });
  });
});
