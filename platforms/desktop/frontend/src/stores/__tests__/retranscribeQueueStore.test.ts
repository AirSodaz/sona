import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  RetranscribeCancelledError,
  RetranscribeConflictError,
  retranscribeService,
} from '../../services/retranscribeService';
import { useDialogStore } from '../dialogStore';
import { useRetranscribeQueueStore } from '../retranscribeQueueStore';
import { useTranscriptSidecarStore } from '../transcriptSidecarStore';

const defaultOptions = {
  modelSelectionKey: 'sensevoice-small',
  language: 'zh',
  enableItn: true,
  enableSpeakerDiarization: false,
};

describe('useRetranscribeQueueStore', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    useRetranscribeQueueStore.setState({
      activeJob: null,
      pending: [],
      progress: 0,
      activeInstanceId: null,
      lastSummary: null,
      lastOutcomeByHistoryId: {},
      isRunning: false,
    });
    useTranscriptSidecarStore.setState({ llmStates: {} });
  });

  it('deduplicates skippedIds across overlapping enqueueBatch calls', async () => {
    let releaseFirst: (() => void) | undefined;
    const firstStarted = new Promise<void>((resolve) => {
      vi.spyOn(retranscribeService, 'retranscribeCurrentRecord').mockImplementation(
        async (opts) => {
          if (opts && typeof opts === 'object' && opts.historyId === 'a') {
            resolve();
            await new Promise<void>((done) => {
              releaseFirst = done;
            });
            return {
              status: 'committed',
              historyId: 'a',
              snapshot: {
                id: 'snap-a',
                historyId: 'a',
                reason: 'retranscribe',
                createdAt: 1,
                segmentCount: 1,
              },
            };
          }
          return {
            status: 'committed',
            historyId: (opts && typeof opts === 'object' && opts.historyId) || 'b',
            snapshot: {
              id: 'snap-b',
              historyId: 'b',
              reason: 'retranscribe',
              createdAt: 2,
              segmentCount: 1,
            },
          };
        }
      );
    });

    useRetranscribeQueueStore
      .getState()
      .enqueueBatch([{ historyId: 'a', title: 'A' }], defaultOptions, null, 1, ['missing-1']);
    await firstStarted;

    useRetranscribeQueueStore.getState().enqueueBatch(
      [
        { historyId: 'a', title: 'A' },
        { historyId: 'b', title: 'B' },
      ],
      defaultOptions,
      null,
      2,
      ['missing-1', 'missing-2']
    );

    releaseFirst?.();
    await vi.waitFor(() => {
      expect(useRetranscribeQueueStore.getState().isRunning).toBe(false);
    });

    expect(useRetranscribeQueueStore.getState().lastSummary).toMatchObject({
      total: 4,
      completed: 2,
      skipped: 2,
      failed: 0,
      conflicts: 0,
    });
  });

  it('cancels the active queued job via cancelCurrent', async () => {
    let signalRef: AbortSignal | undefined;
    const started = new Promise<void>((resolve) => {
      vi.spyOn(retranscribeService, 'retranscribeCurrentRecord').mockImplementation(
        async (opts) => {
          if (opts && typeof opts === 'object') {
            signalRef = opts.signal;
          }
          resolve();
          await new Promise<void>((_, reject) => {
            signalRef?.addEventListener('abort', () => reject(new RetranscribeCancelledError()));
          });
          throw new RetranscribeCancelledError();
        }
      );
    });

    useRetranscribeQueueStore
      .getState()
      .enqueueBatch([{ historyId: 'a', title: 'A' }], defaultOptions, null);
    await started;

    useRetranscribeQueueStore.getState().cancelCurrent();
    expect(signalRef?.aborted).toBe(true);

    await vi.waitFor(() => {
      expect(useRetranscribeQueueStore.getState().isRunning).toBe(false);
    });
    expect(useRetranscribeQueueStore.getState().lastSummary).toMatchObject({
      cancelled: true,
      completed: 0,
      failed: 0,
    });
  });

  it('does not mark the whole batch summary cancelled when cancelCurrent skips one item and remaining items finish', async () => {
    let firstSignal: AbortSignal | undefined;
    const firstStarted = new Promise<void>((resolve) => {
      vi.spyOn(retranscribeService, 'retranscribeCurrentRecord').mockImplementation(
        async (opts) => {
          const historyId = opts && typeof opts === 'object' ? opts.historyId : undefined;
          if (historyId === 'a') {
            firstSignal = opts && typeof opts === 'object' ? opts.signal : undefined;
            resolve();
            await new Promise<void>((_, reject) => {
              firstSignal?.addEventListener('abort', () =>
                reject(new RetranscribeCancelledError())
              );
            });
            throw new RetranscribeCancelledError();
          }
          return {
            status: 'committed',
            historyId: historyId || 'b',
            snapshot: {
              id: 'snap-b',
              historyId: historyId || 'b',
              reason: 'retranscribe',
              createdAt: 2,
              segmentCount: 1,
            },
          };
        }
      );
    });

    useRetranscribeQueueStore.getState().enqueueBatch(
      [
        { historyId: 'a', title: 'A' },
        { historyId: 'b', title: 'B' },
      ],
      defaultOptions,
      null
    );
    await firstStarted;

    useRetranscribeQueueStore.getState().cancelCurrent();
    await vi.waitFor(() => {
      expect(useRetranscribeQueueStore.getState().isRunning).toBe(false);
    });

    expect(useRetranscribeQueueStore.getState().lastSummary).toMatchObject({
      cancelled: false,
      completed: 1,
      failed: 0,
    });
  });

  it('removes a queued job with cancelByHistoryId, records conflict outcomes, and shows errors when requested', async () => {
    let releaseFirst: (() => void) | undefined;
    const firstStarted = new Promise<void>((resolve) => {
      vi.spyOn(retranscribeService, 'retranscribeCurrentRecord').mockImplementation(
        async (opts) => {
          const historyId = opts && typeof opts === 'object' ? opts.historyId : undefined;
          if (historyId === 'a') {
            resolve();
            await new Promise<void>((done) => {
              releaseFirst = done;
            });
            throw new RetranscribeConflictError('a');
          }
          if (historyId === 'c') {
            throw new Error('ASR failure');
          }
          return {
            status: 'committed',
            historyId: historyId || 'unknown',
            snapshot: {
              id: 'snap-x',
              historyId: historyId || 'unknown',
              reason: 'retranscribe',
              createdAt: 1,
              segmentCount: 1,
            },
          };
        }
      );
    });
    const showErrorSpy = vi.spyOn(useDialogStore.getState(), 'showError').mockResolvedValue();

    useRetranscribeQueueStore.getState().enqueueBatch(
      [
        { historyId: 'a', title: 'A' },
        { historyId: 'b', title: 'B' },
      ],
      defaultOptions,
      null
    );
    await firstStarted;

    useRetranscribeQueueStore
      .getState()
      .enqueueBatch([{ historyId: 'c', title: 'C' }], defaultOptions, null, 0, undefined, {
        showErrorDialog: true,
      });
    useRetranscribeQueueStore.getState().cancelByHistoryId('b');
    expect(useRetranscribeQueueStore.getState().pending.map((item) => item.historyId)).toEqual([
      'c',
    ]);

    releaseFirst?.();
    await vi.waitFor(() => {
      expect(useRetranscribeQueueStore.getState().isRunning).toBe(false);
    });

    const state = useRetranscribeQueueStore.getState();
    expect(state.lastSummary).toMatchObject({
      total: 2,
      conflicts: 1,
      failed: 1,
      completed: 0,
    });
    expect(state.lastOutcomeByHistoryId.a?.kind).toBe('conflict');
    expect(state.lastOutcomeByHistoryId.c?.kind).toBe('error');
    expect(showErrorSpy).toHaveBeenCalledTimes(1);
  });
});
