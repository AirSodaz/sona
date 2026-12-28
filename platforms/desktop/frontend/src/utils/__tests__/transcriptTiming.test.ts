import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../../types/transcript';
import { normalizeTranscriptSegment } from '../transcriptTiming';

describe('normalizeTranscriptSegment', () => {
  it('does not preserve token timing text that no longer matches edited segment text', () => {
    const segment: TranscriptSegment = {
      id: 'seg-1',
      text: 'Edited text',
      start: 0,
      end: 2,
      isFinal: true,
      timing: {
        level: 'token',
        source: 'model',
        units: [
          { text: 'Hello', start: 0, end: 1 },
          { text: 'world', start: 1, end: 2 },
        ],
      },
      tokens: ['Hello', 'world'],
      timestamps: [0, 1],
    };

    const normalized = normalizeTranscriptSegment(segment);
    const renderedText = normalized.timing?.units.map((unit) => unit.text).join('');

    expect(renderedText).toBe('Edited text');
  });

  it('does not preserve token timing text when edited text only changes punctuation', () => {
    const segment: TranscriptSegment = {
      id: 'seg-1',
      text: 'Hello, world',
      start: 0,
      end: 2,
      isFinal: true,
      timing: {
        level: 'token',
        source: 'model',
        units: [
          { text: 'Hello', start: 0, end: 0.5 },
          { text: ' ', start: 0.5, end: 1 },
          { text: 'world', start: 1, end: 2 },
        ],
      },
      tokens: ['Hello', 'world'],
      timestamps: [0, 1],
    };

    const normalized = normalizeTranscriptSegment(segment);
    const renderedText = normalized.timing?.units.map((unit) => unit.text).join('');

    expect(renderedText).toBe('Hello, world');
  });

  it('preserves Rust token-level timing on HTML-formatted segments', () => {
    const segment: TranscriptSegment = {
      id: 'seg-html',
      text: '<p>In <b>2026</b></p>',
      start: 0,
      end: 2,
      isFinal: true,
      timing: {
        level: 'token',
        source: 'model',
        units: [
          { text: 'In', start: 0, end: 0.5 },
          { text: '2026', start: 0.6, end: 1.8 },
        ],
      },
    };

    const normalized = normalizeTranscriptSegment(segment);
    expect(normalized.timing?.level).toBe('token');
    expect(normalized.timing?.units).toHaveLength(2);
    expect(normalized.timing?.units[1]?.start).toBe(0.6);
  });

  it('does not double-unescape HTML entities when matching timing units', () => {
    const segment: TranscriptSegment = {
      id: 'seg-entity',
      text: '<p>a &amp;lt; b</p>',
      start: 0,
      end: 2,
      isFinal: true,
      timing: {
        level: 'token',
        source: 'model',
        units: [
          { text: 'a', start: 0, end: 0.5 },
          { text: '<', start: 0.6, end: 1.2 },
          { text: 'b', start: 1.3, end: 2 },
        ],
      },
    };

    const normalized = normalizeTranscriptSegment(segment);
    // "&amp;lt;" decodes once to "&lt;", not "<", so stale units must not match.
    expect(normalized.timing?.level).toBe('segment');
  });
});
