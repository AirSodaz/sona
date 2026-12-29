use async_trait::async_trait;
use parking_lot::RwLock;
use reqwest::header::{ETAG, IF_MATCH, IF_NONE_MATCH};
use reqwest::{Client, Method, StatusCode};
use roxmltree::{Document, Node};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sona_core::sync::{
    Bytes, SyncChildPrefixList, SyncConditionalGetResult, SyncDeleteResult, SyncError,
    SyncListPage, SyncObject, SyncObjectKey, SyncObjectMetadata, SyncObjectPrefix, SyncObjectStore,
    SyncObjectStoreCapabilities, SyncProviderDescriptor, SyncProviderRateLimitHint, SyncPutResult,
};
use sona_sync::{SyncProvider, SyncProviderFactory};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};
use url::Url;

const PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<propfind xmlns="DAV:">
  <prop>
    <getetag />
    <getcontentlength />
    <getlastmodified />
    <resourcetype />
  </prop>
</propfind>"#;
const LIST_PAGE_SIZE: usize = 1_000;
const LIST_CACHE_TTL: Duration = Duration::from_secs(60);
const MAX_LIST_CACHE_ENTRIES: usize = 8;
const MAX_OBJECT_BYTES: usize = 72 * 1024 * 1024;
const MAX_RATE_LIMIT_RETRIES: usize = 2;
const WEBDAV_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const WEBDAV_READ_TIMEOUT: Duration = Duration::from_secs(20);
const WEBDAV_REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const WEBDAV_POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(20);
const WEBDAV_TCP_KEEPALIVE: Duration = Duration::from_secs(15);
const CONDITIONAL_CREATE_UNKNOWN: u8 = 0;
const CONDITIONAL_CREATE_SUPPORTED: u8 = 1;
const CONDITIONAL_CREATE_UNSUPPORTED: u8 = 2;
const ETAG_QUOTING_AUTO: u8 = 0;
const ETAG_QUOTING_QUOTED: u8 = 1;
const ETAG_QUOTING_RAW: u8 = 2;

#[derive(Clone)]
struct CachedListSnapshot {
    prefix: String,
    objects: Vec<SyncObjectMetadata>,
    next_offset: usize,
    created_at: Instant,
}

