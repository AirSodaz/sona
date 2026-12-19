import type { LexicalEditor } from 'lexical';
import { type TranscriptStore, useTranscriptStore } from './transcriptStore';

type ActiveEditorListener = (editor: LexicalEditor | null) => void;

export interface ActiveEditorOwner {
  sessionId: string | null;
  segmentId: string | null;
}

interface ActiveEditorEntry {
  editor: LexicalEditor;
  sessionId: string | null;
  segmentId: string | null;
}

let activeEditorEntry: ActiveEditorEntry | null = null;
const activeEditorListeners = new Set<ActiveEditorListener>();

function notifyActiveEditorListeners(): void {
  const editor = activeEditorEntry?.editor ?? null;
  for (const listener of activeEditorListeners) {
    listener(editor);
  }
}

/** Stores the active LexicalEditor instance (and optional session/segment owner) for toolbar ↔ editor communication. */
export function setActiveEditor(editor: LexicalEditor | null, owner?: ActiveEditorOwner): void {
  if (!editor) {
    if (activeEditorEntry === null) {
      return;
    }
    activeEditorEntry = null;
    notifyActiveEditorListeners();
    return;
  }

  const nextSessionId = owner?.sessionId ?? null;
  const nextSegmentId = owner?.segmentId ?? null;
  if (
    activeEditorEntry?.editor === editor &&
    activeEditorEntry.sessionId === nextSessionId &&
    activeEditorEntry.segmentId === nextSegmentId
  ) {
    return;
  }

  activeEditorEntry = {
    editor,
    sessionId: nextSessionId,
    segmentId: nextSegmentId,
  };
  notifyActiveEditorListeners();
}

/** Clears the active LexicalEditor instance, ensuring it is only cleared if the current active editor matches expectedEditor (or if expectedEditor is omitted). */
export function clearActiveEditor(expectedEditor?: LexicalEditor | null): void {
  if (!expectedEditor || activeEditorEntry?.editor === expectedEditor) {
    if (activeEditorEntry === null) {
      return;
    }
    activeEditorEntry = null;
    notifyActiveEditorListeners();
  }
}

/** Returns the currently focused LexicalEditor instance, if any. */
export function getActiveEditor(): LexicalEditor | null {
  return activeEditorEntry?.editor ?? null;
}

/** Returns the currently focused LexicalEditor only when it belongs to the expected session/segment. */
export function getActiveEditorForOwner(
  sessionId: string | null,
  segmentId: string | null
): LexicalEditor | null {
  if (!activeEditorEntry || !segmentId) {
    return null;
  }
  if (activeEditorEntry.segmentId !== null && activeEditorEntry.segmentId !== segmentId) {
    return null;
  }
  if (
    sessionId !== null &&
    activeEditorEntry.sessionId !== null &&
    activeEditorEntry.sessionId !== sessionId
  ) {
    return null;
  }
  return activeEditorEntry.editor;
}

/** Returns the active LexicalEditor along with its owning session/segment metadata. */
export function getActiveEditorEntry(): ActiveEditorEntry | null {
  return activeEditorEntry;
}

let pendingEditorCaret: {
  sessionId: string | null;
  segmentId: string;
  caret: 'start' | 'end' | number;
} | null = null;

/** Records the desired initial caret position for the next SegmentEditor mount. */
export function setPendingEditorCaret(
  segmentId: string,
  caret: 'start' | 'end' | number,
  sessionId?: string | null
): void {
  pendingEditorCaret = { sessionId: sessionId ?? null, segmentId, caret };
}

function matchesPendingCaret(segmentId: string, sessionId?: string | null): boolean {
  if (!pendingEditorCaret || pendingEditorCaret.segmentId !== segmentId) {
    return false;
  }
  if (
    sessionId !== undefined &&
    sessionId !== null &&
    pendingEditorCaret.sessionId !== null &&
    pendingEditorCaret.sessionId !== sessionId
  ) {
    return false;
  }
  return true;
}

/** Reads the pending initial caret for a segment, falling back to `defaultCaret`. */
export function getPendingEditorCaret(
  segmentId: string,
  defaultCaret: 'start' | 'end' | number = 'end',
  sessionId?: string | null
): 'start' | 'end' | number {
  if (matchesPendingCaret(segmentId, sessionId) && pendingEditorCaret) {
    return pendingEditorCaret.caret;
  }
  return defaultCaret;
}

/** Reads and clears the pending initial caret for a segment, falling back to `defaultCaret`. */
export function consumePendingEditorCaret(
  segmentId: string,
  defaultCaret: 'start' | 'end' | number = 'end',
  sessionId?: string | null
): 'start' | 'end' | number {
  if (matchesPendingCaret(segmentId, sessionId) && pendingEditorCaret) {
    const caret = pendingEditorCaret.caret;
    pendingEditorCaret = null;
    return caret;
  }
  return defaultCaret;
}

/** Subscribes to active LexicalEditor mount, switch, and clear events. */
export function subscribeActiveEditor(listener: ActiveEditorListener): () => void {
  activeEditorListeners.add(listener);
  return () => {
    activeEditorListeners.delete(listener);
  };
}

export const transcriptRuntimeStore = {
  getState: () => useTranscriptStore.getState(),
  setState: useTranscriptStore.setState,
  subscribe: useTranscriptStore.subscribe,
};

export const useTranscriptRuntimeStore = Object.assign(
  <T>(selector: (state: TranscriptStore) => T) => {
    return useTranscriptStore(selector);
  },
  transcriptRuntimeStore
);
