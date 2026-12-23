use reqwest::header::RANGE;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sona_core::network::{
    MeteredDownloadDecision, MeteredDownloadPolicy, NetworkProxyConfig,
    global_network_proxy_config, sanitize_proxy_error_text,
};
use sona_core::runtime::logging::{redacted_endpoint, sanitize_log_text};
use std::io::{Read, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use thiserror::Error;
use tokio::fs::OpenOptions;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio::sync::Notify;

/// Sticky, multi-waiter cancellation handle shared across streaming,
/// integrity verification, and archive extraction phases.
#[derive(Clone, Default, Debug)]
pub struct DownloadCancellation {
    cancelled: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl DownloadCancellation {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        if !self.cancelled.swap(true, Ordering::SeqCst) {
            self.notify.notify_waiters();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.cancelled, &other.cancelled)
    }

    pub async fn cancelled(&self) {
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.is_cancelled() {
                return;
            }
            notified.await;
            if self.is_cancelled() {
                return;
            }
        }
    }
}

pub(crate) struct NotifyBridgeGuard {
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for NotifyBridgeGuard {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

pub(crate) fn bridge_notify_to_cancellation(
    notify: Arc<Notify>,
) -> (DownloadCancellation, NotifyBridgeGuard) {
    let cancel = DownloadCancellation::new();
    let cancel_for_task = cancel.clone();
    let handle = tokio::spawn(async move {
        notify.notified().await;
        cancel_for_task.cancel();
    });
    (cancel, NotifyBridgeGuard { handle })
}

const MAX_REDIRECTS: usize = 5;
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
const READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
const MAX_TOTAL_STREAM_RESUMES: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadFileOperation {
    CreateModelsDirectory,
    CreateInstallDirectory,
    AcquireInstallLock,
    InspectInstall,
    RemoveInstallFile,
    RemoveInstallDirectory,
    HashFile,
    Publish,
    OpenArchive,
    ExtractArchive,
    RemoveArchive,
}

impl std::fmt::Display for DownloadFileOperation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let value = match self {
            Self::CreateModelsDirectory => "create models directory",
            Self::CreateInstallDirectory => "create model install directory",
            Self::AcquireInstallLock => "acquire model install lock",
            Self::InspectInstall => "inspect model install",
            Self::RemoveInstallFile => "remove model file",
            Self::RemoveInstallDirectory => "remove model directory",
            Self::HashFile => "hash file",
            Self::Publish => "publish download",
            Self::OpenArchive => "open archive",
            Self::ExtractArchive => "extract archive",
            Self::RemoveArchive => "remove archive",
        };
        formatter.write_str(value)
    }
}

#[derive(Error, Debug)]
pub enum DownloadError {
    #[error("Network error: {0}")]
    Network(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Download cancelled")]
    Cancelled,
    #[error("Download blocked by metered network policy")]
    MeteredNetworkBlocked,
    #[error("Range not satisfiable: server reset download")]
    RangeNotSatisfiable,
    #[error("Download failed with status: {0}")]
    HttpStatus(reqwest::StatusCode),
    #[error("Downloaded file hash mismatch for {path}: expected {expected}, got {actual}")]
    HashMismatch {
        path: PathBuf,
        expected: String,
        actual: String,
    },
    #[error("Download already in progress by another process")]
    AlreadyInProgress,
    #[error("Failed to create HTTP client: {reason}")]
    HttpClient { reason: String },
    #[error("{0}")]
    Validation(String),
    #[error(transparent)]
    FileSystem(DownloadFileSystemError),
}

impl From<reqwest::Error> for DownloadError {
    fn from(error: reqwest::Error) -> Self {
        Self::Network(sona_core::network::sanitize_global_proxy_error_text(
            &error.without_url().to_string(),
        ))
    }
}

impl DownloadError {
    pub fn from_reqwest_with_proxy(error: reqwest::Error, proxy: &NetworkProxyConfig) -> Self {
        Self::Network(sanitize_proxy_error_text(
            &error.without_url().to_string(),
            proxy,
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadFileSystemError {
    pub operation: DownloadFileOperation,
    pub path: PathBuf,
    pub target: Option<PathBuf>,
    pub reason: String,
}

impl std::fmt::Display for DownloadFileSystemError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "Failed to {} for {}",
            self.operation,
            self.path.display()
        )?;
        if let Some(target) = &self.target {
            write!(formatter, " -> {}", target.display())?;
        }
        write!(formatter, ": {}", self.reason)
    }
}

impl std::error::Error for DownloadFileSystemError {}

impl DownloadError {
    pub fn file_system(
        operation: DownloadFileOperation,
        path: impl Into<PathBuf>,
        reason: impl Into<String>,
    ) -> Self {
        Self::FileSystem(DownloadFileSystemError {
            operation,
            path: path.into(),
            target: None,
            reason: reason.into(),
        })
    }

