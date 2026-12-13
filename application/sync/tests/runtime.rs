use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::json;
use sona_core::sync::{
    Bytes, HybridLogicalClock, StoredCredentialEnvelope, SyncCausalContext, SyncDeleteResult,
    SyncDeviceCursor, SyncEntityKey, SyncEntityKind, SyncError, SyncListPage, SyncLocalRepository,
    SyncLocalRuntimeState, SyncObject, SyncObjectKey, SyncObjectMetadata, SyncObjectPrefix,
    SyncObjectStore, SyncObjectStoreCapabilities, SyncOperation, SyncOperationKind, SyncPresetV1,
    SyncPublishedCheckpoint, SyncPublishedSegment, SyncPutResult, SyncRemoteApplyResult,
    SyncRemoteSegment, SyncScopeConfig, SyncVersion,
};
use sona_sync::{CreatedVault, SyncRuntime, create_vault, load_remote_state_for_join};

type MemoryObjects = Arc<Mutex<BTreeMap<String, (Vec<u8>, String)>>>;

#[derive(Clone, Default)]
struct MemoryStore {
    objects: MemoryObjects,
    fail_after_create_once: Arc<Mutex<bool>>,
    omit_etags: Arc<AtomicBool>,
    list_call_count: Arc<AtomicUsize>,
}

impl MemoryStore {
    fn object_count(&self) -> usize {
        self.objects
            .lock()
            .unwrap()
            .keys()
            .filter(|key| !key.ends_with("/head.sync"))
            .count()
    }

    fn list_call_count(&self) -> usize {
        self.list_call_count.load(Ordering::SeqCst)
    }

    fn fail_next_put_after_create(&self) {
        *self.fail_after_create_once.lock().unwrap() = true;
    }

    fn omit_etags(&self) {
        self.omit_etags.store(true, Ordering::SeqCst);
    }

    fn remove_segments_for_sequence(&self, sequence: u64) {
        let marker = format!("/segments/{sequence:020}-");
        self.objects
            .lock()
            .unwrap()
            .retain(|key, _| !key.contains(&marker));
    }

    fn object_with_path_fragment(&self, fragment: &str) -> (String, Vec<u8>) {
        self.objects
            .lock()
            .unwrap()
            .iter()
            .find(|(key, _)| key.contains(fragment))
            .map(|(key, (bytes, _))| (key.clone(), bytes.clone()))
            .expect("matching object should exist")
    }

    fn keys(&self) -> Vec<String> {
        self.objects.lock().unwrap().keys().cloned().collect()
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
        self.list_call_count.fetch_add(1, Ordering::SeqCst);
        let objects = self
            .objects
            .lock()
            .unwrap()
            .iter()
            .filter(|(key, _)| key.starts_with(prefix.as_str()))
            .map(|(key, (bytes, etag))| SyncObjectMetadata {
                key: SyncObjectKey::parse(key.clone()).unwrap(),
                etag: (!self.omit_etags.load(Ordering::SeqCst)).then(|| etag.clone()),
                size: bytes.len() as u64,
                modified_at: None,
            })
            .collect();
        Ok(SyncListPage {
            objects,
            continuation: None,
            server_time_ms: None,
        })
    }

