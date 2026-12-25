use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use log::{debug, info, warn};
use sha2::{Digest, Sha256};
use sona_core::sync::{
    MAX_SYNC_SPEAKER_SAMPLE_BYTES, SpeakerSampleFileMeta, SpeakerSampleSyncMetaUpdate,
    SyncDeleteResult, SyncError, SyncLocalRepository, SyncObjectStore, SyncPutResult,
    SyncSpeakerSampleStorePort, is_safe_speaker_id, is_valid_sha256_hex,
};

use crate::crypto::{open_compressed_blob, seal_compressed_blob};
use crate::protocol::{
    SPEAKER_SAMPLE_BLOB_RETENTION_MS, parse_speaker_sample_blob_key, speaker_sample_blob_aad_key,
    speaker_sample_blob_object_key, speaker_sample_blobs_prefix,
};

const SPEAKER_PROFILES_DIR: &str = "speaker-profiles";
const OVERSIZE_SAMPLE_ERROR_PREFIX: &str = "Speaker sample exceeds sync limit";
const MAX_SPEAKER_SAMPLE_DOWNLOADS_PER_CYCLE: usize = 32;
const MAX_SPEAKER_SAMPLE_DOWNLOAD_BYTES_PER_CYCLE: u64 = 64 * 1024 * 1024;
const STALE_TEMP_FILE_AGE: Duration = Duration::from_secs(60 * 60);

pub(crate) type SpeakerDigestCache =
    HashMap<(String, String, String), (SpeakerSampleFileMeta, String)>;

fn normalize_path_for_prefix_check(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let raw = path.to_string_lossy();
        if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = raw.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn has_case_collision(parent: &Path, expected_name: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return false;
    };
    let expected_lower = expected_name.to_ascii_lowercase();
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if name != expected_name && name.to_ascii_lowercase() == expected_lower {
            return true;
        }
    }
    false
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn has_case_collision(_parent: &Path, _expected_name: &str) -> bool {
    false
}

