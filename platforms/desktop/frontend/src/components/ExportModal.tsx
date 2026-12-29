import React from 'react';
import { useTranslation } from 'react-i18next';
import { useAnimatedPresence } from '../hooks/useAnimatedPresence';
import { useExportActions } from '../hooks/useExportActions';
import { useConfigStore } from '../stores/configStore';
import { useTranscriptSessionStore } from '../stores/transcriptSessionStore';
import type { TranscriptSegment } from '../types/transcript';
import { formatCjkTypography } from '../utils/cjkTypography';
import type { ExportFormat } from '../utils/exportFormats';
import { logger } from '../utils/logger';
import { Dropdown } from './Dropdown';
import { CheckIcon, CopyIcon, FolderIcon } from './Icons';
import { Modal } from './Modal';
import { Button } from './ui/Button';

function decodeHtmlEntities(html: string): string {
  return html
    .replace(/&nbsp;/g, ' ')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&amp;/g, '&');
}

function htmlToPlainText(html: string): string {
  if (!html) return '';
  let text = html.replace(/<br\b[^>]*>/gi, '\n');
  text = text.replace(/<\/(p|div)>/gi, '\n');
  text = text.replace(/<\/?[^>]+(>|$)/g, '');
  return decodeHtmlEntities(text).trim();
}

function formatSegmentsToPlainText(
  segments: TranscriptSegment[],
  mode: 'original' | 'translation' | 'bilingual',
  bilingualOrder: 'original_first' | 'translation_first' = 'original_first'
): string {
  return segments
    .filter((seg) => seg.isFinal)
    .map((seg) => {
      const speakerLabel = seg.speaker?.label?.trim();
      const originalText = htmlToPlainText(seg.text || '');
      const translationText = formatCjkTypography(htmlToPlainText(seg.translation || ''));

      let text: string;
      if (mode === 'translation') {
        text = translationText;
      } else if (mode === 'bilingual') {
        if (originalText && translationText) {
          text =
            bilingualOrder === 'translation_first'
              ? `${translationText}\n${originalText}`
              : `${originalText}\n${translationText}`;
        } else {
          text = originalText || translationText;
        }
      } else {
        text = originalText;
      }

      if (!text) return '';

      if (speakerLabel) {
        return `${speakerLabel}: ${text}`;
      }
      return text;
    })
    .filter((text) => text.length > 0)
    .join('\n\n');
}

interface ExportModalProps {
  isOpen: boolean;
  onClose: () => void;
}

/**
 * Modal for exporting transcript segments with customizable options.
 */
export function ExportModal({ isOpen, onClose }: ExportModalProps): React.JSX.Element | null {
  const { isRendered } = useAnimatedPresence(isOpen, 130);

  if (!isRendered) {
    return null;
  }

  return <ExportModalContent isOpen={isOpen} onClose={onClose} />;
}

