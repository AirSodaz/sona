use chrono::NaiveDate;

use super::error::DashboardError;
use super::models::{
    DashboardExtendedTokenMetrics, DashboardProjectMeta, DashboardRangeUsageResult,
    DashboardTimeRange, DashboardTrendBucketPlan,
};
use crate::history::HistoryItemRecord;
use crate::transcription::transcript::TranscriptSegment;

#[async_trait::async_trait]
pub trait HistoryRepository: Send + Sync {
    /// Lists history records used by dashboard content aggregation.
    async fn list_items(&self) -> Result<Vec<HistoryItemRecord>, DashboardError>;

    /// Loads transcript segments for deep dashboard aggregation.
    async fn load_transcript(
        &self,
        history_id: &str,
    ) -> Result<Option<Vec<TranscriptSegment>>, DashboardError>;
}

#[async_trait::async_trait]
pub trait ProjectRepository: Send + Sync {
    /// Counts the total number of projects.
    async fn count_projects(&self) -> Result<u64, DashboardError>;

    /// Lists lightweight project metadata for distribution charts.
    async fn list_projects_meta(&self) -> Result<Vec<DashboardProjectMeta>, DashboardError> {
        Ok(Vec::new())
    }
}

#[async_trait::async_trait]
pub trait AnalyticsRepository: Send + Sync {
    /// Reads the dashboard stats for LLM usage
    async fn read_dashboard_stats(
        &self,
    ) -> Result<crate::dashboard::models::LlmUsageDashboardStats, DashboardError>;

    /// Reads LLM usage stats filtered to `range` in the supplied local timezone.
    async fn read_dashboard_usage_for_range(
        &self,
        _range: DashboardTimeRange,
        _today: NaiveDate,
        _local_utc_offset_seconds: i32,
    ) -> Result<DashboardRangeUsageResult, DashboardError> {
        let llm_usage = self.read_dashboard_stats().await?;
        let total_llm_call_count = llm_usage.totals.call_count;
        let avg_tokens_per_call = if llm_usage.totals.calls_with_usage > 0 {
            llm_usage.totals.total_tokens as f64 / llm_usage.totals.calls_with_usage as f64
        } else {
            0.0
        };
        Ok(DashboardRangeUsageResult {
            llm_usage,
            extended_tokens: DashboardExtendedTokenMetrics {
                avg_tokens_per_call,
                ..DashboardExtendedTokenMetrics::default()
            },
            total_llm_call_count,
        })
    }

    /// Reads LLM usage stats filtered to `range` and `scope` in the supplied local timezone.
    async fn read_dashboard_usage_for_range_and_scope(
        &self,
        range: DashboardTimeRange,
        _scope: &super::models::DashboardProjectScope,
        today: NaiveDate,
        local_utc_offset_seconds: i32,
    ) -> Result<DashboardRangeUsageResult, DashboardError> {
        self.read_dashboard_usage_for_range(range, today, local_utc_offset_seconds)
            .await
    }

    /// Reads the earliest recorded LLM usage date in the supplied local timezone.
    async fn read_earliest_usage_date(
        &self,
        _local_utc_offset_seconds: i32,
    ) -> Result<Option<NaiveDate>, DashboardError> {
        Ok(None)
    }

    /// Reads the earliest recorded LLM usage date matching `scope`, capped at `today`.
    async fn read_earliest_usage_date_for_scope(
        &self,
        _scope: &super::models::DashboardProjectScope,
        today: NaiveDate,
        local_utc_offset_seconds: i32,
    ) -> Result<Option<NaiveDate>, DashboardError> {
        Ok(self
            .read_earliest_usage_date(local_utc_offset_seconds)
            .await?
            .filter(|&date| date <= today))
    }

    /// Reads LLM usage stats filtered to `range` and `scope`, aligning trend buckets
    /// to `bucket_plan` when supplied.
    async fn read_dashboard_usage_with_buckets(
        &self,
        range: DashboardTimeRange,
        scope: &super::models::DashboardProjectScope,
        today: NaiveDate,
        local_utc_offset_seconds: i32,
        _bucket_plan: Option<&DashboardTrendBucketPlan>,
    ) -> Result<DashboardRangeUsageResult, DashboardError> {
        self.read_dashboard_usage_for_range_and_scope(range, scope, today, local_utc_offset_seconds)
            .await
    }
}
