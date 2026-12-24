import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  clearUptodateResetTimer,
  openLatestReleasePage,
  UPTODATE_RESET_DELAY_MS,
  useAppUpdaterStore,
} from '../appUpdaterStore';

const checkMock = vi.fn();
const downloadAndInstallAppUpdateMock = vi.fn();
const applyPendingAppUpdateMock = vi.fn();
const relaunchMock = vi.fn();
const openUrlMock = vi.fn();
const showErrorMock = vi.fn();
const runGuardedQuitMock = vi.fn();
const getAppReleaseChannelMock = vi.fn(() => 'stable');

vi.mock('../../utils/channel', () => ({
  getAppReleaseChannel: () => getAppReleaseChannelMock(),
  isUpdateSupported: (ch: string) => ch === 'stable' || ch === 'nightly',
}));

vi.mock('../../services/tauri/network', () => ({
  checkAppUpdateWithNetwork: (...args: unknown[]) => checkMock(...args),
  downloadAndInstallAppUpdate: (...args: unknown[]) => downloadAndInstallAppUpdateMock(...args),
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
    downloadAndInstall: vi.fn().mockResolvedValue(undefined),
    ...overrides,
  };
}

function resetUpdaterStore() {
  clearUptodateResetTimer();
  useAppUpdaterStore.setState({
    status: 'idle',
    error: null,
    updateInfo: null,
    progress: 0,
    installDeferred: false,
    dismissedVersion: null,
    notificationVisible: false,
    hasAutoCheckedThisSession: false,
  });
}

describe('appUpdaterStore', () => {
  beforeEach(async () => {
    vi.clearAllMocks();
    resetUpdaterStore();
    downloadAndInstallAppUpdateMock.mockResolvedValue({ installDeferred: false });
    applyPendingAppUpdateMock.mockResolvedValue(undefined);
    const { useConfigStore } = await import('../configStore');
    useConfigStore.setState((state) => ({
      config: { ...state.config, autoDownloadUpdates: false },
    }));
    runGuardedQuitMock.mockImplementation(async (onExit: () => Promise<void>) => {
      await onExit();
      return true;
    });
    getAppReleaseChannelMock.mockReturnValue('stable');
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
    const downloadAndInstall = vi.fn().mockResolvedValue({ installDeferred: true });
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
    downloadAndInstallAppUpdateMock.mockResolvedValueOnce({ installDeferred: true });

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
    expect(showErrorMock).toHaveBeenCalledTimes(1);
  });

  it('shows the toast again when a newer version appears later in the same session', async () => {
    checkMock.mockResolvedValueOnce(makeUpdate('1.2.3'));

    await useAppUpdaterStore.getState().checkUpdate(false);
    useAppUpdaterStore.getState().dismissNotification();

    checkMock.mockResolvedValueOnce(makeUpdate('1.2.4'));
    useAppUpdaterStore.setState({ hasAutoCheckedThisSession: false });

    await useAppUpdaterStore.getState().checkUpdate(false);

    expect(useAppUpdaterStore.getState().notificationVisible).toBe(true);
    expect(useAppUpdaterStore.getState().updateInfo?.version).toBe('1.2.4');
  });

  it('keeps automatic check failures silent instead of surfacing an error state', async () => {
    checkMock.mockRejectedValueOnce(new Error('network timeout'));

    await useAppUpdaterStore.getState().checkUpdate(false);

    expect(useAppUpdaterStore.getState().status).toBe('idle');
    expect(useAppUpdaterStore.getState().error).toBe('network timeout');
    expect(showErrorMock).not.toHaveBeenCalled();
  });

  it('returns to available after an installation failure so the user can retry', async () => {
    const downloadAndInstall = vi.fn().mockRejectedValue(new Error('network timeout'));
    useAppUpdaterStore.setState({
      status: 'available',
      updateInfo: makeUpdate('1.2.3', { downloadAndInstall }) as any,
      notificationVisible: true,
    });
    showErrorMock.mockResolvedValueOnce('dismiss');

    await useAppUpdaterStore.getState().installUpdate();

    expect(downloadAndInstall).toHaveBeenCalled();
    expect(useAppUpdaterStore.getState().status).toBe('available');
    expect(useAppUpdaterStore.getState().notificationVisible).toBe(true);
    expect(showErrorMock).toHaveBeenCalled();
  });

  it('enters the downloaded state and can relaunch the app', async () => {
    const downloadAndInstall = vi.fn().mockResolvedValue(undefined);
    useAppUpdaterStore.setState({
      status: 'available',
      updateInfo: makeUpdate('1.2.3', { downloadAndInstall }) as any,
      notificationVisible: true,
    });

    await useAppUpdaterStore.getState().installUpdate();

    expect(useAppUpdaterStore.getState().status).toBe('downloaded');
    expect(useAppUpdaterStore.getState().progress).toBe(100);

    await useAppUpdaterStore.getState().relaunchToUpdate();

    expect(runGuardedQuitMock).toHaveBeenCalledTimes(1);
    expect(applyPendingAppUpdateMock).not.toHaveBeenCalled();
    expect(relaunchMock).toHaveBeenCalled();
  });

  it('does not relaunch when the shared quit guard is cancelled', async () => {
    useAppUpdaterStore.setState({
      status: 'downloaded',
      progress: 100,
      updateInfo: makeUpdate('1.2.3') as any,
      notificationVisible: true,
    });
    runGuardedQuitMock.mockResolvedValueOnce(false);

    await useAppUpdaterStore.getState().relaunchToUpdate();

    expect(runGuardedQuitMock).toHaveBeenCalledTimes(1);
    expect(relaunchMock).not.toHaveBeenCalled();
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

  it('resets downloaded byte counter when a fallback mirror restarts download', async () => {
    const progressSnapshots: number[] = [];
    const downloadAndInstall = vi.fn(async (cb: (event: any) => void) => {
      cb({ event: 'Started', data: { contentLength: 100 } });
      cb({ event: 'Progress', data: { chunkLength: 60 } });
      progressSnapshots.push(useAppUpdaterStore.getState().progress);
      // Simulate mirror fallback restarting with a new Started event
      cb({ event: 'Started', data: { contentLength: 100 } });
      progressSnapshots.push(useAppUpdaterStore.getState().progress);
      cb({ event: 'Progress', data: { chunkLength: 50 } });
      progressSnapshots.push(useAppUpdaterStore.getState().progress);
      cb({ event: 'Progress', data: { chunkLength: 50 } });
      progressSnapshots.push(useAppUpdaterStore.getState().progress);
      cb({ event: 'Finished' });
    });

    useAppUpdaterStore.setState({
      status: 'available',
      updateInfo: makeUpdate('1.2.3', { downloadAndInstall }) as any,
      notificationVisible: true,
    });

    await useAppUpdaterStore.getState().installUpdate();

    expect(progressSnapshots).toEqual([60, 0, 50, 100]);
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

    const downloadAndInstall = vi.fn().mockResolvedValue(undefined);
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
});