    async fn get(&self, key: &SyncObjectKey) -> Result<Option<SyncObject>, SyncError> {
        Ok(self
            .objects
            .lock()
            .unwrap()
            .get(key.as_str())
            .map(|(bytes, etag)| SyncObject {
                metadata: SyncObjectMetadata {
                    key: key.clone(),
                    etag: (!self.omit_etags.load(Ordering::SeqCst)).then(|| etag.clone()),
                    size: bytes.len() as u64,
                    modified_at: None,
                },
                bytes: Bytes::from(bytes.clone()),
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
        objects.insert(key.to_string(), (bytes.to_vec(), etag.clone()));
        if std::mem::take(&mut *self.fail_after_create_once.lock().unwrap()) {
            return Err(SyncError::ObjectStore(
                "simulated response loss after create".to_string(),
            ));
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
        let Some((_, current_etag)) = objects.get(key.as_str()) else {
            return Ok(SyncPutResult::Conflict { current_etag: None });
        };
        if expected_etag != Some(current_etag.as_str()) {
            return Ok(SyncPutResult::Conflict {
                current_etag: Some(current_etag.clone()),
            });
        }
        let next_etag = format!("etag-{}", objects.len() + bytes.len());
        objects.insert(key.to_string(), (bytes.to_vec(), next_etag.clone()));
        Ok(SyncPutResult::Created {
            etag: Some(next_etag),
        })
    }

    async fn delete(
        &self,
        key: &SyncObjectKey,
        expected_etag: Option<&str>,
    ) -> Result<SyncDeleteResult, SyncError> {
        let mut objects = self.objects.lock().unwrap();
        let Some((_, current_etag)) = objects.get(key.as_str()) else {
            return Ok(SyncDeleteResult::NotFound);
        };
        if expected_etag.is_some_and(|expected| expected != current_etag) {
            return Ok(SyncDeleteResult::Conflict {
                current_etag: Some(current_etag.clone()),
            });
        }
        objects.remove(key.as_str());
        Ok(SyncDeleteResult::Deleted)
    }
}

struct FakeLocalRepository {
    inner: Mutex<FakeLocalState>,
}

struct FakeLocalState {
    runtime: SyncLocalRuntimeState,
    pending: Vec<SyncOperation>,
    checkpoint_operations: Vec<SyncOperation>,
    published_checkpoints: Vec<SyncPublishedCheckpoint>,
    applied: Vec<SyncOperation>,
    last_pruned_observed: Option<BTreeMap<String, u64>>,
}

impl FakeLocalRepository {
    fn new(device_id: &str, pending: Vec<SyncOperation>) -> Self {
        Self {
            inner: Mutex::new(FakeLocalState {
                runtime: SyncLocalRuntimeState {
                    vault_id: "vault-a".to_string(),
                    device_id: device_id.to_string(),
                    preset: SyncPresetV1::Standard,
                    scope: SyncScopeConfig::from_preset(SyncPresetV1::Standard),
                    next_sequence: 1,
                    previous_cipher_hash: None,
                    remote_cursors: BTreeMap::new(),
                    operations_since_checkpoint: 0,
                    bytes_since_checkpoint: 0,
                    checkpoint_required: false,
                    last_checkpoint_sequence: None,
                },
                checkpoint_operations: pending.clone(),
                pending,
                published_checkpoints: Vec::new(),
                applied: Vec::new(),
                last_pruned_observed: None,
            }),
        }
    }

    fn applied_operations(&self) -> Vec<SyncOperation> {
        self.inner.lock().unwrap().applied.clone()
    }

    fn set_checkpoint_progress(&self, operations: u64, bytes: u64) {
        let mut inner = self.inner.lock().unwrap();
        inner.runtime.operations_since_checkpoint = operations;
        inner.runtime.bytes_since_checkpoint = bytes;
    }

    fn published_checkpoint_count(&self) -> usize {
        self.inner.lock().unwrap().published_checkpoints.len()
    }

    fn require_checkpoint(&self) {
        self.inner.lock().unwrap().runtime.checkpoint_required = true;
    }

    fn add_pending(&self, operation: SyncOperation) {
        let mut inner = self.inner.lock().unwrap();
        inner.pending.push(operation.clone());
        inner.checkpoint_operations.push(operation);
    }

    fn last_pruned_observed(&self) -> Option<BTreeMap<String, u64>> {
        self.inner.lock().unwrap().last_pruned_observed.clone()
    }
}

impl SyncLocalRepository for FakeLocalRepository {
    fn load_runtime_state(&self) -> Result<SyncLocalRuntimeState, SyncError> {
        Ok(self.inner.lock().unwrap().runtime.clone())
    }

    fn load_pending_operations(
        &self,
        _preset: SyncPresetV1,
        maximum_operations: usize,
        _maximum_bytes: usize,
    ) -> Result<Vec<SyncOperation>, SyncError> {
        Ok(self
            .inner
            .lock()
            .unwrap()
            .pending
            .iter()
            .take(maximum_operations)
            .cloned()
            .collect())
    }

    fn mark_segment_published(&self, published: &SyncPublishedSegment) -> Result<(), SyncError> {
        let mut inner = self.inner.lock().unwrap();
        let operation_ids = published
            .operations
            .iter()
            .map(|operation| operation.operation_id.as_str())
            .collect::<Vec<_>>();
        inner
            .pending
            .retain(|operation| !operation_ids.contains(&operation.operation_id.as_str()));
        for published_operation in &published.operations {
            if let Some(checkpoint_operation) = inner
                .checkpoint_operations
                .iter_mut()
                .find(|operation| operation.operation_id == published_operation.operation_id)
            {
                *checkpoint_operation = published_operation.clone();
            }
        }
        inner.runtime.next_sequence = published.sequence + 1;
        inner.runtime.previous_cipher_hash = Some(published.cipher_hash.clone());
        inner.runtime.operations_since_checkpoint += published.operations.len() as u64;
        inner.runtime.bytes_since_checkpoint += published.encrypted_bytes;
        Ok(())
    }

    fn load_checkpoint_operations(&self) -> Result<Vec<SyncOperation>, SyncError> {
        Ok(self.inner.lock().unwrap().checkpoint_operations.clone())
    }

    fn mark_checkpoint_published(
        &self,
        checkpoint: &SyncPublishedCheckpoint,
    ) -> Result<(), SyncError> {
        let mut inner = self.inner.lock().unwrap();
        inner.published_checkpoints.push(checkpoint.clone());
        inner.runtime.operations_since_checkpoint = 0;
        inner.runtime.bytes_since_checkpoint = 0;
        inner.runtime.last_checkpoint_sequence = Some(checkpoint.sequence);
        Ok(())
    }

    fn apply_remote_segment(
        &self,
        segment: &SyncRemoteSegment,
    ) -> Result<SyncRemoteApplyResult, SyncError> {
        let mut inner = self.inner.lock().unwrap();
        inner.applied.extend(segment.operations.iter().cloned());
        inner.runtime.remote_cursors.insert(
            segment.device_id.clone(),
            SyncDeviceCursor {
                sequence: segment.sequence,
                cipher_hash: segment.cipher_hash.clone(),
            },
        );
        Ok(SyncRemoteApplyResult {
            applied_operation_count: segment.operations.len() as u64,
            conflict_count: 0,
        })
    }

    fn validate_preset_change(
        &self,
        _preset: SyncPresetV1,
        _confirm_shrink: bool,
    ) -> Result<(), SyncError> {
        Ok(())
    }

    fn change_preset(&self, preset: SyncPresetV1, _confirm_shrink: bool) -> Result<(), SyncError> {
        self.inner.lock().unwrap().runtime.preset = preset;
        Ok(())
    }

    fn update_scope(&self, scope: &SyncScopeConfig) -> Result<(), SyncError> {
        self.inner.lock().unwrap().runtime.scope = *scope;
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

    fn prune_expired_tombstones(
        &self,
        _cutoff_ms: u64,
        active_device_cursors: &BTreeMap<String, u64>,
    ) -> Result<u64, SyncError> {
        self.inner.lock().unwrap().last_pruned_observed = Some(active_device_cursors.clone());
        Ok(0)
    }
}

fn operation() -> SyncOperation {
    operation_with("op-a", "device-a", 1, "Shared project")
}

fn operation_with(
    operation_id: &str,
    device_id: &str,
    source_sequence: u64,
    value: &str,
) -> SyncOperation {
    SyncOperation {
        operation_id: operation_id.to_string(),
        source_device_id: device_id.to_string(),
        source_sequence,
        causal_context: SyncCausalContext::default(),
        version: SyncVersion {
            clock: HybridLogicalClock {
                physical_ms: 10,
                logical: 0,
            },
            device_id: device_id.to_string(),
            operation_id: operation_id.to_string(),
        },
        entity: SyncEntityKey {
            kind: SyncEntityKind::Project,
            id: "project-a".to_string(),
        },
        kind: SyncOperationKind::SetField {
            field: "name".to_string(),
            value: json!(value),
        },
    }
}
fn test_created_vault() -> CreatedVault {
    create_vault(
        "vault-a",
        SyncPresetV1::Standard,
        "test-sync-password",
        false,
    )
    .unwrap()
}

#[tokio::test]
async fn two_devices_exchange_incremental_segments_without_provider_specific_logic() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let device_a = FakeLocalRepository::new("device-a", vec![operation()]);
    let device_b = FakeLocalRepository::new("device-b", Vec::new());

    let pushed = SyncRuntime::new(&device_a, &store, created.vault_key.as_slice())
        .run_at(100)
        .await
        .unwrap();
    assert_eq!(pushed.pushed_segment_count, 1);
    assert_eq!(pushed.published_operation_count, 1);
    assert_eq!(store.object_count(), 1);

    let pulled = SyncRuntime::new(&device_b, &store, created.vault_key.as_slice())
        .run_at(200)
        .await
        .unwrap();
    assert_eq!(pulled.pulled_segment_count, 1);
    assert_eq!(pulled.applied_operation_count, 1);
    assert_eq!(device_b.applied_operations(), vec![operation()]);

    let idempotent = SyncRuntime::new(&device_b, &store, created.vault_key.as_slice())
        .run_at(300)
        .await
        .unwrap();
    assert_eq!(idempotent.pulled_segment_count, 0);
    assert_eq!(device_b.applied_operations(), vec![operation()]);
}

#[tokio::test]
async fn runtime_publishes_a_checkpoint_when_the_operation_threshold_is_reached() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let device = FakeLocalRepository::new("device-a", vec![operation()]);
    device.set_checkpoint_progress(999, 0);

    let result = SyncRuntime::new(&device, &store, created.vault_key.as_slice())
        .run_at(100)
        .await
        .unwrap();

    assert!(result.checkpoint_published);
    assert_eq!(device.published_checkpoint_count(), 1);
    assert_eq!(store.object_count(), 2);
}

#[tokio::test]
async fn runtime_publishes_the_initial_checkpoint_below_the_regular_threshold() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let device = FakeLocalRepository::new("device-a", vec![operation()]);
    device.require_checkpoint();

    let result = SyncRuntime::new(&device, &store, created.vault_key.as_slice())
        .run_at(100)
        .await
        .unwrap();

    assert!(result.checkpoint_published);
    assert_eq!(device.published_checkpoint_count(), 1);
}

#[tokio::test]
async fn checkpoint_stream_rejects_late_causal_errors_before_publication_and_round_trips() {
    let store = MemoryStore::default();
    let device = FakeLocalRepository::new("device-a", Vec::new());
    let first = operation_with("first", "device-a", 1, &"a".repeat(70_000));
    let second = operation_with("second", "device-a", 2, "second");
    {
        let mut inner = device.inner.lock().unwrap();
        inner.runtime.next_sequence = 2;
        inner.runtime.previous_cipher_hash = Some("hash-1".to_owned());
        inner.runtime.checkpoint_required = true;
        inner.checkpoint_operations = vec![first.clone(), second.clone()];
    }
    let key = [8; 32];
    let runtime = SyncRuntime::new(&device, &store, &key);
    for invalid in [second, operation_with("other", "unseen", 1, "other")] {
        device.inner.lock().unwrap().checkpoint_operations[1] = invalid;
        assert!(
            matches!(runtime.run_at(100).await, Err(SyncError::Protocol(msg)) if msg.contains("causal context"))
        );
        assert_eq!(store.object_count(), 0);
        assert_eq!(device.published_checkpoint_count(), 0);
    }
    let last = operation_with("last", "device-a", 1, "last");
    device.inner.lock().unwrap().checkpoint_operations[1] = last.clone();
    assert!(runtime.run_at(200).await.unwrap().checkpoint_published);
    let (_, bytes) = store.object_with_path_fragment("/checkpoints/");
    let decoded: sona_sync::SyncCheckpointV1 = sona_sync::open_json(
        &key,
        b"sona-sync/v2/vault-a/devices/device-a/checkpoints/00000000000000000001",
        &bytes,
    )
    .unwrap();
    decoded.validate().unwrap();
    assert_eq!(decoded.operations, [first, last]);
    assert_eq!(decoded.created_at_ms, 200);
    assert_eq!(decoded.covered_segment_cipher_hash, "hash-1");
}

#[tokio::test]
async fn legacy_checkpoint_replay_orders_parents_and_rolls_back_late_invalid_json_and_causality() {
    use sha2::{Digest, Sha256};
    use sona_core::sync::SYNC_PROTOCOL_VERSION;
    use sona_sqlite::{Database, SqliteSyncRepository};
    let db = Arc::new(Database::open_in_memory().unwrap());
    let repo = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        Arc::new(CheckpointClock),
        "vault-a",
        "device-b",
        SyncPresetV1::Content,
    )
    .unwrap();
    let op = |id: &str, kind, entity: &str, field: &str| {
        let mut op = operation_with(id, "device-a", 1, id);
        op.entity = SyncEntityKey {
            kind,
            id: entity.to_owned(),
        };
        op.kind = SyncOperationKind::SetField {
            field: field.to_owned(),
            value: json!(id),
        };
        op
    };
    let checkpoint = sona_sync::SyncCheckpointV1 {
        protocol_version: SYNC_PROTOCOL_VERSION,
        vault_id: "vault-a".into(),
        device_id: "device-a".into(),
        sequence: 1,
        covered_segment_cipher_hash: "hash-1".into(),
        created_at_ms: 100,
        causal_context: SyncCausalContext::default(),
        operations: vec![
            op("first", SyncEntityKind::TranscriptSegment, "h::a", "text"),
            op(
                "second",
                SyncEntityKind::TranscriptSegment,
                "other::b",
                "text",
            ),
            op("third", SyncEntityKind::TranscriptSegment, "h::c", "text"),
            op("parent", SyncEntityKind::HistoryItem, "h", "title"),
            op(
                "other-parent",
                SyncEntityKind::HistoryItem,
                "other",
                "title",
            ),
        ],
    };
    let key = [9; 32];
    for case in ["malformed", "unobserved", "valid"] {
        let mut wire = json!(checkpoint);
        match case {
            "malformed" => wire["operations"][2]["version"] = json!(false),
            "unobserved" => wire["operations"][2]["sourceSequence"] = json!(2),
            _ => {}
        }
        let bytes = sona_sync::seal_json(
            &key,
            b"sona-sync/v2/vault-a/devices/device-a/checkpoints/00000000000000000001",
            &wire,
        )
        .unwrap();
        let object = sona_sync::checkpoint_object_key(
            "vault-a",
            "device-a",
            1,
            &hex::encode(Sha256::digest(&bytes)),
        )
        .unwrap();
        let store = MemoryStore::default();
        store.put_if_absent(&object, bytes.into()).await.unwrap();
        let result = SyncRuntime::new(&repo, &store, &key)
            .run_pull_only_at(200)
            .await;
        match case {
            "malformed" => assert!(matches!(result, Err(SyncError::Crypto(_))), "{result:?}"),
            "unobserved" => assert!(matches!(result, Err(SyncError::Protocol(_))), "{result:?}"),
            _ => assert_eq!(result.unwrap().applied_operation_count, 5),
        }
        let count = db
            .with_connection(|conn| {
                Ok(
                    conn.query_row("SELECT COUNT(*) FROM history_items", [], |r| {
                        r.get::<_, i64>(0)
                    })?,
                )
            })
            .unwrap();
        if case != "valid" {
            assert_eq!(count, 0);
            assert!(repo.load_runtime_state().unwrap().remote_cursors.is_empty());
        } else {
            assert_eq!(count, 2);
            let search = db
                .with_connection(|conn| {
                    Ok(conn.query_row(
                        "SELECT search_content FROM history_items WHERE id='h'",
                        [],
                        |r| r.get::<_, String>(0),
                    )?)
                })
                .unwrap();
            assert_eq!(search, "first third");
            assert_eq!(
                repo.load_runtime_state().unwrap().remote_cursors["device-a"].sequence,
                1
            );
        }
    }
}

#[tokio::test]
async fn retry_after_an_ambiguous_upload_reuses_the_same_immutable_object() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    store.fail_next_put_after_create();
    let device = FakeLocalRepository::new(
        "device-a",
        vec![operation_with("op-retry", "device-a", 0, "retry")],
    );
    let runtime = SyncRuntime::new(&device, &store, created.vault_key.as_slice());

