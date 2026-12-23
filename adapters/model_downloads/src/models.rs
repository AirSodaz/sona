use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::downloads::{
    DownloadCancellation, DownloadClient, DownloadError, DownloadFileOperation,
    bridge_notify_to_cancellation, publish_download_file, sha256_file, sha256_file_with_cancel,
    temporary_download_path, verify_download_file_with_cancel,
};
use crate::failover::{
    download_file_from_candidates_with_cancellation, download_source_sidecar_path,
};
use crate::mirror::{
    DownloadMirror, DownloadSource, MirrorPreferences, detect_download_source,
    download_candidates_for_preferences,
};
use sona_core::models::downloads::{ResolvedModelDownload, resolve_model_download};
use sona_core::models::mirrors::modelscope_mirror_url;
use sona_core::network::NetworkProxyConfig;

const MAX_ARCHIVE_ENTRIES: usize = 20_000;
const MAX_ARCHIVE_FILE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_ARCHIVE_TOTAL_BYTES: u64 = 8 * 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelDownloadStage {
    Downloading,
    Verifying,
    Installing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelDownloadProgress {
    pub stage: ModelDownloadStage,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
}

pub fn installed_model_is_complete(resolved: &ResolvedModelDownload) -> bool {
    let Ok(metadata) = std::fs::symlink_metadata(&resolved.install_path) else {
        return false;
    };
    if metadata.file_type().is_symlink() {
        return false;
    }
    if resolved.model.is_multi_file() {
        return metadata.is_dir()
            && resolved.artifacts.iter().all(|artifact| {
                std::fs::symlink_metadata(&artifact.install_path).is_ok_and(|metadata| {
                    metadata.is_file() && !metadata.file_type().is_symlink() && metadata.len() > 0
                })
            });
    }
    if resolved.model.is_archive() {
        return metadata.is_dir()
            && std::fs::read_dir(&resolved.install_path)
                .is_ok_and(|entries| entries.flatten().next().is_some());
    }
    resolved
        .model
        .install_path_is_complete(true, metadata.is_file(), metadata.len())
}

pub async fn installed_model_is_valid(
    resolved: &ResolvedModelDownload,
) -> Result<bool, DownloadError> {
    if !installed_model_is_complete(resolved) {
        return Ok(false);
    }

    if resolved.model.is_archive() {
        return Ok(true);
    }

    if resolved.model.is_multi_file() {
        for artifact in &resolved.artifacts {
            let Some(expected_sha) = artifact.sha256.as_deref() else {
                continue;
            };
            let actual_sha = sha256_file(&artifact.install_path).await?;
            if !actual_sha.eq_ignore_ascii_case(expected_sha) {
                return Ok(false);
            }
        }
        return Ok(true);
    }

    let Some(expected_sha) = resolved
        .artifacts
        .first()
        .and_then(|artifact| artifact.sha256.as_deref())
    else {
        return Ok(true);
    };
    let actual_sha = sha256_file(&resolved.install_path).await?;
    Ok(actual_sha.eq_ignore_ascii_case(expected_sha))
}

pub fn remove_model_install_path(install_path: &Path) -> Result<(), DownloadError> {
    let metadata = match std::fs::symlink_metadata(install_path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(DownloadError::file_system(
                DownloadFileOperation::InspectInstall,
                install_path,
                error.to_string(),
            ));
        }
    };

    if metadata.file_type().is_dir() {
        std::fs::remove_dir_all(install_path).map_err(|error| {
            DownloadError::file_system(
                DownloadFileOperation::RemoveInstallDirectory,
                install_path,
                error.to_string(),
            )
        })
    } else {
        std::fs::remove_file(install_path).map_err(|error| {
            DownloadError::file_system(
                DownloadFileOperation::RemoveInstallFile,
                install_path,
                error.to_string(),
            )
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteModelResult {
    Deleted(PathBuf),
    NotInstalled(PathBuf),
}

/// Uninstalls an installed preset or custom model, cleaning up staging and temporary files.
pub fn delete_installed_model(
    models_dir: &Path,
    model_id: &str,
) -> Result<DeleteModelResult, DownloadError> {
    // 1. Try resolving as a known preset model
    match resolve_model_download(model_id, models_dir) {
        Ok(resolved) => {
            let mut staging = resolved.install_path.as_os_str().to_os_string();
            staging.push(".installing");
            let staging_path = PathBuf::from(staging);
            let temp_download = temporary_download_path(&resolved.download_path);
            let temp_sidecar = download_source_sidecar_path(&temp_download);

            let install_exists = resolved.install_path.exists();
            let staging_exists = staging_path.exists();
            let download_diff_exists =
                resolved.download_path != resolved.install_path && resolved.download_path.exists();
            let temp_exists = temp_download.exists();
            let sidecar_exists = temp_sidecar.exists();

            if !install_exists
                && !staging_exists
                && !download_diff_exists
                && !temp_exists
                && !sidecar_exists
            {
                return Ok(DeleteModelResult::NotInstalled(resolved.install_path));
            }

            let _install_lock = InstallLock::acquire(&resolved.install_path)?;

            if install_exists {
                remove_model_install_path(&resolved.install_path)?;
            }
            if staging_exists {
                let _ = remove_model_install_path(&staging_path);
            }
            if download_diff_exists {
                let _ = remove_model_install_path(&resolved.download_path);
            }
            if temp_exists {
                let _ = remove_model_install_path(&temp_download);
            }
            if sidecar_exists {
                let _ = remove_model_install_path(&temp_sidecar);
            }

            Ok(DeleteModelResult::Deleted(resolved.install_path))
        }
        Err(err) => {
            // 2. Fallback: handle custom local models (e.g. "custom-{stem}" or filename)
            let target_stem = model_id.strip_prefix("custom-").unwrap_or(model_id);
            if target_stem.contains('/') || target_stem.contains('\\') || target_stem.contains("..")
            {
                return Err(DownloadError::Validation(err.to_string()));
            }
            let candidate_filename = if target_stem.ends_with(".gguf") {
                target_stem.to_string()
            } else {
                format!("{target_stem}.gguf")
            };

            let candidate_path = models_dir.join(&candidate_filename);
            if candidate_path.is_file()
                && let (Ok(can_models_dir), Ok(can_candidate)) =
                    (models_dir.canonicalize(), candidate_path.canonicalize())
                && can_candidate.starts_with(&can_models_dir)
            {
                remove_model_install_path(&candidate_path)?;
                return Ok(DeleteModelResult::Deleted(candidate_path));
            }

            // Also scan models_dir for matching file stem
            if let Ok(entries) = std::fs::read_dir(models_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file()
                        && path
                            .extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("gguf"))
                        && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                        && (stem.eq_ignore_ascii_case(target_stem)
                            || stem.eq_ignore_ascii_case(model_id))
                        && let (Ok(can_models_dir), Ok(can_path)) =
                            (models_dir.canonicalize(), path.canonicalize())
                        && can_path.starts_with(&can_models_dir)
                    {
                        remove_model_install_path(&path)?;
                        return Ok(DeleteModelResult::Deleted(path));
                    }
                }
            }

            Err(DownloadError::Validation(err.to_string()))
        }
    }
}

pub async fn download_model<F>(
    resolved: &ResolvedModelDownload,
    mut on_progress: F,
) -> Result<PathBuf, DownloadError>
where
    F: FnMut(u64, u64) + Send + 'static,
{
    let notify = Arc::new(tokio::sync::Notify::new());
    let notify_clone = notify.clone();
    let ctrl_c_task = tokio::spawn(async move {
        if let Ok(()) = tokio::signal::ctrl_c().await {
            notify_clone.notify_one();
        }
    });

    let result = download_model_with_cancel(resolved, notify, move |progress| {
        if progress.stage == ModelDownloadStage::Downloading {
            on_progress(progress.downloaded_bytes, progress.total_bytes);
        }
    })
    .await;

    ctrl_c_task.abort();
    result
}

pub async fn download_model_with_cancel<F>(
    resolved: &ResolvedModelDownload,
    cancel: Arc<tokio::sync::Notify>,
    on_progress: F,
) -> Result<PathBuf, DownloadError>
where
    F: FnMut(ModelDownloadProgress) + Send + 'static,
{
    download_model_with_cancel_and_mirror(resolved, cancel, DownloadMirror::Auto, on_progress).await
}

/// Downloads a preset model, trying direct/mirror candidates per the legacy
/// single-mirror strategy.
pub async fn download_model_with_cancel_and_mirror<F>(
    resolved: &ResolvedModelDownload,
    cancel: Arc<tokio::sync::Notify>,
    mirror: DownloadMirror,
    on_progress: F,
) -> Result<PathBuf, DownloadError>
where
    F: FnMut(ModelDownloadProgress) + Send + 'static,
{
    download_model_with_options(
        resolved,
        cancel,
        &mirror.to_preferences(),
        &sona_core::network::global_network_proxy_config(),
        on_progress,
    )
    .await
}

/// Downloads a preset model using unified GitHub/HuggingFace mirror preferences
/// and network proxy settings.
pub async fn download_model_with_options<F>(
    resolved: &ResolvedModelDownload,
    cancel: Arc<tokio::sync::Notify>,
    mirror_prefs: &MirrorPreferences,
    proxy: &NetworkProxyConfig,
    on_progress: F,
) -> Result<PathBuf, DownloadError>
where
    F: FnMut(ModelDownloadProgress) + Send + 'static,
{
    let (cancellation, _bridge_guard) = bridge_notify_to_cancellation(cancel);
    download_model_with_options_and_cancellation(
        resolved,
        cancellation,
        mirror_prefs,
        proxy,
        on_progress,
    )
    .await
}

/// Downloads a preset model using unified GitHub/HuggingFace mirror preferences,
/// network proxy settings, and a sticky [`DownloadCancellation`] handle covering
/// streaming, integrity verification, and archive extraction.
pub async fn download_model_with_options_and_cancellation<F>(
    resolved: &ResolvedModelDownload,
    cancel: DownloadCancellation,
    mirror_prefs: &MirrorPreferences,
    proxy: &NetworkProxyConfig,
    on_progress: F,
) -> Result<PathBuf, DownloadError>
where
    F: FnMut(ModelDownloadProgress) + Send + 'static,
{
    if cancel.is_cancelled() {
        return Err(DownloadError::Cancelled);
    }
    tokio::fs::create_dir_all(&resolved.models_dir)
        .await
        .map_err(|error| {
            DownloadError::file_system(
                DownloadFileOperation::CreateModelsDirectory,
                &resolved.models_dir,
                error.to_string(),
            )
        })?;
    let install_lock = InstallLock::acquire(&resolved.install_path)?;

    let progress = Arc::new(Mutex::new(on_progress));
    if resolved.model.is_multi_file() {
        return download_multi_file_model(
            resolved,
            cancel,
            progress,
            install_lock,
            mirror_prefs,
            proxy,
        )
        .await;
    }
    let Some(primary_artifact) = resolved.artifacts.first() else {
        drop(install_lock);
        return Err(DownloadError::file_system(
            DownloadFileOperation::InspectInstall,
            &resolved.install_path,
            format!("Model '{}' has no download artifacts", resolved.model.id),
        ));
    };
    let primary_url = primary_artifact.url.clone();
    let source = detect_download_source(&primary_url);
    let expected_sha = primary_artifact.sha256.clone();
    let temp_download_path = temporary_download_path(&resolved.download_path);
    let alternate_url = modelscope_mirror_url(&resolved.model.id, &primary_artifact.filename);
    let candidates = download_candidates_for_preferences(&primary_url, mirror_prefs, alternate_url);

    let client = DownloadClient::from_proxy_config(proxy)?;
    let download_progress = progress.clone();
    let verifying_progress = progress.clone();
    download_from_candidates_with_guard(
        &client,
        source,
        mirror_prefs,
        &candidates,
        &temp_download_path,
        expected_sha.as_deref(),
        cancel.clone(),
        move |downloaded_bytes, total_bytes| {
            report_progress(
                &download_progress,
                ModelDownloadProgress {
                    stage: ModelDownloadStage::Downloading,
                    downloaded_bytes,
                    total_bytes,
                },
            );
        },
        move || {
            report_progress(
                &verifying_progress,
                ModelDownloadProgress {
                    stage: ModelDownloadStage::Verifying,
                    downloaded_bytes: 0,
                    total_bytes: 0,
                },
            );
        },
    )
    .await?;

    if cancel.is_cancelled() {
        return Err(DownloadError::Cancelled);
    }

    report_progress(
        &progress,
        ModelDownloadProgress {
            stage: ModelDownloadStage::Installing,
            downloaded_bytes: 0,
            total_bytes: 0,
        },
    );

    publish_download_file(&temp_download_path, &resolved.download_path).await?;

    if resolved.model.is_archive() {
        let install_result = install_tar_bz2_archive(resolved, install_lock, cancel).await;
        let remove_result = tokio::fs::remove_file(&resolved.download_path).await;
        install_result?;
        remove_result.map_err(|error| {
            DownloadError::file_system(
                DownloadFileOperation::RemoveArchive,
                &resolved.download_path,
                error.to_string(),
            )
        })?;
    }

    Ok(resolved.install_path.clone())
}

#[allow(clippy::too_many_arguments)]
async fn download_from_candidates_with_guard(
    client: &DownloadClient,
    source: DownloadSource,
    mirror_prefs: &MirrorPreferences,
    candidates: &[String],
    temp_path: &Path,
    expected_sha256: Option<&str>,
    cancel: DownloadCancellation,
    on_bytes: impl FnMut(u64, u64) + Send + 'static,
    on_verifying: impl FnMut() + Send,
) -> Result<(), DownloadError> {
    let expected_sha_owned = expected_sha256.map(ToString::to_string);
    let verify_cancel = cancel.clone();
    download_file_from_candidates_with_cancellation(
        client,
        source,
        mirror_prefs,
        candidates,
        temp_path,
        cancel,
        on_bytes,
        on_verifying,
        |path| {
            let path = path.to_path_buf();
            let sha = expected_sha_owned.clone();
            let cancel_for_verify = verify_cancel.clone();
            async move {
                verify_download_file_with_cancel(&path, sha.as_deref(), &cancel_for_verify).await
            }
        },
    )
    .await
    .map(|_| ())
}

async fn download_multi_file_model<F>(
    resolved: &ResolvedModelDownload,
    cancel: DownloadCancellation,
    progress: Arc<Mutex<F>>,
    install_lock: InstallLock,
    mirror_prefs: &MirrorPreferences,
    proxy: &NetworkProxyConfig,
) -> Result<PathBuf, DownloadError>
where
    F: FnMut(ModelDownloadProgress) + Send + 'static,
{
    if cancel.is_cancelled() {
        return Err(DownloadError::Cancelled);
    }
    let staging_path = staging_install_path(&resolved.install_path);
    if std::fs::symlink_metadata(&staging_path)
        .is_ok_and(|metadata| metadata.file_type().is_symlink() || !metadata.is_dir())
    {
        remove_model_install_path(&staging_path)?;
    }
    tokio::fs::create_dir_all(&staging_path)
        .await
        .map_err(|error| {
            DownloadError::file_system(
                DownloadFileOperation::CreateInstallDirectory,
                &staging_path,
                error.to_string(),
            )
        })?;

    let expected_total = resolved
        .artifacts
        .iter()
        .map(|artifact| artifact.size_bytes.unwrap_or(0))
        .sum::<u64>();
    let client = DownloadClient::from_proxy_config(proxy)?;
    let mut completed_bytes = 0_u64;

    for artifact in &resolved.artifacts {
        if cancel.is_cancelled() {
            return Err(DownloadError::Cancelled);
        }
        let staged_path = staging_path.join(&artifact.filename);
        let artifact_size = artifact.size_bytes.unwrap_or(0);
        if staged_artifact_is_valid(&staged_path, artifact.sha256.as_deref(), &cancel).await? {
            completed_bytes = completed_bytes.saturating_add(artifact_size);
            report_progress(
                &progress,
                ModelDownloadProgress {
                    stage: ModelDownloadStage::Downloading,
                    downloaded_bytes: completed_bytes,
                    total_bytes: expected_total,
                },
            );
            continue;
        }

        let temp_path = temporary_download_path(&staged_path);
        let completed_before_artifact = completed_bytes;
        let alternate_url = modelscope_mirror_url(&resolved.model.id, &artifact.filename);
        let source = detect_download_source(&artifact.url);
        let candidates =
            download_candidates_for_preferences(&artifact.url, mirror_prefs, alternate_url);
        let artifact_progress = progress.clone();
        let verifying_progress = progress.clone();
        download_from_candidates_with_guard(
            &client,
            source,
            mirror_prefs,
            &candidates,
            &temp_path,
            artifact.sha256.as_deref(),
            cancel.clone(),
            move |downloaded_bytes, _| {
                report_progress(
                    &artifact_progress,
                    ModelDownloadProgress {
                        stage: ModelDownloadStage::Downloading,
                        downloaded_bytes: completed_before_artifact
                            .saturating_add(downloaded_bytes.min(artifact_size)),
                        total_bytes: expected_total,
                    },
                );
            },
            move || {
                report_progress(
                    &verifying_progress,
                    ModelDownloadProgress {
                        stage: ModelDownloadStage::Verifying,
                        downloaded_bytes: completed_before_artifact,
                        total_bytes: expected_total,
                    },
                );
            },
        )
        .await?;

        if cancel.is_cancelled() {
            return Err(DownloadError::Cancelled);
        }
        crate::downloads::complete_download_file(&temp_path, &staged_path, None).await?;
        completed_bytes = completed_bytes.saturating_add(artifact_size);
    }

    if cancel.is_cancelled() {
        return Err(DownloadError::Cancelled);
    }

    report_progress(
        &progress,
        ModelDownloadProgress {
            stage: ModelDownloadStage::Installing,
            downloaded_bytes: expected_total,
            total_bytes: expected_total,
        },
    );

    remove_model_install_path(&resolved.install_path)?;
    tokio::fs::rename(&staging_path, &resolved.install_path)
        .await
        .map_err(|error| {
            DownloadError::file_system_with_target(
                DownloadFileOperation::Publish,
                &staging_path,
                &resolved.install_path,
                error.to_string(),
            )
        })?;
    drop(install_lock);

    Ok(resolved.install_path.clone())
}

async fn staged_artifact_is_valid(
    path: &Path,
    expected_sha256: Option<&str>,
    cancel: &DownloadCancellation,
) -> Result<bool, DownloadError> {
    if cancel.is_cancelled() {
        return Err(DownloadError::Cancelled);
    }
    let Ok(metadata) = tokio::fs::symlink_metadata(path).await else {
        return Ok(false);
    };
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() == 0 {
        return Ok(false);
    }
    let Some(expected_sha256) = expected_sha256 else {
        return Ok(true);
    };
    Ok(sha256_file_with_cancel(path, cancel)
        .await?
        .eq_ignore_ascii_case(expected_sha256))
}

struct InstallLock {
    file: Option<std::fs::File>,
    path: PathBuf,
}

impl InstallLock {
    fn acquire(install_path: &Path) -> Result<Self, DownloadError> {
        let mut path = install_path.as_os_str().to_os_string();
        path.push(".install.lock");
        let path = PathBuf::from(path);
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|error| {
                DownloadError::file_system(
                    DownloadFileOperation::AcquireInstallLock,
                    &path,
                    error.to_string(),
                )
            })?;
        use fs3::FileExt;
        file.try_lock_exclusive()
            .map_err(|_| DownloadError::AlreadyInProgress)?;
        Ok(Self {
            file: Some(file),
            path,
        })
    }
}

impl Drop for InstallLock {
    fn drop(&mut self) {
        drop(self.file.take());
        let _ = std::fs::remove_file(&self.path);
    }
}

fn report_progress<F>(progress: &Arc<Mutex<F>>, event: ModelDownloadProgress)
where
    F: FnMut(ModelDownloadProgress),
{
    if let Ok(mut callback) = progress.lock() {
        callback(event);
    }
}

struct CancelableReader<R> {
    inner: R,
    cancel: DownloadCancellation,
}

impl<R: Read> Read for CancelableReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Download cancelled",
            ));
        }
        self.inner.read(buf)
    }
}

