use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bytes::Bytes;
use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sona_core::sync::{
    CredentialCategory, LocalCredentialRecord, SYNC_LEGACY_PROTOCOL_VERSION_V3,
    SYNC_PROTOCOL_VERSION, SyncActivityEntry, SyncActivityOutcome, SyncActivityTrigger,
    SyncConflictDetail, SyncConflictResolution, SyncConflictSummary, SyncCredentialScopes,
    SyncCredentialStorePort, SyncDevicePlatform, SyncDeviceRecord, SyncError, SyncErrorSnapshot,
    SyncLifecycleState, SyncLocalRepository, SyncObject, SyncObjectPrefix, SyncObjectStore,
    SyncPresetV1, SyncPutResult, SyncRepositoryFactory, SyncRunResult, SyncScopeConfig,
    SyncSecretStore, SyncSpeakerSampleStorePort, SyncStatusSnapshot,
};
use tokio::sync::Mutex;

use crate::crypto::{
    DeviceHeadV1, DeviceProfilePayloadV1, PairingPayloadV3, decode_encrypted_pairing_token,
    derive_credential_subkey, derive_device_registry_subkey, encode_encrypted_pairing_token,
    generate_pairing_pin, open_credential_envelope, open_device_head, open_device_profile,
    seal_credential_envelope, seal_device_head, seal_device_profile, unlock_with_master_password,
    verify_vault_header_mac,
};
use crate::protocol::{device_head_object_key, device_profile_object_key};
use crate::runtime::{
    CachedVaultManifest, load_remote_state_for_join, update_manifest_device_revocation,
};
use crate::vault::{
    OpenedRemoteVault, change_remote_master_password, create_remote_vault, load_remote_header_raw,
    open_remote_vault_with_password_from_raw, open_remote_vault_with_password_or_recovery_key,
    open_remote_vault_with_recovery_key_from_raw, open_remote_vault_with_vault_key,
    regenerate_remote_recovery_key, unlock_header_version, update_remote_vault_preset,
    upgrade_remote_vault_to_v4,
};
use crate::{SyncBackoffPolicy, SyncRuntime};

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum SyncApplicationError {
    #[error("Sync configuration error: {0}")]
    Config(String),
    #[error("Unknown sync provider: {0}")]
    UnknownProvider(String),
    #[error("{0}")]
    InvalidState(String),
    #[error("A sync run is already in progress.")]
    RunAlreadyInProgress,
    #[error("Another sync lifecycle operation is in progress.")]
    LifecycleOperationInProgress,
    #[error(transparent)]
    Sync(#[from] SyncError),
    #[error(transparent)]
    Preset(#[from] SyncPresetChangeError),
}

pub trait SyncApplicationEnvironment: Send + Sync {
    fn now_ms(&self) -> u64;
    fn next_id(&self) -> String;
    fn jitter(&self) -> u32;
    fn device_name(&self) -> String {
        default_device_name()
    }
    fn device_platform(&self) -> SyncDevicePlatform {
        default_device_platform()
    }
    fn app_version(&self) -> Option<String> {
        None
    }
}

fn default_device_platform() -> SyncDevicePlatform {
    if cfg!(target_os = "windows") {
        SyncDevicePlatform::DesktopWindows
    } else if cfg!(target_os = "macos") {
        SyncDevicePlatform::DesktopMacos
    } else if cfg!(target_os = "linux") {
        SyncDevicePlatform::DesktopLinux
    } else if cfg!(target_os = "android") {
        SyncDevicePlatform::Android
    } else {
        SyncDevicePlatform::Unknown
    }
}

fn default_device_name() -> String {
    for key in ["COMPUTERNAME", "HOSTNAME", "USER"] {
        if let Ok(value) = std::env::var(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return trimmed.chars().take(48).collect();
            }
        }
    }
    match default_device_platform() {
        SyncDevicePlatform::DesktopWindows => "Windows Desktop".to_string(),
        SyncDevicePlatform::DesktopMacos => "Mac".to_string(),
        SyncDevicePlatform::DesktopLinux => "Linux Desktop".to_string(),
        SyncDevicePlatform::Android => "Android Device".to_string(),
        SyncDevicePlatform::Cli => "CLI Client".to_string(),
        SyncDevicePlatform::Unknown => "Sona Device".to_string(),
    }
}

#[derive(Default)]
pub struct SystemSyncApplicationEnvironment;

impl SyncApplicationEnvironment for SystemSyncApplicationEnvironment {
    fn now_ms(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| {
                u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
            })
    }

    fn next_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }

    fn jitter(&self) -> u32 {
        (uuid::Uuid::new_v4().as_u128() % 1_000_001) as u32
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncProviderInput {
    pub provider_id: String,
    pub configuration: Value,
}

#[derive(Clone)]
pub struct SyncProvider {
    pub descriptor: sona_core::sync::SyncProviderDescriptor,
    pub store: Arc<dyn SyncObjectStore>,
    pub persisted_configuration: Value,
    pub credential: Vec<u8>,
}

#[async_trait]
pub trait SyncProviderFactory: Send + Sync {
    fn provider_id(&self) -> &str;
    fn credential_secret_key(&self, vault_id: &str) -> String;
    async fn prepare(&self, configuration: Value) -> Result<SyncProvider, SyncError>;
    async fn restore(
        &self,
        persisted_configuration: Value,
        credential: Vec<u8>,
    ) -> Result<SyncProvider, SyncError>;
}

#[derive(Clone, Default)]
pub struct SyncProviderRegistry {
    factories: BTreeMap<String, Arc<dyn SyncProviderFactory>>,
}

impl SyncProviderRegistry {
    pub fn new(factories: impl IntoIterator<Item = Arc<dyn SyncProviderFactory>>) -> Self {
        let mut registry = Self::default();
        for factory in factories {
            registry.register(factory);
        }
        registry
    }

    pub fn register(&mut self, factory: Arc<dyn SyncProviderFactory>) {
        self.factories
            .insert(factory.provider_id().to_string(), factory);
    }

    pub async fn prepare(
        &self,
        input: SyncProviderInput,
    ) -> Result<SyncProvider, SyncApplicationError> {
        self.factory(&input.provider_id)?
            .prepare(input.configuration)
            .await
            .map_err(Into::into)
    }

    pub async fn test_provider(
        &self,
        input: SyncProviderInput,
    ) -> Result<sona_core::sync::SyncProviderDescriptor, SyncApplicationError> {
        let provider = self.prepare(input).await?;
        let capabilities = provider.store.probe().await?;
        if !capabilities.conditional_create
            || !capabilities.compare_and_swap
            || !capabilities.delete
        {
            return Err(SyncApplicationError::InvalidState(
                "Sync provider does not support required conditional object operations."
                    .to_string(),
            ));
        }
        Ok(provider.descriptor)
    }

    pub async fn restore(
        &self,
        provider_id: &str,
        persisted_configuration: Value,
        credential: Vec<u8>,
    ) -> Result<SyncProvider, SyncApplicationError> {
        self.factory(provider_id)?
            .restore(persisted_configuration, credential)
            .await
            .map_err(Into::into)
    }

    pub fn credential_secret_key(
        &self,
        provider_id: &str,
        vault_id: &str,
    ) -> Result<String, SyncApplicationError> {
        Ok(self.factory(provider_id)?.credential_secret_key(vault_id))
    }

    fn factory(
        &self,
        provider_id: &str,
    ) -> Result<&Arc<dyn SyncProviderFactory>, SyncApplicationError> {
        self.factories
            .get(provider_id)
            .ok_or_else(|| SyncApplicationError::UnknownProvider(provider_id.to_string()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncCreateResult {
    pub vault_id: String,
    pub device_id: String,
    pub recovery_key: Option<String>,
    pub status: SyncStatusSnapshot,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredVaultSummary {
    pub vault_id: String,
    pub preset: SyncPresetV1,
    #[serde(default)]
    pub protocol_version: u64,
    #[serde(default)]
    pub needs_upgrade: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PairingSecretMode {
    Pin,
    MasterPassword,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PairingBundle {
    pub token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    pub includes_provider_secret: bool,
    pub includes_vault_key: bool,
    pub vault_id: String,
    pub provider_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncPairingInfo {
    pub provider_id: String,
    pub vault_id: String,
    pub server_url: Option<String>,
    pub remote_root: Option<String>,
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access_key_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force_path_style: Option<bool>,
}

struct UnlockedSession {
    provider: SyncProvider,
    vault_key: zeroize::Zeroizing<Vec<u8>>,
    opened: Option<OpenedRemoteVault>,
    cached_manifest: Option<CachedVaultManifest>,
}

struct SyncRunGuard<'a>(&'a AtomicBool);

impl Drop for SyncRunGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

pub struct SyncApplication {
    config_store: Arc<dyn SyncConfigStore>,
    repository_factory: Arc<dyn SyncRepositoryFactory>,
    providers: SyncProviderRegistry,
    secret_store: Arc<dyn SyncSecretStore>,
    credential_store: Option<Arc<dyn SyncCredentialStorePort>>,
    speaker_sample_store: Option<Arc<dyn SyncSpeakerSampleStorePort>>,
    speaker_digest_cache: std::sync::Mutex<crate::speaker_samples::SpeakerDigestCache>,
    environment: Arc<dyn SyncApplicationEnvironment>,
    lifecycle: Mutex<()>,
    session: Mutex<Option<UnlockedSession>>,
    syncing: AtomicBool,
    manually_locked: AtomicBool,
    device_names_cache: std::sync::RwLock<BTreeMap<String, String>>,
}

impl SyncApplication {
    pub fn new(
        config_store: Arc<dyn SyncConfigStore>,
        repository_factory: Arc<dyn SyncRepositoryFactory>,
        providers: SyncProviderRegistry,
        secret_store: Arc<dyn SyncSecretStore>,
        environment: Arc<dyn SyncApplicationEnvironment>,
    ) -> Self {
        Self {
            config_store,
            repository_factory,
            providers,
            secret_store,
            credential_store: None,
            speaker_sample_store: None,
            speaker_digest_cache: std::sync::Mutex::new(std::collections::HashMap::new()),
            environment,
            lifecycle: Mutex::new(()),
            session: Mutex::new(None),
            syncing: AtomicBool::new(false),
            manually_locked: AtomicBool::new(false),
            device_names_cache: std::sync::RwLock::new(BTreeMap::new()),
        }
    }

    pub fn with_credential_store(
        mut self,
        credential_store: Arc<dyn SyncCredentialStorePort>,
    ) -> Self {
        self.credential_store = Some(credential_store);
        self
    }

    pub fn with_speaker_sample_store(
        mut self,
        speaker_sample_store: Arc<dyn SyncSpeakerSampleStorePort>,
    ) -> Self {
        self.speaker_sample_store = Some(speaker_sample_store);
        self
    }

    pub async fn status(&self) -> Result<SyncStatusSnapshot, SyncApplicationError> {
        let Some(config) = self.config_store.load()? else {
            return Ok(disabled_sync_status());
        };
        let repository = self.repository()?.ok_or_else(|| {
            SyncApplicationError::InvalidState(
                "Sync connection metadata exists but local sync state is missing.".to_string(),
            )
        })?;
        let runtime = repository.runtime_repository().load_runtime_state()?;
        let effective_scope = config.scope.unwrap_or(runtime.scope);
        let (unlocked, session_protocol_version, recommended_poll_interval_ms) = {
            let guard = self.session.lock().await;
            if let Some(session) = guard.as_ref() {
                let hint = session.provider.store.rate_limit_hint();
                (
                    true,
                    session.opened.as_ref().map(|o| o.header.protocol_version),
                    Some(
                        hint.recommended_poll_interval_ms
                            .max(hint.min_poll_interval_ms),
                    ),
                )
            } else {
                drop(guard);
                let restorable = if !self.manually_locked.load(Ordering::SeqCst) {
                    self.has_restorable_session_secrets(&config).await
                } else {
                    false
                };
                (restorable, None, None)
            }
        };
        let protocol_version = session_protocol_version.or(config.vault_protocol_version);
        Ok(build_sync_status_with_scope(
            SyncStatusContext {
                provider_id: config.provider_id,
                vault_id: config.vault_id,
                preset: runtime.preset,
                protocol_version,
                recommended_poll_interval_ms,
                paused: repository.is_paused()?,
                unlocked,
                syncing: self.syncing.load(Ordering::SeqCst),
                pending_operation_count: repository.pending_operation_count()?,
                conflict_count: repository.unresolved_conflict_count()?,
            },
            Some(effective_scope),
            &config.retry,
        ))
    }

    pub async fn has_saved_provider_credential(&self) -> Result<bool, SyncApplicationError> {
        let Some(config) = self.config_store.load()? else {
            return Ok(false);
        };
        let provider_key = self
            .providers
            .credential_secret_key(&config.provider_id, &config.vault_id)?;
        Ok(self
            .secret_store
            .read_secret(&provider_key)
            .await?
            .is_some())
    }

    pub async fn test_provider(
        &self,
        provider_input: SyncProviderInput,
    ) -> Result<sona_core::sync::SyncProviderDescriptor, SyncApplicationError> {
        self.providers.test_provider(provider_input).await
    }

    pub async fn discover_vaults(
        &self,
        provider_input: SyncProviderInput,
    ) -> Result<Vec<DiscoveredVaultSummary>, SyncApplicationError> {
        let provider = self.providers.prepare(provider_input).await?;
        let capabilities = provider.store.probe().await?;
        if !capabilities.conditional_create
            || !capabilities.compare_and_swap
            || !capabilities.delete
        {
            return Err(SyncApplicationError::InvalidState(
                "Sync provider does not support required conditional object operations."
                    .to_string(),
            ));
        }
        let prefix = sona_core::sync::SyncObjectPrefix::parse("sona-sync/v1")?;
        let mut continuation = None;
        let mut vault_ids = BTreeSet::new();
        loop {
            let page = provider
                .store
                .list(&prefix, continuation.as_deref())
                .await
                .map_err(Into::<SyncApplicationError>::into)?;
            for object in page.objects {
                let key = object.key.as_str();
                if let Some(vault_id) = key
                    .strip_prefix("sona-sync/v1/")
                    .and_then(|rest| rest.strip_suffix("/vault.json"))
                    .filter(|id| !id.contains('/') && !id.is_empty())
                {
                    vault_ids.insert(vault_id.to_string());
                }
            }
            continuation = page.continuation;
            if continuation.is_none() {
                break;
            }
        }

        let store_ref = provider.store.as_ref();
        let max_concurrent = provider
            .store
            .rate_limit_hint()
            .max_concurrent_requests
            .max(1);
        let headers = stream::iter(vault_ids.into_iter().map(|vault_id| async move {
            load_remote_header_raw(store_ref, &vault_id).await.ok()
        }))
        .buffered(max_concurrent)
        .collect::<Vec<_>>()
        .await;

        let mut discovered = Vec::new();
        for (header, _) in headers.into_iter().flatten() {
            let needs_upgrade = header.protocol_version == SYNC_LEGACY_PROTOCOL_VERSION_V3;
            if header.protocol_version == SYNC_PROTOCOL_VERSION || needs_upgrade {
                discovered.push(DiscoveredVaultSummary {
                    vault_id: header.vault_id,
                    preset: header.preset,
                    protocol_version: header.protocol_version,
                    needs_upgrade,
                });
            }
        }
        Ok(discovered)
    }

    pub fn get_pairing_info(&self) -> Result<Option<SyncPairingInfo>, SyncApplicationError> {
        let Some(config) = self.config_store.load()? else {
            return Ok(None);
        };
        Ok(Some(pairing_info_from_config(&config)))
    }

    pub async fn update_provider_config(
        &self,
        provider_input: SyncProviderInput,
    ) -> Result<SyncPairingInfo, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        let mut config = self.config_store.load()?.ok_or_else(not_configured)?;
        let provider = self.providers.prepare(provider_input).await?;
        let capabilities = provider.store.probe().await?;
        if !capabilities.conditional_create
            || !capabilities.compare_and_swap
            || !capabilities.delete
        {
            return Err(SyncApplicationError::InvalidState(
                "Sync provider does not support required conditional object operations."
                    .to_string(),
            ));
        }
        // Verify that the target storage points to the same remote vault header before overwriting config.
        load_remote_header_raw(provider.store.as_ref(), &config.vault_id)
            .await
            .map_err(|_| {
                SyncApplicationError::Config(format!(
                    "Target storage does not contain sync vault \"{}\".",
                    config.vault_id
                ))
            })?;
        let old_provider_id = config.provider_id.clone();
        let new_provider_id = provider.descriptor.id.clone();
        let new_key = self
            .providers
            .credential_secret_key(&new_provider_id, &config.vault_id)?;
        self.secret_store
            .write_secret(&new_key, &provider.credential)
            .await?;
        if old_provider_id != new_provider_id
            && let Ok(old_key) = self
                .providers
                .credential_secret_key(&old_provider_id, &config.vault_id)
        {
            let _ = self.secret_store.delete_secret(&old_key).await;
        }
        config.provider_id = new_provider_id;
        config.provider_configuration = provider.persisted_configuration.clone();
        config.retry.consecutive_failures = 0;
        config.retry.next_retry_at_ms = None;
        config.retry.last_error = None;
        self.config_store.save(&config)?;

        let mut session_guard = self.session.lock().await;
        if let Some(active) = session_guard.as_mut() {
            active.provider = provider;
            active.opened = None;
            active.cached_manifest = None;
        } else if !self.manually_locked.load(Ordering::SeqCst) {
            drop(session_guard);
            let _ = self.restore_session(&config).await;
        }

        Ok(pairing_info_from_config(&config))
    }

    pub async fn create(
        &self,
        provider_input: SyncProviderInput,
        preset: SyncPresetV1,
        master_password: &str,
        create_recovery_key: bool,
    ) -> Result<SyncCreateResult, SyncApplicationError> {
        self.create_with_vault_id(
            provider_input,
            None,
            preset,
            master_password,
            create_recovery_key,
        )
        .await
    }

    pub async fn create_with_vault_id(
        &self,
        provider_input: SyncProviderInput,
        vault_id: Option<String>,
        preset: SyncPresetV1,
        master_password: &str,
        create_recovery_key: bool,
    ) -> Result<SyncCreateResult, SyncApplicationError> {
        self.create_with_scope(
            provider_input,
            vault_id,
            SyncScopeConfig::from_preset(preset),
            master_password,
            create_recovery_key,
        )
        .await
    }

    pub async fn create_with_scope(
        &self,
        provider_input: SyncProviderInput,
        vault_id: Option<String>,
        scope: SyncScopeConfig,
        master_password: &str,
        create_recovery_key: bool,
    ) -> Result<SyncCreateResult, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        self.ensure_unconfigured()?;
        let provider = self.providers.prepare(provider_input).await?;
        let capabilities = provider.store.probe().await?;
        if !capabilities.conditional_create
            || !capabilities.compare_and_swap
            || !capabilities.delete
        {
            return Err(SyncApplicationError::InvalidState(
                "Sync provider does not support required conditional object operations."
                    .to_string(),
            ));
        }
        let vault_id = match vault_id {
            Some(id) if !id.trim().is_empty() => id.trim().to_string(),
            _ => self.environment.next_id(),
        };
        let preset = scope.matched_preset().unwrap_or(SyncPresetV1::Full);
        log::info!("[Sync] Creating new remote vault {vault_id} with scope {scope:?}");
        let device_id = self.environment.next_id();
        let created = create_remote_vault(
            provider.store.as_ref(),
            &vault_id,
            preset,
            master_password,
            create_recovery_key,
        )
        .await?;
        self.repository_factory
            .initialize_with_scope(&vault_id, &device_id, &scope)?;
        let initial_device_name = self.environment.device_name();
        let initial_platform = self.environment.device_platform();
        self.config_store.save(&SyncApplicationConfig {
            provider_id: provider.descriptor.id.clone(),
            vault_id: vault_id.clone(),
            device_id: device_id.clone(),
            preset,
            scope: Some(scope),
            vault_protocol_version: Some(created.opened.header.protocol_version),
            provider_configuration: provider.persisted_configuration.clone(),
            retry: SyncRetryState::default(),
            device_name: Some(initial_device_name.clone()),
            device_platform: Some(initial_platform),
            last_profile_sync_at_ms: None,
            activity_logs: Vec::new(),
            join_diff_pending: false,
        })?;
        self.cache_device_name(&device_id, &initial_device_name);
        if let Err(error) = self
            .persist_session_secrets(
                provider.descriptor.id.as_str(),
                &vault_id,
                &provider.credential,
                created.opened.vault_key.as_slice(),
            )
            .await
        {
            log::warn!(
                "[Sync] Failed to persist session secrets after create for vault {vault_id}: {error}"
            );
        }
        self.manually_locked.store(false, Ordering::SeqCst);
        let vault_key = zeroize::Zeroizing::new(created.opened.vault_key.as_slice().to_vec());
        *self.session.lock().await = Some(UnlockedSession {
            provider,
            vault_key,
            opened: Some(created.opened),
            cached_manifest: None,
        });
        if let Err(error) = self
            .run_with_lifecycle_held(SyncActivityTrigger::InitialJoin)
            .await
        {
            log::warn!("[Sync] Initial sync after create failed for vault {vault_id}: {error}");
        }
        Ok(SyncCreateResult {
            vault_id,
            device_id,
            recovery_key: created.recovery_key,
            status: self.status().await?,
        })
    }

    pub async fn preview_join(
        &self,
        provider_input: SyncProviderInput,
        vault_id: &str,
        master_password: &str,
    ) -> Result<sona_core::sync::SyncJoinPreview, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        self.ensure_unconfigured()?;
        let provider = self.providers.prepare(provider_input).await?;
        let opened = open_remote_vault_with_password_or_recovery_key(
            provider.store.as_ref(),
            vault_id,
            master_password,
        )
        .await?;
        let remote_segments = load_remote_state_for_join(
            provider.store.as_ref(),
            vault_id,
            opened.vault_key.as_slice(),
        )
        .await?;
        let scope = SyncScopeConfig::from_preset(opened.header.preset);
        self.repository_factory
            .preview_with_scope(
                vault_id,
                &self.environment.next_id(),
                &scope,
                &remote_segments,
            )
            .map_err(Into::into)
    }

    pub async fn join(
        &self,
        provider_input: SyncProviderInput,
        vault_id: &str,
        master_password: &str,
    ) -> Result<SyncRunResult, SyncApplicationError> {
        self.join_with_scope(provider_input, vault_id, master_password, None)
            .await
    }

    pub async fn join_with_scope(
        &self,
        provider_input: SyncProviderInput,
        vault_id: &str,
        master_password: &str,
        requested_scope: Option<SyncScopeConfig>,
    ) -> Result<SyncRunResult, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        self.ensure_unconfigured()?;
        log::info!("[Sync] Joining remote vault {vault_id}");
        let provider = self.providers.prepare(provider_input).await?;
        let opened = open_remote_vault_with_password_or_recovery_key(
            provider.store.as_ref(),
            vault_id,
            master_password,
        )
        .await?;
        self.complete_join(provider, opened, requested_scope).await
    }

    pub async fn upgrade_remote_vault(
        &self,
        provider_input: SyncProviderInput,
        vault_id: &str,
        master_password: &str,
    ) -> Result<SyncPresetV1, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        let provider = self.providers.prepare(provider_input).await?;
        let opened =
            upgrade_remote_vault_to_v4(provider.store.as_ref(), vault_id, master_password).await?;
        let preset = opened.header.preset;
        if let Ok(Some(mut config)) = self.config_store.load()
            && config.vault_id == vault_id
        {
            config.vault_protocol_version = Some(opened.header.protocol_version);
            let _ = self.config_store.save(&config);
            if let Some(session) = self.session.lock().await.as_mut() {
                session.opened = Some(opened);
            }
        }
        Ok(preset)
    }

    pub async fn upgrade_current_vault(
        &self,
        password_or_recovery_key: &str,
    ) -> Result<SyncStatusSnapshot, SyncApplicationError> {
        self.upgrade_current_vault_with_provider_credential(Vec::new(), password_or_recovery_key)
            .await
    }

    pub async fn upgrade_current_vault_with_provider_credential(
        &self,
        provider_credential: Vec<u8>,
        password_or_recovery_key: &str,
    ) -> Result<SyncStatusSnapshot, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        let mut config = self.config_store.load()?.ok_or_else(not_configured)?;
        if !self.manually_locked.load(Ordering::SeqCst) {
            let _ = self.restore_session(&config).await;
        }
        let existing_store = if provider_credential.is_empty() {
            self.session
                .lock()
                .await
                .as_ref()
                .map(|session| Arc::clone(&session.provider.store))
        } else {
            None
        };
        let (opened, restored_provider) = if let Some(store) = existing_store {
            let opened = upgrade_remote_vault_to_v4(
                store.as_ref(),
                &config.vault_id,
                password_or_recovery_key,
            )
            .await?;
            (opened, None)
        } else {
            let resolved_credential = self
                .resolve_provider_credential(&config, provider_credential)
                .await?;
            let provider = self
                .providers
                .restore(
                    &config.provider_id,
                    config.provider_configuration.clone(),
                    resolved_credential,
                )
                .await?;
            let opened = upgrade_remote_vault_to_v4(
                provider.store.as_ref(),
                &config.vault_id,
                password_or_recovery_key,
            )
            .await?;
            (opened, Some(provider))
        };
        config.retry.last_error = None;
        config.retry.next_retry_at_ms = None;
        if let Some(provider) = restored_provider {
            self.finish_unlock(&mut config, provider, opened).await?;
        } else {
            config.vault_protocol_version = Some(opened.header.protocol_version);
            self.config_store.save(&config)?;
            if let Some(session) = self.session.lock().await.as_mut() {
                session.opened = Some(opened);
                session.cached_manifest = None;
            }
        }
        self.status().await
    }

    pub async fn create_pairing_bundle(
        &self,
        mode: PairingSecretMode,
        include_provider_secret: bool,
        master_password_for_envelope: Option<&str>,
    ) -> Result<PairingBundle, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        let mut config = self.config_store.load()?.ok_or_else(not_configured)?;
        if !self.manually_locked.load(Ordering::SeqCst) {
            let _ = self.restore_session(&config).await;
        }
        if mode == PairingSecretMode::MasterPassword {
            self.ensure_opened_remote_vault(&mut config).await?;
        }
        let session = self.session.lock().await;
        let session = session.as_ref().ok_or_else(locked)?;
        let provider_credential_b64 = if include_provider_secret {
            Some(URL_SAFE_NO_PAD.encode(&session.provider.credential))
        } else {
            None
        };
        let (secret, pin, includes_vault_key) = match mode {
            PairingSecretMode::Pin => {
                let pin = generate_pairing_pin();
                (pin.clone(), Some(pin), true)
            }
            PairingSecretMode::MasterPassword => {
                let opened = session.opened.as_ref().ok_or_else(locked)?;
                let password = master_password_for_envelope
                    .filter(|p| !p.trim().is_empty())
                    .ok_or_else(|| {
                        SyncApplicationError::Config(
                            "Master password is required to encrypt the pairing token.".to_string(),
                        )
                    })?;
                unlock_with_master_password(&opened.header, password).map_err(|_| {
                    SyncApplicationError::Config(
                        "Master password does not match this sync vault.".to_string(),
                    )
                })?;
                (password.to_string(), None, true)
            }
        };
        let payload = PairingPayloadV3 {
            provider_id: config.provider_id.clone(),
            provider_configuration: config.provider_configuration.clone(),
            provider_credential_b64,
            vault_id: config.vault_id.clone(),
            vault_key_b64: Some(URL_SAFE_NO_PAD.encode(session.vault_key.as_slice())),
        };
        let token = encode_encrypted_pairing_token(&payload, &secret)?;
        Ok(PairingBundle {
            token,
            pin,
            includes_provider_secret: include_provider_secret,
            includes_vault_key,
            vault_id: config.vault_id,
            provider_id: config.provider_id,
        })
    }

    pub async fn join_with_pairing_token(
        &self,
        token: &str,
        secret: &str,
        override_provider_credential: Option<Vec<u8>>,
        requested_scope: Option<SyncScopeConfig>,
    ) -> Result<SyncRunResult, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        self.ensure_unconfigured()?;
        let payload = decode_encrypted_pairing_token(token, secret)?;
        let provider_credential = if let Some(cred) =
            override_provider_credential.filter(|c| !c.is_empty())
        {
            cred
        } else if let Some(b64) = payload.provider_credential_b64.as_deref() {
            URL_SAFE_NO_PAD.decode(b64).map_err(|_| {
                SyncApplicationError::Config("Pairing provider credential is invalid.".to_string())
            })?
        } else {
            return Err(SyncApplicationError::Config(
                "Pairing token does not include storage credentials; enter your storage password to continue."
                    .to_string(),
            ));
        };
        let provider = self
            .providers
            .restore(
                &payload.provider_id,
                payload.provider_configuration,
                provider_credential,
            )
            .await?;
        let opened = if let Some(vault_key_b64) = payload.vault_key_b64.as_deref() {
            let vault_key = URL_SAFE_NO_PAD.decode(vault_key_b64).map_err(|_| {
                SyncApplicationError::Config("Pairing vault key is invalid.".to_string())
            })?;
            open_remote_vault_with_vault_key(provider.store.as_ref(), &payload.vault_id, &vault_key)
                .await?
        } else {
            open_remote_vault_with_password_or_recovery_key(
                provider.store.as_ref(),
                &payload.vault_id,
                secret,
            )
            .await?
        };
        self.complete_join(provider, opened, requested_scope).await
    }

    async fn complete_join(
        &self,
        provider: SyncProvider,
        opened: OpenedRemoteVault,
        requested_scope: Option<SyncScopeConfig>,
    ) -> Result<SyncRunResult, SyncApplicationError> {
        let vault_id = opened.header.vault_id.clone();
        let scope =
            requested_scope.unwrap_or_else(|| SyncScopeConfig::from_preset(opened.header.preset));
        let preset = scope.matched_preset().unwrap_or(opened.header.preset);
        let device_id = self.environment.next_id();
        self.repository_factory
            .initialize_for_join_with_scope(&vault_id, &device_id, &scope)?;
        let initial_device_name = self.environment.device_name();
        let initial_platform = self.environment.device_platform();
        let mut config = SyncApplicationConfig {
            provider_id: provider.descriptor.id.clone(),
            vault_id: vault_id.clone(),
            device_id: device_id.clone(),
            preset,
            scope: Some(scope),
            vault_protocol_version: Some(opened.header.protocol_version),
            provider_configuration: provider.persisted_configuration.clone(),
            retry: SyncRetryState::default(),
            device_name: Some(initial_device_name.clone()),
            device_platform: Some(initial_platform),
            last_profile_sync_at_ms: None,
            activity_logs: Vec::new(),
            join_diff_pending: true,
        };
        self.config_store.save(&config)?;
        self.cache_device_name(&device_id, &initial_device_name);
        if let Err(error) = self
            .persist_session_secrets(
                provider.descriptor.id.as_str(),
                &vault_id,
                &provider.credential,
                opened.vault_key.as_slice(),
            )
            .await
        {
            log::warn!(
                "[Sync] Failed to persist session secrets after join for provider {}: {error}",
                provider.descriptor.id
            );
        }
        self.manually_locked.store(false, Ordering::SeqCst);
        let store = Arc::clone(&provider.store);
        let vault_key = opened.vault_key.as_slice().to_vec();
        *self.session.lock().await = Some(UnlockedSession {
            provider,
            vault_key: zeroize::Zeroizing::new(vault_key.clone()),
            opened: Some(opened),
            cached_manifest: None,
        });

        let repository = self.repository()?.ok_or_else(local_state_missing)?;
        let started_ms = self.environment.now_ms();
        let pull_result =
            match SyncRuntime::new(repository.runtime_repository(), store.as_ref(), &vault_key)
                .run_pull_only_at(started_ms)
                .await
            {
                Ok(result) => result,
                Err(error) => {
                    return self
                        .handle_join_stage_failure(
                            &mut config,
                            repository.as_ref(),
                            started_ms,
                            error.into(),
                        )
                        .await;
                }
            };

        if let Some(cred_store) = self.credential_store.as_ref()
            && scope.credentials.any_enabled()
            && let Err(error) = reconcile_unapplied_remote_credentials(
                repository.runtime_repository(),
                cred_store.as_ref(),
                &vault_key,
                &vault_id,
                &scope.credentials,
            )
            .await
        {
            return self
                .handle_join_stage_failure(&mut config, repository.as_ref(), started_ms, error)
                .await;
        }

        if let Some(speaker_store) = self.speaker_sample_store.as_ref()
            && scope.speaker_profiles
        {
            let join_speakers =
                crate::speaker_samples::reconcile_remote_speaker_samples_after_sync(
                    repository.runtime_repository(),
                    speaker_store.as_ref(),
                    store.as_ref(),
                    &vault_key,
                    &vault_id,
                    started_ms,
                    false,
                )
                .await;
            if join_speakers.had_errors {
                log::warn!(
                    "[Sync] Some voiceprint samples failed to download during join; they will retry on the next sync."
                );
            }
        }

        if let Err(error) = repository
            .runtime_repository()
            .seed_local_diff_after_join(&scope)
        {
            return self
                .handle_join_stage_failure(
                    &mut config,
                    repository.as_ref(),
                    started_ms,
                    error.into(),
                )
                .await;
        }
        config.join_diff_pending = false;
        self.config_store.save(&config)?;

        let push_result = self
            .run_with_lifecycle_held_with_initial_pull(
                SyncActivityTrigger::InitialJoin,
                Some(pull_result.clone()),
            )
            .await?;

        Ok(SyncRunResult {
            pulled_checkpoint_count: pull_result.pulled_checkpoint_count
                + push_result.pulled_checkpoint_count,
            pulled_segment_count: pull_result.pulled_segment_count
                + push_result.pulled_segment_count,
            applied_operation_count: pull_result.applied_operation_count
                + push_result.applied_operation_count,
            conflict_count: pull_result.conflict_count + push_result.conflict_count,
            pushed_segment_count: push_result.pushed_segment_count,
            published_operation_count: push_result.published_operation_count,
            checkpoint_published: push_result.checkpoint_published,
        })
    }

    async fn handle_join_stage_failure(
        &self,
        config: &mut SyncApplicationConfig,
        repository: &dyn sona_core::sync::SyncApplicationRepository,
        started_ms: u64,
        error: SyncApplicationError,
    ) -> Result<SyncRunResult, SyncApplicationError> {
        let no_remote_cursors = repository
            .runtime_repository()
            .load_runtime_state()
            .is_ok_and(|state| state.remote_cursors.is_empty());
        if no_remote_cursors {
            let _ = self.delete_session_secrets(config).await;
            let _ = self.config_store.delete();
            let _ = repository.disconnect();
            *self.session.lock().await = None;
            return Err(error);
        }
        config.join_diff_pending = true;
        self.record_sync_failure_and_save(
            config,
            started_ms,
            SyncActivityTrigger::InitialJoin,
            error,
        )
        .await
    }

    pub async fn unlock_with_password(
        &self,
        provider_credential: Vec<u8>,
        master_password: &str,
    ) -> Result<SyncStatusSnapshot, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        let mut config = self.config_store.load()?.ok_or_else(not_configured)?;
        log::info!("[Sync] Unlocking vault {} with password", config.vault_id);
        let provider_credential = self
            .resolve_provider_credential(&config, provider_credential)
            .await?;
        let provider = self
            .providers
            .restore(
                &config.provider_id,
                config.provider_configuration.clone(),
                provider_credential,
            )
            .await?;
        let (header, etag) =
            load_remote_header_raw(provider.store.as_ref(), &config.vault_id).await?;
        if config.vault_protocol_version != Some(header.protocol_version) {
            config.vault_protocol_version = Some(header.protocol_version);
            let _ = self.config_store.save(&config);
        }
        let opened = open_remote_vault_with_password_from_raw(header, etag, master_password)?;
        self.finish_unlock(&mut config, provider, opened).await?;
        self.status().await
    }

    pub async fn unlock_with_recovery_key(
        &self,
        provider_credential: Vec<u8>,
        recovery_key: &str,
    ) -> Result<SyncStatusSnapshot, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        let mut config = self.config_store.load()?.ok_or_else(not_configured)?;
        let provider_credential = self
            .resolve_provider_credential(&config, provider_credential)
            .await?;
        let provider = self
            .providers
            .restore(
                &config.provider_id,
                config.provider_configuration.clone(),
                provider_credential,
            )
            .await?;
        let (header, etag) =
            load_remote_header_raw(provider.store.as_ref(), &config.vault_id).await?;
        if config.vault_protocol_version != Some(header.protocol_version) {
            config.vault_protocol_version = Some(header.protocol_version);
            let _ = self.config_store.save(&config);
        }
        let opened = open_remote_vault_with_recovery_key_from_raw(header, etag, recovery_key)?;
        self.finish_unlock(&mut config, provider, opened).await?;
        self.status().await
    }

    async fn resolve_provider_credential(
        &self,
        config: &SyncApplicationConfig,
        provided: Vec<u8>,
    ) -> Result<Vec<u8>, SyncApplicationError> {
        if !provided.is_empty() {
            return Ok(provided);
        }
        let provider_key = self
            .providers
            .credential_secret_key(&config.provider_id, &config.vault_id)?;
        self.secret_store
            .read_secret(&provider_key)
            .await?
            .filter(|secret| !secret.is_empty())
            .ok_or_else(|| {
                SyncApplicationError::Config(
                    "Storage provider password is required to unlock.".to_string(),
                )
            })
    }

    pub async fn lock(&self) -> Result<SyncStatusSnapshot, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        self.manually_locked.store(true, Ordering::SeqCst);
        *self.session.lock().await = None;
        self.status().await
    }

    pub async fn set_paused(
        &self,
        paused: bool,
    ) -> Result<SyncStatusSnapshot, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        if self.config_store.load()?.is_none() {
            return Err(not_configured());
        }
        self.repository()?
            .ok_or_else(local_state_missing)?
            .set_paused(paused)?;
        self.status().await
    }

    pub async fn disconnect(&self) -> Result<SyncStatusSnapshot, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        log::info!("[Sync] Disconnecting from sync vault");
        if let Some(config) = self.config_store.load()? {
            self.delete_session_secrets(&config).await?;
        }
        self.config_store.delete()?;
        if let Some(repository) = self.repository()? {
            repository.disconnect()?;
        }
        let mut session = self.session.lock().await;
        *session = None;
        if let Ok(mut cache) = self.speaker_digest_cache.lock() {
            cache.clear();
        }
        self.manually_locked.store(false, Ordering::SeqCst);
        Ok(disabled_sync_status())
    }

    pub async fn run(&self) -> Result<SyncRunResult, SyncApplicationError> {
        self.run_with_trigger(SyncActivityTrigger::Manual).await
    }

    pub async fn run_with_trigger(
        &self,
        trigger: SyncActivityTrigger,
    ) -> Result<SyncRunResult, SyncApplicationError> {
        let _lifecycle = self.lifecycle.try_lock().map_err(|_| {
            if self.syncing.load(Ordering::SeqCst) {
                SyncApplicationError::RunAlreadyInProgress
            } else {
                SyncApplicationError::LifecycleOperationInProgress
            }
        })?;
        self.run_with_lifecycle_held(trigger).await
    }

    async fn run_with_lifecycle_held(
        &self,
        trigger: SyncActivityTrigger,
    ) -> Result<SyncRunResult, SyncApplicationError> {
        self.run_with_lifecycle_held_with_initial_pull(trigger, None)
            .await
    }

    async fn run_with_lifecycle_held_with_initial_pull(
        &self,
        trigger: SyncActivityTrigger,
        initial_pull: Option<SyncRunResult>,
    ) -> Result<SyncRunResult, SyncApplicationError> {
        let mut config = self.config_store.load()?.ok_or_else(not_configured)?;
        let repository = self.repository()?.ok_or_else(local_state_missing)?;
        if repository.is_paused()? {
            log::info!(
                "[Sync] Sync is paused for vault {}, skipping run",
                config.vault_id
            );
            return Err(SyncApplicationError::InvalidState(
                "Sync is paused.".to_string(),
            ));
        }
        self.syncing
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map_err(|_| SyncApplicationError::RunAlreadyInProgress)?;
        let _guard = SyncRunGuard(&self.syncing);
        let started_ms = self.environment.now_ms();
        if !self.manually_locked.load(Ordering::SeqCst)
            && let Err(error) = self.restore_session(&config).await
        {
            return self
                .record_sync_failure_and_save(&mut config, started_ms, trigger, error)
                .await;
        }
        if !self.manually_locked.load(Ordering::SeqCst)
            && let Err(error) = self.ensure_opened_remote_vault(&mut config).await
        {
            return self
                .record_sync_failure_and_save(&mut config, started_ms, trigger, error)
                .await;
        }
        let (store, vault_key, cached_manifest, vault_protocol_version) = {
            let session = self.session.lock().await;
            let session = session.as_ref().ok_or_else(locked)?;
            (
                Arc::clone(&session.provider.store),
                session.vault_key.as_slice().to_vec(),
                session.cached_manifest.clone(),
                session
                    .opened
                    .as_ref()
                    .map(|opened| opened.header.protocol_version)
                    .or(config.vault_protocol_version),
            )
        };
        if let Some(version) = vault_protocol_version
            && config.vault_protocol_version != Some(version)
        {
            config.vault_protocol_version = Some(version);
            self.config_store.save(&config)?;
        }
        let manifest_enabled = vault_protocol_version.is_some_and(|v| v >= SYNC_PROTOCOL_VERSION);
        let effective_scope = config
            .scope
            .unwrap_or_else(|| SyncScopeConfig::from_preset(config.preset));
        let prefetched_local_head = if manifest_enabled && cached_manifest.is_some() {
            None
        } else {
            match check_remote_device_revoked(
                store.as_ref(),
                &vault_key,
                &config.vault_id,
                &config.device_id,
            )
            .await
            {
                Ok((true, _)) => {
                    *self.session.lock().await = None;
                    self.manually_locked.store(true, Ordering::SeqCst);
                    let _ = self
                        .secret_store
                        .delete_secret(&vault_key_secret_key(&config.vault_id))
                        .await;
                    return self
                        .record_sync_failure_and_save(
                            &mut config,
                            started_ms,
                            trigger,
                            SyncApplicationError::Sync(SyncError::Protocol(
                                "This sync device has been removed from the vault. Unlock with your master password or recovery key to rejoin, or disconnect."
                                    .to_string(),
                            )),
                        )
                        .await;
                }
                Err(error) => {
                    return self
                        .record_sync_failure_and_save(
                            &mut config,
                            started_ms,
                            trigger,
                            error.into(),
                        )
                        .await;
                }
                Ok((false, head_obj)) => Some(head_obj),
            }
        };
        let mut pre_applied_credentials = 0u64;
        if config.join_diff_pending {
            if let Some(cred_store) = self.credential_store.as_ref()
                && effective_scope.credentials.any_enabled()
            {
                match reconcile_unapplied_remote_credentials(
                    repository.runtime_repository(),
                    cred_store.as_ref(),
                    &vault_key,
                    &config.vault_id,
                    &effective_scope.credentials,
                )
                .await
                {
                    Ok(count) => pre_applied_credentials += count,
                    Err(error) => {
                        return self
                            .record_sync_failure_and_save(&mut config, started_ms, trigger, error)
                            .await;
                    }
                }
            }
            if let Err(error) = repository
                .runtime_repository()
                .seed_local_diff_after_join(&effective_scope)
            {
                return self
                    .record_sync_failure_and_save(&mut config, started_ms, trigger, error.into())
                    .await;
            }
            config.join_diff_pending = false;
            self.config_store.save(&config)?;
        }
        let pre_sync_local_credentials = if let Some(cred_store) = self.credential_store.as_ref()
            && effective_scope.credentials.any_enabled()
        {
            match reconcile_local_credentials_before_sync(
                repository.runtime_repository(),
                cred_store.as_ref(),
                &vault_key,
                &config.vault_id,
                &effective_scope.credentials,
                started_ms,
            )
            .await
            {
                Ok((snapshot, count)) => {
                    pre_applied_credentials += count;
                    Some(snapshot)
                }
                Err(error) => {
                    return self
                        .record_sync_failure_and_save(&mut config, started_ms, trigger, error)
                        .await;
                }
            }
        } else {
            None
        };
        let speaker_pre_sync = if let Some(speaker_store) = self.speaker_sample_store.as_ref()
            && effective_scope.speaker_profiles
        {
            Some(
                crate::speaker_samples::reconcile_local_speaker_samples_before_sync(
                    repository.runtime_repository(),
                    speaker_store.as_ref(),
                    store.as_ref(),
                    &vault_key,
                    &config.vault_id,
                    started_ms,
                    &self.speaker_digest_cache,
                )
                .await,
            )
        } else {
            None
        };
        let (mut result, next_manifest) = match run_sync_cycle_with_manifest(
            repository.runtime_repository(),
            store.as_ref(),
            &vault_key,
            &mut config.retry,
            started_ms,
            self.environment.jitter(),
            prefetched_local_head,
            cached_manifest,
            manifest_enabled,
        )
        .await
        {
            Ok((run_result, updated_manifest)) => (Ok(run_result), updated_manifest),
            Err(error) => {
                if is_device_revoked_protocol_error(&error) {
                    *self.session.lock().await = None;
                    self.manually_locked.store(true, Ordering::SeqCst);
                    let _ = self
                        .secret_store
                        .delete_secret(&vault_key_secret_key(&config.vault_id))
                        .await;
                }
                (Err(error), None)
            }
        };
        if let Some(updated_manifest) = next_manifest
            && let Some(session) = self.session.lock().await.as_mut()
        {
            session.cached_manifest = Some(updated_manifest);
        }
        let finished_ms = self.environment.now_ms();
        let duration_ms = finished_ms.saturating_sub(started_ms);
        match &mut result {
            Ok(run_result) => {
                let mut post_applied_credentials = 0u64;
                if let Some(cred_store) = self.credential_store.as_ref()
                    && effective_scope.credentials.any_enabled()
                {
                    match reconcile_remote_credentials_after_sync(
                        repository.runtime_repository(),
                        cred_store.as_ref(),
                        &vault_key,
                        &config.vault_id,
                        &effective_scope.credentials,
                        pre_sync_local_credentials.as_ref(),
                    )
                    .await
                    {
                        Ok(count) => post_applied_credentials = count,
                        Err(error) => {
                            return self
                                .record_sync_failure_and_save(
                                    &mut config,
                                    started_ms,
                                    trigger,
                                    error,
                                )
                                .await;
                        }
                    }
                }
                run_result.applied_operation_count +=
                    pre_applied_credentials + post_applied_credentials;
                let (speaker_had_errors, speaker_skipped_oversize) = if let Some(speaker_store) =
                    self.speaker_sample_store.as_ref()
                    && effective_scope.speaker_profiles
                {
                    let allow_gc = !speaker_pre_sync.is_some_and(|s| s.had_errors)
                        && repository.pending_operation_count().unwrap_or(1) == 0;
                    let post_speakers =
                        crate::speaker_samples::reconcile_remote_speaker_samples_after_sync(
                            repository.runtime_repository(),
                            speaker_store.as_ref(),
                            store.as_ref(),
                            &vault_key,
                            &config.vault_id,
                            finished_ms,
                            allow_gc,
                        )
                        .await;
                    run_result.applied_operation_count += post_speakers.downloaded_blobs;
                    let pre_errors = speaker_pre_sync.is_some_and(|s| s.had_errors);
                    let pre_skipped = speaker_pre_sync.map_or(0, |s| s.skipped_oversize);
                    (
                        pre_errors || post_speakers.had_errors,
                        pre_skipped + post_speakers.skipped_oversize,
                    )
                } else {
                    (false, 0)
                };
                if speaker_skipped_oversize > 0 {
                    log::warn!(
                        "[Sync] Skipped {speaker_skipped_oversize} oversize speaker sample(s) exceeding the 16 MB sync limit."
                    );
                }
                let should_publish_profile = config
                    .last_profile_sync_at_ms
                    .is_none_or(|prev| finished_ms.saturating_sub(prev) >= 300_000);
                if should_publish_profile {
                    let payload =
                        self.build_device_profile_payload(&config, Some(finished_ms), None);
                    if upsert_remote_device_profile(
                        store.as_ref(),
                        &vault_key,
                        &config.vault_id,
                        &payload,
                        false,
                    )
                    .await
                    .is_ok()
                    {
                        config.last_profile_sync_at_ms = Some(finished_ms);
                    }
                }
                let pulled_count = run_result.pulled_segment_count
                    + initial_pull
                        .as_ref()
                        .map_or(0, |pull| pull.pulled_segment_count);
                let applied_count = run_result.applied_operation_count
                    + initial_pull
                        .as_ref()
                        .map_or(0, |pull| pull.applied_operation_count);
                let conflict_count = run_result.conflict_count
                    + initial_pull.as_ref().map_or(0, |pull| pull.conflict_count);
                let outcome =
                    if conflict_count > 0 || speaker_had_errors || speaker_skipped_oversize > 0 {
                        SyncActivityOutcome::Partial
                    } else {
                        SyncActivityOutcome::Success
                    };
                let (error_code, error_message) = if speaker_had_errors {
                    (
                        Some("speaker_sample_sync_partial".to_string()),
                        Some(
                            "One or more voiceprint audio samples could not be synced; they will retry automatically."
                                .to_string(),
                        ),
                    )
                } else if speaker_skipped_oversize > 0 {
                    (
                        Some("speaker_sample_oversize_skipped".to_string()),
                        Some(format!(
                            "Skipped {speaker_skipped_oversize} voiceprint sample(s) exceeding the 16 MB sync limit."
                        )),
                    )
                } else {
                    (None, None)
                };
                push_activity_log(
                    &mut config.activity_logs,
                    SyncActivityEntry {
                        id: uuid::Uuid::new_v4().to_string(),
                        timestamp_ms: finished_ms,
                        trigger,
                        outcome,
                        pulled_count,
                        pushed_count: run_result.pushed_segment_count,
                        applied_count,
                        published_count: run_result.published_operation_count,
                        conflict_count,
                        duration_ms,
                        error_code,
                        error_message,
                    },
                );
            }
            Err(error) => {
                push_activity_log(
                    &mut config.activity_logs,
                    build_error_activity_entry(finished_ms, duration_ms, trigger, error),
                );
            }
        }
        self.config_store.save(&config)?;
        result.map_err(Into::into)
    }

    pub async fn list_devices(&self) -> Result<Vec<SyncDeviceRecord>, SyncApplicationError> {
        let config = self.config_store.load()?.ok_or_else(not_configured)?;
        if !self.manually_locked.load(Ordering::SeqCst) {
            let _ = self.restore_session(&config).await;
        }
        let (store, vault_key) = {
            let session = self.session.lock().await;
            let session = session.as_ref().ok_or_else(locked)?;
            (
                Arc::clone(&session.provider.store),
                session.vault_key.as_slice().to_vec(),
            )
        };
        let subkey = derive_device_registry_subkey(&vault_key, &config.vault_id)?;
        let prefix_str = format!("sona-sync/v2/{}/devices", config.vault_id);
        let prefix = SyncObjectPrefix::parse(prefix_str.clone())?;
        let mut device_ids = BTreeSet::new();
        device_ids.insert(config.device_id.clone());
        let child_list = store.list_child_prefixes(&prefix).await?;
        for child in child_list.prefixes {
            let trimmed = child.trim().trim_matches('/');
            let device_id = trimmed
                .strip_prefix(&prefix_str)
                .map(|rest| rest.trim_start_matches('/'))
                .unwrap_or(trimmed);
            if !device_id.is_empty()
                && !device_id.contains('/')
                && device_id != "."
                && device_id != ".."
            {
                device_ids.insert(device_id.to_string());
            }
        }

        let current_name = config
            .device_name
            .clone()
            .unwrap_or_else(|| self.environment.device_name());
        let current_platform = config
            .device_platform
            .unwrap_or_else(|| self.environment.device_platform());
        self.cache_device_name(&config.device_id, &current_name);

        let store_ref = store.as_ref();
        let vault_id_ref = &config.vault_id;
        let subkey_ref = &subkey;
        let max_concurrent = store_ref.rate_limit_hint().max_concurrent_requests.max(1);
        let fetched_profiles = stream::iter(device_ids.into_iter().map(|device_id| async move {
            let key = device_profile_object_key(vault_id_ref, &device_id)?;
            let remote_profile = match store_ref.get(&key).await {
                Ok(Some(obj)) => {
                    open_device_profile(subkey_ref, vault_id_ref, &device_id, &obj.bytes).ok()
                }
                _ => None,
            };
            Ok::<_, SyncApplicationError>((device_id, remote_profile))
        }))
        .buffered(max_concurrent)
        .collect::<Vec<_>>()
        .await;

        let mut records = Vec::new();
        for item in fetched_profiles {
            let (device_id, remote_profile) = item?;
            let is_current = device_id == config.device_id;

            if let Some(profile) = remote_profile {
                if !is_current && profile.revoked_at_ms.is_some() {
                    continue;
                }
                self.cache_device_name(&device_id, &profile.display_name);
                records.push(SyncDeviceRecord {
                    device_id,
                    display_name: if is_current {
                        current_name.clone()
                    } else {
                        profile.display_name
                    },
                    platform: if is_current {
                        current_platform
                    } else {
                        profile.platform
                    },
                    last_synced_at_ms: if is_current {
                        config
                            .retry
                            .last_success_at_ms
                            .or(profile.last_synced_at_ms)
                    } else {
                        profile.last_synced_at_ms
                    },
                    app_version: profile.app_version,
                    is_current_device: is_current,
                    revoked_at_ms: profile.revoked_at_ms,
                });
            } else {
                let fallback_name = if is_current {
                    current_name.clone()
                } else {
                    let short: String = device_id.chars().take(8).collect();
                    format!("Device {short}")
                };
                self.cache_device_name(&device_id, &fallback_name);
                records.push(SyncDeviceRecord {
                    device_id,
                    display_name: fallback_name,
                    platform: if is_current {
                        current_platform
                    } else {
                        SyncDevicePlatform::Unknown
                    },
                    last_synced_at_ms: if is_current {
                        config.retry.last_success_at_ms
                    } else {
                        None
                    },
                    app_version: None,
                    is_current_device: is_current,
                    revoked_at_ms: None,
                });
            }
        }

        records.sort_by(|left, right| {
            right
                .is_current_device
                .cmp(&left.is_current_device)
                .then_with(|| right.last_synced_at_ms.cmp(&left.last_synced_at_ms))
                .then_with(|| left.display_name.cmp(&right.display_name))
        });
        Ok(records)
    }

    pub async fn rename_current_device(
        &self,
        display_name: &str,
    ) -> Result<SyncDeviceRecord, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        let trimmed = display_name.trim();
        if trimmed.is_empty() {
            return Err(SyncApplicationError::Config(
                "Device name must not be empty.".to_string(),
            ));
        }
        let normalized: String = trimmed.chars().take(64).collect();
        let mut config = self.config_store.load()?.ok_or_else(not_configured)?;
        let platform = config
            .device_platform
            .unwrap_or_else(|| self.environment.device_platform());
        config.device_name = Some(normalized.clone());
        config.device_platform = Some(platform);
        self.cache_device_name(&config.device_id, &normalized);

        let now_ms = self.environment.now_ms();
        let session_handle = {
            let session = self.session.lock().await;
            session.as_ref().map(|s| {
                (
                    Arc::clone(&s.provider.store),
                    s.vault_key.as_slice().to_vec(),
                )
            })
        };
        if let Some((store, vault_key)) = session_handle {
            let payload = DeviceProfilePayloadV1 {
                device_id: config.device_id.clone(),
                display_name: normalized.clone(),
                platform,
                last_synced_at_ms: config.retry.last_success_at_ms,
                app_version: self.environment.app_version(),
                revoked_at_ms: None,
            };
            if upsert_remote_device_profile(
                store.as_ref(),
                &vault_key,
                &config.vault_id,
                &payload,
                false,
            )
            .await
            .is_ok()
            {
                config.last_profile_sync_at_ms = Some(now_ms);
            }
        }
        self.config_store.save(&config)?;

        Ok(SyncDeviceRecord {
            device_id: config.device_id,
            display_name: normalized,
            platform,
            last_synced_at_ms: config.retry.last_success_at_ms,
            app_version: self.environment.app_version(),
            is_current_device: true,
            revoked_at_ms: None,
        })
    }

    pub async fn remove_device(&self, target_device_id: &str) -> Result<(), SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        let trimmed = target_device_id.trim();
        if trimmed.is_empty() {
            return Err(SyncApplicationError::Config(
                "Target device ID must not be empty.".to_string(),
            ));
        }
        let config = self.config_store.load()?.ok_or_else(not_configured)?;
        if trimmed == config.device_id {
            return Err(SyncApplicationError::InvalidState(
                "Cannot remove the current device; use disconnect instead.".to_string(),
            ));
        }
        if !self.manually_locked.load(Ordering::SeqCst) {
            let _ = self.restore_session(&config).await;
        }
        let (store, vault_key) = {
            let session = self.session.lock().await;
            let session = session.as_ref().ok_or_else(locked)?;
            (
                Arc::clone(&session.provider.store),
                session.vault_key.as_slice().to_vec(),
            )
        };
        let subkey = derive_device_registry_subkey(&vault_key, &config.vault_id)?;
        let key = device_profile_object_key(&config.vault_id, trimmed)?;
        let existing = match store.get(&key).await {
            Ok(Some(obj)) => {
                open_device_profile(&subkey, &config.vault_id, trimmed, &obj.bytes).ok()
            }
            _ => None,
        };
        let now_ms = self.environment.now_ms();
        let payload = DeviceProfilePayloadV1 {
            device_id: trimmed.to_string(),
            display_name: existing
                .as_ref()
                .map(|p| p.display_name.clone())
                .unwrap_or_else(|| {
                    format!("Device {}", trimmed.chars().take(8).collect::<String>())
                }),
            platform: existing
                .as_ref()
                .map(|p| p.platform)
                .unwrap_or(SyncDevicePlatform::Unknown),
            last_synced_at_ms: existing.as_ref().and_then(|p| p.last_synced_at_ms),
            app_version: existing.and_then(|p| p.app_version),
            revoked_at_ms: Some(now_ms),
        };
        upsert_remote_device_profile(
            store.as_ref(),
            &vault_key,
            &config.vault_id,
            &payload,
            false,
        )
        .await?;
        update_remote_device_head_revocation(
            store.as_ref(),
            &vault_key,
            &config.vault_id,
            trimmed,
            Some(now_ms),
            now_ms,
        )
        .await?;
        update_manifest_device_revocation(
            store.as_ref(),
            &vault_key,
            &config.vault_id,
            trimmed,
            Some(now_ms),
            now_ms,
        )
        .await?;
        Ok(())
    }

    pub fn list_activity_logs(
        &self,
        limit: usize,
    ) -> Result<Vec<SyncActivityEntry>, SyncApplicationError> {
        let Some(config) = self.config_store.load()? else {
            return Ok(Vec::new());
        };
        let max_items = if limit == 0 { 50 } else { limit.min(50) };
        Ok(config.activity_logs.into_iter().take(max_items).collect())
    }

    pub async fn update_scope(
        &self,
        scope: SyncScopeConfig,
    ) -> Result<SyncStatusSnapshot, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        self.ensure_session_restored_if_unlocked().await;
        let repository = self.repository()?.ok_or_else(not_configured)?;
        repository.runtime_repository().update_scope(&scope)?;
        let mut config = self.config_store.load()?.ok_or_else(not_configured)?;
        config.scope = Some(scope);
        if let Some(matched) = scope.matched_preset() {
            config.preset = matched;
        }
        self.config_store.save(&config)?;
        if let Some(cred_store) = self.credential_store.as_ref()
            && scope.credentials.any_enabled()
        {
            let vault_key = {
                let session = self.session.lock().await;
                session
                    .as_ref()
                    .map(|session| session.vault_key.as_slice().to_vec())
            };
            if let Some(vault_key) = vault_key {
                reconcile_unapplied_remote_credentials(
                    repository.runtime_repository(),
                    cred_store.as_ref(),
                    &vault_key,
                    &config.vault_id,
                    &scope.credentials,
                )
                .await?;
            }
        }
        self.status().await
    }

    pub async fn change_master_password(
        &self,
        current_master_password: &str,
        next_master_password: &str,
    ) -> Result<(), SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        self.ensure_session_restored_if_unlocked().await;
        if let Some(mut config) = self.config_store.load()? {
            self.ensure_opened_remote_vault(&mut config).await?;
        }
        let mut session = self.session.lock().await;
        let session = session.as_mut().ok_or_else(locked)?;
        let opened = session.opened.as_mut().ok_or_else(locked)?;
        change_remote_master_password(
            session.provider.store.as_ref(),
            opened,
            current_master_password,
            next_master_password,
        )
        .await
        .map_err(Into::into)
    }

    pub async fn generate_recovery_key(&self) -> Result<String, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        self.ensure_session_restored_if_unlocked().await;
        if let Some(mut config) = self.config_store.load()? {
            self.ensure_opened_remote_vault(&mut config).await?;
        }
        let mut session = self.session.lock().await;
        let session = session.as_mut().ok_or_else(locked)?;
        let opened = session.opened.as_mut().ok_or_else(locked)?;
        regenerate_remote_recovery_key(session.provider.store.as_ref(), opened)
            .await
            .map_err(Into::into)
    }

    pub async fn change_preset(
        &self,
        preset: SyncPresetV1,
        confirm_shrink: bool,
    ) -> Result<SyncStatusSnapshot, SyncApplicationError> {
        let _lifecycle = self.lifecycle.lock().await;
        log::info!("[Sync] Changing sync preset to {preset:?}");
        self.ensure_session_restored_if_unlocked().await;
        let repository = self.repository()?.ok_or_else(not_configured)?;
        let mut initial_config = self.config_store.load()?.ok_or_else(not_configured)?;
        self.ensure_opened_remote_vault(&mut initial_config).await?;
        {
            let mut session = self.session.lock().await;
            let session = session.as_mut().ok_or_else(locked)?;
            let opened = session.opened.as_mut().ok_or_else(locked)?;
            change_sync_preset(
                repository.runtime_repository(),
                session.provider.store.as_ref(),
                opened,
                preset,
                confirm_shrink,
            )
            .await?;
        }
        let mut config = self.config_store.load()?.ok_or_else(not_configured)?;
        let next_scope = SyncScopeConfig::from_preset(preset);
        config.preset = preset;
        config.scope = Some(next_scope);
        self.config_store.save(&config)?;
        if let Some(cred_store) = self.credential_store.as_ref()
            && next_scope.credentials.any_enabled()
        {
            let vault_key = {
                let session = self.session.lock().await;
                session
                    .as_ref()
                    .map(|session| session.vault_key.as_slice().to_vec())
            };
            if let Some(vault_key) = vault_key {
                reconcile_unapplied_remote_credentials(
                    repository.runtime_repository(),
                    cred_store.as_ref(),
                    &vault_key,
                    &config.vault_id,
                    &next_scope.credentials,
                )
                .await?;
            }
        }
        self.status().await
    }

    pub fn list_conflicts(&self) -> Result<Vec<SyncConflictSummary>, SyncApplicationError> {
        self.repository()?
            .ok_or_else(not_configured)?
            .list_conflict_summaries()
            .map_err(Into::into)
    }

    pub fn get_conflict(
        &self,
        conflict_id: &str,
    ) -> Result<Option<SyncConflictDetail>, SyncApplicationError> {
        let mut detail = self
            .repository()?
            .ok_or_else(not_configured)?
            .get_conflict_detail(conflict_id)?;
        if let Some(detail) = detail.as_mut() {
            if let Ok(Some(config)) = self.config_store.load()
                && let Some(name) = config.device_name
            {
                self.cache_device_name(&config.device_id, &name);
            }
            detail.current_device_name = self.lookup_device_name(&detail.current.source_device_id);
            detail.conflicting_device_name =
                self.lookup_device_name(&detail.conflicting.source_device_id);
        }
        Ok(detail)
    }

    fn cache_device_name(&self, device_id: &str, display_name: &str) {
        if let Ok(mut cache) = self.device_names_cache.write() {
            cache.insert(device_id.to_string(), display_name.to_string());
        }
    }

    fn lookup_device_name(&self, device_id: &str) -> Option<String> {
        self.device_names_cache
            .read()
            .ok()
            .and_then(|cache| cache.get(device_id).cloned())
    }

    pub fn resolve_conflict(
        &self,
        conflict_id: &str,
        resolution: SyncConflictResolution,
    ) -> Result<(), SyncApplicationError> {
        self.repository()?
            .ok_or_else(not_configured)?
            .resolve_conflict(conflict_id, resolution, self.environment.now_ms())
            .map_err(Into::into)
    }

    pub async fn reconcile_credentials_if_unlocked(&self) -> Result<(), SyncApplicationError> {
        let Some(cred_store) = self.credential_store.as_ref() else {
            return Ok(());
        };
        let Some(config) = self.config_store.load()? else {
            return Ok(());
        };
        let scope = config
            .scope
            .unwrap_or_else(|| SyncScopeConfig::from_preset(config.preset));
        if !scope.credentials.any_enabled() {
            return Ok(());
        }
        let Some(repository) = self.repository()? else {
            return Ok(());
        };
        self.ensure_session_restored_if_unlocked().await;
        let vault_key = {
            let session = self.session.lock().await;
            session
                .as_ref()
                .map(|session| session.vault_key.as_slice().to_vec())
        };
        if let Some(vault_key) = vault_key {
            reconcile_unapplied_remote_credentials(
                repository.runtime_repository(),
                cred_store.as_ref(),
                &vault_key,
                &config.vault_id,
                &scope.credentials,
            )
            .await?;
        }
        Ok(())
    }

    fn ensure_unconfigured(&self) -> Result<(), SyncApplicationError> {
        if self.config_store.load()?.is_some() || self.repository()?.is_some() {
            Err(SyncApplicationError::InvalidState(
                "This Sona data directory is already connected to a sync vault.".to_string(),
            ))
        } else {
            Ok(())
        }
    }

    fn repository(
        &self,
    ) -> Result<Option<Arc<dyn sona_core::sync::SyncApplicationRepository>>, SyncApplicationError>
    {
        self.repository_factory.open().map_err(Into::into)
    }

    async fn has_restorable_session_secrets(&self, config: &SyncApplicationConfig) -> bool {
        let Ok(provider_key) = self
            .providers
            .credential_secret_key(&config.provider_id, &config.vault_id)
        else {
            return false;
        };
        let has_provider_credential = self
            .secret_store
            .read_secret(&provider_key)
            .await
            .ok()
            .flatten()
            .is_some_and(|secret| !secret.is_empty());
        if !has_provider_credential {
            return false;
        }
        self.secret_store
            .read_secret(&vault_key_secret_key(&config.vault_id))
            .await
            .ok()
            .flatten()
            .is_some_and(|vault_key| vault_key.len() == 32)
    }

    async fn ensure_session_restored_if_unlocked(&self) {
        if !self.manually_locked.load(Ordering::SeqCst)
            && self.session.lock().await.is_none()
            && let Ok(Some(config)) = self.config_store.load()
        {
            let _ = self.restore_session(&config).await;
        }
    }

    async fn restore_session(
        &self,
        config: &SyncApplicationConfig,
    ) -> Result<(), SyncApplicationError> {
        if self.manually_locked.load(Ordering::SeqCst) || self.session.lock().await.is_some() {
            return Ok(());
        }
        let provider_key = self
            .providers
            .credential_secret_key(&config.provider_id, &config.vault_id)?;
        let Some(credential) = self.secret_store.read_secret(&provider_key).await? else {
            return Ok(());
        };
        let Some(vault_key) = self
            .secret_store
            .read_secret(&vault_key_secret_key(&config.vault_id))
            .await?
        else {
            return Ok(());
        };
        let provider = self
            .providers
            .restore(
                &config.provider_id,
                config.provider_configuration.clone(),
                credential,
            )
            .await?;
        if !self.manually_locked.load(Ordering::SeqCst) {
            let mut session = self.session.lock().await;
            let current_config = self.config_store.load()?;
            if session.is_none() && current_config.as_ref() == Some(config) {
                *session = Some(UnlockedSession {
                    provider,
                    vault_key: zeroize::Zeroizing::new(vault_key),
                    opened: None,
                    cached_manifest: None,
                });
            }
        }
        Ok(())
    }

    async fn ensure_opened_remote_vault(
        &self,
        config: &mut SyncApplicationConfig,
    ) -> Result<(), SyncApplicationError> {
        let (store, vault_key) = {
            let session = self.session.lock().await;
            let Some(session) = session.as_ref() else {
                return Ok(());
            };
            if session.opened.is_some() {
                return Ok(());
            }
            (
                Arc::clone(&session.provider.store),
                session.vault_key.as_slice().to_vec(),
            )
        };
        if vault_key.len() != 32 {
            return Err(SyncApplicationError::Sync(SyncError::Crypto(
                "Stored sync vault key has an invalid length.".to_string(),
            )));
        }
        let (header, etag) = load_remote_header_raw(store.as_ref(), &config.vault_id).await?;
        if config.vault_protocol_version != Some(header.protocol_version) {
            config.vault_protocol_version = Some(header.protocol_version);
            let _ = self.config_store.save(config);
        }
        unlock_header_version(&header)?;
        verify_vault_header_mac(&vault_key, &header)?;
        let opened = OpenedRemoteVault {
            header,
            vault_key: zeroize::Zeroizing::new(vault_key),
            etag,
        };
        let mut session = self.session.lock().await;
        if let Some(session) = session.as_mut()
            && session.opened.is_none()
        {
            session.opened = Some(opened);
        }
        Ok(())
    }

    async fn persist_session_secrets(
        &self,
        provider_id: &str,
        vault_id: &str,
        credential: &[u8],
        vault_key: &[u8],
    ) -> Result<(), SyncApplicationError> {
        let provider_key = self
            .providers
            .credential_secret_key(provider_id, vault_id)?;
        self.secret_store
            .write_secret(&provider_key, credential)
            .await?;
        if let Err(error) = self
            .secret_store
            .write_secret(&vault_key_secret_key(vault_id), vault_key)
            .await
        {
            let _ = self.secret_store.delete_secret(&provider_key).await;
            return Err(error.into());
        }
        Ok(())
    }

    async fn finish_unlock(
        &self,
        config: &mut SyncApplicationConfig,
        provider: SyncProvider,
        opened: OpenedRemoteVault,
    ) -> Result<(), SyncApplicationError> {
        if let Err(error) = self
            .persist_session_secrets(
                &config.provider_id,
                &config.vault_id,
                &provider.credential,
                opened.vault_key.as_slice(),
            )
            .await
        {
            log::warn!(
                "[Sync] Failed to persist session secrets after unlock for vault {}: {error}",
                config.vault_id
            );
        }
        self.manually_locked.store(false, Ordering::SeqCst);
        let now_ms = self.environment.now_ms();
        let payload =
            self.build_device_profile_payload(config, config.retry.last_success_at_ms, None);
        if upsert_remote_device_profile(
            provider.store.as_ref(),
            opened.vault_key.as_slice(),
            &config.vault_id,
            &payload,
            true,
        )
        .await
        .is_ok()
        {
            update_remote_device_head_revocation(
                provider.store.as_ref(),
                opened.vault_key.as_slice(),
                &config.vault_id,
                &config.device_id,
                None,
                now_ms,
            )
            .await?;
            update_manifest_device_revocation(
                provider.store.as_ref(),
                opened.vault_key.as_slice(),
                &config.vault_id,
                &config.device_id,
                None,
                now_ms,
            )
            .await?;
            config.last_profile_sync_at_ms = Some(now_ms);
            self.config_store.save(config)?;
        }
        let vault_key = zeroize::Zeroizing::new(opened.vault_key.as_slice().to_vec());
        config.vault_protocol_version = Some(opened.header.protocol_version);
        let _ = self.config_store.save(config);
        *self.session.lock().await = Some(UnlockedSession {
            provider,
            vault_key,
            opened: Some(opened),
            cached_manifest: None,
        });
        Ok(())
    }

    fn build_device_profile_payload(
        &self,
        config: &SyncApplicationConfig,
        last_synced_at_ms: Option<u64>,
        revoked_at_ms: Option<u64>,
    ) -> DeviceProfilePayloadV1 {
        DeviceProfilePayloadV1 {
            device_id: config.device_id.clone(),
            display_name: config
                .device_name
                .clone()
                .unwrap_or_else(|| self.environment.device_name()),
            platform: config
                .device_platform
                .unwrap_or_else(|| self.environment.device_platform()),
            last_synced_at_ms,
            app_version: self.environment.app_version(),
            revoked_at_ms,
        }
    }

    async fn record_sync_failure_and_save(
        &self,
        config: &mut SyncApplicationConfig,
        started_ms: u64,
        trigger: SyncActivityTrigger,
        error: SyncApplicationError,
    ) -> Result<SyncRunResult, SyncApplicationError> {
        let finished_ms = self.environment.now_ms();
        let duration_ms = finished_ms.saturating_sub(started_ms);
        match &error {
            SyncApplicationError::Sync(sync_err) => {
                let failed: Result<SyncRunResult, SyncError> = Err(sync_err.clone());
                apply_sync_run_result(
                    &mut config.retry,
                    finished_ms,
                    self.environment.jitter(),
                    &failed,
                );
                push_activity_log(
                    &mut config.activity_logs,
                    build_error_activity_entry(finished_ms, duration_ms, trigger, sync_err),
                );
            }
            other => {
                let code = sync_application_error_code(other).to_string();
                let message = other.to_string();
                config.retry.consecutive_failures =
                    config.retry.consecutive_failures.saturating_add(1);
                config.retry.next_retry_at_ms = None;
                config.retry.last_error = Some(SyncErrorSnapshot {
                    code: code.clone(),
                    message: message.clone(),
                    retryable: false,
                });
                push_activity_log(
                    &mut config.activity_logs,
                    SyncActivityEntry {
                        id: uuid::Uuid::new_v4().to_string(),
                        timestamp_ms: finished_ms,
                        trigger,
                        outcome: SyncActivityOutcome::Error,
                        pulled_count: 0,
                        pushed_count: 0,
                        applied_count: 0,
                        published_count: 0,
                        conflict_count: 0,
                        duration_ms,
                        error_code: Some(code),
                        error_message: Some(message),
                    },
                );
            }
        }
        self.config_store.save(config)?;
        Err(error)
    }

    async fn delete_session_secrets(
        &self,
        config: &SyncApplicationConfig,
    ) -> Result<(), SyncApplicationError> {
        let provider_key = self
            .providers
            .credential_secret_key(&config.provider_id, &config.vault_id)?;
        self.secret_store.delete_secret(&provider_key).await?;
        self.secret_store
            .delete_secret(&vault_key_secret_key(&config.vault_id))
            .await?;
        Ok(())
    }
}

