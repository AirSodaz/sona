import type { LiveRecordingDraftHandle } from '../../services/historyService';
import { trackQuitBlockingTask } from '../../services/quitGuard';
import {
  createTaskTarget,
  resolveLatestSegmentsForTarget,
  runWithDocumentLock,
} from '../../services/task/taskTarget';
import { getAutoSaveLifecycleHooks } from '../../stores/autoSaveHooks';
import type { AppConfig } from '../../types/config';
import type { HistoryItem } from '../../types/history';
import type { TranscriptSegment } from '../../types/transcript';
import type {
  AudioRecorderLogger,
  RecordingHistorySaver,
  RecordingMetaState,
  RecordingPersistenceTranscriptState,
} from './types';

export function syncSavedRecordingMeta(
  transcriptState: RecordingMetaState,
  title: string,
  historyId: string,
  icon: string | undefined | null
): void {
  transcriptState.setSourceHistoryId(historyId);
  transcriptState.setTitle(title);
  transcriptState.setIcon(icon || null);
}

export function hasNonEmptyTranscriptSegments(segments: TranscriptSegment[]): boolean {
  return segments.some((segment) => segment.text.trim().length > 0);
}

export function getRecordedAudioExtension(mimeType: string): string {
  if (mimeType.includes('mp4')) return 'm4a';
  if (mimeType.includes('aac')) return 'aac';
  if (mimeType.includes('ogg')) return 'ogg';
  if (mimeType.includes('wav')) return 'wav';
  return 'webm';
}

interface CreateRecordingPersistenceArgs {
  logger: AudioRecorderLogger;
  history: RecordingHistorySaver;
  getTranscriptState: () => RecordingPersistenceTranscriptState;
  getActiveProjectId: () => string | null;
  addHistoryItem: (item: HistoryItem) => void;
  upsertHistoryItem: (item: HistoryItem) => void;
  removeHistoryItem: (id: string) => void;
  persistSummary: (historyId: string) => Promise<void>;
  postProcessSavedItem?: (
    historyId: string,
    segments: TranscriptSegment[],
    projectId?: string | null
  ) => Promise<TranscriptSegment[]>;
  commitTranscriptUpdate?: (historyId: string, segments: TranscriptSegment[]) => Promise<void>;
  annotateSegmentsForFile: (
    filePath: string,
    segments: TranscriptSegment[],
    config: AppConfig
  ) => Promise<TranscriptSegment[]>;
  syncSavedRecordingMeta: (
    title: string,
    historyId: string,
    icon: string | undefined | null
  ) => void;
  writeFile: (filePath: string, contents: Uint8Array) => Promise<void>;
  removeFile: (filePath: string) => Promise<void>;
  fileSrcFromPath: (filePath: string) => string;
  /** Late discard requests are re-checked at the commit point, not only at the stop decision. */
  shouldDiscard?: () => boolean;
}

