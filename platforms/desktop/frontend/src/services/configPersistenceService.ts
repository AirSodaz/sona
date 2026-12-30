import type {
  AppAsrSelections_Deserialize,
  CredentialCategory,
  DeviceConfigPatch_Deserialize,
  LlmCatalogPortableConfig_Deserialize,
  MediaServerMetadata_Deserialize,
  PortableConfigPatch_Deserialize,
} from '../bindings';
import { useConfigStore } from '../stores/configStore';
import type { AppConfig } from '../types/config';
import { logger } from '../utils/logger';
import { syncUnifiedSetsFromDictionary } from '../utils/yamlDictionaryParser';
import {
  buildCredentialEntityId,
  deleteCredential,
  isCredentialFieldKey,
  setCredentialFields,
  stripSecretsFromConfigValue,
} from './credentialService';
import { STORE_KEY_CONFIG, settingsStore } from './storageService';
import { patchDeviceConfig, patchPortableConfig } from './tauri/app';
import { emit } from './tauri/platform/events';

let pendingTimer: number | NodeJS.Timeout | undefined;
let pendingConfig: AppConfig | null = null;
let pendingGeneration = 0;
let committedGeneration = 0;
let activeFlushPromise: Promise<void> | null = null;
let persistedBaseline: AppConfig | null = null;
let baselineVersion = 0;
let immediateHandledConfig: AppConfig | null = null;
let immediatePersistQueue: Promise<void> = Promise.resolve();

interface CredentialEntry {
  entityId: string;
  category: CredentialCategory;
  targetId: string;
  fields: Record<string, string>;
}

const LIBRARY_FALLBACK_KEYS = new Set([
  'summaryCustomTemplates',
  'polishCustomPresets',
  'textReplacementSets',
  'hotwordSets',
  'polishKeywordSets',
  'speakerProfiles',
  'hotwords',
  'textReplacements',
]);

const TEXT_PROCESSING_KEYS = [
  'summaryEnabled',
  'summaryTemplateId',
  'polishPresetId',
  'polishKeywords',
  'polishContext',
  'polishScenario',
] as const;

const GENERAL_DEVICE_KEYS = [
  'appLanguage',
  'theme',
  'autoCheckUpdates',
  'autoDownloadUpdates',
  'logLevel',
] as const;

const NETWORK_DEVICE_KEYS = [
  'networkProxy',
  'githubMirror',
  'githubCustomMirrorUrl',
  'huggingfaceMirror',
  'huggingfaceCustomMirrorUrl',
  'meteredDownloadPolicy',
] as const;

const TRANSCRIPTION_DEVICE_KEYS = [
  'language',
  'liveLanguage',
  'batchLanguage',
  'enableTimeline',
  'enableITN',
  'batchVadEnabled',
  'liveVadBufferSize',
  'batchVadBufferSize',
  'maxConcurrent',
  'translationLanguage',
  'llmRequestTimeoutSeconds',
] as const;

const LOCAL_MODELS_DEVICE_KEYS = [
  'streamingModelPath',
  'batchModelPath',
  'livePunctuationModelPath',
  'liveVadModelPath',
  'liveSpeakerSegmentationModelPath',
  'liveSpeakerEmbeddingModelPath',
  'liveAlignmentModelPath',
  'liveSpeakerDiarizationEnabled',
  'batchPunctuationModelPath',
  'batchVadModelPath',
  'batchSpeakerSegmentationModelPath',
  'batchSpeakerEmbeddingModelPath',
  'batchAlignmentModelPath',
  'batchSpeakerDiarizationEnabled',
  'speakerDiarizationSensitivity',
] as const;

