use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bytes::Bytes;
use sona_core::config::{SpeakerProfileRecord, SpeakerProfileSampleRecord};
use sona_core::ports::time::{ClockError, ClockPort};
use sona_core::sync::{
    MAX_SYNC_SPEAKER_SAMPLE_BYTES, SyncDeleteResult, SyncError, SyncListPage, SyncObject,
    SyncObjectKey, SyncObjectMetadata, SyncObjectPrefix, SyncObjectStore,
    SyncObjectStoreCapabilities, SyncPresetV1, SyncPutResult, SyncScopeConfig, SyncSecretStore,
};
use sona_sqlite::{Database, SqliteConfigStore, SqliteSyncRepositoryFactory};
use sona_sync::{
    JsonFileSyncConfigStore, LocalFsSpeakerSampleStore, SPEAKER_SAMPLE_BLOB_RETENTION_MS,
    SyncApplication, SyncApplicationEnvironment, SyncProvider, SyncProviderFactory,
    SyncProviderInput, SyncProviderRegistry, create_remote_vault,
};

const MASTER_PASSWORD: &str = "voiceprint-sync-test-pw";

struct MutableClock(AtomicU64);

impl MutableClock {
    fn new(now_ms: u64) -> Self {
        Self(AtomicU64::new(now_ms))
    }
    fn set(&self, now_ms: u64) {
        self.0.store(now_ms, Ordering::SeqCst);
    }
}

impl ClockPort for MutableClock {
    fn now_ms(&self) -> Result<u64, ClockError> {
        Ok(self.0.load(Ordering::SeqCst))
    }
}

struct MutableEnv(Arc<MutableClock>);

impl SyncApplicationEnvironment for MutableEnv {
    fn now_ms(&self) -> u64 {
        self.0.0.load(Ordering::SeqCst)
    }

    fn next_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }

    fn jitter(&self) -> u32 {
        500_000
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

#[derive(Default)]
struct MemoryObjectStore {
    objects: Mutex<BTreeMap<String, (Vec<u8>, String)>>,
    fail_blob_get: AtomicBool,
    blob_put_count: AtomicUsize,
}

impl MemoryObjectStore {
    fn blob_keys(&self) -> Vec<String> {
        self.objects
            .lock()
            .unwrap()
            .keys()
            .filter(|k| k.contains("/blobs/speaker-samples/"))
            .cloned()
            .collect()
    }
}

#[async_trait]
impl SyncObjectStore for MemoryObjectStore {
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

    async fn head(&self, key: &SyncObjectKey) -> Result<Option<SyncObjectMetadata>, SyncError> {
        let objects = self.objects.lock().unwrap();
        Ok(objects
            .get(key.as_str())
            .map(|(bytes, etag)| SyncObjectMetadata {
                key: key.clone(),
                etag: Some(etag.clone()),
                size: bytes.len() as u64,
                modified_at: None,
            }))
    }

    async fn get(&self, key: &SyncObjectKey) -> Result<Option<SyncObject>, SyncError> {
        if self.fail_blob_get.load(Ordering::SeqCst)
            && key.as_str().contains("/blobs/speaker-samples/")
        {
            return Err(SyncError::ObjectStore(
                "transient blob get error".to_string(),
            ));
        }
        let objects = self.objects.lock().unwrap();
        Ok(objects.get(key.as_str()).map(|(bytes, etag)| SyncObject {
            metadata: SyncObjectMetadata {
                key: key.clone(),
                etag: Some(etag.clone()),
                size: bytes.len() as u64,
                modified_at: None,
            },
            bytes: Bytes::copy_from_slice(bytes),
        }))
    }

    async fn put_if_absent(
        &self,
        key: &SyncObjectKey,
        bytes: Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        let mut objects = self.objects.lock().unwrap();
        if let Some((_, etag)) = objects.get(key.as_str()) {
            return Ok(SyncPutResult::AlreadyExists {
                etag: Some(etag.clone()),
            });
        }
        let etag = format!("etag-{}", objects.len() + 1);
        objects.insert(key.as_str().to_string(), (bytes.to_vec(), etag.clone()));
        if key.as_str().contains("/blobs/speaker-samples/") {
            self.blob_put_count.fetch_add(1, Ordering::SeqCst);
        }
        Ok(SyncPutResult::Created { etag: Some(etag) })
    }

    async fn compare_and_swap(
        &self,
        key: &SyncObjectKey,
        expected_etag: Option<&str>,
        bytes: Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        let mut objects = self.objects.lock().unwrap();
        let current = objects.get(key.as_str()).map(|(_, etag)| etag.clone());
        if current.as_deref() != expected_etag {
            return Ok(SyncPutResult::Conflict {
                current_etag: current,
            });
        }
        let etag = format!("etag-{}", objects.len() + 1);
        objects.insert(key.as_str().to_string(), (bytes.to_vec(), etag.clone()));
        Ok(SyncPutResult::Created { etag: Some(etag) })
    }

    async fn delete(
        &self,
        key: &SyncObjectKey,
        _expected_etag: Option<&str>,
    ) -> Result<SyncDeleteResult, SyncError> {
        let mut objects = self.objects.lock().unwrap();
        if objects.remove(key.as_str()).is_some() {
            Ok(SyncDeleteResult::Deleted)
        } else {
            Ok(SyncDeleteResult::NotFound)
        }
    }
}

struct MemoryProviderFactory(Arc<MemoryObjectStore>);

#[async_trait]
impl SyncProviderFactory for MemoryProviderFactory {
    fn provider_id(&self) -> &str {
        "memory"
    }

    fn credential_secret_key(&self, vault_id: &str) -> String {
        format!("memory-cred:{vault_id}")
    }

    async fn prepare(&self, _configuration: serde_json::Value) -> Result<SyncProvider, SyncError> {
        Ok(SyncProvider {
            descriptor: sona_core::sync::SyncProviderDescriptor {
                id: "memory".to_string(),
                display_name: "Memory".to_string(),
            },
            store: self.0.clone(),
            persisted_configuration: serde_json::json!({}),
            credential: Vec::new(),
        })
    }

    async fn restore(
        &self,
        _configuration: serde_json::Value,
        credential: Vec<u8>,
    ) -> Result<SyncProvider, SyncError> {
        Ok(SyncProvider {
            descriptor: sona_core::sync::SyncProviderDescriptor {
                id: "memory".to_string(),
                display_name: "Memory".to_string(),
            },
            store: self.0.clone(),
            persisted_configuration: serde_json::json!({}),
            credential,
        })
    }
}

struct DeviceHarness {
    dir: tempfile::TempDir,
    config_store: SqliteConfigStore,
    app: SyncApplication,
}

impl DeviceHarness {
    fn new(remote: Arc<MemoryObjectStore>, clock: Arc<MutableClock>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(dir.path()).unwrap());
        let config_store = SqliteConfigStore::new(Arc::clone(&db));
        let app = SyncApplication::new(
            Arc::new(JsonFileSyncConfigStore::new(dir.path().join("sync.json"))),
            Arc::new(SqliteSyncRepositoryFactory::new(
                Arc::clone(&db),
                clock.clone(),
            )),
            SyncProviderRegistry::new([
                Arc::new(MemoryProviderFactory(remote)) as Arc<dyn SyncProviderFactory>
            ]),
            Arc::new(MemorySecretStore::default()),
            Arc::new(MutableEnv(clock)),
        )
        .with_speaker_sample_store(Arc::new(LocalFsSpeakerSampleStore::new(dir.path())));
        Self {
            dir,
            config_store,
            app,
        }
    }

    fn write_sample(&self, profile_id: &str, sample_id: &str, bytes: &[u8]) -> String {
        let dir = self.dir.path().join("speaker-profiles").join(profile_id);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{sample_id}.wav"));
        std::fs::write(&path, bytes).unwrap();
        path.to_string_lossy().into_owned()
    }
}

