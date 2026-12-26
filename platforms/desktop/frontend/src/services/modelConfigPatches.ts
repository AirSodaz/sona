import type { AppConfig } from '../types/config';
import type { ModelCatalogRestoreDefaults, ModelInfo } from '../types/modelCatalog';
import {
  createDefaultAsrConfig,
  syncLegacyAsrSelectionFields,
  syncOnlineAsrProviderConfig,
  syncStreamingAsrSelectionFields,
  VOLCENGINE_DOUBAO_FLASH_BATCH_ENDPOINT,
  VOLCENGINE_DOUBAO_FLASH_BATCH_RESOURCE_ID,
  VOLCENGINE_DOUBAO_PROVIDER_ID,
} from './asrConfigService';

export function buildModelPathConfigPatch(
  config: AppConfig,
  model: ModelInfo,
  path: string
): Partial<AppConfig> {
  const updates: Partial<AppConfig> = {};

  if (model.modes && model.modes.length > 0) {
    if (model.modes.includes('streaming') || model.modes.includes('live')) {
      Object.assign(
        updates,
        syncStreamingAsrSelectionFields(config, {
          modelId: model.id,
          modelPath: path,
        })
      );
    }
    if (model.modes.includes('batch')) {
      Object.assign(
        updates,
        syncLegacyAsrSelectionFields({ ...config, ...updates }, 'batch', {
          modelId: model.id,
          modelPath: path,
        })
      );
    }
    return updates;
  }

  switch (model.type) {
    case 'vad':
      return { liveVadModelPath: path, batchVadModelPath: path };
    case 'punctuation':
      return { livePunctuationModelPath: path, batchPunctuationModelPath: path };
    case 'speaker-segmentation':
      return {
        liveSpeakerSegmentationModelPath: path,
        batchSpeakerSegmentationModelPath: path,
      };
    case 'speaker-embedding':
      return {
        liveSpeakerEmbeddingModelPath: path,
        batchSpeakerEmbeddingModelPath: path,
      };
    case 'alignment':
      return {
        liveAlignmentModelPath: path,
        batchAlignmentModelPath: path,
      };
    case 'itn':
      return {};
    default:
      return updates;
  }
}

export function buildEmptyCompanionPathConfigPatch(
  config: AppConfig,
  model: ModelInfo,
  path: string
): Partial<AppConfig> {
  const updates: Partial<AppConfig> = {};
  switch (model.type) {
    case 'vad':
      if (!config.liveVadModelPath) updates.liveVadModelPath = path;
      if (!config.batchVadModelPath) updates.batchVadModelPath = path;
      return updates;
    case 'punctuation':
      if (!config.livePunctuationModelPath) updates.livePunctuationModelPath = path;
      if (!config.batchPunctuationModelPath) updates.batchPunctuationModelPath = path;
      return updates;
    case 'speaker-segmentation':
      if (!config.liveSpeakerSegmentationModelPath) updates.liveSpeakerSegmentationModelPath = path;
      if (!config.batchSpeakerSegmentationModelPath) {
        updates.batchSpeakerSegmentationModelPath = path;
      }
      return updates;
    case 'speaker-embedding':
      if (!config.liveSpeakerEmbeddingModelPath) updates.liveSpeakerEmbeddingModelPath = path;
      if (!config.batchSpeakerEmbeddingModelPath) updates.batchSpeakerEmbeddingModelPath = path;
      return updates;
    case 'alignment':
      if (!config.liveAlignmentModelPath) updates.liveAlignmentModelPath = path;
      if (!config.batchAlignmentModelPath) updates.batchAlignmentModelPath = path;
      return updates;
    default:
      return updates;
  }
}

