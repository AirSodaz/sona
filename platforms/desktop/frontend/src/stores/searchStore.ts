import { create } from 'zustand';
import type { TranscriptSegment } from '../types/transcript';
import { extractPlainTextFromHtml, findPlainTextRanges } from '../utils/transcriptEditorUtils';

export type SearchMatchField = 'text' | 'translation';

export interface Match {
  segmentId: string;
  startIndex: number;
  length: number;
  text: string; // The actual matched text (useful for case-insensitive display)
  globalIndex?: number; // Optional index in the global matches array
  field?: SearchMatchField; // Defaults to 'text' when omitted
}

const matchesBySegmentCache = new WeakMap<Match[], Map<string, Match[]>>();
const emptyMatches: Match[] = [];

export function getSegmentMatches(matches: Match[], segmentId: string): Match[] {
  let matchesBySegment = matchesBySegmentCache.get(matches);
  if (!matchesBySegment) {
    matchesBySegment = new Map();
    for (const match of matches) {
      const segmentMatches = matchesBySegment.get(match.segmentId);
      if (segmentMatches) {
        segmentMatches.push(match);
      } else {
        matchesBySegment.set(match.segmentId, [match]);
      }
    }
    matchesBySegmentCache.set(matches, matchesBySegment);
  }
  return matchesBySegment.get(segmentId) ?? emptyMatches;
}

interface SearchAnchor {
  segmentId: string;
  field: SearchMatchField;
  minStartIndex: number;
}

interface SearchState {
  isOpen: boolean;
  query: string;
  replaceQuery: string;
  isReplaceOpen: boolean;
  replaceFocusTick: number;
  caseSensitive: boolean;
  includeTranslation: boolean;
  matches: Match[];
  currentMatchIndex: number;
  pendingAnchor: SearchAnchor | null;

  // Actions
  open: (options?: { replace?: boolean }) => void;
  close: () => void;
  setQuery: (query: string) => void;
  setReplaceQuery: (query: string) => void;
  toggleReplace: () => void;
  toggleCaseSensitive: () => void;
  toggleIncludeTranslation: () => void;
  nextMatch: () => void;
  prevMatch: () => void;
  setActiveMatch: (index: number) => void;
  setPendingAnchor: (anchor: SearchAnchor | null) => void;
  performSearch: (segments: TranscriptSegment[], options?: { preserveIndex?: boolean }) => void;
}

function collectFieldMatches(
  matches: Match[],
  segmentId: string,
  text: string,
  query: string,
  caseSensitive: boolean,
  field: SearchMatchField
): void {
  if (!text || !query) return;
  const ranges = findPlainTextRanges(text, query, caseSensitive);
  for (const range of ranges) {
    matches.push({
      segmentId,
      startIndex: range.start,
      length: range.end - range.start,
      text: text.substring(range.start, range.end),
      globalIndex: matches.length,
      field,
    });
  }
}

export const useSearchStore = create<SearchState>((set, get) => ({
  isOpen: false,
  query: '',
  replaceQuery: '',
  isReplaceOpen: false,
  replaceFocusTick: 0,
  caseSensitive: false,
  includeTranslation: false,
  matches: [],
  currentMatchIndex: -1,
  pendingAnchor: null,

  open: (options) =>
    set((state) => ({
      isOpen: true,
      isReplaceOpen: options?.replace !== undefined ? options.replace : state.isReplaceOpen,
      replaceFocusTick: options?.replace ? state.replaceFocusTick + 1 : state.replaceFocusTick,
    })),
  close: () =>
    set({
      isOpen: false,
      isReplaceOpen: false,
      query: '',
      matches: [],
      currentMatchIndex: -1,
      pendingAnchor: null,
    }),

  setQuery: (query: string) => {
    set({ query });
  },

  setReplaceQuery: (replaceQuery: string) => set({ replaceQuery }),

  toggleReplace: () => set((state) => ({ isReplaceOpen: !state.isReplaceOpen })),

  toggleCaseSensitive: () => set((state) => ({ caseSensitive: !state.caseSensitive })),

  toggleIncludeTranslation: () =>
    set((state) => ({ includeTranslation: !state.includeTranslation })),

  nextMatch: () => {
    const { matches, currentMatchIndex } = get();
    if (matches.length === 0) return;
    const nextIndex = (currentMatchIndex + 1) % matches.length;
    set({ currentMatchIndex: nextIndex });
  },

  prevMatch: () => {
    const { matches, currentMatchIndex } = get();
    if (matches.length === 0) return;
    const prevIndex = (currentMatchIndex - 1 + matches.length) % matches.length;
    set({ currentMatchIndex: prevIndex });
  },

  setActiveMatch: (index: number) => {
    const { matches } = get();
    if (index >= 0 && index < matches.length) {
      set({ currentMatchIndex: index });
    }
  },

  setPendingAnchor: (pendingAnchor) => set({ pendingAnchor }),

  performSearch: (segments: TranscriptSegment[], options?: { preserveIndex?: boolean }) => {
    const { query, caseSensitive, includeTranslation, currentMatchIndex, pendingAnchor } = get();
    if (!query.trim()) {
      set({ matches: [], currentMatchIndex: -1, pendingAnchor: null });
      return;
    }

    const matches: Match[] = [];

    for (const segment of segments) {
      const text = extractPlainTextFromHtml(segment.text);
      collectFieldMatches(matches, segment.id, text, query, caseSensitive, 'text');
      if (includeTranslation && segment.translation) {
        collectFieldMatches(
          matches,
          segment.id,
          segment.translation,
          query,
          caseSensitive,
          'translation'
        );
      }
    }

    let nextIndex = -1;
    if (matches.length > 0) {
      if (pendingAnchor) {
        const segmentOrder = new Map(segments.map((segment, idx) => [segment.id, idx]));
        const anchorSegIdx = segmentOrder.get(pendingAnchor.segmentId) ?? -1;
        const anchorFieldOrder = pendingAnchor.field === 'translation' ? 1 : 0;
        const foundIdx = matches.findIndex((m) => {
          const mSegIdx = segmentOrder.get(m.segmentId) ?? -1;
          if (mSegIdx > anchorSegIdx) return true;
          if (mSegIdx < anchorSegIdx) return false;
          const mFieldOrder = (m.field ?? 'text') === 'translation' ? 1 : 0;
          if (mFieldOrder > anchorFieldOrder) return true;
          if (mFieldOrder < anchorFieldOrder) return false;
          return m.startIndex >= pendingAnchor.minStartIndex;
        });
        nextIndex = Math.max(foundIdx, 0);
      } else if (options?.preserveIndex && currentMatchIndex >= 0) {
        nextIndex = Math.min(currentMatchIndex, matches.length - 1);
      } else {
        nextIndex = 0;
      }
    }

    set({
      matches,
      currentMatchIndex: nextIndex,
      pendingAnchor: null,
    });
  },
}));