    pub fn file_system_with_target(
        operation: DownloadFileOperation,
        path: impl Into<PathBuf>,
        target: impl Into<PathBuf>,
        reason: impl Into<String>,
    ) -> Self {
        let target = target.into();
        Self::FileSystem(DownloadFileSystemError {
            operation,
            path: path.into(),
            target: Some(target.clone()),
            reason: reason.into(),
        })
    }
}

pub fn temporary_download_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(".download");
    PathBuf::from(s)
}

#[derive(Clone)]
pub struct DownloadClient {
    client: reqwest::Client,
    proxy: NetworkProxyConfig,
}

impl DownloadClient {
    pub fn try_new() -> Result<Self, DownloadError> {
        Self::from_proxy_config(&global_network_proxy_config())
    }

    fn build_with_redirect_policy(
        proxy: &NetworkProxyConfig,
        redirect_policy: reqwest::redirect::Policy,
    ) -> Result<Self, DownloadError> {
        let builder = reqwest::Client::builder()
            .user_agent("Sona/1.0")
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .redirect(redirect_policy);
        let builder = apply_proxy_to_reqwest_builder(builder, proxy)?;
        Ok(Self {
            client: builder.build().map_err(|error| DownloadError::HttpClient {
                reason: sanitize_proxy_error_text(&error.to_string(), proxy),
            })?,
            proxy: proxy.clone(),
        })
    }

    pub fn from_proxy_config(proxy: &NetworkProxyConfig) -> Result<Self, DownloadError> {
        Self::build_with_redirect_policy(
            proxy,
            reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() > MAX_REDIRECTS {
                    return attempt.error("too many model download redirects");
                }
                let started_with_https = attempt
                    .previous()
                    .first()
                    .is_some_and(|url| url.scheme() == "https");
                if started_with_https && attempt.url().scheme() != "https" {
                    return attempt.error("model download redirect cannot downgrade HTTPS");
                }
                attempt.follow()
            }),
        )
    }

    pub fn from_proxy_config_without_redirects(
        proxy: &NetworkProxyConfig,
    ) -> Result<Self, DownloadError> {
        Self::build_with_redirect_policy(proxy, reqwest::redirect::Policy::none())
    }

    pub async fn download_file(
        &self,
        url: &str,
        temp_path: &Path,
        notify: Arc<Notify>,
        on_progress: Option<Box<dyn FnMut(u64, u64) + Send>>,
    ) -> Result<(), DownloadError> {
        download_file(&self.client, url, temp_path, notify, on_progress)
            .await
            .map_err(|err| match err {
                DownloadError::Network(msg) => {
                    DownloadError::Network(sanitize_proxy_error_text(&msg, &self.proxy))
                }
                other => other,
            })
    }
    pub fn http_client(&self) -> &reqwest::Client {
        &self.client
    }

    pub(crate) fn proxy_config(&self) -> &NetworkProxyConfig {
        &self.proxy
    }
}

/// Applies Sona's unified [`NetworkProxyConfig`] to a `reqwest::ClientBuilder`.
pub fn apply_proxy_to_reqwest_builder(
    builder: reqwest::ClientBuilder,
    proxy: &NetworkProxyConfig,
) -> Result<reqwest::ClientBuilder, DownloadError> {
    sona_core::apply_network_proxy_to_reqwest_builder!(builder, proxy).map_err(|reason| {
        DownloadError::HttpClient {
            reason: sanitize_proxy_error_text(&reason, proxy),
        }
    })
}

pub async fn remove_download_file(temp_path: &Path) {
    let _ = tokio::fs::remove_file(temp_path).await;
    let mut sidecar = temp_path.as_os_str().to_os_string();
    sidecar.push(".source");
    let _ = tokio::fs::remove_file(PathBuf::from(sidecar)).await;
}

