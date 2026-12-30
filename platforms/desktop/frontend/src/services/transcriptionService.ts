import { v4 as uuidv4 } from 'uuid';
import { getEffectiveConfigSnapshot } from '../stores/effectiveConfigStore';
import { useSpeakerNotificationStore } from '../stores/speakerNotificationStore';
import type { StreamInputOptions } from '../types/asr';
import type { AppConfig } from '../types/config';
import type { TranscriptSegment, TranscriptUpdate } from '../types/transcript';
import { logger } from '../utils/logger';
import { getScenarioLanguage } from '../utils/scenarioModels';
import { normalizeTranscriptSegments } from '../utils/transcriptTiming';
import { type AsrTranscriptionRequest, isLlamaCppBatchRequest } from './asrConfigService';
import { recordingTranslation } from './recordingTranslationRuntime';
import { speakerService } from './speakerService';
import { buildRecognizerOutputEvent, TauriEvent } from './tauri/events';
import { listen, type UnlistenFn } from './tauri/platform/events';
import {
  pauseNativeLiveTranscription,
  prepareLiveTranscription,
  processBatchFile,
  resumeNativeLiveTranscription,
  startNativeLiveTranscription,
  stopNativeLiveTranscription,
} from './tauri/recognizer';
import { RecognizerLifecycle } from './transcription/recognizerLifecycle';
import {
  buildBatchTranscriptionRequest,
  buildStreamingAsrRequest,
  isTranscriptionRequestConfigured,
} from './transcription/transcriptionRequest';

/** Callback for receiving a normalized streaming transcript update. */
export type TranscriptionUpdateCallback = (update: TranscriptUpdate) => void;
/** Callback for receiving a batch transcript segment. */
export type TranscriptionCallback = (segment: TranscriptSegment) => void;
/** Callback for receiving an error message. */
export type ErrorCallback = (error: string) => void;

interface StartOptions {
  callbackOwner?: string;
  callbackSessionId?: string | null;
  gain?: number;
}

export interface NativeTranscriptionStartOptions extends StartOptions {
  sourceKind: 'system' | 'microphone';
  deviceName: string | null;
  outputPath?: string | null;
  gain?: number;
}

type ServiceConfig = AsrTranscriptionRequest;

export interface TranscriptionServicePorts {
  getEffectiveConfigSnapshot: () => AppConfig;
  processBatchFile: typeof processBatchFile;
}

type LiveAsrPreparedListener = () => void;
const liveAsrPreparedListeners = new Set<LiveAsrPreparedListener>();

/**
 * Subscribe to notifications fired after a background live ASR `prepare()` completes.
 * Used by `LocalModelMemoryModal` to refresh its snapshot once async pre-warming lands.
 */
export function onLiveAsrPrepared(listener: LiveAsrPreparedListener): () => void {
  liveAsrPreparedListeners.add(listener);
  return () => {
    liveAsrPreparedListeners.delete(listener);
  };
}

function notifyLiveAsrPrepared(): void {
  for (const listener of liveAsrPreparedListeners) {
    try {
      listener();
    } catch (error) {
      logger.debug('[TranscriptionService] onLiveAsrPrepared listener threw:', error);
    }
  }
}

/**
 * Service to manage the transcription process via the Rust backend.
 * Uses a Global Bus pattern for event reliability.
 */
export class TranscriptionService {
  private modelPath: string = '';
  private enableITN: boolean = true;
  private onError: ErrorCallback | null = null;
  private runningConfig: ServiceConfig | null = null;
  private language: string = 'auto';
  private readonly lifecycle: RecognizerLifecycle;
  private transport: 'idle' | 'external' | 'native' = 'idle';
  private nativeSourceKind: 'system' | 'microphone' | null = null;
  private nativeGain = 1;
  private externalGain = 1;
  private preparedNativeConfig: ServiceConfig | null = null;
  private activeProjectId: string | null = null;
  private recordingSessionId: string | undefined;

  constructor(
    private readonly instanceId: string = 'default',
    private readonly ports: TranscriptionServicePorts
  ) {
    this.lifecycle = new RecognizerLifecycle(instanceId);
  }

