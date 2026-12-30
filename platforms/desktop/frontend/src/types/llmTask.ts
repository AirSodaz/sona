import type {
  LlmSegmentInput as GeneratedLlmSegmentInput,
  LlmTaskChunkPayload as GeneratedLlmTaskChunkPayload,
  LlmTaskProgressPayload as GeneratedLlmTaskProgressPayload,
  LlmTaskTextPayload as GeneratedLlmTaskTextPayload,
  LlmTaskType as GeneratedLlmTaskType,
  PolishedSegment as GeneratedPolishedSegment,
  PolishMode as GeneratedPolishMode,
  SummarySegmentInput as GeneratedSummarySegmentInput,
  TranscriptSummaryResult as GeneratedTranscriptSummaryResult,
  TranslatedSegment as GeneratedTranslatedSegment,
  TranscriptTextReplacementRuleSet,
} from '../bindings';
import type { HistoryItem } from './history';
import type {
  HistorySummaryPayload,
  LlmConfig,
  ResolvedSummaryTemplate,
  SummaryTemplateId,
  TranscriptSegment,
} from './transcript';

export type LlmTaskType = GeneratedLlmTaskType;
export type LlmSegmentInput = GeneratedLlmSegmentInput;
export type PolishedSegment = GeneratedPolishedSegment;
export type TranslatedSegment = GeneratedTranslatedSegment;
export type PolishMode = GeneratedPolishMode;

export interface PolishSegmentsRequest {
  taskId: string;
  config: LlmConfig;
  segments: LlmSegmentInput[];
  chunkSize?: number;
  context?: string;
  keywords?: string;
  mode?: PolishMode;
}

export interface TranslationSelection {
  enabled: boolean;
  targetLanguage: string;
  sourceLanguage?: string;
}

export interface TranslateSegmentsRequest {
  taskId: string;
  config: LlmConfig;
  segments: LlmSegmentInput[];
  chunkSize?: number;
  targetLanguage: string;
  targetLanguageName?: string;
  sourceLanguage?: string;
  context?: string;
  keywords?: string;
  postProcessReplacements?: TranscriptTextReplacementRuleSet[];
}

export type SummarySegmentInput = Omit<GeneratedSummarySegmentInput, 'start' | 'end'> & {
  start: number;
  end: number;
};

export interface SummarizeTranscriptRequest {
  taskId: string;
  config: LlmConfig;
  template: ResolvedSummaryTemplate;
  segments: SummarySegmentInput[];
  chunkCharBudget?: number;
}

export type TranscriptSummaryResult = GeneratedTranscriptSummaryResult & {
  templateId: SummaryTemplateId;
};

interface TranscriptLlmJobRequestBase {
  taskId: string;
  taskType: LlmTaskType;
  jobHistoryId?: string | null;
  projectId?: string | null;
  config: LlmConfig;
  segments: TranscriptSegment[];
  snapshotLabel?: string;
}

export interface TranslateTranscriptLlmJobRequest extends TranscriptLlmJobRequestBase {
  taskType: 'translate';
  targetLanguage: string;
  targetLanguageName?: string;
  sourceLanguage?: string;
  keywords?: string;
  postProcessReplacements?: TranscriptTextReplacementRuleSet[];
}

export interface PolishTranscriptLlmJobRequest extends TranscriptLlmJobRequestBase {
  taskType: 'polish';
  context?: string;
  keywords?: string;
  mode?: PolishMode;
}

export interface SummaryTranscriptLlmJobRequest extends TranscriptLlmJobRequestBase {
  taskType: 'summary';
  template: ResolvedSummaryTemplate;
}

export type TranscriptLlmJobRequest =
  TranslateTranscriptLlmJobRequest | PolishTranscriptLlmJobRequest | SummaryTranscriptLlmJobRequest;

export interface TranscriptLlmJobResult {
  taskId: string;
  taskType: LlmTaskType;
  jobHistoryId?: string | null;
  segments?: TranscriptSegment[];
  summary?: HistorySummaryPayload;
  historyItem?: Partial<HistoryItem>;
}

export type LlmTaskProgressPayload = GeneratedLlmTaskProgressPayload;

export type LlmTaskTextPayload = Omit<GeneratedLlmTaskTextPayload, 'taskType' | 'reset'> & {
  taskType: 'summary';
  reset?: boolean;
};

export type PolishTaskChunkPayload = Omit<
  GeneratedLlmTaskChunkPayload<PolishedSegment>,
  'taskType'
> & {
  taskType: 'polish';
};

export type TranslateTaskChunkPayload = Omit<
  GeneratedLlmTaskChunkPayload<TranslatedSegment>,
  'taskType'
> & {
  taskType: 'translate';
};

export type LlmTaskChunkPayload = PolishTaskChunkPayload | TranslateTaskChunkPayload;
