use crate::{Database, DatabaseError};
use chrono::{DateTime, Local, NaiveDate};
use serde_json::Value;
use sona_core::llm::usage::{LlmUsageDashboardStats, LlmUsageStatsFile, UsageBucket, UsageRecord};
use std::{collections::BTreeMap, sync::Arc};

pub const MAX_BACKUP_ANALYTICS_ROWS: usize = 100_000;
#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum LlmUsageParseError {
    #[error("Invalid LLM usage content: {0}")]
    InvalidJson(String),
    #[error("LLM usage content exceeds the {MAX_BACKUP_ANALYTICS_ROWS} row limit.")]
    RowCountLimitExceeded,
    #[error("LLM usage content must be a JSON array or object.")]
    ExpectedArrayOrObject,
    #[error("LLM usage row at index {index} must be an object.")]
    RowMustBeObject { index: usize },
    #[error("LLM usage row at index {index} has invalid {field}.")]
    InvalidRowField { index: usize, field: &'static str },
    #[error("Invalid legacy LLM usage stats: {0}")]
    InvalidLegacyStats(String),
    #[error("Unsupported legacy LLM usage schema version: {version}")]
    UnsupportedLegacySchemaVersion { version: u64 },
    #[error("Legacy LLM usage {label} is invalid: {reason}")]
    InvalidLegacyTimestamp { label: String, reason: String },
    #[error("Legacy LLM usage {label} call counters overflow.")]
    BucketCallCountersOverflow { label: String },
    #[error("Legacy LLM usage {label} call counters are inconsistent.")]
    BucketCallCountersInconsistent { label: String },
    #[error("Legacy LLM usage {label} token counters overflow.")]
    BucketTokenCountersOverflow { label: String },
    #[error("Legacy LLM usage {label} token counters are inconsistent.")]
    BucketTokenCountersInconsistent { label: String },
    #[error("Legacy LLM usage {label} usage counters are inconsistent.")]
    BucketUsageCountersInconsistent { label: String },
    #[error("Legacy LLM usage {label} call count is not representable as a row count.")]
    BucketRowCountUnrepresentable { label: String },
    #[error("Legacy LLM usage {label} row count overflows.")]
    BucketRowCountOverflow { label: String },
    #[error("Legacy LLM usage {label} aggregate disagrees with totals.")]
    BucketAggregateDisagreesWithTotals { label: String },
    #[error("Legacy LLM usage {label} aggregate {field} overflows.")]
    BucketAggregateFieldOverflow { label: String, field: &'static str },
    #[error("Legacy LLM usage daily key is invalid: {reason}")]
    InvalidDailyKey { reason: String },
    #[error("Legacy LLM usage {label} cannot be represented in SQLite storage.")]
    StorageOverflow { label: String },
}

#[derive(Clone, Debug)]
pub(crate) struct PreparedLlmUsageRows {
    rows: Vec<PreparedLlmUsageRow>,
}

#[derive(Clone, Debug)]
struct PreparedLlmUsageRow {
    occurred_at: Arc<str>,
    provider: Arc<str>,
    category: Arc<str>,
    prompt_tokens: i64,
    completion_tokens: i64,
    total_tokens: i64,
    cached_input_tokens: i64,
    cache_creation_input_tokens: i64,
    reasoning_tokens: i64,
    project_id: Option<Arc<str>>,
}

pub(crate) fn parse_raw(content: &str) -> Result<PreparedLlmUsageRows, LlmUsageParseError> {
    let value: Value = serde_json::from_str(content)
        .map_err(|error| LlmUsageParseError::InvalidJson(error.to_string()))?;
    let rows = match value {
        Value::Array(rows) => {
            ensure_analytics_row_count(rows.len())?;
            rows.into_iter()
                .enumerate()
                .map(|(index, row)| parse_usage_row(&row, index))
                .collect::<Result<Vec<_>, _>>()?
        }
        Value::Object(object) => legacy_stats_object_to_rows(object)?,
        _ => return Err(LlmUsageParseError::ExpectedArrayOrObject),
    };

    Ok(PreparedLlmUsageRows { rows })
}

fn ensure_analytics_row_count(row_count: usize) -> Result<(), LlmUsageParseError> {
    if row_count <= MAX_BACKUP_ANALYTICS_ROWS {
        return Ok(());
    }
    Err(LlmUsageParseError::RowCountLimitExceeded)
}

fn parse_usage_row(row: &Value, index: usize) -> Result<PreparedLlmUsageRow, LlmUsageParseError> {
    let row = row
        .as_object()
        .ok_or(LlmUsageParseError::RowMustBeObject { index })?;
    let string_field = |key: &'static str| {
        row.get(key)
            .and_then(Value::as_str)
            .map(Arc::<str>::from)
            .ok_or(LlmUsageParseError::InvalidRowField { index, field: key })
    };
    let token_field = |key: &'static str| {
        row.get(key)
            .and_then(Value::as_i64)
            .filter(|value| *value >= 0)
            .ok_or(LlmUsageParseError::InvalidRowField { index, field: key })
    };
    let optional_token_field = |key: &'static str| {
        row.get(key)
            .map(|value| {
                value
                    .as_i64()
                    .filter(|value| *value >= 0)
                    .ok_or(LlmUsageParseError::InvalidRowField { index, field: key })
            })
            .transpose()
            .map(|value| value.unwrap_or(0))
    };
    let optional_string_field =
        |key: &'static str| -> Result<Option<Arc<str>>, LlmUsageParseError> {
            match row.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(text)) => {
                    let trimmed = text.trim();
                    if trimmed.is_empty() {
                        Ok(None)
                    } else {
                        Ok(Some(Arc::<str>::from(trimmed)))
                    }
                }
                Some(_) => Err(LlmUsageParseError::InvalidRowField { index, field: key }),
            }
        };
    Ok(PreparedLlmUsageRow {
        occurred_at: string_field("occurredAt")?,
        provider: string_field("provider")?,
        category: string_field("category")?,
        prompt_tokens: token_field("promptTokens")?,
        completion_tokens: token_field("completionTokens")?,
        total_tokens: token_field("totalTokens")?,
        cached_input_tokens: optional_token_field("cachedInputTokens")?,
        cache_creation_input_tokens: optional_token_field("cacheCreationInputTokens")?,
        reasoning_tokens: optional_token_field("reasoningTokens")?,
        project_id: optional_string_field("projectId")?,
    })
}

fn read_raw_from_connection(conn: &rusqlite::Connection) -> Result<String, DatabaseError> {
    let mut stmt = conn.prepare_cached(
        "SELECT occurred_at, provider, category, prompt_tokens, completion_tokens, total_tokens,
                cached_input_tokens, cache_creation_input_tokens, reasoning_tokens, project_id
         FROM analytics.llm_usage
         ORDER BY occurred_at, id",
    )?;
    let rows = stmt.query_map([], |row| {
        let occurred_at: String = row.get(0)?;
        let provider: String = row.get(1)?;
        let category: String = row.get(2)?;
        let prompt_tokens: i64 = row.get(3)?;
        let completion_tokens: i64 = row.get(4)?;
        let total_tokens: i64 = row.get(5)?;
        let cached_input_tokens: i64 = row.get(6)?;
        let cache_creation_input_tokens: i64 = row.get(7)?;
        let reasoning_tokens: i64 = row.get(8)?;
        let project_id: Option<String> = row.get(9)?;
        let mut obj = serde_json::json!({
            "occurredAt": occurred_at,
            "provider": provider,
            "category": category,
            "promptTokens": prompt_tokens,
            "completionTokens": completion_tokens,
            "totalTokens": total_tokens,
            "cachedInputTokens": cached_input_tokens,
            "cacheCreationInputTokens": cache_creation_input_tokens,
            "reasoningTokens": reasoning_tokens,
        });
        if let Some(pid) = project_id
            && let Some(map) = obj.as_object_mut()
        {
            map.insert("projectId".to_string(), Value::String(pid));
        }
        Ok(obj)
    })?;
    let items = rows.collect::<Result<Vec<_>, _>>()?;
    Ok(serde_json::to_string(&items)?)
}

