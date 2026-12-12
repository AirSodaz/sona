import { LANGUAGE_OPTIONS } from '../constants/languages';
import { getLocalizedLanguageName } from '../utils/languageUtils';

export interface TranslationLanguagePair {
  source: string;
  target: string;
}

const localPairs = [
  { source: 'en', target: 'zh' },
  { source: 'ja', target: 'zh' },
  { source: 'zh', target: 'en' },
  { source: 'zh', target: 'ja' },
];

const modelId = ({ source, target }: TranslationLanguagePair) => `opus-mt-${source}-${target}`;
export const translationModelIds = localPairs.map(modelId);

function localCode(code: string): string {
  if (/^zh-(?:cn|hans)(?:-|$)/i.test(code)) return 'zh';
  return /^(en|ja)(-|$)/i.test(code) ? code.slice(0, 2).toLowerCase() : code;
}

function sameLanguage(left: string, right: string): boolean {
  if (left === 'auto' || right === 'auto') return false;
  return left.split('-')[0].toLowerCase() === right.split('-')[0].toLowerCase();
}

export function buildTranslationLanguageOptions({
  field,
  pair,
  locale,
  autoLabel,
  installedModels,
}: {
  field: keyof TranslationLanguagePair;
  pair: TranslationLanguagePair;
  locale: string;
  autoLabel: string;
  installedModels?: Readonly<Record<string, boolean>>;
}) {
  const options =
    field === 'source'
      ? [{ code: 'auto', englishName: 'Auto Detect' }, ...LANGUAGE_OPTIONS]
      : LANGUAGE_OPTIONS;
  const localSource = localCode(pair.source);
  const localTarget = localCode(pair.target);

  return options.flatMap(({ code, englishName }) => {
    let nextPair = { ...pair, [field]: code };
    let disabled = false;
    let missingModel = false;
    if (installedModels) {
      const sources = field === 'source' ? code : localSource;
      const target = field === 'target' ? code : localTarget;
      const sourceCandidates = localPairs.filter(
        (candidate) => sources === 'auto' || candidate.source === sources
      );
      const targetCandidates = sourceCandidates.filter((candidate) => candidate.target === target);
      const candidates =
        field === 'source' && targetCandidates.length === 0 ? sourceCandidates : targetCandidates;
      if (!candidates.length) return [];
      const available = candidates.filter(
        (candidate) => installedModels[modelId(candidate)] === true
      );
      const chosen = available.find((candidate) => candidate.target === target) ?? available[0];
      const unavailable = candidates.every(
        (candidate) => installedModels[modelId(candidate)] === false
      );
      disabled = !chosen;
      missingModel = unavailable;
      if (chosen)
        nextPair = { source: field === 'source' ? code : pair.source, target: chosen.target };
    } else if (sameLanguage(nextPair.source, nextPair.target)) {
      if (field === 'target') return [];
      nextPair = {
        source: code,
        target: code.split('-')[0].toLowerCase() === 'zh' ? 'en' : 'zh',
      };
    }

    const selectedCode = installedModels ? localCode(pair[field]) : pair[field];
    return [
      {
        code,
        label: code === 'auto' ? autoLabel : getLocalizedLanguageName(code, locale),
        englishName,
        selected: code === selectedCode,
        disabled,
        missingModel,
        pair: nextPair,
      },
    ];
  });
}
