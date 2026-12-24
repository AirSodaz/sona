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

type ContentBlock = { type: 'list'; items: string[] } | { type: 'paragraph'; text: string };

type SectionKind = 'breaking' | 'features' | 'fixes' | 'performance' | 'other' | 'default';

interface MarkdownSection {
  heading: string | null;
  kind: SectionKind;
  itemCount: number;
  blocks: ContentBlock[];
}

function classifyHeading(heading: string): SectionKind {
  const lower = heading.trim().toLowerCase();
  if (lower.includes('breaking')) return 'breaking';
  if (lower.includes('feature')) return 'features';
  if (lower.includes('fix')) return 'fixes';
  if (lower.includes('perf')) return 'performance';
  if (lower.includes('other')) return 'other';
  return 'default';
}

function renderSectionIcon(kind: SectionKind): JSX.Element | null {
  switch (kind) {
    case 'breaking':
      return <AlertTriangle size={13} aria-hidden="true" />;
    case 'features':
      return <Sparkles size={13} aria-hidden="true" />;
    case 'fixes':
      return <Wrench size={13} aria-hidden="true" />;
    case 'performance':
      return <Zap size={13} aria-hidden="true" />;
    case 'other':
      return <GitCommitHorizontal size={13} aria-hidden="true" />;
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

  const commitCurrent = () => {
    flushList();
    flushParagraph();
    if (current.heading !== null || current.blocks.length > 0) {
      sections.push(current);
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
                <p key={blockKey} className="release-notes-paragraph">
                  {renderInlineMarkdown(block.text, blockKey)}
                </p>
              );
            })
          : null;

        return (
          <section
            key={sectionKey}
            className={`release-notes-section release-notes-section-${section.kind}`}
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
                        {t('settings.update_other_changes_toggle', {
                          count: section.itemCount,
                          defaultValue: `${section.heading} (${section.itemCount})`,
                        })}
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
                <div className="release-notes-heading-row">
                  {icon ? (
                    <span className={`release-notes-section-icon is-${section.kind}`}>{icon}</span>
                  ) : null}
                  <h4 className="release-notes-heading">
                    {renderInlineMarkdown(section.heading, `${sectionKey}-heading`)}
                  </h4>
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
