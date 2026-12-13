import type { TranscriptSegment } from '../../types/transcript';
import { isLlmJobCancelledError } from '../llm/llmJobScheduler';

export interface StreamingBatchOptions {
  batchSize?: number;
  maxWaitMs?: number;
  maxConcurrency?: number;
  isCancelRequested: () => boolean;
  onError?: (error: unknown) => void;
}

/** A failing observer must not interrupt fallback or leave drain waiting on pending work. */
export function reportStreamingError(options: StreamingBatchOptions, error: unknown) {
  try {
    options.onError?.(error);
  } catch {
    // Diagnostics are best-effort.
  }
}

/** A new snapshot is also a revision token: even A → B → A invalidates the first A. */
export class StreamingBatchQueue {
  private readonly pending = new Map<string, TranscriptSegment>();
  private readonly latest = new Map<string, TranscriptSegment>();
  private readonly active = new Set<Promise<void>>();
  private readonly controller = new AbortController();
  private readonly stopped = Promise.withResolvers<void>();
  private timer?: ReturnType<typeof setTimeout>;
  private trailing = false;
  private failures = 0;

  constructor(
    private readonly options: StreamingBatchOptions,
    private readonly execute: (batch: TranscriptSegment[], signal: AbortSignal) => Promise<void>,
    private readonly fallback?: (segments: TranscriptSegment[]) => void
  ) {}

  get queueLength() {
    return this.pending.size;
  }
  get activeConcurrencyCount() {
    return this.active.size;
  }
  get isCircuitBroken() {
    return this.failures >= 3;
  }
  get cancelled() {
    return this.controller.signal.aborted || this.options.isCancelRequested();
  }

  isCurrent(segment: TranscriptSegment) {
    return !this.cancelled && this.latest.get(segment.id) === segment;
  }

  remove(id: string) {
    this.latest.delete(id);
    this.pending.delete(id);
    if (!this.pending.size) this.resetTimer();
  }

  push(segment: TranscriptSegment) {
    if (this.cancelled) return;
    const snapshot = { ...segment };
    if (this.isCircuitBroken) {
      this.remove(snapshot.id);
      this.fallback?.([snapshot]);
      return;
    }
    this.latest.set(snapshot.id, snapshot);
    this.pending.set(snapshot.id, snapshot);
    this.flush();
  }

  private resetTimer() {
    clearTimeout(this.timer);
    this.timer = undefined;
    this.trailing = false;
  }

  flush(force = false) {
    if (this.cancelled || this.isCircuitBroken) return;
    this.trailing ||= force;
    const size = Math.max(1, this.options.batchSize ?? 6);
    while (
      this.pending.size &&
      (this.pending.size >= size || this.trailing) &&
      this.active.size < Math.max(1, this.options.maxConcurrency ?? 2)
    ) {
      const batch: TranscriptSegment[] = [];
      for (const segment of this.pending.values()) {
        this.pending.delete(segment.id);
        batch.push(segment);
        if (batch.length >= size) break;
      }
      const done = Promise.withResolvers<void>();
      this.active.add(done.promise);
      void this.run(batch).finally(() => {
        this.active.delete(done.promise);
        done.resolve();
        this.flush();
      });
    }
    if (!this.pending.size) this.resetTimer();
    else if (!this.timer && !this.trailing) {
      this.timer = setTimeout(() => this.flush(true), this.options.maxWaitMs ?? 2500);
    }
  }

  private async run(batch: TranscriptSegment[]) {
    try {
      await this.execute(batch, this.controller.signal);
      if (!this.isCircuitBroken) this.failures = 0;
    } catch (error) {
      if (this.cancelled || isLlmJobCancelledError(error)) return;
      this.failures++;
      reportStreamingError(this.options, error);
      this.fallback?.(batch.filter((segment) => this.isCurrent(segment)));
      if (this.isCircuitBroken) {
        this.resetTimer();
        const remaining = [...this.pending.values()];
        this.pending.clear();
        for (const segment of remaining) this.latest.delete(segment.id);
        this.fallback?.(remaining);
      }
    } finally {
      for (const segment of batch) {
        if (this.latest.get(segment.id) === segment) this.latest.delete(segment.id);
      }
    }
  }

  async drain() {
    while (!this.cancelled && (this.pending.size || this.active.size)) {
      this.flush(true);
      if (this.active.size) await Promise.race([...this.active, this.stopped.promise]);
    }
  }

  cancel() {
    this.controller.abort();
    this.stopped.resolve();
    this.resetTimer();
    this.pending.clear();
    this.latest.clear();
  }
}