export function buildModelRemovalConfigPatch(
  config: AppConfig,
  deletedPath: string
): Partial<AppConfig> {
  const updates: Partial<AppConfig> = {};
  const asr = createDefaultAsrConfig(config.streamingModelPath, config.batchModelPath);

  if (config.asr?.selections) {
    asr.selections = { ...config.asr.selections };
  }

  if (config.streamingModelPath === deletedPath) {
    updates.streamingModelPath = '';
    asr.selections.live = { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' };
    asr.selections.caption = { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' };
    asr.selections.voiceTyping = {
      engine: 'local',
      mode: 'streaming',
      modelId: null,
      modelPath: '',
    };
  }

  if (config.batchModelPath === deletedPath) {
    updates.batchModelPath = '';
    asr.selections.batch = { engine: 'local', mode: 'batch', modelId: null, modelPath: '' };
  }

  if (config.livePunctuationModelPath === deletedPath) {
    updates.livePunctuationModelPath = '';
  }

  if (config.batchPunctuationModelPath === deletedPath) {
    updates.batchPunctuationModelPath = '';
  }

  if (config.liveVadModelPath === deletedPath) {
    updates.liveVadModelPath = '';
  }

  if (config.batchVadModelPath === deletedPath) {
    updates.batchVadModelPath = '';
  }

  if (config.liveSpeakerSegmentationModelPath === deletedPath) {
    updates.liveSpeakerSegmentationModelPath = '';
  }

  if (config.batchSpeakerSegmentationModelPath === deletedPath) {
    updates.batchSpeakerSegmentationModelPath = '';
  }

  if (config.liveSpeakerEmbeddingModelPath === deletedPath) {
    updates.liveSpeakerEmbeddingModelPath = '';
  }

  if (config.batchSpeakerEmbeddingModelPath === deletedPath) {
    updates.batchSpeakerEmbeddingModelPath = '';
  }

  if (config.liveAlignmentModelPath === deletedPath) {
    updates.liveAlignmentModelPath = '';
  }

  if (config.batchAlignmentModelPath === deletedPath) {
    updates.batchAlignmentModelPath = '';
  }
  return {
    ...updates,
    asr,
  };
}

export function buildRestoreDefaultModelConfigPatch(
  config: AppConfig,
  defaults: ModelCatalogRestoreDefaults
): Partial<AppConfig> {
  const updates: Partial<AppConfig> = {
    livePunctuationModelPath: defaults.punctuationModelPath ?? '',
    batchPunctuationModelPath: defaults.punctuationModelPath ?? '',
    liveVadModelPath: defaults.vadModelPath ?? '',
    batchVadModelPath: defaults.vadModelPath ?? '',
    liveSpeakerSegmentationModelPath: defaults.speakerSegmentationModelPath ?? '',
    batchSpeakerSegmentationModelPath: defaults.speakerSegmentationModelPath ?? '',
    liveSpeakerEmbeddingModelPath: defaults.speakerEmbeddingModelPath ?? '',
    batchSpeakerEmbeddingModelPath: defaults.speakerEmbeddingModelPath ?? '',
    liveAlignmentModelPath: defaults.alignmentModelPath ?? '',
    batchAlignmentModelPath: defaults.alignmentModelPath ?? '',
    batchVadEnabled: defaults.batchVadEnabled ?? true,
    liveVadBufferSize: Number.isFinite(defaults.vadBufferSize) ? defaults.vadBufferSize : 5,
    batchVadBufferSize: Number.isFinite(defaults.vadBufferSize) ? defaults.vadBufferSize : 5,
    maxConcurrent: Number.isFinite(defaults.maxConcurrent) ? defaults.maxConcurrent : 2,
    enableITN: defaults.enableITN,
  };

  if (defaults.streamingModelPath !== undefined) {
    Object.assign(
      updates,
      syncStreamingAsrSelectionFields(
        { ...config, ...updates },
        {
          modelId: null,
          modelPath: defaults.streamingModelPath,
        }
      )
    );
  }

  if (defaults.batchModelPath !== undefined) {
    Object.assign(
      updates,
      syncLegacyAsrSelectionFields({ ...config, ...updates }, 'batch', {
        modelId: null,
        modelPath: defaults.batchModelPath,
      })
    );
  }

  Object.assign(
    updates,
    syncOnlineAsrProviderConfig({ ...config, ...updates }, VOLCENGINE_DOUBAO_PROVIDER_ID, {
      batchEndpoint: VOLCENGINE_DOUBAO_FLASH_BATCH_ENDPOINT,
      batchResourceId: VOLCENGINE_DOUBAO_FLASH_BATCH_RESOURCE_ID,
    })
  );

  return updates;
}
