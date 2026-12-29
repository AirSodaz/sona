import { BarChart3, Trash2 } from 'lucide-react';
import React from 'react';
import { Button, IconButton } from '../ui/Button';
import type { ProjectSummaryChip, TranslationFn } from './types';

interface ProjectsHeaderProps {
  headerDescription: string;
  headerIcon: React.ReactNode;
  headerTitle: string;
  isScrolled: boolean;
  isTrashScope?: boolean;
  onEmptyTrash?: () => void;
  onOpenDashboard?: () => void;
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
  onOpenDashboard,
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
        {(onOpenDashboard || (isTrashScope && onEmptyTrash)) && (
          <div className="projects-main-entry-actions" data-testid="projects-main-entry-actions">
            {onOpenDashboard && (
              <Button
                tier="secondary"
                size="sm"
                leftIcon={<BarChart3 size={15} />}
                onClick={onOpenDashboard}
                data-testid="projects-open-dashboard-btn"
              >
                {t('settings.dashboard.title', { defaultValue: 'Dashboard' })}
              </Button>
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