  setModelPath(path: string): void {
    this.modelPath = path;
  }

  setLanguage(language: string): void {
    this.language = language;
  }
  setProjectId(projectId: string | null): void {
    this.activeProjectId = projectId;
  }

  setEnableITN(enabled: boolean): void {
    this.enableITN = enabled;
  }

  async prepare(): Promise<void> {
    const config = this._buildStreamingServiceConfig();
    if (!isTranscriptionRequestConfigured(config)) return;
    await prepareLiveTranscription(config);
    notifyLiveAsrPrepared();
  }

  async startExternal(
    onUpdate: TranscriptionUpdateCallback,
    onError: ErrorCallback,
    options?: StartOptions
  ): Promise<void> {
    const config = await this.prepareSharedStart(onUpdate, onError, options);
    await prepareLiveTranscription(config);
    const gain = options?.gain ?? 1;
    await this.lifecycle.startExternal(config, onError, gain, this.recordingSessionId);
    this.runningConfig = config;
    this.transport = 'external';
    this.nativeSourceKind = null;
    this.externalGain = gain;
  }

  async startNative(
    onUpdate: TranscriptionUpdateCallback,
    onError: ErrorCallback,
    options: NativeTranscriptionStartOptions
  ): Promise<void> {
    await this.prepareNativeStart(onUpdate, onError, options);
    await this.attachPreparedNative(options);
  }

  async prepareNativeStart(
    onUpdate: TranscriptionUpdateCallback,
    onError: ErrorCallback,
    options?: StartOptions
  ): Promise<void> {
    const config = await this.prepareSharedStart(onUpdate, onError, options);
    await prepareLiveTranscription(config);
    this.preparedNativeConfig = config;
  }

  async attachPreparedNative(options: NativeTranscriptionStartOptions): Promise<void> {
    const config = this.preparedNativeConfig;
    if (!config) {
      throw new Error(`Native transcription for ${this.instanceId} was not prepared`);
    }
    await startNativeLiveTranscription({
      consumerId: this.instanceId,
      sourceKind: options.sourceKind,
      deviceName: options.deviceName,
      outputPath: options.outputPath ?? null,
      gain: options.gain ?? 1,
      recordingSessionId: this.recordingSessionId,
      ...(recordingTranslation(this.recordingSessionId) ? { externalTranslation: true } : {}),
      asrRequest: config,
    });
    this.lifecycle.markNativeRunning();
    this.runningConfig = config;
    this.transport = 'native';
    this.nativeSourceKind = options.sourceKind;
    this.nativeGain = options.gain ?? 1;
    this.preparedNativeConfig = null;
  }

  private async prepareSharedStart(
    onUpdate: TranscriptionUpdateCallback,
    onError: ErrorCallback,
    options?: StartOptions
  ): Promise<ServiceConfig> {
    this.onError = onError;
    this.recordingSessionId =
      this.instanceId === 'record' ? (options?.callbackSessionId ?? undefined) : undefined;
    const config = this._buildStreamingServiceConfig();
    if (!isTranscriptionRequestConfigured(config)) {
      const errorMessage = 'ASR is not configured';
      onError(errorMessage);
      throw new Error(errorMessage);
    }
    this.lifecycle.registerCallback(onUpdate, onError, {
      owner: options?.callbackOwner,
      sessionId: options?.callbackSessionId,
    });
    await this.lifecycle.ensureGlobalBus();
    return config;
  }

  private _buildStreamingServiceConfig(): ServiceConfig {
    const appConfig = this.ports.getEffectiveConfigSnapshot();
    return buildStreamingAsrRequest({
      appConfig,
      instanceId: this.instanceId,
      modelPathOverride: this.modelPath,
      language: this.language,
      enableItn: this.enableITN,
      projectId: this.activeProjectId,
    });
  }

  private _checkLiveDiarizationDegraded(wasLocal: boolean): void {
    if (this.instanceId !== 'record' || !wasLocal) {
      return;
    }
    const liveConfig = this.ports.getEffectiveConfigSnapshot();
    if (speakerService.isDiarizationDegraded(liveConfig, 'live')) {
      useSpeakerNotificationStore.getState().triggerDegraded();
    }
  }

