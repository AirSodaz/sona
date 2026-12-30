import type {
  AsrTranscriptionRequest_Deserialize as CoreAsrTranscriptionRequest,
  LlmCompletionRequest_Deserialize as CoreLlmCompletionRequest,
  LlmCompletionResponse_Serialize as CoreLlmCompletionResponse,
  LlmConfig_Deserialize as CoreLlmConfig,
  LlmGenerateRequest_Deserialize as CoreLlmGenerateRequest,
  LlmModelSummary as CoreLlmModelSummary,
  LlmModelsRequest_Deserialize as CoreLlmModelsRequest,
  ModelCatalogSelectedIds as CoreModelCatalogSelectedIds,
  ModelCatalogSnapshot as CoreModelCatalogSnapshot,
  ModelSelectionPaths as CoreModelSelectionPaths,
  PolishSegmentsRequest_Deserialize as CorePolishSegmentsRequest,
  SpeakerProcessingConfig_Deserialize as CoreSpeakerProcessingConfig,
  SummarizeTranscriptRequest_Deserialize as CoreSummarizeTranscriptRequest,
  TranscriptLlmJobRequest_Deserialize as CoreTranscriptLlmJobRequest,
  TranslateSegmentsRequest_Deserialize as CoreTranslateSegmentsRequest,
  CudaAddonInspection,
  CudaAddonUninstallResult,
  DiagnosticsCoreInput,
  DiagnosticsCoreSnapshot,
  ExportTranscriptFileRequest_Serialize,
  ExportTranscriptFileResult,
  InterruptedDownloadInfo,
  LocalLlmCardsResponse,
  RuntimeGpuCapabilities,
  RustTauriCommandContractMap,
  StorageUsageSnapshot_Serialize,
  WebviewBrowsingDataClearResult,
} from '../../bindings';
import type { ApiServerDashboardSnapshot } from '../../types/apiServer';
import type { BackupManifestV1, PreparedBackupImport } from '../../types/backup';
import type { AppBuildInfo } from '../../types/build';
import type { CliStatus, ShellCompletionStatus } from '../../types/cli';
import type {
  AppConfig,
  AppLogLevel,
  MirrorPreferences,
  NetworkProxyConfig,
  ResolvedAppTheme,
} from '../../types/config';
import type { DashboardSnapshot } from '../../types/dashboard';
import type {
  EmbyConnectionConfig,
  EmbyItemListResult,
  EmbyLibrary,
  EmbyLoginPayload,
  EmbyServerInfo,
  EmbyToolOverrides,
  SubtitleUploadPayload,
} from '../../types/emby';
import type {
  PolishedSegment,
  TranscriptLlmJobResult,
  TranscriptSummaryResult,
  TranslatedSegment,
} from '../../types/llmTask';
import type {
  McpActivityLogEntry,
  McpClientConfigMap,
  McpStatus,
  McpToolCatalogItem,
} from '../../types/mcp';
import type {
  MediaServerInfo,
  MediaServerItemListResult,
  MediaServerLibrary,
  MediaServerLoginPayload,
  MediaServerLoginResult,
  MediaServerProfile,
  MediaServerSubtitleUploadPayload,
  MediaServerToolOverrides,
  MediaSortOrder,
  ResolvedMediaServerAudioSource,
} from '../../types/mediaServer';
import type { ActiveDownloadSnapshot } from '../../types/modelCatalog';
import type { ProjectRecord } from '../../types/project';
import type {
  AsrRuntimeMetricsSnapshot,
  ModelMemoryPurgeResult,
  ModelMemorySnapshot,
  RuntimeEnvironmentStatus,
  RuntimePathStatus,
} from '../../types/runtime';
import type {
  SpeakerProcessingConfig,
  SpeakerProfileSample,
  SpeakerReviewFilter,
  SpeakerReviewSnapshot,
} from '../../types/speaker';
import type {
  ApplySpeakerProfileToGroupRequest,
  SpeakerCorrectionResponse,
  SpeakerGroupRequest,
} from '../../types/speakerCommands';
import type { StorageDirectoriesInfo } from '../../types/storage';
import type {
  DiscoveredVaultSummary,
  LegacyRemoteBackupListResult,
  PairingBundle,
  SyncActivityEntry,
  SyncActivityTrigger,
  SyncChangePasswordRequest,
  SyncConflictDetail,
  SyncConflictResolution,
  SyncConflictSummary,
  SyncCreatePairingBundleRequest,
  SyncCreateResult,
  SyncCreateTransportRequest,
  SyncCredentialScopes,
  SyncDeviceRecord,
  SyncJoinPreview,
  SyncJoinTransportRequest,
  SyncJoinWithPairingTokenRequest,
  SyncPairingInfo,
  SyncPresetV1,
  SyncPreviewJoinTransportRequest,
  SyncProviderDescriptor,
  SyncProviderTransportInput,
  SyncRunResult,
  SyncScopeConfig,
  SyncStatusSnapshot,
  SyncUnlockRecoveryRequest,
  SyncUnlockRequest,
  SyncUpgradeVaultTransportRequest,
  WebDavObjectStoreConfig,
} from '../../types/sync';
import type { TranscriptSegment } from '../../types/transcript';
import { TauriCommand, type TauriCommandName } from './commands';

