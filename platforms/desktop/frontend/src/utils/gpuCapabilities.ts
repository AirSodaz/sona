import type { VulkanUnavailableReason } from '../bindings';

type TranslateFn = (key: string, options?: Record<string, unknown>) => string;

const VULKAN_UNAVAILABLE_DEFAULTS: Record<VulkanUnavailableReason, string> = {
  not_compiled: 'Not included in this build',
  disabled_by_env: 'Disabled by GGML_DISABLE_VULKAN',
  loader_missing: 'Vulkan runtime not found; install or update your graphics driver',
  loader_too_old: 'Graphics driver is too old (Vulkan 1.2+ required); update your driver',
  backend_library_missing: 'Bundled Vulkan backend library is missing',
  probe_crashed: 'Graphics driver crashed during Vulkan check; disabled for stability',
  probe_timed_out: 'Vulkan driver check timed out; disabled for stability',
  no_compatible_device: 'No compatible Vulkan 1.2 GPU detected',
  load_failed: 'Failed to initialize the Vulkan backend',
};

export function formatVulkanUnavailableReason(
  t: TranslateFn,
  reason: VulkanUnavailableReason | null | undefined,
  fallback?: string
): string {
  if (!reason) {
    return (
      fallback ??
      t('settings.gpu_acceleration_backend_unavailable', {
        defaultValue: 'Not available on this runtime or device',
      })
    );
  }
  return t(`settings.gpu_acceleration_vulkan_unavailable_${reason}`, {
    defaultValue: VULKAN_UNAVAILABLE_DEFAULTS[reason],
  });
}
