use super::{
    BackupApplyResult, BackupDataset, BackupError, BackupManifest, BackupRestoreDataset,
    PreparedBackupImport, PreparedBackupSession,
};

pub trait BackupArchivePort: Send + Sync {
    fn write_archive(
        &self,
        archive_path: &str,
        manifest: &BackupManifest,
        dataset: &BackupDataset,
        encryption_password: Option<&str>,
    ) -> Result<(), BackupError>;
    fn prepare_import(
        &self,
        archive_path: &str,
        password: Option<&str>,
    ) -> Result<PreparedBackupImport, BackupError>;
    fn load_prepared(&self, import_id: &str) -> Result<PreparedBackupSession, BackupError>;
    fn dispose_prepared(&self, import_id: &str) -> Result<(), BackupError>;
}

pub trait BackupStateRepository: Send + Sync {
    fn snapshot(&self) -> Result<BackupDataset, BackupError>;
    fn snapshot_for_export(&self, include_credentials: bool) -> Result<BackupDataset, BackupError> {
        let mut dataset = self.snapshot()?;
        if !include_credentials {
            dataset.credentials.clear();
        }
        Ok(dataset)
    }
    fn replace_all(&self, dataset: BackupRestoreDataset) -> Result<BackupApplyResult, BackupError>;
}
