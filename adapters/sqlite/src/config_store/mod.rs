pub(crate) mod app_config;
pub(crate) mod layered;
pub(crate) mod library;
mod settings;

use std::collections::BTreeSet;
use std::sync::Arc;

use rusqlite::Transaction;
use serde_json::Value;
use sona_application::config::{AppConfigRepositoryService, app_config_stored_state_from_value};
use sona_core::config::{
    AppConfigLibrary, AppConfigRepositorySnapshot, AppConfigStartupProjection, AppConfigStore,
    AppConfigStoredState, CURRENT_CONFIG_VERSION, ConfigError, DeviceConfig,
    PORTABLE_CONFIG_ENTRIES, PortableConfig, UnifiedConfigStore, compose_flat_app_config,
    split_flat_app_config,
};
use sona_core::ports::time::ClockPort;
use sona_core::runtime::serve::ServeStartupSettings;
use sona_core::sync::{
    SyncEntityKind, SyncScopeConfig, SyncedSpeakerSamplePayload, is_safe_speaker_id,
    speaker_sample_field,
};

pub use layered::SqliteUnifiedConfigAdapter;

use crate::{
    DatabaseError,
    ports::Database as DatabasePort,
    sync_repository::{
        record_local_delete_in_transaction, record_local_field_change_if_absent_for_scope_expand,
        record_local_field_change_if_changed_in_transaction,
    },
};

pub(crate) fn load_state_in_transaction(
    tx: &Transaction<'_>,
) -> Result<Option<AppConfigStoredState>, DatabaseError> {
    if let Some(base) = app_config::load(tx)? {
        let library = library::load(tx)?;
        return Ok(Some(AppConfigStoredState {
            base_config_json: base.base_config_json,
            library,
            config_version: base.config_version,
            updated_at: base.updated_at,
            startup_projection: base.startup_projection,
        }));
    }

    let portable = layered::load_portable_in_tx(tx)?;
    let device = layered::load_device_in_tx(tx)?;
    if portable.is_none() && device.is_none() {
        return Ok(None);
    }
    let portable = portable.unwrap_or_else(PortableConfig::default_seeded);
    let device = device.unwrap_or_default();
    let composed = compose_flat_app_config(&portable, &device);
    let mut state = app_config_stored_state_from_value(&composed, 0)
        .map_err(|err| DatabaseError::Internal(err.to_string()))?;
    state.config_version = CURRENT_CONFIG_VERSION;
    state.library = library::load(tx)?;
    Ok(Some(state))
}

pub(crate) fn replace_state_in_transaction(
    tx: &Transaction<'_>,
    state: &AppConfigStoredState,
) -> Result<(), DatabaseError> {
    let previous_library = library::load(tx)?;
    let previous_portable = layered::load_portable_in_tx(tx)?;
    let raw_value: Value = serde_json::from_str(&state.base_config_json)?;
    let (mut portable, device) = split_flat_app_config(&raw_value)
        .map_err(|err| DatabaseError::Internal(err.to_string()))?;
    let mut effective_library = state.library.clone();

    let prev_dict = previous_portable
        .as_ref()
        .map(|p| p.dictionary_content.as_str())
        .unwrap_or("");
    let dict_changed = prev_dict != portable.dictionary_content;
    let unified_changed =
        unified_sets_snapshot(&previous_library) != unified_sets_snapshot(&effective_library);
    let unified_hotwords_deleted = previous_library
        .hotword_sets
        .iter()
        .any(|s| s.id == sona_core::vocabulary::UNIFIED_HOTWORDS_SET_ID)
        && !effective_library
            .hotword_sets
            .iter()
            .any(|s| s.id == sona_core::vocabulary::UNIFIED_HOTWORDS_SET_ID);
    let unified_replacements_deleted = previous_library
        .text_replacement_sets
        .iter()
        .any(|s| s.id == sona_core::vocabulary::UNIFIED_REPLACEMENTS_SET_ID)
        && !effective_library
            .text_replacement_sets
            .iter()
            .any(|s| s.id == sona_core::vocabulary::UNIFIED_REPLACEMENTS_SET_ID);
    let mut dict_updated_from_library = false;

    if dict_changed && !unified_changed {
        sona_core::vocabulary::reconcile_library_from_dictionary(
            &mut effective_library,
            &portable.dictionary_content,
        );
    } else if unified_changed
        && !dict_changed
        && let Some(reconciled_dict) =
            sona_core::vocabulary::reconcile_dictionary_from_library_with_deletes(
                &portable.dictionary_content,
                &effective_library,
                unified_hotwords_deleted,
                unified_replacements_deleted,
            )
    {
        portable.dictionary_content = reconciled_dict;
        portable
            .normalize_and_validate()
            .map_err(|err| DatabaseError::Internal(err.to_string()))?;
        dict_updated_from_library = true;
    }

    library::replace_preserving_sample_meta(tx, &effective_library, state.updated_at)?;
    layered::save_portable_in_tx(tx, &portable, state.updated_at)?;
    layered::save_device_in_tx(tx, &device, state.updated_at)?;
    let mut effective_state = state.clone();
    effective_state.library = effective_library.clone();
    if dict_updated_from_library {
        let mut updated_raw = raw_value;
        let inner = unwrap_app_config_value_mut(&mut updated_raw);
        if let Some(obj) = inner.as_object_mut() {
            obj.insert(
                "dictionaryContent".to_string(),
                serde_json::json!(&portable.dictionary_content),
            );
            effective_state.base_config_json = serde_json::to_string(&updated_raw)?;
        }
    }
    app_config::replace(tx, &effective_state)?;
    record_portable_config_sync_from_model(
        tx,
        previous_portable.as_ref(),
        &portable,
        state.updated_at,
        None,
    )?;
    record_library_sync(
        tx,
        &previous_library,
        &effective_library,
        state.updated_at,
        None,
    )
}

