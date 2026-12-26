import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { parseSummaryMarkdownBlocks, SummaryMarkdownContent } from '../SummaryMarkdownContent';

const mockOpenUrl = vi.fn().mockResolvedValue(undefined);

vi.mock('../../../services/tauri/platform/opener', () => ({
  openUrl: (...args: unknown[]) => mockOpenUrl(...args),
}));

describe('SummaryMarkdownContent', () => {
  beforeEach(() => {
    mockOpenUrl.mockClear();
  });

  it('renders headings, paragraphs with soft breaks, emphasis, strikethrough, and inline code', () => {
    const markdown = [
      '# Overview',
      '## Key Points',
      '### Details',
      '',
      'First line with **bold**, *italic*, ***both***, ~~old~~, and `const x = 1`.',
      'Second line in same paragraph with snake_case_identifier preserved.',
    ].join('\n');

    const { container } = render(<SummaryMarkdownContent markdown={markdown} />);

    expect(container.querySelector('h4.summary-md-h1')?.textContent).toBe('Overview');
    expect(container.querySelector('h5.summary-md-h2')?.textContent).toBe('Key Points');
    expect(container.querySelector('h6.summary-md-h3')?.textContent).toBe('Details');
    expect(container.querySelector('strong')?.textContent).toBe('bold');
    expect(container.querySelector('em')?.textContent).toBe('italic');
    expect(container.querySelector('del')?.textContent).toBe('old');
    expect(container.querySelector('code')?.textContent).toBe('const x = 1');
    expect(container.textContent).toContain('snake_case_identifier');
    expect(container.querySelectorAll('p.md-p br').length).toBe(1);
  });

  it('renders nested unordered and ordered lists, blockquotes, fenced code, and horizontal rules', () => {
    const markdown = [
      '- Parent item',
      '  - Nested bullet',
      '    1. Deep ordered item',
      '    2. Second ordered item',
      '',
      '> Quoted insight',
      '> Second quote line',
      '',
      '---',
      '',
      '```ts',
      'const value = 42;',
      '```',
    ].join('\n');

    const { container } = render(<SummaryMarkdownContent markdown={markdown} />);

    expect(container.querySelectorAll('ul').length).toBe(2);
    expect(container.querySelectorAll('ol').length).toBe(1);
    expect(container.querySelector('blockquote')?.textContent).toContain('Quoted insight');
    expect(container.querySelector('hr.summary-md-hr')).not.toBeNull();
    expect(container.querySelector('pre code')?.textContent).toBe('const value = 42;');
  });

  it('renders simple GFM tables with semantic headers and keyboard-scrollable wrapper', () => {
    const markdown = [
      '| Owner | Task | Priority |',
      '| :--- | :---: | ---: |',
      '| Alice | Ship **v1** | High |',
      '| Bob | Write `tests` | Medium |',
    ].join('\n');

    const { container } = render(
      <SummaryMarkdownContent markdown={markdown} tableRegionLabel="Action items table" />
    );

    const region = screen.getByRole('region', { name: 'Action items table' });
    expect(region.getAttribute('tabindex')).toBe('0');
    const headers = Array.from(container.querySelectorAll<HTMLTableCellElement>('thead th'));
    expect(headers.map((th) => th.textContent)).toEqual(['Owner', 'Task', 'Priority']);
    expect(headers.every((th) => th.getAttribute('scope') === 'col')).toBe(true);
    expect(headers[1].style.textAlign).toBe('center');
    expect(headers[2].style.textAlign).toBe('right');
    expect(container.querySelectorAll('tbody tr').length).toBe(2);
    expect(container.querySelector('tbody strong')?.textContent).toBe('v1');
    expect(container.querySelector('tbody code')?.textContent).toBe('tests');
  });

  it('opens safe https/mailto links and ignores unsafe schemes', () => {
    const markdown =
      'Visit [Docs](https://example.com/a_(b)) or [Unsafe](javascript:alert(1)) or [Mail](mailto:a@b.com)';

    render(<SummaryMarkdownContent markdown={markdown} />);

    const docsBtn = screen.getByRole('button', { name: 'Docs' });
    expect(docsBtn.getAttribute('data-href')).toBe('https://example.com/a_(b)');
    fireEvent.click(docsBtn);
    expect(mockOpenUrl).toHaveBeenCalledWith('https://example.com/a_(b)');

    const mailBtn = screen.getByRole('button', { name: 'Mail' });
    expect(mailBtn.getAttribute('data-href')).toBe('mailto:a@b.com');
    fireEvent.click(mailBtn);
    expect(mockOpenUrl).toHaveBeenCalledWith('mailto:a@b.com');

    expect(screen.queryByRole('button', { name: 'Unsafe' })).toBeNull();
  });

  it('supports optional link titles, escaped parens, and rejects unsafe or bare schemes', () => {
    const markdown = [
      '[WithTitle](https://example.com/docs "Docs")',
      '[Escaped](https://en.wikipedia.org/wiki/Rust_\\(lang\\))',
      '[Data](data:text/html,<script>alert(1)</script>)',
      '[File](file:///etc/passwd)',
      '[BareMail](mailto:)',
    ].join(' ');

    render(<SummaryMarkdownContent markdown={markdown} />);

    fireEvent.click(screen.getByRole('button', { name: 'WithTitle' }));
    expect(mockOpenUrl).toHaveBeenCalledWith('https://example.com/docs');

    fireEvent.click(screen.getByRole('button', { name: 'Escaped' }));
    expect(mockOpenUrl).toHaveBeenCalledWith('https://en.wikipedia.org/wiki/Rust_(lang)');

    expect(screen.queryByRole('button', { name: 'Data' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'File' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'BareMail' })).toBeNull();
  });

  it('handles compact GFM tables without swallowing following blocks, plus nested blockquotes, loose/0-indexed lists, and double-backtick code', () => {
    const markdown = [
      '| Col A | Col B |',
      '| -- | -: |',
      '| a \\| b | ``x ` y`` |',
      '## Next | Heading',
      '',
      '0. Zero item',
      '  continued line',
      '',
      '1. First item',
      '',
      '> ### Quote Heading',
      '> - Quote bullet',
      '',
      '***italic* and bold**',
      '',
      '```js',
      'const longLine = 1;',
      '```',
    ].join('\n');

    const { container } = render(<SummaryMarkdownContent markdown={markdown} />);

    expect(container.querySelectorAll('tbody tr').length).toBe(1);
    expect(container.querySelector('tbody td')?.textContent).toBe('a | b');
    expect(container.querySelector('tbody code')?.textContent).toBe('x ` y');
    expect(container.querySelector('h5.summary-md-h2')?.textContent).toBe('Next | Heading');
    const ol = container.querySelector('ol');
    expect(ol?.getAttribute('start')).toBe('0');
    expect(ol?.querySelectorAll('li').length).toBe(2);
    expect(ol?.querySelector('li br')).not.toBeNull();
    expect(container.querySelector('blockquote h6')?.textContent).toBe('Quote Heading');
    expect(container.querySelector('blockquote ul li')?.textContent).toBe('Quote bullet');
    expect(container.querySelector('strong em')?.textContent).toBe('italic');
    expect(container.querySelector('pre')?.getAttribute('tabindex')).toBe('0');
  });

  it('gracefully parses partial unclosed streaming markdown without emitting empty headings', () => {
    const blocks = parseSummaryMarkdownBlocks('##   \n\n## Streaming\n\n```json\n{"partial": true');
    expect(blocks).toEqual([
      { type: 'paragraph', lines: ['##'] },
      { type: 'heading', level: 2, text: 'Streaming' },
      { type: 'code', language: 'json', code: '{"partial": true' },
    ]);
    expect(parseSummaryMarkdownBlocks('   \n  ')).toEqual([]);
  });
});
