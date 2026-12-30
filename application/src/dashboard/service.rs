use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::{Duration, FixedOffset, NaiveDate, TimeZone};

use sona_core::dashboard::error::DashboardError;
use sona_core::dashboard::models::*;
use sona_core::dashboard::ports::{AnalyticsRepository, HistoryRepository, ProjectRepository};
use sona_core::history::{HistoryItemKind, HistoryItemRecord};

const RECENT_DAILY_WINDOW: i64 = 30;

#[derive(Clone, Debug)]
pub struct DashboardSnapshotTime {
    pub generated_at: String,
    pub today: NaiveDate,
    pub local_utc_offset_seconds: i32,
}

pub struct DashboardService<H, P, A>
where
    H: HistoryRepository,
    P: ProjectRepository,
    A: AnalyticsRepository,
{
    history_repo: Arc<H>,
    project_repo: Arc<P>,
    analytics_repo: Arc<A>,
}

impl<H, P, A> DashboardService<H, P, A>
where
    H: HistoryRepository,
    P: ProjectRepository,
    A: AnalyticsRepository,
{
    pub fn new(history_repo: Arc<H>, project_repo: Arc<P>, analytics_repo: Arc<A>) -> Self {
        Self {
            history_repo,
            project_repo,
            analytics_repo,
        }
    }

    pub async fn build_snapshot_at(
        &self,
        deep: bool,
        time: DashboardSnapshotTime,
    ) -> Result<DashboardSnapshotDomainModel, DashboardError> {
        let history_items = self.history_repo.list_items().await?;
        let project_count = self.project_repo.count_projects().await?;
        let llm_usage = self.analytics_repo.read_dashboard_stats().await?;

        let mut overview = create_overview(
            &history_items,
            project_count,
            deep,
            time.today,
            time.local_utc_offset_seconds,
        );

        let speakers = if deep {
            let transcript_analytics = self.aggregate_transcript_analytics(&history_items).await?;
            overview.transcript_character_count =
                Some(transcript_analytics.transcript_character_count);
            overview.transcript_character_count_display = Some(format_number(
                transcript_analytics.transcript_character_count,
            ));
            Some(transcript_analytics.speakers)
        } else {
            None
        };

        Ok(DashboardSnapshotDomainModel {
            content: ContentStats { overview, speakers },
            llm_usage,
            generated_at: time.generated_at,
            insights: None,
        })
    }

    pub async fn build_snapshot_with_range_at(
        &self,
        deep: bool,
        range: DashboardTimeRange,
        time: DashboardSnapshotTime,
    ) -> Result<DashboardSnapshotDomainModel, DashboardError> {
        self.build_snapshot_with_options_at(deep, range, DashboardProjectScope::All, time)
            .await
    }

    pub async fn build_snapshot_with_options_at(
        &self,
        deep: bool,
        range: DashboardTimeRange,
        scope: DashboardProjectScope,
        time: DashboardSnapshotTime,
    ) -> Result<DashboardSnapshotDomainModel, DashboardError> {
        let all_history_items = self.history_repo.list_items().await?;
        let projects_meta = self.project_repo.list_projects_meta().await?;
        let project_count = self.project_repo.count_projects().await?;
        let has_project_catalog = project_count == 0 || !projects_meta.is_empty();
        let known_project_ids: HashSet<&str> =
            projects_meta.iter().map(|meta| meta.id.as_str()).collect();

        // Return true global total across all scopes so callers can distinguish
        // an empty project/range from a globally empty workspace.
        let total_history_item_count = all_history_items.len() as u64;
        let range_start_filter = range.start_date(time.today);
        let range_items: Vec<HistoryItemRecord> = all_history_items
            .into_iter()
            .filter(|item| {
                let item_date =
                    local_date_from_timestamp(item.timestamp as f64, time.local_utc_offset_seconds);
                match range_start_filter {
                    Some(start) => item_date >= start && item_date <= time.today,
                    None => true,
                }
            })
            .map(|mut item| {
                // Keep blank and orphaned project IDs aligned with analytics Inbox grouping
                // whenever the repository provides an authoritative project catalog.
                let normalized = item
                    .project_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .filter(|id| !has_project_catalog || known_project_ids.contains(*id))
                    .map(str::to_string);
                item.project_id = normalized;
                item
            })
            .collect();

        let range_total_item_count = range_items.len() as u64;
        let range_total_duration_seconds: f64 =
            range_items.iter().map(|item| item.duration.max(0.0)).sum();
        let (active_project_count, project_breakdown) =
            build_project_breakdown(&range_items, &projects_meta);

        let earliest_date = if range == DashboardTimeRange::All {
            let earliest_history_date = range_items
                .iter()
                .filter(|item| scope.matches_project_id(item.project_id.as_deref()))
                .filter(|item| item.timestamp > 0)
                .map(|item| {
                    local_date_from_timestamp(item.timestamp as f64, time.local_utc_offset_seconds)
                })
                .filter(|&date| date <= time.today)
                .min();
            let earliest_usage_date = self
                .analytics_repo
                .read_earliest_usage_date_for_scope(
                    &scope,
                    time.today,
                    time.local_utc_offset_seconds,
                )
                .await?;
            earliest_history_date
                .into_iter()
                .chain(earliest_usage_date)
                .min()
        } else {
            None
        };
        let bucket_plan = range.bucket_plan(earliest_date, time.today);
        let usage_result = self
            .analytics_repo
            .read_dashboard_usage_with_buckets(
                range,
                &scope,
                time.today,
                time.local_utc_offset_seconds,
                Some(&bucket_plan),
            )
            .await?;

        let scoped_items: Vec<HistoryItemRecord> = range_items
            .into_iter()
            .filter(|item| scope.matches_project_id(item.project_id.as_deref()))
            .collect();

        let mut overview = create_overview_with_buckets(
            &scoped_items,
            project_count,
            deep,
            time.today,
            time.local_utc_offset_seconds,
            &bucket_plan,
        );

        let speakers = if deep {
            let transcript_analytics = self.aggregate_transcript_analytics(&scoped_items).await?;
            overview.transcript_character_count =
                Some(transcript_analytics.transcript_character_count);
            overview.transcript_character_count_display = Some(format_number(
                transcript_analytics.transcript_character_count,
            ));
            Some(transcript_analytics.speakers)
        } else {
            None
        };

        let insights = DashboardInsights {
            time_range: range,
            project_scope: scope,
            granularity: bucket_plan.granularity,
            range_start_date: bucket_plan
                .range_start
                .map(|date| date.format("%Y-%m-%d").to_string()),
            range_end_date: time.today.format("%Y-%m-%d").to_string(),
            active_project_count,
            range_total_item_count,
            range_total_duration_seconds,
            project_breakdown,
            extended_tokens: usage_result.extended_tokens,
            total_history_item_count,
            total_llm_call_count: usage_result.total_llm_call_count,
        };

        Ok(DashboardSnapshotDomainModel {
            content: ContentStats { overview, speakers },
            llm_usage: usage_result.llm_usage,
            generated_at: time.generated_at,
            insights: Some(insights),
        })
    }

    async fn aggregate_transcript_analytics(
        &self,
        history_items: &[HistoryItemRecord],
    ) -> Result<TranscriptAnalytics, DashboardError> {
        let mut speakers = create_empty_speaker_stats(true);
        let mut transcript_character_count = 0_u64;
        let mut identified_speaker_ids: HashSet<String> = HashSet::new();
        let mut leader_map: HashMap<String, SpeakerLeaderAccumulator> = HashMap::new();

        for item in history_items {
            let transcript_segments = match self.history_repo.load_transcript(&item.id).await {
                Ok(Some(segments)) => segments,
                Ok(None) => continue,
                Err(_) => continue,
            };

            let segments: Vec<ParsedTranscriptSegment> = transcript_segments
                .into_iter()
                .map(|s| {
                    let speaker = s.speaker.map(|sp| SpeakerTag {
                        id: sp.id.clone(),
                        label: sp.label.clone(),
                        kind: if sp.kind == "identified" {
                            SpeakerKind::Identified
                        } else {
                            SpeakerKind::Anonymous
                        },
                    });
                    ParsedTranscriptSegment {
                        text: s.text,
                        duration_seconds: (s.end - s.start).max(0.0),
                        speaker,
                    }
                })
                .collect();

            let mut item_has_speaker = false;
            let mut anonymous_ids_in_item: HashSet<String> = HashSet::new();

            for segment in segments {
                transcript_character_count += segment.text.encode_utf16().count() as u64;
                speakers.total_segment_count += 1;
                speakers.total_segment_duration += segment.duration_seconds;

                let Some(speaker) = segment.speaker else {
                    continue;
                };

                item_has_speaker = true;
                speakers.speaker_tagged_segment_count += 1;
                speakers.speaker_attributed_duration += segment.duration_seconds;

                if speaker.kind == SpeakerKind::Identified {
                    speakers.identified_duration += segment.duration_seconds;
                    identified_speaker_ids.insert(speaker.id.clone());
                    leader_map
                        .entry(speaker.id.clone())
                        .and_modify(|leader| {
                            leader.duration_seconds += segment.duration_seconds;
                            leader.segment_count += 1;
                            leader.item_ids.insert(item.id.clone());
                        })
                        .or_insert_with(|| SpeakerLeaderAccumulator {
                            speaker_id: speaker.id.clone(),
                            label: speaker.label.clone(),
                            duration_seconds: segment.duration_seconds,
                            segment_count: 1,
                            item_ids: HashSet::from([item.id.clone()]),
                        });
                } else {
                    speakers.anonymous_duration += segment.duration_seconds;
                    anonymous_ids_in_item.insert(speaker.id);
                }
            }

            if item_has_speaker {
                speakers.annotated_item_count += 1;
            }
            speakers.anonymous_speaker_slot_count += anonymous_ids_in_item.len() as u64;
        }

        speakers.identified_speaker_count = identified_speaker_ids.len() as u64;
        speakers.top_identified_speakers = to_sorted_leaders(leader_map);
        refresh_speaker_view_fields(&mut speakers);

        Ok(TranscriptAnalytics {
            transcript_character_count,
            speakers,
        })
    }
}

