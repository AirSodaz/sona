import {
  AlertCircle,
  AlertTriangle,
  Cloud,
  ExternalLink,
  Lock,
  Pause,
  Play,
  RefreshCw,
  Settings,
} from 'lucide-react';
import React from 'react';
import { useTranslation } from 'react-i18next';
import { syncRuntimeService } from '../services/syncRuntimeService';
import { runSyncNow, setSyncPaused } from '../services/tauri/sync';
import { useUIConfig } from '../stores/configStore';
import { useSyncStatusStore } from '../stores/syncStatusStore';
import { matchedScopeTemplate, resolveScopeFromStatus } from './settings/sync/syncScope';
import '../styles/sync-header-pill.css';
import { Button } from './ui/Button';

interface SyncHeaderPillProps {
  onOpenSyncSettings: () => void;
}

function formatRelativeTime(
  timestampMs: number | null,
  fallback: string,
  t: (key: string, options?: Record<string, unknown>) => string,
  locale?: string
): string {
  if (!timestampMs) return fallback;
  const diffMs = Date.now() - timestampMs;
  const diffSec = Math.floor(diffMs / 1000);
  if (diffSec < 60) return t('settings.sync.just_now', { defaultValue: 'Just now' });
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60)
    return t('settings.sync.minutes_ago', { defaultValue: '{{count}}m ago', count: diffMin });
  const diffHours = Math.floor(diffMin / 60);
  if (diffHours < 24)
    return t('settings.sync.hours_ago', { defaultValue: '{{count}}h ago', count: diffHours });
  return new Intl.DateTimeFormat(locale || undefined, { month: 'numeric', day: 'numeric' }).format(
    new Date(timestampMs)
  );
}

