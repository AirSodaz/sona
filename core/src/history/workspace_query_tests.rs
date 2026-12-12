use super::*;
use crate::history::{
    HistoryAudioStatus, HistoryDraftSource, HistoryItemStatus, HistoryWorkspaceDateFilter,
    HistoryWorkspaceFilterType, HistoryWorkspaceScope, HistoryWorkspaceSortOrder,
};

fn sample_history_item(id: &str, status: HistoryItemStatus) -> HistoryItemRecord {
    HistoryItemRecord {
        id: id.to_string(),
        timestamp: 1,
        duration: 2.0,
        audio_path: format!("{id}.wav"),
        audio_status: HistoryAudioStatus::Available,
        transcript_path: format!("{id}.json"),
        title: format!("Item {id}"),
        preview_text: String::new(),
        icon: None,
        kind: HistoryItemKind::Recording,
        search_content: String::new(),
        project_id: Some(id.to_string()),
        deleted_at: None,
        status,
        draft_source: if status == HistoryItemStatus::Draft {
            Some(HistoryDraftSource::LiveRecord)
        } else {
            None
        },
    }
}

fn base_request(query: &str) -> HistoryWorkspaceQueryRequest {
    HistoryWorkspaceQueryRequest {
        scope: HistoryWorkspaceScope::All,
        query: query.to_string(),
        filter_type: HistoryWorkspaceFilterType::All,
        date_filter: HistoryWorkspaceDateFilter::All,
        sort_order: HistoryWorkspaceSortOrder::Newest,
        limit: 100,
        offset: 0,
    }
}

#[test]
fn workspace_query_paginates_after_filtering_with_stable_order_and_totals() {
    let item_c = sample_history_item("c", HistoryItemStatus::Complete);
    let item_a = sample_history_item("a", HistoryItemStatus::Complete);
    let item_b = sample_history_item("b", HistoryItemStatus::Complete);
    let mut request = base_request("item");
    request.limit = 1;
    request.offset = 1;

    let result = query_workspace_items_at(
        vec![item_c, item_a, item_b.clone()],
        request,
        test_thresholds(),
    )
    .unwrap();

    assert_eq!(result.filtered_items, vec![item_b]);
    assert_eq!(result.filtered_item_count, 3);
    assert!(result.has_more);
    assert_eq!(result.summary.total_items, 3);
    assert_eq!(
        result
            .search_match_by_item_id
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        vec!["b".to_string()]
    );
}

#[test]
fn workspace_query_rejects_limits_outside_the_shared_contract() {
    for limit in [0, MAX_WORKSPACE_QUERY_LIMIT + 1] {
        let mut request = base_request("");
        request.limit = limit;

        let result = query_workspace_items_at(Vec::new(), request, test_thresholds());

        assert!(matches!(result, Err(HistoryQueryError::InvalidRequest(_))));
    }
}

#[test]
fn workspace_search_preserves_legacy_frontend_match_semantics() {
    let mut punctuation = sample_history_item("punctuation", HistoryItemStatus::Complete);
    punctuation.title = "Chinese punctuation".to_string();
    punctuation.preview_text = "你好，世界".to_string();
    punctuation.search_content = punctuation.preview_text.clone();

    let punctuation_result = query_workspace_items_at(
        vec![punctuation.clone()],
        base_request("你好,世界"),
        test_thresholds(),
    )
    .unwrap();
    assert_eq!(punctuation_result.filtered_items, vec![punctuation.clone()]);
    let punctuation_match = punctuation_result
        .search_match_by_item_id
        .get("punctuation")
        .and_then(|entry| entry.as_ref())
        .unwrap();
    assert_eq!(punctuation_match.matched_field, "previewText");
    assert_eq!(punctuation_match.display_snippet.text, "你好，世界");

    let mut whitespace = sample_history_item("whitespace", HistoryItemStatus::Complete);
    whitespace.title = "Whitespace".to_string();
    whitespace.preview_text = "hello world".to_string();
    whitespace.search_content = whitespace.preview_text.clone();

    let whitespace_result = query_workspace_items_at(
        vec![whitespace.clone()],
        base_request("helloworld"),
        test_thresholds(),
    )
    .unwrap();
    assert!(whitespace_result.filtered_items.is_empty());

    let mut body_priority = sample_history_item("body-priority", HistoryItemStatus::Complete);
    body_priority.title = "Roadmap Review".to_string();
    body_priority.preview_text =
        "Quarterly roadmap discussion with design and product.".to_string();
    body_priority.search_content = body_priority.preview_text.clone();

    let body_result = query_workspace_items_at(
        vec![body_priority.clone()],
        base_request("roadmap"),
        test_thresholds(),
    )
    .unwrap();
    let body_match = body_result
        .search_match_by_item_id
        .get("body-priority")
        .and_then(|entry| entry.as_ref())
        .unwrap();
    assert_eq!(body_match.matched_field, "title");
    assert_eq!(
        body_match.title_match,
        Some(HistoryWorkspaceSearchRange { start: 0, end: 7 })
    );
    assert!(
        body_match
            .display_snippet
            .text
            .contains("Quarterly roadmap discussion")
    );
}

