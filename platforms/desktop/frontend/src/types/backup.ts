import type {
  BackupManifest_Deserialize as GeneratedBackupManifest,
  PreparedBackupImport_Deserialize as GeneratedPreparedBackupImport,
} from '../bindings';
import type { AutomationProcessedEntry, AutomationRule } from './automation';
import type { AppConfig } from './config';

export type LegacyBackupTag = {
  id: string;
  name: string;
  description: string;
  icon: string;
  color?: string;
  sortOrder?: number;
  createdAt: number;
  updatedAt: number;
};

export const BACKUP_LEGACY_SCHEMA_VERSION_V4 = 4 as const;
export const BACKUP_LEGACY_SCHEMA_VERSION_V5 = 5 as const;
export const BACKUP_SCHEMA_VERSION = 6 as const;
export const BACKUP_HISTORY_MODE = 'light' as const;

export type BackupManifest = GeneratedBackupManifest;
// Compatibility alias for callers that still import the pre-v2 TypeScript name.
export type BackupManifestV1 = BackupManifest;

export interface ExportBackupResult {
  archivePath: string;
  manifest: BackupManifestV1;
}

export interface BackupWebDavConfig {
  serverUrl: string;
  remoteDir: string;
  username: string;
  password: string;
}

export interface RemoteBackupEntry {
  href: string;
  fileName: string;
  size: number;
  modifiedAt: string | null;
}

export type BackupWebDavConnectionStatus = 'success' | 'warning';

export interface BackupWebDavTestResult {
  status: BackupWebDavConnectionStatus;
  message: string;
}

export interface UploadRemoteBackupResult {
  fileName: string;
  manifest: BackupManifestV1;
}

export type PreparedBackupImport = Omit<
  GeneratedPreparedBackupImport,
  'config' | 'tags' | 'automationRules' | 'automationProcessedEntries'
> & {
  config: AppConfig;
  tags: LegacyBackupTag[];
  automationRules: AutomationRule[];
  automationProcessedEntries: AutomationProcessedEntry[];
};

export type BackupOperationBlocker = 'recording' | 'batch_queue';