fn unified_sets_snapshot(
    library: &AppConfigLibrary,
) -> (
    Option<&sona_core::config::HotwordSetRecord>,
    Option<&sona_core::config::TextReplacementSetRecord>,
) {
    (
        library
            .hotword_sets
            .iter()
            .find(|s| s.id == sona_core::vocabulary::UNIFIED_HOTWORDS_SET_ID),
        library
            .text_replacement_sets
            .iter()
            .find(|s| s.id == sona_core::vocabulary::UNIFIED_REPLACEMENTS_SET_ID),
    )
}

pub(crate) fn replace_state_without_sync_in_transaction(
    tx: &Transaction<'_>,
    state: &AppConfigStoredState,
) -> Result<(), DatabaseError> {
    let raw_value: Value = serde_json::from_str(&state.base_config_json)?;
    let (portable, device) = split_flat_app_config(&raw_value)
        .map_err(|err| DatabaseError::Internal(err.to_string()))?;
    library::replace_preserving_sample_meta(tx, &state.library, state.updated_at)?;
    layered::save_portable_in_tx(tx, &portable, state.updated_at)?;
    layered::save_device_in_tx(tx, &device, state.updated_at)?;
    app_config::replace(tx, state)
}

pub(crate) fn replace_portable_and_library_for_backup_in_transaction(
    tx: &Transaction<'_>,
    portable: &PortableConfig,
    preserved_device: &DeviceConfig,
    library: &AppConfigLibrary,
    updated_at: i64,
) -> Result<(), DatabaseError> {
    let mut effective_portable = portable.clone();
    let mut effective_library = library.clone();
    let has_unified_sets = effective_library
        .hotword_sets
        .iter()
        .any(|s| s.id == sona_core::vocabulary::UNIFIED_HOTWORDS_SET_ID && !s.rules.is_empty())
        || effective_library.text_replacement_sets.iter().any(|s| {
            s.id == sona_core::vocabulary::UNIFIED_REPLACEMENTS_SET_ID && !s.rules.is_empty()
        });
    if !effective_portable.dictionary_content.trim().is_empty() {
        sona_core::vocabulary::reconcile_library_from_dictionary(
            &mut effective_library,
            &effective_portable.dictionary_content,
        );
    } else if has_unified_sets
        && let Some(reconciled) = sona_core::vocabulary::reconcile_dictionary_from_library(
            &effective_portable.dictionary_content,
            &effective_library,
        )
    {
        effective_portable.dictionary_content = reconciled;
        effective_portable
            .normalize_and_validate()
            .map_err(|err| DatabaseError::Internal(err.to_string()))?;
    }

    library::replace(tx, &effective_library, updated_at)?;
    layered::save_portable_in_tx(tx, &effective_portable, updated_at)?;
    let has_device_row: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM config_device WHERE id = 1)",
        [],
        |row| row.get(0),
    )?;
    if !has_device_row {
        layered::save_device_in_tx(tx, preserved_device, updated_at)?;
    }
    layered::sync_shadow_from_layered_in_tx(
        tx,
        &effective_portable,
        preserved_device,
        updated_at,
        Some(&[]),
    )
}

