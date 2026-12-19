import {
  $getSelection,
  $isRangeSelection,
  CAN_REDO_COMMAND,
  CAN_UNDO_COMMAND,
  COMMAND_PRIORITY_LOW,
  FORMAT_TEXT_COMMAND,
  type LexicalEditor,
  REDO_COMMAND,
  SELECTION_CHANGE_COMMAND,
  UNDO_COMMAND,
} from 'lexical';
import type React from 'react';
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useBoundSessionId } from '../contexts/TranscriptSessionContext';
import {
  selectIsDocumentEditorLocked,
  useDocumentMutationLockStore,
} from '../services/task/documentMutationCoordinator';
import { useTranscriptEditHistoryStore } from '../stores/transcriptEditHistoryStore';
import {
  getActiveEditor,
  getActiveEditorEntry,
  setPendingEditorCaret,
  subscribeActiveEditor,
} from '../stores/transcriptRuntimeStore';
import { useTranscriptSessionStore } from '../stores/transcriptSessionStore';
import { useTranscriptSidecarStore } from '../stores/transcriptSidecarStore';
import { serializeSplitBlocks } from '../utils/lexicalSplitUtils';
import { canSplitAtLexicalSelection } from '../utils/transcriptEditorUtils';
import {
  BoldIcon,
  CodeIcon,
  ItalicIcon,
  RedoIcon,
  ReturnIcon,
  StrikethroughIcon,
  UnderlineIcon,
  UndoIcon,
} from './Icons';
import { getEditorShortcut } from './transcript/context-menu/shortcutLabels';
import { IconButton } from './ui/Button';

const SAVED_STATUS_VISIBLE_MS = 1500;
const isMacPlatform =
  typeof navigator !== 'undefined' && /Mac|iPhone|iPad|iPod/i.test(navigator.platform);
const MOD_LABEL = isMacPlatform ? 'Cmd' : 'Ctrl';

interface ActiveFormats {
  bold: boolean;
  italic: boolean;
  underline: boolean;
  strikethrough: boolean;
  code: boolean;
}

const EMPTY_FORMATS: ActiveFormats = {
  bold: false,
  italic: false,
  underline: false,
  strikethrough: false,
  code: false,
};

function readToolbarSnapshot(editor: LexicalEditor): {
  formats: ActiveFormats;
  canSplit: boolean;
} {
  let formats = EMPTY_FORMATS;
  try {
    editor.getEditorState().read(() => {
      const selection = $getSelection();
      if ($isRangeSelection(selection)) {
        formats = {
          bold: selection.hasFormat('bold'),
          italic: selection.hasFormat('italic'),
          underline: selection.hasFormat('underline'),
          strikethrough: selection.hasFormat('strikethrough'),
          code: selection.hasFormat('code'),
        };
      }
    });
  } catch {
    formats = EMPTY_FORMATS;
  }

  return {
    formats,
    canSplit: canSplitAtLexicalSelection(editor),
  };
}

function formatTooltip(label: string, shortcut: string): string {
  return `${label} (${shortcut})`;
}

export interface EditorToolbarProps {
  onDocumentUndo?: () => void;
  onDocumentRedo?: () => void;
  onSplit?: (id: string, leftText: string, rightText: string) => void;
}

