use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::mapper::{
    self, FfiInstalledLocalAsrModel, FfiInterruptedDownloadInfo, FfiMirrorPreferences,
    FfiModelCatalogSelectedIds, FfiModelCatalogSnapshot, FfiModelSelectionPaths, FfiPresetModel,
    FfiResolvedModelDownload, mirror_preferences_from_ffi,
};
use crate::{SonaCoreBindingError, SonaCoreBindingResult};
use sona_core::models::downloads::{
    clean_interrupted_download, inspect_interrupted_download, required_companion_models,
    resolve_model_download as core_resolve_model_download,
};
use sona_core::models::preset_models::{
    COMPATIBLE_PUNCTUATION_MODEL_IDS, COMPATIBLE_VAD_MODEL_IDS, DEFAULT_PUNCTUATION_MODEL_ID,
    DEFAULT_VAD_MODEL_ID, build_model_catalog_snapshot_with_installed_ids, find_preset_model,
    preset_models as core_preset_models, resolve_model_catalog_selected_ids,
};
use sona_core::network::{MirrorPreferences, global_network_proxy_config};
use sona_core::runtime::gpu::resolve_gpu_acceleration as core_resolve_gpu_acceleration;
use sona_model_downloads::{
    DeleteModelResult, DownloadError, ModelDownloadStage, delete_installed_model,
    download_model_with_options, installed_model_is_complete, installed_model_is_valid,
    parse_download_mirror,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiModelDownloadStage {
    Downloading,
    Verifying,
    Installing,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiInstalledSpeakerModel {
    pub id: String,
    pub name: String,
    pub model_type: String,
    pub install_path: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiInstalledCompanionModel {
    pub id: String,
    pub name: String,
    pub model_type: String,
    pub install_path: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiModelDownloadProgress {
    pub model_id: String,
    pub component_model_id: String,
    pub stage: FfiModelDownloadStage,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
}

#[uniffi::export(foreign)]
pub trait FfiModelDownloadObserver: Send + Sync {
    fn on_progress(&self, event: FfiModelDownloadProgress);
}

#[derive(uniffi::Object)]
pub struct FfiDownloadCancelHandle {
    notify: Arc<tokio::sync::Notify>,
    cancelled: AtomicBool,
}

impl Default for FfiDownloadCancelHandle {
    fn default() -> Self {
        Self {
            notify: Arc::new(tokio::sync::Notify::new()),
            cancelled: AtomicBool::new(false),
        }
    }
}

#[uniffi::export]
impl FfiDownloadCancelHandle {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
        self.notify.notify_one();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

pub(crate) fn default_vad_model_id() -> String {
    DEFAULT_VAD_MODEL_ID.to_string()
}

pub(crate) fn default_punctuation_model_id() -> String {
    DEFAULT_PUNCTUATION_MODEL_ID.to_string()
}

pub(crate) fn preset_model_name(model_id: String) -> Option<String> {
    find_preset_model(&model_id).map(|model| model.name.clone())
}

pub(crate) fn preset_models() -> Vec<FfiPresetModel> {
    core_preset_models()
        .iter()
        .map(mapper::preset_model_to_ffi)
        .collect()
}

pub(crate) fn model_catalog_snapshot(
    models_dir: String,
    installed_model_ids: Vec<String>,
) -> FfiModelCatalogSnapshot {
    let installed_model_ids = installed_model_ids.into_iter().collect::<HashSet<_>>();
    mapper::model_catalog_snapshot_to_ffi(build_model_catalog_snapshot_with_installed_ids(
        Path::new(&models_dir),
        &installed_model_ids,
    ))
}

pub(crate) fn model_catalog_selected_ids(
    models_dir: String,
    installed_model_ids: Vec<String>,
    paths: FfiModelSelectionPaths,
) -> FfiModelCatalogSelectedIds {
    let installed_model_ids = installed_model_ids.into_iter().collect::<HashSet<_>>();
    let snapshot = build_model_catalog_snapshot_with_installed_ids(
        Path::new(&models_dir),
        &installed_model_ids,
    );

    mapper::model_catalog_selected_ids_to_ffi(resolve_model_catalog_selected_ids(
        &snapshot,
        &mapper::model_selection_paths_from_ffi(paths),
    ))
}

pub(crate) fn resolve_model_download(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<FfiResolvedModelDownload> {
    let resolved =
        core_resolve_model_download(&model_id, Path::new(&models_dir)).map_err(|error| {
            SonaCoreBindingError::InvalidInput {
                reason: error.to_string(),
            }
        })?;
    let required_companions = required_companion_models(&resolved.model);

    Ok(mapper::resolved_model_download_to_ffi(
        resolved,
        required_companions,
    ))
}

pub(crate) fn list_installed_local_asr_models(
    models_dir: String,
    num_threads: u32,
) -> SonaCoreBindingResult<Vec<FfiInstalledLocalAsrModel>> {
    validate_model_arguments(&models_dir, num_threads)?;
    let models_dir = Path::new(&models_dir);

    core_preset_models()
        .iter()
        .filter(|model| {
            model.engine.as_deref().unwrap_or("sherpa-onnx") == "sherpa-onnx"
                && model.modes.as_ref().is_some_and(|modes| !modes.is_empty())
        })
        .filter_map(|model| {
            let resolved = core_resolve_model_download(&model.id, models_dir).ok()?;
            model_install_is_complete(&resolved)
                .then(|| installed_model_to_ffi(&resolved, num_threads))
        })
        .collect()
}

pub(crate) async fn download_local_asr_model(
    model_id: String,
    models_dir: String,
    num_threads: u32,
    observer: Arc<dyn FfiModelDownloadObserver>,
) -> SonaCoreBindingResult<FfiInstalledLocalAsrModel> {
    download_local_asr_model_with_mirror(model_id, models_dir, num_threads, None, observer).await
}

pub(crate) async fn download_local_asr_model_with_mirror(
    model_id: String,
    models_dir: String,
    num_threads: u32,
    mirror: Option<String>,
    observer: Arc<dyn FfiModelDownloadObserver>,
) -> SonaCoreBindingResult<FfiInstalledLocalAsrModel> {
    let mirror_prefs = mirror
        .as_deref()
        .map(parse_download_mirror)
        .map(|strategy| MirrorPreferences::from_legacy_mirror(strategy.as_str()))
        .unwrap_or_default();
    download_local_asr_model_with_options(
        model_id,
        models_dir,
        num_threads,
        mirror_prefs,
        FfiDownloadCancelHandle::new(),
        observer,
    )
    .await
}

pub(crate) async fn download_local_asr_model_with_mirrors(
    model_id: String,
    models_dir: String,
    num_threads: u32,
    mirror_preferences: FfiMirrorPreferences,
    observer: Arc<dyn FfiModelDownloadObserver>,
) -> SonaCoreBindingResult<FfiInstalledLocalAsrModel> {
    download_local_asr_model_with_cancel(
        model_id,
        models_dir,
        num_threads,
        mirror_preferences,
        FfiDownloadCancelHandle::new(),
        observer,
    )
    .await
}

pub(crate) async fn download_local_asr_model_with_cancel(
    model_id: String,
    models_dir: String,
    num_threads: u32,
    mirror_preferences: FfiMirrorPreferences,
    cancel_handle: Arc<FfiDownloadCancelHandle>,
    observer: Arc<dyn FfiModelDownloadObserver>,
) -> SonaCoreBindingResult<FfiInstalledLocalAsrModel> {
    let mirror_prefs = mirror_preferences_from_ffi(mirror_preferences)
        .map_err(|reason| invalid_model_input(&reason))?;
    download_local_asr_model_with_options(
        model_id,
        models_dir,
        num_threads,
        mirror_prefs,
        cancel_handle,
        observer,
    )
    .await
}

async fn download_local_asr_model_with_options(
    model_id: String,
    models_dir: String,
    num_threads: u32,
    mirror_prefs: MirrorPreferences,
    cancel_handle: Arc<FfiDownloadCancelHandle>,
    observer: Arc<dyn FfiModelDownloadObserver>,
) -> SonaCoreBindingResult<FfiInstalledLocalAsrModel> {
    validate_model_arguments(&models_dir, num_threads)?;
    if cancel_handle.is_cancelled() {
        return Err(map_download_error(DownloadError::Cancelled));
    }
    let resolved = resolve_download(&model_id, Path::new(&models_dir))?;
    require_recognition_model(&resolved)?;

    ensure_downloaded(
        &model_id,
        &resolved,
        &mirror_prefs,
        cancel_handle.clone(),
        observer.clone(),
    )
    .await?;
    let dir = Path::new(&models_dir);
    for companion_id in companion_model_ids(&resolved) {
        if cancel_handle.is_cancelled() {
            return Err(map_download_error(DownloadError::Cancelled));
        }
        if let Some(existing) = resolve_installed_companion(&companion_id, dir)
            && model_install_is_valid(&existing)
                .await
                .map_err(map_download_error)?
        {
            continue;
        }
        let companion = resolve_download(&companion_id, dir)?;
        ensure_downloaded(
            &model_id,
            &companion,
            &mirror_prefs,
            cancel_handle.clone(),
            observer.clone(),
        )
        .await?;
    }

    if !model_install_is_complete(&resolved) {
        return Err(SonaCoreBindingError::ModelDownload {
            code: "invalid_install".to_string(),
            reason: format!("Model installation is incomplete: {model_id}"),
        });
    }

    installed_model_to_ffi(&resolved, num_threads)
}

pub(crate) fn inspect_interrupted_local_asr_downloads(
    models_dir: String,
    model_ids: Vec<String>,
) -> SonaCoreBindingResult<Vec<FfiInterruptedDownloadInfo>> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let dir = Path::new(&models_dir);
    let mut results = Vec::new();
    for model_id in model_ids {
        let Ok(resolved) = core_resolve_model_download(&model_id, dir) else {
            continue;
        };
        if model_install_is_complete(&resolved) {
            continue;
        }
        if let Some(info) = inspect_interrupted_download(dir, &model_id) {
            results.push(mapper::interrupted_download_info_to_ffi(info));
        }
    }
    Ok(results)
}

pub(crate) fn discard_interrupted_local_asr_download(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<bool> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let dir = Path::new(&models_dir);
    let resolved = resolve_download(&model_id, dir)?;
    require_recognition_model(&resolved)?;
    clean_interrupted_download(dir, &model_id)
        .map_err(|error| map_download_error(DownloadError::Io(error)))
}

pub(crate) fn list_installed_companion_model_ids(
    models_dir: String,
) -> SonaCoreBindingResult<Vec<String>> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let dir = Path::new(&models_dir);
    let mut installed = Vec::new();
    for companion_id in COMPATIBLE_VAD_MODEL_IDS
        .iter()
        .chain(COMPATIBLE_PUNCTUATION_MODEL_IDS.iter())
    {
        if core_resolve_model_download(companion_id, dir)
            .is_ok_and(|resolved| model_install_is_complete(&resolved))
        {
            installed.push((*companion_id).to_string());
        }
    }
    Ok(installed)
}

pub(crate) async fn validate_local_asr_model(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<bool> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let dir = Path::new(&models_dir);
    let resolved = resolve_download(&model_id, dir)?;
    require_recognition_model(&resolved)?;
    model_install_is_valid(&resolved)
        .await
        .map_err(map_download_error)
}

pub(crate) fn delete_local_asr_model(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<()> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let resolved = resolve_download(&model_id, Path::new(&models_dir))?;
    require_recognition_model(&resolved)?;
    match delete_installed_model(Path::new(&models_dir), &model_id).map_err(map_download_error)? {
        DeleteModelResult::Deleted(_) | DeleteModelResult::NotInstalled(_) => Ok(()),
    }
}

fn is_companion_model(model: &sona_core::models::preset_models::PresetModel) -> bool {
    matches!(model.model_type.as_str(), "vad" | "punctuation")
}

fn require_companion_model(
    resolved: &sona_core::models::downloads::ResolvedModelDownload,
) -> SonaCoreBindingResult<()> {
    if is_companion_model(&resolved.model) {
        Ok(())
    } else {
        Err(invalid_model_input(
            "Model is not a VAD or punctuation companion model",
        ))
    }
}

fn installed_companion_model_to_ffi(
    resolved: &sona_core::models::downloads::ResolvedModelDownload,
) -> FfiInstalledCompanionModel {
    let name = match resolved.model.version_label.as_deref() {
        Some(version) if version != resolved.model.name => {
            format!("{} · {version}", resolved.model.name)
        }
        _ => resolved.model.name.clone(),
    };
    FfiInstalledCompanionModel {
        id: resolved.model.id.clone(),
        name,
        model_type: resolved.model.model_type.clone(),
        install_path: resolved.install_path.to_string_lossy().into_owned(),
        size_bytes: installed_size_bytes(&resolved.install_path),
    }
}

pub(crate) fn list_installed_companion_models(
    models_dir: String,
) -> SonaCoreBindingResult<Vec<FfiInstalledCompanionModel>> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let models_dir = Path::new(&models_dir);
    Ok(core_preset_models()
        .iter()
        .filter(|model| is_companion_model(model))
        .filter_map(|model| {
            let resolved = core_resolve_model_download(&model.id, models_dir).ok()?;
            model_install_is_complete(&resolved)
                .then(|| installed_companion_model_to_ffi(&resolved))
        })
        .collect())
}

pub(crate) async fn download_companion_model_with_cancel(
    model_id: String,
    models_dir: String,
    mirror_preferences: FfiMirrorPreferences,
    cancel_handle: Arc<FfiDownloadCancelHandle>,
    observer: Arc<dyn FfiModelDownloadObserver>,
) -> SonaCoreBindingResult<FfiInstalledCompanionModel> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let mirror_prefs = mirror_preferences_from_ffi(mirror_preferences)
        .map_err(|reason| invalid_model_input(&reason))?;
    if cancel_handle.is_cancelled() {
        return Err(map_download_error(DownloadError::Cancelled));
    }
    let resolved = resolve_download(&model_id, Path::new(&models_dir))?;
    require_companion_model(&resolved)?;

    ensure_downloaded(&model_id, &resolved, &mirror_prefs, cancel_handle, observer).await?;

    if !model_install_is_complete(&resolved) {
        return Err(SonaCoreBindingError::ModelDownload {
            code: "invalid_install".to_string(),
            reason: format!("Companion model installation is incomplete: {model_id}"),
        });
    }

    Ok(installed_companion_model_to_ffi(&resolved))
}

pub(crate) fn inspect_interrupted_companion_downloads(
    models_dir: String,
    model_ids: Vec<String>,
) -> SonaCoreBindingResult<Vec<FfiInterruptedDownloadInfo>> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let dir = Path::new(&models_dir);
    let mut results = Vec::new();
    for model_id in model_ids {
        let Ok(resolved) = core_resolve_model_download(&model_id, dir) else {
            continue;
        };
        if !is_companion_model(&resolved.model) || model_install_is_complete(&resolved) {
            continue;
        }
        if let Some(info) = inspect_interrupted_download(dir, &model_id) {
            results.push(mapper::interrupted_download_info_to_ffi(info));
        }
    }
    Ok(results)
}

pub(crate) fn discard_interrupted_companion_download(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<bool> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let resolved = resolve_download(&model_id, Path::new(&models_dir))?;
    require_companion_model(&resolved)?;
    clean_interrupted_download(Path::new(&models_dir), &model_id)
        .map_err(|error| map_download_error(DownloadError::Io(error)))
}

pub(crate) async fn validate_companion_model(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<bool> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let resolved = resolve_download(&model_id, Path::new(&models_dir))?;
    require_companion_model(&resolved)?;
    model_install_is_valid(&resolved)
        .await
        .map_err(map_download_error)
}

pub(crate) fn delete_companion_model(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<()> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let resolved = resolve_download(&model_id, Path::new(&models_dir))?;
    require_companion_model(&resolved)?;
    match delete_installed_model(Path::new(&models_dir), &model_id).map_err(map_download_error)? {
        DeleteModelResult::Deleted(_) | DeleteModelResult::NotInstalled(_) => Ok(()),
    }
}

fn is_speaker_model(model: &sona_core::models::preset_models::PresetModel) -> bool {
    matches!(
        model.model_type.as_str(),
        "speaker-segmentation" | "speaker-embedding"
    )
}

fn require_speaker_model(
    resolved: &sona_core::models::downloads::ResolvedModelDownload,
) -> SonaCoreBindingResult<()> {
    if is_speaker_model(&resolved.model) {
        Ok(())
    } else {
        Err(invalid_model_input("Model is not a speaker model"))
    }
}

fn installed_speaker_model_to_ffi(
    resolved: &sona_core::models::downloads::ResolvedModelDownload,
) -> FfiInstalledSpeakerModel {
    FfiInstalledSpeakerModel {
        id: resolved.model.id.clone(),
        name: resolved.model.name.clone(),
        model_type: resolved.model.model_type.clone(),
        install_path: resolved.install_path.to_string_lossy().into_owned(),
        size_bytes: installed_size_bytes(&resolved.install_path),
    }
}

pub(crate) fn list_installed_speaker_models(
    models_dir: String,
) -> SonaCoreBindingResult<Vec<FfiInstalledSpeakerModel>> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let models_dir = Path::new(&models_dir);
    Ok(core_preset_models()
        .iter()
        .filter(|model| is_speaker_model(model))
        .filter_map(|model| {
            let resolved = core_resolve_model_download(&model.id, models_dir).ok()?;
            model_install_is_complete(&resolved).then(|| installed_speaker_model_to_ffi(&resolved))
        })
        .collect())
}

