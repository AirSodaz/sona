import {
  AlertTriangle,
  ChevronDown,
  GitCommitHorizontal,
  Sparkles,
  Wrench,
  Zap,
} from 'lucide-react';
import { type JSX, type ReactNode, useState } from 'react';
import { useTranslation } from 'react-i18next';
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

interface ParsedMarkdownLink {
  label: string;
  href: string;
  endIndex: number;
}

/**
 * Parses a Markdown inline link `[label](url)` or `[label](url "title")` starting at `startIndex`,
 * preserving balanced parentheses inside the URL (e.g. Wikipedia links).
 */
function parseInlineLinkAt(text: string, startIndex: number): ParsedMarkdownLink | null {
  if (text[startIndex] !== '[') {
    return null;
  }
  const labelEnd = text.indexOf(']', startIndex + 1);
  if (labelEnd <= startIndex + 1 || text[labelEnd + 1] !== '(') {
    return null;
  }
  const label = text.slice(startIndex + 1, labelEnd);
  let i = labelEnd + 2;
  while (i < text.length && (text[i] === ' ' || text[i] === '\t')) {
    i += 1;
  }
  const urlStart = i;
  let parenDepth = 0;
  while (i < text.length) {
    const ch = text[i];
    if (ch === '(') {
      parenDepth += 1;
      i += 1;
      continue;
    }
    if (ch === ')') {
      if (parenDepth === 0) {
        break;
      }
      parenDepth -= 1;
      i += 1;
      continue;
    }
    if (ch === ' ' || ch === '\t' || ch === '\n' || ch === '\r') {
      break;
    }
    i += 1;
  }
  const href = text.slice(urlStart, i);
  if (!href || parenDepth !== 0) {
    return null;
  }
  while (i < text.length && (text[i] === ' ' || text[i] === '\t')) {
    i += 1;
  }
  if (i < text.length && (text[i] === '"' || text[i] === "'")) {
    const quote = text[i];
    i += 1;
    while (i < text.length && text[i] !== quote) {
      if (text[i] === '\\' && i + 1 < text.length) {
        i += 2;
        continue;
      }
      i += 1;
    }
    if (text[i] !== quote) {
      return null;
    }
    i += 1;
    while (i < text.length && (text[i] === ' ' || text[i] === '\t')) {
      i += 1;
    }
  }
  if (text[i] !== ')') {
    return null;
  }
  return { label, href, endIndex: i + 1 };
}

