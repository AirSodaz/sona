import type React from 'react';
import { getActionBusyKey } from '../../services/diagnostics/helpers';
import type { DiagnosticAction, DiagnosticOverviewCard } from '../../types/diagnostics';
import { Button } from '../ui/Button';
import { DiagnosticStatusBadge } from './DiagnosticStatusBadge';

interface DiagnosticsScenarioGridProps {
  overview: DiagnosticOverviewCard[];
  onSelectScenario: (sectionId?: string) => void;
  onAction: (action: DiagnosticAction) => Promise<void>;
  busyAction: string | null;
  getStatusLabel: (status: DiagnosticOverviewCard['status']) => string;
  t: (key: string, options?: Record<string, unknown>) => string;
}

export function DiagnosticsScenarioGrid({
  overview,
  onSelectScenario,
  onAction,
  busyAction,
  getStatusLabel,
  t,
}: DiagnosticsScenarioGridProps): React.JSX.Element {
  return (
    <section
      className="diagnostics-overview-grid"
      aria-label={t('settings.diagnostics.overview', { defaultValue: 'Overview' })}
    >
      {overview.map((item) => {
        const action = item.action;
        const isNavigable = Boolean(item.targetSectionId);

        return (
          <article
            key={item.id}
            className={`diagnostics-overview-card status-${item.status} ${isNavigable ? 'is-navigable' : ''}`}
          >
            <div className="diagnostics-overview-top">
              <div className="diagnostics-overview-title">{item.title}</div>
              <DiagnosticStatusBadge status={item.status} label={getStatusLabel(item.status)} />
            </div>
            <div className="diagnostics-overview-description">{item.description}</div>
            <div className="diagnostics-overview-footer">
              {action ? (
                <Button
                  tier="secondary"
                  size="sm"
                  loading={busyAction === getActionBusyKey(action)}
                  className="panel-modal-inline-action diagnostics-inline-action"
                  onClick={() => void onAction(action)}
                >
                  {action.label}
                </Button>
              ) : null}
              {isNavigable ? (
                <button
                  type="button"
                  className="diagnostics-jump-link"
                  onClick={() => onSelectScenario(item.targetSectionId)}
                >
                  {t('settings.diagnostics.inspect_details', { defaultValue: 'Inspect details' })}
                </button>
              ) : null}
            </div>
          </article>
        );
      })}
    </section>
  );
}
