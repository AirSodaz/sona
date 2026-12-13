#[derive(Clone, Debug)]
pub struct TextUnit {
    pub text: String,
    pub normalized: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlignedTextUnit {
    pub text: String,
    pub token_index: usize,
    pub token_end_exclusive: usize,
}

pub fn align_text_units_to_tokens(text: &str, tokens: &[String]) -> Option<Vec<AlignedTextUnit>> {
    if tokens.is_empty() {
        return None;
    }

    let mut joined_token_chars = Vec::with_capacity(tokens.len());
    let mut char_to_token_index = Vec::with_capacity(tokens.len());
    for (token_index, token) in tokens.iter().enumerate() {
        for ch in search_chars(token) {
            joined_token_chars.push(ch);
            char_to_token_index.push(token_index);
        }
    }

    if char_to_token_index.is_empty() {
        return None;
    }

    let mut char_pos = 0usize;
    let mut result = Vec::new();
    let mut needle = Vec::new();
    for unit in text_unit_slices(text) {
        needle.clear();
        needle.extend(search_chars(unit));
        let (token_index, token_end_exclusive) = if needle.is_empty() {
            let start = fallback_token_index(char_pos, &char_to_token_index);
            (start, start + 1)
        } else {
            let search_limit = needle.len().saturating_mul(2).max(20);
            let window_end = (char_pos + search_limit).min(joined_token_chars.len());
            let local_index = find_subsequence(&joined_token_chars[char_pos..window_end], &needle);

            if let Some(local_index) = local_index {
                let match_pos = char_pos + local_index;
                let match_end_pos = match_pos + needle.len();
                char_pos = match_end_pos.min(joined_token_chars.len());
                let start = fallback_token_index(match_pos, &char_to_token_index);
                let end =
                    fallback_token_index(match_end_pos.saturating_sub(1), &char_to_token_index);
                (start, (end + 1).max(start + 1))
            } else {
                let start = fallback_token_index(char_pos, &char_to_token_index);
                let end_pos = char_pos + needle.len().max(1);
                let end = fallback_token_index(end_pos.saturating_sub(1), &char_to_token_index);
                char_pos = end_pos.min(joined_token_chars.len());
                (start, (end + 1).max(start + 1))
            }
        };

        result.push(AlignedTextUnit {
            text: unit.to_owned(),
            token_index,
            token_end_exclusive,
        });
    }

    Some(result)
}

fn fallback_token_index(char_pos: usize, char_to_token_index: &[usize]) -> usize {
    if char_to_token_index.is_empty() {
        return 0;
    }

    if char_pos >= char_to_token_index.len() {
        char_to_token_index[char_to_token_index.len() - 1]
    } else {
        char_to_token_index[char_pos]
    }
}

fn find_subsequence(haystack: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }

    if needle.len() > haystack.len() {
        return None;
    }

    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

pub fn lex_text_units(text: &str) -> Vec<TextUnit> {
    text_unit_slices(text)
        .map(|text| TextUnit {
            text: text.to_owned(),
            normalized: search_chars(text).collect(),
        })
        .collect()
}

// Keep units as byte ranges of the input. Only a non-CJK, non-space run
// containing no searchable characters attaches to the preceding word.
fn text_unit_slices(text: &str) -> impl Iterator<Item = &str> {
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, ch)) = chars.next() {
        let whitespace = ch.is_whitespace();
        let cjk = is_cjk_char(ch);
        if whitespace {
            while chars.next_if(|(_, next)| next.is_whitespace()).is_some() {}
        } else if !cjk {
            while chars
                .next_if(|(_, next)| !next.is_whitespace() && !is_cjk_char(*next))
                .is_some()
            {}
        }
        let end = chars.peek().map_or(text.len(), |(index, _)| *index);
        if !whitespace
            && !cjk
            && search_chars(&text[start..end]).next().is_none()
            && let Some(previous) = ranges.last_mut()
            && search_chars(&text[previous.clone()]).next().is_some()
        {
            previous.end = end;
        } else {
            ranges.push(start..end);
        }
    }
    ranges.into_iter().map(|range| &text[range])
}

fn search_chars(text: &str) -> impl Iterator<Item = char> {
    text.chars()
        .flat_map(char::to_lowercase)
        .filter(|ch| ch.is_alphanumeric())
}

pub use crate::text::cjk::is_cjk_char;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_punctuation_whitespace_unicode_case_and_fallback_spans() {
        let text = "İ \t你好！  ... missing";
        let units = lex_text_units(text);
        assert_eq!(
            units.iter().map(|u| u.text.as_str()).collect::<Vec<_>>(),
            ["İ", " \t", "你", "好！", "  ", "...", " ", "missing"]
        );
        assert_eq!(units[0].normalized, "i");
        let tokens = ["I", "!", "你", "好", "x", "y"].map(str::to_owned);
        let aligned = align_text_units_to_tokens(text, &tokens).unwrap();
        assert_eq!(
            aligned.iter().map(|u| u.text.as_str()).collect::<String>(),
            text
        );
        assert_eq!(
            aligned
                .iter()
                .map(|u| (u.token_index, u.token_end_exclusive))
                .collect::<Vec<_>>(),
            [
                (0, 1),
                (2, 3),
                (2, 3),
                (3, 4),
                (4, 5),
                (4, 5),
                (4, 5),
                (4, 6)
            ]
        );
        assert_eq!(align_text_units_to_tokens(text, &["...".into()]), None);
    }

    #[test]
    fn aligns_mixed_cjk_and_latin_units_to_tokens() {
        let tokens = vec!["hello".to_string(), "世".to_string(), "界".to_string()];

        let aligned = align_text_units_to_tokens("hello 世界", &tokens).unwrap();

        assert_eq!(aligned[0].text, "hello");
        assert_eq!(aligned[0].token_index, 0);
        assert_eq!(aligned[0].token_end_exclusive, 1);
        assert_eq!(aligned[2].text, "世");
        assert_eq!(aligned[2].token_index, 1);
        assert_eq!(aligned[2].token_end_exclusive, 2);
        assert_eq!(aligned[3].text, "界");
        assert_eq!(aligned[3].token_index, 2);
        assert_eq!(aligned[3].token_end_exclusive, 3);
    }

    #[test]
    fn aligns_multi_token_character_units_to_token_spans() {
        let tokens = vec![
            "h".to_string(),
            "e".to_string(),
            "l".to_string(),
            "l".to_string(),
            "o".to_string(),
            " ".to_string(),
            "w".to_string(),
            "o".to_string(),
            "r".to_string(),
            "l".to_string(),
            "d".to_string(),
        ];

        let aligned = align_text_units_to_tokens("hello world", &tokens).unwrap();

        assert_eq!(aligned[0].text, "hello");
        assert_eq!(aligned[0].token_index, 0);
        assert_eq!(aligned[0].token_end_exclusive, 5);

        assert_eq!(aligned[2].text, "world");
        assert_eq!(aligned[2].token_index, 6);
        assert_eq!(aligned[2].token_end_exclusive, 11);
    }
}
