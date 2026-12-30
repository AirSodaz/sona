import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import {
  buildRangeChangelogGroups,
  extractAddedChangelogEntries,
  extractVersionSection,
  filterAndGroupCommits,
  findFirstVersionHeading,
  findPreviousTag,
  generateDraftMarkdown,
  parseConventionalCommit,
  prepareVersionSection,
  readCommitsInRange,
  renderChangelogSectionMarkdown,
  truncateNotes,
  upsertVersionSection,
} from './changelog.js';
import { validateMarkdown } from './markdown-rules.js';

test('parseConventionalCommit parses scopes, breaking markers, and footers', () => {
  assert.deepEqual(
    parseConventionalCommit('feat(desktop): add release notes modal (#625)'),
    {
      type: 'feat',
      scope: 'desktop',
      description: 'add release notes modal (#625)',
      breaking: false,
      breakingNote: null,
    },
  );

  assert.deepEqual(
    parseConventionalCommit('refactor(core)!: drop legacy sync format'),
    {
      type: 'refactor',
      scope: 'core',
      description: 'drop legacy sync format',
      breaking: true,
      breakingNote: null,
    },
  );

  assert.deepEqual(
    parseConventionalCommit(
      'fix(cli): update config flag (#630)',
      'BREAKING CHANGE: rename --old to --new\nacross all commands\n\nCo-authored-by: Test <t@example.com>',
    ),
    {
      type: 'fix',
      scope: 'cli',
      description: 'update config flag (#630)',
      breaking: true,
      breakingNote: 'rename --old to --new across all commands',
    },
  );

  assert.equal(parseConventionalCommit('Merge branch main'), null);
});

test('buildRangeChangelogGroups preserves multiple CHANGELOG entries sharing a PR tag', () => {
  const fromChangelog = `# Changelog

## [0.10.14]

### Features

- **desktop:** existing item (#643)
`;
  const toChangelog = `# Changelog

## [0.10.14]

### Features

- **desktop:** feature one (#645)
- **desktop:** feature two (#645)
- **desktop:** existing item (#643)

### Fixes

- **media-server:** fix bug (#645)

### Performance

- **media-server:** cache admin id (#645)
`;
  const commits = [
    { subject: 'feat(desktop): squash title only (#645)', body: '' },
    { subject: 'fix(other): commit without changelog entry (#646)', body: '' },
  ];

  const added = extractAddedChangelogEntries(fromChangelog, toChangelog);
  assert.equal(added.length, 4);

  const grouped = buildRangeChangelogGroups(fromChangelog, toChangelog, commits);
  assert.deepEqual(grouped.groups.Features, [
    '- **desktop:** feature one (#645)',
    '- **desktop:** feature two (#645)',
  ]);
  assert.deepEqual(grouped.groups.Fixes, [
    '- **media-server:** fix bug (#645)',
    '- **other:** commit without changelog entry (#646)',
  ]);
  assert.deepEqual(grouped.groups.Performance, [
    '- **media-server:** cache admin id (#645)',
  ]);
});

