use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

const MODEL_MIRRORS_JSON: &str = include_str!("model-mirrors.json");

/// Alternate distribution URLs for preset artifacts, keyed by model id and
/// artifact filename. Populated for models whose primary host (GitHub,
/// HuggingFace) is unreachable for some users; these URLs are appended to the
/// download candidate chain, with priority varying by mirror strategy (e.g.
/// before `hf-mirror.com` for Hugging Face `Auto`).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelMirrorsFile {
    #[serde(default)]
    modelscope: HashMap<String, HashMap<String, String>>,
}

static MODEL_MIRRORS: OnceLock<ModelMirrorsFile> = OnceLock::new();

fn model_mirrors() -> &'static ModelMirrorsFile {
    MODEL_MIRRORS.get_or_init(|| {
        serde_json::from_str(MODEL_MIRRORS_JSON).expect("model-mirrors.json should be valid")
    })
}

/// Returns the ModelScope alternate URL for a preset artifact, if curated.
pub fn modelscope_mirror_url(model_id: &str, filename: &str) -> Option<&'static str> {
    model_mirrors()
        .modelscope
        .get(model_id)?
        .get(filename)
        .map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_model_or_filename_yields_none() {
        assert!(modelscope_mirror_url("missing-model", "model.onnx").is_none());
        assert!(
            modelscope_mirror_url(
                "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
                "not-curated.tar.bz2"
            )
            .is_none()
        );
    }

    #[test]
    fn curated_entries_use_modelscope_urls_and_match_known_manifests() {
        let preset_json: serde_json::Value =
            serde_json::from_str(include_str!("preset-models.json"))
                .expect("preset-models.json should be valid");
        let local_json: serde_json::Value =
            serde_json::from_str(include_str!("../llm/local-models.json"))
                .expect("local-models.json should be valid");

        use std::collections::HashMap;
        let mut known_artifacts: HashMap<(String, String), Option<String>> = HashMap::new();
        for model in preset_json.as_array().expect("preset array") {
            let model_id = model["id"].as_str().expect("preset id");
            for artifact in model["artifacts"].as_array().expect("artifacts") {
                let filename = artifact["filename"].as_str().expect("filename");
                let sha256 = artifact["sha256"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                known_artifacts.insert((model_id.to_string(), filename.to_string()), sha256);
            }
        }
        for model in local_json["models"].as_array().expect("local models") {
            if !model["download"].is_object() {
                continue;
            }
            let model_id = model["id"].as_str().expect("local id");
            let filename = model["filename"].as_str().expect("local filename");
            let sha256 = model["download"]["sha256"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            known_artifacts.insert((model_id.to_string(), filename.to_string()), sha256);
        }

        let mirrors = model_mirrors();
        assert!(!mirrors.modelscope.is_empty());
        for (model_id, files) in &mirrors.modelscope {
            assert!(!files.is_empty(), "empty mirror map for {model_id}");
            for (filename, url) in files {
                assert!(
                    url.starts_with("https://www.modelscope.cn/models/"),
                    "unexpected mirror origin for {model_id}/{filename}: {url}"
                );
                assert!(
                    !url.chars().any(|c| c.is_whitespace() || c.is_control()),
                    "mirror URL contains whitespace or control chars for {model_id}/{filename}: {url}"
                );
                let sha256 = known_artifacts
                    .get(&(model_id.clone(), filename.clone()))
                    .unwrap_or_else(|| {
                        panic!(
                            "curated mirror does not match any preset/local model artifact: {model_id}/{filename}"
                        )
                    });
                assert!(
                    sha256.is_some(),
                    "curated ModelScope mirror must have a pinned sha256 in the model manifest: {model_id}/{filename}"
                );
            }
        }

        assert_eq!(
            modelscope_mirror_url("silero-vad", "silero_vad.onnx"),
            Some(
                "https://www.modelscope.cn/models/pengzhendong/silero-vad/resolve/master/v4/silero_vad.onnx"
            )
        );
        assert_eq!(
            modelscope_mirror_url("qwen3.5-4b", "Qwen3.5-4B-Q4_K_M.gguf"),
            Some(
                "https://www.modelscope.cn/models/unsloth/Qwen3.5-4B-GGUF/resolve/master/Qwen3.5-4B-Q4_K_M.gguf"
            )
        );
    }
}