#[test]
fn workspace_date_filter_uses_supplied_thresholds() {
    let mut before_today = sample_history_item("before-today", HistoryItemStatus::Complete);
    before_today.timestamp = 999;
    let mut today = sample_history_item("today", HistoryItemStatus::Complete);
    today.timestamp = 1_000;

    let mut request = base_request("");
    request.date_filter = HistoryWorkspaceDateFilter::Today;

    let result = query_workspace_items_at(
        vec![before_today, today.clone()],
        request,
        HistoryWorkspaceDateFilterThresholds {
            today_start_millis: 1_000,
            week_start_millis: 500,
            month_start_millis: 100,
        },
    )
    .unwrap();

    assert_eq!(result.filtered_items, vec![today]);
}

fn test_thresholds() -> HistoryWorkspaceDateFilterThresholds {
    HistoryWorkspaceDateFilterThresholds {
        today_start_millis: 1_000,
        week_start_millis: 500,
        month_start_millis: 100,
    }
}

#[test]
fn workspace_fast_paths_preserve_scalar_nfkc_and_utf16_spans() {
    for ch in ('\0'..='\u{7f}')
        .chain('\u{4e00}'..='\u{9fff}')
        .chain(['\u{3002}', '\u{ff0c}', '\u{3001}', '\u{ff1f}', '\u{ff01}'])
    {
        let expected: String = ch
            .to_string()
            .nfkc()
            .map(map_compatibility_char)
            .flat_map(char::to_lowercase)
            .collect();
        let mut actual = String::new();
        fold_search_char(ch, |c| actual.push(c));
        assert_eq!(actual, expected);
    }
    let value = "  \u{1f600}\u{fb03}\t \u{3000}\u{ff21}\u{3002}\u{0130}e\u{301} ";
    let normalized = normalize_workspace_search_text(value);
    assert_eq!(normalized.text, "\u{1f600}ffi a.i\u{307}e\u{301}");
    assert_eq!(
        normalized.raw_segments.len(),
        normalized.text.chars().count()
    );
    let range = find_match_range(value, &WorkspaceSearchPattern::from_normalized("fi a")).unwrap();
    assert_eq!(
        &value[range.byte_start..range.byte_end],
        "\u{fb03}\t \u{3000}\u{ff21}"
    );
    assert_eq!(
        range.display_range,
        HistoryWorkspaceSearchRange { start: 4, end: 9 }
    );
    for query in [
        "fi a",
        "a.",
        "\u{1f600}",
        "\u{e9}",
        "e\u{301}",
        "",
        "absent",
    ] {
        assert_eq!(
            workspace_search_fields_match("", "", value, query),
            find_match_range(value, &WorkspaceSearchPattern::from_normalized(query)).is_some()
        );
    }
}

#[test]
fn workspace_streaming_search_matches_first_normalized_span_for_every_substring() {
    for value in [
        "aaaaaaaaabaaaab",
        "ababaababaca",
        " \t\u{1f600}\u{fb03} \n \u{3000}\u{0130}e\u{301} \u{ff0c}\u{3002}  ",
        "\u{337f}\u{3300} \u{a8} ",
    ] {
        let normalized = normalize_workspace_search_text(value);
        let chars: Vec<_> = normalized.text.chars().collect();
        for i in 0..chars.len() {
            for j in i + 1..=chars.len() {
                let query: String = chars[i..j].iter().collect();
                let first = normalized.text.find(&query).unwrap();
                let start = normalized.text[..first].chars().count();
                let a = &normalized.raw_segments[start];
                let b = &normalized.raw_segments[start + j - i - 1];
                let pattern = WorkspaceSearchPattern::from_normalized(&query);
                let hit = find_match_range(value, &pattern).unwrap();
                assert_eq!((hit.byte_start, hit.byte_end), (a.byte_start, b.byte_end));
                assert_eq!(
                    (hit.display_range.start, hit.display_range.end),
                    (a.utf16_start, b.utf16_end)
                );
                assert!(pattern.matches_fields("", "", value));
                assert!(!workspace_search_fields_match(
                    "",
                    "",
                    value,
                    &format!("{query}!")
                ));
            }
        }
    }
}