test('filterAndGroupCommits includes only user-facing or breaking entries', () => {
  const commits = [
    { subject: 'chore(deps): bump dependencies (#621)' },
    { subject: 'ci: tweak cache key' },
    { subject: 'docs: refresh guide' },
    { subject: 'test: add unit test' },
    { subject: 'style: format css' },
    { subject: 'refactor(ui): simplify card wrapper' },
    { subject: 'feat(desktop): stream updates' },
    { subject: 'feat(desktop): stream updates' },
    { subject: 'fix(android): resolve crash (#618)' },
    { subject: 'perf(asr): reduce buffer copies' },
    { subject: 'refactor(sync)!: require v2 checkpoint format' },
  ];

  const grouped = filterAndGroupCommits(commits);
  assert.deepEqual(grouped.groups['Breaking Changes'], [
    '- **sync:** require v2 checkpoint format',
  ]);
  assert.deepEqual(grouped.groups.Features, ['- **desktop:** stream updates']);
  assert.deepEqual(grouped.groups.Fixes, ['- **android:** resolve crash (#618)']);
  assert.deepEqual(grouped.groups.Performance, ['- **asr:** reduce buffer copies']);
  assert.deepEqual(grouped.rawBullets, []);

  const markdown = renderChangelogSectionMarkdown(grouped);
  assert.match(markdown, /^### Breaking Changes\n/u);
  assert.match(markdown, /\n\n### Features\n/u);
  assert.match(markdown, /\n\n### Fixes\n/u);
  assert.match(markdown, /\n\n### Performance\n/u);
  assert.deepEqual(validateMarkdown(markdown, 'CHANGELOG.md'), []);
});

test('filterAndGroupCommits supports raw fallback for nightly ranges', () => {
  const commits = [
    { subject: 'chore: update lockfile' },
    { subject: 'docs: fix typo' },
  ];
  const withoutFallback = filterAndGroupCommits(commits);
  assert.equal(renderChangelogSectionMarkdown(withoutFallback), '');

  const withFallback = filterAndGroupCommits(commits, { fallbackRaw: true });
  const markdown = renderChangelogSectionMarkdown(withFallback);
  assert.equal(markdown, '### Other Changes\n\n- chore: update lockfile\n- docs: fix typo');
});

test('extractVersionSection supports date-free and dated headings', () => {
  const content = `# Changelog

## [Unreleased]

## [0.10.13]

### Features

- **desktop:** add release notes modal

## [0.10.12] - 2026-12-01

### Fixes

- **core:** fix empty segment
`;

  assert.equal(
    extractVersionSection(content, '0.10.13'),
    '### Features\n\n- **desktop:** add release notes modal',
  );
  assert.equal(
    extractVersionSection(content, 'v0.10.12'),
    '### Fixes\n\n- **core:** fix empty segment',
  );
  assert.equal(extractVersionSection(content, '0.9.0'), null);
});

test('upsertVersionSection inserts date-free headings and respects force flag', () => {
  const initial = `# Changelog

## [Unreleased]

## [0.10.13]

### Features

- **desktop:** curated entry
`;

  const skipped = upsertVersionSection(initial, '0.10.13', '### Features\n\n- new entry');
  assert.equal(skipped.updated, false);
  assert.equal(skipped.content, initial);

  const inserted = upsertVersionSection(initial, '0.10.14', '### Fixes\n\n- **core:** bugfix');
  assert.equal(inserted.updated, true);
  assert.match(inserted.content, /## \[Unreleased\]\n\n## \[0\.10\.14\]\n\n### Fixes\n\n- \*\*core:\*\* bugfix\n\n## \[0\.10\.13\]/u);
  assert.doesNotMatch(inserted.content, /## \[0\.10\.14\] - \d{4}/u);
  assert.deepEqual(validateMarkdown(inserted.content, 'CHANGELOG.md'), []);

  const forced = upsertVersionSection(initial, '0.10.13', '### Fixes\n\n- replaced', {
    force: true,
  });
  assert.equal(forced.updated, true);
  assert.equal(extractVersionSection(forced.content, '0.10.13'), '### Fixes\n\n- replaced');

  const withoutUnreleased = `# Changelog

## [0.10.13]

### Features

- **desktop:** curated entry
`;
  const insertedNoUnreleased = upsertVersionSection(
    withoutUnreleased,
    '0.10.14',
    '### Fixes\n\n- **core:** bugfix',
  );
  assert.equal(insertedNoUnreleased.updated, true);
  assert.match(
    insertedNoUnreleased.content,
    /# Changelog\n\n## \[0\.10\.14\]\n\n### Fixes\n\n- \*\*core:\*\* bugfix\n\n## \[0\.10\.13\]/u,
  );
  assert.deepEqual(validateMarkdown(insertedNoUnreleased.content, 'CHANGELOG.md'), []);
});

test('findFirstVersionHeading and prepareVersionSection support pre-bumped version sections', () => {
  const withFence = [
    '# Changelog',
    '',
    '```md',
    '## [9.9.9]',
    '```',
    '',
    '## [0.10.14]',
    '',
    '### Fixes',
    '',
    '- **core:** existing entry',
    '',
    '## [0.10.13]',
    '',
    '- Previous release',
    '',
  ].join('\n');

  assert.deepEqual(findFirstVersionHeading(withFence), {
    lineIndex: 6,
    version: '0.10.14',
    rawLine: '## [0.10.14]',
  });

  // Insert an empty section above the previous release when starting a new cycle.
  const released = '# Changelog\n\n## [0.10.13]\n\n- Released\n';
  const opened = prepareVersionSection(released, '0.10.14');
  assert.equal(opened.updated, true);
  assert.equal(opened.reason, 'inserted');
  assert.equal(opened.content, '# Changelog\n\n## [0.10.14]\n\n## [0.10.13]\n\n- Released\n');
  assert.deepEqual(validateMarkdown(opened.content, 'CHANGELOG.md'), []);

  // Rename legacy Unreleased heading while preserving entries.
  const withUnreleased = '# Changelog\n\n## [Unreleased]\n\n- Pending item\n\n## [0.10.13]\n';
  const migrated = prepareVersionSection(withUnreleased, '0.10.14');
  assert.equal(migrated.updated, true);
  assert.equal(migrated.reason, 'renamed');
  assert.equal(migrated.renamedFrom, 'Unreleased');
  assert.match(migrated.content, /## \[0\.10\.14\]\n\n- Pending item\n\n## \[0\.10\.13\]/u);
  assert.doesNotMatch(migrated.content, /## \[Unreleased\]/u);

  // Rename an unreleased development version section when retargeting mid-cycle.
  const retargeted = prepareVersionSection(withFence, '0.11.0', { renameFrom: '0.10.14' });
  assert.equal(retargeted.updated, true);
  assert.equal(retargeted.reason, 'renamed');
  assert.equal(retargeted.renamedFrom, '0.10.14');
  assert.equal(findFirstVersionHeading(retargeted.content)?.version, '0.11.0');
  assert.match(retargeted.content, /## \[0\.11\.0\]\n\n### Fixes\n\n- \*\*core:\*\* existing entry/u);
  assert.equal(extractVersionSection(retargeted.content, '0.10.14'), null);

  // Keep existing target section untouched.
  const unchanged = prepareVersionSection(withFence, '0.10.14', { renameFrom: '0.10.13' });
  assert.equal(unchanged.updated, false);
  assert.equal(unchanged.reason, 'exists');
  assert.equal(unchanged.content, withFence);
});

test('truncateNotes trims cleanly at line boundaries', () => {
  const longText = ['### Features', '', ...Array.from({ length: 20 }, (_, i) => `- Item ${i + 1}: description`)].join('\n');
  const truncated = truncateNotes(longText, 90);
  assert.ok(truncated.length <= 90);
  assert.ok(truncated.endsWith('\n\n...'));

  const singleLongLine = `### Features ${'word '.repeat(20)}`;
  const truncatedLine = truncateNotes(singleLongLine, 30);
  assert.ok(truncatedLine.length <= 30);
  assert.ok(truncatedLine.endsWith('\n\n...'));

  const tiny = truncateNotes('### Features\n- hello world', 1);
  assert.equal(tiny, '#');
  assert.ok(!tiny.includes('\n'));
});

test('readCommitsInRange and generateDraftMarkdown read real git ranges', () => {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'sona-changelog-test-'));
  const cleanEnv = Object.fromEntries(
    Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_')),
  );
  const git = (args) => {
    const res = spawnSync('git', args, {
      cwd: tmpDir,
      encoding: 'utf8',
      env: {
        ...cleanEnv,
        GIT_CONFIG_NOSYSTEM: '1',
        GIT_CONFIG_GLOBAL: process.platform === 'win32' ? 'NUL' : '/dev/null',
        GIT_AUTHOR_NAME: 'Test',
        GIT_AUTHOR_EMAIL: 'test@example.com',
        GIT_COMMITTER_NAME: 'Test',
        GIT_COMMITTER_EMAIL: 'test@example.com',
      },
    });
    assert.equal(res.status, 0, `git ${args.join(' ')} failed: ${res.error?.message ?? res.stderr}`);
    return res.stdout.trim();
  };

  try {
    git(['init']);
    fs.writeFileSync(path.join(tmpDir, 'file.txt'), 'v1\n', 'utf8');
    git(['add', 'file.txt']);
    git(['-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=', 'commit', '-m', 'feat(core): initial release (#1)']);
    git(['tag', 'v0.1.0']);

    fs.writeFileSync(path.join(tmpDir, 'file.txt'), 'v2\n', 'utf8');
    git(['add', 'file.txt']);
    git(['-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=', 'commit', '-m', 'fix(desktop): harden updater races (#2)']);

    fs.writeFileSync(path.join(tmpDir, 'file.txt'), 'v3\n', 'utf8');
    git(['add', 'file.txt']);
    git(['-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=', 'commit', '-m', 'chore: update lockfile']);

    const commits = readCommitsInRange(tmpDir, 'v0.1.0', 'HEAD');
    assert.equal(commits.length, 2);
    assert.equal(commits[0].subject, 'chore: update lockfile');
    assert.equal(commits[1].subject, 'fix(desktop): harden updater races (#2)');

    const draft = generateDraftMarkdown(tmpDir, { version: '0.1.1', toRef: 'HEAD' });
    assert.equal(draft.fromRef, 'v0.1.0');
    assert.equal(draft.markdown, '### Fixes\n\n- **desktop:** harden updater races (#2)');
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test('extractVersionSection and upsertVersionSection ignore headings inside fenced code blocks', () => {
  const md = [
    '# Changelog',
    '',
    '## [Unreleased]',
    '',
    '## [1.0.0]',
    '',
    '```md',
    '## [0.9.0]',
    '## fake heading',
    '```',
    '',
    '- Real bullet',
    '',
    '## [0.9.0]',
    '',
    '- Older release',
    '',
  ].join('\n');

  assert.equal(
    extractVersionSection(md, '1.0.0'),
    '```md\n## [0.9.0]\n## fake heading\n```\n\n- Real bullet',
  );
  assert.equal(extractVersionSection(md, '0.9.0'), '- Older release');

  const replaced = upsertVersionSection(md, '1.0.0', '- Replaced bullet', { force: true });
  assert.equal(replaced.updated, true);
  assert.equal(replaced.reason, 'replaced');
  assert.ok(!replaced.content.includes('## fake heading'));
  assert.ok(!replaced.content.includes('```'));
  assert.equal(extractVersionSection(replaced.content, '1.0.0'), '- Replaced bullet');
  assert.equal(extractVersionSection(replaced.content, '0.9.0'), '- Older release');
});

test('truncateNotes preserves UTF-16 surrogate pairs at the truncation boundary', () => {
  const emoji = `${'a'.repeat(10)}\u{1F600}${'b'.repeat(10)}`;
  const truncated = truncateNotes(emoji, 16);
  assert.ok(!/[\uD800-\uDBFF](?![\uDC00-\uDFFF])/.test(truncated));
  assert.ok(truncated.endsWith('\n\n...'));
});

test('truncateNotes closes open fenced code blocks and drops dangling fence openers', () => {
  const withBackticks = [
    '### Features',
    '',
    '```ts',
    'const first = 1;',
    'const second = 2;',
    'const third = 3;',
    '```',
    '',
    '- trailing item',
  ].join('\n');

  const cutInsideBackticks = truncateNotes(withBackticks, 55);
  assert.ok(cutInsideBackticks.length <= 55, `len=${cutInsideBackticks.length}`);
  assert.equal((cutInsideBackticks.match(/^```/gmu) ?? []).length, 2);
  assert.ok(cutInsideBackticks.endsWith('\n```\n\n...'));

  const withTildes = [
    '### Notes',
    '',
    '~~~~sh',
    'echo one',
    'echo two',
    'echo three',
    '~~~~',
  ].join('\n');

  const cutInsideTildes = truncateNotes(withTildes, 42);
  assert.ok(cutInsideTildes.length <= 42, `len=${cutInsideTildes.length}`);
  assert.equal((cutInsideTildes.match(/^~~~~/gmu) ?? []).length, 2);
  assert.ok(cutInsideTildes.endsWith('\n~~~~\n\n...'));

  // Cutting right after the opening fence line should drop the empty fence cleanly.
  const cutAtFenceOpen = truncateNotes(withBackticks, 31);
  assert.ok(cutAtFenceOpen.length <= 31, `len=${cutAtFenceOpen.length}`);
  assert.ok(!cutAtFenceOpen.includes('```'));
  assert.ok(cutAtFenceOpen.endsWith('\n\n...'));
});

test('findPreviousTag throws on git failure and generateDraftMarkdown rejects tagless repos', () => {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'sona-changelog-notag-'));
  const cleanEnv = Object.fromEntries(
    Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_')),
  );
  try {
    // Non-git directory causes `git tag` to exit non-zero.
    assert.throws(() => findPreviousTag(tmpDir), /git tag failed/);

    const git = (args) => {
      const res = spawnSync('git', args, {
        cwd: tmpDir,
        encoding: 'utf8',
        env: {
          ...cleanEnv,
          GIT_CONFIG_NOSYSTEM: '1',
          GIT_CONFIG_GLOBAL: process.platform === 'win32' ? 'NUL' : '/dev/null',
          GIT_AUTHOR_NAME: 'Test',
          GIT_AUTHOR_EMAIL: 'test@example.com',
          GIT_COMMITTER_NAME: 'Test',
          GIT_COMMITTER_EMAIL: 'test@example.com',
        },
      });
      assert.equal(res.status, 0, res.stderr);
    };
    git(['init']);
    fs.writeFileSync(path.join(tmpDir, 'file.txt'), 'init\n', 'utf8');
    git(['add', 'file.txt']);
    git(['-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=', 'commit', '-m', 'feat: init']);

    assert.equal(findPreviousTag(tmpDir), null);
    assert.throws(
      () => generateDraftMarkdown(tmpDir, { version: '0.1.0' }),
      /No previous release tag found/,
    );
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test('buildRangeChangelogGroups handles missing changelog, older edits, version bumps, nested bullets, and non-PR hashes', () => {
  const commits = [
    { subject: 'fix(core): real fix (issue #42)', body: '' },
    { subject: 'feat(ui): fallback commit (#700)', body: '' },
  ];

  // Missing fromChangelog falls back to commits cleanly.
  const missingFrom = buildRangeChangelogGroups(null, '## [0.10.14]\n', commits);
  assert.deepEqual(missingFrom.groups.Fixes, ['- **core:** real fix (issue #42)']);
  assert.deepEqual(missingFrom.groups.Features, ['- **ui:** fallback commit (#700)']);

  // Typo edit in an older version is ignored; nested sub-bullets are ignored; non-PR (#42) does not suppress commit.
  const fromSameVersion = `# Changelog

## [0.10.14]

### Fixes

- **old:** existing item (#42)

## [0.10.13]

### Fixes

- **legacy:** typo word (#100)
`;
  const toSameVersion = `# Changelog

## [0.10.14]

### Fixes

- **old:** existing item (#42)
- **media:** curated entry (#645)
  - nested implementation detail (#645)

## [0.10.13]

### Fixes

- **legacy:** fixed typo word (#100)
`;
  const sameVerGrouped = buildRangeChangelogGroups(fromSameVersion, toSameVersion, [
    { subject: 'fix(core): issue fix (issue #42)', body: '' },
    { subject: 'fix(media): squash title (#645)', body: '' },
  ]);
  assert.deepEqual(sameVerGrouped.groups.Fixes, [
    '- **media:** curated entry (#645)',
    '- **core:** issue fix (issue #42)',
  ]);

  // Across a version bump, an identically worded bullet in the new top version is NOT suppressed.
  const fromPrevVer = `# Changelog

## [0.10.13]

### Fixes

- **deps:** update dependencies (#600)
`;
  const toNextVer = `# Changelog

## [0.10.14]

### Fixes

- **deps:** update dependencies (#600)
`;
  const addedOnBump = extractAddedChangelogEntries(fromPrevVer, toNextVer);
  assert.deepEqual(addedOnBump, [
    { section: 'Fixes', bullet: '- **deps:** update dependencies (#600)' },
  ]);
});

test('buildRangeChangelogGroups handles Unreleased transitions, preamble headings, trailing punctuation, and markdown PR links', () => {
  // Renaming Unreleased -> 0.10.14 should NOT re-emit pre-existing Unreleased bullets.
  const fromUnreleased = `# Changelog

## [Unreleased]

### Features

- **desktop:** existing pending feature (#644)

## [0.10.13]

### Fixes

- **core:** released fix (#600)
`;
  const toRenamed = `# Changelog

## [0.10.14]

### Features

- **desktop:** existing pending feature (#644)
- **desktop:** new feature after rename (#645).

## [0.10.13]

### Fixes

- **core:** released fix (#600)
`;
  const renamedGrouped = buildRangeChangelogGroups(fromUnreleased, toRenamed, [
    { subject: 'feat(desktop): squash title (#645)', body: '' },
  ]);
  assert.deepEqual(renamedGrouped.groups.Features, [
    '- **desktop:** new feature after rename (#645).',
  ]);

  // Inserting a new Unreleased above 0.10.13 should NOT suppress matching text from 0.10.13.
  const fromReleased = `# Changelog

## [0.10.13]

### Fixes

- **deps:** update dependencies ([#600](https://github.com/AirSodaz/sona/pull/600))
`;
  const toNewUnreleased = `# Changelog

## [Unreleased]

### Fixes

- **deps:** update dependencies ([#600](https://github.com/AirSodaz/sona/pull/600))

## [0.10.13]

### Fixes

- **deps:** update dependencies ([#600](https://github.com/AirSodaz/sona/pull/600))
`;
  const newUnreleasedGrouped = buildRangeChangelogGroups(fromReleased, toNewUnreleased, [
    { subject: 'fix(deps): commit title (#600)', body: '' },
  ]);
  assert.deepEqual(newUnreleasedGrouped.groups.Fixes, [
    '- **deps:** update dependencies ([#600](https://github.com/AirSodaz/sona/pull/600))',
  ]);

  // Non-semver preamble heading like "## Notes" must not stop activeVersionOnly before "## [0.10.14]".
  const withPreamble = `# Changelog

## Notes

Some release notes intro.

## [0.10.14]

### Fixes

- **media:** preamble-safe fix (#650)
`;
  assert.deepEqual(extractAddedChangelogEntries('# Changelog\n', withPreamble), [
    { section: 'Fixes', bullet: '- **media:** preamble-safe fix (#650)' },
  ]);
});
