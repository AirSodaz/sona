import {
  Check,
  Copy,
  Download,
  FileJson,
  FolderOpen,
  Loader2,
  RefreshCw,
  Stethoscope,
} from 'lucide-react';
import type React from 'react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { requestMicrophonePermission } from '../services/audioDeviceService';
import { getActionBusyKey, isActionableIssueStatus } from '../services/diagnostics/helpers';
import {
  formatDiagnosticsJson,
  formatDiagnosticsMarkdown,
} from '../services/diagnostics/reportExporter';
import { diagnosticsService } from '../services/diagnosticsService';
import { openLogFolder } from '../services/tauri/app';
import { saveDialog } from '../services/tauri/platform/dialog';
import { writeTextFile } from '../services/tauri/platform/fs';
import { voiceTypingService } from '../services/voiceTypingService';
import type {
  DiagnosticAction,
  DiagnosticStatus,
  DiagnosticsHealthSummary,
  DiagnosticsSnapshot,
} from '../types/diagnostics';
import type { SettingsTab } from '../types/settings';
import type { ToolId } from '../types/tools';
import { getAppBuildInfo } from '../utils/channel';
import { normalizeError } from '../utils/errorUtils';
import {
  type DiagnosticsFilterMode,
  DiagnosticsHealthBanner,
} from './diagnostics/DiagnosticsHealthBanner';
import { DiagnosticsMetricsSection } from './diagnostics/DiagnosticsMetricsSection';
import { DiagnosticsScenarioGrid } from './diagnostics/DiagnosticsScenarioGrid';
import { DiagnosticsSectionCard } from './diagnostics/DiagnosticsSectionCard';
import { PanelModal } from './PanelModal';
import { Button } from './ui/Button';
import { SplitButton } from './ui/SplitButton';
import './DiagnosticsModal.css';

interface DiagnosticsModalProps {
  isOpen: boolean;
  onClose: () => void;
  onOpenSettingsTab: (tab: SettingsTab) => void;
  onOpenTool?: (toolId: ToolId) => void;
  onRunFirstRunSetup: () => void;
  origin?: 'settings' | 'standalone';
  onBack?: () => void;
  scanTrigger?: number;
}

function formatScannedAt(
  scannedAt: string,
  t: (key: string, options?: Record<string, unknown>) => string
): string {
  if (!scannedAt) {
    return t('settings.diagnostics.scanned_unknown', {
      defaultValue: 'Scan time unavailable',
    });
  }

  return new Date(scannedAt).toLocaleString();
}

function resolveFallbackHealthSummary(
  snapshot: DiagnosticsSnapshot,
  t: (key: string, options?: Record<string, unknown>) => string
): DiagnosticsHealthSummary {
  if (snapshot.healthSummary) {
    return snapshot.healthSummary;
  }

  const allChecks = snapshot.sections.flatMap((section) => section.checks);
  const readyCount = allChecks.filter((item) => item.status === 'ready').length;
  const warningCount = allChecks.filter((item) => item.status === 'warning').length;
  const issueCount = allChecks.filter(
    (item) => item.status === 'failed' || item.status === 'missing'
  ).length;
  const infoCount = allChecks.filter((item) => item.status === 'info').length;
  const overallStatus: DiagnosticStatus =
    issueCount > 0
      ? 'failed'
      : warningCount > 0
        ? 'warning'
        : allChecks.some((item) => item.status === 'ready')
          ? 'ready'
          : 'info';

  return {
    overallStatus,
    readyCount,
    warningCount,
    issueCount,
    infoCount,
    totalCount: allChecks.length,
    headline:
      issueCount > 0
        ? t('settings.diagnostics.health_blocked', {
            count: issueCount,
            defaultValue: `${issueCount} blocking issue(s) need attention`,
          })
        : warningCount > 0
          ? t('settings.diagnostics.health_warnings', {
              count: warningCount,
              defaultValue: `${warningCount} warning(s) detected`,
            })
          : t('settings.diagnostics.health_ready', {
              defaultValue: 'All local diagnostics checks passed',
            }),
    summary: t('settings.diagnostics.health_ready_desc', {
      defaultValue:
        'Models, input devices, hardware acceleration, and runtime dependencies are ready.',
    }),
  };
}

