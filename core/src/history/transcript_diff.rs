use std::collections::{HashMap, HashSet};

use crate::transcription::transcript::{
    TranscriptSegment, TranscriptTimingSource, ensure_transcript_segment_timing,
};

use super::{
    TranscriptDiffChangedField, TranscriptDiffResult, TranscriptDiffRow, TranscriptDiffStatus,
    TranscriptInlineDiffKind, TranscriptInlineDiffSpan,
};

const TIME_MATCH_TOLERANCE_SECONDS: f64 = 1.5;
const TIME_OVERLAP_MIN_RATIO: f64 = 0.4;
const LOCAL_SIMILARITY_WINDOW_SECONDS: f64 = 15.0;
const LOCAL_SIMILARITY_MAX_INDEX_DELTA: usize = 20;
const LOCAL_SIMILARITY_MIN_SCORE: f64 = 0.35;
const INLINE_DIFF_MAX_DP_CELLS: usize = 200_000;

fn normalize_segments(mut segments: Vec<TranscriptSegment>) -> Vec<TranscriptSegment> {
    for segment in &mut segments {
        ensure_transcript_segment_timing(segment);
    }
    segments
}

fn is_derived_timing(segment: &TranscriptSegment) -> bool {
    segment
        .timing
        .as_ref()
        .is_some_and(|timing| timing.source == TranscriptTimingSource::Derived)
}

fn timing_changed(
    snapshot_segment: &TranscriptSegment,
    current_segment: &TranscriptSegment,
) -> bool {
    if snapshot_segment.start != current_segment.start
        || snapshot_segment.end != current_segment.end
    {
        return true;
    }
    if snapshot_segment.timing == current_segment.timing {
        return false;
    }
    !(is_derived_timing(snapshot_segment) && is_derived_timing(current_segment))
}

fn detect_changed_fields(
    snapshot_segment: &TranscriptSegment,
    current_segment: &TranscriptSegment,
) -> Vec<TranscriptDiffChangedField> {
    let mut fields = Vec::new();
    if snapshot_segment.text != current_segment.text {
        fields.push(TranscriptDiffChangedField::Text);
    }
    if snapshot_segment.translation.as_deref().unwrap_or_default()
        != current_segment.translation.as_deref().unwrap_or_default()
    {
        fields.push(TranscriptDiffChangedField::Translation);
    }
    if snapshot_segment.speaker != current_segment.speaker
        || snapshot_segment.speaker_attribution != current_segment.speaker_attribution
    {
        fields.push(TranscriptDiffChangedField::Speaker);
    }
    if timing_changed(snapshot_segment, current_segment) {
        fields.push(TranscriptDiffChangedField::Timing);
    }
    fields
}

fn is_cjk_like(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3040..=0x30FF // Hiragana & Katakana
            | 0x3400..=0x4DBF // CJK Extension A
            | 0x4E00..=0x9FFF // CJK Unified Ideographs
            | 0xAC00..=0xD7AF // Hangul Syllables
            | 0xF900..=0xFAFF // CJK Compatibility Ideographs
            | 0x20000..=0x2A6DF // CJK Extension B
    )
}

fn tokenize_for_inline_diff(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let bytes = text.as_bytes();
    let mut index = 0;

    while index < bytes.len() {
        let ch = text[index..].chars().next().unwrap();
        let ch_len = ch.len_utf8();

        if ch.is_whitespace() {
            let start = index;
            index += ch_len;
            while index < bytes.len() {
                let next = text[index..].chars().next().unwrap();
                if !next.is_whitespace() {
                    break;
                }
                index += next.len_utf8();
            }
            tokens.push(&text[start..index]);
        } else if is_cjk_like(ch) {
            tokens.push(&text[index..index + ch_len]);
            index += ch_len;
        } else if ch.is_alphanumeric() || ch == '_' || ch == '\'' || ch == '’' {
            let start = index;
            index += ch_len;
            while index < bytes.len() {
                let next = text[index..].chars().next().unwrap();
                if is_cjk_like(next)
                    || !(next.is_alphanumeric() || next == '_' || next == '\'' || next == '’')
                {
                    break;
                }
                index += next.len_utf8();
            }
            tokens.push(&text[start..index]);
        } else {
            tokens.push(&text[index..index + ch_len]);
            index += ch_len;
        }
    }

    tokens
}

fn push_diff_span(
    spans: &mut Vec<TranscriptInlineDiffSpan>,
    kind: TranscriptInlineDiffKind,
    text: &str,
) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut()
        && last.kind == kind
    {
        last.text.push_str(text);
        return;
    }
    spans.push(TranscriptInlineDiffSpan {
        kind,
        text: text.to_string(),
    });
}

