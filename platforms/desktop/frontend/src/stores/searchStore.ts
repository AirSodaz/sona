import { create } from 'zustand';
import type { TranscriptSegment } from '../types/transcript';
import { extractPlainTextFromHtml } from '../utils/transcriptEditorUtils';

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

interface SearchState {
  isOpen: boolean;
  query: string;
  replaceQuery: string;
  isReplaceOpen: boolean;
  caseSensitive: boolean;
  includeTranslation: boolean;
  matches: Match[];
  currentMatchIndex: number;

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
  const haystack = caseSensitive ? text : text.toLowerCase();
  const needle = caseSensitive ? query : query.toLowerCase();
  let startIndex = 0;

  while (startIndex <= haystack.length - needle.length) {
    const index = haystack.indexOf(needle, startIndex);
    if (index === -1) break;
    matches.push({
      segmentId,
      startIndex: index,
      length: query.length,
      text: text.substring(index, index + query.length),
      globalIndex: matches.length,
      field,
    });
    startIndex = index + needle.length;
  }
}

export const useSearchStore = create<SearchState>((set, get) => ({
  isOpen: false,
  query: '',
  replaceQuery: '',
  isReplaceOpen: false,
  caseSensitive: false,
  includeTranslation: false,
  matches: [],
  currentMatchIndex: -1,

  open: (options) =>
    set((state) => ({
      isOpen: true,
      isReplaceOpen: options?.replace !== undefined ? options.replace : state.isReplaceOpen,
    })),
  close: () =>
    set({
      isOpen: false,
      isReplaceOpen: false,
      query: '',
      matches: [],
      currentMatchIndex: -1,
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

  performSearch: (segments: TranscriptSegment[], options?: { preserveIndex?: boolean }) => {
    const { query, caseSensitive, includeTranslation, currentMatchIndex } = get();
    if (!query.trim()) {
      set({ matches: [], currentMatchIndex: -1 });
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
      if (options?.preserveIndex && currentMatchIndex >= 0) {
        nextIndex = Math.min(currentMatchIndex, matches.length - 1);
      } else {
        nextIndex = 0;
      }
    }

    set({
      matches,
      currentMatchIndex: nextIndex,
    });
  },
}));
