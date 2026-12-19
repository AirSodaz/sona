import { CaseSensitive, ChevronRight, Languages, Replace, ReplaceAll } from 'lucide-react';
import type React from 'react';
import { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { useEscapeKey } from '../hooks/useEscapeKey';
import { useSearchStore } from '../stores/searchStore';
import { useTranscriptSessionStore } from '../stores/transcriptSessionStore';
import { ChevronDownIcon, ChevronUpIcon, CloseIcon } from './Icons';
import { Button, IconButton } from './ui/Button';
import { SearchInput } from './ui/SearchInput';

interface SearchUIProps {
  isDocumentLocked?: boolean;
  onReplaceCurrent?: () => void;
  onReplaceAll?: () => void;
}

function getMatchCountText(matchCount: number, currentIndex: number, query: string): string {
  if (matchCount > 0) {
    return `${currentIndex + 1}/${matchCount}`;
  }
  if (query.trim()) {
    return '0/0';
  }
  return '';
}

export function SearchUI({
  isDocumentLocked = false,
  onReplaceCurrent,
  onReplaceAll,
}: SearchUIProps = {}): React.JSX.Element | null {
  const { t } = useTranslation();
  const {
    isOpen,
    query,
    replaceQuery = '',
    isReplaceOpen = false,
    replaceFocusTick = 0,
    caseSensitive = false,
    includeTranslation = false,
    matches,
    currentMatchIndex,
    close,
    setQuery,
    setReplaceQuery,
    toggleReplace,
    toggleCaseSensitive,
    toggleIncludeTranslation,
    nextMatch,
    prevMatch,
    performSearch,
  } = useSearchStore();

  const segments = useTranscriptSessionStore((state) => state.segments);
  const inputRef = useRef<HTMLInputElement>(null);
  const replaceInputRef = useRef<HTMLInputElement>(null);
  const containerRef = useRef<HTMLDivElement>(null);
  const prevCriteriaRef = useRef({ query, caseSensitive, includeTranslation });

  // Autofocus input when opened
  useEffect(() => {
    if (isOpen && inputRef.current) {
      inputRef.current.select();
    }
  }, [isOpen]);

  // Focus replace input when replace shortcut is invoked while already open
  useEffect(() => {
    if (isOpen && isReplaceOpen && replaceFocusTick > 0) {
      replaceInputRef.current?.select();
    }
  }, [isOpen, isReplaceOpen, replaceFocusTick]);

  useEffect(() => {
    if (isOpen && typeof query === 'string') {
      const prev = prevCriteriaRef.current;
      const criteriaChanged =
        prev.query !== query ||
        prev.caseSensitive !== caseSensitive ||
        prev.includeTranslation !== includeTranslation;
      prevCriteriaRef.current = { query, caseSensitive, includeTranslation };
      performSearch(segments, criteriaChanged ? undefined : { preserveIndex: true });
    }
  }, [caseSensitive, includeTranslation, isOpen, performSearch, query, segments]);

  useEscapeKey(
    (e) => {
      e.preventDefault();
      close();
    },
    {
      enabled: isOpen,
      checkTopMost: true,
      containerRef,
    }
  );

  if (!isOpen) return null;

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.nativeEvent.isComposing) {
      return;
    }
    if (e.key === 'Enter') {
      if (e.shiftKey) {
        prevMatch();
      } else {
        nextMatch();
      }
    }
  };

  const activeMatch =
    currentMatchIndex >= 0 && currentMatchIndex < matches.length
      ? matches[currentMatchIndex]
      : null;
  const activeSegment = activeMatch
    ? segments.find((segment) => segment.id === activeMatch.segmentId)
    : undefined;
  const canReplaceCurrent =
    !isDocumentLocked && Boolean(activeMatch) && activeSegment?.isFinal !== false;
  const canReplaceAll =
    !isDocumentLocked &&
    matches.some((match) => {
      const segment = segments.find((item) => item.id === match.segmentId);
      return segment?.isFinal !== false;
    });

  const handleReplaceKeyDown = (e: React.KeyboardEvent) => {
    if (e.nativeEvent.isComposing) {
      return;
    }
    if (e.key === 'Enter' && canReplaceCurrent && onReplaceCurrent) {
      e.preventDefault();
      onReplaceCurrent();
    }
  };

  const matchCountText = getMatchCountText(matches.length, currentMatchIndex, query);
  const canToggleReplace = typeof toggleReplace === 'function';

  return (
    <div
      ref={containerRef}
      className="search-ui-container"
      role="search"
      aria-label={t('search.label', 'Search transcript')}
    >
      <div className="search-ui-row">
        {canToggleReplace && (
          <IconButton
            tier="ghost"
            size="xs"
            className={`search-replace-toggle${isReplaceOpen ? ' is-expanded' : ''}`}
            icon={<ChevronRight size={14} />}
            onClick={toggleReplace}
            aria-expanded={isReplaceOpen}
            aria-label={t('search.toggle_replace', 'Toggle replace')}
            tooltip={t('search.toggle_replace', 'Toggle replace')}
            tooltipPos="top"
          />
        )}
        <SearchInput
          ref={inputRef}
          wrapperClassName="search-bar"
          size="sm"
          type="text"
          placeholder={t('search.placeholder', 'Find in transcript...')}
          aria-label={t('search.placeholder', 'Find in transcript...')}
          clearLabel={t('common.clear_search', { defaultValue: 'Clear search' })}
          value={query}
          onValueChange={setQuery}
          onKeyDown={handleKeyDown}
          suffix={
            <div className="search-actions">
              {typeof toggleCaseSensitive === 'function' && (
                <IconButton
                  tier="ghost"
                  size="xs"
                  active={caseSensitive}
                  aria-pressed={caseSensitive}
                  icon={<CaseSensitive size={14} />}
                  onClick={toggleCaseSensitive}
                  tooltip={t('search.case_sensitive', 'Match case')}
                  tooltipPos="top"
                  aria-label={t('search.case_sensitive', 'Match case')}
                />
              )}
              {typeof toggleIncludeTranslation === 'function' && (
                <IconButton
                  tier="ghost"
                  size="xs"
                  active={includeTranslation}
                  aria-pressed={includeTranslation}
                  icon={<Languages size={14} />}
                  onClick={toggleIncludeTranslation}
                  tooltip={t('search.include_translation', 'Include translations')}
                  tooltipPos="top"
                  aria-label={t('search.include_translation', 'Include translations')}
                />
              )}

              <span className="search-count" aria-live="polite">
                {matchCountText}
              </span>

              <div className="search-divider" />

              <IconButton
                tier="ghost"
                size="xs"
                icon={<ChevronUpIcon />}
                onClick={prevMatch}
                tooltip={`${t('search.previous', 'Previous match')} (Shift+Enter)`}
                tooltipPos="top"
                aria-label={t('search.previous', 'Previous match')}
              />
              <IconButton
                tier="ghost"
                size="xs"
                icon={<ChevronDownIcon />}
                onClick={nextMatch}
                tooltip={`${t('search.next', 'Next match')} (Enter)`}
                tooltipPos="top"
                aria-label={t('search.next', 'Next match')}
              />
              <IconButton
                tier="ghost"
                size="xs"
                icon={<CloseIcon />}
                onClick={close}
                tooltip={`${t('search.close', 'Close')} (Esc)`}
                tooltipPos="top"
                aria-label={t('search.close', 'Close')}
              />
            </div>
          }
        />
      </div>

      {isReplaceOpen && typeof setReplaceQuery === 'function' && (
        <div className="search-ui-replace-row">
          <input
            ref={replaceInputRef}
            type="text"
            className="search-replace-input"
            value={replaceQuery}
            onChange={(e) => setReplaceQuery(e.target.value)}
            onKeyDown={handleReplaceKeyDown}
            placeholder={t('search.replace_placeholder', 'Replace with...')}
            aria-label={t('search.replace_placeholder', 'Replace with...')}
            disabled={isDocumentLocked}
          />
          <Button
            tier="secondary"
            size="xs"
            leftIcon={<Replace size={13} />}
            disabled={!canReplaceCurrent || !onReplaceCurrent}
            onClick={onReplaceCurrent}
          >
            {t('search.replace', 'Replace')}
          </Button>
          <Button
            tier="secondary"
            size="xs"
            leftIcon={<ReplaceAll size={13} />}
            disabled={!canReplaceAll || !onReplaceAll}
            onClick={onReplaceAll}
          >
            {t('search.replace_all', 'Replace All')}
          </Button>
        </div>
      )}
    </div>
  );
}
