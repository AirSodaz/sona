use std::sync::Arc;
use tauri::State;

use crate::integrations::asr::{
    AsrPortError, AsrRuntimeMetricsSnapshot, AsrTranscriptionRequest, TauriAsrRuntimeObserver,
    TranscriptSegment,
};
use crate::services::DesktopServices;
use sona_application::live_transcription::{LiveInputTransform, LiveSourceEpoch};
use sona_core::ports::asr::AsrRuntimeObserver;

/// Cancels an in-flight `process_batch_file` call identified by `instance_id`.
///
/// The command is a no-op when no matching task is registered (e.g. the task
/// already finished before the signal arrived).
#[tauri::command]
pub async fn cancel_batch_task(
    services: State<'_, DesktopServices>,
    instance_id: String,
) -> Result<(), String> {
    services.asr.batch_cancel.cancel(&instance_id).await;
    Ok(())
}

/// Synchronizes whether the desktop frontend batch queue currently has active/pending items.
///
/// While `active` is `true`, `immediate` release mode keeps batch ASR models warm across
/// consecutive queued files; once `active` transitions to `false`, unleased idle models
/// are purged immediately if configured.
#[tauri::command]
pub async fn set_batch_queue_active(
    services: State<'_, DesktopServices>,
    active: bool,
) -> Result<(), String> {
    services.local_model_pool.set_batch_queue_active(active);
    if !active && services.local_model_pool.should_purge_on_task_end() {
        services.local_model_pool.purge_idle_on_task_end().await;
    }
    Ok(())
}

pub(crate) fn live_prepare_handoff_key(request: &AsrTranscriptionRequest) -> String {
    match &request.engine_config {
        sona_core::ports::asr::AsrEngineConfig::Local {
            local_engine,
            model_id,
            model_path,
            ..
        } => format!(
            "local:{}:{}:{}",
            local_engine.as_str(),
            model_id.as_deref().unwrap_or(""),
            model_path
        ),
        sona_core::ports::asr::AsrEngineConfig::Online { provider, .. } => {
            format!("online:{}:{}", provider.provider_id, provider.profile_id)
        }
    }
}

#[tauri::command(async)]
pub async fn prepare_live_transcription(
    services: State<'_, DesktopServices>,
    asr_request: AsrTranscriptionRequest,
) -> Result<(), AsrPortError> {
    let handoff_key = live_prepare_handoff_key(&asr_request);
    // Always protect the prepare -> start transition so toggling `keepLiveAsrResident`
    // off mid-prepare cannot self-evict the freshly warmed model before `acquire`.
    let handoff_guard = services
        .local_model_pool
        .begin_live_prepare_handoff_for(handoff_key);
    let result = services.asr.live_coordinator().prepare(&asr_request).await;
    if result.is_ok() {
        handoff_guard.finish_ok(std::time::Duration::from_secs(5));
    }
    result
}

#[tauri::command(async)]
pub async fn create_external_live_source(
    services: State<'_, DesktopServices>,
) -> Result<crate::integrations::asr::ExternalLiveSource, AsrPortError> {
    Ok(services.asr.create_external_source().await)
}

#[tauri::command(async)]
pub async fn start_external_live_transcription(
    services: State<'_, DesktopServices>,
    consumer_id: String,
    source_token: String,
    gain: f32,
    recording_session_id: Option<String>,
    external_translation: Option<bool>,
    asr_request: AsrTranscriptionRequest,
) -> Result<sona_application::live_transcription::LiveTranscriptionSubscription, AsrPortError> {
    let handoff_key = live_prepare_handoff_key(&asr_request);
    let Some((source, source_cursor)) = services.asr.external_source(&source_token).await else {
        services
            .local_model_pool
            .clear_live_prepare_handoff_for(&handoff_key);
        return Err(AsrPortError::invalid_request(
            "External live source token is invalid",
        ));
    };
    let observer = Arc::new(match recording_session_key(recording_session_id) {
        Some(session_id) => TauriAsrRuntimeObserver::for_recording(
            services.emitter.clone(),
            services.asr.metrics_store(),
            session_id,
        ),
        None => {
            TauriAsrRuntimeObserver::new(services.emitter.clone(), services.asr.metrics_store())
        }
    }) as Arc<dyn AsrRuntimeObserver>;
    if services
        .asr
        .live_coordinator()
        .has_consumer(&consumer_id)
        .await
    {
        log::warn!(
            "[ASR] Consumer '{consumer_id}' is already active before external acquire; releasing stale session"
        );
        let _ = services.asr.live_coordinator().release(&consumer_id).await;
    }
    let external_translation = external_translation.unwrap_or(false);
    configure_realtime_translation(&services, external_translation).await;
    let acquire_res = services
        .asr
        .live_coordinator()
        .acquire_with_translation_policy(
            consumer_id,
            source,
            source_cursor,
            LiveInputTransform { gain },
            asr_request,
            observer,
            external_translation,
        )
        .await;
    services
        .local_model_pool
        .clear_live_prepare_handoff_for(&handoff_key);
    if acquire_res.is_err() && !services.asr.live_coordinator().is_active().await {
        services.asr.live_coordinator().set_translation(None);
        if services.local_model_pool.should_purge_on_task_end() {
            services.local_model_pool.purge_idle_on_task_end().await;
        }
        services.translation_pool.unload_all();
    }
    acquire_res
}

