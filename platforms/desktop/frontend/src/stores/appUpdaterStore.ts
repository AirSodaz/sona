import { create } from 'zustand';
import i18n from '../i18n';
import { confirmDownloadOnMeteredNetwork } from '../services/networkDownloadGuard';
import { runGuardedQuit } from '../services/quitGuard';
import {
  type AppUpdateDownloadEvent,
  type AppUpdateDownloadResult,
  applyPendingAppUpdate,
  cancelAppUpdateDownload,
  checkAppUpdateWithNetwork,
  downloadAndInstallAppUpdate,
  getNetworkStatus,
  getPendingAppUpdate,
} from '../services/tauri/network';
import { openUrl } from '../services/tauri/platform/opener';
import { relaunch } from '../services/tauri/platform/process';
import { getAppBuildInfo, getAppReleaseChannel, isUpdateSupported } from '../utils/channel';
import { buildErrorDialogViewModel, extractErrorMessage } from '../utils/errorUtils';
import { logger } from '../utils/logger';
import {
  clearPendingReleaseMetadata,
  extractNightlyBuildNumber,
  getReleasePageUrlForVersion,
  isVersionUpgrade,
  prepareReleaseNotesForStorage,
  readLastSeenAppVersion,
  readLastSeenCommitSha,
  readLastUpdateCheckAt,
  readPendingReleaseMetadata,
  readWhatsNewDismissedVersion,
  sanitizeReleaseNotes,
  writeLastSeenAppVersion,
  writeLastSeenCommitSha,
  writeLastUpdateCheckAt,
  writePendingReleaseMetadata,
  writeWhatsNewDismissedVersion,
} from '../utils/updateMetadataStorage';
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

export interface CheckUpdateOptions {
  allowRepeat?: boolean;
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
let relaunchInFlight = false;
let cancelledInstallSeq: number | null = null;
let activeInstallPromise: Promise<void> | null = null;
let activeInstallSeq = 0;
let activeCheckSeq = 0;

export function clearUptodateResetTimer(): void {
  if (uptodateResetTimer !== null) {
    clearTimeout(uptodateResetTimer);
    uptodateResetTimer = null;
  }
}

export interface ReleaseNotesModalState {
  version: string;
  body: string | null;
  date: string | null;
  source: 'update' | 'whats-new';
  /** Previous commit SHA prior to upgrading (used for nightly compare detection in whats-new). */
  fromCommitSha?: string | null;
  /** Previous nightly build number prior to upgrading (used for skipped-build detection). */
  fromBuildNumber?: string | null;
}

interface AppUpdaterState {
  status: UpdateStatus;
  error: string | null;
  updateInfo: AppUpdateInfo | null;
  progress: number;
  downloadedBytes: number;
  totalBytes: number | null;
  isVerifying: boolean;
  installDeferred: boolean;
  lastCheckedAt: number | null;
  lastApplyError: string | null;
  dismissedVersion: string | null;
  notificationVisible: boolean;
  hasAutoCheckedThisSession: boolean;
  isRelaunching: boolean;
  releaseNotesModal: ReleaseNotesModalState | null;
  checkUpdate: (manual?: boolean, options?: CheckUpdateOptions) => Promise<void>;
  hydratePendingAndWhatsNew: () => Promise<void>;
  resetStatus: () => void;
  installUpdate: (options?: InstallUpdateOptions) => Promise<void>;
  cancelDownload: () => Promise<void>;
  dismissNotification: () => void;
  openReleaseNotesModal: (target: ReleaseNotesModalState) => void;
  closeReleaseNotesModal: () => void;
  relaunchToUpdate: () => Promise<void>;
}

export async function openLatestReleasePage(version?: string | null, overrideUrl?: string | null) {
  const channel = getAppReleaseChannel();
  const url = overrideUrl?.startsWith('https://')
    ? overrideUrl
    : getReleasePageUrlForVersion(version, channel);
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
    await openLatestReleasePage(useAppUpdaterStore.getState().updateInfo?.version);
  }
}

