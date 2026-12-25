import { v4 as uuidv4 } from 'uuid';
import { getAutoSaveLifecycleHooks } from '../stores/autoSaveHooks';
import { getEffectiveConfigSnapshot } from '../stores/effectiveConfigStore';
import { useHistoryStore } from '../stores/historyStore';
import { setSegmentsForHistory } from '../stores/transcriptCoordinator';
import { useTranscriptSessionStore } from '../stores/transcriptSessionStore';
import { useTranscriptStore } from '../stores/transcriptStore';
import type { AppConfig } from '../types/config';
import type { ModelCatalogSnapshot } from '../types/modelCatalog';
import type { TranscriptSegment } from '../types/transcript';
import type { TranscriptSnapshotMetadata } from '../types/transcriptSnapshot';
import { logger } from '../utils/logger';
import { getScenarioLanguage } from '../utils/scenarioModels';
import { normalizeTranscriptSegments } from '../utils/transcriptTiming';
import { isAsrRequestConfigured, resolveAsrTranscriptionRequest } from './asrConfigService';
import { historyService, isHistoryItemRetranscribable } from './historyService';
import { modelService } from './modelService';
import { buildRetranscribeConfigOverride, type RetranscribeOptions } from './retranscribeConfig';
import { formatRetranscribeSnapshotLabel } from './snapshotMilestoneHelper';
import {
  captureTaskTarget,
  resolveLatestSegmentsForTarget,
  resolveTargetHistoryId,
  runWithDocumentLock,
} from './task/taskTarget';
import { cancelBatchTask } from './tauri/recognizer';
import { type TranscriptionService, transcriptionService } from './transcriptionService';

export class RetranscribeConflictError extends Error {
  constructor(
    public readonly historyId: string,
    message = 'Transcript changed while re-transcribing.'
  ) {
    super(message);
    this.name = 'RetranscribeConflictError';
  }
}

export class RetranscribeCancelledError extends Error {
  constructor(message = 'Re-transcription was cancelled.') {
    super(message);
    this.name = 'RetranscribeCancelledError';
  }
}

export class RetranscribeAudioMissingError extends Error {
  constructor(
    public readonly historyId: string,
    message = 'Audio file is no longer available.'
  ) {
    super(message);
    this.name = 'RetranscribeAudioMissingError';
  }
}

export type RetranscribeResult =
  | {
      status: 'committed';
      historyId: string;
      snapshot?: TranscriptSnapshotMetadata | null;
    }
  | {
      status: 'unchanged';
      historyId: string;
    };

export interface RetranscribeRecordOptions {
  onProgress?: (progress: number) => void;
  onInstanceId?: (instanceId: string) => void;
  sessionId?: string | null;
  historyId?: string | null;
  retranscribeOptions?: RetranscribeOptions;
  catalog?: ModelCatalogSnapshot | null;
  signal?: AbortSignal;
}

export interface RetranscribeServicePorts {
  getEffectiveConfigSnapshot: typeof getEffectiveConfigSnapshot;
  getTranscriptSessionStore: typeof useTranscriptSessionStore.getState;
  getHistoryStore: typeof useHistoryStore.getState;
  setSegmentsForHistory: typeof setSegmentsForHistory;
  historyService: typeof historyService;
  transcriptionService: TranscriptionService;
  cancelBatchTask: typeof cancelBatchTask;
  getModelCatalogSnapshot: () => Promise<ModelCatalogSnapshot | null>;
}

export class RetranscribeService {
  constructor(private readonly ports: RetranscribeServicePorts) {}

