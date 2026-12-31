use std::ops::Range;

use bitflags::bitflags;

bitflags! {
    /// Inline character formatting flags matching Sona's Lexical segment editor
    /// (`bold`, `italic`, `underline`, `strikethrough`, `code`).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub struct InlineFormatFlags: u8 {
        const BOLD          = 0b0000_0001;
        const ITALIC        = 0b0000_0010;
        const UNDERLINE     = 0b0000_0100;
        const STRIKETHROUGH = 0b0000_1000;
        const CODE          = 0b0001_0000;
    }
}

/// Non-overlapping, UTF-8 byte-aligned formatting span within `RichTextDocument`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyledSpan {
    pub start: usize,
    pub end: usize,
    pub formats: InlineFormatFlags,
}

impl StyledSpan {
    pub fn new(start: usize, end: usize, formats: InlineFormatFlags) -> Self {
        Self {
            start,
            end,
            formats,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.start >= self.end
    }
}

/// Pure-Rust inline rich-text document model backing GPUI's `SegmentEditor`.
///
/// Invariants:
/// - All span bounds lie on valid UTF-8 char boundaries within `0..=text.len()`.
/// - Spans are strictly ordered, non-overlapping, non-empty, and never have
///   `InlineFormatFlags::empty()`.
/// - Adjacent spans with identical `formats` are automatically coalesced.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RichTextDocument {
    text: String,
    spans: Vec<StyledSpan>,
}

