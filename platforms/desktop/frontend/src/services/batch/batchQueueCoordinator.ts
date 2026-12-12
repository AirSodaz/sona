import type { BatchQueueItem, BatchQueueItemStatus } from '../../types/batchQueue';
import type { AppConfig } from '../../types/config';
import type { HistoryItem } from '../../types/history';
import type { RecoveryItemStage } from '../../types/recovery';
import type { TaskLedgerStatus } from '../../types/taskLedger';
import type { TranscriptSegment } from '../../types/transcript';
import { extractErrorMessage } from '../../utils/errorUtils';
import { logger } from '../../utils/logger';
import { asrConfigService } from '../asrConfigService';
import { emitAutomationTaskSettled } from '../automationEventBus';
import {
  createBatchTaskLedgerId,
  isTaskLedgerCancelRequested,
  patchTaskLedgerRecord,
} from '../taskLedgerBuilders';
import { batchItemProcessor } from './batchItemProcessor';

export interface BatchQueueSchedulerPorts {
  getQueueItems: () => BatchQueueItem[];
  getMaxConcurrent: () => number;
  setQueueProcessing: (isProcessing: boolean) => void;
  processItem: (itemId: string) => void | Promise<void>;
}

export interface BatchQueueLifecyclePorts {
  getQueueItems: () => BatchQueueItem[];
  getQueueItem: (itemId: string) => BatchQueueItem | undefined;
  getFallbackConfigSnapshot: () => AppConfig;
  updateItemStatus: (
    id: string,
    status: BatchQueueItemStatus,
    progress?: number,
    lastKnownStage?: RecoveryItemStage
  ) => void;
  updateItemSegments: (id: string, segments: TranscriptSegment[]) => void;
  setItemError: (id: string, message: string, errorStage?: 'transcribe' | 'upload') => void;
  applySavedHistory: (
    itemId: string,
    item: BatchQueueItem,
    historyItem: HistoryItem
  ) => void | Promise<void>;
  setItemExportPath: (itemId: string, exportPath: string) => void;
  updateItemFilePath?: (itemId: string, filePath: string) => void;
  setItemAudioSaveError?: (itemId: string, error?: string) => void;
  /** Persists or clears the active Rust instance ID used for real-time cancellation. */
  setItemActiveInstanceId: (itemId: string, instanceId: string | null) => void;
  isActiveItem: (itemId: string) => boolean;
  scheduleNext: () => void;
}

export interface BatchQueueCoordinatorPorts {
  emitAutomationTaskSettled: typeof emitAutomationTaskSettled;
  asrConfigService: typeof asrConfigService;
  batchItemProcessor: typeof batchItemProcessor;
  createBatchTaskLedgerId: typeof createBatchTaskLedgerId;
  isTaskLedgerCancelRequested: typeof isTaskLedgerCancelRequested;
  patchTaskLedgerRecord: typeof patchTaskLedgerRecord;
}

export class BatchQueueCoordinator {
  constructor(private readonly ports: BatchQueueCoordinatorPorts) {}

  processNextBatchQueueItems = ({
    getQueueItems,
    getMaxConcurrent,
    setQueueProcessing,
    processItem,
  }: BatchQueueSchedulerPorts): void => {
    const queueItems = getQueueItems();
    const maxConcurrent = getMaxConcurrent();
    const processingCount = queueItems.filter((item) => item.status === 'processing').length;

    if (processingCount >= maxConcurrent) {
      return;
    }

    const pendingItems = queueItems.filter((item) => item.status === 'pending');
    const slotsAvailable = maxConcurrent - processingCount;
    const itemsToStart = pendingItems.slice(0, slotsAvailable);

    if (itemsToStart.length === 0 && processingCount === 0) {
      setQueueProcessing(false);
      return;
    }

    setQueueProcessing(true);
    itemsToStart.forEach((item) => {
      void processItem(item.id);
    });
  };

  toTaskLedgerStatus = (status: BatchQueueItemStatus): TaskLedgerStatus => {
    switch (status) {
      case 'pending':
        return 'pending';
      case 'processing':
        return 'running';
      case 'complete':
        return 'succeeded';
      case 'cancelled':
        return 'cancelled';
      case 'error':
        return 'failed';
    }
  };

  private patchQueueItemTask = (
    item: BatchQueueItem,
    patch: Parameters<typeof patchTaskLedgerRecord>[1]
  ): void => {
    this.ports.patchTaskLedgerRecord(this.ports.createBatchTaskLedgerId(item.id), patch);
  };

  private resolveQueueItemConfig = (
    item: BatchQueueItem,
    getFallbackConfigSnapshot: () => AppConfig
  ): AppConfig => {
    if (item.resolvedConfigSnapshot) {
      return item.resolvedConfigSnapshot;
    }

    return getFallbackConfigSnapshot();
  };

  private notifyAutomationResult = async (
    item: BatchQueueItem,
    status: 'complete' | 'error' | 'discarded',
    getQueueItems: () => BatchQueueItem[],
    errorMessage?: string
  ): Promise<void> => {
    if (
      item.origin !== 'automation' ||
      !item.automationRuleId ||
      !item.sourceFingerprint ||
      !item.fileStat
    ) {
      return;
    }

    const latestItem = getQueueItems().find((queueItem) => queueItem.id === item.id) || item;
    await this.ports.emitAutomationTaskSettled({
      ruleId: item.automationRuleId,
      filePath: item.filePath,
      sourceFingerprint: item.sourceFingerprint,
      size: item.fileStat.size,
      mtimeMs: item.fileStat.mtimeMs,
      status,
      processedAt: Date.now(),
      historyId: latestItem.historyId,
      exportPath: latestItem.exportPath,
      errorMessage,
      stage: latestItem.lastKnownStage,
    });
  };

