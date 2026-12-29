#[cfg(target_os = "android")]
mod android_tls;
mod app_config_repository_bridge;
mod app_credential_bridge;
mod application_context;
#[cfg(test)]
mod application_context_tests;
mod asr_batch_bridge;
mod asr_bridge;
mod asr_streaming_bridge;
mod automation_bridge;
mod backup_bridge;
mod config_bridge;
mod dashboard_bridge;
mod diagnostics_bridge;
mod export_bridge;
mod history_mutation_bridge;
mod history_query_bridge;
mod json_bridge;
mod llm_bridge;
mod llm_runtime_bridge;
mod llm_task_bridge;
mod logger_bridge;
mod mapper;
mod model_bridge;
mod project_bridge;
mod recovery_bridge;
mod runtime_bridge;
mod sona_context;
mod speaker_bridge;
mod storage_usage_bridge;
mod sync_bridge;
mod sync_secret_store_bridge;
mod task_ledger_bridge;
pub use app_credential_bridge::FfiAppCredentialBridge;
pub use asr_batch_bridge::{
    FfiLocalAsrBatchRequest, FfiLocalAsrBatchResult, FfiLocalAsrModelFiles, FfiOnlineAsrApiKey,
    FfiOnlineAsrBatchProvider, FfiOnlineAsrBatchRequest, FfiOnlineAsrBatchResult,
    FfiOnlineAsrDynamicBatchRequest, FfiSpeakerProcessingConfig,
};
pub use asr_streaming_bridge::{FfiAsrStreamingObserver, FfiAsrStreamingSession};
pub use llm_task_bridge::FfiLlmTaskObserver;
pub use logger_bridge::FfiLogCallback;
pub use mapper::{
    FfiAsrEngine, FfiAsrInferenceMetric, FfiAsrMode, FfiAsrModelLoadMetric,
    FfiAsrRuntimeMetricsSnapshotV1, FfiAsrStreamingErrorEvent, FfiAsrTranscriptUpdateEvent,
    FfiAudioSourceV1, FfiAudioUsageCategoryV1, FfiAutomationExportConfigV1,
    FfiAutomationProcessedInputV1, FfiAutomationProcessedRecordV1, FfiAutomationProjectReferenceV1,
    FfiAutomationRepositoryInputV1, FfiAutomationRepositoryStateV1, FfiAutomationRuleInputV1,
    FfiAutomationRuleRecordV1, FfiAutomationRuleValidationResultV1, FfiAutomationStageConfigV1,
    FfiAutomationValidationExportConfigV1, FfiAutomationValidationRuleV1,
    FfiAutomationValidationStageConfigV1, FfiBackupApplyResultV1, FfiBackupManifestCountsV1,
    FfiBackupManifestScopesV1, FfiBackupManifestV1, FfiBatchSegmentationMode,
    FfiConfigMigrationResult, FfiContentStatsV1, FfiContentTrendPointV1, FfiDashboardSnapshotV1,
    FfiDashboardUsageBucketV1, FfiDatabaseUsageCategoryV1, FfiDiagnosticsConfigV1,
    FfiDiagnosticsDeviceOptionV1, FfiDiagnosticsDeviceProbeV1, FfiDiagnosticsInputV1,
    FfiDiagnosticsModelRuleV1, FfiDiagnosticsModelRulesV1, FfiDiagnosticsModelSummaryV1,
    FfiDiagnosticsPathStatusesV1, FfiDiagnosticsSelectedModelsV1, FfiDiagnosticsSnapshotV1,
    FfiDiscoveredVaultSummaryV1, FfiExportFormatV1, FfiExportModeV1,
    FfiExportTranscriptFileRequestV1, FfiExportTranscriptFileResultV1, FfiFileUsageCategoryV1,
    FfiGitHubMirrorStrategy, FfiHistoryAudioCleanupReportV1, FfiHistoryAudioStatusV1,
    FfiHistoryCommitTranscriptEditRequestV1, FfiHistoryCommitTranscriptEditResultV1,
    FfiHistoryCompleteLiveDraftRequestV1, FfiHistoryCreateLiveDraftRequestV1,
    FfiHistoryCreateTranscriptSnapshotRequestV1, FfiHistoryDeleteItemsRequestV1,
    FfiHistoryDeleteTranscriptSnapshotRequestV1, FfiHistoryDraftSourcePatchV1,
    FfiHistoryDraftSourceV1, FfiHistoryItemKindV1, FfiHistoryItemMetaPatchV1,
    FfiHistoryItemRecordV1, FfiHistoryItemStatusV1, FfiHistoryProjectCountEntryV1,
    FfiHistorySaveImportedFileRequestV1, FfiHistorySaveRecordingRequestV1,
    FfiHistorySearchMatchEntryV1, FfiHistorySummaryPayloadV1, FfiHistoryTrashItemsRequestV1,
    FfiHistoryUpdateItemMetaRequestV1, FfiHistoryUpdateProjectAssignmentsRequestV1,
    FfiHistoryUpdateTranscriptRequestV1, FfiHistoryUpdateTranscriptSnapshotMetaRequestV1,
    FfiHistoryWorkspaceDateFilterV1, FfiHistoryWorkspaceFilterTypeV1,
    FfiHistoryWorkspaceItemCountsV1, FfiHistoryWorkspaceItemSearchMatchV1,
    FfiHistoryWorkspaceQueryRequestV1, FfiHistoryWorkspaceQueryResultV1,
    FfiHistoryWorkspaceScopeV1, FfiHistoryWorkspaceSearchRangeV1,
    FfiHistoryWorkspaceSearchSnippetV1, FfiHistoryWorkspaceSortOrderV1,
    FfiHistoryWorkspaceSummaryV1, FfiHuggingFaceMirrorStrategy, FfiHybridLogicalClockV1,
    FfiInstalledLocalAsrModel, FfiInterruptedDownloadInfo, FfiLiveRecordingDraftResultV1,
    FfiLlmCapabilityPolicyV1, FfiLlmCompletionOptionsV1, FfiLlmCompletionRequestV1,
    FfiLlmCompletionResponse, FfiLlmConfig, FfiLlmExecutionMetadata, FfiLlmGenerateRequestV1,
    FfiLlmGenerateSourceV1, FfiLlmModality, FfiLlmModelMetadataSource, FfiLlmModelSummary,
    FfiLlmModelsRequestV1, FfiLlmPromptCachePolicyV1, FfiLlmPromptChunk, FfiLlmProvider,
    FfiLlmProviderDefaults, FfiLlmProviderStrategy, FfiLlmReasoningMode, FfiLlmResponseFormatKind,
    FfiLlmResponseFormatV1, FfiLlmSegmentInput, FfiLlmTaskChunk, FfiLlmTaskFinal,
    FfiLlmTaskProgress, FfiLlmTaskText, FfiLlmTaskType, FfiLlmThinkingLevel, FfiLlmTokenUsage,
    FfiLlmUsageDashboardStatsV1, FfiMirrorPreferences, FfiModelArtifact, FfiModelCatalogGroup,
    FfiModelCatalogModel, FfiModelCatalogPathMatchToken, FfiModelCatalogRestoreDefaults,
    FfiModelCatalogSection, FfiModelCatalogSectionType, FfiModelCatalogSelectedIds,
    FfiModelCatalogSelectionOptions, FfiModelCatalogSnapshot, FfiModelDependencyConfigKey,
    FfiModelDependencyRequest, FfiModelDependencyRequestsForModel, FfiModelFileConfig,
    FfiModelIdByNormalizedPathEntry, FfiModelLabel, FfiModelPathByIdEntry, FfiModelRatings,
    FfiModelRules, FfiModelSelectionOption, FfiModelSelectionPaths, FfiOnlineAsrBatchCapability,
    FfiOnlineAsrCapability, FfiOnlineAsrLocalFileBatchMode, FfiOnlineAsrProvider,
    FfiOnlineAsrProviderRequest, FfiOnlineAsrProviderSpec, FfiOnlineAsrSupportedModel,
    FfiOnlineAsrUiField, FfiOverviewStatsV1, FfiPairingBundleV1, FfiPairingSecretModeV1,
    FfiPolishMode, FfiPolishSegmentsRequest, FfiPolishedSegment, FfiPreparedBackupImportV1,
    FfiPresetModel, FfiProjectCreateInputV1, FfiProjectRecordV1, FfiProjectRepositorySnapshotV1,
    FfiProjectUpdateInputV1, FfiRecoveredQueueItemV1, FfiRecoveredTranscriptSegmentV1,
    FfiRecoveredTranscriptTimingUnitV1, FfiRecoveredTranscriptTimingV1, FfiRecoveryFileStatV1,
    FfiRecoveryItemInputV1, FfiRecoveryItemStageV1, FfiRecoveryQueueStatusV1,
    FfiRecoveryResolutionV1, FfiRecoverySnapshotV1, FfiRecoverySourceV1,
    FfiRequiredCompanionModels, FfiResolvedModelDownload, FfiRuntimeEnvironmentStatusV1,
    FfiRuntimePathKind, FfiRuntimePathStatus, FfiSecret, FfiSpeakerAttribution,
    FfiSpeakerCandidate, FfiSpeakerChangeV1, FfiSpeakerFilterV1, FfiSpeakerGroupV1,
    FfiSpeakerLeaderV1, FfiSpeakerPreviewV1, FfiSpeakerProfileChoiceV1, FfiSpeakerProfileSampleV1,
    FfiSpeakerProfileV1, FfiSpeakerReviewV1, FfiSpeakerStatsV1, FfiSpeakerSuggestionV1,
    FfiSpeakerTag, FfiSqliteIndexUsageEntryV1, FfiSqliteUsageSummaryV1,
    FfiStorageUsageCategoriesV1, FfiStorageUsageSnapshotV1, FfiStringPatchV1,
    FfiSummarizeTranscriptRequest, FfiSummarySegmentInput, FfiSummaryTemplateConfig,
    FfiSyncActivityEntryV1, FfiSyncActivityOutcomeV1, FfiSyncActivityTriggerV1,
    FfiSyncCausalContextV1, FfiSyncChangePasswordRequestV1, FfiSyncConflictDetailV1,
    FfiSyncConflictKindV1, FfiSyncConflictResolutionV1, FfiSyncConflictSummaryV1,
    FfiSyncCreatePairingBundleRequestV1, FfiSyncCreateRequestV1, FfiSyncCreateResultV1,
    FfiSyncCredentialScopesV1, FfiSyncDevicePlatformV1, FfiSyncDeviceRecordV1, FfiSyncEntityKeyV1,
    FfiSyncEntityKindV1, FfiSyncErrorSnapshotV1, FfiSyncJoinPreviewV1, FfiSyncJoinRequestV1,
    FfiSyncJoinWithPairingTokenRequestV1, FfiSyncLifecycleStateV1, FfiSyncOperationKindV1,
    FfiSyncOperationV1, FfiSyncPairingInfoV1, FfiSyncPresetV1, FfiSyncProviderDescriptorV1,
    FfiSyncProviderInputV1, FfiSyncRunResultV1, FfiSyncScopeConfigV1, FfiSyncStatusSnapshotV1,
    FfiSyncUnlockRequestV1, FfiSyncVersionV1, FfiTaskLedgerKindV1, FfiTaskLedgerPatchV1,
    FfiTaskLedgerRecordV1, FfiTaskLedgerSnapshotV1, FfiTaskLedgerStatusV1, FfiTimestampSupportHint,
    FfiTranscriptDiffRowV1, FfiTranscriptDiffStatusV1, FfiTranscriptEditOperationV1,
    FfiTranscriptSegment, FfiTranscriptSnapshotMetadataV1, FfiTranscriptSnapshotReasonV1,
    FfiTranscriptSnapshotRecordV1, FfiTranscriptSummaryRecordV1, FfiTranscriptTiming,
    FfiTranscriptTimingLevel, FfiTranscriptTimingSource, FfiTranscriptTimingUnit,
    FfiTranscriptUpdate, FfiTranslateSegmentsRequest, FfiTranslatedSegment, FfiUsageBreakdownV1,
    FfiUsageTrendPointV1, FfiVoiceTypingReadinessV1, FfiVolcengineDoubaoAsrConfig,
    FfiWebviewCacheUsageCategoryV1,
};
pub use model_bridge::{
    FfiDownloadCancelHandle, FfiInstalledCompanionModel, FfiInstalledSpeakerModel,
    FfiModelDownloadObserver, FfiModelDownloadProgress, FfiModelDownloadStage,
};
pub use sona_context::SonaContext;
use std::sync::Arc;
pub use sync_secret_store_bridge::FfiSecretStore;

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum SonaCoreBindingError {
    #[error("{reason}")]
    InvalidInput { reason: String },
    #[error("{reason}")]
    Recovery { reason: String },
    #[error("{reason}")]
    TaskLedger { reason: String },
    #[error("{reason}")]
    Automation { reason: String },
    #[error("{reason}")]
    Project { reason: String },
    #[error("{reason}")]
    AsrRuntime { code: String, reason: String },
    #[error("{reason}")]
    LlmRuntime {
        code: String,
        reason: String,
        retry_after_ms: Option<u64>,
    },
    #[error("{reason}")]
    ConfigRepository { reason: String },
    #[error("{reason}")]
    Dashboard { reason: String },
    #[error("{reason}")]
    Diagnostics { reason: String },
    #[error("{reason}")]
    StorageUsage { reason: String },
    #[error("{reason}")]
    Export { reason: String },
    #[error("{reason}")]
    HistoryQuery { reason: String },
    #[error("{reason}")]
    HistoryMutation { reason: String },
    #[error("{reason}")]
    Backup { reason: String },
    #[error("{reason}")]
    Sync { code: String, reason: String },
    #[error("{reason}")]
    ModelDownload { code: String, reason: String },
}

pub type SonaCoreBindingResult<T> = Result<T, SonaCoreBindingError>;

impl From<sona_core::ports::asr::AsrPortError> for SonaCoreBindingError {
    fn from(error: sona_core::ports::asr::AsrPortError) -> Self {
        Self::AsrRuntime {
            code: error.code().to_string(),
            reason: error.message.clone(),
        }
    }
}

#[uniffi::export]
pub fn init_mobile_logger(
    callback: Option<Box<dyn FfiLogCallback>>,
    max_level: Option<String>,
) -> bool {
    logger_bridge::init_mobile_logger_impl(callback, max_level)
}

#[uniffi::export]
pub fn load_project_repository_state_json(app_data_dir: String) -> SonaCoreBindingResult<String> {
    project_bridge::load_project_repository_state_json(app_data_dir)
}

