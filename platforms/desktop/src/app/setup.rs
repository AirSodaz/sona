use std::sync::Arc;
use tauri::{Listener, Manager};
use tauri_plugin_deep_link::DeepLinkExt;

use crate::services::DesktopServices;

pub fn init(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let settings = app.state::<crate::app::settings::AppSettings>();
    log::set_max_level(settings.current_log_level().to_level_filter());

    log::info!(
        "Sona Desktop starting | version={} | channel={} | commit={} | dirty={} | build_time={}",
        env!("SONA_DISPLAY_VERSION"),
        env!("SONA_BUILD_CHANNEL"),
        env!("SONA_COMMIT_SHA"),
        env!("SONA_IS_DIRTY"),
        env!("SONA_BUILD_TIMESTAMP")
    );
    let app_handle_for_listener = app.handle().clone();
    crate::platform::storage_location::cleanup_pending_storage_locations_for_app(
        &app_handle_for_listener,
    );

    let (db, app_local_data_dir) =
        crate::platform::database::open_and_migrate_sqlite_for_app(&app_handle_for_listener)?;

    let dashboard_service = crate::platform::dashboard::create_dashboard_service(
        app_local_data_dir.clone(),
        Arc::clone(&db),
    );
    let history_dir = app_local_data_dir.join("history");
    if let Err(e) = app
        .asset_protocol_scope()
        .allow_directory(&history_dir, true)
    {
        log::warn!("Failed to allow history directory in asset scope: {e}");
    }
    if let Ok(default_dir) = app.path().app_local_data_dir() {
        let default_history = default_dir.join("history");
        if default_history != history_dir
            && let Err(e) = app
                .asset_protocol_scope()
                .allow_directory(&default_history, true)
        {
            log::warn!("Failed to allow default history directory in asset scope: {e}");
        }
    }
    let sqlite_context = Arc::new(sona_sqlite::SqliteApplicationContext::from_database(
        app_local_data_dir.clone(),
        db.clone(),
    )?);

    let initial_config = {
        let adapter = sqlite_context.app_config_adapter(Arc::new(sona_runtime_fs::SystemClock));
        adapter.load_config().ok().flatten()
    };
    crate::platform::network::sync_global_network_proxy_from_config(initial_config.as_ref());

    if let Some(minimize) = initial_config.as_ref().and_then(|config_val| {
        config_val
            .get("minimizeToTrayOnExit")
            .or_else(|| config_val.get("minimize_to_tray_on_exit"))
            .and_then(|v| v.as_bool())
    }) {
        let settings = app.state::<crate::app::settings::AppSettings>();
        settings.set_minimize_to_tray_enabled(minimize);
    }

    if let Some(log_level_str) = initial_config.as_ref().and_then(|config_val| {
        config_val
            .get("logLevel")
            .or_else(|| config_val.get("log_level"))
            .and_then(|v| v.as_str())
    }) {
        let settings = app.state::<crate::app::settings::AppSettings>();
        let _ = crate::app::settings::set_log_level(settings, log_level_str.to_string());
    }

    let start_silently = crate::app::window::should_start_silently_from_args_and_config(
        std::env::args(),
        initial_config.as_ref(),
    );
    #[cfg(target_os = "macos")]
    if start_silently {
        app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    }

    let dashboard_state = crate::platform::dashboard::DesktopDashboardState::new(dashboard_service);
    let sqlite_state = crate::platform::database::DesktopSqliteState::new(sqlite_context);
    app.manage(dashboard_state);
    let sqlite_for_services = sqlite_state.clone();
    app.manage(sqlite_state);
    let sync_config_path = app_local_data_dir.join(crate::platform::sync::SYNC_CONFIG_FILE);

    let audio_state = Arc::new(crate::integrations::audio::AudioState::new());
    let asr_state = Arc::new(crate::integrations::asr::AsrState::new());
    let download_state = Arc::new(crate::platform::model_downloads::DownloadState::new());
    let history_state = crate::platform::history_repository::HistoryRepositoryState::default();
    let backup_state = crate::platform::history_repository::PreparedBackupImportState::default();
    let event_emitter = Arc::new(crate::platform::event::TauriEventEmitter(
        app_handle_for_listener.clone(),
    )) as Arc<dyn crate::platform::event::EventEmitterPort>;

    let app_log_dir = app
        .path()
        .app_log_dir()
        .unwrap_or_else(|_| app_local_data_dir.join("logs"));

    let default_app_local_data_dir = app
        .path()
        .app_local_data_dir()
        .unwrap_or_else(|_| app_local_data_dir.clone());

    let desktop_services = crate::services::DesktopServices::builder()
        .app_local_data_dir(app_local_data_dir.clone())
        .credential_key_dir(default_app_local_data_dir)
        .app_log_dir(app_log_dir)
        .sqlite(sqlite_for_services)
        .event_emitter(event_emitter)
        .sync_config_path(sync_config_path)
        .history_state(history_state.clone())
        .backup_state(backup_state.clone())
        .audio(Arc::clone(&audio_state))
        .asr(Arc::clone(&asr_state))
        .downloads(Arc::clone(&download_state))
        .build()
        .map_err(|e| format!("Failed to build DesktopServices: {e}"))?;

    crate::platform::model_downloads::try_auto_activate_cuda_addon(
        &desktop_services.active_data_dir(),
    );

    let agent_facade = crate::platform::agent_control::AgentControlFacade::new(
        desktop_services.clone(),
        Some(app.handle().clone()),
    );
    let connection_tracker = crate::platform::agent_control::ActiveConnectionTracker::new();
    let mcp_controller = crate::platform::agent_control::AgentControlServerController::new(
        connection_tracker.clone(),
    );
    app.manage(agent_facade.clone());
    app.manage(connection_tracker);
    app.manage(mcp_controller.clone());

    let mcp_config = agent_facade.load_app_config();
    if mcp_config.mcp_enabled.unwrap_or(false) {
        mcp_controller.start(Some(app.handle().clone()), agent_facade);
    }
    let media_server_registry = crate::integrations::media_server::MediaServerRegistry::new();
    let effective_media_config = desktop_services
        .config
        .load()
        .ok()
        .flatten()
        .or(initial_config);
    if let Some(config_val) = effective_media_config.as_ref() {
        crate::commands::media_server::hydrate_media_server_registry(
            &media_server_registry,
            config_val,
            Some(&desktop_services.credentials),
        );
    }
    let emby_client = build_emby_client_from_config(
        &media_server_registry,
        effective_media_config.as_ref(),
        &desktop_services.credentials,
    );
    app.manage(media_server_registry);

    let emby_state = match emby_client {
        Some(client) => crate::integrations::emby::EmbyState::with_client(client),
        None => crate::integrations::emby::EmbyState::default(),
    };
    app.manage(emby_state);
    app.manage(desktop_services);
    crate::commands::network::restore_or_cleanup_pending_update(app.handle());
    crate::app::window::create_main_window(app.handle(), start_silently)?;
    let listener_app_handle = app_handle_for_listener.clone();
    app.listen_any("asr-config-updated", move |_event| {
        let app_handle = listener_app_handle.clone();
        tauri::async_runtime::spawn(async move {
            refresh_runtime_config_services(&app_handle).await;
        });
    });

    crate::app::tray::setup_tray(app)?;
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        if let Err(e) = app.deep_link().register_all() {
            log::warn!("[DeepLink] Failed to register deep link scheme: {e}");
        }
    }

    let deep_link_app_handle = app.handle().clone();
    app.deep_link().on_open_url(move |event| {
        let urls: Vec<String> = event.urls().into_iter().map(|u| u.to_string()).collect();
        let should_stay_silent = matches!(
            crate::app::window::parse_launch_visibility_from_args(&urls),
            Some(crate::app::window::LaunchVisibility::Silent)
        );
        if !should_stay_silent {
            crate::app::window::show_main_window(&deep_link_app_handle);
        }
    });

    crate::app::server::start_from_app_handle(&app.handle().clone());

    Ok(())
}

