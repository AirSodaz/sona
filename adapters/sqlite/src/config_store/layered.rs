use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, Transaction};
use serde_json::Value;
use sona_application::config::{UnifiedConfigService, app_config_stored_state_from_value};
use sona_core::config::{
    AppConfigStartupProjection, CURRENT_CONFIG_VERSION, CURRENT_LAYERED_CONFIG_VERSION,
    ConfigError, DeviceConfig, DeviceConfigPatch, PortableConfig, PortableConfigPatch,
    compose_flat_app_config, extract_config_credentials, split_flat_app_config,
    upsert_config_credential,
};
use sona_core::ports::time::ClockPort;
use sona_core::runtime::serve::ServeStartupSettings;
use sona_core::sync::LocalCredentialRecord;

use crate::{DatabaseError, ports::Database as DatabasePort};

use super::SqliteConfigStore;

pub(crate) fn load_portable_from_conn(
    conn: &Connection,
) -> Result<Option<PortableConfig>, DatabaseError> {
    if let Some(payload_json) = conn
        .query_row(
            "SELECT payload_json FROM config_portable WHERE id = 1",
            [],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        let mut portable: PortableConfig = serde_json::from_str(&payload_json)?;
        portable
            .normalize_and_validate()
            .map_err(|err| DatabaseError::Internal(err.to_string()))?;
        return Ok(Some(portable));
    }

    if let Some(raw_json) = super::app_config::load_base_config_json(conn)? {
        let raw_value: Value = serde_json::from_str(&raw_json)?;
        let (portable, _) = split_flat_app_config(&raw_value)
            .map_err(|err| DatabaseError::Internal(err.to_string()))?;
        return Ok(Some(portable));
    }

    Ok(None)
}

pub(crate) fn load_portable_in_tx(
    tx: &Transaction<'_>,
) -> Result<Option<PortableConfig>, DatabaseError> {
    load_portable_from_conn(tx)
}

pub(crate) fn load_portable_or_default_in_tx(
    tx: &Transaction<'_>,
) -> Result<PortableConfig, DatabaseError> {
    Ok(load_portable_in_tx(tx)?.unwrap_or_else(PortableConfig::default_seeded))
}

pub(crate) fn save_portable_in_tx(
    tx: &Transaction<'_>,
    portable: &PortableConfig,
    updated_at: i64,
) -> Result<(), DatabaseError> {
    let payload_json = serde_json::to_string(portable)?;
    tx.execute(
        "INSERT INTO config_portable (id, payload_json, schema_version, updated_at)
         VALUES (1, ?1, ?2, ?3)
         ON CONFLICT(id) DO UPDATE SET
            payload_json = excluded.payload_json,
            schema_version = excluded.schema_version,
            updated_at = excluded.updated_at",
        rusqlite::params![payload_json, CURRENT_LAYERED_CONFIG_VERSION, updated_at],
    )?;
    Ok(())
}

pub(crate) fn load_device_from_conn(
    conn: &Connection,
) -> Result<Option<DeviceConfig>, DatabaseError> {
    if let Some(payload_json) = conn
        .query_row(
            "SELECT payload_json FROM config_device WHERE id = 1",
            [],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        let mut device: DeviceConfig = serde_json::from_str(&payload_json)?;
        device
            .normalize_and_validate()
            .map_err(|err| DatabaseError::Internal(err.to_string()))?;
        return Ok(Some(device));
    }

    if let Some(raw_json) = super::app_config::load_base_config_json(conn)? {
        let raw_value: Value = serde_json::from_str(&raw_json)?;
        let (_, device) = split_flat_app_config(&raw_value)
            .map_err(|err| DatabaseError::Internal(err.to_string()))?;
        return Ok(Some(device));
    }

    Ok(None)
}

pub(crate) fn load_device_in_tx(
    tx: &Transaction<'_>,
) -> Result<Option<DeviceConfig>, DatabaseError> {
    load_device_from_conn(tx)
}

