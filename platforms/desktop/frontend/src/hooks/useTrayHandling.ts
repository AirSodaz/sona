import { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { forceExitWithGuard } from '../services/quitGuard';
import { updateTrayMenu } from '../services/tauri/app';
import { stopMicrophoneCapture, stopSystemAudioCapture } from '../services/tauri/audio';
import { TauriEvent } from '../services/tauri/events';
import { listen, type UnlistenFn } from '../services/tauri/platform/events';
import { stopLiveTranscription, stopNativeLiveTranscription } from '../services/tauri/recognizer';
import { useAppUpdaterStore } from '../stores/appUpdaterStore';
import { isAnyDialogOpen, useDialogStore } from '../stores/dialogStore';
import { useOnboardingStore } from '../stores/onboardingStore';
import { stopActiveRecording } from '../stores/transcriptCoordinator';
import { useTranscriptRuntimeStore } from '../stores/transcriptRuntimeStore';
import { useTranscriptStore } from '../stores/transcriptStore';
import type { SettingsTab } from '../types/settings';
import type { AppMode } from '../types/transcript';
import { requestBatchImportPicker } from '../utils/batchImportTrigger';
import { logger } from '../utils/logger';
import { isMacPlatform } from '../utils/platform';

const APP_NAME = 'Sona';

function isValidAppMode(value: unknown): value is AppMode {
  return value === 'create' || value === 'projects' || value === 'tools';
}

function isBlockingOverlayOpen(): boolean {
  return (
    useOnboardingStore.getState().isOpen ||
    isAnyDialogOpen() ||
    Boolean(
      document.querySelector('.settings-overlay, .panel-modal-overlay, .shared-modal-overlay')
    )
  );
}

/**
 * Hook to handle system tray and macOS application menu events.
 *
 * Routes tray and menu actions into the existing settings, navigation, import,
 * caption, updater, and quit flows.
 */
export function useTrayHandling(
  setIsSettingsOpen: (open: boolean) => void,
  setSettingsInitialTab: (tab: SettingsTab) => void
) {
  const { t, i18n } = useTranslation();
  const mode = useTranscriptRuntimeStore((state) => state.mode);
  const isCaptionMode = useTranscriptRuntimeStore((state) => state.isCaptionMode);
  const updateReadyVersion = useAppUpdaterStore((state) =>
    state.status === 'downloaded' ? (state.updateInfo?.version ?? null) : null
  );

  const callbacksRef = useRef({ setIsSettingsOpen, setSettingsInitialTab });
  callbacksRef.current = { setIsSettingsOpen, setSettingsInitialTab };
  const tRef = useRef(t);
  tRef.current = t;
  const trayUpdateSeqRef = useRef(0);
  const trayUpdateChainRef = useRef<Promise<void>>(Promise.resolve());

  // Serialize menu updates so rapid locale/mode/caption transitions never resolve out of order.
  useEffect(() => {
    if (!i18n.language) return;
    const seq = ++trayUpdateSeqRef.current;
    const updatesText = updateReadyVersion
      ? t('tray.restart_to_update', {
          version: updateReadyVersion,
          defaultValue: `Restart to update (v${updateReadyVersion})`,
        })
      : t('tray.check_updates');
    const macosAppMenu = isMacPlatform()
      ? {
          fileMenuTitle: t('menu.file'),
          editMenuTitle: t('menu.edit'),
          viewMenuTitle: t('menu.view'),
          windowMenuTitle: t('menu.window'),
          helpMenuTitle: t('menu.help'),
          aboutText: t('menu.about', { app: APP_NAME }),
          updatesText: updateReadyVersion
            ? updatesText
            : t('menu.check_updates', { defaultValue: 'Check for Updates…' }),
          settingsText: t('menu.settings', { defaultValue: 'Settings…' }),
          servicesText: t('menu.services', { defaultValue: 'Services' }),
          hideText: t('menu.hide', { app: APP_NAME }),
          hideOthersText: t('menu.hide_others', { defaultValue: 'Hide Others' }),
          showAllText: t('menu.show_all', { defaultValue: 'Show All' }),
          quitText: t('menu.quit', { app: APP_NAME }),
          newText: t('menu.new_recording', { defaultValue: 'New Recording' }),
          importText: t('menu.import_media', { defaultValue: 'Import Audio/Video…' }),
          closeWindowText: t('menu.close_window', { defaultValue: 'Close Window' }),
          undoText: t('menu.undo', { defaultValue: 'Undo' }),
          redoText: t('menu.redo', { defaultValue: 'Redo' }),
          cutText: t('common.cut'),
          copyText: t('common.copy'),
          pasteText: t('common.paste'),
          selectAllText: t('common.select_all'),
          modeCreateText: t('panel.create'),
          modeProjectsText: t('panel.projects'),
          modeToolsText: t('panel.tools'),
          captionText: t('tray.live_caption'),
          fullscreenText: t('menu.fullscreen', { defaultValue: 'Enter Full Screen' }),
          activeMode: mode,
          minimizeText: t('menu.minimize', { defaultValue: 'Minimize' }),
          zoomText: t('menu.zoom', { defaultValue: 'Zoom' }),
          bringAllToFrontText: t('menu.bring_all_to_front', {
            defaultValue: 'Bring All to Front',
          }),
          githubText: t('menu.github', { app: APP_NAME }),
          openLogsText: t('settings.about_open_logs'),
          noticesText: t('menu.notices'),
        }
      : undefined;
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
      ...(macosAppMenu ? { macosAppMenu } : {}),
    };

    trayUpdateChainRef.current = trayUpdateChainRef.current
      .then(async () => {
        if (seq !== trayUpdateSeqRef.current) return;
        await updateTrayMenu(request);
      })
      .catch((err) => {
        logger.warn('Failed to update tray menu language:', err);
      });
  }, [i18n.language, t, mode, isCaptionMode, updateReadyVersion]);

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

        const unlistenFileNew = await listen(TauriEvent.tray.fileNew, async () => {
          if (!isMounted || isBlockingOverlayOpen()) return;
          const runtimeStore = useTranscriptRuntimeStore.getState();
          const transcriptState = useTranscriptStore.getState();
          const isBusyRecording =
            transcriptState.isRecording ||
            transcriptState.isAgentRecording ||
            Boolean(transcriptState.recordingSessionId);
          runtimeStore.setMode('create');
          if (isBusyRecording) {
            transcriptState.setIngestionFocus('live');
            return;
          }

          const targetLiveSessionId = transcriptState.createLiveSessionId || 'default';
          const targetSession = transcriptState.sessions[targetLiveSessionId];
          const hasDraftContent = Boolean(
            targetSession &&
              (targetSession.segments.length > 0 ||
                targetSession.audioUrl ||
                targetSession.sourceHistoryId ||
                targetSession.title.trim().length > 0)
          );
          transcriptState.setIngestionFocus('live');

          if (hasDraftContent) {
            const confirmed = await useDialogStore
              .getState()
              .confirm(tRef.current('menu.new_recording_confirm_message'), {
                title: tRef.current('menu.new_recording_confirm_title'),
                variant: 'warning',
                confirmLabel: tRef.current('menu.new_recording_confirm_action'),
              });
            if (!confirmed || !isMounted) return;
          }

          const latest = useTranscriptStore.getState();
          if (
            latest.isRecording ||
            latest.isAgentRecording ||
            latest.recordingSessionId === targetLiveSessionId
          ) {
            return;
          }
          latest.clearTranscriptSession(targetLiveSessionId, { clearAudio: true, title: '' });
        });
        if (isMounted) unlistenFunctions.push(unlistenFileNew);
        else unlistenFileNew();

        const unlistenFileImport = await listen(TauriEvent.tray.fileImport, () => {
          if (!isMounted || isBlockingOverlayOpen()) return;
          useTranscriptRuntimeStore.getState().setMode('create');
          useTranscriptStore.getState().setIngestionFocus('batch');
          requestBatchImportPicker();
        });
        if (isMounted) unlistenFunctions.push(unlistenFileImport);
        else unlistenFileImport();

        const unlistenViewMode = await listen<unknown>(TauriEvent.tray.viewMode, (event) => {
          if (!isMounted || isBlockingOverlayOpen()) return;
          if (!isValidAppMode(event.payload)) return;
          if (
            document.activeElement instanceof HTMLElement &&
            document.activeElement.isContentEditable
          ) {
            document.activeElement.blur();
          }
          useTranscriptRuntimeStore.getState().setMode(event.payload);
        });
        if (isMounted) unlistenFunctions.push(unlistenViewMode);
        else unlistenViewMode();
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