pub(crate) fn read_raw_in_transaction(
    tx: &rusqlite::Transaction<'_>,
) -> Result<String, DatabaseError> {
    read_raw_from_connection(tx)
}

pub(crate) fn replace_raw_in_transaction(
    tx: &rusqlite::Transaction<'_>,
    prepared: &PreparedLlmUsageRows,
) -> Result<(), DatabaseError> {
    tx.execute("DELETE FROM analytics.llm_usage", [])?;
    let mut stmt = tx.prepare_cached(
        "INSERT INTO analytics.llm_usage (
            occurred_at, provider, category, prompt_tokens, completion_tokens, total_tokens,
            cached_input_tokens, cache_creation_input_tokens, reasoning_tokens, project_id
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
    )?;
    for row in &prepared.rows {
        stmt.execute(rusqlite::params![
            row.occurred_at.as_ref(),
            row.provider.as_ref(),
            row.category.as_ref(),
            row.prompt_tokens,
            row.completion_tokens,
            row.total_tokens,
            row.cached_input_tokens,
            row.cache_creation_input_tokens,
            row.reasoning_tokens,
            row.project_id.as_deref(),
        ])?;
    }
    Ok(())
}

pub fn record_usage(db: &Database, record: &UsageRecord) -> Result<(), DatabaseError> {
    let usage = record.usage.as_ref().cloned().unwrap_or_default();
    let prompt_tokens = sqlite_token_count(usage.prompt_tokens, "prompt tokens")?;
    let completion_tokens = sqlite_token_count(usage.completion_tokens, "completion tokens")?;
    let total_tokens = sqlite_token_count(
        if usage.total_tokens > 0 {
            usage.total_tokens
        } else {
            usage.prompt_tokens.saturating_add(usage.completion_tokens)
        },
        "total tokens",
    )?;
    let cached_input_tokens = sqlite_token_count(usage.cached_input_tokens, "cached input tokens")?;
    let cache_creation_input_tokens = sqlite_token_count(
        usage.cache_creation_input_tokens,
        "cache creation input tokens",
    )?;
    let reasoning_tokens = sqlite_token_count(usage.reasoning_tokens, "reasoning tokens")?;

    let provider = &record.provider;
    let category = serde_json::to_string(&record.category)
        .unwrap_or_default()
        .trim_matches('"')
        .to_string();

    let project_id = record
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    db.with_write_connection(|conn| {
        conn.execute(
            "INSERT INTO analytics.llm_usage (
                occurred_at, provider, category, prompt_tokens, completion_tokens, total_tokens,
                cached_input_tokens, cache_creation_input_tokens, reasoning_tokens, project_id
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            rusqlite::params![
                record.occurred_at,
                provider,
                category,
                prompt_tokens,
                completion_tokens,
                total_tokens,
                cached_input_tokens,
                cache_creation_input_tokens,
                reasoning_tokens,
                project_id,
            ],
        )?;
        Ok(())
    })
}

fn sqlite_token_count(value: u64, label: &str) -> Result<i64, DatabaseError> {
    i64::try_from(value)
        .map_err(|_| DatabaseError::Internal(format!("LLM {label} exceed SQLite integer range.")))
}

pub fn read_stats(db: &Database) -> Result<LlmUsageStatsFile, DatabaseError> {
    let rows: Vec<(String, String, String, i64, i64, i64)> = db.with_connection(|conn| {
        let mut stmt = conn.prepare_cached(
            "SELECT occurred_at, provider, category, prompt_tokens, completion_tokens, total_tokens FROM analytics.llm_usage ORDER BY occurred_at"
        )?;
        let rows = stmt.query_map([], |row| {
            let occurred_at: String = row.get(0)?;
            let provider: String = row.get(1)?;
            let category: String = row.get(2)?;
            let prompt_tokens: i64 = row.get(3)?;
            let completion_tokens: i64 = row.get(4)?;
            let total_tokens: i64 = row.get(5)?;
            Ok((occurred_at, provider, category, prompt_tokens, completion_tokens, total_tokens))
        })?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(items)
    })?;

    if rows.is_empty() {
        return Ok(create_empty_stats());
    }

    let started_at = rows.first().map(|r| r.0.clone());
    let last_updated_at = rows.last().map(|r| r.0.clone());

    let mut totals = UsageBucket::default();
    let mut by_provider: BTreeMap<String, UsageBucket> = BTreeMap::new();
    let mut by_category: BTreeMap<String, UsageBucket> = BTreeMap::new();
    let mut daily: BTreeMap<String, UsageBucket> = BTreeMap::new();

    for (_occurred_at, provider, category, prompt_tokens, completion_tokens, total_tokens) in &rows
    {
        let has_usage = *prompt_tokens > 0 || *completion_tokens > 0 || *total_tokens > 0;

        let bucket = if has_usage {
            UsageBucket {
                call_count: 1,
                calls_with_usage: 1,
                prompt_tokens: *prompt_tokens as u64,
                completion_tokens: *completion_tokens as u64,
                total_tokens: *total_tokens as u64,
                ..Default::default()
            }
        } else {
            UsageBucket {
                call_count: 1,
                calls_without_usage: 1,
                ..Default::default()
            }
        };

        add_usage_bucket(&mut totals, &bucket);
        add_usage_bucket(by_provider.entry(provider.clone()).or_default(), &bucket);
        add_usage_bucket(by_category.entry(category.clone()).or_default(), &bucket);

        let date_key = local_date_key_for_occurred_at;
        let date = date_key(_occurred_at);
        add_usage_bucket(daily.entry(date).or_default(), &bucket);
    }

    Ok(LlmUsageStatsFile {
        schema_version: 1,
        started_at,
        last_updated_at,
        totals,
        by_provider,
        by_category,
        daily,
    })
}

pub fn read_raw(db: &Database) -> Result<String, DatabaseError> {
    db.with_connection(read_raw_from_connection)
}

pub fn replace_raw(db: &Database, content: &str) -> Result<(), DatabaseError> {
    let prepared = parse_raw(content)?;
    db.with_transaction(|tx| replace_raw_in_transaction(tx, &prepared))
}

