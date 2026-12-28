import { describe, expect, it } from 'vitest';
import { BatchStageProgressTracker } from '../batchProgressTracker';

describe('BatchStageProgressTracker', () => {
  it('allocates full 0..100 range to transcribe when no post-processing stages are enabled', () => {
    const tracker = new BatchStageProgressTracker();
    expect(tracker.report('transcribe', 0)).toBe(0);
    expect(tracker.report('transcribe', 42.5)).toBe(42.5);
    expect(tracker.report('transcribe', 100)).toBe(100);
  });

  it('keeps progress strictly monotonic across ASR, polish, translate, summary, and upload', () => {
    const tracker = new BatchStageProgressTracker({
      polishing: true,
      translating: true,
      summarizing: true,
      uploading: true,
    });

    const p0 = tracker.report('transcribe', 0);
    const pMidAsr = tracker.report('transcribe', 50);
    const pEndAsr = tracker.completeStage('transcribe');
    // ASR completing must NOT prematurely hit 100% when post-processing remains.
    expect(pEndAsr).toBeGreaterThan(pMidAsr);
    expect(pEndAsr).toBeLessThan(80);
    expect(pMidAsr).toBeGreaterThan(p0);

    const pPolishMid = tracker.report('polishing', 50);
    const pPolishDone = tracker.completeStage('polishing');
    expect(pPolishMid).toBeGreaterThan(pEndAsr);
    expect(pPolishDone).toBeGreaterThan(pPolishMid);

    const pTranslateMid = tracker.report('translating', 50);
    const pTranslateDone = tracker.completeStage('translating');
    expect(pTranslateMid).toBeGreaterThan(pPolishDone);
    expect(pTranslateDone).toBeGreaterThan(pTranslateMid);

    const pSummary = tracker.completeStage('summarizing');
    const pUpload = tracker.completeStage('uploading');
    expect(pSummary).toBeGreaterThan(pTranslateDone);
    expect(pUpload).toBe(100);
  });

  it('never regresses if a stage reports lower local percentage or a stage is added mid-flight', () => {
    const tracker = new BatchStageProgressTracker();
    expect(tracker.report('transcribe', 60)).toBe(60);
    expect(tracker.report('transcribe', 40)).toBe(60);

    // User enables translation mid-transcription; progress must not drop backwards.
    tracker.enableStage('translating');
    expect(tracker.report('transcribe', 65)).toBe(60);
    expect(tracker.completeStage('transcribe')).toBeGreaterThanOrEqual(80);
    expect(tracker.report('translating', 50)).toBeGreaterThan(tracker.getWindow('transcribe')!.end);
    expect(tracker.completeStage('translating')).toBe(100);
  });
});
