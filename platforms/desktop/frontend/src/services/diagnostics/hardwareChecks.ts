import type { GpuBackendCapabilities } from '../../bindings';
import type { DiagnosticCheck, DiagnosticsCoreFactsSnapshot } from '../../types/diagnostics';
import { formatVulkanUnavailableReason } from '../../utils/gpuCapabilities';
import { check, openModelSettingsAction, tr } from './helpers';
import type { BuiltChecks, Translate } from './types';

function formatAccelerationLabel(mode: string): string {
  switch (mode.trim().toLowerCase()) {
    case 'cuda':
      return 'CUDA';
    case 'metal':
      return 'Metal';
    case 'vulkan':
      return 'Vulkan';
    case 'cpu':
      return 'CPU';
    case 'auto':
    default:
      return 'Auto';
  }
}

function isModeSupportedByCapabilities(
  mode: string,
  caps: GpuBackendCapabilities | null | undefined
): boolean | null {
  if (!caps) {
    return null;
  }
  switch (mode) {
    case 'cpu':
      return true;
    case 'cuda':
      return caps.cuda;
    case 'vulkan':
      return caps.vulkan;
    case 'metal':
      return caps.metal;
    case 'auto':
    case 'directml':
    default:
      return caps.cuda || caps.vulkan || caps.metal;
  }
}

function formatActiveBackends(caps: GpuBackendCapabilities | null | undefined): string | null {
  if (!caps) {
    return null;
  }
  const active: string[] = [];
  if (caps.cuda) active.push('CUDA');
  if (caps.metal) active.push('Metal');
  if (caps.vulkan) active.push('Vulkan');
  return active.length > 0 ? active.join('/') : null;
}

