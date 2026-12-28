import { applyTranscriptUpdateToSession } from '../stores/transcriptCoordinator';
import { useTranscriptStore } from '../stores/transcriptStore';
import type { AppConfig } from '../types/config';
import type { TranslationSelection } from '../types/llmTask';
import type { TranscriptSegment, TranscriptUpdate } from '../types/transcript';
import { logger } from '../utils/logger';
import { compileTextReplacements } from '../utils/textProcessing';
import { resolveEffectivePipelineReplacementSets } from '../utils/yamlDictionaryParser';
import { getFeatureLlmConfig, isFeatureLlmConfigComplete } from './llm/configUtils';
import {
  addLlmModel,
  findLlmModelId,
  getFeatureModelEntry,
  setFeatureModelSelection,
} from './llm/state';
import { StreamingPostProcessingScheduler } from './pipeline/streamingPostProcessingScheduler';
import { polishService } from './polishService';
import type { EffectivePipelineSnapshot } from './projectPipeline';
import { registerRecordingTranslation } from './recordingTranslationRuntime';
import { buildLocalNmtPostProcessReplacements } from './task/taskTarget';

/** Match the native live engine fallback for profiles predating feature model selection. */
function liveConfig(config: AppConfig): AppConfig {
  if (getFeatureModelEntry(config, 'translation')) return config;
  const engine = config.realtimeTranslationEngine?.toLowerCase();
  const provider = engine === 'online' ? 'google_translate_free' : 'local';
  const model =
    provider === 'google_translate_free'
      ? 'default'
      : engine && ['llama-cpp', 'llama_cpp', 'llamacpp'].includes(engine)
        ? config.realtimeTranslationModelId
        : 'auto';
  if (!model) return config;
  const settings = addLlmModel(config.llmSettings, { provider, model });
  return {
    ...config,
    llmSettings: setFeatureModelSelection(
      settings,
      'translation',
      findLlmModelId(settings, provider, model)
    ),
  };
}

/** Retains the ASR input separately from the last version written by this recording. */
export class RecordingStream {
  private readonly scheduler: StreamingPostProcessingScheduler;
  private readonly unregister: () => void;
  private readonly replaceText;
  private readonly displayed = new Map<string, TranscriptSegment>();
  private readonly sources = new Map<string, TranscriptSegment>();
  private readonly edited = new Set<string>();
  readonly config: AppConfig;
  private finished = false;
  private cancelled = false;

  /** A timeout must not start a second translation for a still-running request. */
  canRetryTranslation = (segment: TranscriptSegment) => this.finished && this.unchanged(segment);

  constructor(
    private readonly id: string,
    config: AppConfig,
    private readonly pipeline: EffectivePipelineSnapshot,
    projectId: string | null
  ) {
    this.config = liveConfig(config);
    this.replaceText = compileTextReplacements(
      resolveEffectivePipelineReplacementSets(
        config.dictionaryContent,
        config.textReplacementSets,
        pipeline,
        projectId,
        'asr'
      )
    );
    this.scheduler = new StreamingPostProcessingScheduler({
      config: { ...this.config, polishPresetId: pipeline.polishPresetId || config.polishPresetId },
      polish: isFeatureLlmConfigComplete(config, 'polish') ? polishService : undefined,
      frequency: pipeline.autoPolishFrequency,
      translation: {
        enabled: Boolean(pipeline.autoTranslate || config.realtimeTranslationEnabled),
        sourceLanguage:
          config.realtimeTranslationSourceLanguage === 'auto'
            ? undefined
            : config.realtimeTranslationSourceLanguage,
        targetLanguage:
          (config.realtimeTranslationEnabled && config.realtimeTranslationTargetLanguage) ||
          pipeline.targetLanguage ||
          config.translationLanguage ||
          'zh',
      },
      postProcessReplacements:
        getFeatureLlmConfig(this.config, 'translation')?.strategy === 'local_nmt'
          ? buildLocalNmtPostProcessReplacements(pipeline)
          : undefined,
      onUpdated: (ids) => this.patch(ids),
      onError: (error) => logger.warn('[RecordingStream] Post-processing failed:', error),
      isCancelRequested: () => false,
    });
    this.unregister = registerRecordingTranslation(id, this);
  }

  get translation() {
    return this.scheduler.translation;
  }
  updateTranslation(change: Partial<TranslationSelection>) {
    this.scheduler.updateTranslation({
      ...this.translation,
      ...change,
      enabled: this.pipeline.autoTranslate || (change.enabled ?? this.translation.enabled),
    });
  }

