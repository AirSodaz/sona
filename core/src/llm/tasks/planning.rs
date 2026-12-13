use crate::llm::provider_protocol::LlmModelSummary;

pub const DEFAULT_SEGMENT_CHUNK_SIZE: usize = 30;
pub const DEFAULT_SEGMENT_CONTEXT_CHAR_BUDGET: usize = 32_000;
pub const DEFAULT_SEGMENT_PROMPT_CHAR_BUDGET: usize = DEFAULT_SEGMENT_CONTEXT_CHAR_BUDGET / 2;
pub const DEFAULT_SUMMARY_CHUNK_CHAR_BUDGET: usize = 6000;
pub const MIN_SUMMARY_CHUNK_CHAR_BUDGET: usize = 1200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedSegmentChunk {
    pub start: usize,
    pub end: usize,
    pub prompt: String,
}

fn normalize_chunk_size(chunk_size: Option<usize>) -> usize {
    chunk_size
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_SEGMENT_CHUNK_SIZE)
}

pub fn prompt_char_count(prompt: &str) -> usize {
    prompt.chars().count()
}

// Each production builder appends either JSON records or space-separated text.
// Character, token and output costs are therefore monotone for a fixed start.
// Grow exponentially before bisecting: probing half a long recording for every
// short chunk would itself do quadratic work. Keep the last fitting prompt.
fn longest_prompt(
    max_len: usize,
    mut try_len: impl FnMut(usize) -> Option<String>,
) -> Option<(usize, String)> {
    let mut accepted = (1, try_len(1)?);
    while accepted.0 < max_len {
        let mut upper = accepted.0.saturating_mul(2).min(max_len);
        if let Some(prompt) = try_len(upper) {
            accepted = (upper, prompt);
            continue;
        }
        while upper - accepted.0 > 1 {
            let mid = accepted.0 + (upper - accepted.0) / 2;
            if let Some(prompt) = try_len(mid) {
                accepted = (mid, prompt);
            } else {
                upper = mid;
            }
        }
        break;
    }
    Some(accepted)
}

