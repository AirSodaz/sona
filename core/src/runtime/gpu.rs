use serde::{Deserialize, Serialize};
#[cfg(feature = "specta")]
use specta::Type;

use super::error::RuntimeValidationError;

pub const DEFAULT_GPU_ACCELERATION: &str = "auto";
pub const GPU_ACCELERATION_VALUES: &[&str] = &["auto", "cpu", "vulkan", "metal", "cuda"];

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct EngineGpuBackends {
    pub cuda: bool,
    pub vulkan: bool,
    pub metal: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct GpuBackendCapabilities {
    pub cuda: bool,
    pub vulkan: bool,
    pub metal: bool,
    pub llama_cpp: EngineGpuBackends,
    pub onnx: EngineGpuBackends,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct RuntimeGpuCapabilities {
    pub os: String,
    pub arch: String,
    pub backends: GpuBackendCapabilities,
}

impl GpuBackendCapabilities {
    pub fn any_available(&self) -> bool {
        self.cuda || self.vulkan || self.metal
    }

    pub fn supports_mode(&self, mode: &str) -> bool {
        let normalized = mode.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "" | "auto" | "directml" => self.any_available(),
            "cpu" => true,
            "cuda" => self.cuda,
            "vulkan" => self.vulkan,
            "metal" | "coreml" => self.metal,
            _ => false,
        }
    }
}

pub fn resolve_gpu_acceleration(
    value: Option<String>,
) -> Result<Option<String>, RuntimeValidationError> {
    let normalized = value
        .as_deref()
        .map(str::trim)
        .filter(|trimmed| !trimmed.is_empty())
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| DEFAULT_GPU_ACCELERATION.to_string());

    let mapped = match normalized.as_str() {
        "coreml" => "metal",
        "directml" => "auto",
        other => other,
    };

    if GPU_ACCELERATION_VALUES.contains(&mapped) {
        Ok(Some(mapped.to_string()))
    } else {
        Err(RuntimeValidationError::new(
            "gpu_acceleration",
            format!(
                "gpu_acceleration must be one of {}.",
                GPU_ACCELERATION_VALUES.join(", ")
            ),
        ))
    }
}
