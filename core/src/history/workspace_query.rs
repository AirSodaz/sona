use std::cmp::Ordering;
use std::collections::BTreeMap;
use unicode_normalization::UnicodeNormalization;

use super::{
    HistoryItemKind, HistoryItemRecord, HistoryWorkspaceDateFilter, HistoryWorkspaceFilterType,
    HistoryWorkspaceItemCounts, HistoryWorkspaceItemSearchMatch, HistoryWorkspaceQueryRequest,
    HistoryWorkspaceQueryResult, HistoryWorkspaceScope, HistoryWorkspaceSearchRange,
    HistoryWorkspaceSearchSnippet, HistoryWorkspaceSortOrder, HistoryWorkspaceSummary,
    MAX_WORKSPACE_QUERY_LIMIT,
};
use crate::history::query_repository::HistoryQueryError;

const DEFAULT_SNIPPET_LENGTH: usize = 72;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HistoryWorkspaceDateFilterThresholds {
    pub today_start_millis: u64,
    pub week_start_millis: u64,
    pub month_start_millis: u64,
}

impl HistoryWorkspaceDateFilterThresholds {
    fn threshold_millis(self, date_filter: HistoryWorkspaceDateFilter) -> Option<u64> {
        match date_filter {
            HistoryWorkspaceDateFilter::All => None,
            HistoryWorkspaceDateFilter::Today => Some(self.today_start_millis),
            HistoryWorkspaceDateFilter::Week => Some(self.week_start_millis),
            HistoryWorkspaceDateFilter::Month => Some(self.month_start_millis),
        }
    }
}

pub fn query_workspace_items_at(
    items: Vec<HistoryItemRecord>,
    request: HistoryWorkspaceQueryRequest,
    date_filter_thresholds: HistoryWorkspaceDateFilterThresholds,
) -> Result<HistoryWorkspaceQueryResult, HistoryQueryError> {
    validate_workspace_query_request(&request)?;
    let item_counts = count_items_by_project(&items);
    Ok(query_workspace_items_impl(
        items,
        request,
        item_counts,
        date_filter_thresholds,
    ))
}

pub fn query_workspace_items_with_counts_at(
    items: Vec<HistoryItemRecord>,
    request: HistoryWorkspaceQueryRequest,
    item_counts: HistoryWorkspaceItemCounts,
    date_filter_thresholds: HistoryWorkspaceDateFilterThresholds,
) -> Result<HistoryWorkspaceQueryResult, HistoryQueryError> {
    validate_workspace_query_request(&request)?;
    Ok(query_workspace_items_impl(
        items,
        request,
        item_counts,
        date_filter_thresholds,
    ))
}

pub fn validate_workspace_query_request(
    request: &HistoryWorkspaceQueryRequest,
) -> Result<(), HistoryQueryError> {
    if request.limit == 0 || request.limit > MAX_WORKSPACE_QUERY_LIMIT {
        return Err(HistoryQueryError::InvalidRequest(format!(
            "limit must be between 1 and {MAX_WORKSPACE_QUERY_LIMIT}"
        )));
    }
    Ok(())
}

fn query_workspace_items_impl(
    items: Vec<HistoryItemRecord>,
    request: HistoryWorkspaceQueryRequest,
    item_counts: HistoryWorkspaceItemCounts,
    date_filter_thresholds: HistoryWorkspaceDateFilterThresholds,
) -> HistoryWorkspaceQueryResult {
    let scoped_items = items
        .into_iter()
        .filter(|item| matches_scope(item, &request.scope))
        .collect::<Vec<_>>();
    let summary = summarize_items(&scoped_items);
    let normalized_query = normalize_workspace_search_text(&request.query);
    let has_query = !normalized_query.text.is_empty();

    let mut filtered_entries = scoped_items
        .into_iter()
        .filter_map(|item| {
            let search_match = if has_query {
                Some(workspace_item_search_match(&item, &normalized_query.text)?)
            } else {
                None
            };

            if !matches_filter_type(&item, request.filter_type) {
                return None;
            }

            if !matches_date_filter(&item, request.date_filter, date_filter_thresholds) {
                return None;
            }

            Some((item, search_match))
        })
        .collect::<Vec<_>>();

    filtered_entries.sort_by(|(a, _), (b, _)| compare_items(a, b, request.sort_order));
    let filtered_item_count = filtered_entries.len();
    let filtered_entries = filtered_entries
        .into_iter()
        .skip(request.offset)
        .take(request.limit)
        .collect::<Vec<_>>();

    let search_match_by_item_id = filtered_entries
        .iter()
        .map(|(item, search_match)| (item.id.clone(), search_match.clone()))
        .collect::<BTreeMap<_, _>>();
    let filtered_items = filtered_entries
        .into_iter()
        .map(|(item, _)| item)
        .collect::<Vec<_>>();
    let has_more = request.offset.saturating_add(filtered_items.len()) < filtered_item_count;

    HistoryWorkspaceQueryResult {
        filtered_items,
        search_match_by_item_id,
        filtered_item_count,
        has_more,
        summary,
        item_counts,
    }
}

