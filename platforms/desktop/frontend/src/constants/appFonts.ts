import type { AppFont } from '../types/config';

export interface AppFontOption {
  value: AppFont;
  labelKey: string;
  defaultLabel: string;
  stack: string;
}

export const APP_FONT_STACKS: Record<AppFont, string> = {
  system:
    '-apple-system, BlinkMacSystemFont, "Segoe UI Variable Text", "Segoe UI", "PingFang SC", "Hiragino Sans GB", "HarmonyOS Sans SC", "MiSans", "Source Han Sans SC", "Noto Sans CJK SC", "Noto Sans SC", "Microsoft YaHei UI", "Apple Color Emoji", "Segoe UI Emoji", "Segoe UI Symbol", sans-serif',
  sans: '"Inter", "Geist", "MiSans", "HarmonyOS Sans SC", "Avenir Next", "SF Pro Text", "Segoe UI Variable Display", "Segoe UI Variable Text", "Segoe UI", "PingFang SC", "Hiragino Sans GB", "Source Han Sans SC", "Noto Sans CJK SC", "Noto Sans SC", "Microsoft YaHei UI", sans-serif',
  rounded:
    'ui-rounded, "SF Pro Rounded", "Quicksand", "Nunito", "Avenir Next Rounded", "Segoe UI Variable Text", "Segoe UI", "Yuanti SC", "Hiragino Maru Gothic ProN", "HarmonyOS Sans SC", "MiSans", "LXGW WenKai", "PingFang SC", "Source Han Sans SC", "Noto Sans CJK SC", "Noto Sans SC", "DengXian", "Microsoft YaHei UI", sans-serif',
  serif:
    '"Source Serif 4", "Newsreader", "Charter", "Iowan Old Style", "Sitka Text", "Palatino Linotype", "Book Antiqua", "Songti SC", "Source Han Serif SC", "Noto Serif CJK SC", "Noto Serif SC", "STZhongsong", "STSong", "Georgia", serif',
  mono: '"Cascadia Mono", "Cascadia Code", "SF Mono", "JetBrains Mono", "Fira Code", ui-monospace, "SFMono-Regular", Menlo, Consolas, "Liberation Mono", "Noto Sans Mono CJK SC", "Source Han Sans SC", "Noto Sans CJK SC", "Noto Sans SC", "PingFang SC", "Microsoft YaHei UI", monospace',
};

export const APP_FONT_OPTIONS: readonly AppFontOption[] = [
  {
    value: 'system',
    labelKey: 'settings.font_system',
    defaultLabel: 'System Default',
    stack: APP_FONT_STACKS.system,
  },
  {
    value: 'sans',
    labelKey: 'settings.font_sans',
    defaultLabel: 'Sans Serif',
    stack: APP_FONT_STACKS.sans,
  },
  {
    value: 'rounded',
    labelKey: 'settings.font_rounded',
    defaultLabel: 'Rounded Sans',
    stack: APP_FONT_STACKS.rounded,
  },
  {
    value: 'serif',
    labelKey: 'settings.font_serif',
    defaultLabel: 'Serif',
    stack: APP_FONT_STACKS.serif,
  },
  {
    value: 'mono',
    labelKey: 'settings.font_mono',
    defaultLabel: 'Monospace',
    stack: APP_FONT_STACKS.mono,
  },
] as const;

export function normalizeAppFont(font: string | null | undefined): AppFont {
  switch (font) {
    case 'sans':
    case 'arial':
      return 'sans';
    case 'rounded':
      return 'rounded';
    case 'serif':
    case 'georgia':
      return 'serif';
    case 'mono':
      return 'mono';
    case 'system':
    default:
      return 'system';
  }
}

export function resolveAppFontStack(font: string | null | undefined): string {
  return APP_FONT_STACKS[normalizeAppFont(font)];
}