#[tauri::command(async)]
pub async fn feed_external_live_source(
    services: State<'_, DesktopServices>,
    source_token: String,
    samples: Vec<u8>,
) -> Result<(), AsrPortError> {
    let samples = sona_core::ports::asr::pcm_i16_le_to_f32_samples(&samples)?;
    let (source, frame) = services
        .asr
        .next_external_frame(&source_token, samples)
        .await
        .ok_or_else(|| AsrPortError::invalid_request("External live source token is invalid"))?;
    services
        .asr
        .live_coordinator()
        .feed_source(&source, frame)
        .await
}

#[tauri::command(async)]
pub async fn retire_external_live_source(
    services: State<'_, DesktopServices>,
    source_token: String,
) -> Result<(), AsrPortError> {
    let source = services
        .asr
        .remove_external_source(&source_token)
        .await
        .ok_or_else(|| AsrPortError::invalid_request("External live source token is invalid"))?;
    services.asr.live_coordinator().retire_source(&source).await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command(async)]
pub async fn start_native_live_transcription(
    app: tauri::AppHandle,
    services: State<'_, DesktopServices>,
    consumer_id: String,
    source_kind: String,
    device_name: Option<String>,
    output_path: Option<String>,
    gain: f32,
    recording_session_id: Option<String>,
    external_translation: Option<bool>,
    asr_request: AsrTranscriptionRequest,
) -> Result<LiveNativeTranscriptionStart, AsrPortError> {
    let _op_guard = services.recording_session.lock_operation().await;
    let audio_arc = services.audio.clone();
    let asr_arc = services.asr.clone();
    let emitter = services.emitter.clone();
    let app_data_dir = services.active_data_dir();
    let capture_source_kind = source_kind.clone();
    let capture_consumer_id = consumer_id.clone();
    let handoff_key = live_prepare_handoff_key(&asr_request);
    let external_translation = external_translation.unwrap_or(false);
    configure_realtime_translation(&services, external_translation).await;
    let lease = match crate::integrations::audio::start_native_live_capture(
        audio_arc,
        asr_arc,
        emitter,
        app_data_dir,
        &capture_source_kind,
        device_name,
        capture_consumer_id,
        output_path,
    )
    .await
    {
        Ok(lease) => lease,
        Err(err) => {
            services
                .local_model_pool
                .clear_live_prepare_handoff_for(&handoff_key);
            if !services.asr.live_coordinator().is_active().await {
                services.asr.live_coordinator().set_translation(None);
                if services.local_model_pool.should_purge_on_task_end() {
                    services.local_model_pool.purge_idle_on_task_end().await;
                }
            }
            return Err(AsrPortError::runtime(err));
        }
    };
    let segments_arc = Arc::new(std::sync::Mutex::new(Vec::new()));
    let observer_inner = match recording_session_key(recording_session_id) {
        Some(session_id) => TauriAsrRuntimeObserver::for_recording(
            services.emitter.clone(),
            services.asr.metrics_store(),
            session_id,
        ),
        None => {
            TauriAsrRuntimeObserver::new(services.emitter.clone(), services.asr.metrics_store())
        }
    };
    let observer = Arc::new(
        crate::platform::agent_control::AgentAsrRuntimeObserver::new(
            observer_inner,
            segments_arc.clone(),
        ),
    ) as Arc<dyn AsrRuntimeObserver>;
    if services
        .asr
        .live_coordinator()
        .has_consumer(&consumer_id)
        .await
    {
        log::warn!(
            "[ASR] Consumer '{consumer_id}' is already active before native acquire; releasing stale session"
        );
        let _ = services.asr.live_coordinator().release(&consumer_id).await;
    }
    let asr_request_for_session = asr_request.clone();

    let acquire_res = services
        .asr
        .live_coordinator()
        .acquire_with_translation_policy(
            consumer_id.clone(),
            LiveSourceEpoch::new(lease.source_id.clone(), lease.source_generation),
            lease.source_cursor,
            LiveInputTransform { gain },
            asr_request,
            observer,
            external_translation,
        )
        .await;
    services
        .local_model_pool
        .clear_live_prepare_handoff_for(&handoff_key);
    match acquire_res {
        Ok(subscription) => {
            crate::app::tray::set_recording_active(&app, true);
            {
                let mut guard = services.recording_session.lock().await;
                if guard.is_none() {
                    *guard = Some(crate::platform::agent_control::ActiveRecordingSession {
                        history_id: format!("ui-record-{}", uuid::Uuid::new_v4()),
                        consumer_id: consumer_id.clone(),
                        source_kind: source_kind.clone(),
                        is_paused: false,
                        paused_at_instant: None,
                        accumulated_pause_duration: std::time::Duration::ZERO,
                        asr_request: Some(asr_request_for_session),
                        gain,
                        started_at_epoch: std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or(0),
                        started_at_instant: std::time::Instant::now(),
                        segments: segments_arc,
                        has_coordinator_consumer: true,
                        coordinator_released: false,
                        audio_stopped: false,
                        frozen_duration_seconds: None,
                        _sleep_guard: None,
                        is_ui_session: true,
                        saved_wav_path: None,
                    });
                }
            }
            Ok(LiveNativeTranscriptionStart {
                lease,
                subscription,
            })
        }
        Err(error) => {
            if !services.asr.live_coordinator().is_active().await {
                services.asr.live_coordinator().set_translation(None);
                if services.local_model_pool.should_purge_on_task_end() {
                    services.local_model_pool.purge_idle_on_task_end().await;
                }
            }
            let _ = crate::integrations::audio::stop_native_live_capture(
                &services.audio,
                &source_kind,
                consumer_id.clone(),
            )
            .await;
            if services
                .asr
                .live_coordinator()
                .has_consumer(&consumer_id)
                .await
            {
                let _ = services.asr.live_coordinator().release(&consumer_id).await;
            }
            if !services.audio.has_active_captures() {
                crate::app::tray::set_recording_active(&app, false);
            }
            Err(error)
        }
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveNativeTranscriptionStart {
    pub lease: crate::integrations::audio::LiveCaptureLease,
    pub subscription: sona_application::live_transcription::LiveTranscriptionSubscription,
}

/// Empty ids would address an event channel no listener can subscribe to.
fn recording_session_key(session_id: Option<String>) -> Option<String> {
    session_id.filter(|id| !id.trim().is_empty())
}

/// Stop-time drain observer for a recording session.
///
/// Mirrors the live recording observer chain (event channel + agent-control segment
/// buffer) so translations delivered after the stop invoke still reach the session
/// snapshot that agent-control persists.
async fn recording_drain_observer(
    services: &DesktopServices,
    consumer_id: &str,
    session_id: &str,
) -> Arc<dyn AsrRuntimeObserver> {
    let inner = TauriAsrRuntimeObserver::for_recording(
        services.emitter.clone(),
        services.asr.metrics_store(),
        session_id.to_string(),
    );
    let segments = {
        let guard = services.recording_session.lock().await;
        guard
            .as_ref()
            .filter(|active| active.consumer_id == consumer_id)
            .map(|active| Arc::clone(&active.segments))
    };
    match segments {
        Some(segments) => {
            Arc::new(crate::platform::agent_control::AgentAsrRuntimeObserver::new(inner, segments))
                as Arc<dyn AsrRuntimeObserver>
        }
        None => Arc::new(inner) as Arc<dyn AsrRuntimeObserver>,
    }
}

async fn release_live_consumer(
    services: &DesktopServices,
    consumer_id: &str,
    recording_session_id: Option<String>,
) -> Result<(), AsrPortError> {
    let session_id = recording_session_key(recording_session_id);
    let observer = match &session_id {
        Some(session_id) => Some(recording_drain_observer(services, consumer_id, session_id).await),
        None => None,
    };
    if !services
        .asr
        .live_coordinator()
        .has_consumer(consumer_id)
        .await
    {
        if let Some(observer) = observer {
            observer.on_transcript_update(&sona_core::ports::asr::AsrTranscriptUpdateEvent {
                instance_id: consumer_id.to_string(),
                stage: "background_complete".to_string(),
                update: sona_core::transcription::transcript::TranscriptUpdate {
                    remove_ids: Vec::new(),
                    upsert_segments: Vec::new(),
                },
            });
        }
        return Ok(());
    }
    if let Some(observer) = observer {
        services
            .asr
            .live_coordinator()
            .release_with_background_translations(consumer_id, observer)
            .await
    } else {
        services.asr.live_coordinator().release(consumer_id).await
    }
}

#[tauri::command(async)]
pub async fn stop_live_transcription(
    app: tauri::AppHandle,
    services: State<'_, DesktopServices>,
    consumer_id: String,
    recording_session_id: Option<String>,
) -> Result<(), AsrPortError> {
    let res = release_live_consumer(&services, &consumer_id, recording_session_id).await;
    {
        let mut guard = services.recording_session.lock().await;
        if let Some(session) = guard.as_ref()
            && session.consumer_id == consumer_id
        {
            *guard = None;
            services.recording_session.notify_cleared();
        }
    }
    if !services.asr.live_coordinator().is_active().await {
        services.asr.live_coordinator().set_translation(None);
        if services.local_model_pool.should_purge_on_task_end() {
            services.local_model_pool.purge_idle_on_task_end().await;
        }
    }
    if !services.audio.has_active_captures() {
        crate::app::tray::set_recording_active(&app, false);
    }
    res
}

#[tauri::command(async)]
pub async fn pause_native_live_transcription(
    services: State<'_, DesktopServices>,
    consumer_id: String,
    source_kind: String,
) -> Result<(), AsrPortError> {
    let pause_result = crate::integrations::audio::set_native_live_capture_paused(
        &services.audio,
        &source_kind,
        &consumer_id,
        true,
    );
    let release_result = if services
        .asr
        .live_coordinator()
        .has_consumer(&consumer_id)
        .await
    {
        services.asr.live_coordinator().release(&consumer_id).await
    } else {
        Ok(())
    };
    let res = if let Err(error) = release_result {
        if pause_result.is_ok() {
            let _ = crate::integrations::audio::set_native_live_capture_paused(
                &services.audio,
                &source_kind,
                &consumer_id,
                false,
            );
        }
        Err(error)
    } else {
        match pause_result {
            Ok(_) | Err(crate::integrations::audio::AudioCaptureError::InstanceNotActive(_)) => {
                Ok(())
            }
            Err(err) => Err(AsrPortError::runtime(err.to_string())),
        }
    };
    if res.is_ok() {
        let mut is_paused_recording = false;
        {
            let mut guard = services.recording_session.lock().await;
            if let Some(session) = guard.as_mut()
                && session.consumer_id == consumer_id
            {
                is_paused_recording = true;
                if !session.is_paused {
                    session.is_paused = true;
                    session.paused_at_instant = Some(std::time::Instant::now());
                    session.coordinator_released = true;
                }
            }
        }
        // Voice Typing ends sessions via `softStop()` -> `pause_native_live_transcription`
        // without creating a `recording_session`. When no recording session is merely paused
        // and no other live consumer remains active, apply immediate purge while preserving
        // any unrelated in-flight/grace live prepare handoff.
        if !is_paused_recording && !services.asr.live_coordinator().is_active().await {
            services.asr.live_coordinator().set_translation(None);
            if services.local_model_pool.should_purge_on_task_end() {
                services.local_model_pool.purge_idle_on_task_end().await;
            }
        }
    }

    res
}
#[allow(clippy::too_many_arguments)]
#[tauri::command(async)]
pub async fn resume_native_live_transcription(
    services: State<'_, DesktopServices>,
    consumer_id: String,
    source_kind: String,
    gain: f32,
    recording_session_id: Option<String>,
    external_translation: Option<bool>,
    asr_request: AsrTranscriptionRequest,
) -> Result<LiveNativeTranscriptionStart, AsrPortError> {
    let handoff_key = live_prepare_handoff_key(&asr_request);
    let external_translation = external_translation.unwrap_or(false);
    // Configure before resuming native capture so any async lease cleanup never stalls
    // already-flowing audio frames.
    configure_realtime_translation(&services, external_translation).await;
    let lease = match crate::integrations::audio::set_native_live_capture_paused(
        &services.audio,
        &source_kind,
        &consumer_id,
        false,
    ) {
        Ok(lease) => lease,
        Err(err) => {
            services
                .local_model_pool
                .clear_live_prepare_handoff_for(&handoff_key);
            if !services.asr.live_coordinator().is_active().await {
                services.asr.live_coordinator().set_translation(None);
                if services.local_model_pool.should_purge_on_task_end() {
                    services.local_model_pool.purge_idle_on_task_end().await;
                }
            }
            return Err(AsrPortError::runtime(err.to_string()));
        }
    };
    let observer = Arc::new(match recording_session_key(recording_session_id) {
        Some(session_id) => TauriAsrRuntimeObserver::for_recording(
            services.emitter.clone(),
            services.asr.metrics_store(),
            session_id,
        ),
        None => {
            TauriAsrRuntimeObserver::new(services.emitter.clone(), services.asr.metrics_store())
        }
    }) as Arc<dyn AsrRuntimeObserver>;
    let acquire_res = services
        .asr
        .live_coordinator()
        .acquire_with_translation_policy(
            consumer_id.clone(),
            LiveSourceEpoch::new(lease.source_id.clone(), lease.source_generation),
            lease.source_cursor,
            LiveInputTransform { gain },
            asr_request,
            observer,
            external_translation,
        )
        .await;
    services
        .local_model_pool
        .clear_live_prepare_handoff_for(&handoff_key);
    match acquire_res {
        Ok(subscription) => {
            {
                let mut guard = services.recording_session.lock().await;
                if let Some(session) = guard.as_mut()
                    && session.consumer_id == consumer_id
                    && session.is_paused
                {
                    if let Some(paused_at) = session.paused_at_instant.take() {
                        session.accumulated_pause_duration += paused_at.elapsed();
                    }
                    session.is_paused = false;
                    session.coordinator_released = false;
                }
            }
            Ok(LiveNativeTranscriptionStart {
                lease,
                subscription,
            })
        }
        Err(error) => {
            if !services.asr.live_coordinator().is_active().await {
                services.asr.live_coordinator().set_translation(None);
                if services.local_model_pool.should_purge_on_task_end() {
                    services.local_model_pool.purge_idle_on_task_end().await;
                }
            }
            let _ = crate::integrations::audio::set_native_live_capture_paused(
                &services.audio,
                &source_kind,
                &consumer_id,
                true,
            );
            Err(error)
        }
    }
}

#[tauri::command(async)]
pub async fn stop_native_live_transcription(
    app: tauri::AppHandle,
    services: State<'_, DesktopServices>,
    consumer_id: String,
    source_kind: String,
    recording_session_id: Option<String>,
) -> Result<String, AsrPortError> {
    let capture_result = match crate::integrations::audio::stop_native_live_capture(
        &services.audio,
        &source_kind,
        consumer_id.clone(),
    )
    .await
    {
        Ok(path) => Ok(path),
        Err(err) => {
            if let Some(path) = services
                .recording_session
                .take_cached_saved_wav_path(&consumer_id)
                .await
            {
                Ok(path)
            } else {
                let cached_path = {
                    let guard = services.recording_session.lock().await;
                    guard
                        .as_ref()
                        .filter(|s| s.consumer_id == consumer_id)
                        .and_then(|s| s.saved_wav_path.clone())
                };
                if let Some(path) = cached_path {
                    Ok(path)
                } else if err.contains("is not active") {
                    log::warn!(
                        "[ASR] Stop native live capture for '{consumer_id}' found instance already inactive: {err}"
                    );
                    Ok(String::new())
                } else {
                    Err(AsrPortError::runtime(err))
                }
            }
        }
    };
    let release_result = release_live_consumer(&services, &consumer_id, recording_session_id).await;
    {
        let mut guard = services.recording_session.lock().await;
        if let Some(session) = guard.as_ref()
            && session.consumer_id == consumer_id
        {
            *guard = None;
            services.recording_session.notify_cleared();
        }
    }
    if !services.asr.live_coordinator().is_active().await {
        services.asr.live_coordinator().set_translation(None);
        if services.local_model_pool.should_purge_on_task_end() {
            services.local_model_pool.purge_idle_on_task_end().await;
        }
    }
    if !services.audio.has_active_captures() {
        crate::app::tray::set_recording_active(&app, false);
    }
    release_result.and(capture_result)
}

#[tauri::command(async)]
pub async fn get_live_transcription_metrics(
    services: State<'_, DesktopServices>,
) -> Result<sona_application::live_transcription::LiveTranscriptionMetrics, AsrPortError> {
    Ok(services.asr.live_coordinator().metrics().await)
}

#[tauri::command]
pub async fn process_batch_file(
    services: State<'_, DesktopServices>,
    file_path: String,
    save_to_path: Option<String>,
    speaker_processing: Option<sona_core::transcription::speaker::SpeakerProcessingConfig>,
    asr_request: AsrTranscriptionRequest,
    instance_id: Option<String>,
) -> Result<Vec<TranscriptSegment>, AsrPortError> {
    let result = crate::integrations::asr::process_batch_file(
        services.emitter.clone(),
        &services.asr,
        file_path.into(),
        save_to_path.map(Into::into),
        asr_request,
        speaker_processing,
        instance_id,
    )
    .await;
    if services.local_model_pool.should_purge_on_task_end() {
        services.local_model_pool.purge_idle_on_task_end().await;
    }
    result
}

#[tauri::command]
pub async fn get_asr_runtime_metrics(
    services: State<'_, DesktopServices>,
) -> Result<AsrRuntimeMetricsSnapshot, String> {
    let metrics = services.asr.metrics_snapshot().await;
    sona_ts_bind::validate_asr_runtime_metrics_for_typescript(&metrics)
        .map_err(|error| error.to_string())?;
    Ok(metrics)
}

#[tauri::command]
pub async fn test_online_asr_provider(
    provider_id: String,
    config: serde_json::Value,
) -> Result<u64, AsrPortError> {
    sona_online_asr::test_online_asr_provider(&provider_id, &config).await
}

enum ResolvedTranslationTarget {
    Online(Box<sona_core::llm::requests::LlmConfig>),
    LocalLlama(String),
    LocalOnnx,
}

fn resolve_effective_translation(services: &DesktopServices) -> ResolvedTranslationTarget {
    let llm_settings = services.config.get_setting("llmSettings").ok().flatten();

    let translation_model_id = llm_settings
        .as_ref()
        .and_then(|s| s.get("selections"))
        .and_then(|sel| sel.get("translationModelId"))
        .and_then(|v| v.as_str())
        .map(String::from);

    let model_entry = translation_model_id.as_deref().and_then(|mid| {
        llm_settings
            .as_ref()
            .and_then(|s| s.get("models"))
            .and_then(|m| m.get(mid))
    });

    let provider_str = model_entry
        .and_then(|e| e.get("provider"))
        .and_then(|p| p.as_str());

    match provider_str {
        Some("local") => {
            let model_name = model_entry
                .and_then(|e| e.get("model"))
                .and_then(|m| m.as_str())
                .unwrap_or("");
            let lower = model_name.to_lowercase();
            if lower.starts_with("opus-mt-") || lower == "auto" || lower.contains("nmt") {
                ResolvedTranslationTarget::LocalOnnx
            } else {
                ResolvedTranslationTarget::LocalLlama(model_name.to_string())
            }
        }
        Some(prov_str) => {
            let provider_settings = llm_settings
                .as_ref()
                .and_then(|s| s.get("providers"))
                .and_then(|p| p.get(prov_str));
            let api_host = provider_settings
                .and_then(|s| s.get("apiHost"))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let api_key = model_entry
                .and_then(|e| e.get("apiKey"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    translation_model_id
                        .as_deref()
                        .and_then(|mid| {
                            services
                                .credentials
                                .get_fields_sync(sona_core::sync::CredentialCategory::LlmModel, mid)
                                .ok()
                                .flatten()
                        })
                        .and_then(|fields| {
                            fields
                                .get("apiKey")
                                .or_else(|| fields.get("api_key"))
                                .cloned()
                        })
                        .filter(|s| !s.trim().is_empty())
                })
                .or_else(|| {
                    provider_settings
                        .and_then(|s| s.get("apiKey"))
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                })
                .or_else(|| {
                    services
                        .credentials
                        .get_fields_sync(sona_core::sync::CredentialCategory::LlmProvider, prov_str)
                        .ok()
                        .flatten()
                        .and_then(|fields| {
                            fields
                                .get("apiKey")
                                .or_else(|| fields.get("api_key"))
                                .cloned()
                        })
                        .filter(|s| !s.trim().is_empty())
                })
                .unwrap_or_default();
            let model_str = model_entry
                .and_then(|e| e.get("model"))
                .and_then(|m| m.as_str())
                .unwrap_or_default();

            let provider = serde_json::from_value::<sona_core::domain::LlmProvider>(
                serde_json::Value::String(prov_str.to_string()),
            )
            .unwrap_or(sona_core::domain::LlmProvider::Builtin(
                sona_core::domain::BuiltinLlmProvider::GoogleTranslateFree,
            ));

            let custom_strategy = llm_settings
                .as_ref()
                .and_then(|s| s.get("customProviders"))
                .and_then(|cp| cp.get(prov_str))
                .and_then(|entry| entry.get("strategy"))
                .and_then(|strat| strat.as_str())
                .and_then(|strat_str| {
                    serde_json::from_value::<sona_core::llm::tasks::LlmProviderStrategy>(
                        serde_json::Value::String(strat_str.to_string()),
                    )
                    .ok()
                });

            let strategy = custom_strategy.unwrap_or_else(|| {
                sona_core::llm::tasks::LlmProviderStrategy::from_provider(&provider)
            });

            let base_url = if api_host.trim().is_empty()
                && let sona_core::domain::LlmProvider::Builtin(builtin) = &provider
            {
                builtin.default_api_host().to_string()
            } else {
                api_host.to_string()
            };

            let timeout = services
                .config
                .get_setting("llmRequestTimeoutSeconds")
                .ok()
                .flatten()
                .and_then(|v| v.as_u64())
                .or(Some(10));

            let api_path = provider_settings
                .and_then(|s| s.get("apiPath"))
                .and_then(|v| v.as_str())
                .map(String::from);
            let api_version = provider_settings
                .and_then(|s| s.get("apiVersion"))
                .and_then(|v| v.as_str())
                .map(String::from);
            let app_id = provider_settings
                .and_then(|s| s.get("appId"))
                .and_then(|v| v.as_str())
                .map(String::from);
            let api_region = provider_settings
                .and_then(|s| s.get("apiRegion"))
                .and_then(|v| v.as_str())
                .map(String::from);
            let temperature = llm_settings
                .as_ref()
                .and_then(|s| s.get("selections"))
                .and_then(|sel| sel.get("translationTemperature"))
                .and_then(|v| v.as_f64())
                .map(|v| v as f32);

            let cfg = sona_core::llm::requests::LlmConfig {
                strategy,
                provider,
                base_url,
                api_key: api_key.to_string(),
                model: model_str.to_string(),
                api_path,
                api_version,
                app_id,
                api_region,
                temperature,
                reasoning_enabled: None,
                reasoning_level: None,
                timeout_seconds: timeout,
            };
            ResolvedTranslationTarget::Online(Box::new(cfg))
        }
        None => {
            let engine_str = services
                .config
                .get_setting("realtimeTranslationEngine")
                .ok()
                .flatten()
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_else(|| "onnx".to_string());

            match engine_str.to_ascii_lowercase().as_str() {
                "llama-cpp" | "llama_cpp" | "llamacpp" => {
                    let model_id = services
                        .config
                        .get_setting("realtimeTranslationModelId")
                        .ok()
                        .flatten()
                        .and_then(|v| v.as_str().map(String::from))
                        .unwrap_or_default();
                    ResolvedTranslationTarget::LocalLlama(model_id)
                }
                "online" => {
                    let cfg = sona_core::llm::requests::LlmConfig {
                        provider: sona_core::domain::LlmProvider::Builtin(
                            sona_core::domain::BuiltinLlmProvider::GoogleTranslateFree,
                        ),
                        strategy: sona_core::llm::tasks::LlmProviderStrategy::GoogleTranslateFree,
                        ..Default::default()
                    };
                    ResolvedTranslationTarget::Online(Box::new(cfg))
                }
                _ => ResolvedTranslationTarget::LocalOnnx,
            }
        }
    }
}

pub(crate) fn build_live_translation_coordinator(
    services: &DesktopServices,
    source_lang: Option<String>,
    target_lang: Option<String>,
) -> Result<Arc<sona_application::live_transcription::StreamingTranslationCoordinator>, String> {
    let src = source_lang
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            services
                .config
                .get_setting("realtimeTranslationSourceLanguage")
                .ok()
                .flatten()
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_else(|| "auto".to_string())
        });
    let tgt = target_lang
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            services
                .config
                .get_setting("realtimeTranslationTargetLanguage")
                .ok()
                .flatten()
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_else(|| "zh".to_string())
        });

    let norm_src = sona_application::live_transcription::normalize_language_code(&src);
    let norm_tgt = sona_application::live_transcription::normalize_language_code(&tgt);
    if !src.eq_ignore_ascii_case("auto") && norm_src.eq_ignore_ascii_case(norm_tgt) {
        return Err("Source and target languages cannot be identical".to_string());
    }

    let resolved = resolve_effective_translation(services);
    let models_dir = services.active_models_dir();

    let (engine, debounce_ms) = match resolved {
        ResolvedTranslationTarget::Online(cfg) => {
            let engine =
                crate::integrations::translation::TranslationEngineFactory::create_online_engine(
                    services, *cfg,
                );
            (engine, 500)
        }
        ResolvedTranslationTarget::LocalLlama(model_name) => {
            let engine = crate::integrations::translation::TranslationEngineFactory::create_engine(
                services,
                sona_core::ports::translation::TranslationEngineKind::LlamaCpp,
                Some(&model_name),
                &src,
                &tgt,
                &models_dir,
            )
            .map_err(|e| format!("Failed to create local Llama translation engine: {e}"))?;
            (engine, 1000)
        }
        ResolvedTranslationTarget::LocalOnnx => {
            let resolved_engine_src = if src.trim().is_empty() || src.eq_ignore_ascii_case("auto") {
                if norm_tgt.eq_ignore_ascii_case("zh") {
                    "en".to_string()
                } else {
                    "zh".to_string()
                }
            } else {
                src.clone()
            };
            let engine = crate::integrations::translation::TranslationEngineFactory::create_engine(
                services,
                sona_core::ports::translation::TranslationEngineKind::OnnxNmt,
                None,
                &resolved_engine_src,
                &tgt,
                &models_dir,
            )
            .map_err(|e| format!("Failed to create local ONNX translation engine: {e}"))?;
            (engine, 300)
        }
    };

    Ok(Arc::new(
        sona_application::live_transcription::StreamingTranslationCoordinator::new(
            engine, src, tgt,
        )
        .with_debounce(debounce_ms, 3),
    ))
}