fn create_overview(
    history_items: &[HistoryItemRecord],
    project_count: u64,
    is_deep_loaded: bool,
    today: NaiveDate,
    local_utc_offset_seconds: i32,
) -> OverviewStats {
    let recording_count = history_items
        .iter()
        .filter(|item| item.kind != HistoryItemKind::Batch)
        .count() as u64;
    let item_count = history_items.len() as u64;
    let unassigned_count = history_items
        .iter()
        .filter(|item| item.deleted_at.is_none() && item.project_id.is_none())
        .count() as u64;

    let total_duration_seconds = history_items.iter().map(|item| item.duration).sum();
    let batch_count = item_count.saturating_sub(recording_count);
    let assigned_count = item_count.saturating_sub(unassigned_count);

    OverviewStats {
        item_count,
        item_count_display: format_number(item_count),
        project_count,
        project_count_display: format_number(project_count),
        total_duration_seconds,
        total_duration_display: format_duration(total_duration_seconds),
        transcript_character_count: None,
        transcript_character_count_display: None,
        recording_count,
        recording_count_display: format_number(recording_count),
        batch_count,
        batch_count_display: format_number(batch_count),
        unassigned_count,
        unassigned_count_display: format_number(unassigned_count),
        assigned_count,
        assigned_count_display: format_number(assigned_count),
        recent_daily_items: create_recent_daily_trend(
            history_items,
            today,
            local_utc_offset_seconds,
        ),
        is_deep_loaded,
    }
}

