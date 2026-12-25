pub mod app_update;
pub mod cuda_addon;
pub mod downloads;
pub mod failover;
pub mod mirror;
mod models;

pub use app_update::{
    MAX_UPDATE_PACKAGE_BYTES, PENDING_UPDATE_METADATA_FILE, PendingUpdateMetadata,
    check_app_update, check_app_update_with_version, check_app_update_with_version_and_preferences,
    cleanup_pending_updates_dir, clear_pending_update_error, download_update_package,
    download_update_package_with_callbacks, download_update_package_with_preferences,
    download_update_package_with_verifier, download_update_package_with_verifier_and_cancellation,
    fetch_updater_manifest, fetch_updater_manifest_with_preferences, install_update_package,
    pending_update_metadata_path, read_pending_update_metadata, record_pending_update_error,
    sanitize_version_for_filename, verify_update_signature, write_pending_update_metadata,
};
pub use cuda_addon::{
    CompatibleCudaAddonRelease, CudaAddonReleaseError, default_cuda_addon_download_url,
    download_and_install_cuda_addon, download_and_install_cuda_addon_with_prepare,
    download_and_install_cuda_addon_with_prepare_and_preferences,
    find_compatible_cuda_addon_release, find_compatible_cuda_addon_release_with_preferences,
};
pub use downloads::{
    DownloadCancellation, DownloadClient, DownloadError, DownloadFileOperation,
    DownloadFileSystemError, NetworkStatusSnapshot, ProxyProbeResult,
    apply_proxy_to_reqwest_builder, complete_download_file, detect_metered_network, download_file,
    enforce_metered_download_policy, probe_proxy_connection, probe_proxy_connection_with_options,
    publish_download_file, remove_download_file, sha256_file, sha256_file_with_cancel,
    temporary_download_path, verify_download_file, verify_download_file_with_cancel,
};
pub use failover::{
    FailoverPolicy, MirrorHealthCache, download_bytes_from_candidates,
    download_file_from_candidates, download_file_from_candidates_with_cancellation,
    fetch_parsed_from_candidates, global_mirror_health, reorder_candidates_for_preferences,
};
pub use mirror::{
    DownloadMirror, DownloadSource, GitHubMirrorStrategy, HuggingFaceMirrorStrategy,
    MirrorPreferences, apply_download_mirror, detect_download_source, download_candidates,
    download_candidates_for_preferences, parse_download_mirror,
};
pub use models::{
    DeleteModelResult, ModelDownloadProgress, ModelDownloadStage, delete_installed_model,
    download_model, download_model_with_cancel, download_model_with_cancel_and_mirror,
    download_model_with_options, download_model_with_options_and_cancellation,
    installed_model_is_complete, installed_model_is_valid, remove_model_install_path,
};
pub use sona_core::models::downloads::{
    InterruptedDownloadInfo, clean_interrupted_download, inspect_interrupted_download,
};
