import type { AppConfig } from '../../types/config';
import type { PolishedSegment, TranslationSelection } from '../../types/llmTask';
import type { TranscriptSegment } from '../../types/transcript';
import { reportStreamingError, StreamingBatchQueue } from '../batch/streamingBatchQueue';
import {
  StreamingTranslationScheduler,
  type StreamingTranslationSchedulerOptions,
} from '../batch/streamingTranslationScheduler';
import type { polishService } from '../polishService';

interface Options
  extends Pick<
    StreamingTranslationSchedulerOptions,
    'translationService' | 'postProcessReplacements' | 'isCancelRequested' | 'onError'
  > {
  config: AppConfig;
  polish?: Pick<typeof polishService, 'polishSegmentsWithConfig'>;
  frequency?: number;
  translation: TranslationSelection;
  onUpdated: (ids: string[]) => void;
}

interface Revision {
  source: TranscriptSegment;
  ready?: TranscriptSegment;
}

/** One owner per ASR task. Only finalized polish outputs enter the translation queue. */
export class StreamingPostProcessingScheduler {
  private readonly revisions = new Map<string, Revision>();
  private readonly polish?: StreamingBatchQueue;
  private readyCount = 0;
  private translatedCount = 0;

  private setReady(revision: Revision, next: TranscriptSegment | undefined) {
    this.readyCount += Number(Boolean(next)) - Number(Boolean(revision.ready));
    this.translatedCount +=
      Number(Boolean(next?.translation?.trim())) -
      Number(Boolean(revision.ready?.translation?.trim()));
    revision.ready = next;
  }
  private translator?: StreamingTranslationScheduler;
  private selection: TranslationSelection;
  private closed = false;
  private drainProgressCallback?: (
    stage: 'polishing' | 'translating',
    localProgress: number
  ) => void;
  private activeDrainStage?: 'polishing' | 'translating';

  constructor(private readonly options: Options) {
    this.selection = options.translation;
    const polish = options.polish;
    if (polish) {
      this.polish = new StreamingBatchQueue(
        {
          ...options,
          batchSize: options.frequency && options.frequency > 0 ? options.frequency : 5,
        },
        (batch, signal) => this.polishBatch(polish, batch, signal),
        (batch) => this.publish(batch)
      );
    }
    if (this.selection.enabled) this.translator = this.createTranslator();
  }

  get translation() {
    return this.selection;
  }
  private get cancelled() {
    return this.closed || this.options.isCancelRequested();
  }

  private notify(ids: string[]) {
    try {
      this.options.onUpdated(ids);
    } catch (error) {
      reportStreamingError(this.options, error);
    }
  }

  private createTranslator() {
    const translator = new StreamingTranslationScheduler({
      ...this.options,
      ...this.selection,
      onBatchTranslated: (items) => {
        if (this.translator !== translator || this.cancelled) return;
        for (const { id, translation } of items) {
          const revision = this.revisions.get(id);
          if (revision?.ready) this.setReady(revision, { ...revision.ready, translation });
        }
        this.notify(items.map((item) => item.id));
        if (this.activeDrainStage === 'translating') {
          this.emitDrainProgress('translating');
        }
      },
    });
    return translator;
  }

  updateTranslation(selection: TranslationSelection) {
    if (this.cancelled) return;
    const changed =
      selection.targetLanguage !== this.selection.targetLanguage ||
      (selection.sourceLanguage || 'auto') !== (this.selection.sourceLanguage || 'auto');
    if (!changed && selection.enabled === this.selection.enabled) return;
    this.translator?.cancel();
    this.selection = selection;
    this.translator = selection.enabled ? this.createTranslator() : undefined;
    const cleared: string[] = [];
    for (const [id, revision] of this.revisions) {
      if (changed && revision.source.translation) {
        revision.source = { ...revision.source, translation: undefined };
      }
      if (!revision.ready) continue;
      if (changed && revision.ready.translation) {
        this.setReady(revision, { ...revision.ready, translation: undefined });
        cleared.push(id);
      }
      this.translator?.push(revision.ready);
    }
    if (cleared.length) this.notify(cleared);
    if (this.polish) this.translator?.flush(true);
  }

  push(segment: TranscriptSegment) {
    if (!segment.id || this.cancelled) return;
    const previous = this.revisions.get(segment.id);
    if (segment.isFinal === false || !segment.text.trim()) {
      if (previous) this.remove([segment.id]);
      return;
    }
    if (previous?.source.text === segment.text) return;
    if (previous) this.remove([segment.id]);
    const source = { ...segment };
    this.revisions.set(segment.id, { source });
    if (this.polish) this.polish.push(source);
    else this.publish([source]);
  }

