import type { TranscriptTextReplacementRuleSet } from '../../bindings';
import type { AppConfig } from '../../types/config';
import type { TranslatedSegment } from '../../types/llmTask';
import type { TranscriptSegment } from '../../types/transcript';
import { isLlmJobCancelledError } from '../llm/llmJobScheduler';
import {
  translationService as defaultTranslationService,
  type TranslationService,
} from '../translationService';

export interface StreamingTranslationSchedulerOptions {
  config: AppConfig;
  targetLanguage: string;
  sourceLanguage?: string;
  batchSize?: number;
  maxWaitMs?: number;
  maxConcurrency?: number;
  postProcessReplacements?: TranscriptTextReplacementRuleSet[];
  onBatchTranslated: (translated: TranslatedSegment[]) => Promise<void> | void;
  onError?: (error: unknown) => void;
  isCancelRequested: () => boolean;
  translationService?: Pick<TranslationService, 'translateSegmentsWithConfig'>;
}

export class StreamingTranslationScheduler {
  private queue = new Map<string, TranscriptSegment>();
  private latestById = new Map<string, TranscriptSegment>();
  private translationsById: Map<string, string> = new Map();
  private activeConcurrency = 0;
  private consecutiveErrors = 0;
  private circuitBroken = false;
  private flushTimer: ReturnType<typeof setTimeout> | null = null;
  private inFlightPromises: Set<Promise<void>> = new Set();
  private cancelled = false;
  private readonly abortController = new AbortController();

  private readonly batchSize: number;
  private readonly maxWaitMs: number;
  private readonly maxConcurrency: number;
  private readonly translationService: Pick<TranslationService, 'translateSegmentsWithConfig'>;

  constructor(private readonly options: StreamingTranslationSchedulerOptions) {
    this.batchSize = options.batchSize ?? 6;
    this.maxWaitMs = options.maxWaitMs ?? 2500;
    this.maxConcurrency = options.maxConcurrency ?? 2;
    this.translationService = options.translationService ?? defaultTranslationService;
  }

  get isCircuitBroken(): boolean {
    return this.circuitBroken;
  }

  get activeConcurrencyCount(): number {
    return this.activeConcurrency;
  }

  get queueLength(): number {
    return this.queue.size;
  }

  push(segment: TranscriptSegment): void {
    if (!segment.id || this.cancelled || this.options.isCancelRequested()) return;
    const previous = this.latestById.get(segment.id);
    if (
      previous?.text === segment.text &&
      (previous.isFinal !== false) === (segment.isFinal !== false)
    )
      return;

    const snapshot = { ...segment };
    this.latestById.set(segment.id, snapshot);
    this.queue.delete(segment.id);
    this.translationsById.delete(segment.id);
    if (snapshot.isFinal === false || !snapshot.text.trim()) return;
    if (snapshot.translation?.trim()) {
      this.translationsById.set(snapshot.id, snapshot.translation);
      return;
    }
    if (this.circuitBroken) return;
    this.queue.set(snapshot.id, snapshot);

    if (this.queue.size >= this.batchSize) {
      void this.flush();
    } else if (!this.flushTimer) {
      this.flushTimer = setTimeout(() => {
        this.flushTimer = null;
        void this.flush(true);
      }, this.maxWaitMs);
    }
  }

  async flush(forceTrailing = false): Promise<void> {
    if (this.flushTimer) {
      clearTimeout(this.flushTimer);
      this.flushTimer = null;
    }

    if (this.circuitBroken || this.cancelled || this.options.isCancelRequested()) {
      return;
    }

    while (
      this.queue.size > 0 &&
      this.activeConcurrency < this.maxConcurrency &&
      (this.queue.size >= this.batchSize || forceTrailing) &&
      !this.circuitBroken &&
      !this.cancelled &&
      !this.options.isCancelRequested()
    ) {
      const batch: TranscriptSegment[] = [];
      for (const segment of this.queue.values()) {
        batch.push(segment);
        this.queue.delete(segment.id);
        if (batch.length === this.batchSize) break;
      }
      this.activeConcurrency += 1;

      const { promise: batchPromise, resolve: resolveBatchPromise } = Promise.withResolvers<void>();
      this.inFlightPromises.add(batchPromise);

      void this.executeBatch(batch).finally(() => {
        this.activeConcurrency -= 1;
        this.inFlightPromises.delete(batchPromise);
        resolveBatchPromise();

        if (!this.cancelled && !this.circuitBroken && !this.options.isCancelRequested()) {
          if (this.queue.size >= this.batchSize) {
            void this.flush();
          } else if (this.queue.size > 0 && !this.flushTimer) {
            this.flushTimer = setTimeout(() => {
              this.flushTimer = null;
              void this.flush(true);
            }, this.maxWaitMs);
          }
        }
      });
    }

    if (
      this.queue.size > 0 &&
      !this.flushTimer &&
      !this.circuitBroken &&
      !this.cancelled &&
      !this.options.isCancelRequested()
    ) {
      this.flushTimer = setTimeout(() => {
        this.flushTimer = null;
        void this.flush(true);
      }, this.maxWaitMs);
    }
  }

