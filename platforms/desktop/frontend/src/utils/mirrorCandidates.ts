/**
 * Source-host aware download-mirror resolution.
 *
 * Mirrors only rewrite URLs they can actually serve: GitHub proxies only
 * rewrite GitHub URLs, Hugging Face mirrors only rewrite `huggingface.co` URLs.
 *
 * Keep in sync with `core/src/network/mirror.rs`.
 */
import mirrorsData from '../../../../../core/src/models/model-mirrors.json';
import type { MirrorPreferences } from '../types/config';

export type DownloadSource = 'github' | 'huggingface' | 'modelscope' | 'other';

export const GHPROXY_PREFIX = 'https://gh-proxy.org/';
export const GHNET_PREFIX = 'https://ghproxy.net/';
export const HF_MIRROR_ORIGIN = 'https://hf-mirror.com';
const HUGGINGFACE_ORIGIN = 'https://huggingface.co';

type ModelMirrorsFile = {
  modelscope?: Record<string, Record<string, string>>;
};

const modelMirrors = (mirrorsData as ModelMirrorsFile).modelscope ?? {};

/** Returns the curated ModelScope alternate URL for a preset artifact. */
export function modelscopeMirrorUrl(modelId: string, filename: string): string | null {
  return modelMirrors[modelId]?.[filename] ?? null;
}

