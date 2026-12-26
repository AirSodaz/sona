import { Fragment, type JSX, memo, type ReactNode, useMemo } from 'react';
import { openUrl } from '../../services/tauri/platform/opener';
import { logger } from '../../utils/logger';
import { Tooltip } from '../ui/Tooltip';

export type TableAlign = 'left' | 'center' | 'right' | null;

export interface ListItemNode {
  text: string;
  children: ListNode[];
}

export interface ListNode {
  ordered: boolean;
  start?: number;
  items: ListItemNode[];
}

export type SummaryMarkdownBlock =
  | { type: 'heading'; level: number; text: string }
  | { type: 'paragraph'; lines: string[] }
  | { type: 'list'; list: ListNode }
  | { type: 'blockquote'; blocks: SummaryMarkdownBlock[] }
  | { type: 'code'; code: string; language?: string }
  | { type: 'hr' }
  | { type: 'table'; headers: string[]; alignments: TableAlign[]; rows: string[][] };

const HR_REGEX = /^\s*([-*_])(?:\s*\1){2,}\s*$/;
const ORDERED_LIST_REGEX = /^(\d{1,4})([.)])\s+(.*)$/;
const BULLET_LIST_REGEX = /^([-*+•])\s+(.*)$/;
const TABLE_SEPARATOR_CELL_REGEX = /^:?-{1,}:?$/;
const MAX_QUOTE_DEPTH = 4;

function parseAtxHeading(trimmedStart: string): { level: number; text: string } | null {
  const match = /^(#{1,6})(?:[ \t]+(.*))?$/.exec(trimmedStart);
  if (!match) {
    return null;
  }
  const rawRest = (match[2] ?? '').trim();
  if (!rawRest) {
    return null;
  }
  const text = rawRest.replace(/[ \t]+#+$/, '').trim();
  if (!text) {
    return null;
  }
  return { level: match[1].length, text };
}

function hasControlChar(value: string): boolean {
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code <= 0x1f || code === 0x7f) {
      return true;
    }
  }
  return false;
}

function isAllowedLinkUrl(rawUrl: string): boolean {
  const trimmed = rawUrl.trim();
  if (!trimmed || hasControlChar(trimmed)) {
    return false;
  }
  const lower = trimmed.toLowerCase();
  if (lower.startsWith('mailto:')) {
    const recipient = trimmed.slice('mailto:'.length).trim();
    if (!recipient || /[\s<>]/.test(recipient)) {
      return false;
    }
    try {
      return new URL(trimmed).protocol === 'mailto:';
    } catch {
      return false;
    }
  }
  try {
    const parsed = new URL(trimmed);
    return parsed.protocol === 'https:' || parsed.protocol === 'http:';
  } catch {
    return false;
  }
}

async function openSafeExternalUrl(url: string): Promise<void> {
  if (!isAllowedLinkUrl(url)) {
    return;
  }
  try {
    await openUrl(url);
  } catch (error) {
    logger.error('Failed to open summary markdown link:', error);
  }
}

function isEscapableMarkdownChar(ch: string): boolean {
  return '\\`*_[]{}()#+-.!~|'.includes(ch);
}

function unescapeMarkdownString(raw: string): string {
  let out = '';
  for (let i = 0; i < raw.length; i += 1) {
    if (raw[i] === '\\' && i + 1 < raw.length && isEscapableMarkdownChar(raw[i + 1])) {
      out += raw[i + 1];
      i += 1;
      continue;
    }
    out += raw[i];
  }
  return out;
}

function isWordChar(ch: string | undefined): boolean {
  if (!ch) return false;
  return /[\p{L}\p{N}]/u.test(ch);
}

interface ParsedLink {
  label: string;
  url: string;
  nextIndex: number;
}

