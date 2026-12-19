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
import { useTranscriptEditHistoryStore } from '../../stores/transcriptEditHistoryStore';
import { useTranscriptPlaybackStore } from '../../stores/transcriptPlaybackStore';
import { setPendingEditorCaret } from '../../stores/transcriptRuntimeStore';
import { useTranscriptSessionStore } from '../../stores/transcriptSessionStore';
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
import { EditorUndoToast } from './EditorUndoToast';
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
  onAnimationEnd: (id: string) => void;
  onEnrollSample: (segment: TranscriptSegment) => void;
}

interface TranscriptEditorProps {
  /** Whether this editor's shell is currently visible and owns keyboard shortcuts/search UI. */
  isActive?: boolean;
}

function isFocusedInEditorShell(activeElement: Element | null): boolean {
  if (!activeElement || activeElement === document.body) {
    return true;
  }
  if (!(activeElement instanceof HTMLElement)) {
    return false;
  }
  return Boolean(
    activeElement.closest('.projects-detail-pane') || activeElement.closest('.panel-right')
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
  const virtuosoRef = useRef<VirtuosoHandle>(null);

  const segments = useTranscriptSessionStore((state) => state.segments);
  const sourceHistoryId = useTranscriptSessionStore((state) => state.sourceHistoryId);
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

  // Keep refs to live values so Virtuoso item callbacks remain stable
  const segmentsRef = useRef(segments);
  const editingSegmentIdRef = useRef(editingSegmentId);
  const sourceHistoryIdRef = useRef(sourceHistoryId);

  useEffect(() => {
    segmentsRef.current = segments;
  }, [segments]);

  useEffect(() => {
    editingSegmentIdRef.current = editingSegmentId;
  }, [editingSegmentId]);

  useEffect(() => {
    sourceHistoryIdRef.current = sourceHistoryId;
  }, [sourceHistoryId]);

  const pushHistorySnapshot = useCallback(
    (
      labelKey: string,
      labelDefault: string,
      options?: { showToast?: boolean; labelParams?: Record<string, string | number> }
    ) => {
      useTranscriptEditHistoryStore.getState().pushSnapshot(
        boundSessionId,
        sourceHistoryIdRef.current,
        {
          segments: segmentsRef.current,
          editingSegmentId: editingSegmentIdRef.current,
          labelKey,
          labelDefault,
          labelParams: options?.labelParams,
        },
        { showToast: options?.showToast }
      );
    },
    [boundSessionId]
  );

  const handleUndo = useCallback(() => {
    if (isDocumentLocked) return;
    const entry = useTranscriptEditHistoryStore
      .getState()
      .popUndo(
        boundSessionId,
        sourceHistoryIdRef.current,
        segmentsRef.current,
        editingSegmentIdRef.current
      );
    if (!entry) return;
    setSegments(entry.segments);
    setEditingSegmentId(entry.editingSegmentId);
  }, [boundSessionId, isDocumentLocked, setEditingSegmentId, setSegments]);

  const handleRedo = useCallback(() => {
    if (isDocumentLocked) return;
    const entry = useTranscriptEditHistoryStore
      .getState()
      .popRedo(
        boundSessionId,
        sourceHistoryIdRef.current,
        segmentsRef.current,
        editingSegmentIdRef.current
      );
    if (!entry) return;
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
      setPendingEditorCaret(id, caret);
      setEditingSegmentId(id);
    },
    [isDocumentLocked, setEditingSegmentId]
  );

  const commitSegmentText = useCallback(
    (id: string, text: string) => {
      const current = segmentsRef.current.find((segment) => segment.id === id);
      if (!current) return;
      if (!hasTranscriptHtmlChanged(current.text, text)) {
        return;
      }
      pushHistorySnapshot('editor.action_edit_segment', 'Segment edited');
      updateSegment(id, { text });
    },
    [pushHistorySnapshot, updateSegment]
  );

  const handleSave = useCallback(
    (id: string, text: string) => {
      commitSegmentText(id, text);
      setEditingSegmentId(null);
    },
    [commitSegmentText, setEditingSegmentId]
  );

  const handleSaveAndNavigate = useCallback(
    (id: string, text: string, direction: 'next' | 'prev') => {
      commitSegmentText(id, text);
      if (isDocumentLocked) {
        setEditingSegmentId(null);
        return;
      }

      const currentSegments = segmentsRef.current;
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
    [commitSegmentText, isDocumentLocked, setEditingSegmentId]
  );

  const handleCancel = useCallback(
    (_id: string) => {
      setEditingSegmentId(null);
    },
    [setEditingSegmentId]
  );

  const handleSaveTranslation = useCallback(
    (id: string, translation: string) => {
      if (isDocumentLocked) return;
      const current = segmentsRef.current.find((segment) => segment.id === id);
      if (!current) return;
      const previous = (current.translation ?? '').trim();
      if (translation === previous && !current.draftTranslation) {
        return;
      }
      pushHistorySnapshot('editor.action_edit_translation', 'Translation edited');
      updateSegment(id, { translation, draftTranslation: undefined });
    },
    [isDocumentLocked, pushHistorySnapshot, updateSegment]
  );

  const handleDelete = useCallback(
    (id: string) => {
      if (isDocumentLocked) return;
      const exists = segmentsRef.current.some((segment) => segment.id === id);
      if (!exists) return;
      pushHistorySnapshot('editor.deleted_segment', 'Segment deleted', { showToast: true });
      deleteSegment(id);
    },
    [deleteSegment, isDocumentLocked, pushHistorySnapshot]
  );

  const handleMergeWithPrev = useCallback(
    (id: string, currentText: string) => {
      if (isDocumentLocked) return;
      const currentSegments = segmentsRef.current;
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
      const prevRaw = stripParagraph(prev.text);
      const currRaw = stripParagraph(currentText);
      const joinSpace = needsWordBoundarySpace(prevRaw, currRaw) ? 1 : 0;
      const joinOffset = extractPlainTextFromHtml(prevRaw).length + joinSpace;

      pushHistorySnapshot('editor.merged_segments', 'Segments merged', { showToast: true });
      if (hasTranscriptHtmlChanged(current.text, currentText)) {
        updateSegment(id, { text: currentText });
      }
      mergeSegments(prev.id, id);
      setPendingEditorCaret(prev.id, joinOffset);
      setEditingSegmentId(prev.id);
    },
    [isDocumentLocked, mergeSegments, pushHistorySnapshot, setEditingSegmentId, updateSegment]
  );

  const handleMergeWithNext = useCallback(
    (id: string) => {
      if (isDocumentLocked) return;
      const currentSegments = segmentsRef.current;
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
      pushHistorySnapshot('editor.merged_segments', 'Segments merged', { showToast: true });
      mergeSegments(id, next.id);
    },
    [isDocumentLocked, mergeSegments, pushHistorySnapshot]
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
      handleAnimationEnd,
      handleSaveTranslation,
      handleEnrollSample,
    ]
  );

  const itemContent = useCallback(
    (index: number, segment: TranscriptSegment, context: TranscriptContext) => {
      const previousSegment = index > 0 ? segmentsRef.current[index - 1] : null;
      const nextSegment =
        index < segmentsRef.current.length - 1 ? segmentsRef.current[index + 1] : null;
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
          onEnrollSample={context.onEnrollSample}
          onAnimationEnd={context.onAnimationEnd}
        />
      );
    },
    []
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
    const segment = segmentsRef.current.find((s) => s.id === activeMatch.segmentId);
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
  }, [isDocumentLocked, pushHistorySnapshot, updateSegment]);

  const handleReplaceAll = useCallback(() => {
    if (isDocumentLocked) return;
    const { query, replaceQuery, caseSensitive, includeTranslation } = useSearchStore.getState();
    if (!query.trim()) return;

    let totalReplaced = 0;
    const nextSegments = segmentsRef.current.map((segment) => {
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
      showToast: true,
      labelParams: { count: totalReplaced },
    });
    setSegments(nextSegments);
  }, [isDocumentLocked, pushHistorySnapshot, setSegments]);

  useEffect(() => {
    if (!isActive) return;

    const handleKeyDown = (e: KeyboardEvent) => {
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

      if (key === 'z' && !e.shiftKey && !e.altKey) {
        e.preventDefault();
        handleUndo();
        return;
      }

      if (((key === 'z' && e.shiftKey) || (key === 'y' && !e.shiftKey)) && !e.altKey) {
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
        {isActive && <EditorUndoToast onUndo={handleUndo} />}
      </div>
    );
  }

  return (
    <div className="transcript-editor" onWheel={onUserInteraction} onTouchMove={onUserInteraction}>
      <EditorToolbar />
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
      {isActive && <EditorUndoToast onUndo={handleUndo} />}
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
