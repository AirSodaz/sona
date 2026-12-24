import { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { forceExitWithGuard } from '../services/quitGuard';
import { updateTrayMenu } from '../services/tauri/app';
import { stopMicrophoneCapture, stopSystemAudioCapture } from '../services/tauri/audio';
import { TauriEvent } from '../services/tauri/events';
import { listen, type UnlistenFn } from '../services/tauri/platform/events';
import { stopLiveTranscription, stopNativeLiveTranscription } from '../services/tauri/recognizer';
import { useAppUpdaterStore } from '../stores/appUpdaterStore';
import { stopActiveRecording } from '../stores/transcriptCoordinator';
import { useTranscriptRuntimeStore } from '../stores/transcriptRuntimeStore';
import { useTranscriptStore } from '../stores/transcriptStore';
import type { SettingsTab } from '../types/settings';
import { logger } from '../utils/logger';

/**
 * Hook to handle system tray events.
 *
 * Routes tray actions into the existing settings, caption, updater, and quit flows.
 */
export function useTrayHandling(
  setIsSettingsOpen: (open: boolean) => void,
  setSettingsInitialTab: (tab: SettingsTab) => void
) {
  const { t, i18n } = useTranslation();
  const isCaptionMode = useTranscriptRuntimeStore((state) => state.isCaptionMode);
  const updateStatus = useAppUpdaterStore((state) => state.status);
  const updateVersion = useAppUpdaterStore((state) => state.updateInfo?.version ?? null);

  const callbacksRef = useRef({ setIsSettingsOpen, setSettingsInitialTab });
  callbacksRef.current = { setIsSettingsOpen, setSettingsInitialTab };
  const trayUpdateSeqRef = useRef(0);
  const trayUpdateChainRef = useRef<Promise<void>>(Promise.resolve());

  // Serialize tray menu updates so rapid locale/caption transitions never resolve out of order.
  useEffect(() => {
    if (!i18n.language) return;
    const seq = ++trayUpdateSeqRef.current;
    const updatesText =
      updateStatus === 'downloaded' && updateVersion
        ? t('tray.restart_to_update', {
            version: updateVersion,
            defaultValue: `Restart to update (v${updateVersion})`,
          })
        : t('tray.check_updates');
    const request = {
      showText: t('tray.show'),
      settingsText: t('tray.settings'),
      updatesText,
      quitText: t('tray.quit'),
      captionText: t('tray.live_caption'),
      captionChecked: isCaptionMode,
      disconnectAgentText: t('tray.disconnect_agent'),
      stopRecordingText: t('tray.stop_recording'),
      // Pass template text with placeholder unexpanded so Rust formats live state transitions
      statusLabelText: t('tray.status_label', { status: '{{status}}' }),
      statusIdleText: t('tray.status_idle'),
      statusRecordingText: t('tray.status_recording'),
      statusAgentConnectedText: t('tray.status_agent_connected'),
    };

    trayUpdateChainRef.current = trayUpdateChainRef.current
      .then(async () => {
        if (seq !== trayUpdateSeqRef.current) return;
        await updateTrayMenu(request);
      })
      .catch((err) => {
        logger.warn('Failed to update tray menu language:', err);
      });
  }, [i18n.language, t, isCaptionMode, updateStatus, updateVersion]);

  useEffect(() => {
    let isMounted = true;
    const unlistenFunctions: UnlistenFn[] = [];

    const setupListeners = async () => {
      try {
        const unlistenOpenSettings = await listen(TauriEvent.tray.openSettings, () => {
          if (!isMounted) return;
          callbacksRef.current.setSettingsInitialTab('general');
          callbacksRef.current.setIsSettingsOpen(true);
        });
        if (isMounted) unlistenFunctions.push(unlistenOpenSettings);
        else unlistenOpenSettings();

        const unlistenToggleCaption = await listen(TauriEvent.tray.toggleCaption, () => {
          if (!isMounted) return;
          const runtimeStore = useTranscriptRuntimeStore.getState();
          runtimeStore.setIsCaptionMode(!runtimeStore.isCaptionMode);
        });
        if (isMounted) unlistenFunctions.push(unlistenToggleCaption);
        else unlistenToggleCaption();

        const unlistenCheckUpdates = await listen(TauriEvent.tray.checkUpdates, () => {
          if (!isMounted) return;
          const updater = useAppUpdaterStore.getState();
          if (updater.status === 'downloaded') {
            void updater.relaunchToUpdate();
            return;
          }
          callbacksRef.current.setSettingsInitialTab('about');
          callbacksRef.current.setIsSettingsOpen(true);
          void updater.checkUpdate(true);
        });
        if (isMounted) unlistenFunctions.push(unlistenCheckUpdates);
        else unlistenCheckUpdates();

        const unlistenRequestQuit = await listen(TauriEvent.tray.requestQuit, async () => {
          if (!isMounted) return;
          try {
            await forceExitWithGuard();
          } catch (error) {
            logger.error('Failed to handle quit request:', error);
          }
        });
        if (isMounted) unlistenFunctions.push(unlistenRequestQuit);
        else unlistenRequestQuit();
        const unlistenStopRecording = await listen(TauriEvent.tray.stopRecording, async () => {
          if (!isMounted) return;
          logger.info('[Tray] Received tray-stop-recording event, cleanly stopping UI recording');
          const stopped = await stopActiveRecording();
          if (!stopped) {
            if (useTranscriptStore.getState().isRecording) {
              const targets = ['record'];
              await Promise.allSettled(
                targets.flatMap((id) => [
                  stopMicrophoneCapture(id).catch((error) => {
                    logger.error('[Tray] Failed to fallback stop microphone capture:', error);
                  }),
                  stopSystemAudioCapture(id).catch((error) => {
                    logger.error('[Tray] Failed to fallback stop system audio capture:', error);
                  }),
                  stopNativeLiveTranscription(id, 'microphone').catch((err) => {
                    logger.warn('[Tray] Fallback stop live transcription failed:', err);
                  }),
                  stopNativeLiveTranscription(id, 'system').catch((err) => {
                    logger.warn('[Tray] Fallback stop live transcription failed:', err);
                  }),
                  stopLiveTranscription(id).catch((err) => {
                    logger.warn('[Tray] Fallback stop live transcription failed:', err);
                  }),
                ])
              );
            }
            useTranscriptStore.getState().setIsRecording(false);
            useTranscriptStore.getState().setIsPaused(false);
            useTranscriptStore.getState().setRecordingSessionId(null);
          }
        });
        if (isMounted) unlistenFunctions.push(unlistenStopRecording);
        else unlistenStopRecording();
      } catch (error) {
        logger.error('Failed to setup tray listeners:', error);
      }
    };

    setupListeners();

    return () => {
      isMounted = false;
      unlistenFunctions.forEach((fn) => {
        fn();
      });
    };
  }, []);
}
