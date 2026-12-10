use crate::application_context::ContextSource;
use crate::json_bridge::parse_core_json;
use crate::{SonaCoreBindingError, SonaCoreBindingResult};
use serde_json::Value;
use sona_core::config::{
    ConfigError, DeviceConfig, DeviceConfigPatch, PortableConfig, PortableConfigPatch,
    extract_config_credentials, validate_app_config,
};
use sona_core::ports::time::ClockPort;
use sona_core::sync::SyncCredentialStorePort;
use sona_runtime_fs::SystemClock;
use sona_sqlite::{SqliteAppConfigAdapter, SqliteUnifiedConfigAdapter};

pub(crate) fn load_app_config_json(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<Option<String>> {
    with_app_config_adapter(context, |adapter| adapter.load_config())?
        .map(|config| serde_json::to_string(&config).map_err(config_repository_error))
        .transpose()
}

pub(crate) async fn save_app_config_json(
    context: impl Into<ContextSource>,
    config_json: String,
) -> SonaCoreBindingResult<()> {
    let config: Value = parse_core_json(&config_json, "app config")?;
    validate_app_config(&config).map_err(|error| SonaCoreBindingError::InvalidInput {
        reason: format!("Invalid app config: {error}"),
    })?;

    let context = context.into().resolve().map_err(config_repository_error)?;
    let adapter = context
        .sqlite()
        .app_config_adapter(std::sync::Arc::new(SystemClock));
    let previous_config = adapter.load_config().map_err(config_repository_error)?;

    let now_ms = SystemClock.now_ms().unwrap_or(0);
    // Only the incoming payload is authoritative: unioning the stored row resurrects
    // providers the caller deliberately removed.
    let extracted = extract_config_credentials(&config, now_ms);
    let store = context.app_credential_store();
    if !extracted.is_empty() && !store.is_registered() {
        return Err(SonaCoreBindingError::InvalidInput {
            reason: "Refusing to persist app config containing credentials: no host credential store is registered.".to_string(),
        });
    }
    // Nothing to persist and nothing to prune when no host store can answer.
    let skip_host_store = extracted.is_empty() && !store.is_registered();

    let mut before: std::collections::BTreeMap<String, sona_core::sync::LocalCredentialRecord> =
        std::collections::BTreeMap::new();
    let mut failed_ids: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut upserted: Vec<String> = Vec::new();
    if !skip_host_store {
        let (readable_records, failed_entity_ids) = store
            .list_local_credentials_lenient()
            .await
            .map_err(|err| SonaCoreBindingError::ConfigRepository {
                reason: err.to_string(),
            })?;
        before = readable_records
            .into_iter()
            .map(|record| (record.entity_id.clone(), record))
            .collect();
        failed_ids = failed_entity_ids.into_iter().collect();

        for record in &extracted {
            match store.upsert_local_credential(record).await {
                Ok(true) => {
                    upserted.push(record.entity_id.clone());
                }
                Ok(false) => {
                    rollback_credentials(&store, &before, &upserted).await;
                    return Err(SonaCoreBindingError::ConfigRepository {
                        reason: format!(
                            "Host credential store rejected saving credential '{}'.",
                            record.entity_id
                        ),
                    });
                }
                Err(err) => {
                    rollback_credentials(&store, &before, &upserted).await;
                    return Err(SonaCoreBindingError::ConfigRepository {
                        reason: err.to_string(),
                    });
                }
            }
        }
    }

    let mut stripped = config.clone();
    sona_core::config::strip_secret_keys_from_flat_app_config(&mut stripped);
    if let Err(err) = adapter.save_config(&stripped) {
        rollback_credentials(&store, &before, &upserted).await;
        return Err(config_repository_error(err));
    }

    let prev_root = previous_config
        .as_ref()
        .and_then(|value| sona_core::config::unwrap_app_config_payload(value).as_object());
    if !skip_host_store
        && let Some(root) = sona_core::config::unwrap_app_config_payload(&config).as_object()
    {
        for record in before.values() {
            if upserted.contains(&record.entity_id) || failed_ids.contains(&record.entity_id) {
                continue;
            }
            let should_prune = sona_core::config::should_prune_config_credential(
                record.payload.category,
                &record.payload.target_id,
                root,
            ) && (sona_core::config::flat_config_explicitly_clears_credential(
                record.payload.category,
                &record.payload.target_id,
                root,
            ) || prev_root.is_some_and(|prev| {
                sona_core::config::flat_config_mentions_credential_target(
                    record.payload.category,
                    &record.payload.target_id,
                    prev,
                )
            }));
            if !should_prune {
                continue;
            }
            // A stale secret in the host store is not data loss; the config save already landed.
            if let Err(err) = store.delete_local_credential(&record.entity_id).await {
                log::error!(
                    "[AppConfig] Failed to prune credential '{}': {err}",
                    record.entity_id
                );
            }
        }
    }

    context
        .sqlite()
        .mark_credential_migration_done()
        .map_err(config_repository_error)?;
    Ok(())
}

async fn rollback_credentials(
    store: &crate::app_credential_bridge::HostAppCredentialStore,
    before: &std::collections::BTreeMap<String, sona_core::sync::LocalCredentialRecord>,
    upserted: &[String],
) {
    for entity_id in upserted {
        let restored = match before.get(entity_id) {
            Some(record) => store.upsert_local_credential(record).await.map(|_| ()),
            None => store.delete_local_credential(entity_id).await,
        };
        if let Err(err) = restored {
            log::error!("[AppConfig] Failed to roll back credential '{entity_id}': {err}");
        }
    }
}

pub(crate) fn get_app_setting_json(
    context: impl Into<ContextSource>,
    key: String,
) -> SonaCoreBindingResult<Option<String>> {
    with_app_config_adapter(context, |adapter| adapter.get_setting(&key))?
        .map(|value| serde_json::to_string(&value).map_err(config_repository_error))
        .transpose()
}

pub(crate) fn set_app_setting_json(
    context: impl Into<ContextSource>,
    key: String,
    value_json: String,
) -> SonaCoreBindingResult<()> {
    let value: Value = parse_core_json(&value_json, "app setting")?;
    with_app_config_adapter(context, |adapter| adapter.set_setting(&key, &value))
}

pub(crate) fn load_portable_config_json(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<String> {
    let portable = with_unified_config_adapter(context, |adapter| adapter.load_portable())?;
    serde_json::to_string(&portable).map_err(config_repository_error)
}

pub(crate) fn save_portable_config_json(
    context: impl Into<ContextSource>,
    config_json: String,
) -> SonaCoreBindingResult<String> {
    let config: PortableConfig = parse_layered_json(&config_json, "portable config")?;
    let saved = with_unified_config_adapter(context, |adapter| adapter.save_portable(config))?;
    serde_json::to_string(&saved).map_err(config_repository_error)
}

pub(crate) fn patch_portable_config_json(
    context: impl Into<ContextSource>,
    patch_json: String,
) -> SonaCoreBindingResult<String> {
    let patch: PortableConfigPatch = parse_layered_json(&patch_json, "portable config patch")?;
    let saved = with_unified_config_adapter(context, |adapter| adapter.patch_portable(&patch))?;
    serde_json::to_string(&saved).map_err(config_repository_error)
}

pub(crate) fn load_device_config_json(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<String> {
    let device = with_unified_config_adapter(context, |adapter| adapter.load_device())?;
    serde_json::to_string(&device).map_err(config_repository_error)
}

pub(crate) fn save_device_config_json(
    context: impl Into<ContextSource>,
    config_json: String,
) -> SonaCoreBindingResult<String> {
    let config: DeviceConfig = parse_layered_json(&config_json, "device config")?;
    let saved = with_unified_config_adapter(context, |adapter| adapter.save_device(config))?;
    serde_json::to_string(&saved).map_err(config_repository_error)
}

pub(crate) fn patch_device_config_json(
    context: impl Into<ContextSource>,
    patch_json: String,
) -> SonaCoreBindingResult<String> {
    let patch: DeviceConfigPatch = parse_layered_json(&patch_json, "device config patch")?;
    let saved = with_unified_config_adapter(context, |adapter| adapter.patch_device(&patch))?;
    serde_json::to_string(&saved).map_err(config_repository_error)
}

fn parse_layered_json<T: serde::de::DeserializeOwned>(
    raw: &str,
    label: &str,
) -> SonaCoreBindingResult<T> {
    serde_json::from_str(raw).map_err(|error| SonaCoreBindingError::InvalidInput {
        reason: format!("Invalid {label} JSON: {error}"),
    })
}

fn with_unified_config_adapter<T, F>(
    context: impl Into<ContextSource>,
    operation: F,
) -> SonaCoreBindingResult<T>
where
    F: FnOnce(&SqliteUnifiedConfigAdapter) -> Result<T, ConfigError>,
{
    let context = context.into().resolve().map_err(config_repository_error)?;
    let adapter = context
        .sqlite()
        .unified_config_adapter(std::sync::Arc::new(SystemClock));
    operation(&adapter).map_err(config_repository_error)
}

fn with_app_config_adapter<T, F>(
    context: impl Into<ContextSource>,
    operation: F,
) -> SonaCoreBindingResult<T>
where
    F: FnOnce(&SqliteAppConfigAdapter) -> Result<T, ConfigError>,
{
    let context = context.into().resolve().map_err(config_repository_error)?;
    let adapter = context
        .sqlite()
        .app_config_adapter(std::sync::Arc::new(SystemClock));
    operation(&adapter).map_err(config_repository_error)
}

fn config_repository_error(reason: impl ToString) -> SonaCoreBindingError {
    SonaCoreBindingError::ConfigRepository {
        reason: reason.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        get_app_setting_json, load_app_config_json, load_device_config_json,
        load_portable_config_json, patch_device_config_json, patch_portable_config_json,
        save_app_config_json, save_device_config_json, save_portable_config_json,
        set_app_setting_json,
    };
    use crate::SonaCoreBindingError;
    use serde_json::{Value, json};
    use std::collections::HashSet;
    use std::fs;

    struct TestDir(tempfile::TempDir);

    impl TestDir {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }

        fn context(&self) -> String {
            self.0.path().to_string_lossy().into_owned()
        }

        fn file_path(&self) -> String {
            let path = self.0.path().join("not-a-directory");
            fs::write(&path, "file").unwrap();
            path.to_string_lossy().into_owned()
        }
    }

    fn full_config() -> Value {
        json!({
            "sona-config": {
                "theme": "dark",
                "configVersion": 7,
                "summaryCustomTemplates": [
                    {"id":"duplicate","name":"Summary A","instructions":"A"},
                    {"id":"duplicate","name":"Summary B","instructions":"B"}
                ],
                "polishCustomPresets": [
                    {"id":"","name":"Polish","context":"Formal"}
                ],
                "textReplacementSets": [{
                    "id":"","name":"Replacement","enabled":true,"ignoreCase":true,
                    "rules":[
                        {"id":"same-rule","from":"a","to":"A"},
                        {"id":"same-rule","from":"b","to":"B"}
                    ]
                }],
                "hotwordSets": [{
                    "id":"","name":"Hotwords","enabled":true,
                    "rules":[{"id":"","text":"Sona"}]
                }],
                "polishKeywordSets": [{
                    "id":"","name":"Keywords","enabled":false,"keywords":"clear, concise"
                }],
                "speakerProfiles": [{
                    "id":"","name":"Alice","enabled":true,
                    "samples":[{
                        "id":"","filePath":"alice.wav","sourceName":"Alice sample",
                        "durationSeconds":12.5
                    }]
                }]
            }
        })
    }

    fn assert_non_empty_unique_ids(values: &[Value]) {
        let ids = values
            .iter()
            .map(|value| value["id"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert!(ids.iter().all(|id| !id.trim().is_empty()));
        assert_eq!(ids.iter().copied().collect::<HashSet<_>>().len(), ids.len());
    }

    #[test]
    fn empty_repository_loads_none() {
        let dir = TestDir::new();

        assert_eq!(load_app_config_json(dir.context()).unwrap(), None);
    }

    #[tokio::test]
    async fn save_and_load_round_trip_complete_config_and_repair_ids() {
        let dir = TestDir::new();

        save_app_config_json(dir.context(), full_config().to_string())
            .await
            .unwrap();
        let loaded: Value =
            serde_json::from_str(&load_app_config_json(dir.context()).unwrap().unwrap()).unwrap();
        let config = &loaded["sona-config"];

        assert_eq!(config["theme"], json!("dark"));
        assert_non_empty_unique_ids(config["summaryCustomTemplates"].as_array().unwrap());
        assert_eq!(
            config["summaryCustomTemplates"][1]["instructions"],
            json!("B")
        );
        assert_non_empty_unique_ids(config["polishCustomPresets"].as_array().unwrap());
        assert_eq!(config["polishCustomPresets"][0]["context"], json!("Formal"));
        assert_non_empty_unique_ids(config["textReplacementSets"].as_array().unwrap());
        assert_non_empty_unique_ids(
            config["textReplacementSets"][0]["rules"]
                .as_array()
                .unwrap(),
        );
        assert_eq!(config["textReplacementSets"][0]["ignoreCase"], json!(true));
        assert_eq!(
            config["textReplacementSets"][0]["rules"][1]["to"],
            json!("B")
        );
        assert_non_empty_unique_ids(config["hotwordSets"].as_array().unwrap());
        assert_non_empty_unique_ids(config["hotwordSets"][0]["rules"].as_array().unwrap());
        assert_eq!(config["hotwordSets"][0]["rules"][0]["text"], json!("Sona"));
        assert_non_empty_unique_ids(config["polishKeywordSets"].as_array().unwrap());
        assert_eq!(
            config["polishKeywordSets"][0]["keywords"],
            json!("clear, concise")
        );
        assert_non_empty_unique_ids(config["speakerProfiles"].as_array().unwrap());
        assert_non_empty_unique_ids(config["speakerProfiles"][0]["samples"].as_array().unwrap());
        assert_eq!(
            config["speakerProfiles"][0]["samples"][0]["filePath"],
            json!("alice.wav")
        );
        assert_eq!(
            config["speakerProfiles"][0]["samples"][0]["durationSeconds"],
            json!(12.5)
        );
    }

    #[test]
    fn settings_round_trip_null_objects_and_arrays() {
        let dir = TestDir::new();

        for (index, value) in [json!(null), json!({"nested": true}), json!([1, "two"])]
            .into_iter()
            .enumerate()
        {
            let key = format!("setting-{index}");
            assert_eq!(
                get_app_setting_json(dir.context(), key.clone()).unwrap(),
                None
            );
            set_app_setting_json(dir.context(), key.clone(), value.to_string()).unwrap();
            let loaded = get_app_setting_json(dir.context(), key).unwrap().unwrap();
            assert_eq!(serde_json::from_str::<Value>(&loaded).unwrap(), value);
        }
    }

    #[tokio::test]
    async fn malformed_json_is_rejected_before_database_open() {
        let dir = TestDir::new();
        let file_path = dir.file_path();

        for error in [
            save_app_config_json(file_path.clone(), "{".into())
                .await
                .unwrap_err(),
            set_app_setting_json(file_path, "key".into(), "{".into()).unwrap_err(),
        ] {
            assert!(matches!(error, SonaCoreBindingError::InvalidInput { .. }));
        }
    }

    #[tokio::test]
    async fn invalid_known_app_config_fields_are_rejected_before_save() {
        let dir = TestDir::new();
        let invalid = json!({"appLanguage": 42});

        let error = save_app_config_json(dir.context(), invalid.to_string())
            .await
            .unwrap_err();

        assert!(matches!(error, SonaCoreBindingError::InvalidInput { .. }));
        assert_eq!(load_app_config_json(dir.context()).unwrap(), None);
    }

    #[tokio::test]
    async fn database_open_errors_use_config_repository_variant() {
        let dir = TestDir::new();
        let file_path = dir.file_path();

        for error in [
            load_app_config_json(file_path.clone()).unwrap_err(),
            save_app_config_json(file_path.clone(), full_config().to_string())
                .await
                .unwrap_err(),
            get_app_setting_json(file_path.clone(), "key".into()).unwrap_err(),
            set_app_setting_json(file_path, "key".into(), json!(true).to_string()).unwrap_err(),
        ] {
            assert!(matches!(
                error,
                SonaCoreBindingError::ConfigRepository { .. }
            ));
        }
    }

    /// Guards the exported UniFFI surface, not this module: the `crate::`
    /// functions are the binding boundary that must keep delegating here.
    #[tokio::test]
    async fn exported_binding_delegates_all_repository_operations() {
        let dir = TestDir::new();
        let context = dir.context();

        crate::save_app_config_json(context.clone(), full_config().to_string())
            .await
            .unwrap();
        assert!(
            crate::load_app_config_json(context.clone())
                .unwrap()
                .is_some()
        );
        crate::set_app_setting_json(
            context.clone(),
            "facade".into(),
            json!({"ok": true}).to_string(),
        )
        .unwrap();
        assert_eq!(
            crate::get_app_setting_json(context, "facade".into()).unwrap(),
            Some(json!({"ok": true}).to_string())
        );
    }

    #[tokio::test]
    async fn synced_config_operations_load_modify_and_save_via_app_config_bridge() {
        use sona_core::sync::{
            HybridLogicalClock, SyncEntityKey, SyncEntityKind, SyncOperation, SyncOperationKind,
            SyncPresetV1, SyncRemoteSegment, SyncRepositoryFactory, SyncScopeConfig, SyncVersion,
        };
        use sona_runtime_fs::SystemClock;

        let dir = TestDir::new();
        let context = crate::application_context::ContextSource::from(dir.context())
            .resolve()
            .unwrap();
        let scope = SyncScopeConfig::from_preset(SyncPresetV1::Full);
        let app_repo = context
            .sqlite()
            .sync_repository_factory(std::sync::Arc::new(SystemClock))
            .initialize_for_join_with_scope("vault-1", "device-1", &scope)
            .unwrap();
        let repo = app_repo.runtime_repository();

        let make_op = |seq: u64, entity_id: &str, value: Value| {
            let operation_id = format!("op-{seq}");
            SyncOperation {
                operation_id: operation_id.clone(),
                source_device_id: "remote-desktop".to_string(),
                source_sequence: seq,
                entity: SyncEntityKey {
                    kind: SyncEntityKind::Setting,
                    id: entity_id.to_string(),
                },
                kind: SyncOperationKind::SetField {
                    field: "value".to_string(),
                    value,
                },
                version: SyncVersion {
                    clock: HybridLogicalClock {
                        physical_ms: 1_000 + seq,
                        logical: 0,
                    },
                    device_id: "remote-desktop".to_string(),
                    operation_id,
                },
                causal_context: Default::default(),
            }
        };

        repo.apply_remote_segments_batch(
            &scope,
            &[SyncRemoteSegment {
                device_id: "remote-desktop".to_string(),
                sequence: 1,
                cipher_hash: "hash-1".to_string(),
                operations: vec![
                    make_op(
                        1,
                        "app-config::asr.providers",
                        json!({ "online": { "deepgram": { "model": "nova-3" } } }),
                    ),
                    make_op(
                        2,
                        "app-config::asr.selections",
                        json!({
                            "live": { "engine": "online", "mode": "streaming", "providerId": "deepgram" },
                            "caption": { "engine": "local", "mode": "streaming" },
                            "voiceTyping": { "engine": "local", "mode": "streaming" },
                            "batch": { "engine": "local", "mode": "batch" }
                        }),
                    ),
                    make_op(
                        3,
                        "app-config::mediaServers",
                        json!([{
                            "id": "srv-1",
                            "name": "Emby",
                            "serverType": "emby",
                            "serverUrl": "https://emby.example.com"
                        }]),
                    ),
                    make_op(
                        4,
                        "app-config::summaryTemplateId",
                        json!({ "Builtin": "general" }),
                    ),
                ],
            }],
        )
        .unwrap();

        let loaded_raw = load_app_config_json(dir.context())
            .unwrap()
            .expect("synced config should exist");
        let mut loaded: Value = serde_json::from_str(&loaded_raw).unwrap();
        assert_eq!(loaded["summaryTemplateId"], json!("general"));
        loaded
            .as_object_mut()
            .unwrap()
            .insert("dictionaryContent".to_string(), json!("Sona\n"));

        save_app_config_json(dir.context(), loaded.to_string())
            .await
            .expect("modified synced config should pass validate_app_config and save");
    }

    #[test]
    fn portable_config_save_load_and_patch_round_trip() {
        use sona_core::sync::{SyncPresetV1, SyncRepositoryFactory, SyncScopeConfig};
        use sona_runtime_fs::SystemClock;

        let dir = TestDir::new();
        let context = crate::application_context::ContextSource::from(dir.context())
            .resolve()
            .unwrap();
        let scope = SyncScopeConfig::from_preset(SyncPresetV1::Full);
        context
            .sqlite()
            .sync_repository_factory(std::sync::Arc::new(SystemClock))
            .initialize_for_join_with_scope("vault-1", "device-1", &scope)
            .unwrap();

        let initial: Value =
            serde_json::from_str(&load_portable_config_json(dir.context()).unwrap()).unwrap();
        assert_eq!(initial["textProcessing"]["summaryEnabled"], json!(true));

        let saved_raw = save_portable_config_json(
            dir.context(),
            json!({
                "asrProviders": {
                    "online": {
                        "deepgram": { "model": "nova-3", "apiKey": "secret-should-strip" }
                    }
                },
                "llmCatalog": {
                    "providers": {
                        "open_ai": { "apiHost": "https://api.openai.com/v1", "apiKey": "sk-strip" }
                    },
                    "customProviders": {},
                    "models": {},
                    "modelOrder": []
                },
                "textProcessing": {
                    "summaryEnabled": false,
                    "summaryTemplateId": "general",
                    "polishPresetId": "general",
                    "polishKeywords": "",
                    "polishContext": "Keep context"
                },
                "mediaServers": {
                    "servers": [],
                    "activeMediaServerId": "srv-1"
                },
                "dictionaryContent": "Sona\n"
            })
            .to_string(),
        )
        .unwrap();
        let saved: Value = serde_json::from_str(&saved_raw).unwrap();
        assert_eq!(saved["textProcessing"]["summaryEnabled"], json!(false));
        assert!(
            saved["asrProviders"]["online"]["deepgram"]
                .get("apiKey")
                .is_none()
        );
        assert!(
            saved["llmCatalog"]["providers"]["open_ai"]
                .get("apiKey")
                .is_none()
        );

        // PatchField Set / Unchanged / Clear semantics
        let patched_raw = patch_portable_config_json(
            dir.context(),
            json!({
                "textProcessing": {
                    "polishPresetId": "concise",
                    "polishContext": null
                },
                "mediaServers": {
                    "activeMediaServerId": null
                }
            })
            .to_string(),
        )
        .unwrap();
        let patched: Value = serde_json::from_str(&patched_raw).unwrap();
        assert_eq!(patched["textProcessing"]["summaryEnabled"], json!(false));
        assert_eq!(
            patched["textProcessing"]["polishPresetId"],
            json!("concise")
        );
        assert!(patched["textProcessing"].get("polishContext").is_none());
        assert!(patched["mediaServers"].get("activeMediaServerId").is_none());
        assert_eq!(patched["dictionaryContent"], json!("Sona\n"));

        // Verify sync_outbox recorded portable changes
        let context = crate::application_context::ContextSource::from(dir.context())
            .resolve()
            .unwrap();
        let outbox_count: i64 = context
            .sqlite()
            .database()
            .with_read_connection(|conn| {
                conn.query_row("SELECT COUNT(*) FROM sync_outbox", [], |row| row.get(0))
                    .map_err(Into::into)
            })
            .unwrap();
        assert!(outbox_count > 0);
    }

    #[test]
    fn device_config_save_load_and_patch_round_trip() {
        use sona_core::sync::{SyncPresetV1, SyncRepositoryFactory, SyncScopeConfig};
        use sona_runtime_fs::SystemClock;

        let dir = TestDir::new();
        let context = crate::application_context::ContextSource::from(dir.context())
            .resolve()
            .unwrap();
        let scope = SyncScopeConfig::from_preset(SyncPresetV1::Full);
        context
            .sqlite()
            .sync_repository_factory(std::sync::Arc::new(SystemClock))
            .initialize_for_join_with_scope("vault-1", "device-1", &scope)
            .unwrap();

        let initial: Value =
            serde_json::from_str(&load_device_config_json(dir.context()).unwrap()).unwrap();
        assert_eq!(initial["android"]["palettePreset"], json!("terracotta"));
        assert_eq!(
            initial["android"]["readingPreferences"]["displayMode"],
            json!("bilingual")
        );

        let saved_raw = save_device_config_json(
            dir.context(),
            json!({
                "general": {
                    "appLanguage": "zh",
                    "theme": "dark",
                    "autoCheckUpdates": false,
                    "logLevel": "debug"
                },
                "network": {
                    "githubMirror": "custom",
                    "githubCustomMirrorUrl": "https://mirror.example/",
                    "meteredDownloadPolicy": "block"
                },
                "transcription": {
                    "translationLanguage": "ja",
                    "llmRequestTimeoutSeconds": 90.0
                },
                "android": {
                    "pureBlackDarkEnabled": true,
                    "colorSource": "system_dynamic",
                    "datastoreMigrationVersion": 1
                }
            })
            .to_string(),
        )
        .unwrap();
        let saved: Value = serde_json::from_str(&saved_raw).unwrap();
        assert_eq!(saved["general"]["theme"], json!("dark"));
        assert_eq!(saved["android"]["pureBlackDarkEnabled"], json!(true));
        assert_eq!(saved["android"]["datastoreMigrationVersion"], json!(1));

        let patched_raw = patch_device_config_json(
            dir.context(),
            json!({
                "general": { "theme": "auto" },
                "engineSelections": {
                    "llmActiveProvider": "deep_seek"
                }
            })
            .to_string(),
        )
        .unwrap();
        let patched: Value = serde_json::from_str(&patched_raw).unwrap();
        assert_eq!(patched["general"]["theme"], json!("auto"));
        assert_eq!(patched["general"]["appLanguage"], json!("zh"));
        assert_eq!(
            patched["engineSelections"]["llmActiveProvider"],
            json!("deep_seek")
        );
        assert_eq!(patched["android"]["pureBlackDarkEnabled"], json!(true));

        // Device config updates must NEVER enqueue sync_outbox entries
        let context = crate::application_context::ContextSource::from(dir.context())
            .resolve()
            .unwrap();
        let outbox_count: i64 = context
            .sqlite()
            .database()
            .with_read_connection(|conn| {
                conn.query_row("SELECT COUNT(*) FROM sync_outbox", [], |row| row.get(0))
                    .map_err(Into::into)
            })
            .unwrap();
        assert_eq!(outbox_count, 0);
    }

    #[test]
    fn layered_config_invalid_json_is_rejected_before_db_open() {
        let dir = TestDir::new();
        let file_path = dir.file_path();

        for error in [
            save_portable_config_json(file_path.clone(), "{".into()).unwrap_err(),
            patch_portable_config_json(file_path.clone(), "{".into()).unwrap_err(),
            save_device_config_json(file_path.clone(), "{".into()).unwrap_err(),
            patch_device_config_json(file_path, "{".into()).unwrap_err(),
        ] {
            assert!(matches!(error, SonaCoreBindingError::InvalidInput { .. }));
        }
    }

    #[test]
    fn exported_binding_delegates_layered_config_operations() {
        let dir = TestDir::new();
        let context = dir.context();

        let patched_portable = crate::patch_portable_config_json(
            context.clone(),
            json!({ "textProcessing": { "summaryEnabled": false } }).to_string(),
        )
        .unwrap();
        let portable_val: Value = serde_json::from_str(&patched_portable).unwrap();
        assert_eq!(
            portable_val["textProcessing"]["summaryEnabled"],
            json!(false)
        );

        let loaded_portable: Value =
            serde_json::from_str(&crate::load_portable_config_json(context.clone()).unwrap())
                .unwrap();
        assert_eq!(
            loaded_portable["textProcessing"]["summaryEnabled"],
            json!(false)
        );

        let patched_device = crate::patch_device_config_json(
            context.clone(),
            json!({ "general": { "theme": "light" } }).to_string(),
        )
        .unwrap();
        let device_val: Value = serde_json::from_str(&patched_device).unwrap();
        assert_eq!(device_val["general"]["theme"], json!("light"));

        let loaded_device: Value =
            serde_json::from_str(&crate::load_device_config_json(context).unwrap()).unwrap();
        assert_eq!(loaded_device["general"]["theme"], json!("light"));
    }

    #[derive(Default)]
    struct FakeBridge {
        records: std::sync::Mutex<
            std::collections::BTreeMap<String, sona_core::sync::LocalCredentialRecord>,
        >,
    }

    impl FakeBridge {
        fn entity_ids(&self) -> Vec<String> {
            self.records.lock().unwrap().keys().cloned().collect()
        }
    }

    #[async_trait::async_trait]
    impl crate::app_credential_bridge::FfiAppCredentialBridge for FakeBridge {
        async fn list_local_credentials_json(&self) -> crate::SonaCoreBindingResult<String> {
            let records: Vec<_> = self.records.lock().unwrap().values().cloned().collect();
            Ok(serde_json::to_string(&records).unwrap())
        }

        async fn upsert_local_credential_json(
            &self,
            record_json: String,
        ) -> crate::SonaCoreBindingResult<bool> {
            let record: sona_core::sync::LocalCredentialRecord =
                serde_json::from_str(&record_json).unwrap();
            self.records
                .lock()
                .unwrap()
                .insert(record.entity_id.clone(), record);
            Ok(true)
        }

        async fn delete_local_credential(
            &self,
            entity_id: String,
        ) -> crate::SonaCoreBindingResult<()> {
            self.records.lock().unwrap().remove(&entity_id);
            Ok(())
        }
    }

    #[tokio::test]
    async fn save_upserts_incoming_credentials_and_strips_stored_config() {
        let dir = TestDir::new();
        let bridge = std::sync::Arc::new(FakeBridge::default());
        crate::register_app_credential_bridge_for_app_data_dir(dir.context(), bridge.clone())
            .unwrap();

        let config = json!({
            "llmSettings": { "providers": { "openai": { "apiKey": "sk-openai" } } },
            "networkProxy": { "password": "p" }
        });
        save_app_config_json(dir.context(), config.to_string())
            .await
            .unwrap();

        assert_eq!(
            bridge.entity_ids(),
            vec!["llm_provider::openai".to_string()]
        );

        let stored: Value =
            serde_json::from_str(&load_app_config_json(dir.context()).unwrap().unwrap()).unwrap();
        assert!(
            stored["llmSettings"]["providers"]["openai"]
                .get("apiKey")
                .is_none()
        );
        assert_eq!(stored["networkProxy"]["password"], json!("p"));
    }

    #[tokio::test]
    async fn save_prunes_credentials_dropped_from_a_still_present_section() {
        let dir = TestDir::new();
        let bridge = std::sync::Arc::new(FakeBridge::default());
        crate::register_app_credential_bridge_for_app_data_dir(dir.context(), bridge.clone())
            .unwrap();

        save_app_config_json(
            dir.context(),
            json!({ "llmSettings": { "providers": { "openai": { "apiKey": "sk-openai" } } } })
                .to_string(),
        )
        .await
        .unwrap();
        assert_eq!(
            bridge.entity_ids(),
            vec!["llm_provider::openai".to_string()]
        );

        save_app_config_json(
            dir.context(),
            json!({ "llmSettings": { "providers": { "anthropic": {} } } }).to_string(),
        )
        .await
        .unwrap();
        assert!(bridge.entity_ids().is_empty());
    }

    #[tokio::test]
    async fn save_with_secrets_without_a_registered_bridge_is_rejected() {
        let dir = TestDir::new();

        let error = save_app_config_json(
            dir.context(),
            json!({ "llmSettings": { "providers": { "openai": { "apiKey": "sk-openai" } } } })
                .to_string(),
        )
        .await
        .unwrap_err();

        assert!(matches!(error, SonaCoreBindingError::InvalidInput { .. }));
    }

    #[tokio::test]
    async fn diff_based_pruning_preserves_untouched_sections_and_upsert_false_fails() {
        use std::sync::atomic::{AtomicBool, Ordering};

        struct ControlledBridge {
            inner: FakeBridge,
            fail_upsert: AtomicBool,
        }

        #[async_trait::async_trait]
        impl crate::app_credential_bridge::FfiAppCredentialBridge for ControlledBridge {
            async fn list_local_credentials_json(&self) -> crate::SonaCoreBindingResult<String> {
                self.inner.list_local_credentials_json().await
            }

            async fn upsert_local_credential_json(
                &self,
                record_json: String,
            ) -> crate::SonaCoreBindingResult<bool> {
                if self.fail_upsert.load(Ordering::SeqCst) {
                    return Ok(false);
                }
                self.inner.upsert_local_credential_json(record_json).await
            }

            async fn delete_local_credential(
                &self,
                entity_id: String,
            ) -> crate::SonaCoreBindingResult<()> {
                self.inner.delete_local_credential(entity_id).await
            }
        }

        let dir = TestDir::new();
        let bridge = std::sync::Arc::new(ControlledBridge {
            inner: FakeBridge::default(),
            fail_upsert: AtomicBool::new(false),
        });
        crate::register_app_credential_bridge_for_app_data_dir(dir.context(), bridge.clone())
            .unwrap();

        save_app_config_json(
            dir.context(),
            json!({
                "llmSettings": {
                    "providers": {
                        "openai": { "apiKey": "sk-openai" },
                        "anthropic": { "apiKey": "sk-anth" }
                    }
                },
                "asr": {
                    "providers": {
                        "online": { "deepgram": { "apiKey": "dg-key" } }
                    }
                }
            })
            .to_string(),
        )
        .await
        .unwrap();

        // Save omitting `asr` section and explicitly clearing `anthropic`, removing `openai`
        // from `providers`: untouched `asr_online::deepgram` survives while removed/cleared LLM keys prune.
        save_app_config_json(
            dir.context(),
            json!({
                "llmSettings": {
                    "providers": {
                        "anthropic": { "apiKey": "" },
                        "google": {}
                    }
                }
            })
            .to_string(),
        )
        .await
        .unwrap();
        assert_eq!(
            bridge.inner.entity_ids(),
            vec!["asr_online::deepgram".to_string()]
        );

        // When upsert returns Ok(false), save_app_config_json fails closed.
        bridge.fail_upsert.store(true, Ordering::SeqCst);
        let err = save_app_config_json(
            dir.context(),
            json!({
                "llmSettings": { "providers": { "openai": { "apiKey": "sk-reject" } } }
            })
            .to_string(),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(
                err,
                SonaCoreBindingError::InvalidInput { .. }
                    | SonaCoreBindingError::ConfigRepository { .. }
            ),
            "unexpected error: {err:?}"
        );
    }
}