fn retry_delay(response: &reqwest::Response, attempt: usize) -> Duration {
    if let Some(header_value) = response.headers().get("Retry-After")
        && let Ok(header_str) = header_value.to_str()
        && let Ok(seconds) = header_str.trim().parse::<u64>()
    {
        Duration::from_secs(seconds.clamp(1, 5))
    } else {
        match attempt {
            0 => Duration::from_millis(500),
            _ => Duration::from_millis(1500),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WebDavSyncProviderFactory;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedWebDavConfig {
    server_url: String,
    remote_root: String,
    username: String,
}

#[async_trait]
impl SyncProviderFactory for WebDavSyncProviderFactory {
    fn provider_id(&self) -> &str {
        "webdav"
    }

    fn credential_secret_key(&self, vault_id: &str) -> String {
        format!("webdav-password:{vault_id}")
    }

    async fn prepare(&self, configuration: Value) -> Result<SyncProvider, SyncError> {
        let config: WebDavObjectStoreConfig =
            serde_json::from_value(configuration).map_err(provider_configuration_error)?;
        build_provider(config)
    }

    async fn restore(
        &self,
        persisted_configuration: Value,
        credential: Vec<u8>,
    ) -> Result<SyncProvider, SyncError> {
        let persisted: PersistedWebDavConfig = serde_json::from_value(persisted_configuration)
            .map_err(provider_configuration_error)?;
        let password = String::from_utf8(credential)
            .map_err(|_| store_error("WebDAV provider credential must be valid UTF-8."))?;
        build_provider(WebDavObjectStoreConfig {
            server_url: persisted.server_url,
            remote_root: persisted.remote_root,
            username: persisted.username,
            password,
        })
    }
}

fn build_provider(config: WebDavObjectStoreConfig) -> Result<SyncProvider, SyncError> {
    let config = WebDavObjectStoreConfig::new(
        &config.server_url,
        &config.remote_root,
        &config.username,
        &config.password,
    )?;
    let persisted_configuration = serde_json::to_value(PersistedWebDavConfig {
        server_url: config.server_url.clone(),
        remote_root: config.remote_root.clone(),
        username: config.username.clone(),
    })
    .map_err(provider_configuration_error)?;
    let credential = config.password.as_bytes().to_vec();
    let store = Arc::new(WebDavObjectStore::new(config)?);
    Ok(SyncProvider {
        descriptor: SyncProviderDescriptor {
            id: "webdav".to_string(),
            display_name: "WebDAV".to_string(),
        },
        store,
        persisted_configuration,
        credential,
    })
}

fn provider_configuration_error(error: impl std::fmt::Display) -> SyncError {
    store_error(format!("WebDAV provider configuration is invalid: {error}"))
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavObjectStoreConfig {
    pub server_url: String,
    pub remote_root: String,
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for WebDavObjectStoreConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WebDavObjectStoreConfig")
            .field("server_url", &self.server_url)
            .field("remote_root", &self.remote_root)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .finish()
    }
}

impl WebDavObjectStoreConfig {
    pub fn new(
        server_url: impl AsRef<str>,
        remote_root: impl AsRef<str>,
        username: impl AsRef<str>,
        password: impl AsRef<str>,
    ) -> Result<Self, SyncError> {
        let server_url = parse_server_url(server_url.as_ref())?.to_string();
        let username = required(username.as_ref(), "WebDAV username")?;
        let password = required(password.as_ref(), "WebDAV password")?;
        Ok(Self {
            server_url,
            remote_root: remote_root.as_ref().trim().to_string(),
            username,
            password,
        })
    }
}

#[derive(Clone)]
pub struct WebDavObjectStore {
    config: WebDavObjectStoreConfig,
    client_cache: Arc<RwLock<Option<(u64, Client)>>>,
    fixed_client: Option<Client>,
    server_url: Url,
    root_url: Url,
    known_collections: Arc<RwLock<HashSet<String>>>,
    list_cache: Arc<parking_lot::Mutex<HashMap<String, CachedListSnapshot>>>,
    conditional_create_support: Arc<AtomicU8>,
    etag_quoting: Arc<AtomicU8>,
}

impl WebDavObjectStore {
    fn build_client(server_url: &Url, root_url: &Url) -> Result<Client, SyncError> {
        let builder = Client::builder()
            .user_agent("Sona/1.0")
            .connect_timeout(WEBDAV_CONNECT_TIMEOUT)
            .read_timeout(WEBDAV_READ_TIMEOUT)
            .timeout(WEBDAV_REQUEST_TIMEOUT)
            .pool_idle_timeout(WEBDAV_POOL_IDLE_TIMEOUT)
            .tcp_keepalive(WEBDAV_TCP_KEEPALIVE)
            .https_only(server_url.scheme() == "https")
            .redirect(webdav_redirect_policy(server_url.clone(), root_url.clone()));
        let proxy_cfg = sona_core::network::global_network_proxy_config();
        let builder = sona_core::apply_network_proxy_to_reqwest_builder!(builder, &proxy_cfg)
            .map_err(|error| {
                store_error(format!(
                    "Failed to configure WebDAV proxy: {}",
                    sona_core::network::sanitize_proxy_error_text(&error, &proxy_cfg)
                ))
            })?;
        builder.build().map_err(|error| {
            store_error(format!(
                "Failed to create WebDAV client: {}",
                sona_core::network::sanitize_proxy_error_text(&error.to_string(), &proxy_cfg)
            ))
        })
    }

    fn client(&self) -> Result<Client, SyncError> {
        if let Some(client) = &self.fixed_client {
            return Ok(client.clone());
        }
        let generation = sona_core::network::network_proxy_generation();
        if let Some((cached_gen, client)) = self.client_cache.read().as_ref()
            && *cached_gen == generation
        {
            return Ok(client.clone());
        }
        let rebuilt = Self::build_client(&self.server_url, &self.root_url)?;
        if sona_core::network::network_proxy_generation() == generation {
            *self.client_cache.write() = Some((generation, rebuilt.clone()));
        }
        Ok(rebuilt)
    }

    pub fn new(config: WebDavObjectStoreConfig) -> Result<Self, SyncError> {
        let config = WebDavObjectStoreConfig::new(
            &config.server_url,
            &config.remote_root,
            &config.username,
            &config.password,
        )?;
        let server_url = parse_server_url(&config.server_url)?;
        let root_url = build_collection_url(server_url.as_str(), &config.remote_root)?;
        let generation = sona_core::network::network_proxy_generation();
        let client = Self::build_client(&server_url, &root_url)?;
        Ok(Self {
            config,
            client_cache: Arc::new(RwLock::new(Some((generation, client)))),
            fixed_client: None,
            server_url,
            root_url,
            known_collections: Arc::new(RwLock::new(HashSet::new())),
            list_cache: Arc::new(parking_lot::Mutex::new(HashMap::new())),
            conditional_create_support: Arc::new(AtomicU8::new(CONDITIONAL_CREATE_UNKNOWN)),
            etag_quoting: Arc::new(AtomicU8::new(ETAG_QUOTING_AUTO)),
        })
    }

    fn is_known_collection(&self, url: &Url) -> bool {
        self.known_collections.read().contains(url.as_str())
    }

    fn mark_known_collection(&self, url: &Url) {
        self.known_collections.write().insert(url.to_string());
    }

    fn evict_known_collection_and_ancestors(&self, url: &Url) {
        let mut current = url.clone();
        let mut lock = self.known_collections.write();
        loop {
            lock.remove(current.as_str());
            if current == self.server_url {
                break;
            }
            let previous = current.as_str().to_owned();
            {
                let Ok(mut segments) = current.path_segments_mut() else {
                    break;
                };
                segments.pop_if_empty();
                segments.pop();
                segments.push("");
            }
            if current.as_str() == previous {
                break;
            }
        }
    }

    async fn propfind(&self, url: Url, depth: &str) -> Result<reqwest::Response, SyncError> {
        let client = self.client()?;
        let mut attempts = 0;
        loop {
            let response = client
                .request(webdav_method(b"PROPFIND")?, url.clone())
                .basic_auth(&self.config.username, Some(&self.config.password))
                .header("Depth", depth)
                .header("Content-Type", "application/xml; charset=utf-8")
                .body(PROPFIND_BODY)
                .send()
                .await
                .map_err(|error| {
                    store_error(format!(
                        "WebDAV PROPFIND failed: {}",
                        sona_core::network::sanitize_global_proxy_error_text(
                            &error.without_url().to_string()
                        )
                    ))
                })?;
            self.validate_response_url(response.url())?;
            if (response.status() == StatusCode::TOO_MANY_REQUESTS
                || response.status() == StatusCode::SERVICE_UNAVAILABLE)
                && attempts < MAX_RATE_LIMIT_RETRIES
            {
                let delay = retry_delay(&response, attempts);
                attempts += 1;
                tokio::time::sleep(delay).await;
                continue;
            }
            return Ok(response);
        }
    }

    async fn probe_collection(&self, url: Url) -> Result<bool, SyncError> {
        let endpoint_str = sona_core::runtime::logging::redacted_endpoint(url.as_str());
        let response = self.propfind(url, "0").await?;
        match response.status() {
            StatusCode::OK | StatusCode::MULTI_STATUS => Ok(true),
            StatusCode::NOT_FOUND => Ok(false),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                log::warn!(
                    "[SyncWebDAV] Authentication failed at {endpoint_str}: HTTP {}",
                    response.status()
                );
                Err(auth_error(format!(
                    "WebDAV authentication failed with status {}.",
                    response.status()
                )))
            }
            status => {
                log::warn!("[SyncWebDAV] Collection probe failed at {endpoint_str}: HTTP {status}");
                Err(store_error(format!(
                    "WebDAV collection probe failed with status {status}."
                )))
            }
        }
    }

    async fn ensure_collection(&self, collection_url: &Url) -> Result<(), SyncError> {
        ensure_url_within_root_or_server(collection_url, &self.server_url, &self.root_url)?;
        if self.is_known_collection(collection_url) {
            return Ok(());
        }
        if self.probe_collection(collection_url.clone()).await? {
            self.mark_known_collection(collection_url);
            return Ok(());
        }

        let server_segments = path_segments(&self.server_url)?;
        let target_segments = path_segments(collection_url)?;
        if target_segments.len() < server_segments.len()
            || target_segments[..server_segments.len()] != server_segments
        {
            return Err(store_error(
                "WebDAV collection is outside the configured server root.",
            ));
        }
        let mut current = self.server_url.clone();
        for segment in &target_segments[server_segments.len()..] {
            append_segment(&mut current, segment, true)?;
            if self.is_known_collection(&current) {
                continue;
            }
            if self.probe_collection(current.clone()).await? {
                self.mark_known_collection(&current);
                continue;
            }
            let client = self.client()?;
            let mut attempts = 0;
            let response = loop {
                let response = client
                    .request(webdav_method(b"MKCOL")?, current.clone())
                    .basic_auth(&self.config.username, Some(&self.config.password))
                    .send()
                    .await
                    .map_err(|error| {
                        store_error(format!(
                            "WebDAV MKCOL failed: {}",
                            sona_core::network::sanitize_global_proxy_error_text(
                                &error.without_url().to_string()
                            )
                        ))
                    })?;
                self.validate_response_url(response.url())?;
                if (response.status() == StatusCode::TOO_MANY_REQUESTS
                    || response.status() == StatusCode::SERVICE_UNAVAILABLE)
                    && attempts < MAX_RATE_LIMIT_RETRIES
                {
                    let delay = retry_delay(&response, attempts);
                    attempts += 1;
                    tokio::time::sleep(delay).await;
                    continue;
                }
                break response;
            };
            match response.status() {
                StatusCode::CREATED
                | StatusCode::OK
                | StatusCode::NO_CONTENT
                | StatusCode::METHOD_NOT_ALLOWED => {
                    self.mark_known_collection(&current);
                }
                _ => {
                    self.evict_known_collection_and_ancestors(&current);
                    return Err(webdav_response_error("MKCOL", &response));
                }
            }
        }
        self.mark_known_collection(collection_url);
        Ok(())
    }

    async fn ensure_parent_collection(&self, key: &SyncObjectKey) -> Result<(), SyncError> {
        let parent = self.parent_collection_url(key)?;
        self.ensure_collection(&parent).await
    }

    fn parent_collection_url(&self, key: &SyncObjectKey) -> Result<Url, SyncError> {
        let mut parent = build_object_url(&self.root_url, key)?;
        {
            let mut segments = parent.path_segments_mut().map_err(|_| {
                store_error("WebDAV object URL cannot be used as a collection base.")
            })?;
            segments.pop();
            segments.push("");
        }
        Ok(parent)
    }

    async fn propfind_object_metadata(
        &self,
        key: &SyncObjectKey,
    ) -> Result<Option<SyncObjectMetadata>, SyncError> {
        let response = self.propfind(self.parent_collection_url(key)?, "1").await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !matches!(response.status(), StatusCode::OK | StatusCode::MULTI_STATUS) {
            return Err(webdav_response_error("object metadata lookup", &response));
        }
        let body = response.text().await.map_err(|error| {
            store_error(format!("Failed to read WebDAV metadata response: {error}"))
        })?;
        Ok(parse_propfind_objects(&body, &self.root_url)?
            .into_iter()
            .find(|entry| !entry.is_collection && entry.relative_path == key.as_str())
            .map(|entry| SyncObjectMetadata {
                key: key.clone(),
                etag: entry.etag,
                size: entry.size,
                modified_at: entry.modified_at,
            }))
    }

    fn validate_response_url(&self, url: &Url) -> Result<(), SyncError> {
        validate_webdav_url(url, "WebDAV response URL")?;
        ensure_same_origin(url, &self.server_url)?;
        let root_path = self.root_url.path();
        if url.path() != root_path.trim_end_matches('/') && !url.path().starts_with(root_path) {
            return Err(store_error(
                "WebDAV response URL is outside the configured remote root.",
            ));
        }
        Ok(())
    }

    async fn list_all(
        &self,
        prefix: &SyncObjectPrefix,
    ) -> Result<(Vec<SyncObjectMetadata>, Option<u64>), SyncError> {
        let mut start_url = if prefix.as_str().is_empty() {
            self.root_url.clone()
        } else {
            let key = SyncObjectKey::parse(prefix.as_str())?;
            build_object_url(&self.root_url, &key)?
        };
        ensure_trailing_slash(&mut start_url);
        let mut queue = VecDeque::from([start_url.clone()]);
        let mut visited = BTreeSet::new();
        let mut objects = Vec::new();
        let mut server_time_ms = None;
        while !queue.is_empty() {
            let mut batch = Vec::new();
            while batch.len() < 4
                && let Some(collection_url) = queue.pop_front()
            {
                if visited.insert(collection_url.to_string()) {
                    batch.push(collection_url);
                }
            }
            if batch.is_empty() {
                continue;
            }
            let responses = futures_util::future::join_all(batch.into_iter().map(
                |collection_url| async move {
                    let response = self.propfind(collection_url.clone(), "1").await?;
                    Ok::<_, SyncError>((collection_url, response))
                },
            ))
            .await;

            for item in responses {
                let (collection_url, response) = item?;
                if server_time_ms.is_none() {
                    server_time_ms = parse_server_date_ms(&response);
                }
                if response.status() == StatusCode::NOT_FOUND {
                    if collection_url == start_url {
                        return Ok((Vec::new(), server_time_ms));
                    }
                    continue;
                }
                if !matches!(response.status(), StatusCode::OK | StatusCode::MULTI_STATUS) {
                    return Err(webdav_response_error("listing", &response));
                }
                self.mark_known_collection(&collection_url);
                let body = response.text().await.map_err(|error| {
                    store_error(format!("Failed to read WebDAV listing response: {error}"))
                })?;
                for entry in parse_propfind_objects(&body, &self.root_url)? {
                    if !entry.relative_path.starts_with(prefix.as_str()) {
                        continue;
                    }
                    if entry.is_collection {
                        let key = SyncObjectKey::parse(entry.relative_path)?;
                        let mut url = build_object_url(&self.root_url, &key)?;
                        ensure_trailing_slash(&mut url);
                        self.mark_known_collection(&url);
                        queue.push_back(url);
                    } else {
                        objects.push(SyncObjectMetadata {
                            key: SyncObjectKey::parse(entry.relative_path)?,
                            etag: entry.etag,
                            size: entry.size,
                            modified_at: entry.modified_at,
                        });
                    }
                }
            }
        }
        objects.sort_by(|left, right| left.key.cmp(&right.key));
        objects.dedup_by(|left, right| left.key == right.key);
        Ok((objects, server_time_ms))
    }
}

#[async_trait]
impl SyncObjectStore for WebDavObjectStore {
    async fn probe(&self) -> Result<SyncObjectStoreCapabilities, SyncError> {
        log::info!(
            "[SyncWebDAV] Probing server capabilities at {}",
            sona_core::runtime::logging::redacted_endpoint(self.root_url.as_str())
        );
        self.ensure_collection(&self.root_url).await?;
        let key = SyncObjectKey::parse(format!(".sona-sync-probe/{}", uuid::Uuid::new_v4()))?;
        self.ensure_parent_collection(&key).await?;
        let created = self
            .put(
                &key,
                Some((IF_NONE_MATCH, "*")),
                Bytes::from_static(b"probe-a"),
            )
            .await?;
        let created_etag = match created {
            SyncPutResult::Created { etag: Some(etag) } => etag,
            SyncPutResult::Created { etag: None } => {
                let _ = self.delete(&key, None).await;
                return Err(store_error(
                    "WebDAV server must return ETag values for sync objects.",
                ));
            }
            _ => return Err(store_error("WebDAV sync probe object already exists.")),
        };
        let result = async {
            let (expected_probe_bytes, active_etag) = match self
                .put(
                    &key,
                    Some((IF_NONE_MATCH, "*")),
                    Bytes::from_static(b"probe-conflict"),
                )
                .await?
            {
                SyncPutResult::AlreadyExists { .. } | SyncPutResult::Conflict { .. } => {
                    self.conditional_create_support
                        .store(CONDITIONAL_CREATE_SUPPORTED, Ordering::Relaxed);
                    (b"probe-a".as_slice(), created_etag)
                }
                SyncPutResult::Created { etag } => {
                    self.conditional_create_support
                        .store(CONDITIONAL_CREATE_UNSUPPORTED, Ordering::Relaxed);
                    log::warn!(
                        "[SyncWebDAV] Server at {} does not enforce If-None-Match: *; falling back to pre-flight existence check for conditional creation.",
                        sona_core::runtime::logging::redacted_endpoint(self.root_url.as_str())
                    );
                    let updated_etag = etag.ok_or_else(|| {
                        store_error("WebDAV server must return ETag values for sync objects.")
                    })?;
                    (b"probe-conflict".as_slice(), updated_etag)
                }
            };
            let object = self
                .get(&key)
                .await?
                .ok_or_else(|| store_error("WebDAV sync probe object could not be read."))?;
            if object.bytes.as_ref() != expected_probe_bytes {
                return Err(store_error(
                    "WebDAV sync probe object changed after upload.",
                ));
            }
            match self
                .compare_and_swap(
                    &key,
                    Some("\"sona-wrong-etag-probe\""),
                    Bytes::from_static(b"probe-wrong"),
                )
                .await?
            {
                SyncPutResult::Conflict { .. } | SyncPutResult::AlreadyExists { .. } => {}
                SyncPutResult::Created { .. } => {
                    return Err(store_error(
                        "WebDAV server does not enforce conditional update (If-Match).",
                    ));
                }
            }
            let updated = self
                .compare_and_swap(&key, Some(&active_etag), Bytes::from_static(b"probe-b"))
                .await?;
            let updated_etag = match updated {
                SyncPutResult::Created { etag: Some(etag) } => etag,
                _ => return Err(store_error("WebDAV conditional update is unsupported.")),
            };
            match self.delete(&key, Some(&updated_etag)).await? {
                SyncDeleteResult::Deleted => Ok(SyncObjectStoreCapabilities {
                    conditional_create: true,
                    compare_and_swap: true,
                    delete: true,
                }),
                _ => Err(store_error("WebDAV conditional delete is unsupported.")),
            }
        }
        .await;
        if result.is_err() {
            let _ = self.delete(&key, None).await;
        }
        result
    }

    async fn list(
        &self,
        prefix: &SyncObjectPrefix,
        continuation: Option<&str>,
    ) -> Result<SyncListPage, SyncError> {
        if let Some(token) = continuation {
            let mut cache = self.list_cache.lock();
            let now = Instant::now();
            cache.retain(|_, entry| now.duration_since(entry.created_at) < LIST_CACHE_TTL);
            let Some(mut snapshot) = cache.remove(token) else {
                return Err(store_error(
                    "WebDAV continuation token is invalid or expired.",
                ));
            };
            if snapshot.prefix != prefix.as_str() {
                return Err(store_error(
                    "WebDAV continuation token does not match the requested prefix.",
                ));
            }
            let start = snapshot.next_offset;
            if start >= snapshot.objects.len() {
                return Ok(SyncListPage {
                    objects: Vec::new(),
                    continuation: None,
                    server_time_ms: None,
                });
            }
            let end = start
                .saturating_add(LIST_PAGE_SIZE)
                .min(snapshot.objects.len());
            let page_objects = snapshot.objects[start..end].to_vec();
            let next_token = if end < snapshot.objects.len() {
                snapshot.next_offset = end;
                let next_id = token.to_string();
                cache.insert(next_id.clone(), snapshot);
                Some(next_id)
            } else {
                None
            };
            return Ok(SyncListPage {
                objects: page_objects,
                continuation: next_token,
                server_time_ms: None,
            });
        }

        let (objects, server_time_ms) = self.list_all(prefix).await?;
        if objects.len() <= LIST_PAGE_SIZE {
            return Ok(SyncListPage {
                objects,
                continuation: None,
                server_time_ms,
            });
        }
        let page_objects = objects[..LIST_PAGE_SIZE].to_vec();
        let token = uuid::Uuid::new_v4().to_string();
        let mut cache = self.list_cache.lock();
        let now = Instant::now();
        cache.retain(|_, entry| now.duration_since(entry.created_at) < LIST_CACHE_TTL);
        if cache.len() >= MAX_LIST_CACHE_ENTRIES
            && let Some(oldest_key) = cache
                .iter()
                .min_by_key(|(_, entry)| entry.created_at)
                .map(|(k, _)| k.clone())
        {
            cache.remove(&oldest_key);
        }
        cache.insert(
            token.clone(),
            CachedListSnapshot {
                prefix: prefix.as_str().to_string(),
                objects,
                next_offset: LIST_PAGE_SIZE,
                created_at: now,
            },
        );
        Ok(SyncListPage {
            objects: page_objects,
            continuation: Some(token),
            server_time_ms,
        })
    }

    async fn list_child_prefixes(
        &self,
        prefix: &SyncObjectPrefix,
    ) -> Result<SyncChildPrefixList, SyncError> {
        let mut start_url = if prefix.as_str().is_empty() {
            self.root_url.clone()
        } else {
            let key = SyncObjectKey::parse(prefix.as_str())?;
            build_object_url(&self.root_url, &key)?
        };
        ensure_trailing_slash(&mut start_url);
        let response = self.propfind(start_url.clone(), "1").await?;
        let server_time_ms = parse_server_date_ms(&response);
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(SyncChildPrefixList {
                prefixes: Vec::new(),
                server_time_ms,
            });
        }
        if !matches!(response.status(), StatusCode::OK | StatusCode::MULTI_STATUS) {
            return Err(webdav_response_error("shallow listing", &response));
        }
        self.mark_known_collection(&start_url);
        let body = response.text().await.map_err(|error| {
            store_error(format!("Failed to read WebDAV listing response: {error}"))
        })?;
        let prefix_str = prefix.as_str().trim_end_matches('/');
        let mut children = BTreeSet::new();
        for entry in parse_propfind_objects(&body, &self.root_url)? {
            if !entry.is_collection {
                continue;
            }
            let rest = if prefix_str.is_empty() {
                entry.relative_path.as_str()
            } else if let Some(stripped) = entry
                .relative_path
                .strip_prefix(prefix_str)
                .and_then(|s| s.strip_prefix('/'))
            {
                stripped
            } else {
                continue;
            };
            if !rest.is_empty() && !rest.contains('/') {
                children.insert(rest.to_string());
            }
        }
        Ok(SyncChildPrefixList {
            prefixes: children.into_iter().collect(),
            server_time_ms,
        })
    }

    async fn head(&self, key: &SyncObjectKey) -> Result<Option<SyncObjectMetadata>, SyncError> {
        let url = build_object_url(&self.root_url, key)?;
        let client = self.client()?;
        let mut attempts = 0;
        let response = loop {
            let response = client
                .head(url.clone())
                .basic_auth(&self.config.username, Some(&self.config.password))
                .send()
                .await
                .map_err(|error| {
                    store_error(format!(
                        "WebDAV HEAD failed: {}",
                        sona_core::network::sanitize_global_proxy_error_text(
                            &error.without_url().to_string()
                        )
                    ))
                })?;
            self.validate_response_url(response.url())?;
            if (response.status() == StatusCode::TOO_MANY_REQUESTS
                || response.status() == StatusCode::SERVICE_UNAVAILABLE)
                && attempts < MAX_RATE_LIMIT_RETRIES
            {
                let delay = retry_delay(&response, attempts);
                attempts += 1;
                tokio::time::sleep(delay).await;
                continue;
            }
            break response;
        };
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if response.status() == StatusCode::METHOD_NOT_ALLOWED {
            return self.propfind_object_metadata(key).await;
        }
        if !response.status().is_success() {
            return Err(webdav_response_error("HEAD", &response));
        }
        let mut etag = response_header(&response, ETAG);
        let mut size = response.content_length().unwrap_or(0);
        let mut modified_at = response_header(&response, reqwest::header::LAST_MODIFIED);
        if etag.is_none()
            && let Some(metadata) = self.propfind_object_metadata(key).await?
        {
            etag = metadata.etag;
            if size == 0 {
                size = metadata.size;
            }
            modified_at = modified_at.or(metadata.modified_at);
        }
        Ok(Some(SyncObjectMetadata {
            key: key.clone(),
            etag,
            size,
            modified_at,
        }))
    }

    async fn get(&self, key: &SyncObjectKey) -> Result<Option<SyncObject>, SyncError> {
        match self.get_if_modified(key, None).await? {
            SyncConditionalGetResult::Found(object) => Ok(Some(object)),
            SyncConditionalGetResult::NotFound | SyncConditionalGetResult::NotModified => Ok(None),
        }
    }

    async fn get_if_modified(
        &self,
        key: &SyncObjectKey,
        if_none_match: Option<&str>,
    ) -> Result<SyncConditionalGetResult, SyncError> {
        let url = build_object_url(&self.root_url, key)?;
        let client = self.client()?;
        let mut attempts = 0;
        let response = loop {
            let mut request = client
                .get(url.clone())
                .basic_auth(&self.config.username, Some(&self.config.password));
            if let Some(expected_etag) = if_none_match {
                let formatted = self.format_conditional_etag(expected_etag);
                request = request.header(IF_NONE_MATCH, formatted);
            }
            let response = request.send().await.map_err(|error| {
                store_error(format!(
                    "WebDAV GET failed: {}",
                    sona_core::network::sanitize_global_proxy_error_text(
                        &error.without_url().to_string()
                    )
                ))
            })?;
            self.validate_response_url(response.url())?;
            if (response.status() == StatusCode::TOO_MANY_REQUESTS
                || response.status() == StatusCode::SERVICE_UNAVAILABLE)
                && attempts < MAX_RATE_LIMIT_RETRIES
            {
                let delay = retry_delay(&response, attempts);
                attempts += 1;
                tokio::time::sleep(delay).await;
                continue;
            }
            break response;
        };
        if response.status() == StatusCode::NOT_MODIFIED {
            return Ok(SyncConditionalGetResult::NotModified);
        }
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(SyncConditionalGetResult::NotFound);
        }
        if !response.status().is_success() {
            return Err(webdav_response_error("GET", &response));
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_OBJECT_BYTES as u64)
        {
            return Err(store_error(
                "WebDAV object exceeds the supported size limit.",
            ));
        }
        let mut etag = response_header(&response, ETAG);
        let mut modified_at = response_header(&response, reqwest::header::LAST_MODIFIED);
        let bytes = response
            .bytes()
            .await
            .map_err(|error| store_error(format!("Failed to read WebDAV object: {error}")))?;
        if bytes.len() > MAX_OBJECT_BYTES {
            return Err(store_error(
                "WebDAV object exceeds the supported size limit.",
            ));
        }
        if etag.is_none()
            && let Some(metadata) = self.propfind_object_metadata(key).await?
        {
            etag = metadata.etag;
            modified_at = modified_at.or(metadata.modified_at);
        }
        Ok(SyncConditionalGetResult::Found(SyncObject {
            metadata: SyncObjectMetadata {
                key: key.clone(),
                etag,
                size: bytes.len() as u64,
                modified_at,
            },
            bytes,
        }))
    }

    fn rate_limit_hint(&self) -> SyncProviderRateLimitHint {
        let host = self
            .server_url
            .host_str()
            .unwrap_or("")
            .to_ascii_lowercase();
        if host == "jianguoyun.com" || host.ends_with(".jianguoyun.com") {
            SyncProviderRateLimitHint {
                min_poll_interval_ms: 120_000,
                recommended_poll_interval_ms: 300_000,
                max_concurrent_requests: 2,
            }
        } else if sona_core::runtime::network::is_local_or_lan_host_str(&host) {
            SyncProviderRateLimitHint {
                min_poll_interval_ms: 15_000,
                recommended_poll_interval_ms: 30_000,
                max_concurrent_requests: 4,
            }
        } else {
            SyncProviderRateLimitHint {
                min_poll_interval_ms: 45_000,
                recommended_poll_interval_ms: 120_000,
                max_concurrent_requests: 3,
            }
        }
    }

    async fn put_if_absent(
        &self,
        key: &SyncObjectKey,
        bytes: Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        self.ensure_parent_collection(key).await?;
        // Servers such as Jianguoyun ignore `If-None-Match: *` on PUT and silently overwrite.
        // Skip the extra HEAD only after `probe()` confirms native server enforcement.
        if self.conditional_create_support.load(Ordering::Relaxed) != CONDITIONAL_CREATE_SUPPORTED
            && let Some(existing) = self.head(key).await?
        {
            return Ok(SyncPutResult::AlreadyExists {
                etag: existing.etag,
            });
        }
        self.put(key, Some((IF_NONE_MATCH, "*")), bytes).await
    }

    async fn compare_and_swap(
        &self,
        key: &SyncObjectKey,
        expected_etag: Option<&str>,
        bytes: Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        let Some(etag) = expected_etag else {
            return self.put_if_absent(key, bytes).await;
        };
        self.ensure_parent_collection(key).await?;
        let primary = self.format_conditional_etag(etag);
        let outcome = self
            .put(key, Some((IF_MATCH, primary.as_str())), bytes.clone())
            .await?;
        if matches!(outcome, SyncPutResult::Conflict { .. })
            && self.etag_quoting.load(Ordering::Relaxed) == ETAG_QUOTING_AUTO
            && is_bare_etag(etag)
            && let Ok(Some(meta)) = self.head(key).await
            && meta.etag.as_deref() == Some(etag)
        {
            let alternate = if primary == etag {
                self.etag_quoting
                    .store(ETAG_QUOTING_QUOTED, Ordering::Relaxed);
                normalize_conditional_etag(etag)
            } else {
                self.etag_quoting.store(ETAG_QUOTING_RAW, Ordering::Relaxed);
                etag.to_string()
            };
            return self
                .put(key, Some((IF_MATCH, alternate.as_str())), bytes)
                .await;
        }
        Ok(outcome)
    }

    async fn delete(
        &self,
        key: &SyncObjectKey,
        expected_etag: Option<&str>,
    ) -> Result<SyncDeleteResult, SyncError> {
        let url = build_object_url(&self.root_url, key)?;
        let formatted_etag = expected_etag.map(|etag| self.format_conditional_etag(etag));
        let client = self.client()?;
        let mut attempts = 0;
        let response = loop {
            let mut request = client
                .delete(url.clone())
                .basic_auth(&self.config.username, Some(&self.config.password));
            if let Some(etag) = formatted_etag.as_deref() {
                request = request.header(IF_MATCH, etag);
            }
            let response = request.send().await.map_err(|error| {
                store_error(format!(
                    "WebDAV DELETE failed: {}",
                    sona_core::network::sanitize_global_proxy_error_text(
                        &error.without_url().to_string()
                    )
                ))
            })?;
            self.validate_response_url(response.url())?;
            if (response.status() == StatusCode::TOO_MANY_REQUESTS
                || response.status() == StatusCode::SERVICE_UNAVAILABLE)
                && attempts < MAX_RATE_LIMIT_RETRIES
            {
                let delay = retry_delay(&response, attempts);
                attempts += 1;
                tokio::time::sleep(delay).await;
                continue;
            }
            break response;
        };
        match response.status() {
            status if status.is_success() => Ok(SyncDeleteResult::Deleted),
            StatusCode::NOT_FOUND => Ok(SyncDeleteResult::NotFound),
            StatusCode::PRECONDITION_FAILED => Ok(SyncDeleteResult::Conflict {
                current_etag: response_header(&response, ETAG),
            }),
            _ => Err(webdav_response_error("DELETE", &response)),
        }
    }
}

