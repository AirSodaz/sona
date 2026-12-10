use crate::platform::paths::{PathKind, PathPort, TauriPathProvider};
use crate::services::DesktopServices;
use sona_core::config::ConfigError;
use sona_core::config::credentials::upsert_config_credential;
use sona_core::runtime::serve::{
    ServeStartupSettings, online_asr_config_from_app_config, serve_startup_settings_from_app_config,
};
use sona_core::sync::CredentialCategory;
use sona_runtime_fs::SystemClock;
use sona_sqlite::{Database, DatabaseError, SqliteAppConfigAdapter, SqliteUnifiedConfigAdapter};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use tauri::Manager;

fn database_for_app_local_data_dir_or_open(
    app_local_data_dir: &Path,
    global_database: Option<Arc<Database>>,
    open_database: impl FnOnce(&Path) -> Result<Database, DatabaseError>,
) -> Result<Arc<Database>, DatabaseError> {
    if let Some(database) = global_database
        && database.is_for_app_local_data_dir(app_local_data_dir)
    {
        return Ok(database);
    }
    open_database(app_local_data_dir).map(Arc::new)
}

fn with_config_adapter<T>(
    app_local_data_dir: &Path,
    database: Option<Arc<Database>>,
    load: impl FnOnce(&SqliteAppConfigAdapter) -> Result<T, ConfigError>,
) -> Result<T, String> {
    let database =
        database_for_app_local_data_dir_or_open(app_local_data_dir, database, Database::open)
            .map_err(|error| error.to_string())?;
    let adapter = SqliteAppConfigAdapter::new(database, Arc::new(SystemClock));
    load(&adapter).map_err(|error| error.to_string())
}

fn load_sqlite_app_config_payload(
    provider: &dyn PathPort,
    database: Option<Arc<Database>>,
) -> Option<serde_json::Value> {
    let app_local_data_dir = provider.resolve_path(PathKind::AppLocalData).ok()?;
    with_config_adapter(&app_local_data_dir, database, |adapter| {
        adapter.load_app_config_payload()
    })
    .map_err(|error| {
        log::warn!("[API Server] Failed to load SQLite app config: {error}");
        error
    })
    .ok()
    .flatten()
}

fn load_sqlite_serve_startup_settings(
    provider: &dyn PathPort,
    database: Option<Arc<Database>>,
) -> Option<ServeStartupSettings> {
    let app_local_data_dir = provider.resolve_path(PathKind::AppLocalData).ok()?;
    let database =
        database_for_app_local_data_dir_or_open(&app_local_data_dir, database, Database::open)
            .map_err(|error| {
                log::warn!("[API Server] Failed to open SQLite for startup settings: {error}");
                error
            })
            .ok()?;
    let adapter = SqliteUnifiedConfigAdapter::new(database, Arc::new(SystemClock));
    adapter
        .load_serve_startup_settings()
        .map_err(|error| {
            log::warn!("[API Server] Failed to load SQLite startup settings: {error}");
            error
        })
        .ok()
        .flatten()
}

fn load_app_config_for_server(provider: &dyn PathPort) -> Option<serde_json::Value> {
    load_app_config_for_server_with_database(provider, None)
}

fn load_app_config_for_server_with_database(
    provider: &dyn PathPort,
    database: Option<Arc<Database>>,
) -> Option<serde_json::Value> {
    load_sqlite_app_config_payload(provider, database)
}

pub fn load_online_asr_config(provider: &dyn PathPort) -> HashMap<String, serde_json::Value> {
    load_app_config_for_server(provider)
        .map(|config| online_asr_config_from_app_config(&config))
        .unwrap_or_default()
}

