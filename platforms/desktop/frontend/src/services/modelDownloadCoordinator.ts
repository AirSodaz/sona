import { resolveMirrorPreferencesFromConfig, useConfigStore } from '../stores/configStore';
import {
  ensureModelDownloadListener,
  isActiveModelDownloadStatus,
  type ModelDownloadType,
  resolveModelDownloadMeta,
  useModelDownloadStore,
} from '../stores/modelDownloadStore';
import type { MirrorPreferences } from '../types/config';
import { extractErrorMessage } from '../utils/errorUtils';
import { logger } from '../utils/logger';
import {
  getRecommendedOnboardingConfig,
  hasRequiredOnboardingModels,
  RECOMMENDED_RECOGNITION_MODEL_ID,
  RECOMMENDED_VAD_MODEL_ID,
} from '../utils/onboarding';
import { modelService } from './modelService';

export interface CoordinatedModelDownloadOptions {
  modelId: string;
  modelName?: string;
  modelType?: ModelDownloadType;
  mirrorPrefs?: MirrorPreferences;
  onProgress?: (percentage: number, status?: string, isFinished?: boolean) => void;
  onSuccess?: (path: string) => void | Promise<void>;
  onRetry?: () => Promise<void> | void;
}

interface InFlightDownloadEntry {
  downloadId: string;
  controller: AbortController;
  promise: Promise<string>;
  progressListeners: Set<(percentage: number, status?: string, isFinished?: boolean) => void>;
}

const RECOMMENDED_MODEL_IDS = new Set<string>([
  RECOMMENDED_RECOGNITION_MODEL_ID,
  RECOMMENDED_VAD_MODEL_ID,
]);

function isCancelledError(error: unknown, controller: AbortController): boolean {
  if (controller.signal.aborted) {
    return true;
  }
  const message = extractErrorMessage(error);
  return message === 'Download cancelled' || message.toLowerCase().includes('cancelled');
}

class ModelDownloadCoordinator {
  private readonly inFlight = new Map<string, InFlightDownloadEntry>();
  private initialized = false;
  private unsubscribeStore: (() => void) | null = null;
  private autoConfigPromise: Promise<boolean> | null = null;

  init(): void {
    if (this.initialized) {
      return;
    }
    this.initialized = true;
    void ensureModelDownloadListener();

    let prevCompletedRecommended = new Set<string>();
    this.unsubscribeStore = useModelDownloadStore.subscribe((state) => {
      const nextCompleted = new Set<string>();
      let newlyCompletedRecommended = false;
      for (const modelId of RECOMMENDED_MODEL_IDS) {
        if (state.downloads[modelId]?.status === 'completed') {
          nextCompleted.add(modelId);
          if (!prevCompletedRecommended.has(modelId)) {
            newlyCompletedRecommended = true;
          }
        }
      }
      prevCompletedRecommended = nextCompleted;
      if (newlyCompletedRecommended) {
        void this.tryApplyRecommendedOnboardingConfigIfReady();
      }
    });
  }

  isDownloading(modelId: string): boolean {
    return (
      this.inFlight.has(modelId) ||
      isActiveModelDownloadStatus(useModelDownloadStore.getState().downloads[modelId]?.status)
    );
  }

  getActiveDownloadId(modelId: string): string | undefined {
    const active = this.inFlight.get(modelId);
    if (active) {
      return active.downloadId;
    }
    const storeItem = useModelDownloadStore.getState().downloads[modelId];
    return isActiveModelDownloadStatus(storeItem?.status) ? storeItem?.downloadId : undefined;
  }

  async syncActiveDownloads(): Promise<void> {
    this.init();
    await useModelDownloadStore.getState().syncActiveDownloads();
    await this.tryApplyRecommendedOnboardingConfigIfReady();
  }

