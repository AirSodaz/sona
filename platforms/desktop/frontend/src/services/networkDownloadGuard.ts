import i18n from '../i18n';
import { useConfigStore } from '../stores/configStore';
import { useDialogStore } from '../stores/dialogStore';
import { getNetworkStatus } from './tauri/network';

export interface MeteredDownloadGuardOptions {
  itemLabel?: string;
  suppressBlockedAlert?: boolean;
}

export interface MeteredDownloadCheckResult {
  allowed: boolean;
  reason: 'allowed' | 'blocked' | 'cancelled';
}

export class MeteredDownloadCancelledError extends Error {
  constructor() {
    super('Download cancelled on metered network');
    this.name = 'MeteredDownloadCancelledError';
  }
}

/**
 * Checks the user's metered-network download policy before starting a large
 * download and returns both whether to proceed and why it was stopped.
 */
export async function checkDownloadOnMeteredNetwork(
  options: MeteredDownloadGuardOptions = {}
): Promise<MeteredDownloadCheckResult> {
  const policy = useConfigStore.getState?.()?.config?.meteredDownloadPolicy ?? 'ask';
  if (policy === 'allow') {
    return { allowed: true, reason: 'allowed' };
  }

  let isMetered = false;
  try {
    const status = await getNetworkStatus();
    isMetered = Boolean(status?.isMetered);
  } catch {
    // Non-Tauri test environments or unavailable OS status fall back to unmetered.
    return { allowed: true, reason: 'allowed' };
  }

  if (!isMetered) {
    return { allowed: true, reason: 'allowed' };
  }

  if (policy === 'block') {
    if (!options.suppressBlockedAlert) {
      await useDialogStore.getState().alert(
        i18n.t('settings.network.metered_blocked_message', {
          defaultValue:
            'You are currently on a metered network. Downloads are blocked by your Network settings.',
        }),
        {
          title: i18n.t('settings.network.metered_blocked_title', {
            defaultValue: 'Metered Network Download Blocked',
          }),
          variant: 'warning',
        }
      );
    }
    return { allowed: false, reason: 'blocked' };
  }

  const itemLabel = options.itemLabel?.trim();
  const message = itemLabel
    ? i18n.t('settings.network.metered_confirm_item_message', {
        item: itemLabel,
        defaultValue: `You are on a metered network. Downloading "${itemLabel}" may incur data charges. Continue?`,
      })
    : i18n.t('settings.network.metered_confirm_message', {
        defaultValue:
          'You are on a metered network. Downloading this file may incur data charges. Continue?',
      });

  const confirmed = await useDialogStore.getState().confirm(message, {
    title: i18n.t('settings.network.metered_confirm_title', {
      defaultValue: 'Download on Metered Network?',
    }),
    confirmLabel: i18n.t('common.download', { defaultValue: 'Download' }),
    variant: 'warning',
  });
  return confirmed ? { allowed: true, reason: 'allowed' } : { allowed: false, reason: 'cancelled' };
}

/**
 * Checks the user's metered-network download policy before starting a large
 * download (client update package, local ASR/LLM model, or CUDA runtime addon).
 *
 * Returns `true` if the download may proceed, or `false` if blocked or cancelled.
 */
export async function confirmDownloadOnMeteredNetwork(
  options: MeteredDownloadGuardOptions = {}
): Promise<boolean> {
  const result = await checkDownloadOnMeteredNetwork(options);
  return result.allowed;
}
