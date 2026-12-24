import { create } from 'zustand';
import i18n from '../i18n';
import { confirmDownloadOnMeteredNetwork } from '../services/networkDownloadGuard';
import { runGuardedQuit } from '../services/quitGuard';
import {
  type AppUpdateDownloadEvent,
  type AppUpdateDownloadResult,
  applyPendingAppUpdate,
  checkAppUpdateWithNetwork,
  downloadAndInstallAppUpdate,
  getNetworkStatus,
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
  downloadAndInstall?: (
    cb: (event: AppUpdateDownloadEvent) => void
  ) => Promise<AppUpdateDownloadResult | undefined>;
}

export interface InstallUpdateOptions {
  silent?: boolean;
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
  installDeferred: boolean;
  dismissedVersion: string | null;
  notificationVisible: boolean;
  hasAutoCheckedThisSession: boolean;
  checkUpdate: (manual?: boolean) => Promise<void>;
  resetStatus: () => void;
  installUpdate: (options?: InstallUpdateOptions) => Promise<void>;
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
  installDeferred: false,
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

    if (
      state.status === 'checking' ||
      state.status === 'downloading' ||
      state.status === 'installing'
    ) {
      return;
    }

    if (!manual && state.hasAutoCheckedThisSession) {
      return;
    }

    clearUptodateResetTimer();

    const previousStatus = state.status;
    const previousUpdateInfo = state.updateInfo;
    const previousNotificationVisible = state.notificationVisible;
    const previousInstallDeferred = state.installDeferred;

    set({
      status: 'checking',
      error: null,
      progress: previousStatus === 'downloaded' ? 100 : 0,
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
        const alreadyDownloadedSameVersion =
          previousStatus === 'downloaded' && previousUpdateInfo?.version === update.version;
        const shouldShowNotification = manual ? true : dismissedVersion !== update.version;

        if (alreadyDownloadedSameVersion) {
          set({
            updateInfo: { ...previousUpdateInfo, ...update },
            status: 'downloaded',
            error: null,
            progress: 100,
            installDeferred: previousInstallDeferred,
            dismissedVersion: manual ? null : dismissedVersion,
            notificationVisible: shouldShowNotification,
          });
          return;
        }

        set({
          updateInfo: update,
          status: 'available',
          error: null,
          progress: 0,
          installDeferred: false,
          dismissedVersion: manual ? null : dismissedVersion,
          notificationVisible: shouldShowNotification,
        });

        const autoDownloadEnabled = cfg.autoDownloadUpdates ?? true;
        if (!manual && autoDownloadEnabled && dismissedVersion !== update.version) {
          void get().installUpdate({ silent: true });
        }
        return;
      }

      set({
        updateInfo: null,
        status: manual ? 'uptodate' : 'idle',
        error: null,
        progress: 0,
        installDeferred: false,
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
      const fallbackStatus: UpdateStatus =
        previousStatus === 'downloaded' && previousUpdateInfo
          ? 'downloaded'
          : previousUpdateInfo
            ? 'available'
            : manual
              ? 'idle'
              : previousStatus;

      set({
        updateInfo: previousUpdateInfo,
        status: fallbackStatus,
        error: errorMessage,
        progress: fallbackStatus === 'downloaded' ? 100 : 0,
        installDeferred: fallbackStatus === 'downloaded' ? previousInstallDeferred : false,
        notificationVisible: previousNotificationVisible,
      });

      if (manual) {
        await showUpdateError(error);
      }
    }
  },

  installUpdate: async (options: InstallUpdateOptions = {}) => {
    const silent = options.silent ?? false;
    const { updateInfo, status } = get();

    if (
      !updateInfo ||
      installInFlight ||
      status === 'downloading' ||
      status === 'installing' ||
      status === 'downloaded'
    ) {
      return;
    }

    installInFlight = true;
    try {
      if (silent) {
        let isMetered = false;
        try {
          const networkStatus = await getNetworkStatus();
          isMetered = Boolean(networkStatus?.isMetered);
        } catch {
          isMetered = false;
        }
        if (isMetered) {
          logger.info('[Updater] Skipping background auto-download on metered network');
          return;
        }
      } else {
        const allowed = await confirmDownloadOnMeteredNetwork({
          itemLabel: `Sona v${updateInfo.version}`,
        });
        if (!allowed) {
          return;
        }
      }

      set((state) => ({
        status: 'downloading',
        error: null,
        progress: 0,
        installDeferred: false,
        dismissedVersion: silent ? state.dismissedVersion : null,
        notificationVisible: true,
      }));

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

      let installDeferred = false;
      if (updateInfo.downloadAndInstall) {
        const mockResult = await updateInfo.downloadAndInstall(handleEvent);
        installDeferred = Boolean(mockResult?.installDeferred);
      } else {
        const cfg = useConfigStore.getState().config;
        const mirrorPrefs = resolveMirrorPreferencesFromConfig(cfg);
        const result = await downloadAndInstallAppUpdate(handleEvent, {
          githubMirror: mirrorPrefs.githubMirror,
          githubCustomMirrorUrl: mirrorPrefs.githubCustomMirrorUrl ?? undefined,
          proxy: cfg.networkProxy,
        });
        installDeferred = Boolean(result?.installDeferred);
      }

      set({
        status: 'downloaded',
        error: null,
        progress: 100,
        installDeferred,
      });
    } catch (error) {
      logger.error('Update installation failed:', error);
      set((state) => ({
        status: state.updateInfo ? 'available' : 'idle',
        error: extractErrorMessage(error),
        progress: 0,
        installDeferred: false,
      }));
      if (!silent) {
        await showUpdateError(error);
      }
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
        if (get().installDeferred) {
          await applyPendingAppUpdate(true);
        }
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
