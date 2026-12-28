const NORMALIZE_REGEX = /[^\p{L}\p{N}]/gu;
const PUNCTUATION_ONLY_REGEX = /^[^\p{L}\p{N}]+$/u;
const WHITESPACE_ONLY_REGEX = /^\s+$/;
const LEXER_REGEX =
  /(<\/?(?:b|i|u|s|strong|em|code)>)|(<\/?p>)|(\s+)|([\p{sc=Han}])|([^<\s\p{sc=Han}]+)|(<)/giu;

export interface TimedTextToken<Timing> {
  text: string;
  timing: Timing;
}

export interface AlignedTextUnit<Timing> {
  text: string;
  timing: Timing;
}

interface FormattedTextUnit {
  text: string;
  normalizedText: string;
}

const SAFE_TAGS = new Set(['strong', 'em', 'u', 'b', 'i', 's', 'code', 'span', 'p', 'br']);

function escapeHtmlAttribute(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
}

/**
 * Sanitizes HTML for safe rendering via dangerouslySetInnerHTML.
 * Only allows known-safe inline/block tags and strips all attributes
 * except `class` (needed for Lexical theme classes).
 */
export function sanitizeTranscriptHtml(text: string): string {
  // Regex matches HTML tags, handling double-quoted, single-quoted attributes, and unclosed tags.
  // Allowing < inside to match the original parser's cross-tag behavior for literal <.
  const TAG_REGEX = /<(?:"[^"]*"|'[^']*'|[^'">])*(?:>|$)/g;

  return text.replace(TAG_REGEX, (tag) => {
    const tagNameMatch = tag.match(/^<\/?([a-zA-Z0-9]+)/);
    if (!tagNameMatch) {
      return tag.replace(/</g, '&lt;').replace(/>/g, '&gt;');
    }
    const tagName = tagNameMatch[1].toLowerCase();
    if (!SAFE_TAGS.has(tagName)) {
      return tag.replace(/</g, '&lt;').replace(/>/g, '&gt;');
    }
    if (tag.startsWith('</')) return `</${tagName}>`;

    // Match double, single, or unquoted class values and escape attribute metacharacters.
    const classMatch = tag.match(/(?:^|\s)class\s*=\s*(?:"([^"]*)"|'([^']*)'|([^>\s"']+))/i);
    const clsVal = classMatch ? (classMatch[1] ?? classMatch[2] ?? classMatch[3] ?? '') : '';
    const cls = classMatch ? ` class="${escapeHtmlAttribute(clsVal)}"` : '';
    return `<${tagName}${cls}>`;
  });
}

/** Strips HTML-like formatting tags from transcript text. */
export function stripHtmlTags(text: string): string {
  return text.replace(/<\/?[^>]+(>|$)/g, '');
}

const HTML_ENTITY_REGEX = /&(?:#x[0-9a-f]+|#[0-9]+|[a-zA-Z][a-zA-Z0-9]+);/gi;
const HTML_ENTITY_MAP: Record<string, string> = {
  '&nbsp;': ' ',
  '&amp;': '&',
  '&lt;': '<',
  '&gt;': '>',
  '&quot;': '"',
  '&#39;': "'",
  '&apos;': "'",
};

let entityDecoderTextarea: HTMLTextAreaElement | null = null;

/** Decodes a single basic, numeric, or HTML5 named entity token. Returns the original token if unrecognized. */
export function decodeHtmlEntity(entity: string): string {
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
    return entity;
  }
  if (lower.startsWith('&#')) {
    const codePoint = Number.parseInt(lower.slice(2, -1), 10);
    if (Number.isFinite(codePoint) && codePoint > 0 && codePoint <= 0x10ffff) {
      return codePoint === 0xa0 ? ' ' : String.fromCodePoint(codePoint);
    }
    return entity;
  }
  if (typeof document !== 'undefined') {
    if (!entityDecoderTextarea) {
      entityDecoderTextarea = document.createElement('textarea');
    }
    entityDecoderTextarea.innerHTML = entity;
    const decoded = entityDecoderTextarea.value.replace(/\u00a0/g, ' ');
    return decoded;
  }
  return entity;
}

/** Decodes common HTML entities in plain text fragments. */
export function decodeBasicHtmlEntities(text: string): string {
  if (!text.includes('&')) return text;
  return text.replace(HTML_ENTITY_REGEX, (entity) => decodeHtmlEntity(entity));
}

/**
 * Extracts normalized plain text from transcript HTML using the same sanitization path
 * as `renderHighlightedHtmlNodes` so search, highlight, and replace offsets always agree.
 */
export function extractPlainTextFromHtml(html: string): string {
  if (!html) return '';
  const sanitized = sanitizeTranscriptHtml(html);
  if (typeof DOMParser !== 'undefined') {
    const doc = new DOMParser().parseFromString(sanitized, 'text/html');
    return (doc.body.textContent ?? '').replace(/\u00a0/g, ' ');
  }
  return decodeBasicHtmlEntities(stripHtmlTags(sanitized));
}

function normalizeAlignmentText(text: string): string {
  return text.toLowerCase().replace(NORMALIZE_REGEX, '');
}