const DESKTOP_DEVICE_KEYS = [
  'font',
  'minimizeToTrayOnExit',
  'autoStart',
  'silentStart',
  'projectsViewMode',
  'liveRecordShortcut',
  'microphoneId',
  'microphoneBoost',
  'systemAudioDeviceId',
  'muteDuringRecording',
  'keepMicrophoneActive',
  'ffmpegEnabled',
  'ffmpegPath',
  'gpuAcceleration',
  'localModelReleaseMode',
  'keepLiveAsrResident',
  'gameModeEnabled',
  'gameModeProcessList',
  'liveSentenceOnly',
  'lockWindow',
  'alwaysOnTop',
  'startOnLaunch',
  'captionWindowWidth',
  'captionWindowX',
  'captionWindowY',
  'captionFontSize',
  'captionFontColor',
  'captionTranslationFontSize',
  'captionTranslationFontColor',
  'captionBackgroundColor',
  'captionBackgroundOpacity',
  'captionDisplayMode',
  'captionBilingualOrder',
  'captionDisplayPriority',
  'captionTextStroke',
  'captionStrokeWidth',
  'captionStrokeColor',
  'captionTextShadow',
  'captionTextAlign',
  'captionDisappearDelay',
  'captionLockShortcut',
  'realtimeTranslationEnabled',
  'realtimeTranslationSourceLanguage',
  'realtimeTranslationTargetLanguage',
  'realtimeTranslationEngine',
  'realtimeTranslationModelId',
  'voiceTypingEnabled',
  'voiceTypingShortcut',
  'voiceTypingTranslateShortcut',
  'voiceTypingTargetLanguage',
  'voiceTypingMode',
  'voiceTypingProcessingMode',
  'voiceTypingSoundEnabled',
  'voiceTypingCjkSpacingEnabled',
  'voiceTypingPolishPrompt',
  'voiceTypingPlacement',
  'voiceTypingRealtimePreview',
  'voiceTypingQuickRecallShortcut',
  'voiceTypingContextAwarenessEnabled',
  'voiceTypingContextPreset',
  'voiceTypingContextRules',
  'httpServerEnabled',
  'httpServerHost',
  'httpServerPort',
  'httpServerMaxConcurrent',
  'httpServerMaxQueueSize',
  'httpServerMaxStreaming',
  'httpServerMaxUploadSizeMB',
  'httpServerJobTtlMinutes',
  'httpServerIpWhitelist',
  'historyAudioRetentionDays',
  'mcpEnabled',
  'mcpPermissionMode',
  'mcpAllowRecording',
  'mcpAllowTranscriptEdit',
  'mcpAllowDestructive',
  'mcpAllowSettingsUpdate',
  'mcpAllowModelManagement',
  'mcpNotifyOnMutation',
  'mcpAuditLogEnabled',
  'syncAutoEnabled',
  'syncIntervalMinutes',
  'syncHeaderPillMode',
  'enableCloudSync',
  'embyProcessingSettings',
] as const;

const KNOWN_HANDLED_KEYS = new Set<string>([
  ...TEXT_PROCESSING_KEYS,
  ...GENERAL_DEVICE_KEYS,
  ...NETWORK_DEVICE_KEYS,
  ...TRANSCRIPTION_DEVICE_KEYS,
  ...LOCAL_MODELS_DEVICE_KEYS,
  ...DESKTOP_DEVICE_KEYS,
  'mediaServers',
  'activeMediaServerId',
  'dictionaryContent',
  'llmSettings',
  'asr',
  'httpServerApiKey',
  'android',
  'configVersion',
]);

function cloneConfig(config: AppConfig): AppConfig {
  if (typeof structuredClone === 'function') {
    try {
      return structuredClone(config);
    } catch {
      // Fallback below for non-cloneable test mocks
    }
  }
  return JSON.parse(JSON.stringify(config)) as AppConfig;
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function deepEqual(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) {
    return true;
  }
  if (typeof a !== typeof b || a === null || b === null) {
    return false;
  }
  if (Array.isArray(a) || Array.isArray(b)) {
    if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) {
      return false;
    }
    for (let i = 0; i < a.length; i += 1) {
      if (!deepEqual(a[i], b[i])) {
        return false;
      }
    }
    return true;
  }
  if (isPlainObject(a) && isPlainObject(b)) {
    const keysA = Object.keys(a).filter((k) => a[k] !== undefined);
    const keysB = Object.keys(b).filter((k) => b[k] !== undefined);
    if (keysA.length !== keysB.length) {
      return false;
    }
    for (const key of keysA) {
      if (!Object.hasOwn(b, key) || !deepEqual(a[key], b[key])) {
        return false;
      }
    }
    return true;
  }
  return false;
}

function stripSecretsFromValue(value: unknown, rootIsIdMap = false): unknown {
  return stripSecretsFromConfigValue(value, rootIsIdMap);
}

function extractSecretFields(obj: Record<string, unknown>): Record<string, string> {
  const fields: Record<string, string> = {};
  for (const [key, value] of Object.entries(obj)) {
    if (isCredentialFieldKey(key) && typeof value === 'string' && value.trim().length > 0) {
      fields[key] = value;
    }
  }
  return fields;
}

function addCredentialEntry(
  map: Map<string, CredentialEntry>,
  category: CredentialCategory,
  targetId: string,
  fields: Record<string, string>
): void {
  const trimmedTarget = targetId.trim();
  if (!trimmedTarget || Object.keys(fields).length === 0) {
    return;
  }
  const entityId = buildCredentialEntityId(category, trimmedTarget);
  map.set(entityId, { entityId, category, targetId: trimmedTarget, fields });
}

