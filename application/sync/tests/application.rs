use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use sona_core::ports::time::{ClockError, ClockPort};
use sona_core::sync::{
    CredentialCategory, LocalCredentialRecord, SYNC_LEGACY_PROTOCOL_VERSION_V3,
    SYNC_PROTOCOL_VERSION, StoredCredentialEnvelope, SyncConditionalGetResult,
    SyncCredentialStorePort, SyncDeleteResult, SyncError, SyncLifecycleState, SyncListPage,
    SyncLocalRepository, SyncLocalRuntimeState, SyncObject, SyncObjectKey, SyncObjectMetadata,
    SyncObjectPrefix, SyncObjectStore, SyncObjectStoreCapabilities, SyncOperation, SyncPresetV1,
    SyncPublishedCheckpoint, SyncPublishedSegment, SyncPutResult, SyncRemoteApplyResult,
    SyncRemoteSegment, SyncRepositoryFactory, SyncRunResult, SyncScopeConfig, SyncSecretStore,
    SyncedCredentialPayload,
};
use sona_sqlite::{Database, SqliteSyncRepositoryFactory as RealSqliteSyncRepositoryFactory};
use sona_sync::{
    JsonFileSyncConfigStore, OpenedRemoteVault, PairingSecretMode, SyncApplication,
    SyncApplicationConfig, SyncApplicationEnvironment, SyncApplicationError, SyncConfigStore,
    SyncPresetChangeError, SyncProvider, SyncProviderFactory, SyncProviderInput,
    SyncProviderRegistry, SyncRetryState, SyncStatusContext, apply_sync_run_result,
    build_sync_status, change_sync_preset, create_remote_vault, disabled_sync_status,
};
use tokio::sync::Notify;
const TEST_MASTER_PASSWORD: &str = "test-sync-master-password";

async fn create_standard_test_vault(store: &MemoryStore) -> OpenedRemoteVault {
    create_remote_vault(
        store,
        "vault-a",
        SyncPresetV1::Standard,
        TEST_MASTER_PASSWORD,
        false,
    )
    .await
    .unwrap()
    .opened
}

struct RepositoryClock;

impl ClockPort for RepositoryClock {
    fn now_ms(&self) -> Result<u64, ClockError> {
        Ok(1_000)
    }
}

fn sqlite_sync_repository_factory(database: Arc<Database>) -> RealSqliteSyncRepositoryFactory {
    RealSqliteSyncRepositoryFactory::new(database, Arc::new(RepositoryClock))
}

#[derive(Default)]
struct MemoryStore {
    objects: Mutex<BTreeMap<String, (Vec<u8>, String)>>,
    compare_calls: AtomicUsize,
    fail_compare_call: Mutex<Option<usize>>,
    fail_list: AtomicBool,
    fail_get: AtomicBool,
    fail_manifest_cas: AtomicBool,
    get_call_count: AtomicUsize,
}

impl MemoryStore {
    fn fail_compare_call(&self, call: usize) {
        *self.fail_compare_call.lock().unwrap() = Some(call);
    }

    fn set_fail_list(&self, fail: bool) {
        self.fail_list.store(fail, Ordering::SeqCst);
    }

    fn set_fail_get(&self, fail: bool) {
        self.fail_get.store(fail, Ordering::SeqCst);
    }

    fn set_fail_manifest_cas(&self, fail: bool) {
        self.fail_manifest_cas.store(fail, Ordering::SeqCst);
    }

    fn get_call_count(&self) -> usize {
        self.get_call_count.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl SyncObjectStore for MemoryStore {
    async fn probe(&self) -> Result<SyncObjectStoreCapabilities, SyncError> {
        Ok(SyncObjectStoreCapabilities {
            conditional_create: true,
            compare_and_swap: true,
            delete: true,
        })
    }

    async fn list(
        &self,
        prefix: &SyncObjectPrefix,
        _continuation: Option<&str>,
    ) -> Result<SyncListPage, SyncError> {
        if self.fail_list.load(Ordering::SeqCst) {
            return Err(SyncError::ObjectStore("simulated list failure".to_string()));
        }
        let objects = self.objects.lock().unwrap();
        let matched = objects
            .iter()
            .filter(|(k, _)| k.starts_with(prefix.as_str()))
            .map(|(k, (bytes, etag))| SyncObjectMetadata {
                key: SyncObjectKey::parse(k.clone()).unwrap(),
                etag: Some(etag.clone()),
                size: bytes.len() as u64,
                modified_at: None,
            })
            .collect();
        Ok(SyncListPage {
            objects: matched,
            continuation: None,
            server_time_ms: None,
        })
    }

    async fn get(&self, key: &SyncObjectKey) -> Result<Option<SyncObject>, SyncError> {
        self.get_call_count.fetch_add(1, Ordering::SeqCst);
        if self.fail_get.load(Ordering::SeqCst) {
            return Err(SyncError::ObjectStore("simulated get failure".to_string()));
        }
        Ok(self
            .objects
            .lock()
            .unwrap()
            .get(key.as_str())
            .map(|(bytes, etag)| SyncObject {
                metadata: SyncObjectMetadata {
                    key: key.clone(),
                    etag: Some(etag.clone()),
                    size: bytes.len() as u64,
                    modified_at: None,
                },
                bytes: sona_core::sync::Bytes::from(bytes.clone()),
            }))
    }

    async fn get_if_modified(
        &self,
        key: &SyncObjectKey,
        if_none_match_etag: Option<&str>,
    ) -> Result<SyncConditionalGetResult, SyncError> {
        self.get_call_count.fetch_add(1, Ordering::SeqCst);
        if self.fail_get.load(Ordering::SeqCst) {
            return Err(SyncError::ObjectStore("simulated get failure".to_string()));
        }
        let objects = self.objects.lock().unwrap();
        let Some((bytes, etag)) = objects.get(key.as_str()) else {
            return Ok(SyncConditionalGetResult::NotFound);
        };
        if if_none_match_etag == Some(etag.as_str()) {
            return Ok(SyncConditionalGetResult::NotModified);
        }
        Ok(SyncConditionalGetResult::Found(SyncObject {
            metadata: SyncObjectMetadata {
                key: key.clone(),
                etag: Some(etag.clone()),
                size: bytes.len() as u64,
                modified_at: None,
            },
            bytes: sona_core::sync::Bytes::from(bytes.clone()),
        }))
    }

    async fn put_if_absent(
        &self,
        key: &SyncObjectKey,
        bytes: sona_core::sync::Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        let mut objects = self.objects.lock().unwrap();
        if let Some((_, etag)) = objects.get(key.as_str()) {
            return Ok(SyncPutResult::AlreadyExists {
                etag: Some(etag.clone()),
            });
        }
        let etag = "etag-1".to_string();
        objects.insert(key.to_string(), (bytes.to_vec(), etag.clone()));
        Ok(SyncPutResult::Created { etag: Some(etag) })
    }

    async fn compare_and_swap(
        &self,
        key: &SyncObjectKey,
        expected_etag: Option<&str>,
        bytes: sona_core::sync::Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        let call = self.compare_calls.fetch_add(1, Ordering::SeqCst) + 1;
        if self.fail_manifest_cas.load(Ordering::SeqCst) && key.as_str().ends_with("/manifest.sync")
        {
            return Ok(SyncPutResult::Conflict {
                current_etag: Some("stale".to_string()),
            });
        }
        if self
            .fail_compare_call
            .lock()
            .unwrap()
            .is_some_and(|target| target == call)
        {
            return Err(SyncError::ObjectStore(
                "simulated compare-and-swap failure".to_string(),
            ));
        }

        let mut objects = self.objects.lock().unwrap();
        let Some((_, current_etag)) = objects.get(key.as_str()) else {
            return Ok(SyncPutResult::Conflict { current_etag: None });
        };
        if expected_etag != Some(current_etag.as_str()) {
            return Ok(SyncPutResult::Conflict {
                current_etag: Some(current_etag.clone()),
            });
        }
        let next_etag = format!("etag-{}", call + 1);
        objects.insert(key.to_string(), (bytes.to_vec(), next_etag.clone()));
        Ok(SyncPutResult::Created {
            etag: Some(next_etag),
        })
    }

    async fn delete(
        &self,
        _key: &SyncObjectKey,
        _expected_etag: Option<&str>,
    ) -> Result<SyncDeleteResult, SyncError> {
        Ok(SyncDeleteResult::NotFound)
    }
}

struct PresetRepository {
    preset: Mutex<SyncPresetV1>,
    fail_change: bool,
}

impl PresetRepository {
    fn new(fail_change: bool) -> Self {
        Self {
            preset: Mutex::new(SyncPresetV1::Standard),
            fail_change,
        }
    }
}

impl SyncLocalRepository for PresetRepository {
    fn load_runtime_state(&self) -> Result<SyncLocalRuntimeState, SyncError> {
        Ok(SyncLocalRuntimeState {
            vault_id: "vault-a".to_string(),
            device_id: "device-a".to_string(),
            preset: *self.preset.lock().unwrap(),
            scope: SyncScopeConfig::from_preset(*self.preset.lock().unwrap()),
            next_sequence: 1,
            previous_cipher_hash: None,
            remote_cursors: BTreeMap::new(),
            operations_since_checkpoint: 0,
            bytes_since_checkpoint: 0,
            checkpoint_required: false,
            last_checkpoint_sequence: None,
        })
    }

    fn load_pending_operations(
        &self,
        _preset: SyncPresetV1,
        _maximum_operations: usize,
        _maximum_bytes: usize,
    ) -> Result<Vec<SyncOperation>, SyncError> {
        Ok(Vec::new())
    }

    fn mark_segment_published(&self, _published: &SyncPublishedSegment) -> Result<(), SyncError> {
        Ok(())
    }

    fn load_checkpoint_operations(&self) -> Result<Vec<SyncOperation>, SyncError> {
        Ok(Vec::new())
    }

    fn mark_checkpoint_published(
        &self,
        _checkpoint: &SyncPublishedCheckpoint,
    ) -> Result<(), SyncError> {
        Ok(())
    }

    fn apply_remote_segment(
        &self,
        _segment: &SyncRemoteSegment,
    ) -> Result<SyncRemoteApplyResult, SyncError> {
        Ok(SyncRemoteApplyResult::default())
    }

    fn validate_preset_change(
        &self,
        _preset: SyncPresetV1,
        _confirm_shrink: bool,
    ) -> Result<(), SyncError> {
        Ok(())
    }

    fn change_preset(&self, preset: SyncPresetV1, _confirm_shrink: bool) -> Result<(), SyncError> {
        if self.fail_change {
            return Err(SyncError::LocalRepository(
                "simulated local preset failure".to_string(),
            ));
        }
        *self.preset.lock().unwrap() = preset;
        Ok(())
    }

    fn update_scope(&self, _scope: &SyncScopeConfig) -> Result<(), SyncError> {
        Ok(())
    }

    fn load_credential_envelopes(&self) -> Result<Vec<StoredCredentialEnvelope>, SyncError> {
        Ok(Vec::new())
    }

    fn record_credential_envelope_changes(
        &self,
        _upserts: &[(String, String)],
        _deletes: &[String],
        _now_ms: u64,
    ) -> Result<(), SyncError> {
        Ok(())
    }
}

fn status_context() -> SyncStatusContext {
    SyncStatusContext {
        provider_id: "webdav".to_string(),
        vault_id: "vault-a".to_string(),
        preset: SyncPresetV1::Standard,
        protocol_version: Some(SYNC_PROTOCOL_VERSION),
        recommended_poll_interval_ms: None,
        paused: false,
        unlocked: true,
        syncing: false,
        pending_operation_count: 3,
        conflict_count: 2,
    }
}

#[test]
fn disabled_status_uses_the_shared_contract() {
    let status = disabled_sync_status();

    assert_eq!(status.state, SyncLifecycleState::Disabled);
    assert_eq!(status.provider_id, None);
    assert_eq!(status.vault_id, None);
    assert_eq!(status.preset, None);
    assert_eq!(status.pending_operation_count, 0);
    assert_eq!(status.conflict_count, 0);
}

#[test]
fn status_precedence_is_syncing_paused_locked_error_idle() {
    let mut context = status_context();
    let mut retry = SyncRetryState::default();

    assert_eq!(
        build_sync_status(context.clone(), &retry).state,
        SyncLifecycleState::Idle
    );

    retry.last_error = Some(sona_core::sync::SyncErrorSnapshot {
        code: "provider_error".to_string(),
        message: "offline".to_string(),
        retryable: true,
    });
    assert_eq!(
        build_sync_status(context.clone(), &retry).state,
        SyncLifecycleState::Error
    );

    context.unlocked = false;
    assert_eq!(
        build_sync_status(context.clone(), &retry).state,
        SyncLifecycleState::Locked
    );

    context.paused = true;
    assert_eq!(
        build_sync_status(context.clone(), &retry).state,
        SyncLifecycleState::Paused
    );

    context.syncing = true;
    assert_eq!(
        build_sync_status(context, &retry).state,
        SyncLifecycleState::Syncing
    );
}

#[test]
fn failed_run_updates_backoff_and_typed_error_snapshot() {
    let mut retry = SyncRetryState::default();
    let result = Err(SyncError::ObjectStore("offline".to_string()));

    apply_sync_run_result(&mut retry, 1_000, 500_000, &result);

    assert_eq!(retry.last_success_at_ms, None);
    assert_eq!(retry.consecutive_failures, 1);
    assert_eq!(retry.next_retry_at_ms, Some(31_000));
    assert_eq!(
        retry.last_error,
        Some(sona_core::sync::SyncErrorSnapshot {
            code: "provider_error".to_string(),
            message: "Sync object store error: offline".to_string(),
            retryable: true,
        })
    );
}

#[test]
fn successful_run_clears_retry_state() {
    let mut retry = SyncRetryState {
        last_success_at_ms: Some(100),
        consecutive_failures: 4,
        next_retry_at_ms: Some(900),
        last_error: Some(sona_core::sync::SyncErrorSnapshot {
            code: "provider_error".to_string(),
            message: "offline".to_string(),
            retryable: true,
        }),
    };
    let result = Ok(SyncRunResult::default());

    apply_sync_run_result(&mut retry, 2_000, 500_000, &result);

    assert_eq!(
        retry,
        SyncRetryState {
            last_success_at_ms: Some(2_000),
            consecutive_failures: 0,
            next_retry_at_ms: None,
            last_error: None,
        }
    );
}

#[tokio::test]
async fn preset_change_updates_remote_and_local_state() {
    let store = MemoryStore::default();
    let mut opened = create_standard_test_vault(&store).await;
    let repository = PresetRepository::new(false);

    change_sync_preset(&repository, &store, &mut opened, SyncPresetV1::Full, true)
        .await
        .unwrap();

    assert_eq!(opened.header.preset, SyncPresetV1::Full);
    assert_eq!(*repository.preset.lock().unwrap(), SyncPresetV1::Full);
}

#[tokio::test]
async fn preset_change_rolls_remote_state_back_after_local_failure() {
    let store = MemoryStore::default();
    let mut opened = create_standard_test_vault(&store).await;
    let repository = PresetRepository::new(true);

    let error = change_sync_preset(&repository, &store, &mut opened, SyncPresetV1::Full, true)
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        SyncPresetChangeError::Sync(SyncError::LocalRepository(_))
    ));
    assert_eq!(opened.header.preset, SyncPresetV1::Standard);
}

