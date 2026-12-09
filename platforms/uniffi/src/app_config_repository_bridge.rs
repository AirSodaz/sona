use crate::application_context::ContextSource;
use crate::json_bridge::parse_core_json;
use crate::{SonaCoreBindingError, SonaCoreBindingResult};
use serde_json::Value;
use sona_core::config::{ConfigError, validate_app_config};
use sona_runtime_fs::SystemClock;
use sona_sqlite::SqliteAppConfigAdapter;

pub(crate) fn load_app_config_json(
    context: impl Into<ContextSource>,
) -> SonaCoreBindingResult<Option<String>> {
    with_app_config_adapter(context, |adapter| adapter.load_config())?
        .map(|config| serde_json::to_string(&config).map_err(config_repository_error))
        .transpose()
}

pub(crate) fn save_app_config_json(
    context: impl Into<ContextSource>,
    config_json: String,
) -> SonaCoreBindingResult<()> {
    let config: Value = parse_core_json(&config_json, "app config")?;
    validate_app_config(&config).map_err(|error| SonaCoreBindingError::InvalidInput {
        reason: format!("Invalid app config: {error}"),
    })?;
    with_app_config_adapter(context, |adapter| adapter.save_config(&config))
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
        get_app_setting_json, load_app_config_json, save_app_config_json, set_app_setting_json,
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

    #[test]
    fn save_and_load_round_trip_complete_config_and_repair_ids() {
        let dir = TestDir::new();

        save_app_config_json(dir.context(), full_config().to_string()).unwrap();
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

    #[test]
    fn malformed_json_is_rejected_before_database_open() {
        let dir = TestDir::new();
        let file_path = dir.file_path();

        for error in [
            save_app_config_json(file_path.clone(), "{".into()).unwrap_err(),
            set_app_setting_json(file_path, "key".into(), "{".into()).unwrap_err(),
        ] {
            assert!(matches!(error, SonaCoreBindingError::InvalidInput { .. }));
        }
    }

    #[test]
    fn invalid_known_app_config_fields_are_rejected_before_save() {
        let dir = TestDir::new();
        let invalid = json!({"appLanguage": 42});

        let error = save_app_config_json(dir.context(), invalid.to_string()).unwrap_err();

        assert!(matches!(error, SonaCoreBindingError::InvalidInput { .. }));
        assert_eq!(load_app_config_json(dir.context()).unwrap(), None);
    }

    #[test]
    fn database_open_errors_use_config_repository_variant() {
        let dir = TestDir::new();
        let file_path = dir.file_path();

        for error in [
            load_app_config_json(file_path.clone()).unwrap_err(),
            save_app_config_json(file_path.clone(), full_config().to_string()).unwrap_err(),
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
    #[test]
    fn exported_binding_delegates_all_repository_operations() {
        let dir = TestDir::new();
        let context = dir.context();

        crate::save_app_config_json(context.clone(), full_config().to_string()).unwrap();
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

    #[test]
    fn synced_config_operations_load_modify_and_save_via_app_config_bridge() {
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
            .expect("modified synced config should pass validate_app_config and save");
    }
}
