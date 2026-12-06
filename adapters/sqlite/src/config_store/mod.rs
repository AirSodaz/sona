mod app_config;
mod library;
mod settings;

use std::collections::BTreeSet;
use std::sync::Arc;

use rusqlite::Transaction;
use serde_json::Value;
use sona_application::config::AppConfigRepositoryService;
use sona_core::config::{
    AppConfigRepositorySnapshot, AppConfigStartupProjection, AppConfigStore, AppConfigStoredState,
    ConfigError,
};
use sona_core::ports::time::ClockPort;
use sona_core::runtime::serve::ServeStartupSettings;
use sona_core::sync::{SyncEntityKind, SyncScopeConfig};

use crate::{
    DatabaseError,
    ports::Database as DatabasePort,
    sync_repository::{
        record_local_delete_in_transaction, record_local_field_change_if_absent_for_scope_expand,
        record_local_field_change_if_changed_in_transaction,
    },
};

const PORTABLE_CONFIG_FIELDS: &[&str] = &[
    "language",
    "enableTimeline",
    "enableITN",
    "batchVadEnabled",
    "vadBufferSize",
    "maxConcurrent",
    "mediaServers",
    "activeMediaServerId",
    "summaryEnabled",
    "summaryTemplateId",
    "translationLanguage",
    "polishKeywords",
    "polishPresetId",
    "polishContext",
    "polishScenario",
];

pub(crate) fn load_state_in_transaction(
    tx: &Transaction<'_>,
) -> Result<Option<AppConfigStoredState>, DatabaseError> {
    let Some(base) = app_config::load(tx)? else {
        return Ok(None);
    };
    let library = library::load(tx)?;
    Ok(Some(AppConfigStoredState {
        base_config_json: base.base_config_json,
        library,
        config_version: base.config_version,
        updated_at: base.updated_at,
        startup_projection: base.startup_projection,
    }))
}

pub(crate) fn replace_state_in_transaction(
    tx: &Transaction<'_>,
    state: &AppConfigStoredState,
) -> Result<(), DatabaseError> {
    let previous_library = library::load(tx)?;
    library::replace(tx, &state.library, state.updated_at)?;
    app_config::replace(tx, state)?;
    record_portable_config_sync(tx, state, None)?;
    record_library_sync(
        tx,
        &previous_library,
        &state.library,
        state.updated_at,
        None,
    )
}

pub(crate) fn replace_state_without_sync_in_transaction(
    tx: &Transaction<'_>,
    state: &AppConfigStoredState,
) -> Result<(), DatabaseError> {
    library::replace(tx, &state.library, state.updated_at)?;
    app_config::replace(tx, state)
}

fn record_portable_config_sync(
    tx: &Transaction<'_>,
    state: &AppConfigStoredState,
    prev_scope: Option<&SyncScopeConfig>,
) -> Result<(), DatabaseError> {
    let config: Value = serde_json::from_str(&state.base_config_json)?;
    let object = config.as_object().ok_or_else(|| {
        DatabaseError::Internal("App config must be a JSON object for sync.".to_string())
    })?;
    let now_ms = u64::try_from(state.updated_at).unwrap_or(0);
    for field in PORTABLE_CONFIG_FIELDS {
        let Some(value) = object.get(*field) else {
            continue;
        };
        let value = match *field {
            "mediaServers" => redact_sensitive_config(value, false),
            _ => value.clone(),
        };
        let _ = record_config_field(
            tx,
            SyncEntityKind::Setting,
            &format!("app-config::{field}"),
            "value",
            value,
            now_ms,
            prev_scope,
        )?;
    }
    if let Some(asr) = object.get("asr").and_then(Value::as_object) {
        if let Some(providers) = asr.get("providers") {
            let _ = record_config_field(
                tx,
                SyncEntityKind::Setting,
                "app-config::asr.providers",
                "value",
                sanitize_portable_providers(&redact_sensitive_config(providers, true)),
                now_ms,
                prev_scope,
            )?;
        }
        if let Some(selections) = asr.get("selections") {
            let _ = record_config_field(
                tx,
                SyncEntityKind::Setting,
                "app-config::asr.selections",
                "value",
                redact_sensitive_config(selections, true),
                now_ms,
                prev_scope,
            )?;
        }
    }
    if let Some(llm) = object.get("llmSettings").and_then(Value::as_object) {
        let mut llm_providers = serde_json::Map::new();
        for key in ["providers", "customProviders", "models", "modelOrder"] {
            if let Some(val) = llm.get(key) {
                let sanitized = sanitize_portable_providers(&redact_sensitive_config(val, false));
                llm_providers.insert(key.to_string(), sanitized);
            }
        }
        if !llm_providers.is_empty() {
            let _ = record_config_field(
                tx,
                SyncEntityKind::Setting,
                "app-config::llm.providers",
                "value",
                Value::Object(llm_providers),
                now_ms,
                prev_scope,
            )?;
        }
        let mut llm_selection = serde_json::Map::new();
        for key in ["activeProvider", "selections"] {
            if let Some(val) = llm.get(key) {
                llm_selection.insert(key.to_string(), val.clone());
            }
        }
        if !llm_selection.is_empty() {
            let _ = record_config_field(
                tx,
                SyncEntityKind::Setting,
                "app-config::llm.activeSelection",
                "value",
                Value::Object(llm_selection),
                now_ms,
                prev_scope,
            )?;
        }
    }
    Ok(())
}

