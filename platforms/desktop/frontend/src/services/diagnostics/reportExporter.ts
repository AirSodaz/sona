import type { DiagnosticsSnapshot } from '../../types/diagnostics';
import { buildDiagnosticsSnapshot } from './snapshotBuilder';
import type { Translate } from './types';

export interface DiagnosticsReportAppInfo {
  version: string;
  channel: string;
}

const englishReportTranslate: Translate = (key, options) => {
  const template = typeof options?.defaultValue === 'string' ? options.defaultValue : key;
  if (!options) {
    return template;
  }
  return template.replace(/\{\{(\w+)\}\}/g, (_match, name: string) =>
    options[name] !== undefined && options[name] !== null ? String(options[name]) : ''
  );
};

function resolveEnglishReportSnapshot(snapshot: DiagnosticsSnapshot): DiagnosticsSnapshot {
  if (!snapshot.coreSnapshot) {
    return snapshot;
  }
  return buildDiagnosticsSnapshot(englishReportTranslate, snapshot.coreSnapshot);
}

/**
 * Redacts local user home directory usernames from filesystem paths before copying or exporting.
 */
export function sanitizeDiagnosticPath(value: string): string {
  if (!value) {
    return value;
  }

  return value
    .replace(/([A-Za-z]:[\\/]+Users[\\/]+)([^\\/\r\n]+)/gi, '$1<USER>')
    .replace(/(\/Users\/)([^/\r\n]+)/g, '$1<USER>')
    .replace(/(\/home\/)([^/\r\n]+)/g, '$1<USER>');
}

function sanitizeOptional(value?: string | null): string | undefined {
  if (!value) {
    return undefined;
  }
  return sanitizeDiagnosticPath(value);
}

export function buildSanitizedDiagnosticsReportPayload(
  snapshot: DiagnosticsSnapshot,
  appInfo: DiagnosticsReportAppInfo
) {
  const englishSnapshot = resolveEnglishReportSnapshot(snapshot);

  return {
    generatedAt: new Date().toISOString(),
    scannedAt: englishSnapshot.scannedAt,
    app: appInfo,
    hardware: englishSnapshot.hardware
      ? {
          os: englishSnapshot.hardware.os,
          arch: englishSnapshot.hardware.arch,
          gpuAvailable: englishSnapshot.hardware.gpuAvailable ?? null,
          gpuProbeError: sanitizeOptional(englishSnapshot.hardware.gpuProbeError) ?? null,
          cudaAddon: englishSnapshot.hardware.cudaAddon
            ? {
                isInstalled: englishSnapshot.hardware.cudaAddon.isInstalled,
                isActive: englishSnapshot.hardware.cudaAddon.isActive,
                isCompatible: englishSnapshot.hardware.cudaAddon.isCompatible,
                version: englishSnapshot.hardware.cudaAddon.version ?? null,
                cudaVersion: englishSnapshot.hardware.cudaAddon.cudaVersion ?? null,
                path: sanitizeDiagnosticPath(englishSnapshot.hardware.cudaAddon.path),
                validationError:
                  sanitizeOptional(englishSnapshot.hardware.cudaAddon.validationError) ?? null,
              }
            : null,
        }
      : null,
    healthSummary: {
      overallStatus: englishSnapshot.healthSummary.overallStatus,
      readyCount: englishSnapshot.healthSummary.readyCount,
      warningCount: englishSnapshot.healthSummary.warningCount,
      issueCount: englishSnapshot.healthSummary.issueCount,
      infoCount: englishSnapshot.healthSummary.infoCount,
      headline: englishSnapshot.healthSummary.headline,
    },
    overview: englishSnapshot.overview.map((card) => ({
      id: card.id,
      title: card.title,
      status: card.status,
      description: sanitizeDiagnosticPath(card.description),
    })),
    sections: englishSnapshot.sections.map((section) => ({
      id: section.id,
      title: section.title,
      checks: section.checks.map((item) => ({
        id: item.id,
        title: item.title,
        status: item.status,
        description: sanitizeDiagnosticPath(item.description),
        meta: sanitizeOptional(item.meta),
      })),
    })),
    metrics: englishSnapshot.metricCards.map((card) => ({
      id: card.id,
      title: card.title,
      status: card.status,
      subtitle: sanitizeDiagnosticPath(card.subtitle),
      tiles: card.tiles.map((tile) => ({ label: tile.label, value: tile.value })),
      meta: sanitizeOptional(card.meta),
    })),
    runtimeEnvironment: {
      ffmpegExists: englishSnapshot.runtimeEnvironment.ffmpegExists,
      ffmpegPath: sanitizeDiagnosticPath(englishSnapshot.runtimeEnvironment.ffmpegPath),
      logDirPath: sanitizeDiagnosticPath(englishSnapshot.runtimeEnvironment.logDirPath),
      builtinAudioDecoderReady: englishSnapshot.runtimeEnvironment.builtinAudioDecoderReady ?? true,
    },
  };
}

export function formatDiagnosticsJson(
  snapshot: DiagnosticsSnapshot,
  appInfo: DiagnosticsReportAppInfo
): string {
  return JSON.stringify(buildSanitizedDiagnosticsReportPayload(snapshot, appInfo), null, 2);
}

export function formatDiagnosticsMarkdown(
  snapshot: DiagnosticsSnapshot,
  appInfo: DiagnosticsReportAppInfo
): string {
  const payload = buildSanitizedDiagnosticsReportPayload(snapshot, appInfo);
  const lines: string[] = [
    '# Sona Diagnostics Report',
    '',
    `- **App**: v${payload.app.version} (${payload.app.channel})`,
    `- **Scanned At**: ${payload.scannedAt || 'Unknown'}`,
    `- **Platform**: ${
      payload.hardware
        ? `${payload.hardware.os || 'unknown'}/${payload.hardware.arch || 'unknown'}`
        : 'unknown'
    }`,
    `- **Overall Health**: ${payload.healthSummary.overallStatus.toUpperCase()} (${payload.healthSummary.readyCount} ready, ${payload.healthSummary.warningCount} warnings, ${payload.healthSummary.issueCount} issues)`,
    '',
    '## Scenarios',
    ...payload.overview.map((card) => `- **${card.title}** [${card.status}]: ${card.description}`),
  ];

  for (const section of payload.sections) {
    lines.push('', `## ${section.title}`);
    for (const item of section.checks) {
      const meta = item.meta ? ` (\`${item.meta}\`)` : '';
      lines.push(`- **${item.title}** [${item.status}]: ${item.description}${meta}`);
    }
  }

  if (payload.metrics.length > 0) {
    lines.push('', '## Telemetry & Performance');
    for (const card of payload.metrics) {
      const tileSummary =
        card.tiles.length > 0
          ? card.tiles.map((tile) => `${tile.label}: ${tile.value}`).join(' | ')
          : card.subtitle;
      const metaSuffix = card.meta ? ` (\`${card.meta}\`)` : '';
      lines.push(`- **${card.title}** [${card.status}]: ${tileSummary}${metaSuffix}`);
    }
  }

  return `${lines.join('\n')}\n`;
}
