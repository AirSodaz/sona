use tauri::State;

use sona_core::sync::{
    SyncActivityEntry, SyncActivityTrigger, SyncConflictDetail, SyncConflictResolution,
    SyncConflictSummary, SyncDeviceRecord, SyncJoinPreview, SyncPresetV1, SyncProviderDescriptor,
    SyncRunResult, SyncScopeConfig, SyncStatusSnapshot,
};
use sona_sync::{DiscoveredVaultSummary, PairingBundle, SyncPairingInfo, SyncProviderInput};
use sona_sync_webdav::WebDavObjectStoreConfig;

use crate::platform::history_repository::PreparedBackupImport;
use crate::platform::sync::{
    DesktopSyncManager, LegacyRemoteBackupListResult, SyncChangePasswordRequest,
    SyncCreatePairingBundleRequest, SyncCreateRequest, SyncCreateResult, SyncJoinRequest,
    SyncJoinWithPairingTokenRequest, SyncPreviewJoinRequest, SyncUnlockRecoveryRequest,
    SyncUnlockRequest, SyncUpgradeVaultRequest, webdav_provider_input,
};
use crate::services::DesktopServices;

#[tauri::command]
pub async fn sync_get_status(
    services: State<'_, DesktopServices>,
) -> Result<SyncStatusSnapshot, String> {
    services.sync.get_status().await
}

#[tauri::command]
pub async fn sync_test_provider(
    services: State<'_, DesktopServices>,
    provider: SyncProviderInput,
) -> Result<SyncProviderDescriptor, String> {
    services.sync.test_provider(provider).await
}

#[tauri::command]
pub async fn sync_test_webdav_provider(
    services: State<'_, DesktopServices>,
    config: WebDavObjectStoreConfig,
) -> Result<SyncProviderDescriptor, String> {
    services
        .sync
        .test_provider(webdav_provider_input(config)?)
        .await
}

#[tauri::command]
pub async fn sync_discover_vaults(
    services: State<'_, DesktopServices>,
    provider: SyncProviderInput,
) -> Result<Vec<DiscoveredVaultSummary>, String> {
    services.sync.discover_vaults(provider).await
}

#[tauri::command]
pub async fn sync_discover_webdav_vaults(
    services: State<'_, DesktopServices>,
    config: WebDavObjectStoreConfig,
) -> Result<Vec<DiscoveredVaultSummary>, String> {
    services
        .sync
        .discover_vaults(webdav_provider_input(config)?)
        .await
}

#[tauri::command]
pub async fn sync_get_pairing_info(
    services: State<'_, DesktopServices>,
) -> Result<Option<SyncPairingInfo>, String> {
    services.sync.get_pairing_info().await
}

#[tauri::command]
pub async fn sync_list_legacy_backups(
    config: WebDavObjectStoreConfig,
) -> Result<LegacyRemoteBackupListResult, String> {
    DesktopSyncManager::list_legacy_backups(config).await
}

