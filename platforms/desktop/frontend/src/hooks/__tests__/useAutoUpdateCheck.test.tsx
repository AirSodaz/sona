import { renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useAppUpdaterStore } from '../../stores/appUpdaterStore';
import { useConfigStore } from '../../stores/configStore';
import { AUTO_UPDATE_CHECK_INTERVAL_MS, useAutoUpdateCheck } from '../useAutoUpdateCheck';

const checkMock = vi.fn();
const downloadAndInstallMock = vi.fn();
const runGuardedQuitMock = vi.fn();

vi.mock('../../services/tauri/network', () => ({
  checkAppUpdateWithNetwork: (...args: unknown[]) => checkMock(...args),
  downloadAndInstallAppUpdate: (...args: unknown[]) => downloadAndInstallMock(...args),
  cancelAppUpdateDownload: vi.fn().mockResolvedValue(true),
  getPendingAppUpdate: vi.fn().mockResolvedValue(null),
  applyPendingAppUpdate: vi.fn().mockResolvedValue(undefined),
  getNetworkStatus: vi.fn().mockResolvedValue({ isMetered: false, source: 'windows' }),
}));

vi.mock('@tauri-apps/plugin-process', () => ({
  relaunch: vi.fn(),
}));

vi.mock('@tauri-apps/plugin-opener', () => ({
  openUrl: vi.fn(),
}));

vi.mock('../../services/quitGuard', () => ({
  runGuardedQuit: (...args: unknown[]) => runGuardedQuitMock(...args),
}));

vi.mock('../../i18n', () => ({
  default: {
    t: (key: string) => key,
  },
}));