pub fn load_online_asr_config_for_app<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> HashMap<String, serde_json::Value> {
    let provider = TauriPathProvider::from_app(app);
    let mut config = load_app_config_for_server_with_database(
        &provider,
        crate::platform::database::try_sqlite_database(app).ok(),
    );
    if let (Some(cfg), Some(services)) = (config.as_mut(), app.try_state::<DesktopServices>())
        && let Ok((records, failures)) = services.credentials.list_records_with_failures_sync()
    {
        for entity_id in &failures {
            log::error!(
                "[ApiServerConfig] Skipping undecryptable credential row '{entity_id}' while loading online ASR config"
            );
        }
        for record in &records {
            if matches!(
                record.payload.category,
                CredentialCategory::AsrOnline
                    | CredentialCategory::AsrBatch
                    | CredentialCategory::AsrStreaming
            ) {
                upsert_config_credential(cfg, record);
            }
        }
    }
    config
        .map(|cfg| online_asr_config_from_app_config(&cfg))
        .unwrap_or_default()
}

pub fn load_api_server_startup_settings(provider: &dyn PathPort) -> ServeStartupSettings {
    if let Some(settings) = load_sqlite_serve_startup_settings(provider, None) {
        return settings;
    }
    load_app_config_for_server(provider)
        .map(|config| serve_startup_settings_from_app_config(&config))
        .unwrap_or_default()
}

pub fn load_api_server_startup_settings_for_app<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<ServeStartupSettings, String> {
    let provider = TauriPathProvider::from_app(app);
    let database = crate::platform::database::try_sqlite_database(app).ok();
    let settings = if let Some(s) = load_sqlite_serve_startup_settings(&provider, database.clone())
    {
        s
    } else {
        load_app_config_for_server_with_database(&provider, database)
            .map(|config| serve_startup_settings_from_app_config(&config))
            .unwrap_or_default()
    };
    if let Some(services) = app.try_state::<DesktopServices>() {
        let lookup = services
            .credentials
            .get_fields_sync(CredentialCategory::HttpApiServer, "default")
            .map_err(|err| err.to_string());
        return apply_http_api_server_credential_lookup(settings, lookup);
    }
    if settings.enabled {
        return Err(
            "Refusing to start HTTP API server without authentication: DesktopServices is unavailable."
                .to_string(),
        );
    }
    Ok(settings)
}

pub(crate) fn apply_http_api_server_credential_lookup(
    mut settings: ServeStartupSettings,
    lookup: Result<Option<std::collections::BTreeMap<String, String>>, String>,
) -> Result<ServeStartupSettings, String> {
    if !settings.enabled {
        return Ok(settings);
    }
    match lookup {
        Ok(Some(fields)) => {
            if let Some(api_key) = fields.get("apiKey").or_else(|| fields.get("api_key"))
                && !api_key.trim().is_empty()
            {
                settings.config.api_key = Some(api_key.clone());
                Ok(settings)
            } else {
                Err(
                    "Refusing to start HTTP API server without authentication: http_api_server::default credential is empty."
                        .to_string(),
                )
            }
        }
        Ok(None) => Err(
            "Refusing to start HTTP API server without authentication: no http_api_server::default credential."
                .to_string(),
        ),
        Err(err) => {
            if settings
                .config
                .api_key
                .as_deref()
                .is_none_or(|k| k.trim().is_empty())
            {
                Err(format!(
                    "Refusing to start HTTP API server without authentication after credential store error: {err}"
                ))
            } else {
                Ok(settings)
            }
        }
    }
}

pub(crate) fn ensure_start_api_key(api_key: &str) -> Result<(), String> {
    if api_key.trim().is_empty() {
        Err(
            "Refusing to start HTTP API server without authentication: no API key configured."
                .to_string(),
        )
    } else {
        Ok(())
    }
}

pub fn load_ffmpeg_path(provider: &dyn PathPort) -> Option<String> {
    load_app_config_for_server(provider).and_then(|config| {
        let custom_path = config
            .get("ffmpegPath")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let enabled = config
            .get("ffmpegEnabled")
            .and_then(|v| v.as_bool())
            .unwrap_or_else(|| custom_path.is_some());
        if !enabled {
            return None;
        }
        if custom_path.is_some() {
            return custom_path;
        }
        sona_core::ports::asr::find_available_ffmpeg(None).map(|p| p.to_string_lossy().into_owned())
    })
}

