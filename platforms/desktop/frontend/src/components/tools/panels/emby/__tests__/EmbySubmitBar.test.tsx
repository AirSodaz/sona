import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import type * as ReactI18Next from 'react-i18next';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { EmbySubmitBar } from '../EmbySubmitBar';

vi.mock('react-i18next', async (importOriginal) => {
  const actual = await importOriginal<typeof ReactI18Next>();
  return {
    ...actual,
    useTranslation: () => ({
      t: (key: string, opts?: { defaultValue?: string }) => {
        return opts?.defaultValue ?? key;
      },
      i18n: { language: 'en' },
    }),
  };
});

describe('EmbySubmitBar', () => {
  afterEach(cleanup);

  it('only shows selection, count and transcription controls and disables them for empty results', () => {
    render(
      <EmbySubmitBar
        selectedCount={0}
        totalSelectableCount={0}
        onToggleSelectAll={vi.fn()}
        onSubmitBatch={vi.fn()}
      />
    );
    const selectAll = screen.getByRole('button', { name: 'Select All' });
    expect(selectAll.hasAttribute('disabled')).toBe(true);
    expect(selectAll.getAttribute('aria-pressed')).toBe('false');
    expect(screen.getByText('0 selected')).toBeDefined();
    expect(screen.getByRole('button', { name: 'Transcribe' }).hasAttribute('disabled')).toBe(true);
    expect(screen.queryByRole('checkbox')).toBeNull();
    expect(screen.queryByText(/Subtitle Mode|Overwrite/i)).toBeNull();
  });

  it('tracks partial and full selection and submits the selected items', () => {
    const props = { totalSelectableCount: 5, onToggleSelectAll: vi.fn(), onSubmitBatch: vi.fn() };
    const { rerender } = render(<EmbySubmitBar {...props} selectedCount={2} />);
    const selectAll = screen.getByRole('button', { name: 'Select All' });
    expect(selectAll.getAttribute('aria-pressed')).toBe('false');
    expect(screen.getByText('2 selected')).toBeDefined();
    fireEvent.click(selectAll);
    expect(props.onToggleSelectAll).toHaveBeenCalledWith(true);
    rerender(<EmbySubmitBar {...props} selectedCount={5} />);
    expect(selectAll.getAttribute('aria-pressed')).toBe('true');
    fireEvent.click(selectAll);
    expect(props.onToggleSelectAll).toHaveBeenLastCalledWith(false);
    fireEvent.click(screen.getByRole('button', { name: 'Transcribe' }));
    expect(props.onSubmitBatch).toHaveBeenCalledTimes(1);
  });

  it('supports toggling all missing subtitles independently', () => {
    const onToggleSelectMissing = vi.fn();
    const props = {
      selectedCount: 1,
      totalSelectableCount: 5,
      missingSelectableCount: 3,
      onToggleSelectAll: vi.fn(),
      onToggleSelectMissing,
      onSubmitBatch: vi.fn(),
    };
    const { rerender } = render(<EmbySubmitBar {...props} isAllMissingSelected={false} />);
    const missingBtn = screen.getByRole('button', { name: 'Select Missing Subtitles' });
    expect(missingBtn.hasAttribute('disabled')).toBe(false);
    expect(missingBtn.getAttribute('aria-pressed')).toBe('false');
    fireEvent.click(missingBtn);
    expect(onToggleSelectMissing).toHaveBeenCalledTimes(1);

    rerender(<EmbySubmitBar {...props} isAllMissingSelected />);
    expect(
      screen.getByRole('button', { name: 'Select Missing Subtitles' }).getAttribute('aria-pressed')
    ).toBe('true');

    rerender(<EmbySubmitBar {...props} missingSelectableCount={0} isAllMissingSelected={false} />);
    expect(
      screen.getByRole('button', { name: 'Select Missing Subtitles' }).hasAttribute('disabled')
    ).toBe(true);
  });

  it('disables both actions while loading and displays the submission notice', () => {
    render(
      <EmbySubmitBar
        selectedCount={3}
        totalSelectableCount={3}
        missingSelectableCount={2}
        onToggleSelectAll={vi.fn()}
        onToggleSelectMissing={vi.fn()}
        onSubmitBatch={vi.fn()}
        disabled
        submittedNotice="Added 3 items to queue"
      />
    );
    expect(screen.getByRole('button', { name: 'Select All' }).hasAttribute('disabled')).toBe(true);
    expect(
      screen.getByRole('button', { name: 'Select Missing Subtitles' }).hasAttribute('disabled')
    ).toBe(true);
    expect(screen.getByRole('button', { name: 'Transcribe' }).hasAttribute('disabled')).toBe(true);
    expect(screen.getByRole('status').textContent).toBe('Added 3 items to queue');
  });
});
