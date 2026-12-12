import { describe, expect, it } from 'vitest';
import { buildTranslationLanguageOptions } from '../translationLanguageOptions';

const baseOptions = {
  locale: 'en',
  autoLabel: 'Auto Detect',
};

describe('buildTranslationLanguageOptions', () => {
  it('excludes target languages that match the selected source language', () => {
    const options = buildTranslationLanguageOptions({
      ...baseOptions,
      field: 'target',
      pair: { source: 'zh-CN', target: 'en' },
    });

    expect(options.some(({ code }) => code === 'zh')).toBe(false);
    expect(options.some(({ code }) => code === 'zh-TW')).toBe(false);
  });

  it('keeps traditional Chinese out of the simplified-Chinese local model pair', () => {
    const installedModels = {
      'opus-mt-en-zh': true,
      'opus-mt-ja-zh': false,
      'opus-mt-zh-en': false,
      'opus-mt-zh-ja': false,
    };
    const targetOptions = buildTranslationLanguageOptions({
      ...baseOptions,
      field: 'target',
      pair: { source: 'en', target: 'zh-TW' },
      installedModels,
    });
    const sourceOptions = buildTranslationLanguageOptions({
      ...baseOptions,
      field: 'source',
      pair: { source: 'en', target: 'zh-TW' },
      installedModels,
    });

    expect(targetOptions.find(({ code }) => code === 'zh')).toMatchObject({
      disabled: false,
      pair: { source: 'en', target: 'zh' },
    });
    expect(sourceOptions.some(({ code }) => code === 'zh-TW')).toBe(false);
  });

  it('shows supported local pairs that are missing their model as disabled', () => {
    const options = buildTranslationLanguageOptions({
      ...baseOptions,
      field: 'target',
      pair: { source: 'en', target: 'zh' },
      installedModels: { 'opus-mt-en-zh': false },
    });

    expect(options.find(({ code }) => code === 'zh')).toMatchObject({
      disabled: true,
      missingModel: true,
    });
  });
});
