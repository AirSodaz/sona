import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AppConfig } from '../../../types/config';
import type { PolishedSegment, TranslatedSegment } from '../../../types/llmTask';
import type { TranscriptSegment } from '../../../types/transcript';
import type { polishService } from '../../polishService';
import type { translationService } from '../../translationService';
import { StreamingPostProcessingScheduler } from '../streamingPostProcessingScheduler';

const segment = (id: string, text = id): TranscriptSegment => ({
  id,
  text,
  start: 0,
  end: 1,
  isFinal: true,
});
const polished = (batch: TranscriptSegment[]) =>
  batch.map(({ id, text }) => ({ id, text: `P:${text}` }));
const translated = (batch: TranscriptSegment[]) =>
  batch.map(({ id, text }) => ({ id, translation: `T:${text}` }));

function setup(frequency = 5, enabled = true) {
  const polish = vi.fn<typeof polishService.polishSegmentsWithConfig>(
    async (_config, batch, emit) => {
      const items = polished(batch);
      await emit?.(items);
      return items;
    }
  );
  const translate = vi.fn<typeof translationService.translateSegmentsWithConfig>(
    async (_config, batch) => translated(batch)
  );
  const onUpdated = vi.fn();
  const onError = vi.fn();
  const scheduler = new StreamingPostProcessingScheduler({
    config: {} as AppConfig,
    frequency,
    polish: { polishSegmentsWithConfig: polish },
    translation: { enabled, targetLanguage: 'zh' },
    translationService: { translateSegmentsWithConfig: translate },
    isCancelRequested: () => false,
    onUpdated,
    onError,
  });
  return { scheduler, polish, translate, onUpdated, onError };
}