  private async executeBatch(batch: TranscriptSegment[]): Promise<void> {
    try {
      const translateConfig: Pick<AppConfig, 'llmSettings' | 'translationLanguage'> = {
        ...this.options.config,
        translationLanguage: this.options.targetLanguage,
      };
      const submittedById = new Map(batch.map((segment) => [segment.id, segment]));
      const emittedById = new Map<string, string>();
      const publish = async (items: TranslatedSegment[]): Promise<void> => {
        if (this.cancelled || this.options.isCancelRequested()) return;

        const currentResults = items.filter(
          (item) =>
            item.translation?.trim() &&
            submittedById.has(item.id) &&
            submittedById.get(item.id) === this.latestById.get(item.id) &&
            emittedById.get(item.id) !== item.translation
        );
        if (!currentResults.length) return;
        for (const item of currentResults) {
          emittedById.set(item.id, item.translation);
          this.translationsById.set(item.id, item.translation);
        }
        try {
          await this.options.onBatchTranslated(currentResults);
        } catch (callbackError) {
          this.options.onError?.(callbackError);
        }
      };
      const results = await this.translationService.translateSegmentsWithConfig(
        translateConfig,
        batch,
        (items) => publish(items),
        undefined,
        {
          priority: 'normal',
          signal: this.abortController.signal,
          sourceLanguage: this.options.sourceLanguage,
          cancelCheck: () => this.cancelled || this.options.isCancelRequested(),
          postProcessReplacements: this.options.postProcessReplacements,
        }
      );

      if (this.cancelled || this.options.isCancelRequested()) {
        return;
      }

      this.consecutiveErrors = 0;
      await publish(results);
    } catch (error) {
      if (isLlmJobCancelledError(error) || this.cancelled || this.options.isCancelRequested()) {
        return;
      }
      this.consecutiveErrors += 1;
      try {
        this.options.onError?.(error);
      } catch {
        // Ignore subscriber handler errors to prevent unhandled rejections
      }
      if (this.consecutiveErrors >= 3) {
        this.circuitBroken = true;
        this.queue.clear();
      }
    }
  }

  async drain(): Promise<void> {
    try {
      if (this.flushTimer) {
        clearTimeout(this.flushTimer);
        this.flushTimer = null;
      }

      while (
        this.queue.size > 0 &&
        !this.circuitBroken &&
        !this.cancelled &&
        !this.options.isCancelRequested()
      ) {
        if (this.activeConcurrency < this.maxConcurrency) {
          void this.flush(true);
        } else if (this.inFlightPromises.size > 0) {
          await Promise.race(Array.from(this.inFlightPromises));
        } else {
          break;
        }
      }

      if (this.inFlightPromises.size > 0) {
        await Promise.allSettled(Array.from(this.inFlightPromises));
      }
    } finally {
      if (this.flushTimer) {
        clearTimeout(this.flushTimer);
        this.flushTimer = null;
      }
    }
  }

  cancel(): void {
    this.cancelled = true;
    this.abortController.abort();
    if (this.flushTimer) {
      clearTimeout(this.flushTimer);
      this.flushTimer = null;
    }
    this.queue.clear();
  }

  getTranslation(segment: TranscriptSegment): string | undefined {
    return segment.isFinal !== false && this.latestById.get(segment.id)?.text === segment.text
      ? this.translationsById.get(segment.id)
      : undefined;
  }
}
