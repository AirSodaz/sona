import { $generateHtmlFromNodes, $generateNodesFromDOM } from '@lexical/html';
import { type InitialConfigType, LexicalComposer } from '@lexical/react/LexicalComposer';
import { useLexicalComposerContext } from '@lexical/react/LexicalComposerContext';
import { ContentEditable } from '@lexical/react/LexicalContentEditable';
import { LexicalErrorBoundary } from '@lexical/react/LexicalErrorBoundary';
import { HistoryPlugin } from '@lexical/react/LexicalHistoryPlugin';
import { OnChangePlugin } from '@lexical/react/LexicalOnChangePlugin';
import { RichTextPlugin } from '@lexical/react/LexicalRichTextPlugin';
import {
  $createRangeSelection,
  $getRoot,
  $setSelection,
  COMMAND_PRIORITY_HIGH,
  type EditorState,
  FORMAT_TEXT_COMMAND,
  HISTORY_MERGE_TAG,
  KEY_BACKSPACE_COMMAND,
  KEY_ENTER_COMMAND,
  KEY_ESCAPE_COMMAND,
  type LexicalEditor,
  SELECTION_CHANGE_COMMAND,
} from 'lexical';
import type React from 'react';
import { useCallback, useEffect, useMemo, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { isAnyDialogOpen, useDialogStore } from '../../stores/dialogStore';
import { clearActiveEditor, setActiveEditor } from '../../stores/transcriptRuntimeStore';
import { convertOldFormatToLexical } from '../../utils/dataMigrationUtils';
import { $splitCurrentBlockToHtml } from '../../utils/lexicalSplitUtils';
import { logger } from '../../utils/logger';
import {
  hasTranscriptHtmlChanged,
  isLexicalCaretAtBlockStart,
} from '../../utils/transcriptEditorUtils';
import { SegmentEditorContextMenuPlugin } from './context-menu/SegmentEditorContextMenuPlugin';

export type EditorInitialCaret = 'start' | 'end' | number;

const KEEP_EDITING_ON_BLUR_SELECTOR = '.editor-toolbar, .audio-player, .search-ui-container';
const MERGE_ARM_TIMEOUT_MS = 1500;
const MODIFIER_ONLY_KEYS = new Set(['Shift', 'Control', 'Alt', 'Meta']);

interface ActiveEditorPluginProps {
  onReady: (editor: LexicalEditor) => void;
}

function ActiveEditorPlugin({ onReady }: ActiveEditorPluginProps): null {
  const [editor] = useLexicalComposerContext();

  useEffect(() => {
    onReady(editor);
    return () => {
      clearActiveEditor(editor);
    };
  }, [editor, onReady]);

  return null;
}

function applyInitialCaretSelection(initialCaret: EditorInitialCaret): void {
  const root = $getRoot();
  if (initialCaret === 'start') {
    root.selectStart();
    return;
  }

  if (initialCaret === 'end') {
    root.selectEnd();
    return;
  }

  const targetOffset = Math.max(0, initialCaret);
  const textNodes = root.getAllTextNodes();
  if (textNodes.length === 0) {
    root.selectEnd();
    return;
  }

  let cursor = 0;
  for (const textNode of textNodes) {
    const size = textNode.getTextContentSize();
    if (targetOffset <= cursor + size) {
      const offset = Math.max(0, targetOffset - cursor);
      const selection = $createRangeSelection();
      selection.anchor.set(textNode.getKey(), offset, 'text');
      selection.focus.set(textNode.getKey(), offset, 'text');
      $setSelection(selection);
      return;
    }
    cursor += size;
  }

  root.selectEnd();
}

interface AutoFocusCaretPluginProps {
  initialCaret: EditorInitialCaret;
}

function AutoFocusCaretPlugin({ initialCaret }: AutoFocusCaretPluginProps): null {
  const [editor] = useLexicalComposerContext();
  const hasFocusedRef = useRef(false);

  useEffect(() => {
    if (hasFocusedRef.current) return;
    hasFocusedRef.current = true;

    const rootElement = editor.getRootElement();
    if (rootElement) {
      rootElement.focus({ preventScroll: true });
    }

    editor.update(
      () => {
        applyInitialCaretSelection(initialCaret);
      },
      { discrete: true, tag: HISTORY_MERGE_TAG }
    );
  }, [editor, initialCaret]);

  return null;
}

interface SegmentEditorCommandsPluginProps {
  canMergeWithPrev: boolean;
  onSaveExit: () => void;
  onSplitAtCaret: (editor: LexicalEditor) => void;
  onSaveAndNavigate: (direction: 'next' | 'prev') => void;
  onEscape: () => void;
  onBackspaceAtStart: () => void;
  onCaretMovedFromStart: () => void;
}

/**
 * Intercepts Enter / Shift+Enter / Ctrl+Enter / Escape / Backspace at high Lexical priority:
 * - Enter splits the segment at the caret (no-op at boundaries so no stray empty segment/linebreak is inserted).
 * - Shift+Enter saves and exits editing.
 * - Ctrl/Cmd+Enter saves and jumps to next (with Shift: previous) finalized segment.
 * - Escape triggers discard confirmation when dirty instead of Lexical's default editor.blur().
 * - Double Backspace at block start merges with the previous segment when eligible.
 */
function SegmentEditorCommandsPlugin({
  canMergeWithPrev,
  onSaveExit,
  onSplitAtCaret,
  onSaveAndNavigate,
  onEscape,
  onBackspaceAtStart,
  onCaretMovedFromStart,
}: SegmentEditorCommandsPluginProps): null {
  const [editor] = useLexicalComposerContext();

  useEffect(() => {
    const unregisterEnter = editor.registerCommand(
      KEY_ENTER_COMMAND,
      (event) => {
        if (event?.isComposing) {
          return true;
        }
        if (event && (event.ctrlKey || event.metaKey)) {
          event.preventDefault();
          event.stopPropagation();
          onSaveAndNavigate(event.shiftKey ? 'prev' : 'next');
          return true;
        }
        if (event?.shiftKey) {
          event.preventDefault();
          event.stopPropagation();
          onSaveExit();
          return true;
        }
        event?.preventDefault();
        event?.stopPropagation();
        onSplitAtCaret(editor);
        return true;
      },
      COMMAND_PRIORITY_HIGH
    );

    const unregisterEscape = editor.registerCommand(
      KEY_ESCAPE_COMMAND,
      (event) => {
        if (event?.isComposing) {
          return true;
        }
        event?.preventDefault();
        event?.stopPropagation();
        onEscape();
        return true;
      },
      COMMAND_PRIORITY_HIGH
    );

    const unregisterBackspace = editor.registerCommand(
      KEY_BACKSPACE_COMMAND,
      (event) => {
        if (!canMergeWithPrev || event?.isComposing) {
          return false;
        }
        if (isLexicalCaretAtBlockStart()) {
          event?.preventDefault();
          event?.stopPropagation();
          onBackspaceAtStart();
          return true;
        }
        onCaretMovedFromStart();
        return false;
      },
      COMMAND_PRIORITY_HIGH
    );

    const unregisterSelection = editor.registerCommand(
      SELECTION_CHANGE_COMMAND,
      () => {
        if (!isLexicalCaretAtBlockStart()) {
          onCaretMovedFromStart();
        }
        return false;
      },
      COMMAND_PRIORITY_HIGH
    );

    return () => {
      unregisterEnter();
      unregisterEscape();
      unregisterBackspace();
      unregisterSelection();
    };
  }, [
    canMergeWithPrev,
    editor,
    onBackspaceAtStart,
    onCaretMovedFromStart,
    onEscape,
    onSaveAndNavigate,
    onSaveExit,
    onSplitAtCaret,
  ]);

  return null;
}

/** Props for SegmentEditor. */
export interface SegmentEditorProps {
  segmentId: string;
  /** Initial segment.text — can be old format (<b>/<i>/<u>) or Lexical HTML. */
  initialHtml: string;
  /** Initial caret placement when entering edit mode. Defaults to 'end'. */
  initialCaret?: EditorInitialCaret;
  /** Whether double-Backspace at segment start can merge with the previous segment. */
  canMergeWithPrev?: boolean;
  /** Called on Shift+Enter or blur with the serialized HTML. */
  onSave: (html: string) => void;
  /** Called on Ctrl/Cmd+Enter (next) or Ctrl/Cmd+Shift+Enter (prev). */
  onSaveAndNavigate?: (html: string, direction: 'next' | 'prev') => void;
  /** Called on confirmed Escape cancel — discard edits without saving. */
  onCancel: () => void;
  /** Called on Enter at an interior caret — split into two segments. */
  onSplit: (leftHtml: string, rightHtml: string) => void;
  /** Called on double Backspace at segment start — merge into the previous segment. */
  onMergeWithPrev?: (currentHtml: string) => void;
  /** Notifies parent when merge-with-previous is armed (1st Backspace pressed). */
  onMergeArmChange?: (armed: boolean) => void;
}

/**
 * Lexical-based rich text editor for a single transcript segment.
 * Supports bold, italic, underline, strikethrough, code, undo/redo,
 * Enter-to-split, double-Backspace merge with previous, and dirty-aware Escape confirmation.
 */
export function SegmentEditor({
  segmentId,
  initialHtml,
  initialCaret = 'end',
  canMergeWithPrev = false,
  onSave,
  onSaveAndNavigate,
  onCancel,
  onSplit,
  onMergeWithPrev,
  onMergeArmChange,
}: SegmentEditorProps): React.JSX.Element {
  const { t } = useTranslation();
  const editorRef = useRef<LexicalEditor | null>(null);
  const mountedRef = useRef(true);
  const isContextMenuOpenRef = useRef(false);
  const isWindowBlurredRef = useRef(false);
  const isCancelledRef = useRef(false);
  const isConfirmingDiscardRef = useRef(false);
  const isMergeArmedRef = useRef(false);
  const mergeArmTimerRef = useRef<number | null>(null);

  const disarmMerge = useCallback(() => {
    if (mergeArmTimerRef.current !== null) {
      window.clearTimeout(mergeArmTimerRef.current);
      mergeArmTimerRef.current = null;
    }
    if (isMergeArmedRef.current) {
      isMergeArmedRef.current = false;
      onMergeArmChange?.(false);
    }
  }, [onMergeArmChange]);

  useEffect(() => {
    mountedRef.current = true;
    const handleWindowBlur = () => {
      isWindowBlurredRef.current = true;
      disarmMerge();
    };
    const handleWindowFocus = () => {
      isWindowBlurredRef.current = false;
    };

    window.addEventListener('blur', handleWindowBlur);
    window.addEventListener('focus', handleWindowFocus);
    return () => {
      mountedRef.current = false;
      if (mergeArmTimerRef.current !== null) {
        window.clearTimeout(mergeArmTimerRef.current);
        mergeArmTimerRef.current = null;
      }
      isMergeArmedRef.current = false;
      onMergeArmChange?.(false);
      window.removeEventListener('blur', handleWindowBlur);
      window.removeEventListener('focus', handleWindowFocus);
      clearActiveEditor(editorRef.current);
    };
  }, [disarmMerge, onMergeArmChange]);

  // Detect and convert old format (<b>/<i>/<u>) to Lexical format
  const lexicalHtml = useMemo(() => convertOldFormatToLexical(initialHtml), [initialHtml]);

  const initialConfig = useMemo<InitialConfigType>(
    () => ({
      namespace: `Segment-${segmentId}`,
      editorState: (editor: LexicalEditor) => {
        editorRef.current = editor;
        const dom = new DOMParser().parseFromString(lexicalHtml, 'text/html');
        const nodes = $generateNodesFromDOM(editor, dom);
        const root = $getRoot();
        root.clear();
        for (const node of nodes) {
          root.append(node);
        }
        applyInitialCaretSelection(initialCaret);
      },
      theme: {
        text: {
          bold: 'editor-bold',
          italic: 'editor-italic',
          underline: 'editor-underline',
          strikethrough: 'editor-strikethrough',
          underlineStrikethrough: 'editor-underline-strikethrough',
          code: 'editor-code',
        },
      },
      onError: (error: Error) => {
        logger.error('[SegmentEditor] Lexical error:', error);
      },
    }),
    [initialCaret, lexicalHtml, segmentId]
  );

  const handleActiveEditor = useCallback((editor: LexicalEditor) => {
    editorRef.current = editor;
    setActiveEditor(editor);
  }, []);

  const handleEditorReady = useCallback(
    (_editorState: EditorState, editor: LexicalEditor) => handleActiveEditor(editor),
    [handleActiveEditor]
  );

  /** Serializes current editor state to HTML. */
  const getHtml = useCallback((): string => {
    const editor = editorRef.current;
    if (!editor) return lexicalHtml;
    let html = lexicalHtml;
    editor.read(() => {
      html = $generateHtmlFromNodes(editor);
    });
    return html;
  }, [lexicalHtml]);

  const handleKeyDown = useCallback(
    (e: React.KeyboardEvent) => {
      if (e.nativeEvent.isComposing) {
        return;
      }

      if (e.key !== 'Backspace' && !MODIFIER_ONLY_KEYS.has(e.key)) {
        disarmMerge();
      }

      if (
        (e.ctrlKey || e.metaKey) &&
        e.shiftKey &&
        (e.key.toLowerCase() === 's' || e.code === 'KeyS')
      ) {
        e.preventDefault();
        e.stopPropagation();
        const editor = editorRef.current;
        if (editor) {
          editor.dispatchCommand(FORMAT_TEXT_COMMAND, 'strikethrough');
        }
      }
      // Enter, Shift+Enter, Ctrl/Cmd+Enter, Escape, and Backspace-at-start are handled in
      // SegmentEditorCommandsPlugin at COMMAND_PRIORITY_HIGH so they run once and before
      // RichTextPlugin inserts line breaks or blurs on Escape.
    },
    [disarmMerge]
  );

  const handleCommit = useCallback(() => {
    disarmMerge();
    onSave(getHtml());
  }, [disarmMerge, onSave, getHtml]);

  const handleSaveAndNavigateCommand = useCallback(
    (direction: 'next' | 'prev') => {
      disarmMerge();
      const html = getHtml();
      if (onSaveAndNavigate) {
        onSaveAndNavigate(html, direction);
      } else {
        onSave(html);
      }
    },
    [disarmMerge, getHtml, onSave, onSaveAndNavigate]
  );

  const handleSplitAtCaret = useCallback(
    (editor: LexicalEditor) => {
      disarmMerge();
      const result = $splitCurrentBlockToHtml(editor);
      if (result) {
        onSplit(result.leftHtml, result.rightHtml);
      }
    },
    [disarmMerge, onSplit]
  );

  const handleBackspaceAtStart = useCallback(() => {
    if (!canMergeWithPrev || !onMergeWithPrev) {
      return;
    }

    if (isMergeArmedRef.current) {
      disarmMerge();
      onMergeWithPrev(getHtml());
      return;
    }

    isMergeArmedRef.current = true;
    onMergeArmChange?.(true);
    if (mergeArmTimerRef.current !== null) {
      window.clearTimeout(mergeArmTimerRef.current);
    }
    mergeArmTimerRef.current = window.setTimeout(() => {
      mergeArmTimerRef.current = null;
      if (isMergeArmedRef.current) {
        isMergeArmedRef.current = false;
        onMergeArmChange?.(false);
      }
    }, MERGE_ARM_TIMEOUT_MS);
  }, [canMergeWithPrev, disarmMerge, getHtml, onMergeArmChange, onMergeWithPrev]);

  const handleCancelCommand = useCallback(() => {
    disarmMerge();
    const currentHtml = getHtml();
    if (!hasTranscriptHtmlChanged(initialHtml, currentHtml)) {
      isCancelledRef.current = true;
      onCancel();
      return;
    }

    if (isConfirmingDiscardRef.current) {
      return;
    }

    isConfirmingDiscardRef.current = true;
    void useDialogStore
      .getState()
      .confirm(
        t('editor.discard_changes_message', {
          defaultValue: 'Discard your unsaved changes to this segment?',
        }),
        {
          title: t('editor.discard_changes_title', {
            defaultValue: 'Discard Changes',
          }),
          variant: 'warning',
          confirmLabel: t('editor.discard_changes_confirm', {
            defaultValue: 'Discard',
          }),
          cancelLabel: t('editor.keep_editing', {
            defaultValue: 'Keep editing',
          }),
        }
      )
      .then((confirmed) => {
        isConfirmingDiscardRef.current = false;
        if (!mountedRef.current) {
          return;
        }
        if (confirmed) {
          isCancelledRef.current = true;
          onCancel();
        } else {
          editorRef.current?.getRootElement()?.focus({ preventScroll: true });
        }
      });
  }, [disarmMerge, getHtml, initialHtml, onCancel, t]);

  const handleBlur = useCallback(
    (e: React.FocusEvent<HTMLDivElement>) => {
      disarmMerge();
      if (
        isContextMenuOpenRef.current ||
        isWindowBlurredRef.current ||
        isCancelledRef.current ||
        isConfirmingDiscardRef.current ||
        isAnyDialogOpen()
      ) {
        return;
      }
      const nextTarget = e.relatedTarget;
      if (nextTarget instanceof HTMLElement && nextTarget.closest(KEEP_EDITING_ON_BLUR_SELECTOR)) {
        return;
      }
      handleCommit();
    },
    [disarmMerge, handleCommit]
  );

  const handleContextMenuOpenChange = useCallback((open: boolean) => {
    isContextMenuOpenRef.current = open;
  }, []);

  return (
    <LexicalComposer initialConfig={initialConfig}>
      <RichTextPlugin
        contentEditable={
          <ContentEditable
            className="segment-input"
            onKeyDown={handleKeyDown}
            onBlur={handleBlur}
            style={{
              whiteSpace: 'pre-wrap',
              overflowY: 'auto',
              minHeight: '1.8em',
              outline: 'none',
            }}
          />
        }
        placeholder={null}
        ErrorBoundary={LexicalErrorBoundary}
      />
      <HistoryPlugin />
      <OnChangePlugin onChange={handleEditorReady} />
      <ActiveEditorPlugin onReady={handleActiveEditor} />
      <AutoFocusCaretPlugin initialCaret={initialCaret} />
      <SegmentEditorCommandsPlugin
        canMergeWithPrev={Boolean(canMergeWithPrev && onMergeWithPrev)}
        onSaveExit={handleCommit}
        onSplitAtCaret={handleSplitAtCaret}
        onSaveAndNavigate={handleSaveAndNavigateCommand}
        onEscape={handleCancelCommand}
        onBackspaceAtStart={handleBackspaceAtStart}
        onCaretMovedFromStart={disarmMerge}
      />
      <SegmentEditorContextMenuPlugin
        segmentId={segmentId}
        onCommit={handleCommit}
        onMenuOpenChange={handleContextMenuOpenChange}
      />
    </LexicalComposer>
  );
}
