import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  composeThreePanelSheet,
  computeRegionDiff,
  decodePng,
  diffImages,
  encodePng,
} from '../tools/visual-parity/lib/png-diff.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..');

test('visual-parity scenes.json manifest is valid and has unique scene ids', () => {
  const manifestPath = path.join(repoRoot, 'tools/visual-parity/scenes.json');
  const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf-8'));

  assert.ok(Array.isArray(manifest.scenes) && manifest.scenes.length >= 48);
  const seen = new Set();
  for (const scene of manifest.scenes) {
    assert.ok(scene.id && typeof scene.id === 'string');
    assert.ok(!seen.has(scene.id), `Duplicate scene id: ${scene.id}`);
    seen.add(scene.id);
    assert.ok(scene.wave >= 1 && scene.wave <= 6);
    assert.ok(['light', 'dark'].includes(scene.theme));
  }
});

test('pure-Node PNG codec, diffImages, region diff, and 3-panel composition roundtrip cleanly', () => {
  const w = 16;
  const h = 12;
  const imgA = new Uint8Array(w * h * 4);
  const imgB = new Uint8Array(w * h * 4);
  for (let i = 0; i < w * h; i++) {
    imgA[i * 4] = 240;
    imgA[i * 4 + 1] = 238;
    imgA[i * 4 + 2] = 234;
    imgA[i * 4 + 3] = 255;

    imgB[i * 4] = 240;
    imgB[i * 4 + 1] = 238;
    imgB[i * 4 + 2] = 234;
    imgB[i * 4 + 3] = 255;
  }

  // Paint a solid 4x4 red block in imgB (definitely not AA)
  for (let y = 2; y < 6; y++) {
    for (let x = 2; x < 6; x++) {
      const p = (y * w + x) * 4;
      imgB[p] = 220;
      imgB[p + 1] = 30;
      imgB[p + 2] = 30;
    }
  }

  const decodedA = decodePng(encodePng(w, h, imgA));
  const decodedB = decodePng(encodePng(w, h, imgB));
  assert.equal(decodedA.width, w);
  assert.equal(decodedA.height, h);

  const identical = diffImages(decodedA, decodedA);
  assert.equal(identical.diffPixels, 0);
  assert.equal(identical.diffPercent, 0);

  const diff = diffImages(decodedA, decodedB, { includeAA: false, threshold: 0.1 });
  assert.ok(diff.diffPixels > 0, 'Expected solid red block to register diff pixels');

  const reg = computeRegionDiff(decodedA, decodedB, { x: 8, y: 0, width: 8, height: 12 });
  assert.equal(reg.diffPixels, 0, 'Unmodified right half should have 0 diff pixels');

  const sheet = composeThreePanelSheet(decodedA, decodedB, diff.diffImage);
  assert.equal(sheet.width, w * 3 + 16);
  assert.equal(sheet.height, h);
});
