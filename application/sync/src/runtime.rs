use std::collections::{BTreeMap, BTreeSet};

use bytes::Bytes;
use futures_util::stream::{self, StreamExt};
use sha2::{Digest, Sha256};
use sona_core::sync::{
    MAX_SYNC_CLOCK_SKEW_MS, SyncCausalContext, SyncConditionalGetResult, SyncDeleteResult,
    SyncDeviceCursor, SyncError, SyncLocalRepository, SyncLocalRuntimeState, SyncObject,
    SyncObjectKey, SyncObjectMetadata, SyncObjectPrefix, SyncObjectStore, SyncPublishedCheckpoint,
    SyncPublishedSegment, SyncPutResult, SyncRemoteSegment, SyncRunResult,
};

use crate::{
    DeviceHeadV1, MAX_CHECKPOINT_PLAINTEXT_BYTES, MAX_SEGMENT_ENCODED_BYTES,
    MAX_SEGMENT_OPERATIONS, SyncCheckpointV1, SyncSegmentV1, VaultManifestEntryV1, VaultManifestV1,
    checkpoint_object_key,
    crypto::{
        derive_device_registry_subkey, open_device_profile, open_vault_manifest,
        seal_vault_manifest,
    },
    device_head_object_key, open_device_head, open_json, open_json_with_limit,
    protocol::{device_profile_object_key, vault_manifest_object_key},
    seal_device_head, seal_json, seal_json_with_limit, segment_object_key,
    should_publish_checkpoint,
};

const SEGMENT_RETENTION_MS: u64 = 30 * 24 * 60 * 60 * 1_000;
const TOMBSTONE_RETENTION_MS: u64 = 90 * 24 * 60 * 60 * 1_000;
const MAX_SEGMENTS_PER_RUN: usize = 64;
const MAX_PULL_SEGMENTS_PER_BATCH: usize = 64;
const MAX_REMOTE_OBJECT_BYTES: usize = 72 * 1024 * 1024;

/// Downloads and validates the remote state needed to preview joining a vault.
/// The returned batches are not applied to a local repository.
pub async fn load_remote_state_for_join(
    remote: &dyn SyncObjectStore,
    vault_id: &str,
    vault_key: &[u8],
) -> Result<Vec<SyncRemoteSegment>, SyncError> {
    let prefix = SyncObjectPrefix::parse(format!("{}/devices", runtime_vault_prefix(vault_id)))?;
    let mut continuation = None;
    let mut checkpoints = BTreeMap::<String, Vec<(ParsedCheckpointKey, SyncObjectKey)>>::new();
    let mut segments = BTreeMap::<String, Vec<(ParsedSegmentKey, SyncObjectKey)>>::new();
    let mut device_ids = BTreeSet::new();

    loop {
        let page = remote.list(&prefix, continuation.as_deref()).await?;
        for metadata in page.objects {
            if let Some(parsed) = parse_checkpoint_key(&metadata.key, vault_id)? {
                device_ids.insert(parsed.device_id.clone());
                checkpoints
                    .entry(parsed.device_id.clone())
                    .or_default()
                    .push((parsed, metadata.key));
                continue;
            }
            if let Some(parsed) = parse_segment_key(&metadata.key, vault_id)? {
                device_ids.insert(parsed.device_id.clone());
                segments
                    .entry(parsed.device_id.clone())
                    .or_default()
                    .push((parsed, metadata.key));
            }
        }
        match page.continuation {
            Some(next) if !next.is_empty() => continuation = Some(next),
            _ => break,
        }
    }

    let mut cursors = BTreeMap::<String, SyncDeviceCursor>::new();
    let mut batches = Vec::new();
    for device_id in &device_ids {
        let candidates = checkpoints.entry(device_id.clone()).or_default();
        candidates.sort_by(|(left, _), (right, _)| {
            right
                .sequence
                .cmp(&left.sequence)
                .then_with(|| left.cipher_hash.cmp(&right.cipher_hash))
        });
        if candidates.len() > 1 && candidates[0].0.sequence == candidates[1].0.sequence {
            return Err(protocol_error(format!(
                "Remote device {device_id} has multiple checkpoints at sequence {}.",
                candidates[0].0.sequence
            )));
        }

        let Some((parsed, key)) = candidates.first() else {
            cursors.insert(device_id.clone(), SyncDeviceCursor::default());
            continue;
        };
        let object = remote
            .get(key)
            .await?
            .ok_or_else(|| protocol_error(format!("Remote checkpoint disappeared: {key}.")))?;
        if cipher_hash(&object.bytes) != parsed.cipher_hash {
            return Err(protocol_error(format!(
                "Remote checkpoint cipher hash does not match its key: {key}."
            )));
        }
        let aad_key = checkpoint_aad_key_parts(vault_id, device_id, parsed.sequence)?;
        let checkpoint: SyncCheckpointV1 = open_json_with_limit(
            vault_key,
            aad_key.as_str().as_bytes(),
            &object.bytes,
            MAX_CHECKPOINT_PLAINTEXT_BYTES,
        )?;
        checkpoint.validate()?;
        validate_remote_checkpoint(&checkpoint, parsed, vault_id)?;
        cursors.insert(
            device_id.clone(),
            SyncDeviceCursor {
                sequence: checkpoint.sequence,
                cipher_hash: checkpoint.covered_segment_cipher_hash.clone(),
            },
        );
        batches.push(SyncRemoteSegment {
            device_id: device_id.clone(),
            sequence: checkpoint.sequence,
            cipher_hash: checkpoint.covered_segment_cipher_hash,
            operations: checkpoint.operations,
        });
    }

    for device_id in device_ids {
        let candidates = segments.entry(device_id.clone()).or_default();
        candidates.sort_by(|(left, _), (right, _)| {
            left.sequence
                .cmp(&right.sequence)
                .then_with(|| left.cipher_hash.cmp(&right.cipher_hash))
        });
        let mut cursor = cursors.remove(&device_id).unwrap_or_default();
        for window in candidates.windows(2) {
            if window[0].0.sequence == window[1].0.sequence {
                return Err(protocol_error(format!(
                    "Remote device {device_id} has multiple segments at sequence {}.",
                    window[0].0.sequence
                )));
            }
        }
        for (parsed, key) in candidates.iter() {
            if parsed.sequence <= cursor.sequence {
                continue;
            }
            if parsed.sequence != cursor.sequence.saturating_add(1) {
                return Err(protocol_error(format!(
                    "Remote segment chain has a gap for device {device_id}: expected {}, found {}.",
                    cursor.sequence.saturating_add(1),
                    parsed.sequence
                )));
            }
            let object = remote
                .get(key)
                .await?
                .ok_or_else(|| protocol_error(format!("Remote segment disappeared: {key}.")))?;
            if cipher_hash(&object.bytes) != parsed.cipher_hash {
                return Err(protocol_error(format!(
                    "Remote segment cipher hash does not match its key: {key}."
                )));
            }
            let aad_key = segment_aad_key_parts(vault_id, &device_id, parsed.sequence)?;
            let segment: SyncSegmentV1 =
                open_json(vault_key, aad_key.as_str().as_bytes(), &object.bytes)?;
            segment.validate()?;
            validate_remote_segment(&segment, parsed, &cursor, vault_id)?;
            cursor = SyncDeviceCursor {
                sequence: parsed.sequence,
                cipher_hash: parsed.cipher_hash.clone(),
            };
            batches.push(SyncRemoteSegment {
                device_id: device_id.clone(),
                sequence: parsed.sequence,
                cipher_hash: parsed.cipher_hash.clone(),
                operations: segment.operations,
            });
        }
    }

    Ok(batches)
}

#[derive(Clone, Debug)]
pub struct CachedVaultManifest {
    pub etag: Option<String>,
    pub manifest: VaultManifestV1,
}

#[derive(Default)]
struct RemoteDiscovery {
    remote_device_objects: Vec<SyncObjectMetadata>,
    remote_device_ids: BTreeSet<String>,
    peer_heads: BTreeMap<String, DeviceHeadV1>,
    legacy_peers: BTreeSet<String>,
    local_device_listed: bool,
    from_manifest_fast_path: bool,
}

pub struct SyncRuntime<'a> {
    local: &'a dyn SyncLocalRepository,
    remote: &'a dyn SyncObjectStore,
    vault_key: &'a [u8],
}

