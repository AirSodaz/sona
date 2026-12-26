import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { useTranslation } from 'react-i18next';
import {
  buildEmptyCompanionPathConfigPatch,
  buildModelPathConfigPatch,
  buildModelRemovalConfigPatch,
  buildRestoreDefaultModelConfigPatch,
} from '../services/modelConfigPatches';
import { modelDownloadCoordinator } from '../services/modelDownloadCoordinator';
import { modelService } from '../services/modelService';
import { confirmDownloadOnMeteredNetwork } from '../services/networkDownloadGuard';
import { cleanInterruptedDownload } from '../services/tauri/app';
import { resolveMirrorPreferencesFromConfig, useConfigStore } from '../stores/configStore';
import { useDialogStore } from '../stores/dialogStore';
import { isActiveModelDownloadStatus, useModelDownloadStore } from '../stores/modelDownloadStore';
import {
  EMPTY_SCENARIO_SELECTED_MODEL_IDS,
  type ModelCatalogModel,
  type ModelCatalogSnapshot,
  type ModelInfo,
  PRESET_MODELS_MAP,
  type ScenarioSelectedModelIds,
} from '../types/modelCatalog';
import { extractErrorMessage } from '../utils/errorUtils';
import { logger } from '../utils/logger';
import { scenarioModelFieldKey } from '../utils/scenarioModels';
import { getSettingsPerfErrorDetail, markSettingsPerf } from '../utils/settingsPerf';
import { formatBytes } from './notifications/modelDownloadAdapter';

type DownloadState = {
  progress: number;
  status: string;
  queued?: boolean;
  controller?: AbortController;
};

type ModelCatalogLoadState = 'idle' | 'loading' | 'ready' | 'error';

const EMPTY_MODEL_CATALOG_SNAPSHOT: ModelCatalogSnapshot = {
  modelsDir: '',
  models: [],
  sections: [],
  selectionOptions: {
    streaming: [],
    batch: [],
    speakerSegmentation: [],
    speakerEmbedding: [],
  },
  modelPathById: {},
  modelIdByNormalizedPath: {},
  pathMatchTokens: [],
  dependencyRequestsByModelId: {},
  restoreDefaults: {
    punctuationModelPath: '',
    speakerSegmentationModelPath: '',
    speakerEmbeddingModelPath: '',
    enableITN: true,
    batchVadEnabled: true,
    vadBufferSize: 5,
    maxConcurrent: 2,
  },
};

export interface UiSelectedModelIds extends ScenarioSelectedModelIds {
  streaming: string | null;
  batch: string | null;
}

const EMPTY_SELECTED_MODEL_IDS: UiSelectedModelIds = {
  ...EMPTY_SCENARIO_SELECTED_MODEL_IDS,
  streaming: null,
  batch: null,
};

export type ModelManagerContextType = ReturnType<typeof useModelManager>;

export const ModelManagerContext = createContext<ModelManagerContextType | null>(null);

function scheduleAfterFrame(callback: () => void): () => void {
  if (typeof requestAnimationFrame === 'function') {
    const frameId = requestAnimationFrame(() => callback());
    return () => cancelAnimationFrame(frameId);
  }

  const timeoutId = window.setTimeout(callback, 0);
  return () => window.clearTimeout(timeoutId);
}

export function useModelManagerContext() {
  const context = useContext(ModelManagerContext);
  if (!context) {
    throw new Error('useModelManagerContext must be used within a ModelManagerContext.Provider');
  }
  return context;
}

/**
 * Hook encapsulating all model lifecycle operations:
 * installation checks, downloads, deletion, and path management.
 */