  remove(ids: Iterable<string>) {
    for (const id of ids) {
      const revision = this.revisions.get(id);
      if (revision?.ready) this.setReady(revision, undefined);
      this.revisions.delete(id);
      this.polish?.remove(id);
      this.translator?.remove(id);
    }
  }

  /** ASR's final list is authoritative for IDs, timing and revisions, not for model outputs. */
  reconcile(segments: TranscriptSegment[]) {
    const ids = new Set(segments.map((segment) => segment.id));
    for (const id of this.revisions.keys()) if (!ids.has(id)) this.remove([id]);
    for (const segment of segments) this.push(segment);
  }

  apply(segment: TranscriptSegment): TranscriptSegment {
    const revision = this.revisions.get(segment.id);
    if (
      !revision?.ready ||
      segment.isFinal === false ||
      (segment.text !== revision.source.text && segment.text !== revision.ready.text)
    )
      return segment;
    const { text, translation } = revision.ready;
    if (segment.text === text && segment.translation === translation) return segment;
    return { ...segment, text, translation };
  }

  private async polishBatch(
    polish: NonNullable<Options['polish']>,
    batch: TranscriptSegment[],
    signal: AbortSignal
  ) {
    const pending = new Map(batch.map((segment) => [segment.id, segment]));
    const accept = (items: PolishedSegment[]) => {
      const ready: TranscriptSegment[] = [];
      for (const { id, text } of items) {
        const source = pending.get(id);
        if (!source || !text?.trim() || !this.polish?.isCurrent(source)) continue;
        pending.delete(id);
        ready.push(text === source.text ? source : { ...source, text, translation: undefined });
      }
      this.publish(ready);
    };
    const results = await polish.polishSegmentsWithConfig(
      this.options.config,
      batch,
      accept,
      undefined,
      { priority: 'normal', signal, cancelCheck: () => this.cancelled }
    );
    accept(results);
    if ([...pending.values()].some((segment) => this.polish?.isCurrent(segment))) {
      throw new Error(
        'Polish response omitted finalized text; using the original for missing segments.'
      );
    }
  }

  private publish(segments: TranscriptSegment[]) {
    if (this.cancelled) return;
    const ready: TranscriptSegment[] = [];
    for (const segment of segments) {
      const revision = this.revisions.get(segment.id);
      if (!revision || revision.ready) continue;
      // A language change may have invalidated a cached translation during polish.
      const output = segment.text === revision.source.text ? revision.source : segment;
      this.setReady(revision, output);
      ready.push(output);
    }
    if (!ready.length) return;
    if (this.polish) this.notify(ready.map((segment) => segment.id));
    if (this.activeDrainStage === 'polishing') {
      this.emitDrainProgress('polishing');
    }
    for (const segment of ready) {
      // A subscriber may have removed a user-edited segment while applying the rewrite.
      if (this.revisions.get(segment.id)?.ready === segment) this.translator?.push(segment);
    }
    if (this.polish) this.translator?.flush(true);
  }

  private emitDrainProgress(stage: 'polishing' | 'translating') {
    if (!this.drainProgressCallback) return;
    const total = this.revisions.size;
    if (total === 0) {
      this.drainProgressCallback(stage, 100);
      return;
    }
    const completed = stage === 'polishing' ? this.readyCount : this.translatedCount;
    const pct = Math.min(100, Math.round((completed / total) * 100));
    this.drainProgressCallback(stage, pct);
  }

  async drain(progress?: (stage: 'polishing' | 'translating', localProgress?: number) => void) {
    this.drainProgressCallback = progress
      ? (stage, localProgress) => progress(stage, localProgress)
      : undefined;
    try {
      if (this.polish && (this.polish.queueLength || this.polish.activeConcurrencyCount)) {
        this.activeDrainStage = 'polishing';
        this.emitDrainProgress('polishing');
        await this.polish.drain();
        this.emitDrainProgress('polishing');
      }
      if (
        this.translator &&
        (this.translator.queueLength || this.translator.activeConcurrencyCount)
      ) {
        this.activeDrainStage = 'translating';
        this.emitDrainProgress('translating');
        await this.translator.drain();
        this.emitDrainProgress('translating');
      }
    } finally {
      this.activeDrainStage = undefined;
      this.drainProgressCallback = undefined;
    }
  }

  cancel() {
    if (this.closed) return;
    this.closed = true;
    this.polish?.cancel();
    this.translator?.cancel();
  }
}