  async downloadModel(options: CoordinatedModelDownloadOptions): Promise<string> {
    this.init();
    const { modelId } = options;

    const existing = this.inFlight.get(modelId);
    if (existing) {
      if (options.onProgress) {
        existing.progressListeners.add(options.onProgress);
      }
      try {
        const path = await existing.promise;
        if (options.onSuccess) {
          await options.onSuccess(path);
        }
        return path;
      } finally {
        if (options.onProgress) {
          existing.progressListeners.delete(options.onProgress);
        }
      }
    }

    const fallbackMeta = resolveModelDownloadMeta(modelId);
    const modelName = options.modelName ?? fallbackMeta.modelName;
    const modelType = options.modelType ?? fallbackMeta.modelType;
    const mirrorPrefs =
      options.mirrorPrefs ??
      resolveMirrorPreferencesFromConfig(useConfigStore.getState?.()?.config ?? {});

    const store = useModelDownloadStore.getState();
    const existingStoreItem = store.downloads[modelId];
    const isJoiningBackend = isActiveModelDownloadStatus(existingStoreItem?.status);
    const downloadId = isJoiningBackend
      ? existingStoreItem.downloadId
      : `${modelId}-${Date.now()}-${Math.random().toString(36).substring(7)}`;

    const controller = new AbortController();
    const progressListeners = new Set<
      (percentage: number, status?: string, isFinished?: boolean) => void
    >();
    if (options.onProgress) {
      progressListeners.add(options.onProgress);
    }

    const retryHandler =
      options.onRetry ??
      (() => {
        if (!this.isDownloading(modelId)) {
          void this.downloadModel({
            modelId,
            modelName,
            modelType,
            mirrorPrefs,
            onSuccess: options.onSuccess,
          }).catch((retryError) => {
            logger.warn(`[ModelDownloadCoordinator] Retry failed for ${modelId}:`, retryError);
          });
        }
      });

    if (!isJoiningBackend) {
      store.startDownload({
        modelId,
        modelName,
        modelType,
        downloadId,
        source: 'frontend',
        onCancel: () => {
          controller.abort();
        },
        onRetry: retryHandler,
      });
    } else {
      useModelDownloadStore.setState((state) => {
        const current = state.downloads[modelId];
        if (
          !current ||
          current.downloadId !== downloadId ||
          !isActiveModelDownloadStatus(current.status)
        ) {
          return state;
        }
        return {
          downloads: {
            ...state.downloads,
            [modelId]: {
              ...current,
              onCancel: () => {
                controller.abort();
              },
              onRetry: current.onRetry ?? retryHandler,
            },
          },
        };
      });
    }

    const downloadPromise = (async () => {
      try {
        const downloadedPath = await modelService.downloadModel(
          modelId,
          (pct, statusText, isFinished) => {
            useModelDownloadStore
              .getState()
              .updateProgress(downloadId, { progress: pct, statusText });
            for (const listener of progressListeners) {
              listener(pct, statusText, isFinished);
            }
          },
          controller.signal,
          mirrorPrefs,
          downloadId
        );

        useModelDownloadStore.getState().completeDownload(modelId, downloadId);
        await this.tryApplyRecommendedOnboardingConfigIfReady();
        return downloadedPath;
      } catch (error) {
        if (isCancelledError(error, controller)) {
          logger.info(`[ModelDownloadCoordinator] Download cancelled for ${modelId}`);
          void useModelDownloadStore.getState().cancelDownload(modelId, downloadId);
          throw Object.assign(new Error('Download cancelled'), { cause: error });
        }
        const errorMsg = extractErrorMessage(error);
        useModelDownloadStore.getState().failDownload(modelId, errorMsg, downloadId);
        throw error;
      } finally {
        if (this.inFlight.get(modelId)?.downloadId === downloadId) {
          this.inFlight.delete(modelId);
        }
      }
    })();

    this.inFlight.set(modelId, {
      downloadId,
      controller,
      promise: downloadPromise,
      progressListeners,
    });

    try {
      const path = await downloadPromise;
      if (options.onSuccess) {
        await options.onSuccess(path);
      }
      return path;
    } finally {
      if (options.onProgress) {
        progressListeners.delete(options.onProgress);
      }
    }
  }

  async cancelDownload(modelId: string): Promise<boolean> {
    const active = this.inFlight.get(modelId);
    if (active) {
      active.controller.abort();
      return await useModelDownloadStore.getState().cancelDownload(modelId, active.downloadId);
    }
    return await useModelDownloadStore.getState().cancelDownload(modelId);
  }

  async tryApplyRecommendedOnboardingConfigIfReady(): Promise<boolean> {
    const currentConfig = useConfigStore.getState?.()?.config;
    if (!currentConfig || hasRequiredOnboardingModels(currentConfig)) {
      return false;
    }
    if (this.autoConfigPromise) {
      return await this.autoConfigPromise;
    }

    this.autoConfigPromise = (async () => {
      try {
        const [recognitionInstalled, vadInstalled] = await Promise.all([
          modelService.isModelInstalled(RECOMMENDED_RECOGNITION_MODEL_ID),
          modelService.isModelInstalled(RECOMMENDED_VAD_MODEL_ID),
        ]);
        if (!recognitionInstalled || !vadInstalled) {
          return false;
        }
        const latestConfig = useConfigStore.getState?.()?.config;
        if (!latestConfig || hasRequiredOnboardingModels(latestConfig)) {
          return false;
        }
        const [recognitionPath, vadPath] = await Promise.all([
          modelService.getModelPath(RECOMMENDED_RECOGNITION_MODEL_ID),
          modelService.getModelPath(RECOMMENDED_VAD_MODEL_ID),
        ]);
        if (!recognitionPath || !vadPath) {
          return false;
        }
        useConfigStore.getState().setConfig(
          getRecommendedOnboardingConfig({
            streamingModelPath: recognitionPath,
            batchModelPath: recognitionPath,
            vadModelPath: vadPath,
          })
        );
        return true;
      } catch (error) {
        logger.warn(
          '[ModelDownloadCoordinator] Failed to auto-apply recommended onboarding config:',
          error
        );
        return false;
      } finally {
        this.autoConfigPromise = null;
      }
    })();

    return await this.autoConfigPromise;
  }

  resetForTests(): void {
    for (const entry of this.inFlight.values()) {
      entry.controller.abort();
    }
    this.inFlight.clear();
    if (this.unsubscribeStore) {
      this.unsubscribeStore();
      this.unsubscribeStore = null;
    }
    this.initialized = false;
    this.autoConfigPromise = null;
  }
}

export const modelDownloadCoordinator = new ModelDownloadCoordinator();
