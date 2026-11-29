import type React from 'react';
import { getActionBusyKey } from '../../services/diagnostics/helpers';
import type {
  DiagnosticAction,
  DiagnosticCheck,
  DiagnosticsHealthSummary,
} from '../../types/diagnostics';
import { Button } from '../ui/Button';
import { DiagnosticStatusBadge, getStatusIcon } from './DiagnosticStatusBadge';

export type DiagnosticsFilterMode = 'all' | 'issues';

interface DiagnosticsHealthBannerProps {
  healthSummary: DiagnosticsHealthSummary;
  pinnedIssues: DiagnosticCheck[];
  filterMode: DiagnosticsFilterMode;
  onFilterChange: (mode: DiagnosticsFilterMode) => void;
  onAction: (action: DiagnosticAction) => Promise<void>;
  busyAction: string | null;
  getStatusLabel: (status: DiagnosticCheck['status']) => string;
  t: (key: string, options?: Record<string, unknown>) => string;
}

export function DiagnosticsHealthBanner({
  healthSummary,
  pinnedIssues,
  filterMode,
  onFilterChange,
  onAction,
  busyAction,
  getStatusLabel,
  t,
}: DiagnosticsHealthBannerProps): React.JSX.Element {
  const actionableCount = pinnedIssues.length;

  return (
    <section
      className={`diagnostics-health-panel status-${healthSummary.overallStatus}`}
      aria-label={t('settings.diagnostics.health_summary_label', {
        defaultValue: 'Health Summary',
      })}
    >
      <div className="diagnostics-health-banner">
        <div className="diagnostics-health-main">
          <div className={`diagnostics-health-icon status-${healthSummary.overallStatus}`}>
            {getStatusIcon(healthSummary.overallStatus, 20)}
          </div>
          <div className="diagnostics-health-copy">
            <div className="diagnostics-health-headline-row">
              <h3 className="diagnostics-health-headline">{healthSummary.headline}</h3>
              <DiagnosticStatusBadge
                status={healthSummary.overallStatus}
                label={getStatusLabel(healthSummary.overallStatus)}
              />
            </div>
            <p className="diagnostics-health-summary">{healthSummary.summary}</p>
            <div className="diagnostics-health-counts">
              <span className="diagnostics-count-pill tone-ready">
                {t('settings.diagnostics.count_ready', {
                  count: healthSummary.readyCount,
                  defaultValue: '{{count}} ready',
                })}
              </span>
              {healthSummary.warningCount > 0 ? (
                <span className="diagnostics-count-pill tone-warning">
                  {t('settings.diagnostics.count_warnings', {
                    count: healthSummary.warningCount,
                    defaultValue: '{{count}} warnings',
                  })}
                </span>
              ) : null}
              {healthSummary.issueCount > 0 ? (
                <span className="diagnostics-count-pill tone-failed">
                  {t('settings.diagnostics.count_issues', {
                    count: healthSummary.issueCount,
                    defaultValue: '{{count}} blocking',
                  })}
                </span>
              ) : null}
              {healthSummary.infoCount > 0 ? (
                <span className="diagnostics-count-pill tone-info">
                  {t('settings.diagnostics.count_info', {
                    count: healthSummary.infoCount,
                    defaultValue: '{{count}} info',
                  })}
                </span>
              ) : null}
            </div>
          </div>
        </div>

        <div className="diagnostics-health-controls">
          <div
            className="diagnostics-filter-group"
            role="tablist"
            aria-label={t('settings.diagnostics.filter_label', { defaultValue: 'Filter checks' })}
          >
            <button
              type="button"
              role="tab"
              aria-selected={filterMode === 'all'}
              className={`diagnostics-filter-btn ${filterMode === 'all' ? 'is-active' : ''}`}
              onClick={() => onFilterChange('all')}
            >
              {t('settings.diagnostics.filter_all', { defaultValue: 'All Checks' })}
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={filterMode === 'issues'}
              className={`diagnostics-filter-btn ${filterMode === 'issues' ? 'is-active' : ''}`}
              onClick={() => onFilterChange('issues')}
            >
              {t('settings.diagnostics.filter_issues', {
                count: actionableCount,
                defaultValue: `Issues Only (${actionableCount})`,
              })}
            </button>
          </div>
        </div>
      </div>

      {actionableCount > 0 ? (
        <div className="diagnostics-triage-strip">
          <div className="diagnostics-triage-header">
            {t('settings.diagnostics.pinned_issues_title', {
              defaultValue: 'Recommended Fixes',
            })}
          </div>
          <div className="diagnostics-triage-list">
            {pinnedIssues.map((issue) => (
              <div key={`triage-${issue.id}`} className="diagnostics-triage-item">
                <div className="diagnostics-triage-item-copy">
                  <DiagnosticStatusBadge
                    status={issue.status}
                    label={getStatusLabel(issue.status)}
                  />
                  <span className="diagnostics-triage-item-title">{issue.title}</span>
                  <span className="diagnostics-triage-item-desc">{issue.description}</span>
                </div>
                {issue.action ? (
                  <Button
                    tier="secondary"
                    size="sm"
                    loading={busyAction === getActionBusyKey(issue.action)}
                    onClick={() => issue.action && void onAction(issue.action)}
                  >
                    {issue.action.label}
                  </Button>
                ) : null}
              </div>
            ))}
          </div>
        </div>
      ) : null}
    </section>
  );
}