fn vault_key_secret_key(vault_id: &str) -> String {
    format!("vault-key:{vault_id}")
}

fn not_configured() -> SyncApplicationError {
    SyncApplicationError::InvalidState("Sync is not configured.".to_string())
}

fn local_state_missing() -> SyncApplicationError {
    SyncApplicationError::InvalidState("Local sync state is missing.".to_string())
}

fn locked() -> SyncApplicationError {
    SyncApplicationError::InvalidState("Sync vault is locked.".to_string())
}

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum SyncPresetChangeError {
    #[error(transparent)]
    Sync(#[from] SyncError),
    #[error("Local preset update failed ({local}); remote rollback also failed ({rollback}).")]
    LocalUpdateAndRollback {
        local: SyncError,
        rollback: SyncError,
    },
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncRetryState {
    pub last_success_at_ms: Option<u64>,
    pub consecutive_failures: u32,
    pub next_retry_at_ms: Option<u64>,
    pub last_error: Option<SyncErrorSnapshot>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SyncApplicationConfig {
    pub provider_id: String,
    pub vault_id: String,
    pub device_id: String,
    pub preset: SyncPresetV1,
    pub scope: Option<SyncScopeConfig>,
    pub vault_protocol_version: Option<u64>,
    pub provider_configuration: Value,
    pub retry: SyncRetryState,
    pub device_name: Option<String>,
    pub device_platform: Option<SyncDevicePlatform>,
    pub last_profile_sync_at_ms: Option<u64>,
    pub activity_logs: Vec<SyncActivityEntry>,
    pub join_diff_pending: bool,
}

pub trait SyncConfigStore: Send + Sync {
    fn load(&self) -> Result<Option<SyncApplicationConfig>, SyncApplicationError>;
    fn save(&self, config: &SyncApplicationConfig) -> Result<(), SyncApplicationError>;
    fn delete(&self) -> Result<(), SyncApplicationError>;
}

#[derive(Clone, Debug)]
pub struct JsonFileSyncConfigStore {
    path: PathBuf,
}

impl JsonFileSyncConfigStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl SyncConfigStore for JsonFileSyncConfigStore {
    fn load(&self) -> Result<Option<SyncApplicationConfig>, SyncApplicationError> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(config_error(error)),
        };
        let value: Value = serde_json::from_slice(&bytes).map_err(config_error)?;
        let object = value.as_object().ok_or_else(|| {
            SyncApplicationError::Config("Sync configuration must be a JSON object.".to_string())
        })?;
        let provider_id = required_config_string(object, "providerId")?;
        let provider_configuration = object.get(&provider_id).cloned().ok_or_else(|| {
            SyncApplicationError::Config(format!(
                "Sync configuration is missing provider settings for {provider_id}."
            ))
        })?;
        let preset: SyncPresetV1 =
            serde_json::from_value(object.get("preset").cloned().ok_or_else(|| {
                SyncApplicationError::Config("Sync configuration is missing preset.".to_string())
            })?)
            .map_err(config_error)?;
        let scope: Option<SyncScopeConfig> = object
            .get("scope")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(config_error)?;
        let vault_protocol_version = object.get("vaultProtocolVersion").and_then(Value::as_u64);
        let device_name = object
            .get("deviceName")
            .and_then(Value::as_str)
            .map(str::to_string);
        let device_platform: Option<SyncDevicePlatform> = object
            .get("devicePlatform")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(config_error)?;
        let last_profile_sync_at_ms = object.get("lastProfileSyncAtMs").and_then(Value::as_u64);
        let activity_logs: Vec<SyncActivityEntry> = object
            .get("activityLogs")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(config_error)?
            .unwrap_or_default();
        let join_diff_pending = object
            .get("joinDiffPending")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Ok(Some(SyncApplicationConfig {
            provider_id,
            vault_id: required_config_string(object, "vaultId")?,
            device_id: required_config_string(object, "deviceId")?,
            preset,
            scope,
            vault_protocol_version,
            provider_configuration,
            retry: serde_json::from_value(value).map_err(config_error)?,
            device_name,
            device_platform,
            last_profile_sync_at_ms,
            activity_logs,
            join_diff_pending,
        }))
    }

    fn save(&self, config: &SyncApplicationConfig) -> Result<(), SyncApplicationError> {
        let mut object = Map::new();
        object.insert(
            "providerId".to_string(),
            Value::String(config.provider_id.clone()),
        );
        object.insert(
            "vaultId".to_string(),
            Value::String(config.vault_id.clone()),
        );
        object.insert(
            "deviceId".to_string(),
            Value::String(config.device_id.clone()),
        );
        object.insert(
            "preset".to_string(),
            serde_json::to_value(config.preset).map_err(config_error)?,
        );
        if let Some(scope) = config.scope {
            object.insert(
                "scope".to_string(),
                serde_json::to_value(scope).map_err(config_error)?,
            );
        }
        if let Some(version) = config.vault_protocol_version {
            object.insert("vaultProtocolVersion".to_string(), Value::from(version));
        }
        if let Some(device_name) = &config.device_name {
            object.insert("deviceName".to_string(), Value::String(device_name.clone()));
        }
        if let Some(device_platform) = config.device_platform {
            object.insert(
                "devicePlatform".to_string(),
                serde_json::to_value(device_platform).map_err(config_error)?,
            );
        }
        if let Some(ts) = config.last_profile_sync_at_ms {
            object.insert("lastProfileSyncAtMs".to_string(), Value::from(ts));
        }
        if !config.activity_logs.is_empty() {
            object.insert(
                "activityLogs".to_string(),
                serde_json::to_value(&config.activity_logs).map_err(config_error)?,
            );
        }
        if config.join_diff_pending {
            object.insert("joinDiffPending".to_string(), Value::Bool(true));
        }
        object.insert(
            config.provider_id.clone(),
            config.provider_configuration.clone(),
        );
        let retry = serde_json::to_value(&config.retry).map_err(config_error)?;
        object.extend(retry.as_object().cloned().ok_or_else(|| {
            SyncApplicationError::Config("Sync retry state must be a JSON object.".to_string())
        })?);
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(config_error)?;
        }
        let bytes = serde_json::to_vec_pretty(&Value::Object(object)).map_err(config_error)?;
        let file_name = self
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("sync.json");
        let temp_path = self
            .path
            .with_file_name(format!(".{file_name}.tmp.{}", uuid::Uuid::new_v4()));
        if let Err(error) = std::fs::write(&temp_path, &bytes) {
            let _ = std::fs::remove_file(&temp_path);
            return Err(config_error(error));
        }
        if let Err(error) = std::fs::rename(&temp_path, &self.path) {
            let _ = std::fs::remove_file(&temp_path);
            return Err(config_error(error));
        }
        Ok(())
    }

    fn delete(&self) -> Result<(), SyncApplicationError> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(config_error(error)),
        }
    }
}

