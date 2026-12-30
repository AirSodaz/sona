use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DashboardTimeRange {
    #[serde(rename = "7d")]
    Days7,
    #[default]
    #[serde(rename = "30d")]
    Days30,
    #[serde(rename = "90d")]
    Days90,
    #[serde(rename = "all")]
    All,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum DashboardTrendGranularity {
    #[default]
    Day,
    Week,
    Month,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DashboardProjectScope {
    #[default]
    All,
    Inbox,
    Project {
        #[serde(rename = "projectId")]
        project_id: String,
    },
}

impl DashboardProjectScope {
    pub fn matches_project_id(&self, project_id: Option<&str>) -> bool {
        match self {
            DashboardProjectScope::All => true,
            DashboardProjectScope::Inbox => project_id.is_none(),
            DashboardProjectScope::Project {
                project_id: target_id,
            } => {
                let target = target_id.trim();
                !target.is_empty() && project_id == Some(target)
            }
        }
    }
}

impl DashboardTimeRange {
    /// Returns the inclusive lower bound date for this range when bounded.
    pub fn start_date(self, today: NaiveDate) -> Option<NaiveDate> {
        match self {
            DashboardTimeRange::Days7 => Some(today - Duration::days(6)),
            DashboardTimeRange::Days30 => Some(today - Duration::days(29)),
            // Intentionally spans 91 inclusive days to produce 13 exact 7-day weekly buckets.
            DashboardTimeRange::Days90 => Some(today - Duration::days(90)),
            DashboardTimeRange::All => None,
        }
    }

    pub fn granularity(
        self,
        earliest_date: Option<NaiveDate>,
        today: NaiveDate,
    ) -> DashboardTrendGranularity {
        match self {
            DashboardTimeRange::Days7 | DashboardTimeRange::Days30 => {
                DashboardTrendGranularity::Day
            }
            DashboardTimeRange::Days90 => DashboardTrendGranularity::Week,
            DashboardTimeRange::All => match earliest_date {
                Some(earliest) => {
                    let span_days = (today - earliest).num_days() + 1;
                    if span_days > 120 {
                        DashboardTrendGranularity::Month
                    } else if span_days > 45 {
                        DashboardTrendGranularity::Week
                    } else {
                        DashboardTrendGranularity::Day
                    }
                }
                None => DashboardTrendGranularity::Day,
            },
        }
    }

    /// Generates ordered `(bucket_key, label)` pairs covering `range` up to `today`.
    pub fn trend_buckets(
        self,
        earliest_date: Option<NaiveDate>,
        today: NaiveDate,
    ) -> (
        DashboardTrendGranularity,
        Option<NaiveDate>,
        Vec<(String, String)>,
    ) {
        let granularity = self.granularity(earliest_date, today);
        let range_start = self
            .start_date(today)
            .or_else(|| earliest_date.map(|d| d.min(today)));
        let bucket_start = range_start.unwrap_or(today - Duration::days(29)).min(today);

        let buckets = match granularity {
            DashboardTrendGranularity::Day => {
                let days = (today - bucket_start).num_days().max(0);
                (0..=days)
                    .map(|offset| {
                        let date = bucket_start + Duration::days(offset);
                        let key = date.format("%Y-%m-%d").to_string();
                        let label = date.format("%m-%d").to_string();
                        (key, label)
                    })
                    .collect()
            }
            DashboardTrendGranularity::Week => {
                let total_days = (today - bucket_start).num_days().max(0);
                let bucket_count = (total_days / 7) + 1;
                (0..bucket_count)
                    .map(|index| {
                        let date = bucket_start + Duration::days(index * 7);
                        let key = date.format("%Y-%m-%d").to_string();
                        let label = date.format("%m-%d").to_string();
                        (key, label)
                    })
                    .collect()
            }
            DashboardTrendGranularity::Month => {
                let mut result = Vec::new();
                let mut year = bucket_start.year();
                let mut month = bucket_start.month();
                let end_year = today.year();
                let end_month = today.month();
                while (year, month) <= (end_year, end_month) {
                    let key = format!("{year:04}-{month:02}");
                    let label = key.clone();
                    result.push((key, label));
                    if month == 12 {
                        year += 1;
                        month = 1;
                    } else {
                        month += 1;
                    }
                }
                result
            }
        };

        (granularity, range_start, buckets)
    }

    /// Computes a reusable bucket schedule shared across overview and LLM usage charts.
    pub fn bucket_plan(
        self,
        earliest_date: Option<NaiveDate>,
        today: NaiveDate,
    ) -> DashboardTrendBucketPlan {
        let (granularity, range_start, bucket_specs) = self.trend_buckets(earliest_date, today);
        let bucket_start = range_start.unwrap_or(today - Duration::days(29)).min(today);
        DashboardTrendBucketPlan {
            granularity,
            range_start,
            bucket_start,
            bucket_specs,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DashboardTrendBucketPlan {
    pub granularity: DashboardTrendGranularity,
    pub range_start: Option<NaiveDate>,
    pub bucket_start: NaiveDate,
    pub bucket_specs: Vec<(String, String)>,
}

pub fn dashboard_bucket_key(
    date: NaiveDate,
    granularity: DashboardTrendGranularity,
    bucket_start: NaiveDate,
) -> String {
    match granularity {
        DashboardTrendGranularity::Day => date.format("%Y-%m-%d").to_string(),
        DashboardTrendGranularity::Week => {
            let offset_days = (date - bucket_start).num_days().max(0);
            let week_start = bucket_start + Duration::days((offset_days / 7) * 7);
            week_start.format("%Y-%m-%d").to_string()
        }
        DashboardTrendGranularity::Month => format!("{:04}-{:02}", date.year(), date.month()),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DashboardProjectMeta {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub color: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DashboardProjectBreakdownItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    pub is_inbox: bool,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub item_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub duration_seconds: f64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub item_share_ratio: f64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub duration_share_ratio: f64,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DashboardExtendedTokenMetrics {
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub cached_input_tokens: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub cache_creation_input_tokens: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub reasoning_tokens: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub avg_tokens_per_call: f64,
}

#[derive(Clone, Debug)]
pub struct DashboardRangeUsageResult {
    pub llm_usage: LlmUsageDashboardStats,
    pub extended_tokens: DashboardExtendedTokenMetrics,
    pub total_llm_call_count: u64,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DashboardInsights {
    pub time_range: DashboardTimeRange,
    pub project_scope: DashboardProjectScope,
    pub granularity: DashboardTrendGranularity,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range_start_date: Option<String>,
    pub range_end_date: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub active_project_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub range_total_item_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub range_total_duration_seconds: f64,
    pub project_breakdown: Vec<DashboardProjectBreakdownItem>,
    pub extended_tokens: DashboardExtendedTokenMetrics,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub total_history_item_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub total_llm_call_count: u64,
}

// The TypeScript adapter validates safe-integer and finite-number bounds before IPC.
// These per-field overrides keep that audited JSON number contract explicit to Specta.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DashboardUsageBucket {
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub call_count: u64,
    pub call_count_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub calls_with_usage: u64,
    pub calls_with_usage_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub calls_without_usage: u64,
    pub calls_without_usage_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub prompt_tokens: u64,
    pub prompt_tokens_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub completion_tokens: u64,
    pub completion_tokens_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub total_tokens: u64,
    pub total_tokens_display: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UsageBreakdown {
    pub key: String,
    pub label: String,
    pub stats: DashboardUsageBucket,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub value: u64,
    pub value_display: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UsageTrendPoint {
    pub date: String,
    pub date_label: String,
    #[serde(flatten)]
    pub stats: DashboardUsageBucket,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LlmUsageDashboardStats {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_updated_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracking_since_display: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_updated_display: Option<String>,
    pub totals: DashboardUsageBucket,
    pub by_provider: Vec<UsageBreakdown>,
    pub by_provider_top_rows: Vec<UsageBreakdown>,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub by_provider_max_value: u64,
    pub by_category: Vec<UsageBreakdown>,
    pub by_category_top_rows: Vec<UsageBreakdown>,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub by_category_max_value: u64,
    pub recent_daily: Vec<UsageTrendPoint>,
}

#[derive(Clone, Debug)]
pub struct ParsedTranscriptSegment {
    pub text: String,
    pub duration_seconds: f64,
    pub speaker: Option<SpeakerTag>,
}

#[derive(Clone, Debug)]
pub struct SpeakerTag {
    pub id: String,
    pub label: String,
    pub kind: SpeakerKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeakerKind {
    Identified,
    Anonymous,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ContentTrendPoint {
    pub date: String,
    pub date_label: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub item_count: u64,
    pub item_count_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub duration_seconds: f64,
    pub duration_display: String,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct OverviewStats {
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub item_count: u64,
    pub item_count_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub project_count: u64,
    pub project_count_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub total_duration_seconds: f64,
    pub total_duration_display: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub transcript_character_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcript_character_count_display: Option<String>,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub recording_count: u64,
    pub recording_count_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub batch_count: u64,
    pub batch_count_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub unassigned_count: u64,
    pub unassigned_count_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub assigned_count: u64,
    pub assigned_count_display: String,
    pub recent_daily_items: Vec<ContentTrendPoint>,
    pub is_deep_loaded: bool,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SpeakerLeader {
    pub speaker_id: String,
    pub label: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub duration_seconds: f64,
    pub duration_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub segment_count: u64,
    pub segment_count_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub item_count: u64,
    pub item_count_display: String,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SpeakerStats {
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub annotated_item_count: u64,
    pub annotated_item_count_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub speaker_attributed_duration: f64,
    pub speaker_attributed_duration_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub identified_speaker_count: u64,
    pub identified_speaker_count_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub anonymous_speaker_slot_count: u64,
    pub anonymous_speaker_slot_count_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub speaker_tagged_segment_count: u64,
    pub speaker_tagged_segment_count_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub total_segment_count: u64,
    pub total_segment_count_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub total_segment_duration: f64,
    pub total_segment_duration_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub identified_duration: f64,
    pub identified_duration_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub anonymous_duration: f64,
    pub anonymous_duration_display: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub segment_coverage_ratio: f64,
    pub segment_coverage_label: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub duration_coverage_ratio: f64,
    pub duration_coverage_label: String,
    pub top_identified_speakers: Vec<SpeakerLeader>,
    pub top_identified_speaker_rows: Vec<SpeakerLeader>,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub top_identified_speaker_max_value: f64,
    pub is_deep_loaded: bool,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ContentStats {
    pub overview: OverviewStats,
    pub speakers: Option<SpeakerStats>,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DashboardSnapshotDomainModel {
    pub content: ContentStats,
    pub llm_usage: LlmUsageDashboardStats,
    pub generated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insights: Option<DashboardInsights>,
}
