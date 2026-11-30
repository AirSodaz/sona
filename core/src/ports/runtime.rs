use std::path::Path;

use async_trait::async_trait;

use crate::models::preset_models::ModelCatalogSnapshot;
use crate::runtime::gpu::GpuBackendCapabilities;
use crate::transcription::runtime::{BatchTranscribeOptions, BatchTranscribePlan};

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum RuntimeCapabilityError {
    #[error("Model catalog discovery failed: {reason}")]
    ModelCatalog { reason: String },
    #[error("Batch transcription plan resolution failed: {reason}")]
    BatchPlan { reason: String },
}

#[async_trait]
pub trait MediaValidatorPort: Send + Sync {
    async fn is_valid_media_file(&self, path: &Path) -> bool;
}

#[async_trait]
pub trait GpuAvailabilityPort: Send + Sync {
    async fn is_gpu_available(&self) -> bool;

    async fn gpu_backend_capabilities(&self) -> GpuBackendCapabilities {
        let available = self.is_gpu_available().await;
        GpuBackendCapabilities {
            cuda: false,
            vulkan: available && !cfg!(target_os = "macos"),
            metal: available && cfg!(target_os = "macos"),
            ..Default::default()
        }
    }
}

pub trait ModelCatalogPort: Send + Sync {
    fn build_model_catalog_snapshot(
        &self,
        models_dir: &Path,
    ) -> Result<ModelCatalogSnapshot, RuntimeCapabilityError>;
}

pub trait BatchTranscribePlanPort: Send + Sync {
    fn resolve_batch_transcribe_plan(
        &self,
        options: BatchTranscribeOptions,
    ) -> Result<BatchTranscribePlan, RuntimeCapabilityError>;
}
