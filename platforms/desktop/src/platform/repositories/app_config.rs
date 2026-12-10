use serde_json::Value;
use sona_core::config::{
    ConfigError, DeviceConfig, DeviceConfigPatch, PortableConfig, PortableConfigPatch,
    strip_config_credentials,
};
use sona_core::runtime::serve::ServeStartupSettings;
use sona_runtime_fs::SystemClock;
#[cfg(test)]
use sona_sqlite::Database;
use sona_sqlite::{SqliteAppConfigAdapter, SqliteUnifiedConfigAdapter};
use std::sync::Arc;

use crate::platform::database::DesktopSqliteState;
use crate::services::db_runner::map_err_string;

/// Test-only runner over a bare `Database`. Production paths go through
/// `AppConfigService`; these tests need direct connection access to
/// corrupt rows and drop tables, which an `SqliteApplicationContext` hides.
#[cfg(test)]
fn run_app_config_adapter<T>(
    db: Arc<Database>,
    operation: impl FnOnce(&SqliteAppConfigAdapter) -> Result<T, ConfigError>,
) -> Result<T, String> {
    let adapter = SqliteAppConfigAdapter::new(db, Arc::new(SystemClock));
    operation(&adapter).map_err(map_err_string)
}

/// Pure Rust application configuration service without any Tauri dependency.
#[derive(Clone)]
pub struct AppConfigService {
    sqlite: DesktopSqliteState,
}

impl AppConfigService {
    pub fn new(sqlite: DesktopSqliteState) -> Self {
        Self { sqlite }
    }

    pub fn sqlite(&self) -> &DesktopSqliteState {
        &self.sqlite
    }

    fn run_context<T>(
        &self,
        operation: impl FnOnce(&SqliteAppConfigAdapter) -> Result<T, ConfigError>,
    ) -> Result<T, String> {
        let context = self.sqlite.current_context()?;
        let adapter = context.app_config_adapter(Arc::new(SystemClock));
        operation(&adapter).map_err(map_err_string)
    }

    fn run_unified_context<T>(
        &self,
        operation: impl FnOnce(&SqliteUnifiedConfigAdapter) -> Result<T, ConfigError>,
    ) -> Result<T, String> {
        let context = self.sqlite.current_context()?;
        let adapter = context.unified_config_adapter(Arc::new(SystemClock));
        operation(&adapter).map_err(map_err_string)
    }

    pub fn load(&self) -> Result<Option<Value>, String> {
        self.run_context(|adapter| adapter.load_config())
    }

    pub fn save(&self, config: &Value) -> Result<(), String> {
        self.run_context(|adapter| adapter.save_config(config))
    }

    pub fn save_stripped_legacy(&self, config: &Value) -> Result<(), String> {
        let mut sanitized = config.clone();
        strip_config_credentials(&mut sanitized);
        sona_core::config::strip_secret_keys_from_flat_app_config(&mut sanitized);
        self.run_context(|adapter| adapter.save_config(&sanitized))
    }

