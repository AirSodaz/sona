pub mod sigv4;
pub mod xml;

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use chrono::Utc;
use reqwest::header::{ETAG, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, Method, Response, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sona_core::sync::{
    Bytes, SyncChildPrefixList, SyncConditionalGetResult, SyncDeleteResult, SyncError,
    SyncListPage, SyncObject, SyncObjectKey, SyncObjectMetadata, SyncObjectPrefix, SyncObjectStore,
    SyncObjectStoreCapabilities, SyncProviderDescriptor, SyncProviderRateLimitHint, SyncPutResult,
};
use sona_sync::{SyncProvider, SyncProviderFactory};
use url::Url;

use self::sigv4::{SigV4Credentials, SigV4Signer, canonical_uri, sha256_hex};
use self::xml::{parse_error_response, parse_list_objects_v2_response};

const MAX_OBJECT_BYTES: usize = 72 * 1024 * 1024; // 72MB limit, same as WebDAV
const PROBE_PREFIX: &str = ".sona-sync-probe";
const MAX_RATE_LIMIT_RETRIES: usize = 2;
const S3_CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const S3_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
const S3_REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
const S3_POOL_IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
const S3_TCP_KEEPALIVE: std::time::Duration = std::time::Duration::from_secs(15);

fn parse_retry_after_ms(headers: &HeaderMap) -> Option<u64> {
    headers
        .get("Retry-After")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|seconds| seconds.saturating_mul(1_000))
}

