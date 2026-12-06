use std::collections::HashMap;
use std::sync::Arc;

use axum::Router;
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::any;
use serde_json::json;
use sona_core::sync::{
    SyncDeleteResult, SyncObjectKey, SyncObjectPrefix, SyncObjectStore, SyncPutResult,
};
use sona_sync::{SyncProviderFactory, SyncProviderInput, SyncProviderRegistry};
use sona_sync_s3::{S3ObjectStore, S3ObjectStoreConfig, S3SyncProviderFactory};
use tokio::sync::Mutex;

fn full_s3_configuration(endpoint: &str) -> serde_json::Value {
    json!({
        "endpoint": endpoint,
        "region": "us-east-1",
        "bucket": "test-bucket",
        "remoteRoot": "sona/sync",
        "accessKeyId": "AKIAIOSFODNN7EXAMPLE",
        "secretAccessKey": "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        "forcePathStyle": true
    })
}

#[tokio::test]
async fn registry_prepares_and_restores_s3_provider() {
    let registry =
        SyncProviderRegistry::new(
            [Arc::new(S3SyncProviderFactory) as Arc<dyn SyncProviderFactory>],
        );

    let provider = registry
        .prepare(SyncProviderInput {
            provider_id: "s3".to_string(),
            configuration: full_s3_configuration("https://s3.amazonaws.com"),
        })
        .await
        .unwrap();

    assert_eq!(provider.descriptor.id, "s3");
    assert_eq!(provider.descriptor.display_name, "S3-Compatible Storage");
    assert_eq!(
        provider.persisted_configuration,
        json!({
            "endpoint": "https://s3.amazonaws.com",
            "region": "us-east-1",
            "bucket": "test-bucket",
            "remoteRoot": "sona/sync",
            "accessKeyId": "AKIAIOSFODNN7EXAMPLE",
            "forcePathStyle": true
        })
    );
    assert_eq!(
        provider.credential,
        b"wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"
    );
    assert_eq!(
        registry.credential_secret_key("s3", "vault-123").unwrap(),
        "s3-secret-key:vault-123"
    );

    // Test restore
    let restored = registry
        .restore(
            "s3",
            provider.persisted_configuration.clone(),
            b"restored-secret-key".to_vec(),
        )
        .await
        .unwrap();
    assert_eq!(restored.descriptor.id, "s3");
    assert_eq!(restored.credential, b"restored-secret-key");
}

#[tokio::test]
async fn factory_rejects_missing_required_fields() {
    let factory = S3SyncProviderFactory;

    let malformed = factory
        .prepare(json!({
            "endpoint": "https://s3.amazonaws.com",
            "region": "us-east-1",
            "bucket": "test-bucket"
            // Missing accessKeyId and secretAccessKey
        }))
        .await
        .err()
        .expect("missing keys must fail");

    assert!(
        malformed
            .to_string()
            .contains("S3 provider configuration is invalid")
    );
}

#[tokio::test]
async fn factory_rejects_remote_http_endpoint() {
    let factory = S3SyncProviderFactory;
    let malformed = factory
        .prepare(json!({
            "endpoint": "http://s3.amazonaws.com",
            "region": "us-east-1",
            "bucket": "test-bucket",
            "accessKeyId": "AKIAIOSFODNN7EXAMPLE",
            "secretAccessKey": "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"
        }))
        .await
        .err()
        .expect("remote http must fail");

    assert!(
        malformed
            .to_string()
            .contains("must use https:// unless it points to a local or LAN address")
    );
}

type StoredObject = (Vec<u8>, String);
type ObjectMap = HashMap<String, StoredObject>;

#[derive(Default, Clone)]
struct MockS3State {
    objects: Arc<Mutex<ObjectMap>>,
}

