import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ReleaseNotesContent } from '../ReleaseNotesContent';

const openUrlMock = vi.fn();

vi.mock('../../services/tauri/platform/opener', () => ({
  openUrl: (...args: unknown[]) => openUrlMock(...args),
}));

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) => {
      if (key === 'settings.update_other_changes_toggle') {
        return `Other Changes (${options?.count ?? 0})`;
      }
      return (options?.defaultValue as string) ?? key;
    },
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
    const scopeBadge = screen.getByText('desktop');
    expect(scopeBadge.className).toContain('release-notes-scope-badge');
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

    // Canonical "Other" heading uses the same localized toggle formatting as "Other Changes".
    rerender(
      <ReleaseNotesContent
        body={'### Features\n\n- feat: item\n\n### Other\n\n- chore: tidy\n- docs: sync'}
      />
    );
    expect(screen.getByRole('button', { name: /Other Changes \(2\)/ })).toBeDefined();
  });

  it('supports balanced parentheses and titles in Markdown links', () => {
    const markdown = [
      '- See [wiki](https://en.wikipedia.org/wiki/Foo_(bar)) for details',
      '- Read [titled](https://example.com/guide "Guide title") too',
    ].join('\n');

    render(<ReleaseNotesContent body={markdown} />);

    fireEvent.click(screen.getByRole('button', { name: 'wiki' }));
    expect(openUrlMock).toHaveBeenCalledWith('https://en.wikipedia.org/wiki/Foo_(bar)');

    fireEvent.click(screen.getByRole('button', { name: 'titled' }));
    expect(openUrlMock).toHaveBeenCalledWith('https://example.com/guide');
  });

  it('matches heading classifications on whole words and does not relabel non-canonical Other headings', () => {
    const markdown = [
      '### Features',
      '',
      '- feat: primary item',
      '',
      '### Other Platforms Support',
      '',
      '- chore: arm64 support',
      '',
      '### Prefix handling',
      '',
      '- refactor: keep prefix stable',
    ].join('\n');

    const { container } = render(<ReleaseNotesContent body={markdown} />);

    expect(
      screen.getByRole('heading', { level: 4, name: 'Other Platforms Support' })
    ).toBeDefined();
    expect(screen.queryByRole('button', { name: /Other Changes/ })).toBeNull();
    expect(screen.getByText('chore: arm64 support')).toBeDefined();
    expect(container.querySelector('.release-notes-section-fixes')).toBeNull();
    expect(screen.getByRole('heading', { level: 4, name: 'Prefix handling' })).toBeDefined();
  });

  it('renders fenced code blocks without parsing inner headings or bullets', () => {
    const markdown = [
      '### Features',
      '',
      '- Run the CLI with:',
      '',
      '```bash',
      '# Not a heading',
      '- not a bullet',
      'sona --version',
      '```',
    ].join('\n');

    const { container } = render(<ReleaseNotesContent body={markdown} />);

    expect(screen.queryByRole('heading', { name: 'Not a heading' })).toBeNull();
    const pre = container.querySelector('pre.release-notes-code-block');
    expect(pre).not.toBeNull();
    expect(pre?.textContent).toBe('# Not a heading\n- not a bullet\nsona --version');
  });

  it('keeps non-prefix bold text as strong while extracting leading scope prefixes', () => {
    const markdown = [
      '### Performance',
      '',
      '- **onnx-nmt:** cut latency with **KV-cache** reuse',
    ].join('\n');

    render(<ReleaseNotesContent body={markdown} />);

    expect(screen.getByText('onnx-nmt').className).toContain('release-notes-scope-badge');
    expect(screen.getByText('KV-cache').tagName).toBe('STRONG');
  });

  it('links every PR number in multi-PR groups and keeps all entries sharing the same PR tag', () => {
    const markdown = [
      '### Features',
      '',
      '- **desktop:** refined animations (#640, #641)',
      '- **desktop:** media server pagination (#645)',
      '',
      '### Fixes',
      '',
      '- **media-server:** unify legacy Emby client (#645)',
    ].join('\n');

    render(<ReleaseNotesContent body={markdown} />);

    fireEvent.click(screen.getByRole('button', { name: '#640' }));
    expect(openUrlMock).toHaveBeenCalledWith('https://github.com/AirSodaz/sona/pull/640');
    fireEvent.click(screen.getByRole('button', { name: '#641' }));
    expect(openUrlMock).toHaveBeenCalledWith('https://github.com/AirSodaz/sona/pull/641');

    const pr645Buttons = screen.getAllByRole('button', { name: '(#645)' });
    expect(pr645Buttons).toHaveLength(2);
    expect(screen.getByText(/media server pagination/)).toBeDefined();
    expect(screen.getByText(/unify legacy Emby client/)).toBeDefined();
  });

  it('handles Chinese commas, duplicate PRs, trailing punctuation, and malformed groups', () => {
    const markdown = [
      '### Fixes',
      '',
      '- **desktop:** handle mixed list (#640， #641, #640).',
      '- **core:** leave malformed group (#640, oops) as plain text',
    ].join('\n');

    render(<ReleaseNotesContent body={markdown} />);

    const pr640Buttons = screen.getAllByRole('button', { name: '#640' });
    expect(pr640Buttons).toHaveLength(2);
    fireEvent.click(screen.getByRole('button', { name: '#641' }));
    expect(openUrlMock).toHaveBeenCalledWith('https://github.com/AirSodaz/sona/pull/641');

    // Malformed group must not become clickable PR buttons.
    expect(screen.queryByRole('button', { name: '(#640, oops)' })).toBeNull();
    expect(screen.getByText(/leave malformed group/)).toBeDefined();
  });
});
