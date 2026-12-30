#[cfg(test)]
use serde_json::Value;
use std::path::Path;

use super::types::{
    EmbyConnectionConfig, EmbyError, EmbyItemListResult, EmbyLibrary, EmbyLoginResult,
    EmbyMediaItem, EmbyServerInfo, EmbyStreamInfo, SubtitleUploadPayload,
};
use crate::integrations::media_server::emby::EmbyClient as SharedEmbyClient;
#[cfg(test)]
use crate::integrations::media_server::emby::{
    has_subtitle_manager_plugin_in_list, is_subtitle_manager_plugin,
};
use crate::integrations::media_server::{
    MediaServerClient, MediaServerError, MediaServerMediaItem, MediaServerProfile,
    MediaServerStreamInfo, MediaServerSubtitleUploadPayload, MediaServerType, MediaSortOrder,
};
#[cfg(test)]
use crate::integrations::media_server::{
    check_plugin_response_body_helper, parse_admin_user_id, parse_login_response as shared_login,
    validate_item_id,
};

fn from_media_server_error(err: MediaServerError) -> EmbyError {
    match err {
        MediaServerError::Network(msg) => EmbyError::Network(msg),
        MediaServerError::Unauthorized => EmbyError::Unauthorized,
        MediaServerError::PluginMissing => EmbyError::PluginMissing,
        MediaServerError::DuplicateSubtitle => EmbyError::DuplicateSubtitle,
        MediaServerError::ServerError(msg) => EmbyError::ServerError(msg),
        MediaServerError::Io(msg) => EmbyError::Io(msg),
        MediaServerError::InvalidConfig(msg) => EmbyError::InvalidConfig(msg),
        MediaServerError::ServerNotFound(id) => {
            EmbyError::InvalidConfig(format!("Media server profile '{id}' not found"))
        }
    }
}

fn to_profile(config: &EmbyConnectionConfig) -> MediaServerProfile {
    MediaServerProfile {
        id: "default-emby".to_string(),
        name: "Emby Server".to_string(),
        server_type: MediaServerType::Emby,
        server_url: config.server_url.clone(),
        api_key: config.api_key.clone(),
        username: config.username.clone(),
        admin_user_id: config.admin_user_id.clone(),
        allow_invalid_certs: config.allow_invalid_certs,
        stream_mode: Default::default(),
        created_at: 0,
        updated_at: 0,
    }
}

fn from_stream_info(stream: MediaServerStreamInfo) -> EmbyStreamInfo {
    EmbyStreamInfo {
        index: stream.index,
        stream_type: stream.stream_type,
        language: stream.language,
        display_title: stream.display_title,
        codec: stream.codec,
        is_external: stream.is_external,
        is_forced: stream.is_forced,
        is_default: stream.is_default,
    }
}

fn from_media_item(item: MediaServerMediaItem) -> EmbyMediaItem {
    EmbyMediaItem {
        id: item.id,
        name: item.name,
        series_id: item.series_id,
        season_id: item.season_id,
        series_name: item.series_name,
        season_name: item.season_name,
        season_index: item.season_index,
        episode_index: item.episode_index,
        runtime_ticks: item.runtime_ticks,
        date_created: item.date_created,
        media_streams: item
            .media_streams
            .into_iter()
            .map(from_stream_info)
            .collect(),
        has_chinese_subtitles: item.has_chinese_subtitles,
        has_embedded_chinese: item.has_embedded_chinese,
        item_type: item.item_type,
        media_source_id: item.media_source_id,
        container: item.container,
        part_count: item.part_count,
    }
}

/// Legacy Emby client facade delegating directly to the shared `media_server::emby::EmbyClient`.
#[derive(Clone, Debug)]
pub struct EmbyClient {
    inner: SharedEmbyClient,
    config: EmbyConnectionConfig,
}

impl EmbyClient {
    pub fn new(mut config: EmbyConnectionConfig) -> Result<Self, EmbyError> {
        config.server_url = config.server_url.trim().to_string();
        config.api_key = config.api_key.trim().to_string();
        let inner = SharedEmbyClient::new(to_profile(&config)).map_err(from_media_server_error)?;
        Ok(Self { inner, config })
    }

    pub async fn authenticate_by_name(
        server_url: &str,
        username: &str,
        password: &str,
        allow_invalid_certs: bool,
    ) -> Result<EmbyLoginResult, EmbyError> {
        let res = SharedEmbyClient::authenticate_by_name(
            server_url,
            username,
            password,
            allow_invalid_certs,
        )
        .await
        .map_err(from_media_server_error)?;
        Ok(EmbyLoginResult {
            access_token: res.access_token,
            user_id: res.user_id,
            user_name: res.user_name,
            is_admin: res.is_admin,
        })
    }

    pub fn config(&self) -> &EmbyConnectionConfig {
        &self.config
    }

