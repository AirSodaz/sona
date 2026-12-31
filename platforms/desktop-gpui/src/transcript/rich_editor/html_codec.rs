//! Lossless bidirectional codec between Sona's stored Lexical inline HTML
//! subset (`<b>`/`<strong>`, `<i>`/`<em>`, `<u>`, `<s>`/`<del>`, `<code>`,
//! `<br>`, `<p>`) and `RichTextDocument`.

use super::document::{InlineFormatFlags, RichTextDocument, StyledSpan};

/// Parses Lexical-generated or legacy inline HTML into a `RichTextDocument`.
pub fn parse_lexical_html(input: &str) -> RichTextDocument {
    if !input.contains('<') && !input.contains('&') {
        return RichTextDocument::from_plain(input);
    }

    let mut text = String::with_capacity(input.len());
    let mut spans = Vec::new();
    let mut format_stack: Vec<InlineFormatFlags> = Vec::new();
    let mut current_flags = InlineFormatFlags::empty();

    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut seen_block_content = false;

    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(rel_close) = input[i..].find('>')
        {
            let raw_tag = input[i + 1..i + rel_close].trim();
            let is_closing = raw_tag.starts_with('/');
            let is_self_closing = raw_tag.ends_with('/');
            let tag_body = raw_tag.trim_start_matches('/').trim_end_matches('/').trim();
            let tag_name = tag_body
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();

            match tag_name.as_str() {
                "br" => {
                    text.push('\n');
                    seen_block_content = true;
                }
                "p" | "div" => {
                    if !is_closing && seen_block_content && !text.ends_with('\n') {
                        text.push('\n');
                    }
                    if is_closing {
                        seen_block_content = true;
                    }
                }
                "b" | "strong" => {
                    update_flag(
                        &mut format_stack,
                        &mut current_flags,
                        InlineFormatFlags::BOLD,
                        is_closing,
                        is_self_closing,
                    );
                }
                "i" | "em" => {
                    update_flag(
                        &mut format_stack,
                        &mut current_flags,
                        InlineFormatFlags::ITALIC,
                        is_closing,
                        is_self_closing,
                    );
                }
                "u" => {
                    update_flag(
                        &mut format_stack,
                        &mut current_flags,
                        InlineFormatFlags::UNDERLINE,
                        is_closing,
                        is_self_closing,
                    );
                }
                "s" | "del" | "strike" => {
                    update_flag(
                        &mut format_stack,
                        &mut current_flags,
                        InlineFormatFlags::STRIKETHROUGH,
                        is_closing,
                        is_self_closing,
                    );
                }
                "code" => {
                    update_flag(
                        &mut format_stack,
                        &mut current_flags,
                        InlineFormatFlags::CODE,
                        is_closing,
                        is_self_closing,
                    );
                }
                "span" => {
                    if is_closing {
                        if let Some(prev) = format_stack.pop() {
                            current_flags = prev;
                        }
                    } else if !is_self_closing {
                        format_stack.push(current_flags);
                        current_flags |= parse_span_style_flags(tag_body);
                    }
                }
                _ => {}
            }

            i += rel_close + 1;
            continue;
        }

        // Plain text slice until next '<'
        let next_lt = input[i..].find('<').map_or(input.len(), |off| i + off);
        let decoded = decode_html_entities(&input[i..next_lt]);
        if !decoded.is_empty() {
            let start = text.len();
            text.push_str(&decoded);
            let end = text.len();
            seen_block_content = true;
            if !current_flags.is_empty() {
                spans.push(StyledSpan::new(start, end, current_flags));
            }
        }
        i = next_lt;
    }

    RichTextDocument::from_parts(text, spans)
}

fn update_flag(
    stack: &mut Vec<InlineFormatFlags>,
    current: &mut InlineFormatFlags,
    flag: InlineFormatFlags,
    is_closing: bool,
    is_self_closing: bool,
) {
    if is_self_closing {
        return;
    }
    if is_closing {
        if let Some(prev) = stack.pop() {
            *current = prev;
        } else {
            current.remove(flag);
        }
    } else {
        stack.push(*current);
        current.insert(flag);
    }
}

