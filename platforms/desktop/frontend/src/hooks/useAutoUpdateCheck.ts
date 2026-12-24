import { useEffect } from 'react';
import { useAppUpdaterStore } from '../stores/appUpdaterStore';
import { useConfigStore } from '../stores/configStore';

export const AUTO_UPDATE_CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;

export function useAutoUpdateCheck(isLoaded: boolean) {
  const autoCheckUpdates = useConfigStore((state) => state.config.autoCheckUpdates ?? true);
  const checkUpdate = useAppUpdaterStore((state) => state.checkUpdate);
  const hydratePendingAndWhatsNew = useAppUpdaterStore((state) => state.hydratePendingAndWhatsNew);

  useEffect(() => {
    if (!isLoaded) {
      return;
    }
    void hydratePendingAndWhatsNew();
  }, [hydratePendingAndWhatsNew, isLoaded]);

  useEffect(() => {
    if (!isLoaded || !autoCheckUpdates) {
      return;
    }

    const startupTimer = window.setTimeout(() => {
      const state = useAppUpdaterStore.getState();
      if (!state.hasAutoCheckedThisSession && state.status !== 'downloaded') {
        void checkUpdate(false);
      }
    }, 5000);

    const intervalId = window.setInterval(() => {
      void checkUpdate(false, { allowRepeat: true });
    }, AUTO_UPDATE_CHECK_INTERVAL_MS);

    const maybeCheckIfStale = () => {
      const lastCheckedAt = useAppUpdaterStore.getState().lastCheckedAt ?? 0;
      if (Date.now() - lastCheckedAt >= AUTO_UPDATE_CHECK_INTERVAL_MS) {
        void checkUpdate(false, { allowRepeat: true });
      }
    };

    const handleVisibilityChange = () => {
      if (document.visibilityState === 'visible') {
        maybeCheckIfStale();
      }
    };

    window.addEventListener('online', maybeCheckIfStale);
    document.addEventListener('visibilitychange', handleVisibilityChange);

    return () => {
      window.clearTimeout(startupTimer);
      window.clearInterval(intervalId);
      window.removeEventListener('online', maybeCheckIfStale);
      document.removeEventListener('visibilitychange', handleVisibilityChange);
    };
  }, [autoCheckUpdates, checkUpdate, isLoaded]);
}
