use serde::{Deserialize, Serialize};
#[cfg(feature = "specta")]
use specta::Type;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct SpeakerProcessingConfig {
    pub speaker_segmentation_model_path: Option<String>,
    pub speaker_embedding_model_path: Option<String>,
    pub speaker_profiles: Option<Vec<SpeakerProfile>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensitivity: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct SpeakerProfileSample {
    pub id: String,
    pub file_path: String,
    pub source_name: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub duration_seconds: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct SpeakerProfile {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    #[serde(default = "default_speaker_scope")]
    pub scope: String,
    #[serde(default)]
    pub project_ids: Vec<String>,
    #[serde(default)]
    pub samples: Vec<SpeakerProfileSample>,
}

fn default_speaker_scope() -> String {
    "global".to_string()
}
