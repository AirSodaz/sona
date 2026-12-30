import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import enLocale from '../../../../locales/en.json';
import { dashboardService } from '../../../../services/dashboardService';
import type {
  DashboardProjectScope,
  DashboardSnapshot,
  DashboardTimeRange,
} from '../../../../types/dashboard';
import type { ProjectRecord } from '../../../../types/project';
import { getStackedSegmentRadii, renderStackedSegmentShape } from '../DashboardCharts';
import { DashboardModal } from '../DashboardModal';
import { formatDashboardDuration, formatDashboardPercent } from '../formatters';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) => {
      if (typeof options?.defaultValue === 'string') {
        return options.defaultValue.replace(/\{\{(\w+)\}\}/g, (_match, name) =>
          String(options[name] ?? '')
        );
      }
      return key;
    },
    i18n: { language: 'en' },
  }),
}));

vi.mock('../../../../services/dashboardService', () => ({
  dashboardService: {
    getFastSnapshot: vi.fn(),
    getDeepSnapshot: vi.fn(),
  },
}));

vi.mock('../../../icons/ProviderLogos', () => ({
  ProviderLogo: ({ provider }: { provider?: string }) => (
    <span data-testid={`provider-logo-${provider}`} />
  ),
}));

const MOCK_PROJECTS: ProjectRecord[] = [
  {
    id: 'proj-meetings',
    name: 'Weekly Sync',
    description: 'Team meetings',
    icon: null,
    color: '#7c6352',
    sortOrder: 0,
    createdAt: 1000,
    updatedAt: 1000,
  },
];

function makeBucket(calls: number, withUsage: number, prompt: number, completion: number) {
  const total = prompt + completion;
  return {
    callCount: calls,
    callCountDisplay: String(calls),
    callsWithUsage: withUsage,
    callsWithUsageDisplay: String(withUsage),
    callsWithoutUsage: calls - withUsage,
    callsWithoutUsageDisplay: String(calls - withUsage),
    promptTokens: prompt,
    promptTokensDisplay: String(prompt),
    completionTokens: completion,
    completionTokensDisplay: String(completion),
    totalTokens: total,
    totalTokensDisplay: String(total),
  };
}