    pub fn base_url(&self) -> &str {
        self.inner.base_url()
    }

    #[cfg(test)]
    fn url(&self, endpoint: &str) -> String {
        let clean_endpoint = endpoint.trim_start_matches('/');
        format!("{}/{}", self.base_url(), clean_endpoint)
    }

    #[cfg(test)]
    fn validate_item_id(item_id: &str) -> Result<&str, EmbyError> {
        validate_item_id(item_id).map_err(from_media_server_error)
    }

    #[cfg(test)]
    fn build_auth_header(&self, admin_id: Option<&str>) -> String {
        let mut header = format!(
            "MediaBrowser Client=\"Sona\", Device=\"Desktop\", DeviceId=\"sona-desktop\", Version=\"1.0\", Token=\"{}\"",
            self.config.api_key
        );
        if let Some(id) = admin_id {
            header.push_str(&format!(", UserId=\"{id}\""));
        }
        header
    }

    pub async fn test_connection(&self) -> Result<EmbyServerInfo, EmbyError> {
        let info = self
            .inner
            .test_connection()
            .await
            .map_err(from_media_server_error)?;
        Ok(EmbyServerInfo {
            id: info.id,
            server_name: info.server_name,
            version: info.version,
            has_subtitle_manager_plugin: info.has_subtitle_manager_plugin,
            admin_user_id: info.admin_user_id,
            username: info.username,
        })
    }

    pub async fn discover_admin_user_id(&self) -> Option<String> {
        self.inner.discover_admin_user_id().await
    }

    pub async fn resolve_admin_user_id(&self) -> Option<String> {
        self.inner.resolve_admin_user_id().await
    }

    pub async fn get_libraries(&self) -> Result<Vec<EmbyLibrary>, EmbyError> {
        let libs = self
            .inner
            .get_libraries()
            .await
            .map_err(from_media_server_error)?;
        Ok(libs
            .into_iter()
            .map(|lib| EmbyLibrary {
                id: lib.id,
                name: lib.name,
                collection_type: lib.collection_type,
            })
            .collect())
    }

    pub async fn get_items(
        &self,
        parent_id: Option<&str>,
        search_term: Option<&str>,
        start_index: u32,
        limit: u32,
        sort_order: MediaSortOrder,
    ) -> Result<EmbyItemListResult, EmbyError> {
        let res = self
            .inner
            .get_items(parent_id, search_term, limit, start_index, sort_order)
            .await
            .map_err(from_media_server_error)?;
        Ok(EmbyItemListResult {
            items: res.items.into_iter().map(from_media_item).collect(),
            total_record_count: res.total_record_count,
        })
    }

    pub async fn get_additional_parts(
        &self,
        item_id: &str,
    ) -> Result<Vec<EmbyMediaItem>, EmbyError> {
        let parts = self
            .inner
            .get_additional_parts(item_id)
            .await
            .map_err(from_media_server_error)?;
        Ok(parts.into_iter().map(from_media_item).collect())
    }

    pub async fn get_item_streams(&self, item_id: &str) -> Result<Vec<EmbyStreamInfo>, EmbyError> {
        let streams = self
            .inner
            .get_item_streams(item_id)
            .await
            .map_err(from_media_server_error)?;
        Ok(streams.into_iter().map(from_stream_info).collect())
    }

    pub async fn download_audio_stream(
        &self,
        item_id: &str,
        stream_index: Option<i32>,
        destination_path: &Path,
    ) -> Result<u64, EmbyError> {
        self.inner
            .download_audio_stream(item_id, stream_index, destination_path)
            .await
            .map_err(from_media_server_error)
    }

    pub async fn delete_subtitle(
        &self,
        item_id: &str,
        subtitle_index: i32,
    ) -> Result<(), EmbyError> {
        self.inner
            .delete_subtitle(item_id, subtitle_index)
            .await
            .map_err(from_media_server_error)
    }

    pub async fn upload_subtitle(&self, req: &SubtitleUploadPayload) -> Result<(), EmbyError> {
        let payload = MediaServerSubtitleUploadPayload {
            item_id: req.item_id.clone(),
            language: req.language.clone(),
            format: req.format.clone(),
            is_forced: req.is_forced,
            content: req.content.clone(),
        };
        self.inner
            .upload_subtitle(&payload)
            .await
            .map_err(from_media_server_error)
    }

    pub async fn refresh_item_metadata(&self, item_id: &str) -> Result<(), EmbyError> {
        self.inner
            .refresh_item_metadata(item_id)
            .await
            .map_err(from_media_server_error)
    }
}

#[cfg(test)]
pub(crate) fn check_plugin_response_body(body_text: &str) -> Result<(), EmbyError> {
    check_plugin_response_body_helper(body_text).map_err(from_media_server_error)
}