function tryParseLink(text: string, startIndex: number): ParsedLink | null {
  let cursor = startIndex + 1;
  while (cursor < text.length) {
    const ch = text[cursor];
    if (ch === '\\' && cursor + 1 < text.length && isEscapableMarkdownChar(text[cursor + 1])) {
      cursor += 2;
      continue;
    }
    if (ch === '`') {
      let tickLen = 1;
      while (cursor + tickLen < text.length && text[cursor + tickLen] === '`') {
        tickLen += 1;
      }
      const closeIdx = findClosingBackticks(text, cursor + tickLen, tickLen);
      cursor = closeIdx >= 0 ? closeIdx + tickLen : cursor + tickLen;
      continue;
    }
    if (ch === '[') {
      return null;
    }
    if (ch === ']') {
      if (cursor === startIndex + 1 || text[cursor + 1] !== '(') {
        return null;
      }
      let urlCursor = cursor + 2;
      while (urlCursor < text.length && /[ \t]/.test(text[urlCursor])) {
        urlCursor += 1;
      }
      const urlStart = urlCursor;
      let urlEnd = -1;
      let depth = 1;
      while (urlCursor < text.length && depth > 0) {
        const uc = text[urlCursor];
        if (
          uc === '\\' &&
          urlCursor + 1 < text.length &&
          isEscapableMarkdownChar(text[urlCursor + 1])
        ) {
          urlCursor += 2;
          continue;
        }
        if (uc === '(') {
          depth += 1;
          urlCursor += 1;
          continue;
        }
        if (uc === ')') {
          depth -= 1;
          if (depth === 0) {
            urlEnd = urlCursor;
            break;
          }
          urlCursor += 1;
          continue;
        }
        if (/\s/.test(uc)) {
          if (depth !== 1) {
            return null;
          }
          urlEnd = urlCursor;
          break;
        }
        urlCursor += 1;
      }
      if (urlEnd <= urlStart) {
        return null;
      }

      // Optional link title after whitespace: [label](url "title") or [label](url 'title')
      let closeParenIdx = urlEnd;
      if (text[closeParenIdx] !== ')') {
        while (closeParenIdx < text.length && /[ \t]/.test(text[closeParenIdx])) {
          closeParenIdx += 1;
        }
        const quote = text[closeParenIdx];
        if (quote === '"' || quote === "'") {
          closeParenIdx += 1;
          while (closeParenIdx < text.length && text[closeParenIdx] !== quote) {
            if (text[closeParenIdx] === '\\' && closeParenIdx + 1 < text.length) {
              closeParenIdx += 2;
              continue;
            }
            closeParenIdx += 1;
          }
          if (closeParenIdx >= text.length) {
            return null;
          }
          closeParenIdx += 1;
          while (closeParenIdx < text.length && /[ \t]/.test(text[closeParenIdx])) {
            closeParenIdx += 1;
          }
        }
        if (text[closeParenIdx] !== ')') {
          return null;
        }
      }

      const label = text.slice(startIndex + 1, cursor);
      const rawUrl = text.slice(urlStart, urlEnd).trim();
      const unwrapped =
        rawUrl.startsWith('<') && rawUrl.endsWith('>') ? rawUrl.slice(1, -1) : rawUrl;
      const url = unescapeMarkdownString(unwrapped).trim();
      return url ? { label, url, nextIndex: closeParenIdx + 1 } : null;
    }
    cursor += 1;
  }
  return null;
}

function findClosingBackticks(text: string, startIndex: number, tickLen: number): number {
  let cursor = startIndex;
  while (cursor < text.length) {
    if (text[cursor] === '`') {
      let runLen = 1;
      while (cursor + runLen < text.length && text[cursor + runLen] === '`') {
        runLen += 1;
      }
      if (runLen === tickLen) {
        return cursor;
      }
      cursor += runLen;
      continue;
    }
    cursor += 1;
  }
  return -1;
}