export interface LiveTranscriptionSubscription {
  consumerId: string;
  pipelineId: string;
  shared: boolean;
  transient: boolean;
}

export interface LiveCaptureLease {
  sourceId: string;
  sourceGeneration: number;
  sourceCursor: number;
}

export interface LiveNativeTranscriptionStart {
  lease: LiveCaptureLease;
  subscription: LiveTranscriptionSubscription;
}

export interface LiveTranscriptionMetrics {
  activeSources: number;
  activePipelines: number;
  activeConsumers: number;
  sharedPipelines: number;
  avoidedFeedCount: number;
}

export interface ForegroundWindowInfo {
  appName: string;
  windowTitle: string;
}
type AudioDevice = {
  name: string;
};

type ExtractTarBz2Args = {
  archivePath: string;
  targetDir: string;
};

type DownloadFileArgs = {
  url: string;
  outputPath: string;
  id: string;
  expectedSha256?: string;
};

type DownloadPresetModelArgs = {
  modelId: string;
  downloadId: string;
  /** @deprecated Legacy single mirror strategy key. */
  mirror?: string;
  mirrorPrefs?: MirrorPreferences;
};

type MacosAppMenuUpdate = {
  fileMenuTitle?: string;
  editMenuTitle?: string;
  viewMenuTitle?: string;
  windowMenuTitle?: string;
  helpMenuTitle?: string;
  aboutText?: string;
  updatesText?: string;
  settingsText?: string;
  servicesText?: string;
  hideText?: string;
  hideOthersText?: string;
  showAllText?: string;
  quitText?: string;
  newText?: string;
  importText?: string;
  closeWindowText?: string;
  undoText?: string;
  redoText?: string;
  cutText?: string;
  copyText?: string;
  pasteText?: string;
  selectAllText?: string;
  modeCreateText?: string;
  modeProjectsText?: string;
  modeToolsText?: string;
  captionText?: string;
  fullscreenText?: string;
  activeMode?: 'create' | 'projects' | 'tools';
  minimizeText?: string;
  zoomText?: string;
  bringAllToFrontText?: string;
  githubText?: string;
  openLogsText?: string;
  noticesText?: string;
};

type UpdateTrayMenuArgs = {
  showText: string;
  settingsText: string;
  updatesText: string;
  quitText: string;
  captionText: string;
  captionChecked: boolean;
  disconnectAgentText?: string;
  stopRecordingText?: string;
  statusLabelText?: string;
  statusIdleText?: string;
  statusRecordingText?: string;
  statusAgentConnectedText?: string;
  macosAppMenu?: MacosAppMenuUpdate;
};

type StartAudioCaptureArgs = {
  deviceName: string | null;
  instanceId: string;
  outputPath?: string;
};

type SetCapturePausedArgs = {
  instanceId: string;
  paused: boolean;
};

type ExportBackupArchiveRequest = {
  archivePath: string;
  appVersion: string;
  includeCredentials?: boolean;
  encryptionPassword?: string;
  credentialScopes?: SyncCredentialScopes;
};

export type ModelSelectionPaths = CoreModelSelectionPaths;

export type ModelCatalogSelectedIds = CoreModelCatalogSelectedIds;

