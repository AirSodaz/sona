import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ReleaseNotesContent } from '../ReleaseNotesContent';

const openUrlMock = vi.fn();

vi.mock('../../services/tauri/platform/opener', () => ({
  openUrl: (...args: unknown[]) => openUrlMock(...args),
}));

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (_key: string, options?: Record<string, unknown>) =>
      (options?.defaultValue as string) ?? _key,
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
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

  it('collapses Other Changes when primary sections exist and expands when sole section', () => {
    const mixed = [
      '<!-- sona-nightly: from=abc1234 to=def5678 to_build=45 -->',
      '',
      '### Features',
      '',
      '- **desktop:** polished release notes',
      '',
      '### Other Changes',
      '',
      '- chore: bump dependencies',
      '',
      '**Full Changelog**: https://github.com/AirSodaz/sona/compare/abc1234...def5678',
    ].join('\n');

    const { rerender } = render(<ReleaseNotesContent body={mixed} />);

    expect(screen.queryByText(/sona-nightly/)).toBeNull();
    expect(screen.queryByText(/Full Changelog/)).toBeNull();
    expect(screen.queryByText('chore: bump dependencies')).toBeNull();

    const toggle = screen.getByRole('button', { name: /Other Changes \(1\)/ });
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    fireEvent.click(toggle);
    expect(toggle.getAttribute('aria-expanded')).toBe('true');
    expect(screen.getByText('chore: bump dependencies')).toBeDefined();

    rerender(<ReleaseNotesContent body={'### Other Changes\n\n- chore: update workflow'} />);
    expect(screen.getByText('chore: update workflow')).toBeDefined();
  });
});
