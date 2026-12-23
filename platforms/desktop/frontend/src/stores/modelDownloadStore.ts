import { create } from 'zustand';
import { parseDownloadProgressPayload } from '../services/modelDownloadService';
import {
  cancelDownload as tauriCancelDownload,
  listActiveDownloads as tauriListActiveDownloads,
} from '../services/tauri/app';
import { TauriEvent } from '../services/tauri/events';
import { listen, type UnlistenFn } from '../services/tauri/platform/events';
import {
  type ActiveDownloadSnapshot,
  type DownloadStatusEventPayload,
  PRESET_MODELS_MAP,
} from '../types/modelCatalog';
import { logger } from '../utils/logger';

export type ModelDownloadType = 'asr' | 'llm' | 'companion' | 'other';
export type ModelDownloadStatus = 'queued' | 'downloading' | 'completed' | 'failed' | 'cancelled';
export type ModelDownloadSource = 'frontend' | 'backend';

export function isActiveModelDownloadStatus(status?: ModelDownloadStatus): boolean {
  return status === 'queued' || status === 'downloading';
}

export interface ModelDownloadItem {
  id: string; // downloadId or modelId
  modelId: string;
  modelName: string;
  modelType: ModelDownloadType;
  status: ModelDownloadStatus;
  progress: number;
  downloadedBytes?: number;
  totalBytes?: number;
  speed?: string;
  statusText?: string;
  error?: string;
  timestamp: number;
  downloadId: string;
  source?: ModelDownloadSource;
  onRetry?: () => Promise<void> | void;
  onCancel?: () => void;
}

export interface StartDownloadParams {
  modelId: string;
  modelName: string;
  modelType?: ModelDownloadType;
  downloadId: string;
  source?: ModelDownloadSource;
  onRetry?: () => Promise<void> | void;
  onCancel?: () => void;
}

interface ModelDownloadState {
  downloads: Record<string, ModelDownloadItem>;
  catalogRevision: number;
  startDownload: (params: StartDownloadParams) => void;
  updateProgress: (
    identifier: string,
    update: {
      progress: number;
      downloadedBytes?: number;
      totalBytes?: number;
      speed?: string;
      statusText?: string;
    }
  ) => void;
  completeDownload: (modelId: string, downloadId?: string) => void;
  failDownload: (modelId: string, error?: string, downloadId?: string) => void;
  cancelDownload: (modelId: string, downloadId?: string) => Promise<boolean>;
  syncActiveDownloads: () => Promise<void>;
  hydrateBackendDownload: (snapshot: ActiveDownloadSnapshot) => void;
  applyBackendStatus: (payload: DownloadStatusEventPayload) => void;
  dismissDownload: (modelId: string) => void;
  clearCompleted: () => void;
  clearAllNonActive: () => void;
}

let unlistenProgress: UnlistenFn | null = null;
let unlistenStatus: UnlistenFn | null = null;
let listenerPromise: Promise<void> | null = null;
let listenerGeneration = 0;

interface ProgressSample {
  lastTime: number;
  lastDownloadedBytes: number;
}
const progressSamples = new Map<string, ProgressSample>();
const settledDownloadIds = new Set<string>();
const MAX_SETTLED_DOWNLOAD_IDS = 200;

function markDownloadSettled(downloadId?: string): void {
  if (!downloadId) return;
  if (settledDownloadIds.size >= MAX_SETTLED_DOWNLOAD_IDS) {
    const oldest = settledDownloadIds.values().next().value;
    if (oldest !== undefined) {
      settledDownloadIds.delete(oldest);
    }
  }
  settledDownloadIds.add(downloadId);
}

export function resolveModelDownloadMeta(modelId: string): {
  modelName: string;
  modelType: ModelDownloadType;
} {
  const preset = PRESET_MODELS_MAP.get(modelId);
  if (!preset) {
    return { modelName: modelId, modelType: 'asr' };
  }
  let modelType: ModelDownloadType = 'asr';
  if (
    preset.type === 'vad' ||
    preset.type === 'punctuation' ||
    preset.type === 'speaker-segmentation' ||
    preset.type === 'speaker-embedding' ||
    preset.type === 'alignment'
  ) {
    modelType = 'companion';
  } else if (preset.type === 'onnx-nmt') {
    modelType = 'other';
  }
  return { modelName: preset.name, modelType };
}

