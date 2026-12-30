import {
  AlertCircle,
  Bot,
  ChartPie,
  FileText,
  Inbox,
  Layers,
  LoaderCircle,
  RefreshCw,
  Users,
} from 'lucide-react';
import type React from 'react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { dashboardService } from '../../../services/dashboardService';
import type {
  DashboardProjectScope,
  DashboardSnapshot,
  DashboardTimeRange,
} from '../../../types/dashboard';
import type { ProjectRecord } from '../../../types/project';
import { normalizeError } from '../../../utils/errorUtils';
import { Dropdown, type DropdownOption } from '../../Dropdown';
import { PanelModal } from '../../PanelModal';
import { SegmentedSubTabs } from '../../settings/SecondaryTabs';
import { Button, IconButton } from '../../ui/Button';
import { ALL_ITEMS_SCOPE, UNTAGGED_SCOPE } from '../constants';
import { ProjectVisual } from '../ProjectVisual';
import { DashboardLlmTab } from './DashboardLlmTab';
import { DashboardOverviewTab } from './DashboardOverviewTab';
import { DashboardSpeakersTab } from './DashboardSpeakersTab';
import {
  formatDashboardDuration,
  formatDashboardFullDate,
  formatDashboardNumber,
  formatDashboardUpdatedTime,
} from './formatters';
import './DashboardModal.css';

export type DashboardSectionTab = 'overview' | 'speakers' | 'llm';

interface DashboardModalProps {
  isOpen: boolean;
  initialTab?: DashboardSectionTab;
  initialScope?: string;
  projects: ProjectRecord[];
  onClose: () => void;
  onNavigateToScope: (scope: string) => void;
  onOpenLlmSettings: () => void;
}

const DEFAULT_RANGE: DashboardTimeRange = '30d';

function toBackendScope(scopeKey: string): DashboardProjectScope {
  if (scopeKey === ALL_ITEMS_SCOPE) {
    return { kind: 'all' };
  }
  if (scopeKey === UNTAGGED_SCOPE) {
    return { kind: 'inbox' };
  }
  return { kind: 'project', projectId: scopeKey };
}

function normalizeScopeKey(scopeKey?: string): string {
  if (!scopeKey || scopeKey === 'trash' || scopeKey === ALL_ITEMS_SCOPE) {
    return ALL_ITEMS_SCOPE;
  }
  return scopeKey;
}