function ExportModalContent({ isOpen, onClose }: ExportModalProps): React.JSX.Element {
  const { t } = useTranslation();

  const {
    fileName,
    setFileName,
    directory,
    exportFormat,
    setExportFormat,
    exportMode,
    setExportMode,
    isExporting,
    hasTranslation,
    handleBrowse,
    handleExport,
  } = useExportActions({ isOpen, onSuccess: onClose });

  const captionBilingualOrder =
    useConfigStore((state) => state.config.captionBilingualOrder) || 'original_first';
  const segments = useTranscriptSessionStore((state) => state.segments);
  const [copied, setCopied] = React.useState(false);
  const timeoutRef = React.useRef<ReturnType<typeof setTimeout> | null>(null);

  React.useEffect(() => {
    return () => {
      if (timeoutRef.current) {
        clearTimeout(timeoutRef.current);
      }
    };
  }, []);

  const handleCopy = async () => {
    try {
      const plainText = formatSegmentsToPlainText(segments, exportMode, captionBilingualOrder);
      await navigator.clipboard.writeText(plainText);

      if (timeoutRef.current) {
        clearTimeout(timeoutRef.current);
      }
      setCopied(true);
      timeoutRef.current = setTimeout(() => {
        setCopied(false);
      }, 2000);
    } catch (error) {
      logger.error('Failed to copy transcript to clipboard:', error);
    }
  };

  const exportOptions = [
    { value: 'srt', label: 'SubRip (.srt)' },
    { value: 'vtt', label: 'WebVTT (.vtt)' },
    { value: 'json', label: 'JSON (.json)' },
    { value: 'txt', label: 'Plain Text (.txt)' },
    { value: 'md', label: 'Markdown (.md)' },
  ];

  const modeOptions = [
    { value: 'original', label: t('export.mode_original') },
    { value: 'translation', label: t('export.mode_translation'), disabled: !hasTranslation },
    { value: 'bilingual', label: t('export.mode_bilingual'), disabled: !hasTranslation },
  ];

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={t('export.modal_title')}
      size="md"
      footer={
        <div
          style={{
            display: 'flex',
            width: '100%',
            justifyContent: 'space-between',
            alignItems: 'center',
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px', marginRight: 'auto' }}>
            <Button
              tier="secondary"
              feedback={copied ? 'success' : 'idle'}
              leftIcon={<CopyIcon width={16} height={16} />}
              onClick={handleCopy}
            >
              {t('export.copy_to_clipboard')}
            </Button>
            {copied && (
              <CheckIcon
                data-testid="copy-success-check"
                className="export-copy-success-icon"
                width={16}
                height={16}
              />
            )}
          </div>
          <div style={{ display: 'flex', gap: '8px' }}>
            <Button tier="secondary" onClick={onClose} disabled={isExporting}>
              {t('common.cancel')}
            </Button>
            <Button tier="primary" loading={isExporting} onClick={handleExport}>
              {isExporting ? t('export.exporting') : t('export.button')}
            </Button>
          </div>
        </div>
      }
    >
      <div style={{ display: 'flex', flexDirection: 'column', gap: 'var(--spacing-lg)' }}>
        {/* Filename */}
        <div style={{ display: 'flex', flexDirection: 'column', gap: 'var(--spacing-xs)' }}>
          <label
            style={{ fontWeight: 500, color: 'var(--color-text-primary)', fontSize: '0.875rem' }}
          >
            {t('export.filename')}
          </label>
          <input
            type="text"
            value={fileName}
            onChange={(e) => setFileName(e.target.value)}
            style={{
              padding: '8px 12px',
              borderRadius: 'var(--radius-sm)',
              border: '1px solid var(--color-border)',
              background: 'var(--color-bg-input)',
              color: 'var(--color-text-primary)',
              outline: 'none',
            }}
            placeholder={t('export.filename')}
          />
        </div>

        {/* Directory */}
        <div style={{ display: 'flex', flexDirection: 'column', gap: 'var(--spacing-xs)' }}>
          <label
            style={{ fontWeight: 500, color: 'var(--color-text-primary)', fontSize: '0.875rem' }}
          >
            {t('export.directory')}
          </label>
          <div style={{ display: 'flex', gap: '8px' }}>
            <input
              type="text"
              value={directory}
              readOnly
              style={{
                flex: 1,
                padding: '8px 12px',
                borderRadius: 'var(--radius-sm)',
                border: '1px solid var(--color-border)',
                background: 'var(--color-bg-subtle)',
                color: 'var(--color-text-secondary)',
                fontSize: '0.875rem',
                cursor: 'default',
              }}
            />
            <Button
              tier="secondary"
              leftIcon={<FolderIcon width={16} height={16} />}
              onClick={handleBrowse}
            >
              {t('settings.browse')}
            </Button>
          </div>
        </div>

        <div style={{ display: 'flex', gap: 'var(--spacing-lg)' }}>
          {/* Format */}
          <div
            style={{ flex: 1, display: 'flex', flexDirection: 'column', gap: 'var(--spacing-xs)' }}
          >
            <label
              htmlFor="export-format-select"
              style={{ fontWeight: 500, color: 'var(--color-text-primary)', fontSize: '0.875rem' }}
            >
              {t('export.format')}
            </label>
            <Dropdown
              id="export-format-select"
              value={exportFormat}
              onChange={(val) => setExportFormat(val as ExportFormat)}
              options={exportOptions}
              style={{ width: '100%' }}
              aria-label={t('export.format')}
            />
          </div>

          {/* Mode Selection */}
          <div
            style={{ flex: 1, display: 'flex', flexDirection: 'column', gap: 'var(--spacing-xs)' }}
          >
            <label
              htmlFor="export-mode-select"
              style={{ fontWeight: 500, color: 'var(--color-text-primary)', fontSize: '0.875rem' }}
            >
              {t('panel.mode_selection')}
            </label>
            <Dropdown
              id="export-mode-select"
              value={exportMode}
              onChange={(val) => setExportMode(val as 'original' | 'translation' | 'bilingual')}
              options={modeOptions}
              style={{ width: '100%' }}
              aria-label={t('panel.mode_selection')}
            />
          </div>
        </div>
      </div>
    </Modal>
  );
}
