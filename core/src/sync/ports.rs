use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
pub use bytes::Bytes;
use serde::{Deserialize, Serialize};

use super::{
    SyncError, SyncObjectKey, SyncObjectPrefix, SyncOperation, SyncPresetV1, SyncScopeConfig,
    SyncedCredentialPayload,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncObjectMetadata {
    pub key: SyncObjectKey,
    pub etag: Option<String>,
    pub size: u64,
    pub modified_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncObject {
    pub metadata: SyncObjectMetadata,
    pub bytes: Bytes,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncConditionalGetResult {
    NotModified,
    NotFound,
    Found(SyncObject),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyncProviderRateLimitHint {
    pub min_poll_interval_ms: u64,
    pub recommended_poll_interval_ms: u64,
    pub max_concurrent_requests: usize,
}

impl Default for SyncProviderRateLimitHint {
    fn default() -> Self {
        Self {
            min_poll_interval_ms: 30_000,
            recommended_poll_interval_ms: 60_000,
            max_concurrent_requests: 4,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncObjectStoreCapabilities {
    pub conditional_create: bool,
    pub compare_and_swap: bool,
    pub delete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncListPage {
    pub objects: Vec<SyncObjectMetadata>,
    pub continuation: Option<String>,
    pub server_time_ms: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncChildPrefixList {
    pub prefixes: Vec<String>,
    pub server_time_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncPutResult {
    Created { etag: Option<String> },
    AlreadyExists { etag: Option<String> },
    Conflict { current_etag: Option<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncDeleteResult {
    Deleted,
    NotFound,
    Conflict { current_etag: Option<String> },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncDeviceCursor {
    pub sequence: u64,
    pub cipher_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncLocalRuntimeState {
    pub vault_id: String,
    pub device_id: String,
    pub preset: SyncPresetV1,
    pub scope: SyncScopeConfig,
    pub next_sequence: u64,
    pub previous_cipher_hash: Option<String>,
    pub remote_cursors: BTreeMap<String, SyncDeviceCursor>,
    pub operations_since_checkpoint: u64,
    pub bytes_since_checkpoint: u64,
    pub checkpoint_required: bool,
    pub last_checkpoint_sequence: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SyncPublishedSegment {
    pub sequence: u64,
    pub cipher_hash: String,
    pub operations: Vec<SyncOperation>,
    pub encrypted_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncPublishedCheckpoint {
    pub sequence: u64,
    pub cipher_hash: String,
    pub encrypted_bytes: u64,
    pub created_at_ms: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SyncRemoteSegment {
    pub device_id: String,
    pub sequence: u64,
    pub cipher_hash: String,
    pub operations: Vec<SyncOperation>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncRemoteApplyResult {
    pub applied_operation_count: u64,
    pub conflict_count: u64,
}

#[async_trait]
pub trait SyncObjectStore: Send + Sync {
    async fn probe(&self) -> Result<SyncObjectStoreCapabilities, SyncError>;
    async fn list(
        &self,
        prefix: &SyncObjectPrefix,
        continuation: Option<&str>,
    ) -> Result<SyncListPage, SyncError>;
    async fn list_child_prefixes(
        &self,
        prefix: &SyncObjectPrefix,
    ) -> Result<SyncChildPrefixList, SyncError> {
        let prefix_str = prefix.as_str().trim_end_matches('/');
        let mut children = std::collections::BTreeSet::new();
        let mut continuation = None;
        let mut server_time_ms = None;
        loop {
            let page = self.list(prefix, continuation.as_deref()).await?;
            if server_time_ms.is_none() {
                server_time_ms = page.server_time_ms;
            }
            for obj in page.objects {
                let key = obj.key.as_str();
                let rest = if prefix_str.is_empty() {
                    key
                } else if let Some(stripped) = key
                    .strip_prefix(prefix_str)
                    .and_then(|s| s.strip_prefix('/'))
                {
                    stripped
                } else {
                    continue;
                };
                if let Some((child, _)) = rest.split_once('/')
                    && !child.is_empty()
                {
                    children.insert(child.to_string());
                }
            }
            match page.continuation {
                Some(next) if !next.is_empty() => continuation = Some(next),
                _ => break,
            }
        }
        Ok(SyncChildPrefixList {
            prefixes: children.into_iter().collect(),
            server_time_ms,
        })
    }
    async fn head(&self, key: &SyncObjectKey) -> Result<Option<SyncObjectMetadata>, SyncError> {
        Ok(self.get(key).await?.map(|obj| obj.metadata))
    }
    async fn get(&self, key: &SyncObjectKey) -> Result<Option<SyncObject>, SyncError>;
    async fn get_if_modified(
        &self,
        key: &SyncObjectKey,
        if_none_match: Option<&str>,
    ) -> Result<SyncConditionalGetResult, SyncError> {
        if let Some(expected_etag) = if_none_match
            && let Some(meta) = self.head(key).await?
            && meta.etag.as_deref() == Some(expected_etag)
        {
            return Ok(SyncConditionalGetResult::NotModified);
        }
        match self.get(key).await? {
            Some(object) => Ok(SyncConditionalGetResult::Found(object)),
            None => Ok(SyncConditionalGetResult::NotFound),
        }
    }
    fn rate_limit_hint(&self) -> SyncProviderRateLimitHint {
        SyncProviderRateLimitHint::default()
    }
    async fn put_if_absent(
        &self,
        key: &SyncObjectKey,
        bytes: Bytes,
    ) -> Result<SyncPutResult, SyncError>;
    async fn compare_and_swap(
        &self,
        key: &SyncObjectKey,
        expected_etag: Option<&str>,
        bytes: Bytes,
    ) -> Result<SyncPutResult, SyncError>;
    async fn delete(
        &self,
        key: &SyncObjectKey,
        expected_etag: Option<&str>,
    ) -> Result<SyncDeleteResult, SyncError>;
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalCredentialRecord {
    pub entity_id: String,
    pub payload: SyncedCredentialPayload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredCredentialEnvelope {
    pub entity_id: String,
    pub envelope: Option<String>,
    pub deleted: bool,
    pub applied_to_domain: bool,
    pub updated_at_ms: u64,
}

#[async_trait]
pub trait SyncCredentialStorePort: Send + Sync {
    fn supports_multiple_credentials_per_category(
        &self,
        _category: super::CredentialCategory,
    ) -> bool {
        true
    }
    async fn list_local_credentials(&self) -> Result<Vec<LocalCredentialRecord>, SyncError>;
    /// Lists readable local credentials along with any entity IDs whose rows failed
    /// decryption so sync can isolate broken rows without aborting or emitting deletes.
    async fn list_local_credentials_lenient(
        &self,
    ) -> Result<(Vec<LocalCredentialRecord>, Vec<String>), SyncError> {
        Ok((self.list_local_credentials().await?, Vec::new()))
    }
    /// Applies a decrypted remote credential record to the local domain store.
    ///
    /// Returns `Ok(true)` if the credential is now reflected in the local domain
    /// store (either updated or already matching), or `Ok(false)` if the local
    /// platform/domain intentionally ignored or could not materialize it.
    async fn upsert_local_credential(
        &self,
        record: &LocalCredentialRecord,
    ) -> Result<bool, SyncError>;
    async fn delete_local_credential(&self, entity_id: &str) -> Result<(), SyncError>;
}

pub trait SyncLocalRepository: Send + Sync {
    fn load_runtime_state(&self) -> Result<SyncLocalRuntimeState, SyncError>;

    fn load_pending_operations(
        &self,
        preset: SyncPresetV1,
        maximum_operations: usize,
        maximum_bytes: usize,
    ) -> Result<Vec<SyncOperation>, SyncError>;

    fn load_pending_operations_for_scope(
        &self,
        scope: &SyncScopeConfig,
        maximum_operations: usize,
        maximum_bytes: usize,
    ) -> Result<Vec<SyncOperation>, SyncError> {
        let preset = scope.matched_preset().unwrap_or(SyncPresetV1::Full);
        self.load_pending_operations(preset, maximum_operations, maximum_bytes)
    }

    fn mark_segment_published(&self, published: &SyncPublishedSegment) -> Result<(), SyncError>;

    fn load_checkpoint_operations(&self) -> Result<Vec<SyncOperation>, SyncError>;

    /// Visit published fields in replay order from a single consistent view.
    /// Stop on the first error. Visitors must not call back into the repository
    /// or perform network I/O while a read snapshot may be held.
    fn visit_checkpoint_operations(
        &self,
        visit: &mut dyn FnMut(SyncOperation) -> Result<(), SyncError>,
    ) -> Result<(), SyncError> {
        self.load_checkpoint_operations()?
            .into_iter()
            .try_for_each(visit)
    }

    fn mark_checkpoint_published(
        &self,
        checkpoint: &SyncPublishedCheckpoint,
    ) -> Result<(), SyncError>;

    fn apply_remote_segment(
        &self,
        segment: &SyncRemoteSegment,
    ) -> Result<SyncRemoteApplyResult, SyncError>;

    fn apply_remote_segment_with_scope(
        &self,
        _scope: &SyncScopeConfig,
        segment: &SyncRemoteSegment,
    ) -> Result<SyncRemoteApplyResult, SyncError> {
        self.apply_remote_segment(segment)
    }

    /// Replay dependency-ordered pages as one atomic checkpoint. Pages never
    /// split a transcript edit group. The iterator is local and synchronous;
    /// a failed page must not advance clocks, cursors, or any domain state.
    fn apply_remote_checkpoint(
        &self,
        scope: &SyncScopeConfig,
        device_id: &str,
        cursor: &SyncDeviceCursor,
        pages: &mut dyn Iterator<Item = Result<Vec<SyncOperation>, SyncError>>,
    ) -> Result<SyncRemoteApplyResult, SyncError> {
        let mut operations = Vec::new();
        for page in pages {
            operations.extend(page?);
        }
        self.apply_remote_segment_with_scope(
            scope,
            &SyncRemoteSegment {
                device_id: device_id.to_owned(),
                sequence: cursor.sequence,
                cipher_hash: cursor.cipher_hash.clone(),
                operations,
            },
        )
    }

    fn apply_remote_segments_batch(
        &self,
        scope: &SyncScopeConfig,
        segments: &[SyncRemoteSegment],
    ) -> Result<SyncRemoteApplyResult, SyncError> {
        let mut total = SyncRemoteApplyResult::default();
        for segment in segments {
            let applied = self.apply_remote_segment_with_scope(scope, segment)?;
            total.applied_operation_count += applied.applied_operation_count;
            total.conflict_count += applied.conflict_count;
        }
        Ok(total)
    }

    fn seed_local_diff_after_join(&self, _scope: &SyncScopeConfig) -> Result<u64, SyncError> {
        Ok(0)
    }

    fn prune_expired_tombstones(
        &self,
        _cutoff_ms: u64,
        _active_device_cursors: &BTreeMap<String, u64>,
    ) -> Result<u64, SyncError> {
        Ok(0)
    }

    fn validate_preset_change(
        &self,
        preset: SyncPresetV1,
        confirm_shrink: bool,
    ) -> Result<(), SyncError>;

    fn change_preset(&self, preset: SyncPresetV1, confirm_shrink: bool) -> Result<(), SyncError>;

    fn update_scope(&self, scope: &SyncScopeConfig) -> Result<(), SyncError>;

    fn load_credential_envelopes(&self) -> Result<Vec<StoredCredentialEnvelope>, SyncError>;

    fn record_credential_envelope_changes(
        &self,
        upserts: &[(String, String)],
        deletes: &[String],
        now_ms: u64,
    ) -> Result<(), SyncError>;

    /// Records credential envelope changes using per-record timestamps (falling back to `now_ms`).
    fn record_credential_envelope_changes_with_timestamps(
        &self,
        upserts: &[(String, String, u64)],
        deletes: &[String],
        now_ms: u64,
    ) -> Result<(), SyncError> {
        let plain_upserts: Vec<(String, String)> = upserts
            .iter()
            .map(|(id, env, _)| (id.clone(), env.clone()))
            .collect();
        self.record_credential_envelope_changes(&plain_upserts, deletes, now_ms)
    }

    fn mark_credential_envelopes_applied(&self, _entity_ids: &[String]) -> Result<(), SyncError> {
        Ok(())
    }

    fn mark_credential_envelopes_unapplied(&self, _entity_ids: &[String]) -> Result<(), SyncError> {
        Ok(())
    }

    fn list_speaker_samples(&self) -> Result<Vec<LocalSpeakerSampleRecord>, SyncError> {
        Ok(Vec::new())
    }

    fn update_speaker_sample_sync_meta(
        &self,
        _update: SpeakerSampleSyncMetaUpdate<'_>,
    ) -> Result<bool, SyncError> {
        Ok(false)
    }

    fn speaker_sample_matches(
        &self,
        _profile_id: &str,
        _sample_id: &str,
        _expected_file_path: &str,
        _expected_content_hash: &str,
    ) -> Result<bool, SyncError> {
        Ok(false)
    }

    fn list_pending_speaker_file_deletions(
        &self,
    ) -> Result<Vec<PendingSpeakerFileDeletion>, SyncError> {
        Ok(Vec::new())
    }

    fn ack_pending_speaker_file_deletions(&self, _ids: &[i64]) -> Result<(), SyncError> {
        Ok(())
    }

    fn is_speaker_blob_uploaded(&self, _content_hash: &str) -> Result<bool, SyncError> {
        Ok(false)
    }

    fn mark_speaker_blob_uploaded(
        &self,
        _content_hash: &str,
        _byte_size: u64,
        _now_ms: u64,
    ) -> Result<(), SyncError> {
        Ok(())
    }

    fn reconcile_speaker_blob_refs(
        &self,
        _known_remote_hashes: &[String],
        _now_ms: u64,
    ) -> Result<Vec<SpeakerSampleBlobRef>, SyncError> {
        Ok(Vec::new())
    }

    fn remove_speaker_blob_ref(&self, _content_hash: &str) -> Result<(), SyncError> {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeakerSampleSyncMetaUpdate<'a> {
    pub profile_id: &'a str,
    pub sample_id: &'a str,
    pub file_path: Option<&'a str>,
    pub content_hash: &'a str,
    pub byte_size: u64,
    pub now_ms: u64,
    pub record_outbox: bool,
    pub expected_file_path: Option<&'a str>,
    pub expected_content_hash: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LocalSpeakerSampleRecord {
    pub profile_id: String,
    pub sample_id: String,
    pub file_path: String,
    pub source_name: String,
    pub duration_seconds: f64,
    pub sort_order: u32,
    pub content_hash: String,
    pub byte_size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingSpeakerFileDeletion {
    pub id: i64,
    pub profile_id: String,
    /// `None` means delete the entire profile directory.
    pub sample_id: Option<String>,
    pub file_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeakerSampleBlobRef {
    pub content_hash: String,
    pub byte_size: u64,
    pub unreferenced_at_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeakerSampleFileMeta {
    pub byte_size: u64,
    pub modified_ns: Option<u128>,
}

pub trait SyncSpeakerSampleStorePort: Send + Sync {
    fn sample_file_exists(&self, profile_id: &str, sample_id: &str, file_path: &str) -> bool;

    fn sample_file_metadata(
        &self,
        _profile_id: &str,
        _sample_id: &str,
        _file_path: &str,
    ) -> Option<SpeakerSampleFileMeta> {
        None
    }

    fn read_sample_bytes(
        &self,
        profile_id: &str,
        sample_id: &str,
        file_path: &str,
    ) -> Result<Option<Vec<u8>>, SyncError>;

    fn write_sample_bytes_atomic(
        &self,
        profile_id: &str,
        sample_id: &str,
        bytes: &[u8],
    ) -> Result<String, SyncError>;

    fn delete_sample_file(
        &self,
        profile_id: &str,
        sample_id: &str,
        file_path: &str,
    ) -> Result<(), SyncError>;

    fn delete_profile_dir(&self, profile_id: &str) -> Result<(), SyncError>;
}

/// Application-facing repository capabilities that sit alongside the runtime
/// repository consumed by the sync engine.
pub trait SyncApplicationRepository: Send + Sync {
    fn runtime_repository(&self) -> &dyn SyncLocalRepository;

    fn is_paused(&self) -> Result<bool, SyncError>;
    fn set_paused(&self, paused: bool) -> Result<(), SyncError>;
    fn pending_operation_count(&self) -> Result<u64, SyncError>;
    fn unresolved_conflict_count(&self) -> Result<u64, SyncError>;
    fn disconnect(&self) -> Result<(), SyncError>;
    fn list_conflict_summaries(&self) -> Result<Vec<super::SyncConflictSummary>, SyncError>;
    fn get_conflict_detail(
        &self,
        conflict_id: &str,
    ) -> Result<Option<super::SyncConflictDetail>, SyncError>;
    fn resolve_conflict(
        &self,
        conflict_id: &str,
        resolution: super::SyncConflictResolution,
        resolved_at_ms: u64,
    ) -> Result<(), SyncError>;
}

/// Opens the local sync repository and owns initialization/preview operations
/// that require the adapter's underlying storage handle.
pub trait SyncRepositoryFactory: Send + Sync {
    fn open(&self) -> Result<Option<Arc<dyn SyncApplicationRepository>>, SyncError>;

    fn initialize(
        &self,
        vault_id: &str,
        device_id: &str,
        preset: SyncPresetV1,
    ) -> Result<Arc<dyn SyncApplicationRepository>, SyncError>;

    fn initialize_with_scope(
        &self,
        vault_id: &str,
        device_id: &str,
        scope: &SyncScopeConfig,
    ) -> Result<Arc<dyn SyncApplicationRepository>, SyncError> {
        let preset = scope.matched_preset().unwrap_or(SyncPresetV1::Full);
        let repository = self.initialize(vault_id, device_id, preset)?;
        repository.runtime_repository().update_scope(scope)?;
        Ok(repository)
    }

    fn initialize_for_join_with_scope(
        &self,
        vault_id: &str,
        device_id: &str,
        scope: &SyncScopeConfig,
    ) -> Result<Arc<dyn SyncApplicationRepository>, SyncError> {
        self.initialize_with_scope(vault_id, device_id, scope)
    }

    fn preview(
        &self,
        vault_id: &str,
        preview_device_id: &str,
        preset: SyncPresetV1,
        remote_segments: &[SyncRemoteSegment],
    ) -> Result<super::SyncJoinPreview, SyncError>;

    fn preview_with_scope(
        &self,
        vault_id: &str,
        preview_device_id: &str,
        scope: &SyncScopeConfig,
        remote_segments: &[SyncRemoteSegment],
    ) -> Result<super::SyncJoinPreview, SyncError> {
        let preset = scope.matched_preset().unwrap_or(SyncPresetV1::Full);
        self.preview(vault_id, preview_device_id, preset, remote_segments)
    }
}

#[async_trait]
pub trait SyncSecretStore: Send + Sync {
    async fn read_secret(&self, key: &str) -> Result<Option<Vec<u8>>, SyncError>;
    async fn write_secret(&self, key: &str, value: &[u8]) -> Result<(), SyncError>;
    async fn delete_secret(&self, key: &str) -> Result<(), SyncError>;
}