fn sweep_stale_temp_files(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !name_str.starts_with('.') || !name_str.ends_with(".tmp") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if now
            .duration_since(modified)
            .is_ok_and(|age| age >= STALE_TEMP_FILE_AGE)
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(unix)]
fn sync_dir(dir: &Path) {
    if let Ok(file) = std::fs::File::open(dir) {
        let _ = file.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path) {}

pub struct LocalFsSpeakerSampleStore {
    root: PathBuf,
}

impl LocalFsSpeakerSampleStore {
    pub fn new(app_data_dir: impl Into<PathBuf>) -> Self {
        Self {
            root: app_data_dir.into().join(SPEAKER_PROFILES_DIR),
        }
    }

    fn profile_dir(&self, profile_id: &str) -> Result<PathBuf, SyncError> {
        if !is_safe_speaker_id(profile_id) {
            return Err(SyncError::LocalRepository(format!(
                "Invalid speaker profile id for sample store: {profile_id}"
            )));
        }
        if has_case_collision(&self.root, profile_id) {
            return Err(SyncError::LocalRepository(format!(
                "Case-colliding speaker profile id detected: {profile_id}"
            )));
        }
        Ok(self.root.join(profile_id))
    }

    fn resolve_target_path(
        &self,
        profile_id: &str,
        sample_id: &str,
        file_path: &str,
    ) -> Result<PathBuf, SyncError> {
        let profile_dir = self.profile_dir(profile_id)?;
        if !is_safe_speaker_id(sample_id) {
            return Err(SyncError::LocalRepository(format!(
                "Invalid speaker sample id for sample store: {sample_id}"
            )));
        }
        let default_name = format!("{sample_id}.wav");
        if has_case_collision(&profile_dir, &default_name) {
            return Err(SyncError::LocalRepository(format!(
                "Case-colliding speaker sample id detected: {profile_id}/{sample_id}"
            )));
        }
        let trimmed = file_path.trim();
        if !trimmed.is_empty() {
            let candidate = Path::new(trimmed);
            let normalized_candidate = normalize_path_for_prefix_check(candidate);
            let normalized_profile_dir = normalize_path_for_prefix_check(&profile_dir);
            if normalized_candidate.is_absolute()
                && !normalized_candidate
                    .components()
                    .any(|component| matches!(component, Component::ParentDir))
                && normalized_candidate.starts_with(&normalized_profile_dir)
            {
                return Ok(candidate.to_path_buf());
            }
        }
        Ok(profile_dir.join(default_name))
    }
}

impl SyncSpeakerSampleStorePort for LocalFsSpeakerSampleStore {
    fn sample_file_exists(&self, profile_id: &str, sample_id: &str, file_path: &str) -> bool {
        let Ok(target) = self.resolve_target_path(profile_id, sample_id, file_path) else {
            return false;
        };
        target.is_file()
    }

    fn sample_file_metadata(
        &self,
        profile_id: &str,
        sample_id: &str,
        file_path: &str,
    ) -> Option<SpeakerSampleFileMeta> {
        let target = self
            .resolve_target_path(profile_id, sample_id, file_path)
            .ok()?;
        let meta = std::fs::metadata(target).ok()?;
        if !meta.is_file() {
            return None;
        }
        let modified_ns = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos());
        Some(SpeakerSampleFileMeta {
            byte_size: meta.len(),
            modified_ns,
        })
    }

    fn read_sample_bytes(
        &self,
        profile_id: &str,
        sample_id: &str,
        file_path: &str,
    ) -> Result<Option<Vec<u8>>, SyncError> {
        let target = self.resolve_target_path(profile_id, sample_id, file_path)?;
        let metadata = match std::fs::metadata(&target) {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => return Ok(None),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(SyncError::LocalRepository(format!(
                    "Failed to stat speaker sample {}: {error}",
                    target.display()
                )));
            }
        };
        if metadata.len() > MAX_SYNC_SPEAKER_SAMPLE_BYTES as u64 {
            return Err(SyncError::LocalRepository(format!(
                "{OVERSIZE_SAMPLE_ERROR_PREFIX} ({} > {MAX_SYNC_SPEAKER_SAMPLE_BYTES} bytes).",
                metadata.len()
            )));
        }
        let bytes = std::fs::read(&target).map_err(|error| {
            SyncError::LocalRepository(format!(
                "Failed to read speaker sample {}: {error}",
                target.display()
            ))
        })?;
        Ok(Some(bytes))
    }

    fn write_sample_bytes_atomic(
        &self,
        profile_id: &str,
        sample_id: &str,
        bytes: &[u8],
    ) -> Result<String, SyncError> {
        if bytes.len() > MAX_SYNC_SPEAKER_SAMPLE_BYTES {
            return Err(SyncError::LocalRepository(format!(
                "{OVERSIZE_SAMPLE_ERROR_PREFIX} ({} > {MAX_SYNC_SPEAKER_SAMPLE_BYTES} bytes).",
                bytes.len()
            )));
        }
        let profile_dir = self.profile_dir(profile_id)?;
        if !is_safe_speaker_id(sample_id) {
            return Err(SyncError::LocalRepository(format!(
                "Invalid speaker sample id for sample store: {sample_id}"
            )));
        }
        std::fs::create_dir_all(&profile_dir).map_err(|error| {
            SyncError::LocalRepository(format!(
                "Failed to create speaker profile dir {}: {error}",
                profile_dir.display()
            ))
        })?;
        sweep_stale_temp_files(&profile_dir);
        let final_name = format!("{sample_id}.wav");
        if has_case_collision(&profile_dir, &final_name) {
            return Err(SyncError::LocalRepository(format!(
                "Case-colliding speaker sample id detected: {profile_id}/{sample_id}"
            )));
        }
        let final_path = profile_dir.join(final_name);
        let temp_path = profile_dir.join(format!(".{sample_id}.{}.tmp", uuid::Uuid::new_v4()));
        let write_result = (|| -> std::io::Result<()> {
            let mut file = std::fs::File::create(&temp_path)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&temp_path, &final_path)?;
            sync_dir(&profile_dir);
            Ok(())
        })();
        if let Err(error) = write_result {
            let _ = std::fs::remove_file(&temp_path);
            return Err(SyncError::LocalRepository(format!(
                "Failed to persist speaker sample {}: {error}",
                final_path.display()
            )));
        }
        Ok(final_path.to_string_lossy().into_owned())
    }

    fn delete_sample_file(
        &self,
        profile_id: &str,
        sample_id: &str,
        file_path: &str,
    ) -> Result<(), SyncError> {
        let target = self.resolve_target_path(profile_id, sample_id, file_path)?;
        match std::fs::remove_file(&target) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(SyncError::LocalRepository(format!(
                "Failed to delete speaker sample {}: {error}",
                target.display()
            ))),
        }
    }

    fn delete_profile_dir(&self, profile_id: &str) -> Result<(), SyncError> {
        let profile_dir = self.profile_dir(profile_id)?;
        match std::fs::remove_dir_all(&profile_dir) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(SyncError::LocalRepository(format!(
                "Failed to delete speaker profile dir {}: {error}",
                profile_dir.display()
            ))),
        }
    }
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpeakerSampleReconcileSummary {
    pub uploaded_blobs: u64,
    pub downloaded_blobs: u64,
    pub deleted_local_files: u64,
    pub deleted_remote_blobs: u64,
    pub skipped_oversize: u64,
    pub had_errors: bool,
}