fn matches_scope(item: &HistoryItemRecord, scope: &HistoryWorkspaceScope) -> bool {
    match scope {
        HistoryWorkspaceScope::All => item.deleted_at.is_none(),
        HistoryWorkspaceScope::Inbox => item.deleted_at.is_none() && item.project_id.is_none(),
        HistoryWorkspaceScope::Project { project_id } => {
            item.deleted_at.is_none() && item.project_id.as_deref() == Some(project_id.as_str())
        }
        HistoryWorkspaceScope::Trash => item.deleted_at.is_some(),
    }
}

fn matches_filter_type(item: &HistoryItemRecord, filter_type: HistoryWorkspaceFilterType) -> bool {
    match filter_type {
        HistoryWorkspaceFilterType::All => true,
        HistoryWorkspaceFilterType::Recording => item.kind == HistoryItemKind::Recording,
        HistoryWorkspaceFilterType::Batch => item.kind == HistoryItemKind::Batch,
    }
}

fn matches_date_filter(
    item: &HistoryItemRecord,
    date_filter: HistoryWorkspaceDateFilter,
    date_filter_thresholds: HistoryWorkspaceDateFilterThresholds,
) -> bool {
    match date_filter_thresholds.threshold_millis(date_filter) {
        Some(threshold) => item.timestamp >= threshold,
        None => true,
    }
}

fn compare_items(
    a: &HistoryItemRecord,
    b: &HistoryItemRecord,
    sort_order: HistoryWorkspaceSortOrder,
) -> Ordering {
    let ordering = match sort_order {
        HistoryWorkspaceSortOrder::Oldest => a.timestamp.cmp(&b.timestamp),
        HistoryWorkspaceSortOrder::DurationDesc => {
            compare_f64_desc(b.duration, a.duration).then_with(|| b.timestamp.cmp(&a.timestamp))
        }
        HistoryWorkspaceSortOrder::DurationAsc => {
            compare_f64_desc(a.duration, b.duration).then_with(|| b.timestamp.cmp(&a.timestamp))
        }
        HistoryWorkspaceSortOrder::TitleAsc => workspace_title_sort_key(&a.title)
            .cmp(&workspace_title_sort_key(&b.title))
            .then_with(|| b.timestamp.cmp(&a.timestamp)),
        HistoryWorkspaceSortOrder::Newest => b.timestamp.cmp(&a.timestamp),
    };
    ordering.then_with(|| a.id.cmp(&b.id))
}

fn compare_f64_desc(left: f64, right: f64) -> Ordering {
    left.partial_cmp(&right).unwrap_or(Ordering::Equal)
}

fn summarize_items(items: &[HistoryItemRecord]) -> HistoryWorkspaceSummary {
    let mut total_duration = 0.0;
    let mut latest_timestamp = None;
    let mut recording_count = 0;
    let mut batch_count = 0;

    for item in items {
        total_duration += item.duration;
        latest_timestamp = Some(
            latest_timestamp.map_or(item.timestamp, |current: u64| current.max(item.timestamp)),
        );
        match item.kind {
            HistoryItemKind::Batch => batch_count += 1,
            HistoryItemKind::Recording => recording_count += 1,
        }
    }

    HistoryWorkspaceSummary {
        total_items: items.len(),
        total_duration,
        latest_timestamp,
        recording_count,
        batch_count,
    }
}

fn count_items_by_project(items: &[HistoryItemRecord]) -> HistoryWorkspaceItemCounts {
    let mut inbox = 0;
    let mut trash = 0;
    let mut by_project_id = BTreeMap::new();

    for item in items {
        if item.deleted_at.is_some() {
            trash += 1;
            continue;
        }
        if item.project_id.is_none() {
            inbox += 1;
        }
        if let Some(project_id) = &item.project_id {
            *by_project_id.entry(project_id.clone()).or_insert(0) += 1;
        }
    }

    HistoryWorkspaceItemCounts {
        inbox,
        trash,
        by_project_id,
    }
}

