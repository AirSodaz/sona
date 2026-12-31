import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  composeThreePanelSheet,
  computeRegionDiff,
  decodePng,
  diffImages,
  encodePng,
} from './lib/png-diff.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const outDir = path.join(__dirname, 'out');
const refDir = path.join(outDir, 'ref');
const gpuiDir = path.join(outDir, 'gpui');
const sheetsDir = path.join(outDir, 'sheets');

const manifest = JSON.parse(fs.readFileSync(path.join(__dirname, 'scenes.json'), 'utf-8'));

function parseArgs(argv) {
  const args = { wave: null, scene: null, failOnGate: false };
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === '--wave' && argv[i + 1]) args.wave = Number(argv[++i]);
    else if (argv[i] === '--scene' && argv[i + 1]) args.scene = argv[++i];
    else if (argv[i] === '--fail-on-gate') args.failOnGate = true;
  }
  return args;
}

function escapeHtml(str) {
  return String(str)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
}

function buildHtmlReport(summary) {
  const rows = summary.results
    .map((r) => {
      const badgeClass =
        r.status === 'pass' ? 'pass' : r.status === 'missing' ? 'missing' : 'fail';
      const regionBadges = Object.entries(r.regions || {})
        .map(
          ([k, v]) =>
            `<span class="region-pill">${escapeHtml(k)}: <b>${v.diffPercent.toFixed(2)}%</b></span>`
        )
        .join(' ');
      const sheetRel = `sheets/${r.id}.png`;
      const refRel = `ref/${r.id}.png`;
      const gpuiRel = `gpui/${r.id}.png`;
      return `
      <article class="card ${badgeClass}" data-wave="${r.wave}" data-status="${r.status}">
        <header class="card-head">
          <div>
            <span class="wave-tag">Wave ${r.wave}</span>
            <strong>${escapeHtml(r.id)}</strong>
            <span class="meta">${escapeHtml(r.theme)} · ${escapeHtml(r.locale)} · ${r.width || 0}×${r.height || 0}</span>
          </div>
          <div class="score">
            <span class="badge ${badgeClass}">${r.status === 'missing' ? 'MISSING' : `${r.diffPercent.toFixed(2)}%`}</span>
          </div>
        </header>
        <div class="regions">${regionBadges || '<span class="meta">No DOM regions matched</span>'}</div>
        ${
          r.status === 'missing'
            ? `<p class="missing-note">${escapeHtml(r.error || 'Screenshot missing')}</p>`
            : `<div class="preview">
                 <a href="${sheetRel}" target="_blank"><img loading="lazy" src="${sheetRel}" alt="${escapeHtml(r.id)} 3-panel diff" /></a>
                 <div class="links">
                   <a href="${refRel}" target="_blank">Tauri Ref</a>
                   <a href="${gpuiRel}" target="_blank">GPUI Actual</a>
                   <a href="${sheetRel}" target="_blank">3-Panel Sheet</a>
                 </div>
               </div>`
        }
      </article>`;
    })
    .join('\n');

  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<title>Sona GPUI Visual Parity Report</title>
<style>
  :root { font-family: "Segoe UI Variable Text", "Segoe UI", sans-serif; color: #37352f; background: #faf9f7; }
  body { margin: 0; padding: 24px; max-width: 1680px; margin-inline: auto; }
  h1 { margin: 0 0 8px; font-size: 22px; }
  .summary-bar { display: flex; gap: 16px; flex-wrap: wrap; margin: 16px 0 24px; padding: 14px 18px; background: #fff; border: 1px solid rgba(55,53,47,.1); border-radius: 12px; }
  .stat { font-size: 13px; color: #787774; }
  .stat b { font-size: 18px; color: #37352f; display: block; }
  .filters { display: flex; gap: 8px; margin-bottom: 18px; }
  .filters button { padding: 6px 12px; border-radius: 8px; border: 1px solid rgba(55,53,47,.16); background: #fff; cursor: pointer; font-size: 13px; }
  .filters button.active { background: #2f2f2f; color: #fff; border-color: #2f2f2f; }
  .grid { display: flex; flex-direction: column; gap: 16px; }
  .card { background: #fff; border: 1px solid rgba(55,53,47,.1); border-radius: 12px; padding: 14px 16px; }
  .card-head { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  .wave-tag { background: #f3f3f2; padding: 2px 8px; border-radius: 6px; font-size: 11px; margin-right: 6px; }
  .meta { font-size: 12px; color: #787774; margin-left: 8px; }
  .badge { padding: 3px 10px; border-radius: 999px; font-size: 12px; font-weight: 600; }
  .badge.pass { background: rgba(78,160,103,.15); color: #2d7a46; }
  .badge.fail { background: rgba(224,62,62,.14); color: #b91c1c; }
  .badge.missing { background: rgba(223,171,1,.18); color: #8a6400; }
  .regions { display: flex; gap: 6px; flex-wrap: wrap; margin: 10px 0; }
  .region-pill { font-size: 11px; background: #f7f6f3; border: 1px solid rgba(55,53,47,.08); padding: 2px 8px; border-radius: 6px; }
  .preview img { width: 100%; border-radius: 8px; border: 1px solid rgba(55,53,47,.09); display: block; }
  .links { display: flex; gap: 14px; margin-top: 8px; font-size: 12px; }
  .links a { color: #0b6e99; text-decoration: none; }
</style>
</head>
<body>
  <h1>Sona GPUI vs Tauri — Visual Parity Report</h1>
  <div class="summary-bar">
    <div class="stat">Total Scenes<b>${summary.total}</b></div>
    <div class="stat">Passed (&lt;${summary.gate.maxDiffPercent}%)<b>${summary.passed}</b></div>
    <div class="stat">Failed<b>${summary.failed}</b></div>
    <div class="stat">Missing<b>${summary.missing}</b></div>
    <div class="stat">Average Diff %<b>${summary.averageDiffPercent.toFixed(2)}%</b></div>
    <div class="stat">Max Diff %<b>${summary.maxDiffPercent.toFixed(2)}%</b></div>
    <div class="stat">Generated<b>${escapeHtml(summary.generatedAt)}</b></div>
  </div>
  <div class="filters">
    <button class="active" onclick="filterCards('all', this)">All</button>
    <button onclick="filterCards('fail', this)">Failed Only</button>
    <button onclick="filterCards('pass', this)">Passed Only</button>
  </div>
  <section class="grid" id="cards">${rows}</section>
  <script>
    function filterCards(mode, btn) {
      document.querySelectorAll('.filters button').forEach(b => b.classList.remove('active'));
      btn.classList.add('active');
      document.querySelectorAll('.card').forEach(c => {
        c.style.display = (mode === 'all' || c.dataset.status === mode) ? '' : 'none';
      });
    }
  </script>
</body>
</html>`;
}

function main() {
  const args = parseArgs(process.argv.slice(2));
  fs.mkdirSync(sheetsDir, { recursive: true });

  const scenes = manifest.scenes.filter((s) => {
    if (args.scene && s.id !== args.scene) return false;
    if (args.wave !== null && s.wave !== args.wave) return false;
    return true;
  });

  const gate = manifest.gate;
  const results = [];

  for (const scene of scenes) {
    const refPath = path.join(refDir, `${scene.id}.png`);
    const gpuiPath = path.join(gpuiDir, `${scene.id}.png`);
    const specPath = path.join(refDir, `${scene.id}.spec.json`);

    if (!fs.existsSync(refPath) || !fs.existsSync(gpuiPath)) {
      results.push({
        id: scene.id,
        wave: scene.wave,
        theme: scene.theme,
        locale: scene.locale,
        status: 'missing',
        diffPercent: 100,
        error: !fs.existsSync(refPath)
          ? `Missing Tauri ref: ${refPath}`
          : `Missing GPUI capture: ${gpuiPath}`,
      });
      continue;
    }

    const refImg = decodePng(fs.readFileSync(refPath));
    const gpuiImg = decodePng(fs.readFileSync(gpuiPath));
    const diff = diffImages(refImg, gpuiImg, {
      threshold: gate.pixelmatchThreshold,
      includeAA: gate.includeAA,
    });

    const sheet = composeThreePanelSheet(diff.normalizedRef, diff.normalizedActual, diff.diffImage);
    fs.writeFileSync(path.join(sheetsDir, `${scene.id}.png`), encodePng(sheet.width, sheet.height, sheet.data));

    const regionResults = {};
    if (fs.existsSync(specPath)) {
      const spec = JSON.parse(fs.readFileSync(specPath, 'utf-8'));
      for (const [name, node] of Object.entries(spec.regions || {})) {
        if (node?.rect?.width > 0 && node?.rect?.height > 0) {
          regionResults[name] = computeRegionDiff(
            diff.normalizedRef,
            diff.normalizedActual,
            node.rect,
            { threshold: gate.pixelmatchThreshold, includeAA: gate.includeAA }
          );
        }
      }
    }

    const passed = !diff.sizeMismatch && diff.diffPercent < gate.maxDiffPercent;
    results.push({
      id: scene.id,
      wave: scene.wave,
      theme: scene.theme,
      locale: scene.locale,
      status: passed ? 'pass' : 'fail',
      width: diff.width,
      height: diff.height,
      sizeMismatch: diff.sizeMismatch,
      diffPixels: diff.diffPixels,
      aaPixels: diff.aaPixels,
      totalPixels: diff.totalPixels,
      diffPercent: diff.diffPercent,
      regions: regionResults,
    });
  }

  // Sort worst diffs first for rapid triage
  results.sort((a, b) => b.diffPercent - a.diffPercent);

  const compared = results.filter((r) => r.status !== 'missing');
  const passed = results.filter((r) => r.status === 'pass').length;
  const failed = results.filter((r) => r.status === 'fail').length;
  const missing = results.filter((r) => r.status === 'missing').length;
  const averageDiffPercent =
    compared.length > 0
      ? Number((compared.reduce((acc, r) => acc + r.diffPercent, 0) / compared.length).toFixed(3))
      : 0;
  const maxDiffPercent =
    compared.length > 0 ? Math.max(...compared.map((r) => r.diffPercent)) : 0;

  const summary = {
    generatedAt: new Date().toISOString(),
    gate,
    total: results.length,
    passed,
    failed,
    missing,
    averageDiffPercent,
    maxDiffPercent,
    results,
  };

  fs.writeFileSync(path.join(outDir, 'summary.json'), JSON.stringify(summary, null, 2));
  fs.writeFileSync(path.join(outDir, 'report.html'), buildHtmlReport(summary));

  console.log(
    `[compare] Compared ${compared.length}/${results.length} scenes | pass=${passed} fail=${failed} missing=${missing} | avg=${averageDiffPercent.toFixed(2)}% max=${maxDiffPercent.toFixed(2)}%`
  );
  for (const r of results.slice(0, 12)) {
    const tag = r.status.toUpperCase().padEnd(7);
    console.log(`  [${tag}] ${r.id.padEnd(36)} ${r.diffPercent.toFixed(2)}%`);
  }

  if (args.failOnGate && (failed > 0 || missing > 0)) {
    process.exit(1);
  }
}

main();
