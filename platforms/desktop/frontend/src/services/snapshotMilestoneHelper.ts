import { LANGUAGE_OPTIONS } from '../constants/languages';
import i18n from '../i18n';
import type { PolishCustomPreset } from '../types/config';
import type { ModelCatalogSnapshot } from '../types/modelCatalog';
import type { TranscriptSegment } from '../types/transcript';
import type {
  TranscriptSnapshotCreateOptions,
  TranscriptSnapshotReason,
} from '../types/transcriptSnapshot';
import { getLocalizedLanguageName } from '../utils/languageUtils';
import { resolvePolishPreset } from '../utils/polishPresets';
import { PRESET_MODELS_MAP } from './modelService';
import { getOnlineAsrProviderDefinition, isOnlineAsrProviderId } from './onlineAsrProviders';

const MAX_SNAPSHOT_LABEL_UTF16_UNITS = 120;

export function truncateSnapshotLabel(label: string | null | undefined): string | undefined {
  const trimmed = label?.trim();
  if (!trimmed) {
    return undefined;
  }
  if (trimmed.length <= MAX_SNAPSHOT_LABEL_UTF16_UNITS) {
    return trimmed;
  }
  let end = MAX_SNAPSHOT_LABEL_UTF16_UNITS;
  // Avoid splitting a UTF-16 surrogate pair.
  const lastCodeUnit = trimmed.charCodeAt(end - 1);
  if (lastCodeUnit >= 0xd800 && lastCodeUnit <= 0xdbff) {
    end -= 1;
  }
  const sliced = trimmed.slice(0, end).trimEnd();
  return sliced || undefined;
}

export function formatPolishSnapshotLabel(
  presetId: string | null | undefined,
  customPresets: PolishCustomPreset[] | null | undefined
): string | undefined {
  const preset = resolvePolishPreset(presetId, customPresets, i18n.t.bind(i18n));
  return truncateSnapshotLabel(preset.name);
}

export function formatTranslationSnapshotLabel(
  targetLanguage: string | null | undefined
): string | undefined {
  const code = targetLanguage?.trim();
  if (!code) {
    return undefined;
  }
  const localized = getLocalizedLanguageName(code, i18n.language || 'en');
  if (localized && localized !== code) {
    return truncateSnapshotLabel(localized);
  }
  const fallback = LANGUAGE_OPTIONS.find((option) => option.code === code)?.englishName;
  return truncateSnapshotLabel(fallback || code);
}

function formatOnlineProviderLabel(
  providerId: string,
  subModelId?: string | null
): string | undefined {
  if (!isOnlineAsrProviderId(providerId)) {
    return undefined;
  }
  const definition = getOnlineAsrProviderDefinition(providerId);
  if (!definition) {
    return undefined;
  }
  const providerName = i18n.t(definition.titleKey, { defaultValue: definition.id });
  const normalizedSubModel = subModelId?.trim();
  if (normalizedSubModel) {
    const modelName =
      definition.models.find((model) => model.id === normalizedSubModel)?.name ||
      normalizedSubModel;
    return `${providerName} · ${modelName}`;
  }
  return providerName;
}

export function formatRetranscribeSnapshotLabel(
  modelSelectionKey: string | null | undefined,
  batchAsr: {
    engine?: string;
    modelId?: string | null;
    providerId?: string | null;
  },
  catalog: ModelCatalogSnapshot | null | undefined
): string | undefined {
  const key = modelSelectionKey?.trim();
  if (key) {
    if (key.includes('::')) {
      const [providerId, subModelId] = key.split('::');
      const onlineLabel = formatOnlineProviderLabel(providerId, subModelId);
      if (onlineLabel) {
        return truncateSnapshotLabel(onlineLabel);
      }
    }
    const onlineLabel = formatOnlineProviderLabel(key);
    if (onlineLabel) {
      return truncateSnapshotLabel(onlineLabel);
    }
    const catalogMatch = catalog?.models?.find((model) => model.id === key)?.name;
    if (catalogMatch) {
      return truncateSnapshotLabel(catalogMatch);
    }
    const presetMatch = PRESET_MODELS_MAP.get(key)?.name;
    if (presetMatch) {
      return truncateSnapshotLabel(presetMatch);
    }
  }

  if (batchAsr.engine === 'online' && batchAsr.providerId) {
    const onlineLabel = formatOnlineProviderLabel(batchAsr.providerId, batchAsr.modelId);
    if (onlineLabel) {
      return truncateSnapshotLabel(onlineLabel);
    }
  }

  if (batchAsr.modelId) {
    const catalogMatch = catalog?.models?.find((model) => model.id === batchAsr.modelId)?.name;
    if (catalogMatch) {
      return truncateSnapshotLabel(catalogMatch);
    }
    const presetMatch = PRESET_MODELS_MAP.get(batchAsr.modelId)?.name;
    if (presetMatch) {
      return truncateSnapshotLabel(presetMatch);
    }
    return truncateSnapshotLabel(batchAsr.modelId);
  }

  return undefined;
}