    assert!(runtime.run_at(100).await.is_err());
    assert_eq!(store.object_count(), 1);

    let retried = runtime.run_at(200).await.unwrap();
    assert_eq!(retried.pushed_segment_count, 1);
    assert_eq!(store.object_count(), 1);
}

#[tokio::test]
async fn published_operations_use_their_segment_sequence() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let device = FakeLocalRepository::new(
        "device-a",
        vec![operation_with("op-sequence", "device-a", 0, "sequenced")],
    );

    SyncRuntime::new(&device, &store, created.vault_key.as_slice())
        .run_at(100)
        .await
        .unwrap();

    let (_, bytes) = store.object_with_path_fragment("/segments/");
    let segment: sona_sync::SyncSegmentV1 = sona_sync::open_json(
        created.vault_key.as_slice(),
        b"sona-sync/v2/vault-a/devices/device-a/segments/00000000000000000001",
        &bytes,
    )
    .unwrap();
    assert_eq!(segment.operations[0].source_sequence, 1);
}

#[tokio::test]
async fn a_new_device_recovers_from_a_checkpoint_after_covered_segments_are_removed() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let device_a = FakeLocalRepository::new("device-a", vec![operation()]);
    device_a.set_checkpoint_progress(999, 0);

    SyncRuntime::new(&device_a, &store, created.vault_key.as_slice())
        .run_at(100)
        .await
        .unwrap();
    store.remove_segments_for_sequence(1);
    device_a.add_pending(operation_with("op-tail", "device-a", 2, "tail"));
    SyncRuntime::new(&device_a, &store, created.vault_key.as_slice())
        .run_at(200)
        .await
        .unwrap();

    let device_b = FakeLocalRepository::new("device-b", Vec::new());
    let joined = SyncRuntime::new(&device_b, &store, created.vault_key.as_slice())
        .run_at(300)
        .await
        .unwrap();

    assert_eq!(joined.pulled_checkpoint_count, 1);
    assert_eq!(joined.pulled_segment_count, 1);
    assert_eq!(joined.applied_operation_count, 2);
    assert_eq!(device_b.applied_operations().len(), 2);
}