#[tokio::test]
async fn preset_change_reports_local_and_remote_rollback_failures() {
    let store = MemoryStore::default();
    store.fail_compare_call(2);
    let mut opened = create_standard_test_vault(&store).await;
    let repository = PresetRepository::new(true);

    let error = change_sync_preset(&repository, &store, &mut opened, SyncPresetV1::Full, true)
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        SyncPresetChangeError::LocalUpdateAndRollback { .. }
    ));
    assert!(error.to_string().contains("Local preset update failed"));
    assert!(error.to_string().contains("remote rollback also failed"));
    assert_eq!(opened.header.preset, SyncPresetV1::Full);
}

#[test]
fn json_config_store_reads_legacy_paused_but_does_not_write_it() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("sync.json");
    std::fs::write(
        &path,
        r#"{
  "providerId": "webdav",
  "vaultId": "vault-a",
  "deviceId": "device-a",
  "preset": "standard",
  "webdav": {
    "serverUrl": "https://dav.example.com",
    "remoteRoot": "sona",
    "username": "alice"
  },
  "paused": true,
  "consecutiveFailures": 2,
  "nextRetryAtMs": 3000
}"#,
    )
    .unwrap();
    let store = JsonFileSyncConfigStore::new(path.clone());

    let config = store.load().unwrap().unwrap();

    assert_eq!(config.provider_id, "webdav");
    assert_eq!(config.retry.consecutive_failures, 2);
    assert_eq!(
        config.provider_configuration,
        serde_json::json!({
            "serverUrl": "https://dav.example.com",
            "remoteRoot": "sona",
            "username": "alice"
        })
    );

    store.save(&config).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert!(saved.get("paused").is_none());
    assert_eq!(saved["consecutiveFailures"], 2);
    assert_eq!(saved["webdav"]["username"], "alice");
}

struct TestProviderFactory {
    store: Arc<dyn SyncObjectStore>,
}

impl Default for TestProviderFactory {
    fn default() -> Self {
        Self {
            store: Arc::new(MemoryStore::default()),
        }
    }
}

#[async_trait]
impl SyncProviderFactory for TestProviderFactory {
    fn provider_id(&self) -> &str {
        "test"
    }

    fn credential_secret_key(&self, vault_id: &str) -> String {
        format!("test-password:{vault_id}")
    }

    async fn prepare(&self, configuration: serde_json::Value) -> Result<SyncProvider, SyncError> {
        Ok(SyncProvider {
            descriptor: sona_core::sync::SyncProviderDescriptor {
                id: "test".to_string(),
                display_name: "Test".to_string(),
            },
            store: self.store.clone(),
            persisted_configuration: {
                let mut persisted = serde_json::Map::new();
                if let Some(obj) = configuration.as_object() {
                    for (k, v) in obj {
                        if k != "password" {
                            persisted.insert(k.clone(), v.clone());
                        }
                    }
                }
                serde_json::Value::Object(persisted)
            },
            credential: configuration["password"]
                .as_str()
                .unwrap()
                .as_bytes()
                .to_vec(),
        })
    }

    async fn restore(
        &self,
        persisted_configuration: serde_json::Value,
        credential: Vec<u8>,
    ) -> Result<SyncProvider, SyncError> {
        Ok(SyncProvider {
            descriptor: sona_core::sync::SyncProviderDescriptor {
                id: "test".to_string(),
                display_name: "Test".to_string(),
            },
            store: self.store.clone(),
            persisted_configuration,
            credential,
        })
    }
}

#[test]
fn provider_input_uses_the_provider_neutral_host_wire_shape() {
    let value = serde_json::json!({
        "providerId": "test",
        "configuration": {
            "account": "alice"
        }
    });

    let input: SyncProviderInput = serde_json::from_value(value.clone()).unwrap();

    assert_eq!(input.provider_id, "test");
    assert_eq!(
        input.configuration,
        serde_json::json!({ "account": "alice" })
    );
    assert_eq!(serde_json::to_value(input).unwrap(), value);
}

#[tokio::test]
async fn provider_registry_separates_persisted_settings_from_credentials() {
    let registry = SyncProviderRegistry::new([Arc::new(TestProviderFactory::default()) as Arc<_>]);

    let descriptor = registry
        .test_provider(SyncProviderInput {
            provider_id: "test".to_string(),
            configuration: serde_json::json!({
                "account": "alice",
                "password": "secret"
            }),
        })
        .await
        .unwrap();
    assert_eq!(descriptor.id, "test");

    let provider = registry
        .prepare(SyncProviderInput {
            provider_id: "test".to_string(),
            configuration: serde_json::json!({
                "account": "alice",
                "password": "secret"
            }),
        })
        .await
        .unwrap();

    assert_eq!(
        provider.persisted_configuration,
        serde_json::json!({ "account": "alice" })
    );
    assert_eq!(provider.credential, b"secret");
    assert_eq!(
        registry.credential_secret_key("test", "vault-a").unwrap(),
        "test-password:vault-a"
    );

    let restored = registry
        .restore(
            "test",
            provider.persisted_configuration.clone(),
            provider.credential.clone(),
        )
        .await
        .unwrap();
    assert_eq!(restored.credential, b"secret");

    assert!(matches!(
        registry
            .prepare(SyncProviderInput {
                provider_id: "missing".to_string(),
                configuration: serde_json::Value::Null,
            })
            .await,
        Err(SyncApplicationError::UnknownProvider(provider)) if provider == "missing"
    ));
}

#[derive(Default)]
struct MemoryConfigStore(Mutex<Option<SyncApplicationConfig>>);

impl SyncConfigStore for MemoryConfigStore {
    fn load(&self) -> Result<Option<SyncApplicationConfig>, SyncApplicationError> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn save(&self, config: &SyncApplicationConfig) -> Result<(), SyncApplicationError> {
        *self.0.lock().unwrap() = Some(config.clone());
        Ok(())
    }

    fn delete(&self) -> Result<(), SyncApplicationError> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

#[derive(Default)]
struct MemorySecretStore(Mutex<BTreeMap<String, Vec<u8>>>);

#[async_trait]
impl SyncSecretStore for MemorySecretStore {
    async fn read_secret(&self, key: &str) -> Result<Option<Vec<u8>>, SyncError> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }

    async fn write_secret(&self, key: &str, value: &[u8]) -> Result<(), SyncError> {
        self.0
            .lock()
            .unwrap()
            .insert(key.to_string(), value.to_vec());
        Ok(())
    }

    async fn delete_secret(&self, key: &str) -> Result<(), SyncError> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }
}

struct FixedEnvironment {
    ids: Mutex<VecDeque<String>>,
}

impl FixedEnvironment {
    fn new(ids: impl IntoIterator<Item = &'static str>) -> Self {
        Self {
            ids: Mutex::new(ids.into_iter().map(str::to_string).collect()),
        }
    }
}

impl SyncApplicationEnvironment for FixedEnvironment {
    fn now_ms(&self) -> u64 {
        1_000
    }

    fn next_id(&self) -> String {
        self.ids.lock().unwrap().pop_front().unwrap()
    }

    fn jitter(&self) -> u32 {
        500_000
    }
}

#[tokio::test]
async fn application_manual_lock_suppresses_restore_until_restart() {
    let config = Arc::new(MemoryConfigStore::default());
    let secrets = Arc::new(MemorySecretStore::default());
    let factory = Arc::new(sqlite_sync_repository_factory(Arc::new(
        Database::open_in_memory().unwrap(),
    )));
    let store = Arc::new(MemoryStore::default());
    store.set_fail_list(true);
    let providers = SyncProviderRegistry::new([Arc::new(TestProviderFactory {
        store: store.clone(),
    }) as Arc<dyn SyncProviderFactory>]);
    let application = SyncApplication::new(
        config.clone(),
        factory.clone(),
        providers.clone(),
        secrets.clone(),
        Arc::new(FixedEnvironment::new(["vault-a", "device-a"])),
    );

    let created = application
        .create(
            SyncProviderInput {
                provider_id: "test".to_string(),
                configuration: serde_json::json!({
                    "account": "alice",
                    "password": "provider-secret"
                }),
            },
            SyncPresetV1::Standard,
            TEST_MASTER_PASSWORD,
            true,
        )
        .await
        .unwrap();
    assert_eq!(created.vault_id, "vault-a");
    assert_eq!(created.device_id, "device-a");
    assert_eq!(
        created.status.state,
        SyncLifecycleState::Error,
        "create keeps the connection when the initial sync fails"
    );
    assert_eq!(
        secrets.read_secret("test-password:vault-a").await.unwrap(),
        Some(b"provider-secret".to_vec())
    );
    assert!(
        secrets
            .read_secret("vault-key:vault-a")
            .await
            .unwrap()
            .is_some()
    );

    assert_eq!(
        application.lock().await.unwrap().state,
        SyncLifecycleState::Locked
    );
    assert_eq!(
        application.status().await.unwrap().state,
        SyncLifecycleState::Locked
    );

    let restarted = SyncApplication::new(
        config,
        factory,
        providers,
        secrets,
        Arc::new(FixedEnvironment::new([])),
    );
    assert_eq!(
        restarted.status().await.unwrap().state,
        SyncLifecycleState::Error
    );
}

#[tokio::test]
async fn application_owns_join_unlock_pause_and_disconnect_lifecycle() {
    let store = Arc::new(MemoryStore::default());
    let provider_factory = Arc::new(TestProviderFactory {
        store: store.clone(),
    });
    let providers =
        SyncProviderRegistry::new([provider_factory.clone() as Arc<dyn SyncProviderFactory>]);
    let source = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        providers.clone(),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["vault-shared", "device-source"])),
    );
    source
        .create(
            SyncProviderInput {
                provider_id: "test".to_string(),
                configuration: serde_json::json!({
                    "account": "alice",
                    "password": "provider-secret"
                }),
            },
            SyncPresetV1::Standard,
            "old-password",
            false,
        )
        .await
        .unwrap();

    let config = Arc::new(MemoryConfigStore::default());
    let secrets = Arc::new(MemorySecretStore::default());
    let repository_factory = Arc::new(sqlite_sync_repository_factory(Arc::new(
        Database::open_in_memory().unwrap(),
    )));
    let joining = SyncApplication::new(
        config.clone(),
        repository_factory.clone(),
        providers,
        secrets.clone(),
        Arc::new(FixedEnvironment::new(["preview-device", "device-joining"])),
    );
    let provider_input = || SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "account": "alice",
            "password": "provider-secret"
        }),
    };

    let preview = joining
        .preview_join(provider_input(), "vault-shared", "old-password")
        .await
        .unwrap();
    assert_eq!(preview.remote_operation_count, 0);

    joining
        .join(provider_input(), "vault-shared", "old-password")
        .await
        .unwrap();

    store.set_fail_get(true);
    let run_error = joining.run().await.unwrap_err();
    store.set_fail_get(false);
    assert!(matches!(run_error, SyncApplicationError::Sync(_)));
    assert_eq!(
        joining.status().await.unwrap().state,
        SyncLifecycleState::Error
    );

    assert_eq!(
        joining.set_paused(true).await.unwrap().state,
        SyncLifecycleState::Paused
    );
    assert_eq!(
        joining.set_paused(false).await.unwrap().state,
        SyncLifecycleState::Error
    );
    assert_eq!(
        joining.lock().await.unwrap().state,
        SyncLifecycleState::Locked
    );
    assert_eq!(
        joining
            .unlock_with_password(b"provider-secret".to_vec(), "old-password")
            .await
            .unwrap()
            .state,
        SyncLifecycleState::Error
    );

    joining
        .change_master_password("old-password", "new-password")
        .await
        .unwrap();
    let recovery_key = joining.generate_recovery_key().await.unwrap();
    joining.lock().await.unwrap();
    assert!(
        joining
            .unlock_with_password(b"provider-secret".to_vec(), "old-password")
            .await
            .is_err()
    );
    assert_eq!(
        joining
            .unlock_with_recovery_key(b"provider-secret".to_vec(), &recovery_key)
            .await
            .unwrap()
            .state,
        SyncLifecycleState::Error
    );

    assert_eq!(
        joining.disconnect().await.unwrap().state,
        SyncLifecycleState::Disabled
    );
    assert!(config.load().unwrap().is_none());
    assert!(repository_factory.open().unwrap().is_none());
    assert!(secrets.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn application_changes_preset_and_delegates_conflicts() {
    let application = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([
            Arc::new(TestProviderFactory::default()) as Arc<dyn SyncProviderFactory>
        ]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["vault-a", "device-a"])),
    );
    application
        .create(
            SyncProviderInput {
                provider_id: "test".to_string(),
                configuration: serde_json::json!({
                    "account": "alice",
                    "password": "provider-secret"
                }),
            },
            SyncPresetV1::Standard,
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    let status = application
        .change_preset(SyncPresetV1::Full, true)
        .await
        .unwrap();
    assert_eq!(status.preset, Some(SyncPresetV1::Full));
    assert!(application.list_conflicts().unwrap().is_empty());
    assert!(application.get_conflict("missing").unwrap().is_none());
    assert!(
        application
            .resolve_conflict(
                "missing",
                sona_core::sync::SyncConflictResolution::KeepCurrent,
            )
            .is_err()
    );
}

struct FailingSecretStore;

#[async_trait]
impl SyncSecretStore for FailingSecretStore {
    async fn read_secret(&self, _key: &str) -> Result<Option<Vec<u8>>, SyncError> {
        Ok(None)
    }

    async fn write_secret(&self, _key: &str, _value: &[u8]) -> Result<(), SyncError> {
        Err(SyncError::SecretStore("write failed".to_string()))
    }

    async fn delete_secret(&self, _key: &str) -> Result<(), SyncError> {
        Err(SyncError::SecretStore("delete failed".to_string()))
    }
}

