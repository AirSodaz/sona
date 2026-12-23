import { CheckIcon, DownloadIcon } from '../../components/Icons';
import {
  isActiveModelDownloadStatus,
  type ModelDownloadItem,
} from '../../stores/modelDownloadStore';
import type {
  NotificationAction,
  NotificationEntry,
  NotificationPriority,
  NotificationTone,
} from '../../types/notification';
import {
  createCloseNotificationAction,
  formatNotificationTimestamp,
  type TFunction,
} from './adapterUtils';

export function formatBytes(bytes?: number | null): string {
  if (bytes == null || bytes < 0 || !Number.isFinite(bytes)) return '';
  if (bytes === 0) return '0 MB';
  const gb = bytes / (1024 * 1024 * 1024);
  if (gb >= 1) return `${gb.toFixed(2)} GB`;
  const mb = bytes / (1024 * 1024);
  if (mb >= 1) return `${mb.toFixed(0)} MB`;
  const kb = Math.round(bytes / 1024);
  if (kb >= 1) return `${kb} KB`;
  return `${bytes} B`;
}

export interface ModelDownloadAdapterCallbacks {
  cancelDownload: (modelId: string, downloadId?: string) => Promise<unknown> | undefined;
  dismissDownload: (modelId: string) => void;
}

export interface AdaptModelDownloadsOptions {
  now?: number;
}

export function adaptModelDownloadsEntries(
  downloads: Record<string, ModelDownloadItem>,
  t: TFunction,
  callbacks: ModelDownloadAdapterCallbacks,
  options?: AdaptModelDownloadsOptions
): NotificationEntry[] {
  const entries: NotificationEntry[] = [];
  const now = options?.now ?? Date.now();

  for (const item of Object.values(downloads)) {
    const isQueued = item.status === 'queued';
    const isDownloading = item.status === 'downloading';
    const isActive = isActiveModelDownloadStatus(item.status);
    const isSuccess = item.status === 'completed';
    const isFailed = item.status === 'failed';
    const isCancelled = item.status === 'cancelled';

    let priority: NotificationPriority = 'info';
    let tone: NotificationTone = 'accent';

    if (isActive) {
      priority = 'active';
      tone = 'accent';
    } else if (isFailed) {
      priority = 'action';
      tone = 'error';
    } else if (isSuccess) {
      priority = 'info';
      tone = 'success';
    } else if (isCancelled) {
      priority = 'info';
      tone = 'info';
    }

    const title = isQueued
      ? t('notifications.model_download.queued_title', {
          name: item.modelName,
          defaultValue: `Queued ${item.modelName}`,
        })
      : isDownloading
        ? t('notifications.model_download.downloading_title', {
            name: item.modelName,
            defaultValue: `Downloading ${item.modelName}…`,
          })
        : isSuccess
          ? t('notifications.model_download.completed_title', {
              name: item.modelName,
              defaultValue: `${item.modelName} ready`,
            })
          : isFailed
            ? t('notifications.model_download.failed_title', {
                name: item.modelName,
                defaultValue: `${item.modelName} download failed`,
              })
            : t('notifications.model_download.cancelled_title', {
                name: item.modelName,
                defaultValue: `${item.modelName} download cancelled`,
              });

    let body: string | null = null;
    if (isQueued) {
      body = t('notifications.model_download.queued_body', {
        defaultValue: 'Waiting for an available download slot…',
      });
    } else if (isDownloading) {
      const parts: string[] = [];
      const formattedDownloaded = formatBytes(item.downloadedBytes);
      const formattedTotal = formatBytes(item.totalBytes);
      if (formattedDownloaded && formattedTotal && (item.totalBytes ?? 0) > 0) {
        parts.push(`${formattedDownloaded} / ${formattedTotal}`);
      } else if (formattedDownloaded) {
        parts.push(formattedDownloaded);
      }
      if (item.speed) {
        parts.push(item.speed);
      }
      body = parts.length > 0 ? parts.join(' • ') : null;
    } else if (isSuccess) {
      body = t('notifications.model_download.completed_body', {
        defaultValue: 'Model installed and ready to use.',
      });
    } else if (isFailed) {
      body = t('notifications.model_download.failed_body', {
        defaultValue: 'Failed to complete model download.',
      });
    }

    const detail = isFailed && item.error?.trim() ? item.error.trim() : undefined;

    const actions: NotificationAction[] = [];
    if (isActive) {
      actions.push({
        id: `cancel-${item.modelId}`,
        label: t('common.cancel', { defaultValue: 'Cancel' }),
        variant: 'soft',
        run: () => {
          void callbacks.cancelDownload(item.modelId, item.downloadId);
        },
      });
    } else if ((isFailed || isCancelled) && item.onRetry) {
      actions.push({
        id: `retry-${item.modelId}`,
        label: isCancelled
          ? t('common.resume', { defaultValue: 'Resume' })
          : t('common.retry', { defaultValue: 'Retry' }),
        variant: isCancelled ? 'secondary' : 'primary',
        run: () => {
          if (item.onRetry) {
            void item.onRetry();
          }
        },
      });
    }

    const closeAction = !isActive
      ? createCloseNotificationAction(t, () => callbacks.dismissDownload(item.modelId))
      : undefined;

    entries.push({
      id: `model-dl-${item.modelId}`,
      source: 'download',
      priority,
      tone,
      icon: isSuccess ? <CheckIcon /> : <DownloadIcon />,
      title,
      body,
      detail,
      timestamp: item.timestamp,
      timestampLabel: formatNotificationTimestamp(item.timestamp, now, t),
      progress:
        isDownloading && typeof item.progress === 'number' && Number.isFinite(item.progress)
          ? Math.max(0, Math.min(100, Math.round(item.progress)))
          : undefined,
      actions,
      closeAction,
      itemClassName: `notification-center-item-download${isFailed ? ' notification-center-item-error' : ''}`,
    });
  }

  return entries;
}