function findClosingDelimiter(
  text: string,
  delimiter: string,
  startIndex: number,
  requireNonWordAfter: boolean
): number {
  let cursor = startIndex;
  const delimChar = delimiter[0];
  while (cursor <= text.length - delimiter.length) {
    const ch = text[cursor];
    if (ch === '\\' && cursor + 1 < text.length && isEscapableMarkdownChar(text[cursor + 1])) {
      cursor += 2;
      continue;
    }
    if (ch === '`' && delimiter !== '`') {
      let tickLen = 1;
      while (cursor + tickLen < text.length && text[cursor + tickLen] === '`') {
        tickLen += 1;
      }
      const codeEnd = findClosingBackticks(text, cursor + tickLen, tickLen);
      if (codeEnd >= 0) {
        cursor = codeEnd + tickLen;
        continue;
      }
      cursor += tickLen;
      continue;
    }
    if (ch === delimChar && (delimChar === '*' || delimChar === '_')) {
      let runLen = 1;
      while (cursor + runLen < text.length && text[cursor + runLen] === delimChar) {
        runLen += 1;
      }
      const hasContent = cursor > startIndex;
      const notPrecededBySpace = hasContent && !/\s/.test(text[cursor - 1]);
      const afterRun = cursor + runLen;
      const validBoundary = !requireNonWordAfter || !isWordChar(text[afterRun]);
      if (notPrecededBySpace && validBoundary) {
        if (runLen === delimiter.length) {
          return cursor;
        }
        if (runLen === 3 && (delimiter.length === 1 || delimiter.length === 2)) {
          return cursor + (runLen - delimiter.length);
        }
      }
      cursor += runLen;
      continue;
    }
    if (text.startsWith(delimiter, cursor)) {
      const hasContent = cursor > startIndex;
      const notPrecededBySpace = hasContent && !/\s/.test(text[cursor - 1]);
      const afterIdx = cursor + delimiter.length;
      const validBoundary = !requireNonWordAfter || !isWordChar(text[afterIdx]);
      if (notPrecededBySpace && validBoundary) {
        return cursor;
      }
    }
    cursor += 1;
  }
  return -1;
}