/// Uploads any local speaker sample WAV blobs that have not yet been uploaded, then
/// records their `sample::<sampleId>` sync operations in the outbox.
///
/// Uploading blobs before emitting metadata guarantees remote state never references
/// a missing blob. Single-sample failures are logged and retried on the next cycle.
pub(crate) async fn reconcile_local_speaker_samples_before_sync(
    repository: &dyn SyncLocalRepository,
    sample_store: &dyn SyncSpeakerSampleStorePort,
    remote: &dyn SyncObjectStore,
    vault_key: &[u8],
    vault_id: &str,
    now_ms: u64,
    digest_cache: &Mutex<SpeakerDigestCache>,
) -> SpeakerSampleReconcileSummary {
    let mut summary = SpeakerSampleReconcileSummary::default();
    let samples = match repository.list_speaker_samples() {
        Ok(list) => list,
        Err(error) => {
            warn!("[Sync] Failed to list local speaker samples before sync: {error}");
            summary.had_errors = true;
            return summary;
        }
    };
    let mut verified_hashes = HashSet::new();
    let mut newly_marked_uploaded_hashes = HashSet::new();
    let mut active_cache_keys = HashSet::new();

    for sample in samples {
        if !is_safe_speaker_id(&sample.profile_id) || !is_safe_speaker_id(&sample.sample_id) {
            warn!(
                "[Sync] Skipping speaker sample with invalid id: {}/{}",
                sample.profile_id, sample.sample_id
            );
            continue;
        }
        // Empty file_path indicates a remote sample pending local download; never treat a
        // leftover default-named file on disk as a local edit to upload.
        if sample.file_path.trim().is_empty() {
            continue;
        }
        let cache_key = (
            sample.profile_id.clone(),
            sample.sample_id.clone(),
            sample.file_path.clone(),
        );
        active_cache_keys.insert(cache_key.clone());
        let file_meta = sample_store.sample_file_metadata(
            &sample.profile_id,
            &sample.sample_id,
            &sample.file_path,
        );
        if let Some(meta) = file_meta {
            if meta.byte_size == 0 {
                continue;
            }
            if meta.byte_size > MAX_SYNC_SPEAKER_SAMPLE_BYTES as u64 {
                warn!(
                    "[Sync] Skipping speaker sample {}/{} exceeding {} bytes ({} bytes).",
                    sample.profile_id,
                    sample.sample_id,
                    MAX_SYNC_SPEAKER_SAMPLE_BYTES,
                    meta.byte_size
                );
                summary.skipped_oversize += 1;
                continue;
            }
            if meta.modified_ns.is_some()
                && !sample.content_hash.is_empty()
                && sample.byte_size == meta.byte_size
            {
                let cached_matches = digest_cache
                    .lock()
                    .ok()
                    .and_then(|cache| cache.get(&cache_key).cloned())
                    .is_some_and(|(cached_meta, cached_hash)| {
                        cached_meta == meta && cached_hash == sample.content_hash
                    });
                if cached_matches
                    && repository
                        .is_speaker_blob_uploaded(&sample.content_hash)
                        .unwrap_or(false)
                {
                    continue;
                }
            }
        } else if !sample_store.sample_file_exists(
            &sample.profile_id,
            &sample.sample_id,
            &sample.file_path,
        ) {
            continue;
        }
        let bytes = match sample_store.read_sample_bytes(
            &sample.profile_id,
            &sample.sample_id,
            &sample.file_path,
        ) {
            Ok(Some(data)) => data,
            Ok(None) => continue,
            Err(error) => {
                let message = error.to_string();
                warn!(
                    "[Sync] Failed to read local speaker sample {}/{}: {message}",
                    sample.profile_id, sample.sample_id
                );
                if message.starts_with(OVERSIZE_SAMPLE_ERROR_PREFIX) {
                    summary.skipped_oversize += 1;
                } else {
                    summary.had_errors = true;
                }
                continue;
            }
        };
        if bytes.is_empty() {
            continue;
        }
        if bytes.len() > MAX_SYNC_SPEAKER_SAMPLE_BYTES {
            warn!(
                "[Sync] Skipping speaker sample {}/{} exceeding {} bytes ({} bytes).",
                sample.profile_id,
                sample.sample_id,
                MAX_SYNC_SPEAKER_SAMPLE_BYTES,
                bytes.len()
            );
            summary.skipped_oversize += 1;
            continue;
        }

        let content_hash = sha256_hex(&bytes);
        let byte_size = bytes.len() as u64;
        if let Some(meta) = file_meta
            && meta.modified_ns.is_some()
            && meta.byte_size == byte_size
            && let Ok(mut cache) = digest_cache.lock()
        {
            cache.insert(cache_key, (meta, content_hash.clone()));
        }
        let already_uploaded = repository
            .is_speaker_blob_uploaded(&content_hash)
            .unwrap_or(false);
        let hash_matches = sample.content_hash == content_hash && sample.byte_size == byte_size;
        let requires_metadata_sync = !hash_matches
            || !already_uploaded
            || newly_marked_uploaded_hashes.contains(&content_hash);

        if already_uploaded && !requires_metadata_sync && verified_hashes.contains(&content_hash) {
            continue;
        }

        // Whenever this hash has not yet been verified in the current cycle (or is not yet
        // marked uploaded), confirm the blob still exists remotely even if our local table says
        // `uploaded_at_ms IS NOT NULL` (another device may have GC'd it).
        let needs_remote_check = !already_uploaded || !verified_hashes.contains(&content_hash);

        if needs_remote_check {
            let key = match speaker_sample_blob_object_key(vault_id, &content_hash) {
                Ok(key) => key,
                Err(error) => {
                    warn!("[Sync] Invalid speaker sample blob key: {error}");
                    summary.had_errors = true;
                    continue;
                }
            };
            let aad_key = match speaker_sample_blob_aad_key(vault_id, &content_hash) {
                Ok(key) => key,
                Err(error) => {
                    warn!("[Sync] Invalid speaker sample blob AAD key: {error}");
                    summary.had_errors = true;
                    continue;
                }
            };
            let exists_remotely = match remote.head(&key).await {
                Ok(Some(_)) => true,
                Ok(None) => false,
                Err(error) => {
                    warn!("[Sync] Failed to HEAD remote speaker blob {content_hash}: {error}");
                    summary.had_errors = true;
                    continue;
                }
            };
            if !exists_remotely {
                let envelope = match seal_compressed_blob(
                    vault_key,
                    aad_key.as_str().as_bytes(),
                    &bytes,
                    MAX_SYNC_SPEAKER_SAMPLE_BYTES,
                ) {
                    Ok(env) => env,
                    Err(error) => {
                        warn!(
                            "[Sync] Failed to encrypt speaker sample {}/{}: {error}",
                            sample.profile_id, sample.sample_id
                        );
                        summary.had_errors = true;
                        continue;
                    }
                };
                match remote.put_if_absent(&key, Bytes::from(envelope)).await {
                    Ok(SyncPutResult::Created { .. }) => {
                        summary.uploaded_blobs += 1;
                        info!(
                            "[Sync] Uploaded speaker sample blob {content_hash} ({byte_size} raw bytes)"
                        );
                    }
                    Ok(SyncPutResult::AlreadyExists { .. }) => {
                        debug!("[Sync] Speaker sample blob {content_hash} already exists remotely");
                    }
                    Ok(SyncPutResult::Conflict { .. }) | Err(_) => {
                        warn!(
                            "[Sync] Failed to upload speaker sample blob {content_hash}; will retry next sync."
                        );
                        summary.had_errors = true;
                        continue;
                    }
                }
            }
            if let Err(error) =
                repository.mark_speaker_blob_uploaded(&content_hash, byte_size, now_ms)
            {
                warn!("[Sync] Failed to mark speaker blob {content_hash} uploaded: {error}");
                summary.had_errors = true;
                continue;
            }
            if !already_uploaded {
                newly_marked_uploaded_hashes.insert(content_hash.clone());
            }
            verified_hashes.insert(content_hash.clone());
        }

        if !requires_metadata_sync {
            continue;
        }

        match repository.update_speaker_sample_sync_meta(SpeakerSampleSyncMetaUpdate {
            profile_id: &sample.profile_id,
            sample_id: &sample.sample_id,
            file_path: None,
            content_hash: &content_hash,
            byte_size,
            now_ms,
            record_outbox: true,
            expected_file_path: Some(&sample.file_path),
            expected_content_hash: Some(&sample.content_hash),
        }) {
            Ok(true) => {}
            Ok(false) => {
                debug!(
                    "[Sync] Local speaker sample {}/{} changed during upload; skipping stale metadata update.",
                    sample.profile_id, sample.sample_id
                );
            }
            Err(error) => {
                warn!(
                    "[Sync] Failed to record speaker sample sync metadata for {}/{}: {error}",
                    sample.profile_id, sample.sample_id
                );
                summary.had_errors = true;
            }
        }
    }
    if let Ok(mut cache) = digest_cache.lock() {
        cache.retain(|key, _| active_cache_keys.contains(key));
    }
    summary
}