pub async fn complete_download_file(
    temp_path: &Path,
    final_path: &Path,
    expected_sha256: Option<&str>,
) -> Result<(), DownloadError> {
    let result = async {
        verify_download_file(temp_path, expected_sha256).await?;
        publish_download_file(temp_path, final_path).await
    }
    .await;

    match result {
        Ok(()) => {
            log::info!(
                "[ModelDownload] Download completed and published: {}",
                final_path.display()
            );
            Ok(())
        }
        Err(error) => {
            log::error!(
                "[ModelDownload] Complete download failed for {}: {}",
                final_path.display(),
                error
            );
            remove_download_file(temp_path).await;
            Err(error)
        }
    }
}

pub async fn verify_download_file(
    temp_path: &Path,
    expected_sha256: Option<&str>,
) -> Result<(), DownloadError> {
    verify_download_file_with_cancel(temp_path, expected_sha256, &DownloadCancellation::new()).await
}

pub async fn verify_download_file_with_cancel(
    temp_path: &Path,
    expected_sha256: Option<&str>,
    cancel: &DownloadCancellation,
) -> Result<(), DownloadError> {
    if cancel.is_cancelled() {
        return Err(DownloadError::Cancelled);
    }
    if let Some(expected_hash) = expected_sha256 {
        let actual_hash = sha256_file_with_cancel(temp_path, cancel).await?;
        if !actual_hash.eq_ignore_ascii_case(expected_hash) {
            log::error!(
                "[ModelDownload] Hash mismatch for {}: expected {}, got {}",
                temp_path.display(),
                expected_hash,
                actual_hash
            );
            return Err(DownloadError::HashMismatch {
                path: temp_path.to_path_buf(),
                expected: expected_hash.to_string(),
                actual: actual_hash,
            });
        }
    }
    Ok(())
}

pub async fn sha256_file(path: &Path) -> Result<String, DownloadError> {
    sha256_file_with_cancel(path, &DownloadCancellation::new()).await
}

pub async fn sha256_file_with_cancel(
    path: &Path,
    cancel: &DownloadCancellation,
) -> Result<String, DownloadError> {
    if cancel.is_cancelled() {
        return Err(DownloadError::Cancelled);
    }
    let path_owned = path.to_path_buf();
    let join_path = path_owned.clone();
    let cancel_clone = cancel.clone();

    tokio::task::spawn_blocking(move || {
        let mut file = std::fs::File::open(&path_owned).map_err(|error| {
            DownloadError::file_system(
                DownloadFileOperation::HashFile,
                &path_owned,
                error.to_string(),
            )
        })?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0_u8; 256 * 1024];

        loop {
            if cancel_clone.is_cancelled() {
                return Err(DownloadError::Cancelled);
            }
            let read = file.read(&mut buffer).map_err(|error| {
                DownloadError::file_system(
                    DownloadFileOperation::HashFile,
                    &path_owned,
                    error.to_string(),
                )
            })?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }

        if cancel_clone.is_cancelled() {
            return Err(DownloadError::Cancelled);
        }
        Ok(hex::encode(hasher.finalize()))
    })
    .await
    .map_err(|error| {
        DownloadError::file_system(
            DownloadFileOperation::HashFile,
            join_path,
            format!("Failed to join hash task: {error}"),
        )
    })?
}

pub async fn publish_download_file(
    temp_path: &Path,
    final_path: &Path,
) -> Result<(), DownloadError> {
    if tokio::fs::try_exists(final_path).await.map_err(|error| {
        DownloadError::file_system_with_target(
            DownloadFileOperation::Publish,
            temp_path,
            final_path,
            error.to_string(),
        )
    })? {
        tokio::fs::remove_file(final_path).await.map_err(|error| {
            DownloadError::file_system_with_target(
                DownloadFileOperation::Publish,
                temp_path,
                final_path,
                error.to_string(),
            )
        })?;
    }
    tokio::fs::rename(temp_path, final_path)
        .await
        .map_err(|error| {
            DownloadError::file_system_with_target(
                DownloadFileOperation::Publish,
                temp_path,
                final_path,
                error.to_string(),
            )
        })?;
    Ok(())
}

