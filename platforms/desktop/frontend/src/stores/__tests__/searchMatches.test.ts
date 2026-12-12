import { describe, expect, it } from 'vitest';
import { getSegmentMatches, type Match } from '../searchStore';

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