pub(crate) fn load_device_or_default_in_tx(
    tx: &Transaction<'_>,
) -> Result<DeviceConfig, DatabaseError> {
    Ok(load_device_in_tx(tx)?.unwrap_or_default())
}

pub(crate) fn save_device_in_tx(
    tx: &Transaction<'_>,
    device: &DeviceConfig,
    updated_at: i64,
) -> Result<(), DatabaseError> {
    let payload_json = serde_json::to_string(device)?;
    let projection = device.startup_projection();
    tx.execute(
        "INSERT INTO config_device (
            id, payload_json, schema_version, updated_at, http_server_enabled,
            http_server_host, http_server_port, http_server_max_concurrent,
            http_server_max_queue_size, http_server_max_upload_size_mb,
            http_server_job_ttl_minutes, http_server_max_streaming,
            http_server_ip_whitelist, gpu_acceleration
         )
         VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(id) DO UPDATE SET
            payload_json = excluded.payload_json,
            schema_version = excluded.schema_version,
            updated_at = excluded.updated_at,
            http_server_enabled = excluded.http_server_enabled,
            http_server_host = excluded.http_server_host,
            http_server_port = excluded.http_server_port,
            http_server_max_concurrent = excluded.http_server_max_concurrent,
            http_server_max_queue_size = excluded.http_server_max_queue_size,
            http_server_max_upload_size_mb = excluded.http_server_max_upload_size_mb,
            http_server_job_ttl_minutes = excluded.http_server_job_ttl_minutes,
            http_server_max_streaming = excluded.http_server_max_streaming,
            http_server_ip_whitelist = excluded.http_server_ip_whitelist,
            gpu_acceleration = excluded.gpu_acceleration",
        rusqlite::params![
            payload_json,
            CURRENT_LAYERED_CONFIG_VERSION,
            updated_at,
            projection.http_server_enabled as i64,
            projection.host,
            projection.port,
            projection.max_concurrent,
            projection.max_queue_size,
            projection.max_upload_size_mb,
            projection.job_ttl_minutes,
            projection.max_streaming,
            projection.ip_whitelist,
            projection.gpu_acceleration,
        ],
    )?;
    Ok(())
}

pub(crate) fn load_startup_projection(
    conn: &Connection,
) -> Result<Option<AppConfigStartupProjection>, DatabaseError> {
    if let Some(projection) = conn
        .query_row(
            "SELECT http_server_enabled, http_server_host, http_server_port,
                    http_server_max_concurrent, http_server_max_queue_size,
                    http_server_max_upload_size_mb, http_server_job_ttl_minutes,
                    http_server_max_streaming, http_server_ip_whitelist, gpu_acceleration
             FROM config_device WHERE id = 1",
            [],
            |row| {
                Ok(AppConfigStartupProjection {
                    http_server_enabled: row.get::<_, i64>(0)? != 0,
                    host: row.get(1)?,
                    port: row.get(2)?,
                    api_key: String::new(),
                    max_concurrent: row.get(3)?,
                    max_queue_size: row.get(4)?,
                    max_upload_size_mb: row.get(5)?,
                    job_ttl_minutes: row.get(6)?,
                    max_streaming: row.get(7)?,
                    ip_whitelist: row.get(8)?,
                    gpu_acceleration: row.get(9)?,
                })
            },
        )
        .optional()?
    {
        return Ok(Some(projection));
    }

    Ok(
        super::app_config::load_startup_projection(conn)?.map(|mut projection| {
            projection.api_key.clear();
            projection
        }),
    )
}