  async stop(): Promise<void> {
    this.preparedNativeConfig = null;
    const wasLocal = this.runningConfig
      ? this.runningConfig.engine === 'local'
      : (this.ports.getEffectiveConfigSnapshot().asr?.selections?.live?.engine ?? 'local') ===
        'local';
    if (this.transport === 'external') {
      try {
        await this.lifecycle.stopExternal();
      } catch (error) {
        logger.warn(
          `[TranscriptionService] Failed to stop external transcription for ${this.instanceId}:`,
          error
        );
      } finally {
        // No session-scoped completion is requested here, so nothing can settle an armed drain.
        this.lifecycle.abortRecordingDrain();
        this.runningConfig = null;
        this.transport = 'idle';
      }
      this._checkLiveDiarizationDegraded(wasLocal);
      return;
    }
    if (this.transport === 'native' && this.nativeSourceKind) {
      try {
        await stopNativeLiveTranscription(this.instanceId, this.nativeSourceKind);
      } catch (error) {
        logger.warn(
          `[TranscriptionService] Failed to stop native live transcription for ${this.instanceId}:`,
          error
        );
      } finally {
        this.lifecycle.abortRecordingDrain();
        this.lifecycle.markStopped();
        this.runningConfig = null;
        this.transport = 'idle';
        this.nativeSourceKind = null;
      }
      this._checkLiveDiarizationDegraded(wasLocal);
      return;
    }
    this.runningConfig = null;
    this.transport = 'idle';
  }

  async stopNativeCapture(recordingSessionId?: string): Promise<string> {
    this.preparedNativeConfig = null;
    if (this.transport !== 'native' || !this.nativeSourceKind) {
      return '';
    }
    if (recordingSessionId) this.lifecycle.beginRecordingStop();
    const wasLocal = this.runningConfig
      ? this.runningConfig.engine === 'local'
      : (this.ports.getEffectiveConfigSnapshot().asr?.selections?.live?.engine ?? 'local') ===
        'local';
    try {
      return await stopNativeLiveTranscription(
        this.instanceId,
        this.nativeSourceKind,
        recordingSessionId
      );
    } catch (error) {
      // The release never ran, so no `background_complete` can arrive; release the bus here
      // instead of leaving the drain armed and the session still marked native.
      this.lifecycle.abortRecordingDrain();
      throw error;
    } finally {
      this.lifecycle.markStopped();
      this.runningConfig = null;
      this.transport = 'idle';
      this.nativeSourceKind = null;
      this._checkLiveDiarizationDegraded(wasLocal);
    }
  }

  async softStop(recordingSessionId?: string): Promise<void> {
    this.preparedNativeConfig = null;
    if (this.transport === 'native' && this.nativeSourceKind) {
      if (recordingSessionId) this.lifecycle.beginRecordingStop();
      try {
        if (recordingSessionId) {
          await stopNativeLiveTranscription(
            this.instanceId,
            this.nativeSourceKind,
            recordingSessionId
          );
        } else {
          await pauseNativeLiveTranscription(this.instanceId, this.nativeSourceKind);
        }
      } catch (error) {
        if (recordingSessionId) this.lifecycle.abortRecordingDrain();
        throw error;
      } finally {
        this.lifecycle.markStopped();
        this.runningConfig = null;
        this.transport = 'idle';
        this.nativeSourceKind = null;
      }
      return;
    }
    if (this.transport === 'external') {
      try {
        await this.lifecycle.stopExternal(recordingSessionId);
      } finally {
        this.runningConfig = null;
        this.transport = 'idle';
      }
      return;
    }
    // Nothing left to stop: the drain armed by an earlier stop stays armed until its own
    // `background_complete`, so this path must not touch it.
    this.runningConfig = null;
    this.transport = 'idle';
  }

