use sona_core::llm::tasks::{
    LlmSegmentInput, LlmTaskType, SummarySegmentInput, SummaryTemplateConfig, build_polish_prompt,
    build_summary_chunk_prompt, build_summary_finalize_prompt, build_translate_prompt,
    plan_segment_task_chunks, prompt_char_count, split_summary_segments,
};

fn sample_segments() -> Vec<LlmSegmentInput> {
    vec![
        LlmSegmentInput {
            id: "1".to_string(),
            text: "hello".to_string(),
        },
        LlmSegmentInput {
            id: "2".to_string(),
            text: "world".to_string(),
        },
        LlmSegmentInput {
            id: "3".to_string(),
            text: "again".to_string(),
        },
    ]
}

fn sample_summary_segments() -> Vec<SummarySegmentInput> {
    vec![
        SummarySegmentInput {
            id: "1".to_string(),
            text: "Opening discussion about the roadmap.".to_string(),
            start: 0.0,
            end: 12.0,
            is_final: true,
        },
        SummarySegmentInput {
            id: "2".to_string(),
            text: "The team agreed to ship the beta next month.".to_string(),
            start: 12.0,
            end: 26.0,
            is_final: true,
        },
        SummarySegmentInput {
            id: "3".to_string(),
            text: "Alice will prepare the onboarding checklist.".to_string(),
            start: 26.0,
            end: 39.0,
            is_final: true,
        },
    ]
}

#[test]
fn dynamic_segment_planning_uses_prompt_budget() {
    let segments = vec![
        LlmSegmentInput {
            id: "1".to_string(),
            text: "AAAAAA".to_string(),
        },
        LlmSegmentInput {
            id: "2".to_string(),
            text: "BBBBBB".to_string(),
        },
        LlmSegmentInput {
            id: "3".to_string(),
            text: "CCCCCC".to_string(),
        },
    ];
    let mut build_prompt = |chunk: &[LlmSegmentInput]| {
        chunk
            .iter()
            .map(|segment| segment.text.as_str())
            .collect::<Vec<_>>()
            .join("|")
    };

    let planned = plan_segment_task_chunks(
        "task-dynamic-1",
        LlmTaskType::Polish,
        &segments,
        None,
        19,
        &mut build_prompt,
    );

    assert_eq!(
        planned
            .iter()
            .map(|chunk| (chunk.start, chunk.end, chunk.prompt.as_str()))
            .collect::<Vec<_>>(),
        vec![(0, 2, "AAAAAA|BBBBBB"), (2, 3, "CCCCCC")]
    );
}

#[test]
fn polish_prompt_context_and_keywords_reduce_chunk_capacity() {
    let segments = sample_segments();
    let context = "Project roadmap context. ".repeat(3);
    let keywords = "Sona, roadmap, launch. ".repeat(3);
    let without_context_two = prompt_char_count(&build_polish_prompt(&segments[..2], None, None));
    let with_context_one = prompt_char_count(&build_polish_prompt(
        &segments[..1],
        Some(&context),
        Some(&keywords),
    ));
    let with_context_two = prompt_char_count(&build_polish_prompt(
        &segments[..2],
        Some(&context),
        Some(&keywords),
    ));
    let budget = with_context_one.max(without_context_two);

    assert!(budget < with_context_two);

    let without_context = plan_segment_task_chunks(
        "task-dynamic-2",
        LlmTaskType::Polish,
        &segments,
        None,
        budget,
        &mut |chunk| build_polish_prompt(chunk, None, None),
    );
    let with_context = plan_segment_task_chunks(
        "task-dynamic-3",
        LlmTaskType::Polish,
        &segments,
        None,
        budget,
        &mut |chunk| build_polish_prompt(chunk, Some(&context), Some(&keywords)),
    );

    assert!(without_context[0].end - without_context[0].start >= 2);
    assert_eq!(with_context[0].end - with_context[0].start, 1);
}

#[test]
fn prompts_and_summary_planning_are_core_owned() {
    let template = SummaryTemplateConfig {
        id: "meeting".to_string(),
        name: "Meeting".to_string(),
        instructions: "1. Meeting overview.\n2. Decisions made.".to_string(),
    };
    let summary_segments = sample_summary_segments();

    let translate_prompt =
        build_translate_prompt(&sample_segments()[..2], "zh", Some("Chinese (Simplified)"));
    let chunk_prompt = build_summary_chunk_prompt(&template, &summary_segments[..2], 1, 2);
    let finalize_prompt =
        build_summary_finalize_prompt(&template, &["Chunk 1 summary".to_string()]);
    let chunks = split_summary_segments(&summary_segments, 70);

    assert!(translate_prompt.contains("Chinese (Simplified)"));
    assert!(translate_prompt.contains("replace 'text' with 'translation'"));
    assert!(chunk_prompt.contains("Use the same language as the transcript."));
    assert!(chunk_prompt.contains("Meeting overview."));
    assert!(finalize_prompt.contains("[Chunk 1]"));
    assert_eq!(chunks.len(), 3);
}

