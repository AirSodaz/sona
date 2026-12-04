import { create } from 'zustand';
import i18n from '../i18n';
import { confirmDownloadOnMeteredNetwork } from '../services/networkDownloadGuard';
import { runGuardedQuit } from '../services/quitGuard';
import {
  type AppUpdateDownloadEvent,
  checkAppUpdateWithNetwork,
  downloadAndInstallAppUpdate,
} from '../services/tauri/network';
import { openUrl } from '../services/tauri/platform/opener';
import { relaunch } from '../services/tauri/platform/process';
import { getAppReleaseChannel, isUpdateSupported } from '../utils/channel';
import { buildErrorDialogViewModel, extractErrorMessage } from '../utils/errorUtils';
import { logger } from '../utils/logger';
import { resolveMirrorPreferencesFromConfig, useConfigStore } from './configStore';
import { useErrorDialogStore } from './errorDialogStore';

export interface AppUpdateInfo {
  version: string;
  currentVersion: string;
  date?: string | null;
  body?: string | null;
  /** Optional mock hook retained for unit tests. */
  downloadAndInstall?: (cb: (event: AppUpdateDownloadEvent) => void) => Promise<void>;
}

export type UpdateStatus =
  | 'idle'
  | 'checking'
  | 'available'
  | 'uptodate'
  | 'downloading'
  | 'installing'
  | 'downloaded'
  | 'error';
export const UPTODATE_RESET_DELAY_MS = 6000;

let uptodateResetTimer: NodeJS.Timeout | number | null = null;
let installInFlight = false;

export function clearUptodateResetTimer(): void {
  if (uptodateResetTimer !== null) {
    clearTimeout(uptodateResetTimer);
    uptodateResetTimer = null;
  }
}

interface AppUpdaterState {
  status: UpdateStatus;
  error: string | null;
  updateInfo: AppUpdateInfo | null;
  progress: number;
  dismissedVersion: string | null;
  notificationVisible: boolean;
  hasAutoCheckedThisSession: boolean;
  checkUpdate: (manual?: boolean) => Promise<void>;
  resetStatus: () => void;
  installUpdate: () => Promise<void>;
  dismissNotification: () => void;
  relaunchToUpdate: () => Promise<void>;
}

export async function openLatestReleasePage() {
  const channel = getAppReleaseChannel();
  const url =
    channel === 'nightly'
      ? 'https://github.com/AirSodaz/sona/releases/tag/nightly'
      : 'https://github.com/AirSodaz/sona/releases/latest';
  try {
    await openUrl(url);
  } catch (openErr) {
    logger.error('Failed to open URL:', openErr);
  }
}

async function showUpdateError(error: unknown) {
  const showError = useErrorDialogStore.getState().showError;
  const result = await showError(
    buildErrorDialogViewModel(i18n.t.bind(i18n), {
      code: 'update.failed',
      messageKey: 'errors.update.failed',
      cause: error,
      primaryActionLabelKey: 'settings.update_download_manually',
    })
  );

  if (result === 'primary') {
    await openLatestReleasePage();
  }
}

