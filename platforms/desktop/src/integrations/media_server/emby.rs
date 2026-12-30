use serde_json::Value;
use std::path::Path;
use std::time::Duration;

use super::common::{
    check_plugin_response_body_helper, download_audio_stream_common, fetch_additional_parts_common,
    fetch_item_streams_common, fetch_items_common, fetch_libraries_common, normalize_server_url,
    parse_admin_user_id, parse_login_response, validate_item_id,
};
use super::traits::MediaServerClient;
use super::types::{
    MediaServerError, MediaServerInfo, MediaServerItemListResult, MediaServerLibrary,
    MediaServerLoginResult, MediaServerMediaItem, MediaServerProfile, MediaServerStreamInfo,
    MediaServerSubtitleUploadPayload, MediaServerType, MediaSortOrder,
};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Mutex;

const ADMIN_USER_CACHE_TTL: Duration = Duration::from_secs(300);
const ADMIN_USER_NEGATIVE_CACHE_TTL: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
struct CachedAdminUserId {
    value: Option<String>,
    expires_at: Instant,
}

#[derive(Clone, Debug)]
pub struct EmbyClient {
    http: crate::platform::network::ProxyAwareHttpClient,
    profile: MediaServerProfile,
    base_url: String,
    cached_admin_user_id: Arc<Mutex<Option<CachedAdminUserId>>>,
}

impl EmbyClient {
    pub fn new(mut profile: MediaServerProfile) -> Result<Self, MediaServerError> {
        profile.server_url = profile.server_url.trim().to_string();
        profile.api_key = profile.api_key.trim().to_string();
        let base_url = normalize_server_url(&profile.server_url);
        if base_url.is_empty() {
            return Err(MediaServerError::Network(
                "Server URL cannot be empty".to_string(),
            ));
        }

        let http = crate::platform::network::ProxyAwareHttpClient::build(
            profile.allow_invalid_certs,
            "Sona-Desktop/1.0",
            Duration::from_secs(10),
            Duration::from_secs(30),
        )
        .map_err(MediaServerError::Network)?;

        Ok(Self {
            http,
            profile,
            base_url,
            cached_admin_user_id: Arc::new(Mutex::new(None)),
        })
    }

    fn http_client(&self) -> Result<reqwest::Client, MediaServerError> {
        self.http.get().map_err(MediaServerError::Network)
    }