pub fn load_ffmpeg_path_for_app<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Option<String> {
    let provider = TauriPathProvider::from_app(app);
    let database = crate::platform::database::try_sqlite_database(app).ok();
    load_app_config_for_server_with_database(&provider, database).and_then(|config| {
        let custom_path = config
            .get("ffmpegPath")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let enabled = config
            .get("ffmpegEnabled")
            .and_then(|v| v.as_bool())
            .unwrap_or_else(|| custom_path.is_some());
        if !enabled {
            return None;
        }
        if custom_path.is_some() {
            return custom_path;
        }
        sona_core::ports::asr::find_available_ffmpeg(None).map(|p| p.to_string_lossy().into_owned())
    })
}

pub fn load_feature_llm_config_for_app<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    feature: &str,
) -> Option<sona_core::llm::requests::LlmConfig> {
    let provider = TauriPathProvider::from_app(app);
    let database = crate::platform::database::try_sqlite_database(app).ok();
    let mut config = load_app_config_for_server_with_database(&provider, database)?;
    if let Some(services) = app.try_state::<DesktopServices>()
        && let Ok((records, failures)) = services.credentials.list_records_with_failures_sync()
    {
        for entity_id in &failures {
            log::error!(
                "[ApiServerConfig] Skipping undecryptable credential row '{entity_id}' while loading feature LLM config"
            );
        }
        for record in &records {
            if matches!(
                record.payload.category,
                CredentialCategory::LlmProvider | CredentialCategory::LlmModel
            ) {
                upsert_config_credential(&mut config, record);
            }
        }
    }
    resolve_feature_llm_config_from_app_config(&config, feature)
}

