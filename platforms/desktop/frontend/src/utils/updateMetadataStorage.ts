import type { AppReleaseChannel } from '../types/build';

const LAST_CHECK_AT_KEY = 'sona_updater_last_check_at';
const LAST_SEEN_VERSION_KEY = 'sona_updater_last_seen_version';
const PENDING_NOTES_KEY = 'sona_updater_pending_notes';
const WHATS_NEW_DISMISSED_KEY = 'sona_updater_whats_new_dismissed';

export interface CachedReleaseMetadata {
  version: string;
  body: string | null;
  date: string | null;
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
  const raw = getStorage()?.getItem(LAST_CHECK_AT_KEY);
  if (!raw) return null;
  const parsed = Number(raw);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : null;
}

export function writeLastUpdateCheckAt(timestamp: number): void {
  try {
    getStorage()?.setItem(LAST_CHECK_AT_KEY, String(timestamp));
  } catch {
    // Ignore storage quota errors.
  }
}

export function readLastSeenAppVersion(): string | null {
  const raw = getStorage()?.getItem(LAST_SEEN_VERSION_KEY)?.trim();
  return raw ? raw : null;
}

export function writeLastSeenAppVersion(version: string): void {
  try {
    getStorage()?.setItem(LAST_SEEN_VERSION_KEY, version.trim());
  } catch {
    // Ignore storage quota errors.
  }
}

export function readPendingReleaseMetadata(): CachedReleaseMetadata | null {
  const raw = getStorage()?.getItem(PENDING_NOTES_KEY);
  if (!raw) return null;
  try {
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
  const raw = getStorage()?.getItem(WHATS_NEW_DISMISSED_KEY)?.trim();
  return raw ? raw : null;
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

/**
 * Strips empty strings and hardcoded CI placeholder notes from release metadata.
 */
export function sanitizeReleaseNotes(body?: string | null): string | null {
  if (!body) return null;
  const trimmed = body.trim();
  if (!trimmed) return null;
  const lower = trimmed.toLowerCase();
  if (PLACEHOLDER_NOTES_EXACT.has(lower)) {
    return null;
  }
  if (lower.startsWith('nightly build from commit ')) {
    return null;
  }
  if (lower.startsWith('(first nightly build,')) {
    return null;
  }
  return trimmed;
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

/**
 * Extracts a concise plain-text preview from Markdown release notes for compact cards.
 */
export function extractReleaseNotesSummary(
  body?: string | null,
  maxItems = 2,
  maxLength = 150
): string | null {
  const clean = sanitizeReleaseNotes(body);
  if (!clean) return null;

  const items: string[] = [];
  for (const rawLine of clean.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || /^#{1,6}\s+/.test(line) || /^---+$/.test(line)) {
      continue;
    }
    const bulletMatch = /^[-*+]\s+(.+)$/.exec(line);
    const plain = stripInlineMarkdown(bulletMatch ? bulletMatch[1] : line);
    if (!plain) {
      continue;
    }
    items.push(plain);
    if (items.length >= maxItems) {
      break;
    }
  }

  if (items.length === 0) {
    return null;
  }

  const joined = items.join(' · ');
  if (joined.length <= maxLength) {
    return joined;
  }
  return `${joined.slice(0, Math.max(0, maxLength - 1)).trimEnd()}…`;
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
  if (bytes < 1024) {
    return `${Math.round(bytes)} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function getReleasePageUrlForVersion(
  version?: string | null,
  channel: AppReleaseChannel = 'stable'
): string {
  if (channel === 'nightly') {
    return 'https://github.com/AirSodaz/sona/releases/tag/nightly';
  }
  const clean = version?.trim().replace(/^[vV]/, '');
  if (clean) {
    return `https://github.com/AirSodaz/sona/releases/tag/v${clean}`;
  }
  return 'https://github.com/AirSodaz/sona/releases/latest';
}

function parseCoreVersionTuple(raw: string): [number, number, number] | null {
  const cleaned = raw.trim().replace(/^[vV]/, '').split(/[+-]/)[0];
  if (!cleaned) return null;
  const parts = cleaned.split('.');
  if (parts.length < 2 || parts.length > 3) return null;
  const nums = parts.map((p) => Number.parseInt(p, 10));
  if (nums.some((n) => Number.isNaN(n) || n < 0)) return null;
  return [nums[0] ?? 0, nums[1] ?? 0, nums[2] ?? 0];
}

/**
 * Returns true if `target` has a strictly newer core semver (major.minor.patch)
 * than `baseline`. Pre-release/build suffixes are ignored.
 */
export function isVersionUpgrade(baseline: string, target: string): boolean {
  const a = baseline.trim();
  const b = target.trim();
  if (!a || !b || a === b) return false;
  const va = parseCoreVersionTuple(a);
  const vb = parseCoreVersionTuple(b);
  if (va && vb) {
    for (let i = 0; i < 3; i += 1) {
      if (vb[i] !== va[i]) {
        return vb[i] > va[i];
      }
    }
    return false;
  }
  return false;
}