pub(crate) async fn download_speaker_model_with_cancel(
    model_id: String,
    models_dir: String,
    mirror_preferences: FfiMirrorPreferences,
    cancel_handle: Arc<FfiDownloadCancelHandle>,
    observer: Arc<dyn FfiModelDownloadObserver>,
) -> SonaCoreBindingResult<FfiInstalledSpeakerModel> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let mirror_prefs = mirror_preferences_from_ffi(mirror_preferences)
        .map_err(|reason| invalid_model_input(&reason))?;
    if cancel_handle.is_cancelled() {
        return Err(map_download_error(DownloadError::Cancelled));
    }
    let resolved = resolve_download(&model_id, Path::new(&models_dir))?;
    require_speaker_model(&resolved)?;

    ensure_downloaded(&model_id, &resolved, &mirror_prefs, cancel_handle, observer).await?;

    if !model_install_is_complete(&resolved) {
        return Err(SonaCoreBindingError::ModelDownload {
            code: "invalid_install".to_string(),
            reason: format!("Speaker model installation is incomplete: {model_id}"),
        });
    }

    Ok(installed_speaker_model_to_ffi(&resolved))
}

pub(crate) fn inspect_interrupted_speaker_downloads(
    models_dir: String,
    model_ids: Vec<String>,
) -> SonaCoreBindingResult<Vec<FfiInterruptedDownloadInfo>> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let dir = Path::new(&models_dir);
    let mut results = Vec::new();
    for model_id in model_ids {
        let Ok(resolved) = core_resolve_model_download(&model_id, dir) else {
            continue;
        };
        if !is_speaker_model(&resolved.model) || model_install_is_complete(&resolved) {
            continue;
        }
        if let Some(info) = inspect_interrupted_download(dir, &model_id) {
            results.push(mapper::interrupted_download_info_to_ffi(info));
        }
    }
    Ok(results)
}