function extractCredentials(config: AppConfig): Map<string, CredentialEntry> {
  const map = new Map<string, CredentialEntry>();
  const raw = config as unknown as Record<string, unknown>;

  if (isPlainObject(raw.llmSettings)) {
    if (isPlainObject(raw.llmSettings.customProviders)) {
      for (const [providerId, providerVal] of Object.entries(raw.llmSettings.customProviders)) {
        if (isPlainObject(providerVal)) {
          const targetId =
            typeof providerVal.id === 'string' && providerVal.id.trim().length > 0
              ? providerVal.id
              : providerId;
          addCredentialEntry(map, 'llm_provider', targetId, extractSecretFields(providerVal));
        }
      }
    } else if (Array.isArray(raw.llmSettings.customProviders)) {
      for (const providerVal of raw.llmSettings.customProviders) {
        if (isPlainObject(providerVal) && typeof providerVal.id === 'string') {
          addCredentialEntry(map, 'llm_provider', providerVal.id, extractSecretFields(providerVal));
        }
      }
    }
    if (isPlainObject(raw.llmSettings.providers)) {
      for (const [providerId, providerVal] of Object.entries(raw.llmSettings.providers)) {
        if (isPlainObject(providerVal)) {
          addCredentialEntry(map, 'llm_provider', providerId, extractSecretFields(providerVal));
        }
      }
    }
    if (isPlainObject(raw.llmSettings.models)) {
      for (const [modelId, modelVal] of Object.entries(raw.llmSettings.models)) {
        if (isPlainObject(modelVal)) {
          addCredentialEntry(map, 'llm_model', modelId, extractSecretFields(modelVal));
        }
      }
    }
  }

  if (isPlainObject(raw.asr) && isPlainObject(raw.asr.providers)) {
    const providers = raw.asr.providers;
    if (isPlainObject(providers.online)) {
      for (const [providerId, providerVal] of Object.entries(providers.online)) {
        if (isPlainObject(providerVal)) {
          addCredentialEntry(map, 'asr_online', providerId, extractSecretFields(providerVal));
        }
      }
    }
    for (const [legacyKey, canonicalId] of [
      ['volcengineDoubao', 'volcengine-doubao'],
      ['volcengine_doubao', 'volcengine-doubao'],
      ['groqWhisper', 'groq-whisper'],
      ['groq_whisper', 'groq-whisper'],
    ] as const) {
      const legacyVal = providers[legacyKey];
      const canonicalEntityId = buildCredentialEntityId('asr_online', canonicalId);
      if (isPlainObject(legacyVal) && !map.has(canonicalEntityId)) {
        addCredentialEntry(map, 'asr_online', canonicalId, extractSecretFields(legacyVal));
      }
    }
  }

  if (Array.isArray(raw.mediaServers)) {
    for (const server of raw.mediaServers) {
      if (isPlainObject(server) && typeof server.id === 'string') {
        addCredentialEntry(map, 'media_server', server.id, extractSecretFields(server));
      }
    }
  } else {
    const legacyKey = [raw.embyApiKey, raw.embyToken].find(
      (v): v is string => typeof v === 'string' && v.trim().length > 0
    );
    if (legacyKey) {
      addCredentialEntry(map, 'media_server', 'default-emby', { apiKey: legacyKey });
    }
  }

  if (typeof raw.httpServerApiKey === 'string' && raw.httpServerApiKey.trim().length > 0) {
    addCredentialEntry(map, 'http_api_server', 'default', { apiKey: raw.httpServerApiKey });
  }

  return map;
}

function projectSanitizedMediaServers(
  servers: AppConfig['mediaServers']
): MediaServerMetadata_Deserialize[] | undefined {
  if (!servers) {
    return undefined;
  }
  return servers
    .filter((s) => s.id.trim().length > 0 && s.serverUrl.trim().length > 0)
    .map((s) => ({
      id: s.id.trim(),
      name: s.name,
      serverType: s.serverType,
      serverUrl: s.serverUrl.trim(),
      username: s.username ?? null,
      adminUserId: s.adminUserId ?? null,
      allowInvalidCerts: s.allowInvalidCerts ?? false,
      streamMode: s.streamMode ?? 'auto',
      createdAt: s.createdAt ?? 0,
      updatedAt: s.updatedAt ?? 0,
    }));
}

function extractSanitizedLlmCatalog(
  llmSettings: unknown
): LlmCatalogPortableConfig_Deserialize | undefined {
  if (!isPlainObject(llmSettings)) {
    return undefined;
  }
  const catalog: Record<string, unknown> = {};
  const idMapKeys = new Set(['providers', 'customProviders', 'models']);
  for (const key of ['providers', 'customProviders', 'models', 'modelOrder']) {
    if (llmSettings[key] !== undefined) {
      catalog[key] = stripSecretsFromValue(
        llmSettings[key],
        idMapKeys.has(key) && isPlainObject(llmSettings[key])
      );
    }
  }
  return catalog as LlmCatalogPortableConfig_Deserialize;
}

function buildChangedFieldsPatch(
  keys: readonly string[],
  prevRaw: Record<string, unknown>,
  nextRaw: Record<string, unknown>,
  mapKey?: (key: string) => string
): Record<string, unknown> | null {
  const patch: Record<string, unknown> = {};
  for (const key of keys) {
    if (!deepEqual(prevRaw[key], nextRaw[key])) {
      const patchKey = mapKey ? mapKey(key) : key;
      patch[patchKey] = nextRaw[key] ?? null;
    }
  }
  return Object.keys(patch).length > 0 ? patch : null;
}

interface PersistencePlan {
  fallbackToFullSave: boolean;
  credentialSets: CredentialEntry[];
  credentialDeletes: string[];
  portablePatch: PortableConfigPatch_Deserialize | null;
  devicePatch: DeviceConfigPatch_Deserialize | null;
}

