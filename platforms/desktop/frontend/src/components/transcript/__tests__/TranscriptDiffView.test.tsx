import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { TranscriptDiffRow } from '../../../types/transcriptSnapshot';
import { TranscriptDiffView } from '../TranscriptDiffView';

const tMock = vi.fn((key: string, options?: Record<string, unknown>) => {
  if (typeof options?.count === 'number') {
    return `${key}:${options.count}`;
  }
  if (typeof options?.current === 'number' && typeof options?.total === 'number') {
    return `${key}:${options.current}/${options.total}`;
  }
  return key;
});

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: tMock,
  }),
}));

const sampleRows: TranscriptDiffRow[] = [
  {
    id: 'diff-0-0',
    status: 'unchanged',
    snapshotSegment: { id: 's0', start: 0, end: 2, text: 'Unchanged intro', isFinal: true },
    currentSegment: { id: 's0', start: 0, end: 2, text: 'Unchanged intro', isFinal: true },
    snapshotIndex: 0,
    currentIndex: 0,
    changedFields: [],
  },
  {
    id: 'diff-1-1',
    status: 'modified',
    snapshotSegment: {
      id: 's1',
      start: 2,
      end: 5,
      text: '今天讨论Rust并发',
      translation: 'Discuss Rust concurrency',
      speaker: { id: 'a', label: 'Speaker 1', kind: 'anonymous' },
      isFinal: true,
    },
    currentSegment: {
      id: 's1',
      start: 2,
      end: 5,
      text: '今天探讨Rust异步',
      translation: 'Explore Rust async',
      speaker: { id: 'b', label: 'Alice', kind: 'identified' },
      isFinal: true,
    },
    snapshotIndex: 1,
    currentIndex: 1,
    changedFields: ['text', 'translation', 'speaker'],
    textDiff: [
      { kind: 'equal', text: '今天' },
      { kind: 'removed', text: '讨论' },
      { kind: 'added', text: '探讨' },
      { kind: 'equal', text: 'Rust' },
      { kind: 'removed', text: '并发' },
      { kind: 'added', text: '异步' },
    ],
    translationDiff: [
      { kind: 'removed', text: 'Discuss' },
      { kind: 'added', text: 'Explore' },
      { kind: 'equal', text: ' Rust ' },
      { kind: 'removed', text: 'concurrency' },
      { kind: 'added', text: 'async' },
    ],
  },
  {
    id: 'diff-x-2',
    status: 'added',
    currentSegment: { id: 's2', start: 6, end: 8, text: 'Added ending', isFinal: true },
    snapshotIndex: null,
    currentIndex: 2,
    changedFields: [],
  },
];

describe('TranscriptDiffView', () => {
  it('defaults to unified inline view with changes-only filtering and collapsible unchanged gaps', () => {
    render(<TranscriptDiffView rows={sampleRows} />);

    // Unchanged row is collapsed behind a gap button by default.
    expect(screen.queryByText('Unchanged intro')).toBeNull();
    const gapButton = screen.getByRole('button', { name: 'versions.expand_unchanged:1' });
    expect(gapButton).toBeTruthy();

    // Inline spans, speaker diff, and changed field chips render in unified mode.
    expect(screen.getByText('讨论').tagName).toBe('DEL');
    expect(screen.getByText('探讨').tagName).toBe('INS');
    expect(screen.getByText('Speaker 1').tagName).toBe('DEL');
    expect(screen.getByText('Alice').tagName).toBe('INS');
    expect(screen.getByText('versions.field.speaker')).toBeTruthy();

    // Clicking the gap button expands the unchanged context inline.
    fireEvent.click(gapButton);
    expect(screen.getByText('Unchanged intro')).toBeTruthy();
  });

  it('switches between unified inline and side-by-side split modes and triggers single-row restore', () => {
    const onRestoreRow = vi.fn();
    render(
      <TranscriptDiffView
        rows={sampleRows}
        selectable
        selectedRowIds={new Set()}
        onToggleRow={vi.fn()}
        onToggleAll={vi.fn()}
        onRestoreRow={onRestoreRow}
      />
    );

    const splitBtn = screen.getByRole('button', { name: 'versions.view_split' });
    fireEvent.click(splitBtn);
    expect(splitBtn.getAttribute('aria-pressed')).toBe('true');

    // Split view renders both before and after column labels.
    expect(screen.getAllByText('versions.before').length).toBeGreaterThan(0);
    expect(screen.getAllByText('versions.after').length).toBeGreaterThan(0);

    // Clicking single-row restore invokes callback with the row id.
    const restoreButtons = screen.getAllByRole('button', { name: 'versions.restore_single' });
    fireEvent.click(restoreButtons[0]);
    expect(onRestoreRow).toHaveBeenCalledWith('diff-1-1');
  });

  it('navigates between changed rows with prev/next buttons', () => {
    render(<TranscriptDiffView rows={sampleRows} />);

    expect(screen.getByText('1/2')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'versions.next_change' }));
    expect(screen.getByText('2/2')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'versions.prev_change' }));
    expect(screen.getByText('1/2')).toBeTruthy();
  });
});
