import type { JSX, ReactNode } from 'react';
import { openUrl } from '../services/tauri/platform/opener';
import { logger } from '../utils/logger';
import { sanitizeReleaseNotes } from '../utils/updateMetadataStorage';

const REPO_PR_BASE_URL = 'https://github.com/AirSodaz/sona/pull/';

function isSafeHttpsUrl(rawUrl: string): boolean {
  try {
    const parsed = new URL(rawUrl);
    return parsed.protocol === 'https:';
  } catch {
    return false;
  }
}

async function openSafeExternalUrl(url: string): Promise<void> {
  if (!isSafeHttpsUrl(url)) {
    return;
  }
  try {
    await openUrl(url);
  } catch (error) {
    logger.error('Failed to open release note link:', error);
  }
}

const INLINE_TOKEN_PATTERN = /(\[([^\]]+)\]\(([^)\s]+)\)|\*\*([^*]+)\*\*|`([^`]+)`|\(#(\d+)\))/g;

function renderInlineMarkdown(text: string, keyPrefix: string): ReactNode[] {
  const nodes: ReactNode[] = [];
  let lastIndex = 0;
  let tokenIndex = 0;

  INLINE_TOKEN_PATTERN.lastIndex = 0;
  for (
    let match = INLINE_TOKEN_PATTERN.exec(text);
    match !== null;
    match = INLINE_TOKEN_PATTERN.exec(text)
  ) {
    if (match.index > lastIndex) {
      nodes.push(text.slice(lastIndex, match.index));
    }

    const key = `${keyPrefix}-${tokenIndex}`;
    tokenIndex += 1;

    if (match[2] !== undefined && match[3] !== undefined) {
      const label = match[2];
      const href = match[3];
      if (isSafeHttpsUrl(href)) {
        nodes.push(
          <button
            key={key}
            type="button"
            className="release-notes-link"
            onClick={() => void openSafeExternalUrl(href)}
          >
            {label}
          </button>
        );
      } else {
        nodes.push(label);
      }
    } else if (match[4] !== undefined) {
      nodes.push(
        <strong key={key} className="release-notes-strong">
          {match[4]}
        </strong>
      );
    } else if (match[5] !== undefined) {
      nodes.push(
        <code key={key} className="release-notes-code">
          {match[5]}
        </code>
      );
    } else if (match[6] !== undefined) {
      const prNumber = match[6];
      const prUrl = `${REPO_PR_BASE_URL}${prNumber}`;
      nodes.push(
        <button
          key={key}
          type="button"
          className="release-notes-link release-notes-pr-link"
          onClick={() => void openSafeExternalUrl(prUrl)}
        >
          (#{prNumber})
        </button>
      );
    }

    lastIndex = match.index + match[0].length;
  }

  if (lastIndex < text.length) {
    nodes.push(text.slice(lastIndex));
  }

  return nodes;
}

type MarkdownBlock =
  | { type: 'heading'; text: string }
  | { type: 'list'; items: string[] }
  | { type: 'paragraph'; text: string };

function parseMarkdownBlocks(markdown: string): MarkdownBlock[] {
  const blocks: MarkdownBlock[] = [];
  const lines = markdown.split(/\r?\n/);

  let listItems: string[] = [];
  let paragraphLines: string[] = [];

  const flushList = () => {
    if (listItems.length > 0) {
      blocks.push({ type: 'list', items: listItems });
      listItems = [];
    }
  };

  const flushParagraph = () => {
    if (paragraphLines.length > 0) {
      blocks.push({ type: 'paragraph', text: paragraphLines.join(' ') });
      paragraphLines = [];
    }
  };

  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (!line) {
      flushList();
      flushParagraph();
      continue;
    }

    const headingMatch = /^#{1,6}\s+(.+)$/.exec(line);
    if (headingMatch) {
      flushList();
      flushParagraph();
      blocks.push({ type: 'heading', text: headingMatch[1].trim() });
      continue;
    }

    const bulletMatch = /^[-*+]\s+(.+)$/.exec(line);
    if (bulletMatch) {
      flushParagraph();
      listItems.push(bulletMatch[1].trim());
      continue;
    }

    if (/^---+$/.test(line)) {
      flushList();
      flushParagraph();
      continue;
    }

    flushList();
    paragraphLines.push(line);
  }

  flushList();
  flushParagraph();

  return blocks;
}

export interface ReleaseNotesContentProps {
  body?: string | null;
  emptyText?: string;
}

/**
 * Zero-dependency, CSP-safe renderer for Sona's changelog Markdown subset.
 * Supports headings, bullet lists, bold text, inline code, safe https:// links,
 * and auto-linked (#PR) references without using dangerouslySetInnerHTML.
 */
export function ReleaseNotesContent({
  body,
  emptyText = 'No release notes are available for this version.',
}: ReleaseNotesContentProps): JSX.Element {
  const clean = sanitizeReleaseNotes(body);
  if (!clean) {
    return <p className="release-notes-empty">{emptyText}</p>;
  }

  const blocks = parseMarkdownBlocks(clean);
  if (blocks.length === 0) {
    return <p className="release-notes-empty">{emptyText}</p>;
  }

  return (
    <div className="release-notes-content">
      {blocks.map((block, blockIndex) => {
        const key = `block-${blockIndex}`;
        if (block.type === 'heading') {
          return (
            <h4 key={key} className="release-notes-heading">
              {renderInlineMarkdown(block.text, key)}
            </h4>
          );
        }
        if (block.type === 'list') {
          return (
            <ul key={key} className="release-notes-list">
              {block.items.map((item, itemIndex) => {
                const itemKey = `${key}-item-${itemIndex}`;
                return (
                  <li key={itemKey} className="release-notes-list-item">
                    {renderInlineMarkdown(item, itemKey)}
                  </li>
                );
              })}
            </ul>
          );
        }
        return (
          <p key={key} className="release-notes-paragraph">
            {renderInlineMarkdown(block.text, key)}
          </p>
        );
      })}
    </div>
  );
}