function diffConfigsForPersistence(baseline: AppConfig, next: AppConfig): PersistencePlan {
  const prevCreds = extractCredentials(baseline);
  const nextCreds = extractCredentials(next);
  const credentialSets: CredentialEntry[] = [];
  const credentialDeletes: string[] = [];

  for (const [entityId, nextEntry] of nextCreds) {
    const prevEntry = prevCreds.get(entityId);
    if (!prevEntry || !deepEqual(prevEntry.fields, nextEntry.fields)) {
      credentialSets.push(nextEntry);
    }
  }
  for (const entityId of prevCreds.keys()) {
    if (!nextCreds.has(entityId)) {
      credentialDeletes.push(entityId);
    }
  }

  const prevRaw = baseline as unknown as Record<string, unknown>;
  const nextRaw = next as unknown as Record<string, unknown>;
  const allTopKeys = new Set([...Object.keys(prevRaw), ...Object.keys(nextRaw)]);

  for (const key of allTopKeys) {
    if (deepEqual(prevRaw[key], nextRaw[key])) {
      continue;
    }
    if (LIBRARY_FALLBACK_KEYS.has(key) || !KNOWN_HANDLED_KEYS.has(key)) {
      return {
        fallbackToFullSave: true,
        credentialSets: [],
        credentialDeletes: [],
        portablePatch: null,
        devicePatch: null,
      };
    }
  }

  const portablePatch: PortableConfigPatch_Deserialize = {};
  let hasPortableChanges = false;

  const textPatch: Record<string, unknown> = {};
  for (const key of TEXT_PROCESSING_KEYS) {
    if (!deepEqual(prevRaw[key], nextRaw[key])) {
      textPatch[key] = nextRaw[key] ?? null;
    }
  }
  if (Object.keys(textPatch).length > 0) {
    portablePatch.textProcessing = textPatch as PortableConfigPatch_Deserialize['textProcessing'];
    hasPortableChanges = true;
  }

  const prevMediaMeta = projectSanitizedMediaServers(baseline.mediaServers);
  const nextMediaMeta = projectSanitizedMediaServers(next.mediaServers);
  const mediaPatch: Record<string, unknown> = {};
  if (!deepEqual(prevMediaMeta, nextMediaMeta)) {
    mediaPatch.servers = nextMediaMeta ?? [];
  }
  if (!deepEqual(baseline.activeMediaServerId, next.activeMediaServerId)) {
    mediaPatch.activeMediaServerId = next.activeMediaServerId ?? null;
  }
  if (Object.keys(mediaPatch).length > 0) {
    portablePatch.mediaServers = mediaPatch as PortableConfigPatch_Deserialize['mediaServers'];
    hasPortableChanges = true;
  }

  const prevDict = prevRaw.dictionaryContent;
  const nextDict = nextRaw.dictionaryContent;
  if (!deepEqual(prevDict, nextDict)) {
    portablePatch.dictionaryContent = typeof nextDict === 'string' ? nextDict : '';
    hasPortableChanges = true;
  }

  const prevLlmCatalog = extractSanitizedLlmCatalog(prevRaw.llmSettings);
  const nextLlmCatalog = extractSanitizedLlmCatalog(nextRaw.llmSettings);
  if (!deepEqual(prevLlmCatalog, nextLlmCatalog)) {
    if (!nextLlmCatalog) {
      return {
        fallbackToFullSave: true,
        credentialSets: [],
        credentialDeletes: [],
        portablePatch: null,
        devicePatch: null,
      };
    }
    portablePatch.llmCatalog = nextLlmCatalog;
    hasPortableChanges = true;
  }

  // Check unknown keys inside llmSettings or asr
  const prevLlmObj = isPlainObject(prevRaw.llmSettings) ? prevRaw.llmSettings : {};
  const nextLlmObj = isPlainObject(nextRaw.llmSettings) ? nextRaw.llmSettings : {};
  for (const llmKey of new Set([...Object.keys(prevLlmObj), ...Object.keys(nextLlmObj)])) {
    if (
      ![
        'providers',
        'customProviders',
        'models',
        'modelOrder',
        'activeProvider',
        'selections',
      ].includes(llmKey) &&
      !deepEqual(prevLlmObj[llmKey], nextLlmObj[llmKey])
    ) {
      return {
        fallbackToFullSave: true,
        credentialSets: [],
        credentialDeletes: [],
        portablePatch: null,
        devicePatch: null,
      };
    }
  }

  const prevAsrObj = isPlainObject(prevRaw.asr) ? prevRaw.asr : {};
  const nextAsrObj = isPlainObject(nextRaw.asr) ? nextRaw.asr : {};
  for (const asrKey of new Set([...Object.keys(prevAsrObj), ...Object.keys(nextAsrObj)])) {
    if (
      !['selections', 'providers'].includes(asrKey) &&
      !deepEqual(prevAsrObj[asrKey], nextAsrObj[asrKey])
    ) {
      return {
        fallbackToFullSave: true,
        credentialSets: [],
        credentialDeletes: [],
        portablePatch: null,
        devicePatch: null,
      };
    }
  }
  const prevAsrProviders = isPlainObject(prevAsrObj.providers) ? prevAsrObj.providers : {};
  const nextAsrProviders = isPlainObject(nextAsrObj.providers) ? nextAsrObj.providers : {};
  for (const provKey of new Set([
    ...Object.keys(prevAsrProviders),
    ...Object.keys(nextAsrProviders),
  ])) {
    if (
      provKey !== 'online' &&
      !deepEqual(
        stripSecretsFromValue(prevAsrProviders[provKey]),
        stripSecretsFromValue(nextAsrProviders[provKey])
      )
    ) {
      return {
        fallbackToFullSave: true,
        credentialSets: [],
        credentialDeletes: [],
        portablePatch: null,
        devicePatch: null,
      };
    }
  }
  const prevOnlineAsr = stripSecretsFromValue(prevAsrProviders.online, true);
  const nextOnlineAsr = stripSecretsFromValue(nextAsrProviders.online, true);
  if (!deepEqual(prevOnlineAsr, nextOnlineAsr)) {
    portablePatch.asrProviders = {
      online: (isPlainObject(nextOnlineAsr) ? nextOnlineAsr : {}) as Record<
        string,
        Record<string, unknown>
      >,
    };
    hasPortableChanges = true;
  }

  const devicePatch: DeviceConfigPatch_Deserialize = {};
  let hasDeviceChanges = false;

  const generalPatch = buildChangedFieldsPatch(GENERAL_DEVICE_KEYS, prevRaw, nextRaw);
  if (generalPatch) {
    devicePatch.general = generalPatch as DeviceConfigPatch_Deserialize['general'];
    hasDeviceChanges = true;
  }

  const networkPatch = buildChangedFieldsPatch(NETWORK_DEVICE_KEYS, prevRaw, nextRaw);
  if (networkPatch) {
    devicePatch.network = networkPatch as DeviceConfigPatch_Deserialize['network'];
    hasDeviceChanges = true;
  }

  const transcriptionPatch = buildChangedFieldsPatch(TRANSCRIPTION_DEVICE_KEYS, prevRaw, nextRaw);
  if (transcriptionPatch) {
    devicePatch.transcription =
      transcriptionPatch as DeviceConfigPatch_Deserialize['transcription'];
    hasDeviceChanges = true;
  }

  const engineSelectionsPatch: Record<string, unknown> = {};
  if (!deepEqual(prevAsrObj.selections, nextAsrObj.selections)) {
    engineSelectionsPatch.asr = (nextAsrObj.selections ??
      null) as AppAsrSelections_Deserialize | null;
  }
  if (!deepEqual(prevLlmObj.activeProvider, nextLlmObj.activeProvider)) {
    engineSelectionsPatch.llmActiveProvider =
      typeof nextLlmObj.activeProvider === 'string' ? nextLlmObj.activeProvider : null;
  }
  if (!deepEqual(prevLlmObj.selections, nextLlmObj.selections)) {
    engineSelectionsPatch.llmSelections = isPlainObject(nextLlmObj.selections)
      ? (nextLlmObj.selections as Partial<Record<string, unknown>>)
      : null;
  }
  if (Object.keys(engineSelectionsPatch).length > 0) {
    devicePatch.engineSelections =
      engineSelectionsPatch as DeviceConfigPatch_Deserialize['engineSelections'];
    hasDeviceChanges = true;
  }

  const localModelsPatch = buildChangedFieldsPatch(LOCAL_MODELS_DEVICE_KEYS, prevRaw, nextRaw);
  if (localModelsPatch) {
    devicePatch.localModels = localModelsPatch as DeviceConfigPatch_Deserialize['localModels'];
    hasDeviceChanges = true;
  }

  const desktopPatch = buildChangedFieldsPatch(DESKTOP_DEVICE_KEYS, prevRaw, nextRaw);
  if (desktopPatch) {
    devicePatch.desktop = desktopPatch as DeviceConfigPatch_Deserialize['desktop'];
    hasDeviceChanges = true;
  }

  if (!deepEqual(prevRaw.android, nextRaw.android)) {
    if (isPlainObject(nextRaw.android)) {
      devicePatch.android = nextRaw.android as DeviceConfigPatch_Deserialize['android'];
      hasDeviceChanges = true;
    } else {
      return {
        fallbackToFullSave: true,
        credentialSets: [],
        credentialDeletes: [],
        portablePatch: null,
        devicePatch: null,
      };
    }
  }

  return {
    fallbackToFullSave: false,
    credentialSets,
    credentialDeletes,
    portablePatch: hasPortableChanges ? portablePatch : null,
    devicePatch: hasDeviceChanges ? devicePatch : null,
  };
}