export function DiagnosticsModal({
  isOpen,
  onClose,
  onOpenSettingsTab,
  onOpenTool,
  onRunFirstRunSetup,
  origin = 'standalone',
  onBack,
  scanTrigger = 0,
}: DiagnosticsModalProps): React.JSX.Element | null {
  const { t } = useTranslation();
  const [snapshot, setSnapshot] = useState<DiagnosticsSnapshot | null>(null);
  const [isLoading, setIsLoading] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [filterMode, setFilterMode] = useState<DiagnosticsFilterMode>('all');
  const [highlightedSectionId, setHighlightedSectionId] = useState<string | null>(null);
  const [reportFeedback, setReportFeedback] = useState<'copied' | 'exported' | null>(null);
  const feedbackTimerRef = useRef<number | null>(null);
  const highlightTimerRef = useRef<number | null>(null);
  const scanRequestIdRef = useRef(0);
  const isMountedRef = useRef(true);
  const tRef = useRef(t);
  tRef.current = t;

  const getStatusLabel = useCallback(
    (status: DiagnosticStatus): string =>
      t(`settings.diagnostics.status_${status}`, {
        defaultValue: status,
      }),
    [t]
  );

  const showReportFeedback = useCallback((kind: 'copied' | 'exported') => {
    setReportFeedback(kind);
    if (feedbackTimerRef.current !== null) {
      window.clearTimeout(feedbackTimerRef.current);
    }
    feedbackTimerRef.current = window.setTimeout(() => {
      setReportFeedback(null);
    }, 2200);
  }, []);

  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
      scanRequestIdRef.current += 1;
      if (feedbackTimerRef.current !== null) {
        window.clearTimeout(feedbackTimerRef.current);
      }
      if (highlightTimerRef.current !== null) {
        window.clearTimeout(highlightTimerRef.current);
      }
    };
  }, []);

  const loadSnapshot = useCallback(async () => {
    const requestId = ++scanRequestIdRef.current;
    setIsLoading(true);
    setLoadError(null);
    try {
      const nextSnapshot = await diagnosticsService.collectSnapshot(tRef.current);
      if (!isMountedRef.current || requestId !== scanRequestIdRef.current) {
        return;
      }
      setSnapshot(nextSnapshot);
    } catch (error) {
      if (!isMountedRef.current || requestId !== scanRequestIdRef.current) {
        return;
      }
      setLoadError(normalizeError(error).message);
    } finally {
      if (isMountedRef.current && requestId === scanRequestIdRef.current) {
        setIsLoading(false);
      }
    }
  }, []);

  useEffect(() => {
    if (!isOpen) {
      scanRequestIdRef.current += 1;
      return;
    }

    const triggerVersion = scanTrigger;
    queueMicrotask(() => {
      void triggerVersion;
      if (!isMountedRef.current) {
        return;
      }
      void loadSnapshot();
    });
  }, [isOpen, loadSnapshot, scanTrigger]);

  const normalizedSnapshot = useMemo(() => {
    if (!snapshot) {
      return null;
    }

    const healthSummary = resolveFallbackHealthSummary(snapshot, t);
    const pinnedIssues =
      snapshot.pinnedIssues ??
      snapshot.sections.flatMap((section) =>
        section.checks.filter((item) => isActionableIssueStatus(item.status))
      );
    const metricCards = snapshot.metricCards ?? [];

    return {
      ...snapshot,
      healthSummary,
      pinnedIssues,
      metricCards,
    };
  }, [snapshot, t]);

  const filteredSections = useMemo(() => {
    if (!normalizedSnapshot) {
      return [];
    }

    if (filterMode === 'all') {
      return normalizedSnapshot.sections;
    }

    return normalizedSnapshot.sections
      .map((section) => ({
        ...section,
        checks: section.checks.filter((item) => isActionableIssueStatus(item.status)),
      }))
      .filter((section) => section.checks.length > 0);
  }, [filterMode, normalizedSnapshot]);

  const handleAction = async (action: DiagnosticAction) => {
    setBusyAction(getActionBusyKey(action));
    try {
      switch (action.kind) {
        case 'open_settings':
          onOpenSettingsTab(action.settingsTab);
          return;
        case 'open_tool':
          if (onOpenTool) {
            onOpenTool(action.toolId);
          } else {
            onOpenSettingsTab(action.toolId === 'voice_typing' ? 'subtitle' : 'general');
          }
          return;
        case 'run_first_run_setup':
          onRunFirstRunSetup();
          return;
        case 'open_log_folder':
          await openLogFolder();
          break;
        case 'request_microphone_permission':
          await requestMicrophonePermission();
          break;
        case 'retry_voice_typing_warmup':
          await voiceTypingService.retryWarmup();
          break;
        default:
          break;
      }

      await loadSnapshot();
    } catch (error) {
      setLoadError(normalizeError(error).message);
    } finally {
      setBusyAction(null);
    }
  };

  const handleSelectScenario = (sectionId?: string) => {
    if (!sectionId) {
      return;
    }

    setFilterMode('all');
    setHighlightedSectionId(sectionId);
    if (highlightTimerRef.current !== null) {
      window.clearTimeout(highlightTimerRef.current);
    }
    highlightTimerRef.current = window.setTimeout(() => {
      setHighlightedSectionId(null);
    }, 1800);

    requestAnimationFrame(() => {
      const target = document.getElementById(`diagnostics-section-${sectionId}`);
      target?.scrollIntoView?.({ behavior: 'smooth', block: 'start' });
    });
  };

  const getAppReportInfo = () => {
    const buildInfo = getAppBuildInfo();
    return {
      version: buildInfo.displayVersion,
      channel: buildInfo.channel,
    };
  };

  const handleCopyMarkdownReport = async () => {
    if (!normalizedSnapshot) {
      return;
    }
    try {
      const markdown = formatDiagnosticsMarkdown(normalizedSnapshot, getAppReportInfo());
      await navigator.clipboard.writeText(markdown);
      showReportFeedback('copied');
    } catch (error) {
      setLoadError(normalizeError(error).message);
    }
  };

  const handleCopyJsonReport = async () => {
    if (!normalizedSnapshot) {
      return;
    }
    try {
      const json = formatDiagnosticsJson(normalizedSnapshot, getAppReportInfo());
      await navigator.clipboard.writeText(json);
      showReportFeedback('copied');
    } catch (error) {
      setLoadError(normalizeError(error).message);
    }
  };

  const handleExportJsonReport = async () => {
    if (!normalizedSnapshot) {
      return;
    }
    try {
      const json = formatDiagnosticsJson(normalizedSnapshot, getAppReportInfo());
      const defaultName = `sona-diagnostics-${new Date().toISOString().slice(0, 10)}.json`;
      const path = await saveDialog({
        defaultPath: defaultName,
        filters: [{ name: 'JSON', extensions: ['json'] }],
      });
      if (!path) {
        return;
      }
      await writeTextFile(path, json);
      showReportFeedback('exported');
    } catch (error) {
      setLoadError(normalizeError(error).message);
    }
  };

  const scannedAtLabel = normalizedSnapshot
    ? formatScannedAt(normalizedSnapshot.scannedAt, t)
    : t('settings.diagnostics.scanned_unknown', {
        defaultValue: 'Scan time unavailable',
      });

  if (!isOpen) {
    return null;
  }

  return (
    <PanelModal
      isOpen={isOpen}
      onClose={onClose}
      ariaLabelledby="diagnostics-title"
      size="settings"
      origin={origin}
      onBack={onBack}
      backLabel={t('common.back', { defaultValue: 'Back' })}
      className="diagnostics-modal"
      overlayClassName="diagnostics-overlay"
      badge={
        <>
          <Stethoscope size={16} />
          <span>{t('settings.diagnostics.badge', { defaultValue: 'Diagnostics' })}</span>
        </>
      }
      title={
        <h2 id="diagnostics-title">
          {t('settings.diagnostics.title', { defaultValue: 'Model & Environment Diagnostics' })}
        </h2>
      }
      description={t('settings.diagnostics.description', {
        defaultValue:
          'Review the local transcription path, packaged runtime dependencies, and the clearest next fix when something is off.',
      })}
      headerActions={
        <>
          <Button
            tier="secondary"
            size="md"
            loading={isLoading}
            leftIcon={<RefreshCw size={16} />}
            onClick={() => void loadSnapshot()}
          >
            {t('settings.diagnostics.refresh', { defaultValue: 'Refresh' })}
          </Button>
          <SplitButton
            tier="secondary"
            size="md"
            disabled={!normalizedSnapshot}
            primaryIcon={reportFeedback === 'copied' ? <Check size={15} /> : <Copy size={15} />}
            primaryLabel={
              reportFeedback === 'copied'
                ? t('settings.diagnostics.report_copied', { defaultValue: 'Copied' })
                : reportFeedback === 'exported'
                  ? t('settings.diagnostics.report_exported', { defaultValue: 'Exported' })
                  : t('settings.diagnostics.copy_report', { defaultValue: 'Copy Report' })
            }
            onPrimaryClick={() => void handleCopyMarkdownReport()}
            toggleAriaLabel={t('settings.diagnostics.report_actions_menu', {
              defaultValue: 'More diagnostic report actions',
            })}
            menuItems={[
              {
                key: 'copy-json',
                label: t('settings.diagnostics.copy_json', {
                  defaultValue: 'Copy Sanitized JSON',
                }),
                icon: <FileJson size={15} />,
                onClick: () => void handleCopyJsonReport(),
                disabled: !normalizedSnapshot,
              },
              {
                key: 'export-json',
                label: t('settings.diagnostics.export_json', {
                  defaultValue: 'Export JSON Report...',
                }),
                icon: <Download size={15} />,
                onClick: () => void handleExportJsonReport(),
                disabled: !normalizedSnapshot,
              },
              {
                key: 'open-logs',
                label: t('settings.about_open_logs', { defaultValue: 'Open Log Folder' }),
                icon: <FolderOpen size={15} />,
                onClick: () =>
                  void handleAction({
                    kind: 'open_log_folder',
                    label: t('settings.about_open_logs', { defaultValue: 'Open Log Folder' }),
                  }),
              },
            ]}
          />
        </>
      }
      meta={
        <>
          <span className="panel-modal-meta-label diagnostics-meta-label">
            {t('settings.diagnostics.last_scanned', { defaultValue: 'Last scanned' })}
          </span>
          <span>{scannedAtLabel}</span>
          <span className="diagnostics-meta-divider" aria-hidden="true">
            ·
          </span>
          <span className="diagnostics-meta-sanitized">
            {t('settings.diagnostics.sanitized_notice', {
              defaultValue: 'User paths are sanitized when copying or exporting reports.',
            })}
          </span>
        </>
      }
      errorBanner={
        loadError ? (
          <div className="diagnostics-error-banner" role="alert">
            <strong>
              {t('settings.diagnostics.error_title', { defaultValue: 'Diagnostics unavailable' })}
            </strong>
            <span>{loadError}</span>
          </div>
        ) : null
      }
    >
      {isLoading && !normalizedSnapshot ? (
        <div className="diagnostics-loading-state">
          <Loader2 size={18} className="queue-icon-spin" />
          <span>
            {t('settings.diagnostics.loading', {
              defaultValue: 'Scanning your local environment...',
            })}
          </span>
        </div>
      ) : null}

      {normalizedSnapshot ? (
        <>
          <DiagnosticsHealthBanner
            healthSummary={normalizedSnapshot.healthSummary}
            pinnedIssues={normalizedSnapshot.pinnedIssues}
            filterMode={filterMode}
            onFilterChange={setFilterMode}
            onAction={handleAction}
            busyAction={busyAction}
            getStatusLabel={getStatusLabel}
            t={t}
          />

          <DiagnosticsScenarioGrid
            overview={normalizedSnapshot.overview}
            onSelectScenario={handleSelectScenario}
            onAction={handleAction}
            busyAction={busyAction}
            getStatusLabel={getStatusLabel}
            t={t}
          />

          {filterMode === 'issues' && filteredSections.length === 0 ? (
            <div className="diagnostics-empty-issues">
              <div className="diagnostics-empty-issues-title">
                {t('settings.diagnostics.no_issues_title', {
                  defaultValue: 'No active warnings or blocking issues',
                })}
              </div>
              <div className="diagnostics-empty-issues-desc">
                {t('settings.diagnostics.no_issues_desc', {
                  defaultValue: 'Switch back to All Checks to inspect every component.',
                })}
              </div>
            </div>
          ) : (
            filteredSections.map((section) => (
              <DiagnosticsSectionCard
                key={section.id}
                section={section}
                highlighted={highlightedSectionId === section.id}
                onAction={handleAction}
                busyAction={busyAction}
                getStatusLabel={getStatusLabel}
              />
            ))
          )}

          {filterMode === 'all' ? (
            <DiagnosticsMetricsSection
              metricCards={normalizedSnapshot.metricCards}
              getStatusLabel={getStatusLabel}
              t={t}
            />
          ) : null}
        </>
      ) : null}
    </PanelModal>
  );
}
