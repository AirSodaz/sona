import { type ITransport, TauriCommand } from '../platform';
import { useAutomationStore } from '../stores/automationStore';
import { useBatchQueueStore } from '../stores/batchQueueStore';
import { useConfigStore } from '../stores/configStore';
import { useHistoryStore } from '../stores/historyStore';
import { useProjectStore } from '../stores/projectStore';
import { useSyncStatusStore } from '../stores/syncStatusStore';
import { useTranscriptRuntimeStore } from '../stores/transcriptRuntimeStore';
import { useTranscriptSessionStore } from '../stores/transcriptSessionStore';
import type { AppConfig } from '../types/config';
import type { SyncActivityTrigger, SyncRunResult, SyncStatusSnapshot } from '../types/sync';
import { logger } from '../utils/logger';
import {
  flushConfigPersistence,
  hasPendingConfigPersistence,
  setPersistedConfigBaseline,
} from './configPersistenceService';
import { STORE_KEY_CONFIG, settingsStore } from './storageService';
import { notifyRemoteSyncApplied, subscribeToSyncLocalChanges } from './syncLocalChangeBus';
import { getSyncStatus, runSyncNow } from './syncOperations';
import { TauriEvent } from './tauri/events';
import { emit, listen } from './tauri/platform/events';

export interface SyncRuntimeServicePorts {
  getSyncStatus?: () => Promise<SyncStatusSnapshot>;
  runSyncNow?: (trigger?: SyncActivityTrigger) => Promise<SyncRunResult>;
  reloadLocalData?: () => Promise<void>;
  subscribeToSyncLocalChanges?: (callback: () => void) => () => void;
  transport?: ITransport;
}

export const LOCAL_CHANGE_DEBOUNCE_MS = 2_500;
export const PERIODIC_SYNC_INTERVAL_ACTIVE_MS = 5 * 60 * 1_000;
export const PERIODIC_SYNC_INTERVAL_BACKGROUND_MS = 15 * 60 * 1_000;
export const MIN_FOREGROUND_SYNC_INTERVAL_MS = 15_000;
export const HEARTBEAT_INTERVAL_MS = 10_000;

const TRIGGER_PRIORITY: Record<SyncActivityTrigger, number> = {
  auto: 1,
  foreground: 2,
  local_change: 3,
  manual: 4,
  initial_join: 5,
};

function mergeTriggerPriority(
  existing: SyncActivityTrigger,
  incoming: SyncActivityTrigger
): SyncActivityTrigger {
  return TRIGGER_PRIORITY[incoming] >= TRIGGER_PRIORITY[existing] ? incoming : existing;
}

function isPolicyExemptTrigger(trigger: SyncActivityTrigger): boolean {
  return trigger === 'manual' || trigger === 'initial_join';
}

interface PendingManualWaiter {
  promise: Promise<SyncRunResult>;
  resolve: (result: SyncRunResult) => void;
  reject: (error: unknown) => void;
}

export class SyncRuntimeService {
  constructor(private readonly ports?: SyncRuntimeServicePorts) {}
  private started = false;
  private running = false;
  private queued = false;
  private pendingTrigger: SyncActivityTrigger = 'auto';
  private pendingLocalChangeDebounceable = false;
  private scheduledRunAtMs: number | null = null;
  private pendingManualWaiter: PendingManualWaiter | null = null;
  private disposeGeneration = 0;
  private lastSyncAtMs = 0;
  private syncTimer: ReturnType<typeof setTimeout> | null = null;
  private heartbeatTimer: ReturnType<typeof setInterval> | null = null;
  private unsubscribers: Array<() => void> = [];