#[tokio::test]
async fn secret_write_is_best_effort_but_delete_failure_stops_disconnect() {
    let config = Arc::new(MemoryConfigStore::default());
    let repository_factory = Arc::new(sqlite_sync_repository_factory(Arc::new(
        Database::open_in_memory().unwrap(),
    )));
    let application = SyncApplication::new(
        config.clone(),
        repository_factory.clone(),
        SyncProviderRegistry::new([
            Arc::new(TestProviderFactory::default()) as Arc<dyn SyncProviderFactory>
        ]),
        Arc::new(FailingSecretStore),
        Arc::new(FixedEnvironment::new(["vault-a", "device-a"])),
    );

    application
        .create(
            SyncProviderInput {
                provider_id: "test".to_string(),
                configuration: serde_json::json!({
                    "account": "alice",
                    "password": "provider-secret"
                }),
            },
            SyncPresetV1::Standard,
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    assert!(matches!(
        application.disconnect().await,
        Err(SyncApplicationError::Sync(SyncError::SecretStore(_)))
    ));
    assert!(config.load().unwrap().is_some());
    assert!(repository_factory.open().unwrap().is_some());
}

struct FailingSaveConfigStore;

impl SyncConfigStore for FailingSaveConfigStore {
    fn load(&self) -> Result<Option<SyncApplicationConfig>, SyncApplicationError> {
        Ok(None)
    }

    fn save(&self, _config: &SyncApplicationConfig) -> Result<(), SyncApplicationError> {
        Err(SyncApplicationError::Config("save failed".to_string()))
    }

    fn delete(&self) -> Result<(), SyncApplicationError> {
        Ok(())
    }
}

#[tokio::test]
async fn config_failure_does_not_roll_back_remote_or_local_vault_creation() {
    let repository_factory = Arc::new(sqlite_sync_repository_factory(Arc::new(
        Database::open_in_memory().unwrap(),
    )));
    let application = SyncApplication::new(
        Arc::new(FailingSaveConfigStore),
        repository_factory.clone(),
        SyncProviderRegistry::new([
            Arc::new(TestProviderFactory::default()) as Arc<dyn SyncProviderFactory>
        ]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["vault-a", "device-a"])),
    );

    assert!(matches!(
        application
            .create(
                SyncProviderInput {
                    provider_id: "test".to_string(),
                    configuration: serde_json::json!({
                        "account": "alice",
                        "password": "provider-secret"
                    }),
                },
                SyncPresetV1::Standard,
                TEST_MASTER_PASSWORD,
                false,
            )
            .await,
        Err(SyncApplicationError::Config(message)) if message == "save failed"
    ));
    assert!(repository_factory.open().unwrap().is_some());
}

#[derive(Default)]
struct BlockingStore {
    inner: MemoryStore,
    block_next_list: AtomicBool,
    entered: Notify,
    release: Notify,
}

#[async_trait]
impl SyncObjectStore for BlockingStore {
    async fn probe(&self) -> Result<SyncObjectStoreCapabilities, SyncError> {
        self.inner.probe().await
    }

    async fn list(
        &self,
        prefix: &SyncObjectPrefix,
        continuation: Option<&str>,
    ) -> Result<SyncListPage, SyncError> {
        if self.block_next_list.swap(false, Ordering::SeqCst) {
            self.entered.notify_one();
            self.release.notified().await;
        }
        self.inner.list(prefix, continuation).await
    }

    async fn get(&self, key: &SyncObjectKey) -> Result<Option<SyncObject>, SyncError> {
        self.inner.get(key).await
    }

    async fn get_if_modified(
        &self,
        key: &SyncObjectKey,
        if_none_match_etag: Option<&str>,
    ) -> Result<SyncConditionalGetResult, SyncError> {
        if self.block_next_list.swap(false, Ordering::SeqCst) {
            self.entered.notify_one();
            self.release.notified().await;
        }
        self.inner.get_if_modified(key, if_none_match_etag).await
    }

    async fn put_if_absent(
        &self,
        key: &SyncObjectKey,
        bytes: sona_core::sync::Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        self.inner.put_if_absent(key, bytes).await
    }

    async fn compare_and_swap(
        &self,
        key: &SyncObjectKey,
        expected_etag: Option<&str>,
        bytes: sona_core::sync::Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        self.inner.compare_and_swap(key, expected_etag, bytes).await
    }

    async fn delete(
        &self,
        key: &SyncObjectKey,
        expected_etag: Option<&str>,
    ) -> Result<SyncDeleteResult, SyncError> {
        self.inner.delete(key, expected_etag).await
    }
}

#[tokio::test]
async fn concurrent_run_reports_syncing_and_rejects_the_second_run() {
    let store = Arc::new(BlockingStore::default());
    let application = Arc::new(SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["vault-a", "device-a"])),
    ));
    application
        .create(
            SyncProviderInput {
                provider_id: "test".to_string(),
                configuration: serde_json::json!({
                    "account": "alice",
                    "password": "provider-secret"
                }),
            },
            SyncPresetV1::Standard,
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();
    store.block_next_list.store(true, Ordering::SeqCst);

    let running_application = application.clone();
    let running = tokio::spawn(async move { running_application.run().await });
    store.entered.notified().await;

    assert_eq!(
        application.status().await.unwrap().state,
        SyncLifecycleState::Syncing
    );
    assert!(matches!(
        application.run().await,
        Err(ref error @ SyncApplicationError::RunAlreadyInProgress)
            if error.to_string() == "A sync run is already in progress."
    ));

    store.release.notify_one();
    let _ = running.await.unwrap();
}

#[tokio::test]
async fn disconnect_waits_for_an_active_run_and_cannot_be_undone_by_retry_persistence() {
    let store = Arc::new(BlockingStore::default());
    let config = Arc::new(MemoryConfigStore::default());
    let application = Arc::new(SyncApplication::new(
        config.clone(),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["vault-a", "device-a"])),
    ));
    application
        .create(
            SyncProviderInput {
                provider_id: "test".to_string(),
                configuration: serde_json::json!({
                    "account": "alice",
                    "password": "provider-secret"
                }),
            },
            SyncPresetV1::Standard,
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();
    store.block_next_list.store(true, Ordering::SeqCst);

    let running_application = application.clone();
    let running = tokio::spawn(async move { running_application.run().await });
    store.entered.notified().await;

    let disconnecting_application = application.clone();
    let disconnecting = tokio::spawn(async move { disconnecting_application.disconnect().await });
    tokio::task::yield_now().await;
    tokio::task::yield_now().await;
    assert!(
        !disconnecting.is_finished(),
        "disconnect must wait for the active run to finish"
    );

    store.release.notify_one();
    let _ = running.await.unwrap();
    assert_eq!(
        disconnecting.await.unwrap().unwrap().state,
        SyncLifecycleState::Disabled
    );
    assert!(config.load().unwrap().is_none());
    assert_eq!(
        application.status().await.unwrap().state,
        SyncLifecycleState::Disabled
    );
}

#[tokio::test]
async fn discover_vaults_and_pairing_info_support_smart_setup() {
    let repository_factory = Arc::new(sqlite_sync_repository_factory(Arc::new(
        Database::open_in_memory().unwrap(),
    )));
    let config = Arc::new(MemoryConfigStore::default());
    let secrets = Arc::new(MemorySecretStore::default());
    let store = Arc::new(MemoryStore::default());
    let provider_factory = Arc::new(TestProviderFactory {
        store: store.clone(),
    });
    let application = SyncApplication::new(
        config.clone(),
        repository_factory,
        SyncProviderRegistry::new([provider_factory as Arc<dyn SyncProviderFactory>]),
        secrets,
        Arc::new(FixedEnvironment::new(["custom-device-1", "device-2"])),
    );

    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "secret-password",
        }),
    };

    // 1. Initially no vaults exist
    let discovered = application
        .discover_vaults(provider_input.clone())
        .await
        .unwrap();
    assert!(discovered.is_empty());

    // 2. Create vault with custom/default vault ID
    let created = application
        .create_with_vault_id(
            provider_input.clone(),
            Some("default".to_string()),
            SyncPresetV1::Standard,
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();
    assert_eq!(created.vault_id, "default");

    // 3. Pairing info is retrievable
    let pairing_info = application.get_pairing_info().unwrap().unwrap();
    assert_eq!(pairing_info.vault_id, "default");
    assert_eq!(
        pairing_info.server_url.as_deref(),
        Some("https://dav.example.com/")
    );
    assert_eq!(pairing_info.remote_root.as_deref(), Some("Sona"));
    assert_eq!(pairing_info.username.as_deref(), Some("alice"));

    // 4. Now discover_vaults finds "default"
    let discovered = application.discover_vaults(provider_input).await.unwrap();
    assert_eq!(discovered.len(), 1);
    assert_eq!(discovered[0].vault_id, "default");
    assert_eq!(discovered[0].preset, SyncPresetV1::Standard);
}

#[tokio::test]
async fn pairing_info_extracts_s3_provider_fields() {
    let repository_factory = Arc::new(sqlite_sync_repository_factory(Arc::new(
        Database::open_in_memory().unwrap(),
    )));
    let config = Arc::new(MemoryConfigStore::default());
    let secrets = Arc::new(MemorySecretStore::default());
    let store = Arc::new(MemoryStore::default());
    let provider_factory = Arc::new(TestProviderFactory {
        store: store.clone(),
    });
    let application = SyncApplication::new(
        config.clone(),
        repository_factory,
        SyncProviderRegistry::new([provider_factory as Arc<dyn SyncProviderFactory>]),
        secrets,
        Arc::new(FixedEnvironment::new(["custom-device-1", "device-2"])),
    );

    let s3_provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "endpoint": "https://r2.example.com",
            "region": "auto",
            "bucket": "my-bucket",
            "remoteRoot": "sona",
            "accessKeyId": "AKIA123",
            "secretAccessKey": "secret",
            "forcePathStyle": true,
            "password": "dummy",
        }),
    };

    let master_password = (0..16).map(|_| 'a').collect::<String>();
    application
        .create_with_vault_id(
            s3_provider_input,
            Some("s3-vault-1".to_string()),
            SyncPresetV1::Standard,
            &master_password,
            false,
        )
        .await
        .unwrap();

    let pairing_info = application.get_pairing_info().unwrap().unwrap();
    assert_eq!(pairing_info.provider_id, "test");
    assert_eq!(pairing_info.vault_id, "s3-vault-1");
    assert_eq!(
        pairing_info.endpoint.as_deref(),
        Some("https://r2.example.com")
    );
    assert_eq!(pairing_info.region.as_deref(), Some("auto"));
    assert_eq!(pairing_info.bucket.as_deref(), Some("my-bucket"));
    assert_eq!(pairing_info.remote_root.as_deref(), Some("sona"));
    assert_eq!(pairing_info.access_key_id.as_deref(), Some("AKIA123"));
    assert_eq!(pairing_info.force_path_style, Some(true));
}

#[derive(Default)]
struct MemoryCredentialPort {
    records: Mutex<BTreeMap<String, LocalCredentialRecord>>,
    ignore_categories: Mutex<BTreeSet<CredentialCategory>>,
    single_slot_categories: Mutex<BTreeSet<CredentialCategory>>,
    failed_ids: Mutex<Vec<String>>,
    fail_list: Mutex<bool>,
    fail_upsert: Mutex<bool>,
}

#[async_trait]
impl SyncCredentialStorePort for MemoryCredentialPort {
    fn supports_multiple_credentials_per_category(&self, category: CredentialCategory) -> bool {
        !self
            .single_slot_categories
            .lock()
            .unwrap()
            .contains(&category)
    }

    async fn list_local_credentials(&self) -> Result<Vec<LocalCredentialRecord>, SyncError> {
        if *self.fail_list.lock().unwrap() {
            return Err(SyncError::LocalRepository(
                "simulated credential read failure".to_string(),
            ));
        }
        Ok(self.records.lock().unwrap().values().cloned().collect())
    }

    async fn list_local_credentials_lenient(
        &self,
    ) -> Result<(Vec<LocalCredentialRecord>, Vec<String>), SyncError> {
        let records = self.list_local_credentials().await?;
        let failed = self.failed_ids.lock().unwrap().clone();
        Ok((records, failed))
    }

    async fn upsert_local_credential(
        &self,
        record: &LocalCredentialRecord,
    ) -> Result<bool, SyncError> {
        if *self.fail_upsert.lock().unwrap() {
            return Err(SyncError::LocalRepository(
                "simulated credential write failure".to_string(),
            ));
        }
        if self
            .ignore_categories
            .lock()
            .unwrap()
            .contains(&record.payload.category)
        {
            return Ok(false);
        }
        self.records
            .lock()
            .unwrap()
            .insert(record.entity_id.clone(), record.clone());
        Ok(true)
    }

    async fn delete_local_credential(&self, entity_id: &str) -> Result<(), SyncError> {
        self.records.lock().unwrap().remove(entity_id);
        Ok(())
    }
}

#[tokio::test]
async fn encrypted_pairing_and_single_password_unlock_syncs_credentials_across_devices() {
    let store = Arc::new(MemoryStore::default());
    let provider_factory_a = Arc::new(TestProviderFactory {
        store: store.clone(),
    });
    let cred_a = Arc::new(MemoryCredentialPort::default());
    cred_a.records.lock().unwrap().insert(
        "llm_provider::openai".to_string(),
        LocalCredentialRecord {
            entity_id: "llm_provider::openai".to_string(),
            payload: SyncedCredentialPayload {
                category: CredentialCategory::LlmProvider,
                target_id: "openai".to_string(),
                fields: BTreeMap::from([("apiKey".to_string(), "sk-live-secret".to_string())]),
                updated_at_ms: 1_000,
            },
        },
    );

    let app_a = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([provider_factory_a as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["device-a"])),
    )
    .with_credential_store(cred_a.clone());

    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "provider-secret-password",
        }),
    };
    app_a
        .create_with_scope(
            provider_input,
            Some("vault-cred".to_string()),
            SyncScopeConfig::from_preset(SyncPresetV1::Standard),
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    app_a.lock().await.unwrap();
    assert!(app_a.has_saved_provider_credential().await.unwrap());
    let unlocked = app_a
        .unlock_with_password(Vec::new(), TEST_MASTER_PASSWORD)
        .await
        .unwrap();
    assert_eq!(unlocked.state, SyncLifecycleState::Idle);

    let bundle = app_a
        .create_pairing_bundle(PairingSecretMode::Pin, true, None)
        .await
        .unwrap();
    let pin = bundle.pin.expect("pin must be generated");

    let provider_factory_b = Arc::new(TestProviderFactory {
        store: store.clone(),
    });
    let cred_b = Arc::new(MemoryCredentialPort::default());
    let app_b = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([provider_factory_b as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["device-b"])),
    )
    .with_credential_store(cred_b.clone());

    app_b
        .join_with_pairing_token(&bundle.token, &pin, None, None)
        .await
        .unwrap();

    let synced_cred = cred_b
        .records
        .lock()
        .unwrap()
        .get("llm_provider::openai")
        .cloned()
        .expect("LLM credential should be decrypted and stored on device B");
    assert_eq!(
        synced_cred.payload.fields.get("apiKey").map(String::as_str),
        Some("sk-live-secret")
    );
    assert_eq!(SYNC_PROTOCOL_VERSION, 4);
    assert_eq!(SYNC_LEGACY_PROTOCOL_VERSION_V3, 3);
}