function stripSegmentTranslations(segments: TranscriptSegment[]): TranscriptSegment[] {
  return segments.map((segment) =>
    segment.translation !== undefined || segment.draftTranslation !== undefined
      ? { ...segment, translation: undefined, draftTranslation: undefined }
      : segment
  );
}

function hasTextMutation(
  initialSegments: TranscriptSegment[],
  finalSegments: TranscriptSegment[]
): boolean {
  const initialById = new Map(initialSegments.map((segment) => [segment.id, segment]));
  for (let index = 0; index < finalSegments.length; index += 1) {
    const finalSeg = finalSegments[index];
    const initialSeg = initialById.get(finalSeg.id);
    if (initialSeg && initialSeg.text !== finalSeg.text) {
      return true;
    }
  }
  return false;
}

function hasAddedTranslation(
  initialSegments: TranscriptSegment[],
  finalSegments: TranscriptSegment[]
): boolean {
  const initialById = new Map(initialSegments.map((segment) => [segment.id, segment]));
  for (let index = 0; index < finalSegments.length; index += 1) {
    const finalSeg = finalSegments[index];
    const nextTranslation = finalSeg.translation?.trim() ?? '';
    if (!nextTranslation) {
      continue;
    }
    const initialSeg = initialById.get(finalSeg.id) ?? initialSegments[index];
    const prevTranslation = initialSeg?.translation?.trim() ?? '';
    if (nextTranslation !== prevTranslation) {
      return true;
    }
  }
  return false;
}

export interface RecordAutoPostProcessSnapshotsOptions {
  historyId: string;
  initialSegments: TranscriptSegment[];
  finalSegments: TranscriptSegment[];
  polishLabel?: string;
  translateLabel?: string;
  allowPolish?: boolean;
  allowTranslate?: boolean;
  createSnapshot: (
    historyId: string,
    reason: TranscriptSnapshotReason,
    segments: TranscriptSegment[],
    options?: TranscriptSnapshotCreateOptions
  ) => Promise<unknown>;
}

/**
 * Records post-action milestone snapshots after streaming / automatic post-processing settles:
 * - Polish only -> 1 `polish` snapshot (total 2 with `initial`)
 * - Translate only -> 1 `translate` snapshot (total 2 with `initial`)
 * - Both polish and translate -> `polish` (without translations) + `translate` (total 3 with `initial`)
 */
export async function recordAutoPostProcessSnapshots(
  options: RecordAutoPostProcessSnapshotsOptions
): Promise<void> {
  const {
    historyId,
    initialSegments,
    finalSegments,
    polishLabel,
    translateLabel,
    allowPolish = true,
    allowTranslate = true,
    createSnapshot,
  } = options;
  if (!historyId || finalSegments.length === 0) {
    return;
  }

  const didPolish = allowPolish && hasTextMutation(initialSegments, finalSegments);
  const didTranslate = allowTranslate && hasAddedTranslation(initialSegments, finalSegments);
  const safePolishLabel = truncateSnapshotLabel(polishLabel);
  const safeTranslateLabel = truncateSnapshotLabel(translateLabel);

  if (didPolish) {
    const polishSegments = didTranslate ? stripSegmentTranslations(finalSegments) : finalSegments;
    await createSnapshot(
      historyId,
      'polish',
      polishSegments,
      safePolishLabel ? { label: safePolishLabel } : undefined
    );
  }

  if (didTranslate) {
    await createSnapshot(
      historyId,
      'translate',
      finalSegments,
      safeTranslateLabel ? { label: safeTranslateLabel } : undefined
    );
  }
}