pub(crate) fn discard_interrupted_speaker_download(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<bool> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let resolved = resolve_download(&model_id, Path::new(&models_dir))?;
    require_speaker_model(&resolved)?;
    clean_interrupted_download(Path::new(&models_dir), &model_id)
        .map_err(|error| map_download_error(DownloadError::Io(error)))
}

pub(crate) async fn validate_speaker_model(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<bool> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let resolved = resolve_download(&model_id, Path::new(&models_dir))?;
    require_speaker_model(&resolved)?;
    model_install_is_valid(&resolved)
        .await
        .map_err(map_download_error)
}

pub(crate) fn delete_speaker_model(
    model_id: String,
    models_dir: String,
) -> SonaCoreBindingResult<()> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    let resolved = resolve_download(&model_id, Path::new(&models_dir))?;
    require_speaker_model(&resolved)?;
    match delete_installed_model(Path::new(&models_dir), &model_id).map_err(map_download_error)? {
        DeleteModelResult::Deleted(_) | DeleteModelResult::NotInstalled(_) => Ok(()),
    }
}

fn validate_model_arguments(models_dir: &str, num_threads: u32) -> SonaCoreBindingResult<()> {
    if models_dir.trim().is_empty() {
        return Err(invalid_model_input("Models directory must not be blank"));
    }
    if !(1..=8).contains(&num_threads) {
        return Err(invalid_model_input(
            "Model thread count must be between 1 and 8",
        ));
    }
    Ok(())
}

