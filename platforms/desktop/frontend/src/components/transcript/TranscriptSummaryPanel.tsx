import { Check, Pencil } from 'lucide-react';
import type React from 'react';
import { useCallback, useDeferredValue, useEffect, useId, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useBoundSessionId } from '../../contexts/TranscriptSessionContext';
import { useEscapeKey } from '../../hooks/useEscapeKey';
import { useModalBackdropOwner } from '../../hooks/useModalBackdropOwner';
import { isSummaryLlmConfigComplete } from '../../services/llm/configUtils';
import { summaryService } from '../../services/summaryService';
import { useConfigStore } from '../../stores/configStore';
import { useDialogStore } from '../../stores/dialogStore';
import { useEffectiveConfigStore } from '../../stores/effectiveConfigStore';
import { useTranscriptSessionStore } from '../../stores/transcriptSessionStore';
import { resolveSidecarKey } from '../../stores/transcriptSidecarState';
import { useTranscriptSidecarStore } from '../../stores/transcriptSidecarStore';
import { lightTokens } from '../../styles/tokens';
import { getSummaryTemplateOptions, resolveSummaryTemplate } from '../../utils/summaryTemplates';
import { Dropdown } from '../Dropdown';
import { ProcessingIcon, SummaryIcon, XIcon } from '../Icons';
import { ModalPortal } from '../ModalPortal';
import { ModalDragStrip } from '../titlebar/ModalDragStrip';
import { Button, IconButton } from '../ui/Button';
import { SummaryMarkdownContent } from './SummaryMarkdownContent';

interface TranscriptSummaryPanelProps {
  isOpen: boolean;
  onClose: () => void;
}

const SUMMARY_MANUAL_HINT_DISMISSED_KEY = 'sona_summary_manual_hint_dismissed';

/**
 * Modal dialog for displaying and generating transcript summaries.
 */
