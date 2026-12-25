import type { AppReleaseChannel } from '../types/build';

const LAST_CHECK_AT_KEY = 'sona_updater_last_check_at';
const LAST_SEEN_VERSION_KEY = 'sona_updater_last_seen_version';
const LAST_SEEN_COMMIT_KEY = 'sona_updater_last_seen_commit';
const PENDING_NOTES_KEY = 'sona_updater_pending_notes';
const WHATS_NEW_DISMISSED_KEY = 'sona_updater_whats_new_dismissed';

const REPO_BASE_URL = 'https://github.com/AirSodaz/sona';
const SHORT_SHA_PATTERN = /^[0-9a-f]{7,40}$/i;
const NIGHTLY_META_COMMENT_PATTERN = /<!--\s*sona-nightly:\s*([^>]+?)\s*-->/gi;
const ANY_HTML_COMMENT_PATTERN = /<!--[\s\S]*?-->/g;
const FULL_CHANGELOG_LINE_PATTERN =
  /^[ \t\r]*\*\*Full Changelog\*\*:[ \t\r]*(https:\/\/github\.com\/[^\s/]+\/[^\s/]+\/compare\/([0-9a-fA-F]{7,40})\.\.\.([0-9a-fA-F]{7,40}))[ \t\r]*$/gm;

export interface CachedReleaseMetadata {
  version: string;
  body: string | null;
  date: string | null;
}

export interface ReleaseNotesMetadata {
  fromSha: string | null;
  toSha: string | null;
  fromBuild: number | null;
  toBuild: number | null;
  compareUrl: string | null;
}

export interface ParsedReleaseNotes {
  cleanBody: string | null;
  meta: ReleaseNotesMetadata;
}

export interface ReleaseCompareInfo {
  url: string;
  isCompareUrl: boolean;
  isSkipped: boolean;
  fromSha: string | null;
  toSha: string | null;
}

function getStorage(): Storage | null {
  try {
    if (typeof window !== 'undefined' && window.localStorage) {
      return window.localStorage;
    }
  } catch {
    // Ignore storage access errors in sandboxed/test contexts.
  }
  return null;
}

export function readLastUpdateCheckAt(): number | null {
  try {
    const raw = getStorage()?.getItem(LAST_CHECK_AT_KEY);
    if (!raw) return null;
    const parsed = Number(raw);
    if (!Number.isFinite(parsed) || parsed <= 0) {
      return null;
    }
    // Reject future timestamps caused by clock skew so auto-checks are not suppressed indefinitely.
    if (parsed > Date.now() + 60_000) {
      return null;
    }
    return parsed;
  } catch {
    return null;
  }
}

export function writeLastUpdateCheckAt(timestamp: number): void {
  try {
    getStorage()?.setItem(LAST_CHECK_AT_KEY, String(timestamp));
  } catch {
    // Ignore storage quota errors.
  }
}

export function readLastSeenAppVersion(): string | null {
  try {
    const raw = getStorage()?.getItem(LAST_SEEN_VERSION_KEY)?.trim();
    return raw ? raw : null;
  } catch {
    return null;
  }
}

export function writeLastSeenAppVersion(version: string): void {
  try {
    getStorage()?.setItem(LAST_SEEN_VERSION_KEY, version.trim());
  } catch {
    // Ignore storage quota errors.
  }
}

export function readLastSeenCommitSha(): string | null {
  try {
    const raw = getStorage()?.getItem(LAST_SEEN_COMMIT_KEY)?.trim();
    return raw ? raw : null;
  } catch {
    return null;
  }
}

export function writeLastSeenCommitSha(commitSha: string): void {
  const trimmed = commitSha.trim();
  if (!trimmed || trimmed === 'unknown') return;
  try {
    getStorage()?.setItem(LAST_SEEN_COMMIT_KEY, trimmed);
  } catch {
    // Ignore storage quota errors.
  }
}