function makeSnapshot(
  options: {
    range?: DashboardTimeRange;
    scope?: DashboardProjectScope;
    deep?: boolean;
    itemCount?: number;
    callCount?: number;
    totalHistoryItemCount?: number;
    totalLlmCallCount?: number;
    cachedInputTokens?: number;
    reasoningTokens?: number;
    callsWithoutUsage?: number;
  } = {}
): DashboardSnapshot {
  const range = options.range ?? '30d';
  const scope = options.scope ?? { kind: 'all' };
  const deep = options.deep ?? true;
  const itemCount = options.itemCount ?? 4;
  const callCount = options.callCount ?? 3;
  const callsWithoutUsage = options.callsWithoutUsage ?? 0;
  const withUsage = Math.max(0, callCount - callsWithoutUsage);
  const totalHistoryItemCount = options.totalHistoryItemCount ?? itemCount;
  const totalLlmCallCount = options.totalLlmCallCount ?? callCount;

  return {
    content: {
      overview: {
        itemCount,
        itemCountDisplay: String(itemCount),
        projectCount: 2,
        projectCountDisplay: '2',
        totalDurationSeconds: itemCount * 120,
        totalDurationDisplay: `${itemCount * 2}m`,
        transcriptCharacterCount: deep ? 2048 : undefined,
        transcriptCharacterCountDisplay: deep ? '2,048' : undefined,
        recordingCount: Math.max(0, itemCount - 1),
        recordingCountDisplay: String(Math.max(0, itemCount - 1)),
        batchCount: itemCount > 0 ? 1 : 0,
        batchCountDisplay: itemCount > 0 ? '1' : '0',
        unassignedCount: itemCount > 0 ? 1 : 0,
        unassignedCountDisplay: itemCount > 0 ? '1' : '0',
        assignedCount: Math.max(0, itemCount - 1),
        assignedCountDisplay: String(Math.max(0, itemCount - 1)),
        recentDailyItems: [
          {
            date: '2026-12-28',
            dateLabel: '12-28',
            itemCount: 2,
            itemCountDisplay: '2',
            durationSeconds: 240,
            durationDisplay: '4m',
          },
          {
            date: '2026-12-29',
            dateLabel: '12-29',
            itemCount: 2,
            itemCountDisplay: '2',
            durationSeconds: 240,
            durationDisplay: '4m',
          },
        ],
        isDeepLoaded: deep,
      },
      speakers: deep
        ? {
            annotatedItemCount: 2,
            annotatedItemCountDisplay: '2',
            speakerAttributedDuration: 300,
            speakerAttributedDurationDisplay: '5m',
            identifiedSpeakerCount: 1,
            identifiedSpeakerCountDisplay: '1',
            anonymousSpeakerSlotCount: 1,
            anonymousSpeakerSlotCountDisplay: '1',
            speakerTaggedSegmentCount: 5,
            speakerTaggedSegmentCountDisplay: '5',
            totalSegmentCount: 8,
            totalSegmentCountDisplay: '8',
            totalSegmentDuration: 480,
            totalSegmentDurationDisplay: '8m',
            identifiedDuration: 200,
            identifiedDurationDisplay: '3m',
            anonymousDuration: 100,
            anonymousDurationDisplay: '2m',
            segmentCoverageRatio: 0.625,
            segmentCoverageLabel: '63%',
            durationCoverageRatio: 0.625,
            durationCoverageLabel: '63%',
            topIdentifiedSpeakers: [
              {
                speakerId: 'sp-alice',
                label: 'Alice',
                durationSeconds: 200,
                durationDisplay: '3m',
                segmentCount: 3,
                segmentCountDisplay: '3',
                itemCount: 2,
                itemCountDisplay: '2',
              },
            ],
            topIdentifiedSpeakerRows: [
              {
                speakerId: 'sp-alice',
                label: 'Alice',
                durationSeconds: 200,
                durationDisplay: '3m',
                segmentCount: 3,
                segmentCountDisplay: '3',
                itemCount: 2,
                itemCountDisplay: '2',
              },
            ],
            topIdentifiedSpeakerMaxValue: 200,
            isDeepLoaded: true,
          }
        : null,
    },
    llmUsage: {
      startedAt: callCount > 0 ? '2026-12-01T00:00:00Z' : undefined,
      lastUpdatedAt: callCount > 0 ? '2026-12-29T10:00:00Z' : undefined,
      trackingSinceDisplay: callCount > 0 ? '2026-12-01' : undefined,
      lastUpdatedDisplay: callCount > 0 ? '2026-12-29' : undefined,
      totals: makeBucket(callCount, withUsage, withUsage * 300, withUsage * 100),
      byProvider:
        callCount > 0
          ? [
              {
                key: 'open_ai',
                label: 'open_ai',
                stats: makeBucket(callCount, withUsage, withUsage * 300, withUsage * 100),
                value: withUsage * 400 || callCount,
                valueDisplay: String(withUsage * 400 || callCount),
              },
            ]
          : [],
      byProviderTopRows:
        callCount > 0
          ? [
              {
                key: 'open_ai',
                label: 'open_ai',
                stats: makeBucket(callCount, withUsage, withUsage * 300, withUsage * 100),
                value: withUsage * 400 || callCount,
                valueDisplay: String(withUsage * 400 || callCount),
              },
            ]
          : [],
      byProviderMaxValue: withUsage * 400 || callCount,
      byCategory:
        callCount > 0
          ? [
              {
                key: 'summary',
                label: 'summary',
                stats: makeBucket(callCount, withUsage, withUsage * 300, withUsage * 100),
                value: withUsage * 400 || callCount,
                valueDisplay: String(withUsage * 400 || callCount),
              },
            ]
          : [],
      byCategoryTopRows:
        callCount > 0
          ? [
              {
                key: 'summary',
                label: 'summary',
                stats: makeBucket(callCount, withUsage, withUsage * 300, withUsage * 100),
                value: withUsage * 400 || callCount,
                valueDisplay: String(withUsage * 400 || callCount),
              },
            ]
          : [],
      byCategoryMaxValue: withUsage * 400 || callCount,
      recentDaily:
        callCount > 0
          ? [
              {
                date: '2026-12-29',
                dateLabel: '12-29',
                ...makeBucket(callCount, withUsage, withUsage * 300, withUsage * 100),
              },
            ]
          : [],
    },
    generatedAt: '2026-12-29T16:00:00.000Z',
    insights: {
      timeRange: range,
      projectScope: scope,
      granularity: range === 'all' ? 'month' : range === '90d' ? 'week' : 'day',
      rangeStartDate: range === 'all' ? undefined : '2026-12-01',
      rangeEndDate: '2026-12-30',
      activeProjectCount: itemCount > 0 ? 1 : 0,
      rangeTotalItemCount: Math.max(itemCount, 4),
      rangeTotalDurationSeconds: Math.max(itemCount, 4) * 120,
      projectBreakdown: [
        {
          projectId: 'proj-meetings',
          isInbox: false,
          name: 'Weekly Sync',
          itemCount: 3,
          durationSeconds: 360,
          itemShareRatio: 0.75,
          durationShareRatio: 0.75,
        },
        {
          isInbox: true,
          name: 'Inbox',
          itemCount: 1,
          durationSeconds: 120,
          itemShareRatio: 0.25,
          durationShareRatio: 0.25,
        },
      ],
      extendedTokens: {
        cachedInputTokens: options.cachedInputTokens ?? 240,
        cacheCreationInputTokens: 30,
        reasoningTokens: options.reasoningTokens ?? 80,
        avgTokensPerCall: withUsage > 0 ? 400 : 0,
      },
      totalHistoryItemCount,
      totalLlmCallCount,
    },
  };
}

