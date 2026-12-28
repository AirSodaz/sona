use std::collections::HashSet;
use std::time::Duration;

use futures_util::{StreamExt, stream};
use serde::Serialize;

use crate::llm::runtime_service::LlmRuntimeService;
use sona_core::llm::provider_protocol::LlmModelSummary;
use sona_core::llm::requests::{
    LlmConfig, PolishSegmentsRequest, SummarizeTranscriptRequest, TranslateSegmentsRequest,
    validate_polish_segments_request, validate_summarize_transcript_request,
    validate_translate_segments_request,
};
use sona_core::llm::runtime::{
    LlmCapabilityPolicy, LlmCompletionOptions, LlmCompletionRequest, LlmCompletionResponse,
    LlmPromptCachePolicy, LlmResponseFormat, LlmRuntimeError, LlmStreamDelta,
};
use sona_core::llm::tasks::LlmTaskError;
use sona_core::ports::llm::{
    LlmPortError, LlmPortErrorKind, LlmTaskRuntimePort, LlmTranslationRequest,
};

const DEFAULT_TASK_CONCURRENCY: usize = 2;
const MAX_NETWORK_RETRIES: u32 = 2;
const DEFAULT_RETRY_DELAYS_MS: [u64; 2] = [250, 1000];
const MAX_RETRY_AFTER_MS: u64 = 5000;
const DEFAULT_SUMMARY_MAP_OUTPUT_TOKENS: u64 = 2048;
const DEFAULT_SUMMARY_FINAL_OUTPUT_TOKENS: u64 = 4096;
const MAX_SUMMARY_REDUCE_ROUNDS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmTaskSummaryChunkPayload {
    pub task_id: String,
    pub chunk_index: u32,
    pub total_chunks: u32,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum LlmTaskResult {
    Polish(Vec<sona_core::llm::tasks::PolishedSegment>),
    Translate(Vec<sona_core::llm::tasks::TranslatedSegment>),
    Summary(sona_core::llm::tasks::TranscriptSummaryResult),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum LlmTaskEvent {
    Progress(sona_core::llm::tasks::LlmTaskProgressPayload),
    PolishChunk(sona_core::llm::tasks::LlmTaskChunkPayload<sona_core::llm::tasks::PolishedSegment>),
    TranslateChunk(
        sona_core::llm::tasks::LlmTaskChunkPayload<sona_core::llm::tasks::TranslatedSegment>,
    ),
    SummaryChunk(LlmTaskSummaryChunkPayload),
    Text(sona_core::llm::tasks::LlmTaskTextPayload),
    Completed(LlmTaskResult),
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct LlmTaskObserverError {
    pub reason: String,
}

pub trait LlmTaskObserver: Send + Sync {
    fn on_event(&self, event: LlmTaskEvent) -> Result<(), LlmTaskObserverError>;
}

impl LlmTaskObserver for () {
    fn on_event(&self, _event: LlmTaskEvent) -> Result<(), LlmTaskObserverError> {
        Ok(())
    }
}

pub struct LlmTaskService<Runtime> {
    runtime: Runtime,
    max_concurrency: usize,
}

impl<Runtime> LlmTaskService<Runtime>
where
    Runtime: LlmTaskRuntimePort,
{
    pub fn new(runtime: Runtime) -> Self {
        Self {
            runtime,
            max_concurrency: DEFAULT_TASK_CONCURRENCY,
        }
    }

    pub fn with_max_concurrency(runtime: Runtime, max_concurrency: usize) -> Self {
        Self {
            runtime,
            max_concurrency: max_concurrency.max(1),
        }
    }

    fn effective_task_concurrency(&self, config: &LlmConfig) -> usize {
        let is_local = matches!(
            config.provider,
            sona_core::domain::LlmProvider::Builtin(sona_core::domain::BuiltinLlmProvider::Local)
        ) || matches!(
            config.strategy,
            sona_core::llm::tasks::LlmProviderStrategy::Local
                | sona_core::llm::tasks::LlmProviderStrategy::LocalNmt
        );
        if is_local { 1 } else { self.max_concurrency }
    }

    pub async fn polish(
        &self,
        request: PolishSegmentsRequest,
        observer: &dyn LlmTaskObserver,
    ) -> Result<Vec<sona_core::llm::tasks::PolishedSegment>, LlmTaskError> {
        validate_polish_segments_request(&request).map_err(|error| {
            LlmTaskError::InvalidRequest {
                reason: error.reason,
            }
        })?;
        validate_segment_inputs(&request.segments)?;
        if request.segments.is_empty() {
            let result = Vec::new();
            emit(
                observer,
                LlmTaskEvent::Completed(LlmTaskResult::Polish(result.clone())),
            )?;
            return Ok(result);
        }

        let mode = request.mode.unwrap_or_default();
        let model = self.describe_model(&request.config).await;
        let budget = sona_core::llm::tasks::resolve_task_budget(
            model.as_ref(),
            sona_core::llm::tasks::DEFAULT_SEGMENT_PROMPT_CHAR_BUDGET,
            sona_core::llm::tasks::estimate_structured_output_tokens(&request.segments),
        );
        let chunks = sona_core::llm::tasks::plan_segment_chunks_with_budget(
            &request.segments,
            request.chunk_size,
            budget,
            |segments| {
                sona_core::llm::tasks::build_polish_task_input(
                    segments,
                    request.context.as_deref(),
                    mode,
                )
            },
        )?;
        let total_chunks = chunks.len();
        let cache = task_cache_policy(total_chunks);
        let config = request.config.clone();
        let segments = &request.segments;
        let concurrency = self.effective_task_concurrency(&request.config);
        let mut pending = stream::iter(chunks.into_iter().enumerate())
            .map(|(chunk_index, planned)| {
                let chunk = segments[planned.start..planned.end].to_vec();
                let config = config.clone();
                let lookbehind_start = planned.start.saturating_sub(4);
                let lookbehind = segments[lookbehind_start..planned.start].to_vec();
                let prompt = if planned.start == 0 {
                    planned.prompt
                } else {
                    super::rewrite_agent::build_agent_chunk_input(
                        &super::rewrite_agent::RewriteAgentTask::Polish(mode),
                        &chunk,
                        &lookbehind,
                        request.context.as_deref(),
                        None,
                    )
                };
                async move {
                    self.complete_polish_chunk(
                        config,
                        mode,
                        prompt,
                        chunk,
                        chunk_index + 1,
                        cache,
                        budget.max_output_tokens,
                    )
                    .await
                    .map(|items| (chunk_index, items))
                }
            })
            .buffer_unordered(concurrency);

        let mut ordered = vec![None; total_chunks];
        let mut completed = 0usize;
        while let Some(result) = pending.next().await {
            let (chunk_index, items) = result?;
            completed += 1;
            emit(
                observer,
                LlmTaskEvent::PolishChunk(sona_core::llm::tasks::LlmTaskChunkPayload {
                    task_id: request.task_id.clone(),
                    task_type: sona_core::llm::tasks::LlmTaskType::Polish,
                    chunk_index: portable_chunk_counter("chunk index", chunk_index + 1)?,
                    total_chunks: portable_chunk_counter("total chunks", total_chunks)?,
                    items: items.clone(),
                }),
            )?;
            emit_progress(
                observer,
                &request.task_id,
                sona_core::llm::tasks::LlmTaskType::Polish,
                completed,
                total_chunks,
            )?;
            ordered[chunk_index] = Some(items);
        }

        let result = ordered.into_iter().flatten().flatten().collect::<Vec<_>>();
        emit(
            observer,
            LlmTaskEvent::Completed(LlmTaskResult::Polish(result.clone())),
        )?;
        Ok(result)
    }

    pub async fn translate(
        &self,
        request: TranslateSegmentsRequest,
        observer: &dyn LlmTaskObserver,
    ) -> Result<Vec<sona_core::llm::tasks::TranslatedSegment>, LlmTaskError> {
        validate_translate_segments_request(&request).map_err(|error| {
            LlmTaskError::InvalidRequest {
                reason: error.reason,
            }
        })?;
        validate_segment_inputs(&request.segments)?;
        if request.segments.is_empty() {
            let result = Vec::new();
            emit(
                observer,
                LlmTaskEvent::Completed(LlmTaskResult::Translate(result.clone())),
            )?;
            return Ok(result);
        }

        let model = self.describe_model(&request.config).await;
        let budget = sona_core::llm::tasks::resolve_task_budget(
            model.as_ref(),
            sona_core::llm::tasks::DEFAULT_SEGMENT_PROMPT_CHAR_BUDGET,
            sona_core::llm::tasks::estimate_structured_output_tokens(&request.segments),
        );
        let direct_translation = request.config.strategy.is_translation_only();
        let single_segment_direct = matches!(
            request.config.strategy,
            sona_core::llm::tasks::LlmProviderStrategy::GoogleTranslateFree
                | sona_core::llm::tasks::LlmProviderStrategy::Deeplx
                | sona_core::llm::tasks::LlmProviderStrategy::BaiduTranslate
                | sona_core::llm::tasks::LlmProviderStrategy::YoudaoTranslate
                | sona_core::llm::tasks::LlmProviderStrategy::LocalNmt
        );
        let chunks = sona_core::llm::tasks::plan_segment_chunks_with_budget(
            &request.segments,
            if single_segment_direct {
                Some(1)
            } else {
                request.chunk_size
            },
            budget,
            |segments| {
                if direct_translation {
                    segments
                        .iter()
                        .map(|s| s.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                } else {
                    sona_core::llm::tasks::build_translate_task_input_with_context(
                        segments,
                        &request.target_language,
                        request.target_language_name.as_deref(),
                        request.context.as_deref(),
                        request.keywords.as_deref(),
                    )
                }
            },
        )?;
        let total_chunks = chunks.len();
        let cache = task_cache_policy(total_chunks);
        let replacer = request
            .post_process_replacements
            .as_ref()
            .filter(|sets| !sets.is_empty())
            .map(|sets| {
                sona_core::transcription::postprocess::TranscriptPostprocessor::compile(
                    sona_core::transcription::postprocess::TranscriptPostprocessOptions {
                        text_replacement_sets: sets.clone(),
                        drop_final_dot_segments: false,
                    },
                )
            })
            .transpose()
            .map_err(|error| LlmTaskError::InvalidRequest {
                reason: error.to_string(),
            })?;
        let concurrency = self.effective_task_concurrency(&request.config);
        let config = request.config.clone();
        let target_language = request.target_language.clone();
        let target_language_name = request.target_language_name.clone();
        let segments = &request.segments;
        let source_language = request.source_language.clone();
        let mut pending = stream::iter(chunks.into_iter().enumerate())
            .map(|(chunk_index, planned)| {
                let chunk = segments[planned.start..planned.end].to_vec();
                let config = config.clone();
                let target_language = target_language.clone();
                let target_language_name = target_language_name.clone();
                let source_language = source_language.clone();
                let lookbehind_start = planned.start.saturating_sub(4);
                let lookbehind = segments[lookbehind_start..planned.start].to_vec();
                let prompt = if direct_translation {
                    String::new()
                } else if planned.start == 0 {
                    planned.prompt
                } else {
                    super::rewrite_agent::build_agent_chunk_input(
                        &super::rewrite_agent::RewriteAgentTask::Translate {
                            target_language: target_language.clone(),
                            target_language_name: target_language_name.clone(),
                        },
                        &chunk,
                        &lookbehind,
                        request.context.as_deref(),
                        request.keywords.as_deref(),
                    )
                };
                async move {
                    let result = if direct_translation {
                        self.translate_direct_chunk(
                            config,
                            chunk,
                            target_language,
                            chunk_index + 1,
                            source_language,
                        )
                        .await
                    } else {
                        self.complete_translate_chunk(
                            config,
                            prompt,
                            chunk,
                            chunk_index + 1,
                            cache,
                            budget.max_output_tokens,
                            target_language,
                            target_language_name,
                        )
                        .await
                    };
                    result.map(|items| (chunk_index, items))
                }
            })
            .buffer_unordered(concurrency);

        let mut ordered = vec![None; total_chunks];
        let mut completed = 0usize;
        while let Some(result) = pending.next().await {
            let (chunk_index, mut items) = result?;
            for item in &mut items {
                if let Some(postprocessor) = replacer.as_ref() {
                    item.translation = postprocessor.apply_text_replacements(&item.translation);
                }
                item.translation = sona_core::text::format_cjk_typography(&item.translation);
            }
            completed += 1;
            emit(
                observer,
                LlmTaskEvent::TranslateChunk(sona_core::llm::tasks::LlmTaskChunkPayload {
                    task_id: request.task_id.clone(),
                    task_type: sona_core::llm::tasks::LlmTaskType::Translate,
                    chunk_index: portable_chunk_counter("chunk index", chunk_index + 1)?,
                    total_chunks: portable_chunk_counter("total chunks", total_chunks)?,
                    items: items.clone(),
                }),
            )?;
            emit_progress(
                observer,
                &request.task_id,
                sona_core::llm::tasks::LlmTaskType::Translate,
                completed,
                total_chunks,
            )?;
            ordered[chunk_index] = Some(items);
        }

        let result = ordered.into_iter().flatten().flatten().collect::<Vec<_>>();
        emit(
            observer,
            LlmTaskEvent::Completed(LlmTaskResult::Translate(result.clone())),
        )?;
        Ok(result)
    }

    pub async fn summarize(
        &self,
        request: SummarizeTranscriptRequest,
        observer: &dyn LlmTaskObserver,
    ) -> Result<sona_core::llm::tasks::TranscriptSummaryResult, LlmTaskError> {
        validate_summarize_transcript_request(&request).map_err(|error| {
            LlmTaskError::InvalidRequest {
                reason: error.reason,
            }
        })?;
        if request.segments.is_empty() {
            return Err(LlmTaskError::InvalidRequest {
                reason: "Transcript cannot be empty".to_string(),
            });
        }

        let model = self.describe_model(&request.config).await;
        let explicit_budget = request
            .chunk_char_budget
            .filter(|value| *value > 0)
            .unwrap_or(sona_core::llm::tasks::DEFAULT_SUMMARY_CHUNK_CHAR_BUDGET);
        let map_budget = sona_core::llm::tasks::resolve_task_budget(
            model.as_ref(),
            explicit_budget,
            DEFAULT_SUMMARY_MAP_OUTPUT_TOKENS,
        );
        let final_budget = sona_core::llm::tasks::resolve_task_budget(
            model.as_ref(),
            sona_core::llm::tasks::DEFAULT_SEGMENT_CONTEXT_CHAR_BUDGET,
            DEFAULT_SUMMARY_FINAL_OUTPUT_TOKENS,
        );
        let chunk_char_budget = sona_core::llm::tasks::resolve_summary_chunk_char_budget(
            &request.template,
            explicit_budget,
            final_budget,
            request.segments.len(),
        );
        let chunks =
            sona_core::llm::tasks::split_summary_segments(&request.segments, chunk_char_budget);

        if chunks.len() == 1 {
            let prompt =
                sona_core::llm::tasks::build_summary_direct_prompt(&request.template, &chunks[0]);
            if !sona_core::llm::tasks::summary_prompt_fits_budget(
                sona_core::llm::tasks::SUMMARY_FINAL_SYSTEM_PROMPT,
                &prompt,
                final_budget,
            ) {
                return Err(LlmTaskError::InvalidRequest {
                    reason: "Transcript exceeds the model context budget".to_string(),
                });
            }
            let response = self
                .stream_summary(
                    &request,
                    prompt,
                    LlmPromptCachePolicy::Disabled,
                    final_budget.max_output_tokens,
                    observer,
                )
                .await?;
            emit_progress(
                observer,
                &request.task_id,
                sona_core::llm::tasks::LlmTaskType::Summary,
                1,
                1,
            )?;
            let result = sona_core::llm::tasks::TranscriptSummaryResult {
                template_id: request.template.id.clone(),
                content: response.text.trim().to_string(),
                thought: response.thought,
            };
            emit(
                observer,
                LlmTaskEvent::Completed(LlmTaskResult::Summary(result.clone())),
            )?;
            return Ok(result);
        }

        let concurrency = self.effective_task_concurrency(&request.config);
        let map_count = chunks.len();
        let total_chunks = map_count + 1;
        let config = request.config.clone();
        let template = &request.template;
        let mut pending = stream::iter(chunks.into_iter().enumerate())
            .map(|(chunk_index, chunk)| {
                let config = config.clone();
                let prompt = sona_core::llm::tasks::build_summary_chunk_prompt(
                    template,
                    &chunk,
                    chunk_index + 1,
                    map_count,
                );
                async move {
                    self.complete_text(
                        config,
                        sona_core::llm::tasks::SUMMARY_MAP_SYSTEM_PROMPT,
                        prompt,
                        LlmPromptCachePolicy::Automatic,
                        map_budget.max_output_tokens,
                        "summary chunk",
                    )
                    .await
                    .map(|response| (chunk_index, response.text.trim().to_string()))
                }
            })
            .buffer_unordered(concurrency);

        let mut partials = vec![None; map_count];
        let mut completed = 0usize;
        while let Some(result) = pending.next().await {
            let (chunk_index, text) = result?;
            completed += 1;
            emit(
                observer,
                LlmTaskEvent::SummaryChunk(LlmTaskSummaryChunkPayload {
                    task_id: request.task_id.clone(),
                    chunk_index: portable_chunk_counter("chunk index", chunk_index + 1)?,
                    total_chunks: portable_chunk_counter("total chunks", total_chunks)?,
                    text: text.clone(),
                }),
            )?;
            emit_progress(
                observer,
                &request.task_id,
                sona_core::llm::tasks::LlmTaskType::Summary,
                completed,
                total_chunks,
            )?;
            partials[chunk_index] = Some(text);
        }

        let partials = partials.into_iter().flatten().collect::<Vec<_>>();
        let partials = self
            .reduce_summary_partials(&request, partials, final_budget)
            .await?;
        let response = self
            .stream_summary(
                &request,
                sona_core::llm::tasks::build_summary_finalize_prompt(&request.template, &partials),
                LlmPromptCachePolicy::Automatic,
                final_budget.max_output_tokens,
                observer,
            )
            .await?;
        emit_progress(
            observer,
            &request.task_id,
            sona_core::llm::tasks::LlmTaskType::Summary,
            total_chunks,
            total_chunks,
        )?;
        let result = sona_core::llm::tasks::TranscriptSummaryResult {
            template_id: request.template.id.clone(),
            content: response.text.trim().to_string(),
            thought: response.thought,
        };
        emit(
            observer,
            LlmTaskEvent::Completed(LlmTaskResult::Summary(result.clone())),
        )?;
        Ok(result)
    }
    #[allow(clippy::too_many_arguments)]
    async fn complete_polish_chunk(
        &self,
        config: LlmConfig,
        mode: sona_core::llm::tasks::PolishMode,
        input: String,
        expected: Vec<sona_core::llm::tasks::LlmSegmentInput>,
        chunk_number: usize,
        cache: LlmPromptCachePolicy,
        max_output_tokens: Option<u64>,
    ) -> Result<Vec<sona_core::llm::tasks::PolishedSegment>, LlmTaskError> {
        super::rewrite_agent::execute_agent_chunk_with_reflection(
            &super::rewrite_agent::RewriteAgentTask::Polish(mode),
            &config,
            input,
            &expected,
            chunk_number,
            cache,
            max_output_tokens,
            |req| self.complete_with_retry(req),
            parse_polish_response,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn complete_translate_chunk(
        &self,
        config: LlmConfig,
        input: String,
        expected: Vec<sona_core::llm::tasks::LlmSegmentInput>,
        chunk_number: usize,
        cache: LlmPromptCachePolicy,
        max_output_tokens: Option<u64>,
        target_language: String,
        target_language_name: Option<String>,
    ) -> Result<Vec<sona_core::llm::tasks::TranslatedSegment>, LlmTaskError> {
        super::rewrite_agent::execute_agent_chunk_with_reflection(
            &super::rewrite_agent::RewriteAgentTask::Translate {
                target_language,
                target_language_name,
            },
            &config,
            input,
            &expected,
            chunk_number,
            cache,
            max_output_tokens,
            |req| self.complete_with_retry(req),
            parse_translate_response,
        )
        .await
    }

    async fn translate_direct_chunk(
        &self,
        config: LlmConfig,
        expected: Vec<sona_core::llm::tasks::LlmSegmentInput>,
        target_language: String,
        chunk_number: usize,
        source_language: Option<String>,
    ) -> Result<Vec<sona_core::llm::tasks::TranslatedSegment>, LlmTaskError> {
        let texts = expected
            .iter()
            .map(|segment| segment.text.clone())
            .collect();
        let translations = self
            .translate_with_retry(LlmTranslationRequest {
                config,
                texts,
                target_language,
                source_language,
            })
            .await
            .map_err(|source| runtime_error(&format!("translate chunk {chunk_number}"), source))?;
        if translations.len() != expected.len() {
            return Err(LlmTaskError::InvalidResponse {
                reason: sona_core::llm::tasks::chunk_error(
                    sona_core::llm::tasks::LlmTaskType::Translate,
                    chunk_number,
                    format!(
                        "expected {} translations but received {}",
                        expected.len(),
                        translations.len()
                    ),
                ),
            });
        }
        Ok(expected
            .into_iter()
            .zip(translations)
            .map(
                |(segment, translation)| sona_core::llm::tasks::TranslatedSegment {
                    id: segment.id,
                    translation,
                },
            )
            .collect())
    }

    async fn complete_text(
        &self,
        config: LlmConfig,
        system_prompt: &'static str,
        input: String,
        cache: LlmPromptCachePolicy,
        max_output_tokens: Option<u64>,
        stage: &'static str,
    ) -> Result<LlmCompletionResponse, LlmTaskError> {
        self.complete_with_retry(text_request(
            config,
            system_prompt,
            input,
            cache,
            max_output_tokens,
        ))
        .await
        .map_err(|source| runtime_error(stage, source))
    }

    async fn reduce_summary_partials(
        &self,
        request: &SummarizeTranscriptRequest,
        mut partials: Vec<String>,
        budget: sona_core::llm::tasks::LlmTaskBudget,
    ) -> Result<Vec<String>, LlmTaskError> {
        for _ in 0..MAX_SUMMARY_REDUCE_ROUNDS {
            let final_prompt =
                sona_core::llm::tasks::build_summary_finalize_prompt(&request.template, &partials);
            if sona_core::llm::tasks::summary_prompt_fits_budget(
                sona_core::llm::tasks::SUMMARY_FINAL_SYSTEM_PROMPT,
                &final_prompt,
                budget,
            ) {
                return Ok(partials);
            }

            let previous_count = partials.len();
            let previous_chars = partials
                .iter()
                .map(|value| value.chars().count())
                .sum::<usize>();
            let groups = sona_core::llm::tasks::split_summary_partials_for_reduce(
                &request.template,
                &partials,
                budget,
            );
            let groups_count = groups.len();
            let config = request.config.clone();
            let template = &request.template;
            let reduce_tokens = summary_reduce_output_tokens(budget);
            let mut reduce_stream = stream::iter(groups.into_iter().enumerate())
                .map(|(idx, group)| {
                    let config = config.clone();
                    let prompt =
                        sona_core::llm::tasks::build_summary_reduce_prompt(template, &group);
                    async move {
                        if !sona_core::llm::tasks::summary_prompt_fits_budget(
                            sona_core::llm::tasks::SUMMARY_REDUCE_SYSTEM_PROMPT,
                            &prompt,
                            budget,
                        ) {
                            return Err(LlmTaskError::InvalidResponse {
                                reason: "An intermediate summary exceeds the model context budget"
                                    .to_string(),
                            });
                        }
                        let response = self
                            .complete_text(
                                config,
                                sona_core::llm::tasks::SUMMARY_REDUCE_SYSTEM_PROMPT,
                                prompt,
                                LlmPromptCachePolicy::Automatic,
                                reduce_tokens,
                                "summary reduce",
                            )
                            .await?;
                        let text = response.text.trim();
                        if text.is_empty() {
                            return Err(LlmTaskError::InvalidResponse {
                                reason: "Summary reduce returned empty text".to_string(),
                            });
                        }
                        Ok((idx, text.to_string()))
                    }
                })
                .buffer_unordered(self.max_concurrency);

            let mut reduced_ordered = vec![None; groups_count];
            while let Some(res) = reduce_stream.next().await {
                let (idx, text) = res?;
                reduced_ordered[idx] = Some(text);
            }
            let reduced = reduced_ordered.into_iter().flatten().collect::<Vec<_>>();

            let reduced_chars = reduced
                .iter()
                .map(|value| value.chars().count())
                .sum::<usize>();
            if reduced.len() >= previous_count && reduced_chars >= previous_chars {
                return Err(LlmTaskError::InvalidResponse {
                    reason: "Summary reduce did not fit the model context budget".to_string(),
                });
            }
            partials = reduced;
        }

        Err(LlmTaskError::InvalidResponse {
            reason: "Summary reduce exceeded the maximum number of passes".to_string(),
        })
    }

    async fn stream_summary(
        &self,
        request: &SummarizeTranscriptRequest,
        input: String,
        cache: LlmPromptCachePolicy,
        max_output_tokens: Option<u64>,
        observer: &dyn LlmTaskObserver,
    ) -> Result<LlmCompletionResponse, LlmTaskError> {
        self.stream_with_retry(
            text_request(
                request.config.clone(),
                sona_core::llm::tasks::SUMMARY_FINAL_SYSTEM_PROMPT,
                input,
                cache,
                max_output_tokens,
            ),
            &request.task_id,
            observer,
        )
        .await
        .map_err(|source| runtime_error("summary final synthesis", source))
    }

    async fn describe_model(&self, config: &LlmConfig) -> Option<LlmModelSummary> {
        LlmRuntimeService::new(&self.runtime, self.runtime.clone())
            .describe_model(config)
            .await
            .ok()
            .flatten()
    }

    async fn complete_with_retry(
        &self,
        request: LlmCompletionRequest,
    ) -> Result<LlmCompletionResponse, LlmRuntimeError> {
        let provider_handles_retries = request.config.strategy
            == sona_core::llm::tasks::LlmProviderStrategy::GoogleTranslateFree;
        let mut failed_attempts = 0u32;
        loop {
            let result = LlmRuntimeService::new(&self.runtime, self.runtime.clone())
                .complete(request.clone())
                .await;
            match result {
                Ok(mut response) => {
                    response.execution.attempts = failed_attempts + 1;
                    return Ok(response);
                }
                Err(error) => {
                    if provider_handles_retries {
                        return Err(error);
                    }
                    failed_attempts += 1;
                    let Some(delay) = llm_task_retry_delay(&error, failed_attempts) else {
                        return Err(error);
                    };
                    self.runtime.delay(delay).await;
                }
            }
        }
    }

    async fn stream_with_retry(
        &self,
        request: LlmCompletionRequest,
        task_id: &str,
        observer: &dyn LlmTaskObserver,
    ) -> Result<LlmCompletionResponse, LlmRuntimeError> {
        let mut failed_attempts = 0u32;
        loop {
            let mut emitted_any = false;
            let mut emit_delta = |delta: LlmStreamDelta| {
                emitted_any = true;
                let is_thought = delta.is_thought();
                observer
                    .on_event(LlmTaskEvent::Text(
                        sona_core::llm::tasks::LlmTaskTextPayload {
                            task_id: task_id.to_string(),
                            task_type: sona_core::llm::tasks::LlmTaskType::Summary,
                            text: delta.text,
                            delta: delta.delta,
                            reset: false,
                            is_thought,
                        },
                    ))
                    .map_err(|error| LlmPortError::new(LlmPortErrorKind::Protocol, error.reason))
            };
            let result = LlmRuntimeService::new(&self.runtime, self.runtime.clone())
                .stream(request.clone(), &mut emit_delta)
                .await;
            match result {
                Ok(mut response) => {
                    response.execution.attempts = failed_attempts + 1;
                    return Ok(response);
                }
                Err(error) => {
                    failed_attempts += 1;
                    let Some(delay) = llm_task_retry_delay(&error, failed_attempts) else {
                        return Err(error);
                    };
                    if emitted_any {
                        observer
                            .on_event(LlmTaskEvent::Text(
                                sona_core::llm::tasks::LlmTaskTextPayload {
                                    task_id: task_id.to_string(),
                                    task_type: sona_core::llm::tasks::LlmTaskType::Summary,
                                    text: String::new(),
                                    delta: String::new(),
                                    reset: true,
                                    is_thought: false,
                                },
                            ))
                            .map_err(|error| {
                                LlmRuntimeError::from(LlmPortError::new(
                                    LlmPortErrorKind::Protocol,
                                    error.reason,
                                ))
                            })?;
                    }
                    self.runtime.delay(delay).await;
                }
            }
        }
    }

    async fn translate_with_retry(
        &self,
        request: LlmTranslationRequest,
    ) -> Result<Vec<String>, LlmRuntimeError> {
        let provider_handles_retries = request.config.strategy
            == sona_core::llm::tasks::LlmProviderStrategy::GoogleTranslateFree;
        let mut failed_attempts = 0u32;
        loop {
            match self.runtime.translate_batch(request.clone()).await {
                Ok(result) => return Ok(result),
                Err(error) => {
                    let runtime_error = LlmRuntimeError::from(error);
                    if provider_handles_retries {
                        return Err(runtime_error);
                    }
                    failed_attempts += 1;
                    let Some(delay) = llm_task_retry_delay(&runtime_error, failed_attempts) else {
                        return Err(runtime_error);
                    };
                    self.runtime.delay(delay).await;
                }
            }
        }
    }
}

pub fn llm_task_retry_delay(error: &LlmRuntimeError, failed_attempt: u32) -> Option<Duration> {
    if failed_attempt == 0 || failed_attempt > MAX_NETWORK_RETRIES {
        return None;
    }
    let LlmRuntimeError::Adapter {
        kind,
        retry_after_ms,
        ..
    } = error
    else {
        return None;
    };
    if !matches!(
        kind,
        LlmPortErrorKind::RateLimited
            | LlmPortErrorKind::Timeout
            | LlmPortErrorKind::Unavailable
            | LlmPortErrorKind::Network
    ) {
        return None;
    }

    let delay_ms = retry_after_ms
        .map(|value| value.min(MAX_RETRY_AFTER_MS))
        .unwrap_or(DEFAULT_RETRY_DELAYS_MS[(failed_attempt - 1) as usize]);
    Some(Duration::from_millis(delay_ms))
}

fn validate_segment_inputs(
    segments: &[sona_core::llm::tasks::LlmSegmentInput],
) -> Result<(), LlmTaskError> {
    let mut ids = HashSet::with_capacity(segments.len());
    for segment in segments {
        if segment.id.trim().is_empty() {
            return Err(LlmTaskError::InvalidRequest {
                reason: "Segment ID cannot be empty".to_string(),
            });
        }
        if !ids.insert(segment.id.as_str()) {
            return Err(LlmTaskError::InvalidRequest {
                reason: format!("Duplicate segment ID '{}'", segment.id),
            });
        }
    }
    Ok(())
}

fn task_cache_policy(total_chunks: usize) -> LlmPromptCachePolicy {
    if total_chunks > 1 {
        LlmPromptCachePolicy::Automatic
    } else {
        LlmPromptCachePolicy::Disabled
    }
}

fn summary_reduce_output_tokens(budget: sona_core::llm::tasks::LlmTaskBudget) -> Option<u64> {
    let target = budget
        .prompt_token_budget
        .map(|tokens| (tokens / 4).max(1))
        .unwrap_or(1024)
        .min(DEFAULT_SUMMARY_MAP_OUTPUT_TOKENS);
    Some(
        budget
            .max_output_tokens
            .map(|limit| limit.min(target))
            .unwrap_or(target)
            .max(1),
    )
}

fn structured_request(
    config: LlmConfig,
    system_prompt: &'static str,
    input: String,
    response_format: LlmResponseFormat,
    prompt_cache: LlmPromptCachePolicy,
    max_output_tokens: Option<u64>,
) -> LlmCompletionRequest {
    let temperature = config.temperature;
    let reasoning_enabled = config.reasoning_enabled;
    let reasoning_level = config.reasoning_level.clone();
    LlmCompletionRequest {
        config,
        system_prompt: Some(system_prompt.to_string()),
        input,
        options: LlmCompletionOptions {
            temperature,
            max_output_tokens,
            reasoning_enabled,
            reasoning_level,
            response_format,
            prompt_cache,
            capability_policy: LlmCapabilityPolicy::Compatible,
        },
        source: None,
    }
}

fn text_request(
    config: LlmConfig,
    system_prompt: &'static str,
    input: String,
    prompt_cache: LlmPromptCachePolicy,
    max_output_tokens: Option<u64>,
) -> LlmCompletionRequest {
    structured_request(
        config,
        system_prompt,
        input,
        LlmResponseFormat::Text,
        prompt_cache,
        max_output_tokens,
    )
}

fn parse_polish_response(
    response: &LlmCompletionResponse,
    expected: &[sona_core::llm::tasks::LlmSegmentInput],
    chunk_number: usize,
) -> Result<Vec<sona_core::llm::tasks::PolishedSegment>, LlmTaskError> {
    if let Some(value) = response.json.as_ref()
        && let Ok(items) = sona_core::llm::tasks::parse_polish_object(value, expected, chunk_number)
    {
        return Ok(items);
    }
    sona_core::llm::tasks::parse_polish_chunk(&response.text, expected, chunk_number)
}

fn parse_translate_response(
    response: &LlmCompletionResponse,
    expected: &[sona_core::llm::tasks::LlmSegmentInput],
    chunk_number: usize,
) -> Result<Vec<sona_core::llm::tasks::TranslatedSegment>, LlmTaskError> {
    if let Some(value) = response.json.as_ref()
        && let Ok(items) =
            sona_core::llm::tasks::parse_translate_object(value, expected, chunk_number)
    {
        return Ok(items);
    }
    sona_core::llm::tasks::parse_translate_chunk(&response.text, expected, chunk_number)
}

fn runtime_error(stage: &str, source: LlmRuntimeError) -> LlmTaskError {
    LlmTaskError::Runtime {
        stage: stage.to_string(),
        source,
    }
}

fn emit(observer: &dyn LlmTaskObserver, event: LlmTaskEvent) -> Result<(), LlmTaskError> {
    observer
        .on_event(event)
        .map_err(|error| LlmTaskError::Observer {
            reason: error.reason,
        })
}

fn emit_progress(
    observer: &dyn LlmTaskObserver,
    task_id: &str,
    task_type: sona_core::llm::tasks::LlmTaskType,
    completed_chunks: usize,
    total_chunks: usize,
) -> Result<(), LlmTaskError> {
    emit(
        observer,
        LlmTaskEvent::Progress(sona_core::llm::tasks::LlmTaskProgressPayload {
            task_id: task_id.to_string(),
            task_type,
            completed_chunks: portable_chunk_counter("completed chunks", completed_chunks)?,
            total_chunks: portable_chunk_counter("total chunks", total_chunks)?,
        }),
    )
}

fn portable_chunk_counter(label: &str, value: usize) -> Result<u32, LlmTaskError> {
    u32::try_from(value).map_err(|_| LlmTaskError::InvalidRequest {
        reason: format!("LLM task {label} exceeds the portable event range"),
    })
}

#[cfg(test)]
mod tests {
    use super::portable_chunk_counter;
    use sona_core::llm::tasks::LlmTaskError;

    #[test]
    fn portable_chunk_counters_reject_values_above_u32() {
        let Ok(value) = usize::try_from(u64::from(u32::MAX) + 1) else {
            return;
        };

        let error = portable_chunk_counter("total chunks", value).unwrap_err();
        assert!(matches!(error, LlmTaskError::InvalidRequest { .. }));
        assert_eq!(
            error.to_string(),
            "LLM task total chunks exceeds the portable event range"
        );
    }
}
