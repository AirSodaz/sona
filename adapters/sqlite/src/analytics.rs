use std::sync::Arc;

use sona_core::dashboard::{
    error::DashboardError, models::LlmUsageDashboardStats, ports::AnalyticsRepository,
};

use crate::Database;

pub struct SqliteAnalyticsRepository {
    db: Arc<Database>,
}

impl SqliteAnalyticsRepository {
    pub fn new(db: Arc<Database>) -> Self {
        Self { db }
    }

    fn read_dashboard_stats_sync(&self) -> Result<LlmUsageDashboardStats, DashboardError> {
        crate::llm_usage::read_dashboard_stats(self.db.as_ref())
            .map_err(|error| DashboardError::AnalyticsRepository(error.to_string()))
    }
}

#[async_trait::async_trait]
impl AnalyticsRepository for SqliteAnalyticsRepository {
    async fn read_dashboard_stats(&self) -> Result<LlmUsageDashboardStats, DashboardError> {
        self.read_dashboard_stats_sync()
    }

    async fn read_dashboard_usage_for_range(
        &self,
        range: sona_core::dashboard::models::DashboardTimeRange,
        today: chrono::NaiveDate,
        local_utc_offset_seconds: i32,
    ) -> Result<sona_core::dashboard::models::DashboardRangeUsageResult, DashboardError> {
        crate::llm_usage::read_dashboard_stats_for_range(
            self.db.as_ref(),
            range,
            today,
            local_utc_offset_seconds,
        )
        .map_err(|error| DashboardError::AnalyticsRepository(error.to_string()))
    }

    async fn read_dashboard_usage_for_range_and_scope(
        &self,
        range: sona_core::dashboard::models::DashboardTimeRange,
        scope: &sona_core::dashboard::models::DashboardProjectScope,
        today: chrono::NaiveDate,
        local_utc_offset_seconds: i32,
    ) -> Result<sona_core::dashboard::models::DashboardRangeUsageResult, DashboardError> {
        crate::llm_usage::read_dashboard_stats_for_range_and_scope(
            self.db.as_ref(),
            range,
            scope,
            today,
            local_utc_offset_seconds,
        )
        .map_err(|error| DashboardError::AnalyticsRepository(error.to_string()))
    }

    async fn read_earliest_usage_date(
        &self,
        local_utc_offset_seconds: i32,
    ) -> Result<Option<chrono::NaiveDate>, DashboardError> {
        crate::llm_usage::read_earliest_usage_date(self.db.as_ref(), local_utc_offset_seconds)
            .map_err(|error| DashboardError::AnalyticsRepository(error.to_string()))
    }

    async fn read_earliest_usage_date_for_scope(
        &self,
        scope: &sona_core::dashboard::models::DashboardProjectScope,
        today: chrono::NaiveDate,
        local_utc_offset_seconds: i32,
    ) -> Result<Option<chrono::NaiveDate>, DashboardError> {
        crate::llm_usage::read_earliest_usage_date_for_scope(
            self.db.as_ref(),
            scope,
            Some(today),
            local_utc_offset_seconds,
        )
        .map_err(|error| DashboardError::AnalyticsRepository(error.to_string()))
    }

    async fn read_dashboard_usage_with_buckets(
        &self,
        range: sona_core::dashboard::models::DashboardTimeRange,
        scope: &sona_core::dashboard::models::DashboardProjectScope,
        today: chrono::NaiveDate,
        local_utc_offset_seconds: i32,
        bucket_plan: Option<&sona_core::dashboard::models::DashboardTrendBucketPlan>,
    ) -> Result<sona_core::dashboard::models::DashboardRangeUsageResult, DashboardError> {
        crate::llm_usage::read_dashboard_stats_with_buckets(
            self.db.as_ref(),
            range,
            scope,
            today,
            local_utc_offset_seconds,
            bucket_plan,
        )
        .map_err(|error| DashboardError::AnalyticsRepository(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashboard_stats_default_to_empty_usage() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let repository = SqliteAnalyticsRepository::new(db);

        let stats = repository.read_dashboard_stats_sync().unwrap();

        assert_eq!(stats.totals.call_count, 0);
        assert!(stats.by_provider.is_empty());
        assert!(stats.by_category.is_empty());
        assert!(
            stats
                .recent_daily
                .iter()
                .all(|point| point.stats.call_count == 0)
        );
    }
}