fn required_config_string(
    object: &Map<String, Value>,
    field: &str,
) -> Result<String, SyncApplicationError> {
    object
        .get(field)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            SyncApplicationError::Config(format!(
                "Sync configuration field {field} must be a non-empty string."
            ))
        })
}

fn config_error(error: impl ToString) -> SyncApplicationError {
    SyncApplicationError::Config(error.to_string())
}

fn pairing_info_from_config(config: &SyncApplicationConfig) -> SyncPairingInfo {
    let mut server_url = None;
    let mut remote_root = None;
    let mut username = None;
    let mut endpoint = None;
    let mut region = None;
    let mut bucket = None;
    let mut access_key_id = None;
    let mut force_path_style = None;

    if let Some(obj) = config.provider_configuration.as_object() {
        server_url = obj
            .get("serverUrl")
            .and_then(|v| v.as_str())
            .map(String::from);
        remote_root = obj
            .get("remoteRoot")
            .and_then(|v| v.as_str())
            .map(String::from);
        username = obj
            .get("username")
            .and_then(|v| v.as_str())
            .map(String::from);
        endpoint = obj
            .get("endpoint")
            .and_then(|v| v.as_str())
            .map(String::from);
        region = obj.get("region").and_then(|v| v.as_str()).map(String::from);
        bucket = obj.get("bucket").and_then(|v| v.as_str()).map(String::from);
        access_key_id = obj
            .get("accessKeyId")
            .and_then(|v| v.as_str())
            .map(String::from);
        force_path_style = obj.get("forcePathStyle").and_then(|v| v.as_bool());
    }
    SyncPairingInfo {
        provider_id: config.provider_id.clone(),
        vault_id: config.vault_id.clone(),
        server_url,
        remote_root,
        username,
        endpoint,
        region,
        bucket,
        access_key_id,
        force_path_style,
    }
}