#[derive(Clone)]
pub struct NormalizedSearchText {
    pub text: String,
    pub raw_segments: Vec<NormalizedRawSegment>,
}

#[derive(Clone)]
pub struct NormalizedRawSegment {
    pub byte_start: usize,
    pub byte_end: usize,
    pub utf16_start: usize,
    pub utf16_end: usize,
}

#[derive(Clone)]
struct WorkspaceMatchRange {
    byte_start: usize,
    byte_end: usize,
    display_range: HistoryWorkspaceSearchRange,
}

pub fn normalize_workspace_search_text(value: &str) -> NormalizedSearchText {
    let mut raw_segments = Vec::new();
    let text = normalize_field(value, Some(&mut raw_segments));
    NormalizedSearchText { text, raw_segments }
}

// Preserve per-scalar NFKC: composing adjacent scalars would change both
// legacy matching and the UTF-16 offsets used by the frontend.
fn fold_search_char(ch: char, mut emit: impl FnMut(char)) {
    match ch {
        ch if ch.is_ascii() => emit(ch.to_ascii_lowercase()),
        // Unified ideographs are already normalized (unlike compatibility ideographs).
        '\u{4e00}'..='\u{9fff}' => emit(ch),
        _ => ch
            .nfkc()
            .map(map_compatibility_char)
            .flat_map(char::to_lowercase)
            .for_each(emit),
    }
}

fn normalize_field(value: &str, mut spans: Option<&mut Vec<NormalizedRawSegment>>) -> String {
    let mut normalized = String::with_capacity(value.len());
    let mut utf16_start = 0;
    for (byte_start, ch) in value.char_indices() {
        let byte_end = byte_start + ch.len_utf8();
        let utf16_end = utf16_start + ch.len_utf16();
        fold_search_char(ch, |folded| {
            if folded.is_whitespace() {
                if normalized.is_empty() {
                    return;
                }
                if normalized.ends_with(' ') {
                    if let Some(last) = spans.as_deref_mut().and_then(|v| v.last_mut()) {
                        last.byte_end = byte_end;
                        last.utf16_end = utf16_end;
                    }
                    return;
                }
                normalized.push(' ');
            } else {
                normalized.push(folded);
            }
            if let Some(spans) = spans.as_deref_mut() {
                spans.push(NormalizedRawSegment {
                    byte_start,
                    byte_end,
                    utf16_start,
                    utf16_end,
                });
            }
        });
        utf16_start = utf16_end;
    }
    if normalized.ends_with(' ') {
        normalized.pop();
        if let Some(spans) = spans {
            spans.pop();
        }
    }
    normalized
}

fn map_compatibility_char(value: char) -> char {
    map_punctuation(value)
        .or_else(|| {
            let codepoint = value as u32;
            if (0xff01..=0xff5e).contains(&codepoint) {
                char::from_u32(codepoint - 0xfee0)
            } else {
                None
            }
        })
        .unwrap_or(value)
}

fn map_punctuation(value: char) -> Option<char> {
    Some(match value {
        '，' | '、' => ',',
        '。' | '．' => '.',
        '：' => ':',
        '；' => ';',
        '！' => '!',
        '？' => '?',
        '（' => '(',
        '）' => ')',
        '【' | '［' => '[',
        '】' | '］' => ']',
        '｛' => '{',
        '｝' => '}',
        '《' | '〈' => '<',
        '》' | '〉' => '>',
        '“' | '”' | '「' | '」' | '『' | '』' => '"',
        '‘' | '’' => '\'',
        '—' | '–' | '－' => '-',
        '〜' | '～' => '~',
        '／' => '/',
        '＼' => '\\',
        '｜' => '|',
        '·' | '・' => '.',
        _ => return None,
    })
}

fn find_match_range(value: &str, normalized_query: &str) -> Option<WorkspaceMatchRange> {
    if normalized_query.is_empty() {
        return None;
    }

    let normalized = normalize_workspace_search_text(value);
    let match_start_byte = normalized.text.find(normalized_query)?;
    let match_start = normalized.text[..match_start_byte].chars().count();
    let match_end = match_start + normalized_query.chars().count() - 1;
    let start_segment = normalized.raw_segments.get(match_start)?;
    let end_segment = normalized.raw_segments.get(match_end)?;
    Some(WorkspaceMatchRange {
        byte_start: start_segment.byte_start,
        byte_end: end_segment.byte_end,
        display_range: HistoryWorkspaceSearchRange {
            start: start_segment.utf16_start,
            end: end_segment.utf16_end,
        },
    })
}