#[tokio::test]
async fn update_provider_config_preserves_device_id_and_rejects_missing_vault() {
    let config = Arc::new(MemoryConfigStore::default());
    let secrets = Arc::new(MemorySecretStore::default());
    let factory = Arc::new(sqlite_sync_repository_factory(Arc::new(
        Database::open_in_memory().unwrap(),
    )));
    let store = Arc::new(MemoryStore::default());
    let empty_store = Arc::new(MemoryStore::default());
    let providers = SyncProviderRegistry::new([Arc::new(TestProviderFactory {
        store: store.clone(),
    }) as Arc<dyn SyncProviderFactory>]);
    let application = SyncApplication::new(
        config.clone(),
        factory,
        providers,
        secrets.clone(),
        Arc::new(FixedEnvironment::new(["device-preserve-1"])),
    );

    let created = application
        .create_with_scope(
            SyncProviderInput {
                provider_id: "test".to_string(),
                configuration: serde_json::json!({
                    "serverUrl": "https://dav.example.com/",
                    "remoteRoot": "Sona",
                    "username": "alice",
                    "password": "old-password",
                }),
            },
            Some("vault-upd".to_string()),
            SyncScopeConfig::from_preset(SyncPresetV1::Standard),
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();
    assert_eq!(created.device_id, "device-preserve-1");

    let updated = application
        .update_provider_config(SyncProviderInput {
            provider_id: "test".to_string(),
            configuration: serde_json::json!({
                "serverUrl": "https://dav2.example.com/",
                "remoteRoot": "Sona",
                "username": "alice",
                "password": "new-password",
            }),
        })
        .await
        .unwrap();
    assert_eq!(
        updated.server_url.as_deref(),
        Some("https://dav2.example.com/")
    );
    assert_eq!(
        config.load().unwrap().unwrap().device_id,
        "device-preserve-1"
    );

    // Reject provider pointing to an empty storage without this vault.
    let empty_app = SyncApplication::new(
        config,
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([
            Arc::new(TestProviderFactory { store: empty_store }) as Arc<dyn SyncProviderFactory>
        ]),
        secrets,
        Arc::new(FixedEnvironment::new(["unused"])),
    );
    let err = empty_app
        .update_provider_config(SyncProviderInput {
            provider_id: "test".to_string(),
            configuration: serde_json::json!({
                "serverUrl": "https://empty.example.com/",
                "remoteRoot": "Sona",
                "username": "alice",
                "password": "new-password",
            }),
        })
        .await
        .unwrap_err();
    assert!(err.to_string().contains("vault-upd"));
}

#[tokio::test]
async fn device_registry_and_activity_logs_round_trip_across_devices() {
    let store = Arc::new(MemoryStore::default());
    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "secret",
        }),
    };

    let app_a = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-a"])),
    );
    app_a
        .create_with_scope(
            provider_input.clone(),
            Some("vault-dev".to_string()),
            SyncScopeConfig::from_preset(SyncPresetV1::Standard),
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();
    app_a.rename_current_device("Work Laptop").await.unwrap();

    let app_b = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-b"])),
    );
    app_b
        .join_with_scope(provider_input, "vault-dev", TEST_MASTER_PASSWORD, None)
        .await
        .unwrap();
    app_b.rename_current_device("Pixel Phone").await.unwrap();

    let devices_on_a = app_a.list_devices().await.unwrap();
    assert_eq!(devices_on_a.len(), 2);
    assert!(
        devices_on_a.iter().any(|d| d.device_id == "dev-a"
            && d.display_name == "Work Laptop"
            && d.is_current_device)
    );
    assert!(devices_on_a.iter().any(|d| d.device_id == "dev-b"
        && d.display_name == "Pixel Phone"
        && !d.is_current_device));

    let logs = app_b.list_activity_logs(10).unwrap();
    assert!(!logs.is_empty());

    // Cannot remove current device, can remove peer device.
    assert!(app_a.remove_device("dev-a").await.is_err());
    app_a.remove_device("dev-b").await.unwrap();
    let after_remove = app_a.list_devices().await.unwrap();
    assert_eq!(after_remove.len(), 1);
    assert_eq!(after_remove[0].device_id, "dev-a");
}

#[tokio::test]
async fn enabling_credentials_scope_later_preserves_remote_credentials_and_allows_subsequent_local_delete()
 {
    let store = Arc::new(MemoryStore::default());
    let cred_a = Arc::new(MemoryCredentialPort::default());
    cred_a.records.lock().unwrap().insert(
        "llm_provider::openai".to_string(),
        LocalCredentialRecord {
            entity_id: "llm_provider::openai".to_string(),
            payload: SyncedCredentialPayload {
                category: CredentialCategory::LlmProvider,
                target_id: "openai".to_string(),
                fields: BTreeMap::from([("apiKey".to_string(), "sk-remote-keep".to_string())]),
                updated_at_ms: 1_000,
            },
        },
    );

    let app_a = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-a"])),
    )
    .with_credential_store(cred_a.clone());

    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "secret",
        }),
    };
    app_a
        .create_with_scope(
            provider_input.clone(),
            Some("vault-later".to_string()),
            SyncScopeConfig::from_preset(SyncPresetV1::Standard),
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();
    app_a
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Manual)
        .await
        .unwrap();

    // Device B joins with custom scope (all credentials disabled -> preset snapshot is None).
    let cred_b = Arc::new(MemoryCredentialPort::default());
    let app_b = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-b"])),
    )
    .with_credential_store(cred_b.clone());

    let mut no_secrets_scope = SyncScopeConfig::from_preset(SyncPresetV1::Standard);
    no_secrets_scope.credentials = sona_core::sync::SyncCredentialScopes::none();
    let _joined = app_b
        .join_with_scope(
            provider_input,
            "vault-later",
            TEST_MASTER_PASSWORD,
            Some(no_secrets_scope),
        )
        .await
        .unwrap();
    assert_eq!(app_b.status().await.unwrap().preset, None);

    // Pull while credentials scope is disabled: credential is stored unapplied in SQLite, not in cred_b.
    app_b
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Manual)
        .await
        .unwrap();
    assert!(cred_b.records.lock().unwrap().is_empty());

    // Lock Device B, enable credentials while locked, unlock, then sync: must materialize instead of deleting!
    app_b.lock().await.unwrap();
    let mut enabled_scope = no_secrets_scope;
    enabled_scope.credentials.llm_providers = true;
    let updated_status = app_b.update_scope(enabled_scope).await.unwrap();
    assert_eq!(updated_status.preset, None);
    app_b
        .unlock_with_password(Vec::new(), TEST_MASTER_PASSWORD)
        .await
        .unwrap();
    app_b
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Manual)
        .await
        .unwrap();

    assert_eq!(
        cred_b
            .records
            .lock()
            .unwrap()
            .get("llm_provider::openai")
            .and_then(|r| r.payload.fields.get("apiKey"))
            .map(String::as_str),
        Some("sk-remote-keep")
    );
    app_a
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Manual)
        .await
        .unwrap();
    assert!(
        cred_a
            .records
            .lock()
            .unwrap()
            .contains_key("llm_provider::openai"),
        "enabling credential sync on B must NOT delete A's remote credential"
    );

    // Subsequent genuine local deletion on B must still propagate tombstone to A.
    cred_b
        .records
        .lock()
        .unwrap()
        .remove("llm_provider::openai");
    app_b
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Manual)
        .await
        .unwrap();
    app_a
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Manual)
        .await
        .unwrap();
    assert!(
        !cred_a
            .records
            .lock()
            .unwrap()
            .contains_key("llm_provider::openai"),
        "explicit local deletion after sync must still delete remotely"
    );
}

#[tokio::test]
async fn ignored_remote_credential_is_never_marked_applied_or_deleted_by_peer() {
    let store = Arc::new(MemoryStore::default());
    let cred_a = Arc::new(MemoryCredentialPort::default());
    cred_a.records.lock().unwrap().insert(
        "media_server::0".to_string(),
        LocalCredentialRecord {
            entity_id: "media_server::0".to_string(),
            payload: SyncedCredentialPayload {
                category: CredentialCategory::MediaServer,
                target_id: "0".to_string(),
                fields: BTreeMap::from([("apiKey".to_string(), "emby-secret".to_string())]),
                updated_at_ms: 1_000,
            },
        },
    );

    let app_a = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-a"])),
    )
    .with_credential_store(cred_a.clone());

    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "provider-secret-password",
        }),
    };

    app_a
        .create_with_scope(
            provider_input.clone(),
            Some("vault-ignored-cred".to_string()),
            SyncScopeConfig::from_preset(SyncPresetV1::Full),
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();
    app_a
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Manual)
        .await
        .unwrap();

    // Device B mimics Android/Desktop-without-target-object returning Ok(false) for `MediaServer`.
    let cred_b = Arc::new(MemoryCredentialPort::default());
    cred_b
        .ignore_categories
        .lock()
        .unwrap()
        .insert(CredentialCategory::MediaServer);

    let app_b = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-b"])),
    )
    .with_credential_store(cred_b.clone());

    app_b
        .join_with_scope(
            provider_input,
            "vault-ignored-cred",
            TEST_MASTER_PASSWORD,
            Some(SyncScopeConfig::from_preset(SyncPresetV1::Full)),
        )
        .await
        .unwrap();

    // Sync multiple times on B; B must never emit a DeleteEntity tombstone for `media_server::0`.
    app_b
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Manual)
        .await
        .unwrap();
    app_b
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Manual)
        .await
        .unwrap();
    app_a
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Manual)
        .await
        .unwrap();

    assert_eq!(
        cred_a
            .records
            .lock()
            .unwrap()
            .get("media_server::0")
            .and_then(|r| r.payload.fields.get("apiKey"))
            .map(String::as_str),
        Some("emby-secret")
    );
}

#[tokio::test]
async fn credential_reconciliation_failures_persist_retry_and_activity_logs() {
    let store = Arc::new(MemoryStore::default());
    let cred_a = Arc::new(MemoryCredentialPort::default());
    let app_a = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-a"])),
    )
    .with_credential_store(cred_a.clone());

    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "provider-secret-password",
        }),
    };
    app_a
        .create_with_scope(
            provider_input,
            Some("vault-reconcile-err".to_string()),
            SyncScopeConfig::from_preset(SyncPresetV1::Standard),
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    *cred_a.fail_list.lock().unwrap() = true;
    let err = app_a
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Manual)
        .await
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("simulated credential read failure")
    );

    let status = app_a.status().await.unwrap();
    let error = status.last_error.as_ref().unwrap();
    assert!(!error.retryable);
    assert_eq!(status.next_retry_at_ms, None);
    let logs = app_a.list_activity_logs(10).unwrap();
    assert_eq!(logs[0].outcome, sona_core::sync::SyncActivityOutcome::Error);
    assert_eq!(
        logs[0].error_code.as_deref(),
        Some("local_repository_error")
    );
}

#[tokio::test]
async fn removed_device_locks_on_sync_without_unrevoking_and_rejoins_on_unlock() {
    let store = Arc::new(MemoryStore::default());
    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "provider-secret-password",
        }),
    };

    let app_a = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-a"])),
    );
    app_a
        .create_with_scope(
            provider_input.clone(),
            Some("vault-revoke".to_string()),
            SyncScopeConfig::from_preset(SyncPresetV1::Standard),
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    let app_b = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-b"])),
    );
    app_b
        .join_with_scope(provider_input, "vault-revoke", TEST_MASTER_PASSWORD, None)
        .await
        .unwrap();
    app_b
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Manual)
        .await
        .unwrap();

    // Remove dev-b from dev-a; verify dev-b detects revocation, locks itself, and remains excluded.
    app_a.remove_device("dev-b").await.unwrap();
    let revoke_err = app_b
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Manual)
        .await
        .unwrap_err();
    assert!(revoke_err.to_string().contains("removed from the vault"));
    assert_eq!(
        app_b.status().await.unwrap().state,
        sona_core::sync::SyncLifecycleState::Locked
    );
    let devices_after_sync = app_a.list_devices().await.unwrap();
    assert_eq!(devices_after_sync.len(), 1);
    assert_eq!(devices_after_sync[0].device_id, "dev-a");

    // Re-unlocking dev-b with master password restores access and clears revoked status.
    app_b
        .unlock_with_password(Vec::new(), TEST_MASTER_PASSWORD)
        .await
        .unwrap();
    app_b
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Manual)
        .await
        .unwrap();
    let devices_after_rejoin = app_a.list_devices().await.unwrap();
    assert_eq!(devices_after_rejoin.len(), 2);
}

#[tokio::test]
async fn master_password_pairing_verifies_vault_password_and_preserves_whitespace() {
    let store = Arc::new(MemoryStore::default());
    let entropy = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let password_with_space = format!(" {entropy} ");
    let wrong_password = format!("other-{entropy}");
    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "provider-secret-password",
        }),
    };

    let app_a = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-a"])),
    );
    app_a
        .create_with_scope(
            provider_input,
            Some("vault-pairing-pw".to_string()),
            SyncScopeConfig::from_preset(SyncPresetV1::Standard),
            &password_with_space,
            false,
        )
        .await
        .unwrap();

    // Wrong password must fail upfront during bundle generation.
    let wrong_pw = app_a
        .create_pairing_bundle(
            PairingSecretMode::MasterPassword,
            true,
            Some(&wrong_password),
        )
        .await
        .unwrap_err();
    assert!(wrong_pw.to_string().contains("does not match"));

    let bundle = app_a
        .create_pairing_bundle(
            PairingSecretMode::MasterPassword,
            true,
            Some(&password_with_space),
        )
        .await
        .unwrap();

    let app_b = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-b"])),
    );
    app_b
        .join_with_pairing_token(&bundle.token, &password_with_space, None, None)
        .await
        .unwrap();
    assert_eq!(
        app_b.status().await.unwrap().vault_id.as_deref(),
        Some("vault-pairing-pw")
    );
}

