use async_trait::async_trait;
use sona_application::live_transcription::{
    LiveInputTransform, LiveSourceEpoch, LiveTranscriptionCoordinator,
    StreamingTranslationCoordinator,
};
use sona_core::ports::asr::{
    AsrAudioFrame, AsrPortError, AsrRuntimeObserver, AsrStreamingErrorEvent, AsrStreamingSession,
    AsrTranscriptUpdateEvent, AsrTranscriptionRequest, NoopAsrRuntimeObserver,
    StreamingAsrFactoryPort, StreamingInferenceSpec, TranscriptNormalizationOptions,
    TranscriptPostprocessOptions,
};
use sona_core::ports::translation::{
    TranslationEngineKind, TranslationEnginePort, TranslationPortError,
};
use sona_core::transcription::asr_metrics::{AsrInferenceMetric, AsrModelLoadMetric};
use sona_core::transcription::transcript::{TranscriptSegment, TranscriptUpdate};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct MockTranslationEngine {
    translations: Mutex<HashMap<String, String>>,
    fail_on: Mutex<Option<String>>,
    call_count: Mutex<usize>,
    delay: Mutex<Option<Duration>>,
    last_languages: Mutex<Option<(String, String)>>,
}

impl MockTranslationEngine {
    fn new() -> Self {
        let mut t = HashMap::new();
        t.insert("I like to".into(), "我喜欢".into());
        t.insert("I like to read books".into(), "我喜欢看书".into());
        t.insert(
            "I like to read books every day.".into(),
            "我喜欢每天看书。".into(),
        );
        Self {
            translations: Mutex::new(t),
            fail_on: Mutex::new(None),
            call_count: Mutex::new(0),
            delay: Mutex::new(None),
            last_languages: Mutex::new(None),
        }
    }

    fn set_fail_on(&self, text: &str) {
        *self.fail_on.lock().unwrap() = Some(text.to_string());
    }

    fn set_delay(&self, delay: Duration) {
        *self.delay.lock().unwrap() = Some(delay);
    }

    fn call_count(&self) -> usize {
        *self.call_count.lock().unwrap()
    }

    fn last_languages(&self) -> Option<(String, String)> {
        self.last_languages.lock().unwrap().clone()
    }
}

#[async_trait]
impl TranslationEnginePort for MockTranslationEngine {
    async fn translate(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<String, TranslationPortError> {
        *self.call_count.lock().unwrap() += 1;
        *self.last_languages.lock().unwrap() =
            Some((source_lang.to_string(), target_lang.to_string()));
        let delay = *self.delay.lock().unwrap();
        if let Some(d) = delay {
            tokio::time::sleep(d).await;
        }
        if self.fail_on.lock().unwrap().as_deref() == Some(text) {
            return Err(TranslationPortError::inference_failed(
                "mock translation error",
            ));
        }
        let map = self.translations.lock().unwrap();
        if let Some(trans) = map.get(text) {
            Ok(trans.clone())
        } else {
            Ok(format!("译:[{text}]"))
        }
    }

    fn engine_kind(&self) -> TranslationEngineKind {
        TranslationEngineKind::OnnxNmt
    }
}

#[derive(Default)]
struct RecordingObserver {
    updates: Mutex<Vec<AsrTranscriptUpdateEvent>>,
    drain_budgets: Mutex<Vec<Duration>>,
}

impl AsrRuntimeObserver for RecordingObserver {
    fn on_translation_drain_started(&self, _instance_id: &str, budget: Duration) {
        self.drain_budgets.lock().unwrap().push(budget);
    }

    fn on_transcript_update(&self, event: &AsrTranscriptUpdateEvent) {
        self.updates.lock().unwrap().push(event.clone());
    }

    fn on_model_load(&self, _metric: &AsrModelLoadMetric) {}
    fn on_live_inference(&self, _metric: &AsrInferenceMetric) {}
    fn on_streaming_error(&self, _event: &AsrStreamingErrorEvent) {}
}

struct TestSession {
    id: String,
    observer: Arc<dyn AsrRuntimeObserver>,
    flush_text: Mutex<Option<String>>,
}

impl TestSession {
    fn emit(&self, text: &str, end: f64, is_final: bool) {
        self.observer
            .on_transcript_update(&AsrTranscriptUpdateEvent {
                instance_id: self.id.clone(),
                stage: if is_final { "final" } else { "partial" }.to_string(),
                update: TranscriptUpdate {
                    remove_ids: Vec::new(),
                    upsert_segments: vec![TranscriptSegment {
                        id: "seg-1".to_string(),
                        text: text.to_string(),
                        start: 0.0,
                        end,
                        is_final,
                        timing: None,
                        tokens: None,
                        timestamps: None,
                        durations: None,
                        translation: None,
                        draft_translation: None,
                        speaker: None,
                        speaker_attribution: None,
                    }],
                },
            });
    }
    fn emit_update(&self, update: TranscriptUpdate, is_final: bool) {
        self.observer
            .on_transcript_update(&AsrTranscriptUpdateEvent {
                instance_id: self.id.clone(),
                stage: if is_final { "final" } else { "partial" }.to_string(),
                update,
            });
    }
}

#[async_trait]
impl AsrStreamingSession for TestSession {
    async fn start(&self) -> Result<(), AsrPortError> {
        Ok(())
    }
    async fn stop(&self) -> Result<(), AsrPortError> {
        Ok(())
    }
    async fn flush(&self) -> Result<(), AsrPortError> {
        let text = self.flush_text.lock().unwrap().take();
        if let Some(text) = text {
            self.emit(&text, 3.0, true);
        }
        Ok(())
    }
    async fn feed_audio_frame(&self, _frame: AsrAudioFrame) -> Result<(), AsrPortError> {
        Ok(())
    }
}

#[derive(Default)]
struct TestFactory {
    sessions: Mutex<HashMap<String, Arc<TestSession>>>,
}

#[async_trait]
impl StreamingAsrFactoryPort for TestFactory {
    async fn prepare(&self, _spec: &StreamingInferenceSpec) -> Result<(), AsrPortError> {
        Ok(())
    }

    async fn create(
        &self,
        id: &str,
        _spec: &StreamingInferenceSpec,
        observer: Arc<dyn AsrRuntimeObserver>,
    ) -> Result<Arc<dyn AsrStreamingSession>, AsrPortError> {
        let session = Arc::new(TestSession {
            id: id.to_string(),
            observer,
            flush_text: Mutex::new(None),
        });
        self.sessions
            .lock()
            .unwrap()
            .insert(id.to_string(), Arc::clone(&session));
        Ok(session)
    }
}
fn sample_request() -> AsrTranscriptionRequest {
    AsrTranscriptionRequest::local_sherpa(
        sona_core::ports::asr::AsrMode::Streaming,
        "model".into(),
        4,
        true,
        "auto".into(),
        Some("punctuation".into()),
        Some("vad".into()),
        5.0,
        "sensevoice".into(),
        None,
        None,
        TranscriptNormalizationOptions::default(),
        TranscriptPostprocessOptions::default(),
        None,
        Some("cpu".into()),
    )
}

#[tokio::test]
async fn test_live_transcription_translation_enrichment() {
    let factory = Arc::new(TestFactory::default());
    let translation_engine = Arc::new(MockTranslationEngine::new());
    let translation_coord = Arc::new(
        StreamingTranslationCoordinator::new(translation_engine, "en", "zh").with_debounce(50, 2),
    );

    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        Arc::clone(&factory) as Arc<dyn StreamingAsrFactoryPort>,
        Arc::new(NoopAsrRuntimeObserver),
        Some(translation_coord),
    );

