use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TauriCommandContract {
    pub command: &'static str,
    pub args: &'static str,
    pub result: &'static str,
}

impl TauriCommandContract {
    const fn new(command: &'static str, args: &'static str, result: &'static str) -> Self {
        Self {
            command,
            args,
            result,
        }
    }
}

const RUST_OWNED_TAURI_COMMAND_CONTRACTS: &[TauriCommandContract] = &[
    TauriCommandContract::new("project_list", "undefined", "ProjectRecord[]"),
    TauriCommandContract::new(
        "project_create",
        "{ input: ProjectCreateInput }",
        "ProjectRecord",
    ),
    TauriCommandContract::new(
        "project_update",
        "{ projectId: string; updates: ProjectUpdateInput }",
        "ProjectRecord | null",
    ),
    TauriCommandContract::new(
        "project_delete",
        "{ projectId: string; cascadeAction?: string }",
        "void",
    ),
    TauriCommandContract::new(
        "project_reorder",
        "{ projectIds: string[] }",
        "ProjectRecord[]",
    ),
    TauriCommandContract::new("project_get_active_id", "undefined", "string | null"),
    TauriCommandContract::new(
        "project_set_active_id",
        "{ projectId: string | null }",
        "void",
    ),
    TauriCommandContract::new(
        "task_ledger_load_snapshot",
        "undefined",
        "TaskLedgerSnapshot_Serialize",
    ),
    TauriCommandContract::new(
        "task_ledger_upsert_task",
        "{ record: TaskLedgerRecord_Deserialize }",
        "TaskLedgerSnapshot_Serialize",
    ),
    TauriCommandContract::new(
        "task_ledger_patch_task",
        "{ id: string; patch: TaskLedgerPatch_Deserialize }",
        "TaskLedgerSnapshot_Serialize",
    ),
    TauriCommandContract::new(
        "task_ledger_remove_task",
        "{ id: string }",
        "TaskLedgerSnapshot_Serialize",
    ),
    TauriCommandContract::new(
        "task_ledger_clear_resolved",
        "undefined",
        "TaskLedgerSnapshot_Serialize",
    ),
    TauriCommandContract::new(
        "recovery_load_snapshot",
        "undefined",
        "RecoverySnapshot_Serialize",
    ),
    TauriCommandContract::new(
        "recovery_save_snapshot",
        "{ items: RecoveryItemInput_Deserialize[] }",
        "RecoverySnapshot_Serialize",
    ),
    TauriCommandContract::new(
        "recovery_persist_queue_snapshot",
        "{ queueItems: RecoveryItemInput_Deserialize[]; resolvedIds?: string[] | null }",
        "void",
    ),
    TauriCommandContract::new(
        "automation_load_repository_state",
        "undefined",
        "AutomationRepositoryState_Serialize",
    ),
    TauriCommandContract::new(
        "automation_persist_rules",
        "{ rules: AutomationRuleInput_Deserialize[] }",
        "void",
    ),
    TauriCommandContract::new(
        "automation_persist_processed_entries",
        "{ processedEntries: AutomationProcessedInput_Deserialize[] }",
        "void",
    ),
    TauriCommandContract::new(
        "automation_persist_repository_state",
        "{ rules: AutomationRuleInput_Deserialize[]; processedEntries: AutomationProcessedInput_Deserialize[] }",
        "void",
    ),
    TauriCommandContract::new(
        "automation_validate_rule_activation",
        "{ rule: AutomationRule; globalConfig: unknown; projects: unknown[] }",
        "AutomationRuleValidationResult_Serialize",
    ),
    TauriCommandContract::new(
        "replace_automation_runtime_rules",
        "{ rules: AutomationRuntimeRuleConfig[] }",
        "AutomationRuntimeReplaceResult[]",
    ),
    TauriCommandContract::new(
        "scan_automation_runtime_rule",
        "{ rule: AutomationRuntimeRuleConfig }",
        "void",
    ),
    TauriCommandContract::new(
        "collect_automation_runtime_rule_paths",
        "{ rule: AutomationRuntimeRuleConfig; filePaths: string[] }",
        "AutomationRuntimePathCollectionResult[]",
    ),
    TauriCommandContract::new(
        "history_list_items",
        "{ limit?: number | null; offset?: number | null } | undefined",
        "HistoryItemRecord[]",
    ),
    TauriCommandContract::new(
        "history_get_item",
        "{ historyId: string }",
        "HistoryItemRecord | null",
    ),
    TauriCommandContract::new(
        "history_query_workspace",
        "HistoryWorkspaceQueryRequest",
        "HistoryWorkspaceQueryResult",
    ),
    TauriCommandContract::new(
        "history_create_live_draft",
        "HistoryCreateLiveDraftRequest",
        "LiveRecordingDraftResult",
    ),
    TauriCommandContract::new(
        "history_complete_live_draft",
        "HistoryCompleteLiveDraftRequest_Deserialize",
        "HistoryItemRecord",
    ),
    TauriCommandContract::new(
        "history_save_recording",
        "HistorySaveRecordingRequest_Deserialize",
        "HistoryItemRecord",
    ),
    TauriCommandContract::new(
        "history_save_recording_to_project",
        "{ segments: TranscriptSegment_Deserialize[]; duration: number; projectId: string | null; audioBytes?: number[] | null; nativeAudioPath?: string | null; audioExtension?: string | null }",
        "HistoryItemRecord",
    ),
    TauriCommandContract::new("history_prepare_audio", "undefined", "HistoryAudioJob"),
    TauriCommandContract::new("history_discard_audio", "{ token: string }", "void"),
    TauriCommandContract::new(
        "history_save_imported_file",
        "HistorySaveImportedFileRequest_Deserialize",
        "HistoryItemRecord",
    ),
    TauriCommandContract::new(
        "history_save_imported_file_to_project",
        "HistorySaveImportedFileRequest_Deserialize",
        "HistoryItemRecord",
    ),
    TauriCommandContract::new("history_delete_items", "HistoryDeleteItemsRequest", "void"),
    TauriCommandContract::new("history_trash_items", "HistoryTrashItemsRequest", "void"),
    TauriCommandContract::new("history_restore_items", "HistoryDeleteItemsRequest", "void"),
    TauriCommandContract::new("history_purge_items", "HistoryDeleteItemsRequest", "void"),
    TauriCommandContract::new(
        "history_load_transcript",
        "{ historyId: string }",
        "TranscriptSegment_Serialize[] | null",
    ),
    TauriCommandContract::new(
        "history_update_transcript",
        "HistoryUpdateTranscriptRequest_Deserialize",
        "HistoryItemRecord",
    ),
    TauriCommandContract::new(
        "history_commit_transcript_edit",
        "HistoryCommitTranscriptEditRequest_Deserialize",
        "HistoryCommitTranscriptEditResult_Serialize",
    ),
    TauriCommandContract::new(
        "history_create_transcript_snapshot",
        "HistoryCreateTranscriptSnapshotRequest_Deserialize",
        "TranscriptSnapshotMetadata",
    ),
    TauriCommandContract::new(
        "history_update_transcript_snapshot_meta",
        "{ historyId: string; snapshotId: string; label?: string; pinned?: boolean }",
        "TranscriptSnapshotMetadata",
    ),
    TauriCommandContract::new(
        "history_delete_transcript_snapshot",
        "HistoryDeleteTranscriptSnapshotRequest",
        "void",
    ),
    TauriCommandContract::new(
        "history_list_transcript_snapshots",
        "{ historyId: string }",
        "TranscriptSnapshotMetadata[]",
    ),
    TauriCommandContract::new(
        "history_load_transcript_snapshot",
        "{ historyId: string; snapshotId: string }",
        "TranscriptSnapshotRecord_Serialize | null",
    ),
    TauriCommandContract::new(
        "history_build_transcript_diff",
        "{ snapshotSegments: TranscriptSegment_Deserialize[]; currentSegments: TranscriptSegment_Deserialize[] }",
        "TranscriptDiffResult_Serialize",
    ),
    TauriCommandContract::new(
        "history_restore_transcript_diff_rows",
        "{ rows: TranscriptDiffRow_Deserialize[]; selectedRowIds: string[] }",
        "TranscriptSegment_Serialize[]",
    ),
    TauriCommandContract::new(
        "history_split_transcript_segment",
        "{ segment: TranscriptSegment_Deserialize; leftText: string; rightText: string; newSegmentId: string; leftTranslation?: string | null; rightTranslation?: string | null }",
        "SplitTranscriptSegmentResult_Serialize",
    ),
    TauriCommandContract::new(
        "history_update_item_meta",
        "HistoryUpdateItemMetaRequest_Deserialize",
        "void",
    ),
    TauriCommandContract::new(
        "history_update_project_assignments",
        "{ ids: string[]; projectId: string | null }",
        "void",
    ),
    TauriCommandContract::new(
        "history_reassign_project",
        "{ currentProjectId: string; nextProjectId: string | null }",
        "void",
    ),
    TauriCommandContract::new(
        "history_load_summary",
        "{ historyId: string }",
        "HistorySummaryPayload_Serialize | null",
    ),
    TauriCommandContract::new(
        "history_save_summary",
        "{ historyId: string; summaryPayload: HistorySummaryPayload_Deserialize }",
        "void",
    ),
    TauriCommandContract::new("history_delete_summary", "{ historyId: string }", "void"),
    TauriCommandContract::new(
        "history_resolve_audio_path",
        "{ historyId: string }",
        "string | null",
    ),
    TauriCommandContract::new(
        "history_preview_audio_cleanup",
        "HistoryAudioCleanupRequest_Deserialize",
        "HistoryAudioCleanupReport",
    ),
    TauriCommandContract::new(
        "history_cleanup_audio",
        "HistoryAudioCleanupRequest_Deserialize",
        "HistoryAudioCleanupReport",
    ),
    TauriCommandContract::new("history_open_folder", "undefined", "void"),
    TauriCommandContract::new("open_third_party_notices", "undefined", "void"),
    TauriCommandContract::new(
        "load_portable_config",
        "undefined",
        "PortableConfig_Serialize",
    ),
    TauriCommandContract::new(
        "save_portable_config",
        "{ config: PortableConfig_Deserialize }",
        "PortableConfig_Serialize",
    ),
    TauriCommandContract::new(
        "patch_portable_config",
        "{ patch: PortableConfigPatch_Deserialize }",
        "PortableConfig_Serialize",
    ),
    TauriCommandContract::new("load_device_config", "undefined", "DeviceConfig_Serialize"),
    TauriCommandContract::new(
        "save_device_config",
        "{ config: DeviceConfig_Deserialize }",
        "DeviceConfig_Serialize",
    ),
    TauriCommandContract::new(
        "patch_device_config",
        "{ patch: DeviceConfigPatch_Deserialize }",
        "DeviceConfig_Serialize",
    ),
    TauriCommandContract::new(
        "list_credential_statuses",
        "undefined",
        "CredentialStatus[]",
    ),
    TauriCommandContract::new(
        "get_credential_fields",
        "{ category: CredentialCategory; targetId: string }",
        "Partial<{ [key in string]: string }> | null",
    ),
    TauriCommandContract::new(
        "set_credential_fields",
        "{ category: CredentialCategory; targetId: string; fields: Partial<{ [key in string]: string }> }",
        "CredentialStatus",
    ),
    TauriCommandContract::new("delete_credential", "{ entityId: string }", "void"),
    TauriCommandContract::new("reset_local_credentials", "undefined", "number"),
];

