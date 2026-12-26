use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use std::path::Path;
use std::sync::OnceLock;

static ORT_INIT_RESULT: OnceLock<Result<(), String>> = OnceLock::new();

pub(crate) fn ensure_ort_initialized() -> Result<(), AsrPortError> {
    let result = ORT_INIT_RESULT.get_or_init(|| {
        if let Some(dylib_path) = sona_core::runtime::paths::resolve_bundled_onnxruntime_dylib() {
            let _ = ort::init_from(dylib_path)
                .map_err(|e| e.to_string())?
                .commit();
        } else {
            let _ = ort::init().commit();
        }
        ort::environment::Environment::current()
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
    result
        .clone()
        .map_err(|msg| AsrPortError::new(AsrPortErrorKind::Model, msg))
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
