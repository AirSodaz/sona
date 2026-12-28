import { afterEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_CONFIG } from '../../stores/configStore';
import { applyTranscriptUpdateToSession } from '../../stores/transcriptCoordinator';
import { useTranscriptStore } from '../../stores/transcriptStore';
import type { PolishedSegment } from '../../types/llmTask';
import { DEFAULT_PROJECT_PIPELINE } from '../../types/project';
import { addLlmModel, setFeatureModelSelection } from '../llm/state';
import { polishService } from '../polishService';
import { RecordingStream } from '../recordingStream';
import { translationService } from '../translationService';

const id = 'stream-test';
const original = { id: 'row', start: 0, end: 1, text: 'original', isFinal: true };
const current = () => useTranscriptStore.getState().sessions[id].segments;
function start() {
  const settings = addLlmModel(undefined, { provider: 'local', model: 'test.gguf' });
  const stream = new RecordingStream(
    id,
    {
      ...DEFAULT_CONFIG,
      llmSettings: setFeatureModelSelection(settings, 'polish', settings.modelOrder[0]),
    },
    {
      ...DEFAULT_PROJECT_PIPELINE,
      isProjectPipeline: true,
      enabled: true,
      autoPolish: true,
      autoTranslate: true,
      autoPolishFrequency: 1,
    },
    null
  );
  useTranscriptStore.getState().setSegmentsForSession(id, []);
  const update = stream.prepare({ removeIds: [], upsertSegments: [original] });
  applyTranscriptUpdateToSession(id, update);
  stream.enqueue(update);
  return stream;
}

describe('recording stream', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });
  it.each(['edit', 'delete'])(
    'preserves a user %s during polish and skips translation',
    async (action) => {
      const late = Promise.withResolvers<PolishedSegment[]>();
      const polish = vi
        .spyOn(polishService, 'polishSegmentsWithConfig')
        .mockReturnValue(late.promise);
      const translate = vi
        .spyOn(translationService, 'translateSegmentsWithConfig')
        .mockResolvedValue([]);
      const stream = start();
      try {
        const edited = { ...original, text: 'user edit' };
        const expected = action === 'edit' ? [edited] : [];
        useTranscriptStore.getState().setSegmentsForSession(id, expected);
        late.resolve([{ id: original.id, text: 'late polish' }]);
        await late.promise;
        await stream.finish(current());
        expect(polish).toHaveBeenCalledTimes(1);
        expect(translate).not.toHaveBeenCalled();
        expect(stream.merge(current())).toMatchObject(expected);
        if (action === 'edit') expect(stream.canRetryTranslation(edited)).toBe(false);
      } finally {
        stream.cancel();
      }
    }
  );
  it('keeps a cleared translation empty during final reconciliation', async () => {
    vi.spyOn(polishService, 'polishSegmentsWithConfig').mockResolvedValue([
      { id: original.id, text: 'polished' },
    ]);
    vi.spyOn(translationService, 'translateSegmentsWithConfig').mockResolvedValue([
      { id: original.id, translation: 'translated' },
    ]);
    const stream = start();
    try {
      await stream.finish(current());
      expect(current()[0]).toMatchObject({ text: 'polished', translation: 'translated' });
      const cleared = { ...current()[0], translation: undefined };
      expect(stream.merge([cleared])).toEqual([cleared]);
      expect(stream.canRetryTranslation(cleared)).toBe(false);
    } finally {
      stream.cancel();
    }
  });

  it.each([
    {
      dictionaryContent: 'global:\n  - sona -> sonasona\n',
      input: 'hello sonasona',
      expected: 'hello sonasona',
      customTerms: [],
    },
    {
      dictionaryContent: '',
      input: 'hello sona',
      expected: 'hello Sona',
      customTerms: ['sona -> Sona'],
    },
  ])(
    'promotes partials with native dictionary or pipeline-only terms: $input',
    ({ dictionaryContent, input, expected, customTerms }) => {
      const settings = addLlmModel(undefined, { provider: 'local', model: 'test.gguf' });
      const stream = new RecordingStream(
        id,
        {
          ...DEFAULT_CONFIG,
          dictionaryContent,
          llmSettings: setFeatureModelSelection(settings, 'polish', settings.modelOrder[0]),
        },
        {
          ...DEFAULT_PROJECT_PIPELINE,
          customTerms,
          isProjectPipeline: true,
          enabled: true,
          autoPolish: true,
          autoPolishFrequency: 1,
        },
        null
      );
      try {
        // Live ASR applies the native dictionary even to partials.
        stream.prepare({
          removeIds: [],
          upsertSegments: [{ id: 'last', start: 0, end: 1, text: input, isFinal: false }],
        });
        // Stop promotes the segment to isFinal: true without another prepare() call
        const promoted = [
          {
            id: 'last',
            start: 0,
            end: 1,
            text: input,
            isFinal: true,
            translation: '你好 Sona',
          },
        ];
        const initial = stream.buildInitialSegments(promoted);
        expect(initial[0].text).toBe(expected);
        expect(initial[0].translation).toBeUndefined();
      } finally {
        stream.cancel();
      }
    }
  );
});