export function createRecordingPersistence({
  logger,
  history,
  getTranscriptState,
  getActiveProjectId,
  addHistoryItem,
  upsertHistoryItem,
  removeHistoryItem,
  persistSummary,
  postProcessSavedItem,
  commitTranscriptUpdate,
  annotateSegmentsForFile,
  syncSavedRecordingMeta: syncMeta,
  writeFile,
  removeFile,
  fileSrcFromPath,
  shouldDiscard = () => false,
}: CreateRecordingPersistenceArgs) {
  async function persistSavedItem(
    newItem: HistoryItem,
    strategy: 'add' | 'upsert' = 'upsert',
    completedSegments?: TranscriptSegment[]
  ): Promise<void> {
    if (strategy === 'add') {
      addHistoryItem(newItem);
    } else {
      upsertHistoryItem(newItem);
    }
    if (completedSegments?.length) {
      getAutoSaveLifecycleHooks()?.rebaseline(newItem.id, completedSegments);
    }
    syncMeta(newItem.title, newItem.id, newItem.icon);
    await persistSummary(newItem.id);

    // Detach heavy LLM post-processing (Polish / Translate / Summary / Export) after the
    // recording draft has been archived and metadata/sidecar keys have been rekeyed so
    // `stopRecording()` settles Channel 1 immediately.
    if (completedSegments?.length && postProcessSavedItem) {
      const capturedProjectId = newItem.projectId ?? null;
      void trackQuitBlockingTask(
        postProcessSavedItem(newItem.id, completedSegments, capturedProjectId).catch((error) => {
          logger.error('[useAudioRecorder] Detached post-process pipeline failed:', error);
        })
      );
    }
  }

  function mergeSpeakerAnnotations(
    targetSegments: TranscriptSegment[],
    annotated: TranscriptSegment[]
  ): TranscriptSegment[] {
    const speakerMap = new Map(
      annotated.map((seg) => [
        seg.id,
        { speaker: seg.speaker, speakerAttribution: seg.speakerAttribution },
      ])
    );
    return targetSegments.map((seg) => {
      const spk = speakerMap.get(seg.id);
      if (!spk) {
        return seg;
      }
      return {
        ...seg,
        speaker: spk.speaker,
        speakerAttribution: spk.speakerAttribution,
      };
    });
  }

  async function applyBackgroundSpeakerAnnotation(
    sessionId: string,
    filePath: string,
    initialSegments: TranscriptSegment[]
  ): Promise<void> {
    try {
      const transcriptState = getTranscriptState();
      // Keep heavy speaker embedding / diarization inference outside Channel 3 so the user
      // can immediately edit segments or start reading without blocking the editor.
      const annotated = await annotateSegmentsForFile(
        filePath,
        initialSegments,
        transcriptState.config
      );
      if (!annotated || annotated === initialSegments) {
        return;
      }

      const target = createTaskTarget({ sessionId, historyId: sessionId });
      await runWithDocumentLock(
        target,
        { taskType: 'speakerAnnotation', lockEditor: false },
        async () => {
          const latestSegments = await resolveLatestSegmentsForTarget(target, initialSegments, {
            loadTranscript: history.loadTranscript,
          });
          const merged = mergeSpeakerAnnotations(latestSegments, annotated);

          if (commitTranscriptUpdate) {
            await commitTranscriptUpdate(sessionId, merged);
            return;
          }

          const currentTranscriptState = getTranscriptState();
          if (currentTranscriptState.setSegmentsForSession) {
            currentTranscriptState.setSegmentsForSession(sessionId, merged);
          } else if (currentTranscriptState.activeSessionId === sessionId) {
            currentTranscriptState.setSegments(merged);
          }

          if (history.updateTranscript) {
            const updatedItem = await history.updateTranscript(sessionId, merged);
            upsertHistoryItem(updatedItem);
          }
        }
      );
    } catch (error) {
      logger.warn('[useAudioRecorder] Failed to annotate speaker labels in background:', error);
    }
  }

  async function writeRecordedBlobToPath(blob: Blob, filePath: string): Promise<void> {
    const contents = new Uint8Array(await blob.arrayBuffer());
    await writeFile(filePath, contents);
  }

  async function createLiveRecordingDraft(
    audioExtension: string,
    id?: string
  ): Promise<LiveRecordingDraftHandle> {
    const draft = await history.createLiveRecordingDraft(
      audioExtension,
      getActiveProjectId(),
      'system:mic',
      id
    );
    await persistSavedItem(draft.item, 'add');
    return draft;
  }

  async function discardLiveRecordingDraft(draft: LiveRecordingDraftHandle): Promise<void> {
    await history.discardLiveRecordingDraft(draft.item.id);
    removeHistoryItem(draft.item.id);
  }

  async function discardPersistedDraft(
    draft: LiveRecordingDraftHandle,
    audioPath?: string | null
  ): Promise<void> {
    if (audioPath) {
      try {
        await removeFile(audioPath);
      } catch (error) {
        logger.warn('[useAudioRecorder] Failed to delete discarded recording audio:', error);
      }
    }
    await discardLiveRecordingDraft(draft);
  }

  async function persistBrowserRecording(
    draft: LiveRecordingDraftHandle,
    blob: Blob,
    duration: number
  ): Promise<boolean> {
    const transcriptState = getTranscriptState();
    const segments = transcriptState.segments;

    if (!hasNonEmptyTranscriptSegments(segments) || shouldDiscard()) {
      await discardPersistedDraft(draft);
      return false;
    }

    try {
      await writeRecordedBlobToPath(blob, draft.audioAbsolutePath);
      // A discard that lands while the blob is written must still win over the save.
      if (shouldDiscard()) {
        await discardPersistedDraft(draft, draft.audioAbsolutePath);
        return false;
      }
      transcriptState.setAudioUrl(fileSrcFromPath(draft.audioAbsolutePath));

      const newItem = await history.completeLiveRecordingDraft(draft.item.id, segments, duration);
      await persistSavedItem(newItem, 'upsert', segments);
      void trackQuitBlockingTask(
        applyBackgroundSpeakerAnnotation(draft.item.id, draft.audioAbsolutePath, segments)
      );
      return true;
    } catch (error) {
      logger.error('[useAudioRecorder] Failed to persist browser recording draft:', error);
      throw error;
    }
  }

  async function persistNativeRecording(
    draft: LiveRecordingDraftHandle,
    savedWavPath: string,
    duration: number
  ): Promise<boolean> {
    const transcriptState = getTranscriptState();
    const segments = transcriptState.segments;

    if (hasNonEmptyTranscriptSegments(segments)) {
      // Re-check at the commit point: a discard requested after the stop decision must win.
      if (shouldDiscard()) {
        await discardPersistedDraft(draft, savedWavPath);
        return false;
      }
      if (savedWavPath) {
        transcriptState.setAudioUrl(fileSrcFromPath(savedWavPath));
      }
      const newItem = await history.completeLiveRecordingDraft(draft.item.id, segments, duration);
      await persistSavedItem(newItem, 'upsert', segments);
      if (savedWavPath) {
        void trackQuitBlockingTask(
          applyBackgroundSpeakerAnnotation(draft.item.id, savedWavPath, segments)
        );
      }
      return true;
    }

    if (savedWavPath) {
      logger.info('[useAudioRecorder] Empty transcript, deleting unsaved WAV file:', savedWavPath);
      try {
        await removeFile(savedWavPath);
      } catch (error) {
        logger.error('[useAudioRecorder] Failed to delete empty WAV file:', error);
      }
    }
    await discardLiveRecordingDraft(draft);
    return false;
  }

  return {
    createLiveRecordingDraft,
    discardLiveRecordingDraft,
    persistBrowserRecording,
    persistNativeRecording,
  };
}