async fn configure_realtime_translation(services: &DesktopServices, external_translation: bool) {
    if let Ok(Some(mode_val)) = services.config.get_setting("localModelReleaseMode")
        && let Some(mode_str) = mode_val.as_str()
    {
        services.local_model_pool.set_release_mode(mode_str.into());
    }
    let game_enabled = services
        .config
        .get_setting("gameModeEnabled")
        .ok()
        .flatten()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let game_procs = services
        .config
        .get_setting("gameModeProcessList")
        .ok()
        .flatten()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default();
    services
        .local_model_pool
        .set_game_mode(game_enabled, &game_procs);
    let keep_live_resident = services
        .config
        .get_setting("keepLiveAsrResident")
        .ok()
        .flatten()
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    crate::commands::config::sync_live_asr_residency_without_purge(services, keep_live_resident)
        .await;

    // Keep shared pool settings current without replacing another subscriber's translator.
    if external_translation {
        return;
    }
    let realtime_translation_enabled = services
        .config
        .get_setting("realtimeTranslationEnabled")
        .ok()
        .flatten()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    if realtime_translation_enabled {
        services.local_model_pool.mark_all_switched_out();
        match build_live_translation_coordinator(services, None, None) {
            Ok(coordinator) => {
                services
                    .asr
                    .live_coordinator()
                    .set_translation(Some(coordinator));
            }
            Err(e) => {
                log::warn!("[ASR] Realtime translation could not be configured: {e}");
                services.asr.live_coordinator().set_translation(None);
                let _ = services.emitter.emit(
                    "realtime-translation-error",
                    serde_json::json!({
                        "error": e,
                    }),
                );
            }
        }
    } else {
        services.asr.live_coordinator().set_translation(None);
    }
}