fn push_activity_log(logs: &mut Vec<SyncActivityEntry>, entry: SyncActivityEntry) {
    logs.insert(0, entry);
    logs.truncate(50);
}

async fn upsert_remote_device_profile(
    store: &dyn SyncObjectStore,
    vault_key: &[u8],
    vault_id: &str,
    payload: &DeviceProfilePayloadV1,
    allow_unrevoke: bool,
) -> Result<(), SyncApplicationError> {
    let subkey = derive_device_registry_subkey(vault_key, vault_id)?;
    let key = device_profile_object_key(vault_id, &payload.device_id)?;
    let bytes = Bytes::from(seal_device_profile(&subkey, vault_id, payload)?);

    for _ in 0..3 {
        let existing_obj = store.get(&key).await?;
        let had_existing = existing_obj.is_some();
        let current_etag = if let Some(existing) = existing_obj {
            if !allow_unrevoke
                && payload.revoked_at_ms.is_none()
                && let Ok(remote_profile) =
                    open_device_profile(&subkey, vault_id, &payload.device_id, &existing.bytes)
                && remote_profile.revoked_at_ms.is_some()
            {
                return Err(SyncApplicationError::Sync(SyncError::Protocol(
                    "This sync device has been removed from the vault.".to_string(),
                )));
            }
            existing.metadata.etag
        } else {
            None
        };
        if had_existing && current_etag.is_none() {
            return Err(SyncApplicationError::Sync(SyncError::Protocol(
                "Remote object store did not provide an ETag for conditional device profile update."
                    .to_string(),
            )));
        }
        let outcome = match current_etag.as_deref() {
            None => store.put_if_absent(&key, bytes.clone()).await?,
            Some(etag) => {
                store
                    .compare_and_swap(&key, Some(etag), bytes.clone())
                    .await?
            }
        };
        match outcome {
            SyncPutResult::Created { .. } => return Ok(()),
            SyncPutResult::AlreadyExists { .. } | SyncPutResult::Conflict { .. } => continue,
        }
    }
    Err(SyncApplicationError::Sync(SyncError::TransientConflict(
        "Remote device profile changed concurrently; retry later.".to_string(),
    )))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncStatusContext {
    pub provider_id: String,
    pub vault_id: String,
    pub preset: SyncPresetV1,
    pub protocol_version: Option<u64>,
    pub recommended_poll_interval_ms: Option<u64>,
    pub paused: bool,
    pub unlocked: bool,
    pub syncing: bool,
    pub pending_operation_count: u64,
    pub conflict_count: u64,
}

pub fn disabled_sync_status() -> SyncStatusSnapshot {
    SyncStatusSnapshot {
        state: SyncLifecycleState::Disabled,
        provider_id: None,
        vault_id: None,
        preset: None,
        scope: None,
        protocol_version: None,
        upgrade_available: false,
        recommended_poll_interval_ms: None,
        last_success_at_ms: None,
        pending_operation_count: 0,
        conflict_count: 0,
        next_retry_at_ms: None,
        last_error: None,
    }
}

pub fn build_sync_status(context: SyncStatusContext, retry: &SyncRetryState) -> SyncStatusSnapshot {
    build_sync_status_with_scope(context, None, retry)
}

pub fn build_sync_status_with_scope(
    context: SyncStatusContext,
    scope: Option<SyncScopeConfig>,
    retry: &SyncRetryState,
) -> SyncStatusSnapshot {
    let state = if context.syncing {
        SyncLifecycleState::Syncing
    } else if context.paused {
        SyncLifecycleState::Paused
    } else if !context.unlocked {
        SyncLifecycleState::Locked
    } else if retry.last_error.is_some() {
        SyncLifecycleState::Error
    } else {
        SyncLifecycleState::Idle
    };

    let effective_scope = scope.unwrap_or_else(|| SyncScopeConfig::from_preset(context.preset));
    SyncStatusSnapshot {
        state,
        provider_id: Some(context.provider_id),
        vault_id: Some(context.vault_id),
        preset: effective_scope.matched_preset(),
        scope: Some(effective_scope),
        protocol_version: context.protocol_version,
        upgrade_available: context
            .protocol_version
            .is_some_and(|version| version == sona_core::sync::SYNC_LEGACY_PROTOCOL_VERSION_V3),
        recommended_poll_interval_ms: context.recommended_poll_interval_ms,
        last_success_at_ms: retry.last_success_at_ms,
        pending_operation_count: context.pending_operation_count,
        conflict_count: context.conflict_count,
        next_retry_at_ms: retry.next_retry_at_ms,
        last_error: retry.last_error.clone(),
    }
}

fn is_device_revoked_protocol_error(error: &SyncError) -> bool {
    matches!(
        error,
        SyncError::Protocol(message)
            if message.contains("removed from the vault")
                || message.contains("revoked from the sync vault")
    )
}

async fn reconcile_unapplied_remote_credentials(
    local: &dyn SyncLocalRepository,
    cred_store: &dyn SyncCredentialStorePort,
    vault_key: &[u8],
    vault_id: &str,
    scopes: &SyncCredentialScopes,
) -> Result<u64, SyncApplicationError> {
    let stored = local.load_credential_envelopes()?;
    if !stored
        .iter()
        .any(|entry| !entry.applied_to_domain && scopes.allows_entity_id(&entry.entity_id))
    {
        return Ok(0);
    }
    let subkey = derive_credential_subkey(vault_key, vault_id)?;
    let (readable_records, failed_entity_ids) = cred_store.list_local_credentials_lenient().await?;
    if !failed_entity_ids.is_empty() {
        log::warn!(
            "[Sync] Skipping {} unreadable local credential row(s) during remote reconciliation: {:?}",
            failed_entity_ids.len(),
            failed_entity_ids
        );
    }
    let failed_ids: BTreeSet<String> = failed_entity_ids.into_iter().collect();
    let local_by_id: BTreeMap<String, LocalCredentialRecord> = readable_records
        .into_iter()
        .map(|record| (record.entity_id.clone(), record))
        .collect();
    let mut mark_applied_ids = Vec::new();
    let mut applied_to_store_count = 0u64;
    for entry in stored {
        if entry.applied_to_domain || !scopes.allows_entity_id(&entry.entity_id) {
            continue;
        }
        if failed_ids.contains(&entry.entity_id) {
            continue;
        }
        if entry.deleted {
            if let Some(local_record) = local_by_id.get(&entry.entity_id)
                && local_record.payload.updated_at_ms > entry.updated_at_ms
            {
                mark_applied_ids.push(entry.entity_id);
                continue;
            }
            let had_local = local_by_id.contains_key(&entry.entity_id);
            cred_store.delete_local_credential(&entry.entity_id).await?;
            if had_local {
                applied_to_store_count += 1;
            }
            mark_applied_ids.push(entry.entity_id);
            continue;
        }
        let Some(envelope) = entry.envelope.as_deref() else {
            continue;
        };
        let payload = match open_credential_envelope(&subkey, &entry.entity_id, envelope) {
            Ok(payload) => payload,
            Err(err) => {
                log::error!(
                    "[Sync] Skipping unreadable remote credential envelope {}: {err}",
                    entry.entity_id
                );
                continue;
            }
        };
        let remote_ts = payload.updated_at_ms.max(entry.updated_at_ms);
        if let Some(local_record) = local_by_id.get(&entry.entity_id) {
            if local_record.payload.fields == payload.fields {
                mark_applied_ids.push(entry.entity_id);
                continue;
            }
            if local_record.payload.updated_at_ms > remote_ts {
                mark_applied_ids.push(entry.entity_id);
                continue;
            }
        }
        let applied = cred_store
            .upsert_local_credential(&LocalCredentialRecord {
                entity_id: entry.entity_id.clone(),
                payload,
            })
            .await?;
        if applied {
            applied_to_store_count += 1;
            mark_applied_ids.push(entry.entity_id);
        }
    }
    if !mark_applied_ids.is_empty() {
        local.mark_credential_envelopes_applied(&mark_applied_ids)?;
    }
    Ok(applied_to_store_count)
}

async fn reconcile_local_credentials_before_sync(
    local: &dyn SyncLocalRepository,
    cred_store: &dyn SyncCredentialStorePort,
    vault_key: &[u8],
    vault_id: &str,
    scopes: &SyncCredentialScopes,
    now_ms: u64,
) -> Result<(BTreeMap<String, LocalCredentialRecord>, u64), SyncApplicationError> {
    // Materialize any remote credential envelopes received while a scope was disabled
    // before computing local deletions or overwrites.
    let pre_applied_count =
        reconcile_unapplied_remote_credentials(local, cred_store, vault_key, vault_id, scopes)
            .await?;
    let subkey = derive_credential_subkey(vault_key, vault_id)?;
    let (readable_records, failed_entity_ids) = cred_store.list_local_credentials_lenient().await?;
    if !failed_entity_ids.is_empty() {
        log::warn!(
            "[Sync] Skipping {} unreadable local credential row(s) during sync preparation: {:?}",
            failed_entity_ids.len(),
            failed_entity_ids
        );
    }
    let failed_ids: BTreeSet<String> = failed_entity_ids.into_iter().collect();
    let local_records: BTreeMap<String, LocalCredentialRecord> = readable_records
        .into_iter()
        .filter(|record| scopes.allows_category(record.payload.category))
        .map(|record| (record.entity_id.clone(), record))
        .collect();
    let existing_envelopes: BTreeMap<String, (Option<String>, bool, bool)> = local
        .load_credential_envelopes()?
        .into_iter()
        .map(|entry| {
            (
                entry.entity_id,
                (entry.envelope, entry.deleted, entry.applied_to_domain),
            )
        })
        .collect();

    let mut upserts = Vec::new();
    for (entity_id, record) in &local_records {
        let matches_existing = match existing_envelopes.get(entity_id) {
            Some((Some(envelope), false, _)) => {
                open_credential_envelope(&subkey, entity_id, envelope)
                    .is_ok_and(|decoded| decoded.fields == record.payload.fields)
            }
            _ => false,
        };
        if !matches_existing {
            let sealed = seal_credential_envelope(&subkey, entity_id, &record.payload)?;
            let op_ts = if record.payload.updated_at_ms > 0 {
                record.payload.updated_at_ms.min(now_ms)
            } else {
                now_ms
            };
            upserts.push((entity_id.clone(), sealed, op_ts));
        }
    }
    upserts.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)));

    let mut deletes = Vec::new();
    let mut displaced_single_slot = Vec::new();
    for (entity_id, (_, deleted, applied_to_domain)) in &existing_envelopes {
        if failed_ids.contains(entity_id) {
            continue;
        }
        if *applied_to_domain
            && !*deleted
            && scopes.allows_entity_id(entity_id)
            && !local_records.contains_key(entity_id)
        {
            if let Some(category) = CredentialCategory::from_entity_id(entity_id)
                && !cred_store.supports_multiple_credentials_per_category(category)
                && local_records
                    .values()
                    .any(|record| record.payload.category == category)
            {
                displaced_single_slot.push(entity_id.clone());
                continue;
            }
            deletes.push(entity_id.clone());
        }
    }

    if !displaced_single_slot.is_empty() {
        local.mark_credential_envelopes_unapplied(&displaced_single_slot)?;
    }
    if !upserts.is_empty() || !deletes.is_empty() {
        local.record_credential_envelope_changes_with_timestamps(&upserts, &deletes, now_ms)?;
    }
    Ok((local_records, pre_applied_count))
}