export function SyncHeaderPill({
  onOpenSyncSettings,
}: SyncHeaderPillProps): React.JSX.Element | null {
  const { t, i18n } = useTranslation();
  const uiConfig = useUIConfig();
  const syncHeaderPillMode = uiConfig.syncHeaderPillMode ?? 'always';
  const status = useSyncStatusStore((state) => state.snapshot);
  const isLoaded = useSyncStatusStore((state) => state.isLoaded);
  const lastRunResult = useSyncStatusStore((state) => state.lastRunResult);
  const setStatus = useSyncStatusStore((state) => state.setSnapshot);
  const setLastRunResult = useSyncStatusStore((state) => state.setLastRunResult);

  const [isOpen, setIsOpen] = React.useState(false);
  const [isActionBusy, setIsActionBusy] = React.useState(false);
  const popoverRef = React.useRef<HTMLDivElement>(null);
  const buttonRef = React.useRef<HTMLButtonElement>(null);

  // Close popover when clicking outside
  React.useEffect(() => {
    if (!isOpen) return;
    const handleClickOutside = (event: MouseEvent) => {
      if (
        popoverRef.current &&
        !popoverRef.current.contains(event.target as Node) &&
        buttonRef.current &&
        !buttonRef.current.contains(event.target as Node)
      ) {
        setIsOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setIsOpen(false);
      }
    };
    window.addEventListener('mousedown', handleClickOutside);
    window.addEventListener('keydown', handleKeyDown);
    return () => {
      window.removeEventListener('mousedown', handleClickOutside);
      window.removeEventListener('keydown', handleKeyDown);
    };
  }, [isOpen]);

  const handleRunNow = async () => {
    setIsActionBusy(true);
    try {
      const result = await runSyncNow('manual');
      setLastRunResult(result);
      await syncRuntimeService.notifySyncResultApplied?.(result);
      await syncRuntimeService.refreshStatus();
    } catch {
      // Error is caught and surfaced in status store
    } finally {
      setIsActionBusy(false);
    }
  };

  const handleTogglePause = async () => {
    setIsActionBusy(true);
    try {
      const nextPaused = status.state !== 'paused';
      setStatus(await setSyncPaused(nextPaused));
      if (!nextPaused) {
        syncRuntimeService.requestSync(0);
      }
    } catch {
      // Handled in store
    } finally {
      setIsActionBusy(false);
    }
  };

  // Status-specific visuals
  const renderPillContent = () => {
    if (status.conflictCount > 0) {
      return (
        <span className="sync-pill-inner is-conflict">
          <AlertTriangle size={14} />
          <span className="sync-pill-label">
            {t('settings.sync.conflicts_count', {
              defaultValue: '{{count}} conflicts',
              count: status.conflictCount,
            })}
          </span>
        </span>
      );
    }

    if (status.state === 'syncing') {
      return (
        <span className="sync-pill-inner is-syncing">
          <RefreshCw size={14} className="queue-icon-spin" />
          <span className="sync-pill-label">
            {t('settings.sync.syncing_short', { defaultValue: 'Syncing...' })}
          </span>
        </span>
      );
    }

    if (status.state === 'locked') {
      return (
        <span className="sync-pill-inner is-locked">
          <Lock size={14} />
          <span className="sync-pill-label">
            {t('settings.sync.locked_short', { defaultValue: 'Locked' })}
          </span>
        </span>
      );
    }

    if (status.state === 'paused') {
      return (
        <span className="sync-pill-inner is-paused">
          <Pause size={14} />
          <span className="sync-pill-label">
            {t('settings.sync.paused_short', { defaultValue: 'Paused' })}
          </span>
        </span>
      );
    }

    if (status.state === 'error') {
      return (
        <span className="sync-pill-inner is-error">
          <AlertCircle size={14} />
          <span className="sync-pill-label">
            {t('settings.sync.error_short', { defaultValue: 'Sync error' })}
          </span>
        </span>
      );
    }

    return (
      <span className="sync-pill-inner is-idle">
        <span className="sync-pill-dot" />
        <Cloud size={14} />
        <span className="sync-pill-label">
          {formatRelativeTime(
            status.lastSuccessAtMs ?? null,
            t('settings.sync.idle_short', { defaultValue: 'Synced' }),
            t,
            i18n?.language
          )}
        </span>
      </span>
    );
  };

  const hasAttentionState =
    status.conflictCount > 0 || status.state === 'error' || status.state === 'locked';

  if (!isLoaded || status.state === 'disabled' || syncHeaderPillMode === 'hidden') {
    return null;
  }
  if (syncHeaderPillMode === 'errors_only' && !hasAttentionState && status.state !== 'syncing') {
    return null;
  }

  return (
    <div className="sync-header-pill-wrapper">
      <button
        ref={buttonRef}
        type="button"
        className={`sync-header-pill-btn is-${status.state} ${status.conflictCount > 0 ? 'has-conflicts' : ''}`}
        onClick={() => setIsOpen((prev) => !prev)}
        aria-label={t('settings.sync.title', { defaultValue: 'Cloud Sync Status' })}
        aria-expanded={isOpen}
      >
        {renderPillContent()}
      </button>

      {isOpen && (
        <div ref={popoverRef} className="sync-header-popover" role="dialog">
          <div className="sync-popover-header">
            <div className="sync-popover-title-group">
              <Cloud size={16} />
              <strong>{t('settings.sync.title', { defaultValue: 'Cloud Sync' })}</strong>
            </div>
            <span className={`sync-popover-badge is-${status.state}`}>
              {t(`settings.sync.status_${status.state}`, { defaultValue: status.state })}
            </span>
          </div>

          <div className="sync-popover-body">
            {status.conflictCount > 0 && (
              <div
                className="sync-popover-conflict-banner"
                onClick={() => {
                  setIsOpen(false);
                  onOpenSyncSettings();
                }}
              >
                <AlertTriangle size={15} />
                <span>
                  {t('settings.sync.conflicts_alert_text', {
                    defaultValue: '{{count}} content conflicts need review.',
                    count: status.conflictCount,
                  })}
                </span>
                <ExternalLink size={13} />
              </div>
            )}

            {status.lastError && (
              <div className="sync-popover-error-banner">
                <AlertCircle size={14} />
                <span>{status.lastError.message}</span>
              </div>
            )}

            <div className="sync-popover-metrics">
              <div className="sync-popover-metric-row">
                <span>{t('settings.sync.last_success', { defaultValue: 'Last success' })}:</span>
                <strong>
                  {formatRelativeTime(
                    status.lastSuccessAtMs ?? null,
                    t('settings.sync.never', { defaultValue: 'Never' }),
                    t,
                    i18n?.language
                  )}
                </strong>
              </div>
              <div className="sync-popover-metric-row">
                <span>{t('settings.sync.pending', { defaultValue: 'Pending upload' })}:</span>
                <strong>{status.pendingOperationCount}</strong>
              </div>
              <div className="sync-popover-metric-row">
                <span>{t('settings.sync.preset', { defaultValue: 'Preset scope' })}:</span>
                <strong>
                  {(() => {
                    const matched = matchedScopeTemplate(resolveScopeFromStatus(status));
                    if (matched === 'privacy') {
                      return t('settings.sync.preset_privacy', { defaultValue: 'No Secrets' });
                    }
                    if (matched === 'custom') {
                      return t('settings.sync.preset_custom', { defaultValue: 'Custom' });
                    }
                    return t(`settings.sync.preset_${matched}`, {
                      defaultValue: status.preset ?? matched,
                    });
                  })()}
                </strong>
              </div>
              {lastRunResult && (
                <div className="sync-popover-metric-row">
                  <span>
                    {t('settings.sync.last_run_summary', { defaultValue: 'Last transfer' })}:
                  </span>
                  <strong>
                    {t('settings.sync.last_run_counts', {
                      defaultValue: '↓{{pulled}} · ↑{{pushed}}',
                      pulled:
                        lastRunResult.appliedOperationCount || lastRunResult.pulledSegmentCount,
                      pushed:
                        lastRunResult.publishedOperationCount || lastRunResult.pushedSegmentCount,
                    })}
                  </strong>
                </div>
              )}
            </div>

            <div className="sync-popover-actions">
              {status.state === 'locked' ? (
                <Button
                  tier="primary"
                  size="sm"
                  leftIcon={<Lock size={13} />}
                  onClick={() => {
                    setIsOpen(false);
                    onOpenSyncSettings();
                  }}
                >
                  <span>{t('settings.sync.unlock_action', { defaultValue: 'Unlock' })}</span>
                </Button>
              ) : (
                <Button
                  tier="primary"
                  size="sm"
                  leftIcon={
                    <RefreshCw
                      size={13}
                      className={status.state === 'syncing' ? 'queue-icon-spin' : undefined}
                    />
                  }
                  onClick={() => void handleRunNow()}
                  disabled={isActionBusy || status.state === 'paused'}
                >
                  <span>
                    {status.state === 'syncing'
                      ? t('settings.sync.syncing', { defaultValue: 'Syncing...' })
                      : t('settings.sync.run_now', { defaultValue: 'Sync now' })}
                  </span>
                </Button>
              )}

              <Button
                tier="secondary"
                size="sm"
                leftIcon={status.state === 'paused' ? <Play size={13} /> : <Pause size={13} />}
                onClick={() => void handleTogglePause()}
                disabled={isActionBusy || status.state === 'locked'}
              >
                <span>
                  {status.state === 'paused'
                    ? t('settings.sync.resume', { defaultValue: 'Resume' })
                    : t('settings.sync.pause', { defaultValue: 'Pause' })}
                </span>
              </Button>

              <Button
                tier="secondary"
                size="sm"
                leftIcon={<Settings size={13} />}
                onClick={() => {
                  setIsOpen(false);
                  onOpenSyncSettings();
                }}
              >
                <span>{t('settings.sync.manage', { defaultValue: 'Manage' })}</span>
              </Button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

export default SyncHeaderPill;
