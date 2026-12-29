type DeepValueOf<T> = T extends string
  ? T
  : {
      [K in keyof T]: DeepValueOf<T[K]>;
    }[keyof T];

export const TauriEvent = {
  app: {
    downloadProgress: 'download-progress',
    downloadStatus: 'download-status',
    extractProgress: 'extract-progress',
    batchProgress: 'batch-progress',
  },
  audio: {
    microphonePeak: 'microphone-audio',
    systemPeak: 'system-audio',
    captureError: 'audio-capture-error',
  },
  tray: {
    openSettings: 'open-settings',
    toggleCaption: 'toggle-caption',
    checkUpdates: 'check-updates',
    requestQuit: 'request-quit',
    stopRecording: 'tray-stop-recording',
    fileNew: 'menu-file-new',
    fileImport: 'menu-file-import',
    viewMode: 'menu-view-mode',
  },
  storage: {
    migrationProgress: 'storage-migration-progress',
  },
  automation: {
    runtimeCandidate: 'automation-runtime-candidate',
  },
  taskLedger: {
    updated: 'task-ledger-updated',
  },
  llm: {
    taskProgress: 'llm-task-progress',
    taskChunk: 'llm-task-chunk',
    taskText: 'llm-task-text',
    transcriptJobUpdate: 'llm-transcript-job-update',
    usageRecorded: 'llm-usage-recorded',
  },
  auxWindow: {
    captionState: 'caption:state',
    voiceTypingText: 'voice-typing:text',
    voiceTypingCancel: 'voice-typing:cancel',
    voiceTypingReinject: 'voice-typing:reinject',
  },
  agent: {
    recordingStatus: 'agent-control-recording-status',
    transcriptUpdated: 'transcript-updated',
    uiRecordingStopRequested: 'agent-control-ui-recording-stop-requested',
  },
  mcp: {
    statusChanged: 'mcp-status-changed',
    activity: 'mcp-activity',
    mutationNotice: 'mcp-mutation-notice',
  },
  sync: {
    localChange: 'sync:local-change',
  },
  window: {
    captionButtonState: 'window-caption-button-state',
    titlebarInteraction: 'window-titlebar-interaction',
  },
} as const;

export interface AgentRecordingStatusPayload {
  active: boolean;
  isPaused?: boolean;
  historyId?: string;
}

export interface TranscriptUpdatedPayload {
  historyId: string;
}
export interface UiRecordingStopRequestedPayload {
  historyId: string;
  discard?: boolean;
}

export interface TitlebarInteractionPayload {
  kind: 'pointer-down' | 'caption-click';
}

export function buildRecognizerOutputEvent(instanceId: string): `recognizer-output-${string}` {
  return `recognizer-output-${instanceId}`;
}

/**
 * Session-scoped channel for a recording's live ASR and stop-time translation drain. Must match
 * `recording_translation_event` in `integrations/asr/mod.rs`.
 */
export function buildRecordingTranslationEvent(
  sessionId: string
): `recording-translation-${string}` {
  return `recording-translation-${sessionId}`;
}

export type TauriEventName =
  | DeepValueOf<typeof TauriEvent>
  | `recognizer-output-${string}`
  | `recording-translation-${string}`;