export function setPersistedConfigBaseline(config: AppConfig | null): void {
  persistedBaseline = config ? cloneConfig(config) : null;
  baselineVersion += 1;
}

function mergeCredentialFieldsById(currentList: unknown, incomingList: unknown): unknown {
  if (!Array.isArray(incomingList)) {
    return incomingList;
  }
  const currentById = new Map<string, Record<string, unknown>>();
  if (Array.isArray(currentList)) {
    for (const item of currentList) {
      if (isPlainObject(item) && typeof item.id === 'string' && item.id.length > 0) {
        currentById.set(item.id, item);
      }
    }
  }
  return incomingList.map((item) => {
    if (!isPlainObject(item) || typeof item.id !== 'string') {
      return item;
    }
    const existing = currentById.get(item.id);
    if (!existing) {
      return item;
    }
    const merged: Record<string, unknown> = { ...item };
    for (const [key, curVal] of Object.entries(existing)) {
      if (
        isCredentialFieldKey(key) &&
        typeof curVal === 'string' &&
        curVal.trim().length > 0 &&
        (typeof merged[key] !== 'string' || merged[key].trim().length === 0)
      ) {
        merged[key] = curVal;
      }
    }
    return merged;
  });
}

function hasNonEmptyCredentialField(entry: Record<string, unknown>): boolean {
  return Object.entries(entry).some(
    ([key, value]) =>
      isCredentialFieldKey(key) && typeof value === 'string' && value.trim().length > 0
  );
}

