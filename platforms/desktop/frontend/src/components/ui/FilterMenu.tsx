import { SlidersHorizontal } from 'lucide-react';
import type React from 'react';
import { useId } from 'react';
import { useTranslation } from 'react-i18next';
import { useAnimatedPresence } from '../../hooks/useAnimatedPresence';
import { Dropdown, type DropdownOption } from '../Dropdown';
import { Button } from './Button';

interface FilterMenuProps {
  menuRef: React.RefObject<HTMLDivElement | null>;
  triggerRef?: React.Ref<HTMLButtonElement>;
  open: boolean;
  onToggle: () => void;
  onClear: () => void;
  activeFilterCount: number;
  visible: number;
  total: number;
  hint: string;
  children: React.ReactNode;
}

export function FilterMenu({
  menuRef,
  triggerRef,
  open,
  onToggle,
  onClear,
  activeFilterCount,
  visible,
  total,
  hint,
  children,
}: FilterMenuProps): React.JSX.Element {
  const { t } = useTranslation();
  const panelId = useId();
  const { isRendered: isPopoverRendered, isClosing: isPopoverClosing } = useAnimatedPresence(
    open,
    110
  );
  const hasActiveFilters = activeFilterCount > 0;
  return (
    <div className="projects-filter-menu" ref={menuRef}>
      <Button
        ref={triggerRef}
        tier="ghost"
        size="md"
        active={open}
        className={`projects-filter-trigger ${hasActiveFilters ? 'has-active' : ''}`}
        onClick={onToggle}
        aria-haspopup="dialog"
        aria-label={t('projects.filter_button', { defaultValue: 'Filter' })}
        aria-expanded={open}
        aria-controls={panelId}
        tooltip={t('projects.filter_button', { defaultValue: 'Filter & Sort' })}
        tooltipPos="bottom"
      >
        <SlidersHorizontal size={16} />
        {hasActiveFilters && (
          <span
            key={activeFilterCount}
            className="projects-filter-trigger-count"
            aria-hidden="true"
          >
            {activeFilterCount}
          </span>
        )}
      </Button>

      {isPopoverRendered && (
        <div
          id={panelId}
          className="projects-filter-popover sona-popover-motion"
          data-closing={isPopoverClosing ? 'true' : undefined}
          aria-hidden={isPopoverClosing ? 'true' : undefined}
          inert={isPopoverClosing || undefined}
          role="dialog"
          aria-label={t('projects.filter_button', { defaultValue: 'Filter' })}
        >
          <div className="projects-filter-popover-header">
            <div className="projects-filter-popover-copy">
              <div style={{ display: 'flex', alignItems: 'baseline', gap: '8px' }}>
                <strong>{t('projects.filter_button', { defaultValue: 'Filter & Sort' })}</strong>
                <span
                  className="projects-results-count"
                  data-testid="projects-results-count-popover"
                >
                  {t('projects.results_count', {
                    visible,
                    total,
                    defaultValue: `${visible} / ${total}`,
                  })}
                </span>
              </div>
              <span>{hint}</span>
            </div>
            <Button
              tier="ghost"
              size="sm"
              className="projects-filter-clear"
              onClick={onClear}
              disabled={!hasActiveFilters}
            >
              {t('projects.clear_filters', { defaultValue: 'Clear filters' })}
            </Button>
          </div>

          <div className="projects-filter-popover-body">{children}</div>
        </div>
      )}
    </div>
  );
}

interface FilterFieldProps<T extends string> {
  label: string;
  options: DropdownOption[];
  value: T;
  onChange: (value: T) => void;
}

export function FilterField<T extends string>({
  label,
  options,
  value,
  onChange,
}: FilterFieldProps<T>): React.JSX.Element {
  return (
    <div className="projects-filter-field">
      <span className="projects-toolbar-field-label">{label}</span>
      <Dropdown
        value={value}
        onChange={(next) => onChange(next as T)}
        options={options}
        style={{ width: '100%' }}
        aria-label={label}
      />
    </div>
  );
}