#[uniffi::export]
pub fn load_project_repository_v1(
    app_data_dir: String,
) -> SonaCoreBindingResult<FfiProjectRepositorySnapshotV1> {
    project_bridge::load_project_repository_v1(app_data_dir)
}

#[uniffi::export]
pub fn replace_projects_json(
    app_data_dir: String,
    projects_json: String,
) -> SonaCoreBindingResult<()> {
    project_bridge::replace_projects_json(app_data_dir, projects_json)
}

#[uniffi::export]
pub fn replace_projects_v1(
    app_data_dir: String,
    projects: Vec<FfiProjectRecordV1>,
) -> SonaCoreBindingResult<()> {
    project_bridge::replace_projects_v1(app_data_dir, projects)
}

#[uniffi::export]
pub fn create_project_json(
    app_data_dir: String,
    input_json: String,
) -> SonaCoreBindingResult<String> {
    project_bridge::create_project_json(app_data_dir, input_json)
}

#[uniffi::export]
pub fn create_project_v1(
    app_data_dir: String,
    input: FfiProjectCreateInputV1,
) -> SonaCoreBindingResult<FfiProjectRecordV1> {
    project_bridge::create_project_v1(app_data_dir, input)
}

#[uniffi::export]
pub fn update_project_json(
    app_data_dir: String,
    project_id: String,
    updates_json: String,
) -> SonaCoreBindingResult<String> {
    project_bridge::update_project_json(app_data_dir, project_id, updates_json)
}

#[uniffi::export]
pub fn update_project_v1(
    app_data_dir: String,
    project_id: String,
    updates: FfiProjectUpdateInputV1,
) -> SonaCoreBindingResult<Option<FfiProjectRecordV1>> {
    project_bridge::update_project_v1(app_data_dir, project_id, updates)
}

#[uniffi::export]
pub fn delete_project(app_data_dir: String, project_id: String) -> SonaCoreBindingResult<()> {
    project_bridge::delete_project(app_data_dir, project_id)
}

#[uniffi::export]
pub fn delete_project_v1(app_data_dir: String, project_id: String) -> SonaCoreBindingResult<()> {
    project_bridge::delete_project_v1(app_data_dir, project_id)
}

#[uniffi::export]
pub fn reorder_projects_json(
    app_data_dir: String,
    project_ids_json: String,
) -> SonaCoreBindingResult<String> {
    project_bridge::reorder_projects_json(app_data_dir, project_ids_json)
}

#[uniffi::export]
pub fn reorder_projects_v1(
    app_data_dir: String,
    project_ids: Vec<String>,
) -> SonaCoreBindingResult<Vec<FfiProjectRecordV1>> {
    project_bridge::reorder_projects_v1(app_data_dir, project_ids)
}

#[uniffi::export]
pub fn set_active_project_id(
    app_data_dir: String,
    project_id: Option<String>,
) -> SonaCoreBindingResult<()> {
    project_bridge::set_active_project_id(app_data_dir, project_id)
}

#[uniffi::export]
pub fn set_active_project_id_v1(
    app_data_dir: String,
    project_id: Option<String>,
) -> SonaCoreBindingResult<()> {
    project_bridge::set_active_project_id_v1(app_data_dir, project_id)
}

#[uniffi::export]
pub fn load_recovery_snapshot_json(app_data_dir: String) -> SonaCoreBindingResult<String> {
    recovery_bridge::load_recovery_snapshot_json(app_data_dir)
}

#[uniffi::export]
pub fn load_recovery_snapshot_v1(
    app_data_dir: String,
) -> SonaCoreBindingResult<FfiRecoverySnapshotV1> {
    recovery_bridge::load_recovery_snapshot_v1(app_data_dir)
}

#[uniffi::export]
pub fn save_recovery_snapshot_json(
    app_data_dir: String,
    items_json: String,
) -> SonaCoreBindingResult<String> {
    recovery_bridge::save_recovery_snapshot_json(app_data_dir, items_json)
}

#[uniffi::export]
pub fn save_recovery_snapshot_v1(
    app_data_dir: String,
    items: Vec<FfiRecoveryItemInputV1>,
) -> SonaCoreBindingResult<FfiRecoverySnapshotV1> {
    recovery_bridge::save_recovery_snapshot_v1(app_data_dir, items)
}

#[uniffi::export]
pub fn persist_recovery_queue_snapshot_json(
    app_data_dir: String,
    queue_items_json: String,
    resolved_ids: Vec<String>,
) -> SonaCoreBindingResult<String> {
    recovery_bridge::persist_recovery_queue_snapshot_json(
        app_data_dir,
        queue_items_json,
        resolved_ids,
    )
}

#[uniffi::export]
pub fn persist_recovery_queue_snapshot_v1(
    app_data_dir: String,
    queue_items: Vec<FfiRecoveryItemInputV1>,
    resolved_ids: Vec<String>,
) -> SonaCoreBindingResult<FfiRecoverySnapshotV1> {
    recovery_bridge::persist_recovery_queue_snapshot_v1(app_data_dir, queue_items, resolved_ids)
}

#[uniffi::export]
pub fn load_task_ledger_snapshot_json(app_data_dir: String) -> SonaCoreBindingResult<String> {
    task_ledger_bridge::load_task_ledger_snapshot_json(app_data_dir)
}

#[uniffi::export]
pub fn load_task_ledger_snapshot_v1(
    app_data_dir: String,
) -> SonaCoreBindingResult<FfiTaskLedgerSnapshotV1> {
    task_ledger_bridge::load_task_ledger_snapshot_v1(app_data_dir)
}

#[uniffi::export]
pub fn upsert_task_ledger_record_json(
    app_data_dir: String,
    record_json: String,
) -> SonaCoreBindingResult<String> {
    task_ledger_bridge::upsert_task_ledger_record_json(app_data_dir, record_json)
}

#[uniffi::export]
pub fn upsert_task_ledger_record_v1(
    app_data_dir: String,
    record: FfiTaskLedgerRecordV1,
) -> SonaCoreBindingResult<FfiTaskLedgerSnapshotV1> {
    task_ledger_bridge::upsert_task_ledger_record_v1(app_data_dir, record)
}

#[uniffi::export]
pub fn patch_task_ledger_record_json(
    app_data_dir: String,
    id: String,
    patch_json: String,
) -> SonaCoreBindingResult<String> {
    task_ledger_bridge::patch_task_ledger_record_json(app_data_dir, id, patch_json)
}

#[uniffi::export]
pub fn patch_task_ledger_record_v1(
    app_data_dir: String,
    id: String,
    patch: FfiTaskLedgerPatchV1,
) -> SonaCoreBindingResult<FfiTaskLedgerSnapshotV1> {
    task_ledger_bridge::patch_task_ledger_record_v1(app_data_dir, id, patch)
}

#[uniffi::export]
pub fn remove_task_ledger_record_json(
    app_data_dir: String,
    id: String,
) -> SonaCoreBindingResult<String> {
    task_ledger_bridge::remove_task_ledger_record_json(app_data_dir, id)
}

#[uniffi::export]
pub fn remove_task_ledger_record_v1(
    app_data_dir: String,
    id: String,
) -> SonaCoreBindingResult<FfiTaskLedgerSnapshotV1> {
    task_ledger_bridge::remove_task_ledger_record_v1(app_data_dir, id)
}

#[uniffi::export]
pub fn clear_resolved_task_ledger_records_json(
    app_data_dir: String,
) -> SonaCoreBindingResult<String> {
    task_ledger_bridge::clear_resolved_task_ledger_records_json(app_data_dir)
}

#[uniffi::export]
pub fn clear_resolved_task_ledger_records_v1(
    app_data_dir: String,
) -> SonaCoreBindingResult<FfiTaskLedgerSnapshotV1> {
    task_ledger_bridge::clear_resolved_task_ledger_records_v1(app_data_dir)
}

#[uniffi::export]
pub fn load_automation_repository_state_json(
    app_data_dir: String,
) -> SonaCoreBindingResult<String> {
    automation_bridge::load_automation_repository_state_json(app_data_dir)
}

#[uniffi::export]
pub fn load_automation_repository_state_v1(
    app_data_dir: String,
) -> SonaCoreBindingResult<FfiAutomationRepositoryStateV1> {
    automation_bridge::load_automation_repository_state_v1(app_data_dir)
}

#[uniffi::export]
pub fn replace_automation_rules_json(
    app_data_dir: String,
    rules_json: String,
) -> SonaCoreBindingResult<String> {
    automation_bridge::replace_automation_rules_json(app_data_dir, rules_json)
}

#[uniffi::export]
pub fn replace_automation_rules_v1(
    app_data_dir: String,
    rules: Vec<FfiAutomationRuleInputV1>,
) -> SonaCoreBindingResult<FfiAutomationRepositoryStateV1> {
    automation_bridge::replace_automation_rules_v1(app_data_dir, rules)
}

#[uniffi::export]
pub fn replace_automation_processed_entries_json(
    app_data_dir: String,
    entries_json: String,
) -> SonaCoreBindingResult<String> {
    automation_bridge::replace_automation_processed_entries_json(app_data_dir, entries_json)
}

#[uniffi::export]
pub fn replace_automation_processed_entries_v1(
    app_data_dir: String,
    entries: Vec<FfiAutomationProcessedInputV1>,
) -> SonaCoreBindingResult<FfiAutomationRepositoryStateV1> {
    automation_bridge::replace_automation_processed_entries_v1(app_data_dir, entries)
}

#[uniffi::export]
pub fn replace_automation_repository_state_json(
    app_data_dir: String,
    state_json: String,
) -> SonaCoreBindingResult<String> {
    automation_bridge::replace_automation_repository_state_json(app_data_dir, state_json)
}

#[uniffi::export]
pub fn replace_automation_repository_state_v1(
    app_data_dir: String,
    input: FfiAutomationRepositoryInputV1,
) -> SonaCoreBindingResult<FfiAutomationRepositoryStateV1> {
    automation_bridge::replace_automation_repository_state_v1(app_data_dir, input)
}

#[uniffi::export]
pub fn validate_automation_rule_activation_json(
    rule_json: String,
    global_config_json: String,
    project_json: Option<String>,
) -> SonaCoreBindingResult<String> {
    automation_bridge::validate_automation_rule_activation_json(
        rule_json,
        global_config_json,
        project_json,
    )
}

#[uniffi::export]
pub fn validate_automation_rule_activation_v1(
    rule: FfiAutomationValidationRuleV1,
    global_config_json: String,
    projects: Vec<FfiAutomationProjectReferenceV1>,
) -> SonaCoreBindingResult<FfiAutomationRuleValidationResultV1> {
    automation_bridge::validate_automation_rule_activation_v1(rule, global_config_json, projects)
}