function mergeCredentialFieldsByKey(currentMap: unknown, incomingMap: unknown): unknown {
  if (!isPlainObject(incomingMap)) {
    return incomingMap;
  }
  const existingMap = isPlainObject(currentMap) ? currentMap : {};
  const mergedMap: Record<string, unknown> = { ...incomingMap };
  // A credential-bearing entry the incoming snapshot dropped must not lose its secret.
  for (const [entryKey, existingEntry] of Object.entries(existingMap)) {
    if (entryKey in mergedMap) continue;
    if (isPlainObject(existingEntry) && hasNonEmptyCredentialField(existingEntry)) {
      mergedMap[entryKey] = existingEntry;
    }
  }
  for (const [entryKey, incomingEntry] of Object.entries(incomingMap)) {
    const existingEntry = existingMap[entryKey];
    if (!isPlainObject(incomingEntry) || !isPlainObject(existingEntry)) {
      continue;
    }
    const mergedEntry: Record<string, unknown> = { ...incomingEntry };
    for (const [fieldKey, curVal] of Object.entries(existingEntry)) {
      if (
        isCredentialFieldKey(fieldKey) &&
        typeof curVal === 'string' &&
        curVal.trim().length > 0 &&
        (typeof mergedEntry[fieldKey] !== 'string' || mergedEntry[fieldKey].trim().length === 0)
      ) {
        mergedEntry[fieldKey] = curVal;
      }
    }
    mergedMap[entryKey] = mergedEntry;
  }
  return mergedMap;
}

export function mergeExternalConfigPreservingCredentials(
  current: AppConfig,
  incoming: Partial<AppConfig>
): AppConfig {
  const curRaw = current as unknown as Record<string, unknown>;
  const incRaw = incoming as unknown as Record<string, unknown>;
  const merged: Record<string, unknown> = {
    ...curRaw,
    ...incRaw,
  };

  for (const scalarSecretKey of ['httpServerApiKey', 'embyApiKey', 'embyToken'] as const) {
    const curVal = curRaw[scalarSecretKey];
    const incVal = incRaw[scalarSecretKey];
    if (
      typeof curVal === 'string' &&
      curVal.trim().length > 0 &&
      (typeof incVal !== 'string' || incVal.trim().length === 0)
    ) {
      merged[scalarSecretKey] = curVal;
    }
  }

  const curLlm = current.llmSettings;
  const incLlm = incoming.llmSettings;
  if (isPlainObject(curLlm) && isPlainObject(incLlm)) {
    const nextLlm: Record<string, unknown> = { ...curLlm, ...incLlm };
    if (incLlm.providers !== undefined) {
      nextLlm.providers = mergeCredentialFieldsByKey(curLlm.providers, incLlm.providers);
    }
    if (incLlm.customProviders !== undefined) {
      nextLlm.customProviders = Array.isArray(incLlm.customProviders)
        ? mergeCredentialFieldsById(curLlm.customProviders, incLlm.customProviders)
        : mergeCredentialFieldsByKey(curLlm.customProviders, incLlm.customProviders);
    }
    if (incLlm.models !== undefined) {
      nextLlm.models = mergeCredentialFieldsByKey(curLlm.models, incLlm.models);
    }
    merged.llmSettings = nextLlm;
  }

  const curAsr = current.asr;
  const incAsr = incoming.asr;
  if (
    isPlainObject(curAsr) &&
    isPlainObject(incAsr) &&
    isPlainObject(curAsr.providers) &&
    isPlainObject(incAsr.providers)
  ) {
    const curAsrProviders = curAsr.providers as unknown as Record<string, unknown>;
    const incAsrProviders = incAsr.providers as unknown as Record<string, unknown>;
    const nextProviders: Record<string, unknown> = {
      ...curAsrProviders,
      ...incAsrProviders,
    };
    if (incAsrProviders.online !== undefined) {
      nextProviders.online = mergeCredentialFieldsByKey(
        curAsrProviders.online,
        incAsrProviders.online
      );
    }
    for (const legacyKey of [
      'volcengineDoubao',
      'volcengine_doubao',
      'groqWhisper',
      'groq_whisper',
    ]) {
      const curLegacy = curAsrProviders[legacyKey];
      const incLegacy = incAsrProviders[legacyKey];
      if (isPlainObject(curLegacy) && isPlainObject(incLegacy)) {
        const patchedLegacy: Record<string, unknown> = { ...incLegacy };
        for (const [k, curVal] of Object.entries(curLegacy)) {
          if (
            isCredentialFieldKey(k) &&
            typeof curVal === 'string' &&
            curVal.length > 0 &&
            (typeof patchedLegacy[k] !== 'string' || patchedLegacy[k].length === 0)
          ) {
            patchedLegacy[k] = curVal;
          }
        }
        nextProviders[legacyKey] = patchedLegacy;
      }
    }
    merged.asr = {
      ...curAsr,
      ...incAsr,
      providers: nextProviders,
    };
  }

  if (incoming.mediaServers !== undefined) {
    merged.mediaServers = mergeCredentialFieldsById(current.mediaServers, incoming.mediaServers);
  }

  return merged as unknown as AppConfig;
}

