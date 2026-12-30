use super::inference::{
    build_transcript_update, diagnostics_instance_label, format_transcript,
    observe_streaming_transcript_update, run_offline_inference, synthesize_durations,
};
use super::offline_audio::OfflineAudio;
use super::telemetry::{
    build_live_metric, current_time_millis, log_model_load_metric, record_live_metric,
};
use crate::batch::{
    OfflineRecognizerCacheKey, OfflineRecognizerUse, acquire_offline_recognizer_for_gpu_plan,
};
use crate::gpu::{is_int8_model, resolve_gpu_acceleration_plan};
use crate::recognizer::{
    Recognizer, accept_online_samples, build_model_config, create_online_stream,
    create_recognizer_with_gpu_plan, decode_online_ready, is_online_endpoint, online_stream_result,
};
use crate::runtime::{
    ModelConfigKey, OfflineState, RecognizerPool, SherpaInstance, start_instance_runtime,
    stop_instance_runtime,
};
use async_trait::async_trait;
use log::{debug, info};
use sona_core::ports::asr::{
    AsrAudioFrame, AsrPortError, AsrPortErrorKind, AsrRuntimeObserver, AsrStreamBoundaryEvent,
    AsrStreamingSession, LocalSherpaStreamingRequest,
};
use sona_core::ports::punctuation::{
    PunctuationEngineSet, PunctuationModel, load_configured_punctuation,
};
use sona_core::ports::vad::{VadDetectionOptions, VadEngineSet, VadStreamEvent};
use sona_core::runtime::model_memory::{
    CompletedLoadMeasurement, LeaseCounter, ModelFamily, ModelMemoryEstimationHint,
    ModelMemoryRegistry, RegisteredModelSpec, path_size_mb,
};
use sona_core::transcription::asr_metrics::{
    AsrModelLoadMetric, calculate_rss_delta_mb, duration_to_ms,
};
use sona_core::transcription::postprocess::TranscriptPostprocessor;
use sona_core::transcription::transcript::TranscriptSegment;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

const PARTIAL_METRIC_INTERVAL_SAMPLES: usize = 16_000;
const SAMPLE_RATE: f64 = 16_000.0;

const PRE_ROLL_DURATION_SECONDS: f64 = 0.4;
const PRE_ROLL_SAMPLES: usize = (SAMPLE_RATE * PRE_ROLL_DURATION_SECONDS) as usize;
type PendingInferenceTask = tokio::task::JoinHandle<Result<(), AsrPortError>>;

pub struct LocalSherpaSession {
    instance_id: String,
    observer: Arc<dyn AsrRuntimeObserver>,

    instance: tokio::sync::Mutex<SherpaInstance>,
    pending_inference: tokio::sync::Mutex<Option<PendingInferenceTask>>,
    last_frame_sequence: AtomicU64,
    last_frame_end_sample: AtomicU64,
}

fn queue_inference_task(
    previous: Option<PendingInferenceTask>,
    task: impl FnOnce() + Send + 'static,
) -> PendingInferenceTask {
    tokio::spawn(async move {
        if let Some(previous) = previous {
            previous.await.map_err(|error| {
                AsrPortError::runtime(format!("Offline inference task failed: {error}"))
            })??;
        }
        tokio::task::spawn_blocking(task).await.map_err(|error| {
            AsrPortError::runtime(format!("Offline inference task failed: {error}"))
        })
    })
}

async fn wait_for_inference_task(
    pending: &mut Option<PendingInferenceTask>,
) -> Result<(), AsrPortError> {
    if let Some(task) = pending.take() {
        task.await.map_err(|error| {
            AsrPortError::runtime(format!("Offline inference task failed: {error}"))
        })??;
    }
    Ok(())
}

async fn prepare_partial_inference_slot(
    pending: &mut Option<PendingInferenceTask>,
) -> Result<bool, AsrPortError> {
    if pending.as_ref().is_some_and(|task| task.is_finished()) {
        wait_for_inference_task(pending).await?;
    }
    Ok(pending.is_none())
}

#[async_trait]
impl AsrStreamingSession for LocalSherpaSession {
    async fn start(&self) -> Result<(), AsrPortError> {
        let mut instance = self.instance.lock().await;
        start_session_impl_inner(&self.instance_id, &mut instance).await
    }

    async fn stop(&self) -> Result<(), AsrPortError> {
        let mut instance = self.instance.lock().await;
        let mut pending = self.pending_inference.lock().await;
        wait_for_inference_task(&mut pending).await?;
        stop_session_impl_inner(&self.instance_id, &mut instance).await
    }

    async fn flush(&self) -> Result<(), AsrPortError> {
        let mut instance = self.instance.lock().await;
        let mut pending = self.pending_inference.lock().await;
        wait_for_inference_task(&mut pending).await?;
        flush_session_impl_inner(self.observer.clone(), &self.instance_id, &mut instance).await?;
        self.observer.on_stream_boundary(&self.current_boundary());
        Ok(())
    }

    async fn feed_audio_frame(&self, frame: AsrAudioFrame) -> Result<(), AsrPortError> {
        self.last_frame_sequence
            .store(frame.sequence, Ordering::Release);
        self.last_frame_end_sample
            .store(frame.end_sample(), Ordering::Release);
        let boundary = AsrStreamBoundaryEvent {
            instance_id: self.instance_id.clone(),
            sequence: frame.sequence,
            end_sample: frame.end_sample(),
        };
        let mut instance = self.instance.lock().await;
        let mut pending = self.pending_inference.lock().await;
        feed_audio_samples_inner(
            self.observer.clone(),
            &self.instance_id,
            &mut instance,
            &mut pending,
            &frame.samples,
            Some(boundary),
        )
        .await
    }
}

impl LocalSherpaSession {
    fn current_boundary(&self) -> AsrStreamBoundaryEvent {
        AsrStreamBoundaryEvent {
            instance_id: self.instance_id.clone(),
            sequence: self.last_frame_sequence.load(Ordering::Acquire),
            end_sample: self.last_frame_end_sample.load(Ordering::Acquire),
        }
    }
}

fn streaming_model_entry_id(key: &ModelConfigKey, provider_label: &str) -> String {
    // Include all ModelConfigKey dimensions so distinct active variants (e.g. different hotwords
    // or ITN flags) never collide in ModelMemoryRegistry or UI keys.
    let canonical_path = Path::new(&key.model_path)
        .canonicalize()
        .unwrap_or_else(|_| Path::new(&key.model_path).to_path_buf());
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    };
    mix(&key.num_threads.to_le_bytes());
    mix(&[u8::from(key.enable_itn)]);
    mix(key.language.as_bytes());
    if key.model_type != "parakeet-unified"
        && let Some(hotwords) = key.hotwords.as_deref()
    {
        mix(hotwords.as_bytes());
    }
    format!(
        "asr_streaming:{}:{}:{}:{hash:016x}",
        canonical_path.display(),
        key.model_type,
        provider_label
    )
}

pub async fn resolve_punctuation(
    pool: &RecognizerPool,
    punct_engines: &PunctuationEngineSet,
    punctuation_model: Option<String>,
) -> Option<Arc<dyn PunctuationModel>> {
    resolve_punctuation_with_touch(pool, punct_engines, punctuation_model)
        .await
        .map(|(model, _)| model)
}