impl RichTextDocument {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            spans: Vec::new(),
        }
    }

    pub fn from_parts(text: String, spans: Vec<StyledSpan>) -> Self {
        let mut doc = Self { text, spans };
        doc.normalize_spans();
        doc
    }

    pub fn plain_text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn spans(&self) -> &[StyledSpan] {
        &self.spans
    }

    /// Clamps a byte offset to the nearest valid UTF-8 char boundary <= `offset`.
    pub fn clamp_char_boundary(&self, offset: usize) -> usize {
        let mut pos = offset.min(self.text.len());
        while pos > 0 && !self.text.is_char_boundary(pos) {
            pos -= 1;
        }
        pos
    }

    pub fn prev_char_boundary(&self, offset: usize) -> usize {
        let pos = self.clamp_char_boundary(offset);
        if pos == 0 {
            return 0;
        }
        let mut prev = pos - 1;
        while prev > 0 && !self.text.is_char_boundary(prev) {
            prev -= 1;
        }
        prev
    }

    pub fn next_char_boundary(&self, offset: usize) -> usize {
        let pos = self.clamp_char_boundary(offset);
        if pos >= self.text.len() {
            return self.text.len();
        }
        let mut next = pos + 1;
        while next < self.text.len() && !self.text.is_char_boundary(next) {
            next += 1;
        }
        next
    }

    /// Converts a UTF-16 code-unit offset (used by OS IME / GPUI `EntityInputHandler`)
    /// into a UTF-8 byte offset.
    pub fn utf16_to_utf8(&self, utf16_offset: usize) -> usize {
        let mut utf16 = 0usize;
        for (byte_ix, ch) in self.text.char_indices() {
            if utf16 >= utf16_offset {
                return byte_ix;
            }
            utf16 += ch.len_utf16();
        }
        self.text.len()
    }

    /// Converts a UTF-8 byte offset into a UTF-16 code-unit offset.
    pub fn utf8_to_utf16(&self, utf8_offset: usize) -> usize {
        let clamped = self.clamp_char_boundary(utf8_offset);
        self.text[..clamped].encode_utf16().count()
    }

    pub fn utf16_range_to_utf8(&self, range: Range<usize>) -> Range<usize> {
        let start = self.utf16_to_utf8(range.start);
        let end = self.utf16_to_utf8(range.end);
        start.min(end)..start.max(end)
    }

    pub fn utf8_range_to_utf16(&self, range: Range<usize>) -> Range<usize> {
        let start = self.utf8_to_utf16(range.start);
        let end = self.utf8_to_utf16(range.end);
        start.min(end)..start.max(end)
    }

    /// Returns the active formatting flags immediately before/at a caret position.
    pub fn formats_at(&self, byte_offset: usize) -> InlineFormatFlags {
        let pos = self.clamp_char_boundary(byte_offset);
        if pos == 0 {
            return self
                .spans
                .iter()
                .find(|s| s.start == 0)
                .map_or(InlineFormatFlags::empty(), |s| s.formats);
        }
        // Prefer the span covering the character immediately preceding the caret.
        let probe = self.prev_char_boundary(pos);
        self.spans
            .iter()
            .find(|s| s.start <= probe && probe < s.end)
            .map_or(InlineFormatFlags::empty(), |s| s.formats)
    }

    /// Returns the flags shared across the entire non-empty selection range
    /// (or at the caret if empty).
    pub fn common_formats_in(&self, range: Range<usize>) -> InlineFormatFlags {
        let start = self.clamp_char_boundary(range.start.min(range.end));
        let end = self.clamp_char_boundary(range.start.max(range.end));
        if start == end {
            return self.formats_at(start);
        }

        let mut common = InlineFormatFlags::all();
        let mut cursor = start;
        for span in &self.spans {
            if span.end <= cursor {
                continue;
            }
            if span.start >= end {
                break;
            }
            if span.start > cursor {
                // Gap with unformatted text means no format is common across the whole selection.
                return InlineFormatFlags::empty();
            }
            common &= span.formats;
            cursor = span.end.min(end);
            if cursor >= end {
                break;
            }
        }
        if cursor < end {
            InlineFormatFlags::empty()
        } else {
            common
        }
    }

    /// Toggles `flag` on `range`: if every byte in `range` already has `flag`,
    /// removes `flag`; otherwise adds `flag` across `range`.
    pub fn toggle_format(&mut self, range: Range<usize>, flag: InlineFormatFlags) {
        let start = self.clamp_char_boundary(range.start.min(range.end));
        let end = self.clamp_char_boundary(range.start.max(range.end));
        if start >= end || flag.is_empty() {
            return;
        }

        let should_remove = self.common_formats_in(start..end).contains(flag);
        self.apply_format_op(start..end, |existing| {
            if should_remove {
                existing - flag
            } else {
                existing | flag
            }
        });
    }

    fn apply_format_op(
        &mut self,
        target: Range<usize>,
        op: impl Fn(InlineFormatFlags) -> InlineFormatFlags,
    ) {
        let mut pieces = Vec::with_capacity(self.spans.len() + 3);
        let mut cursor = target.start;

        for span in &self.spans {
            if span.end <= target.start || span.start >= target.end {
                pieces.push(span.clone());
                continue;
            }

            // Left untouched slice
            if span.start < target.start {
                pieces.push(StyledSpan::new(span.start, target.start, span.formats));
            }

            let overlap_start = span.start.max(target.start);
            let overlap_end = span.end.min(target.end);

            // Unformatted gap before this span inside target
            if overlap_start > cursor {
                let updated = op(InlineFormatFlags::empty());
                if !updated.is_empty() {
                    pieces.push(StyledSpan::new(cursor, overlap_start, updated));
                }
            }

            let updated = op(span.formats);
            if !updated.is_empty() {
                pieces.push(StyledSpan::new(overlap_start, overlap_end, updated));
            }
            cursor = overlap_end;

            // Right untouched slice
            if span.end > target.end {
                pieces.push(StyledSpan::new(target.end, span.end, span.formats));
            }
        }

        if cursor < target.end {
            let updated = op(InlineFormatFlags::empty());
            if !updated.is_empty() {
                pieces.push(StyledSpan::new(cursor, target.end, updated));
            }
        }

        self.spans = pieces;
        self.normalize_spans();
    }

    /// Replaces `range` with `replacement` styled with `insert_formats`,
    /// returning the new caret byte offset immediately after the inserted text.
    pub fn replace_range(
        &mut self,
        range: Range<usize>,
        replacement: &str,
        insert_formats: InlineFormatFlags,
    ) -> usize {
        let start = self.clamp_char_boundary(range.start.min(range.end));
        let end = self.clamp_char_boundary(range.start.max(range.end));
        let removed_len = end - start;
        let inserted_len = replacement.len();

        self.text.replace_range(start..end, replacement);

        let mut next_spans = Vec::with_capacity(self.spans.len() + 2);
        for span in &self.spans {
            if span.end <= start {
                next_spans.push(span.clone());
            } else if span.start >= end {
                next_spans.push(StyledSpan::new(
                    span.start - removed_len + inserted_len,
                    span.end - removed_len + inserted_len,
                    span.formats,
                ));
            } else {
                // Partially or fully overlapped by replaced range.
                if span.start < start {
                    next_spans.push(StyledSpan::new(span.start, start, span.formats));
                }
                if span.end > end {
                    next_spans.push(StyledSpan::new(
                        start + inserted_len,
                        span.end - removed_len + inserted_len,
                        span.formats,
                    ));
                }
            }
        }

        if inserted_len > 0 && !insert_formats.is_empty() {
            next_spans.push(StyledSpan::new(start, start + inserted_len, insert_formats));
        }

        self.spans = next_spans;
        self.normalize_spans();
        start + inserted_len
    }

    /// Splits the document at `byte_offset`, preserving formatting across any
    /// span straddling the split point.
    pub fn split_at(&self, byte_offset: usize) -> (Self, Self) {
        let split = self.clamp_char_boundary(byte_offset);
        let left_text = self.text[..split].to_string();
        let right_text = self.text[split..].to_string();

        let mut left_spans = Vec::new();
        let mut right_spans = Vec::new();

        for span in &self.spans {
            if span.end <= split {
                left_spans.push(span.clone());
            } else if span.start >= split {
                right_spans.push(StyledSpan::new(
                    span.start - split,
                    span.end - split,
                    span.formats,
                ));
            } else {
                left_spans.push(StyledSpan::new(span.start, split, span.formats));
                right_spans.push(StyledSpan::new(0, span.end - split, span.formats));
            }
        }

        (
            Self::from_parts(left_text, left_spans),
            Self::from_parts(right_text, right_spans),
        )
    }

    /// Appends `other` onto the end of `self`, preserving and coalescing spans.
    pub fn merge_with(&mut self, other: &Self) {
        let offset = self.text.len();
        self.text.push_str(&other.text);
        for span in &other.spans {
            self.spans.push(StyledSpan::new(
                span.start + offset,
                span.end + offset,
                span.formats,
            ));
        }
        self.normalize_spans();
    }

    /// Iterates contiguous, non-empty styled and unstyled runs covering the
    /// full document `0..self.len()`.
    pub fn runs(&self) -> Vec<(Range<usize>, InlineFormatFlags)> {
        let mut out = Vec::new();
        let mut cursor = 0usize;
        for span in &self.spans {
            if span.start > cursor {
                out.push((cursor..span.start, InlineFormatFlags::empty()));
            }
            if span.end > span.start {
                out.push((span.start..span.end, span.formats));
                cursor = span.end;
            }
        }
        if cursor < self.text.len() {
            out.push((cursor..self.text.len(), InlineFormatFlags::empty()));
        }
        out
    }

    fn normalize_spans(&mut self) {
        let text = &self.text;
        let len = text.len();
        let mut cleaned: Vec<StyledSpan> = self
            .spans
            .drain(..)
            .filter_map(|mut span| {
                if span.formats.is_empty() {
                    return None;
                }
                span.start = clamp_char_boundary_str(text, span.start.min(len));
                span.end = clamp_char_boundary_str(text, span.end.min(len));
                (span.start < span.end).then_some(span)
            })
            .collect();

        cleaned.sort_by_key(|s| (s.start, s.end));

        let mut merged: Vec<StyledSpan> = Vec::with_capacity(cleaned.len());
        for span in cleaned {
            if let Some(last) = merged.last_mut()
                && last.end == span.start
                && last.formats == span.formats
            {
                last.end = span.end;
                continue;
            }
            merged.push(span);
        }
        self.spans = merged;
    }
}

