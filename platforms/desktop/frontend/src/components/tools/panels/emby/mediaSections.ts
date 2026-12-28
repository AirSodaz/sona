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

export function buildMediaSections(
  items: EmbyMediaItem[],
  order: MediaSortOrder,
  language: string
): MediaSection[] {
  const keys = seasonKeys(items);
  const collator = new Intl.Collator(language, { numeric: true, sensitivity: 'base' });
  const byDate = order === 'added-asc' || order === 'added-desc';
  const direction = order === 'added-asc' || order === 'title-asc' ? 1 : -1;
  const groups = new Map<
    string,
    { key: string; title: string; date: number; items: EmbyMediaItem[] }
  >();
  for (const item of items) {
    const season = keys.get(item.id);
    const key = season ?? 'movie:' + item.id;
    let group = groups.get(key);
    if (!group) {
      group = {
        key,
        title: item.name,
        date: Infinity,
        items: [],
      };
      groups.set(key, group);
    }
    group.items.push(item);
    // Rank the season by its newest/oldest visible episode, leaving unknown dates last.
    if (byDate && item.dateCreated) {
      const date = Date.parse(item.dateCreated);
      if (Number.isFinite(date)) group.date = Math.min(group.date, direction * date);
    }
  }

  // Pick the same representative for title sorting and the displayed season label,
  // regardless of the order in which the server returned the episodes.
  for (const group of groups.values()) {
    if (!keys.has(group.items[0].id)) continue;
    group.items.sort(
      (a, b) =>
        numberOrder(a.episodeIndex, b.episodeIndex) ||
        collator.compare(a.name, b.name) ||
        collator.compare(a.id, b.id)
    );
    group.title =
      group.items.find((item) => item.seriesName?.trim())?.seriesName?.trim() || 'Series';
  }
  const sorted = Array.from(groups.values()).sort(
    (a, b) =>
      a.date - b.date ||
      (byDate ? 1 : direction) * collator.compare(a.title, b.title) ||
      numberOrder(seasonNumber(a.items[0]), seasonNumber(b.items[0])) ||
      collator.compare(a.key, b.key)
  );
  const sections: MediaSection[] = [];
  for (const { key, title, items: group } of sorted) {
    if (keys.has(group[0].id)) {
      const season =
        group.find((item) => item.seasonName?.trim())?.seasonName?.trim() ||
        `Season ${group[0].seasonIndex ?? 1}`;
      sections.push({ key, seasonLabel: `${title} - ${season}`, items: group });
    } else {
      // Consecutive movies share a card without moving them ahead of other groups.
      const last = sections.at(-1);
      if (last && !last.seasonLabel) last.items.push(group[0]);
      else sections.push({ key, items: group });
    }
  }
  return sections;
}
