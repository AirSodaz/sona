import type {
  CudaAddonInspection,
  CudaAddonUninstallResult,
  RuntimeGpuCapabilities,
} from '../bindings';
import type { MirrorPreferences } from '../types/config';
import { TauriCommand } from './tauri/commands';
import { invokeTauri } from './tauri/invoke';
import { listen, type UnlistenFn } from './tauri/platform/events';

export interface CudaAddonDownloadProgress {
  downloadedBytes: number;
  totalBytes: number;
  progressPercent: number;
}

export const cudaAddonService = {
  async getStatus(mirror?: string | MirrorPreferences): Promise<CudaAddonInspection> {
    if (typeof mirror === 'string' || mirror === undefined) {
      return invokeTauri(TauriCommand.cudaAddon.getStatus, { mirror });
    }
    return invokeTauri(TauriCommand.cudaAddon.getStatus, { mirrorPrefs: mirror });
  },

  async getGpuCapabilities(): Promise<RuntimeGpuCapabilities> {
    return invokeTauri(TauriCommand.cudaAddon.getGpuCapabilities);
  },

  async activate(): Promise<CudaAddonInspection> {
    return invokeTauri(TauriCommand.cudaAddon.activate);
  },

  async uninstall(): Promise<CudaAddonUninstallResult> {
    return invokeTauri(TauriCommand.cudaAddon.uninstall);
  },

  async downloadAndInstall(options?: {
    mirror?: string;
    mirrorPrefs?: MirrorPreferences;
    version?: string;
    customUrl?: string;
    expectedSha256?: string;
    onProgress?: (progress: CudaAddonDownloadProgress) => void;
  }): Promise<CudaAddonInspection> {
    const downloadId = `cuda-addon-${Date.now()}`;
    let unlisten: UnlistenFn | null = null;

    if (options?.onProgress) {
      unlisten = await listen<[number, number, string]>('download-progress', (event) => {
        const [downloadedBytes, totalBytes, eventId] = event.payload;
        if (eventId === downloadId && options.onProgress) {
          const progressPercent =
            totalBytes > 0 ? Math.min(100, Math.round((downloadedBytes / totalBytes) * 100)) : 0;
          options.onProgress({
            downloadedBytes,
            totalBytes,
            progressPercent,
          });
        }
      });
    }

    try {
      return await invokeTauri(TauriCommand.cudaAddon.download, {
        downloadId,
        mirror: options?.mirror,
        mirrorPrefs: options?.mirrorPrefs,
        version: options?.version,
        customUrl: options?.customUrl,
        expectedSha256: options?.expectedSha256,
      });
    } finally {
      if (unlisten) {
        unlisten();
      }
    }
  },

  async cancelDownload(downloadId: string): Promise<void> {
    await invokeTauri(TauriCommand.app.cancelDownload, { id: downloadId });
  },
};
