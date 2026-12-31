import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const stylesDir = path.resolve(__dirname, '../src/styles');
const tokensJsonPath = path.join(stylesDir, 'tokens.json');
const tokensCssPath = path.join(stylesDir, 'tokens.css');
const tokensTsPath = path.join(stylesDir, 'tokens.ts');
const gpuiGeneratedTokensPath = path.resolve(
  __dirname,
  '../../../desktop-gpui/src/theme/generated_tokens.rs'
);

const camelToKebab = (str) => str.replace(/[A-Z]/g, (m) => `-${m.toLowerCase()}`);
const camelToSnake = (str) => str.replace(/[A-Z]/g, (m) => `_${m.toLowerCase()}`);

function parseColorToRgba(raw, varMap) {
  const s = String(raw).trim();
  if (s === 'transparent' || s === 'none') {
    return [0, 0, 0, 0];
  }
  if (s === 'white') {
    return [255, 255, 255, 1];
  }
  if (s === 'black') {
    return [0, 0, 0, 1];
  }
  const varMatch = /^var\((--[a-z0-9-]+)\)$/i.exec(s);
  if (varMatch) {
    const resolved = varMap.get(varMatch[1]);
    if (!resolved) {
      throw new Error(`Unresolved CSS variable in tokens.json: ${varMatch[1]}`);
    }
    return parseColorToRgba(resolved, varMap);
  }
  if (s.startsWith('#')) {
    const hex = s.slice(1);
    if (hex.length === 6) {
      return [
        Number.parseInt(hex.slice(0, 2), 16),
        Number.parseInt(hex.slice(2, 4), 16),
        Number.parseInt(hex.slice(4, 6), 16),
        1,
      ];
    }
    if (hex.length === 8) {
      return [
        Number.parseInt(hex.slice(0, 2), 16),
        Number.parseInt(hex.slice(2, 4), 16),
        Number.parseInt(hex.slice(4, 6), 16),
        Number.parseInt(hex.slice(6, 8), 16) / 255,
      ];
    }
  }
  const rgbaMatch =
    /^rgba?\(\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)(?:\s*,\s*(\d+(?:\.\d+)?))?\s*\)$/i.exec(
      s
    );
  if (rgbaMatch) {
    return [
      Math.round(Number(rgbaMatch[1])),
      Math.round(Number(rgbaMatch[2])),
      Math.round(Number(rgbaMatch[3])),
      rgbaMatch[4] === undefined ? 1 : Number(rgbaMatch[4]),
    ];
  }
  if (s.startsWith('color-mix(')) {
    const inner = s.slice('color-mix('.length, -1).trim();
    const parts = splitTopLevelCommas(inner);
    if (parts.length === 3) {
      const parsePart = (part) => {
        const pctMatch = /^(.*?)\s+(\d+(?:\.\d+)?)%$/.exec(part.trim());
        if (pctMatch) {
          return {
            color: parseColorToRgba(pctMatch[1], varMap),
            weight: Number(pctMatch[2]) / 100,
          };
        }
        return { color: parseColorToRgba(part.trim(), varMap), weight: null };
      };
      const a = parsePart(parts[1]);
      const b = parsePart(parts[2]);
      const wa = a.weight ?? (b.weight !== null ? 1 - b.weight : 0.5);
      const wb = b.weight ?? 1 - wa;
      const alpha = a.color[3] * wa + b.color[3] * wb;
      if (alpha <= 0) {
        return [0, 0, 0, 0];
      }
      const mixChannel = (i) =>
        Math.round((a.color[i] * a.color[3] * wa + b.color[i] * b.color[3] * wb) / alpha);
      return [mixChannel(0), mixChannel(1), mixChannel(2), Math.min(1, Math.max(0, alpha))];
    }
  }
  if (s.startsWith('linear-gradient(')) {
    const inner = s.slice('linear-gradient('.length, -1);
    const parts = splitTopLevelCommas(inner);
    // Extract first color stop (after optional angle)
    const firstStop = (parts[1] ?? parts[0]).trim().replace(/\s+\d+%$/, '');
    return parseColorToRgba(firstStop, varMap);
  }
  throw new Error(`Unsupported color expression in tokens.json: ${s}`);
}

