import type {
  AsrTranscriptionRequest_Deserialize as CoreAsrTranscriptionRequest,
  ModelFileConfig_Deserialize as CoreModelFileConfig,
  SpeakerProcessingConfig_Deserialize as CoreSpeakerProcessingConfig,
} from '../../bindings';
import type { AsrTranscriptionRequest } from '../../types/asr';
import type { SpeakerProcessingConfig } from '../../types/speaker';
import type { TranscriptSegment } from '../../types/transcript';
import { TauriCommand } from './commands';
import type { TauriCommandArgs } from './contracts';
import { invokeTauri } from './invoke';

type CoreProcessBatchFileRequest = TauriCommandArgs<
  typeof TauriCommand.recognizer.processBatchFile
>;

export type ProcessBatchFileRequest = Omit<
  CoreProcessBatchFileRequest,
  'asrRequest' | 'speakerProcessing'
> & {
  asrRequest: AsrTranscriptionRequest;
  speakerProcessing: SpeakerProcessingConfig | null;
};

function finiteNumber(value: number, path: string): number {
  if (!Number.isFinite(value)) {
    throw new TypeError(`${path} must be a finite number`);
  }
  return value;
}

function normalizeModelFileConfig(
  config: Extract<AsrTranscriptionRequest, { engine: 'local' }>['fileConfig']
): CoreModelFileConfig | undefined {
  if (!config) {
    return undefined;
  }

  return {
    encoder: config.encoder ?? null,
    decoder: config.decoder ?? null,
    model: config.model ?? null,
    joiner: config.joiner ?? null,
    tokens: config.tokens ?? null,
    convFrontend: config.convFrontend ?? null,
    encoderAdaptor: config.encoderAdaptor ?? null,
    llm: config.llm ?? null,
    embedding: config.embedding ?? null,
    tokenizer: config.tokenizer ?? null,
    mmproj: config.mmproj ?? null,
    preprocessor: config.preprocessor ?? null,
    uncachedDecoder: config.uncachedDecoder ?? null,
    cachedDecoder: config.cachedDecoder ?? null,
    mergedDecoder: config.mergedDecoder ?? null,
    sourceSpm: config.sourceSpm ?? null,
    targetSpm: config.targetSpm ?? null,
    vocab: config.vocab ?? null,
  };
}

export function normalizeAsrRequest(request: AsrTranscriptionRequest): CoreAsrTranscriptionRequest {
  const common = {
    mode: request.mode,
    language: request.language,
    enableItn: request.enableItn,
    normalizationOptions: request.normalizationOptions,
    postprocessOptions: request.postprocessOptions,
    hotwords: request.hotwords,
    speakerProcessing: normalizeSpeakerProcessing(request.speakerProcessing ?? null),
  };

  if (request.engine === 'online') {
    return {
      ...common,
      engine: 'online',
      onlineProvider: request.onlineProvider,
      ...(request.ffmpegEnabled !== undefined ? { ffmpegEnabled: request.ffmpegEnabled } : {}),
      ...(request.ffmpegPath !== undefined ? { ffmpegPath: request.ffmpegPath } : {}),
    };
  }

  const fileConfig = normalizeModelFileConfig(request.fileConfig);
  return {
    ...common,
    engine: 'local',
    localEngine: request.localEngine ?? 'sherpa-onnx',
    modelId: request.modelId ?? null,
    modelPath: request.modelPath,
    numThreads: request.numThreads,
    punctuationModel: request.punctuationModel,
    alignmentModel: request.alignmentModel ?? null,
    vadModel: request.vadModel,
    vadBuffer: finiteNumber(request.vadBuffer, 'asrRequest.vadBuffer'),
    batchSegmentationMode: request.batchSegmentationMode ?? 'vad',
    modelType: request.modelType,
    fileConfig: fileConfig ?? null,
    gpuAcceleration: request.gpuAcceleration ?? null,
    initialRefreshRateMs: request.initialRefreshRateMs ?? null,
    enablePartialDecoding: request.enablePartialDecoding ?? null,
    ffmpegEnabled: request.ffmpegEnabled ?? null,
    ffmpegPath: request.ffmpegPath ?? null,
    ...(request.streamInputOptions
      ? {
          streamInputOptions: {
            audioStreamIndex: request.streamInputOptions.audioStreamIndex ?? null,
            userAgent: request.streamInputOptions.userAgent ?? null,
            expectedDurationSeconds:
              typeof request.streamInputOptions.expectedDurationSeconds === 'number' &&
              Number.isFinite(request.streamInputOptions.expectedDurationSeconds) &&
              request.streamInputOptions.expectedDurationSeconds > 0
                ? request.streamInputOptions.expectedDurationSeconds
                : null,
            startOffsetSeconds:
              typeof request.streamInputOptions.startOffsetSeconds === 'number' &&
              Number.isFinite(request.streamInputOptions.startOffsetSeconds) &&
              request.streamInputOptions.startOffsetSeconds > 0
                ? request.streamInputOptions.startOffsetSeconds
                : null,
          },
        }
      : {}),
  };
}