    pub async fn authenticate_by_name(
        server_url: &str,
        username: &str,
        password: &str,
        allow_invalid_certs: bool,
    ) -> Result<MediaServerLoginResult, MediaServerError> {
        let clean_url = normalize_server_url(server_url);
        if clean_url.is_empty() {
            return Err(MediaServerError::Network(
                "Server URL cannot be empty".to_string(),
            ));
        }
        let trimmed_user = username.trim();
        if trimmed_user.is_empty() {
            return Err(MediaServerError::InvalidConfig(
                "Username cannot be empty".into(),
            ));
        }

        let mut builder = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .user_agent("Sona-Desktop/1.0");
        if allow_invalid_certs {
            builder = builder.danger_accept_invalid_certs(true);
        }
        let proxy_cfg = sona_core::network::global_network_proxy_config();
        let builder = sona_core::apply_network_proxy_to_reqwest_builder!(builder, &proxy_cfg)
            .map_err(|e| {
                MediaServerError::Network(sona_core::network::sanitize_proxy_error_text(
                    &e, &proxy_cfg,
                ))
            })?;
        let client = builder.build().map_err(|e| {
            MediaServerError::Network(sona_core::network::sanitize_proxy_error_text(
                &e.to_string(),
                &proxy_cfg,
            ))
        })?;

        let auth_url = format!("{}/Users/AuthenticateByName", clean_url);
        let auth_header = "MediaBrowser Client=\"Sona\", Device=\"Desktop\", DeviceId=\"sona-desktop\", Version=\"1.0\"";

        let body = serde_json::json!({
            "Username": trimmed_user,
            "Pw": password,
        });

        let resp = client
            .post(&auth_url)
            .header("X-Emby-Authorization", auth_header)
            .header("Content-Type", "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|e| {
                MediaServerError::Network(sona_core::network::sanitize_global_proxy_error_text(
                    &e.without_url().to_string(),
                ))
            })?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return Err(MediaServerError::Unauthorized);
        }

        if !status.is_success() {
            let body_text = resp.text().await.unwrap_or_default();
            let msg = if body_text.trim().is_empty() {
                format!("Login failed: HTTP {}", status)
            } else {
                format!("Login failed: HTTP {} - {}", status, body_text.trim())
            };
            return Err(MediaServerError::ServerError(msg));
        }

        let json: Value = resp
            .json()
            .await
            .map_err(|e| MediaServerError::ServerError(format!("Invalid login response: {e}")))?;

        parse_login_response(&json, trimmed_user)
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    fn url(&self, endpoint: &str) -> String {
        let clean_endpoint = endpoint.trim_start_matches('/');
        format!("{}/{}", self.base_url, clean_endpoint)
    }

    fn apply_auth(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        req.header("X-Emby-Token", &self.profile.api_key)
    }

    fn build_auth_header(&self, admin_id: Option<&str>) -> String {
        let mut header = format!(
            "MediaBrowser Client=\"Sona\", Device=\"Desktop\", DeviceId=\"sona-desktop\", Version=\"1.0\", Token=\"{}\"",
            self.profile.api_key
        );
        if let Some(id) = admin_id {
            header.push_str(&format!(", UserId=\"{id}\""));
        }
        header
    }

    pub async fn discover_admin_user_id(&self) -> Option<String> {
        let client = self.http_client().ok()?;
        let users_url = self.url("/Users");
        let req = self.apply_auth(
            client
                .get(&users_url)
                .query(&[("api_key", &self.profile.api_key)]),
        );

        let resp = req.send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }

        let json: Value = resp.json().await.ok()?;
        parse_admin_user_id(&json)
    }

    pub async fn resolve_admin_user_id(&self) -> Option<String> {
        if let Some(id) = &self.profile.admin_user_id {
            let trimmed = id.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        let mut guard = self.cached_admin_user_id.lock().await;
        if let Some(entry) = guard.as_ref()
            && entry.expires_at > Instant::now()
        {
            return entry.value.clone();
        }
        let discovered = self.discover_admin_user_id().await;
        let ttl = if discovered.is_some() {
            ADMIN_USER_CACHE_TTL
        } else {
            ADMIN_USER_NEGATIVE_CACHE_TTL
        };
        *guard = Some(CachedAdminUserId {
            value: discovered.clone(),
            expires_at: Instant::now() + ttl,
        });
        discovered
    }

    async fn invalidate_cached_admin_user_id(&self, expected: Option<&str>) {
        let mut guard = self.cached_admin_user_id.lock().await;
        if guard
            .as_ref()
            .is_some_and(|entry| entry.value.as_deref() == expected)
        {
            *guard = None;
        }
    }
}

pub(crate) fn is_subtitle_manager_plugin(plugin: &Value) -> bool {
    const TARGET_PLUGIN_ID: &str = "944151cb-7308-487b-8023-3e5c352bc545";
    const TARGET_CONFIG_FILE: &str = "Emby.SubtitleManager.xml";

    let id_val = plugin.get("Id").or_else(|| plugin.get("id"));
    if let Some(id) = id_val.and_then(|v| v.as_str())
        && id.eq_ignore_ascii_case(TARGET_PLUGIN_ID)
    {
        return true;
    }

    let name_val = plugin.get("Name").or_else(|| plugin.get("name"));
    if let Some(name) = name_val.and_then(|v| v.as_str()) {
        let lower = name.trim().to_ascii_lowercase();
        if lower.contains("subtitlemanager")
            || lower.contains("subtitle manager")
            || name.contains("字幕管理")
        {
            return true;
        }
    }

    let cfg_val = plugin
        .get("ConfigurationFileName")
        .or_else(|| plugin.get("configurationFileName"));
    if let Some(cfg) = cfg_val.and_then(|v| v.as_str())
        && cfg.eq_ignore_ascii_case(TARGET_CONFIG_FILE)
    {
        return true;
    }

    false
}

