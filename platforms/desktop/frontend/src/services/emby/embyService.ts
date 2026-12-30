import { recordSubtitleUpload } from '../../stores/mediaServerSubtitleStore';
import type { EmbyTaskContext } from '../../types/batchQueue';
import type {
  EmbyConnectionConfig,
  EmbyItemListResult,
  EmbyLibrary,
  EmbyLoginPayload,
  EmbyMediaItem,
  EmbyServerInfo,
  EmbyToolOverrides,
  SubtitleUploadPayload,
} from '../../types/emby';
import type { MediaSortOrder } from '../../types/mediaServer';
import type { TranscriptSegment } from '../../types/transcript';
import {
  buildMediaServerSubtitleUploadPlans,
  cleanSubtitleText,
  formatSrtTimestamp,
  generateBilingualSrt,
  generateOriginalSrt,
  generatePureTranslationSrt,
} from '../mediaServer/mediaServerService';
import { TauriCommand } from '../tauri/commands';
import { invokeTauri } from '../tauri/invoke';

export {
  cleanSubtitleText,
  formatSrtTimestamp,
  generateBilingualSrt,
  generateOriginalSrt,
  generatePureTranslationSrt,
};

export async function loginEmby(payload: EmbyLoginPayload): Promise<EmbyServerInfo> {
  return invokeTauri(TauriCommand.emby.login, { payload });
}

export async function testEmbyConnection(config: EmbyConnectionConfig): Promise<EmbyServerInfo> {
  return invokeTauri(TauriCommand.emby.testConnection, { config });
}

export async function saveEmbyConfig(config: EmbyConnectionConfig): Promise<void> {
  return invokeTauri(TauriCommand.emby.saveConfig, { config });
}

export async function getEmbyConfig(): Promise<EmbyConnectionConfig | null> {
  return invokeTauri(TauriCommand.emby.getConfig);
}

export async function saveEmbyProcessingSettings(settings: EmbyToolOverrides): Promise<void> {
  return invokeTauri(TauriCommand.emby.saveProcessingSettings, { settings });
}

export async function getEmbyProcessingSettings(): Promise<EmbyToolOverrides | null> {
  return invokeTauri(TauriCommand.emby.getProcessingSettings);
}

export async function getEmbyLibraries(): Promise<EmbyLibrary[]> {
  return invokeTauri(TauriCommand.emby.getLibraries);
}

export async function getEmbyItems(params: {
  parentId?: string;
  searchTerm?: string;
  sortOrder?: MediaSortOrder;
  startIndex: number;
  limit: number;
}): Promise<EmbyItemListResult> {
  return invokeTauri(TauriCommand.emby.getItems, {
    parentId: params.parentId,
    searchTerm: params.searchTerm,
    sortOrder: params.sortOrder,
    startIndex: params.startIndex,
    limit: params.limit,
  });
}

export async function getEmbyAdditionalParts(itemId: string): Promise<EmbyMediaItem[]> {
  return invokeTauri(TauriCommand.emby.getAdditionalParts, { itemId });
}

export async function downloadEmbyAudio(itemId: string, streamIndex?: number): Promise<string> {
  return invokeTauri(TauriCommand.emby.downloadAudio, {
    itemId,
    streamIndex,
  });
}
export async function uploadEmbySubtitle(
  payload: SubtitleUploadPayload,
  deleteExistingExternalIndex?: number,
  allowOverwrite?: boolean
): Promise<void> {
  await invokeTauri(TauriCommand.emby.uploadSubtitle, {
    payload,
    deleteExistingExternalIndex,
    ...(allowOverwrite !== undefined ? { allowOverwrite } : {}),
  });
  recordSubtitleUpload('default-emby', payload);
}

export async function syncEmbySubtitles(
  segments: TranscriptSegment[],
  embyContext: EmbyTaskContext,
  options?: { deleteExistingIndex?: number; allowOverwrite?: boolean }
): Promise<void> {
  const plans = buildMediaServerSubtitleUploadPlans(segments, embyContext, options);
  for (const plan of plans) {
    await uploadEmbySubtitle(plan.payload, plan.deleteExistingIndex, plan.allowOverwrite);
  }
}