pub async fn download_file(
    client: &reqwest::Client,
    url: &str,
    temp_path: &Path,
    notify: Arc<Notify>,
    mut on_progress: Option<Box<dyn FnMut(u64, u64) + Send>>,
) -> Result<(), DownloadError> {
    // Acquire an exclusive lock on the download file BEFORE establishing any
    // network connection. This lets us fail fast with AlreadyInProgress
    // instead of wasting a TCP connection and downloading bytes we cannot use.
    let mut file = tokio::select! {
        biased;
        _ = notify.notified() => {
            return Err(DownloadError::Cancelled);
        }
        res = open_and_lock_download_file(temp_path) => res?,
    };

    log::info!(
        "[ModelDownload] Starting download from {} to {}",
        sona_core::runtime::logging::redacted_endpoint(url),
        temp_path.display()
    );

    let max_retries = 3;
    let mut attempt = 0;
    let mut total_stream_resumes = 0usize;

    loop {
        // Read the current on-disk size from the already-open handle so we
        // know whether to request a byte range for resumption.
        let current_size = file.metadata().await.map(|m| m.len()).unwrap_or(0);

        let mut request = client.get(url);
        if current_size > 0 {
            request = request.header(RANGE, format!("bytes={}-", current_size));
        }

        let res_result = tokio::select! {
            biased;
            _ = notify.notified() => {
                return Err(DownloadError::Cancelled);
            }
            res = request.send() => res,
        };
        let res = match res_result {
            Ok(r) => r,
            Err(e) => {
                if attempt < max_retries {
                    attempt += 1;
                    log::warn!(
                        "[ModelDownload] Download network error (attempt {}/{}): {}",
                        attempt,
                        max_retries,
                        sanitize_log_text(&e.without_url().to_string())
                    );
                    tokio::select! {
                        biased;
                        _ = notify.notified() => {
                            return Err(DownloadError::Cancelled);
                        }
                        _ = tokio::time::sleep(std::time::Duration::from_secs(1 << (attempt - 1))) => {}
                    }
                    continue;
                }
                return Err(DownloadError::from(e));
            }
        };

        if res.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
            if current_size == 0 {
                return Err(DownloadError::HttpStatus(res.status()));
            }
            // The server does not recognise our byte range; truncate the
            // partial file in-place and restart from the beginning.
            file.set_len(0).await?;
            file.seek(SeekFrom::Start(0)).await?;
            continue;
        }

        if !res.status().is_success() {
            return Err(DownloadError::HttpStatus(res.status()));
        }

        let is_partial = res.status() == reqwest::StatusCode::PARTIAL_CONTENT;
        let content_length = res.content_length().unwrap_or(0);
        let total_size = if is_partial {
            current_size + content_length
        } else {
            content_length
        };

        // Position the file cursor before streaming begins.
        if is_partial {
            // Resume: append after the bytes already on disk.
            file.seek(SeekFrom::End(0)).await?;
        } else {
            // Full response: overwrite from the beginning.
            file.set_len(0).await?;
            file.seek(SeekFrom::Start(0)).await?;
        }

        let mut writer = tokio::io::BufWriter::new(&mut file);
        use futures_util::StreamExt;
        let mut stream = res.bytes_stream();
        let mut downloaded: u64 = if is_partial { current_size } else { 0 };

        let mut stream_error = None;
        let mut cancelled = false;

        tokio::select! {
            biased;
            _ = notify.notified() => {
                cancelled = true;
            }
            res = async {
                while let Some(item) = stream.next().await {
                    match item {
                        Ok(chunk) => {
                            if let Err(e) = writer.write_all(&chunk).await {
                                return Err(DownloadError::Io(e));
                            }
                            downloaded += chunk.len() as u64;
                            if let Some(cb) = on_progress.as_mut() {
                                cb(downloaded, total_size);
                            }
                        }
                        Err(e) => {
                            return Err(DownloadError::from(e));
                        }
                    }
                }
                Ok(())
            } => {
                if let Err(e) = res {
                    stream_error = Some(e);
                }
            }
        };

        writer.flush().await?;
        // Drop the writer to release the &mut borrow before calling sync_all.
        drop(writer);
        file.sync_all().await?;

        if cancelled {
            return Err(DownloadError::Cancelled);
        }

        if let Some(e) = stream_error {
            if downloaded > current_size {
                attempt = 0;
            }
            if attempt < max_retries
                && total_stream_resumes < MAX_TOTAL_STREAM_RESUMES
                && matches!(e, DownloadError::Network(_))
            {
                attempt += 1;
                total_stream_resumes += 1;
                tokio::select! {
                    biased;
                    _ = notify.notified() => {
                        return Err(DownloadError::Cancelled);
                    }
                    _ = tokio::time::sleep(std::time::Duration::from_secs(1 << (attempt - 1))) => {}
                }
                continue;
            }
            return Err(e);
        }

        return Ok(());
    }
}

