use sona_core::runtime::gpu::{EngineGpuBackends, GpuBackendCapabilities};
pub(crate) use sona_sherpa_onnx::gpu::GpuAccelerationPlan;

/// Probes per-engine GPU backend availability across sherpa-onnx/ONNX and llama.cpp.
pub async fn check_gpu_backend_capabilities() -> GpuBackendCapabilities {
    let (sherpa_res, llama_res, nvidia_gpu_detected) = tokio::join!(
        sona_sherpa_onnx::gpu::check_gpu_availability(),
        tokio::task::spawn_blocking(|| {
            let caps = sona_llama_cpp::gpu_backend_capabilities();
            let vulkan_reason = if caps.vulkan {
                None
            } else {
                sona_llama_cpp::vulkan_unavailable_reason()
            };
            (caps, vulkan_reason)
        }),
        tokio::task::spawn_blocking(sona_core::runtime::gpu::has_nvidia_gpu),
    );
    let sherpa_cuda = sherpa_res.unwrap_or(false);
    let (llama_caps, vulkan_unavailable_reason) = llama_res.unwrap_or_default();
    GpuBackendCapabilities {
        cuda: sherpa_cuda || llama_caps.cuda,
        vulkan: llama_caps.vulkan,
        metal: llama_caps.metal,
        nvidia_gpu_detected: nvidia_gpu_detected.unwrap_or(false) || sherpa_cuda || llama_caps.cuda,
        vulkan_unavailable_reason,
        llama_cpp: llama_caps,
        onnx: EngineGpuBackends {
            cuda: sherpa_cuda,
            vulkan: false,
            metal: false,
        },
    }
}

/// Checks whether any local ASR/LLM runtime can use a compatible GPU backend.
pub async fn check_gpu_availability() -> Result<bool, String> {
    Ok(check_gpu_backend_capabilities().await.any_available())
}

pub(crate) async fn resolve_gpu_acceleration_plan(
    gpu_acceleration: Option<&str>,
    is_int8: bool,
) -> GpuAccelerationPlan {
    sona_sherpa_onnx::gpu::resolve_gpu_acceleration_plan(gpu_acceleration, is_int8).await
}

pub async fn resolve_gpu_acceleration(
    gpu_acceleration: Option<&str>,
    is_int8: bool,
) -> Option<String> {
    let resolved = resolve_gpu_acceleration_plan(gpu_acceleration, is_int8)
        .await
        .provider_options()
        .first()
        .cloned()
        .flatten();
    log::info!("[hardware] Resolved GPU acceleration: {resolved:?}");
    resolved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_check_gpu_availability() {
        let result = check_gpu_availability().await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_resolve_gpu_acceleration() {
        #[cfg(not(target_os = "macos"))]
        {
            let cuda_available = sona_sherpa_onnx::gpu::check_gpu_availability()
                .await
                .unwrap_or(false);
            let result = resolve_gpu_acceleration(Some("cuda"), false).await;
            let expected = if cuda_available { "cuda" } else { "cpu" };
            assert_eq!(result, Some(expected.to_string()));

            let result_int8 = resolve_gpu_acceleration(Some("cuda"), true).await;
            assert_eq!(result_int8, Some("cpu".to_string()));
        }

        #[cfg(target_os = "macos")]
        {
            let result = resolve_gpu_acceleration(Some("cuda"), false).await;
            assert_eq!(result, Some("cpu".to_string()));

            let result_int8 = resolve_gpu_acceleration(Some("cuda"), true).await;
            assert_eq!(result_int8, Some("cpu".to_string()));
        }

        let result = resolve_gpu_acceleration(Some("cpu"), false).await;
        assert_eq!(result, Some("cpu".to_string()));

        let result = resolve_gpu_acceleration(Some("auto"), false).await;
        assert!(result.is_some());

        let result_none = resolve_gpu_acceleration(None, false).await;
        assert!(result_none.is_some());
    }
}
