import type { HistoryAudioJob, HistoryImportedAudio } from '../../bindings';
import { useHistoryStore } from '../../stores/historyStore';
import { useMediaServerHistoryStore } from '../../stores/mediaServerHistoryStore';
import { useProjectStore } from '../../stores/projectStore';
import { useTaskLedgerStore } from '../../stores/taskLedgerStore';
import type { StreamInputOptions } from '../../types/asr';
import type { BatchQueueItem, BatchQueueItemStatus } from '../../types/batchQueue';
import type { AppConfig, TextReplacementRuleSet } from '../../types/config';
import type { HistoryItem } from '../../types/history';
import type { RecoveryItemStage } from '../../types/recovery';
import type { TranscriptSegment } from '../../types/transcript';
import { extractErrorMessage } from '../../utils/errorUtils';
import type { ExportFormat } from '../../utils/exportFormats';
import { logger } from '../../utils/logger';
import { getScenarioLanguage } from '../../utils/scenarioModels';
import { performSegmentSplit } from '../../utils/segmentUtils';
import { compileTextReplacements } from '../../utils/textProcessing';
import { normalizeTranscriptSegments } from '../../utils/transcriptTiming';
import { resolveEffectivePipelineReplacementSets } from '../../utils/yamlDictionaryParser';
import { asrConfigService } from '../asrConfigService';
import { exportService } from '../exportService';
import { historyService } from '../historyService';
import { getFeatureLlmConfig, isFeatureLlmConfigComplete } from '../llm/configUtils';
import {
  downloadMediaServerAudio,
  resolveMediaServerAudioSource,
  syncMediaServerSubtitles,
} from '../mediaServer/mediaServerService';
import { pipelineExecutionEngine } from '../pipeline/pipelineExecutionEngine';
import { StreamingPostProcessingScheduler } from '../pipeline/streamingPostProcessingScheduler';
import { polishService } from '../polishService';
import { resolveItemPipeline } from '../projectPipeline';
import {
  formatPolishSnapshotLabel,
  formatTranslationSnapshotLabel,
  recordAutoPostProcessSnapshots,
} from '../snapshotMilestoneHelper';
import { speakerService } from '../speakerService';
import { summaryService } from '../summaryService';
import { buildLocalNmtPostProcessReplacements } from '../task/taskTarget';
import { remove } from '../tauri/platform/fs';
import { transcriptionService } from '../transcriptionService';
import { translationService } from '../translationService';
import { BatchStageProgressTracker } from './batchProgressTracker';
import { registerBatchTranslation } from './batchTranslationRuntime';

export interface BatchItemProcessorCallbacks {
  updateStatus: (
    status: BatchQueueItemStatus,
    progress?: number,
    lastKnownStage?: RecoveryItemStage
  ) => void;
  updateSegments: (segments: TranscriptSegment[]) => void;
  onHistorySaved: (historyItem: HistoryItem) => void | Promise<void>;
  onExportComplete: (exportPath: string) => void;
  isActiveItem: () => boolean;
  isCancelRequested: () => boolean;
  updateFilePath?: (filePath: string) => void;
  updateAudioSaveError?: (error?: string) => void;
  /** Called as soon as the batch `instanceId` is known, so the store can persist it for cancellation. */
  onInstanceIdAssigned: (instanceId: string | null) => void;
}

export interface ProcessBatchItemOptions {
  item: BatchQueueItem;
  config: AppConfig;
  callbacks: BatchItemProcessorCallbacks;
}

export interface BatchItemProcessorPorts {
  transcriptionService: typeof transcriptionService;
  historyService: typeof historyService;
  polishService: typeof polishService;
  translationService: typeof translationService;
  summaryService: typeof summaryService;
  exportTranscriptToDirectory: typeof exportService.exportTranscriptToDirectory;
  asrConfigService: typeof asrConfigService;
  useHistoryStore: typeof useHistoryStore;
  useProjectStore?: typeof useProjectStore;
  pipelineExecutionEngine?: typeof pipelineExecutionEngine;
  subscribeToTasks?: (listener: () => void) => () => void;
  downloadMediaServerAudio?: typeof downloadMediaServerAudio;
  resolveMediaServerAudioSource?: typeof resolveMediaServerAudioSource;
  syncMediaServerSubtitles?: typeof syncMediaServerSubtitles;
  sleep?: (ms: number) => Promise<void>;
}

const OUTER_302_REFRESH_DELAYS_MS = [5_000, 15_000, 30_000] as const;
const OUTER_RESUME_OVERLAP_SECONDS = 1.0;

/** Extracts the `[resume_at_s=123.456]` cursor embedded in `STREAM_TRUNCATED` backend errors. */
export function parseStreamResumeSeconds(error: unknown): number | null {
  const message = extractErrorMessage(error);
  const match = message.match(/\[resume_at_s=(\d+(?:\.\d+)?)\]/);
  if (!match) return null;
  const parsed = Number(match[1]);
  return Number.isFinite(parsed) && parsed >= 0 ? parsed : null;
}

function isStreamTruncatedError(error: unknown): boolean {
  const message = extractErrorMessage(error);
  return (
    message.includes('STREAM_TRUNCATED') ||
    message.includes('[resume_at_s=') ||
    (typeof error === 'object' &&
      error !== null &&
      'code' in error &&
      (error as { code?: unknown }).code === 'STREAM_TRUNCATED')
  );
}

function normalizeResumeOverlapText(text: string): string {
  return text
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, '')
    .trim();
}

// Mirror Sherpa's internal seek overlap handling for retries with a new URL.
function resumedPrefixCut(previous: string, next: string): number | undefined {
  const tail = [...previous.matchAll(/[\p{L}\p{N}]/gu)].slice(-64);
  const head = [...next.matchAll(/[\p{L}\p{N}]/gu)].slice(0, 65);
  const insideWord = (text: string, index: number) => {
    const cjk = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]/u;
    const pair = text.slice(index - 1, index + 1);
    return /^[\p{L}\p{N}]{2}$/u.test(pair) && !cjk.test(pair);
  };
  for (let n = Math.min(tail.length, head.length - 1); n >= 2; n--) {
    const cut = head[n].index;
    if (insideWord(previous, tail[tail.length - n].index) || insideWord(next, cut)) continue;
    if (tail.slice(-n).every((m, i) => m[0].toLowerCase() === head[i][0].toLowerCase())) return cut;
  }
}

function trimResumedPrefix(
  segment: TranscriptSegment,
  cut: number,
  start: number
): TranscriptSegment {
  const { segmentRight } = performSegmentSplit(
    segment,
    cut,
    segment.text,
    segment.text.slice(0, cut),
    segment.text.slice(cut),
    segment.id
  );
  segmentRight.start = start;
  if (segmentRight.timing?.level === 'segment') segmentRight.timing = undefined;
  if ((segmentRight.timestamps?.[0] ?? start) < start) {
    segmentRight.tokens = undefined;
    segmentRight.timestamps = undefined;
    segmentRight.durations = undefined;
  }
  return normalizeTranscriptSegments([segmentRight])[0];
}

