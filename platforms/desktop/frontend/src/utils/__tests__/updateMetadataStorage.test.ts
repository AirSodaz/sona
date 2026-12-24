import { describe, expect, it } from 'vitest';
import {
  formatDownloadBytes,
  getReleasePageUrlForVersion,
  isVersionUpgrade,
  sanitizeReleaseNotes,
} from '../updateMetadataStorage';

describe('updateMetadataStorage helpers', () => {
  it('filters empty and hardcoded CI placeholder release notes', () => {
    expect(sanitizeReleaseNotes(null)).toBeNull();
    expect(sanitizeReleaseNotes('   ')).toBeNull();
    expect(sanitizeReleaseNotes('See release page for details')).toBeNull();
    expect(sanitizeReleaseNotes('See release page for details.')).toBeNull();
    expect(sanitizeReleaseNotes('Nightly build from commit abc123def')).toBeNull();
    expect(sanitizeReleaseNotes('Improved transcription accuracy.')).toBe(
      'Improved transcription accuracy.'
    );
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

  it('detects semver upgrades accurately', () => {
    expect(isVersionUpgrade('0.10.13', '0.10.14')).toBe(true);
    expect(isVersionUpgrade('0.10.13', '0.11.0')).toBe(true);
    expect(isVersionUpgrade('0.10.13', '0.10.13')).toBe(false);
    expect(isVersionUpgrade('0.10.14', '0.10.13')).toBe(false);
  });
});
