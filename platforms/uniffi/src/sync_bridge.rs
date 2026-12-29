use std::sync::Arc;

#[cfg(test)]
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sona_core::sync::{
    SyncConflictResolution, SyncCredentialStorePort, SyncPresetV1, SyncScopeConfig,
    SyncSecretStore, SyncStatusSnapshot,
};
use sona_runtime_fs::SystemClock;
use sona_sync::{
    JsonFileSyncConfigStore, LocalFsSpeakerSampleStore, PairingSecretMode, SyncApplication,
    SyncProviderFactory, SyncProviderInput, SyncProviderRegistry, SystemSyncApplicationEnvironment,
};
use sona_sync_s3::S3SyncProviderFactory;
use sona_sync_webdav::{WebDavObjectStoreConfig, WebDavSyncProviderFactory};

use crate::app_credential_bridge::FfiAppCredentialBridge;
use crate::application_context::{
    ContextSource, register_app_credential_bridge_for_app_data_dir as register_context_app_cred,
    register_default_app_credential_bridge, register_default_sync_secret_store,
    register_sync_secret_store_for_app_data_dir as register_context_sync_secret_store,
};
use crate::json_bridge::{parse_core_json, serialize_core_json};
use crate::mapper::{provider_configuration_from_ffi, sync_conflict_detail_to_ffi};
use crate::sync_secret_store_bridge::FfiSecretStore;
use crate::{
    FfiDiscoveredVaultSummaryV1, FfiPairingBundleV1, FfiSecret, FfiSyncActivityEntryV1,
    FfiSyncActivityTriggerV1, FfiSyncChangePasswordRequestV1, FfiSyncConflictDetailV1,
    FfiSyncConflictResolutionV1, FfiSyncConflictSummaryV1, FfiSyncCreatePairingBundleRequestV1,
    FfiSyncCreateRequestV1, FfiSyncCreateResultV1, FfiSyncDeviceRecordV1, FfiSyncJoinPreviewV1,
    FfiSyncJoinRequestV1, FfiSyncJoinWithPairingTokenRequestV1, FfiSyncPairingInfoV1,
    FfiSyncPresetV1, FfiSyncProviderDescriptorV1, FfiSyncProviderInputV1, FfiSyncRunResultV1,
    FfiSyncScopeConfigV1, FfiSyncStatusSnapshotV1, FfiSyncUnlockRequestV1,
};
use crate::{SonaCoreBindingError, SonaCoreBindingResult};

const CONFIG_FILE: &str = "sync.json";

pub(crate) fn register_sync_secret_store(store: Arc<dyn FfiSecretStore>) {
    register_default_sync_secret_store(store);
}

pub(crate) fn register_sync_secret_store_for_app_data_dir(
    app_data_dir: &str,
    store: Arc<dyn FfiSecretStore>,
) -> SonaCoreBindingResult<()> {
    register_context_sync_secret_store(app_data_dir, store).map_err(sync_error)
}

pub(crate) fn register_app_credential_bridge(bridge: Arc<dyn FfiAppCredentialBridge>) {
    register_default_app_credential_bridge(bridge);
}

pub(crate) fn register_app_credential_bridge_for_app_data_dir(
    app_data_dir: &str,
    bridge: Arc<dyn FfiAppCredentialBridge>,
) -> SonaCoreBindingResult<()> {
    register_context_app_cred(app_data_dir, bridge).map_err(sync_error)
}

fn application(context: impl Into<ContextSource>) -> SonaCoreBindingResult<Arc<SyncApplication>> {
    let context = context.into().resolve().map_err(sync_error)?;
    let secret_store: Arc<dyn SyncSecretStore> = context.sync_secret_store();
    let credential_store: Arc<dyn SyncCredentialStorePort> = context.app_credential_store();
    Ok(context.sync_application(|sqlite| {
        let speaker_sample_store = Arc::new(LocalFsSpeakerSampleStore::new(
            sqlite.app_data_dir().to_path_buf(),
        ));
        Arc::new(
            SyncApplication::new(
                Arc::new(JsonFileSyncConfigStore::new(
                    sqlite.app_data_dir().join(CONFIG_FILE),
                )),
                Arc::new(sqlite.sync_repository_factory(Arc::new(SystemClock))),
                provider_registry(),
                secret_store,
                Arc::new(SystemSyncApplicationEnvironment),
            )
            .with_credential_store(credential_store)
            .with_speaker_sample_store(speaker_sample_store),
        )
    }))
}

