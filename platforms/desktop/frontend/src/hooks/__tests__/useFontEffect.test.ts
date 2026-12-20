import { renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { APP_FONT_OPTIONS, APP_FONT_STACKS, resolveAppFontStack } from '../../constants/appFonts';
import { useFontEffect } from '../useFontEffect';

let mockedFont: string | null | undefined = 'system';

vi.mock('../../stores/configStore', () => ({
  useUIConfig: () => ({ font: mockedFont }),
}));

describe('useFontEffect', () => {
  beforeEach(() => {
    mockedFont = 'system';
    document.documentElement.style.removeProperty('--font-sans');
    document.documentElement.style.removeProperty('--font-serif');
    document.documentElement.style.removeProperty('--font-mono');
  });

  afterEach(() => {
    document.documentElement.style.removeProperty('--font-sans');
    document.documentElement.style.removeProperty('--font-serif');
    document.documentElement.style.removeProperty('--font-mono');
  });

  it('clears inline font overrides when system is selected', () => {
    document.documentElement.style.setProperty('--font-sans', 'CustomSans');
    document.documentElement.style.setProperty('--font-serif', 'CustomSerif');
    document.documentElement.style.setProperty('--font-mono', 'CustomMono');

    mockedFont = 'system';
    renderHook(() => useFontEffect());

    expect(document.documentElement.style.getPropertyValue('--font-sans')).toBe('');
    expect(document.documentElement.style.getPropertyValue('--font-serif')).toBe('');
    expect(document.documentElement.style.getPropertyValue('--font-mono')).toBe('');
  });

  it.each([undefined, null, 'papyrus'])(
    'treats %s as system and clears inline overrides',
    (invalidFont) => {
      document.documentElement.style.setProperty('--font-sans', 'CustomSans');
      document.documentElement.style.setProperty('--font-serif', 'CustomSerif');
      document.documentElement.style.setProperty('--font-mono', 'CustomMono');

      mockedFont = invalidFont;
      renderHook(() => useFontEffect());

      expect(document.documentElement.style.getPropertyValue('--font-sans')).toBe('');
      expect(document.documentElement.style.getPropertyValue('--font-serif')).toBe('');
      expect(document.documentElement.style.getPropertyValue('--font-mono')).toBe('');
    }
  );

  it.each(['sans', 'rounded', 'serif', 'mono'] as const)(
    'applies %s to --font-sans and --font-serif without overriding --font-mono',
    (preset) => {
      document.documentElement.style.setProperty('--font-mono', 'StaleOverride');
      mockedFont = preset;

      renderHook(() => useFontEffect());

      expect(document.documentElement.style.getPropertyValue('--font-sans')).toBe(
        APP_FONT_STACKS[preset]
      );
      expect(document.documentElement.style.getPropertyValue('--font-serif')).toBe(
        APP_FONT_STACKS[preset]
      );
      expect(document.documentElement.style.getPropertyValue('--font-mono')).toBe('');
    }
  );

  it('normalizes legacy font names and resets cleanly back to system', () => {
    mockedFont = 'arial';
    const { rerender } = renderHook(() => useFontEffect());

    expect(document.documentElement.style.getPropertyValue('--font-sans')).toBe(
      APP_FONT_STACKS.sans
    );
    expect(document.documentElement.style.getPropertyValue('--font-serif')).toBe(
      APP_FONT_STACKS.sans
    );

    mockedFont = 'georgia';
    rerender();
    expect(document.documentElement.style.getPropertyValue('--font-sans')).toBe(
      APP_FONT_STACKS.serif
    );
    expect(document.documentElement.style.getPropertyValue('--font-serif')).toBe(
      APP_FONT_STACKS.serif
    );

    mockedFont = 'system';
    rerender();
    expect(document.documentElement.style.getPropertyValue('--font-sans')).toBe('');
    expect(document.documentElement.style.getPropertyValue('--font-serif')).toBe('');
    expect(document.documentElement.style.getPropertyValue('--font-mono')).toBe('');
  });

  it('keeps APP_FONT_OPTIONS and resolveAppFontStack aligned with APP_FONT_STACKS', () => {
    expect(APP_FONT_OPTIONS.map((option) => option.value)).toEqual([
      'system',
      'sans',
      'rounded',
      'serif',
      'mono',
    ]);
    for (const option of APP_FONT_OPTIONS) {
      expect(option.stack).toBe(APP_FONT_STACKS[option.value]);
      expect(resolveAppFontStack(option.value)).toBe(APP_FONT_STACKS[option.value]);
    }
    expect(resolveAppFontStack('arial')).toBe(APP_FONT_STACKS.sans);
    expect(resolveAppFontStack('georgia')).toBe(APP_FONT_STACKS.serif);
    expect(resolveAppFontStack('unknown')).toBe(APP_FONT_STACKS.system);
  });
});