export function EditorToolbar({
  onDocumentUndo,
  onDocumentRedo,
  onSplit,
}: EditorToolbarProps = {}): React.JSX.Element | null {
  const { t } = useTranslation();
  const boundSessionId = useBoundSessionId();
  const editingSegmentId = useTranscriptSessionStore((state) => state.editingSegmentId);
  const sourceHistoryId = useTranscriptSessionStore((state) => state.sourceHistoryId);
  const splitTranscriptSegment = useTranscriptSessionStore((state) => state.splitTranscriptSegment);
  const isDocumentLocked = useDocumentMutationLockStore((state) =>
    selectIsDocumentEditorLocked(state.locks, boundSessionId, sourceHistoryId)
  );
  const autoSaveState = useTranscriptSidecarStore((state) =>
    sourceHistoryId ? state.autoSaveStates[sourceHistoryId] : undefined
  );
  const canDocumentUndo = useTranscriptEditHistoryStore((state) => {
    if (!onDocumentUndo) return false;
    const stack = state.stacks[boundSessionId];
    return Boolean(stack && stack.sourceHistoryId === sourceHistoryId && stack.undo.length > 0);
  });
  const canDocumentRedo = useTranscriptEditHistoryStore((state) => {
    if (!onDocumentRedo) return false;
    const stack = state.stacks[boundSessionId];
    return Boolean(stack && stack.sourceHistoryId === sourceHistoryId && stack.redo.length > 0);
  });

  const isEditing = Boolean(editingSegmentId) && !isDocumentLocked;
  const [isSavedVisible, setIsSavedVisible] = useState(false);
  const [activeEditor, setActiveEditorState] = useState<LexicalEditor | null>(() =>
    getActiveEditor()
  );
  const [activeFormats, setActiveFormats] = useState<ActiveFormats>(EMPTY_FORMATS);
  const [canUndo, setCanUndo] = useState(false);
  const [canRedo, setCanRedo] = useState(false);
  const [canSplit, setCanSplit] = useState(false);

  useEffect(() => {
    setActiveEditorState(getActiveEditor());
    return subscribeActiveEditor((editor) => {
      setActiveEditorState(editor);
    });
  }, []);

  const syncFromEditor = useCallback((editor: LexicalEditor) => {
    if (typeof editor.getEditorState !== 'function') {
      return;
    }
    const snapshot = readToolbarSnapshot(editor);
    setActiveFormats(snapshot.formats);
    setCanSplit(snapshot.canSplit);
  }, []);

  useEffect(() => {
    const editor = activeEditor;
    if (!editor) {
      setActiveFormats(EMPTY_FORMATS);
      setCanUndo(false);
      setCanRedo(false);
      setCanSplit(false);
      return undefined;
    }
    if (typeof editor.registerUpdateListener !== 'function') {
      setActiveFormats(EMPTY_FORMATS);
      setCanUndo(true);
      setCanRedo(true);
      setCanSplit(true);
      return undefined;
    }

    setCanUndo(false);
    setCanRedo(false);
    syncFromEditor(editor);

    const unregisterUpdate = editor.registerUpdateListener(() => {
      syncFromEditor(editor);
    });

    const unregisterFns: Array<() => void> = [unregisterUpdate];

    if (typeof editor.registerCommand === 'function') {
      unregisterFns.push(
        editor.registerCommand(
          SELECTION_CHANGE_COMMAND,
          () => {
            syncFromEditor(editor);
            return false;
          },
          COMMAND_PRIORITY_LOW
        ),
        editor.registerCommand(
          CAN_UNDO_COMMAND,
          (payload) => {
            setCanUndo(payload);
            return false;
          },
          COMMAND_PRIORITY_LOW
        ),
        editor.registerCommand(
          CAN_REDO_COMMAND,
          (payload) => {
            setCanRedo(payload);
            return false;
          },
          COMMAND_PRIORITY_LOW
        )
      );
    }

    return () => {
      for (const unregister of unregisterFns) {
        unregister();
      }
    };
  }, [activeEditor, syncFromEditor]);

  const handleAction = (command: string) => {
    if (isDocumentLocked) return;
    const rawEditor = getActiveEditor() ?? activeEditor;
    const entry = getActiveEditorEntry();
    const isOwnedEditor =
      !entry ||
      !rawEditor ||
      entry.editor !== rawEditor ||
      ((entry.sessionId === null || entry.sessionId === boundSessionId) &&
        (entry.segmentId === null || entry.segmentId === editingSegmentId));
    const editor = isOwnedEditor ? rawEditor : null;

    switch (command) {
      case 'undo':
        if (canUndo && editor) {
          editor.dispatchCommand(UNDO_COMMAND, undefined);
        } else {
          onDocumentUndo?.();
        }
        break;
      case 'redo':
        if (canRedo && editor) {
          editor.dispatchCommand(REDO_COMMAND, undefined);
        } else {
          onDocumentRedo?.();
        }
        break;
      case 'bold':
        editor?.dispatchCommand(FORMAT_TEXT_COMMAND, 'bold');
        break;
      case 'italic':
        editor?.dispatchCommand(FORMAT_TEXT_COMMAND, 'italic');
        break;
      case 'underline':
        editor?.dispatchCommand(FORMAT_TEXT_COMMAND, 'underline');
        break;
      case 'strikethrough':
        editor?.dispatchCommand(FORMAT_TEXT_COMMAND, 'strikethrough');
        break;
      case 'code':
        editor?.dispatchCommand(FORMAT_TEXT_COMMAND, 'code');
        break;
      case 'insertLineBreak':
        if (editor && editingSegmentId) {
          const result = serializeSplitBlocks(editor);
          if (result) {
            if (onSplit) {
              onSplit(editingSegmentId, result.leftHtml, result.rightHtml);
            } else {
              const newSegmentId = splitTranscriptSegment(
                editingSegmentId,
                result.leftHtml,
                result.rightHtml
              );
              if (newSegmentId) {
                setPendingEditorCaret(newSegmentId, 'start');
              }
            }
          }
        }
        break;
    }
  };

  // Prevent button click from stealing focus from the editable element
  const handleMouseDown = (e: React.MouseEvent) => {
    e.preventDefault();
  };

  useEffect(() => {
    if (!sourceHistoryId || autoSaveState?.status !== 'saved') {
      queueMicrotask(() => setIsSavedVisible(false));
      return undefined;
    }

    const elapsed = Date.now() - autoSaveState.updatedAt;
    if (elapsed >= SAVED_STATUS_VISIBLE_MS) {
      queueMicrotask(() => setIsSavedVisible(false));
      return undefined;
    }

    queueMicrotask(() => setIsSavedVisible(true));
    const timeout = window.setTimeout(() => {
      setIsSavedVisible(false);
    }, SAVED_STATUS_VISIBLE_MS - elapsed);

    return () => window.clearTimeout(timeout);
  }, [autoSaveState?.status, autoSaveState?.updatedAt, sourceHistoryId]);

  let saveStatus = null;
  if (sourceHistoryId && autoSaveState?.status) {
    if (autoSaveState.status === 'saved') {
      saveStatus = isSavedVisible ? 'saved' : null;
    } else {
      saveStatus = autoSaveState.status;
    }
  }

  if (!isEditing && !saveStatus) return null;

  const saveStatusLabel = saveStatus
    ? {
        saving: t('editor.autosave_saving', 'Saving...'),
        saved: t('editor.autosave_saved', 'Saved'),
        error: t('editor.autosave_error', 'Save failed'),
      }[saveStatus]
    : null;

  const undoLabel = t('editor.undo', 'Undo');
  const redoLabel = t('editor.redo', 'Redo');
  const boldLabel = t('editor.bold', 'Bold');
  const italicLabel = t('editor.italic', 'Italic');
  const underlineLabel = t('editor.underline', 'Underline');
  const strikethroughLabel = t('editor.strikethrough', 'Strikethrough');
  const codeLabel = t('editor.code', 'Code');
  const splitLabel = t('editor.split_segment', 'Split segment');
  const redoShortcut = isMacPlatform ? `${MOD_LABEL}+Shift+Z` : `${MOD_LABEL}+Y`;

  const effectiveCanUndo = canUndo || canDocumentUndo;
  const effectiveCanRedo = canRedo || canDocumentRedo;

  return (
    <>
      {saveStatus && saveStatusLabel && (
        <div
          className={`editor-autosave-status is-${saveStatus}${saveStatus === 'error' ? ' has-tooltip' : ''}`}
          role="status"
          aria-live="polite"
          tabIndex={saveStatus === 'error' ? 0 : undefined}
        >
          <span className="editor-autosave-status-label">{saveStatusLabel}</span>
          {saveStatus === 'error' && (
            <div className="editor-autosave-tooltip" role="tooltip">
              <div className="editor-autosave-tooltip-header">
                <span className="editor-autosave-tooltip-dot" />
                <span>{saveStatusLabel}</span>
              </div>
              <div className="editor-autosave-tooltip-message">
                {autoSaveState?.errorMessage ||
                  t('editor.autosave_error_default', 'Failed to save changes')}
              </div>
            </div>
          )}
        </div>
      )}

      {isEditing && (
        <div className="editor-toolbar">
          <IconButton
            tier="ghost"
            size="sm"
            className="toolbar-btn"
            icon={<UndoIcon />}
            disabled={!effectiveCanUndo}
            onMouseDown={handleMouseDown}
            onClick={() => handleAction('undo')}
            tooltip={formatTooltip(undoLabel, `${MOD_LABEL}+Z`)}
            tooltipPos="bottom"
            aria-label={undoLabel}
          />
          <IconButton
            tier="ghost"
            size="sm"
            className="toolbar-btn"
            icon={<RedoIcon />}
            disabled={!effectiveCanRedo}
            onMouseDown={handleMouseDown}
            onClick={() => handleAction('redo')}
            tooltip={formatTooltip(redoLabel, redoShortcut)}
            tooltipPos="bottom"
            aria-label={redoLabel}
          />

          <div className="toolbar-divider" />

          <IconButton
            tier="ghost"
            size="sm"
            className="toolbar-btn"
            icon={<BoldIcon />}
            active={activeFormats.bold}
            aria-pressed={activeFormats.bold}
            onMouseDown={handleMouseDown}
            onClick={() => handleAction('bold')}
            tooltip={formatTooltip(boldLabel, getEditorShortcut('bold'))}
            tooltipPos="bottom"
            aria-label={boldLabel}
          />
          <IconButton
            tier="ghost"
            size="sm"
            className="toolbar-btn"
            icon={<ItalicIcon />}
            active={activeFormats.italic}
            aria-pressed={activeFormats.italic}
            onMouseDown={handleMouseDown}
            onClick={() => handleAction('italic')}
            tooltip={formatTooltip(italicLabel, getEditorShortcut('italic'))}
            tooltipPos="bottom"
            aria-label={italicLabel}
          />
          <IconButton
            tier="ghost"
            size="sm"
            className="toolbar-btn"
            icon={<UnderlineIcon />}
            active={activeFormats.underline}
            aria-pressed={activeFormats.underline}
            onMouseDown={handleMouseDown}
            onClick={() => handleAction('underline')}
            tooltip={formatTooltip(underlineLabel, getEditorShortcut('underline'))}
            tooltipPos="bottom"
            aria-label={underlineLabel}
          />
          <IconButton
            tier="ghost"
            size="sm"
            className="toolbar-btn"
            icon={<StrikethroughIcon />}
            active={activeFormats.strikethrough}
            aria-pressed={activeFormats.strikethrough}
            onMouseDown={handleMouseDown}
            onClick={() => handleAction('strikethrough')}
            tooltip={formatTooltip(strikethroughLabel, getEditorShortcut('strikethrough'))}
            tooltipPos="bottom"
            aria-label={strikethroughLabel}
          />
          <IconButton
            tier="ghost"
            size="sm"
            className="toolbar-btn"
            icon={<CodeIcon />}
            active={activeFormats.code}
            aria-pressed={activeFormats.code}
            onMouseDown={handleMouseDown}
            onClick={() => handleAction('code')}
            tooltip={codeLabel}
            tooltipPos="bottom"
            aria-label={codeLabel}
          />

          <div className="toolbar-divider" />

          <IconButton
            tier="ghost"
            size="sm"
            className="toolbar-btn"
            icon={<ReturnIcon />}
            disabled={!canSplit}
            onMouseDown={handleMouseDown}
            onClick={() => handleAction('insertLineBreak')}
            tooltip={
              canSplit
                ? formatTooltip(splitLabel, 'Enter')
                : t('editor.split_unavailable_hint', {
                    defaultValue: 'Place the cursor inside the text to split',
                  })
            }
            tooltipPos="bottom"
            aria-label={splitLabel}
          />
        </div>
      )}
    </>
  );
}