async fn install_tar_bz2_archive(
    resolved: &ResolvedModelDownload,
    install_lock: InstallLock,
    cancel: DownloadCancellation,
) -> Result<(), DownloadError> {
    if cancel.is_cancelled() {
        return Err(DownloadError::Cancelled);
    }
    let archive_path = resolved.download_path.clone();
    let install_path = resolved.install_path.clone();
    let staging_path = staging_install_path(&install_path);
    remove_model_install_path(&staging_path)?;
    tokio::fs::create_dir_all(&staging_path)
        .await
        .map_err(|error| {
            DownloadError::file_system(
                DownloadFileOperation::ExtractArchive,
                &staging_path,
                error.to_string(),
            )
        })?;

    let expected_root = install_path
        .file_name()
        .ok_or_else(|| archive_error(&archive_path, &install_path, "Invalid install path"))?
        .to_owned();
    let extraction_root = expected_root.clone();
    let extraction_install_path = install_path.clone();
    let join_archive_path = archive_path.clone();
    let join_staging_path = staging_path.clone();

    tokio::task::spawn_blocking(move || {
        let _install_lock = install_lock;
        let map_extract_err = |error: io::Error| {
            if cancel.is_cancelled() && error.kind() == io::ErrorKind::Interrupted {
                DownloadError::Cancelled
            } else {
                archive_error(&archive_path, &staging_path, error)
            }
        };
        let result = (|| -> Result<(), DownloadError> {
            if cancel.is_cancelled() {
                return Err(DownloadError::Cancelled);
            }
            let file = std::fs::File::open(&archive_path).map_err(|error| {
                DownloadError::file_system_with_target(
                    DownloadFileOperation::OpenArchive,
                    &archive_path,
                    &staging_path,
                    error.to_string(),
                )
            })?;
            let buffered = std::io::BufReader::new(file);
            let cancelable = CancelableReader {
                inner: buffered,
                cancel: cancel.clone(),
            };
            let tar = bzip2::read::BzDecoder::new(cancelable);
            let mut archive = tar::Archive::new(tar);
            archive.set_preserve_permissions(false);
            archive.set_unpack_xattrs(false);
            archive.set_preserve_mtime(false);

            let mut entry_count = 0_usize;
            let mut extracted_bytes = 0_u64;
            let entries = archive.entries().map_err(&map_extract_err)?;
            for entry in entries {
                if cancel.is_cancelled() {
                    return Err(DownloadError::Cancelled);
                }
                let mut entry = entry.map_err(&map_extract_err)?;
                entry_count += 1;
                if entry_count > MAX_ARCHIVE_ENTRIES {
                    return Err(archive_error(
                        &archive_path,
                        &staging_path,
                        "Model archive has too many entries",
                    ));
                }

                let entry_type = entry.header().entry_type();
                if !entry_type.is_file() && !entry_type.is_dir() {
                    return Err(archive_error(
                        &archive_path,
                        &staging_path,
                        "Model archive contains an unsupported entry",
                    ));
                }
                let entry_path = entry.path().map_err(&map_extract_err)?;
                validate_archive_path(&entry_path, &extraction_root)
                    .map_err(|error| archive_error(&archive_path, &staging_path, error))?;

                if entry_type.is_file() {
                    let size = entry.header().size().map_err(&map_extract_err)?;
                    if size > MAX_ARCHIVE_FILE_BYTES {
                        return Err(archive_error(
                            &archive_path,
                            &staging_path,
                            "Model archive contains an oversized file",
                        ));
                    }
                    extracted_bytes = extracted_bytes.checked_add(size).ok_or_else(|| {
                        archive_error(&archive_path, &staging_path, "Model archive is too large")
                    })?;
                    if extracted_bytes > MAX_ARCHIVE_TOTAL_BYTES {
                        return Err(archive_error(
                            &archive_path,
                            &staging_path,
                            "Model archive is too large",
                        ));
                    }
                }

                if !entry.unpack_in(&staging_path).map_err(&map_extract_err)? {
                    return Err(archive_error(
                        &archive_path,
                        &staging_path,
                        "Model archive contains an invalid path",
                    ));
                }
            }

            if cancel.is_cancelled() {
                return Err(DownloadError::Cancelled);
            }

            let staged_install = staging_path.join(&extraction_root);
            if !std::fs::symlink_metadata(&staged_install).is_ok_and(|metadata| metadata.is_dir()) {
                return Err(archive_error(
                    &archive_path,
                    &extraction_install_path,
                    "Model archive did not contain the expected install directory",
                ));
            }

            remove_model_install_path(&extraction_install_path)?;
            std::fs::rename(&staged_install, &extraction_install_path)
                .map_err(|error| archive_error(&archive_path, &extraction_install_path, error))?;
            Ok(())
        })();
        let _ = remove_model_install_path(&staging_path);
        result
    })
    .await
    .map_err(|error| {
        DownloadError::file_system_with_target(
            DownloadFileOperation::ExtractArchive,
            join_archive_path,
            &join_staging_path,
            format!("Failed to join extraction task: {error}"),
        )
    })?
}