fn legacy_stats_object_to_rows(
    object: serde_json::Map<String, Value>,
) -> Result<Vec<PreparedLlmUsageRow>, LlmUsageParseError> {
    let stats: LlmUsageStatsFile = serde_json::from_value(Value::Object(object))
        .map_err(|error| LlmUsageParseError::InvalidLegacyStats(error.to_string()))?;
    if stats.schema_version != 1 {
        return Err(LlmUsageParseError::UnsupportedLegacySchemaVersion {
            version: stats.schema_version,
        });
    }
    validate_legacy_timestamp("startedAt", stats.started_at.as_deref())?;
    validate_legacy_timestamp("lastUpdatedAt", stats.last_updated_at.as_deref())?;
    validate_bucket("totals", &stats.totals)?;
    let provider_rows = validate_bucket_map("byProvider", &stats.by_provider, &stats.totals)?;
    let category_rows = validate_bucket_map("byCategory", &stats.by_category, &stats.totals)?;
    let daily_rows = validate_daily_buckets(&stats.daily, &stats.totals)?;
    let fallback_occurred_at: Arc<str> = stats
        .last_updated_at
        .as_deref()
        .or(stats.started_at.as_deref())
        .unwrap_or("1970-01-01T00:00:00Z")
        .into();
    let migrated: Arc<str> = "migrated".into();

    if provider_rows > 0 {
        return rows_from_bucket_map(
            &stats.by_provider,
            provider_rows,
            |key| Arc::<str>::from(key),
            |_| Arc::clone(&migrated),
            |_| Arc::clone(&fallback_occurred_at),
        );
    }
    if category_rows > 0 {
        return rows_from_bucket_map(
            &stats.by_category,
            category_rows,
            |_| Arc::clone(&migrated),
            |key| Arc::<str>::from(key),
            |_| Arc::clone(&fallback_occurred_at),
        );
    }
    if daily_rows > 0 {
        return rows_from_bucket_map(
            &stats.daily,
            daily_rows,
            |_| Arc::clone(&migrated),
            |_| Arc::clone(&migrated),
            |key| format!("{key}T00:00:00Z").into(),
        );
    }

    let total_rows = bucket_row_count("totals", &stats.totals)?;
    let mut rows = Vec::with_capacity(total_rows);
    let total: Arc<str> = "total".into();
    append_bucket_rows(
        &mut rows,
        &fallback_occurred_at,
        &total,
        &migrated,
        &stats.totals,
    )?;
    Ok(rows)
}

fn validate_legacy_timestamp(
    label: &'static str,
    value: Option<&str>,
) -> Result<(), LlmUsageParseError> {
    let Some(value) = value else {
        return Ok(());
    };
    DateTime::parse_from_rfc3339(value)
        .map(|_| ())
        .map_err(|error| LlmUsageParseError::InvalidLegacyTimestamp {
            label: label.to_string(),
            reason: error.to_string(),
        })
}

fn validate_bucket(label: &str, bucket: &UsageBucket) -> Result<(), LlmUsageParseError> {
    let accounted_calls = bucket
        .calls_with_usage
        .checked_add(bucket.calls_without_usage)
        .ok_or_else(|| LlmUsageParseError::BucketCallCountersOverflow {
            label: label.to_string(),
        })?;
    if accounted_calls != bucket.call_count {
        return Err(LlmUsageParseError::BucketCallCountersInconsistent {
            label: label.to_string(),
        });
    }
    let component_total = bucket
        .prompt_tokens
        .checked_add(bucket.completion_tokens)
        .ok_or_else(|| LlmUsageParseError::BucketTokenCountersOverflow {
            label: label.to_string(),
        })?;
    if bucket.total_tokens < component_total {
        return Err(LlmUsageParseError::BucketTokenCountersInconsistent {
            label: label.to_string(),
        });
    }
    let has_tokens =
        bucket.prompt_tokens > 0 || bucket.completion_tokens > 0 || bucket.total_tokens > 0;
    if has_tokens != (bucket.calls_with_usage > 0) {
        return Err(LlmUsageParseError::BucketUsageCountersInconsistent {
            label: label.to_string(),
        });
    }
    bucket_row_count(label, bucket).map(|_| ())
}

fn bucket_row_count(label: &str, bucket: &UsageBucket) -> Result<usize, LlmUsageParseError> {
    let row_count = usize::try_from(bucket.call_count).map_err(|_| {
        LlmUsageParseError::BucketRowCountUnrepresentable {
            label: label.to_string(),
        }
    })?;
    ensure_analytics_row_count(row_count)?;
    Ok(row_count)
}

fn validate_bucket_map(
    label: &str,
    buckets: &BTreeMap<String, UsageBucket>,
    totals: &UsageBucket,
) -> Result<usize, LlmUsageParseError> {
    let mut row_count = 0usize;
    let mut aggregate = UsageBucket::default();
    for (key, bucket) in buckets {
        validate_bucket(&format!("{label}.{key}"), bucket)?;
        checked_add_bucket(&mut aggregate, bucket, label)?;
        row_count = row_count
            .checked_add(bucket_row_count(&format!("{label}.{key}"), bucket)?)
            .ok_or_else(|| LlmUsageParseError::BucketRowCountOverflow {
                label: label.to_string(),
            })?;
        ensure_analytics_row_count(row_count)?;
    }
    if !buckets.is_empty() && aggregate != *totals {
        return Err(LlmUsageParseError::BucketAggregateDisagreesWithTotals {
            label: label.to_string(),
        });
    }
    Ok(row_count)
}

fn checked_add_bucket(
    aggregate: &mut UsageBucket,
    bucket: &UsageBucket,
    label: &str,
) -> Result<(), LlmUsageParseError> {
    let checked_add = |left: u64, right: u64, field: &'static str| {
        left.checked_add(right)
            .ok_or_else(|| LlmUsageParseError::BucketAggregateFieldOverflow {
                label: label.to_string(),
                field,
            })
    };
    aggregate.call_count = checked_add(aggregate.call_count, bucket.call_count, "callCount")?;
    aggregate.calls_with_usage = checked_add(
        aggregate.calls_with_usage,
        bucket.calls_with_usage,
        "callsWithUsage",
    )?;
    aggregate.calls_without_usage = checked_add(
        aggregate.calls_without_usage,
        bucket.calls_without_usage,
        "callsWithoutUsage",
    )?;
    aggregate.prompt_tokens = checked_add(
        aggregate.prompt_tokens,
        bucket.prompt_tokens,
        "promptTokens",
    )?;
    aggregate.completion_tokens = checked_add(
        aggregate.completion_tokens,
        bucket.completion_tokens,
        "completionTokens",
    )?;
    aggregate.total_tokens =
        checked_add(aggregate.total_tokens, bucket.total_tokens, "totalTokens")?;
    Ok(())
}

fn validate_daily_buckets(
    buckets: &BTreeMap<String, UsageBucket>,
    totals: &UsageBucket,
) -> Result<usize, LlmUsageParseError> {
    for key in buckets.keys() {
        NaiveDate::parse_from_str(key, "%Y-%m-%d").map_err(|error| {
            LlmUsageParseError::InvalidDailyKey {
                reason: error.to_string(),
            }
        })?;
    }
    validate_bucket_map("daily", buckets, totals)
}

fn rows_from_bucket_map(
    buckets: &BTreeMap<String, UsageBucket>,
    row_count: usize,
    provider_for_key: impl Fn(&str) -> Arc<str>,
    category_for_key: impl Fn(&str) -> Arc<str>,
    occurred_at_for_key: impl Fn(&str) -> Arc<str>,
) -> Result<Vec<PreparedLlmUsageRow>, LlmUsageParseError> {
    let mut rows = Vec::with_capacity(row_count);
    for (key, bucket) in buckets {
        let occurred_at = occurred_at_for_key(key);
        let provider = provider_for_key(key);
        let category = category_for_key(key);
        append_bucket_rows(&mut rows, &occurred_at, &provider, &category, bucket)?;
    }
    Ok(rows)
}

