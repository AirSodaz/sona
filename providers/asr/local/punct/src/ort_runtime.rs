use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static ORT_DYLIB_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();

pub(crate) fn ensure_ort_initialized() -> Result<(), AsrPortError> {
    if ort::environment::Environment::current().is_ok() {
        return Ok(());
    }
    let dylib_path =
        ORT_DYLIB_PATH.get_or_init(sona_core::runtime::paths::resolve_bundled_onnxruntime_dylib);
    let committed = if let Some(path) = dylib_path {
        ort::init_from(path)
            .map_err(|e| AsrPortError::new(AsrPortErrorKind::Model, e.to_string()))?
            .commit()
    } else {
        ort::init().commit()
    };
    ort::environment::Environment::current()
        .map(|_| ())
        .map_err(|e| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!("ONNX Runtime init commit={committed}: {e}"),
            )
        })
}

pub(crate) fn create_session(path: &Path, num_threads: i32) -> Result<Session, AsrPortError> {
    ensure_ort_initialized()?;
    let threads = num_threads.max(1) as usize;
    Session::builder()
        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Model, e.to_string()))?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Model, e.to_string()))?
        .with_intra_threads(threads)
        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Model, e.to_string()))?
        .with_inter_threads(1)
        .map_err(|e| AsrPortError::new(AsrPortErrorKind::Model, e.to_string()))?
        .commit_from_file(path)
        .map_err(|e| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Failed to load punctuation ONNX model from {}: {e}",
                    path.display()
                ),
            )
        })
}