function renderInlineMarkdown(text: string, keyPrefix: string, depth = 0): ReactNode[] {
  if (depth > 8) {
    return [text];
  }
  const nodes: ReactNode[] = [];
  const missedDelimiters = new Set<string>();
  let plainBuffer = '';
  let tokenIndex = 0;
  let i = 0;

  const flushPlain = () => {
    if (plainBuffer) {
      nodes.push(plainBuffer);
      plainBuffer = '';
    }
  };

  while (i < text.length) {
    const ch = text[i];

    if (ch === '\\' && i + 1 < text.length && isEscapableMarkdownChar(text[i + 1])) {
      plainBuffer += text[i + 1];
      i += 2;
      continue;
    }

    if (ch === '`') {
      let tickLen = 1;
      while (i + tickLen < text.length && text[i + tickLen] === '`') {
        tickLen += 1;
      }
      const closeIdx = findClosingBackticks(text, i + tickLen, tickLen);
      if (closeIdx >= 0) {
        flushPlain();
        let codeContent = text.slice(i + tickLen, closeIdx);
        if (
          codeContent.length >= 2 &&
          codeContent.startsWith(' ') &&
          codeContent.endsWith(' ') &&
          /[^ ]/.test(codeContent)
        ) {
          codeContent = codeContent.slice(1, -1);
        }
        const key = `${keyPrefix}-code-${tokenIndex++}`;
        nodes.push(<code key={key}>{codeContent}</code>);
        i = closeIdx + tickLen;
        continue;
      }
      plainBuffer += text.slice(i, i + tickLen);
      i += tickLen;
      continue;
    }

    if (ch === '*' || ch === '_') {
      let runLen = 1;
      while (i + runLen < text.length && text[i + runLen] === ch) {
        runLen += 1;
      }
      const isUnderscore = ch === '_';
      const canOpen = !isUnderscore || i === 0 || !isWordChar(text[i - 1]);
      if (canOpen && i + runLen < text.length && !/\s/.test(text[i + runLen])) {
        const tryLengths = runLen >= 3 ? [3, 2, 1] : runLen === 2 ? [2] : [1];
        let matched = false;
        for (const len of tryLengths) {
          const delim = ch.repeat(len);
          if (missedDelimiters.has(delim)) {
            continue;
          }
          const closeIdx = findClosingDelimiter(text, delim, i + len, isUnderscore);
          if (closeIdx > i + len) {
            flushPlain();
            const key = `${keyPrefix}-em-${tokenIndex++}`;
            const inner = renderInlineMarkdown(text.slice(i + len, closeIdx), key, depth + 1);
            if (len === 3) {
              nodes.push(
                <strong key={key}>
                  <em>{inner}</em>
                </strong>
              );
            } else if (len === 2) {
              nodes.push(<strong key={key}>{inner}</strong>);
            } else {
              nodes.push(<em key={key}>{inner}</em>);
            }
            i = closeIdx + len;
            matched = true;
            break;
          }
          missedDelimiters.add(delim);
        }
        if (matched) continue;
      }
      plainBuffer += text.slice(i, i + runLen);
      i += runLen;
      continue;
    }

    if (
      text.startsWith('~~', i) &&
      !missedDelimiters.has('~~') &&
      i + 2 < text.length &&
      !/\s/.test(text[i + 2])
    ) {
      const closeIdx = findClosingDelimiter(text, '~~', i + 2, false);
      if (closeIdx > i + 2) {
        flushPlain();
        const key = `${keyPrefix}-del-${tokenIndex++}`;
        nodes.push(
          <del key={key}>{renderInlineMarkdown(text.slice(i + 2, closeIdx), key, depth + 1)}</del>
        );
        i = closeIdx + 2;
        continue;
      }
      missedDelimiters.add('~~');
    }

    if (ch === '[') {
      const parsedLink = tryParseLink(text, i);
      if (parsedLink && isAllowedLinkUrl(parsedLink.url)) {
        flushPlain();
        const key = `${keyPrefix}-link-${tokenIndex++}`;
        nodes.push(
          <Tooltip key={key} content={parsedLink.url} placement="top">
            <button
              type="button"
              className="summary-md-link"
              data-href={parsedLink.url}
              onClick={() => void openSafeExternalUrl(parsedLink.url)}
            >
              {renderInlineMarkdown(parsedLink.label, key, depth + 1)}
            </button>
          </Tooltip>
        );
        i = parsedLink.nextIndex;
        continue;
      }
    }

    plainBuffer += ch;
    i += 1;
  }

  flushPlain();
  return nodes;
}

function splitTableCells(line: string): string[] | null {
  const trimmed = line.trim();
  if (!trimmed.includes('|')) {
    return null;
  }
  const cells: string[] = [];
  let current = '';
  let inCode = false;
  for (let i = 0; i < trimmed.length; i += 1) {
    const ch = trimmed[i];
    if (ch === '\\' && !inCode && i + 1 < trimmed.length) {
      if (trimmed[i + 1] === '|') {
        current += '|';
        i += 1;
        continue;
      }
      if (trimmed[i + 1] === '`') {
        current += '\\`';
        i += 1;
        continue;
      }
    }
    if (ch === '`') {
      inCode = !inCode;
      current += ch;
      continue;
    }
    if (ch === '|' && !inCode) {
      cells.push(current.trim());
      current = '';
      continue;
    }
    current += ch;
  }
  cells.push(current.trim());

  if (trimmed.startsWith('|') && cells.length > 0 && cells[0] === '') {
    cells.shift();
  }
  if (
    trimmed.endsWith('|') &&
    !trimmed.endsWith('\\|') &&
    cells.length > 0 &&
    cells[cells.length - 1] === ''
  ) {
    cells.pop();
  }
  return cells.length >= 2 ? cells : null;
}

