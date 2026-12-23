import { useCallback, useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useShallow } from 'zustand/react/shallow';
import {
  type DeviceOption,
  listMicrophoneDeviceOptions,
  requestMicrophonePermission,
} from '../services/audioDeviceService';
import { modelDownloadCoordinator } from '../services/modelDownloadCoordinator';
import { modelService } from '../services/modelService';
import {
  downloadRecommendedOnboardingModels,
  getRecommendedOnboardingConfig,
  getRecommendedOnboardingModels,
} from '../services/onboardingService';
import { useConfigStore } from '../stores/configStore';
import {
  isActiveModelDownloadStatus,
  type ModelDownloadItem,
  useModelDownloadStore,
} from '../stores/modelDownloadStore';
import { useOnboardingStore } from '../stores/onboardingStore';
import { useTranscriptRuntimeStore } from '../stores/transcriptRuntimeStore';
import type { OnboardingStep } from '../types/onboarding';
import { extractErrorMessage } from '../utils/errorUtils';
import { logger } from '../utils/logger';
import { hasRequiredOnboardingModels } from '../utils/onboarding';

export type ModelStepStatus = 'idle' | 'downloading' | 'error';
export type PermissionState = 'idle' | 'granted' | 'denied';

export interface DownloadProgressState {
  percentage: number;
  status: string;
  isDownloading?: boolean;
  isFinished?: boolean;
  isFailed?: boolean;
  isCancelled?: boolean;
  error?: string;
}

function getActiveStepIndex(currentStep: OnboardingStep): number {
  switch (currentStep) {
    case 'models':
      return 0;
    case 'microphone':
      return 1;
    default:
      return 0;
  }
}

function getPreferredMicrophoneId(
  currentValue: string,
  configMicrophoneId: string | undefined,
  options: DeviceOption[]
): string {
  const preferredValue = currentValue || configMicrophoneId || 'default';
  const matchingOption = options.find((option) => option.value === preferredValue);
  if (matchingOption) {
    return matchingOption.value;
  }

  return options[0]?.value || 'default';
}

function formatStoreDownloadStatus(
  item: ModelDownloadItem,
  t: (key: string, options?: Record<string, unknown>) => string
): string {
  if (item.statusText) {
    return item.statusText;
  }
  if (item.downloadedBytes != null && item.totalBytes != null && item.totalBytes > 0) {
    const downloadedMB = Math.round(item.downloadedBytes / 1024 / 1024);
    const totalMB = Math.round(item.totalBytes / 1024 / 1024);
    const label = t('settings.model_download_status.download_label', {
      defaultValue: 'Downloading',
    });
    return item.speed
      ? t('settings.model_download_status.downloading', {
          label,
          downloadedMB,
          totalMB,
          speed: item.speed,
        })
      : `${label}... ${downloadedMB}MB / ${totalMB}MB`;
  }
  if (item.speed) {
    return item.speed;
  }
  return t('first_run.models.preparing');
}