export function applyExternalConfigUpdateToBaseline(updated: AppConfig): void {
  persistedBaseline = cloneConfig(updated);
  baselineVersion += 1;
}

export function cancelPendingConfigPersistence(): void {
  clearTimeout(pendingTimer);
  pendingTimer = undefined;
  pendingConfig = null;
  immediateHandledConfig = null;
  pendingGeneration += 1;
  committedGeneration = pendingGeneration;
  baselineVersion += 1;
}

export async function flushConfigPersistence(): Promise<void> {
  while (activeFlushPromise) {
    try {
      await activeFlushPromise;
    } catch (error) {
      if (pendingConfig === null || committedGeneration >= pendingGeneration) {
        throw error;
      }
    }
  }
  if (pendingConfig === null || committedGeneration >= pendingGeneration) {
    return;
  }

  activeFlushPromise = (async () => {
    try {
      while (pendingConfig !== null && committedGeneration < pendingGeneration) {
        clearTimeout(pendingTimer);
        pendingTimer = undefined;

        let configToSave = pendingConfig;
        const targetGeneration = pendingGeneration;
        const startBaselineVersion = baselineVersion;

        if (persistedBaseline === null) {
          await settingsStore.set(STORE_KEY_CONFIG, configToSave);
        } else {
          const plan = diffConfigsForPersistence(persistedBaseline, configToSave);
          if (plan.fallbackToFullSave) {
            await settingsStore.set(STORE_KEY_CONFIG, configToSave);
          } else {
            const hasAnyMutation =
              plan.credentialSets.length > 0 ||
              plan.credentialDeletes.length > 0 ||
              plan.devicePatch !== null ||
              plan.portablePatch !== null;

            if (hasAnyMutation) {
              for (const entry of plan.credentialSets) {
                await setCredentialFields(entry.category, entry.targetId, entry.fields);
              }
              for (const entityId of plan.credentialDeletes) {
                await deleteCredential(entityId);
              }
              if (plan.devicePatch !== null) {
                await patchDeviceConfig(plan.devicePatch);
              }
              if (plan.portablePatch !== null) {
                await patchPortableConfig(plan.portablePatch);
                if (typeof plan.portablePatch.dictionaryContent === 'string') {
                  const syncedSets = syncUnifiedSetsFromDictionary(
                    plan.portablePatch.dictionaryContent,
                    configToSave.hotwordSets,
                    configToSave.textReplacementSets
                  );
                  configToSave = {
                    ...configToSave,
                    hotwordSets: syncedSets.hotwordSets,
                    textReplacementSets: syncedSets.textReplacementSets,
                  };
                  useConfigStore.setState((state) => {
                    if (
                      state.config.dictionaryContent !== configToSave.dictionaryContent ||
                      (deepEqual(state.config.hotwordSets, syncedSets.hotwordSets) &&
                        deepEqual(state.config.textReplacementSets, syncedSets.textReplacementSets))
                    ) {
                      return state;
                    }
                    return {
                      config: {
                        ...state.config,
                        hotwordSets: syncedSets.hotwordSets,
                        textReplacementSets: syncedSets.textReplacementSets,
                      },
                    };
                  });
                }
              }
              await settingsStore.notifyExternalUpdate?.(STORE_KEY_CONFIG, configToSave);
            }
          }
        }
        await emit('asr-config-updated');
        if (baselineVersion === startBaselineVersion) {
          persistedBaseline = cloneConfig(configToSave);
        }

        if (committedGeneration < targetGeneration) {
          committedGeneration = targetGeneration;
        }
        if (pendingGeneration === targetGeneration) {
          pendingConfig = null;
        }
      }
    } catch (e) {
      logger.error('Failed to save config to store during flush:', e);
      throw e;
    } finally {
      activeFlushPromise = null;
    }
  })();

  await activeFlushPromise;
}

