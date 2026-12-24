import { AlertTriangle } from 'lucide-react';
import { CheckIcon, DownloadIcon } from '../../components/Icons';
import type { AppUpdateInfo, UpdateStatus } from '../../stores/appUpdaterStore';
import type { NotificationEntry, NotificationPriority } from '../../types/notification';
import { formatDownloadBytes, sanitizeReleaseNotes } from '../../utils/updateMetadataStorage';
import type { TaskCenterActionRegistry } from '../useTaskLedgerActions';
import { NOTIFICATION_PINNED_RANK, type TFunction } from './adapterUtils';

export interface UpdateEntryExtra {
  downloadedBytes?: number;
  totalBytes?: number | null;
  isVerifying?: boolean;
  isRelaunching?: boolean;
  lastApplyError?: string | null;
}

/**
 * Produces a NotificationEntry for the app-update notification when visible,
 * or null when the notification is dismissed or no update is available.
 */
export function adaptUpdateEntry(
  status: UpdateStatus,
  updateInfo: AppUpdateInfo | null,
  progress: number,
  notificationVisible: boolean,
  t: TFunction,
  actionRegistry: TaskCenterActionRegistry,
  extra: UpdateEntryExtra = {}
): NotificationEntry | null {
  if (!notificationVisible || !updateInfo) {
    return null;
  }

  const isVerifying = Boolean(extra.isVerifying);
  const isBusy = status === 'downloading' || status === 'installing';
  const priority: NotificationPriority = isBusy ? 'active' : 'action';

  const hasReleaseNotes = Boolean(sanitizeReleaseNotes(updateInfo.body));
  const registryActions = actionRegistry.getUpdateTaskActions({
    status,
    isBusy,
    isVerifying,
    isRelaunching: Boolean(extra.isRelaunching),
    hasReleaseNotes,
  });

  const body = status === 'available' ? t('settings.update_desc_default') : null;

  let progressIndeterminate = false;
  let progressLabel: string | undefined;
  if (isBusy) {
    const downloadedBytes = extra.downloadedBytes ?? 0;
    const totalBytes = extra.totalBytes ?? null;
    if (isVerifying) {
      progressIndeterminate = true;
      progressLabel = t('settings.update_verifying', { defaultValue: 'Verifying package...' });
    } else if (status === 'installing') {
      progressIndeterminate = true;
      progressLabel = t('settings.update_installing');
    } else if (totalBytes && totalBytes > 0) {
      progressLabel = `${formatDownloadBytes(downloadedBytes)} / ${formatDownloadBytes(totalBytes)} (${Math.round(progress)}%)`;
    } else {
      progressIndeterminate = true;
      progressLabel =
        downloadedBytes > 0
          ? formatDownloadBytes(downloadedBytes)
          : t('settings.update_downloading');
    }
  }

  // "Ready to relaunch" status badge
  const hasApplyError = status === 'downloaded' && Boolean(extra.lastApplyError);
  let statusBadge: React.ReactNode | undefined;
  if (status === 'downloaded') {
    statusBadge = hasApplyError ? (
      <div className="update-status warning notification-center-update-status">
        <AlertTriangle size={14} aria-hidden="true" />
        <span>{t('settings.update_relaunch')}</span>
      </div>
    ) : (
      <div className="update-status success notification-center-update-status">
        <CheckIcon />
        <span>{t('settings.update_relaunch')}</span>
      </div>
    );
  }

  const detail = hasApplyError
    ? t('settings.update_apply_failed_hint', {
        error: extra.lastApplyError,
        defaultValue: `Previous install attempt failed: ${extra.lastApplyError}`,
      })
    : undefined;

  return {
    id: 'update',
    source: 'update',
    priority,
    tone: hasApplyError ? 'warning' : 'accent',
    icon: <DownloadIcon />,
    title: t('settings.update_available', { version: updateInfo.version }),
    body,
    detail,
    timestamp: 0,
    pinnedRank: NOTIFICATION_PINNED_RANK.UPDATE,
    progress: isBusy ? progress : undefined,
    progressLabel,
    progressIndeterminate,
    actions: registryActions.row,
    closeAction: registryActions.close,
    support: statusBadge,
    itemClassName: 'notification-center-item-update',
  };
}