fn retry_delay(response: &Response, attempt: usize) -> std::time::Duration {
    if let Some(ms) = parse_retry_after_ms(response.headers()) {
        std::time::Duration::from_millis(ms.clamp(1_000, 5_000))
    } else {
        match attempt {
            0 => std::time::Duration::from_millis(500),
            _ => std::time::Duration::from_millis(1500),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct S3SyncProviderFactory;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PersistedS3Config {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    #[serde(default)]
    pub remote_root: String,
    pub access_key_id: String,
    #[serde(default)]
    pub force_path_style: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct S3ObjectStoreConfig {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    #[serde(default)]
    pub remote_root: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_token: Option<String>,
    #[serde(default)]
    pub force_path_style: bool,
}

impl std::fmt::Debug for S3ObjectStoreConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("S3ObjectStoreConfig")
            .field("endpoint", &self.endpoint)
            .field("region", &self.region)
            .field("bucket", &self.bucket)
            .field("remote_root", &self.remote_root)
            .field("access_key_id", &self.access_key_id)
            .field("secret_access_key", &"<redacted>")
            .field("force_path_style", &self.force_path_style)
            .finish()
    }
}

impl S3ObjectStoreConfig {
    pub fn validate(&self) -> Result<(), SyncError> {
        if self.endpoint.trim().is_empty() {
            return Err(store_error("S3 endpoint is required."));
        }
        if self.region.trim().is_empty() {
            return Err(store_error("S3 region is required."));
        }
        if self.bucket.trim().is_empty() {
            return Err(store_error("S3 bucket name is required."));
        }
        if self.access_key_id.trim().is_empty() {
            return Err(store_error("S3 accessKeyId is required."));
        }
        if self.secret_access_key.trim().is_empty() {
            return Err(store_error("S3 secretAccessKey is required."));
        }
        let url = Url::parse(&self.endpoint)
            .map_err(|e| store_error(format!("Invalid S3 endpoint URL: {e}")))?;
        validate_s3_url(&url, "S3 endpoint URL")?;
        Ok(())
    }
}

pub fn is_local_or_lan_host(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    sona_core::runtime::network::is_local_or_lan_host_str(host)
}

fn validate_s3_url(url: &Url, label: &str) -> Result<(), SyncError> {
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

#[async_trait]
impl SyncProviderFactory for S3SyncProviderFactory {
    fn provider_id(&self) -> &str {
        "s3"
    }

    fn credential_secret_key(&self, vault_id: &str) -> String {
        format!("s3-secret-key:{vault_id}")
    }

    async fn prepare(&self, configuration: Value) -> Result<SyncProvider, SyncError> {
        let config: S3ObjectStoreConfig =
            serde_json::from_value(configuration).map_err(provider_configuration_error)?;
        build_provider(config)
    }

    async fn restore(
        &self,
        persisted_configuration: Value,
        credential: Vec<u8>,
    ) -> Result<SyncProvider, SyncError> {
        let persisted: PersistedS3Config = serde_json::from_value(persisted_configuration)
            .map_err(provider_configuration_error)?;
        let secret_access_key = String::from_utf8(credential)
            .map_err(|_| store_error("S3 provider credential must be valid UTF-8."))?;
        build_provider(S3ObjectStoreConfig {
            endpoint: persisted.endpoint,
            region: persisted.region,
            bucket: persisted.bucket,
            remote_root: persisted.remote_root,
            access_key_id: persisted.access_key_id,
            secret_access_key,
            session_token: None,
            force_path_style: persisted.force_path_style,
        })
    }
}

fn build_provider(config: S3ObjectStoreConfig) -> Result<SyncProvider, SyncError> {
    config.validate()?;
    let persisted_configuration = serde_json::to_value(PersistedS3Config {
        endpoint: config.endpoint.clone(),
        region: config.region.clone(),
        bucket: config.bucket.clone(),
        remote_root: config.remote_root.clone(),
        access_key_id: config.access_key_id.clone(),
        force_path_style: config.force_path_style,
    })
    .map_err(provider_configuration_error)?;

    let credential = config.secret_access_key.as_bytes().to_vec();
    let store = Arc::new(S3ObjectStore::new(config)?);
    Ok(SyncProvider {
        descriptor: SyncProviderDescriptor {
            id: "s3".to_string(),
            display_name: "S3-Compatible Storage".to_string(),
        },
        store,
        persisted_configuration,
        credential,
    })
}

fn provider_configuration_error(error: impl std::fmt::Display) -> SyncError {
    store_error(format!("S3 provider configuration is invalid: {error}"))
}

pub struct S3ObjectStore {
    config: S3ObjectStoreConfig,
    client_cache: Arc<RwLock<Option<(u64, Client)>>>,
    endpoint_url: Url,
    signer: SigV4Signer,
}

impl S3ObjectStore {
    fn build_client(endpoint_url: &Url) -> Result<Client, SyncError> {
        let builder = Client::builder()
            .user_agent("Sona/1.0")
            .connect_timeout(S3_CONNECT_TIMEOUT)
            .read_timeout(S3_READ_TIMEOUT)
            .timeout(S3_REQUEST_TIMEOUT)
            .pool_idle_timeout(S3_POOL_IDLE_TIMEOUT)
            .tcp_keepalive(S3_TCP_KEEPALIVE)
            .https_only(endpoint_url.scheme() == "https")
            .redirect(reqwest::redirect::Policy::none());
        let proxy_cfg = sona_core::network::global_network_proxy_config();
        let builder = sona_core::apply_network_proxy_to_reqwest_builder!(builder, &proxy_cfg)
            .map_err(|e| {
                store_error(format!(
                    "Failed to configure S3 proxy: {}",
                    sona_core::network::sanitize_proxy_error_text(&e, &proxy_cfg)
                ))
            })?;
        builder.build().map_err(|e| {
            store_error(format!(
                "Failed to build HTTP client: {}",
                sona_core::network::sanitize_proxy_error_text(&e.to_string(), &proxy_cfg)
            ))
        })
    }

    fn client(&self) -> Result<Client, SyncError> {
        let generation = sona_core::network::network_proxy_generation();
        if let Ok(guard) = self.client_cache.read()
            && let Some((cached_gen, client)) = guard.as_ref()
            && *cached_gen == generation
        {
            return Ok(client.clone());
        }
        let rebuilt = Self::build_client(&self.endpoint_url)?;
        if sona_core::network::network_proxy_generation() == generation
            && let Ok(mut guard) = self.client_cache.write()
        {
            *guard = Some((generation, rebuilt.clone()));
        }
        Ok(rebuilt)
    }

    pub fn new(config: S3ObjectStoreConfig) -> Result<Self, SyncError> {
        config.validate()?;
        let endpoint_url = Url::parse(&config.endpoint)
            .map_err(|e| store_error(format!("Invalid endpoint URL: {e}")))?;
        let generation = sona_core::network::network_proxy_generation();
        let client = Self::build_client(&endpoint_url)?;

        let signer = SigV4Signer::new(
            "s3",
            &config.region,
            SigV4Credentials {
                access_key_id: config.access_key_id.clone(),
                secret_access_key: config.secret_access_key.clone(),
                session_token: config.session_token.clone(),
            },
        );

        Ok(Self {
            config,
            client_cache: Arc::new(RwLock::new(Some((generation, client)))),
            endpoint_url,
            signer,
        })
    }

    fn is_aliyun_oss(&self) -> bool {
        self.endpoint_url
            .host_str()
            .is_some_and(|host| host == "aliyuncs.com" || host.ends_with(".aliyuncs.com"))
    }

    /// Resolves the bucket URL and the URI path used for SigV4 signing.
    fn resolve_bucket_url_and_path(&self) -> Result<(Url, String), SyncError> {
        if self.config.force_path_style {
            // Path style: https://endpoint/bucket
            let mut url = self.endpoint_url.clone();
            let raw_path = format!("/{}", self.config.bucket);
            let encoded_path = canonical_uri(&raw_path);
            url.set_path(&encoded_path);
            Ok((url, raw_path))
        } else {
            // Virtual-hosted style: https://bucket.endpoint/
            let mut url = self.endpoint_url.clone();
            let host_str = url
                .host_str()
                .ok_or_else(|| store_error("Endpoint missing host"))?;

            let new_host = if host_str.starts_with(&format!("{}.", self.config.bucket)) {
                host_str.to_string()
            } else {
                format!("{}.{}", self.config.bucket, host_str)
            };
            url.set_host(Some(&new_host))
                .map_err(|_| store_error("Failed to set virtual host on URL"))?;

            let encoded_path = "/".to_string();
            url.set_path(&encoded_path);
            Ok((url, encoded_path))
        }
    }

    /// Resolves the full URL and the URI path used for SigV4 signing.
    fn resolve_object_url_and_path(&self, relative_key: &str) -> Result<(Url, String), SyncError> {
        let trimmed_key = relative_key.trim().trim_start_matches('/');
        if trimmed_key.is_empty() {
            return self.resolve_bucket_url_and_path();
        }

        let normalized_root = self.config.remote_root.trim().trim_matches('/');
        let full_key = if normalized_root.is_empty() {
            trimmed_key.to_string()
        } else {
            format!("{normalized_root}/{trimmed_key}")
        };

        if self.config.force_path_style {
            // Path style: https://endpoint/bucket/key
            let mut url = self.endpoint_url.clone();
            let raw_path = format!("/{}/{}", self.config.bucket, full_key);
            let encoded_path = canonical_uri(&raw_path);
            url.set_path(&encoded_path);
            Ok((url, raw_path))
        } else {
            // Virtual-hosted style: https://bucket.endpoint/key
            let mut url = self.endpoint_url.clone();
            let host_str = url
                .host_str()
                .ok_or_else(|| store_error("Endpoint missing host"))?;

            let new_host = if host_str.starts_with(&format!("{}.", self.config.bucket)) {
                host_str.to_string()
            } else {
                format!("{}.{}", self.config.bucket, host_str)
            };
            url.set_host(Some(&new_host))
                .map_err(|_| store_error("Failed to set virtual host on URL"))?;

            let raw_path = format!("/{}", full_key);
            let encoded_path = canonical_uri(&raw_path);
            url.set_path(&encoded_path);
            Ok((url, raw_path))
        }
    }

    fn resolve_host_header(&self, url: &Url) -> String {
        if let Some(port) = url.port() {
            format!("{}:{}", url.host_str().unwrap_or(""), port)
        } else {
            url.host_str().unwrap_or("").to_string()
        }
    }

    async fn send_signed_request(
        &self,
        method: Method,
        url: Url,
        uri_path: &str,
        query_params: &[(String, String)],
        extra_headers: &BTreeMap<String, String>,
        body: Option<Bytes>,
    ) -> Result<Response, SyncError> {
        let payload_bytes = body.as_deref().unwrap_or(b"");
        let payload_hash = sha256_hex(payload_bytes);

        let mut headers_to_sign = extra_headers.clone();
        headers_to_sign.insert("host".to_string(), self.resolve_host_header(&url));

        let client = self.client()?;
        let mut attempts = 0;
        let resp = loop {
            let signed_headers = self.signer.sign(
                method.as_str(),
                uri_path,
                query_params,
                &headers_to_sign,
                &payload_hash,
                Utc::now(),
            );

            let mut req_headers = HeaderMap::new();
            for (k, v) in signed_headers {
                let header_name = HeaderName::from_bytes(k.as_bytes())
                    .map_err(|e| store_error(format!("Invalid header name: {e}")))?;
                let header_val = HeaderValue::from_str(&v)
                    .map_err(|e| store_error(format!("Invalid header value: {e}")))?;
                req_headers.insert(header_name, header_val);
            }

            let mut builder = client
                .request(method.clone(), url.clone())
                .headers(req_headers);
            if let Some(bytes) = body.as_ref() {
                builder = builder.body(bytes.clone());
            }

            let resp = builder.send().await.map_err(|e| {
                let sanitized = sona_core::network::sanitize_global_proxy_error_text(
                    &e.without_url().to_string(),
                );
                log::warn!(
                    "[SyncS3] Request failed at {}: {}",
                    sona_core::runtime::logging::redacted_endpoint(url.as_str()),
                    sanitized
                );
                store_error(format!("S3 HTTP request failed: {sanitized}"))
            })?;

            if (resp.status() == StatusCode::TOO_MANY_REQUESTS
                || resp.status() == StatusCode::SERVICE_UNAVAILABLE)
                && attempts < MAX_RATE_LIMIT_RETRIES
            {
                let delay = retry_delay(&resp, attempts);
                attempts += 1;
                tokio::time::sleep(delay).await;
                continue;
            }
            if resp.status() == StatusCode::TOO_MANY_REQUESTS {
                let retry_after_ms = parse_retry_after_ms(resp.headers());
                return Err(SyncError::RateLimited {
                    message: format!("S3 request rate limited (HTTP {})", resp.status().as_u16()),
                    retry_after_ms,
                });
            }
            break resp;
        };

        if resp.status() == reqwest::StatusCode::UNAUTHORIZED
            || resp.status() == reqwest::StatusCode::FORBIDDEN
        {
            log::warn!(
                "[SyncS3] Authentication/permission denied at {}: HTTP {}",
                sona_core::runtime::logging::redacted_endpoint(url.as_str()),
                resp.status()
            );
        }

        Ok(resp)
    }
}

#[async_trait]
impl SyncObjectStore for S3ObjectStore {
    async fn probe(&self) -> Result<SyncObjectStoreCapabilities, SyncError> {
        log::info!(
            "[SyncS3] Probing S3 bucket '{}' at {}",
            self.config.bucket,
            sona_core::runtime::logging::redacted_endpoint(self.endpoint_url.as_str())
        );
        let probe_key_str = format!("{PROBE_PREFIX}/{}", uuid::Uuid::new_v4());
        let probe_key = SyncObjectKey::parse(probe_key_str)?;

        // 1. Put if absent (Probe Step 1)
        let created = self
            .put_if_absent(&probe_key, Bytes::from_static(b"probe-a"))
            .await?;
        let created_etag = match created {
            SyncPutResult::Created { etag: Some(etag) } => etag,
            SyncPutResult::Created { etag: None } => {
                let _ = self.delete(&probe_key, None).await;
                return Err(store_error(
                    "S3 server must return ETag for uploaded objects.",
                ));
            }
            SyncPutResult::AlreadyExists { .. } | SyncPutResult::Conflict { .. } => {
                return Err(store_error("S3 sync probe object already exists."));
            }
        };

        let result = async {
            // 2. Verify conditional create actually rejects overwriting existing object
            let conflict_check = self
                .put_if_absent(&probe_key, Bytes::from_static(b"probe-conflict"))
                .await?;
            match conflict_check {
                SyncPutResult::Conflict { .. } | SyncPutResult::AlreadyExists { .. } => {}
                SyncPutResult::Created { .. } => {
                    return Err(store_error(
                        "S3 server does not support atomic conditional creation (If-None-Match: *). Existing object was overwritten.",
                    ));
                }
            }

            // 3. Read back
            let obj = self
                .get(&probe_key)
                .await?
                .ok_or_else(|| store_error("S3 probe object could not be read back."))?;
            if obj.bytes.as_ref() != b"probe-a" {
                return Err(store_error("S3 probe object corrupted after upload."));
            }

            // 3b. Verify CAS rejects a mismatched ETag
            let mismatch = self
                .compare_and_swap(
                    &probe_key,
                    Some("\"sona-wrong-etag-probe\""),
                    Bytes::from_static(b"probe-wrong"),
                )
                .await?;
            match mismatch {
                SyncPutResult::Conflict { .. } | SyncPutResult::AlreadyExists { .. } => {}
                SyncPutResult::Created { .. } => {
                    return Err(store_error(
                        "S3 server does not enforce conditional update (If-Match) for mismatched ETags.",
                    ));
                }
            }

            // 4. CAS update with expected ETag
            let updated = self
                .compare_and_swap(
                    &probe_key,
                    Some(&created_etag),
                    Bytes::from_static(b"probe-b"),
                )
                .await?;
            let updated_etag = match updated {
                SyncPutResult::Created { etag: Some(etag) } => etag,
                _ => {
                    return Err(store_error(
                        "S3 server does not support atomic conditional update (CAS/If-Match).",
                    ));
                }
            };

            // 5. Delete with conditional ETag
            match self.delete(&probe_key, Some(&updated_etag)).await? {
                SyncDeleteResult::Deleted => Ok(SyncObjectStoreCapabilities {
                    conditional_create: true,
                    compare_and_swap: true,
                    delete: true,
                }),
                _ => Err(store_error(
                    "S3 server does not support conditional delete.",
                )),
            }
        }
        .await;

        if result.is_err() {
            let _ = self.delete(&probe_key, None).await;
        }
        result
    }

    async fn list(
        &self,
        prefix: &SyncObjectPrefix,
        continuation: Option<&str>,
    ) -> Result<SyncListPage, SyncError> {
        let (mut url, uri_path) = self.resolve_bucket_url_and_path()?;
        let normalized_root = self.config.remote_root.trim().trim_matches('/');

        let s3_prefix = if normalized_root.is_empty() {
            prefix.as_str().to_string()
        } else if prefix.as_str().is_empty() {
            format!("{normalized_root}/")
        } else {
            format!("{normalized_root}/{}", prefix.as_str())
        };

        let mut query_params = vec![
            ("list-type".to_string(), "2".to_string()),
            ("prefix".to_string(), s3_prefix),
            ("max-keys".to_string(), "1000".to_string()),
        ];
        if let Some(token) = continuation {
            query_params.push(("continuation-token".to_string(), token.to_string()));
        }

        // Attach RFC 3986 percent-encoded query params to URL to match SigV4 canonical query string
        let encoded_query = query_params
            .iter()
            .map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(v)))
            .collect::<Vec<_>>()
            .join("&");
        url.set_query((!encoded_query.is_empty()).then_some(encoded_query.as_str()));

        let resp = self
            .send_signed_request(
                Method::GET,
                url,
                &uri_path,
                &query_params,
                &BTreeMap::new(),
                None,
            )
            .await?;

        let status = resp.status();
        let server_time_ms = parse_server_date_ms(&resp);
        let body_text = resp
            .text()
            .await
            .map_err(|e| store_error(format!("Failed to read S3 list response: {e}")))?;

        if !status.is_success() {
            return Err(s3_status_error("ListObjects", status, &body_text));
        }

        let output = parse_list_objects_v2_response(&body_text, &self.config.remote_root)?;
        Ok(SyncListPage {
            objects: output.objects,
            continuation: if output.is_truncated {
                output.next_continuation_token
            } else {
                None
            },
            server_time_ms,
        })
    }

    async fn list_child_prefixes(
        &self,
        prefix: &SyncObjectPrefix,
    ) -> Result<SyncChildPrefixList, SyncError> {
        let normalized_root = self.config.remote_root.trim().trim_matches('/');
        let prefix_trimmed = prefix.as_str().trim_matches('/');
        let s3_prefix = match (normalized_root.is_empty(), prefix_trimmed.is_empty()) {
            (true, true) => String::new(),
            (true, false) => format!("{prefix_trimmed}/"),
            (false, true) => format!("{normalized_root}/"),
            (false, false) => format!("{normalized_root}/{prefix_trimmed}/"),
        };

        let mut prefixes = std::collections::BTreeSet::new();
        let mut continuation: Option<String> = None;
        let mut server_time_ms = None;

        loop {
            let (mut url, uri_path) = self.resolve_bucket_url_and_path()?;
            let mut query_params = vec![
                ("list-type".to_string(), "2".to_string()),
                ("delimiter".to_string(), "/".to_string()),
                ("max-keys".to_string(), "1000".to_string()),
            ];
            if !s3_prefix.is_empty() {
                query_params.push(("prefix".to_string(), s3_prefix.clone()));
            }
            if let Some(token) = continuation.as_deref() {
                query_params.push(("continuation-token".to_string(), token.to_string()));
            }
            let encoded_query = query_params
                .iter()
                .map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(v)))
                .collect::<Vec<_>>()
                .join("&");
            url.set_query((!encoded_query.is_empty()).then_some(encoded_query.as_str()));

            let resp = self
                .send_signed_request(
                    Method::GET,
                    url,
                    &uri_path,
                    &query_params,
                    &BTreeMap::new(),
                    None,
                )
                .await?;
            let status = resp.status();
            if server_time_ms.is_none() {
                server_time_ms = parse_server_date_ms(&resp);
            }
            let body_text = resp
                .text()
                .await
                .map_err(|e| store_error(format!("Failed to read S3 list response: {e}")))?;
            if !status.is_success() {
                return Err(s3_status_error("ListObjects", status, &body_text));
            }
            let output = parse_list_objects_v2_response(&body_text, &self.config.remote_root)?;
            for cp in output.common_prefixes {
                let child = if prefix_trimmed.is_empty() {
                    cp.as_str()
                } else if let Some(stripped) = cp
                    .strip_prefix(prefix_trimmed)
                    .and_then(|s| s.strip_prefix('/'))
                {
                    stripped
                } else {
                    continue;
                };
                if !child.is_empty() && !child.contains('/') {
                    prefixes.insert(child.to_string());
                }
            }
            if output.is_truncated {
                match output.next_continuation_token {
                    Some(token) if !token.is_empty() => continuation = Some(token),
                    _ => break,
                }
            } else {
                break;
            }
        }
        Ok(SyncChildPrefixList {
            prefixes: prefixes.into_iter().collect(),
            server_time_ms,
        })
    }

    async fn head(&self, key: &SyncObjectKey) -> Result<Option<SyncObjectMetadata>, SyncError> {
        let (url, uri_path) = self.resolve_object_url_and_path(key.as_str())?;
        let resp = self
            .send_signed_request(Method::HEAD, url, &uri_path, &[], &BTreeMap::new(), None)
            .await?;
        let status = resp.status();
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(s3_status_error("HeadObject", status, ""));
        }
        let etag = resp
            .headers()
            .get(ETAG)
            .and_then(|h| h.to_str().ok())
            .map(|s| s.trim_matches('"').to_string());
        let modified_at = resp
            .headers()
            .get("last-modified")
            .and_then(|h| h.to_str().ok())
            .map(|s| s.to_string());
        let size = resp.content_length().unwrap_or(0);
        Ok(Some(SyncObjectMetadata {
            key: key.clone(),
            etag,
            size,
            modified_at,
        }))
    }

    fn rate_limit_hint(&self) -> SyncProviderRateLimitHint {
        SyncProviderRateLimitHint {
            min_poll_interval_ms: 15_000,
            recommended_poll_interval_ms: 45_000,
            max_concurrent_requests: 6,
        }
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
        if_none_match_etag: Option<&str>,
    ) -> Result<SyncConditionalGetResult, SyncError> {
        let (url, uri_path) = self.resolve_object_url_and_path(key.as_str())?;
        let mut extra_headers = BTreeMap::new();
        if let Some(etag) = if_none_match_etag {
            let quoted = if etag.starts_with('"') && etag.ends_with('"') {
                etag.to_string()
            } else {
                format!("\"{etag}\"")
            };
            extra_headers.insert("if-none-match".to_string(), quoted);
        }
        let resp = self
            .send_signed_request(Method::GET, url, &uri_path, &[], &extra_headers, None)
            .await?;

        let status = resp.status();
        if status == StatusCode::NOT_MODIFIED {
            return Ok(SyncConditionalGetResult::NotModified);
        }
        if status == StatusCode::NOT_FOUND {
            return Ok(SyncConditionalGetResult::NotFound);
        }

        if !status.is_success() {
            let body_text = resp.text().await.unwrap_or_default();
            if let Ok(err) = parse_error_response(&body_text)
                && err.code == "NoSuchKey"
            {
                return Ok(SyncConditionalGetResult::NotFound);
            }
            return Err(s3_status_error("GetObject", status, &body_text));
        }

        let etag = resp
            .headers()
            .get(ETAG)
            .and_then(|h| h.to_str().ok())
            .map(|s| s.trim_matches('"').to_string());

        let modified_at = resp
            .headers()
            .get("last-modified")
            .and_then(|h| h.to_str().ok())
            .map(|s| s.to_string());

        if let Some(content_length) = resp.content_length()
            && content_length > MAX_OBJECT_BYTES as u64
        {
            return Err(store_error(format!(
                "S3 object size {content_length} exceeds maximum allowed limit {MAX_OBJECT_BYTES}"
            )));
        }

        let mut resp = resp;
        let mut bytes = Vec::with_capacity(
            resp.content_length()
                .and_then(|len| usize::try_from(len).ok())
                .map_or(0, |len| len.min(MAX_OBJECT_BYTES)),
        );
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| store_error(format!("Failed to read S3 object bytes: {e}")))?
        {
            if bytes.len().saturating_add(chunk.len()) > MAX_OBJECT_BYTES {
                return Err(store_error(format!(
                    "S3 object exceeds maximum allowed limit {MAX_OBJECT_BYTES}"
                )));
            }
            bytes.extend_from_slice(&chunk);
        }

        Ok(SyncConditionalGetResult::Found(SyncObject {
            metadata: SyncObjectMetadata {
                key: key.clone(),
                etag,
                size: bytes.len() as u64,
                modified_at,
            },
            bytes: Bytes::from(bytes),
        }))
    }

    async fn put_if_absent(
        &self,
        key: &SyncObjectKey,
        bytes: Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        let mut extra_headers = BTreeMap::new();
        // Standard S3 conditional header: fail if object already exists
        extra_headers.insert("if-none-match".to_string(), "*".to_string());
        if self.is_aliyun_oss() {
            // Aliyun OSS specific header: forbid overwriting existing object
            extra_headers.insert("x-oss-forbid-overwrite".to_string(), "true".to_string());
        }

        self.put_object(key, extra_headers, bytes, true).await
    }

    async fn compare_and_swap(
        &self,
        key: &SyncObjectKey,
        expected_etag: Option<&str>,
        bytes: Bytes,
    ) -> Result<SyncPutResult, SyncError> {
        let mut extra_headers = BTreeMap::new();
        let is_conditional_create = if let Some(etag) = expected_etag {
            let quoted = if etag.starts_with('"') && etag.ends_with('"') {
                etag.to_string()
            } else {
                format!("\"{etag}\"")
            };
            extra_headers.insert("if-match".to_string(), quoted);
            false
        } else {
            extra_headers.insert("if-none-match".to_string(), "*".to_string());
            if self.is_aliyun_oss() {
                extra_headers.insert("x-oss-forbid-overwrite".to_string(), "true".to_string());
            }
            true
        };

        self.put_object(key, extra_headers, bytes, is_conditional_create)
            .await
    }

    async fn delete(
        &self,
        key: &SyncObjectKey,
        expected_etag: Option<&str>,
    ) -> Result<SyncDeleteResult, SyncError> {
        let (url, uri_path) = self.resolve_object_url_and_path(key.as_str())?;
        let mut extra_headers = BTreeMap::new();
        if let Some(etag) = expected_etag {
            let quoted = if etag.starts_with('"') && etag.ends_with('"') {
                etag.to_string()
            } else {
                format!("\"{etag}\"")
            };
            extra_headers.insert("if-match".to_string(), quoted);
        }

        let resp = self
            .send_signed_request(Method::DELETE, url, &uri_path, &[], &extra_headers, None)
            .await?;

        let status = resp.status();
        if status.is_success() || status == StatusCode::NO_CONTENT {
            return Ok(SyncDeleteResult::Deleted);
        }
        if status == StatusCode::NOT_FOUND {
            return Ok(SyncDeleteResult::NotFound);
        }
        if status == StatusCode::PRECONDITION_FAILED {
            let current_etag = resp
                .headers()
                .get(ETAG)
                .and_then(|h| h.to_str().ok())
                .map(|s| s.trim_matches('"').to_string());
            return Ok(SyncDeleteResult::Conflict { current_etag });
        }

        let body_text = resp.text().await.unwrap_or_default();
        if let Ok(err) = parse_error_response(&body_text) {
            if err.code == "NoSuchKey" {
                return Ok(SyncDeleteResult::NotFound);
            }
            if err.code == "PreconditionFailed" {
                return Ok(SyncDeleteResult::Conflict { current_etag: None });
            }
        }

        Err(s3_status_error("DeleteObject", status, &body_text))
    }
}