#[tokio::test]
async fn status_does_not_hit_network_or_report_locked_when_offline() {
    let store = Arc::new(MemoryStore::default());
    let config = Arc::new(MemoryConfigStore::default());
    let secrets = Arc::new(MemorySecretStore::default());
    let factory = Arc::new(sqlite_sync_repository_factory(Arc::new(
        Database::open_in_memory().unwrap(),
    )));
    let providers = SyncProviderRegistry::new([Arc::new(TestProviderFactory {
        store: store.clone(),
    }) as Arc<dyn SyncProviderFactory>]);

    let app = SyncApplication::new(
        config.clone(),
        factory.clone(),
        providers.clone(),
        secrets.clone(),
        Arc::new(FixedEnvironment::new(["vault-offline", "dev-a"])),
    );
    app.create(
        SyncProviderInput {
            provider_id: "test".to_string(),
            configuration: serde_json::json!({
                "account": "alice",
                "password": "provider-secret"
            }),
        },
        SyncPresetV1::Standard,
        TEST_MASTER_PASSWORD,
        false,
    )
    .await
    .unwrap();

    // Simulate restart while offline (`get` fails).
    store.set_fail_get(true);
    let gets_before = store.get_call_count();
    let restarted = SyncApplication::new(
        config,
        factory,
        providers,
        secrets,
        Arc::new(FixedEnvironment::new([])),
    );
    let status = restarted.status().await.unwrap();
    assert_eq!(status.state, SyncLifecycleState::Idle);
    assert_eq!(
        store.get_call_count(),
        gets_before,
        "status() must not issue remote GET requests"
    );

    // Running sync while offline records a retryable Error instead of reporting Locked.
    let err = restarted
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Auto)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        SyncApplicationError::Sync(SyncError::ObjectStore(_))
    ));
    let error_status = restarted.status().await.unwrap();
    assert_eq!(error_status.state, SyncLifecycleState::Error);
    assert!(error_status.last_error.unwrap().retryable);
}

#[tokio::test]
async fn single_slot_credential_switch_does_not_delete_displaced_provider_from_vault() {
    let store = Arc::new(MemoryStore::default());
    let cred_desktop = Arc::new(MemoryCredentialPort::default());
    cred_desktop.records.lock().unwrap().insert(
        "llm_provider::openai".to_string(),
        LocalCredentialRecord {
            entity_id: "llm_provider::openai".to_string(),
            payload: SyncedCredentialPayload {
                category: CredentialCategory::LlmProvider,
                target_id: "openai".to_string(),
                fields: BTreeMap::from([("apiKey".to_string(), "sk-openai".to_string())]),
                updated_at_ms: 1_000,
            },
        },
    );
    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "account": "alice",
            "password": "provider-secret"
        }),
    };

    let desktop = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["vault-creds", "dev-desktop"])),
    )
    .with_credential_store(cred_desktop.clone());

    desktop
        .create(
            provider_input.clone(),
            SyncPresetV1::Standard,
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    // Android joins and materializes openai into its single LLM slot.
    let cred_android = Arc::new(MemoryCredentialPort::default());
    cred_android
        .single_slot_categories
        .lock()
        .unwrap()
        .insert(CredentialCategory::LlmProvider);
    let android = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-android"])),
    )
    .with_credential_store(cred_android.clone());
    android
        .join(provider_input, "vault-creds", TEST_MASTER_PASSWORD)
        .await
        .unwrap();
    assert!(
        cred_android
            .records
            .lock()
            .unwrap()
            .contains_key("llm_provider::openai")
    );

    // User switches Android's single LLM slot from openai to anthropic.
    {
        let mut recs = cred_android.records.lock().unwrap();
        recs.remove("llm_provider::openai");
        recs.insert(
            "llm_provider::anthropic".to_string(),
            LocalCredentialRecord {
                entity_id: "llm_provider::anthropic".to_string(),
                payload: SyncedCredentialPayload {
                    category: CredentialCategory::LlmProvider,
                    target_id: "anthropic".to_string(),
                    fields: BTreeMap::from([("apiKey".to_string(), "sk-ant".to_string())]),
                    updated_at_ms: 2_000,
                },
            },
        );
    }
    android.run().await.unwrap();
    desktop.run().await.unwrap();

    let desktop_recs = cred_desktop.records.lock().unwrap();
    assert!(
        desktop_recs.contains_key("llm_provider::openai"),
        "desktop must retain openai when Android switches its single active LLM provider"
    );
    assert!(desktop_recs.contains_key("llm_provider::anthropic"));
}

#[tokio::test]
async fn pull_first_join_prefers_remote_defaults_and_preserves_distinct_local_items() {
    let store = Arc::new(MemoryStore::default());
    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "provider-secret-password",
        }),
    };

    let db_a = Arc::new(Database::open_in_memory().unwrap());
    let app_a = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::clone(&db_a))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-a"])),
    );
    app_a
        .create_with_scope(
            provider_input.clone(),
            Some("vault-pull-first".to_string()),
            SyncScopeConfig::from_preset(SyncPresetV1::Standard),
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    // Seed remote portable setting and local device setting on dev-a, then push.
    sona_sqlite::SqliteAppConfigAdapter::new(Arc::clone(&db_a), Arc::new(RepositoryClock))
        .save_config(&serde_json::json!({ "language": "en-US", "polishKeywords": "remote-term" }))
        .unwrap();
    app_a
        .run_with_trigger(sona_core::sync::SyncActivityTrigger::Manual)
        .await
        .unwrap();

    // Device B has pre-existing local setting 'language' = 'zh-CN' (and nothing else) before joining.
    let db_b = Arc::new(Database::open_in_memory().unwrap());
    let config_b =
        sona_sqlite::SqliteAppConfigAdapter::new(Arc::clone(&db_b), Arc::new(RepositoryClock));
    config_b
        .save_config(&serde_json::json!({ "language": "zh-CN" }))
        .unwrap();

    let app_b = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::clone(&db_b))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-b"])),
    );
    app_b
        .join(provider_input, "vault-pull-first", TEST_MASTER_PASSWORD)
        .await
        .unwrap();

    // Pull-first join pulled dev-a's portable state without clobbering dev-b's device-local language.
    let conflicts = app_b.list_conflicts().unwrap();
    assert_eq!(
        conflicts.len(),
        0,
        "Pull-first join must not generate spurious setting conflicts on fresh join"
    );
    let payload_b = config_b.load_app_config_payload().unwrap().unwrap();
    assert_eq!(
        payload_b.get("language").cloned(),
        Some(serde_json::json!("zh-CN"))
    );
    assert_eq!(
        payload_b.get("polishKeywords").cloned(),
        Some(serde_json::json!("remote-term"))
    );
}

struct SpyObjectStore {
    inner: Arc<MemoryStore>,
    list_calls: AtomicUsize,
    child_prefix_calls: AtomicUsize,
    force_cas_conflict: AtomicBool,
}

impl SpyObjectStore {
    fn new(inner: Arc<MemoryStore>) -> Self {
        Self {
            inner,
            list_calls: AtomicUsize::new(0),
            child_prefix_calls: AtomicUsize::new(0),
            force_cas_conflict: AtomicBool::new(false),
        }
    }
}

#[async_trait]
impl SyncObjectStore for SpyObjectStore {
    async fn probe(&self) -> Result<sona_core::sync::SyncObjectStoreCapabilities, SyncError> {
        self.inner.probe().await
    }

    async fn list(
        &self,
        prefix: &SyncObjectPrefix,
        continuation: Option<&str>,
    ) -> Result<SyncListPage, SyncError> {
        self.list_calls.fetch_add(1, Ordering::SeqCst);
        self.inner.list(prefix, continuation).await
    }

    async fn list_child_prefixes(
        &self,
        prefix: &SyncObjectPrefix,
    ) -> Result<sona_core::sync::SyncChildPrefixList, SyncError> {
        self.child_prefix_calls.fetch_add(1, Ordering::SeqCst);
        self.inner.list_child_prefixes(prefix).await
    }

    async fn get(&self, key: &SyncObjectKey) -> Result<Option<SyncObject>, SyncError> {
        self.inner.get(key).await
    }

    async fn get_if_modified(
        &self,
        key: &SyncObjectKey,
        if_none_match_etag: Option<&str>,
    ) -> Result<SyncConditionalGetResult, SyncError> {
        self.inner.get_if_modified(key, if_none_match_etag).await
    }

    async fn put_if_absent(
        &self,
        key: &SyncObjectKey,
        bytes: sona_core::sync::Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        self.inner.put_if_absent(key, bytes).await
    }

    async fn compare_and_swap(
        &self,
        key: &SyncObjectKey,
        expected_etag: Option<&str>,
        bytes: sona_core::sync::Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        if self.force_cas_conflict.load(Ordering::SeqCst) {
            return Ok(SyncPutResult::Conflict {
                current_etag: Some("etag-forced-conflict".to_string()),
            });
        }
        self.inner.compare_and_swap(key, expected_etag, bytes).await
    }

    async fn delete(
        &self,
        key: &SyncObjectKey,
        expected_etag: Option<&str>,
    ) -> Result<SyncDeleteResult, SyncError> {
        self.inner.delete(key, expected_etag).await
    }
}

#[tokio::test]
async fn join_rolls_back_state_when_no_remote_cursors_were_committed_and_allows_retry() {
    let store = Arc::new(MemoryStore::default());
    let providers = SyncProviderRegistry::new([Arc::new(TestProviderFactory {
        store: store.clone(),
    }) as Arc<dyn SyncProviderFactory>]);
    let source = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        providers.clone(),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["vault-rollback", "dev-source"])),
    );
    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "account": "alice",
            "password": "provider-secret"
        }),
    };
    source
        .create(
            provider_input.clone(),
            SyncPresetV1::Standard,
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    let join_config = Arc::new(MemoryConfigStore::default());
    let join_repo_factory = Arc::new(sqlite_sync_repository_factory(Arc::new(
        Database::open_in_memory().unwrap(),
    )));
    let join_secrets = Arc::new(MemorySecretStore::default());
    let joining = SyncApplication::new(
        join_config.clone(),
        join_repo_factory.clone(),
        providers,
        join_secrets.clone(),
        Arc::new(FixedEnvironment::new(["dev-join-1", "dev-join-2"])),
    );

    store.set_fail_list(true);
    let err = joining
        .join(
            provider_input.clone(),
            "vault-rollback",
            TEST_MASTER_PASSWORD,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, SyncApplicationError::Sync(_)));

    // Zero remote cursors were committed -> clean rollback so user can retry join directly.
    assert_eq!(
        joining.status().await.unwrap().state,
        sona_core::sync::SyncLifecycleState::Disabled
    );
    assert!(join_config.load().unwrap().is_none());
    assert!(join_repo_factory.open().unwrap().is_none());
    assert!(join_secrets.0.lock().unwrap().is_empty());

    store.set_fail_list(false);
    joining
        .join(provider_input, "vault-rollback", TEST_MASTER_PASSWORD)
        .await
        .unwrap();
    assert_eq!(
        joining.status().await.unwrap().state,
        sona_core::sync::SyncLifecycleState::Idle
    );
}

#[tokio::test]
async fn join_persists_join_diff_pending_after_partial_pull_and_completes_on_next_sync() {
    let store = Arc::new(MemoryStore::default());
    let cred_source = Arc::new(MemoryCredentialPort::default());
    cred_source.records.lock().unwrap().insert(
        "llm_provider::openai".to_string(),
        LocalCredentialRecord {
            entity_id: "llm_provider::openai".to_string(),
            payload: SyncedCredentialPayload {
                category: CredentialCategory::LlmProvider,
                target_id: "openai".to_string(),
                fields: BTreeMap::from([("apiKey".to_string(), "sk-source".to_string())]),
                updated_at_ms: 1_000,
            },
        },
    );
    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "account": "alice",
            "password": "provider-secret"
        }),
    };
    let providers = SyncProviderRegistry::new([Arc::new(TestProviderFactory {
        store: store.clone(),
    }) as Arc<dyn SyncProviderFactory>]);
    let source = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        providers.clone(),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["vault-partial", "dev-source"])),
    )
    .with_credential_store(cred_source.clone());

    source
        .create(
            provider_input.clone(),
            SyncPresetV1::Full,
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    let cred_joining = Arc::new(MemoryCredentialPort::default());
    *cred_joining.fail_upsert.lock().unwrap() = true;
    let join_config = Arc::new(MemoryConfigStore::default());
    let joining = SyncApplication::new(
        join_config.clone(),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        providers,
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-joining"])),
    )
    .with_credential_store(cred_joining.clone());

    // Pull commits source cursor and remote credential envelope, then credential application fails.
    let err = joining
        .join(provider_input, "vault-partial", TEST_MASTER_PASSWORD)
        .await
        .unwrap_err();
    assert!(matches!(err, SyncApplicationError::Sync(_)));
    assert!(join_config.load().unwrap().unwrap().join_diff_pending);
    assert_eq!(
        joining.status().await.unwrap().state,
        sona_core::sync::SyncLifecycleState::Error
    );

    // Recover failure, add distinct local credential, and run next sync cycle.
    *cred_joining.fail_upsert.lock().unwrap() = false;
    cred_joining.records.lock().unwrap().insert(
        "llm_provider::anthropic".to_string(),
        LocalCredentialRecord {
            entity_id: "llm_provider::anthropic".to_string(),
            payload: SyncedCredentialPayload {
                category: CredentialCategory::LlmProvider,
                target_id: "anthropic".to_string(),
                fields: BTreeMap::from([("apiKey".to_string(), "sk-local".to_string())]),
                updated_at_ms: 2_000,
            },
        },
    );

    joining.run().await.unwrap();
    assert!(!join_config.load().unwrap().unwrap().join_diff_pending);
    assert!(
        cred_joining
            .records
            .lock()
            .unwrap()
            .contains_key("llm_provider::openai")
    );

    source.run().await.unwrap();
    assert!(
        cred_source
            .records
            .lock()
            .unwrap()
            .contains_key("llm_provider::anthropic")
    );
}

