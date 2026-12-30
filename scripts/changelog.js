#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const defaultRepoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const DEFAULT_MAX_NOTES_LENGTH = 8192;
const DEFAULT_RAW_FALLBACK_LIMIT = 20;

const RECORD_SEP = '\x1e';
const FIELD_SEP = '\x1f';

const USER_FACING_TYPE_TO_SECTION = new Map([
  ['feat', 'Features'],
  ['fix', 'Fixes'],
  ['perf', 'Performance'],
]);

const SECTION_ORDER = ['Breaking Changes', 'Features', 'Fixes', 'Performance'];

/**
 * Normalizes a version string (strips optional leading "v" and whitespace).
 */
export function normalizeVersion(version) {
  return String(version ?? '').trim().replace(/^[vV]/u, '');
}

/**
 * Parses a Conventional Commit subject and optional body.
 * Returns null if the subject does not follow Conventional Commit syntax.
 */
export function parseConventionalCommit(subject, body = '') {
  const cleanSubject = String(subject ?? '').trim();
  const cleanBody = String(body ?? '');
  if (!cleanSubject) {
    return null;
  }

  const match = /^([a-zA-Z]+)(?:\(([^)]+)\))?(!)?:\s+(.+)$/u.exec(cleanSubject);
  if (!match) {
    return null;
  }

  const type = match[1].toLowerCase();
  const scope = match[2] ? match[2].trim() : null;
  const bang = Boolean(match[3]);
  const description = match[4].trim();
  const breakingNote = extractBreakingChangeFooter(cleanBody);
  const breaking = bang || Boolean(breakingNote);

  if (!description) {
    return null;
  }

  return {
    type,
    scope: scope || null,
    description,
    breaking,
    breakingNote,
  };
}

function extractBreakingChangeFooter(body) {
  const lines = String(body ?? '').split(/\r?\n/u);
  for (let i = 0; i < lines.length; i += 1) {
    const match = /^BREAKING[ -]CHANGE:\s*(.*)$/u.exec(lines[i]);
    if (!match) {
      continue;
    }
    const collected = [];
    if (match[1].trim()) {
      collected.push(match[1].trim());
    }
    for (let j = i + 1; j < lines.length; j += 1) {
      const next = lines[j];
      if (!next.trim()) {
        break;
      }
      if (/^[A-Za-z][A-Za-z0-9-]*:\s+/u.test(next)) {
        break;
      }
      collected.push(next.trim());
    }
    const joined = collected.join(' ').trim();
    return joined.length > 0 ? joined : null;
  }
  return null;
}