impl<'a> SyncRuntime<'a> {
    pub fn new(
        local: &'a dyn SyncLocalRepository,
        remote: &'a dyn SyncObjectStore,
        vault_key: &'a [u8],
    ) -> Self {
        Self {
            local,
            remote,
            vault_key,
        }
    }

    pub async fn run_at(&self, now_ms: u64) -> Result<SyncRunResult, SyncError> {
        let (result, _) = self.run_internal(now_ms, false, None, None, false).await?;
        Ok(result)
    }

    /// Runs a sync cycle reusing an already-fetched local `head.sync` object (e.g. from revocation check).
    pub async fn run_with_prefetched_local_head_at(
        &self,
        now_ms: u64,
        prefetched_local_head: Option<Option<SyncObject>>,
    ) -> Result<SyncRunResult, SyncError> {
        let (result, _) = self
            .run_internal(now_ms, false, prefetched_local_head, None, false)
            .await?;
        Ok(result)
    }

    pub async fn run_with_manifest_at(
        &self,
        now_ms: u64,
        prefetched_local_head: Option<Option<SyncObject>>,
        cached_manifest: Option<CachedVaultManifest>,
        manifest_enabled: bool,
    ) -> Result<(SyncRunResult, Option<CachedVaultManifest>), SyncError> {
        self.run_internal(
            now_ms,
            false,
            prefetched_local_head,
            cached_manifest,
            manifest_enabled,
        )
        .await
    }

    /// Pulls and applies remote checkpoints and segments without pushing local
    /// operations, checkpoints, or device head metadata.
    pub async fn run_pull_only_at(&self, now_ms: u64) -> Result<SyncRunResult, SyncError> {
        let (result, _) = self.run_internal(now_ms, true, None, None, false).await?;
        Ok(result)
    }

    async fn run_internal(
        &self,
        now_ms: u64,
        pull_only: bool,
        prefetched_local_head: Option<Option<SyncObject>>,
        cached_manifest: Option<CachedVaultManifest>,
        manifest_enabled: bool,
    ) -> Result<(SyncRunResult, Option<CachedVaultManifest>), SyncError> {
        let mut state = self.local.load_runtime_state()?;
        validate_runtime_state(&state)?;
        let mut result = SyncRunResult::default();
        let mut active_manifest = cached_manifest;
        let mut manifest_was_not_found = false;

        if manifest_enabled && !pull_only {
            let manifest_key = vault_manifest_object_key(&state.vault_id)?;
            let if_none_match = active_manifest
                .as_ref()
                .and_then(|cached| cached.etag.as_deref());
            match self
                .remote
                .get_if_modified(&manifest_key, if_none_match)
                .await?
            {
                SyncConditionalGetResult::NotModified => {
                    if let Some(cached) = active_manifest.as_ref() {
                        if cached
                            .manifest
                            .devices
                            .get(&state.device_id)
                            .is_some_and(|entry| entry.revoked_at_ms.is_some())
                        {
                            return Err(protocol_error(
                                "This sync device has been removed from the vault.",
                            ));
                        }
                        if !manifest_has_unpulled_remote_changes(&cached.manifest, &state)
                            && !manifest_misses_known_peer(&cached.manifest, &state)
                            && !self.has_pending_local_publish(&state)?
                            && manifest_local_entry_matches(&cached.manifest, &state, &result)
                        {
                            return Ok((result, active_manifest));
                        }
                    }
                }
                SyncConditionalGetResult::Found(object) => {
                    let registry_subkey =
                        derive_device_registry_subkey(self.vault_key, &state.vault_id)?;
                    let manifest =
                        open_vault_manifest(&registry_subkey, &state.vault_id, &object.bytes)?;
                    if manifest
                        .devices
                        .get(&state.device_id)
                        .is_some_and(|entry| entry.revoked_at_ms.is_some())
                    {
                        return Err(protocol_error(
                            "This sync device has been removed from the vault.",
                        ));
                    }
                    let next_cached = CachedVaultManifest {
                        etag: object.metadata.etag,
                        manifest,
                    };
                    let remote_changes =
                        manifest_has_unpulled_remote_changes(&next_cached.manifest, &state);
                    let misses_known_peer =
                        manifest_misses_known_peer(&next_cached.manifest, &state);
                    let local_publish = self.has_pending_local_publish(&state)?;
                    let entry_in_sync =
                        manifest_local_entry_matches(&next_cached.manifest, &state, &result);
                    active_manifest = Some(next_cached);
                    if !remote_changes && !misses_known_peer && !local_publish && entry_in_sync {
                        return Ok((result, active_manifest));
                    }
                }
                SyncConditionalGetResult::NotFound => {
                    active_manifest = None;
                    manifest_was_not_found = true;
                }
            }
        }

        let discovery = if let Some(cached) = active_manifest.as_ref()
            && manifest_enabled
            && !pull_only
            && cached.manifest.devices.contains_key(&state.device_id)
            && !manifest_has_unpulled_remote_changes(&cached.manifest, &state)
            && !manifest_misses_known_peer(&cached.manifest, &state)
            && !can_publish_checkpoint_now(&state)
        {
            RemoteDiscovery {
                remote_device_objects: Vec::new(),
                remote_device_ids: cached
                    .manifest
                    .devices
                    .keys()
                    .filter(|id| {
                        *id != &state.device_id
                            && cached.manifest.devices[*id].revoked_at_ms.is_none()
                    })
                    .cloned()
                    .collect(),
                peer_heads: BTreeMap::new(),
                legacy_peers: BTreeSet::new(),
                local_device_listed: cached.manifest.devices.contains_key(&state.device_id),
                from_manifest_fast_path: true,
            }
        } else {
            self.discover_remote_devices(&state, now_ms).await?
        };

        self.pull_remote_checkpoints(&mut state, &discovery.remote_device_objects, &mut result)
            .await?;
        self.pull_remote_segments(&mut state, &discovery.remote_device_objects, &mut result)
            .await?;
        if pull_only {
            return Ok((result, active_manifest));
        }

        let mut local_device_objects: Option<Vec<SyncObjectMetadata>> = None;
        self.push_pending_segments(
            &mut state,
            discovery.local_device_listed,
            &mut local_device_objects,
            now_ms,
            &mut result,
        )
        .await?;
        self.publish_checkpoint_if_due(
            &state,
            &discovery,
            &mut local_device_objects,
            now_ms,
            &mut result,
        )
        .await?;
        if result.checkpoint_published {
            self.collect_garbage(&state, now_ms).await?;
        }

        self.publish_local_head_if_needed(
            &state,
            &discovery,
            prefetched_local_head,
            now_ms,
            &result,
        )
        .await?;

        if manifest_enabled
            && (result.pushed_segment_count > 0
                || result.checkpoint_published
                || manifest_was_not_found
                || active_manifest.as_ref().is_none_or(|cached| {
                    !manifest_local_entry_matches(&cached.manifest, &state, &result)
                }))
        {
            let updated = self
                .publish_manifest_for_state(
                    &state,
                    &discovery,
                    active_manifest.as_ref(),
                    now_ms,
                    &result,
                )
                .await?;
            active_manifest = updated;
        }

        Ok((result, active_manifest))
    }

    fn has_pending_local_publish(&self, state: &SyncLocalRuntimeState) -> Result<bool, SyncError> {
        if can_publish_checkpoint_now(state) {
            return Ok(true);
        }
        let pending = self.local.load_pending_operations_for_scope(
            &state.scope,
            1,
            MAX_SEGMENT_ENCODED_BYTES,
        )?;
        Ok(!pending.is_empty())
    }

