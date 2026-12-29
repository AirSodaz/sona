import { beforeEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_CONFIG, useConfigStore } from '../../stores/configStore';
import { useSyncStatusStore } from '../../stores/syncStatusStore';
import type { SyncStatusSnapshot } from '../../types/sync';
import { scheduleConfigPersistence, setPersistedConfigBaseline } from '../configPersistenceService';
import { STORE_KEY_CONFIG, settingsStore } from '../storageService';
import { syncRuntimeService } from '../syncRuntimeService';
import {
  notifySyncLocalChangeForCommand,
  subscribeToRemoteSyncApplied,
} from '../tauri/syncLocalChangeBus';

const testContext = vi.hoisted(() => {
  const transcriptListeners = new Set<(state: any, previous: any) => void>();
  const batchListeners = new Set<(state: any, previous: any) => void>();
  const transcriptState = { isRecording: false };
  const batchState = { isQueueProcessing: false, queueItems: [] as Array<{ status: string }> };
  return {
    getStatus: vi.fn(),
    runNow: vi.fn(),
    transcriptState,
    batchState,
    setRecording(next: boolean) {
      const previous = { ...transcriptState };
      transcriptState.isRecording = next;
      transcriptListeners.forEach((listener) => {
        listener(transcriptState, previous);
      });
    },
    setBatchState(next: typeof batchState) {
      const previous = { ...batchState, queueItems: [...batchState.queueItems] };
      batchState.isQueueProcessing = next.isQueueProcessing;
      batchState.queueItems = next.queueItems;
      batchListeners.forEach((listener) => {
        listener(batchState, previous);
      });
    },
    transcriptListeners,
    batchListeners,
  };
});

vi.mock('../../stores/transcriptRuntimeStore', () => {
  const useTranscriptRuntimeStore = Object.assign(
    (selector: any) => selector(testContext.transcriptState),
    {
      getState: () => testContext.transcriptState,
      subscribe: (listener: any) => {
        testContext.transcriptListeners.add(listener);
        return () => testContext.transcriptListeners.delete(listener);
      },
    }
  );
  return { useTranscriptRuntimeStore };
});

vi.mock('../../stores/batchQueueStore', () => {
  const useBatchQueueStore = Object.assign((selector: any) => selector(testContext.batchState), {
    getState: () => testContext.batchState,
    subscribe: (listener: any) => {
      testContext.batchListeners.add(listener);
      return () => testContext.batchListeners.delete(listener);
    },
  });
  return { useBatchQueueStore };
});

vi.mock('../syncOperations', () => ({
  getSyncStatus: (...args: unknown[]) => testContext.getStatus(...args),
  runSyncNow: (...args: unknown[]) => testContext.runNow(...args),
}));

vi.mock('../../utils/logger', () => ({
  logger: { warn: vi.fn(), error: vi.fn() },
}));

vi.mock('../tauri/platform/events', () => ({
  emit: vi.fn().mockResolvedValue(undefined),
  listen: vi.fn().mockResolvedValue(() => {}),
}));

const IDLE_STATUS: SyncStatusSnapshot = {
  state: 'idle',
  providerId: 'webdav',
  vaultId: 'vault-1',
  preset: 'standard',
  lastSuccessAtMs: null,
  pendingOperationCount: 0,
  conflictCount: 0,
  nextRetryAtMs: null,
  lastError: null,
};

const RUN_RESULT = {
  pulledSegmentCount: 0,
  pulledCheckpointCount: 0,
  pushedSegmentCount: 0,
  appliedOperationCount: 0,
  publishedOperationCount: 0,
  conflictCount: 0,
  checkpointPublished: false,
};

async function flushStartup(): Promise<void> {
  await Promise.resolve();
  await vi.advanceTimersByTimeAsync(0);
  await Promise.resolve();
}

