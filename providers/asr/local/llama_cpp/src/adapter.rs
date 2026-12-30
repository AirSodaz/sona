use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use sona_core::ports::asr::{
    BatchTranscriberPort, EngineCapabilities, LocalAsrAdapter, LocalAsrEngine,
    StreamingAsrFactoryPort,
};
use sona_core::ports::punctuation::PunctuationEngineSet;
use sona_core::ports::vad::VadEngineSet;

use crate::batch::{LlamaBatchAsrAdapter, gpu_backend_available};
use crate::streaming::{
    LlamaCppStreamingFactory, PreparedLlamaLiveLeases, replace_prepared_live_and_prune,
};

/// Provider facade for the llama.cpp local ASR engine (Qwen3-ASR batch and pseudo-streaming inference).
#[derive(Clone)]
pub struct LlamaCppAdapter {
    vad_engines: VadEngineSet,
    punct_engines: PunctuationEngineSet,
    prepared_live: Arc<Mutex<PreparedLlamaLiveLeases>>,
    keep_live_resident: Arc<AtomicBool>,
}

impl Default for LlamaCppAdapter {
    fn default() -> Self {
        Self::new(VadEngineSet::empty(), PunctuationEngineSet::empty())
    }
}

impl LlamaCppAdapter {
    pub fn new(vad_engines: VadEngineSet, punct_engines: PunctuationEngineSet) -> Self {
        Self {
            vad_engines,
            punct_engines,
            prepared_live: Arc::new(Mutex::new(PreparedLlamaLiveLeases::default())),
            keep_live_resident: Arc::new(AtomicBool::new(true)),
        }
    }
}

impl LocalAsrAdapter for LlamaCppAdapter {
    fn engine(&self) -> LocalAsrEngine {
        LocalAsrEngine::LlamaCpp
    }

    fn capabilities(&self) -> EngineCapabilities {
        // Qwen3-ASR consumes hotwords through its trained system-message
        // context. The GPU bit reflects the backends that passed isolated discovery.
        let mut capabilities = EngineCapabilities::BATCH
            | EngineCapabilities::STREAMING
            | EngineCapabilities::HOTWORDS;
        if gpu_backend_available() {
            capabilities |= EngineCapabilities::GPU;
        }
        capabilities
    }

    fn batch_transcriber(&self) -> Arc<dyn BatchTranscriberPort> {
        Arc::new(LlamaBatchAsrAdapter::new(
            self.vad_engines.clone(),
            self.punct_engines.clone(),
        ))
    }

    fn streaming_factory(&self) -> Option<Arc<dyn StreamingAsrFactoryPort>> {
        Some(Arc::new(LlamaCppStreamingFactory::with_prepared_live(
            self.vad_engines.clone(),
            self.punct_engines.clone(),
            Arc::clone(&self.prepared_live),
            Arc::clone(&self.keep_live_resident),
        )))
    }

    fn prune_idle_resources<'a>(
        &'a self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        let prepared_live = Arc::clone(&self.prepared_live);
        let vad_engines = self.vad_engines.clone();
        Box::pin(async move {
            let _ = tokio::task::spawn_blocking(move || {
                let old = {
                    let mut guard = prepared_live.lock().unwrap_or_else(|e| e.into_inner());
                    std::mem::take(&mut *guard)
                };
                drop(old);
                crate::batch::prune_idle_llama_models();
                vad_engines.prune_idle(None);
            })
            .await;
        })
    }

    fn release_prepared_live_resources<'a>(
        &'a self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        let prepared_live = Arc::clone(&self.prepared_live);
        let vad_engines = self.vad_engines.clone();
        Box::pin(async move {
            let _ = tokio::task::spawn_blocking(move || {
                replace_prepared_live_and_prune(
                    &prepared_live,
                    &vad_engines,
                    PreparedLlamaLiveLeases::default(),
                );
            })
            .await;
        })
    }

    fn set_live_residency(&self, keep_resident: bool) {
        self.keep_live_resident
            .store(keep_resident, Ordering::Release);
    }

    fn clear_prepared_live_leases<'a>(
        &'a self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        let prepared_live = Arc::clone(&self.prepared_live);
        Box::pin(async move {
            let _ = tokio::task::spawn_blocking(move || {
                let old = {
                    let mut guard = prepared_live.lock().unwrap_or_else(|e| e.into_inner());
                    std::mem::take(&mut *guard)
                };
                drop(old);
            })
            .await;
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn llama_adapter_capabilities_and_streaming() {
        let adapter = LlamaCppAdapter::default();

        assert_eq!(adapter.engine(), LocalAsrEngine::LlamaCpp);
        let mut expected = EngineCapabilities::BATCH
            | EngineCapabilities::STREAMING
            | EngineCapabilities::HOTWORDS;
        if gpu_backend_available() {
            expected |= EngineCapabilities::GPU;
        }
        assert_eq!(adapter.capabilities(), expected);
        assert!(adapter.streaming_factory().is_some());
    }
}
