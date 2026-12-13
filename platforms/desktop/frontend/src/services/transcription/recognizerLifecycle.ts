import type { TranscriptUpdate } from '../../types/transcript';
import { logger } from '../../utils/logger';
import { normalizeTranscriptUpdate } from '../../utils/transcriptTiming';
import type { AsrTranscriptionRequest } from '../asrConfigService';
import { recordingTranslation } from '../recordingTranslationRuntime';
import { buildRecognizerOutputEvent, buildRecordingTranslationEvent } from '../tauri/events';
import { listen, type UnlistenFn } from '../tauri/platform/events';
import {
  createExternalLiveSource,
  feedExternalLiveSource,
  retireExternalLiveSource,
  startExternalLiveTranscription,
  stopLiveTranscription,
} from '../tauri/recognizer';

const LOG_PREVIEW_MAX_CHARS = 24;

export type RecognizerUpdateCallback = (update: TranscriptUpdate) => void;
export type RecognizerErrorCallback = (error: string) => void;

export interface RecognizerCallbackOptions {
  owner?: string;
  sessionId?: string | null;
}

interface RecognizerCallbackRegistration {
  onUpdate: RecognizerUpdateCallback;
  onError: RecognizerErrorCallback;
  owner: string;
  sessionId: string | null;
  registrationId: number;
}

const globalListeners: Map<string, UnlistenFn> = new Map();
const pendingGlobalListeners: Map<string, Promise<void>> = new Map();
const instanceCallbacks: Map<string, RecognizerCallbackRegistration> = new Map();
let callbackRegistrationCounter = 0;

function previewTextForLog(text: string) {
  const flattened = text.replace(/\r?\n/g, ' ');
  const preview = flattened.slice(0, LOG_PREVIEW_MAX_CHARS);
  return flattened.length > LOG_PREVIEW_MAX_CHARS ? `${preview}...` : preview;
}

function shouldLogVoiceTypingDiagnostics(instanceId: string) {
  return instanceId === 'voice-typing';
}

function isDiagnosticsInstance(instanceId: string): boolean {
  return instanceId === 'record' || instanceId === 'voice-typing' || instanceId === 'caption';
}

function formatSession(sessionId: string | null | undefined): string {
  return sessionId ?? 'none';
}

export class RecognizerLifecycle {
  private isRunning = false;
  private externalSourceToken: string | null = null;
  private drainingRecording = false;

  constructor(private readonly instanceId: string) {}

  get running(): boolean {
    return this.isRunning;
  }

  registerCallback(
    onUpdate: RecognizerUpdateCallback,
    onError: RecognizerErrorCallback,
    options?: RecognizerCallbackOptions
  ): void {
    this.drainingRecording = false;
    if (this.instanceId === 'record') {
      globalListeners.get(this.instanceId)?.();
      globalListeners.delete(this.instanceId);
    }
    const existingRegistration = instanceCallbacks.get(this.instanceId);
    if (isDiagnosticsInstance(this.instanceId) && existingRegistration) {
      logger.info(
        `[TranscriptionService:${this.instanceId}] Replacing callback registration. previous_registration=${existingRegistration.registrationId} previous_owner=${existingRegistration.owner} previous_session=${formatSession(existingRegistration.sessionId)}`
      );
    }

    const owner = options?.owner ?? this.instanceId;
    const sessionId = options?.sessionId ?? null;
    const registrationId = ++callbackRegistrationCounter;
    const wrappedOnUpdate: RecognizerUpdateCallback = (update) => {
      const currentRegistration = instanceCallbacks.get(this.instanceId);
      if (!currentRegistration || currentRegistration.registrationId !== registrationId) {
        if (shouldLogVoiceTypingDiagnostics(this.instanceId)) {
          logger.info('[TranscriptionService:voice-typing] Skipped callback invocation', {
            instanceId: this.instanceId,
            registrationId,
            currentRegistrationId: currentRegistration?.registrationId ?? null,
            segmentIds: update.upsertSegments.map((segment) => segment.id),
            removeIds: update.removeIds,
            rawTextLength: null,
            processedTextLength: update.upsertSegments.reduce(
              (sum, segment) => sum + segment.text.length,
              0
            ),
            preview: previewTextForLog(
              update.upsertSegments.map((segment) => segment.text).join(' ')
            ),
            callbackInvoked: false,
            dropReason: 'stale_registration',
          });
        }
        if (isDiagnosticsInstance(this.instanceId)) {
          logger.info(
            `[TranscriptionService:${this.instanceId}] Ignored stale callback invocation. registration=${registrationId} owner=${owner} session=${formatSession(sessionId)} current_registration=${currentRegistration?.registrationId ?? 'none'}`
          );
        }
        return;
      }

      if (shouldLogVoiceTypingDiagnostics(this.instanceId)) {
        logger.info('[TranscriptionService:voice-typing] Invoking callback', {
          instanceId: this.instanceId,
          registrationId,
          segmentIds: update.upsertSegments.map((segment) => segment.id),
          removeIds: update.removeIds,
          rawTextLength: null,
          processedTextLength: update.upsertSegments.reduce(
            (sum, segment) => sum + segment.text.length,
            0
          ),
          preview: previewTextForLog(
            update.upsertSegments.map((segment) => segment.text).join(' ')
          ),
          callbackInvoked: true,
        });
      }
      onUpdate(update);
    };

    instanceCallbacks.set(this.instanceId, {
      onUpdate: wrappedOnUpdate,
      onError,
      owner,
      sessionId,
      registrationId,
    });

    if (isDiagnosticsInstance(this.instanceId)) {
      logger.info(
        `[TranscriptionService:${this.instanceId}] Registered callback. registration=${registrationId} owner=${owner} session=${formatSession(sessionId)}`
      );
    }
  }

