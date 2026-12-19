import { $generateHtmlFromNodes } from '@lexical/html';
import type React from 'react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Virtuoso, type VirtuosoHandle } from 'react-virtuoso';
import { useStore } from 'zustand';
import { useBoundSessionId } from '../../contexts/TranscriptSessionContext';
import { useTranscriptScrollFollow } from '../../hooks/useTranscriptScrollFollow';
import { useTranscriptUIState } from '../../hooks/useTranscriptUIState';
import { resolveCurrentSessionAudioPath } from '../../services/sessionAudioService';
import { isAnyDialogOpen } from '../../stores/dialogStore';
import { useSearchStore } from '../../stores/searchStore';
import {
  type TranscriptHistoryCaret,
  useTranscriptEditHistoryStore,
} from '../../stores/transcriptEditHistoryStore';
import { useTranscriptPlaybackStore } from '../../stores/transcriptPlaybackStore';
import {
  getActiveEditor,
  getPendingEditorCaret,
  setPendingEditorCaret,
} from '../../stores/transcriptRuntimeStore';
import {
  getBoundSessionSegments,
  getBoundSessionState,
  useTranscriptSessionStore,
} from '../../stores/transcriptSessionStore';
import { areSpeakerTagsEqual } from '../../types/speakerNormalization';
import type { TranscriptSegment } from '../../types/transcript';
import { needsWordBoundarySpace } from '../../utils/cjkTypography';
import {
  countTranscriptWords,
  extractPlainTextFromHtml,
  hasTranscriptHtmlChanged,
  replaceAllInHtml,
  replaceRangeInHtml,
} from '../../utils/transcriptEditorUtils';
import { EditorToolbar } from '../EditorToolbar';
import { PlusCircleIcon } from '../Icons';
import { SearchUI } from '../SearchUI';
import { EnrollSpeakerSampleModal } from './EnrollSpeakerSampleModal';
import type { EditorInitialCaret } from './SegmentEditor';
import { type MergeDisabledReason, SegmentItem } from './SegmentItem';
import { TranscriptAnticipationIndicator } from './TranscriptAnticipationIndicator';
import { TranscriptScrollFollowBadge } from './TranscriptScrollFollowBadge';
import { TranscriptUIContext } from './TranscriptUIContext';

function TranscriptListHeader(): React.JSX.Element {
  return (
    <div className="transcript-list-header">
      <div className="transcript-list-opening-spacer" aria-hidden="true" />
    </div>
  );
}

function TranscriptListFooter(): React.JSX.Element {
  return (
    <div className="transcript-list-footer">
      <TranscriptAnticipationIndicator />
      <div className="transcript-list-footer-spacer" aria-hidden="true" />
    </div>
  );
}

/** Context passed to virtualized list items via Virtuoso. */
interface TranscriptContext {
  onSeek: (time: number) => void;
  onEdit: (id: string, caret?: EditorInitialCaret) => void;
  onSave: (id: string, text: string) => void;
  onSaveAndNavigate: (id: string, text: string, direction: 'next' | 'prev') => void;
  onCancel: (id: string) => void;
  onSaveTranslation: (id: string, translation: string) => void;
  onDelete: (id: string) => void;
  onMergeWithPrev: (id: string, currentText: string) => void;
  onMergeWithNext: (id: string) => void;
  onSplit: (id: string, leftText: string, rightText: string) => void;
  onUndo: () => void;
  onRedo: () => void;
  onAnimationEnd: (id: string) => void;
  onEnrollSample: (segment: TranscriptSegment) => void;
}

interface TranscriptEditorProps {
  /** Whether this editor's shell is currently visible and owns keyboard shortcuts/search UI. */
  isActive?: boolean;
}

function isFocusedInEditorShell(activeElement: Element | null): boolean {
  if (
    !activeElement ||
    activeElement === document.body ||
    activeElement === document.documentElement
  ) {
    return true;
  }
  if (!(activeElement instanceof HTMLElement)) {
    return false;
  }
  return Boolean(
    activeElement.closest('.transcript-editor') ||
      activeElement.closest('.projects-detail-pane') ||
      activeElement.closest('.panel-right')
  );
}