async fn resolve_punctuation_with_touch(
    pool: &RecognizerPool,
    punct_engines: &PunctuationEngineSet,
    punctuation_model: Option<String>,
) -> Option<(Arc<dyn PunctuationModel>, crate::batch::TouchOnDrop)> {
    let p_path = punctuation_model?;
    if p_path.is_empty() || !Path::new(&p_path).exists() {
        return None;
    }
    let canonical_p = Path::new(&p_path)
        .canonicalize()
        .unwrap_or_else(|_| Path::new(&p_path).to_path_buf());
    let canonical_key = canonical_p.to_string_lossy().into_owned();
    let cell = pool.punctuation_cell_for_path(canonical_key.clone()).await;
    let mut cold_loaded = false;
    let mut window = None;
    let model = cell
        .get_or_try_init(|| async {
            cold_loaded = true;
            window = Some(ModelMemoryRegistry::global().begin_load_window());
            let engines = punct_engines.clone();
            let path_for_load = canonical_p.clone();
            let loaded_res = tokio::task::spawn_blocking(move || {
                crate::ensure_windows_runtime_dlls();
                load_configured_punctuation(&engines, Some(path_for_load.as_path()))
            })
            .await;
            match loaded_res {
                Ok(Ok(Some(loaded))) => Ok(loaded),
                Ok(Ok(None)) => {
                    log::warn!(
                        "[Streaming ASR] no registered punctuation engine claimed path: {}",
                        canonical_p.display()
                    );
                    Err("No punctuation engine handled model path".to_string())
                }
                Ok(Err(error)) => {
                    log::warn!(
                        "[Streaming ASR] failed to load punctuation model {}: {}",
                        canonical_p.display(),
                        error
                    );
                    Err(error.to_string())
                }
                Err(join_error) => {
                    log::warn!(
                        "[Streaming ASR] punctuation load task failed for {}: {}",
                        canonical_p.display(),
                        join_error
                    );
                    Err(join_error.to_string())
                }
            }
        })
        .await
        .ok()
        .cloned()?;

    let model_id = format!("punct:{}", canonical_p.display());
    if cold_loaded && let Some(window) = window {
        let file_size_mb = path_size_mb(&canonical_p);
        let measured = ModelMemoryRegistry::global().finish_load_window(
            window,
            &ModelMemoryEstimationHint {
                execution_provider: "cpu".to_string(),
                uses_mmap: false,
                file_size_mb,
                kv_cache_estimate_mb: None,
                gpu_offload_ratio: Some(0.0),
            },
        );
        let guard = ModelMemoryRegistry::global().register_model(RegisteredModelSpec {
            id: model_id,
            family: ModelFamily::Punctuation,
            display_name: canonical_p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Punctuation")
                .to_string(),
            model_path: canonical_key.clone(),
            execution_provider: "cpu".to_string(),
            uses_mmap: false,
            file_size_mb,
            ram_delta_mb: measured.ram_delta_mb,
            vram_delta_mb: measured.vram_delta_mb,
            estimated_ram_mb: measured.estimated_ram_mb,
            estimated_vram_mb: measured.estimated_vram_mb,
            attribution_confidence: measured.attribution_confidence,
            active_leases: None,
            lease_counter: Some(LeaseCounter::from_arc_refs(&model)),
            default_leases: 0,
        });
        pool.register_punctuation_memory_guard(canonical_key.clone(), &cell, guard)
            .await;
    } else {
        ModelMemoryRegistry::global().touch_model(&model_id);
    }

    let touch = pool.touch_punctuation(&canonical_key);
    Some((model, touch))
}

struct LocalStreamingResources {
    // Field order matters: refresh `last_used_at` before releasing model Arcs on early errors.
    recognizer_touch: crate::batch::TouchOnDrop,
    punctuation_touch: Option<crate::batch::TouchOnDrop>,
    recognizer: Arc<Recognizer>,
    punctuation: Option<Arc<dyn PunctuationModel>>,
}

fn streaming_model_config_key(request: &LocalSherpaStreamingRequest) -> ModelConfigKey {
    let effective_hotwords = if request.model_type == "parakeet-unified" {
        None
    } else {
        request.hotwords.clone()
    };
    ModelConfigKey::new(
        request.model_path.clone(),
        request.model_type.clone(),
        request.num_threads,
        request.enable_itn,
        request.language.clone(),
        effective_hotwords,
        None,
    )
}

