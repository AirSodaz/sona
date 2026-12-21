import i18n from '../i18n';
import { resolveMirrorPreferencesFromConfig, useConfigStore } from '../stores/configStore';
import { type ModelInfo, PRESET_MODELS } from '../types/modelCatalog';
import { extractErrorMessage } from '../utils/errorUtils';
import {
  getRecommendedOnboardingConfig,
  RECOMMENDED_RECOGNITION_MODEL_ID,
  RECOMMENDED_VAD_MODEL_ID,
  type RecommendedOnboardingPaths,
} from '../utils/onboarding';
import { modelDownloadCoordinator } from './modelDownloadCoordinator';
import { modelService } from './modelService';
import {
  checkDownloadOnMeteredNetwork,
  MeteredDownloadCancelledError,
} from './networkDownloadGuard';

export {
  getRecommendedOnboardingConfig,
  RECOMMENDED_RECOGNITION_MODEL_ID,
  RECOMMENDED_VAD_MODEL_ID,
  type RecommendedOnboardingPaths,
};

export interface OnboardingDownloadUpdate {
  modelId: string;
  percentage: number;
  status: string;
  isFinished?: boolean;
}

/**
 * Returns the recommended model set used by the first-run wizard.
 */
export function getRecommendedOnboardingModels(): ModelInfo[] {
  return PRESET_MODELS.filter(
    (model) =>
      model.id === RECOMMENDED_RECOGNITION_MODEL_ID || model.id === RECOMMENDED_VAD_MODEL_ID
  ).sort((left, right) => {
    const order = [RECOMMENDED_RECOGNITION_MODEL_ID, RECOMMENDED_VAD_MODEL_ID];
    return order.indexOf(left.id) - order.indexOf(right.id);
  });
}

/**
 * Resolves filesystem paths for the recommended onboarding models.
 */
export async function resolveRecommendedOnboardingPaths(): Promise<RecommendedOnboardingPaths> {
  const recognitionPath = await modelService.getModelPath(RECOMMENDED_RECOGNITION_MODEL_ID);
  const vadPath = await modelService.getModelPath(RECOMMENDED_VAD_MODEL_ID);

  return {
    streamingModelPath: recognitionPath,
    batchModelPath: recognitionPath,
    vadModelPath: vadPath,
  };
}

function isCancelledDownloadError(error: unknown): boolean {
  const message = extractErrorMessage(error);
  return message === 'Download cancelled' || message.toLowerCase().includes('cancelled');
}

/**
 * Downloads the recommended onboarding models through the unified download coordinator.
 * Already-installed models are skipped and already-downloading models are joined without duplication.
 */
export async function downloadRecommendedOnboardingModels(
  onUpdate?: (update: OnboardingDownloadUpdate) => void,
  signal?: AbortSignal
): Promise<RecommendedOnboardingPaths> {
  if (signal?.aborted) {
    throw new Error('Download cancelled');
  }

  const recommended = getRecommendedOnboardingModels();
  const modelStates = await Promise.all(
    recommended.map(async (model) => ({
      model,
      isInstalled: await modelService.isModelInstalled(model.id),
      isDownloading: modelDownloadCoordinator.isDownloading(model.id),
    }))
  );

  const modelsNeedingNewDownload = modelStates
    .filter((entry) => !entry.isInstalled && !entry.isDownloading)
    .map((entry) => entry.model);

  if (modelsNeedingNewDownload.length > 0) {
    const meteredCheck = await checkDownloadOnMeteredNetwork({
      itemLabel: modelsNeedingNewDownload.map((m) => m.name).join(', '),
      suppressBlockedAlert: true,
    });
    if (!meteredCheck.allowed) {
      if (meteredCheck.reason === 'cancelled') {
        throw new MeteredDownloadCancelledError();
      }
      throw new Error(
        i18n.t('settings.network.metered_blocked_message', {
          defaultValue:
            'You are currently on a metered network. Downloads are blocked by your Network settings.',
        })
      );
    }
  }

  const mirrorPrefs = resolveMirrorPreferencesFromConfig(useConfigStore.getState?.()?.config ?? {});

  const handleAbort = () => {
    for (const entry of modelStates) {
      if (!entry.isInstalled) {
        void modelDownloadCoordinator.cancelDownload(entry.model.id);
      }
    }
  };
  signal?.addEventListener('abort', handleAbort, { once: true });

  try {
    const settled = await Promise.allSettled(
      modelStates.map(async ({ model, isInstalled }) => {
        if (isInstalled) {
          const path = await modelService.getModelPath(model.id);
          onUpdate?.({
            modelId: model.id,
            percentage: 100,
            status: i18n.t('first_run.models.ready', { defaultValue: 'Ready' }),
            isFinished: true,
          });
          return { modelId: model.id, path };
        }

        const path = await modelDownloadCoordinator.downloadModel({
          modelId: model.id,
          modelName: model.name,
          modelType: model.type === 'vad' ? 'companion' : 'asr',
          mirrorPrefs,
          onProgress: (percentage, status, isFinished) => {
            onUpdate?.({
              modelId: model.id,
              percentage,
              status: status ?? '',
              isFinished,
            });
          },
        });

        return { modelId: model.id, path };
      })
    );

    let firstError: unknown = null;
    let sawCancel = false;
    const resolvedPaths = new Map<string, string>();

    for (const result of settled) {
      if (result.status === 'fulfilled') {
        resolvedPaths.set(result.value.modelId, result.value.path);
      } else if (isCancelledDownloadError(result.reason)) {
        sawCancel = true;
      } else if (firstError === null) {
        firstError = result.reason;
      }
    }

    if (firstError !== null) {
      throw firstError;
    }
    if (sawCancel) {
      throw new Error('Download cancelled');
    }

    const recognitionPath = resolvedPaths.get(RECOMMENDED_RECOGNITION_MODEL_ID);
    const vadPath = resolvedPaths.get(RECOMMENDED_VAD_MODEL_ID);

    if (!recognitionPath || !vadPath) {
      throw new Error('Failed to resolve recommended onboarding models');
    }

    return {
      streamingModelPath: recognitionPath,
      batchModelPath: recognitionPath,
      vadModelPath: vadPath,
    };
  } finally {
    signal?.removeEventListener('abort', handleAbort);
  }
}