function parseTableAlignments(line: string, expectedCols: number): TableAlign[] | null {
  const cells = splitTableCells(line);
  if (!cells || cells.length !== expectedCols) {
    return null;
  }
  const alignments: TableAlign[] = [];
  for (const cell of cells) {
    if (!TABLE_SEPARATOR_CELL_REGEX.test(cell)) {
      return null;
    }
    const startsColon = cell.startsWith(':');
    const endsColon = cell.endsWith(':');
    if (startsColon && endsColon) {
      alignments.push('center');
    } else if (endsColon) {
      alignments.push('right');
    } else if (startsColon) {
      alignments.push('left');
    } else {
      alignments.push(null);
    }
  }
  return alignments;
}

function computeIndentLevel(rawLine: string, trimmedStartLen: number): number {
  const leadingCount = rawLine.length - trimmedStartLen;
  let cols = 0;
  for (let i = 0; i < leadingCount; i += 1) {
    cols += rawLine[i] === '\t' ? 2 : 1;
  }
  return Math.min(3, Math.floor(cols / 2));
}

interface RawListEntry {
  ordered: boolean;
  start?: number;
  indent: number;
  text: string;
}

function parseListLine(rawLine: string): RawListEntry | null {
  const trimmedStart = rawLine.trimStart();
  const indent = computeIndentLevel(rawLine, trimmedStart.length);
  const bulletMatch = BULLET_LIST_REGEX.exec(trimmedStart);
  if (bulletMatch) {
    return { ordered: false, indent, text: bulletMatch[2].trimStart() };
  }
  const orderedMatch = ORDERED_LIST_REGEX.exec(trimmedStart);
  if (orderedMatch) {
    return {
      ordered: true,
      start: Number.parseInt(orderedMatch[1], 10),
      indent,
      text: orderedMatch[3].trimStart(),
    };
  }
  return null;
}

function buildListBlocks(entries: RawListEntry[]): ListNode[] {
  const rootLists: ListNode[] = [];
  const stack: Array<{ indent: number; list: ListNode }> = [];

  for (const entry of entries) {
    while (stack.length > 0 && stack[stack.length - 1].indent > entry.indent) {
      stack.pop();
    }

    const top = stack[stack.length - 1];
    if (top && top.indent === entry.indent && top.list.ordered === entry.ordered) {
      top.list.items.push({ text: entry.text, children: [] });
      continue;
    }

    if (top && top.indent < entry.indent && top.list.items.length > 0) {
      const parentItem = top.list.items[top.list.items.length - 1];
      const existingChild = parentItem.children[parentItem.children.length - 1];
      if (existingChild && existingChild.ordered === entry.ordered) {
        existingChild.items.push({ text: entry.text, children: [] });
        stack.push({ indent: entry.indent, list: existingChild });
      } else {
        const childList: ListNode = {
          ordered: entry.ordered,
          ...(entry.ordered && entry.start !== undefined && entry.start !== 1
            ? { start: entry.start }
            : {}),
          items: [{ text: entry.text, children: [] }],
        };
        parentItem.children.push(childList);
        stack.push({ indent: entry.indent, list: childList });
      }
      continue;
    }

    // Sibling list with switched ordered/unordered type at same indent or new root list
    if (top && top.indent === entry.indent) {
      stack.pop();
    }
    const newList: ListNode = {
      ordered: entry.ordered,
      ...(entry.ordered && entry.start !== undefined && entry.start !== 1
        ? { start: entry.start }
        : {}),
      items: [{ text: entry.text, children: [] }],
    };
    const parentFrame = stack[stack.length - 1];
    if (parentFrame && parentFrame.list.items.length > 0) {
      parentFrame.list.items[parentFrame.list.items.length - 1].children.push(newList);
    } else {
      rootLists.push(newList);
    }
    stack.push({ indent: entry.indent, list: newList });
  }

  return rootLists;
}