    let observer = Arc::new(RecordingObserver::default());
    let sub = coordinator
        .acquire(
            "consumer-1",
            LiveSourceEpoch::new("src-1", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            Arc::clone(&observer) as Arc<dyn AsrRuntimeObserver>,
        )
        .await
        .expect("subscription should succeed");

    let session = {
        let sessions = factory.sessions.lock().unwrap();
        Arc::clone(sessions.get(&sub.pipeline_id).expect("session exists"))
    };

    // Emit partial 1
    session.emit("I like to", 1.0, false);
    tokio::time::sleep(Duration::from_millis(80)).await;

    // Emit partial 2 extending prefix
    session.emit("I like to read books", 2.0, false);
    tokio::time::sleep(Duration::from_millis(80)).await;

    // Emit final segment
    session.emit("I like to read books every day.", 3.0, true);
    tokio::time::sleep(Duration::from_millis(80)).await;

    let updates = observer.updates.lock().unwrap().clone();
    assert!(
        updates.len() >= 5,
        "expected at least 5 updates (immediate + enriched + final)"
    );

    // Partial 1 (immediate transcript broadcast with 0 latency)
    let p1_immediate = &updates[0].update.upsert_segments[0];
    assert_eq!(p1_immediate.text, "I like to");
    assert_eq!(p1_immediate.translation, None);

    // Partial 1 (translation enriched in background)
    let p1_enriched = &updates[1].update.upsert_segments[0];
    assert_eq!(p1_enriched.text, "I like to");
    assert_eq!(p1_enriched.draft_translation, Some("我喜欢".into()));
    assert_eq!(p1_enriched.translation, None);

    // Partial 2 (immediate transcript broadcast with cached draft translation)
    let p2_immediate = &updates[2].update.upsert_segments[0];
    assert_eq!(p2_immediate.text, "I like to read books");
    assert_eq!(p2_immediate.draft_translation, Some("我喜欢".into()));

    // Partial 2 (translation enriched in background)
    let p2_enriched = &updates[3].update.upsert_segments[0];
    assert_eq!(p2_enriched.text, "I like to read books");
    assert_eq!(p2_enriched.translation, Some("我喜欢".into()));
    assert_eq!(p2_enriched.draft_translation, Some("看书".into()));

    // Final
    let f = updates
        .last()
        .unwrap()
        .update
        .upsert_segments
        .first()
        .unwrap();
    assert_eq!(f.text, "I like to read books every day.");
    assert_eq!(f.translation, Some("我喜欢每天看书。".into()));
    assert_eq!(f.draft_translation, None);
}
fn make_segment(id: &str, text: &str, is_final: bool) -> TranscriptSegment {
    TranscriptSegment {
        id: id.to_string(),
        text: text.to_string(),
        start: 0.0,
        end: 1.0,
        is_final,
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

#[tokio::test]
async fn test_live_transcription_translation_debounce_preserves_draft() {
    let translation_engine = Arc::new(MockTranslationEngine::new());
    let coord = StreamingTranslationCoordinator::new(translation_engine, "en", "zh")
        .with_debounce(1000, 10);

    // Frame 1: initial text triggers translation
    let mut update1 = TranscriptUpdate {
        upsert_segments: vec![make_segment("seg-1", "Hello", false)],
        remove_ids: vec![],
    };
    coord.enrich_update(&mut update1).await;
    assert_eq!(
        update1.upsert_segments[0].draft_translation,
        Some("译:[Hello]".into())
    );

    // Frame 2: minor increment (delta < 10 chars, elapsed < 1000ms) - should debounce
    let mut update2 = TranscriptUpdate {
        upsert_segments: vec![make_segment("seg-1", "Hello ", false)],
        remove_ids: vec![],
    };
    coord.enrich_update(&mut update2).await;
    // Draft translation MUST be preserved from state, not cleared to None
    assert_eq!(
        update2.upsert_segments[0].draft_translation,
        Some("译:[Hello]".into()),
        "Debounced frame must preserve previous draft translation"
    );
}

#[tokio::test]
async fn test_live_transcription_final_failure_falls_back_to_frozen_prefix() {
    let translation_engine = Arc::new(MockTranslationEngine::new());
    let coord =
        StreamingTranslationCoordinator::new(Arc::clone(&translation_engine) as _, "en", "zh")
            .with_debounce(10, 1);

    // Frame 1: partial 1
    let mut update1 = TranscriptUpdate {
        upsert_segments: vec![make_segment("seg-2", "I like to", false)],
        remove_ids: vec![],
    };
    coord.enrich_update(&mut update1).await;

    tokio::time::sleep(Duration::from_millis(20)).await;

    // Frame 2: partial 2, locks frozen_prefix = "我喜欢"
    let mut update2 = TranscriptUpdate {
        upsert_segments: vec![make_segment("seg-2", "I like to read books", false)],
        remove_ids: vec![],
    };
    coord.enrich_update(&mut update2).await;
    assert_eq!(
        update2.upsert_segments[0].translation,
        Some("我喜欢".into())
    );

    // Simulate translation engine failure on final text
    translation_engine.set_fail_on("I like to read books every day.");

    // Frame 3: final segment fails to translate
    let mut update3 = TranscriptUpdate {
        upsert_segments: vec![make_segment(
            "seg-2",
            "I like to read books every day.",
            true,
        )],
        remove_ids: vec![],
    };
    coord.enrich_update(&mut update3).await;

    // Should gracefully fall back to the previously stabilized frozen + draft
    assert_eq!(
        update3.upsert_segments[0].translation,
        Some("我喜欢看书".into()),
        "Final translation failure must fall back to combined frozen prefix and draft translation"
    );
    assert_eq!(update3.upsert_segments[0].draft_translation, None);
}

#[tokio::test]
async fn test_stale_partial_after_finalization_does_not_overwrite() {
    let factory = Arc::new(TestFactory::default());
    let translation_engine = Arc::new(MockTranslationEngine::new());
    let translation_coord = Arc::new(
        StreamingTranslationCoordinator::new(Arc::clone(&translation_engine) as _, "en", "zh")
            .with_debounce(10, 1),
    );

    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        Arc::clone(&factory) as Arc<dyn StreamingAsrFactoryPort>,
        Arc::new(NoopAsrRuntimeObserver),
        Some(translation_coord),
    );

    let observer = Arc::new(RecordingObserver::default());
    let sub = coordinator
        .acquire(
            "consumer-stale",
            LiveSourceEpoch::new("src-stale", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            Arc::clone(&observer) as Arc<dyn AsrRuntimeObserver>,
        )
        .await
        .expect("subscription should succeed");

    let session = {
        let sessions = factory.sessions.lock().unwrap();
        Arc::clone(sessions.get(&sub.pipeline_id).expect("session exists"))
    };

    // Make partial translation take 80ms
    translation_engine.set_delay(Duration::from_millis(80));

    // Emit partial 1 - starts background translation task with 80ms delay
    session.emit("I like to", 1.0, false);
    tokio::time::sleep(Duration::from_millis(15)).await;

    // Remove delay so final translation completes before partial
    *translation_engine.delay.lock().unwrap() = None;

    // Emit final segment for seg-1
    session.emit("I like to read books every day.", 2.0, true);

    // Wait for the slow 80ms partial task to complete
    tokio::time::sleep(Duration::from_millis(150)).await;

    let updates = observer.updates.lock().unwrap().clone();
    let last = updates.last().expect("must have updates");
    let seg = &last.update.upsert_segments[0];
    assert!(
        seg.is_final,
        "Last received segment must be final, got is_final={}",
        seg.is_final
    );
    assert_eq!(seg.text, "I like to read books every day.");
    assert_eq!(seg.translation, Some("我喜欢每天看书。".into()));
}

#[tokio::test]
async fn test_concurrent_partial_updates_do_not_stampede() {
    let translation_engine = Arc::new(MockTranslationEngine::new());
    translation_engine.set_delay(Duration::from_millis(50));
    let coord = Arc::new(
        StreamingTranslationCoordinator::new(Arc::clone(&translation_engine) as _, "en", "zh")
            .with_debounce(500, 10),
    );

    let mut update1 = TranscriptUpdate {
        upsert_segments: vec![make_segment("seg-conc", "Hello", false)],
        remove_ids: vec![],
    };
    let mut update2 = TranscriptUpdate {
        upsert_segments: vec![make_segment("seg-conc", "Hello world", false)],
        remove_ids: vec![],
    };

    let c1 = Arc::clone(&coord);
    let c2 = Arc::clone(&coord);

    tokio::join!(
        async move { c1.enrich_update(&mut update1).await },
        async move { c2.enrich_update(&mut update2).await }
    );

    assert_eq!(
        translation_engine.call_count(),
        1,
        "Concurrent partials must not stampede translation engine"
    );
}

#[tokio::test]
async fn test_mixed_update_invalidates_stale_partial() {
    let factory = Arc::new(TestFactory::default());
    let translation_engine = Arc::new(MockTranslationEngine::new());
    let translation_coord = Arc::new(
        StreamingTranslationCoordinator::new(Arc::clone(&translation_engine) as _, "en", "zh")
            .with_debounce(10, 1),
    );
    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        Arc::clone(&factory) as Arc<dyn StreamingAsrFactoryPort>,
        Arc::new(NoopAsrRuntimeObserver),
        Some(translation_coord),
    );

    let observer = Arc::new(RecordingObserver::default());
    let sub = coordinator
        .acquire(
            "consumer-mixed",
            LiveSourceEpoch::new("src-mixed", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            Arc::clone(&observer) as Arc<dyn AsrRuntimeObserver>,
        )
        .await
        .expect("subscription should succeed");

    let session = {
        let sessions = factory.sessions.lock().unwrap();
        Arc::clone(sessions.get(&sub.pipeline_id).expect("session exists"))
    };

    // Make partial translation take 80ms
    translation_engine.set_delay(Duration::from_millis(80));

    // 1. Emit partial for seg-2: "Hello" (triggers background worker with 80ms delay)
    session.emit_update(
        TranscriptUpdate {
            remove_ids: Vec::new(),
            upsert_segments: vec![make_segment("seg-2", "Hello", false)],
        },
        false,
    );
    tokio::time::sleep(Duration::from_millis(15)).await;

    // 2. Remove delay so subsequent translations are fast
    *translation_engine.delay.lock().unwrap() = None;

    // 3. Emit mixed update: seg-1 (final) and seg-2 (new partial "Hello world")
    session.emit_update(
        TranscriptUpdate {
            remove_ids: Vec::new(),
            upsert_segments: vec![
                make_segment("seg-1", "I like to read books every day.", true),
                make_segment("seg-2", "Hello world", false),
            ],
        },
        true,
    );

    // 4. Wait for the initial 80ms partial task to finish
    tokio::time::sleep(Duration::from_millis(150)).await;

    let updates = observer.updates.lock().unwrap().clone();
    // Find any updates emitted after the mixed update
    // seg-2 must NOT have reverted to "Hello"
    let last_seg2 = updates
        .iter()
        .rev()
        .find_map(|u| u.update.upsert_segments.iter().find(|s| s.id == "seg-2"))
        .expect("seg-2 must exist");

    assert_eq!(
        last_seg2.text, "Hello world",
        "seg-2 must not be reverted to stale partial 'Hello'"
    );
}
#[tokio::test]
async fn test_cjk_char_delta_one_allows_translation_after_debounce() {
    let engine = Arc::new(MockTranslationEngine::new());
    let coordinator = StreamingTranslationCoordinator::new(
        Arc::clone(&engine) as Arc<dyn TranslationEnginePort>,
        "zh",
        "en",
    )
    .with_debounce(50, 3);

    // Initial partial: "我"
    let mut update1 = TranscriptUpdate {
        remove_ids: Vec::new(),
        upsert_segments: vec![make_segment("seg-cjk", "我", false)],
    };
    coordinator.enrich_update(&mut update1).await;
    assert_eq!(engine.call_count(), 1);

    // Wait for debounce interval to pass
    tokio::time::sleep(Duration::from_millis(60)).await;

    // Emit second partial with 1 CJK char added: "我看" (char_delta = 1 < min_char_delta 3)
    let mut update2 = TranscriptUpdate {
        remove_ids: Vec::new(),
        upsert_segments: vec![make_segment("seg-cjk", "我看", false)],
    };
    coordinator.enrich_update(&mut update2).await;
    // Because CJK threshold is 1, it should translate!
    assert_eq!(engine.call_count(), 2);
}

#[tokio::test]
async fn test_word_correction_zero_char_delta_translates_after_debounce() {
    let engine = Arc::new(MockTranslationEngine::new());
    let coordinator = StreamingTranslationCoordinator::new(
        Arc::clone(&engine) as Arc<dyn TranslationEnginePort>,
        "en",
        "zh",
    )
    .with_debounce(50, 3);

    // Initial partial: "cat"
    let mut update1 = TranscriptUpdate {
        remove_ids: Vec::new(),
        upsert_segments: vec![make_segment("seg-correction", "cat", false)],
    };
    coordinator.enrich_update(&mut update1).await;
    assert_eq!(engine.call_count(), 1);

    // Wait for debounce interval to pass
    tokio::time::sleep(Duration::from_millis(60)).await;

    // Emit word correction: "dog" (same length 3, char_delta = 0)
    let mut update2 = TranscriptUpdate {
        remove_ids: Vec::new(),
        upsert_segments: vec![make_segment("seg-correction", "dog", false)],
    };
    coordinator.enrich_update(&mut update2).await;
    // Word correction with char_delta == 0 should translate after debounce!
    assert_eq!(engine.call_count(), 2);
}

#[tokio::test]
async fn test_slow_final_translation_does_not_block_release_or_hang() {
    let factory = Arc::new(TestFactory::default());
    let translation_engine = Arc::new(MockTranslationEngine::new());
    // Simulate slow translation (500ms delay)
    translation_engine.set_delay(Duration::from_millis(500));

    let streaming_coord = Arc::new(
        StreamingTranslationCoordinator::new(
            Arc::clone(&translation_engine) as Arc<dyn TranslationEnginePort>,
            "en",
            "zh",
        )
        .with_debounce(100, 3),
    );
    let coordinator = Arc::new(LiveTranscriptionCoordinator::with_optional_translation(
        Arc::clone(&factory) as Arc<dyn StreamingAsrFactoryPort>,
        Arc::new(NoopAsrRuntimeObserver),
        Some(streaming_coord),
    ));
    let observer = Arc::new(RecordingObserver::default());
    let sub = coordinator
        .acquire(
            "consumer-slow-final",
            LiveSourceEpoch::new("src-slow-final", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            Arc::clone(&observer) as Arc<dyn AsrRuntimeObserver>,
        )
        .await
        .expect("subscription should succeed");

    let session = {
        let sessions = factory.sessions.lock().unwrap();
        Arc::clone(sessions.get(&sub.pipeline_id).expect("session exists"))
    };

    // Emit final segment
    session.emit("I like to read books every day.", 3.0, true);

    // The un-translated final segment must be broadcast with zero latency (< 60ms)
    tokio::time::sleep(Duration::from_millis(30)).await;
    {
        let updates = observer.updates.lock().unwrap().clone();
        assert!(
            !updates.is_empty(),
            "Immediate final update should have been broadcast"
        );
        let immediate_final = &updates[0].update.upsert_segments[0];
        assert_eq!(immediate_final.text, "I like to read books every day.");
        assert_eq!(immediate_final.translation, None);
    }

    // Call release immediately while translation is still pending in background
    let release_res = coordinator.release("consumer-slow-final").await;
    assert!(release_res.is_ok());

    // The teardown barrier guarantees that the pending final translation was awaited and delivered to observer
    let updates = observer.updates.lock().unwrap().clone();
    assert!(
        updates.len() >= 2,
        "Expected immediate and enrichment updates, got {}",
        updates.len()
    );
    let final_update = updates
        .iter()
        .find(|u| u.stage == "enrichment")
        .expect("enrichment update should be delivered");
    assert!(
        final_update.update.upsert_segments[0].translation.is_some(),
        "final segment should have received translation before release completed"
    );
}

#[tokio::test(start_paused = true)]
async fn background_release_allows_reused_consumer_and_preserves_old_translations() {
    let factory = Arc::new(TestFactory::default());
    let engine = Arc::new(MockTranslationEngine::new());
    engine.set_delay(Duration::from_millis(500));
    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        factory.clone(),
        Arc::new(NoopAsrRuntimeObserver),
        Some(Arc::new(StreamingTranslationCoordinator::new(
            engine, "en", "zh",
        ))),
    );
    let foreground = Arc::new(RecordingObserver::default());
    let background = Arc::new(RecordingObserver::default());
    let sub = coordinator
        .acquire(
            "record",
            LiveSourceEpoch::new("old", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            foreground.clone(),
        )
        .await
        .unwrap();
    *factory.sessions.lock().unwrap()[&sub.pipeline_id]
        .flush_text
        .lock()
        .unwrap() = Some("I like to read books every day.".to_string());
    tokio::time::timeout(
        Duration::from_millis(100),
        coordinator.release_with_background_translations("record", background.clone()),
    )
    .await
    .expect("ASR release must not await translation")
    .unwrap();
    assert!(!coordinator.has_consumer("record").await);
    assert_eq!(
        foreground.updates.lock().unwrap()[0].update.upsert_segments[0].translation,
        None
    );

    coordinator.set_translation(Some(Arc::new(StreamingTranslationCoordinator::new(
        Arc::new(MockTranslationEngine::new()),
        "en",
        "ja",
    ))));
    let next = Arc::new(RecordingObserver::default());
    tokio::time::timeout(
        Duration::from_millis(100),
        coordinator.acquire(
            "record",
            LiveSourceEpoch::new("new", 2),
            0,
            LiveInputTransform::default(),
            sample_request(),
            next.clone(),
        ),
    )
    .await
    .expect("next recording must acquire immediately")
    .unwrap();
    tokio::time::advance(Duration::from_millis(600)).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    let updates = background.updates.lock().unwrap();
    assert_eq!(updates.last().unwrap().stage, "background_complete");
    assert_eq!(
        updates[0].update.upsert_segments[0].translation.as_deref(),
        Some("我喜欢每天看书。")
    );
    assert!(
        next.updates.lock().unwrap().is_empty(),
        "old enrichment must not reach a reused consumer"
    );
}

#[tokio::test(start_paused = true)]
async fn catchup_stops_publishing_and_skips_queued_segments_when_disabled() {
    let engine = Arc::new(MockTranslationEngine::new());
    engine.set_delay(Duration::from_secs(1));
    let translator = Arc::new(StreamingTranslationCoordinator::new(
        engine.clone(),
        "en",
        "zh",
    ));
    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        Arc::new(TestFactory::default()),
        Arc::new(NoopAsrRuntimeObserver),
        Some(translator.clone()),
    );
    let observer = Arc::new(RecordingObserver::default());
    coordinator
        .acquire(
            "record",
            LiveSourceEpoch::new("disabled", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            observer.clone(),
        )
        .await
        .unwrap();
    coordinator
        .enqueue_translation_catchup(
            Some("record"),
            translator,
            vec![
                make_segment("seg-1", "Hello", true),
                make_segment("seg-2", "World", true),
            ],
        )
        .await;
    tokio::task::yield_now().await;
    assert_eq!(engine.call_count(), 1);
    coordinator.set_translation(None);
    tokio::time::sleep(Duration::from_secs(2)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert!(observer.updates.lock().unwrap().is_empty());
    assert_eq!(
        engine.call_count(),
        1,
        "disabled catchup must not start another segment"
    );
    coordinator.release("record").await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn disabled_catchup_does_not_regain_delivery_permission_when_recording_stops() {
    let engine = Arc::new(MockTranslationEngine::new());
    engine.set_delay(Duration::from_secs(1));
    let translator = Arc::new(StreamingTranslationCoordinator::new(engine, "en", "zh"));
    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        Arc::new(TestFactory::default()),
        Arc::new(NoopAsrRuntimeObserver),
        Some(translator.clone()),
    );
    let foreground = Arc::new(RecordingObserver::default());
    coordinator
        .acquire(
            "record",
            LiveSourceEpoch::new("disabled-before-stop", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            foreground.clone(),
        )
        .await
        .unwrap();
    coordinator
        .enqueue_translation_catchup(
            Some("record"),
            translator,
            vec![make_segment("seg-1", "Hello", true)],
        )
        .await;
    tokio::task::yield_now().await;
    coordinator.set_translation(None);
    let background = Arc::new(RecordingObserver::default());
    coordinator
        .release_with_background_translations("record", background.clone())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert!(foreground.updates.lock().unwrap().is_empty());
    let updates = background.updates.lock().unwrap();
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].stage, "background_complete");
}

#[tokio::test(start_paused = true)]
async fn superseded_catchup_cannot_overwrite_the_new_translation() {
    let old_engine = Arc::new(MockTranslationEngine::new());
    old_engine.set_delay(Duration::from_secs(2));
    old_engine
        .translations
        .lock()
        .unwrap()
        .insert("Hello".into(), "old language".into());
    let old_translator = Arc::new(StreamingTranslationCoordinator::new(old_engine, "en", "zh"));
    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        Arc::new(TestFactory::default()),
        Arc::new(NoopAsrRuntimeObserver),
        Some(old_translator.clone()),
    );
    let observer = Arc::new(RecordingObserver::default());
    coordinator
        .acquire(
            "record",
            LiveSourceEpoch::new("superseded", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            observer.clone(),
        )
        .await
        .unwrap();
    let segments = vec![make_segment("seg-1", "Hello", true)];
    coordinator
        .enqueue_translation_catchup(Some("record"), old_translator, segments.clone())
        .await;
    tokio::task::yield_now().await;

    let new_engine = Arc::new(MockTranslationEngine::new());
    new_engine
        .translations
        .lock()
        .unwrap()
        .insert("Hello".into(), "new language".into());
    let new_translator = Arc::new(StreamingTranslationCoordinator::new(new_engine, "en", "ja"));
    coordinator.set_translation(Some(new_translator.clone()));
    coordinator
        .enqueue_translation_catchup(Some("record"), new_translator, segments)
        .await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    let updates = observer.updates.lock().unwrap().clone();
    assert_eq!(updates.len(), 1);
    assert_eq!(
        updates[0].update.upsert_segments[0].translation.as_deref(),
        Some("new language")
    );
    coordinator.release("record").await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn background_catchup_keeps_its_subscription_and_delivers_each_segment() {
    let engine = Arc::new(MockTranslationEngine::new());
    engine.set_delay(Duration::from_millis(500));
    let translator = Arc::new(StreamingTranslationCoordinator::new(engine, "en", "zh"));
    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        Arc::new(TestFactory::default()),
        Arc::new(NoopAsrRuntimeObserver),
        Some(translator.clone()),
    );
    coordinator
        .acquire(
            "record",
            LiveSourceEpoch::new("old", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            Arc::new(RecordingObserver::default()),
        )
        .await
        .unwrap();
    coordinator
        .enqueue_translation_catchup(
            Some("record"),
            translator,
            vec![
                make_segment("seg-1", "I like to read books every day.", true),
                make_segment("seg-2", "I like to read books every day.", true),
            ],
        )
        .await;
    let background = Arc::new(RecordingObserver::default());
    tokio::time::timeout(
        Duration::from_millis(100),
        coordinator.release_with_background_translations("record", background.clone()),
    )
    .await
    .expect("catchup must not block recording stop")
    .unwrap();
    coordinator.set_translation(None);
    let next = Arc::new(RecordingObserver::default());
    coordinator
        .acquire(
            "record",
            LiveSourceEpoch::new("next", 2),
            0,
            LiveInputTransform::default(),
            sample_request(),
            next.clone(),
        )
        .await
        .unwrap();
    for expected_segment in ["seg-1", "seg-2"] {
        tokio::time::advance(Duration::from_millis(600)).await;
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        let updates = background.updates.lock().unwrap();
        assert!(updates.iter().any(|event| {
            event.stage == "catchup_translation"
                && event.update.upsert_segments[0].id == expected_segment
                && event.update.upsert_segments[0].translation.as_deref()
                    == Some("我喜欢每天看书。")
        }));
        if expected_segment == "seg-1" {
            assert!(
                updates
                    .iter()
                    .all(|event| event.stage != "background_complete")
            );
        }
    }
    assert_eq!(
        background.updates.lock().unwrap().last().unwrap().stage,
        "background_complete"
    );
    assert!(next.updates.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn background_barrier_is_bounded_by_its_budget() {
    let engine = Arc::new(MockTranslationEngine::new());
    engine.set_delay(Duration::from_secs(20));
    let translator = Arc::new(StreamingTranslationCoordinator::new(engine, "en", "zh"));
    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        Arc::new(TestFactory::default()),
        Arc::new(NoopAsrRuntimeObserver),
        Some(translator.clone()),
    );
    coordinator
        .acquire(
            "record",
            LiveSourceEpoch::new("slow", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            Arc::new(RecordingObserver::default()),
        )
        .await
        .unwrap();
    coordinator
        .enqueue_translation_catchup(
            Some("record"),
            translator,
            vec![
                make_segment("seg-1", "I like to read books every day.", true),
                make_segment("seg-2", "I like to read books every day.", true),
                make_segment("seg-3", "I like to read books every day.", true),
            ],
        )
        .await;
    let background = Arc::new(RecordingObserver::default());
    coordinator
        .release_with_background_translations("record", background.clone())
        .await
        .unwrap();
    // Every segment spends a full ceiling inside the engine before it times out, so the
    // barrier must not settle after only one ceiling (5s) has elapsed. `sleep` (unlike
    // `advance`) lets the paused clock cascade through timers the drain creates as it runs.
    tokio::time::sleep(Duration::from_millis(9_000)).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert!(
        background.updates.lock().unwrap().is_empty(),
        "the drain must not settle while segments are still inside their ceiling"
    );
    // 3 segments x 5s ceiling: the bound is derived from the pending work, not one segment.
    tokio::time::sleep(Duration::from_millis(6_500)).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert_eq!(
        background.updates.lock().unwrap().last().unwrap().stage,
        "background_complete"
    );
}

#[tokio::test(start_paused = true)]
async fn background_drain_covers_every_pending_segment() {
    let engine = Arc::new(MockTranslationEngine::new());
    engine.set_delay(Duration::from_millis(4_000));
    let translator = Arc::new(StreamingTranslationCoordinator::new(engine, "en", "zh"));
    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        Arc::new(TestFactory::default()),
        Arc::new(NoopAsrRuntimeObserver),
        Some(translator.clone()),
    );
    coordinator
        .acquire(
            "record",
            LiveSourceEpoch::new("multi", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            Arc::new(RecordingObserver::default()),
        )
        .await
        .unwrap();
    coordinator
        .enqueue_translation_catchup(
            Some("record"),
            translator,
            (1..=8)
                .map(|index| {
                    make_segment(
                        &format!("seg-{index}"),
                        "I like to read books every day.",
                        true,
                    )
                })
                .collect(),
        )
        .await;
    let background = Arc::new(RecordingObserver::default());
    coordinator
        .release_with_background_translations("record", background.clone())
        .await
        .unwrap();
    // Eight segments x 4s of legitimate work exceed the frontend's original 30s watchdog.
    tokio::time::sleep(Duration::from_millis(32_500)).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    let updates = background.updates.lock().unwrap();
    assert_eq!(
        *background.drain_budgets.lock().unwrap(),
        vec![Duration::from_secs(42)]
    );
    let mut translated = std::collections::BTreeSet::new();
    for event in updates.iter() {
        for segment in &event.update.upsert_segments {
            if segment.translation.is_some() {
                translated.insert(segment.id.clone());
            }
        }
    }
    assert_eq!(
        translated,
        (1..=8).map(|index| format!("seg-{index}")).collect(),
        "every drained segment must reach the background observer: {:?}",
        updates
            .iter()
            .map(|event| (
                event.stage.clone(),
                event
                    .update
                    .upsert_segments
                    .iter()
                    .map(|s| (s.id.clone(), s.translation.clone()))
                    .collect::<Vec<_>>()
            ))
            .collect::<Vec<_>>()
    );
    assert_eq!(updates.last().unwrap().stage, "background_complete");
}

#[tokio::test(start_paused = true)]
async fn background_release_of_shared_consumer_keeps_other_consumer_active() {
    let factory = Arc::new(TestFactory::default());
    let engine = Arc::new(MockTranslationEngine::new());
    engine.set_delay(Duration::from_millis(500));
    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        factory.clone(),
        Arc::new(NoopAsrRuntimeObserver),
        Some(Arc::new(StreamingTranslationCoordinator::new(
            engine, "en", "zh",
        ))),
    );
    let source = LiveSourceEpoch::new("shared", 1);
    let sub = coordinator
        .acquire(
            "record",
            source.clone(),
            0,
            LiveInputTransform::default(),
            sample_request(),
            Arc::new(RecordingObserver::default()),
        )
        .await
        .unwrap();
    coordinator
        .acquire(
            "caption",
            source,
            0,
            LiveInputTransform::default(),
            sample_request(),
            Arc::new(RecordingObserver::default()),
        )
        .await
        .unwrap();
    factory.sessions.lock().unwrap()[&sub.pipeline_id].emit(
        "I like to read books every day.",
        3.0,
        true,
    );
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    let background = Arc::new(RecordingObserver::default());
    tokio::time::timeout(
        Duration::from_millis(100),
        coordinator.release_with_background_translations("record", background.clone()),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(coordinator.has_consumer("caption").await);
    tokio::time::advance(Duration::from_millis(600)).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    let updates = background.updates.lock().unwrap();
    assert_eq!(
        updates[0].update.upsert_segments[0].translation.as_deref(),
        Some("我喜欢每天看书。")
    );
    assert_eq!(updates.last().unwrap().stage, "background_complete");
}

#[tokio::test(start_paused = true)]
async fn background_translation_timeout_still_delivers_completion() {
    let factory = Arc::new(TestFactory::default());
    let engine = Arc::new(MockTranslationEngine::new());
    engine.set_delay(Duration::from_secs(20));
    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        factory.clone(),
        Arc::new(NoopAsrRuntimeObserver),
        Some(Arc::new(StreamingTranslationCoordinator::new(
            engine, "en", "zh",
        ))),
    );
    let sub = coordinator
        .acquire(
            "record",
            LiveSourceEpoch::new("timeout", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            Arc::new(RecordingObserver::default()),
        )
        .await
        .unwrap();
    factory.sessions.lock().unwrap()[&sub.pipeline_id].emit(
        "I like to read books every day.",
        3.0,
        true,
    );
    let background = Arc::new(RecordingObserver::default());
    coordinator
        .release_with_background_translations("record", background.clone())
        .await
        .unwrap();
    tokio::time::advance(Duration::from_secs(6)).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert_eq!(
        background.updates.lock().unwrap().last().unwrap().stage,
        "background_complete"
    );
}
#[tokio::test(start_paused = true)]
async fn background_drain_barrier_covers_the_engine_ceiling() {
    let engine = Arc::new(SlowOnlineTranslationEngine {
        delay: Duration::from_millis(10_000),
    });
    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        Arc::new(TestFactory::default()),
        Arc::new(NoopAsrRuntimeObserver),
        Some(Arc::new(StreamingTranslationCoordinator::new(
            Arc::clone(&engine) as Arc<dyn TranslationEnginePort>,
            "en",
            "zh",
        ))),
    );
    coordinator
        .acquire(
            "record",
            LiveSourceEpoch::new("ceiling", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            Arc::new(RecordingObserver::default()),
        )
        .await
        .unwrap();
    coordinator
        .enqueue_translation_catchup(
            Some("record"),
            coordinator.current_translation().unwrap(),
            vec![make_segment(
                "seg-1",
                "I like to read books every day.",
                true,
            )],
        )
        .await;
    let background = Arc::new(RecordingObserver::default());
    coordinator
        .release_with_background_translations("record", background.clone())
        .await
        .unwrap();
    // Exactly the online ceiling: the barrier must not cut a translation the engine answers.
    tokio::time::advance(Duration::from_millis(10_100)).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    let updates = background.updates.lock().unwrap();
    let translated = updates.iter().position(|event| {
        event.update.upsert_segments.iter().any(|segment| {
            segment.translation.as_deref() == Some("在线译:[I like to read books every day.]")
        })
    });
    let completed = updates
        .iter()
        .position(|event| event.stage == "background_complete");
    assert!(
        translated.is_some(),
        "a translation inside the engine ceiling must survive the drain barrier"
    );
    assert!(
        translated < completed,
        "completion must follow the drained translation"
    );
}

#[tokio::test(start_paused = true)]
async fn background_release_without_pending_work_still_announces_completion() {
    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        Arc::new(TestFactory::default()),
        Arc::new(NoopAsrRuntimeObserver),
        Some(Arc::new(StreamingTranslationCoordinator::new(
            Arc::new(MockTranslationEngine::new()),
            "en",
            "zh",
        ))),
    );
    coordinator
        .acquire(
            "record",
            LiveSourceEpoch::new("idle", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            Arc::new(RecordingObserver::default()),
        )
        .await
        .unwrap();
    let background = Arc::new(RecordingObserver::default());
    coordinator
        .release_with_background_translations("record", background.clone())
        .await
        .unwrap();
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    let updates = background.updates.lock().unwrap();
    assert_eq!(
        updates.len(),
        1,
        "a quiet stop must still deliver exactly one completion sentinel"
    );
    assert_eq!(updates[0].stage, "background_complete");
    drop(updates);
    // One segment's ceiling (5s for OnnxNmt) with max(1), plus the fixed margin.
    assert_eq!(
        *background.drain_budgets.lock().unwrap(),
        vec![Duration::from_secs(7)]
    );
}

#[tokio::test(start_paused = true)]
async fn background_drain_keeps_translator_state_after_a_new_recording_clears_it() {
    let factory = Arc::new(TestFactory::default());
    let engine = Arc::new(MockTranslationEngine::new());
    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        Arc::clone(&factory) as Arc<dyn StreamingAsrFactoryPort>,
        Arc::new(NoopAsrRuntimeObserver),
        Some(Arc::new(
            StreamingTranslationCoordinator::new(Arc::clone(&engine) as _, "en", "zh")
                .with_debounce(10, 1),
        )),
    );
    let foreground = Arc::new(RecordingObserver::default());
    let sub = coordinator
        .acquire(
            "record",
            LiveSourceEpoch::new("fresh", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            foreground.clone() as Arc<dyn AsrRuntimeObserver>,
        )
        .await
        .unwrap();
    let session = {
        let sessions = factory.sessions.lock().unwrap();
        Arc::clone(sessions.get(&sub.pipeline_id).expect("session exists"))
    };

    // Build the frozen prefix and draft translation of the in-flight final.
    session.emit("I like to", 1.0, false);
    for _ in 0..5 {
        tokio::task::yield_now().await;
    }
    tokio::time::advance(Duration::from_millis(40)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    session.emit("I like to read books", 2.0, false);
    for _ in 0..5 {
        tokio::task::yield_now().await;
    }
    tokio::time::advance(Duration::from_millis(40)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }

    // The final only finishes after the release, so `clear_translation` runs mid-flight.
    engine.set_fail_on("I like to read books every day.");
    engine.set_delay(Duration::from_millis(500));
    session.emit("I like to read books every day.", 3.0, true);
    let background = Arc::new(RecordingObserver::default());
    coordinator
        .release_with_background_translations("record", background.clone())
        .await
        .unwrap();
    for _ in 0..5 {
        tokio::task::yield_now().await;
    }
    tokio::time::advance(Duration::from_millis(700)).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }

    let updates = background.updates.lock().unwrap();
    assert!(
        updates.iter().any(|event| event
            .update
            .upsert_segments
            .iter()
            .any(|segment| segment.translation.as_deref() == Some("我喜欢看书"))),
        "the draining translator must keep its fallback state after clear_translation"
    );
    assert_eq!(updates.last().unwrap().stage, "background_complete");
}

#[tokio::test]
async fn test_language_detection_and_same_language_skip() {
    let engine = Arc::new(MockTranslationEngine::new());
    let coordinator = StreamingTranslationCoordinator::new(
        Arc::clone(&engine) as Arc<dyn TranslationEnginePort>,
        "auto",
        "en",
    );

    // 1. Japanese text with "auto" source -> detects "ja"
    let mut ja_update = TranscriptUpdate {
        remove_ids: Vec::new(),
        upsert_segments: vec![make_segment("seg-ja", "こんにちは世界", true)],
    };
    coordinator.enrich_update(&mut ja_update).await;
    assert_eq!(
        engine.last_languages(),
        Some(("ja".to_string(), "en".to_string()))
    );
    assert!(ja_update.upsert_segments[0].translation.is_some());

    // 2. Chinese text with "auto" source -> detects "zh"
    let mut zh_update = TranscriptUpdate {
        remove_ids: Vec::new(),
        upsert_segments: vec![make_segment("seg-zh", "你好世界", true)],
    };
    coordinator.enrich_update(&mut zh_update).await;
    assert_eq!(
        engine.last_languages(),
        Some(("zh".to_string(), "en".to_string()))
    );
    assert!(zh_update.upsert_segments[0].translation.is_some());

    // 3. English text with target "en" -> detected "en" equals target "en", skips translation
    let initial_calls = engine.call_count();
    let mut en_update = TranscriptUpdate {
        remove_ids: Vec::new(),
        upsert_segments: vec![make_segment("seg-en", "Hello world", true)],
    };
    coordinator.enrich_update(&mut en_update).await;
    // Skipped!
    assert_eq!(engine.call_count(), initial_calls);
    assert_eq!(en_update.upsert_segments[0].translation, None);

    // 4. Explicit same language ("zh" to "zh-CN") skips translation
    let same_lang_coord = StreamingTranslationCoordinator::new(
        Arc::clone(&engine) as Arc<dyn TranslationEnginePort>,
        "zh",
        "zh-CN",
    );
    let mut zh_same_update = TranscriptUpdate {
        remove_ids: Vec::new(),
        upsert_segments: vec![make_segment("seg-zh-same", "测试内容", true)],
    };
    same_lang_coord.enrich_update(&mut zh_same_update).await;
    assert_eq!(engine.call_count(), initial_calls);
    assert_eq!(zh_same_update.upsert_segments[0].translation, None);
}

#[tokio::test]
async fn test_final_translation_timeout_falls_back_gracefully() {
    tokio::time::pause();
    let engine = Arc::new(MockTranslationEngine::new());
    // Delay 5200ms (> 5000ms timeout)
    engine.set_delay(Duration::from_millis(5200));
    let coordinator = StreamingTranslationCoordinator::new(
        Arc::clone(&engine) as Arc<dyn TranslationEnginePort>,
        "en",
        "zh",
    );

    let mut update = TranscriptUpdate {
        remove_ids: Vec::new(),
        upsert_segments: vec![make_segment("seg-timeout", "Timeout test text", true)],
    };
    coordinator.enrich_update(&mut update).await;
    assert_eq!(update.upsert_segments[0].draft_translation, None);
}

#[tokio::test]
async fn test_final_translation_enrichment_broadcast_to_active_consumer() {
    let factory = Arc::new(TestFactory::default());
    let translation_engine = Arc::new(MockTranslationEngine::new());
    let translation_coord = Arc::new(
        StreamingTranslationCoordinator::new(translation_engine, "en", "zh").with_debounce(50, 2),
    );

    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        Arc::clone(&factory) as Arc<dyn StreamingAsrFactoryPort>,
        Arc::new(NoopAsrRuntimeObserver),
        Some(translation_coord),
    );

    let observer = Arc::new(RecordingObserver::default());
    let sub = coordinator
        .acquire(
            "consumer-1",
            LiveSourceEpoch::new("src-1", 1),
            0,
            LiveInputTransform::default(),
            sample_request(),
            Arc::clone(&observer) as Arc<dyn AsrRuntimeObserver>,
        )
        .await
        .expect("subscription should succeed");

    let session = {
        let sessions = factory.sessions.lock().unwrap();
        Arc::clone(sessions.get(&sub.pipeline_id).expect("session exists"))
    };

    // Emit a final segment
    session.emit("I like to read books every day.", 3.0, true);
    tokio::time::sleep(Duration::from_millis(100)).await;

    let updates = observer.updates.lock().unwrap().clone();
    assert!(
        updates.len() >= 2,
        "expected at least 2 updates (immediate + enrichment), got {}",
        updates.len()
    );

    // First update is immediate ASR (no translation yet)
    let first = &updates[0];
    assert_eq!(first.stage, "final");
    assert_eq!(first.update.upsert_segments[0].translation, None);

    // Second update is enrichment broadcast
    let enriched = &updates[1];
    assert_eq!(enriched.stage, "enrichment");
    assert_eq!(
        enriched.update.upsert_segments[0].translation,
        Some("我喜欢每天看书。".into())
    );
}

#[tokio::test]
async fn test_final_translation_with_timeline_normalization() {
    let factory = Arc::new(TestFactory::default());
    let translation_engine = Arc::new(MockTranslationEngine::new());
    let translation_coord = Arc::new(
        StreamingTranslationCoordinator::new(translation_engine, "en", "zh").with_debounce(50, 2),
    );

    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        Arc::clone(&factory) as Arc<dyn StreamingAsrFactoryPort>,
        Arc::new(NoopAsrRuntimeObserver),
        Some(translation_coord),
    );

    let mut request = sample_request();
    request.normalization_options.enable_timeline = true;

    let observer = Arc::new(RecordingObserver::default());
    let sub = coordinator
        .acquire(
            "consumer-1",
            LiveSourceEpoch::new("src-1", 1),
            0,
            LiveInputTransform::default(),
            request,
            Arc::clone(&observer) as Arc<dyn AsrRuntimeObserver>,
        )
        .await
        .expect("subscription should succeed");

    let session = {
        let sessions = factory.sessions.lock().unwrap();
        Arc::clone(sessions.get(&sub.pipeline_id).expect("session exists"))
    };

    // Emit a multi-sentence final segment
    session.emit("I like to read books. It is very fun.", 3.0, true);
    tokio::time::sleep(Duration::from_millis(100)).await;

    let updates = observer.updates.lock().unwrap().clone();
    assert!(
        updates.len() >= 2,
        "expected at least 2 updates (immediate + enrichment), got {}",
        updates.len()
    );

    // 1. Immediate broadcast splits the segment into timeline-0 for subsequent sentences
    let imm = &updates[0];
    assert_eq!(imm.stage, "final");
    let segment_ids: Vec<String> = imm
        .update
        .upsert_segments
        .iter()
        .map(|s| s.id.clone())
        .collect();
    assert!(
        segment_ids.iter().any(|id| id.starts_with("timeline-")),
        "immediate broadcast should have generated a timeline id, got {:?}",
        segment_ids
    );

    // 2. Background enrichment broadcast delivers translations for both split segments without generating duplicate timeline-1 IDs
    let enriched = &updates[1];
    assert_eq!(enriched.stage, "enrichment");
    assert_eq!(
        enriched.update.upsert_segments.len(),
        2,
        "expected enrichment for both split segments, got {:?}",
        enriched.update.upsert_segments
    );
    let enriched_ids: Vec<String> = enriched
        .update
        .upsert_segments
        .iter()
        .map(|s| s.id.clone())
        .collect();
    assert!(
        enriched_ids.iter().any(|id| id.starts_with("timeline-")),
        "enrichment broadcast should include the split timeline segment, got {:?}",
        enriched_ids
    );
    for seg in &enriched.update.upsert_segments {
        assert!(
            seg.translation.is_some(),
            "segment {} should be translated",
            seg.id
        );
        assert_ne!(
            seg.text, "I like to read books. It is very fun.",
            "segment {} text should not be overwritten with unsplit sentence",
            seg.id
        );
    }

    // Ensure both updates share the same timeline ID (timeline-0) and no duplicate (e.g. timeline-1) was generated
    let mut timeline_ids = Vec::new();
    for u in &updates {
        for s in &u.update.upsert_segments {
            if s.id.starts_with("timeline-") {
                timeline_ids.push(s.id.clone());
            }
        }
    }
    assert!(
        timeline_ids.iter().all(|id| id == "timeline-0"),
        "all timeline ids should be timeline-0, got {:?}",
        timeline_ids
    );
    assert!(
        !timeline_ids.iter().any(|id| id == "timeline-1"),
        "enrichment must not generate duplicate timeline-1 id"
    );
}

struct MockOnlineTranslationEngine {
    call_count: Mutex<usize>,
}

/// Online engine that takes its full per-segment ceiling, to pin the drain barrier above it.
struct SlowOnlineTranslationEngine {
    delay: Duration,
}

#[async_trait]
impl TranslationEnginePort for SlowOnlineTranslationEngine {
    async fn translate(
        &self,
        text: &str,
        _source_lang: &str,
        _target_lang: &str,
    ) -> Result<String, TranslationPortError> {
        tokio::time::sleep(self.delay).await;
        Ok(format!("在线译:[{text}]"))
    }

    fn engine_kind(&self) -> TranslationEngineKind {
        TranslationEngineKind::Online
    }
}

#[async_trait]
impl TranslationEnginePort for MockOnlineTranslationEngine {
    async fn translate(
        &self,
        text: &str,
        _source_lang: &str,
        _target_lang: &str,
    ) -> Result<String, TranslationPortError> {
        *self.call_count.lock().unwrap() += 1;
        Ok(format!("在线译:[{text}]"))
    }

    fn engine_kind(&self) -> TranslationEngineKind {
        TranslationEngineKind::Online
    }
}

#[tokio::test]
async fn test_online_streaming_translation_skips_draft_and_translates_final() {
    let engine = Arc::new(MockOnlineTranslationEngine {
        call_count: Mutex::new(0),
    });
    let coordinator =
        StreamingTranslationCoordinator::new(engine.clone(), "en", "zh").with_debounce(50, 1);

    // 1. Send draft update (is_final = false)
    let mut draft_update = TranscriptUpdate {
        upsert_segments: vec![make_segment("seg-1", "Hello world", false)],
        remove_ids: vec![],
    };
    coordinator.enrich_update(&mut draft_update).await;
    // Draft segment must NOT have triggered online translation
    assert_eq!(*engine.call_count.lock().unwrap(), 0);
    assert_eq!(draft_update.upsert_segments[0].translation, None);

    // 2. Send final update (is_final = true)
    let mut final_update = TranscriptUpdate {
        upsert_segments: vec![make_segment("seg-1", "Hello world.", true)],
        remove_ids: vec![],
    };
    coordinator.enrich_update(&mut final_update).await;
    // Finalized segment MUST trigger online translation
    assert_eq!(*engine.call_count.lock().unwrap(), 1);
    assert_eq!(
        final_update.upsert_segments[0].translation.as_deref(),
        Some("在线译:[Hello world.]")
    );
}

#[tokio::test]
async fn external_translation_is_scoped_to_the_subscription() {
    let factory = Arc::new(TestFactory::default());
    let engine = Arc::new(MockTranslationEngine::new());
    let translator = Arc::new(
        StreamingTranslationCoordinator::new(engine.clone(), "en", "zh").with_debounce(0, 1),
    );
    let coordinator = LiveTranscriptionCoordinator::with_optional_translation(
        factory.clone(),
        Arc::new(NoopAsrRuntimeObserver),
        Some(translator.clone()),
    );
    let record = Arc::new(RecordingObserver::default());
    let caption = Arc::new(RecordingObserver::default());
    let source = LiveSourceEpoch::new("shared", 1);
    let sub = coordinator
        .acquire_with_translation_policy(
            "record",
            source.clone(),
            0,
            LiveInputTransform::default(),
            sample_request(),
            record.clone(),
            true,
        )
        .await
        .unwrap();
    let session = factory.sessions.lock().unwrap()[&sub.pipeline_id].clone();
    session.emit("I like to", 1.0, false);
    session.emit("I like to read books", 2.0, true);
    tokio::time::timeout(Duration::from_secs(2), async {
        while record.updates.lock().unwrap().len() < 2 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let catchup = record
        .updates
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .update
        .upsert_segments
        .clone();
    coordinator
        .enqueue_translation_catchup(Some("record"), translator, catchup)
        .await;
    tokio::task::yield_now().await;
    assert_eq!(engine.call_count(), 0);
    let shared = coordinator
        .acquire(
            "caption",
            source,
            0,
            LiveInputTransform::default(),
            sample_request(),
            caption.clone(),
        )
        .await
        .unwrap();
    assert!(shared.shared);
    session.emit("I like to", 3.0, false);
    tokio::time::timeout(Duration::from_secs(2), async {
        while caption.updates.lock().unwrap().len() < 2 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    session.emit("I like to read books every day.", 4.0, true);
    tokio::time::timeout(Duration::from_secs(2), async {
        while caption.updates.lock().unwrap().len() < 4 || record.updates.lock().unwrap().len() < 4
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(engine.call_count(), 2);
    let updates = record.updates.lock().unwrap();
    assert_eq!(updates.len(), 4);
    assert!(
        updates
            .iter()
            .flat_map(|event| &event.update.upsert_segments)
            .all(|segment| segment.translation.is_none() && segment.draft_translation.is_none())
    );
}
