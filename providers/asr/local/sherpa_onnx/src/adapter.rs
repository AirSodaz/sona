use std::sync::Arc;

use async_trait::async_trait;
use sona_core::ports::asr::{
    AsrPortError, AsrRuntimeObserver, AsrStreamingSession, BatchTranscriberPort,
    EngineCapabilities, LocalAsrAdapter, LocalAsrEngine, LocalSherpaStreamingRequest,
    StreamingAsrFactoryPort, StreamingInferenceSpec,
};

use crate::batch::LocalBatchAsrAdapter;
use crate::runtime::RecognizerPool;
use crate::streaming::{create_streaming_session, prepare_streaming_resources};
use sona_core::ports::punctuation::PunctuationEngineSet;
use sona_core::ports::vad::VadEngineSet;

/// Provider facade for the sherpa-onnx local ASR engine.
///
/// Wraps the engine's batch transcriber and streaming session factory behind
/// the engine-neutral [`LocalAsrAdapter`] contract so hosts can compose this
/// engine without importing sherpa-specific types.
#[derive(Clone)]
pub struct SherpaOnnxAdapter {
    recognizer_pool: RecognizerPool,
    vad_engines: VadEngineSet,
    punct_engines: PunctuationEngineSet,
}

impl SherpaOnnxAdapter {
    pub fn new(
        recognizer_pool: RecognizerPool,
        vad_engines: VadEngineSet,
        punct_engines: PunctuationEngineSet,
    ) -> Self {
        if let Ok(mut vads) = recognizer_pool.vad_engines.try_lock() {
            *vads = Some(vad_engines.clone());
        }
        Self {
            recognizer_pool,
            vad_engines,
            punct_engines,
        }
    }
}

impl Default for SherpaOnnxAdapter {
    fn default() -> Self {
        Self::new(
            RecognizerPool::default(),
            VadEngineSet::empty(),
            PunctuationEngineSet::empty(),
        )
    }
}

impl LocalAsrAdapter for SherpaOnnxAdapter {
    fn engine(&self) -> LocalAsrEngine {
        LocalAsrEngine::SherpaOnnx
    }

    fn capabilities(&self) -> EngineCapabilities {
        let mut caps = EngineCapabilities::BATCH
            | EngineCapabilities::STREAMING
            | EngineCapabilities::SPEAKER
            | EngineCapabilities::PUNCTUATION
            | EngineCapabilities::HOTWORDS;
        if crate::gpu::cuda_runtime_available() {
            caps |= EngineCapabilities::GPU;
        }
        caps
    }

    fn batch_transcriber(&self) -> Arc<dyn BatchTranscriberPort> {
        Arc::new(LocalBatchAsrAdapter::new(
            self.vad_engines.clone(),
            self.punct_engines.clone(),
        ))
    }

    fn streaming_factory(&self) -> Option<Arc<dyn StreamingAsrFactoryPort>> {
        Some(Arc::new(SherpaOnnxStreamingFactory {
            recognizer_pool: self.recognizer_pool.clone(),
            vad_engines: self.vad_engines.clone(),
            punct_engines: self.punct_engines.clone(),
        }))
    }

    fn prune_idle_resources<'a>(
        &'a self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        let pool = self.recognizer_pool.clone();
        Box::pin(async move {
            pool.prune_all_idle().await;
        })
    }

    fn release_prepared_live_resources<'a>(
        &'a self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        let pool = self.recognizer_pool.clone();
        Box::pin(async move {
            pool.release_prepared_live_resources().await;
        })
    }

    fn set_live_residency(&self, keep_resident: bool) {
        self.recognizer_pool.set_live_residency(keep_resident);
    }

    fn clear_prepared_live_leases<'a>(
        &'a self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        let pool = self.recognizer_pool.clone();
        Box::pin(async move {
            pool.clear_prepared_live_leases().await;
        })
    }
}

#[derive(Clone)]
struct SherpaOnnxStreamingFactory {
    recognizer_pool: RecognizerPool,
    vad_engines: VadEngineSet,
    punct_engines: PunctuationEngineSet,
}

#[async_trait]
impl StreamingAsrFactoryPort for SherpaOnnxStreamingFactory {
    async fn prepare(&self, spec: &StreamingInferenceSpec) -> Result<(), AsrPortError> {
        let request = spec.engine_request();
        let request =
            LocalSherpaStreamingRequest::from_local_sherpa_request("prepare".to_string(), request)?;
        self.recognizer_pool
            .set_vad_engines(self.vad_engines.clone())
            .await;
        prepare_streaming_resources(
            self.recognizer_pool.clone(),
            self.vad_engines.clone(),
            self.punct_engines.clone(),
            &request,
        )
        .await
    }

    async fn create(
        &self,
        pipeline_id: &str,
        spec: &StreamingInferenceSpec,
        observer: Arc<dyn AsrRuntimeObserver>,
    ) -> Result<Arc<dyn AsrStreamingSession>, AsrPortError> {
        let request = spec.engine_request();
        let request = LocalSherpaStreamingRequest::from_local_sherpa_request(
            pipeline_id.to_string(),
            request,
        )?;
        create_streaming_session(
            self.recognizer_pool.clone(),
            self.vad_engines.clone(),
            self.punct_engines.clone(),
            request,
            observer,
        )
        .await
        .map(|session| session as Arc<dyn AsrStreamingSession>)
    }
}
