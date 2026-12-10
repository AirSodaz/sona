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

export class SyncRuntimeService {
  constructor(private readonly ports?: SyncRuntimeServicePorts) {}
  private started = false;
  private running = false;
  private queued = false;
  private activeRunPromise: Promise<void> | null = null;
  private pendingTrigger: SyncActivityTrigger = 'auto';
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
          this.syncTimer
        ) {
          clearTimeout(this.syncTimer);
          this.syncTimer = null;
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
    if (this.syncTimer) {
      clearTimeout(this.syncTimer);
      this.syncTimer = null;
    }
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
    this.activeRunPromise = null;
    this.lastSyncAtMs = 0;
  }

  async refreshStatus(): Promise<SyncStatusSnapshot | null> {
    try {
      const snapshot = this.ports?.getSyncStatus
        ? await this.ports.getSyncStatus()
        : this.ports?.transport
          ? await this.ports.transport.invoke<SyncStatusSnapshot>(TauriCommand.sync.getStatus)
          : await getSyncStatus();
      useSyncStatusStore.getState().setSnapshot(snapshot);
      if (snapshot.lastSuccessAtMs && this.lastSyncAtMs === 0) {
        this.lastSyncAtMs = snapshot.lastSuccessAtMs;
      }
      if (this.isAutoSyncEnabled()) {
        this.scheduleRetry(snapshot);
      }
      return snapshot;
    } catch (error) {
      logger.warn('[Sync] Failed to load status:', error);
      useSyncStatusStore.setState({ isLoaded: true });
      return null;
    }
  }

  requestSync(delayMs = LOCAL_CHANGE_DEBOUNCE_MS, trigger: SyncActivityTrigger = 'auto'): void {
    if (trigger !== 'manual' && !this.isAutoSyncEnabled()) {
      return;
    }
    if (!this.queued || this.pendingTrigger !== 'manual' || trigger === 'manual') {
      this.pendingTrigger = trigger;
    }
    this.queued = true;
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
        trigger !== 'manual')
    ) {
      return;
    }
    const retryDelay =
      trigger !== 'manual' && snapshot.nextRetryAtMs
        ? Math.max(0, snapshot.nextRetryAtMs - Date.now())
        : 0;
    this.armSyncTimer(Math.max(delayMs, retryDelay));
  }
  private armSyncTimer(delayMs: number): void {
    if (this.syncTimer) {
      clearTimeout(this.syncTimer);
      this.syncTimer = null;
    }
    this.syncTimer = setTimeout(() => {
      this.syncTimer = null;
      void this.runScheduledSync();
    }, delayMs);
  }

  async runNowManual(): Promise<SyncRunResult> {
    if (this.syncTimer) {
      clearTimeout(this.syncTimer);
      this.syncTimer = null;
    }
    while (this.activeRunPromise) {
      await this.activeRunPromise.catch(() => undefined);
    }
    const previousSnapshot = useSyncStatusStore.getState().snapshot;
    this.running = true;
    this.queued = false;
    if (previousSnapshot.state !== 'disabled') {
      useSyncStatusStore.getState().setSnapshot({ ...previousSnapshot, state: 'syncing' });
    }
    const runPromise = (async () => {
      try {
        await flushConfigPersistence();
        const result = this.ports?.runSyncNow
          ? await this.ports.runSyncNow('manual')
          : this.ports?.transport
            ? await this.ports.transport.invoke<SyncRunResult>(TauriCommand.sync.runNow, {
                trigger: 'manual',
              })
            : await runSyncNow('manual');
        this.lastSyncAtMs = Date.now();
        useSyncStatusStore.getState().setLastRunResult(result);
        await this.notifySyncResultApplied(result);
        return result;
      } finally {
        this.running = false;
        this.activeRunPromise = null;
        const refreshed = await this.refreshStatus();
        if (refreshed?.lastSuccessAtMs) {
          this.lastSyncAtMs = Math.max(this.lastSyncAtMs, refreshed.lastSuccessAtMs);
        }
        if (
          (this.queued || (refreshed?.pendingOperationCount ?? 0) > 0) &&
          this.isAutoSyncEnabled()
        ) {
          this.requestSync(LOCAL_CHANGE_DEBOUNCE_MS, 'auto');
        }
      }
    })();
    this.activeRunPromise = runPromise.then(
      () => undefined,
      () => undefined
    );
    return runPromise;
  }

  private async runScheduledSync(): Promise<void> {
    if (this.pendingTrigger !== 'manual' && !this.isAutoSyncEnabled()) {
      this.queued = false;
      return;
    }
    if (this.running || this.isBusinessBusy() || !this.isOnline()) {
      this.queued = true;
      return;
    }
    const snapshot = await this.refreshStatus();
    if (this.running || this.isBusinessBusy() || !this.isOnline()) {
      this.queued = true;
      return;
    }
    const trigger = this.pendingTrigger;
    if (!snapshot || !this.canRun(snapshot, trigger)) {
      return;
    }
    if (trigger !== 'manual' && snapshot.nextRetryAtMs && snapshot.nextRetryAtMs > Date.now()) {
      this.armSyncTimer(snapshot.nextRetryAtMs - Date.now());
      return;
    }

    this.running = true;
    this.queued = false;
    useSyncStatusStore.getState().setSnapshot({ ...snapshot, state: 'syncing' });
    const runPromise = (async () => {
      try {
        await flushConfigPersistence();
        const result = this.ports?.runSyncNow
          ? await this.ports.runSyncNow(trigger)
          : this.ports?.transport
            ? await this.ports.transport.invoke<SyncRunResult>(TauriCommand.sync.runNow, {
                trigger,
              })
            : await runSyncNow(trigger);
        this.lastSyncAtMs = Date.now();
        useSyncStatusStore.getState().setLastRunResult(result);
        await this.notifySyncResultApplied(result);
      } catch (error) {
        logger.warn('[Sync] Scheduled run failed:', error);
      } finally {
        this.running = false;
        this.activeRunPromise = null;
        const refreshed = await this.refreshStatus();
        if (refreshed?.lastSuccessAtMs) {
          this.lastSyncAtMs = Math.max(this.lastSyncAtMs, refreshed.lastSuccessAtMs);
        }
        if (
          (this.queued || (refreshed?.pendingOperationCount ?? 0) > 0) &&
          this.isAutoSyncEnabled()
        ) {
          this.requestSync(LOCAL_CHANGE_DEBOUNCE_MS, 'auto');
        }
      }
    })();
    this.activeRunPromise = runPromise;
    await runPromise;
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
      this.requestSync(0);
    }
  }

  private canRun(snapshot: SyncStatusSnapshot, trigger: SyncActivityTrigger = 'auto'): boolean {
    return (
      snapshot.state === 'idle' ||
      (snapshot.state === 'error' &&
        (Boolean(snapshot.lastError?.retryable) || trigger === 'manual'))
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
