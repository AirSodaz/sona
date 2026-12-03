use crate::json_bridge::{parse_core_json, parse_optional_core_json};
use crate::mapper::{
    FfiConfigMigrationResult, FfiNetworkProxyConfig, FfiProxyTestResult,
    network_proxy_config_from_ffi, proxy_probe_result_to_ffi,
};
use crate::{SonaCoreBindingError, SonaCoreBindingResult};
use sona_core::config::{
    default_config, migrate_app_config as core_migrate_app_config,
    resolve_effective_config as core_resolve_effective_config,
};
use sona_core::network::set_global_network_proxy_config;
use sona_model_downloads::probe_proxy_connection_with_options;

pub(crate) fn default_config_json() -> String {
    default_config().to_string()
}

pub(crate) fn migrate_app_config_json(
    saved_config_json: Option<String>,
    default_rule_set_name: String,
) -> SonaCoreBindingResult<FfiConfigMigrationResult> {
    let saved_config = parse_optional_core_json(saved_config_json.as_deref(), "saved config")?;
    let result = core_migrate_app_config(saved_config, default_rule_set_name);

    Ok(FfiConfigMigrationResult {
        config_json: result.config.to_string(),
        migrated: result.migrated,
    })
}

pub(crate) fn resolve_effective_config_json(
    global_config_json: String,
    project_json: Option<String>,
) -> SonaCoreBindingResult<String> {
    let global_config = parse_core_json(&global_config_json, "global config")?;
    let project = parse_optional_core_json(project_json.as_deref(), "project")?;

    Ok(core_resolve_effective_config(global_config, project).to_string())
}

pub(crate) fn set_global_network_proxy(proxy: FfiNetworkProxyConfig) -> SonaCoreBindingResult<()> {
    let parsed = network_proxy_config_from_ffi(proxy)
        .map_err(|reason| SonaCoreBindingError::InvalidInput { reason })?;
    set_global_network_proxy_config(parsed);
    Ok(())
}

pub(crate) async fn test_network_proxy(
    proxy: FfiNetworkProxyConfig,
    target_url: Option<String>,
) -> SonaCoreBindingResult<FfiProxyTestResult> {
    let parsed = network_proxy_config_from_ffi(proxy)
        .map_err(|reason| SonaCoreBindingError::InvalidInput { reason })?;
    Ok(proxy_probe_result_to_ffi(
        probe_proxy_connection_with_options(&parsed, target_url.as_deref(), true).await,
    ))
}