  async pauseStream(): Promise<void> {
    if (this.transport === 'native' && this.nativeSourceKind) {
      await pauseNativeLiveTranscription(this.instanceId, this.nativeSourceKind);
      this.lifecycle.markStopped();
      return;
    }
    if (this.transport === 'external') {
      await this.lifecycle.stopExternal();
      return;
    }
  }

  async resumeStream(): Promise<void> {
    if (this.transport === 'native' && this.nativeSourceKind && this.runningConfig) {
      await resumeNativeLiveTranscription({
        consumerId: this.instanceId,
        sourceKind: this.nativeSourceKind,
        gain: this.nativeGain,
        recordingSessionId: this.recordingSessionId,
        ...(recordingTranslation(this.recordingSessionId) ? { externalTranslation: true } : {}),
        asrRequest: this.runningConfig,
      });
      this.lifecycle.markNativeRunning();
      return;
    }
    if (this.transport === 'external' && this.runningConfig) {
      await this.lifecycle.startExternal(
        this.runningConfig,
        (error) => this.onError?.(error),
        this.externalGain,
        this.recordingSessionId
      );
      return;
    }
  }

  async restartStream(): Promise<void> {
    if (this.transport === 'idle') {
      return;
    }
    const config = this._buildStreamingServiceConfig();
    if (!isTranscriptionRequestConfigured(config)) {
      throw new Error('ASR is not configured');
    }
    if (this.transport === 'native' && this.nativeSourceKind) {
      const sourceKind = this.nativeSourceKind;
      let paused = false;
      try {
        // Pause the previous native stream BEFORE preparing the new config so
        // `pause_native_live_transcription` (when no recording session exists,
        // e.g. Voice Typing) does not purge the freshly prepared model in `Immediate` mode.
        await pauseNativeLiveTranscription(this.instanceId, sourceKind);
        paused = true;
        this.lifecycle.markStopped();
        await prepareLiveTranscription(config);
        this.runningConfig = config;
        await resumeNativeLiveTranscription({
          consumerId: this.instanceId,
          sourceKind,
          gain: this.nativeGain,
          recordingSessionId: this.recordingSessionId,
          ...(recordingTranslation(this.recordingSessionId) ? { externalTranslation: true } : {}),
          asrRequest: config,
        });
        this.lifecycle.markNativeRunning();
      } catch (error) {
        if (paused) {
          // Release the paused native capture lease so failures during prepare/resume
          // do not leak an orphaned active capture handle.
          await stopNativeLiveTranscription(
            this.instanceId,
            sourceKind,
            this.recordingSessionId
          ).catch((stopError) => {
            logger.warn(
              `[TranscriptionService] Failed to release paused native capture for ${this.instanceId}:`,
              stopError
            );
          });
        }
        this.lifecycle.markStopped();
        this.runningConfig = null;
        this.transport = 'idle';
        this.nativeSourceKind = null;
        logger.warn(
          `[TranscriptionService] Failed to restart native stream for ${this.instanceId}:`,
          error
        );
        throw error;
      }
      return;
    }
    if (this.transport === 'external') {
      try {
        // Stop old external stream BEFORE preparing the new config so `stop_live_transcription`
        // does not evict the freshly prepared model in `Immediate` mode when residency is off.
        await this.lifecycle.stopExternal();
        await prepareLiveTranscription(config);
        await this.lifecycle.startExternal(
          config,
          (error) => this.onError?.(error),
          this.externalGain,
          this.recordingSessionId
        );
        this.runningConfig = config;
      } catch (error) {
        this.lifecycle.markStopped();
        this.runningConfig = null;
        this.transport = 'idle';
        logger.warn(
          `[TranscriptionService] Failed to restart external stream for ${this.instanceId}:`,
          error
        );
        throw error;
      }
    }
  }

  async terminate(): Promise<void> {
    await this.stop();
  }

  async sendAudioInt16(samples: Int16Array): Promise<void> {
    if (this.transport === 'external') {
      await this.lifecycle.feedExternalAudioInt16(samples);
    }
  }