  async retranscribeCurrentRecord(
    onProgressOrOptions?: ((progress: number) => void) | RetranscribeRecordOptions
  ): Promise<RetranscribeResult> {
    const options: RetranscribeRecordOptions =
      typeof onProgressOrOptions === 'function'
        ? { onProgress: onProgressOrOptions }
        : (onProgressOrOptions ?? {});

    const sessionId = options.sessionId ?? null;
    const sessionSnapshot = sessionId
      ? useTranscriptStore.getState().sessions[sessionId]
      : undefined;
    const fallbackSession = this.ports.getTranscriptSessionStore();
    const initialHistoryId =
      options.historyId ??
      (sessionSnapshot ? sessionSnapshot.sourceHistoryId : fallbackSession.sourceHistoryId);

    const target = captureTaskTarget({
      sessionId,
      historyId: initialHistoryId,
    });

    const resolvedHistoryId = resolveTargetHistoryId(target);
    if (!resolvedHistoryId) {
      throw new Error('No saved history record found. Please ensure the recording is saved.');
    }

    return await runWithDocumentLock(target, { taskType: 'retranscribe' }, async () => {
      if (options.signal?.aborted) {
        throw new RetranscribeCancelledError();
      }

      const historyId = resolveTargetHistoryId(target);
      if (!historyId) {
        throw new Error('No saved history record found. Please ensure the recording is saved.');
      }

      const items = await this.ports.historyService.getAll();
      const item = items.find((i) => i.id === historyId);
      if (!item) {
        throw new Error('History item not found.');
      }
      if (!isHistoryItemRetranscribable(item)) {
        if (item.audioStatus === 'missing' || item.audioStatus === 'removed' || !item.audioPath) {
          throw new RetranscribeAudioMissingError(historyId);
        }
        throw new Error('Only completed recordings with retained audio can be re-transcribed.');
      }

      const audioAbsolutePath = await this.ports.historyService.getAudioAbsolutePath(item.id);
      if (!audioAbsolutePath) {
        this.ports.getHistoryStore().setItemAudioStatus?.(item.id, 'missing');
        throw new RetranscribeAudioMissingError(historyId);
      }

      const baseConfig = this.ports.getEffectiveConfigSnapshot();
      const chosen = options.retranscribeOptions;
      let catalog = options.catalog ?? null;
      if (!catalog && chosen?.modelSelectionKey) {
        try {
          catalog = await this.ports.getModelCatalogSnapshot();
        } catch {
          catalog = null;
        }
      }

      const effectiveConfig: AppConfig = chosen?.modelSelectionKey
        ? buildRetranscribeConfigOverride(baseConfig, chosen.modelSelectionKey, catalog)
        : baseConfig;

      const batchAsr = resolveAsrTranscriptionRequest(effectiveConfig, 'batch', {
        projectId: item.projectId ?? null,
      });
      if (!isAsrRequestConfigured(batchAsr)) {
        throw new Error('Batch ASR is not configured.');
      }

      const language = chosen?.language ?? getScenarioLanguage(effectiveConfig, 'batch');
      const enableItn = chosen?.enableItn ?? effectiveConfig.enableITN ?? false;
      const enableSpeakerDiarization = chosen?.enableSpeakerDiarization;

      const fallbackSegments =
        sessionSnapshot?.segments ??
        (fallbackSession.sourceHistoryId === historyId ? fallbackSession.segments : []);
      const baseSegments = await resolveLatestSegmentsForTarget(target, fallbackSegments);

      if (options.signal?.aborted) {
        throw new RetranscribeCancelledError();
      }

      let activeInstanceId: string | null = null;
      const handleAbort = () => {
        if (activeInstanceId) {
          void this.ports.cancelBatchTask(activeInstanceId).catch(() => {});
        }
      };
      options.signal?.addEventListener('abort', handleAbort, { once: true });

      let segments: TranscriptSegment[];
      try {
        segments = await this.ports.transcriptionService.transcribeFile(
          audioAbsolutePath,
          options.onProgress,
          undefined,
          language,
          undefined,
          effectiveConfig,
          (instanceId) => {
            activeInstanceId = instanceId;
            options.onInstanceId?.(instanceId);
            if (options.signal?.aborted) {
              void this.ports.cancelBatchTask(instanceId).catch(() => {});
            }
          },
          item.projectId ?? null,
          undefined,
          {
            enableItn,
            enableSpeakerDiarization,
          }
        );
      } catch (error) {
        if (options.signal?.aborted || error instanceof RetranscribeCancelledError) {
          throw new RetranscribeCancelledError();
        }
        throw error;
      } finally {
        options.signal?.removeEventListener('abort', handleAbort);
      }

      if (options.signal?.aborted) {
        throw new RetranscribeCancelledError();
      }

      if (!segments.some((segment) => segment.text.trim().length > 0)) {
        throw new Error('Re-transcription returned empty transcript.');
      }

      const editSessionId = uuidv4();
      const historyStore = this.ports.getHistoryStore();
      const snapshotLabel = formatRetranscribeSnapshotLabel(
        chosen?.modelSelectionKey,
        batchAsr,
        catalog
      );
      const commitResult =
        typeof historyStore.commitTranscriptEdit === 'function'
          ? snapshotLabel
            ? await historyStore.commitTranscriptEdit(
                historyId,
                editSessionId,
                baseSegments,
                segments,
                'retranscribe',
                snapshotLabel
              )
            : await historyStore.commitTranscriptEdit(
                historyId,
                editSessionId,
                baseSegments,
                segments,
                'retranscribe'
              )
          : snapshotLabel
            ? await this.ports.historyService.commitTranscriptEdit(
                historyId,
                editSessionId,
                baseSegments,
                segments,
                'retranscribe',
                snapshotLabel
              )
            : await this.ports.historyService.commitTranscriptEdit(
                historyId,
                editSessionId,
                baseSegments,
                segments,
                'retranscribe'
              );

      if (commitResult.status === 'conflict') {
        throw new RetranscribeConflictError(historyId);
      }

      if (commitResult.status === 'unchanged') {
        logger.info(`[RetranscribeService] Transcript unchanged for history item: ${historyId}`);
        return { status: 'unchanged', historyId };
      }

      const normalizedSegments = normalizeTranscriptSegments(segments).sort(
        (a, b) => a.start - b.start
      );
      this.ports.setSegmentsForHistory(historyId, normalizedSegments);
      getAutoSaveLifecycleHooks()?.rebaseline(historyId, normalizedSegments);
      for (const listener of historyStore.transcriptUpdateListeners ?? []) {
        listener(historyId, normalizedSegments);
      }

      logger.info(
        `[RetranscribeService] Successfully re-transcribed and saved history item: ${historyId}`
      );
      return {
        status: 'committed',
        historyId,
        snapshot: commitResult.snapshot,
      };
    });
  }
}

export function createRetranscribeService(ports: RetranscribeServicePorts): RetranscribeService {
  return new RetranscribeService(ports);
}

export const retranscribeService = createRetranscribeService({
  getEffectiveConfigSnapshot,
  getTranscriptSessionStore: useTranscriptSessionStore.getState,
  getHistoryStore: useHistoryStore.getState,
  setSegmentsForHistory,
  historyService,
  transcriptionService,
  cancelBatchTask,
  getModelCatalogSnapshot: () => modelService.getModelCatalogSnapshot(),
});