impl S3ObjectStore {
    async fn put_object(
        &self,
        key: &SyncObjectKey,
        extra_headers: BTreeMap<String, String>,
        bytes: Bytes,
        is_conditional_create: bool,
    ) -> Result<SyncPutResult, SyncError> {
        if bytes.len() > MAX_OBJECT_BYTES {
            return Err(store_error(format!(
                "Object size {} exceeds maximum allowed limit {MAX_OBJECT_BYTES}",
                bytes.len()
            )));
        }

        let (url, uri_path) = self.resolve_object_url_and_path(key.as_str())?;
        let resp = match self
            .send_signed_request(
                Method::PUT,
                url,
                &uri_path,
                &[],
                &extra_headers,
                Some(bytes.clone()),
            )
            .await
        {
            Ok(resp) => resp,
            Err(put_error) => {
                return self
                    .recover_ambiguous_put(key, &bytes, is_conditional_create, put_error)
                    .await;
            }
        };

        let status = resp.status();
        if status.is_success() {
            let etag = resp
                .headers()
                .get(ETAG)
                .and_then(|h| h.to_str().ok())
                .map(|s| s.trim_matches('"').to_string());
            return Ok(SyncPutResult::Created { etag });
        }

        if status == StatusCode::PRECONDITION_FAILED {
            let current_etag = resp
                .headers()
                .get(ETAG)
                .and_then(|h| h.to_str().ok())
                .map(|s| s.trim_matches('"').to_string());
            if is_conditional_create {
                return Ok(SyncPutResult::AlreadyExists { etag: current_etag });
            }
            return Ok(SyncPutResult::Conflict { current_etag });
        }

        if status == StatusCode::CONFLICT {
            let current_etag = resp
                .headers()
                .get(ETAG)
                .and_then(|h| h.to_str().ok())
                .map(|s| s.trim_matches('"').to_string());
            if is_conditional_create {
                return Ok(SyncPutResult::AlreadyExists { etag: current_etag });
            }
            return Ok(SyncPutResult::Conflict { current_etag });
        }

        let body_text = resp.text().await.unwrap_or_default();
        if let Ok(err) = parse_error_response(&body_text) {
            if err.code == "PreconditionFailed" {
                if is_conditional_create {
                    return Ok(SyncPutResult::AlreadyExists { etag: None });
                }
                return Ok(SyncPutResult::Conflict { current_etag: None });
            }
            if err.code == "FileAlreadyExists" || err.code == "ObjectAlreadyExists" {
                return Ok(SyncPutResult::AlreadyExists { etag: None });
            }
        }

        Err(s3_status_error("PutObject", status, &body_text))
    }