fn resolve_download(
    model_id: &str,
    models_dir: &Path,
) -> SonaCoreBindingResult<sona_core::models::downloads::ResolvedModelDownload> {
    core_resolve_model_download(model_id, models_dir)
        .map_err(|error| invalid_model_input(&error.to_string()))
}

fn require_recognition_model(
    resolved: &sona_core::models::downloads::ResolvedModelDownload,
) -> SonaCoreBindingResult<()> {
    if resolved
        .model
        .modes
        .as_ref()
        .is_some_and(|modes| !modes.is_empty())
        && resolved.model.file_config.is_some()
    {
        Ok(())
    } else {
        Err(invalid_model_input(
            "Model is not a local ASR recognition model",
        ))
    }
}

fn companion_model_ids(
    resolved: &sona_core::models::downloads::ResolvedModelDownload,
) -> Vec<String> {
    let companions = required_companion_models(&resolved.model);
    [companions.vad_model_id, companions.punctuation_model_id]
        .into_iter()
        .flatten()
        .collect()
}

fn companion_candidates(primary_companion_id: &str) -> Vec<&str> {
    if primary_companion_id == DEFAULT_VAD_MODEL_ID {
        COMPATIBLE_VAD_MODEL_IDS.to_vec()
    } else if primary_companion_id == DEFAULT_PUNCTUATION_MODEL_ID {
        COMPATIBLE_PUNCTUATION_MODEL_IDS.to_vec()
    } else {
        vec![primary_companion_id]
    }
}