fn create_recent_daily_trend(
    history_items: &[HistoryItemRecord],
    today: NaiveDate,
    local_utc_offset_seconds: i32,
) -> Vec<ContentTrendPoint> {
    let mut aggregates: HashMap<String, ContentTrendPoint> = HashMap::new();
    for item in history_items {
        let key = local_date_key_from_timestamp(item.timestamp as f64, local_utc_offset_seconds);
        aggregates
            .entry(key.clone())
            .and_modify(|existing| {
                existing.item_count += 1;
                existing.duration_seconds += item.duration;
                existing.item_count_display = format_number(existing.item_count);
                existing.duration_display = format_duration(existing.duration_seconds);
            })
            .or_insert(ContentTrendPoint {
                date: key.clone(),
                date_label: format_date_key(&key),
                item_count: 1,
                item_count_display: format_number(1),
                duration_seconds: item.duration,
                duration_display: format_duration(item.duration),
            });
    }

    (0..RECENT_DAILY_WINDOW)
        .rev()
        .map(|offset| {
            let key = (today - Duration::days(offset))
                .format("%Y-%m-%d")
                .to_string();
            aggregates.remove(&key).unwrap_or(ContentTrendPoint {
                date: key.clone(),
                date_label: format_date_key(&key),
                item_count: 0,
                item_count_display: format_number(0),
                duration_seconds: 0.0,
                duration_display: format_duration(0.0),
            })
        })
        .collect()
}

