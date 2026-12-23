import type { AppConfig, AsrModelSelection, OnlineAsrProviderId } from '../types/config';
import type { ModelCatalogSnapshot, ModelInfo } from '../types/modelCatalog';
import { resolveActiveAsrModelId } from '../utils/asrModelOptions';
import { coerceLanguage, type LanguageCapable } from '../utils/languages';
import { getScenarioLanguage, scenarioModelFieldKey } from '../utils/scenarioModels';
import { asrConfigService } from './asrConfigService';
import { PRESET_MODELS_MAP } from './modelService';
import {
  getOnlineAsrProviderDefinition,
  getOnlineProviderConfig,
  isOnlineAsrProviderId,
  providerSupportsSpeakerDiarization,
} from './onlineAsrProviders';

export interface RetranscribeOptions {
  /** Encoded selection key matching `buildAsrModelDropdownOptions` (`modelId`, `providerId`, or `providerId::subModelId`). */
  modelSelectionKey: string;
  language: string;
  enableItn: boolean;
  enableSpeakerDiarization: boolean;
}

export interface RetranscribeModelCapabilities {
  isOnline: boolean;
  isLlamaCpp: boolean;
  supportsLanguageSelection: boolean;
  supportsItn: boolean;
  supportsSpeakerDiarization: boolean;
  languageCapability: LanguageCapable | null;
  providerId?: OnlineAsrProviderId;
}

export function resolveRetranscribeModelSelection(
  modelSelectionKey: string,
  catalog: ModelCatalogSnapshot | null
): AsrModelSelection | null {
  if (!modelSelectionKey.trim()) {
    return null;
  }

  if (modelSelectionKey.includes('::')) {
    const [providerId, subModelId] = modelSelectionKey.split('::');
    if (!isOnlineAsrProviderId(providerId)) {
      return null;
    }
    const definition = getOnlineAsrProviderDefinition(providerId);
    return {
      engine: 'online',
      mode: 'batch',
      modelId: subModelId || null,
      modelPath: '',
      providerId,
      profileId: definition?.profileId || providerId,
    };
  }

  if (isOnlineAsrProviderId(modelSelectionKey)) {
    const definition = getOnlineAsrProviderDefinition(modelSelectionKey);
    return {
      engine: 'online',
      mode: 'batch',
      modelId: null,
      modelPath: '',
      providerId: modelSelectionKey,
      profileId: definition?.profileId || modelSelectionKey,
    };
  }

  const installPath =
    catalog?.modelPathById?.[modelSelectionKey] ||
    catalog?.models?.find((m) => m.id === modelSelectionKey)?.installPath ||
    '';
  if (!installPath) {
    return null;
  }

  return {
    engine: 'local',
    mode: 'batch',
    modelId: modelSelectionKey,
    modelPath: installPath,
  };
}

export function getRetranscribeModelCapabilities(
  config: AppConfig,
  modelSelectionKey: string,
  catalog: ModelCatalogSnapshot | null
): RetranscribeModelCapabilities {
  const selection =
    resolveRetranscribeModelSelection(modelSelectionKey, catalog) ??
    asrConfigService.getSelection(config, 'batch');

  if (selection.engine === 'online' && isOnlineAsrProviderId(selection.providerId)) {
    const definition = getOnlineAsrProviderDefinition(selection.providerId);
    return {
      isOnline: true,
      isLlamaCpp: false,
      supportsLanguageSelection: definition?.manifestEntry.languageMode !== 'fixed',
      supportsItn: true,
      supportsSpeakerDiarization: providerSupportsSpeakerDiarization(selection.providerId),
      languageCapability: definition
        ? {
            languages: definition.manifestEntry.languages as string[],
            languageMode: definition.manifestEntry.languageMode as LanguageCapable['languageMode'],
          }
        : null,
      providerId: selection.providerId,
    };
  }

  const modelInfo: ModelInfo | null = selection.modelId
    ? (PRESET_MODELS_MAP.get(selection.modelId) ?? null)
    : null;
  const catalogModel = selection.modelId
    ? catalog?.models?.find((m) => m.id === selection.modelId)
    : undefined;
  const isLlamaCpp =
    modelInfo?.engine === 'llama-cpp' ||
    (catalogModel as { engine?: string } | undefined)?.engine === 'llama-cpp';

  const languages = modelInfo?.languages ?? catalogModel?.languages;
  const languageMode = modelInfo?.languageMode ?? catalogModel?.languageMode;
  const languageCapability: LanguageCapable | null =
    languages && languageMode ? { languages, languageMode } : null;

  return {
    isOnline: false,
    isLlamaCpp,
    supportsLanguageSelection: !isLlamaCpp && languageMode !== 'fixed',
    supportsItn: !isLlamaCpp,
    supportsSpeakerDiarization: !isLlamaCpp,
    languageCapability,
  };
}

