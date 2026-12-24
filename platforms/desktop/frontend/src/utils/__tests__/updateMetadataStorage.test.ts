import { describe, expect, it } from 'vitest';
import {
  extractReleaseNotesSummary,
  extractReleaseNotesSummaryItems,
  formatCheckTimestamp,
  formatDownloadBytes,
  getReleasePageUrlForVersion,
  isVersionUpgrade,
  parseReleaseNotesMetadata,
  prepareReleaseNotesForStorage,
  resolveReleaseCompareInfo,
  sanitizeReleaseNotes,
} from '../updateMetadataStorage';

describe('updateMetadataStorage helpers', () => {
  it('filters empty and hardcoded CI placeholder release notes', () => {
    expect(sanitizeReleaseNotes(null)).toBeNull();
    expect(sanitizeReleaseNotes('   ')).toBeNull();
    expect(sanitizeReleaseNotes('See release page for details')).toBeNull();
    expect(sanitizeReleaseNotes('See release page for details.')).toBeNull();
    expect(sanitizeReleaseNotes('Nightly build from commit abc123def')).toBeNull();
    expect(
      sanitizeReleaseNotes('(first nightly build, or previous nightly commit no longer reachable)')
    ).toBeNull();
    expect(sanitizeReleaseNotes('Improved transcription accuracy.')).toBe(
      'Improved transcription accuracy.'
    );
  });

  it('extracts concise plain-text summaries without Markdown syntax', () => {
    const markdown = [
      '### Features',
      '',
      '- **desktop:** add `ReleaseNotesModal` viewer (#625)',
      '- **android:** support [local diarization](https://example.com)',
      '- Third item should be ignored',
    ].join('\n');

    expect(extractReleaseNotesSummary(markdown, 2, 160)).toBe(
      'desktop: add ReleaseNotesModal viewer (#625) · android: support local diarization'
    );
    expect(extractReleaseNotesSummary('See release page for details')).toBeNull();
    expect(extractReleaseNotesSummary('### Features\n\n')).toBeNull();
    expect(extractReleaseNotesSummary(markdown, 2, 30)).toBe('desktop: add ReleaseNotesModa…');
  });

  it('formats check timestamps with date and time', () => {
    const ts = new Date('2026-12-24T14:35:00Z').getTime();
    const formatted = formatCheckTimestamp(ts, 'en-US');
    expect(formatted).not.toBeNull();
    expect(formatted).toContain('2026');
    expect(formatted).toMatch(/\d{1,2}:\d{2}/);
    expect(formatCheckTimestamp(0, 'en-US')).toBeNull();
  });

  it('formats byte counts cleanly', () => {
    expect(formatDownloadBytes(0)).toBe('0 B');
    expect(formatDownloadBytes(512)).toBe('512 B');
    expect(formatDownloadBytes(2048)).toBe('2.0 KB');
    expect(formatDownloadBytes(25.5 * 1024 * 1024)).toBe('25.5 MB');
  });

  it('builds stable and nightly release URLs', () => {
    expect(getReleasePageUrlForVersion('0.11.0', 'stable')).toBe(
      'https://github.com/AirSodaz/sona/releases/tag/v0.11.0'
    );
    expect(getReleasePageUrlForVersion('v0.11.0', 'stable')).toBe(
      'https://github.com/AirSodaz/sona/releases/tag/v0.11.0'
    );
    expect(getReleasePageUrlForVersion('0.11.0-12', 'nightly')).toBe(
      'https://github.com/AirSodaz/sona/releases/tag/nightly'
    );
  });

  it('detects semver upgrades accurately across stable and nightly channels', () => {
    expect(isVersionUpgrade('0.10.13', '0.10.14')).toBe(true);
    expect(isVersionUpgrade('0.10.13', '0.11.0')).toBe(true);
    expect(isVersionUpgrade('0.10.13', '0.10.13')).toBe(false);
    expect(isVersionUpgrade('0.10.14', '0.10.13')).toBe(false);
    expect(isVersionUpgrade('0.10.13-nightly.42', '0.10.13', 'stable')).toBe(true);
    expect(isVersionUpgrade('0.10.13', '0.10.13-nightly.43', 'stable')).toBe(false);

    // Nightly channel tracks prerelease build numbers accurately.
    expect(isVersionUpgrade('0.10.13-nightly.42', '0.10.13-nightly.43', 'nightly')).toBe(true);
    expect(isVersionUpgrade('0.10.13-nightly.9', '0.10.13-nightly.10', 'nightly')).toBe(true);
    expect(isVersionUpgrade('0.10.13-nightly.43', '0.10.13-nightly.42', 'nightly')).toBe(false);
    expect(isVersionUpgrade('0.10.13-nightly.42', '0.10.13-nightly.42', 'nightly')).toBe(false);
    expect(isVersionUpgrade('0.10.13', '0.10.13-nightly.43', 'nightly')).toBe(true);
    expect(isVersionUpgrade('0.10.13-nightly.42', '0.10.14-nightly.1', 'nightly')).toBe(true);
  });

  it('parses hidden nightly metadata and strips comments and Full Changelog lines', () => {
    const raw = [
      '<!-- sona-nightly: from=abc1234 to=def5678 to_build=45 -->',
      '',
      '### Features',
      '',
      '- **desktop:** add smart nightly compare',
      '',
      '**Full Changelog**: https://github.com/AirSodaz/sona/compare/abc1234...def5678',
    ].join('\n');

    const parsed = parseReleaseNotesMetadata(raw);
    expect(parsed.meta).toEqual({
      fromSha: 'abc1234',
      toSha: 'def5678',
      fromBuild: null,
      toBuild: 45,
      compareUrl: 'https://github.com/AirSodaz/sona/compare/abc1234...def5678',
    });
    expect(parsed.cleanBody).toBe('### Features\n\n- **desktop:** add smart nightly compare');
    expect(sanitizeReleaseNotes(raw)).toBe(parsed.cleanBody);
    expect(prepareReleaseNotesForStorage(raw)).toBe(raw);
    expect(prepareReleaseNotesForStorage('See release page for details')).toBeNull();
  });

  it('falls back to Full Changelog line when HTML comment is absent', () => {
    const raw = [
      '### Fixes',
      '',
      '- **core:** handle edge case',
      '',
      '**Full Changelog**: https://github.com/AirSodaz/sona/compare/1111111...2222222',
    ].join('\n');

    const parsed = parseReleaseNotesMetadata(raw);
    expect(parsed.meta.fromSha).toBe('1111111');
    expect(parsed.meta.toSha).toBe('2222222');
    expect(parsed.meta.compareUrl).toBe(
      'https://github.com/AirSodaz/sona/compare/1111111...2222222'
    );
    expect(parsed.cleanBody).toBe('### Fixes\n\n- **core:** handle edge case');
  });

  it('detects adjacent vs skipped nightly builds and resolves exact compare URLs', () => {
    const raw = [
      '<!-- sona-nightly: from=4444444 to=5555555 to_build=45 -->',
      '',
      '### Features',
      '',
      '- **desktop:** nightly feature',
      '',
      '**Full Changelog**: https://github.com/AirSodaz/sona/compare/4444444...5555555',
    ].join('\n');

    const adjacent = resolveReleaseCompareInfo({
      channel: 'nightly',
      targetVersion: '0.10.13-nightly.45',
      body: raw,
      baselineCommitSha: '4444444',
      baselineBuildNumber: '44',
    });
    expect(adjacent.isSkipped).toBe(false);
    expect(adjacent.isCompareUrl).toBe(true);
    expect(adjacent.url).toBe('https://github.com/AirSodaz/sona/compare/4444444...5555555');

    const skipped = resolveReleaseCompareInfo({
      channel: 'nightly',
      targetVersion: '0.10.13-nightly.45',
      body: raw,
      baselineCommitSha: '1111111',
      baselineBuildNumber: '42',
    });
    expect(skipped.isSkipped).toBe(true);
    expect(skipped.isCompareUrl).toBe(true);
    expect(skipped.url).toBe('https://github.com/AirSodaz/sona/compare/1111111...5555555');
  });

  it('prefers user-facing items over Other Changes when extracting summary items', () => {
    const mixed = [
      '### Other Changes',
      '',
      '- chore: bump deps',
      '',
      '### Fixes',
      '',
      '- **desktop:** fix updater layout',
    ].join('\n');

    expect(extractReleaseNotesSummaryItems(mixed, 2, 100)).toEqual(['desktop: fix updater layout']);

    const onlyOther = '### Other Changes\n\n- chore: refresh lockfile';
    expect(extractReleaseNotesSummaryItems(onlyOther, 2, 100)).toEqual(['chore: refresh lockfile']);
  });
});
