import { spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { buildTauriMockInitScript } from './fixtures/tauri-ipc-mock.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '../..');
const frontendDir = path.join(repoRoot, 'platforms/desktop/frontend');
const outRefDir = path.join(__dirname, 'out/ref');

const requireFromFrontend = createRequire(path.join(frontendDir, 'package.json'));
const { chromium } = requireFromFrontend('@playwright/test');

const scenesManifest = JSON.parse(fs.readFileSync(path.join(__dirname, 'scenes.json'), 'utf-8'));
const seed = JSON.parse(fs.readFileSync(path.join(__dirname, 'fixtures/seed.json'), 'utf-8'));

function parseArgs(argv) {
  const args = { wave: null, scene: null, port: 1420, headed: false };
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === '--wave' && argv[i + 1]) args.wave = Number(argv[++i]);
    else if (argv[i] === '--scene' && argv[i + 1]) args.scene = argv[++i];
    else if (argv[i] === '--port' && argv[i + 1]) args.port = Number(argv[++i]);
    else if (argv[i] === '--headed') args.headed = true;
  }
  return args;
}

function probeHttp(url) {
  return new Promise((resolve) => {
    const req = http.get(url, (res) => {
      res.resume();
      resolve(res.statusCode >= 200 && res.statusCode < 500);
    });
    req.on('error', () => resolve(false));
    req.setTimeout(1500, () => {
      req.destroy();
      resolve(false);
    });
  });
}

async function ensureViteServer(port) {
  const url = `http://localhost:${port}`;
  if (await probeHttp(url)) {
    return { url, stop: async () => {} };
  }
  const child = spawn(
    process.platform === 'win32' ? 'cmd.exe' : 'pnpm',
    process.platform === 'win32'
      ? ['/c', 'pnpm', 'run', 'dev', '--', '--port', String(port), '--strictPort']
      : ['run', 'dev', '--', '--port', String(port), '--strictPort'],
    {
      cwd: frontendDir,
      stdio: 'ignore',
      detached: false,
    }
  );
  const deadline = Date.now() + 45000;
  while (Date.now() < deadline) {
    if (await probeHttp(url)) {
      return {
        url,
        stop: async () => {
          if (process.platform === 'win32' && child.pid) {
            spawn('taskkill', ['/PID', String(child.pid), '/T', '/F'], { stdio: 'ignore' });
          } else {
            child.kill('SIGTERM');
          }
        },
      };
    }
    await new Promise((r) => setTimeout(r, 400));
  }
  child.kill();
  throw new Error(`Timed out waiting for Vite dev server on ${url}`);
}

function findBrowserExecutable() {
  const candidates = [
    'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe',
    'C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe',
    'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
  ];
  for (const exe of candidates) {
    if (fs.existsSync(exe)) return exe;
  }
  return undefined;
}

async function extractDomSpec(page) {
  return page.evaluate(() => {
    const selectors = {
      titlebar: '.app-header, header.app-header, [data-testid="app-header"]',
      modeSwitcher: '.mode-switcher, .tab-navigation, [role="tablist"]',
      leftRail: '.panel-left, .projects-rail, .tools-sidebar',
      mainCanvas: '.panel-right, .projects-main, .tools-detail-pane',
      playerBar: '.audio-player, .audio-player-bar',
      modal: '.settings-modal, .modal-content, .panel-modal, [role="dialog"]',
      popover: '.parameter-settings-popover, .project-selector-menu, .notification-panel, .context-menu-surface',
      overlay: '.caption-window, .voice-typing-overlay',
    };

    const serializeNode = (el) => {
      const r = el.getBoundingClientRect();
      const cs = getComputedStyle(el);
      return {
        tag: el.tagName.toLowerCase(),
        className: typeof el.className === 'string' ? el.className.slice(0, 120) : '',
        text: (el.textContent || '').trim().replace(/\s+/g, ' ').slice(0, 64),
        rect: {
          x: Math.round(r.x * 10) / 10,
          y: Math.round(r.y * 10) / 10,
          width: Math.round(r.width * 10) / 10,
          height: Math.round(r.height * 10) / 10,
        },
        style: {
          backgroundColor: cs.backgroundColor,
          color: cs.color,
          borderColor: cs.borderTopColor,
          borderWidth: cs.borderTopWidth,
          borderRadius: cs.borderRadius,
          fontSize: cs.fontSize,
          fontWeight: cs.fontWeight,
          lineHeight: cs.lineHeight,
          fontFamily: cs.fontFamily.split(',')[0]?.trim(),
          padding: cs.padding,
          gap: cs.gap,
          boxShadow: cs.boxShadow,
        },
      };
    };

    const regions = {};
    for (const [name, sel] of Object.entries(selectors)) {
      const el = document.querySelector(sel);
      if (el) {
        const r = el.getBoundingClientRect();
        if (r.width > 0 && r.height > 0) {
          regions[name] = serializeNode(el);
        }
      }
    }

    const controls = [];
    const interactive = document.querySelectorAll(
      'button, input, select, [role="tab"], [role="menuitem"], .tool-item, .project-rail-item, .settings-nav-item'
    );
    for (const el of interactive) {
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0 && r.x < window.innerWidth && r.y < window.innerHeight) {
        controls.push(serializeNode(el));
      }
      if (controls.length >= 60) break;
    }

    return {
      viewport: { width: window.innerWidth, height: window.innerHeight },
      theme: document.documentElement.dataset.theme || 'light',
      regions,
      controls,
    };
  });
}