fn build_snippet(
    value: &str,
    range: &WorkspaceMatchRange,
    max_length: usize,
) -> HistoryWorkspaceSearchSnippet {
    let safe_start = range.byte_start.min(value.len());
    let safe_end = range.byte_end.min(value.len()).max(safe_start + 1);
    let match_length = safe_end - safe_start;
    let snippet_length = max_length.max(match_length);
    let context_length = (snippet_length - match_length) / 2;

    let mut slice_start = safe_start.saturating_sub(context_length);
    let mut slice_end = (safe_end + context_length).min(value.len());

    if slice_end - slice_start < snippet_length {
        if slice_start == 0 {
            slice_end = value.len().min(snippet_length);
        } else if slice_end == value.len() {
            slice_start = value.len().saturating_sub(snippet_length);
        }
    }

    while slice_start < slice_end && !value.is_char_boundary(slice_start) {
        slice_start += 1;
    }
    while slice_end > slice_start && !value.is_char_boundary(slice_end) {
        slice_end -= 1;
    }

    let snippet_slice = &value[slice_start..slice_end];
    let leading_whitespace = snippet_slice
        .char_indices()
        .take_while(|(_, char)| char.is_whitespace())
        .last()
        .map_or(0, |(index, char)| index + char.len_utf8());
    let trailing_whitespace = snippet_slice
        .char_indices()
        .rev()
        .take_while(|(_, char)| char.is_whitespace())
        .last()
        .map_or(0, |(index, _)| snippet_slice.len() - index);

    slice_start += leading_whitespace;
    slice_end = slice_end.saturating_sub(trailing_whitespace);
    let snippet_text = &value[slice_start..slice_end];

    let mut highlight_start = snippet_text[..safe_start.saturating_sub(slice_start)]
        .encode_utf16()
        .count();
    let mut highlight_end = snippet_text[..safe_end.saturating_sub(slice_start)]
        .encode_utf16()
        .count();
    let prefix = if slice_start > 0 {
        highlight_start += 3;
        highlight_end += 3;
        "..."
    } else {
        ""
    };
    let suffix = if slice_end < value.len() { "..." } else { "" };

    HistoryWorkspaceSearchSnippet {
        text: format!("{prefix}{snippet_text}{suffix}"),
        highlight_start,
        highlight_end,
    }
}

pub fn workspace_search_fields_match(
    title: &str,
    preview_text: &str,
    search_content: &str,
    normalized_query: &str,
) -> bool {
    // The SQLite predicate runs over the whole library. Only the returned
    // page needs raw byte and UTF-16 positions for snippets.
    !normalized_query.is_empty()
        && [title, preview_text, search_content]
            .into_iter()
            .any(|value| normalize_field(value, None).contains(normalized_query))
}

pub fn workspace_title_sort_key(value: &str) -> String {
    value.to_lowercase()
}

pub fn workspace_item_search_match(
    item: &HistoryItemRecord,
    normalized_query: &str,
) -> Option<HistoryWorkspaceItemSearchMatch> {
    let title_match = find_match_range(&item.title, normalized_query);
    // Titles take priority for the match label, but preview text wins for
    // the snippet. Never scan a long transcript when its preview matched.
    let (source_text, display_range, field) =
        if let Some(range) = find_match_range(&item.preview_text, normalized_query) {
            (item.preview_text.as_str(), range, "previewText")
        } else if let Some(range) = find_match_range(&item.search_content, normalized_query) {
            (item.search_content.as_str(), range, "searchContent")
        } else {
            (item.title.as_str(), title_match.clone()?, "title")
        };
    let matched_field = if title_match.is_some() {
        "title"
    } else {
        field
    };
    Some(HistoryWorkspaceItemSearchMatch {
        matched_field: matched_field.to_string(),
        title_match: title_match.map(|range| range.display_range),
        display_snippet: build_snippet(source_text, &display_range, DEFAULT_SNIPPET_LENGTH),
    })
}

#[cfg(test)]
#[path = "workspace_query_tests.rs"]
mod tests;
