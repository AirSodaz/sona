import { useShallow } from 'zustand/shallow';
import {
  type AppUpdateInfo,
  type CheckUpdateOptions,
  type InstallUpdateOptions,
  type ReleaseNotesModalState,
  type UpdateStatus,
  useAppUpdaterStore,
} from '../stores/appUpdaterStore';
import type { CachedReleaseMetadata } from '../utils/updateMetadataStorage';

interface UseAppUpdaterReturn {
  status: UpdateStatus;
  error: string | null;
  updateInfo: AppUpdateInfo | null;
  checkUpdate: (manual?: boolean, options?: CheckUpdateOptions) => Promise<void>;
  resetStatus: () => void;
  installUpdate: (options?: InstallUpdateOptions) => Promise<void>;
  cancelDownload: () => Promise<void>;
  progress: number;
  downloadedBytes: number;
  totalBytes: number | null;
  isVerifying: boolean;
  lastCheckedAt: number | null;
  lastApplyError: string | null;
  notificationVisible: boolean;
  dismissNotification: () => void;
  relaunchToUpdate: () => Promise<void>;
  whatsNew: CachedReleaseMetadata | null;
  whatsNewVisible: boolean;
  dismissWhatsNew: () => void;
  releaseNotesModal: ReleaseNotesModalState | null;
  openReleaseNotesModal: (target: ReleaseNotesModalState) => void;
  closeReleaseNotesModal: () => void;
}

export function useAppUpdater(): UseAppUpdaterReturn {
  return useAppUpdaterStore(
    useShallow((state) => ({
      status: state.status,
      error: state.error,
      updateInfo: state.updateInfo,
      checkUpdate: state.checkUpdate,
      resetStatus: state.resetStatus,
      installUpdate: state.installUpdate,
      cancelDownload: state.cancelDownload,
      progress: state.progress,
      downloadedBytes: state.downloadedBytes,
      totalBytes: state.totalBytes,
      isVerifying: state.isVerifying,
      lastCheckedAt: state.lastCheckedAt,
      lastApplyError: state.lastApplyError,
      notificationVisible: state.notificationVisible,
      dismissNotification: state.dismissNotification,
      relaunchToUpdate: state.relaunchToUpdate,
      whatsNew: state.whatsNew,
      whatsNewVisible: state.whatsNewVisible,
      dismissWhatsNew: state.dismissWhatsNew,
      releaseNotesModal: state.releaseNotesModal,
      openReleaseNotesModal: state.openReleaseNotesModal,
      closeReleaseNotesModal: state.closeReleaseNotesModal,
    }))
  );
}
