use std::fs::File;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;

use crate::downloads::{
    DownloadClient, DownloadError, DownloadFileOperation, remove_download_file,
    temporary_download_path, verify_download_file,
};
use crate::mirror::{DownloadMirror, MirrorPreferences, download_candidates_for_preferences};
use crate::models::{ModelDownloadProgress, ModelDownloadStage};
use sona_core::runtime::cuda_addon::{
    CudaAddonInspection, CudaAddonManifest, EXPECTED_CUDA_ADDON_LLAMA_CPP_REF,
    EXPECTED_CUDA_ADDON_SHERPA_ONNX_VERSION, activate_cuda_addon_directory, deactivate_cuda_addon,
};

const DEFAULT_CUDA_ADDON_VERSION: &str = "0.3.1";
const DEFAULT_CUDA_REPO: &str = "AirSodaz/sona";
const CUDA_ADDON_RELEASES_API: &str =
    "https://api.github.com/repos/AirSodaz/sona/releases?per_page=100";
const CUDA_ADDON_MANIFEST_ASSET_NAME: &str = "cuda-addon-manifest.json";
// GitHub asset requests routinely take ~10s on high-latency links, so the
// per-request budget must stay above that or every lookup reports a timeout.
const RELEASE_REQUEST_TIMEOUT: Duration = Duration::from_secs(25);
const RELEASE_SCAN_TIMEOUT: Duration = Duration::from_secs(60);
const RELEASE_CACHE_TTL: Duration = Duration::from_secs(10 * 60);
const RELEASE_FAILURE_CACHE_TTL: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatibleCudaAddonRelease {
    pub version: String,
    pub cuda_version: String,
    pub download_url: String,
    pub sha256: String,
}

/// Distinguishes "no release matches this client" from "the lookup itself failed",
/// so the UI can keep an installed addon usable when only the probe is broken.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CudaAddonReleaseError {
    #[error("failed to query CUDA addon releases: {0}")]
    QueryFailed(String),
    #[error("invalid CUDA addon release response: {0}")]
    InvalidResponse(String),
    #[error("failed to inspect {count} CUDA addon release manifest(s): {last_error}")]
    ManifestInspectionFailed { count: usize, last_error: String },
    #[error("timed out inspecting CUDA addon release metadata after {0} seconds")]
    TimedOut(u64),
    #[error(
        "no compatible CUDA addon release found for {platform} (llama.cpp {llama_cpp_ref}, sherpa-onnx {sherpa_onnx_version})"
    )]
    NoCompatibleRelease {
        platform: String,
        llama_cpp_ref: String,
        sherpa_onnx_version: String,
    },
}

struct CachedReleaseLookup {
    key: String,
    expires_at: Instant,
    result: Result<CompatibleCudaAddonRelease, CudaAddonReleaseError>,
}

/// The release scan is unauthenticated against `api.github.com`, which allows 60
/// requests per hour per IP. Results are memoized so repeated settings reads and
/// concurrent callers cost at most one scan.
static RELEASE_CACHE: LazyLock<Mutex<Option<CachedReleaseLookup>>> =
    LazyLock::new(|| Mutex::new(None));
static RELEASE_LOOKUP_LOCK: LazyLock<tokio::sync::Mutex<()>> =
    LazyLock::new(|| tokio::sync::Mutex::new(()));

fn mirror_cache_key_with_generation(prefs: &MirrorPreferences, proxy_generation: u64) -> String {
    format!(
        "{}:{}:{proxy_generation}",
        prefs.github_mirror.as_str(),
        prefs
            .github_custom_mirror_url
            .as_deref()
            .unwrap_or_default()
    )
}

fn mirror_cache_key(prefs: &MirrorPreferences) -> String {
    mirror_cache_key_with_generation(prefs, sona_core::network::network_proxy_generation())
}

fn cached_release_lookup(
    key: &str,
) -> Option<Result<CompatibleCudaAddonRelease, CudaAddonReleaseError>> {
    let guard = RELEASE_CACHE.lock().ok()?;
    let cached = guard.as_ref()?;
    if cached.key != key || cached.expires_at <= Instant::now() {
        return None;
    }
    Some(cached.result.clone())
}

fn store_release_lookup(
    key: &str,
    result: &Result<CompatibleCudaAddonRelease, CudaAddonReleaseError>,
) {
    let ttl = if result.is_ok() {
        RELEASE_CACHE_TTL
    } else {
        RELEASE_FAILURE_CACHE_TTL
    };
    if let Ok(mut guard) = RELEASE_CACHE.lock() {
        *guard = Some(CachedReleaseLookup {
            key: key.to_string(),
            expires_at: Instant::now() + ttl,
            result: result.clone(),
        });
    }
}

