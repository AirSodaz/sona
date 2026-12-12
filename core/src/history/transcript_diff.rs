use std::collections::{HashMap, HashSet};

use crate::transcription::transcript::{TranscriptSegment, ensure_transcript_segment_timing};

use super::{TranscriptDiffResult, TranscriptDiffRow, TranscriptDiffStatus};

const TIME_MATCH_TOLERANCE_SECONDS: f64 = 1.5;

fn normalize_segments(mut segments: Vec<TranscriptSegment>) -> Vec<TranscriptSegment> {
    for segment in &mut segments {
        ensure_transcript_segment_timing(segment);
    }
    segments
}

fn is_same_segment_content(
    snapshot_segment: Option<&TranscriptSegment>,
    current_segment: Option<&TranscriptSegment>,
) -> bool {
    let Some(snapshot_segment) = snapshot_segment else {
        return current_segment.is_none();
    };
    let Some(current_segment) = current_segment else {
        return false;
    };

    snapshot_segment.end == current_segment.end
        && snapshot_segment.is_final == current_segment.is_final
        && snapshot_segment.speaker == current_segment.speaker
        && snapshot_segment.speaker_attribution == current_segment.speaker_attribution
        && snapshot_segment.start == current_segment.start
        && snapshot_segment.text == current_segment.text
        && snapshot_segment.timing == current_segment.timing
        && snapshot_segment.translation.as_deref().unwrap_or_default()
            == current_segment.translation.as_deref().unwrap_or_default()
}

fn segment_time_distance(
    snapshot_segment: &TranscriptSegment,
    current_segment: &TranscriptSegment,
) -> f64 {
    (snapshot_segment.start - current_segment.start).abs()
        + (snapshot_segment.end - current_segment.end).abs()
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
    match_remaining_segments_by_order(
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

fn match_remaining_segments_by_order(
    snapshot_segments: &[TranscriptSegment],
    current_segments: &[TranscriptSegment],
    matches: &mut HashMap<usize, usize>,
    used_current_indexes: &mut HashSet<usize>,
) {
    let mut next_unmatched_current_index = 0;

    for snapshot_index in 0..snapshot_segments.len() {
        if matches.contains_key(&snapshot_index) {
            continue;
        }

        while next_unmatched_current_index < current_segments.len()
            && used_current_indexes.contains(&next_unmatched_current_index)
        {
            next_unmatched_current_index += 1;
        }

        if next_unmatched_current_index >= current_segments.len() {
            break;
        }

        matches.insert(snapshot_index, next_unmatched_current_index);
        used_current_indexes.insert(next_unmatched_current_index);
        next_unmatched_current_index += 1;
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
            .map(|s| s.start)
            .unwrap_or(0.0);
        let right_time = right
            .current_segment
            .as_ref()
            .or(right.snapshot_segment.as_ref())
            .map(|s| s.start)
            .unwrap_or(0.0);
        left_time
            .partial_cmp(&right_time)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.id.cmp(&right.id))
    });
    rows
}

fn matched_row(
    snapshot_index: usize,
    snapshot_segment: TranscriptSegment,
    current_index: usize,
    current_segment: TranscriptSegment,
) -> TranscriptDiffRow {
    let status = if is_same_segment_content(Some(&snapshot_segment), Some(&current_segment)) {
        TranscriptDiffStatus::Unchanged
    } else {
        TranscriptDiffStatus::Modified
    };

    TranscriptDiffRow {
        id: build_row_id(Some(snapshot_index), Some(current_index)),
        status,
        snapshot_segment: Some(snapshot_segment),
        current_segment: Some(current_segment),
        snapshot_index: Some(snapshot_index),
        current_index: Some(current_index),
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
    }
}

fn changed_row_count(rows: &[TranscriptDiffRow]) -> usize {
    rows.iter()
        .filter(|row| row.status != TranscriptDiffStatus::Unchanged)
        .count()
}

pub fn build_transcript_diff(
    snapshot_segments: Vec<TranscriptSegment>,
    current_segments: Vec<TranscriptSegment>,
) -> TranscriptDiffResult {
    let snapshot_segments = normalize_segments(snapshot_segments);
    let current_segments = normalize_segments(current_segments);
    let matches = match_segments(&snapshot_segments, &current_segments);
    let rows = build_diff_rows(snapshot_segments, current_segments, &matches);
    let changed_count = changed_row_count(&rows);

    TranscriptDiffResult {
        rows,
        changed_count,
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
        match_remaining_segments_by_order(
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
            let snapshot_addresses = snapshot.first().map(&payload_addresses);
            let current_addresses = current.first().map(&payload_addresses);
            let result = build_transcript_diff(snapshot, current);
            assert_eq!(result.rows.len(), 1);
            assert_eq!(
                result.rows[0]
                    .snapshot_segment
                    .as_ref()
                    .map(&payload_addresses),
                snapshot_addresses
            );
            assert_eq!(
                result.rows[0]
                    .current_segment
                    .as_ref()
                    .map(&payload_addresses),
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
    fn transcript_diff_pairs_remaining_segments_by_order() {
        let result = build_transcript_diff(
            vec![segment("snapshot-a", "a", 0.0, 1.0)],
            vec![segment("current-a", "a", 10.0, 11.0)],
        );

        assert_eq!(result.rows[0].id, "diff-0-0");
        assert_eq!(result.rows[0].status, TranscriptDiffStatus::Modified);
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
