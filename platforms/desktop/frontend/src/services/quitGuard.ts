import i18n from '../i18n';
import { useBatchQueueStore } from '../stores/batchQueueStore';
import { useDialogStore } from '../stores/dialogStore';
import { useRetranscribeQueueStore } from '../stores/retranscribeQueueStore';
import { useTranscriptRuntimeStore } from '../stores/transcriptRuntimeStore';
import { useTranscriptSidecarStore } from '../stores/transcriptSidecarStore';
import { logger } from '../utils/logger';
import { flushConfigPersistence } from './configPersistenceService';
import { documentMutationCoordinator } from './task/documentMutationCoordinator';
import { forceExit, hasActiveApiServerJobs, hasActiveDownloads } from './tauri/app';
import { focusWindow } from './tauri/system';
import { transcriptAutoSaveRuntime } from './transcriptAutoSaveRuntime';

type TranscriptQuitTaskSnapshot = Pick<
  ReturnType<typeof useTranscriptRuntimeStore.getState>,
  'isRecording' | 'isPaused' | 'isCaptionMode' | 'processingStatus'
> &
  Pick<ReturnType<typeof useTranscriptSidecarStore.getState>, 'llmStates' | 'summaryStates'>;

type BatchQueueQuitTaskSnapshot = Pick<
  ReturnType<typeof useBatchQueueStore.getState>,
  'queueItems' | 'isQueueProcessing'
>;

function hasActiveLlmTasks(state: TranscriptQuitTaskSnapshot): boolean {
  return Object.values(state.llmStates).some(
    (llmState) => llmState.isTranslating || llmState.isPolishing || llmState.isRetranscribing
  );
}

function hasActiveSummaryTasks(state: TranscriptQuitTaskSnapshot): boolean {
  return Object.values(state.summaryStates).some((summaryState) => summaryState.isGenerating);
}

function hasActiveBatchQueueTasks(state: BatchQueueQuitTaskSnapshot): boolean {
  const hasProcessingItem = state.queueItems.some((item) => item.status === 'processing');
  const hasPendingItemWhileQueueRunning =
    state.isQueueProcessing && state.queueItems.some((item) => item.status === 'pending');

  return hasProcessingItem || hasPendingItemWhileQueueRunning;
}

const pendingQuitBlockingTasks = new Set<Promise<unknown>>();

export function trackQuitBlockingTask<T>(promise: Promise<T>): Promise<T> {
  const tracked = promise.finally(() => {
    pendingQuitBlockingTasks.delete(tracked);
  });
  pendingQuitBlockingTasks.add(tracked);
  return tracked;
}

export function hasActiveBackgroundQuitTasks(): boolean {
  return pendingQuitBlockingTasks.size > 0;
}

export function hasActiveFrontendQuitTasks(
  transcriptState: TranscriptQuitTaskSnapshot,
  batchQueueState: BatchQueueQuitTaskSnapshot,
  retranscribeQueueRunning = useRetranscribeQueueStore.getState().isRunning
): boolean {
  return (
    transcriptState.isRecording ||
    transcriptState.isPaused ||
    transcriptState.isCaptionMode ||
    transcriptState.processingStatus === 'processing' ||
    hasActiveLlmTasks(transcriptState) ||
    hasActiveSummaryTasks(transcriptState) ||
    hasActiveBatchQueueTasks(batchQueueState) ||
    retranscribeQueueRunning ||
    documentMutationCoordinator.hasActiveTasks() ||
    hasActiveBackgroundQuitTasks()
  );
}

export async function shouldWarnBeforeQuit(
  transcriptState: TranscriptQuitTaskSnapshot = {
    ...useTranscriptRuntimeStore.getState(),
    llmStates: useTranscriptSidecarStore.getState().llmStates,
    summaryStates: useTranscriptSidecarStore.getState().summaryStates,
  },
  batchQueueState: BatchQueueQuitTaskSnapshot = useBatchQueueStore.getState()
): Promise<boolean> {
  if (hasActiveFrontendQuitTasks(transcriptState, batchQueueState)) {
    return true;
  }

  try {
    if (await hasActiveDownloads()) {
      return true;
    }
  } catch (error) {
    logger.error('Failed to check downloads before quit:', error);
  }

  try {
    if (await hasActiveApiServerJobs()) {
      return true;
    }
  } catch (error) {
    logger.error('Failed to check API server jobs before quit:', error);
  }

  return false;
}

export async function runGuardedQuit(onExit: () => Promise<void>): Promise<boolean> {
  const shouldWarn = await shouldWarnBeforeQuit();

  if (shouldWarn) {
    // Restore the main window (and macOS Dock icon) only when confirmation is needed.
    await focusWindow('main').catch(() => {});
    const confirmed = await useDialogStore.getState().confirm(i18n.t('tray.quit_warning_message'), {
      title: i18n.t('tray.quit_warning_title'),
      variant: 'warning',
      confirmLabel: i18n.t('tray.quit_confirm'),
      cancelLabel: i18n.t('common.cancel'),
    });

    if (!confirmed) {
      return false;
    }
  }
  try {
    await Promise.allSettled([transcriptAutoSaveRuntime.flushPending(), flushConfigPersistence()]);
  } catch (error) {
    logger.error('Failed to flush pending data before quit:', error);
  }

  await onExit();
  return true;
}

export async function forceExitWithGuard(): Promise<boolean> {
  return runGuardedQuit(async () => {
    await forceExit();
  });
}