fn unwrap_app_config_value_mut(raw: &mut Value) -> &mut Value {
    let key = if raw.get("sona-config").is_some_and(Value::is_object) {
        Some("sona-config")
    } else if raw.get("sona_config").is_some_and(Value::is_object) {
        Some("sona_config")
    } else if raw.get("config").is_some_and(Value::is_object) {
        Some("config")
    } else {
        None
    };
    match key {
        Some(k) => raw.get_mut(k).expect("checked object"),
        None => raw,
    }
}

pub(crate) fn record_portable_config_sync_from_model(
    tx: &Transaction<'_>,
    previous_portable: Option<&PortableConfig>,
    portable: &PortableConfig,
    updated_at: i64,
    prev_scope: Option<&SyncScopeConfig>,
) -> Result<(), DatabaseError> {
    let now_ms = u64::try_from(updated_at).unwrap_or(0);
    for entry in PORTABLE_CONFIG_ENTRIES {
        if let Some(value) = (entry.extract)(portable) {
            let _ = record_config_field(
                tx,
                SyncEntityKind::Setting,
                entry.entity_id,
                "value",
                value,
                now_ms,
                prev_scope,
            )?;
        } else if prev_scope.is_none()
            && let Some(make_clear) = entry.cleared_wire_value
        {
            let previously_present = previous_portable
                .and_then(|prev| (entry.extract)(prev))
                .is_some()
                || crate::sync_repository::has_active_setting_value_in_tx(tx, entry.entity_id)?;
            if previously_present {
                let _ = record_config_field(
                    tx,
                    SyncEntityKind::Setting,
                    entry.entity_id,
                    "value",
                    make_clear(),
                    now_ms,
                    None,
                )?;
            }
        }
    }
    Ok(())
}