/// Opens `temp_path` for reading and writing (creating it if absent) and
/// acquires an exclusive byte-range lock on the file handle.
///
/// Failing early here — before any network activity — means a competing
/// download (e.g. the GUI) is detected without wasting a TCP connection.
pub(crate) async fn open_and_lock_download_file(
    temp_path: &Path,
) -> Result<tokio::fs::File, DownloadError> {
    if let Some(parent) = temp_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    // Open for both reading and writing so that a single handle supports
    // seek, truncation, and streaming writes across all retry attempts.
    // `.truncate(false)` is intentional: any existing partial download bytes
    // are preserved for resumption; truncation is performed explicitly inside
    // the download loop when the server returns a full (non-partial) response.
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(temp_path)
        .await?;

    use fs3::FileExt;
    let std_file = file.into_std().await;
    if std_file.try_lock_exclusive().is_err() {
        return Err(DownloadError::AlreadyInProgress);
    }
    Ok(tokio::fs::File::from_std(std_file))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkStatusSnapshot {
    pub is_metered: bool,
    pub source: String,
}

/// Detects whether the current active OS network connection is metered.
pub async fn detect_metered_network() -> NetworkStatusSnapshot {
    #[cfg(target_os = "windows")]
    {
        tokio::task::spawn_blocking(detect_windows_metered_network)
            .await
            .unwrap_or_else(|_| NetworkStatusSnapshot {
                is_metered: false,
                source: "unknown".to_string(),
            })
    }
    #[cfg(target_os = "linux")]
    {
        detect_linux_metered_network().await
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        NetworkStatusSnapshot {
            is_metered: false,
            source: "unknown".to_string(),
        }
    }
}

#[cfg(target_os = "windows")]
fn detect_windows_metered_network() -> NetworkStatusSnapshot {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};

    let result =
        (|| -> windows::core::Result<bool> {
            let profile = NetworkInformation::GetInternetConnectionProfile()?;
            let cost = profile.GetConnectionCost()?;
            let cost_type = cost.NetworkCostType()?;
            let roaming = cost.Roaming().unwrap_or(false);
            Ok(roaming
                || cost_type == NetworkCostType::Fixed
                || cost_type == NetworkCostType::Variable)
        })();

    match result {
        Ok(metered) => NetworkStatusSnapshot {
            is_metered: metered,
            source: "windows".to_string(),
        },
        Err(_) => NetworkStatusSnapshot {
            is_metered: false,
            source: "unknown".to_string(),
        },
    }
}

#[cfg(target_os = "linux")]
async fn detect_linux_metered_network() -> NetworkStatusSnapshot {
    let mut cmd = tokio::process::Command::new("busctl");
    cmd.args([
        "get-property",
        "org.freedesktop.NetworkManager",
        "/org/freedesktop/NetworkManager",
        "org.freedesktop.NetworkManager",
        "Metered",
    ])
    .kill_on_drop(true);
    let command = cmd.output();

    if let Ok(Ok(out)) = tokio::time::timeout(std::time::Duration::from_secs(2), command).await
        && out.status.success()
    {
        let stdout = String::from_utf8_lossy(&out.stdout);
        // NetworkManager NM_METERED: 1 = YES, 3 = GUESS_YES
        let metered = stdout
            .split_whitespace()
            .last()
            .is_some_and(|val| val == "1" || val == "3");
        return NetworkStatusSnapshot {
            is_metered: metered,
            source: "linux".to_string(),
        };
    }

    NetworkStatusSnapshot {
        is_metered: false,
        source: "unknown".to_string(),
    }
}

/// Evaluates [`MeteredDownloadPolicy`] against the active OS network status.
/// Returns `Err(DownloadError::MeteredNetworkBlocked)` when blocked by policy.
pub async fn enforce_metered_download_policy(
    policy: MeteredDownloadPolicy,
    allow_metered: bool,
) -> Result<MeteredDownloadDecision, DownloadError> {
    let status = detect_metered_network().await;
    let decision = policy.evaluate(status.is_metered, allow_metered);
    if decision == MeteredDownloadDecision::Block {
        return Err(DownloadError::MeteredNetworkBlocked);
    }
    Ok(decision)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyProbeResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub tested_url: String,
    pub error: Option<String>,
}