fn append_bucket_rows(
    rows: &mut Vec<PreparedLlmUsageRow>,
    occurred_at: &Arc<str>,
    provider: &Arc<str>,
    category: &Arc<str>,
    bucket: &UsageBucket,
) -> Result<(), LlmUsageParseError> {
    for index in 0..bucket.calls_with_usage {
        rows.push(PreparedLlmUsageRow {
            occurred_at: Arc::clone(occurred_at),
            provider: Arc::clone(provider),
            category: Arc::clone(category),
            prompt_tokens: checked_split_to_i64(
                bucket.prompt_tokens,
                bucket.calls_with_usage,
                index,
                "promptTokens",
            )?,
            completion_tokens: checked_split_to_i64(
                bucket.completion_tokens,
                bucket.calls_with_usage,
                index,
                "completionTokens",
            )?,
            total_tokens: checked_split_to_i64(
                bucket.total_tokens,
                bucket.calls_with_usage,
                index,
                "totalTokens",
            )?,
            cached_input_tokens: 0,
            cache_creation_input_tokens: 0,
            reasoning_tokens: 0,
            project_id: None,
        });
    }
    for _ in 0..bucket.calls_without_usage {
        rows.push(PreparedLlmUsageRow {
            occurred_at: Arc::clone(occurred_at),
            provider: Arc::clone(provider),
            category: Arc::clone(category),
            prompt_tokens: 0,
            completion_tokens: 0,
            total_tokens: 0,
            cached_input_tokens: 0,
            cache_creation_input_tokens: 0,
            reasoning_tokens: 0,
            project_id: None,
        });
    }
    Ok(())
}

fn checked_split_to_i64(
    total: u64,
    parts: u64,
    index: u64,
    label: &'static str,
) -> Result<i64, LlmUsageParseError> {
    i64::try_from(split_u64(total, parts, index)).map_err(|_| LlmUsageParseError::StorageOverflow {
        label: label.to_string(),
    })
}
fn split_u64(total: u64, parts: u64, index: u64) -> u64 {
    if parts == 0 {
        return 0;
    }
    let base = total / parts;
    if index < total % parts {
        base + 1
    } else {
        base
    }
}

pub fn read_dashboard_stats(db: &Database) -> Result<LlmUsageDashboardStats, DatabaseError> {
    let stats = read_stats(db)?;
    Ok(sona_core::llm::usage::to_dashboard_stats_at(
        &stats,
        Local::now().date_naive(),
    ))
}