export function hasPendingConfigPersistence(): boolean {
  return pendingConfig !== null || pendingTimer !== undefined || activeFlushPromise !== null;
}

export function scheduleConfigPersistence(config: AppConfig): void {
  // Skip the React effect echo triggered by `persistConfigImmediately`'s synchronous
  // `setConfig(next)` or failure rollback so we do not arm a redundant 500ms flush or
  // emit a duplicate `asr-config-updated` event.
  if (config === immediateHandledConfig) {
    immediateHandledConfig = null;
    return;
  }
  immediateHandledConfig = null;
  pendingConfig = config;
  pendingGeneration += 1;
  clearTimeout(pendingTimer);
  pendingTimer = setTimeout(() => {
    void flushConfigPersistence().catch((e) => {
      logger.error('Failed to save config to store:', e);
    });
  }, 500);
}

function hasSurvivingConfigDirtyChanges(
  baseline: AppConfig | null,
  candidate: AppConfig,
  hadPriorPending: boolean
): boolean {
  if (baseline === null) {
    return hadPriorPending;
  }
  const plan = diffConfigsForPersistence(baseline, candidate);
  return (
    plan.fallbackToFullSave ||
    plan.credentialSets.length > 0 ||
    plan.credentialDeletes.length > 0 ||
    plan.devicePatch !== null ||
    plan.portablePatch !== null
  );
}

export async function persistConfigImmediately(patch: Partial<AppConfig>): Promise<void> {
  const run = async (): Promise<void> => {
    // Wait for any in-flight flush before capturing the baseline and applying this patch
    // so a failing earlier immediate write cannot be silently replayed by a queued write.
    while (activeFlushPromise) {
      await activeFlushPromise.catch(() => undefined);
    }

    const { config, setConfig } = useConfigStore.getState();
    const hadPriorPending = pendingConfig !== null;
    const rollbackSource = persistedBaseline ?? config;
    const previousEntries = new Map<keyof AppConfig, unknown>();
    for (const key of Object.keys(patch) as (keyof AppConfig)[]) {
      previousEntries.set(key, rollbackSource[key]);
    }

    const next = { ...config, ...patch };
    // Arm and start flushing BEFORE notifying store subscribers so background pre-warm
    // effects can await the in-flight `patchDeviceConfig` IPC before calling `prepare()`.
    immediateHandledConfig = next;
    pendingConfig = next;
    const targetGeneration = ++pendingGeneration;
    const flushPromise = flushConfigPersistence();
    setConfig(next);

    try {
      await flushPromise;
    } catch (error) {
      const latest = useConfigStore.getState().config;
      const rollbackPatch: Partial<AppConfig> = {};
      let shouldRollback = false;
      for (const [key, attemptedValue] of Object.entries(patch) as [keyof AppConfig, unknown][]) {
        const previousValue = previousEntries.get(key);
        if (deepEqual(latest[key], attemptedValue) && !deepEqual(previousValue, attemptedValue)) {
          (rollbackPatch as Record<string, unknown>)[key] = previousValue;
          shouldRollback = true;
        }
      }
      const rolledBack = shouldRollback ? { ...latest, ...rollbackPatch } : latest;
      if (shouldRollback) {
        immediateHandledConfig = rolledBack;
        setConfig(rolledBack);
      }

      if (pendingGeneration === targetGeneration) {
        if (hasSurvivingConfigDirtyChanges(persistedBaseline, rolledBack, hadPriorPending)) {
          pendingConfig = rolledBack;
          clearTimeout(pendingTimer);
          pendingTimer = setTimeout(() => {
            void flushConfigPersistence().catch((e) => {
              logger.error('Failed to persist config changes:', e);
            });
          }, 500);
        } else {
          pendingConfig = null;
          committedGeneration = targetGeneration;
        }
      } else if (pendingConfig !== null) {
        // Revert failed patch fields from a newer pending debounced snapshot so its
        // timer does not silently replay a value that was rolled back in the UI.
        const sanitizedPending = { ...pendingConfig };
        let modifiedPending = false;
        for (const [key, attemptedValue] of Object.entries(patch) as [keyof AppConfig, unknown][]) {
          const previousValue = previousEntries.get(key);
          if (
            deepEqual(sanitizedPending[key], attemptedValue) &&
            !deepEqual(previousValue, attemptedValue)
          ) {
            (sanitizedPending as Record<string, unknown>)[key] = previousValue;
            modifiedPending = true;
          }
        }
        if (modifiedPending) {
          if (hasSurvivingConfigDirtyChanges(persistedBaseline, sanitizedPending, true)) {
            pendingConfig = sanitizedPending;
          } else {
            clearTimeout(pendingTimer);
            pendingTimer = undefined;
            pendingConfig = null;
            committedGeneration = pendingGeneration;
          }
        }
      }
      throw error;
    }
  };

  const chained = immediatePersistQueue.then(run, run);
  immediatePersistQueue = chained.then(
    () => undefined,
    () => undefined
  );
  return chained;
}