#[tokio::test]
async fn list_devices_uses_shallow_list_child_prefixes_and_remove_device_fails_on_cas_exhaustion() {
    let raw_store = Arc::new(MemoryStore::default());
    let spy_a = Arc::new(SpyObjectStore::new(Arc::clone(&raw_store)));
    let spy_b = Arc::new(SpyObjectStore::new(Arc::clone(&raw_store)));

    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "account": "alice",
            "password": "provider-secret"
        }),
    };
    let app_a = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: spy_a.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["vault-devices", "dev-a"])),
    );
    app_a
        .create(
            provider_input.clone(),
            SyncPresetV1::Standard,
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    let app_b = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([
            Arc::new(TestProviderFactory { store: spy_b }) as Arc<dyn SyncProviderFactory>
        ]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-b"])),
    );
    app_b
        .join(provider_input, "vault-devices", TEST_MASTER_PASSWORD)
        .await
        .unwrap();

    let list_before = spy_a.list_calls.load(Ordering::SeqCst);
    let prefix_before = spy_a.child_prefix_calls.load(Ordering::SeqCst);
    let devices = app_a.list_devices().await.unwrap();
    assert_eq!(devices.len(), 2);
    assert_eq!(
        spy_a.list_calls.load(Ordering::SeqCst),
        list_before,
        "list_devices must not recursively call store.list"
    );
    assert_eq!(
        spy_a.child_prefix_calls.load(Ordering::SeqCst),
        prefix_before + 1
    );

    spy_a.force_cas_conflict.store(true, Ordering::SeqCst);
    let remove_err = app_a.remove_device("dev-b").await.unwrap_err();
    assert!(
        matches!(
            remove_err,
            SyncApplicationError::Sync(SyncError::TransientConflict(_))
        ),
        "expected TransientConflict after CAS retries exhaust, got: {remove_err:?}"
    );
}

#[test]
fn sync_error_classification_distinguishes_auth_and_transient_conflict() {
    let auth_err = SyncError::ObjectStoreAuth("401 Unauthorized".to_string());
    assert_eq!(sona_sync::sync_error_code(&auth_err), "provider_auth_error");
    assert!(!sona_sync::is_retryable_sync_error(&auth_err));

    let conflict_err = SyncError::TransientConflict("CAS race".to_string());
    assert_eq!(
        sona_sync::sync_error_code(&conflict_err),
        "transient_conflict"
    );
    assert!(sona_sync::is_retryable_sync_error(&conflict_err));

    let rate_err = SyncError::RateLimited {
        message: "429 Too Many Requests".to_string(),
        retry_after_ms: Some(120_000),
    };
    assert_eq!(sona_sync::sync_error_code(&rate_err), "rate_limited");
    assert!(sona_sync::is_retryable_sync_error(&rate_err));

    let mut retry = SyncRetryState::default();
    let failed: Result<SyncRunResult, SyncError> = Err(rate_err);
    apply_sync_run_result(&mut retry, 10_000, 500_000, &failed);
    assert_eq!(retry.next_retry_at_ms, Some(130_000));
    assert_eq!(
        retry.last_error.as_ref().map(|e| e.code.as_str()),
        Some("rate_limited")
    );
}

#[tokio::test]
async fn manifest_etag_short_circuits_idle_poll_and_v3_vault_can_upgrade_to_v4() {
    let config_a = Arc::new(MemoryConfigStore::default());
    let secrets_a = Arc::new(MemorySecretStore::default());
    let factory_a = Arc::new(sqlite_sync_repository_factory(Arc::new(
        Database::open_in_memory().unwrap(),
    )));
    let store = Arc::new(MemoryStore::default());
    let providers = SyncProviderRegistry::new([Arc::new(TestProviderFactory {
        store: store.clone(),
    }) as Arc<dyn SyncProviderFactory>]);
    let app_a = SyncApplication::new(
        config_a.clone(),
        factory_a.clone(),
        providers.clone(),
        secrets_a.clone(),
        Arc::new(FixedEnvironment::new(["device-manifest-1"])),
    );
    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "secret",
        }),
    };
    let created = app_a
        .create_with_scope(
            provider_input.clone(),
            Some("vault-manifest".to_string()),
            SyncScopeConfig::from_preset(SyncPresetV1::Full),
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();
    assert_eq!(created.status.protocol_version, Some(4));
    assert!(!created.status.upgrade_available);

    // Next idle poll should perform only a single conditional GET against manifest.sync.
    app_a.run().await.unwrap();
    let before = store.get_call_count();
    let idle = app_a.run().await.unwrap();
    let after = store.get_call_count();
    assert_eq!(idle, SyncRunResult::default());
    assert_eq!(after - before, 1);

    // Downgrading remote vault header to v3 forces upgrade before joining, and blocks existing
    // sessions on restart until upgraded via upgrade_current_vault.
    let header_key = "sona-sync/v1/vault-manifest/vault.json";
    let v3_header_bytes = {
        let mut objects = store.objects.lock().unwrap();
        let (bytes, _) = objects.get(header_key).unwrap();
        let mut val: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        val["protocolVersion"] = serde_json::json!(SYNC_LEGACY_PROTOCOL_VERSION_V3);
        if let Some(obj) = val.as_object_mut() {
            obj.remove("headerMac");
        }
        let next_bytes = serde_json::to_vec(&val).unwrap();
        objects.insert(
            header_key.to_string(),
            (next_bytes.clone(), "etag-v3".to_string()),
        );
        next_bytes
    };
    assert!(!v3_header_bytes.is_empty());

    let app_b = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        providers.clone(),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["device-manifest-2"])),
    );
    let join_err = app_b
        .join(
            provider_input.clone(),
            "vault-manifest",
            TEST_MASTER_PASSWORD,
        )
        .await
        .unwrap_err();
    assert!(
        join_err
            .to_string()
            .contains("legacy protocol version 3 and must be upgraded to version 4")
    );

    // Simulate an already-connected device restarting against a v3 vault.
    let app_a_restarted = SyncApplication::new(
        config_a,
        factory_a,
        providers,
        secrets_a,
        Arc::new(FixedEnvironment::new(["device-manifest-1"])),
    );
    let run_err = app_a_restarted.run().await.unwrap_err();
    assert!(
        run_err
            .to_string()
            .contains("legacy protocol version 3 and must be upgraded to version 4")
    );
    let v3_status = app_a_restarted.status().await.unwrap();
    assert_eq!(v3_status.protocol_version, Some(3));
    assert!(v3_status.upgrade_available);

    let upgraded_status = app_a_restarted
        .upgrade_current_vault(TEST_MASTER_PASSWORD)
        .await
        .unwrap();
    assert_eq!(upgraded_status.protocol_version, Some(4));
    assert!(!upgraded_status.upgrade_available);
    assert!(upgraded_status.last_error.is_none());

    // Now app_b can join the upgraded v4 vault.
    app_b
        .join(provider_input, "vault-manifest", TEST_MASTER_PASSWORD)
        .await
        .unwrap();
}

#[tokio::test]
async fn locked_v3_vault_can_be_upgraded_and_unlocked_in_place() {
    let config = Arc::new(MemoryConfigStore::default());
    let database = Arc::new(Database::open_in_memory().unwrap());
    let factory = Arc::new(sqlite_sync_repository_factory(database));
    let secrets = Arc::new(MemorySecretStore::default());
    let store = Arc::new(MemoryStore::default());
    let providers = SyncProviderRegistry::new([Arc::new(TestProviderFactory {
        store: store.clone(),
    }) as Arc<dyn SyncProviderFactory>]);
    let app = SyncApplication::new(
        config.clone(),
        factory.clone(),
        providers.clone(),
        secrets.clone(),
        Arc::new(FixedEnvironment::new(["device-locked-upgrade"])),
    );
    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "secret",
        }),
    };
    app.create_with_vault_id(
        provider_input,
        Some("vault-locked-v3".to_string()),
        SyncPresetV1::Standard,
        TEST_MASTER_PASSWORD,
        false,
    )
    .await
    .unwrap();
    app.lock().await.unwrap();

    // Downgrade remote vault header to v3 while client is locked.
    let header_key = "sona-sync/v1/vault-locked-v3/vault.json";
    {
        let mut objects = store.objects.lock().unwrap();
        let (bytes, _) = objects.get(header_key).unwrap();
        let mut val: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        val["protocolVersion"] = serde_json::json!(SYNC_LEGACY_PROTOCOL_VERSION_V3);
        if let Some(obj) = val.as_object_mut() {
            obj.remove("headerMac");
        }
        let next_bytes = serde_json::to_vec(&val).unwrap();
        objects.insert(header_key.to_string(), (next_bytes, "etag-v3".to_string()));
    }

    // Attempt normal unlock from Locked state; it fails with legacy v3 error AND records
    // protocol_version = Some(3) so status.upgrade_available becomes true.
    let unlock_err = app
        .unlock_with_password(Vec::new(), TEST_MASTER_PASSWORD)
        .await
        .unwrap_err();
    assert!(
        unlock_err
            .to_string()
            .contains("legacy protocol version 3 and must be upgraded to version 4")
    );
    let locked_status = app.status().await.unwrap();
    assert_eq!(locked_status.state, SyncLifecycleState::Locked);
    assert_eq!(locked_status.protocol_version, Some(3));
    assert!(locked_status.upgrade_available);

    // Upgrading while Locked succeeds and unlocks the vault into Idle state on v4.
    let upgraded_status = app
        .upgrade_current_vault_with_provider_credential(b"secret".to_vec(), TEST_MASTER_PASSWORD)
        .await
        .unwrap();
    assert_eq!(upgraded_status.state, SyncLifecycleState::Idle);
    assert_eq!(upgraded_status.protocol_version, Some(4));
    assert!(!upgraded_status.upgrade_available);
    assert!(upgraded_status.last_error.is_none());
}

#[tokio::test]
async fn remove_device_propagates_manifest_revocation_failure() {
    let store = Arc::new(MemoryStore::default());
    let providers = SyncProviderRegistry::new([Arc::new(TestProviderFactory {
        store: store.clone(),
    }) as Arc<dyn SyncProviderFactory>]);
    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "secret",
        }),
    };

    let app_a = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        providers.clone(),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["device-owner"])),
    );
    app_a
        .create_with_vault_id(
            provider_input.clone(),
            Some("vault-remove-fail".to_string()),
            SyncPresetV1::Standard,
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    let app_b = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        providers,
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["device-peer"])),
    );
    app_b
        .join(provider_input, "vault-remove-fail", TEST_MASTER_PASSWORD)
        .await
        .unwrap();
    // Run device-b once so manifest.sync exists on the remote object store.
    app_b.run().await.unwrap();

    // Now device-a attempts to remove device-peer, and manifest.sync CAS repeatedly conflicts.
    store.set_fail_manifest_cas(true);
    let err = app_a.remove_device("device-peer").await.unwrap_err();
    assert!(
        err.to_string().contains("manifest changed concurrently"),
        "expected manifest revocation error to propagate, got: {err}"
    );
}