function buildFormattedTextUnits(text: string): FormattedTextUnit[] {
  const words: string[] = [];
  const normalizedWords: string[] = [];
  const activeTags = new Set<string>();

  let match: RegExpExecArray | null;
  LEXER_REGEX.lastIndex = 0;

  // biome-ignore lint/suspicious/noAssignInExpressions: standard regex exec loop
  while ((match = LEXER_REGEX.exec(text)) !== null) {
    const [full, inlineTag, blockTag] = match;

    if (blockTag) {
      continue;
    }

    if (inlineTag) {
      const tagName = inlineTag.replace(/[</>]/g, '').toLowerCase();
      if (inlineTag.startsWith('</')) {
        activeTags.delete(tagName);
      } else {
        activeTags.add(tagName);
      }
      continue;
    }

    let wrapped = full;
    const sortedTags = Array.from(activeTags).sort().reverse();
    for (const activeTag of sortedTags) {
      wrapped = `<${activeTag}>${wrapped}</${activeTag}>`;
    }

    const isPunctuation = PUNCTUATION_ONLY_REGEX.test(full) && !WHITESPACE_ONLY_REGEX.test(full);
    const previousWord = words[words.length - 1];
    if (
      words.length > 0 &&
      isPunctuation &&
      !WHITESPACE_ONLY_REGEX.test(stripHtmlTags(previousWord))
    ) {
      words[words.length - 1] += wrapped;
      normalizedWords[normalizedWords.length - 1] = normalizeAlignmentText(
        stripHtmlTags(words[words.length - 1])
      );
      continue;
    }

    words.push(wrapped);
    normalizedWords.push(normalizeAlignmentText(stripHtmlTags(wrapped)));
  }

  return words.map((word, index) => ({
    text: word,
    normalizedText: normalizedWords[index],
  }));
}

function buildTokenCharacterIndex(normalizedTokens: string[]): {
  joinedTokens: string;
  charToTokenIndex: number[];
} {
  let joinedTokens = '';
  const charToTokenIndex: number[] = [];

  for (let tokenIndex = 0; tokenIndex < normalizedTokens.length; tokenIndex += 1) {
    const token = normalizedTokens[tokenIndex];
    joinedTokens += token;
    for (let charIndex = 0; charIndex < token.length; charIndex += 1) {
      charToTokenIndex.push(tokenIndex);
    }
  }

  return { joinedTokens, charToTokenIndex };
}

function createFallbackTimingResolver<Timing>(
  tokens: Array<TimedTextToken<Timing>>,
  charToTokenIndex: number[]
): (charPos: number) => Timing | undefined {
  const lastMappedTokenIndex = charToTokenIndex[charToTokenIndex.length - 1];

  return (charPos: number): Timing | undefined => {
    if (tokens.length === 0) {
      return undefined;
    }

    if (charToTokenIndex.length === 0) {
      return tokens[tokens.length - 1].timing;
    }

    if (charPos >= charToTokenIndex.length) {
      return tokens[lastMappedTokenIndex].timing;
    }

    return tokens[charToTokenIndex[charPos]].timing;
  };
}

/** Aligns formatted transcript text units to timing payloads from raw model tokens. */
export function alignTextToTimedTokens<Timing>(
  text: string,
  tokens: Array<TimedTextToken<Timing>>
): Array<AlignedTextUnit<Timing>> {
  const safeText = typeof text === 'string' ? text : String(text || '');
  if (!safeText || tokens.length === 0) {
    return [];
  }

  const normalizedTokens = tokens.map((token) =>
    typeof token.text === 'string' ? normalizeAlignmentText(token.text) : ''
  );
  const textUnits = buildFormattedTextUnits(safeText);
  const { joinedTokens, charToTokenIndex } = buildTokenCharacterIndex(normalizedTokens);
  const getFallbackTiming = createFallbackTimingResolver(tokens, charToTokenIndex);
  const result: Array<AlignedTextUnit<Timing>> = [];
  let charPos = 0;
  const maxChars = joinedTokens.length;

  for (let index = 0; index < textUnits.length; index += 1) {
    const unit = textUnits[index];
    const cleanText = stripHtmlTags(unit.text);
    const normalizedText = unit.normalizedText;

    if (!cleanText.trim() || !normalizedText) {
      const timing = getFallbackTiming(charPos);
      if (timing !== undefined) {
        result.push({ text: unit.text, timing });
      }
      continue;
    }

    const searchLimit = Math.max(20, normalizedText.length * 2);
    const searchWindow = joinedTokens.substring(charPos, charPos + searchLimit);
    const localIndex = searchWindow.indexOf(normalizedText);
    let timing = getFallbackTiming(charPos);

    if (localIndex !== -1) {
      const matchPos = charPos + localIndex;
      timing = getFallbackTiming(matchPos);
      charPos = matchPos + normalizedText.length;
    } else {
      let nextNormalizedText = '';
      for (let nextIndex = index + 1; nextIndex < textUnits.length; nextIndex += 1) {
        nextNormalizedText = textUnits[nextIndex].normalizedText;
        if (nextNormalizedText) {
          break;
        }
      }

      if (nextNormalizedText) {
        const nextSearchWindow = joinedTokens.substring(
          charPos,
          charPos + searchLimit + nextNormalizedText.length
        );
        const nextLocalIndex = nextSearchWindow.indexOf(nextNormalizedText);
        charPos = nextLocalIndex !== -1 ? charPos + nextLocalIndex : charPos + 1;
      } else {
        charPos = maxChars;
      }
    }

    if (timing !== undefined) {
      result.push({ text: unit.text, timing });
    }

    if (charPos > maxChars) {
      charPos = maxChars;
    }
  }

  return result;
}
