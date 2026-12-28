import { describe, expect, it } from 'vitest';
import type { EmbyMediaItem } from '../../../../../types/emby';
import { buildMediaSections } from '../mediaSections';

function episode(id: string, fields: Partial<EmbyMediaItem>): EmbyMediaItem {
  return {
    id,
    name: id,
    itemType: 'Episode',
    seriesName: 'Show',
    seasonIndex: 1,
    hasChineseSubtitles: false,
    hasEmbeddedChinese: false,
    mediaStreams: [],
    ...fields,
  };
}

describe('media sections', () => {
  it('uses stable season IDs and matches partially tagged episodes without relying on display labels', () => {
    const items = [
      episode('10', { seriesName: ' Show ', seasonIndex: 1, episodeIndex: 10 }),
      episode('2', {
        seriesId: 'show',
        seasonId: 'first',
        seasonName: 'Season 1',
        episodeIndex: 2,
      }),
      episode('1', {
        seriesName: 'Localized',
        seasonId: 'first',
        seasonName: '第一季',
        episodeIndex: 1,
      }),
    ];
    for (const order of ['added-asc', 'added-desc', 'title-asc', 'title-desc'] as const) {
      const sections = buildMediaSections(items, order, 'en');
      expect(sections).toHaveLength(1);
      expect(sections[0].items.map((item) => item.id)).toEqual(['1', '2', '10']);
      expect(sections[0].seasonLabel).toBe('Localized - 第一季');
    }
  });

  it('keeps remakes, specials and unidentified episodes separate', () => {
    const items = [
      episode('old', { seriesId: 'old' }),
      episode('new', { seriesId: 'new' }),
      episode('special', { seriesId: 'new', seasonIndex: 0 }),
      episode('unknown1', { seriesName: undefined }),
      episode('unknown2', { seriesName: undefined }),
    ];
    expect(buildMediaSections(items, 'added-desc', 'en')).toHaveLength(5);
  });

  it('uses season numbers with inconsistent names and natural titles for unnumbered episodes', () => {
    const items = [
      episode('Episode 10', { seasonName: 'Season 1', seasonIndex: undefined }),
      episode('Episode 3', { seasonName: 'S01', seasonIndex: undefined }),
      episode('Episode 4', { seasonName: '第 1 季', seasonIndex: undefined }),
      episode('Episode 2', { seasonName: '第一季', seriesName: ' show ' }),
      episode('Episode 1', { seasonIndex: 2 }),
    ];
    expect(
      buildMediaSections(items, 'title-desc', 'en').map((s) => s.items.map((i) => i.id))
    ).toEqual([['Episode 2', 'Episode 3', 'Episode 4', 'Episode 10'], ['Episode 1']]);
  });
});