    async fn publish_manifest_for_state(
        &self,
        state: &SyncLocalRuntimeState,
        discovery: &RemoteDiscovery,
        current: Option<&CachedVaultManifest>,
        now_ms: u64,
        result: &SyncRunResult,
    ) -> Result<Option<CachedVaultManifest>, SyncError> {
        let manifest_key = vault_manifest_object_key(&state.vault_id)?;
        let registry_subkey = derive_device_registry_subkey(self.vault_key, &state.vault_id)?;
        let latest_segment_sequence = state.next_sequence.checked_sub(1).filter(|seq| *seq > 0);
        let latest_checkpoint_sequence = if result.checkpoint_published {
            latest_segment_sequence
        } else {
            state.last_checkpoint_sequence
        };

        let mut had_existing = current.is_some();
        let mut base_etag = current.and_then(|c| c.etag.clone());
        let mut manifest = current
            .map(|c| c.manifest.clone())
            .unwrap_or_else(|| VaultManifestV1 {
                vault_id: state.vault_id.clone(),
                updated_at_ms: now_ms,
                devices: BTreeMap::new(),
            });

        for attempt in 0..5 {
            if attempt > 0 || (current.is_some() && base_etag.is_none()) {
                match self.remote.get(&manifest_key).await? {
                    Some(obj) => {
                        had_existing = true;
                        manifest =
                            open_vault_manifest(&registry_subkey, &state.vault_id, &obj.bytes)?;
                        base_etag = obj.metadata.etag;
                    }
                    None => {
                        had_existing = false;
                        manifest = VaultManifestV1 {
                            vault_id: state.vault_id.clone(),
                            updated_at_ms: now_ms,
                            devices: BTreeMap::new(),
                        };
                        base_etag = None;
                    }
                }
            }

            if had_existing && base_etag.is_none() {
                // Remote object store did not provide an ETag for conditional update; skip
                // manifest write rather than looping on `put_if_absent` / overwriting blindly.
                return Ok(None);
            }

            for (peer_id, head) in &discovery.peer_heads {
                manifest
                    .devices
                    .entry(peer_id.clone())
                    .and_modify(|existing| {
                        if head.updated_at_ms >= existing.updated_at_ms {
                            existing.latest_segment_sequence = existing
                                .latest_segment_sequence
                                .max(head.latest_segment_sequence);
                            existing.latest_checkpoint_sequence = existing
                                .latest_checkpoint_sequence
                                .max(head.latest_checkpoint_sequence);
                            existing.updated_at_ms = head.updated_at_ms;
                            if head.revoked_at_ms.is_some() {
                                existing.revoked_at_ms = head.revoked_at_ms;
                            }
                        }
                    })
                    .or_insert_with(|| VaultManifestEntryV1 {
                        latest_segment_sequence: head.latest_segment_sequence,
                        latest_checkpoint_sequence: head.latest_checkpoint_sequence,
                        updated_at_ms: head.updated_at_ms,
                        revoked_at_ms: head.revoked_at_ms,
                    });
            }

            for (peer_id, cursor) in &state.remote_cursors {
                if peer_id == &state.device_id || cursor.sequence == 0 {
                    continue;
                }
                if let Some(existing) = manifest.devices.get_mut(peer_id)
                    && existing.latest_segment_sequence.unwrap_or(0) < cursor.sequence
                {
                    existing.latest_segment_sequence = Some(cursor.sequence);
                }
            }

            if let Some(existing) = manifest.devices.get(&state.device_id)
                && existing.revoked_at_ms.is_some()
            {
                return Err(protocol_error(
                    "This sync device has been removed from the vault.",
                ));
            }

            manifest.devices.insert(
                state.device_id.clone(),
                VaultManifestEntryV1 {
                    latest_segment_sequence,
                    latest_checkpoint_sequence,
                    updated_at_ms: now_ms,
                    revoked_at_ms: None,
                },
            );
            manifest.updated_at_ms = now_ms;

            let sealed = Bytes::from(seal_vault_manifest(
                &registry_subkey,
                &state.vault_id,
                &manifest,
            )?);
            let put_result = match base_etag.as_deref() {
                None => self.remote.put_if_absent(&manifest_key, sealed).await?,
                Some(etag) => {
                    self.remote
                        .compare_and_swap(&manifest_key, Some(etag), sealed)
                        .await?
                }
            };
            match put_result {
                SyncPutResult::Created { etag } => {
                    return Ok(Some(CachedVaultManifest { etag, manifest }));
                }
                SyncPutResult::AlreadyExists { .. } | SyncPutResult::Conflict { .. } => {
                    had_existing = true;
                    continue;
                }
            }
        }
        Err(transient_conflict(
            "Remote vault manifest changed concurrently; retry sync.",
        ))
    }

    async fn discover_remote_devices(
        &self,
        state: &SyncLocalRuntimeState,
        now_ms: u64,
    ) -> Result<RemoteDiscovery, SyncError> {
        let devices_prefix =
            SyncObjectPrefix::parse(format!("{}/devices", runtime_vault_prefix(&state.vault_id)))?;
        let child_list = self.remote.list_child_prefixes(&devices_prefix).await?;
        validate_server_clock_skew(now_ms, child_list.server_time_ms)?;
        let mut discovered_prefixes = BTreeSet::new();
        for prefix in child_list.prefixes {
            if let Some(device_id) = parse_device_dir_prefix(&prefix, &state.vault_id) {
                discovered_prefixes.insert(device_id);
            }
        }

        let mut discovery = RemoteDiscovery {
            local_device_listed: discovered_prefixes.contains(&state.device_id),
            ..RemoteDiscovery::default()
        };
        let registry_subkey = derive_device_registry_subkey(self.vault_key, &state.vault_id)?;
        let remote_ids: Vec<String> = discovered_prefixes
            .into_iter()
            .filter(|id| id != &state.device_id)
            .collect();
        for id in &remote_ids {
            discovery.remote_device_ids.insert(id.clone());
        }

        let max_concurrent = self.remote.rate_limit_hint().max_concurrent_requests.max(1);
        let head_results = stream::iter(remote_ids.into_iter().map(|device_id| {
            let vault_id = state.vault_id.clone();
            async move {
                let key = device_head_object_key(&vault_id, &device_id)?;
                let object = self.remote.get(&key).await?;
                Ok::<_, SyncError>((device_id, object))
            }
        }))
        .buffered(max_concurrent)
        .collect::<Vec<_>>()
        .await;

        let mut peers_to_list = Vec::new();
        for item in head_results {
            let (device_id, object) = item?;
            let Some(object) = object else {
                discovery.legacy_peers.insert(device_id.clone());
                peers_to_list.push(device_id);
                continue;
            };
            let head =
                open_device_head(&registry_subkey, &state.vault_id, &device_id, &object.bytes)?;
            let local_cursor = state
                .remote_cursors
                .get(&device_id)
                .map_or(0, |cursor| cursor.sequence);
            let needs_list = head.latest_checkpoint_sequence.unwrap_or(0) > local_cursor
                || head.latest_segment_sequence.unwrap_or(0) > local_cursor;
            discovery.peer_heads.insert(device_id.clone(), head);
            if needs_list {
                peers_to_list.push(device_id);
            }
        }

        let list_results = stream::iter(peers_to_list.into_iter().map(|device_id| {
            let vault_id = state.vault_id.clone();
            async move {
                let objects = self
                    .list_all_objects(&device_root_prefix(&vault_id, &device_id)?, now_ms)
                    .await?;
                Ok::<_, SyncError>(objects)
            }
        }))
        .buffered(max_concurrent)
        .collect::<Vec<_>>()
        .await;

        for item in list_results {
            discovery.remote_device_objects.extend(item?);
        }

        Ok(discovery)
    }

    async fn list_all_objects(
        &self,
        prefix: &SyncObjectPrefix,
        now_ms: u64,
    ) -> Result<Vec<SyncObjectMetadata>, SyncError> {
        let mut continuation = None;
        let mut objects = Vec::new();
        loop {
            let page = self.remote.list(prefix, continuation.as_deref()).await?;
            validate_server_clock_skew(now_ms, page.server_time_ms)?;
            objects.extend(page.objects);
            match page.continuation {
                Some(next) if !next.is_empty() => continuation = Some(next),
                _ => break,
            }
        }
        Ok(objects)
    }

