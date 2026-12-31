//! Shared UI-agnostic desktop runtime for Sona.
//!
//! This crate composes domain services, SQLite persistence, network proxy
//! synchronization, path resolution, logging formatting, media server registry,
//! and native audio playback without depending on any UI framework (`tauri` or
//! `gpui-kit`).

pub mod batch;
pub mod capture;
pub mod database;
pub mod diagnostics;
pub mod error;
pub mod logging;
pub mod network;
pub mod paths;
pub mod playback;
pub mod runtime;
pub mod time;

pub use batch::{
    BatchQueueError, BatchQueueItem, BatchQueueManager, BatchQueueStatus, BatchQueueSummary,
    BatchSourceKind, TranscriptionOptionsSnapshot, validate_media_file_sync,
};
pub use capture::{
    CaptureError, CaptureSourceKind, LiveCaptureManager, LiveCaptureSnapshot, Pcm16WavWriter,
    RecordedAudioArtifact,
};
pub use database::{
    DATABASE_FILE_NAMES, DesktopSqliteState, LegacyDatabaseAction, backup_and_reset_database,
    open_and_migrate_sqlite_for_path_with_prompt,
};
pub use diagnostics::{DesktopDiagnosticsReport, DiagnosticCheckItem, DiagnosticSeverity};
pub use error::{DesktopRuntimeError, NetworkClientError};
pub use paths::{
    DEFAULT_APP_IDENTIFIER, DesktopPaths, StorageDirectoriesInfo,
    get_storage_directories_info_for_path,
};
pub use playback::{
    AudioFileMetadata, NativeAudioPlayer, PlaybackError, PlaybackSnapshot, UiSoundCue,
    WsolaStretcher, probe_audio_metadata,
};
pub use runtime::{
    AudioDevicesSnapshot, DesktopRuntime, DesktopRuntimeBuilder, StorageDiskBreakdown,
};
