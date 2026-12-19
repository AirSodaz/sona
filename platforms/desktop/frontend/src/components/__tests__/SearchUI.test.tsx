import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { SearchUI } from '../SearchUI';

// Mock stores
const mockUseSearchStore = vi.fn();
const mockUseTranscriptSessionStore = vi.fn();

vi.mock('../../stores/searchStore', () => ({
  useSearchStore: () => mockUseSearchStore(),
}));

vi.mock('../../stores/transcriptSessionStore', () => ({
  useTranscriptSessionStore: (selector: any) => mockUseTranscriptSessionStore(selector),
}));

// Mock icons
vi.mock('../Icons', () => ({
  ChevronUpIcon: () => <span data-testid="chevron-up">Up</span>,
  ChevronDownIcon: () => <span data-testid="chevron-down">Down</span>,
  CloseIcon: () => <span data-testid="close">Close</span>,
}));

// Mock translation
vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: string | { defaultValue?: string }) =>
      typeof options === 'string' ? options : (options?.defaultValue ?? key),
  }),
}));

describe('SearchUI', () => {
  const defaultSearchState = {
    isOpen: true,
    query: '',
    matches: [],
    currentMatchIndex: 0,
    close: vi.fn(),
    setQuery: vi.fn(),
    nextMatch: vi.fn(),
    prevMatch: vi.fn(),
    performSearch: vi.fn(),
  };

  beforeEach(() => {
    vi.clearAllMocks();
    mockUseSearchStore.mockReturnValue(defaultSearchState);
    mockUseTranscriptSessionStore.mockImplementation((selector: any) => {
      // If selector is a function, call it with mock state
      if (typeof selector === 'function') {
        return selector({ segments: [] });
      }
      return [];
    });
  });

  it('renders nothing when not open', () => {
    mockUseSearchStore.mockReturnValue({ ...defaultSearchState, isOpen: false });
    const { container } = render(<SearchUI />);
    expect(container.firstChild).toBeNull();
  });

  it('renders search input when open', () => {
    render(<SearchUI />);
    screen.getByRole('search');
    screen.getByPlaceholderText('Find in transcript...');
  });

  it('updates query on input change', () => {
    render(<SearchUI />);
    const input = screen.getByPlaceholderText('Find in transcript...');
    fireEvent.change(input, { target: { value: 'hello' } });
    expect(defaultSearchState.setQuery).toHaveBeenCalledWith('hello');
  });

  it('displays match count correctly (0/0)', () => {
    mockUseSearchStore.mockReturnValue({
      ...defaultSearchState,
      query: 'foo',
      matches: [],
      currentMatchIndex: 0,
    });
    render(<SearchUI />);
    // "0/0" is rendered when query exists but matches is empty
    screen.getByText('0/0');
  });

  it('displays match count correctly with matches (1/5)', () => {
    mockUseSearchStore.mockReturnValue({
      ...defaultSearchState,
      query: 'foo',
      matches: [1, 2, 3, 4, 5], // Mock matches array
      currentMatchIndex: 0,
    });
    render(<SearchUI />);
    screen.getByText('1/5');
  });

  it('displays empty string when no query', () => {
    mockUseSearchStore.mockReturnValue({
      ...defaultSearchState,
      query: '',
      matches: [],
      currentMatchIndex: 0,
    });
    render(<SearchUI />);
    // Should not show 0/0. Text should be empty.
    // Getting empty text is tricky with getByText.
    // We can query by class name.
    const { container } = render(<SearchUI />);
    const count = container.querySelector('.search-count');
    expect(count).not.toBeNull();
    expect(count?.textContent).toBe('');
  });

  it('calls nextMatch on Enter', () => {
    render(<SearchUI />);
    const input = screen.getByPlaceholderText('Find in transcript...');
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(defaultSearchState.nextMatch).toHaveBeenCalled();
  });

  it('calls prevMatch on Shift+Enter', () => {
    render(<SearchUI />);
    const input = screen.getByPlaceholderText('Find in transcript...');
    fireEvent.keyDown(input, { key: 'Enter', shiftKey: true });
    expect(defaultSearchState.prevMatch).toHaveBeenCalled();
  });

  it('calls close on Escape', () => {
    render(<SearchUI />);
    const input = screen.getByPlaceholderText('Find in transcript...');
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(defaultSearchState.close).toHaveBeenCalled();
  });

  it('ignores Enter while IME is composing', () => {
    render(<SearchUI />);
    const input = screen.getByPlaceholderText('Find in transcript...');
    fireEvent.keyDown(input, { key: 'Enter', isComposing: true });
    expect(defaultSearchState.nextMatch).not.toHaveBeenCalled();
  });

  it('renders replace row and triggers replace actions when expanded', () => {
    const onReplaceCurrent = vi.fn();
    const onReplaceAll = vi.fn();
    const setReplaceQuery = vi.fn();
    const toggleReplace = vi.fn();
    mockUseTranscriptSessionStore.mockImplementation((selector: any) =>
      typeof selector === 'function'
        ? selector({
            segments: [{ id: '1', start: 0, end: 1, text: 'hello world', isFinal: true }],
          })
        : []
    );
    mockUseSearchStore.mockReturnValue({
      ...defaultSearchState,
      query: 'hello',
      replaceQuery: 'world',
      isReplaceOpen: true,
      matches: [{ segmentId: '1', startIndex: 0, length: 5, text: 'hello' }],
      currentMatchIndex: 0,
      setReplaceQuery,
      toggleReplace,
    });

    render(<SearchUI onReplaceCurrent={onReplaceCurrent} onReplaceAll={onReplaceAll} />);

    const replaceInput = screen.getByPlaceholderText('Replace with...');
    fireEvent.change(replaceInput, { target: { value: 'sona' } });
    expect(setReplaceQuery).toHaveBeenCalledWith('sona');

    fireEvent.click(screen.getByRole('button', { name: 'Replace' }));
    expect(onReplaceCurrent).toHaveBeenCalledOnce();

    fireEvent.click(screen.getByRole('button', { name: 'Replace All' }));
    expect(onReplaceAll).toHaveBeenCalledOnce();

    fireEvent.keyDown(replaceInput, { key: 'Enter', isComposing: true });
    expect(onReplaceCurrent).toHaveBeenCalledOnce();

    fireEvent.keyDown(replaceInput, { key: 'Enter' });
    expect(onReplaceCurrent).toHaveBeenCalledTimes(2);
  });

  it('disables Replace actions when a match references a missing segment', () => {
    mockUseSearchStore.mockReturnValue({
      ...defaultSearchState,
      query: 'hello',
      replaceQuery: 'world',
      isReplaceOpen: true,
      matches: [{ segmentId: 'missing', startIndex: 0, length: 5, text: 'hello' }],
      currentMatchIndex: 0,
      setReplaceQuery: vi.fn(),
      toggleReplace: vi.fn(),
    });

    render(<SearchUI onReplaceCurrent={vi.fn()} onReplaceAll={vi.fn()} />);

    expect((screen.getByRole('button', { name: 'Replace' }) as HTMLButtonElement).disabled).toBe(
      true
    );
    expect(
      (screen.getByRole('button', { name: 'Replace All' }) as HTMLButtonElement).disabled
    ).toBe(true);
  });
});
