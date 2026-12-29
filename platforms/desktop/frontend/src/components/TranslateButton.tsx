import type { FocusEvent, KeyboardEvent } from 'react';
import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useBoundSessionId } from '../contexts/TranscriptSessionContext';
import { useAnimatedPresence } from '../hooks/useAnimatedPresence';
import { updateBatchTranslation } from '../services/batch/batchTranslationRuntime';
import {
  getActiveLlmConfig,
  getFeatureLlmConfig,
  isLlmConfigComplete,
} from '../services/llm/configUtils';
import { resolveItemPipeline } from '../services/projectPipeline';
import { recordingTranslation } from '../services/recordingTranslationRuntime';
import {
  selectIsDocumentEditorLocked,
  useDocumentMutationLockStore,
} from '../services/task/documentMutationCoordinator';
import {
  updateBatchPipelineSnapshot,
  useTaskProjectContext,
} from '../services/task/taskProjectContext';
import { toggleLiveTranslation } from '../services/tauri/recognizer';
import { translationService } from '../services/translationService';
import { useConfigStore } from '../stores/configStore';
import { useDialogStore } from '../stores/dialogStore';
import { useEffectiveConfigStore } from '../stores/effectiveConfigStore';
import { useProjectStore } from '../stores/projectStore';
import { useTranscriptRuntimeStore } from '../stores/transcriptRuntimeStore';
import { useTranscriptSessionStore } from '../stores/transcriptSessionStore';
import { DEFAULT_LLM_STATE, resolveSidecarKey } from '../stores/transcriptSidecarState';
import { useTranscriptSidecarStore } from '../stores/transcriptSidecarStore';
import { useTranscriptStore } from '../stores/transcriptStore';
import { DEFAULT_PROJECT_PIPELINE } from '../types/project';
import {
  ChevronDownIcon,
  EditIcon,
  LanguagesIcon,
  PlayIcon,
  ProcessingIcon,
  ViewIcon,
  ViewOffIcon,
} from './Icons';
import { TranslationLanguagePairSelector } from './TranslationLanguagePairSelector';
import type { TranslationLanguagePair } from './translationLanguageOptions';
import { Button } from './ui/Button';

/** Props for TranslateButton. */
interface TranslateButtonProps {
  /** Optional CSS class name. */
  className?: string;
}

/**
 * Dropdown button component for translating transcript segments.
 *
 * @param props - Component props.
 * @return The translate button component.
 */