pub fn rust_owned_tauri_command_contracts() -> &'static [TauriCommandContract] {
    RUST_OWNED_TAURI_COMMAND_CONTRACTS
}

pub fn render_rust_tauri_command_contract_map() -> String {
    let mut output = String::from("export type RustTauriCommandContractMap = {\n");
    for contract in rust_owned_tauri_command_contracts() {
        writeln!(output, "\t\"{}\": {{", contract.command).expect("writing to String cannot fail");
        writeln!(output, "\t\targs: {};", contract.args).expect("writing to String cannot fail");
        writeln!(output, "\t\tresult: {};", contract.result)
            .expect("writing to String cannot fail");
        output.push_str("\t};\n");
    }
    output.push_str("};\n");
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn tauri_command_contract_registry_is_unique_and_complete_for_the_slice() {
        let contracts = rust_owned_tauri_command_contracts();
        assert_eq!(contracts.len(), 71);
        let names = contracts
            .iter()
            .map(|contract| contract.command)
            .collect::<HashSet<_>>();
        assert_eq!(names.len(), contracts.len());

        for expected in [
            "project_list",
            "project_create",
            "project_update",
            "project_delete",
            "project_reorder",
            "project_get_active_id",
            "project_set_active_id",
            "task_ledger_load_snapshot",
            "recovery_load_snapshot",
            "automation_load_repository_state",
            "replace_automation_runtime_rules",
            "history_list_items",
            "history_get_item",
            "history_prepare_audio",
            "history_discard_audio",
            "history_commit_transcript_edit",
            "history_split_transcript_segment",
            "history_open_folder",
            "open_third_party_notices",
        ] {
            assert!(names.contains(expected), "missing {expected}");
        }
    }
}
