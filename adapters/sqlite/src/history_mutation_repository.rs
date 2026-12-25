use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sona_core::history::mutation_repository::{
    HistoryCommitTranscriptEditRequest, HistoryCommitTranscriptEditResult,
    HistoryCompleteLiveDraftRequest, HistoryCreateTranscriptSnapshotRequest,
    HistoryDeleteTranscriptSnapshotRequest, HistoryMutationError, HistoryMutationRepository,
    HistoryPurgeItemsRequest, HistoryRestoreItemsRequest, HistoryTrashItemsRequest,
    HistoryUpdateItemMetaRequest, HistoryUpdateProjectAssignmentsRequest,
    HistoryUpdateTranscriptRequest, HistoryUpdateTranscriptSnapshotMetaRequest,
};
use sona_core::history::{
    HistoryCreateLiveDraftRequest, HistoryIdGenerator, HistoryItemRecord,
    HistorySaveImportedFileRequest, HistorySaveRecordingRequest, LiveRecordingDraftResult,
    TranscriptSnapshotMetadata,
};
use sona_core::ports::time::ClockPort;

use crate::{Database, DatabaseError, history_store::SqliteHistoryStore};

type DatabaseProvider =
    dyn Fn(&Path) -> Result<Arc<Database>, DatabaseError> + Send + Sync + 'static;

#[derive(Clone)]
pub struct DeferredSqliteHistoryMutationRepository {
    app_local_data_dir: PathBuf,
    database_provider: Option<Arc<DatabaseProvider>>,
    clock: Arc<dyn ClockPort>,
    ids: Arc<dyn HistoryIdGenerator>,
}

impl DeferredSqliteHistoryMutationRepository {
    pub fn new(
        app_local_data_dir: PathBuf,
        clock: Arc<dyn ClockPort>,
        ids: Arc<dyn HistoryIdGenerator>,
    ) -> Self {
        Self {
            app_local_data_dir,
            database_provider: None,
            clock,
            ids,
        }
    }

    pub fn with_database_provider(
        app_local_data_dir: PathBuf,
        clock: Arc<dyn ClockPort>,
        ids: Arc<dyn HistoryIdGenerator>,
        provider: impl Fn(&Path) -> Result<Arc<Database>, DatabaseError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            app_local_data_dir,
            database_provider: Some(Arc::new(provider)),
            clock,
            ids,
        }
    }

    fn with_store<T>(
        &self,
        operation: impl FnOnce(&SqliteHistoryStore) -> Result<T, HistoryMutationError>,
    ) -> Result<T, HistoryMutationError> {
        let database = match &self.database_provider {
            Some(provider) => provider(&self.app_local_data_dir),
            None => Database::open(&self.app_local_data_dir).map(Arc::new),
        }
        .map_err(HistoryMutationError::from)?;
        let store = SqliteHistoryStore::with_environment(
            self.app_local_data_dir.clone(),
            database,
            Arc::clone(&self.clock),
            Arc::clone(&self.ids),
        );
        operation(&store)
    }
}

impl fmt::Debug for DeferredSqliteHistoryMutationRepository {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DeferredSqliteHistoryMutationRepository")
            .field("app_local_data_dir", &self.app_local_data_dir)
            .field("has_database_provider", &self.database_provider.is_some())
            .finish()
    }
}

impl HistoryMutationRepository for DeferredSqliteHistoryMutationRepository {
    fn prepare_audio(&self) -> Result<sona_core::history::HistoryAudioJob, HistoryMutationError> {
        self.with_store(HistoryMutationRepository::prepare_audio)
    }

    fn discard_audio(&self, token: &str) -> Result<(), HistoryMutationError> {
        self.with_store(|store| HistoryMutationRepository::discard_audio(store, token))
    }

    fn create_live_draft(
        &self,
        request: HistoryCreateLiveDraftRequest,
    ) -> Result<LiveRecordingDraftResult, HistoryMutationError> {
        self.with_store(|store| HistoryMutationRepository::create_live_draft(store, request))
    }

