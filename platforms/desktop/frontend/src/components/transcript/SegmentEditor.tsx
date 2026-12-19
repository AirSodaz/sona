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
  KEY_ENTER_COMMAND,
  KEY_ESCAPE_COMMAND,
  type LexicalEditor,
} from 'lexical';
import type React from 'react';
import { useCallback, useEffect, useMemo, useRef } from 'react';
import { clearActiveEditor, setActiveEditor } from '../../stores/transcriptRuntimeStore';
import { convertOldFormatToLexical } from '../../utils/dataMigrationUtils';
import { $splitCurrentBlockToHtml } from '../../utils/lexicalSplitUtils';
import { logger } from '../../utils/logger';
import { SegmentEditorContextMenuPlugin } from './context-menu/SegmentEditorContextMenuPlugin';

export type EditorInitialCaret = 'start' | 'end' | number;

const KEEP_EDITING_ON_BLUR_SELECTOR = '.editor-toolbar, .audio-player, .search-ui-container';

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
  onEnter: () => void;
  onSplitAtCaret: (editor: LexicalEditor) => void;
  onSaveAndNavigate: (direction: 'next' | 'prev') => void;
  onEscape: () => void;
}

/**
 * Intercepts Enter / Shift+Enter / Ctrl+Enter / Escape at high Lexical command priority
 * so RichTextPlugin never inserts stray line breaks/paragraphs during Shift+Enter or IME
 * composition, and never calls editor.blur() on Escape (which would trigger save-on-blur).
 */
function SegmentEditorCommandsPlugin({
  onEnter,
  onSplitAtCaret,
  onSaveAndNavigate,
  onEscape,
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
          onSplitAtCaret(editor);
          return true;
        }
        event?.preventDefault();
        event?.stopPropagation();
        onEnter();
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

    return () => {
      unregisterEnter();
      unregisterEscape();
    };
  }, [editor, onEnter, onEscape, onSaveAndNavigate, onSplitAtCaret]);

  return null;
}

/** Props for SegmentEditor. */
export interface SegmentEditorProps {
  segmentId: string;
  /** Initial segment.text — can be old format (<b>/<i>/<u>) or Lexical HTML. */
  initialHtml: string;
  /** Initial caret placement when entering edit mode. Defaults to 'end'. */
  initialCaret?: EditorInitialCaret;
  /** Called on Enter or blur with the serialized HTML. */
  onSave: (html: string) => void;
  /** Called on Ctrl/Cmd+Enter (next) or Ctrl/Cmd+Shift+Enter (prev). */
  onSaveAndNavigate?: (html: string, direction: 'next' | 'prev') => void;
  /** Called on Escape — restore original text. */
  onCancel: () => void;
  /** Called on Shift+Enter — split at caret. */
  onSplit: (leftHtml: string, rightHtml: string) => void;
}

/**
 * Lexical-based rich text editor for a single transcript segment.
 * Replaces the deprecated ContentEditable + execCommand approach.
 * Supports bold, italic, underline, strikethrough and code formatting with built-in undo/redo.
 */
export function SegmentEditor({
  segmentId,
  initialHtml,
  initialCaret = 'end',
  onSave,
  onSaveAndNavigate,
  onCancel,
  onSplit,
}: SegmentEditorProps): React.JSX.Element {
  const editorRef = useRef<LexicalEditor | null>(null);
  const isContextMenuOpenRef = useRef(false);
  const isWindowBlurredRef = useRef(false);
  const isCancelledRef = useRef(false);

  useEffect(() => {
    const handleWindowBlur = () => {
      isWindowBlurredRef.current = true;
    };
    const handleWindowFocus = () => {
      isWindowBlurredRef.current = false;
    };

    window.addEventListener('blur', handleWindowBlur);
    window.addEventListener('focus', handleWindowFocus);
    return () => {
      window.removeEventListener('blur', handleWindowBlur);
      window.removeEventListener('focus', handleWindowFocus);
      clearActiveEditor(editorRef.current);
    };
  }, []);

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

  const handleKeyDown = useCallback((e: React.KeyboardEvent) => {
    if (e.nativeEvent.isComposing) {
      return;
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
    // Enter, Shift+Enter, Ctrl/Cmd+Enter, and Escape are handled in
    // SegmentEditorCommandsPlugin at COMMAND_PRIORITY_HIGH so they run once
    // and before RichTextPlugin inserts line breaks or blurs on Escape.
    // Ctrl+B/I/U handled automatically by Lexical RichTextPlugin.
  }, []);

  const handleCommit = useCallback(() => {
    onSave(getHtml());
  }, [onSave, getHtml]);

  const handleSaveAndNavigateCommand = useCallback(
    (direction: 'next' | 'prev') => {
      const html = getHtml();
      if (onSaveAndNavigate) {
        onSaveAndNavigate(html, direction);
      } else {
        onSave(html);
      }
    },
    [getHtml, onSave, onSaveAndNavigate]
  );

  const handleSplitAtCaret = useCallback(
    (editor: LexicalEditor) => {
      const result = $splitCurrentBlockToHtml(editor);
      if (result) {
        onSplit(result.leftHtml, result.rightHtml);
      }
    },
    [onSplit]
  );

  const handleCancelCommand = useCallback(() => {
    isCancelledRef.current = true;
    onCancel();
  }, [onCancel]);

  const handleBlur = useCallback(
    (e: React.FocusEvent<HTMLDivElement>) => {
      if (isContextMenuOpenRef.current || isWindowBlurredRef.current || isCancelledRef.current) {
        return;
      }
      const nextTarget = e.relatedTarget;
      if (nextTarget instanceof HTMLElement && nextTarget.closest(KEEP_EDITING_ON_BLUR_SELECTOR)) {
        return;
      }
      handleCommit();
    },
    [handleCommit]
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
        onEnter={handleCommit}
        onSplitAtCaret={handleSplitAtCaret}
        onSaveAndNavigate={handleSaveAndNavigateCommand}
        onEscape={handleCancelCommand}
      />
      <SegmentEditorContextMenuPlugin
        segmentId={segmentId}
        onCommit={handleCommit}
        onMenuOpenChange={handleContextMenuOpenChange}
      />
    </LexicalComposer>
  );
}
