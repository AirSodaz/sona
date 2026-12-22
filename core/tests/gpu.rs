use sona_core::runtime::gpu::{
    DEFAULT_GPU_ACCELERATION, GPU_ACCELERATION_VALUES, GpuBackendCapabilities,
    VulkanUnavailableReason, resolve_gpu_acceleration,
};

#[test]
fn nvidia_device_detection_does_not_mean_cuda_runtime_is_ready() {
    let capabilities = GpuBackendCapabilities {
        nvidia_gpu_detected: true,
        ..Default::default()
    };

    assert!(!capabilities.any_available());
    assert!(!capabilities.supports_mode("cuda"));
}

#[test]
fn gpu_backend_capabilities_default_nvidia_detection_for_older_payloads() {
    let capabilities: GpuBackendCapabilities = serde_json::from_str(
        r#"{
            "cuda": false,
            "vulkan": false,
            "metal": false,
            "llamaCpp": { "cuda": false, "vulkan": false, "metal": false },
            "onnx": { "cuda": false, "vulkan": false, "metal": false }
        }"#,
    )
    .unwrap();

    assert!(!capabilities.nvidia_gpu_detected);
    assert_eq!(capabilities.vulkan_unavailable_reason, None);
}

#[test]
fn vulkan_unavailable_reason_serializes_in_snake_case() {
    let capabilities = GpuBackendCapabilities {
        vulkan_unavailable_reason: Some(VulkanUnavailableReason::LoaderTooOld),
        ..Default::default()
    };
    let json = serde_json::to_value(&capabilities).unwrap();
    assert_eq!(json["vulkanUnavailableReason"], "loader_too_old");
    let roundtrip: GpuBackendCapabilities = serde_json::from_value(json).unwrap();
    assert_eq!(
        roundtrip.vulkan_unavailable_reason,
        Some(VulkanUnavailableReason::LoaderTooOld)
    );
}

#[test]
fn gpu_acceleration_defaults_and_normalizes_without_cli_runtime() {
    assert_eq!(DEFAULT_GPU_ACCELERATION, "auto");
    assert!(GPU_ACCELERATION_VALUES.contains(&"auto"));
    assert!(GPU_ACCELERATION_VALUES.contains(&"cpu"));
    assert!(GPU_ACCELERATION_VALUES.contains(&"vulkan"));
    assert!(GPU_ACCELERATION_VALUES.contains(&"metal"));
    assert!(GPU_ACCELERATION_VALUES.contains(&"cuda"));
    assert!(!GPU_ACCELERATION_VALUES.contains(&"directml"));
    assert_eq!(
        resolve_gpu_acceleration(None).unwrap().as_deref(),
        Some("auto")
    );
    assert_eq!(
        resolve_gpu_acceleration(Some(String::new()))
            .unwrap()
            .as_deref(),
        Some("auto")
    );
    assert_eq!(
        resolve_gpu_acceleration(Some("   ".to_string()))
            .unwrap()
            .as_deref(),
        Some("auto")
    );
    assert_eq!(
        resolve_gpu_acceleration(Some(" CUDA ".to_string()))
            .unwrap()
            .as_deref(),
        Some("cuda")
    );
    assert_eq!(
        resolve_gpu_acceleration(Some("vulkan".to_string()))
            .unwrap()
            .as_deref(),
        Some("vulkan")
    );
    assert_eq!(
        resolve_gpu_acceleration(Some("metal".to_string()))
            .unwrap()
            .as_deref(),
        Some("metal")
    );
    assert_eq!(
        resolve_gpu_acceleration(Some("coreml".to_string()))
            .unwrap()
            .as_deref(),
        Some("metal")
    );
    assert_eq!(
        resolve_gpu_acceleration(Some("directml".to_string()))
            .unwrap()
            .as_deref(),
        Some("auto")
    );
}

#[test]
fn gpu_acceleration_rejects_unknown_values() {
    let error = resolve_gpu_acceleration(Some("invalid_accel".to_string())).unwrap_err();
    assert_eq!(error.subject, "gpu_acceleration");
    assert!(error.message.contains("gpu_acceleration must be one of"));
    assert!(error.message.contains("vulkan"));
    assert!(error.message.contains("metal"));
}

#[test]
fn nvidia_gpu_probe_allows_cache_invalidation() {
    sona_core::runtime::gpu::invalidate_nvidia_gpu_cache();
    let first = sona_core::runtime::gpu::has_nvidia_gpu();
    sona_core::runtime::gpu::invalidate_nvidia_gpu_cache();
    let second = sona_core::runtime::gpu::has_nvidia_gpu();
    assert_eq!(first, second);
}
