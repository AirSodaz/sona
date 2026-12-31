import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { generateRustTokens } from '../platforms/desktop/frontend/scripts/build-tokens.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..');

test('GPUI generated_tokens.rs stays in sync with frontend tokens.json', () => {
  const tokensJsonPath = path.join(
    repoRoot,
    'platforms/desktop/frontend/src/styles/tokens.json'
  );
  const generatedRsPath = path.join(
    repoRoot,
    'platforms/desktop-gpui/src/theme/generated_tokens.rs'
  );

  const tokens = JSON.parse(fs.readFileSync(tokensJsonPath, 'utf-8'));
  const expected = generateRustTokens(tokens);
  const actual = fs.readFileSync(generatedRsPath, 'utf-8');

  assert.equal(
    actual,
    expected,
    'platforms/desktop-gpui/src/theme/generated_tokens.rs is out of date; run `node platforms/desktop/frontend/scripts/build-tokens.mjs`'
  );
});