async fn load_streaming_resources(
    recognizer_pool: &RecognizerPool,
    punct_engines: &PunctuationEngineSet,
    request: &LocalSherpaStreamingRequest,
    observer: Option<&dyn AsrRuntimeObserver>,
) -> Result<LocalStreamingResources, AsrPortError> {
    let is_int8 = is_int8_model(Path::new(&request.model_path), request.file_config.as_ref());
    let gpu_plan =
        resolve_gpu_acceleration_plan(request.gpu_acceleration.as_deref(), is_int8).await;
    let config_key = streaming_model_config_key(request);
    let load_started = Instant::now();
    let registry = ModelMemoryRegistry::global();
    let primary_provider = gpu_plan.provider_options().first().cloned().flatten();
    let (cell, _is_new, matched_provider) = recognizer_pool
        .recognizer_cell_and_provider_for_gpu_plan(
            &config_key,
            gpu_plan.provider_options(),
            primary_provider.clone(),
        )
        .await;
    let mut cold_window = None;
    let mut resolved_provider = matched_provider;
    let mut shared_model_entry_id = None;
    let mut shared_load_measurement: Option<CompletedLoadMeasurement> = None;
    let mut shared_offline_lease_counter = None;
    let mut cold_loaded = false;
    let recognizer = cell
        .get_or_try_init(|| async {
            cold_loaded = true;
            info!("[Streaming ASR] loading pooled local recognizer");
            let config_type = build_model_config(
                Path::new(&request.model_path),
                &request.model_type,
                &request.file_config,
                request.enable_itn,
                &request.language,
                request.hotwords.clone(),
            )?;
            let recognizer = if config_type.is_offline() {
                let base_key = OfflineRecognizerCacheKey {
                    model_path: Path::new(&request.model_path).to_path_buf(),
                    model_type: request.model_type.clone(),
                    file_config: request.file_config.clone(),
                    enable_itn: request.enable_itn,
                    language: request.language.clone(),
                    hotwords: request.hotwords.clone(),
                    num_threads: request.num_threads,
                    provider: None,
                    cuda_addon_epoch: 0,
                };
                let acquired = acquire_offline_recognizer_for_gpu_plan(
                    base_key,
                    request.gpu_acceleration.as_deref(),
                    "live recognizer",
                    || false,
                    OfflineRecognizerUse::Live,
                )
                .await?;
                resolved_provider = acquired.provider.clone();
                cold_loaded = acquired.created;
                shared_model_entry_id = Some(acquired.model_entry_id.clone());
                shared_load_measurement = acquired.load_measurement;
                Arc::new(Recognizer::from_shared_offline(
                    acquired.recognizer,
                    acquired.shared_recognizer_refs,
                    acquired.model_entry_id,
                    Arc::clone(&acquired._touch_on_drop.0),
                ))
            } else {
                cold_window = Some(registry.begin_load_window());
                let create_result = create_recognizer_with_gpu_plan(
                    config_type,
                    request.num_threads,
                    gpu_plan.clone(),
                )?;
                if let Some(notice) = create_result.fallback_notice.as_ref() {
                    log::warn!(
                        "[Streaming ASR] {} provider failed, retrying with {}: {}",
                        notice.from_provider,
                        notice.to_provider,
                        notice.error
                    );
                }
                let actual_provider = create_result.provider.clone();
                resolved_provider = actual_provider.clone();
                Arc::new(create_result.recognizer)
            };
            let actual_provider = resolved_provider.clone();
            if actual_provider != primary_provider {
                recognizer_pool
                    .rekey_recognizer_gpu_provider(
                        &config_key,
                        &primary_provider,
                        actual_provider.clone(),
                        cell.clone(),
                    )
                    .await;
            }
            Ok::<Arc<Recognizer>, AsrPortError>(recognizer)
        })
        .await?
        .clone();

    let reused_from_pool = !cold_loaded;
    if cold_loaded {
        // Warmup faults in mmap weights / runtime buffers before post-load sampling without
        // blocking the Tokio async worker thread.
        let warmup_recognizer = Arc::clone(&recognizer);
        let _ = tokio::task::spawn_blocking(move || {
            crate::recognizer::warmup_recognizer_dry_run(&warmup_recognizer);
        })
        .await;
    } else {
        // Concurrent waiters that skipped `get_or_try_init` must read the final rekeyed provider.
        resolved_provider = recognizer_pool
            .resolve_recognizer_gpu_provider(&config_key, &cell)
            .await
            .unwrap_or(resolved_provider);
    }

    if recognizer.is_offline() {
        let offline_key = OfflineRecognizerCacheKey {
            model_path: Path::new(&request.model_path).to_path_buf(),
            model_type: request.model_type.clone(),
            file_config: request.file_config.clone(),
            enable_itn: request.enable_itn,
            language: request.language.clone(),
            hotwords: request.hotwords.clone(),
            num_threads: request.num_threads,
            provider: resolved_provider.clone(),
            cuda_addon_epoch: sona_core::runtime::cuda_addon::cuda_addon_epoch(),
        };
        shared_offline_lease_counter = crate::batch::offline_recognizer_lease_counter(&offline_key);
    }

    let provider_label = resolved_provider
        .clone()
        .unwrap_or_else(|| "cpu".to_string());
    let model_entry_id = shared_model_entry_id.unwrap_or_else(|| {
        if recognizer.is_offline() {
            let offline_key = OfflineRecognizerCacheKey {
                model_path: Path::new(&request.model_path).to_path_buf(),
                model_type: request.model_type.clone(),
                file_config: request.file_config.clone(),
                enable_itn: request.enable_itn,
                language: request.language.clone(),
                hotwords: request.hotwords.clone(),
                num_threads: request.num_threads,
                provider: resolved_provider.clone(),
                cuda_addon_epoch: sona_core::runtime::cuda_addon::cuda_addon_epoch(),
            };
            crate::batch::offline_model_entry_id(
                &offline_key,
                resolved_provider.as_deref().unwrap_or("cpu"),
            )
        } else {
            streaming_model_entry_id(&config_key, &provider_label)
        }
    });

    if recognizer.is_offline() {
        let mut lease_counters = vec![LeaseCounter::from_arc_refs(&recognizer)];
        if let Some(shared_lease_counter) = shared_offline_lease_counter {
            lease_counters.push(shared_lease_counter);
        }
        registry.set_model_lease_counter(&model_entry_id, LeaseCounter::combine(lease_counters));
    }

    let (
        rss_before_mb,
        rss_after_mb,
        rss_delta_mb,
        process_rss_mb,
        ws_before_mb,
        ws_after_mb,
        ws_delta_mb,
        vram_before_mb,
        vram_after_mb,
        vram_delta_mb,
        process_vram_mb,
    ) = if let Some(window) = cold_window {
        let file_size_mb = path_size_mb(Path::new(&request.model_path));
        let is_gpu = !provider_label.eq_ignore_ascii_case("cpu");
        let measured = registry.finish_load_window(
            window,
            &ModelMemoryEstimationHint {
                execution_provider: provider_label.clone(),
                uses_mmap: false,
                file_size_mb,
                kv_cache_estimate_mb: None,
                gpu_offload_ratio: Some(if is_gpu { 0.8 } else { 0.0 }),
            },
        );
        let guard = registry.register_model(RegisteredModelSpec {
            id: model_entry_id,
            family: ModelFamily::AsrStreaming,
            display_name: Path::new(&request.model_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&request.model_type)
                .to_string(),
            model_path: request.model_path.clone(),
            execution_provider: provider_label,
            uses_mmap: false,
            file_size_mb,
            ram_delta_mb: measured.ram_delta_mb,
            vram_delta_mb: measured.vram_delta_mb,
            estimated_ram_mb: measured.estimated_ram_mb,
            estimated_vram_mb: measured.estimated_vram_mb,
            attribution_confidence: measured.attribution_confidence,
            active_leases: None,
            lease_counter: Some(LeaseCounter::from_arc_refs(&recognizer)),
            default_leases: 0,
        });
        recognizer_pool
            .register_recognizer_memory_guard(
                config_key.with_gpu_provider(resolved_provider.clone()),
                &cell,
                guard,
            )
            .await;

        (
            measured.before.preferred_ram_mb(),
            measured.after.preferred_ram_mb(),
            calculate_rss_delta_mb(
                measured.before.preferred_ram_mb(),
                measured.after.preferred_ram_mb(),
                reused_from_pool,
            ),
            measured.after.preferred_ram_mb(),
            measured.before.resident_working_set_mb,
            measured.after.resident_working_set_mb,
            measured.working_set_delta_mb,
            measured.before.process_vram_mb,
            measured.after.process_vram_mb,
            measured.vram_delta_mb,
            measured.after.process_vram_mb,
        )
    } else if let Some(measured) = shared_load_measurement {
        let before_ram_mb = measured.before.preferred_ram_mb();
        let after_ram_mb = measured.after.preferred_ram_mb();
        (
            before_ram_mb,
            after_ram_mb,
            calculate_rss_delta_mb(before_ram_mb, after_ram_mb, reused_from_pool),
            after_ram_mb,
            measured.before.resident_working_set_mb,
            measured.after.resident_working_set_mb,
            measured.working_set_delta_mb,
            measured.before.process_vram_mb,
            measured.after.process_vram_mb,
            measured.vram_delta_mb,
            measured.after.process_vram_mb,
        )
    } else {
        registry.touch_model(&model_entry_id);
        let snap = registry.sample_process_memory();
        (
            snap.preferred_ram_mb(),
            snap.preferred_ram_mb(),
            None,
            snap.preferred_ram_mb(),
            snap.resident_working_set_mb,
            snap.resident_working_set_mb,
            None,
            snap.process_vram_mb,
            snap.process_vram_mb,
            None,
            snap.process_vram_mb,
        )
    };

    if let Some(observer) = observer {
        let load_ms = duration_to_ms(load_started.elapsed());
        let metric = AsrModelLoadMetric {
            occurred_at_ms: current_time_millis(),
            instance_id: request.instance_id.clone(),
            model_path: request.model_path.clone(),
            model_type: request.model_type.clone(),
            recognizer_kind: recognizer.kind_label().to_string(),
            num_threads: request.num_threads,
            reused_from_pool,
            load_ms,
            rss_before_mb,
            rss_after_mb,
            rss_delta_mb,
            process_rss_mb,
            working_set_before_mb: ws_before_mb,
            working_set_after_mb: ws_after_mb,
            working_set_delta_mb: ws_delta_mb,
            vram_before_mb,
            vram_after_mb,
            vram_delta_mb,
            process_vram_mb,
        };
        observer.on_model_load(&metric);
        log_model_load_metric(&metric);
    }

    let final_config_key = config_key.with_gpu_provider(resolved_provider);
    let recognizer_touch = recognizer_pool
        .touch_recognizer(&final_config_key, recognizer.shared_offline_last_used_at());

    let (punctuation, punctuation_touch) = match resolve_punctuation_with_touch(
        recognizer_pool,
        punct_engines,
        request.punctuation_model.clone(),
    )
    .await
    {
        Some((model, touch)) => (Some(model), Some(touch)),
        None => (None, None),
    };
    if punctuation.is_none() {
        recognizer_pool.prune_idle_punctuations(None).await;
    }
    Ok(LocalStreamingResources {
        recognizer,
        recognizer_touch,
        punctuation,
        punctuation_touch,
    })
}

