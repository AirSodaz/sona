import { describe, expect, it, vi } from 'vitest';
import type { TranscriptSegment } from '../../types/transcript';
import {
  formatPolishSnapshotLabel,
  formatRetranscribeSnapshotLabel,
  formatTranslationSnapshotLabel,
  recordAutoPostProcessSnapshots,
  truncateSnapshotLabel,
} from '../snapshotMilestoneHelper';

function segment(id: string, text: string, translation?: string): TranscriptSegment {
  return {
    id,
    text,
    start: 0,
    end: 1,
    isFinal: true,
    ...(translation !== undefined ? { translation } : {}),
  };
}

describe('snapshot label formatting & truncation', () => {
  it('truncates oversized labels to 120 UTF-16 code units without splitting surrogate pairs', () => {
    const plain = 'a'.repeat(150);
    expect(truncateSnapshotLabel(plain)?.length).toBe(120);

    const withEmojiBoundary = `${'a'.repeat(119)}😀tail`;
    const truncated = truncateSnapshotLabel(withEmojiBoundary);
    expect(truncated).toBe('a'.repeat(119));
  });

  it('formats polish, translation, and retranscribe labels', () => {
    expect(
      formatPolishSnapshotLabel('custom-1', [
        { id: 'custom-1', name: '  Boardroom Minutes  ', context: 'Keep executive tone.' },
      ])
    ).toBe('Boardroom Minutes');
    expect(formatTranslationSnapshotLabel('en')).toBeTruthy();
    expect(formatTranslationSnapshotLabel('   ')).toBeUndefined();
    expect(
      formatRetranscribeSnapshotLabel(
        'custom-model',
        { engine: 'local', modelId: 'custom-model' },
        { models: [{ id: 'custom-model', name: 'Whisper Large v3 Turbo' }] } as never
      )
    ).toBe('Whisper Large v3 Turbo');
  });
});

describe('recordAutoPostProcessSnapshots', () => {
  it('emits no extra snapshots when final segments match initial ASR segments', async () => {
    const createSnapshot = vi.fn().mockResolvedValue(null);
    const initial = [segment('s1', 'raw text')];

    await recordAutoPostProcessSnapshots({
      historyId: 'h-1',
      initialSegments: initial,
      finalSegments: [segment('s1', 'raw text')],
      polishLabel: 'Clean Spoken',
      translateLabel: 'English',
      createSnapshot,
    });

    expect(createSnapshot).not.toHaveBeenCalled();
  });

  it('does not emit a bogus polish snapshot when only segment count changed (user deletion or late segment)', async () => {
    const createSnapshot = vi.fn().mockResolvedValue(null);
    const initial = [segment('s1', 'raw text'), segment('s2', 'deleted by user')];
    const final = [segment('s1', 'raw text')];

    await recordAutoPostProcessSnapshots({
      historyId: 'h-1',
      initialSegments: initial,
      finalSegments: final,
      polishLabel: 'Clean Spoken',
      translateLabel: 'English',
      allowPolish: true,
      allowTranslate: false,
      createSnapshot,
    });

    expect(createSnapshot).not.toHaveBeenCalled();
  });

  it('emits 1 polish snapshot when only streaming auto-polish changed text (total 2 with initial)', async () => {
    const createSnapshot = vi.fn().mockResolvedValue(null);
    const initial = [segment('s1', 'um raw text')];
    const final = [segment('s1', 'Raw text.')];

    await recordAutoPostProcessSnapshots({
      historyId: 'h-1',
      initialSegments: initial,
      finalSegments: final,
      polishLabel: 'Clean Spoken',
      translateLabel: 'English',
      createSnapshot,
    });

    expect(createSnapshot).toHaveBeenCalledTimes(1);
    expect(createSnapshot).toHaveBeenCalledWith('h-1', 'polish', final, { label: 'Clean Spoken' });
  });

  it('emits 1 translate snapshot when only streaming auto-translate added translation (total 2 with initial)', async () => {
    const createSnapshot = vi.fn().mockResolvedValue(null);
    const initial = [segment('s1', '你好')];
    const final = [segment('s1', '你好', 'Hello')];

    await recordAutoPostProcessSnapshots({
      historyId: 'h-1',
      initialSegments: initial,
      finalSegments: final,
      polishLabel: 'Clean Spoken',
      translateLabel: 'English',
      createSnapshot,
    });

    expect(createSnapshot).toHaveBeenCalledTimes(1);
    expect(createSnapshot).toHaveBeenCalledWith('h-1', 'translate', final, { label: 'English' });
  });

  it('emits polish (without translation) then translate when both ran (total 3 with initial)', async () => {
    const createSnapshot = vi.fn().mockResolvedValue(null);
    const initial = [segment('s1', '呃 你好世界')];
    const final = [segment('s1', '你好，世界。', 'Hello, world.')];

    await recordAutoPostProcessSnapshots({
      historyId: 'h-1',
      initialSegments: initial,
      finalSegments: final,
      polishLabel: 'Clean Spoken',
      translateLabel: 'English',
      createSnapshot,
    });

    expect(createSnapshot).toHaveBeenCalledTimes(2);
    expect(createSnapshot).toHaveBeenNthCalledWith(
      1,
      'h-1',
      'polish',
      [
        {
          ...final[0],
          translation: undefined,
          draftTranslation: undefined,
        },
      ],
      { label: 'Clean Spoken' }
    );
    expect(createSnapshot).toHaveBeenNthCalledWith(2, 'h-1', 'translate', final, {
      label: 'English',
    });
  });

  it('skips polish snapshot when allowPolish is false despite non-polish text or segment count diffs', async () => {
    const createSnapshot = vi.fn().mockResolvedValue(null);
    const initial = [segment('s1', 'replaced text')];
    const final = [segment('s1', 'raw text', 'translated'), segment('s2', 'late segment')];

    await recordAutoPostProcessSnapshots({
      historyId: 'h-1',
      initialSegments: initial,
      finalSegments: final,
      polishLabel: 'Clean Spoken',
      translateLabel: 'English',
      allowPolish: false,
      allowTranslate: true,
      createSnapshot,
    });

    expect(createSnapshot).toHaveBeenCalledTimes(1);
    expect(createSnapshot).toHaveBeenCalledWith('h-1', 'translate', final, { label: 'English' });
  });
});
