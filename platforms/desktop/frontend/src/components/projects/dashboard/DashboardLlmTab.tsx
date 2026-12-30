import { AlertCircle, ArrowRight, Bot, Info } from 'lucide-react';
import type React from 'react';
import { useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { DashboardInsights, DashboardLlmUsageStats } from '../../../types/dashboard';
import { ProviderLogo } from '../../icons/ProviderLogos';
import { SegmentedSubTabs } from '../../settings/SecondaryTabs';
import { Button } from '../../ui/Button';
import {
  RankedBarRow,
  SegmentedShareBar,
  StackedTokenBarChart,
  type StackedTokenDatum,
  TrendBarChart,
  type TrendBarDatum,
} from './DashboardCharts';
import {
  formatDashboardCompactNumber,
  formatDashboardDate,
  formatDashboardNumber,
  formatDashboardPercent,
  resolveCategoryDisplayLabel,
  resolveProviderDisplayLabel,
} from './formatters';

type LlmTrendMetric = 'tokens' | 'calls';

interface DashboardLlmTabProps {
  llmUsage: DashboardLlmUsageStats;
  insights?: DashboardInsights;
  scopeMode?: 'all' | 'inbox' | 'project';
  onOpenLlmSettings: () => void;
}

export function DashboardLlmTab({
  llmUsage,
  insights,
  scopeMode = 'all',
  onOpenLlmSettings,
}: DashboardLlmTabProps): React.JSX.Element {
  const { t, i18n } = useTranslation();
  const locale = i18n.language || undefined;
  const [metric, setMetric] = useState<LlmTrendMetric>('tokens');
  const [showAllProviders, setShowAllProviders] = useState(false);
  const [showAllCategories, setShowAllCategories] = useState(false);

  const granularity = insights?.granularity ?? 'day';
  const tokenTrendData: StackedTokenDatum[] = useMemo(() => {
    return llmUsage.recentDaily.map((point) => {
      const dateLabel = formatDashboardDate(point.date, granularity, locale);
      return {
        key: point.date,
        axisLabel: dateLabel,
        tooltipLabel: dateLabel,
        promptTokens: point.promptTokens,
        completionTokens: point.completionTokens,
        promptDisplay: formatDashboardNumber(point.promptTokens, locale),
        completionDisplay: formatDashboardNumber(point.completionTokens, locale),
        totalDisplay: formatDashboardNumber(point.totalTokens, locale),
      };
    });
  }, [granularity, llmUsage.recentDaily, locale]);

  const callTrendData: TrendBarDatum[] = useMemo(() => {
    return llmUsage.recentDaily.map((point) => {
      const dateLabel = formatDashboardDate(point.date, granularity, locale);
      return {
        key: point.date,
        axisLabel: dateLabel,
        tooltipLabel: dateLabel,
        value: point.callCount,
        displayValue: formatDashboardNumber(point.callCount, locale),
      };
    });
  }, [granularity, llmUsage.recentDaily, locale]);

  if (llmUsage.totals.callCount === 0) {
    return (
      <div className="dashboard-tab-body" data-testid="dashboard-panel-llm">
        <div className="dashboard-state-box" data-testid="dashboard-llm-empty">
          <Bot size={26} style={{ color: 'var(--color-text-muted)' }} />
          <div className="dashboard-state-title">
            {t('settings.dashboard.no_tracked_calls', { defaultValue: 'No tracked calls yet.' })}
          </div>
          <div className="dashboard-state-desc">
            {t('settings.dashboard.llm_empty_range_hint', {
              defaultValue:
                'Configure an LLM provider or expand the time range to inspect previous usage.',
            })}
          </div>
          <Button
            tier="secondary"
            size="sm"
            rightIcon={<ArrowRight size={14} />}
            onClick={onOpenLlmSettings}
          >
            {t('settings.dashboard.open_llm_settings', { defaultValue: 'Open LLM Settings' })}
          </Button>
        </div>
      </div>
    );
  }

  const extended = insights?.extendedTokens;
  const cachedInputTokens = extended?.cachedInputTokens ?? 0;
  const cacheCreationTokens = extended?.cacheCreationInputTokens ?? 0;
  const reasoningTokens = extended?.reasoningTokens ?? 0;
  const avgTokensPerCall =
    extended?.avgTokensPerCall ??
    (llmUsage.totals.callsWithUsage > 0
      ? llmUsage.totals.totalTokens / llmUsage.totals.callsWithUsage
      : 0);
  const cacheHitRatio =
    llmUsage.totals.promptTokens > 0 ? cachedInputTokens / llmUsage.totals.promptTokens : 0;

  const providerRows = showAllProviders ? llmUsage.byProvider : llmUsage.byProviderTopRows;
  const categoryRows = showAllCategories ? llmUsage.byCategory : llmUsage.byCategoryTopRows;
  const totalUsageBasis = llmUsage.totals.totalTokens > 0 ? 'tokens' : 'calls';
  const totalDenominator =
    totalUsageBasis === 'tokens' ? llmUsage.totals.totalTokens : llmUsage.totals.callCount;
  const maxProviderBasisValue = Math.max(
    1,
    llmUsage.byProvider.reduce(
      (max, item) =>
        Math.max(max, totalUsageBasis === 'tokens' ? item.stats.totalTokens : item.stats.callCount),
      0
    )
  );
  const maxCategoryBasisValue = Math.max(
    1,
    llmUsage.byCategory.reduce(
      (max, item) =>
        Math.max(max, totalUsageBasis === 'tokens' ? item.stats.totalTokens : item.stats.callCount),
      0
    )
  );

  return (
    <div className="dashboard-tab-body" data-testid="dashboard-panel-llm">
      {scopeMode !== 'all' && (
        <div className="dashboard-global-note" data-testid="dashboard-llm-scope-note">
          <Info size={14} />
          <span>
            {scopeMode === 'inbox'
              ? t('settings.dashboard.llm_inbox_legacy_hint', {
                  defaultValue:
                    'Includes calls saved before project tracking, connection tests, and other unassigned calls.',
                })
              : t('settings.dashboard.llm_project_legacy_hint', {
                  defaultValue:
                    'Shows calls recorded for this project. Calls saved before this update are grouped under Inbox.',
                })}
          </span>
        </div>
      )}
      {llmUsage.totals.callsWithoutUsage > 0 && (
        <div className="dashboard-warning-bar" data-testid="dashboard-llm-missing-usage">
          <div className="dashboard-warning-bar-main">
            <AlertCircle size={15} />
            <span>
              {t('settings.dashboard.missing_usage_hint', {
                count: formatDashboardNumber(llmUsage.totals.callsWithoutUsage, locale),
                defaultValue:
                  '{{count}} successful calls did not include token usage from the provider.',
              })}
            </span>
          </div>
          <Button tier="ghost" size="sm" onClick={onOpenLlmSettings}>
            {t('settings.dashboard.open_llm_settings', { defaultValue: 'Open LLM Settings' })}
          </Button>
        </div>
      )}

      <div className="dashboard-surface-card">
        <div className="dashboard-card-header">
          <div className="dashboard-card-heading">
            <div className="dashboard-card-title">
              {metric === 'tokens'
                ? t('settings.dashboard.trend_tokens_title', { defaultValue: 'Token Trend' })
                : t('settings.dashboard.trend_calls_title', { defaultValue: 'Call Trend' })}
            </div>
            <div className="dashboard-card-subtitle">
              {metric === 'tokens'
                ? t('settings.dashboard.recent_token_trend_hint', {
                    defaultValue: 'Prompt and completion tokens recorded across the range.',
                  })
                : t('settings.dashboard.recent_calls_trend_hint', {
                    defaultValue: 'Successful LLM calls recorded across the range.',
                  })}
            </div>
          </div>
          <div className="dashboard-modal-controls">
            {metric === 'tokens' && (
              <div className="dashboard-legend-inline" aria-hidden="true">
                <span className="dashboard-legend-item">
                  <span
                    className="dashboard-legend-dot"
                    style={{ background: 'var(--color-chart-tertiary)' }}
                  />
                  {t('settings.dashboard.prompt_tokens_short', { defaultValue: 'Prompt' })}
                </span>
                <span className="dashboard-legend-item">
                  <span
                    className="dashboard-legend-dot"
                    style={{ background: 'var(--color-chart-quaternary)' }}
                  />
                  {t('settings.dashboard.completion_tokens_short', {
                    defaultValue: 'Completion',
                  })}
                </span>
              </div>
            )}
            <SegmentedSubTabs<LlmTrendMetric>
              size="sm"
              ariaLabel={t('settings.dashboard.llm_trend_metric', {
                defaultValue: 'LLM trend metric',
              })}
              activeTab={metric}
              onChange={setMetric}
              items={[
                {
                  value: 'tokens',
                  label: t('settings.dashboard.metric_tokens', { defaultValue: 'Tokens' }),
                },
                {
                  value: 'calls',
                  label: t('settings.dashboard.metric_calls', { defaultValue: 'Calls' }),
                },
              ]}
            />
          </div>
        </div>
        {metric === 'tokens' ? (
          <StackedTokenBarChart
            data={tokenTrendData}
            promptLabel={t('settings.dashboard.prompt_tokens_short', { defaultValue: 'Prompt' })}
            completionLabel={t('settings.dashboard.completion_tokens_short', {
              defaultValue: 'Completion',
            })}
            totalLabel={t('settings.dashboard.total_tokens', { defaultValue: 'Total Tokens' })}
            yAxisFormatter={(value) => formatDashboardCompactNumber(value, locale)}
            testId="dashboard-llm-trend-chart"
          />
        ) : (
          <TrendBarChart
            data={callTrendData}
            seriesLabel={t('settings.dashboard.llm_call_count', {
              defaultValue: 'Successful Calls',
            })}
            color="var(--color-chart-secondary)"
            yAxisFormatter={(value) => formatDashboardCompactNumber(value, locale)}
            testId="dashboard-llm-trend-chart"
          />
        )}
      </div>

      <div className="dashboard-surface-card" data-testid="dashboard-token-composition">
        <div className="dashboard-card-header">
          <div className="dashboard-card-heading">
            <div className="dashboard-card-title">
              {t('settings.dashboard.token_composition', { defaultValue: 'Token Composition' })}
            </div>
            {llmUsage.startedAt ? (
              <div className="dashboard-card-subtitle">
                {t('settings.dashboard.tracking_since', {
                  date: llmUsage.trackingSinceDisplay || llmUsage.startedAt,
                  defaultValue: 'Tracking since {{date}}',
                })}
              </div>
            ) : null}
          </div>
          <div className="dashboard-card-subtitle">
            {t('settings.dashboard.avg_tokens_per_call', {
              tokens: formatDashboardNumber(avgTokensPerCall, locale),
              defaultValue: 'Avg {{tokens}} tokens / call',
            })}
          </div>
        </div>

        <SegmentedShareBar
          ariaLabel={t('settings.dashboard.token_composition', {
            defaultValue: 'Token Composition',
          })}
          parts={[
            {
              key: 'prompt',
              label: t('settings.dashboard.prompt_tokens_short', { defaultValue: 'Prompt' }),
              value: llmUsage.totals.promptTokens,
              displayValue: formatDashboardNumber(llmUsage.totals.promptTokens, locale),
              color: 'var(--color-chart-tertiary)',
            },
            {
              key: 'completion',
              label: t('settings.dashboard.completion_tokens_short', {
                defaultValue: 'Completion',
              }),
              value: llmUsage.totals.completionTokens,
              displayValue: formatDashboardNumber(llmUsage.totals.completionTokens, locale),
              color: 'var(--color-chart-quaternary)',
            },
          ]}
        />

        <div className="dashboard-token-subgrid">
          <div className="dashboard-token-subitem">
            <span className="dashboard-token-sublabel">
              {t('settings.dashboard.cached_input_tokens', { defaultValue: 'Cached Input' })}
            </span>
            <span
              className={`dashboard-token-subvalue${cachedInputTokens <= 0 ? ' is-muted' : ''}`}
              data-testid="dashboard-cached-input-tokens"
            >
              {cachedInputTokens > 0 ? formatDashboardNumber(cachedInputTokens, locale) : '—'}
            </span>
            <span className="dashboard-token-subhint">
              {cachedInputTokens > 0
                ? t('settings.dashboard.cache_hit_rate', {
                    percent: formatDashboardPercent(cacheHitRatio, 0),
                    defaultValue: '{{percent}} of prompt',
                  })
                : t('settings.dashboard.not_reported', { defaultValue: 'Not reported' })}
            </span>
          </div>
          <div className="dashboard-token-subitem">
            <span className="dashboard-token-sublabel">
              {t('settings.dashboard.cache_creation_tokens', { defaultValue: 'Cache Creation' })}
            </span>
            <span
              className={`dashboard-token-subvalue${cacheCreationTokens <= 0 ? ' is-muted' : ''}`}
            >
              {cacheCreationTokens > 0 ? formatDashboardNumber(cacheCreationTokens, locale) : '—'}
            </span>
            <span className="dashboard-token-subhint">
              {t('settings.dashboard.prompt_cache_writes', { defaultValue: 'Cache write tokens' })}
            </span>
          </div>
          <div className="dashboard-token-subitem">
            <span className="dashboard-token-sublabel">
              {t('settings.dashboard.reasoning_tokens', { defaultValue: 'Reasoning Tokens' })}
            </span>
            <span
              className={`dashboard-token-subvalue${reasoningTokens <= 0 ? ' is-muted' : ''}`}
              data-testid="dashboard-reasoning-tokens"
            >
              {reasoningTokens > 0 ? formatDashboardNumber(reasoningTokens, locale) : '—'}
            </span>
            <span className="dashboard-token-subhint">
              {t('settings.dashboard.thinking_tokens_hint', {
                defaultValue: 'Model thinking output',
              })}
            </span>
          </div>
          <div className="dashboard-token-subitem">
            <span className="dashboard-token-sublabel">
              {t('settings.dashboard.usage_completeness', { defaultValue: 'Usage Coverage' })}
            </span>
            <span className="dashboard-token-subvalue">
              {formatDashboardNumber(llmUsage.totals.callsWithUsage, locale)} /{' '}
              {formatDashboardNumber(llmUsage.totals.callCount, locale)}
            </span>
            <span className="dashboard-token-subhint">
              {formatDashboardPercent(
                llmUsage.totals.callCount > 0
                  ? llmUsage.totals.callsWithUsage / llmUsage.totals.callCount
                  : 0,
                0
              )}
            </span>
          </div>
        </div>
      </div>

      <div className="dashboard-grid-two">
        <div className="dashboard-surface-card">
          <div className="dashboard-card-title">
            {t('settings.dashboard.by_provider', { defaultValue: 'By Provider' })}
          </div>
          <div className="dashboard-ranked-list" data-testid="dashboard-provider-breakdown">
            {providerRows.map((item) => {
              const label = resolveProviderDisplayLabel(item.key, t);
              const primaryNum =
                totalUsageBasis === 'tokens' ? item.stats.totalTokens : item.stats.callCount;
              return (
                <RankedBarRow
                  key={item.key}
                  leading={<ProviderLogo provider={item.key} label={label} size={18} />}
                  label={label}
                  meta={t('settings.dashboard.calls_and_tokens', {
                    calls: formatDashboardNumber(item.stats.callCount, locale),
                    tokens: formatDashboardNumber(item.stats.totalTokens, locale),
                    defaultValue: '{{calls}} calls · {{tokens}} tokens',
                  })}
                  primaryValue={
                    totalUsageBasis === 'tokens'
                      ? formatDashboardCompactNumber(item.stats.totalTokens, locale)
                      : formatDashboardNumber(item.stats.callCount, locale)
                  }
                  shareLabel={
                    totalDenominator > 0
                      ? formatDashboardPercent(primaryNum / totalDenominator, 0)
                      : undefined
                  }
                  ratio={primaryNum / maxProviderBasisValue}
                  barColor="var(--color-chart-secondary)"
                />
              );
            })}
            {llmUsage.byProvider.length > 6 && (
              <Button
                tier="ghost"
                size="sm"
                className="dashboard-expand-btn"
                data-testid="dashboard-expand-providers"
                onClick={() => setShowAllProviders((prev) => !prev)}
              >
                {showAllProviders
                  ? t('settings.dashboard.show_less', { defaultValue: 'Show less' })
                  : t('settings.dashboard.show_all', {
                      count: llmUsage.byProvider.length,
                      defaultValue: 'Show all {{count}}',
                    })}
              </Button>
            )}
          </div>
        </div>

        <div className="dashboard-surface-card">
          <div className="dashboard-card-title">
            {t('settings.dashboard.by_category', { defaultValue: 'By Category' })}
          </div>
          <div className="dashboard-ranked-list" data-testid="dashboard-category-breakdown">
            {categoryRows.map((item) => {
              const label = resolveCategoryDisplayLabel(item.key, t);
              const primaryNum =
                totalUsageBasis === 'tokens' ? item.stats.totalTokens : item.stats.callCount;
              return (
                <RankedBarRow
                  key={item.key}
                  label={label}
                  meta={t('settings.dashboard.calls_and_tokens', {
                    calls: formatDashboardNumber(item.stats.callCount, locale),
                    tokens: formatDashboardNumber(item.stats.totalTokens, locale),
                    defaultValue: '{{calls}} calls · {{tokens}} tokens',
                  })}
                  primaryValue={
                    totalUsageBasis === 'tokens'
                      ? formatDashboardCompactNumber(item.stats.totalTokens, locale)
                      : formatDashboardNumber(item.stats.callCount, locale)
                  }
                  shareLabel={
                    totalDenominator > 0
                      ? formatDashboardPercent(primaryNum / totalDenominator, 0)
                      : undefined
                  }
                  ratio={primaryNum / maxCategoryBasisValue}
                  barColor="var(--color-chart-primary)"
                />
              );
            })}
            {llmUsage.byCategory.length > 6 && (
              <Button
                tier="ghost"
                size="sm"
                className="dashboard-expand-btn"
                data-testid="dashboard-expand-categories"
                onClick={() => setShowAllCategories((prev) => !prev)}
              >
                {showAllCategories
                  ? t('settings.dashboard.show_less', { defaultValue: 'Show less' })
                  : t('settings.dashboard.show_all', {
                      count: llmUsage.byCategory.length,
                      defaultValue: 'Show all {{count}}',
                    })}
              </Button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
