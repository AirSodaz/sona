import { ChartPie, Trash2 } from 'lucide-react';
import React from 'react';
import { IconButton } from '../ui/Button';
import type { ProjectSummaryChip, TranslationFn } from './types';

interface ProjectsHeaderProps {
  headerDescription: string;
  headerIcon: React.ReactNode;
  headerTitle: string;
  isScrolled: boolean;
  isTrashScope?: boolean;
  onEmptyTrash?: () => void;
  onOpenStats?: () => void;
  trashItemCount?: number;
  summaryChips: ProjectSummaryChip[];
  t: TranslationFn;
}

export function ProjectsHeader({
  headerDescription,
  headerIcon,
  headerTitle,
  isScrolled,
  isTrashScope = false,
  onEmptyTrash,
  onOpenStats,
  trashItemCount = 0,
  summaryChips,
  t,
}: ProjectsHeaderProps): React.JSX.Element {
  return (
    <div className={`projects-main-header ${isScrolled ? 'is-scrolled' : ''}`}>
      <div className="projects-main-header-top">
        <div className="projects-main-heading">
          <div className="projects-main-title-row">
            <span className="projects-main-title-icon" aria-hidden="true">
              {headerIcon}
            </span>
            <h3>{headerTitle}</h3>
          </div>
          <p>{headerDescription}</p>
        </div>
        {(onOpenStats || (isTrashScope && onEmptyTrash)) && (
          <div className="projects-main-entry-actions" data-testid="projects-main-entry-actions">
            {onOpenStats && (
              <IconButton
                tier="ghost"
                size="md"
                icon={<ChartPie size={16} />}
                onClick={onOpenStats}
                aria-label={t('settings.dashboard.title', { defaultValue: 'Statistics' })}
                tooltipPos="bottom-left"
                data-testid="projects-open-stats-btn"
              />
            )}
            {isTrashScope && onEmptyTrash && (
              <IconButton
                tier="ghost"
                tone="danger"
                size="md"
                className="projects-header-icon"
                icon={<Trash2 size={16} />}
                onClick={onEmptyTrash}
                disabled={trashItemCount === 0}
                aria-label={t('history.empty_trash', { defaultValue: 'Empty Trash' })}
                tooltipPos="bottom-left"
              />
            )}
          </div>
        )}
      </div>

      {summaryChips.length > 0 && (
        <div className="projects-summary-inline" data-testid="projects-summary-chips">
          {summaryChips.map((chip, index) => (
            <React.Fragment key={chip.key}>
              {index > 0 && (
                <span className="projects-summary-dot" aria-hidden="true">
                  ·
                </span>
              )}
              <span className="projects-summary-item">
                <span className="projects-summary-label">{chip.label}</span>
                <strong className="projects-summary-value" data-testid={chip.testId}>
                  {chip.value}
                </strong>
              </span>
            </React.Fragment>
          ))}
        </div>
      )}
    </div>
  );
}