    async fn ensure_local_device_objects<'b>(
        &self,
        state: &SyncLocalRuntimeState,
        local_device_listed: bool,
        cache: &'b mut Option<Vec<SyncObjectMetadata>>,
        now_ms: u64,
    ) -> Result<&'b [SyncObjectMetadata], SyncError> {
        if cache.is_none() {
            let objects = if local_device_listed {
                self.list_all_objects(
                    &device_root_prefix(&state.vault_id, &state.device_id)?,
                    now_ms,
                )
                .await?
            } else {
                Vec::new()
            };
            *cache = Some(objects);
        }
        Ok(cache.as_deref().unwrap_or(&[]))
    }

    async fn pull_remote_checkpoints(
        &self,
        state: &mut SyncLocalRuntimeState,
        device_objects: &[SyncObjectMetadata],
        result: &mut SyncRunResult,
    ) -> Result<(), SyncError> {
        let mut latest_by_device = BTreeMap::<String, (ParsedCheckpointKey, SyncObjectKey)>::new();
        for metadata in device_objects {
            let Some(parsed) = parse_checkpoint_key(&metadata.key, &state.vault_id)? else {
                continue;
            };
            if parsed.device_id == state.device_id {
                continue;
            }
            let cursor_sequence = state
                .remote_cursors
                .get(&parsed.device_id)
                .map_or(0, |cursor| cursor.sequence);
            if parsed.sequence <= cursor_sequence {
                continue;
            }
            match latest_by_device.get(&parsed.device_id) {
                Some((current, _)) if current.sequence > parsed.sequence => {}
                Some((current, _))
                    if current.sequence == parsed.sequence
                        && current.cipher_hash <= parsed.cipher_hash => {}
                _ => {
                    latest_by_device
                        .insert(parsed.device_id.clone(), (parsed, metadata.key.clone()));
                }
            }
        }

        for (device_id, (parsed, key)) in latest_by_device {
            let object = self.remote.get(&key).await?.ok_or_else(|| {
                transient_conflict(format!("Remote checkpoint disappeared: {key}."))
            })?;
            let actual_hash = cipher_hash(&object.bytes);
            if actual_hash != parsed.cipher_hash {
                return Err(protocol_error(format!(
                    "Remote checkpoint cipher hash does not match its key: {key}."
                )));
            }
            let aad_key =
                checkpoint_aad_key_parts(&state.vault_id, &parsed.device_id, parsed.sequence)?;
            let checkpoint: SyncCheckpointV1 = open_json_with_limit(
                self.vault_key,
                aad_key.as_str().as_bytes(),
                &object.bytes,
                MAX_CHECKPOINT_PLAINTEXT_BYTES,
            )?;
            checkpoint.validate()?;
            validate_remote_checkpoint(&checkpoint, &parsed, &state.vault_id)?;
            let remote = SyncRemoteSegment {
                device_id: device_id.clone(),
                sequence: checkpoint.sequence,
                cipher_hash: checkpoint.covered_segment_cipher_hash.clone(),
                operations: checkpoint.operations,
            };
            let applied = self
                .local
                .apply_remote_segment_with_scope(&state.scope, &remote)?;
            state.remote_cursors.insert(
                device_id,
                SyncDeviceCursor {
                    sequence: remote.sequence,
                    cipher_hash: remote.cipher_hash,
                },
            );
            result.pulled_checkpoint_count += 1;
            result.applied_operation_count += applied.applied_operation_count;
            result.conflict_count += applied.conflict_count;
        }

        Ok(())
    }

    async fn pull_remote_segments(
        &self,
        state: &mut SyncLocalRuntimeState,
        device_objects: &[SyncObjectMetadata],
        result: &mut SyncRunResult,
    ) -> Result<(), SyncError> {
        let mut remote_segments = Vec::new();
        for metadata in device_objects {
            if let Some(parsed) = parse_segment_key(&metadata.key, &state.vault_id)?
                && parsed.device_id != state.device_id
            {
                remote_segments.push((parsed, metadata.key.clone()));
            }
        }
        remote_segments.sort_by(|(left, _), (right, _)| {
            left.device_id
                .cmp(&right.device_id)
                .then_with(|| left.sequence.cmp(&right.sequence))
                .then_with(|| left.cipher_hash.cmp(&right.cipher_hash))
        });
        for window in remote_segments.windows(2) {
            if window[0].0.device_id == window[1].0.device_id
                && window[0].0.sequence == window[1].0.sequence
            {
                return Err(protocol_error(format!(
                    "Remote device {} has multiple segments at sequence {}.",
                    window[0].0.device_id, window[0].0.sequence
                )));
            }
        }

        let mut expected_sequences = BTreeMap::<String, u64>::new();
        let mut to_fetch = Vec::new();
        for (parsed, key) in remote_segments {
            let expected = *expected_sequences
                .entry(parsed.device_id.clone())
                .or_insert_with(|| {
                    state
                        .remote_cursors
                        .get(&parsed.device_id)
                        .map_or(0, |cursor| cursor.sequence)
                });
            if parsed.sequence <= expected {
                continue;
            }
            if parsed.sequence != expected.saturating_add(1) {
                return Err(protocol_error(format!(
                    "Remote segment chain has a gap for device {}: expected {}, found {}.",
                    parsed.device_id,
                    expected.saturating_add(1),
                    parsed.sequence
                )));
            }
            expected_sequences.insert(parsed.device_id.clone(), parsed.sequence);
            to_fetch.push((parsed, key));
        }

        if to_fetch.is_empty() {
            return Ok(());
        }

        let max_concurrent = self.remote.rate_limit_hint().max_concurrent_requests.max(1);
        for batch in to_fetch.chunks(MAX_PULL_SEGMENTS_PER_BATCH) {
            let fetched = stream::iter(batch.iter().cloned().map(|(parsed, key)| async move {
                let object = self.remote.get(&key).await?.ok_or_else(|| {
                    transient_conflict(format!("Remote segment disappeared: {key}."))
                })?;
                Ok::<_, SyncError>((parsed, key, object))
            }))
            .buffered(max_concurrent)
            .collect::<Vec<_>>()
            .await;

            let mut next_cursors = state.remote_cursors.clone();
            let mut validated_segments = Vec::with_capacity(fetched.len());
            for item in fetched {
                let (parsed, key, object) = item?;
                let cursor = next_cursors
                    .get(&parsed.device_id)
                    .cloned()
                    .unwrap_or_default();
                let actual_hash = cipher_hash(&object.bytes);
                if actual_hash != parsed.cipher_hash {
                    return Err(protocol_error(format!(
                        "Remote segment cipher hash does not match its key: {key}."
                    )));
                }
                let aad_key =
                    segment_aad_key_parts(&state.vault_id, &parsed.device_id, parsed.sequence)?;
                let segment: SyncSegmentV1 =
                    open_json(self.vault_key, aad_key.as_str().as_bytes(), &object.bytes)?;
                segment.validate()?;
                validate_remote_segment(&segment, &parsed, &cursor, &state.vault_id)?;
                next_cursors.insert(
                    parsed.device_id.clone(),
                    SyncDeviceCursor {
                        sequence: parsed.sequence,
                        cipher_hash: parsed.cipher_hash.clone(),
                    },
                );
                validated_segments.push(SyncRemoteSegment {
                    device_id: parsed.device_id,
                    sequence: parsed.sequence,
                    cipher_hash: parsed.cipher_hash,
                    operations: segment.operations,
                });
            }

            let pulled_count = validated_segments.len() as u64;
            let applied = self
                .local
                .apply_remote_segments_batch(&state.scope, &validated_segments)?;
            state.remote_cursors = next_cursors;
            result.pulled_segment_count += pulled_count;
            result.applied_operation_count += applied.applied_operation_count;
            result.conflict_count += applied.conflict_count;
        }

        Ok(())
    }

    async fn push_pending_segments(
        &self,
        state: &mut SyncLocalRuntimeState,
        local_device_listed: bool,
        local_device_objects: &mut Option<Vec<SyncObjectMetadata>>,
        now_ms: u64,
        result: &mut SyncRunResult,
    ) -> Result<(), SyncError> {
        for _ in 0..MAX_SEGMENTS_PER_RUN {
            if !self
                .push_pending_segment(
                    state,
                    local_device_listed,
                    local_device_objects,
                    now_ms,
                    result,
                )
                .await?
            {
                break;
            }
        }
        Ok(())
    }

    async fn push_pending_segment(
        &self,
        state: &mut SyncLocalRuntimeState,
        local_device_listed: bool,
        local_device_objects: &mut Option<Vec<SyncObjectMetadata>>,
        now_ms: u64,
        result: &mut SyncRunResult,
    ) -> Result<bool, SyncError> {
        let mut operations = self.local.load_pending_operations_for_scope(
            &state.scope,
            MAX_SEGMENT_OPERATIONS,
            MAX_SEGMENT_ENCODED_BYTES,
        )?;
        if operations.is_empty() {
            return Ok(false);
        }
        for operation in &mut operations {
            if operation.source_device_id != state.device_id
                || operation.version.device_id != state.device_id
            {
                return Err(protocol_error(
                    "Pending operation source device does not match the local device.",
                ));
            }
            operation.source_sequence = state.next_sequence;
        }
        let segment = SyncSegmentV1 {
            protocol_version: sona_core::sync::SYNC_PROTOCOL_VERSION,
            vault_id: state.vault_id.clone(),
            device_id: state.device_id.clone(),
            sequence: state.next_sequence,
            previous_cipher_hash: state.previous_cipher_hash.clone(),
            created_at_ms: now_ms,
            operations,
        };
        segment.validate()?;

        let local_objects = self
            .ensure_local_device_objects(state, local_device_listed, local_device_objects, now_ms)
            .await?;
        if let Some((existing, hash, encrypted_bytes)) =
            self.find_existing_segment(state, local_objects).await?
        {
            self.finish_segment_publish(existing, hash, encrypted_bytes, state, result)?;
            return Ok(true);
        }

        let aad_key = segment_aad_key(&segment)?;
        let sealed = Bytes::from(seal_json(
            self.vault_key,
            aad_key.as_str().as_bytes(),
            &segment,
        )?);
        let hash = cipher_hash(&sealed);
        let key = segment_object_key(
            &segment.vault_id,
            &segment.device_id,
            segment.sequence,
            &hash,
        )?;

        match self.remote.put_if_absent(&key, sealed.clone()).await? {
            SyncPutResult::Created { .. } => {}
            SyncPutResult::AlreadyExists { .. } => {
                let existing = self
                    .remote
                    .get(&key)
                    .await?
                    .ok_or_else(|| protocol_error("Existing segment could not be read."))?;
                if existing.bytes != sealed {
                    return Err(protocol_error(
                        "Existing immutable segment does not match the local segment.",
                    ));
                }
            }
            SyncPutResult::Conflict { .. } => {
                return Err(protocol_error(
                    "Immutable segment creation reported an ETag conflict.",
                ));
            }
        }
        self.finish_segment_publish(segment, hash, sealed.len() as u64, state, result)?;
        Ok(true)
    }

    async fn find_existing_segment(
        &self,
        state: &SyncLocalRuntimeState,
        device_objects: &[SyncObjectMetadata],
    ) -> Result<Option<(SyncSegmentV1, String, u64)>, SyncError> {
        let mut candidates = Vec::new();
        for metadata in device_objects {
            let Some(parsed) = parse_segment_key(&metadata.key, &state.vault_id)? else {
                continue;
            };
            if parsed.device_id == state.device_id && parsed.sequence == state.next_sequence {
                candidates.push((parsed, metadata.key.clone()));
            }
        }
        candidates.sort_by(|(left, _), (right, _)| left.cipher_hash.cmp(&right.cipher_hash));

        if let Some((parsed, key)) = candidates.into_iter().next() {
            let object =
                self.remote.get(&key).await?.ok_or_else(|| {
                    transient_conflict(format!("Remote segment disappeared: {key}."))
                })?;
            if cipher_hash(&object.bytes) != parsed.cipher_hash {
                return Err(protocol_error(format!(
                    "Remote segment cipher hash does not match its key: {key}."
                )));
            }
            let aad_key =
                segment_aad_key_parts(&state.vault_id, &state.device_id, state.next_sequence)?;
            let existing: SyncSegmentV1 =
                open_json(self.vault_key, aad_key.as_str().as_bytes(), &object.bytes)?;
            existing.validate()?;
            if existing.vault_id != state.vault_id
                || existing.device_id != state.device_id
                || existing.sequence != state.next_sequence
                || existing.previous_cipher_hash != state.previous_cipher_hash
            {
                return Err(protocol_error(format!(
                    "Remote device sequence {} metadata does not match local chain.",
                    state.next_sequence
                )));
            }
            return Ok(Some((
                existing,
                parsed.cipher_hash,
                object.bytes.len() as u64,
            )));
        }
        Ok(None)
    }

    fn finish_segment_publish(
        &self,
        segment: SyncSegmentV1,
        cipher_hash: String,
        encrypted_bytes: u64,
        state: &mut SyncLocalRuntimeState,
        result: &mut SyncRunResult,
    ) -> Result<(), SyncError> {
        let operation_count = segment.operations.len() as u64;
        self.local.mark_segment_published(&SyncPublishedSegment {
            sequence: segment.sequence,
            cipher_hash: cipher_hash.clone(),
            operations: segment.operations,
            encrypted_bytes,
        })?;
        state.next_sequence = segment.sequence + 1;
        state.previous_cipher_hash = Some(cipher_hash);
        state.operations_since_checkpoint += operation_count;
        state.bytes_since_checkpoint += encrypted_bytes;
        result.pushed_segment_count += 1;
        result.published_operation_count += operation_count;
        Ok(())
    }

    async fn publish_checkpoint_if_due(
        &self,
        state: &SyncLocalRuntimeState,
        discovery: &RemoteDiscovery,
        local_device_objects: &mut Option<Vec<SyncObjectMetadata>>,
        now_ms: u64,
        result: &mut SyncRunResult,
    ) -> Result<(), SyncError> {
        if !can_publish_checkpoint_now(state) {
            return Ok(());
        }
        let sequence = state.next_sequence.saturating_sub(1);
        self.maybe_prune_expired_tombstones(state, discovery, now_ms)
            .await?;

        let covered_segment_cipher_hash = state.previous_cipher_hash.clone().ok_or_else(|| {
            protocol_error("Checkpoint is missing its covered segment cipher hash.")
        })?;
        let operations = self.local.load_checkpoint_operations()?;
        let checkpoint = SyncCheckpointV1 {
            protocol_version: sona_core::sync::SYNC_PROTOCOL_VERSION,
            vault_id: state.vault_id.clone(),
            device_id: state.device_id.clone(),
            sequence,
            covered_segment_cipher_hash,
            created_at_ms: now_ms,
            causal_context: SyncCausalContext {
                observed_sequences: state
                    .remote_cursors
                    .iter()
                    .map(|(device_id, cursor)| (device_id.clone(), cursor.sequence))
                    .collect(),
            },
            operations,
        };
        checkpoint.validate()?;
        let local_objects = self
            .ensure_local_device_objects(
                state,
                discovery.local_device_listed,
                local_device_objects,
                now_ms,
            )
            .await?;
        if let Some((hash, encrypted_bytes, created_at_ms)) = self
            .find_existing_checkpoint(&checkpoint, local_objects)
            .await?
        {
            self.local
                .mark_checkpoint_published(&SyncPublishedCheckpoint {
                    sequence,
                    cipher_hash: hash,
                    encrypted_bytes,
                    created_at_ms,
                })?;
            result.checkpoint_published = true;
            return Ok(());
        }
        let aad_key = checkpoint_aad_key(&checkpoint)?;
        let sealed = Bytes::from(seal_json_with_limit(
            self.vault_key,
            aad_key.as_str().as_bytes(),
            &checkpoint,
            MAX_CHECKPOINT_PLAINTEXT_BYTES,
        )?);
        if sealed.len() > MAX_REMOTE_OBJECT_BYTES {
            return Err(protocol_error(format!(
                "Encrypted checkpoint size {} exceeds maximum remote object limit {}.",
                sealed.len(),
                MAX_REMOTE_OBJECT_BYTES
            )));
        }
        let hash = cipher_hash(&sealed);
        let key = checkpoint_object_key(
            &checkpoint.vault_id,
            &checkpoint.device_id,
            checkpoint.sequence,
            &hash,
        )?;
        match self.remote.put_if_absent(&key, sealed.clone()).await? {
            SyncPutResult::Created { .. } => {}
            SyncPutResult::AlreadyExists { .. } => {
                let existing = self
                    .remote
                    .get(&key)
                    .await?
                    .ok_or_else(|| protocol_error("Existing checkpoint could not be read."))?;
                if existing.bytes != sealed {
                    return Err(protocol_error(
                        "Existing immutable checkpoint does not match the local checkpoint.",
                    ));
                }
            }
            SyncPutResult::Conflict { .. } => {
                return Err(protocol_error(
                    "Immutable checkpoint creation reported an ETag conflict.",
                ));
            }
        }
        self.local
            .mark_checkpoint_published(&SyncPublishedCheckpoint {
                sequence,
                cipher_hash: hash,
                encrypted_bytes: sealed.len() as u64,
                created_at_ms: now_ms,
            })?;
        result.checkpoint_published = true;
        Ok(())
    }

    async fn maybe_prune_expired_tombstones(
        &self,
        state: &SyncLocalRuntimeState,
        discovery: &RemoteDiscovery,
        now_ms: u64,
    ) -> Result<(), SyncError> {
        if now_ms <= TOMBSTONE_RETENTION_MS {
            return Ok(());
        }
        let registry_subkey = derive_device_registry_subkey(self.vault_key, &state.vault_id)?;
        let mut legacy_peers = discovery.legacy_peers.clone();
        let mut peer_heads = discovery.peer_heads.clone();
        let mut remote_device_ids = discovery.remote_device_ids.clone();
        if discovery.from_manifest_fast_path {
            let devices_prefix = SyncObjectPrefix::parse(format!(
                "{}/devices",
                runtime_vault_prefix(&state.vault_id)
            ))?;
            let child_list = self.remote.list_child_prefixes(&devices_prefix).await?;
            validate_server_clock_skew(now_ms, child_list.server_time_ms)?;
            for prefix in child_list.prefixes {
                if let Some(device_id) = parse_device_dir_prefix(&prefix, &state.vault_id)
                    && device_id != state.device_id
                {
                    remote_device_ids.insert(device_id);
                }
            }
        }
        if peer_heads.is_empty() && !remote_device_ids.is_empty() {
            let max_concurrent = self.remote.rate_limit_hint().max_concurrent_requests.max(1);
            let head_results = stream::iter(remote_device_ids.iter().cloned().map(|device_id| {
                let vault_id = state.vault_id.clone();
                async move {
                    let key = device_head_object_key(&vault_id, &device_id)?;
                    let object = self.remote.get(&key).await?;
                    Ok::<_, SyncError>((device_id, object))
                }
            }))
            .buffered(max_concurrent)
            .collect::<Vec<_>>()
            .await;
            for item in head_results {
                let (device_id, object) = item?;
                let Some(object) = object else {
                    legacy_peers.insert(device_id);
                    continue;
                };
                let head =
                    open_device_head(&registry_subkey, &state.vault_id, &device_id, &object.bytes)?;
                peer_heads.insert(device_id, head);
            }
        }
        for legacy_id in &legacy_peers {
            let profile_key = device_profile_object_key(&state.vault_id, legacy_id)?;
            let Some(profile_obj) = self.remote.get(&profile_key).await? else {
                // Unknown peer state without head.sync or profile.sync: never prune tombstones.
                return Ok(());
            };
            let profile = open_device_profile(
                &registry_subkey,
                &state.vault_id,
                legacy_id,
                &profile_obj.bytes,
            )?;
            if profile.revoked_at_ms.is_none() {
                // Active legacy peer lacks head.sync: cannot verify tombstone observation.
                return Ok(());
            }
        }

        let active_heads: Vec<(&String, &DeviceHeadV1)> = peer_heads
            .iter()
            .filter(|(_, head)| head.revoked_at_ms.is_none())
            .collect();

        let mut min_observed_by_source = BTreeMap::<String, u64>::new();
        if !active_heads.is_empty() {
            let mut all_sources = BTreeSet::new();
            all_sources.insert(state.device_id.clone());
            for id in &remote_device_ids {
                all_sources.insert(id.clone());
            }
            for (_, head) in &active_heads {
                for src in head.observed_sequences.keys() {
                    all_sources.insert(src.clone());
                }
            }
            for source_id in all_sources {
                let min_seq = active_heads
                    .iter()
                    .map(|(peer_id, head)| {
                        if *peer_id == &source_id {
                            head.latest_segment_sequence.unwrap_or(0)
                        } else {
                            head.observed_sequences
                                .get(&source_id)
                                .copied()
                                .unwrap_or(0)
                        }
                    })
                    .min()
                    .unwrap_or(0);
                min_observed_by_source.insert(source_id, min_seq);
            }
        }

        let cutoff_ms = now_ms.saturating_sub(TOMBSTONE_RETENTION_MS);
        let _ = self
            .local
            .prune_expired_tombstones(cutoff_ms, &min_observed_by_source)?;
        Ok(())
    }

    async fn publish_local_head_if_needed(
        &self,
        state: &SyncLocalRuntimeState,
        discovery: &RemoteDiscovery,
        prefetched_local_head: Option<Option<SyncObject>>,
        now_ms: u64,
        result: &SyncRunResult,
    ) -> Result<(), SyncError> {
        let head_key = device_head_object_key(&state.vault_id, &state.device_id)?;
        let registry_subkey = derive_device_registry_subkey(self.vault_key, &state.vault_id)?;
        let existing_head = match prefetched_local_head {
            Some(prefetched) => prefetched,
            None if discovery.local_device_listed => self.remote.get(&head_key).await?,
            None => None,
        };

        let latest_segment_sequence = state.next_sequence.checked_sub(1).filter(|seq| *seq > 0);
        let latest_checkpoint_sequence = if result.checkpoint_published {
            latest_segment_sequence
        } else {
            state.last_checkpoint_sequence
        };
        let observed_sequences: BTreeMap<String, u64> = state
            .remote_cursors
            .iter()
            .map(|(device_id, cursor)| (device_id.clone(), cursor.sequence))
            .collect();

        let (had_head, existing_etag) = if let Some(object) = existing_head {
            let decoded = open_device_head(
                &registry_subkey,
                &state.vault_id,
                &state.device_id,
                &object.bytes,
            )?;
            if decoded.revoked_at_ms.is_some() {
                return Err(protocol_error(
                    "This sync device has been removed from the vault.",
                ));
            }
            let head_in_sync = decoded.latest_segment_sequence == latest_segment_sequence
                && decoded.latest_checkpoint_sequence == latest_checkpoint_sequence
                && decoded.observed_sequences == observed_sequences;
            if head_in_sync {
                return Ok(());
            }
            (true, object.metadata.etag)
        } else {
            (false, None)
        };
        if had_head && existing_etag.is_none() {
            // Remote object store did not provide an ETag for conditional update; skip head write
            // rather than clobbering concurrent revocation or head updates.
            return Ok(());
        }

        let head = DeviceHeadV1 {
            device_id: state.device_id.clone(),
            latest_segment_sequence,
            latest_checkpoint_sequence,
            updated_at_ms: now_ms,
            revoked_at_ms: None,
            observed_sequences,
        };
        let sealed = Bytes::from(seal_device_head(&registry_subkey, &state.vault_id, &head)?);
        let outcome = match existing_etag.as_deref() {
            None => self.remote.put_if_absent(&head_key, sealed).await?,
            Some(etag) => {
                self.remote
                    .compare_and_swap(&head_key, Some(etag), sealed)
                    .await?
            }
        };
        match outcome {
            SyncPutResult::Created { .. } => Ok(()),
            SyncPutResult::AlreadyExists { .. } | SyncPutResult::Conflict { .. } => Err(
                transient_conflict("Remote device head changed concurrently; retry sync."),
            ),
        }
    }

    async fn find_existing_checkpoint(
        &self,
        intended: &SyncCheckpointV1,
        device_objects: &[SyncObjectMetadata],
    ) -> Result<Option<(String, u64, u64)>, SyncError> {
        let mut candidates = Vec::new();
        for metadata in device_objects {
            let Some(parsed) = parse_checkpoint_key(&metadata.key, &intended.vault_id)? else {
                continue;
            };
            if parsed.device_id == intended.device_id && parsed.sequence == intended.sequence {
                candidates.push((parsed, metadata.key.clone()));
            }
        }
        candidates.sort_by(|(left, _), (right, _)| left.cipher_hash.cmp(&right.cipher_hash));

        if let Some((parsed, key)) = candidates.into_iter().next() {
            let object = self.remote.get(&key).await?.ok_or_else(|| {
                transient_conflict(format!("Remote checkpoint disappeared: {key}."))
            })?;
            if cipher_hash(&object.bytes) != parsed.cipher_hash {
                return Err(protocol_error(format!(
                    "Remote checkpoint cipher hash does not match its key: {key}."
                )));
            }
            let aad_key = checkpoint_aad_key_parts(
                &intended.vault_id,
                &intended.device_id,
                intended.sequence,
            )?;
            let existing: SyncCheckpointV1 = open_json_with_limit(
                self.vault_key,
                aad_key.as_str().as_bytes(),
                &object.bytes,
                MAX_CHECKPOINT_PLAINTEXT_BYTES,
            )?;
            existing.validate()?;
            if existing.vault_id != intended.vault_id
                || existing.device_id != intended.device_id
                || existing.sequence != intended.sequence
                || existing.covered_segment_cipher_hash != intended.covered_segment_cipher_hash
            {
                return Err(protocol_error(format!(
                    "Remote checkpoint sequence {} contains incompatible metadata.",
                    intended.sequence
                )));
            }
            return Ok(Some((
                parsed.cipher_hash,
                object.bytes.len() as u64,
                existing.created_at_ms,
            )));
        }
        Ok(None)
    }

    async fn collect_garbage(
        &self,
        state: &SyncLocalRuntimeState,
        now_ms: u64,
    ) -> Result<(), SyncError> {
        let checkpoint_prefix = SyncObjectPrefix::parse(format!(
            "{}/devices/{}/checkpoints",
            runtime_vault_prefix(&state.vault_id),
            state.device_id
        ))?;
        let mut continuation = None;
        let mut checkpoints = Vec::new();
        loop {
            let page = self
                .remote
                .list(&checkpoint_prefix, continuation.as_deref())
                .await?;
            for metadata in page.objects {
                let Some(parsed) = parse_checkpoint_key(&metadata.key, &state.vault_id)? else {
                    continue;
                };
                if parsed.device_id != state.device_id {
                    continue;
                }
                checkpoints.push(ListedCheckpointObject {
                    parsed,
                    key: metadata.key,
                    etag: metadata.etag,
                });
            }
            match page.continuation {
                Some(next) if !next.is_empty() => continuation = Some(next),
                _ => break,
            }
        }
        checkpoints.sort_by(|left, right| {
            right
                .parsed
                .sequence
                .cmp(&left.parsed.sequence)
                .then_with(|| right.parsed.cipher_hash.cmp(&left.parsed.cipher_hash))
        });
        let Some(latest) = checkpoints.first() else {
            return Ok(());
        };
        let covered_sequence = latest.parsed.sequence;

        for obsolete in checkpoints.iter().skip(2) {
            if let Some(etag) = obsolete.etag.as_deref() {
                delete_if_unchanged(self.remote, &obsolete.key, Some(etag)).await?;
            } else if let Some(object) = self.remote.get(&obsolete.key).await? {
                delete_if_unchanged(self.remote, &obsolete.key, object.metadata.etag.as_deref())
                    .await?;
            }
        }

        let segment_prefix = SyncObjectPrefix::parse(format!(
            "{}/devices/{}/segments",
            runtime_vault_prefix(&state.vault_id),
            state.device_id
        ))?;
        continuation = None;
        loop {
            let page = self
                .remote
                .list(&segment_prefix, continuation.as_deref())
                .await?;
            for metadata in page.objects {
                let Some(parsed) = parse_segment_key(&metadata.key, &state.vault_id)? else {
                    continue;
                };
                if parsed.device_id != state.device_id || parsed.sequence > covered_sequence {
                    continue;
                }
                if let Some(modified_at) = metadata.modified_at.as_deref()
                    && let Some(modified_ms) = parse_remote_timestamp_ms(modified_at)
                    && now_ms.saturating_sub(modified_ms) <= SEGMENT_RETENTION_MS
                {
                    continue;
                }
                let object = self.remote.get(&metadata.key).await?.ok_or_else(|| {
                    protocol_error(format!(
                        "Local-device segment disappeared: {}.",
                        metadata.key
                    ))
                })?;
                if cipher_hash(&object.bytes) != parsed.cipher_hash {
                    return Err(protocol_error(format!(
                        "Local-device segment cipher hash does not match its key: {}.",
                        metadata.key
                    )));
                }
                let aad_key =
                    segment_aad_key_parts(&state.vault_id, &state.device_id, parsed.sequence)?;
                let segment: SyncSegmentV1 =
                    open_json(self.vault_key, aad_key.as_str().as_bytes(), &object.bytes)?;
                segment.validate()?;
                if segment.vault_id != state.vault_id
                    || segment.device_id != state.device_id
                    || segment.sequence != parsed.sequence
                {
                    return Err(protocol_error(
                        "Local-device segment metadata does not match its object key.",
                    ));
                }
                if now_ms.saturating_sub(segment.created_at_ms) > SEGMENT_RETENTION_MS
                    && now_ms >= segment.created_at_ms
                {
                    delete_if_unchanged(
                        self.remote,
                        &metadata.key,
                        object.metadata.etag.as_deref(),
                    )
                    .await?;
                }
            }
            match page.continuation {
                Some(next) if !next.is_empty() => continuation = Some(next),
                _ => break,
            }
        }
        Ok(())
    }
}