fn provider_input() -> SyncProviderInput {
    SyncProviderInput {
        provider_id: "memory".to_string(),
        configuration: serde_json::json!({}),
    }
}

#[tokio::test]
async fn voiceprint_samples_sync_dedup_retry_delete_and_gc_across_devices() {
    let clock = Arc::new(MutableClock::new(100_000));
    let remote = Arc::new(MemoryObjectStore::default());
    create_remote_vault(
        remote.as_ref(),
        "vault-vp",
        SyncPresetV1::Standard,
        MASTER_PASSWORD,
        false,
    )
    .await
    .unwrap();

    let dev_a = DeviceHarness::new(Arc::clone(&remote), Arc::clone(&clock));
    let dev_b = DeviceHarness::new(Arc::clone(&remote), Arc::clone(&clock));
    let scope = SyncScopeConfig::from_preset(SyncPresetV1::Standard);

    dev_a
        .app
        .join_with_scope(provider_input(), "vault-vp", MASTER_PASSWORD, Some(scope))
        .await
        .unwrap();
    dev_b
        .app
        .join_with_scope(provider_input(), "vault-vp", MASTER_PASSWORD, Some(scope))
        .await
        .unwrap();

    // Create two samples with identical bytes (tests content-addressed dedup) + one oversize sample (skipped).
    let wav_bytes = b"RIFF-fake-wav-content-for-sync-test-1234567890".repeat(16);
    let path_1 = dev_a.write_sample("prof-alice", "samp-1", &wav_bytes);
    let path_2 = dev_a.write_sample("prof-alice", "samp-2", &wav_bytes);
    let oversize_bytes = vec![0u8; MAX_SYNC_SPEAKER_SAMPLE_BYTES + 1];
    let path_big = dev_a.write_sample("prof-alice", "samp-big", &oversize_bytes);

    dev_a
        .config_store
        .replace_speaker_profiles(
            &[SpeakerProfileRecord {
                id: "prof-alice".to_string(),
                name: "Alice".to_string(),
                enabled: true,
                scope: "global".to_string(),
                project_ids: vec![],
                samples: vec![
                    SpeakerProfileSampleRecord {
                        id: "samp-1".to_string(),
                        file_path: path_1,
                        source_name: "clip1.wav".to_string(),
                        duration_seconds: 5.0,
                    },
                    SpeakerProfileSampleRecord {
                        id: "samp-2".to_string(),
                        file_path: path_2,
                        source_name: "clip2.wav".to_string(),
                        duration_seconds: 5.0,
                    },
                    SpeakerProfileSampleRecord {
                        id: "samp-big".to_string(),
                        file_path: path_big,
                        source_name: "huge.wav".to_string(),
                        duration_seconds: 600.0,
                    },
                ],
            }],
            100_000,
        )
        .unwrap();

    // Sync A: uploads exactly ONE deduplicated encrypted blob; skips oversize sample.
    dev_a.app.run().await.unwrap();
    assert_eq!(remote.blob_put_count.load(Ordering::SeqCst), 1);
    assert_eq!(remote.blob_keys().len(), 1);

    // Sync B with transient blob download failure: metadata syncs, WAV download fails non-fatally.
    remote.fail_blob_get.store(true, Ordering::SeqCst);
    dev_b.app.run().await.unwrap();
    let profiles_b = dev_b.config_store.load_speaker_profiles().unwrap();
    assert_eq!(profiles_b.len(), 1);
    assert_eq!(profiles_b[0].samples.len(), 2);
    assert!(profiles_b[0].samples.iter().all(|s| s.file_path.is_empty()));

    // Next sync B succeeds and materializes both WAV files with exact content.
    remote.fail_blob_get.store(false, Ordering::SeqCst);
    dev_b.app.run().await.unwrap();
    let profiles_b = dev_b.config_store.load_speaker_profiles().unwrap();
    for sample in &profiles_b[0].samples {
        assert!(!sample.file_path.is_empty());
        assert_eq!(std::fs::read(&sample.file_path).unwrap(), wav_bytes);
    }

    // Delete all samples on Device A -> propagates to Device B and deletes local WAV files.
    clock.set(200_000);
    dev_a
        .config_store
        .replace_speaker_profiles(
            &[SpeakerProfileRecord {
                id: "prof-alice".to_string(),
                name: "Alice".to_string(),
                enabled: true,
                scope: "global".to_string(),
                project_ids: vec![],
                samples: vec![],
            }],
            200_000,
        )
        .unwrap();
    dev_a.app.run().await.unwrap();
    // Inside 30-day grace period, remote blob MUST remain.
    assert_eq!(remote.blob_keys().len(), 1);

    dev_b.app.run().await.unwrap();
    assert!(
        dev_b.config_store.load_speaker_profiles().unwrap()[0]
            .samples
            .is_empty()
    );
    for sample in &profiles_b[0].samples {
        assert!(!std::path::Path::new(&sample.file_path).exists());
    }

    // Advance clock past 30-day grace period -> GC deletes unreferenced remote blob.
    clock.set(200_000 + SPEAKER_SAMPLE_BLOB_RETENTION_MS + 1_000);
    dev_a.app.run().await.unwrap();
    assert!(remote.blob_keys().is_empty());

    // Re-importing the exact same WAV bytes on Device B (whose local sync_speaker_blobs still
    // had uploaded_at_ms set before GC) must re-verify remote existence and re-upload the blob.
    let reimport_ts = 200_000 + SPEAKER_SAMPLE_BLOB_RETENTION_MS + 2_000;
    clock.set(reimport_ts);
    let path_reimport = dev_b.write_sample("prof-alice", "samp-reimport", &wav_bytes);
    dev_b
        .config_store
        .replace_speaker_profiles(
            &[SpeakerProfileRecord {
                id: "prof-alice".to_string(),
                name: "Alice".to_string(),
                enabled: true,
                scope: "global".to_string(),
                project_ids: vec![],
                samples: vec![SpeakerProfileSampleRecord {
                    id: "samp-reimport".to_string(),
                    file_path: path_reimport,
                    source_name: "reimport.wav".to_string(),
                    duration_seconds: 5.0,
                }],
            }],
            reimport_ts as i64,
        )
        .unwrap();
    dev_b.app.run().await.unwrap();
    assert_eq!(remote.blob_keys().len(), 1);
    assert_eq!(remote.blob_put_count.load(Ordering::SeqCst), 2);

    dev_a.app.run().await.unwrap();
    let profiles_a = dev_a.config_store.load_speaker_profiles().unwrap();
    assert_eq!(profiles_a[0].samples.len(), 1);
    assert_eq!(
        std::fs::read(&profiles_a[0].samples[0].file_path).unwrap(),
        wav_bytes
    );
}
