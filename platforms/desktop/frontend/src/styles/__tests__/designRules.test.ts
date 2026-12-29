import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const srcDir = path.resolve(__dirname, '../..');

function walkFiles(dir: string, exts: RegExp): string[] {
  const results: string[] = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const fullPath = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === '__tests__' || entry.name === 'node_modules') {
        continue;
      }
      results.push(...walkFiles(fullPath, exts));
    } else if (exts.test(entry.name)) {
      results.push(fullPath);
    }
  }
  return results;
}

const ALLOWED_TITLE_PROP_COMPONENTS = new Set([
  'Modal',
  'PanelModal',
  'SettingsItem',
  'SettingsSection',
  'SettingsPageHeader',
  'RailItemContent',
  'ToolHeroHeader',
  'EmptyState',
  'ConfirmDialog',
  'SectionCard',
  'NotificationSection',
  'QueueGroup',
  'TrendCard',
  'UsageBreakdown',
  'SettingsAccordion',
  'SettingsLocationCard',
  'FeatureCard',
  'TranscriptWorkbench',
  'StorageCategoryCard',
  'QuickStartCard',
  'UsageMetric',
]);

describe('Desktop Design System Rules Guardrails', () => {
  it('forbids legacy data-tooltip attributes in source files', () => {
    const sourceFiles = walkFiles(srcDir, /\.(ts|tsx|css)$/);
    const violations: string[] = [];

    for (const file of sourceFiles) {
      const content = fs.readFileSync(file, 'utf-8');
      const lines = content.split('\n');
      for (let i = 0; i < lines.length; i++) {
        if (lines[i].includes('data-tooltip')) {
          violations.push(`${path.relative(srcDir, file)}:${i + 1}`);
        }
      }
    }

    expect(violations).toEqual([]);
  });

  it('forbids native HTML title attributes on intrinsic elements and Button/IconButton primitives', () => {
    const tsxFiles = walkFiles(srcDir, /\.tsx$/);
    const violations: string[] = [];

    for (const file of tsxFiles) {
      const lines = fs.readFileSync(file, 'utf-8').split('\n');
      for (let i = 0; i < lines.length; i++) {
        const line = lines[i];
        const inlineMatch = line.match(
          /<([a-z][a-zA-Z0-9]*|Button|IconButton|SplitButton)\b[^>]*\btitle=/
        );
        if (inlineMatch) {
          violations.push(`${path.relative(srcDir, file)}:${i + 1} (<${inlineMatch[1]}>)`);
          continue;
        }
        if (/^\s*title=/.test(line)) {
          // Walk back to the enclosing JSX opening tag, ignoring nested icon props like icon={<Foo />}
          let tag = '';
          let braceDepth = 0;
          for (let j = i - 1; j >= Math.max(0, i - 25); j--) {
            const prev = lines[j];
            for (let k = prev.length - 1; k >= 0; k--) {
              if (prev[k] === '}') braceDepth++;
              else if (prev[k] === '{') braceDepth--;
            }
            if (braceDepth <= 0) {
              const tagMatch = prev.match(/^\s*<([a-zA-Z0-9_]+)(?:\s|$)/);
              if (tagMatch) {
                tag = tagMatch[1];
                break;
              }
            }
          }
          if (tag && !ALLOWED_TITLE_PROP_COMPONENTS.has(tag)) {
            violations.push(`${path.relative(srcDir, file)}:${i + 1} (<${tag}>)`);
          }
        }
      }
    }

    expect(violations).toEqual([]);
  });

  it('forbids non-primary solid black backgrounds and legacy blue/purple fallbacks in CSS', () => {
    const cssFiles = walkFiles(srcDir, /\.css$/).filter(
      (file) => path.basename(file) !== 'tokens.css'
    );
    const forbiddenColorRe =
      /(#646cff|#0a84ff|#007aff|#6366f1|#60a5fa|#4a9eff|#2563eb|#2b7fff|--color-accent-blue|background(?:-color)?:\s*var\(--color-(?:accent-primary|primary)(?:,|\)))/i;

    const violations: string[] = [];
    for (const file of cssFiles) {
      const lines = fs.readFileSync(file, 'utf-8').split('\n');
      for (let i = 0; i < lines.length; i++) {
        if (forbiddenColorRe.test(lines[i])) {
          violations.push(`${path.relative(srcDir, file)}:${i + 1}: ${lines[i].trim()}`);
        }
      }
    }

    expect(violations).toEqual([]);
  });

  it('enforces desktop text-selection baseline and editable/code whitelist in base.css', () => {
    const baseCss = fs.readFileSync(path.join(srcDir, 'styles/base.css'), 'utf-8');

    const bodyMatch = baseCss.match(/body\s*\{([^}]*)\}/);
    expect(bodyMatch, 'base.css should define a body rule').not.toBeNull();
    const bodyBlock = bodyMatch?.[1] ?? '';
    expect(bodyBlock).toMatch(/(?:^|;|\s)user-select:\s*none\s*;/);
    expect(bodyBlock).toMatch(/-webkit-user-select:\s*none\s*;/);
    expect(bodyBlock).toMatch(/cursor:\s*default\s*;/);

    const imgMatch = baseCss.match(/img\s*\{([^}]*)\}/);
    expect(imgMatch, 'base.css should disable dragging on img').not.toBeNull();
    expect(imgMatch?.[1] ?? '').toMatch(/-webkit-user-drag:\s*none\s*;/);

    const allowRuleMatch = baseCss.match(/([^{}]*textarea[^{}]*)\{([^}]*)\}/s);
    expect(allowRuleMatch, 'base.css should whitelist editable and code elements').not.toBeNull();
    const selector = allowRuleMatch?.[1] ?? '';
    const declarations = allowRuleMatch?.[2] ?? '';
    expect(selector).toContain('[contenteditable="true"]');
    expect(selector).toContain('code');
    expect(selector).toContain('pre');
    expect(declarations).toMatch(/(?:^|;|\s)user-select:\s*text\s*;/);
    expect(declarations).toMatch(/-webkit-user-select:\s*text\s*;/);
    expect(declarations).toMatch(/cursor:\s*text\s*;/);
  });

  it('pairs user-select: text|all declarations with -webkit-user-select in CSS', () => {
    const cssFiles = walkFiles(srcDir, /\.css$/);
    const violations: string[] = [];
    const blockRe = /([^{}]+)\{([^{}]*)\}/g;

    for (const file of cssFiles) {
      const content = fs.readFileSync(file, 'utf-8').replace(/\/\*[\s\S]*?\*\//g, '');
      for (const match of content.matchAll(blockRe)) {
        const selector = match[1].trim().replace(/\s+/g, ' ');
        const body = match[2];
        const selectMatch = body.match(/(?<![-\w])user-select:\s*(text|all)\b/);
        if (!selectMatch) {
          continue;
        }
        const expectedValue = selectMatch[1];
        const webkitRe = new RegExp(`-webkit-user-select:\\s*${expectedValue}\\b`);
        if (!webkitRe.test(body)) {
          violations.push(`${path.relative(srcDir, file)} -> ${selector}`);
        }
      }
    }

    expect(violations).toEqual([]);
  });

  it('disables scroll-edge elastic overscroll on scroll containers without trapping overflow: hidden elements', () => {
    const baseCss = fs
      .readFileSync(path.join(srcDir, 'styles/base.css'), 'utf-8')
      .replace(/\/\*[\s\S]*?\*\//g, '');
    const rootMatch = baseCss.match(/html,\s*body,\s*#root\s*\{([^}]*)\}/);
    expect(
      rootMatch,
      'base.css should declare overscroll-behavior on html, body, #root'
    ).not.toBeNull();
    expect(rootMatch?.[1] ?? '').toMatch(/(?:^|;|\s)overscroll-behavior:\s*none\s*;/);

    const universalMatch = baseCss.match(/(?:^|\n)\s*\*\s*\{([^}]*)\}/);
    expect(
      universalMatch?.[1] ?? '',
      'base.css must not put overscroll-behavior on * because it traps wheel scrolling over overflow: hidden cards in Chromium/WebView2'
    ).not.toMatch(/overscroll-behavior/);

    const cssFiles = walkFiles(srcDir, /\.css$/);
    const violations: string[] = [];
    const overscrollRe = /overscroll-behavior(?:-[xy])?:\s*([^;}\n]+)/i;
    const touchScrollRe = /-webkit-overflow-scrolling:\s*touch/i;

    for (const file of cssFiles) {
      const content = fs.readFileSync(file, 'utf-8').replace(/\/\*[\s\S]*?\*\//g, '');
      const lines = content.split('\n');
      for (let i = 0; i < lines.length; i++) {
        const overscrollMatch = lines[i].match(overscrollRe);
        if (
          (overscrollMatch && overscrollMatch[1].trim().toLowerCase() !== 'none') ||
          touchScrollRe.test(lines[i])
        ) {
          violations.push(`${path.relative(srcDir, file)}:${i + 1}: ${lines[i].trim()}`);
        }
      }
    }

    expect(violations).toEqual([]);
  });

  it('forbids fade/enter animations on desktop page and tab switches', () => {
    const settingsSharedCss = fs
      .readFileSync(path.join(srcDir, 'components/settings/SettingsShared.css'), 'utf-8')
      .replace(/\/\*[\s\S]*?\*\//g, '');
    const settingsTabMatch = settingsSharedCss.match(/\.settings-tab-container\s*\{([^}]*)\}/);
    expect(
      settingsTabMatch,
      'SettingsShared.css should define .settings-tab-container'
    ).not.toBeNull();
    expect(settingsTabMatch?.[1] ?? '').not.toMatch(/(?:^|;|\s)animation\s*:/);

    for (const relPath of [
      'components/settings/SettingsSubtitleTab.tsx',
      'components/settings/SettingsVocabularyTab.tsx',
    ]) {
      const content = fs.readFileSync(path.join(srcDir, relPath), 'utf-8');
      expect(content, `${relPath} should not animate tabpanel switches with fadeIn`).not.toMatch(
        /animation:\s*['"]fadeIn/
      );
    }
  });

  it('defines @keyframes spin only in styles/motion.css', () => {
    const cssFiles = walkFiles(srcDir, /\.css$/);
    const violations: string[] = [];

    for (const file of cssFiles) {
      const rel = path.relative(srcDir, file).replace(/\\/g, '/');
      if (rel === 'styles/motion.css') {
        continue;
      }
      const content = fs.readFileSync(file, 'utf-8').replace(/\/\*[\s\S]*?\*\//g, '');
      if (/@keyframes\s+spin\b/.test(content)) {
        violations.push(rel);
      }
    }

    expect(violations).toEqual([]);
  });

  it('forbids cross-file bare fadeIn animation references outside SettingsShared.css', () => {
    const cssFiles = walkFiles(srcDir, /\.css$/);
    const violations: string[] = [];

    for (const file of cssFiles) {
      const rel = path.relative(srcDir, file).replace(/\\/g, '/');
      if (rel === 'components/settings/SettingsShared.css') {
        continue;
      }
      const content = fs.readFileSync(file, 'utf-8').replace(/\/\*[\s\S]*?\*\//g, '');
      const hasLocalKeyframes = /@keyframes\s+fadeIn\b/.test(content);
      if (hasLocalKeyframes) {
        continue;
      }
      if (/animation(?:-name)?:\s*[^;]*\bfadeIn\b/.test(content)) {
        violations.push(rel);
      }
    }

    expect(violations).toEqual([]);
  });
});
