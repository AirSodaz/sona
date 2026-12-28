import { Check, Download } from 'lucide-react';
import type React from 'react';
import { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '../../../ui/Button';

export interface EmbySubmitBarProps {
  selectedCount: number;
  totalSelectableCount: number;
  onToggleSelectAll: (checked: boolean) => void;
  onSubmitBatch: () => void;
  submittedNotice?: string | null;
  disabled?: boolean;
}

export function EmbySubmitBar({
  selectedCount,
  totalSelectableCount,
  onToggleSelectAll,
  onSubmitBatch,
  submittedNotice,
  disabled = false,
}: EmbySubmitBarProps): React.JSX.Element {
  const { t } = useTranslation();

  const isAllSelected = totalSelectableCount > 0 && selectedCount === totalSelectableCount;
  const isIndeterminate = selectedCount > 0 && !isAllSelected;
  const indeterminateRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (indeterminateRef.current) {
      indeterminateRef.current.indeterminate = isIndeterminate;
    }
  }, [isIndeterminate]);

  return (
    <div className="emby-submit-bar-wrapper">
      {submittedNotice && (
        <div className="emby-submitted-notice" role="status">
          <Check size={14} />
          <span>{submittedNotice}</span>
        </div>
      )}

      <div className="emby-submit-bar">
        <div className="emby-selection-zone">
          <label className="emby-select-all">
            <input
              type="checkbox"
              className="emby-checkbox"
              ref={indeterminateRef}
              checked={isAllSelected}
              onChange={(event) => onToggleSelectAll(event.target.checked)}
              disabled={disabled || totalSelectableCount === 0}
            />
            <span>{t('common.select_all', { defaultValue: 'Select All' })}</span>
          </label>
          <span className={`emby-selection-counter ${selectedCount > 0 ? 'has-selection' : ''}`}>
            {t('emby.selected_counter', {
              selected: selectedCount,
              total: totalSelectableCount,
              defaultValue: `Selected ${selectedCount} / ${totalSelectableCount} items`,
            })}
          </span>
        </div>

        <div className="emby-submit-action">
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
                count: selectedCount,
                defaultValue: `Transcribe (${selectedCount})`,
              })}
            </span>
          </Button>
        </div>
      </div>
    </div>
  );
}