#[cfg(test)]
pub(crate) fn map_plugin_response_status(
    status: reqwest::StatusCode,
    body_text: Option<&str>,
) -> Result<(), EmbyError> {
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(EmbyError::Unauthorized);
    }
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(EmbyError::PluginMissing);
    }
    if status == reqwest::StatusCode::CONFLICT {
        return Err(EmbyError::DuplicateSubtitle);
    }
    if !status.is_success() {
        return Err(EmbyError::ServerError(format!("HTTP {status}")));
    }
    if let Some(body) = body_text {
        check_plugin_response_body(body)?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn parse_login_response(
    json: &Value,
    fallback_user: &str,
) -> Result<EmbyLoginResult, EmbyError> {
    let res = shared_login(json, fallback_user).map_err(from_media_server_error)?;
    Ok(EmbyLoginResult {
        access_token: res.access_token,
        user_id: res.user_id,
        user_name: res.user_name,
        is_admin: res.is_admin,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_emby_client_new() {
        let config = EmbyConnectionConfig {
            server_url: "http://192.168.1.100:8096/emby/".into(),
            api_key: "test_key".into(),
            username: None,
            allow_invalid_certs: true,
            admin_user_id: None,
        };
        let client = EmbyClient::new(config).unwrap();
        assert_eq!(client.base_url(), "http://192.168.1.100:8096/emby");
        assert_eq!(
            client.url("/System/Info"),
            "http://192.168.1.100:8096/emby/System/Info"
        );
    }

    #[test]
    fn test_parse_login_response() {
        let admin_json = serde_json::json!({
            "AccessToken": "admin_access_token_abc",
            "User": {
                "Id": "admin_guid_123",
                "Name": "emby_admin",
                "Policy": {
                    "IsAdministrator": true
                }
            }
        });
        let res = parse_login_response(&admin_json, "fallback").unwrap();
        assert_eq!(res.access_token, "admin_access_token_abc");
        assert_eq!(res.user_id, "admin_guid_123");
        assert_eq!(res.user_name, "emby_admin");
        assert!(res.is_admin);

        let non_admin_json = serde_json::json!({
            "AccessToken": "user_token_xyz",
            "User": {
                "Id": "user_guid_456",
                "Name": "regular_user",
                "Policy": {
                    "IsAdministrator": false
                }
            }
        });
        let res_non_admin = parse_login_response(&non_admin_json, "fallback").unwrap();
        assert!(!res_non_admin.is_admin);

        let invalid_json = serde_json::json!({ "Error": "Unauthorized" });
        assert!(parse_login_response(&invalid_json, "fallback").is_err());
    }

    #[test]
    fn test_build_auth_header() {
        let config = EmbyConnectionConfig {
            server_url: "http://192.168.1.100:8096".into(),
            api_key: "secret_token_123".into(),
            username: None,
            allow_invalid_certs: false,
            admin_user_id: None,
        };
        let client = EmbyClient::new(config).unwrap();
        let header_with_admin = client.build_auth_header(Some("admin_guid_456"));
        assert!(header_with_admin.contains("Token=\"secret_token_123\""));
        assert!(header_with_admin.contains("UserId=\"admin_guid_456\""));

        let header_without_admin = client.build_auth_header(None);
        assert!(header_without_admin.contains("Token=\"secret_token_123\""));
        assert!(!header_without_admin.contains("UserId"));
    }

    #[test]
    fn test_emby_client_empty_url() {
        let config = EmbyConnectionConfig {
            server_url: "   ".into(),
            api_key: "test_key".into(),
            username: None,
            allow_invalid_certs: false,
            admin_user_id: None,
        };
        let res = EmbyClient::new(config);
        assert!(matches!(res, Err(EmbyError::Network(_))));
    }

    #[test]
    fn test_plugin_missing_classification() {
        assert_eq!(
            map_plugin_response_status(reqwest::StatusCode::NOT_FOUND, None),
            Err(EmbyError::PluginMissing)
        );
        assert_eq!(
            map_plugin_response_status(reqwest::StatusCode::UNAUTHORIZED, None),
            Err(EmbyError::Unauthorized)
        );
        assert_eq!(
            map_plugin_response_status(reqwest::StatusCode::CONFLICT, None),
            Err(EmbyError::DuplicateSubtitle)
        );
        assert_eq!(
            map_plugin_response_status(
                reqwest::StatusCode::OK,
                Some(r#"{"Success":false,"Message":"Duplicate subtitle already exists"}"#)
            ),
            Err(EmbyError::DuplicateSubtitle)
        );
        assert_eq!(
            map_plugin_response_status(
                reqwest::StatusCode::OK,
                Some(r#"{"Success":false,"Message":"该字幕已存在"}"#)
            ),
            Err(EmbyError::DuplicateSubtitle)
        );
        assert_eq!(
            map_plugin_response_status(
                reqwest::StatusCode::OK,
                Some(r#"{"Success":false,"Message":"Subtitle already exists for item"}"#)
            ),
            Err(EmbyError::DuplicateSubtitle)
        );
        assert_eq!(
            map_plugin_response_status(
                reqwest::StatusCode::OK,
                Some(r#"{"Success":false,"Message":"字幕文件重复"}"#)
            ),
            Err(EmbyError::DuplicateSubtitle)
        );
        assert_eq!(
            map_plugin_response_status(
                reqwest::StatusCode::OK,
                Some(r#"{"Success":false,"Message":"字幕は既に存在します"}"#)
            ),
            Err(EmbyError::DuplicateSubtitle)
        );
        assert_eq!(
            map_plugin_response_status(
                reqwest::StatusCode::OK,
                Some(r#"{"Success":false,"Message":"重複する字幕です"}"#)
            ),
            Err(EmbyError::DuplicateSubtitle)
        );
        assert_eq!(
            map_plugin_response_status(
                reqwest::StatusCode::OK,
                Some(r#"{"Success":false,"Message":"자막이 이미 있습니다"}"#)
            ),
            Err(EmbyError::DuplicateSubtitle)
        );
        assert_eq!(
            map_plugin_response_status(
                reqwest::StatusCode::OK,
                Some(r#"{"Success":false,"Message":"중복된 자막 파일"}"#)
            ),
            Err(EmbyError::DuplicateSubtitle)
        );
        assert_eq!(
            map_plugin_response_status(
                reqwest::StatusCode::OK,
                Some(r#"{"Success":false,"Message":"Internal error occurred"}"#)
            ),
            Err(EmbyError::ServerError("Internal error occurred".into()))
        );
        assert_eq!(
            map_plugin_response_status(reqwest::StatusCode::OK, Some(r#"{"Success":true}"#)),
            Ok(())
        );
    }

    #[test]
    fn test_emby_error_display() {
        assert_eq!(
            EmbyError::PluginMissing.to_string(),
            "Emby.SubtitleManager plugin is not installed on the server"
        );
        assert_eq!(
            EmbyError::Unauthorized.to_string(),
            "Unauthorized: Invalid API key or insufficient permissions"
        );
        assert_eq!(
            EmbyError::DuplicateSubtitle.to_string(),
            "Duplicate subtitle already exists"
        );
    }

    #[test]
    fn test_validate_item_id() {
        assert_eq!(EmbyClient::validate_item_id("12345").unwrap(), "12345");
        assert_eq!(
            EmbyClient::validate_item_id("item-abc_123").unwrap(),
            "item-abc_123"
        );
        assert!(EmbyClient::validate_item_id("").is_err());
        assert!(EmbyClient::validate_item_id("  ").is_err());
        assert!(EmbyClient::validate_item_id("../etc/passwd").is_err());
        assert!(EmbyClient::validate_item_id("item/123").is_err());
        assert!(EmbyClient::validate_item_id("item?query=1").is_err());
    }

    #[test]
    fn test_is_subtitle_manager_plugin_helpers() {
        let json = serde_json::json!({
            "Id": "944151CB-7308-487B-8023-3E5C352BC545",
            "Name": "Custom Subtitle Extension",
            "ConfigurationFileName": "other.xml"
        });
        assert!(is_subtitle_manager_plugin(&json));
        assert!(has_subtitle_manager_plugin_in_list(&serde_json::json!([
            { "Id": "11111111-1111-1111-1111-111111111111", "Name": "Other" },
            json
        ])));
        assert!(!has_subtitle_manager_plugin_in_list(&serde_json::json!([
            { "Id": "11111111-1111-1111-1111-111111111111", "Name": "Other" }
        ])));
    }

    #[test]
    fn test_parse_admin_user_id() {
        let users = serde_json::json!([
            { "Id": "user_normal", "Policy": { "IsAdministrator": false } },
            { "Id": "admin_uuid_123", "Policy": { "IsAdministrator": true } }
        ]);
        assert_eq!(
            parse_admin_user_id(&users),
            Some("admin_uuid_123".to_string())
        );
    }

    #[test]
    fn test_emby_media_item_media_source_fields() {
        let json = serde_json::json!({
            "id": "125717",
            "name": "Test Movie",
            "mediaSourceId": "mediasource_125717",
            "container": "mkv",
            "partCount": 2,
            "hasChineseSubtitles": false,
            "hasEmbeddedChinese": false,
            "mediaStreams": []
        });
        let item: EmbyMediaItem = serde_json::from_value(json).unwrap();
        assert_eq!(item.id, "125717");
        assert_eq!(item.media_source_id, Some("mediasource_125717".to_string()));
        assert_eq!(item.container, Some("mkv".to_string()));
        assert_eq!(item.part_count, Some(2));
    }
}
