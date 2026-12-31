use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DesktopRuntimeError {
    #[error("Database error: {0}")]
    Database(#[from] sona_sqlite::DatabaseError),

    #[error("Config error: {0}")]
    Config(#[from] sona_core::config::ConfigError),

    #[error("Project error: {0}")]
    Project(#[from] sona_core::project::ProjectError),

    #[error("History query error: {0}")]
    HistoryQuery(#[from] sona_core::history::query_repository::HistoryQueryError),

    #[error("History mutation error: {0}")]
    HistoryMutation(#[from] sona_core::history::mutation_repository::HistoryMutationError),

    #[error("Audio capture/device error: {0}")]
    AudioCapture(#[from] sona_audio_capture::AudioCaptureError),

    #[error("Live capture error: {0}")]
    Capture(#[from] crate::capture::CaptureError),

    #[error("Batch queue error: {0}")]
    BatchQueue(#[from] crate::batch::BatchQueueError),

    #[error("Export error: {0}")]
    Export(#[from] sona_core::export::ExportError),

    #[error("Dashboard error: {0}")]
    Dashboard(#[from] sona_core::dashboard::DashboardError),

    #[error("Automation error: {0}")]
    Automation(#[from] sona_core::automation::AutomationError),

    #[error("Audio playback error: {0}")]
    Playback(#[from] crate::playback::PlaybackError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Path resolution error: {0}")]
    PathResolution(String),

    #[error("State lock poisoned: {0}")]
    LockPoisoned(String),

    #[error("Network client error: {0}")]
    Network(#[from] NetworkClientError),

    #[error("Database backup/reset cancelled by user for legacy schema v{found} < v{minimum}")]
    LegacyDatabaseCancelled { found: i64, minimum: i64 },

    #[error("Required runtime directory missing: {0}")]
    MissingDirectory(PathBuf),
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum NetworkClientError {
    #[error("Failed to build proxy-aware HTTP client: {0}")]
    Build(String),
}
