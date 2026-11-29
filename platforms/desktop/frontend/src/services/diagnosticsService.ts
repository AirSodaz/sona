import { useConfigStore } from '../stores/configStore';
import { useOnboardingStore } from '../stores/onboardingStore';
import { useVoiceTypingRuntimeStore } from '../stores/voiceTypingRuntimeStore';
import type { DiagnosticsSnapshot } from '../types/diagnostics';
import { getResumeOnboardingStep } from '../utils/onboarding';
import { getScenarioPunctuationModelPath, getScenarioVadModelPath } from '../utils/scenarioModels';
import {
  getMicrophonePermissionState,
  probeMicrophoneDeviceOptions,
  probeSystemAudioDeviceOptions,
} from './audioDeviceService';
import { getDiagnosticsCoreSnapshot } from './diagnosticsOperations';
import { buildDiagnosticsSnapshot, type Translate } from './diagnosticsSnapshotBuilders';
import { resolveVoiceTypingReadinessSnapshot } from './voiceTypingReadiness';

export interface DiagnosticsServicePorts {
  useConfigStore: typeof useConfigStore;
  useOnboardingStore: typeof useOnboardingStore;
  useVoiceTypingRuntimeStore: typeof useVoiceTypingRuntimeStore;
  getMicrophonePermissionState: typeof getMicrophonePermissionState;
  probeMicrophoneDeviceOptions: typeof probeMicrophoneDeviceOptions;
  probeSystemAudioDeviceOptions: typeof probeSystemAudioDeviceOptions;
  resolveVoiceTypingReadinessSnapshot: typeof resolveVoiceTypingReadinessSnapshot;
  getDiagnosticsCoreSnapshot: typeof getDiagnosticsCoreSnapshot;
  buildDiagnosticsSnapshot: typeof buildDiagnosticsSnapshot;
  getResumeOnboardingStep: typeof getResumeOnboardingStep;
}

export class DiagnosticsService {
  constructor(private readonly ports: DiagnosticsServicePorts) {}

  collectSnapshot = async (t: Translate): Promise<DiagnosticsSnapshot> => {
    const config = this.ports.useConfigStore.getState().config;
    const voiceTypingRuntime = this.ports.useVoiceTypingRuntimeStore.getState();
    const [permissionState, microphoneProbe, systemAudioProbe] = await Promise.all([
      this.ports.getMicrophonePermissionState(),
      this.ports.probeMicrophoneDeviceOptions(t('settings.mic_auto')),
      this.ports.probeSystemAudioDeviceOptions(t('settings.mic_auto')),
    ]);

    const voiceTypingReadiness = this.ports.resolveVoiceTypingReadinessSnapshot(
      {
        voiceTypingEnabled: config.voiceTypingEnabled ?? false,
        voiceTypingShortcut: config.voiceTypingShortcut ?? '',
        streamingModelPath: config.streamingModelPath ?? '',
        liveVadModelPath: getScenarioVadModelPath(config, 'live'),
        microphoneId: config.microphoneId ?? 'default',
      },
      voiceTypingRuntime
    );

    const coreSnapshot = await this.ports.getDiagnosticsCoreSnapshot({
      config: {
        streamingModelPath: config.streamingModelPath,
        batchModelPath: config.batchModelPath,
        vadModelPath: getScenarioVadModelPath(config, 'live'),
        punctuationModelPath: getScenarioPunctuationModelPath(config, 'live'),
        microphoneId: config.microphoneId ?? 'default',
        ffmpegEnabled: config.ffmpegEnabled ?? false,
        ffmpegPath: config.ffmpegPath || '',
        gpuAcceleration: config.gpuAcceleration ?? 'auto',
      },
      permissionState,
      microphoneProbe,
      systemAudioProbe,
      voiceTypingReadiness,
    });

    return this.ports.buildDiagnosticsSnapshot(t, coreSnapshot);
  };

  getResumeOnboardingStep = () => {
    const config = this.ports.useConfigStore.getState().config;
    const state = this.ports.useOnboardingStore.getState().persistedState;
    return this.ports.getResumeOnboardingStep(config, 'startup', state);
  };
}

export function createDiagnosticsService(ports: DiagnosticsServicePorts): DiagnosticsService {
  return new DiagnosticsService(ports);
}

export const diagnosticsService = createDiagnosticsService({
  useConfigStore,
  useOnboardingStore,
  useVoiceTypingRuntimeStore,
  getMicrophonePermissionState,
  probeMicrophoneDeviceOptions,
  probeSystemAudioDeviceOptions,
  resolveVoiceTypingReadinessSnapshot,
  getDiagnosticsCoreSnapshot,
  buildDiagnosticsSnapshot,
  getResumeOnboardingStep,
});