describe('DashboardModal', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('uses the standard PanelModal badge and title template and loads progressively', async () => {
    let resolveDeep!: (value: DashboardSnapshot) => void;
    vi.mocked(dashboardService.getFastSnapshot).mockResolvedValue(makeSnapshot({ deep: false }));
    vi.mocked(dashboardService.getDeepSnapshot).mockReturnValue(
      new Promise((resolve) => {
        resolveDeep = resolve;
      })
    );

    render(
      <DashboardModal
        isOpen
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    const badge = document.querySelector('.panel-modal-badge');
    expect(badge?.textContent).toContain('Statistics');
    expect(document.getElementById('dashboard-modal-title')?.textContent).toBe('All Projects');

    await waitFor(() => {
      screen.getByTestId('dashboard-hero-strip');
      screen.getByTestId('dashboard-partial');
    });

    resolveDeep(makeSnapshot({ deep: true }));

    await waitFor(() => {
      expect(screen.queryByTestId('dashboard-partial')).toBeNull();
    });

    fireEvent.click(screen.getByRole('tab', { name: 'Speakers' }));
    await waitFor(() => {
      screen.getByText('Alice');
    });
  });

  it('switches time range, caches results, and refreshes on demand', async () => {
    vi.mocked(dashboardService.getFastSnapshot).mockImplementation(async (range, scope) =>
      makeSnapshot({ range, scope, deep: false })
    );
    vi.mocked(dashboardService.getDeepSnapshot).mockImplementation(async (range, scope) =>
      makeSnapshot({ range, scope, deep: true })
    );

    render(
      <DashboardModal
        isOpen
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    await waitFor(() => {
      expect(dashboardService.getDeepSnapshot).toHaveBeenCalledWith('30d', { kind: 'all' });
    });

    fireEvent.click(screen.getByRole('tab', { name: '7d' }));
    await waitFor(() => {
      expect(dashboardService.getDeepSnapshot).toHaveBeenCalledWith('7d', { kind: 'all' });
    });

    fireEvent.click(screen.getByRole('tab', { name: '30d' }));
    await waitFor(() => {
      expect(dashboardService.getFastSnapshot).toHaveBeenCalledTimes(2);
    });

    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    await waitFor(() => {
      expect(dashboardService.getFastSnapshot).toHaveBeenCalledTimes(3);
    });
  });

  it('filters dashboard in place when clicking project rows and supports opening in Projects', async () => {
    const onNavigateToScope = vi.fn();
    vi.mocked(dashboardService.getFastSnapshot).mockImplementation(async (range, scope) =>
      makeSnapshot({ range, scope, deep: false })
    );
    vi.mocked(dashboardService.getDeepSnapshot).mockImplementation(async (range, scope) =>
      makeSnapshot({ range, scope, deep: true })
    );

    render(
      <DashboardModal
        isOpen
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={onNavigateToScope}
        onOpenLlmSettings={vi.fn()}
      />
    );

    await waitFor(() => {
      screen.getByTestId('dashboard-project-row-proj-meetings');
    });

    fireEvent.click(screen.getByTestId('dashboard-project-row-proj-meetings'));
    await waitFor(() => {
      expect(dashboardService.getFastSnapshot).toHaveBeenCalledWith('30d', {
        kind: 'project',
        projectId: 'proj-meetings',
      });
      expect(document.getElementById('dashboard-modal-title')?.textContent).toBe('Weekly Sync');
    });

    screen.getByTestId('dashboard-scope-share-split');
    fireEvent.click(screen.getByTestId('dashboard-open-in-projects-btn'));
    expect(onNavigateToScope).toHaveBeenCalledWith('proj-meetings');

    // Project-scoped legacy attribution note appears when scoped to a project
    fireEvent.click(screen.getByRole('tab', { name: 'LLM Usage' }));
    await waitFor(() => {
      screen.getByTestId('dashboard-llm-scope-note');
    });
  });

  it('switches project scope via the header dropdown and normalizes trash initialScope to all', async () => {
    vi.mocked(dashboardService.getFastSnapshot).mockImplementation(async (range, scope) =>
      makeSnapshot({ range, scope, deep: false })
    );
    vi.mocked(dashboardService.getDeepSnapshot).mockImplementation(async (range, scope) =>
      makeSnapshot({ range, scope, deep: true })
    );

    render(
      <DashboardModal
        isOpen
        initialScope="trash"
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    await waitFor(() => {
      expect(dashboardService.getFastSnapshot).toHaveBeenCalledWith('30d', { kind: 'all' });
    });

    fireEvent.click(screen.getByRole('button', { name: 'Select project scope' }));
    fireEvent.click(screen.getByRole('option', { name: 'Inbox' }));

    await waitFor(() => {
      expect(dashboardService.getFastSnapshot).toHaveBeenCalledWith('30d', { kind: 'inbox' });
      expect(document.getElementById('dashboard-modal-title')?.textContent).toBe('Inbox');
    });
  });

  it('renders localized LLM labels, provider logos, cached/reasoning tokens, and settings CTA', async () => {
    const onOpenLlmSettings = vi.fn();
    vi.mocked(dashboardService.getFastSnapshot).mockResolvedValue(
      makeSnapshot({ deep: false, callsWithoutUsage: 1 })
    );
    vi.mocked(dashboardService.getDeepSnapshot).mockResolvedValue(
      makeSnapshot({
        deep: true,
        callsWithoutUsage: 1,
        cachedInputTokens: 240,
        reasoningTokens: 80,
      })
    );

    render(
      <DashboardModal
        isOpen
        initialTab="llm"
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={onOpenLlmSettings}
      />
    );

    await waitFor(() => {
      screen.getByTestId('dashboard-token-composition');
    });

    screen.getByTestId('provider-logo-open_ai');
    screen.getByText('OpenAI');
    screen.getByText('Summary');
    expect(screen.getByTestId('dashboard-cached-input-tokens').textContent).toBe('240');
    expect(screen.getByTestId('dashboard-reasoning-tokens').textContent).toBe('80');

    fireEvent.click(screen.getByRole('button', { name: 'Open LLM Settings' }));
    expect(onOpenLlmSettings).toHaveBeenCalledTimes(1);
  });

  it('distinguishes empty range from global empty state', async () => {
    vi.mocked(dashboardService.getFastSnapshot).mockResolvedValue(
      makeSnapshot({
        range: '30d',
        deep: false,
        itemCount: 0,
        callCount: 0,
        totalHistoryItemCount: 5,
        totalLlmCallCount: 2,
      })
    );

    render(
      <DashboardModal
        isOpen
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    await waitFor(() => {
      screen.getByTestId('dashboard-range-empty');
    });

    fireEvent.click(screen.getByRole('button', { name: 'Switch to All Time' }));
    await waitFor(() => {
      expect(dashboardService.getFastSnapshot).toHaveBeenCalledWith('all', { kind: 'all' });
    });
  });

  it('renders global empty state when there is no history or usage anywhere', async () => {
    vi.mocked(dashboardService.getFastSnapshot).mockResolvedValue(
      makeSnapshot({
        deep: false,
        itemCount: 0,
        callCount: 0,
        totalHistoryItemCount: 0,
        totalLlmCallCount: 0,
      })
    );

    render(
      <DashboardModal
        isOpen
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    await waitFor(() => {
      screen.getByTestId('dashboard-empty');
    });
  });

  it('shows loading state on initial open and on retry after a fast error', async () => {
    let resolveFirst!: (value: DashboardSnapshot) => void;
    let rejectFirst!: (reason?: unknown) => void;
    vi.mocked(dashboardService.getFastSnapshot).mockReturnValueOnce(
      new Promise((resolve, reject) => {
        resolveFirst = resolve;
        rejectFirst = reject;
      })
    );

    render(
      <DashboardModal
        isOpen
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    // Must show loading spinner, not flash the error box during initial forced load
    screen.getByTestId('dashboard-loading');
    expect(screen.queryByTestId('dashboard-error')).toBeNull();

    rejectFirst(new Error('network down'));
    await waitFor(() => {
      screen.getByTestId('dashboard-error');
    });

    vi.mocked(dashboardService.getFastSnapshot).mockReturnValueOnce(
      new Promise((resolve) => {
        resolveFirst = resolve;
      })
    );
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    screen.getByTestId('dashboard-loading');
    expect(screen.queryByTestId('dashboard-error')).toBeNull();

    resolveFirst(makeSnapshot({ deep: false, itemCount: 0, callCount: 0 }));
    await waitFor(() => {
      screen.getByTestId('dashboard-empty');
    });
  });

  it('cancels an in-flight deep scan when switching back to a cached range', async () => {
    let resolveSevenDayDeep!: (value: DashboardSnapshot) => void;
    const thirtyDaySnapshot = makeSnapshot({ range: '30d', deep: true, itemCount: 4 });
    const sevenDayFast = makeSnapshot({ range: '7d', deep: false, itemCount: 1 });
    const sevenDayDeep = makeSnapshot({ range: '7d', deep: true, itemCount: 99 });

    vi.mocked(dashboardService.getFastSnapshot).mockImplementation(async (range, scope) =>
      range === '7d' ? sevenDayFast : makeSnapshot({ range, scope, deep: false, itemCount: 4 })
    );
    vi.mocked(dashboardService.getDeepSnapshot).mockImplementation((range) => {
      if (range === '7d') {
        return new Promise((resolve) => {
          resolveSevenDayDeep = resolve;
        });
      }
      return Promise.resolve(thirtyDaySnapshot);
    });

    render(
      <DashboardModal
        isOpen
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    await waitFor(() => {
      expect(dashboardService.getDeepSnapshot).toHaveBeenCalledWith('30d', { kind: 'all' });
    });

    fireEvent.click(screen.getByRole('tab', { name: '7d' }));
    await waitFor(() => {
      screen.getByTestId('dashboard-partial');
    });

    // Switch back to cached 30d while 7d deep scan is still in flight
    fireEvent.click(screen.getByRole('tab', { name: '30d' }));
    await waitFor(() => {
      expect(screen.queryByTestId('dashboard-partial')).toBeNull();
      expect(screen.getByTestId('dashboard-hero-strip').textContent).toContain('4');
    });

    // Stale 7d deep snapshot must not overwrite displayed 30d data
    resolveSevenDayDeep(sevenDayDeep);
    await waitFor(() => {
      expect(screen.getByTestId('dashboard-hero-strip').textContent).not.toContain('99');
    });
  });

  it('keeps data with a warning banner when refresh fails and clears stale data when scope switch fails', async () => {
    vi.mocked(dashboardService.getFastSnapshot)
      .mockResolvedValueOnce(makeSnapshot({ deep: false, itemCount: 4 }))
      .mockRejectedValueOnce(new Error('refresh failed'))
      .mockRejectedValueOnce(new Error('scope failed'));
    vi.mocked(dashboardService.getDeepSnapshot).mockResolvedValue(
      makeSnapshot({ deep: true, itemCount: 4 })
    );

    render(
      <DashboardModal
        isOpen
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    await waitFor(() => {
      expect(dashboardService.getDeepSnapshot).toHaveBeenCalledTimes(1);
    });

    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    await waitFor(() => {
      expect(screen.getByTestId('dashboard-refresh-error').textContent).toContain('refresh failed');
    });
    screen.getByTestId('dashboard-hero-strip');

    fireEvent.click(screen.getByRole('tab', { name: '7d' }));
    await waitFor(() => {
      expect(screen.getByTestId('dashboard-error').textContent).toContain('scope failed');
    });
  });

  it('offers an All Projects action on empty scoped views in All Time range', async () => {
    vi.mocked(dashboardService.getFastSnapshot).mockImplementation(async (range, scope) =>
      makeSnapshot({
        range,
        scope,
        deep: false,
        itemCount: scope?.kind === 'all' ? 4 : 0,
        callCount: scope?.kind === 'all' ? 2 : 0,
        totalHistoryItemCount: 4,
        totalLlmCallCount: 2,
      })
    );
    vi.mocked(dashboardService.getDeepSnapshot).mockImplementation(async (range, scope) =>
      makeSnapshot({ range, scope, deep: true, itemCount: 4, callCount: 2 })
    );

    render(
      <DashboardModal
        isOpen
        initialScope="proj-meetings"
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    await waitFor(() => {
      screen.getByTestId('dashboard-range-empty');
    });

    fireEvent.click(screen.getByRole('button', { name: 'Switch to All Time' }));
    await waitFor(() => {
      expect(dashboardService.getFastSnapshot).toHaveBeenCalledWith('all', {
        kind: 'project',
        projectId: 'proj-meetings',
      });
    });
    await waitFor(() => {
      screen.getByText(
        'No records in this scope yet. Switch back to All Projects to view other items.'
      );
    });

    fireEvent.click(screen.getByRole('button', { name: 'All Projects' }));
    await waitFor(() => {
      expect(dashboardService.getFastSnapshot).toHaveBeenCalledWith('all', { kind: 'all' });
    });
  });

  it('renders deleted/unknown project breakdown rows without projectId as non-interactive', async () => {
    const snap = makeSnapshot({ deep: true });
    if (snap.insights) {
      snap.insights.projectBreakdown = [
        {
          isInbox: false,
          name: 'Orphaned Project',
          itemCount: 2,
          durationSeconds: 120,
          itemShareRatio: 0.5,
          durationShareRatio: 0.5,
        },
      ];
    }
    vi.mocked(dashboardService.getFastSnapshot).mockResolvedValue(snap);
    vi.mocked(dashboardService.getDeepSnapshot).mockResolvedValue(snap);

    render(
      <DashboardModal
        isOpen
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    await waitFor(() => {
      const row = screen.getByTestId('dashboard-project-row-unknown-0');
      expect(row.tagName).toBe('DIV');
    });
  });

  it('avoids rounding 59.6s to 60s and 0.2s to 0s in formatDashboardDuration and localizes compact mode', () => {
    const enT = (_key: string, options?: Record<string, unknown>) =>
      String(options?.defaultValue ?? '');
    const jaT = (key: string, options?: Record<string, unknown>) => {
      if (key === 'settings.dashboard.duration_hours_only') {
        return `${options?.hours}時間`;
      }
      if (key === 'settings.dashboard.duration_hours') {
        return `${options?.hours}時間 ${options?.minutes}分`;
      }
      if (key === 'settings.dashboard.duration_minutes') {
        return `${options?.minutes}分`;
      }
      return String(options?.defaultValue ?? '');
    };
    expect(formatDashboardDuration(59.6, enT)).toBe('1m');
    expect(formatDashboardDuration(0.2, enT)).toBe('0m');
    expect(formatDashboardDuration(45, enT)).toBe('45s');
    expect(formatDashboardDuration(7200, jaT, { compact: true })).toBe('2時間');
    expect(formatDashboardDuration(5400, jaT, { compact: true })).toBe('1時間 30分');
    expect(formatDashboardDuration(900, jaT, { compact: true })).toBe('15分');
  });

  it('uses singular and plural labels for active project count and expands >6 LLM rows', async () => {
    const snap = makeSnapshot({ deep: true });
    if (snap.insights) {
      snap.insights.activeProjectCount = 1;
    }
    const makeRows = (prefix: string, count: number) =>
      Array.from({ length: count }, (_, idx) => ({
        key: `${prefix}_${idx}`,
        label: `${prefix}_${idx}`,
        stats: makeBucket(1, 1, 10, 5),
        value: 15,
        valueDisplay: '15',
      }));
    const providers = makeRows('provider', 8);
    const categories = makeRows('category', 7);
    snap.llmUsage.byProvider = providers;
    snap.llmUsage.byProviderTopRows = providers.slice(0, 6);
    snap.llmUsage.byCategory = categories;
    snap.llmUsage.byCategoryTopRows = categories.slice(0, 6);

    vi.mocked(dashboardService.getFastSnapshot).mockResolvedValue(snap);
    vi.mocked(dashboardService.getDeepSnapshot).mockResolvedValue(snap);

    render(
      <DashboardModal
        isOpen
        initialTab="llm"
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    await waitFor(() => {
      screen.getByText('1 active project');
    });

    const providerList = screen.getByTestId('dashboard-provider-breakdown');
    expect(providerList.querySelectorAll('.dashboard-ranked-row')).toHaveLength(6);
    fireEvent.click(screen.getByTestId('dashboard-expand-providers'));
    expect(providerList.querySelectorAll('.dashboard-ranked-row')).toHaveLength(8);
    fireEvent.click(screen.getByTestId('dashboard-expand-providers'));
    expect(providerList.querySelectorAll('.dashboard-ranked-row')).toHaveLength(6);

    const categoryList = screen.getByTestId('dashboard-category-breakdown');
    expect(categoryList.querySelectorAll('.dashboard-ranked-row')).toHaveLength(6);
    fireEvent.click(screen.getByTestId('dashboard-expand-categories'));
    expect(categoryList.querySelectorAll('.dashboard-ranked-row')).toHaveLength(7);
  });

  it('formats plural active project counts using formattedCount and real locale templates', async () => {
    const snap = makeSnapshot({ deep: true });
    if (snap.insights) {
      snap.insights.activeProjectCount = 1234;
    }
    vi.mocked(dashboardService.getFastSnapshot).mockResolvedValue(snap);
    vi.mocked(dashboardService.getDeepSnapshot).mockResolvedValue(snap);

    render(
      <DashboardModal
        isOpen
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    await waitFor(() => {
      screen.getByText('1,234 active projects');
    });
    expect(enLocale.settings.dashboard.hero_projects_sub_one).toBe(
      '{{formattedCount}} active project'
    );
    expect(enLocale.settings.dashboard.hero_projects_sub_other).toBe(
      '{{formattedCount}} active projects'
    );
  });

  it('rounds exposed corners of stacked token bars and guards invalid SVG geometry', () => {
    expect(getStackedSegmentRadii('prompt', 100, 0)).toEqual([6, 6, 2, 2]);
    expect(getStackedSegmentRadii('completion', 0, 50)).toEqual([6, 6, 2, 2]);
    expect(getStackedSegmentRadii('prompt', 100, 50)).toEqual([0, 0, 2, 2]);
    expect(getStackedSegmentRadii('completion', 100, 50)).toEqual([6, 6, 0, 0]);

    const payload = {
      key: '2026-07-10',
      axisLabel: 'Jul 10',
      tooltipLabel: 'Jul 10',
      promptTokens: 100,
      completionTokens: 0,
      promptDisplay: '100',
      completionDisplay: '0',
      totalDisplay: '100',
    };
    const { container, rerender } = render(
      <svg>
        {renderStackedSegmentShape('prompt', {
          x: 10,
          y: 20,
          width: 24,
          height: 80,
          fill: '#b78137',
          payload,
        })}
      </svg>
    );
    const path = container.querySelector('path');
    expect(path).not.toBeNull();
    expect(path?.getAttribute('data-radii')).toBe('6,6,2,2');
    expect(path?.getAttribute('d')).not.toMatch(/NaN|null|Infinity/);

    for (const badProps of [
      { x: null, y: 20, width: 24, height: 80 },
      { x: 10, y: Number.NaN, width: 24, height: 80 },
      { x: Number.POSITIVE_INFINITY, y: 20, width: 24, height: 80 },
      { x: 10, y: 20, width: 24, height: 0 },
    ]) {
      rerender(<svg>{renderStackedSegmentShape('prompt', { ...badProps, payload })}</svg>);
      expect(container.querySelector('path')).toBeNull();
    }
  });

  it('shows empty and unavailable states on Speakers tab instead of infinite shimmer', async () => {
    vi.mocked(dashboardService.getFastSnapshot).mockResolvedValue(
      makeSnapshot({ deep: false, itemCount: 0, callCount: 2 })
    );

    const { unmount } = render(
      <DashboardModal
        isOpen
        initialTab="speakers"
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    await waitFor(() => {
      screen.getByTestId('dashboard-speakers-empty');
    });
    expect(document.querySelector('.dashboard-shimmer-stack')).toBeNull();
    expect(dashboardService.getDeepSnapshot).not.toHaveBeenCalled();
    unmount();

    vi.clearAllMocks();
    vi.mocked(dashboardService.getFastSnapshot).mockResolvedValue(
      makeSnapshot({ deep: false, itemCount: 2, callCount: 1 })
    );
    vi.mocked(dashboardService.getDeepSnapshot).mockRejectedValue(new Error('deep boom'));

    render(
      <DashboardModal
        isOpen
        initialTab="speakers"
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    await waitFor(() => {
      screen.getByTestId('dashboard-speaker-error');
      screen.getByTestId('dashboard-speakers-unavailable');
    });
    expect(document.querySelector('.dashboard-shimmer-stack')).toBeNull();
  });

  it('scales LLM breakdown bars by the active token basis instead of max(tokens, calls)', async () => {
    const snap = makeSnapshot({ deep: true, itemCount: 1, callCount: 501 });
    snap.llmUsage.totals = makeBucket(501, 1, 80, 20);
    const providers = [
      {
        key: 'open_ai',
        label: 'open_ai',
        stats: makeBucket(1, 1, 80, 20),
        value: 100,
        valueDisplay: '100',
      },
      {
        key: 'google_translate_free',
        label: 'google_translate_free',
        stats: makeBucket(500, 0, 0, 0),
        value: 500,
        valueDisplay: '500',
      },
    ];
    snap.llmUsage.byProvider = providers;
    snap.llmUsage.byProviderTopRows = providers;
    snap.llmUsage.byProviderMaxValue = 500;
    snap.llmUsage.byCategory = [
      {
        key: 'summary',
        label: 'summary',
        stats: makeBucket(1, 1, 80, 20),
        value: 100,
        valueDisplay: '100',
      },
      {
        key: 'translation',
        label: 'translation',
        stats: makeBucket(500, 0, 0, 0),
        value: 500,
        valueDisplay: '500',
      },
    ];
    snap.llmUsage.byCategoryTopRows = snap.llmUsage.byCategory;
    snap.llmUsage.byCategoryMaxValue = 500;

    vi.mocked(dashboardService.getFastSnapshot).mockResolvedValue(snap);
    vi.mocked(dashboardService.getDeepSnapshot).mockResolvedValue(snap);

    render(
      <DashboardModal
        isOpen
        initialTab="llm"
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    await waitFor(() => {
      screen.getByTestId('dashboard-provider-breakdown');
    });

    const providerFills = Array.from(
      screen
        .getByTestId('dashboard-provider-breakdown')
        .querySelectorAll('.dashboard-progress-fill')
    ).map((el) => (el as HTMLElement).style.width);
    expect(providerFills).toEqual(['100%', '0%']);

    const categoryFills = Array.from(
      screen
        .getByTestId('dashboard-category-breakdown')
        .querySelectorAll('.dashboard-progress-fill')
    ).map((el) => (el as HTMLElement).style.width);
    expect(categoryFills).toEqual(['100%', '0%']);
  });

  it('clears stale snapshot and shows loading state during uncached range switches', async () => {
    let resolveSevenDayFast!: (value: DashboardSnapshot) => void;
    vi.mocked(dashboardService.getFastSnapshot)
      .mockResolvedValueOnce(makeSnapshot({ range: '30d', deep: false, itemCount: 4 }))
      .mockReturnValueOnce(
        new Promise((resolve) => {
          resolveSevenDayFast = resolve;
        })
      );
    vi.mocked(dashboardService.getDeepSnapshot)
      .mockResolvedValueOnce(makeSnapshot({ range: '30d', deep: true, itemCount: 4 }))
      .mockResolvedValueOnce(makeSnapshot({ range: '7d', deep: true, itemCount: 9 }));

    render(
      <DashboardModal
        isOpen
        projects={MOCK_PROJECTS}
        onClose={vi.fn()}
        onNavigateToScope={vi.fn()}
        onOpenLlmSettings={vi.fn()}
      />
    );

    await waitFor(() => {
      expect(dashboardService.getDeepSnapshot).toHaveBeenCalledTimes(1);
    });

    fireEvent.click(screen.getByRole('tab', { name: '7d' }));
    await waitFor(() => {
      screen.getByTestId('dashboard-loading');
    });
    expect(screen.queryByTestId('dashboard-hero-strip')).toBeNull();

    resolveSevenDayFast(makeSnapshot({ range: '7d', deep: false, itemCount: 9 }));
    await waitFor(() => {
      expect(screen.getByTestId('dashboard-hero-strip').textContent).toContain('9');
    });
  });

  it('formats sub-1% non-zero ratios as <1% even when digits is 0', () => {
    expect(formatDashboardPercent(0, 0)).toBe('0%');
    expect(formatDashboardPercent(0.004, 0)).toBe('<1%');
    expect(formatDashboardPercent(0.014, 0)).toBe('1%');
    expect(formatDashboardPercent(0.004, 1)).toBe('<1%');
  });
});