export function resolveDefaultSpeakerDiarization(
  config: AppConfig,
  capabilities: RetranscribeModelCapabilities
): boolean {
  if (!capabilities.supportsSpeakerDiarization) {
    return false;
  }
  if (capabilities.isOnline && capabilities.providerId) {
    const def = getOnlineAsrProviderDefinition(capabilities.providerId);
    const providerConfig = getOnlineProviderConfig(config.asr?.providers, capabilities.providerId);
    return (
      (providerConfig?.speakerDiarization as boolean | undefined) ??
      def?.defaultConfig?.speakerDiarization !== false
    );
  }
  return Boolean(config.batchSpeakerDiarizationEnabled);
}

export function resolveDefaultRetranscribeOptions(
  config: AppConfig,
  catalog: ModelCatalogSnapshot | null
): RetranscribeOptions {
  const modelSelectionKey = resolveActiveAsrModelId(config, 'batch', catalog);
  const capabilities = getRetranscribeModelCapabilities(config, modelSelectionKey, catalog);
  const configuredLanguage = getScenarioLanguage(config, 'batch');
  const language = capabilities.isLlamaCpp
    ? 'auto'
    : coerceLanguage(capabilities.languageCapability, configuredLanguage);

  return {
    modelSelectionKey,
    language,
    enableItn: capabilities.supportsItn ? Boolean(config.enableITN) : false,
    enableSpeakerDiarization: resolveDefaultSpeakerDiarization(config, capabilities),
  };
}

/**
 * Builds an in-memory cloned AppConfig with the chosen batch model applied.
 * Pure: never mutates `baseConfig`, writes persisted settings, or dispatches downloads.
 */
export function buildRetranscribeConfigOverride(
  baseConfig: AppConfig,
  modelSelectionKey: string,
  catalog: ModelCatalogSnapshot | null
): AppConfig {
  const selection = resolveRetranscribeModelSelection(modelSelectionKey, catalog);
  if (!selection) {
    return baseConfig;
  }

  if (selection.engine === 'online' && isOnlineAsrProviderId(selection.providerId)) {
    const patch = asrConfigService.syncOnlineAsrSelectionFields(
      baseConfig,
      'batch',
      selection.providerId,
      selection.modelId
    );
    return {
      ...baseConfig,
      ...patch,
      asr: patch.asr ?? baseConfig.asr,
    };
  }

  const patch = asrConfigService.syncLegacyAsrSelectionFields(baseConfig, 'batch', {
    modelId: selection.modelId,
    modelPath: selection.modelPath,
  });

  const dependencyUpdates: Partial<AppConfig> = {};
  const dependencies =
    selection.modelId && catalog?.dependencyRequestsByModelId
      ? (catalog.dependencyRequestsByModelId[selection.modelId] ?? [])
      : [];
  for (const dependency of dependencies) {
    if (!dependency.isInstalled) {
      continue;
    }
    const batchKey = scenarioModelFieldKey(dependency.configKey, 'batch');
    if (!baseConfig[batchKey]) {
      dependencyUpdates[batchKey] = dependency.installPath;
    }
  }

  return {
    ...baseConfig,
    ...patch,
    ...dependencyUpdates,
    asr: patch.asr ?? baseConfig.asr,
  };
}

export function isRetranscribeSelectionConfigured(
  baseConfig: AppConfig,
  modelSelectionKey: string,
  catalog: ModelCatalogSnapshot | null
): boolean {
  if (!modelSelectionKey.trim()) {
    return false;
  }
  if (!resolveRetranscribeModelSelection(modelSelectionKey, catalog)) {
    return false;
  }
  const overrideConfig = buildRetranscribeConfigOverride(baseConfig, modelSelectionKey, catalog);
  const request = asrConfigService.resolveAsrTranscriptionRequest(overrideConfig, 'batch');
  return asrConfigService.isAsrRequestConfigured(request);
}
