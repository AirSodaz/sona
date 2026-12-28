import { useHistoryStore } from '../../stores/historyStore';
import type { AppConfig } from '../../types/config';
import type { TranscriptSegment } from '../../types/transcript';
import type { ExportFormat, ExportMode } from '../../utils/exportFormats';
import { logger } from '../../utils/logger';
import { compileTextReplacements } from '../../utils/textProcessing';
import { resolveEffectivePipelineReplacementSets } from '../../utils/yamlDictionaryParser';
import { exportService } from '../exportService';
import { historyService } from '../historyService';
import { getFeatureLlmConfig, isFeatureLlmConfigComplete } from '../llm/configUtils';
import { polishService } from '../polishService';
import type { EffectivePipelineSnapshot } from '../projectPipeline';
import { summaryService } from '../summaryService';
import {
  buildLocalNmtPostProcessReplacements,
  createTaskTarget,
  resolveLatestSegmentsForTarget,
  runWithDocumentLock,
} from '../task/taskTarget';
import { translationService } from '../translationService';

export type PipelineStage = 'polishing' | 'translating' | 'summarizing' | 'exporting';

export interface ExecutePipelineOptions {
  /** The streaming owner has applied the dictionary and settled polish (including fallback). */
  streamingProcessed?: boolean;
  canRetryTranslation?: (segment: TranscriptSegment) => boolean;
  sourceLanguage?: string;
  historyId: string;
  sessionId?: string | null;
  projectId?: string | null;
  source?: 'document' | 'asr';
  segments: TranscriptSegment[];
  pipeline: EffectivePipelineSnapshot;
  globalConfig: AppConfig;
  baseFileName?: string;
  exportMode?: ExportMode;
  onProgress?: (stage: PipelineStage, progress: number) => void;
  onSegmentsUpdated?: (segments: TranscriptSegment[]) => void | Promise<void>;
  /** Invoked at the end of Steps 0-2 while the document lock is still held, before Summary/Export. */
  onTranscriptPostProcessSettled?: (segments: TranscriptSegment[]) => void | Promise<void>;
  onExportComplete?: (exportPath: string) => void;
  isCancelRequested?: () => boolean;
}

export interface PipelineExecutionResult {
  segments: TranscriptSegment[];
  exportPath?: string;
}

export interface PipelineExecutionEnginePorts {
  polishService: typeof polishService;
  translationService: typeof translationService;
  summaryService: typeof summaryService;
  exportService: typeof exportService;
  historyService: typeof historyService;
  isFeatureLlmConfigComplete: typeof isFeatureLlmConfigComplete;
  commitSystemTranscriptUpdate?: (id: string, segments: TranscriptSegment[]) => Promise<unknown>;
}

export class PipelineExecutionEngine {
  constructor(private readonly ports: PipelineExecutionEnginePorts) {}

  private throwIfCancelled(isCancelRequested?: () => boolean): void {
    if (isCancelRequested?.()) {
      throw new Error('Pipeline task cancelled.');
    }
  }

  private async persistUpdatedSegments(
    historyId: string,
    segments: TranscriptSegment[]
  ): Promise<void> {
    if (!historyId) {
      return;
    }
    if (this.ports.commitSystemTranscriptUpdate) {
      await this.ports.commitSystemTranscriptUpdate(historyId, segments);
      return;
    }
    await this.ports.historyService.updateTranscript(historyId, segments);
  }

