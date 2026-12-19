import { Mic } from 'lucide-react';
import type React from 'react';
import { useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useStore } from 'zustand';
import { useShallow } from 'zustand/react/shallow';
import { useBoundSessionId } from '../../contexts/TranscriptSessionContext';
import {
  buildSpeakerCorrectionProfileSections,
  speakerCorrectionService,
} from '../../services/speakerCorrectionService';
import { useTaskProjectId } from '../../services/task/taskProjectContext';
import { useConfigStore } from '../../stores/configStore';
import { isAnyDialogOpen, useDialogStore } from '../../stores/dialogStore';
import { getSegmentMatches, useSearchStore } from '../../stores/searchStore';
import { consumePendingEditorCaret } from '../../stores/transcriptRuntimeStore';
import { useTranscriptSessionStore } from '../../stores/transcriptSessionStore';
import { DEFAULT_LLM_STATE, resolveSidecarKey } from '../../stores/transcriptSidecarState';
import { useTranscriptSidecarStore } from '../../stores/transcriptSidecarStore';
import type { TranscriptSegment } from '../../types/transcript';
import { needsWordBoundarySpace } from '../../utils/cjkTypography';
import { formatDisplayTime } from '../../utils/exportFormats';
import { renderHighlightedPlainText } from '../../utils/searchHighlight';
import { resolvePlainTextOffsetFromPoint } from '../../utils/transcriptEditorUtils';
import { CheckIcon, CloseIcon, EditIcon, MergeIcon, TrashIcon } from '../Icons';
import { Button, IconButton } from '../ui/Button';
import { Tooltip } from '../ui/Tooltip';
import { type EditorInitialCaret, SegmentEditor } from './SegmentEditor';
import { SegmentTimestamp } from './SegmentTimestamp';
import { SegmentTokens } from './SegmentTokens';
import { TranscriptUIContext } from './TranscriptUIContext';

export type MergeDisabledReason = 'not-final' | 'different-speaker' | null;

/** Props for SegmentItem component. */
export interface SegmentItemProps {
  segment: TranscriptSegment;
  index: number;
  showSpeakerLabel?: boolean;
  canMergeWithPrev?: boolean;
  canMergeWithNext?: boolean;
  mergeDisabledReason?: MergeDisabledReason;
  initialCaret?: EditorInitialCaret;
  onSeek: (time: number) => void;
  onEdit: (id: string, caret?: EditorInitialCaret) => void;
  onSave: (id: string, text: string) => void;
  onSaveAndNavigate?: (id: string, text: string, direction: 'next' | 'prev') => void;
  onCancel?: (id: string) => void;
  onSaveTranslation?: (id: string, translation: string) => void;
  onDelete: (id: string) => void;
  onMergeWithPrev?: (id: string, currentText: string) => void;
  onMergeWithNext: (id: string) => void;
  onSplit?: (id: string, leftText: string, rightText: string) => void;
  onUndo?: () => void;
  onRedo?: () => void;
  onEnrollSample?: (segment: TranscriptSegment) => void;
  onAnimationEnd: (id: string) => void;
}

/**
 * Individual transcript segment item.
 * Supports viewing, seeking, editing, deleting, and merging.
 */
