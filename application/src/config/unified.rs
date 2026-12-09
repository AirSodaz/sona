use sona_core::config::{
    AppConfigStartupProjection, ConfigError, DeviceConfig, DeviceConfigPatch, PortableConfig,
    PortableConfigPatch, UnifiedConfigStore,
};
use sona_core::ports::time::ClockPort;
use sona_core::runtime::serve::ServeStartupSettings;

use super::service::startup_settings_from_projection;

pub struct UnifiedConfigService<'a> {
    store: &'a dyn UnifiedConfigStore,
    clock: &'a dyn ClockPort,
}

impl<'a> UnifiedConfigService<'a> {
    pub fn new(store: &'a dyn UnifiedConfigStore, clock: &'a dyn ClockPort) -> Self {
        Self { store, clock }
    }

    pub fn load_portable(&self) -> Result<PortableConfig, ConfigError> {
        Ok(self
            .store
            .load_portable()?
            .unwrap_or_else(PortableConfig::default_seeded))
    }

    pub fn save_portable(&self, mut config: PortableConfig) -> Result<PortableConfig, ConfigError> {
        config.normalize_and_validate()?;
        let updated_at = self.now_ms()?;
        self.store.save_portable(&config, updated_at)?;
        Ok(config)
    }

    pub fn patch_portable(
        &self,
        patch: &PortableConfigPatch,
    ) -> Result<PortableConfig, ConfigError> {
        let mut config = self.load_portable()?;
        config.apply_patch(patch)?;
        let updated_at = self.now_ms()?;
        self.store.save_portable(&config, updated_at)?;
        Ok(config)
    }

    pub fn load_device(&self) -> Result<DeviceConfig, ConfigError> {
        Ok(self.store.load_device()?.unwrap_or_default())
    }

    pub fn save_device(&self, mut config: DeviceConfig) -> Result<DeviceConfig, ConfigError> {
        config.normalize_and_validate()?;
        let updated_at = self.now_ms()?;
        self.store.save_device(&config, updated_at)?;
        Ok(config)
    }

    pub fn patch_device(&self, patch: &DeviceConfigPatch) -> Result<DeviceConfig, ConfigError> {
        let mut config = self.load_device()?;
        config.apply_patch(patch)?;
        let updated_at = self.now_ms()?;
        self.store.save_device(&config, updated_at)?;
        Ok(config)
    }

    pub fn load_startup_projection(
        &self,
    ) -> Result<Option<AppConfigStartupProjection>, ConfigError> {
        self.store.load_startup_projection()
    }

    pub fn load_serve_startup_settings(&self) -> Result<Option<ServeStartupSettings>, ConfigError> {
        Ok(self
            .store
            .load_startup_projection()?
            .map(startup_settings_from_projection))
    }

    fn now_ms(&self) -> Result<i64, ConfigError> {
        let now_ms = self.clock.now_ms()?;
        i64::try_from(now_ms).map_err(|error| {
            ConfigError::Repository(format!("UnifiedConfigService clock overflow: {error}"))
        })
    }
}
