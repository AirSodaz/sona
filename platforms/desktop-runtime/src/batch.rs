use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BatchQueueError {
    #[error("Invalid media URL: {0}")]
    InvalidUrl(String),
    #[error("Batch queue item not found: {0}")]
    NotFound(String),
    #[error("Batch queue state lock poisoned")]
    LockPoisoned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionOptionsSnapshot {
    pub model_id: String,
    pub source_language: String,
    pub translation_target: Option<String>,
    pub enable_diarization: bool,
    pub auto_polish: bool,
    pub project_id: Option<String>,
}

impl Default for TranscriptionOptionsSnapshot {
    fn default() -> Self {
        Self {
            model_id: "auto".to_string(),
            source_language: "auto".to_string(),
            translation_target: None,
            enable_diarization: false,
            auto_polish: false,
            project_id: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BatchSourceKind {
    LocalFile { path: PathBuf },
    UrlStream { url: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum BatchQueueStatus {
    Queued,
    Running { progress_pct: u8 },
    Completed { history_id: String },
    Failed { error: String },
    Cancelled,
}

impl BatchQueueStatus {
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Completed { .. } | Self::Failed { .. } | Self::Cancelled
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchQueueItem {
    pub id: String,
    pub title: String,
    pub source: BatchSourceKind,
    pub duration_secs: Option<f64>,
    pub media_valid: bool,
    pub status: BatchQueueStatus,
    pub created_at_ms: u64,
    pub options: TranscriptionOptionsSnapshot,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BatchQueueSummary {
    pub total: usize,
    pub running: usize,
    pub queued: usize,
    pub completed: usize,
    pub failed: usize,
}

/// Thread-safe queue coordinating batch local file imports and remote URL
/// stream transcription jobs.
#[derive(Clone, Default)]
pub struct BatchQueueManager {
    items: Arc<Mutex<Vec<BatchQueueItem>>>,
    next_seq: Arc<AtomicU64>,
}

impl BatchQueueManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enqueue_local_files(
        &self,
        paths: Vec<PathBuf>,
        options: TranscriptionOptionsSnapshot,
    ) -> Result<Vec<BatchQueueItem>, BatchQueueError> {
        let mut created = Vec::with_capacity(paths.len());
        let now = crate::time::unix_timestamp_millis();

        for path in paths {
            let title = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Untitled media")
                .to_string();
            let media_valid = validate_media_file_sync(&path);
            let duration_secs = crate::playback::probe_audio_metadata(&path)
                .ok()
                .map(|m| m.duration_ms as f64 / 1000.0);
            let seq = self.next_seq.fetch_add(1, Ordering::Relaxed) + 1;
            let item = BatchQueueItem {
                id: format!("batch-{now}-{seq}"),
                title,
                source: BatchSourceKind::LocalFile { path },
                duration_secs,
                media_valid,
                status: BatchQueueStatus::Queued,
                created_at_ms: now,
                options: options.clone(),
            };
            created.push(item);
        }

        let mut guard = self
            .items
            .lock()
            .map_err(|_| BatchQueueError::LockPoisoned)?;
        guard.extend(created.iter().cloned());
        Ok(created)
    }

    pub fn enqueue_url_stream(
        &self,
        url: &str,
        title: Option<String>,
        options: TranscriptionOptionsSnapshot,
    ) -> Result<BatchQueueItem, BatchQueueError> {
        let trimmed = url.trim();
        let lower = trimmed.to_ascii_lowercase();
        let valid_scheme = lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("rtsp://")
            || lower.starts_with("rtmp://");
        if trimmed.is_empty() || !valid_scheme {
            return Err(BatchQueueError::InvalidUrl(trimmed.to_string()));
        }

        let derived_title = title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| {
                trimmed
                    .rsplit('/')
                    .next()
                    .filter(|seg| !seg.is_empty())
                    .unwrap_or(trimmed)
                    .to_string()
            });

        let now = crate::time::unix_timestamp_millis();
        let seq = self.next_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let item = BatchQueueItem {
            id: format!("stream-{now}-{seq}"),
            title: derived_title,
            source: BatchSourceKind::UrlStream {
                url: trimmed.to_string(),
            },
            duration_secs: None,
            media_valid: true,
            status: BatchQueueStatus::Queued,
            created_at_ms: now,
            options,
        };

        let mut guard = self
            .items
            .lock()
            .map_err(|_| BatchQueueError::LockPoisoned)?;
        guard.push(item.clone());
        Ok(item)
    }

    pub fn list(&self) -> Vec<BatchQueueItem> {
        self.items.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn summary(&self) -> BatchQueueSummary {
        let Ok(guard) = self.items.lock() else {
            return BatchQueueSummary::default();
        };
        let mut s = BatchQueueSummary {
            total: guard.len(),
            ..BatchQueueSummary::default()
        };
        for item in guard.iter() {
            match item.status {
                BatchQueueStatus::Running { .. } => s.running += 1,
                BatchQueueStatus::Queued => s.queued += 1,
                BatchQueueStatus::Completed { .. } => s.completed += 1,
                BatchQueueStatus::Failed { .. } | BatchQueueStatus::Cancelled => s.failed += 1,
            }
        }
        s
    }

    pub fn set_status(
        &self,
        id: &str,
        status: BatchQueueStatus,
    ) -> Result<BatchQueueItem, BatchQueueError> {
        let mut guard = self
            .items
            .lock()
            .map_err(|_| BatchQueueError::LockPoisoned)?;
        let item = guard
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or_else(|| BatchQueueError::NotFound(id.to_string()))?;
        item.status = status;
        Ok(item.clone())
    }

    pub fn cancel(&self, id: &str) -> Result<BatchQueueItem, BatchQueueError> {
        self.set_status(id, BatchQueueStatus::Cancelled)
    }

    pub fn retry(&self, id: &str) -> Result<BatchQueueItem, BatchQueueError> {
        self.set_status(id, BatchQueueStatus::Queued)
    }

    pub fn remove(&self, id: &str) -> bool {
        let Ok(mut guard) = self.items.lock() else {
            return false;
        };
        let before = guard.len();
        guard.retain(|i| i.id != id);
        guard.len() != before
    }

    pub fn clear_completed(&self) -> usize {
        let Ok(mut guard) = self.items.lock() else {
            return 0;
        };
        let before = guard.len();
        guard.retain(|i| !i.status.is_terminal());
        before.saturating_sub(guard.len())
    }
}

/// Synchronously validates whether a file is an audio/video file by inspecting
/// its magic bytes through `sona_core::runtime::media_detector`, with a
/// fallback to known media extensions for empty/unopened placeholder paths.
pub fn validate_media_file_sync(path: &Path) -> bool {
    if let Ok(mut file) = std::fs::File::open(path) {
        use std::io::Read as _;
        let mut buf = [0u8; 8192];
        if let Ok(n) = file.read(&mut buf)
            && n > 0
            && sona_core::runtime::media_detector::is_valid_media_bytes(&buf[..n])
        {
            return true;
        }
    }
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some(
            "mp3"
                | "wav"
                | "m4a"
                | "aac"
                | "flac"
                | "ogg"
                | "opus"
                | "wma"
                | "mp4"
                | "mkv"
                | "mov"
                | "webm"
                | "avi"
                | "ts"
                | "m4v"
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enqueues_files_and_urls_and_tracks_status_transitions() {
        let q = BatchQueueManager::new();
        let files = q
            .enqueue_local_files(
                vec![PathBuf::from("interview.mp3"), PathBuf::from("notes.txt")],
                TranscriptionOptionsSnapshot::default(),
            )
            .unwrap();
        assert_eq!(files.len(), 2);
        assert!(files[0].media_valid);
        assert!(!files[1].media_valid);

        let stream = q
            .enqueue_url_stream(
                "https://example.com/live/talk.m3u8",
                Some("Keynote".into()),
                TranscriptionOptionsSnapshot::default(),
            )
            .unwrap();
        assert_eq!(stream.title, "Keynote");

        assert!(
            q.enqueue_url_stream(
                "ftp://invalid",
                None,
                TranscriptionOptionsSnapshot::default()
            )
            .is_err()
        );

        q.set_status(&files[0].id, BatchQueueStatus::Running { progress_pct: 50 })
            .unwrap();
        q.set_status(
            &files[1].id,
            BatchQueueStatus::Completed {
                history_id: "h-1".into(),
            },
        )
        .unwrap();

        let summary = q.summary();
        assert_eq!(summary.total, 3);
        assert_eq!(summary.running, 1);
        assert_eq!(summary.queued, 1);
        assert_eq!(summary.completed, 1);

        assert_eq!(q.clear_completed(), 1);
        assert_eq!(q.list().len(), 2);
    }
}
