import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ReleaseNotesContent } from '../ReleaseNotesContent';

const openUrlMock = vi.fn();

vi.mock('../../services/tauri/platform/opener', () => ({
  openUrl: (...args: unknown[]) => openUrlMock(...args),
}));

describe('ReleaseNotesContent', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    openUrlMock.mockResolvedValue(undefined);
  });

  it('renders headings, bullet lists, bold text, inline code, safe links, and PR links', () => {
    const markdown = [
      '### Features',
      '',
      '- **desktop:** add `ReleaseNotesModal` viewer (#625)',
      '- Read the [full guide](https://github.com/AirSodaz/sona/releases/tag/v0.10.13)',
      '',
      '### Fixes',
      '',
      '- Ignore [unsafe](javascript:void) links safely',
    ].join('\n');

    render(<ReleaseNotesContent body={markdown} />);

    expect(screen.getByRole('heading', { level: 4, name: 'Features' })).toBeDefined();
    expect(screen.getByRole('heading', { level: 4, name: 'Fixes' })).toBeDefined();
    expect(screen.getByText('desktop:').tagName).toBe('STRONG');
    expect(screen.getByText('ReleaseNotesModal').tagName).toBe('CODE');

    // Unsafe link renders plain label text, never a clickable button/anchor.
    expect(screen.queryByRole('button', { name: 'unsafe' })).toBeNull();
    expect(
      screen.getByText(
        (_, element) =>
          element?.tagName === 'LI' && element.textContent === 'Ignore unsafe links safely'
      )
    ).toBeDefined();

    fireEvent.click(screen.getByRole('button', { name: '(#625)' }));
    expect(openUrlMock).toHaveBeenCalledWith('https://github.com/AirSodaz/sona/pull/625');

    fireEvent.click(screen.getByRole('button', { name: 'full guide' }));
    expect(openUrlMock).toHaveBeenCalledWith(
      'https://github.com/AirSodaz/sona/releases/tag/v0.10.13'
    );
  });

  it('shows empty text for blank or placeholder release notes', () => {
    const { rerender } = render(
      <ReleaseNotesContent body="See release page for details" emptyText="Empty notes" />
    );
    expect(screen.getByText('Empty notes')).toBeDefined();

    rerender(
      <ReleaseNotesContent body="Nightly build from commit abc123" emptyText="Empty notes" />
    );
    expect(screen.getByText('Empty notes')).toBeDefined();
  });
});
