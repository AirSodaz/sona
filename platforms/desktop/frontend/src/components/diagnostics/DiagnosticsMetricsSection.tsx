import type React from 'react';
import type { DiagnosticMetricCard, DiagnosticStatus } from '../../types/diagnostics';
import { DiagnosticStatusBadge } from './DiagnosticStatusBadge';

interface DiagnosticsMetricsSectionProps {
  metricCards: DiagnosticMetricCard[];
  getStatusLabel: (status: DiagnosticStatus) => string;
  t: (key: string, options?: Record<string, unknown>) => string;
}

export function DiagnosticsMetricsSection({
  metricCards,
  getStatusLabel,
  t,
}: DiagnosticsMetricsSectionProps): React.JSX.Element | null {
  if (metricCards.length === 0) {
    return null;
  }

  return (
    <section
      id="diagnostics-section-asr-performance"
      className="panel-modal-section diagnostics-section"
      aria-label={t('settings.diagnostics.telemetry_section', {
        defaultValue: 'Pipeline & ASR Performance',
      })}
    >
      <div className="panel-modal-section-header diagnostics-section-header">
        <div className="panel-modal-section-title diagnostics-section-title">
          {t('settings.diagnostics.telemetry_section', {
            defaultValue: 'Pipeline & ASR Performance',
          })}
        </div>
        <div className="panel-modal-section-description diagnostics-section-description">
          {t('settings.diagnostics.telemetry_section_description', {
            defaultValue:
              'Inspect live transcription pipeline activity alongside recent local ASR memory and latency samples.',
          })}
        </div>
      </div>

      <div className="diagnostics-metrics-grid">
        {metricCards.map((card) => (
          <article key={card.id} className={`diagnostics-metric-card status-${card.status}`}>
            <div className="diagnostics-metric-card-header">
              <div>
                <div className="diagnostics-metric-card-title">{card.title}</div>
                <div className="diagnostics-metric-card-subtitle">{card.subtitle}</div>
              </div>
              <DiagnosticStatusBadge status={card.status} label={getStatusLabel(card.status)} />
            </div>

            {card.tiles.length > 0 ? (
              <div className="diagnostics-metric-tiles">
                {card.tiles.map((tile) => (
                  <div
                    key={`${card.id}-${tile.id}`}
                    className={`diagnostics-metric-tile tone-${tile.tone ?? 'neutral'}`}
                  >
                    <span className="diagnostics-metric-tile-label">{tile.label}</span>
                    <span className="diagnostics-metric-tile-value">{tile.value}</span>
                  </div>
                ))}
              </div>
            ) : card.emptyMessage ? (
              <div className="diagnostics-metric-empty">{card.emptyMessage}</div>
            ) : null}

            {card.meta ? <div className="diagnostics-check-meta">{card.meta}</div> : null}
          </article>
        ))}
      </div>
    </section>
  );
}
