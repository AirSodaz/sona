import { describe, expect, it } from 'vitest';
import { buildTestConfig } from '../../../test-utils/configTestUtils';
import type { AppConfig } from '../../../types/config';
import { resolveAsrTranscriptionRequest } from '../../asrConfigService';
import {
  buildVoiceTypingAsrSignature,
  getVoiceTypingShortcutModifiers,
  resolveVoiceTypingConfigSnapshot,
  resolveVoiceTypingRuntimeChange,
} from '../voiceTypingConfig';

describe('voiceTypingConfig', () => {
  it('builds a stable signature from the ASR fields that affect runtime warm-up', () => {
    const config = buildTestConfig({
      streamingModelPath: '/models/live',
      asr: {
        selections: {
          voiceTyping: {
            engine: 'local',
            mode: 'streaming',
            modelId: 'live-model',
            modelPath: '/models/live',
          },
        },
      },
    });
    const asr = resolveAsrTranscriptionRequest(config, 'voiceTyping');

    expect(buildVoiceTypingAsrSignature(asr)).toBe(
      JSON.stringify({
        engine: 'local',
        mode: 'streaming',
        modelPath: '/models/live',
      })
    );
  });

  it('detects shortcut, ASR, VAD, microphone, language, and ITN changes separately', () => {
    const previous = resolveVoiceTypingConfigSnapshot(
      buildTestConfig({
        voiceTypingEnabled: true,
        voiceTypingShortcut: 'Alt+V',
        liveVadModelPath: '/models/vad',
        microphoneId: 'default',
        keepMicrophoneActive: true,
        language: 'auto',
        enableITN: true,
      })
    );
    const next = resolveVoiceTypingConfigSnapshot(
      buildTestConfig({
        voiceTypingEnabled: true,
        voiceTypingShortcut: 'Ctrl+Space',
        streamingModelPath: '/models/live-next',
        liveVadModelPath: '/models/vad-next',
        microphoneId: 'usb',
        keepMicrophoneActive: false,
        language: 'zh',
        enableITN: false,
      })
    );

    expect(resolveVoiceTypingRuntimeChange(previous, next)).toEqual({
      enabledChanged: false,
      shortcutChanged: true,
      translateShortcutChanged: false,
      targetLanguageChanged: false,
      quickRecallShortcutChanged: false,
      vadModelChanged: true,
      microphoneChanged: true,
      keepMicrophoneActiveChanged: true,
      keepLiveAsrResidentChanged: false,
      asrChanged: true,
      languageChanged: true,
      enableItnChanged: true,
      configChanged: true,
      runtimeDependencyChanged: true,
    });
  });

  it('includes the global microphone persistence preference in the runtime snapshot', () => {
    const snapshot = resolveVoiceTypingConfigSnapshot(
      buildTestConfig({
        keepMicrophoneActive: false,
      })
    );

    expect(snapshot.keepMicrophoneActive).toBe(false);
  });

  it('defaults microphone persistence to false and live residency to true when omitted', () => {
    const config = buildTestConfig({
      keepMicrophoneActive: true,
      keepLiveAsrResident: false,
    }) as AppConfig;
    delete (config as Partial<AppConfig>).keepMicrophoneActive;
    delete (config as Partial<AppConfig>).keepLiveAsrResident;

    const snapshot = resolveVoiceTypingConfigSnapshot(config);

    expect(snapshot.keepMicrophoneActive).toBe(false);
    expect(snapshot.keepLiveAsrResident).toBe(true);
  });

  it('triggers configChanged only when keepLiveAsrResident flips from false to true', () => {
    const resident = resolveVoiceTypingConfigSnapshot(
      buildTestConfig({ keepLiveAsrResident: true })
    );
    const onDemand = resolveVoiceTypingConfigSnapshot(
      buildTestConfig({ keepLiveAsrResident: false })
    );

    const turnedOff = resolveVoiceTypingRuntimeChange(resident, onDemand);
    expect(turnedOff.keepLiveAsrResidentChanged).toBe(true);
    expect(turnedOff.configChanged).toBe(false);

    const turnedOn = resolveVoiceTypingRuntimeChange(onDemand, resident);
    expect(turnedOn.keepLiveAsrResidentChanged).toBe(true);
    expect(turnedOn.configChanged).toBe(true);
  });

  it('parses shortcut modifiers in injection order', () => {
    expect(getVoiceTypingShortcutModifiers('Ctrl + Shift + V')).toEqual(['control', 'shift']);
    expect(getVoiceTypingShortcutModifiers('CmdOrCtrl + Option + Space')).toEqual([
      'control',
      'alt',
    ]);
    expect(getVoiceTypingShortcutModifiers('Win + Alt + V')).toEqual(['meta', 'alt']);
    expect(getVoiceTypingShortcutModifiers('Space')).toEqual([]);
  });
});