fn resolve_installed_companion(
    primary_companion_id: &str,
    models_dir: &Path,
) -> Option<sona_core::models::downloads::ResolvedModelDownload> {
    if let Some(resolved) = companion_candidates(primary_companion_id)
        .into_iter()
        .find_map(|candidate_id| {
            core_resolve_model_download(candidate_id, models_dir)
                .ok()
                .filter(model_install_is_complete)
        })
    {
        return Some(resolved);
    }
    let expected_type = find_preset_model(primary_companion_id).map(|m| m.model_type.as_str())?;
    // Do not fall back blindly across punctuation presets so language-specific models
    // (e.g. English-only online punctuation) are never attached to non-English ASR models.
    if expected_type == "punctuation" {
        return None;
    }
    core_preset_models()
        .iter()
        .filter(|m| m.model_type == expected_type)
        .find_map(|m| {
            core_resolve_model_download(&m.id, models_dir)
                .ok()
                .filter(model_install_is_complete)
        })
}

fn model_install_is_complete(
    resolved: &sona_core::models::downloads::ResolvedModelDownload,
) -> bool {
    if !installed_model_is_complete(resolved) {
        return false;
    }
    let Some(files) = &resolved.model.file_config else {
        return true;
    };
    [
        files.encoder.as_deref(),
        files.decoder.as_deref(),
        files.model.as_deref(),
        files.joiner.as_deref(),
        files.tokens.as_deref(),
        files.conv_frontend.as_deref(),
        files.encoder_adaptor.as_deref(),
        files.llm.as_deref(),
        files.embedding.as_deref(),
        files.tokenizer.as_deref(),
    ]
    .into_iter()
    .flatten()
    .all(|relative_path| installed_component_is_complete(&resolved.install_path, relative_path))
}

fn installed_component_is_complete(root: &Path, relative_path: &str) -> bool {
    let path = root.join(relative_path);
    let Ok(metadata) = std::fs::symlink_metadata(&path) else {
        return false;
    };
    if metadata.file_type().is_symlink() {
        return false;
    }
    if metadata.is_file() {
        return metadata.len() > 0;
    }
    metadata.is_dir()
        && std::fs::read_dir(path).is_ok_and(|entries| entries.flatten().next().is_some())
}

async fn model_install_is_valid(
    resolved: &sona_core::models::downloads::ResolvedModelDownload,
) -> Result<bool, DownloadError> {
    if !model_install_is_complete(resolved) {
        return Ok(false);
    }
    installed_model_is_valid(resolved).await
}

async fn ensure_downloaded(
    requested_model_id: &str,
    resolved: &sona_core::models::downloads::ResolvedModelDownload,
    mirror_prefs: &MirrorPreferences,
    cancel_handle: Arc<FfiDownloadCancelHandle>,
    observer: Arc<dyn FfiModelDownloadObserver>,
) -> SonaCoreBindingResult<()> {
    if cancel_handle.is_cancelled() {
        return Err(map_download_error(DownloadError::Cancelled));
    }
    if model_install_is_valid(resolved)
        .await
        .map_err(map_download_error)?
    {
        return Ok(());
    }

    let requested_model_id = requested_model_id.to_string();
    let component_model_id = resolved.model.id.clone();
    let proxy = global_network_proxy_config();
    download_model_with_options(
        resolved,
        cancel_handle.notify.clone(),
        mirror_prefs,
        &proxy,
        move |progress| {
            notify_progress(
                observer.as_ref(),
                FfiModelDownloadProgress {
                    model_id: requested_model_id.clone(),
                    component_model_id: component_model_id.clone(),
                    stage: match progress.stage {
                        ModelDownloadStage::Downloading => FfiModelDownloadStage::Downloading,
                        ModelDownloadStage::Verifying => FfiModelDownloadStage::Verifying,
                        ModelDownloadStage::Installing => FfiModelDownloadStage::Installing,
                    },
                    downloaded_bytes: progress.downloaded_bytes,
                    total_bytes: progress.total_bytes,
                },
            );
        },
    )
    .await
    .map_err(map_download_error)?;
    Ok(())
}

fn notify_progress(observer: &dyn FfiModelDownloadObserver, event: FfiModelDownloadProgress) {
    let _ = catch_unwind(AssertUnwindSafe(|| observer.on_progress(event)));
}