struct TranscriptAnalytics {
    transcript_character_count: u64,
    speakers: SpeakerStats,
}

#[derive(Clone, Debug)]
struct SpeakerLeaderAccumulator {
    speaker_id: String,
    label: String,
    duration_seconds: f64,
    segment_count: u64,
    item_ids: HashSet<String>,
}

fn to_sorted_leaders(leader_map: HashMap<String, SpeakerLeaderAccumulator>) -> Vec<SpeakerLeader> {
    let mut leaders: Vec<SpeakerLeader> = leader_map
        .into_values()
        .map(|leader| SpeakerLeader {
            speaker_id: leader.speaker_id,
            label: leader.label,
            duration_seconds: leader.duration_seconds,
            duration_display: format_duration(leader.duration_seconds),
            segment_count: leader.segment_count,
            segment_count_display: format_number(leader.segment_count),
            item_count: leader.item_ids.len() as u64,
            item_count_display: format_number(leader.item_ids.len() as u64),
        })
        .collect();

    leaders.sort_by(|left, right| {
        right
            .duration_seconds
            .partial_cmp(&left.duration_seconds)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| right.segment_count.cmp(&left.segment_count))
            .then_with(|| right.item_count.cmp(&left.item_count))
            .then_with(|| left.label.cmp(&right.label))
    });
    leaders
}

fn create_empty_speaker_stats(is_deep_loaded: bool) -> SpeakerStats {
    SpeakerStats {
        annotated_item_count: 0,
        annotated_item_count_display: format_number(0),
        speaker_attributed_duration: 0.0,
        speaker_attributed_duration_display: format_duration(0.0),
        identified_speaker_count: 0,
        identified_speaker_count_display: format_number(0),
        anonymous_speaker_slot_count: 0,
        anonymous_speaker_slot_count_display: format_number(0),
        speaker_tagged_segment_count: 0,
        speaker_tagged_segment_count_display: format_number(0),
        total_segment_count: 0,
        total_segment_count_display: format_number(0),
        total_segment_duration: 0.0,
        total_segment_duration_display: format_duration(0.0),
        identified_duration: 0.0,
        identified_duration_display: format_duration(0.0),
        anonymous_duration: 0.0,
        anonymous_duration_display: format_duration(0.0),
        segment_coverage_ratio: 0.0,
        segment_coverage_label: format_percent(0.0),
        duration_coverage_ratio: 0.0,
        duration_coverage_label: format_percent(0.0),
        top_identified_speakers: Vec::new(),
        top_identified_speaker_rows: Vec::new(),
        top_identified_speaker_max_value: 0.0,
        is_deep_loaded,
    }
}