function parseDownloadStatusPayload(payload: unknown): DownloadStatusEventPayload | null {
  if (typeof payload !== 'object' || payload === null) {
    return null;
  }
  const value = payload as Record<string, unknown>;
  const downloadId = typeof value.downloadId === 'string' ? value.downloadId : '';
  const modelId = typeof value.modelId === 'string' ? value.modelId : '';
  const status = value.status;
  if (
    !modelId ||
    (status !== 'queued' &&
      status !== 'downloading' &&
      status !== 'completed' &&
      status !== 'failed' &&
      status !== 'cancelled')
  ) {
    return null;
  }
  return {
    downloadId,
    modelId,
    status,
    path: typeof value.path === 'string' ? value.path : null,
    error: typeof value.error === 'string' ? value.error : null,
  };
}

export async function ensureModelDownloadListener(): Promise<void> {
  const isTauri =
    typeof window !== 'undefined' && ('__TAURI_INTERNALS__' in window || '__TAURI__' in window);
  if (!isTauri || (unlistenProgress !== null && unlistenStatus !== null)) return;
  if (listenerPromise !== null) return listenerPromise;

  const currentGen = ++listenerGeneration;

  listenerPromise = (async () => {
    try {
      const [progressUnlisten, statusUnlisten] = await Promise.all([
        listen<unknown>(TauriEvent.app.downloadProgress, (event) => {
          const {
            downloaded,
            total,
            id,
            modelId: payloadModelId,
          } = parseDownloadProgressPayload(event.payload);
          const lookupId = id || payloadModelId || '';
          if (!lookupId || total <= 0) return;
          if (id && settledDownloadIds.has(id)) {
            progressSamples.delete(id);
            return;
          }

          const store = useModelDownloadStore.getState();
          let currentDownloads = store.downloads;
          const matchedItem = Object.values(currentDownloads).find(
            (item) =>
              (item.downloadId === id ||
                item.modelId === id ||
                (payloadModelId !== undefined && item.modelId === payloadModelId)) &&
              isActiveModelDownloadStatus(item.status)
          );

          if (!matchedItem) {
            if (payloadModelId) {
              const existingByModel = currentDownloads[payloadModelId];
              if (
                existingByModel &&
                !isActiveModelDownloadStatus(existingByModel.status) &&
                (!id || existingByModel.downloadId === id)
              ) {
                progressSamples.delete(lookupId);
                return;
              }
              store.hydrateBackendDownload({
                downloadId: id || payloadModelId,
                modelId: payloadModelId,
                downloadedBytes: downloaded,
                totalBytes: total,
                status: 'downloading',
              });
              currentDownloads = useModelDownloadStore.getState().downloads;
            } else {
              progressSamples.delete(lookupId);
              return;
            }
          }

          const sampleKey = matchedItem?.downloadId || id || payloadModelId || lookupId;
          const now = Date.now();
          const sample = progressSamples.get(sampleKey);

          let speedStr: string | undefined;
          if (!sample) {
            progressSamples.set(sampleKey, { lastTime: now, lastDownloadedBytes: downloaded });
          } else {
            const timeDiff = now - sample.lastTime;
            if (timeDiff > 400) {
              const bytesDiff = Math.max(0, downloaded - sample.lastDownloadedBytes);
              const speedBytesPerSec = bytesDiff / (timeDiff / 1000);
              speedStr =
                speedBytesPerSec > 1024 * 1024
                  ? `${(speedBytesPerSec / 1024 / 1024).toFixed(1)} MB/s`
                  : `${Math.round(speedBytesPerSec / 1024)} KB/s`;

              progressSamples.set(sampleKey, { lastTime: now, lastDownloadedBytes: downloaded });
            }
          }

          const progress = Math.min(100, Math.round((downloaded / total) * 100));
          const targetIdentifier = matchedItem?.modelId ?? payloadModelId ?? lookupId;
          if (currentDownloads[targetIdentifier] || id) {
            useModelDownloadStore.getState().updateProgress(targetIdentifier, {
              progress,
              downloadedBytes: downloaded,
              totalBytes: total,
              speed: speedStr,
            });
          }
        }),
        listen<unknown>(TauriEvent.app.downloadStatus, (event) => {
          const parsed = parseDownloadStatusPayload(event.payload);
          if (!parsed) return;
          useModelDownloadStore.getState().applyBackendStatus(parsed);
        }),
      ]);

      if (currentGen !== listenerGeneration) {
        progressUnlisten();
        statusUnlisten();
      } else {
        unlistenProgress = progressUnlisten;
        unlistenStatus = statusUnlisten;
      }
    } catch (err) {
      logger.error(
        '[ModelDownloadStore] Failed to initialize model download progress listener:',
        err
      );
    } finally {
      if (currentGen === listenerGeneration) {
        listenerPromise = null;
      }
    }
  })();

  return listenerPromise;
}