  private settleCancelledItem = async (
    item: BatchQueueItem,
    lifecyclePorts: BatchQueueLifecyclePorts
  ): Promise<void> => {
    lifecyclePorts.updateItemStatus(item.id, 'cancelled', 0);
    this.patchQueueItemTask(item, {
      status: 'cancelled',
      progress: 0,
      cancelable: false,
      retryable: false,
      errorMessage: undefined,
    });
    await this.notifyAutomationResult(item, 'discarded', lifecyclePorts.getQueueItems);
  };

  processBatchQueueItemLifecycle = async (
    itemId: string,
    lifecyclePorts: BatchQueueLifecyclePorts
  ): Promise<void> => {
    const item = lifecyclePorts.getQueueItem(itemId);
    if (item?.status !== 'pending') {
      return;
    }

    const config = this.resolveQueueItemConfig(item, lifecyclePorts.getFallbackConfigSnapshot);

    if (this.ports.isTaskLedgerCancelRequested(this.ports.createBatchTaskLedgerId(itemId))) {
      await this.settleCancelledItem(item, lifecyclePorts);
      return;
    }

    const isUploadRetry =
      Boolean(item.mediaServerContext ?? item.embyContext) &&
      item.errorStage === 'upload' &&
      Boolean(item.segments && item.segments.length > 0);

    if (
      !isUploadRetry &&
      !this.ports.asrConfigService.isAsrRequestConfigured(
        this.ports.asrConfigService.resolveAsrTranscriptionRequest(config, 'batch')
      )
    ) {
      const message = 'Batch ASR is not configured.';
      lifecyclePorts.setItemError(itemId, message, item.errorStage);
      await this.notifyAutomationResult(item, 'error', lifecyclePorts.getQueueItems, message);
      return;
    }

    try {
      await this.ports.batchItemProcessor.processBatchQueueItem({
        item,
        config,
        callbacks: {
          updateStatus: (status, progress, lastKnownStage) => {
            lifecyclePorts.updateItemStatus(itemId, status, progress, lastKnownStage);
          },
          updateSegments: (segments) => {
            lifecyclePorts.updateItemSegments(itemId, segments);
          },
          onHistorySaved: async (historyItem) => {
            await lifecyclePorts.applySavedHistory(itemId, item, historyItem);
          },
          onExportComplete: (exportPath) => {
            lifecyclePorts.setItemExportPath(itemId, exportPath);
          },
          updateFilePath: (filePath) => {
            lifecyclePorts.updateItemFilePath?.(itemId, filePath);
          },
          updateAudioSaveError: (error) => {
            lifecyclePorts.setItemAudioSaveError?.(itemId, error);
          },
          isActiveItem: () => lifecyclePorts.isActiveItem(itemId),
          isCancelRequested: () =>
            this.ports.isTaskLedgerCancelRequested(this.ports.createBatchTaskLedgerId(itemId)),
          onInstanceIdAssigned: (instanceId) => {
            lifecyclePorts.setItemActiveInstanceId(itemId, instanceId);
          },
        },
      });
      // Clear the instance ID once processing ends (success or cancel check below).
      lifecyclePorts.setItemActiveInstanceId(itemId, null);

      if (this.ports.isTaskLedgerCancelRequested(this.ports.createBatchTaskLedgerId(itemId))) {
        await this.settleCancelledItem(item, lifecyclePorts);
      } else {
        lifecyclePorts.updateItemStatus(itemId, 'complete', 100);
        this.patchQueueItemTask(item, {
          status: 'succeeded',
          progress: 100,
          cancelable: false,
          retryable: false,
          errorMessage: item.audioSaveError,
        });
        await this.notifyAutomationResult(item, 'complete', lifecyclePorts.getQueueItems);
      }
    } catch (error) {
      const message = extractErrorMessage(error);
      const isCancelled =
        message.includes('Task cancelled') ||
        this.ports.isTaskLedgerCancelRequested(this.ports.createBatchTaskLedgerId(itemId));

      if (isCancelled) {
        logger.info(`[BatchQueue] Task ${item.filename} cancelled.`);
        await this.settleCancelledItem(item, lifecyclePorts);
      } else {
        logger.error(`[BatchQueue] Failed to process ${item.filename}:`, error);
        lifecyclePorts.setItemError(itemId, message, item.errorStage);
        await this.notifyAutomationResult(item, 'error', lifecyclePorts.getQueueItems, message);
      }
    } finally {
      lifecyclePorts.scheduleNext();
    }
  };
}

export function createBatchQueueCoordinator(
  ports: BatchQueueCoordinatorPorts
): BatchQueueCoordinator {
  return new BatchQueueCoordinator(ports);
}

export const batchQueueCoordinator = createBatchQueueCoordinator({
  emitAutomationTaskSettled,
  asrConfigService,
  batchItemProcessor,
  createBatchTaskLedgerId,
  isTaskLedgerCancelRequested,
  patchTaskLedgerRecord,
});

export const { processNextBatchQueueItems, processBatchQueueItemLifecycle, toTaskLedgerStatus } =
  batchQueueCoordinator;