export function DashboardModal({
  isOpen,
  initialTab = 'overview',
  initialScope = ALL_ITEMS_SCOPE,
  projects,
  onClose,
  onNavigateToScope,
  onOpenLlmSettings,
}: DashboardModalProps): React.JSX.Element | null {
  const { t, i18n } = useTranslation();
  const locale = i18n.language || undefined;

  const [activeTab, setActiveTab] = useState<DashboardSectionTab>(initialTab);
  const [range, setRange] = useState<DashboardTimeRange>(DEFAULT_RANGE);
  const [scopeKey, setScopeKey] = useState<string>(() => normalizeScopeKey(initialScope));
  const [snapshot, setSnapshot] = useState<DashboardSnapshot | null>(null);
  const [isFastLoading, setIsFastLoading] = useState(false);
  const [isDeepLoading, setIsDeepLoading] = useState(false);
  const [isRefreshing, setIsRefreshing] = useState(false);
  const [fastError, setFastError] = useState<string | null>(null);
  const [deepError, setDeepError] = useState<string | null>(null);

  const requestIdRef = useRef(0);
  const cacheRef = useRef<Partial<Record<string, DashboardSnapshot>>>({});
  const wasOpenRef = useRef(false);
  const rangeRef = useRef<DashboardTimeRange>(range);
  const snapshotRef = useRef<DashboardSnapshot | null>(snapshot);
  const prevInitialRef = useRef<{ tab: DashboardSectionTab; scope: string }>({
    tab: initialTab,
    scope: normalizeScopeKey(initialScope),
  });

  rangeRef.current = range;

  const commitSnapshot = useCallback((next: DashboardSnapshot | null) => {
    snapshotRef.current = next;
    setSnapshot(next);
  }, []);

  const loadSnapshot = useCallback(
    async (targetRange: DashboardTimeRange, targetScopeKey: string, force = false) => {
      const cacheKey = `${targetRange}:${targetScopeKey}`;
      if (!force) {
        const cached = cacheRef.current[cacheKey];
        if (cached) {
          requestIdRef.current += 1;
          commitSnapshot(cached);
          setFastError(null);
          setDeepError(null);
          setIsFastLoading(false);
          setIsDeepLoading(false);
          setIsRefreshing(false);
          return;
        }
      }

      const backendScope = toBackendScope(targetScopeKey);
      const requestId = ++requestIdRef.current;
      const keepVisibleSnapshot = force && snapshotRef.current !== null;
      if (!keepVisibleSnapshot) {
        commitSnapshot(null);
      }
      setFastError(null);
      setDeepError(null);
      setIsRefreshing(keepVisibleSnapshot);
      setIsFastLoading(!keepVisibleSnapshot);
      setIsDeepLoading(false);

      try {
        const fastSnapshot = await dashboardService.getFastSnapshot(targetRange, backendScope);
        if (requestId !== requestIdRef.current) {
          return;
        }

        commitSnapshot(fastSnapshot);
        setIsFastLoading(false);

        if (fastSnapshot.content.overview.itemCount === 0) {
          cacheRef.current[cacheKey] = fastSnapshot;
          setIsRefreshing(false);
          return;
        }

        setIsDeepLoading(true);
        try {
          const deepSnapshot = await dashboardService.getDeepSnapshot(targetRange, backendScope);
          if (requestId !== requestIdRef.current) {
            return;
          }
          cacheRef.current[cacheKey] = deepSnapshot;
          commitSnapshot(deepSnapshot);
        } catch (err) {
          if (requestId !== requestIdRef.current) {
            return;
          }
          setDeepError(normalizeError(err).message);
        } finally {
          if (requestId === requestIdRef.current) {
            setIsDeepLoading(false);
            setIsRefreshing(false);
          }
        }
      } catch (err) {
        if (requestId !== requestIdRef.current) {
          return;
        }
        if (!keepVisibleSnapshot) {
          commitSnapshot(null);
        }
        setFastError(normalizeError(err).message);
        setIsFastLoading(false);
        setIsDeepLoading(false);
        setIsRefreshing(false);
      }
    },
    [commitSnapshot]
  );

  useEffect(() => {
    const nextScope = normalizeScopeKey(initialScope);
    if (isOpen && !wasOpenRef.current) {
      wasOpenRef.current = true;
      cacheRef.current = {};
      prevInitialRef.current = { tab: initialTab, scope: nextScope };
      setActiveTab(initialTab);
      setScopeKey(nextScope);
      commitSnapshot(null);
      void loadSnapshot(rangeRef.current, nextScope, true);
    } else if (isOpen && wasOpenRef.current) {
      const prev = prevInitialRef.current;
      if (prev.tab !== initialTab || prev.scope !== nextScope) {
        prevInitialRef.current = { tab: initialTab, scope: nextScope };
        if (prev.tab !== initialTab) {
          setActiveTab(initialTab);
        }
        if (prev.scope !== nextScope) {
          setScopeKey(nextScope);
          void loadSnapshot(rangeRef.current, nextScope, false);
        }
      }
    } else if (!isOpen && wasOpenRef.current) {
      wasOpenRef.current = false;
      requestIdRef.current += 1;
    }
  }, [commitSnapshot, initialScope, initialTab, isOpen, loadSnapshot]);

  const handleRangeChange = (nextRange: DashboardTimeRange) => {
    if (nextRange === range) {
      return;
    }
    setRange(nextRange);
    void loadSnapshot(nextRange, scopeKey, false);
  };

  const handleScopeChange = (nextScopeRaw: string) => {
    const nextScope = normalizeScopeKey(nextScopeRaw);
    if (nextScope === scopeKey) {
      return;
    }
    setScopeKey(nextScope);
    void loadSnapshot(range, nextScope, false);
  };

  const handleRefresh = () => {
    if (isFastLoading || isDeepLoading || isRefreshing) {
      return;
    }
    delete cacheRef.current[`${range}:${scopeKey}`];
    void loadSnapshot(range, scopeKey, true);
  };

  const activeProject = useMemo(
    () =>
      scopeKey !== ALL_ITEMS_SCOPE && scopeKey !== UNTAGGED_SCOPE
        ? (projects.find((project) => project.id === scopeKey) ?? null)
        : null,
    [projects, scopeKey]
  );

  const scopeOptions: DropdownOption[] = useMemo(
    () => [
      {
        value: ALL_ITEMS_SCOPE,
        ariaLabel: t('settings.dashboard.scope_all', { defaultValue: 'All Projects' }),
        label: (
          <span className="dashboard-scope-option">
            <Layers size={14} style={{ color: 'var(--color-text-secondary)', flexShrink: 0 }} />
            <span className="dashboard-scope-option-label">
              {t('settings.dashboard.scope_all', { defaultValue: 'All Projects' })}
            </span>
          </span>
        ),
      },
      {
        value: UNTAGGED_SCOPE,
        ariaLabel: t('projects.inbox', { defaultValue: 'Inbox' }),
        label: (
          <span className="dashboard-scope-option">
            <Inbox size={14} style={{ color: 'var(--color-text-secondary)', flexShrink: 0 }} />
            <span className="dashboard-scope-option-label">
              {t('projects.inbox', { defaultValue: 'Inbox' })}
            </span>
          </span>
        ),
      },
      ...projects.map((project) => ({
        value: project.id,
        ariaLabel: project.name,
        label: (
          <span className="dashboard-scope-option">
            <ProjectVisual icon={project.icon} color={project.color} size="xs" />
            <span className="dashboard-scope-option-label">{project.name}</span>
          </span>
        ),
      })),
    ],
    [projects, t]
  );

  const isAllScope = scopeKey === ALL_ITEMS_SCOPE;
  const scopeTitle = isAllScope
    ? t('settings.dashboard.scope_all', { defaultValue: 'All Projects' })
    : scopeKey === UNTAGGED_SCOPE
      ? t('projects.inbox', { defaultValue: 'Inbox' })
      : (activeProject?.name ?? t('settings.dashboard.title', { defaultValue: 'Statistics' }));

  const insights = snapshot?.insights;
  const updatedTime = snapshot ? formatDashboardUpdatedTime(snapshot.generatedAt, locale) : '';
  const rangeMetaText = insights
    ? insights.rangeStartDate
      ? `${formatDashboardFullDate(insights.rangeStartDate, locale)} – ${formatDashboardFullDate(insights.rangeEndDate, locale)}`
      : t('settings.dashboard.range_all_label', { defaultValue: 'All time' })
    : '';

  const headerActions = (
    <div className="dashboard-header-controls">
      <Dropdown
        value={scopeKey}
        options={scopeOptions}
        onChange={handleScopeChange}
        className="dashboard-scope-dropdown"
        aria-label={t('settings.dashboard.scope_selector_aria', {
          defaultValue: 'Select project scope',
        })}
      />
      <SegmentedSubTabs<DashboardTimeRange>
        size="sm"
        id="dashboard-range-tabs"
        ariaLabel={t('settings.dashboard.time_range', { defaultValue: 'Time range' })}
        activeTab={range}
        onChange={handleRangeChange}
        items={[
          { value: '7d', label: t('settings.dashboard.range_7d', { defaultValue: '7d' }) },
          { value: '30d', label: t('settings.dashboard.range_30d', { defaultValue: '30d' }) },
          { value: '90d', label: t('settings.dashboard.range_90d', { defaultValue: '90d' }) },
          { value: 'all', label: t('settings.dashboard.range_all', { defaultValue: 'All' }) },
        ]}
      />
      <IconButton
        tier="ghost"
        size="md"
        icon={
          <RefreshCw
            size={15}
            className={
              isRefreshing || isFastLoading || isDeepLoading ? 'dashboard-spin' : undefined
            }
          />
        }
        onClick={handleRefresh}
        disabled={isRefreshing || isFastLoading || isDeepLoading}
        aria-label={t('settings.dashboard.refresh', { defaultValue: 'Refresh' })}
        tooltipPos="bottom-left"
      />
    </div>
  );

  const overview = snapshot?.content.overview;
  const speakers = snapshot?.content.speakers ?? null;
  const llmUsage = snapshot?.llmUsage;

  const totalGlobalItems = insights?.totalHistoryItemCount ?? overview?.itemCount ?? 0;
  const totalGlobalCalls = insights?.totalLlmCallCount ?? llmUsage?.totals.callCount ?? 0;
  const isGlobalEmpty = snapshot !== null && totalGlobalItems === 0 && totalGlobalCalls === 0;
  const isRangeEmpty =
    snapshot !== null &&
    !isGlobalEmpty &&
    (overview?.itemCount ?? 0) === 0 &&
    (llmUsage?.totals.callCount ?? 0) === 0;

  const activeProjectCount = insights?.activeProjectCount ?? overview?.projectCount ?? 0;

  return (
    <PanelModal
      isOpen={isOpen}
      onClose={onClose}
      size="settings"
      ariaLabelledby="dashboard-modal-title"
      className="dashboard-modal"
      overlayClassName="dashboard-overlay"
      headerClassName="dashboard-modal-header"
      contentClassName="dashboard-modal-content"
      badge={
        <>
          <ChartPie size={16} />
          <span>{t('settings.dashboard.title', { defaultValue: 'Statistics' })}</span>
        </>
      }
      title={<h2 id="dashboard-modal-title">{scopeTitle}</h2>}
      headerActions={headerActions}
    >
      {isFastLoading && !snapshot ? (
        <div className="dashboard-state-box" data-testid="dashboard-loading">
          <LoaderCircle size={20} className="dashboard-spin" />
          <div className="dashboard-state-desc">
            {t('settings.dashboard.loading', { defaultValue: 'Loading statistics...' })}
          </div>
        </div>
      ) : !snapshot ? (
        <div className="dashboard-state-box" data-testid="dashboard-error">
          <AlertCircle size={20} style={{ color: 'var(--color-error)' }} />
          <div className="dashboard-state-title">
            {t('settings.dashboard.error_title', { defaultValue: 'Statistics unavailable' })}
          </div>
          <div className="dashboard-state-desc">
            {fastError ||
              t('settings.dashboard.error_body', {
                defaultValue: 'Try reloading statistics data.',
              })}
          </div>
          <Button
            tier="secondary"
            size="sm"
            onClick={() => void loadSnapshot(range, scopeKey, true)}
          >
            {t('settings.dashboard.retry', { defaultValue: 'Retry' })}
          </Button>
        </div>
      ) : isGlobalEmpty ? (
        <div className="dashboard-state-box" data-testid="dashboard-empty">
          <ChartPie size={26} style={{ color: 'var(--color-text-muted)' }} />
          <div className="dashboard-state-title">
            {t('settings.dashboard.empty_title', { defaultValue: 'No statistics data yet' })}
          </div>
          <div className="dashboard-state-desc">
            {t('settings.dashboard.empty_body', {
              defaultValue:
                'Saved transcripts and successful LLM calls will start appearing here automatically.',
            })}
          </div>
          <Button tier="secondary" size="sm" onClick={onOpenLlmSettings}>
            {t('settings.dashboard.open_llm_settings', { defaultValue: 'Open LLM Settings' })}
          </Button>
        </div>
      ) : (
        <>
          {fastError && (
            <div className="dashboard-warning-bar" data-testid="dashboard-refresh-error">
              <div className="dashboard-warning-bar-main">
                <AlertCircle size={15} />
                <span>{fastError}</span>
              </div>
              <Button
                tier="ghost"
                size="sm"
                onClick={() => void loadSnapshot(range, scopeKey, true)}
              >
                {t('settings.dashboard.retry', { defaultValue: 'Retry' })}
              </Button>
            </div>
          )}
          <div className="dashboard-hero-strip" data-testid="dashboard-hero-strip">
            <div className="dashboard-hero-card">
              <div className="dashboard-hero-label">
                <span
                  className="dashboard-hero-dot"
                  style={{ background: 'var(--color-chart-primary)' }}
                />
                {t('settings.dashboard.items', { defaultValue: 'Items' })}
              </div>
              <div className="dashboard-hero-value">
                {formatDashboardNumber(overview?.itemCount ?? 0, locale)}
              </div>
              <div className="dashboard-hero-sub">
                {t('settings.dashboard.hero_items_sub', {
                  recordings: formatDashboardNumber(overview?.recordingCount ?? 0, locale),
                  batch: formatDashboardNumber(overview?.batchCount ?? 0, locale),
                  defaultValue: '{{recordings}} rec · {{batch}} import',
                })}
              </div>
            </div>

            <div className="dashboard-hero-card">
              <div className="dashboard-hero-label">
                <span
                  className="dashboard-hero-dot"
                  style={{ background: 'var(--color-chart-tertiary)' }}
                />
                {t('settings.dashboard.total_duration', { defaultValue: 'Total Duration' })}
              </div>
              <div className="dashboard-hero-value">
                {formatDashboardDuration(overview?.totalDurationSeconds ?? 0, t)}
              </div>
              <div className="dashboard-hero-sub">
                {isAllScope
                  ? t('settings.dashboard.hero_projects_sub', {
                      count: activeProjectCount,
                      formattedCount: formatDashboardNumber(activeProjectCount, locale),
                      defaultValue:
                        activeProjectCount === 1
                          ? '{{formattedCount}} active project'
                          : '{{formattedCount}} active projects',
                    })
                  : scopeTitle}
              </div>
            </div>

            <div className="dashboard-hero-card">
              <div className="dashboard-hero-label">
                <span
                  className="dashboard-hero-dot"
                  style={{ background: 'var(--color-chart-secondary)' }}
                />
                {t('settings.dashboard.transcript_characters', {
                  defaultValue: 'Transcript Characters',
                })}
              </div>
              {typeof overview?.transcriptCharacterCount === 'number' ? (
                <>
                  <div className="dashboard-hero-value">
                    {formatDashboardNumber(overview.transcriptCharacterCount, locale)}
                  </div>
                  <div className="dashboard-hero-sub">
                    {speakers
                      ? t('settings.dashboard.hero_speakers_sub', {
                          count: formatDashboardNumber(speakers.identifiedSpeakerCount, locale),
                          defaultValue: '{{count}} identified speakers',
                        })
                      : t('settings.dashboard.deep_scan_done', { defaultValue: 'Scanned' })}
                  </div>
                </>
              ) : isDeepLoading ? (
                <>
                  <div className="dashboard-shimmer-line is-value" />
                  <div className="dashboard-hero-sub">
                    {t('settings.dashboard.scanning', { defaultValue: 'Scanning...' })}
                  </div>
                </>
              ) : (
                <>
                  <div className="dashboard-hero-value">—</div>
                  <div className="dashboard-hero-sub">
                    {overview?.itemCount === 0
                      ? t('settings.dashboard.no_items_in_range', { defaultValue: 'No items' })
                      : t('settings.dashboard.scan_unavailable', { defaultValue: 'Unavailable' })}
                  </div>
                </>
              )}
            </div>

            <div className="dashboard-hero-card">
              <div className="dashboard-hero-label">
                <span
                  className="dashboard-hero-dot"
                  style={{ background: 'var(--color-chart-quaternary)' }}
                />
                {t('settings.dashboard.total_tokens', { defaultValue: 'Total Tokens' })}
              </div>
              <div className="dashboard-hero-value">
                {formatDashboardNumber(llmUsage?.totals.totalTokens ?? 0, locale)}
              </div>
              <div className="dashboard-hero-sub">
                {t('settings.dashboard.hero_calls_sub', {
                  count: formatDashboardNumber(llmUsage?.totals.callCount ?? 0, locale),
                  defaultValue: '{{count}} LLM calls',
                })}
              </div>
            </div>
          </div>

          {isRangeEmpty ? (
            <div className="dashboard-state-box" data-testid="dashboard-range-empty">
              <div className="dashboard-state-title">
                {t('settings.dashboard.range_empty_title', {
                  defaultValue: 'No activity in this range',
                })}
              </div>
              <div className="dashboard-state-desc">
                {range === 'all' && !isAllScope
                  ? t('settings.dashboard.scope_empty_body', {
                      defaultValue:
                        'No records in this scope yet. Switch back to All Projects to view other items.',
                    })
                  : t('settings.dashboard.range_empty_body', {
                      defaultValue:
                        'You have historical records outside the selected window. Expand the range to view them.',
                    })}
              </div>
              {(range !== 'all' || !isAllScope) && (
                <div className="dashboard-scope-actions">
                  {range !== 'all' && (
                    <Button tier="secondary" size="sm" onClick={() => handleRangeChange('all')}>
                      {t('settings.dashboard.switch_to_all', {
                        defaultValue: 'Switch to All Time',
                      })}
                    </Button>
                  )}
                  {!isAllScope && (
                    <Button
                      tier="secondary"
                      size="sm"
                      onClick={() => handleScopeChange(ALL_ITEMS_SCOPE)}
                    >
                      {t('settings.dashboard.reset_scope_all', { defaultValue: 'All Projects' })}
                    </Button>
                  )}
                </div>
              )}
            </div>
          ) : (
            <>
              <div className="dashboard-tabs-bar">
                <SegmentedSubTabs<DashboardSectionTab>
                  idPrefix="dashboard-tab"
                  ariaLabel={t('settings.dashboard.sections_aria', {
                    defaultValue: 'Statistics sections',
                  })}
                  activeTab={activeTab}
                  onChange={setActiveTab}
                  items={[
                    {
                      value: 'overview',
                      icon: <FileText size={14} />,
                      label: t('settings.dashboard.tab_overview', { defaultValue: 'Overview' }),
                    },
                    {
                      value: 'speakers',
                      icon: <Users size={14} />,
                      label: t('settings.dashboard.tab_speakers', { defaultValue: 'Speakers' }),
                    },
                    {
                      value: 'llm',
                      icon: <Bot size={14} />,
                      label: t('settings.dashboard.tab_llm', { defaultValue: 'LLM Usage' }),
                    },
                  ]}
                />

                <div className="dashboard-tabs-trailing">
                  {isDeepLoading && (
                    <div className="dashboard-scan-pill" data-testid="dashboard-partial">
                      <LoaderCircle size={13} className="dashboard-spin" />
                      <span>
                        {t('settings.dashboard.partial_loading', {
                          defaultValue: 'Scanning transcripts & speakers...',
                        })}
                      </span>
                    </div>
                  )}
                  {!isDeepLoading && deepError && (
                    <div className="dashboard-scan-pill warning" data-testid="dashboard-deep-error">
                      <AlertCircle size={13} />
                      <span>
                        {t('settings.dashboard.partial_error', {
                          message: deepError,
                          defaultValue: 'Some details unavailable: {{message}}',
                        })}
                      </span>
                    </div>
                  )}
                  {!isDeepLoading && !deepError && (rangeMetaText || updatedTime) && (
                    <div className="dashboard-inline-meta">
                      {rangeMetaText && <span>{rangeMetaText}</span>}
                      {rangeMetaText && updatedTime && (
                        <span className="dashboard-meta-divider" aria-hidden="true">
                          ·
                        </span>
                      )}
                      {updatedTime && (
                        <span>
                          {t('settings.dashboard.updated_at', {
                            time: updatedTime,
                            defaultValue: 'Updated {{time}}',
                          })}
                        </span>
                      )}
                    </div>
                  )}
                </div>
              </div>

              {activeTab === 'overview' && overview && (
                <DashboardOverviewTab
                  overview={overview}
                  insights={insights}
                  activeScope={scopeKey}
                  onSelectScope={handleScopeChange}
                  onNavigateToScope={onNavigateToScope}
                />
              )}
              {activeTab === 'speakers' && overview && (
                <DashboardSpeakersTab
                  overview={overview}
                  speakers={speakers}
                  isDeepLoading={isDeepLoading}
                  deepError={deepError}
                />
              )}
              {activeTab === 'llm' && llmUsage && (
                <DashboardLlmTab
                  llmUsage={llmUsage}
                  insights={insights}
                  scopeMode={isAllScope ? 'all' : scopeKey === UNTAGGED_SCOPE ? 'inbox' : 'project'}
                  onOpenLlmSettings={onOpenLlmSettings}
                />
              )}
            </>
          )}
        </>
      )}
    </PanelModal>
  );
}

export default DashboardModal;