pub fn build_inline_text_diff(before: &str, after: &str) -> Vec<TranscriptInlineDiffSpan> {
    if before == after {
        if before.is_empty() {
            return Vec::new();
        }
        return vec![TranscriptInlineDiffSpan {
            kind: TranscriptInlineDiffKind::Equal,
            text: before.to_string(),
        }];
    }
    if before.is_empty() {
        return vec![TranscriptInlineDiffSpan {
            kind: TranscriptInlineDiffKind::Added,
            text: after.to_string(),
        }];
    }
    if after.is_empty() {
        return vec![TranscriptInlineDiffSpan {
            kind: TranscriptInlineDiffKind::Removed,
            text: before.to_string(),
        }];
    }

    let before_tokens = tokenize_for_inline_diff(before);
    let after_tokens = tokenize_for_inline_diff(after);

    let mut prefix = 0;
    let min_len = before_tokens.len().min(after_tokens.len());
    while prefix < min_len && before_tokens[prefix] == after_tokens[prefix] {
        prefix += 1;
    }

    let mut suffix = 0;
    while suffix < (min_len - prefix)
        && before_tokens[before_tokens.len() - 1 - suffix]
            == after_tokens[after_tokens.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mut spans = Vec::new();
    for token in &before_tokens[..prefix] {
        push_diff_span(&mut spans, TranscriptInlineDiffKind::Equal, token);
    }

    let mid_before = &before_tokens[prefix..before_tokens.len() - suffix];
    let mid_after = &after_tokens[prefix..after_tokens.len() - suffix];

    if mid_before.is_empty() {
        for token in mid_after {
            push_diff_span(&mut spans, TranscriptInlineDiffKind::Added, token);
        }
    } else if mid_after.is_empty() {
        for token in mid_before {
            push_diff_span(&mut spans, TranscriptInlineDiffKind::Removed, token);
        }
    } else if mid_before.len().saturating_mul(mid_after.len()) > INLINE_DIFF_MAX_DP_CELLS {
        for token in mid_before {
            push_diff_span(&mut spans, TranscriptInlineDiffKind::Removed, token);
        }
        for token in mid_after {
            push_diff_span(&mut spans, TranscriptInlineDiffKind::Added, token);
        }
    } else {
        let rows = mid_before.len();
        let cols = mid_after.len();
        let stride = cols + 1;
        let mut lcs = vec![0_u32; (rows + 1) * stride];

        for i in (0..rows).rev() {
            for j in (0..cols).rev() {
                lcs[i * stride + j] = if mid_before[i] == mid_after[j] {
                    lcs[(i + 1) * stride + (j + 1)] + 1
                } else {
                    lcs[(i + 1) * stride + j].max(lcs[i * stride + (j + 1)])
                };
            }
        }

        let mut i = 0;
        let mut j = 0;
        while i < rows && j < cols {
            if mid_before[i] == mid_after[j] {
                push_diff_span(&mut spans, TranscriptInlineDiffKind::Equal, mid_before[i]);
                i += 1;
                j += 1;
            } else if lcs[(i + 1) * stride + j] >= lcs[i * stride + (j + 1)] {
                push_diff_span(&mut spans, TranscriptInlineDiffKind::Removed, mid_before[i]);
                i += 1;
            } else {
                push_diff_span(&mut spans, TranscriptInlineDiffKind::Added, mid_after[j]);
                j += 1;
            }
        }
        while i < rows {
            push_diff_span(&mut spans, TranscriptInlineDiffKind::Removed, mid_before[i]);
            i += 1;
        }
        while j < cols {
            push_diff_span(&mut spans, TranscriptInlineDiffKind::Added, mid_after[j]);
            j += 1;
        }
    }

    for token in &before_tokens[before_tokens.len() - suffix..] {
        push_diff_span(&mut spans, TranscriptInlineDiffKind::Equal, token);
    }

    spans
}

fn segment_time_distance(
    snapshot_segment: &TranscriptSegment,
    current_segment: &TranscriptSegment,
) -> f64 {
    (snapshot_segment.start - current_segment.start).abs()
        + (snapshot_segment.end - current_segment.end).abs()
}

fn segment_time_overlap_ratio(
    snapshot_segment: &TranscriptSegment,
    current_segment: &TranscriptSegment,
) -> f64 {
    if !snapshot_segment.start.is_finite()
        || !snapshot_segment.end.is_finite()
        || !current_segment.start.is_finite()
        || !current_segment.end.is_finite()
    {
        return 0.0;
    }
    let snap_len = (snapshot_segment.end - snapshot_segment.start).max(0.0);
    let curr_len = (current_segment.end - current_segment.start).max(0.0);
    let min_len = snap_len.min(curr_len);
    if min_len <= f64::EPSILON {
        return 0.0;
    }
    let overlap_start = snapshot_segment.start.max(current_segment.start);
    let overlap_end = snapshot_segment.end.min(current_segment.end);
    let overlap = (overlap_end - overlap_start).max(0.0);
    overlap / min_len
}

fn normalized_similarity_tokens(text: &str) -> Vec<String> {
    tokenize_for_inline_diff(text)
        .into_iter()
        .filter(|token| {
            token
                .chars()
                .any(|ch| ch.is_alphanumeric() || is_cjk_like(ch))
        })
        .map(|token| token.to_lowercase())
        .collect()
}

fn segment_text_similarity(left: &str, right: &str) -> f64 {
    let left_tokens = normalized_similarity_tokens(left);
    let right_tokens = normalized_similarity_tokens(right);
    if left_tokens.is_empty() && right_tokens.is_empty() {
        return if left.trim() == right.trim() {
            1.0
        } else {
            0.0
        };
    }
    if left_tokens.is_empty() || right_tokens.is_empty() {
        return 0.0;
    }

    let mut counts = HashMap::<&str, usize>::new();
    for token in &left_tokens {
        *counts.entry(token.as_str()).or_insert(0) += 1;
    }
    let mut intersection = 0usize;
    for token in &right_tokens {
        if let Some(count) = counts.get_mut(token.as_str())
            && *count > 0
        {
            *count -= 1;
            intersection += 1;
        }
    }
    (2.0 * intersection as f64) / (left_tokens.len() + right_tokens.len()) as f64
}

fn find_best_time_match(
    snapshot_segment: &TranscriptSegment,
    current_segments: &[TranscriptSegment],
    current_indexes_by_start: &[usize],
    used_current_indexes: &HashSet<usize>,
) -> Option<usize> {
    if !snapshot_segment.start.is_finite() || !snapshot_segment.end.is_finite() {
        return None;
    }

    // Subtract the timestamps in the same way as the distance calculation so
    // rounding at the tolerance boundary cannot exclude a valid match.
    let start = current_indexes_by_start.partition_point(|&index| {
        snapshot_segment.start - current_segments[index].start > TIME_MATCH_TOLERANCE_SECONDS
    });
    let end = current_indexes_by_start.partition_point(|&index| {
        current_segments[index].start - snapshot_segment.start <= TIME_MATCH_TOLERANCE_SECONDS
    });
    let mut best_index = None;
    let mut best_distance = f64::INFINITY;

    for &index in &current_indexes_by_start[start..end] {
        if used_current_indexes.contains(&index) {
            continue;
        }

        let distance = segment_time_distance(snapshot_segment, &current_segments[index]);
        if distance <= TIME_MATCH_TOLERANCE_SECONDS
            && (distance < best_distance
                || (distance == best_distance && best_index.is_some_and(|best| index < best)))
        {
            best_distance = distance;
            best_index = Some(index);
        }
    }

    best_index
}

fn build_row_id(snapshot_index: Option<usize>, current_index: Option<usize>) -> String {
    format!(
        "diff-{}-{}",
        snapshot_index
            .map(|index| index.to_string())
            .unwrap_or_else(|| "x".to_string()),
        current_index
            .map(|index| index.to_string())
            .unwrap_or_else(|| "x".to_string())
    )
}

fn match_segments(
    snapshot_segments: &[TranscriptSegment],
    current_segments: &[TranscriptSegment],
) -> HashMap<usize, usize> {
    let mut matches = HashMap::<usize, usize>::new();
    let mut used_current_indexes = HashSet::<usize>::new();

    match_segments_by_id(
        snapshot_segments,
        current_segments,
        &mut matches,
        &mut used_current_indexes,
    );
    match_segments_by_time(
        snapshot_segments,
        current_segments,
        &mut matches,
        &mut used_current_indexes,
    );
    match_segments_by_time_overlap(
        snapshot_segments,
        current_segments,
        &mut matches,
        &mut used_current_indexes,
    );
    match_remaining_segments_by_local_similarity(
        snapshot_segments,
        current_segments,
        &mut matches,
        &mut used_current_indexes,
    );

    matches
}

fn match_segments_by_id(
    snapshot_segments: &[TranscriptSegment],
    current_segments: &[TranscriptSegment],
    matches: &mut HashMap<usize, usize>,
    used_current_indexes: &mut HashSet<usize>,
) {
    let current_index_by_id = current_segments
        .iter()
        .enumerate()
        .map(|(index, segment)| (segment.id.as_str(), index))
        .collect::<HashMap<_, _>>();

    for (snapshot_index, snapshot_segment) in snapshot_segments.iter().enumerate() {
        let Some(current_index) = current_index_by_id
            .get(snapshot_segment.id.as_str())
            .copied()
        else {
            continue;
        };
        if used_current_indexes.contains(&current_index) {
            continue;
        }

        matches.insert(snapshot_index, current_index);
        used_current_indexes.insert(current_index);
    }
}

fn match_segments_by_time(
    snapshot_segments: &[TranscriptSegment],
    current_segments: &[TranscriptSegment],
    matches: &mut HashMap<usize, usize>,
    used_current_indexes: &mut HashSet<usize>,
) {
    if matches.len() == snapshot_segments.len()
        || used_current_indexes.len() == current_segments.len()
    {
        return;
    }

    let mut current_indexes_by_start = current_segments
        .iter()
        .enumerate()
        .filter(|(index, segment)| {
            !used_current_indexes.contains(index)
                && segment.start.is_finite()
                && segment.end.is_finite()
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    current_indexes_by_start.sort_unstable_by(|&left, &right| {
        current_segments[left]
            .start
            .total_cmp(&current_segments[right].start)
    });

    for (snapshot_index, snapshot_segment) in snapshot_segments.iter().enumerate() {
        if matches.contains_key(&snapshot_index) {
            continue;
        }

        let Some(current_index) = find_best_time_match(
            snapshot_segment,
            current_segments,
            &current_indexes_by_start,
            used_current_indexes,
        ) else {
            continue;
        };

        matches.insert(snapshot_index, current_index);
        used_current_indexes.insert(current_index);
    }
}

fn match_segments_by_time_overlap(
    snapshot_segments: &[TranscriptSegment],
    current_segments: &[TranscriptSegment],
    matches: &mut HashMap<usize, usize>,
    used_current_indexes: &mut HashSet<usize>,
) {
    if matches.len() == snapshot_segments.len()
        || used_current_indexes.len() == current_segments.len()
    {
        return;
    }

    for (snapshot_index, snapshot_segment) in snapshot_segments.iter().enumerate() {
        if matches.contains_key(&snapshot_index) {
            continue;
        }

        let mut best_index = None;
        let mut best_ratio = 0.0_f64;
        for (current_index, current_segment) in current_segments.iter().enumerate() {
            if used_current_indexes.contains(&current_index) {
                continue;
            }
            let ratio = segment_time_overlap_ratio(snapshot_segment, current_segment);
            if ratio >= TIME_OVERLAP_MIN_RATIO
                && (ratio > best_ratio
                    || (ratio == best_ratio && best_index.is_some_and(|best| current_index < best)))
            {
                best_ratio = ratio;
                best_index = Some(current_index);
            }
        }

        if let Some(current_index) = best_index {
            matches.insert(snapshot_index, current_index);
            used_current_indexes.insert(current_index);
        }
    }
}

fn within_local_similarity_window(
    snapshot_index: usize,
    snapshot_segment: &TranscriptSegment,
    current_index: usize,
    current_segment: &TranscriptSegment,
) -> bool {
    if !snapshot_segment.start.is_finite() || !current_segment.start.is_finite() {
        return snapshot_index.abs_diff(current_index) <= LOCAL_SIMILARITY_MAX_INDEX_DELTA;
    }
    if snapshot_segment.start == 0.0
        && snapshot_segment.end == 0.0
        && current_segment.start == 0.0
        && current_segment.end == 0.0
    {
        return snapshot_index.abs_diff(current_index) <= LOCAL_SIMILARITY_MAX_INDEX_DELTA;
    }
    (snapshot_segment.start - current_segment.start).abs() <= LOCAL_SIMILARITY_WINDOW_SECONDS
}

fn match_remaining_segments_by_local_similarity(
    snapshot_segments: &[TranscriptSegment],
    current_segments: &[TranscriptSegment],
    matches: &mut HashMap<usize, usize>,
    used_current_indexes: &mut HashSet<usize>,
) {
    if matches.len() == snapshot_segments.len()
        || used_current_indexes.len() == current_segments.len()
    {
        return;
    }

    let mut min_current_index = 0usize;
    for (snapshot_index, snapshot_segment) in snapshot_segments.iter().enumerate() {
        if matches.contains_key(&snapshot_index) {
            continue;
        }

        let mut best_index = None;
        let mut best_score = 0.0_f64;

        for (current_index, current_segment) in
            current_segments.iter().enumerate().skip(min_current_index)
        {
            if used_current_indexes.contains(&current_index) {
                continue;
            }
            if !within_local_similarity_window(
                snapshot_index,
                snapshot_segment,
                current_index,
                current_segment,
            ) {
                continue;
            }
            let score = segment_text_similarity(&snapshot_segment.text, &current_segment.text);
            if score >= LOCAL_SIMILARITY_MIN_SCORE
                && (score > best_score
                    || (score == best_score && best_index.is_some_and(|best| current_index < best)))
            {
                best_score = score;
                best_index = Some(current_index);
            }
        }

        if let Some(current_index) = best_index {
            matches.insert(snapshot_index, current_index);
            used_current_indexes.insert(current_index);
            min_current_index = current_index + 1;
        }
    }
}

fn build_diff_rows(
    snapshot_segments: Vec<TranscriptSegment>,
    current_segments: Vec<TranscriptSegment>,
    matches: &HashMap<usize, usize>,
) -> Vec<TranscriptDiffRow> {
    let mut rows = Vec::with_capacity(snapshot_segments.len().max(current_segments.len()));
    let mut current_segments = current_segments.into_iter().map(Some).collect::<Vec<_>>();

    for (snapshot_index, snapshot_segment) in snapshot_segments.into_iter().enumerate() {
        let Some(&current_index) = matches.get(&snapshot_index) else {
            rows.push(removed_row(snapshot_index, snapshot_segment));
            continue;
        };

        let current_segment = current_segments[current_index]
            .take()
            .expect("each current segment is matched at most once");
        rows.push(matched_row(
            snapshot_index,
            snapshot_segment,
            current_index,
            current_segment,
        ));
    }

    for (current_index, current_segment) in current_segments.into_iter().enumerate() {
        if let Some(current_segment) = current_segment {
            rows.push(added_row(current_index, current_segment));
        }
    }

    rows.sort_by(|left, right| {
        let left_time = left
            .current_segment
            .as_ref()
            .or(left.snapshot_segment.as_ref())
            .map(|s| if s.start.is_finite() { s.start } else { 0.0 })
            .unwrap_or(0.0);
        let right_time = right
            .current_segment
            .as_ref()
            .or(right.snapshot_segment.as_ref())
            .map(|s| if s.start.is_finite() { s.start } else { 0.0 })
            .unwrap_or(0.0);
        left_time
            .total_cmp(&right_time)
            .then_with(|| {
                let left_pos = left
                    .current_index
                    .or(left.snapshot_index)
                    .unwrap_or(usize::MAX);
                let right_pos = right
                    .current_index
                    .or(right.snapshot_index)
                    .unwrap_or(usize::MAX);
                left_pos.cmp(&right_pos)
            })
            .then_with(|| left.snapshot_index.cmp(&right.snapshot_index))
            .then_with(|| left.current_index.cmp(&right.current_index))
    });
    rows
}

fn matched_row(
    snapshot_index: usize,
    snapshot_segment: TranscriptSegment,
    current_index: usize,
    current_segment: TranscriptSegment,
) -> TranscriptDiffRow {
    let changed_fields = detect_changed_fields(&snapshot_segment, &current_segment);
    let is_unchanged =
        changed_fields.is_empty() && snapshot_segment.is_final == current_segment.is_final;
    let status = if is_unchanged {
        TranscriptDiffStatus::Unchanged
    } else {
        TranscriptDiffStatus::Modified
    };

    let text_diff = if changed_fields.contains(&TranscriptDiffChangedField::Text) {
        build_inline_text_diff(&snapshot_segment.text, &current_segment.text)
    } else {
        Vec::new()
    };

    let translation_diff = if changed_fields.contains(&TranscriptDiffChangedField::Translation) {
        build_inline_text_diff(
            snapshot_segment.translation.as_deref().unwrap_or_default(),
            current_segment.translation.as_deref().unwrap_or_default(),
        )
    } else {
        Vec::new()
    };

    TranscriptDiffRow {
        id: build_row_id(Some(snapshot_index), Some(current_index)),
        status,
        snapshot_segment: Some(snapshot_segment),
        current_segment: Some(current_segment),
        snapshot_index: Some(snapshot_index),
        current_index: Some(current_index),
        changed_fields,
        text_diff,
        translation_diff,
    }
}

fn removed_row(snapshot_index: usize, snapshot_segment: TranscriptSegment) -> TranscriptDiffRow {
    TranscriptDiffRow {
        id: build_row_id(Some(snapshot_index), None),
        status: TranscriptDiffStatus::Removed,
        snapshot_segment: Some(snapshot_segment),
        current_segment: None,
        snapshot_index: Some(snapshot_index),
        current_index: None,
        changed_fields: Vec::new(),
        text_diff: Vec::new(),
        translation_diff: Vec::new(),
    }
}

fn added_row(current_index: usize, current_segment: TranscriptSegment) -> TranscriptDiffRow {
    TranscriptDiffRow {
        id: build_row_id(None, Some(current_index)),
        status: TranscriptDiffStatus::Added,
        snapshot_segment: None,
        current_segment: Some(current_segment),
        snapshot_index: None,
        current_index: Some(current_index),
        changed_fields: Vec::new(),
        text_diff: Vec::new(),
        translation_diff: Vec::new(),
    }
}

pub fn build_transcript_diff(
    snapshot_segments: Vec<TranscriptSegment>,
    current_segments: Vec<TranscriptSegment>,
) -> TranscriptDiffResult {
    let snapshot_segments = normalize_segments(snapshot_segments);
    let current_segments = normalize_segments(current_segments);
    let matches = match_segments(&snapshot_segments, &current_segments);
    let rows = build_diff_rows(snapshot_segments, current_segments, &matches);
    let mut added_count = 0usize;
    let mut removed_count = 0usize;
    let mut modified_count = 0usize;
    for row in &rows {
        match row.status {
            TranscriptDiffStatus::Added => added_count += 1,
            TranscriptDiffStatus::Removed => removed_count += 1,
            TranscriptDiffStatus::Modified => modified_count += 1,
            TranscriptDiffStatus::Unchanged => {}
        }
    }
    let changed_count = added_count + removed_count + modified_count;

    TranscriptDiffResult {
        rows,
        changed_count,
        added_count,
        removed_count,
        modified_count,
    }
}

pub fn restore_transcript_diff_rows(
    rows: Vec<TranscriptDiffRow>,
    selected_row_ids: Vec<String>,
) -> Vec<TranscriptSegment> {
    let selected_row_ids = selected_row_ids.into_iter().collect::<HashSet<_>>();
    let mut next_segments = Vec::new();

    for row in rows {
        let selected = selected_row_ids.contains(&row.id);
        if selected {
            if row.status == TranscriptDiffStatus::Added {
                continue;
            }

            if let Some(snapshot_segment) = row.snapshot_segment {
                next_segments.push(snapshot_segment);
            }
            continue;
        }

        if let Some(current_segment) = row.current_segment {
            next_segments.push(current_segment);
        }
    }

    normalize_segments(next_segments)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(id: &str, text: &str, start: f64, end: f64) -> TranscriptSegment {
        TranscriptSegment {
            id: id.to_string(),
            text: text.to_string(),
            start,
            end,
            is_final: true,
            timing: None,
            tokens: None,
            timestamps: None,
            durations: None,
            translation: None,
            draft_translation: None,
            speaker: None,
            speaker_attribution: None,
        }
    }

    fn match_segments_reference(
        snapshot_segments: &[TranscriptSegment],
        current_segments: &[TranscriptSegment],
    ) -> HashMap<usize, usize> {
        let mut matches = HashMap::new();
        let mut used = HashSet::new();
        match_segments_by_id(snapshot_segments, current_segments, &mut matches, &mut used);
        for (snapshot_index, snapshot) in snapshot_segments.iter().enumerate() {
            if matches.contains_key(&snapshot_index) {
                continue;
            }
            let mut best_index = None;
            let mut best_distance = f64::INFINITY;
            for (index, current) in current_segments.iter().enumerate() {
                if used.contains(&index) {
                    continue;
                }
                let distance = segment_time_distance(snapshot, current);
                if distance <= TIME_MATCH_TOLERANCE_SECONDS && distance < best_distance {
                    best_distance = distance;
                    best_index = Some(index);
                }
            }
            if let Some(index) = best_index {
                matches.insert(snapshot_index, index);
                used.insert(index);
            }
        }
        match_segments_by_time_overlap(
            snapshot_segments,
            current_segments,
            &mut matches,
            &mut used,
        );
        match_remaining_segments_by_local_similarity(
            snapshot_segments,
            current_segments,
            &mut matches,
            &mut used,
        );
        matches
    }

    #[test]
    fn indexed_matching_preserves_linear_matching_with_unordered_and_duplicate_segments() {
        let mut seed = 73_u64;
        for case in 0..200 {
            let mut make_segments = |count| {
                (0..count)
                    .map(|_| {
                        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                        let start = ((seed >> 16) % 160) as f64 / 8.0;
                        let end = start + ((seed >> 32) % 16) as f64 / 8.0;
                        segment(&format!("id-{}", seed % 96), "text", start, end)
                    })
                    .collect::<Vec<_>>()
            };
            let snapshot = make_segments(case % 65);
            let current = make_segments((case * 17) % 65);
            assert_eq!(
                match_segments(&snapshot, &current),
                match_segments_reference(&snapshot, &current),
                "case {case}"
            );
        }
    }

    #[test]
    fn indexed_matching_preserves_ties_tolerance_boundaries_and_nonfinite_times() {
        let times = [
            0.0,
            -0.0,
            -1.5,
            1.5,
            1.5_f64.next_down(),
            1.5_f64.next_up(),
            1.0e16,
            f64::MAX,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
        ];
        for &start in &times {
            for &end in &times {
                let snapshot = vec![segment("snapshot", "text", start, end)];
                let current = times
                    .iter()
                    .enumerate()
                    .map(|(index, &time)| segment(&format!("current-{index}"), "text", time, time))
                    .collect::<Vec<_>>();
                assert_eq!(
                    match_segments(&snapshot, &current),
                    match_segments_reference(&snapshot, &current),
                    "start {start}, end {end}"
                );
            }
        }
        let snapshot = vec![segment("snapshot", "text", 2.0, 3.0)];
        let current = vec![
            segment("first", "text", 2.5, 3.0),
            segment("second", "text", 1.5, 3.0),
        ];
        assert_eq!(match_segments(&snapshot, &current).get(&0), Some(&0));
    }

    #[test]
    #[ignore = "manual comparison of linear and indexed transcript matching"]
    fn measure_transcript_diff_matching() {
        use std::{hint::black_box, time::Instant};

        for (name, count, same_ids, spacing) in [
            ("regenerated-1000", 1000, false, 2.0),
            ("regenerated-8000", 8000, false, 2.0),
            ("same-ids-8000", 8000, true, 2.0),
            ("overlapping-1000", 1000, false, 0.0),
        ] {
            let snapshot = (0..count)
                .map(|index| {
                    let start = index as f64 * spacing;
                    segment(&format!("snapshot-{index}"), "text", start, start + 1.0)
                })
                .collect::<Vec<_>>();
            let mut current = snapshot.clone();
            if !same_ids {
                for (index, segment) in current.iter_mut().enumerate() {
                    segment.id = format!("current-{index}");
                }
            }
            let started = Instant::now();
            let reference = black_box(match_segments_reference(&snapshot, &current));
            let reference_ms = started.elapsed().as_secs_f64() * 1000.0;
            let started = Instant::now();
            let indexed = black_box(match_segments(&snapshot, &current));
            let indexed_ms = started.elapsed().as_secs_f64() * 1000.0;
            assert_eq!(indexed, reference);
            println!("{name}: linear_ms={reference_ms:.3} indexed_ms={indexed_ms:.3}");
        }
    }

    #[test]
    #[ignore = "manual measurement of the complete transcript diff entry point"]
    fn measure_transcript_diff_build() {
        use crate::transcription::transcript::{
            TranscriptTiming, TranscriptTimingLevel, TranscriptTimingSource, TranscriptTimingUnit,
        };
        use std::{hint::black_box, time::Instant};

        let snapshot = (0..8000)
            .map(|index| {
                let start = index as f64 * 2.0;
                let mut segment = segment(
                    &format!("segment-{index}"),
                    &"transcript ".repeat(8),
                    start,
                    start + 1.0,
                );
                segment.timing = Some(TranscriptTiming {
                    level: TranscriptTimingLevel::Token,
                    source: TranscriptTimingSource::Model,
                    units: (0..8)
                        .map(|unit| TranscriptTimingUnit {
                            text: "transcript".to_string(),
                            start: start + unit as f64 / 8.0,
                            end: start + (unit + 1) as f64 / 8.0,
                        })
                        .collect(),
                });
                segment
            })
            .collect::<Vec<_>>();
        for run in 0..5 {
            let before = snapshot.clone();
            let after = snapshot.clone();
            let started = Instant::now();
            let result = black_box(build_transcript_diff(before, after));
            println!(
                "diff-build-8000 run={run} elapsed_ms={:.3}",
                started.elapsed().as_secs_f64() * 1000.0
            );
            assert_eq!(result.rows.len(), 8000);
            assert_eq!(result.changed_count, 0);
        }
    }

    #[test]
    fn transcript_diff_moves_segment_payloads_into_matched_added_and_removed_rows() {
        use crate::transcription::transcript::{
            TranscriptTiming, TranscriptTimingLevel, TranscriptTimingSource, TranscriptTimingUnit,
        };

        let mut before = segment("same", "hello", 0.0, 1.0);
        before.translation = Some("bonjour".to_string());
        before.tokens = Some(vec!["hello".to_string()]);
        before.timing = Some(TranscriptTiming {
            level: TranscriptTimingLevel::Token,
            source: TranscriptTimingSource::Model,
            units: vec![TranscriptTimingUnit {
                text: "hello".to_string(),
                start: 0.0,
                end: 1.0,
            }],
        });
        let after = before.clone();
        let payload_addresses = |segment: &TranscriptSegment| {
            (
                segment.text.as_ptr(),
                segment.translation.as_ref().unwrap().as_ptr(),
                segment.tokens.as_ref().unwrap()[0].as_ptr(),
                segment.timing.as_ref().unwrap().units[0].text.as_ptr(),
            )
        };
        for (snapshot, current) in [
            (vec![before.clone()], vec![after.clone()]),
            (vec![before], vec![]),
            (vec![], vec![after]),
        ] {
            let snapshot_addresses = snapshot.first().map(payload_addresses);
            let current_addresses = current.first().map(payload_addresses);
            let result = build_transcript_diff(snapshot, current);
            assert_eq!(result.rows.len(), 1);
            assert_eq!(
                result.rows[0]
                    .snapshot_segment
                    .as_ref()
                    .map(payload_addresses),
                snapshot_addresses
            );
            assert_eq!(
                result.rows[0]
                    .current_segment
                    .as_ref()
                    .map(payload_addresses),
                current_addresses
            );
        }
    }

    #[test]
    fn transcript_diff_matches_segments_by_id_first() {
        let result = build_transcript_diff(
            vec![segment("same", "before", 0.0, 1.0)],
            vec![segment("same", "after", 10.0, 11.0)],
        );

        assert_eq!(result.rows.len(), 1);
        assert_eq!(result.rows[0].id, "diff-0-0");
        assert_eq!(result.rows[0].status, TranscriptDiffStatus::Modified);
        assert_eq!(result.changed_count, 1);
    }

    #[test]
    fn transcript_diff_uses_time_match_within_tolerance() {
        let result = build_transcript_diff(
            vec![segment("snapshot", "hello", 1.0, 2.0)],
            vec![segment("current", "hello", 1.3, 2.2)],
        );

        assert_eq!(result.rows[0].id, "diff-0-0");
        assert_eq!(result.rows[0].status, TranscriptDiffStatus::Modified);
    }

    #[test]
    fn transcript_diff_treats_missing_and_empty_translation_as_same_content() {
        let mut current = segment("same", "hello", 0.0, 1.0);
        current.translation = Some(String::new());

        let result = build_transcript_diff(vec![segment("same", "hello", 0.0, 1.0)], vec![current]);

        assert_eq!(result.rows[0].status, TranscriptDiffStatus::Unchanged);
        assert_eq!(result.changed_count, 0);
    }

    #[test]
    fn transcript_diff_pairs_remaining_segments_within_local_window_by_similarity() {
        let result = build_transcript_diff(
            vec![segment("snapshot-a", "a", 0.0, 1.0)],
            vec![segment("current-a", "a", 10.0, 11.0)],
        );

        assert_eq!(result.rows[0].id, "diff-0-0");
        assert_eq!(result.rows[0].status, TranscriptDiffStatus::Modified);
        assert_eq!(
            result.rows[0].changed_fields,
            vec![TranscriptDiffChangedField::Timing]
        );
    }

    #[test]
    fn transcript_diff_does_not_false_pair_distant_unrelated_segments() {
        let result = build_transcript_diff(
            vec![segment(
                "snapshot-intro",
                "Welcome to the meeting",
                0.0,
                2.0,
            )],
            vec![segment(
                "current-outro",
                "Thanks everyone goodbye",
                300.0,
                304.0,
            )],
        );

        assert_eq!(result.rows.len(), 2);
        assert_eq!(result.rows[0].status, TranscriptDiffStatus::Removed);
        assert_eq!(result.rows[1].status, TranscriptDiffStatus::Added);
        assert_eq!(result.removed_count, 1);
        assert_eq!(result.added_count, 1);
        assert_eq!(result.modified_count, 0);
        assert_eq!(result.changed_count, 2);
    }

    #[test]
    fn transcript_diff_detects_changed_fields_and_cjk_latin_inline_spans() {
        use crate::transcription::transcript::SpeakerTag;

        let mut before = segment("s1", "今天我们讨论Rust并发模型。", 0.0, 3.0);
        before.translation = Some("Today we discuss Rust concurrency.".to_string());
        before.speaker = Some(SpeakerTag {
            id: "spk-1".to_string(),
            label: "Speaker 1".to_string(),
            kind: "anonymous".to_string(),
            score: None,
        });

        let mut after = before.clone();
        after.text = "今天我们探讨Rust异步模型！".to_string();
        after.translation = Some("Today we explore Rust async model!".to_string());
        after.speaker = Some(SpeakerTag {
            id: "prof-alice".to_string(),
            label: "Alice".to_string(),
            kind: "identified".to_string(),
            score: Some(0.95),
        });

        let result = build_transcript_diff(vec![before], vec![after]);
        assert_eq!(result.rows.len(), 1);
        let row = &result.rows[0];
        assert_eq!(row.status, TranscriptDiffStatus::Modified);
        assert_eq!(
            row.changed_fields,
            vec![
                TranscriptDiffChangedField::Text,
                TranscriptDiffChangedField::Translation,
                TranscriptDiffChangedField::Speaker,
            ]
        );
        assert!(row.text_diff.iter().any(|span| {
            span.kind == TranscriptInlineDiffKind::Removed && span.text.contains("论")
        }));
        assert!(row.text_diff.iter().any(|span| {
            span.kind == TranscriptInlineDiffKind::Added && span.text.contains("探")
        }));
        assert!(row.text_diff.iter().any(|span| {
            span.kind == TranscriptInlineDiffKind::Removed && span.text.contains("并发")
        }));
        assert!(row.text_diff.iter().any(|span| {
            span.kind == TranscriptInlineDiffKind::Added && span.text.contains("异步")
        }));
        assert!(row.text_diff.iter().any(|span| {
            span.kind == TranscriptInlineDiffKind::Equal && span.text.contains("Rust")
        }));
        assert!(row.translation_diff.iter().any(|span| {
            span.kind == TranscriptInlineDiffKind::Removed && span.text.contains("discuss")
        }));
        assert!(row.translation_diff.iter().any(|span| {
            span.kind == TranscriptInlineDiffKind::Added && span.text.contains("explore")
        }));
    }

    #[test]
    fn transcript_diff_reports_added_and_removed_rows() {
        let added = build_transcript_diff(
            vec![segment("same", "same", 0.0, 1.0)],
            vec![
                segment("same", "same", 0.0, 1.0),
                segment("added", "added", 2.0, 3.0),
            ],
        );
        assert_eq!(added.rows[0].status, TranscriptDiffStatus::Unchanged);
        assert_eq!(added.rows[1].status, TranscriptDiffStatus::Added);
        assert_eq!(added.changed_count, 1);

        let removed = build_transcript_diff(
            vec![
                segment("same", "same", 0.0, 1.0),
                segment("removed", "removed", 2.0, 3.0),
            ],
            vec![segment("same", "same", 0.0, 1.0)],
        );
        assert_eq!(removed.rows[0].status, TranscriptDiffStatus::Unchanged);
        assert_eq!(removed.rows[1].status, TranscriptDiffStatus::Removed);
        assert_eq!(removed.changed_count, 1);
    }

    #[test]
    fn transcript_diff_changed_count_excludes_unchanged_rows() {
        let result = build_transcript_diff(
            vec![
                segment("same", "same", 0.0, 1.0),
                segment("changed", "before", 2.0, 3.0),
            ],
            vec![
                segment("same", "same", 0.0, 1.0),
                segment("changed", "after", 2.0, 3.0),
                segment("added", "added", 4.0, 5.0),
            ],
        );

        assert_eq!(result.changed_count, 2);
    }

    #[test]
    fn restore_transcript_diff_rows_replaces_selected_rows_and_drops_selected_added_rows() {
        let result = build_transcript_diff(
            vec![segment("same", "snapshot", 0.0, 1.0)],
            vec![
                segment("same", "current", 0.0, 1.0),
                segment("added", "added", 2.0, 3.0),
            ],
        );
        let selected = result
            .rows
            .iter()
            .map(|row| row.id.clone())
            .collect::<Vec<_>>();

        let restored = restore_transcript_diff_rows(result.rows, selected);

        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].text, "snapshot");
    }

    #[test]
    fn transcript_diff_out_of_order_matching_sorts_correctly() {
        let result = build_transcript_diff(
            vec![
                segment("A", "A_snap", 0.0, 1.0),
                segment("B", "B_snap", 2.0, 3.0),
            ],
            vec![
                segment("B", "B_curr", 2.0, 3.0),
                segment("A", "A_curr", 0.0, 1.0),
            ],
        );

        assert_eq!(result.rows.len(), 2);
        assert_eq!(result.rows[0].id, "diff-0-1"); // A's row: snapshot_index 0, current_index 1 (starts at 0.0)
        assert_eq!(result.rows[1].id, "diff-1-0"); // B's row: snapshot_index 1, current_index 0 (starts at 2.0)
    }
}