impl WebDavObjectStore {
    fn format_conditional_etag(&self, etag: &str) -> String {
        match self.etag_quoting.load(Ordering::Relaxed) {
            ETAG_QUOTING_RAW => etag.to_string(),
            ETAG_QUOTING_QUOTED => normalize_conditional_etag(etag),
            _ if is_jianguoyun_host(&self.server_url) => etag.to_string(),
            _ => normalize_conditional_etag(etag),
        }
    }

    async fn put(
        &self,
        key: &SyncObjectKey,
        condition: Option<(reqwest::header::HeaderName, &str)>,
        bytes: Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        if bytes.len() > MAX_OBJECT_BYTES {
            return Err(store_error(
                "WebDAV object exceeds the supported size limit.",
            ));
        }
        let url = build_object_url(&self.root_url, key)?;
        let is_conditional_create = condition
            .as_ref()
            .is_some_and(|(name, _)| *name == IF_NONE_MATCH);
        let client = self.client()?;
        let mut attempts = 0;
        let response = loop {
            let mut request = client
                .put(url.clone())
                .basic_auth(&self.config.username, Some(&self.config.password))
                .header("Content-Type", "application/octet-stream")
                .body(bytes.clone());
            if let Some((name, value)) = condition.as_ref() {
                request = request.header(name, *value);
            }
            let response = match request.send().await {
                Ok(response) => response,
                Err(error) => {
                    return self
                        .recover_ambiguous_put(key, &bytes, is_conditional_create, error)
                        .await;
                }
            };
            self.validate_response_url(response.url())?;
            if (response.status() == StatusCode::TOO_MANY_REQUESTS
                || response.status() == StatusCode::SERVICE_UNAVAILABLE)
                && attempts < MAX_RATE_LIMIT_RETRIES
            {
                let delay = retry_delay(&response, attempts);
                attempts += 1;
                tokio::time::sleep(delay).await;
                continue;
            }
            break response;
        };
        match response.status() {
            status if status.is_success() => {
                let etag = response_header(&response, ETAG);
                if etag.is_some() {
                    return Ok(SyncPutResult::Created { etag });
                }
                if let Some(metadata) = self.propfind_object_metadata(key).await?
                    && metadata.etag.is_some()
                    && (metadata.size == 0 || metadata.size == bytes.len() as u64)
                {
                    return Ok(SyncPutResult::Created {
                        etag: metadata.etag,
                    });
                }
                let stored = self
                    .get(key)
                    .await?
                    .ok_or_else(|| store_error("WebDAV object disappeared after upload."))?;
                if stored.bytes.as_ref() != bytes.as_ref() {
                    return Err(store_error(
                        "WebDAV object differs from the bytes accepted by the server.",
                    ));
                }
                Ok(SyncPutResult::Created {
                    etag: stored.metadata.etag,
                })
            }
            StatusCode::PRECONDITION_FAILED => {
                let etag = response_header(&response, ETAG);
                if is_conditional_create {
                    Ok(SyncPutResult::AlreadyExists { etag })
                } else {
                    Ok(SyncPutResult::Conflict { current_etag: etag })
                }
            }
            status @ (StatusCode::NOT_FOUND | StatusCode::CONFLICT) => {
                if status == StatusCode::CONFLICT
                    && condition
                        .as_ref()
                        .is_some_and(|(name, _)| *name == IF_MATCH)
                    && let Ok(parent) = self.parent_collection_url(key)
                    && self.probe_collection(parent).await.unwrap_or(false)
                    && self.head(key).await.ok().flatten().is_none()
                {
                    return Ok(SyncPutResult::Conflict { current_etag: None });
                }
                if let Ok(parent) = self.parent_collection_url(key) {
                    self.evict_known_collection_and_ancestors(&parent);
                }
                Err(store_error(format!(
                    "WebDAV PUT failed with status {status}."
                )))
            }
            _ => Err(webdav_response_error("PUT", &response)),
        }
    }

