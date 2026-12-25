#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuFallbackNotice {
    pub from_provider: String,
    pub to_provider: String,
    pub error: String,
}

impl GpuFallbackNotice {
    pub fn new(
        from_provider: impl Into<String>,
        to_provider: impl Into<String>,
        error: impl Into<String>,
    ) -> Self {
        Self {
            from_provider: from_provider.into(),
            to_provider: to_provider.into(),
            error: error.into(),
        }
    }

    pub fn cpu_fallback(from_provider: impl Into<String>, error: impl Into<String>) -> Self {
        Self::new(from_provider, "cpu", error)
    }
}

pub use sona_core::models::config::is_int8_model;

/// Target execution environment parameters for resolving hardware acceleration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformEnv {
    pub is_windows: bool,
    pub is_macos: bool,
    pub cuda_available: bool,
}

impl PlatformEnv {
    pub fn current(cuda_available: bool) -> Self {
        let is_windows = cfg!(target_os = "windows");
        let is_macos = cfg!(target_os = "macos");
        Self {
            is_windows,
            is_macos,
            cuda_available: if is_macos { false } else { cuda_available },
        }
    }

    pub const fn new(is_windows: bool, is_macos: bool, cuda_available: bool) -> Self {
        Self {
            is_windows,
            is_macos,
            cuda_available,
        }
    }

    pub const fn macos() -> Self {
        Self {
            is_windows: false,
            is_macos: true,
            cuda_available: false,
        }
    }

    pub const fn windows(cuda_available: bool) -> Self {
        Self {
            is_windows: true,
            is_macos: false,
            cuda_available,
        }
    }

