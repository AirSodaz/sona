use std::path::PathBuf;
use std::sync::Arc;

use sona_application::dashboard::{DashboardService, DashboardSnapshotTime};
use sona_core::dashboard::DashboardError;
use sona_core::dashboard::models::DashboardSnapshotDomainModel;

use crate::analytics::SqliteAnalyticsRepository;
use crate::{Database, SqliteHistoryStore, SqliteProjectRepository};

pub type SqliteDashboardService =
    DashboardService<SqliteHistoryStore, SqliteProjectRepository, SqliteAnalyticsRepository>;

pub fn create_dashboard_service(
    app_local_data_dir: PathBuf,
    database: Arc<Database>,
) -> SqliteDashboardService {
    DashboardService::new(
        Arc::new(SqliteHistoryStore::new(
            app_local_data_dir,
            Arc::clone(&database),
        )),
        Arc::new(SqliteProjectRepository::new(Arc::clone(&database))),
        Arc::new(SqliteAnalyticsRepository::new(database)),
    )
}

pub async fn load_dashboard_snapshot(
    app_local_data_dir: PathBuf,
    deep: bool,
    time: DashboardSnapshotTime,
) -> Result<DashboardSnapshotDomainModel, DashboardError> {
    let database = Database::open_read_only_with_analytics(&app_local_data_dir)
        .map(Arc::new)
        .map_err(|error| DashboardError::Internal(error.to_string()))?;
    create_dashboard_service(app_local_data_dir, database)
        .build_snapshot_at(deep, time)
        .await
}
