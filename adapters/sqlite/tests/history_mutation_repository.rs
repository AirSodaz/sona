use std::sync::Arc;

use sona_application::history::HistoryMutationService;
use sona_core::history::mutation_repository::{HistoryMutationError, HistoryMutationRepository};
use sona_core::history::{
    HistoryCreateLiveDraftRequest, HistoryIdGenerator, HistorySaveImportedFileRequest,
    HistorySaveRecordingRequest,
};
use sona_core::ports::time::{ClockError, ClockPort};
use sona_sqlite::DeferredSqliteHistoryMutationRepository;

struct TestClock;

impl ClockPort for TestClock {
    fn now_ms(&self) -> Result<u64, ClockError> {
        Ok(1_700_000_000_000)
    }
}

struct TestIds;

impl HistoryIdGenerator for TestIds {
    fn generate_id(&self) -> String {
        "generated-history-id".to_string()
    }
}

fn service(app_data_dir: &std::path::Path) -> HistoryMutationService {
    HistoryMutationService::new(Arc::new(DeferredSqliteHistoryMutationRepository::new(
        app_data_dir.to_path_buf(),
        Arc::new(TestClock),
        Arc::new(TestIds),
    )))
}

#[test]
fn deferred_repository_implements_the_core_history_mutation_port() {
    fn assert_port<T: HistoryMutationRepository>() {}

    assert_port::<DeferredSqliteHistoryMutationRepository>();
}

#[test]
fn managed_import_routes_through_service_without_original_media() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path());
    let job = service.prepare_audio().unwrap();
    let mut writer = sona_core::audio::wav::create_pcm_wav(
        std::path::Path::new(&job.audio_absolute_path),
        16000,
    )
    .unwrap();
    writer.write_samples(&[0.0; 16000]).unwrap();
    writer.finish().unwrap();
    let item = service
        .save_imported_file(HistorySaveImportedFileRequest {
            id: Some("managed-import".into()),
            source_path: dir
                .path()
                .join("missing-movie.mkv")
                .to_string_lossy()
                .into_owned(),
            segments: Vec::new(),
            duration: 1.0,
            project_id: None,
            converted_source_path: None,
            audio: Some(sona_core::history::HistoryImportedAudio::Managed {
                token: job.token.clone(),
            }),
            draft: false,
            initial_segments: None,
        })
        .unwrap();
    assert_eq!(
        item.audio_status,
        sona_core::history::HistoryAudioStatus::Available
    );
    assert!(dir.path().join("history").join(item.audio_path).is_file());
    service.discard_audio(&job.token).unwrap();
}

#[test]
fn core_validation_precedes_lazy_database_open() {
    let dir = tempfile::tempdir().unwrap();
    let error = service(dir.path())
        .create_live_draft(HistoryCreateLiveDraftRequest {
            id: None,
            audio_extension: "../wav".to_string(),
            project_id: None,
            icon: None,
        })
        .unwrap_err();

    assert!(matches!(error, HistoryMutationError::InvalidRequest(_)));
    assert_eq!(
        error.to_string(),
        "Invalid history mutation: audio extension must contain only 1-16 ASCII letters or digits"
    );
    assert!(!dir.path().join("sona.db").exists());
}

#[test]
fn missing_native_copy_source_is_rejected_before_database_open() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing-recording.wav");
    let error = service(dir.path())
        .save_recording(HistorySaveRecordingRequest {
            segments: Vec::new(),
            duration: 1.0,
            project_id: None,
            audio_bytes: None,
            native_audio_path: Some(missing.to_string_lossy().into_owned()),
            audio_extension: Some("wav".to_string()),
        })
        .unwrap_err();

    assert!(matches!(error, HistoryMutationError::InvalidRequest(_)));
    assert!(
        error
            .to_string()
            .starts_with("Invalid history mutation: native recording source file")
    );
    assert!(!dir.path().join("sona.db").exists());
}

#[test]
fn missing_import_copy_source_is_rejected_before_database_open() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing-import.wav");
    let error = service(dir.path())
        .save_imported_file(HistorySaveImportedFileRequest {
            audio: None,
            draft: false,
            id: None,
            source_path: missing.to_string_lossy().into_owned(),
            segments: Vec::new(),
            duration: 1.0,
            project_id: None,
            converted_source_path: None,
            initial_segments: None,
        })
        .unwrap_err();

    assert!(matches!(error, HistoryMutationError::InvalidRequest(_)));
    assert!(
        error
            .to_string()
            .starts_with("Invalid history mutation: import source file")
    );
    assert!(!dir.path().join("sona.db").exists());
}

#[test]
fn valid_mutation_opens_sqlite_and_persists_the_result() {
    let dir = tempfile::tempdir().unwrap();
    let result = service(dir.path())
        .create_live_draft(HistoryCreateLiveDraftRequest {
            id: Some("shared-adapter-draft".to_string()),
            audio_extension: "wav".to_string(),
            project_id: None,
            icon: None,
        })
        .unwrap();

    assert_eq!(result.item.id, "shared-adapter-draft");
    assert!(dir.path().join("sona.db").is_file());
}
