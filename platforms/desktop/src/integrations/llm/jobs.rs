use std::collections::HashMap;
use std::sync::Arc;

use sona_core::llm::jobs::{
    compute_summary_source_fingerprint, merge_polished_items_into_segments,
    merge_translated_items_into_segments, normalized_job_history_id,
    segment_inputs_from_transcript, summary_inputs_from_transcript,
};
use sona_core::ports::event::EventEmitterPort;

use super::*;
use crate::integrations::asr::TranscriptSegment;
use crate::platform::history_repository::TranscriptSnapshotReason;
use crate::platform::history_repository::llm_helpers;
use crate::services::DesktopServices;

fn emit_transcript_job_update(
    emitter: &dyn EventEmitterPort,
    result: &TranscriptLlmJobResult,
) -> Result<(), String> {
    let payload = serde_json::to_value(result).map_err(|error| error.to_string())?;
    emitter
        .emit(LLM_TRANSCRIPT_JOB_UPDATE_EVENT, payload)
        .map_err(|error| error.to_string())
}

async fn create_transcript_job_snapshot(
    sqlite: &crate::platform::database::DesktopSqliteState,
    history_id: Option<&str>,
    reason: TranscriptSnapshotReason,
    segments: &[TranscriptSegment],
) -> Result<(), String> {
    if let Some(history_id) = history_id {
        let history_id = history_id.to_string();
        let segments = segments.to_vec();
        llm_helpers::run_llm_db_task(sqlite, move |store| {
            let repository = Arc::new(store);
            let mutation_service =
                sona_application::history::HistoryMutationService::new(repository.clone());
            llm_helpers::create_llm_transcript_snapshot_record(
                repository.as_ref(),
                &mutation_service,
                &history_id,
                reason,
                segments,
            )
        })
        .await?;
    }
    Ok(())
}

// Translation consumers patch by ID. Direct providers (including local NMT)
// complete one segment at a time, so serializing the full transcript per event
// would send N squared segments. Final writeback and result remain complete.
fn translation_chunk(
    by_id: &HashMap<&str, &TranscriptSegment>,
    items: &[TranslatedSegment],
) -> Vec<TranscriptSegment> {
    items
        .iter()
        .filter_map(|item| {
            let mut segment = (*by_id.get(item.id.as_str())?).clone();
            segment.translation = Some(item.translation.clone());
            Some(segment)
        })
        .collect()
}

async fn run_segment_rewrite_job(
    services: &DesktopServices,
    request: TranscriptLlmJobRequest,
) -> Result<TranscriptLlmJobResult, String> {
    let history_id = normalized_job_history_id(request.job_history_id.as_deref());
    let reason = match request.task_type {
        LlmTaskType::Translate => TranscriptSnapshotReason::Translate,
        LlmTaskType::Polish => TranscriptSnapshotReason::Polish,
        LlmTaskType::Summary => unreachable!("summary jobs do not rewrite segments"),
    };
    create_transcript_job_snapshot(
        &services.sqlite,
        history_id.as_deref(),
        reason,
        &request.segments,
    )
    .await?;
    let mut result = TranscriptLlmJobResult {
        task_id: request.task_id.clone(),
        task_type: request.task_type,
        job_history_id: history_id,
        segments: None,
        summary: None,
        history_item: None,
    };
    let inputs = segment_inputs_from_transcript(&request.segments);
    if request.task_type == LlmTaskType::Translate {
        let by_id = request
            .segments
            .iter()
            .map(|segment| (segment.id.as_str(), segment))
            .collect();
        let llm_request = TranslateSegmentsRequest {
            task_id: request.task_id,
            config: request.config,
            segments: inputs,
            chunk_size: request.chunk_size,
            target_language: request.target_language.unwrap_or_else(|| "zh".to_string()),
            target_language_name: request.target_language_name,
            source_language: request.source_language,
            context: request.context,
            keywords: request.keywords,
            post_process_replacements: request.post_process_replacements,
        };
        let items =
            commands::translate_transcript_segments_with_observer(services, llm_request, |items| {
                result.segments = Some(translation_chunk(&by_id, items));
                emit_transcript_job_update(services.emitter.as_ref(), &result)
            })
            .await?;
        result.segments = Some(merge_translated_items_into_segments(
            request.segments,
            &items,
        ));
    } else {
        // Polish consumers replace the whole transcript, including earlier chunks.
        let llm_request = PolishSegmentsRequest {
            task_id: request.task_id,
            config: request.config,
            segments: inputs,
            chunk_size: request.chunk_size,
            context: request.context,
            keywords: request.keywords,
            mode: request.mode,
        };
        result.segments = Some(request.segments);
        commands::polish_transcript_segments_with_observer(services, llm_request, |items| {
            let segments = result
                .segments
                .take()
                .expect("polish starts with the original transcript");
            result.segments = Some(merge_polished_items_into_segments(segments, items));
            emit_transcript_job_update(services.emitter.as_ref(), &result)
        })
        .await?;
    }
    if let Some(history_id) = result.job_history_id.clone() {
        let segments = result
            .segments
            .clone()
            .expect("rewrite jobs return segments");
        result.history_item = llm_helpers::run_llm_db_task(&services.sqlite, move |store| {
            let mutation_service =
                sona_application::history::HistoryMutationService::new(Arc::new(store));
            llm_helpers::update_llm_transcript_segments_record(
                &mutation_service,
                &history_id,
                segments,
            )
        })
        .await?;
    }
    emit_transcript_job_update(services.emitter.as_ref(), &result)?;
    Ok(result)
}

