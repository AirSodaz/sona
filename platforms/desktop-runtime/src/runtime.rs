use std::sync::Arc;

use serde_json::Value;
use sona_core::ports::event::{EventEmitterPort, EventError};
use sona_core::ports::time::ClockPort;
use sona_media_server::MediaServerRegistry;
use sona_runtime_fs::SystemClock;
use sona_sqlite::SqliteApplicationContext;

use crate::database::{
    DesktopSqliteState, LegacyDatabaseAction, open_and_migrate_sqlite_for_path_with_prompt,
};
use crate::error::DesktopRuntimeError;
use crate::network::sync_global_network_proxy_from_config;
use crate::paths::DesktopPaths;

/// No-op event emitter useful for tests and non-interactive bootstrap.
#[derive(Debug, Default)]
pub struct NoopEventEmitter;

impl EventEmitterPort for NoopEventEmitter {
    fn emit(&self, _event: &str, _payload: Value) -> Result<(), EventError> {
        Ok(())
    }
}

/// Shared UI-agnostic desktop runtime composition root.
///
/// Owns resolved desktop paths, hot-reloadable SQLite context, media server
/// registry, and event emission port. Both Tauri and GPUI hosts can consume
/// domain services backed by this container without depending on each other.
#[derive(Clone)]
pub struct DesktopRuntime {
    paths: DesktopPaths,
    sqlite: DesktopSqliteState,
    emitter: Arc<dyn EventEmitterPort>,
    media_servers: MediaServerRegistry,
    clock: Arc<dyn ClockPort>,
}

#[derive(Default)]
pub struct DesktopRuntimeBuilder {
    paths: Option<DesktopPaths>,
    emitter: Option<Arc<dyn EventEmitterPort>>,
    media_servers: Option<MediaServerRegistry>,
}

impl DesktopRuntimeBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_paths(mut self, paths: DesktopPaths) -> Self {
        self.paths = Some(paths);
        self
    }

    pub fn with_emitter(mut self, emitter: Arc<dyn EventEmitterPort>) -> Self {
        self.emitter = Some(emitter);
        self
    }

    pub fn with_media_servers(mut self, media_servers: MediaServerRegistry) -> Self {
        self.media_servers = Some(media_servers);
        self
    }

    pub fn build_with_legacy_prompt<P>(
        self,
        legacy_prompt: P,
    ) -> Result<DesktopRuntime, DesktopRuntimeError>
    where
        P: FnMut(i64, i64) -> LegacyDatabaseAction,
    {
        let paths = match self.paths {
            Some(paths) => paths,
            None => DesktopPaths::resolve_default()?,
        };
        let active_data_dir = paths.active_data_dir();
        std::fs::create_dir_all(&active_data_dir)?;

        let database =
            open_and_migrate_sqlite_for_path_with_prompt(&active_data_dir, legacy_prompt)?;
        let sqlite_context = Arc::new(SqliteApplicationContext::from_database(
            &active_data_dir,
            database,
        )?);

        let clock: Arc<dyn ClockPort> = Arc::new(SystemClock);
        let initial_config = sqlite_context
            .app_config_adapter(Arc::clone(&clock))
            .load_config()
            .ok()
            .flatten();
        sync_global_network_proxy_from_config(initial_config.as_ref());

        let sqlite = DesktopSqliteState::new(sqlite_context);
        let emitter = self.emitter.unwrap_or_else(|| Arc::new(NoopEventEmitter));
        let media_servers = self.media_servers.unwrap_or_default();

        Ok(DesktopRuntime {
            paths,
            sqlite,
            emitter,
            media_servers,
            clock,
        })
    }

    pub fn build(self) -> Result<DesktopRuntime, DesktopRuntimeError> {
        self.build_with_legacy_prompt(|_, _| LegacyDatabaseAction::Exit)
    }
}

impl DesktopRuntime {
    pub fn builder() -> DesktopRuntimeBuilder {
        DesktopRuntimeBuilder::new()
    }

    pub fn paths(&self) -> &DesktopPaths {
        &self.paths
    }

    pub fn sqlite(&self) -> &DesktopSqliteState {
        &self.sqlite
    }

    pub fn emitter(&self) -> &Arc<dyn EventEmitterPort> {
        &self.emitter
    }

    pub fn media_servers(&self) -> &MediaServerRegistry {
        &self.media_servers
    }

    pub fn clock(&self) -> Arc<dyn ClockPort> {
        Arc::clone(&self.clock)
    }

    /// Loads the persisted raw app configuration JSON from SQLite, if present.
    pub fn load_app_config(&self) -> Result<Option<Value>, DesktopRuntimeError> {
        let ctx = self.sqlite.current_context()?;
        let adapter = ctx.app_config_adapter(self.clock());
        adapter.load_config().map_err(DesktopRuntimeError::Config)
    }

    /// Lists all projects currently persisted in SQLite.
    pub fn list_projects(
        &self,
    ) -> Result<Vec<sona_core::project::ProjectRecord>, DesktopRuntimeError> {
        struct UuidProjectIdGenerator;
        impl sona_core::project::ports::ProjectIdGenerator for UuidProjectIdGenerator {
            fn generate_id(&self) -> String {
                uuid::Uuid::new_v4().to_string()
            }
        }

        let ctx = self.sqlite.current_context()?;
        let adapter = ctx.project_adapter(Arc::new(UuidProjectIdGenerator), self.clock());
        sona_core::project::ProjectRepository::list_projects(&adapter)
            .map_err(DesktopRuntimeError::Project)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_runtime_in_temp_directory_without_ui_dependencies() {
        let temp = tempfile::tempdir().unwrap();
        let runtime = DesktopRuntime::builder()
            .with_paths(DesktopPaths::from_root(temp.path().to_path_buf()))
            .build()
            .unwrap();

        assert_eq!(runtime.paths().active_data_dir(), temp.path());
        assert_eq!(runtime.load_app_config().unwrap(), None);
        assert!(runtime.list_projects().unwrap().is_empty());
        assert!(runtime.media_servers().list_profiles().is_empty());
    }
}
