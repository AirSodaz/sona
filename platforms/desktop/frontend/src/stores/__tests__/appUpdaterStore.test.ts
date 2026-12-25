import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  clearUptodateResetTimer,
  openLatestReleasePage,
  UPTODATE_RESET_DELAY_MS,
  useAppUpdaterStore,
} from '../appUpdaterStore';

const checkMock = vi.fn();
const downloadAndInstallAppUpdateMock = vi.fn();
const cancelAppUpdateDownloadMock = vi.fn();
const getPendingAppUpdateMock = vi.fn();
const applyPendingAppUpdateMock = vi.fn();
const relaunchMock = vi.fn();
const openUrlMock = vi.fn();
const showErrorMock = vi.fn();
const runGuardedQuitMock = vi.fn();
const getAppReleaseChannelMock = vi.fn(() => 'stable');
const getAppBuildInfoMock = vi.fn(() => ({
  semver: '0.10.13',
  channel: 'stable',
  commitSha: 'abc',
  isDirty: false,
  buildNumber: null as string | null,
  buildTimestamp: '2026-12-24T00:00:00Z',
  displayVersion: '0.10.13',
  isUpdateSupported: true,
}));

vi.mock('../../utils/channel', () => ({
  getAppBuildInfo: () => getAppBuildInfoMock(),
  getAppReleaseChannel: () => getAppReleaseChannelMock(),
  isUpdateSupported: (ch: string) => ch === 'stable' || ch === 'nightly',
}));

vi.mock('../../services/tauri/network', () => ({
  checkAppUpdateWithNetwork: (...args: unknown[]) => checkMock(...args),
  downloadAndInstallAppUpdate: (...args: unknown[]) => downloadAndInstallAppUpdateMock(...args),
  cancelAppUpdateDownload: (...args: unknown[]) => cancelAppUpdateDownloadMock(...args),
  getPendingAppUpdate: (...args: unknown[]) => getPendingAppUpdateMock(...args),
  applyPendingAppUpdate: (...args: unknown[]) => applyPendingAppUpdateMock(...args),
  getNetworkStatus: vi.fn().mockResolvedValue({ isMetered: false, source: 'windows' }),
}));

vi.mock('@tauri-apps/plugin-process', () => ({
  relaunch: (...args: unknown[]) => relaunchMock(...args),
}));

vi.mock('@tauri-apps/plugin-opener', () => ({
  openUrl: (...args: unknown[]) => openUrlMock(...args),
}));

vi.mock('../../services/quitGuard', () => ({
  runGuardedQuit: (...args: unknown[]) => runGuardedQuitMock(...args),
}));

vi.mock('../../i18n', () => ({
  default: {
    t: (key: string) => key,
  },
}));

vi.mock('../errorDialogStore', () => ({
  useErrorDialogStore: {
    getState: () => ({
      showError: showErrorMock,
    }),
  },
}));

function makeUpdate(version: string, overrides: Record<string, unknown> = {}) {
  return {
    available: true,
    currentVersion: '0.6.0',
    version,
    date: null,
    body: 'Release notes',
    downloadAndInstall: vi.fn().mockResolvedValue({ installDeferred: false, cancelled: false }),
    ...overrides,
  };
}

function ensureWindowStorage(): Storage {
  if (typeof globalThis.window === 'undefined') {
    const store = new Map<string, string>();
    const storage: Storage = {
      get length() {
        return store.size;
      },
      clear: () => store.clear(),
      getItem: (key: string) => store.get(key) ?? null,
      key: (index: number) => Array.from(store.keys())[index] ?? null,
      removeItem: (key: string) => {
        store.delete(key);
      },
      setItem: (key: string, value: string) => {
        store.set(key, String(value));
      },
    };
    Object.defineProperty(globalThis, 'window', {
      value: { localStorage: storage },
      configurable: true,
    });
    return storage;
  }
  return globalThis.window.localStorage;
}