fn staging_install_path(install_path: &Path) -> PathBuf {
    let mut path = install_path.as_os_str().to_os_string();
    path.push(".installing");
    PathBuf::from(path)
}

fn validate_archive_path(path: &Path, expected_root: &std::ffi::OsStr) -> io::Result<()> {
    if path.as_os_str().is_empty() || path.to_string_lossy().contains('\\') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid archive path",
        ));
    }
    let mut components = path.components();
    match components.next() {
        Some(Component::Normal(root)) if root == expected_root => {}
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Archive entry is outside the expected model directory",
            ));
        }
    }
    if components.any(|component| !matches!(component, Component::Normal(_))) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid archive path",
        ));
    }
    Ok(())
}

fn archive_error(
    archive_path: &Path,
    target_path: &Path,
    error: impl std::fmt::Display,
) -> DownloadError {
    DownloadError::file_system_with_target(
        DownloadFileOperation::ExtractArchive,
        archive_path,
        target_path,
        error.to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_core::models::downloads::resolve_model_download;
    use std::io::Cursor;

    fn write_archive(path: &Path, entries: &[(&str, &[u8])]) {
        let file = std::fs::File::create(path).unwrap();
        let encoder = bzip2::write::BzEncoder::new(file, bzip2::Compression::fast());
        let mut archive = tar::Builder::new(encoder);
        for (entry_path, contents) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::file());
            header.set_mode(0o644);
            header.set_size(contents.len() as u64);
            header.set_cksum();
            archive
                .append_data(&mut header, entry_path, Cursor::new(*contents))
                .unwrap();
        }
        let encoder = archive.into_inner().unwrap();
        encoder.finish().unwrap();
    }

    fn archive_download(models_dir: &Path) -> ResolvedModelDownload {
        let mut resolved = resolve_model_download(
            "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
            models_dir,
        )
        .unwrap();
        resolved.download_path = models_dir.join(format!("{}.tar.bz2", resolved.model.id));
        resolved
    }

    #[test]
    fn install_lock_rejects_concurrent_model_operations_and_cleans_up() {
        let temp = tempfile::tempdir().unwrap();
        let install_path = temp.path().join("model");
        let lock_path = temp.path().join("model.install.lock");

        let first = InstallLock::acquire(&install_path).unwrap();
        assert!(matches!(
            InstallLock::acquire(&install_path),
            Err(DownloadError::AlreadyInProgress)
        ));
        drop(first);

        assert!(!lock_path.exists());
        InstallLock::acquire(&install_path).unwrap();
    }

    #[tokio::test]
    async fn archive_install_publishes_only_the_expected_model_directory() {
        let temp = tempfile::tempdir().unwrap();
        let models_dir = temp.path().join("models");
        std::fs::create_dir_all(&models_dir).unwrap();
        let resolved = archive_download(&models_dir);
        write_archive(
            &resolved.download_path,
            &[(
                "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17/model.int8.onnx",
                b"model",
            )],
        );

        let install_lock = InstallLock::acquire(&resolved.install_path).unwrap();
        install_tar_bz2_archive(&resolved, install_lock, DownloadCancellation::new())
            .await
            .unwrap();

        assert_eq!(
            std::fs::read(resolved.install_path.join("model.int8.onnx")).unwrap(),
            b"model"
        );
        assert!(!staging_install_path(&resolved.install_path).exists());
    }

    #[tokio::test]
    async fn archive_install_rejects_entries_outside_the_expected_model_directory() {
        let temp = tempfile::tempdir().unwrap();
        let models_dir = temp.path().join("models");
        std::fs::create_dir_all(&models_dir).unwrap();
        let resolved = archive_download(&models_dir);
        std::fs::create_dir_all(&resolved.install_path).unwrap();
        std::fs::write(resolved.install_path.join("existing.onnx"), b"existing").unwrap();
        write_archive(
            &resolved.download_path,
            &[("other-model/model.onnx", b"bad")],
        );

        let install_lock = InstallLock::acquire(&resolved.install_path).unwrap();
        let error = install_tar_bz2_archive(&resolved, install_lock, DownloadCancellation::new())
            .await
            .unwrap_err();

        assert!(matches!(error, DownloadError::FileSystem(_)));
        assert_eq!(
            std::fs::read(resolved.install_path.join("existing.onnx")).unwrap(),
            b"existing"
        );
        assert!(!models_dir.join("other-model").exists());
        assert!(!staging_install_path(&resolved.install_path).exists());
    }

    #[tokio::test]
    async fn archive_install_rejects_links_without_replacing_an_existing_install() {
        let temp = tempfile::tempdir().unwrap();
        let models_dir = temp.path().join("models");
        std::fs::create_dir_all(&models_dir).unwrap();
        let resolved = archive_download(&models_dir);
        std::fs::create_dir_all(&resolved.install_path).unwrap();
        std::fs::write(resolved.install_path.join("existing.onnx"), b"existing").unwrap();

        let file = std::fs::File::create(&resolved.download_path).unwrap();
        let encoder = bzip2::write::BzEncoder::new(file, bzip2::Compression::fast());
        let mut archive = tar::Builder::new(encoder);
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::symlink());
        header.set_mode(0o777);
        header.set_size(0);
        header.set_link_name("../outside").unwrap();
        header.set_cksum();
        archive
            .append_data(
                &mut header,
                "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17/link",
                Cursor::new([]),
            )
            .unwrap();
        let encoder = archive.into_inner().unwrap();
        encoder.finish().unwrap();

        let install_lock = InstallLock::acquire(&resolved.install_path).unwrap();
        let error = install_tar_bz2_archive(&resolved, install_lock, DownloadCancellation::new())
            .await
            .unwrap_err();

        assert!(matches!(error, DownloadError::FileSystem(_)));
        assert_eq!(
            std::fs::read(resolved.install_path.join("existing.onnx")).unwrap(),
            b"existing"
        );
        assert!(!staging_install_path(&resolved.install_path).exists());
    }

    #[tokio::test]
    async fn download_candidates_fall_back_on_sha256_mismatch() {
        use axum::Router;
        use axum::routing::get;
        use sha2::{Digest, Sha256};
        use std::sync::atomic::{AtomicUsize, Ordering};

        let expected_body = b"verified-model-bytes".to_vec();
        let expected_sha = hex::encode(Sha256::digest(&expected_body));
        let bad_hits = Arc::new(AtomicUsize::new(0));
        let good_hits = Arc::new(AtomicUsize::new(0));

        let bad_hits_route = Arc::clone(&bad_hits);
        let good_hits_route = Arc::clone(&good_hits);
        let good_body = expected_body.clone();
        let app = Router::new()
            .route(
                "/stale-mirror",
                get(move || {
                    let hits = Arc::clone(&bad_hits_route);
                    async move {
                        hits.fetch_add(1, Ordering::SeqCst);
                        "stale-or-html-response"
                    }
                }),
            )
            .route(
                "/good-mirror",
                get(move || {
                    let hits = Arc::clone(&good_hits_route);
                    let body = good_body.clone();
                    async move {
                        hits.fetch_add(1, Ordering::SeqCst);
                        body
                    }
                }),
            );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let client = DownloadClient::try_new().unwrap();
        let candidates = vec![
            format!("http://{addr}/stale-mirror"),
            format!("http://{addr}/good-mirror"),
        ];

        let verifying_calls = Arc::new(AtomicUsize::new(0));
        let verifying_calls_cb = Arc::clone(&verifying_calls);
        download_from_candidates_with_guard(
            &client,
            DownloadSource::Other,
            &MirrorPreferences::default(),
            &candidates,
            &temp_path,
            Some(&expected_sha),
            DownloadCancellation::new(),
            |_, _| {},
            move || {
                verifying_calls_cb.fetch_add(1, Ordering::SeqCst);
            },
        )
        .await
        .unwrap();

        assert_eq!(bad_hits.load(Ordering::SeqCst), 1);
        assert_eq!(good_hits.load(Ordering::SeqCst), 1);
        assert_eq!(verifying_calls.load(Ordering::SeqCst), 2);
        assert_eq!(std::fs::read(&temp_path).unwrap(), expected_body);
        assert!(!crate::failover::download_source_sidecar_path(&temp_path).exists());
    }

    #[tokio::test]
    async fn download_candidates_return_hash_mismatch_and_clean_up_when_all_fail() {
        use axum::Router;
        use axum::routing::get;

        let app = Router::new()
            .route("/bad-1", get(|| async { "corrupted-1" }))
            .route("/bad-2", get(|| async { "corrupted-2" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let client = DownloadClient::try_new().unwrap();
        let candidates = vec![
            format!("http://{addr}/bad-1"),
            format!("http://{addr}/bad-2"),
        ];

        let err = download_from_candidates_with_guard(
            &client,
            DownloadSource::Other,
            &MirrorPreferences::default(),
            &candidates,
            &temp_path,
            Some(&"0".repeat(64)),
            DownloadCancellation::new(),
            |_, _| {},
            || {},
        )
        .await
        .unwrap_err();

        assert!(matches!(err, DownloadError::HashMismatch { .. }));
        assert!(!temp_path.exists());
        assert!(!crate::failover::download_source_sidecar_path(&temp_path).exists());
    }

    #[tokio::test]
    async fn download_candidates_cancel_during_verification_preserves_temp_and_does_not_failover() {
        use axum::Router;
        use axum::routing::get;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let first_hits = Arc::new(AtomicUsize::new(0));
        let second_hits = Arc::new(AtomicUsize::new(0));
        let first_hits_route = Arc::clone(&first_hits);
        let second_hits_route = Arc::clone(&second_hits);

        let app = Router::new()
            .route(
                "/primary",
                get(move || {
                    let hits = Arc::clone(&first_hits_route);
                    async move {
                        hits.fetch_add(1, Ordering::SeqCst);
                        "valid-downloaded-payload"
                    }
                }),
            )
            .route(
                "/backup",
                get(move || {
                    let hits = Arc::clone(&second_hits_route);
                    async move {
                        hits.fetch_add(1, Ordering::SeqCst);
                        "backup-payload"
                    }
                }),
            );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let temp = tempfile::tempdir().unwrap();
        let temp_path = temp.path().join("model.onnx.download");
        let client = DownloadClient::try_new().unwrap();
        let candidates = vec![
            format!("http://{addr}/primary"),
            format!("http://{addr}/backup"),
        ];

        let cancel = DownloadCancellation::new();
        let cancel_on_verify = cancel.clone();
        let err = download_from_candidates_with_guard(
            &client,
            DownloadSource::Other,
            &MirrorPreferences::default(),
            &candidates,
            &temp_path,
            Some(&"0".repeat(64)),
            cancel,
            |_, _| {},
            move || {
                cancel_on_verify.cancel();
            },
        )
        .await
        .unwrap_err();

        assert!(matches!(err, DownloadError::Cancelled));
        assert_eq!(first_hits.load(Ordering::SeqCst), 1);
        assert_eq!(second_hits.load(Ordering::SeqCst), 0);
        assert!(temp_path.exists());
    }

    #[tokio::test]
    async fn archive_install_aborts_and_cleans_staging_when_cancelled() {
        let temp = tempfile::tempdir().unwrap();
        let models_dir = temp.path().join("models");
        std::fs::create_dir_all(&models_dir).unwrap();
        let resolved = archive_download(&models_dir);
        write_archive(
            &resolved.download_path,
            &[(
                "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17/model.int8.onnx",
                b"model-data",
            )],
        );

        let cancel = DownloadCancellation::new();
        cancel.cancel();

        let install_lock = InstallLock::acquire(&resolved.install_path).unwrap();
        let err = install_tar_bz2_archive(&resolved, install_lock, cancel)
            .await
            .unwrap_err();

        assert!(matches!(err, DownloadError::Cancelled));
        assert!(!resolved.install_path.exists());
        assert!(!staging_install_path(&resolved.install_path).exists());
    }

    #[test]
    fn delete_installed_model_removes_download_source_sidecar() {
        let temp = tempfile::tempdir().unwrap();
        let models_dir = temp.path().join("models");
        std::fs::create_dir_all(&models_dir).unwrap();
        let resolved = resolve_model_download("silero-v5-vad", &models_dir).unwrap();
        let temp_download = temporary_download_path(&resolved.download_path);
        let sidecar = download_source_sidecar_path(&temp_download);
        std::fs::write(&temp_download, b"partial").unwrap();
        std::fs::write(&sidecar, b"https://example.invalid/model.onnx").unwrap();

        let result = delete_installed_model(&models_dir, "silero-v5-vad").unwrap();
        assert_eq!(result, DeleteModelResult::Deleted(resolved.install_path));
        assert!(!temp_download.exists());
        assert!(!sidecar.exists());
    }
}