pub(crate) fn has_subtitle_manager_plugin_in_list(plugins_json: &Value) -> bool {
    if let Some(array) = plugins_json.as_array() {
        array.iter().any(is_subtitle_manager_plugin)
    } else {
        false
    }
}

#[async_trait::async_trait]
impl MediaServerClient for EmbyClient {
    fn profile(&self) -> &MediaServerProfile {
        &self.profile
    }

    async fn test_connection(&self) -> Result<MediaServerInfo, MediaServerError> {
        let client = self.http_client()?;
        let system_info_url = self.url("/System/Info");
        let plugins_url = self.url("/Plugins");
        let sys_req = self.apply_auth(
            client
                .get(&system_info_url)
                .query(&[("api_key", &self.profile.api_key)]),
        );
        let plugins_req = self.apply_auth(
            client
                .get(&plugins_url)
                .query(&[("api_key", &self.profile.api_key)]),
        );

        let sys_fut = sys_req.send();
        let plugins_fut = plugins_req.send();
        tokio::pin!(sys_fut);
        tokio::pin!(plugins_fut);

        // Fail fast if /System/Info errors or returns 401/403 instead of waiting for /Plugins.
        let mut plugins_res: Option<Result<reqwest::Response, reqwest::Error>> = None;
        let sys_res = loop {
            tokio::select! {
                res = &mut sys_fut => break res,
                res = &mut plugins_fut, if plugins_res.is_none() => {
                    plugins_res = Some(res);
                }
            }
        };

        let resp = sys_res.map_err(|e| {
            MediaServerError::Network(sona_core::network::sanitize_global_proxy_error_text(
                &e.without_url().to_string(),
            ))
        })?;

        if resp.status() == reqwest::StatusCode::UNAUTHORIZED
            || resp.status() == reqwest::StatusCode::FORBIDDEN
        {
            return Err(MediaServerError::Unauthorized);
        }

        if !resp.status().is_success() {
            return Err(MediaServerError::ServerError(format!(
                "Failed to query system info: HTTP {}",
                resp.status()
            )));
        }

        let json: Value = resp
            .json()
            .await
            .map_err(|e| MediaServerError::ServerError(format!("Invalid system info JSON: {e}")))?;

        let plugins_res = match plugins_res {
            Some(res) => res,
            None => plugins_fut.await,
        };

        let id = json
            .get("Id")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        let server_name = json
            .get("ServerName")
            .and_then(|v| v.as_str())
            .unwrap_or("Emby Server")
            .to_string();
        let version = json
            .get("Version")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();

        let has_subtitle_manager_plugin = match plugins_res {
            Ok(resp) if resp.status().is_success() => match resp.json::<Value>().await {
                Ok(json) => has_subtitle_manager_plugin_in_list(&json),
                Err(_) => false,
            },
            _ => false,
        };

        let admin_user_id = self.resolve_admin_user_id().await;
        Ok(MediaServerInfo {
            id,
            server_name,
            version,
            has_subtitle_manager_plugin,
            admin_user_id,
            username: self.profile.username.clone(),
            server_type: MediaServerType::Emby,
        })
    }

    async fn get_libraries(&self) -> Result<Vec<MediaServerLibrary>, MediaServerError> {
        let client = self.http_client()?;
        let user_id = self.resolve_admin_user_id().await;
        let res = fetch_libraries_common(
            &client,
            &self.base_url,
            &self.profile.api_key,
            user_id.as_deref(),
            None,
        )
        .await;
        if matches!(res, Err(MediaServerError::Unauthorized))
            && self
                .profile
                .admin_user_id
                .as_deref()
                .is_none_or(|s| s.trim().is_empty())
        {
            self.invalidate_cached_admin_user_id(user_id.as_deref())
                .await;
        }
        res
    }

