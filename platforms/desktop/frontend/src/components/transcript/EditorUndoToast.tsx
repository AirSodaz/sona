import type React from 'react';
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useBoundSessionId } from '../../contexts/TranscriptSessionContext';
import { useTranscriptEditHistoryStore } from '../../stores/transcriptEditHistoryStore';
import { useTranscriptSessionStore } from '../../stores/transcriptSessionStore';
import { CloseIcon, UndoIcon } from '../Icons';
import { Button, IconButton } from '../ui/Button';

const TOAST_AUTO_DISMISS_MS = 5000;

interface EditorUndoToastProps {
  onUndo: () => void;
}

/**
 * Lightweight bottom-left toast allowing instant undo after destructive/bulk editor actions
 * (delete segment, merge segments, replace all).
 */
export function EditorUndoToast({ onUndo }: EditorUndoToastProps): React.JSX.Element | null {
  const { t } = useTranslation();
  const boundSessionId = useBoundSessionId();
  const sourceHistoryId = useTranscriptSessionStore((state) => state.sourceHistoryId);
  const toast = useTranscriptEditHistoryStore((state) => state.toast);
  const dismissToast = useTranscriptEditHistoryStore((state) => state.dismissToast);
  const [isPaused, setIsPaused] = useState(false);

  const isVisible = Boolean(
    toast && toast.sessionId === boundSessionId && toast.sourceHistoryId === sourceHistoryId
  );

  useEffect(() => {
    if (!isVisible || !toast || isPaused) {
      return undefined;
    }

    const elapsed = Date.now() - toast.timestamp;
    const remaining = Math.max(0, TOAST_AUTO_DISMISS_MS - elapsed);
    const timer = window.setTimeout(() => {
      dismissToast(toast.id);
    }, remaining);

    return () => window.clearTimeout(timer);
  }, [dismissToast, isPaused, isVisible, toast]);

  if (!isVisible || !toast) {
    return null;
  }

  return (
    <div
      className="editor-undo-toast"
      role="status"
      aria-live="polite"
      onMouseEnter={() => setIsPaused(true)}
      onMouseLeave={() => setIsPaused(false)}
      onFocus={() => setIsPaused(true)}
      onBlur={() => setIsPaused(false)}
    >
      <span className="editor-undo-toast-label">
        {String(
          t(toast.labelKey, {
            ...toast.labelParams,
            defaultValue: toast.labelDefault,
          })
        )}
      </span>
      <Button
        tier="ghost"
        size="xs"
        className="editor-undo-toast-action"
        leftIcon={<UndoIcon width={14} height={14} />}
        onClick={onUndo}
      >
        {t('editor.undo', { defaultValue: 'Undo' })}
      </Button>
      <IconButton
        tier="ghost"
        size="xs"
        icon={<CloseIcon width={14} height={14} />}
        onClick={() => dismissToast(toast.id)}
        aria-label={t('common.close', { defaultValue: 'Close' })}
      />
    </div>
  );
}