async fn reconcile_remote_credentials_after_sync(
    local: &dyn SyncLocalRepository,
    cred_store: &dyn SyncCredentialStorePort,
    vault_key: &[u8],
    vault_id: &str,
    scopes: &SyncCredentialScopes,
    pre_sync_local: Option<&BTreeMap<String, LocalCredentialRecord>>,
) -> Result<u64, SyncApplicationError> {
    let subkey = derive_credential_subkey(vault_key, vault_id)?;
    let stored = local.load_credential_envelopes()?;
    let mut current_snapshot: Option<(BTreeMap<String, LocalCredentialRecord>, BTreeSet<String>)> =
        None;
    let mut applied_ids = Vec::new();
    let mut applied_to_store_count = 0u64;
    for entry in stored {
        if !scopes.allows_entity_id(&entry.entity_id) {
            continue;
        }
        if entry.deleted {
            let mut deleted_local = false;
            if pre_sync_local.is_none_or(|map| map.contains_key(&entry.entity_id)) {
                let (current_map, failed_ids) =
                    load_current_credentials_once(&mut current_snapshot, cred_store).await?;
                if failed_ids.contains(&entry.entity_id) {
                    continue;
                }
                if let Some(pre) = pre_sync_local
                    && current_map.get(&entry.entity_id).map(|r| &r.payload.fields)
                        != pre.get(&entry.entity_id).map(|r| &r.payload.fields)
                {
                    // Local credential changed while remote sync I/O was in flight; preserve it.
                    continue;
                }
                let had_local = current_map.contains_key(&entry.entity_id);
                cred_store.delete_local_credential(&entry.entity_id).await?;
                deleted_local = had_local;
            }
            if deleted_local {
                applied_to_store_count += 1;
            }
            if !entry.applied_to_domain {
                applied_ids.push(entry.entity_id);
            }
            continue;
        }
        let Some(envelope) = entry.envelope.as_deref() else {
            continue;
        };
        let payload = match open_credential_envelope(&subkey, &entry.entity_id, envelope) {
            Ok(payload) => payload,
            Err(err) => {
                log::error!(
                    "[Sync] Skipping unreadable remote credential envelope {}: {err}",
                    entry.entity_id
                );
                continue;
            }
        };
        let already_same = pre_sync_local
            .and_then(|map| map.get(&entry.entity_id))
            .is_some_and(|existing| existing.payload.fields == payload.fields);
        let applied = if already_same {
            true
        } else {
            let (current_map, failed_ids) =
                load_current_credentials_once(&mut current_snapshot, cred_store).await?;
            if failed_ids.contains(&entry.entity_id) {
                continue;
            }
            if let Some(pre) = pre_sync_local {
                let pre_fields = pre.get(&entry.entity_id).map(|r| &r.payload.fields);
                let current_fields = current_map.get(&entry.entity_id).map(|r| &r.payload.fields);
                if current_fields != pre_fields && current_fields != Some(&payload.fields) {
                    // Concurrent local edit happened during network sync; keep local edit until next sync.
                    continue;
                }
            }
            let local_already_matches = current_map
                .get(&entry.entity_id)
                .is_some_and(|existing| existing.payload.fields == payload.fields);
            let upserted = cred_store
                .upsert_local_credential(&LocalCredentialRecord {
                    entity_id: entry.entity_id.clone(),
                    payload,
                })
                .await?;
            if upserted && !local_already_matches {
                applied_to_store_count += 1;
            }
            upserted
        };
        if applied && !entry.applied_to_domain {
            applied_ids.push(entry.entity_id);
        }
    }
    if !applied_ids.is_empty() {
        local.mark_credential_envelopes_applied(&applied_ids)?;
    }
    Ok(applied_to_store_count)
}