fn has_llm_usage_project_id_column(
    tx: &rusqlite::Transaction<'_>,
) -> Result<bool, rusqlite::Error> {
    let mut stmt = tx.prepare("PRAGMA analytics.table_info(llm_usage)")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name == "project_id" {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn clear_llm_usage_project_id_in_transaction(
    tx: &rusqlite::Transaction<'_>,
    project_id: &str,
) -> Result<(), DatabaseError> {
    let trimmed = project_id.trim();
    if trimmed.is_empty() || !has_llm_usage_project_id_column(tx)? {
        return Ok(());
    }
    tx.execute(
        "UPDATE analytics.llm_usage
         SET project_id = NULL
         WHERE NULLIF(TRIM(project_id, char(9, 10, 13, 32)), '') = ?1",
        [trimmed],
    )?;
    Ok(())
}

pub(crate) fn clear_all_llm_usage_project_ids_in_transaction(
    tx: &rusqlite::Transaction<'_>,
) -> Result<(), DatabaseError> {
    if !has_llm_usage_project_id_column(tx)? {
        return Ok(());
    }
    tx.execute(
        "UPDATE analytics.llm_usage
         SET project_id = NULL
         WHERE project_id IS NOT NULL",
        [],
    )?;
    Ok(())
}

pub(crate) fn clear_llm_usage_project_ids_not_in_keep_table_in_transaction(
    tx: &rusqlite::Transaction<'_>,
) -> Result<(), DatabaseError> {
    if !has_llm_usage_project_id_column(tx)? {
        return Ok(());
    }
    tx.execute(
        "UPDATE analytics.llm_usage
         SET project_id = NULL
         WHERE NULLIF(TRIM(project_id, char(9, 10, 13, 32)), '') IS NOT NULL
           AND NULLIF(TRIM(project_id, char(9, 10, 13, 32)), '') NOT IN (SELECT id FROM keep_projects)",
        [],
    )?;
    Ok(())
}

#[derive(Clone, Debug)]
struct RawLlmUsageRow {
    occurred_at: String,
    parsed_utc: Option<DateTime<chrono::Utc>>,
    local_date: Option<NaiveDate>,
    provider: String,
    category: String,
    prompt_tokens: u64,
    completion_tokens: u64,
    total_tokens: u64,
    cached_input_tokens: u64,
    cache_creation_input_tokens: u64,
    reasoning_tokens: u64,
}

fn parse_occurred_at_utc(occurred_at: &str) -> Option<DateTime<chrono::Utc>> {
    DateTime::parse_from_rfc3339(occurred_at)
        .ok()
        .map(|date| date.with_timezone(&chrono::Utc))
}

pub fn read_earliest_usage_date(
    db: &Database,
    local_utc_offset_seconds: i32,
) -> Result<Option<NaiveDate>, DatabaseError> {
    read_earliest_usage_date_for_scope(
        db,
        &sona_core::dashboard::models::DashboardProjectScope::All,
        None,
        local_utc_offset_seconds,
    )
}

pub fn read_earliest_usage_date_for_scope(
    db: &Database,
    scope: &sona_core::dashboard::models::DashboardProjectScope,
    today: Option<NaiveDate>,
    local_utc_offset_seconds: i32,
) -> Result<Option<NaiveDate>, DatabaseError> {
    use sona_core::dashboard::models::DashboardProjectScope;

    let offset = chrono::FixedOffset::east_opt(local_utc_offset_seconds)
        .unwrap_or_else(|| chrono::FixedOffset::east_opt(0).expect("valid UTC offset"));
    db.with_connection(|conn| {
        let mut earliest: Option<NaiveDate> = None;
        let mut update_earliest = |occurred_at: String| {
            if let Some(date) =
                parse_occurred_at_utc(&occurred_at).map(|dt| dt.with_timezone(&offset).date_naive())
                && today.is_none_or(|max_date| date <= max_date)
            {
                earliest = Some(match earliest {
                    Some(current) if current <= date => current,
                    _ => date,
                });
            }
        };

        match scope {
            DashboardProjectScope::All => {
                let mut stmt =
                    conn.prepare_cached("SELECT occurred_at FROM analytics.llm_usage")?;
                let mut rows = stmt.query([])?;
                while let Some(row) = rows.next()? {
                    update_earliest(row.get(0)?);
                }
            }
            DashboardProjectScope::Inbox => {
                let mut stmt = conn.prepare_cached(
                    "SELECT u.occurred_at
                     FROM analytics.llm_usage u
                     WHERE NULLIF(TRIM(u.project_id, char(9, 10, 13, 32)), '') IS NULL
                        OR NOT EXISTS (
                            SELECT 1 FROM projects p
                            WHERE p.id = NULLIF(TRIM(u.project_id, char(9, 10, 13, 32)), '')
                        )",
                )?;
                let mut rows = stmt.query([])?;
                while let Some(row) = rows.next()? {
                    update_earliest(row.get(0)?);
                }
            }
            DashboardProjectScope::Project { project_id } => {
                let target = project_id.trim();
                if !target.is_empty() {
                    let mut stmt = conn.prepare_cached(
                        "SELECT u.occurred_at
                         FROM analytics.llm_usage u
                         WHERE NULLIF(TRIM(u.project_id, char(9, 10, 13, 32)), '') = ?1
                           AND EXISTS (SELECT 1 FROM projects p WHERE p.id = ?1)",
                    )?;
                    let mut rows = stmt.query([target])?;
                    while let Some(row) = rows.next()? {
                        update_earliest(row.get(0)?);
                    }
                }
            }
        }
        Ok(earliest)
    })
}

pub fn read_dashboard_stats_for_range(
    db: &Database,
    range: sona_core::dashboard::models::DashboardTimeRange,
    today: NaiveDate,
    local_utc_offset_seconds: i32,
) -> Result<sona_core::dashboard::models::DashboardRangeUsageResult, DatabaseError> {
    read_dashboard_stats_with_buckets(
        db,
        range,
        &sona_core::dashboard::models::DashboardProjectScope::All,
        today,
        local_utc_offset_seconds,
        None,
    )
}

pub fn read_dashboard_stats_for_range_and_scope(
    db: &Database,
    range: sona_core::dashboard::models::DashboardTimeRange,
    scope: &sona_core::dashboard::models::DashboardProjectScope,
    today: NaiveDate,
    local_utc_offset_seconds: i32,
) -> Result<sona_core::dashboard::models::DashboardRangeUsageResult, DatabaseError> {
    read_dashboard_stats_with_buckets(db, range, scope, today, local_utc_offset_seconds, None)
}

pub fn read_dashboard_stats_with_buckets(
    db: &Database,
    range: sona_core::dashboard::models::DashboardTimeRange,
    scope: &sona_core::dashboard::models::DashboardProjectScope,
    today: NaiveDate,
    local_utc_offset_seconds: i32,
    bucket_plan: Option<&sona_core::dashboard::models::DashboardTrendBucketPlan>,
) -> Result<sona_core::dashboard::models::DashboardRangeUsageResult, DatabaseError> {
    use sona_core::dashboard::models::{
        DashboardExtendedTokenMetrics, DashboardProjectScope, DashboardRangeUsageResult,
        DashboardUsageBucket, UsageBreakdown, UsageTrendPoint, dashboard_bucket_key,
    };

    let offset = chrono::FixedOffset::east_opt(local_utc_offset_seconds)
        .unwrap_or_else(|| chrono::FixedOffset::east_opt(0).expect("valid UTC offset"));

    let (total_llm_call_count, scoped_rows): (u64, Vec<RawLlmUsageRow>) =
        db.with_connection(|conn| {
            // Return true global total across all scopes so callers can distinguish
            // an empty project/range from a globally empty analytics database.
            let total_count: i64 =
                conn.query_row("SELECT COUNT(*) FROM analytics.llm_usage", [], |row| {
                    row.get(0)
                })?;

            let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<RawLlmUsageRow> {
                let occurred_at: String = row.get(0)?;
                let provider: String = row.get(1)?;
                let category: String = row.get(2)?;
                let prompt_tokens = row.get::<_, i64>(3)?.max(0) as u64;
                let completion_tokens = row.get::<_, i64>(4)?.max(0) as u64;
                let total_tokens = row.get::<_, i64>(5)?.max(0) as u64;
                let cached_input_tokens = row.get::<_, i64>(6)?.max(0) as u64;
                let cache_creation_input_tokens = row.get::<_, i64>(7)?.max(0) as u64;
                let reasoning_tokens = row.get::<_, i64>(8)?.max(0) as u64;
                let parsed_utc = parse_occurred_at_utc(&occurred_at);
                let local_date = parsed_utc.map(|dt| dt.with_timezone(&offset).date_naive());
                Ok(RawLlmUsageRow {
                    occurred_at,
                    parsed_utc,
                    local_date,
                    provider,
                    category,
                    prompt_tokens,
                    completion_tokens,
                    total_tokens,
                    cached_input_tokens,
                    cache_creation_input_tokens,
                    reasoning_tokens,
                })
            };

            let mut out = Vec::new();
            match scope {
                DashboardProjectScope::All => {
                    let mut stmt = conn.prepare_cached(
                        "SELECT occurred_at, provider, category, prompt_tokens, completion_tokens, total_tokens,
                                COALESCE(cached_input_tokens, 0), COALESCE(cache_creation_input_tokens, 0),
                                COALESCE(reasoning_tokens, 0)
                         FROM analytics.llm_usage",
                    )?;
                    for item in stmt.query_map([], map_row)? {
                        out.push(item?);
                    }
                }
                DashboardProjectScope::Inbox => {
                    let mut stmt = conn.prepare_cached(
                        "SELECT u.occurred_at, u.provider, u.category, u.prompt_tokens, u.completion_tokens, u.total_tokens,
                                COALESCE(u.cached_input_tokens, 0), COALESCE(u.cache_creation_input_tokens, 0),
                                COALESCE(u.reasoning_tokens, 0)
                         FROM analytics.llm_usage u
                         WHERE NULLIF(TRIM(u.project_id, char(9, 10, 13, 32)), '') IS NULL
                            OR NOT EXISTS (
                                SELECT 1 FROM projects p
                                WHERE p.id = NULLIF(TRIM(u.project_id, char(9, 10, 13, 32)), '')
                            )",
                    )?;
                    for item in stmt.query_map([], map_row)? {
                        out.push(item?);
                    }
                }
                DashboardProjectScope::Project { project_id } => {
                    let target = project_id.trim();
                    if !target.is_empty() {
                        let mut stmt = conn.prepare_cached(
                            "SELECT u.occurred_at, u.provider, u.category, u.prompt_tokens, u.completion_tokens, u.total_tokens,
                                    COALESCE(u.cached_input_tokens, 0), COALESCE(u.cache_creation_input_tokens, 0),
                                    COALESCE(u.reasoning_tokens, 0)
                             FROM analytics.llm_usage u
                             WHERE NULLIF(TRIM(u.project_id, char(9, 10, 13, 32)), '') = ?1
                               AND EXISTS (SELECT 1 FROM projects p WHERE p.id = ?1)",
                        )?;
                        for item in stmt.query_map([target], map_row)? {
                            out.push(item?);
                        }
                    }
                }
            }

            Ok((total_count.max(0) as u64, out))
        })?;

    // Determine tracking bounds chronologically so mixed RFC3339 offsets sort accurately.
    let mut started: Option<(DateTime<chrono::Utc>, &str)> = None;
    let mut last_updated: Option<(DateTime<chrono::Utc>, &str)> = None;
    for row in &scoped_rows {
        if let Some(utc) = row.parsed_utc {
            if started.is_none_or(|(current, _)| utc < current) {
                started = Some((utc, row.occurred_at.as_str()));
            }
            if last_updated.is_none_or(|(current, _)| utc > current) {
                last_updated = Some((utc, row.occurred_at.as_str()));
            }
        }
    }
    let started_at = started.map(|(_, raw)| raw.to_string());
    let last_updated_at = last_updated.map(|(_, raw)| raw.to_string());

    let range_start_filter = range.start_date(today);
    let filtered: Vec<&RawLlmUsageRow> = scoped_rows
        .iter()
        .filter(|row| match range_start_filter {
            // Do not fabricate `today` for unparseable timestamps; exclude them from bounded windows.
            Some(start) => row
                .local_date
                .is_some_and(|date| date >= start && date <= today),
            None => true,
        })
        .collect();

    let owned_plan;
    let plan = match bucket_plan {
        Some(supplied) => supplied,
        None => {
            let earliest_date = filtered
                .iter()
                .filter_map(|row| row.local_date)
                .filter(|&date| date <= today)
                .min();
            owned_plan = range.bucket_plan(earliest_date, today);
            &owned_plan
        }
    };

    let mut totals = UsageBucket::default();
    let mut by_provider: BTreeMap<String, UsageBucket> = BTreeMap::new();
    let mut by_category: BTreeMap<String, UsageBucket> = BTreeMap::new();
    let mut bucket_map: BTreeMap<String, UsageBucket> = BTreeMap::new();
    let mut cached_input_tokens = 0_u64;
    let mut cache_creation_input_tokens = 0_u64;
    let mut reasoning_tokens = 0_u64;

    for row in &filtered {
        // Keep `has_usage` scoped to core prompt/completion/total counters so rows that only
        // report extended token fields with total_tokens == 0 do not dilute avg_tokens_per_call.
        let has_usage = row.prompt_tokens > 0 || row.completion_tokens > 0 || row.total_tokens > 0;
        let bucket = if has_usage {
            UsageBucket {
                call_count: 1,
                calls_with_usage: 1,
                calls_without_usage: 0,
                prompt_tokens: row.prompt_tokens,
                completion_tokens: row.completion_tokens,
                total_tokens: row.total_tokens,
            }
        } else {
            UsageBucket {
                call_count: 1,
                calls_with_usage: 0,
                calls_without_usage: 1,
                ..UsageBucket::default()
            }
        };

        add_usage_bucket(&mut totals, &bucket);
        add_usage_bucket(
            by_provider.entry(row.provider.clone()).or_default(),
            &bucket,
        );
        add_usage_bucket(
            by_category.entry(row.category.clone()).or_default(),
            &bucket,
        );
        if let Some(local_date) = row.local_date
            && local_date <= today
        {
            let key = dashboard_bucket_key(local_date, plan.granularity, plan.bucket_start);
            add_usage_bucket(bucket_map.entry(key).or_default(), &bucket);
        }

        cached_input_tokens = cached_input_tokens.saturating_add(row.cached_input_tokens);
        cache_creation_input_tokens =
            cache_creation_input_tokens.saturating_add(row.cache_creation_input_tokens);
        reasoning_tokens = reasoning_tokens.saturating_add(row.reasoning_tokens);
    }

    let format_u64 = |value: u64| {
        let raw = value.to_string();
        let mut formatted = String::new();
        for (index, ch) in raw.chars().rev().enumerate() {
            if index > 0 && index % 3 == 0 {
                formatted.push(',');
            }
            formatted.push(ch);
        }
        formatted.chars().rev().collect::<String>()
    };
    let to_bucket = |b: &UsageBucket| DashboardUsageBucket {
        call_count: b.call_count,
        call_count_display: format_u64(b.call_count),
        calls_with_usage: b.calls_with_usage,
        calls_with_usage_display: format_u64(b.calls_with_usage),
        calls_without_usage: b.calls_without_usage,
        calls_without_usage_display: format_u64(b.calls_without_usage),
        prompt_tokens: b.prompt_tokens,
        prompt_tokens_display: format_u64(b.prompt_tokens),
        completion_tokens: b.completion_tokens,
        completion_tokens_display: format_u64(b.completion_tokens),
        total_tokens: b.total_tokens,
        total_tokens_display: format_u64(b.total_tokens),
    };
    let to_breakdown = |map: &BTreeMap<String, UsageBucket>| {
        let mut items: Vec<UsageBreakdown> = map
            .iter()
            .filter(|(_, stats)| stats.call_count > 0)
            .map(|(key, stats)| {
                let value = stats.total_tokens.max(stats.call_count);
                UsageBreakdown {
                    key: key.clone(),
                    label: key.clone(),
                    stats: to_bucket(stats),
                    value,
                    value_display: format_u64(value),
                }
            })
            .collect();
        items.sort_by(|left, right| {
            right
                .stats
                .total_tokens
                .cmp(&left.stats.total_tokens)
                .then_with(|| right.stats.call_count.cmp(&left.stats.call_count))
                .then_with(|| left.key.cmp(&right.key))
        });
        items
    };
    let format_dt = |value: &str| {
        parse_occurred_at_utc(value)
            .map(|date| {
                date.with_timezone(&offset)
                    .date_naive()
                    .format("%Y-%m-%d")
                    .to_string()
            })
            .unwrap_or_default()
    };

    let by_provider_vec = to_breakdown(&by_provider);
    let by_category_vec = to_breakdown(&by_category);
    let by_provider_max_value = by_provider_vec.iter().map(|i| i.value).max().unwrap_or(0);
    let by_category_max_value = by_category_vec.iter().map(|i| i.value).max().unwrap_or(0);

    let recent_daily = plan
        .bucket_specs
        .iter()
        .map(|(date, date_label)| UsageTrendPoint {
            stats: to_bucket(&bucket_map.remove(date).unwrap_or_default()),
            date: date.clone(),
            date_label: date_label.clone(),
        })
        .collect();

    let avg_tokens_per_call = if totals.calls_with_usage > 0 {
        totals.total_tokens as f64 / totals.calls_with_usage as f64
    } else {
        0.0
    };

    Ok(DashboardRangeUsageResult {
        llm_usage: LlmUsageDashboardStats {
            tracking_since_display: started_at.as_deref().map(format_dt),
            last_updated_display: last_updated_at.as_deref().map(format_dt),
            started_at,
            last_updated_at,
            totals: to_bucket(&totals),
            by_provider_top_rows: by_provider_vec.iter().take(6).cloned().collect(),
            by_provider: by_provider_vec,
            by_provider_max_value,
            by_category_top_rows: by_category_vec.iter().take(6).cloned().collect(),
            by_category: by_category_vec,
            by_category_max_value,
            recent_daily,
        },
        extended_tokens: DashboardExtendedTokenMetrics {
            cached_input_tokens,
            cache_creation_input_tokens,
            reasoning_tokens,
            avg_tokens_per_call,
        },
        total_llm_call_count,
    })
}

fn create_empty_stats() -> LlmUsageStatsFile {
    LlmUsageStatsFile {
        schema_version: 1,
        started_at: None,
        last_updated_at: None,
        totals: UsageBucket::default(),
        by_provider: BTreeMap::new(),
        by_category: BTreeMap::new(),
        daily: BTreeMap::new(),
    }
}

fn local_date_key_for_occurred_at(occurred_at: &str) -> String {
    DateTime::parse_from_rfc3339(occurred_at)
        .map(|date| date.with_timezone(&Local).format("%Y-%m-%d").to_string())
        .unwrap_or_else(|_| Local::now().format("%Y-%m-%d").to_string())
}

fn add_usage_bucket(target: &mut UsageBucket, usage: &UsageBucket) {
    target.call_count = target.call_count.saturating_add(usage.call_count);
    target.calls_with_usage = target
        .calls_with_usage
        .saturating_add(usage.calls_with_usage);
    target.calls_without_usage = target
        .calls_without_usage
        .saturating_add(usage.calls_without_usage);
    target.prompt_tokens = target.prompt_tokens.saturating_add(usage.prompt_tokens);
    target.completion_tokens = target
        .completion_tokens
        .saturating_add(usage.completion_tokens);
    target.total_tokens = target.total_tokens.saturating_add(usage.total_tokens);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;
    use serde_json::json;
    use sona_core::llm::usage::{LlmUsageCategory, TokenUsage, UsageRecord};

    fn legacy_bucket(
        call_count: Value,
        calls_with_usage: Value,
        calls_without_usage: Value,
        prompt_tokens: Value,
        completion_tokens: Value,
        total_tokens: Value,
    ) -> Value {
        json!({
            "callCount": call_count,
            "callsWithUsage": calls_with_usage,
            "callsWithoutUsage": calls_without_usage,
            "promptTokens": prompt_tokens,
            "completionTokens": completion_tokens,
            "totalTokens": total_tokens,
        })
    }

    fn valid_legacy_bucket() -> Value {
        legacy_bucket(json!(2), json!(1), json!(1), json!(10), json!(5), json!(15))
    }

    fn legacy_stats(totals: Value, by_provider: Value, by_category: Value, daily: Value) -> Value {
        json!({
            "schemaVersion": 1,
            "startedAt": "2026-05-01T00:00:00Z",
            "lastUpdatedAt": "2026-05-02T00:00:00Z",
            "totals": totals,
            "byProvider": by_provider,
            "byCategory": by_category,
            "daily": daily,
        })
    }

    #[test]
    fn test_llm_usage_record_and_read_stats() {
        let db = Database::open_in_memory().unwrap();

        record_usage(
            &db,
            &UsageRecord {
                occurred_at: "2026-05-03T08:30:00Z".to_string(),
                provider: "open_ai".to_string(),
                category: LlmUsageCategory::Summary,
                usage: Some(TokenUsage {
                    prompt_tokens: 10,
                    completion_tokens: 5,
                    total_tokens: 0,
                    ..TokenUsage::default()
                }),
                project_id: None,
            },
        )
        .unwrap();

        record_usage(
            &db,
            &UsageRecord {
                occurred_at: "2026-05-03T08:31:00Z".to_string(),
                provider: "google_translate_free".to_string(),
                category: LlmUsageCategory::Translation,
                usage: None,
                project_id: None,
            },
        )
        .unwrap();

        let stats = read_stats(&db).unwrap();
        assert_eq!(stats.started_at.as_deref(), Some("2026-05-03T08:30:00Z"));
        assert_eq!(
            stats.last_updated_at.as_deref(),
            Some("2026-05-03T08:31:00Z")
        );
        assert_eq!(stats.totals.call_count, 2);
        assert_eq!(stats.totals.calls_with_usage, 1);
        assert_eq!(stats.totals.calls_without_usage, 1);
        assert_eq!(stats.totals.prompt_tokens, 10);
        assert_eq!(stats.totals.completion_tokens, 5);
        assert_eq!(stats.totals.total_tokens, 15);
    }

    #[test]
    fn test_llm_usage_read_raw() {
        let db = Database::open_in_memory().unwrap();

        record_usage(
            &db,
            &UsageRecord {
                occurred_at: "2026-05-03T08:30:00Z".to_string(),
                provider: "test_provider".to_string(),
                category: LlmUsageCategory::Generic,
                usage: Some(TokenUsage {
                    prompt_tokens: 100,
                    completion_tokens: 50,
                    total_tokens: 150,
                    cached_input_tokens: 40,
                    cache_creation_input_tokens: 3,
                    reasoning_tokens: 7,
                }),
                project_id: None,
            },
        )
        .unwrap();

        let raw = read_raw(&db).unwrap();
        let parsed: Vec<Value> = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0]["provider"], "test_provider");
        assert_eq!(parsed[0]["totalTokens"], 150);
        assert_eq!(
            (
                parsed[0]["cachedInputTokens"].as_u64(),
                parsed[0]["cacheCreationInputTokens"].as_u64(),
                parsed[0]["reasoningTokens"].as_u64(),
            ),
            (Some(40), Some(3), Some(7))
        );
        assert!(parsed[0].get("projectId").is_none());

        record_usage(
            &db,
            &UsageRecord {
                occurred_at: "2026-05-03T08:31:00Z".to_string(),
                provider: "test_provider".to_string(),
                category: LlmUsageCategory::Summary,
                usage: Some(TokenUsage {
                    prompt_tokens: 10,
                    completion_tokens: 5,
                    total_tokens: 15,
                    ..TokenUsage::default()
                }),
                project_id: Some("proj-backup".to_string()),
            },
        )
        .unwrap();

        let raw_with_project = read_raw(&db).unwrap();
        let parsed_with_project: Vec<Value> = serde_json::from_str(&raw_with_project).unwrap();
        assert_eq!(parsed_with_project[1]["projectId"], "proj-backup");
    }

    #[test]
    fn test_llm_usage_replace_raw() {
        let db = Database::open_in_memory().unwrap();

        let data = json!([
            {"occurredAt": "2026-05-01T00:00:00Z", "provider": "p1", "category": "summary", "promptTokens": 10, "completionTokens": 5, "totalTokens": 15},
            {"occurredAt": "2026-05-02T00:00:00Z", "provider": "p2", "category": "translation", "promptTokens": 0, "completionTokens": 0, "totalTokens": 0}
        ]);

        replace_raw(&db, &data.to_string()).unwrap();

        let stats = read_stats(&db).unwrap();
        assert_eq!(stats.totals.call_count, 2);
        assert_eq!(stats.totals.calls_with_usage, 1);
        assert_eq!(stats.totals.calls_without_usage, 1);
    }

    #[test]
    fn test_llm_usage_replace_raw_round_trips_project_id_and_legacy_rows() {
        let db = Database::open_in_memory().unwrap();

        let data = json!([
            {"occurredAt": "2026-05-01T00:00:00Z", "provider": "p1", "category": "summary", "promptTokens": 10, "completionTokens": 5, "totalTokens": 15},
            {"occurredAt": "2026-05-02T00:00:00Z", "provider": "p2", "category": "polish", "promptTokens": 8, "completionTokens": 2, "totalTokens": 10, "projectId": "  proj-restore  "},
            {"occurredAt": "2026-05-03T00:00:00Z", "provider": "p3", "category": "translation", "promptTokens": 4, "completionTokens": 1, "totalTokens": 5, "projectId": null},
            {"occurredAt": "2026-05-04T00:00:00Z", "provider": "p4", "category": "generic", "promptTokens": 1, "completionTokens": 1, "totalTokens": 2, "projectId": "   "}
        ]);

        replace_raw(&db, &data.to_string()).unwrap();

        let raw = read_raw(&db).unwrap();
        let parsed: Vec<Value> = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed.len(), 4);
        assert!(parsed[0].get("projectId").is_none());
        assert_eq!(parsed[1]["projectId"], "proj-restore");
        assert!(parsed[2].get("projectId").is_none());
        assert!(parsed[3].get("projectId").is_none());

        let invalid = json!([
            {"occurredAt": "2026-05-05T00:00:00Z", "provider": "p5", "category": "generic", "promptTokens": 1, "completionTokens": 1, "totalTokens": 2, "projectId": 42}
        ]);
        assert_eq!(
            parse_raw(&invalid.to_string()).unwrap_err(),
            LlmUsageParseError::InvalidRowField {
                index: 0,
                field: "projectId",
            }
        );
    }

    #[test]
    fn test_llm_usage_replace_raw_accepts_legacy_stats_object() {
        let db = Database::open_in_memory().unwrap();

        let bucket = legacy_bucket(
            json!(2),
            json!(1),
            json!(1),
            json!(20),
            json!(22),
            json!(42),
        );
        replace_raw(
            &db,
            &legacy_stats(
                bucket.clone(),
                json!({"open_ai": bucket}),
                json!({}),
                json!({}),
            )
            .to_string(),
        )
        .unwrap();

        let stats = read_stats(&db).unwrap();
        assert_eq!(stats.totals.call_count, 2);
        assert_eq!(stats.totals.total_tokens, 42);
        assert_eq!(
            stats
                .by_provider
                .get("open_ai")
                .map(|bucket| bucket.total_tokens),
            Some(42)
        );
    }

    #[test]
    fn legacy_empty_stats_object_is_valid() {
        let empty = legacy_bucket(json!(0), json!(0), json!(0), json!(0), json!(0), json!(0));
        let prepared =
            parse_raw(&legacy_stats(empty, json!({}), json!({}), json!({})).to_string()).unwrap();

        assert!(prepared.rows.is_empty());
    }

    #[test]
    fn legacy_stats_reject_malformed_shapes_counters_and_timestamps() {
        let valid = valid_legacy_bucket();
        let malformed = [
            json!({}),
            legacy_stats(valid.clone(), json!([]), json!({}), json!({})),
            legacy_stats(
                valid.clone(),
                json!({"open_ai": null}),
                json!({}),
                json!({}),
            ),
            legacy_stats(
                valid.clone(),
                json!({"open_ai": {"callCount": 1}}),
                json!({}),
                json!({}),
            ),
            legacy_stats(
                legacy_bucket(json!(1), json!(-1), json!(2), json!(0), json!(0), json!(0)),
                json!({}),
                json!({}),
                json!({}),
            ),
            legacy_stats(
                legacy_bucket(json!(1.5), json!(1), json!(0), json!(1), json!(0), json!(1)),
                json!({}),
                json!({}),
                json!({}),
            ),
            legacy_stats(
                legacy_bucket(json!(1), json!(1), json!(1), json!(1), json!(0), json!(1)),
                json!({}),
                json!({}),
                json!({}),
            ),
            legacy_stats(
                legacy_bucket(json!(1), json!(1), json!(0), json!(10), json!(5), json!(14)),
                json!({}),
                json!({}),
                json!({}),
            ),
            {
                let mut value = legacy_stats(valid.clone(), json!({}), json!({}), json!({}));
                value["startedAt"] = json!(42);
                value
            },
            {
                let mut value = legacy_stats(valid, json!({}), json!({}), json!({}));
                value["lastUpdatedAt"] = json!("not-a-timestamp");
                value
            },
        ];

        for value in malformed {
            assert!(parse_raw(&value.to_string()).is_err(), "accepted {value}");
        }
    }

    #[test]
    fn legacy_stats_reject_u64_and_token_sum_overflow() {
        let u64_overflow = r#"{"schemaVersion":1,"totals":{"callCount":18446744073709551616,"callsWithUsage":0,"callsWithoutUsage":0,"promptTokens":0,"completionTokens":0,"totalTokens":0},"byProvider":{},"byCategory":{},"daily":{}}"#;
        assert!(parse_raw(u64_overflow).is_err());

        let sum_overflow = legacy_stats(
            legacy_bucket(
                json!(1),
                json!(1),
                json!(0),
                json!(u64::MAX),
                json!(1),
                json!(u64::MAX),
            ),
            json!({}),
            json!({}),
            json!({}),
        );
        assert!(parse_raw(&sum_overflow.to_string()).is_err());

        let sqlite_row_overflow = legacy_stats(
            legacy_bucket(
                json!(1),
                json!(1),
                json!(0),
                json!(0),
                json!(0),
                json!(i64::MAX as u64 + 1),
            ),
            json!({}),
            json!({}),
            json!({}),
        );
        assert!(parse_raw(&sqlite_row_overflow.to_string()).is_err());
    }

    #[test]
    fn legacy_stats_enforce_per_bucket_and_cumulative_row_caps() {
        let oversized = legacy_stats(
            legacy_bucket(
                json!(100_001),
                json!(0),
                json!(100_001),
                json!(0),
                json!(0),
                json!(0),
            ),
            json!({}),
            json!({}),
            json!({}),
        );
        assert!(parse_raw(&oversized.to_string()).is_err());

        let first = legacy_bucket(
            json!(50_001),
            json!(0),
            json!(50_001),
            json!(0),
            json!(0),
            json!(0),
        );
        let second = legacy_bucket(
            json!(50_000),
            json!(0),
            json!(50_000),
            json!(0),
            json!(0),
            json!(0),
        );
        let cumulative = legacy_stats(
            legacy_bucket(json!(0), json!(0), json!(0), json!(0), json!(0), json!(0)),
            json!({"first": first, "second": second}),
            json!({}),
            json!({}),
        );
        assert!(parse_raw(&cumulative.to_string()).is_err());
    }

    #[test]
    fn current_rows_enforce_the_same_row_cap_before_row_parsing() {
        let content = format!("[{}]", vec!["null"; 100_001].join(","));
        let error = parse_raw(&content).unwrap_err();

        assert_eq!(error, LlmUsageParseError::RowCountLimitExceeded);
        assert!(error.to_string().contains("100000"));
    }

    #[test]
    fn valid_legacy_provider_category_daily_and_totals_sources_convert() {
        for source in ["provider", "category", "daily", "totals"] {
            let bucket = valid_legacy_bucket();
            let value = match source {
                "provider" => legacy_stats(
                    bucket.clone(),
                    json!({"open_ai": bucket}),
                    json!({}),
                    json!({}),
                ),
                "category" => legacy_stats(
                    bucket.clone(),
                    json!({}),
                    json!({"summary": bucket}),
                    json!({}),
                ),
                "daily" => legacy_stats(
                    bucket.clone(),
                    json!({}),
                    json!({}),
                    json!({"2026-05-01": bucket}),
                ),
                "totals" => legacy_stats(bucket, json!({}), json!({}), json!({})),
                _ => unreachable!(),
            };

            let prepared = parse_raw(&value.to_string()).unwrap();
            assert_eq!(prepared.rows.len(), 2, "source {source}");
            assert_eq!(prepared.rows[0].total_tokens, 15, "source {source}");
            assert_eq!(prepared.rows[1].total_tokens, 0, "source {source}");
        }
    }

    #[test]
    fn legacy_stats_reject_each_aggregate_dimension_that_disagrees_with_totals() {
        let totals = valid_legacy_bucket();
        let mismatched = legacy_bucket(json!(1), json!(1), json!(0), json!(3), json!(4), json!(7));
        let cases = [
            legacy_stats(
                totals.clone(),
                json!({"open_ai": mismatched.clone()}),
                json!({}),
                json!({}),
            ),
            legacy_stats(
                totals.clone(),
                json!({}),
                json!({"summary": mismatched.clone()}),
                json!({}),
            ),
            legacy_stats(
                totals,
                json!({}),
                json!({}),
                json!({"2026-05-01": mismatched}),
            ),
        ];

        for value in cases {
            assert!(parse_raw(&value.to_string()).is_err(), "accepted {value}");
        }
    }

    #[test]
    fn valid_full_legacy_stats_with_matching_dimensions_convert() {
        let bucket = valid_legacy_bucket();
        let value = legacy_stats(
            bucket.clone(),
            json!({"open_ai": bucket.clone()}),
            json!({"summary": bucket.clone()}),
            json!({"2026-05-01": bucket}),
        );

        assert_eq!(parse_raw(&value.to_string()).unwrap().rows.len(), 2);
    }

    #[test]
    fn legacy_expansion_shares_repeated_text_fields_between_rows() {
        let bucket = valid_legacy_bucket();
        let provider = "provider".repeat(4_096);
        let value = legacy_stats(
            bucket.clone(),
            json!({provider: bucket}),
            json!({}),
            json!({}),
        );

        let prepared = parse_raw(&value.to_string()).unwrap();
        assert_eq!(prepared.rows.len(), 2);
        assert_eq!(
            prepared.rows[0].occurred_at.as_ptr(),
            prepared.rows[1].occurred_at.as_ptr()
        );
        assert_eq!(
            prepared.rows[0].provider.as_ptr(),
            prepared.rows[1].provider.as_ptr()
        );
        assert_eq!(
            prepared.rows[0].category.as_ptr(),
            prepared.rows[1].category.as_ptr()
        );
    }

    #[test]
    fn test_llm_usage_empty_stats() {
        let db = Database::open_in_memory().unwrap();
        let stats = read_stats(&db).unwrap();
        assert_eq!(stats.totals.call_count, 0);
        assert!(stats.started_at.is_none());
    }
}