fn installed_model_to_ffi(
    resolved: &sona_core::models::downloads::ResolvedModelDownload,
    num_threads: u32,
) -> SonaCoreBindingResult<FfiInstalledLocalAsrModel> {
    let files =
        resolved.model.file_config.clone().ok_or_else(|| {
            invalid_model_input("Local ASR model is missing its file configuration")
        })?;
    let companions = required_companion_models(&resolved.model);
    let companion_path = |id: Option<String>| -> Option<String> {
        id.and_then(|id| resolve_installed_companion(&id, &resolved.models_dir))
            .map(|download| download.install_path.to_string_lossy().into_owned())
    };
    let display_name = match resolved.model.version_label.as_deref() {
        Some(version) if version != resolved.model.name => {
            format!("{} {version}", resolved.model.name)
        }
        _ => resolved.model.name.clone(),
    };

    Ok(FfiInstalledLocalAsrModel {
        id: resolved.model.id.clone(),
        display_name,
        model_path: resolved.install_path.to_string_lossy().into_owned(),
        model_type: resolved.model.model_type.clone(),
        modes: resolved.model.modes.clone().unwrap_or_default(),
        size_bytes: installed_size_bytes(&resolved.install_path),
        num_threads,
        vad_model_path: companion_path(companions.vad_model_id),
        punctuation_model_path: companion_path(companions.punctuation_model_id),
        rules: mapper::model_rules_to_ffi(resolved.model.resolved_rules()),
        files: mapper::model_file_config_to_ffi(files),
    })
}

fn installed_size_bytes(path: &Path) -> u64 {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if metadata.is_file() {
        return metadata.len();
    }
    if !metadata.is_dir() {
        return 0;
    }

    let mut total = 0_u64;
    let mut pending = vec![PathBuf::from(path)];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(metadata) = entry.path().symlink_metadata() else {
                continue;
            };
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                pending.push(entry.path());
            } else if metadata.is_file() {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    total
}

fn invalid_model_input(reason: &str) -> SonaCoreBindingError {
    SonaCoreBindingError::InvalidInput {
        reason: reason.to_string(),
    }
}

fn map_download_error(error: DownloadError) -> SonaCoreBindingError {
    let code = match &error {
        DownloadError::Cancelled => "cancelled",
        DownloadError::MeteredNetworkBlocked => "metered_blocked",
        DownloadError::Network(_)
        | DownloadError::HttpStatus(_)
        | DownloadError::HttpClient { .. }
        | DownloadError::RangeNotSatisfiable => "network",
        DownloadError::HashMismatch { .. } => "hash_mismatch",
        DownloadError::AlreadyInProgress => "already_in_progress",
        DownloadError::Io(_) | DownloadError::FileSystem(_) => "filesystem",
        DownloadError::Validation(_) => "validation",
    };
    SonaCoreBindingError::ModelDownload {
        code: code.to_string(),
        reason: sona_core::network::sanitize_global_proxy_error_text(&error.to_string()),
    }
}