/// Applies pending local file deletions, downloads any missing remote voiceprint blobs,
/// and (when `allow_gc` is true) garbage-collects remote blobs unreferenced past the
/// 30-day retention grace period.
pub(crate) async fn reconcile_remote_speaker_samples_after_sync(
    repository: &dyn SyncLocalRepository,
    sample_store: &dyn SyncSpeakerSampleStorePort,
    remote: &dyn SyncObjectStore,
    vault_key: &[u8],
    vault_id: &str,
    now_ms: u64,
    allow_gc: bool,
) -> SpeakerSampleReconcileSummary {
    let mut summary = SpeakerSampleReconcileSummary::default();

    // 1. Delete local WAV files / profile directories for removed remote samples/profiles.
    // Acknowledge rows only after deletion succeeds so locked files are retried next cycle.
    match repository.list_pending_speaker_file_deletions() {
        Ok(deletions) => {
            let mut acked_ids = Vec::with_capacity(deletions.len());
            for deletion in deletions {
                let result = match deletion.sample_id.as_deref() {
                    Some(sample_id) => sample_store.delete_sample_file(
                        &deletion.profile_id,
                        sample_id,
                        &deletion.file_path,
                    ),
                    None => sample_store.delete_profile_dir(&deletion.profile_id),
                };
                match result {
                    Ok(()) => {
                        acked_ids.push(deletion.id);
                        summary.deleted_local_files += 1;
                    }
                    Err(error) => {
                        warn!(
                            "[Sync] Failed to delete local speaker artifact for {}/{:?}: {error}",
                            deletion.profile_id, deletion.sample_id
                        );
                        summary.had_errors = true;
                    }
                }
            }
            if let Err(error) = repository.ack_pending_speaker_file_deletions(&acked_ids) {
                warn!("[Sync] Failed to acknowledge deleted speaker artifacts: {error}");
                summary.had_errors = true;
            }
        }
        Err(error) => {
            warn!("[Sync] Failed to list pending speaker file deletions: {error}");
            summary.had_errors = true;
        }
    }

    // 2. Download missing local WAV files for synced sample metadata rows.
    let samples = match repository.list_speaker_samples() {
        Ok(list) => list,
        Err(error) => {
            warn!("[Sync] Failed to list speaker samples after sync: {error}");
            summary.had_errors = true;
            return summary;
        }
    };
    let mut downloaded_count: usize = 0;
    let mut downloaded_bytes: u64 = 0;
    let mut budget_deferred = false;
    for sample in samples {
        if !is_safe_speaker_id(&sample.profile_id)
            || !is_safe_speaker_id(&sample.sample_id)
            || !is_valid_sha256_hex(&sample.content_hash)
        {
            continue;
        }
        if !sample.file_path.trim().is_empty()
            && sample_store.sample_file_exists(
                &sample.profile_id,
                &sample.sample_id,
                &sample.file_path,
            )
        {
            continue;
        }
        if downloaded_count >= MAX_SPEAKER_SAMPLE_DOWNLOADS_PER_CYCLE
            || (downloaded_count > 0
                && downloaded_bytes.saturating_add(sample.byte_size)
                    > MAX_SPEAKER_SAMPLE_DOWNLOAD_BYTES_PER_CYCLE)
        {
            debug!(
                "[Sync] Deferring remaining speaker sample downloads until next sync (budget reached: {downloaded_count} files, {downloaded_bytes} bytes)."
            );
            budget_deferred = true;
            break;
        }
        let key = match speaker_sample_blob_object_key(vault_id, &sample.content_hash) {
            Ok(key) => key,
            Err(error) => {
                warn!("[Sync] Invalid remote speaker blob key: {error}");
                summary.had_errors = true;
                continue;
            }
        };
        let aad_key = match speaker_sample_blob_aad_key(vault_id, &sample.content_hash) {
            Ok(key) => key,
            Err(error) => {
                warn!("[Sync] Invalid remote speaker blob AAD key: {error}");
                summary.had_errors = true;
                continue;
            }
        };
        let object = match remote.get(&key).await {
            Ok(Some(obj)) => obj,
            Ok(None) => {
                warn!(
                    "[Sync] Remote speaker sample blob {} not found for {}/{}; will retry next sync.",
                    sample.content_hash, sample.profile_id, sample.sample_id
                );
                summary.had_errors = true;
                continue;
            }
            Err(error) => {
                warn!(
                    "[Sync] Failed to download remote speaker blob {} for {}/{}: {error}",
                    sample.content_hash, sample.profile_id, sample.sample_id
                );
                summary.had_errors = true;
                continue;
            }
        };
        let plaintext = match open_compressed_blob(
            vault_key,
            aad_key.as_str().as_bytes(),
            &object.bytes,
            MAX_SYNC_SPEAKER_SAMPLE_BYTES,
        ) {
            Ok(bytes) => bytes,
            Err(error) => {
                warn!(
                    "[Sync] Failed to decrypt speaker sample blob {}: {error}",
                    sample.content_hash
                );
                summary.had_errors = true;
                continue;
            }
        };
        let actual_hash = sha256_hex(&plaintext);
        let actual_size = plaintext.len() as u64;
        if actual_hash != sample.content_hash
            || (sample.byte_size > 0 && actual_size != sample.byte_size)
        {
            warn!(
                "[Sync] Downloaded speaker sample blob integrity mismatch for {}/{}: expected {} ({}), got {} ({}).",
                sample.profile_id,
                sample.sample_id,
                sample.content_hash,
                sample.byte_size,
                actual_hash,
                actual_size
            );
            summary.had_errors = true;
            continue;
        }
        match repository.speaker_sample_matches(
            &sample.profile_id,
            &sample.sample_id,
            &sample.file_path,
            &sample.content_hash,
        ) {
            Ok(true) => {}
            Ok(false) => {
                debug!(
                    "[Sync] Skipping downloaded speaker sample {}/{}: row changed during download.",
                    sample.profile_id, sample.sample_id
                );
                continue;
            }
            Err(error) => {
                warn!(
                    "[Sync] Failed to verify speaker sample {}/{} before write: {error}",
                    sample.profile_id, sample.sample_id
                );
                summary.had_errors = true;
                continue;
            }
        }
        let written_path = match sample_store.write_sample_bytes_atomic(
            &sample.profile_id,
            &sample.sample_id,
            &plaintext,
        ) {
            Ok(path) => path,
            Err(error) => {
                warn!(
                    "[Sync] Failed to write downloaded speaker sample {}/{}: {error}",
                    sample.profile_id, sample.sample_id
                );
                summary.had_errors = true;
                continue;
            }
        };
        match repository.update_speaker_sample_sync_meta(SpeakerSampleSyncMetaUpdate {
            profile_id: &sample.profile_id,
            sample_id: &sample.sample_id,
            file_path: Some(&written_path),
            content_hash: &sample.content_hash,
            byte_size: actual_size,
            now_ms,
            record_outbox: false,
            expected_file_path: Some(&sample.file_path),
            expected_content_hash: Some(&sample.content_hash),
        }) {
            Ok(true) => {}
            Ok(false) => {
                debug!(
                    "[Sync] Local speaker sample {}/{} changed during download write; rolling back new file.",
                    sample.profile_id, sample.sample_id
                );
                if sample.file_path.is_empty() || written_path != sample.file_path {
                    let _ = sample_store.delete_sample_file(
                        &sample.profile_id,
                        &sample.sample_id,
                        &written_path,
                    );
                }
                continue;
            }
            Err(error) => {
                warn!(
                    "[Sync] Failed to update local file_path for speaker sample {}/{}: {error}",
                    sample.profile_id, sample.sample_id
                );
                let _ = sample_store.delete_sample_file(
                    &sample.profile_id,
                    &sample.sample_id,
                    &written_path,
                );
                summary.had_errors = true;
                continue;
            }
        }
        let _ = repository.mark_speaker_blob_uploaded(&sample.content_hash, actual_size, now_ms);
        downloaded_count += 1;
        downloaded_bytes = downloaded_bytes.saturating_add(actual_size);
        summary.downloaded_blobs += 1;
    }

    // 3. Reference-safe delayed GC (30-day grace period).
    if allow_gc && !summary.had_errors && !budget_deferred {
        run_speaker_blob_gc(repository, remote, vault_id, now_ms, &mut summary).await;
    }

    summary
}