function findResumeOverlapAction(
  existingSegments: TranscriptSegment[],
  candidate: TranscriptSegment
):
  | { kind: 'keep' }
  | { kind: 'skip' }
  | { kind: 'replace'; index: number }
  | { kind: 'trim'; segment: TranscriptSegment } {
  let curNorm: string | undefined;
  const startIdx = Math.max(0, existingSegments.length - 10);
  for (let i = existingSegments.length - 1; i >= startIdx; i -= 1) {
    const prev = existingSegments[i];
    if (!prev || candidate.start >= prev.end - 0.15 || candidate.end <= prev.start) {
      continue;
    }
    if (candidate.end <= prev.end + 0.5) {
      curNorm ??= normalizeResumeOverlapText(candidate.text);
      if (!curNorm) return { kind: 'keep' };
      const prevNorm = normalizeResumeOverlapText(prev.text);
      if (prevNorm) {
        if (prevNorm === curNorm || prevNorm.endsWith(curNorm)) {
          return { kind: 'skip' };
        }
        if (curNorm.endsWith(prevNorm) && curNorm.length > prevNorm.length) {
          return { kind: 'replace', index: i };
        }
      }
    }
    if (candidate.end > prev.end && candidate.start >= prev.start - 0.15) {
      const cut = resumedPrefixCut(prev.text, candidate.text);
      if (cut !== undefined)
        return { kind: 'trim', segment: trimResumedPrefix(candidate, cut, prev.end) };
    }
  }
  return { kind: 'keep' };
}

/**
 * Merges newly resumed segments onto previously accumulated segments, removing duplicate
 * overlap segments across a trailing sliding window around the seek-resume stitch boundary
 * and guaranteeing chronological `(start, end)` ordering.
 */
export function mergeResumedSegments(
  previous: TranscriptSegment[],
  resumed: TranscriptSegment[]
): TranscriptSegment[] {
  if (previous.length === 0) return resumed;
  if (resumed.length === 0) return previous;

  const merged = [...previous];
  const seenIds = new Set(previous.map((segment) => segment.id));
  for (const seg of resumed) {
    if (seenIds.has(seg.id)) {
      continue;
    }
    // Only the previous leg can contain replayed audio.
    const action = findResumeOverlapAction(previous, seg);
    if (action.kind === 'skip') {
      continue;
    }
    if (action.kind === 'replace') {
      const replaced = merged[action.index];
      if (replaced) {
        seenIds.delete(replaced.id);
      }
      merged[action.index] = seg;
      seenIds.add(seg.id);
      continue;
    }
    seenIds.add(seg.id);
    merged.push(action.kind === 'trim' ? action.segment : seg);
  }
  merged.sort((left, right) => left.start - right.start || left.end - right.end);
  return merged;
}

async function sleepCancellable(
  ms: number,
  isCancelRequested: () => boolean,
  sleepFn?: (delayMs: number) => Promise<void>
): Promise<boolean> {
  if (isCancelRequested()) return false;
  if (sleepFn) {
    await sleepFn(ms);
    return !isCancelRequested();
  }
  const deadline = Date.now() + ms;
  while (Date.now() < deadline) {
    if (isCancelRequested()) return false;
    const step = Math.min(200, Math.max(10, deadline - Date.now()));
    await new Promise<void>((resolve) => setTimeout(resolve, step));
  }
  return !isCancelRequested();
}

function resolveEffectiveReplacementSets(
  config: AppConfig,
  pipeline: { replacementSetIds?: string[]; customTerms?: string[] },
  projectId?: string | null
): TextReplacementRuleSet[] {
  return resolveEffectivePipelineReplacementSets(
    config.dictionaryContent,
    config.textReplacementSets,
    pipeline,
    projectId,
    'asr'
  );
}

export class BatchItemProcessor {
  constructor(private readonly ports: BatchItemProcessorPorts) {}