#[tauri::command(async)]
pub async fn toggle_live_translation(
    services: State<'_, DesktopServices>,
    enabled: bool,
    source_lang: Option<String>,
    target_lang: Option<String>,
    catchup_segments: Option<Vec<sona_core::transcription::transcript::TranscriptSegment>>,
) -> Result<(), String> {
    if !enabled {
        services.asr.live_coordinator().set_translation(None);
        if services.local_model_pool.should_purge_on_task_end() {
            services.local_model_pool.purge_idle_on_task_end().await;
        }
        return Ok(());
    }

    services.local_model_pool.mark_all_switched_out();
    let coordinator = build_live_translation_coordinator(&services, source_lang, target_lang)?;

    services
        .asr
        .live_coordinator()
        .set_translation(Some(Arc::clone(&coordinator)));

    if let Some(segments) = catchup_segments.filter(|s| !s.is_empty()) {
        let active_consumer = {
            let guard = services.recording_session.lock().await;
            guard.as_ref().map(|s| s.consumer_id.clone())
        };
        services
            .asr
            .live_coordinator()
            .enqueue_translation_catchup(active_consumer.as_deref(), coordinator, segments)
            .await;
    }

    Ok(())
}

#[cfg(test)]
mod tests {

    #[tokio::test(flavor = "current_thread")]
    async fn native_capture_start_does_not_starve_async_writer_acknowledgement() {
        let (recorder_tx, mut recorder_rx) = tokio::sync::mpsc::channel(1);
        let writer = tokio::spawn(async move {
            tokio::task::yield_now().await;
            if let Some(crate::integrations::audio::RecorderCommand::Start { completed, .. }) =
                recorder_rx.recv().await
            {
                let _ = completed.send(Ok(()));
            }
        });

        let res = crate::integrations::audio::recorder::queue_recording_start(
            Some(&recorder_tx),
            true,
            "Microphone",
            "test-consumer",
            Some("test_non_starve.wav".to_string()),
            || Ok("test.wav".to_string()),
        )
        .await;

        writer.await.unwrap();
        assert!(res.is_ok());
    }

    #[test]
    fn audio_capture_error_instance_not_active_matches_for_idempotent_pause() {
        let audio_state = crate::integrations::audio::AudioState::new();
        let result = crate::integrations::audio::set_native_live_capture_paused(
            &audio_state,
            "system",
            "unknown-consumer",
            true,
        );
        assert!(matches!(
            &result,
            Err(crate::integrations::audio::AudioCaptureError::InstanceNotActive(id)) if id == "unknown-consumer"
        ));
        let handled = match result {
            Ok(_) | Err(crate::integrations::audio::AudioCaptureError::InstanceNotActive(_)) => {
                Ok(())
            }
            Err(e) => Err(e),
        };
        assert!(handled.is_ok());
    }
}