export function useFirstRunGuide() {
  const { t } = useTranslation();
  const config = useConfigStore((state) => state.config);
  const setConfig = useConfigStore((state) => state.setConfig);
  const setMode = useTranscriptRuntimeStore((state) => state.setMode);
  const { isOpen, currentStep, setStep, defer, complete } = useOnboardingStore(
    useShallow((state) => ({
      isOpen: state.isOpen,
      currentStep: state.currentStep,
      setStep: state.setStep,
      defer: state.defer,
      complete: state.complete,
    }))
  );
  const storeDownloads = useModelDownloadStore((state) => state.downloads);
  const catalogRevision = useModelDownloadStore((state) => state.catalogRevision);

  const recommendedModels = useMemo(() => getRecommendedOnboardingModels(), []);
  const [isInitiatingDownload, setIsInitiatingDownload] = useState(false);
  const [localModelError, setLocalModelError] = useState('');
  const [localDownloads, setLocalDownloads] = useState<Record<string, DownloadProgressState>>({});
  const [installedRecommendedIds, setInstalledRecommendedIds] = useState<Set<string>>(new Set());
  const [deviceOptions, setDeviceOptions] = useState<DeviceOption[]>([
    { label: t('settings.mic_auto'), value: 'default' },
  ]);
  const [selectedMicrophoneId, setSelectedMicrophoneId] = useState(
    config.microphoneId || 'default'
  );
  const [isLoadingDevices, setIsLoadingDevices] = useState(false);
  const [permissionState, setPermissionState] = useState<PermissionState>('idle');
  const [microphoneRefreshToken, setMicrophoneRefreshToken] = useState(0);

  const hasModelsConfigured = hasRequiredOnboardingModels(config);
  const allRecommendedInstalled =
    recommendedModels.length > 0 &&
    recommendedModels.every((model) => installedRecommendedIds.has(model.id));

  const noopClose = useCallback(() => {}, []);

  // Reset only microphone transient UI state on close; never wipe active model download progress.
  useEffect(() => {
    if (isOpen) {
      return;
    }

    queueMicrotask(() => {
      setPermissionState('idle');
      setIsLoadingDevices(false);
      setSelectedMicrophoneId(config.microphoneId || 'default');
    });
  }, [config.microphoneId, isOpen]);

  // Sync active backend downloads & installed state whenever FirstRunGuide opens or downloads settle.
  useEffect(() => {
    if (!isOpen || catalogRevision < 0) {
      return;
    }

    let active = true;

    async function syncRecommendedModelStates() {
      try {
        await modelDownloadCoordinator.syncActiveDownloads();
      } catch (error) {
        logger.warn('[Onboarding] Failed to sync active downloads:', error);
      }

      const installedEntries = await Promise.all(
        recommendedModels.map(async (model) => {
          try {
            const installed = await modelService.isModelInstalled(model.id);
            return [model.id, installed] as const;
          } catch {
            return [model.id, false] as const;
          }
        })
      );

      if (!active) {
        return;
      }

      const nextInstalled = new Set<string>();
      for (const [modelId, installed] of installedEntries) {
        if (installed) {
          nextInstalled.add(modelId);
        }
      }
      setInstalledRecommendedIds(nextInstalled);

      if (
        recommendedModels.length > 0 &&
        recommendedModels.every((model) => nextInstalled.has(model.id))
      ) {
        void modelDownloadCoordinator.tryApplyRecommendedOnboardingConfigIfReady();
      }
    }

    void syncRecommendedModelStates();

    return () => {
      active = false;
    };
  }, [catalogRevision, isOpen, recommendedModels]);

  useEffect(() => {
    if (!isOpen || currentStep !== 'microphone' || microphoneRefreshToken < 0) {
      return;
    }

    let isMounted = true;

    async function prepareMicrophoneStep() {
      setIsLoadingDevices(true);

      const granted = await requestMicrophonePermission();
      if (!isMounted) {
        return;
      }
      setPermissionState(granted ? 'granted' : 'denied');

      const options = await listMicrophoneDeviceOptions(t('settings.mic_auto'));
      if (!isMounted) {
        return;
      }

      setDeviceOptions(options);
      setSelectedMicrophoneId((currentValue) => {
        return getPreferredMicrophoneId(currentValue, config.microphoneId, options);
      });
      setIsLoadingDevices(false);
    }

    prepareMicrophoneStep();

    return () => {
      isMounted = false;
    };
  }, [config.microphoneId, currentStep, isOpen, microphoneRefreshToken, t]);

  const downloads = useMemo<Record<string, DownloadProgressState>>(() => {
    const projected: Record<string, DownloadProgressState> = {};

    for (const model of recommendedModels) {
      const storeItem = storeDownloads[model.id];
      const isInstalled = installedRecommendedIds.has(model.id);

      if (isActiveModelDownloadStatus(storeItem?.status)) {
        projected[model.id] = {
          percentage: storeItem.status === 'queued' ? 0 : (storeItem.progress ?? 0),
          status:
            storeItem.status === 'queued'
              ? t('settings.model_download_status.queued', { defaultValue: 'Waiting in queue…' })
              : formatStoreDownloadStatus(storeItem, t),
          isDownloading: true,
        };
      } else if (isInstalled || storeItem?.status === 'completed') {
        projected[model.id] = {
          percentage: 100,
          status: t('first_run.models.ready'),
          isFinished: true,
        };
      } else if (storeItem?.status === 'failed') {
        projected[model.id] = {
          percentage: storeItem.progress ?? 0,
          status: t('first_run.models.error'),
          isFailed: true,
          error: storeItem.error,
        };
      } else if (storeItem?.status === 'cancelled') {
        projected[model.id] = {
          percentage: storeItem.progress ?? 0,
          status: t('task_center.status.cancelled', { defaultValue: 'Cancelled' }),
          isCancelled: true,
        };
      } else if (isInitiatingDownload && localDownloads[model.id]) {
        projected[model.id] = {
          ...localDownloads[model.id],
          isDownloading: !localDownloads[model.id].isFinished,
        };
      }
    }

    return projected;
  }, [
    installedRecommendedIds,
    isInitiatingDownload,
    localDownloads,
    recommendedModels,
    storeDownloads,
    t,
  ]);

  const hasAnyDownloading = useMemo(
    () =>
      recommendedModels.some((model) =>
        isActiveModelDownloadStatus(storeDownloads[model.id]?.status)
      ) ||
      (isInitiatingDownload &&
        !recommendedModels.some((model) => {
          const status = storeDownloads[model.id]?.status;
          return status === 'failed' || status === 'cancelled';
        })),
    [isInitiatingDownload, recommendedModels, storeDownloads]
  );

  const failedStoreItem = useMemo(
    () =>
      recommendedModels
        .map((model) => storeDownloads[model.id])
        .find((item) => item?.status === 'failed' && !installedRecommendedIds.has(item.modelId)),
    [installedRecommendedIds, recommendedModels, storeDownloads]
  );

  const modelError = useMemo(() => {
    if (hasAnyDownloading || hasModelsConfigured || allRecommendedInstalled) {
      return '';
    }
    return failedStoreItem?.error || localModelError;
  }, [
    allRecommendedInstalled,
    failedStoreItem?.error,
    hasAnyDownloading,
    hasModelsConfigured,
    localModelError,
  ]);

  const modelStepStatus: ModelStepStatus = useMemo(() => {
    if (hasAnyDownloading) {
      return 'downloading';
    }
    if (hasModelsConfigured || allRecommendedInstalled) {
      return 'idle';
    }
    if (failedStoreItem || localModelError) {
      return 'error';
    }
    return 'idle';
  }, [
    allRecommendedInstalled,
    failedStoreItem,
    hasAnyDownloading,
    hasModelsConfigured,
    localModelError,
  ]);

  async function handleModelDownload(): Promise<void> {
    if (hasAnyDownloading) {
      return;
    }

    setIsInitiatingDownload(true);
    setLocalModelError('');

    const initialProgress: Record<string, DownloadProgressState> = {};
    recommendedModels.forEach((model) => {
      if (!installedRecommendedIds.has(model.id)) {
        initialProgress[model.id] = {
          percentage: 0,
          status: t('first_run.models.preparing'),
          isDownloading: true,
        };
      }
    });
    setLocalDownloads(initialProgress);

    try {
      const paths = await downloadRecommendedOnboardingModels((update) => {
        setLocalDownloads((previousState) => ({
          ...previousState,
          [update.modelId]: {
            percentage: update.percentage,
            status: update.status,
            isFinished: update.isFinished,
            isDownloading: !update.isFinished,
          },
        }));
      });

      setInstalledRecommendedIds(new Set(recommendedModels.map((model) => model.id)));
      setConfig(getRecommendedOnboardingConfig(paths));
      setLocalModelError('');
    } catch (error) {
      if (error instanceof Error && error.name === 'MeteredDownloadCancelledError') {
        setLocalModelError('');
        return;
      }
      const errorMsg = extractErrorMessage(error);
      if (errorMsg === 'Download cancelled' || errorMsg.toLowerCase().includes('cancelled')) {
        setLocalModelError('');
        return;
      }
      logger.error('[Onboarding] Failed to download recommended models:', error);
      setLocalModelError(errorMsg || t('first_run.models.error_detail'));
    } finally {
      setIsInitiatingDownload(false);
      setLocalDownloads({});
    }
  }

  const handleCancelModelDownload = useCallback((modelId: string) => {
    void modelDownloadCoordinator.cancelDownload(modelId);
  }, []);

  async function handleRetryPermission(): Promise<void> {
    setPermissionState('idle');
    setMicrophoneRefreshToken((currentValue) => currentValue + 1);
  }

  function handleContinueFromModels(): void {
    setStep('microphone');
  }

  function handleFinish(): void {
    setConfig({ microphoneId: selectedMicrophoneId });
    setMode('create', 'live');
    complete();
  }

  function handleBack(): void {
    if (currentStep === 'microphone') {
      setStep('models');
    }
  }

  const activeStepIndex = getActiveStepIndex(currentStep);
  const isMicrophoneReady = permissionState === 'granted' && deviceOptions.length > 0;

  return {
    isOpen,
    currentStep,
    defer,
    recommendedModels,
    modelStepStatus,
    modelError,
    downloads,
    deviceOptions,
    selectedMicrophoneId,
    setSelectedMicrophoneId,
    isLoadingDevices,
    permissionState,
    hasModelsConfigured: hasModelsConfigured || allRecommendedInstalled,
    activeStepIndex,
    isMicrophoneReady,
    noopClose,
    handleModelDownload,
    handleCancelModelDownload,
    handleRetryPermission,
    handleContinueFromModels,
    handleFinish,
    handleBack,
    setStep,
  };
}