    pub const fn linux(cuda_available: bool) -> Self {
        Self {
            is_windows: false,
            is_macos: false,
            cuda_available,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuAccelerationPlan {
    providers: Vec<Option<String>>,
    auto_cpu_fallback: bool,
}

impl GpuAccelerationPlan {
    pub async fn for_current_platform(gpu_acceleration: Option<&str>, is_int8: bool) -> Self {
        #[cfg(target_os = "macos")]
        let env = PlatformEnv::macos();
        #[cfg(not(target_os = "macos"))]
        let env = {
            let cuda_available = check_gpu_availability().await.unwrap_or(false);
            PlatformEnv::current(cuda_available)
        };
        Self::for_platform(gpu_acceleration, env, is_int8)
    }

    pub fn for_platform(gpu_acceleration: Option<&str>, env: PlatformEnv, is_int8: bool) -> Self {
        let normalized =
            sona_core::runtime::gpu::resolve_gpu_acceleration(gpu_acceleration.map(str::to_string))
                .ok()
                .flatten()
                .unwrap_or_else(|| {
                    gpu_acceleration
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                        .map(str::to_ascii_lowercase)
                        .unwrap_or_else(|| "auto".to_string())
                });
        let gpu = normalized.as_str();

        // Rule 1: On macOS, sherpa-onnx strictly uses CPU.
        if env.is_macos {
            if gpu != "auto" && gpu != "cpu" {
                log::warn!(
                    "[sherpa-onnx] GPU backend '{gpu}' is not supported on macOS; falling back to CPU."
                );
            }
            return Self {
                providers: vec![Some("cpu".to_string())],
                auto_cpu_fallback: false,
            };
        }

        // Rule 2: On non-macOS platforms:
        // Handle explicit acceleration requests with warnings and automatic CPU fallback.
        if gpu != "auto" {
            match gpu {
                "cuda" => {
                    // CUDA acceleration excludes INT8 models (CPU is optimized for INT8)
                    if is_int8 {
                        log::warn!(
                            "[sherpa-onnx] Explicit CUDA acceleration requested for an INT8 quantized model; INT8 models run on CPU."
                        );
                        return Self {
                            providers: vec![Some("cpu".to_string())],
                            auto_cpu_fallback: false,
                        };
                    }
                    if !env.cuda_available {
                        log::warn!(
                            "[sherpa-onnx] Explicit CUDA acceleration requested, but the CUDA runtime or NVIDIA GPU is unavailable; falling back to CPU."
                        );
                        return Self {
                            providers: vec![Some("cpu".to_string())],
                            auto_cpu_fallback: false,
                        };
                    }
                    return Self {
                        providers: vec![Some("cuda".to_string()), Some("cpu".to_string())],
                        auto_cpu_fallback: true,
                    };
                }
                // Metal and Vulkan target other execution engines, so Sherpa falls back to CPU with a warning.
                "metal" | "vulkan" => {
                    log::warn!(
                        "[sherpa-onnx] GPU backend '{gpu}' is not supported by sherpa-onnx; falling back to CPU."
                    );
                    return Self {
                        providers: vec![Some("cpu".to_string())],
                        auto_cpu_fallback: false,
                    };
                }
                "cpu" => {
                    return Self {
                        providers: vec![Some("cpu".to_string())],
                        auto_cpu_fallback: false,
                    };
                }
                other => {
                    log::warn!(
                        "[sherpa-onnx] Unrecognized gpu_acceleration '{other}'; falling back to CPU."
                    );
                    return Self {
                        providers: vec![Some("cpu".to_string())],
                        auto_cpu_fallback: false,
                    };
                }
            }
        }

        // "auto" resolution on non-macOS platforms:
        // If CUDA is available and model is not INT8, prioritize CUDA with CPU fallback.
        if env.cuda_available && !is_int8 {
            return Self {
                providers: vec![Some("cuda".to_string()), Some("cpu".to_string())],
                auto_cpu_fallback: true,
            };
        }

        // INT8 models or CPU fallback
        Self {
            providers: vec![Some("cpu".to_string())],
            auto_cpu_fallback: false,
        }
    }

    pub fn provider_options(&self) -> Vec<Option<String>> {
        self.providers.clone()
    }

    pub fn should_retry_after_failure(&self, provider: &str) -> bool {
        self.auto_cpu_fallback && !provider.eq_ignore_ascii_case("cpu")
    }
}

pub async fn has_nvidia_gpu() -> bool {
    #[cfg(target_os = "macos")]
    {
        false
    }
    #[cfg(not(target_os = "macos"))]
    {
        tokio::task::spawn_blocking(sona_core::runtime::gpu::has_nvidia_gpu)
            .await
            .unwrap_or(false)
    }
}

pub fn cuda_runtime_available() -> bool {
    sona_core::runtime::cuda_addon::is_onnx_cuda_runtime_available()
}

pub async fn check_gpu_availability() -> Result<bool, sona_core::ports::asr::AsrPortError> {
    #[cfg(target_os = "macos")]
    {
        // sherpa-onnx strictly uses CPU on macOS (CoreML is deprecated/unsupported here).
        Ok(false)
    }
    #[cfg(not(target_os = "macos"))]
    {
        if !cuda_runtime_available() {
            return Ok(false);
        }
        Ok(has_nvidia_gpu().await)
    }
}

pub async fn resolve_gpu_acceleration_plan(
    gpu_acceleration: Option<&str>,
    is_int8: bool,
) -> GpuAccelerationPlan {
    GpuAccelerationPlan::for_current_platform(gpu_acceleration, is_int8).await
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LocalGpuAvailabilityProvider;

#[async_trait::async_trait]
impl sona_core::ports::runtime::GpuAvailabilityPort for LocalGpuAvailabilityProvider {
    async fn is_gpu_available(&self) -> bool {
        check_gpu_availability().await.unwrap_or(false)
    }

    async fn gpu_backend_capabilities(&self) -> sona_core::runtime::gpu::GpuBackendCapabilities {
        let cuda = check_gpu_availability().await.unwrap_or(false);
        sona_core::runtime::gpu::GpuBackendCapabilities {
            cuda,
            vulkan: false,
            metal: false,
            nvidia_gpu_detected: has_nvidia_gpu().await || cuda,
            vulkan_unavailable_reason: None,
            llama_cpp: Default::default(),
            onnx: sona_core::runtime::gpu::EngineGpuBackends {
                cuda,
                vulkan: false,
                metal: false,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GpuAccelerationPlan, GpuFallbackNotice, PlatformEnv};

    #[test]
    fn windows_without_cuda_auto_gpu_plan_uses_cpu() {
        let env = PlatformEnv::windows(false);
        let plan = GpuAccelerationPlan::for_platform(Some("auto"), env, false);

        assert_eq!(plan.provider_options(), vec![Some("cpu".to_string())]);
        assert!(!plan.should_retry_after_failure("cpu"));
    }

    #[test]
    fn legacy_directml_and_blank_normalize_to_auto() {
        let env_cuda = PlatformEnv::windows(true);
        let plan_directml = GpuAccelerationPlan::for_platform(Some("directml"), env_cuda, false);
        assert_eq!(
            plan_directml.provider_options(),
            vec![Some("cuda".to_string()), Some("cpu".to_string())]
        );
        assert!(plan_directml.should_retry_after_failure("cuda"));

        let env_cpu = PlatformEnv::windows(false);
        for blank in [None, Some(""), Some("   ")] {
            let plan = GpuAccelerationPlan::for_platform(blank, env_cpu, false);
            assert_eq!(plan.provider_options(), vec![Some("cpu".to_string())]);
            assert!(!plan.should_retry_after_failure("cpu"));
        }
    }

    #[test]
    fn gpu_fallback_notice_records_error() {
        let notice = GpuFallbackNotice::cpu_fallback("cuda", "init failed");
        assert_eq!(notice.from_provider, "cuda");
        assert_eq!(notice.to_provider, "cpu");
        assert_eq!(notice.error, "init failed");
    }

    #[test]
    fn metal_and_vulkan_gpu_plans_resolve_safely_for_platform() {
        let plan_windows_metal =
            GpuAccelerationPlan::for_platform(Some("metal"), PlatformEnv::windows(false), false);
        assert_eq!(
            plan_windows_metal.provider_options(),
            vec![Some("cpu".to_string())]
        );

        let plan_vulkan =
            GpuAccelerationPlan::for_platform(Some("vulkan"), PlatformEnv::windows(true), false);
        assert_eq!(
            plan_vulkan.provider_options(),
            vec![Some("cpu".to_string())]
        );
    }

    #[test]
    fn auto_plan_uses_only_sherpa_supported_cuda_or_cpu_providers() {
        let environments = [
            (PlatformEnv::windows(false), vec![Some("cpu".to_string())]),
            (
                PlatformEnv::linux(true),
                vec![Some("cuda".to_string()), Some("cpu".to_string())],
            ),
            (PlatformEnv::macos(), vec![Some("cpu".to_string())]),
        ];

        for (environment, expected) in environments {
            let plan = GpuAccelerationPlan::for_platform(Some("auto"), environment, false);
            assert_eq!(plan.provider_options(), expected);
            assert!(
                plan.provider_options()
                    .iter()
                    .flatten()
                    .all(|provider| provider == "cuda" || provider == "cpu")
            );
        }
    }

    #[test]
    fn macos_strictly_uses_cpu_for_all_accelerations() {
        let env = PlatformEnv::macos();

        // Auto on macOS (both non-int8 and int8)
        let plan_auto = GpuAccelerationPlan::for_platform(Some("auto"), env, false);
        assert_eq!(plan_auto.provider_options(), vec![Some("cpu".to_string())]);

        let plan_auto_int8 = GpuAccelerationPlan::for_platform(Some("auto"), env, true);
        assert_eq!(
            plan_auto_int8.provider_options(),
            vec![Some("cpu".to_string())]
        );

        // Metal on macOS
        let plan_metal = GpuAccelerationPlan::for_platform(Some("metal"), env, false);
        assert_eq!(plan_metal.provider_options(), vec![Some("cpu".to_string())]);

        // CUDA on macOS
        let plan_cuda = GpuAccelerationPlan::for_platform(Some("cuda"), env, false);
        assert_eq!(plan_cuda.provider_options(), vec![Some("cpu".to_string())]);
    }

    #[test]
    fn cuda_acceleration_excludes_int8_models_and_retries_auto_on_failure() {
        let env_cuda = PlatformEnv::linux(true);

        // Explicit cuda request with int8 model -> resolves to cpu
        let plan_cuda_int8 = GpuAccelerationPlan::for_platform(Some("cuda"), env_cuda, true);
        assert_eq!(
            plan_cuda_int8.provider_options(),
            vec![Some("cpu".to_string())]
        );

        // Case-insensitivity and whitespace trimming
        let plan_cuda_upper = GpuAccelerationPlan::for_platform(Some(" CUDA "), env_cuda, true);
        assert_eq!(
            plan_cuda_upper.provider_options(),
            vec![Some("cpu".to_string())]
        );

        // Explicit cuda request with non-int8 model and CUDA available -> tries cuda with CPU fallback
        let plan_cuda_fp32 = GpuAccelerationPlan::for_platform(Some("cuda"), env_cuda, false);
        assert_eq!(
            plan_cuda_fp32.provider_options(),
            vec![Some("cuda".to_string()), Some("cpu".to_string())]
        );
        assert!(plan_cuda_fp32.should_retry_after_failure("cuda"));

        // Explicit cuda request when CUDA is unavailable -> warns and falls back directly to cpu
        let plan_cuda_unavailable =
            GpuAccelerationPlan::for_platform(Some("cuda"), PlatformEnv::windows(false), false);
        assert_eq!(
            plan_cuda_unavailable.provider_options(),
            vec![Some("cpu".to_string())]
        );
        assert!(!plan_cuda_unavailable.should_retry_after_failure("cpu"));

        // Auto request with cuda available and int8 model -> excludes cuda, uses cpu
        let plan_auto_int8 = GpuAccelerationPlan::for_platform(Some("auto"), env_cuda, true);
        assert_eq!(
            plan_auto_int8.provider_options(),
            vec![Some("cpu".to_string())]
        );

        // Auto request with cuda available and non-int8 model -> prioritizes cuda with cpu fallback
        let plan_auto_fp32 = GpuAccelerationPlan::for_platform(Some("auto"), env_cuda, false);
        assert_eq!(
            plan_auto_fp32.provider_options(),
            vec![Some("cuda".to_string()), Some("cpu".to_string())]
        );
        assert!(plan_auto_fp32.should_retry_after_failure("cuda"));
    }
}