#[tokio::test]
async fn join_preview_loader_returns_checkpoint_and_tail_without_applying_them() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let device = FakeLocalRepository::new("device-a", vec![operation()]);
    device.set_checkpoint_progress(999, 0);

    SyncRuntime::new(&device, &store, created.vault_key.as_slice())
        .run_at(100)
        .await
        .unwrap();
    store.remove_segments_for_sequence(1);
    device.add_pending(operation_with("op-tail", "device-a", 0, "tail"));
    SyncRuntime::new(&device, &store, created.vault_key.as_slice())
        .run_at(200)
        .await
        .unwrap();

    let batches = load_remote_state_for_join(&store, "vault-a", created.vault_key.as_slice())
        .await
        .unwrap();

    assert_eq!(batches.len(), 2);
    assert_eq!(batches[0].sequence, 1);
    assert_eq!(batches[1].sequence, 2);
    assert_eq!(
        batches
            .iter()
            .map(|batch| batch.operations.len())
            .sum::<usize>(),
        2
    );
    assert_eq!(device.applied_operations(), Vec::<SyncOperation>::new());
}

#[tokio::test]
async fn garbage_collection_keeps_two_checkpoints_and_only_recent_or_uncovered_segments() {
    const DAY_MS: u64 = 24 * 60 * 60 * 1_000;

    let created = test_created_vault();
    let store = MemoryStore::default();
    let device = FakeLocalRepository::new("device-a", vec![operation()]);
    device.set_checkpoint_progress(999, 0);
    SyncRuntime::new(&device, &store, created.vault_key.as_slice())
        .run_at(DAY_MS)
        .await
        .unwrap();

    device.add_pending(operation_with("op-2", "device-a", 0, "second"));
    device.set_checkpoint_progress(999, 0);
    SyncRuntime::new(&device, &store, created.vault_key.as_slice())
        .run_at(2 * DAY_MS)
        .await
        .unwrap();

    device.add_pending(operation_with("op-3", "device-a", 0, "third"));
    device.set_checkpoint_progress(999, 0);
    SyncRuntime::new(&device, &store, created.vault_key.as_slice())
        .run_at(33 * DAY_MS)
        .await
        .unwrap();

    let keys = store.keys();
    assert_eq!(
        keys.iter()
            .filter(|key| key.contains("/checkpoints/"))
            .count(),
        2
    );
    assert_eq!(
        keys.iter().filter(|key| key.contains("/segments/")).count(),
        1
    );
    assert!(
        keys.iter()
            .any(|key| key.contains("/segments/00000000000000000003-"))
    );
}