  async execute(options: ExecutePipelineOptions): Promise<PipelineExecutionResult> {
    const {
      historyId,
      sourceLanguage,
      sessionId,
      pipeline,
      globalConfig,
      baseFileName,
      onProgress,
      onSegmentsUpdated,
      onTranscriptPostProcessSettled,
      onExportComplete,
      isCancelRequested,
      exportMode,
    } = options;

    let currentSegments = [...options.segments];
    let exportedPath: string | undefined;

    if (currentSegments.length === 0) {
      return { segments: currentSegments };
    }

    const target = createTaskTarget({
      sessionId: sessionId ?? null,
      historyId: historyId || null,
    });

    // Guard whole-document segment rewrites (Steps 0-2) under Channel 3 lock and explicitly
    // release the lock before Step 3 (Summary) and Step 4 (Export) so edits/ASR are never blocked
    // on long-running summary or export I/O.
    await runWithDocumentLock(
      target,
      {
        taskType: 'pipeline',
        lockEditor: true,
      },
      async () => {
        const latestBase = await resolveLatestSegmentsForTarget(target, currentSegments, {
          allowEmpty: options.streamingProcessed,
        });
        currentSegments = [...latestBase];
        if (!currentSegments.length) return;

        // 0. Auto Text Replacements from Unified Dictionary (or legacy pipeline terms)
        const projectId =
          options.projectId ??
          ('projectId' in pipeline && typeof pipeline.projectId === 'string'
            ? pipeline.projectId
            : undefined);
        const effectiveReplacementSets = options.streamingProcessed
          ? []
          : resolveEffectivePipelineReplacementSets(
              globalConfig.dictionaryContent,
              globalConfig.textReplacementSets,
              pipeline,
              projectId,
              options.source
            );
        if (effectiveReplacementSets.length > 0) {
          const replaceText = compileTextReplacements(effectiveReplacementSets);
          currentSegments = currentSegments.map((seg) => ({
            ...seg,
            text: replaceText(seg.text),
          }));
          await onSegmentsUpdated?.(currentSegments);
          await this.persistUpdatedSegments(historyId, currentSegments);
        }

        // 1. Auto Polish
        if (pipeline.autoPolish && !options.streamingProcessed) {
          this.throwIfCancelled(isCancelRequested);
          if (!this.ports.isFeatureLlmConfigComplete(globalConfig, 'polish')) {
            logger.warn(
              '[PipelineExecutionEngine] Polish model is not configured, skipping auto-polish.'
            );
          } else {
            onProgress?.('polishing', 0);
            const polishTotal = Math.max(1, currentSegments.length);
            const polishedIds = new Set<string>();
            const polishConfig: AppConfig = {
              ...globalConfig,
              polishPresetId: pipeline.polishPresetId || globalConfig.polishPresetId,
            };
            await this.ports.polishService.polishSegmentsWithConfig(
              polishConfig,
              currentSegments,
              async (polishedChunk) => {
                const previousText = pipeline.autoTranslate
                  ? new Map(currentSegments.map((segment) => [segment.id, segment.text]))
                  : undefined;
                currentSegments = this.ports.polishService.applyPolishedSegmentsInMemory(
                  currentSegments,
                  polishedChunk
                );
                if (previousText) {
                  currentSegments = currentSegments.map((segment) =>
                    segment.translation && segment.text !== previousText.get(segment.id)
                      ? { ...segment, translation: undefined }
                      : segment
                  );
                }
                for (const item of polishedChunk) {
                  polishedIds.add(item.id);
                }
                onProgress?.(
                  'polishing',
                  Math.min(100, Math.round((polishedIds.size / polishTotal) * 100))
                );
                await onSegmentsUpdated?.(currentSegments);
              },
              undefined,
              {
                priority: 'normal',
                cancelCheck: isCancelRequested,
              }
            );
            onProgress?.('polishing', 100);
            await this.persistUpdatedSegments(historyId, currentSegments);
          }
        }

        // 2. Auto Translate
        if (pipeline.autoTranslate) {
          this.throwIfCancelled(isCancelRequested);
          if (!this.ports.isFeatureLlmConfigComplete(globalConfig, 'translation')) {
            logger.warn(
              '[PipelineExecutionEngine] Translation model is not configured, skipping auto-translate.'
            );
          } else {
            const untranslatedSegments = currentSegments.filter(
              (seg) =>
                seg.isFinal !== false &&
                Boolean(seg.text?.trim()) &&
                !seg.translation?.trim() &&
                !seg.draftTranslation &&
                (options.canRetryTranslation?.(seg) ?? true)
            );

            if (untranslatedSegments.length === 0) {
              logger.info(
                '[PipelineExecutionEngine] All segments already translated, skipping auto-translate.'
              );
            } else {
              onProgress?.('translating', 0);
              const translateConfig: AppConfig = {
                ...globalConfig,
                translationLanguage: pipeline.targetLanguage || globalConfig.translationLanguage,
              };
              const translationLlm = getFeatureLlmConfig(translateConfig, 'translation');
              const postProcessReplacements =
                translationLlm?.strategy === 'local_nmt'
                  ? buildLocalNmtPostProcessReplacements(pipeline)
                  : undefined;
              const segmentsToTranslate =
                untranslatedSegments.length === currentSegments.length
                  ? currentSegments
                  : untranslatedSegments;
              const translateTotal = Math.max(1, segmentsToTranslate.length);
              const translatedIds = new Set<string>();
              await this.ports.translationService.translateSegmentsWithConfig(
                translateConfig,
                segmentsToTranslate,
                async (translatedChunk) => {
                  currentSegments = this.ports.translationService.applyTranslationsInMemory(
                    currentSegments,
                    translatedChunk
                  );
                  for (const item of translatedChunk) {
                    translatedIds.add(item.id);
                  }
                  onProgress?.(
                    'translating',
                    Math.min(100, Math.round((translatedIds.size / translateTotal) * 100))
                  );
                  await onSegmentsUpdated?.(currentSegments);
                },
                undefined,
                {
                  priority: 'normal',
                  cancelCheck: isCancelRequested,
                  postProcessReplacements,
                  ...(sourceLanguage ? { sourceLanguage } : {}),
                }
              );
              onProgress?.('translating', 100);
              await this.persistUpdatedSegments(historyId, currentSegments);
            }
          }
        }

        await onTranscriptPostProcessSettled?.(currentSegments);
      }
    );

    if (!currentSegments.length) return { segments: currentSegments };

    // Both consumers read the settled transcript. Join both even if export fails,
    // so a retry cannot race a summary still writing to the same history item.
    const summarize = async () => {
      if (pipeline.autoSummary && historyId) {
        this.throwIfCancelled(isCancelRequested);
        if (!this.ports.isFeatureLlmConfigComplete(globalConfig, 'summary')) {
          logger.warn(
            '[PipelineExecutionEngine] Summary model is not configured, skipping auto-summary.'
          );
        } else {
          onProgress?.('summarizing', 0);
          const templateId = pipeline.summaryTemplateId || globalConfig.summaryTemplateId;
          try {
            await this.ports.summaryService.retrySummaryTranscriptJob({
              segments: currentSegments,
              historyId,
              sessionId: sessionId ?? null,
              templateId,
              config: globalConfig,
              priority: 'normal',
              allowWhenSummaryDisabled: true,
            });
            await this.ports.summaryService.persistSummary(historyId);
            onProgress?.('summarizing', 100);
          } catch (error) {
            logger.warn('[PipelineExecutionEngine] Auto-summary failed, continuing.', error);
          }
        }
      }
    };
    const exportTranscript = async () => {
      if (pipeline.autoExport && pipeline.exportDirectory) {
        this.throwIfCancelled(isCancelRequested);
        const format = (pipeline.exportFormat as ExportFormat) || 'txt';
        const mode: ExportMode =
          exportMode ?? pipeline.exportMode ?? (pipeline.autoTranslate ? 'bilingual' : 'original');
        const prefix = (pipeline.exportFileNamePrefix || '').trim();
        const rawBaseName = baseFileName || historyId || 'transcript';
        const finalBaseName = prefix ? `${prefix} ${rawBaseName}`.trim() : rawBaseName;

        exportedPath = await this.ports.exportService.exportTranscriptToDirectory({
          segments: currentSegments,
          directory: pipeline.exportDirectory,
          baseFileName: finalBaseName,
          format,
          mode,
        });
      }
    };
    const [summaryResult, exportResult] = await Promise.allSettled([
      summarize().then(() => {
        // Report stages in order even when export finishes before summary.
        if (pipeline.autoExport && pipeline.exportDirectory && !isCancelRequested?.()) {
          onProgress?.('exporting', 0);
        }
      }),
      exportTranscript(),
    ]);
    if (summaryResult.status === 'rejected') throw summaryResult.reason;
    if (exportResult.status === 'rejected') throw exportResult.reason;
    this.throwIfCancelled(isCancelRequested);
    if (exportedPath) {
      onProgress?.('exporting', 100);
      onExportComplete?.(exportedPath);
    }

    return {
      segments: currentSegments,
      exportPath: exportedPath,
    };
  }
}

export function createPipelineExecutionEngine(
  ports: PipelineExecutionEnginePorts = {
    polishService,
    translationService,
    summaryService,
    exportService,
    historyService,
    isFeatureLlmConfigComplete,
    commitSystemTranscriptUpdate: (id, segments) =>
      useHistoryStore.getState().commitSystemTranscriptUpdate(id, segments),
  }
): PipelineExecutionEngine {
  return new PipelineExecutionEngine(ports);
}

export const pipelineExecutionEngine = createPipelineExecutionEngine();