  init(): void {
    if (this.started) {
      return;
    }
    this.started = true;
    this.unsubscribers.push(
      (this.ports?.subscribeToSyncLocalChanges ?? subscribeToSyncLocalChanges)(() =>
        this.requestSync(LOCAL_CHANGE_DEBOUNCE_MS, 'local_change')
      ),
      useTranscriptRuntimeStore.subscribe((state, previous) => {
        if (previous.isRecording && !state.isRecording) {
          this.flushQueuedSync();
        }
      }),
      useTranscriptSessionStore.subscribe((state, previous) => {
        if (previous.editingSegmentId !== null && state.editingSegmentId === null) {
          this.flushQueuedSync();
        }
      }),
      useBatchQueueStore.subscribe((state, previous) => {
        if (this.isQueueBusy(previous) && !this.isQueueBusy(state)) {
          this.flushQueuedSync();
        }
      }),
      useConfigStore.subscribe((state, previous) => {
        if (
          previous.config.syncAutoEnabled !== state.config.syncAutoEnabled &&
          state.config.syncAutoEnabled === false &&
          !isPolicyExemptTrigger(this.pendingTrigger)
        ) {
          this.clearSyncTimer();
          this.queued = false;
          this.pendingTrigger = 'auto';
          this.pendingLocalChangeDebounceable = false;
        }
      })
    );

    if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
      let disposed = false;
      let resolvedUnlisten: (() => void) | null = null;
      this.unsubscribers.push(() => {
        disposed = true;
        resolvedUnlisten?.();
      });
      void listen(TauriEvent.sync.localChange, () => {
        this.requestSync(LOCAL_CHANGE_DEBOUNCE_MS, 'local_change');
      })
        .then((unlisten) => {
          if (disposed) {
            unlisten();
          } else {
            resolvedUnlisten = unlisten;
          }
        })
        .catch(() => {
          // Ignore when Tauri event runtime is unavailable.
        });
    }

    if (typeof window !== 'undefined') {
      const requestForegroundSync = () => {
        const minForegroundMs = Math.max(
          MIN_FOREGROUND_SYNC_INTERVAL_MS,
          useSyncStatusStore.getState().snapshot.recommendedPollIntervalMs ?? 0
        );
        if (Date.now() - this.lastSyncAtMs >= minForegroundMs) {
          this.requestSync(0, 'foreground');
        }
      };
      const requestVisibleSync = () => {
        if (document.visibilityState === 'visible') {
          requestForegroundSync();
        }
      };
      const handleOnline = () => {
        void this.refreshStatus().then((snapshot) => {
          if (snapshot && this.isAutoSyncEnabled()) {
            this.requestSync(0, 'auto');
          }
        });
      };
      window.addEventListener('focus', requestForegroundSync);
      window.addEventListener('online', handleOnline);
      document.addEventListener('visibilitychange', requestVisibleSync);
      this.unsubscribers.push(() => {
        window.removeEventListener('focus', requestForegroundSync);
        window.removeEventListener('online', handleOnline);
        document.removeEventListener('visibilitychange', requestVisibleSync);
      });
    }