async fn load_current_credentials_once<'a>(
    cache: &'a mut Option<(BTreeMap<String, LocalCredentialRecord>, BTreeSet<String>)>,
    cred_store: &dyn SyncCredentialStorePort,
) -> Result<&'a (BTreeMap<String, LocalCredentialRecord>, BTreeSet<String>), SyncApplicationError> {
    if cache.is_none() {
        let (records, failed) = cred_store.list_local_credentials_lenient().await?;
        let map = records
            .into_iter()
            .map(|r| (r.entity_id.clone(), r))
            .collect();
        let failed_set = failed.into_iter().collect();
        *cache = Some((map, failed_set));
    }
    Ok(cache.as_ref().expect("credential snapshot populated"))
}

fn build_error_activity_entry(
    finished_ms: u64,
    duration_ms: u64,
    trigger: SyncActivityTrigger,
    error: &SyncError,
) -> SyncActivityEntry {
    SyncActivityEntry {
        id: uuid::Uuid::new_v4().to_string(),
        timestamp_ms: finished_ms,
        trigger,
        outcome: SyncActivityOutcome::Error,
        pulled_count: 0,
        pushed_count: 0,
        applied_count: 0,
        published_count: 0,
        conflict_count: 0,
        duration_ms,
        error_code: Some(sync_error_code(error).to_string()),
        error_message: Some(error.to_string()),
    }
}