fn build_emby_client_from_config(
    media_server_registry: &crate::integrations::media_server::MediaServerRegistry,
    config_val: Option<&serde_json::Value>,
    credentials: &crate::platform::sync_credential_store::DesktopCredentialStore,
) -> Option<crate::integrations::emby::EmbyClient> {
    media_server_registry
        .get(None)
        .ok()
        .map(|client| client.profile().clone())
        .filter(|profile| {
            profile.server_type == sona_core::config::MediaServerType::Emby
                && !profile.server_url.trim().is_empty()
                && !profile.api_key.trim().is_empty()
        })
        .or_else(|| {
            media_server_registry
                .list_profiles()
                .into_iter()
                .find(|profile| {
                    profile.server_type == sona_core::config::MediaServerType::Emby
                        && !profile.server_url.trim().is_empty()
                        && !profile.api_key.trim().is_empty()
                })
        })
        .and_then(|profile| {
            match crate::integrations::emby::EmbyClient::new(
                crate::integrations::emby::EmbyConnectionConfig {
                    server_url: profile.server_url.trim().to_string(),
                    api_key: profile.api_key.trim().to_string(),
                    username: profile.username,
                    allow_invalid_certs: profile.allow_invalid_certs,
                    admin_user_id: profile.admin_user_id,
                },
            ) {
                Ok(client) => Some(client),
                Err(err) => {
                    log::warn!(
                        "[Emby] Failed to initialize client from media_server_registry: {err}"
                    );
                    None
                }
            }
        })
        .or_else(|| {
            let config_val = config_val?;
            let server_url = config_val
                .get("embyServerUrl")
                .or_else(|| config_val.get("emby_server_url"))
                .and_then(|v| v.as_str());
            let active_server_id = config_val
                .get("activeMediaServerId")
                .or_else(|| config_val.get("active_media_server_id"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("default-emby");
            let api_key = config_val
                .get("embyToken")
                .or_else(|| config_val.get("emby_token"))
                .or_else(|| config_val.get("embyApiKey"))
                .or_else(|| config_val.get("emby_api_key"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
                .or_else(|| {
                    credentials
                        .get_fields_sync(
                            sona_core::sync::CredentialCategory::MediaServer,
                            active_server_id,
                        )
                        .ok()
                        .flatten()
                        .and_then(|f| f.get("apiKey").or_else(|| f.get("api_key")).cloned())
                });
            let username = config_val
                .get("embyUsername")
                .or_else(|| config_val.get("emby_username"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            let allow_invalid_certs = config_val
                .get("embyAllowInvalidCerts")
                .or_else(|| config_val.get("emby_allow_invalid_certs"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let admin_user_id = config_val
                .get("embyAdminUserId")
                .or_else(|| config_val.get("emby_admin_user_id"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());

            if let (Some(url), Some(key)) = (server_url, api_key.as_deref())
                && !url.trim().is_empty()
                && !key.trim().is_empty()
            {
                match crate::integrations::emby::EmbyClient::new(
                    crate::integrations::emby::EmbyConnectionConfig {
                        server_url: url.trim().to_string(),
                        api_key: key.trim().to_string(),
                        username,
                        allow_invalid_certs,
                        admin_user_id,
                    },
                ) {
                    Ok(client) => Some(client),
                    Err(err) => {
                        log::warn!("[Emby] Failed to initialize client from config: {err}");
                        None
                    }
                }
            } else {
                None
            }
        })
}

pub(crate) async fn refresh_runtime_config_services(app_handle: &tauri::AppHandle) {
    if let Some(controller) = app_handle.try_state::<crate::app::server::ApiServerController>() {
        let new_config_map =
            crate::platform::api_server_config::load_online_asr_config_for_app(app_handle);
        crate::app::server::refresh_online_asr_config(&controller, new_config_map).await;
    }

    let Some(services) = app_handle.try_state::<DesktopServices>() else {
        return;
    };
    crate::commands::config::sync_runtime_model_memory_config(&services).await;
    let loaded_config = services.config.load().ok().flatten();
    if let Some(registry) =
        app_handle.try_state::<crate::integrations::media_server::MediaServerRegistry>()
    {
        registry.clear();
        if let Some(ref config_val) = loaded_config {
            crate::commands::media_server::hydrate_media_server_registry(
                &registry,
                config_val,
                Some(&services.credentials),
            );
        }
        if let Some(emby_state) = app_handle.try_state::<crate::integrations::emby::EmbyState>() {
            let emby_client = build_emby_client_from_config(
                &registry,
                loaded_config.as_ref(),
                &services.credentials,
            );
            emby_state.set_client(emby_client).await;
        }
    }
}
