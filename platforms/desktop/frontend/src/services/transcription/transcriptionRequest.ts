import type { StreamInputOptions } from '../../types/asr';
import type { AppConfig, AsrSelectionSlot } from '../../types/config';
import {
  type AsrTranscriptionRequest,
  isAsrRequestConfigured,
  isLlamaCppBatchRequest,
  resolveAsrTranscriptionRequest,
} from '../asrConfigService';
import { providerSupportsSpeakerDiarization } from '../onlineAsrProviders';
import { speakerService } from '../speakerService';
import type { ProcessBatchFileRequest } from '../tauri/recognizer';

interface StreamingRequestOptions {
  appConfig: AppConfig;
  instanceId: string;
  modelPathOverride?: string;
  language: string;
  enableItn: boolean;
  projectId?: string | null;
}

interface BatchRequestOptions {
  appConfig: AppConfig;
  filePath: string;
  saveToPath?: string | null;
  modelPathOverride?: string;
  language: string;
  enableItn: boolean;
  instanceId?: string;
  projectId?: string | null;
  enableSpeakerDiarization?: boolean;
  streamInputOptions?: StreamInputOptions | null;
}

interface ResolvedBatchTranscriptionRequest {
  request: ProcessBatchFileRequest;
  asrRequest: AsrTranscriptionRequest;
}

export function resolveStreamingSlot(
  instanceId: string
): Extract<AsrSelectionSlot, 'live' | 'caption' | 'voiceTyping'> {
  if (instanceId === 'voice-typing') {
    return 'voiceTyping';
  }
  if (instanceId === 'caption') {
    return 'caption';
  }
  return 'live';
}

function applyRuntimeOptions(
  request: AsrTranscriptionRequest,
  modelPathOverride: string | undefined,
  enableItn: boolean
): AsrTranscriptionRequest {
  if (request.engine === 'local') {
    return {
      ...request,
      modelPath: modelPathOverride ? modelPathOverride : request.modelPath,
      enableItn,
    };
  }

  return {
    ...request,
    enableItn,
  };
}

export function buildStreamingAsrRequest({
  appConfig,
  instanceId,
  modelPathOverride,
  language,
  enableItn,
  projectId,
}: StreamingRequestOptions): AsrTranscriptionRequest {
  const slot = resolveStreamingSlot(instanceId);
  const request = resolveAsrTranscriptionRequest(appConfig, slot, {
    language,
    projectId,
    // Voice typing applies the dictionary to the joined, formatted commit text.
    ...(slot === 'voiceTyping'
      ? { postprocessOptions: { textReplacementSets: [], dropFinalDotSegments: true } }
      : {}),
  });

  return {
    ...applyRuntimeOptions(request, modelPathOverride, enableItn),
    normalizationOptions: {
      enableTimeline: instanceId === 'record' ? (appConfig.enableTimeline ?? false) : false,
    },
    speakerProcessing:
      request.engine === 'online'
        ? null
        : speakerService.buildProcessingConfig(appConfig, 'live', projectId),
  };
}

export function buildBatchTranscriptionRequest({
  appConfig,
  filePath,
  saveToPath,
  modelPathOverride,
  language,
  enableItn,
  instanceId,
  projectId,
  enableSpeakerDiarization,
  streamInputOptions,
}: BatchRequestOptions): ResolvedBatchTranscriptionRequest {
  const resolvedBatchRequest = resolveAsrTranscriptionRequest(appConfig, 'batch', {
    language,
    projectId,
  });
  const runtimeRequest = applyRuntimeOptions(resolvedBatchRequest, modelPathOverride, enableItn);
  const rawAsrRequest = isLlamaCppBatchRequest(runtimeRequest)
    ? {
        ...runtimeRequest,
        language: 'auto',
        enableItn: false,
        hotwords: null,
        punctuationModel: null,
      }
    : runtimeRequest;
  const isOnline = rawAsrRequest.engine === 'online';
  const isLlamaCpp = isLlamaCppBatchRequest(rawAsrRequest);
  const asrRequest: AsrTranscriptionRequest =
    isOnline && enableSpeakerDiarization !== undefined && rawAsrRequest.onlineProvider
      ? {
          ...rawAsrRequest,
          onlineProvider: {
            ...rawAsrRequest.onlineProvider,
            config: {
              ...rawAsrRequest.onlineProvider.config,
              speakerDiarization: enableSpeakerDiarization,
            },
          },
        }
      : rawAsrRequest;
  const isCloudSpeakerEnabled =
    asrRequest.engine === 'online' &&
    providerSupportsSpeakerDiarization(asrRequest.onlineProvider?.providerId) &&
    asrRequest.onlineProvider.config?.speakerDiarization !== false;

  const speakerProcessing = isLlamaCpp
    ? null
    : isOnline
      ? isCloudSpeakerEnabled
        ? speakerService.buildProcessingConfig(appConfig, 'batch', projectId, {
            requireSegmentation: false,
            bypassEnabledCheck: true,
          })
        : null
      : speakerService.buildProcessingConfig(appConfig, 'batch', projectId, {
          ...(enableSpeakerDiarization !== undefined
            ? { enabledOverride: enableSpeakerDiarization }
            : {}),
        });

  const resolvedAsrRequest: AsrTranscriptionRequest = {
    ...(asrRequest.engine === 'local' && streamInputOptions
      ? { ...asrRequest, streamInputOptions }
      : asrRequest),
    speakerProcessing,
  };

  return {
    asrRequest: resolvedAsrRequest,
    request: {
      filePath,
      saveToPath: saveToPath || null,
      speakerProcessing,
      asrRequest: resolvedAsrRequest,
      ...(instanceId ? { instanceId } : {}),
    },
  };
}

export function isTranscriptionRequestConfigured(request: AsrTranscriptionRequest): boolean {
  return isAsrRequestConfigured(request);
}
