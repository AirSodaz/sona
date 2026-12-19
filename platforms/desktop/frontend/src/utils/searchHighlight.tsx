import React from 'react';
import type { Match } from '../stores/searchStore';
import { extractPlainTextFromHtml } from './transcriptEditorUtils';
import { sanitizeTranscriptHtml } from './transcriptTextUtils';

interface TextMatchRange {
  start: number;
  end: number;
  isActive: boolean;
  matchIndex: number;
}

const ALLOWED_ELEMENT_TAGS = new Set(['strong', 'em', 'u', 'b', 'i', 's', 'code', 'span', 'br']);

function buildSortedMatchRanges(
  matches: Match[] | undefined,
  activeMatch: Match | null | undefined
): TextMatchRange[] {
  if (!matches || matches.length === 0) return [];
  const activeGlobalIndex = activeMatch?.globalIndex;
  return matches
    .filter((m) => m.length > 0 && m.startIndex >= 0)
    .map((m) => ({
      start: m.startIndex,
      end: m.startIndex + m.length,
      isActive:
        activeMatch != null &&
        ((activeGlobalIndex !== undefined && m.globalIndex === activeGlobalIndex) ||
          (activeMatch.segmentId === m.segmentId &&
            activeMatch.startIndex === m.startIndex &&
            activeMatch.length === m.length &&
            (activeMatch.field ?? 'text') === (m.field ?? 'text'))),
      matchIndex: m.globalIndex ?? -1,
    }))
    .sort((a, b) => a.start - b.start || b.end - a.end);
}

function handleMatchHighlightClick(
  event: React.MouseEvent,
  matchIndex: number,
  onMatchClick?: (index: number) => void
): void {
  if (!onMatchClick || matchIndex === -1) return;
  const selection = window.getSelection();
  if (selection && !selection.isCollapsed && selection.toString().length > 0) {
    return;
  }
  event.stopPropagation();
  onMatchClick(matchIndex);
}

function renderTextWithRanges(
  text: string,
  nodeStart: number,
  ranges: TextMatchRange[],
  keyPrefix: string,
  onMatchClick?: (index: number) => void
): React.ReactNode {
  const nodeEnd = nodeStart + text.length;
  const overlapping = ranges.filter((r) => r.start < nodeEnd && r.end > nodeStart);
  if (overlapping.length === 0) {
    return text;
  }

  const parts: React.ReactNode[] = [];
  let cursor = nodeStart;
  let partIdx = 0;

  for (const range of overlapping) {
    const start = Math.max(cursor, range.start);
    const end = Math.min(nodeEnd, range.end);
    if (end <= start) continue;

    if (start > cursor) {
      parts.push(text.slice(cursor - nodeStart, start - nodeStart));
    }

    const slice = text.slice(start - nodeStart, end - nodeStart);
    const className = range.isActive ? 'search-match-active' : 'search-match';
    parts.push(
      <span
        key={`${keyPrefix}-m-${partIdx++}`}
        className={className}
        data-match-index={range.matchIndex !== -1 ? range.matchIndex : undefined}
        onClick={
          onMatchClick && range.matchIndex !== -1
            ? (e) => handleMatchHighlightClick(e, range.matchIndex, onMatchClick)
            : undefined
        }
      >
        {slice}
      </span>
    );

    cursor = end;
  }

  if (cursor < nodeEnd) {
    parts.push(text.slice(cursor - nodeStart));
  }

  return parts;
}

/**
 * Renders plain text (such as a translation line) with search match highlights.
 */
export function renderHighlightedPlainText(
  text: string,
  matches: Match[] | undefined,
  activeMatch: Match | null | undefined,
  onMatchClick?: (index: number) => void
): React.ReactNode {
  const ranges = buildSortedMatchRanges(matches, activeMatch);
  if (!text || ranges.length === 0) {
    return text;
  }
  return renderTextWithRanges(text, 0, ranges, 'plain', onMatchClick);
}

/**
 * Renders sanitized transcript HTML into safe React nodes while highlighting
 * plain-text search match offsets — ensuring edited or formatted segments
 * keep search highlights even when token timings no longer match.
 */
export function renderHighlightedHtmlNodes(
  html: string,
  matches: Match[] | undefined,
  activeMatch: Match | null | undefined,
  onMatchClick?: (index: number) => void
): React.ReactNode {
  const ranges = buildSortedMatchRanges(matches, activeMatch);
  const sanitized = sanitizeTranscriptHtml(html);

  if (typeof DOMParser === 'undefined') {
    return renderTextWithRanges(
      extractPlainTextFromHtml(sanitized),
      0,
      ranges,
      'html',
      onMatchClick
    );
  }

  const doc = new DOMParser().parseFromString(sanitized, 'text/html');
  let cursor = 0;
  let keyCounter = 0;

  const visit = (node: Node): React.ReactNode => {
    if (node.nodeType === Node.TEXT_NODE) {
      const value = (node.textContent ?? '').replace(/\u00a0/g, ' ');
      const start = cursor;
      cursor += value.length;
      return renderTextWithRanges(value, start, ranges, `t-${keyCounter++}`, onMatchClick);
    }

    if (node.nodeType !== Node.ELEMENT_NODE) {
      return null;
    }

    const el = node as HTMLElement;
    const tag = el.tagName.toLowerCase();
    const key = `el-${keyCounter++}`;

    if (tag === 'br') {
      return React.createElement('br', { key });
    }

    const children = Array.from(el.childNodes).map(visit);

    // Unwrap `p` (rendered inside `<p className="segment-text">`) and unknown tags to keep DOM nesting valid.
    if (!ALLOWED_ELEMENT_TAGS.has(tag)) {
      return React.createElement(React.Fragment, { key }, ...children);
    }

    const className = el.getAttribute('class') || undefined;
    return React.createElement(tag, { key, className }, ...children);
  };

  return Array.from(doc.body.childNodes).map(visit);
}
