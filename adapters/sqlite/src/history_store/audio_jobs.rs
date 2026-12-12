use fs3::FileExt;
use sona_core::history::HistoryAudioJob;
use sona_core::history::mutation_repository::HistoryMutationError;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

struct AudioJobLease {
    _file: File,
    history_id: Option<String>,
}

fn leases() -> &'static Mutex<HashMap<PathBuf, AudioJobLease>> {
    static LEASES: OnceLock<Mutex<HashMap<PathBuf, AudioJobLease>>> = OnceLock::new();
    LEASES.get_or_init(Default::default)
}

fn io_error(error: impl std::fmt::Display) -> HistoryMutationError {
    HistoryMutationError::Internal(format!("History audio storage failed: {error}"))
}

pub(super) fn job_dir(history_dir: &Path, token: &str) -> Result<PathBuf, HistoryMutationError> {
    let parsed = uuid::Uuid::parse_str(token)
        .map_err(|_| HistoryMutationError::InvalidRequest("Invalid audio task token".into()))?;
    if parsed.to_string() != token {
        return Err(HistoryMutationError::InvalidRequest(
            "Invalid audio task token".into(),
        ));
    }
    Ok(history_dir.join(".audio-jobs").join(token))
}

pub(super) fn prepare(history_dir: &Path) -> Result<HistoryAudioJob, HistoryMutationError> {
    fs::create_dir_all(history_dir).map_err(io_error)?;
    let history_dir = history_dir.canonicalize().map_err(io_error)?;
    let token = uuid::Uuid::new_v4().to_string();
    let directory = job_dir(&history_dir, &token)?;
    fs::create_dir_all(&directory).map_err(io_error)?;
    let lease = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(directory.join("lease"))
        .map_err(io_error)?;
    lease.lock_exclusive().map_err(io_error)?;
    leases().lock().map_err(io_error)?.insert(
        directory.clone(),
        AudioJobLease {
            _file: lease,
            history_id: None,
        },
    );
    Ok(HistoryAudioJob {
        token,
        audio_absolute_path: directory.join("audio.wav").to_string_lossy().into_owned(),
    })
}

pub(super) fn bind_job(
    history_dir: &Path,
    token: &str,
    history_id: &str,
) -> Result<PathBuf, HistoryMutationError> {
    let directory = job_dir(&history_dir.canonicalize().map_err(io_error)?, token)?;
    let mut active = leases().lock().map_err(io_error)?;
    let lease = active
        .get_mut(&directory)
        .ok_or_else(|| HistoryMutationError::InvalidRequest("Audio task has expired".into()))?;
    if lease
        .history_id
        .as_deref()
        .is_some_and(|bound| bound != history_id)
    {
        return Err(HistoryMutationError::InvalidRequest(
            "Audio task already bound to another history record".into(),
        ));
    }
    lease.history_id = Some(history_id.to_owned());
    Ok(directory)
}

pub(super) fn discard(history_dir: &Path, token: &str) -> Result<(), HistoryMutationError> {
    let directory = job_dir(&history_dir.canonicalize().map_err(io_error)?, token)?;
    let mut active = leases().lock().map_err(io_error)?;
    let audio_path = directory.join("audio.wav");
    if active.contains_key(&directory) {
        if audio_path.exists() {
            fs::remove_file(&audio_path).map_err(io_error)?;
        }
        drop(active.remove(&directory));
    } else if directory.exists() {
        let lease = OpenOptions::new()
            .read(true)
            .write(true)
            .open(directory.join("lease"))
            .map_err(io_error)?;
        lease.try_lock_exclusive().map_err(|_| {
            HistoryMutationError::InvalidRequest("Audio task is owned by another process".into())
        })?;
        drop(lease);
    }
    if directory.exists() {
        fs::remove_dir_all(directory).map_err(io_error)?;
    }
    Ok(())
}

pub(super) fn cleanup(history_dir: &Path) -> Result<(), HistoryMutationError> {
    let root = history_dir.join(".audio-jobs");
    if !root.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(root).map_err(io_error)? {
        let entry = entry.map_err(io_error)?;
        let directory = entry.path();
        if !entry.file_type().map_err(io_error)?.is_dir() {
            continue;
        }
        let canonical = directory.canonicalize().map_err(io_error)?;
        if leases().lock().map_err(io_error)?.contains_key(&canonical) {
            continue;
        }
        let lease = match OpenOptions::new()
            .read(true)
            .write(true)
            .open(directory.join("lease"))
        {
            Ok(lease) => lease,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                // Allocation and cleanup share the history lock, so this task
                // was interrupted before acquiring its lease.
                fs::remove_dir_all(directory).map_err(io_error)?;
                continue;
            }
            Err(_) => continue,
        };
        if lease.try_lock_exclusive().is_err() {
            continue;
        }
        // The history file lock serializes cleanup with allocation and commit.
        drop(lease);
        fs::remove_dir_all(directory).map_err(io_error)?;
    }
    Ok(())
}

pub(super) fn completed_wav(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut header = [0u8; 44];
    if file.read_exact(&mut header).is_err() {
        return false;
    }
    let Ok(metadata) = file.metadata() else {
        return false;
    };
    let data_bytes = u32::from_le_bytes(header[40..44].try_into().unwrap());
    let sample_rate = u32::from_le_bytes(header[24..28].try_into().unwrap());
    &header[..4] == b"RIFF"
        && &header[8..16] == b"WAVEfmt "
        && u32::from_le_bytes(header[4..8].try_into().unwrap()) as u64 + 8 == metadata.len()
        && u32::from_le_bytes(header[16..20].try_into().unwrap()) == 16
        && header[20..24] == [1, 0, 1, 0]
        && header[32..36] == [2, 0, 16, 0]
        && sample_rate > 0
        && sample_rate.checked_mul(2)
            == Some(u32::from_le_bytes(header[28..32].try_into().unwrap()))
        && &header[36..40] == b"data"
        && data_bytes % 2 == 0
        && data_bytes as u64 + 44 == metadata.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_removes_abandoned_jobs_and_skips_active_process_leases() {
        let root = tempfile::tempdir().unwrap();
        let active = prepare(root.path()).unwrap();
        let abandoned = prepare(root.path()).unwrap();
        let abandoned_dir =
            job_dir(&root.path().canonicalize().unwrap(), &abandoned.token).unwrap();
        drop(leases().lock().unwrap().remove(&abandoned_dir));
        cleanup(root.path()).unwrap();
        assert!(!abandoned_dir.exists());
        assert!(job_dir(root.path(), &active.token).unwrap().exists());
        discard(root.path(), &active.token).unwrap();
    }

    #[test]
    fn cleanup_skips_externally_locked_task() {
        let root = tempfile::tempdir().unwrap();
        let token = uuid::Uuid::new_v4().to_string();
        let directory = job_dir(root.path(), &token).unwrap();
        fs::create_dir_all(&directory).unwrap();
        let lease = File::create(directory.join("lease")).unwrap();
        lease.lock_exclusive().unwrap();
        cleanup(root.path()).unwrap();
        assert!(directory.exists());
        drop(lease);
        cleanup(root.path()).unwrap();
        assert!(!directory.exists());
    }

    #[test]
    fn cleanup_removes_tasks_interrupted_before_lease_creation() {
        let root = tempfile::tempdir().unwrap();
        let token = uuid::Uuid::new_v4().to_string();
        let directory = job_dir(root.path(), &token).unwrap();
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("audio.wav"), b"unfinished").unwrap();
        cleanup(root.path()).unwrap();
        assert!(!directory.exists());
    }
}
