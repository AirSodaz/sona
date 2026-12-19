import { beforeEach, describe, expect, it } from 'vitest';
import { getSegmentMatches, type Match, useSearchStore } from '../searchStore';

describe('getSegmentMatches', () => {
  it('groups matches in their original order and reuses the index', () => {
    const matches: Match[] = [
      { segmentId: 'a', startIndex: 0, length: 1, text: 'a', globalIndex: 0 },
      { segmentId: 'b', startIndex: 1, length: 1, text: 'b', globalIndex: 1 },
      { segmentId: 'a', startIndex: 2, length: 1, text: 'a', globalIndex: 2 },
    ];

    const first = getSegmentMatches(matches, 'a');
    expect(first).toEqual([matches[0], matches[2]]);
    expect(getSegmentMatches(matches, 'a')).toBe(first);
    expect(getSegmentMatches(matches, 'b')).toEqual([matches[1]]);
    expect(getSegmentMatches(matches, 'missing')).toEqual([]);

    const updated = [matches[1]];
    expect(getSegmentMatches(updated, 'a')).toEqual([]);
    expect(getSegmentMatches(updated, 'b')).toEqual([matches[1]]);
  });
});

describe('useSearchStore.performSearch', () => {
  beforeEach(() => {
    useSearchStore.setState({
      isOpen: true,
      query: '',
      replaceQuery: '',
      isReplaceOpen: false,
      caseSensitive: false,
      includeTranslation: false,
      matches: [],
      currentMatchIndex: -1,
    });
  });

  it('finds non-overlapping matches only', () => {
    useSearchStore.setState({ query: 'aa' });
    useSearchStore
      .getState()
      .performSearch([{ id: '1', start: 0, end: 1, text: 'aaa', isFinal: true }]);

    expect(useSearchStore.getState().matches).toHaveLength(1);
    expect(useSearchStore.getState().matches[0].startIndex).toBe(0);
  });

  it('respects case sensitivity and includeTranslation options', () => {
    const segments = [
      { id: '1', start: 0, end: 1, text: 'Hello hello', translation: '你好 Hello', isFinal: true },
    ];

    useSearchStore.setState({ query: 'Hello', caseSensitive: true, includeTranslation: true });
    useSearchStore.getState().performSearch(segments);

    expect(useSearchStore.getState().matches).toEqual([
      { segmentId: '1', startIndex: 0, length: 5, text: 'Hello', globalIndex: 0, field: 'text' },
      {
        segmentId: '1',
        startIndex: 3,
        length: 5,
        text: 'Hello',
        globalIndex: 1,
        field: 'translation',
      },
    ]);
  });

  it('clamps currentMatchIndex when preserveIndex is enabled', () => {
    useSearchStore.setState({ query: 'foo', currentMatchIndex: 2 });
    useSearchStore
      .getState()
      .performSearch([{ id: '1', start: 0, end: 1, text: 'foo bar foo', isFinal: true }], {
        preserveIndex: true,
      });

    expect(useSearchStore.getState().currentMatchIndex).toBe(1);
  });

  it('matches decoded HTML entities at plain-text offsets without matching entity names', () => {
    const segments = [
      {
        id: '1',
        start: 0,
        end: 1,
        text: '<p>A &amp; <strong>B</strong></p>',
        isFinal: true,
      },
    ];

    useSearchStore.setState({ query: 'A & B' });
    useSearchStore.getState().performSearch(segments);
    expect(useSearchStore.getState().matches).toEqual([
      { segmentId: '1', startIndex: 0, length: 5, text: 'A & B', globalIndex: 0, field: 'text' },
    ]);

    useSearchStore.setState({ query: 'B' });
    useSearchStore.getState().performSearch(segments);
    expect(useSearchStore.getState().matches).toEqual([
      { segmentId: '1', startIndex: 4, length: 1, text: 'B', globalIndex: 0, field: 'text' },
    ]);

    useSearchStore.setState({ query: 'amp' });
    useSearchStore.getState().performSearch(segments);
    expect(useSearchStore.getState().matches).toEqual([]);
  });

  it('advances past replaced text via pendingAnchor when replacement contains query', () => {
    useSearchStore.setState({ query: 'foo', currentMatchIndex: 0 });
    useSearchStore.getState().setPendingAnchor({
      segmentId: '1',
      field: 'text',
      minStartIndex: 6,
    });
    useSearchStore
      .getState()
      .performSearch([{ id: '1', start: 0, end: 1, text: 'foobar foo', isFinal: true }], {
        preserveIndex: true,
      });

    expect(useSearchStore.getState().currentMatchIndex).toBe(1);
    expect(useSearchStore.getState().matches[1].startIndex).toBe(7);
  });

  it('preserves UTF-16 match offsets after Unicode case-folding expansion', () => {
    useSearchStore.setState({ query: 'world' });
    useSearchStore
      .getState()
      .performSearch([{ id: '1', start: 0, end: 1, text: 'İ world', isFinal: true }]);

    expect(useSearchStore.getState().matches).toEqual([
      { segmentId: '1', startIndex: 2, length: 5, text: 'world', globalIndex: 0, field: 'text' },
    ]);
  });
});
