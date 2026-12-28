import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import type * as ReactI18Next from 'react-i18next';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { EmbyLibrary } from '../../../../../types/emby';
import { EmbyLibraryToolbar } from '../EmbyLibraryToolbar';

vi.mock('react-i18next', async (importOriginal) => {
  const actual = await importOriginal<typeof ReactI18Next>();
  return {
    ...actual,
    useTranslation: () => ({
      t: (key: string, opts?: { defaultValue?: string }) => opts?.defaultValue ?? key,
      i18n: { language: 'en' },
    }),
  };
});

const mockLibraries: EmbyLibrary[] = [
  { id: 'lib-1', name: 'Movies', collectionType: 'movies' },
  { id: 'lib-2', name: 'TV Shows', collectionType: 'tvshows' },
];

function toolbarProps() {
  return {
    libraries: mockLibraries,
    selectedLibraryId: 'lib-1',
    onSelectLibrary: vi.fn(),
    searchTerm: 'Matrix',
    onSearchChange: vi.fn(),
    targetLanguage: 'zh-CN',
    onTargetLanguageChange: vi.fn(),
    filteredCount: 3,
    totalCount: 5,
    subtitleFilter: 'all',
    onSubtitleFilterChange: vi.fn(),
    sortOrder: 'added-desc',
    onSortOrderChange: vi.fn(),
  } as const;
}

describe('EmbyLibraryToolbar', () => {
  afterEach(cleanup);

  it('keeps library tabs and search above the list without selection controls', () => {
    const props = toolbarProps();
    render(<EmbyLibraryToolbar {...props} />);
    expect(screen.getByRole('tab', { name: 'Movies', selected: true })).toBeDefined();
    fireEvent.click(screen.getByRole('tab', { name: 'TV Shows', selected: false }));
    expect(props.onSelectLibrary).toHaveBeenCalledWith('lib-2');
    const search = screen.getByRole('textbox') as HTMLInputElement;
    expect(search.value).toBe('Matrix');
    fireEvent.change(search, { target: { value: 'Inception' } });
    expect(props.onSearchChange).toHaveBeenCalledWith('Inception');
    expect(screen.queryByRole('checkbox')).toBeNull();
  });

  it('combines subtitle status and sorting, with a reset for both', () => {
    const props = toolbarProps();
    const { rerender } = render(<EmbyLibraryToolbar {...props} />);
    expect(screen.queryByRole('dialog')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Filter' }));
    expect(screen.getByRole('button', { name: 'Filter' }).classList.contains('btn-ghost')).toBe(
      true
    );
    expect(screen.getByText('3 / 5')).toBeDefined();
    const status = screen.getByRole('button', { name: 'Subtitle status' });
    expect(status.textContent).toBe('All');
    fireEvent.click(status);
    const option = screen.getByRole('option', { name: 'Missing Subtitles' });
    fireEvent.pointerDown(option);
    fireEvent.focusIn(option);
    fireEvent.click(option);
    const sort = screen.getByRole('button', { name: 'Sort items' });
    expect(sort.textContent).toBe('Recently added');
    fireEvent.click(sort);
    expect(screen.getAllByRole('option').map((option) => option.textContent)).toEqual([
      'Title A-Z',
      'Title Z-A',
      'Recently added',
      'Earliest added',
    ]);
    fireEvent.click(screen.getByRole('option', { name: 'Title Z-A' }));
    expect(props.onSubtitleFilterChange).toHaveBeenCalledWith('missing');
    expect(props.onSortOrderChange).toHaveBeenCalledWith('title-desc');
    rerender(<EmbyLibraryToolbar {...props} subtitleFilter="missing" sortOrder="title-desc" />);
    expect(screen.getByText('Missing Subtitles · Title Z-A')).toBeDefined();
    expect(screen.getByRole('button', { name: 'Filter' }).textContent).toBe('2');
    fireEvent.click(screen.getByRole('button', { name: 'Clear filters' }));
    expect(props.onSubtitleFilterChange).toHaveBeenLastCalledWith('all');
    expect(props.onSortOrderChange).toHaveBeenLastCalledWith('added-desc');
  });

  it('dismisses on Escape or an outside interaction', () => {
    render(<EmbyLibraryToolbar {...toolbarProps()} />);
    const trigger = screen.getByRole('button', { name: 'Filter' });
    fireEvent.click(trigger);
    screen.getByRole('button', { name: 'Subtitle status' }).focus();
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(trigger);
    fireEvent.click(trigger);
    fireEvent.pointerDown(document.body);
    expect(screen.queryByRole('dialog')).toBeNull();
    fireEvent.click(trigger);
    fireEvent.focusIn(screen.getByRole('textbox'));
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});
