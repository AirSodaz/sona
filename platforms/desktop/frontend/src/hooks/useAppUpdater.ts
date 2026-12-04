import { useShallow } from 'zustand/shallow';
import {
  type AppUpdateInfo,
  type UpdateStatus,
  useAppUpdaterStore,
} from '../stores/appUpdaterStore';

interface UseAppUpdaterReturn {
  status: UpdateStatus;
  error: string | null;
  updateInfo: AppUpdateInfo | null;
  checkUpdate: (manual?: boolean) => Promise<void>;
  resetStatus: () => void;
  installUpdate: () => Promise<void>;
  progress: number;
  notificationVisible: boolean;
  dismissNotification: () => void;
  relaunchToUpdate: () => Promise<void>;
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
      progress: state.progress,
      notificationVisible: state.notificationVisible,
      dismissNotification: state.dismissNotification,
      relaunchToUpdate: state.relaunchToUpdate,
    }))
  );
}