function splitTopLevelCommas(str) {
  const out = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < str.length; i++) {
    const ch = str[i];
    if (ch === '(') depth++;
    else if (ch === ')') depth--;
    else if (ch === ',' && depth === 0) {
      out.push(str.slice(start, i).trim());
      start = i + 1;
    }
  }
  out.push(str.slice(start).trim());
  return out;
}

function resolveVarsInString(str, varMap) {
  let prev = str;
  for (let pass = 0; pass < 6; pass++) {
    const next = prev.replace(
      /var\((--[a-z0-9-]+)\)/gi,
      (_, name) => varMap.get(name) ?? `var(${name})`
    );
    if (next === prev) break;
    prev = next;
  }
  return prev;
}

function rgbaToU32Hex([r, g, b, a]) {
  const clamp = (n) => Math.max(0, Math.min(255, Math.round(n)));
  const hex = (n) => clamp(n).toString(16).padStart(2, '0');
  return `0x${hex(r)}${hex(g)}${hex(b)}${hex(a * 255)}`;
}

function parsePx(raw) {
  const s = String(raw).trim();
  if (s.endsWith('rem')) {
    return Number.parseFloat(s) * 16;
  }
  if (s.endsWith('px')) {
    return Number.parseFloat(s);
  }
  return Number.parseFloat(s);
}

function parseDropShadows(raw, varMap) {
  const resolved = resolveVarsInString(raw, varMap);
  const layers = splitTopLevelCommas(resolved);
  const out = [];
  for (const layer of layers) {
    let trimmed = layer.trim();
    if (!trimmed || trimmed === 'none') {
      continue;
    }
    let inset = false;
    if (trimmed.startsWith('inset ')) {
      inset = true;
      trimmed = trimmed.slice('inset '.length).trim();
    }
    const tokens = [];
    let depth = 0;
    let cur = '';
    for (const ch of trimmed) {
      if (ch === '(') depth++;
      else if (ch === ')') depth--;
      if (/\s/.test(ch) && depth === 0) {
        if (cur) {
          tokens.push(cur);
          cur = '';
        }
      } else {
        cur += ch;
      }
    }
    if (cur) tokens.push(cur);
    const nums = [];
    let colorToken = null;
    for (const tok of tokens) {
      if (tok === 'inset') {
        inset = true;
      } else if (/^-?\d+(?:\.\d+)?(?:px)?$/.test(tok)) {
        nums.push(Number.parseFloat(tok));
      } else {
        colorToken = tok;
      }
    }
    if (colorToken && nums.length >= 2) {
      const [ox = 0, oy = 0, blur = 0, spread = 0] = nums;
      const rgba = parseColorToRgba(colorToken, varMap);
      out.push({ ox, oy, blur, spread, inset, hex: rgbaToU32Hex(rgba) });
    }
  }
  return out;
}

function formatF32(n) {
  const rounded = Math.round(n * 1000) / 1000;
  return Number.isInteger(rounded) ? `${rounded}.0` : `${rounded}`;
}

function buildVarMapForMode(tokens, mode) {
  const map = new Map();
  for (const [section, entries] of Object.entries(tokens.global)) {
    const prefix = prefixMap[section];
    if (!prefix) continue;
    for (const [k, v] of Object.entries(entries)) {
      map.set(`${prefix}${camelToKebab(k)}`, v);
    }
  }
  for (const [section, entries] of Object.entries(tokens.theme.light)) {
    const prefix = prefixMap[section];
    if (!prefix) continue;
    for (const [k, v] of Object.entries(entries)) {
      map.set(`${prefix}${camelToKebab(k)}`, v);
    }
  }
  if (mode === 'dark') {
    for (const [section, entries] of Object.entries(tokens.theme.dark)) {
      const prefix = prefixMap[section];
      if (!prefix) continue;
      for (const [k, v] of Object.entries(entries)) {
        map.set(`${prefix}${camelToKebab(k)}`, v);
      }
    }
  }
  return map;
}