pub(crate) fn record_library_sync(
    tx: &Transaction<'_>,
    previous: &sona_core::config::AppConfigLibrary,
    current: &sona_core::config::AppConfigLibrary,
    updated_at: i64,
    prev_scope: Option<&SyncScopeConfig>,
) -> Result<(), DatabaseError> {
    let now_ms = u64::try_from(updated_at).unwrap_or(0);

    record_removed_ids(
        tx,
        SyncEntityKind::SummaryTemplate,
        previous
            .summary_templates
            .iter()
            .map(|record| record.id.as_str()),
        current
            .summary_templates
            .iter()
            .map(|record| record.id.as_str()),
        now_ms,
    )?;
    for (sort_order, record) in current.summary_templates.iter().enumerate() {
        record_fields(
            tx,
            SyncEntityKind::SummaryTemplate,
            &record.id,
            [
                ("name", serde_json::json!(record.name)),
                ("instructions", serde_json::json!(record.instructions)),
                ("sortOrder", serde_json::json!(sort_order)),
                ("updatedAt", serde_json::json!(now_ms)),
            ],
            now_ms,
            prev_scope,
        )?;
    }

    record_removed_ids(
        tx,
        SyncEntityKind::PolishPreset,
        previous
            .polish_presets
            .iter()
            .map(|record| record.id.as_str()),
        current
            .polish_presets
            .iter()
            .map(|record| record.id.as_str()),
        now_ms,
    )?;
    for (sort_order, record) in current.polish_presets.iter().enumerate() {
        record_fields(
            tx,
            SyncEntityKind::PolishPreset,
            &record.id,
            [
                ("name", serde_json::json!(record.name)),
                ("context", serde_json::json!(record.context)),
                ("sortOrder", serde_json::json!(sort_order)),
                ("updatedAt", serde_json::json!(now_ms)),
            ],
            now_ms,
            prev_scope,
        )?;
    }

    let previous_set_ids = vocabulary_set_ids(previous);
    let current_set_ids = vocabulary_set_ids(current);
    record_removed_ids(
        tx,
        SyncEntityKind::VocabularySet,
        previous_set_ids.iter().map(String::as_str),
        current_set_ids.iter().map(String::as_str),
        now_ms,
    )?;
    let previous_rule_ids = vocabulary_rule_ids(previous);
    let current_rule_ids = vocabulary_rule_ids(current);
    record_removed_ids(
        tx,
        SyncEntityKind::VocabularyRule,
        previous_rule_ids.iter().map(String::as_str),
        current_rule_ids.iter().map(String::as_str),
        now_ms,
    )?;

    for (sort_order, set) in current.text_replacement_sets.iter().enumerate() {
        let entity_id = format!("text_replacement::{}", set.id);
        record_fields(
            tx,
            SyncEntityKind::VocabularySet,
            &entity_id,
            [
                ("name", serde_json::json!(set.name)),
                ("enabled", serde_json::json!(set.enabled)),
                ("ignoreCase", serde_json::json!(set.ignore_case)),
                ("sortOrder", serde_json::json!(sort_order)),
                ("updatedAt", serde_json::json!(now_ms)),
            ],
            now_ms,
            prev_scope,
        )?;
        for (rule_order, rule) in set.rules.iter().enumerate() {
            let rule_id = format!("text_replacement::{}::{}", set.id, rule.id);
            record_fields(
                tx,
                SyncEntityKind::VocabularyRule,
                &rule_id,
                [
                    ("from", serde_json::json!(rule.from)),
                    ("to", serde_json::json!(rule.to)),
                    ("sortOrder", serde_json::json!(rule_order)),
                ],
                now_ms,
                prev_scope,
            )?;
        }
    }
    for (sort_order, set) in current.hotword_sets.iter().enumerate() {
        let entity_id = format!("hotword::{}", set.id);
        record_fields(
            tx,
            SyncEntityKind::VocabularySet,
            &entity_id,
            [
                ("name", serde_json::json!(set.name)),
                ("enabled", serde_json::json!(set.enabled)),
                ("sortOrder", serde_json::json!(sort_order)),
                ("updatedAt", serde_json::json!(now_ms)),
            ],
            now_ms,
            prev_scope,
        )?;
        for (rule_order, rule) in set.rules.iter().enumerate() {
            let rule_id = format!("hotword::{}::{}", set.id, rule.id);
            record_fields(
                tx,
                SyncEntityKind::VocabularyRule,
                &rule_id,
                [
                    ("text", serde_json::json!(rule.text)),
                    ("sortOrder", serde_json::json!(rule_order)),
                ],
                now_ms,
                prev_scope,
            )?;
        }
    }
    for (sort_order, set) in current.polish_keyword_sets.iter().enumerate() {
        let entity_id = format!("polish_keyword::{}", set.id);
        record_fields(
            tx,
            SyncEntityKind::VocabularySet,
            &entity_id,
            [
                ("name", serde_json::json!(set.name)),
                ("enabled", serde_json::json!(set.enabled)),
                ("keywords", serde_json::json!(set.keywords)),
                ("sortOrder", serde_json::json!(sort_order)),
                ("updatedAt", serde_json::json!(now_ms)),
            ],
            now_ms,
            prev_scope,
        )?;
    }

    record_speaker_profiles_sync(
        tx,
        &previous.speaker_profiles,
        &current.speaker_profiles,
        now_ms,
        prev_scope,
    )
}