/// Loads reusable local ASR resources without constructing or starting a
/// streaming inference session. When live residency is enabled, stores their
/// live leases in `recognizer_pool`; otherwise primes caches without retaining
/// long-lived resident leases.
pub async fn prepare_streaming_resources(
    recognizer_pool: RecognizerPool,
    vad_engines: VadEngineSet,
    punct_engines: PunctuationEngineSet,
    request: &LocalSherpaStreamingRequest,
) -> Result<(), AsrPortError> {
    let keep_resident = recognizer_pool.is_live_resident();
    let resources =
        load_streaming_resources(&recognizer_pool, &punct_engines, request, None).await?;
    let is_offline = resources.recognizer.is_offline();
    let vad_path = if is_offline {
        request
            .vad_model
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            .map(std::path::PathBuf::from)
    } else {
        None
    };
    let vad_buffer = request.vad_buffer;
    let speaker_model_path = request
        .speaker_processing
        .as_ref()
        .and_then(|sp| sp.speaker_embedding_model_path.as_deref())
        .filter(|p| !p.trim().is_empty())
        .map(str::to_string);

    let (prepared_vad, prepared_speaker, prepared_speaker_touch) = {
        let vad_path_for_load = vad_path.clone();
        tokio::task::spawn_blocking(move || {
            let prepared_vad = vad_path_for_load.as_deref().and_then(|path| {
                let mut opts = VadDetectionOptions::streaming_defaults(path);
                if vad_buffer > 0.0 {
                    opts.buffer_seconds = vad_buffer;
                }
                vad_engines.create_stream_detector(&opts).ok()
            });
            let (prepared_speaker, prepared_speaker_touch) = match speaker_model_path
                .as_deref()
                .and_then(|spk_path| {
                    crate::speaker_processing::resolve_model_path(Some(spk_path)).ok()
                })
                .and_then(|model_path| {
                    crate::speaker::acquire_speaker_embedding_extractor(&model_path).ok()
                }) {
                Some((extractor, touch)) => (Some(extractor), Some(touch)),
                None => (None, None),
            };
            (prepared_vad, prepared_speaker, prepared_speaker_touch)
        })
        .await
        .map_err(|error| {
            AsrPortError::runtime(format!(
                "Failed to prepare auxiliary live resources: {error}"
            ))
        })?
    };

    if keep_resident {
        recognizer_pool
            .replace_prepared_live_if_resident_and_prune(crate::runtime::PreparedLiveLeases {
                _recognizer_touch: Some(resources.recognizer_touch),
                _punctuation_touch: resources.punctuation_touch,
                _speaker_touch: prepared_speaker_touch,
                _recognizer: Some(resources.recognizer),
                _punctuation: resources.punctuation,
                _vad: prepared_vad,
                _speaker: prepared_speaker,
                vad_path,
            })
            .await;
    } else {
        recognizer_pool.clear_prepared_live_leases().await;
        // Drop touches before model Arcs on a blocking thread so `last_used_at` updates
        // before strong_count hits 1 and any native destructors stay off async workers.
        let _ = tokio::task::spawn_blocking(move || {
            drop(resources.recognizer_touch);
            drop(resources.punctuation_touch);
            drop(prepared_speaker_touch);
            drop(prepared_vad);
            drop(prepared_speaker);
            drop(resources.recognizer);
            drop(resources.punctuation);
        })
        .await;
    }

    Ok(())
}

pub async fn create_streaming_session(
    recognizer_pool: RecognizerPool,
    vad_engines: VadEngineSet,
    punct_engines: PunctuationEngineSet,
    request: LocalSherpaStreamingRequest,
    observer: Arc<dyn AsrRuntimeObserver>,
) -> Result<Arc<LocalSherpaSession>, AsrPortError> {
    let keep_resident = recognizer_pool.is_live_resident();
    recognizer_pool.set_vad_engines(vad_engines.clone()).await;
    let resources = load_streaming_resources(
        &recognizer_pool,
        &punct_engines,
        &request,
        Some(observer.as_ref()),
    )
    .await?;
    let is_offline = resources.recognizer.is_offline();
    if keep_resident {
        let vad_path = if is_offline {
            request
                .vad_model
                .as_deref()
                .filter(|p| !p.trim().is_empty())
                .map(std::path::PathBuf::from)
        } else {
            None
        };
        let vad_buffer = request.vad_buffer;
        let speaker_model_path = request
            .speaker_processing
            .as_ref()
            .and_then(|sp| sp.speaker_embedding_model_path.as_deref())
            .filter(|p| !p.trim().is_empty())
            .map(str::to_string);

        let (prepared_vad, prepared_speaker, prepared_speaker_touch) = {
            let vad_engines = vad_engines.clone();
            let vad_path_for_load = vad_path.clone();
            tokio::task::spawn_blocking(move || {
                let prepared_vad = vad_path_for_load.as_deref().and_then(|path| {
                    let mut opts = VadDetectionOptions::streaming_defaults(path);
                    if vad_buffer > 0.0 {
                        opts.buffer_seconds = vad_buffer;
                    }
                    vad_engines.create_stream_detector(&opts).ok()
                });
                let (prepared_speaker, prepared_speaker_touch) = match speaker_model_path
                    .as_deref()
                    .and_then(|spk_path| {
                        crate::speaker_processing::resolve_model_path(Some(spk_path)).ok()
                    })
                    .and_then(|model_path| {
                        crate::speaker::acquire_speaker_embedding_extractor(&model_path).ok()
                    }) {
                    Some((extractor, touch)) => (Some(extractor), Some(touch)),
                    None => (None, None),
                };
                (prepared_vad, prepared_speaker, prepared_speaker_touch)
            })
            .await
            .map_err(|error| {
                AsrPortError::runtime(format!(
                    "Failed to prepare auxiliary live resources: {error}"
                ))
            })?
        };
        recognizer_pool
            .replace_prepared_live_if_resident_and_prune(crate::runtime::PreparedLiveLeases {
                _recognizer_touch: Some(resources.recognizer_touch.clone()),
                _punctuation_touch: resources.punctuation_touch.clone(),
                _speaker_touch: prepared_speaker_touch,
                _recognizer: Some(Arc::clone(&resources.recognizer)),
                _punctuation: resources.punctuation.clone(),
                _vad: prepared_vad,
                _speaker: prepared_speaker,
                vad_path,
            })
            .await;
    } else {
        recognizer_pool.clear_prepared_live_leases().await;
    }
    let LocalSherpaStreamingRequest {
        instance_id,
        vad_model,
        vad_buffer,
        normalization_options,
        postprocess_options,
        initial_refresh_rate_ms,
        enable_partial_decoding,
        speaker_processing,
        ..
    } = request;
    let mut session_instance = SherpaInstance::default();
    session_instance.enable_partial_decoding = enable_partial_decoding.unwrap_or(true);
    let is_offline = resources.recognizer.is_offline();
    session_instance.set_recognizer_with_touch(resources.recognizer, resources.recognizer_touch);
    session_instance.set_punctuation_with_touch(resources.punctuation, resources.punctuation_touch);
    let vad = if is_offline
        && let Some(vad_path) = vad_model
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            .map(str::to_string)
    {
        let vad_engines = vad_engines.clone();
        let detector = tokio::task::spawn_blocking(move || {
            let mut opts = VadDetectionOptions::streaming_defaults(&vad_path);
            if vad_buffer > 0.0 {
                opts.buffer_seconds = vad_buffer;
            }
            vad_engines.create_stream_detector(&opts)
        })
        .await
        .map_err(|error| {
            AsrPortError::runtime(format!("Failed to initialize streaming VAD: {error}"))
        })??;
        Some(detector)
    } else {
        None
    };
    session_instance.configure_vad_instance(vad, vad_model.clone(), vad_buffer);
    session_instance.normalization_options = normalization_options;
    let initial_refresh = initial_refresh_rate_ms.unwrap_or(200) as u64;
    session_instance
        .offline_state
        .set_initial_refresh_rate(initial_refresh);
    session_instance.postprocessor = TranscriptPostprocessor::compile(postprocess_options)
        .map_err(|error| AsrPortError::new(AsrPortErrorKind::InvalidRequest, error.to_string()))?;
    let speaker_tracker = tokio::task::spawn_blocking(move || {
        crate::streaming::speaker_tracker::OnlineSpeakerTracker::new(speaker_processing.as_ref())
    })
    .await
    .map_err(|error| {
        AsrPortError::runtime(format!("Failed to initialize speaker tracker: {error}"))
    })?
    .ok()
    .filter(|tracker| tracker.is_enabled())
    .map(|tracker| Arc::new(std::sync::Mutex::new(tracker)));
    session_instance.speaker_tracker = speaker_tracker;
    let session = std::sync::Arc::new(LocalSherpaSession {
        instance_id,
        observer,

        instance: tokio::sync::Mutex::new(session_instance),
        pending_inference: tokio::sync::Mutex::new(None),
        last_frame_sequence: AtomicU64::new(0),
        last_frame_end_sample: AtomicU64::new(0),
    });

    Ok(session)
}