    async fn recover_ambiguous_put(
        &self,
        key: &SyncObjectKey,
        expected_bytes: &[u8],
        _is_conditional_create: bool,
        put_error: reqwest::Error,
    ) -> Result<SyncPutResult, SyncError> {
        const LIGHTWEIGHT_HEAD_RECOVERY_THRESHOLD_BYTES: usize = 1024 * 1024;
        if expected_bytes.len() > LIGHTWEIGHT_HEAD_RECOVERY_THRESHOLD_BYTES
            && is_content_addressed_sync_object(key)
            && let Ok(Some(metadata)) = self.head(key).await
            && metadata.size == expected_bytes.len() as u64
            && metadata.etag.is_some()
        {
            return Ok(SyncPutResult::Created {
                etag: metadata.etag,
            });
        }
        match self.get(key).await {
            Ok(Some(object)) if object.bytes.as_ref() == expected_bytes => {
                Ok(SyncPutResult::Created {
                    etag: object.metadata.etag,
                })
            }
            Ok(Some(_)) => Err(store_error(format!(
                "WebDAV PUT response was lost and the stored object differs: {put_error}"
            ))),
            Ok(None) => Err(store_error(format!(
                "WebDAV PUT failed and the object was not created: {put_error}"
            ))),
            Err(recovery_error) => Err(store_error(format!(
                "WebDAV PUT failed and recovery could not verify the object: {put_error}; {recovery_error}"
            ))),
        }
    }
}

