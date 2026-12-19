import { $getSelection, $isRangeSelection, type LexicalEditor } from 'lexical';
import { sanitizeTranscriptHtml, stripHtmlTags } from './transcriptTextUtils';

const WORD_COUNT_REGEX = /[\p{sc=Han}\p{sc=Hiragana}\p{sc=Katakana}\p{sc=Hangul}]|[\p{L}\d]+/gu;

const HTML_ENTITY_REGEX = /&(?:nbsp|amp|lt|gt|quot|#39|apos|#x[0-9a-f]+|#[0-9]+);/gi;
const HTML_TAG_TOKEN_REGEX = /(<\/?[a-zA-Z0-9]+(?:"[^"]*"|'[^']*'|[^'">])*>)/g;
const HTML_ENTITY_SPLIT_REGEX = /(&(?:nbsp|amp|lt|gt|quot|#39|apos|#x[0-9a-f]+|#[0-9]+);)/gi;
const HTML_ENTITY_MAP: Record<string, string> = {
  '&nbsp;': ' ',
  '&amp;': '&',
  '&lt;': '<',
  '&gt;': '>',
  '&quot;': '"',
  '&#39;': "'",
  '&apos;': "'",
};

function decodeHtmlEntity(entity: string): string {
  const lower = entity.toLowerCase();
  const mapped = HTML_ENTITY_MAP[lower];
  if (mapped !== undefined) {
    return mapped;
  }
  if (lower.startsWith('&#x')) {
    const codePoint = Number.parseInt(lower.slice(3, -1), 16);
    if (Number.isFinite(codePoint) && codePoint > 0 && codePoint <= 0x10ffff) {
      return codePoint === 0xa0 ? ' ' : String.fromCodePoint(codePoint);
    }
  } else if (lower.startsWith('&#')) {
    const codePoint = Number.parseInt(lower.slice(2, -1), 10);
    if (Number.isFinite(codePoint) && codePoint > 0 && codePoint <= 0x10ffff) {
      return codePoint === 0xa0 ? ' ' : String.fromCodePoint(codePoint);
    }
  }
  return entity;
}

/** Decodes common HTML entities in plain text fragments. */
export function decodeBasicHtmlEntities(text: string): string {
  if (!text.includes('&')) return text;
  return text.replace(HTML_ENTITY_REGEX, (entity) => decodeHtmlEntity(entity));
}

/** Extracts normalized plain text from transcript HTML for search, counts, and empty checks. */
export function extractPlainTextFromHtml(html: string): string {
  if (!html) return '';
  return decodeBasicHtmlEntities(stripHtmlTags(html));
}

/** Returns true when transcript HTML contains no visible text characters. */
export function isTranscriptHtmlEmpty(html: string): boolean {
  return extractPlainTextFromHtml(html).trim().length === 0;
}

/** Counts CJK characters and alphanumeric words across segments, ignoring HTML markup. */
export function countTranscriptWords(segments: ReadonlyArray<{ text?: string }>): number {
  if (!segments || segments.length === 0) return 0;

  let count = 0;
  for (const segment of segments) {
    if (!segment.text) continue;
    const plainText = extractPlainTextFromHtml(segment.text);
    const matches = plainText.match(WORD_COUNT_REGEX);
    if (matches) {
      count += matches.length;
    }
  }
  return count;
}

const FORMAT_TAG_ALIASES: Record<string, string> = {
  b: 'strong',
  strong: 'strong',
  i: 'em',
  em: 'em',
  u: 'u',
  s: 's',
  code: 'code',
};

const FORMAT_CLASS_TO_TAG: Record<string, string> = {
  'editor-bold': 'strong',
  'editor-italic': 'em',
  'editor-underline': 'u',
  'editor-strikethrough': 's',
  'editor-code': 'code',
};

/**
 * Canonicalizes transcript HTML so Lexical's wrapper tags (`<p>`, bare `<span>`, `dir`,
 * `style="white-space: pre-wrap;"`) and `<b>`/`<strong>` aliases do not trigger false dirty saves,
 * while real text or inline formatting changes are preserved.
 */
export function normalizeHtmlForComparison(html: string): string {
  if (!html) return '';
  const sanitized = sanitizeTranscriptHtml(html);

  if (typeof DOMParser === 'undefined') {
    return sanitized
      .replace(/<\/?p[^>]*>/gi, '')
      .replace(/<\/?span[^>]*>/gi, '')
      .replace(/<b>/gi, '<strong>')
      .replace(/<\/b>/gi, '</strong>')
      .replace(/<i>/gi, '<em>')
      .replace(/<\/i>/gi, '</em>');
  }

  const doc = new DOMParser().parseFromString(sanitized, 'text/html');

  const serializeNode = (node: Node): string => {
    if (node.nodeType === Node.TEXT_NODE) {
      return (node.textContent ?? '')
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;');
    }

    if (node.nodeType !== Node.ELEMENT_NODE) {
      return '';
    }

    const el = node as HTMLElement;
    const rawTag = el.tagName.toLowerCase();
    const childrenHtml = Array.from(el.childNodes).map(serializeNode).join('');

    if (rawTag === 'br') {
      return '<br>';
    }

    if (rawTag === 'p' || rawTag === 'div') {
      return childrenHtml;
    }

    if (rawTag === 'span') {
      const classes = Array.from(el.classList);
      const formatTags = classes
        .flatMap((cls) => {
          if (cls === 'editor-underline-strikethrough') {
            return ['u', 's'];
          }
          const mapped = FORMAT_CLASS_TO_TAG[cls];
          return mapped ? [mapped] : [];
        })
        .sort();

      if (formatTags.length === 0) {
        return childrenHtml;
      }

      return formatTags.reduceRight((acc, tag) => `<${tag}>${acc}</${tag}>`, childrenHtml);
    }

    const canonicalTag = FORMAT_TAG_ALIASES[rawTag];
    if (canonicalTag) {
      return childrenHtml ? `<${canonicalTag}>${childrenHtml}</${canonicalTag}>` : '';
    }

    return childrenHtml;
  };

  return Array.from(doc.body.childNodes).map(serializeNode).join('');
}

/** Returns true when two transcript HTML strings represent different text or formatting. */
export function hasTranscriptHtmlChanged(previousHtml: string, nextHtml: string): boolean {
  return normalizeHtmlForComparison(previousHtml) !== normalizeHtmlForComparison(nextHtml);
}

function escapeHtmlText(text: string): string {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

/**
 * Replaces a single plain-text range `[startIndex, startIndex + length)` inside HTML
 * while keeping existing inline formatting tags and HTML entities intact.
 */
export function replaceRangeInHtml(
  html: string,
  startIndex: number,
  length: number,
  replacement: string
): string {
  if (!html || length <= 0 || startIndex < 0) return html;
  const escapedReplacement = escapeHtmlText(replacement);
  const targetEnd = startIndex + length;
  const parts = html.split(HTML_TAG_TOKEN_REGEX);
  let cursor = 0;
  let inserted = false;

  const updated = parts.map((part) => {
    if (!part) return '';
    if (part.startsWith('<') && part.endsWith('>')) {
      return part;
    }

    const subparts = part.includes('&') ? part.split(HTML_ENTITY_SPLIT_REGEX) : [part];
    return subparts
      .map((subpart) => {
        if (!subpart) return '';
        const isEntity =
          subpart.startsWith('&') && subpart.endsWith(';') && decodeHtmlEntity(subpart) !== subpart;
        const decodedLen = isEntity ? decodeHtmlEntity(subpart).length : subpart.length;
        const partStart = cursor;
        const partEnd = cursor + decodedLen;
        cursor = partEnd;

        if (partEnd <= startIndex || partStart >= targetEnd) {
          return subpart;
        }

        if (isEntity) {
          if (!inserted) {
            inserted = true;
            return escapedReplacement;
          }
          return '';
        }

        const localStart = Math.max(0, startIndex - partStart);
        const localEnd = Math.min(subpart.length, targetEnd - partStart);
        const prefix = subpart.slice(0, localStart);
        const suffix = subpart.slice(localEnd);

        if (!inserted) {
          inserted = true;
          return `${prefix}${escapedReplacement}${suffix}`;
        }

        return `${prefix}${suffix}`;
      })
      .join('');
  });

  return updated.join('');
}

/**
 * Replaces all non-overlapping plain-text occurrences inside HTML while preserving tags.
 */
export function replaceAllInHtml(
  html: string,
  query: string,
  replacement: string,
  caseSensitive = false
): { html: string; count: number } {
  if (!html || !query) {
    return { html, count: 0 };
  }

  const plainText = extractPlainTextFromHtml(html);
  const haystack = caseSensitive ? plainText : plainText.toLowerCase();
  const needle = caseSensitive ? query : query.toLowerCase();

  const ranges: Array<{ start: number; end: number }> = [];
  let cursor = 0;
  while (cursor <= haystack.length - needle.length) {
    const idx = haystack.indexOf(needle, cursor);
    if (idx === -1) break;
    ranges.push({ start: idx, end: idx + needle.length });
    cursor = idx + needle.length;
  }

  if (ranges.length === 0) {
    return { html, count: 0 };
  }

  let nextHtml = html;
  for (let i = ranges.length - 1; i >= 0; i--) {
    const range = ranges[i];
    nextHtml = replaceRangeInHtml(nextHtml, range.start, range.end - range.start, replacement);
  }

  return { html: nextHtml, count: ranges.length };
}

/**
 * Resolves a viewport pointer coordinate inside a readonly segment element into a
 * plain-text character offset for restoring the caret when entering edit mode.
 */
export function resolvePlainTextOffsetFromPoint(
  container: HTMLElement,
  clientX: number,
  clientY: number
): number | null {
  if (typeof document === 'undefined') return null;

  let rangeNode: Node | null = null;
  let rangeOffset = 0;

  const doc = document as Document & {
    caretRangeFromPoint?: (x: number, y: number) => Range | null;
    caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node; offset: number } | null;
  };

  if (typeof doc.caretRangeFromPoint === 'function') {
    const range = doc.caretRangeFromPoint(clientX, clientY);
    if (!range) return null;
    rangeNode = range.startContainer;
    rangeOffset = range.startOffset;
  } else if (typeof doc.caretPositionFromPoint === 'function') {
    const pos = doc.caretPositionFromPoint(clientX, clientY);
    if (!pos) return null;
    rangeNode = pos.offsetNode;
    rangeOffset = pos.offset;
  } else {
    return null;
  }

  if (!container.contains(rangeNode)) {
    return null;
  }

  try {
    const prefixRange = document.createRange();
    prefixRange.selectNodeContents(container);
    prefixRange.setEnd(rangeNode, rangeOffset);
    return prefixRange.toString().length;
  } catch {
    return null;
  }
}

/**
 * Must be called inside a Lexical read/update context.
 * Returns true when the selection is a collapsed caret positioned at the very start
 * of its top-level block (offset 0 before the first character).
 */
export function isLexicalCaretAtBlockStart(): boolean {
  const selection = $getSelection();
  if (!$isRangeSelection(selection) || !selection.isCollapsed()) {
    return false;
  }

  const anchor = selection.anchor;
  if (anchor.offset !== 0) {
    return false;
  }

  const anchorNode = anchor.getNode();
  const parentBlock = anchorNode.getTopLevelElement();
  if (!parentBlock || parentBlock.getPreviousSibling() !== null) {
    return false;
  }

  if (anchor.type === 'element') {
    return anchorNode.getKey() === parentBlock.getKey();
  }

  const firstTextNode = parentBlock.getAllTextNodes()[0];
  return Boolean(firstTextNode && firstTextNode.getKey() === anchorNode.getKey());
}

/**
 * Checks whether the current Lexical selection can be split cleanly into two non-empty segments.
 */
export function canSplitAtLexicalSelection(editor: LexicalEditor): boolean {
  let canSplit = false;
  try {
    editor.getEditorState().read(() => {
      const selection = $getSelection();
      if (!$isRangeSelection(selection) || !selection.isCollapsed()) {
        return;
      }

      const anchor = selection.anchor;
      const anchorNode = anchor.getNode();
      const parentBlock = anchorNode.getTopLevelElement();
      if (!parentBlock) {
        return;
      }

      const fullText = parentBlock.getTextContent();
      if (fullText.length < 2) {
        return;
      }

      const allTextNodes = parentBlock.getAllTextNodes();
      let offset = 0;
      let found = false;
      if (anchor.type === 'text') {
        for (const node of allTextNodes) {
          if (node.getKey() === anchorNode.getKey()) {
            offset += anchor.offset;
            found = true;
            break;
          }
          offset += node.getTextContentSize();
        }
      } else {
        const children = parentBlock.getChildren();
        for (let i = 0; i < Math.min(anchor.offset, children.length); i++) {
          offset += children[i].getTextContentSize();
        }
        found = true;
      }

      if (!found) {
        return;
      }

      const leftText = fullText.slice(0, offset);
      const rightText = fullText.slice(offset);
      canSplit = leftText.trim().length > 0 && rightText.trim().length > 0;
    });
  } catch {
    return false;
  }

  return canSplit;
}
