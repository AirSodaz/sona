//! TranslationEnginePort adapter implementation for ONNX NMT.

use crate::model::OnnxNmtModel;
use async_trait::async_trait;
use parking_lot::RwLock;
use sona_core::ports::translation::{
    TranslationEngineKind, TranslationEnginePort, TranslationPortError,
};
use std::path::PathBuf;
use std::sync::Arc;

pub type GpuAccelerationProvider = Arc<dyn Fn() -> Option<String> + Send + Sync>;

pub struct OnnxNmtAdapter {
    model: Arc<RwLock<Option<OnnxNmtModel>>>,
    model_dir: Option<PathBuf>,
    num_threads: i32,
    gpu_acceleration_provider: Option<GpuAccelerationProvider>,
}

impl OnnxNmtAdapter {
    pub fn new(model_dir: Option<PathBuf>, num_threads: i32) -> Self {
        Self {
            model: Arc::new(RwLock::new(None)),
            model_dir,
            num_threads,
            gpu_acceleration_provider: None,
        }
    }

    pub fn with_gpu_acceleration_provider(
        mut self,
        provider: Option<GpuAccelerationProvider>,
    ) -> Self {
        self.gpu_acceleration_provider = provider;
        self
    }

    pub fn with_gpu_acceleration(mut self, gpu_acceleration: impl Into<String>) -> Self {
        let mode = gpu_acceleration.into();
        self.gpu_acceleration_provider = Some(Arc::new(move || Some(mode.clone())));
        self
    }

    pub fn with_model(model: OnnxNmtModel) -> Self {
        Self {
            model: Arc::new(RwLock::new(Some(model))),
            model_dir: None,
            num_threads: 2,
            gpu_acceleration_provider: None,
        }
    }

    fn configured_gpu_acceleration(&self) -> Option<String> {
        self.gpu_acceleration_provider
            .as_ref()
            .and_then(|provider| provider())
    }

    /// Returns the execution provider actually bound by the loaded model (`"cuda"` or `"cpu"`).
    pub fn execution_provider(&self) -> &'static str {
        self.model
            .read()
            .as_ref()
            .map(OnnxNmtModel::execution_provider)
            .unwrap_or("cpu")
    }

    pub fn ensure_loaded(&self) -> Result<(), TranslationPortError> {
        {
            let read = self.model.read();
            if read.is_some() {
                return Ok(());
            }
        }

        let Some(dir) = &self.model_dir else {
            return Err(TranslationPortError::model_not_ready(
                "No model directory configured",
            ));
        };

        let mut write = self.model.write();
        if write.is_some() {
            return Ok(());
        }

        let gpu_accel = self.configured_gpu_acceleration();
        let loaded = OnnxNmtModel::load_with_gpu(dir, self.num_threads, gpu_accel.as_deref())?;
        *write = Some(loaded);
        Ok(())
    }
}

#[async_trait]
impl TranslationEnginePort for OnnxNmtAdapter {
    async fn translate(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<String, TranslationPortError> {
        let src = source_lang.trim();
        let tgt = target_lang.trim();
        if src.is_empty() || tgt.is_empty() {
            return Err(TranslationPortError::invalid_language(
                "Source and target languages cannot be empty",
            ));
        }

        let trimmed = text.trim();
        if trimmed.is_empty() || src.eq_ignore_ascii_case(tgt) {
            return Ok(trimmed.to_string());
        }

        let text = text.to_string();
        let model_arc = Arc::clone(&self.model);
        let model_dir = self.model_dir.clone();
        let num_threads = self.num_threads;
        let gpu_accel = self.configured_gpu_acceleration();

        tokio::task::spawn_blocking(move || {
            {
                let read = model_arc.read();
                if read.is_none() {
                    drop(read);
                    let Some(dir) = &model_dir else {
                        return Err(TranslationPortError::model_not_ready(
                            "No model directory configured",
                        ));
                    };
                    let mut write = model_arc.write();
                    if write.is_none() {
                        let loaded =
                            OnnxNmtModel::load_with_gpu(dir, num_threads, gpu_accel.as_deref())?;
                        *write = Some(loaded);
                    }
                }
            }
            let cuda_error = {
                let read = model_arc.read();
                let model = read.as_ref().ok_or_else(|| {
                    TranslationPortError::model_not_ready("ONNX NMT model is not loaded")
                })?;
                match model.translate(&text) {
                    Ok(translated) => return Ok(translated),
                    Err(error)
                        if model.execution_provider() == "cuda"
                            && crate::model::allows_runtime_cpu_fallback(gpu_accel.as_deref())
                            && model_dir.is_some() =>
                    {
                        error
                    }
                    Err(error) => return Err(error),
                }
            };

            let Some(dir) = &model_dir else {
                return Err(cuda_error);
            };
            log::warn!(
                "[onnx-nmt] CUDA translation failed for {}; reloading on CPU and retrying: {cuda_error}",
                dir.display()
            );
            let mut write = model_arc.write();
            if write
                .as_ref()
                .is_none_or(|model| model.execution_provider() == "cuda")
            {
                let cpu_model = OnnxNmtModel::load_with_gpu(dir, num_threads, Some("cpu"))?;
                *write = Some(cpu_model);
            }
            let model = write.as_ref().ok_or_else(|| {
                TranslationPortError::model_not_ready("ONNX NMT model is not loaded")
            })?;
            model.translate(&text)
        })
        .await
        .map_err(|e| TranslationPortError::engine_failed(e.to_string()))?
    }

    fn engine_kind(&self) -> TranslationEngineKind {
        TranslationEngineKind::OnnxNmt
    }
}