fn validate_server_clock_skew(now_ms: u64, server_time_ms: Option<u64>) -> Result<(), SyncError> {
    let Some(server_ms) = server_time_ms else {
        return Ok(());
    };
    if now_ms.abs_diff(server_ms) > MAX_SYNC_CLOCK_SKEW_MS {
        return Err(protocol_error(format!(
            "Device system clock differs from the sync server clock by more than {} minutes; please check your clock settings.",
            MAX_SYNC_CLOCK_SKEW_MS / 60_000
        )));
    }
    Ok(())
}

fn parse_device_dir_prefix(prefix: &str, expected_vault_id: &str) -> Option<String> {
    let trimmed = prefix.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.contains('/') {
        return if trimmed != "." && trimmed != ".." {
            Some(trimmed.to_string())
        } else {
            None
        };
    }
    let parts = trimmed.split('/').collect::<Vec<_>>();
    if parts.len() == 5
        && parts[0] == "sona-sync"
        && parts[1] == protocol_version_component()
        && parts[2] == expected_vault_id
        && parts[3] == "devices"
        && !parts[4].is_empty()
    {
        Some(parts[4].to_string())
    } else {
        None
    }
}

fn device_root_prefix(vault_id: &str, device_id: &str) -> Result<SyncObjectPrefix, SyncError> {
    SyncObjectPrefix::parse(format!(
        "{}/devices/{device_id}",
        runtime_vault_prefix(vault_id)
    ))
}

