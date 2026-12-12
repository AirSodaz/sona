import type { HistoryAudioJob, HistoryImportedAudio } from '../../bindings';
import { useHistoryStore } from '../../stores/historyStore';
import { useMediaServerHistoryStore } from '../../stores/mediaServerHistoryStore';
import { useProjectStore } from '../../stores/projectStore';
import type { BatchQueueItem, BatchQueueItemStatus } from '../../types/batchQueue';
import type { AppConfig, TextReplacementRuleSet } from '../../types/config';
import type { HistoryItem } from '../../types/history';
import type { RecoveryItemStage } from '../../types/recovery';
import type { TranscriptSegment } from '../../types/transcript';
import { extractErrorMessage } from '../../utils/errorUtils';
import type { ExportFormat } from '../../utils/exportFormats';
import { logger } from '../../utils/logger';
import { getScenarioLanguage } from '../../utils/scenarioModels';
import { applyTextReplacements } from '../../utils/textProcessing';
import { normalizeTranscriptSegments } from '../../utils/transcriptTiming';
import { resolveEffectivePipelineReplacementSets } from '../../utils/yamlDictionaryParser';
import { asrConfigService } from '../asrConfigService';
import { exportService } from '../exportService';
import { historyService } from '../historyService';
import {
  downloadMediaServerAudio,
  syncMediaServerSubtitles,
} from '../mediaServer/mediaServerService';
import { pipelineExecutionEngine } from '../pipeline/pipelineExecutionEngine';
import { polishService } from '../polishService';
import { resolveItemPipeline } from '../projectPipeline';
import { summaryService } from '../summaryService';
import { remove } from '../tauri/platform/fs';
import { transcriptionService } from '../transcriptionService';
import { translationService } from '../translationService';
import { registerBatchTranslation } from './batchTranslationRuntime';
import { StreamingTranslationScheduler } from './streamingTranslationScheduler';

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
  downloadMediaServerAudio?: typeof downloadMediaServerAudio;
  syncMediaServerSubtitles?: typeof syncMediaServerSubtitles;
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
    projectId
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
    let lastUpdateTime = 0;
    let audioJob: HistoryAudioJob | undefined;
    let retainAudio = false;
    const updateAudioSaveError = (error?: string): void => {
      item.audioSaveError = error;
      callbacks.updateAudioSaveError?.(error);
    };
    let downloadedEmbyPath: string | undefined;
    let savedHistoryId: string | null = item.historyId || null;

    if (mediaContext && item.historyId) {
      useMediaServerHistoryStore.getState().setContext(item.historyId, mediaContext);
    }

    let historyCommit: Promise<void> = Promise.resolve();
    const persistHistorySnapshot = (): Promise<void> => {
      const historyId = savedHistoryId;
      if (!historyId) return Promise.resolve();
      const snapshot = currentSegments;
      const commit = historyCommit
        .catch(() => {})
        .then(async () => {
          const historyStore = this.ports.useHistoryStore.getState();
          if (typeof historyStore.commitSystemTranscriptUpdate === 'function') {
            await historyStore.commitSystemTranscriptUpdate(historyId, snapshot);
          } else {
            await historyStore.updateTranscript(historyId, snapshot);
          }
        });
      historyCommit = commit;
      return commit;
    };

    const ensureHistorySaved = async (): Promise<void> => {
      if (savedHistoryId || currentSegments.length === 0) {
        return;
      }

      const duration = this.calculateDuration(currentSegments);
      const isStream =
        !downloadedEmbyPath &&
        (item.sourceType === 'url_stream' ||
          /^(https?|rtmp|rtsp):\/\//i.test(item.streamUrl || item.filePath));
      const isEmbyItem = Boolean(mediaContext || downloadedEmbyPath);
      const audio: HistoryImportedAudio = !retainAudio
        ? { mode: 'textOnly' }
        : audioJob
          ? { mode: 'managed', token: audioJob.token }
          : { mode: 'missing' };
      const inputSource = downloadedEmbyPath || item.streamUrl || item.filePath;
      const saveHistory = async (audioMode: HistoryImportedAudio) =>
        typeof this.ports.historyService.saveImportedFileToProject === 'function'
          ? await this.ports.historyService.saveImportedFileToProject(
              inputSource,
              currentSegments,
              duration,
              undefined,
              item.projectId,
              item.id,
              audioMode
            )
          : await this.ports.historyService.saveImportedFile(
              inputSource,
              currentSegments,
              duration,
              undefined,
              item.projectId,
              item.id,
              audioMode
            );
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
    const setCurrentSegments = (segments: TranscriptSegment[]): void => {
      currentSegments = segments;
      callbacks.updateSegments(segments);
    };

    const flushSegmentBuffer = (
      applyTranslations?: (segment: TranscriptSegment) => TranscriptSegment
    ): void => {
      if (!applyTranslations && segmentBuffer.size === 0) {
        return;
      }
      const merged = new Map(currentSegments.map((segment) => [segment.id, segment]));
      for (const segment of segmentBuffer.values()) {
        const previous = merged.get(segment.id);
        const translation =
          segment.translation ??
          (segment.isFinal !== false && previous?.text === segment.text
            ? previous.translation
            : undefined);
        merged.set(segment.id, translation ? { ...segment, translation } : segment);
      }
      segmentBuffer.clear();
      const segments = [...merged.values()].sort((left, right) => left.start - right.start);
      setCurrentSegments(applyTranslations ? segments.map(applyTranslations) : segments);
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

    const createScheduler = () => {
      const next = new StreamingTranslationScheduler({
        config,
        targetLanguage: resolvedTargetLanguage,
        sourceLanguage: sourceLanguage === 'auto' ? undefined : sourceLanguage,
        onBatchTranslated: async () => {
          if (scheduler !== next || callbacks.isCancelRequested()) return;
          flushSegmentBuffer((segment) => {
            const translation = next.getTranslation(segment);
            return translation ? { ...segment, translation } : segment;
          });
          await persistHistorySnapshot();
        },
        onError: (error) => {
          logger.warn('[BatchQueue] Streaming translation batch error:', error);
        },
        isCancelRequested: () => callbacks.isCancelRequested(),
        translationService: this.ports.translationService,
      });
      return next;
    };
    let scheduler = pipeline.autoTranslate || mediaContext ? createScheduler() : null;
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
      if (pairChanged || start) {
        scheduler?.cancel();
        scheduler = null;
        flushSegmentBuffer();
        setCurrentSegments(
          currentSegments.map((segment) => ({ ...segment, translation: undefined }))
        );
      }
      if (!scheduler && (pipeline.autoTranslate || mediaContext)) scheduler = createScheduler();
      for (const segment of currentSegments) scheduler?.push(segment);
      return true;
    });

    item.errorStage = undefined;
    try {
      this.ports.transcriptionService.setEnableITN(config.enableITN ?? false);

      const downloadFn = this.ports.downloadMediaServerAudio ?? downloadMediaServerAudio;
      if (mediaContext && !downloadedEmbyPath && !item.filePath?.trim()) {
        callbacks.updateStatus('processing', 0);
        logger.info('[BatchQueue] audio_download_start', diagnosticContext);
        try {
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
        } catch (downloadErr) {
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
        (item.sourceType === 'url_stream' ||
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

      const inputSource = downloadedEmbyPath || item.streamUrl || item.filePath;
      let segments: TranscriptSegment[];
      try {
        segments = await this.ports.transcriptionService.transcribeFile(
          inputSource,
          (progress) => {
            callbacks.updateStatus('processing', progress);
          },
          (segment) => {
            const cleanText =
              effectiveReplacementSets.length > 0
                ? applyTextReplacements(segment.text, effectiveReplacementSets)
                : segment.text;
            const cleanSegment =
              cleanText === segment.text ? segment : { ...segment, text: cleanText };

            if (callbacks.isCancelRequested()) return;
            segmentBuffer.set(cleanSegment.id, cleanSegment);
            scheduler?.push(cleanSegment);
            const now = Date.now();

            if (segmentBuffer.size >= 50 || now - lastUpdateTime > 500) {
              flushSegmentBuffer();
              lastUpdateTime = now;
            }
          },
          language === 'auto' ? undefined : language,
          audioJob?.audioAbsolutePath,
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
          item.projectId
        );
      } catch (transcribeError) {
        flushSegmentBuffer();
        const isStream =
          !downloadedEmbyPath &&
          (item.sourceType === 'url_stream' ||
            /^(https?|rtmp|rtsp):\/\//i.test(item.streamUrl || item.filePath));
        const isExplicitCancel = callbacks.isCancelRequested();
        const isTaskCancelError = extractErrorMessage(transcribeError).includes('Task cancelled');
        if (isStream && !isExplicitCancel && isTaskCancelError && currentSegments.length > 0) {
          const normalized = normalizeTranscriptSegments(currentSegments);
          setCurrentSegments(normalized);
          segments = normalized;
        } else {
          scheduler?.cancel();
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

      const cleanedSegments =
        effectiveReplacementSets.length > 0
          ? segments.map((seg) => {
              const cleanText = applyTextReplacements(seg.text, effectiveReplacementSets);
              return cleanText === seg.text ? seg : { ...seg, text: cleanText };
            })
          : segments;

      if (scheduler) {
        callbacks.updateStatus('processing', 95, 'translating');
        for (const segment of cleanedSegments) scheduler.push(segment);
        setCurrentSegments(
          cleanedSegments.map((segment) => {
            const translation = scheduler?.getTranslation(segment);
            return translation ? { ...segment, translation } : segment;
          })
        );
        await scheduler.drain();
        this.throwIfCancelRequested(callbacks);
        setCurrentSegments(
          cleanedSegments.map((segment) => ({
            ...segment,
            translation: scheduler?.getTranslation(segment) ?? segment.translation,
          }))
        );
      } else {
        setCurrentSegments(cleanedSegments);
      }
      await ensureHistorySaved();
      await persistHistorySnapshot();

      const engine = this.ports.pipelineExecutionEngine ?? pipelineExecutionEngine;

      const pipelineResult = await engine.execute({
        historyId: savedHistoryId || '',
        sessionId: item.id,
        sourceLanguage: sourceLanguage === 'auto' ? undefined : sourceLanguage,
        projectId: item.projectId,
        segments: currentSegments,
        pipeline: {
          ...pipeline,
          replacementSetIds: [],
          customTerms: [],
          autoExport: pipeline.autoExport || Boolean(item.exportConfig),
          autoTranslate: Boolean(mediaContext) || pipeline.autoTranslate,
          targetLanguage: resolvedTargetLanguage,
          exportDirectory: item.exportConfig?.directory || pipeline.exportDirectory,
          exportFormat:
            (item.exportConfig?.format as ExportFormat | undefined) || pipeline.exportFormat,
          exportFileNamePrefix: item.exportFileNamePrefix || pipeline.exportFileNamePrefix,
        },
        exportMode: pipeline.exportMode ?? item.exportConfig?.mode,
        globalConfig: { ...config, dictionaryContent: '', textReplacementSets: [] },
        baseFileName: this.buildAutomationExportBaseName(item),
        onProgress: (stage, progress) => {
          callbacks.updateStatus(
            'processing',
            progress,
            stage === 'summarizing' ? undefined : stage
          );
        },
        onSegmentsUpdated: async (updatedSegments) => {
          setCurrentSegments(updatedSegments);
        },
        onExportComplete: (exportPath) => {
          callbacks.onExportComplete(exportPath);
        },
        isCancelRequested: () => callbacks.isCancelRequested(),
      });

      if (pipelineResult.segments) {
        setCurrentSegments(pipelineResult.segments);
      }
      if (savedHistoryId && callbacks.isActiveItem()) {
        await this.ports.summaryService.persistSummary(savedHistoryId);
      }
      this.throwIfCancelRequested(callbacks);
      if (mediaContext && currentSegments.length > 0) {
        const syncStartedAt = Date.now();
        try {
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
      scheduler?.cancel();
      flushSegmentBuffer();
      await historyCommit.catch(() => {});
      const isStream =
        !downloadedEmbyPath &&
        (item.sourceType === 'url_stream' ||
          /^(https?|rtmp|rtsp):\/\//i.test(item.streamUrl || item.filePath));
      const isExplicitCancel = callbacks.isCancelRequested();
      const isTaskCancelError = extractErrorMessage(error).includes('Task cancelled');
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
        if ((!isCancelled || isStream) && currentSegments.length > 0) {
          await ensureHistorySaved();
          await persistHistorySnapshot();
        }
      } catch (historyError) {
        logger.error('[BatchQueue] Failed to persist partial result after error:', historyError);
      }
      if (currentSegments.length > 0) {
        item.segments = currentSegments;
        callbacks.updateSegments(currentSegments);
      }
      if (!item.errorStage) {
        item.errorStage = 'transcribe';
      }

      throw error;
    } finally {
      unregisterTranslation();
      scheduler?.cancel();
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
  downloadMediaServerAudio,
  syncMediaServerSubtitles,
});

export const { processBatchQueueItem } = batchItemProcessor;