function normalizeSpeakerProcessing(
  config: SpeakerProcessingConfig | null
): CoreSpeakerProcessingConfig | null {
  if (!config) {
    return null;
  }

  return {
    speakerSegmentationModelPath: config.speakerSegmentationModelPath ?? null,
    speakerEmbeddingModelPath: config.speakerEmbeddingModelPath ?? null,
    speakerProfiles:
      config.speakerProfiles?.map((profile) => ({
        ...profile,
        samples: profile.samples.map((sample) => ({
          ...sample,
          durationSeconds: finiteNumber(
            sample.durationSeconds,
            `speakerProcessing.speakerProfiles.${profile.id}.samples.${sample.id}.durationSeconds`
          ),
        })),
      })) ?? null,
    sensitivity: config.sensitivity ?? null,
  };
}

export async function prepareLiveTranscription(asrRequest: AsrTranscriptionRequest): Promise<void> {
  await invokeTauri(TauriCommand.recognizer.prepareLive, {
    asrRequest: normalizeAsrRequest(asrRequest),
  });
}

export async function createExternalLiveSource() {
  return invokeTauri(TauriCommand.recognizer.createExternalSource);
}

export async function startExternalLiveTranscription(request: {
  consumerId: string;
  sourceToken: string;
  gain: number;
  recordingSessionId?: string;
  externalTranslation?: boolean;
  asrRequest: AsrTranscriptionRequest;
}) {
  return invokeTauri(TauriCommand.recognizer.startExternalLive, {
    ...request,
    asrRequest: normalizeAsrRequest(request.asrRequest),
  });
}

export async function feedExternalLiveSource(
  sourceToken: string,
  samples: Uint8Array
): Promise<void> {
  await invokeTauri(TauriCommand.recognizer.feedExternalSource, { sourceToken, samples });
}

export async function retireExternalLiveSource(sourceToken: string): Promise<void> {
  await invokeTauri(TauriCommand.recognizer.retireExternalSource, { sourceToken });
}

export interface StartNativeLiveTranscriptionRequest {
  consumerId: string;
  sourceKind: 'system' | 'microphone';
  deviceName: string | null;
  outputPath: string | null;
  gain: number;
  recordingSessionId?: string;
  externalTranslation?: boolean;
  asrRequest: AsrTranscriptionRequest;
}

export async function startNativeLiveTranscription(request: StartNativeLiveTranscriptionRequest) {
  return invokeTauri(TauriCommand.recognizer.startNativeLive, {
    ...request,
    asrRequest: normalizeAsrRequest(request.asrRequest),
  });
}

export async function pauseNativeLiveTranscription(
  consumerId: string,
  sourceKind: 'system' | 'microphone'
): Promise<void> {
  await invokeTauri(TauriCommand.recognizer.pauseNativeLive, { consumerId, sourceKind });
}

export async function resumeNativeLiveTranscription(request: {
  consumerId: string;
  sourceKind: 'system' | 'microphone';
  gain: number;
  recordingSessionId?: string;
  externalTranslation?: boolean;
  asrRequest: AsrTranscriptionRequest;
}) {
  return invokeTauri(TauriCommand.recognizer.resumeNativeLive, {
    ...request,
    asrRequest: normalizeAsrRequest(request.asrRequest),
  });
}

export async function stopNativeLiveTranscription(
  consumerId: string,
  sourceKind: 'system' | 'microphone',
  recordingSessionId?: string
): Promise<string> {
  return invokeTauri(TauriCommand.recognizer.stopNativeLive, {
    consumerId,
    sourceKind,
    ...(recordingSessionId ? { recordingSessionId } : {}),
  });
}

export async function stopLiveTranscription(
  consumerId: string,
  recordingSessionId?: string
): Promise<void> {
  await invokeTauri(TauriCommand.recognizer.stopLive, {
    consumerId,
    ...(recordingSessionId ? { recordingSessionId } : {}),
  });
}

export async function getLiveTranscriptionMetrics() {
  return invokeTauri(TauriCommand.recognizer.getLiveMetrics);
}

export async function processBatchFile(
  request: ProcessBatchFileRequest
): Promise<TranscriptSegment[]> {
  return invokeTauri(TauriCommand.recognizer.processBatchFile, {
    ...request,
    speakerProcessing: normalizeSpeakerProcessing(request.speakerProcessing),
    asrRequest: normalizeAsrRequest(request.asrRequest),
  });
}

/** Cancels an in-flight batch transcription task by its instance ID. */
export async function cancelBatchTask(instanceId: string): Promise<void> {
  await invokeTauri(TauriCommand.recognizer.cancelBatchTask, { instanceId });
}

/** Notifies the backend whether the frontend batch queue has active or pending items. */
export async function setBatchQueueActive(active: boolean): Promise<void> {
  await invokeTauri(TauriCommand.recognizer.setBatchQueueActive, { active });
}

/** Tests the connectivity and authentication of an online ASR provider. */
export async function testOnlineAsrProvider(
  providerId: string,
  config: Record<string, unknown>
): Promise<number> {
  return invokeTauri(TauriCommand.recognizer.testOnlineAsrProvider, {
    providerId,
    config,
  });
}

export interface ToggleLiveTranslationOptions {
  enabled: boolean;
  sourceLang?: string | null;
  targetLang?: string | null;
  catchupSegments?: TranscriptSegment[] | null;
}

/** Toggles real-time streaming translation on the active live transcription session. */
export async function toggleLiveTranslation(options: ToggleLiveTranslationOptions): Promise<void> {
  await invokeTauri(TauriCommand.recognizer.toggleLiveTranslation, {
    enabled: options.enabled,
    sourceLang: options.sourceLang ?? null,
    targetLang: options.targetLang ?? null,
    catchupSegments: options.catchupSegments ?? null,
  });
}
