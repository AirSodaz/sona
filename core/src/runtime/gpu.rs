use serde::{Deserialize, Serialize};
#[cfg(feature = "specta")]
use specta::Type;

use super::error::RuntimeValidationError;

pub const DEFAULT_GPU_ACCELERATION: &str = "auto";
pub const GPU_ACCELERATION_VALUES: &[&str] = &["auto", "cpu", "vulkan", "metal", "cuda"];

/// Structured reason why Vulkan GPU acceleration is unavailable on this runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "snake_case")]
pub enum VulkanUnavailableReason {
    /// This build does not include the llama.cpp Vulkan backend.
    NotCompiled,
    /// Vulkan was disabled via `GGML_DISABLE_VULKAN`.
    DisabledByEnv,
    /// System Vulkan loader (`vulkan-1.dll` / `libvulkan.so.1`) could not be loaded.
    LoaderMissing,
    /// System Vulkan loader lacks Vulkan 1.2 support or required entry points (e.g. `vkGetPhysicalDeviceFeatures2`).
    LoaderTooOld,
    /// Bundled `ggml-vulkan` backend module is missing from the runtime directory.
    BackendLibraryMissing,
    /// Out-of-process Vulkan probe crashed (likely an incompatible or unstable GPU driver).
    ProbeCrashed,
    /// Out-of-process Vulkan probe exceeded its startup timeout.
    ProbeTimedOut,
    /// Vulkan loader initialized cleanly, but no compatible Vulkan GPU device was found.
    NoCompatibleDevice,
    /// `ggml-vulkan` failed to load or register after pre-flight checks passed.
    LoadFailed,
}

impl VulkanUnavailableReason {
    pub const fn summary(&self) -> &'static str {
        match self {
            Self::NotCompiled => "Vulkan backend is not included in this build",
            Self::DisabledByEnv => "Vulkan backend is disabled by GGML_DISABLE_VULKAN",
            Self::LoaderMissing => {
                "Vulkan system loader (vulkan-1.dll / libvulkan.so.1) was not found"
            }
            Self::LoaderTooOld => {
                "Installed GPU driver / Vulkan loader is older than Vulkan 1.2 (missing vkGetPhysicalDeviceFeatures2 or Vulkan 1.2 API)"
            }
            Self::BackendLibraryMissing => "Bundled ggml-vulkan runtime library was not found",
            Self::ProbeCrashed => {
                "Vulkan probe exited abnormally (incompatible or unstable GPU driver)"
            }
            Self::ProbeTimedOut => "Vulkan probe timed out while querying the GPU driver",
            Self::NoCompatibleDevice => "No compatible Vulkan 1.2 GPU device was detected",
            Self::LoadFailed => "Failed to load the ggml-vulkan backend",
        }
    }
}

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
    /// Whether an NVIDIA GPU is present, even when the optional CUDA runtime addon is absent.
    #[serde(default)]
    pub nvidia_gpu_detected: bool,
    /// Why Vulkan is unavailable when `vulkan` is `false`, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vulkan_unavailable_reason: Option<VulkanUnavailableReason>,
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

#[cfg(not(target_os = "macos"))]
const NVIDIA_PROBE_NEGATIVE_TTL: std::time::Duration = std::time::Duration::from_secs(10);

#[cfg(not(target_os = "macos"))]
static NVIDIA_GPU_CACHE: std::sync::LazyLock<std::sync::Mutex<Option<(bool, std::time::Instant)>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(None));

/// Clears the cached result of [`has_nvidia_gpu`] so the next check re-probes the driver.
pub fn invalidate_nvidia_gpu_cache() {
    #[cfg(not(target_os = "macos"))]
    if let Ok(mut guard) = NVIDIA_GPU_CACHE.lock() {
        *guard = None;
    }
}

#[cfg(not(target_os = "macos"))]
fn run_nvidia_smi(binary: &std::path::Path) -> bool {
    let mut command = std::process::Command::new(binary);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(not(target_os = "macos"))]
fn probe_nvidia_gpu() -> bool {
    if run_nvidia_smi(std::path::Path::new("nvidia-smi")) {
        return true;
    }

    #[cfg(target_os = "windows")]
    {
        let mut candidates = Vec::new();
        if let Some(root) = std::env::var_os("SystemRoot") {
            candidates.push(
                std::path::PathBuf::from(root)
                    .join("System32")
                    .join("nvidia-smi.exe"),
            );
        }
        if let Some(prog_files) = std::env::var_os("ProgramFiles") {
            candidates.push(
                std::path::PathBuf::from(prog_files)
                    .join("NVIDIA Corporation")
                    .join("NVSMI")
                    .join("nvidia-smi.exe"),
            );
        }
        for path in candidates {
            if path.is_file() && run_nvidia_smi(&path) {
                return true;
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        for path in ["/usr/bin/nvidia-smi", "/usr/local/nvidia/bin/nvidia-smi"] {
            let candidate = std::path::Path::new(path);
            if candidate.is_file() && run_nvidia_smi(candidate) {
                return true;
            }
        }
    }

    false
}

pub fn has_nvidia_gpu() -> bool {
    #[cfg(target_os = "macos")]
    {
        false
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Ok(guard) = NVIDIA_GPU_CACHE.lock()
            && let Some((detected, checked_at)) = *guard
            && (detected || checked_at.elapsed() < NVIDIA_PROBE_NEGATIVE_TTL)
        {
            return detected;
        }
        let detected = probe_nvidia_gpu();
        if let Ok(mut guard) = NVIDIA_GPU_CACHE.lock() {
            *guard = Some((detected, std::time::Instant::now()));
        }
        detected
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