describe('streaming polish → translation', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('starts at 2.5s from the first final without waiting for a second translation timer', async () => {
    const { scheduler, polish, translate } = setup();
    scheduler.push({ ...segment('draft'), isFinal: false });
    scheduler.push(segment('blank', ' '));
    scheduler.push(segment('a'));
    await vi.advanceTimersByTimeAsync(2400);
    scheduler.push(segment('b'));
    expect(polish).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(100);
    expect(translate.mock.calls[0][1].map((s) => s.text)).toEqual(['P:a', 'P:b']);
    scheduler.push(segment('c'));
    await scheduler.drain();
    expect(translate).toHaveBeenCalledTimes(2);
    expect(scheduler.apply(segment('c')).translation).toBe('T:P:c');
  });

  it('hides model work behind ASR compared with starting the same batches serially after ASR', async () => {
    vi.setSystemTime(0);
    const { scheduler, polish, translate } = setup();
    const delay = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));
    const completions: number[] = [];
    polish.mockImplementation(async (_, batch) => {
      await delay(100);
      return polished(batch);
    });
    translate.mockImplementation(async (_, batch) => {
      await delay(50);
      completions.push(Date.now());
      return translated(batch);
    });
    const inputs = Array.from({ length: 100 }, (_, i) => segment(String(i)));
    for (let i = 0; i < inputs.length; i += 5) {
      if (i) await vi.advanceTimersByTimeAsync(200);
      for (const input of inputs.slice(i, i + 5)) scheduler.push(input);
    }
    const asrEnd = Date.now();
    scheduler.reconcile(inputs);
    const drain = scheduler.drain();
    await vi.runAllTimersAsync();
    await drain;
    const serialTail = 20 * (100 + 50);
    expect(polish).toHaveBeenCalledTimes(20);
    expect(translate).toHaveBeenCalledTimes(20);
    expect(completions[0]).toBe(150);
    expect(Date.now()).toBe(3950);
    expect(Date.now() - asrEnd).toBe(150);
    expect(Date.now()).toBeLessThan(asrEnd + serialTail);
  });

  it('overlaps batches, streams chunks, and accepts each of 100 finals exactly once', async () => {
    const { scheduler, polish, translate } = setup();
    const inputs = Array.from({ length: 100 }, (_, i) => segment(String(i)));
    const first = Promise.withResolvers<TranslatedSegment[]>();
    translate.mockImplementationOnce(() => first.promise);
    for (const input of inputs) {
      scheduler.push(input);
      scheduler.push(input);
    }
    expect(polish).toHaveBeenCalledTimes(2);
    expect(translate).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(0);
    expect(scheduler.apply(inputs[99]).translation).toBe('T:P:99');
    scheduler.reconcile(inputs);
    first.resolve(translated(translate.mock.calls[0][1]));
    await scheduler.drain();
    expect(polish.mock.calls.flatMap((call) => call[1])).toEqual(inputs);
    expect(translate.mock.calls.flatMap((call) => call[1].map((s) => s.text))).toEqual(
      inputs.map((s) => `P:${s.text}`)
    );
    expect(scheduler.apply({ ...inputs[0], end: 7 })).toMatchObject({
      end: 7,
      text: 'P:0',
      translation: 'T:P:0',
    });
  });

  it('submits only missing outputs as originals after a partial response or exception', async () => {
    const { scheduler, polish, translate, onError } = setup(2);
    polish
      .mockImplementationOnce(async (_cfg, batch, emit) => {
        await emit?.(polished(batch.slice(0, 1)));
        return [{ id: 'b', text: ' ' }];
      })
      .mockRejectedValueOnce(new Error('offline'));
    const inputs = ['a', 'b', 'c', 'd'].map((id) => segment(id));
    scheduler.reconcile(inputs);
    await scheduler.drain();
    scheduler.reconcile(inputs);
    await scheduler.drain();
    expect(onError).toHaveBeenCalledTimes(2);
    expect(polish).toHaveBeenCalledTimes(2);
    expect(translate.mock.calls.flatMap((call) => call[1].map((s) => s.text)).sort()).toEqual([
      'P:a',
      'b',
      'c',
      'd',
    ]);
  });

  it('falls back to the original for queued and future segments after three failed batches', async () => {
    const { scheduler, polish, translate } = setup(1);
    polish.mockRejectedValue(new Error('offline'));
    for (let i = 0; i < 10; i++) scheduler.push(segment(`${i}`));
    await scheduler.drain();
    scheduler.push(segment('last'));
    await scheduler.drain();
    expect(polish.mock.calls.length).toBeLessThanOrEqual(4);
    expect(translate.mock.calls.flatMap((call) => call[1])).toHaveLength(11);
  });

  it('keeps processing when a preview observer and its error handler fail', async () => {
    const { scheduler, polish, translate, onUpdated, onError } = setup(1);
    onUpdated.mockImplementation(() => {
      throw new Error('preview failed');
    });
    onError.mockImplementation(() => {
      throw new Error('logger failed');
    });
    polish.mockRejectedValueOnce(new Error('offline'));
    scheduler.reconcile([segment('a'), segment('b')]);
    await scheduler.drain();
    expect(translate).toHaveBeenCalledTimes(2);
    expect(scheduler.apply(segment('a')).translation).toBe('T:a');
    expect(scheduler.apply(segment('b')).translation).toBe('T:P:b');
  });

  it('discards old translations on a language change even when polish returns unchanged text', async () => {
    const { scheduler, polish, translate } = setup(1);
    const late = Promise.withResolvers<PolishedSegment[]>();
    polish.mockReturnValue(late.promise);
    scheduler.push({ ...segment('a'), translation: 'old' });
    scheduler.updateTranslation({ enabled: true, targetLanguage: 'de' });
    late.resolve([{ id: 'a', text: 'a' }]);
    await scheduler.drain();
    expect(translate).toHaveBeenCalledTimes(1);
    expect(scheduler.apply(segment('a')).translation).toBe('T:a');
  });

  it('rejects late revision and deletion results including A → B → A', async () => {
    const { scheduler, polish, translate } = setup(2);
    const old = Promise.withResolvers<PolishedSegment[]>();
    polish.mockImplementationOnce(() => old.promise);
    scheduler.push(segment('a'));
    scheduler.push(segment('b'));
    scheduler.push(segment('a', 'changed'));
    scheduler.reconcile([segment('a')]);
    old.resolve([
      { id: 'a', text: 'old' },
      { id: 'b', text: 'deleted' },
    ]);
    await scheduler.drain();
    expect(translate.mock.calls.flatMap((call) => call[1].map((s) => s.text))).toEqual(['P:a']);
    expect(scheduler.apply(segment('a', 'user edit')).text).toBe('user edit');
  });

  it('reuses polish on manual start, switching languages and repeated start', async () => {
    const { scheduler, polish, translate } = setup(1, false);
    scheduler.push(segment('a'));
    await scheduler.drain();
    expect(translate).not.toHaveBeenCalled();
    const old = Promise.withResolvers<TranslatedSegment[]>();
    translate.mockImplementationOnce(() => old.promise);
    scheduler.updateTranslation({ enabled: true, targetLanguage: 'zh' });
    scheduler.updateTranslation({ enabled: true, targetLanguage: 'ja' });
    scheduler.updateTranslation({ enabled: true, targetLanguage: 'ja' });
    await scheduler.drain();
    old.resolve([{ id: 'a', translation: 'stale' }]);
    await vi.advanceTimersByTimeAsync(0);
    expect(polish).toHaveBeenCalledTimes(1);
    expect(translate.mock.calls.map((call) => call[0].translationLanguage)).toEqual(['zh', 'ja']);
    expect(scheduler.apply(segment('a')).translation).toBe('T:P:a');
  });

  it('releases a drain immediately on cancellation and ignores delayed chunks', async () => {
    const { scheduler, polish, translate, onUpdated } = setup(1);
    const late = Promise.withResolvers<PolishedSegment[]>();
    polish.mockImplementationOnce(() => late.promise);
    scheduler.push(segment('a'));
    const drain = scheduler.drain();
    scheduler.cancel();
    await drain;
    expect(polish.mock.calls[0][4]?.signal?.aborted).toBe(true);
    late.resolve([{ id: 'a', text: 'late' }]);
    await vi.advanceTimersByTimeAsync(0);
    expect(translate).not.toHaveBeenCalled();
    expect(onUpdated).not.toHaveBeenCalled();
  });
});