#[tauri::command]
pub async fn sync_prepare_legacy_backup_import(
    services: State<'_, DesktopServices>,
    config: WebDavObjectStoreConfig,
    key: String,
) -> Result<PreparedBackupImport, String> {
    let bytes = DesktopSyncManager::download_legacy_backup(config, key).await?;
    let temporary_dir =
        std::env::temp_dir().join(format!("sona-legacy-backup-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temporary_dir).map_err(|error| error.to_string())?;
    let archive_path = temporary_dir.join("legacy-backup.tar.bz2");
    if let Err(error) = std::fs::write(&archive_path, bytes) {
        let _ = std::fs::remove_dir_all(&temporary_dir);
        return Err(error.to_string());
    }
    let result = services
        .history
        .prepare_backup_import(archive_path.to_string_lossy().into_owned(), None)
        .await;
    let _ = std::fs::remove_dir_all(&temporary_dir);
    result
}

#[tauri::command]
pub async fn sync_create_vault(
    services: State<'_, DesktopServices>,
    request: SyncCreateRequest,
) -> Result<SyncCreateResult, String> {
    services.sync.create_vault(request).await
}

#[tauri::command]
pub async fn sync_preview_join(
    services: State<'_, DesktopServices>,
    request: SyncPreviewJoinRequest,
) -> Result<SyncJoinPreview, String> {
    services.sync.preview_join(request).await
}

#[tauri::command]
pub async fn sync_join_vault(
    services: State<'_, DesktopServices>,
    request: SyncJoinRequest,
) -> Result<SyncRunResult, String> {
    services.sync.join_vault(request).await
}

#[tauri::command]
pub async fn sync_unlock(
    services: State<'_, DesktopServices>,
    request: SyncUnlockRequest,
) -> Result<SyncStatusSnapshot, String> {
    services.sync.unlock(request).await
}

#[tauri::command]
pub async fn sync_unlock_with_recovery(
    services: State<'_, DesktopServices>,
    request: SyncUnlockRecoveryRequest,
) -> Result<SyncStatusSnapshot, String> {
    services.sync.unlock_with_recovery(request).await
}

#[tauri::command]
pub async fn sync_lock(services: State<'_, DesktopServices>) -> Result<SyncStatusSnapshot, String> {
    services.sync.lock().await
}

#[tauri::command]
pub async fn sync_set_paused(
    services: State<'_, DesktopServices>,
    paused: bool,
) -> Result<SyncStatusSnapshot, String> {
    services.sync.set_paused(paused).await
}

#[tauri::command]
pub async fn sync_disconnect(
    services: State<'_, DesktopServices>,
) -> Result<SyncStatusSnapshot, String> {
    services.sync.disconnect().await
}

#[tauri::command]
pub async fn sync_run_now(
    services: State<'_, DesktopServices>,
    trigger: Option<SyncActivityTrigger>,
) -> Result<SyncRunResult, String> {
    match trigger {
        Some(t) => services.sync.run_with_trigger(t).await,
        None => services.sync.run_now().await,
    }
}

#[tauri::command]
pub async fn sync_update_provider_config(
    services: State<'_, DesktopServices>,
    provider: SyncProviderInput,
) -> Result<SyncPairingInfo, String> {
    services.sync.update_provider_config(provider).await
}

#[tauri::command]
pub async fn sync_list_devices(
    services: State<'_, DesktopServices>,
) -> Result<Vec<SyncDeviceRecord>, String> {
    services.sync.list_devices().await
}

#[tauri::command]
pub async fn sync_rename_current_device(
    services: State<'_, DesktopServices>,
    display_name: String,
) -> Result<SyncDeviceRecord, String> {
    services.sync.rename_current_device(&display_name).await
}

#[tauri::command]
pub async fn sync_remove_device(
    services: State<'_, DesktopServices>,
    device_id: String,
) -> Result<(), String> {
    services.sync.remove_device(&device_id).await
}

#[tauri::command]
pub async fn sync_list_activity_logs(
    services: State<'_, DesktopServices>,
    limit: Option<u32>,
) -> Result<Vec<SyncActivityEntry>, String> {
    services
        .sync
        .list_activity_logs(limit.unwrap_or(50) as usize)
        .await
}

#[tauri::command]
pub async fn sync_change_preset(
    services: State<'_, DesktopServices>,
    preset: SyncPresetV1,
    confirm_shrink: bool,
) -> Result<SyncStatusSnapshot, String> {
    services.sync.change_preset(preset, confirm_shrink).await
}

#[tauri::command]
pub async fn sync_has_saved_provider_credential(
    services: State<'_, DesktopServices>,
) -> Result<bool, String> {
    services.sync.has_saved_provider_credential().await
}

#[tauri::command]
pub async fn sync_create_pairing_bundle(
    services: State<'_, DesktopServices>,
    request: SyncCreatePairingBundleRequest,
) -> Result<PairingBundle, String> {
    services.sync.create_pairing_bundle(request).await
}

#[tauri::command]
pub async fn sync_join_with_pairing_token(
    services: State<'_, DesktopServices>,
    request: SyncJoinWithPairingTokenRequest,
) -> Result<SyncRunResult, String> {
    services.sync.join_with_pairing_token(request).await
}

#[tauri::command]
pub async fn sync_update_scope(
    services: State<'_, DesktopServices>,
    scope: SyncScopeConfig,
) -> Result<SyncStatusSnapshot, String> {
    services.sync.update_scope(scope).await
}

#[tauri::command]
pub async fn sync_upgrade_remote_vault(
    services: State<'_, DesktopServices>,
    request: SyncUpgradeVaultRequest,
) -> Result<SyncPresetV1, String> {
    services.sync.upgrade_remote_vault(request).await
}

#[tauri::command]
pub async fn sync_upgrade_current_vault(
    services: State<'_, DesktopServices>,
    master_password: String,
    provider_password: Option<String>,
) -> Result<SyncStatusSnapshot, String> {
    services
        .sync
        .upgrade_current_vault(&master_password, provider_password)
        .await
}

#[tauri::command]
pub async fn sync_change_master_password(
    services: State<'_, DesktopServices>,
    request: SyncChangePasswordRequest,
) -> Result<(), String> {
    services.sync.change_master_password(request).await
}

#[tauri::command]
pub async fn sync_generate_recovery_key(
    services: State<'_, DesktopServices>,
) -> Result<String, String> {
    services.sync.generate_recovery_key().await
}

#[tauri::command]
pub async fn sync_list_conflicts(
    services: State<'_, DesktopServices>,
) -> Result<Vec<SyncConflictSummary>, String> {
    services.sync.list_conflicts().await
}

#[tauri::command]
pub async fn sync_get_conflict(
    services: State<'_, DesktopServices>,
    conflict_id: String,
) -> Result<Option<SyncConflictDetail>, String> {
    services.sync.get_conflict(&conflict_id).await
}

#[tauri::command]
pub async fn sync_resolve_conflict(
    services: State<'_, DesktopServices>,
    conflict_id: String,
    resolution: SyncConflictResolution,
) -> Result<(), String> {
    services
        .sync
        .resolve_conflict(&conflict_id, resolution)
        .await
}