fn is_bare_etag(etag: &str) -> bool {
    etag != "*" && !etag.starts_with('"') && !etag.starts_with("W/\"")
}

fn is_jianguoyun_host(url: &Url) -> bool {
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    host == "jianguoyun.com" || host.ends_with(".jianguoyun.com")
}

fn normalize_conditional_etag(etag: &str) -> String {
    if !is_bare_etag(etag) {
        etag.to_string()
    } else {
        format!("\"{etag}\"")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebDavPropfindObject {
    pub relative_path: String,
    pub is_collection: bool,
    pub etag: Option<String>,
    pub size: u64,
    pub modified_at: Option<String>,
}

pub fn parse_propfind_objects(
    xml: &str,
    root_url: &Url,
) -> Result<Vec<WebDavPropfindObject>, SyncError> {
    let document = Document::parse(xml)
        .map_err(|error| store_error(format!("Failed to parse WebDAV response: {error}")))?;
    let mut entries = Vec::new();
    for response in document
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "response")
    {
        let Some(href) = descendant_text(response, "href") else {
            continue;
        };
        let resolved = root_url
            .join(&href)
            .map_err(|error| store_error(format!("Failed to resolve WebDAV href: {error}")))?;
        ensure_same_origin(&resolved, root_url)?;
        let relative_path = relative_path(root_url, &resolved)?;
        if relative_path.is_empty() {
            continue;
        }
        entries.push(WebDavPropfindObject {
            relative_path,
            is_collection: response.descendants().any(|candidate| {
                candidate.is_element() && candidate.tag_name().name() == "collection"
            }),
            etag: descendant_text(response, "getetag"),
            size: descendant_text(response, "getcontentlength")
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0),
            modified_at: descendant_text(response, "getlastmodified"),
        });
    }
    Ok(entries)
}

