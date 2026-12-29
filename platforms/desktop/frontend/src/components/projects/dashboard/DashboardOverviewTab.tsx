import { Inbox } from 'lucide-react';
import type React from 'react';
import { useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { DashboardInsights, DashboardOverviewStats } from '../../../types/dashboard';
import { SegmentedSubTabs } from '../../settings/SecondaryTabs';
import { Button } from '../../ui/Button';
import { ALL_ITEMS_SCOPE, UNTAGGED_SCOPE } from '../constants';
import { ProjectVisual } from '../ProjectVisual';
import {
  RankedBarRow,
  SegmentedShareBar,
  TrendBarChart,
  type TrendBarDatum,
} from './DashboardCharts';
import {
  formatDashboardCompactNumber,
  formatDashboardDate,
  formatDashboardDuration,
  formatDashboardNumber,
  formatDashboardPercent,
} from './formatters';

type OverviewMetric = 'items' | 'duration';

interface DashboardOverviewTabProps {
  overview: DashboardOverviewStats;
  insights?: DashboardInsights;
  activeScope: string;
  onSelectScope: (scope: string) => void;
  onNavigateToScope: (scope: string) => void;
}

export function DashboardOverviewTab({
  overview,
  insights,
  activeScope,
  onSelectScope,
  onNavigateToScope,
}: DashboardOverviewTabProps): React.JSX.Element {
  const { t, i18n } = useTranslation();
  const locale = i18n.language || undefined;
  const [metric, setMetric] = useState<OverviewMetric>('items');
  const [showAllProjects, setShowAllProjects] = useState(false);

  const granularity = insights?.granularity ?? 'day';
  const trendData: TrendBarDatum[] = useMemo(() => {
    return overview.recentDailyItems.map((point) => {
      const dateLabel = formatDashboardDate(point.date, granularity, locale);
      if (metric === 'items') {
        return {
          key: point.date,
          axisLabel: dateLabel,
          tooltipLabel: dateLabel,
          value: point.itemCount,
          displayValue: formatDashboardNumber(point.itemCount, locale),
        };
      }
      const minutes =
        Number.isFinite(point.durationSeconds) && point.durationSeconds > 0
          ? point.durationSeconds / 60
          : 0;
      return {
        key: point.date,
        axisLabel: dateLabel,
        tooltipLabel: dateLabel,
        value: minutes,
        displayValue: formatDashboardDuration(point.durationSeconds, t),
      };
    });
  }, [granularity, locale, metric, overview.recentDailyItems, t]);

  const projects = insights?.projectBreakdown ?? [];
  const visibleProjects = showAllProjects ? projects : projects.slice(0, 6);
  const maxProjectDuration = projects.reduce((max, item) => Math.max(max, item.durationSeconds), 0);
  const maxProjectItems = projects.reduce((max, item) => Math.max(max, item.itemCount), 0);
  const isAllScope = activeScope === ALL_ITEMS_SCOPE;
  const rangeTotalItems = insights?.rangeTotalItemCount ?? overview.itemCount;
  const rangeTotalDuration = insights?.rangeTotalDurationSeconds ?? overview.totalDurationSeconds;
  const otherItems = Math.max(0, rangeTotalItems - overview.itemCount);
  const otherDuration = Math.max(0, rangeTotalDuration - overview.totalDurationSeconds);

  return (
    <div className="dashboard-tab-body" data-testid="dashboard-panel-overview">
      <div className="dashboard-surface-card">
        <div className="dashboard-card-header">
          <div className="dashboard-card-heading">
            <div className="dashboard-card-title">
              {metric === 'items'
                ? t('settings.dashboard.trend_items_title', { defaultValue: 'Item Trend' })
                : t('settings.dashboard.trend_duration_title', {
                    defaultValue: 'Duration Trend',
                  })}
            </div>
            <div className="dashboard-card-subtitle">
              {metric === 'items'
                ? t('settings.dashboard.recent_item_trend_hint', {
                    defaultValue: 'Saved recordings and imports over the selected range.',
                  })
                : t('settings.dashboard.recent_duration_trend_hint', {
                    defaultValue: 'Total saved duration over the selected range.',
                  })}
            </div>
          </div>
          <SegmentedSubTabs<OverviewMetric>
            size="sm"
            ariaLabel={t('settings.dashboard.content_trend_metric', {
              defaultValue: 'Content trend metric',
            })}
            activeTab={metric}
            onChange={setMetric}
            items={[
              {
                value: 'items',
                label: t('settings.dashboard.metric_items', { defaultValue: 'Items' }),
              },
              {
                value: 'duration',
                label: t('settings.dashboard.metric_duration', { defaultValue: 'Duration' }),
              },
            ]}
          />
        </div>
        <TrendBarChart
          data={trendData}
          seriesLabel={
            metric === 'items'
              ? t('settings.dashboard.items', { defaultValue: 'Items' })
              : t('settings.dashboard.total_duration', { defaultValue: 'Total Duration' })
          }
          color={metric === 'items' ? 'var(--color-chart-primary)' : 'var(--color-chart-tertiary)'}
          allowDecimals={metric === 'duration'}
          yAxisFormatter={(value) =>
            metric === 'items'
              ? formatDashboardCompactNumber(value, locale)
              : formatDashboardDuration(value * 60, t, { compact: true })
          }
          testId="dashboard-content-trend-chart"
        />
      </div>

      <div className="dashboard-grid-two">
        <div className="dashboard-surface-card">
          <div className="dashboard-card-header">
            <div className="dashboard-card-heading">
              <div className="dashboard-card-title">
                {t('settings.dashboard.project_distribution', {
                  defaultValue: 'By Project',
                })}
              </div>
              <div className="dashboard-card-subtitle">
                {t('settings.dashboard.project_distribution_hint', {
                  defaultValue: 'Click any row to filter the dashboard by project.',
                })}
              </div>
            </div>
            {!isAllScope && (
              <div className="dashboard-scope-actions">
                <Button tier="ghost" size="sm" onClick={() => onSelectScope(ALL_ITEMS_SCOPE)}>
                  {t('settings.dashboard.reset_scope_all', { defaultValue: 'All Projects' })}
                </Button>
                <Button
                  tier="ghost"
                  size="sm"
                  onClick={() => onNavigateToScope(activeScope)}
                  data-testid="dashboard-open-in-projects-btn"
                >
                  {t('settings.dashboard.open_in_projects', { defaultValue: 'Open in Projects' })}
                </Button>
              </div>
            )}
          </div>

          {projects.length === 0 ? (
            <div className="dashboard-empty-inline">
              {t('settings.dashboard.project_distribution_empty', {
                defaultValue: 'No saved items in this range.',
              })}
            </div>
          ) : (
            <div className="dashboard-ranked-list" data-testid="dashboard-project-breakdown">
              {visibleProjects.map((project, index) => {
                const targetScope = project.isInbox ? UNTAGGED_SCOPE : (project.projectId ?? null);
                const displayName = project.isInbox
                  ? t('projects.inbox', { defaultValue: 'Inbox' })
                  : project.name;
                const barRatio =
                  maxProjectDuration > 0
                    ? project.durationSeconds / maxProjectDuration
                    : maxProjectItems > 0
                      ? project.itemCount / maxProjectItems
                      : 0;
                const shareRatio =
                  maxProjectDuration > 0 ? project.durationShareRatio : project.itemShareRatio;

                const isRowActive = targetScope !== null && activeScope === targetScope;
                return (
                  <RankedBarRow
                    key={
                      project.isInbox
                        ? '__inbox__'
                        : (project.projectId ?? `__unknown__${project.name}-${index}`)
                    }
                    testId={
                      project.isInbox
                        ? 'dashboard-project-row-inbox'
                        : project.projectId
                          ? `dashboard-project-row-${project.projectId}`
                          : `dashboard-project-row-unknown-${index}`
                    }
                    isActive={isRowActive}
                    leading={
                      project.isInbox ? (
                        <Inbox size={15} style={{ color: 'var(--color-text-secondary)' }} />
                      ) : (
                        <ProjectVisual icon={project.icon} color={project.color} size="xs" />
                      )
                    }
                    label={displayName}
                    meta={t('settings.dashboard.project_row_meta', {
                      count: formatDashboardNumber(project.itemCount, locale),
                      defaultValue: '{{count}} items',
                    })}
                    primaryValue={formatDashboardDuration(project.durationSeconds, t)}
                    shareLabel={formatDashboardPercent(shareRatio, 0)}
                    ratio={barRatio}
                    barColor={
                      project.isInbox
                        ? 'var(--color-chart-quaternary)'
                        : project.color || 'var(--color-chart-primary)'
                    }
                    onClick={
                      targetScope !== null
                        ? () => onSelectScope(isRowActive ? ALL_ITEMS_SCOPE : targetScope)
                        : undefined
                    }
                  />
                );
              })}
              {projects.length > 6 && (
                <Button
                  tier="ghost"
                  size="sm"
                  className="dashboard-expand-btn"
                  onClick={() => setShowAllProjects((prev) => !prev)}
                >
                  {showAllProjects
                    ? t('settings.dashboard.show_less', { defaultValue: 'Show less' })
                    : t('settings.dashboard.show_all_projects', {
                        count: projects.length,
                        defaultValue: 'Show all {{count}}',
                      })}
                </Button>
              )}
            </div>
          )}
        </div>

        <div className="dashboard-surface-card">
          <div className="dashboard-card-header">
            <div className="dashboard-card-heading">
              <div className="dashboard-card-title">
                {t('settings.dashboard.source_and_assignment', {
                  defaultValue: 'Source & Organization',
                })}
              </div>
              <div className="dashboard-card-subtitle">
                {t('settings.dashboard.source_and_assignment_hint', {
                  defaultValue: 'Recording vs batch imports and Inbox assignment split.',
                })}
              </div>
            </div>
          </div>

          <div className="dashboard-share-section">
            <div className="dashboard-share-heading">
              {t('settings.dashboard.recording_vs_batch_title', {
                defaultValue: 'Recording vs Batch Import',
              })}
            </div>
            <SegmentedShareBar
              testId="dashboard-source-split"
              ariaLabel={t('settings.dashboard.recording_vs_batch_title', {
                defaultValue: 'Recording vs Batch Import',
              })}
              parts={[
                {
                  key: 'recording',
                  label: t('settings.dashboard.source_recording', { defaultValue: 'Recordings' }),
                  value: overview.recordingCount,
                  displayValue: formatDashboardNumber(overview.recordingCount, locale),
                  color: 'var(--color-chart-secondary)',
                },
                {
                  key: 'batch',
                  label: t('settings.dashboard.source_batch', { defaultValue: 'Batch imports' }),
                  value: overview.batchCount,
                  displayValue: formatDashboardNumber(overview.batchCount, locale),
                  color: 'var(--color-chart-tertiary)',
                },
              ]}
            />
          </div>

          <div className="dashboard-share-section">
            <div className="dashboard-share-heading">
              {isAllScope
                ? t('settings.dashboard.assigned_vs_inbox_title', {
                    defaultValue: 'Project Assignment',
                  })
                : t('settings.dashboard.share_of_all_items', {
                    defaultValue: 'Share of All Projects',
                  })}
            </div>
            {isAllScope ? (
              <SegmentedShareBar
                testId="dashboard-assignment-split"
                ariaLabel={t('settings.dashboard.assigned_vs_inbox_title', {
                  defaultValue: 'Project Assignment',
                })}
                parts={[
                  {
                    key: 'assigned',
                    label: t('settings.dashboard.status_assigned', { defaultValue: 'In Projects' }),
                    value: overview.assignedCount,
                    displayValue: formatDashboardNumber(overview.assignedCount, locale),
                    color: 'var(--color-chart-primary)',
                  },
                  {
                    key: 'inbox',
                    label: t('projects.inbox', { defaultValue: 'Inbox' }),
                    value: overview.unassignedCount,
                    displayValue: formatDashboardNumber(overview.unassignedCount, locale),
                    color: 'var(--color-chart-quaternary)',
                  },
                ]}
              />
            ) : (
              <SegmentedShareBar
                testId="dashboard-scope-share-split"
                ariaLabel={t('settings.dashboard.share_of_all_items', {
                  defaultValue: 'Share of All Projects',
                })}
                parts={[
                  {
                    key: 'current',
                    label: t('settings.dashboard.current_scope', {
                      defaultValue: 'Selected scope',
                    }),
                    value:
                      rangeTotalDuration > 0 ? overview.totalDurationSeconds : overview.itemCount,
                    displayValue:
                      rangeTotalDuration > 0
                        ? formatDashboardDuration(overview.totalDurationSeconds, t)
                        : formatDashboardNumber(overview.itemCount, locale),
                    color: 'var(--color-chart-primary)',
                  },
                  {
                    key: 'other',
                    label: t('settings.dashboard.other_projects', { defaultValue: 'Other items' }),
                    value: rangeTotalDuration > 0 ? otherDuration : otherItems,
                    displayValue:
                      rangeTotalDuration > 0
                        ? formatDashboardDuration(otherDuration, t)
                        : formatDashboardNumber(otherItems, locale),
                    color: 'var(--color-chart-quaternary)',
                  },
                ]}
              />
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
