import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { validateMarkdown } from './markdown-rules.js';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const navigationFiles = ['AGENTS.md', 'docs/agent-map.md'];

function findIgnoredTargets(resolvedPaths) {
  if (resolvedPaths.length === 0 || !fs.existsSync(path.join(repoRoot, '.git'))) {
    return new Set();
  }
  const relativePaths = [...new Set(resolvedPaths.map((p) => path.relative(repoRoot, p).split(path.sep).join('/')))];
  const result = spawnSync('git', ['check-ignore', '--stdin', '-z'], {
    cwd: repoRoot,
    input: `${relativePaths.join('\0')}\0`,
    encoding: 'utf8',
  });
  if (result.error || (result.status !== 0 && result.status !== 1)) {
    return new Set();
  }
  return new Set(result.stdout.split('\0').filter(Boolean));
}

for (const relativePath of navigationFiles) {
  test(`${relativePath} has valid Markdown and working local navigation links`, () => {
    const documentPath = path.join(repoRoot, relativePath);
    const content = fs.readFileSync(documentPath, 'utf8');
    assert.deepEqual(validateMarkdown(content, relativePath), []);

    const links = [...content.matchAll(/\[[^\]\n]+\]\(([^)\n]+)\)/gu)];
    assert.ok(links.length > 0, `${relativePath} should link to repository sources`);

    const resolvedTargets = [];
    for (const [, destination] of links) {
      if (/^[a-z][a-z0-9+.-]*:/iu.test(destination)) {
        continue;
      }
      const [targetPath, fragment] = destination.split('#');
      const resolvedPath = targetPath
        ? path.resolve(path.dirname(documentPath), decodeURIComponent(targetPath))
        : documentPath;
      const context = `${relativePath} -> ${destination}`;
      assert.ok(fs.existsSync(resolvedPath), `Missing navigation target: ${context}`);
      resolvedTargets.push({ context, resolvedPath });
      if (!fragment) {
        continue;
      }

      assert.equal(path.extname(resolvedPath), '.md', context);
      const target = fs.readFileSync(resolvedPath, 'utf8');
      // Navigation headings use plain English words. Architecture also supplies explicit IDs.
      const headings = [...target.matchAll(/^#{1,6} (.+)$/gmu)].map(([, heading]) =>
        heading.trim().toLowerCase().replaceAll(' ', '-')
      );
      const explicitIds = [...target.matchAll(/<a id="([^"]+)"><\/a>/gu)].map(
        ([, id]) => id
      );
      assert.ok(
        [...headings, ...explicitIds].includes(decodeURIComponent(fragment)),
        `Missing navigation section: ${context}`
      );
    }

    const ignoredTargets = findIgnoredTargets(resolvedTargets.map((entry) => entry.resolvedPath));
    for (const { context, resolvedPath } of resolvedTargets) {
      const repoRelative = path.relative(repoRoot, resolvedPath).split(path.sep).join('/');
      assert.ok(
        !ignoredTargets.has(repoRelative),
        `Navigation target is git-ignored and will be missing in CI: ${context}`
      );
    }
  });
}