fn record_speaker_profiles_sync(
    tx: &Transaction<'_>,
    previous: &[sona_core::config::SpeakerProfileRecord],
    current: &[sona_core::config::SpeakerProfileRecord],
    now_ms: u64,
    prev_scope: Option<&SyncScopeConfig>,
) -> Result<(), DatabaseError> {
    use std::collections::HashMap;
    record_removed_ids(
        tx,
        SyncEntityKind::SpeakerProfile,
        previous.iter().map(|record| record.id.as_str()),
        current.iter().map(|record| record.id.as_str()),
        now_ms,
    )?;
    let previous_by_id: HashMap<&str, &sona_core::config::SpeakerProfileRecord> = previous
        .iter()
        .map(|record| (record.id.as_str(), record))
        .collect();
    for (sort_order, record) in current.iter().enumerate() {
        record_fields(
            tx,
            SyncEntityKind::SpeakerProfile,
            &record.id,
            [
                ("name", serde_json::json!(record.name)),
                ("enabled", serde_json::json!(record.enabled)),
                ("scope", serde_json::json!(record.scope)),
                ("projectIds", serde_json::json!(record.project_ids)),
                ("sortOrder", serde_json::json!(sort_order)),
                ("updatedAt", serde_json::json!(now_ms)),
            ],
            now_ms,
            prev_scope,
        )?;
        let current_sample_ids: BTreeSet<&str> = record
            .samples
            .iter()
            .map(|sample| sample.id.as_str())
            .collect();
        if let Some(prev_profile) = previous_by_id.get(record.id.as_str()) {
            for prev_sample in &prev_profile.samples {
                if !current_sample_ids.contains(prev_sample.id.as_str())
                    && is_safe_speaker_id(&prev_sample.id)
                {
                    let field = speaker_sample_field(&prev_sample.id);
                    record_config_field(
                        tx,
                        SyncEntityKind::SpeakerProfile,
                        &record.id,
                        &field,
                        Value::Null,
                        now_ms,
                        prev_scope,
                    )?;
                }
            }
        }
        // Only emit metadata immediately for samples whose blob is already confirmed uploaded.
        // New/un-uploaded samples are emitted by pre-sync after the blob upload succeeds so
        // remote state never contains dangling blob references.
        for (sample_order, sample) in record.samples.iter().enumerate() {
            if !is_safe_speaker_id(&sample.id) {
                continue;
            }
            let uploaded_meta: Option<(String, i64)> = tx
                .query_row(
                    "SELECT s.content_hash, s.byte_size
                     FROM speaker_profile_samples s
                     INNER JOIN sync_speaker_blobs b ON b.content_hash = s.content_hash
                     WHERE s.profile_id = ?1 AND s.id = ?2
                       AND s.content_hash != ''
                       AND b.uploaded_at_ms IS NOT NULL",
                    rusqlite::params![record.id, sample.id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .ok();
            if let Some((content_hash, byte_size)) = uploaded_meta {
                let payload = SyncedSpeakerSamplePayload {
                    source_name: sample.source_name.clone(),
                    duration_seconds: sample.duration_seconds,
                    sort_order: u32::try_from(sample_order).unwrap_or(u32::MAX),
                    content_hash,
                    byte_size: byte_size.max(0) as u64,
                };
                if let Ok(value) = serde_json::to_value(payload) {
                    let field = speaker_sample_field(&sample.id);
                    record_config_field(
                        tx,
                        SyncEntityKind::SpeakerProfile,
                        &record.id,
                        &field,
                        value,
                        now_ms,
                        prev_scope,
                    )?;
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn seed_sync_config_baseline_in_transaction(
    tx: &Transaction<'_>,
) -> Result<(), DatabaseError> {
    seed_sync_config_baseline_with_filter(tx, None)
}

pub(crate) fn seed_missing_sync_config_baseline_in_transaction(
    tx: &Transaction<'_>,
    prev_scope: &SyncScopeConfig,
) -> Result<(), DatabaseError> {
    seed_sync_config_baseline_with_filter(tx, Some(prev_scope))
}

fn seed_sync_config_baseline_with_filter(
    tx: &Transaction<'_>,
    prev_scope: Option<&SyncScopeConfig>,
) -> Result<(), DatabaseError> {
    let library = library::load(tx)?;
    let portable = layered::load_portable_in_tx(tx)?;
    let updated_at = tx
        .query_row(
            "SELECT updated_at FROM config_portable WHERE id = 1",
            [],
            |row| row.get::<_, i64>(0),
        )
        .ok()
        .or_else(|| {
            tx.query_row(
                "SELECT updated_at FROM app_config WHERE id = 1",
                [],
                |row| row.get::<_, i64>(0),
            )
            .ok()
        })
        .unwrap_or(0);
    if let Some(portable) = portable {
        record_portable_config_sync_from_model(tx, None, &portable, updated_at, prev_scope)?;
    }
    record_library_sync(
        tx,
        &sona_core::config::AppConfigLibrary::default(),
        &library,
        updated_at,
        prev_scope,
    )?;
    Ok(())
}

fn record_config_field(
    tx: &Transaction<'_>,
    kind: SyncEntityKind,
    entity_id: &str,
    field: &str,
    value: Value,
    now_ms: u64,
    prev_scope: Option<&SyncScopeConfig>,
) -> Result<bool, DatabaseError> {
    if let Some(prev_scope) = prev_scope {
        record_local_field_change_if_absent_for_scope_expand(
            tx, kind, entity_id, field, value, now_ms, prev_scope,
        )
    } else {
        record_local_field_change_if_changed_in_transaction(
            tx, kind, entity_id, field, value, now_ms,
        )
    }
}

fn record_fields<const N: usize>(
    tx: &Transaction<'_>,
    kind: SyncEntityKind,
    entity_id: &str,
    fields: [(&str, Value); N],
    now_ms: u64,
    prev_scope: Option<&SyncScopeConfig>,
) -> Result<(), DatabaseError> {
    let mut any_changed = false;
    for (field, value) in fields {
        if field == "updatedAt" && !any_changed {
            continue;
        }
        if record_config_field(tx, kind, entity_id, field, value, now_ms, prev_scope)? {
            any_changed = true;
        }
    }
    Ok(())
}

fn record_removed_ids<'a>(
    tx: &Transaction<'_>,
    kind: SyncEntityKind,
    previous: impl Iterator<Item = &'a str>,
    current: impl Iterator<Item = &'a str>,
    now_ms: u64,
) -> Result<(), DatabaseError> {
    let current = current.collect::<BTreeSet<_>>();
    for entity_id in previous.filter(|entity_id| !current.contains(entity_id)) {
        record_local_delete_in_transaction(tx, kind, entity_id, now_ms)?;
    }
    Ok(())
}

fn vocabulary_set_ids(library: &sona_core::config::AppConfigLibrary) -> Vec<String> {
    library
        .text_replacement_sets
        .iter()
        .map(|set| format!("text_replacement::{}", set.id))
        .chain(
            library
                .hotword_sets
                .iter()
                .map(|set| format!("hotword::{}", set.id)),
        )
        .chain(
            library
                .polish_keyword_sets
                .iter()
                .map(|set| format!("polish_keyword::{}", set.id)),
        )
        .collect()
}

fn vocabulary_rule_ids(library: &sona_core::config::AppConfigLibrary) -> Vec<String> {
    library
        .text_replacement_sets
        .iter()
        .flat_map(|set| {
            set.rules
                .iter()
                .map(|rule| format!("text_replacement::{}::{}", set.id, rule.id))
        })
        .chain(library.hotword_sets.iter().flat_map(|set| {
            set.rules
                .iter()
                .map(|rule| format!("hotword::{}::{}", set.id, rule.id))
        }))
        .collect()
}

pub(crate) fn clear_setting_in_transaction(
    tx: &Transaction<'_>,
    key: &str,
) -> Result<(), DatabaseError> {
    tx.execute("DELETE FROM app_settings WHERE key = ?1", [key])?;
    Ok(())
}

#[derive(Clone)]
pub struct SqliteConfigStore<D = crate::Database>
where
    D: DatabasePort,
{
    db: Arc<D>,
}

crate::impl_db_repository!(SqliteConfigStore);

pub struct SqliteAppConfigAdapter<D = crate::Database>
where
    D: DatabasePort,
{
    store: SqliteConfigStore<D>,
    clock: Arc<dyn ClockPort>,
}

impl<D> SqliteAppConfigAdapter<D>
where
    D: DatabasePort,
{
    pub fn new(db: Arc<D>, clock: Arc<dyn ClockPort>) -> Self {
        Self {
            store: SqliteConfigStore::new(db),
            clock,
        }
    }

    pub fn load_config(&self) -> Result<Option<Value>, ConfigError> {
        self.service().load_config()
    }

    pub fn inspect_state(&self) -> Result<Option<AppConfigRepositorySnapshot>, ConfigError> {
        self.service().inspect_state()
    }

    pub fn save_config(&self, config: &Value) -> Result<(), ConfigError> {
        self.service().save_config(config)
    }

    /// Persists `app_config` without enqueueing portable config fields into `sync_outbox`.
    /// Used when materializing synced credentials locally so redacted secrets do not
    /// re-emit unchanged `Setting` operations on every sync cycle.
    pub fn save_config_with_tx_hook<F>(&self, config: &Value, tx_hook: F) -> Result<(), ConfigError>
    where
        F: FnOnce(&Transaction<'_>) -> Result<(), DatabaseError>,
    {
        let updated_at = self.clock.now_ms()? as i64;
        let state =
            sona_application::config::app_config_stored_state_from_value(config, updated_at)?;
        self.store
            .get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_rw_transaction(|tx| {
                tx_hook(tx)?;
                replace_state_in_transaction(tx, &state)
            })
            .map_err(|error| ConfigError::Repository(error.to_string()))
    }

    pub fn save_config_without_sync(&self, config: &Value) -> Result<(), ConfigError> {
        let updated_at = self.clock.now_ms()? as i64;
        let state =
            sona_application::config::app_config_stored_state_from_value(config, updated_at)?;
        self.store
            .get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_rw_transaction(|tx| replace_state_without_sync_in_transaction(tx, &state))
            .map_err(|error| ConfigError::Repository(error.to_string()))
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<Value>, ConfigError> {
        self.service().get_setting(key)
    }

    pub fn set_setting(&self, key: &str, value: &Value) -> Result<(), ConfigError> {
        self.service().set_setting(key, value)
    }

    pub fn load_app_config_payload(&self) -> Result<Option<Value>, ConfigError> {
        self.service().load_app_config_payload()
    }

    pub fn load_serve_startup_settings(&self) -> Result<Option<ServeStartupSettings>, ConfigError> {
        self.service().load_serve_startup_settings()
    }

    fn service(&self) -> AppConfigRepositoryService<'_> {
        AppConfigRepositoryService::new(&self.store, self.clock.as_ref())
    }
}

impl<D> SqliteConfigStore<D>
where
    D: DatabasePort,
{
    pub fn replace_speaker_profiles(
        &self,
        profiles: &[sona_core::config::SpeakerProfileRecord],
        updated_at: i64,
    ) -> Result<Vec<String>, ConfigError> {
        self.get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_rw_transaction(|tx| {
                let previous = library::load_speaker_profiles_in_tx(tx)?;
                let previous_ids = previous.iter().map(|record| record.id.clone()).collect();
                library::replace_speaker_profiles(tx, profiles, updated_at)?;
                record_speaker_profiles_sync(
                    tx,
                    &previous,
                    profiles,
                    updated_at.max(0) as u64,
                    None,
                )?;
                Ok(previous_ids)
            })
            .map_err(|error| ConfigError::Repository(error.to_string()))
    }

    pub fn load_speaker_profiles(
        &self,
    ) -> Result<Vec<sona_core::config::SpeakerProfileRecord>, ConfigError> {
        self.get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_connection(|conn| {
                let tx = conn.unchecked_transaction()?;
                let profiles = library::load_speaker_profiles_in_tx(&tx)?;
                tx.commit()?;
                Ok(profiles)
            })
            .map_err(|error| ConfigError::Repository(error.to_string()))
    }
}

impl<D> AppConfigStore for SqliteConfigStore<D>
where
    D: DatabasePort,
{
    fn load_state(&self) -> Result<Option<AppConfigStoredState>, ConfigError> {
        self.get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_connection(|conn| {
                let tx = conn.unchecked_transaction()?;
                let state = load_state_in_transaction(&tx)?;
                tx.commit()?;
                Ok(state)
            })
            .map_err(|error| ConfigError::Repository(error.to_string()))
    }

    fn load_base_config_json(&self) -> Result<Option<String>, ConfigError> {
        self.get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_connection(app_config::load_base_config_json)
            .map_err(|error| ConfigError::Repository(error.to_string()))
    }

    fn load_startup_projection(&self) -> Result<Option<AppConfigStartupProjection>, ConfigError> {
        self.get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_connection(app_config::load_startup_projection)
            .map_err(|error| ConfigError::Repository(error.to_string()))
    }

    fn replace_state(&self, state: AppConfigStoredState) -> Result<(), ConfigError> {
        self.get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_rw_transaction(|tx| replace_state_in_transaction(tx, &state))
            .map_err(|error| ConfigError::Repository(error.to_string()))
    }

    fn load_setting_json(&self, key: &str) -> Result<Option<String>, ConfigError> {
        self.get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_connection(|conn| settings::load(conn, key))
            .map_err(|error| ConfigError::Repository(error.to_string()))
    }

    fn set_setting_json(&self, key: &str, value_json: String) -> Result<(), ConfigError> {
        self.get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_rw_transaction(|tx| settings::set(tx, key, &value_json))
            .map_err(|error| ConfigError::Repository(error.to_string()))
    }
}

impl<D> UnifiedConfigStore for SqliteConfigStore<D>
where
    D: DatabasePort,
{
    fn load_portable(&self) -> Result<Option<PortableConfig>, ConfigError> {
        self.get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_connection(layered::load_portable_from_conn)
            .map_err(|error| ConfigError::Repository(error.to_string()))
    }

    fn save_portable(&self, config: &PortableConfig, updated_at: i64) -> Result<(), ConfigError> {
        let mut clean = config.clone();
        clean.normalize_and_validate()?;
        self.get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_rw_transaction(|tx| save_portable_tx_with_sync(tx, None, &clean, updated_at))
            .map_err(|error| ConfigError::Repository(error.to_string()))
    }

    fn patch_portable(
        &self,
        patch: &sona_core::config::PortableConfigPatch,
        updated_at: i64,
    ) -> Result<PortableConfig, ConfigError> {
        let mut validation_error: Option<ConfigError> = None;
        let result = self
            .get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_rw_transaction(|tx| {
                let previous = layered::load_portable_in_tx(tx)?;
                let mut next = previous
                    .clone()
                    .unwrap_or_else(PortableConfig::default_seeded);
                if let Err(err) = next.apply_patch(patch) {
                    validation_error = Some(err);
                    return Err(DatabaseError::Internal("validation failed".to_string()));
                }
                save_portable_tx_with_sync(tx, previous.as_ref(), &next, updated_at)?;
                Ok(next)
            });
        if let Some(err) = validation_error {
            return Err(err);
        }
        result.map_err(|error| ConfigError::Repository(error.to_string()))
    }

    fn load_device(&self) -> Result<Option<DeviceConfig>, ConfigError> {
        self.get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_connection(layered::load_device_from_conn)
            .map_err(|error| ConfigError::Repository(error.to_string()))
    }

    fn save_device(&self, config: &DeviceConfig, updated_at: i64) -> Result<(), ConfigError> {
        let mut clean = config.clone();
        clean.normalize_and_validate()?;
        self.get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_rw_transaction(|tx| {
                layered::save_device_in_tx(tx, &clean, updated_at)?;
                let portable = layered::load_portable_or_default_in_tx(tx)?;
                layered::sync_shadow_from_layered_in_tx(tx, &portable, &clean, updated_at, None)
            })
            .map_err(|error| ConfigError::Repository(error.to_string()))
    }

    fn patch_device(
        &self,
        patch: &sona_core::config::DeviceConfigPatch,
        updated_at: i64,
    ) -> Result<DeviceConfig, ConfigError> {
        let mut validation_error: Option<ConfigError> = None;
        let result = self
            .get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_rw_transaction(|tx| {
                let mut next = layered::load_device_or_default_in_tx(tx)?;
                if let Err(err) = next.apply_patch(patch) {
                    validation_error = Some(err);
                    return Err(DatabaseError::Internal("validation failed".to_string()));
                }
                layered::save_device_in_tx(tx, &next, updated_at)?;
                let portable = layered::load_portable_or_default_in_tx(tx)?;
                layered::sync_shadow_from_layered_in_tx(tx, &portable, &next, updated_at, None)?;
                Ok(next)
            });
        if let Some(err) = validation_error {
            return Err(err);
        }
        result.map_err(|error| ConfigError::Repository(error.to_string()))
    }

    fn load_startup_projection(&self) -> Result<Option<AppConfigStartupProjection>, ConfigError> {
        self.get_db()
            .map_err(|error| ConfigError::Repository(error.to_string()))?
            .with_connection(layered::load_startup_projection)
            .map_err(|error| ConfigError::Repository(error.to_string()))
    }
}

fn save_portable_tx_with_sync(
    tx: &Transaction<'_>,
    preloaded_previous: Option<&PortableConfig>,
    clean: &PortableConfig,
    updated_at: i64,
) -> Result<(), DatabaseError> {
    let loaded_prev;
    let previous_portable = match preloaded_previous {
        Some(prev) => Some(prev),
        None => {
            loaded_prev = layered::load_portable_in_tx(tx)?;
            loaded_prev.as_ref()
        }
    };
    let dictionary_changed = previous_portable
        .map(|prev| prev.dictionary_content != clean.dictionary_content)
        .unwrap_or_else(|| !clean.dictionary_content.trim().is_empty());

    layered::save_portable_in_tx(tx, clean, updated_at)?;
    record_portable_config_sync_from_model(tx, previous_portable, clean, updated_at, None)?;

    if dictionary_changed {
        let previous_library = library::load(tx)?;
        let mut next_library = previous_library.clone();
        if sona_core::vocabulary::reconcile_library_from_dictionary(
            &mut next_library,
            &clean.dictionary_content,
        ) {
            library::replace_hotword_and_replacement_sets(
                tx,
                &next_library.hotword_sets,
                &next_library.text_replacement_sets,
                updated_at,
            )?;
            record_library_sync(tx, &previous_library, &next_library, updated_at, None)?;
        }
    }

    let device = layered::load_device_or_default_in_tx(tx)?;
    layered::sync_shadow_from_layered_in_tx(tx, clean, &device, updated_at, None)
}