    pub fn save_stripped_legacy_with_tx_hook<F>(
        &self,
        config: &Value,
        tx_hook: F,
    ) -> Result<(), String>
    where
        F: FnOnce(&sona_sqlite::SqliteTransaction<'_>) -> Result<(), sona_sqlite::DatabaseError>,
    {
        let mut sanitized = config.clone();
        strip_config_credentials(&mut sanitized);
        sona_core::config::strip_secret_keys_from_flat_app_config(&mut sanitized);
        self.run_context(|adapter| adapter.save_config_with_tx_hook(&sanitized, tx_hook))
    }

    pub fn load_portable(&self) -> Result<PortableConfig, String> {
        self.run_unified_context(|adapter| adapter.load_portable())
    }

    pub fn save_portable(&self, config: PortableConfig) -> Result<PortableConfig, String> {
        self.run_unified_context(|adapter| adapter.save_portable(config))
    }

    pub fn patch_portable(&self, patch: &PortableConfigPatch) -> Result<PortableConfig, String> {
        self.run_unified_context(|adapter| adapter.patch_portable(patch))
    }

    pub fn load_device(&self) -> Result<DeviceConfig, String> {
        self.run_unified_context(|adapter| adapter.load_device())
    }

    pub fn save_device(&self, config: DeviceConfig) -> Result<DeviceConfig, String> {
        self.run_unified_context(|adapter| adapter.save_device(config))
    }

    pub fn patch_device(&self, patch: &DeviceConfigPatch) -> Result<DeviceConfig, String> {
        self.run_unified_context(|adapter| adapter.patch_device(patch))
    }

    pub fn load_serve_startup_settings(&self) -> Result<Option<ServeStartupSettings>, String> {
        self.run_unified_context(|adapter| adapter.load_serve_startup_settings())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<Value>, String> {
        self.run_context(|adapter| adapter.get_setting(key))
    }

    pub fn set_setting(&self, key: &str, value: &Value) -> Result<(), String> {
        self.run_context(|adapter| adapter.set_setting(key, value))
    }
}

pub fn load_config(sqlite: &DesktopSqliteState) -> Result<Option<Value>, String> {
    AppConfigService::new(sqlite.clone()).load()
}

pub fn save_config(sqlite: &DesktopSqliteState, config: Value) -> Result<(), String> {
    AppConfigService::new(sqlite.clone()).save(&config)
}

pub fn get_setting(sqlite: &DesktopSqliteState, key: String) -> Result<Option<Value>, String> {
    AppConfigService::new(sqlite.clone()).get_setting(&key)
}

pub fn set_setting(sqlite: &DesktopSqliteState, key: String, value: Value) -> Result<(), String> {
    AppConfigService::new(sqlite.clone()).set_setting(&key, &value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_sqlite::Database;
    use std::sync::Arc;

    fn in_memory_database() -> Arc<Database> {
        Arc::new(Database::open_in_memory().unwrap())
    }

    #[test]
    fn test_app_config_service_without_tauri() {
        let temp = tempfile::tempdir().unwrap();
        let ctx = Arc::new(sona_sqlite::SqliteApplicationContext::open(temp.path()).unwrap());
        let state = DesktopSqliteState::new(ctx);
        let config_service = AppConfigService::new(state);

        assert_eq!(config_service.load().unwrap(), None);

        let config = serde_json::json!({"theme": "dark", "configVersion": 7});
        config_service.save(&config).unwrap();
        let loaded = config_service.load().unwrap().unwrap();
        assert_eq!(loaded.get("theme"), Some(&serde_json::json!("dark")));

        config_service
            .set_setting("locale", &serde_json::json!({"language": "zh-CN"}))
            .unwrap();
        let setting = config_service.get_setting("locale").unwrap();
        assert_eq!(setting, Some(serde_json::json!({"language": "zh-CN"})));
    }

    #[test]
    fn desktop_composition_loads_saves_gets_and_sets_config() {
        let db = in_memory_database();
        let config = serde_json::json!({"theme": "dark", "configVersion": 7});

        run_app_config_adapter(Arc::clone(&db), |adapter| adapter.save_config(&config)).unwrap();
        let loaded = run_app_config_adapter(Arc::clone(&db), |adapter| adapter.load_config())
            .unwrap()
            .unwrap();
        assert_eq!(loaded.get("theme"), Some(&serde_json::json!("dark")));
        assert_eq!(loaded.get("configVersion"), Some(&serde_json::json!(7)));

        run_app_config_adapter(Arc::clone(&db), |adapter| {
            adapter.set_setting("locale", &serde_json::json!({"language": "zh-CN"}))
        })
        .unwrap();
        let setting = run_app_config_adapter(db, |adapter| adapter.get_setting("locale")).unwrap();
        assert_eq!(setting, Some(serde_json::json!({"language": "zh-CN"})));
    }

    #[test]
    fn desktop_composition_preserves_malformed_json_serialization_error_prefix() {
        let db = in_memory_database();
        run_app_config_adapter(Arc::clone(&db), |adapter| {
            adapter.save_config(&serde_json::json!({"theme": "dark"}))
        })
        .unwrap();
        db.with_write_connection(|connection| {
            connection.execute("UPDATE app_config SET config = '{' WHERE id = 1", [])?;
            Ok(())
        })
        .unwrap();

        let error = run_app_config_adapter(db, |adapter| adapter.load_config()).unwrap_err();

        assert!(error.starts_with("Serialization error: "), "{error}");
    }

    #[test]
    fn desktop_composition_propagates_sqlite_store_errors() {
        let db = in_memory_database();
        db.with_write_connection(|connection| {
            connection.execute("DROP TABLE app_settings", [])?;
            Ok(())
        })
        .unwrap();

        let error =
            run_app_config_adapter(db, |adapter| adapter.get_setting("locale")).unwrap_err();

        assert_eq!(
            error,
            "Configuration repository error: Query error: no such table: app_settings"
        );
    }
}
