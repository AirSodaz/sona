import { AlertCircle, Users } from 'lucide-react';
import type React from 'react';
import { useTranslation } from 'react-i18next';
import type { DashboardOverviewStats, DashboardSpeakerStats } from '../../../types/dashboard';
import { RankedBarRow, SegmentedShareBar } from './DashboardCharts';
import {
  formatDashboardDuration,
  formatDashboardNumber,
  formatDashboardPercent,
} from './formatters';

interface DashboardSpeakersTabProps {
  overview: DashboardOverviewStats;
  speakers: DashboardSpeakerStats | null;
  isDeepLoading: boolean;
  deepError: string | null;
}

export function DashboardSpeakersTab({
  overview,
  speakers,
  isDeepLoading,
  deepError,
}: DashboardSpeakersTabProps): React.JSX.Element {
  const { t, i18n } = useTranslation();
  const locale = i18n.language || undefined;

  if (!speakers) {
    if (!isDeepLoading && deepError) {
      return (
        <div className="dashboard-tab-body" data-testid="dashboard-panel-speakers">
          <div className="dashboard-warning-bar" data-testid="dashboard-speaker-error">
            <div className="dashboard-warning-bar-main">
              <AlertCircle size={15} />
              <span>
                {t('settings.dashboard.partial_error', {
                  message: deepError,
                  defaultValue: 'Some statistics details could not be refreshed: {{message}}',
                })}
              </span>
            </div>
          </div>
          <div className="dashboard-state-box" data-testid="dashboard-speakers-unavailable">
            <AlertCircle size={24} style={{ color: 'var(--color-text-muted)' }} />
            <div className="dashboard-state-title">
              {t('settings.dashboard.scan_unavailable', { defaultValue: 'Unavailable' })}
            </div>
            <div className="dashboard-state-desc">
              {t('settings.dashboard.error_body', {
                defaultValue: 'Try reloading statistics data.',
              })}
            </div>
          </div>
        </div>
      );
    }

    if (!isDeepLoading) {
      return (
        <div className="dashboard-tab-body" data-testid="dashboard-panel-speakers">
          <div className="dashboard-state-box" data-testid="dashboard-speakers-empty">
            <Users size={26} style={{ color: 'var(--color-text-muted)' }} />
            <div className="dashboard-state-title">
              {t('settings.dashboard.speakers_empty_title', {
                defaultValue: 'No speaker data in this range',
              })}
            </div>
            <div className="dashboard-state-desc">
              {t('settings.dashboard.speakers_empty_body', {
                defaultValue: 'Saved transcripts in this scope will show speaker insights here.',
              })}
            </div>
          </div>
        </div>
      );
    }

    return (
      <div className="dashboard-tab-body" data-testid="dashboard-panel-speakers">
        <div className="dashboard-speaker-kpis" aria-hidden="true">
          {[0, 1, 2].map((index) => (
            <div key={index} className="dashboard-surface-card is-compact">
              <div className="dashboard-shimmer-line is-short" />
              <div className="dashboard-shimmer-line is-value" />
            </div>
          ))}
        </div>

        <div className="dashboard-grid-two" aria-hidden="true">
          <div className="dashboard-surface-card">
            <div className="dashboard-shimmer-stack">
              <div className="dashboard-shimmer-line is-short" />
              <div className="dashboard-shimmer-line is-wide" />
              <div className="dashboard-shimmer-line" />
              <div className="dashboard-shimmer-line is-wide" />
            </div>
          </div>
          <div className="dashboard-surface-card">
            <div className="dashboard-shimmer-stack">
              <div className="dashboard-shimmer-line is-short" />
              <div className="dashboard-shimmer-line is-wide" />
              <div className="dashboard-shimmer-line" />
              <div className="dashboard-shimmer-line is-short" />
            </div>
          </div>
        </div>
      </div>
    );
  }

  const annotatedRatio =
    overview.itemCount > 0 ? speakers.annotatedItemCount / overview.itemCount : 0;

  return (
    <div className="dashboard-tab-body" data-testid="dashboard-panel-speakers">
      <div className="dashboard-speaker-kpis">
        <div className="dashboard-surface-card is-compact">
          <div className="dashboard-card-subtitle">
            {t('settings.dashboard.annotated_items', { defaultValue: 'Annotated Items' })}
          </div>
          <div className="dashboard-card-stat-value">
            {formatDashboardNumber(speakers.annotatedItemCount, locale)}
          </div>
          <div className="dashboard-card-subtitle">
            {t('settings.dashboard.share_of_items', {
              percent: formatDashboardPercent(annotatedRatio, 0),
              defaultValue: '{{percent}} of items',
            })}
          </div>
        </div>
        <div className="dashboard-surface-card is-compact">
          <div className="dashboard-card-subtitle">
            {t('settings.dashboard.identified_speakers', { defaultValue: 'Identified Speakers' })}
          </div>
          <div className="dashboard-card-stat-value">
            {formatDashboardNumber(speakers.identifiedSpeakerCount, locale)}
          </div>
          <div className="dashboard-card-subtitle">
            {formatDashboardDuration(speakers.identifiedDuration, t)}
          </div>
        </div>
        <div className="dashboard-surface-card is-compact">
          <div className="dashboard-card-subtitle">
            {t('settings.dashboard.anonymous_slots', { defaultValue: 'Anonymous Slots' })}
          </div>
          <div className="dashboard-card-stat-value">
            {formatDashboardNumber(speakers.anonymousSpeakerSlotCount, locale)}
          </div>
          <div className="dashboard-card-subtitle">
            {formatDashboardDuration(speakers.anonymousDuration, t)}
          </div>
        </div>
      </div>

      <div className="dashboard-grid-two">
        <div className="dashboard-surface-card" data-testid="dashboard-speaker-overview-card">
          <div className="dashboard-card-heading">
            <div className="dashboard-card-title">
              {t('settings.dashboard.coverage_and_attribution', {
                defaultValue: 'Coverage & Attribution',
              })}
            </div>
            <div className="dashboard-card-subtitle">
              {t('settings.dashboard.coverage_summary', {
                segmentCoverage: formatDashboardPercent(speakers.segmentCoverageRatio, 0),
                durationCoverage: formatDashboardPercent(speakers.durationCoverageRatio, 0),
                defaultValue:
                  '{{segmentCoverage}} segment coverage · {{durationCoverage}} duration coverage',
              })}
            </div>
          </div>

          <div className="dashboard-coverage-row">
            <div className="dashboard-coverage-top">
              <span className="dashboard-coverage-label">
                {t('settings.dashboard.segment_coverage', {
                  defaultValue: 'Speaker-Tagged Segments',
                })}
              </span>
              <span className="dashboard-coverage-pct">
                {formatDashboardPercent(speakers.segmentCoverageRatio, 0)}
              </span>
            </div>
            <div className="dashboard-progress-track" aria-hidden="true">
              <div
                className="dashboard-progress-fill"
                style={{
                  width: `${
                    Number.isFinite(speakers.segmentCoverageRatio)
                      ? Math.min(100, Math.max(0, speakers.segmentCoverageRatio * 100))
                      : 0
                  }%`,
                  background: 'var(--color-chart-secondary)',
                }}
              />
            </div>
            <div className="dashboard-coverage-detail">
              {formatDashboardNumber(speakers.speakerTaggedSegmentCount, locale)} /{' '}
              {formatDashboardNumber(speakers.totalSegmentCount, locale)}
            </div>
          </div>

          <div className="dashboard-coverage-row">
            <div className="dashboard-coverage-top">
              <span className="dashboard-coverage-label">
                {t('settings.dashboard.duration_coverage', {
                  defaultValue: 'Speaker-Tagged Duration',
                })}
              </span>
              <span className="dashboard-coverage-pct">
                {formatDashboardPercent(speakers.durationCoverageRatio, 0)}
              </span>
            </div>
            <div className="dashboard-progress-track" aria-hidden="true">
              <div
                className="dashboard-progress-fill"
                style={{
                  width: `${
                    Number.isFinite(speakers.durationCoverageRatio)
                      ? Math.min(100, Math.max(0, speakers.durationCoverageRatio * 100))
                      : 0
                  }%`,
                  background: 'var(--color-chart-primary)',
                }}
              />
            </div>
            <div className="dashboard-coverage-detail">
              {formatDashboardDuration(speakers.speakerAttributedDuration, t)} /{' '}
              {formatDashboardDuration(speakers.totalSegmentDuration, t)}
            </div>
          </div>

          <div className="dashboard-share-section">
            <div className="dashboard-share-heading">
              {t('settings.dashboard.identified_vs_anonymous', {
                defaultValue: 'Identified vs Anonymous',
              })}
            </div>
            <SegmentedShareBar
              testId="dashboard-speaker-split"
              ariaLabel={t('settings.dashboard.identified_vs_anonymous', {
                defaultValue: 'Identified vs Anonymous',
              })}
              parts={[
                {
                  key: 'identified',
                  label: t('settings.dashboard.identified_duration', {
                    defaultValue: 'Identified duration',
                  }),
                  value: speakers.identifiedDuration,
                  displayValue: formatDashboardDuration(speakers.identifiedDuration, t),
                  color: 'var(--color-chart-secondary)',
                },
                {
                  key: 'anonymous',
                  label: t('settings.dashboard.anonymous_duration', {
                    defaultValue: 'Anonymous duration',
                  }),
                  value: speakers.anonymousDuration,
                  displayValue: formatDashboardDuration(speakers.anonymousDuration, t),
                  color: 'var(--color-chart-tertiary)',
                },
              ]}
            />
          </div>
        </div>

        <div className="dashboard-surface-card">
          <div className="dashboard-card-heading">
            <div className="dashboard-card-title">
              {t('settings.dashboard.top_identified_speakers', {
                defaultValue: 'Top Identified Speakers',
              })}
            </div>
            <div className="dashboard-card-subtitle">
              {t('settings.dashboard.top_identified_speakers_hint', {
                defaultValue: 'Ranked by attributed speaking duration.',
              })}
            </div>
          </div>

          {speakers.topIdentifiedSpeakerRows.length === 0 ? (
            <div className="dashboard-empty-inline" data-testid="dashboard-top-speakers-empty">
              {t('settings.dashboard.top_speakers_empty', {
                defaultValue:
                  'No identified speakers yet. Anonymous coverage still appears on the left.',
              })}
            </div>
          ) : (
            <div className="dashboard-ranked-list" data-testid="dashboard-speaker-ranking">
              {speakers.topIdentifiedSpeakerRows.map((speaker) => {
                const maxDuration =
                  Number.isFinite(speakers.topIdentifiedSpeakerMaxValue) &&
                  speakers.topIdentifiedSpeakerMaxValue > 0
                    ? speakers.topIdentifiedSpeakerMaxValue
                    : 0;
                const share =
                  speakers.identifiedDuration > 0
                    ? speaker.durationSeconds / speakers.identifiedDuration
                    : 0;
                const initial = (speaker.label.trim().charAt(0) || '?').toUpperCase();

                return (
                  <RankedBarRow
                    key={speaker.speakerId}
                    leading={
                      <span className="dashboard-speaker-avatar" aria-hidden="true">
                        {initial}
                      </span>
                    }
                    label={speaker.label}
                    meta={t('settings.dashboard.top_speakers_meta', {
                      segments: formatDashboardNumber(speaker.segmentCount, locale),
                      items: formatDashboardNumber(speaker.itemCount, locale),
                      defaultValue: '{{segments}} segments · {{items}} items',
                    })}
                    primaryValue={formatDashboardDuration(speaker.durationSeconds, t)}
                    shareLabel={formatDashboardPercent(share, 0)}
                    ratio={maxDuration > 0 ? speaker.durationSeconds / maxDuration : 0}
                    barColor="var(--color-chart-secondary)"
                  />
                );
              })}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
