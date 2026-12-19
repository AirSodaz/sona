import { describe, expect, it } from 'vitest';
import {
  countTranscriptWords,
  hasTranscriptHtmlChanged,
  replaceAllInHtml,
  replaceRangeInHtml,
} from '../transcriptEditorUtils';

describe('transcriptEditorUtils', () => {
  describe('countTranscriptWords', () => {
    it('ignores HTML tags and Lexical classes while counting CJK chars and words', () => {
      const count = countTranscriptWords([
        {
          text: '<p dir="ltr"><span class="editor-bold"><strong>你好</strong></span> <em>world</em> 123</p>',
        },
        {
          text: '<p>Hello&nbsp;world</p>',
        },
      ]);

      // 你, 好, world, 123, Hello, world => 6
      expect(count).toBe(6);
    });

    it('returns 0 for empty or markup-only segments', () => {
      expect(countTranscriptWords([])).toBe(0);
      expect(countTranscriptWords([{ text: '<p><br></p>' }])).toBe(0);
    });
  });

  describe('hasTranscriptHtmlChanged', () => {
    it('ignores Lexical wrapper tags and b/strong aliases', () => {
      expect(
        hasTranscriptHtmlChanged(
          'Hello <b>world</b>',
          '<p dir="ltr"><span style="white-space: pre-wrap;">Hello </span><strong>world</strong></p>'
        )
      ).toBe(false);
    });

    it('detects text edits and formatting changes', () => {
      expect(
        hasTranscriptHtmlChanged('<p>Hello world</p>', '<p>Hello <strong>world</strong></p>')
      ).toBe(true);
      expect(hasTranscriptHtmlChanged('<p>Hello world</p>', '<p>Hello Sona</p>')).toBe(true);
    });

    it('preserves paragraph boundaries and canonicalizes empty/nested formatting', () => {
      expect(hasTranscriptHtmlChanged('<p>Hello</p><p>World</p>', '<p>HelloWorld</p>')).toBe(true);
      expect(
        hasTranscriptHtmlChanged(
          '<p><b><i>Hi</i></b></p>',
          '<p><span class="editor-italic editor-bold">Hi</span></p>'
        )
      ).toBe(false);
      expect(
        hasTranscriptHtmlChanged('<p><b></b>Hi</p>', '<p><span class="editor-bold"></span>Hi</p>')
      ).toBe(false);
    });
  });

  describe('replaceRangeInHtml / replaceAllInHtml', () => {
    it('preserves inline tags and escapes replacement characters', () => {
      const updated = replaceRangeInHtml(
        '<p>Hello <strong>world</strong> today</p>',
        6,
        5,
        'a < b'
      );
      expect(updated).toBe('<p>Hello <strong>a &lt; b</strong> today</p>');
    });

    it('replaces all non-overlapping matches inside formatted HTML', () => {
      const result = replaceAllInHtml('<p>Foo <em>foo</em> aaa</p>', 'foo', 'bar', false);
      expect(result).toEqual({
        html: '<p>bar <em>bar</em> aaa</p>',
        count: 2,
      });

      const nonOverlapping = replaceAllInHtml('<p>aaa</p>', 'aa', 'b', false);
      expect(nonOverlapping).toEqual({
        html: '<p>ba</p>',
        count: 1,
      });
    });

    it('respects case sensitivity', () => {
      const result = replaceAllInHtml('<p>Foo foo FOO</p>', 'foo', 'bar', true);
      expect(result).toEqual({
        html: '<p>Foo bar FOO</p>',
        count: 1,
      });
    });

    it('uses decoded plain-text offsets for HTML entities without corrupting them', () => {
      // Plain text is "A & B" (length 5): "B" starts at index 4.
      expect(replaceRangeInHtml('<p>A &amp; <strong>B</strong></p>', 4, 1, 'C')).toBe(
        '<p>A &amp; <strong>C</strong></p>'
      );

      // Replacing literal "&" replaces the &amp; entity atomically.
      expect(replaceAllInHtml('<p>A &amp; B</p>', 'A & B', 'X & Y', false)).toEqual({
        html: '<p>X &amp; Y</p>',
        count: 1,
      });

      // Searching for entity name text ("amp") must not match or corrupt "&amp;".
      expect(replaceAllInHtml('<p>A &amp; B</p>', 'amp', 'BROKEN', false)).toEqual({
        html: '<p>A &amp; B</p>',
        count: 0,
      });
    });

    it('keeps replace offsets aligned with extractPlainTextFromHtml for disallowed tags and comments', () => {
      const raw = '<p><!-- note -->Hello <script>x</script> world</p>';
      expect(replaceAllInHtml(raw, 'world', 'there', false)).toEqual({
        html: '<p>&lt;!-- note --&gt;Hello &lt;script&gt;x&lt;/script&gt; there</p>',
        count: 1,
      });
    });
  });
});