async fn check_remote_device_revoked(
    store: &dyn SyncObjectStore,
    vault_key: &[u8],
    vault_id: &str,
    device_id: &str,
) -> Result<(bool, Option<SyncObject>), SyncError> {
    let subkey = derive_device_registry_subkey(vault_key, vault_id)?;
    let profile_key = device_profile_object_key(vault_id, device_id)?;
    if let Some(object) = store.get(&profile_key).await?
        && let Ok(profile) = open_device_profile(&subkey, vault_id, device_id, &object.bytes)
        && profile.revoked_at_ms.is_some()
    {
        return Ok((true, None));
    }
    let head_key = device_head_object_key(vault_id, device_id)?;
    let head_obj = store.get(&head_key).await?;
    if let Some(object) = head_obj.as_ref()
        && let Ok(head) = open_device_head(&subkey, vault_id, device_id, &object.bytes)
        && head.revoked_at_ms.is_some()
    {
        return Ok((true, head_obj));
    }
    Ok((false, head_obj))
}

async fn update_remote_device_head_revocation(
    store: &dyn SyncObjectStore,
    vault_key: &[u8],
    vault_id: &str,
    device_id: &str,
    revoked_at_ms: Option<u64>,
    updated_at_ms: u64,
) -> Result<(), SyncApplicationError> {
    let subkey = derive_device_registry_subkey(vault_key, vault_id)?;
    let key = device_head_object_key(vault_id, device_id)?;
    for _ in 0..3 {
        let existing = store.get(&key).await?;
        let had_existing = existing.is_some();
        let (mut head, current_etag) = if let Some(obj) = existing {
            let decoded = open_device_head(&subkey, vault_id, device_id, &obj.bytes)
                .unwrap_or_else(|_| DeviceHeadV1 {
                    device_id: device_id.to_string(),
                    latest_segment_sequence: None,
                    latest_checkpoint_sequence: None,
                    updated_at_ms,
                    revoked_at_ms: None,
                    observed_sequences: BTreeMap::new(),
                });
            if revoked_at_ms.is_none() && decoded.revoked_at_ms.is_none() {
                return Ok(());
            }
            (decoded, obj.metadata.etag)
        } else {
            if revoked_at_ms.is_none() {
                return Ok(());
            }
            (
                DeviceHeadV1 {
                    device_id: device_id.to_string(),
                    latest_segment_sequence: None,
                    latest_checkpoint_sequence: None,
                    updated_at_ms,
                    revoked_at_ms: None,
                    observed_sequences: BTreeMap::new(),
                },
                None,
            )
        };
        if had_existing && current_etag.is_none() {
            return Err(SyncApplicationError::Sync(SyncError::Protocol(
                "Remote object store did not provide an ETag for conditional device head revocation update."
                    .to_string(),
            )));
        }
        head.revoked_at_ms = revoked_at_ms;
        head.updated_at_ms = updated_at_ms;
        let bytes = Bytes::from(seal_device_head(&subkey, vault_id, &head)?);
        let outcome = match current_etag.as_deref() {
            None => store.put_if_absent(&key, bytes).await?,
            Some(etag) => store.compare_and_swap(&key, Some(etag), bytes).await?,
        };
        match outcome {
            SyncPutResult::Created { .. } => return Ok(()),
            SyncPutResult::AlreadyExists { .. } | SyncPutResult::Conflict { .. } => continue,
        }
    }
    Err(SyncApplicationError::Sync(SyncError::TransientConflict(
        "Remote device head changed concurrently while updating revocation; retry later."
            .to_string(),
    )))
}