export function renderInlineMarkdown(
  text: string,
  keyPrefix: string,
  internalLink?: { href: string; onOpen: () => void }
): ReactNode[] {
  const nodes: ReactNode[] = [];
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

    if (ch === '[') {
      const link = parseInlineLinkAt(text, i);
      if (link) {
        flushPlain();
        const key = `${keyPrefix}-${tokenIndex}`;
        tokenIndex += 1;
        const onOpen =
          internalLink?.href === link.href
            ? internalLink.onOpen
            : isSafeHttpsUrl(link.href)
              ? () => void openSafeExternalUrl(link.href)
              : null;
        if (onOpen) {
          nodes.push(
            <button key={key} type="button" className="release-notes-link" onClick={onOpen}>
              {link.label}
            </button>
          );
        } else {
          nodes.push(link.label);
        }
        i = link.endIndex;
        continue;
      }
    }

    if (ch === '*' && text[i + 1] === '*') {
      const end = text.indexOf('**', i + 2);
      if (end > i + 2) {
        flushPlain();
        const key = `${keyPrefix}-${tokenIndex}`;
        tokenIndex += 1;
        nodes.push(
          <strong key={key} className="release-notes-strong">
            {text.slice(i + 2, end)}
          </strong>
        );
        i = end + 2;
        continue;
      }
    }

    if (ch === '`') {
      const end = text.indexOf('`', i + 1);
      if (end > i + 1) {
        flushPlain();
        const key = `${keyPrefix}-${tokenIndex}`;
        tokenIndex += 1;
        nodes.push(
          <code key={key} className="release-notes-code">
            {text.slice(i + 1, end)}
          </code>
        );
        i = end + 1;
        continue;
      }
    }

    if (ch === '(' && text[i + 1] === '#') {
      const prGroupMatch = /^\((#\d+(?:\s*[,，]\s*#\d+)*)\)/.exec(text.slice(i));
      if (prGroupMatch) {
        flushPlain();
        const inner = prGroupMatch[1];
        const parts = inner.split(/(\s*[,，]\s*)/);
        const prCount = parts.filter((part) => /^#\d+$/.test(part)).length;
        if (prCount === 1) {
          const prNumber = inner.slice(1);
          const key = `${keyPrefix}-${tokenIndex}`;
          tokenIndex += 1;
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
        } else {
          plainBuffer += '(';
          flushPlain();
          for (const part of parts) {
            if (/^#\d+$/.test(part)) {
              const prNumber = part.slice(1);
              const key = `${keyPrefix}-${tokenIndex}`;
              tokenIndex += 1;
              const prUrl = `${REPO_PR_BASE_URL}${prNumber}`;
              nodes.push(
                <button
                  key={key}
                  type="button"
                  className="release-notes-link release-notes-pr-link"
                  onClick={() => void openSafeExternalUrl(prUrl)}
                >
                  #{prNumber}
                </button>
              );
            } else if (part) {
              plainBuffer += part;
              flushPlain();
            }
          }
          plainBuffer += ')';
          flushPlain();
        }
        i += prGroupMatch[0].length;
        continue;
      }
    }

    plainBuffer += ch;
    i += 1;
  }

  flushPlain();
  return nodes;
}

type ContentBlock =
  | { type: 'list'; items: string[] }
  | { type: 'paragraph'; text: string }
  | { type: 'code'; text: string };

type SectionKind = 'breaking' | 'features' | 'fixes' | 'performance' | 'other' | 'default';

interface MarkdownSection {
  heading: string | null;
  kind: SectionKind;
  itemCount: number;
  blocks: ContentBlock[];
}

function isCanonicalHeading(heading: string, kind: SectionKind): boolean {
  const lower = heading.trim().toLowerCase();
  switch (kind) {
    case 'breaking':
      return /^breaking(?:\s+changes?)?$/.test(lower);
    case 'features':
      return /^features?$/.test(lower);
    case 'fixes':
      return /^(?:bug\s+)?fix(?:es|ed)?$/.test(lower);
    case 'performance':
      return /^perf(?:ormance)?(?:\s+improvements?)?$/.test(lower);
    case 'other':
      return /^other(?:\s+changes)?$/.test(lower);
    default:
      return false;
  }
}

const LEADING_SCOPE_REGEX = /^\*\*([a-zA-Z0-9][a-zA-Z0-9._/,-]{0,31})(?::\*\*|\*\*:)\s+(.+)$/;

export function splitLeadingScope(item: string): { scope: string | null; text: string } {
  const match = LEADING_SCOPE_REGEX.exec(item.trim());
  if (!match) {
    return { scope: null, text: item };
  }
  return {
    scope: match[1].trim(),
    text: match[2],
  };
}

function resolveCanonicalHeadingLabel(
  heading: string,
  kind: SectionKind,
  t: (key: string, options?: Record<string, unknown>) => string
): string | null {
  if (!isCanonicalHeading(heading, kind)) {
    return null;
  }
  switch (kind) {
    case 'breaking':
      return t('settings.update_section_breaking', { defaultValue: heading });
    case 'features':
      return t('settings.update_section_features', { defaultValue: heading });
    case 'fixes':
      return t('settings.update_section_fixes', { defaultValue: heading });
    case 'performance':
      return t('settings.update_section_performance', { defaultValue: heading });
    case 'other':
      return t('settings.update_section_other', { defaultValue: heading });
    default:
      return null;
  }
}

function classifyHeading(heading: string): SectionKind {
  const lower = heading.trim().toLowerCase();
  if (/\bbreaking\b/.test(lower)) return 'breaking';
  if (/\bfeatures?\b/.test(lower)) return 'features';
  if (/\bfix(?:es|ed)?\b/.test(lower)) return 'fixes';
  if (/\bperf(?:ormance)?\b/.test(lower)) return 'performance';
  if (/^other(?:\s+changes)?$/.test(lower)) return 'other';
  return 'default';
}

function renderSectionIcon(kind: SectionKind): JSX.Element | null {
  switch (kind) {
    case 'breaking':
      return <AlertTriangle size={15} strokeWidth={1.75} aria-hidden="true" />;
    case 'features':
      return <Sparkles size={15} strokeWidth={1.75} aria-hidden="true" />;
    case 'fixes':
      return <Wrench size={15} strokeWidth={1.75} aria-hidden="true" />;
    case 'performance':
      return <Zap size={15} strokeWidth={1.75} aria-hidden="true" />;
    case 'other':
      return <GitCommitHorizontal size={15} strokeWidth={1.75} aria-hidden="true" />;
    default:
      return null;
  }
}

function parseMarkdownSections(markdown: string): MarkdownSection[] {
  const sections: MarkdownSection[] = [];
  const lines = markdown.split(/\r?\n/);

  let current: MarkdownSection = {
    heading: null,
    kind: 'default',
    itemCount: 0,
    blocks: [],
  };
  let listItems: string[] = [];
  let paragraphLines: string[] = [];
  let fenceChar: string | null = null;
  let fenceLen = 0;
  let codeLines: string[] = [];

  const flushList = () => {
    if (listItems.length > 0) {
      current.blocks.push({ type: 'list', items: listItems });
      current.itemCount += listItems.length;
      listItems = [];
    }
  };

  const flushParagraph = () => {
    if (paragraphLines.length > 0) {
      current.blocks.push({ type: 'paragraph', text: paragraphLines.join(' ') });
      current.itemCount += 1;
      paragraphLines = [];
    }
  };

  const flushCode = () => {
    if (codeLines.length > 0) {
      current.blocks.push({ type: 'code', text: codeLines.join('\n') });
      current.itemCount += 1;
      codeLines = [];
    }
  };

  const commitCurrent = () => {
    flushList();
    flushParagraph();
    flushCode();
    if (current.heading !== null || current.blocks.length > 0) {
      sections.push(current);
    }
  };

  for (const rawLine of lines) {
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
      flushList();
      flushParagraph();
      fenceChar = fenceMatch[1][0];
      fenceLen = fenceMatch[1].length;
      continue;
    }

    const line = rawLine.trim();
    if (!line) {
      flushList();
      flushParagraph();
      continue;
    }

    const headingMatch = /^#{1,6}\s+(.+)$/.exec(line);
    if (headingMatch) {
      commitCurrent();
      const text = headingMatch[1].trim();
      current = {
        heading: text,
        kind: classifyHeading(text),
        itemCount: 0,
        blocks: [],
      };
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

  commitCurrent();

  return sections;
}

export interface ReleaseNotesContentProps {
  body?: string | null;
  emptyText?: string;
}

/**
 * Zero-dependency, CSP-safe renderer for Sona's changelog Markdown subset.
 * Supports grouped semantic sections, collapsible "Other Changes" when primary
 * sections exist, bullet lists, bold text, inline code, safe https:// links,
 * and auto-linked (#PR) pills without using dangerouslySetInnerHTML.
 */
export function ReleaseNotesContent({
  body,
  emptyText = 'No release notes are available for this version.',
}: ReleaseNotesContentProps): JSX.Element {
  const { t } = useTranslation();
  const [expandedOtherKeys, setExpandedOtherKeys] = useState<Record<string, boolean>>({});

  const clean = sanitizeReleaseNotes(body);
  if (!clean) {
    return <p className="release-notes-empty">{emptyText}</p>;
  }

  const sections = parseMarkdownSections(clean);
  if (sections.length === 0) {
    return <p className="release-notes-empty">{emptyText}</p>;
  }

  const hasPrimarySection = sections.some(
    (section) => section.kind !== 'other' && section.kind !== 'default'
  );

  const toggleOtherSection = (sectionKey: string) => {
    setExpandedOtherKeys((prev) => ({
      ...prev,
      [sectionKey]: !prev[sectionKey],
    }));
  };

  return (
    <div className="release-notes-content">
      {sections.map((section, sectionIndex) => {
        const sectionKey = `section-${sectionIndex}`;
        const isCollapsibleOther =
          section.kind === 'other' && hasPrimarySection && section.blocks.length > 0;
        const isExpanded = !isCollapsibleOther || Boolean(expandedOtherKeys[sectionKey]);
        const icon = renderSectionIcon(section.kind);

        const blocksContent = isExpanded
          ? section.blocks.map((block, blockIndex) => {
              const blockKey = `${sectionKey}-block-${blockIndex}`;
              if (block.type === 'list') {
                return (
                  <ul key={blockKey} className="release-notes-list">
                    {block.items.map((item, itemIndex) => {
                      const itemKey = `${blockKey}-item-${itemIndex}`;
                      const { scope, text } = splitLeadingScope(item);
                      return (
                        <li key={itemKey} className="release-notes-list-item">
                          <span
                            className={`release-notes-bullet is-${section.kind}`}
                            aria-hidden="true"
                          />
                          <span className="release-notes-list-item-content">
                            {scope ? (
                              <span className="release-notes-scope-badge">{scope}</span>
                            ) : null}
                            {renderInlineMarkdown(text, itemKey)}
                          </span>
                        </li>
                      );
                    })}
                  </ul>
                );
              }
              if (block.type === 'code') {
                return (
                  <pre key={blockKey} className="release-notes-code-block">
                    <code>{block.text}</code>
                  </pre>
                );
              }
              return (
                <p key={blockKey} className="release-notes-paragraph">
                  {renderInlineMarkdown(block.text, blockKey)}
                </p>
              );
            })
          : null;

        const canonicalLabel = section.heading
          ? resolveCanonicalHeadingLabel(section.heading, section.kind, t)
          : null;

        return (
          <section
            key={sectionKey}
            className={`release-notes-section release-notes-section-${section.kind}${
              isCollapsibleOther && !isExpanded ? ' is-collapsed' : ''
            }`}
          >
            {section.heading ? (
              isCollapsibleOther ? (
                <h4 className="release-notes-heading-wrapper">
                  <button
                    type="button"
                    className="release-notes-section-toggle"
                    onClick={() => toggleOtherSection(sectionKey)}
                    aria-expanded={isExpanded}
                  >
                    <span className="release-notes-heading-row">
                      {icon ? (
                        <span className={`release-notes-section-icon is-${section.kind}`}>
                          {icon}
                        </span>
                      ) : null}
                      <span className="release-notes-heading">
                        {canonicalLabel !== null
                          ? t('settings.update_other_changes_toggle', {
                              count: section.itemCount,
                              defaultValue: `${canonicalLabel} (${section.itemCount})`,
                            })
                          : `${section.heading} (${section.itemCount})`}
                      </span>
                    </span>
                    <ChevronDown
                      size={14}
                      className={`release-notes-toggle-chevron${isExpanded ? ' is-expanded' : ''}`}
                      aria-hidden="true"
                    />
                  </button>
                </h4>
              ) : (
                <div className="release-notes-heading-bar">
                  <div className="release-notes-heading-row">
                    {icon ? (
                      <span className={`release-notes-section-icon is-${section.kind}`}>
                        {icon}
                      </span>
                    ) : null}
                    <h4 className="release-notes-heading">
                      {canonicalLabel ??
                        renderInlineMarkdown(section.heading, `${sectionKey}-heading`)}
                    </h4>
                  </div>
                  {section.itemCount > 0 ? (
                    <span className="release-notes-section-count" aria-hidden="true">
                      {section.itemCount}
                    </span>
                  ) : null}
                </div>
              )
            ) : null}
            {blocksContent}
          </section>
        );
      })}
    </div>
  );
}
