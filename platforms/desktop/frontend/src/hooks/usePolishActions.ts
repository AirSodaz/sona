import { useEffect, useState } from 'react';
import { useBoundSessionId } from '../contexts/TranscriptSessionContext';
import { getFeatureLlmConfig, isLlmConfigComplete } from '../services/llm/configUtils';
import { polishService } from '../services/polishService';
import { useDialogStore } from '../stores/dialogStore';
import { useEffectiveConfigStore } from '../stores/effectiveConfigStore';
import { useHistoryStore } from '../stores/historyStore';
import { setSegmentsForSession } from '../stores/transcriptCoordinator';
import { useTranscriptSessionStore } from '../stores/transcriptSessionStore';
import { resolveSidecarKey } from '../stores/transcriptSidecarState';
import { useTranscriptSidecarStore } from '../stores/transcriptSidecarStore';
import { useTranscriptStore } from '../stores/transcriptStore';
import type { TranscriptSegment } from '../types/transcript';

export function usePolishActions() {
  const boundSessionId = useBoundSessionId();
  const showError = useDialogStore((state) => state.showError);
  const config = useEffectiveConfigStore((state) => state.config);
  const segments = useTranscriptSessionStore((state) => state.segments);
  const sourceHistoryId = useTranscriptSessionStore((state) => state.sourceHistoryId);
  const sidecarKey = resolveSidecarKey(boundSessionId, sourceHistoryId);

  const llmState = useTranscriptSidecarStore((state) => state.llmStates[sidecarKey]) || {
    isPolishing: false,
    polishProgress: 0,
    isRetranscribing: false,
    retranscribeProgress: 0,
  };
  const { isPolishing, polishProgress, isRetranscribing } = llmState;

  const [undoBySession, setUndoBySession] = useState<
    Record<string, TranscriptSegment[] | null | undefined>
  >({});
  const [redoBySession, setRedoBySession] = useState<
    Record<string, TranscriptSegment[] | null | undefined>
  >({});
  const undoSegments = undoBySession[boundSessionId] ?? null;
  const redoSegments = redoBySession[boundSessionId] ?? null;

  const setUndoSegments = (next: TranscriptSegment[] | null) => {
    setUndoBySession((prev) => ({ ...prev, [boundSessionId]: next }));
  };
  const setRedoSegments = (next: TranscriptSegment[] | null) => {
    setRedoBySession((prev) => ({ ...prev, [boundSessionId]: next }));
  };

  useEffect(() => {
    const addListener = useHistoryStore.getState().addTranscriptUpdateListener;
    if (typeof addListener !== 'function') {
      return;
    }
    return addListener((updatedHistoryId) => {
      const sessions = useTranscriptStore.getState().sessions;
      const affectedSessionIds = new Set<string>();
      for (const [sessionId, session] of Object.entries(sessions)) {
        if (sessionId === updatedHistoryId || session.sourceHistoryId === updatedHistoryId) {
          affectedSessionIds.add(sessionId);
        }
      }
      if (affectedSessionIds.size === 0) {
        return;
      }
      const clearAffected = (prev: Record<string, TranscriptSegment[] | null | undefined>) => {
        let changed = false;
        const next = { ...prev };
        for (const id of affectedSessionIds) {
          if (id in next && next[id] != null) {
            next[id] = null;
            changed = true;
          }
        }
        return changed ? next : prev;
      };
      setUndoBySession(clearAffected);
      setRedoBySession(clearAffected);
    });
  }, []);

  const handleStartPolish = async (onPreStart?: () => void) => {
    if (isPolishing) return;

    const llm = getFeatureLlmConfig(config, 'polish');
    if (!isLlmConfigComplete(llm)) {
      await showError({
        code: 'config.polish_model_missing',
        messageKey: 'errors.config.polish_model_missing',
        showCause: false,
      });
      return;
    }

    // Save current segments for undo scoped to the launching session
    setUndoSegments(JSON.parse(JSON.stringify(segments)));
    setRedoSegments(null);

    if (onPreStart) onPreStart();

    try {
      await polishService.polishTranscript({ sessionId: boundSessionId });
    } catch (error) {
      await showError({
        code: 'polish.failed',
        messageKey: 'errors.polish.failed',
        cause: error,
      });
    }
  };

  const handleUndoPolish = (onSuccess?: () => void) => {
    if (undoSegments) {
      // Save current state for redo
      setRedoSegments(JSON.parse(JSON.stringify(segments)));

      setSegmentsForSession(boundSessionId, undoSegments);
      setUndoSegments(null);
      if (onSuccess) onSuccess();
    }
  };

  const handleRedoPolish = (onSuccess?: () => void) => {
    if (redoSegments) {
      // Save current state (original) back to undo
      setUndoSegments(JSON.parse(JSON.stringify(segments)));

      setSegmentsForSession(boundSessionId, redoSegments);
      setRedoSegments(null);
      if (onSuccess) onSuccess();
    }
  };

  return {
    isPolishing,
    polishProgress,
    isRetranscribing,
    undoSegments,
    redoSegments,
    handleStartPolish,
    handleUndoPolish,
    handleRedoPolish,
  };
}
