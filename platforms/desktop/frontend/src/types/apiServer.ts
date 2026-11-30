import type { GpuBackendCapabilities } from '../bindings';
import type { TranscriptSegment } from './transcript';

export interface ApiServerHealth {
  status: string;
  uptime: number;
  activeJobs: number;
  pendingJobs: number;
  cacheSpaceBytes: number;
}
export interface ApiServerModelInfo {
  id: string;
  name: string;
  description?: string;
  languages?: string[];
  languageMode?: string;
}

export interface ApiServerAvailableModel {
  id: string;
  name: string;
  description?: string;
  engine: 'local' | 'online';
  providerId?: string;
  providerName?: string;
  brand?: string;
  languages: string[];
  languageMode?: string;
}

export interface ApiServerOnlineAsrProviderInfo {
  id: string;
  languages: string[];
  configured: boolean;
  supportsBatch?: boolean;
  supportsStreaming?: boolean;
}

export interface ApiServerInfo {
  platform: string;
  gpuAvailable: boolean;
  gpuBackends?: GpuBackendCapabilities;
  models: (string | ApiServerModelInfo)[];
  vadInstalled: boolean;
  punctuationInstalled: boolean;
  onlineAsrProviders: ApiServerOnlineAsrProviderInfo[];
  availableModels?: ApiServerAvailableModel[];
}

export type ApiServerJobStatus =
  | 'Pending'
  | 'Processing'
  | { Completed: TranscriptSegment[] }
  | { Failed: string };

export interface ApiServerDashboardSnapshot {
  health: ApiServerHealth;
  info: ApiServerInfo;
  jobs: Record<string, ApiServerJobStatus>;
}