export function TranslateButton({ className = '' }: TranslateButtonProps) {
  const { t } = useTranslation();
  const showError = useDialogStore((state) => state.showError);
  const [isOpen, setIsOpen] = useState(false);
  const { isRendered: isMenuRendered, isClosing: isMenuClosing } = useAnimatedPresence(isOpen, 110);
  const [placement, setPlacement] = useState({ top: false, maxHeight: 390 });
  const menuId = useId();
  const triggerId = useId();
  const dropdownRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const closeMenu = useCallback(() => setIsOpen(false), []);
  const closeAndRestoreFocus = () => {
    closeMenu();
    triggerRef.current?.focus();
  };
  const segments = useTranscriptSessionStore((state) => state.segments);
  const isRecording = useTranscriptRuntimeStore((state) => state.isRecording);
  const recordingSessionId = useTranscriptStore((state) => state.recordingSessionId);

  // LLM state
  const boundSessionId = useBoundSessionId();
  const sourceHistoryId = useTranscriptSessionStore((state) => state.sourceHistoryId);
  const sidecarKey = resolveSidecarKey(boundSessionId, sourceHistoryId);
  const isLiveSession =
    isRecording &&
    (recordingSessionId
      ? boundSessionId === recordingSessionId
      : !sourceHistoryId || sourceHistoryId === 'current');
  const llmState =
    useTranscriptSidecarStore((state) => state.llmStates[sidecarKey]) || DEFAULT_LLM_STATE;
  const { isTranslating, translationProgress, isTranslationVisible, isRetranscribing } = llmState;
  const isDocumentLocked = useDocumentMutationLockStore((state) =>
    selectIsDocumentEditorLocked(state.locks, boundSessionId, sourceHistoryId)
  );
  const updateLlmState = useTranscriptSidecarStore((state) => state.updateLlmState);

  const config = useEffectiveConfigStore((state) => state.config);
  const setConfig = useConfigStore((state) => state.setConfig);
  const projects = useProjectStore((state) => state.projects);
  const { batchItem, projectId, pipelineSnapshot } = useTaskProjectContext(
    boundSessionId,
    sourceHistoryId
  );
  const isBatchPostProcessing =
    batchItem?.status === 'processing' && batchItem.lastKnownStage !== 'transcribing';
  const projectPipeline = pipelineSnapshot ?? resolveItemPipeline(projectId, projects, config);
  const batchConfig = batchItem?.resolvedConfigSnapshot;
  const mediaContext = batchItem?.mediaServerContext ?? batchItem?.embyContext;
  const stream = isLiveSession ? recordingTranslation(recordingSessionId) : undefined;
  const effectiveTargetLang =
    stream?.translation.targetLanguage ??
    mediaContext?.targetLanguage ??
    projectPipeline.targetLanguage ??
    batchConfig?.realtimeTranslationTargetLanguage ??
    config.translationLanguage ??
    'zh';
  const effectiveSourceLang =
    (stream ? (stream.translation.sourceLanguage ?? 'auto') : undefined) ??
    mediaContext?.sourceLanguage ??
    batchConfig?.realtimeTranslationSourceLanguage ??
    config.realtimeTranslationSourceLanguage ??
    'auto';
  const effectiveConfig = batchConfig ?? config;
  const realtimeTranslationEnabled = effectiveConfig.realtimeTranslationEnabled ?? false;

  const translationLlm = getFeatureLlmConfig(effectiveConfig, 'translation');
  const isLocalOnnx = isLiveSession
    ? (effectiveConfig.realtimeTranslationEngine ?? 'onnx') === 'onnx'
    : translationLlm?.strategy === 'local_nmt' ||
      (!translationLlm && effectiveConfig.realtimeTranslationEngine === 'onnx');

  const hasTranslation = segments.some((segment) => Boolean(segment.translation?.trim()));
  useEffect(() => {
    if (!isOpen) return;
    const handleOutsideClick = (event: MouseEvent) => {
      if (!dropdownRef.current?.contains(event.target as Node)) closeMenu();
    };
    const updatePlacement = () => {
      const rect = triggerRef.current?.getBoundingClientRect();
      if (!rect) return;
      const below = window.innerHeight - rect.bottom;
      const top = below < 390 && rect.top > below;
      setPlacement({ top, maxHeight: Math.min(390, (top ? rect.top : below) - 8) });
    };
    updatePlacement();
    document.addEventListener('mousedown', handleOutsideClick);
    window.addEventListener('resize', updatePlacement);
    return () => {
      document.removeEventListener('mousedown', handleOutsideClick);
      window.removeEventListener('resize', updatePlacement);
    };
  }, [isOpen, closeMenu]);

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (!isOpen || event.key !== 'Escape' || event.nativeEvent.isComposing) return;
    event.preventDefault();
    event.stopPropagation();
    closeAndRestoreFocus();
  };

  const handleBlur = (event: FocusEvent<HTMLDivElement>) => {
    if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) closeMenu();
  };

  const handleStartTranslation = async () => {
    if (isTranslating) return;

    const llm =
      getFeatureLlmConfig(effectiveConfig, 'translation') ?? getActiveLlmConfig(effectiveConfig);
    if (!stream && !isLlmConfigComplete(llm)) {
      await showError({
        code: 'config.translation_model_missing',
        messageKey: 'errors.config.translation_model_missing',
        showCause: false,
      });
      return;
    }

    closeAndRestoreFocus();

    try {
      await translationService.translateCurrentTranscript(effectiveTargetLang, {
        sessionId: boundSessionId,
        sourceLanguage: effectiveSourceLang,
      });
    } catch (error) {
      await showError({
        code: 'translation.failed',
        messageKey: 'errors.translation.failed',
        cause: error,
      });
    }
  };

  const handleToggleVisibility = () => {
    updateLlmState({ isTranslationVisible: !isTranslationVisible }, sidecarKey);
    closeAndRestoreFocus();
  };

  const handleToggleRealtime = async () => {
    const nextEnabled = !realtimeTranslationEnabled;
    setConfig({ realtimeTranslationEnabled: nextEnabled });
    if (!isLiveSession) return;
    if (stream) {
      stream.updateTranslation({ enabled: nextEnabled });
      return;
    }
    try {
      await toggleLiveTranslation({
        enabled: nextEnabled,
        sourceLang: effectiveSourceLang,
        targetLang: effectiveTargetLang,
        catchupSegments: nextEnabled ? segments.filter((s) => s.isFinal) : null,
      });
    } catch (error) {
      setConfig({ realtimeTranslationEnabled: !nextEnabled });
      await showError({
        code: 'translation.failed',
        messageKey: 'errors.translation.failed',
        cause: error,
      });
    }
  };

  const handlePairChange = ({ source, target }: TranslationLanguagePair) => {
    setConfig({
      realtimeTranslationSourceLanguage: source,
      realtimeTranslationTargetLanguage: target,
      translationLanguage: target,
    });
    const transcriptStore = useTranscriptStore.getState();
    const nextPipeline = { ...projectPipeline, targetLanguage: target };
    if (boundSessionId && transcriptStore.sessions[boundSessionId]) {
      transcriptStore.setSessionProjectContext(boundSessionId, projectId, nextPipeline);
    }
    if (batchItem) {
      updateBatchPipelineSnapshot(batchItem.id, nextPipeline, source, target);
      updateBatchTranslation(batchItem.id, target, source);
    }
    if (projectId && projectPipeline.isProjectPipeline && target !== effectiveTargetLang) {
      const projectStore = useProjectStore.getState();
      const project = projectStore.projects.find((entry) => entry.id === projectId);
      if (project) {
        void projectStore
          .updateProjectPipeline(projectId, {
            ...(project.pipeline ?? DEFAULT_PROJECT_PIPELINE),
            targetLanguage: target,
          })
          .catch((error) =>
            showError({
              code: 'translation.failed',
              messageKey: 'errors.translation.failed',
              cause: error,
            })
          );
      }
    }
    if (stream) {
      stream.updateTranslation({
        targetLanguage: target,
        sourceLanguage: source === 'auto' ? undefined : source,
      });
    } else if (isLiveSession && realtimeTranslationEnabled) {
      void toggleLiveTranslation({
        enabled: true,
        sourceLang: source,
        targetLang: target,
        catchupSegments: segments.filter((segment) => segment.isFinal),
      }).catch((error) =>
        showError({
          code: 'translation.failed',
          messageKey: 'errors.translation.failed',
          cause: error,
        })
      );
    }
  };

  if (segments.length === 0) return null;

  return (
    <div
      className={`export-menu ${className}`} // Reuse export-menu styles for consistency
      ref={dropdownRef}
      onKeyDown={handleKeyDown}
      onBlur={handleBlur}
      style={{ display: 'inline-block' }}
    >
      <Button
        ref={triggerRef}
        id={triggerId}
        tier="ghost"
        size="md"
        className="export-menu-trigger"
        onClick={() => {
          if (isOpen) {
            closeMenu();
          } else {
            setIsOpen(true);
          }
        }}
        disabled={isRetranscribing}
        aria-haspopup="dialog"
        aria-expanded={isOpen}
        aria-controls={isOpen ? menuId : undefined}
        tooltip={
          isTranslating
            ? t('translation.translating')
            : t('translation.translate_all', { defaultValue: 'Translate Transcript' })
        }
        tooltipPos="bottom"
        aria-label={
          isTranslating
            ? t('translation.translating')
            : t('translation.translate_all', { defaultValue: 'Translate Transcript' })
        }
      >
        {isTranslating ? (
          <>
            <ProcessingIcon />
            <span style={{ fontSize: '0.75rem', fontWeight: 600 }}>{translationProgress}%</span>
          </>
        ) : (
          <LanguagesIcon />
        )}
        <ChevronDownIcon className="export-menu-chevron" width={12} height={12} />
      </Button>

      {isMenuRendered && (
        <div
          id={menuId}
          className={`export-dropdown translation-menu-dropdown position-${placement.top ? 'top' : 'bottom'} sona-popover-motion`}
          data-origin={placement.top ? 'bottom-right' : 'top-right'}
          data-closing={isMenuClosing ? 'true' : undefined}
          aria-hidden={isMenuClosing ? 'true' : undefined}
          inert={isMenuClosing || undefined}
          role="dialog"
          aria-labelledby={triggerId}
          style={{ maxHeight: placement.maxHeight }}
        >
          {isLiveSession ? (
            <div
              style={{
                padding: '8px 12px',
                margin: '4px 6px',
                background: 'var(--color-bg-secondary)',
                borderRadius: 'var(--radius-md)',
                border: '1px solid var(--color-border)',
              }}
            >
              <div
                style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}
              >
                <div style={{ display: 'flex', flexDirection: 'column' }}>
                  <span style={{ fontSize: '0.85rem', fontWeight: 600 }}>
                    {t('translation.realtime_toggle', {
                      defaultValue: 'Real-time Bilingual Translation',
                    })}
                  </span>
                  <span style={{ fontSize: '0.7rem', color: 'var(--color-text-secondary)' }}>
                    {t('translation.realtime_toggle_desc', {
                      defaultValue: 'Follow speech in real-time · Auto catch-up recorded segments',
                    })}
                  </span>
                </div>
                <label className="toggle-switch" style={{ cursor: 'pointer', margin: 0 }}>
                  <input
                    type="checkbox"
                    checked={realtimeTranslationEnabled}
                    onChange={handleToggleRealtime}
                    role="switch"
                    aria-checked={realtimeTranslationEnabled}
                    aria-label={t('translation.realtime_toggle', {
                      defaultValue: 'Real-time Bilingual Translation',
                    })}
                  />
                </label>
              </div>
            </div>
          ) : (
            <button
              type="button"
              className="export-dropdown-item"
              onClick={handleStartTranslation}
              disabled={
                isTranslating || isRetranscribing || isDocumentLocked || isBatchPostProcessing
              }
            >
              {hasTranslation ? <EditIcon /> : <PlayIcon />}
              <span>
                {(() => {
                  if (isTranslating)
                    return t('translation.translating', { defaultValue: 'Translating...' });
                  if (hasTranslation)
                    return t('translation.retranslate', { defaultValue: 'Retranslate' });
                  return t('translation.start', { defaultValue: 'Start Translation' });
                })()}
              </span>
            </button>
          )}
          <button type="button" className="export-dropdown-item" onClick={handleToggleVisibility}>
            {isTranslationVisible ? <ViewOffIcon /> : <ViewIcon />}
            <span>
              {isTranslationVisible
                ? t('translation.hide_bilingual', { defaultValue: 'Hide Translations' })
                : t('translation.show_bilingual', { defaultValue: 'Show Translations' })}
            </span>
          </button>

          <TranslationLanguagePairSelector
            pair={{ source: effectiveSourceLang, target: effectiveTargetLang }}
            localNmt={isLocalOnnx}
            disabled={isBatchPostProcessing}
            onChange={handlePairChange}
          />
        </div>
      )}
    </div>
  );
}
