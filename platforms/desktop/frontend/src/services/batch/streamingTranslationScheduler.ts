import type { TranscriptTextReplacementRuleSet } from '../../bindings';
import type { AppConfig } from '../../types/config';
import type { TranslatedSegment } from '../../types/llmTask';
import type { TranscriptSegment } from '../../types/transcript';
import {
  translationService as defaultTranslationService,
  type TranslationService,
} from '../translationService';
import {
  reportStreamingError,
  type StreamingBatchOptions,
  StreamingBatchQueue,
} from './streamingBatchQueue';

export interface StreamingTranslationSchedulerOptions extends StreamingBatchOptions {
  config: AppConfig;
  targetLanguage: string;
  sourceLanguage?: string;
  postProcessReplacements?: TranscriptTextReplacementRuleSet[];
  onBatchTranslated: (translated: TranslatedSegment[]) => Promise<void> | void;
  translationService?: Pick<TranslationService, 'translateSegmentsWithConfig'>;
}

export class StreamingTranslationScheduler {
  private readonly queue: StreamingBatchQueue;
  private readonly latestById = new Map<string, TranscriptSegment>();
  private readonly translationsById = new Map<string, string>();

  constructor(private readonly options: StreamingTranslationSchedulerOptions) {
    this.queue = new StreamingBatchQueue(options, (batch, signal) =>
      this.executeBatch(batch, signal)
    );
  }

  get isCircuitBroken() {
    return this.queue.isCircuitBroken;
  }
  get activeConcurrencyCount() {
    return this.queue.activeConcurrencyCount;
  }
  get queueLength() {
    return this.queue.queueLength;
  }
  remove(id: string) {
    this.queue.remove(id);
    this.latestById.delete(id);
    this.translationsById.delete(id);
  }
  push(segment: TranscriptSegment): void {
    if (!segment.id || this.queue.cancelled) return;
    const previous = this.latestById.get(segment.id);
    if (
      previous?.text === segment.text &&
      (previous.isFinal !== false) === (segment.isFinal !== false)
    )
      return;

    const snapshot = { ...segment };
    this.latestById.set(segment.id, snapshot);
    this.queue.remove(segment.id);
    this.translationsById.delete(segment.id);
    if (snapshot.isFinal === false || !snapshot.text.trim()) return;
    if (snapshot.translation?.trim()) {
      this.translationsById.set(snapshot.id, snapshot.translation);
      return;
    }
    this.queue.push(snapshot);
  }

  flush(forceTrailing = false) {
    this.queue.flush(forceTrailing);
  }
  drain() {
    return this.queue.drain();
  }
  cancel() {
    this.queue.cancel();
  }

  private async executeBatch(batch: TranscriptSegment[], signal: AbortSignal): Promise<void> {
    const translateConfig: Pick<AppConfig, 'llmSettings' | 'translationLanguage'> = {
      ...this.options.config,
      translationLanguage: this.options.targetLanguage,
    };
    const submittedById = new Map(batch.map((segment) => [segment.id, segment]));
    const emittedById = new Map<string, string>();
    const publish = async (items: TranslatedSegment[]): Promise<void> => {
      if (this.queue.cancelled) return;

      const currentResults = items.filter((item) => {
        const source = submittedById.get(item.id);
        return (
          item.translation?.trim() &&
          source &&
          this.queue.isCurrent(source) &&
          emittedById.get(item.id) !== item.translation
        );
      });
      if (!currentResults.length) return;
      for (const item of currentResults) {
        emittedById.set(item.id, item.translation);
        this.translationsById.set(item.id, item.translation);
      }
      try {
        await this.options.onBatchTranslated(currentResults);
      } catch (callbackError) {
        reportStreamingError(this.options, callbackError);
      }
    };
    const results = await (
      this.options.translationService ?? defaultTranslationService
    ).translateSegmentsWithConfig(translateConfig, batch, (items) => publish(items), undefined, {
      priority: 'normal',
      signal,
      sourceLanguage: this.options.sourceLanguage,
      cancelCheck: () => this.queue.cancelled,
      postProcessReplacements: this.options.postProcessReplacements,
    });

    await publish(results);
    if (batch.some((segment) => this.queue.isCurrent(segment) && !emittedById.has(segment.id))) {
      throw new Error('Translation response omitted finalized text.');
    }
  }

  getTranslation(segment: TranscriptSegment): string | undefined {
    return segment.isFinal !== false && this.latestById.get(segment.id)?.text === segment.text
      ? this.translationsById.get(segment.id)
      : undefined;
  }
}