export const useAppUpdaterStore = create<AppUpdaterState>((set, get) => ({
  status: 'idle',
  error: null,
  updateInfo: null,
  progress: 0,
  dismissedVersion: null,
  notificationVisible: false,
  hasAutoCheckedThisSession: false,

  resetStatus: () => {
    clearUptodateResetTimer();
    if (get().status === 'uptodate') {
      set({ status: 'idle' });
    }
  },

  checkUpdate: async (manual = false) => {
    if (!isUpdateSupported(getAppReleaseChannel())) {
      return;
    }

    const state = get();

    if (state.status === 'checking') {
      return;
    }

    if (!manual && state.hasAutoCheckedThisSession) {
      return;
    }

    clearUptodateResetTimer();

    const previousStatus = state.status;
    const previousUpdateInfo = state.updateInfo;
    const previousNotificationVisible = state.notificationVisible;

    set({
      status: 'checking',
      error: null,
      progress: 0,
      hasAutoCheckedThisSession: manual ? state.hasAutoCheckedThisSession : true,
    });
    try {
      const cfg = useConfigStore.getState().config;
      const mirrorPrefs = resolveMirrorPreferencesFromConfig(cfg);
      const result = await checkAppUpdateWithNetwork({
        githubMirror: mirrorPrefs.githubMirror,
        githubCustomMirrorUrl: mirrorPrefs.githubCustomMirrorUrl ?? undefined,
        proxy: cfg.networkProxy,
      });

      if (result.available && result.version) {
        const update: AppUpdateInfo = {
          version: result.version,
          currentVersion: result.currentVersion,
          date: result.date ?? null,
          body: result.body ?? null,
        };
        const dismissedVersion = get().dismissedVersion;
        set({
          updateInfo: update,
          status: 'available',
          error: null,
          progress: 0,
          notificationVisible: manual
            ? previousNotificationVisible
            : dismissedVersion !== update.version,
        });
        return;
      }

      set({
        updateInfo: null,
        status: manual ? 'uptodate' : 'idle',
        error: null,
        progress: 0,
        notificationVisible: false,
      });

      if (manual) {
        uptodateResetTimer = setTimeout(() => {
          if (get().status === 'uptodate') {
            set({ status: 'idle' });
          }
          uptodateResetTimer = null;
        }, UPTODATE_RESET_DELAY_MS);
      }
    } catch (error) {
      logger.error('Update check failed:', error);
      const errorMessage = extractErrorMessage(error);

      if (manual) {
        set({
          updateInfo: previousUpdateInfo,
          status: previousUpdateInfo ? 'available' : 'idle',
          error: errorMessage,
          progress: 0,
          notificationVisible: previousNotificationVisible,
        });
        await showUpdateError(error);
        return;
      }

      set({
        updateInfo: previousUpdateInfo,
        status: previousUpdateInfo ? 'available' : previousStatus,
        error: errorMessage,
        progress: previousStatus === 'downloaded' ? 100 : 0,
        notificationVisible: previousNotificationVisible,
      });
    }
  },

  installUpdate: async () => {
    const { updateInfo, status } = get();

    if (!updateInfo || installInFlight || status === 'downloading' || status === 'installing') {
      return;
    }

    installInFlight = true;
    try {
      const allowed = await confirmDownloadOnMeteredNetwork({
        itemLabel: `Sona v${updateInfo.version}`,
      });
      if (!allowed) {
        return;
      }

      set({
        status: 'downloading',
        error: null,
        progress: 0,
      });

      let downloaded = 0;
      let contentLength = 0;

      const handleEvent = (event: AppUpdateDownloadEvent) => {
        if (event.event === 'Started') {
          downloaded = 0;
          contentLength = event.data.contentLength || 0;
          set({ progress: 0 });
          return;
        }

        if (event.event === 'Progress') {
          downloaded += event.data.chunkLength;
          if (contentLength > 0) {
            set({
              progress: Math.min(100, Math.round((downloaded / contentLength) * 100)),
            });
          }
          return;
        }

        set({
          status: 'installing',
        });
      };

      if (updateInfo.downloadAndInstall) {
        await updateInfo.downloadAndInstall(handleEvent);
      } else {
        const cfg = useConfigStore.getState().config;
        const mirrorPrefs = resolveMirrorPreferencesFromConfig(cfg);
        await downloadAndInstallAppUpdate(handleEvent, {
          githubMirror: mirrorPrefs.githubMirror,
          githubCustomMirrorUrl: mirrorPrefs.githubCustomMirrorUrl ?? undefined,
          proxy: cfg.networkProxy,
        });
      }

      set({
        status: 'downloaded',
        error: null,
        progress: 100,
      });
    } catch (error) {
      logger.error('Update installation failed:', error);
      set((state) => ({
        status: state.updateInfo ? 'available' : 'idle',
        error: extractErrorMessage(error),
        progress: 0,
      }));
      await showUpdateError(error);
    } finally {
      installInFlight = false;
    }
  },

  dismissNotification: () => {
    const { dismissedVersion, updateInfo } = get();
    set({
      dismissedVersion: updateInfo?.version ?? dismissedVersion,
      notificationVisible: false,
    });
  },

  relaunchToUpdate: async () => {
    try {
      await runGuardedQuit(async () => {
        await relaunch();
      });
    } catch (error) {
      logger.error('Update relaunch failed:', error);
      set({
        error: extractErrorMessage(error),
      });
      await showUpdateError(error);
    }
  },
}));