fn is_localhost_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.contains("://localhost")
        || lower.contains("://127.0.0.1")
        || lower.contains("://[::1]")
        || lower.contains("://0.0.0.0")
}

fn sanitize_portable_providers(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(_, val)| {
                    !val.as_object().is_some_and(|obj| {
                        ["baseUrl", "apiHost", "endpoint", "url"]
                            .iter()
                            .filter_map(|k| obj.get(*k).and_then(Value::as_str))
                            .any(is_localhost_url)
                    })
                })
                .map(|(k, v)| (k.clone(), sanitize_portable_providers(v)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .filter(|val| {
                    !val.as_object().is_some_and(|obj| {
                        ["baseUrl", "apiHost", "endpoint", "url"]
                            .iter()
                            .filter_map(|k| obj.get(*k).and_then(Value::as_str))
                            .any(is_localhost_url)
                    })
                })
                .map(sanitize_portable_providers)
                .collect(),
        ),
        _ => value.clone(),
    }
}

fn redact_sensitive_config(value: &Value, strip_paths: bool) -> Value {
    match value {
        Value::Object(object) => Value::Object(
            object
                .iter()
                .filter(|(key, _)| !is_sensitive_config_key(key, strip_paths))
                .map(|(key, value)| (key.clone(), redact_sensitive_config(value, strip_paths)))
                .collect(),
        ),
        Value::Array(values) => Value::Array(
            values
                .iter()
                .map(|value| redact_sensitive_config(value, strip_paths))
                .collect(),
        ),
        _ => value.clone(),
    }
}

fn is_sensitive_config_key(key: &str, strip_paths: bool) -> bool {
    let normalized = key
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect::<String>();
    normalized.contains("apikey")
        || normalized.contains("token")
        || normalized.contains("secret")
        || normalized.contains("password")
        || normalized.contains("credential")
        || (strip_paths && (normalized.ends_with("path") || normalized.contains("directory")))
}

fn record_library_sync(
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

    record_removed_ids(
        tx,
        SyncEntityKind::SpeakerProfile,
        previous
            .speaker_profiles
            .iter()
            .map(|record| record.id.as_str()),
        current
            .speaker_profiles
            .iter()
            .map(|record| record.id.as_str()),
        now_ms,
    )?;
    for (sort_order, record) in current.speaker_profiles.iter().enumerate() {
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
    if let Some(state) = load_state_in_transaction(tx)? {
        record_portable_config_sync(tx, &state, prev_scope)?;
        record_library_sync(
            tx,
            &sona_core::config::AppConfigLibrary::default(),
            &library,
            state.updated_at,
            prev_scope,
        )?;
    } else {
        record_library_sync(
            tx,
            &sona_core::config::AppConfigLibrary::default(),
            &library,
            0,
            prev_scope,
        )?;
    }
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
        )?;
        Ok(true)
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
        if field == "updatedAt" && prev_scope.is_none() && !any_changed {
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
