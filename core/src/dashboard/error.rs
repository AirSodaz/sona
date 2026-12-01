use thiserror::Error;

#[derive(Error, Debug)]
pub enum DashboardError {
    #[error("History repository error: {0}")]
    HistoryRepository(String),

    #[error("Project repository error: {0}")]
    ProjectRepository(String),

    #[error("Analytics repository error: {0}")]
    AnalyticsRepository(String),

    #[error("Internal error: {0}")]
    Internal(String),
}