async fn run_speaker_blob_gc(
    repository: &dyn SyncLocalRepository,
    remote: &dyn SyncObjectStore,
    vault_id: &str,
    now_ms: u64,
    summary: &mut SpeakerSampleReconcileSummary,
) {
    let prefix = match speaker_sample_blobs_prefix(vault_id) {
        Ok(prefix) => prefix,
        Err(error) => {
            warn!("[Sync] Failed to build speaker blob GC prefix: {error}");
            return;
        }
    };
    let mut known_remote_hashes = Vec::new();
    let mut remote_etags: HashMap<String, Option<String>> = HashMap::new();
    let mut continuation = None;
    loop {
        let page = match remote.list(&prefix, continuation.as_deref()).await {
            Ok(page) => page,
            Err(error) => {
                warn!("[Sync] Failed to list remote speaker blobs for GC: {error}");
                return;
            }
        };
        for meta in page.objects {
            if let Ok(Some(hash)) = parse_speaker_sample_blob_key(&meta.key, vault_id) {
                remote_etags.insert(hash.clone(), meta.etag);
                known_remote_hashes.push(hash);
            }
        }
        match page.continuation {
            Some(next) if !next.is_empty() => continuation = Some(next),
            _ => break,
        }
    }
    let unreferenced = match repository.reconcile_speaker_blob_refs(&known_remote_hashes, now_ms) {
        Ok(list) => list,
        Err(error) => {
            warn!("[Sync] Failed to reconcile speaker blob refs for GC: {error}");
            return;
        }
    };
    for blob in unreferenced {
        let Some(unreferenced_at_ms) = blob.unreferenced_at_ms else {
            continue;
        };
        if now_ms < unreferenced_at_ms
            || now_ms.saturating_sub(unreferenced_at_ms) < SPEAKER_SAMPLE_BLOB_RETENTION_MS
        {
            continue;
        }
        let Ok(key) = speaker_sample_blob_object_key(vault_id, &blob.content_hash) else {
            continue;
        };
        let expected_etag = remote_etags
            .get(&blob.content_hash)
            .and_then(|etag| etag.as_deref());
        match remote.delete(&key, expected_etag).await {
            Ok(SyncDeleteResult::Deleted) | Ok(SyncDeleteResult::NotFound) => {
                let _ = repository.remove_speaker_blob_ref(&blob.content_hash);
                summary.deleted_remote_blobs += 1;
                info!(
                    "[Sync] Garbage-collected unreferenced speaker sample blob {}",
                    blob.content_hash
                );
            }
            Ok(SyncDeleteResult::Conflict { .. }) => {
                debug!(
                    "[Sync] Speaker sample blob {} GC conflicted; will retry later.",
                    blob.content_hash
                );
            }
            Err(error) => {
                warn!(
                    "[Sync] Failed to delete expired speaker sample blob {}: {error}",
                    blob.content_hash
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_target_path_guards_traversal_and_normalizes_windows_verbatim_prefix() {
        let base = if cfg!(windows) {
            PathBuf::from(r"\\?\C:\sona-data")
        } else {
            PathBuf::from("/tmp/sona-data")
        };
        let store = LocalFsSpeakerSampleStore::new(&base);

        // Traversal and sibling prefix fall back to safe default {sample_id}.wav
        let traversal = store
            .resolve_target_path(
                "prof-1",
                "samp-1",
                if cfg!(windows) {
                    r"C:\sona-data\speaker-profiles\prof-1\..\other\evil.wav"
                } else {
                    "/tmp/sona-data/speaker-profiles/prof-1/../other/evil.wav"
                },
            )
            .unwrap();
        assert!(traversal.ends_with("samp-1.wav"));

        let sibling = store
            .resolve_target_path(
                "prof-1",
                "samp-1",
                if cfg!(windows) {
                    r"C:\sona-data\speaker-profiles\prof-10\evil.wav"
                } else {
                    "/tmp/sona-data/speaker-profiles/prof-10/evil.wav"
                },
            )
            .unwrap();
        assert!(sibling.ends_with("samp-1.wav"));

        // Matching non-verbatim Windows path should be accepted against verbatim store root.
        #[cfg(windows)]
        {
            let accepted = store
                .resolve_target_path(
                    "prof-1",
                    "samp-1",
                    r"C:\sona-data\speaker-profiles\prof-1\custom.wav",
                )
                .unwrap();
            assert_eq!(
                accepted,
                PathBuf::from(r"C:\sona-data\speaker-profiles\prof-1\custom.wav")
            );
        }
    }
}
