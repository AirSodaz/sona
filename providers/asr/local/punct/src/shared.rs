use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use std::path::{Path, PathBuf};

pub(crate) const NUM_THREADS: i32 = 1;

pub fn resolve_model_onnx_path(path: &Path) -> Result<PathBuf, AsrPortError> {
    if !path.exists() {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            format!("Model path does not exist: {}", path.display()),
        ));
    }

    if path.is_file() {
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("onnx"))
        {
            return Ok(path.to_path_buf());
        }
        return Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            format!(
                "Punctuation model path is not an .onnx file: {}",
                path.display()
            ),
        ));
    }

    let entries = std::fs::read_dir(path).map_err(|error| {
        AsrPortError::new(
            AsrPortErrorKind::FileSystem,
            format!("Failed to read model directory {}: {error}", path.display()),
        )
    })?;
    let mut onnx_files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("onnx"))
        })
        .collect();
    if onnx_files.is_empty() {
        let nested_onnx = path.join("onnx");
        if nested_onnx.is_dir()
            && let Ok(nested_entries) = std::fs::read_dir(&nested_onnx)
        {
            onnx_files.extend(
                nested_entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|p| {
                        p.is_file()
                            && p.extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("onnx"))
                    }),
            );
        }
    }
    onnx_files.sort();
    for canonical_name in [
        "punc.q8w.onnx",
        "punct_cap_seg_47lang_int8.onnx",
        "model_q8.onnx",
        "model.int8.onnx",
        "model.onnx",
    ] {
        if let Some(canonical) = onnx_files
            .iter()
            .find(|p| p.file_name().and_then(|n| n.to_str()) == Some(canonical_name))
        {
            return Ok(canonical.clone());
        }
    }
    onnx_files.into_iter().next().ok_or_else(|| {
        AsrPortError::new(
            AsrPortErrorKind::Model,
            format!(
                "No .onnx file found in punctuation model directory {}",
                path.display()
            ),
        )
    })
}
