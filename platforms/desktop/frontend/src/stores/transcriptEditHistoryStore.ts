import { create } from 'zustand';
import type { TranscriptSegment } from '../types/transcript';

const MAX_HISTORY_ENTRIES = 30;

export type TranscriptHistoryCaret = 'start' | 'end' | number;

export interface TranscriptHistoryEntry {
  segments: TranscriptSegment[];
  editingSegmentId: string | null;
  editingCaret?: TranscriptHistoryCaret;
  labelKey: string;
  labelDefault: string;
  labelParams?: Record<string, string | number>;
  timestamp: number;
}

interface SessionHistoryStack {
  sourceHistoryId: string | null;
  undo: TranscriptHistoryEntry[];
  redo: TranscriptHistoryEntry[];
}

interface TranscriptEditHistoryState {
  stacks: Record<string, SessionHistoryStack>;
  pushSnapshot: (
    sessionId: string,
    sourceHistoryId: string | null,
    entry: Omit<TranscriptHistoryEntry, 'segments' | 'timestamp'> & {
      segments: TranscriptSegment[];
    }
  ) => void;
  popUndo: (
    sessionId: string,
    sourceHistoryId: string | null,
    currentSegments: TranscriptSegment[],
    currentEditingSegmentId: string | null,
    currentEditingCaret?: TranscriptHistoryCaret
  ) => TranscriptHistoryEntry | null;
  popRedo: (
    sessionId: string,
    sourceHistoryId: string | null,
    currentSegments: TranscriptSegment[],
    currentEditingSegmentId: string | null,
    currentEditingCaret?: TranscriptHistoryCaret
  ) => TranscriptHistoryEntry | null;
  rekeySourceHistoryId: (sessionId: string, nextSourceHistoryId: string | null) => void;
  clearSession: (sessionId: string) => void;
  clearSessions: (sessionIds: ReadonlyArray<string>) => void;
}

function cloneSegments(segments: TranscriptSegment[]): TranscriptSegment[] {
  return structuredClone(segments);
}

function getScopedStack(
  stacks: Record<string, SessionHistoryStack>,
  sessionId: string,
  sourceHistoryId: string | null
): SessionHistoryStack {
  const existing = stacks[sessionId];
  if (existing && existing.sourceHistoryId === sourceHistoryId) {
    return existing;
  }
  return {
    sourceHistoryId,
    undo: [],
    redo: [],
  };
}

/**
 * Lightweight per-session document-level undo/redo stack for explicit transcript edits
 * (delete, merge, split, edit, translation edit, find & replace).
 */
export const useTranscriptEditHistoryStore = create<TranscriptEditHistoryState>((set, get) => ({
  stacks: {},

  pushSnapshot: (sessionId, sourceHistoryId, entry) => {
    const timestamp = Date.now();
    const snapshot: TranscriptHistoryEntry = {
      segments: cloneSegments(entry.segments),
      editingSegmentId: entry.editingSegmentId,
      editingCaret: entry.editingCaret,
      labelKey: entry.labelKey,
      labelDefault: entry.labelDefault,
      labelParams: entry.labelParams,
      timestamp,
    };

    set((state) => {
      const stack = getScopedStack(state.stacks, sessionId, sourceHistoryId);
      const nextUndo = [...stack.undo, snapshot].slice(-MAX_HISTORY_ENTRIES);
      return {
        stacks: {
          ...state.stacks,
          [sessionId]: {
            sourceHistoryId,
            undo: nextUndo,
            redo: [],
          },
        },
      };
    });
  },

  popUndo: (
    sessionId,
    sourceHistoryId,
    currentSegments,
    currentEditingSegmentId,
    currentEditingCaret
  ) => {
    const state = get();
    const stack = state.stacks[sessionId];
    if (!stack || stack.sourceHistoryId !== sourceHistoryId || stack.undo.length === 0) {
      return null;
    }

    const target = stack.undo[stack.undo.length - 1];
    const redoEntry: TranscriptHistoryEntry = {
      segments: cloneSegments(currentSegments),
      editingSegmentId: currentEditingSegmentId,
      editingCaret: currentEditingCaret,
      labelKey: target.labelKey,
      labelDefault: target.labelDefault,
      labelParams: target.labelParams,
      timestamp: Date.now(),
    };

    set({
      stacks: {
        ...state.stacks,
        [sessionId]: {
          sourceHistoryId,
          undo: stack.undo.slice(0, -1),
          redo: [...stack.redo, redoEntry].slice(-MAX_HISTORY_ENTRIES),
        },
      },
    });

    return {
      ...target,
      segments: cloneSegments(target.segments),
    };
  },

  popRedo: (
    sessionId,
    sourceHistoryId,
    currentSegments,
    currentEditingSegmentId,
    currentEditingCaret
  ) => {
    const state = get();
    const stack = state.stacks[sessionId];
    if (!stack || stack.sourceHistoryId !== sourceHistoryId || stack.redo.length === 0) {
      return null;
    }

    const target = stack.redo[stack.redo.length - 1];
    const undoEntry: TranscriptHistoryEntry = {
      segments: cloneSegments(currentSegments),
      editingSegmentId: currentEditingSegmentId,
      editingCaret: currentEditingCaret,
      labelKey: target.labelKey,
      labelDefault: target.labelDefault,
      labelParams: target.labelParams,
      timestamp: Date.now(),
    };

    set({
      stacks: {
        ...state.stacks,
        [sessionId]: {
          sourceHistoryId,
          undo: [...stack.undo, undoEntry].slice(-MAX_HISTORY_ENTRIES),
          redo: stack.redo.slice(0, -1),
        },
      },
    });

    return {
      ...target,
      segments: cloneSegments(target.segments),
    };
  },

  rekeySourceHistoryId: (sessionId, nextSourceHistoryId) => {
    if (!sessionId) return;
    set((state) => {
      const existing = state.stacks[sessionId];
      if (!existing || existing.sourceHistoryId === nextSourceHistoryId) {
        return state;
      }
      // Only migrate an unsaved draft stack (null -> saved id) or matching history id;
      // replacing one saved history id with another would mix unrelated documents.
      if (existing.sourceHistoryId !== null) {
        return state;
      }
      return {
        stacks: {
          ...state.stacks,
          [sessionId]: {
            ...existing,
            sourceHistoryId: nextSourceHistoryId,
          },
        },
      };
    });
  },

  clearSession: (sessionId) => {
    if (!sessionId) return;
    set((state) => {
      if (!(sessionId in state.stacks)) {
        return state;
      }
      const nextStacks = { ...state.stacks };
      delete nextStacks[sessionId];
      return {
        stacks: nextStacks,
      };
    });
  },

  clearSessions: (sessionIds) => {
    if (sessionIds.length === 0) return;
    set((state) => {
      let changed = false;
      const nextStacks = { ...state.stacks };
      for (const sessionId of sessionIds) {
        if (sessionId && sessionId in nextStacks) {
          delete nextStacks[sessionId];
          changed = true;
        }
      }
      return changed ? { stacks: nextStacks } : state;
    });
  },
}));