enum FetchReleaseError {
    Transport(String),
    InvalidJson(String),
    TimedOut,
}

impl FetchReleaseError {
    fn into_message(self) -> String {
        match self {
            Self::Transport(msg) | Self::InvalidJson(msg) => msg,
            Self::TimedOut => format!(
                "timed out inspecting CUDA addon release metadata after {} seconds",
                RELEASE_SCAN_TIMEOUT.as_secs()
            ),
        }
    }
}

async fn fetch_release_json<T: serde::de::DeserializeOwned>(
    client: &DownloadClient,
    url: &str,
    prefs: &MirrorPreferences,
    accept: Option<&str>,
    deadline: Instant,
) -> Result<T, FetchReleaseError> {
    let mut last_error: Option<FetchReleaseError> = None;
    for candidate in download_candidates_for_preferences(url, prefs, None) {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return Err(FetchReleaseError::TimedOut);
        };
        let timeout = remaining.min(RELEASE_REQUEST_TIMEOUT);
        let endpoint = sona_core::runtime::logging::redacted_endpoint(&candidate);
        let mut request = client.http_client().get(&candidate).timeout(timeout);
        if let Some(accept) = accept {
            request = request.header(reqwest::header::ACCEPT, accept);
        }
        match request.send().await {
            Ok(response) => match response.error_for_status() {
                Ok(response) => match response.text().await {
                    Ok(body) => match serde_json::from_str::<T>(&body) {
                        Ok(parsed) => return Ok(parsed),
                        Err(error) => {
                            last_error = Some(FetchReleaseError::InvalidJson(format!(
                                "Invalid JSON from {endpoint}: {error}"
                            )));
                        }
                    },
                    Err(error) => {
                        let msg = sona_core::network::sanitize_global_proxy_error_text(
                            &error.without_url().to_string(),
                        );
                        last_error = Some(FetchReleaseError::Transport(format!(
                            "Failed to read {endpoint}: {msg}"
                        )));
                    }
                },
                Err(error) => {
                    let msg = sona_core::network::sanitize_global_proxy_error_text(
                        &error.without_url().to_string(),
                    );
                    last_error = Some(FetchReleaseError::Transport(format!(
                        "Request to {endpoint} failed: {msg}"
                    )));
                }
            },
            Err(error) => {
                let msg = sona_core::network::sanitize_global_proxy_error_text(
                    &error.without_url().to_string(),
                );
                last_error = Some(FetchReleaseError::Transport(format!(
                    "Request to {endpoint} failed: {msg}"
                )));
            }
        }
    }
    Err(last_error.unwrap_or_else(|| {
        FetchReleaseError::Transport(format!(
            "Request to {} failed",
            sona_core::runtime::logging::redacted_endpoint(url)
        ))
    }))
}

pub async fn find_compatible_cuda_addon_release(
    client: &DownloadClient,
    target_os: &str,
    target_arch: &str,
    mirror: DownloadMirror,
) -> Result<CompatibleCudaAddonRelease, CudaAddonReleaseError> {
    find_compatible_cuda_addon_release_with_preferences(
        client,
        target_os,
        target_arch,
        &mirror.to_preferences(),
    )
    .await
}

pub async fn find_compatible_cuda_addon_release_with_preferences(
    client: &DownloadClient,
    target_os: &str,
    target_arch: &str,
    mirror_prefs: &MirrorPreferences,
) -> Result<CompatibleCudaAddonRelease, CudaAddonReleaseError> {
    find_compatible_cuda_addon_release_from_api(
        client,
        CUDA_ADDON_RELEASES_API,
        target_os,
        target_arch,
        mirror_prefs,
    )
    .await
}

async fn find_compatible_cuda_addon_release_from_api(
    client: &DownloadClient,
    api_url: &str,
    target_os: &str,
    target_arch: &str,
    mirror_prefs: &MirrorPreferences,
) -> Result<CompatibleCudaAddonRelease, CudaAddonReleaseError> {
    let cache_key = format!(
        "{api_url}|{target_os}-{target_arch}|{}",
        mirror_cache_key(mirror_prefs)
    );
    if let Some(result) = cached_release_lookup(&cache_key) {
        return result;
    }

    // Single flight: concurrent status reads share one scan instead of racing.
    let _scan = RELEASE_LOOKUP_LOCK.lock().await;
    if let Some(result) = cached_release_lookup(&cache_key) {
        return result;
    }

    let result =
        scan_compatible_cuda_addon_release(client, api_url, target_os, target_arch, mirror_prefs)
            .await;
    store_release_lookup(&cache_key, &result);
    result
}