  async ensureGlobalBus(): Promise<void> {
    while (!globalListeners.has(this.instanceId) && instanceCallbacks.has(this.instanceId)) {
      const existingPending = pendingGlobalListeners.get(this.instanceId);
      if (existingPending) {
        await existingPending;
        continue;
      }

      const registrationPromise = this.registerGlobalListener().finally(() => {
        if (pendingGlobalListeners.get(this.instanceId) === registrationPromise) {
          pendingGlobalListeners.delete(this.instanceId);
        }
      });
      pendingGlobalListeners.set(this.instanceId, registrationPromise);
      await registrationPromise;
    }
  }

  private async registerGlobalListener(): Promise<void> {
    if (globalListeners.has(this.instanceId)) return;

    const registration = instanceCallbacks.get(this.instanceId);
    if (this.instanceId === 'record' && registration?.sessionId) {
      const unlisten = await listen<{ sessionId: string; stage: string; update: TranscriptUpdate }>(
        buildRecordingTranslationEvent(registration.sessionId),
        ({ payload }) => {
          if (payload.sessionId !== registration.sessionId) return;
          if (payload.stage === 'background_started') return;
          if (payload.stage === 'background_complete') {
            // The backend emits this after flushing ASR and draining translations, so every
            // final update for this session has already been delivered on this channel.
            if (
              instanceCallbacks.get(this.instanceId)?.registrationId === registration.registrationId
            ) {
              this.clearStoppedRecordingCallback();
            }
            return;
          }
          if (
            this.drainingRecording &&
            (payload.stage === 'enrichment' || payload.stage === 'catchup_translation')
          )
            return;
          try {
            registration.onUpdate(normalizeTranscriptUpdate(payload.update));
          } catch (error) {
            logger.error(`[TranscriptionService:BUS] Error in ${this.instanceId} callback:`, error);
          }
        }
      );
      if (instanceCallbacks.get(this.instanceId)?.registrationId !== registration.registrationId) {
        unlisten();
        return;
      }
      globalListeners.get(this.instanceId)?.();
      globalListeners.set(this.instanceId, unlisten);
      return;
    }

    const eventName = buildRecognizerOutputEvent(this.instanceId);
    const unlisten = await listen<TranscriptUpdate>(eventName, (event) => {
      const update = normalizeTranscriptUpdate(event.payload);
      const instance = instanceCallbacks.get(this.instanceId);
      if (!instance) {
        if (isDiagnosticsInstance(this.instanceId)) {
          logger.info(
            `[TranscriptionService:${this.instanceId}] Received recognizer event without an active callback. removes=${update.removeIds.length} upserts=${update.upsertSegments.length}`
          );
        }
        return;
      }

      if (isDiagnosticsInstance(this.instanceId)) {
        logger.info(
          `[TranscriptionService:${this.instanceId}] Received recognizer event. registration=${instance.registrationId} owner=${instance.owner} session=${formatSession(instance.sessionId)} removes=${update.removeIds.length} upserts=${update.upsertSegments.length}`
        );
      }

      try {
        for (const segment of update.upsertSegments) {
          if (shouldLogVoiceTypingDiagnostics(this.instanceId)) {
            logger.info(
              '[TranscriptionService:voice-typing] Prepared recognizer segment for callback',
              {
                instanceId: this.instanceId,
                registrationId: instance.registrationId,
                segmentId: segment.id,
                isFinal: segment.isFinal,
                rawTextLength: segment.text.length,
                processedTextLength: segment.text.length,
                preview: previewTextForLog(segment.text),
                callbackInvoked: false,
              }
            );
          }
        }

        instance.onUpdate(update);
      } catch (e) {
        logger.error(`[TranscriptionService:BUS] Error in ${this.instanceId} callback:`, e);
      }
    });

    if (!instanceCallbacks.has(this.instanceId)) {
      unlisten();
      return;
    }
    globalListeners.get(this.instanceId)?.();
    globalListeners.set(this.instanceId, unlisten);
  }