function isBlockInterruptingLine(rawLine: string): boolean {
  const fenceMatch = /^[ ]{0,3}(`{3,}|~{3,})(.*)$/.exec(rawLine);
  if (fenceMatch && (fenceMatch[1][0] !== '`' || !fenceMatch[2].includes('`'))) {
    return true;
  }
  const trimmedStart = rawLine.trimStart();
  if (trimmedStart.startsWith('>')) {
    return true;
  }
  if (HR_REGEX.test(rawLine)) {
    return true;
  }
  if (parseAtxHeading(trimmedStart)) {
    return true;
  }
  if (parseListLine(rawLine)) {
    return true;
  }
  return false;
}

export function parseSummaryMarkdownBlocks(
  markdown: string,
  quoteDepth = 0
): SummaryMarkdownBlock[] {
  if (!markdown.trim()) {
    return [];
  }

  const lines = markdown.replace(/\r\n/g, '\n').replace(/\r/g, '\n').split('\n');
  const blocks: SummaryMarkdownBlock[] = [];
  let paragraphLines: string[] = [];
  let quoteLines: string[] = [];
  let listEntries: RawListEntry[] = [];

  let fenceChar: string | null = null;
  let fenceLen = 0;
  let codeLanguage: string | undefined;
  let codeLines: string[] = [];

  const flushParagraph = () => {
    if (paragraphLines.length > 0) {
      blocks.push({ type: 'paragraph', lines: paragraphLines });
      paragraphLines = [];
    }
  };

  const flushQuote = () => {
    if (quoteLines.length > 0) {
      const nestedBlocks =
        quoteDepth < MAX_QUOTE_DEPTH
          ? parseSummaryMarkdownBlocks(quoteLines.join('\n'), quoteDepth + 1)
          : [{ type: 'paragraph' as const, lines: quoteLines }];
      if (nestedBlocks.length > 0) {
        blocks.push({ type: 'blockquote', blocks: nestedBlocks });
      }
      quoteLines = [];
    }
  };

  const flushList = () => {
    if (listEntries.length > 0) {
      for (const list of buildListBlocks(listEntries)) {
        blocks.push({ type: 'list', list });
      }
      listEntries = [];
    }
  };

  const flushCode = () => {
    blocks.push({
      type: 'code',
      code: codeLines.join('\n'),
      ...(codeLanguage ? { language: codeLanguage } : {}),
    });
    codeLines = [];
    codeLanguage = undefined;
  };

  for (let idx = 0; idx < lines.length; idx += 1) {
    const rawLine = lines[idx];
    const fenceMatch = /^[ ]{0,3}(`{3,}|~{3,})(.*)$/.exec(rawLine);

    if (fenceChar !== null) {
      if (
        fenceMatch &&
        fenceMatch[1][0] === fenceChar &&
        fenceMatch[1].length >= fenceLen &&
        /^[ \t]*$/.test(fenceMatch[2])
      ) {
        flushCode();
        fenceChar = null;
        fenceLen = 0;
      } else {
        codeLines.push(rawLine);
      }
      continue;
    }

    if (fenceMatch && (fenceMatch[1][0] !== '`' || !fenceMatch[2].includes('`'))) {
      flushParagraph();
      flushQuote();
      flushList();
      fenceChar = fenceMatch[1][0];
      fenceLen = fenceMatch[1].length;
      const lang = fenceMatch[2].trim();
      codeLanguage = lang || undefined;
      continue;
    }

    if (!rawLine.trim()) {
      flushParagraph();
      flushQuote();
      if (listEntries.length > 0) {
        // Keep loose lists intact when the next non-blank line continues the list.
        let lookahead = idx + 1;
        while (lookahead < lines.length && !lines[lookahead].trim()) {
          lookahead += 1;
        }
        const nextLine = lookahead < lines.length ? lines[lookahead] : null;
        if (!nextLine || !parseListLine(nextLine)) {
          flushList();
        }
      }
      continue;
    }

    const trimmedStart = rawLine.trimStart();

    if (trimmedStart.startsWith('>')) {
      flushParagraph();
      flushList();
      const withoutPrefix = trimmedStart.slice(1);
      quoteLines.push(withoutPrefix.startsWith(' ') ? withoutPrefix.slice(1) : withoutPrefix);
      continue;
    }
    flushQuote();

    if (HR_REGEX.test(rawLine)) {
      flushParagraph();
      flushList();
      blocks.push({ type: 'hr' });
      continue;
    }

    const headingMatch = parseAtxHeading(trimmedStart);
    if (headingMatch) {
      flushParagraph();
      flushList();
      blocks.push({
        type: 'heading',
        level: headingMatch.level,
        text: headingMatch.text,
      });
      continue;
    }

    // Check GFM table: current header row + next separator row
    if (idx + 1 < lines.length) {
      const headerCells = splitTableCells(rawLine);
      if (headerCells) {
        const alignments = parseTableAlignments(lines[idx + 1], headerCells.length);
        if (alignments) {
          flushParagraph();
          flushList();
          const rows: string[][] = [];
          idx += 2;
          while (idx < lines.length && lines[idx].trim()) {
            if (isBlockInterruptingLine(lines[idx])) {
              idx -= 1;
              break;
            }
            const rowCells = splitTableCells(lines[idx]);
            if (!rowCells) {
              idx -= 1;
              break;
            }
            const normalizedRow = headerCells.map((_, colIdx) => rowCells[colIdx] ?? '');
            rows.push(normalizedRow);
            idx += 1;
          }
          blocks.push({ type: 'table', headers: headerCells, alignments, rows });
          continue;
        }
      }
    }

    const listEntry = parseListLine(rawLine);
    if (listEntry) {
      flushParagraph();
      listEntries.push(listEntry);
      continue;
    }

    // Indented continuation line inside an active list item
    if (listEntries.length > 0 && /^(?: {2,}|\t)/.test(rawLine)) {
      const prev = listEntries[listEntries.length - 1];
      prev.text = `${prev.text}\n${trimmedStart.trimEnd()}`;
      continue;
    }

    flushList();
    paragraphLines.push(rawLine.trimEnd());
  }

  if (fenceChar !== null && (codeLines.length > 0 || codeLanguage)) {
    flushCode();
  }
  flushParagraph();
  flushQuote();
  flushList();

  return blocks;
}