export function buildHardwareChecks(
  t: Translate,
  snapshot: DiagnosticsCoreFactsSnapshot
): BuiltChecks['hardware'] {
  const hardware = snapshot.hardware;
  const gpuMode = (snapshot.config.gpuAcceleration || 'auto').trim().toLowerCase();
  const modeLabel = formatAccelerationLabel(gpuMode);
  const platformTag =
    hardware?.os && hardware?.arch ? `${hardware.os}/${hardware.arch}` : undefined;
  const activeBackends = formatActiveBackends(hardware?.gpuBackends);
  const gpuMetaParts = [`mode ${modeLabel}`];
  if (activeBackends) {
    gpuMetaParts.push(`backends ${activeBackends}`);
  }
  if (platformTag) {
    gpuMetaParts.push(platformTag);
  }
  const gpuMeta = gpuMetaParts.join(' · ');

  const gpuCheck: DiagnosticCheck = (() => {
    if (gpuMode === 'cpu') {
      return check(
        'gpu-acceleration',
        tr(t, 'settings.diagnostics.gpu_title', 'GPU Acceleration'),
        'info',
        tr(
          t,
          'settings.diagnostics.gpu_cpu_mode',
          'CPU execution mode is selected; GPU acceleration is disabled by configuration.'
        ),
        openModelSettingsAction(t),
        gpuMeta
      );
    }

    if (hardware?.gpuProbeError) {
      return check(
        'gpu-acceleration',
        tr(t, 'settings.diagnostics.gpu_title', 'GPU Acceleration'),
        'warning',
        tr(t, 'settings.diagnostics.gpu_probe_error', 'Could not verify GPU availability cleanly.'),
        openModelSettingsAction(t),
        `${gpuMeta} · ${hardware.gpuProbeError}`
      );
    }

    const modeSupported =
      isModeSupportedByCapabilities(gpuMode, hardware?.gpuBackends) ??
      hardware?.gpuAvailable ??
      null;

    if (modeSupported === true) {
      const caps = hardware?.gpuBackends;
      const onnxRunsOnCpu =
        Boolean(caps) &&
        !caps?.onnx.cuda &&
        (gpuMode === 'vulkan' ||
          gpuMode === 'metal' ||
          (gpuMode === 'auto' && Boolean(caps?.llamaCpp.vulkan || caps?.llamaCpp.metal)));
      const description = onnxRunsOnCpu
        ? tr(
            t,
            'settings.diagnostics.gpu_llama_only',
            'GPU acceleration ({{mode}}) is active for GGUF/llama.cpp models; ONNX/Sherpa-ONNX models run on CPU.',
            { mode: modeLabel }
          )
        : tr(
            t,
            'settings.diagnostics.gpu_available',
            'A compatible GPU acceleration backend is available.'
          );
      return check(
        'gpu-acceleration',
        tr(t, 'settings.diagnostics.gpu_title', 'GPU Acceleration'),
        'ready',
        description,
        undefined,
        gpuMeta
      );
    }

    if (modeSupported === false) {
      const explicitGpuRequested =
        gpuMode === 'cuda' || gpuMode === 'vulkan' || gpuMode === 'metal';
      const vulkanRelevant = gpuMode === 'vulkan' || gpuMode === 'auto' || gpuMode === 'directml';
      const vulkanReason = hardware?.gpuBackends?.vulkanUnavailableReason ?? null;
      const vulkanDetail =
        vulkanRelevant && vulkanReason && vulkanReason !== 'not_compiled'
          ? formatVulkanUnavailableReason(t, vulkanReason)
          : null;
      const unavailableMeta = vulkanDetail ? `${gpuMeta} · Vulkan: ${vulkanDetail}` : gpuMeta;

      if (explicitGpuRequested) {
        const defaultMsg =
          gpuMode === 'cuda'
            ? 'CUDA acceleration was requested, but no compatible CUDA runtime was detected; Sona will fall back to CPU.'
            : 'The selected GPU backend ({{mode}}) is unavailable on this runtime; Sona will fall back to CPU.';
        const baseDescription = tr(t, 'settings.diagnostics.gpu_explicit_unavailable', defaultMsg, {
          mode: modeLabel,
        });
        if (gpuMode === 'vulkan' && vulkanDetail) {
          return check(
            'gpu-acceleration',
            tr(t, 'settings.diagnostics.gpu_title', 'GPU Acceleration'),
            'warning',
            `${baseDescription} (${vulkanDetail})`,
            openModelSettingsAction(t),
            unavailableMeta
          );
        }
        return check(
          'gpu-acceleration',
          tr(t, 'settings.diagnostics.gpu_title', 'GPU Acceleration'),
          'warning',
          baseDescription,
          openModelSettingsAction(t),
          unavailableMeta
        );
      }

      return check(
        'gpu-acceleration',
        tr(t, 'settings.diagnostics.gpu_title', 'GPU Acceleration'),
        'info',
        vulkanDetail
          ? `${tr(
              t,
              'settings.diagnostics.gpu_unavailable_auto',
              'No compatible GPU backend detected; Sona will run inference on CPU.'
            )} (${vulkanDetail})`
          : tr(
              t,
              'settings.diagnostics.gpu_unavailable_auto',
              'No compatible GPU backend detected; Sona will run inference on CPU.'
            ),
        undefined,
        unavailableMeta
      );
    }

    return check(
      'gpu-acceleration',
      tr(t, 'settings.diagnostics.gpu_title', 'GPU Acceleration'),
      'info',
      tr(
        t,
        'settings.diagnostics.gpu_unknown',
        'GPU availability was not reported by the current runtime.'
      ),
      undefined,
      gpuMeta
    );
  })();

  const cudaAddon = hardware?.cudaAddon;
  const os = hardware?.os?.toLowerCase() ?? '';
  const arch = hardware?.arch?.toLowerCase() ?? '';
  const supportsAddonPlatform =
    (os === 'windows' || os === 'linux') && (arch === '' || arch === 'x86_64');
  const hasNvidiaOrCuda = hardware?.gpuBackends
    ? Boolean(
        hardware.gpuBackends.cuda ||
          (supportsAddonPlatform && hardware.gpuBackends.nvidiaGpuDetected)
      )
    : supportsAddonPlatform;
  const supportsCudaAddon = hasNvidiaOrCuda || Boolean(cudaAddon?.isInstalled);

  const cudaAddonCheck: DiagnosticCheck | undefined =
    !supportsCudaAddon || !cudaAddon
      ? undefined
      : (() => {
          const title = tr(t, 'settings.diagnostics.cuda_addon_title', 'CUDA Runtime Addon');
          const versionMeta = [
            cudaAddon.version ? `v${cudaAddon.version}` : null,
            cudaAddon.cudaVersion ? `CUDA ${cudaAddon.cudaVersion}` : null,
            cudaAddon.path || null,
          ]
            .filter(Boolean)
            .join(' · ');

          if (cudaAddon.isInstalled && cudaAddon.isCompatible && cudaAddon.isActive) {
            return check(
              'cuda-addon',
              title,
              'ready',
              tr(
                t,
                'settings.diagnostics.cuda_addon_ready',
                'The CUDA runtime addon is installed, compatible, and active.'
              ),
              undefined,
              versionMeta || undefined
            );
          }

          if (cudaAddon.isInstalled && !cudaAddon.isCompatible) {
            const detail =
              cudaAddon.validationError ||
              (cudaAddon.missingFiles.length > 0
                ? `Missing: ${cudaAddon.missingFiles.slice(0, 3).join(', ')}`
                : undefined);
            return check(
              'cuda-addon',
              title,
              gpuMode === 'cuda' ? 'failed' : 'warning',
              tr(
                t,
                'settings.diagnostics.cuda_addon_incompatible',
                'The installed CUDA runtime addon is incomplete or incompatible with this Sona build.'
              ),
              openModelSettingsAction(t),
              [versionMeta, detail].filter(Boolean).join(' · ') || undefined
            );
          }

          if (cudaAddon.isInstalled && !cudaAddon.isActive) {
            return check(
              'cuda-addon',
              title,
              'warning',
              tr(
                t,
                'settings.diagnostics.cuda_addon_inactive',
                'The CUDA runtime addon is installed on disk but not currently active.'
              ),
              openModelSettingsAction(t),
              versionMeta || undefined
            );
          }

          if (gpuMode === 'cuda') {
            return check(
              'cuda-addon',
              title,
              'missing',
              tr(
                t,
                'settings.diagnostics.cuda_addon_missing_required',
                'CUDA acceleration is selected, but the CUDA runtime addon is not installed.'
              ),
              openModelSettingsAction(t),
              cudaAddon.path || undefined
            );
          }

          return check(
            'cuda-addon',
            title,
            'info',
            tr(
              t,
              'settings.diagnostics.cuda_addon_optional',
              'CUDA runtime addon is not installed (optional unless CUDA acceleration is selected).'
            ),
            openModelSettingsAction(t),
            cudaAddon.path || undefined
          );
        })();

  return {
    gpuCheck,
    cudaAddonCheck,
  };
}