pub fn build_collection_url(base_url: &str, remote_root: &str) -> Result<Url, SyncError> {
    let mut url = parse_server_url(base_url)?;
    {
        let mut segments = url
            .path_segments_mut()
            .map_err(|_| store_error("WebDAV server URL cannot be used as a directory base."))?;
        segments.pop_if_empty();
        for segment in remote_root
            .split('/')
            .map(str::trim)
            .filter(|segment| !segment.is_empty())
        {
            if segment == "." || segment == ".." || segment.contains('\\') {
                return Err(store_error("WebDAV remote root is invalid."));
            }
            segments.push(segment);
        }
        segments.push("");
    }
    validate_webdav_url(&url, "WebDAV collection URL")?;
    Ok(url)
}

pub fn build_object_url(root_url: &Url, key: &SyncObjectKey) -> Result<Url, SyncError> {
    let mut url = root_url.clone();
    {
        let mut segments = url
            .path_segments_mut()
            .map_err(|_| store_error("WebDAV root URL cannot be used as an object base."))?;
        segments.pop_if_empty();
        for segment in key.as_str().split('/') {
            segments.push(segment);
        }
    }
    validate_webdav_url(&url, "WebDAV object URL")?;
    Ok(url)
}

fn parse_server_url(value: &str) -> Result<Url, SyncError> {
    let value = required(value, "WebDAV server URL")?;
    let mut url = Url::parse(&value)
        .map_err(|error| store_error(format!("WebDAV server URL is invalid: {error}")))?;
    validate_webdav_url(&url, "WebDAV server URL")?;
    ensure_trailing_slash(&mut url);
    Ok(url)
}