  processBatchQueueItem = async ({
    item,
    config,
    callbacks,
  }: ProcessBatchItemOptions): Promise<void> => {
    if (
      item.projectId &&
      !this.ports.useProjectStore?.getState?.().getProjectById(item.projectId)
    ) {
      item.projectId = null;
      item.pipelineSnapshot = undefined;
    }
    const language = getScenarioLanguage(config, 'batch');
    let pipeline =
      item.pipelineSnapshot ??
      resolveItemPipeline(
        item.projectId,
        this.ports.useProjectStore?.getState?.().projects ?? [],
        config
      );
    const sourceMediaContext = item.mediaServerContext ?? item.embyContext;
    let mediaContext = sourceMediaContext ? { ...sourceMediaContext } : undefined;
    const diagnosticContext = {
      taskId: item.id,
      serverId: mediaContext?.serverId,
      serverType: mediaContext?.serverType,
      itemId: mediaContext?.itemId,
      audioStreamIndex: mediaContext?.audioStreamIndex,
      expectedDurationSeconds: mediaContext?.expectedDurationSeconds,
    };
    const startedAt = Date.now();
    logger.info('[BatchQueue] task_start', {
      ...diagnosticContext,
      inputKind: item.streamUrl ? 'network' : item.filePath ? 'file' : 'media_download',
      uploadRetry: item.errorStage === 'upload',
    });
    if (mediaContext && item.errorStage === 'upload' && item.segments && item.segments.length > 0) {
      this.throwIfCancelRequested(callbacks);
      callbacks.updateStatus('processing', 95);
      callbacks.updateSegments(item.segments);
      const syncStartedAt = Date.now();
      try {
        logger.info('[BatchQueue] subtitle_sync_start', {
          ...diagnosticContext,
          ...this.transcriptDiagnostics(item.segments),
          retry: true,
        });
        const targetLanguage =
          mediaContext.targetLanguage ||
          pipeline.targetLanguage ||
          config.translationLanguage ||
          'zh-CN';
        const syncFn = this.ports.syncMediaServerSubtitles ?? syncMediaServerSubtitles;
        await syncFn(
          item.segments,
          { ...mediaContext, targetLanguage, existingExternalSubtitleIndex: undefined },
          { deleteExistingIndex: undefined }
        );
        item.errorStage = undefined;
        logger.info('[BatchQueue] subtitle_sync_complete', {
          ...diagnosticContext,
          elapsedMs: Date.now() - syncStartedAt,
        });
        logger.info('[BatchQueue] task_complete', {
          ...diagnosticContext,
          ...this.transcriptDiagnostics(item.segments),
          elapsedMs: Date.now() - startedAt,
        });
        return;
      } catch (uploadError) {
        item.errorStage = 'upload';
        const cancelled = callbacks.isCancelRequested();
        const logTaskFailed = cancelled ? logger.warn : logger.error;
        logTaskFailed('[BatchQueue] task_failed', {
          ...diagnosticContext,
          stage: 'upload',
          cancelled,
          error: uploadError,
          ...this.transcriptDiagnostics(item.segments),
          elapsedMs: Date.now() - startedAt,
        });
        throw uploadError;
      }
    }

    const hotwordsOverride = this.ports.asrConfigService.buildHotwordsWithPipeline?.(
      config,
      pipeline,
      item.projectId
    );
    const batchAsr = this.ports.asrConfigService.resolveAsrTranscriptionRequest(
      config,
      'batch',
      hotwordsOverride ? { hotwords: hotwordsOverride } : {}
    );

    if (!this.ports.asrConfigService.isAsrRequestConfigured(batchAsr)) {
      logger.warn('[BatchQueue] task_failed', {
        ...diagnosticContext,
        stage: 'configuration',
        reason: 'asr_not_configured',
      });
      throw new Error('Batch ASR is not configured.');
    }

    callbacks.updateStatus('processing', 0, 'transcribing');

    let currentSegments: TranscriptSegment[] = [];
    const segmentBuffer = new Map<string, TranscriptSegment>();
    const rawSegmentsById = new Map<string, TranscriptSegment>();
    let lastUpdateTime = 0;
    let audioJob: HistoryAudioJob | undefined;
    let retainAudio = false;
    const updateAudioSaveError = (error?: string): void => {
      item.audioSaveError = error;
      callbacks.updateAudioSaveError?.(error);
    };
    let downloadedEmbyPath: string | undefined;
    let directStreamOverride: {
      url: string;
      streamInputOptions?: StreamInputOptions;
      allowAudioFallback: boolean;
      redirected: boolean;
    } | null = null;
    const priorSegments = item.historyId && item.segments.length ? item.segments : null;
    let protectPriorHistory = Boolean(priorSegments);
    let savedHistoryId: string | null = item.historyId || null;
    let milestonesRecorded = false;
    let cancelLatched = false;
    const isCancelRequested = (): boolean => {
      if (callbacks.isCancelRequested()) {
        cancelLatched = true;
      }
      return cancelLatched;
    };
    const latchedCallbacks: BatchItemProcessorCallbacks = {
      ...callbacks,
      isCancelRequested,
    };

    if (mediaContext && item.historyId) {
      useMediaServerHistoryStore.getState().setContext(item.historyId, mediaContext);
    }

    // At most one write in flight and one pending. A slow disk must not retain a full
    // transcript for every model chunk; the pending write takes the latest snapshot.
    let historyCommit: Promise<void> = Promise.resolve();
    let commitQueued = false;
    let importedSnapshot: TranscriptSegment[] | undefined;
    const persistHistorySnapshot = (): Promise<void> => {
      const historyId = savedHistoryId;
      if (!historyId) return Promise.resolve();
      if (commitQueued) return historyCommit;
      commitQueued = true;
      const commit = historyCommit
        .catch(() => {})
        .then(async () => {
          commitQueued = false;
          const snapshot = currentSegments;
          const historyStore = this.ports.useHistoryStore.getState();
          if (snapshot === importedSnapshot && historyStore.publishSystemTranscript) {
            importedSnapshot = undefined;
            historyStore.publishSystemTranscript(historyId, snapshot);
          } else if (typeof historyStore.commitSystemTranscriptUpdate === 'function') {
            await historyStore.commitSystemTranscriptUpdate(historyId, snapshot);
          } else {
            await historyStore.updateTranscript(historyId, snapshot);
          }
        });
      historyCommit = commit;
      return commit;
    };

    const ensureHistorySaved = async (initialSegments?: TranscriptSegment[]): Promise<void> => {
      if (savedHistoryId || currentSegments.length === 0) {
        return;
      }

      const savedSegments = currentSegments;
      const duration = this.calculateDuration(savedSegments);
      const isStream =
        !downloadedEmbyPath &&
        (Boolean(directStreamOverride) ||
          item.sourceType === 'url_stream' ||
          /^(https?|rtmp|rtsp):\/\//i.test(item.streamUrl || item.filePath));
      const isEmbyItem = Boolean(mediaContext || downloadedEmbyPath);
      const audio: HistoryImportedAudio = !retainAudio
        ? { mode: 'textOnly' }
        : audioJob
          ? { mode: 'managed', token: audioJob.token }
          : { mode: 'missing' };
      const inputSource = downloadedEmbyPath || item.streamUrl || item.filePath;
      const hasDistinctInitialSegments =
        initialSegments &&
        initialSegments.length > 0 &&
        (initialSegments.length !== currentSegments.length ||
          initialSegments.some(
            (seg, index) =>
              seg.id !== currentSegments[index]?.id ||
              seg.text !== currentSegments[index]?.text ||
              seg.translation !== currentSegments[index]?.translation ||
              seg.draftTranslation !== currentSegments[index]?.draftTranslation
          ));
      const saveHistory = async (audioMode: HistoryImportedAudio) => {
        if (typeof this.ports.historyService.saveImportedFileToProject === 'function') {
          return hasDistinctInitialSegments
            ? await this.ports.historyService.saveImportedFileToProject(
                inputSource,
                savedSegments,
                duration,
                undefined,
                item.projectId,
                item.id,
                audioMode,
                initialSegments
              )
            : await this.ports.historyService.saveImportedFileToProject(
                inputSource,
                savedSegments,
                duration,
                undefined,
                item.projectId,
                item.id,
                audioMode
              );
        }
        return hasDistinctInitialSegments
          ? await this.ports.historyService.saveImportedFile(
              inputSource,
              savedSegments,
              duration,
              undefined,
              item.projectId,
              item.id,
              audioMode,
              initialSegments
            )
          : await this.ports.historyService.saveImportedFile(
              inputSource,
              savedSegments,
              duration,
              undefined,
              item.projectId,
              item.id,
              audioMode
            );
      };
      let historyItem: HistoryItem | null;
      try {
        historyItem = await saveHistory(audio);
      } catch (error) {
        if (audio.mode !== 'managed') throw error;
        updateAudioSaveError(extractErrorMessage(error));
        historyItem = await saveHistory({ mode: 'missing' });
      }

      if (!historyItem) {
        return;
      }

      if (retainAudio && historyItem.audioStatus === 'missing') {
        updateAudioSaveError(item.audioSaveError || 'Processed audio is missing or incomplete');
        logger.error('[BatchQueue] Processed audio save failed', item.audioSaveError);
      }
      savedHistoryId = historyItem.id;
      importedSnapshot = savedSegments;
      const nextTitle =
        (isStream || isEmbyItem) && item.filename && item.filename !== historyItem.title
          ? item.filename
          : undefined;
      const mediaServerIcon = mediaContext
        ? mediaContext.serverType === 'jellyfin'
          ? 'system:jellyfin'
          : 'system:emby'
        : undefined;
      if (nextTitle || mediaServerIcon) {
        let metaPersisted = true;
        if (typeof this.ports.useHistoryStore?.getState?.().updateItemMeta === 'function') {
          try {
            await this.ports.useHistoryStore.getState().updateItemMeta(historyItem.id, {
              ...(nextTitle ? { title: nextTitle } : {}),
              ...(mediaServerIcon ? { icon: mediaServerIcon } : {}),
            });
          } catch (metaErr) {
            metaPersisted = false;
            logger.warn('[BatchQueue] Failed to update stream history meta:', metaErr);
          }
        }
        if (metaPersisted) {
          if (nextTitle) {
            historyItem.title = nextTitle;
          }
          if (mediaServerIcon) {
            historyItem.icon = mediaServerIcon;
          }
        }
      }

      if (mediaContext && savedHistoryId) {
        useMediaServerHistoryStore.getState().setContext(savedHistoryId, mediaContext);
      }

      this.ports.useHistoryStore.getState().addItem(historyItem);
      await callbacks.onHistorySaved(historyItem);
    };
    const segmentIndex = new Map<string, number>();
    const publishSegments = (segments: TranscriptSegment[]): void => {
      currentSegments = segments;
      callbacks.updateSegments(segments);
    };
    const setCurrentSegments = (segments: TranscriptSegment[]): void => {
      segmentIndex.clear();
      segments.forEach((segment, index) => {
        segmentIndex.set(segment.id, index);
      });
      publishSegments(segments);
    };

    const flushSegmentBuffer = (updates?: string[]): void => {
      if (!updates?.length && segmentBuffer.size === 0) return;
      const segments = currentSegments.slice();
      let needsSort = false;
      for (const segment of segmentBuffer.values()) {
        const next = scheduler.apply(segment);
        const index = segmentIndex.get(segment.id);
        if (index === undefined) {
          if (segments.length && segments[segments.length - 1].start > next.start) needsSort = true;
          segmentIndex.set(segment.id, segments.length);
          segments.push(next);
        } else {
          if (segments[index].start !== next.start) needsSort = true;
          segments[index] = next;
        }
      }
      for (const id of updates ?? []) {
        const index = segmentIndex.get(id);
        if (index !== undefined && !segmentBuffer.has(id))
          segments[index] = scheduler.apply(segments[index]);
      }
      segmentBuffer.clear();
      if (needsSort) setCurrentSegments(segments.sort((left, right) => left.start - right.start));
      else publishSegments(segments);
    };

    let resolvedTargetLanguage =
      mediaContext?.targetLanguage ||
      pipeline.targetLanguage ||
      config.translationLanguage ||
      'zh-CN';
    let sourceLanguage =
      mediaContext?.sourceLanguage ||
      config.realtimeTranslationSourceLanguage ||
      (language === 'auto' ? 'auto' : language);

    const effectiveReplacementSets = resolveEffectiveReplacementSets(
      config,
      pipeline,
      item.projectId
    );

    const replaceText = compileTextReplacements(effectiveReplacementSets);
    const scheduler = new StreamingPostProcessingScheduler({
      config: { ...config, polishPresetId: pipeline.polishPresetId || config.polishPresetId },
      polish:
        pipeline.autoPolish && isFeatureLlmConfigComplete(config, 'polish')
          ? this.ports.polishService
          : undefined,
      frequency: pipeline.autoPolishFrequency,
      translation: {
        enabled: Boolean(pipeline.autoTranslate || mediaContext),
        targetLanguage: resolvedTargetLanguage,
        sourceLanguage: sourceLanguage === 'auto' ? undefined : sourceLanguage,
      },
      postProcessReplacements:
        getFeatureLlmConfig(config, 'translation')?.strategy === 'local_nmt'
          ? buildLocalNmtPostProcessReplacements(pipeline)
          : undefined,
      onUpdated: (ids) => {
        flushSegmentBuffer(ids);
        // On retry of an item that already had a saved non-empty transcript, avoid overwriting
        // the prior saved transcript with partial streaming segments before ASR finishes.
        if (protectPriorHistory) {
          return;
        }
        void persistHistorySnapshot().catch((error) =>
          logger.warn('[BatchQueue] Preview save failed:', error)
        );
      },
      onError: (error) => logger.warn('[BatchQueue] Streaming post-processing failed:', error),
      isCancelRequested,
      translationService: this.ports.translationService,
    });
    const buildProgressStageConfig = (withDownload: boolean) => ({
      download: withDownload,
      polishing: Boolean(pipeline.autoPolish && isFeatureLlmConfigComplete(config, 'polish')),
      translating: Boolean(
        (pipeline.autoTranslate || mediaContext) &&
          isFeatureLlmConfigComplete(config, 'translation')
      ),
      summarizing: Boolean(pipeline.autoSummary && isFeatureLlmConfigComplete(config, 'summary')),
      exporting: Boolean(
        (pipeline.autoExport || Boolean(item.exportConfig)) &&
          (item.exportConfig?.directory || pipeline.exportDirectory)
      ),
      uploading: Boolean(mediaContext),
    });
    const progressTracker = new BatchStageProgressTracker(
      buildProgressStageConfig(Boolean(mediaContext && !item.filePath?.trim()))
    );

    const unsubscribe = this.ports.subscribeToTasks?.(() => {
      if (callbacks.isCancelRequested()) scheduler.cancel();
    });
    let transcribing = true;
    const unregisterTranslation = registerBatchTranslation(item.id, (target, source, start) => {
      if (callbacks.isCancelRequested()) return true;
      if (!transcribing) return false;
      const nextSource = source ?? 'auto';
      const pairChanged = target !== resolvedTargetLanguage || nextSource !== sourceLanguage;
      resolvedTargetLanguage = target;
      sourceLanguage = nextSource;
      if (mediaContext) {
        mediaContext = {
          ...mediaContext,
          targetLanguage: target,
          sourceLanguage: nextSource === 'auto' ? undefined : nextSource,
        };
        if (savedHistoryId) {
          useMediaServerHistoryStore.getState().setContext(savedHistoryId, mediaContext);
        }
      }
      pipeline = {
        ...pipeline,
        targetLanguage: target,
        autoTranslate: start || pipeline.autoTranslate,
      };
      if (pipeline.autoTranslate || mediaContext) {
        progressTracker.enableStage('translating');
      }
      if (pairChanged) flushSegmentBuffer();
      scheduler.updateTranslation({
        enabled: Boolean(pipeline.autoTranslate || mediaContext),
        targetLanguage: target,
        sourceLanguage: nextSource === 'auto' ? undefined : nextSource,
      });
      return true;
    });

    item.errorStage = undefined;
    try {
      this.ports.transcriptionService.setEnableITN(config.enableITN ?? false);

      const expectedDurationSeconds =
        typeof mediaContext?.expectedDurationSeconds === 'number' &&
        Number.isFinite(mediaContext.expectedDurationSeconds) &&
        mediaContext.expectedDurationSeconds > 0
          ? mediaContext.expectedDurationSeconds
          : undefined;
      const downloadFn = this.ports.downloadMediaServerAudio ?? downloadMediaServerAudio;
      const resolveFn =
        this.ports.resolveMediaServerAudioSource ??
        (this.ports.downloadMediaServerAudio ? undefined : resolveMediaServerAudioSource);
      const needsFileProcessing =
        batchAsr.engine === 'local' &&
        batchAsr.localEngine !== 'llama-cpp' &&
        Boolean(
          (config.batchSpeakerDiarizationEnabled && speakerService.isConfigured(config, 'batch')) ||
            batchAsr.speakerProcessing ||
            batchAsr.alignmentModel
        );
      const invokeResolveAudioSource = async (
        purpose: 'initial' | 'refreshDirect' | 'fallbackAudio' = 'initial'
      ) => {
        if (!resolveFn || !mediaContext) {
          throw new Error('Media server audio source resolver unavailable');
        }
        this.throwIfCancelRequested(latchedCallbacks);
        const resolveInstanceId = `media-resolve-${crypto.randomUUID()}`;
        callbacks.onInstanceIdAssigned(resolveInstanceId);
        try {
          const resolved = await resolveFn({
            serverId: mediaContext.serverId,
            itemId: mediaContext.itemId,
            streamIndex: mediaContext.audioStreamIndex,
            mediaSourceId: mediaContext.mediaSourceId,
            container: mediaContext.container,
            ffmpegEnabled: config.ffmpegEnabled ?? false,
            ffmpegPath: config.ffmpegPath || undefined,
            forOnlineAsr: batchAsr.engine === 'online',
            expectedDurationSeconds,
            needsFileProcessing,
            purpose,
            instanceId: resolveInstanceId,
          });
          if (isCancelRequested()) {
            if (resolved.kind === 'audioFile' && resolved.path) {
              await this.removeTempFile(resolved.path);
            }
            throw new Error('Task cancelled.');
          }
          return resolved;
        } finally {
          callbacks.onInstanceIdAssigned(null);
        }
      };
      if (mediaContext && !downloadedEmbyPath && !item.filePath?.trim()) {
        callbacks.updateStatus('processing', 0);
        logger.info('[BatchQueue] audio_download_start', diagnosticContext);
        try {
          if (resolveFn) {
            const resolved = await invokeResolveAudioSource();
            if (resolved.kind === 'audioFile') {
              downloadedEmbyPath = resolved.path;
              logger.info('[BatchQueue] audio_download_complete', {
                ...diagnosticContext,
                sourceMode: resolved.sourceMode,
                fallbackReason: resolved.fallbackReason,
                downloadFile: resolved.path.split(/[/\\]/).pop(),
              });
              item.filePath = resolved.path;
              callbacks.updateFilePath?.(resolved.path);
              callbacks.updateStatus('processing', progressTracker.completeStage('download'));
            } else {
              progressTracker.resetForRetry(buildProgressStageConfig(false));
              directStreamOverride = {
                url: resolved.url,
                streamInputOptions: {
                  audioStreamIndex: resolved.audioStreamOrdinal ?? null,
                  userAgent: resolved.userAgent,
                  ...(expectedDurationSeconds !== undefined ? { expectedDurationSeconds } : {}),
                },
                allowAudioFallback: resolved.allowAudioFallback,
                redirected: resolved.redirected,
              };
              logger.info('[BatchQueue] media_direct_stream_selected', {
                ...diagnosticContext,
                redirected: resolved.redirected,
                audioStreamOrdinal: resolved.audioStreamOrdinal,
                allowAudioFallback: resolved.allowAudioFallback,
              });
            }
          } else {
            const downloadedPath = await downloadFn(
              mediaContext.itemId,
              mediaContext.audioStreamIndex,
              mediaContext.serverId
            );
            downloadedEmbyPath = downloadedPath;
            logger.info('[BatchQueue] audio_download_complete', {
              ...diagnosticContext,
              downloadFile: downloadedPath.split(/[/\\]/).pop(),
            });
            item.filePath = downloadedPath;
            callbacks.updateFilePath?.(downloadedPath);
            callbacks.updateStatus('processing', progressTracker.completeStage('download'));
          }
        } catch (downloadErr) {
          if (resolveFn) {
            throw downloadErr;
          }
          if (item.streamUrl) {
            const audioTrackSelectionMayBeIgnored =
              typeof mediaContext.audioStreamIndex === 'number' &&
              mediaContext.audioStreamIndex > 0 &&
              /[?&]Static=true(?:&|$)/i.test(item.streamUrl);
            logger.warn('[BatchQueue] audio_download_failed_fallback_to_stream', {
              ...diagnosticContext,
              streamUrl: item.streamUrl,
              audioTrackSelectionMayBeIgnored,
              error: downloadErr,
            });
          } else {
            throw downloadErr;
          }
        }
      }

      const isStream =
        !downloadedEmbyPath &&
        (Boolean(directStreamOverride) ||
          item.sourceType === 'url_stream' ||
          /^(https?|rtmp|rtsp):\/\//i.test(item.streamUrl || item.filePath));
      retainAudio = !isStream || Boolean(item.retainAudio);
      updateAudioSaveError();
      if (retainAudio && !savedHistoryId) {
        try {
          audioJob = await this.ports.historyService.prepareAudio();
        } catch (error) {
          updateAudioSaveError(extractErrorMessage(error));
          logger.error('[BatchQueue] Failed to prepare history audio', error);
        }
      }
      this.throwIfCancelRequested(callbacks);

      const inputSource =
        downloadedEmbyPath || directStreamOverride?.url || item.streamUrl || item.filePath;
      let accumulatedSegments: TranscriptSegment[] = [];
      let outerRefreshRound = 0;
      let highWaterResumeSeconds = 0;

      const stripTranslations = (segment: TranscriptSegment): TranscriptSegment =>
        segment.translation !== undefined || segment.draftTranslation !== undefined
          ? { ...segment, translation: undefined, draftTranslation: undefined }
          : segment;

      const toRawBaselineSegments = (sourceSegments: TranscriptSegment[]): TranscriptSegment[] =>
        sourceSegments.map((seg) => {
          const raw = rawSegmentsById.get(seg.id);
          if (raw) {
            return {
              ...seg,
              text: raw.text,
              translation: undefined,
              draftTranslation: undefined,
            };
          }
          return stripTranslations(seg);
        });

      const runTranscribeAttempt = async (
        source: string,
        streamOpts?: StreamInputOptions | null,
        saveToPathOverride?: string
      ): Promise<TranscriptSegment[]> => {
        const onRemoveCb = (ids: string[]) => {
          if (callbacks.isCancelRequested()) return;
          scheduler.remove(ids);
          for (const id of ids) {
            segmentBuffer.delete(id);
            rawSegmentsById.delete(id);
          }
          const removed = new Set(ids);
          setCurrentSegments(currentSegments.filter((segment) => !removed.has(segment.id)));
        };
        const baseArgs: Parameters<typeof this.ports.transcriptionService.transcribeFile> = [
          source,
          (progress) => {
            callbacks.updateStatus('processing', progressTracker.report('transcribe', progress));
          },
          (segment) => {
            const cleanText =
              effectiveReplacementSets.length > 0 ? replaceText(segment.text) : segment.text;
            let cleanSegment =
              cleanText === segment.text ? segment : { ...segment, text: cleanText };

            if (callbacks.isCancelRequested()) return;
            // On resumed legs, skip overlap duplicates already captured in previous rounds
            // so we don't duplicate them in live UI or waste LLM tokens re-translating them.
            if (accumulatedSegments.length > 0) {
              const action = findResumeOverlapAction(accumulatedSegments, cleanSegment);
              if (action.kind === 'skip') return;
              if (action.kind === 'trim') cleanSegment = action.segment;
              if (action.kind === 'replace') onRemoveCb([accumulatedSegments[action.index].id]);
            }
            rawSegmentsById.set(cleanSegment.id, stripTranslations(cleanSegment));
            segmentBuffer.set(cleanSegment.id, cleanSegment);
            scheduler.push(cleanSegment);
            const now = Date.now();

            if (segmentBuffer.size >= 50 || now - lastUpdateTime > 500) {
              flushSegmentBuffer();
              lastUpdateTime = now;
            }
          },
          language === 'auto' ? undefined : language,
          saveToPathOverride,
          config,
          (instanceId) => {
            if (instanceId) {
              logger.info('[BatchQueue] asr_instance_assigned', {
                ...diagnosticContext,
                instanceId,
              });
            }
            callbacks.onInstanceIdAssigned(instanceId);
          },
          item.projectId,
          onRemoveCb,
        ];
        return streamOpts
          ? this.ports.transcriptionService.transcribeFile(
              baseArgs[0],
              baseArgs[1],
              baseArgs[2],
              baseArgs[3],
              baseArgs[4],
              baseArgs[5],
              baseArgs[6],
              baseArgs[7],
              baseArgs[8],
              { streamInputOptions: streamOpts }
            )
          : this.ports.transcriptionService.transcribeFile(...baseArgs);
      };
      let activeSource = inputSource;
      let activeStreamInputOptions: StreamInputOptions | undefined =
        directStreamOverride?.streamInputOptions ??
        (isStream && expectedDurationSeconds !== undefined
          ? { expectedDurationSeconds }
          : undefined);
      let segments: TranscriptSegment[];
      let stoppedStream = false;
      try {
        while (true) {
          try {
            // Do not pass saveToPath on resumed legs so FFmpeg/File::create cannot truncate
            // and overwrite the retained WAV captured during round 0.
            const attemptSavePath =
              outerRefreshRound === 0 ? audioJob?.audioAbsolutePath : undefined;
            const legSegments = await runTranscribeAttempt(
              activeSource,
              activeStreamInputOptions,
              attemptSavePath
            );
            const cleanedLegSegments =
              effectiveReplacementSets.length > 0
                ? legSegments.map((seg) => {
                    const cleanText = replaceText(seg.text);
                    return cleanText === seg.text ? seg : { ...seg, text: cleanText };
                  })
                : legSegments;
            segments =
              accumulatedSegments.length > 0
                ? mergeResumedSegments(accumulatedSegments, cleanedLegSegments)
                : cleanedLegSegments;
            break;
          } catch (attemptErr) {
            flushSegmentBuffer();
            const isExplicitCancel = callbacks.isCancelRequested();
            const isTaskCancelError = extractErrorMessage(attemptErr).includes('Task cancelled');
            const truncated = isStreamTruncatedError(attemptErr);

            // Outer 302 URL refresh + breakpoint resume when a media server direct stream
            // hits STREAM_TRUNCATED (e.g. expired 115 CDN signed URL or prolonged TLS drop).
            if (
              mediaContext &&
              directStreamOverride &&
              resolveFn &&
              truncated &&
              !isExplicitCancel &&
              !isTaskCancelError &&
              outerRefreshRound < OUTER_302_REFRESH_DELAYS_MS.length
            ) {
              // Snapshot raw (unpolished, untranslated) baseline segments so scheduler.reconcile()
              // matches existing completed polishes/translations instead of wiping and re-running them.
              const rawCurrentBaseline = toRawBaselineSegments(currentSegments);
              accumulatedSegments =
                rawCurrentBaseline.length > 0
                  ? mergeResumedSegments(accumulatedSegments, rawCurrentBaseline)
                  : accumulatedSegments;

              // A decoder cursor alone cannot prove any prefix was transcribed.
              const parsedResume = accumulatedSegments.length
                ? parseStreamResumeSeconds(attemptErr)
                : null;
              const maxPriorEnd = accumulatedSegments.reduce(
                (maxEnd, seg) => Math.max(maxEnd, seg.end),
                0
              );
              highWaterResumeSeconds = Math.max(
                highWaterResumeSeconds,
                parsedResume ?? 0,
                maxPriorEnd
              );
              const resumeOffset = Math.max(
                0,
                highWaterResumeSeconds - OUTER_RESUME_OVERLAP_SECONDS
              );

              callbacks.onInstanceIdAssigned(null);
              let refreshed: Awaited<ReturnType<typeof resolveFn>> | null = null;
              let lastResolveErr: unknown = null;
              while (outerRefreshRound < OUTER_302_REFRESH_DELAYS_MS.length) {
                const baseDelay = OUTER_302_REFRESH_DELAYS_MS[outerRefreshRound];
                const jitteredDelay = this.ports.sleep
                  ? baseDelay
                  : Math.round(baseDelay * (0.5 + 0.5 * Math.random()));
                outerRefreshRound += 1;

                logger.warn('[BatchQueue] direct_stream_302_refresh_resume', {
                  ...diagnosticContext,
                  round: outerRefreshRound,
                  resumeOffsetSeconds: resumeOffset,
                  delayMs: jitteredDelay,
                  preservedSegments: accumulatedSegments.length,
                  error: lastResolveErr ?? attemptErr,
                });

                const stillActive = await sleepCancellable(
                  jitteredDelay,
                  () => callbacks.isCancelRequested(),
                  this.ports.sleep
                );
                if (!stillActive) {
                  this.throwIfCancelRequested(callbacks);
                }

                try {
                  refreshed = await invokeResolveAudioSource('refreshDirect');
                  this.throwIfCancelRequested(callbacks);
                  break;
                } catch (resolveErr) {
                  if (callbacks.isCancelRequested()) {
                    throw resolveErr;
                  }
                  lastResolveErr = resolveErr;
                  logger.warn('[BatchQueue] direct_stream_302_refresh_resolve_failed', {
                    ...diagnosticContext,
                    round: outerRefreshRound,
                    error: resolveErr,
                  });
                }
              }
              if (!refreshed) {
                throw lastResolveErr ?? attemptErr;
              }
              if (refreshed.kind !== 'directStream') {
                if (refreshed.path) {
                  await this.removeTempFile(refreshed.path);
                }
                throw attemptErr;
              }
              directStreamOverride = {
                url: refreshed.url,
                streamInputOptions: {
                  audioStreamIndex: refreshed.audioStreamOrdinal ?? null,
                  userAgent: refreshed.userAgent,
                  ...(expectedDurationSeconds !== undefined ? { expectedDurationSeconds } : {}),
                  ...(resumeOffset > 0 ? { startOffsetSeconds: resumeOffset } : {}),
                },
                allowAudioFallback: refreshed.allowAudioFallback,
                redirected: refreshed.redirected,
              };
              activeSource = refreshed.url;
              activeStreamInputOptions = directStreamOverride.streamInputOptions;
              continue;
            }

            // Never fall back to full audio download after mid-stream truncation (avoids
            // discarding partial progress or downloading a 9+ GB raw cloud file).
            if (
              mediaContext &&
              directStreamOverride?.allowAudioFallback &&
              !truncated &&
              accumulatedSegments.length === 0 &&
              !isExplicitCancel &&
              !isTaskCancelError
            ) {
              logger.warn('[BatchQueue] direct_stream_failed_fallback_to_audio', {
                ...diagnosticContext,
                error: attemptErr,
              });
              const staleIds = [
                ...new Set([
                  ...rawSegmentsById.keys(),
                  ...segmentBuffer.keys(),
                  ...currentSegments.map((segment) => segment.id),
                ]),
              ];
              if (staleIds.length > 0) {
                scheduler.remove(staleIds);
              }
              segmentBuffer.clear();
              rawSegmentsById.clear();
              lastUpdateTime = 0;
              setCurrentSegments([]);
              callbacks.onInstanceIdAssigned(null);
              progressTracker.resetForRetry(buildProgressStageConfig(true));
              callbacks.updateStatus('processing', 0);
              const fallback = await invokeResolveAudioSource('fallbackAudio');
              if (fallback.kind !== 'audioFile') throw attemptErr;
              const fallbackPath = fallback.path;
              // Track temp path BEFORE cancellation check so `finally` always cleans it up.
              downloadedEmbyPath = fallbackPath;
              this.throwIfCancelRequested(latchedCallbacks);
              item.filePath = fallbackPath;
              callbacks.updateFilePath?.(fallbackPath);
              callbacks.updateStatus('processing', progressTracker.completeStage('download'));
              directStreamOverride = null;
              const fallbackSegments = await runTranscribeAttempt(
                fallbackPath,
                null,
                audioJob?.audioAbsolutePath
              );
              segments =
                effectiveReplacementSets.length > 0
                  ? fallbackSegments.map((seg) => {
                      const cleanText = replaceText(seg.text);
                      return cleanText === seg.text ? seg : { ...seg, text: cleanText };
                    })
                  : fallbackSegments;
              break;
            }

            throw attemptErr;
          }
        }
      } catch (transcribeError) {
        flushSegmentBuffer();
        const isStream =
          !downloadedEmbyPath &&
          (Boolean(directStreamOverride) ||
            item.sourceType === 'url_stream' ||
            /^(https?|rtmp|rtsp):\/\//i.test(item.streamUrl || item.filePath));
        const isExplicitCancel = isCancelRequested();
        const isTaskCancelError = /task cancelled/i.test(extractErrorMessage(transcribeError));
        if (isStream && !isExplicitCancel && isTaskCancelError && currentSegments.length > 0) {
          // No final ASR list on graceful stop: this preview is already cleaned and may be polished.
          stoppedStream = true;
          segments = normalizeTranscriptSegments(currentSegments);
        } else {
          scheduler.cancel();
          throw transcribeError;
        }
      } finally {
        transcribing = false;
        callbacks.onInstanceIdAssigned(null);
      }

      flushSegmentBuffer();
      this.throwIfCancelRequested(callbacks);
      logger.info('[BatchQueue] asr_complete', {
        ...diagnosticContext,
        ...this.transcriptDiagnostics(segments),
        elapsedMs: Date.now() - startedAt,
      });

      if (protectPriorHistory && !segments.some((segment) => segment.text.trim())) {
        throw new Error('Retry produced no transcript. The previous transcript was preserved.');
      }
      const cleanedSegments = segments;

      // Successful legs already contain raw merged text. Only a graceful stop
      // needs the raw baseline from potentially polished previews.
      const initialSegments = stoppedStream
        ? toRawBaselineSegments(cleanedSegments)
        : cleanedSegments.map((seg) => stripTranslations(seg));

      if (!stoppedStream) scheduler.reconcile(cleanedSegments);
      setCurrentSegments(cleanedSegments.map((segment) => scheduler.apply(segment)));
      callbacks.updateStatus('processing', progressTracker.completeStage('transcribe'));
      await scheduler.drain((stage, localProgress) =>
        callbacks.updateStatus(
          'processing',
          progressTracker.report(stage, localProgress ?? 50),
          stage
        )
      );
      this.throwIfCancelRequested(callbacks);
      await ensureHistorySaved(initialSegments);
      await persistHistorySnapshot();
      protectPriorHistory = false;

      const recordBatchMilestones = async (
        finalSegments: TranscriptSegment[],
        baselineSegments: TranscriptSegment[] = initialSegments
      ) => {
        if (
          milestonesRecorded ||
          !savedHistoryId ||
          finalSegments.length === 0 ||
          typeof this.ports.historyService.createTranscriptSnapshot !== 'function'
        ) {
          return;
        }
        milestonesRecorded = true;
        try {
          await recordAutoPostProcessSnapshots({
            historyId: savedHistoryId,
            initialSegments: baselineSegments,
            finalSegments,
            polishLabel: formatPolishSnapshotLabel(
              pipeline.polishPresetId || config.polishPresetId,
              config.polishCustomPresets
            ),
            translateLabel: formatTranslationSnapshotLabel(resolvedTargetLanguage),
            allowPolish: Boolean(
              pipeline.autoPolish && isFeatureLlmConfigComplete(config, 'polish')
            ),
            allowTranslate: Boolean(mediaContext || pipeline.autoTranslate),
            createSnapshot: (historyId, reason, segments, options) =>
              this.ports.historyService.createTranscriptSnapshot(
                historyId,
                reason,
                segments,
                options
              ),
          });
        } catch (snapshotError) {
          logger.warn(
            '[BatchQueue] Failed to record post-process milestone snapshots:',
            snapshotError
          );
        }
      };

      const engine = this.ports.pipelineExecutionEngine ?? pipelineExecutionEngine;

      let pipelineResult: { segments?: TranscriptSegment[] };
      try {
        pipelineResult = await engine.execute({
          streamingProcessed: true,
          historyId: savedHistoryId || '',
          sessionId: item.id,
          sourceLanguage: sourceLanguage === 'auto' ? undefined : sourceLanguage,
          projectId: item.projectId,
          segments: currentSegments,
          pipeline: {
            ...pipeline,
            autoExport: pipeline.autoExport || Boolean(item.exportConfig),
            autoTranslate: Boolean(mediaContext) || pipeline.autoTranslate,
            targetLanguage: resolvedTargetLanguage,
            exportDirectory: item.exportConfig?.directory || pipeline.exportDirectory,
            exportFormat:
              (item.exportConfig?.format as ExportFormat | undefined) || pipeline.exportFormat,
            exportFileNamePrefix: item.exportFileNamePrefix || pipeline.exportFileNamePrefix,
          },
          exportMode: pipeline.exportMode ?? item.exportConfig?.mode,
          globalConfig: config,
          baseFileName: this.buildAutomationExportBaseName(item),
          onProgress: (stage, progress) => {
            callbacks.updateStatus(
              'processing',
              progressTracker.report(stage, progress),
              stage === 'summarizing' ? undefined : stage
            );
          },
          onSegmentsUpdated: async (updatedSegments) => {
            setCurrentSegments(updatedSegments);
          },
          onTranscriptPostProcessSettled: async (settledSegments) => {
            await recordBatchMilestones(settledSegments);
          },
          onExportComplete: (exportPath) => {
            callbacks.onExportComplete(exportPath);
          },
          isCancelRequested: () => callbacks.isCancelRequested(),
        });
      } catch (pipelineError) {
        const persistedSegments =
          savedHistoryId && typeof this.ports.historyService.loadTranscript === 'function'
            ? await this.ports.historyService.loadTranscript(savedHistoryId).catch(() => null)
            : null;
        if (persistedSegments && persistedSegments.length > 0) {
          await recordBatchMilestones(persistedSegments);
        } else if (!callbacks.isCancelRequested()) {
          await recordBatchMilestones(currentSegments);
        }
        throw pipelineError;
      }

      if (pipelineResult.segments) {
        setCurrentSegments(pipelineResult.segments);
      }
      await recordBatchMilestones(currentSegments);
      if (savedHistoryId && callbacks.isActiveItem()) {
        await this.ports.summaryService.persistSummary(savedHistoryId);
      }
      this.throwIfCancelRequested(callbacks);
      if (mediaContext && currentSegments.length > 0) {
        const syncStartedAt = Date.now();
        try {
          callbacks.updateStatus('processing', progressTracker.report('uploading', 0));
          logger.info('[BatchQueue] subtitle_sync_start', {
            ...diagnosticContext,
            ...this.transcriptDiagnostics(currentSegments),
            subtitleMode: mediaContext.subtitleMode,
          });
          const targetLanguage =
            mediaContext.targetLanguage ||
            pipeline.targetLanguage ||
            config.translationLanguage ||
            'zh-CN';
          const syncFn = this.ports.syncMediaServerSubtitles ?? syncMediaServerSubtitles;
          await syncFn(
            currentSegments,
            { ...mediaContext, targetLanguage },
            { deleteExistingIndex: mediaContext.existingExternalSubtitleIndex }
          );
          callbacks.updateStatus('processing', progressTracker.completeStage('uploading'));
          logger.info('[BatchQueue] subtitle_sync_complete', {
            ...diagnosticContext,
            elapsedMs: Date.now() - syncStartedAt,
          });
        } catch (uploadError) {
          // The terminal `task_failed` below is the single record for this failure.
          item.errorStage = 'upload';
          item.segments = currentSegments;
          callbacks.updateSegments(currentSegments);
          throw uploadError;
        }
      }
      logger.info('[BatchQueue] task_complete', {
        ...diagnosticContext,
        ...this.transcriptDiagnostics(currentSegments),
        elapsedMs: Date.now() - startedAt,
      });
    } catch (error) {
      // Cancel and flush first so the diagnostic snapshot covers every buffered segment.
      transcribing = false;
      scheduler.cancel();
      flushSegmentBuffer();
      await historyCommit.catch(() => {});
      const isStream =
        !downloadedEmbyPath &&
        (Boolean(directStreamOverride) ||
          item.sourceType === 'url_stream' ||
          /^(https?|rtmp|rtsp):\/\//i.test(item.streamUrl || item.filePath));
      const isExplicitCancel = isCancelRequested();
      const isTaskCancelError = /task cancelled/i.test(extractErrorMessage(error));
      const isCancelled = isExplicitCancel || isTaskCancelError;
      const logTaskFailed = isCancelled ? logger.warn : logger.error;
      logTaskFailed('[BatchQueue] task_failed', {
        ...diagnosticContext,
        stage: item.errorStage ?? 'transcribe',
        cancelled: isCancelled,
        error,
        ...this.transcriptDiagnostics(currentSegments),
        elapsedMs: Date.now() - startedAt,
      });
      try {
        if (!protectPriorHistory && (!isCancelled || isStream) && currentSegments.length > 0) {
          const partialInitialSegments = currentSegments.map((seg) => {
            const raw = rawSegmentsById.get(seg.id);
            if (raw) {
              return {
                ...seg,
                text: raw.text,
                translation: undefined,
                draftTranslation: undefined,
              };
            }
            return seg.translation !== undefined || seg.draftTranslation !== undefined
              ? { ...seg, translation: undefined, draftTranslation: undefined }
              : seg;
          });
          await ensureHistorySaved(partialInitialSegments);
          await persistHistorySnapshot();
          if (
            !milestonesRecorded &&
            savedHistoryId &&
            typeof this.ports.historyService.createTranscriptSnapshot === 'function'
          ) {
            milestonesRecorded = true;
            await recordAutoPostProcessSnapshots({
              historyId: savedHistoryId,
              initialSegments: partialInitialSegments,
              finalSegments: currentSegments,
              polishLabel: formatPolishSnapshotLabel(
                pipeline.polishPresetId || config.polishPresetId,
                config.polishCustomPresets
              ),
              translateLabel: formatTranslationSnapshotLabel(resolvedTargetLanguage),
              allowPolish: Boolean(
                pipeline.autoPolish && isFeatureLlmConfigComplete(config, 'polish')
              ),
              allowTranslate: Boolean(mediaContext || pipeline.autoTranslate),
              createSnapshot: (historyId, reason, segments, options) =>
                this.ports.historyService.createTranscriptSnapshot(
                  historyId,
                  reason,
                  segments,
                  options
                ),
            });
          }
        }
      } catch (historyError) {
        logger.error('[BatchQueue] Failed to persist partial result after error:', historyError);
      }
      if (protectPriorHistory && priorSegments) {
        item.segments = priorSegments;
        callbacks.updateSegments(priorSegments);
      } else if (currentSegments.length > 0) {
        item.segments = currentSegments;
        callbacks.updateSegments(currentSegments);
      }
      if (!item.errorStage) {
        item.errorStage = 'transcribe';
      }

      throw error;
    } finally {
      unsubscribe?.();
      unregisterTranslation();
      scheduler.cancel();
      await historyCommit.catch(() => {});
      if (downloadedEmbyPath) {
        item.filePath = '';
        callbacks.updateFilePath?.('');
        await this.removeTempFile(downloadedEmbyPath);
      }
      if (audioJob) {
        try {
          await this.ports.historyService.discardAudio(audioJob.token);
        } catch (error) {
          logger.warn('[BatchQueue] Failed to discard history audio task', error);
        }
      }
    }
  };

  private calculateDuration(segments: TranscriptSegment[]): number {
    return segments.length > 0 ? segments[segments.length - 1].end : 0;
  }

  private transcriptDiagnostics(segments: TranscriptSegment[]) {
    const finals = segments
      .filter((segment) => segment.isFinal !== false)
      .sort((left, right) => left.start - right.start);
    let coveredEnd = 0;
    let largestGap = { start: 0, end: 0, duration: 0 };
    for (const segment of finals) {
      const gap = segment.start - coveredEnd;
      if (gap > largestGap.duration) {
        largestGap = { start: coveredEnd, end: segment.start, duration: gap };
      }
      coveredEnd = Math.max(coveredEnd, segment.end);
    }
    return {
      segments: segments.length,
      finalSegments: finals.length,
      emptyFinalSegments: finals.filter((segment) => !segment.text.trim()).length,
      lastEndSeconds: coveredEnd,
      largestTimelineGap: largestGap,
    };
  }

  private buildAutomationExportBaseName(item: BatchQueueItem): string {
    const baseName = item.filename.replace(/\.[^.]+$/, '');
    const prefix = (item.exportFileNamePrefix || '').trim();
    return prefix ? `${prefix} ${baseName}`.trim() : baseName;
  }

  private async removeTempFile(tempWavPath: string | undefined): Promise<void> {
    if (!tempWavPath) {
      return;
    }

    try {
      await remove(tempWavPath);
    } catch (error) {
      logger.warn('[BatchQueue] Failed to remove temp file:', error);
    }
  }

  private throwIfCancelRequested(callbacks: BatchItemProcessorCallbacks): void {
    if (callbacks.isCancelRequested()) {
      throw new Error('Task cancelled.');
    }
  }
}

export function createBatchItemProcessor(ports: BatchItemProcessorPorts): BatchItemProcessor {
  return new BatchItemProcessor(ports);
}

// Ensure exportService has exportTranscriptToDirectory, but it wasn't yet ported to Pattern D.
// I'll assume exportService exports that function directly. If exportService isn't Pattern D yet, I'll export it from there.
export const batchItemProcessor = createBatchItemProcessor({
  transcriptionService,
  historyService,
  polishService,
  translationService,
  summaryService,
  exportTranscriptToDirectory: exportService.exportTranscriptToDirectory,
  asrConfigService,
  useHistoryStore,
  useProjectStore,
  pipelineExecutionEngine,
  subscribeToTasks: useTaskLedgerStore.subscribe,
  downloadMediaServerAudio,
  resolveMediaServerAudioSource,
  syncMediaServerSubtitles,
});

export const { processBatchQueueItem } = batchItemProcessor;