fn refresh_speaker_view_fields(speakers: &mut SpeakerStats) {
    speakers.annotated_item_count_display = format_number(speakers.annotated_item_count);
    speakers.speaker_attributed_duration_display =
        format_duration(speakers.speaker_attributed_duration);
    speakers.identified_speaker_count_display = format_number(speakers.identified_speaker_count);
    speakers.anonymous_speaker_slot_count_display =
        format_number(speakers.anonymous_speaker_slot_count);
    speakers.speaker_tagged_segment_count_display =
        format_number(speakers.speaker_tagged_segment_count);
    speakers.total_segment_count_display = format_number(speakers.total_segment_count);
    speakers.total_segment_duration_display = format_duration(speakers.total_segment_duration);
    speakers.identified_duration_display = format_duration(speakers.identified_duration);
    speakers.anonymous_duration_display = format_duration(speakers.anonymous_duration);
    speakers.segment_coverage_ratio = coverage_ratio(
        speakers.speaker_tagged_segment_count as f64,
        speakers.total_segment_count as f64,
    );
    speakers.segment_coverage_label = format_percent(speakers.segment_coverage_ratio);
    speakers.duration_coverage_ratio = coverage_ratio(
        speakers.speaker_attributed_duration,
        speakers.total_segment_duration,
    );
    speakers.duration_coverage_label = format_percent(speakers.duration_coverage_ratio);
    speakers.top_identified_speaker_rows = speakers
        .top_identified_speakers
        .iter()
        .take(5)
        .cloned()
        .collect();
    speakers.top_identified_speaker_max_value = speakers
        .top_identified_speaker_rows
        .iter()
        .map(|speaker| speaker.duration_seconds)
        .fold(0.0, f64::max);
}

fn create_overview_with_buckets(
    history_items: &[HistoryItemRecord],
    project_count: u64,
    is_deep_loaded: bool,
    today: NaiveDate,
    local_utc_offset_seconds: i32,
    bucket_plan: &DashboardTrendBucketPlan,
) -> OverviewStats {
    let recording_count = history_items
        .iter()
        .filter(|item| item.kind != HistoryItemKind::Batch)
        .count() as u64;
    let item_count = history_items.len() as u64;
    let unassigned_count = history_items
        .iter()
        .filter(|item| item.deleted_at.is_none() && item.project_id.is_none())
        .count() as u64;

    let total_duration_seconds = history_items
        .iter()
        .map(|item| item.duration.max(0.0))
        .sum();
    let batch_count = item_count.saturating_sub(recording_count);
    let assigned_count = item_count.saturating_sub(unassigned_count);

    let mut aggregates: HashMap<String, ContentTrendPoint> = HashMap::new();
    for item in history_items {
        let duration = item.duration.max(0.0);
        let date = local_date_from_timestamp(item.timestamp as f64, local_utc_offset_seconds);
        if item.timestamp == 0 || date > today {
            continue;
        }
        let key = dashboard_bucket_key(date, bucket_plan.granularity, bucket_plan.bucket_start);
        aggregates
            .entry(key.clone())
            .and_modify(|existing| {
                existing.item_count += 1;
                existing.duration_seconds += duration;
                existing.item_count_display = format_number(existing.item_count);
                existing.duration_display = format_duration(existing.duration_seconds);
            })
            .or_insert(ContentTrendPoint {
                date: key,
                date_label: String::new(),
                item_count: 1,
                item_count_display: format_number(1),
                duration_seconds: duration,
                duration_display: format_duration(duration),
            });
    }

    let recent_daily_items = bucket_plan
        .bucket_specs
        .iter()
        .map(|(key, label)| {
            let mut point = aggregates.remove(key).unwrap_or(ContentTrendPoint {
                date: key.clone(),
                date_label: label.clone(),
                item_count: 0,
                item_count_display: format_number(0),
                duration_seconds: 0.0,
                duration_display: format_duration(0.0),
            });
            point.date = key.clone();
            point.date_label = label.clone();
            point
        })
        .collect();

    OverviewStats {
        item_count,
        item_count_display: format_number(item_count),
        project_count,
        project_count_display: format_number(project_count),
        total_duration_seconds,
        total_duration_display: format_duration(total_duration_seconds),
        transcript_character_count: None,
        transcript_character_count_display: None,
        recording_count,
        recording_count_display: format_number(recording_count),
        batch_count,
        batch_count_display: format_number(batch_count),
        unassigned_count,
        unassigned_count_display: format_number(unassigned_count),
        assigned_count,
        assigned_count_display: format_number(assigned_count),
        recent_daily_items,
        is_deep_loaded,
    }
}