#[tokio::test]
async fn garbage_collection_skips_objects_without_etags() {
    const DAY_MS: u64 = 24 * 60 * 60 * 1_000;

    let created = test_created_vault();
    let store = MemoryStore::default();
    let device = FakeLocalRepository::new("device-a", vec![operation()]);
    device.set_checkpoint_progress(999, 0);
    SyncRuntime::new(&device, &store, created.vault_key.as_slice())
        .run_at(DAY_MS)
        .await
        .unwrap();

    device.add_pending(operation_with("op-2", "device-a", 0, "second"));
    device.set_checkpoint_progress(999, 0);
    SyncRuntime::new(&device, &store, created.vault_key.as_slice())
        .run_at(2 * DAY_MS)
        .await
        .unwrap();

    store.omit_etags();
    device.add_pending(operation_with("op-3", "device-a", 0, "third"));
    device.set_checkpoint_progress(999, 0);
    SyncRuntime::new(&device, &store, created.vault_key.as_slice())
        .run_at(33 * DAY_MS)
        .await
        .unwrap();

    let keys = store.keys();
    assert_eq!(
        keys.iter()
            .filter(|key| key.contains("/checkpoints/"))
            .count(),
        3
    );
    assert_eq!(
        keys.iter().filter(|key| key.contains("/segments/")).count(),
        3
    );
}

#[tokio::test]
async fn runtime_sync_cycle_issues_a_single_remote_list_call() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let device = FakeLocalRepository::new(
        "device-a",
        vec![operation_with("op-1", "device-a", 0, "first")],
    );

    let result = SyncRuntime::new(&device, &store, created.vault_key.as_slice())
        .run_at(100)
        .await
        .unwrap();

    assert_eq!(result.pushed_segment_count, 1);
    assert_eq!(
        store.list_call_count(),
        1,
        "A single sync run must consolidate remote list calls to 1"
    );
}

#[tokio::test]
async fn runtime_drains_more_than_256_pending_operations_in_a_single_cycle() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let pending: Vec<SyncOperation> = (0..300)
        .map(|idx| operation_with(&format!("op-{idx}"), "device-a", 0, &format!("val-{idx}")))
        .collect();
    let device = FakeLocalRepository::new("device-a", pending);

    let result = SyncRuntime::new(&device, &store, created.vault_key.as_slice())
        .run_at(100)
        .await
        .unwrap();

    assert_eq!(result.pushed_segment_count, 2);
    assert_eq!(result.published_operation_count, 300);
    assert_eq!(store.list_call_count(), 1);
    assert!(
        device
            .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn require_checkpoint_without_new_segments_skips_republishing_same_sequence() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let device = FakeLocalRepository::new("device-a", vec![operation()]);
    device.require_checkpoint();

    let first = SyncRuntime::new(&device, &store, created.vault_key.as_slice())
        .run_at(100)
        .await
        .unwrap();
    assert!(first.checkpoint_published);
    assert_eq!(device.published_checkpoint_count(), 1);

    // Simulate update_scope setting checkpoint_required=true with no new segments pushed.
    device.require_checkpoint();
    device
        .update_scope(&SyncScopeConfig::from_preset(SyncPresetV1::Content))
        .unwrap();
    let second = SyncRuntime::new(&device, &store, created.vault_key.as_slice())
        .run_at(200)
        .await
        .unwrap();
    assert!(!second.checkpoint_published);
    assert_eq!(device.published_checkpoint_count(), 1);
}

#[tokio::test]
async fn head_sync_skips_redundant_device_listing_for_idle_peers() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let device_a = FakeLocalRepository::new("device-a", vec![operation()]);
    let device_b = FakeLocalRepository::new("device-b", Vec::new());

    // device-a pushes segment 1 and writes device-a/head.sync.
    SyncRuntime::new(&device_a, &store, created.vault_key.as_slice())
        .run_at(100)
        .await
        .unwrap();

    // device-b syncs once: lists devices/ (1) + device-a/ (1) + checks head -> pulls segment 1.
    let first = SyncRuntime::new(&device_b, &store, created.vault_key.as_slice())
        .run_at(200)
        .await
        .unwrap();
    assert_eq!(first.pulled_segment_count, 1);

    let list_calls_before_idle = store.list_call_count();
    // Next idle run on device-b: reads device-a/head.sync (seq=1 <= cursor=1), so NO per-device
    // list call is needed beyond the single top-level prefix discovery!
    let second = SyncRuntime::new(&device_b, &store, created.vault_key.as_slice())
        .run_at(300)
        .await
        .unwrap();
    assert_eq!(second.pulled_segment_count, 0);
    assert_eq!(
        store.list_call_count() - list_calls_before_idle,
        1,
        "Idle peer discovery must only issue 1 prefix scan when remote head.sync shows no new data"
    );
}