fn validate_probe_target_url(
    target_url: Option<&str>,
    reject_local_or_lan: bool,
) -> Result<String, String> {
    let raw = target_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("https://github.com");
    if raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Target URL must not contain whitespace or control characters".to_string());
    }
    let parsed = reqwest::Url::parse(raw).map_err(|err| {
        format!(
            "Invalid target URL: {}",
            sanitize_log_text(&err.to_string())
        )
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("Target URL must use http:// or https://".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Target URL must not include embedded credentials".to_string());
    }
    let Some(host) = parsed.host_str().filter(|h| !h.is_empty()) else {
        return Err("Target URL must include a valid host".to_string());
    };
    if reject_local_or_lan && sona_core::runtime::network::is_local_or_lan_host_str(host) {
        return Err("Target URL must not point to a local or private network host".to_string());
    }
    Ok(parsed.to_string())
}

/// Tests connectivity through the provided [`NetworkProxyConfig`] against a target URL.
pub async fn probe_proxy_connection(
    proxy: &NetworkProxyConfig,
    target_url: Option<&str>,
) -> ProxyProbeResult {
    probe_proxy_connection_with_options(proxy, target_url, false).await
}

/// Tests connectivity through the provided [`NetworkProxyConfig`], optionally rejecting
/// local/LAN targets (intended for IPC/FFI boundaries).
pub async fn probe_proxy_connection_with_options(
    proxy: &NetworkProxyConfig,
    target_url: Option<&str>,
    reject_local_or_lan: bool,
) -> ProxyProbeResult {
    let start = std::time::Instant::now();
    let tested_url = match validate_probe_target_url(target_url, reject_local_or_lan) {
        Ok(url) => url,
        Err(err) => {
            return ProxyProbeResult {
                ok: false,
                latency_ms: start.elapsed().as_millis() as u64,
                tested_url: target_url
                    .map(redacted_endpoint)
                    .unwrap_or_else(|| "https://github.com".to_string()),
                error: Some(err),
            };
        }
    };

    let client = match DownloadClient::from_proxy_config_without_redirects(proxy) {
        Ok(client) => client,
        Err(err) => {
            return ProxyProbeResult {
                ok: false,
                latency_ms: start.elapsed().as_millis() as u64,
                tested_url,
                error: Some(sanitize_proxy_error_text(&err.to_string(), proxy)),
            };
        }
    };

    let response = client
        .http_client()
        .head(&tested_url)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await;

    let latency_ms = start.elapsed().as_millis() as u64;
    match response {
        Ok(resp) if resp.status().is_success() || resp.status().is_redirection() => {
            ProxyProbeResult {
                ok: true,
                latency_ms,
                tested_url,
                error: None,
            }
        }
        Ok(resp) => ProxyProbeResult {
            ok: false,
            latency_ms,
            tested_url,
            error: Some(format!("HTTP {}", resp.status())),
        },
        Err(err) => ProxyProbeResult {
            ok: false,
            latency_ms,
            tested_url,
            error: Some(sanitize_proxy_error_text(&err.to_string(), proxy)),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn temporary_download_path_uses_sibling_file() {
        let path = temporary_download_path(Path::new("C:/models/silero_vad.onnx"));

        assert_eq!(path, Path::new("C:/models/silero_vad.onnx.download"));
    }

    #[tokio::test]
    async fn remove_download_file_removes_temp_without_touching_final() {
        let dir = tempfile::tempdir().unwrap();
        let final_path = dir.path().join("silero_vad.onnx");
        let temp_path = dir.path().join("silero_vad.onnx.download");
        tokio::fs::write(&final_path, b"old-good").await.unwrap();
        tokio::fs::write(&temp_path, b"partial").await.unwrap();

        remove_download_file(&temp_path).await;

        assert_eq!(tokio::fs::read(&final_path).await.unwrap(), b"old-good");
        assert!(!temp_path.exists());
    }

    #[tokio::test]
    async fn publish_download_file_replaces_final_only_after_temp_exists() {
        let dir = tempfile::tempdir().unwrap();
        let final_path = dir.path().join("silero_vad.onnx");
        let temp_path = dir.path().join("silero_vad.onnx.download");
        tokio::fs::write(&final_path, b"old").await.unwrap();
        tokio::fs::write(&temp_path, b"complete").await.unwrap();

        publish_download_file(&temp_path, &final_path)
            .await
            .unwrap();

        assert_eq!(tokio::fs::read(&final_path).await.unwrap(), b"complete");
        assert!(!temp_path.exists());
    }

    #[tokio::test]
    async fn complete_download_file_keeps_final_and_removes_temp_when_hash_mismatches() {
        let dir = tempfile::tempdir().unwrap();
        let final_path = dir.path().join("silero_vad.onnx");
        let temp_path = dir.path().join("silero_vad.onnx.download");
        tokio::fs::write(&final_path, b"old-good").await.unwrap();
        tokio::fs::write(&temp_path, b"wrong").await.unwrap();

        let result = complete_download_file(
            &temp_path,
            &final_path,
            Some("eebbf6457e46a7f63acdf9b97390f790ba443d60cfa44b607da7e5c40aa1cc1d"),
        )
        .await;

        assert!(matches!(result, Err(DownloadError::HashMismatch { .. })));
        assert_eq!(tokio::fs::read(&final_path).await.unwrap(), b"old-good");
        assert!(!temp_path.exists());
    }

    #[tokio::test]
    async fn complete_download_file_accepts_matching_hash_before_replacing_final() {
        let dir = tempfile::tempdir().unwrap();
        let final_path = dir.path().join("silero_vad.onnx");
        let temp_path = dir.path().join("silero_vad.onnx.download");
        tokio::fs::write(&final_path, b"old").await.unwrap();
        tokio::fs::write(&temp_path, b"complete").await.unwrap();

        complete_download_file(
            &temp_path,
            &final_path,
            Some("eebbf6457e46a7f63acdf9b97390f790ba443d60cfa44b607da7e5c40aa1cc1d"),
        )
        .await
        .unwrap();

        assert_eq!(tokio::fs::read(&final_path).await.unwrap(), b"complete");
        assert!(!temp_path.exists());
    }

    #[tokio::test]
    async fn complete_download_file_removes_temp_when_publish_fails() {
        let dir = tempfile::tempdir().unwrap();
        let temp_path = dir.path().join("silero_vad.onnx.download");
        let final_path = dir.path().join("missing-parent").join("silero_vad.onnx");
        tokio::fs::write(&temp_path, b"complete").await.unwrap();

        let result = complete_download_file(&temp_path, &final_path, None).await;

        let DownloadError::FileSystem(context) = result.unwrap_err() else {
            panic!("expected contextual publish failure");
        };
        assert_eq!(context.operation, DownloadFileOperation::Publish);
        assert_eq!(context.path, temp_path);
        assert_eq!(context.target.as_deref(), Some(final_path.as_path()));
        assert!(!temp_path.exists());
    }

    #[tokio::test]
    async fn concurrent_calls_return_already_in_progress() {
        use axum::{Router, routing::get};
        use fs3::FileExt;
        use std::sync::Arc;
        use tokio::fs::File;
        use tokio::net::TcpListener;
        use tokio::sync::Notify;

        let dir = tempfile::tempdir().unwrap();
        let temp_path = dir.path().join("test.onnx.download");

        // Start a dummy axum server to satisfy the network request
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://{}/test", addr);

        let app = Router::new().route("/test", get(|| async { "dummy content" }));
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        // Pre-create and lock the file
        let file = File::create(&temp_path).await.unwrap();
        let std_file = file.try_clone().await.unwrap().into_std().await;
        std_file.try_lock_exclusive().unwrap();

        let client = reqwest::Client::new();
        let notify = Arc::new(Notify::new());

        // This should fail with AlreadyInProgress
        let result = download_file(&client, &url, &temp_path, notify, None).await;

        assert!(matches!(result, Err(DownloadError::AlreadyInProgress)));
    }

    #[tokio::test]
    async fn download_client_sets_sona_user_agent() {
        use axum::http::{HeaderMap, header::USER_AGENT};
        use axum::{Router, routing::get};
        use std::sync::{Arc, Mutex};
        use tokio::net::TcpListener;

        let seen_user_agent = Arc::new(Mutex::new(None));
        let seen_user_agent_for_route = seen_user_agent.clone();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://{addr}/model.onnx");
        let app = Router::new().route(
            "/model.onnx",
            get(move |headers: HeaderMap| {
                let seen_user_agent = seen_user_agent_for_route.clone();
                async move {
                    *seen_user_agent.lock().unwrap() = headers
                        .get(USER_AGENT)
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_string);
                    "model bytes"
                }
            }),
        );
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let dir = tempfile::tempdir().unwrap();
        let temp_path = dir.path().join("model.onnx.download");
        let notify = Arc::new(Notify::new());
        let client = DownloadClient::try_new().unwrap();

        client
            .download_file(&url, &temp_path, notify, None)
            .await
            .unwrap();

        assert_eq!(seen_user_agent.lock().unwrap().as_deref(), Some("Sona/1.0"));
    }

    #[tokio::test]
    async fn probe_proxy_connection_rejects_local_targets_and_does_not_follow_redirects() {
        use axum::http::{HeaderValue, StatusCode, header::LOCATION};
        use axum::{Router, routing::any};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::net::TcpListener;

        let direct_proxy = NetworkProxyConfig {
            mode: sona_core::network::NetworkProxyMode::Direct,
            ..Default::default()
        };

        let rejected_local = probe_proxy_connection_with_options(
            &direct_proxy,
            Some("http://127.0.0.1:8080/health"),
            true,
        )
        .await;
        assert!(!rejected_local.ok);
        assert!(rejected_local.error.unwrap_or_default().contains("local"));

        let rejected_metadata = probe_proxy_connection_with_options(
            &direct_proxy,
            Some("http://169.254.169.254/latest/meta-data"),
            true,
        )
        .await;
        assert!(!rejected_metadata.ok);

        let trap_hits = Arc::new(AtomicUsize::new(0));
        let trap_hits_route = trap_hits.clone();
        let trap_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let trap_addr = trap_listener.local_addr().unwrap();
        let trap_app = Router::new().route(
            "/secret",
            any(move || {
                let trap_hits_route = trap_hits_route.clone();
                async move {
                    trap_hits_route.fetch_add(1, Ordering::SeqCst);
                    "secret"
                }
            }),
        );
        tokio::spawn(async move {
            let _ = axum::serve(trap_listener, trap_app).await;
        });

        let redirect_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let redirect_addr = redirect_listener.local_addr().unwrap();
        let trap_location = format!("http://{trap_addr}/secret");
        let redirect_app = Router::new().route(
            "/redirect",
            any(move || {
                let loc = trap_location.clone();
                async move {
                    (
                        StatusCode::FOUND,
                        [(LOCATION, HeaderValue::from_str(&loc).unwrap())],
                        "",
                    )
                }
            }),
        );
        tokio::spawn(async move {
            let _ = axum::serve(redirect_listener, redirect_app).await;
        });

        let probe_url = format!("http://{redirect_addr}/redirect");
        let result =
            probe_proxy_connection_with_options(&direct_proxy, Some(&probe_url), false).await;
        assert!(result.ok, "{result:?}");
        assert_eq!(trap_hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn download_client_redacts_proxy_password_on_error() {
        let proxy = NetworkProxyConfig {
            mode: sona_core::network::NetworkProxyMode::Custom,
            url: "http://127.0.0.1:1".to_string(),
            username: Some("alice".to_string()),
            password: Some("super_s3cr3t_pw".to_string()),
        };
        let client = DownloadClient::from_proxy_config(&proxy).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let temp_path = dir.path().join("model.onnx.download");
        let err = client
            .download_file(
                "https://example.invalid/model.onnx",
                &temp_path,
                Arc::new(Notify::new()),
                None,
            )
            .await
            .unwrap_err();
        let msg = err.to_string();
        assert!(!msg.contains("super_s3cr3t_pw"), "leaked password: {msg}");
    }

    #[tokio::test]
    async fn download_cancellation_is_sticky_and_wakes_multiple_waiters() {
        let cancel = DownloadCancellation::new();
        let c1 = cancel.clone();
        let c2 = cancel.clone();

        let waiter1 = tokio::spawn(async move {
            c1.cancelled().await;
            c1.is_cancelled()
        });
        let waiter2 = tokio::spawn(async move {
            c2.cancelled().await;
            c2.is_cancelled()
        });
        tokio::task::yield_now().await;

        cancel.cancel();
        cancel.cancel(); // idempotent

        assert!(waiter1.await.unwrap());
        assert!(waiter2.await.unwrap());
        // Already cancelled: subsequent `.cancelled().await` resolves immediately.
        tokio::time::timeout(std::time::Duration::from_millis(50), cancel.cancelled())
            .await
            .expect("sticky cancellation should resolve immediately");
    }

    #[tokio::test]
    async fn sha256_file_with_cancel_aborts_when_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("payload.bin");
        tokio::fs::write(&path, vec![0xAB; 512 * 1024])
            .await
            .unwrap();

        let cancel = DownloadCancellation::new();
        cancel.cancel();

        let err = sha256_file_with_cancel(&path, &cancel).await.unwrap_err();
        assert!(matches!(err, DownloadError::Cancelled));
    }
}