function resetUpdaterStore() {
  clearUptodateResetTimer();
  ensureWindowStorage().clear();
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

describe('appUpdaterStore', () => {
  beforeEach(async () => {
    vi.resetAllMocks();
    vi.restoreAllMocks();
    resetUpdaterStore();
    const { getNetworkStatus } = await import('../../services/tauri/network');
    vi.mocked(getNetworkStatus).mockResolvedValue({ isMetered: false, source: 'windows' });
    downloadAndInstallAppUpdateMock.mockResolvedValue({
      installDeferred: false,
      cancelled: false,
    });
    cancelAppUpdateDownloadMock.mockResolvedValue(true);
    getPendingAppUpdateMock.mockResolvedValue(null);
    applyPendingAppUpdateMock.mockResolvedValue(undefined);
    const { useConfigStore } = await import('../configStore');
    useConfigStore.setState((state) => ({
      config: { ...state.config, autoDownloadUpdates: false, meteredDownloadPolicy: 'ask' },
    }));
    runGuardedQuitMock.mockImplementation(async (onExit: () => Promise<void>) => {
      await onExit();
      return true;
    });
    getAppReleaseChannelMock.mockReturnValue('stable');
    getAppBuildInfoMock.mockReturnValue({
      semver: '0.10.13',
      channel: 'stable',
      commitSha: 'abc',
      isDirty: false,
      buildNumber: null,
      buildTimestamp: '2026-12-24T00:00:00Z',
      displayVersion: '0.10.13',
      isUpdateSupported: true,
    });
  });
  afterEach(() => {
    clearUptodateResetTimer();
    vi.useRealTimers();
  });

  it('keeps status idle when automatic update check finds no new version', async () => {
    checkMock.mockResolvedValueOnce({
      available: false,
      currentVersion: '0.6.0',
      version: null,
      date: null,
      body: null,
    });

    await useAppUpdaterStore.getState().checkUpdate(false);

    expect(useAppUpdaterStore.getState().status).toBe('idle');
    expect(useAppUpdaterStore.getState().hasAutoCheckedThisSession).toBe(true);
    expect(useAppUpdaterStore.getState().lastCheckedAt).not.toBeNull();
  });

  it('sets status to uptodate on manual update check finding no new version, and auto-resets to idle after delay', async () => {
    vi.useFakeTimers();
    checkMock.mockResolvedValueOnce({
      available: false,
      currentVersion: '0.6.0',
      version: null,
      date: null,
      body: null,
    });

    await useAppUpdaterStore.getState().checkUpdate(true);

    expect(useAppUpdaterStore.getState().status).toBe('uptodate');

    vi.advanceTimersByTime(UPTODATE_RESET_DELAY_MS);

    expect(useAppUpdaterStore.getState().status).toBe('idle');
  });

  it('resets uptodate status to idle immediately via resetStatus', async () => {
    useAppUpdaterStore.setState({ status: 'uptodate' });

    useAppUpdaterStore.getState().resetStatus();

    expect(useAppUpdaterStore.getState().status).toBe('idle');
  });

  it('shows the notification after an automatic update check finds a new version', async () => {
    checkMock.mockResolvedValueOnce(makeUpdate('1.2.3'));

    await useAppUpdaterStore.getState().checkUpdate(false);

    expect(useAppUpdaterStore.getState().status).toBe('available');
    expect(useAppUpdaterStore.getState().notificationVisible).toBe(true);
    expect(useAppUpdaterStore.getState().hasAutoCheckedThisSession).toBe(true);
  });

  it('allows periodic repeat auto-check when allowRepeat is true', async () => {
    checkMock.mockResolvedValueOnce(makeUpdate('1.2.3'));
    await useAppUpdaterStore.getState().checkUpdate(false);

    checkMock.mockResolvedValueOnce(makeUpdate('1.2.4'));
    await useAppUpdaterStore.getState().checkUpdate(false, { allowRepeat: true });

    expect(checkMock).toHaveBeenCalledTimes(2);
    expect(useAppUpdaterStore.getState().updateInfo?.version).toBe('1.2.4');
  });

  it('does not reopen the toast for the same version after it was dismissed in this session', async () => {
    checkMock.mockResolvedValueOnce(makeUpdate('1.2.3'));

    await useAppUpdaterStore.getState().checkUpdate(false);
    useAppUpdaterStore.getState().dismissNotification();

    checkMock.mockResolvedValueOnce(makeUpdate('1.2.3'));
    useAppUpdaterStore.setState({ hasAutoCheckedThisSession: false });

    await useAppUpdaterStore.getState().checkUpdate(false);

    expect(useAppUpdaterStore.getState().dismissedVersion).toBe('1.2.3');
    expect(useAppUpdaterStore.getState().notificationVisible).toBe(false);
    expect(useAppUpdaterStore.getState().status).toBe('available');
  });

  it('shows notification again when manual check finds an update even if previously dismissed', async () => {
    checkMock.mockResolvedValueOnce(makeUpdate('1.2.3'));

    await useAppUpdaterStore.getState().checkUpdate(false);
    useAppUpdaterStore.getState().dismissNotification();

    checkMock.mockResolvedValueOnce(makeUpdate('1.2.3'));

    await useAppUpdaterStore.getState().checkUpdate(true);

    expect(useAppUpdaterStore.getState().status).toBe('available');
    expect(useAppUpdaterStore.getState().notificationVisible).toBe(true);
    expect(useAppUpdaterStore.getState().dismissedVersion).toBeNull();
    expect(useAppUpdaterStore.getState().updateInfo?.version).toBe('1.2.3');
  });

  it('shows notification when manual installUpdate starts after dismissal', async () => {
    const downloadAndInstall = vi
      .fn()
      .mockResolvedValue({ installDeferred: true, cancelled: false });
    useAppUpdaterStore.setState({
      status: 'available',
      updateInfo: makeUpdate('1.2.3', { downloadAndInstall }) as any,
      dismissedVersion: '1.2.3',
      notificationVisible: false,
    });

    await useAppUpdaterStore.getState().installUpdate();

    expect(useAppUpdaterStore.getState().notificationVisible).toBe(true);
    expect(useAppUpdaterStore.getState().dismissedVersion).toBeNull();
    expect(useAppUpdaterStore.getState().status).toBe('downloaded');
    expect(useAppUpdaterStore.getState().installDeferred).toBe(true);
  });

  it('tracks cumulative byte progress, verifying state, and handles cancellation', async () => {
    const snapshots: Array<{
      downloadedBytes: number;
      totalBytes: number | null;
      progress: number;
      isVerifying: boolean;
    }> = [];
    const downloadAndInstall = vi.fn(async (cb: (event: any) => void) => {
      cb({ event: 'Started', data: { contentLength: 200 } });
      cb({ event: 'Progress', data: { downloadedBytes: 100, totalBytes: 200 } });
      snapshots.push({
        downloadedBytes: useAppUpdaterStore.getState().downloadedBytes,
        totalBytes: useAppUpdaterStore.getState().totalBytes,
        progress: useAppUpdaterStore.getState().progress,
        isVerifying: useAppUpdaterStore.getState().isVerifying,
      });
      cb({ event: 'Verifying' });
      snapshots.push({
        downloadedBytes: useAppUpdaterStore.getState().downloadedBytes,
        totalBytes: useAppUpdaterStore.getState().totalBytes,
        progress: useAppUpdaterStore.getState().progress,
        isVerifying: useAppUpdaterStore.getState().isVerifying,
      });
      return { installDeferred: true, cancelled: true };
    });

    useAppUpdaterStore.setState({
      status: 'available',
      updateInfo: makeUpdate('1.2.3', { downloadAndInstall }) as any,
      notificationVisible: true,
    });

    await useAppUpdaterStore.getState().installUpdate();

    expect(snapshots).toEqual([
      { downloadedBytes: 100, totalBytes: 200, progress: 50, isVerifying: false },
      { downloadedBytes: 100, totalBytes: 200, progress: 50, isVerifying: true },
    ]);
    expect(useAppUpdaterStore.getState().status).toBe('available');
    expect(useAppUpdaterStore.getState().progress).toBe(0);
    expect(showErrorMock).not.toHaveBeenCalled();
  });

  it('cancels an active download cleanly via cancelDownload', async () => {
    cancelAppUpdateDownloadMock.mockResolvedValueOnce(true);
    useAppUpdaterStore.setState({
      status: 'downloading',
      progress: 40,
      downloadedBytes: 40,
      totalBytes: 100,
      updateInfo: makeUpdate('1.2.3') as any,
      notificationVisible: true,
    });

    await useAppUpdaterStore.getState().cancelDownload();

    expect(cancelAppUpdateDownloadMock).toHaveBeenCalledTimes(1);
    expect(useAppUpdaterStore.getState().status).toBe('available');
    expect(useAppUpdaterStore.getState().progress).toBe(0);
    expect(useAppUpdaterStore.getState().downloadedBytes).toBe(0);
  });

  it('does not roll back state when cancelDownload returns false after entering verifying/staging', async () => {
    cancelAppUpdateDownloadMock.mockResolvedValueOnce(false);
    useAppUpdaterStore.setState({
      status: 'downloading',
      progress: 100,
      downloadedBytes: 100,
      totalBytes: 100,
      isVerifying: false,
      updateInfo: makeUpdate('1.2.3') as any,
      notificationVisible: true,
    });

    await useAppUpdaterStore.getState().cancelDownload();

    expect(cancelAppUpdateDownloadMock).toHaveBeenCalledTimes(1);
    expect(useAppUpdaterStore.getState().status).toBe('downloading');
    expect(useAppUpdaterStore.getState().progress).toBe(100);
  });

  it('ignores cancelDownload when already in verifying state', async () => {
    useAppUpdaterStore.setState({
      status: 'downloading',
      progress: 100,
      isVerifying: true,
      updateInfo: makeUpdate('1.2.3') as any,
      notificationVisible: true,
    });

    await useAppUpdaterStore.getState().cancelDownload();

    expect(cancelAppUpdateDownloadMock).not.toHaveBeenCalled();
    expect(useAppUpdaterStore.getState().status).toBe('downloading');
  });

  it('prevents concurrent relaunchToUpdate calls and preserves lastApplyError if quit dialog is cancelled', async () => {
    // 1. User cancels quit dialog: lastApplyError must remain visible.
    runGuardedQuitMock.mockImplementationOnce(async () => undefined);
    useAppUpdaterStore.setState({
      status: 'downloaded',
      installDeferred: true,
      lastApplyError: 'Previous error',
      updateInfo: makeUpdate('1.2.3') as any,
    });

    await useAppUpdaterStore.getState().relaunchToUpdate();
    expect(useAppUpdaterStore.getState().lastApplyError).toBe('Previous error');
    expect(applyPendingAppUpdateMock).not.toHaveBeenCalled();

    // 2. Concurrent clicks: only the first runs applyPendingAppUpdate + relaunch.
    let releaseApply: (() => void) | undefined;
    applyPendingAppUpdateMock.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          releaseApply = resolve;
        })
    );
    runGuardedQuitMock.mockImplementationOnce(async (action: () => Promise<void>) => {
      await action();
    });

    const first = useAppUpdaterStore.getState().relaunchToUpdate();
    const second = useAppUpdaterStore.getState().relaunchToUpdate();
    expect(useAppUpdaterStore.getState().isRelaunching).toBe(true);
    await Promise.resolve();
    releaseApply?.();
    await Promise.all([first, second]);

    expect(applyPendingAppUpdateMock).toHaveBeenCalledTimes(1);
    expect(relaunchMock).toHaveBeenCalledTimes(1);
    expect(useAppUpdaterStore.getState().isRelaunching).toBe(false);
    expect(useAppUpdaterStore.getState().lastApplyError).toBeNull();
  });

  it('restores staged pending update and lastApplyError on hydratePendingAndWhatsNew', async () => {
    getPendingAppUpdateMock.mockResolvedValueOnce({
      version: '0.10.14',
      currentVersion: '0.10.13',
      date: '2026-12-24T00:00:00Z',
      body: 'Bug fixes',
      installDeferred: true,
      lastApplyError: 'ShellExecute failed',
    });

    await useAppUpdaterStore.getState().hydratePendingAndWhatsNew();

    const state = useAppUpdaterStore.getState();
    expect(state.status).toBe('downloaded');
    expect(state.installDeferred).toBe(true);
    expect(state.lastApplyError).toBe('ShellExecute failed');
    expect(state.updateInfo?.version).toBe('0.10.14');
    expect(state.notificationVisible).toBe(true);
  });

  it('auto-opens Release Notes modal once after upgrading with real notes and keeps Notification Center clear', async () => {
    window.localStorage.setItem('sona_updater_last_seen_version', '0.10.12');
    window.localStorage.setItem(
      'sona_updater_pending_notes',
      JSON.stringify({
        version: '0.10.13',
        body: '### Features\n\n- **desktop:** add release notes modal',
        date: '2026-12-24T00:00:00Z',
      })
    );

    await useAppUpdaterStore.getState().hydratePendingAndWhatsNew();

    const state = useAppUpdaterStore.getState();
    expect(state.releaseNotesModal).toEqual({
      version: '0.10.13',
      body: '### Features\n\n- **desktop:** add release notes modal',
      date: '2026-12-24T00:00:00Z',
      source: 'whats-new',
    });

    useAppUpdaterStore.getState().closeReleaseNotesModal();
    expect(useAppUpdaterStore.getState().releaseNotesModal).toBeNull();
    expect(window.localStorage.getItem('sona_updater_whats_new_dismissed')).toBe('0.10.13');
  });

  it('skips post-upgrade popup when cached release notes are placeholders or empty', async () => {
    window.localStorage.setItem('sona_updater_last_seen_version', '0.10.12');
    window.localStorage.setItem(
      'sona_updater_pending_notes',
      JSON.stringify({
        version: '0.10.13',
        body: 'See release page for details',
        date: '2026-12-24T00:00:00Z',
      })
    );

    await useAppUpdaterStore.getState().hydratePendingAndWhatsNew();

    expect(useAppUpdaterStore.getState().releaseNotesModal).toBeNull();
    expect(window.localStorage.getItem('sona_updater_whats_new_dismissed')).toBe('0.10.13');
  });

  it('triggers whats-new for same-base-version nightly upgrades and preserves compare metadata', async () => {
    getAppReleaseChannelMock.mockReturnValue('nightly');
    getAppBuildInfoMock.mockReturnValue({
      semver: '0.10.13',
      channel: 'nightly',
      commitSha: '5555555',
      isDirty: false,
      buildNumber: '45',
      buildTimestamp: '2026-12-25T00:00:00Z',
      displayVersion: '0.10.13-nightly.45',
      isUpdateSupported: true,
    });

    const rawNightlyNotes = [
      '<!-- sona-nightly: from=4444444 to=5555555 to_build=45 -->',
      '',
      '### Features',
      '',
      '- **desktop:** nightly build improvement',
      '',
      '**Full Changelog**: https://github.com/AirSodaz/sona/compare/4444444...5555555',
    ].join('\n');

    window.localStorage.setItem('sona_updater_last_seen_version', '0.10.13-nightly.42');
    window.localStorage.setItem('sona_updater_last_seen_commit', '1111111');
    window.localStorage.setItem(
      'sona_updater_pending_notes',
      JSON.stringify({
        version: '0.10.13-nightly.45',
        body: rawNightlyNotes,
        date: '2026-12-25T00:00:00Z',
      })
    );

    await useAppUpdaterStore.getState().hydratePendingAndWhatsNew();

    expect(useAppUpdaterStore.getState().releaseNotesModal).toEqual({
      version: '0.10.13-nightly.45',
      body: rawNightlyNotes,
      date: '2026-12-25T00:00:00Z',
      source: 'whats-new',
      fromCommitSha: '1111111',
      fromBuildNumber: '42',
    });
    expect(window.localStorage.getItem('sona_updater_last_seen_version')).toBe(
      '0.10.13-nightly.45'
    );
    expect(window.localStorage.getItem('sona_updater_last_seen_commit')).toBe('5555555');
  });

  it('preserves downloaded state when manual check returns the same already-downloaded version', async () => {
    useAppUpdaterStore.setState({
      status: 'downloaded',
      progress: 100,
      installDeferred: true,
      updateInfo: makeUpdate('1.2.3') as any,
      dismissedVersion: '1.2.3',
      notificationVisible: false,
    });
    checkMock.mockResolvedValueOnce(makeUpdate('1.2.3'));

    await useAppUpdaterStore.getState().checkUpdate(true);

    expect(useAppUpdaterStore.getState().status).toBe('downloaded');
    expect(useAppUpdaterStore.getState().progress).toBe(100);
    expect(useAppUpdaterStore.getState().installDeferred).toBe(true);
    expect(useAppUpdaterStore.getState().notificationVisible).toBe(true);
  });

  it('automatically downloads updates silently when autoDownloadUpdates is enabled', async () => {
    const { useConfigStore } = await import('../configStore');
    useConfigStore.setState((state) => ({
      config: { ...state.config, autoDownloadUpdates: true },
    }));
    checkMock.mockResolvedValueOnce(makeUpdate('2.0.0'));
    downloadAndInstallAppUpdateMock.mockResolvedValueOnce({
      installDeferred: true,
      cancelled: false,
    });

    await useAppUpdaterStore.getState().checkUpdate(false);

    await vi.waitFor(() => expect(useAppUpdaterStore.getState().status).toBe('downloaded'));
    expect(downloadAndInstallAppUpdateMock).toHaveBeenCalledTimes(1);
    expect(useAppUpdaterStore.getState().installDeferred).toBe(true);
    expect(useAppUpdaterStore.getState().notificationVisible).toBe(true);
  });

  it('skips silent auto-download on metered networks without showing a dialog', async () => {
    const { getNetworkStatus } = await import('../../services/tauri/network');
    const { useConfigStore } = await import('../configStore');
    const { useDialogStore } = await import('../dialogStore');
    useConfigStore.setState((state) => ({
      config: { ...state.config, autoDownloadUpdates: true, meteredDownloadPolicy: 'ask' },
    }));
    vi.mocked(getNetworkStatus).mockResolvedValueOnce({ isMetered: true, source: 'windows' });
    const confirmSpy = vi.spyOn(useDialogStore.getState(), 'confirm');
    checkMock.mockResolvedValueOnce(makeUpdate('2.0.1'));

    await useAppUpdaterStore.getState().checkUpdate(false);

    await Promise.resolve();
    expect(confirmSpy).not.toHaveBeenCalled();
    expect(downloadAndInstallAppUpdateMock).not.toHaveBeenCalled();
    expect(useAppUpdaterStore.getState().status).toBe('available');
    expect(useAppUpdaterStore.getState().notificationVisible).toBe(true);
  });

  it('falls back silently to available when silent auto-download fails', async () => {
    const { useConfigStore } = await import('../configStore');
    useConfigStore.setState((state) => ({
      config: { ...state.config, autoDownloadUpdates: true },
    }));
    checkMock.mockResolvedValueOnce(makeUpdate('2.0.2'));
    downloadAndInstallAppUpdateMock.mockRejectedValueOnce(new Error('network reset'));

    await useAppUpdaterStore.getState().checkUpdate(false);

    await vi.waitFor(() => expect(useAppUpdaterStore.getState().error).toBe('network reset'));
    expect(useAppUpdaterStore.getState().status).toBe('available');
    expect(useAppUpdaterStore.getState().notificationVisible).toBe(true);
    expect(showErrorMock).not.toHaveBeenCalled();
  });

  it('applies staged update before relaunch when installDeferred is true', async () => {
    useAppUpdaterStore.setState({
      status: 'downloaded',
      progress: 100,
      installDeferred: true,
      updateInfo: makeUpdate('1.2.3') as any,
      notificationVisible: true,
    });

    await useAppUpdaterStore.getState().relaunchToUpdate();

    expect(applyPendingAppUpdateMock).toHaveBeenCalledWith(true);
    expect(relaunchMock).toHaveBeenCalledTimes(1);
  });

  it('does not relaunch if applying the staged update fails', async () => {
    applyPendingAppUpdateMock.mockRejectedValueOnce(new Error('permission denied'));
    showErrorMock.mockResolvedValueOnce('dismiss');
    useAppUpdaterStore.setState({
      status: 'downloaded',
      progress: 100,
      installDeferred: true,
      updateInfo: makeUpdate('1.2.3') as any,
      notificationVisible: true,
    });

    await useAppUpdaterStore.getState().relaunchToUpdate();

    expect(applyPendingAppUpdateMock).toHaveBeenCalledWith(true);
    expect(relaunchMock).not.toHaveBeenCalled();
    expect(useAppUpdaterStore.getState().lastApplyError).toBe('permission denied');
    expect(showErrorMock).toHaveBeenCalledTimes(1);
  });

  it('opens latest release URL when channel is stable', async () => {
    getAppReleaseChannelMock.mockReturnValue('stable');
    await openLatestReleasePage();
    expect(openUrlMock).toHaveBeenCalledWith('https://github.com/AirSodaz/sona/releases/latest');
  });

  it('opens nightly release URL when channel is nightly', async () => {
    getAppReleaseChannelMock.mockReturnValue('nightly');
    await openLatestReleasePage();
    expect(openUrlMock).toHaveBeenCalledWith(
      'https://github.com/AirSodaz/sona/releases/tag/nightly'
    );
  });

  it('navigates to nightly release page when manual download is chosen on nightly channel error', async () => {
    getAppReleaseChannelMock.mockReturnValue('nightly');
    const downloadAndInstall = vi.fn().mockRejectedValue(new Error('install error'));
    useAppUpdaterStore.setState({
      status: 'available',
      updateInfo: makeUpdate('1.2.3', { downloadAndInstall }) as any,
      notificationVisible: true,
    });
    showErrorMock.mockResolvedValueOnce('primary');

    await useAppUpdaterStore.getState().installUpdate();

    expect(openUrlMock).toHaveBeenCalledWith(
      'https://github.com/AirSodaz/sona/releases/tag/nightly'
    );
  });

  it('does not check updates when channel is dev or ci', async () => {
    getAppReleaseChannelMock.mockReturnValue('dev');
    await useAppUpdaterStore.getState().checkUpdate(true);
    expect(checkMock).not.toHaveBeenCalled();
  });

  it('aborts installUpdate when metered network guard rejects download', async () => {
    const { getNetworkStatus } = await import('../../services/tauri/network');
    const { useConfigStore } = await import('../configStore');
    const { useDialogStore } = await import('../dialogStore');

    vi.mocked(getNetworkStatus).mockResolvedValueOnce({ isMetered: true, source: 'windows' });
    useConfigStore.setState((state) => ({
      config: { ...state.config, meteredDownloadPolicy: 'block' },
    }));
    const alertSpy = vi.spyOn(useDialogStore.getState(), 'alert').mockResolvedValueOnce(undefined);

    const downloadAndInstall = vi.fn();
    useAppUpdaterStore.setState({
      status: 'available',
      updateInfo: makeUpdate('1.2.3', { downloadAndInstall }) as any,
      notificationVisible: true,
    });

    await useAppUpdaterStore.getState().installUpdate();

    expect(alertSpy).toHaveBeenCalledTimes(1);
    expect(downloadAndInstall).not.toHaveBeenCalled();
    expect(useAppUpdaterStore.getState().status).toBe('available');
  });

  it('ignores concurrent installUpdate calls while metered confirmation is pending', async () => {
    const { getNetworkStatus } = await import('../../services/tauri/network');
    const { useConfigStore } = await import('../configStore');
    const { useDialogStore } = await import('../dialogStore');

    let resolveConfirm!: (value: boolean) => void;
    vi.mocked(getNetworkStatus).mockResolvedValue({ isMetered: true, source: 'windows' });
    useConfigStore.setState((state) => ({
      config: { ...state.config, meteredDownloadPolicy: 'ask' },
    }));
    const confirmSpy = vi.spyOn(useDialogStore.getState(), 'confirm').mockImplementation(
      () =>
        new Promise<boolean>((resolve) => {
          resolveConfirm = resolve;
        })
    );

    const downloadAndInstall = vi
      .fn()
      .mockResolvedValue({ installDeferred: false, cancelled: false });
    useAppUpdaterStore.setState({
      status: 'available',
      updateInfo: makeUpdate('1.2.3', { downloadAndInstall }) as any,
      notificationVisible: true,
    });

    const first = useAppUpdaterStore.getState().installUpdate();
    const second = useAppUpdaterStore.getState().installUpdate();
    await vi.waitFor(() => expect(confirmSpy).toHaveBeenCalledTimes(1));

    resolveConfirm(true);
    await Promise.all([first, second]);

    expect(confirmSpy).toHaveBeenCalledTimes(1);
    expect(downloadAndInstall).toHaveBeenCalledTimes(1);
  });

  it('ignores checkUpdate while installUpdate is awaiting metered network confirmation', async () => {
    const { getNetworkStatus } = await import('../../services/tauri/network');
    const { useConfigStore } = await import('../configStore');
    const { useDialogStore } = await import('../dialogStore');

    let resolveConfirm!: (value: boolean) => void;
    vi.mocked(getNetworkStatus).mockResolvedValue({ isMetered: true, source: 'windows' });
    useConfigStore.setState((state) => ({
      config: { ...state.config, meteredDownloadPolicy: 'ask' },
    }));
    const confirmSpy = vi.spyOn(useDialogStore.getState(), 'confirm').mockImplementation(
      () =>
        new Promise<boolean>((resolve) => {
          resolveConfirm = resolve;
        })
    );

    const downloadAndInstall = vi
      .fn()
      .mockResolvedValue({ installDeferred: true, cancelled: false });
    useAppUpdaterStore.setState({
      status: 'available',
      updateInfo: makeUpdate('1.2.3', { downloadAndInstall }) as any,
      notificationVisible: true,
    });

    const installPromise = useAppUpdaterStore.getState().installUpdate();
    await vi.waitFor(() => expect(confirmSpy).toHaveBeenCalledTimes(1));

    await useAppUpdaterStore.getState().checkUpdate(true);
    expect(checkMock).not.toHaveBeenCalled();

    resolveConfirm(true);
    await installPromise;
    expect(useAppUpdaterStore.getState().status).toBe('downloaded');
    confirmSpy.mockRestore();
  });

  it('keeps downloaded state when cancelDownload races with backend returning cancelled: false', async () => {
    const { getNetworkStatus } = await import('../../services/tauri/network');
    vi.mocked(getNetworkStatus).mockResolvedValueOnce({ isMetered: false, source: 'windows' });

    let resolveDownload!: (value: { installDeferred: boolean; cancelled: boolean }) => void;
    const downloadAndInstall = vi.fn(
      () =>
        new Promise<{ installDeferred: boolean; cancelled: boolean }>((resolve) => {
          resolveDownload = resolve;
        })
    );
    cancelAppUpdateDownloadMock.mockResolvedValueOnce(true);

    useAppUpdaterStore.setState({
      status: 'available',
      updateInfo: makeUpdate('1.2.3', { downloadAndInstall }) as any,
      notificationVisible: true,
    });

    const installPromise = useAppUpdaterStore.getState().installUpdate();
    await vi.waitFor(() => expect(useAppUpdaterStore.getState().status).toBe('downloading'));

    const cancelPromise = useAppUpdaterStore.getState().cancelDownload();
    await vi.waitFor(() => expect(cancelAppUpdateDownloadMock).toHaveBeenCalledTimes(1));

    resolveDownload({ installDeferred: true, cancelled: false });
    await Promise.all([installPromise, cancelPromise]);

    expect(useAppUpdaterStore.getState().status).toBe('downloaded');
    expect(useAppUpdaterStore.getState().installDeferred).toBe(true);
  });

  it('re-reads autoDownloadUpdates after checkAppUpdateWithNetwork resolves', async () => {
    const { useConfigStore } = await import('../configStore');
    useConfigStore.setState((state) => ({
      config: { ...state.config, autoDownloadUpdates: true },
    }));

    let resolveCheck!: (value: ReturnType<typeof makeUpdate>) => void;
    checkMock.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveCheck = resolve;
        })
    );

    const checkPromise = useAppUpdaterStore.getState().checkUpdate(false);
    useConfigStore.setState((state) => ({
      config: { ...state.config, autoDownloadUpdates: false },
    }));
    resolveCheck(makeUpdate('1.2.3'));
    await checkPromise;

    expect(useAppUpdaterStore.getState().status).toBe('available');
    expect(downloadAndInstallAppUpdateMock).not.toHaveBeenCalled();
  });

  it('blocks installUpdate while an update check is in flight', async () => {
    useAppUpdaterStore.setState({
      status: 'checking',
      updateInfo: makeUpdate('1.2.3') as any,
      notificationVisible: true,
    });

    await useAppUpdaterStore.getState().installUpdate();

    expect(downloadAndInstallAppUpdateMock).not.toHaveBeenCalled();
    expect(useAppUpdaterStore.getState().status).toBe('checking');
  });

  it('discards stale check result if download or relaunch starts before check resolves', async () => {
    let resolveCheck!: (value: ReturnType<typeof makeUpdate>) => void;
    checkMock.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveCheck = resolve;
        })
    );

    const checkPromise = useAppUpdaterStore.getState().checkUpdate(true);
    useAppUpdaterStore.setState({
      status: 'downloading',
      progress: 40,
      updateInfo: makeUpdate('1.2.3') as any,
    });

    resolveCheck({
      available: false,
      currentVersion: '0.6.0',
      version: null,
      date: null,
      body: null,
    } as any);
    await checkPromise;

    expect(useAppUpdaterStore.getState().status).toBe('downloading');
    expect(useAppUpdaterStore.getState().progress).toBe(40);
    expect(useAppUpdaterStore.getState().updateInfo?.version).toBe('1.2.3');
  });

  it('honors meteredDownloadPolicy allow during silent auto-download', async () => {
    const { getNetworkStatus } = await import('../../services/tauri/network');
    const { useConfigStore } = await import('../configStore');
    useConfigStore.setState((state) => ({
      config: { ...state.config, autoDownloadUpdates: true, meteredDownloadPolicy: 'allow' },
    }));
    vi.mocked(getNetworkStatus).mockResolvedValue({ isMetered: true, source: 'windows' });
    checkMock.mockResolvedValueOnce(makeUpdate('2.0.3'));
    downloadAndInstallAppUpdateMock.mockResolvedValueOnce({
      installDeferred: true,
      cancelled: false,
    });

    await useAppUpdaterStore.getState().checkUpdate(false);

    await vi.waitFor(() => expect(useAppUpdaterStore.getState().status).toBe('downloaded'));
    expect(downloadAndInstallAppUpdateMock).toHaveBeenCalledTimes(1);
    expect(getNetworkStatus).not.toHaveBeenCalled();
  });

  it('captures installDeferred before quit guard prompt and blocks concurrent checks during relaunch', async () => {
    useAppUpdaterStore.setState({
      status: 'downloaded',
      installDeferred: true,
      updateInfo: makeUpdate('1.2.3') as any,
    });

    runGuardedQuitMock.mockImplementationOnce(async (onExit: () => Promise<void>) => {
      // Attempt a concurrent check while quit prompt is open.
      await useAppUpdaterStore.getState().checkUpdate(true);
      // Simulate external mutation clearing installDeferred before callback executes.
      useAppUpdaterStore.setState({ installDeferred: false });
      await onExit();
      return true;
    });

    await useAppUpdaterStore.getState().relaunchToUpdate();

    expect(checkMock).not.toHaveBeenCalled();
    expect(applyPendingAppUpdateMock).toHaveBeenCalledWith(true);
    expect(relaunchMock).toHaveBeenCalledTimes(1);
  });

  it('does not overwrite an in-flight check when hydration finishes late and protects downloaded state post-await', async () => {
    let resolvePending!: (value: any) => void;
    getPendingAppUpdateMock.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolvePending = resolve;
        })
    );

    const hydratePromise = useAppUpdaterStore.getState().hydratePendingAndWhatsNew();
    useAppUpdaterStore.setState({ status: 'checking' });
    resolvePending({
      version: '2.0.0',
      currentVersion: '0.10.13',
      date: null,
      body: 'Staged notes',
      installDeferred: true,
      lastApplyError: null,
    });
    await hydratePromise;

    expect(useAppUpdaterStore.getState().status).toBe('checking');

    // Conversely, if status became downloaded while checkUpdate was awaiting IPC, preserve it.
    useAppUpdaterStore.setState({ status: 'idle' });
    let resolveCheck!: (value: any) => void;
    checkMock.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveCheck = resolve;
        })
    );
    const checkPromise = useAppUpdaterStore.getState().checkUpdate(false);
    useAppUpdaterStore.setState({
      status: 'downloaded',
      installDeferred: true,
      updateInfo: makeUpdate('2.0.0') as any,
    });
    resolveCheck(makeUpdate('2.0.0'));
    await checkPromise;

    expect(useAppUpdaterStore.getState().status).toBe('downloaded');
    expect(useAppUpdaterStore.getState().installDeferred).toBe(true);
    expect(downloadAndInstallAppUpdateMock).not.toHaveBeenCalled();
  });

  it('resets deferred downloaded state when relaunchToUpdate finds no staged package', async () => {
    useAppUpdaterStore.setState({
      status: 'downloaded',
      installDeferred: true,
      progress: 100,
      updateInfo: makeUpdate('2.0.0') as any,
    });
    runGuardedQuitMock.mockImplementationOnce(async (onExit: () => Promise<void>) => {
      await onExit();
      return true;
    });
    applyPendingAppUpdateMock.mockRejectedValueOnce(
      new Error('No staged update is available to install.')
    );

    await useAppUpdaterStore.getState().relaunchToUpdate();

    expect(useAppUpdaterStore.getState().status).toBe('available');
    expect(useAppUpdaterStore.getState().installDeferred).toBe(false);
    expect(useAppUpdaterStore.getState().progress).toBe(0);
    expect(useAppUpdaterStore.getState().lastApplyError).toBeNull();
  });

  it('ignores a stale cancelDownload response after a newer installUpdate has started', async () => {
    const { getNetworkStatus } = await import('../../services/tauri/network');
    vi.mocked(getNetworkStatus).mockResolvedValue({ isMetered: false, source: 'windows' });

    let resolveFirstDownload!: (value: { installDeferred: boolean; cancelled: boolean }) => void;
    let resolveSecondDownload!: (value: { installDeferred: boolean; cancelled: boolean }) => void;
    let emitSecondEvent!: (event: any) => void;
    const downloadAndInstall = vi
      .fn()
      .mockImplementationOnce(
        () =>
          new Promise<{ installDeferred: boolean; cancelled: boolean }>((resolve) => {
            resolveFirstDownload = resolve;
          })
      )
      .mockImplementationOnce(
        (cb: (event: any) => void) =>
          new Promise<{ installDeferred: boolean; cancelled: boolean }>((resolve) => {
            emitSecondEvent = cb;
            resolveSecondDownload = resolve;
          })
      );

    let resolveStaleCancel!: (value: boolean) => void;
    cancelAppUpdateDownloadMock.mockImplementationOnce(
      () =>
        new Promise<boolean>((resolve) => {
          resolveStaleCancel = resolve;
        })
    );

    useAppUpdaterStore.setState({
      status: 'available',
      updateInfo: makeUpdate('2.0.0', { downloadAndInstall }) as any,
      notificationVisible: true,
    });

    const firstInstall = useAppUpdaterStore.getState().installUpdate();
    await vi.waitFor(() => expect(useAppUpdaterStore.getState().status).toBe('downloading'));

    const staleCancel = useAppUpdaterStore.getState().cancelDownload();
    await vi.waitFor(() => expect(cancelAppUpdateDownloadMock).toHaveBeenCalledTimes(1));

    // First download finishes cancelled before the stale cancel IPC promise resolves.
    resolveFirstDownload({ installDeferred: false, cancelled: true });
    await firstInstall;
    expect(useAppUpdaterStore.getState().status).toBe('available');

    // User starts a second download; the stale cancel resolves true afterwards.
    const secondInstall = useAppUpdaterStore.getState().installUpdate();
    await vi.waitFor(() => expect(useAppUpdaterStore.getState().status).toBe('downloading'));

    resolveStaleCancel(true);
    await staleCancel;

    // Progress events for the second download must NOT be suppressed.
    emitSecondEvent({
      event: 'Progress',
      data: { downloadedBytes: 500, totalBytes: 1000 },
    });
    expect(useAppUpdaterStore.getState().progress).toBe(50);

    resolveSecondDownload({ installDeferred: true, cancelled: false });
    await secondInstall;
    expect(useAppUpdaterStore.getState().status).toBe('downloaded');
  });

  it('promotes to downloaded when manual check races ahead of startup hydration and backend reports alreadyStaged', async () => {
    useAppUpdaterStore.setState({ status: 'idle', updateInfo: null, installDeferred: false });
    checkMock.mockResolvedValueOnce({
      available: true,
      currentVersion: '0.10.13',
      version: '0.10.14',
      date: '2026-12-25T00:00:00Z',
      body: '### Features\n\n- staged update',
      alreadyStaged: true,
      lastApplyError: 'Previous UAC error',
    });

    await useAppUpdaterStore.getState().checkUpdate(true);

    const state = useAppUpdaterStore.getState();
    expect(state.status).toBe('downloaded');
    expect(state.progress).toBe(100);
    expect(state.installDeferred).toBe(true);
    expect(state.lastApplyError).toBe('Previous UAC error');
    expect(state.updateInfo?.version).toBe('0.10.14');
    expect(state.notificationVisible).toBe(true);
    expect(downloadAndInstallAppUpdateMock).not.toHaveBeenCalled();
  });
});
