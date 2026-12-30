import { Film, Tv } from 'lucide-react';
import type React from 'react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Dropdown, type DropdownOption } from '../../../../components/Dropdown';
import { SearchInput } from '../../../../components/ui/SearchInput';
import type { EmbyLibrary } from '../../../../types/emby';
import { FilterField, FilterMenu } from '../../../ui/FilterMenu';
import type { MediaSortOrder, SubtitleFilter } from './useEmbySync';

const supportedLanguageOptions: DropdownOption[] = [
  { value: 'zh-CN', label: '简体中文 (zh-CN)' },
  { value: 'zh-TW', label: '繁體中文 (zh-TW)' },
  { value: 'en', label: 'English (en)' },
  { value: 'ja', label: '日本語 (ja)' },
  { value: 'ko', label: '한국어 (ko)' },
];

export interface EmbyLibraryToolbarProps {
  libraries: EmbyLibrary[];
  selectedLibraryId: string | null;
  onSelectLibrary: (id: string) => void;
  searchTerm: string;
  onSearchChange: (term: string) => void;
  targetLanguage: string;
  onTargetLanguageChange: (lang: string) => void;
  filteredCount: number;
  totalCount: number;
  subtitleFilter: SubtitleFilter;
  onSubtitleFilterChange: (value: SubtitleFilter) => void;
  sortOrder: MediaSortOrder;
  onSortOrderChange: (value: MediaSortOrder) => void;
}