describe('syncRuntimeService', () => {
  beforeEach(() => {
    syncRuntimeService.dispose();
    vi.useFakeTimers();
    vi.clearAllMocks();
    testContext.transcriptState.isRecording = false;
    testContext.batchState.isQueueProcessing = false;
    testContext.batchState.queueItems = [];
    testContext.getStatus.mockResolvedValue(IDLE_STATUS);
    testContext.runNow.mockResolvedValue(RUN_RESULT);
    useSyncStatusStore.setState({
      snapshot: { ...IDLE_STATUS, state: 'disabled' },
      isLoaded: false,
      lastRunResult: null,
    });
    useConfigStore.setState((state) => ({
      config: { ...state.config, syncAutoEnabled: true },
    }));
  });

  it('loads the real status and runs once at startup', async () => {
    syncRuntimeService.init();
    await flushStartup();

    expect(testContext.getStatus).toHaveBeenCalled();
    expect(testContext.runNow).toHaveBeenCalledTimes(1);
  });

  it('debounces local mutations for 2.5 seconds', async () => {
    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    notifySyncLocalChangeForCommand('history_update_transcript');
    await vi.advanceTimersByTimeAsync(2_499);
    expect(testContext.runNow).not.toHaveBeenCalled();

    notifySyncLocalChangeForCommand('history_update_transcript');
    await vi.advanceTimersByTimeAsync(2_499);
    expect(testContext.runNow).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(testContext.runNow).toHaveBeenCalledTimes(1);
  });

  it('queues a requested run while recording and releases it when recording stops', async () => {
    testContext.transcriptState.isRecording = true;
    syncRuntimeService.init();
    await flushStartup();
    expect(testContext.runNow).not.toHaveBeenCalled();

    notifySyncLocalChangeForCommand('project_update');
    await vi.advanceTimersByTimeAsync(2_500);
    expect(testContext.runNow).not.toHaveBeenCalled();

    testContext.setRecording(false);
    await vi.advanceTimersByTimeAsync(0);
    expect(testContext.runNow).toHaveBeenCalledTimes(1);
  });

  it('triggers periodic sync every 5 minutes in foreground', async () => {
    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();
    // Advance timer by 4 minutes 50 seconds (less than 5 minutes)
    await vi.advanceTimersByTimeAsync(4 * 60 * 1_000 + 50_000);
    expect(testContext.runNow).not.toHaveBeenCalled();

    // Advance timer past 5 minutes (next heartbeat tick at 5m 10s)
    await vi.advanceTimersByTimeAsync(20_000);
    await flushStartup();
    expect(testContext.runNow).toHaveBeenCalledTimes(1);
  });

  it('throttles focus sync if last sync was recent, but syncs if interval exceeded', async () => {
    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    // Focus immediately (0ms since last sync) -> throttled
    window.dispatchEvent(new Event('focus'));
    await vi.advanceTimersByTimeAsync(0);
    expect(testContext.runNow).not.toHaveBeenCalled();

    // Focus after 10 seconds (< 15s) -> still throttled
    await vi.advanceTimersByTimeAsync(10_000);
    window.dispatchEvent(new Event('focus'));
    await vi.advanceTimersByTimeAsync(0);
    expect(testContext.runNow).not.toHaveBeenCalled();

    // Focus after 16 seconds (> 15s) -> triggers immediate sync
    await vi.advanceTimersByTimeAsync(6_000);
    window.dispatchEvent(new Event('focus'));
    await vi.advanceTimersByTimeAsync(0);
    expect(testContext.runNow).toHaveBeenCalledTimes(1);
  });

  it('does not trigger periodic sync when vault is disabled or locked', async () => {
    testContext.getStatus.mockResolvedValue({ ...IDLE_STATUS, state: 'locked' });
    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    await vi.advanceTimersByTimeAsync(10 * 60 * 1_000);
    expect(testContext.runNow).not.toHaveBeenCalled();
  });

  it('retries scheduled sync when error backoff expires', async () => {
    const errorStatus: SyncStatusSnapshot = {
      ...IDLE_STATUS,
      state: 'error',
      lastError: { code: 'network', message: 'failed', retryable: true },
      nextRetryAtMs: Date.now() + 30_000,
    };
    testContext.getStatus.mockResolvedValue(errorStatus);
    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    // Advance 25 seconds (< 30s) -> not yet
    await vi.advanceTimersByTimeAsync(25_000);
    expect(testContext.runNow).not.toHaveBeenCalled();

    // Advance past 30 seconds -> triggers retry run
    testContext.getStatus.mockResolvedValue(IDLE_STATUS);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(testContext.runNow).toHaveBeenCalledTimes(1);
  });

  it('uses relaxed 15-minute periodic sync when document is hidden', async () => {
    Object.defineProperty(document, 'visibilityState', {
      value: 'hidden',
      configurable: true,
    });
    try {
      syncRuntimeService.init();
      await flushStartup();
      testContext.runNow.mockClear();

      // Advance timer by 10 minutes (> 5 minutes, but < 15 minutes)
      await vi.advanceTimersByTimeAsync(10 * 60 * 1_000);
      expect(testContext.runNow).not.toHaveBeenCalled();

      // Advance timer past 15 minutes
      await vi.advanceTimersByTimeAsync(5 * 60 * 1_000 + 20_000);
      await flushStartup();
      expect(testContext.runNow).toHaveBeenCalledTimes(1);
    } finally {
      Object.defineProperty(document, 'visibilityState', {
        value: 'visible',
        configurable: true,
      });
    }
  });

  it('reloads local data stores when scheduled sync applies remote operations', async () => {
    const { SyncRuntimeService } = await import('../syncRuntimeService');
    const reloadLocalData = vi.fn().mockResolvedValue(undefined);
    const service = new SyncRuntimeService({
      getSyncStatus: vi.fn().mockResolvedValue(IDLE_STATUS),
      runSyncNow: vi.fn().mockResolvedValue({ ...RUN_RESULT, appliedOperationCount: 3 }),
      reloadLocalData,
      subscribeToSyncLocalChanges: () => () => {},
    });
    service.init();
    await flushStartup();
    expect(reloadLocalData).toHaveBeenCalledTimes(1);
    service.dispose();
  });

  it('does not schedule automatic sync on non-retryable error state', async () => {
    const nonRetryableErrorStatus: SyncStatusSnapshot = {
      ...IDLE_STATUS,
      state: 'error',
      lastError: { code: 'protocol_error', message: 'clock skew', retryable: false },
      nextRetryAtMs: undefined,
    };
    testContext.getStatus.mockResolvedValue(nonRetryableErrorStatus);
    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    notifySyncLocalChangeForCommand('project_update');
    await vi.advanceTimersByTimeAsync(10_000);
    expect(testContext.runNow).not.toHaveBeenCalled();

    // Explicit manual sync is still permitted when user requests it.
    syncRuntimeService.requestSync(0, 'manual');
    await vi.advanceTimersByTimeAsync(0);
    await Promise.resolve();
    expect(testContext.runNow).toHaveBeenCalledTimes(1);
    expect(testContext.runNow).toHaveBeenCalledWith('manual');
  });

  it('serializes runNowManual behind an in-flight scheduled sync without throwing already-running', async () => {
    let resolveFirstRun!: (value: unknown) => void;
    const firstRunDeferred = new Promise((resolve) => {
      resolveFirstRun = resolve;
    });
    const manualResult = {
      pulledSegmentCount: 1,
      pulledCheckpointCount: 0,
      pushedSegmentCount: 0,
      appliedOperationCount: 2,
      publishedOperationCount: 0,
      conflictCount: 0,
      checkpointPublished: false,
      triggeredAtMs: 2_000,
    };

    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    testContext.runNow
      .mockImplementationOnce(() => firstRunDeferred)
      .mockResolvedValueOnce(manualResult);

    // Start an in-flight scheduled run.
    notifySyncLocalChangeForCommand('project_update');
    await vi.advanceTimersByTimeAsync(5_000);
    await Promise.resolve();
    expect(testContext.runNow).toHaveBeenCalledTimes(1);

    // Clicking "Sync Now" while scheduled sync is running waits and chains manual run cleanly.
    let remoteCount = 0;
    const unsubscribe = subscribeToRemoteSyncApplied(() => {
      remoteCount += 1;
    });

    const manualPromise = syncRuntimeService.runNowManual();
    await Promise.resolve();
    expect(testContext.runNow).toHaveBeenCalledTimes(1);

    resolveFirstRun({
      pulledSegmentCount: 0,
      pulledCheckpointCount: 0,
      pushedSegmentCount: 1,
      appliedOperationCount: 0,
      publishedOperationCount: 1,
      conflictCount: 0,
      checkpointPublished: false,
      triggeredAtMs: 1_500,
    });

    const resolved = await manualPromise;
    expect(resolved).toEqual(manualResult);
    expect(testContext.runNow).toHaveBeenCalledTimes(2);
    expect(remoteCount).toBe(1);
    unsubscribe();
  });

  it('respects provider recommendedPollIntervalMs for foreground focus throttling', async () => {
    testContext.getStatus.mockResolvedValue({
      ...IDLE_STATUS,
      recommendedPollIntervalMs: 300_000,
    });
    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    await vi.advanceTimersByTimeAsync(60_000);
    window.dispatchEvent(new Event('focus'));
    await vi.advanceTimersByTimeAsync(0);
    expect(testContext.runNow).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(241_000);
    window.dispatchEvent(new Event('focus'));
    await vi.advanceTimersByTimeAsync(0);
    expect(testContext.runNow).toHaveBeenCalledTimes(1);
  });

  it('does not schedule or execute background retries when syncAutoEnabled is false', async () => {
    useConfigStore.setState((state) => ({
      config: { ...state.config, syncAutoEnabled: false },
    }));
    const retryableErrorStatus: SyncStatusSnapshot = {
      ...IDLE_STATUS,
      state: 'error',
      lastError: { code: 'network', message: 'offline', retryable: true },
      nextRetryAtMs: Date.now() + 10_000,
    };
    testContext.getStatus.mockResolvedValue(retryableErrorStatus);
    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    // Advance well past nextRetryAtMs -> background retry must NOT fire.
    await vi.advanceTimersByTimeAsync(120_000);
    expect(testContext.runNow).not.toHaveBeenCalled();

    // Even after a manual sync leaves a retryable error snapshot, no background retry is armed.
    testContext.runNow.mockRejectedValueOnce(new Error('network error'));
    await expect(syncRuntimeService.runNowManual()).rejects.toThrow('network error');
    testContext.runNow.mockClear();
    await vi.advanceTimersByTimeAsync(120_000);
    expect(testContext.runNow).not.toHaveBeenCalled();
  });

  it('flushes pending config persistence before reloading remote sync config and notifies credentialsUpdated', async () => {
    const callOrder: string[] = [];
    const loadedConfig = { ...DEFAULT_CONFIG, language: 'fr' };
    const setSpy = vi.spyOn(settingsStore, 'set').mockImplementation(async () => {
      callOrder.push('flush-set');
    });
    const getSpy = vi.spyOn(settingsStore, 'get').mockImplementation(async () => {
      callOrder.push('reload-get');
      return loadedConfig as any;
    });
    const notifySpy = vi.spyOn(settingsStore, 'notifyExternalUpdate').mockResolvedValue(undefined);

    setPersistedConfigBaseline(null);
    scheduleConfigPersistence({ ...DEFAULT_CONFIG, theme: 'dark' });

    await syncRuntimeService.notifySyncResultApplied({ appliedOperationCount: 1 });

    expect(callOrder).toEqual(['flush-set', 'reload-get']);
    expect(useConfigStore.getState().config.language).toBe('fr');
    expect(notifySpy).toHaveBeenCalledWith(STORE_KEY_CONFIG, loadedConfig, {
      credentialsUpdated: true,
    });

    setSpy.mockRestore();
    getSpy.mockRestore();
    notifySpy.mockRestore();
  });

  it('does not overwrite newly scheduled local edits when sync config reload finishes later', async () => {
    const setSpy = vi.spyOn(settingsStore, 'set').mockResolvedValue(undefined);
    const getSpy = vi.spyOn(settingsStore, 'get').mockImplementation(async () => {
      scheduleConfigPersistence({ ...DEFAULT_CONFIG, theme: 'dark' });
      return { ...DEFAULT_CONFIG, language: 'fr' } as any;
    });
    const notifySpy = vi.spyOn(settingsStore, 'notifyExternalUpdate').mockResolvedValue(undefined);

    setPersistedConfigBaseline(null);
    useConfigStore.getState().setConfig({ ...DEFAULT_CONFIG, theme: 'dark' });
    await syncRuntimeService.notifySyncResultApplied({ appliedOperationCount: 1 });

    expect(useConfigStore.getState().config.theme).toBe('dark');
    expect(notifySpy).not.toHaveBeenCalled();

    // Flush leftover timer cleanly before finishing test.
    await vi.advanceTimersByTimeAsync(600);
    setPersistedConfigBaseline(null);
    setSpy.mockRestore();
    getSpy.mockRestore();
    notifySpy.mockRestore();
  });

  it('preserves higher-priority queued trigger and never delays an already-sooner run', async () => {
    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    // Queue a debounced local change, then an immediate auto trigger -> preempts delay but keeps local_change priority
    syncRuntimeService.requestSync(2_500, 'local_change');
    syncRuntimeService.requestSync(0, 'auto');
    await vi.advanceTimersByTimeAsync(0);
    await Promise.resolve();
    expect(testContext.runNow).toHaveBeenCalledTimes(1);
    expect(testContext.runNow).toHaveBeenCalledWith('local_change');

    testContext.runNow.mockClear();

    // Queue an immediate manual trigger, then a delayed local change -> does NOT delay manual or downgrade trigger
    syncRuntimeService.requestSync(0, 'manual');
    syncRuntimeService.requestSync(2_500, 'local_change');
    await vi.advanceTimersByTimeAsync(0);
    await Promise.resolve();
    expect(testContext.runNow).toHaveBeenCalledTimes(1);
    expect(testContext.runNow).toHaveBeenCalledWith('manual');
  });

  it('coalesces multiple concurrent runNowManual calls behind an in-flight sync into one follow-up run', async () => {
    let resolveFirstRun!: (value: unknown) => void;
    const firstRunDeferred = new Promise((resolve) => {
      resolveFirstRun = resolve;
    });
    const manualResult = {
      ...RUN_RESULT,
      appliedOperationCount: 4,
    };

    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    testContext.runNow
      .mockImplementationOnce(() => firstRunDeferred)
      .mockResolvedValueOnce(manualResult);

    notifySyncLocalChangeForCommand('project_update');
    await vi.advanceTimersByTimeAsync(2_500);
    await Promise.resolve();
    expect(testContext.runNow).toHaveBeenCalledTimes(1);

    // Three rapid clicks while a sync is running coalesce into a single follow-up manual run
    const p1 = syncRuntimeService.runNowManual();
    const p2 = syncRuntimeService.runNowManual();
    const p3 = syncRuntimeService.runNowManual();

    resolveFirstRun(RUN_RESULT);
    const [r1, r2, r3] = await Promise.all([p1, p2, p3]);
    expect(r1).toEqual(manualResult);
    expect(r2).toEqual(manualResult);
    expect(r3).toEqual(manualResult);
    expect(testContext.runNow).toHaveBeenCalledTimes(2);
    expect(testContext.runNow).toHaveBeenNthCalledWith(2, 'manual');
  });

  it('prevents concurrent execution when runNowManual arrives during post-run refreshStatus', async () => {
    let resolveFirstRun!: (value: unknown) => void;
    const firstRunDeferred = new Promise((resolve) => {
      resolveFirstRun = resolve;
    });
    let resolvePostRunStatus!: (value: SyncStatusSnapshot) => void;
    const postRunStatusDeferred = new Promise<SyncStatusSnapshot>((resolve) => {
      resolvePostRunStatus = resolve;
    });
    const manualResult = {
      ...RUN_RESULT,
      appliedOperationCount: 7,
    };

    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    testContext.runNow
      .mockImplementationOnce(() => firstRunDeferred)
      .mockResolvedValueOnce(manualResult);

    notifySyncLocalChangeForCommand('project_update');
    await vi.advanceTimersByTimeAsync(2_500);
    await Promise.resolve();
    expect(testContext.runNow).toHaveBeenCalledTimes(1);

    const p1 = syncRuntimeService.runNowManual();

    // Hold refreshStatus() inside executeSyncRun's finally block.
    testContext.getStatus.mockImplementationOnce(() => postRunStatusDeferred);
    resolveFirstRun(RUN_RESULT);
    await Promise.resolve();
    await Promise.resolve();

    // Click manual again while refreshStatus() is still in flight.
    const p2 = syncRuntimeService.runNowManual();
    expect(testContext.runNow).toHaveBeenCalledTimes(1);

    resolvePostRunStatus(IDLE_STATUS);
    const [r1, r2] = await Promise.all([p1, p2]);
    expect(r1).toEqual(manualResult);
    expect(r2).toEqual(manualResult);
    expect(testContext.runNow).toHaveBeenCalledTimes(2);
    expect(testContext.runNow).toHaveBeenNthCalledWith(2, 'manual');
  });

  it('rejects queued manual waiter when disposed', async () => {
    let resolveFirstRun!: (value: unknown) => void;
    const firstRunDeferred = new Promise((resolve) => {
      resolveFirstRun = resolve;
    });

    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();
    testContext.runNow.mockImplementationOnce(() => firstRunDeferred);

    notifySyncLocalChangeForCommand('project_update');
    await vi.advanceTimersByTimeAsync(2_500);
    await Promise.resolve();

    const manualPromise = syncRuntimeService.runNowManual();
    syncRuntimeService.dispose();

    await expect(manualPromise).rejects.toThrow('SyncRuntimeService disposed');
    resolveFirstRun(RUN_RESULT);
  });

  it('aborts scheduled run when disposed while awaiting refreshStatus', async () => {
    let resolveStatus!: (value: SyncStatusSnapshot) => void;
    const statusDeferred = new Promise<SyncStatusSnapshot>((resolve) => {
      resolveStatus = resolve;
    });

    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    testContext.getStatus.mockImplementationOnce(() => statusDeferred);
    syncRuntimeService.requestSync(0, 'auto');
    await vi.advanceTimersByTimeAsync(0);

    syncRuntimeService.dispose();
    resolveStatus(IDLE_STATUS);
    await Promise.resolve();
    await Promise.resolve();

    expect(testContext.runNow).not.toHaveBeenCalled();
  });

  it('allows initial_join while auto-sync is disabled and resets pendingTrigger when auto-sync turns off', async () => {
    useConfigStore.getState().setConfig({ ...DEFAULT_CONFIG, syncAutoEnabled: false });
    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    syncRuntimeService.requestSync(0, 'initial_join');
    await vi.advanceTimersByTimeAsync(0);
    await Promise.resolve();
    expect(testContext.runNow).toHaveBeenCalledTimes(1);
    expect(testContext.runNow).toHaveBeenCalledWith('initial_join');

    testContext.runNow.mockClear();
    useConfigStore.getState().setConfig({ ...DEFAULT_CONFIG, syncAutoEnabled: true });
    syncRuntimeService.requestSync(2_500, 'local_change');
    useConfigStore.getState().setConfig({ ...DEFAULT_CONFIG, syncAutoEnabled: false });
    await vi.advanceTimersByTimeAsync(3_000);
    expect(testContext.runNow).not.toHaveBeenCalled();
  });

  it('does not push back an already-immediate local_change when another local_change arrives', async () => {
    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    syncRuntimeService.requestSync(2_500, 'local_change');
    // Preempt delayed local_change to immediate execution while keeping local_change priority
    syncRuntimeService.requestSync(0, 'auto');
    // A subsequent debounced local_change before the timer fires must not delay it back to 2500ms
    syncRuntimeService.requestSync(2_500, 'local_change');

    await vi.advanceTimersByTimeAsync(0);
    await Promise.resolve();
    expect(testContext.runNow).toHaveBeenCalledTimes(1);
    expect(testContext.runNow).toHaveBeenCalledWith('local_change');
  });

  it('ignores late runSyncNow completion after dispose without reloading or overwriting state', async () => {
    let resolveRun!: (value: unknown) => void;
    const runDeferred = new Promise((resolve) => {
      resolveRun = resolve;
    });
    const reloadSpy = vi.spyOn(syncRuntimeService, 'notifySyncResultApplied');

    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();
    testContext.getStatus.mockClear();
    reloadSpy.mockClear();
    testContext.runNow.mockImplementationOnce(() => runDeferred);

    syncRuntimeService.requestSync(0, 'auto');
    await vi.advanceTimersByTimeAsync(0);
    await Promise.resolve();
    expect(testContext.runNow).toHaveBeenCalledTimes(1);
    testContext.getStatus.mockClear();
    reloadSpy.mockClear();

    syncRuntimeService.dispose();
    resolveRun({ ...RUN_RESULT, appliedOperationCount: 5 });
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();

    expect(reloadSpy).not.toHaveBeenCalled();
    expect(testContext.getStatus).not.toHaveBeenCalled();
    reloadSpy.mockRestore();
  });

  it('ignores late refreshStatus completion after dispose without updating state or arming retry timer', async () => {
    let resolveStatus!: (value: SyncStatusSnapshot) => void;
    const statusDeferred = new Promise<SyncStatusSnapshot>((resolve) => {
      resolveStatus = resolve;
    });

    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    testContext.getStatus.mockImplementationOnce(() => statusDeferred);
    const refreshPromise = syncRuntimeService.refreshStatus();
    syncRuntimeService.dispose();

    const retrySnapshot: SyncStatusSnapshot = {
      ...IDLE_STATUS,
      state: 'error',
      lastError: {
        code: 'network',
        message: 'offline',
        retryable: true,
      },
      nextRetryAtMs: Date.now() + 5_000,
    };
    resolveStatus(retrySnapshot);
    expect(await refreshPromise).toBeNull();
    expect(useSyncStatusStore.getState().snapshot.state).toBe('idle');

    await vi.advanceTimersByTimeAsync(10_000);
    expect(testContext.runNow).not.toHaveBeenCalled();
  });

  it('allows initial_join to bypass non-retryable error and backoff delay', async () => {
    const errorSnapshot: SyncStatusSnapshot = {
      ...IDLE_STATUS,
      state: 'error',
      lastError: {
        code: 'auth',
        message: 'token expired',
        retryable: false,
      },
      nextRetryAtMs: Date.now() + 60_000,
    };
    testContext.getStatus.mockResolvedValue(errorSnapshot);
    useSyncStatusStore.getState().setSnapshot(errorSnapshot);

    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    syncRuntimeService.requestSync(0, 'initial_join');
    await vi.advanceTimersByTimeAsync(0);
    await Promise.resolve();

    expect(testContext.runNow).toHaveBeenCalledTimes(1);
    expect(testContext.runNow).toHaveBeenCalledWith('initial_join');
  });

  it('preserves queued initial_join trigger when runNowManual starts while idle', async () => {
    useConfigStore.getState().setConfig({ ...DEFAULT_CONFIG, syncAutoEnabled: false });
    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    syncRuntimeService.requestSync(2_500, 'initial_join');
    await syncRuntimeService.runNowManual();

    expect(testContext.runNow).toHaveBeenCalledTimes(1);
    expect(testContext.runNow).toHaveBeenCalledWith('initial_join');
  });

  it('aborts runScheduledSync if auto sync is disabled while refreshing status', async () => {
    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();

    let resolveStatus!: (value: SyncStatusSnapshot) => void;
    const statusDeferred = new Promise<SyncStatusSnapshot>((resolve) => {
      resolveStatus = resolve;
    });
    testContext.getStatus.mockImplementationOnce(() => statusDeferred);

    syncRuntimeService.requestSync(0, 'local_change');
    await vi.advanceTimersByTimeAsync(0);

    // Disable auto sync while refreshStatus inside runScheduledSync is still pending.
    useConfigStore.getState().setConfig({ ...DEFAULT_CONFIG, syncAutoEnabled: false });
    resolveStatus(IDLE_STATUS);
    await Promise.resolve();
    await Promise.resolve();

    expect(testContext.runNow).not.toHaveBeenCalled();
  });

  it('clears retry timer armed during refreshStatus before executing an exempt run', async () => {
    const retrySnapshot: SyncStatusSnapshot = {
      ...IDLE_STATUS,
      state: 'error',
      lastError: {
        code: 'network',
        message: 'temporary failure',
        retryable: true,
      },
      nextRetryAtMs: Date.now() + 5_000,
    };
    syncRuntimeService.init();
    await flushStartup();
    testContext.runNow.mockClear();
    testContext.getStatus.mockResolvedValueOnce(retrySnapshot);
    testContext.getStatus.mockResolvedValue(IDLE_STATUS);

    syncRuntimeService.requestSync(0, 'manual');
    await vi.advanceTimersByTimeAsync(0);
    await Promise.resolve();
    await Promise.resolve();

    expect(testContext.runNow).toHaveBeenCalledTimes(1);
    expect(testContext.runNow).toHaveBeenCalledWith('manual');

    // Advance past the 5s retry delay armed during runScheduledSync's refreshStatus;
    // no stale retry timer should fire.
    await vi.advanceTimersByTimeAsync(6_000);
    expect(testContext.runNow).toHaveBeenCalledTimes(1);
  });
});