function renderLinesWithBreaks(lines: string[], keyPrefix: string): ReactNode[] {
  const nodes: ReactNode[] = [];
  for (let i = 0; i < lines.length; i += 1) {
    const lineKey = `${keyPrefix}-line-${i}`;
    nodes.push(
      <Fragment key={lineKey}>
        {i > 0 ? <br /> : null}
        {renderInlineMarkdown(lines[i], lineKey)}
      </Fragment>
    );
  }
  return nodes;
}

function renderListNode(list: ListNode, keyPrefix: string): JSX.Element {
  const ListTag = list.ordered ? 'ol' : 'ul';
  const listItems: ReactNode[] = [];
  for (let i = 0; i < list.items.length; i += 1) {
    const item = list.items[i];
    const itemKey = `${keyPrefix}-li-${i}`;
    const childLists: ReactNode[] = [];
    for (let c = 0; c < item.children.length; c += 1) {
      childLists.push(renderListNode(item.children[c], `${itemKey}-sub-${c}`));
    }
    listItems.push(
      <li key={itemKey} className="md-li">
        <span>{renderLinesWithBreaks(item.text.split('\n'), itemKey)}</span>
        {childLists}
      </li>
    );
  }
  return (
    <ListTag
      key={keyPrefix}
      start={list.ordered && list.start !== undefined ? list.start : undefined}
    >
      {listItems}
    </ListTag>
  );
}