  async transcribeFile(
    filePath: string,
    onProgress?: (progress: number) => void,
    onSegment?: TranscriptionCallback,
    language?: string,
    saveToPath?: string,
    configOverride?: AppConfig,
    onInstanceId?: (instanceId: string) => void,
    projectId?: string | null,
    onRemove?: (ids: string[]) => void,
    options?: {
      enableItn?: boolean;
      enableSpeakerDiarization?: boolean;
      streamInputOptions?: StreamInputOptions | null;
    }
  ): Promise<TranscriptSegment[]> {
    return await this._transcribeFileInternal(
      filePath,
      onProgress,
      onSegment,
      language,
      saveToPath,
      configOverride,
      onInstanceId,
      projectId,
      onRemove,
      options
    );
  }

  private async _transcribeFileInternal(
    filePath: string,
    onProgress?: (progress: number) => void,
    onSegment?: TranscriptionCallback,
    language?: string,
    _saveToPath?: string,
    configOverride?: AppConfig,
    onInstanceId?: (instanceId: string) => void,
    projectId?: string | null,
    onRemove?: (ids: string[]) => void,
    options?: {
      enableItn?: boolean;
      enableSpeakerDiarization?: boolean;
      streamInputOptions?: StreamInputOptions | null;
    }
  ): Promise<TranscriptSegment[]> {
    const appConfig = configOverride || this.ports.getEffectiveConfigSnapshot();
    const instanceId = `batch-${uuidv4()}`;

    // Notify the caller of the instance ID before any async work so it can
    // register the ID for potential cancellation.
    onInstanceId?.(instanceId);

    const { request: batchRequest, asrRequest } = buildBatchTranscriptionRequest({
      appConfig,
      filePath,
      saveToPath: _saveToPath || null,
      language: language || getScenarioLanguage(appConfig, 'batch'),
      enableItn: options?.enableItn ?? this.enableITN,
      instanceId,
      projectId,
      enableSpeakerDiarization: options?.enableSpeakerDiarization,
      streamInputOptions: options?.streamInputOptions,
    });
    if (!isTranscriptionRequestConfigured(asrRequest)) {
      throw new Error('ASR is not configured');
    }

    let unlisten: UnlistenFn | undefined;
    let unlistenProgress: UnlistenFn | undefined;
    try {
      if (onSegment || onRemove) {
        unlisten = await listen<TranscriptUpdate>(
          buildRecognizerOutputEvent(instanceId),
          (event) => {
            if (event.payload.removeIds?.length) onRemove?.(event.payload.removeIds);
            for (const segment of event.payload.upsertSegments) {
              onSegment?.(segment);
            }
          }
        );
      }
      if (onProgress) {
        unlistenProgress = await listen<unknown>(TauriEvent.app.batchProgress, (event) => {
          if (!Array.isArray(event.payload) || event.payload.length < 2) {
            return;
          }
          const [path, value, eventInstanceId] = event.payload;
          if (
            path !== filePath ||
            (typeof eventInstanceId === 'string' && eventInstanceId !== instanceId)
          ) {
            return;
          }
          const progress = typeof value === 'number' ? value : Number(value);
          if (Number.isFinite(progress)) {
            onProgress(Math.max(0, Math.min(100, progress)));
          }
        });
      }

      const segments = await this.ports.processBatchFile(batchRequest);

      const processedSegments = normalizeTranscriptSegments(segments);

      if (
        asrRequest.engine === 'local' &&
        !isLlamaCppBatchRequest(asrRequest) &&
        speakerService.isDiarizationDegraded(appConfig, 'batch')
      ) {
        useSpeakerNotificationStore.getState().triggerDegraded();
      }
      if (onProgress) onProgress(100);
      return processedSegments;
    } finally {
      unlisten?.();
      unlistenProgress?.();
    }
  }
}

export function createTranscriptionService(
  instanceId: string,
  ports: TranscriptionServicePorts
): TranscriptionService {
  return new TranscriptionService(instanceId, ports);
}

const defaultPorts: TranscriptionServicePorts = {
  getEffectiveConfigSnapshot,
  processBatchFile,
};

export const transcriptionService = createTranscriptionService('record', defaultPorts);
export const captionTranscriptionService = createTranscriptionService('caption', defaultPorts);
