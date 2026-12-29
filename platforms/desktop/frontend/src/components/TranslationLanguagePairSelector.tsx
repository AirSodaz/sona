import { ArrowLeftRight } from 'lucide-react';
import { type KeyboardEvent, useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { modelService } from '../services/modelService';
import { getLocalizedLanguageName } from '../utils/languageUtils';
import { CheckIcon } from './Icons';
import {
  buildTranslationLanguageOptions,
  type TranslationLanguagePair,
  translationModelIds,
} from './translationLanguageOptions';
import { Button, IconButton } from './ui/Button';
import { SearchInput } from './ui/SearchInput';
import './TranslationLanguagePairSelector.css';

const commonCodes = ['zh', 'en', 'ja', 'ko', 'fr', 'de', 'es', 'pt', 'ru', 'it'];
const recentKey = 'sona_recent_translation_languages';
type Field = keyof TranslationLanguagePair;
type LanguageOption = ReturnType<typeof buildTranslationLanguageOptions>[number];

function readRecentLanguages(): string[] {
  try {
    const stored: unknown = JSON.parse(localStorage.getItem(recentKey) ?? '[]');
    return Array.isArray(stored) ? stored.filter((code) => typeof code === 'string') : [];
  } catch {
    return [];
  }
}

export function TranslationLanguagePairSelector({
  pair,
  localNmt,
  disabled = false,
  onChange,
}: {
  pair: TranslationLanguagePair;
  localNmt: boolean;
  disabled?: boolean;
  onChange: (pair: TranslationLanguagePair) => void;
}) {
  const { t, i18n } = useTranslation();
  const [field, setField] = useState<Field | null>('target');
  const [query, setQuery] = useState('');
  const [recents, setRecents] = useState(readRecentLanguages);
  const [installedModels, setInstalledModels] = useState<Record<string, boolean>>({});
  const listId = useId();
  const searchRef = useRef<HTMLInputElement>(null);
  const optionsRef = useRef<HTMLDivElement>(null);
  const sourceRef = useRef<HTMLButtonElement>(null);
  const targetRef = useRef<HTMLButtonElement>(null);
  const autoLabel = t('translation.auto_detect');
  const fieldLabels = {
    source: t('translation.source_language'),
    target: t('translation.target_language'),
  };
  const optionSettings = {
    locale: i18n.language,
    autoLabel,
    installedModels: localNmt ? installedModels : undefined,
  };

  useEffect(() => {
    if (!localNmt) return;
    let active = true;
    void Promise.all(
      translationModelIds.map(async (id) => {
        try {
          return [id, await modelService.isModelInstalled(id)] as const;
        } catch {
          return [id, false] as const;
        }
      })
    ).then((models) => {
      if (active) setInstalledModels(Object.fromEntries(models));
    });
    return () => {
      active = false;
    };
  }, [localNmt]);

  useEffect(() => {
    if (field) searchRef.current?.focus();
  }, [field]);

  useEffect(() => {
    if (disabled) {
      setField(null);
      setQuery('');
    }
  }, [disabled]);

  const options = field ? buildTranslationLanguageOptions({ ...optionSettings, field, pair }) : [];
  const search = query.trim().toLowerCase();
  const common = [...new Set(['auto', ...recents, ...commonCodes])]
    .flatMap((code) => options.filter((option) => option.code === code))
    .slice(0, 10);
  const listed = search
    ? options.filter(({ code, englishName, label }) =>
        [code, englishName, label].some((value) => value.toLowerCase().includes(search))
      )
    : options.filter((option) => !common.includes(option));
  const swapTarget =
    pair.source === 'auto' ? (pair.target.startsWith('zh') ? 'en' : 'zh') : pair.source;
  const swapOptions = buildTranslationLanguageOptions({
    ...optionSettings,
    field: 'target',
    pair: { source: pair.target, target: swapTarget },
  });
  const swap =
    swapOptions.find((option) => option.selected && !option.disabled) ??
    (pair.source === 'auto' ? swapOptions.find((option) => !option.disabled) : undefined);

  const closeField = () => {
    const trigger = field === 'source' ? sourceRef : targetRef;
    setField(null);
    setQuery('');
    trigger.current?.focus();
  };

  const toggleField = (next: Field) => {
    if (field === next) closeField();
    else {
      setQuery('');
      setField(next);
    }
  };

  const fieldButton = (key: Field) => {
    const label =
      pair[key] === 'auto' ? autoLabel : getLocalizedLanguageName(pair[key], i18n.language);
    return (
      <div className="translation-language-field">
        <span className="translation-language-caption">{fieldLabels[key]}</span>
        <Button
          ref={key === 'source' ? sourceRef : targetRef}
          tier="secondary"
          size="sm"
          active={field === key}
          aria-expanded={field === key}
          aria-controls={field === key ? listId : undefined}
          aria-label={`${fieldLabels[key]} — ${label}`}
          disabled={disabled}
          onClick={() => toggleField(key)}
        >
          <span>{label}</span>
        </Button>
      </div>
    );
  };

  const choose = (option: LanguageOption) => {
    if (option.code !== 'auto') {
      const next = [option.code, ...recents.filter((code) => code !== option.code)].slice(0, 3);
      setRecents(next);
      try {
        localStorage.setItem(recentKey, JSON.stringify(next));
      } catch {
        // The picker still keeps recent choices for this menu.
      }
    }
    closeField();
    if (option.pair.source !== pair.source || option.pair.target !== pair.target)
      onChange(option.pair);
  };

  const handleOptionsKey = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      closeField();
      return;
    }
    const buttons = Array.from(
      optionsRef.current?.querySelectorAll<HTMLButtonElement>(
        '.translation-language-option:enabled'
      ) ?? []
    );
    const index = buttons.indexOf(event.target as HTMLButtonElement);
    if (event.key === 'ArrowDown') buttons[index + 1]?.focus();
    else if (event.key === 'ArrowUp')
      (index === -1 ? buttons.at(-1) : (buttons[index - 1] ?? searchRef.current))?.focus();
    else if (index >= 0 && event.key === 'Home') buttons[0]?.focus();
    else if (index >= 0 && event.key === 'End') buttons.at(-1)?.focus();
    else return;
    event.preventDefault();
  };

  const languageButton = (option: LanguageOption) => (
    <button
      key={option.code}
      type="button"
      className="export-dropdown-item translation-language-option"
      aria-pressed={option.selected}
      disabled={disabled || option.disabled}
      tabIndex={-1}
      onClick={() => choose(option)}
    >
      <span className="translation-language-check" aria-hidden="true">
        {option.selected && <CheckIcon className="dropdown-item-check" />}
      </span>
      <span>{option.label}</span>
      {option.missingModel && (
        <span className="translation-language-status">{t('translation.not_downloaded')}</span>
      )}
    </button>
  );

  return (
    <div className="translation-language-selector">
      <div className="translation-language-pair">
        {fieldButton('source')}
        <IconButton
          tier="secondary"
          size="sm"
          icon={<ArrowLeftRight size={14} />}
          aria-label={t('translation.swap_languages')}
          disabled={disabled || !swap}
          onClick={() => swap && onChange(swap.pair)}
        />
        {fieldButton('target')}
      </div>
      {field && (
        <div
          id={listId}
          className="translation-language-list"
          role="group"
          aria-label={fieldLabels[field]}
          onKeyDown={handleOptionsKey}
        >
          <SearchInput
            ref={searchRef}
            size="sm"
            wrapperClassName="translation-language-search"
            placeholder={t('translation.search_placeholder')}
            aria-label={t('translation.search_placeholder')}
            clearLabel={t('common.clear_search')}
            disabled={disabled}
            value={query}
            onValueChange={setQuery}
          />
          <div ref={optionsRef} className="translation-language-options">
            {!search && common.length > 0 && (
              <>
                <div className="translation-language-caption">{t('translation.commonly_used')}</div>
                {common.map(languageButton)}
              </>
            )}
            {listed.length > 0 && (
              <>
                <div className="translation-language-caption">
                  {t(search ? 'translation.search_results' : 'translation.all_languages')}
                </div>
                {listed.map(languageButton)}
              </>
            )}
            {listed.length === 0 && (search || common.length === 0) ? (
              <div className="translation-language-caption" role="status">
                {t('translation.no_results')}
              </div>
            ) : null}
          </div>
        </div>
      )}
    </div>
  );
}
