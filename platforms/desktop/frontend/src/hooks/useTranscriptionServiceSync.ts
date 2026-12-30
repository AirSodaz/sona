import { useEffect, useMemo } from 'react';
import {
  isAsrRequestConfigured,
  resolveAsrTranscriptionRequest,
} from '../services/asrConfigService';
import {
  flushConfigPersistence,
  hasPendingConfigPersistence,
} from '../services/configPersistenceService';
import {
  captionTranscriptionService,
  transcriptionService,
} from '../services/transcriptionService';
import { useConfigStore } from '../stores/configStore';
import { useProjectStore } from '../stores/projectStore';
import { useTranscriptRuntimeStore } from '../stores/transcriptRuntimeStore';
import { logger } from '../utils/logger';
import { getScenarioLanguage } from '../utils/scenarioModels';

export function useTranscriptionServiceSync() {
  const config = useConfigStore((state) => state.config);
  const activeProjectId = useProjectStore((state) => state.activeProjectId);
  const isRecording = useTranscriptRuntimeStore((state) => state.isRecording);

  const liveAsr = useMemo(() => resolveAsrTranscriptionRequest(config, 'live'), [config]);
  const captionAsr = useMemo(() => resolveAsrTranscriptionRequest(config, 'caption'), [config]);
  const liveLanguage = getScenarioLanguage(config, 'live');
  const enableITN = config.enableITN ?? false;
  const keepLiveAsrResident = config.keepLiveAsrResident ?? true;

  // Narrow dependency key so unrelated config changes (e.g. gameModeProcessList keystrokes,
  // theme changes, or project switches) do not re-trigger ASR pre-warming.
  const syncSignature = useMemo(
    () =>
      JSON.stringify({
        liveAsr,
        captionAsr,
        liveLanguage,
        enableITN,
        keepLiveAsrResident,
      }),
    [liveAsr, captionAsr, liveLanguage, enableITN, keepLiveAsrResident]
  );

  useEffect(() => {
    if (isRecording) {
      return;
    }
    transcriptionService.setProjectId(activeProjectId);
  }, [activeProjectId, isRecording]);

  useEffect(() => {
    // We only want to auto-prepare if we are NOT actively recording,
    // because we don't want to restart the recognizer and interrupt a live recording.
    if (isRecording) {
      return;
    }

    let cancelled = false;

    const syncAndPrepare = async () => {
      const {
        liveAsr: currentLiveAsr,
        captionAsr: currentCaptionAsr,
        liveLanguage: currentLiveLanguage,
        enableITN: currentEnableItn,
        keepLiveAsrResident: currentKeepLiveAsrResident,
      } = JSON.parse(syncSignature) as {
        liveAsr: ReturnType<typeof resolveAsrTranscriptionRequest>;
        captionAsr: ReturnType<typeof resolveAsrTranscriptionRequest>;
        liveLanguage: string;
        enableITN: boolean;
        keepLiveAsrResident: boolean;
      };
      if (!isAsrRequestConfigured(currentLiveAsr) && !isAsrRequestConfigured(currentCaptionAsr)) {
        return;
      }

      try {
        if (currentLiveAsr.engine === 'local') {
          transcriptionService.setModelPath(currentLiveAsr.modelPath);
        }
        transcriptionService.setLanguage(currentLiveLanguage);
        transcriptionService.setEnableITN(currentEnableItn);

        if (currentCaptionAsr.engine === 'local') {
          captionTranscriptionService.setModelPath(currentCaptionAsr.modelPath);
        }
        captionTranscriptionService.setLanguage(currentLiveLanguage);
        captionTranscriptionService.setEnableITN(currentEnableItn);

        if (!currentKeepLiveAsrResident) {
          return;
        }

        // Wait for any in-flight device config patch (e.g. toggling `keepLiveAsrResident` ON)
        // so Rust's `live_asr_resident` flag is updated before `prepare_live_transcription` runs.
        if (hasPendingConfigPersistence()) {
          try {
            await flushConfigPersistence();
          } catch (flushError) {
            logger.debug(
              '[useTranscriptionServiceSync] Skipping prepare after config persistence failure:',
              flushError
            );
            return;
          }
        }
        if (cancelled || !(useConfigStore.getState().config.keepLiveAsrResident ?? true)) {
          return;
        }

        await transcriptionService.prepare();

        if (cancelled || !(useConfigStore.getState().config.keepLiveAsrResident ?? true)) {
          return;
        }

        await captionTranscriptionService.prepare();
      } catch (err) {
        if (!cancelled) {
          logger.error(
            '[useTranscriptionServiceSync] Failed to prepare transcription service:',
            err
          );
        }
      }
    };

    void syncAndPrepare();

    return () => {
      cancelled = true;
    };
  }, [syncSignature, isRecording]);
}
