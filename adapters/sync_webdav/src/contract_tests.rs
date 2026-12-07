use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Request, Response, StatusCode};
use axum_server::tls_rustls::RustlsConfig;
use rcgen::generate_simple_self_signed;
use sona_core::sync::{
    SyncDeleteResult, SyncObjectKey, SyncObjectPrefix, SyncObjectStore, SyncPutResult,
};

use super::*;

#[derive(Clone, Debug)]
struct LoggedRequest {
    method: String,
    path: String,
    if_match: Option<String>,
    if_none_match: Option<String>,
}

#[derive(Default)]
struct ServerData {
    collections: BTreeSet<String>,
    objects: BTreeMap<String, (Vec<u8>, String)>,
    requests: Vec<LoggedRequest>,
    next_etag: u64,
    redirect_location: Option<String>,
    omit_get_etag: bool,
    omit_head_etag: bool,
    omit_put_etag: bool,
    ignore_put_if_none_match: bool,
    conflict_on_missing_if_match: bool,
    unquoted_etags: bool,
    fail_with_503_count: usize,
}

#[derive(Clone, Default)]
struct ServerState(Arc<Mutex<ServerData>>);

struct TestServer {
    base_url: String,
    state: ServerState,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl TestServer {
    async fn start() -> Self {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let certified = generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
        let tls = RustlsConfig::from_pem(
            certified.cert.pem().into_bytes(),
            certified.signing_key.serialize_pem().into_bytes(),
        )
        .await
        .unwrap();
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let state = ServerState::default();
        state
            .0
            .lock()
            .unwrap()
            .collections
            .insert("/dav/".to_string());
        let app = Router::new()
            .fallback(webdav_handler)
            .with_state(state.clone());
        let task = tokio::spawn(async move {
            axum_server::from_tcp_rustls(listener, tls)
                .unwrap()
                .serve(app.into_make_service())
                .await
                .unwrap();
        });
        Self {
            base_url: format!("https://localhost:{}/dav/", address.port()),
            state,
            task,
        }
    }

    async fn start_http() -> Self {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        let state = ServerState::default();
        state
            .0
            .lock()
            .unwrap()
            .collections
            .insert("/dav/".to_string());
        let app = Router::new()
            .fallback(webdav_handler)
            .with_state(state.clone());
        let task = tokio::spawn(async move {
            axum::serve(listener, app.into_make_service())
                .await
                .unwrap();
        });
        Self {
            base_url: format!("http://127.0.0.1:{}/dav/", address.port()),
            state,
            task,
        }
    }

    fn store(&self, timeout: Duration) -> WebDavObjectStore {
        let config =
            WebDavObjectStoreConfig::new(&self.base_url, "root", "sync-user", "sync-password")
                .unwrap();
        let server_url = parse_server_url(&config.server_url).unwrap();
        let root_url = build_collection_url(server_url.as_str(), &config.remote_root).unwrap();
        let client = Client::builder()
            .danger_accept_invalid_certs(true)
            .https_only(server_url.scheme() == "https")
            .timeout(timeout)
            .redirect(webdav_redirect_policy(server_url.clone(), root_url.clone()))
            .build()
            .unwrap();
        WebDavObjectStore {
            config,
            client_cache: std::sync::Arc::new(parking_lot::RwLock::new(None)),
            fixed_client: Some(client),
            server_url,
            root_url,
            known_collections: std::sync::Arc::new(parking_lot::RwLock::new(
                std::collections::HashSet::new(),
            )),
            list_cache: std::sync::Arc::new(parking_lot::Mutex::new(
                std::collections::HashMap::new(),
            )),
            conditional_create_support: Arc::new(AtomicU8::new(CONDITIONAL_CREATE_UNKNOWN)),
            etag_quoting: Arc::new(AtomicU8::new(ETAG_QUOTING_AUTO)),
        }
    }
}

async fn webdav_handler(
    State(state): State<ServerState>,
    request: Request<Body>,
) -> Response<Body> {
    let method = request.method().as_str().to_string();
    let path = request.uri().path().to_string();
    let headers = request.headers().clone();
    let body = to_bytes(request.into_body(), 80 * 1024 * 1024)
        .await
        .unwrap()
        .to_vec();
    let (redirect_location, return_503) = {
        let mut data = state.0.lock().unwrap();
        data.requests.push(LoggedRequest {
            method: method.clone(),
            path: path.clone(),
            if_match: header(&headers, "if-match"),
            if_none_match: header(&headers, "if-none-match"),
        });
        let should_503 = if data.fail_with_503_count > 0 {
            data.fail_with_503_count -= 1;
            true
        } else {
            false
        };
        let redir = path
            .ends_with("redirect.sync")
            .then(|| data.redirect_location.clone().unwrap());
        (redir, should_503)
    };

    if return_503 {
        return response(StatusCode::SERVICE_UNAVAILABLE, &[], Body::empty(), None);
    }

    if let Some(location) = redirect_location {
        return response(
            StatusCode::FOUND,
            &[],
            Body::empty(),
            Some(("location", location)),
        );
    }

    match method.as_str() {
        "PROPFIND" => {
            let data = state.0.lock().unwrap();
            propfind_response(&data, &path, header(&headers, "depth").as_deref())
        }
        "MKCOL" => {
            let mut data = state.0.lock().unwrap();
            data.collections.insert(collection_path(&path));
            response(StatusCode::CREATED, &[], Body::empty(), None)
        }
        "GET" | "HEAD" => {
            let data = state.0.lock().unwrap();
            match data.objects.get(&path) {
                Some((bytes, etag)) => {
                    let omit_etag = data.omit_get_etag || (method == "HEAD" && data.omit_head_etag);
                    let headers = if omit_etag {
                        Vec::new()
                    } else {
                        vec![("etag", etag.as_str())]
                    };
                    response(
                        StatusCode::OK,
                        &headers,
                        if method == "HEAD" {
                            Body::empty()
                        } else {
                            Body::from(bytes.clone())
                        },
                        None,
                    )
                }
                None => response(StatusCode::NOT_FOUND, &[], Body::empty(), None),
            }
        }
        "PUT" => {
            let ambiguous = path.ends_with("ambiguous.sync");
            let (etag, omit_put_etag) = {
                let mut data = state.0.lock().unwrap();
                let existing_etag = data.objects.get(&path).map(|(_, etag)| etag.clone());
                if !data.ignore_put_if_none_match
                    && header(&headers, "if-none-match").as_deref() == Some("*")
                    && existing_etag.is_some()
                {
                    return response(
                        StatusCode::PRECONDITION_FAILED,
                        &[("etag", existing_etag.as_deref().unwrap())],
                        Body::empty(),
                        None,
                    );
                }
                if let Some(expected) = header(&headers, "if-match") {
                    if existing_etag.is_none() && data.conflict_on_missing_if_match {
                        return response(StatusCode::CONFLICT, &[], Body::empty(), None);
                    }
                    if existing_etag.as_deref() != Some(expected.as_str()) {
                        return response(StatusCode::PRECONDITION_FAILED, &[], Body::empty(), None);
                    }
                }
                data.next_etag += 1;
                let etag = if data.unquoted_etags {
                    format!("etag-{}", data.next_etag)
                } else {
                    format!("\"etag-{}\"", data.next_etag)
                };
                data.objects.insert(path.clone(), (body, etag.clone()));
                (etag, data.omit_put_etag)
            };
            if ambiguous {
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            let headers = if omit_put_etag {
                Vec::new()
            } else {
                vec![("etag", etag.as_str())]
            };
            response(StatusCode::CREATED, &headers, Body::empty(), None)
        }
        "DELETE" => {
            let mut data = state.0.lock().unwrap();
            let Some((_, etag)) = data.objects.get(&path) else {
                return response(StatusCode::NOT_FOUND, &[], Body::empty(), None);
            };
            if let Some(expected) = header(&headers, "if-match")
                && expected != *etag
            {
                return response(
                    StatusCode::PRECONDITION_FAILED,
                    &[("etag", etag.as_str())],
                    Body::empty(),
                    None,
                );
            }
            data.objects.remove(&path);
            response(StatusCode::NO_CONTENT, &[], Body::empty(), None)
        }
        _ => response(StatusCode::METHOD_NOT_ALLOWED, &[], Body::empty(), None),
    }
}

fn propfind_response(data: &ServerData, path: &str, depth: Option<&str>) -> Response<Body> {
    let path = collection_path(path);
    if !data.collections.contains(&path) {
        return response(StatusCode::NOT_FOUND, &[], Body::empty(), None);
    }
    let mut entries = vec![collection_xml(&path)];
    if depth == Some("1") {
        entries.extend(
            data.collections
                .iter()
                .filter(|candidate| *candidate != &path && direct_child(&path, candidate))
                .map(|candidate| collection_xml(candidate)),
        );
        entries.extend(
            data.objects
                .iter()
                .filter(|(candidate, _)| direct_child(&path, candidate))
                .map(|(candidate, (bytes, etag))| object_xml(candidate, bytes.len(), etag)),
        );
    }
    let xml = format!(
        "<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\">{}</d:multistatus>",
        entries.join("")
    );
    response(
        StatusCode::MULTI_STATUS,
        &[("content-type", "application/xml")],
        Body::from(xml),
        None,
    )
}

fn direct_child(parent: &str, candidate: &str) -> bool {
    let Some(remainder) = candidate.strip_prefix(parent) else {
        return false;
    };
    !remainder.is_empty() && !remainder.trim_end_matches('/').contains('/')
}

fn collection_path(path: &str) -> String {
    if path.ends_with('/') {
        path.to_string()
    } else {
        format!("{path}/")
    }
}

fn collection_xml(path: &str) -> String {
    format!(
        "<d:response><d:href>{path}</d:href><d:propstat><d:prop><d:resourcetype><d:collection /></d:resourcetype></d:prop></d:propstat></d:response>"
    )
}

fn object_xml(path: &str, size: usize, etag: &str) -> String {
    format!(
        "<d:response><d:href>{path}</d:href><d:propstat><d:prop><d:getetag>{etag}</d:getetag><d:getcontentlength>{size}</d:getcontentlength><d:resourcetype /></d:prop></d:propstat></d:response>"
    )
}

fn header(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned)
}

fn response(
    status: StatusCode,
    headers: &[(&str, &str)],
    body: Body,
    extra: Option<(&str, String)>,
) -> Response<Body> {
    let mut builder = Response::builder().status(status);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    if let Some((name, value)) = extra {
        builder = builder.header(name, value);
    }
    builder.body(body).unwrap()
}

#[tokio::test]
async fn object_store_contract_maps_webdav_methods_and_conditions() {
    let server = TestServer::start().await;
    let store = server.store(Duration::from_secs(2));
    let capabilities = store.probe().await.unwrap();
    assert!(capabilities.conditional_create);
    assert!(capabilities.compare_and_swap);
    assert!(capabilities.delete);

    let key = SyncObjectKey::parse("sona-sync/v1/vault-a/vault.json").unwrap();
    let created = store
        .put_if_absent(&key, Bytes::from_static(b"first"))
        .await
        .unwrap();
    let first_etag = match created {
        SyncPutResult::Created { etag: Some(etag) } => etag,
        other => panic!("unexpected create result: {other:?}"),
    };
    assert!(matches!(
        store
            .put_if_absent(&key, Bytes::from_static(b"ignored"))
            .await
            .unwrap(),
        SyncPutResult::AlreadyExists { .. }
    ));
    assert_eq!(
        store.get(&key).await.unwrap().unwrap().bytes.as_ref(),
        b"first"
    );
    assert!(matches!(
        store
            .compare_and_swap(&key, Some("\"wrong\""), Bytes::from_static(b"second"))
            .await
            .unwrap(),
        SyncPutResult::Conflict { .. }
    ));
    let second_etag = match store
        .compare_and_swap(&key, Some(&first_etag), Bytes::from_static(b"second"))
        .await
        .unwrap()
    {
        SyncPutResult::Created { etag: Some(etag) } => etag,
        other => panic!("unexpected CAS result: {other:?}"),
    };

    let page = store
        .list(&SyncObjectPrefix::parse("sona-sync/v1").unwrap(), None)
        .await
        .unwrap();
    assert_eq!(page.objects.len(), 1);
    assert_eq!(page.objects[0].key, key);
    assert!(matches!(
        store.delete(&key, Some("\"wrong\"")).await.unwrap(),
        SyncDeleteResult::Conflict { .. }
    ));
    assert_eq!(
        store.delete(&key, Some(&second_etag)).await.unwrap(),
        SyncDeleteResult::Deleted
    );

    let requests = server.state.0.lock().unwrap().requests.clone();
    for method in ["PROPFIND", "MKCOL", "GET", "PUT", "DELETE"] {
        assert!(requests.iter().any(|request| request.method == method));
    }
    assert!(requests.iter().any(|request| {
        request.method == "PUT" && request.if_none_match.as_deref() == Some("*")
    }));
    assert!(requests.iter().any(|request| {
        request.method == "PUT" && request.if_match.as_deref() == Some(first_etag.as_str())
    }));
}

#[tokio::test]
async fn probe_recovers_etags_from_propfind_when_object_responses_omit_them() {
    let server = TestServer::start().await;
    {
        let mut data = server.state.0.lock().unwrap();
        data.omit_get_etag = true;
        data.omit_put_etag = true;
    }
    let store = server.store(Duration::from_secs(2));

    let capabilities = store.probe().await.unwrap();

    assert!(capabilities.conditional_create);
    assert!(capabilities.compare_and_swap);
    assert!(capabilities.delete);
    let requests = server.state.0.lock().unwrap().requests.clone();
    assert!(requests.iter().any(|request| {
        request.method == "PROPFIND" && request.path.contains(".sona-sync-probe")
    }));
}

#[tokio::test]
async fn ambiguous_put_timeout_is_recovered_by_reading_identical_bytes() {
    let server = TestServer::start().await;
    let store = server.store(Duration::from_secs(2));
    let key = SyncObjectKey::parse("sona-sync/v1/vault-a/ambiguous.sync").unwrap();

    let result = store
        .put_if_absent(&key, Bytes::from_static(b"ciphertext"))
        .await
        .unwrap();

    assert!(matches!(result, SyncPutResult::Created { .. }));
    assert_eq!(
        store.get(&key).await.unwrap().unwrap().bytes.as_ref(),
        b"ciphertext"
    );
}

#[tokio::test]
async fn redirect_outside_the_configured_root_is_rejected_before_following() {
    let server = TestServer::start().await;
    server.state.0.lock().unwrap().redirect_location =
        Some(format!("{}outside/stolen", server.base_url));
    let store = server.store(Duration::from_secs(2));
    let key = SyncObjectKey::parse("redirect.sync").unwrap();

    let error = store.get(&key).await.unwrap_err();

    assert!(error.to_string().contains("redirect"));
    let requests = server.state.0.lock().unwrap().requests.clone();
    assert!(
        !requests
            .iter()
            .any(|request| request.path.contains("outside"))
    );
}

#[tokio::test]
async fn local_http_webdav_store_executes_probe_and_operations() {
    let server = TestServer::start_http().await;
    let config =
        WebDavObjectStoreConfig::new(&server.base_url, "root", "sync-user", "sync-password")
            .unwrap();
    let store = WebDavObjectStore::new(config).unwrap();

    store.probe().await.unwrap();

    let key = SyncObjectKey::parse("devices/test/segment.sync").unwrap();
    store
        .put_if_absent(&key, Bytes::from_static(b"local-http-data"))
        .await
        .unwrap();

    let retrieved = store.get(&key).await.unwrap().unwrap();
    assert_eq!(retrieved.bytes.as_ref(), b"local-http-data");
}

#[tokio::test]
async fn transient_503_service_unavailable_retries_and_succeeds() {
    let server = TestServer::start().await;
    {
        let mut data = server.state.0.lock().unwrap();
        data.fail_with_503_count = 1;
    }
    let store = server.store(Duration::from_secs(3));

    let capabilities = store.probe().await.unwrap();
    assert!(capabilities.conditional_create);
    assert!(capabilities.compare_and_swap);
    assert!(capabilities.delete);
}

#[tokio::test]
async fn known_collections_cache_avoids_repeated_probing_on_puts() {
    let server = TestServer::start().await;
    let store = server.store(Duration::from_secs(2));

    let key1 = SyncObjectKey::parse("sona-sync/v1/vault-a/file1.sync").unwrap();
    let key2 = SyncObjectKey::parse("sona-sync/v1/vault-a/file2.sync").unwrap();

    store
        .put_if_absent(&key1, Bytes::from_static(b"first"))
        .await
        .unwrap();
    let propfinds_after_first = server
        .state
        .0
        .lock()
        .unwrap()
        .requests
        .iter()
        .filter(|req| req.method == "PROPFIND" && req.path.contains("vault-a"))
        .count();

    store
        .put_if_absent(&key2, Bytes::from_static(b"second"))
        .await
        .unwrap();
    let propfinds_after_second = server
        .state
        .0
        .lock()
        .unwrap()
        .requests
        .iter()
        .filter(|req| req.method == "PROPFIND" && req.path.contains("vault-a"))
        .count();

    assert_eq!(
        propfinds_after_second, propfinds_after_first,
        "Subsequent put_if_absent must not re-probe the parent collection"
    );
}

#[tokio::test]
async fn listing_nonexistent_collection_does_not_poison_known_cache() {
    let server = TestServer::start().await;
    let store = server.store(Duration::from_secs(2));

    let prefix = sona_core::sync::SyncObjectPrefix::parse("sona-sync/v1/vault-ghost").unwrap();
    let listed = store.list(&prefix, None).await.unwrap();
    assert!(listed.objects.is_empty());

    let key = SyncObjectKey::parse("sona-sync/v1/vault-ghost/file.sync").unwrap();
    let res = store
        .put_if_absent(&key, Bytes::from_static(b"data"))
        .await
        .unwrap();
    assert!(matches!(res, SyncPutResult::Created { .. }));

    let retrieved = store.get(&key).await.unwrap().unwrap();
    assert_eq!(retrieved.bytes.as_ref(), b"data");
}

#[tokio::test]
async fn evict_known_collection_and_ancestors_terminates_on_trailing_slash_urls() {
    let server = TestServer::start().await;
    let store = server.store(Duration::from_secs(2));

    let nested = Url::parse(&format!("{}root/sub/leaf/", server.base_url)).unwrap();
    let parent = Url::parse(&format!("{}root/sub/", server.base_url)).unwrap();
    let root = Url::parse(&format!("{}root/", server.base_url)).unwrap();
    let server_root = Url::parse(&server.base_url).unwrap();

    store.mark_known_collection(&server_root);
    store.mark_known_collection(&root);
    store.mark_known_collection(&parent);
    store.mark_known_collection(&nested);

    store.evict_known_collection_and_ancestors(&nested);

    assert!(!store.is_known_collection(&nested));
    assert!(!store.is_known_collection(&parent));
    assert!(!store.is_known_collection(&root));
    assert!(!store.is_known_collection(&server_root));

    // Also verify eviction terminates cleanly at origin root even if URL sits above server_url.
    let origin_root = Url::parse(&format!(
        "{}://{}:{}/",
        server_root.scheme(),
        server_root.host_str().unwrap(),
        server_root.port_or_known_default().unwrap()
    ))
    .unwrap();
    store.mark_known_collection(&origin_root);
    store.evict_known_collection_and_ancestors(&origin_root);
    assert!(!store.is_known_collection(&origin_root));
}

#[tokio::test]
async fn webdav_multi_page_list_issues_only_one_propfind() {
    let server = TestServer::start().await;
    let store = server.store(Duration::from_secs(2));

    let seed_key = SyncObjectKey::parse("sona-sync/v1/vault-many/item-0000.sync").unwrap();
    store
        .put_if_absent(&seed_key, Bytes::from_static(b"0"))
        .await
        .unwrap();

    {
        let mut data = server.state.0.lock().unwrap();
        let sample_path = data.objects.keys().next().unwrap().clone();
        let parent_dir = sample_path.rsplit_once('/').unwrap().0.to_string();
        for idx in 1..=1_004usize {
            data.objects.insert(
                format!("{parent_dir}/item-{idx:04}.sync"),
                (vec![1], format!("\"etag-{idx}\"")),
            );
        }
        data.requests.clear();
    }

    let prefix = sona_core::sync::SyncObjectPrefix::parse("sona-sync/v1/vault-many").unwrap();
    let page1 = store.list(&prefix, None).await.unwrap();
    assert_eq!(page1.objects.len(), 1_000);
    assert!(page1.continuation.is_some());

    let propfinds_after_page1 = server
        .state
        .0
        .lock()
        .unwrap()
        .requests
        .iter()
        .filter(|req| req.method == "PROPFIND")
        .count();
    assert_eq!(propfinds_after_page1, 1);

    let page2 = store
        .list(&prefix, page1.continuation.as_deref())
        .await
        .unwrap();
    assert_eq!(page2.objects.len(), 5);
    assert!(page2.continuation.is_none());

    let propfinds_after_page2 = server
        .state
        .0
        .lock()
        .unwrap()
        .requests
        .iter()
        .filter(|req| req.method == "PROPFIND")
        .count();
    assert_eq!(
        propfinds_after_page2, propfinds_after_page1,
        "Subsequent page reads must reuse cached snapshot without extra PROPFIND calls"
    );
}

#[tokio::test]
async fn webdav_status_401_and_403_return_object_store_auth() {
    let app = Router::new().fallback(|req: axum::http::Request<Body>| async move {
        if req.method() == "GET" {
            return response(StatusCode::UNAUTHORIZED, &[], Body::empty(), None);
        }
        response(StatusCode::FORBIDDEN, &[], Body::empty(), None)
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let password = format!("test-auth-{}", addr.port());
    let config =
        WebDavObjectStoreConfig::new(format!("http://{addr}/dav/"), "root", "alice", &password)
            .unwrap();
    let store = WebDavObjectStore::new(config).unwrap();

    let key = SyncObjectKey::parse("sona-sync/v1/vault-auth/file.sync").unwrap();
    let get_err = store.get(&key).await.unwrap_err();
    assert!(
        matches!(get_err, sona_core::sync::SyncError::ObjectStoreAuth(_)),
        "expected ObjectStoreAuth on 401, got: {get_err:?}"
    );

    let prefix = sona_core::sync::SyncObjectPrefix::parse("sona-sync/v1/vault-auth").unwrap();
    let list_err = store.list(&prefix, None).await.unwrap_err();
    assert!(
        matches!(list_err, sona_core::sync::SyncError::ObjectStoreAuth(_)),
        "expected ObjectStoreAuth on 403 PROPFIND, got: {list_err:?}"
    );
}

#[tokio::test]
async fn server_ignoring_if_none_match_wildcard_uses_preflight_guard_and_still_enforces_cas() {
    let server = TestServer::start().await;
    {
        let mut data = server.state.0.lock().unwrap();
        data.ignore_put_if_none_match = true;
        data.omit_put_etag = true;
        data.omit_head_etag = true;
        data.conflict_on_missing_if_match = true;
        data.unquoted_etags = true;
    }
    let store = server.store(Duration::from_secs(2));

    let capabilities = store.probe().await.unwrap();
    assert!(capabilities.conditional_create);
    assert!(capabilities.compare_and_swap);
    assert!(capabilities.delete);

    let key = SyncObjectKey::parse("sona-sync/v1/vault-a/manifest.sync").unwrap();
    let first_etag = match store
        .put_if_absent(&key, Bytes::from_static(b"initial"))
        .await
        .unwrap()
    {
        SyncPutResult::Created { etag: Some(etag) } => etag,
        other => panic!("unexpected create result: {other:?}"),
    };

    // Even though the server ignores If-None-Match: *, pre-flight HEAD/PROPFIND prevents overwrite.
    let duplicate = store
        .put_if_absent(&key, Bytes::from_static(b"overwrite-attempt"))
        .await
        .unwrap();
    assert!(matches!(duplicate, SyncPutResult::AlreadyExists { .. }));
    assert_eq!(
        store.get(&key).await.unwrap().unwrap().bytes.as_ref(),
        b"initial"
    );

    // Unprobed restored store instance must also guard against overwriting existing keys.
    let restored_store = server.store(Duration::from_secs(2));
    let duplicate_cas_none = restored_store
        .compare_and_swap(&key, None, Bytes::from_static(b"cas-none-overwrite"))
        .await
        .unwrap();
    assert!(matches!(
        duplicate_cas_none,
        SyncPutResult::AlreadyExists { .. }
    ));
    assert_eq!(
        restored_store
            .get(&key)
            .await
            .unwrap()
            .unwrap()
            .bytes
            .as_ref(),
        b"initial"
    );

    // CAS with mismatched ETag still returns Conflict, and matching ETag succeeds.
    assert!(matches!(
        store
            .compare_and_swap(&key, Some("\"wrong\""), Bytes::from_static(b"bad"))
            .await
            .unwrap(),
        SyncPutResult::Conflict { .. }
    ));
    let updated_etag = match store
        .compare_and_swap(&key, Some(&first_etag), Bytes::from_static(b"updated"))
        .await
        .unwrap()
    {
        SyncPutResult::Created { etag: Some(etag) } => etag,
        other => panic!("unexpected CAS update result: {other:?}"),
    };

    // Deleting the object then calling CAS with the stale ETag returns Conflict on 409.
    assert_eq!(
        store.delete(&key, Some(&updated_etag)).await.unwrap(),
        SyncDeleteResult::Deleted
    );
    assert!(matches!(
        store
            .compare_and_swap(&key, Some(&updated_etag), Bytes::from_static(b"stale"))
            .await
            .unwrap(),
        SyncPutResult::Conflict { current_etag: None }
    ));
}

#[tokio::test]
async fn compliant_server_skips_preflight_head_after_probe_confirms_if_none_match() {
    let server = TestServer::start().await;
    let store = server.store(Duration::from_secs(2));
    store.probe().await.unwrap();
    server.state.0.lock().unwrap().requests.clear();

    let key = SyncObjectKey::parse("sona-sync/v1/vault-fast/file.sync").unwrap();
    store
        .put_if_absent(&key, Bytes::from_static(b"fast-path"))
        .await
        .unwrap();

    let requests = server.state.0.lock().unwrap().requests.clone();
    assert!(
        !requests.iter().any(|req| req.method == "HEAD"),
        "compliant servers must not issue extra HEAD requests after probe() confirms If-None-Match: *"
    );
}
