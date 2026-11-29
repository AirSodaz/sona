import { AlertTriangle, CheckCircle2, Info, TriangleAlert, XCircle } from 'lucide-react';
import type React from 'react';
import type { DiagnosticStatus } from '../../types/diagnostics';

export function getStatusIcon(status: DiagnosticStatus, size = 14): React.ReactNode {
  switch (status) {
    case 'ready':
      return <CheckCircle2 size={size} />;
    case 'warning':
      return <TriangleAlert size={size} />;
    case 'missing':
      return <AlertTriangle size={size} />;
    case 'failed':
      return <XCircle size={size} />;
    case 'info':
    default:
      return <Info size={size} />;
  }
}

export function DiagnosticStatusBadge({
  status,
  label,
}: {
  status: DiagnosticStatus;
  label: string;
}): React.JSX.Element {
  return (
    <div className={`diagnostics-status-badge status-${status}`}>
      {getStatusIcon(status, 14)}
      <span>{label}</span>
    </div>
  );
}
