import {
  $getRoot,
  $getSelection,
  $isRangeSelection,
  $isTextNode,
  type LexicalEditor,
} from 'lexical';
import { getBlockCaretTextOffset } from './lexicalSplitUtils';
import {
  decodeBasicHtmlEntities,
  decodeHtmlEntity,
  extractPlainTextFromHtml,
  sanitizeTranscriptHtml,
} from './transcriptTextUtils';

export { decodeBasicHtmlEntities, extractPlainTextFromHtml };

const WORD_COUNT_REGEX = /[\p{sc=Han}\p{sc=Hiragana}\p{sc=Katakana}\p{sc=Hangul}]|[\p{L}\d]+/gu;

const HTML_TAG_TOKEN_REGEX = /(<\/?[a-zA-Z0-9]+(?:"[^"]*"|'[^']*'|[^'">])*>)/g;
const HTML_ENTITY_SPLIT_REGEX = /(&(?:#x[0-9a-f]+|#[0-9]+|[a-zA-Z][a-zA-Z0-9]+);)/gi;

function escapeRegExp(str: string): string {
  return str.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

/**
 * Finds all non-overlapping occurrences of `query` in `plainText`, returning UTF-16 ranges
 * in the original string (safe for Unicode case-folding length changes like `'İ'`).
 */
export function findPlainTextRanges(
  plainText: string,
  query: string,
  caseSensitive = false
): Array<{ start: number; end: number }> {
  if (!plainText || !query) {
    return [];
  }
  const flags = caseSensitive ? 'gu' : 'giu';
  const regex = new RegExp(escapeRegExp(query), flags);
  const ranges: Array<{ start: number; end: number }> = [];
  let match: RegExpExecArray | null;
  // biome-ignore lint/suspicious/noAssignInExpressions: standard regex exec loop
  while ((match = regex.exec(plainText)) !== null) {
    if (match[0].length === 0) {
      regex.lastIndex += 1;
      continue;
    }
    ranges.push({ start: match.index, end: match.index + match[0].length });
  }
  return ranges;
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
    const tagStack: string[][] = [];
    const activeCounts = new Map<string, number>();
    const wrapActive = (text: string): string => {
      if (!text) return '';
      const sorted = Array.from(activeCounts.entries())
        .filter(([, count]) => count > 0)
        .map(([tag]) => tag)
        .sort();
      return sorted.reduceRight((acc, tag) => `<${tag}>${acc}</${tag}>`, text);
    };

    const tokens = sanitized
      .replace(/<\/(?:p|div)[^>]*>\s*<(?:p|div)[^>]*>/gi, '\n')
      .replace(/<\/?(?:p|div)[^>]*>/gi, '')
      .split(/(<\/?[a-zA-Z0-9]+[^>]*>)/g);

    return tokens
      .map((token) => {
        if (!token) return '';
        if (token.startsWith('<') && token.endsWith('>')) {
          const isClose = token.startsWith('</');
          const nameMatch = token.match(/^<\/?([a-zA-Z0-9]+)/);
          const tag = nameMatch ? nameMatch[1].toLowerCase() : '';
          if (tag === 'br') return '<br>';
          if (!isClose) {
            let added: string[] = [];
            if (tag === 'span') {
              const classMatch = token.match(/\bclass="([^"]*)"/i);
              const classes = classMatch ? classMatch[1].split(/\s+/) : [];
              added = classes.flatMap((cls) =>
                cls === 'editor-underline-strikethrough'
                  ? ['u', 's']
                  : FORMAT_CLASS_TO_TAG[cls]
                    ? [FORMAT_CLASS_TO_TAG[cls]]
                    : []
              );
            } else {
              const canonical = FORMAT_TAG_ALIASES[tag];
              if (canonical) {
                added = [canonical];
              }
            }
            tagStack.push(added);
            for (const f of added) {
              activeCounts.set(f, (activeCounts.get(f) ?? 0) + 1);
            }
            return '';
          }
          const popped = tagStack.pop() ?? [];
          for (const f of popped) {
            activeCounts.set(f, Math.max(0, (activeCounts.get(f) ?? 0) - 1));
          }
          return '';
        }
        return wrapActive(token);
      })
      .join('');
  }

  const doc = new DOMParser().parseFromString(sanitized, 'text/html');

  const wrapCanonicalFormats = (text: string, formats: ReadonlySet<string>): string => {
    if (!text) return '';
    const sorted = Array.from(formats).sort();
    return sorted.reduceRight((acc, tag) => `<${tag}>${acc}</${tag}>`, text);
  };

  const serializeNode = (node: Node, activeFormats: ReadonlySet<string>): string => {
    if (node.nodeType === Node.TEXT_NODE) {
      const escaped = (node.textContent ?? '')
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;');
      return wrapCanonicalFormats(escaped, activeFormats);
    }

    if (node.nodeType !== Node.ELEMENT_NODE) {
      return '';
    }

    const el = node as HTMLElement;
    const rawTag = el.tagName.toLowerCase();

    if (rawTag === 'br') {
      return '<br>';
    }

    if (rawTag === 'p' || rawTag === 'div') {
      return Array.from(el.childNodes)
        .map((child) => serializeNode(child, activeFormats))
        .join('');
    }

    let nextFormats: ReadonlySet<string> = activeFormats;
    if (rawTag === 'span') {
      const classes = Array.from(el.classList);
      const formatTags = classes.flatMap((cls) => {
        if (cls === 'editor-underline-strikethrough') {
          return ['u', 's'];
        }
        const mapped = FORMAT_CLASS_TO_TAG[cls];
        return mapped ? [mapped] : [];
      });
      if (formatTags.length > 0) {
        const updated = new Set(activeFormats);
        for (const tag of formatTags) {
          updated.add(tag);
        }
        nextFormats = updated;
      }
    } else {
      const canonicalTag = FORMAT_TAG_ALIASES[rawTag];
      if (canonicalTag) {
        const updated = new Set(activeFormats);
        updated.add(canonicalTag);
        nextFormats = updated;
      }
    }

    return Array.from(el.childNodes)
      .map((child) => serializeNode(child, nextFormats))
      .join('');
  };

  const blocks: string[] = [];
  let inlineBuffer = '';
  const flushInline = () => {
    if (inlineBuffer) {
      blocks.push(inlineBuffer);
      inlineBuffer = '';
    }
  };
  for (const child of Array.from(doc.body.childNodes)) {
    if (
      child.nodeType === Node.ELEMENT_NODE &&
      ((child as HTMLElement).tagName.toLowerCase() === 'p' ||
        (child as HTMLElement).tagName.toLowerCase() === 'div')
    ) {
      flushInline();
      blocks.push(serializeNode(child, new Set()));
    } else {
      inlineBuffer += serializeNode(child, new Set());
    }
  }
  flushInline();

  return blocks.join('\n');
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
  // Sanitize first so non-whitelisted tags/comments match extractPlainTextFromHtml offsets.
  const sanitizedHtml = sanitizeTranscriptHtml(html);
  const escapedReplacement = escapeHtmlText(replacement);
  const targetEnd = startIndex + length;
  const parts = sanitizedHtml.split(HTML_TAG_TOKEN_REGEX);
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
  const ranges = findPlainTextRanges(plainText, query, caseSensitive);

  if (ranges.length === 0) {
    return { html, count: 0 };
  }

  let nextHtml = sanitizeTranscriptHtml(html);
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

  // Ensure no preceding sibling (e.g. a leading LineBreakNode `<br>`) exists up to parentBlock.
  let current: typeof anchorNode | null = anchorNode;
  while (current && current.getKey() !== parentBlock.getKey()) {
    if (current.getPreviousSibling() !== null) {
      return false;
    }
    current = current.getParent();
  }
  return Boolean(current);
}

/**
 * Reads the current collapsed caret offset across `root.getAllTextNodes()` so it round-trips
 * cleanly with `applyInitialCaretSelection` during undo/redo. Returns `null` when unavailable.
 */
export function getLexicalCaretTextOffset(editor: LexicalEditor): number | null {
  if (typeof editor.getEditorState !== 'function') {
    return null;
  }
  let result: number | null = null;
  try {
    editor.getEditorState().read(() => {
      const selection = $getSelection();
      if (!$isRangeSelection(selection) || !selection.isCollapsed()) {
        return;
      }

      const anchor = selection.anchor;
      const anchorNode = anchor.getNode();
      const textNodes = $getRoot().getAllTextNodes();
      if (textNodes.length === 0) {
        result = 0;
        return;
      }

      if ($isTextNode(anchorNode)) {
        let cursor = 0;
        for (const textNode of textNodes) {
          if (textNode.getKey() === anchorNode.getKey()) {
            result = cursor + anchor.offset;
            return;
          }
          cursor += textNode.getTextContentSize();
        }
        return;
      }

      const parentBlock = anchorNode.getTopLevelElement();
      if (!parentBlock) {
        return;
      }
      const blockOffset = getBlockCaretTextOffset(
        parentBlock,
        anchor.type,
        anchorNode,
        anchor.offset
      );
      if (blockOffset === null) {
        return;
      }
      // Compute exact preceding TextNode lengths before `parentBlock`.
      let priorLength = 0;
      for (const block of $getRoot().getChildren()) {
        if (block.getKey() === parentBlock.getKey()) {
          break;
        }
        priorLength += block.getTextContentSize();
      }
      result = priorLength + blockOffset;
    });
  } catch {
    return null;
  }
  return result;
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

      const offset = getBlockCaretTextOffset(parentBlock, anchor.type, anchorNode, anchor.offset);
      if (offset === null) {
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
