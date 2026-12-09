import type {
  SyncCredentialScopes_Serialize as SyncCredentialScopes,
  SyncPresetV1,
  SyncScopeConfig_Serialize as SyncScopeConfig,
  SyncStatusSnapshot,
} from '../bindings';

export type {
  CredentialCategory,
  SyncActivityEntry,
  SyncActivityOutcome,
  SyncActivityTrigger,
  SyncConflictDetail,
  SyncConflictKind,
  SyncConflictResolution,
  SyncConflictSummary,
  SyncCredentialScopes_Serialize as SyncCredentialScopes,
  SyncDevicePlatform,
  SyncDeviceRecord,
  SyncEntityKey,
  SyncEntityKind,
  SyncErrorSnapshot,
  SyncedCredentialPayload,
  SyncJoinPreview,
  SyncLifecycleState,
  SyncOperation,
  SyncPresetV1,
  SyncProviderDescriptor,
  SyncRunResult,
  SyncScopeConfig_Serialize as SyncScopeConfig,
  SyncStatusSnapshot,
} from '../bindings';

export interface WebDavObjectStoreConfig {
  serverUrl: string;
  remoteRoot: string;
  username: string;
  password: string;
}
export interface S3ObjectStoreConfig {
  endpoint: string;
  region: string;
  bucket: string;
  remoteRoot: string;
  accessKeyId: string;
  secretAccessKey: string;
  sessionToken?: string;
  forcePathStyle?: boolean;
}

export type AnySyncProviderConfig = WebDavObjectStoreConfig | S3ObjectStoreConfig;

export interface SyncProviderTransportInput {
  providerId: string;
  configuration: unknown;
}

export interface LegacyRemoteBackupEntry {
  key: string;
  fileName: string;
  size: number;
  modifiedAt: string | null;
}

export interface LegacyRemoteBackupListResult {
  entries: LegacyRemoteBackupEntry[];
  credentialsMigrated: boolean;
}

export interface DiscoveredVaultSummary {
  vaultId: string;
  preset: SyncPresetV1;
  protocolVersion?: number;
  needsUpgrade?: boolean;
}

export interface SyncPairingInfo {
  providerId: string;
  vaultId: string;
  serverUrl?: string | null;
  remoteRoot?: string | null;
  username?: string | null;
  endpoint?: string | null;
  region?: string | null;
  bucket?: string | null;
  accessKeyId?: string | null;
  forcePathStyle?: boolean | null;
}

export interface SyncCreateRequest {
  provider: SyncProviderTransportInput | WebDavObjectStoreConfig | S3ObjectStoreConfig;
  vaultId?: string;
  preset: SyncPresetV1;
  scope?: SyncScopeConfig;
  masterPassword: string;
  createRecoveryKey: boolean;
}

export type SyncCreateTransportRequest = Omit<SyncCreateRequest, 'provider'> & {
  provider: SyncProviderTransportInput;
};

export interface SyncCreateResult {
  vaultId: string;
  deviceId: string;
  recoveryKey: string | null;
  status: SyncStatusSnapshot;
}

export interface SyncPreviewJoinRequest {
  provider: SyncProviderTransportInput | WebDavObjectStoreConfig | S3ObjectStoreConfig;
  vaultId: string;
  masterPassword: string;
}

export interface SyncJoinRequest extends SyncPreviewJoinRequest {
  scope?: SyncScopeConfig;
}

export type SyncPreviewJoinTransportRequest = Omit<SyncPreviewJoinRequest, 'provider'> & {
  provider: SyncProviderTransportInput;
};

export type SyncJoinTransportRequest = Omit<SyncJoinRequest, 'provider'> & {
  provider: SyncProviderTransportInput;
};

export type PairingSecretMode = 'pin' | 'master_password';

export interface PairingBundle {
  token: string;
  pin?: string | null;
  includesProviderSecret: boolean;
  includesVaultKey: boolean;
  vaultId: string;
  providerId: string;
}

export interface SyncCreatePairingBundleRequest {
  mode: PairingSecretMode;
  includeProviderSecret?: boolean;
  masterPassword?: string;
}

export interface SyncJoinWithPairingTokenRequest {
  token: string;
  secret: string;
  providerPassword?: string;
  scope?: SyncScopeConfig;
}

export interface SyncUpgradeVaultRequest {
  provider: SyncProviderTransportInput | WebDavObjectStoreConfig | S3ObjectStoreConfig;
  vaultId: string;
  masterPassword: string;
}

export interface SyncUpgradeVaultTransportRequest {
  provider: SyncProviderTransportInput;
  vaultId: string;
  masterPassword: string;
}

export interface SyncUnlockRequest {
  providerPassword: string;
  masterPassword: string;
}

export interface SyncUnlockRecoveryRequest {
  providerPassword: string;
  recoveryKey: string;
}

export interface SyncChangePasswordRequest {
  currentMasterPassword: string;
  nextMasterPassword: string;
}

export function defaultSyncCredentialScopes(
  preset: SyncPresetV1 = 'standard'
): SyncCredentialScopes {
  if (preset === 'content') {
    return {
      llmProviders: false,
      asrProviders: false,
      mediaServers: false,
      httpApiServer: false,
    };
  }
  if (preset === 'full') {
    return {
      llmProviders: true,
      asrProviders: true,
      mediaServers: true,
      httpApiServer: true,
    };
  }
  return {
    llmProviders: true,
    asrProviders: true,
    mediaServers: false,
    httpApiServer: false,
  };
}

export function defaultSyncScopeConfig(preset: SyncPresetV1 = 'standard'): SyncScopeConfig {
  if (preset === 'content') {
    return {
      projectsAndHistory: true,
      vocabularies: false,
      templatesAndPrompts: false,
      speakerProfiles: false,
      generalSettings: false,
      aiAndAsrConfigs: false,
      syncActiveEngineSelections: false,
      automationRules: false,
      mediaServers: false,
      credentials: defaultSyncCredentialScopes('content'),
    };
  }
  if (preset === 'full') {
    return {
      projectsAndHistory: true,
      vocabularies: true,
      templatesAndPrompts: true,
      speakerProfiles: true,
      generalSettings: false,
      aiAndAsrConfigs: true,
      syncActiveEngineSelections: false,
      automationRules: true,
      mediaServers: true,
      credentials: defaultSyncCredentialScopes('full'),
    };
  }
  return {
    projectsAndHistory: true,
    vocabularies: true,
    templatesAndPrompts: true,
    speakerProfiles: true,
    generalSettings: false,
    aiAndAsrConfigs: true,
    syncActiveEngineSelections: false,
    automationRules: false,
    mediaServers: false,
    credentials: defaultSyncCredentialScopes('standard'),
  };
}

export const DISABLED_SYNC_STATUS: SyncStatusSnapshot = {
  state: 'disabled',
  providerId: null,
  vaultId: null,
  preset: null,
  scope: null,
  protocolVersion: null,
  upgradeAvailable: false,
  recommendedPollIntervalMs: null,
  lastSuccessAtMs: null,
  pendingOperationCount: 0,
  conflictCount: 0,
  nextRetryAtMs: null,
  lastError: null,
};