export function useModelManager(isOpen: boolean) {
  const config = useConfigStore((state) => state.config);
  const setConfig = useConfigStore((state) => state.setConfig);
  const confirm = useDialogStore((state) => state.confirm);
  const showError = useDialogStore((state) => state.showError);
  const alert = useDialogStore((state) => state.alert);
  const { t } = useTranslation();

  const inFlightModelsRef = useRef<Set<string>>(new Set());
  const storeDownloads = useModelDownloadStore((state) => state.downloads);
  const catalogRevision = useModelDownloadStore((state) => state.catalogRevision);
  const lastSeenCatalogRevisionRef = useRef(catalogRevision);

  const downloads = useMemo(() => {
    const projection: Record<string, DownloadState> = {};
    for (const [modelId, item] of Object.entries(storeDownloads)) {
      if (isActiveModelDownloadStatus(item.status)) {
        const isQueued = item.status === 'queued';
        let status = isQueued
          ? t('settings.model_download_status.queued', { defaultValue: 'Waiting in queue…' })
          : item.statusText || '';
        if (
          !isQueued &&
          !status &&
          item.downloadedBytes != null &&
          item.totalBytes != null &&
          item.totalBytes > 0
        ) {
          const downloadedMB = Math.round(item.downloadedBytes / 1024 / 1024);
          const totalMB = Math.round(item.totalBytes / 1024 / 1024);
          const label = t('settings.model_download_status.download_label', {
            defaultValue: 'Downloading',
          });
          status = item.speed
            ? t('settings.model_download_status.downloading', {
                label,
                downloadedMB,
                totalMB,
                speed: item.speed,
              })
            : `${label}... ${downloadedMB}MB / ${totalMB}MB`;
        } else if (!isQueued && !status && item.speed) {
          status = item.speed;
        }

        projection[modelId] = {
          progress: isQueued ? 0 : (item.progress ?? 0),
          status,
          queued: isQueued,
        };
      }
    }
    return projection;
  }, [storeDownloads, t]);
  const [installedModels, setInstalledModels] = useState<Set<string>>(new Set());
  const [modelCatalog, setModelCatalog] = useState<ModelCatalogSnapshot>(
    EMPTY_MODEL_CATALOG_SNAPSHOT
  );
  const [catalogLoadState, setCatalogLoadState] = useState<ModelCatalogLoadState>('idle');
  const [catalogLoadError, setCatalogLoadError] = useState<string | null>(null);
  const [deletingId, setDeletingId] = useState<string | null>(null);
  const catalogLoadGenerationRef = useRef(0);
  const effectiveCatalogLoadState = isOpen ? catalogLoadState : 'idle';
  const effectiveCatalogLoadError = isOpen ? catalogLoadError : null;

  const updateConfig = useCallback(
    (updates: Partial<typeof config>) => {
      setConfig(updates);
    },
    [setConfig]
  );

  const applyModelCatalogSnapshot = useCallback((snapshot: ModelCatalogSnapshot) => {
    setModelCatalog(snapshot);
    setInstalledModels(
      new Set(snapshot.models.filter((model) => model.isInstalled).map((model) => model.id))
    );
  }, []);

  const refreshModelCatalogSnapshot = useCallback(
    async (loadGeneration?: number) => {
      const isCurrentLoad = () =>
        loadGeneration === undefined || loadGeneration === catalogLoadGenerationRef.current;
      setCatalogLoadState((prev) => (prev === 'ready' ? 'ready' : 'loading'));
      setCatalogLoadError(null);
      markSettingsPerf('settings.models.catalog.load.start');
      try {
        const snapshot = await modelService.getModelCatalogSnapshot();
        if (!isCurrentLoad()) {
          markSettingsPerf('settings.models.catalog.load.end', {
            modelCount: snapshot.models.length,
            stale: true,
          });
          return snapshot;
        }
        applyModelCatalogSnapshot(snapshot);
        setCatalogLoadState('ready');
        markSettingsPerf('settings.models.catalog.load.end', {
          modelCount: snapshot.models.length,
        });
        return snapshot;
      } catch (error) {
        if (!isCurrentLoad()) {
          markSettingsPerf('settings.models.catalog.load.fail', {
            ...getSettingsPerfErrorDetail(error),
            stale: true,
          });
          throw error;
        }
        setCatalogLoadState((prev) => (prev === 'ready' ? 'ready' : 'error'));
        setCatalogLoadError(extractErrorMessage(error));
        markSettingsPerf('settings.models.catalog.load.fail', getSettingsPerfErrorDetail(error));
        throw error;
      }
    },
    [applyModelCatalogSnapshot]
  );

  const getCatalogModel = useCallback(
    (modelId: string): ModelCatalogModel | undefined => {
      return modelCatalog.models.find((model) => model.id === modelId);
    },
    [modelCatalog.models]
  );

  const getModelInstallPath = useCallback(
    async (model: ModelInfo): Promise<string> => {
      const catalogModel = getCatalogModel(model.id);
      if (catalogModel?.installPath) {
        return catalogModel.installPath;
      }
      return await modelService.getModelPath(model.id);
    },
    [getCatalogModel]
  );

  useEffect(() => {
    if (!isOpen) {
      return;
    }

    lastSeenCatalogRevisionRef.current = useModelDownloadStore.getState().catalogRevision;
    void modelDownloadCoordinator.syncActiveDownloads().catch((error) => {
      logger.warn('[useModelManager] Failed to sync active downloads:', error);
    });

    const loadGeneration = catalogLoadGenerationRef.current + 1;
    catalogLoadGenerationRef.current = loadGeneration;
    const cancelScheduledLoad = scheduleAfterFrame(() => {
      void refreshModelCatalogSnapshot(loadGeneration).catch((error) => {
        logger.warn('[useModelManager] Failed to load model catalog snapshot:', error);
      });
    });

    return () => {
      if (catalogLoadGenerationRef.current === loadGeneration) {
        catalogLoadGenerationRef.current += 1;
      }
      cancelScheduledLoad();
    };
  }, [isOpen, refreshModelCatalogSnapshot]);

  // Refresh catalog snapshot automatically when an external download (e.g. FirstRunGuide, MCP, background) settles.
  useEffect(() => {
    if (!isOpen) {
      return;
    }
    if (catalogRevision === lastSeenCatalogRevisionRef.current) {
      return;
    }
    lastSeenCatalogRevisionRef.current = catalogRevision;
    void refreshModelCatalogSnapshot().catch((error) => {
      logger.warn(
        '[useModelManager] Failed to refresh catalog snapshot after download change:',
        error
      );
    });
  }, [catalogRevision, isOpen, refreshModelCatalogSnapshot]);

  const selectedModelIds = useMemo(() => {
    if (!isOpen || catalogLoadState !== 'ready') {
      return EMPTY_SELECTED_MODEL_IDS;
    }

    return {
      ...modelService.resolveAsrSelectedModelIdsFromSnapshot(modelCatalog, config),
      ...modelService.resolveScenarioSelectedModelIdsFromSnapshot(modelCatalog, config),
    };
  }, [catalogLoadState, config, isOpen, modelCatalog]);

  const setModelPath = useCallback(
    (model: ModelInfo, path: string) => {
      const updates = buildModelPathConfigPatch(useConfigStore.getState().config, model, path);
      if (Object.keys(updates).length > 0) {
        updateConfig(updates);
      }
    },
    [updateConfig]
  );

  // Listen for background download requests from components (companion VAD/punctuation models)
  useEffect(() => {
    const handleBackgroundDownload = async (event: Event) => {
      const customEvent = event as CustomEvent;
      if (customEvent.detail?.modelId) {
        const modelId = customEvent.detail.modelId as string;
        const model = getCatalogModel(modelId) ?? PRESET_MODELS_MAP.get(modelId);
        if (model && !modelDownloadCoordinator.isDownloading(modelId)) {
          try {
            if (!customEvent.detail?.skipMeteredConfirm) {
              const meteredAllowed = await confirmDownloadOnMeteredNetwork({
                itemLabel: model.name,
              });
              if (!meteredAllowed) {
                return;
              }
            }
            const mirrorPrefs = resolveMirrorPreferencesFromConfig(
              useConfigStore.getState().config
            );
            const path = await modelDownloadCoordinator.downloadModel({
              modelId,
              modelName: model.name,
              modelType: 'companion',
              mirrorPrefs,
            });
            lastSeenCatalogRevisionRef.current = useModelDownloadStore.getState().catalogRevision;
            await refreshModelCatalogSnapshot();
            const updates = buildEmptyCompanionPathConfigPatch(
              useConfigStore.getState().config,
              model,
              path
            );
            if (Object.keys(updates).length > 0) {
              updateConfig(updates);
            }
          } catch (e) {
            const errorMsg = extractErrorMessage(e);
            if (errorMsg !== 'Download cancelled') {
              logger.error(`Background download failed for ${modelId}:`, e);
            }
          }
        }
      }
    };

    document.addEventListener('download-background-model', handleBackgroundDownload);
    return () => {
      document.removeEventListener('download-background-model', handleBackgroundDownload);
    };
  }, [getCatalogModel, refreshModelCatalogSnapshot, updateConfig]);

  async function executeDownload(
    model: ModelInfo,
    onSuccess: (path: string) => void | Promise<void>
  ) {
    if (modelDownloadCoordinator.isDownloading(model.id)) return;

    const catalogModel = getCatalogModel(model.id);
    const modelName = catalogModel?.name ?? model.name ?? model.id;
    const mirrorPrefs = resolveMirrorPreferencesFromConfig(useConfigStore.getState().config);

    let downloadedPath: string;
    try {
      downloadedPath = await modelDownloadCoordinator.downloadModel({
        modelId: model.id,
        modelName,
        modelType:
          model.type === 'vad' ||
          model.type === 'punctuation' ||
          model.type === 'speaker-segmentation' ||
          model.type === 'speaker-embedding' ||
          model.type === 'alignment'
            ? 'companion'
            : 'asr',
        mirrorPrefs,
        onRetry: () => {
          const targetModel = getCatalogModel(model.id) ?? model;
          if (!modelDownloadCoordinator.isDownloading(model.id)) {
            void handleDownload(targetModel);
          }
        },
      });
    } catch (error) {
      const errorMsg = extractErrorMessage(error);
      if (errorMsg === 'Download cancelled') {
        logger.info('Download cancelled by user');
      } else if (errorMsg.includes('Download already in progress')) {
        await alert(t('errors.model.already_in_progress'));
      } else {
        await showError({
          code: 'model.download_failed',
          messageKey: 'errors.model.download_failed',
          cause: error,
        });
      }
      lastSeenCatalogRevisionRef.current = useModelDownloadStore.getState().catalogRevision;
      try {
        await refreshModelCatalogSnapshot();
      } catch (snapError) {
        logger.warn('Failed to refresh catalog snapshot after download error/cancel:', snapError);
      }
      return;
    }

    lastSeenCatalogRevisionRef.current = useModelDownloadStore.getState().catalogRevision;
    try {
      await refreshModelCatalogSnapshot();
      await onSuccess(downloadedPath);
    } catch (postError) {
      logger.error('Failed to refresh catalog snapshot or complete download callback:', postError);
    }
  }

  function handleCancelDownload(modelId: string) {
    void modelDownloadCoordinator.cancelDownload(modelId).finally(() => {
      lastSeenCatalogRevisionRef.current = useModelDownloadStore.getState().catalogRevision;
      void refreshModelCatalogSnapshot().catch((err) => {
        logger.warn('Failed to refresh catalog snapshot after cancel:', err);
      });
    });
  }

  async function handleDownload(model: ModelInfo) {
    if (
      inFlightModelsRef.current.has(model.id) ||
      modelDownloadCoordinator.isDownloading(model.id)
    ) {
      return;
    }
    inFlightModelsRef.current.add(model.id);

    try {
      const { compatible, reason } = await modelService.checkHardware(model.id);
      if (!compatible) {
        const confirmed = await confirm(t('settings.hardware_warning_confirm', { reason }), {
          title: t('settings.hardware_warning_title'),
          variant: 'warning',
        });
        if (!confirmed) {
          return;
        }
      }

      const meteredAllowed = await confirmDownloadOnMeteredNetwork({ itemLabel: model.name });
      if (!meteredAllowed) {
        return;
      }

      if (model.modes && model.modes.length > 0) {
        const dependencyUpdates: Partial<typeof config> = {};
        const dependencies = modelCatalog.dependencyRequestsByModelId[model.id] ?? [];
        for (const dependency of dependencies) {
          const fieldKeys = [
            scenarioModelFieldKey(dependency.configKey, 'live'),
            scenarioModelFieldKey(dependency.configKey, 'batch'),
          ];
          if (fieldKeys.every((key) => config[key])) {
            continue;
          }
          if (dependency.isInstalled) {
            for (const key of fieldKeys) {
              if (!config[key]) {
                dependencyUpdates[key] = dependency.installPath;
              }
            }
          } else {
            document.dispatchEvent(
              new CustomEvent('download-background-model', {
                detail: { modelId: dependency.modelId, skipMeteredConfirm: true },
              })
            );
          }
        }
        if (Object.keys(dependencyUpdates).length > 0) {
          updateConfig(dependencyUpdates);
        }
      }

      await executeDownload(model, (path) => {
        setModelPath(model, path);
      });
    } finally {
      inFlightModelsRef.current.delete(model.id);
    }
  }

  async function handleLoad(model: ModelInfo) {
    try {
      const path = await getModelInstallPath(model);
      setModelPath(model, path);
    } catch (error) {
      await showError({
        code: 'model.load_failed',
        messageKey: 'errors.model.load_failed',
        messageParams: { name: model.name },
        cause: error,
      });
    }
  }

  async function handleDelete(model: ModelInfo) {
    if (deletingId) return;

    const confirmed = await confirm(t('settings.delete_confirm_message', { name: model.name }), {
      title: t('settings.delete_confirm_title'),
      variant: 'warning',
    });

    if (!confirmed) return;

    setDeletingId(model.id);
    try {
      const deletedPath = await getModelInstallPath(model);
      await modelService.deleteModel(model.id);
      await refreshModelCatalogSnapshot();
      updateConfig(buildModelRemovalConfigPatch(useConfigStore.getState().config, deletedPath));
    } catch (error) {
      await showError({
        code: 'model.delete_failed',
        messageKey: 'errors.model.delete_failed',
        messageParams: { name: model.name },
        cause: error,
      });
    } finally {
      setDeletingId(null);
    }
  }

  async function handleDiscardDownload(model: ModelInfo) {
    if (
      inFlightModelsRef.current.has(model.id) ||
      modelDownloadCoordinator.isDownloading(model.id)
    ) {
      return;
    }

    const catalogModel = getCatalogModel(model.id);
    const interruptedDownload = catalogModel
      ? catalogModel.interruptedDownload
      : (model as ModelCatalogModel).interruptedDownload;
    if (!interruptedDownload) return;

    inFlightModelsRef.current.add(model.id);
    try {
      const downloadedFormatted = formatBytes(interruptedDownload.downloadedBytes) || '0 MB';
      const totalFormatted = formatBytes(interruptedDownload.totalBytes ?? undefined);
      const sizeText = totalFormatted
        ? `${downloadedFormatted} / ${totalFormatted}`
        : downloadedFormatted;
      const pctText =
        interruptedDownload.percentage != null
          ? `${Math.round(interruptedDownload.percentage)}%`
          : '';
      const progressDetail = pctText ? `${sizeText} (${pctText})` : sizeText;

      const confirmed = await confirm(
        t('settings.discard_download_confirm_message', {
          name: model.name,
          progress: progressDetail,
          defaultValue: `Are you sure you want to discard the incomplete download for ${model.name} (${progressDetail})? This will delete partial files and free up disk space.`,
        }),
        {
          title: t('settings.discard_download_confirm_title', {
            defaultValue: 'Discard Incomplete Download',
          }),
          confirmLabel: t('settings.discard_download_confirm_button', {
            defaultValue: 'Discard Files',
          }),
          cancelLabel: t('common.cancel', { defaultValue: 'Cancel' }),
          variant: 'warning',
        }
      );

      if (!confirmed) return;

      if (modelDownloadCoordinator.isDownloading(model.id)) {
        return;
      }

      try {
        await cleanInterruptedDownload(model.id);
        useModelDownloadStore.getState().dismissDownload(model.id);
      } catch (cleanErr) {
        logger.warn('Failed to clean interrupted download:', cleanErr);
        await showError({
          code: 'model.clean_failed',
          messageKey: 'errors.model.clean_failed',
          cause: cleanErr,
        });
        return;
      }

      try {
        await refreshModelCatalogSnapshot();
      } catch (snapErr) {
        logger.warn('Failed to refresh catalog snapshot after discard cleanup:', snapErr);
      }
    } finally {
      inFlightModelsRef.current.delete(model.id);
    }
  }

  async function restoreDefaultModelSettings() {
    const confirmed = await confirm(t('settings.restore_defaults_confirm'), {
      title: t('settings.restore_defaults'),
      variant: 'warning',
    });
    if (!confirmed) return;

    try {
      const snapshot = await refreshModelCatalogSnapshot();
      const defaults = snapshot.restoreDefaults;
      updateConfig(buildRestoreDefaultModelConfigPatch(config, defaults));
    } catch (e) {
      logger.warn('Failed to restore default model settings', e);
    }
  }

  return {
    deletingId,
    downloads,
    installedModels,
    modelCatalog,
    selectedModelIds,
    catalogLoadState: effectiveCatalogLoadState,
    catalogLoadError: effectiveCatalogLoadError,

    handleDownload,
    handleCancelDownload,
    handleDiscardDownload,
    handleLoad,
    handleDelete,
    restoreDefaultModelSettings,
  };
}
