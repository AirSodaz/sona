import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import type * as ReactI18Next from 'react-i18next';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { EmbySubmitBar } from '../EmbySubmitBar';

vi.mock('react-i18next', async (importOriginal) => {
  const actual = await importOriginal<typeof ReactI18Next>();
  return {
    ...actual,
    useTranslation: () => ({
      t: (key: string, opts?: { defaultValue?: string; count?: number }) => {
        if (key === 'emby.submit_btn_compact') {
          return `Transcribe (${opts?.count ?? 0})`;
        }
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
    const master = screen.getByRole('checkbox', { name: 'Select All' }) as HTMLInputElement;
    expect(master.disabled).toBe(true);
    expect(master.checked).toBe(false);
    expect(master.indeterminate).toBe(false);
    expect(screen.getByText('Selected 0 / 0 items')).toBeDefined();
    expect(screen.getByRole('button', { name: 'Transcribe (0)' }).hasAttribute('disabled')).toBe(
      true
    );
    expect(screen.getAllByRole('checkbox')).toHaveLength(1);
    expect(screen.queryByText(/Subtitle Mode|Overwrite/i)).toBeNull();
  });

  it('tracks partial and full selection and submits the selected items', () => {
    const props = { totalSelectableCount: 5, onToggleSelectAll: vi.fn(), onSubmitBatch: vi.fn() };
    const { rerender } = render(<EmbySubmitBar {...props} selectedCount={2} />);
    const master = screen.getByRole('checkbox', { name: 'Select All' }) as HTMLInputElement;
    expect(master.indeterminate).toBe(true);
    expect(screen.getByText('Selected 2 / 5 items')).toBeDefined();
    fireEvent.click(master);
    expect(props.onToggleSelectAll).toHaveBeenCalledTimes(1);
    rerender(<EmbySubmitBar {...props} selectedCount={5} />);
    expect(master.indeterminate).toBe(false);
    expect(master.checked).toBe(true);
    fireEvent.click(screen.getByRole('button', { name: 'Transcribe (5)' }));
    expect(props.onSubmitBatch).toHaveBeenCalledTimes(1);
  });

  it('disables both actions while loading and displays the submission notice', () => {
    render(
      <EmbySubmitBar
        selectedCount={3}
        totalSelectableCount={3}
        onToggleSelectAll={vi.fn()}
        onSubmitBatch={vi.fn()}
        disabled
        submittedNotice="Added 3 items to queue"
      />
    );
    expect(screen.getByRole('checkbox').hasAttribute('disabled')).toBe(true);
    expect(screen.getByRole('button', { name: 'Transcribe (3)' }).hasAttribute('disabled')).toBe(
      true
    );
    expect(screen.getByRole('status').textContent).toBe('Added 3 items to queue');
  });
});
