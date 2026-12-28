export type BatchProgressStage =
  | 'download'
  | 'transcribe'
  | 'polishing'
  | 'translating'
  | 'summarizing'
  | 'exporting'
  | 'uploading';

export interface BatchProgressStageConfig {
  download?: boolean;
  polishing?: boolean;
  translating?: boolean;
  summarizing?: boolean;
  exporting?: boolean;
  uploading?: boolean;
}

const DEFAULT_STAGE_WEIGHTS: Record<BatchProgressStage, number> = {
  download: 10,
  transcribe: 75,
  polishing: 12,
  translating: 15,
  summarizing: 5,
  exporting: 4,
  uploading: 4,
};

const STAGE_ORDER: BatchProgressStage[] = [
  'download',
  'transcribe',
  'polishing',
  'translating',
  'summarizing',
  'exporting',
  'uploading',
];

interface StageWindow {
  start: number;
  end: number;
}

/**
 * Maps local 0..100 progress from each active batch pipeline stage onto a single
 * monotonic 0..100 task progress bar without premature 100% jumps or regressions.
 */
export class BatchStageProgressTracker {
  private windows = new Map<BatchProgressStage, StageWindow>();
  private lastProgress = 0;
  private config: Required<BatchProgressStageConfig>;

  constructor(config: BatchProgressStageConfig = {}) {
    this.config = {
      download: Boolean(config.download),
      polishing: Boolean(config.polishing),
      translating: Boolean(config.translating),
      summarizing: Boolean(config.summarizing),
      exporting: Boolean(config.exporting),
      uploading: Boolean(config.uploading),
    };
    this.rebuildWindows();
  }

  private rebuildWindows(): void {
    const active: BatchProgressStage[] = [];
    for (const stage of STAGE_ORDER) {
      if (stage === 'transcribe' || this.config[stage]) {
        active.push(stage);
      }
    }

    const totalWeight = active.reduce((sum, stage) => {
      if (stage === 'transcribe' && active.length === 1) {
        return sum + 100;
      }
      return sum + DEFAULT_STAGE_WEIGHTS[stage];
    }, 0);

    this.windows.clear();
    let cursor = 0;
    for (let i = 0; i < active.length; i += 1) {
      const stage = active[i];
      const weight =
        stage === 'transcribe' && active.length === 1 ? 100 : DEFAULT_STAGE_WEIGHTS[stage];
      const end =
        i === active.length - 1 ? 100 : Math.min(100, cursor + (weight / totalWeight) * 100);
      this.windows.set(stage, { start: cursor, end });
      cursor = end;
    }
  }

  /** Dynamically enables a stage (e.g. user toggles live translation mid-task) without regressing progress. */
  enableStage(stage: keyof BatchProgressStageConfig): void {
    if (this.config[stage]) return;
    this.config[stage] = true;
    this.rebuildWindows();
  }

  /** Resets the monotonic floor (used only when retrying a failed stream via full audio download). */
  resetForRetry(config?: BatchProgressStageConfig): void {
    if (config) {
      this.config = {
        download: Boolean(config.download),
        polishing: Boolean(config.polishing),
        translating: Boolean(config.translating),
        summarizing: Boolean(config.summarizing),
        exporting: Boolean(config.exporting),
        uploading: Boolean(config.uploading),
      };
      this.rebuildWindows();
    }
    this.lastProgress = 0;
  }

  getWindow(stage: BatchProgressStage): StageWindow | undefined {
    return this.windows.get(stage);
  }

  get currentProgress(): number {
    return this.lastProgress;
  }

  report(stage: BatchProgressStage, localPercent: number): number {
    const clampedLocal = Number.isFinite(localPercent)
      ? Math.max(0, Math.min(100, localPercent))
      : 0;
    const win = this.windows.get(stage);
    if (!win) {
      return this.lastProgress;
    }

    const mapped = win.start + (clampedLocal / 100) * (win.end - win.start);
    const hasLaterStage = win.end < 99.999;
    const capped = hasLaterStage ? Math.min(mapped, 99) : Math.min(mapped, 100);
    const next = Math.max(this.lastProgress, capped);
    this.lastProgress = Math.round(next * 10) / 10;
    return this.lastProgress;
  }

  completeStage(stage: BatchProgressStage): number {
    return this.report(stage, 100);
  }

  complete(): number {
    this.lastProgress = 100;
    return 100;
  }
}
