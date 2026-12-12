import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { validateMarkdown } from './markdown-rules.js';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const navigationFiles = ['AGENTS.md', 'docs/agent-map.md'];

for (const relativePath of navigationFiles) {
  test(`${relativePath} has valid Markdown and working local navigation links`, () => {
    const documentPath = path.join(repoRoot, relativePath);
    const content = fs.readFileSync(documentPath, 'utf8');
    assert.deepEqual(validateMarkdown(content, relativePath), []);

    const links = [...content.matchAll(/\[[^\]\n]+\]\(([^)\n]+)\)/gu)];
    assert.ok(links.length > 0, `${relativePath} should link to repository sources`);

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
  });
}