#[tokio::test]
async fn cross_platform_pairing_multifield_credentials_dictionary_and_offline_conflict_roundtrip() {
    use sona_core::config::{
        AppTheme, DeviceConfig, MediaServerMetadata, MediaServerType, PortableConfig,
    };
    use sona_core::sync::SyncConflictResolution;
    use sona_sqlite::SqliteUnifiedConfigAdapter;
    use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

    struct ConfigurableClock(Arc<AtomicU64>);
    impl ClockPort for ConfigurableClock {
        fn now_ms(&self) -> Result<u64, ClockError> {
            Ok(self.0.load(AtomicOrdering::SeqCst))
        }
    }

    let desktop_time = Arc::new(AtomicU64::new(1_000));
    let android_time = Arc::new(AtomicU64::new(1_000));
    let desktop_clock = Arc::new(ConfigurableClock(Arc::clone(&desktop_time)));
    let android_clock = Arc::new(ConfigurableClock(Arc::clone(&android_time)));

    let store = Arc::new(MemoryStore::default());
    let providers = SyncProviderRegistry::new([Arc::new(TestProviderFactory {
        store: store.clone(),
    }) as Arc<dyn SyncProviderFactory>]);
    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "provider-secret",
        }),
    };

    let db_desktop = Arc::new(Database::open_in_memory().unwrap());
    let cfg_desktop =
        SqliteUnifiedConfigAdapter::new(Arc::clone(&db_desktop), desktop_clock.clone());
    let mut desktop_device = DeviceConfig::default();
    desktop_device.general.theme = AppTheme::Dark;
    desktop_device.transcription.language = "ja".to_string();
    desktop_device.transcription.translation_language = "en".to_string();
    desktop_device.engine_selections.llm_active_provider = Some("local-ollama".to_string());
    cfg_desktop.save_device(desktop_device).unwrap();

    let desktop_portable = PortableConfig {
        dictionary_content: "# Team Header\n- DeepSeek :2.0\n- k8s -> Kubernetes\n\nprojects:\n  Voice Typing (id:voice-typing):\n    - QuickDictation\n"
            .to_string(),
        media_servers: sona_core::config::MediaServersPortableConfig {
            servers: vec![MediaServerMetadata {
                id: "emby-home".to_string(),
                name: "Home Emby".to_string(),
                server_type: MediaServerType::Emby,
                server_url: "https://emby.example.com".to_string(),
                username: None,
                admin_user_id: None,
                allow_invalid_certs: false,
                stream_mode: Default::default(),
                created_at: 0,
                updated_at: 0,
            }],
            active_media_server_id: Some("emby-home".to_string()),
        },
        ..Default::default()
    };
    cfg_desktop.save_portable(desktop_portable).unwrap();

    let cred_desktop = Arc::new(MemoryCredentialPort::default());
    cred_desktop.records.lock().unwrap().insert(
        "asr_online::volcengine".to_string(),
        LocalCredentialRecord {
            entity_id: "asr_online::volcengine".to_string(),
            payload: SyncedCredentialPayload {
                category: CredentialCategory::AsrOnline,
                target_id: "volcengine".to_string(),
                fields: BTreeMap::from([
                    ("apiKey".to_string(), "volc-api".to_string()),
                    ("appKey".to_string(), "volc-app".to_string()),
                    ("accessKey".to_string(), "volc-access".to_string()),
                ]),
                updated_at_ms: 1_000,
            },
        },
    );

    let desktop = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(RealSqliteSyncRepositoryFactory::new(
            Arc::clone(&db_desktop),
            desktop_clock.clone(),
        )),
        providers.clone(),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["vault-cross-e2e", "dev-desktop"])),
    )
    .with_credential_store(cred_desktop.clone());

    desktop
        .create(
            provider_input.clone(),
            SyncPresetV1::Full,
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    let pairing_bundle = desktop
        .create_pairing_bundle(PairingSecretMode::Pin, true, None)
        .await
        .unwrap();
    let pairing_pin = pairing_bundle.pin.as_deref().unwrap();

    let db_android = Arc::new(Database::open_in_memory().unwrap());
    let cfg_android =
        SqliteUnifiedConfigAdapter::new(Arc::clone(&db_android), android_clock.clone());
    let mut android_device = DeviceConfig::default();
    android_device.general.theme = AppTheme::Light;
    android_device.transcription.language = "zh-CN".to_string();
    android_device.transcription.translation_language = "zh-CN".to_string();
    android_device.engine_selections.llm_active_provider = Some("openai".to_string());
    cfg_android.save_device(android_device).unwrap();

    let cred_android = Arc::new(MemoryCredentialPort::default());
    let android = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(RealSqliteSyncRepositoryFactory::new(
            Arc::clone(&db_android),
            android_clock.clone(),
        )),
        providers,
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-android"])),
    )
    .with_credential_store(cred_android.clone());

    android
        .join_with_pairing_token(
            &pairing_bundle.token,
            pairing_pin,
            None,
            Some(SyncScopeConfig::from_preset(SyncPresetV1::Full)),
        )
        .await
        .unwrap();

    // 1. Multi-field ASR credentials synced losslessly without dropping fields
    let android_volc = cred_android
        .records
        .lock()
        .unwrap()
        .get("asr_online::volcengine")
        .cloned()
        .expect("volcengine multi-field credential must sync to Android");
    assert_eq!(
        android_volc
            .payload
            .fields
            .get("apiKey")
            .map(String::as_str),
        Some("volc-api")
    );
    assert_eq!(
        android_volc
            .payload
            .fields
            .get("appKey")
            .map(String::as_str),
        Some("volc-app")
    );
    assert_eq!(
        android_volc
            .payload
            .fields
            .get("accessKey")
            .map(String::as_str),
        Some("volc-access")
    );

    // 2. Portable config (dictionaryContent + mediaServers) & Library unified sets reconciled on Android,
    //    while Android's DeviceConfig stays completely isolated.
    let android_portable = cfg_android.load_portable().unwrap();
    assert!(
        android_portable
            .dictionary_content
            .contains("- DeepSeek :2.0")
    );
    assert_eq!(
        android_portable
            .media_servers
            .active_media_server_id
            .as_deref(),
        Some("emby-home")
    );
    let android_device_after = cfg_android.load_device().unwrap();
    assert_eq!(android_device_after.general.theme, AppTheme::Light);
    assert_eq!(android_device_after.transcription.language, "zh-CN");
    assert_eq!(
        android_device_after
            .engine_selections
            .llm_active_provider
            .as_deref(),
        Some("openai")
    );

    // Zero ping-pong outbox after remote apply
    assert_eq!(android.status().await.unwrap().pending_operation_count, 0);

    // 3. Offline concurrent edits on dictionaryContent -> conflict -> UseConflicting reconciles Library + Portable
    desktop_time.store(5_000, AtomicOrdering::SeqCst);
    let mut d_edit = cfg_desktop.load_portable().unwrap();
    d_edit.dictionary_content = "- DesktopWinningWord".to_string();
    cfg_desktop.save_portable(d_edit).unwrap();
    desktop.run().await.unwrap();

    android_time.store(2_000, AtomicOrdering::SeqCst);
    let mut a_edit = cfg_android.load_portable().unwrap();
    a_edit.dictionary_content = "- AndroidConflictingWord\n- typo -> FixedTypo".to_string();
    cfg_android.save_portable(a_edit).unwrap();

    android.run().await.unwrap();
    let conflicts = android.list_conflicts().unwrap();
    let dict_conflict = conflicts
        .iter()
        .find(|c| c.entity.id == "app-config::dictionaryContent")
        .expect("concurrent dictionaryContent edit should produce conflict");

    android
        .resolve_conflict(
            &dict_conflict.conflict_id,
            SyncConflictResolution::UseConflicting,
        )
        .unwrap();

    let resolved_portable = cfg_android.load_portable().unwrap();
    assert_eq!(
        resolved_portable.dictionary_content,
        "- AndroidConflictingWord\n- typo -> FixedTypo"
    );
    let sqlite_android = sona_sqlite::SqliteAppConfigAdapter::new(
        Arc::clone(&db_android),
        Arc::new(RepositoryClock),
    );
    let app_json = sqlite_android.load_config().unwrap().unwrap();
    let unified_hw = app_json["hotwordSets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "unified-hotwords")
        .unwrap();
    assert_eq!(unified_hw["rules"][0]["text"], "AndroidConflictingWord");
    let unified_rep = app_json["textReplacementSets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "unified-replacements")
        .unwrap();
    assert_eq!(unified_rep["rules"][0]["from"], "typo");
    assert_eq!(unified_rep["rules"][0]["to"], "FixedTypo");
}

#[tokio::test]
async fn corrupt_remote_and_local_credential_rows_are_isolated_without_aborting_sync() {
    use sona_core::sync::CredentialCategory;
    use sona_core::sync::{
        HybridLogicalClock, SyncEntityKey, SyncEntityKind, SyncOperation, SyncOperationKind,
        SyncRemoteSegment, SyncVersion,
    };

    let store = Arc::new(MemoryStore::default());
    let cred_a = Arc::new(MemoryCredentialPort::default());
    let cred_b = Arc::new(MemoryCredentialPort::default());
    let db_b = Arc::new(Database::open_in_memory().unwrap());

    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "provider-secret-password",
        }),
    };

    let app_a = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-a"])),
    )
    .with_credential_store(cred_a.clone());

    let created = app_a
        .create_with_scope(
            provider_input.clone(),
            Some("vault-isolate".to_string()),
            SyncScopeConfig::from_preset(SyncPresetV1::Standard),
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    cred_a.records.lock().unwrap().insert(
        "llm_provider::openai".to_string(),
        LocalCredentialRecord {
            entity_id: "llm_provider::openai".to_string(),
            payload: SyncedCredentialPayload {
                category: CredentialCategory::LlmProvider,
                target_id: "openai".to_string(),
                fields: BTreeMap::from([("apiKey".to_string(), "sk-valid".to_string())]),
                updated_at_ms: 1_234,
            },
        },
    );
    cred_a.records.lock().unwrap().insert(
        "llm_provider::anthropic".to_string(),
        LocalCredentialRecord {
            entity_id: "llm_provider::anthropic".to_string(),
            payload: SyncedCredentialPayload {
                category: CredentialCategory::LlmProvider,
                target_id: "anthropic".to_string(),
                fields: BTreeMap::from([("apiKey".to_string(), "sk-anth".to_string())]),
                updated_at_ms: 1_500,
            },
        },
    );
    app_a.run().await.unwrap();

    // Mark anthropic unreadable on device A, then run sync again: it must NOT delete anthropic
    // from remote or fail device A's sync cycle.
    cred_a
        .records
        .lock()
        .unwrap()
        .remove("llm_provider::anthropic");
    cred_a
        .failed_ids
        .lock()
        .unwrap()
        .push("llm_provider::anthropic".to_string());
    app_a.run().await.unwrap();

    let app_b = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::clone(&db_b))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-b"])),
    )
    .with_credential_store(cred_b.clone());

    app_b
        .join_with_scope(
            provider_input.clone(),
            &created.vault_id,
            TEST_MASTER_PASSWORD,
            Some(SyncScopeConfig::from_preset(SyncPresetV1::Standard)),
        )
        .await
        .unwrap();
    app_b.run().await.unwrap();

    // Device B received both credentials because failed local row on A was not tombstoned.
    assert!(
        cred_b
            .records
            .lock()
            .unwrap()
            .contains_key("llm_provider::openai")
    );
    assert!(
        cred_b
            .records
            .lock()
            .unwrap()
            .contains_key("llm_provider::anthropic")
    );

    // Inject one corrupt remote credential envelope alongside a valid update on device B.
    let scope = SyncScopeConfig::from_preset(SyncPresetV1::Standard);
    let b_repo = sona_sqlite::SqliteSyncRepository::open_existing(
        Arc::clone(&db_b),
        Arc::new(RepositoryClock),
    )
    .unwrap()
    .unwrap();
    b_repo
        .apply_remote_segment_with_scope(
            &scope,
            &SyncRemoteSegment {
                device_id: "dev-a".to_string(),
                sequence: 99,
                cipher_hash: "h-corrupt".to_string(),
                operations: vec![SyncOperation {
                    operation_id: "op-corrupt-cred".to_string(),
                    source_device_id: "dev-a".to_string(),
                    source_sequence: 99,
                    causal_context: Default::default(),
                    version: SyncVersion {
                        clock: HybridLogicalClock {
                            physical_ms: 9_999,
                            logical: 0,
                        },
                        device_id: "dev-a".to_string(),
                        operation_id: "op-corrupt-cred".to_string(),
                    },
                    entity: SyncEntityKey {
                        kind: SyncEntityKind::CredentialProfile,
                        id: "llm_provider::broken".to_string(),
                    },
                    kind: SyncOperationKind::SetField {
                        field: "envelope".to_string(),
                        value: serde_json::json!("not-a-valid-envelope"),
                    },
                }],
            },
        )
        .unwrap();

    // Syncing B again must succeed despite the broken remote envelope.
    app_b.run().await.unwrap();
    assert!(
        cred_b
            .records
            .lock()
            .unwrap()
            .contains_key("llm_provider::openai")
    );
}

#[tokio::test]
async fn concurrent_local_credential_edit_during_sync_is_not_overwritten() {
    struct MutatingRemoteStore {
        inner: Arc<MemoryStore>,
        cred_store: Arc<MemoryCredentialPort>,
        armed: AtomicBool,
        mutated: AtomicBool,
    }

    impl MutatingRemoteStore {
        fn maybe_simulate_concurrent_edit(&self, key: &SyncObjectKey) {
            if (key.as_str().contains("/segments/") || key.as_str().contains("/checkpoints/"))
                && self.armed.load(Ordering::SeqCst)
                && !self.mutated.swap(true, Ordering::SeqCst)
            {
                self.cred_store.records.lock().unwrap().insert(
                    "llm_provider::openai".to_string(),
                    LocalCredentialRecord {
                        entity_id: "llm_provider::openai".to_string(),
                        payload: SyncedCredentialPayload {
                            category: CredentialCategory::LlmProvider,
                            target_id: "openai".to_string(),
                            fields: BTreeMap::from([(
                                "apiKey".to_string(),
                                "sk-concurrent-local-edit".to_string(),
                            )]),
                            updated_at_ms: 5_000,
                        },
                    },
                );
            }
        }
    }

    #[async_trait]
    impl SyncObjectStore for MutatingRemoteStore {
        async fn probe(&self) -> Result<SyncObjectStoreCapabilities, SyncError> {
            self.inner.probe().await
        }

        async fn list(
            &self,
            prefix: &SyncObjectPrefix,
            continuation: Option<&str>,
        ) -> Result<SyncListPage, SyncError> {
            self.inner.list(prefix, continuation).await
        }

        async fn get(&self, key: &SyncObjectKey) -> Result<Option<SyncObject>, SyncError> {
            let res = self.inner.get(key).await?;
            self.maybe_simulate_concurrent_edit(key);
            Ok(res)
        }

        async fn get_if_modified(
            &self,
            key: &SyncObjectKey,
            if_none_match_etag: Option<&str>,
        ) -> Result<SyncConditionalGetResult, SyncError> {
            let res = self.inner.get_if_modified(key, if_none_match_etag).await?;
            self.maybe_simulate_concurrent_edit(key);
            Ok(res)
        }

        async fn put_if_absent(
            &self,
            key: &SyncObjectKey,
            bytes: sona_core::sync::Bytes,
        ) -> Result<SyncPutResult, SyncError> {
            self.inner.put_if_absent(key, bytes).await
        }

        async fn compare_and_swap(
            &self,
            key: &SyncObjectKey,
            expected_etag: Option<&str>,
            bytes: sona_core::sync::Bytes,
        ) -> Result<SyncPutResult, SyncError> {
            self.inner.compare_and_swap(key, expected_etag, bytes).await
        }

        async fn delete(
            &self,
            key: &SyncObjectKey,
            expected_etag: Option<&str>,
        ) -> Result<SyncDeleteResult, SyncError> {
            self.inner.delete(key, expected_etag).await
        }
    }

    struct WrapperFactory(Arc<MutatingRemoteStore>);

    #[async_trait]
    impl SyncProviderFactory for WrapperFactory {
        fn provider_id(&self) -> &str {
            "test"
        }

        fn credential_secret_key(&self, vault_id: &str) -> String {
            format!("test-password:{vault_id}")
        }

        async fn prepare(
            &self,
            configuration: serde_json::Value,
        ) -> Result<SyncProvider, SyncError> {
            let mut persisted = serde_json::Map::new();
            if let Some(obj) = configuration.as_object() {
                for (k, v) in obj {
                    if k != "password" {
                        persisted.insert(k.clone(), v.clone());
                    }
                }
            }
            Ok(SyncProvider {
                descriptor: sona_core::sync::SyncProviderDescriptor {
                    id: "test".to_string(),
                    display_name: "Test".to_string(),
                },
                store: self.0.clone(),
                persisted_configuration: serde_json::Value::Object(persisted),
                credential: configuration["password"]
                    .as_str()
                    .unwrap()
                    .as_bytes()
                    .to_vec(),
            })
        }

        async fn restore(
            &self,
            persisted_configuration: serde_json::Value,
            credential: Vec<u8>,
        ) -> Result<SyncProvider, SyncError> {
            Ok(SyncProvider {
                descriptor: sona_core::sync::SyncProviderDescriptor {
                    id: "test".to_string(),
                    display_name: "Test".to_string(),
                },
                store: self.0.clone(),
                persisted_configuration,
                credential,
            })
        }
    }

    let store = Arc::new(MemoryStore::default());
    let cred_a = Arc::new(MemoryCredentialPort::default());
    let cred_b = Arc::new(MemoryCredentialPort::default());
    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "provider-secret-password",
        }),
    };

    let app_a = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-a"])),
    )
    .with_credential_store(cred_a.clone());

    let created = app_a
        .create_with_scope(
            provider_input.clone(),
            Some("vault-concurrent-cred".to_string()),
            SyncScopeConfig::from_preset(SyncPresetV1::Standard),
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    let mutating_store = Arc::new(MutatingRemoteStore {
        inner: store.clone(),
        cred_store: cred_b.clone(),
        armed: AtomicBool::new(false),
        mutated: AtomicBool::new(false),
    });
    let app_b = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([
            Arc::new(WrapperFactory(Arc::clone(&mutating_store))) as Arc<dyn SyncProviderFactory>
        ]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-b"])),
    )
    .with_credential_store(cred_b.clone());

    app_b
        .join_with_scope(
            provider_input,
            &created.vault_id,
            TEST_MASTER_PASSWORD,
            Some(SyncScopeConfig::from_preset(SyncPresetV1::Standard)),
        )
        .await
        .unwrap();

    // Push remote credential after B joins, then arm the simulated concurrent edit for B's sync run.
    cred_a.records.lock().unwrap().insert(
        "llm_provider::openai".to_string(),
        LocalCredentialRecord {
            entity_id: "llm_provider::openai".to_string(),
            payload: SyncedCredentialPayload {
                category: CredentialCategory::LlmProvider,
                target_id: "openai".to_string(),
                fields: BTreeMap::from([("apiKey".to_string(), "sk-remote".to_string())]),
                updated_at_ms: 1_000,
            },
        },
    );
    app_a.run().await.unwrap();

    mutating_store.armed.store(true, Ordering::SeqCst);
    app_b.run().await.unwrap();
    assert!(mutating_store.mutated.load(Ordering::SeqCst));

    // Concurrent local edit must not be overwritten by sk-remote during that sync cycle.
    let current = cred_b.list_local_credentials().await.unwrap();
    let openai = current
        .iter()
        .find(|r| r.entity_id == "llm_provider::openai")
        .unwrap();
    assert_eq!(
        openai.payload.fields.get("apiKey").map(String::as_str),
        Some("sk-concurrent-local-edit")
    );
}