fn planning_fixture(n: usize) -> Vec<LlmSegmentInput> {
    (0..n)
        .map(|i| LlmSegmentInput {
            id: format!("segment-{}", i),
            text: match i % 3 {
                0 => format!("Discuss \"phase {i}\" and review the minutes.\n"),
                1 => "\u{4f1a}\u{8bae}\u{8bb0}\u{5f55}\u{3002} ".repeat(5),
                _ => "Next item.".repeat(1 + i % 7),
            },
        })
        .collect()
}

#[test]
#[ignore = "manual transcript prompt planning measurement, excluding model inference"]
fn measure_prompt_planning() {
    use sona_core::llm::tasks::*;
    let segments = planning_fixture(4000);
    for (size, tokens) in [(None, None), (None, Some(4096)), (Some(1), None)] {
        let budget = LlmTaskBudget {
            prompt_char_budget: 16000,
            prompt_token_budget: tokens,
            max_output_tokens: tokens,
        };
        let mut builds = 0;
        let start = std::time::Instant::now();
        let chunks = plan_segment_chunks_with_budget(&segments, size, budget, |chunk| {
            builds += 1;
            build_translate_task_input_with_context(chunk, "fr", None, Some("Meeting"), None)
        })
        .unwrap();
        println!(
            "size={size:?} tokens={tokens:?} chunks={} builds={builds} elapsed={:?}",
            chunks.len(),
            start.elapsed()
        );
        assert_eq!(chunks.last().unwrap().end, segments.len());
    }
    let mut builds = 0;
    let start = std::time::Instant::now();
    let chunks = plan_segment_task_chunks(
        "mobile",
        LlmTaskType::Polish,
        &segments,
        None,
        16000,
        &mut |chunk| {
            builds += 1;
            build_polish_prompt(chunk, Some("Meeting"), None)
        },
    );
    println!(
        "mobile chunks={} builds={builds} elapsed={:?}",
        chunks.len(),
        start.elapsed()
    );
    assert_eq!(chunks.last().unwrap().end, segments.len());
}

#[test]
fn dynamic_plans_match_greedy_prefixes_at_budget_boundaries() {
    use sona_core::llm::tasks::*;
    let segments = planning_fixture(57);
    let build = |slice: &[LlmSegmentInput]| {
        build_translate_task_input_with_context(slice, "fr", None, Some("Meeting"), Some("Terms"))
    };
    for n in [1, 2, 3, 4, 7, 8, 9, 17, 33, 57] {
        let sample = build(&segments[..n]);
        let chars = prompt_char_count(&sample);
        let tokens = conservative_token_estimate(&sample);
        let output = estimate_structured_output_tokens(&segments[..n]);
        for (char_limit, prompt_limit, out_limit, max_items) in [
            (chars, None, None, None),
            (chars - 1, None, None, None),
            (usize::MAX, Some(tokens), None, Some(0)),
            (usize::MAX, None, Some(output), None),
            (chars, Some(tokens), Some(output), Some(5)),
        ] {
            let budget = LlmTaskBudget {
                prompt_char_budget: char_limit,
                prompt_token_budget: prompt_limit,
                max_output_tokens: out_limit,
            };
            let plan = plan_segment_chunks_with_budget(&segments, max_items, budget, build);
            let mut expected = Vec::new();
            let mut start = 0;
            while start < segments.len() {
                let mut last = None;
                for end in start + 1..=segments.len() {
                    let slice = &segments[start..end];
                    let prompt = build(slice);
                    if prompt_char_count(&prompt) > char_limit
                        || prompt_limit
                            .is_some_and(|limit| conservative_token_estimate(&prompt) > limit)
                        || out_limit
                            .is_some_and(|limit| estimate_structured_output_tokens(slice) > limit)
                        || max_items.is_some_and(|limit| limit > 0 && slice.len() > limit)
                    {
                        break;
                    }
                    last = Some(PlannedSegmentChunk { start, end, prompt });
                }
                let Some(chunk) = last else {
                    break;
                };
                start = chunk.end;
                expected.push(chunk);
            }
            if start < segments.len() {
                assert!(
                    plan.unwrap_err()
                        .to_string()
                        .contains(&format!("'{}'", segments[start].id))
                );
            } else {
                assert_eq!(plan.unwrap(), expected);
            }
        }
    }
}

#[test]
fn mobile_planning_keeps_oversized_singles_and_fixed_sizes() {
    let segments = planning_fixture(61);
    for (size, count) in [(None, 61), (Some(0), 3), (Some(10), 7)] {
        let chunks = plan_segment_task_chunks(
            "mobile",
            LlmTaskType::Translate,
            &segments,
            size,
            0,
            &mut |chunk| build_translate_prompt(chunk, "fr", None),
        );
        assert_eq!(chunks.len(), count);
        for chunk in chunks {
            assert_eq!(
                chunk.prompt,
                build_translate_prompt(&segments[chunk.start..chunk.end], "fr", None)
            );
        }
    }
}