async fn start_session_impl_inner(
    instance_id: &str,
    instance: &mut SherpaInstance,
) -> Result<(), AsrPortError> {
    let Some(recognizer) = instance.recognizer_clone() else {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            "Recognizer not initialized",
        ));
    };
    let recognizer_kind = recognizer.kind_label();

    let stream = recognizer.online().map(create_online_stream);

    // Starting a run resets transient buffers and, for online models, creates a
    // fresh Sherpa stream that will accumulate new incremental state.
    start_instance_runtime(instance, stream);
    instance.current_turn_samples.clear();

    instance.reset_or_reload_vad();

    if let Some(label) = diagnostics_instance_label(instance_id) {
        info!(
            "[Sherpa] start_session({label}): is_running=true recognizer_kind={} vad_configured={} vad_active={} punctuation_loaded={}",
            recognizer_kind,
            instance.has_vad_configuration(),
            instance.has_active_vad(),
            instance.has_punctuation()
        );
    }

    Ok(())
}

async fn stop_session_impl_inner(
    instance_id: &str,
    instance: &mut SherpaInstance,
) -> Result<(), AsrPortError> {
    {
        if let Some(label) = diagnostics_instance_label(instance_id) {
            info!(
                "[Sherpa] stop_session({label}): was_running={} total_samples={} buffered_chunks={} buffered_samples={} current_segment={} emitted_any={}",
                instance.is_running(),
                instance.total_samples,
                instance.offline_state.buffered_speech_chunk_count(),
                instance.offline_state.buffered_speech_sample_count(),
                instance.current_segment_id.as_deref().unwrap_or("none"),
                instance
                    .record_diagnostics
                    .first_segment_emitted_flag()
                    .load(Ordering::SeqCst)
            );
        }
        stop_instance_runtime(instance);
    }
    Ok(())
}

async fn flush_session_impl_inner(
    observer: Arc<dyn AsrRuntimeObserver>,
    instance_id: &str,
    instance: &mut SherpaInstance,
) -> Result<(), AsrPortError> {
    info!("Flushing recognizer for instance id: {}", instance_id);

    if let Some(label) = diagnostics_instance_label(instance_id) {
        info!(
            "[Sherpa] flush_session({label}): is_running={} total_samples={} buffered_chunks={} buffered_samples={} current_segment={} speaking={}",
            instance.is_running(),
            instance.total_samples,
            instance.offline_state.buffered_speech_chunk_count(),
            instance.offline_state.buffered_speech_sample_count(),
            instance.current_segment_id.as_deref().unwrap_or("none"),
            instance.offline_state.is_speech_active()
        );
    }

    if let Some(recognizer) = instance.recognizer_clone()
        && recognizer.is_offline()
    {
        if !instance.offline_state.speech_chunks().is_empty() {
            let seg_id = instance
                .current_segment_id
                .as_ref()
                .cloned()
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
            let global_start = instance.offline_state.utterance_start_seconds(16000.0);

            let audio = OfflineAudio::snapshot(instance.offline_state.speech_chunks());
            let observer_copy = observer.clone();
            let recognizer_copy = recognizer.clone();
            let punct_copy = instance.punctuation_clone();
            let seg_id_copy = seg_id.clone();
            let instance_id_copy = instance_id.to_string();
            let first_segment_emitted =
                diagnostics_instance_label(instance_id).is_some().then(|| {
                    instance
                        .record_diagnostics
                        .first_segment_emitted_flag()
                        .clone()
                });
            let normalization_options = instance.normalization_options;
            let postprocessor = instance.postprocessor.clone();
            let triggered_at = Instant::now();

            if let Some(label) = diagnostics_instance_label(instance_id) {
                info!(
                    "[Sherpa] {label} flush triggering offline inference. segment_id={} buffered_chunks={} buffered_samples={}",
                    seg_id,
                    audio.chunks,
                    audio.samples.len()
                );
            }

            // Offline decoding can be CPU-heavy, so the final utterance pass
            // runs on a blocking worker and then emits one final segment.
            let tracker_copy = instance.speaker_tracker.clone();
            let task = move || {
                if let Some(safe_r) = recognizer_copy.offline() {
                    run_offline_inference(
                        &audio,
                        observer_copy.as_ref(),
                        safe_r,
                        punct_copy.as_deref(),
                        &seg_id_copy,
                        global_start,
                        true,
                        &instance_id_copy,
                        "flush_offline",
                        first_segment_emitted,
                        normalization_options,
                        postprocessor,
                        true,
                        triggered_at,
                        None,
                        tracker_copy.as_deref(),
                    );
                }
            };
            tokio::task::spawn_blocking(task).await.map_err(|error| {
                AsrPortError::runtime(format!("Offline inference task failed: {error}"))
            })?;

            instance.offline_state.clear_speech_buffer();
        } else if let Some(label) = diagnostics_instance_label(instance_id) {
            info!("[Sherpa] {label} flush found no pending offline speech buffer.");
        }
        instance.current_segment_id = None;
        instance.total_samples = 0;
        instance.reset_or_reload_vad();
        let initial_refresh = instance.offline_state.backoff().initial_interval_ms();
        instance.offline_state = OfflineState::with_initial_refresh_rate(initial_refresh);
        instance.last_partial_decode_ms.store(0, Ordering::Release);
        if let Some(label) = diagnostics_instance_label(instance_id) {
            info!("[Sherpa] flush_session({label}) complete. mode=offline");
        }
        return Ok(());
    }

    if let Some(recognizer) = instance.recognizer_clone()
        && let Some(r) = recognizer.online()
        && let Some(mut stream) = instance.take_stream()
    {
        let st = &mut stream;
        let inference_started = Instant::now();
        let current_time = instance.total_samples as f64 / 16000.0;
        let buffered_samples =
            ((current_time - instance.segment_start_time).max(0.0) * 16000.0) as usize;

        // Online models need a short tail of silence to finalize the last
        // partial hypothesis before we reset the stream.
        let decode_started = Instant::now();
        let tail_padding = vec![0.0; (16000.0 * 0.8) as usize];
        debug!("FFI: Calling accept_waveform (Online, tail_padding)");
        accept_online_samples(st, &tail_padding);
        debug!("FFI: Successfully returned from accept_waveform (Online, tail_padding)");
        decode_online_ready(r, st);
        let decode_ms = duration_to_ms(decode_started.elapsed());

        if let Some(result) = online_stream_result(r, st)
            && !result.text.trim().is_empty()
        {
            let text = format_transcript(&result.text, instance.punctuation());
            let timestamps_abs = result.timestamps.as_ref().map(|ts| {
                ts.iter()
                    .map(|t| *t + instance.segment_start_time as f32)
                    .collect::<Vec<_>>()
            });
            let durations = timestamps_abs
                .as_ref()
                .and_then(|ts| synthesize_durations(ts, current_time as f32));

            let id = instance
                .current_segment_id
                .take()
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

            let turn_samples = std::mem::take(&mut instance.current_turn_samples);
            let (speaker, speaker_attribution) = if let Some(tracker) =
                instance.speaker_tracker.as_ref()
            {
                tracker
                    .lock()
                    .ok()
                    .map(|mut t| {
                        t.identify_turn(&turn_samples, instance.segment_start_time, current_time)
                    })
                    .unwrap_or((None, None))
            } else {
                (None, None)
            };
            let segment = TranscriptSegment {
                id,
                text,
                start: instance.segment_start_time,
                end: current_time,
                is_final: true,
                timing: None,
                tokens: Some(result.tokens),
                timestamps: timestamps_abs,
                durations,
                translation: None,
                draft_translation: None,
                speaker,
                speaker_attribution,
            };
            let update = instance
                .postprocessor
                .process_update(build_transcript_update(
                    segment,
                    instance.normalization_options,
                ));
            observe_streaming_transcript_update(
                observer.as_ref(),
                instance_id,
                &update,
                "flush_online",
                Some(instance.record_diagnostics.first_segment_emitted_flag()),
            );
        }

        record_live_metric(
            observer.as_ref(),
            build_live_metric(
                instance_id,
                "flush_online",
                true,
                buffered_samples,
                decode_ms,
                Some(duration_to_ms(inference_started.elapsed())),
                None,
            ),
        );

        instance.current_segment_id = None;
        drop(stream);
        instance.restore_stream(create_online_stream(r));
        instance.segment_start_time = current_time;
        if let Some(label) = diagnostics_instance_label(instance_id) {
            info!("[Sherpa] flush_session({label}) complete. mode=online");
        }
    }

    Ok(())
}

