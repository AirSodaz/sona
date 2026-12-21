import type { AppConfig } from '../types/config';
import type {
  OnboardingEntryContext,
  OnboardingState,
  OnboardingStatus,
  OnboardingStep,
} from '../types/onboarding';
import { logger } from './logger';

export const ONBOARDING_STORAGE_KEY = 'sona-onboarding';
export const LEGACY_FIRST_RUN_KEY = 'sona-first-run-completed';
export const ONBOARDING_VERSION = 1;
export const RECOMMENDED_RECOGNITION_MODEL_ID =
  'sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17';
export const RECOMMENDED_VAD_MODEL_ID = 'silero-v5-vad';

export interface RecommendedOnboardingPaths {
  streamingModelPath: string;
  batchModelPath: string;
  vadModelPath: string;
}

/**
 * Builds the config fragment applied after onboarding downloads complete.
 */
export function getRecommendedOnboardingConfig(
  paths: RecommendedOnboardingPaths
): Partial<AppConfig> {
  return {
    streamingModelPath: paths.streamingModelPath,
    batchModelPath: paths.batchModelPath,
    liveVadModelPath: paths.vadModelPath,
    batchVadModelPath: paths.vadModelPath,
    enableITN: true,
  };
}
export type {
  OnboardingEntryContext,
  OnboardingState,
  OnboardingStatus,
  OnboardingStep,
} from '../types/onboarding';

type LegacyConfig = Partial<AppConfig> & {
  recognitionModelPath?: string;
  modelPath?: string;
  /** @deprecated Pre-scenario global VAD path kept for onboarding migration reads. */
  vadModelPath?: string;
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

function isValidStatus(value: unknown): value is OnboardingStatus {
  return value === 'pending' || value === 'deferred' || value === 'completed';
}

function createState(
  status: OnboardingStatus,
  overrides: Partial<
    Pick<OnboardingState, 'deferredAt' | 'completedAt' | 'reminderDismissedAt'>
  > = {}
): OnboardingState {
  return {
    version: ONBOARDING_VERSION,
    status,
    ...overrides,
  };
}

/**
 * Parses the persisted app config enough to reason about onboarding migration.
 */
export function parseStoredConfig(rawValue: string | null): Partial<AppConfig> {
  if (!rawValue) {
    return {};
  }

  try {
    const parsed = JSON.parse(rawValue);
    if (!isRecord(parsed)) {
      return {};
    }

    const config = parsed as LegacyConfig;

    return {
      streamingModelPath:
        config.streamingModelPath ||
        config.recognitionModelPath ||
        config.batchModelPath ||
        config.modelPath ||
        '',
      batchModelPath:
        config.batchModelPath || config.recognitionModelPath || config.modelPath || '',
      microphoneId: config.microphoneId || 'default',
    };
  } catch (error) {
    logger.error('[Onboarding] Failed to parse stored config:', error);
    return {};
  }
}

/**
 * Checks whether any recognition model has already been configured.
 */
export function hasConfiguredRecognitionModel(config?: Partial<AppConfig> | null): boolean {
  if (!config) {
    return false;
  }

  return Boolean(config.streamingModelPath || config.batchModelPath);
}

/**
 * Checks whether the minimum recommended onboarding models are configured.
 */
export function hasRequiredOnboardingModels(config?: Partial<AppConfig> | null): boolean {
  if (!config) {
    return false;
  }

  return Boolean(config.streamingModelPath && config.batchModelPath);
}

/**
 * Determines whether the reminder banner should remain visible.
 */
export function shouldShowOnboardingReminder(
  config?: Partial<AppConfig> | null,
  state?: OnboardingState | null
): boolean {
  return !hasRequiredOnboardingModels(config) && !state?.reminderDismissedAt;
}

/**
 * Chooses the best onboarding step to resume from for the given state.
 */
export function getResumeOnboardingStep(
  config?: Partial<AppConfig> | null,
  _entryContext: OnboardingEntryContext = 'startup',
  _state?: OnboardingState | null
): OnboardingStep {
  // Models already configured → skip straight to microphone
  if (hasRequiredOnboardingModels(config)) {
    return 'microphone';
  }

  // Microphone already configured → skip straight to models
  if (config?.microphoneId && config.microphoneId !== 'default') {
    return 'models';
  }

  // Default: start from models (first step)
  return 'models';
}

/**
 * Migrates legacy first-run flags into the new onboarding state model.
 */
export function migrateOnboardingState(
  storedOnboardingValue: string | null,
  storedConfigValue: string | null,
  legacyFirstRunCompleted: string | null
): OnboardingState {
  if (storedOnboardingValue) {
    try {
      const parsed = JSON.parse(storedOnboardingValue);
      if (isRecord(parsed) && isValidStatus(parsed.status)) {
        const deferredAt = typeof parsed.deferredAt === 'string' ? parsed.deferredAt : undefined;
        const completedAt = typeof parsed.completedAt === 'string' ? parsed.completedAt : undefined;
        const reminderDismissedAt =
          typeof parsed.reminderDismissedAt === 'string' ? parsed.reminderDismissedAt : undefined;

        return createState(parsed.status, {
          deferredAt,
          completedAt,
          reminderDismissedAt,
        });
      }
    } catch (error) {
      logger.error('[Onboarding] Failed to parse onboarding state:', error);
    }
  }

  const storedConfig = parseStoredConfig(storedConfigValue);
  if (hasConfiguredRecognitionModel(storedConfig)) {
    return createState('completed');
  }

  if (legacyFirstRunCompleted === 'true') {
    return createState('deferred');
  }

  return createState('pending');
}