fn build_project_breakdown(
    history_items: &[HistoryItemRecord],
    projects_meta: &[DashboardProjectMeta],
) -> (u64, Vec<DashboardProjectBreakdownItem>) {
    let meta_map: HashMap<&str, &DashboardProjectMeta> = projects_meta
        .iter()
        .map(|meta| (meta.id.as_str(), meta))
        .collect();

    let mut total_items = 0_u64;
    let mut total_duration = 0.0_f64;
    let mut buckets: HashMap<Option<String>, (u64, f64)> = HashMap::new();

    for item in history_items {
        total_items += 1;
        let duration = item.duration.max(0.0);
        total_duration += duration;

        buckets
            .entry(item.project_id.clone())
            .and_modify(|(count, sum)| {
                *count += 1;
                *sum += duration;
            })
            .or_insert((1, duration));
    }

    let mut breakdown: Vec<DashboardProjectBreakdownItem> = buckets
        .into_iter()
        .map(|(project_id, (item_count, duration_seconds))| {
            let (is_inbox, name, icon, color) = match project_id.as_deref() {
                None => (true, "Inbox".to_string(), None, None),
                Some(id) => match meta_map.get(id) {
                    Some(meta) => (
                        false,
                        meta.name.clone(),
                        meta.icon.clone(),
                        meta.color.clone(),
                    ),
                    None => (false, id.to_string(), None, None),
                },
            };
            DashboardProjectBreakdownItem {
                project_id,
                is_inbox,
                name,
                icon,
                color,
                item_count,
                duration_seconds,
                item_share_ratio: coverage_ratio(item_count as f64, total_items as f64),
                duration_share_ratio: coverage_ratio(duration_seconds, total_duration),
            }
        })
        .collect();

    breakdown.sort_by(|left, right| {
        right
            .duration_seconds
            .partial_cmp(&left.duration_seconds)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| right.item_count.cmp(&left.item_count))
            .then_with(|| left.is_inbox.cmp(&right.is_inbox))
            .then_with(|| left.name.cmp(&right.name))
    });

    // Include Inbox alongside named projects when it has items in the range.
    (breakdown.len() as u64, breakdown)
}

fn local_date_from_timestamp(timestamp: f64, local_utc_offset_seconds: i32) -> NaiveDate {
    let millis = if timestamp.is_finite() && timestamp >= 0.0 {
        timestamp.min(i64::MAX as f64).round() as i64
    } else {
        0
    };
    let offset = offset_from_seconds(local_utc_offset_seconds);
    offset
        .timestamp_millis_opt(millis)
        .single()
        .unwrap_or_else(|| epoch_datetime(offset))
        .date_naive()
}

fn local_date_key_from_timestamp(timestamp: f64, local_utc_offset_seconds: i32) -> String {
    local_date_from_timestamp(timestamp, local_utc_offset_seconds)
        .format("%Y-%m-%d")
        .to_string()
}

fn offset_from_seconds(seconds: i32) -> FixedOffset {
    FixedOffset::east_opt(seconds)
        .unwrap_or_else(|| FixedOffset::east_opt(0).expect("valid UTC offset"))
}

fn epoch_datetime(offset: FixedOffset) -> chrono::DateTime<FixedOffset> {
    offset
        .timestamp_millis_opt(0)
        .single()
        .expect("epoch timestamp should be representable")
}

fn format_number(value: u64) -> String {
    let raw = value.to_string();
    let mut formatted = String::new();
    for (index, character) in raw.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            formatted.push(',');
        }
        formatted.push(character);
    }
    formatted.chars().rev().collect()
}

fn format_duration(seconds: f64) -> String {
    let total_minutes = (seconds / 60.0).round().max(0.0) as u64;
    let hours = total_minutes / 60;
    let minutes = total_minutes % 60;

    if hours > 0 {
        return format!("{hours}h {minutes}m");
    }

    format!("{total_minutes}m")
}

fn coverage_ratio(numerator: f64, denominator: f64) -> f64 {
    if denominator <= 0.0 || !numerator.is_finite() || !denominator.is_finite() {
        return 0.0;
    }

    (numerator / denominator).clamp(0.0, 1.0)
}

fn format_percent(value: f64) -> String {
    format!("{}%", (value.clamp(0.0, 1.0) * 100.0).round() as u64)
}

fn format_date_key(date_key: &str) -> String {
    NaiveDate::parse_from_str(date_key, "%Y-%m-%d")
        .map(|date| date.format("%m-%d").to_string())
        .unwrap_or_default()
}