function formatEntryBullet(entry) {
  const text = entry.breakingNote || entry.description;
  const prSuffixMatch = /\s+\(#(\d+)\)$/u.exec(entry.description);
  const hasPrInText = /\(#\d+\)$/u.test(text);
  const finalText = !hasPrInText && prSuffixMatch ? `${text} (#${prSuffixMatch[1]})` : text;
  if (entry.scope) {
    return `- **${entry.scope}:** ${finalText}`;
  }
  return `- ${finalText}`;
}

/**
 * Filters Conventional Commits into user-facing changelog sections.
 * Non-user-facing types (chore, ci, test, docs, style, refactor, build, revert)
 * are ignored unless marked breaking.
 */
export function filterAndGroupCommits(commits, options = {}) {
  const { fallbackRaw = false, rawLimit = DEFAULT_RAW_FALLBACK_LIMIT } = options;
  const groups = {
    'Breaking Changes': [],
    Features: [],
    Fixes: [],
    Performance: [],
  };
  const seen = new Set();

  for (const commit of commits) {
    const subject = typeof commit === 'string' ? commit : commit?.subject;
    const body = typeof commit === 'string' ? '' : (commit?.body ?? '');
    const parsed = parseConventionalCommit(subject, body);
    if (!parsed) {
      continue;
    }

    let section = null;
    if (parsed.breaking) {
      section = 'Breaking Changes';
    } else if (USER_FACING_TYPE_TO_SECTION.has(parsed.type)) {
      section = USER_FACING_TYPE_TO_SECTION.get(parsed.type);
    }

    if (!section) {
      continue;
    }

    const bullet = formatEntryBullet(parsed);
    const dedupeKey = `${section}::${bullet.toLowerCase()}`;
    if (seen.has(dedupeKey)) {
      continue;
    }
    seen.add(dedupeKey);
    groups[section].push(bullet);
  }

  const hasUserFacing = SECTION_ORDER.some((section) => groups[section].length > 0);
  if (!hasUserFacing && fallbackRaw) {
    const rawBullets = [];
    for (const commit of commits) {
      const subject = String(typeof commit === 'string' ? commit : (commit?.subject ?? '')).trim();
      if (!subject) {
        continue;
      }
      rawBullets.push(`- ${subject}`);
      if (rawBullets.length >= rawLimit) {
        break;
      }
    }
    if (rawBullets.length > 0) {
      return {
        groups,
        rawBullets,
      };
    }
  }

  return {
    groups,
    rawBullets: [],
  };
}

function normalizeSectionHeading(heading) {
  const lower = String(heading ?? '').trim().toLowerCase();
  if (/^breaking(?:\s+changes?)?$/u.test(lower)) return 'Breaking Changes';
  if (/^features?$/u.test(lower)) return 'Features';
  if (/^(?:bug\s+)?fix(?:es|ed)?$/u.test(lower)) return 'Fixes';
  if (/^perf(?:ormance)?(?:\s+improvements?)?$/u.test(lower)) return 'Performance';
  return null;
}

function findActiveTopHeading(changelogContent) {
  const lines = String(changelogContent ?? '').split(/\r?\n/u);
  const tracker = createFenceTracker();
  for (let i = 0; i < lines.length; i += 1) {
    if (tracker.consume(lines[i])) {
      continue;
    }
    if (UNRELEASED_HEADING_PATTERN.test(lines[i])) {
      return { kind: 'unreleased', version: null, lineIndex: i };
    }
    const match = VERSION_HEADING_PATTERN.exec(lines[i]);
    if (match) {
      return { kind: 'version', version: normalizeVersion(match[1]), lineIndex: i };
    }
  }
  return null;
}

function parseChangelogBulletsBySection(changelogContent, options = {}) {
  const { activeVersionOnly = false } = options;
  const entries = [];
  if (typeof changelogContent !== 'string' || !changelogContent.trim()) {
    return entries;
  }
  const lines = changelogContent.split(/\r?\n/u);
  const tracker = createFenceTracker();
  let currentSection = null;
  let seenReleaseHeading = false;
  for (const rawLine of lines) {
    if (tracker.consume(rawLine)) {
      continue;
    }
    // Allow up to 3 leading spaces per CommonMark; ignore 4-space indented lines.
    const h2Match = /^[ ]{0,3}##\s+/u.test(rawLine);
    if (h2Match) {
      const isReleaseHeading =
        VERSION_HEADING_PATTERN.test(rawLine) || UNRELEASED_HEADING_PATTERN.test(rawLine);
      if (activeVersionOnly && seenReleaseHeading) {
        break;
      }
      if (isReleaseHeading) {
        seenReleaseHeading = true;
      }
      currentSection = null;
      continue;
    }
    const h3Match = /^[ ]{0,3}###\s+(.+)$/u.exec(rawLine);
    if (h3Match) {
      currentSection = activeVersionOnly && !seenReleaseHeading
        ? null
        : normalizeSectionHeading(h3Match[1]);
      continue;
    }
    if (!currentSection) {
      continue;
    }
    // Only match top-level bullets (ignore indented nested sub-bullets).
    const bulletMatch = /^[-*+]\s+(.+)$/u.exec(rawLine);
    if (bulletMatch) {
      entries.push({
        section: currentSection,
        bullet: `- ${bulletMatch[1].trim()}`,
      });
    }
  }
  return entries;
}

function extractPrNumbersFromText(text) {
  const numbers = new Set();
  const trailingMatch =
    /\s+\((?:\[#\d+\]\([^)]+\)|#\d+)(?:\s*[,，]\s*(?:\[#\d+\]\([^)]+\)|#\d+))*\)[.,;:!?。；！？，：]*\s*$/u.exec(
      String(text ?? ''),
    );
  if (!trailingMatch) {
    return numbers;
  }
  for (const numMatch of trailingMatch[0].matchAll(/\[#(\d+)\]\([^)]+\)|#(\d+)/gu)) {
    numbers.add(numMatch[1] ?? numMatch[2]);
  }
  return numbers;
}

/**
 * Extracts user-facing bullet entries added in the active (top) version section of `toChangelog`
 * compared to `fromChangelog`, preserving multiple entries that share the same PR `#NNN` tag.
 */
export function extractAddedChangelogEntries(fromChangelog, toChangelog) {
  const fromTop = findActiveTopHeading(fromChangelog);
  const toTop = findActiveTopHeading(toChangelog);
  const openedNewSection =
    (fromTop?.kind === 'version' && toTop?.kind === 'unreleased') ||
    (fromTop?.kind === 'version' && toTop?.kind === 'version' && fromTop.version !== toTop.version);
  const existing = openedNewSection
    ? new Set()
    : new Set(
        parseChangelogBulletsBySection(fromChangelog, { activeVersionOnly: true }).map(
          (entry) => `${entry.section}::${entry.bullet.toLowerCase()}`,
        ),
      );
  const added = [];
  const seen = new Set();
  for (const entry of parseChangelogBulletsBySection(toChangelog, { activeVersionOnly: true })) {
    const key = `${entry.section}::${entry.bullet.toLowerCase()}`;
    if (existing.has(key) || seen.has(key)) {
      continue;
    }
    seen.add(key);
    added.push(entry);
  }
  return added;
}

/**
 * Builds changelog groups for a commit range, preferring curated CHANGELOG.md entries added
 * between `fromRef` and `toRef` (preserving multiple entries per PR) and falling back to
 * Conventional Commit subjects for PRs/commits without CHANGELOG.md additions.
 */
export function buildRangeChangelogGroups(fromChangelog, toChangelog, commits, options = {}) {
  const { fallbackRaw = false, rawLimit = DEFAULT_RAW_FALLBACK_LIMIT } = options;
  if (typeof fromChangelog !== 'string' || typeof toChangelog !== 'string') {
    return filterAndGroupCommits(commits, { fallbackRaw, rawLimit });
  }

  const groups = {
    'Breaking Changes': [],
    Features: [],
    Fixes: [],
    Performance: [],
  };
  const seen = new Set();
  const coveredPrs = new Set();

  for (const { section, bullet } of extractAddedChangelogEntries(fromChangelog, toChangelog)) {
    const key = `${section}::${bullet.toLowerCase()}`;
    if (seen.has(key)) {
      continue;
    }
    seen.add(key);
    groups[section].push(bullet);
    for (const pr of extractPrNumbersFromText(bullet)) {
      coveredPrs.add(pr);
    }
  }

  const fromCommits = filterAndGroupCommits(commits, { fallbackRaw: false, rawLimit });
  for (const section of SECTION_ORDER) {
    for (const bullet of fromCommits.groups[section]) {
      const prs = extractPrNumbersFromText(bullet);
      if (prs.size > 0 && [...prs].some((pr) => coveredPrs.has(pr))) {
        continue;
      }
      const key = `${section}::${bullet.toLowerCase()}`;
      if (seen.has(key)) {
        continue;
      }
      seen.add(key);
      groups[section].push(bullet);
    }
  }

  const hasUserFacing = SECTION_ORDER.some((section) => groups[section].length > 0);
  if (!hasUserFacing && fallbackRaw) {
    return filterAndGroupCommits(commits, { fallbackRaw: true, rawLimit });
  }
  return {
    groups,
    rawBullets: [],
  };
}

function readGitFileAtRef(repoRoot, ref, relativePath) {
  const normalizedPath = relativePath.replace(/\\/gu, '/');
  const res = runGit(['show', `${ref}:${normalizedPath}`], repoRoot);
  return res.ok ? res.stdout : null;
}

/**
 * Renders grouped changelog entries as clean Markdown passing markdown-rules.js.
 */
export function renderChangelogSectionMarkdown(grouped, options = {}) {
  const { headingLevel = 3 } = options;
  const prefix = '#'.repeat(headingLevel);
  const blocks = [];

  for (const section of SECTION_ORDER) {
    const items = grouped.groups?.[section] ?? [];
    if (items.length === 0) {
      continue;
    }
    blocks.push(`${prefix} ${section}\n\n${items.join('\n')}`);
  }

  if (blocks.length === 0 && grouped.rawBullets?.length > 0) {
    blocks.push(`${prefix} Other Changes\n\n${grouped.rawBullets.join('\n')}`);
  }

  return blocks.join('\n\n').trim();
}

function escapeRegExp(value) {
  return value.replace(/[.*+?^${}()|[\]\\]/gu, '\\$&');
}

function createFenceTracker() {
  let fenceChar = null;
  let fenceLen = 0;
  return {
    /**
     * Updates fence state for `line` and returns `true` if `line` is inside a fenced
     * code block (including its opening and closing fence lines).
     */
    consume(line) {
      const match = /^[ ]{0,3}(`{3,}|~{3,})(.*)$/u.exec(line);
      if (!fenceChar) {
        if (match && (match[1][0] !== '`' || !match[2].includes('`'))) {
          fenceChar = match[1][0];
          fenceLen = match[1].length;
          return true;
        }
        return false;
      }
      if (
        match &&
        match[1][0] === fenceChar &&
        match[1].length >= fenceLen &&
        /^[ \t]*$/u.test(match[2])
      ) {
        fenceChar = null;
        fenceLen = 0;
      }
      return true;
    },
    activeFence() {
      return fenceChar ? { char: fenceChar, len: fenceLen } : null;
    },
  };
}

function findOpenFence(text) {
  const tracker = createFenceTracker();
  for (const line of text.split(/\r?\n/u)) {
    tracker.consume(line);
  }
  return tracker.activeFence();
}

/**
 * Extracts the Markdown body of a specific version heading from CHANGELOG.md.
 * Matches "## [X.Y.Z]", "## X.Y.Z", "## [vX.Y.Z]", with optional " - YYYY-MM-DD".
 * Returns null if the section is missing or empty.
 */
export function extractVersionSection(changelogContent, version) {
  const cleanVersion = normalizeVersion(version);
  if (!cleanVersion) {
    return null;
  }

  const lines = String(changelogContent ?? '').split(/\r?\n/u);
  const headingPattern = new RegExp(
    `^##\\s+\\[?v?${escapeRegExp(cleanVersion)}\\]?(?:\\s+-\\s+\\d{4}-\\d{2}-\\d{2})?\\s*$`,
    'u',
  );

  let startIndex = -1;
  const openTracker = createFenceTracker();
  for (let i = 0; i < lines.length; i += 1) {
    if (openTracker.consume(lines[i])) {
      continue;
    }
    if (headingPattern.test(lines[i])) {
      startIndex = i + 1;
      break;
    }
  }

  if (startIndex === -1) {
    return null;
  }

  const bodyLines = [];
  const bodyTracker = createFenceTracker();
  for (let i = startIndex; i < lines.length; i += 1) {
    const inFence = bodyTracker.consume(lines[i]);
    if (!inFence && /^##\s+/u.test(lines[i])) {
      break;
    }
    bodyLines.push(lines[i]);
  }

  const trimmed = bodyLines.join('\n').trim();
  return trimmed.length > 0 ? trimmed : null;
}

const VERSION_HEADING_PATTERN = /^##\s+\[?v?(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)\]?(?:\s+-\s+\d{4}-\d{2}-\d{2})?\s*$/u;
const UNRELEASED_HEADING_PATTERN = /^##\s+\[?Unreleased\]?\s*$/iu;

/**
 * Finds the first semantic version heading (outside fenced code blocks) in CHANGELOG.md.
 * Returns null if none is found.
 */
export function findFirstVersionHeading(changelogContent) {
  const lines = String(changelogContent ?? '').split(/\r?\n/u);
  const tracker = createFenceTracker();
  for (let i = 0; i < lines.length; i += 1) {
    if (tracker.consume(lines[i])) {
      continue;
    }
    const match = VERSION_HEADING_PATTERN.exec(lines[i]);
    if (match) {
      return {
        lineIndex: i,
        version: normalizeVersion(match[1]),
        rawLine: lines[i],
      };
    }
  }
  return null;
}

function findHeadingOutsideFence(lines, pattern) {
  const tracker = createFenceTracker();
  for (let i = 0; i < lines.length; i += 1) {
    if (!tracker.consume(lines[i]) && pattern.test(lines[i])) {
      return i;
    }
  }
  return -1;
}

function buildVersionHeadingPattern(version) {
  return new RegExp(
    `^##\\s+\\[?v?${escapeRegExp(normalizeVersion(version))}\\]?(?:\\s+-\\s+\\d{4}-\\d{2}-\\d{2})?\\s*$`,
    'u',
  );
}

/**
 * Prepares CHANGELOG.md for a new target development version:
 * - Preserves an existing "## [targetVersion]" heading if already present.
 * - Otherwise renames an unreleased heading (explicit `renameFrom`, or legacy "## [Unreleased]")
 *   to "## [targetVersion]", preserving its entries.
 * - Otherwise inserts an empty "## [targetVersion]" section above the first version heading.
 */
export function prepareVersionSection(changelogContent, targetVersion, options = {}) {
  const { renameFrom = null } = options;
  const cleanTarget = normalizeVersion(targetVersion);
  if (!cleanTarget) {
    throw new Error('A semantic version is required to update CHANGELOG.md');
  }

  const base = String(changelogContent ?? '').trim().length > 0
    ? String(changelogContent)
    : DEFAULT_CHANGELOG_HEADER;
  const lines = base.split(/\r?\n/u);

  const targetIdx = findHeadingOutsideFence(lines, buildVersionHeadingPattern(cleanTarget));
  if (targetIdx !== -1) {
    return {
      content: base,
      updated: false,
      reason: 'exists',
    };
  }

  if (renameFrom) {
    const cleanFrom = normalizeVersion(renameFrom);
    if (cleanFrom) {
      const fromIdx = findHeadingOutsideFence(lines, buildVersionHeadingPattern(cleanFrom));
      if (fromIdx !== -1) {
        lines[fromIdx] = `## [${cleanTarget}]`;
        return {
          content: `${lines.join('\n').replace(/\n{3,}/gu, '\n\n').trimEnd()}\n`,
          updated: true,
          reason: 'renamed',
          renamedFrom: cleanFrom,
        };
      }
    }
  }

  const unreleasedIdx = findHeadingOutsideFence(lines, UNRELEASED_HEADING_PATTERN);
  if (unreleasedIdx !== -1) {
    lines[unreleasedIdx] = `## [${cleanTarget}]`;
    return {
      content: `${lines.join('\n').replace(/\n{3,}/gu, '\n\n').trimEnd()}\n`,
      updated: true,
      reason: 'renamed',
      renamedFrom: 'Unreleased',
    };
  }

  const inserted = upsertVersionSection(base, cleanTarget, '');
  return {
    content: inserted.content,
    updated: inserted.updated,
    reason: inserted.reason,
  };
}

const DEFAULT_CHANGELOG_HEADER = `# Changelog

User-facing changes for Sona. Track upcoming changes under the top \`## [<X.Y.Z>]\` section matching the repository version (no manual dates). Before tagging a release, run \`pnpm run changelog:draft -- --version <X.Y.Z>\` to review commits from git history; release dates are published in release manifests by CI.
`;

/**
 * Inserts or updates a date-free "## [X.Y.Z]" section in CHANGELOG.md.
 * Places new sections above the first version heading (or below legacy "## [Unreleased]" if present).
 * Preserves an existing curated section unless force is true.
 */
export function upsertVersionSection(changelogContent, version, sectionMarkdown, options = {}) {
  const { force = false } = options;
  const cleanVersion = normalizeVersion(version);
  if (!cleanVersion) {
    throw new Error('A semantic version is required to update CHANGELOG.md');
  }

  const base = String(changelogContent ?? '').trim().length > 0
    ? String(changelogContent)
    : DEFAULT_CHANGELOG_HEADER;

  const existing = extractVersionSection(base, cleanVersion);
  if (existing !== null && !force) {
    return {
      content: base,
      updated: false,
      reason: 'exists',
    };
  }

  const normalizedSectionBody = String(sectionMarkdown ?? '').trim();
  const blockBody = normalizedSectionBody.length > 0 ? `\n\n${normalizedSectionBody}\n` : '\n';
  const renderedBlock = `## [${cleanVersion}]${blockBody}`;

  const headingPattern = new RegExp(
    `^##\\s+\\[?v?${escapeRegExp(cleanVersion)}\\]?(?:\\s+-\\s+\\d{4}-\\d{2}-\\d{2})?\\s*$`,
    'mu',
  );

  const lines = base.split(/\r?\n/u);

  // Replace existing section in place when force is enabled.
  let hasHeadingOutsideFence = false;
  {
    const scanTracker = createFenceTracker();
    for (const line of lines) {
      if (!scanTracker.consume(line) && headingPattern.test(line)) {
        hasHeadingOutsideFence = true;
        break;
      }
    }
  }

  if (hasHeadingOutsideFence) {
    const out = [];
    let skipping = false;
    let replaced = false;
    const fenceTracker = createFenceTracker();

    for (const line of lines) {
      const inFence = fenceTracker.consume(line);
      if (!replaced && !inFence && headingPattern.test(line)) {
        out.push(renderedBlock.trimEnd());
        skipping = true;
        replaced = true;
        continue;
      }
      if (skipping) {
        if (!inFence && /^##\s+/u.test(line)) {
          out.push('');
          out.push(line);
          skipping = false;
        }
        continue;
      }
      out.push(line);
    }

    return {
      content: `${out.join('\n').replace(/\n{3,}/gu, '\n\n').trimEnd()}\n`,
      updated: true,
      reason: 'replaced',
    };
  }

  // Insert directly below "## [Unreleased]" (and any content before the next "## ").
  let unreleasedIdx = -1;
  {
    const unreleasedTracker = createFenceTracker();
    for (let i = 0; i < lines.length; i += 1) {
      if (!unreleasedTracker.consume(lines[i]) && /^##\s+\[?Unreleased\]?\s*$/iu.test(lines[i])) {
        unreleasedIdx = i;
        break;
      }
    }
  }
  if (unreleasedIdx !== -1) {
    let insertIdx = lines.length;
    const bodyTracker = createFenceTracker();
    for (let i = unreleasedIdx + 1; i < lines.length; i += 1) {
      if (!bodyTracker.consume(lines[i]) && /^##\s+/u.test(lines[i])) {
        insertIdx = i;
        break;
      }
    }
    const before = lines.slice(0, insertIdx).join('\n').trimEnd();
    const after = lines.slice(insertIdx).join('\n').trimStart();
    const combined = after.length > 0
      ? `${before}\n\n${renderedBlock}\n${after}`
      : `${before}\n\n${renderedBlock}`;
    return {
      content: `${combined.replace(/\n{3,}/gu, '\n\n').trimEnd()}\n`,
      updated: true,
      reason: 'inserted',
    };
  }

  // Insert after the top-level heading when no Unreleased section is present.
  let firstH2Idx = -1;
  {
    const h2Tracker = createFenceTracker();
    for (let i = 0; i < lines.length; i += 1) {
      if (!h2Tracker.consume(lines[i]) && /^##\s+/u.test(lines[i])) {
        firstH2Idx = i;
        break;
      }
    }
  }
  if (firstH2Idx !== -1) {
    const before = lines.slice(0, firstH2Idx).join('\n').trimEnd();
    const after = lines.slice(firstH2Idx).join('\n').trimStart();
    return {
      content: `${`${before}\n\n${renderedBlock}\n${after}`.replace(/\n{3,}/gu, '\n\n').trimEnd()}\n`,
      updated: true,
      reason: 'inserted',
    };
  }

  return {
    content: `${`${base.trimEnd()}\n\n${renderedBlock}`.replace(/\n{3,}/gu, '\n\n').trimEnd()}\n`,
    updated: true,
    reason: 'appended',
  };
}

const TRUNCATE_SUFFIX = '\n\n...';

function stripTrailingHighSurrogate(text) {
  if (text.length > 0) {
    const lastCode = text.charCodeAt(text.length - 1);
    if (lastCode >= 0xd800 && lastCode <= 0xdbff) {
      return text.slice(0, -1);
    }
  }
  return text;
}

function sliceCleanPrefix(clean, budget) {
  const sliced = stripTrailingHighSurrogate(clean.slice(0, budget));
  const lastNewline = sliced.lastIndexOf('\n');
  if (lastNewline > 0) {
    const trimmed = sliced.slice(0, lastNewline).trimEnd();
    if (trimmed) {
      return trimmed;
    }
  }
  const lastSpace = sliced.lastIndexOf(' ');
  const wordTrimmed = stripTrailingHighSurrogate(
    lastSpace > budget * 0.4 ? sliced.slice(0, lastSpace) : sliced,
  ).trimEnd();
  return wordTrimmed || sliced.trimEnd();
}

/**
 * Truncates Markdown notes at a clean line boundary within maxLength characters,
 * closing any open fenced code block so downstream Markdown sections stay intact.
 */
export function truncateNotes(markdown, maxLength = DEFAULT_MAX_NOTES_LENGTH) {
  const clean = String(markdown ?? '').trim();
  if (!clean || !Number.isFinite(maxLength) || maxLength <= 0 || clean.length <= maxLength) {
    return clean;
  }

  if (maxLength <= TRUNCATE_SUFFIX.length) {
    return stripTrailingHighSurrogate(clean.slice(0, maxLength)).trimEnd();
  }

  let prefix = sliceCleanPrefix(clean, maxLength - TRUNCATE_SUFFIX.length);
  let openFence = findOpenFence(prefix);
  if (!openFence) {
    return `${prefix}${TRUNCATE_SUFFIX}`;
  }

  for (let pass = 0; pass < 2 && openFence; pass += 1) {
    const closingSuffix = `\n${openFence.char.repeat(openFence.len)}${TRUNCATE_SUFFIX}`;
    const fenceBudget = maxLength - closingSuffix.length;
    if (fenceBudget <= 0) {
      return `${prefix}${TRUNCATE_SUFFIX}`;
    }
    prefix = sliceCleanPrefix(clean, fenceBudget);
    openFence = findOpenFence(prefix);
    if (!openFence) {
      return `${prefix}${TRUNCATE_SUFFIX}`;
    }

    const prefixLines = prefix.split(/\r?\n/u);
    const lastLine = prefixLines[prefixLines.length - 1] ?? '';
    const openMatch = /^[ ]{0,3}(`{3,}|~{3,})(.*)$/u.exec(lastLine);
    if (openMatch && openMatch[1][0] === openFence.char && openMatch[1].length === openFence.len) {
      const withoutDanglingFence = prefixLines.slice(0, -1).join('\n').trimEnd();
      if (withoutDanglingFence && !findOpenFence(withoutDanglingFence)) {
        return `${withoutDanglingFence}${TRUNCATE_SUFFIX}`;
      }
    }

    const finalSuffix = `\n${openFence.char.repeat(openFence.len)}${TRUNCATE_SUFFIX}`;
    if (prefix.length + finalSuffix.length <= maxLength) {
      return `${prefix}${finalSuffix}`;
    }
  }

  return `${prefix}${TRUNCATE_SUFFIX}`;
}

function runGit(args, repoRoot) {
  const result = spawnSync('git', args, {
    cwd: repoRoot,
    encoding: 'utf8',
    maxBuffer: 16 * 1024 * 1024,
  });
  if (result.error) {
    return {
      ok: false,
      stdout: '',
      stderr: result.error.message,
    };
  }
  if (result.status !== 0) {
    return {
      ok: false,
      stdout: '',
      stderr: (result.stderr || '').trim(),
    };
  }
  return {
    ok: true,
    stdout: result.stdout ?? '',
    stderr: (result.stderr || '').trim(),
  };
}

export function findPreviousTag(repoRoot, options = {}) {
  const { excludeVersion, toRef = 'HEAD' } = options;
  const excludeTag = excludeVersion ? `v${normalizeVersion(excludeVersion)}` : null;

  const res = runGit(['tag', '--merged', toRef, '--list', 'v*', '--sort=-v:refname'], repoRoot);
  if (!res.ok) {
    throw new Error(`git tag failed for "${toRef}": ${res.stderr || 'unknown error'}`);
  }
  const tags = res.stdout
    .split(/\r?\n/u)
    .map((line) => line.trim())
    .filter(Boolean);

  for (const tag of tags) {
    if (excludeTag && tag === excludeTag) {
      continue;
    }
    return tag;
  }
  return null;
}

export function readCommitsInRange(repoRoot, fromRef, toRef = 'HEAD') {
  const range = fromRef ? `${fromRef}..${toRef}` : toRef;
  const res = runGit(
    ['log', '--no-merges', `--pretty=format:%H${FIELD_SEP}%s${FIELD_SEP}%b${RECORD_SEP}`, range, '--'],
    repoRoot,
  );
  if (!res.ok) {
    throw new Error(`git log failed for range "${range}": ${res.stderr || 'unknown error'}`);
  }

  return res.stdout
    .split(RECORD_SEP)
    .map((record) => record.trim())
    .filter(Boolean)
    .map((record) => {
      const [hash = '', subject = '', body = ''] = record.split(FIELD_SEP);
      return {
        hash: hash.trim(),
        subject: subject.trim(),
        body: body.trim(),
      };
    });
}

function optionValue(args, name) {
  const idx = args.indexOf(name);
  if (idx === -1) {
    return undefined;
  }
  const val = args[idx + 1];
  if (!val || val.startsWith('--')) {
    throw new Error(`${name} requires a value`);
  }
  return val;
}

function parseMaxLength(args) {
  const raw = optionValue(args, '--max-length');
  if (raw === undefined) {
    return DEFAULT_MAX_NOTES_LENGTH;
  }
  const parsed = Number.parseInt(raw, 10);
  if (!Number.isFinite(parsed) || parsed <= TRUNCATE_SUFFIX.length) {
    throw new Error(
      `Invalid --max-length value: "${raw}" (must be greater than ${TRUNCATE_SUFFIX.length})`,
    );
  }
  return parsed;
}

function writeOutput(outputPath, content) {
  if (outputPath) {
    fs.writeFileSync(path.resolve(outputPath), content, 'utf8');
  } else if (content.length > 0) {
    process.stdout.write(`${content}\n`);
  }
}

export function generateDraftMarkdown(repoRoot, options = {}) {
  const { version, fromRef, toRef = 'HEAD', fallbackRaw = false } = options;
  const resolvedFrom = fromRef ?? findPreviousTag(repoRoot, { excludeVersion: version, toRef });
  if (!resolvedFrom) {
    throw new Error(
      `No previous release tag found reachable from "${toRef}". Pass --from <ref> to generate a changelog draft explicitly.`,
    );
  }
  const commits = readCommitsInRange(repoRoot, resolvedFrom, toRef);
  const grouped = filterAndGroupCommits(commits, { fallbackRaw });
  return {
    fromRef: resolvedFrom,
    markdown: renderChangelogSectionMarkdown(grouped),
  };
}

function runCli(argv = process.argv.slice(2)) {
  const [command, ...args] = argv;
  const repoRoot = path.resolve(optionValue(args, '--repo-root') ?? defaultRepoRoot);
  const changelogFile = path.resolve(
    repoRoot,
    optionValue(args, '--file') ?? 'CHANGELOG.md',
  );
  const outputPath = optionValue(args, '--output');
  const maxLength = parseMaxLength(args);

  if (command === 'draft') {
    const version = optionValue(args, '--version');
    if (!version) {
      throw new Error('draft requires --version <X.Y.Z>');
    }
    const fromRef = optionValue(args, '--from');
    const toRef = optionValue(args, '--to') ?? 'HEAD';
    const shouldWrite = args.includes('--write');
    const force = args.includes('--force');

    const { fromRef: resolvedFrom, markdown } = generateDraftMarkdown(repoRoot, {
      version,
      fromRef,
      toRef,
    });

    if (shouldWrite) {
      const existing = fs.existsSync(changelogFile)
        ? fs.readFileSync(changelogFile, 'utf8')
        : DEFAULT_CHANGELOG_HEADER;
      const result = upsertVersionSection(existing, version, markdown, { force });
      if (result.updated) {
        fs.writeFileSync(changelogFile, result.content, 'utf8');
        console.log(
          `Updated ${path.relative(repoRoot, changelogFile)} for v${normalizeVersion(version)} (since ${resolvedFrom}).`,
        );
      } else {
        console.log(
          `Skipped ${path.relative(repoRoot, changelogFile)}: section v${normalizeVersion(version)} already exists (omit --write to review drafted entries, or pass --force to overwrite).`,
        );
      }
      return;
    }

    const header = `## [${normalizeVersion(version)}]`;
    const rendered = markdown ? `${header}\n\n${markdown}` : header;
    writeOutput(outputPath, truncateNotes(rendered, maxLength));
    return;
  }

  if (command === 'extract') {
    const version = optionValue(args, '--version');
    if (!version) {
      throw new Error('extract requires --version <X.Y.Z>');
    }
    const fallbackGit = args.includes('--fallback-git');
    const fromRef = optionValue(args, '--from');
    const toRef = optionValue(args, '--to') ?? 'HEAD';

    let extracted = null;
    if (fs.existsSync(changelogFile)) {
      const content = fs.readFileSync(changelogFile, 'utf8');
      extracted = extractVersionSection(content, version);
    }

    if (extracted === null && fallbackGit) {
      const draft = generateDraftMarkdown(repoRoot, {
        version,
        fromRef,
        toRef,
      });
      extracted = draft.markdown || '';
    }

    if (extracted === null) {
      throw new Error(`No section found for version "${normalizeVersion(version)}" in ${changelogFile}`);
    }

    writeOutput(outputPath, truncateNotes(extracted, maxLength));
    return;
  }

  if (command === 'range') {
    const fromRef = optionValue(args, '--from');
    const toRef = optionValue(args, '--to') ?? 'HEAD';
    const fallbackRaw = args.includes('--fallback-raw');
    if (!fromRef) {
      throw new Error('range requires --from <ref>');
    }
    const commits = readCommitsInRange(repoRoot, fromRef, toRef);
    const relChangelog = path.relative(repoRoot, changelogFile);
    const canReadChangelogDiff =
      relChangelog && !relChangelog.startsWith('..') && !path.isAbsolute(relChangelog);
    const fromChangelog = canReadChangelogDiff
      ? readGitFileAtRef(repoRoot, fromRef, relChangelog)
      : null;
    const toChangelog = canReadChangelogDiff
      ? readGitFileAtRef(repoRoot, toRef, relChangelog)
      : null;
    const grouped = buildRangeChangelogGroups(fromChangelog, toChangelog, commits, {
      fallbackRaw,
    });
    const markdown = renderChangelogSectionMarkdown(grouped);
    writeOutput(outputPath, truncateNotes(markdown, maxLength));
    return;
  }

  throw new Error(
    'Usage: node scripts/changelog.js <draft|extract|range> [options]',
  );
}

const isDirectExecution = process.argv[1]
  && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isDirectExecution) {
  try {
    runCli();
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