fn provider_registry() -> SyncProviderRegistry {
    SyncProviderRegistry::new([
        Arc::new(WebDavSyncProviderFactory) as Arc<dyn SyncProviderFactory>,
        Arc::new(S3SyncProviderFactory) as Arc<dyn SyncProviderFactory>,
    ])
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
enum ProviderInputWire {
    Canonical(SyncProviderInput),
    LegacyWebDav(WebDavObjectStoreConfig),
}

impl ProviderInputWire {
    fn into_provider_input(self) -> SonaCoreBindingResult<SyncProviderInput> {
        match self {
            Self::Canonical(provider) => Ok(provider),
            Self::LegacyWebDav(config) => webdav_provider_input(config),
        }
    }
}

fn parse_provider_input_json(
    input: &str,
    context: &str,
) -> SonaCoreBindingResult<SyncProviderInput> {
    parse_core_json::<ProviderInputWire>(input, context)?.into_provider_input()
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateRequest {
    provider: ProviderInputWire,
    preset: SyncPresetV1,
    #[serde(default)]
    scope: Option<SyncScopeConfig>,
    master_password: String,
    create_recovery_key: bool,
    #[serde(default)]
    vault_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct JoinRequest {
    provider: ProviderInputWire,
    vault_id: String,
    master_password: String,
    #[serde(default)]
    scope: Option<SyncScopeConfig>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct UnlockRequest {
    #[serde(default)]
    provider_password: String,
    master_password: Option<String>,
    recovery_key: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct CreatePairingBundleRequest {
    mode: PairingSecretMode,
    #[serde(default = "default_true")]
    include_provider_secret: bool,
    #[serde(default)]
    master_password: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct JoinWithPairingTokenRequest {
    token: String,
    secret: String,
    #[serde(default)]
    provider_password: Option<String>,
    #[serde(default)]
    scope: Option<SyncScopeConfig>,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ChangePasswordRequest {
    current_master_password: String,
    next_master_password: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateResult {
    vault_id: String,
    device_id: String,
    recovery_key: Option<String>,
    status: SyncStatusSnapshot,
}

pub(crate) async fn test_provider_json(config_json: String) -> SonaCoreBindingResult<String> {
    let provider = parse_provider_input_json(&config_json, "sync provider")?;
    let descriptor = provider_registry()
        .test_provider(provider)
        .await
        .map_err(sync_error)?;
    serialize_core_json(&descriptor, "sync provider descriptor")
}

pub(crate) async fn get_status_json(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<String> {
    let status = application(context)?.status().await.map_err(sync_error)?;
    serialize_core_json(&status, "sync status")
}

pub(crate) async fn discover_vaults_json(
    context: impl Into<ContextSource>,
    provider_json: String,
) -> SonaCoreBindingResult<String> {
    let provider = parse_provider_input_json(&provider_json, "sync discover vaults provider")?;
    let vaults = application(context)?
        .discover_vaults(provider)
        .await
        .map_err(sync_error)?;
    serialize_core_json(&vaults, "sync discover vaults result")
}

pub(crate) fn get_pairing_info_json(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<String> {
    let info = application(context)?
        .get_pairing_info()
        .map_err(sync_error)?;
    serialize_core_json(&info, "sync pairing info result")
}

pub(crate) async fn create_vault_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: CreateRequest = parse_core_json(&request_json, "sync create request")?;
    let scope = request
        .scope
        .unwrap_or_else(|| SyncScopeConfig::from_preset(request.preset));
    let result = application(context)?
        .create_with_scope(
            request.provider.into_provider_input()?,
            request.vault_id,
            scope,
            &request.master_password,
            request.create_recovery_key,
        )
        .await
        .map_err(sync_error)?;
    serialize_core_json(
        &CreateResult {
            vault_id: result.vault_id,
            device_id: result.device_id,
            recovery_key: result.recovery_key,
            status: result.status,
        },
        "sync create result",
    )
}

pub(crate) async fn preview_join_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: JoinRequest = parse_core_json(&request_json, "sync join preview request")?;
    let preview = application(context)?
        .preview_join(
            request.provider.into_provider_input()?,
            &request.vault_id,
            &request.master_password,
        )
        .await
        .map_err(sync_error)?;
    serialize_core_json(&preview, "sync join preview")
}

pub(crate) async fn join_vault_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: JoinRequest = parse_core_json(&request_json, "sync join request")?;
    let result = application(context)?
        .join_with_scope(
            request.provider.into_provider_input()?,
            &request.vault_id,
            &request.master_password,
            request.scope,
        )
        .await
        .map_err(sync_error)?;
    serialize_core_json(&result, "sync run result")
}

pub(crate) async fn has_saved_provider_credential(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<bool> {
    application(context)?
        .has_saved_provider_credential()
        .await
        .map_err(sync_error)
}

pub(crate) async fn create_pairing_bundle_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: CreatePairingBundleRequest =
        parse_core_json(&request_json, "sync create pairing bundle request")?;
    let bundle = application(context)?
        .create_pairing_bundle(
            request.mode,
            request.include_provider_secret,
            request.master_password.as_deref(),
        )
        .await
        .map_err(sync_error)?;
    serialize_core_json(&bundle, "sync pairing bundle")
}

pub(crate) async fn join_with_pairing_token_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: JoinWithPairingTokenRequest =
        parse_core_json(&request_json, "sync pairing join request")?;
    let override_cred = request
        .provider_password
        .filter(|value| !value.is_empty())
        .map(String::into_bytes);
    let result = application(context)?
        .join_with_pairing_token(
            &request.token,
            &request.secret,
            override_cred,
            request.scope,
        )
        .await
        .map_err(sync_error)?;
    serialize_core_json(&result, "sync run result")
}

pub(crate) async fn update_scope_json(
    context: impl Into<ContextSource>,
    scope_json: String,
) -> SonaCoreBindingResult<String> {
    let scope: SyncScopeConfig = parse_core_json(&scope_json, "sync scope config")?;
    let status = application(context)?
        .update_scope(scope)
        .await
        .map_err(sync_error)?;
    serialize_core_json(&status, "sync status")
}

pub(crate) async fn upgrade_remote_vault_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<String> {
    let request: JoinRequest = parse_core_json(&request_json, "sync upgrade vault request")?;
    let preset = application(context)?
        .upgrade_remote_vault(
            request.provider.into_provider_input()?,
            &request.vault_id,
            &request.master_password,
        )
        .await
        .map_err(sync_error)?;
    serialize_core_json(&preset, "sync upgrade vault preset")
}

pub(crate) async fn unlock_json(
    context: impl Into<ContextSource>,
    request_json: String,
    recovery: bool,
) -> SonaCoreBindingResult<String> {
    let request: UnlockRequest = parse_core_json(&request_json, "sync unlock request")?;
    let application = application(context)?;
    let status = if recovery {
        application
            .unlock_with_recovery_key(
                request.provider_password.into_bytes(),
                request
                    .recovery_key
                    .as_deref()
                    .ok_or_else(|| sync_binding_error("Recovery key is required."))?,
            )
            .await
    } else {
        application
            .unlock_with_password(
                request.provider_password.into_bytes(),
                request
                    .master_password
                    .as_deref()
                    .ok_or_else(|| sync_binding_error("Master password is required."))?,
            )
            .await
    }
    .map_err(sync_error)?;
    serialize_core_json(&status, "sync status")
}

pub(crate) async fn lock(context: impl Into<ContextSource>) -> SonaCoreBindingResult<()> {
    application(context)?
        .lock()
        .await
        .map(|_| ())
        .map_err(sync_application_error)
}

pub(crate) async fn set_paused_json(
    context: impl Into<ContextSource>,
    paused: bool,
) -> SonaCoreBindingResult<String> {
    let status = application(context)?
        .set_paused(paused)
        .await
        .map_err(sync_application_error)?;
    serialize_core_json(&status, "sync status")
}

pub(crate) async fn disconnect_json(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<String> {
    let status = application(context)?
        .disconnect()
        .await
        .map_err(sync_application_error)?;
    serialize_core_json(&status, "sync status")
}

pub(crate) async fn run_now_json(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<String> {
    let result = application(context)?
        .run()
        .await
        .map_err(sync_application_error)?;
    serialize_core_json(&result, "sync run result")
}

pub(crate) async fn change_preset_json(
    context: impl Into<ContextSource>,
    preset_json: String,
    confirm_shrink: bool,
) -> SonaCoreBindingResult<String> {
    let preset: SyncPresetV1 = parse_core_json(&preset_json, "sync preset")?;
    let status = application(context)?
        .change_preset(preset, confirm_shrink)
        .await
        .map_err(sync_application_error)?;
    serialize_core_json(&status, "sync status")
}

pub(crate) async fn change_master_password_json(
    context: impl Into<ContextSource>,
    request_json: String,
) -> SonaCoreBindingResult<()> {
    let request: ChangePasswordRequest =
        parse_core_json(&request_json, "sync password change request")?;
    application(context)?
        .change_master_password(
            &request.current_master_password,
            &request.next_master_password,
        )
        .await
        .map_err(sync_error)
}

pub(crate) async fn generate_recovery_key(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<String> {
    application(context)?
        .generate_recovery_key()
        .await
        .map_err(sync_error)
}

pub(crate) fn list_conflicts_json(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<String> {
    let conflicts = application(context)?.list_conflicts().map_err(sync_error)?;
    serialize_core_json(&conflicts, "sync conflicts")
}

pub(crate) fn get_conflict_json(
    context: impl Into<ContextSource>,
    conflict_id: String,
) -> SonaCoreBindingResult<String> {
    let conflict = application(context)?
        .get_conflict(&conflict_id)
        .map_err(sync_error)?;
    serialize_core_json(&conflict, "sync conflict")
}

pub(crate) async fn resolve_conflict_json(
    context: impl Into<ContextSource>,
    conflict_id: String,
    resolution_json: String,
) -> SonaCoreBindingResult<()> {
    let resolution: SyncConflictResolution =
        parse_core_json(&resolution_json, "sync conflict resolution")?;
    resolve_conflict_and_reconcile(context, &conflict_id, resolution).await
}

async fn resolve_conflict_and_reconcile(
    context: impl Into<ContextSource>,
    conflict_id: &str,
    resolution: SyncConflictResolution,
) -> SonaCoreBindingResult<()> {
    let app = application(context)?;
    app.resolve_conflict(conflict_id, resolution)
        .map_err(sync_error)?;
    if let Err(error) = app.reconcile_credentials_if_unlocked().await {
        log::warn!("failed to reconcile remote credential after conflict resolution: {error}");
    }
    Ok(())
}

// ------------------------------------------------------------ typed V1 ---
//
// Every function below drives the same `SyncApplication` method as its `_json`
// sibling. Credentials arrive as `FfiSecret` handles so they never reach a
// generated Kotlin `toString()`; only the provider `configuration` stays a
// JSON leaf, because Sync is provider-neutral by design.

fn provider_input_from_ffi(
    provider: &FfiSyncProviderInputV1,
) -> SonaCoreBindingResult<SyncProviderInput> {
    Ok(SyncProviderInput {
        provider_id: provider.provider_id.clone(),
        configuration: provider_configuration_from_ffi(provider).map_err(sync_error)?,
    })
}

pub(crate) async fn test_provider_v1(
    provider: FfiSyncProviderInputV1,
) -> SonaCoreBindingResult<FfiSyncProviderDescriptorV1> {
    let provider = provider_input_from_ffi(&provider)?;
    provider_registry()
        .test_provider(provider)
        .await
        .map(Into::into)
        .map_err(sync_error)
}

pub(crate) async fn get_status_v1(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    application(context)?
        .status()
        .await
        .map(Into::into)
        .map_err(sync_error)
}

pub(crate) async fn discover_vaults_v1(
    context: impl Into<ContextSource>,
    provider: FfiSyncProviderInputV1,
) -> SonaCoreBindingResult<Vec<FfiDiscoveredVaultSummaryV1>> {
    let provider = provider_input_from_ffi(&provider)?;
    application(context)?
        .discover_vaults(provider)
        .await
        .map(|vaults| vaults.into_iter().map(Into::into).collect())
        .map_err(sync_error)
}

pub(crate) fn get_pairing_info_v1(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<Option<FfiSyncPairingInfoV1>> {
    application(context)?
        .get_pairing_info()
        .map(|info| info.map(Into::into))
        .map_err(sync_error)
}

pub(crate) async fn create_vault_v1(
    context: impl Into<ContextSource>,
    request: FfiSyncCreateRequestV1,
) -> SonaCoreBindingResult<FfiSyncCreateResultV1> {
    let provider = provider_input_from_ffi(&request.provider)?;
    let scope = request
        .scope
        .map(Into::into)
        .unwrap_or_else(|| SyncScopeConfig::from_preset(request.preset.into()));
    let result = application(context)?
        .create_with_scope(
            provider,
            request.vault_id,
            scope,
            request.master_password.expose(),
            request.create_recovery_key,
        )
        .await
        .map_err(sync_error)?;
    Ok(FfiSyncCreateResultV1 {
        vault_id: result.vault_id,
        device_id: result.device_id,
        recovery_key: result.recovery_key.map(FfiSecret::new),
        status: result.status.into(),
    })
}

pub(crate) async fn preview_join_v1(
    context: impl Into<ContextSource>,
    request: FfiSyncJoinRequestV1,
) -> SonaCoreBindingResult<FfiSyncJoinPreviewV1> {
    let provider = provider_input_from_ffi(&request.provider)?;
    application(context)?
        .preview_join(
            provider,
            &request.vault_id,
            request.master_password.expose(),
        )
        .await
        .map(Into::into)
        .map_err(sync_error)
}

pub(crate) async fn join_vault_v1(
    context: impl Into<ContextSource>,
    request: FfiSyncJoinRequestV1,
) -> SonaCoreBindingResult<FfiSyncRunResultV1> {
    let provider = provider_input_from_ffi(&request.provider)?;
    application(context)?
        .join_with_scope(
            provider,
            &request.vault_id,
            request.master_password.expose(),
            request.scope.map(Into::into),
        )
        .await
        .map(Into::into)
        .map_err(sync_error)
}

pub(crate) async fn create_pairing_bundle_v1(
    context: impl Into<ContextSource>,
    request: FfiSyncCreatePairingBundleRequestV1,
) -> SonaCoreBindingResult<Arc<FfiPairingBundleV1>> {
    let master_password = request
        .master_password
        .as_ref()
        .map(|secret| secret.expose().to_string());
    application(context)?
        .create_pairing_bundle(
            request.mode.into(),
            request.include_provider_secret,
            master_password.as_deref(),
        )
        .await
        .map(|bundle| Arc::new(FfiPairingBundleV1::from(bundle)))
        .map_err(sync_error)
}

pub(crate) async fn join_with_pairing_token_v1(
    context: impl Into<ContextSource>,
    request: FfiSyncJoinWithPairingTokenRequestV1,
) -> SonaCoreBindingResult<FfiSyncRunResultV1> {
    let override_cred = request
        .provider_password
        .as_ref()
        .map(|secret| secret.expose().as_bytes().to_vec())
        .filter(|bytes| !bytes.is_empty());
    application(context)?
        .join_with_pairing_token(
            request.token.expose(),
            request.secret.expose(),
            override_cred,
            request.scope.map(Into::into),
        )
        .await
        .map(Into::into)
        .map_err(sync_error)
}

pub(crate) async fn update_scope_v1(
    context: impl Into<ContextSource>,
    scope: FfiSyncScopeConfigV1,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    application(context)?
        .update_scope(scope.into())
        .await
        .map(Into::into)
        .map_err(sync_error)
}

pub(crate) async fn upgrade_remote_vault_v1(
    context: impl Into<ContextSource>,
    request: FfiSyncJoinRequestV1,
) -> SonaCoreBindingResult<FfiSyncPresetV1> {
    let provider = provider_input_from_ffi(&request.provider)?;
    application(context)?
        .upgrade_remote_vault(
            provider,
            &request.vault_id,
            request.master_password.expose(),
        )
        .await
        .map(Into::into)
        .map_err(sync_error)
}

pub(crate) async fn upgrade_current_vault_v1(
    context: impl Into<ContextSource>,
    master_password: Arc<FfiSecret>,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    application(context)?
        .upgrade_current_vault(master_password.expose())
        .await
        .map(Into::into)
        .map_err(sync_error)
}

pub(crate) async fn upgrade_locked_vault_v1(
    context: impl Into<ContextSource>,
    request: FfiSyncUnlockRequestV1,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    let provider_password = request.provider_password.expose().as_bytes().to_vec();
    let secret = request
        .master_password
        .as_ref()
        .or(request.recovery_key.as_ref())
        .ok_or_else(|| sync_binding_error("Master password or recovery key is required."))?;
    application(context)?
        .upgrade_current_vault_with_provider_credential(provider_password, secret.expose())
        .await
        .map(Into::into)
        .map_err(sync_error)
}

pub(crate) async fn unlock_v1(
    context: impl Into<ContextSource>,
    request: FfiSyncUnlockRequestV1,
    recovery: bool,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    let application = application(context)?;
    let provider_password = request.provider_password.expose().as_bytes().to_vec();
    let status = if recovery {
        let recovery_key = request
            .recovery_key
            .as_ref()
            .ok_or_else(|| sync_binding_error("Recovery key is required."))?;
        application
            .unlock_with_recovery_key(provider_password, recovery_key.expose())
            .await
    } else {
        let master_password = request
            .master_password
            .as_ref()
            .ok_or_else(|| sync_binding_error("Master password is required."))?;
        application
            .unlock_with_password(provider_password, master_password.expose())
            .await
    }
    .map_err(sync_application_error)?;
    Ok(status.into())
}

pub(crate) async fn set_paused_v1(
    context: impl Into<ContextSource>,
    paused: bool,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    application(context)?
        .set_paused(paused)
        .await
        .map(Into::into)
        .map_err(sync_application_error)
}

pub(crate) async fn disconnect_if_configured(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<()> {
    let context = context.into();
    let app_data_dir = context.app_data_dir().map_err(sync_error)?;
    if !app_data_dir.join(CONFIG_FILE).exists() {
        return Ok(());
    }
    let app = application(context)?;
    let status = app.status().await.map_err(sync_application_error)?;
    if status.state != sona_core::sync::SyncLifecycleState::Disabled {
        app.disconnect().await.map_err(sync_application_error)?;
    }
    Ok(())
}

pub(crate) async fn disconnect_v1(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    application(context)?
        .disconnect()
        .await
        .map(Into::into)
        .map_err(sync_application_error)
}

pub(crate) async fn run_now_v1(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<FfiSyncRunResultV1> {
    application(context)?
        .run()
        .await
        .map(Into::into)
        .map_err(sync_application_error)
}

pub(crate) async fn change_preset_v1(
    context: impl Into<ContextSource>,
    preset: FfiSyncPresetV1,
    confirm_shrink: bool,
) -> SonaCoreBindingResult<FfiSyncStatusSnapshotV1> {
    application(context)?
        .change_preset(preset.into(), confirm_shrink)
        .await
        .map(Into::into)
        .map_err(sync_application_error)
}

pub(crate) async fn change_master_password_v1(
    context: impl Into<ContextSource>,
    request: FfiSyncChangePasswordRequestV1,
) -> SonaCoreBindingResult<()> {
    application(context)?
        .change_master_password(
            request.current_master_password.expose(),
            request.next_master_password.expose(),
        )
        .await
        .map_err(sync_application_error)
}

pub(crate) fn list_conflicts_v1(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<Vec<FfiSyncConflictSummaryV1>> {
    Ok(application(context)?
        .list_conflicts()
        .map_err(sync_error)?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub(crate) fn get_conflict_v1(
    context: impl Into<ContextSource>,
    conflict_id: String,
) -> SonaCoreBindingResult<Option<FfiSyncConflictDetailV1>> {
    application(context)?
        .get_conflict(&conflict_id)
        .map_err(sync_error)?
        .map(sync_conflict_detail_to_ffi)
        .transpose()
        .map_err(sync_error)
}

pub(crate) async fn resolve_conflict_v1(
    context: impl Into<ContextSource>,
    conflict_id: String,
    resolution: FfiSyncConflictResolutionV1,
) -> SonaCoreBindingResult<()> {
    resolve_conflict_and_reconcile(context, &conflict_id, resolution.into()).await
}

pub(crate) async fn run_with_trigger_v1(
    context: impl Into<ContextSource>,
    trigger: FfiSyncActivityTriggerV1,
) -> SonaCoreBindingResult<FfiSyncRunResultV1> {
    application(context)?
        .run_with_trigger(trigger.into())
        .await
        .map(Into::into)
        .map_err(sync_application_error)
}

pub(crate) async fn update_provider_config_v1(
    context: impl Into<ContextSource>,
    provider: FfiSyncProviderInputV1,
) -> SonaCoreBindingResult<FfiSyncPairingInfoV1> {
    let provider = provider_input_from_ffi(&provider)?;
    application(context)?
        .update_provider_config(provider)
        .await
        .map(Into::into)
        .map_err(sync_application_error)
}

pub(crate) async fn list_devices_v1(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<Vec<FfiSyncDeviceRecordV1>> {
    application(context)?
        .list_devices()
        .await
        .map(|items| items.into_iter().map(Into::into).collect())
        .map_err(sync_application_error)
}

pub(crate) async fn rename_current_device_v1(
    context: impl Into<ContextSource>,
    display_name: String,
) -> SonaCoreBindingResult<FfiSyncDeviceRecordV1> {
    application(context)?
        .rename_current_device(&display_name)
        .await
        .map(Into::into)
        .map_err(sync_application_error)
}

pub(crate) async fn remove_device_v1(
    context: impl Into<ContextSource>,
    device_id: String,
) -> SonaCoreBindingResult<()> {
    application(context)?
        .remove_device(&device_id)
        .await
        .map_err(sync_application_error)
}

pub(crate) fn list_activity_logs_v1(
    context: impl Into<ContextSource>,
    limit: u32,
) -> SonaCoreBindingResult<Vec<FfiSyncActivityEntryV1>> {
    application(context)?
        .list_activity_logs(limit as usize)
        .map(|items| items.into_iter().map(Into::into).collect())
        .map_err(sync_error)
}

fn webdav_provider_input(
    config: WebDavObjectStoreConfig,
) -> SonaCoreBindingResult<SyncProviderInput> {
    Ok(SyncProviderInput {
        provider_id: "webdav".to_string(),
        configuration: serde_json::to_value(config).map_err(sync_error)?,
    })
}

fn normalize_sync_error_reason(message: String) -> String {
    match message.as_str() {
        "Sync provider does not support required conditional object operations." => {
            "WebDAV server lacks required conditional object operations.".to_string()
        }
        "Sync connection metadata exists but local sync state is missing." => {
            "SQLite sync state is missing.".to_string()
        }
        "Local sync state is missing." => "Sync is not configured.".to_string(),
        _ => message
            .strip_prefix("Sync configuration error: ")
            .map_or(message.clone(), str::to_string),
    }
}

fn sync_application_error(error: sona_sync::SyncApplicationError) -> SonaCoreBindingError {
    let code = sona_sync::sync_application_error_code(&error);
    let reason = normalize_sync_error_reason(error.to_string());
    SonaCoreBindingError::Sync {
        code: code.to_string(),
        reason,
    }
}

fn sync_error(error: impl ToString) -> SonaCoreBindingError {
    sync_binding_error(normalize_sync_error_reason(error.to_string()))
}

fn sync_binding_error(reason: impl Into<String>) -> SonaCoreBindingError {
    SonaCoreBindingError::Sync {
        code: "sync_error".to_string(),
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application_context::ApplicationContextRegistry;
    use sona_core::sync::SyncLifecycleState;
    use sona_sync::SyncApplicationError;
    use std::collections::BTreeMap;
    use std::sync::Mutex as StdMutex;

    #[derive(Default)]
    struct MemoryFfiSecretStore {
        values: StdMutex<BTreeMap<String, Vec<u8>>>,
    }

    #[async_trait]
    impl FfiSecretStore for MemoryFfiSecretStore {
        async fn get(&self, key: String) -> SonaCoreBindingResult<Option<Vec<u8>>> {
            Ok(self.values.lock().unwrap().get(&key).cloned())
        }

        async fn set(&self, key: String, value: Vec<u8>) -> SonaCoreBindingResult<()> {
            self.values.lock().unwrap().insert(key, value);
            Ok(())
        }

        async fn delete(&self, key: String) -> SonaCoreBindingResult<()> {
            self.values.lock().unwrap().remove(&key);
            Ok(())
        }
    }

    #[test]
    fn sync_provider_input_accepts_canonical_and_legacy_webdav_json() {
        let webdav = serde_json::json!({
            "serverUrl": "https://dav.example.com",
            "remoteRoot": "sona",
            "username": "alice",
            "password": "secret"
        });
        let canonical = parse_provider_input_json(
            &serde_json::json!({
                "providerId": "webdav",
                "configuration": webdav.clone()
            })
            .to_string(),
            "sync provider",
        )
        .unwrap();
        let legacy = parse_provider_input_json(&webdav.to_string(), "sync provider").unwrap();

        assert_eq!(canonical, legacy);
        assert_eq!(canonical.provider_id, "webdav");
        assert_eq!(canonical.configuration, webdav);
    }

    #[test]
    fn sync_lifecycle_requests_accept_both_provider_wire_shapes() {
        let webdav = serde_json::json!({
            "serverUrl": "https://dav.example.com",
            "remoteRoot": "sona",
            "username": "alice",
            "password": "secret"
        });
        for provider in [
            serde_json::json!({
                "providerId": "webdav",
                "configuration": webdav.clone()
            }),
            webdav.clone(),
        ] {
            let request: CreateRequest = serde_json::from_value(serde_json::json!({
                "provider": provider,
                "preset": "standard",
                "masterPassword": "master-password",
                "createRecoveryKey": true
            }))
            .unwrap();
            assert_eq!(
                request.provider.into_provider_input().unwrap().provider_id,
                "webdav"
            );
        }
    }

    #[tokio::test]
    async fn unconfigured_status_uses_the_shared_disabled_contract() {
        let directory = tempfile::tempdir().unwrap();
        let app_data_dir = directory.path().to_string_lossy().into_owned();
        let json = get_status_json(app_data_dir.clone()).await.unwrap();
        let status: SyncStatusSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(status.state, SyncLifecycleState::Disabled);
        assert_eq!(status.pending_operation_count, 0);
        let _ = crate::application_context::release_application_context(&app_data_dir).unwrap();
    }

    #[tokio::test]
    async fn secret_store_proxy_is_noop_until_a_foreign_store_is_registered() {
        let directory = tempfile::tempdir().unwrap();
        let mut registry = ApplicationContextRegistry::with_capacity(2);
        let context = registry.get_or_open(directory.path()).unwrap();
        let proxy = context.sync_secret_store();

        assert_eq!(proxy.read_secret("missing").await.unwrap(), None);
        proxy.write_secret("ephemeral", b"ignored").await.unwrap();
        proxy.delete_secret("ephemeral").await.unwrap();

        let store = Arc::new(MemoryFfiSecretStore::default());
        registry.register_default_sync_secret_store(store.clone());
        proxy.write_secret("provider", b"password").await.unwrap();
        assert_eq!(
            proxy.read_secret("provider").await.unwrap(),
            Some(b"password".to_vec())
        );
        proxy.delete_secret("provider").await.unwrap();
        assert_eq!(proxy.read_secret("provider").await.unwrap(), None);
    }

    #[tokio::test]
    async fn secret_store_registration_is_isolated_per_application_context() {
        let first_directory = tempfile::tempdir().unwrap();
        let second_directory = tempfile::tempdir().unwrap();
        let first_path = first_directory.path().to_string_lossy().into_owned();
        let second_path = second_directory.path().to_string_lossy().into_owned();
        let first_store = Arc::new(MemoryFfiSecretStore::default());
        let second_store = Arc::new(MemoryFfiSecretStore::default());

        register_sync_secret_store_for_app_data_dir(&first_path, first_store.clone()).unwrap();
        register_sync_secret_store_for_app_data_dir(&second_path, second_store.clone()).unwrap();

        let first_proxy = crate::application_context::application_context(&first_path)
            .unwrap()
            .sync_secret_store();
        let second_proxy = crate::application_context::application_context(&second_path)
            .unwrap()
            .sync_secret_store();
        first_proxy
            .write_secret("provider", b"first")
            .await
            .unwrap();
        second_proxy
            .write_secret("provider", b"second")
            .await
            .unwrap();

        assert_eq!(
            first_store.get("provider".to_string()).await.unwrap(),
            Some(b"first".to_vec())
        );
        assert_eq!(
            second_store.get("provider".to_string()).await.unwrap(),
            Some(b"second".to_vec())
        );
        let _ = crate::application_context::release_application_context(&first_path).unwrap();
        let _ = crate::application_context::release_application_context(&second_path).unwrap();
    }

    #[tokio::test]
    async fn path_registration_updates_an_existing_application_context() {
        let directory = tempfile::tempdir().unwrap();
        let app_data_dir = directory.path().to_string_lossy().into_owned();
        let _application = application(app_data_dir.as_str()).unwrap();
        let store = Arc::new(MemoryFfiSecretStore::default());

        register_sync_secret_store_for_app_data_dir(&app_data_dir, store.clone()).unwrap();
        crate::application_context::application_context(&app_data_dir)
            .unwrap()
            .sync_secret_store()
            .write_secret("vault", b"key")
            .await
            .unwrap();

        assert_eq!(
            store.get("vault".to_string()).await.unwrap(),
            Some(b"key".to_vec())
        );
        let _ = crate::application_context::release_application_context(&app_data_dir).unwrap();
    }

    #[tokio::test]
    async fn application_is_cached_per_data_directory_and_can_be_recreated() {
        let directory = tempfile::tempdir().unwrap();
        let app_data_dir = directory.path().to_string_lossy().into_owned();

        let first = application(app_data_dir.as_str()).unwrap();
        let second = application(app_data_dir.as_str()).unwrap();
        assert!(Arc::ptr_eq(&first, &second));

        assert!(crate::application_context::release_application_context(&app_data_dir).unwrap());
        assert!(!crate::application_context::release_application_context(&app_data_dir).unwrap());
        let restarted = application(app_data_dir.as_str()).unwrap();
        assert!(!Arc::ptr_eq(&first, &restarted));
        assert_eq!(
            restarted.status().await.unwrap().state,
            SyncLifecycleState::Disabled
        );
        let _ = crate::application_context::release_application_context(&app_data_dir).unwrap();
    }

    #[test]
    fn shared_application_errors_keep_the_existing_uniffi_text_contract() {
        let cases = [
            (
                SyncApplicationError::InvalidState(
                    "Sync provider does not support required conditional object operations."
                        .to_string(),
                ),
                "WebDAV server lacks required conditional object operations.",
            ),
            (
                SyncApplicationError::InvalidState(
                    "Sync connection metadata exists but local sync state is missing.".to_string(),
                ),
                "SQLite sync state is missing.",
            ),
            (
                SyncApplicationError::InvalidState("Local sync state is missing.".to_string()),
                "Sync is not configured.",
            ),
            (
                SyncApplicationError::Config("invalid sync.json".to_string()),
                "invalid sync.json",
            ),
        ];

        for (error, expected) in cases {
            assert!(matches!(
                sync_application_error(error),
                SonaCoreBindingError::Sync { reason, .. } if reason == expected
            ));
        }
    }

    #[test]
    fn sync_application_contention_errors_emit_structured_codes() {
        assert!(matches!(
            sync_application_error(SyncApplicationError::RunAlreadyInProgress),
            SonaCoreBindingError::Sync { code, reason }
                if code == "sync_run_in_progress"
                    && reason == "A sync run is already in progress."
        ));
        assert!(matches!(
            sync_application_error(SyncApplicationError::LifecycleOperationInProgress),
            SonaCoreBindingError::Sync { code, reason }
                if code == "sync_lifecycle_in_progress"
                    && reason == "Another sync lifecycle operation is in progress."
        ));
    }
}
