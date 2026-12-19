import { create } from 'zustand';
import type { TranscriptSegment } from '../types/transcript';

const MAX_HISTORY_ENTRIES = 30;

export interface TranscriptHistoryEntry {
  segments: TranscriptSegment[];
  editingSegmentId: string | null;
  labelKey: string;
  labelDefault: string;
  labelParams?: Record<string, string | number>;
  timestamp: number;
}

export interface EditorUndoToast {
  id: number;
  sessionId: string;
  sourceHistoryId: string | null;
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
  toast: EditorUndoToast | null;
  pushSnapshot: (
    sessionId: string,
    sourceHistoryId: string | null,
    entry: Omit<TranscriptHistoryEntry, 'segments' | 'timestamp'> & {
      segments: TranscriptSegment[];
    },
    options?: { showToast?: boolean }
  ) => void;
  popUndo: (
    sessionId: string,
    sourceHistoryId: string | null,
    currentSegments: TranscriptSegment[],
    currentEditingSegmentId: string | null
  ) => TranscriptHistoryEntry | null;
  popRedo: (
    sessionId: string,
    sourceHistoryId: string | null,
    currentSegments: TranscriptSegment[],
    currentEditingSegmentId: string | null
  ) => TranscriptHistoryEntry | null;
  clearSession: (sessionId: string) => void;
  dismissToast: (toastId?: number) => void;
}

let nextToastId = 1;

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
  toast: null,

  pushSnapshot: (sessionId, sourceHistoryId, entry, options) => {
    const timestamp = Date.now();
    const clonedSegments = cloneSegments(entry.segments);
    const snapshot: TranscriptHistoryEntry = {
      segments: clonedSegments,
      editingSegmentId: entry.editingSegmentId,
      labelKey: entry.labelKey,
      labelDefault: entry.labelDefault,
      labelParams: entry.labelParams,
      timestamp,
    };

    const toast: EditorUndoToast | null = options?.showToast
      ? {
          id: nextToastId++,
          sessionId,
          sourceHistoryId,
          labelKey: entry.labelKey,
          labelDefault: entry.labelDefault,
          labelParams: entry.labelParams,
          timestamp,
        }
      : get().toast;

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
        toast,
      };
    });
  },

  popUndo: (sessionId, sourceHistoryId, currentSegments, currentEditingSegmentId) => {
    const state = get();
    const stack = state.stacks[sessionId];
    if (!stack || stack.sourceHistoryId !== sourceHistoryId || stack.undo.length === 0) {
      return null;
    }

    const target = stack.undo[stack.undo.length - 1];
    const redoEntry: TranscriptHistoryEntry = {
      segments: cloneSegments(currentSegments),
      editingSegmentId: currentEditingSegmentId,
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
      toast: state.toast?.sessionId === sessionId ? null : state.toast,
    });

    return {
      ...target,
      segments: cloneSegments(target.segments),
    };
  },

  popRedo: (sessionId, sourceHistoryId, currentSegments, currentEditingSegmentId) => {
    const state = get();
    const stack = state.stacks[sessionId];
    if (!stack || stack.sourceHistoryId !== sourceHistoryId || stack.redo.length === 0) {
      return null;
    }

    const target = stack.redo[stack.redo.length - 1];
    const undoEntry: TranscriptHistoryEntry = {
      segments: cloneSegments(currentSegments),
      editingSegmentId: currentEditingSegmentId,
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
      toast: state.toast?.sessionId === sessionId ? null : state.toast,
    });

    return {
      ...target,
      segments: cloneSegments(target.segments),
    };
  },

  clearSession: (sessionId) => {
    set((state) => {
      const nextStacks = { ...state.stacks };
      delete nextStacks[sessionId];
      return {
        stacks: nextStacks,
        toast: state.toast?.sessionId === sessionId ? null : state.toast,
      };
    });
  },

  dismissToast: (toastId) => {
    set((state) => {
      if (toastId !== undefined && state.toast?.id !== toastId) {
        return state;
      }
      return { toast: null };
    });
  },
}));