function renderRustShadowSlice(shadows) {
  if (shadows.length === 0) return '&[]';
  const items = shadows.map(
    (s) =>
      `ShadowSpec { offset_x: ${formatF32(s.ox)}, offset_y: ${formatF32(s.oy)}, blur: ${formatF32(s.blur)}, spread: ${formatF32(s.spread)}, inset: ${s.inset ? 'true' : 'false'}, color_rgba: ${s.hex} }`
  );
  return `&[\n            ${items.join(',\n            ')},\n        ]`;
}

function generateRustTokens(tokens) {
  const lightVars = buildVarMapForMode(tokens, 'light');
  const darkVars = buildVarMapForMode(tokens, 'dark');

  const colorKeys = [
    'bgPrimary',
    'bgSecondary',
    'bgTertiary',
    'bgElevated',
    'bgHover',
    'bgActive',
    'bgSubtle',
    'bgSecondarySoft',
    'bgInput',
    'accentPrimary',
    'accentSecondary',
    'accentGlow',
    'accentPurple',
    'textPrimary',
    'textSecondary',
    'textTertiary',
    'textMuted',
    'textDisabled',
    'switchChecked',
    'border',
    'borderHover',
    'borderSubtle',
    'brand',
    'brandLight',
    'brandGlow',
    'recordingGlow',
    'info',
    'infoText',
    'channelCi',
    'channelDev',
    'chartPrimary',
    'chartSecondary',
    'chartTertiary',
    'chartQuaternary',
    'chartGrid',
    'chartTrack',
  ];

  const globalColorKeys = [
    'success',
    'warning',
    'error',
    'danger',
    'recording',
    'dangerBg',
    'dangerBorder',
    'successBg',
    'successBorder',
    'warningBg',
    'warningBorder',
  ];

  const buttonColorKeys = [
    'primaryBg',
    'primaryBgHover',
    'primaryBgPressed',
    'primaryBorder',
    'primaryText',
    'secondaryBg',
    'secondaryBgHover',
    'secondaryBgPressed',
    'secondaryBorder',
    'secondaryBorderHover',
    'secondaryText',
    'ghostBg',
    'ghostBgHover',
    'ghostBgPressed',
    'ghostText',
    'ghostTextHover',
    'dangerBg',
    'dangerBgHover',
    'dangerBgPressed',
    'dangerBorder',
    'dangerText',
    'dangerSoftBg',
    'dangerSoftBgHover',
    'dangerSoftBgPressed',
    'dangerSoftBorder',
    'dangerSoftBorderHover',
    'dangerSoftText',
    'dangerGhostBgHover',
    'dangerGhostBgPressed',
    'dangerGhostText',
    'dangerGhostTextHover',
  ];

  const appleColorKeys = [
    'controlSurface',
    'controlSurfaceHover',
    'controlSurfacePressed',
    'controlGhostHover',
    'controlGhostPressed',
    'controlBorderSubtle',
    'controlBorderStrong',
    'controlTopline',
    'fieldFocusSurface',
    'fieldFocusBorder',
    'fieldFocusHalo',
  ];

  const modalColorKeys = ['backdropBg'];

  const emitPaletteStruct = (name, varMap, modeObj) => {
    const lines = [];
    for (const key of colorKeys) {
      const val = modeObj.colors?.[key] ?? tokens.theme.light.colors[key];
      lines.push(`    pub ${camelToSnake(key)}: u32,`);
      void val;
    }
    void name;
    void varMap;
    return lines;
  };
  void emitPaletteStruct;

  const emitPaletteValues = (varMap, modeObj) => {
    const lines = [];
    for (const key of colorKeys) {
      const raw = modeObj.colors?.[key] ?? tokens.theme.light.colors[key];
      const hex = rgbaToU32Hex(parseColorToRgba(raw, varMap));
      lines.push(`        ${camelToSnake(key)}: ${hex},`);
    }
    for (const key of globalColorKeys) {
      const raw = tokens.global.colors[key];
      const hex = rgbaToU32Hex(parseColorToRgba(raw, varMap));
      lines.push(`        ${camelToSnake(key)}: ${hex},`);
    }
    for (const key of buttonColorKeys) {
      const raw = modeObj.button?.[key] ?? tokens.theme.light.button[key];
      const hex = rgbaToU32Hex(parseColorToRgba(raw, varMap));
      lines.push(`        button_${camelToSnake(key)}: ${hex},`);
    }
    for (const key of appleColorKeys) {
      const raw = modeObj.apple?.[key] ?? tokens.theme.light.apple[key];
      const hex = rgbaToU32Hex(parseColorToRgba(raw, varMap));
      lines.push(`        apple_${camelToSnake(key)}: ${hex},`);
    }
    for (const key of modalColorKeys) {
      const raw = modeObj.modal?.[key] ?? tokens.theme.light.modal[key];
      const hex = rgbaToU32Hex(parseColorToRgba(raw, varMap));
      lines.push(`        modal_${camelToSnake(key)}: ${hex},`);
    }
    const shadowRest = parseDropShadows(
      modeObj.apple?.controlShadowRest ?? tokens.theme.light.apple.controlShadowRest,
      varMap
    );
    const shadowHover = parseDropShadows(
      modeObj.apple?.controlShadowHover ?? tokens.theme.light.apple.controlShadowHover,
      varMap
    );
    const modalShadow = parseDropShadows(
      modeObj.modal?.shadow ?? tokens.theme.light.modal.shadow,
      varMap
    );
    const modalShadowPanel = parseDropShadows(
      modeObj.modal?.shadowPanel ?? tokens.theme.light.modal.shadowPanel,
      varMap
    );
    lines.push(`        apple_control_shadow_rest: ${renderRustShadowSlice(shadowRest)},`);
    lines.push(`        apple_control_shadow_hover: ${renderRustShadowSlice(shadowHover)},`);
    lines.push(`        modal_shadow: ${renderRustShadowSlice(modalShadow)},`);
    lines.push(`        modal_shadow_panel: ${renderRustShadowSlice(modalShadowPanel)},`);
    return lines.join('\n');
  };

  const structFields = [
    ...colorKeys.map((k) => `    pub ${camelToSnake(k)}: u32,`),
    ...globalColorKeys.map((k) => `    pub ${camelToSnake(k)}: u32,`),
    ...buttonColorKeys.map((k) => `    pub button_${camelToSnake(k)}: u32,`),
    ...appleColorKeys.map((k) => `    pub apple_${camelToSnake(k)}: u32,`),
    ...modalColorKeys.map((k) => `    pub modal_${camelToSnake(k)}: u32,`),
    `    pub apple_control_shadow_rest: &'static [ShadowSpec],`,
    `    pub apple_control_shadow_hover: &'static [ShadowSpec],`,
    `    pub modal_shadow: &'static [ShadowSpec],`,
    `    pub modal_shadow_panel: &'static [ShadowSpec],`,
  ].join('\n');

  const globalShadowLines = Object.entries(tokens.global.shadows)
    .map(([k, v]) => {
      const parsed = parseDropShadows(v, lightVars);
      return `pub const SHADOW_${camelToSnake(k).toUpperCase()}: &[ShadowSpec] = ${renderRustShadowSlice(parsed)};`;
    })
    .join('\n');

  const radiusLines = Object.entries(tokens.global.radius)
    .map(
      ([k, v]) =>
        `pub const RADIUS_${camelToSnake(k).toUpperCase()}: f32 = ${formatF32(parsePx(v))};`
    )
    .join('\n');

  const spacingLines = Object.entries(tokens.global.spacing)
    .map(
      ([k, v]) =>
        `pub const SPACING_${camelToSnake(k).toUpperCase()}: f32 = ${formatF32(parsePx(v))};`
    )
    .join('\n');

  const fontSizeLines = Object.entries(tokens.global.fontSizes)
    .map(
      ([k, v]) =>
        `pub const FONT_SIZE_${camelToSnake(k).toUpperCase()}: f32 = ${formatF32(parsePx(v))};`
    )
    .join('\n');

  return `// Auto-generated from platforms/desktop/frontend/src/styles/tokens.json
// by platforms/desktop/frontend/scripts/build-tokens.mjs.
// Do not edit directly.

#![allow(dead_code)]

use gpui_kit::{BoxShadow, Hsla, point, px, rgba};

#[derive(Debug, Clone, Copy)]
pub struct ShadowSpec {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
    pub inset: bool,
    pub color_rgba: u32,
}

impl ShadowSpec {
    pub fn to_box_shadow(self) -> BoxShadow {
        BoxShadow {
            color: rgba(self.color_rgba).into(),
            offset: point(px(self.offset_x), px(self.offset_y)),
            blur_radius: px(self.blur),
            spread_radius: px(self.spread),
            inset: self.inset,
        }
    }
}

pub fn box_shadows(specs: &[ShadowSpec]) -> Vec<BoxShadow> {
    specs.iter().map(|spec| spec.to_box_shadow()).collect()
}

pub fn hsla_from_rgba(color_rgba: u32) -> Hsla {
    rgba(color_rgba).into()
}

${radiusLines}

${spacingLines}

${fontSizeLines}

${globalShadowLines}

#[derive(Debug, Clone, Copy)]
pub struct GeneratedThemePalette {
${structFields}
}

pub const LIGHT_PALETTE: GeneratedThemePalette = GeneratedThemePalette {
${emitPaletteValues(lightVars, tokens.theme.light)}
};

pub const DARK_PALETTE: GeneratedThemePalette = GeneratedThemePalette {
${emitPaletteValues(darkVars, tokens.theme.dark)}
};
`;
}