function renderMarkdownBlock(
  block: SummaryMarkdownBlock,
  blockKey: string,
  tableRegionLabel: string
): JSX.Element {
  switch (block.type) {
    case 'heading': {
      const clampedLevel = Math.min(6, Math.max(1, block.level));
      // Modal title is h3, so semantic heading levels start at h4 to preserve outline order.
      const HeadingTag = (clampedLevel === 1 ? 'h4' : clampedLevel === 2 ? 'h5' : 'h6') as
        | 'h4'
        | 'h5'
        | 'h6';
      return (
        <HeadingTag key={blockKey} className={`summary-md-heading summary-md-h${clampedLevel}`}>
          {renderInlineMarkdown(block.text, blockKey)}
        </HeadingTag>
      );
    }

    case 'paragraph':
      return (
        <p key={blockKey} className="md-p">
          {renderLinesWithBreaks(block.lines, blockKey)}
        </p>
      );

    case 'list':
      return renderListNode(block.list, blockKey);

    case 'blockquote':
      return (
        <blockquote key={blockKey}>
          {block.blocks.map((nested, nestedIdx) =>
            renderMarkdownBlock(nested, `${blockKey}-q-${nestedIdx}`, tableRegionLabel)
          )}
        </blockquote>
      );

    case 'code':
      return (
        <pre key={blockKey} tabIndex={0}>
          <code data-language={block.language}>{block.code}</code>
        </pre>
      );

    case 'hr':
      return <hr key={blockKey} className="summary-md-hr" />;

    case 'table': {
      const headerCells: ReactNode[] = [];
      for (let colIdx = 0; colIdx < block.headers.length; colIdx += 1) {
        const align = block.alignments[colIdx] ?? undefined;
        headerCells.push(
          <th
            key={`${blockKey}-th-${colIdx}`}
            scope="col"
            style={align ? { textAlign: align } : undefined}
          >
            {renderInlineMarkdown(block.headers[colIdx], `${blockKey}-th-${colIdx}`)}
          </th>
        );
      }

      const bodyRows: ReactNode[] = [];
      for (let rowIdx = 0; rowIdx < block.rows.length; rowIdx += 1) {
        const row = block.rows[rowIdx];
        const rowCells: ReactNode[] = [];
        for (let colIdx = 0; colIdx < row.length; colIdx += 1) {
          const align = block.alignments[colIdx] ?? undefined;
          rowCells.push(
            <td
              key={`${blockKey}-td-${rowIdx}-${colIdx}`}
              style={align ? { textAlign: align } : undefined}
            >
              {renderInlineMarkdown(row[colIdx], `${blockKey}-td-${rowIdx}-${colIdx}`)}
            </td>
          );
        }
        bodyRows.push(<tr key={`${blockKey}-tr-${rowIdx}`}>{rowCells}</tr>);
      }

      return (
        <div
          key={blockKey}
          className="summary-md-table-wrapper"
          tabIndex={0}
          role="region"
          aria-label={tableRegionLabel}
        >
          <table>
            <thead>
              <tr>{headerCells}</tr>
            </thead>
            <tbody>{bodyRows}</tbody>
          </table>
        </div>
      );
    }
  }
}

export interface SummaryMarkdownContentProps {
  markdown: string;
  tableRegionLabel?: string;
}

/**
 * Zero-dependency, CSP-safe Markdown renderer for transcript summaries.
 * Supports headings, paragraphs, bold/italic/strikethrough, nested ordered/unordered lists,
 * blockquotes, inline & fenced code, horizontal rules, safe links, and simple GFM tables.
 */
export const SummaryMarkdownContent = memo(function SummaryMarkdownContent({
  markdown,
  tableRegionLabel = 'Summary table',
}: SummaryMarkdownContentProps): JSX.Element {
  const blocks = useMemo(() => parseSummaryMarkdownBlocks(markdown), [markdown]);
  const renderedBlocks: ReactNode[] = [];
  for (let i = 0; i < blocks.length; i += 1) {
    renderedBlocks.push(renderMarkdownBlock(blocks[i], `summary-md-${i}`, tableRegionLabel));
  }

  return <div className="markdown-content summary-markdown-content">{renderedBlocks}</div>;
});