export function TranscriptSummaryPanel({
  isOpen,
  onClose,
}: TranscriptSummaryPanelProps): React.JSX.Element | null {
  const { t } = useTranslation();
  const bodyId = useId();
  const closeButtonRef = useRef<HTMLButtonElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const overlayRef = useRef<HTMLDivElement>(null);
  const modalRef = useRef<HTMLDivElement>(null);
  useModalBackdropOwner(overlayRef, isOpen);

  const boundSessionId = useBoundSessionId();
  const sourceHistoryId = useTranscriptSessionStore((state) => state.sourceHistoryId);
  const sidecarKey = resolveSidecarKey(boundSessionId, sourceHistoryId);
  const config = useEffectiveConfigStore((state) => state.config);
  const summaryState = useTranscriptSidecarStore((state) => state.summaryStates[sidecarKey]);
  const setConfig = useConfigStore((state) => state.setConfig);
  const showError = useDialogStore((state) => state.showError);

  const [copied, setCopied] = useState(false);
  const [isEditing, setIsEditing] = useState(false);
  const [isSaving, setIsSaving] = useState(false);
  const [isManualHintDismissed, setIsManualHintDismissed] = useState<boolean>(() => {
    try {
      return localStorage.getItem(SUMMARY_MANUAL_HINT_DISMISSED_KEY) === 'true';
    } catch {
      return false;
    }
  });
  const copyResetTimerRef = useRef<number | null>(null);
  const editContentRef = useRef('');
  const lastSavedContentRef = useRef('');
  const saveInFlightRef = useRef<Promise<boolean> | null>(null);
  const wasEditingRef = useRef(false);

  const handleDismissManualHint = useCallback(() => {
    setIsManualHintDismissed(true);
    try {
      localStorage.setItem(SUMMARY_MANUAL_HINT_DISMISSED_KEY, 'true');
    } catch {
      // Quietly ignore storage errors
    }
  }, []);

  const summaryConfigComplete = isSummaryLlmConfigComplete(config);
  const activeTemplate = useMemo(
    () =>
      resolveSummaryTemplate(
        summaryState?.activeTemplateId || config.summaryTemplateId,
        config.summaryCustomTemplates,
        t
      ),
    [config.summaryCustomTemplates, config.summaryTemplateId, summaryState?.activeTemplateId, t]
  );
  const templateOptions = useMemo(
    () => getSummaryTemplateOptions(config.summaryCustomTemplates, t),
    [config.summaryCustomTemplates, t]
  );
  const record = summaryState?.record;
  const streamingContent = summaryState?.streamingContent || '';
  const streamingThought = summaryState?.streamingThought || '';
  const isGenerating = summaryState?.isGenerating || false;
  const activeThought = isGenerating ? streamingThought : record?.thought || '';
  const generationProgress = summaryState?.generationProgress || 0;
  const displayContent = isGenerating ? streamingContent : record?.content || streamingContent;
  const [editContent, setEditContent] = useState(displayContent);
  const deferredDisplayContent = useDeferredValue(displayContent);
  const previewMarkdown = isGenerating ? deferredDisplayContent : displayContent;
  const activeCopyContent = isEditing ? editContent : displayContent;
  const persistDraftIfNeeded = useCallback(async (): Promise<boolean> => {
    if (saveInFlightRef.current) {
      return saveInFlightRef.current;
    }

    const nextContent = editContentRef.current;
    const hasStoredRecord = !!useTranscriptSidecarStore.getState().getSummaryState(sidecarKey)
      .record;
    if (nextContent === lastSavedContentRef.current || (!hasStoredRecord && !nextContent.trim())) {
      return true;
    }

    setIsSaving(true);
    const savePromise = summaryService
      .updateSummaryRecord(nextContent, {
        sessionId: boundSessionId,
        historyId: sourceHistoryId,
      })
      .then(() => {
        lastSavedContentRef.current = nextContent;
        return true;
      })
      .catch(async (error) => {
        await showError({
          code: 'summary.save_failed',
          messageKey: 'errors.summary.failed',
          cause: error,
        });
        return false;
      })
      .finally(() => {
        setIsSaving(false);
        saveInFlightRef.current = null;
      });

    saveInFlightRef.current = savePromise;
    return savePromise;
  }, [boundSessionId, showError, sidecarKey, sourceHistoryId]);

  const handleCloseRequest = useCallback(async () => {
    await persistDraftIfNeeded();
    setIsEditing(false);
    onClose();
  }, [onClose, persistDraftIfNeeded]);

  useEffect(() => {
    if (!isOpen) {
      setIsEditing(false);
    }
  }, [isOpen]);

  useEffect(() => {
    if (isGenerating && isEditing) {
      setIsEditing(false);
    }
  }, [isEditing, isGenerating]);

  useEffect(() => {
    editContentRef.current = displayContent;
    setEditContent(displayContent);
  }, [displayContent]);

  useEffect(() => {
    lastSavedContentRef.current = record?.content || '';
  }, [record?.content]);

  useEffect(() => {
    editContentRef.current = editContent;
  }, [editContent]);

  useEffect(() => {
    if (isOpen && sourceHistoryId) {
      void summaryService.loadSummary(sourceHistoryId);
    }
  }, [isOpen, sourceHistoryId]);

  useEffect(() => {
    if (!isOpen) {
      wasEditingRef.current = false;
      return;
    }
    if (isEditing) {
      wasEditingRef.current = true;
      requestAnimationFrame(() => {
        textareaRef.current?.focus();
      });
    } else if (wasEditingRef.current) {
      wasEditingRef.current = false;
      requestAnimationFrame(() => {
        closeButtonRef.current?.focus();
      });
    } else {
      requestAnimationFrame(() => {
        closeButtonRef.current?.focus();
      });
    }
  }, [isEditing, isOpen]);

  useEscapeKey(
    (e) => {
      e.preventDefault();
      void handleCloseRequest();
    },
    {
      enabled: isOpen,
      checkTopMost: true,
      containerRef: modalRef,
    }
  );

  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (!isOpen) {
        return;
      }
      if (e.key === 'Tab') {
        if (!modalRef.current) return;

        const focusable = modalRef.current.querySelectorAll(
          'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])'
        );
        if (focusable.length === 0) return;

        const first = focusable[0] as HTMLElement;
        const last = focusable[focusable.length - 1] as HTMLElement;

        const isFocusInside = modalRef.current.contains(document.activeElement);

        if (!isFocusInside) {
          e.preventDefault();
          first.focus();
        } else if (e.shiftKey && document.activeElement === first) {
          e.preventDefault();
          last.focus();
        } else if (!e.shiftKey && document.activeElement === last) {
          e.preventDefault();
          first.focus();
        }
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [isOpen]);

  useEffect(
    () => () => {
      if (copyResetTimerRef.current !== null) {
        window.clearTimeout(copyResetTimerRef.current);
      }
    },
    []
  );

  if (!isOpen) {
    return null;
  }

  const handleTemplateChange = async (templateId: string) => {
    await persistDraftIfNeeded();
    await summaryService.setActiveTemplate(templateId, {
      sessionId: boundSessionId,
      historyId: sourceHistoryId,
    });
    setConfig({ summaryTemplateId: templateId });
  };

  const handleGenerate = async () => {
    await persistDraftIfNeeded();
    setIsEditing(false);
    if (!summaryConfigComplete) {
      await showError({
        code: 'config.summary_model_missing',
        messageKey: 'errors.config.summary_model_missing',
        showCause: false,
      });
      return;
    }

    try {
      await summaryService.generateSummary({
        templateId: activeTemplate.id,
        sessionId: boundSessionId,
      });
    } catch (error) {
      await showError({
        code: 'summary.failed',
        messageKey: 'errors.summary.failed',
        cause: error,
      });
    }
  };

  const handleCopy = async () => {
    if (!activeCopyContent.trim() || !navigator.clipboard?.writeText) {
      return;
    }

    await navigator.clipboard.writeText(activeCopyContent);
    setCopied(true);

    if (copyResetTimerRef.current !== null) {
      window.clearTimeout(copyResetTimerRef.current);
    }

    copyResetTimerRef.current = window.setTimeout(() => {
      setCopied(false);
      copyResetTimerRef.current = null;
    }, 1600);
  };

  const handleToggleEditing = async () => {
    if (isGenerating) {
      return;
    }
    if (isEditing) {
      const saved = await persistDraftIfNeeded();
      if (saved) {
        setIsEditing(false);
      }
    } else {
      setEditContent(displayContent);
      editContentRef.current = displayContent;
      setIsEditing(true);
    }
  };

  const handleContentChange = (e: React.ChangeEvent<HTMLTextAreaElement>) => {
    setEditContent(e.target.value);
  };

  const handleBlur = async () => {
    await persistDraftIfNeeded();
  };

  const statusLabel = isGenerating
    ? streamingThought && !streamingContent
      ? t('settings.llm.reasoning_mode', { defaultValue: 'Thinking...' })
      : generationProgress > 0
        ? t('summary.generating_progress', { progress: generationProgress })
        : t('summary.generating_short')
    : isSaving
      ? t('summary.saving')
      : null;

  return (
    <ModalPortal>
      <div
        ref={overlayRef}
        className="settings-overlay"
        onClick={() => {
          void handleCloseRequest();
        }}
        style={{ zIndex: Number(lightTokens.zIndex.modal) }}
      >
        <ModalDragStrip
          shellRef={modalRef}
          onBackdropClick={() => {
            void handleCloseRequest();
          }}
          stopClickPropagation
        />
        <div
          ref={modalRef}
          className="dialog-modal transcript-summary-modal"
          onClick={(e) => e.stopPropagation()}
          role="dialog"
          aria-modal="true"
          aria-labelledby="summary-modal-title"
          style={{
            background: 'var(--color-bg-elevated)',
            borderRadius: 'var(--radius-lg)',
            boxShadow: 'var(--shadow-xl)',
            width: '700px',
            maxWidth: '92vw',
            maxHeight: '85vh',
            display: 'flex',
            flexDirection: 'column',
            border: '1px solid var(--color-border)',
            overflow: 'hidden',
          }}
        >
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              padding: 'var(--spacing-lg) var(--spacing-lg) var(--spacing-md)',
              borderBottom: '1px solid var(--color-border)',
            }}
          >
            <div style={{ display: 'flex', alignItems: 'baseline', gap: 'var(--spacing-md)' }}>
              <h3
                id="summary-modal-title"
                style={{
                  fontSize: '1.125rem',
                  fontWeight: 600,
                  color: 'var(--color-text-primary)',
                  margin: 0,
                }}
              >
                {t('summary.title')}
              </h3>
              {statusLabel && (
                <span
                  style={{
                    fontSize: '0.75rem',
                    color: isGenerating ? 'var(--color-primary)' : 'var(--color-warning)',
                    fontWeight: 500,
                  }}
                >
                  {statusLabel}
                </span>
              )}
            </div>
            <IconButton
              ref={closeButtonRef}
              tier="ghost"
              size="md"
              icon={<XIcon />}
              onClick={() => {
                void handleCloseRequest();
              }}
              aria-label={t('common.close')}
              tooltipPos="bottom-left"
            />
          </div>

          <div
            className="transcript-summary-panel-controls"
            style={{
              padding: 'var(--spacing-md) var(--spacing-lg)',
              background: 'var(--color-bg-secondary)',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 'var(--spacing-md)',
              flexWrap: 'wrap',
            }}
          >
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: '12px',
                flex: 1,
                minWidth: '260px',
              }}
            >
              <span
                style={{
                  fontSize: '0.8125rem',
                  fontWeight: 600,
                  color: 'var(--color-text-secondary)',
                  whiteSpace: 'nowrap',
                }}
              >
                {t('summary.templates_label')}
              </span>
              <div style={{ flex: 1, minWidth: '220px' }}>
                <Dropdown
                  value={activeTemplate.id}
                  onChange={(value: string) => {
                    void handleTemplateChange(value);
                  }}
                  options={templateOptions}
                  style={{ width: '100%' }}
                />
              </div>
            </div>

            <div
              className="transcript-summary-panel-actions"
              style={{ display: 'flex', gap: 'var(--spacing-sm)' }}
            >
              <Button
                tier="primary"
                size="sm"
                className="transcript-summary-generate-button"
                leftIcon={isGenerating ? <ProcessingIcon /> : <SummaryIcon />}
                onClick={handleGenerate}
                disabled={isGenerating || !summaryConfigComplete}
              >
                <span>
                  {isGenerating
                    ? t('summary.generating_short')
                    : record
                      ? t('summary.regenerate')
                      : t('summary.generate')}
                </span>
              </Button>

              <Button
                tier="secondary"
                size="sm"
                className="transcript-summary-edit-button"
                leftIcon={isEditing ? <Check size={14} /> : <Pencil size={14} />}
                onClick={() => {
                  void handleToggleEditing();
                }}
                disabled={isGenerating}
                aria-pressed={isEditing}
              >
                {isEditing
                  ? t('summary.done', { defaultValue: 'Done' })
                  : t('summary.edit', { defaultValue: 'Edit' })}
              </Button>

              <Button
                tier="secondary"
                size="sm"
                feedback={copied ? 'success' : 'idle'}
                className="transcript-summary-copy-button"
                onClick={handleCopy}
                disabled={!activeCopyContent.trim()}
              >
                {copied ? t('summary.copied') : t('summary.copy')}
              </Button>
            </div>
          </div>

          {!summaryConfigComplete && !isManualHintDismissed && (
            <div
              style={{
                margin: '0 var(--spacing-lg)',
                marginTop: 'var(--spacing-md)',
                padding: '10px 12px',
                borderRadius: 'var(--radius-sm)',
                border: '1px dashed var(--color-border)',
                background: 'var(--color-bg-secondary)',
                color: 'var(--color-text-secondary)',
                fontSize: '0.8125rem',
                lineHeight: 1.5,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: 'var(--spacing-md)',
              }}
            >
              <span>
                {t('summary.manual_only_hint', {
                  defaultValue:
                    'Configure an LLM service to generate summaries. You can still write and edit this summary manually.',
                })}
              </span>
              <IconButton
                tier="ghost"
                size="xs"
                icon={<XIcon width={14} height={14} />}
                onClick={handleDismissManualHint}
                aria-label={t('common.dismiss', { defaultValue: 'Dismiss' })}
                tooltipPos="left"
              />
            </div>
          )}

          <div
            id={bodyId}
            className="transcript-summary-panel-body"
            data-summary-template={activeTemplate.id}
            style={{
              flex: 1,
              overflowY: 'auto',
              padding: 'var(--spacing-lg)',
              border: 'none',
              background: 'var(--color-bg-primary)',
              display: 'flex',
              flexDirection: 'column',
            }}
          >
            {activeThought && (
              <details
                className="transcript-summary-thought-details"
                open={isGenerating && !streamingContent}
                style={{
                  marginBottom: 'var(--spacing-md)',
                  padding: '8px 12px',
                  borderRadius: 'var(--radius-sm)',
                  background: 'var(--color-bg-secondary)',
                  border: '1px solid var(--color-border)',
                  fontSize: '0.8125rem',
                  color: 'var(--color-text-secondary)',
                }}
              >
                <summary
                  style={{
                    cursor: 'pointer',
                    fontWeight: 600,
                    userSelect: 'none',
                    WebkitUserSelect: 'none',
                    display: 'flex',
                    alignItems: 'center',
                    gap: '6px',
                  }}
                >
                  <span>
                    {t('settings.llm.reasoning_mode', { defaultValue: 'Thinking Process' })}
                  </span>
                  {isGenerating && !streamingContent && (
                    <span style={{ fontSize: '0.75rem', opacity: 0.8 }}>...</span>
                  )}
                </summary>
                <div
                  style={{
                    marginTop: '8px',
                    whiteSpace: 'pre-wrap',
                    fontFamily: 'monospace',
                    lineHeight: 1.5,
                    maxHeight: '200px',
                    overflowY: 'auto',
                    padding: '6px 8px',
                    borderRadius: 'var(--radius-xs)',
                    background: 'var(--color-bg-tertiary, rgba(0, 0, 0, 0.03))',
                    userSelect: 'text',
                    WebkitUserSelect: 'text',
                    cursor: 'text',
                  }}
                >
                  {activeThought}
                </div>
              </details>
            )}
            {isEditing ? (
              <textarea
                ref={textareaRef}
                className="transcript-summary-content-text"
                aria-label={t('summary.title')}
                value={editContent}
                onChange={handleContentChange}
                onBlur={() => {
                  void handleBlur();
                }}
                placeholder={t('summary.placeholder')}
                style={{
                  flex: 1,
                  width: '100%',
                  border: 'none',
                  outline: 'none',
                  resize: 'none',
                  background: 'transparent',
                  padding: 0,
                  margin: 0,
                  display: 'block',
                  minHeight: '400px',
                }}
              />
            ) : displayContent.trim() ? (
              <div
                className="transcript-summary-markdown-view"
                style={{ flex: 1, minHeight: '400px' }}
              >
                <SummaryMarkdownContent
                  markdown={previewMarkdown}
                  tableRegionLabel={t('summary.table_region', { defaultValue: 'Summary table' })}
                />
              </div>
            ) : (
              <div
                className="transcript-summary-empty-state"
                style={{ flex: 1, minHeight: '400px' }}
              >
                <p>
                  {isGenerating
                    ? t('summary.generating_short')
                    : t('summary.empty_state', { template: activeTemplate.name })}
                </p>
                {!isGenerating && (
                  <Button
                    tier="secondary"
                    size="sm"
                    leftIcon={<Pencil size={14} />}
                    onClick={() => setIsEditing(true)}
                  >
                    {t('summary.start_writing')}
                  </Button>
                )}
              </div>
            )}
          </div>
        </div>
      </div>
    </ModalPortal>
  );
}

export default TranscriptSummaryPanel;