vi.mock('../../stores/errorDialogStore', () => ({
  useErrorDialogStore: {
    getState: () => ({
      showError: vi.fn(),
    }),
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

describe('useAutoUpdateCheck', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.clearAllMocks();
    runGuardedQuitMock.mockReset();
    downloadAndInstallMock.mockResolvedValue({ installDeferred: false, cancelled: false });
    resetUpdaterStore();
    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        autoCheckUpdates: true,
        autoDownloadUpdates: false,
      },
    });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('runs the automatic check once after startup and shows the toast for a new version', async () => {
    checkMock.mockResolvedValueOnce(makeUpdate('1.2.3'));

    renderHook(() => useAutoUpdateCheck(true));

    await vi.advanceTimersByTimeAsync(5000);

    expect(checkMock).toHaveBeenCalledTimes(1);
    expect(useAppUpdaterStore.getState().notificationVisible).toBe(true);
  });

  it('skips the automatic check when the preference is disabled', async () => {
    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        autoCheckUpdates: false,
      },
    });

    renderHook(() => useAutoUpdateCheck(true));

    await vi.advanceTimersByTimeAsync(5000);

    expect(checkMock).not.toHaveBeenCalled();
  });

  it('starts silent auto-download when autoDownloadUpdates is enabled', async () => {
    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        autoCheckUpdates: true,
        autoDownloadUpdates: true,
      },
    });
    checkMock.mockResolvedValueOnce(makeUpdate('1.2.3'));
    downloadAndInstallMock.mockResolvedValueOnce({ installDeferred: true });

    renderHook(() => useAutoUpdateCheck(true));

    await vi.advanceTimersByTimeAsync(5000);

    await vi.waitFor(() => expect(useAppUpdaterStore.getState().status).toBe('downloaded'));
    expect(downloadAndInstallMock).toHaveBeenCalledTimes(1);
    expect(useAppUpdaterStore.getState().installDeferred).toBe(true);
    expect(useAppUpdaterStore.getState().notificationVisible).toBe(true);
  });

  it('re-checks periodically every 6 hours while running', async () => {
    checkMock.mockResolvedValue(makeUpdate('1.2.3'));

    renderHook(() => useAutoUpdateCheck(true));

    await vi.advanceTimersByTimeAsync(5000);
    expect(checkMock).toHaveBeenCalledTimes(1);

    await vi.advanceTimersByTimeAsync(AUTO_UPDATE_CHECK_INTERVAL_MS);
    expect(checkMock).toHaveBeenCalledTimes(2);
  });

  it('triggers a catch-up check on online event when last check is stale', async () => {
    checkMock.mockResolvedValue(makeUpdate('1.2.3'));
    useAppUpdaterStore.setState({
      hasAutoCheckedThisSession: true,
      lastCheckedAt: Date.now() - AUTO_UPDATE_CHECK_INTERVAL_MS - 1000,
    });

    renderHook(() => useAutoUpdateCheck(true));
    window.dispatchEvent(new Event('online'));
    await vi.waitFor(() => expect(checkMock).toHaveBeenCalledTimes(1));
  });

  it('waits for hydration before running online or visibility catch-up checks', async () => {
    const { getPendingAppUpdate } = await import('../../services/tauri/network');
    let resolveHydrate!: (value: any) => void;
    vi.mocked(getPendingAppUpdate).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveHydrate = resolve;
        })
    );
    checkMock.mockResolvedValue(makeUpdate('1.2.3'));
    useAppUpdaterStore.setState({
      hasAutoCheckedThisSession: true,
      lastCheckedAt: Date.now() - AUTO_UPDATE_CHECK_INTERVAL_MS - 1000,
    });

    renderHook(() => useAutoUpdateCheck(true));

    window.dispatchEvent(new Event('online'));
    Object.defineProperty(document, 'visibilityState', {
      value: 'visible',
      configurable: true,
    });
    document.dispatchEvent(new Event('visibilitychange'));
    await Promise.resolve();
    expect(checkMock).not.toHaveBeenCalled();

    resolveHydrate({
      version: '1.2.3',
      currentVersion: '0.6.0',
      date: null,
      body: 'Staged notes',
      installDeferred: true,
      lastApplyError: null,
    });
    await vi.waitFor(() => expect(useAppUpdaterStore.getState().status).toBe('downloaded'));
    expect(checkMock).not.toHaveBeenCalled();
  });

  it('skips startup, periodic, online, and visibility checks when an update is already downloaded', async () => {
    checkMock.mockResolvedValue(makeUpdate('1.2.3'));
    useAppUpdaterStore.setState({
      status: 'downloaded',
      installDeferred: true,
      progress: 100,
      hasAutoCheckedThisSession: false,
      lastCheckedAt: Date.now() - AUTO_UPDATE_CHECK_INTERVAL_MS - 1000,
      updateInfo: makeUpdate('1.2.3') as any,
      notificationVisible: true,
    });

    renderHook(() => useAutoUpdateCheck(true));

    await vi.advanceTimersByTimeAsync(5000);
    await vi.advanceTimersByTimeAsync(AUTO_UPDATE_CHECK_INTERVAL_MS);
    window.dispatchEvent(new Event('online'));
    Object.defineProperty(document, 'visibilityState', {
      value: 'visible',
      configurable: true,
    });
    document.dispatchEvent(new Event('visibilitychange'));
    await Promise.resolve();

    expect(checkMock).not.toHaveBeenCalled();
    expect(useAppUpdaterStore.getState().status).toBe('downloaded');
    expect(useAppUpdaterStore.getState().installDeferred).toBe(true);
    expect(useAppUpdaterStore.getState().notificationVisible).toBe(true);
  });

  it('waits for hydration before arming the startup timer', async () => {
    const { getPendingAppUpdate } = await import('../../services/tauri/network');
    let resolveHydrate!: (value: any) => void;
    vi.mocked(getPendingAppUpdate).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveHydrate = resolve;
        })
    );
    checkMock.mockResolvedValue(makeUpdate('1.2.3'));

    renderHook(() => useAutoUpdateCheck(true));

    await vi.advanceTimersByTimeAsync(10_000);
    expect(checkMock).not.toHaveBeenCalled();

    resolveHydrate({
      version: '1.2.3',
      currentVersion: '0.6.0',
      date: null,
      body: 'Staged notes',
      installDeferred: true,
      lastApplyError: null,
    });
    await vi.advanceTimersByTimeAsync(5000);

    expect(checkMock).not.toHaveBeenCalled();
    expect(useAppUpdaterStore.getState().status).toBe('downloaded');
  });

  it('skips fresh periodic ticks and triggers when stale after the startup delay', async () => {
    checkMock.mockResolvedValue(makeUpdate('1.2.3'));
    useAppUpdaterStore.setState({
      hasAutoCheckedThisSession: true,
      lastCheckedAt: Date.now(),
    });

    renderHook(() => useAutoUpdateCheck(true));

    // Startup delay (5s) passes; periodic timer is armed for 6h after that.
    await vi.advanceTimersByTimeAsync(5000 + AUTO_UPDATE_CHECK_INTERVAL_MS - 1000);
    expect(checkMock).not.toHaveBeenCalled();

    // Update lastCheckedAt to appear recent right before the first periodic tick fires.
    useAppUpdaterStore.setState({ lastCheckedAt: Date.now() - 10_000 });
    await vi.advanceTimersByTimeAsync(1000);
    expect(checkMock).not.toHaveBeenCalled();

    // Next periodic tick with a stale lastCheckedAt does trigger a check.
    useAppUpdaterStore.setState({
      lastCheckedAt: Date.now() - AUTO_UPDATE_CHECK_INTERVAL_MS - 1000,
    });
    await vi.advanceTimersByTimeAsync(AUTO_UPDATE_CHECK_INTERVAL_MS);
    expect(checkMock).toHaveBeenCalledTimes(1);
  });
});
