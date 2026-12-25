import { useEffect, useRef } from 'react';
import { useAppUpdaterStore } from '../stores/appUpdaterStore';
import { useConfigStore } from '../stores/configStore';

export const AUTO_UPDATE_CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;

function canRunAutoUpdateCheck(): boolean {
  const state = useAppUpdaterStore.getState();
  return state.status !== 'downloaded' && !state.isRelaunching;
}

export function useAutoUpdateCheck(isLoaded: boolean) {
  const autoCheckUpdates = useConfigStore((state) => state.config.autoCheckUpdates ?? true);
  const checkUpdate = useAppUpdaterStore((state) => state.checkUpdate);
  const hydratePendingAndWhatsNew = useAppUpdaterStore((state) => state.hydratePendingAndWhatsNew);
  const hydrationPromiseRef = useRef<Promise<void> | null>(null);

  useEffect(() => {
    if (!isLoaded) {
      hydrationPromiseRef.current = null;
      return;
    }
    hydrationPromiseRef.current = hydratePendingAndWhatsNew();
  }, [hydratePendingAndWhatsNew, isLoaded]);

  useEffect(() => {
    if (!isLoaded || !autoCheckUpdates) {
      return;
    }

    let cancelled = false;
    let startupTimer: number | undefined;
    let periodicTimer: number | undefined;

    const maybeCheckIfStale = () => {
      const runIfStale = () => {
        if (cancelled || !canRunAutoUpdateCheck()) {
          return;
        }
        const lastCheckedAt = useAppUpdaterStore.getState().lastCheckedAt ?? 0;
        if (Date.now() - lastCheckedAt >= AUTO_UPDATE_CHECK_INTERVAL_MS) {
          void checkUpdate(false, { allowRepeat: true });
        }
      };
      const pendingHydration = hydrationPromiseRef.current;
      if (pendingHydration) {
        void pendingHydration.catch(() => undefined).finally(runIfStale);
      } else {
        runIfStale();
      }
    };

    const scheduleNextPeriodicCheck = () => {
      if (cancelled) {
        return;
      }
      if (periodicTimer !== undefined) {
        window.clearTimeout(periodicTimer);
      }
      // Re-arm after the async check settles so the next tick aligns with lastCheckedAt
      // instead of firing early and slipping to the 12-hour mark.
      periodicTimer = window.setTimeout(() => {
        if (cancelled) {
          return;
        }
        const run = async () => {
          if (!canRunAutoUpdateCheck()) {
            return;
          }
          const lastCheckedAt = useAppUpdaterStore.getState().lastCheckedAt ?? 0;
          if (Date.now() - lastCheckedAt >= AUTO_UPDATE_CHECK_INTERVAL_MS) {
            await checkUpdate(false, { allowRepeat: true });
          }
        };
        void run()
          .catch(() => undefined)
          .finally(scheduleNextPeriodicCheck);
      }, AUTO_UPDATE_CHECK_INTERVAL_MS);
    };

    const scheduleStartupCheck = () => {
      if (cancelled) {
        return;
      }
      startupTimer = window.setTimeout(() => {
        const state = useAppUpdaterStore.getState();
        const initialCheck =
          !state.hasAutoCheckedThisSession && canRunAutoUpdateCheck()
            ? checkUpdate(false)
            : Promise.resolve();
        void initialCheck.catch(() => undefined).finally(scheduleNextPeriodicCheck);
      }, 5000);
    };

    const hydration = hydrationPromiseRef.current;
    if (hydration) {
      void hydration.catch(() => undefined).finally(scheduleStartupCheck);
    } else {
      scheduleStartupCheck();
    }

    const handleVisibilityChange = () => {
      if (document.visibilityState === 'visible') {
        maybeCheckIfStale();
      }
    };

    window.addEventListener('online', maybeCheckIfStale);
    document.addEventListener('visibilitychange', handleVisibilityChange);

    return () => {
      cancelled = true;
      if (startupTimer !== undefined) {
        window.clearTimeout(startupTimer);
      }
      if (periodicTimer !== undefined) {
        window.clearTimeout(periodicTimer);
      }
      window.removeEventListener('online', maybeCheckIfStale);
      document.removeEventListener('visibilitychange', handleVisibilityChange);
    };
  }, [autoCheckUpdates, checkUpdate, isLoaded]);
}
