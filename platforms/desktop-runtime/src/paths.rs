use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use sona_core::ports::path::{PathKind, PathPort, PathPortError};
pub use sona_runtime_fs::{
    STORAGE_BOOTSTRAP_FILE_NAME, StorageBootstrapConfig, load_bootstrap_config,
    resolve_active_data_dir, resolve_active_models_dir, save_bootstrap_config,
};

use crate::error::DesktopRuntimeError;

/// Canonical bundle identifier shared between the Tauri host and GPUI host so
/// both resolve the exact same local data, database, config, and models folder.
pub const DEFAULT_APP_IDENTIFIER: &str = "com.asoda.sona";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StorageDirectoriesInfo {
    pub data_dir: String,
    pub default_data_dir: String,
    pub is_custom_data_dir: bool,
    pub models_dir: String,
    pub default_models_dir: String,
    pub is_custom_models_dir: bool,
}

/// Cross-platform desktop directory layout matching Tauri's `com.asoda.sona`
/// convention on Windows, macOS, and Linux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopPaths {
    default_data_dir: PathBuf,
    log_dir: PathBuf,
}

impl DesktopPaths {
    pub fn from_default_dirs(default_data_dir: PathBuf, log_dir: PathBuf) -> Self {
        Self {
            default_data_dir,
            log_dir,
        }
    }

    pub fn from_root(root: PathBuf) -> Self {
        let log_dir = root.join("logs");
        Self {
            default_data_dir: root,
            log_dir,
        }
    }

    pub fn resolve_default() -> Result<Self, DesktopRuntimeError> {
        Self::resolve_for_identifier(DEFAULT_APP_IDENTIFIER)
    }

    pub fn resolve_for_identifier(identifier: &str) -> Result<Self, DesktopRuntimeError> {
        let default_data_dir = resolve_os_local_data_dir(identifier)?;
        let log_dir = resolve_os_log_dir(identifier, &default_data_dir);
        Ok(Self {
            default_data_dir,
            log_dir,
        })
    }

    pub fn default_data_dir(&self) -> &Path {
        &self.default_data_dir
    }

    pub fn log_dir(&self) -> &Path {
        &self.log_dir
    }

    pub fn active_data_dir(&self) -> PathBuf {
        resolve_active_data_dir(&self.default_data_dir)
    }

    pub fn active_models_dir(&self) -> PathBuf {
        let active_data_dir = self.active_data_dir();
        resolve_active_models_dir(&self.default_data_dir, &active_data_dir)
    }

    pub fn storage_directories_info(&self) -> StorageDirectoriesInfo {
        get_storage_directories_info_for_path(&self.default_data_dir)
    }
}

impl PathPort for DesktopPaths {
    fn resolve_path(&self, kind: PathKind) -> Result<PathBuf, PathPortError> {
        match kind {
            PathKind::AppLocalData => Ok(self.active_data_dir()),
            PathKind::AppData => Ok(self.default_data_dir.clone()),
            PathKind::AppLogData => Ok(self.log_dir.clone()),
        }
    }
}

pub fn get_storage_directories_info_for_path(default_data_dir: &Path) -> StorageDirectoriesInfo {
    let active_data_dir = resolve_active_data_dir(default_data_dir);
    let active_models_dir = resolve_active_models_dir(default_data_dir, &active_data_dir);
    let default_models_dir = default_data_dir.join("models");

    let config = load_bootstrap_config(default_data_dir);
    let is_custom_data_dir = config.custom_data_dir.is_some()
        && config.custom_data_dir.as_deref() != Some(default_data_dir);
    let is_custom_models_dir = config.custom_models_dir.is_some()
        && config.custom_models_dir.as_deref() != Some(default_models_dir.as_path());

    StorageDirectoriesInfo {
        data_dir: active_data_dir.to_string_lossy().into_owned(),
        default_data_dir: default_data_dir.to_string_lossy().into_owned(),
        is_custom_data_dir,
        models_dir: active_models_dir.to_string_lossy().into_owned(),
        default_models_dir: default_models_dir.to_string_lossy().into_owned(),
        is_custom_models_dir,
    }
}

fn resolve_os_local_data_dir(identifier: &str) -> Result<PathBuf, DesktopRuntimeError> {
    #[cfg(target_os = "windows")]
    {
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA")
            && !local_app_data.is_empty()
        {
            return Ok(PathBuf::from(local_app_data).join(identifier));
        }
        if let Some(user_profile) = std::env::var_os("USERPROFILE")
            && !user_profile.is_empty()
        {
            return Ok(PathBuf::from(user_profile)
                .join("AppData")
                .join("Local")
                .join(identifier));
        }
        Err(DesktopRuntimeError::PathResolution(
            "Neither LOCALAPPDATA nor USERPROFILE is set".to_string(),
        ))
    }

    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                DesktopRuntimeError::PathResolution(
                    "HOME environment variable is not set".to_string(),
                )
            })?;
        Ok(PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join(identifier))
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        if let Some(xdg_data) = std::env::var_os("XDG_DATA_HOME")
            && !xdg_data.is_empty()
        {
            return Ok(PathBuf::from(xdg_data).join(identifier));
        }
        let home = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                DesktopRuntimeError::PathResolution(
                    "HOME environment variable is not set".to_string(),
                )
            })?;
        Ok(PathBuf::from(home)
            .join(".local")
            .join("share")
            .join(identifier))
    }
}

fn resolve_os_log_dir(identifier: &str, default_data_dir: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(home)
                .join("Library")
                .join("Logs")
                .join(identifier);
        }
    }
    let _ = identifier;
    default_data_dir.join("logs")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_paths_from_custom_root() {
        let temp = tempfile::tempdir().unwrap();
        let paths = DesktopPaths::from_root(temp.path().to_path_buf());
        assert_eq!(paths.default_data_dir(), temp.path());
        assert_eq!(paths.active_data_dir(), temp.path());
        assert_eq!(paths.active_models_dir(), temp.path().join("models"));
        assert_eq!(paths.log_dir(), temp.path().join("logs"));
        assert_eq!(
            paths.resolve_path(PathKind::AppLocalData).unwrap(),
            temp.path()
        );
    }

    #[test]
    fn resolves_default_identifier_paths() {
        let paths = DesktopPaths::resolve_default().unwrap();
        assert!(paths.default_data_dir().ends_with(DEFAULT_APP_IDENTIFIER));
    }
}