export function EmbyLibraryToolbar({
  libraries,
  selectedLibraryId,
  onSelectLibrary,
  searchTerm,
  onSearchChange,
  targetLanguage,
  onTargetLanguageChange,
  filteredCount,
  totalCount,
  subtitleFilter,
  onSubtitleFilterChange,
  sortOrder,
  onSortOrderChange,
}: EmbyLibraryToolbarProps): React.JSX.Element {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const tabsRef = useRef<HTMLDivElement>(null);
  const [tabsScrollState, setTabsScrollState] = useState({ left: false, right: false });
  const subtitleOptions = [
    { value: 'all', label: t('emby.filter_all', { defaultValue: 'All' }) },
    {
      value: 'missing',
      label: t('emby.status_missing_sub', { defaultValue: 'Missing Subtitles' }),
    },
    { value: 'present', label: t('emby.status_has_sub', { defaultValue: 'Has Subtitles' }) },
  ];
  const sortOptions = [
    { value: 'title-asc', label: t('projects.sort_title_asc', { defaultValue: 'Title A-Z' }) },
    { value: 'title-desc', label: t('emby.sort_title_desc', { defaultValue: 'Title Z-A' }) },
    { value: 'added-desc', label: t('emby.sort_added_desc', { defaultValue: 'Recently added' }) },
    { value: 'added-asc', label: t('emby.sort_added_asc', { defaultValue: 'Earliest added' }) },
  ];

  const activeLabels = [
    subtitleFilter !== 'all' &&
      subtitleOptions.find((option) => option.value === subtitleFilter)?.label,
    sortOrder !== 'added-desc' && sortOptions.find((option) => option.value === sortOrder)?.label,
  ].filter(Boolean);

  const updateTabsScrollState = useCallback(() => {
    const el = tabsRef.current;
    if (!el) return;
    const maxScroll = el.scrollWidth - el.clientWidth;
    const nextLeft = el.scrollLeft > 2;
    const nextRight = maxScroll > 2 && el.scrollLeft < maxScroll - 2;
    setTabsScrollState((prev) =>
      prev.left === nextLeft && prev.right === nextRight
        ? prev
        : { left: nextLeft, right: nextRight }
    );
  }, []);

  const tabLabelsKey = libraries.map((lib) => `${lib.id}:${lib.name}`).join('\0');
  useEffect(() => {
    if (!tabLabelsKey) {
      setTabsScrollState((prev) =>
        prev.left || prev.right ? { left: false, right: false } : prev
      );
      return;
    }
    updateTabsScrollState();
    const el = tabsRef.current;
    if (!el) return;
    const handleWheel = (event: WheelEvent) => {
      const maxScroll = el.scrollWidth - el.clientWidth;
      if (maxScroll <= 0) return;
      if (Math.abs(event.deltaY) > Math.abs(event.deltaX)) {
        const scrollingLeft = event.deltaY < 0;
        const canScroll = scrollingLeft ? el.scrollLeft > 0 : el.scrollLeft < maxScroll - 1;
        if (!canScroll) return;
        el.scrollLeft += event.deltaY;
        event.preventDefault();
      }
    };
    el.addEventListener('wheel', handleWheel, { passive: false });
    const observer =
      typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(updateTabsScrollState);
    observer?.observe(el);
    return () => {
      el.removeEventListener('wheel', handleWheel);
      observer?.disconnect();
    };
  }, [tabLabelsKey, updateTabsScrollState]);

  useEffect(() => {
    if (!open) return;
    const closeOutside = (event: Event) => {
      const target = event.target;
      // Dropdown options are rendered in a portal outside the filter panel.
      if (target instanceof Element && target.closest('.dropdown-menu')) return;
      if (target instanceof Node && !menuRef.current?.contains(target)) setOpen(false);
    };
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !event.defaultPrevented) {
        event.preventDefault();
        setOpen(false);
        triggerRef.current?.focus();
      }
    };
    document.addEventListener('pointerdown', closeOutside);
    document.addEventListener('focusin', closeOutside);
    document.addEventListener('keydown', closeOnEscape);
    return () => {
      document.removeEventListener('pointerdown', closeOutside);
      document.removeEventListener('focusin', closeOutside);
      document.removeEventListener('keydown', closeOnEscape);
    };
  }, [open]);

  return (
    <div className="emby-library-toolbar">
      {/* 1. Horizontal Library Tabs */}
      {libraries.length > 0 && (
        <div
          className={`emby-library-tabs-wrap ${tabsScrollState.left ? 'can-scroll-left' : ''} ${tabsScrollState.right ? 'can-scroll-right' : ''}`}
        >
          <div
            ref={tabsRef}
            className="emby-library-tabs"
            role="tablist"
            onScroll={updateTabsScrollState}
          >
            {libraries.map((lib) => {
              const isSelected = lib.id === selectedLibraryId;
              const isMovie = lib.collectionType === 'movies';
              return (
                <button
                  key={lib.id}
                  type="button"
                  role="tab"
                  aria-selected={isSelected}
                  className={`emby-library-tab ${isSelected ? 'active' : ''}`}
                  onClick={() => onSelectLibrary(lib.id)}
                >
                  {isMovie ? <Film size={14} /> : <Tv size={14} />}
                  <span>{lib.name}</span>
                </button>
              );
            })}
          </div>
        </div>
      )}

      {/* 2. Controls: Search (left) & Target Language (right) */}
      <div className="emby-library-controls">
        <div className="emby-search-controls">
          <SearchInput
            size="md"
            wrapperClassName="emby-search-box"
            aria-label={t('emby.search_placeholder', {
              defaultValue: 'Search movies and TV shows...',
            })}
            placeholder={t('emby.search_placeholder', {
              defaultValue: 'Search movies and TV shows...',
            })}
            value={searchTerm}
            onValueChange={onSearchChange}
            clearLabel={t('common.clear_search', { defaultValue: 'Clear search' })}
          />

          <FilterMenu
            menuRef={menuRef}
            triggerRef={triggerRef}
            open={open}
            onToggle={() => setOpen((value) => !value)}
            onClear={() => {
              onSubtitleFilterChange('all');
              onSortOrderChange('added-desc');
            }}
            activeFilterCount={activeLabels.length}
            visible={filteredCount}
            total={totalCount}
            hint={
              activeLabels.join(' · ') ||
              t('emby.filter_menu_hint', {
                defaultValue: 'Filter by subtitle status and sort by title or date added.',
              })
            }
          >
            <FilterField
              label={t('projects.sort_label', { defaultValue: 'Sort items' })}
              options={sortOptions}
              value={sortOrder}
              onChange={onSortOrderChange}
            />
            <FilterField
              label={t('emby.subtitle_status', { defaultValue: 'Subtitle status' })}
              options={subtitleOptions}
              value={subtitleFilter}
              onChange={onSubtitleFilterChange}
            />
          </FilterMenu>
        </div>
        <div className="emby-toolbar-select-group">
          <span className="emby-toolbar-label">
            {t('emby.target_lang', { defaultValue: 'Target Language:' })}
          </span>
          <Dropdown
            className="emby-dropdown"
            options={supportedLanguageOptions}
            value={targetLanguage}
            onChange={onTargetLanguageChange}
            aria-label={t('emby.target_lang', { defaultValue: 'Target Language:' })}
          />
        </div>
      </div>
    </div>
  );
}
