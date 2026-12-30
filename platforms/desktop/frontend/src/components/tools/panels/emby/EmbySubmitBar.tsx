import { CaptionsOff, Check, Download, ListChecks } from 'lucide-react';
import type React from 'react';
import { useTranslation } from 'react-i18next';
import { Button, IconButton } from '../../../ui/Button';

export interface EmbySubmitBarProps {
  selectedCount: number;
  selectedInCurrentPageCount?: number;
  totalSelectableCount: number;
  missingSelectableCount?: number;
  isAllMissingSelected?: boolean;
  onToggleSelectAll: (checked: boolean) => void;
  onToggleSelectMissing?: () => void;
  onSubmitBatch: () => void;
  submittedNotice?: string | null;
  disabled?: boolean;
}

export function EmbySubmitBar({
  selectedCount,
  selectedInCurrentPageCount,
  totalSelectableCount,
  missingSelectableCount = 0,
  isAllMissingSelected = false,
  onToggleSelectAll,
  onToggleSelectMissing,
  onSubmitBatch,
  submittedNotice,
  disabled = false,
}: EmbySubmitBarProps): React.JSX.Element {
  const { t } = useTranslation();

  const currentSelectedCount = selectedInCurrentPageCount ?? selectedCount;
  const isAllSelected = totalSelectableCount > 0 && currentSelectedCount === totalSelectableCount;

  return (
    <div className="emby-submit-bar-wrapper">
      {submittedNotice && (
        <div className="emby-submitted-notice" role="status">
          <Check size={14} />
          <span>{submittedNotice}</span>
        </div>
      )}

      <div className="emby-submit-bar">
        <div className="projects-selection-copy">
          {t('projects.selected_count', {
            count: selectedCount,
            defaultValue: `${selectedCount} selected`,
          })}
        </div>

        <div className="projects-fab-actions">
          <IconButton
            tier="ghost"
            size="md"
            active={isAllSelected}
            aria-pressed={isAllSelected}
            className="projects-toolbar-icon"
            icon={<ListChecks size={16} />}
            onClick={() => onToggleSelectAll(!isAllSelected)}
            disabled={disabled || totalSelectableCount === 0}
            aria-label={t('common.select_all', { defaultValue: 'Select All' })}
            tooltipPos="top"
          />
          <IconButton
            tier="ghost"
            size="md"
            active={isAllMissingSelected}
            aria-pressed={isAllMissingSelected}
            className="projects-toolbar-icon"
            icon={<CaptionsOff size={16} />}
            onClick={onToggleSelectMissing}
            disabled={disabled || missingSelectableCount === 0 || !onToggleSelectMissing}
            aria-label={t('emby.select_missing', { defaultValue: 'Select Missing Subtitles' })}
            tooltipPos="top"
          />
          <div className="projects-toolbar-divider" />
          <Button
            tier="primary"
            size="sm"
            className="emby-submit-btn"
            leftIcon={<Download size={14} />}
            disabled={selectedCount === 0 || disabled}
            onClick={onSubmitBatch}
          >
            <span>
              {t('emby.submit_btn_compact', {
                defaultValue: 'Transcribe',
              })}
            </span>
          </Button>
        </div>
      </div>
    </div>
  );
}