#[tokio::test]
async fn s3_object_store_end_to_end_against_mock_server() {
    let state = MockS3State::default();
    let state_clone = state.clone();

    // Spawn an in-memory mock S3 server
    let app = Router::new().fallback(any(move |req: Request| {
        let state = state_clone.clone();
        async move {
            let method = req.method().clone();
            let uri = req.uri().clone();
            let headers = req.headers().clone();
            let path = uri.path().to_string();

            // Strip bucket prefix for path-style: /test-bucket/...
            let key = path.trim_start_matches('/').strip_prefix("test-bucket/").unwrap_or(&path).to_string();

            if method == axum::http::Method::GET {
                if uri.query().map(|q| q.contains("list-type=2")).unwrap_or(false) {
                    // Enforce S3 protocol: ListObjectsV2 must be requested on the bucket root (/test-bucket)
                    let normalized_path = path.trim_end_matches('/');
                    if normalized_path != "/test-bucket" {
                        return (StatusCode::NOT_FOUND, "NoSuchKey").into_response();
                    }
                    // ListObjectsV2
                    let map = state.objects.lock().await;
                    let mut xml = String::from(r#"<?xml version="1.0" encoding="UTF-8"?><ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Name>test-bucket</Name><IsTruncated>false</IsTruncated>"#);
                    for (k, (data, etag)) in map.iter() {
                        xml.push_str(&format!(
                            "<Contents><Key>{k}</Key><LastModified>2026-09-18T12:00:00.000Z</LastModified><ETag>\"{etag}\"</ETag><Size>{}</Size></Contents>",
                            data.len()
                        ));
                    }
                    xml.push_str("</ListBucketResult>");
                    return (
                        StatusCode::OK,
                        [("content-type", "application/xml")],
                        xml,
                    ).into_response();
                }

                // GetObject
                let map = state.objects.lock().await;
                if let Some((data, etag)) = map.get(&key) {
                    let mut resp_headers = HeaderMap::new();
                    resp_headers.insert("etag", format!("\"{etag}\"").parse().unwrap());
                    resp_headers.insert("last-modified", "2026-09-18T12:00:00.000Z".parse().unwrap());
                    return (StatusCode::OK, resp_headers, data.clone()).into_response();
                } else {
                    return (StatusCode::NOT_FOUND, "NoSuchKey").into_response();
                }
            }

            if method == axum::http::Method::PUT {
                let if_none_match = headers.get("if-none-match").and_then(|h| h.to_str().ok());
                let if_match = headers.get("if-match").and_then(|h| h.to_str().ok());
                let body_bytes = axum::body::to_bytes(req.into_body(), usize::MAX).await.unwrap().to_vec();

                let mut map = state.objects.lock().await;
                if if_none_match == Some("*") && map.contains_key(&key) {
                    return (StatusCode::PRECONDITION_FAILED, "PreconditionFailed").into_response();
                }

                if let Some(im) = if_match {
                    let expected = im.trim_matches('"');
                    if let Some((_, current_etag)) = map.get(&key) {
                        if current_etag != expected {
                            return (StatusCode::PRECONDITION_FAILED, "PreconditionFailed").into_response();
                        }
                    } else {
                        return (StatusCode::PRECONDITION_FAILED, "PreconditionFailed").into_response();
                    }
                }

                let etag = format!("{:x}", md5_or_simple(&body_bytes));
                map.insert(key, (body_bytes, etag.clone()));

                let mut resp_headers = HeaderMap::new();
                resp_headers.insert("etag", format!("\"{etag}\"").parse().unwrap());
                return (StatusCode::OK, resp_headers, "").into_response();
            }

            if method == axum::http::Method::DELETE {
                let if_match = headers.get("if-match").and_then(|h| h.to_str().ok());
                let mut map = state.objects.lock().await;

                if let Some(im) = if_match {
                    let expected = im.trim_matches('"');
                    if let Some((_, current_etag)) = map.get(&key) {
                        if current_etag != expected {
                            return (StatusCode::PRECONDITION_FAILED, "PreconditionFailed").into_response();
                        }
                    } else {
                        return (StatusCode::NOT_FOUND, "NoSuchKey").into_response();
                    }
                }

                if map.remove(&key).is_some() {
                    return StatusCode::NO_CONTENT.into_response();
                } else {
                    return StatusCode::NOT_FOUND.into_response();
                }
            }

            StatusCode::BAD_REQUEST.into_response()
        }
    }));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let endpoint = format!("http://127.0.0.1:{port}");
    let config = S3ObjectStoreConfig {
        endpoint,
        region: "us-east-1".to_string(),
        bucket: "test-bucket".to_string(),
        remote_root: "sona".to_string(),
        access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
        secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_string(),
        session_token: None,
        force_path_style: true,
    };

    let store = S3ObjectStore::new(config).unwrap();

    // 1. Probe
    let caps = store
        .probe()
        .await
        .expect("probe must succeed against mock server");
    assert!(caps.conditional_create);
    assert!(caps.compare_and_swap);
    assert!(caps.delete);

    // 2. Put if absent
    let key = SyncObjectKey::parse("vaults/v1/test.sync").unwrap();
    let put_res = store
        .put_if_absent(&key, sona_core::sync::Bytes::from_static(b"hello s3"))
        .await
        .unwrap();
    let etag = match put_res {
        SyncPutResult::Created { etag } => etag.expect("etag present"),
        _ => panic!("expected created"),
    };

    // Second put_if_absent on same key must return AlreadyExists on 412 Precondition Failed
    let conflict = store
        .put_if_absent(
            &key,
            sona_core::sync::Bytes::from_static(b"overwrite attempt"),
        )
        .await
        .unwrap();
    assert!(
        matches!(conflict, SyncPutResult::AlreadyExists { .. }),
        "expected AlreadyExists on conditional create conflict, got {conflict:?}"
    );

    // 3. Get
    let obj = store.get(&key).await.unwrap().expect("object must exist");
    assert_eq!(obj.bytes.as_ref(), b"hello s3");
    assert_eq!(obj.metadata.etag.as_deref(), Some(etag.as_str()));

    // 4. Compare and swap with valid etag
    let cas_res = store
        .compare_and_swap(
            &key,
            Some(&etag),
            sona_core::sync::Bytes::from_static(b"updated content"),
        )
        .await
        .unwrap();
    let new_etag = match cas_res {
        SyncPutResult::Created { etag } => etag.expect("new etag present"),
        _ => panic!("expected cas created"),
    };
    assert_ne!(etag, new_etag);

    // CAS with stale etag must fail
    let cas_stale = store
        .compare_and_swap(
            &key,
            Some(&etag),
            sona_core::sync::Bytes::from_static(b"stale update"),
        )
        .await
        .unwrap();
    assert!(matches!(cas_stale, SyncPutResult::Conflict { .. }));

    // 5. List
    let page = store
        .list(&SyncObjectPrefix::parse("vaults/v1").unwrap(), None)
        .await
        .unwrap();
    assert_eq!(page.objects.len(), 1);
    assert_eq!(page.objects[0].key, key);

    // 6. Delete
    let del_res = store.delete(&key, Some(&new_etag)).await.unwrap();
    assert_eq!(del_res, SyncDeleteResult::Deleted);

    // Get after delete
    let after_del = store.get(&key).await.unwrap();
    assert!(after_del.is_none());
}

#[tokio::test]
async fn s3_get_rejects_oversized_objects_and_precondition_xml_distinguishes_cas_vs_create() {
    let oversized_len = 72 * 1024 * 1024 + 1;
    let app = Router::new().fallback(any(move |req: Request| async move {
        let path = req.uri().path().to_string();
        if req.method() == axum::http::Method::GET && path.ends_with("/oversized.sync") {
            return (StatusCode::OK, vec![0u8; oversized_len]).into_response();
        }
        if req.method() == axum::http::Method::PUT && path.ends_with("/xml-precondition.sync") {
            return (
                StatusCode::BAD_REQUEST,
                r#"<?xml version="1.0" encoding="UTF-8"?><Error><Code>PreconditionFailed</Code><Message>Precondition failed</Message></Error>"#,
            )
                .into_response();
        }
        StatusCode::NOT_FOUND.into_response()
    }));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let config = S3ObjectStoreConfig {
        endpoint: format!("http://127.0.0.1:{port}"),
        region: "us-east-1".to_string(),
        bucket: "test-bucket".to_string(),
        remote_root: "sona".to_string(),
        access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
        secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_string(),
        session_token: None,
        force_path_style: true,
    };
    let store = S3ObjectStore::new(config).unwrap();

    let oversized_key = SyncObjectKey::parse("vaults/v1/oversized.sync").unwrap();
    let oversized_err = store
        .get(&oversized_key)
        .await
        .expect_err("oversized payload must be rejected");
    assert!(
        oversized_err
            .to_string()
            .contains("exceeds maximum allowed limit")
    );

    let precondition_key = SyncObjectKey::parse("vaults/v1/xml-precondition.sync").unwrap();
    let create_res = store
        .put_if_absent(
            &precondition_key,
            sona_core::sync::Bytes::from_static(b"create"),
        )
        .await
        .unwrap();
    assert!(matches!(create_res, SyncPutResult::AlreadyExists { .. }));

    let cas_res = store
        .compare_and_swap(
            &precondition_key,
            Some("etag-1"),
            sona_core::sync::Bytes::from_static(b"update"),
        )
        .await
        .unwrap();
    assert!(matches!(cas_res, SyncPutResult::Conflict { .. }));
}

#[tokio::test]
async fn s3_retries_on_429_and_recovers_ambiguous_put_and_gates_oss_header() {
    let attempt = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen_oss_header = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stored: Arc<Mutex<Option<Vec<u8>>>> = Arc::new(Mutex::new(None));

    let attempt_clone = Arc::clone(&attempt);
    let seen_oss_clone = Arc::clone(&seen_oss_header);
    let stored_clone = Arc::clone(&stored);

    let app = Router::new().fallback(any(move |req: Request| {
        let attempt = Arc::clone(&attempt_clone);
        let seen_oss = Arc::clone(&seen_oss_clone);
        let stored = Arc::clone(&stored_clone);
        async move {
            if req.headers().contains_key("x-oss-forbid-overwrite") {
                seen_oss.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            if req.method() == axum::http::Method::PUT {
                let n = attempt.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let body = axum::body::to_bytes(req.into_body(), 1024 * 1024)
                    .await
                    .unwrap()
                    .to_vec();
                if n == 0 {
                    return (
                        StatusCode::TOO_MANY_REQUESTS,
                        [("Retry-After", "1")],
                        "rate limited",
                    )
                        .into_response();
                }
                *stored.lock().await = Some(body);
                return (StatusCode::OK, [("etag", "\"etag-retry\"")], "").into_response();
            }
            StatusCode::NOT_FOUND.into_response()
        }
    }));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let store = S3ObjectStore::new(S3ObjectStoreConfig {
        endpoint: format!("http://127.0.0.1:{port}"),
        region: "us-east-1".to_string(),
        bucket: "test-bucket".to_string(),
        remote_root: "sona@team+1".to_string(),
        access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
        secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_string(),
        session_token: None,
        force_path_style: true,
    })
    .unwrap();

    let key = SyncObjectKey::parse("vaults/v1/retry.sync").unwrap();
    let put = store
        .put_if_absent(&key, sona_core::sync::Bytes::from_static(b"payload"))
        .await
        .unwrap();
    assert_eq!(
        put,
        SyncPutResult::Created {
            etag: Some("etag-retry".to_string())
        }
    );
    assert_eq!(attempt.load(std::sync::atomic::Ordering::SeqCst), 2);
    assert!(
        !seen_oss_header.load(std::sync::atomic::Ordering::SeqCst),
        "non-OSS S3 endpoints must not receive x-oss-forbid-overwrite"
    );
}

fn md5_or_simple(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

#[tokio::test]
async fn s3_status_401_and_403_return_object_store_auth() {
    let app = Router::new().fallback(any(|req: Request| async move {
        if req.method() == axum::http::Method::PUT {
            return (
                StatusCode::FORBIDDEN,
                r#"<Error><Code>AccessDenied</Code><Message>Denied</Message></Error>"#,
            )
                .into_response();
        }
        (StatusCode::UNAUTHORIZED, "unauthorized").into_response()
    }));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let store = S3ObjectStore::new(S3ObjectStoreConfig {
        endpoint: format!("http://127.0.0.1:{port}"),
        region: "us-east-1".to_string(),
        bucket: "test-bucket".to_string(),
        remote_root: "sona/sync".to_string(),
        access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
        secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_string(),
        session_token: None,
        force_path_style: true,
    })
    .unwrap();

    let key = SyncObjectKey::parse("vaults/v1/auth-check.sync").unwrap();
    let get_err = store.get(&key).await.unwrap_err();
    assert!(
        matches!(get_err, sona_core::sync::SyncError::ObjectStoreAuth(_)),
        "expected ObjectStoreAuth for 401, got: {get_err:?}"
    );

    let put_err = store
        .put_if_absent(&key, sona_core::sync::Bytes::from_static(b"data"))
        .await
        .unwrap_err();
    assert!(
        matches!(put_err, sona_core::sync::SyncError::ObjectStoreAuth(_)),
        "expected ObjectStoreAuth for 403 AccessDenied, got: {put_err:?}"
    );
}

#[tokio::test]
async fn s3_put_if_absent_recovers_ambiguous_transport_error_as_created() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let stored: Arc<Mutex<Option<Vec<u8>>>> = Arc::new(Mutex::new(None));
    let stored_clone = Arc::clone(&stored);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();

    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let stored = Arc::clone(&stored_clone);
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let header_end = loop {
                    let Ok(n) = stream.read(&mut tmp).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos + 4;
                    }
                };
                let headers_str = String::from_utf8_lossy(&buf[..header_end]).into_owned();
                let first_line = headers_str.lines().next().unwrap_or("").to_string();
                let content_length = headers_str
                    .lines()
                    .find_map(|line| {
                        let (k, v) = line.split_once(':')?;
                        k.eq_ignore_ascii_case("content-length")
                            .then(|| v.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                while buf.len() < header_end + content_length {
                    let Ok(n) = stream.read(&mut tmp).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                if first_line.starts_with("PUT ") {
                    let body = buf[header_end..header_end + content_length].to_vec();
                    *stored.lock().await = Some(body);
                    // Drop TCP stream without writing HTTP response -> triggers recover_ambiguous_put.
                    return;
                }
                if first_line.starts_with("GET ") {
                    let body = stored.lock().await.clone().unwrap_or_default();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"etag-recovered\"\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.write_all(&body).await;
                    let _ = stream.shutdown().await;
                }
            });
        }
    });

    let store = S3ObjectStore::new(S3ObjectStoreConfig {
        endpoint: format!("http://127.0.0.1:{port}"),
        region: "us-east-1".to_string(),
        bucket: "test-bucket".to_string(),
        remote_root: "sona/sync".to_string(),
        access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
        secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_string(),
        session_token: None,
        force_path_style: true,
    })
    .unwrap();

    let key = SyncObjectKey::parse("vaults/v1/ambiguous.sync").unwrap();
    let payload = sona_core::sync::Bytes::from_static(b"ambiguous-put-payload");
    let put = store.put_if_absent(&key, payload).await.unwrap();
    assert_eq!(
        put,
        SyncPutResult::Created {
            etag: Some("etag-recovered".to_string())
        }
    );
}