pub fn resolve_feature_llm_config_from_app_config(
    config: &serde_json::Value,
    feature: &str,
) -> Option<sona_core::llm::requests::LlmConfig> {
    // 1. Try modern llmSettings
    if let Some(llm_settings) = config.get("llmSettings") {
        let feature_key = match feature {
            "polish" => "polishModelId",
            "translation" | "translate" => "translationModelId",
            "summary" => "summaryModelId",
            _ => "polishModelId",
        };
        let model_id = llm_settings
            .get("selections")
            .and_then(|s| s.get(feature_key))
            .and_then(|v| v.as_str())
            .or_else(|| {
                llm_settings
                    .get("modelOrder")
                    .and_then(|arr| arr.as_array())
                    .and_then(|arr| arr.first())
                    .and_then(|v| v.as_str())
            });

        if let Some(m_id) = model_id
            && let Some(model_entry) = llm_settings.get("models").and_then(|m| m.get(m_id))
            && let Some(provider_str) = model_entry.get("provider").and_then(|p| p.as_str())
            && let Some(model_str) = model_entry.get("model").and_then(|m| m.as_str())
        {
            let provider_settings = llm_settings
                .get("providers")
                .and_then(|p| p.get(provider_str));
            let api_host = provider_settings
                .and_then(|s| s.get("apiHost"))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let model_api_key = model_entry
                .get("apiKey")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|v| !v.is_empty());
            let provider_api_key = provider_settings
                .and_then(|s| s.get("apiKey"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|v| !v.is_empty());
            let api_key = model_api_key.or(provider_api_key).unwrap_or_default();

            let app_id = provider_settings
                .and_then(|s| s.get("appId"))
                .and_then(|v| v.as_str())
                .map(String::from);
            let api_region = provider_settings
                .and_then(|s| s.get("apiRegion"))
                .and_then(|v| v.as_str())
                .map(String::from);

            let provider: Result<sona_core::domain::LlmProvider, _> =
                serde_json::from_value(serde_json::Value::String(provider_str.to_string()));
            if let Ok(prov) = provider {
                let strategy = sona_core::llm::tasks::LlmProviderStrategy::from_provider(&prov);
                let base_url = if api_host.trim().is_empty()
                    && let sona_core::domain::LlmProvider::Builtin(builtin) = &prov
                {
                    builtin.default_api_host().to_string()
                } else {
                    api_host.to_string()
                };
                return Some(sona_core::llm::requests::LlmConfig {
                    strategy,
                    provider: prov,
                    base_url,
                    api_key: api_key.to_string(),
                    model: model_str.to_string(),
                    api_path: None,
                    api_version: None,
                    app_id,
                    api_region,
                    temperature: None,
                    reasoning_enabled: None,
                    reasoning_level: None,
                    timeout_seconds: config
                        .get("llmRequestTimeoutSeconds")
                        .and_then(|v| v.as_u64()),
                });
            }
        }
    }

    // 2. Try legacy llm config
    if let Some(llm) = config.get("llm")
        && let Ok(llm_config) =
            serde_json::from_value::<sona_core::llm::requests::LlmConfig>(llm.clone())
    {
        return Some(llm_config);
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::paths::{MockPathProvider, PathKind};
    use sona_sqlite::{Database, SqliteAppConfigAdapter};
    use std::cell::Cell;
    use std::collections::HashMap as StdHashMap;
    use std::path::Path as StdPath;
    use std::sync::Arc;

    fn save_config(db: Arc<Database>, config: &serde_json::Value) {
        SqliteAppConfigAdapter::new(db, Arc::new(SystemClock))
            .save_config(config)
            .unwrap();
    }

    fn provider_for_config_test(
        app_data_dir: &StdPath,
        app_local_data_dir: &StdPath,
    ) -> MockPathProvider {
        let mut entries = StdHashMap::new();
        entries.insert(PathKind::AppData, Ok(app_data_dir.to_path_buf()));
        entries.insert(PathKind::AppLocalData, Ok(app_local_data_dir.to_path_buf()));
        MockPathProvider::from_map(entries)
    }

    #[test]
    fn app_local_data_database_selector_reuses_matching_global_database() {
        let app_local_data = tempfile::tempdir().unwrap();
        let global = Arc::new(Database::open(app_local_data.path()).unwrap());
        let opened = Cell::new(false);

        let selected = database_for_app_local_data_dir_or_open(
            app_local_data.path(),
            Some(Arc::clone(&global)),
            |path| {
                opened.set(true);
                Database::open(path)
            },
        )
        .unwrap();

        assert!(Arc::ptr_eq(&selected, &global));
        assert!(!opened.get());
    }

    #[test]
    fn app_local_data_database_selector_opens_requested_path_when_global_mismatches() {
        let global_dir = tempfile::tempdir().unwrap();
        let requested_dir = tempfile::tempdir().unwrap();
        let global = Arc::new(Database::open(global_dir.path()).unwrap());
        let opened = Cell::new(false);

        let selected =
            database_for_app_local_data_dir_or_open(requested_dir.path(), Some(global), |path| {
                assert_eq!(path, requested_dir.path());
                opened.set(true);
                Database::open(path)
            })
            .unwrap();

        assert!(opened.get());
        assert!(selected.is_for_app_local_data_dir(requested_dir.path()));
    }

    #[test]
    fn load_online_asr_config_reads_sqlite_app_config() {
        let app_data = tempfile::tempdir().unwrap();
        let app_local_data = tempfile::tempdir().unwrap();
        let provider = provider_for_config_test(app_data.path(), app_local_data.path());
        let db = Database::open(app_local_data.path()).unwrap();
        save_config(
            Arc::new(db),
            &serde_json::json!({
                "asr": {
                    "providers": {
                        "online": {
                            "volcengine": {
                                "apiKey": "sqlite-key"
                            }
                        }
                    }
                }
            }),
        );
        let config = load_online_asr_config(&provider);

        assert_eq!(
            config
                .get("volcengine")
                .and_then(|value| value.get("apiKey"))
                .and_then(serde_json::Value::as_str),
            Some("sqlite-key")
        );
    }

    #[test]
    fn load_online_asr_config_unwraps_sqlite_object_wrappers() {
        let app_data = tempfile::tempdir().unwrap();
        let app_local_data = tempfile::tempdir().unwrap();
        let provider = provider_for_config_test(app_data.path(), app_local_data.path());
        let db = Database::open(app_local_data.path()).unwrap();
        save_config(
            Arc::new(db),
            &serde_json::json!({
                "sona-config": {
                    "asr": {
                        "providers": {
                            "online": {
                                "volcengine": {
                                    "apiKey": "wrapped-sqlite-key"
                                }
                            }
                        }
                    }
                }
            }),
        );

        let config = load_online_asr_config(&provider);

        assert_eq!(
            config
                .get("volcengine")
                .and_then(|value| value.get("apiKey"))
                .and_then(serde_json::Value::as_str),
            Some("wrapped-sqlite-key")
        );
    }

    #[test]
    fn load_online_asr_config_ignores_non_object_wrappers() {
        let app_data = tempfile::tempdir().unwrap();
        let app_local_data = tempfile::tempdir().unwrap();
        let provider = provider_for_config_test(app_data.path(), app_local_data.path());
        let db = Database::open(app_local_data.path()).unwrap();
        save_config(
            Arc::new(db),
            &serde_json::json!({
                "config": null,
                "asr": {
                    "providers": {
                        "online": {
                            "volcengine": {
                                "apiKey": "top-level-key"
                            }
                        }
                    }
                }
            }),
        );

        let config = load_online_asr_config(&provider);

        assert_eq!(
            config
                .get("volcengine")
                .and_then(|value| value.get("apiKey"))
                .and_then(serde_json::Value::as_str),
            Some("top-level-key")
        );
    }

    #[test]
    fn load_api_server_startup_settings_reads_sqlite_app_config() {
        let app_data = tempfile::tempdir().unwrap();
        let app_local_data = tempfile::tempdir().unwrap();
        let provider = provider_for_config_test(app_data.path(), app_local_data.path());
        let db = Database::open(app_local_data.path()).unwrap();
        save_config(
            Arc::new(db),
            &serde_json::json!({
                "httpServerEnabled": true,
                "httpServerHost": "0.0.0.0",
                "httpServerPort": 15555,
                "httpServerApiKey": "sqlite-secret",
                "httpServerMaxConcurrent": 3,
                "httpServerMaxQueueSize": 12,
                "httpServerMaxUploadSizeMB": 99,
                "httpServerJobTtlMinutes": 7,
                "httpServerMaxStreaming": 4,
                "httpServerIpWhitelist": "127.0.0.1/32",
                "gpuAcceleration": "cpu"
            }),
        );

        let settings = load_api_server_startup_settings(&provider);

        assert!(settings.enabled);
        assert_eq!(settings.config.host.as_deref(), Some("0.0.0.0"));
        assert_eq!(settings.config.port, Some(15555));
        assert!(settings.config.api_key.as_deref().is_none_or(str::is_empty));
        assert_eq!(settings.config.max_concurrent, Some(3));
        assert_eq!(settings.config.max_queue_size, Some(12));
        assert_eq!(settings.config.max_upload_size_mb, Some(99));
        assert_eq!(settings.config.job_ttl_minutes, Some(7));
        assert_eq!(settings.config.max_streaming, Some(4));
        assert_eq!(
            settings.config.ip_whitelist.as_deref(),
            Some("127.0.0.1/32")
        );
        assert_eq!(settings.config.gpu_acceleration.as_deref(), Some("cpu"));
    }

    #[test]
    fn load_api_server_startup_settings_reads_sqlite_projection_columns() {
        let app_data = tempfile::tempdir().unwrap();
        let app_local_data = tempfile::tempdir().unwrap();
        let provider = provider_for_config_test(app_data.path(), app_local_data.path());
        let db = Database::open(app_local_data.path()).unwrap();
        db.with_write_connection(|conn| {
            conn.execute(
                "INSERT INTO app_config (
                    id, config, config_version, updated_at, http_server_enabled, http_server_host,
                    http_server_port, http_server_api_key, http_server_max_concurrent,
                    http_server_max_queue_size, http_server_max_upload_size_mb,
                    http_server_job_ttl_minutes, http_server_max_streaming,
                    http_server_ip_whitelist, gpu_acceleration
                )
                VALUES (1, '{}', 7, 0, 1, '0.0.0.0', 16666, 'column-secret', 5, 44, 256, 9, 7, '10.0.0.0/8', 'cuda')",
                [],
            )?;
            Ok(())
        })
        .unwrap();

        let settings = load_api_server_startup_settings(&provider);

        assert!(settings.enabled);
        assert_eq!(settings.config.host.as_deref(), Some("0.0.0.0"));
        assert_eq!(settings.config.port, Some(16666));
        assert!(settings.config.api_key.as_deref().is_none_or(str::is_empty));
        assert_eq!(settings.config.max_concurrent, Some(5));
        assert_eq!(settings.config.max_queue_size, Some(44));
        assert_eq!(settings.config.max_upload_size_mb, Some(256));
        assert_eq!(settings.config.job_ttl_minutes, Some(9));
        assert_eq!(settings.config.max_streaming, Some(7));
        assert_eq!(settings.config.ip_whitelist.as_deref(), Some("10.0.0.0/8"));
        assert_eq!(settings.config.gpu_acceleration.as_deref(), Some("cuda"));
    }

    #[test]
    fn load_ffmpeg_path_falls_back_to_custom_path_when_ffmpeg_enabled_omitted() {
        let app_data = tempfile::tempdir().unwrap();
        let app_local_data = tempfile::tempdir().unwrap();
        let provider = provider_for_config_test(app_data.path(), app_local_data.path());
        let db = Database::open(app_local_data.path()).unwrap();
        save_config(
            Arc::new(db),
            &serde_json::json!({
                "ffmpegPath": "C:/custom/ffmpeg.exe"
            }),
        );

        let ffmpeg_path = load_ffmpeg_path(&provider);
        assert_eq!(ffmpeg_path.as_deref(), Some("C:/custom/ffmpeg.exe"));
    }

    #[test]
    fn load_ffmpeg_path_returns_none_when_explicitly_disabled() {
        let app_data = tempfile::tempdir().unwrap();
        let app_local_data = tempfile::tempdir().unwrap();
        let provider = provider_for_config_test(app_data.path(), app_local_data.path());
        let db = Database::open(app_local_data.path()).unwrap();
        save_config(
            Arc::new(db),
            &serde_json::json!({
                "ffmpegEnabled": false,
                "ffmpegPath": "C:/custom/ffmpeg.exe"
            }),
        );

        let ffmpeg_path = load_ffmpeg_path(&provider);
        assert_eq!(ffmpeg_path, None);
    }

    #[test]
    fn resolve_feature_llm_config_falls_back_to_default_host_and_preserves_translation_fields() {
        let config = serde_json::json!({
            "llmSettings": {
                "providers": {
                    "baidu_translate": {
                        "apiHost": "",
                        "apiKey": "baidu-secret",
                        "appId": "baidu-app"
                    },
                    "microsoft_translator": {
                        "apiKey": "ms-key",
                        "apiRegion": "eastasia"
                    }
                },
                "models": {
                    "tr-baidu": {
                        "id": "tr-baidu",
                        "provider": "baidu_translate",
                        "model": "default"
                    },
                    "tr-ms": {
                        "id": "tr-ms",
                        "provider": "microsoft_translator",
                        "model": "default"
                    }
                },
                "selections": {
                    "translationModelId": "tr-baidu"
                }
            }
        });

        let baidu = resolve_feature_llm_config_from_app_config(&config, "translation").unwrap();
        assert_eq!(
            baidu.base_url,
            "https://fanyi-api.baidu.com/api/trans/vip/translate"
        );
        assert_eq!(baidu.app_id.as_deref(), Some("baidu-app"));
        assert_eq!(baidu.api_key, "baidu-secret");

        let mut ms_config = config;
        ms_config["llmSettings"]["selections"]["translationModelId"] = serde_json::json!("tr-ms");
        let ms = resolve_feature_llm_config_from_app_config(&ms_config, "translation").unwrap();
        assert_eq!(ms.base_url, "https://api.cognitive.microsofttranslator.com");
        assert_eq!(ms.api_region.as_deref(), Some("eastasia"));
    }

    #[test]
    fn runtime_credential_helpers_overlay_encrypted_secrets_over_clean_config() {
        use sona_core::config::{DeviceConfig, PortableConfig};
        use sona_core::sync::{LocalCredentialRecord, SyncedCredentialPayload};
        use sona_sqlite::StaticMasterKeyProvider;

        let temp = tempfile::tempdir().unwrap();
        let ctx = Arc::new(sona_sqlite::SqliteApplicationContext::open(temp.path()).unwrap());
        let sqlite = crate::platform::database::DesktopSqliteState::new(Arc::clone(&ctx));
        let creds =
            crate::platform::sync_credential_store::DesktopCredentialStore::with_key_provider(
                sqlite,
                Arc::new(StaticMasterKeyProvider([0x33_u8; 32])),
            );
        let unified = ctx.unified_config_adapter(Arc::new(SystemClock));

        let mut device = DeviceConfig::default();
        device.desktop.http_server_enabled = true;
        device
            .engine_selections
            .llm_selections
            .insert("summaryModelId".to_string(), serde_json::json!("gpt-4o"));
        unified.save_device(device).unwrap();

        let mut portable = PortableConfig::default();
        portable.asr_providers.online.insert(
            "deepgram".to_string(),
            serde_json::from_value(serde_json::json!({ "model": "nova-2" })).unwrap(),
        );
        portable.llm_catalog.providers.insert(
            "openai".to_string(),
            serde_json::from_value(serde_json::json!({ "apiHost": "https://api.openai.com/v1" }))
                .unwrap(),
        );
        portable.llm_catalog.models.insert(
            "gpt-4o".to_string(),
            serde_json::json!({ "id": "gpt-4o", "provider": "openai", "model": "gpt-4o" }),
        );
        unified.save_portable(portable).unwrap();

        creds
            .upsert_record_sync(&LocalCredentialRecord {
                entity_id: "http_api_server::default".to_string(),
                payload: SyncedCredentialPayload {
                    category: CredentialCategory::HttpApiServer,
                    target_id: "default".to_string(),
                    fields: std::collections::BTreeMap::from([(
                        "apiKey".to_string(),
                        "http-enc-key".to_string(),
                    )]),
                    updated_at_ms: 100,
                },
            })
            .unwrap();
        creds
            .upsert_record_sync(&LocalCredentialRecord {
                entity_id: "llm_provider::openai".to_string(),
                payload: SyncedCredentialPayload {
                    category: CredentialCategory::LlmProvider,
                    target_id: "openai".to_string(),
                    fields: std::collections::BTreeMap::from([(
                        "apiKey".to_string(),
                        "sk-enc-openai".to_string(),
                    )]),
                    updated_at_ms: 100,
                },
            })
            .unwrap();
        creds
            .upsert_record_sync(&LocalCredentialRecord {
                entity_id: "asr_online::deepgram".to_string(),
                payload: SyncedCredentialPayload {
                    category: CredentialCategory::AsrOnline,
                    target_id: "deepgram".to_string(),
                    fields: std::collections::BTreeMap::from([(
                        "apiKey".to_string(),
                        "dg-enc-key".to_string(),
                    )]),
                    updated_at_ms: 100,
                },
            })
            .unwrap();

        // Startup settings from SQLite have empty api_key; credential store overlays it.
        let mut settings = unified.load_serve_startup_settings().unwrap().unwrap();
        assert!(settings.enabled);
        assert!(settings.config.api_key.as_deref().is_none_or(str::is_empty));
        let http_fields = creds
            .get_fields_sync(CredentialCategory::HttpApiServer, "default")
            .unwrap()
            .unwrap();
        settings.config.api_key = http_fields.get("apiKey").cloned();
        assert_eq!(settings.config.api_key.as_deref(), Some("http-enc-key"));

        // Raw SQLite config payload has zero secrets; overlaying encrypted credentials resolves LLM & ASR configs.
        let mut cfg = ctx
            .app_config_adapter(Arc::new(SystemClock))
            .load_app_config_payload()
            .unwrap()
            .unwrap();
        let cfg_str = serde_json::to_string(&cfg).unwrap();
        assert!(!cfg_str.contains("http-enc-key"));
        assert!(!cfg_str.contains("sk-enc-openai"));
        assert!(!cfg_str.contains("dg-enc-key"));

        for record in creds.list_records_sync().unwrap() {
            upsert_config_credential(&mut cfg, &record);
        }
        let llm = resolve_feature_llm_config_from_app_config(&cfg, "summary").unwrap();
        assert_eq!(llm.api_key, "sk-enc-openai");
        let asr = online_asr_config_from_app_config(&cfg);
        assert_eq!(
            asr.get("deepgram")
                .and_then(|v| v.get("apiKey"))
                .and_then(serde_json::Value::as_str),
            Some("dg-enc-key")
        );
    }

    #[test]
    fn http_api_server_credential_lookup_fails_closed_when_enabled_without_key() {
        let enabled = ServeStartupSettings {
            enabled: true,
            ..Default::default()
        };
        let err = apply_http_api_server_credential_lookup(enabled, Err("keyring locked".into()))
            .unwrap_err();
        assert!(err.contains("Refusing to start HTTP API server"));

        let disabled = ServeStartupSettings {
            enabled: false,
            ..Default::default()
        };
        assert!(
            apply_http_api_server_credential_lookup(disabled, Err("keyring locked".into())).is_ok()
        );

        // A missing credential row must fail closed instead of starting unauthenticated.
        let err = apply_http_api_server_credential_lookup(
            ServeStartupSettings {
                enabled: true,
                ..Default::default()
            },
            Ok(None),
        )
        .unwrap_err();
        assert!(
            err.contains("no http_api_server::default credential"),
            "{err}"
        );
        assert!(
            apply_http_api_server_credential_lookup(
                ServeStartupSettings {
                    enabled: false,
                    ..Default::default()
                },
                Ok(None),
            )
            .is_ok(),
            "disabled server must not require a credential"
        );

        // An existing credential still starts the server authenticated.
        let enabled = ServeStartupSettings {
            enabled: true,
            ..Default::default()
        };
        let started = apply_http_api_server_credential_lookup(
            enabled,
            Ok(Some(std::collections::BTreeMap::from([(
                "apiKey".to_string(),
                "http-key".to_string(),
            )]))),
        )
        .unwrap();
        assert_eq!(started.config.api_key.as_deref(), Some("http-key"));
    }

    #[test]
    fn feature_llm_config_prefers_model_api_key_over_provider_api_key() {
        let cfg = serde_json::json!({
            "llmSettings": {
                "selections": {
                    "polishModelId": "model-1"
                },
                "models": {
                    "model-1": {
                        "provider": "openai",
                        "model": "gpt-4o-mini",
                        "apiKey": "sk-model-specific"
                    }
                },
                "providers": {
                    "openai": {
                        "apiHost": "https://api.openai.com/v1",
                        "apiKey": "sk-provider-shared"
                    }
                }
            }
        });
        let resolved = resolve_feature_llm_config_from_app_config(&cfg, "polish").unwrap();
        assert_eq!(resolved.api_key, "sk-model-specific");
    }

    #[test]
    fn start_api_key_guard_rejects_empty_and_whitespace_keys() {
        for api_key in ["", "   "] {
            let error = ensure_start_api_key(api_key).unwrap_err();
            assert!(error.contains("no API key configured"), "{error}");
        }
        assert!(ensure_start_api_key("k").is_ok());

        let whitespace_err = apply_http_api_server_credential_lookup(
            ServeStartupSettings {
                enabled: true,
                ..Default::default()
            },
            Ok(Some(std::collections::BTreeMap::from([(
                "apiKey".to_string(),
                "   ".to_string(),
            )]))),
        )
        .unwrap_err();
        assert!(
            whitespace_err.contains("http_api_server::default credential is empty"),
            "{whitespace_err}"
        );
    }
}