fn parse_span_style_flags(tag_body: &str) -> InlineFormatFlags {
    let lower = tag_body.to_ascii_lowercase();
    let mut flags = InlineFormatFlags::empty();
    if lower.contains("font-weight:bold")
        || lower.contains("font-weight: bold")
        || lower.contains("font-weight:700")
        || lower.contains("font-weight: 700")
    {
        flags |= InlineFormatFlags::BOLD;
    }
    if lower.contains("font-style:italic") || lower.contains("font-style: italic") {
        flags |= InlineFormatFlags::ITALIC;
    }
    if lower.contains("underline") {
        flags |= InlineFormatFlags::UNDERLINE;
    }
    if lower.contains("line-through") {
        flags |= InlineFormatFlags::STRIKETHROUGH;
    }
    flags
}

fn decode_html_entities(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut i = 0usize;
    let bytes = raw.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some(rel_semi) = raw[i..].find(';')
            && rel_semi <= 10
        {
            let entity = &raw[i + 1..i + rel_semi];
            let decoded_char = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                hex if hex.starts_with("#x") || hex.starts_with("#X") => {
                    u32::from_str_radix(&hex[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                dec if dec.starts_with('#') => {
                    dec[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded_char {
                out.push(ch);
                i += rel_semi + 1;
                continue;
            }
        }
        let ch = raw[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn escape_html(raw: &str, out: &mut String) {
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\n' => out.push_str("<br>"),
            other => out.push(other),
        }
    }
}

/// Serializes a `RichTextDocument` back to the canonical Lexical/Tauri inline
/// HTML representation. Unformatted plain text without special HTML characters
/// is returned verbatim without unnecessary wrapper tags.
pub fn serialize_lexical_html(doc: &RichTextDocument) -> String {
    if doc.spans().is_empty() && !doc.plain_text().contains(['\n', '<', '>', '&']) {
        return doc.plain_text().to_string();
    }

    let mut out = String::with_capacity(doc.len() + doc.spans().len() * 12);
    for (range, flags) in doc.runs() {
        let slice = &doc.plain_text()[range];
        if flags.contains(InlineFormatFlags::BOLD) {
            out.push_str("<b>");
        }
        if flags.contains(InlineFormatFlags::ITALIC) {
            out.push_str("<i>");
        }
        if flags.contains(InlineFormatFlags::UNDERLINE) {
            out.push_str("<u>");
        }
        if flags.contains(InlineFormatFlags::STRIKETHROUGH) {
            out.push_str("<s>");
        }
        if flags.contains(InlineFormatFlags::CODE) {
            out.push_str("<code>");
        }

        escape_html(slice, &mut out);

        if flags.contains(InlineFormatFlags::CODE) {
            out.push_str("</code>");
        }
        if flags.contains(InlineFormatFlags::STRIKETHROUGH) {
            out.push_str("</s>");
        }
        if flags.contains(InlineFormatFlags::UNDERLINE) {
            out.push_str("</u>");
        }
        if flags.contains(InlineFormatFlags::ITALIC) {
            out.push_str("</i>");
        }
        if flags.contains(InlineFormatFlags::BOLD) {
            out.push_str("</b>");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_plain_and_nested_lexical_html() {
        let plain = parse_lexical_html("纯文本转录段落");
        assert_eq!(serialize_lexical_html(&plain), "纯文本转录段落");

        let html = "Hello <strong><em>Sona</em></strong> <code>rust &amp; gpui</code> <u>ok</u> <s>old</s>";
        let doc = parse_lexical_html(html);
        assert_eq!(doc.plain_text(), "Hello Sona rust & gpui ok old");
        assert_eq!(
            doc.common_formats_in(6..10),
            InlineFormatFlags::BOLD | InlineFormatFlags::ITALIC
        );
        assert_eq!(doc.common_formats_in(11..22), InlineFormatFlags::CODE);

        let serialized = serialize_lexical_html(&doc);
        let reparsed = parse_lexical_html(&serialized);
        assert_eq!(reparsed, doc);
    }

    #[test]
    fn parses_span_inline_styles_from_lexical_exports() {
        let html = r#"<p><span style="font-weight: bold; text-decoration: underline;">重要结论</span></p>"#;
        let doc = parse_lexical_html(html);
        assert_eq!(doc.plain_text(), "重要结论");
        assert_eq!(
            doc.common_formats_in(0..doc.len()),
            InlineFormatFlags::BOLD | InlineFormatFlags::UNDERLINE
        );
    }
}