    async fn get_items(
        &self,
        parent_id: Option<&str>,
        search_term: Option<&str>,
        limit: u32,
        start_index: u32,
        sort_order: MediaSortOrder,
    ) -> Result<MediaServerItemListResult, MediaServerError> {
        let client = self.http_client()?;
        let user_id = self.resolve_admin_user_id().await;
        let res = fetch_items_common(
            &client,
            &self.base_url,
            &self.profile.api_key,
            user_id.as_deref(),
            None,
            parent_id,
            search_term,
            limit,
            start_index,
            sort_order,
        )
        .await;
        if matches!(res, Err(MediaServerError::Unauthorized))
            && self
                .profile
                .admin_user_id
                .as_deref()
                .is_none_or(|s| s.trim().is_empty())
        {
            self.invalidate_cached_admin_user_id(user_id.as_deref())
                .await;
        }
        res
    }

    async fn get_additional_parts(
        &self,
        item_id: &str,
    ) -> Result<Vec<MediaServerMediaItem>, MediaServerError> {
        let client = self.http_client()?;
        let user_id = self.resolve_admin_user_id().await;
        fetch_additional_parts_common(
            &client,
            &self.base_url,
            &self.profile.api_key,
            user_id.as_deref(),
            None,
            item_id,
        )
        .await
    }

    async fn get_item_streams(
        &self,
        item_id: &str,
    ) -> Result<Vec<MediaServerStreamInfo>, MediaServerError> {
        let client = self.http_client()?;
        let configured_user_id = self
            .profile
            .admin_user_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let initial = fetch_item_streams_common(
            &client,
            &self.base_url,
            &self.profile.api_key,
            item_id,
            configured_user_id,
            None,
        )
        .await;
        match initial {
            Ok(streams) if !streams.is_empty() => return Ok(streams),
            Err(MediaServerError::Unauthorized) => return Err(MediaServerError::Unauthorized),
            Ok(_) if configured_user_id.is_some() => return Ok(Vec::new()),
            _ => {}
        }
        let user_id = self.resolve_admin_user_id().await;
        if let Some(uid) = user_id
            .as_deref()
            .filter(|uid| Some(*uid) != configured_user_id)
        {
            return fetch_item_streams_common(
                &client,
                &self.base_url,
                &self.profile.api_key,
                item_id,
                Some(uid),
                None,
            )
            .await;
        }
        initial
    }

    async fn download_audio_stream(
        &self,
        item_id: &str,
        stream_index: Option<i32>,
        destination_path: &Path,
    ) -> Result<u64, MediaServerError> {
        let client = self.http_client()?;
        download_audio_stream_common(
            &client,
            &self.base_url,
            &self.profile.api_key,
            item_id,
            stream_index,
            destination_path,
        )
        .await
    }

    async fn upload_subtitle(
        &self,
        payload: &MediaServerSubtitleUploadPayload,
    ) -> Result<(), MediaServerError> {
        let clean_id = validate_item_id(&payload.item_id)?;
        let url = self.url("/SubtitleManager/Upload");
        let forced_str = payload.is_forced.to_string();
        let admin_id_opt = self.resolve_admin_user_id().await;

        let mut query = vec![
            ("ItemId", clean_id),
            ("Language", payload.language.as_str()),
            ("Format", payload.format.as_str()),
            ("IsForced", forced_str.as_str()),
            ("api_key", self.profile.api_key.as_str()),
        ];
        if let Some(admin_id) = &admin_id_opt {
            query.push(("UserId", admin_id.as_str()));
        }

        let client = self.http_client()?;
        let auth_header = self.build_auth_header(admin_id_opt.as_deref());
        let request = self
            .apply_auth(
                client
                    .post(&url)
                    .query(&query)
                    .header("Content-Type", "text/plain; charset=utf-8")
                    .body(payload.content.clone().into_bytes()),
            )
            .header("X-Emby-Authorization", auth_header);
        let resp = request.send().await.map_err(|e| {
            MediaServerError::Network(sona_core::network::sanitize_global_proxy_error_text(
                &e.without_url().to_string(),
            ))
        })?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return Err(MediaServerError::Unauthorized);
        }

