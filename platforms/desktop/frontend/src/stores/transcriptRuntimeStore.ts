import type { LexicalEditor } from 'lexical';
import { type TranscriptStore, useTranscriptStore } from './transcriptStore';

type ActiveEditorListener = (editor: LexicalEditor | null) => void;

let activeLexicalEditor: LexicalEditor | null = null;
const activeEditorListeners = new Set<ActiveEditorListener>();

function notifyActiveEditorListeners(): void {
  for (const listener of activeEditorListeners) {
    listener(activeLexicalEditor);
  }
}

/** Stores the active LexicalEditor instance for toolbar ↔ editor communication without polluting reactive store state. */
export function setActiveEditor(editor: LexicalEditor | null): void {
  if (activeLexicalEditor === editor) {
    return;
  }
  activeLexicalEditor = editor;
  notifyActiveEditorListeners();
}

/** Clears the active LexicalEditor instance, ensuring it is only cleared if the current active editor matches expectedEditor (or if expectedEditor is omitted). */
export function clearActiveEditor(expectedEditor?: LexicalEditor | null): void {
  if (!expectedEditor || activeLexicalEditor === expectedEditor) {
    if (activeLexicalEditor === null) {
      return;
    }
    activeLexicalEditor = null;
    notifyActiveEditorListeners();
  }
}

/** Returns the currently focused LexicalEditor instance, if any. */
export function getActiveEditor(): LexicalEditor | null {
  return activeLexicalEditor;
}

let pendingEditorCaret: { segmentId: string; caret: 'start' | 'end' | number } | null = null;

/** Records the desired initial caret position for the next SegmentEditor mount. */
export function setPendingEditorCaret(segmentId: string, caret: 'start' | 'end' | number): void {
  pendingEditorCaret = { segmentId, caret };
}

/** Reads the pending initial caret for a segment, falling back to `defaultCaret`. */
export function getPendingEditorCaret(
  segmentId: string,
  defaultCaret: 'start' | 'end' | number = 'end'
): 'start' | 'end' | number {
  if (pendingEditorCaret?.segmentId === segmentId) {
    return pendingEditorCaret.caret;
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