type ManualTauriCommandContractMap = {
  [TauriCommand.app.extractTarBz2]: {
    args: ExtractTarBz2Args;
    result: undefined;
  };
  [TauriCommand.app.downloadFile]: {
    args: DownloadFileArgs;
    result: undefined;
  };
  [TauriCommand.app.downloadPresetModel]: {
    args: DownloadPresetModelArgs;
    result: string;
  };
  [TauriCommand.app.deletePresetModel]: {
    args: { modelId: string };
    result: undefined;
  };
  [TauriCommand.app.checkInterruptedDownload]: {
    args: { modelId: string };
    result: InterruptedDownloadInfo | null;
  };
  [TauriCommand.app.cleanInterruptedDownload]: {
    args: { modelId: string };
    result: boolean;
  };
  [TauriCommand.app.cancelDownload]: {
    args: { id: string };
    result: boolean;
  };
  [TauriCommand.app.listActiveDownloads]: {
    args: undefined;
    result: ActiveDownloadSnapshot[];
  };
  [TauriCommand.app.openLogFolder]: {
    args: undefined;
    result: undefined;
  };
  [TauriCommand.app.openThirdPartyNotices]: {
    args: undefined;
    result: undefined;
  };
  [TauriCommand.app.getModelCatalogSnapshot]: {
    args: undefined;
    result: CoreModelCatalogSnapshot;
  };
  [TauriCommand.app.resolveModelCatalogSelectedIds]: {
    args: { paths: CoreModelSelectionPaths };
    result: CoreModelCatalogSelectedIds;
  };
  [TauriCommand.app.getDiagnosticsCoreSnapshot]: {
    args: { input: DiagnosticsCoreInput };
    result: DiagnosticsCoreSnapshot;
  };
  [TauriCommand.app.loadAppConfig]: {
    args: undefined;
    result: AppConfig | null;
  };
  [TauriCommand.app.saveAppConfig]: {
    args: { config: AppConfig };
    result: undefined;
  };
  [TauriCommand.app.getAppSetting]: {
    args: { key: string };
    result: unknown | null;
  };
  [TauriCommand.app.setAppSetting]: {
    args: { key: string; value: unknown };
    result: undefined;
  };
  [TauriCommand.app.migrateAppConfig]: {
    args: {
      savedConfig: AppConfig | null;
      defaultRuleSetName: string;
    };
    result: {
      config: AppConfig;
      migrated: boolean;
    };
  };
  [TauriCommand.app.resolveEffectiveConfig]: {
    args: {
      globalConfig: AppConfig;
      project: ProjectRecord | null;
    };
    result: AppConfig;
  };
  [TauriCommand.app.getRuntimeEnvironmentStatus]: {
    args: undefined;
    result: RuntimeEnvironmentStatus;
  };
  [TauriCommand.app.getAsrRuntimeMetrics]: {
    args: undefined;
    result: AsrRuntimeMetricsSnapshot;
  };
  [TauriCommand.app.getModelMemorySnapshot]: {
    args: undefined;
    result: ModelMemorySnapshot;
  };
  [TauriCommand.app.getPathStatuses]: {
    args: { paths: string[] };
    result: RuntimePathStatus[];
  };
  [TauriCommand.app.hasActiveDownloads]: {
    args: undefined;
    result: boolean;
  };
  [TauriCommand.app.forceExit]: {
    args: undefined;
    result: undefined;
  };
  [TauriCommand.app.updateTrayMenu]: {
    args: UpdateTrayMenuArgs;
    result: undefined;
  };
  [TauriCommand.app.setMinimizeToTray]: {
    args: { enabled: boolean };
    result: undefined;
  };
  [TauriCommand.app.setAutoStart]: {
    args: { enabled: boolean };
    result: undefined;
  };
  [TauriCommand.app.isAutoStartEnabled]: {
    args: undefined;
    result: boolean;
  };
  [TauriCommand.app.setLogLevel]: {
    args: { level: AppLogLevel };
    result: undefined;
  };
  [TauriCommand.app.setWindowTheme]: {
    args: { theme: ResolvedAppTheme };
    result: undefined;
  };
  [TauriCommand.app.setTitlebarHitRegions]: {
    args: {
      regions: {
        minimizeButton: { x: number; y: number; width: number; height: number } | null;
        maximizeButton: { x: number; y: number; width: number; height: number } | null;
        closeButton: { x: number; y: number; width: number; height: number } | null;
        captionRects: Array<{ x: number; y: number; width: number; height: number }>;
        headerHeightPx: number | null;
      };
    };
    result: undefined;
  };
  [TauriCommand.app.showWindowSystemMenu]: {
    args: {
      x: number;
      y: number;
      labels?: {
        restore?: string;
        maximize?: string;
        minimize?: string;
        alwaysOnTop?: string;
        close?: string;
      };
    };
    result: undefined;
  };
  [TauriCommand.app.checkMediaFormats]: {
    args: { paths: string[] };
    result: boolean[];
  };
  [TauriCommand.app.getAppBuildInfo]: {
    args: undefined;
    result: AppBuildInfo;
  };
  [TauriCommand.audio.setSystemAudioMute]: {
    args: { mute: boolean };
    result: undefined;
  };
  [TauriCommand.audio.getSystemAudioDevices]: {
    args: undefined;
    result: AudioDevice[];
  };
  [TauriCommand.audio.startSystemAudioCapture]: {
    args: StartAudioCaptureArgs;
    result: undefined;
  };
  [TauriCommand.audio.stopSystemAudioCapture]: {
    args: { instanceId: string };
    result: string;
  };
  [TauriCommand.audio.setSystemAudioCapturePaused]: {
    args: SetCapturePausedArgs;
    result: undefined;
  };
  [TauriCommand.audio.getMicrophoneDevices]: {
    args: undefined;
    result: AudioDevice[];
  };
  [TauriCommand.audio.startMicrophoneCapture]: {
    args: StartAudioCaptureArgs;
    result: undefined;
  };
  [TauriCommand.audio.stopMicrophoneCapture]: {
    args: { instanceId: string };
    result: string;
  };
  [TauriCommand.audio.setMicrophoneCapturePaused]: {
    args: SetCapturePausedArgs;
    result: undefined;
  };
  [TauriCommand.audio.deleteRecordingFile]: {
    args: { filePath: string };
    result: undefined;
  };
  [TauriCommand.storage.getUsageSnapshot]: {
    args: undefined;
    result: StorageUsageSnapshot_Serialize;
  };
  [TauriCommand.storage.clearWebviewBrowsingData]: {
    args: undefined;
    result: WebviewBrowsingDataClearResult;
  };
  [TauriCommand.storage.getDirectories]: {
    args: undefined;
    result: StorageDirectoriesInfo;
  };
  [TauriCommand.storage.checkCanMigrate]: {
    args: undefined;
    result: undefined;
  };
  [TauriCommand.storage.migrateDataDirectory]: {
    args: {
      targetDir: string;
      copyExisting: boolean;
    };
    result: StorageDirectoriesInfo;
  };
  [TauriCommand.storage.resetDataDirectory]: {
    args: undefined;
    result: StorageDirectoriesInfo;
  };
  [TauriCommand.storage.setModelsDirectory]: {
    args: {
      targetDir: string;
      moveExisting: boolean;
    };
    result: StorageDirectoriesInfo;
  };
  [TauriCommand.storage.resetModelsDirectory]: {
    args: undefined;
    result: StorageDirectoriesInfo;
  };
  [TauriCommand.storage.openPath]: {
    args: {
      path: string;
    };
    result: undefined;
  };
  [TauriCommand.dashboard.getSnapshot]: {
    args: { request: { deep: boolean } };
    result: DashboardSnapshot;
  };
  [TauriCommand.export.transcriptFile]: {
    args: ExportTranscriptFileRequest_Serialize;
    result: ExportTranscriptFileResult;
  };
  [TauriCommand.llmUsage.ensureStorage]: {
    args: undefined;
    result: undefined;
  };
  [TauriCommand.llmUsage.readRaw]: {
    args: undefined;
    result: string;
  };
  [TauriCommand.llmUsage.replaceRaw]: {
    args: { content: string };
    result: undefined;
  };
  [TauriCommand.llm.generateText]: {
    args: { request: CoreLlmGenerateRequest };
    result: string;
  };
  [TauriCommand.llm.complete]: {
    args: { request: CoreLlmCompletionRequest };
    result: CoreLlmCompletionResponse;
  };
  [TauriCommand.llm.describeModel]: {
    args: { config: CoreLlmConfig };
    result: CoreLlmModelSummary | null;
  };
  [TauriCommand.llm.listModels]: {
    args: { request: CoreLlmModelsRequest };
    result: CoreLlmModelSummary[];
  };
  [TauriCommand.llm.listLocalCards]: {
    args: undefined;
    result: LocalLlmCardsResponse;
  };
  [TauriCommand.llm.listLocalNmtCards]: {
    args: undefined;
    result: LocalLlmCardsResponse;
  };
  [TauriCommand.llm.testLocalNmtModel]: {
    args: { modelId: string; text: string };
    result: string;
  };
  [TauriCommand.llm.importLocalLlmFile]: {
    args: { sourcePath: string };
    result: string;
  };
  [TauriCommand.llm.polishTranscriptSegments]: {
    args: { request: CorePolishSegmentsRequest };
    result: PolishedSegment[];
  };
  [TauriCommand.llm.runTranscriptJob]: {
    args: { request: CoreTranscriptLlmJobRequest };
    result: TranscriptLlmJobResult;
  };
  [TauriCommand.llm.summarizeTranscript]: {
    args: { request: CoreSummarizeTranscriptRequest };
    result: TranscriptSummaryResult;
  };
  [TauriCommand.llm.translateTranscriptSegments]: {
    args: { request: CoreTranslateSegmentsRequest };
    result: TranslatedSegment[];
  };
  [TauriCommand.llm.purgeLocalModelCache]: {
    args: undefined;
    result: ModelMemoryPurgeResult;
  };
  [TauriCommand.recognizer.prepareLive]: {
    args: { asrRequest: CoreAsrTranscriptionRequest };
    result: undefined;
  };
  [TauriCommand.recognizer.createExternalSource]: {
    args: undefined;
    result: {
      sourceToken: string;
      sourceId: string;
      sourceGeneration: number;
      sourceCursor: number;
    };
  };
  [TauriCommand.recognizer.startExternalLive]: {
    args: {
      consumerId: string;
      sourceToken: string;
      gain: number;
      recordingSessionId?: string;
      externalTranslation?: boolean;
      asrRequest: CoreAsrTranscriptionRequest;
    };
    result: LiveTranscriptionSubscription;
  };
  [TauriCommand.recognizer.feedExternalSource]: {
    args: { sourceToken: string; samples: Uint8Array };
    result: undefined;
  };
  [TauriCommand.recognizer.retireExternalSource]: {
    args: { sourceToken: string };
    result: undefined;
  };
  [TauriCommand.recognizer.startNativeLive]: {
    args: {
      consumerId: string;
      sourceKind: 'system' | 'microphone';
      deviceName: string | null;
      outputPath: string | null;
      gain: number;
      recordingSessionId?: string;
      externalTranslation?: boolean;
      asrRequest: CoreAsrTranscriptionRequest;
    };
    result: LiveNativeTranscriptionStart;
  };
  [TauriCommand.recognizer.pauseNativeLive]: {
    args: { consumerId: string; sourceKind: 'system' | 'microphone' };
    result: undefined;
  };
  [TauriCommand.recognizer.resumeNativeLive]: {
    args: {
      consumerId: string;
      sourceKind: 'system' | 'microphone';
      gain: number;
      recordingSessionId?: string;
      externalTranslation?: boolean;
      asrRequest: CoreAsrTranscriptionRequest;
    };
    result: LiveNativeTranscriptionStart;
  };
  [TauriCommand.recognizer.stopNativeLive]: {
    args: { consumerId: string; sourceKind: 'system' | 'microphone'; recordingSessionId?: string };
    result: string;
  };
  [TauriCommand.recognizer.stopLive]: {
    args: { consumerId: string; recordingSessionId?: string };
    result: undefined;
  };
  [TauriCommand.recognizer.getLiveMetrics]: {
    args: undefined;
    result: LiveTranscriptionMetrics;
  };
  [TauriCommand.recognizer.processBatchFile]: {
    args: {
      filePath: string;
      saveToPath: string | null;
      speakerProcessing: CoreSpeakerProcessingConfig | null;
      asrRequest: CoreAsrTranscriptionRequest;
      instanceId?: string;
    };
    result: TranscriptSegment[];
  };
  [TauriCommand.recognizer.cancelBatchTask]: {
    args: { instanceId: string };
    result: undefined;
  };
  [TauriCommand.recognizer.setBatchQueueActive]: {
    args: { active: boolean };
    result: undefined;
  };
  [TauriCommand.recognizer.testOnlineAsrProvider]: {
    args: { providerId: string; config: Record<string, unknown> };
    result: number;
  };
  [TauriCommand.recognizer.toggleLiveTranslation]: {
    args: {
      enabled: boolean;
      sourceLang?: string | null;
      targetLang?: string | null;
      catchupSegments?: TranscriptSegment[] | null;
    };
    result: undefined;
  };
  [TauriCommand.backup.exportArchive]: {
    args: { request: ExportBackupArchiveRequest };
    result: BackupManifestV1;
  };
  [TauriCommand.backup.prepareImport]: {
    args: { archivePath: string; password?: string };
    result: unknown;
  };
  [TauriCommand.backup.applyPreparedImport]: {
    args: { importId: string; restoreCredentials?: boolean };
    result: undefined;
  };
  [TauriCommand.backup.disposePreparedImport]: {
    args: { importId: string };
    result: undefined;
  };
  [TauriCommand.sync.getStatus]: {
    args: undefined;
    result: SyncStatusSnapshot;
  };
  [TauriCommand.sync.testProvider]: {
    args: { provider: SyncProviderTransportInput };
    result: SyncProviderDescriptor;
  };
  [TauriCommand.sync.testWebDavProvider]: {
    args: { config: WebDavObjectStoreConfig };
    result: SyncProviderDescriptor;
  };
  [TauriCommand.sync.discoverVaults]: {
    args: { provider: SyncProviderTransportInput };
    result: DiscoveredVaultSummary[];
  };
  [TauriCommand.sync.discoverWebDavVaults]: {
    args: { config: WebDavObjectStoreConfig };
    result: DiscoveredVaultSummary[];
  };
  [TauriCommand.sync.getPairingInfo]: {
    args: undefined;
    result: SyncPairingInfo | null;
  };
  [TauriCommand.sync.listLegacyBackups]: {
    args: { config: WebDavObjectStoreConfig };
    result: LegacyRemoteBackupListResult;
  };
  [TauriCommand.sync.prepareLegacyBackupImport]: {
    args: { config: WebDavObjectStoreConfig; key: string };
    result: PreparedBackupImport;
  };
  [TauriCommand.sync.createVault]: {
    args: { request: SyncCreateTransportRequest };
    result: SyncCreateResult;
  };
  [TauriCommand.sync.previewJoin]: {
    args: { request: SyncPreviewJoinTransportRequest };
    result: SyncJoinPreview;
  };
  [TauriCommand.sync.joinVault]: {
    args: { request: SyncJoinTransportRequest };
    result: SyncRunResult;
  };
  [TauriCommand.sync.unlock]: {
    args: { request: SyncUnlockRequest };
    result: SyncStatusSnapshot;
  };
  [TauriCommand.sync.unlockWithRecovery]: {
    args: { request: SyncUnlockRecoveryRequest };
    result: SyncStatusSnapshot;
  };
  [TauriCommand.sync.lock]: {
    args: undefined;
    result: SyncStatusSnapshot;
  };
  [TauriCommand.sync.setPaused]: {
    args: { paused: boolean };
    result: SyncStatusSnapshot;
  };
  [TauriCommand.sync.disconnect]: {
    args: undefined;
    result: SyncStatusSnapshot;
  };
  [TauriCommand.sync.runNow]: {
    args: { trigger?: SyncActivityTrigger } | undefined;
    result: SyncRunResult;
  };
  [TauriCommand.sync.changePreset]: {
    args: { preset: SyncPresetV1; confirmShrink: boolean };
    result: SyncStatusSnapshot;
  };
  [TauriCommand.sync.hasSavedProviderCredential]: {
    args: undefined;
    result: boolean;
  };
  [TauriCommand.sync.createPairingBundle]: {
    args: { request: SyncCreatePairingBundleRequest };
    result: PairingBundle;
  };
  [TauriCommand.sync.joinWithPairingToken]: {
    args: { request: SyncJoinWithPairingTokenRequest };
    result: SyncRunResult;
  };
  [TauriCommand.sync.updateScope]: {
    args: { scope: SyncScopeConfig };
    result: SyncStatusSnapshot;
  };
  [TauriCommand.sync.upgradeRemoteVault]: {
    args: { request: SyncUpgradeVaultTransportRequest };
    result: SyncPresetV1;
  };
  [TauriCommand.sync.upgradeCurrentVault]: {
    args: { masterPassword: string; providerPassword?: string };
    result: SyncStatusSnapshot;
  };
  [TauriCommand.sync.changeMasterPassword]: {
    args: { request: SyncChangePasswordRequest };
    result: undefined;
  };
  [TauriCommand.sync.generateRecoveryKey]: {
    args: undefined;
    result: string;
  };
  [TauriCommand.sync.listConflicts]: {
    args: undefined;
    result: SyncConflictSummary[];
  };
  [TauriCommand.sync.getConflict]: {
    args: { conflictId: string };
    result: SyncConflictDetail | null;
  };
  [TauriCommand.sync.resolveConflict]: {
    args: { conflictId: string; resolution: SyncConflictResolution };
    result: undefined;
  };
  [TauriCommand.sync.updateProviderConfig]: {
    args: { provider: SyncProviderTransportInput };
    result: SyncPairingInfo;
  };
  [TauriCommand.sync.listDevices]: {
    args: undefined;
    result: SyncDeviceRecord[];
  };
  [TauriCommand.sync.renameCurrentDevice]: {
    args: { displayName: string };
    result: SyncDeviceRecord;
  };
  [TauriCommand.sync.removeDevice]: {
    args: { deviceId: string };
    result: undefined;
  };
  [TauriCommand.sync.listActivityLogs]: {
    args: { limit?: number };
    result: SyncActivityEntry[];
  };
  [TauriCommand.speaker.annotateSegmentsFromFile]: {
    args: {
      filePath: string;
      segments: TranscriptSegment[];
      speakerProcessing: SpeakerProcessingConfig;
    };
    result: TranscriptSegment[];
  };
  [TauriCommand.speaker.importProfileSample]: {
    args: {
      profileId: string;
      sourcePath: string;
      sourceName?: string | null;
    };
    result: SpeakerProfileSample;
  };
  [TauriCommand.speaker.enrollProfileSampleFromAudio]: {
    args: {
      profileId: string;
      sourceAudioPath: string;
      startSeconds: number;
      endSeconds: number;
      sampleName?: string | null;
    };
    result: SpeakerProfileSample;
  };
  [TauriCommand.speaker.buildReviewSnapshot]: {
    args: {
      segments: TranscriptSegment[];
      activeFilter: SpeakerReviewFilter;
    };
    result: SpeakerReviewSnapshot;
  };
  [TauriCommand.speaker.applyProfileToGroup]: {
    args: { request: ApplySpeakerProfileToGroupRequest };
    result: SpeakerCorrectionResponse;
  };
  [TauriCommand.speaker.resetGroupToAnonymous]: {
    args: { request: SpeakerGroupRequest };
    result: SpeakerCorrectionResponse;
  };
  [TauriCommand.speaker.confirmGroupReview]: {
    args: { request: SpeakerGroupRequest };
    result: SpeakerCorrectionResponse;
  };
  [TauriCommand.system.setAuxWindowState]: {
    args: {
      label: string;
      payload: unknown;
    };
    result: undefined;
  };
  [TauriCommand.system.getAuxWindowState]: {
    args: { label: string };
    result: unknown | null;
  };
  [TauriCommand.system.clearAuxWindowState]: {
    args: { label: string };
    result: undefined;
  };
  [TauriCommand.system.injectText]: {
    args: {
      text: string;
      shortcutModifiers?: string[];
    };
    result: undefined;
  };
  [TauriCommand.system.getMousePosition]: {
    args: undefined;
    result: [number, number];
  };
  [TauriCommand.system.getTextCursorPosition]: {
    args: undefined;
    result: [number, number] | null;
  };
  [TauriCommand.system.getFocusedSelectionText]: {
    args: undefined;
    result: string | null;
  };
  [TauriCommand.system.getForegroundWindowInfo]: {
    args: undefined;
    result: ForegroundWindowInfo | null;
  };
  [TauriCommand.system.focusWindow]: {
    args: { label: string };
    result: undefined;
  };
  [TauriCommand.apiServer.start]: {
    args: {
      host: string;
      port: number;
      apiKey: string;
      maxConcurrent: number;
      maxQueueSize: number;
      maxUploadSizeMb: number;
      jobTtlMinutes: number;
      maxStreaming: number;
      ipWhitelist: string;
      gpuAcceleration: 'auto' | 'cpu' | 'vulkan' | 'metal' | 'cuda';
    };
    result: string;
  };
  [TauriCommand.apiServer.stop]: {
    args: { force?: boolean } | undefined;
    result: undefined;
  };
  [TauriCommand.apiServer.hasActiveJobs]: {
    args: undefined;
    result: {
      hasActive: boolean;
      processing: number;
      pending: number;
    };
  };
  [TauriCommand.apiServer.dashboardSnapshot]: {
    args: undefined;
    result: ApiServerDashboardSnapshot;
  };
  [TauriCommand.cudaAddon.getStatus]: {
    args: { mirror?: string; mirrorPrefs?: MirrorPreferences };
    result: CudaAddonInspection;
  };
  [TauriCommand.cudaAddon.getGpuCapabilities]: {
    args: undefined;
    result: RuntimeGpuCapabilities;
  };
  [TauriCommand.cudaAddon.activate]: {
    args: undefined;
    result: CudaAddonInspection;
  };
  [TauriCommand.cudaAddon.download]: {
    args: {
      downloadId: string;
      mirror?: string;
      mirrorPrefs?: MirrorPreferences;
      version?: string;
      customUrl?: string;
      expectedSha256?: string;
    };
    result: CudaAddonInspection;
  };
  [TauriCommand.cudaAddon.uninstall]: {
    args: undefined;
    result: CudaAddonUninstallResult;
  };
  [TauriCommand.mcp.getStatus]: {
    args: undefined;
    result: McpStatus;
  };
  [TauriCommand.mcp.setEnabled]: {
    args: { enabled: boolean };
    result: undefined;
  };
  [TauriCommand.mcp.disconnectAll]: {
    args: undefined;
    result: undefined;
  };
  [TauriCommand.mcp.getActivityLogs]: {
    args: undefined;
    result: McpActivityLogEntry[];
  };
  [TauriCommand.mcp.clearActivityLogs]: {
    args: undefined;
    result: undefined;
  };
  [TauriCommand.mcp.getToolsCatalog]: {
    args: undefined;
    result: McpToolCatalogItem[];
  };
  [TauriCommand.mcp.getClientConfigs]: {
    args: undefined;
    result: McpClientConfigMap;
  };
  [TauriCommand.emby.login]: {
    args: { payload: EmbyLoginPayload };
    result: EmbyServerInfo;
  };
  [TauriCommand.emby.testConnection]: {
    args: { config: EmbyConnectionConfig };
    result: EmbyServerInfo;
  };
  [TauriCommand.emby.saveConfig]: {
    args: { config: EmbyConnectionConfig };
    result: undefined;
  };
  [TauriCommand.emby.getConfig]: {
    args: undefined;
    result: EmbyConnectionConfig | null;
  };
  [TauriCommand.emby.getProcessingSettings]: {
    args: undefined;
    result: EmbyToolOverrides | null;
  };
  [TauriCommand.emby.saveProcessingSettings]: {
    args: { settings: EmbyToolOverrides };
    result: undefined;
  };
  [TauriCommand.emby.getLibraries]: {
    args: undefined;
    result: EmbyLibrary[];
  };
  [TauriCommand.emby.getItems]: {
    args: {
      parentId?: string;
      searchTerm?: string;
      sortOrder?: MediaSortOrder;
      startIndex: number;
      limit: number;
    };
    result: EmbyItemListResult;
  };
  [TauriCommand.emby.getAdditionalParts]: {
    args: { itemId: string };
    result: EmbyItemListResult['items'];
  };
  [TauriCommand.emby.downloadAudio]: {
    args: { itemId: string; streamIndex?: number };
    result: string;
  };
  [TauriCommand.emby.uploadSubtitle]: {
    args: {
      payload: SubtitleUploadPayload;
      deleteExistingExternalIndex?: number;
      allowOverwrite?: boolean;
    };
    result: undefined;
  };
  [TauriCommand.mediaServer.testConnection]: {
    args: { profile: MediaServerProfile };
    result: MediaServerInfo;
  };
  [TauriCommand.mediaServer.login]: {
    args: { payload: MediaServerLoginPayload };
    result: MediaServerLoginResult;
  };
  [TauriCommand.mediaServer.listProfiles]: {
    args: undefined;
    result: MediaServerProfile[];
  };
  [TauriCommand.mediaServer.saveProfile]: {
    args: { profile: MediaServerProfile };
    result: undefined;
  };
  [TauriCommand.mediaServer.deleteProfile]: {
    args: { profileId: string };
    result: undefined;
  };
  [TauriCommand.mediaServer.setActiveProfile]: {
    args: { profileId: string };
    result: undefined;
  };
  [TauriCommand.mediaServer.getLibraries]: {
    args: { serverId?: string };
    result: MediaServerLibrary[];
  };
  [TauriCommand.mediaServer.getItems]: {
    args: {
      serverId?: string;
      parentId?: string;
      searchTerm?: string;
      sortOrder?: MediaSortOrder;
      limit?: number;
      startIndex?: number;
    };
    result: MediaServerItemListResult;
  };
  [TauriCommand.mediaServer.getAdditionalParts]: {
    args: { serverId?: string; itemId: string };
    result: MediaServerItemListResult['items'];
  };
  [TauriCommand.mediaServer.downloadAudio]: {
    args: { serverId?: string; itemId: string; streamIndex?: number; filename?: string };
    result: string;
  };
  [TauriCommand.mediaServer.resolveAudioSource]: {
    args: {
      serverId?: string;
      itemId: string;
      streamIndex?: number;
      mediaSourceId?: string;
      container?: string;
      ffmpegEnabled?: boolean;
      ffmpegPath?: string;
      forOnlineAsr?: boolean;
      expectedDurationSeconds?: number;
      needsFileProcessing?: boolean;
      purpose?: 'initial' | 'refreshDirect' | 'fallbackAudio';
      instanceId?: string;
    };
    result: ResolvedMediaServerAudioSource;
  };
  [TauriCommand.mediaServer.uploadSubtitle]: {
    args: {
      serverId?: string;
      payload: MediaServerSubtitleUploadPayload;
      deleteExistingExternalIndex?: number;
      allowOverwrite?: boolean;
    };
    result: undefined;
  };
  [TauriCommand.mediaServer.getProcessingSettings]: {
    args: undefined;
    result: MediaServerToolOverrides | null;
  };
  [TauriCommand.mediaServer.saveProcessingSettings]: {
    args: { settings: MediaServerToolOverrides };
    result: undefined;
  };
  [TauriCommand.cli.getStatus]: {
    args: undefined;
    result: CliStatus;
  };
  [TauriCommand.cli.setPathEnabled]: {
    args: { enabled: boolean };
    result: CliStatus;
  };
  [TauriCommand.cli.switchPathToCurrent]: {
    args: undefined;
    result: CliStatus;
  };
  [TauriCommand.cli.removePathEntry]: {
    args: { pathDir: string };
    result: CliStatus;
  };
  [TauriCommand.cli.getCompletionScript]: {
    args: { shell: string };
    result: string;
  };
  [TauriCommand.cli.getCompletionStatuses]: {
    args: undefined;
    result: ShellCompletionStatus[];
  };
  [TauriCommand.cli.installCompletion]: {
    args: { shell: string };
    result: ShellCompletionStatus;
  };
  [TauriCommand.cli.uninstallCompletion]: {
    args: { shell: string };
    result: ShellCompletionStatus;
  };
  [TauriCommand.network.getStatus]: {
    args: undefined;
    result: { isMetered: boolean; source: string };
  };
  [TauriCommand.network.testProxy]: {
    args: { proxy: NetworkProxyConfig; targetUrl?: string };
    result: { ok: boolean; latencyMs: number; testedUrl: string; error?: string | null };
  };
  [TauriCommand.network.checkAppUpdate]: {
    args: {
      githubMirror?: string;
      githubCustomMirrorUrl?: string;
      proxy?: NetworkProxyConfig;
    };
    result: {
      available: boolean;
      currentVersion: string;
      version?: string | null;
      date?: string | null;
      body?: string | null;
      alreadyStaged?: boolean;
      lastApplyError?: string | null;
    };
  };
  [TauriCommand.network.downloadAndInstallAppUpdate]: {
    args: {
      onEvent: unknown;
      githubMirror?: string;
      githubCustomMirrorUrl?: string;
      proxy?: NetworkProxyConfig;
    };
    result: {
      installDeferred: boolean;
      cancelled: boolean;
    };
  };
  [TauriCommand.network.cancelAppUpdateDownload]: {
    args: undefined;
    result: boolean;
  };
  [TauriCommand.network.getPendingAppUpdate]: {
    args: undefined;
    result: {
      version: string;
      currentVersion: string;
      date?: string | null;
      body?: string | null;
      installDeferred: boolean;
      lastApplyError?: string | null;
    } | null;
  };
  [TauriCommand.network.applyPendingAppUpdate]: {
    args: {
      restartAfterInstall: boolean;
    };
    result: undefined;
  };
};

export type TauriCommandContractMap = RustTauriCommandContractMap & ManualTauriCommandContractMap;

type Assert<T extends true> = T;
export type TauriAllCommandsCovered = Assert<
  Exclude<TauriCommandName, keyof TauriCommandContractMap> extends never ? true : false
>;
export type TauriNoExtraContracts = Assert<
  Exclude<keyof TauriCommandContractMap, TauriCommandName> extends never ? true : false
>;

export type KnownTauriCommandName = keyof TauriCommandContractMap;
export type TauriCommandArgs<TCommand extends KnownTauriCommandName> =
  TauriCommandContractMap[TCommand]['args'];
export type TauriCommandResult<TCommand extends KnownTauriCommandName> =
  TauriCommandContractMap[TCommand]['result'];
export type TauriCommandsWithArgs = {
  [TCommand in KnownTauriCommandName]: TauriCommandArgs<TCommand> extends undefined
    ? never
    : TCommand;
}[KnownTauriCommandName];
export type TauriCommandsWithoutArgs = Exclude<KnownTauriCommandName, TauriCommandsWithArgs>;