function hostOf(url: string): string {
  try {
    const parsed = new URL(url);
    return parsed.hostname.replace(/\.$/, '').toLowerCase();
  } catch {
    const withoutScheme = url.includes('://') ? url.slice(url.indexOf('://') + 3) : url;
    return (withoutScheme.split(/[/?#]/)[0] ?? '').replace(/\.$/, '').toLowerCase();
  }
}

function isHostOrSubdomain(host: string, domain: string): boolean {
  return host === domain || host.endsWith(`.${domain}`);
}

/** Classifies a download URL by its host family. */
export function detectDownloadSource(url: string): DownloadSource {
  const host = hostOf(url);
  if (isHostOrSubdomain(host, 'github.com') || isHostOrSubdomain(host, 'githubusercontent.com')) {
    return 'github';
  }
  if (isHostOrSubdomain(host, 'huggingface.co')) {
    return 'huggingface';
  }
  if (isHostOrSubdomain(host, 'modelscope.cn')) {
    return 'modelscope';
  }
  return 'other';
}

function hasWhitespaceOrControlChars(value: string): boolean {
  if (/\s/.test(value)) return true;
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code < 0x20 || code === 0x7f) {
      return true;
    }
  }
  return false;
}

function hasValidHttpSchemeAndHost(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed || hasWhitespaceOrControlChars(trimmed)) return null;
  const sepIdx = trimmed.indexOf('://');
  if (sepIdx === -1) return null;
  const lowerScheme = trimmed.slice(0, sepIdx).toLowerCase();
  if (lowerScheme !== 'https' && lowerScheme !== 'http') return null;
  const rest = trimmed.slice(sepIdx + 3);
  const authority = rest.split(/[/?#\\]/)[0] ?? '';
  const hostPort = authority.includes('@')
    ? authority.slice(authority.lastIndexOf('@') + 1)
    : authority;
  if (!hostPort || hostPort.startsWith(':')) return null;
  return `${lowerScheme}://${rest}`;
}

export function normalizeCustomGitHubMirrorPrefix(raw: string): string | null {
  const trimmed = hasValidHttpSchemeAndHost(raw);
  if (!trimmed) return null;
  if (trimmed.endsWith('/') || trimmed.endsWith('=') || trimmed.endsWith('?')) {
    return trimmed;
  }
  return `${trimmed}/`;
}

export function normalizeCustomHuggingFaceMirrorOrigin(raw: string): string | null {
  const trimmed = hasValidHttpSchemeAndHost(raw);
  if (!trimmed) return null;
  return trimmed.replace(/\/+$/, '');
}

function rewriteHuggingFaceUrl(url: string, mirrorBase: string): string | null {
  const normalizedBase = mirrorBase.replace(/\/+$/, '');
  try {
    const parsed = new URL(url);
    if (!isHostOrSubdomain(parsed.hostname.toLowerCase(), 'huggingface.co')) {
      return null;
    }
    return `${normalizedBase}${parsed.pathname}${parsed.search}${parsed.hash}`;
  } catch {
    if (
      url.startsWith(`${HUGGINGFACE_ORIGIN}/`) ||
      url.startsWith(`${HUGGINGFACE_ORIGIN}?`) ||
      url.startsWith(`${HUGGINGFACE_ORIGIN}#`)
    ) {
      return `${normalizedBase}${url.slice(HUGGINGFACE_ORIGIN.length)}`;
    }
    return null;
  }
}

function pushUnique(candidates: string[], value: string | null | undefined): void {
  if (value && !candidates.includes(value)) {
    candidates.push(value);
  }
}

/** Rewrites `url` for a legacy mirror key, or null when the mirror does not serve its host. */
export function applyDownloadMirror(url: string, mirror: string): string | null {
  const source = detectDownloadSource(url);
  switch (mirror) {
    case 'ghproxy':
      return source === 'github' ? `${GHPROXY_PREFIX}${url}` : null;
    case 'ghnet':
      return source === 'github' ? `${GHNET_PREFIX}${url}` : null;
    case 'hf-mirror':
      return source === 'huggingface' ? rewriteHuggingFaceUrl(url, HF_MIRROR_ORIGIN) : null;
    default:
      return null;
  }
}

/** Converts a legacy single mirror key into split GitHub/Hugging Face preferences. */
export function preferencesFromLegacyMirror(mirror: string): MirrorPreferences {
  switch (mirror.trim().toLowerCase()) {
    case 'direct':
      return { githubMirror: 'direct', huggingfaceMirror: 'direct' };
    case 'ghproxy':
      return { githubMirror: 'ghproxy', huggingfaceMirror: 'auto' };
    case 'ghnet':
      return { githubMirror: 'ghnet', huggingfaceMirror: 'auto' };
    case 'hf-mirror':
      return { githubMirror: 'auto', huggingfaceMirror: 'hf-mirror' };
    default:
      return { githubMirror: 'auto', huggingfaceMirror: 'auto' };
  }
}

/**
 * Resolves ordered download URL candidates for unified MirrorPreferences
 * (matching `core/src/network/mirror.rs`).
 */
export function resolveMirrorCandidates(
  url: string,
  prefs: MirrorPreferences,
  alternateUrl?: string | null
): string[] {
  const candidates: string[] = [];
  const source = detectDownloadSource(url);

  if (source === 'github') {
    const ghNet = `${GHNET_PREFIX}${url}`;
    const ghProxy = `${GHPROXY_PREFIX}${url}`;
    switch (prefs.githubMirror) {
      case 'direct':
        pushUnique(candidates, url);
        break;
      case 'auto':
        pushUnique(candidates, url);
        pushUnique(candidates, ghProxy);
        pushUnique(candidates, ghNet);
        break;
      case 'ghnet':
        pushUnique(candidates, ghNet);
        pushUnique(candidates, url);
        pushUnique(candidates, ghProxy);
        break;
      case 'ghproxy':
        pushUnique(candidates, ghProxy);
        pushUnique(candidates, url);
        pushUnique(candidates, ghNet);
        break;
      case 'custom': {
        const customPrefix = prefs.githubCustomMirrorUrl
          ? normalizeCustomGitHubMirrorPrefix(prefs.githubCustomMirrorUrl)
          : null;
        if (customPrefix) {
          pushUnique(candidates, `${customPrefix}${url}`);
        }
        pushUnique(candidates, url);
        pushUnique(candidates, ghProxy);
        pushUnique(candidates, ghNet);
        break;
      }
    }
  } else if (source === 'huggingface') {
    const hfMirror = rewriteHuggingFaceUrl(url, HF_MIRROR_ORIGIN);
    switch (prefs.huggingfaceMirror) {
      case 'direct':
        pushUnique(candidates, url);
        break;
      case 'auto':
        pushUnique(candidates, url);
        if (alternateUrl) {
          pushUnique(candidates, alternateUrl);
        }
        pushUnique(candidates, hfMirror);
        break;
      case 'hf-mirror':
        pushUnique(candidates, hfMirror);
        pushUnique(candidates, url);
        break;
      case 'custom': {
        const customBase = prefs.huggingfaceCustomMirrorUrl
          ? normalizeCustomHuggingFaceMirrorOrigin(prefs.huggingfaceCustomMirrorUrl)
          : null;
        if (customBase) {
          pushUnique(candidates, rewriteHuggingFaceUrl(url, customBase));
        }
        pushUnique(candidates, url);
        pushUnique(candidates, hfMirror);
        break;
      }
    }
  } else {
    pushUnique(candidates, url);
  }

  if (alternateUrl && source !== 'modelscope') {
    pushUnique(candidates, alternateUrl);
  }

  return candidates;
}

/** Ordered download URLs to attempt for a single artifact (accepts MirrorPreferences or legacy key). */
export function downloadCandidates(
  url: string,
  mirror: string | MirrorPreferences,
  alternateUrl?: string | null
): string[] {
  const prefs = typeof mirror === 'string' ? preferencesFromLegacyMirror(mirror) : mirror;
  return resolveMirrorCandidates(url, prefs, alternateUrl);
}
