import type {
  AsrMode,
  OnlineAsrProviderConfig,
  OnlineAsrProviderId,
  TextReplacementRuleSet,
} from './config';
import type { ModelFileConfig } from './model';
import type { SpeakerProcessingConfig } from './speaker';

export type OnlineAsrProviderRequest = {
  providerId: OnlineAsrProviderId;
  profileId: string;
  config: OnlineAsrProviderConfig;
};

export type LocalAsrEngine = 'sherpa-onnx' | 'llama-cpp';

export type TranscriptPostprocessOptions = {
  textReplacementSets: TextReplacementRuleSet[];
  dropFinalDotSegments: boolean;
};

export type AsrTranscriptionRequestBase = {
  mode: AsrMode;
  language: string;
  enableItn: boolean;
  normalizationOptions: {
    enableTimeline: boolean;
  };
  postprocessOptions: TranscriptPostprocessOptions;
  hotwords: string | null;
  speakerProcessing?: SpeakerProcessingConfig | null;
};

export type StreamInputOptions = {
  audioStreamIndex?: number | null;
  userAgent?: string | null;
  expectedDurationSeconds?: number | null;
  startOffsetSeconds?: number | null;
};

export type LocalAsrRequest = AsrTranscriptionRequestBase & {
  engine: 'local';
  localEngine?: LocalAsrEngine;
  modelId: string | null;
  modelPath: string;
  numThreads: number;
  punctuationModel: string | null;
  alignmentModel?: string | null;
  vadModel: string | null;
  vadBuffer: number;
  batchSegmentationMode?: 'vad' | 'whole';
  modelType: string;
  fileConfig?: ModelFileConfig;
  gpuAcceleration?: string;
  initialRefreshRateMs?: number | null;
  ffmpegEnabled?: boolean | null;
  ffmpegPath?: string | null;
  enablePartialDecoding?: boolean | null;
  streamInputOptions?: StreamInputOptions | null;
};

export type OnlineAsrRequest = AsrTranscriptionRequestBase & {
  engine: 'online';
  onlineProvider: OnlineAsrProviderRequest;
  ffmpegEnabled?: boolean | null;
  ffmpegPath?: string | null;
};

export type AsrTranscriptionRequest = LocalAsrRequest | OnlineAsrRequest;