/// Keeps the legacy `app_config` shadow row synchronized during Phase 1 so existing Desktop/UniFFI
/// `load_app_config` callers and Desktop's credential store continue reading an accurate flat view.
pub(crate) fn sync_shadow_from_layered_in_tx(
    tx: &Transaction<'_>,
    portable: &PortableConfig,
    device: &DeviceConfig,
    updated_at: i64,
    override_credentials: Option<&[LocalCredentialRecord]>,
) -> Result<(), DatabaseError> {
    let existing_row = super::app_config::load(tx)?;
    let migration_done = crate::local_credentials::is_migration_done_conn(tx)?;
    let existing_credentials = if let Some(creds) = override_credentials {
        creds.to_vec()
    } else if !migration_done
        && let Some(ref base) = existing_row
        && let Ok(existing_val) = serde_json::from_str::<Value>(&base.base_config_json)
    {
        let keep_ids = sona_core::config::portable_credential_entity_ids(portable);
        let mut extracted: Vec<LocalCredentialRecord> =
            extract_config_credentials(&existing_val, updated_at.max(0) as u64)
                .into_iter()
                .filter(|record| {
                    record.payload.category == sona_core::sync::CredentialCategory::HttpApiServer
                        || keep_ids.contains(&record.entity_id)
                })
                .collect();
        let col_http_key = base.startup_projection.api_key.trim();
        if !col_http_key.is_empty()
            && !extracted
                .iter()
                .any(|r| r.entity_id == "http_api_server::default")
        {
            extracted.push(LocalCredentialRecord {
                entity_id: "http_api_server::default".to_string(),
                payload: sona_core::sync::SyncedCredentialPayload {
                    category: sona_core::sync::CredentialCategory::HttpApiServer,
                    target_id: "default".to_string(),
                    fields: std::collections::BTreeMap::from([(
                        "apiKey".to_string(),
                        col_http_key.to_string(),
                    )]),
                    updated_at_ms: updated_at.max(0) as u64,
                },
            });
        }
        extracted
    } else {
        Vec::new()
    };

    let mut composed = compose_flat_app_config(portable, device);
    for record in &existing_credentials {
        upsert_config_credential(&mut composed, record);
    }

    let mut stored_state = app_config_stored_state_from_value(&composed, updated_at)
        .map_err(|err| DatabaseError::Internal(err.to_string()))?;
    stored_state.config_version = existing_row
        .as_ref()
        .map(|row| row.config_version)
        .unwrap_or(CURRENT_CONFIG_VERSION);
    stored_state.library = super::library::load(tx)?;

    super::app_config::replace(tx, &stored_state)
}

pub struct SqliteUnifiedConfigAdapter<D = crate::Database>
where
    D: DatabasePort,
{
    store: SqliteConfigStore<D>,
    clock: Arc<dyn ClockPort>,
}

impl<D> SqliteUnifiedConfigAdapter<D>
where
    D: DatabasePort,
{
    pub fn new(db: Arc<D>, clock: Arc<dyn ClockPort>) -> Self {
        Self {
            store: SqliteConfigStore::new(db),
            clock,
        }
    }

    pub fn load_portable(&self) -> Result<PortableConfig, ConfigError> {
        self.service().load_portable()
    }

    pub fn save_portable(&self, config: PortableConfig) -> Result<PortableConfig, ConfigError> {
        self.service().save_portable(config)
    }

    pub fn patch_portable(
        &self,
        patch: &PortableConfigPatch,
    ) -> Result<PortableConfig, ConfigError> {
        self.service().patch_portable(patch)
    }

    pub fn load_device(&self) -> Result<DeviceConfig, ConfigError> {
        self.service().load_device()
    }

    pub fn save_device(&self, config: DeviceConfig) -> Result<DeviceConfig, ConfigError> {
        self.service().save_device(config)
    }

    pub fn patch_device(&self, patch: &DeviceConfigPatch) -> Result<DeviceConfig, ConfigError> {
        self.service().patch_device(patch)
    }

    pub fn load_startup_projection(
        &self,
    ) -> Result<Option<AppConfigStartupProjection>, ConfigError> {
        self.service().load_startup_projection()
    }

    pub fn load_serve_startup_settings(&self) -> Result<Option<ServeStartupSettings>, ConfigError> {
        self.service().load_serve_startup_settings()
    }

    fn service(&self) -> UnifiedConfigService<'_> {
        UnifiedConfigService::new(&self.store, self.clock.as_ref())
    }
}