export function SegmentItem({
  segment,
  index,
  showSpeakerLabel = false,
  canMergeWithPrev = false,
  canMergeWithNext = true,
  mergeDisabledReason = null,
  initialCaret,
  onSeek,
  onEdit,
  onSave,
  onSaveAndNavigate,
  onCancel,
  onSaveTranslation,
  onDelete,
  onMergeWithPrev,
  onMergeWithNext,
  onSplit,
  onUndo,
  onRedo,
  onEnrollSample,
  onAnimationEnd,
}: SegmentItemProps): React.JSX.Element {
  const { t } = useTranslation();
  const showError = useDialogStore((state) => state.showError);

  // Subscribe to UI state via context store to avoid parent re-renders and global store noise
  const uiStore = useContext(TranscriptUIContext);
  if (!uiStore) throw new Error('SegmentItem must be used within TranscriptUIContext');

  const isActive = useStore(
    uiStore,
    useCallback((state) => state.activeSegmentId === segment.id, [segment.id])
  );
  const isEditing = useStore(
    uiStore,
    useCallback((state) => state.editingSegmentId === segment.id, [segment.id])
  );
  const isNew = useStore(
    uiStore,
    useCallback((state) => state.newSegmentIds.has(segment.id), [segment.id])
  );
  const isAligning = useStore(
    uiStore,
    useCallback((state) => state.aligningSegmentIds.has(segment.id), [segment.id])
  );

  // LLM state (translation visibility)
  const boundSessionId = useBoundSessionId();
  const sourceHistoryId = useTranscriptSessionStore((state) => state.sourceHistoryId);
  const updateSegment = useTranscriptSessionStore((state) => state.updateSegment);
  // Read live canonical text from the session store while editing so SegmentEditor never mounts
  // with a stale Virtuoso item prop when segments and editingSegmentId change in the same tick
  // (e.g. double-Backspace merge or undo/redo into edit mode).
  const liveEditingText = useTranscriptSessionStore(
    useCallback(
      (state) =>
        isEditing ? state.segments.find((item) => item.id === segment.id)?.text : undefined,
      [isEditing, segment.id]
    )
  );
  const editorInitialHtml = liveEditingText ?? segment.text;
  const sidecarKey = resolveSidecarKey(boundSessionId, sourceHistoryId);
  const isTranslationVisible = useTranscriptSidecarStore(
    (state) =>
      state.llmStates[sidecarKey]?.isTranslationVisible ?? DEFAULT_LLM_STATE.isTranslationVisible
  );
  const speakerProfiles = useConfigStore((state) => state.config.speakerProfiles);

  // Subscribe to store for hasNext to avoid passing unstable props
  const hasNext = useStore(
    uiStore,
    useCallback((state) => index < state.totalSegments - 1, [index])
  );
  const isDocumentLocked = useStore(
    uiStore,
    useCallback((state) => Boolean(state.isDocumentLocked), [])
  );

  const isLocked = !segment.isFinal || isDocumentLocked;

  // Translation editing state
  const [isEditingTranslation, setIsEditingTranslation] = useState(false);
  const [translationDraft, setTranslationDraft] = useState('');
  const lastSyncedTranslationRef = useRef<string | undefined>(undefined);
  const translationInputRef = useRef<HTMLTextAreaElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const isTranslationActionClickedRef = useRef(false);
  const isWindowBlurredRef = useRef(false);
  const resolvedInitialCaretRef = useRef<EditorInitialCaret>('end');
  const prevIsEditingRef = useRef(false);

  if (isEditing && !prevIsEditingRef.current) {
    resolvedInitialCaretRef.current =
      initialCaret !== undefined
        ? initialCaret
        : consumePendingEditorCaret(segment.id, 'end', boundSessionId);
  }
  prevIsEditingRef.current = isEditing;

  // Keep open translation draft in sync if external actions (e.g. Find & Replace) update it.
  useEffect(() => {
    if (!isEditingTranslation) {
      lastSyncedTranslationRef.current = undefined;
      return;
    }
    const external = segment.translation;
    if (lastSyncedTranslationRef.current === undefined) {
      lastSyncedTranslationRef.current = external;
      return;
    }
    if (external !== lastSyncedTranslationRef.current) {
      lastSyncedTranslationRef.current = external;
      setTranslationDraft(external ?? '');
    }
  }, [isEditingTranslation, segment.translation]);

  useEffect(() => {
    if (!isEditingTranslation) {
      isWindowBlurredRef.current = false;
      return undefined;
    }

    const handleWindowBlur = (event: Event) => {
      if (event.target === window) {
        isWindowBlurredRef.current = true;
      }
    };
    const handleWindowFocus = () => {
      isWindowBlurredRef.current = false;
    };
    window.addEventListener('blur', handleWindowBlur, true);
    window.addEventListener('focus', handleWindowFocus);
    return () => {
      window.removeEventListener('blur', handleWindowBlur, true);
      window.removeEventListener('focus', handleWindowFocus);
    };
  }, [isEditingTranslation]);

  useEffect(() => {
    if (isLocked && isEditingTranslation) {
      setIsEditingTranslation(false);
    }
  }, [isEditingTranslation, isLocked]);

  const adjustTextareaHeight = useCallback((el: HTMLTextAreaElement | null) => {
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${Math.max(28, el.scrollHeight)}px`;
  }, []);
  const getFullTranslation = useCallback(() => {
    if (segment.translation && segment.draftTranslation) {
      const space = needsWordBoundarySpace(segment.translation, segment.draftTranslation)
        ? ' '
        : '';
      return `${segment.translation}${space}${segment.draftTranslation}`;
    }
    return segment.translation || segment.draftTranslation || '';
  }, [segment.translation, segment.draftTranslation]);

  const handleStartTranslationEdit = useCallback(() => {
    if (isLocked) return;
    setTranslationDraft(getFullTranslation());
    setIsEditingTranslation(true);
  }, [isLocked, getFullTranslation]);

  const handleSaveTranslation = useCallback(
    (text: string) => {
      const trimmed = text.trim();
      const previous = (segment.translation ?? '').trim();
      const hasChange = trimmed !== previous || Boolean(segment.draftTranslation);
      if (hasChange) {
        if (onSaveTranslation) {
          onSaveTranslation(segment.id, trimmed);
        } else {
          updateSegment(segment.id, { translation: trimmed, draftTranslation: undefined });
        }
      }
      setIsEditingTranslation(false);
    },
    [onSaveTranslation, segment.draftTranslation, segment.id, segment.translation, updateSegment]
  );

  const handleCancelTranslation = useCallback(() => {
    setIsEditingTranslation(false);
    setTranslationDraft(getFullTranslation());
  }, [getFullTranslation]);

  useEffect(() => {
    if (isEditingTranslation && translationInputRef.current) {
      translationInputRef.current.focus();
      const len = translationInputRef.current.value.length;
      translationInputRef.current.setSelectionRange(len, len);
      adjustTextareaHeight(translationInputRef.current);
    }
  }, [isEditingTranslation, adjustTextareaHeight]);

  const handleTranslationKeyDown = useCallback(
    (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
      if (e.nativeEvent.isComposing) {
        return;
      }
      if (e.key === 'Enter' && !e.shiftKey) {
        e.preventDefault();
        e.stopPropagation();
        handleSaveTranslation(translationDraft);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        handleCancelTranslation();
        return;
      }
    },
    [handleSaveTranslation, handleCancelTranslation, translationDraft]
  );

  const handleTranslationBlur = useCallback(
    (e: React.FocusEvent<HTMLTextAreaElement>) => {
      if (
        isTranslationActionClickedRef.current ||
        isWindowBlurredRef.current ||
        (typeof document !== 'undefined' && !document.hasFocus()) ||
        isAnyDialogOpen()
      ) {
        return;
      }
      const nextTarget = e.relatedTarget;
      if (
        nextTarget instanceof HTMLElement &&
        nextTarget.closest('.audio-player, .search-ui-container')
      ) {
        return;
      }
      handleSaveTranslation(translationDraft);
    },
    [handleSaveTranslation, translationDraft]
  );

  // Search matches
  // Optimize: Select only what we need to avoid re-renders on every store change
  const matches = useSearchStore(
    useShallow((state) => getSegmentMatches(state.matches, segment.id))
  );
  const textMatches = useMemo(() => matches.filter((m) => m.field !== 'translation'), [matches]);
  const translationMatches = useMemo(
    () => matches.filter((m) => m.field === 'translation'),
    [matches]
  );
  const setActiveMatch = useSearchStore(useCallback((state) => state.setActiveMatch, []));

  // Select active match only if it belongs to this segment
  // This prevents re-renders when the active match changes but is in a different segment
  const activeMatch = useSearchStore(
    useCallback(
      (state) => {
        const match = state.matches[state.currentMatchIndex];
        return match && match.segmentId === segment.id ? match : null;
      },
      [segment.id]
    )
  );
  const activeTextMatch = activeMatch && activeMatch.field !== 'translation' ? activeMatch : null;
  const activeTranslationMatch =
    activeMatch && activeMatch.field === 'translation' ? activeMatch : null;

  // Local state stores HTML for the editor
  const [isSpeakerMenuOpen, setIsSpeakerMenuOpen] = useState(false);
  const [showAllSpeakerProfiles, setShowAllSpeakerProfiles] = useState(false);
  const [isApplyingSpeakerProfile, setIsApplyingSpeakerProfile] = useState(false);
  const [isDeleteConfirmOpen, setIsDeleteConfirmOpen] = useState(false);
  const speakerMenuRef = useRef<HTMLDivElement>(null);
  const deleteConfirmRef = useRef<HTMLDivElement>(null);
  const deleteButtonRef = useRef<HTMLButtonElement>(null);
  const deleteConfirmBtnRef = useRef<HTMLButtonElement>(null);
  const currentProjectId = useTaskProjectId(boundSessionId, sourceHistoryId);

  useEffect(() => {
    if (isLocked && isDeleteConfirmOpen) {
      setIsDeleteConfirmOpen(false);
    }
  }, [isDeleteConfirmOpen, isLocked]);

  useEffect(() => {
    if (!isDeleteConfirmOpen) {
      return undefined;
    }

    deleteConfirmBtnRef.current?.focus({ preventScroll: true });

    const handlePointerDown = (event: MouseEvent) => {
      if (!deleteConfirmRef.current?.contains(event.target as Node)) {
        setIsDeleteConfirmOpen(false);
      }
    };

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        setIsDeleteConfirmOpen(false);
        deleteButtonRef.current?.focus({ preventScroll: true });
      }
    };

    document.addEventListener('mousedown', handlePointerDown);
    document.addEventListener('keydown', handleKeyDown, true);
    return () => {
      document.removeEventListener('mousedown', handlePointerDown);
      document.removeEventListener('keydown', handleKeyDown, true);
    };
  }, [isDeleteConfirmOpen]);

  const speakerProfileSections = useMemo(
    () => buildSpeakerCorrectionProfileSections(speakerProfiles, currentProjectId),
    [speakerProfiles, currentProjectId]
  );
  const hasSecondarySpeakerProfiles = speakerProfileSections.secondaryProfiles.length > 0;
  const speakerGroupId = segment.speakerAttribution?.groupId || segment.speaker?.id || '';
  const speakerCandidates = segment.speakerAttribution?.candidates || [];
  const canResetSpeakerGroup = Boolean(
    segment.speakerAttribution && segment.speakerAttribution.state !== 'anonymous'
  );
  const isSpeakerEnabledForSegment = Boolean(segment.speaker || segment.speakerAttribution);
  const showEnrollAction = Boolean(onEnrollSample && isSpeakerEnabledForSegment);

  useEffect(() => {
    if (!isSpeakerMenuOpen) {
      return undefined;
    }

    const handlePointerDown = (event: MouseEvent) => {
      if (!speakerMenuRef.current?.contains(event.target as Node)) {
        setIsSpeakerMenuOpen(false);
        setShowAllSpeakerProfiles(false);
      }
    };

    document.addEventListener('mousedown', handlePointerDown);
    return () => document.removeEventListener('mousedown', handlePointerDown);
  }, [isSpeakerMenuOpen]);

  function handleTextClick(e: React.MouseEvent): void {
    if (isEditing || e.detail >= 2) {
      return;
    }
    const selection = window.getSelection();
    if (selection && !selection.isCollapsed && selection.toString().length > 0) {
      return;
    }
    onSeek(segment.start);
  }

  function handleTextDoubleClick(e: React.MouseEvent): void {
    if (!isEditing && !isLocked) {
      e.stopPropagation();
      const targetRoot =
        contentRef.current?.querySelector<HTMLElement>('.segment-text') ?? contentRef.current;
      const offset = targetRoot
        ? resolvePlainTextOffsetFromPoint(targetRoot, e.clientX, e.clientY)
        : null;
      onEdit(segment.id, offset ?? 'end');
    }
  }

  function handleSave(text: string): void {
    onSave(segment.id, text);
  }

  function handleSaveAndNavigate(text: string, direction: 'next' | 'prev'): void {
    if (onSaveAndNavigate) {
      onSaveAndNavigate(segment.id, text, direction);
    } else {
      onSave(segment.id, text);
    }
  }

  function handleCancel(): void {
    if (onCancel) {
      onCancel(segment.id);
    } else {
      onSave(segment.id, segment.text);
    }
  }

  function handleSplitSegment(leftText: string, rightText: string): void {
    if (onSplit) {
      onSplit(segment.id, leftText, rightText);
    }
  }

  function handleMergeWithPrev(currentText: string): void {
    if (onMergeWithPrev) {
      onMergeWithPrev(segment.id, currentText);
    }
  }

  function closeSpeakerMenu(): void {
    setIsSpeakerMenuOpen(false);
    setShowAllSpeakerProfiles(false);
  }

  function handleSpeakerBadgeClick(e: React.MouseEvent): void {
    e.stopPropagation();
    if (isLocked) {
      return;
    }
    setIsSpeakerMenuOpen((current) => {
      const next = !current;
      if (!next) {
        setShowAllSpeakerProfiles(false);
      }
      return next;
    });
  }

  async function handleSpeakerProfileSelect(profileId: string): Promise<void> {
    if (!speakerGroupId || isLocked) {
      return;
    }

    try {
      setIsApplyingSpeakerProfile(true);
      await speakerCorrectionService.assignProfileToSpeakerGroup(
        speakerGroupId,
        profileId,
        currentProjectId,
        { sessionId: boundSessionId, historyId: sourceHistoryId }
      );
      closeSpeakerMenu();
    } catch (error) {
      await showError({
        code: 'speaker_correction.apply_failed',
        messageKey: 'editor.speaker_correction_failed',
        messageParams: {
          defaultValue: 'Failed to update speaker labels for this transcript.',
        },
        cause: error,
      });
    } finally {
      setIsApplyingSpeakerProfile(false);
    }
  }

  async function handleResetSpeakerGroup(): Promise<void> {
    if (!speakerGroupId || isLocked) {
      return;
    }

    try {
      setIsApplyingSpeakerProfile(true);
      await speakerCorrectionService.resetGroupToAnonymous(speakerGroupId, {
        sessionId: boundSessionId,
        historyId: sourceHistoryId,
      });
      closeSpeakerMenu();
    } catch (error) {
      await showError({
        code: 'speaker_correction.apply_failed',
        messageKey: 'editor.speaker_correction_failed',
        messageParams: {
          defaultValue: 'Failed to update speaker labels for this transcript.',
        },
        cause: error,
      });
    } finally {
      setIsApplyingSpeakerProfile(false);
    }
  }

  function handleAnimationEnd(e: React.AnimationEvent): void {
    // Only respond to our fade-in animation, not animations on child elements
    if (isNew && e.animationName === 'segmentFadeIn' && e.target === e.currentTarget) {
      onAnimationEnd(segment.id);
    }
  }

  const classNames = [
    'transcript-segment',
    isActive ? 'active' : '',
    isEditing ? 'editing' : '',
    isNew ? 'segment-new' : '',
    isDeleteConfirmOpen ? 'is-delete-confirm-open' : '',
  ]
    .filter(Boolean)
    .join(' ');

  const speakerBadge =
    showSpeakerLabel && segment.speaker ? (
      <div className="speaker-badge-shell" ref={speakerMenuRef}>
        <Tooltip
          content={isLocked ? t('editor.locked_not_final') : undefined}
          placement="top"
          triggerDisabled={isLocked}
          disabled={!isLocked}
        >
          <button
            type="button"
            className="speaker-badge-button"
            data-testid={`speaker-badge-${segment.id}`}
            aria-expanded={isSpeakerMenuOpen}
            aria-haspopup="menu"
            aria-label={t('editor.change_speaker_label', {
              speaker: segment.speaker.label,
              defaultValue: `Change speaker ${segment.speaker.label}`,
            })}
            onClick={handleSpeakerBadgeClick}
            disabled={isLocked}
          >
            {segment.speaker.label}
          </button>
        </Tooltip>

        {isSpeakerMenuOpen && (
          <div
            className="speaker-correction-menu"
            data-testid={`speaker-correction-menu-${segment.id}`}
            role="menu"
            onClick={(event) => event.stopPropagation()}
          >
            <div className="speaker-correction-menu-header">
              <div className="speaker-correction-menu-title">
                {t('editor.speaker_correction_title', {
                  defaultValue: 'Assign speaker profile',
                })}
              </div>
              <div className="speaker-correction-menu-hint">
                {t('editor.speaker_correction_hint', {
                  defaultValue: 'Applies to every matching speaker segment in this transcript.',
                })}
              </div>
            </div>

            {speakerProfileSections.primaryProfiles.length === 0 && !hasSecondarySpeakerProfiles ? (
              <div className="speaker-correction-empty">
                {t('editor.speaker_correction_empty', {
                  defaultValue: 'No speaker profiles yet. Add them in Settings > Vocabulary.',
                })}
              </div>
            ) : (
              <>
                {speakerCandidates.length > 0 && (
                  <div className="speaker-correction-list">
                    {speakerCandidates.map((candidate) => (
                      <button
                        key={`${segment.id}-${candidate.profileId}`}
                        type="button"
                        className="speaker-correction-option"
                        role="menuitem"
                        disabled={isApplyingSpeakerProfile}
                        onClick={() => void handleSpeakerProfileSelect(candidate.profileId)}
                      >
                        {candidate.profileName}
                      </button>
                    ))}
                  </div>
                )}

                <div className="speaker-correction-list">
                  {speakerProfileSections.primaryProfiles.map((profile) => (
                    <button
                      key={profile.id}
                      type="button"
                      className="speaker-correction-option"
                      role="menuitem"
                      disabled={isApplyingSpeakerProfile}
                      onClick={() => void handleSpeakerProfileSelect(profile.id)}
                    >
                      {profile.name}
                    </button>
                  ))}
                </div>

                {canResetSpeakerGroup && (
                  <div className="speaker-correction-secondary">
                    <button
                      type="button"
                      className="speaker-correction-expand"
                      onClick={() => void handleResetSpeakerGroup()}
                    >
                      {t('editor.speaker_review_reset', {
                        defaultValue: 'Restore anonymous label',
                      })}
                    </button>
                  </div>
                )}

                <div className="speaker-correction-secondary">
                  <button
                    type="button"
                    className="speaker-correction-option"
                    style={{ display: 'flex', alignItems: 'center', gap: '6px' }}
                    onClick={() => {
                      closeSpeakerMenu();
                      onEnrollSample?.(segment);
                    }}
                  >
                    <Mic size={14} />
                    <span>
                      {t('editor.enroll_speaker_sample', {
                        defaultValue: 'Enroll as Voice Sample',
                      })}
                    </span>
                  </button>
                </div>

                {hasSecondarySpeakerProfiles && (
                  <div className="speaker-correction-secondary">
                    <button
                      type="button"
                      className="speaker-correction-expand"
                      data-testid={`speaker-correction-expand-${segment.id}`}
                      onClick={() => setShowAllSpeakerProfiles((current) => !current)}
                    >
                      {showAllSpeakerProfiles
                        ? t('editor.speaker_correction_hide_more', {
                            defaultValue: 'Hide more profiles',
                          })
                        : t('editor.speaker_correction_show_more', {
                            defaultValue: 'Show all speaker profiles',
                          })}
                    </button>

                    {showAllSpeakerProfiles && (
                      <div className="speaker-correction-list">
                        {speakerProfileSections.secondaryProfiles.map((profile) => (
                          <button
                            key={profile.id}
                            type="button"
                            className="speaker-correction-option secondary"
                            role="menuitem"
                            disabled={isApplyingSpeakerProfile}
                            onClick={() => void handleSpeakerProfileSelect(profile.id)}
                          >
                            {profile.name}
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                )}
              </>
            )}
          </div>
        )}
      </div>
    ) : null;

  return (
    <div
      className={classNames}
      data-segment-id={segment.id}
      data-segment-index={index}
      onAnimationEnd={handleAnimationEnd}
    >
      {speakerBadge && <div className="segment-speaker-row">{speakerBadge}</div>}

      <div className="transcript-segment-main">
        <SegmentTimestamp start={segment.start} onSeek={onSeek} />

        <div
          ref={contentRef}
          className="segment-content"
          onClick={handleTextClick}
          onDoubleClick={handleTextDoubleClick}
        >
          {isEditing ? (
            <SegmentEditor
              segmentId={segment.id}
              sessionId={boundSessionId}
              initialHtml={editorInitialHtml}
              initialCaret={resolvedInitialCaretRef.current}
              canMergeWithPrev={canMergeWithPrev && Boolean(onMergeWithPrev)}
              onSave={handleSave}
              onSaveAndNavigate={handleSaveAndNavigate}
              onCancel={handleCancel}
              onSplit={handleSplitSegment}
              onMergeWithPrev={onMergeWithPrev ? handleMergeWithPrev : undefined}
              onDocumentUndo={onUndo}
              onDocumentRedo={onRedo}
            />
          ) : (
            <SegmentTokens
              segment={segment}
              isActive={isActive}
              onSeek={onSeek}
              matches={textMatches}
              activeMatch={activeTextMatch}
              onMatchClick={setActiveMatch}
              onEditTranslation={!isLocked ? handleStartTranslationEdit : undefined}
              onEnrollSample={showEnrollAction ? () => onEnrollSample?.(segment) : undefined}
            />
          )}
          {isAligning && (
            <Tooltip content={t('editor.aligning')} placement="top">
              <span className="segment-aligning-indicator" aria-label={t('editor.aligning')} />
            </Tooltip>
          )}
          {isTranslationVisible &&
            ((typeof segment.translation === 'string' && segment.translation.length > 0) ||
              (typeof segment.draftTranslation === 'string' &&
                segment.draftTranslation.length > 0) ||
              isEditingTranslation) &&
            (isEditingTranslation ? (
              <div
                className="segment-translation-editor"
                onClick={(e) => e.stopPropagation()}
                onDoubleClick={(e) => e.stopPropagation()}
              >
                <textarea
                  ref={translationInputRef}
                  className="segment-translation-input"
                  value={translationDraft}
                  onChange={(e) => {
                    setTranslationDraft(e.target.value);
                    adjustTextareaHeight(e.target);
                  }}
                  onKeyDown={handleTranslationKeyDown}
                  onBlur={handleTranslationBlur}
                  rows={1}
                  placeholder={t('editor.translation_placeholder', {
                    defaultValue: 'Enter translation...',
                  })}
                />
                <div className="segment-translation-actions">
                  <IconButton
                    tier="ghost"
                    size="xs"
                    className="segment-translation-save-btn"
                    icon={<CheckIcon width={14} height={14} />}
                    onMouseDown={(e) => {
                      e.preventDefault();
                      isTranslationActionClickedRef.current = true;
                    }}
                    onClick={(e) => {
                      e.stopPropagation();
                      handleSaveTranslation(translationDraft);
                      isTranslationActionClickedRef.current = false;
                    }}
                    aria-label={t('common.save', { defaultValue: 'Save' })}
                  />
                  <IconButton
                    tier="ghost"
                    size="xs"
                    className="segment-translation-cancel-btn"
                    icon={<CloseIcon width={14} height={14} />}
                    onMouseDown={(e) => {
                      e.preventDefault();
                      isTranslationActionClickedRef.current = true;
                    }}
                    onClick={(e) => {
                      e.stopPropagation();
                      handleCancelTranslation();
                      isTranslationActionClickedRef.current = false;
                    }}
                    aria-label={t('common.cancel', { defaultValue: 'Cancel' })}
                  />
                </div>
              </div>
            ) : (
              <div
                className="segment-translation"
                onDoubleClick={(e) => {
                  e.stopPropagation();
                  if (!isLocked) {
                    handleStartTranslationEdit();
                  }
                }}
              >
                <span className="segment-translation-text">
                  {translationMatches.length > 0
                    ? renderHighlightedPlainText(
                        segment.translation ?? '',
                        translationMatches,
                        activeTranslationMatch,
                        setActiveMatch
                      )
                    : segment.translation}
                </span>
                {segment.draftTranslation && (
                  <>
                    {needsWordBoundarySpace(segment.translation, segment.draftTranslation)
                      ? ' '
                      : null}
                    <span className="segment-draft-tail" style={{ opacity: 0.6 }}>
                      {segment.draftTranslation}
                    </span>
                  </>
                )}
                {!isLocked && (
                  <IconButton
                    tier="ghost"
                    size="xs"
                    className="segment-translation-edit-btn"
                    icon={<EditIcon width={12} height={12} />}
                    onClick={(e) => {
                      e.stopPropagation();
                      handleStartTranslationEdit();
                    }}
                    aria-label={t('editor.edit_translation', {
                      defaultValue: 'Edit translation',
                    })}
                  />
                )}
              </div>
            ))}
        </div>

        <div className="segment-actions">
          <IconButton
            tier="ghost"
            size="sm"
            icon={<EditIcon />}
            onClick={(e) => {
              e.stopPropagation();
              onEdit(segment.id);
            }}
            disabled={isLocked}
            tooltip={
              !segment.isFinal
                ? t('editor.locked_not_final')
                : isDocumentLocked
                  ? t('editor.locked_processing', { defaultValue: 'Processing...' })
                  : t('editor.edit_tooltip')
            }
            aria-label={t('editor.edit_label', { time: formatDisplayTime(segment.start) })}
          />
          {hasNext && (
            <IconButton
              tier="ghost"
              size="sm"
              icon={<MergeIcon />}
              onClick={(e) => {
                e.stopPropagation();
                onMergeWithNext(segment.id);
              }}
              disabled={isLocked || !canMergeWithNext}
              tooltip={
                !segment.isFinal
                  ? t('editor.locked_not_final')
                  : isDocumentLocked
                    ? t('editor.locked_processing', { defaultValue: 'Processing...' })
                    : !canMergeWithNext
                      ? mergeDisabledReason === 'different-speaker'
                        ? t('editor.locked_merge_different_speaker', {
                            defaultValue: 'Cannot merge segments with different speakers',
                          })
                        : t('editor.locked_merge_not_final')
                      : t('editor.merge_tooltip')
              }
              aria-label={t('editor.merge_label', { time: formatDisplayTime(segment.start) })}
            />
          )}
          {showEnrollAction && (
            <IconButton
              tier="ghost"
              size="sm"
              icon={<Mic size={14} />}
              onClick={(e) => {
                e.stopPropagation();
                onEnrollSample?.(segment);
              }}
              disabled={isLocked}
              aria-label={t('editor.enroll_speaker_sample', {
                defaultValue: 'Enroll as Voice Sample',
              })}
            />
          )}
          <div className="segment-delete-shell" ref={deleteConfirmRef}>
            <IconButton
              ref={deleteButtonRef}
              tier="ghost"
              tone="danger"
              size="sm"
              active={isDeleteConfirmOpen}
              icon={<TrashIcon />}
              onClick={(e) => {
                e.stopPropagation();
                if (isLocked) return;
                closeSpeakerMenu();
                setIsDeleteConfirmOpen((open) => !open);
              }}
              disabled={isLocked}
              aria-expanded={isDeleteConfirmOpen}
              aria-haspopup="true"
              tooltip={
                isDeleteConfirmOpen
                  ? false
                  : !segment.isFinal
                    ? t('editor.locked_not_final')
                    : isDocumentLocked
                      ? t('editor.locked_processing', { defaultValue: 'Processing...' })
                      : t('editor.delete_tooltip')
              }
              aria-label={t('editor.delete_label', { time: formatDisplayTime(segment.start) })}
            />
            {isDeleteConfirmOpen && (
              <div
                className="segment-delete-confirm-popover"
                role="group"
                aria-label={t('editor.delete_confirm_title', { defaultValue: 'Confirm Delete' })}
                onClick={(e) => e.stopPropagation()}
                onDoubleClick={(e) => e.stopPropagation()}
              >
                <Button
                  ref={deleteConfirmBtnRef}
                  tier="primary"
                  tone="danger"
                  size="xs"
                  onClick={(e) => {
                    e.stopPropagation();
                    setIsDeleteConfirmOpen(false);
                    onDelete(segment.id);
                  }}
                >
                  {t('common.delete', { defaultValue: 'Delete' })}
                </Button>
                <Button
                  tier="ghost"
                  size="xs"
                  onClick={(e) => {
                    e.stopPropagation();
                    setIsDeleteConfirmOpen(false);
                    deleteButtonRef.current?.focus({ preventScroll: true });
                  }}
                >
                  {t('common.cancel', { defaultValue: 'Cancel' })}
                </Button>
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
