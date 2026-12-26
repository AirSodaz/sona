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
import { useDialogStore } from './dialogStore';
import { useTranscriptSidecarStore } from './transcriptSidecarStore';

export interface RetranscribeQueueItem {
  historyId: string;
  title: string;
  options: RetranscribeOptions;
  catalog: ModelCatalogSnapshot | null;
  showErrorDialog?: boolean;
}

export interface RetranscribeJobOutcome {
  seq: number;
  historyId: string;
  kind: 'committed' | 'unchanged' | 'conflict' | 'audio_missing' | 'error';
  snapshotId?: string;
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

export interface RetranscribeQueueEnqueueOptions {
  showErrorDialog?: boolean;
}

export interface RetranscribeQueueState {
  activeJob: RetranscribeQueueItem | null;
  pending: RetranscribeQueueItem[];
  progress: number;
  activeInstanceId: string | null;
  lastSummary: RetranscribeBatchSummary | null;
  lastOutcomeByHistoryId: Record<string, RetranscribeJobOutcome>;
  isRunning: boolean;

  enqueueBatch: (
    items: Array<{ historyId: string; title: string }>,
    options: RetranscribeOptions,
    catalog: ModelCatalogSnapshot | null,
    skippedCount?: number,
    skippedIds?: string[],
    enqueueOptions?: RetranscribeQueueEnqueueOptions
  ) => void;
  cancelCurrent: () => void;
  cancelByHistoryId: (historyId: string) => void;
  cancelAll: () => void;
  clearSummary: () => void;
  clearOutcome: (historyId: string) => void;
}

let activeAbortController: AbortController | null = null;
let workerRunning = false;
let batchAccumulator: RetranscribeBatchSummary | null = null;
let countedSkippedIds = new Set<string>();
let nextOutcomeSeq = 1;

function recordOutcome(
  historyId: string,
  kind: RetranscribeJobOutcome['kind'],
  snapshotId?: string
): void {
  const outcome: RetranscribeJobOutcome = {
    seq: nextOutcomeSeq++,
    historyId,
    kind,
    ...(snapshotId ? { snapshotId } : {}),
  };
  useRetranscribeQueueStore.setState((state) => ({
    lastOutcomeByHistoryId: {
      ...state.lastOutcomeByHistoryId,
      [historyId]: outcome,
    },
  }));
}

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
            if (result.snapshot?.id) {
              batchAccumulator.lastCommitted = {
                historyId: result.historyId,
                snapshotId: result.snapshot.id,
              };
            }
          } else {
            batchAccumulator.unchanged += 1;
          }
        }
        recordOutcome(
          result.historyId,
          result.status === 'committed' ? 'committed' : 'unchanged',
          result.status === 'committed' ? result.snapshot?.id : undefined
        );
      } catch (error) {
        if (error instanceof RetranscribeCancelledError) {
          if (batchAccumulator && useRetranscribeQueueStore.getState().pending.length === 0) {
            batchAccumulator.cancelled = true;
          }
        } else if (error instanceof RetranscribeAudioMissingError) {
          if (batchAccumulator) {
            batchAccumulator.skipped += 1;
          }
          recordOutcome(next.historyId, 'audio_missing');
          if (next.showErrorDialog) {
            void useDialogStore.getState().showError({
              code: 'polish.retranscribe_failed',
              messageKey: 'errors.polish.retranscribe_failed',
              cause: error,
            });
          }
        } else if (error instanceof RetranscribeConflictError) {
          if (batchAccumulator) {
            batchAccumulator.conflicts += 1;
          }
          recordOutcome(next.historyId, 'conflict');
        } else {
          if (batchAccumulator) {
            batchAccumulator.failed += 1;
          }
          logger.error(`[RetranscribeQueue] Failed re-transcribing ${next.historyId}:`, error);
          recordOutcome(next.historyId, 'error');
          if (next.showErrorDialog) {
            void useDialogStore.getState().showError({
              code: 'polish.retranscribe_failed',
              messageKey: 'errors.polish.retranscribe_failed',
              cause: error,
            });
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
  lastOutcomeByHistoryId: {},
  isRunning: false,

  enqueueBatch: (items, options, catalog, skippedCount = 0, skippedIds, enqueueOptions) => {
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
        showErrorDialog: enqueueOptions?.showErrorDialog,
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

    const nextOutcomes = { ...state.lastOutcomeByHistoryId };
    for (const addition of additions) {
      delete nextOutcomes[addition.historyId];
    }

    set({
      pending: [...state.pending, ...additions],
      isRunning: true,
      lastSummary: null,
      lastOutcomeByHistoryId: nextOutcomes,
    });

    void drainQueue();
  },

  cancelCurrent: () => {
    activeAbortController?.abort();
  },

  cancelByHistoryId: (historyId) => {
    const state = get();
    if (state.activeJob?.historyId === historyId) {
      activeAbortController?.abort();
      return;
    }
    const nextPending = state.pending.filter((item) => item.historyId !== historyId);
    if (nextPending.length !== state.pending.length) {
      if (batchAccumulator) {
        const removedCount = state.pending.length - nextPending.length;
        batchAccumulator.total = Math.max(0, batchAccumulator.total - removedCount);
      }
      set({ pending: nextPending });
    }
  },

  cancelAll: () => {
    if (batchAccumulator && get().pending.length > 0) {
      batchAccumulator.cancelled = true;
    }
    set({ pending: [] });
    activeAbortController?.abort();
  },

  clearSummary: () => set({ lastSummary: null }),

  clearOutcome: (historyId) =>
    set((state) => {
      if (!(historyId in state.lastOutcomeByHistoryId)) {
        return state;
      }
      const next = { ...state.lastOutcomeByHistoryId };
      delete next[historyId];
      return { lastOutcomeByHistoryId: next };
    }),
}));