async fn delete_if_unchanged(
    remote: &dyn SyncObjectStore,
    key: &SyncObjectKey,
    etag: Option<&str>,
) -> Result<(), SyncError> {
    let Some(etag) = etag else {
        return Ok(());
    };
    match remote.delete(key, Some(etag)).await? {
        SyncDeleteResult::Deleted | SyncDeleteResult::NotFound => Ok(()),
        SyncDeleteResult::Conflict { .. } => Ok(()),
    }
}

#[derive(Clone, Debug)]
struct ParsedSegmentKey {
    device_id: String,
    sequence: u64,
    cipher_hash: String,
}

#[derive(Clone, Debug)]
struct ParsedCheckpointKey {
    device_id: String,
    sequence: u64,
    cipher_hash: String,
}

struct ListedCheckpointObject {
    parsed: ParsedCheckpointKey,
    key: SyncObjectKey,
    etag: Option<String>,
}

fn parse_remote_timestamp_ms(value: &str) -> Option<u64> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let dt = chrono::DateTime::parse_from_rfc3339(trimmed)
        .or_else(|_| chrono::DateTime::parse_from_rfc2822(trimmed))
        .ok()?;
    u64::try_from(dt.timestamp_millis()).ok()
}

fn parse_segment_key(
    key: &SyncObjectKey,
    expected_vault_id: &str,
) -> Result<Option<ParsedSegmentKey>, SyncError> {
    let parts = key.as_str().split('/').collect::<Vec<_>>();
    if parts.len() != 7
        || parts[0] != "sona-sync"
        || parts[1] != protocol_version_component()
        || parts[2] != expected_vault_id
        || parts[3] != "devices"
        || parts[5] != "segments"
    {
        return Ok(None);
    }
    let Some(file_name) = parts[6].strip_suffix(".sync") else {
        return Ok(None);
    };
    let Some((sequence, cipher_hash)) = file_name.split_once('-') else {
        return Err(protocol_error(format!(
            "Remote segment key is malformed: {key}."
        )));
    };
    let sequence = sequence
        .parse::<u64>()
        .map_err(|_| protocol_error(format!("Remote segment sequence is invalid: {key}.")))?;
    if cipher_hash.is_empty() {
        return Err(protocol_error(format!(
            "Remote segment hash is missing: {key}."
        )));
    }
    Ok(Some(ParsedSegmentKey {
        device_id: parts[4].to_string(),
        sequence,
        cipher_hash: cipher_hash.to_string(),
    }))
}