pub fn sync_application_error_code(error: &SyncApplicationError) -> &'static str {
    match error {
        SyncApplicationError::Config(_) => "config_error",
        SyncApplicationError::UnknownProvider(_) => "unknown_provider",
        SyncApplicationError::InvalidState(_) => "invalid_state",
        SyncApplicationError::RunAlreadyInProgress => "sync_run_in_progress",
        SyncApplicationError::LifecycleOperationInProgress => "sync_lifecycle_in_progress",
        SyncApplicationError::Sync(sync_err) => sync_error_code(sync_err),
        SyncApplicationError::Preset(_) => "preset_error",
    }
}

pub fn sync_error_code(error: &SyncError) -> &'static str {
    match error {
        SyncError::InvalidOperation(_) => "invalid_operation",
        SyncError::InvalidObjectKey(_) => "invalid_object_key",
        SyncError::ObjectStore(_) => "provider_error",
        SyncError::ObjectStoreAuth(_) => "provider_auth_error",
        SyncError::RateLimited { .. } => "rate_limited",
        SyncError::TransientConflict(_) => "transient_conflict",
        SyncError::LocalRepository(_) => "local_repository_error",
        SyncError::SecretStore(_) => "secret_store_error",
        SyncError::Protocol(_) => "protocol_error",
        SyncError::Crypto(_) => "crypto_error",
        SyncError::Clock(_) => "local_repository_error",
    }
}

pub fn is_retryable_sync_error(error: &SyncError) -> bool {
    matches!(
        error,
        SyncError::ObjectStore(_) | SyncError::TransientConflict(_) | SyncError::RateLimited { .. }
    )
}

pub fn apply_sync_run_result(
    retry: &mut SyncRetryState,
    now_ms: u64,
    jitter: u32,
    result: &Result<SyncRunResult, SyncError>,
) {
    match result {
        Ok(_) => {
            retry.last_success_at_ms = Some(now_ms);
            retry.consecutive_failures = 0;
            retry.next_retry_at_ms = None;
            retry.last_error = None;
        }
        Err(error) => {
            let retryable = is_retryable_sync_error(error);
            retry.consecutive_failures = retry.consecutive_failures.saturating_add(1);
            retry.next_retry_at_ms = if retryable {
                let policy_next = SyncBackoffPolicy::default().next_retry_at_ms(
                    now_ms,
                    retry.consecutive_failures,
                    jitter,
                );
                let server_next = match error {
                    SyncError::RateLimited {
                        retry_after_ms: Some(ms),
                        ..
                    } => now_ms.saturating_add(*ms),
                    _ => 0,
                };
                Some(policy_next.max(server_next))
            } else {
                None
            };
            retry.last_error = Some(SyncErrorSnapshot {
                code: sync_error_code(error).to_string(),
                message: error.to_string(),
                retryable,
            });
        }
    }
}

pub async fn run_sync_cycle(
    local: &dyn SyncLocalRepository,
    remote: &dyn SyncObjectStore,
    vault_key: &[u8],
    retry: &mut SyncRetryState,
    now_ms: u64,
    jitter: u32,
) -> Result<SyncRunResult, SyncError> {
    let (result, _) = run_sync_cycle_with_manifest(
        local, remote, vault_key, retry, now_ms, jitter, None, None, false,
    )
    .await?;
    Ok(result)
}

#[allow(clippy::too_many_arguments)]
async fn run_sync_cycle_with_manifest(
    local: &dyn SyncLocalRepository,
    remote: &dyn SyncObjectStore,
    vault_key: &[u8],
    retry: &mut SyncRetryState,
    now_ms: u64,
    jitter: u32,
    prefetched_local_head: Option<Option<SyncObject>>,
    cached_manifest: Option<CachedVaultManifest>,
    manifest_enabled: bool,
) -> Result<(SyncRunResult, Option<CachedVaultManifest>), SyncError> {
    log::info!("[Sync] Starting sync cycle (now_ms={now_ms})");
    let runtime_result = SyncRuntime::new(local, remote, vault_key)
        .run_with_manifest_at(
            now_ms,
            prefetched_local_head,
            cached_manifest,
            manifest_enabled,
        )
        .await;
    let outcome = runtime_result
        .as_ref()
        .map(|(res, _)| res.clone())
        .map_err(Clone::clone);
    match &outcome {
        Ok(res) => {
            log::info!(
                "[Sync] Sync cycle completed: pulled_segments={} pushed_segments={} applied_ops={} checkpoint_published={} conflicts={}",
                res.pulled_segment_count,
                res.pushed_segment_count,
                res.applied_operation_count,
                res.checkpoint_published,
                res.conflict_count
            );
        }
        Err(err) => {
            log::warn!("[Sync] Sync cycle failed: {err}");
        }
    }
    apply_sync_run_result(retry, now_ms, jitter, &outcome);
    runtime_result
}

pub async fn change_sync_preset(
    local: &dyn SyncLocalRepository,
    remote: &dyn SyncObjectStore,
    opened: &mut OpenedRemoteVault,
    preset: SyncPresetV1,
    confirm_shrink: bool,
) -> Result<(), SyncPresetChangeError> {
    local.validate_preset_change(preset, confirm_shrink)?;
    let previous = opened.header.preset;
    update_remote_vault_preset(remote, opened, preset).await?;

    if let Err(local_error) = local.change_preset(preset, confirm_shrink) {
        return match update_remote_vault_preset(remote, opened, previous).await {
            Ok(()) => Err(local_error.into()),
            Err(rollback_error) => Err(SyncPresetChangeError::LocalUpdateAndRollback {
                local: local_error,
                rollback: rollback_error,
            }),
        };
    }

    Ok(())
}