fn relative_path(root_url: &Url, resolved: &Url) -> Result<String, SyncError> {
    let root_path = root_url.path();
    let resolved_path = resolved.path();
    if resolved_path == root_path.trim_end_matches('/') {
        return Ok(String::new());
    }
    let Some(relative) = resolved_path.strip_prefix(root_path) else {
        return Err(store_error(
            "WebDAV response entry is outside the configured root.",
        ));
    };
    let mut decoded = Vec::new();
    for segment in relative.split('/').filter(|segment| !segment.is_empty()) {
        let value = urlencoding::decode(segment)
            .map_err(|_| store_error("WebDAV response path is not valid UTF-8."))?
            .into_owned();
        if value.is_empty()
            || value == "."
            || value == ".."
            || value.contains('/')
            || value.contains('\\')
        {
            return Err(store_error("WebDAV response path is unsafe."));
        }
        decoded.push(value);
    }
    Ok(decoded.join("/"))
}

fn path_segments(url: &Url) -> Result<Vec<String>, SyncError> {
    url.path_segments()
        .ok_or_else(|| store_error("WebDAV URL cannot be used as a directory base."))?
        .filter(|segment| !segment.is_empty())
        .map(|segment| {
            urlencoding::decode(segment)
                .map(|value| value.into_owned())
                .map_err(|_| store_error("WebDAV URL path is not valid UTF-8."))
        })
        .collect()
}