/// Dynamic planning requires a deterministic builder whose length never
/// shrinks when more segments are appended. Fixed-size chunks ignore budgets.
pub fn plan_segment_task_chunks<BuildPrompt>(
    _task_id: &str,
    _task_type: super::LlmTaskType,
    segments: &[super::LlmSegmentInput],
    chunk_size: Option<usize>,
    prompt_char_budget: usize,
    build_prompt: &mut BuildPrompt,
) -> Vec<PlannedSegmentChunk>
where
    BuildPrompt: FnMut(&[super::LlmSegmentInput]) -> String,
{
    if segments.is_empty() {
        return Vec::new();
    }

    if chunk_size.is_some() {
        let normalized_chunk_size = normalize_chunk_size(chunk_size);
        let mut planned = Vec::with_capacity(segments.len().div_ceil(normalized_chunk_size));

        for start in (0..segments.len()).step_by(normalized_chunk_size) {
            let end = (start + normalized_chunk_size).min(segments.len());
            planned.push(PlannedSegmentChunk {
                start,
                end,
                prompt: build_prompt(&segments[start..end]),
            });
        }

        return planned;
    }

    let prompt_char_budget = prompt_char_budget.max(1);
    let mut planned = Vec::new();
    let mut start = 0;
    while start < segments.len() {
        let (len, prompt) = longest_prompt(segments.len() - start, |len| {
            let prompt = build_prompt(&segments[start..start + len]);
            // Legacy mobile planning always emits an oversized singleton.
            (len == 1 || prompt_char_count(&prompt) <= prompt_char_budget).then_some(prompt)
        })
        .expect("a single segment is always accepted");
        let end = start + len;
        planned.push(PlannedSegmentChunk { start, end, prompt });
        start = end;
    }

    planned
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LlmTaskBudget {
    pub prompt_char_budget: usize,
    pub prompt_token_budget: Option<u64>,
    pub max_output_tokens: Option<u64>,
}

pub fn resolve_task_budget(
    model: Option<&LlmModelSummary>,
    legacy_prompt_char_budget: usize,
    desired_output_tokens: u64,
) -> LlmTaskBudget {
    let Some(model) = model else {
        return LlmTaskBudget {
            prompt_char_budget: legacy_prompt_char_budget.max(1),
            prompt_token_budget: None,
            max_output_tokens: None,
        };
    };

    let safe_context = model
        .context_window
        .map(|context_window| context_window.saturating_mul(9) / 10);
    let context_output_cap = safe_context.map(|context| (context / 2).max(1));
    let max_output_tokens = match (model.max_output_tokens, context_output_cap) {
        (Some(model_limit), Some(context_limit)) => Some(
            model_limit
                .min(context_limit)
                .min(desired_output_tokens)
                .max(1),
        ),
        (Some(model_limit), None) => Some(model_limit.min(desired_output_tokens).max(1)),
        (None, Some(context_limit)) => Some(context_limit.min(desired_output_tokens).max(1)),
        (None, None) => None,
    };
    let reserved_output_tokens = max_output_tokens.unwrap_or(desired_output_tokens);
    let model_prompt_budget =
        safe_context.map(|context| context.saturating_sub(reserved_output_tokens).max(1));
    let prompt_char_budget = model_prompt_budget
        .and_then(|value| usize::try_from(value).ok())
        .map(|value| value.min(legacy_prompt_char_budget.max(1)))
        .unwrap_or_else(|| legacy_prompt_char_budget.max(1));

    LlmTaskBudget {
        prompt_char_budget,
        prompt_token_budget: model_prompt_budget,
        max_output_tokens,
    }
}

pub fn estimate_structured_output_tokens(segments: &[super::LlmSegmentInput]) -> u64 {
    segments
        .iter()
        .map(|segment| {
            conservative_token_estimate(&segment.text)
                .saturating_mul(2)
                .saturating_add(conservative_token_estimate(&segment.id))
                .saturating_add(32)
        })
        .sum::<u64>()
        .saturating_add(128)
}

pub fn conservative_token_estimate(text: &str) -> u64 {
    let mut ascii = 0u64;
    let mut non_ascii = 0u64;
    for character in text.chars() {
        if character.is_ascii() {
            ascii += 1;
        } else {
            non_ascii += 1;
        }
    }

    ascii
        .div_ceil(3)
        .saturating_add(non_ascii.saturating_mul(2))
}

/// The prompt builder must be deterministic and nondecreasing in both
/// character and estimated token cost when appending segments.
pub fn plan_segment_chunks_with_budget<BuildPrompt>(
    segments: &[super::LlmSegmentInput],
    chunk_size: Option<usize>,
    budget: LlmTaskBudget,
    mut build_prompt: BuildPrompt,
) -> Result<Vec<super::PlannedSegmentChunk>, super::LlmTaskError>
where
    BuildPrompt: FnMut(&[super::LlmSegmentInput]) -> String,
{
    if segments.is_empty() {
        return Ok(Vec::new());
    }

    let max_items = chunk_size.filter(|value| *value > 0).unwrap_or(usize::MAX);
    let mut chunks = Vec::new();
    let mut start = 0usize;

    while start < segments.len() {
        let max_len = max_items.min(segments.len() - start);
        let accepted = longest_prompt(max_len, |len| {
            let candidate = &segments[start..start + len];
            if budget
                .max_output_tokens
                .is_some_and(|limit| estimate_structured_output_tokens(candidate) > limit)
            {
                return None;
            }
            let prompt = build_prompt(candidate);
            (prompt_char_count(&prompt) <= budget.prompt_char_budget
                && budget
                    .prompt_token_budget
                    .is_none_or(|limit| conservative_token_estimate(&prompt) <= limit))
            .then_some(prompt)
        });
        let Some((len, prompt)) = accepted else {
            return Err(super::LlmTaskError::InvalidRequest {
                reason: format!(
                    "Segment '{}' exceeds the model context or output budget",
                    segments[start].id
                ),
            });
        };
        let end = start + len;
        chunks.push(super::PlannedSegmentChunk { start, end, prompt });
        start = end;
    }

    Ok(chunks)
}