  private clean(segment: TranscriptSegment) {
    if (!segment.isFinal) return segment;
    const text = this.replaceText(segment.text);
    return text === segment.text ? segment : { ...segment, text };
  }

  private unchanged(segment: TranscriptSegment) {
    const previous = this.displayed.get(segment.id);
    if (
      previous &&
      (segment.text !== previous.text ||
        segment.translation !== previous.translation ||
        segment.draftTranslation)
    ) {
      this.edited.add(segment.id);
      this.scheduler.remove([segment.id]);
    }
    return !this.edited.has(segment.id);
  }

  /** Called before ASR publication so repeated finals cannot replace a completed rewrite. */
  prepare(update: TranscriptUpdate): TranscriptUpdate {
    this.scheduler.remove(update.removeIds);
    for (const id of update.removeIds) {
      this.sources.delete(id);
      this.displayed.delete(id);
    }
    const current = useTranscriptStore.getState().sessions[this.id]?.segments;
    const upsertSegments: TranscriptSegment[] = [];
    const byId =
      current && update.upsertSegments.length > 1
        ? new Map(current.map((segment) => [segment.id, segment]))
        : undefined;
    for (const raw of update.upsertSegments) {
      if (this.displayed.has(raw.id)) {
        const existing = byId ? byId.get(raw.id) : current?.findLast((item) => item.id === raw.id);
        if (!existing || !this.unchanged(existing)) continue;
      }
      const source = this.clean(raw);
      const segment =
        this.sources.get(raw.id)?.text === source.text ? this.scheduler.apply(source) : source;
      this.sources.set(raw.id, source);
      this.displayed.set(segment.id, segment);
      upsertSegments.push(segment);
    }
    return { removeIds: update.removeIds, upsertSegments };
  }

  enqueue(update: TranscriptUpdate) {
    for (const { id } of update.upsertSegments) {
      const source = this.sources.get(id);
      if (source) this.scheduler.push(source);
    }
  }

  private patch(ids: string[]) {
    const session = useTranscriptStore.getState().sessions[this.id];
    if (!session) return;
    const changed = new Set(ids);
    const upsertSegments: TranscriptSegment[] = [];
    for (let index = session.segments.length - 1; index >= 0 && changed.size; index--) {
      const current = session.segments[index];
      if (!changed.delete(current.id) || !this.unchanged(current)) continue;
      const next = this.scheduler.apply(current);
      if (next === current) continue;
      this.displayed.set(current.id, next);
      upsertSegments.push(next);
    }
    // Deleted rows should not reach the translation stage either.
    this.scheduler.remove(changed);
    if (upsertSegments.length)
      applyTranscriptUpdateToSession(this.id, {
        removeIds: [],
        upsertSegments: upsertSegments.reverse(),
      });
  }

  async finish(segments: TranscriptSegment[]) {
    this.unregister();
    // Stop may promote the last partial without another ASR event.
    const inputs: TranscriptSegment[] = [];
    for (const segment of segments) {
      if (!this.unchanged(segment)) continue;
      const source = this.sources.get(segment.id);
      if (source?.isFinal) inputs.push(source);
      else {
        const clean = this.clean(segment);
        this.sources.set(segment.id, clean);
        this.displayed.set(segment.id, segment);
        inputs.push(clean);
      }
    }
    this.scheduler.reconcile(inputs);
    await this.scheduler.drain();
    this.finished = !this.cancelled;
  }

  merge(segments: TranscriptSegment[]) {
    return segments.map((segment) => {
      if (!this.unchanged(segment)) return segment;
      const source = this.sources.get(segment.id);
      if (!source) return segment;
      const result = this.scheduler.apply(source);
      if (segment.text === result.text && segment.translation === result.translation)
        return segment;
      const merged = { ...segment, text: result.text, translation: result.translation };
      this.displayed.set(segment.id, merged);
      return merged;
    });
  }

  /** Returns the pure first-ASR baseline (dictionary-cleaned, without streaming polish/translation). */
  buildInitialSegments(segments: TranscriptSegment[]): TranscriptSegment[] {
    return segments.map((segment) => {
      const source = this.sources.get(segment.id);
      const base = source?.isFinal ? source : this.clean(segment);
      if (
        base.text === segment.text &&
        segment.translation === undefined &&
        segment.draftTranslation === undefined
      ) {
        return segment;
      }
      return {
        ...segment,
        text: base.text,
        translation: undefined,
        draftTranslation: undefined,
      };
    });
  }

  cancel() {
    if (this.cancelled) return;
    this.cancelled = true;
    this.unregister();
    this.scheduler.cancel();
  }
}