async fn feed_audio_samples_inner(
    observer: Arc<dyn AsrRuntimeObserver>,
    instance_id: &str,
    instance: &mut SherpaInstance,
    pending_inference: &mut Option<PendingInferenceTask>,
    samples: &[f32],
    boundary: Option<AsrStreamBoundaryEvent>,
) -> Result<(), AsrPortError> {
    // instances removed
    // instances lookup removed

    if !instance.is_running() {
        if let Some(label) = diagnostics_instance_label(instance_id)
            && instance
                .record_diagnostics
                .should_log_skipped_while_stopped()
        {
            info!(
                "[Sherpa] {label} audio chunk skipped because recognizer is not running. samples={} total_samples={}",
                samples.len(),
                instance.total_samples
            );
            instance
                .record_diagnostics
                .mark_skipped_while_stopped_logged();
        }
        return Ok(());
    }

    if let Some(label) = diagnostics_instance_label(instance_id)
        && instance.record_diagnostics.should_log_first_sample()
    {
        info!(
            "[Sherpa] {label} first sample received. samples={} total_samples_before={} current_segment={}",
            samples.len(),
            instance.total_samples,
            instance.current_segment_id.as_deref().unwrap_or("none")
        );
        instance.record_diagnostics.mark_first_sample_logged();
    }

    let recognizer = instance
        .recognizer_clone()
        .ok_or_else(|| AsrPortError::new(AsrPortErrorKind::Model, "Recognizer not initialized"))?;

    if recognizer.is_offline() {
        let Some(vad) = instance.vad_mut() else {
            log::warn!(
                "[Sherpa] feed_audio_samples: VAD model is missing for instance {}",
                instance_id
            );
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                "VAD model is missing or not configured. This model requires VAD for live transcription. Please download the Silero VAD model in Settings -> Model Center.",
            ));
        };

        let events = vad.accept_samples(samples);
        let is_vad_speaking = vad.is_speech_detected();

        if instance.current_segment_id.is_none() {
            instance.current_segment_id = Some(uuid::Uuid::new_v4().to_string());
        }
        let seg_id = instance.current_segment_id.as_ref().unwrap().clone();

        let mut had_speech_end = false;
        let stream_total = instance.total_samples.saturating_add(samples.len());

        for event in events {
            match event {
                VadStreamEvent::SpeechStart { start_sample: _ } => {
                    if !instance.offline_state.is_speech_active() {
                        if let Some(label) = diagnostics_instance_label(instance_id) {
                            let ring_buffer_samples = instance.offline_state.ring_sample_count();
                            let current_seg =
                                instance.current_segment_id.as_deref().unwrap_or("none");
                            debug!(
                                "[Sherpa] {label} detected speech start. segment_id={} total_samples={} ring_buffer_samples={}",
                                current_seg, instance.total_samples, ring_buffer_samples
                            );
                        } else {
                            debug!("[Sherpa] Instance {} detected speech start.", instance_id);
                        }

                        let samples_to_keep = PRE_ROLL_SAMPLES;
                        let anchor = if had_speech_end {
                            stream_total
                        } else {
                            instance.total_samples
                        };
                        instance.offline_state.begin_speech(anchor, samples_to_keep);
                    }
                }
                VadStreamEvent::SpeechEnd {
                    start_sample: _,
                    end_sample,
                } => {
                    if !instance.offline_state.is_speech_active() {
                        continue;
                    }
                    had_speech_end = true;
                    instance.offline_state.push_speech_chunk(samples.to_vec());

                    let previous_decode_ms =
                        instance.last_partial_decode_ms.swap(0, Ordering::AcqRel);
                    if previous_decode_ms > 0 {
                        instance
                            .offline_state
                            .record_decode_duration(previous_decode_ms);
                    }

                    if let Some(label) = diagnostics_instance_label(instance_id) {
                        debug!(
                            "[Sherpa] {label} detected speech end. segment_id={} total_samples={} buffered_chunks={} buffered_samples={}",
                            seg_id,
                            instance.total_samples,
                            instance.offline_state.buffered_speech_chunk_count(),
                            instance.offline_state.buffered_speech_sample_count()
                        );
                    } else {
                        debug!("[Sherpa] Instance {} detected speech end.", instance_id);
                    }
                    instance.offline_state.finish_speech();

                    let (audio, trailing_samples) = OfflineAudio::split(
                        instance.offline_state.speech_chunks(),
                        stream_total.saturating_sub(end_sample),
                    );
                    if !trailing_samples.is_empty() {
                        instance.offline_state.push_ring_chunk_with_sample_limit(
                            trailing_samples,
                            PRE_ROLL_SAMPLES,
                            4_000,
                        );
                    }
                    let global_start = instance.offline_state.utterance_start_seconds(SAMPLE_RATE);
                    let observer_copy = observer.clone();
                    let punct_copy = instance.punctuation_clone();
                    let seg_id_copy = instance
                        .current_segment_id
                        .take()
                        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
                    let instance_id_copy = instance_id.to_string();
                    let recognizer_copy = recognizer.clone();
                    let first_segment_emitted =
                        diagnostics_instance_label(instance_id).is_some().then(|| {
                            instance
                                .record_diagnostics
                                .first_segment_emitted_flag()
                                .clone()
                        });
                    let normalization_options = instance.normalization_options;
                    let postprocessor = instance.postprocessor.clone();
                    let triggered_at = Instant::now();
                    let boundary = boundary.clone();

                    if let Some(label) = diagnostics_instance_label(instance_id) {
                        info!(
                            "[Sherpa] {label} triggering offline inference. stage=final segment_id={} buffered_chunks={} buffered_samples={} global_start={:.3}",
                            seg_id_copy,
                            audio.chunks,
                            audio.samples.len(),
                            global_start
                        );
                    }

                    let tracker_copy = instance.speaker_tracker.clone();
                    let task = move || {
                        if let Some(safe_r) = recognizer_copy.offline() {
                            run_offline_inference(
                                &audio,
                                observer_copy.as_ref(),
                                safe_r,
                                punct_copy.as_deref(),
                                &seg_id_copy,
                                global_start,
                                true,
                                &instance_id_copy,
                                "final",
                                first_segment_emitted,
                                normalization_options,
                                postprocessor,
                                true,
                                triggered_at,
                                None,
                                tracker_copy.as_deref(),
                            );
                        }
                        if let Some(boundary) = boundary.as_ref() {
                            observer_copy.on_stream_boundary(boundary);
                        }
                    };
                    *pending_inference = Some(queue_inference_task(pending_inference.take(), task));

                    instance.offline_state.on_utterance_end(true);
                    instance.offline_state.clear_speech_buffer();
                    instance.clear_partial_metric_sample();
                    instance.current_segment_id = Some(uuid::Uuid::new_v4().to_string());
                }
            }
        }
        if !had_speech_end && !instance.offline_state.is_speech_active() && is_vad_speaking {
            let samples_to_keep = PRE_ROLL_SAMPLES;
            instance
                .offline_state
                .begin_speech(instance.total_samples, samples_to_keep);
        }

        if !had_speech_end {
            if instance.offline_state.is_speech_active() {
                instance.offline_state.push_speech_chunk(samples.to_vec());

                if instance.enable_partial_decoding {
                    let previous_decode_ms =
                        instance.last_partial_decode_ms.swap(0, Ordering::AcqRel);
                    if previous_decode_ms > 0 {
                        let level_before = instance.offline_state.backoff().level();
                        instance
                            .offline_state
                            .record_decode_duration(previous_decode_ms);
                        let level_after = instance.offline_state.backoff().level();
                        if level_after != level_before
                            && let Some(label) = diagnostics_instance_label(instance_id)
                        {
                            info!(
                                "[Sherpa] {label} decode duration exceeded threshold ({}ms), stepping down refresh rate. level={:?} interval={:?}",
                                previous_decode_ms,
                                level_after,
                                instance.offline_state.backoff().current_interval_ms()
                            );
                        }
                    }

                    let now = std::time::Instant::now();
                    if instance.offline_state.should_run_partial(now) {
                        let slot_available =
                            prepare_partial_inference_slot(pending_inference).await?;
                        if !slot_available {
                            instance.offline_state.record_overrun();
                            if let Some(label) = diagnostics_instance_label(instance_id) {
                                info!(
                                    "[Sherpa] {label} partial inference slot busy, stepping down refresh rate. level={:?} interval={:?}",
                                    instance.offline_state.backoff().level(),
                                    instance.offline_state.backoff().current_interval_ms()
                                );
                            }
                        } else {
                            let global_start =
                                instance.offline_state.utterance_start_seconds(16000.0);

                            let audio =
                                OfflineAudio::snapshot(instance.offline_state.speech_chunks());
                            let observer_copy = observer.clone();
                            let punct_copy = instance.punctuation_clone();
                            let seg_id_copy = seg_id.clone();
                            let instance_id_copy = instance_id.to_string();
                            let recognizer_copy = recognizer.clone();
                            let first_segment_emitted =
                                diagnostics_instance_label(instance_id).is_some().then(|| {
                                    instance
                                        .record_diagnostics
                                        .first_segment_emitted_flag()
                                        .clone()
                                });
                            let normalization_options = instance.normalization_options;
                            let postprocessor = instance.postprocessor.clone();
                            let should_record_partial_metric = instance
                                .should_record_partial_metric(PARTIAL_METRIC_INTERVAL_SAMPLES);
                            if should_record_partial_metric {
                                instance.mark_partial_metric_sample();
                            }
                            let triggered_at = Instant::now();

                            if let Some(label) = diagnostics_instance_label(instance_id) {
                                debug!(
                                    "[Sherpa] {label} triggering offline inference. stage=partial segment_id={} buffered_chunks={} buffered_samples={} global_start={:.3}",
                                    seg_id,
                                    audio.chunks,
                                    audio.samples.len(),
                                    global_start
                                );
                            }

                            let partial_decode_target = instance.last_partial_decode_ms.clone();
                            let task = move || {
                                if let Some(safe_r) = recognizer_copy.offline() {
                                    run_offline_inference(
                                        &audio,
                                        observer_copy.as_ref(),
                                        safe_r,
                                        punct_copy.as_deref(),
                                        &seg_id_copy,
                                        global_start,
                                        false,
                                        &instance_id_copy,
                                        "partial",
                                        first_segment_emitted,
                                        normalization_options,
                                        postprocessor,
                                        should_record_partial_metric,
                                        triggered_at,
                                        Some(partial_decode_target),
                                        None,
                                    );
                                }
                            };
                            *pending_inference = Some(queue_inference_task(None, task));
                            instance.offline_state.mark_inference_time(now);
                        }
                    }
                }
            } else {
                let max_ring_samples = PRE_ROLL_SAMPLES;
                instance.offline_state.push_ring_chunk_with_sample_limit(
                    samples.to_vec(),
                    max_ring_samples,
                    4_000,
                );
            }
        }
        instance.total_samples += samples.len();
        Ok(())
    } else if let Some(r) = recognizer.online() {
        let inference_started = Instant::now();
        let mut stream = instance
            .take_stream()
            .ok_or("Stream not initialized for online model")?;
        let st = &mut stream;

        let decode_started = Instant::now();
        accept_online_samples(st, samples);
        instance.total_samples += samples.len();
        instance.current_turn_samples.extend_from_slice(samples);
        decode_online_ready(r, st);
        let decode_ms = duration_to_ms(decode_started.elapsed());

        let current_time = instance.total_samples as f64 / 16000.0;
        let endpoint_detected = is_online_endpoint(r, st);
        let mut did_record_partial_metric = false;

        if let Some(result) = online_stream_result(r, st) {
            let has_text = !result.text.trim().is_empty();
            if has_text || instance.current_segment_id.is_some() {
                let id = instance
                    .current_segment_id
                    .get_or_insert_with(|| uuid::Uuid::new_v4().to_string())
                    .clone();
                let timestamps_abs = result.timestamps.as_ref().map(|ts| {
                    ts.iter()
                        .map(|t| *t + instance.segment_start_time as f32)
                        .collect::<Vec<_>>()
                });
                let durations = timestamps_abs
                    .as_ref()
                    .and_then(|ts| synthesize_durations(ts, current_time as f32));

                let segment = TranscriptSegment {
                    id,
                    text: result.text.clone(),
                    start: instance.segment_start_time,
                    end: current_time,
                    is_final: false,
                    timing: None,
                    tokens: Some(result.tokens.clone()),
                    timestamps: timestamps_abs,
                    durations,
                    translation: None,
                    draft_translation: None,
                    speaker: None,
                    speaker_attribution: None,
                };
                let update = instance
                    .postprocessor
                    .process_update(build_transcript_update(
                        segment,
                        instance.normalization_options,
                    ));
                observe_streaming_transcript_update(
                    observer.as_ref(),
                    instance_id,
                    &update,
                    "online_partial",
                    Some(instance.record_diagnostics.first_segment_emitted_flag()),
                );

                let should_record_partial_metric = !endpoint_detected
                    && instance.should_record_partial_metric(PARTIAL_METRIC_INTERVAL_SAMPLES);

                if should_record_partial_metric {
                    let buffered_samples =
                        ((current_time - instance.segment_start_time).max(0.0) * 16000.0) as usize;
                    record_live_metric(
                        observer.as_ref(),
                        build_live_metric(
                            instance_id,
                            "online_partial",
                            false,
                            buffered_samples,
                            decode_ms,
                            Some(duration_to_ms(inference_started.elapsed())),
                            None,
                        ),
                    );
                    did_record_partial_metric = true;
                }
            }
        }

        if endpoint_detected {
            let endpoint_decode_started = Instant::now();
            let tail_padding = vec![0.0; (16000.0 * 0.8) as usize];
            debug!("FFI: Calling accept_waveform (Online, tail_padding)");
            accept_online_samples(st, &tail_padding);
            debug!("FFI: Successfully returned from accept_waveform (Online, tail_padding)");
            decode_online_ready(r, st);
            let final_decode_ms = decode_ms + duration_to_ms(endpoint_decode_started.elapsed());
            let final_buffered_samples =
                ((current_time - instance.segment_start_time).max(0.0) * 16000.0) as usize;

            if let Some(result) = online_stream_result(r, st)
                && !result.text.trim().is_empty()
            {
                let text = format_transcript(&result.text, instance.punctuation());

                let timestamps_abs = result.timestamps.as_ref().map(|ts| {
                    ts.iter()
                        .map(|t| *t + instance.segment_start_time as f32)
                        .collect::<Vec<_>>()
                });
                let durations = timestamps_abs
                    .as_ref()
                    .and_then(|ts| synthesize_durations(ts, current_time as f32));

                let id = instance
                    .current_segment_id
                    .take()
                    .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

                let turn_samples = std::mem::take(&mut instance.current_turn_samples);
                let (speaker, speaker_attribution) =
                    if let Some(tracker) = instance.speaker_tracker.as_ref() {
                        tracker
                            .lock()
                            .ok()
                            .map(|mut t| {
                                t.identify_turn(
                                    &turn_samples,
                                    instance.segment_start_time,
                                    current_time,
                                )
                            })
                            .unwrap_or((None, None))
                    } else {
                        (None, None)
                    };

                let segment = TranscriptSegment {
                    id,
                    text,
                    start: instance.segment_start_time,
                    end: current_time,
                    is_final: true,
                    timing: None,
                    tokens: Some(result.tokens),
                    timestamps: timestamps_abs,
                    durations,
                    translation: None,
                    draft_translation: None,
                    speaker,
                    speaker_attribution,
                };
                let update = instance
                    .postprocessor
                    .process_update(build_transcript_update(
                        segment,
                        instance.normalization_options,
                    ));
                observe_streaming_transcript_update(
                    observer.as_ref(),
                    instance_id,
                    &update,
                    "online_final",
                    Some(instance.record_diagnostics.first_segment_emitted_flag()),
                );
            }

            record_live_metric(
                observer.as_ref(),
                build_live_metric(
                    instance_id,
                    "online_final",
                    true,
                    final_buffered_samples,
                    final_decode_ms,
                    Some(duration_to_ms(inference_started.elapsed())),
                    None,
                ),
            );

            instance.current_segment_id = None;
            instance.clear_partial_metric_sample();
            instance.segment_start_time = current_time;
            instance.current_turn_samples.clear();
            drop(stream);
            instance.restore_stream(create_online_stream(r));
            if let Some(boundary) = boundary.as_ref() {
                observer.on_stream_boundary(boundary);
            }
            return Ok(());
        }
        if did_record_partial_metric {
            instance.mark_partial_metric_sample();
        }

        instance.restore_stream(stream);

        Ok(())
    } else {
        Err(AsrPortError::new(
            AsrPortErrorKind::Unsupported,
            "Unsupported recognizer type",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_core::ports::asr::{
        AsrStreamingSession, LocalSherpaStreamingRequest, NoopAsrRuntimeObserver,
    };
    use sona_core::transcription::postprocess::{
        TranscriptNormalizationOptions, TranscriptPostprocessOptions,
    };

    fn assert_streaming_session<T: AsrStreamingSession>() {}

    #[test]
    fn local_sherpa_session_implements_core_streaming_port() {
        assert_streaming_session::<LocalSherpaSession>();
    }

    #[tokio::test]
    async fn factory_rejects_missing_file_config_without_loading_a_model() {
        let result = create_streaming_session(
            RecognizerPool::new(),
            VadEngineSet::empty(),
            PunctuationEngineSet::empty(),
            LocalSherpaStreamingRequest {
                instance_id: "test-live".to_string(),
                model_path: "unused".to_string(),
                num_threads: 1,
                enable_itn: false,
                language: "auto".to_string(),
                punctuation_model: None,
                alignment_model: None,
                vad_model: None,
                vad_buffer: 0.0,
                model_type: "sensevoice".to_string(),
                file_config: None,
                hotwords: None,
                speaker_processing: None,
                normalization_options: TranscriptNormalizationOptions::default(),
                postprocess_options: TranscriptPostprocessOptions::default(),
                gpu_acceleration: None,
                initial_refresh_rate_ms: None,
                enable_partial_decoding: None,
            },
            Arc::new(NoopAsrRuntimeObserver),
        )
        .await;

        let error = result.err().expect("missing file config should fail");
        assert_eq!(error.kind, sona_core::ports::asr::AsrPortErrorKind::Model);
        assert_eq!(
            error.message,
            "File configuration is missing for this model."
        );
    }

    #[tokio::test]
    async fn punctuation_resolution_ignores_missing_paths() {
        let pool = RecognizerPool::new();
        let engines = PunctuationEngineSet::empty();

        assert!(resolve_punctuation(&pool, &engines, None).await.is_none());
        assert!(
            resolve_punctuation(&pool, &engines, Some("".to_string()))
                .await
                .is_none()
        );
        assert!(
            resolve_punctuation(&pool, &engines, Some("nonexistent_path_123".to_string()))
                .await
                .is_none()
        );
    }

    #[tokio::test]
    async fn punctuation_resolution_uses_injected_engine_set_and_caches_in_pool() {
        use sona_core::ports::punctuation::{PunctuationEngineKind, PunctuationEnginePort};
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct FakePunctModel;
        impl PunctuationModel for FakePunctModel {
            fn punctuate(&self, text: &str) -> Result<String, AsrPortError> {
                Ok(format!("{text}."))
            }
        }

        struct FakeEngine(AtomicUsize);
        impl PunctuationEnginePort for FakeEngine {
            fn engine_kind(&self) -> PunctuationEngineKind {
                PunctuationEngineKind::FireRedPuncOnnx
            }
            fn can_handle(&self, _model_path: &Path) -> bool {
                true
            }
            fn load(
                &self,
                _model_path: &Path,
                _num_threads: i32,
            ) -> Result<Arc<dyn PunctuationModel>, AsrPortError> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Ok(Arc::new(FakePunctModel))
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let path_str = dir.path().to_string_lossy().into_owned();
        let engine = Arc::new(FakeEngine(AtomicUsize::new(0)));
        let engines = PunctuationEngineSet::empty().register(engine.clone());
        let pool = RecognizerPool::new();

        let first = resolve_punctuation(&pool, &engines, Some(path_str.clone()))
            .await
            .expect("injected engine should resolve punctuation");
        let second = resolve_punctuation(&pool, &engines, Some(path_str))
            .await
            .expect("cached punctuation should resolve");
        assert_eq!(engine.0.load(Ordering::SeqCst), 1);
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(first.punctuate("hello").unwrap(), "hello.");
    }

    #[test]
    fn parakeet_unified_normalizes_hotwords_out_of_pool_key_and_entry_id() {
        let make_req = |hotwords: Option<&str>| LocalSherpaStreamingRequest {
            instance_id: "live".to_string(),
            model_path: "C:/models/parakeet-unified".to_string(),
            num_threads: 4,
            enable_itn: false,
            language: "en".to_string(),
            punctuation_model: None,
            alignment_model: None,
            vad_model: None,
            vad_buffer: 0.0,
            model_type: "parakeet-unified".to_string(),
            file_config: None,
            hotwords: hotwords.map(ToString::to_string),
            speaker_processing: None,
            normalization_options: TranscriptNormalizationOptions::default(),
            postprocess_options: TranscriptPostprocessOptions::default(),
            gpu_acceleration: None,
            initial_refresh_rate_ms: None,
            enable_partial_decoding: None,
        };

        let key_none = streaming_model_config_key(&make_req(None));
        let key_hw = streaming_model_config_key(&make_req(Some("Sona\nParakeet")));
        assert_eq!(key_none, key_hw);
        assert_eq!(
            streaming_model_entry_id(&key_none, "cpu"),
            streaming_model_entry_id(&key_hw, "cpu")
        );
    }

    #[tokio::test]
    async fn queued_offline_inference_runs_in_order_and_waits_for_completion() {
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));
        let partial_order = order.clone();
        let partial = queue_inference_task(None, move || {
            std::thread::sleep(std::time::Duration::from_millis(25));
            partial_order.lock().unwrap().push("partial");
        });
        let final_order = order.clone();
        let final_task = queue_inference_task(Some(partial), move || {
            final_order.lock().unwrap().push("final");
        });
        let mut pending = Some(final_task);

        wait_for_inference_task(&mut pending).await.unwrap();

        assert!(pending.is_none());
        assert_eq!(order.lock().unwrap().as_slice(), &["partial", "final"]);
    }

    #[tokio::test]
    async fn partial_inference_slot_coalesces_while_work_is_running() {
        let (release_sender, release_receiver) = std::sync::mpsc::channel();
        let task = queue_inference_task(None, move || {
            release_receiver.recv().unwrap();
        });
        let mut pending = Some(task);

        assert!(!prepare_partial_inference_slot(&mut pending).await.unwrap());
        release_sender.send(()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
        while !pending.as_ref().unwrap().is_finished() {
            assert!(std::time::Instant::now() < deadline);
            tokio::task::yield_now().await;
        }

        assert!(prepare_partial_inference_slot(&mut pending).await.unwrap());
        assert!(pending.is_none());
    }
}
