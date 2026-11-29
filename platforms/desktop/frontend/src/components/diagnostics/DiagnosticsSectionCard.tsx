import type React from 'react';
import { getActionBusyKey } from '../../services/diagnostics/helpers';
import type { DiagnosticAction, DiagnosticCheck, DiagnosticSection } from '../../types/diagnostics';
import { Button } from '../ui/Button';
import { DiagnosticStatusBadge } from './DiagnosticStatusBadge';

function DiagnosticCheckRow({
  check,
  onAction,
  busyAction,
  getStatusLabel,
}: {
  check: DiagnosticCheck;
  onAction: (action: DiagnosticAction) => Promise<void>;
  busyAction: string | null;
  getStatusLabel: (status: DiagnosticCheck['status']) => string;
}): React.JSX.Element {
  const action = check.action;
  return (
    <div className={`diagnostics-check-row status-${check.status}`}>
      <div className="diagnostics-check-main">
        <div className="diagnostics-check-header">
          <div className="diagnostics-check-title">{check.title}</div>
          <div className="diagnostics-check-actions">
            <DiagnosticStatusBadge status={check.status} label={getStatusLabel(check.status)} />
            {action ? (
              <Button
                tier="secondary"
                size="sm"
                loading={busyAction === getActionBusyKey(action)}
                className="diagnostics-inline-action"
                onClick={() => void onAction(action)}
              >
                {action.label}
              </Button>
            ) : null}
          </div>
        </div>
        <div className="diagnostics-check-description">{check.description}</div>
        {check.meta ? <div className="diagnostics-check-meta">{check.meta}</div> : null}
      </div>
    </div>
  );
}

interface DiagnosticsSectionCardProps {
  section: DiagnosticSection;
  highlighted?: boolean;
  onAction: (action: DiagnosticAction) => Promise<void>;
  busyAction: string | null;
  getStatusLabel: (status: DiagnosticCheck['status']) => string;
}

export function DiagnosticsSectionCard({
  section,
  highlighted = false,
  onAction,
  busyAction,
  getStatusLabel,
}: DiagnosticsSectionCardProps): React.JSX.Element {
  return (
    <section
      id={`diagnostics-section-${section.id}`}
      className={`panel-modal-section diagnostics-section ${highlighted ? 'is-highlighted' : ''}`}
    >
      <div className="panel-modal-section-header diagnostics-section-header">
        <div className="panel-modal-section-title diagnostics-section-title">{section.title}</div>
        {section.description ? (
          <div className="panel-modal-section-description diagnostics-section-description">
            {section.description}
          </div>
        ) : null}
      </div>
      <div className="panel-modal-section-body diagnostics-section-body">
        {section.checks.map((check) => (
          <DiagnosticCheckRow
            key={check.id}
            check={check}
            onAction={onAction}
            busyAction={busyAction}
            getStatusLabel={getStatusLabel}
          />
        ))}
      </div>
    </section>
  );
}