    async fn recover_ambiguous_put(
        &self,
        key: &SyncObjectKey,
        expected_bytes: &[u8],
        _is_conditional_create: bool,
        put_error: SyncError,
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
                "S3 PUT response was lost and the stored object differs: {put_error}"
            ))),
            Ok(None) => Err(put_error),
            Err(_) => Err(put_error),
        }
    }
}

fn parse_server_date_ms(response: &Response) -> Option<u64> {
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

fn is_s3_auth_error_code(code: &str) -> bool {
    matches!(
        code,
        "InvalidAccessKeyId"
            | "SignatureDoesNotMatch"
            | "AccessDenied"
            | "InvalidToken"
            | "ExpiredToken"
    )
}

fn s3_status_error(operation: &str, status: StatusCode, body_text: &str) -> SyncError {
    let is_http_auth = status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN;
    if let Ok(err) = parse_error_response(body_text) {
        let message = format!("S3 {operation} failed: {} - {}", err.code, err.message);
        if is_http_auth || is_s3_auth_error_code(&err.code) {
            return SyncError::ObjectStoreAuth(message);
        }
        if err.code == "SlowDown" || err.code == "Throttling" || err.code == "ThrottlingException" {
            return SyncError::RateLimited {
                message,
                retry_after_ms: None,
            };
        }
        return store_error(message);
    }
    let message = if body_text.is_empty() {
        format!("S3 {operation} failed with status {status}")
    } else {
        format!("S3 {operation} failed with status {status}: {body_text}")
    };
    if status == StatusCode::TOO_MANY_REQUESTS {
        SyncError::RateLimited {
            message,
            retry_after_ms: None,
        }
    } else if is_http_auth {
        SyncError::ObjectStoreAuth(message)
    } else {
        store_error(message)
    }
}

fn store_error(message: impl Into<String>) -> SyncError {
    SyncError::ObjectStore(message.into())
}
