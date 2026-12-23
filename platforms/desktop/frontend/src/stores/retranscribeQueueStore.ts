import { create } from 'zustand';
import type { RetranscribeOptions } from '../services/retranscribeConfig';
import {
  RetranscribeAudioMissingError,
  RetranscribeCancelledError,
  RetranscribeConflictError,
  type RetranscribeResult,
  retranscribeService,
} from '../services/retranscribeService';
import type { ModelCatalogSnapshot } from '../types/modelCatalog';
import { logger } from '../utils/logger';
import { useTranscriptSidecarStore } from './transcriptSidecarStore';

export interface RetranscribeQueueItem {
  historyId: string;
  title: string;
  options: RetranscribeOptions;
  catalog: ModelCatalogSnapshot | null;
}

export interface RetranscribeBatchSummary {
  total: number;
  completed: number;
  unchanged: number;
  skipped: number;
  conflicts: number;
  failed: number;
  cancelled: boolean;
  lastCommitted?: {
    historyId: string;
    snapshotId: string;
  };
}

export interface RetranscribeQueueState {
  activeJob: RetranscribeQueueItem | null;
  pending: RetranscribeQueueItem[];
  progress: number;
  activeInstanceId: string | null;
  lastSummary: RetranscribeBatchSummary | null;
  isRunning: boolean;

  enqueueBatch: (
    items: Array<{ historyId: string; title: string }>,
    options: RetranscribeOptions,
    catalog: ModelCatalogSnapshot | null,
    skippedCount?: number,
    skippedIds?: string[]
  ) => void;
  cancelCurrent: () => void;
  cancelAll: () => void;
  clearSummary: () => void;
}

let activeAbortController: AbortController | null = null;
let workerRunning = false;
let batchAccumulator: RetranscribeBatchSummary | null = null;
let countedSkippedIds = new Set<string>();

async function drainQueue(): Promise<void> {
  if (workerRunning) {
    return;
  }
  workerRunning = true;

  try {
    while (true) {
      const state = useRetranscribeQueueStore.getState();
      const next = state.pending[0];
      if (!next) {
        break;
      }

      const controller = new AbortController();
      activeAbortController = controller;

      useRetranscribeQueueStore.setState({
        activeJob: next,
        pending: state.pending.slice(1),
        progress: 0,
        activeInstanceId: null,
        isRunning: true,
      });

      const sidecarStore = useTranscriptSidecarStore.getState();
      sidecarStore.updateLlmState(
        { isRetranscribing: true, retranscribeProgress: 0, retranscribeInstanceId: null },
        next.historyId
      );

      try {
        const result: RetranscribeResult = await retranscribeService.retranscribeCurrentRecord({
          historyId: next.historyId,
          retranscribeOptions: next.options,
          catalog: next.catalog,
          signal: controller.signal,
          onProgress: (progress) => {
            useRetranscribeQueueStore.setState({ progress });
            useTranscriptSidecarStore
              .getState()
              .updateLlmState({ retranscribeProgress: progress }, next.historyId);
          },
          onInstanceId: (instanceId) => {
            useRetranscribeQueueStore.setState({ activeInstanceId: instanceId });
            useTranscriptSidecarStore
              .getState()
              .updateLlmState({ retranscribeInstanceId: instanceId }, next.historyId);
          },
        });

        if (batchAccumulator) {
          if (result.status === 'committed') {
            batchAccumulator.completed += 1;
            batchAccumulator.lastCommitted = {
              historyId: result.historyId,
              snapshotId: result.snapshot.id,
            };
          } else {
            batchAccumulator.unchanged += 1;
          }
        }
      } catch (error) {
        if (batchAccumulator) {
          if (error instanceof RetranscribeCancelledError) {
            if (useRetranscribeQueueStore.getState().pending.length === 0) {
              batchAccumulator.cancelled = true;
            }
          } else if (error instanceof RetranscribeAudioMissingError) {
            batchAccumulator.skipped += 1;
          } else if (error instanceof RetranscribeConflictError) {
            batchAccumulator.conflicts += 1;
          } else {
            batchAccumulator.failed += 1;
            logger.error(`[RetranscribeQueue] Failed re-transcribing ${next.historyId}:`, error);
          }
        }
      } finally {
        activeAbortController = null;
        useTranscriptSidecarStore
          .getState()
          .updateLlmState(
            { isRetranscribing: false, retranscribeProgress: 0, retranscribeInstanceId: null },
            next.historyId
          );
        useRetranscribeQueueStore.setState({
          activeJob: null,
          progress: 0,
          activeInstanceId: null,
        });
      }
    }
  } finally {
    workerRunning = false;
    const finalSummary = batchAccumulator;
    batchAccumulator = null;
    countedSkippedIds = new Set<string>();
    useRetranscribeQueueStore.setState({
      isRunning: false,
      activeJob: null,
      progress: 0,
      activeInstanceId: null,
      lastSummary: finalSummary,
    });
  }
}

export const useRetranscribeQueueStore = create<RetranscribeQueueState>((set, get) => ({
  activeJob: null,
  pending: [],
  progress: 0,
  activeInstanceId: null,
  lastSummary: null,
  isRunning: false,

  enqueueBatch: (items, options, catalog, skippedCount = 0, skippedIds) => {
    if (items.length === 0) {
      return;
    }

    const state = get();
    const activeId = state.activeJob?.historyId;
    const existingPendingIds = new Set(state.pending.map((item) => item.historyId));
    const additions: RetranscribeQueueItem[] = [];

    for (const entry of items) {
      if (entry.historyId === activeId || existingPendingIds.has(entry.historyId)) {
        continue;
      }
      existingPendingIds.add(entry.historyId);
      additions.push({
        historyId: entry.historyId,
        title: entry.title,
        options,
        catalog,
      });
    }

    if (additions.length === 0) {
      return;
    }

    let effectiveSkipped = 0;
    if (skippedIds && skippedIds.length > 0) {
      for (const id of skippedIds) {
        if (!countedSkippedIds.has(id)) {
          countedSkippedIds.add(id);
          effectiveSkipped += 1;
        }
      }
    } else if (!batchAccumulator || additions.length === items.length) {
      effectiveSkipped = skippedCount;
    }

    if (!batchAccumulator) {
      batchAccumulator = {
        total: additions.length + effectiveSkipped,
        completed: 0,
        unchanged: 0,
        skipped: effectiveSkipped,
        conflicts: 0,
        failed: 0,
        cancelled: false,
      };
    } else {
      batchAccumulator.total += additions.length + effectiveSkipped;
      batchAccumulator.skipped += effectiveSkipped;
    }

    set({
      pending: [...state.pending, ...additions],
      isRunning: true,
      lastSummary: null,
    });

    void drainQueue();
  },

  cancelCurrent: () => {
    activeAbortController?.abort();
  },

  cancelAll: () => {
    if (batchAccumulator && get().pending.length > 0) {
      batchAccumulator.cancelled = true;
    }
    set({ pending: [] });
    activeAbortController?.abort();
  },

  clearSummary: () => set({ lastSummary: null }),
}));