pub(crate) fn resolve_gpu_acceleration(
    value: Option<String>,
) -> SonaCoreBindingResult<Option<String>> {
    core_resolve_gpu_acceleration(value).map_err(|error| SonaCoreBindingError::InvalidInput {
        reason: error.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SENSEVOICE_ID: &str = "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17";

    #[test]
    fn installed_listing_requires_preset_files_and_delete_retains_shared_companions() {
        let temp = tempfile::tempdir().unwrap();
        let models_dir = temp.path().join("models");
        let primary = core_resolve_model_download(SENSEVOICE_ID, &models_dir).unwrap();
        let vad = core_resolve_model_download(DEFAULT_VAD_MODEL_ID, &models_dir).unwrap();
        std::fs::create_dir_all(&primary.install_path).unwrap();
        std::fs::write(primary.install_path.join("model.int8.onnx"), b"model").unwrap();
        std::fs::create_dir_all(&vad.install_path).unwrap();
        for artifact in &vad.artifacts {
            std::fs::write(&artifact.install_path, b"vad").unwrap();
        }

        assert!(
            list_installed_local_asr_models(models_dir.to_string_lossy().into_owned(), 2)
                .unwrap()
                .is_empty()
        );

        std::fs::write(primary.install_path.join("tokens.txt"), b"tokens").unwrap();
        let installed =
            list_installed_local_asr_models(models_dir.to_string_lossy().into_owned(), 2).unwrap();
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].id, SENSEVOICE_ID);

        delete_local_asr_model(
            SENSEVOICE_ID.to_string(),
            models_dir.to_string_lossy().into_owned(),
        )
        .unwrap();
        assert!(!primary.install_path.exists());
        assert!(vad.install_path.exists());
    }

    #[test]
    fn preset_models_expose_ratings_and_labels() {
        let models = preset_models();
        let sensevoice = models
            .iter()
            .find(|model| model.id == SENSEVOICE_ID)
            .expect("sensevoice preset should exist");
        let ratings = sensevoice
            .ratings
            .expect("sensevoice should expose ratings");
        assert_eq!(ratings.accuracy, Some(3));
        assert_eq!(ratings.speed, Some(5));
        assert!(sensevoice.labels.contains(&mapper::FfiModelLabel::Accurate));
        assert!(sensevoice.labels.contains(&mapper::FfiModelLabel::Lite));
    }

    #[test]
    fn interrupted_download_inspect_and_discard_round_trip() {
        let temp = tempfile::tempdir().unwrap();
        let models_dir = temp.path().join("models");
        let primary = core_resolve_model_download(SENSEVOICE_ID, &models_dir).unwrap();
        let staging_dir = sona_core::models::downloads::staging_install_path(&primary.install_path);
        std::fs::create_dir_all(&staging_dir).unwrap();
        let partial_file = staging_dir.join("model.int8.onnx.download");
        std::fs::write(&partial_file, vec![0u8; 4096]).unwrap();

        let interrupted = inspect_interrupted_local_asr_downloads(
            models_dir.to_string_lossy().into_owned(),
            vec![SENSEVOICE_ID.to_string()],
        )
        .unwrap();
        assert_eq!(interrupted.len(), 1);
        assert_eq!(interrupted[0].model_id, SENSEVOICE_ID);
        assert_eq!(interrupted[0].downloaded_bytes, 4096);

        let discarded = discard_interrupted_local_asr_download(
            SENSEVOICE_ID.to_string(),
            models_dir.to_string_lossy().into_owned(),
        )
        .unwrap();
        assert!(discarded);
        assert!(!partial_file.exists());
        assert!(
            inspect_interrupted_local_asr_downloads(
                models_dir.to_string_lossy().into_owned(),
                vec![SENSEVOICE_ID.to_string()],
            )
            .unwrap()
            .is_empty()
        );
    }

    #[test]
    fn list_installed_companions_and_cancel_handle() {
        let temp = tempfile::tempdir().unwrap();
        let models_dir = temp.path().join("models");
        assert!(
            list_installed_companion_model_ids(models_dir.to_string_lossy().into_owned())
                .unwrap()
                .is_empty()
        );

        let vad = core_resolve_model_download(DEFAULT_VAD_MODEL_ID, &models_dir).unwrap();
        std::fs::create_dir_all(&vad.install_path).unwrap();
        for artifact in &vad.artifacts {
            std::fs::write(&artifact.install_path, b"vad-bytes").unwrap();
        }

        let installed =
            list_installed_companion_model_ids(models_dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!(installed, vec![DEFAULT_VAD_MODEL_ID.to_string()]);

        let handle = FfiDownloadCancelHandle::new();
        assert!(!handle.is_cancelled());
        handle.cancel();
        assert!(handle.is_cancelled());
    }

    #[test]
    fn legacy_installed_companions_preserve_upgraded_asr_models() {
        let temp = tempfile::tempdir().unwrap();
        let models_dir = temp.path().join("models");
        let primary = core_resolve_model_download(SENSEVOICE_ID, &models_dir).unwrap();
        let legacy_vad = core_resolve_model_download("silero-v5-vad", &models_dir).unwrap();
        std::fs::create_dir_all(&primary.install_path).unwrap();
        std::fs::write(primary.install_path.join("model.int8.onnx"), b"model").unwrap();
        std::fs::write(primary.install_path.join("tokens.txt"), b"tokens").unwrap();
        std::fs::create_dir_all(legacy_vad.install_path.parent().unwrap()).unwrap();
        std::fs::write(&legacy_vad.install_path, b"silero-v5").unwrap();

        let installed =
            list_installed_local_asr_models(models_dir.to_string_lossy().into_owned(), 2).unwrap();
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].id, SENSEVOICE_ID);
        assert_eq!(
            installed[0].vad_model_path.as_deref(),
            Some(legacy_vad.install_path.to_string_lossy().as_ref())
        );

        let companions =
            list_installed_companion_model_ids(models_dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!(companions, vec!["silero-v5-vad".to_string()]);
    }

    #[test]
    fn english_only_online_punct_is_not_used_as_automatic_companion_fallback() {
        const PARAFORMER_ID: &str = "sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en";
        const EN_PUNCT_ID: &str = "sherpa-onnx-online-punct-en-2024-08-06";

        let temp = tempfile::tempdir().unwrap();
        let models_dir = temp.path().join("models");
        let primary = core_resolve_model_download(PARAFORMER_ID, &models_dir).unwrap();
        std::fs::create_dir_all(&primary.install_path).unwrap();
        for artifact in &primary.artifacts {
            let p = primary.install_path.join(&artifact.filename);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(p, b"data").unwrap();
        }
        let en_punct = core_resolve_model_download(EN_PUNCT_ID, &models_dir).unwrap();
        std::fs::create_dir_all(&en_punct.install_path).unwrap();
        for artifact in &en_punct.artifacts {
            std::fs::write(en_punct.install_path.join(&artifact.filename), b"en").unwrap();
        }

        let companions =
            list_installed_companion_model_ids(models_dir.to_string_lossy().into_owned()).unwrap();
        assert!(companions.is_empty());
        assert!(resolve_installed_companion(DEFAULT_PUNCTUATION_MODEL_ID, &models_dir).is_none());
    }

    #[test]
    fn decoupled_asr_listing_survives_companion_deletion_and_companion_crud_works() {
        let temp = tempfile::tempdir().unwrap();
        let models_dir = temp.path().join("models");
        let primary = core_resolve_model_download(SENSEVOICE_ID, &models_dir).unwrap();
        let vad = core_resolve_model_download("silero-v5-vad", &models_dir).unwrap();
        std::fs::create_dir_all(&primary.install_path).unwrap();
        std::fs::write(primary.install_path.join("model.int8.onnx"), b"model").unwrap();
        std::fs::write(primary.install_path.join("tokens.txt"), b"tokens").unwrap();
        std::fs::create_dir_all(vad.install_path.parent().unwrap()).unwrap();
        std::fs::write(&vad.install_path, b"silero-v5").unwrap();

        let listed_companions =
            list_installed_companion_models(models_dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!(listed_companions.len(), 1);
        assert_eq!(listed_companions[0].id, "silero-v5-vad");
        assert_eq!(listed_companions[0].model_type, "vad");

        // Deleting the last VAD keeps SenseVoice installed with vad_model_path == None and rules preserved.
        delete_companion_model(
            "silero-v5-vad".to_string(),
            models_dir.to_string_lossy().into_owned(),
        )
        .unwrap();
        assert!(
            list_installed_companion_models(models_dir.to_string_lossy().into_owned())
                .unwrap()
                .is_empty()
        );
        let installed =
            list_installed_local_asr_models(models_dir.to_string_lossy().into_owned(), 2).unwrap();
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].id, SENSEVOICE_ID);
        assert_eq!(installed[0].vad_model_path, None);
        assert!(installed[0].rules.requires_vad);
        assert!(!installed[0].rules.requires_punctuation);

        // Non-companion model IDs are rejected by companion CRUD helpers.
        assert!(
            delete_companion_model(
                SENSEVOICE_ID.to_string(),
                models_dir.to_string_lossy().into_owned(),
            )
            .is_err()
        );
    }

    #[test]
    fn interrupted_companion_is_reported_and_discarded_independently_of_asr_models() {
        let temp = tempfile::tempdir().unwrap();
        let models_dir = temp.path().join("models");
        let vad = core_resolve_model_download(DEFAULT_VAD_MODEL_ID, &models_dir).unwrap();
        let vad_staging = sona_core::models::downloads::staging_install_path(&vad.install_path);
        std::fs::create_dir_all(&vad_staging).unwrap();
        let partial = vad_staging.join("firered_vad.onnx.download");
        std::fs::write(&partial, vec![0u8; 2048]).unwrap();

        let primary = core_resolve_model_download(SENSEVOICE_ID, &models_dir).unwrap();
        std::fs::create_dir_all(&primary.install_path).unwrap();
        std::fs::write(primary.install_path.join("model.int8.onnx"), b"model").unwrap();
        std::fs::write(primary.install_path.join("tokens.txt"), b"tokens").unwrap();

        // Companion interrupted downloads are NOT attributed to ASR models.
        assert!(
            inspect_interrupted_local_asr_downloads(
                models_dir.to_string_lossy().into_owned(),
                vec![SENSEVOICE_ID.to_string()],
            )
            .unwrap()
            .is_empty()
        );
        // Discarding the ASR model does NOT delete companion staging files.
        assert!(
            !discard_interrupted_local_asr_download(
                SENSEVOICE_ID.to_string(),
                models_dir.to_string_lossy().into_owned(),
            )
            .unwrap()
        );
        assert!(partial.exists());

        // Companion API reports and discards the companion's own staging files.
        let paused = inspect_interrupted_companion_downloads(
            models_dir.to_string_lossy().into_owned(),
            vec![DEFAULT_VAD_MODEL_ID.to_string()],
        )
        .unwrap();
        assert_eq!(paused.len(), 1);
        assert_eq!(paused[0].model_id, DEFAULT_VAD_MODEL_ID);

        let discarded = discard_interrupted_companion_download(
            DEFAULT_VAD_MODEL_ID.to_string(),
            models_dir.to_string_lossy().into_owned(),
        )
        .unwrap();
        assert!(discarded);
        assert!(!partial.exists());
    }

    #[test]
    fn speaker_model_list_delete_and_type_guard() {
        const SEG_ID: &str = "sherpa-onnx-pyannote-segmentation-3-0";
        const EMB_ID: &str = "3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx";

        let temp = tempfile::tempdir().unwrap();
        let models_dir = temp.path().join("models");
        let seg = core_resolve_model_download(SEG_ID, &models_dir).unwrap();
        let emb = core_resolve_model_download(EMB_ID, &models_dir).unwrap();

        std::fs::create_dir_all(seg.install_path.parent().unwrap()).unwrap();
        std::fs::write(&seg.install_path, b"seg-bytes").unwrap();
        std::fs::create_dir_all(emb.install_path.parent().unwrap()).unwrap();
        std::fs::write(&emb.install_path, b"emb-bytes").unwrap();

        let installed =
            list_installed_speaker_models(models_dir.to_string_lossy().into_owned()).unwrap();
        let ids: Vec<&str> = installed.iter().map(|m| m.id.as_str()).collect();
        assert!(ids.contains(&SEG_ID));
        assert!(ids.contains(&EMB_ID));

        assert!(
            delete_speaker_model(
                SENSEVOICE_ID.to_string(),
                models_dir.to_string_lossy().into_owned(),
            )
            .is_err()
        );

        // Also clean up staging/temp/sidecar alongside install path
        let mut staging = seg.install_path.as_os_str().to_os_string();
        staging.push(".installing");
        let staging_path = PathBuf::from(staging);
        std::fs::create_dir_all(&staging_path).unwrap();
        std::fs::write(staging_path.join("part"), b"partial").unwrap();

        delete_speaker_model(
            SEG_ID.to_string(),
            models_dir.to_string_lossy().into_owned(),
        )
        .unwrap();
        assert!(!seg.install_path.exists());
        assert!(!staging_path.exists());
        assert!(emb.install_path.exists());

        // Leftover directory at single-file segmentation install path is not treated as installed
        std::fs::create_dir_all(&seg.install_path).unwrap();
        let installed_after =
            list_installed_speaker_models(models_dir.to_string_lossy().into_owned()).unwrap();
        assert!(!installed_after.iter().any(|m| m.id == SEG_ID));
        let valid = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(validate_speaker_model(
                SEG_ID.to_string(),
                models_dir.to_string_lossy().into_owned(),
            ));
        assert!(!valid.unwrap());
    }
}