#[tokio::test]
async fn head_sync_self_heals_when_stale_after_prior_head_write_failure() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let repo_a = FakeLocalRepository::new(
        "device-a",
        vec![operation_with("op-1", "device-a", 1, "v1")],
    );
    SyncRuntime::new(&repo_a, &store, &created.vault_key)
        .run_at(1_000)
        .await
        .unwrap();

    let (head_key, stale_head) = store
        .objects
        .lock()
        .unwrap()
        .iter()
        .find(|(key, _)| key.ends_with("/devices/device-a/head.sync"))
        .map(|(key, value)| (key.clone(), value.clone()))
        .unwrap();

    // device-b observes seq=1 first so its cursor is at 1.
    let repo_b = FakeLocalRepository::new("device-b", Vec::new());
    SyncRuntime::new(&repo_b, &store, &created.vault_key)
        .run_at(1_500)
        .await
        .unwrap();
    assert_eq!(repo_b.applied_operations().len(), 1);

    repo_a.add_pending(operation_with("op-2", "device-a", 2, "v2"));
    SyncRuntime::new(&repo_a, &store, &created.vault_key)
        .run_at(2_000)
        .await
        .unwrap();

    // Simulate a previous cycle where segment 2 succeeded locally & remotely, but head.sync stayed at seq 1.
    store
        .objects
        .lock()
        .unwrap()
        .insert(head_key.to_string(), stale_head.clone());

    // Because head.sync still claims seq=1, device-b skips device-a and stays at 1 op.
    SyncRuntime::new(&repo_b, &store, &created.vault_key)
        .run_at(2_500)
        .await
        .unwrap();
    assert_eq!(repo_b.applied_operations().len(), 1);

    // Next cycle on device-a has 0 pending ops (state_changed == false), yet must heal stale head.sync.
    SyncRuntime::new(&repo_a, &store, &created.vault_key)
        .run_at(3_000)
        .await
        .unwrap();

    let healed_head = store
        .objects
        .lock()
        .unwrap()
        .get(&head_key)
        .unwrap()
        .clone();
    assert_ne!(healed_head.1, stale_head.1);

    // Now device-b sees updated head.sync (seq=2) and pulls op-2.
    SyncRuntime::new(&repo_b, &store, &created.vault_key)
        .run_at(4_000)
        .await
        .unwrap();
    let applied_ids = repo_b
        .applied_operations()
        .into_iter()
        .map(|op| op.operation_id)
        .collect::<Vec<_>>();
    assert_eq!(applied_ids, vec!["op-1", "op-2"]);
}

#[tokio::test]
async fn find_existing_segment_recovers_after_crash_even_with_newer_local_edits() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let op1 = operation_with("op-1", "device-a", 1, "first");
    let op2 = operation_with("op-2", "device-a", 2, "second");

    // Simulate seq=1 uploaded remotely just before a local crash (before mark_segment_published committed).
    let pre_crash_repo = FakeLocalRepository::new("device-a", vec![op1.clone()]);
    SyncRuntime::new(&pre_crash_repo, &store, &created.vault_key)
        .run_at(1_000)
        .await
        .unwrap();

    // After restart, device-a still has next_sequence=1, op1 still in outbox, PLUS a newer edit op2.
    let recovered_repo = FakeLocalRepository::new("device-a", vec![op1, op2]);
    let summary = SyncRuntime::new(&recovered_repo, &store, &created.vault_key)
        .run_at(2_000)
        .await
        .unwrap();

    assert_eq!(summary.published_operation_count, 2);
    assert_eq!(
        recovered_repo.load_runtime_state().unwrap().next_sequence,
        3
    );
    assert!(
        recovered_repo
            .load_pending_operations(SyncPresetV1::Standard, 256, usize::MAX)
            .unwrap()
            .is_empty()
    );

    let repo_b = FakeLocalRepository::new("device-b", Vec::new());
    SyncRuntime::new(&repo_b, &store, &created.vault_key)
        .run_at(3_000)
        .await
        .unwrap();
    let applied_ids = repo_b
        .applied_operations()
        .into_iter()
        .map(|op| op.operation_id)
        .collect::<Vec<_>>();
    assert_eq!(applied_ids, vec!["op-1", "op-2"]);
}

#[tokio::test]
async fn pull_remote_segments_chunks_more_than_64_segments() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let repo_b = FakeLocalRepository::new("device-b", Vec::new());

    for seq in 1..=70u64 {
        repo_b.add_pending(operation_with(
            &format!("op-{seq}"),
            "device-b",
            seq,
            &format!("value-{seq}"),
        ));
        SyncRuntime::new(&repo_b, &store, &created.vault_key)
            .run_at(1_000 + seq * 10)
            .await
            .unwrap();
    }

    let repo_a = FakeLocalRepository::new("device-a", Vec::new());
    let summary = SyncRuntime::new(&repo_a, &store, &created.vault_key)
        .run_at(10_000)
        .await
        .unwrap();

    assert_eq!(summary.pulled_segment_count, 70);
    assert_eq!(repo_a.applied_operations().len(), 70);
    assert_eq!(
        repo_a
            .load_runtime_state()
            .unwrap()
            .remote_cursors
            .get("device-b")
            .map(|cursor| cursor.sequence),
        Some(70)
    );
}

#[tokio::test]
async fn publish_checkpoint_rejects_objects_exceeding_max_remote_object_bytes() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let repo_a = FakeLocalRepository::new("device-a", Vec::new());
    {
        let mut inner = repo_a.inner.lock().unwrap();
        inner.runtime.next_sequence = 4;
        inner.runtime.previous_cipher_hash = Some("hash-3".to_string());
    }
    repo_a.require_checkpoint();

    // Generate incompressible base64 strings (~38 MiB each * 3 = ~114 MiB JSON -> >72 MiB compressed).
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for idx in 0..3u64 {
        let mut raw = vec![0u8; 38 * 1024 * 1024];
        let mut state: u64 =
            0x9e37_79b9_7f4a_7c15u64 ^ (idx + 1).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        for byte in &mut raw {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *byte = ALPHABET[(state as usize) & 63];
        }
        let text = String::from_utf8(raw).unwrap();
        let mut op = operation_with(&format!("big-op-{idx}"), "device-a", idx + 1, "");
        op.kind = SyncOperationKind::SetField {
            field: "name".to_string(),
            value: json!(text),
        };
        repo_a.inner.lock().unwrap().checkpoint_operations.push(op);
    }

    let err = SyncRuntime::new(&repo_a, &store, &created.vault_key)
        .run_at(2_000)
        .await
        .unwrap_err();
    assert!(
        matches!(err, SyncError::Protocol(_) | SyncError::Crypto(_)),
        "expected oversized checkpoint rejection, got: {err:?}"
    );
    assert_eq!(store.object_count(), 0);
}

struct DisappearingSegmentStore {
    inner: MemoryStore,
}

#[async_trait]
impl SyncObjectStore for DisappearingSegmentStore {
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

    async fn list_child_prefixes(
        &self,
        prefix: &SyncObjectPrefix,
    ) -> Result<sona_core::sync::SyncChildPrefixList, SyncError> {
        self.inner.list_child_prefixes(prefix).await
    }

    async fn get(&self, key: &SyncObjectKey) -> Result<Option<SyncObject>, SyncError> {
        if key.as_str().contains("/segments/") {
            return Ok(None);
        }
        self.inner.get(key).await
    }