function replaceAllInPlainText(
  text: string,
  query: string,
  replacement: string,
  caseSensitive: boolean
): { text: string; count: number } {
  if (!text || !query) return { text, count: 0 };
  const haystack = caseSensitive ? text : text.toLowerCase();
  const needle = caseSensitive ? query : query.toLowerCase();

  let count = 0;
  let cursor = 0;
  let result = '';

  while (cursor <= haystack.length - needle.length) {
    const idx = haystack.indexOf(needle, cursor);
    if (idx === -1) break;
    result += text.slice(cursor, idx) + replacement;
    cursor = idx + needle.length;
    count++;
  }

  if (count === 0) {
    return { text, count: 0 };
  }

  result += text.slice(cursor);
  return { text: result, count };
}

/**
 * Editor component for displaying and managing transcript segments.
 *
 * Uses virtualization for performance with large transcripts.
 * Optimized to minimize re-renders during high-frequency updates.
 *
 * @return The transcript editor interface.
 */
export function TranscriptEditor({ isActive = true }: TranscriptEditorProps): React.JSX.Element {
  const { t } = useTranslation();
  const boundSessionId = useBoundSessionId();
  const editorContainerRef = useRef<HTMLDivElement>(null);
  const virtuosoRef = useRef<VirtuosoHandle>(null);
  const suppressedBlurSegmentIdRef = useRef<string | null>(null);

  const segments = useTranscriptSessionStore((state) => state.segments);
  const editingSegmentId = useTranscriptSessionStore((state) => state.editingSegmentId);
  const setEditingSegmentId = useTranscriptSessionStore((state) => state.setEditingSegmentId);
  const setSegments = useTranscriptSessionStore((state) => state.setSegments);
  const updateSegment = useTranscriptSessionStore((state) => state.updateSegment);
  const deleteSegment = useTranscriptSessionStore((state) => state.deleteSegment);
  const mergeSegments = useTranscriptSessionStore((state) => state.mergeSegments);
  const splitTranscriptSegment = useTranscriptSessionStore((state) => state.splitTranscriptSegment);
  const requestSeek = useTranscriptPlaybackStore((state) => state.requestSeek);

  // Hooks for UI state and alignment
  const { uiStore, handleAnimationEnd } = useTranscriptUIState(segments);
  const isDocumentLocked = useStore(
    uiStore,
    useCallback((state) => Boolean(state.isDocumentLocked), [])
  );

  useEffect(() => {
    if (isDocumentLocked && editingSegmentId) {
      setEditingSegmentId(null);
    }
  }, [editingSegmentId, isDocumentLocked, setEditingSegmentId]);

  const [enrollTargetSegment, setEnrollTargetSegment] = useState<TranscriptSegment | null>(null);
  const [resolvedAudioPath, setResolvedAudioPath] = useState<string | null>(null);

  const handleEnrollSample = useCallback(async (segment: TranscriptSegment) => {
    const audioPath = await resolveCurrentSessionAudioPath();
    setResolvedAudioPath(audioPath);
    setEnrollTargetSegment(segment);
  }, []);

  // Keep a ref to segments as fallback for callbacks
  const segmentsRef = useRef(segments);

  useEffect(() => {
    segmentsRef.current = segments;
  }, [segments]);

  const pushHistorySnapshot = useCallback(
    (
      labelKey: string,
      labelDefault: string,
      options?: {
        labelParams?: Record<string, string | number>;
        editingCaret?: TranscriptHistoryCaret;
      }
    ) => {
      const liveSession = getBoundSessionState(boundSessionId);
      const liveSegments =
        liveSession.segments.length > 0 ? liveSession.segments : segmentsRef.current;
      useTranscriptEditHistoryStore
        .getState()
        .pushSnapshot(boundSessionId, liveSession.sourceHistoryId, {
          segments: liveSegments,
          editingSegmentId: liveSession.editingSegmentId,
          editingCaret: options?.editingCaret,
          labelKey,
          labelDefault,
          labelParams: options?.labelParams,
        });
    },
    [boundSessionId]
  );

  const handleUndo = useCallback(() => {
    if (isDocumentLocked) return;
    const liveSession = getBoundSessionState(boundSessionId);
    const liveSegments =
      liveSession.segments.length > 0 ? liveSession.segments : segmentsRef.current;
    const currentEditingCaret = liveSession.editingSegmentId
      ? getPendingEditorCaret(liveSession.editingSegmentId, 'end')
      : undefined;
    const entry = useTranscriptEditHistoryStore
      .getState()
      .popUndo(
        boundSessionId,
        liveSession.sourceHistoryId,
        liveSegments,
        liveSession.editingSegmentId,
        currentEditingCaret
      );
    if (!entry) return;
    suppressedBlurSegmentIdRef.current =
      liveSession.editingSegmentId && liveSession.editingSegmentId !== entry.editingSegmentId
        ? liveSession.editingSegmentId
        : null;
    if (entry.editingSegmentId) {
      setPendingEditorCaret(entry.editingSegmentId, entry.editingCaret ?? 'end');
    }
    setSegments(entry.segments);
    setEditingSegmentId(entry.editingSegmentId);
  }, [boundSessionId, isDocumentLocked, setEditingSegmentId, setSegments]);

  const handleRedo = useCallback(() => {
    if (isDocumentLocked) return;
    const liveSession = getBoundSessionState(boundSessionId);
    const liveSegments =
      liveSession.segments.length > 0 ? liveSession.segments : segmentsRef.current;
    const currentEditingCaret = liveSession.editingSegmentId
      ? getPendingEditorCaret(liveSession.editingSegmentId, 'end')
      : undefined;
    const entry = useTranscriptEditHistoryStore
      .getState()
      .popRedo(
        boundSessionId,
        liveSession.sourceHistoryId,
        liveSegments,
        liveSession.editingSegmentId,
        currentEditingCaret
      );
    if (!entry) return;
    suppressedBlurSegmentIdRef.current =
      liveSession.editingSegmentId && liveSession.editingSegmentId !== entry.editingSegmentId
        ? liveSession.editingSegmentId
        : null;
    if (entry.editingSegmentId) {
      setPendingEditorCaret(entry.editingSegmentId, entry.editingCaret ?? 'end');
    }
    setSegments(entry.segments);
    setEditingSegmentId(entry.editingSegmentId);
  }, [boundSessionId, isDocumentLocked, setEditingSegmentId, setSegments]);

  // Unified scroll follow: streaming output auto-scroll + playback active centering
  const { detachMode, resumeFollow, atBottomStateChange, onUserInteraction, scrollerRef } =
    useTranscriptScrollFollow({
      virtuosoRef,
      segments,
      editingSegmentId,
    });

  const handleSeek = useCallback(
    (time: number) => {
      requestSeek(time);
    },
    [requestSeek]
  );

  const handleEdit = useCallback(
    (id: string, caret: EditorInitialCaret = 'end') => {
      if (isDocumentLocked) return;
      if (suppressedBlurSegmentIdRef.current === id) {
        suppressedBlurSegmentIdRef.current = null;
      }
      setPendingEditorCaret(id, caret);
      setEditingSegmentId(id);
    },
    [isDocumentLocked, setEditingSegmentId]
  );

  const getLiveSegments = useCallback(() => {
    const storeSegments = getBoundSessionSegments(boundSessionId);
    return storeSegments.length > 0 ? storeSegments : segmentsRef.current;
  }, [boundSessionId]);

  const commitSegmentText = useCallback(
    (id: string, text: string) => {
      const current = getLiveSegments().find((segment) => segment.id === id);
      if (!current) return;
      if (!hasTranscriptHtmlChanged(current.text, text)) {
        return;
      }
      pushHistorySnapshot('editor.action_edit_segment', 'Segment edited');
      updateSegment(id, { text });
    },
    [getLiveSegments, pushHistorySnapshot, updateSegment]
  );

  const flushDirtyActiveEditor = useCallback((): string | null => {
    const activeEditingId = getBoundSessionState(boundSessionId).editingSegmentId;
    if (!activeEditingId) return null;
    const editor = getActiveEditor();
    if (!editor || typeof editor.read !== 'function') return null;
    const current = getLiveSegments().find((segment) => segment.id === activeEditingId);
    if (!current) return null;

    let currentHtml: string | null = null;
    try {
      editor.read(() => {
        currentHtml = $generateHtmlFromNodes(editor);
      });
    } catch {
      return null;
    }

    if (currentHtml !== null && hasTranscriptHtmlChanged(current.text, currentHtml)) {
      commitSegmentText(activeEditingId, currentHtml);
      return activeEditingId;
    }
    return null;
  }, [boundSessionId, commitSegmentText, getLiveSegments]);

  const handleSave = useCallback(
    (id: string, text: string) => {
      // Ignore synthetic/unmount blur fired by the segment removed during merge-with-previous.
      if (suppressedBlurSegmentIdRef.current === id) {
        suppressedBlurSegmentIdRef.current = null;
        return;
      }
      suppressedBlurSegmentIdRef.current = null;
      commitSegmentText(id, text);
      setEditingSegmentId(null);
    },
    [commitSegmentText, setEditingSegmentId]
  );

  const handleSaveAndNavigate = useCallback(
    (id: string, text: string, direction: 'next' | 'prev') => {
      suppressedBlurSegmentIdRef.current = null;
      commitSegmentText(id, text);
      if (isDocumentLocked) {
        setEditingSegmentId(null);
        return;
      }

      const currentSegments = getLiveSegments();
      const currentIndex = currentSegments.findIndex((segment) => segment.id === id);
      if (currentIndex === -1) {
        setEditingSegmentId(null);
        return;
      }

      const step = direction === 'next' ? 1 : -1;
      for (let i = currentIndex + step; i >= 0 && i < currentSegments.length; i += step) {
        const candidate = currentSegments[i];
        if (candidate.isFinal) {
          setPendingEditorCaret(candidate.id, direction === 'next' ? 'start' : 'end');
          setEditingSegmentId(candidate.id);
          virtuosoRef.current?.scrollToIndex({
            index: i,
            align: 'center',
            behavior: 'smooth',
          });
          return;
        }
      }

      setEditingSegmentId(null);
    },
    [commitSegmentText, getLiveSegments, isDocumentLocked, setEditingSegmentId]
  );

  const handleCancel = useCallback(
    (_id: string) => {
      suppressedBlurSegmentIdRef.current = null;
      setEditingSegmentId(null);
    },
    [setEditingSegmentId]
  );

  const handleSaveTranslation = useCallback(
    (id: string, translation: string) => {
      if (isDocumentLocked) return;
      const current = getLiveSegments().find((segment) => segment.id === id);
      if (!current) return;
      const previous = (current.translation ?? '').trim();
      if (translation === previous && !current.draftTranslation) {
        return;
      }
      pushHistorySnapshot('editor.action_edit_translation', 'Translation edited');
      updateSegment(id, { translation, draftTranslation: undefined });
    },
    [getLiveSegments, isDocumentLocked, pushHistorySnapshot, updateSegment]
  );

  const handleDelete = useCallback(
    (id: string) => {
      if (isDocumentLocked) return;
      const exists = getLiveSegments().some((segment) => segment.id === id);
      if (!exists) return;
      pushHistorySnapshot('editor.deleted_segment', 'Segment deleted');
      deleteSegment(id);
    },
    [deleteSegment, getLiveSegments, isDocumentLocked, pushHistorySnapshot]
  );

  const handleMergeWithPrev = useCallback(
    (id: string, currentText: string) => {
      if (isDocumentLocked) return;
      const storeSegments = getBoundSessionSegments(boundSessionId);
      const currentSegments = storeSegments.length > 0 ? storeSegments : segmentsRef.current;
      const index = currentSegments.findIndex((s) => s.id === id);
      if (index <= 0) return;
      const prev = currentSegments[index - 1];
      const current = currentSegments[index];
      if (
        !prev.isFinal ||
        !current.isFinal ||
        !areSpeakerTagsEqual(prev.speaker, current.speaker)
      ) {
        return;
      }

      const stripParagraph = (value: string) => value.replace(/<\/?p[^>]*>/gi, '');
      const isPrevFirst = prev.start <= current.start;
      const surviving = isPrevFirst ? prev : current;
      const removed = isPrevFirst ? current : prev;
      const survivingIndex = index - 1;
      const firstRaw = stripParagraph(isPrevFirst ? prev.text : currentText);
      const secondRaw = stripParagraph(isPrevFirst ? currentText : prev.text);
      const firstPlain = extractPlainTextFromHtml(firstRaw);
      const secondPlain = extractPlainTextFromHtml(secondRaw);
      const joinSpace = needsWordBoundarySpace(firstPlain, secondPlain) ? 1 : 0;
      const joinOffset = firstPlain.length + joinSpace;

      pushHistorySnapshot('editor.merged_segments', 'Segments merged', { editingCaret: 'start' });
      suppressedBlurSegmentIdRef.current = removed.id;
      mergeSegments(prev.id, id, { [id]: currentText });
      setPendingEditorCaret(surviving.id, joinOffset);
      setEditingSegmentId(surviving.id);

      const scroller = editorContainerRef.current?.querySelector('.transcript-list');
      const survivingEl = editorContainerRef.current?.querySelector(
        `[data-segment-id="${CSS.escape(surviving.id)}"]`
      );
      if (!survivingEl) {
        virtuosoRef.current?.scrollToIndex({
          index: survivingIndex,
          align: 'center',
          behavior: 'smooth',
        });
      } else if (scroller instanceof HTMLElement) {
        const scrollerRect = scroller.getBoundingClientRect();
        const itemRect = survivingEl.getBoundingClientRect();
        if (itemRect.top < scrollerRect.top || itemRect.bottom > scrollerRect.bottom) {
          virtuosoRef.current?.scrollToIndex({
            index: survivingIndex,
            align: 'center',
            behavior: 'smooth',
          });
        }
      }
    },
    [boundSessionId, isDocumentLocked, mergeSegments, pushHistorySnapshot, setEditingSegmentId]
  );

  const handleMergeWithNext = useCallback(
    (id: string) => {
      if (isDocumentLocked) return;
      const storeSegments = getBoundSessionSegments(boundSessionId);
      const currentSegments = storeSegments.length > 0 ? storeSegments : segmentsRef.current;
      const index = currentSegments.findIndex((s) => s.id === id);
      if (index === -1 || index >= currentSegments.length - 1) return;
      const current = currentSegments[index];
      const next = currentSegments[index + 1];
      if (
        !current.isFinal ||
        !next.isFinal ||
        !areSpeakerTagsEqual(current.speaker, next.speaker)
      ) {
        return;
      }
      const isCurrentFirst = current.start <= next.start;
      const removed = isCurrentFirst ? next : current;
      pushHistorySnapshot('editor.merged_segments', 'Segments merged');
      suppressedBlurSegmentIdRef.current = removed.id;
      mergeSegments(id, next.id);
    },
    [boundSessionId, isDocumentLocked, mergeSegments, pushHistorySnapshot]
  );

  const handleSplit = useCallback(
    (id: string, leftText: string, rightText: string) => {
      if (isDocumentLocked) return;
      pushHistorySnapshot('editor.split_segment_action', 'Segment split');
      const newSegmentId = splitTranscriptSegment(id, leftText, rightText);
      if (newSegmentId) {
        setPendingEditorCaret(newSegmentId, 'start');
      }
    },
    [isDocumentLocked, pushHistorySnapshot, splitTranscriptSegment]
  );

  // Stable context for Virtuoso items (callbacks only)
  const contextValue = useMemo<TranscriptContext>(
    () => ({
      onSeek: handleSeek,
      onEdit: handleEdit,
      onSave: handleSave,
      onSaveAndNavigate: handleSaveAndNavigate,
      onCancel: handleCancel,
      onSaveTranslation: handleSaveTranslation,
      onDelete: handleDelete,
      onMergeWithPrev: handleMergeWithPrev,
      onMergeWithNext: handleMergeWithNext,
      onSplit: handleSplit,
      onUndo: handleUndo,
      onRedo: handleRedo,
      onAnimationEnd: handleAnimationEnd,
      onEnrollSample: handleEnrollSample,
    }),
    [
      handleSeek,
      handleEdit,
      handleSave,
      handleSaveAndNavigate,
      handleCancel,
      handleDelete,
      handleMergeWithPrev,
      handleMergeWithNext,
      handleSplit,
      handleUndo,
      handleRedo,
      handleAnimationEnd,
      handleSaveTranslation,
      handleEnrollSample,
    ]
  );

  const computeItemKey = useCallback(
    (_index: number, segment: TranscriptSegment) => segment.id,
    []
  );

  const itemContent = useCallback(
    (index: number, segment: TranscriptSegment, context: TranscriptContext) => {
      const storeSegments = getBoundSessionSegments(boundSessionId);
      const currentSegments = storeSegments.length > 0 ? storeSegments : segmentsRef.current;
      const previousSegment = index > 0 ? currentSegments[index - 1] : null;
      const nextSegment = index < currentSegments.length - 1 ? currentSegments[index + 1] : null;
      let mergeDisabledReason: MergeDisabledReason = null;
      if (nextSegment && !nextSegment.isFinal) {
        mergeDisabledReason = 'not-final';
      } else if (nextSegment && !areSpeakerTagsEqual(segment.speaker, nextSegment.speaker)) {
        mergeDisabledReason = 'different-speaker';
      }
      return (
        <SegmentItem
          key={segment.id}
          segment={segment}
          index={index}
          showSpeakerLabel={
            Boolean(segment.speaker) &&
            !areSpeakerTagsEqual(previousSegment?.speaker, segment.speaker)
          }
          canMergeWithPrev={Boolean(
            previousSegment?.isFinal &&
              segment.isFinal &&
              areSpeakerTagsEqual(previousSegment.speaker, segment.speaker)
          )}
          canMergeWithNext={segment.isFinal && mergeDisabledReason === null}
          mergeDisabledReason={mergeDisabledReason}
          onSeek={context.onSeek}
          onEdit={context.onEdit}
          onSave={context.onSave}
          onSaveAndNavigate={context.onSaveAndNavigate}
          onCancel={context.onCancel}
          onSaveTranslation={context.onSaveTranslation}
          onDelete={context.onDelete}
          onMergeWithPrev={context.onMergeWithPrev}
          onMergeWithNext={context.onMergeWithNext}
          onSplit={context.onSplit}
          onUndo={context.onUndo}
          onRedo={context.onRedo}
          onEnrollSample={context.onEnrollSample}
          onAnimationEnd={context.onAnimationEnd}
        />
      );
    },
    [boundSessionId]
  );

  // Search integration
  const {
    isOpen: isSearchOpen,
    open: openSearch,
    close: closeSearch,
    matches: searchMatches,
    currentMatchIndex: searchMatchIndex,
  } = useSearchStore();
  const prevIsActiveRef = useRef(isActive);

  useEffect(() => {
    if (prevIsActiveRef.current && !isActive && isSearchOpen) {
      closeSearch();
    }
    prevIsActiveRef.current = isActive;
  }, [isActive, isSearchOpen, closeSearch]);

  const handleReplaceCurrent = useCallback(() => {
    if (isDocumentLocked) return;
    const { matches, currentMatchIndex, replaceQuery } = useSearchStore.getState();
    const activeMatch = matches[currentMatchIndex];
    if (!activeMatch) return;

    const flushedEditingId = flushDirtyActiveEditor();
    // If the currently-edited segment had unsaved changes, flushing them invalidates the stale
    // match offsets for that segment; let SearchUI recompute matches before replacing it.
    if (flushedEditingId && flushedEditingId === activeMatch.segmentId) {
      return;
    }

    const segment = getLiveSegments().find((s) => s.id === activeMatch.segmentId);
    if (!segment?.isFinal) return;

    if (activeMatch.field === 'translation') {
      if (!segment.translation) return;
      const nextTranslation =
        segment.translation.slice(0, activeMatch.startIndex) +
        replaceQuery +
        segment.translation.slice(activeMatch.startIndex + activeMatch.length);
      if (nextTranslation === segment.translation) return;
      pushHistorySnapshot('search.replaced_one', 'Match replaced');
      updateSegment(segment.id, { translation: nextTranslation });
      return;
    }

    const nextText = replaceRangeInHtml(
      segment.text,
      activeMatch.startIndex,
      activeMatch.length,
      replaceQuery
    );
    if (nextText === segment.text) return;
    pushHistorySnapshot('search.replaced_one', 'Match replaced');
    updateSegment(segment.id, { text: nextText });
  }, [
    flushDirtyActiveEditor,
    getLiveSegments,
    isDocumentLocked,
    pushHistorySnapshot,
    updateSegment,
  ]);

  const handleReplaceAll = useCallback(() => {
    if (isDocumentLocked) return;
    const { query, replaceQuery, caseSensitive, includeTranslation } = useSearchStore.getState();
    if (!query.trim()) return;

    flushDirtyActiveEditor();

    let totalReplaced = 0;
    const nextSegments = getLiveSegments().map((segment) => {
      if (!segment.isFinal) return segment;
      const textResult = replaceAllInHtml(segment.text, query, replaceQuery, caseSensitive);
      const transResult =
        includeTranslation && segment.translation
          ? replaceAllInPlainText(segment.translation, query, replaceQuery, caseSensitive)
          : { text: segment.translation, count: 0 };

      const segmentCount = textResult.count + transResult.count;
      if (segmentCount === 0) return segment;
      totalReplaced += segmentCount;
      return {
        ...segment,
        text: textResult.html,
        translation: transResult.text,
      };
    });

    if (totalReplaced === 0) return;
    pushHistorySnapshot('search.replaced_all', 'Replaced {{count}} matches', {
      labelParams: { count: totalReplaced },
    });
    setSegments(nextSegments);
  }, [flushDirtyActiveEditor, getLiveSegments, isDocumentLocked, pushHistorySnapshot, setSegments]);

  useEffect(() => {
    if (!isActive) return;

    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing) return;
      const hasMod = e.ctrlKey || e.metaKey;
      if (!hasMod) return;

      const key = e.key.toLowerCase();
      const activeElement = document.activeElement;

      if (key === 'f' && !e.shiftKey && !e.altKey) {
        if (!isFocusedInEditorShell(activeElement)) return;
        e.preventDefault();
        openSearch({ replace: false });
        return;
      }

      if (key === 'h' && !e.shiftKey && !e.altKey) {
        if (!isFocusedInEditorShell(activeElement)) return;
        e.preventDefault();
        openSearch({ replace: true });
        return;
      }

      if (isDocumentLocked || isAnyDialogOpen()) return;
      if (
        activeElement instanceof HTMLElement &&
        (activeElement.tagName === 'INPUT' ||
          activeElement.tagName === 'TEXTAREA' ||
          activeElement.isContentEditable)
      ) {
        return;
      }
      if (!isFocusedInEditorShell(activeElement)) return;

      if ((key === 'z' || e.code === 'KeyZ') && !e.shiftKey && !e.altKey) {
        e.preventDefault();
        handleUndo();
        return;
      }

      if (
        (((key === 'z' || e.code === 'KeyZ') && e.shiftKey) ||
          ((key === 'y' || e.code === 'KeyY') && !e.shiftKey)) &&
        !e.altKey
      ) {
        e.preventDefault();
        handleRedo();
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [handleRedo, handleUndo, isActive, isDocumentLocked, openSearch]);

  // Calculate total words/characters ignoring HTML markup
  const wordCount = useMemo(() => countTranscriptWords(segments), [segments]);

  const virtuosoComponents = useMemo(
    () => ({
      Header: TranscriptListHeader,
      Footer: TranscriptListFooter,
    }),
    []
  );

  // Scroll to active match
  useEffect(() => {
    if (isActive && isSearchOpen && searchMatches.length > 0 && searchMatchIndex >= 0) {
      const match = searchMatches[searchMatchIndex];
      const segmentIndex = segmentsRef.current.findIndex((s) => s.id === match.segmentId);

      if (segmentIndex !== -1 && virtuosoRef.current) {
        virtuosoRef.current.scrollToIndex({
          index: segmentIndex,
          align: 'center',
          behavior: 'smooth',
        });
      }
    }
  }, [isActive, isSearchOpen, searchMatchIndex, searchMatches]);

  if (segments.length === 0) {
    return (
      <div className="empty-state">
        <PlusCircleIcon />
        <p style={{ whiteSpace: 'pre-line' }}>{t('editor.empty_state')}</p>
      </div>
    );
  }

  return (
    <div
      ref={editorContainerRef}
      className="transcript-editor"
      onWheel={onUserInteraction}
      onTouchMove={onUserInteraction}
    >
      <EditorToolbar
        onDocumentUndo={handleUndo}
        onDocumentRedo={handleRedo}
        onSplit={handleSplit}
      />
      {(wordCount > 0 || detachMode !== null) && (
        <TranscriptScrollFollowBadge
          detachMode={detachMode}
          onResume={resumeFollow}
          wordCount={wordCount}
        />
      )}
      <TranscriptUIContext.Provider value={uiStore}>
        <Virtuoso<TranscriptSegment, TranscriptContext>
          ref={virtuosoRef}
          scrollerRef={scrollerRef}
          className="transcript-list"
          data={segments}
          computeItemKey={computeItemKey}
          context={contextValue}
          itemContent={itemContent}
          components={virtuosoComponents}
          atBottomStateChange={atBottomStateChange}
          atBottomThreshold={60}
        />
      </TranscriptUIContext.Provider>
      {isActive && (
        <SearchUI
          isDocumentLocked={isDocumentLocked}
          onReplaceCurrent={handleReplaceCurrent}
          onReplaceAll={handleReplaceAll}
        />
      )}
      <EnrollSpeakerSampleModal
        isOpen={Boolean(enrollTargetSegment)}
        onClose={() => setEnrollTargetSegment(null)}
        segment={enrollTargetSegment}
        audioPath={resolvedAudioPath}
      />
    </div>
  );
}

export default TranscriptEditor;