        if status == reqwest::StatusCode::NOT_FOUND {
            return Err(MediaServerError::PluginMissing);
        }

        if status == reqwest::StatusCode::CONFLICT {
            return Err(MediaServerError::DuplicateSubtitle);
        }

        let body_text = resp.text().await.map_err(|e| {
            MediaServerError::Network(sona_core::network::sanitize_global_proxy_error_text(
                &e.without_url().to_string(),
            ))
        })?;

        if !status.is_success() {
            check_plugin_response_body_helper(&body_text)?;
            let msg = if body_text.trim().is_empty() {
                format!("Failed to upload subtitle: HTTP {}", status)
            } else {
                format!(
                    "Failed to upload subtitle: HTTP {} - {}",
                    status,
                    body_text.trim()
                )
            };
            return Err(MediaServerError::ServerError(msg));
        }

        check_plugin_response_body_helper(&body_text)?;
        Ok(())
    }

    async fn delete_subtitle(
        &self,
        item_id: &str,
        subtitle_index: i32,
    ) -> Result<(), MediaServerError> {
        if subtitle_index < 0 {
            return Err(MediaServerError::InvalidConfig(
                "Subtitle index cannot be negative".into(),
            ));
        }
        let clean_id = validate_item_id(item_id)?;
        let url = self.url("/SubtitleManager/DeleteSubtitle");
        let idx_str = subtitle_index.to_string();
        let admin_id_opt = self.resolve_admin_user_id().await;

        let mut query = vec![
            ("ItemId", clean_id),
            ("SubtitleIndex", idx_str.as_str()),
            ("api_key", self.profile.api_key.as_str()),
        ];
        if let Some(admin_id) = &admin_id_opt {
            query.push(("UserId", admin_id.as_str()));
        }

        let client = self.http_client()?;
        let auth_header = self.build_auth_header(admin_id_opt.as_deref());
        let req = self
            .apply_auth(client.post(&url).query(&query))
            .header("X-Emby-Authorization", auth_header);
        let resp = req.send().await.map_err(|e| {
            MediaServerError::Network(sona_core::network::sanitize_global_proxy_error_text(
                &e.without_url().to_string(),
            ))
        })?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return Err(MediaServerError::Unauthorized);
        }

        if status == reqwest::StatusCode::NOT_FOUND {
            return Err(MediaServerError::PluginMissing);
        }

        let body_text = resp.text().await.map_err(|e| {
            MediaServerError::Network(sona_core::network::sanitize_global_proxy_error_text(
                &e.without_url().to_string(),
            ))
        })?;

        if !status.is_success() {
            check_plugin_response_body_helper(&body_text)?;
            let msg = if body_text.trim().is_empty() {
                format!("Failed to delete subtitle: HTTP {}", status)
            } else {
                format!(
                    "Failed to delete subtitle: HTTP {} - {}",
                    status,
                    body_text.trim()
                )
            };
            return Err(MediaServerError::ServerError(msg));
        }

        check_plugin_response_body_helper(&body_text)?;
        Ok(())
    }

    async fn refresh_item_metadata(&self, item_id: &str) -> Result<(), MediaServerError> {
        let client = self.http_client()?;
        let clean_id = validate_item_id(item_id)?;
        let url = self.url(&format!("/Items/{clean_id}/Refresh"));
        let req = self.apply_auth(
            client
                .post(&url)
                .query(&[("api_key", &self.profile.api_key)]),
        );

        let resp = req.send().await.map_err(|e| {
            MediaServerError::Network(sona_core::network::sanitize_global_proxy_error_text(
                &e.without_url().to_string(),
            ))
        })?;

        if resp.status() == reqwest::StatusCode::UNAUTHORIZED
            || resp.status() == reqwest::StatusCode::FORBIDDEN
        {
            return Err(MediaServerError::Unauthorized);
        }

        if !resp.status().is_success() {
            return Err(MediaServerError::ServerError(format!(
                "Failed to refresh item metadata: HTTP {}",
                resp.status()
            )));
        }
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let item_url = self.url("/Items");
        let poll_req = self.apply_auth(client.get(&item_url).query(&[
            ("Ids", clean_id),
            ("Fields", "MediaStreams"),
            ("api_key", &self.profile.api_key),
        ]));
        let _ = poll_req.send().await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_emby_client_upload_and_delete_endpoints() {
        let profile = MediaServerProfile {
            id: "emby-1".to_string(),
            name: "Test Emby".to_string(),
            server_type: MediaServerType::Emby,
            server_url: "http://localhost:8096".to_string(),
            api_key: "test_key".to_string(),
            username: Some("admin".to_string()),
            admin_user_id: Some("user123".to_string()),
            allow_invalid_certs: false,
            stream_mode: Default::default(),
            created_at: 1000,
            updated_at: 1000,
        };
        let client = EmbyClient::new(profile).unwrap();
        assert_eq!(
            client.url("/SubtitleManager/Upload"),
            "http://localhost:8096/SubtitleManager/Upload"
        );
        assert_eq!(
            client.url("/SubtitleManager/DeleteSubtitle"),
            "http://localhost:8096/SubtitleManager/DeleteSubtitle"
        );
    }

    #[test]
    fn test_is_subtitle_manager_plugin_variants() {
        assert!(is_subtitle_manager_plugin(
            &serde_json::json!({ "Name": "Emby.SubtitleManager v1.2" })
        ));
        assert!(is_subtitle_manager_plugin(
            &serde_json::json!({ "Name": "字幕管理插件" })
        ));
        assert!(!is_subtitle_manager_plugin(
            &serde_json::json!({ "Name": "Fanart" })
        ));
    }

    #[tokio::test]
    async fn test_resolve_admin_user_id_caches_successful_lookup() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = Arc::clone(&hits);
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = vec![0u8; 2048];
                let _ = socket.read(&mut buf).await;
                hits_clone.fetch_add(1, Ordering::SeqCst);
                let body = r#"[{"Id":"cached-admin","Policy":{"IsAdministrator":true}}]"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        let profile = MediaServerProfile {
            id: "emby-cache".to_string(),
            name: "Test Emby".to_string(),
            server_type: MediaServerType::Emby,
            server_url: format!("http://127.0.0.1:{}", addr.port()),
            api_key: "test_key".to_string(),
            username: None,
            admin_user_id: None,
            allow_invalid_certs: false,
            stream_mode: Default::default(),
            created_at: 1000,
            updated_at: 1000,
        };
        let client = EmbyClient::new(profile).unwrap();
        assert_eq!(
            client.resolve_admin_user_id().await.as_deref(),
            Some("cached-admin")
        );
        assert_eq!(
            client.resolve_admin_user_id().await.as_deref(),
            Some("cached-admin")
        );
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        server.abort();
    }

    #[tokio::test]
    async fn test_connection_fails_fast_on_system_info_401_while_plugins_hangs() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let conn_tasks = Arc::new(tokio::sync::Mutex::new(Vec::new()));
        let conn_tasks_clone = Arc::clone(&conn_tasks);
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let task = tokio::spawn(async move {
                    let mut buf = vec![0u8; 2048];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if req.starts_with("GET /System/Info") {
                        let resp = "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n";
                        let _ = socket.write_all(resp.as_bytes()).await;
                        let _ = socket.shutdown().await;
                    } else {
                        // Simulate a hung /Plugins endpoint.
                        tokio::time::sleep(Duration::from_secs(10)).await;
                    }
                });
                conn_tasks_clone.lock().await.push(task);
            }
        });

        let profile = MediaServerProfile {
            id: "emby-fast-fail".to_string(),
            name: "Fast Fail Emby".to_string(),
            server_type: MediaServerType::Emby,
            server_url: format!("http://127.0.0.1:{}", addr.port()),
            api_key: "bad_key".to_string(),
            username: None,
            admin_user_id: None,
            allow_invalid_certs: false,
            stream_mode: Default::default(),
            created_at: 1000,
            updated_at: 1000,
        };
        let client = EmbyClient::new(profile).unwrap();
        let err = tokio::time::timeout(Duration::from_secs(3), client.test_connection())
            .await
            .expect("test_connection should fail fast instead of waiting for /Plugins")
            .unwrap_err();
        assert!(matches!(err, MediaServerError::Unauthorized));
        server.abort();
        for task in conn_tasks.lock().await.drain(..) {
            task.abort();
        }
    }

    #[tokio::test]
    async fn test_resolve_admin_user_id_negative_caches_and_invalidates_on_unauthorized() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let users_hits = Arc::new(AtomicUsize::new(0));
        let users_hits_clone = Arc::clone(&users_hits);
        let views_hits = Arc::new(AtomicUsize::new(0));
        let views_hits_clone = Arc::clone(&views_hits);

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let users_hits = Arc::clone(&users_hits_clone);
                let views_hits = Arc::clone(&views_hits_clone);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 2048];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if req.starts_with("GET /Users?") || req.starts_with("GET /Users ") {
                        let hit = users_hits.fetch_add(1, Ordering::SeqCst);
                        let body = if hit == 0 {
                            // First lookup finds no users (negative cache test).
                            "[]"
                        } else {
                            r#"[{"Id":"admin-after-invalidate","Policy":{"IsAdministrator":true}}]"#
                        };
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = socket.write_all(resp.as_bytes()).await;
                    } else if req.starts_with("GET /Users/admin-after-invalidate/Views") {
                        let hit = views_hits.fetch_add(1, Ordering::SeqCst);
                        let resp = if hit == 0 {
                            "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n".to_string()
                        } else {
                            let body = r#"{"Items":[{"Id":"lib-1","Name":"Movies"}]}"#;
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                                body.len()
                            )
                        };
                        let _ = socket.write_all(resp.as_bytes()).await;
                    } else {
                        let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
                        let _ = socket.write_all(resp.as_bytes()).await;
                    }
                    let _ = socket.shutdown().await;
                });
            }
        });

        let profile = MediaServerProfile {
            id: "emby-neg-cache".to_string(),
            name: "Neg Cache Emby".to_string(),
            server_type: MediaServerType::Emby,
            server_url: format!("http://127.0.0.1:{}", addr.port()),
            api_key: "test_key".to_string(),
            username: None,
            admin_user_id: None,
            allow_invalid_certs: false,
            stream_mode: Default::default(),
            created_at: 1000,
            updated_at: 1000,
        };
        let client = EmbyClient::new(profile).unwrap();

        // Negative cache avoids repeating /Users immediately.
        assert_eq!(client.resolve_admin_user_id().await, None);
        assert_eq!(client.resolve_admin_user_id().await, None);
        assert_eq!(users_hits.load(Ordering::SeqCst), 1);

        // Explicit invalidation allows re-fetching and discovering the admin user.
        client.invalidate_cached_admin_user_id(None).await;
        assert_eq!(
            client.resolve_admin_user_id().await.as_deref(),
            Some("admin-after-invalidate")
        );
        assert_eq!(users_hits.load(Ordering::SeqCst), 2);

        // Stale invalidation for a different user ID must NOT evict the current cached ID.
        client
            .invalidate_cached_admin_user_id(Some("stale-other-admin"))
            .await;
        assert_eq!(
            client.resolve_admin_user_id().await.as_deref(),
            Some("admin-after-invalidate")
        );
        assert_eq!(users_hits.load(Ordering::SeqCst), 2);

        // Unauthorized from get_libraries invalidates cache so next call re-resolves /Users.
        let err = client.get_libraries().await.unwrap_err();
        assert!(matches!(err, MediaServerError::Unauthorized));
        let libs = client.get_libraries().await.unwrap();
        assert_eq!(libs.len(), 1);
        assert_eq!(users_hits.load(Ordering::SeqCst), 3);

        server.abort();
    }
}