fn clamp_char_boundary_str(text: &str, offset: usize) -> usize {
    let mut i = offset.min(text.len());
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_overlapping_formats_and_coalesces() {
        let mut doc = RichTextDocument::from_plain("Hello Sona world");
        doc.toggle_format(6..10, InlineFormatFlags::BOLD);
        assert_eq!(doc.common_formats_in(6..10), InlineFormatFlags::BOLD);

        doc.toggle_format(6..16, InlineFormatFlags::ITALIC);
        assert_eq!(
            doc.common_formats_in(6..10),
            InlineFormatFlags::BOLD | InlineFormatFlags::ITALIC
        );
        assert_eq!(doc.common_formats_in(10..16), InlineFormatFlags::ITALIC);

        // Removing bold leaves one coalesced italic span over 6..16.
        doc.toggle_format(6..10, InlineFormatFlags::BOLD);
        assert_eq!(doc.spans().len(), 1);
        assert_eq!(
            doc.spans()[0],
            StyledSpan::new(6, 16, InlineFormatFlags::ITALIC)
        );
    }

    #[test]
    fn handles_cjk_utf8_and_utf16_offsets_and_mid_span_split_merge() {
        let mut doc = RichTextDocument::from_plain("你好，世界🎉");
        // "你好" = 6 bytes, 2 UTF-16 code units; "🎉" = 4 bytes, 2 UTF-16 code units.
        assert_eq!(doc.utf16_to_utf8(2), 6);
        assert_eq!(doc.utf8_to_utf16(6), 2);
        assert_eq!(doc.utf8_to_utf16(doc.len()), 7);

        let full = 0..doc.len();
        doc.toggle_format(full, InlineFormatFlags::BOLD);

        let (mut left, right) = doc.split_at(6);
        assert_eq!(left.plain_text(), "你好");
        assert_eq!(right.plain_text(), "，世界🎉");
        assert_eq!(
            left.common_formats_in(0..left.len()),
            InlineFormatFlags::BOLD
        );
        assert_eq!(
            right.common_formats_in(0..right.len()),
            InlineFormatFlags::BOLD
        );

        left.merge_with(&right);
        assert_eq!(left, doc);
    }

    #[test]
    fn replace_range_shifts_downstream_spans_cleanly() {
        let mut doc = RichTextDocument::from_plain("abc def");
        doc.toggle_format(4..7, InlineFormatFlags::CODE);
        let caret = doc.replace_range(0..3, "hello", InlineFormatFlags::BOLD);
        assert_eq!(caret, 5);
        assert_eq!(doc.plain_text(), "hello def");
        assert_eq!(doc.spans().len(), 2);
        assert_eq!(
            doc.spans()[0],
            StyledSpan::new(0, 5, InlineFormatFlags::BOLD)
        );
        assert_eq!(
            doc.spans()[1],
            StyledSpan::new(6, 9, InlineFormatFlags::CODE)
        );
    }
}
