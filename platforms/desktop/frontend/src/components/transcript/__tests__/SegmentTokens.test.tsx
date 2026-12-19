import {
  act,
  fireEvent,
  screen,
  render as testingLibraryRender,
  waitFor,
} from '@testing-library/react';
import type { ReactElement } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Match } from '../../../stores/searchStore';
import type { TranscriptSegment } from '../../../types/transcript';
import { ContextMenuProvider } from '../../context-menu/ContextMenuProvider';
import { SegmentTokens } from '../SegmentTokens';

const loggerErrorMock = vi.hoisted(() => vi.fn());

// Mock dependencies
vi.mock('../../../utils/exportFormats', () => ({
  formatDisplayTime: (time: number) => `Time: ${time}`,
}));

vi.mock('../../../utils/logger', () => ({
  logger: {
    error: loggerErrorMock,
  },
}));

const render = (ui: ReactElement) =>
  testingLibraryRender(<ContextMenuProvider>{ui}</ContextMenuProvider>);

describe('SegmentTokens', () => {
  const mockSegment: TranscriptSegment = {
    id: 'seg-1',
    text: 'Hello world',
    start: 0,
    end: 2,
    isFinal: true,
    timing: {
      level: 'token',
      source: 'model',
      units: [
        { text: 'Hello', start: 0, end: 0.5 },
        { text: ' ', start: 0.5, end: 1.0 },
        { text: 'world', start: 1.0, end: 2.0 },
      ],
    },
  };

  const mockOnSeek = vi.fn();
  const mockOnMatchClick = vi.fn();

  const writeTextMock = vi.fn().mockResolvedValue(undefined);

  const renderWithContextMenu = (onSeek = vi.fn()) =>
    render(<SegmentTokens segment={mockSegment} isActive={false} onSeek={onSeek} />);

  const getSegmentRoot = (container: HTMLElement) => {
    const root = container.querySelector<HTMLElement>('p.segment-text');
    expect(root).not.toBeNull();
    return root as HTMLElement;
  };

  beforeEach(() => {
    vi.clearAllMocks();
    writeTextMock.mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: writeTextMock },
    });
    window.getSelection()?.removeAllRanges();
  });

  it('renders segment text correctly', () => {
    render(<SegmentTokens segment={mockSegment} isActive={false} onSeek={mockOnSeek} />);

    screen.getByText('Hello');
    screen.getByText('world');
  });

  it('renders edited segment text when timing text is stale', () => {
    render(
      <SegmentTokens
        segment={{
          ...mockSegment,
          text: 'Edited text',
        }}
        isActive={false}
        onSeek={mockOnSeek}
      />
    );

    screen.getByText('Edited text');
    expect(screen.queryByText('Hello')).toBeNull();
    expect(screen.queryByText('world')).toBeNull();
  });

  it('renders edited punctuation when timing text differs only by punctuation', () => {
    render(
      <SegmentTokens
        segment={{
          ...mockSegment,
          text: 'Hello, world',
        }}
        isActive={false}
        onSeek={mockOnSeek}
      />
    );

    screen.getByText('Hello, world');
  });

  it('applies "partial" class when segment is not final', () => {
    const partialSegment = { ...mockSegment, isFinal: false };
    const { container } = render(
      <SegmentTokens segment={partialSegment} isActive={false} onSeek={mockOnSeek} />
    );

    const paragraph = container.querySelector('p.segment-text');
    expect(paragraph).not.toBeNull();
    expect(paragraph?.classList.contains('partial')).toBe(true);
  });

  it('handles token click (seek)', () => {
    render(<SegmentTokens segment={mockSegment} isActive={false} onSeek={mockOnSeek} />);

    const token = screen.getByText('Hello');
    fireEvent.click(token);

    expect(mockOnSeek).toHaveBeenCalledWith(0);
  });

  it('skips token seek on double click or non-empty text selection', () => {
    render(<SegmentTokens segment={mockSegment} isActive={false} onSeek={mockOnSeek} />);

    const token = screen.getByText('Hello');
    fireEvent.click(token, { detail: 2 });
    expect(mockOnSeek).not.toHaveBeenCalled();

    const textNode = token.firstChild as Text;
    const range = document.createRange();
    range.setStart(textNode, 0);
    range.setEnd(textNode, 3);
    const selection = window.getSelection();
    selection?.removeAllRanges();
    selection?.addRange(range);

    fireEvent.click(token, { detail: 1 });
    expect(mockOnSeek).not.toHaveBeenCalled();
  });

  it('keeps individual timed tokens out of the Tab order', () => {
    const { container } = render(
      <SegmentTokens segment={mockSegment} isActive={false} onSeek={mockOnSeek} />
    );

    const root = getSegmentRoot(container);
    expect(root.tabIndex).toBe(0);
    const token = screen.getByText('Hello');
    expect(token.tabIndex).toBe(-1);
  });

  it('preserves search highlights when edited or formatted text diverges from token timings', () => {
    const matches: Match[] = [
      { startIndex: 6, length: 5, globalIndex: 2, segmentId: 'seg-1', text: 'world' },
    ];
    const activeMatch = matches[0];

    render(
      <SegmentTokens
        segment={{
          ...mockSegment,
          text: '<p>Hello <strong>world</strong>!</p>',
        }}
        isActive={false}
        onSeek={mockOnSeek}
        matches={matches}
        activeMatch={activeMatch}
        onMatchClick={mockOnMatchClick}
      />
    );

    const highlighted = screen.getByText('world');
    expect(highlighted.classList.contains('search-match-active')).toBe(true);
    expect(highlighted.parentElement?.tagName).toBe('STRONG');

    fireEvent.click(highlighted);
    expect(mockOnMatchClick).toHaveBeenCalledWith(2);
  });

  it('aligns search highlights after HTML entities in formatted HTML', () => {
    const matches: Match[] = [
      { startIndex: 4, length: 1, globalIndex: 0, segmentId: 'seg-1', text: 'B' },
    ];

    render(
      <SegmentTokens
        segment={{
          ...mockSegment,
          text: '<p>A &amp; <strong>B</strong></p>',
        }}
        isActive={false}
        onSeek={mockOnSeek}
        matches={matches}
        activeMatch={matches[0]}
        onMatchClick={mockOnMatchClick}
      />
    );

    const highlighted = screen.getByText('B');
    expect(highlighted.classList.contains('search-match-active')).toBe(true);
    expect(highlighted.parentElement?.tagName).toBe('STRONG');
  });

  it('uses the standard custom tooltip for timed tokens on focus and hover', () => {
    vi.useFakeTimers();
    try {
      const { container } = render(
        <SegmentTokens segment={mockSegment} isActive={false} onSeek={mockOnSeek} />
      );

      const firstToken = screen.getByText('Hello');
      const secondToken = screen.getByText('world');
      expect(firstToken.getAttribute('title')).toBeNull();

      fireEvent.focus(firstToken);
      expect(screen.getByRole('tooltip').textContent).toBe('Time: 0');
      expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('top');
      fireEvent.blur(firstToken);
      expect(screen.queryByRole('tooltip')).toBeNull();

      fireEvent.mouseOver(secondToken);
      expect(screen.queryByRole('tooltip')).toBeNull();
      act(() => {
        vi.advanceTimersByTime(250);
      });
      expect(screen.getByRole('tooltip').textContent).toBe('Time: 1');

      fireEvent.mouseLeave(getSegmentRoot(container));
      expect(screen.queryByRole('tooltip')).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('highlights search matches correctly', () => {
    const matches: Match[] = [
      { startIndex: 0, length: 5, globalIndex: 0, segmentId: 'seg-1', text: 'Hello' }, // Matches "Hello"
    ];

    render(
      <SegmentTokens
        segment={mockSegment}
        isActive={false}
        onSeek={mockOnSeek}
        matches={matches}
        activeMatch={null}
        onMatchClick={mockOnMatchClick}
      />
    );

    const token = screen.getByText('Hello');
    expect(token.classList.contains('search-match')).toBe(true);
    expect(token.classList.contains('search-match-active')).toBe(false);
  });

  it('highlights active match correctly', () => {
    const activeMatch: Match = {
      startIndex: 0,
      length: 5,
      globalIndex: 0,
      segmentId: 'seg-1',
      text: 'Hello',
    }; // Matches "Hello"
    const matches: Match[] = [activeMatch];

    render(
      <SegmentTokens
        segment={mockSegment}
        isActive={false}
        onSeek={mockOnSeek}
        matches={matches}
        activeMatch={activeMatch}
        onMatchClick={mockOnMatchClick}
      />
    );

    const token = screen.getByText('Hello');
    expect(token.classList.contains('search-match-active')).toBe(true);
  });

  it('handles match click', () => {
    const matches: Match[] = [
      { startIndex: 0, length: 5, globalIndex: 1, segmentId: 'seg-1', text: 'Hello' }, // Matches "Hello"
    ];

    render(
      <SegmentTokens
        segment={mockSegment}
        isActive={false}
        onSeek={mockOnSeek}
        matches={matches}
        activeMatch={null}
        onMatchClick={mockOnMatchClick}
      />
    );

    const token = screen.getByText('Hello');
    fireEvent.click(token);

    expect(mockOnMatchClick).toHaveBeenCalledWith(1);
    expect(mockOnSeek).toHaveBeenCalledWith(0);
  });

  it('copies a non-empty selection contained by the current segment', async () => {
    const { container } = renderWithContextMenu();
    const root = getSegmentRoot(container);
    const helloText = screen.getByText('Hello').firstChild;
    expect(helloText).not.toBeNull();

    const range = document.createRange();
    range.setStart(helloText as Text, 1);
    range.setEnd(helloText as Text, 5);
    const selection = window.getSelection();
    selection?.removeAllRanges();
    selection?.addRange(range);

    fireEvent.contextMenu(root, { clientX: 80, clientY: 120 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'Copy' }));

    await waitFor(() => {
      expect(writeTextMock).toHaveBeenCalledWith('ello');
    });
  });

  it('copies the rendered segment text when there is no contained selection', async () => {
    const { container } = renderWithContextMenu();
    const root = getSegmentRoot(container);

    window.getSelection()?.removeAllRanges();
    fireEvent.contextMenu(root, { clientX: 80, clientY: 120 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'Copy' }));

    await waitFor(() => {
      expect(writeTextMock).toHaveBeenCalledWith('Hello world');
    });
  });

  it('falls back to the segment text when the selection crosses its boundary', async () => {
    const { container } = renderWithContextMenu();
    const root = getSegmentRoot(container);
    const outside = document.createElement('span');
    outside.textContent = 'outside';
    root.after(outside);
    const helloText = screen.getByText('Hello').firstChild as Text;
    const outsideText = outside.firstChild as Text;
    const range = document.createRange();
    range.setStart(helloText, 0);
    range.setEnd(outsideText, outsideText.length);
    const selection = window.getSelection();
    selection?.removeAllRanges();
    selection?.addRange(range);

    fireEvent.contextMenu(root, { clientX: 80, clientY: 120 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'Copy' }));

    await waitFor(() => expect(writeTextMock).toHaveBeenCalledWith('Hello world'));
  });

  it('selects only the rendered content of the current segment', () => {
    const { container } = renderWithContextMenu();
    const root = getSegmentRoot(container);

    fireEvent.contextMenu(root, { clientX: 80, clientY: 120 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'Select All' }));

    const selection = window.getSelection();
    expect(selection?.toString()).toBe('Hello world');
    expect(root.contains(selection?.getRangeAt(0).startContainer ?? null)).toBe(true);
    expect(root.contains(selection?.getRangeAt(0).endContainer ?? null)).toBe(true);
  });

  it.each([
    { key: 'F10', shiftKey: true },
    { key: 'ContextMenu', shiftKey: false },
  ])('opens from $key and restores focus on Escape', ({ key, shiftKey }) => {
    const { container } = renderWithContextMenu();
    const root = getSegmentRoot(container);
    root.focus();

    fireEvent.keyDown(root, { key, shiftKey });

    const menu = screen.getByRole('menu', { name: 'Text editing actions' });
    expect(menu).not.toBeNull();
    fireEvent.keyDown(menu, { key: 'Escape' });
    expect(document.activeElement).toBe(root);
  });

  it('does not seek when opening or using the readonly segment menu', () => {
    const onSeek = vi.fn();
    renderWithContextMenu(onSeek);

    fireEvent.contextMenu(screen.getByText('Hello'), { clientX: 80, clientY: 120 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'Select All' }));

    expect(onSeek).not.toHaveBeenCalled();
  });

  it('disables copy when the Clipboard API is unavailable', () => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: undefined,
    });
    const { container } = renderWithContextMenu();

    fireEvent.contextMenu(getSegmentRoot(container), { clientX: 80, clientY: 120 });

    expect((screen.getByRole('menuitem', { name: 'Copy' }) as HTMLButtonElement).disabled).toBe(
      true
    );
  });

  it('logs clipboard failures without surfacing them', async () => {
    const copyError = new Error('clipboard denied');
    writeTextMock.mockRejectedValueOnce(copyError);
    const { container } = renderWithContextMenu();

    fireEvent.contextMenu(getSegmentRoot(container), { clientX: 80, clientY: 120 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'Copy' }));

    await waitFor(() => {
      expect(loggerErrorMock).toHaveBeenCalledWith(
        '[ReadonlySegmentContextMenu] Failed to copy text:',
        copyError
      );
    });
  });

  it('closes the readonly menu when its virtualized segment unmounts', () => {
    const result = renderWithContextMenu();
    const root = getSegmentRoot(result.container);
    fireEvent.contextMenu(root, { clientX: 80, clientY: 120 });
    screen.getByRole('menu');

    result.rerender(
      <ContextMenuProvider>
        <div>Segment removed</div>
      </ContextMenuProvider>
    );

    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('unwraps paragraph tags when rendering search highlights inside segment-text', () => {
    const { container } = render(
      <SegmentTokens
        segment={{
          id: 'seg-html',
          text: '<p>Hello <strong>world</strong></p>',
          start: 0,
          end: 2,
          isFinal: true,
        }}
        isActive={false}
        onSeek={mockOnSeek}
        matches={[
          { segmentId: 'seg-html', startIndex: 6, length: 5, text: 'world', globalIndex: 0 },
        ]}
        activeMatch={{
          segmentId: 'seg-html',
          startIndex: 6,
          length: 5,
          text: 'world',
          globalIndex: 0,
        }}
        onMatchClick={mockOnMatchClick}
      />
    );

    const root = getSegmentRoot(container);
    expect(root.querySelector('p')).toBeNull();
    expect(root.querySelector('.search-match-active')?.textContent).toBe('world');
  });
});
