import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import type * as ReactI18Next from 'react-i18next';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { EmbyPaginationBar } from '../EmbyPaginationBar';

vi.mock('react-i18next', async (importOriginal) => {
  const actual = await importOriginal<typeof ReactI18Next>();
  return {
    ...actual,
    useTranslation: () => ({
      t: (_key: string, opts?: { defaultValue?: string }) => opts?.defaultValue ?? _key,
      i18n: { language: 'en' },
    }),
  };
});

describe('EmbyPaginationBar', () => {
  afterEach(cleanup);

  it('allows jumping directly to a typed page via Go button or Enter', () => {
    const onPageChange = vi.fn();
    render(
      <EmbyPaginationBar
        currentPage={2}
        totalPages={10}
        totalCount={500}
        pageSize={50}
        onPageChange={onPageChange}
        onPageSizeChange={vi.fn()}
      />
    );

    const input = screen.getByRole('textbox', { name: 'Jump to page' }) as HTMLInputElement;
    expect(input.value).toBe('2');

    // Strips non-digit characters and submits via Go button
    fireEvent.change(input, { target: { value: '7a' } });
    expect(input.value).toBe('7');
    fireEvent.click(screen.getByRole('button', { name: 'Go' }));
    expect(onPageChange).toHaveBeenCalledWith(7);

    // Clamps values above totalPages on form submit (Enter)
    fireEvent.change(input, { target: { value: '99' } });
    fireEvent.submit(input.closest('form')!);
    expect(onPageChange).toHaveBeenLastCalledWith(10);
    expect(input.value).toBe('10');

    // Clamps 0 up to 1
    fireEvent.change(input, { target: { value: '0' } });
    fireEvent.submit(input.closest('form')!);
    expect(onPageChange).toHaveBeenLastCalledWith(1);
    expect(input.value).toBe('1');
  });

  it('resets empty input without triggering page change and syncs with currentPage prop', () => {
    const onPageChange = vi.fn();
    const { rerender } = render(
      <EmbyPaginationBar
        currentPage={3}
        totalPages={8}
        totalCount={400}
        pageSize={50}
        onPageChange={onPageChange}
        onPageSizeChange={vi.fn()}
      />
    );

    const input = screen.getByRole('textbox', { name: 'Jump to page' }) as HTMLInputElement;
    fireEvent.change(input, { target: { value: '' } });
    fireEvent.submit(input.closest('form')!);
    expect(onPageChange).not.toHaveBeenCalled();
    expect(input.value).toBe('3');

    // Entering the current page does not trigger a redundant call
    fireEvent.change(input, { target: { value: '3' } });
    fireEvent.submit(input.closest('form')!);
    expect(onPageChange).not.toHaveBeenCalled();

    // Syncs when currentPage prop updates externally
    rerender(
      <EmbyPaginationBar
        currentPage={6}
        totalPages={8}
        totalCount={400}
        pageSize={50}
        onPageChange={onPageChange}
        onPageSizeChange={vi.fn()}
      />
    );
    expect(input.value).toBe('6');
  });
});