async function applySceneState(page, scene) {
  // Let initial React hydration finish
  await page.waitForTimeout(450);

  // Set theme explicitly on root + configStore
  await page.evaluate((theme) => {
    document.documentElement.dataset.theme = theme;
  }, scene.theme);

  if (scene.mode === 'overlay') {
    await page.waitForTimeout(300);
    return;
  }

  // Switch primary mode via exposed runtime store
  await page.evaluate(
    ({ mode, substate, seedData }) => {
      const runtime = window.useTranscriptRuntimeStore?.getState?.();
      if (runtime?.setMode && ['create', 'projects', 'tools'].includes(mode)) {
        runtime.setMode(mode);
      }

      if (substate === 'batch-empty' || substate === 'batch-populated') {
        runtime?.setIngestionFocus?.('batch');
        if (substate === 'batch-populated') {
          const batch = window.useBatchQueueStore?.getState?.();
          if (batch?.setItems) {
            batch.setItems(seedData.batchQueue);
          }
        }
      } else if (substate === 'live-empty' || substate === 'live-recording') {
        runtime?.setIngestionFocus?.('live');
      }

      if (
        substate === 'transcript-populated' ||
        substate === 'transcript-search' ||
        substate === 'transcript-speaker-review' ||
        substate === 'transcript-summary' ||
        substate === 'transcript-version-diff'
      ) {
        const session = window.useTranscriptSessionStore?.getState?.();
        if (session?.setSegments) {
          session.setSegments(seedData.transcript.segments);
        }
      }

      if (substate === 'first-run-guide') {
        window.useOnboardingStore?.getState?.()?.reopen?.();
      }
      if (substate === 'error-dialog') {
        window.useDialogStore?.getState?.()?.showError?.({
          title: 'Transcription Engine Error',
          message: 'Failed to load ONNX model weights from disk.',
          detail: 'File not found: sensevoice-small/model.int8.onnx',
        });
      }
    },
    { mode: scene.mode, substate: scene.substate, seedData: seed }
  );

  // Trigger settings / modal / tool / popover states via real app events or clicks
  if (scene.substate.startsWith('settings-')) {
    const tabMap = {
      'settings-general': 'general',
      'settings-shortcuts': 'shortcuts',
      'settings-about': 'about',
      'settings-microphone': 'microphone',
      'settings-models': 'models',
      'settings-vocabulary': 'vocabulary',
      'settings-llm-service': 'llm_service',
      'settings-storage': 'storage',
      'settings-sync': 'sync',
      'settings-network': 'network',
    };
    const tab = tabMap[scene.substate] || 'general';
    await page.evaluate((targetTab) => {
      window.dispatchEvent(new CustomEvent('sona:open-settings-tab', { detail: { tab: targetTab } }));
    }, tab);
    await page.waitForTimeout(350);
  } else if (scene.substate === 'projects-dashboard-modal' || scene.substate === 'dashboard-modal') {
    await page.evaluate(() => {
      window.dispatchEvent(new CustomEvent('sona:open-dashboard', { detail: { tab: 'overview' } }));
    });
    await page.waitForTimeout(350);
  } else if (scene.substate === 'project-selector') {
    const trigger = page.locator('.project-selector-trigger, .project-selector-btn, header button').first();
    await trigger.click({ force: true }).catch(() => {});
  } else if (scene.substate === 'param-popover') {
    const pill = page.locator('.param-trigger-pill, .parameter-trigger, button:has-text("Auto")').first();
    await pill.click({ force: true }).catch(() => {});
  } else if (scene.substate === 'notifications-populated' || scene.substate === 'notifications-empty') {
    const bell = page.locator('.notification-trigger, [aria-label*="Notification" i]').first();
    await bell.click({ force: true }).catch(() => {});
  } else if (scene.substate === 'grid-populated') {
    await page.locator('[data-view="grid"], button[title*="Grid" i], button[aria-label*="Grid" i]').first().click({ force: true }).catch(() => {});
  } else if (scene.substate === 'table-populated') {
    await page.locator('[data-view="table"], button[title*="Table" i], button[aria-label*="Table" i]').first().click({ force: true }).catch(() => {});
  } else if (scene.mode === 'tools') {
    const toolIndexMap = {
      'live-subtitles': 0,
      'voice-typing': 1,
      'api-server': 2,
      automation: 3,
      'mcp-agents': 4,
      'sona-cli': 5,
      'media-server': 6,
    };
    const idx = toolIndexMap[scene.substate] ?? 0;
    const item = page.locator('.tools-sidebar button, .tool-nav-item').nth(idx);
    await item.click({ force: true }).catch(() => {});
  }

  await page.waitForTimeout(300);
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  fs.mkdirSync(outRefDir, { recursive: true });

  const scenes = scenesManifest.scenes.filter((s) => {
    if (args.scene && s.id !== args.scene) return false;
    if (args.wave !== null && s.wave !== args.wave) return false;
    return true;
  });

  if (scenes.length === 0) {
    console.error('No matching scenes found.');
    process.exit(1);
  }

  console.log(`[capture-tauri] Capturing ${scenes.length} reference scenes...`);
  const server = await ensureViteServer(args.port);
  const executablePath = findBrowserExecutable();
  const browser = await chromium.launch({
    headless: !args.headed,
    executablePath,
    args: ['--force-device-scale-factor=1', '--disable-lcd-text'],
  });

  try {
    for (const scene of scenes) {
      const vp = scene.viewport || scenesManifest.defaultViewport;
      const context = await browser.newContext({
        viewport: { width: vp.width, height: vp.height },
        deviceScaleFactor: vp.deviceScaleFactor || 1,
        colorScheme: scene.theme === 'dark' ? 'dark' : 'light',
        locale: scene.locale === 'zh' ? 'zh-CN' : scene.locale,
      });

      const initScript = buildTauriMockInitScript(seed, {
        theme: scene.theme,
        locale: scene.locale,
        onboardingPending: scene.substate === 'first-run-guide',
        emptyProjects: scene.substate === 'empty',
        windowLabel:
          scene.substate === 'caption-window'
            ? 'caption'
            : scene.substate === 'voice-typing'
              ? 'voice-typing'
              : 'main',
      });
      await context.addInitScript(initScript);

      const page = await context.newPage();
      page.on('pageerror', (err) => console.error(`  [pageerror:${scene.id}]`, err.message));
      page.on('console', (msg) => {
        if (msg.type() === 'error') {
          console.error(`  [console.error:${scene.id}]`, msg.text());
        }
      });
      const query =
        scene.substate === 'caption-window'
          ? '?window=caption'
          : scene.substate === 'voice-typing'
            ? '?window=voice-typing'
            : '';

      await page.goto(`${server.url}/${query}`, { waitUntil: 'networkidle' });
      const readySel =
        scene.mode === 'overlay'
          ? '#root > *'
          : '.app-header, header, .panel-left, .mode-switcher';
      await page.waitForSelector(readySel, { timeout: 15000 }).catch(() => {});
      await applySceneState(page, scene);

      const pngPath = path.join(outRefDir, `${scene.id}.png`);
      const specPath = path.join(outRefDir, `${scene.id}.spec.json`);
      await page.screenshot({ path: pngPath, animations: 'disabled' });
      const spec = await extractDomSpec(page);
      fs.writeFileSync(specPath, JSON.stringify({ scene, ...spec }, null, 2));
      console.log(`  [ref] ${scene.id} (${vp.width}x${vp.height})`);

      await context.close();
    }
  } finally {
    await browser.close();
    await server.stop();
  }
}

main().catch((err) => {
  console.error('[capture-tauri] Fatal error:', err);
  process.exit(1);
});