export function readPendingReleaseMetadata(): CachedReleaseMetadata | null {
  try {
    const raw = getStorage()?.getItem(PENDING_NOTES_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<CachedReleaseMetadata>;
    if (typeof parsed?.version !== 'string' || !parsed.version.trim()) {
      return null;
    }
    return {
      version: parsed.version.trim(),
      body: typeof parsed.body === 'string' ? parsed.body : null,
      date: typeof parsed.date === 'string' ? parsed.date : null,
    };
  } catch {
    return null;
  }
}

export function writePendingReleaseMetadata(meta: CachedReleaseMetadata): void {
  try {
    getStorage()?.setItem(PENDING_NOTES_KEY, JSON.stringify(meta));
  } catch {
    // Ignore storage quota errors.
  }
}

export function clearPendingReleaseMetadata(): void {
  try {
    getStorage()?.removeItem(PENDING_NOTES_KEY);
  } catch {
    // Ignore storage errors.
  }
}

export function readWhatsNewDismissedVersion(): string | null {
  try {
    const raw = getStorage()?.getItem(WHATS_NEW_DISMISSED_KEY)?.trim();
    return raw ? raw : null;
  } catch {
    return null;
  }
}

export function writeWhatsNewDismissedVersion(version: string): void {
  try {
    getStorage()?.setItem(WHATS_NEW_DISMISSED_KEY, version.trim());
  } catch {
    // Ignore storage quota errors.
  }
}

const PLACEHOLDER_NOTES_EXACT = new Set([
  'see release page for details',
  'see release page for details.',
]);

function normalizeHexSha(raw?: string | null): string | null {
  if (!raw) return null;
  const trimmed = raw.trim().toLowerCase();
  return SHORT_SHA_PATTERN.test(trimmed) ? trimmed : null;
}

function shortSha(sha: string): string {
  return sha.slice(0, 7);
}

function shaMatches(a: string, b: string): boolean {
  return a === b || a.startsWith(b) || b.startsWith(a);
}

function parsePositiveInt(raw?: string | number | null): number | null {
  if (raw === null || raw === undefined) return null;
  const num = typeof raw === 'number' ? raw : Number.parseInt(String(raw).trim(), 10);
  return Number.isInteger(num) && num > 0 ? num : null;
}

const REPO_COMPARE_PATH_PATTERN =
  /^\/AirSodaz\/sona\/compare\/[0-9a-fA-F]{7,40}\.\.\.[0-9a-fA-F]{7,40}$/;

function isSafeGithubCompareUrl(rawUrl: string): boolean {
  try {
    const parsed = new URL(rawUrl);
    return (
      parsed.protocol === 'https:' &&
      parsed.hostname === 'github.com' &&
      REPO_COMPARE_PATH_PATTERN.test(parsed.pathname) &&
      !parsed.search &&
      !parsed.hash
    );
  } catch {
    return false;
  }
}

function isPlaceholderReleaseNotes(trimmed: string): boolean {
  if (!trimmed) return true;
  const lower = trimmed.toLowerCase();
  if (PLACEHOLDER_NOTES_EXACT.has(lower)) {
    return true;
  }
  if (lower.startsWith('nightly build from commit ')) {
    return true;
  }
  if (lower.startsWith('automated nightly build from commit ')) {
    return true;
  }
  if (lower.startsWith('(first nightly build,')) {
    return true;
  }
  return false;
}

/**
 * Parses embedded nightly metadata comments and trailing Full Changelog compare links,
 * returning both structured metadata and the cleaned Markdown body ready for rendering.
 */
export function parseReleaseNotesMetadata(body?: string | null): ParsedReleaseNotes {
  const emptyMeta: ReleaseNotesMetadata = {
    fromSha: null,
    toSha: null,
    fromBuild: null,
    toBuild: null,
    compareUrl: null,
  };

  if (!body) {
    return { cleanBody: null, meta: emptyMeta };
  }

  const meta: ReleaseNotesMetadata = { ...emptyMeta };

  NIGHTLY_META_COMMENT_PATTERN.lastIndex = 0;
  for (
    let match = NIGHTLY_META_COMMENT_PATTERN.exec(body);
    match !== null;
    match = NIGHTLY_META_COMMENT_PATTERN.exec(body)
  ) {
    const pairs = match[1].split(/\s+/);
    for (const pair of pairs) {
      const eqIdx = pair.indexOf('=');
      if (eqIdx === -1) continue;
      const key = pair.slice(0, eqIdx).trim().toLowerCase();
      const val = pair.slice(eqIdx + 1).trim();
      if (key === 'from') {
        meta.fromSha = meta.fromSha ?? normalizeHexSha(val);
      } else if (key === 'to') {
        meta.toSha = meta.toSha ?? normalizeHexSha(val);
      } else if (key === 'from_build') {
        meta.fromBuild = meta.fromBuild ?? parsePositiveInt(val);
      } else if (key === 'to_build') {
        meta.toBuild = meta.toBuild ?? parsePositiveInt(val);
      }
    }
  }

  FULL_CHANGELOG_LINE_PATTERN.lastIndex = 0;
  for (
    let match = FULL_CHANGELOG_LINE_PATTERN.exec(body);
    match !== null;
    match = FULL_CHANGELOG_LINE_PATTERN.exec(body)
  ) {
    const candidateUrl = match[1];
    if (isSafeGithubCompareUrl(candidateUrl)) {
      meta.compareUrl = meta.compareUrl ?? candidateUrl;
      meta.fromSha = meta.fromSha ?? normalizeHexSha(match[2]);
      meta.toSha = meta.toSha ?? normalizeHexSha(match[3]);
    }
  }

  if (!meta.compareUrl && meta.fromSha && meta.toSha && !shaMatches(meta.fromSha, meta.toSha)) {
    meta.compareUrl = `${REPO_BASE_URL}/compare/${shortSha(meta.fromSha)}...${shortSha(meta.toSha)}`;
  }

  const stripped = body
    .replace(ANY_HTML_COMMENT_PATTERN, '')
    .replace(FULL_CHANGELOG_LINE_PATTERN, '')
    .replace(/\n{3,}/g, '\n\n')
    .trim();

  return {
    cleanBody: isPlaceholderReleaseNotes(stripped) ? null : stripped,
    meta,
  };
}

/**
 * Strips hidden metadata comments, trailing compare lines, empty strings,
 * and hardcoded CI placeholder notes from release metadata.
 */
export function sanitizeReleaseNotes(body?: string | null): string | null {
  return parseReleaseNotesMetadata(body).cleanBody;
}

/**
 * Prepares release notes for local persistence across an app update restart.
 * Preserves embedded metadata comments while still dropping empty or placeholder notes.
 */
export function prepareReleaseNotesForStorage(body?: string | null): string | null {
  if (!body) return null;
  const trimmed = body.trim();
  if (!trimmed) return null;
  return sanitizeReleaseNotes(trimmed) ? trimmed : null;
}

function stripInlineMarkdown(text: string): string {
  return text
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .replace(/\*\*([^*]+)\*\*/g, '$1')
    .replace(/__([^_]+)__/g, '$1')
    .replace(/`([^`]+)`/g, '$1')
    .replace(/\*([^*]+)\*/g, '$1')
    .replace(/\s+/g, ' ')
    .trim();
}

function truncateText(text: string, maxLength: number): string {
  if (text.length <= maxLength) {
    return text;
  }
  const end = Math.max(0, maxLength - 1);
  let sliced = text.slice(0, end);
  // Avoid splitting a UTF-16 surrogate pair at the truncation boundary.
  if (sliced.length > 0) {
    const lastCode = sliced.charCodeAt(sliced.length - 1);
    if (lastCode >= 0xd800 && lastCode <= 0xdbff) {
      sliced = sliced.slice(0, -1);
    }
  }
  return `${sliced.trimEnd()}…`;
}

/**
 * Extracts concise plain-text bullet items from Markdown release notes for compact cards.
 * Prefers user-facing sections over "Other Changes" when both are present.
 */
export function extractReleaseNotesSummaryItems(
  body?: string | null,
  maxItems = 2,
  maxLength = 100
): string[] {
  const clean = sanitizeReleaseNotes(body);
  if (!clean || maxItems <= 0) return [];

  const preferredItems: string[] = [];
  const otherItems: string[] = [];
  let inOtherChanges = false;

  for (const rawLine of clean.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || /^---+$/.test(line)) {
      continue;
    }
    const headingMatch = /^#{1,6}\s+(.+)$/.exec(line);
    if (headingMatch) {
      inOtherChanges = /^other changes$/i.test(headingMatch[1].trim());
      continue;
    }
    const bulletMatch = /^[-*+]\s+(.+)$/.exec(line);
    const plain = stripInlineMarkdown(bulletMatch ? bulletMatch[1] : line);
    if (!plain) {
      continue;
    }
    if (inOtherChanges) {
      otherItems.push(plain);
    } else {
      preferredItems.push(plain);
    }
  }

  const source = preferredItems.length > 0 ? preferredItems : otherItems;
  return source.slice(0, maxItems).map((item) => truncateText(item, maxLength));
}

/**
 * Extracts a concise plain-text preview from Markdown release notes for compact cards.
 */
export function extractReleaseNotesSummary(
  body?: string | null,
  maxItems = 2,
  maxLength = 150
): string | null {
  const items = extractReleaseNotesSummaryItems(body, maxItems, Math.max(maxLength, 150));
  if (items.length === 0) {
    return null;
  }

  const joined = items.join(' · ');
  return truncateText(joined, maxLength);
}

export function formatReleaseDate(date?: string | null, locale?: string): string | null {
  if (!date) return null;
  const parsed = new Date(date);
  if (Number.isNaN(parsed.getTime())) {
    return null;
  }
  try {
    return new Intl.DateTimeFormat(locale || undefined, {
      year: 'numeric',
      month: 'short',
      day: 'numeric',
    }).format(parsed);
  } catch {
    return parsed.toISOString().slice(0, 10);
  }
}

export function formatCheckTimestamp(timestamp: number, locale?: string): string | null {
  if (!Number.isFinite(timestamp) || timestamp <= 0) {
    return null;
  }
  const parsed = new Date(timestamp);
  if (Number.isNaN(parsed.getTime())) {
    return null;
  }
  try {
    return new Intl.DateTimeFormat(locale || undefined, {
      year: 'numeric',
      month: 'short',
      day: 'numeric',
      hour: '2-digit',
      minute: '2-digit',
    }).format(parsed);
  } catch {
    return parsed.toISOString().slice(0, 16).replace('T', ' ');
  }
}

export function formatDownloadBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return '0 B';
  }
  const roundedBytes = Math.round(bytes);
  if (roundedBytes < 1024) {
    return `${roundedBytes} B`;
  }
  const kb = bytes / 1024;
  if (Math.round(kb * 10) / 10 < 1024) {
    return `${kb.toFixed(1)} KB`;
  }
  const mb = kb / 1024;
  if (Math.round(mb * 10) / 10 < 1024) {
    return `${mb.toFixed(1)} MB`;
  }
  return `${(mb / 1024).toFixed(2)} GB`;
}

const STRICT_SEMVER_TAG_PATTERN =
  /^\d+\.\d+(?:\.\d+)?(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/;

export function getReleasePageUrlForVersion(
  version?: string | null,
  channel: AppReleaseChannel = 'stable',
  meta?: ReleaseNotesMetadata | null
): string {
  if (channel === 'nightly') {
    if (meta?.compareUrl && isSafeGithubCompareUrl(meta.compareUrl)) {
      return meta.compareUrl;
    }
    if (meta?.fromSha && meta?.toSha && !shaMatches(meta.fromSha, meta.toSha)) {
      return `${REPO_BASE_URL}/compare/${shortSha(meta.fromSha)}...${shortSha(meta.toSha)}`;
    }
    if (meta?.toSha) {
      return `${REPO_BASE_URL}/commit/${shortSha(meta.toSha)}`;
    }
    return `${REPO_BASE_URL}/releases/tag/nightly`;
  }
  const clean = version?.trim().replace(/^[vV]/, '');
  if (clean && STRICT_SEMVER_TAG_PATTERN.test(clean)) {
    return `${REPO_BASE_URL}/releases/tag/v${clean}`;
  }
  return `${REPO_BASE_URL}/releases/latest`;
}

export function extractNightlyBuildNumber(version?: string | null): string | null {
  if (!version) return null;
  const match = /-nightly\.(\d+)\b/i.exec(version.trim());
  return match ? match[1] : null;
}

/**
 * Resolves the best GitHub release/compare link and detects whether a nightly user
 * skipped multiple builds between their baseline build and the release notes range.
 */
export function resolveReleaseCompareInfo(input: {
  channel: AppReleaseChannel;
  targetVersion?: string | null;
  body?: string | null;
  baselineCommitSha?: string | null;
  baselineBuildNumber?: string | number | null;
}): ReleaseCompareInfo {
  const { meta } = parseReleaseNotesMetadata(input.body);
  const defaultUrl = getReleasePageUrlForVersion(input.targetVersion, input.channel, meta);

  if (input.channel !== 'nightly') {
    return {
      url: defaultUrl,
      isCompareUrl: false,
      isSkipped: false,
      fromSha: null,
      toSha: null,
    };
  }

  const prevSha = normalizeHexSha(input.baselineCommitSha);
  const prevBuild = parsePositiveInt(input.baselineBuildNumber);
  const targetBuild =
    meta.toBuild ?? parsePositiveInt(extractNightlyBuildNumber(input.targetVersion));

  let isSkipped = false;
  if (prevSha && meta.fromSha) {
    // Prefer exact commit ancestry boundary over CI run-number gaps caused by failed builds.
    if (!shaMatches(prevSha, meta.fromSha) && (!meta.toSha || !shaMatches(prevSha, meta.toSha))) {
      isSkipped = true;
    }
  } else if (prevBuild !== null && targetBuild !== null && targetBuild - prevBuild > 1) {
    isSkipped = true;
  }

  if (isSkipped && prevSha && meta.toSha && !shaMatches(prevSha, meta.toSha)) {
    return {
      url: `${REPO_BASE_URL}/compare/${shortSha(prevSha)}...${shortSha(meta.toSha)}`,
      isCompareUrl: true,
      isSkipped: true,
      fromSha: shortSha(prevSha),
      toSha: shortSha(meta.toSha),
    };
  }

  if (meta.compareUrl && isSafeGithubCompareUrl(meta.compareUrl)) {
    return {
      url: meta.compareUrl,
      isCompareUrl: true,
      isSkipped,
      fromSha: meta.fromSha ? shortSha(meta.fromSha) : null,
      toSha: meta.toSha ? shortSha(meta.toSha) : null,
    };
  }

  if (meta.fromSha && meta.toSha && !shaMatches(meta.fromSha, meta.toSha)) {
    return {
      url: `${REPO_BASE_URL}/compare/${shortSha(meta.fromSha)}...${shortSha(meta.toSha)}`,
      isCompareUrl: true,
      isSkipped,
      fromSha: shortSha(meta.fromSha),
      toSha: shortSha(meta.toSha),
    };
  }

  return {
    url: defaultUrl,
    isCompareUrl: false,
    isSkipped,
    fromSha: meta.fromSha ? shortSha(meta.fromSha) : null,
    toSha: meta.toSha ? shortSha(meta.toSha) : null,
  };
}

interface ParsedSemver {
  core: [number, number, number];
  pre: string[];
}

function parseSemver(raw: string): ParsedSemver | null {
  const withoutPrefix = raw.trim().replace(/^[vV]/, '').split('+')[0];
  if (!withoutPrefix) return null;
  const dashIdx = withoutPrefix.indexOf('-');
  const coreRaw = dashIdx === -1 ? withoutPrefix : withoutPrefix.slice(0, dashIdx);
  const preRaw = dashIdx === -1 ? '' : withoutPrefix.slice(dashIdx + 1);
  const parts = coreRaw.split('.');
  if (parts.length < 2 || parts.length > 3) return null;
  if (parts.some((p) => !/^\d+$/.test(p))) return null;
  const nums = parts.map((p) => Number.parseInt(p, 10));
  if (nums.some((n) => Number.isNaN(n) || n < 0)) return null;
  const pre = preRaw ? preRaw.split('.').filter(Boolean) : [];
  return {
    core: [nums[0] ?? 0, nums[1] ?? 0, nums[2] ?? 0],
    pre,
  };
}

function compareCoreTuples(a: [number, number, number], b: [number, number, number]): number {
  for (let i = 0; i < 3; i += 1) {
    if (a[i] !== b[i]) {
      return a[i] < b[i] ? -1 : 1;
    }
  }
  return 0;
}

function comparePrerelease(a: string[], b: string[]): number {
  if (a.length === 0 && b.length === 0) return 0;
  if (a.length === 0) return 1;
  if (b.length === 0) return -1;
  const len = Math.max(a.length, b.length);
  for (let i = 0; i < len; i += 1) {
    if (i >= a.length) return -1;
    if (i >= b.length) return 1;
    const ai = a[i];
    const bi = b[i];
    if (ai === bi) continue;
    const aNum = /^\d+$/.test(ai);
    const bNum = /^\d+$/.test(bi);
    if (aNum && bNum) {
      const diff = Number.parseInt(ai, 10) - Number.parseInt(bi, 10);
      return diff < 0 ? -1 : 1;
    }
    if (aNum !== bNum) {
      return aNum ? -1 : 1;
    }
    return ai < bi ? -1 : 1;
  }
  return 0;
}

/**
 * Returns true if `target` represents an upgrade over `baseline` for the given channel.
 * Matches Rust's `core/src/runtime/app_update.rs` `compare_versions` semantics:
 * - stable: newer core semver, or prerelease -> stable of the same core.
 * - nightly: newer full semver (including `-nightly.N`), or stable -> prerelease of the same core.
 */
export function isVersionUpgrade(
  baseline: string,
  target: string,
  channel: AppReleaseChannel = 'stable'
): boolean {
  const a = baseline.trim();
  const b = target.trim();
  if (!a || !b || a === b) return false;
  const va = parseSemver(a);
  const vb = parseSemver(b);
  if (!va || !vb) {
    return false;
  }

  const coreCmp = compareCoreTuples(vb.core, va.core);
  if (channel === 'nightly') {
    if (coreCmp === 0 && va.pre.length === 0 && vb.pre.length > 0) {
      return true;
    }
    if (coreCmp !== 0) {
      return coreCmp > 0;
    }
    return comparePrerelease(vb.pre, va.pre) > 0;
  }

  // stable channel: never treat a prerelease as an upgrade over a stable version.
  if (va.pre.length === 0 && vb.pre.length > 0) {
    return false;
  }
  if (coreCmp !== 0) {
    return coreCmp > 0;
  }
  return comparePrerelease(vb.pre, va.pre) > 0;
}