    this.heartbeatTimer = setInterval(() => {
      this.checkPeriodicSync();
    }, HEARTBEAT_INTERVAL_MS);
    void this.refreshStatus().then((snapshot) => {
      if (snapshot && this.isAutoSyncEnabled()) {
        this.requestSync(0, 'auto');
      }
    });
  }

  dispose(): void {
    const manualWaiter = this.pendingManualWaiter;
    this.pendingManualWaiter = null;
    this.disposeGeneration += 1;
    this.clearSyncTimer();
    if (this.heartbeatTimer) {
      clearInterval(this.heartbeatTimer);
      this.heartbeatTimer = null;
    }
    this.unsubscribers.splice(0).forEach((unsubscribe) => {
      unsubscribe();
    });
    this.started = false;
    this.running = false;
    this.queued = false;
    this.pendingTrigger = 'auto';
    this.pendingLocalChangeDebounceable = false;
    this.lastSyncAtMs = 0;
    manualWaiter?.reject(new Error('SyncRuntimeService disposed'));
  }

  async refreshStatus(): Promise<SyncStatusSnapshot | null> {
    const runGeneration = this.disposeGeneration;
    try {
      const snapshot = this.ports?.getSyncStatus
        ? await this.ports.getSyncStatus()
        : this.ports?.transport
          ? await this.ports.transport.invoke<SyncStatusSnapshot>(TauriCommand.sync.getStatus)
          : await getSyncStatus();
      if (runGeneration !== this.disposeGeneration) {
        return null;
      }
      useSyncStatusStore.getState().setSnapshot(snapshot);
      if (snapshot.lastSuccessAtMs && this.lastSyncAtMs === 0) {
        this.lastSyncAtMs = snapshot.lastSuccessAtMs;
      }
      if (this.isAutoSyncEnabled()) {
        this.scheduleRetry(snapshot);
      }
      return snapshot;
    } catch (error) {
      if (runGeneration !== this.disposeGeneration) {
        return null;
      }
      logger.warn('[Sync] Failed to load status:', error);
      useSyncStatusStore.setState({ isLoaded: true });
      return null;
    }
  }

  requestSync(delayMs = LOCAL_CHANGE_DEBOUNCE_MS, trigger: SyncActivityTrigger = 'auto'): void {
    if (!isPolicyExemptTrigger(trigger) && !this.isAutoSyncEnabled()) {
      return;
    }
    const previousTrigger = this.queued ? this.pendingTrigger : null;
    const mergedTrigger = previousTrigger
      ? mergeTriggerPriority(previousTrigger, trigger)
      : trigger;
    this.pendingTrigger = mergedTrigger;
    this.queued = true;

    // Never cancel an in-flight run; the coalesced trigger drains in finally.
    if (this.running) {
      return;
    }
    if (this.isBusinessBusy() || !this.isOnline()) {
      return;
    }
    const snapshot = useSyncStatusStore.getState().snapshot;
    if (
      snapshot.state === 'disabled' ||
      snapshot.state === 'locked' ||
      snapshot.state === 'paused' ||
      (snapshot.state === 'error' &&
        snapshot.lastError &&
        !snapshot.lastError.retryable &&
        !isPolicyExemptTrigger(mergedTrigger))
    ) {
      return;
    }
    const retryDelay =
      !isPolicyExemptTrigger(mergedTrigger) && snapshot.nextRetryAtMs
        ? Math.max(0, snapshot.nextRetryAtMs - Date.now())
        : 0;
    const desiredDelayMs = Math.max(delayMs, retryDelay);
    const desiredRunAtMs = Date.now() + desiredDelayMs;

    const isLocalChangeDebounceReset =
      previousTrigger === 'local_change' &&
      trigger === 'local_change' &&
      this.pendingLocalChangeDebounceable &&
      delayMs > 0;
    if (
      this.syncTimer === null ||
      isLocalChangeDebounceReset ||
      desiredRunAtMs < (this.scheduledRunAtMs ?? Number.POSITIVE_INFINITY)
    ) {
      this.pendingLocalChangeDebounceable = mergedTrigger === 'local_change' && desiredDelayMs > 0;
      this.armSyncTimer(desiredDelayMs);
    }
  }

  private clearSyncTimer(): void {
    if (this.syncTimer) {
      clearTimeout(this.syncTimer);
      this.syncTimer = null;
    }
    this.scheduledRunAtMs = null;
  }

  private armSyncTimer(delayMs: number): void {
    this.clearSyncTimer();
    this.scheduledRunAtMs = Date.now() + delayMs;
    this.syncTimer = setTimeout(() => {
      this.syncTimer = null;
      this.scheduledRunAtMs = null;
      void this.runScheduledSync();
    }, delayMs);
  }

  async runNowManual(): Promise<SyncRunResult> {
    this.clearSyncTimer();
    if (this.running) {
      this.pendingTrigger = mergeTriggerPriority(
        this.queued ? this.pendingTrigger : 'auto',
        'manual'
      );
      this.queued = true;
      if (!this.pendingManualWaiter) {
        let resolve!: (result: SyncRunResult) => void;
        let reject!: (error: unknown) => void;
        const promise = new Promise<SyncRunResult>((res, rej) => {
          resolve = res;
          reject = rej;
        });
        this.pendingManualWaiter = { promise, resolve, reject };
      }
      return this.pendingManualWaiter.promise;
    }

    const nextTrigger = mergeTriggerPriority(this.queued ? this.pendingTrigger : 'auto', 'manual');
    const previousSnapshot = useSyncStatusStore.getState().snapshot;
    return this.executeSyncRun(nextTrigger, previousSnapshot, { throwOnError: true });
  }

  private async runScheduledSync(): Promise<void> {
    if (!isPolicyExemptTrigger(this.pendingTrigger) && !this.isAutoSyncEnabled()) {
      this.queued = false;
      this.pendingTrigger = 'auto';
      this.pendingLocalChangeDebounceable = false;
      return;
    }
    if (this.running || this.isBusinessBusy() || !this.isOnline()) {
      this.queued = true;
      return;
    }
    const runGeneration = this.disposeGeneration;
    const snapshot = await this.refreshStatus();
    if (runGeneration !== this.disposeGeneration || this.running) {
      // Disposed or another run (e.g. runNowManual) took over while we refreshed status.
      return;
    }
    if (this.isBusinessBusy() || !this.isOnline()) {
      this.queued = true;
      return;
    }
    const trigger = this.pendingTrigger;
    if (!isPolicyExemptTrigger(trigger) && !this.isAutoSyncEnabled()) {
      this.queued = false;
      this.pendingTrigger = 'auto';
      this.pendingLocalChangeDebounceable = false;
      return;
    }
    if (!snapshot || !this.canRun(snapshot, trigger)) {
      this.queued = false;
      this.pendingTrigger = 'auto';
      this.pendingLocalChangeDebounceable = false;
      return;
    }
    if (
      !isPolicyExemptTrigger(trigger) &&
      snapshot.nextRetryAtMs &&
      snapshot.nextRetryAtMs > Date.now()
    ) {
      this.armSyncTimer(snapshot.nextRetryAtMs - Date.now());
      return;
    }

    this.clearSyncTimer();
    await this.executeSyncRun(trigger, snapshot, { throwOnError: false });
  }

  private async executeSyncRun(
    trigger: SyncActivityTrigger,
    snapshot: SyncStatusSnapshot,
    options: { throwOnError: boolean }
  ): Promise<SyncRunResult> {
    const runGeneration = this.disposeGeneration;
    this.running = true;
    this.queued = false;
    this.pendingTrigger = 'auto';
    this.pendingLocalChangeDebounceable = false;
    if (snapshot.state !== 'disabled') {
      useSyncStatusStore.getState().setSnapshot({ ...snapshot, state: 'syncing' });
    }

    try {
      await flushConfigPersistence();
      if (runGeneration !== this.disposeGeneration) {
        if (options.throwOnError) {
          throw new Error('SyncRuntimeService disposed');
        }
        return {
          pulledSegmentCount: 0,
          pulledCheckpointCount: 0,
          pushedSegmentCount: 0,
          appliedOperationCount: 0,
          publishedOperationCount: 0,
          conflictCount: 0,
          checkpointPublished: false,
        };
      }
      const result = this.ports?.runSyncNow
        ? await this.ports.runSyncNow(trigger)
        : this.ports?.transport
          ? await this.ports.transport.invoke<SyncRunResult>(TauriCommand.sync.runNow, {
              trigger,
            })
          : await runSyncNow(trigger);
      if (runGeneration === this.disposeGeneration) {
        this.lastSyncAtMs = Date.now();
        useSyncStatusStore.getState().setLastRunResult(result);
        await this.notifySyncResultApplied(result);
      }
      return result;
    } catch (error) {
      if (options.throwOnError) {
        throw error;
      }
      if (runGeneration === this.disposeGeneration) {
        logger.warn('[Sync] Scheduled run failed:', error);
      }
      return {
        pulledSegmentCount: 0,
        pulledCheckpointCount: 0,
        pushedSegmentCount: 0,
        appliedOperationCount: 0,
        publishedOperationCount: 0,
        conflictCount: 0,
        checkpointPublished: false,
      };
    } finally {
      if (runGeneration === this.disposeGeneration) {
        // Keep `this.running` true across refreshStatus so concurrent callers cannot slip into
        // the single queue before drainSingleQueue decides whether to chain or release.
        const refreshed = await this.refreshStatus();
        if (runGeneration === this.disposeGeneration) {
          if (refreshed?.lastSuccessAtMs) {
            this.lastSyncAtMs = Math.max(this.lastSyncAtMs, refreshed.lastSuccessAtMs);
          }
          this.drainSingleQueue(refreshed);
        }
      }
    }
  }

  private drainSingleQueue(refreshed: SyncStatusSnapshot | null): void {
    const manualWaiter = this.pendingManualWaiter;
    if (manualWaiter) {
      const nextTrigger = mergeTriggerPriority(
        this.queued ? this.pendingTrigger : 'auto',
        'manual'
      );
      this.pendingManualWaiter = null;
      this.queued = false;
      this.pendingTrigger = 'auto';
      this.pendingLocalChangeDebounceable = false;
      this.clearSyncTimer();
      const nextSnapshot = refreshed ?? useSyncStatusStore.getState().snapshot;
      void this.executeSyncRun(nextTrigger, nextSnapshot, { throwOnError: true }).then(
        manualWaiter.resolve,
        manualWaiter.reject
      );
      return;
    }

    this.running = false;

    if (this.queued) {
      const nextTrigger = this.pendingTrigger;
      this.queued = false;
      this.pendingTrigger = 'auto';
      this.pendingLocalChangeDebounceable = false;
      if (isPolicyExemptTrigger(nextTrigger) || this.isAutoSyncEnabled()) {
        const nextDelay =
          nextTrigger === 'manual' || nextTrigger === 'foreground' || nextTrigger === 'initial_join'
            ? 0
            : LOCAL_CHANGE_DEBOUNCE_MS;
        this.requestSync(nextDelay, nextTrigger);
      }
      return;
    }

    if ((refreshed?.pendingOperationCount ?? 0) > 0 && this.isAutoSyncEnabled()) {
      this.requestSync(LOCAL_CHANGE_DEBOUNCE_MS, 'auto');
    }
  }

  private checkPeriodicSync(): void {
    if (
      !this.isAutoSyncEnabled() ||
      this.running ||
      this.syncTimer !== null ||
      this.isBusinessBusy() ||
      !this.isOnline()
    ) {
      return;
    }
    const snapshot = useSyncStatusStore.getState().snapshot;
    if (!this.canRun(snapshot)) {
      return;
    }

    const now = Date.now();
    // If an error occurred with a retry timestamp that has arrived, retry now
    if (snapshot.state === 'error') {
      if (snapshot.nextRetryAtMs && now >= snapshot.nextRetryAtMs) {
        this.requestSync(0, 'auto');
      }
      return;
    }

    // If pending operations exist and not running/scheduled, sync
    if ((snapshot.pendingOperationCount ?? 0) > 0) {
      this.requestSync(LOCAL_CHANGE_DEBOUNCE_MS, 'local_change');
      return;
    }

    // Periodic pull: check if interval has elapsed since last sync
    const configuredMinutes = useConfigStore.getState().config.syncIntervalMinutes ?? 5;
    const activeMs = Math.max(
      Math.max(1, configuredMinutes) * 60_000,
      snapshot.recommendedPollIntervalMs ?? 0
    );
    const backgroundMs = Math.max(activeMs * 3, PERIODIC_SYNC_INTERVAL_BACKGROUND_MS);
    const interval = this.isDocumentVisible() ? activeMs : backgroundMs;

    if (now - this.lastSyncAtMs >= interval) {
      this.requestSync(0, 'auto');
    }
  }

  private isAutoSyncEnabled(): boolean {
    return useConfigStore.getState().config.syncAutoEnabled !== false;
  }

  private scheduleRetry(snapshot: SyncStatusSnapshot): void {
    if (snapshot.state === 'error' && snapshot.lastError?.retryable && snapshot.nextRetryAtMs) {
      const delay = Math.max(0, snapshot.nextRetryAtMs - Date.now());
      if (!this.syncTimer) {
        this.armSyncTimer(delay);
      }
    }
  }

  private flushQueuedSync(): void {
    if (this.queued) {
      this.requestSync(0, this.pendingTrigger);
    }
  }

  private canRun(snapshot: SyncStatusSnapshot, trigger: SyncActivityTrigger = 'auto'): boolean {
    return (
      snapshot.state === 'idle' ||
      (snapshot.state === 'error' &&
        (Boolean(snapshot.lastError?.retryable) || isPolicyExemptTrigger(trigger)))
    );
  }

  private isBusinessBusy(): boolean {
    return (
      useTranscriptRuntimeStore.getState().isRecording ||
      Boolean(useTranscriptSessionStore.getState().editingSegmentId) ||
      this.isQueueBusy(useBatchQueueStore.getState())
    );
  }

  private isQueueBusy(state: ReturnType<typeof useBatchQueueStore.getState>): boolean {
    return (
      state.isQueueProcessing ||
      state.queueItems.some((item) => item.status === 'pending' || item.status === 'processing')
    );
  }

  async notifySyncResultApplied(
    result?: Pick<SyncRunResult, 'appliedOperationCount'>
  ): Promise<void> {
    if (result && result.appliedOperationCount <= 0) {
      return;
    }
    await this.reloadLocalDataAfterRemoteSync();
    notifyRemoteSyncApplied();
  }

  private async reloadLocalDataAfterRemoteSync(): Promise<void> {
    if (this.ports?.reloadLocalData) {
      await this.ports.reloadLocalData();
      return;
    }
    try {
      await flushConfigPersistence().catch((error) => {
        logger.warn('[Sync] Failed to flush pending config before remote sync reload:', error);
      });
      const config = await settingsStore.get<AppConfig>(STORE_KEY_CONFIG);
      if (config && !hasPendingConfigPersistence()) {
        useConfigStore.getState().replaceConfig(config);
        setPersistedConfigBaseline(config);
        await settingsStore.notifyExternalUpdate(STORE_KEY_CONFIG, config, {
          credentialsUpdated: true,
        });
        await emit('asr-config-updated').catch(() => undefined);
      }
    } catch (error) {
      logger.warn('[Sync] Failed to reload config after sync:', error);
    }
    try {
      await Promise.all([
        useProjectStore.getState().loadProjects(),
        useHistoryStore.getState().loadItems(),
      ]);
    } catch (error) {
      logger.warn('[Sync] Failed to reload library stores after sync:', error);
    }
    try {
      const automationStore = useAutomationStore.getState();
      if (automationStore.isLoaded) {
        await automationStore.loadAndStart();
      }
    } catch (error) {
      logger.warn('[Sync] Failed to reload automation rules after sync:', error);
    }
  }

  private isOnline(): boolean {
    return typeof navigator === 'undefined' || navigator.onLine !== false;
  }

  private isDocumentVisible(): boolean {
    return typeof document === 'undefined' || document.visibilityState !== 'hidden';
  }
}

export const syncRuntimeService = new SyncRuntimeService();