    fn complete_live_draft(
        &self,
        request: HistoryCompleteLiveDraftRequest,
    ) -> Result<HistoryItemRecord, HistoryMutationError> {
        self.with_store(|store| HistoryMutationRepository::complete_live_draft(store, request))
    }

    fn save_recording(
        &self,
        request: HistorySaveRecordingRequest,
    ) -> Result<HistoryItemRecord, HistoryMutationError> {
        if let Some(native_audio_path) = request.native_audio_path.as_deref() {
            validate_copy_source("native recording source file", native_audio_path)?;
        }
        self.with_store(|store| HistoryMutationRepository::save_recording(store, request))
    }

    fn save_imported_file(
        &self,
        request: HistorySaveImportedFileRequest,
    ) -> Result<HistoryItemRecord, HistoryMutationError> {
        let is_url_stream = sona_core::history::is_network_url(&request.source_path)
            && request.converted_source_path.is_none();
        if request.audio.is_none() && !is_url_stream {
            let copy_source = request
                .converted_source_path
                .as_deref()
                .unwrap_or(&request.source_path);
            validate_copy_source("import source file", copy_source)?;
        }
        self.with_store(|store| HistoryMutationRepository::save_imported_file(store, request))
    }

    fn trash_items(&self, request: HistoryTrashItemsRequest) -> Result<(), HistoryMutationError> {
        self.with_store(|store| HistoryMutationRepository::trash_items(store, request))
    }

    fn restore_items(
        &self,
        request: HistoryRestoreItemsRequest,
    ) -> Result<(), HistoryMutationError> {
        self.with_store(|store| HistoryMutationRepository::restore_items(store, request))
    }

    fn purge_items(&self, request: HistoryPurgeItemsRequest) -> Result<(), HistoryMutationError> {
        self.with_store(|store| HistoryMutationRepository::purge_items(store, request))
    }

    fn update_transcript(
        &self,
        request: HistoryUpdateTranscriptRequest,
    ) -> Result<HistoryItemRecord, HistoryMutationError> {
        self.with_store(|store| HistoryMutationRepository::update_transcript(store, request))
    }

    fn create_transcript_snapshot(
        &self,
        request: HistoryCreateTranscriptSnapshotRequest,
    ) -> Result<TranscriptSnapshotMetadata, HistoryMutationError> {
        self.with_store(|store| {
            HistoryMutationRepository::create_transcript_snapshot(store, request)
        })
    }

    fn update_transcript_snapshot_meta(
        &self,
        request: HistoryUpdateTranscriptSnapshotMetaRequest,
    ) -> Result<TranscriptSnapshotMetadata, HistoryMutationError> {
        self.with_store(|store| {
            HistoryMutationRepository::update_transcript_snapshot_meta(store, request)
        })
    }

    fn delete_transcript_snapshot(
        &self,
        request: HistoryDeleteTranscriptSnapshotRequest,
    ) -> Result<(), HistoryMutationError> {
        self.with_store(|store| {
            HistoryMutationRepository::delete_transcript_snapshot(store, request)
        })
    }

    fn commit_transcript_edit(
        &self,
        request: HistoryCommitTranscriptEditRequest,
    ) -> Result<HistoryCommitTranscriptEditResult, HistoryMutationError> {
        self.with_store(|store| HistoryMutationRepository::commit_transcript_edit(store, request))
    }

    fn update_item_meta(
        &self,
        request: HistoryUpdateItemMetaRequest,
    ) -> Result<(), HistoryMutationError> {
        self.with_store(|store| HistoryMutationRepository::update_item_meta(store, request))
    }

    fn update_project_assignments(
        &self,
        request: HistoryUpdateProjectAssignmentsRequest,
    ) -> Result<(), HistoryMutationError> {
        self.with_store(|store| {
            HistoryMutationRepository::update_project_assignments(store, request)
        })
    }
}

fn validate_copy_source(label: &str, path: &str) -> Result<(), HistoryMutationError> {
    if Path::new(path).is_file() {
        Ok(())
    } else {
        Err(HistoryMutationError::InvalidRequest(format!(
            "{label} does not exist or is not a file: {path}"
        )))
    }
}