  async startExternal(
    asrRequest: AsrTranscriptionRequest,
    onError: RecognizerErrorCallback,
    gain = 1,
    recordingSessionId?: string
  ): Promise<void> {
    if (this.isRunning) return;
    let sourceToken: string | null = null;
    try {
      const source = await createExternalLiveSource();
      sourceToken = source.sourceToken;
      await startExternalLiveTranscription({
        consumerId: this.instanceId,
        sourceToken,
        gain,
        recordingSessionId,
        ...(recordingTranslation(recordingSessionId) ? { externalTranslation: true } : {}),
        asrRequest,
      });
      this.externalSourceToken = sourceToken;
      this.isRunning = true;
    } catch (error) {
      if (sourceToken) {
        await retireExternalLiveSource(sourceToken).catch((retireError) => {
          logger.error('Failed to retire external live source after startup failure:', retireError);
        });
      }
      onError(`Failed to start stream: ${error}`);
      this.externalSourceToken = null;
      this.isRunning = false;
      throw error;
    }
  }

  async stopExternal(recordingSessionId?: string): Promise<void> {
    if (recordingSessionId) this.beginRecordingStop();
    if (!this.isRunning || !this.externalSourceToken) {
      if (recordingSessionId) {
        try {
          await stopLiveTranscription(this.instanceId, recordingSessionId);
        } catch (error) {
          // No completion sentinel can arrive; release the recording bus now.
          this.clearStoppedRecordingCallback();
          throw error;
        }
        return;
      }
      this.clearStoppedRecordingCallback();
      return;
    }
    const sourceToken = this.externalSourceToken;
    this.externalSourceToken = null;
    try {
      await stopLiveTranscription(this.instanceId, recordingSessionId);
    } catch (error) {
      this.clearStoppedRecordingCallback();
      throw error;
    } finally {
      await retireExternalLiveSource(sourceToken).catch((error) => {
        logger.error('Failed to retire external live source:', error);
      });
      this.isRunning = false;
    }
  }

  async feedExternalAudioInt16(samples: Int16Array): Promise<void> {
    if (!this.isRunning || !this.externalSourceToken) return;
    const bytes = new Uint8Array(samples.buffer, samples.byteOffset, samples.byteLength);
    await feedExternalLiveSource(this.externalSourceToken, bytes);
  }

  markNativeRunning(): void {
    this.isRunning = true;
  }

  markStopped(): void {
    this.isRunning = false;
    this.externalSourceToken = null;
  }

  beginRecordingStop(): void {
    this.drainingRecording = true;
  }

  /**
   * Release the recording bus without waiting for `background_complete`, for stops whose
   * invoke failed and can therefore never produce the sentinel.
   */
  abortRecordingDrain(): void {
    this.clearStoppedRecordingCallback();
  }

  private clearStoppedRecordingCallback(): void {
    if (this.instanceId !== 'record' || !this.drainingRecording) return;
    globalListeners.get(this.instanceId)?.();
    globalListeners.delete(this.instanceId);
    instanceCallbacks.delete(this.instanceId);
    this.drainingRecording = false;
  }
}

export function resetRecognizerLifecycleForTest(): void {
  for (const unlisten of globalListeners.values()) {
    unlisten();
  }
  globalListeners.clear();
  pendingGlobalListeners.clear();
  instanceCallbacks.clear();
  callbackRegistrationCounter = 0;
}