export function cleanupModelDownloadListener(): void {
  listenerGeneration++;
  if (unlistenProgress) {
    unlistenProgress();
    unlistenProgress = null;
  }
  if (unlistenStatus) {
    unlistenStatus();
    unlistenStatus = null;
  }
  listenerPromise = null;
  progressSamples.clear();
  settledDownloadIds.clear();
}

// Auto-initialize listener if running in browser/tauri
if (typeof window !== 'undefined') {
  void ensureModelDownloadListener();
}

export const useModelDownloadStore = create<ModelDownloadState>((set, get) => ({
  downloads: {},
  catalogRevision: 0,

  startDownload: ({
    modelId,
    modelName,
    modelType = 'asr',
    downloadId,
    source = 'frontend',
    onRetry,
    onCancel,
  }) => {
    void ensureModelDownloadListener();
    settledDownloadIds.delete(downloadId);
    progressSamples.delete(downloadId);
    progressSamples.delete(modelId);
    set((state) => ({
      downloads: {
        ...state.downloads,
        [modelId]: {
          id: downloadId,
          modelId,
          modelName,
          modelType,
          status: 'downloading',
          progress: 0,
          timestamp: Date.now(),
          downloadId,
          source,
          onRetry,
          onCancel,
        },
      },
    }));
  },

  hydrateBackendDownload: (snapshot) => {
    if (!snapshot.modelId) return;
    if (snapshot.downloadId && settledDownloadIds.has(snapshot.downloadId)) {
      return;
    }
    const modelId = snapshot.modelId;
    const { modelName, modelType } = resolveModelDownloadMeta(modelId);
    const incomingStatus: 'queued' | 'downloading' =
      snapshot.status === 'queued' ? 'queued' : 'downloading';
    const progress =
      snapshot.totalBytes > 0
        ? Math.min(100, Math.round((snapshot.downloadedBytes / snapshot.totalBytes) * 100))
        : 0;
    set((state) => {
      const existing = state.downloads[modelId];
      if (
        existing &&
        !isActiveModelDownloadStatus(existing.status) &&
        (!snapshot.downloadId || existing.downloadId === snapshot.downloadId)
      ) {
        return state;
      }
      if (existing && isActiveModelDownloadStatus(existing.status)) {
        if (existing.source !== 'backend') {
          if (existing.status === incomingStatus) {
            return state;
          }
          return {
            downloads: {
              ...state.downloads,
              [modelId]: {
                ...existing,
                status: incomingStatus,
                speed: incomingStatus === 'queued' ? undefined : existing.speed,
                statusText: incomingStatus === 'queued' ? undefined : existing.statusText,
              },
            },
          };
        }
        return {
          downloads: {
            ...state.downloads,
            [modelId]: {
              ...existing,
              status: incomingStatus,
              downloadId: snapshot.downloadId || existing.downloadId,
              progress: snapshot.totalBytes > 0 ? progress : existing.progress,
              downloadedBytes: snapshot.downloadedBytes || existing.downloadedBytes,
              totalBytes: snapshot.totalBytes || existing.totalBytes,
            },
          },
        };
      }
      return {
        downloads: {
          ...state.downloads,
          [modelId]: {
            id: snapshot.downloadId,
            modelId,
            modelName,
            modelType,
            status: incomingStatus,
            progress,
            downloadedBytes: snapshot.downloadedBytes > 0 ? snapshot.downloadedBytes : undefined,
            totalBytes: snapshot.totalBytes > 0 ? snapshot.totalBytes : undefined,
            timestamp: Date.now(),
            downloadId: snapshot.downloadId,
            source: 'backend',
          },
        },
      };
    });
  },

  applyBackendStatus: (payload) => {
    const { modelId, downloadId, status, error } = payload;
    if (status === 'queued' || status === 'downloading') {
      if (downloadId && settledDownloadIds.has(downloadId)) {
        return;
      }
      set((state) => {
        const current = state.downloads[modelId];
        if (!current) {
          const { modelName, modelType } = resolveModelDownloadMeta(modelId);
          return {
            downloads: {
              ...state.downloads,
              [modelId]: {
                id: downloadId || modelId,
                modelId,
                modelName,
                modelType,
                status,
                progress: 0,
                timestamp: Date.now(),
                downloadId: downloadId || modelId,
                source: 'backend',
              },
            },
          };
        }
        const matchesId =
          !downloadId || current.downloadId === downloadId || current.source === 'backend';
        if (!matchesId || !isActiveModelDownloadStatus(current.status)) {
          return state;
        }
        if (current.status === status) {
          return state;
        }
        return {
          downloads: {
            ...state.downloads,
            [modelId]: {
              ...current,
              status,
              speed: status === 'queued' ? undefined : current.speed,
              statusText: status === 'queued' ? undefined : current.statusText,
            },
          },
        };
      });
      return;
    }

    set((state) => {
      const current = state.downloads[modelId];
      if (!current) {
        if (downloadId) {
          markDownloadSettled(downloadId);
        }
        return { catalogRevision: state.catalogRevision + 1 };
      }
      const matchesId =
        !downloadId || current.downloadId === downloadId || current.source === 'backend';
      if (!matchesId || !isActiveModelDownloadStatus(current.status)) {
        return state;
      }

      markDownloadSettled(current.downloadId);
      if (downloadId) {
        markDownloadSettled(downloadId);
      }
      progressSamples.delete(current.downloadId);
      progressSamples.delete(modelId);

      if (status === 'completed') {
        return {
          catalogRevision: state.catalogRevision + 1,
          downloads: {
            ...state.downloads,
            [modelId]: {
              ...current,
              status: 'completed',
              progress: 100,
              speed: undefined,
              statusText: undefined,
              onCancel: undefined,
              onRetry: undefined,
              timestamp: Date.now(),
            },
          },
        };
      }

      if (status === 'cancelled') {
        return {
          catalogRevision: state.catalogRevision + 1,
          downloads: {
            ...state.downloads,
            [modelId]: {
              ...current,
              status: 'cancelled',
              speed: undefined,
              statusText: undefined,
              onCancel: undefined,
              timestamp: Date.now(),
            },
          },
        };
      }

      return {
        catalogRevision: state.catalogRevision + 1,
        downloads: {
          ...state.downloads,
          [modelId]: {
            ...current,
            status: 'failed',
            error: error ?? current.error,
            speed: undefined,
            statusText: undefined,
            onCancel: undefined,
            timestamp: Date.now(),
          },
        },
      };
    });
  },

  syncActiveDownloads: async () => {
    void ensureModelDownloadListener();
    const activeSnapshots = await tauriListActiveDownloads();
    const activeModelIds = new Set<string>();

    for (const snapshot of activeSnapshots) {
      if (snapshot.modelId) {
        activeModelIds.add(snapshot.modelId);
        get().hydrateBackendDownload(snapshot);
      }
    }

    set((state) => {
      let changed = false;
      const next = { ...state.downloads };
      for (const [modelId, item] of Object.entries(state.downloads)) {
        if (
          isActiveModelDownloadStatus(item.status) &&
          item.source === 'backend' &&
          !activeModelIds.has(modelId)
        ) {
          progressSamples.delete(item.downloadId);
          progressSamples.delete(modelId);
          delete next[modelId];
          changed = true;
        }
      }
      if (!changed) {
        return state;
      }
      return {
        downloads: next,
        catalogRevision: state.catalogRevision + 1,
      };
    });
  },

  updateProgress: (identifier, { progress, downloadedBytes, totalBytes, speed, statusText }) => {
    set((state) => {
      let targetModelId: string | null = null;
      for (const [mid, item] of Object.entries(state.downloads)) {
        if (item.downloadId === identifier) {
          targetModelId = mid;
          break;
        }
      }
      if (!targetModelId && state.downloads[identifier]) {
        targetModelId = identifier;
      }

      if (!targetModelId) return state;

      const current = state.downloads[targetModelId];
      if (!isActiveModelDownloadStatus(current?.status)) return state;

      const nextStatus: ModelDownloadStatus =
        current.status === 'queued' && ((downloadedBytes ?? 0) > 0 || progress > 0)
          ? 'downloading'
          : current.status;
      const nextDownloadedBytes = downloadedBytes ?? current.downloadedBytes;
      const nextTotalBytes = totalBytes ?? current.totalBytes;
      const nextSpeed = speed ?? current.speed;
      const nextStatusText = statusText ?? current.statusText;

      if (
        current.status === nextStatus &&
        current.progress === progress &&
        current.downloadedBytes === nextDownloadedBytes &&
        current.totalBytes === nextTotalBytes &&
        current.speed === nextSpeed &&
        current.statusText === nextStatusText
      ) {
        return state;
      }

      return {
        downloads: {
          ...state.downloads,
          [targetModelId]: {
            ...current,
            status: nextStatus,
            progress,
            downloadedBytes: nextDownloadedBytes,
            totalBytes: nextTotalBytes,
            speed: nextSpeed,
            statusText: nextStatusText,
          },
        },
      };
    });
  },

  completeDownload: (modelId, downloadId) => {
    set((state) => {
      const current = state.downloads[modelId];
      if (
        !current ||
        (downloadId && current.downloadId !== downloadId) ||
        !isActiveModelDownloadStatus(current.status)
      ) {
        return state;
      }
      markDownloadSettled(current.downloadId);
      progressSamples.delete(current.downloadId);
      progressSamples.delete(modelId);
      return {
        catalogRevision: state.catalogRevision + 1,
        downloads: {
          ...state.downloads,
          [modelId]: {
            ...current,
            status: 'completed',
            progress: 100,
            speed: undefined,
            statusText: undefined,
            onCancel: undefined,
            onRetry: undefined,
            timestamp: Date.now(),
          },
        },
      };
    });
  },

  failDownload: (modelId, error, downloadId) => {
    set((state) => {
      const current = state.downloads[modelId];
      if (
        !current ||
        (downloadId && current.downloadId !== downloadId) ||
        !isActiveModelDownloadStatus(current.status)
      ) {
        return state;
      }
      markDownloadSettled(current.downloadId);
      progressSamples.delete(current.downloadId);
      progressSamples.delete(modelId);
      return {
        catalogRevision: state.catalogRevision + 1,
        downloads: {
          ...state.downloads,
          [modelId]: {
            ...current,
            status: 'failed',
            error: error ?? current.error,
            speed: undefined,
            statusText: undefined,
            onCancel: undefined,
            timestamp: Date.now(),
          },
        },
      };
    });
  },

  cancelDownload: async (modelId, downloadId) => {
    const item = get().downloads[modelId];
    if (!item || (downloadId && item.downloadId !== downloadId)) {
      return false;
    }
    const targetDownloadId = downloadId ?? item.downloadId;
    if (isActiveModelDownloadStatus(item.status)) {
      const onCancelCallback = item.onCancel;
      markDownloadSettled(targetDownloadId);
      progressSamples.delete(targetDownloadId);
      progressSamples.delete(modelId);
      set((state) => {
        const current = state.downloads[modelId];
        if (
          !current ||
          current.downloadId !== targetDownloadId ||
          !isActiveModelDownloadStatus(current.status)
        ) {
          return state;
        }
        return {
          catalogRevision: state.catalogRevision + 1,
          downloads: {
            ...state.downloads,
            [modelId]: {
              ...current,
              status: 'cancelled',
              speed: undefined,
              statusText: undefined,
              onCancel: undefined,
              timestamp: Date.now(),
            },
          },
        };
      });

      try {
        onCancelCallback?.();
      } catch (err) {
        logger.warn(`[ModelDownloadStore] Error during onCancel for ${modelId}:`, err);
      }
      try {
        const cancelledById = await tauriCancelDownload(targetDownloadId);
        if (!cancelledById && targetDownloadId !== modelId) {
          await tauriCancelDownload(modelId);
        }
      } catch (err) {
        logger.warn(
          `[ModelDownloadStore] Backend cancelDownload returned error for ${modelId}:`,
          err
        );
      }
      return true;
    }
    return false;
  },

  dismissDownload: (modelId) => {
    const item = get().downloads[modelId];
    if (item) {
      if (!isActiveModelDownloadStatus(item.status)) {
        markDownloadSettled(item.downloadId);
      }
      progressSamples.delete(item.downloadId);
    }
    progressSamples.delete(modelId);
    set((state) => {
      const next = { ...state.downloads };
      delete next[modelId];
      return { downloads: next };
    });
  },

  clearCompleted: () => {
    set((state) => {
      const next: Record<string, ModelDownloadItem> = {};
      for (const [mid, item] of Object.entries(state.downloads)) {
        if (item.status !== 'completed') {
          next[mid] = item;
        }
      }
      return { downloads: next };
    });
  },

  clearAllNonActive: () => {
    set((state) => {
      const next: Record<string, ModelDownloadItem> = {};
      for (const [mid, item] of Object.entries(state.downloads)) {
        if (isActiveModelDownloadStatus(item.status)) {
          next[mid] = item;
        }
      }
      return { downloads: next };
    });
  },
}));