    async fn put_if_absent(
        &self,
        key: &SyncObjectKey,
        bytes: Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        self.inner.put_if_absent(key, bytes).await
    }

    async fn compare_and_swap(
        &self,
        key: &SyncObjectKey,
        expected_etag: Option<&str>,
        bytes: Bytes,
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
async fn pull_remote_segments_returns_transient_conflict_when_segment_disappears() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let repo_b =
        FakeLocalRepository::new("device-b", vec![operation_with("op-1", "device-b", 1, "b")]);
    SyncRuntime::new(&repo_b, &store, &created.vault_key)
        .run_at(1_000)
        .await
        .unwrap();

    let disappearing_store = DisappearingSegmentStore { inner: store };
    let repo_a = FakeLocalRepository::new("device-a", Vec::new());
    let err = SyncRuntime::new(&repo_a, &disappearing_store, &created.vault_key)
        .run_at(2_000)
        .await
        .unwrap_err();
    assert!(matches!(err, SyncError::TransientConflict(_)));
}

#[tokio::test]
async fn manifest_fast_path_checkpoint_fetches_peer_heads_before_pruning_tombstones() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let repo_a = FakeLocalRepository::new("device-a", vec![operation()]);
    let repo_b = FakeLocalRepository::new("device-b", Vec::new());

    // Initial v4 sync from device-a and device-b to populate manifest.sync.
    let (_, manifest_a) = SyncRuntime::new(&repo_a, &store, created.vault_key.as_slice())
        .run_with_manifest_at(100, None, None, true)
        .await
        .unwrap();
    let _ = SyncRuntime::new(&repo_b, &store, created.vault_key.as_slice())
        .run_with_manifest_at(200, None, None, true)
        .await
        .unwrap();

    // Sync device-a once more so its cached manifest lists device-b and has no remote changes.
    let (_, manifest_a) = SyncRuntime::new(&repo_a, &store, created.vault_key.as_slice())
        .run_with_manifest_at(300, None, manifest_a, true)
        .await
        .unwrap();

    // Trigger checkpoint threshold (1000 ops) on device-a via a newly queued local operation AFTER
    // fast-path discovery check (`operations_since_checkpoint` starts at 999).
    repo_a.set_checkpoint_progress(999, 0);
    repo_a.add_pending(operation_with("op-a-2", "device-a", 0, "Updated"));

    let far_future_ms = 100 * 24 * 60 * 60 * 1_000;
    let (res, _) = SyncRuntime::new(&repo_a, &store, created.vault_key.as_slice())
        .run_with_manifest_at(far_future_ms, None, manifest_a, true)
        .await
        .unwrap();
    assert!(res.checkpoint_published);

    let observed = repo_a
        .last_pruned_observed()
        .expect("checkpoint should invoke tombstone pruning");
    assert!(
        observed.contains_key("device-a") && observed.contains_key("device-b"),
        "manifest fast-path must still populate peer head observations before pruning: {observed:?}"
    );
}

#[tokio::test]
async fn manifest_not_modified_still_updates_when_local_manifest_entry_is_stale() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let repo_a = FakeLocalRepository::new("device-a", vec![operation()]);

    // Device-a pushes op-1 with manifest enabled -> publishes manifest.sync with etag.
    let (_, manifest_a) = SyncRuntime::new(&repo_a, &store, created.vault_key.as_slice())
        .run_with_manifest_at(100, None, None, true)
        .await
        .unwrap();
    let mut stale_cached = manifest_a.expect("manifest should be created");
    // Simulate a cached manifest whose local entry does not match local state while the ETag still
    // matches remote (causing get_if_modified -> NotModified with no pending local publish).
    stale_cached.manifest.devices.remove("device-a");

    let (_, repaired_manifest) = SyncRuntime::new(&repo_a, &store, created.vault_key.as_slice())
        .run_with_manifest_at(300, None, Some(stale_cached), true)
        .await
        .unwrap();
    let repaired_entry = repaired_manifest
        .expect("repaired manifest")
        .manifest
        .devices
        .get("device-a")
        .cloned()
        .expect("device-a should be repaired in manifest even after NotModified");
    assert_eq!(repaired_entry.latest_segment_sequence, Some(1));
}

struct ConflictingManifestStore {
    inner: MemoryStore,
}

#[async_trait]
impl SyncObjectStore for ConflictingManifestStore {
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

    async fn list_child_prefixes(
        &self,
        prefix: &SyncObjectPrefix,
    ) -> Result<sona_core::sync::SyncChildPrefixList, SyncError> {
        self.inner.list_child_prefixes(prefix).await
    }

    async fn get(&self, key: &SyncObjectKey) -> Result<Option<SyncObject>, SyncError> {
        self.inner.get(key).await
    }

    async fn put_if_absent(
        &self,
        key: &SyncObjectKey,
        bytes: Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        if key.as_str().ends_with("/manifest.sync") {
            return Ok(SyncPutResult::AlreadyExists {
                etag: Some("stale-manifest-etag".to_string()),
            });
        }
        self.inner.put_if_absent(key, bytes).await
    }