export const useAppUpdaterStore = create<AppUpdaterState>((set, get) => ({
  status: 'idle',
  error: null,
  updateInfo: null,
  progress: 0,
  downloadedBytes: 0,
  totalBytes: null,
  isVerifying: false,
  installDeferred: false,
  lastCheckedAt: readLastUpdateCheckAt(),
  lastApplyError: null,
  dismissedVersion: null,
  notificationVisible: false,
  hasAutoCheckedThisSession: false,
  isRelaunching: false,
  releaseNotesModal: null,

  resetStatus: () => {
    clearUptodateResetTimer();
    if (get().status === 'uptodate') {
      set({ status: 'idle' });
    }
  },

  hydratePendingAndWhatsNew: async () => {
    const buildInfo = getAppBuildInfo();
    const channel = buildInfo.channel;
    const currentVersion = channel === 'nightly' ? buildInfo.displayVersion : buildInfo.semver;
    const lastSeenVersion = readLastSeenAppVersion();
    const lastSeenCommitSha = readLastSeenCommitSha();
    const cachedMeta = readPendingReleaseMetadata();
    const dismissedWhatsNew = readWhatsNewDismissedVersion();

    if (lastSeenVersion && isVersionUpgrade(lastSeenVersion, currentVersion, channel)) {
      const normalizedCurrent = currentVersion.replace(/^[vV]/, '');
      const matchingMeta =
        cachedMeta && cachedMeta.version.replace(/^[vV]/, '') === normalizedCurrent
          ? cachedMeta
          : { version: currentVersion, body: null, date: null };
      const cleanNotes = sanitizeReleaseNotes(matchingMeta.body);
      if (dismissedWhatsNew !== currentVersion) {
        if (cleanNotes) {
          const modalState: ReleaseNotesModalState = {
            version: currentVersion,
            body: matchingMeta.body,
            date: matchingMeta.date,
            source: 'whats-new',
          };
          if (channel === 'nightly') {
            if (lastSeenCommitSha) {
              modalState.fromCommitSha = lastSeenCommitSha;
            }
            const prevBuild = extractNightlyBuildNumber(lastSeenVersion);
            if (prevBuild) {
              modalState.fromBuildNumber = prevBuild;
            }
          }
          set({ releaseNotesModal: modalState });
        } else {
          // Never pop up an empty modal when release notes are absent or placeholders.
          writeWhatsNewDismissedVersion(currentVersion);
        }
      }
      clearPendingReleaseMetadata();
    }
    writeLastSeenAppVersion(currentVersion);
    if (buildInfo.commitSha && buildInfo.commitSha !== 'unknown') {
      writeLastSeenCommitSha(buildInfo.commitSha);
    }

    if (!isUpdateSupported(getAppReleaseChannel())) {
      return;
    }

    try {
      const pending = await getPendingAppUpdate();
      if (!pending?.version) {
        return;
      }
      const current = get();
      if (
        installInFlight ||
        relaunchInFlight ||
        current.status === 'checking' ||
        current.status === 'downloading' ||
        current.status === 'installing'
      ) {
        return;
      }
      set({
        status: 'downloaded',
        progress: 100,
        downloadedBytes: 0,
        totalBytes: null,
        isVerifying: false,
        installDeferred: Boolean(pending.installDeferred),
        lastApplyError: pending.lastApplyError ?? null,
        updateInfo: {
          version: pending.version,
          currentVersion: pending.currentVersion,
          date: pending.date ?? null,
          body: pending.body ?? null,
        },
        notificationVisible: true,
      });
    } catch (error) {
      logger.warn('[Updater] Failed to restore pending update:', error);
    }
  },

  checkUpdate: async (manual = false, options: CheckUpdateOptions = {}) => {
    if (!isUpdateSupported(getAppReleaseChannel())) {
      return;
    }

    const allowRepeat = options.allowRepeat ?? false;
    const state = get();

    if (
      installInFlight ||
      relaunchInFlight ||
      state.status === 'checking' ||
      state.status === 'downloading' ||
      state.status === 'installing' ||
      (!manual && state.status === 'downloaded')
    ) {
      return;
    }

    if (!manual && !allowRepeat && state.hasAutoCheckedThisSession) {
      return;
    }

    clearUptodateResetTimer();

    const runCheckSeq = ++activeCheckSeq;
    const previousStatus = state.status;
    const previousUpdateInfo = state.updateInfo;
    const previousNotificationVisible = state.notificationVisible;
    const previousInstallDeferred = state.installDeferred;
    const previousLastApplyError = state.lastApplyError;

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
      const current = get();
      if (
        runCheckSeq !== activeCheckSeq ||
        installInFlight ||
        relaunchInFlight ||
        current.status === 'downloading' ||
        current.status === 'installing' ||
        (current.status === 'downloaded' && previousStatus !== 'downloaded')
      ) {
        return;
      }
      const checkedAt = Date.now();
      writeLastUpdateCheckAt(checkedAt);

      if (result.available && result.version) {
        const update: AppUpdateInfo = {
          version: result.version,
          currentVersion: result.currentVersion,
          date: result.date ?? null,
          body: result.body ?? null,
        };
        writePendingReleaseMetadata({
          version: update.version,
          body: prepareReleaseNotesForStorage(update.body),
          date: update.date ?? null,
        });

        const dismissedVersion = get().dismissedVersion;
        const alreadyDownloadedSameVersion =
          Boolean(result.alreadyStaged) ||
          (previousStatus === 'downloaded' && previousUpdateInfo?.version === update.version);
        const shouldShowNotification = manual ? true : dismissedVersion !== update.version;

        if (alreadyDownloadedSameVersion) {
          set({
            updateInfo:
              previousUpdateInfo?.version === update.version
                ? { ...previousUpdateInfo, ...update }
                : update,
            status: 'downloaded',
            error: null,
            progress: 100,
            installDeferred: result.alreadyStaged ? true : previousInstallDeferred,
            lastCheckedAt: checkedAt,
            lastApplyError:
              result.alreadyStaged !== undefined
                ? (result.lastApplyError ?? null)
                : previousLastApplyError,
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
          downloadedBytes: 0,
          totalBytes: null,
          isVerifying: false,
          installDeferred: false,
          lastCheckedAt: checkedAt,
          lastApplyError: null,
          dismissedVersion: manual ? null : dismissedVersion,
          notificationVisible: shouldShowNotification,
        });

        const autoDownloadEnabled = useConfigStore.getState().config.autoDownloadUpdates ?? true;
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
        downloadedBytes: 0,
        totalBytes: null,
        isVerifying: false,
        installDeferred: false,
        lastCheckedAt: checkedAt,
        lastApplyError: null,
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
      const current = get();
      if (
        runCheckSeq !== activeCheckSeq ||
        installInFlight ||
        relaunchInFlight ||
        current.status === 'downloading' ||
        current.status === 'installing' ||
        (current.status === 'downloaded' && previousStatus !== 'downloaded')
      ) {
        return;
      }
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
        lastApplyError: fallbackStatus === 'downloaded' ? previousLastApplyError : null,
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
      relaunchInFlight ||
      status === 'checking' ||
      status === 'downloading' ||
      status === 'installing' ||
      status === 'downloaded'
    ) {
      return;
    }

    installInFlight = true;
    const runId = ++activeInstallSeq;
    const isRunCancelled = () => cancelledInstallSeq === runId;
    const runPromise = (async () => {
      try {
        if (silent) {
          const policy = useConfigStore.getState?.()?.config?.meteredDownloadPolicy ?? 'ask';
          if (policy !== 'allow') {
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
          downloadedBytes: 0,
          totalBytes: null,
          isVerifying: false,
          installDeferred: false,
          lastApplyError: null,
          dismissedVersion: silent ? state.dismissedVersion : null,
          notificationVisible: true,
        }));

        const handleEvent = (event: AppUpdateDownloadEvent) => {
          if (isRunCancelled()) {
            return;
          }
          if (event.event === 'Started') {
            set({
              downloadedBytes: 0,
              totalBytes: event.data.contentLength ?? null,
              progress: 0,
              isVerifying: false,
            });
            return;
          }

          if (event.event === 'Progress') {
            const total =
              event.data.totalBytes && event.data.totalBytes > 0 ? event.data.totalBytes : null;
            const downloaded = Math.max(0, event.data.downloadedBytes);
            const progress = total ? Math.min(100, Math.round((downloaded / total) * 100)) : 0;
            set({
              downloadedBytes: downloaded,
              totalBytes: total,
              progress,
              isVerifying: false,
            });
            return;
          }

          if (event.event === 'Verifying') {
            set({
              isVerifying: true,
            });
            return;
          }

          set({
            isVerifying: false,
            status: 'installing',
          });
        };

        let result: AppUpdateDownloadResult | undefined;
        if (updateInfo.downloadAndInstall) {
          result = await updateInfo.downloadAndInstall(handleEvent);
        } else {
          const cfg = useConfigStore.getState().config;
          const mirrorPrefs = resolveMirrorPreferencesFromConfig(cfg);
          result = await downloadAndInstallAppUpdate(handleEvent, {
            githubMirror: mirrorPrefs.githubMirror,
            githubCustomMirrorUrl: mirrorPrefs.githubCustomMirrorUrl ?? undefined,
            proxy: cfg.networkProxy,
          });
        }

        const didCancel = result ? Boolean(result.cancelled) : isRunCancelled();
        if (didCancel) {
          set((state) => ({
            status: state.updateInfo ? 'available' : 'idle',
            error: null,
            progress: 0,
            downloadedBytes: 0,
            totalBytes: null,
            isVerifying: false,
            installDeferred: false,
          }));
          return;
        }

        set({
          status: 'downloaded',
          error: null,
          progress: 100,
          isVerifying: false,
          installDeferred: Boolean(result?.installDeferred),
          lastApplyError: null,
        });
      } catch (error) {
        if (isRunCancelled()) {
          set((state) => ({
            status: state.updateInfo ? 'available' : 'idle',
            error: null,
            progress: 0,
            downloadedBytes: 0,
            totalBytes: null,
            isVerifying: false,
            installDeferred: false,
          }));
          return;
        }
        logger.error('Update installation failed:', error);
        set((state) => ({
          status: state.updateInfo ? 'available' : 'idle',
          error: extractErrorMessage(error),
          progress: 0,
          downloadedBytes: 0,
          totalBytes: null,
          isVerifying: false,
          installDeferred: false,
        }));
        if (!silent) {
          await showUpdateError(error);
        }
      } finally {
        installInFlight = false;
        if (cancelledInstallSeq === runId) {
          cancelledInstallSeq = null;
        }
        if (activeInstallSeq === runId) {
          activeInstallPromise = null;
        }
      }
    })();
    activeInstallPromise = runPromise;
    await runPromise;
  },

  cancelDownload: async () => {
    if (get().status !== 'downloading' || get().isVerifying) {
      return;
    }
    const targetSeq = activeInstallSeq;
    const targetPromise = activeInstallPromise;
    let cancelled = false;
    try {
      cancelled = await cancelAppUpdateDownload();
    } catch (error) {
      logger.warn('[Updater] Failed to cancel download:', error);
      return;
    }
    if (!cancelled) {
      // Backend already entered verifying/staging or download ended; do not roll back UI state.
      return;
    }
    if (activeInstallSeq !== targetSeq) {
      // Original download already settled and a newer download has started.
      return;
    }
    cancelledInstallSeq = targetSeq;
    if (targetPromise) {
      await targetPromise.catch(() => undefined);
      // Let installUpdate apply the authoritative backend outcome.
      return;
    }
    cancelledInstallSeq = null;
    set((state) => ({
      status: state.updateInfo ? 'available' : 'idle',
      error: null,
      progress: 0,
      downloadedBytes: 0,
      totalBytes: null,
      isVerifying: false,
      installDeferred: false,
    }));
  },

  dismissNotification: () => {
    const { dismissedVersion, updateInfo } = get();
    set({
      dismissedVersion: updateInfo?.version ?? dismissedVersion,
      notificationVisible: false,
    });
  },

  openReleaseNotesModal: (target) => {
    set({ releaseNotesModal: target });
  },

  closeReleaseNotesModal: () => {
    const current = get().releaseNotesModal;
    if (current?.source === 'whats-new') {
      writeWhatsNewDismissedVersion(current.version);
    }
    set({ releaseNotesModal: null });
  },

  relaunchToUpdate: async () => {
    if (relaunchInFlight) {
      return;
    }
    const shouldApplyDeferred = get().installDeferred;
    relaunchInFlight = true;
    set({ isRelaunching: true });
    try {
      await runGuardedQuit(async () => {
        // Clear previous error only after user confirms quitting and install actually begins.
        set({ lastApplyError: null });
        if (shouldApplyDeferred) {
          await applyPendingAppUpdate(true);
        }
        await relaunch();
      });
    } catch (error) {
      logger.error('Update relaunch failed:', error);
      const message = extractErrorMessage(error);
      if (message === 'No staged update is available to install.') {
        set((state) => ({
          status: state.updateInfo ? 'available' : 'idle',
          installDeferred: false,
          progress: 0,
          downloadedBytes: 0,
          totalBytes: null,
          isVerifying: false,
          error: message,
          lastApplyError: null,
        }));
      } else {
        set({
          error: message,
          lastApplyError: message,
        });
      }
      await showUpdateError(error);
    } finally {
      relaunchInFlight = false;
      set({ isRelaunching: false });
    }
  },
}));
