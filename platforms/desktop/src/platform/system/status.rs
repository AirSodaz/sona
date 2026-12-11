use tauri::Manager;

pub use sona_core::runtime::environment::{
    RuntimeEnvironmentStatus, RuntimePathKind, RuntimePathStatus,
};
pub use sona_runtime_fs::resolve_runtime_path_status;

pub async fn open_log_folder<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let log_dir = app
        .path()
        .app_log_dir()
        .map_err(|e: tauri::Error| e.to_string())?;

    sona_runtime_fs::ensure_directory_exists(&log_dir).map_err(|error| error.to_string())?;

    app.opener()
        .open_path(log_dir.to_string_lossy(), None::<&str>)
        .map_err(|e: tauri_plugin_opener::Error| e.to_string())?;
    Ok(())
}

pub fn open_third_party_notices<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;

    let resource_dir = app
        .path()
        .resource_dir()
        .map_err(|error| format!("Failed to resolve application resources: {error}"))?;
    let notices_path = resource_dir.join("THIRD_PARTY_NOTICES.md");
    if !notices_path.is_file() {
        return Err(format!(
            "Third-party notices file is missing: {}",
            notices_path.display()
        ));
    }

    app.opener()
        .open_path(notices_path.to_string_lossy(), None::<&str>)
        .map_err(|error| format!("Failed to open third-party notices: {error}"))
}

pub fn resolve_runtime_environment_status(
    provider: &dyn crate::platform::paths::PathPort,
) -> Result<RuntimeEnvironmentStatus, String> {
    let log_dir = provider
        .resolve_path(crate::platform::paths::PathKind::AppLogData)
        .map_err(|error| error.to_string())?;

    resolve_runtime_environment_status_for_log_dir(log_dir)
}

pub fn resolve_runtime_environment_status_for_log_dir_and_custom_ffmpeg(
    log_dir: std::path::PathBuf,
    custom_ffmpeg_path: Option<&str>,
) -> Result<RuntimeEnvironmentStatus, String> {
    let custom_trimmed = custom_ffmpeg_path.map(str::trim).filter(|s| !s.is_empty());
    let (ffmpeg_path_buf, exists) = if let Some(custom) = custom_trimmed {
        let path = std::path::PathBuf::from(custom);
        let exists = path.is_file();
        (path, exists)
    } else {
        let path = sona_sherpa_onnx::audio::resolve_ffmpeg_path(None)
            .map_err(|error| error.to_string())?;
        let exists = path.is_file();
        (path, exists)
    };

    Ok(RuntimeEnvironmentStatus {
        ffmpeg_path: ffmpeg_path_buf.to_string_lossy().into_owned(),
        ffmpeg_exists: exists,
        log_dir_path: log_dir.to_string_lossy().into_owned(),
        builtin_audio_decoder_ready: true,
    })
}

pub fn resolve_runtime_environment_status_for_log_dir(
    log_dir: std::path::PathBuf,
) -> Result<RuntimeEnvironmentStatus, String> {
    resolve_runtime_environment_status_for_log_dir_and_custom_ffmpeg(log_dir, None)
}

pub async fn get_runtime_environment_status(
    app: tauri::AppHandle,
) -> Result<RuntimeEnvironmentStatus, String> {
    let provider = crate::platform::paths::TauriPathProvider::from_app(&app);
    resolve_runtime_environment_status(&provider)
}

pub async fn get_path_statuses(paths: Vec<String>) -> Result<Vec<RuntimePathStatus>, String> {
    Ok(paths
        .into_iter()
        .map(|path| resolve_runtime_path_status(&path))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::{RuntimePathKind, resolve_runtime_path_status};
    use std::fs::File;
    use tempfile::tempdir;

    #[test]
    fn resolve_runtime_path_status_detects_existing_file() {
        let dir = tempdir().unwrap();
        let file_path = dir.path().join("sample.txt");
        File::create(&file_path).unwrap();

        let status = resolve_runtime_path_status(file_path.to_string_lossy().as_ref());

        assert_eq!(status.kind, RuntimePathKind::File);
        assert_eq!(status.error, None);
    }

    #[test]
    fn resolve_runtime_path_status_detects_existing_directory() {
        let dir = tempdir().unwrap();

        let status = resolve_runtime_path_status(dir.path().to_string_lossy().as_ref());

        assert_eq!(status.kind, RuntimePathKind::Directory);
        assert_eq!(status.error, None);
    }

    #[test]
    fn resolve_runtime_path_status_detects_missing_path() {
        let dir = tempdir().unwrap();
        let missing_path = dir.path().join("missing.txt");

        let status = resolve_runtime_path_status(missing_path.to_string_lossy().as_ref());

        assert_eq!(status.kind, RuntimePathKind::Missing);
        assert_eq!(status.error, None);
    }

    #[test]
    fn resolve_runtime_path_status_returns_unknown_for_invalid_path() {
        let invalid_path = "C:\\0\0invalid";

        let status = resolve_runtime_path_status(invalid_path);

        assert_eq!(status.kind, RuntimePathKind::Unknown);
        assert!(status.error.is_some());
    }
}