const prefixMap = {
  colors: '--color-',
  button: '--button-',
  apple: '--apple-',
  radius: '--radius-',
  spacing: '--spacing-',
  fontSizes: '--font-size-',
  typography: '--font-',
  shadows: '--shadow-',
  transitions: '--transition-',
  modal: '--modal-',
  zIndex: '--z-',
};

export function buildTokens(inputJsonPath = tokensJsonPath) {
  const raw = fs.readFileSync(inputJsonPath, 'utf-8');
  const tokens = JSON.parse(raw);

  if (
    !tokens ||
    typeof tokens !== 'object' ||
    !tokens.theme?.light ||
    !tokens.theme?.dark ||
    !tokens.global
  ) {
    throw new Error(
      'Invalid tokens.json structure: missing theme.light, theme.dark, or global sections.'
    );
  }

  // 1. Build CSS
  let css = '/** Auto-generated by build-tokens.mjs. Do not edit directly. **/\n\n:root {\n';

  // Light theme sections
  for (const [section, entries] of Object.entries(tokens.theme.light)) {
    const prefix = prefixMap[section];
    if (!prefix) {
      throw new Error(
        `Unknown token section "${section}". Expected one of: ${Object.keys(prefixMap).join(', ')}`
      );
    }
    for (const [k, v] of Object.entries(entries)) {
      css += `  ${prefix}${camelToKebab(k)}: ${v};\n`;
    }
  }

  // Global sections
  for (const [section, entries] of Object.entries(tokens.global)) {
    const prefix = prefixMap[section];
    if (!prefix) {
      throw new Error(
        `Unknown token section "${section}". Expected one of: ${Object.keys(prefixMap).join(', ')}`
      );
    }
    for (const [k, v] of Object.entries(entries)) {
      css += `  ${prefix}${camelToKebab(k)}: ${v};\n`;
    }
  }

  // Compatibility & shorthand aliases
  css += '\n  /* Compatibility & Shorthand Aliases */\n';
  css += '  --bg-primary: var(--color-bg-primary);\n';
  css += '  --bg-secondary: var(--color-bg-secondary);\n';
  css += '  --text-primary: var(--color-text-primary);\n';
  css += '  --border: var(--color-border);\n';
  css += '  --color-primary: var(--color-accent-primary);\n';
  css += '  --color-text-main: var(--color-text-primary);\n';
  css += '}\n\n:root[data-theme="dark"] {\n';

  // Dark theme overrides
  for (const [section, entries] of Object.entries(tokens.theme.dark)) {
    const prefix = prefixMap[section];
    if (!prefix) {
      throw new Error(
        `Unknown token section "${section}". Expected one of: ${Object.keys(prefixMap).join(', ')}`
      );
    }
    for (const [k, v] of Object.entries(entries)) {
      css += `  ${prefix}${camelToKebab(k)}: ${v};\n`;
    }
  }
  css += '}\n';

  // 2. Build TS objects
  const themeTokens = {};
  const lightTokens = {};
  const darkTokens = {};

  // Initialize sections
  for (const section of Object.keys(prefixMap)) {
    themeTokens[section] = {};
    lightTokens[section] = {};
    darkTokens[section] = {};
  }

  // Populate theme light & dark
  for (const section of Object.keys(tokens.theme.light)) {
    const prefix = prefixMap[section];
    for (const k of Object.keys(tokens.theme.light[section])) {
      themeTokens[section][k] = `var(${prefix}${camelToKebab(k)})`;
      lightTokens[section][k] = tokens.theme.light[section][k];
      darkTokens[section][k] = tokens.theme.dark[section]?.[k] ?? tokens.theme.light[section][k];
    }
  }

  // Populate global
  for (const section of Object.keys(tokens.global)) {
    const prefix = prefixMap[section];
    for (const [k, v] of Object.entries(tokens.global[section])) {
      themeTokens[section][k] = `var(${prefix}${camelToKebab(k)})`;
      lightTokens[section][k] = v;
      darkTokens[section][k] = v;
    }
  }

  const tsContent = `/** Auto-generated by build-tokens.mjs. Do not edit directly. */

export const themeTokens = ${JSON.stringify(themeTokens, null, 2)} as const;

export type ThemeTokens = typeof themeTokens;

export const lightTokens = ${JSON.stringify(lightTokens, null, 2)} as const;

export const darkTokens = ${JSON.stringify(darkTokens, null, 2)} as const;

export type RawThemeTokens = typeof lightTokens;
`;

  // Write if modified
  const currentCss = fs.existsSync(tokensCssPath) ? fs.readFileSync(tokensCssPath, 'utf-8') : '';
  if (currentCss !== css) {
    fs.writeFileSync(tokensCssPath, css, 'utf-8');
  }

  const currentTs = fs.existsSync(tokensTsPath) ? fs.readFileSync(tokensTsPath, 'utf-8') : '';
  if (currentTs !== tsContent) {
    fs.writeFileSync(tokensTsPath, tsContent, 'utf-8');
  }

  // 3. Build GPUI Rust tokens (SSOT with Tauri tokens.json)
  if (fs.existsSync(path.dirname(gpuiGeneratedTokensPath))) {
    const rustContent = generateRustTokens(tokens);
    const currentRust = fs.existsSync(gpuiGeneratedTokensPath)
      ? fs.readFileSync(gpuiGeneratedTokensPath, 'utf-8')
      : '';
    if (currentRust !== rustContent) {
      fs.writeFileSync(gpuiGeneratedTokensPath, rustContent, 'utf-8');
    }
  }
}

export { generateRustTokens };

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  buildTokens();
}