async fn run_summary_job(
    services: &DesktopServices,
    request: TranscriptLlmJobRequest,
) -> Result<TranscriptLlmJobResult, String> {
    let history_id = normalized_job_history_id(request.job_history_id.as_deref());
    let template = request
        .template
        .ok_or_else(|| "Summary template is required.".to_string())?;
    let summary_request = SummarizeTranscriptRequest {
        task_id: request.task_id.clone(),
        config: request.config,
        template,
        segments: summary_inputs_from_transcript(&request.segments),
        chunk_char_budget: request.chunk_char_budget,
    };
    let result = commands::summarize_transcript_command(services, summary_request).await?;
    let summary = HistorySummaryPayload {
        active_template_id: result.template_id.clone(),
        record: Some(TranscriptSummaryRecordPayload {
            template_id: result.template_id,
            content: result.content.trim().to_string(),
            thought: result.thought,
            generated_at: crate::platform::time::utc_now_rfc3339_millis(),
            source_fingerprint: compute_summary_source_fingerprint(&request.segments),
        }),
    };

    if let Some(hid) = history_id.clone() {
        let persisted_summary = summary.clone();
        llm_helpers::run_llm_db_task(&services.sqlite, move |store| {
            llm_helpers::save_llm_summary_payload(&store, &hid, persisted_summary)
        })
        .await?;
    }

    let result = TranscriptLlmJobResult {
        task_id: request.task_id,
        task_type: LlmTaskType::Summary,
        job_history_id: history_id,
        segments: None,
        summary: Some(summary),
        history_item: None,
    };
    emit_transcript_job_update(services.emitter.as_ref(), &result)?;
    Ok(result)
}

pub(crate) async fn run_transcript_llm_job_command(
    services: &DesktopServices,
    mut request: TranscriptLlmJobRequest,
) -> Result<TranscriptLlmJobResult, String> {
    request.sanitize_for_task();
    match request.task_type {
        LlmTaskType::Translate | LlmTaskType::Polish => {
            run_segment_rewrite_job(services, request).await
        }
        LlmTaskType::Summary => run_summary_job(services, request).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn translation_fixture(count: usize) -> (Vec<TranscriptSegment>, Vec<TranslatedSegment>) {
        let segments = (0..count)
            .map(|i| {
                serde_json::from_value(serde_json::json!({
                    "id": format!("s{i}"), "text": "Meeting notes", "start": i, "end": i+1,
                    "isFinal": true, "translation": "old", "tokens": ["Meeting", "notes"],
                    "timestamps": [i, i+1],
                    "speaker": {"id":"p1", "label":"Alice", "kind":"identified"}
                }))
                .unwrap()
            })
            .collect();
        let items = (0..count)
            .rev()
            .map(|i| TranslatedSegment {
                id: format!("s{i}"),
                translation: format!("translated {i}"),
            })
            .collect();
        (segments, items)
    }

    #[test]
    fn translation_chunks_patch_only_completed_ids_and_reconstruct_the_final_result() {
        let (segments, items) = translation_fixture(5);
        let by_id = segments.iter().map(|s| (s.id.as_str(), s)).collect();
        let mut patched = segments.clone();
        for chunk in items.chunks(2) {
            let delta = translation_chunk(&by_id, chunk);
            assert_eq!(delta.len(), chunk.len());
            for (segment, item) in delta.into_iter().zip(chunk) {
                assert_eq!(segment.id, item.id);
                let target = patched.iter_mut().find(|s| s.id == segment.id).unwrap();
                *target = segment;
            }
        }
        assert_eq!(
            patched,
            merge_translated_items_into_segments(segments, &items)
        );
    }

    #[test]
    #[ignore = "manual direct translation update serialization, without inference or IPC"]
    fn measure_translation_job_updates() {
        let (segments, items) = translation_fixture(300);
        for full in [true, false] {
            let start = std::time::Instant::now();
            let by_id = segments.iter().map(|s| (s.id.as_str(), s)).collect();
            let mut merged = segments.clone();
            let mut bytes = 0;
            let mut rows = 0;
            for chunk in items.chunks(1) {
                let update = if full {
                    merged = merge_translated_items_into_segments(merged.clone(), chunk);
                    merged.clone()
                } else {
                    translation_chunk(&by_id, chunk)
                };
                rows += update.len();
                let payload = serde_json::to_value(TranscriptLlmJobResult {
                    task_id: "job".into(),
                    task_type: LlmTaskType::Translate,
                    job_history_id: None,
                    segments: Some(update),
                    summary: None,
                    history_item: None,
                })
                .unwrap();
                bytes += serde_json::to_vec(&payload).unwrap().len();
            }
            println!(
                "full={full} rows={rows} bytes={bytes} elapsed={:?}",
                start.elapsed()
            );
            assert_eq!(rows, if full { 90000 } else { 300 });
        }
    }
}