fn is_published_cuda_addon_release(release: &serde_json::Value) -> bool {
    release.get("draft").and_then(serde_json::Value::as_bool) != Some(true)
        && release
            .get("prerelease")
            .and_then(serde_json::Value::as_bool)
            != Some(true)
        && release
            .get("tag_name")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|tag| tag.starts_with("cuda-addon-v"))
}

fn release_manifest_asset_url(release: &serde_json::Value) -> Option<&str> {
    release
        .get("assets")
        .and_then(serde_json::Value::as_array)
        .and_then(|assets| {
            assets.iter().find_map(|asset| {
                if asset.get("name")?.as_str()? == CUDA_ADDON_MANIFEST_ASSET_NAME {
                    asset.get("browser_download_url")?.as_str()
                } else {
                    None
                }
            })
        })
}

async fn scan_compatible_cuda_addon_release(
    client: &DownloadClient,
    api_url: &str,
    target_os: &str,
    target_arch: &str,
    mirror_prefs: &MirrorPreferences,
) -> Result<CompatibleCudaAddonRelease, CudaAddonReleaseError> {
    let deadline = Instant::now() + RELEASE_SCAN_TIMEOUT;
    let releases: Vec<serde_json::Value> = fetch_release_json(
        client,
        api_url,
        mirror_prefs,
        Some("application/vnd.github+json"),
        deadline,
    )
    .await
    .map_err(|err| match err {
        FetchReleaseError::TimedOut => {
            CudaAddonReleaseError::TimedOut(RELEASE_SCAN_TIMEOUT.as_secs())
        }
        other => CudaAddonReleaseError::QueryFailed(other.into_message()),
    })?;

    let platform_key = format!("{target_os}-{target_arch}");

    for release in releases {
        if !is_published_cuda_addon_release(&release) {
            continue;
        }
        let Some(tag_name) = release.get("tag_name").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let Some(asset_url) = release_manifest_asset_url(&release) else {
            continue;
        };
        if Instant::now() >= deadline {
            return Err(CudaAddonReleaseError::TimedOut(
                RELEASE_SCAN_TIMEOUT.as_secs(),
            ));
        }
        // Network/HTTP failures mean release metadata is no longer trustworthy:
        // fail fast instead of burning the scan budget. Incompatible JSON schemas
        // on individual releases are skipped so older compatible releases remain reachable.
        let manifest: CudaAddonManifest = match fetch_release_json(
            client,
            asset_url,
            mirror_prefs,
            None,
            deadline,
        )
        .await
        {
            Ok(manifest) => manifest,
            Err(FetchReleaseError::TimedOut) => {
                return Err(CudaAddonReleaseError::TimedOut(
                    RELEASE_SCAN_TIMEOUT.as_secs(),
                ));
            }
            Err(FetchReleaseError::InvalidJson(reason)) => {
                log::warn!(
                    "[CudaAddon] Skipping release {tag_name} with incompatible manifest: {reason}"
                );
                continue;
            }
            Err(FetchReleaseError::Transport(last_error)) => {
                return Err(CudaAddonReleaseError::ManifestInspectionFailed {
                    count: 1,
                    last_error,
                });
            }
        };
        let expected_tag = format!("cuda-addon-v{}", manifest.addon_version);
        if manifest.schema_version != 1
            || tag_name != expected_tag.as_str()
            || manifest.llama_cpp_ref.as_deref() != Some(EXPECTED_CUDA_ADDON_LLAMA_CPP_REF)
            || manifest.sherpa_onnx_version.as_deref()
                != Some(EXPECTED_CUDA_ADDON_SHERPA_ONNX_VERSION)
        {
            continue;
        }
        let Some(platform) = manifest.platforms.get(&platform_key) else {
            continue;
        };
        if !platform.url.starts_with("https://")
            || platform.sha256.len() != 64
            || !platform.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            continue;
        }
        return Ok(CompatibleCudaAddonRelease {
            version: manifest.addon_version,
            cuda_version: manifest.cuda_version,
            download_url: platform.url.clone(),
            sha256: platform.sha256.clone(),
        });
    }

    Err(CudaAddonReleaseError::NoCompatibleRelease {
        platform: platform_key,
        llama_cpp_ref: EXPECTED_CUDA_ADDON_LLAMA_CPP_REF.to_string(),
        sherpa_onnx_version: EXPECTED_CUDA_ADDON_SHERPA_ONNX_VERSION.to_string(),
    })
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::*;
    use axum::extract::{Path as AxumPath, State};
    use axum::http::StatusCode;
    use axum::routing::{MethodRouter, get};
    use axum::{Json, Router};
    use serde_json::{Value, json};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Clone)]
    struct ServerState {
        manifest_url: String,
        releases_hits: Arc<AtomicUsize>,
    }

    struct TestServer {
        address: std::net::SocketAddr,
        releases_hits: Arc<AtomicUsize>,
    }

    impl TestServer {
        fn releases_url(&self) -> String {
            format!("http://{}/releases", self.address)
        }
    }

    async fn releases(State(state): State<ServerState>) -> Json<Value> {
        state.releases_hits.fetch_add(1, Ordering::SeqCst);
        Json(json!([
            {
                "tag_name": "cuda-addon-v0.4.0",
                "draft": false,
                "prerelease": false,
                "assets": [{ "name": "cuda-addon-manifest.json", "browser_download_url": format!("{}/mismatch", state.manifest_url) }]
            },
            {
                "tag_name": "cuda-addon-v0.3.0",
                "draft": false,
                "prerelease": false,
                "assets": [{ "name": "cuda-addon-manifest.json", "browser_download_url": format!("{}/compatible", state.manifest_url) }]
            }
        ]))
    }

    async fn manifest(AxumPath(kind): AxumPath<String>) -> Json<Value> {
        let llama_ref = if kind == "compatible" {
            EXPECTED_CUDA_ADDON_LLAMA_CPP_REF
        } else {
            "old-ref"
        };
        Json(json!({
            "schemaVersion": 1,
            "addonVersion": if kind == "compatible" { "0.3.0" } else { "0.4.0" },
            "cudaVersion": "12.4",
            "llamaCppRef": llama_ref,
            "sherpaOnnxVersion": EXPECTED_CUDA_ADDON_SHERPA_ONNX_VERSION,
            "platforms": {
                "windows-x86_64": {
                    "filename": "sona-cuda-addon.tar.gz",
                    "url": "https://example.org/sona-cuda-addon.tar.gz",
                    "sha256": "a".repeat(64),
                    "sizeBytes": 100
                }
            }
        }))
    }

    async fn unavailable_manifest() -> (StatusCode, &'static str) {
        (StatusCode::INTERNAL_SERVER_ERROR, "")
    }

    async fn start_server(manifest_route: MethodRouter<ServerState>) -> TestServer {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let releases_hits = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route("/releases", get(releases))
            .route("/manifest/{kind}", manifest_route)
            .with_state(ServerState {
                manifest_url: format!("http://{address}/manifest"),
                releases_hits: releases_hits.clone(),
            });
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        TestServer {
            address,
            releases_hits,
        }
    }

    #[tokio::test]
    async fn selects_latest_release_matching_client_dependencies_and_platform() {
        let server = start_server(get(manifest)).await;

        let release = find_compatible_cuda_addon_release_from_api(
            &DownloadClient::try_new().unwrap(),
            &server.releases_url(),
            "windows",
            "x86_64",
            &DownloadMirror::Direct.to_preferences(),
        )
        .await
        .unwrap();

        assert_eq!(release.version, "0.3.0");
        assert_eq!(release.cuda_version, "12.4");
        assert_eq!(
            release.download_url,
            "https://example.org/sona-cuda-addon.tar.gz"
        );
        assert_eq!(release.sha256, "a".repeat(64));
        assert_eq!(server.releases_hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn release_lookup_is_memoized() {
        let server = start_server(get(manifest)).await;
        let client = DownloadClient::try_new().unwrap();

        for _ in 0..3 {
            find_compatible_cuda_addon_release_from_api(
                &client,
                &server.releases_url(),
                "windows",
                "x86_64",
                &DownloadMirror::Direct.to_preferences(),
            )
            .await
            .unwrap();
        }

        assert_eq!(server.releases_hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn incompatible_manifest_json_is_skipped_and_cache_tracks_proxy_generation() {
        async fn mixed_manifest(AxumPath(kind): AxumPath<String>) -> (StatusCode, Json<Value>) {
            if kind == "mismatch" {
                return (StatusCode::OK, Json(json!({ "unexpected": "schema" })));
            }
            (StatusCode::OK, manifest(AxumPath(kind)).await)
        }

        let server = start_server(get(mixed_manifest)).await;
        let release = find_compatible_cuda_addon_release_from_api(
            &DownloadClient::try_new().unwrap(),
            &server.releases_url(),
            "windows",
            "x86_64",
            &DownloadMirror::Direct.to_preferences(),
        )
        .await
        .expect("incompatible JSON manifest should be skipped in favor of older release");
        assert_eq!(release.version, "0.3.0");
        assert_eq!(server.releases_hits.load(Ordering::SeqCst), 1);

        let prefs = DownloadMirror::Direct.to_preferences();
        let key_gen1 = mirror_cache_key_with_generation(&prefs, 1);
        let key_gen2 = mirror_cache_key_with_generation(&prefs, 2);
        assert_ne!(key_gen1, key_gen2);
        assert_eq!(
            cached_release_lookup(&format!(
                "https://unit.test/releases|windows-x86_64|{key_gen1}"
            )),
            None
        );
        store_release_lookup(
            &format!("https://unit.test/releases|windows-x86_64|{key_gen1}"),
            &Ok(release.clone()),
        );
        assert!(
            cached_release_lookup(&format!(
                "https://unit.test/releases|windows-x86_64|{key_gen1}"
            ))
            .is_some()
        );
        assert_eq!(
            cached_release_lookup(&format!(
                "https://unit.test/releases|windows-x86_64|{key_gen2}"
            )),
            None
        );
    }

    #[tokio::test]
    async fn manifest_fetch_failure_is_reported_as_lookup_failure() {
        let server = start_server(get(unavailable_manifest)).await;

        let error = find_compatible_cuda_addon_release_from_api(
            &DownloadClient::try_new().unwrap(),
            &server.releases_url(),
            "windows",
            "x86_64",
            &DownloadMirror::Direct.to_preferences(),
        )
        .await
        .unwrap_err();

        assert!(
            matches!(
                error,
                CudaAddonReleaseError::ManifestInspectionFailed { count: 1, .. }
            ),
            "{error:?}"
        );
    }

    #[test]
    fn sync_staged_directory_removes_stale_files_and_replaces_existing() {
        let root = tempfile::tempdir().unwrap();
        let staging = root.path().join("staging");
        let target = root.path().join("target");
        std::fs::create_dir_all(target.join("nested")).unwrap();
        std::fs::write(target.join("cudart64_110.dll"), b"stale").unwrap();
        std::fs::write(target.join("nested").join("old.txt"), b"stale").unwrap();
        std::fs::write(target.join("cudart64_12.dll"), b"old-v12").unwrap();

        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join("cudart64_12.dll"), b"new-v12").unwrap();
        std::fs::write(staging.join("cublas64_12.dll"), b"new-cublas").unwrap();

        sync_staged_directory(&staging, &target).unwrap();

        assert!(!target.join("cudart64_110.dll").exists());
        assert!(!target.join("nested").exists());
        assert_eq!(
            std::fs::read(target.join("cudart64_12.dll")).unwrap(),
            b"new-v12"
        );
        assert_eq!(
            std::fs::read(target.join("cublas64_12.dll")).unwrap(),
            b"new-cublas"
        );
    }

    #[test]
    fn ensure_target_entries_writable_succeeds_for_writable_target() {
        let root = tempfile::tempdir().unwrap();
        let staging = root.path().join("staging");
        let target = root.path().join("target");
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(staging.join("cudart64_12.dll"), b"new").unwrap();
        std::fs::write(target.join("cudart64_12.dll"), b"old").unwrap();
        std::fs::write(target.join("stale.dll"), b"stale").unwrap();

        ensure_target_entries_writable(&staging, &target).unwrap();
        publish_staged_cuda_addon(&staging, &target).unwrap();
        assert_eq!(
            std::fs::read(target.join("cudart64_12.dll")).unwrap(),
            b"new"
        );
        assert!(!target.join("stale.dll").exists());
    }
}

pub fn default_cuda_addon_download_url(
    version: Option<&str>,
    repo: Option<&str>,
    target_os: &str,
) -> Option<String> {
    let ver = version.unwrap_or(DEFAULT_CUDA_ADDON_VERSION);
    let r = repo.unwrap_or(DEFAULT_CUDA_REPO);
    let tag = format!("cuda-addon-v{ver}");

    match target_os {
        "windows" => Some(format!(
            "https://github.com/{r}/releases/download/{tag}/sona-cuda-addon-v{ver}-windows-x64.tar.gz"
        )),
        "linux" => Some(format!(
            "https://github.com/{r}/releases/download/{tag}/sona-cuda-addon-v{ver}-linux-x64.tar.gz"
        )),
        _ => None,
    }
}

pub async fn download_and_install_cuda_addon<F>(
    client: &DownloadClient,
    target_dir: &Path,
    download_url: &str,
    expected_sha256: Option<&str>,
    mirror: DownloadMirror,
    cancel_notify: Arc<Notify>,
    on_progress: F,
) -> Result<CudaAddonInspection, DownloadError>
where
    F: FnMut(ModelDownloadProgress) + Send + 'static,
{
    download_and_install_cuda_addon_with_prepare(
        client,
        target_dir,
        download_url,
        expected_sha256,
        mirror,
        cancel_notify,
        on_progress,
        || async { Ok(()) },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn download_and_install_cuda_addon_with_prepare<F, P, Fut>(
    client: &DownloadClient,
    target_dir: &Path,
    download_url: &str,
    expected_sha256: Option<&str>,
    mirror: DownloadMirror,
    cancel_notify: Arc<Notify>,
    on_progress: F,
    prepare_before_install: P,
) -> Result<CudaAddonInspection, DownloadError>
where
    F: FnMut(ModelDownloadProgress) + Send + 'static,
    P: FnMut() -> Fut + Send,
    Fut: std::future::Future<Output = Result<(), String>> + Send,
{
    download_and_install_cuda_addon_with_prepare_and_preferences(
        client,
        target_dir,
        download_url,
        expected_sha256,
        &mirror.to_preferences(),
        cancel_notify,
        on_progress,
        prepare_before_install,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn download_and_install_cuda_addon_with_prepare_and_preferences<F, P, Fut>(
    client: &DownloadClient,
    target_dir: &Path,
    download_url: &str,
    expected_sha256: Option<&str>,
    mirror_prefs: &MirrorPreferences,
    cancel_notify: Arc<Notify>,
    on_progress: F,
    mut prepare_before_install: P,
) -> Result<CudaAddonInspection, DownloadError>
where
    F: FnMut(ModelDownloadProgress) + Send + 'static,
    P: FnMut() -> Fut + Send,
    Fut: std::future::Future<Output = Result<(), String>> + Send,
{
    let candidates = download_candidates_for_preferences(download_url, mirror_prefs, None);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp_archive_path = target_dir
        .parent()
        .unwrap_or(target_dir)
        .join(format!(".cuda-addon-{timestamp}.tar.gz"));
    let temp_download_path = temporary_download_path(&temp_archive_path);

    std::fs::create_dir_all(target_dir.parent().unwrap_or(target_dir)).map_err(|error| {
        DownloadError::file_system(
            DownloadFileOperation::CreateInstallDirectory,
            target_dir,
            error.to_string(),
        )
    })?;

    let progress = Arc::new(Mutex::new(on_progress));
    let mut last_error = None;
    let mut downloaded = false;

    for (candidate_index, candidate_url) in candidates.iter().enumerate() {
        if candidate_index > 0 {
            remove_download_file(&temp_download_path).await;
        }
        let notify = cancel_notify.clone();
        let download_progress = progress.clone();
        let download_result = client
            .download_file(
                candidate_url,
                &temp_download_path,
                notify,
                Some(Box::new(move |downloaded, total| {
                    report_progress(
                        &download_progress,
                        ModelDownloadProgress {
                            stage: ModelDownloadStage::Downloading,
                            downloaded_bytes: downloaded,
                            total_bytes: total,
                        },
                    );
                })),
            )
            .await;
        match download_result {
            Ok(()) => {
                if let Some(expected_sha) = expected_sha256 {
                    report_progress(
                        &progress,
                        ModelDownloadProgress {
                            stage: ModelDownloadStage::Verifying,
                            downloaded_bytes: 0,
                            total_bytes: 0,
                        },
                    );
                    match verify_download_file(&temp_download_path, Some(expected_sha)).await {
                        Ok(()) => {
                            downloaded = true;
                            break;
                        }
                        Err(error @ DownloadError::HashMismatch { .. }) => {
                            log::warn!(
                                "[CudaAddon] Hash mismatch from {}, trying next candidate",
                                sona_core::runtime::logging::redacted_endpoint(candidate_url)
                            );
                            remove_download_file(&temp_download_path).await;
                            last_error = Some(error);
                            continue;
                        }
                        Err(error) => {
                            remove_download_file(&temp_download_path).await;
                            return Err(error);
                        }
                    }
                }
                downloaded = true;
                break;
            }
            Err(DownloadError::Cancelled) => {
                remove_download_file(&temp_download_path).await;
                return Err(DownloadError::Cancelled);
            }
            Err(error) => {
                remove_download_file(&temp_download_path).await;
                last_error = Some(error);
            }
        }
    }

    if !downloaded {
        remove_download_file(&temp_download_path).await;
        return Err(last_error.unwrap_or(DownloadError::Cancelled));
    }

    if let Err(error) = tokio::fs::rename(&temp_download_path, &temp_archive_path).await {
        remove_download_file(&temp_download_path).await;
        return Err(DownloadError::file_system(
            DownloadFileOperation::Publish,
            &temp_archive_path,
            error.to_string(),
        ));
    }

    if let Err(reason) = prepare_before_install().await {
        let _ = tokio::fs::remove_file(&temp_archive_path).await;
        return Err(DownloadError::Validation(reason));
    }

    report_progress(
        &progress,
        ModelDownloadProgress {
            stage: ModelDownloadStage::Installing,
            downloaded_bytes: 0,
            total_bytes: 0,
        },
    );
    let extract_archive_path = temp_archive_path.clone();
    let extract_target_dir = target_dir.to_path_buf();
    let staging_dir = target_dir
        .parent()
        .unwrap_or(target_dir)
        .join(format!(".cuda-staging-{timestamp}"));
    let staging_dir_clone = staging_dir.clone();

    let extract_res = tokio::task::spawn_blocking(move || {
        extract_cuda_addon_to_staging(&extract_archive_path, &staging_dir_clone)?;
        deactivate_cuda_addon();
        publish_staged_cuda_addon(&staging_dir_clone, &extract_target_dir)
    })
    .await;

    let _ = tokio::fs::remove_file(&temp_archive_path).await;
    let _ = tokio::fs::remove_dir_all(&staging_dir).await;

    match extract_res {
        Ok(res) => res?,
        Err(error) => {
            return Err(DownloadError::file_system(
                DownloadFileOperation::ExtractArchive,
                target_dir,
                format!("Join error during extraction: {error}"),
            ));
        }
    }
    let inspection = activate_cuda_addon_directory(target_dir).map_err(|error| {
        DownloadError::file_system(
            DownloadFileOperation::Publish,
            target_dir,
            error.to_string(),
        )
    })?;

    Ok(inspection)
}

fn extract_cuda_addon_to_staging(
    archive_path: &Path,
    staging_dir: &Path,
) -> Result<(), DownloadError> {
    if staging_dir.exists() {
        let _ = std::fs::remove_dir_all(staging_dir);
    }
    std::fs::create_dir_all(staging_dir).map_err(|error| {
        DownloadError::file_system(
            DownloadFileOperation::CreateInstallDirectory,
            staging_dir,
            error.to_string(),
        )
    })?;

    let file = File::open(archive_path).map_err(|error| {
        DownloadError::file_system(
            DownloadFileOperation::OpenArchive,
            archive_path,
            error.to_string(),
        )
    })?;

    let mut magic = [0u8; 3];
    let is_gzip = {
        use std::io::Read;
        let mut f = File::open(archive_path).map_err(|error| {
            DownloadError::file_system(
                DownloadFileOperation::OpenArchive,
                archive_path,
                error.to_string(),
            )
        })?;
        f.read_exact(&mut magic).is_ok() && magic[0] == 0x1f && magic[1] == 0x8b
    };

    let file_name = archive_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();

    if is_gzip || file_name.ends_with(".tar.gz") || file_name.ends_with(".tgz") {
        let tar = flate2::read::GzDecoder::new(file);
        let mut archive = tar::Archive::new(tar);
        archive.unpack(staging_dir).map_err(|error| {
            DownloadError::file_system(
                DownloadFileOperation::ExtractArchive,
                staging_dir,
                error.to_string(),
            )
        })?;
    } else if magic == *b"BZh" || file_name.ends_with(".tar.bz2") {
        let tar = bzip2::read::BzDecoder::new(file);
        let mut archive = tar::Archive::new(tar);
        archive.unpack(staging_dir).map_err(|error| {
            DownloadError::file_system(
                DownloadFileOperation::ExtractArchive,
                staging_dir,
                error.to_string(),
            )
        })?;
    } else {
        return Err(DownloadError::file_system(
            DownloadFileOperation::ExtractArchive,
            archive_path,
            format!("Unsupported archive format: {file_name}"),
        ));
    }

    Ok(())
}

fn publish_staged_cuda_addon(staging_dir: &Path, target_dir: &Path) -> Result<(), DownloadError> {
    if target_dir.exists()
        && let Err(lock_err) = ensure_target_entries_writable(staging_dir, target_dir)
    {
        // Keep the untouched previous addon active if Windows still holds a DLL lock.
        let _ = activate_cuda_addon_directory(target_dir);
        return Err(DownloadError::file_system(
            DownloadFileOperation::Publish,
            target_dir,
            lock_err,
        ));
    }

    std::fs::create_dir_all(target_dir).map_err(|error| {
        DownloadError::file_system(
            DownloadFileOperation::CreateInstallDirectory,
            target_dir,
            error.to_string(),
        )
    })?;

    sync_staged_directory(staging_dir, target_dir).map_err(|error| {
        DownloadError::file_system(
            DownloadFileOperation::Publish,
            target_dir,
            error.to_string(),
        )
    })?;

    let _ = std::fs::remove_dir_all(staging_dir);
    Ok(())
}

fn ensure_target_entries_writable(src: &Path, dst: &Path) -> Result<(), String> {
    if !dst.is_dir() {
        return Ok(());
    }
    let mut expected_names = std::collections::HashSet::new();
    let entries = std::fs::read_dir(src).map_err(|e| e.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        expected_names.insert(entry.file_name());
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        let dest_path = dst.join(entry.file_name());
        if ty.is_dir() {
            if dest_path.is_dir() {
                ensure_target_entries_writable(&entry.path(), &dest_path)?;
            } else if dest_path.is_file() {
                probe_file_writable(&dest_path)?;
            }
        } else if dest_path.is_file() {
            probe_file_writable(&dest_path)?;
        } else if dest_path.is_dir() {
            probe_tree_writable(&dest_path)?;
        }
    }

    let dst_entries = std::fs::read_dir(dst).map_err(|e| e.to_string())?;
    for entry in dst_entries {
        let entry = entry.map_err(|e| e.to_string())?;
        if !expected_names.contains(&entry.file_name()) {
            let stale_path = entry.path();
            if stale_path.is_dir() {
                probe_tree_writable(&stale_path)?;
            } else {
                probe_file_writable(&stale_path)?;
            }
        }
    }
    Ok(())
}

fn probe_tree_writable(dir: &Path) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.is_dir() {
            probe_tree_writable(&path)?;
        } else {
            probe_file_writable(&path)?;
        }
    }
    Ok(())
}

fn probe_file_writable(path: &Path) -> Result<(), String> {
    match std::fs::OpenOptions::new().write(true).open(path) {
        Ok(_) => Ok(()),
        Err(error)
            if error.kind() == std::io::ErrorKind::PermissionDenied
                || matches!(error.raw_os_error(), Some(5) | Some(32)) =>
        {
            Err(format!(
                "CUDA runtime file '{}' is still in use by the current session. Please restart Sona and try updating again.",
                path.display()
            ))
        }
        Err(error) => Err(format!("Failed to access '{}': {error}", path.display())),
    }
}

fn sync_staged_directory(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(dst)?;
    let mut expected_names = std::collections::HashSet::new();
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        expected_names.insert(entry.file_name());
        let ty = entry.file_type()?;
        let dest_path = dst.join(entry.file_name());
        if ty.is_dir() {
            if dest_path.is_file() {
                std::fs::remove_file(&dest_path)?;
            }
            sync_staged_directory(&entry.path(), &dest_path)?;
        } else {
            if dest_path.is_dir() {
                std::fs::remove_dir_all(&dest_path)?;
            } else if dest_path.is_file() {
                // Unlink before copying so an already-mapped shared library inode on Unix
                // is never truncated/overwritten in-place (which would risk SIGBUS).
                std::fs::remove_file(&dest_path)?;
            }
            std::fs::copy(entry.path(), &dest_path)?;
        }
    }

    // Prune files/dirs left behind by older addon versions so stale CUDA/cuDNN
    // binaries cannot conflict with the updated runtime.
    for entry in std::fs::read_dir(dst)? {
        let entry = entry?;
        if !expected_names.contains(&entry.file_name()) {
            let stale_path = entry.path();
            if stale_path.is_dir() {
                std::fs::remove_dir_all(stale_path)?;
            } else {
                std::fs::remove_file(stale_path)?;
            }
        }
    }
    Ok(())
}

fn report_progress<F>(progress: &Arc<Mutex<F>>, value: ModelDownloadProgress)
where
    F: FnMut(ModelDownloadProgress) + Send + 'static,
{
    if let Ok(mut lock) = progress.lock() {
        (*lock)(value);
    }
}