fn parse_checkpoint_key(
    key: &SyncObjectKey,
    expected_vault_id: &str,
) -> Result<Option<ParsedCheckpointKey>, SyncError> {
    let parts = key.as_str().split('/').collect::<Vec<_>>();
    if parts.len() != 7
        || parts[0] != "sona-sync"
        || parts[1] != protocol_version_component()
        || parts[2] != expected_vault_id
        || parts[3] != "devices"
        || parts[5] != "checkpoints"
    {
        return Ok(None);
    }
    let Some(file_name) = parts[6].strip_suffix(".sync") else {
        return Ok(None);
    };
    let Some((sequence, cipher_hash)) = file_name.split_once('-') else {
        return Err(protocol_error(format!(
            "Remote checkpoint key is malformed: {key}."
        )));
    };
    let sequence = sequence
        .parse::<u64>()
        .map_err(|_| protocol_error(format!("Remote checkpoint sequence is invalid: {key}.")))?;
    if cipher_hash.is_empty() {
        return Err(protocol_error(format!(
            "Remote checkpoint hash is missing: {key}."
        )));
    }
    Ok(Some(ParsedCheckpointKey {
        device_id: parts[4].to_string(),
        sequence,
        cipher_hash: cipher_hash.to_string(),
    }))
}

fn validate_remote_segment(
    segment: &SyncSegmentV1,
    parsed: &ParsedSegmentKey,
    cursor: &SyncDeviceCursor,
    expected_vault_id: &str,
) -> Result<(), SyncError> {
    if segment.vault_id != expected_vault_id
        || segment.device_id != parsed.device_id
        || segment.sequence != parsed.sequence
    {
        return Err(protocol_error(
            "Remote segment metadata does not match its object key.",
        ));
    }
    let expected_previous = if cursor.sequence == 0 {
        None
    } else {
        Some(cursor.cipher_hash.as_str())
    };
    if segment.previous_cipher_hash.as_deref() != expected_previous {
        return Err(protocol_error(
            "Remote segment previous hash does not match the local cursor.",
        ));
    }
    Ok(())
}