#[uniffi::export]
pub fn normalize_export_format(value: String) -> SonaCoreBindingResult<String> {
    runtime_bridge::normalize_export_format(value)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn export_transcript_file_json(input_json: String) -> SonaCoreBindingResult<String> {
    export_bridge::export_transcript_file_json(input_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn export_transcript_file_v1(
    request: FfiExportTranscriptFileRequestV1,
) -> SonaCoreBindingResult<FfiExportTranscriptFileResultV1> {
    export_bridge::export_transcript_file_v1(request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn export_backup_archive_json(
    app_data_dir: String,
    archive_path: String,
    app_version: String,
) -> SonaCoreBindingResult<String> {
    backup_bridge::export_backup_archive_json(app_data_dir, archive_path, app_version).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn inspect_backup_archive_json(archive_path: String) -> SonaCoreBindingResult<String> {
    backup_bridge::inspect_backup_archive_json(archive_path).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn import_backup_archive_json(
    app_data_dir: String,
    archive_path: String,
    default_rule_set_name: String,
    confirm_replace: bool,
) -> SonaCoreBindingResult<String> {
    backup_bridge::import_backup_archive_json(
        app_data_dir,
        archive_path,
        default_rule_set_name,
        confirm_replace,
    )
    .await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn export_backup_archive_v1(
    app_data_dir: String,
    archive_path: String,
    app_version: String,
) -> SonaCoreBindingResult<FfiBackupManifestV1> {
    backup_bridge::export_backup_archive_v1(app_data_dir, archive_path, app_version).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn inspect_backup_archive_v1(
    archive_path: String,
) -> SonaCoreBindingResult<FfiPreparedBackupImportV1> {
    backup_bridge::inspect_backup_archive_v1(archive_path).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn import_backup_archive_v1(
    app_data_dir: String,
    archive_path: String,
    default_rule_set_name: String,
    confirm_replace: bool,
) -> SonaCoreBindingResult<FfiBackupApplyResultV1> {
    backup_bridge::import_backup_archive_v1(
        app_data_dir,
        archive_path,
        default_rule_set_name,
        confirm_replace,
    )
    .await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_test_provider_json(config_json: String) -> SonaCoreBindingResult<String> {
    sync_bridge::test_provider_json(config_json).await
}

#[uniffi::export]
pub fn register_sync_secret_store(store: std::sync::Arc<dyn FfiSecretStore>) {
    sync_bridge::register_sync_secret_store(store);
}

#[uniffi::export]
pub fn register_sync_secret_store_for_app_data_dir(
    app_data_dir: String,
    store: std::sync::Arc<dyn FfiSecretStore>,
) -> SonaCoreBindingResult<()> {
    sync_bridge::register_sync_secret_store_for_app_data_dir(&app_data_dir, store)
}

#[uniffi::export]
pub fn register_app_credential_bridge(bridge: std::sync::Arc<dyn FfiAppCredentialBridge>) {
    sync_bridge::register_app_credential_bridge(bridge);
}

#[uniffi::export]
pub fn register_app_credential_bridge_for_app_data_dir(
    app_data_dir: String,
    bridge: std::sync::Arc<dyn FfiAppCredentialBridge>,
) -> SonaCoreBindingResult<()> {
    sync_bridge::register_app_credential_bridge_for_app_data_dir(&app_data_dir, bridge)
}

#[uniffi::export]
pub fn release_application_context(app_data_dir: String) -> SonaCoreBindingResult<bool> {
    application_context::release_application_context(app_data_dir).map_err(|error| {
        SonaCoreBindingError::InvalidInput {
            reason: error.to_string(),
        }
    })
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_get_status_json(app_data_dir: String) -> SonaCoreBindingResult<String> {
    sync_bridge::get_status_json(app_data_dir).await
}
#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_discover_vaults_json(
    app_data_dir: String,
    provider_json: String,
) -> SonaCoreBindingResult<String> {
    sync_bridge::discover_vaults_json(app_data_dir, provider_json).await
}

#[uniffi::export]
pub fn sync_get_pairing_info_json(app_data_dir: String) -> SonaCoreBindingResult<String> {
    sync_bridge::get_pairing_info_json(app_data_dir)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_create_vault_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    sync_bridge::create_vault_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_preview_join_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    sync_bridge::preview_join_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_join_vault_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    sync_bridge::join_vault_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_unlock_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    sync_bridge::unlock_json(app_data_dir, request_json, false).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_unlock_with_recovery_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    sync_bridge::unlock_json(app_data_dir, request_json, true).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_lock(app_data_dir: String) -> SonaCoreBindingResult<()> {
    sync_bridge::lock(app_data_dir).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_set_paused_json(
    app_data_dir: String,
    paused: bool,
) -> SonaCoreBindingResult<String> {
    sync_bridge::set_paused_json(app_data_dir, paused).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_disconnect_json(app_data_dir: String) -> SonaCoreBindingResult<String> {
    sync_bridge::disconnect_json(app_data_dir).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_run_now_json(app_data_dir: String) -> SonaCoreBindingResult<String> {
    sync_bridge::run_now_json(app_data_dir).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_change_preset_json(
    app_data_dir: String,
    preset_json: String,
    confirm_shrink: bool,
) -> SonaCoreBindingResult<String> {
    sync_bridge::change_preset_json(app_data_dir, preset_json, confirm_shrink).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_has_saved_provider_credential(
    app_data_dir: String,
) -> SonaCoreBindingResult<bool> {
    sync_bridge::has_saved_provider_credential(app_data_dir).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_create_pairing_bundle_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    sync_bridge::create_pairing_bundle_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_join_with_pairing_token_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    sync_bridge::join_with_pairing_token_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_update_scope_json(
    app_data_dir: String,
    scope_json: String,
) -> SonaCoreBindingResult<String> {
    sync_bridge::update_scope_json(app_data_dir, scope_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_upgrade_remote_vault_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    sync_bridge::upgrade_remote_vault_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_change_master_password_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<()> {
    sync_bridge::change_master_password_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_generate_recovery_key(app_data_dir: String) -> SonaCoreBindingResult<String> {
    sync_bridge::generate_recovery_key(app_data_dir).await
}

#[uniffi::export]
pub fn sync_list_conflicts_json(app_data_dir: String) -> SonaCoreBindingResult<String> {
    sync_bridge::list_conflicts_json(app_data_dir)
}

#[uniffi::export]
pub fn sync_get_conflict_json(
    app_data_dir: String,
    conflict_id: String,
) -> SonaCoreBindingResult<String> {
    sync_bridge::get_conflict_json(app_data_dir, conflict_id)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_resolve_conflict_json(
    app_data_dir: String,
    conflict_id: String,
    resolution_json: String,
) -> SonaCoreBindingResult<()> {
    sync_bridge::resolve_conflict_json(app_data_dir, conflict_id, resolution_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_test_provider_v1(
    provider: FfiSyncProviderInputV1,
) -> SonaCoreBindingResult<FfiSyncProviderDescriptorV1> {
    sync_bridge::test_provider_v1(provider).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_get_status_v1(
    app_data_dir: String,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    sync_bridge::get_status_v1(app_data_dir).await
}
#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_discover_vaults_v1(
    app_data_dir: String,
    provider: FfiSyncProviderInputV1,
) -> SonaCoreBindingResult<Vec<FfiDiscoveredVaultSummaryV1>> {
    sync_bridge::discover_vaults_v1(app_data_dir, provider).await
}

#[uniffi::export]
pub fn sync_get_pairing_info_v1(
    app_data_dir: String,
) -> SonaCoreBindingResult<Option<FfiSyncPairingInfoV1>> {
    sync_bridge::get_pairing_info_v1(app_data_dir)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_create_vault_v1(
    app_data_dir: String,
    request: FfiSyncCreateRequestV1,
) -> SonaCoreBindingResult<FfiSyncCreateResultV1> {
    sync_bridge::create_vault_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_preview_join_v1(
    app_data_dir: String,
    request: FfiSyncJoinRequestV1,
) -> SonaCoreBindingResult<FfiSyncJoinPreviewV1> {
    sync_bridge::preview_join_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_join_vault_v1(
    app_data_dir: String,
    request: FfiSyncJoinRequestV1,
) -> SonaCoreBindingResult<FfiSyncRunResultV1> {
    sync_bridge::join_vault_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_unlock_v1(
    app_data_dir: String,
    request: FfiSyncUnlockRequestV1,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    sync_bridge::unlock_v1(app_data_dir, request, false).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_unlock_with_recovery_v1(
    app_data_dir: String,
    request: FfiSyncUnlockRequestV1,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    sync_bridge::unlock_v1(app_data_dir, request, true).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_set_paused_v1(
    app_data_dir: String,
    paused: bool,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    sync_bridge::set_paused_v1(app_data_dir, paused).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_disconnect_v1(
    app_data_dir: String,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    sync_bridge::disconnect_v1(app_data_dir).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_run_now_v1(app_data_dir: String) -> SonaCoreBindingResult<FfiSyncRunResultV1> {
    sync_bridge::run_now_v1(app_data_dir).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_change_preset_v1(
    app_data_dir: String,
    preset: FfiSyncPresetV1,
    confirm_shrink: bool,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    sync_bridge::change_preset_v1(app_data_dir, preset, confirm_shrink).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_create_pairing_bundle_v1(
    app_data_dir: String,
    request: FfiSyncCreatePairingBundleRequestV1,
) -> SonaCoreBindingResult<Arc<FfiPairingBundleV1>> {
    sync_bridge::create_pairing_bundle_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_join_with_pairing_token_v1(
    app_data_dir: String,
    request: FfiSyncJoinWithPairingTokenRequestV1,
) -> SonaCoreBindingResult<FfiSyncRunResultV1> {
    sync_bridge::join_with_pairing_token_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_update_scope_v1(
    app_data_dir: String,
    scope: FfiSyncScopeConfigV1,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    sync_bridge::update_scope_v1(app_data_dir, scope).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_upgrade_remote_vault_v1(
    app_data_dir: String,
    request: FfiSyncJoinRequestV1,
) -> SonaCoreBindingResult<FfiSyncPresetV1> {
    sync_bridge::upgrade_remote_vault_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_upgrade_current_vault_v1(
    app_data_dir: String,
    master_password: Arc<FfiSecret>,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    sync_bridge::upgrade_current_vault_v1(app_data_dir, master_password).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_upgrade_locked_vault_v1(
    app_data_dir: String,
    request: FfiSyncUnlockRequestV1,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    sync_bridge::upgrade_locked_vault_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_change_master_password_v1(
    app_data_dir: String,
    request: FfiSyncChangePasswordRequestV1,
) -> SonaCoreBindingResult<()> {
    sync_bridge::change_master_password_v1(app_data_dir, request).await
}

#[uniffi::export]
pub fn sync_list_conflicts_v1(
    app_data_dir: String,
) -> SonaCoreBindingResult<Vec<FfiSyncConflictSummaryV1>> {
    sync_bridge::list_conflicts_v1(app_data_dir)
}

#[uniffi::export]
pub fn sync_get_conflict_v1(
    app_data_dir: String,
    conflict_id: String,
) -> SonaCoreBindingResult<Option<FfiSyncConflictDetailV1>> {
    sync_bridge::get_conflict_v1(app_data_dir, conflict_id)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_resolve_conflict_v1(
    app_data_dir: String,
    conflict_id: String,
    resolution: FfiSyncConflictResolutionV1,
) -> SonaCoreBindingResult<()> {
    sync_bridge::resolve_conflict_v1(app_data_dir, conflict_id, resolution).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_run_with_trigger_v1(
    app_data_dir: String,
    trigger: FfiSyncActivityTriggerV1,
) -> SonaCoreBindingResult<FfiSyncRunResultV1> {
    sync_bridge::run_with_trigger_v1(app_data_dir, trigger).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_update_provider_config_v1(
    app_data_dir: String,
    provider: FfiSyncProviderInputV1,
) -> SonaCoreBindingResult<FfiSyncPairingInfoV1> {
    sync_bridge::update_provider_config_v1(app_data_dir, provider).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_list_devices_v1(
    app_data_dir: String,
) -> SonaCoreBindingResult<Vec<FfiSyncDeviceRecordV1>> {
    sync_bridge::list_devices_v1(app_data_dir).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_rename_current_device_v1(
    app_data_dir: String,
    display_name: String,
) -> SonaCoreBindingResult<FfiSyncDeviceRecordV1> {
    sync_bridge::rename_current_device_v1(app_data_dir, display_name).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_remove_device_v1(
    app_data_dir: String,
    device_id: String,
) -> SonaCoreBindingResult<()> {
    sync_bridge::remove_device_v1(app_data_dir, device_id).await
}

#[uniffi::export]
pub fn sync_list_activity_logs_v1(
    app_data_dir: String,
    limit: u32,
) -> SonaCoreBindingResult<Vec<FfiSyncActivityEntryV1>> {
    sync_bridge::list_activity_logs_v1(app_data_dir, limit)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn list_history_items_json(
    app_data_dir: String,
    limit: Option<u64>,
    offset: Option<u64>,
) -> SonaCoreBindingResult<String> {
    history_query_bridge::list_history_items_json(app_data_dir, limit, offset).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn list_history_items_v1(
    app_data_dir: String,
    limit: Option<u64>,
    offset: Option<u64>,
) -> SonaCoreBindingResult<Vec<FfiHistoryItemRecordV1>> {
    history_query_bridge::list_history_items_v1(app_data_dir, limit, offset).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn get_history_item_v1(
    app_data_dir: String,
    history_id: String,
) -> SonaCoreBindingResult<Option<FfiHistoryItemRecordV1>> {
    history_query_bridge::get_history_item_v1(app_data_dir, history_id).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn query_history_workspace_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    history_query_bridge::query_history_workspace_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn query_history_workspace_v1(
    app_data_dir: String,
    request: FfiHistoryWorkspaceQueryRequestV1,
) -> SonaCoreBindingResult<FfiHistoryWorkspaceQueryResultV1> {
    history_query_bridge::query_history_workspace_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn load_history_transcript_json(
    app_data_dir: String,
    history_id: String,
) -> SonaCoreBindingResult<String> {
    history_query_bridge::load_history_transcript_json(app_data_dir, history_id).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn load_history_transcript_v1(
    app_data_dir: String,
    history_id: String,
) -> SonaCoreBindingResult<Option<Vec<FfiTranscriptSegment>>> {
    history_query_bridge::load_history_transcript_v1(app_data_dir, history_id).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn preview_history_audio_cleanup_v1(
    app_data_dir: String,
    retention_days: u64,
    exclude_history_ids: Vec<String>,
) -> SonaCoreBindingResult<FfiHistoryAudioCleanupReportV1> {
    history_mutation_bridge::history_audio_cleanup_v1(
        app_data_dir,
        retention_days,
        exclude_history_ids,
        false,
    )
    .await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn cleanup_history_audio_v1(
    app_data_dir: String,
    retention_days: u64,
    exclude_history_ids: Vec<String>,
) -> SonaCoreBindingResult<FfiHistoryAudioCleanupReportV1> {
    history_mutation_bridge::history_audio_cleanup_v1(
        app_data_dir,
        retention_days,
        exclude_history_ids,
        true,
    )
    .await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn resolve_history_audio_source_v1(
    app_data_dir: String,
    history_id: String,
) -> SonaCoreBindingResult<Option<String>> {
    history_query_bridge::resolve_history_audio_source_v1(app_data_dir, history_id).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn list_history_transcript_snapshots_json(
    app_data_dir: String,
    history_id: String,
) -> SonaCoreBindingResult<String> {
    history_query_bridge::list_history_transcript_snapshots_json(app_data_dir, history_id).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn list_history_transcript_snapshots_v1(
    app_data_dir: String,
    history_id: String,
) -> SonaCoreBindingResult<Vec<FfiTranscriptSnapshotMetadataV1>> {
    history_query_bridge::list_history_transcript_snapshots_v1(app_data_dir, history_id).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn load_history_transcript_snapshot_json(
    app_data_dir: String,
    history_id: String,
    snapshot_id: String,
) -> SonaCoreBindingResult<String> {
    history_query_bridge::load_history_transcript_snapshot_json(
        app_data_dir,
        history_id,
        snapshot_id,
    )
    .await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn load_history_transcript_snapshot_v1(
    app_data_dir: String,
    history_id: String,
    snapshot_id: String,
) -> SonaCoreBindingResult<Option<FfiTranscriptSnapshotRecordV1>> {
    history_query_bridge::load_history_transcript_snapshot_v1(app_data_dir, history_id, snapshot_id)
        .await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn create_history_live_draft_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    history_mutation_bridge::create_history_live_draft_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn create_history_live_draft_v1(
    app_data_dir: String,
    request: FfiHistoryCreateLiveDraftRequestV1,
) -> SonaCoreBindingResult<FfiLiveRecordingDraftResultV1> {
    history_mutation_bridge::create_history_live_draft_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn complete_history_live_draft_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    history_mutation_bridge::complete_history_live_draft_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn complete_history_live_draft_v1(
    app_data_dir: String,
    request: FfiHistoryCompleteLiveDraftRequestV1,
) -> SonaCoreBindingResult<FfiHistoryItemRecordV1> {
    history_mutation_bridge::complete_history_live_draft_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn save_history_recording_json(
    app_data_dir: String,
    request_json: String,
    audio_bytes: Option<Vec<u8>>,
    native_audio_path: Option<String>,
) -> SonaCoreBindingResult<String> {
    history_mutation_bridge::save_history_recording_json(
        app_data_dir,
        request_json,
        audio_bytes,
        native_audio_path,
    )
    .await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn save_history_recording_v1(
    app_data_dir: String,
    request: FfiHistorySaveRecordingRequestV1,
) -> SonaCoreBindingResult<FfiHistoryItemRecordV1> {
    history_mutation_bridge::save_history_recording_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn save_history_imported_file_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    history_mutation_bridge::save_history_imported_file_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn save_history_imported_file_v1(
    app_data_dir: String,
    request: FfiHistorySaveImportedFileRequestV1,
) -> SonaCoreBindingResult<FfiHistoryItemRecordV1> {
    history_mutation_bridge::save_history_imported_file_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn delete_history_items_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    history_mutation_bridge::delete_history_items_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn trash_history_items_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    history_mutation_bridge::trash_history_items_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn trash_history_items_v1(
    app_data_dir: String,
    request: FfiHistoryTrashItemsRequestV1,
) -> SonaCoreBindingResult<()> {
    history_mutation_bridge::trash_history_items_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn restore_history_items_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    history_mutation_bridge::restore_history_items_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn restore_history_items_v1(
    app_data_dir: String,
    request: FfiHistoryDeleteItemsRequestV1,
) -> SonaCoreBindingResult<()> {
    history_mutation_bridge::restore_history_items_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn purge_history_items_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    history_mutation_bridge::purge_history_items_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn purge_history_items_v1(
    app_data_dir: String,
    request: FfiHistoryDeleteItemsRequestV1,
) -> SonaCoreBindingResult<()> {
    history_mutation_bridge::purge_history_items_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn update_history_transcript_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    history_mutation_bridge::update_history_transcript_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn update_history_transcript_v1(
    app_data_dir: String,
    request: FfiHistoryUpdateTranscriptRequestV1,
) -> SonaCoreBindingResult<FfiHistoryItemRecordV1> {
    history_mutation_bridge::update_history_transcript_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn load_history_summary_v1(
    app_data_dir: String,
    history_id: String,
) -> SonaCoreBindingResult<Option<FfiHistorySummaryPayloadV1>> {
    history_query_bridge::load_history_summary_v1(app_data_dir, history_id).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn save_history_summary_v1(
    app_data_dir: String,
    history_id: String,
    payload: FfiHistorySummaryPayloadV1,
) -> SonaCoreBindingResult<()> {
    history_mutation_bridge::save_history_summary_v1(app_data_dir, history_id, payload).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn save_missing_history_summary_v1(
    app_data_dir: String,
    history_id: String,
    payload: FfiHistorySummaryPayloadV1,
) -> SonaCoreBindingResult<bool> {
    history_mutation_bridge::save_missing_history_summary_v1(app_data_dir, history_id, payload)
        .await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn delete_history_summary_v1(
    app_data_dir: String,
    history_id: String,
) -> SonaCoreBindingResult<()> {
    history_mutation_bridge::delete_history_summary_v1(app_data_dir, history_id).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn create_history_transcript_snapshot_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    history_mutation_bridge::create_history_transcript_snapshot_json(app_data_dir, request_json)
        .await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn create_history_transcript_snapshot_v1(
    app_data_dir: String,
    request: FfiHistoryCreateTranscriptSnapshotRequestV1,
) -> SonaCoreBindingResult<FfiTranscriptSnapshotMetadataV1> {
    history_mutation_bridge::create_history_transcript_snapshot_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn update_history_transcript_snapshot_meta_v1(
    app_data_dir: String,
    request: FfiHistoryUpdateTranscriptSnapshotMetaRequestV1,
) -> SonaCoreBindingResult<FfiTranscriptSnapshotMetadataV1> {
    history_mutation_bridge::update_history_transcript_snapshot_meta_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn delete_history_transcript_snapshot_v1(
    app_data_dir: String,
    request: FfiHistoryDeleteTranscriptSnapshotRequestV1,
) -> SonaCoreBindingResult<()> {
    history_mutation_bridge::delete_history_transcript_snapshot_v1(app_data_dir, request).await
}

#[uniffi::export]
pub fn build_transcript_diff_v1(
    snapshot_segments: Vec<FfiTranscriptSegment>,
    current_segments: Vec<FfiTranscriptSegment>,
) -> SonaCoreBindingResult<Vec<FfiTranscriptDiffRowV1>> {
    history_mutation_bridge::build_transcript_diff_v1(snapshot_segments, current_segments)
}

#[uniffi::export]
pub fn restore_transcript_diff_rows_v1(
    snapshot_segments: Vec<FfiTranscriptSegment>,
    current_segments: Vec<FfiTranscriptSegment>,
    selected_row_ids: Vec<String>,
) -> SonaCoreBindingResult<Vec<FfiTranscriptSegment>> {
    history_mutation_bridge::restore_transcript_diff_rows_v1(
        snapshot_segments,
        current_segments,
        selected_row_ids,
    )
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn commit_history_transcript_change_v1(
    app_data_dir: String,
    history_id: String,
    reason: FfiTranscriptSnapshotReasonV1,
    base_segments: Vec<FfiTranscriptSegment>,
    edited_segments: Vec<FfiTranscriptSegment>,
    snapshot_label: Option<String>,
) -> SonaCoreBindingResult<FfiHistoryCommitTranscriptEditResultV1> {
    history_mutation_bridge::commit_history_transcript_change_v1(
        app_data_dir,
        history_id,
        reason,
        base_segments,
        edited_segments,
        snapshot_label,
    )
    .await
}

#[uniffi::export]
pub fn build_speaker_review_v1(
    segments: Vec<FfiTranscriptSegment>,
    filter: FfiSpeakerFilterV1,
) -> SonaCoreBindingResult<FfiSpeakerReviewV1> {
    speaker_bridge::build_speaker_review_v1(segments, filter)
}

#[uniffi::export]
pub fn list_speaker_choices_v1(
    app_data_dir: String,
    project_id: Option<String>,
) -> SonaCoreBindingResult<Vec<FfiSpeakerProfileChoiceV1>> {
    speaker_bridge::list_speaker_choices_v1(app_data_dir, project_id)
}

#[uniffi::export]
pub fn apply_speaker_change_v1(
    app_data_dir: String,
    project_id: Option<String>,
    segments: Vec<FfiTranscriptSegment>,
    change: FfiSpeakerChangeV1,
) -> SonaCoreBindingResult<Vec<FfiTranscriptSegment>> {
    speaker_bridge::apply_speaker_change_v1(app_data_dir, project_id, segments, change)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn list_speaker_profiles_v1(
    app_data_dir: String,
) -> SonaCoreBindingResult<Vec<FfiSpeakerProfileV1>> {
    speaker_bridge::list_speaker_profiles_v1(app_data_dir).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn save_speaker_profiles_v1(
    app_data_dir: String,
    profiles: Vec<FfiSpeakerProfileV1>,
) -> SonaCoreBindingResult<()> {
    speaker_bridge::save_speaker_profiles_v1(app_data_dir, profiles).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn import_speaker_profile_sample_v1(
    app_data_dir: String,
    profile_id: String,
    source_path: String,
    source_name: Option<String>,
) -> SonaCoreBindingResult<FfiSpeakerProfileSampleV1> {
    speaker_bridge::import_speaker_profile_sample_v1(
        app_data_dir,
        profile_id,
        source_path,
        source_name,
    )
    .await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn enroll_speaker_profile_sample_from_audio_v1(
    app_data_dir: String,
    profile_id: String,
    source_audio_path: String,
    start_seconds: f64,
    end_seconds: f64,
    source_name: Option<String>,
) -> SonaCoreBindingResult<FfiSpeakerProfileSampleV1> {
    speaker_bridge::enroll_speaker_profile_sample_from_audio_v1(
        app_data_dir,
        profile_id,
        source_audio_path,
        start_seconds,
        end_seconds,
        source_name,
    )
    .await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn delete_speaker_profile_sample_file_v1(
    app_data_dir: String,
    profile_id: String,
    sample_id: String,
) -> SonaCoreBindingResult<()> {
    speaker_bridge::delete_speaker_profile_sample_file_v1(app_data_dir, profile_id, sample_id).await
}

#[uniffi::export]
pub fn apply_transcript_edit_v1(
    segments: Vec<FfiTranscriptSegment>,
    operation: FfiTranscriptEditOperationV1,
) -> SonaCoreBindingResult<Vec<FfiTranscriptSegment>> {
    history_mutation_bridge::apply_transcript_edit_v1(segments, operation)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn commit_history_transcript_edit_v1(
    app_data_dir: String,
    request: FfiHistoryCommitTranscriptEditRequestV1,
) -> SonaCoreBindingResult<FfiHistoryCommitTranscriptEditResultV1> {
    history_mutation_bridge::commit_history_transcript_edit_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn update_history_item_meta_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    history_mutation_bridge::update_history_item_meta_json(app_data_dir, request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn update_history_item_meta_v1(
    app_data_dir: String,
    request: FfiHistoryUpdateItemMetaRequestV1,
) -> SonaCoreBindingResult<()> {
    history_mutation_bridge::update_history_item_meta_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn update_history_project_assignments_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    history_mutation_bridge::update_history_project_assignments_json(app_data_dir, request_json)
        .await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn update_history_project_assignments_v1(
    app_data_dir: String,
    request: FfiHistoryUpdateProjectAssignmentsRequestV1,
) -> SonaCoreBindingResult<()> {
    history_mutation_bridge::update_history_project_assignments_v1(app_data_dir, request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn reassign_history_project_json(
    app_data_dir: String,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    history_mutation_bridge::reassign_history_project_json(app_data_dir, request_json).await
}

#[uniffi::export]
pub fn default_vad_model_id() -> String {
    model_bridge::default_vad_model_id()
}

#[uniffi::export]
pub fn default_punctuation_model_id() -> String {
    model_bridge::default_punctuation_model_id()
}

#[uniffi::export]
pub fn preset_model_name(model_id: String) -> Option<String> {
    model_bridge::preset_model_name(model_id)
}

#[uniffi::export]
pub fn preset_models() -> Vec<FfiPresetModel> {
    model_bridge::preset_models()
}

#[uniffi::export]
pub fn model_catalog_snapshot(
    models_dir: String,
    installed_model_ids: Vec<String>,
) -> FfiModelCatalogSnapshot {
    model_bridge::model_catalog_snapshot(models_dir, installed_model_ids)
}

#[uniffi::export]
pub fn model_catalog_selected_ids(
    models_dir: String,
    installed_model_ids: Vec<String>,
    paths: FfiModelSelectionPaths,
) -> FfiModelCatalogSelectedIds {
    model_bridge::model_catalog_selected_ids(models_dir, installed_model_ids, paths)
}

#[uniffi::export]
pub fn resolve_model_download(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<FfiResolvedModelDownload> {
    model_bridge::resolve_model_download(model_id, models_dir)
}

#[uniffi::export]
pub fn list_installed_local_asr_models(
    models_dir: String,
    num_threads: u32,
) -> SonaCoreBindingResult<Vec<FfiInstalledLocalAsrModel>> {
    model_bridge::list_installed_local_asr_models(models_dir, num_threads)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn download_local_asr_model(
    model_id: String,
    models_dir: String,
    num_threads: u32,
    observer: std::sync::Arc<dyn FfiModelDownloadObserver>,
) -> SonaCoreBindingResult<FfiInstalledLocalAsrModel> {
    model_bridge::download_local_asr_model(model_id, models_dir, num_threads, observer).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn download_local_asr_model_with_mirror(
    model_id: String,
    models_dir: String,
    num_threads: u32,
    mirror: Option<String>,
    observer: std::sync::Arc<dyn FfiModelDownloadObserver>,
) -> SonaCoreBindingResult<FfiInstalledLocalAsrModel> {
    model_bridge::download_local_asr_model_with_mirror(
        model_id,
        models_dir,
        num_threads,
        mirror,
        observer,
    )
    .await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn download_local_asr_model_with_mirrors(
    model_id: String,
    models_dir: String,
    num_threads: u32,
    mirror_preferences: FfiMirrorPreferences,
    observer: std::sync::Arc<dyn FfiModelDownloadObserver>,
) -> SonaCoreBindingResult<FfiInstalledLocalAsrModel> {
    model_bridge::download_local_asr_model_with_mirrors(
        model_id,
        models_dir,
        num_threads,
        mirror_preferences,
        observer,
    )
    .await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn download_local_asr_model_with_cancel(
    model_id: String,
    models_dir: String,
    num_threads: u32,
    mirror_preferences: FfiMirrorPreferences,
    cancel_handle: std::sync::Arc<FfiDownloadCancelHandle>,
    observer: std::sync::Arc<dyn FfiModelDownloadObserver>,
) -> SonaCoreBindingResult<FfiInstalledLocalAsrModel> {
    model_bridge::download_local_asr_model_with_cancel(
        model_id,
        models_dir,
        num_threads,
        mirror_preferences,
        cancel_handle,
        observer,
    )
    .await
}

#[uniffi::export]
pub fn inspect_interrupted_local_asr_downloads(
    models_dir: String,
    model_ids: Vec<String>,
) -> SonaCoreBindingResult<Vec<FfiInterruptedDownloadInfo>> {
    model_bridge::inspect_interrupted_local_asr_downloads(models_dir, model_ids)
}

#[uniffi::export]
pub fn discard_interrupted_local_asr_download(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<bool> {
    model_bridge::discard_interrupted_local_asr_download(model_id, models_dir)
}

#[uniffi::export]
pub fn list_installed_companion_model_ids(
    models_dir: String,
) -> SonaCoreBindingResult<Vec<String>> {
    model_bridge::list_installed_companion_model_ids(models_dir)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn validate_local_asr_model(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<bool> {
    model_bridge::validate_local_asr_model(model_id, models_dir).await
}

#[uniffi::export]
pub fn delete_local_asr_model(model_id: String, models_dir: String) -> SonaCoreBindingResult<()> {
    model_bridge::delete_local_asr_model(model_id, models_dir)
}

#[uniffi::export]
pub fn list_installed_companion_models(
    models_dir: String,
) -> SonaCoreBindingResult<Vec<FfiInstalledCompanionModel>> {
    model_bridge::list_installed_companion_models(models_dir)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn download_companion_model_with_cancel(
    model_id: String,
    models_dir: String,
    mirror_preferences: FfiMirrorPreferences,
    cancel_handle: std::sync::Arc<FfiDownloadCancelHandle>,
    observer: std::sync::Arc<dyn FfiModelDownloadObserver>,
) -> SonaCoreBindingResult<FfiInstalledCompanionModel> {
    model_bridge::download_companion_model_with_cancel(
        model_id,
        models_dir,
        mirror_preferences,
        cancel_handle,
        observer,
    )
    .await
}

#[uniffi::export]
pub fn inspect_interrupted_companion_downloads(
    models_dir: String,
    model_ids: Vec<String>,
) -> SonaCoreBindingResult<Vec<FfiInterruptedDownloadInfo>> {
    model_bridge::inspect_interrupted_companion_downloads(models_dir, model_ids)
}

#[uniffi::export]
pub fn discard_interrupted_companion_download(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<bool> {
    model_bridge::discard_interrupted_companion_download(model_id, models_dir)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn validate_companion_model(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<bool> {
    model_bridge::validate_companion_model(model_id, models_dir).await
}

#[uniffi::export]
pub fn delete_companion_model(model_id: String, models_dir: String) -> SonaCoreBindingResult<()> {
    model_bridge::delete_companion_model(model_id, models_dir)
}

#[uniffi::export]
pub fn list_installed_speaker_models(
    models_dir: String,
) -> SonaCoreBindingResult<Vec<FfiInstalledSpeakerModel>> {
    model_bridge::list_installed_speaker_models(models_dir)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn download_speaker_model_with_cancel(
    model_id: String,
    models_dir: String,
    mirror_preferences: FfiMirrorPreferences,
    cancel_handle: std::sync::Arc<FfiDownloadCancelHandle>,
    observer: std::sync::Arc<dyn FfiModelDownloadObserver>,
) -> SonaCoreBindingResult<FfiInstalledSpeakerModel> {
    model_bridge::download_speaker_model_with_cancel(
        model_id,
        models_dir,
        mirror_preferences,
        cancel_handle,
        observer,
    )
    .await
}

#[uniffi::export]
pub fn inspect_interrupted_speaker_downloads(
    models_dir: String,
    model_ids: Vec<String>,
) -> SonaCoreBindingResult<Vec<FfiInterruptedDownloadInfo>> {
    model_bridge::inspect_interrupted_speaker_downloads(models_dir, model_ids)
}

#[uniffi::export]
pub fn discard_interrupted_speaker_download(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<bool> {
    model_bridge::discard_interrupted_speaker_download(model_id, models_dir)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn validate_speaker_model(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<bool> {
    model_bridge::validate_speaker_model(model_id, models_dir).await
}

#[uniffi::export]
pub fn delete_speaker_model(model_id: String, models_dir: String) -> SonaCoreBindingResult<()> {
    model_bridge::delete_speaker_model(model_id, models_dir)
}

#[uniffi::export]
pub fn resolve_gpu_acceleration(value: Option<String>) -> SonaCoreBindingResult<Option<String>> {
    model_bridge::resolve_gpu_acceleration(value)
}

#[uniffi::export]
pub fn default_config_json() -> String {
    config_bridge::default_config_json()
}

#[uniffi::export]
pub fn migrate_app_config_json(
    saved_config_json: Option<String>,
    default_rule_set_name: String,
) -> SonaCoreBindingResult<FfiConfigMigrationResult> {
    config_bridge::migrate_app_config_json(saved_config_json, default_rule_set_name)
}

#[uniffi::export]
pub fn resolve_effective_config_json(
    global_config_json: String,
    project_json: Option<String>,
) -> SonaCoreBindingResult<String> {
    config_bridge::resolve_effective_config_json(global_config_json, project_json)
}

#[uniffi::export]
pub fn load_app_config_json(app_data_dir: String) -> SonaCoreBindingResult<Option<String>> {
    app_config_repository_bridge::load_app_config_json(app_data_dir)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn save_app_config_json(
    app_data_dir: String,
    config_json: String,
) -> SonaCoreBindingResult<()> {
    app_config_repository_bridge::save_app_config_json(app_data_dir, config_json).await
}

#[uniffi::export]
pub fn get_app_setting_json(
    app_data_dir: String,
    key: String,
) -> SonaCoreBindingResult<Option<String>> {
    app_config_repository_bridge::get_app_setting_json(app_data_dir, key)
}

#[uniffi::export]
pub fn set_app_setting_json(
    app_data_dir: String,
    key: String,
    value_json: String,
) -> SonaCoreBindingResult<()> {
    app_config_repository_bridge::set_app_setting_json(app_data_dir, key, value_json)
}

#[uniffi::export]
pub fn load_portable_config_json(app_data_dir: String) -> SonaCoreBindingResult<String> {
    app_config_repository_bridge::load_portable_config_json(app_data_dir)
}

#[uniffi::export]
pub fn save_portable_config_json(
    app_data_dir: String,
    config_json: String,
) -> SonaCoreBindingResult<String> {
    app_config_repository_bridge::save_portable_config_json(app_data_dir, config_json)
}

#[uniffi::export]
pub fn patch_portable_config_json(
    app_data_dir: String,
    patch_json: String,
) -> SonaCoreBindingResult<String> {
    app_config_repository_bridge::patch_portable_config_json(app_data_dir, patch_json)
}

#[uniffi::export]
pub fn load_device_config_json(app_data_dir: String) -> SonaCoreBindingResult<String> {
    app_config_repository_bridge::load_device_config_json(app_data_dir)
}

#[uniffi::export]
pub fn save_device_config_json(
    app_data_dir: String,
    config_json: String,
) -> SonaCoreBindingResult<String> {
    app_config_repository_bridge::save_device_config_json(app_data_dir, config_json)
}

#[uniffi::export]
pub fn patch_device_config_json(
    app_data_dir: String,
    patch_json: String,
) -> SonaCoreBindingResult<String> {
    app_config_repository_bridge::patch_device_config_json(app_data_dir, patch_json)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn load_dashboard_snapshot_json(
    app_data_dir: String,
    deep: bool,
) -> SonaCoreBindingResult<String> {
    dashboard_bridge::load_dashboard_snapshot_json(app_data_dir, deep).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn load_dashboard_snapshot_v1(
    app_data_dir: String,
    deep: bool,
) -> SonaCoreBindingResult<FfiDashboardSnapshotV1> {
    dashboard_bridge::load_dashboard_snapshot_v1(app_data_dir, deep).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn load_diagnostics_snapshot_json(
    app_data_dir: String,
    input_json: String,
) -> SonaCoreBindingResult<String> {
    diagnostics_bridge::load_diagnostics_snapshot_json(app_data_dir, input_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn load_diagnostics_snapshot_v1(
    app_data_dir: String,
    input: FfiDiagnosticsInputV1,
) -> SonaCoreBindingResult<FfiDiagnosticsSnapshotV1> {
    diagnostics_bridge::load_diagnostics_snapshot_v1(app_data_dir, input).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn load_storage_usage_snapshot_json(
    app_data_dir: String,
) -> SonaCoreBindingResult<String> {
    storage_usage_bridge::load_storage_usage_snapshot_json(app_data_dir).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn load_storage_usage_snapshot_v1(
    app_data_dir: String,
) -> SonaCoreBindingResult<FfiStorageUsageSnapshotV1> {
    storage_usage_bridge::load_storage_usage_snapshot_v1(app_data_dir).await
}

#[uniffi::export]
pub fn runtime_path_status(path: String) -> FfiRuntimePathStatus {
    runtime_bridge::runtime_path_status(path)
}

#[uniffi::export]
pub fn create_online_asr_streaming_session(
    instance_id: String,
    request_json: String,
    observer: std::sync::Arc<dyn FfiAsrStreamingObserver>,
) -> SonaCoreBindingResult<std::sync::Arc<FfiAsrStreamingSession>> {
    asr_streaming_bridge::create_online_asr_streaming_session(instance_id, request_json, observer)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn create_asr_streaming_session(
    instance_id: String,
    request_json: String,
    observer: std::sync::Arc<dyn FfiAsrStreamingObserver>,
) -> SonaCoreBindingResult<std::sync::Arc<FfiAsrStreamingSession>> {
    asr_streaming_bridge::create_asr_streaming_session(instance_id, request_json, observer).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn transcribe_online_asr_batch(
    request: FfiOnlineAsrBatchRequest,
) -> SonaCoreBindingResult<FfiOnlineAsrBatchResult> {
    asr_batch_bridge::transcribe_online_asr_batch(request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn transcribe_online_asr_batch_with_config(
    request: FfiOnlineAsrDynamicBatchRequest,
) -> SonaCoreBindingResult<FfiOnlineAsrBatchResult> {
    asr_batch_bridge::transcribe_online_asr_batch_with_config(request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn test_online_asr_provider(
    provider_id: String,
    api_key: Arc<FfiOnlineAsrApiKey>,
    config_json: String,
) -> SonaCoreBindingResult<u64> {
    asr_bridge::test_online_asr_provider(provider_id, api_key, config_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn transcribe_local_asr_batch(
    request: FfiLocalAsrBatchRequest,
) -> SonaCoreBindingResult<FfiLocalAsrBatchResult> {
    asr_batch_bridge::transcribe_local_asr_batch(request).await
}

#[uniffi::export]
pub fn default_batch_segmentation_mode() -> FfiBatchSegmentationMode {
    asr_bridge::default_batch_segmentation_mode()
}

#[uniffi::export]
pub fn online_asr_providers() -> Vec<FfiOnlineAsrProvider> {
    asr_bridge::online_asr_providers()
}

#[uniffi::export]
pub fn find_online_asr_provider(provider_id: String) -> Option<FfiOnlineAsrProvider> {
    asr_bridge::find_online_asr_provider(provider_id)
}

#[uniffi::export]
pub fn online_asr_provider_request(
    provider_id: String,
    profile_id: String,
    config_json: String,
) -> SonaCoreBindingResult<FfiOnlineAsrProviderRequest> {
    asr_bridge::online_asr_provider_request(provider_id, profile_id, config_json)
}

#[uniffi::export]
pub fn volcengine_doubao_asr_config_from_json(
    config_json: String,
) -> SonaCoreBindingResult<FfiVolcengineDoubaoAsrConfig> {
    asr_bridge::volcengine_doubao_asr_config_from_json(config_json)
}

#[uniffi::export]
pub fn apply_text_replacements_v1(
    text: String,
    rule_sets_json: String,
) -> SonaCoreBindingResult<String> {
    asr_batch_bridge::apply_text_replacements_v1(text, rule_sets_json)
}

#[uniffi::export]
pub fn apply_text_replacements_to_segments_v1(
    segments: Vec<FfiTranscriptSegment>,
    rule_sets_json: String,
) -> SonaCoreBindingResult<Vec<FfiTranscriptSegment>> {
    asr_batch_bridge::apply_text_replacements_to_segments_v1(segments, rule_sets_json)
}

#[uniffi::export]
pub fn llm_providers() -> Vec<FfiLlmProvider> {
    llm_bridge::llm_providers()
}

#[uniffi::export]
pub fn find_llm_provider_by_id_or_alias(id_or_alias: String) -> Option<FfiLlmProvider> {
    llm_bridge::find_llm_provider_by_id_or_alias(id_or_alias)
}

#[uniffi::export]
pub fn llm_config_from_json(config_json: String) -> SonaCoreBindingResult<FfiLlmConfig> {
    llm_bridge::llm_config_from_json(config_json)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn complete_llm_json(
    request_json: String,
) -> SonaCoreBindingResult<FfiLlmCompletionResponse> {
    llm_runtime_bridge::complete_llm_json(request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn complete_llm_v1(
    request: FfiLlmCompletionRequestV1,
) -> SonaCoreBindingResult<FfiLlmCompletionResponse> {
    llm_runtime_bridge::complete_llm_v1(request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn list_llm_models_json(
    request_json: String,
) -> SonaCoreBindingResult<Vec<FfiLlmModelSummary>> {
    llm_runtime_bridge::list_llm_models_json(request_json).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn describe_llm_model_json(
    config_json: String,
) -> SonaCoreBindingResult<Option<FfiLlmModelSummary>> {
    llm_runtime_bridge::describe_llm_model_json(config_json).await
}

#[uniffi::export]
pub fn validate_llm_generate_request_v1(
    request: FfiLlmGenerateRequestV1,
) -> SonaCoreBindingResult<()> {
    llm_runtime_bridge::validate_llm_generate_request_v1(request)
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn list_llm_models_v1(
    request: FfiLlmModelsRequestV1,
) -> SonaCoreBindingResult<Vec<FfiLlmModelSummary>> {
    llm_runtime_bridge::list_llm_models_v1(request).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn describe_llm_model_v1(
    config: FfiLlmConfig,
) -> SonaCoreBindingResult<Option<FfiLlmModelSummary>> {
    llm_runtime_bridge::describe_llm_model_v1(config).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn run_llm_polish_json(
    request_json: String,
    observer: std::sync::Arc<dyn FfiLlmTaskObserver>,
) -> SonaCoreBindingResult<FfiLlmTaskFinal> {
    llm_task_bridge::run_llm_polish_json(request_json, observer).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn run_llm_translate_json(
    request_json: String,
    observer: std::sync::Arc<dyn FfiLlmTaskObserver>,
) -> SonaCoreBindingResult<FfiLlmTaskFinal> {
    llm_task_bridge::run_llm_translate_json(request_json, observer).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn run_llm_summary_json(
    request_json: String,
    observer: std::sync::Arc<dyn FfiLlmTaskObserver>,
) -> SonaCoreBindingResult<FfiLlmTaskFinal> {
    llm_task_bridge::run_llm_summary_json(request_json, observer).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn run_llm_polish_v1(
    request: FfiPolishSegmentsRequest,
    observer: std::sync::Arc<dyn FfiLlmTaskObserver>,
) -> SonaCoreBindingResult<FfiLlmTaskFinal> {
    llm_task_bridge::run_llm_polish_v1(request, observer).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn run_llm_translate_v1(
    request: FfiTranslateSegmentsRequest,
    observer: std::sync::Arc<dyn FfiLlmTaskObserver>,
) -> SonaCoreBindingResult<FfiLlmTaskFinal> {
    llm_task_bridge::run_llm_translate_v1(request, observer).await
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn run_llm_summary_v1(
    request: FfiSummarizeTranscriptRequest,
    observer: std::sync::Arc<dyn FfiLlmTaskObserver>,
) -> SonaCoreBindingResult<FfiLlmTaskFinal> {
    llm_task_bridge::run_llm_summary_v1(request, observer).await
}

#[uniffi::export]
pub fn validate_llm_config_json(config_json: String) -> SonaCoreBindingResult<()> {
    llm_bridge::validate_llm_config_json(config_json)
}

#[uniffi::export]
pub fn validate_llm_generate_request_json(request_json: String) -> SonaCoreBindingResult<()> {
    llm_bridge::validate_llm_generate_request_json(request_json)
}

#[uniffi::export]
pub fn validate_polish_segments_request_json(request_json: String) -> SonaCoreBindingResult<()> {
    llm_bridge::validate_polish_segments_request_json(request_json)
}

#[uniffi::export]
pub fn validate_translate_segments_request_json(request_json: String) -> SonaCoreBindingResult<()> {
    llm_bridge::validate_translate_segments_request_json(request_json)
}

#[uniffi::export]
pub fn validate_summarize_transcript_request_json(
    request_json: String,
) -> SonaCoreBindingResult<()> {
    llm_bridge::validate_summarize_transcript_request_json(request_json)
}

#[uniffi::export]
pub fn llm_segment_inputs_from_transcript_json(
    segments_json: String,
) -> SonaCoreBindingResult<Vec<FfiLlmSegmentInput>> {
    llm_bridge::llm_segment_inputs_from_transcript_json(segments_json)
}

#[uniffi::export]
pub fn summary_segment_inputs_from_transcript_json(
    segments_json: String,
) -> SonaCoreBindingResult<Vec<FfiSummarySegmentInput>> {
    llm_bridge::summary_segment_inputs_from_transcript_json(segments_json)
}

#[uniffi::export]
pub fn merge_translated_items_into_transcript_json(
    segments_json: String,
    items_json: String,
) -> SonaCoreBindingResult<String> {
    llm_bridge::merge_translated_items_into_transcript_json(segments_json, items_json)
}

#[uniffi::export]
pub fn merge_polished_items_into_transcript_json(
    segments_json: String,
    items_json: String,
) -> SonaCoreBindingResult<String> {
    llm_bridge::merge_polished_items_into_transcript_json(segments_json, items_json)
}

#[uniffi::export]
pub fn summary_source_fingerprint_from_transcript_json(
    segments_json: String,
) -> SonaCoreBindingResult<String> {
    llm_bridge::summary_source_fingerprint_from_transcript_json(segments_json)
}

#[uniffi::export]
pub fn build_polish_prompt_json(
    segments_json: String,
    context: Option<String>,
    keywords: Option<String>,
) -> SonaCoreBindingResult<String> {
    llm_bridge::build_polish_prompt_json(segments_json, context, keywords)
}

#[uniffi::export]
pub fn build_translate_prompt_json(
    segments_json: String,
    target_language: String,
    target_language_name: Option<String>,
) -> SonaCoreBindingResult<String> {
    llm_bridge::build_translate_prompt_json(segments_json, target_language, target_language_name)
}

#[uniffi::export]
pub fn build_summary_chunk_prompt_json(
    template_json: String,
    segments_json: String,
    chunk_number: u64,
    total_chunks: u64,
) -> SonaCoreBindingResult<String> {
    llm_bridge::build_summary_chunk_prompt_json(
        template_json,
        segments_json,
        chunk_number,
        total_chunks,
    )
}

#[uniffi::export]
pub fn build_summary_finalize_prompt_json(
    template_json: String,
    partial_summaries: Vec<String>,
) -> SonaCoreBindingResult<String> {
    llm_bridge::build_summary_finalize_prompt_json(template_json, partial_summaries)
}

#[uniffi::export]
pub fn plan_polish_prompt_chunks_json(
    segments_json: String,
    context: Option<String>,
    keywords: Option<String>,
    chunk_size: Option<u64>,
    prompt_char_budget: Option<u64>,
) -> SonaCoreBindingResult<Vec<FfiLlmPromptChunk>> {
    llm_bridge::plan_polish_prompt_chunks_json(
        segments_json,
        context,
        keywords,
        chunk_size,
        prompt_char_budget,
    )
}

#[uniffi::export]
pub fn plan_translate_prompt_chunks_json(
    segments_json: String,
    target_language: String,
    target_language_name: Option<String>,
    chunk_size: Option<u64>,
    prompt_char_budget: Option<u64>,
) -> SonaCoreBindingResult<Vec<FfiLlmPromptChunk>> {
    llm_bridge::plan_translate_prompt_chunks_json(
        segments_json,
        target_language,
        target_language_name,
        chunk_size,
        prompt_char_budget,
    )
}

#[uniffi::export]
pub fn plan_summary_prompt_chunks_json(
    template_json: String,
    segments_json: String,
    chunk_char_budget: Option<u64>,
) -> SonaCoreBindingResult<Vec<FfiLlmPromptChunk>> {
    llm_bridge::plan_summary_prompt_chunks_json(template_json, segments_json, chunk_char_budget)
}

#[uniffi::export]
pub fn parse_polish_chunk_json(
    response_text: String,
    expected_segments_json: String,
    chunk_number: u64,
) -> SonaCoreBindingResult<Vec<FfiPolishedSegment>> {
    llm_bridge::parse_polish_chunk_json(response_text, expected_segments_json, chunk_number)
}

#[uniffi::export]
pub fn parse_translate_chunk_json(
    response_text: String,
    expected_segments_json: String,
    chunk_number: u64,
) -> SonaCoreBindingResult<Vec<FfiTranslatedSegment>> {
    llm_bridge::parse_translate_chunk_json(response_text, expected_segments_json, chunk_number)
}

#[uniffi::export]
pub fn polish_segments_request_from_json(
    request_json: String,
) -> SonaCoreBindingResult<FfiPolishSegmentsRequest> {
    llm_bridge::polish_segments_request_from_json(request_json)
}

#[uniffi::export]
pub fn translate_segments_request_from_json(
    request_json: String,
) -> SonaCoreBindingResult<FfiTranslateSegmentsRequest> {
    llm_bridge::translate_segments_request_from_json(request_json)
}

#[uniffi::export]
pub fn summarize_transcript_request_from_json(
    request_json: String,
) -> SonaCoreBindingResult<FfiSummarizeTranscriptRequest> {
    llm_bridge::summarize_transcript_request_from_json(request_json)
}

#[uniffi::export]
pub fn validate_llm_config_v1(config: FfiLlmConfig) -> SonaCoreBindingResult<()> {
    llm_bridge::validate_llm_config_v1(config)
}

#[uniffi::export]
pub fn validate_polish_segments_request_v1(
    request: FfiPolishSegmentsRequest,
) -> SonaCoreBindingResult<()> {
    llm_bridge::validate_polish_segments_request_v1(request)
}

#[uniffi::export]
pub fn validate_translate_segments_request_v1(
    request: FfiTranslateSegmentsRequest,
) -> SonaCoreBindingResult<()> {
    llm_bridge::validate_translate_segments_request_v1(request)
}

#[uniffi::export]
pub fn validate_summarize_transcript_request_v1(
    request: FfiSummarizeTranscriptRequest,
) -> SonaCoreBindingResult<()> {
    llm_bridge::validate_summarize_transcript_request_v1(request)
}

#[uniffi::export]
pub fn llm_segment_inputs_from_transcript_v1(
    segments: Vec<FfiTranscriptSegment>,
) -> SonaCoreBindingResult<Vec<FfiLlmSegmentInput>> {
    llm_bridge::llm_segment_inputs_from_transcript_v1(segments)
}

#[uniffi::export]
pub fn summary_segment_inputs_from_transcript_v1(
    segments: Vec<FfiTranscriptSegment>,
) -> SonaCoreBindingResult<Vec<FfiSummarySegmentInput>> {
    llm_bridge::summary_segment_inputs_from_transcript_v1(segments)
}

#[uniffi::export]
pub fn merge_translated_items_into_transcript_v1(
    segments: Vec<FfiTranscriptSegment>,
    items: Vec<FfiTranslatedSegment>,
) -> SonaCoreBindingResult<Vec<FfiTranscriptSegment>> {
    llm_bridge::merge_translated_items_into_transcript_v1(segments, items)
}

#[uniffi::export]
pub fn merge_polished_items_into_transcript_v1(
    segments: Vec<FfiTranscriptSegment>,
    items: Vec<FfiPolishedSegment>,
) -> SonaCoreBindingResult<Vec<FfiTranscriptSegment>> {
    llm_bridge::merge_polished_items_into_transcript_v1(segments, items)
}

#[uniffi::export]
pub fn summary_source_fingerprint_from_transcript_v1(
    segments: Vec<FfiTranscriptSegment>,
) -> SonaCoreBindingResult<String> {
    llm_bridge::summary_source_fingerprint_from_transcript_v1(segments)
}

#[uniffi::export]
pub fn build_polish_prompt_v1(
    segments: Vec<FfiLlmSegmentInput>,
    context: Option<String>,
    keywords: Option<String>,
) -> String {
    llm_bridge::build_polish_prompt_v1(segments, context, keywords)
}

#[uniffi::export]
pub fn build_translate_prompt_v1(
    segments: Vec<FfiLlmSegmentInput>,
    target_language: String,
    target_language_name: Option<String>,
) -> String {
    llm_bridge::build_translate_prompt_v1(segments, target_language, target_language_name)
}

#[uniffi::export]
pub fn build_summary_chunk_prompt_v1(
    template: FfiSummaryTemplateConfig,
    segments: Vec<FfiSummarySegmentInput>,
    chunk_number: u64,
    total_chunks: u64,
) -> SonaCoreBindingResult<String> {
    llm_bridge::build_summary_chunk_prompt_v1(template, segments, chunk_number, total_chunks)
}

#[uniffi::export]
pub fn build_summary_finalize_prompt_v1(
    template: FfiSummaryTemplateConfig,
    partial_summaries: Vec<String>,
) -> String {
    llm_bridge::build_summary_finalize_prompt_v1(template, partial_summaries)
}

#[uniffi::export]
pub fn plan_polish_prompt_chunks_v1(
    segments: Vec<FfiLlmSegmentInput>,
    context: Option<String>,
    keywords: Option<String>,
    chunk_size: Option<u64>,
    prompt_char_budget: Option<u64>,
) -> SonaCoreBindingResult<Vec<FfiLlmPromptChunk>> {
    llm_bridge::plan_polish_prompt_chunks_v1(
        segments,
        context,
        keywords,
        chunk_size,
        prompt_char_budget,
    )
}

#[uniffi::export]
pub fn plan_translate_prompt_chunks_v1(
    segments: Vec<FfiLlmSegmentInput>,
    target_language: String,
    target_language_name: Option<String>,
    chunk_size: Option<u64>,
    prompt_char_budget: Option<u64>,
) -> SonaCoreBindingResult<Vec<FfiLlmPromptChunk>> {
    llm_bridge::plan_translate_prompt_chunks_v1(
        segments,
        target_language,
        target_language_name,
        chunk_size,
        prompt_char_budget,
    )
}

#[uniffi::export]
pub fn plan_summary_prompt_chunks_v1(
    template: FfiSummaryTemplateConfig,
    segments: Vec<FfiSummarySegmentInput>,
    chunk_char_budget: Option<u64>,
) -> SonaCoreBindingResult<Vec<FfiLlmPromptChunk>> {
    llm_bridge::plan_summary_prompt_chunks_v1(template, segments, chunk_char_budget)
}

#[uniffi::export]
pub fn parse_polish_chunk_v1(
    response_text: String,
    expected_segments: Vec<FfiLlmSegmentInput>,
    chunk_number: u64,
) -> SonaCoreBindingResult<Vec<FfiPolishedSegment>> {
    llm_bridge::parse_polish_chunk_v1(response_text, expected_segments, chunk_number)
}

#[uniffi::export]
pub fn parse_translate_chunk_v1(
    response_text: String,
    expected_segments: Vec<FfiLlmSegmentInput>,
    chunk_number: u64,
) -> SonaCoreBindingResult<Vec<FfiTranslatedSegment>> {
    llm_bridge::parse_translate_chunk_v1(response_text, expected_segments, chunk_number)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_core::models::preset_models::{
        DEFAULT_PUNCTUATION_MODEL_ID, DEFAULT_VAD_MODEL_ID, find_preset_model,
    };
    use sona_core::ports::asr::VOLCENGINE_DOUBAO_PROVIDER_ID;

    #[test]
    fn binding_returns_owned_binding_safe_values_from_core() {
        assert_eq!(
            runtime_bridge::normalize_export_format("SRT".to_string()).unwrap(),
            "srt"
        );
        assert_eq!(model_bridge::default_vad_model_id(), DEFAULT_VAD_MODEL_ID);
        assert_eq!(
            model_bridge::preset_model_name(DEFAULT_VAD_MODEL_ID.to_string()).as_deref(),
            find_preset_model(DEFAULT_VAD_MODEL_ID).map(|model| model.name.as_str())
        );
    }

    #[test]
    fn binding_maps_core_errors_to_binding_errors() {
        let error = runtime_bridge::normalize_export_format("docx".to_string()).unwrap_err();
        assert_eq!(error.to_string(), "Unsupported export format: docx");
    }

    #[test]
    fn binding_resolves_gpu_acceleration_config_values() {
        assert_eq!(
            model_bridge::resolve_gpu_acceleration(None)
                .unwrap()
                .as_deref(),
            Some("auto")
        );
        assert_eq!(
            model_bridge::resolve_gpu_acceleration(Some(" CUDA ".to_string()))
                .unwrap()
                .as_deref(),
            Some("cuda")
        );
        assert_eq!(
            model_bridge::resolve_gpu_acceleration(Some("metal".to_string()))
                .unwrap()
                .as_deref(),
            Some("metal")
        );

        let error =
            model_bridge::resolve_gpu_acceleration(Some("invalid_accel".to_string())).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("gpu_acceleration must be one of")
        );
    }
    #[test]
    fn binding_exposes_llm_provider_manifest_for_mobile() {
        let providers = llm_bridge::llm_providers();
        let open_ai = providers
            .iter()
            .find(|provider| provider.id == "open_ai")
            .expect("OpenAI provider should be exported");

        assert_eq!(open_ai.aliases, vec!["openai"]);
        assert_eq!(open_ai.defaults.api_host, "https://api.openai.com");
        assert_eq!(open_ai.defaults.api_path, None);
        assert_eq!(open_ai.defaults.api_version, None);

        let by_alias = llm_bridge::find_llm_provider_by_id_or_alias("openai".to_string())
            .expect("OpenAI provider should be found by alias");
        assert_eq!(by_alias.id, open_ai.id);

        let azure = llm_bridge::find_llm_provider_by_id_or_alias("azure_openai".to_string())
            .expect("Azure OpenAI provider should be found by id");
        assert_eq!(azure.defaults.api_host, "");
        assert_eq!(azure.defaults.api_version.as_deref(), Some("2024-10-21"));
        assert!(
            llm_bridge::find_llm_provider_by_id_or_alias("missing-provider".to_string()).is_none()
        );
    }

    #[test]
    fn runtime_path_status_returns_binding_safe_record() {
        let missing_path = std::env::temp_dir()
            .join("sona-uniffi-bind-missing-runtime-path")
            .to_string_lossy()
            .into_owned();

        let status = runtime_bridge::runtime_path_status(missing_path.clone());

        assert_eq!(status.path, missing_path);
        assert_eq!(status.kind, FfiRuntimePathKind::Missing);
        assert_eq!(status.error, None);
    }

    #[test]
    fn binding_maps_asr_contract_values_to_binding_safe_records() {
        assert_eq!(
            asr_bridge::default_batch_segmentation_mode(),
            FfiBatchSegmentationMode::Vad
        );

        let provider = asr_bridge::online_asr_provider_request(
            "volcengine".to_string(),
            "default".to_string(),
            r#"{"apiKey":"secret"}"#.to_string(),
        )
        .unwrap();

        assert_eq!(provider.provider_id, "volcengine");
        assert_eq!(provider.profile_id, "default");
        assert_eq!(provider.config_json, r#"{"apiKey":"secret"}"#);
    }

    #[test]
    fn binding_exposes_online_asr_provider_manifest_for_mobile() {
        let providers = asr_bridge::online_asr_providers();
        let volcengine = providers
            .iter()
            .find(|provider| provider.id == VOLCENGINE_DOUBAO_PROVIDER_ID)
            .expect("Volcengine Doubao provider should be exported");

        assert_eq!(volcengine.profile_id, "volcengine-doubao-default");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&volcengine.defaults_json).unwrap()["apiKey"],
            serde_json::json!("")
        );
        assert_eq!(volcengine.streaming.supported, Some(true));
        assert!(volcengine.streaming.requires_api_key);
        assert_eq!(
            volcengine.streaming.required_config_fields,
            vec!["streamingEndpoint", "streamingResourceId"]
        );
        assert!(volcengine.batch.requires_api_key);
        assert!(volcengine.batch.local_file_mode.supported);
        assert_eq!(
            volcengine.batch.local_file_mode.endpoint,
            "https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash"
        );
        assert_eq!(
            volcengine.batch.local_file_mode.resource_id,
            "volc.bigasr.auc_turbo"
        );

        let found = asr_bridge::find_online_asr_provider(VOLCENGINE_DOUBAO_PROVIDER_ID.into())
            .expect("Volcengine Doubao provider should be found by id");
        assert_eq!(found.id, volcengine.id);
        assert_eq!(found.defaults_json, volcengine.defaults_json);
        assert!(asr_bridge::find_online_asr_provider("missing".to_string()).is_none());
    }

    #[test]
    fn binding_maps_volcengine_asr_config_from_json() {
        let config = asr_bridge::volcengine_doubao_asr_config_from_json(
            r#"{
                "apiKey": "secret",
                "streamingEndpoint": "wss://stream",
                "streamingResourceId": "stream-resource",
                "batchEndpoint": "https://batch",
                "batchResourceId": "batch-resource"
            }"#
            .to_string(),
        )
        .unwrap();

        assert_eq!(config.api_key.expose(), "secret");
        // The handle must not print the secret when a record is formatted.
        assert!(!format!("{config:?}").contains("secret"));
        assert_eq!(config.streaming_endpoint, "wss://stream");
        assert_eq!(config.streaming_resource_id, "stream-resource");
        assert_eq!(config.batch_endpoint, "https://batch");
        assert_eq!(config.batch_resource_id, "batch-resource");
    }

    #[test]
    fn binding_rejects_invalid_asr_provider_config_json() {
        let error = asr_bridge::online_asr_provider_request(
            "volcengine".to_string(),
            "default".to_string(),
            "{bad-json".to_string(),
        )
        .unwrap_err();

        assert!(
            error
                .to_string()
                .contains("Invalid ASR provider config JSON")
        );
    }

    #[test]
    fn binding_maps_llm_config_and_segment_task_requests_from_json() {
        let config = llm_bridge::llm_config_from_json(
            r#"{
                "provider": "open_ai",
                "baseUrl": "https://api.openai.com",
                "apiKey": "secret",
                "model": "gpt-4o-mini",
                "temperature": 0.2,
                "timeoutSeconds": 30
            }"#
            .to_string(),
        )
        .unwrap();

        assert_eq!(config.provider_id, "open_ai");
        assert_eq!(config.strategy, FfiLlmProviderStrategy::OpenAi);
        assert_eq!(config.model, "gpt-4o-mini");
        assert_eq!(config.temperature, Some(0.2));
        assert_eq!(config.timeout_seconds, Some(30));

        let polish = llm_bridge::polish_segments_request_from_json(
            r#"{
                "taskId": "polish-1",
                "config": {
                    "provider": "open_ai",
                    "baseUrl": "https://api.openai.com",
                    "apiKey": "secret",
                    "model": "gpt-4o-mini"
                },
                "segments": [{"id": "s1", "text": "hello"}],
                "chunkSize": 4,
                "context": "meeting",
                "keywords": "roadmap"
            }"#
            .to_string(),
        )
        .unwrap();

        assert_eq!(polish.task_id, "polish-1");
        assert_eq!(polish.segments[0].id, "s1");
        assert_eq!(polish.chunk_size, Some(4));
        assert_eq!(polish.context.as_deref(), Some("meeting"));

        let translate = llm_bridge::translate_segments_request_from_json(
            r#"{
                "taskId": "translate-1",
                "config": {
                    "provider": "google_translate_free",
                    "baseUrl": "https://translate.googleapis.com/translate_a/single",
                    "apiKey": "",
                    "model": "translate"
                },
                "segments": [{"id": "s1", "text": "hello"}],
                "targetLanguage": "ja",
                "targetLanguageName": "Japanese"
            }"#
            .to_string(),
        )
        .unwrap();

        assert_eq!(
            translate.config.strategy,
            FfiLlmProviderStrategy::GoogleTranslateFree
        );
        assert_eq!(translate.target_language, "ja");
        assert_eq!(translate.target_language_name.as_deref(), Some("Japanese"));

        let summary = llm_bridge::summarize_transcript_request_from_json(
            r#"{
                "taskId": "summary-1",
                "config": {
                    "provider": "open_ai",
                    "baseUrl": "https://api.openai.com",
                    "apiKey": "secret",
                    "model": "gpt-4o-mini"
                },
                "template": {
                    "id": "general",
                    "name": "General",
                    "instructions": "Summarize."
                },
                "segments": [{
                    "id": "s1",
                    "text": "hello",
                    "start": 0.0,
                    "end": 1.5,
                    "isFinal": true
                }],
                "chunkCharBudget": 1200
            }"#
            .to_string(),
        )
        .unwrap();

        assert_eq!(summary.template.id, "general");
        assert_eq!(summary.segments[0].end, 1.5);
        assert_eq!(summary.chunk_char_budget, Some(1200));
    }

    #[test]
    fn binding_validates_llm_request_json_with_core_rules() {
        let config_error = llm_bridge::validate_llm_config_json(
            r#"{
                "provider": "open_ai",
                "baseUrl": "https://api.openai.com",
                "apiKey": "secret",
                "model": "  "
            }"#
            .to_string(),
        )
        .unwrap_err();
        assert_eq!(config_error.to_string(), "Model name cannot be empty");

        let generate_error = llm_bridge::validate_llm_generate_request_json(
            r#"{
                "config": {
                    "provider": "open_ai",
                    "baseUrl": "https://api.openai.com",
                    "apiKey": "secret",
                    "model": "gpt-4o-mini"
                },
                "input": "  "
            }"#
            .to_string(),
        )
        .unwrap_err();
        assert_eq!(generate_error.to_string(), "Input cannot be empty");

        let polish_error = llm_bridge::validate_polish_segments_request_json(
            r#"{
                "taskId": "polish-1",
                "config": {
                    "provider": "google_translate_free",
                    "baseUrl": "https://translate.googleapis.com/translate_a/single",
                    "apiKey": "",
                    "model": "translate"
                },
                "segments": []
            }"#
            .to_string(),
        )
        .unwrap_err();
        assert_eq!(
            polish_error.to_string(),
            "Google Translate does not support transcript polishing"
        );

        let translate_error = llm_bridge::validate_translate_segments_request_json(
            r#"{
                "taskId": "translate-1",
                "config": {
                    "provider": "open_ai",
                    "baseUrl": "https://api.openai.com",
                    "apiKey": "secret",
                    "model": "gpt-4o-mini"
                },
                "segments": [],
                "targetLanguage": "  "
            }"#
            .to_string(),
        )
        .unwrap_err();
        assert_eq!(
            translate_error.to_string(),
            "Target language cannot be empty"
        );

        let summary_error = llm_bridge::validate_summarize_transcript_request_json(
            r#"{
                "taskId": "summary-1",
                "config": {
                    "provider": "google_translate",
                    "baseUrl": "https://translation.googleapis.com/language/translate/v2",
                    "apiKey": "secret",
                    "model": "translate"
                },
                "template": {
                    "id": "general",
                    "name": "General",
                    "instructions": "Summarize."
                },
                "segments": []
            }"#
            .to_string(),
        )
        .unwrap_err();
        assert_eq!(
            summary_error.to_string(),
            "Google Translate does not support transcript summaries"
        );

        llm_bridge::validate_translate_segments_request_json(
            r#"{
                "taskId": "translate-ok",
                "config": {
                    "provider": "google_translate_free",
                    "baseUrl": "https://translate.googleapis.com/translate_a/single",
                    "apiKey": "",
                    "model": "translate"
                },
                "segments": [{"id": "s1", "text": "hello"}],
                "targetLanguage": "ja"
            }"#
            .to_string(),
        )
        .unwrap();
    }

    #[test]
    fn binding_exposes_transcript_llm_job_helpers_for_mobile() {
        let segments_json = r#"[
            {
                "id": "s1",
                "text": "Hello",
                "start": 0.0,
                "end": 1.5,
                "isFinal": true,
                "speaker": {
                    "id": "speaker-a",
                    "label": "Alice",
                    "kind": "identified",
                    "score": 0.91
                }
            },
            {
                "id": "s2",
                "text": "world",
                "start": 1.5,
                "end": 2.0,
                "isFinal": true,
                "translation": "old"
            }
        ]"#
        .to_string();

        let segment_inputs =
            llm_bridge::llm_segment_inputs_from_transcript_json(segments_json.clone()).unwrap();
        assert_eq!(segment_inputs[0].id, "s1");
        assert_eq!(segment_inputs[0].text, "Hello");

        let summary_inputs =
            llm_bridge::summary_segment_inputs_from_transcript_json(segments_json.clone()).unwrap();
        assert_eq!(summary_inputs[0].text, "Alice: Hello");
        assert_eq!(summary_inputs[0].start, 0.0);
        assert_eq!(summary_inputs[0].end, 1.5);
        assert!(summary_inputs[0].is_final);

        let translated_json = llm_bridge::merge_translated_items_into_transcript_json(
            segments_json.clone(),
            r#"[{"id":"s1","translation":"konnichiwa"}]"#.to_string(),
        )
        .unwrap();
        let translated: serde_json::Value = serde_json::from_str(&translated_json).unwrap();
        assert_eq!(
            translated[0]["translation"],
            serde_json::json!("konnichiwa")
        );
        assert_eq!(
            translated[0]["speaker"]["label"],
            serde_json::json!("Alice")
        );
        assert_eq!(translated[1]["translation"], serde_json::json!("old"));

        let polished_json = llm_bridge::merge_polished_items_into_transcript_json(
            segments_json.clone(),
            r#"[{"id":"s2","text":"World."}]"#.to_string(),
        )
        .unwrap();
        let polished: serde_json::Value = serde_json::from_str(&polished_json).unwrap();
        assert_eq!(polished[1]["text"], serde_json::json!("World."));
        assert_eq!(polished[1]["translation"], serde_json::json!("old"));

        assert_eq!(
            llm_bridge::summary_source_fingerprint_from_transcript_json(segments_json).unwrap(),
            "s1:Hello:0:1.5:true:speaker-a:Alice:identified|s2:world:1.5:2:true:::"
        );
    }

    #[test]
    fn binding_exposes_llm_prompt_and_chunk_parsing_helpers_for_mobile() {
        let segment_inputs_json = r#"[
            {"id":"s1","text":"hello world"},
            {"id":"s2","text":"next step"}
        ]"#
        .to_string();

        let polish_prompt = llm_bridge::build_polish_prompt_json(
            segment_inputs_json.clone(),
            Some("product review".to_string()),
            Some("Sona".to_string()),
        )
        .unwrap();
        assert!(polish_prompt.contains("[User Context]"));
        assert!(polish_prompt.contains("product review"));
        assert!(polish_prompt.contains("[User Keywords]"));
        assert!(polish_prompt.contains("Sona"));
        assert!(polish_prompt.contains("\"id\":\"s1\""));
        assert!(polish_prompt.contains("Output newline-delimited JSON"));

        let translate_prompt = llm_bridge::build_translate_prompt_json(
            segment_inputs_json.clone(),
            "es".to_string(),
            Some("Spanish".to_string()),
        )
        .unwrap();
        assert!(translate_prompt.contains("into Spanish"));
        assert!(translate_prompt.contains("\"id\":\"s2\""));
        assert!(translate_prompt.contains("replace 'text' with 'translation'"));

        let summary_prompt = llm_bridge::build_summary_chunk_prompt_json(
            r#"{
                "id":"meeting",
                "name":"Meeting",
                "instructions":"- Decisions\n- Actions"
            }"#
            .to_string(),
            r#"[
                {
                    "id":"s1",
                    "text":"Alice: hello",
                    "start":1.0,
                    "end":3.0,
                    "isFinal":true
                }
            ]"#
            .to_string(),
            2,
            3,
        )
        .unwrap();
        assert!(summary_prompt.contains("Meeting"));
        assert!(summary_prompt.contains("chunk 2 of 3"));
        assert!(summary_prompt.contains("[00:00:01 - 00:00:03] Alice: hello"));

        let finalize_prompt = llm_bridge::build_summary_finalize_prompt_json(
            r#"{
                "id":"meeting",
                "name":"Meeting",
                "instructions":"- Decisions\n- Actions"
            }"#
            .to_string(),
            vec!["First summary".to_string(), "Second summary".to_string()],
        )
        .unwrap();
        assert!(finalize_prompt.contains("[Chunk 1]"));
        assert!(finalize_prompt.contains("First summary"));
        assert!(finalize_prompt.contains("[Chunk 2]"));

        let polished = llm_bridge::parse_polish_chunk_json(
            "{\"id\":\"s1\",\"text\":\"Hello world.\"}\n{\"id\":\"s2\",\"text\":\"Next step.\"}"
                .to_string(),
            segment_inputs_json.clone(),
            1,
        )
        .unwrap();
        assert_eq!(
            polished,
            vec![
                FfiPolishedSegment {
                    id: "s1".to_string(),
                    text: "Hello world.".to_string(),
                },
                FfiPolishedSegment {
                    id: "s2".to_string(),
                    text: "Next step.".to_string(),
                },
            ]
        );

        let translated = llm_bridge::parse_translate_chunk_json(
            r#"[
                {"id":"s1","translation":"Hola mundo."},
                {"id":"s2","translation":"Siguiente paso."}
            ]"#
            .to_string(),
            segment_inputs_json,
            2,
        )
        .unwrap();
        assert_eq!(translated[0].id, "s1");
        assert_eq!(translated[0].translation, "Hola mundo.");

        let error = llm_bridge::parse_translate_chunk_json(
            r#"[{"id":"wrong","translation":"Hola"}]"#.to_string(),
            r#"[{"id":"s1","text":"hello"}]"#.to_string(),
            7,
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            "translate chunk 7 failed: segment 1 expected id 's1' but received 'wrong'"
        );
    }

    #[test]
    fn binding_exposes_llm_prompt_chunk_planning_helpers_for_mobile() {
        let segment_inputs_json = r#"[
            {"id":"s1","text":"first"},
            {"id":"s2","text":"second"},
            {"id":"s3","text":"third"}
        ]"#
        .to_string();

        let polish_chunks = llm_bridge::plan_polish_prompt_chunks_json(
            segment_inputs_json.clone(),
            Some("planning context".to_string()),
            None,
            Some(2),
            None,
        )
        .unwrap();
        assert_eq!(polish_chunks.len(), 2);
        assert_eq!(polish_chunks[0].start, 0);
        assert_eq!(polish_chunks[0].end, 2);
        assert_eq!(polish_chunks[0].chunk_number, 1);
        assert_eq!(polish_chunks[0].total_chunks, 2);
        assert!(polish_chunks[0].prompt.contains("planning context"));
        assert!(polish_chunks[0].prompt.contains("\"id\":\"s1\""));
        assert!(polish_chunks[0].prompt.contains("\"id\":\"s2\""));
        assert!(!polish_chunks[0].prompt.contains("\"id\":\"s3\""));
        assert_eq!(polish_chunks[1].start, 2);
        assert_eq!(polish_chunks[1].end, 3);

        let translate_chunks = llm_bridge::plan_translate_prompt_chunks_json(
            segment_inputs_json,
            "es".to_string(),
            Some("Spanish".to_string()),
            Some(1),
            None,
        )
        .unwrap();
        assert_eq!(translate_chunks.len(), 3);
        assert_eq!(translate_chunks[2].chunk_number, 3);
        assert_eq!(translate_chunks[2].total_chunks, 3);
        assert!(translate_chunks[2].prompt.contains("into Spanish"));
        assert!(translate_chunks[2].prompt.contains("\"id\":\"s3\""));

        let long_text = "a".repeat(1300);
        let summary_segments_json = format!(
            r#"[
                {{
                    "id":"s1",
                    "text":"{}",
                    "start":0.0,
                    "end":2.0,
                    "isFinal":true
                }},
                {{
                    "id":"s2",
                    "text":"{}",
                    "start":2.0,
                    "end":4.0,
                    "isFinal":true
                }}
            ]"#,
            long_text, long_text
        );

        let summary_chunks = llm_bridge::plan_summary_prompt_chunks_json(
            r#"{
                "id":"meeting",
                "name":"Meeting",
                "instructions":"- Decisions\n- Actions"
            }"#
            .to_string(),
            summary_segments_json,
            Some(1200),
        )
        .unwrap();
        assert_eq!(summary_chunks.len(), 2);
        assert_eq!(summary_chunks[0].start, 0);
        assert_eq!(summary_chunks[0].end, 1);
        assert_eq!(summary_chunks[0].chunk_number, 1);
        assert_eq!(summary_chunks[0].total_chunks, 2);
        assert!(summary_chunks[0].prompt.contains("chunk 1 of 2"));
        assert_eq!(summary_chunks[1].start, 1);
        assert_eq!(summary_chunks[1].end, 2);
        assert!(summary_chunks[1].prompt.contains("chunk 2 of 2"));
    }

    #[test]
    fn binding_exposes_binding_safe_preset_model_records() {
        let models = model_bridge::preset_models();

        let vad = models
            .iter()
            .find(|model| model.id == DEFAULT_VAD_MODEL_ID)
            .expect("VAD preset should be exported");

        assert_eq!(vad.model_type, "vad");
        assert_eq!(vad.engine, "ort");
        assert!(
            vad.artifacts
                .iter()
                .any(|artifact| artifact.filename.ends_with(".onnx"))
        );
        assert!(vad.modes.is_empty());
        assert!(vad.rules.requires_vad);
        assert_eq!(vad.rules.timestamp_support_hint, None);
    }

    #[test]
    fn binding_exposes_binding_safe_model_catalog_snapshot() {
        let snapshot = model_bridge::model_catalog_snapshot(
            "C:/models".to_string(),
            vec![
                "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17".to_string(),
                DEFAULT_VAD_MODEL_ID.to_string(),
            ],
        );

        let installed_asr = snapshot
            .models
            .iter()
            .find(|model| model.id == "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17")
            .expect("installed ASR model should be exported");
        assert!(installed_asr.is_installed);
        assert_eq!(
            installed_asr.rules.timestamp_support_hint,
            Some(FfiTimestampSupportHint::Token)
        );
        assert!(installed_asr.install_path.ends_with("2024-07-17"));

        let streaming_option = snapshot
            .selection_options
            .streaming
            .iter()
            .find(|option| option.id == installed_asr.id)
            .expect("installed ASR model should be selectable for streaming");
        assert!(streaming_option.is_installed);

        let path_entry = snapshot
            .model_path_by_id
            .iter()
            .find(|entry| entry.id == installed_asr.id)
            .expect("model path index should be exported");
        assert_eq!(path_entry.path, installed_asr.install_path);

        let normalized_path_entry = snapshot
            .model_id_by_normalized_path
            .iter()
            .find(|entry| entry.id == installed_asr.id)
            .expect("normalized path reverse index should be exported");
        assert_eq!(
            normalized_path_entry.normalized_path,
            installed_asr.install_path.replace('\\', "/").to_lowercase()
        );

        let token = snapshot
            .path_match_tokens
            .iter()
            .find(|token| token.id == installed_asr.id)
            .expect("path match token should be exported");
        assert_eq!(token.token, installed_asr.id.to_lowercase());

        let asr_section = snapshot
            .sections
            .iter()
            .find(|section| section.section_type == FfiModelCatalogSectionType::Asr)
            .expect("ASR section should be exported");
        let sensevoice_group = asr_section
            .groups
            .iter()
            .find(|group| group.key == "sensevoice")
            .expect("SenseVoice models should stay grouped by core");
        assert!(
            sensevoice_group
                .models
                .iter()
                .any(|model| model.id == installed_asr.id)
        );

        let dependencies = snapshot
            .dependency_requests_by_model_id
            .iter()
            .find(|entry| entry.model_id == installed_asr.id)
            .expect("recognition model dependencies should be exported");
        assert_eq!(dependencies.requests.len(), 1);
        assert_eq!(
            dependencies.requests[0].config_key,
            FfiModelDependencyConfigKey::VadModelPath
        );
        assert_eq!(dependencies.requests[0].model_id, DEFAULT_VAD_MODEL_ID);
        assert!(dependencies.requests[0].is_installed);

        assert_eq!(
            snapshot.restore_defaults.streaming_model_path,
            Some(installed_asr.install_path.clone())
        );
        assert_eq!(
            snapshot.restore_defaults.vad_model_path,
            snapshot
                .models
                .iter()
                .find(|model| model.id == DEFAULT_VAD_MODEL_ID)
                .map(|model| model.install_path.clone())
        );
    }

    #[test]
    fn binding_exposes_default_config_json_for_mobile_bootstrap() {
        let config: serde_json::Value =
            serde_json::from_str(&config_bridge::default_config_json()).unwrap();

        assert_eq!(config["configVersion"], 10);
        assert_eq!(
            config["asr"]["selections"]["batch"]["mode"],
            serde_json::json!("batch")
        );
        assert_eq!(
            config["llmSettings"]["activeProvider"],
            serde_json::json!("google_translate_free")
        );
    }

    #[test]
    fn binding_migrates_config_json_and_ignores_legacy_project_defaults() {
        let migrated = config_bridge::migrate_app_config_json(
            Some(
                r#"{
                    "configVersion": 6,
                    "summaryEnabled": null,
                    "summaryTemplateId": "meeting",
                    "summaryCustomTemplates": [],
                    "polishPresetId": "meeting",
                    "polishCustomPresets": [],
                    "polishKeywordSets": [],
                    "speakerProfiles": [],
                    "speakerSegmentationModelPath": "",
                    "speakerEmbeddingModelPath": "",
                    "logLevel": "info",
                    "llmSettings": {
                        "activeProvider": "google_translate_free",
                        "providers": {
                            "google_translate_free": {
                                "apiHost": "https://translate.googleapis.com/translate_a/single",
                                "apiKey": ""
                            }
                        },
                        "models": {},
                        "modelOrder": [],
                        "selections": {}
                    }
                }"#
                .to_string(),
            ),
            "Default Rules".to_string(),
        )
        .unwrap();
        let migrated_config: serde_json::Value =
            serde_json::from_str(&migrated.config_json).unwrap();

        assert!(migrated.migrated);
        assert_eq!(migrated_config["configVersion"], 10);
        assert_eq!(migrated_config["summaryEnabled"], true);

        let effective = config_bridge::resolve_effective_config_json(
            migrated.config_json,
            Some(
                r#"{
                    "defaults": {
                        "summaryTemplateId": "meeting",
                        "translationLanguage": "ja",
                        "polishPresetId": "formal"
                    }
                }"#
                .to_string(),
            ),
        )
        .unwrap();
        let effective_config: serde_json::Value = serde_json::from_str(&effective).unwrap();

        assert_eq!(effective_config["summaryTemplateId"], "meeting");
        assert_eq!(effective_config["translationLanguage"], "zh");
        assert_eq!(effective_config["polishPresetId"], "clean");
    }

    #[test]
    fn binding_rejects_invalid_config_json() {
        let error = config_bridge::migrate_app_config_json(
            Some("{bad-json".to_string()),
            "Default Rules".to_string(),
        )
        .unwrap_err();

        assert!(error.to_string().contains("Invalid saved config JSON"));
    }

    #[test]
    fn binding_resolves_model_catalog_selected_ids_for_mobile_paths() {
        let selected = model_bridge::model_catalog_selected_ids(
            "C:/models".to_string(),
            vec![
                "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17".to_string(),
                "3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx".to_string(),
            ],
            FfiModelSelectionPaths {
                streaming_model_path:
                    "C:/models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17".to_string(),
                batch_model_path: "D:\\portable\\qwen3-asr-0.6b-q8-gguf".to_string(),
                speaker_segmentation_model_path: String::new(),
                speaker_embedding_model_path:
                    "D:/models/3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx"
                        .to_string(),
            },
        );

        assert_eq!(
            selected.streaming,
            Some("sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17".to_string())
        );
        assert_eq!(selected.batch, Some("qwen3-asr-0.6b-q8-gguf".to_string()));
        assert_eq!(selected.speaker_segmentation, None);
        assert_eq!(
            selected.speaker_embedding,
            Some("3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx".to_string())
        );
    }

    #[test]
    fn binding_resolves_model_download_plan_for_mobile() {
        let download = model_bridge::resolve_model_download(
            "sherpa-onnx-funasr-nano-int8-2025-12-30".to_string(),
            "C:/models".to_string(),
        )
        .unwrap();

        assert_eq!(download.model.id, "sherpa-onnx-funasr-nano-int8-2025-12-30");
        assert_eq!(download.models_dir, "C:/models");
        assert!(
            download
                .download_path
                .ends_with("sherpa-onnx-funasr-nano-int8-2025-12-30")
        );
        assert!(
            download
                .install_path
                .ends_with("sherpa-onnx-funasr-nano-int8-2025-12-30")
        );
        assert_eq!(
            download.required_companions.vad_model_id.as_deref(),
            Some(DEFAULT_VAD_MODEL_ID)
        );
        assert_eq!(
            download.required_companions.punctuation_model_id.as_deref(),
            Some(DEFAULT_PUNCTUATION_MODEL_ID)
        );
    }

    #[test]
    fn binding_rejects_unknown_model_download_id() {
        let error = model_bridge::resolve_model_download(
            "missing-model".to_string(),
            "C:/models".to_string(),
        )
        .unwrap_err();

        assert_eq!(error.to_string(), "Unknown model id: missing-model");
    }
}

#[cfg(test)]
mod task_ledger_tests {
    use crate::task_ledger_bridge;
    use serde_json::{Value, json};
    use sona_core::task_ledger::types::TASK_LEDGER_VERSION;

    #[test]
    fn binding_loads_and_upserts_task_ledger_json() {
        let dir = tempfile::tempdir().unwrap();
        let app_data_dir = dir.path().to_string_lossy().into_owned();

        let empty =
            task_ledger_bridge::load_task_ledger_snapshot_json(app_data_dir.clone()).unwrap();
        assert_eq!(
            empty,
            format!(r#"{{"version":{TASK_LEDGER_VERSION},"updatedAt":null,"tasks":[]}}"#)
        );

        let record = json!({
            "id": "facade-task",
            "kind": "llmPolish",
            "status": "pending",
            "title": "Facade task",
            "progress": 0.0,
            "createdAt": 1,
            "updatedAt": 1,
            "retryable": false,
            "cancelable": true,
            "recoverable": false
        });
        let output =
            task_ledger_bridge::upsert_task_ledger_record_json(app_data_dir, record.to_string())
                .unwrap();
        let output: Value = serde_json::from_str(&output).unwrap();

        assert_eq!(output["tasks"][0]["id"], "facade-task");
    }
}

#[cfg(test)]
mod automation_tests {
    use crate::automation_bridge;
    use serde_json::{Value, json};
    use std::fs;

    #[test]
    fn binding_delegates_automation_repository_load() {
        let dir = tempfile::tempdir().unwrap();

        let output = automation_bridge::load_automation_repository_state_json(
            dir.path().to_string_lossy().into_owned(),
        )
        .unwrap();

        assert_eq!(output, r#"{"rules":[],"processedEntries":[]}"#);
    }

    #[test]
    fn binding_delegates_automation_validation() {
        let dir = tempfile::tempdir().unwrap();
        let watch_directory = dir.path().join("watch");
        let output_directory = dir.path().join("output");
        let model_path = dir.path().join("model.onnx");
        fs::create_dir(&watch_directory).unwrap();
        fs::write(&model_path, b"model").unwrap();

        let output = automation_bridge::validate_automation_rule_activation_json(
            json!({
                "name": "Rule",
                "saveHistory": false,
                "projectId": "",
                "watchDirectory": watch_directory,
                "stageConfig": {},
                "exportConfig": {
                    "directory": output_directory,
                    "mode": "original"
                }
            })
            .to_string(),
            json!({"offlineModelPath": model_path}).to_string(),
            None,
        )
        .unwrap();
        let result: Value = serde_json::from_str(&output).unwrap();

        assert_eq!(result["valid"], true);
        assert!(output_directory.is_dir());
    }
}