#[tokio::test]
async fn reconcile_unapplied_remote_credentials_preserves_newer_local_and_counts_applied() {
    let store = Arc::new(MemoryStore::default());
    let cred_a = Arc::new(MemoryCredentialPort::default());
    let cred_b = Arc::new(MemoryCredentialPort::default());

    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "provider-secret-password",
        }),
    };

    let app_a = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-a"])),
    )
    .with_credential_store(cred_a.clone());

    let created = app_a
        .create_with_scope(
            provider_input.clone(),
            Some("vault-reconcile".to_string()),
            SyncScopeConfig::from_preset(SyncPresetV1::Standard),
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    cred_a.records.lock().unwrap().insert(
        "llm_provider::openai".to_string(),
        LocalCredentialRecord {
            entity_id: "llm_provider::openai".to_string(),
            payload: SyncedCredentialPayload {
                category: CredentialCategory::LlmProvider,
                target_id: "openai".to_string(),
                fields: BTreeMap::from([("apiKey".to_string(), "sk-remote-old".to_string())]),
                updated_at_ms: 1_000,
            },
        },
    );
    cred_a.records.lock().unwrap().insert(
        "llm_provider::anthropic".to_string(),
        LocalCredentialRecord {
            entity_id: "llm_provider::anthropic".to_string(),
            payload: SyncedCredentialPayload {
                category: CredentialCategory::LlmProvider,
                target_id: "anthropic".to_string(),
                fields: BTreeMap::from([("apiKey".to_string(), "sk-remote-anth".to_string())]),
                updated_at_ms: 1_000,
            },
        },
    );
    app_a.run().await.unwrap();

    // Device B already has a newer local credential for openai (5_000 > 1_000) and lacks anthropic.
    cred_b.records.lock().unwrap().insert(
        "llm_provider::openai".to_string(),
        LocalCredentialRecord {
            entity_id: "llm_provider::openai".to_string(),
            payload: SyncedCredentialPayload {
                category: CredentialCategory::LlmProvider,
                target_id: "openai".to_string(),
                fields: BTreeMap::from([("apiKey".to_string(), "sk-newer-local".to_string())]),
                updated_at_ms: 5_000,
            },
        },
    );

    let app_b = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        SyncProviderRegistry::new([Arc::new(TestProviderFactory {
            store: store.clone(),
        }) as Arc<dyn SyncProviderFactory>]),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-b"])),
    )
    .with_credential_store(cred_b.clone());

    let joined = app_b
        .join_with_scope(
            provider_input,
            &created.vault_id,
            TEST_MASTER_PASSWORD,
            Some(SyncScopeConfig::from_preset(SyncPresetV1::Standard)),
        )
        .await
        .unwrap();
    assert!(joined.applied_operation_count >= 1);

    let b_map = cred_b.records.lock().unwrap().clone();
    assert_eq!(
        b_map["llm_provider::openai"]
            .payload
            .fields
            .get("apiKey")
            .map(String::as_str),
        Some("sk-newer-local")
    );
    assert_eq!(
        b_map["llm_provider::anthropic"]
            .payload
            .fields
            .get("apiKey")
            .map(String::as_str),
        Some("sk-remote-anth")
    );
}

#[tokio::test]
async fn manifest_fast_path_bypasses_when_known_peer_is_missing_from_manifest() {
    let store = Arc::new(MemoryStore::default());
    let providers = SyncProviderRegistry::new([Arc::new(TestProviderFactory {
        store: store.clone(),
    }) as Arc<dyn SyncProviderFactory>]);
    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "provider-secret-password",
        }),
    };

    let config_a: Arc<dyn SyncConfigStore> = Arc::new(MemoryConfigStore::default());
    let db_a = Arc::new(Database::open_in_memory().unwrap());
    let db_b = Arc::new(Database::open_in_memory().unwrap());
    let app_a = SyncApplication::new(
        Arc::clone(&config_a),
        Arc::new(sqlite_sync_repository_factory(Arc::clone(&db_a))),
        providers.clone(),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-a"])),
    );
    app_a
        .create_with_scope(
            provider_input.clone(),
            Some("vault-miss-peer".to_string()),
            SyncScopeConfig::from_preset(SyncPresetV1::Standard),
            TEST_MASTER_PASSWORD,
            false,
        )
        .await
        .unwrap();

    let app_b = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::clone(&db_b))),
        providers.clone(),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-b"])),
    );
    app_b
        .join_with_scope(
            provider_input.clone(),
            "vault-miss-peer",
            TEST_MASTER_PASSWORD,
            Some(SyncScopeConfig::from_preset(SyncPresetV1::Standard)),
        )
        .await
        .unwrap();

    // B writes a setting and pushes to remote + manifest; A pulls it so A knows B as a peer.
    {
        let unified_b = sona_sqlite::SqliteUnifiedConfigAdapter::new(
            Arc::clone(&db_b),
            Arc::new(RepositoryClock),
        );
        let mut portable_b = unified_b.load_portable().unwrap();
        portable_b.text_processing.polish_keywords = "from-b-1".to_string();
        unified_b.save_portable(portable_b).unwrap();
    }
    app_b.run().await.unwrap();
    app_a.run().await.unwrap();
    let status_b = app_b.status().await.unwrap();
    assert_ne!(status_b.state, SyncLifecycleState::Disabled);

    // Save the current manifest snapshot, then have B push a new setting change and overwrite the
    // remote manifest with an older copy that omits dev-b altogether.
    let manifest_key = sona_sync::vault_manifest_object_key("vault-miss-peer").unwrap();
    let saved_manifest = {
        let objects = store.objects.lock().unwrap();
        objects.get(manifest_key.as_str()).cloned().unwrap()
    };
    {
        let unified_b = sona_sqlite::SqliteUnifiedConfigAdapter::new(
            Arc::clone(&db_b),
            Arc::new(RepositoryClock),
        );
        let mut portable_b = unified_b.load_portable().unwrap();
        portable_b.text_processing.polish_keywords = "from-b-2".to_string();
        unified_b.save_portable(portable_b).unwrap();
    }
    app_b.run().await.unwrap();
    {
        let header_key = sona_sync::vault_header_object_key("vault-miss-peer").unwrap();
        let mut objects = store.objects.lock().unwrap();
        let header_bytes = objects.get(header_key.as_str()).unwrap().0.clone();
        let header: sona_sync::VaultHeaderV1 = serde_json::from_slice(&header_bytes).unwrap();
        let vk = sona_sync::unlock_with_master_password(&header, TEST_MASTER_PASSWORD).unwrap();
        let subkey = sona_sync::derive_device_registry_subkey(&vk, "vault-miss-peer").unwrap();
        let mut decoded =
            sona_sync::open_vault_manifest(&subkey, "vault-miss-peer", &saved_manifest.0).unwrap();
        decoded.devices.remove("dev-b");
        let re_sealed =
            sona_sync::seal_vault_manifest(&subkey, "vault-miss-peer", &decoded).unwrap();
        objects.insert(
            manifest_key.to_string(),
            (re_sealed, "etag-manifest-no-b".to_string()),
        );
    }

    // Now B is missing from manifest while A already knows dev-b in sync_remote_cursors.
    // A must bypass the manifest fast-path, pull dev-b's head/segment, and apply "from-b-2".
    let before_gets = store.get_call_count();
    app_a.run().await.unwrap();
    let after_gets = store.get_call_count();
    assert!(
        after_gets - before_gets > 1,
        "expected manifest missing known peer to trigger fallback scan instead of single manifest GET"
    );
    {
        let unified_a = sona_sqlite::SqliteUnifiedConfigAdapter::new(
            Arc::clone(&db_a),
            Arc::new(RepositoryClock),
        );
        assert_eq!(
            unified_a
                .load_portable()
                .unwrap()
                .text_processing
                .polish_keywords,
            "from-b-2"
        );
    }
}

#[tokio::test]
async fn etag_less_existing_object_triggers_option_b_protocol_or_skip() {
    struct NoEtagStore(Arc<MemoryStore>);

    #[async_trait]
    impl SyncObjectStore for NoEtagStore {
        async fn probe(&self) -> Result<SyncObjectStoreCapabilities, SyncError> {
            self.0.probe().await
        }
        async fn list(
            &self,
            prefix: &SyncObjectPrefix,
            continuation: Option<&str>,
        ) -> Result<SyncListPage, SyncError> {
            let mut page = self.0.list(prefix, continuation).await?;
            for item in &mut page.objects {
                item.etag = None;
            }
            Ok(page)
        }
        async fn get(&self, key: &SyncObjectKey) -> Result<Option<SyncObject>, SyncError> {
            let mut obj = self.0.get(key).await?;
            if let Some(ref mut inner) = obj {
                inner.metadata.etag = None;
            }
            Ok(obj)
        }
        async fn get_if_modified(
            &self,
            key: &SyncObjectKey,
            if_none_match_etag: Option<&str>,
        ) -> Result<SyncConditionalGetResult, SyncError> {
            match self.0.get_if_modified(key, if_none_match_etag).await? {
                SyncConditionalGetResult::Found(mut obj) => {
                    obj.metadata.etag = None;
                    Ok(SyncConditionalGetResult::Found(obj))
                }
                other => Ok(other),
            }
        }
        async fn put_if_absent(
            &self,
            key: &SyncObjectKey,
            bytes: sona_core::sync::Bytes,
        ) -> Result<SyncPutResult, SyncError> {
            self.0.put_if_absent(key, bytes).await
        }
        async fn compare_and_swap(
            &self,
            key: &SyncObjectKey,
            expected_etag: Option<&str>,
            bytes: sona_core::sync::Bytes,
        ) -> Result<SyncPutResult, SyncError> {
            self.0.compare_and_swap(key, expected_etag, bytes).await
        }
        async fn delete(
            &self,
            key: &SyncObjectKey,
            expected_etag: Option<&str>,
        ) -> Result<SyncDeleteResult, SyncError> {
            self.0.delete(key, expected_etag).await
        }
    }

    struct WrapperProviderFactory(Arc<NoEtagStore>);
    #[async_trait]
    impl SyncProviderFactory for WrapperProviderFactory {
        fn provider_id(&self) -> &str {
            "test"
        }

        fn credential_secret_key(&self, vault_id: &str) -> String {
            format!("test-password:{vault_id}")
        }

        async fn prepare(
            &self,
            configuration: serde_json::Value,
        ) -> Result<SyncProvider, SyncError> {
            Ok(SyncProvider {
                descriptor: sona_core::sync::SyncProviderDescriptor {
                    id: "test".to_string(),
                    display_name: "Test".to_string(),
                },
                store: self.0.clone(),
                persisted_configuration: serde_json::json!({}),
                credential: configuration["password"]
                    .as_str()
                    .unwrap()
                    .as_bytes()
                    .to_vec(),
            })
        }

        async fn restore(
            &self,
            persisted_configuration: serde_json::Value,
            credential: Vec<u8>,
        ) -> Result<SyncProvider, SyncError> {
            Ok(SyncProvider {
                descriptor: sona_core::sync::SyncProviderDescriptor {
                    id: "test".to_string(),
                    display_name: "Test".to_string(),
                },
                store: self.0.clone(),
                persisted_configuration,
                credential,
            })
        }
    }

    let raw_store = Arc::new(MemoryStore::default());
    let no_etag_store = Arc::new(NoEtagStore(Arc::clone(&raw_store)));
    let providers = SyncProviderRegistry::new([
        Arc::new(WrapperProviderFactory(no_etag_store)) as Arc<dyn SyncProviderFactory>
    ]);
    let provider_input = SyncProviderInput {
        provider_id: "test".to_string(),
        configuration: serde_json::json!({
            "serverUrl": "https://dav.example.com/",
            "remoteRoot": "Sona",
            "username": "alice",
            "password": "provider-secret-password",
        }),
    };

    let app = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        providers.clone(),
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-a"])),
    );
    app.create_with_scope(
        provider_input.clone(),
        Some("vault-no-etag".to_string()),
        SyncScopeConfig::from_preset(SyncPresetV1::Standard),
        TEST_MASTER_PASSWORD,
        false,
    )
    .await
    .unwrap();

    let app_b = SyncApplication::new(
        Arc::new(MemoryConfigStore::default()),
        Arc::new(sqlite_sync_repository_factory(Arc::new(
            Database::open_in_memory().unwrap(),
        ))),
        providers,
        Arc::new(MemorySecretStore::default()),
        Arc::new(FixedEnvironment::new(["dev-b"])),
    );
    app_b
        .join_with_scope(
            provider_input,
            "vault-no-etag",
            TEST_MASTER_PASSWORD,
            Some(SyncScopeConfig::from_preset(SyncPresetV1::Standard)),
        )
        .await
        .unwrap();

    // Syncing twice when manifest/head exist without ETags skips blind overwrites cleanly.
    app.run().await.unwrap();
    app_b.run().await.unwrap();
    app.run().await.unwrap();

    // Removing an existing device whose head/profile lacks an ETag fails fast with Protocol error.
    let err = app.remove_device("dev-b").await.unwrap_err();
    assert!(
        err.to_string().contains("did not provide an ETag"),
        "unexpected error: {err}"
    );
}
