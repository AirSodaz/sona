import i18n from '../i18n';
import { useConfigStore } from '../stores/configStore';
import { useDialogStore } from '../stores/dialogStore';
import { getNetworkStatus } from './tauri/network';

export interface MeteredDownloadGuardOptions {
  itemLabel?: string;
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
  const policy = useConfigStore.getState?.()?.config?.meteredDownloadPolicy ?? 'ask';
  if (policy === 'allow') {
    return true;
  }

  let isMetered = false;
  try {
    const status = await getNetworkStatus();
    isMetered = Boolean(status?.isMetered);
  } catch {
    // Non-Tauri test environments or unavailable OS status fall back to unmetered.
    return true;
  }

  if (!isMetered) {
    return true;
  }

  if (policy === 'block') {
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
    return false;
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

  return useDialogStore.getState().confirm(message, {
    title: i18n.t('settings.network.metered_confirm_title', {
      defaultValue: 'Download on Metered Network?',
    }),
    confirmLabel: i18n.t('common.download', { defaultValue: 'Download' }),
    variant: 'warning',
  });
}