fn append_segment(url: &mut Url, segment: &str, collection: bool) -> Result<(), SyncError> {
    let mut segments = url
        .path_segments_mut()
        .map_err(|_| store_error("WebDAV URL cannot be used as a directory base."))?;
    segments.pop_if_empty();
    segments.push(segment);
    if collection {
        segments.push("");
    }
    Ok(())
}

fn ensure_trailing_slash(url: &mut Url) {
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
}

fn ensure_url_within_root_or_server(
    candidate: &Url,
    server_url: &Url,
    root_url: &Url,
) -> Result<(), SyncError> {
    ensure_same_origin(candidate, server_url)?;
    if candidate.path().starts_with(server_url.path())
        && (root_url.path().starts_with(candidate.path())
            || candidate.path().starts_with(root_url.path()))
    {
        Ok(())
    } else {
        Err(store_error(
            "WebDAV collection is outside the configured remote root.",
        ))
    }
}

fn webdav_redirect_policy(server_url: Url, root_url: Url) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= 10 {
            return attempt.error("WebDAV redirect limit exceeded.");
        }
        let candidate = attempt.url();
        if validate_webdav_url(candidate, "WebDAV redirect URL").is_err()
            || ensure_url_within_root_or_server(candidate, &server_url, &root_url).is_err()
        {
            attempt.error("WebDAV redirect target is outside the configured root.")
        } else {
            attempt.follow()
        }
    })
}

fn ensure_same_origin(candidate: &Url, expected: &Url) -> Result<(), SyncError> {
    if candidate.scheme() == expected.scheme()
        && candidate.host_str() == expected.host_str()
        && candidate.port_or_known_default() == expected.port_or_known_default()
    {
        Ok(())
    } else {
        Err(store_error("WebDAV response changed origin."))
    }
}

pub fn is_local_or_lan_host(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    sona_core::runtime::network::is_local_or_lan_host_str(host)
}

fn validate_webdav_url(url: &Url, label: &str) -> Result<(), SyncError> {
    match url.scheme() {
        "https" => Ok(()),
        "http" if is_local_or_lan_host(url) => Ok(()),
        "http" => Err(store_error(format!(
            "{label} must use https:// unless it points to a local or LAN address."
        ))),
        _ => Err(store_error(format!(
            "{label} must start with https://, or http:// for local and LAN addresses."
        ))),
    }
}

fn descendant_text(node: Node<'_, '_>, name: &str) -> Option<String> {
    node.descendants()
        .find(|candidate| candidate.is_element() && candidate.tag_name().name() == name)
        .and_then(|candidate| candidate.text())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn response_header(
    response: &reqwest::Response,
    name: reqwest::header::HeaderName,
) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned)
}

fn required(value: &str, label: &str) -> Result<String, SyncError> {
    let value = value.trim();
    if value.is_empty() {
        Err(store_error(format!("{label} is required.")))
    } else {
        Ok(value.to_string())
    }
}

fn webdav_method(value: &[u8]) -> Result<Method, SyncError> {
    Method::from_bytes(value)
        .map_err(|error| store_error(format!("Invalid WebDAV method: {error}")))
}

fn parse_server_date_ms(response: &reqwest::Response) -> Option<u64> {
    let value = response
        .headers()
        .get(reqwest::header::DATE)
        .and_then(|v| v.to_str().ok())?;
    let dt = chrono::DateTime::parse_from_rfc2822(value.trim()).ok()?;
    u64::try_from(dt.timestamp_millis()).ok()
}

fn is_content_addressed_sync_object(key: &SyncObjectKey) -> bool {
    let s = key.as_str();
    s.ends_with(".sync") && (s.contains("/segments/") || s.contains("/checkpoints/"))
}

fn auth_error(message: impl Into<String>) -> SyncError {
    SyncError::ObjectStoreAuth(message.into())
}

fn parse_retry_after_ms(response: &reqwest::Response) -> Option<u64> {
    let header_str = response.headers().get("Retry-After")?.to_str().ok()?;
    let seconds = header_str.trim().parse::<u64>().ok()?;
    Some(seconds.clamp(1, 300).saturating_mul(1_000))
}

fn webdav_response_error(operation: &str, response: &reqwest::Response) -> SyncError {
    let status = response.status();
    if status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::SERVICE_UNAVAILABLE {
        return SyncError::RateLimited {
            message: format!("WebDAV {operation} rate limited with status {status}."),
            retry_after_ms: parse_retry_after_ms(response),
        };
    }
    webdav_status_error(operation, status)
}

fn webdav_status_error(operation: &str, status: StatusCode) -> SyncError {
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        auth_error(format!(
            "WebDAV {operation} authentication failed with status {status}."
        ))
    } else if status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::SERVICE_UNAVAILABLE {
        SyncError::RateLimited {
            message: format!("WebDAV {operation} rate limited with status {status}."),
            retry_after_ms: None,
        }
    } else {
        store_error(format!("WebDAV {operation} failed with status {status}."))
    }
}

fn store_error(message: impl Into<String>) -> SyncError {
    SyncError::ObjectStore(message.into())
}

#[cfg(test)]
mod contract_tests;

#[cfg(test)]
mod unit_tests {
    use super::normalize_conditional_etag;

    #[test]
    fn normalize_conditional_etag_handles_bare_quoted_weak_and_wildcard() {
        assert_eq!(normalize_conditional_etag("abc123"), "\"abc123\"");
        assert_eq!(normalize_conditional_etag("\"abc123\""), "\"abc123\"");
        assert_eq!(normalize_conditional_etag("W/\"abc123\""), "W/\"abc123\"");
        assert_eq!(normalize_conditional_etag("*"), "*");
    }
}
