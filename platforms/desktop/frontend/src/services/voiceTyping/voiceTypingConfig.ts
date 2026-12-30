import type { AppConfig } from '../../types/config';
import { getScenarioVadModelPath } from '../../utils/scenarioModels';
import type { AsrTranscriptionRequest } from '../asrConfigService';
import { resolveAsrTranscriptionRequest } from '../asrConfigService';

export type VoiceTypingShortcutModifier = 'control' | 'alt' | 'shift' | 'meta';

export interface VoiceTypingConfigSnapshot {
  enabled: boolean;
  shortcut: string;
  translateShortcut: string;
  targetLanguage: string;
  quickRecallShortcut: string;
  asrSignature: string;
  vadModelPath: string;
  microphoneId: string;
  keepMicrophoneActive: boolean;
  keepLiveAsrResident: boolean;
  language: string;
  enableItn: boolean;
}

export interface VoiceTypingRuntimeChange {
  enabledChanged: boolean;
  shortcutChanged: boolean;
  translateShortcutChanged: boolean;
  targetLanguageChanged: boolean;
  quickRecallShortcutChanged: boolean;
  vadModelChanged: boolean;
  microphoneChanged: boolean;
  keepMicrophoneActiveChanged: boolean;
  keepLiveAsrResidentChanged: boolean;
  asrChanged: boolean;
  languageChanged: boolean;
  enableItnChanged: boolean;
  configChanged: boolean;
  runtimeDependencyChanged: boolean;
}

export function resolveVoiceTypingAsr(config: AppConfig): AsrTranscriptionRequest {
  return resolveAsrTranscriptionRequest(config, 'voiceTyping');
}

export function buildVoiceTypingAsrSignature(asr: AsrTranscriptionRequest): string {
  if (asr.engine === 'local') {
    return JSON.stringify({
      engine: asr.engine,
      mode: asr.mode,
      modelPath: asr.modelPath,
    });
  }
  return JSON.stringify({
    engine: asr.engine,
    mode: asr.mode,
    onlineProvider: asr.onlineProvider,
  });
}

export function resolveVoiceTypingConfigSnapshot(config: AppConfig): VoiceTypingConfigSnapshot {
  return {
    enabled: config.voiceTypingEnabled || false,
    shortcut: config.voiceTypingShortcut ?? 'Alt+V',
    translateShortcut: config.voiceTypingTranslateShortcut ?? 'Alt+Shift+V',
    targetLanguage: config.voiceTypingTargetLanguage ?? 'en',
    quickRecallShortcut: config.voiceTypingQuickRecallShortcut ?? 'Alt+Shift+H',
    asrSignature: buildVoiceTypingAsrSignature(resolveVoiceTypingAsr(config)),
    vadModelPath: getScenarioVadModelPath(config, 'live'),
    microphoneId: config.microphoneId || 'default',
    keepMicrophoneActive: config.keepMicrophoneActive ?? false,
    keepLiveAsrResident: config.keepLiveAsrResident ?? true,
    language: config.language || 'auto',
    enableItn: config.enableITN ?? true,
  };
}

export function resolveVoiceTypingRuntimeChange(
  previous: VoiceTypingConfigSnapshot,
  next: VoiceTypingConfigSnapshot
): VoiceTypingRuntimeChange {
  const enabledChanged = next.enabled !== previous.enabled;
  const shortcutChanged = next.shortcut !== previous.shortcut;
  const translateShortcutChanged = next.translateShortcut !== previous.translateShortcut;
  const targetLanguageChanged = next.targetLanguage !== previous.targetLanguage;
  const quickRecallShortcutChanged = next.quickRecallShortcut !== previous.quickRecallShortcut;
  const vadModelChanged = next.vadModelPath !== previous.vadModelPath;
  const microphoneChanged = next.microphoneId !== previous.microphoneId;
  const keepMicrophoneActiveChanged = next.keepMicrophoneActive !== previous.keepMicrophoneActive;
  const keepLiveAsrResidentChanged = next.keepLiveAsrResident !== previous.keepLiveAsrResident;
  const asrChanged = next.asrSignature !== previous.asrSignature;
  const languageChanged = next.language !== previous.language;
  const enableItnChanged = next.enableItn !== previous.enableItn;
  return {
    enabledChanged,
    shortcutChanged,
    translateShortcutChanged,
    targetLanguageChanged,
    quickRecallShortcutChanged,
    vadModelChanged,
    microphoneChanged,
    keepMicrophoneActiveChanged,
    keepLiveAsrResidentChanged,
    asrChanged,
    languageChanged,
    enableItnChanged,
    configChanged:
      asrChanged ||
      vadModelChanged ||
      microphoneChanged ||
      keepMicrophoneActiveChanged ||
      (keepLiveAsrResidentChanged && next.keepLiveAsrResident) ||
      languageChanged ||
      enableItnChanged ||
      targetLanguageChanged,
    runtimeDependencyChanged:
      shortcutChanged ||
      translateShortcutChanged ||
      asrChanged ||
      vadModelChanged ||
      microphoneChanged ||
      keepMicrophoneActiveChanged,
  };
}

export function getVoiceTypingShortcutModifiers(shortcut: string): VoiceTypingShortcutModifier[] {
  const normalizedParts = shortcut
    .split('+')
    .map((part) => part.trim().toLowerCase())
    .filter(Boolean);
  const modifiers = new Set<VoiceTypingShortcutModifier>();

  for (const part of normalizedParts) {
    if (part === 'ctrl' || part === 'control' || part === 'cmdorctrl') {
      modifiers.add('control');
      continue;
    }

    if (part === 'alt' || part === 'option') {
      modifiers.add('alt');
      continue;
    }

    if (part === 'shift') {
      modifiers.add('shift');
      continue;
    }

    if (
      part === 'meta' ||
      part === 'cmd' ||
      part === 'command' ||
      part === 'super' ||
      part === 'win'
    ) {
      modifiers.add('meta');
    }
  }

  return Array.from(modifiers);
}
