import type { EmbyMediaItem } from '../../../../types/emby';
import type { MediaSortOrder } from '../../../../types/mediaServer';

export interface MediaSection {
  key: string;
  seasonLabel?: string;
  items: EmbyMediaItem[];
}

function normalized(value?: string) {
  return value?.trim().normalize('NFKC').replace(/\s+/g, ' ').toLowerCase();
}

// Infer a missing ID only when the metadata identifies a single series or season.
function rememberId(ids: Map<string, string | null>, key: string, id: string) {
  if (!ids.has(key)) ids.set(key, id);
  else if (ids.get(key) !== id) ids.set(key, null);
}

function seasonNumber(item: EmbyMediaItem) {
  if (item.seasonIndex != null) return item.seasonIndex;
  const label = normalized(item.seasonName);
  const match = label?.match(/^(?:(?:season|s)\s*(\d+)|第\s*(\d+)\s*季)$/);
  return match ? Number(match[1] ?? match[2]) : undefined;
}

function seasonKeys(items: EmbyMediaItem[]) {
  const seriesIds = new Map<string, string | null>();
  const seasonIds = new Map<string, string | null>();
  const keys = new Map<string, string>();
  for (const item of items) {
    const name = normalized(item.seriesName);
    if (name && item.seriesId) rememberId(seriesIds, name, item.seriesId);
  }
  for (const item of items) {
    const name = normalized(item.seriesName);
    const seriesId = item.seriesId || (name && seriesIds.get(name));
    if (!seriesId && !name && !item.seasonId && item.itemType?.toLowerCase() !== 'episode')
      continue;
    const series = seriesId ? ['id', seriesId] : name ? ['name', name] : ['item', item.id];
    const season = seasonNumber(item) ?? (normalized(item.seasonName) || 1);
    const fallback = JSON.stringify([...series, season]);
    keys.set(item.id, fallback);
    if (item.seasonId) rememberId(seasonIds, fallback, item.seasonId);
  }
  for (const item of items) {
    const fallback = keys.get(item.id);
    if (fallback)
      keys.set(item.id, 'season:' + (item.seasonId || seasonIds.get(fallback) || fallback));
  }
  return keys;
}

function numberOrder(left?: number, right?: number) {
  return (left ?? Infinity) - (right ?? Infinity) || 0;
}

/**
 * Groups episodes into season cards while strictly preserving the server-returned order
 * for movies and season groups (each season appears at its first visible episode's position).
 * Inside each season group, episodes are stably ordered by episode number, falling back to
 * the server order when episode numbers are absent or equal.
 */
export function buildMediaSections(
  items: EmbyMediaItem[],
  _order?: MediaSortOrder,
  _language?: string
): MediaSection[] {
  const keys = seasonKeys(items);
  const groups = new Map<string, { key: string; items: EmbyMediaItem[] }>();

  for (const item of items) {
    const season = keys.get(item.id);
    const key = season ?? 'movie:' + item.id;
    let group = groups.get(key);
    if (!group) {
      group = {
        key,
        items: [],
      };
      groups.set(key, group);
    }
    group.items.push(item);
  }

  const sections: MediaSection[] = [];
  for (const { key, items: group } of groups.values()) {
    if (keys.has(group[0].id)) {
      const orderedEpisodes = group
        .map((item, idx) => ({ item, idx }))
        .sort((a, b) => numberOrder(a.item.episodeIndex, b.item.episodeIndex) || a.idx - b.idx)
        .map((entry) => entry.item);
      const title =
        orderedEpisodes.find((item) => item.seriesName?.trim())?.seriesName?.trim() || 'Series';
      const season =
        orderedEpisodes.find((item) => item.seasonName?.trim())?.seasonName?.trim() ||
        `Season ${orderedEpisodes[0].seasonIndex ?? 1}`;
      sections.push({ key, seasonLabel: `${title} - ${season}`, items: orderedEpisodes });
    } else {
      // Consecutive movies share a card without moving them ahead of other groups.
      const last = sections.at(-1);
      if (last && !last.seasonLabel) last.items.push(group[0]);
      else sections.push({ key, items: group });
    }
  }
  return sections;
}