fn validate_remote_checkpoint(
    checkpoint: &SyncCheckpointV1,
    parsed: &ParsedCheckpointKey,
    expected_vault_id: &str,
) -> Result<(), SyncError> {
    if checkpoint.vault_id != expected_vault_id
        || checkpoint.device_id != parsed.device_id
        || checkpoint.sequence != parsed.sequence
    {
        return Err(protocol_error(
            "Remote checkpoint metadata does not match its object key.",
        ));
    }
    Ok(())
}

fn validate_runtime_state(state: &SyncLocalRuntimeState) -> Result<(), SyncError> {
    if state.vault_id.trim().is_empty() || state.device_id.trim().is_empty() {
        return Err(protocol_error(
            "Sync runtime state requires vault and device IDs.",
        ));
    }
    if state.next_sequence == 0 {
        return Err(protocol_error(
            "Sync runtime next sequence must be greater than zero.",
        ));
    }
    Ok(())
}

fn segment_aad_key(segment: &SyncSegmentV1) -> Result<SyncObjectKey, SyncError> {
    segment_aad_key_parts(&segment.vault_id, &segment.device_id, segment.sequence)
}

fn segment_aad_key_parts(
    vault_id: &str,
    device_id: &str,
    sequence: u64,
) -> Result<SyncObjectKey, SyncError> {
    SyncObjectKey::parse(format!(
        "{}/devices/{}/segments/{:020}",
        runtime_vault_prefix(vault_id),
        device_id,
        sequence
    ))
}

fn checkpoint_aad_key(checkpoint: &SyncCheckpointV1) -> Result<SyncObjectKey, SyncError> {
    checkpoint_aad_key_parts(
        &checkpoint.vault_id,
        &checkpoint.device_id,
        checkpoint.sequence,
    )
}

fn checkpoint_aad_key_parts(
    vault_id: &str,
    device_id: &str,
    sequence: u64,
) -> Result<SyncObjectKey, SyncError> {
    SyncObjectKey::parse(format!(
        "{}/devices/{}/checkpoints/{:020}",
        runtime_vault_prefix(vault_id),
        device_id,
        sequence
    ))
}

fn runtime_vault_prefix(vault_id: &str) -> String {
    format!("sona-sync/{}/{vault_id}", protocol_version_component())
}

fn protocol_version_component() -> &'static str {
    "v2"
}

fn cipher_hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn protocol_error(message: impl Into<String>) -> SyncError {
    SyncError::Protocol(message.into())
}

fn transient_conflict(message: impl Into<String>) -> SyncError {
    SyncError::TransientConflict(message.into())
}

fn can_publish_checkpoint_now(state: &SyncLocalRuntimeState) -> bool {
    if !state.checkpoint_required
        && !should_publish_checkpoint(
            state.operations_since_checkpoint,
            state.bytes_since_checkpoint,
        )
    {
        return false;
    }
    let sequence = state.next_sequence.saturating_sub(1);
    sequence > 0 && state.last_checkpoint_sequence != Some(sequence)
}

fn manifest_has_unpulled_remote_changes(
    manifest: &VaultManifestV1,
    state: &SyncLocalRuntimeState,
) -> bool {
    manifest.devices.iter().any(|(device_id, entry)| {
        if device_id == &state.device_id {
            return false;
        }
        let local_cursor = state
            .remote_cursors
            .get(device_id)
            .map_or(0, |cursor| cursor.sequence);
        entry.latest_segment_sequence.unwrap_or(0) > local_cursor
            || entry.latest_checkpoint_sequence.unwrap_or(0) > local_cursor
    })
}

fn manifest_misses_known_peer(manifest: &VaultManifestV1, state: &SyncLocalRuntimeState) -> bool {
    state
        .remote_cursors
        .keys()
        .any(|peer_id| peer_id != &state.device_id && !manifest.devices.contains_key(peer_id))
}

fn manifest_local_entry_matches(
    manifest: &VaultManifestV1,
    state: &SyncLocalRuntimeState,
    result: &SyncRunResult,
) -> bool {
    let Some(entry) = manifest.devices.get(&state.device_id) else {
        return false;
    };
    let latest_segment_sequence = state.next_sequence.checked_sub(1).filter(|seq| *seq > 0);
    let latest_checkpoint_sequence = if result.checkpoint_published {
        latest_segment_sequence
    } else {
        state.last_checkpoint_sequence
    };
    entry.latest_segment_sequence == latest_segment_sequence
        && entry.latest_checkpoint_sequence == latest_checkpoint_sequence
        && entry.revoked_at_ms.is_none()
}

pub async fn update_manifest_device_revocation(
    store: &dyn SyncObjectStore,
    vault_key: &[u8],
    vault_id: &str,
    device_id: &str,
    revoked_at_ms: Option<u64>,
    updated_at_ms: u64,
) -> Result<(), SyncError> {
    let subkey = derive_device_registry_subkey(vault_key, vault_id)?;
    let manifest_key = vault_manifest_object_key(vault_id)?;
    for _ in 0..3 {
        let Some(obj) = store.get(&manifest_key).await? else {
            return Ok(());
        };
        let Ok(mut manifest) = open_vault_manifest(&subkey, vault_id, &obj.bytes) else {
            return Ok(());
        };
        let entry = manifest
            .devices
            .entry(device_id.to_string())
            .or_insert_with(|| VaultManifestEntryV1 {
                latest_segment_sequence: None,
                latest_checkpoint_sequence: None,
                updated_at_ms,
                revoked_at_ms: None,
            });
        entry.revoked_at_ms = revoked_at_ms;
        entry.updated_at_ms = updated_at_ms;
        manifest.updated_at_ms = updated_at_ms;
        let bytes = Bytes::from(seal_vault_manifest(&subkey, vault_id, &manifest)?);
        let outcome = match obj.metadata.etag.as_deref() {
            Some(etag) => {
                store
                    .compare_and_swap(&manifest_key, Some(etag), bytes)
                    .await?
            }
            None => {
                return Err(protocol_error(
                    "Remote object store did not provide an ETag for conditional manifest revocation update.",
                ));
            }
        };
        match outcome {
            SyncPutResult::Created { .. } => return Ok(()),
            SyncPutResult::AlreadyExists { .. } | SyncPutResult::Conflict { .. } => continue,
        }
    }
    Err(transient_conflict(
        "Remote vault manifest changed concurrently while updating revocation; retry later.",
    ))
}