    async fn compare_and_swap(
        &self,
        key: &SyncObjectKey,
        expected_etag: Option<&str>,
        bytes: Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        if key.as_str().ends_with("/manifest.sync") {
            return Ok(SyncPutResult::Conflict {
                current_etag: Some("concurrent-manifest-etag".to_string()),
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
async fn manifest_cas_conflict_exhaustion_returns_transient_conflict() {
    let created = test_created_vault();
    let store = ConflictingManifestStore {
        inner: MemoryStore::default(),
    };
    let repo_a = FakeLocalRepository::new("device-a", vec![operation()]);

    let err = SyncRuntime::new(&repo_a, &store, created.vault_key.as_slice())
        .run_with_manifest_at(100, None, None, true)
        .await
        .expect_err("exhausted manifest CAS retries must surface TransientConflict");
    assert!(matches!(err, SyncError::TransientConflict(_)));
}

#[tokio::test]
async fn manifest_fast_path_checkpoint_discovers_non_manifest_peers_before_pruning() {
    let created = test_created_vault();
    let store = MemoryStore::default();
    let repo_a = FakeLocalRepository::new("device-a", vec![operation()]);
    let repo_b = FakeLocalRepository::new("device-b", Vec::new());
    let repo_c = FakeLocalRepository::new("device-c", Vec::new());

    // Device A and B populate manifest.sync.
    let (_, manifest_a) = SyncRuntime::new(&repo_a, &store, created.vault_key.as_slice())
        .run_with_manifest_at(100, None, None, true)
        .await
        .unwrap();
    let _ = SyncRuntime::new(&repo_b, &store, created.vault_key.as_slice())
        .run_with_manifest_at(200, None, None, true)
        .await
        .unwrap();
    let (_, manifest_a) = SyncRuntime::new(&repo_a, &store, created.vault_key.as_slice())
        .run_with_manifest_at(250, None, manifest_a, true)
        .await
        .unwrap();

    // Device C syncs without updating manifest.sync, so it exists under devices/ but is absent
    // from Device A's cached manifest.
    SyncRuntime::new(&repo_c, &store, created.vault_key.as_slice())
        .run_at(260)
        .await
        .unwrap();

    repo_a.set_checkpoint_progress(999, 0);
    repo_a.add_pending(operation_with("op-a-2", "device-a", 0, "Updated"));

    let far_future_ms = 100 * 24 * 60 * 60 * 1_000;
    let (res, _) = SyncRuntime::new(&repo_a, &store, created.vault_key.as_slice())
        .run_with_manifest_at(far_future_ms, None, manifest_a, true)
        .await
        .unwrap();
    assert!(res.checkpoint_published);

    let observed = repo_a
        .last_pruned_observed()
        .expect("checkpoint should invoke tombstone pruning");
    assert!(
        observed.contains_key("device-a")
            && observed.contains_key("device-b")
            && observed.contains_key("device-c"),
        "fast-path pruning must discover peers absent from manifest.sync: {observed:?}"
    );
}

#[tokio::test]
#[ignore = "manual disk-backed checkpoint publication, including compression but no network"]
async fn measure_sqlite_checkpoint_publication() {
    measure_checkpoint(false).await;
}

#[tokio::test]
#[ignore = "manual disk-backed checkpoint replay, including decompression but no network"]
async fn measure_sqlite_checkpoint_pull() {
    measure_checkpoint(true).await;
}

struct CheckpointClock;
impl sona_core::ports::time::ClockPort for CheckpointClock {
    fn now_ms(&self) -> Result<u64, sona_core::ports::time::ClockError> {
        Ok(1_000)
    }
}

async fn measure_checkpoint(pull: bool) {
    use sona_sqlite::{Database, SqliteSyncRepository};
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(dir.path()).unwrap());
    let repo = SqliteSyncRepository::initialize(
        Arc::clone(&db),
        Arc::new(CheckpointClock),
        "vault-a",
        "device-a",
        SyncPresetV1::Content,
    )
    .unwrap();
    let mut bytes = 0;
    db.with_rw_transaction(|tx| {
        tx.execute_batch("DELETE FROM sync_outbox; DELETE FROM sync_entity_versions;
            UPDATE sync_state SET next_sequence=2, previous_cipher_hash='hash-1', checkpoint_required=1;")?;
        let mut insert = tx.prepare("INSERT INTO sync_entity_versions(entity_kind,entity_id,field_name,operation_json,published) VALUES (?1,?2,?3,?4,1)")?;
        let mut emit = |kind, id: &str, field: &str, value| -> Result<(), sona_sqlite::DatabaseError> {
            let mut op = operation_with(&format!("{id}-{field}"), "device-a", 1, "");
            op.entity = SyncEntityKey { kind, id: id.to_owned() };
            op.kind = SyncOperationKind::SetField { field: field.to_owned(), value };
            let json = serde_json::to_string(&op)?;
            bytes += json.len();
            insert.execute([serde_json::to_string(&kind)?.as_str(),id,field,&json])?;
            Ok(())
        };
        for i in 0..64 {
            let history = format!("h{i}");
            let mut segments = Vec::new();
            for j in 0..200 {
                let id = format!("{history}::s{j}");
                let text = format!("Meeting {i} item {j}: a sample about speech recognition.");
                let timing = json!({"start":j,"end":j+1,"isFinal":true,
                    "tokens":["Meeting","sample","about","speech","recognition"],
                    "timestamps":[j,j,j,j,j],"timing":{"level":"token","source":"model",
                    "units":(0..6).map(|k|json!({"text":format!("word{k}"),"start":j,"end":j+1})).collect::<Vec<_>>()}});
                let mut segment = timing.clone();
                segment["text"] = json!(text);
                segment["id"] = json!(format!("s{j}"));
                segments.push(segment);
                emit(SyncEntityKind::TranscriptSegment,&id,"timing",timing)?;
                emit(SyncEntityKind::TranscriptSegment,&id,"text",json!(text))?;
            }
            emit(SyncEntityKind::HistoryItem,&history,"title",json!(history))?;
            for k in 0..2 {
                emit(SyncEntityKind::TranscriptSnapshot,&format!("{history}::rev{k}"),"document",json!(segments))?;
            }
        }
        Ok(())
    }).unwrap();
    let store = MemoryStore::default();
    let start = std::time::Instant::now();
    let result = SyncRuntime::new(&repo, &store, &[7; 32])
        .run_at(2_000)
        .await
        .unwrap();
    let elapsed = start.elapsed();
    assert!(result.checkpoint_published);
    let (_, envelope) = store.object_with_path_fragment("/checkpoints/");
    println!(
        "operations={} json_bytes={bytes} sealed_bytes={} publish={elapsed:?}",
        64 * 403,
        envelope.len()
    );
    if pull {
        let target = tempfile::tempdir().unwrap();
        let receiver = SqliteSyncRepository::initialize(
            Arc::new(Database::open(target.path()).unwrap()),
            Arc::new(CheckpointClock),
            "vault-a",
            "device-b",
            SyncPresetV1::Content,
        )
        .unwrap();
        let start = std::time::Instant::now();
        let result = SyncRuntime::new(&receiver, &store, &[7; 32])
            .run_pull_only_at(3_000)
            .await
            .unwrap();
        println!(
            "pull={:?} applied={}",
            start.elapsed(),
            result.applied_operation_count
        );
        assert_eq!(result.pulled_checkpoint_count, 1);
        assert_eq!(result.applied_operation_count, 64 * 403);
    }
}
